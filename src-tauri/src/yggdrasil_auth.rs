use crate::auth_config::{AuthConfig, AuthEndpointResolver, ResolvedAuthEndpoint};
use crate::error::{AppResult, CancelToken, ErrorCode, LauncherError};
use crate::fsutil::{ensure_dir, read_json_file, write_json_atomic};
use crate::log::AppLogger;
use reqwest::{Client, Response};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::Mutex;

const AUTHLIB_UPSTREAM_LATEST: &str = "https://authlib-injector.yushi.moe/artifact/latest.json";
const AUTH_REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
pub const MAX_SAVED_ACCOUNTS: usize = 3;

static CLIENT_TOKEN_COUNTER: AtomicU64 = AtomicU64::new(1);

fn default_max_accounts() -> usize {
    MAX_SAVED_ACCOUNTS
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthSession {
    pub username: String,
    pub uuid: String,
    pub access_token: String,
    pub client_token: String,
    pub site_url: String,
    pub yggdrasil_url: String,
    #[serde(default)]
    pub expired: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthState {
    #[serde(default)]
    pub accounts: Vec<AuthSession>,
    #[serde(default)]
    pub active_uuid: Option<String>,
    #[serde(default = "default_max_accounts")]
    pub max_accounts: usize,
}

impl Default for AuthState {
    fn default() -> Self {
        Self {
            accounts: Vec::new(),
            active_uuid: None,
            max_accounts: MAX_SAVED_ACCOUNTS,
        }
    }
}

impl AuthState {
    pub fn active_session(&self) -> Option<&AuthSession> {
        let uuid = self.active_uuid.as_deref()?;
        self.accounts.iter().find(|a| a.uuid == uuid)
    }

    pub fn normalize(&mut self) {
        self.max_accounts = MAX_SAVED_ACCOUNTS;
        if let Some(ref active) = self.active_uuid {
            if !self.accounts.iter().any(|a| &a.uuid == active) {
                self.active_uuid = self.accounts.first().map(|a| a.uuid.clone());
            }
        } else {
            self.active_uuid = self.accounts.first().map(|a| a.uuid.clone());
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthSwitchResult {
    pub state: AuthState,
    pub needs_relogin: bool,
    pub relogin_username: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct YggdrasilErrorResponse {
    error: Option<String>,
    error_message: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct YggdrasilAuthResponse {
    access_token: String,
    client_token: String,
    selected_profile: YggdrasilProfile,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct YggdrasilProfile {
    id: String,
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SiteInjectorMeta {
    sha256: String,
    download_url: String,
}

#[derive(Debug, Deserialize)]
struct UpstreamInjectorMeta {
    download_url: String,
    checksums: Option<UpstreamInjectorChecksums>,
}

#[derive(Debug, Deserialize)]
struct UpstreamInjectorChecksums {
    sha256: Option<String>,
}

pub struct YggdrasilAuthStore {
    file_path: PathBuf,
    legacy_file_path: PathBuf,
    cached: Mutex<Option<AuthState>>,
}

fn generate_client_token() -> String {
    let ts = chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0);
    let seq = CLIENT_TOKEN_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut h = Sha256::new();
    h.update(format!("client:{}:{ts}:{seq}", std::process::id()).as_bytes());
    hex::encode(&h.finalize()[..16])
}

impl YggdrasilAuthStore {
    pub fn new(user_data_dir: PathBuf) -> Self {
        Self {
            file_path: user_data_dir.join("auth_sessions.json"),
            legacy_file_path: user_data_dir.join("auth_session.json"),
            cached: Mutex::new(None),
        }
    }

    pub async fn get_state(&self) -> AuthState {
        {
            let g = self.cached.lock().await;
            if let Some(ref s) = *g {
                return s.clone();
            }
        }

        let loaded: Option<AuthState> = read_json_file(&self.file_path).await.ok().flatten();
        let mut state = match loaded {
            Some(s) => s,
            None => {
                // Миграция со старого одиночного auth_session.json
                let legacy: Option<AuthSession> =
                    read_json_file(&self.legacy_file_path).await.ok().flatten();
                if let Some(sess) = legacy {
                    let st = AuthState {
                        active_uuid: Some(sess.uuid.clone()),
                        accounts: vec![sess],
                        max_accounts: MAX_SAVED_ACCOUNTS,
                    };
                    if write_json_atomic(&self.file_path, &st).await.is_ok() {
                        let _ = tokio::fs::remove_file(&self.legacy_file_path).await;
                    }
                    st
                } else {
                    AuthState::default()
                }
            }
        };

        state.normalize();
        let mut g = self.cached.lock().await;
        *g = Some(state.clone());
        state
    }

    pub async fn get_session(&self) -> Option<AuthSession> {
        let state = self.get_state().await;
        state
            .active_session()
            .filter(|s| !s.expired)
            .cloned()
    }

    async fn save_state(&self, mut state: AuthState) -> AppResult<AuthState> {
        state.normalize();
        write_json_atomic(&self.file_path, &state).await?;
        let mut g = self.cached.lock().await;
        *g = Some(state.clone());
        Ok(state)
    }

    async fn post_json_with_fallback(
        &self,
        resolver: &AuthEndpointResolver,
        cfg: &AuthConfig,
        preferred_route: Option<&str>,
        path_suffix: &str,
        body: &serde_json::Value,
    ) -> (Result<Response, reqwest::Error>, ResolvedAuthEndpoint) {
        let ep1 = resolver.resolve_with_preference(cfg, preferred_route, false).await;
        let url1 = format!(
            "{}{}",
            ep1.request_yggdrasil_url.trim_end_matches('/'),
            path_suffix
        );
        match ep1
            .client
            .post(&url1)
            .timeout(AUTH_REQUEST_TIMEOUT)
            .json(body)
            .send()
            .await
        {
            Ok(resp) => (Ok(resp), ep1),
            Err(_) => {
                let ep2 = resolver.resolve_with_preference(cfg, preferred_route, true).await;
                let url2 = format!(
                    "{}{}",
                    ep2.request_yggdrasil_url.trim_end_matches('/'),
                    path_suffix
                );
                let res2 = ep2
                    .client
                    .post(&url2)
                    .timeout(AUTH_REQUEST_TIMEOUT)
                    .json(body)
                    .send()
                    .await;
                (res2, ep2)
            }
        }
    }

    pub async fn login(
        &self,
        resolver: &AuthEndpointResolver,
        cfg: &AuthConfig,
        username_or_email: &str,
        password: &str,
    ) -> AppResult<AuthState> {
        self.login_with_route(resolver, cfg, None, username_or_email, password)
            .await
    }

    pub async fn login_with_route(
        &self,
        resolver: &AuthEndpointResolver,
        cfg: &AuthConfig,
        preferred_route: Option<&str>,
        username_or_email: &str,
        password: &str,
    ) -> AppResult<AuthState> {
        let login = username_or_email.trim();
        if login.is_empty() || password.is_empty() {
            return Err(LauncherError::new(
                ErrorCode::NoProfile,
                "Пустые данные входа",
                "Введите логин/email и пароль.",
            ));
        }

        let current_state = self.get_state().await;
        let client_token = current_state
            .accounts
            .iter()
            .find(|a| a.username.eq_ignore_ascii_case(login))
            .map(|a| a.client_token.clone())
            .unwrap_or_else(generate_client_token);

        let payload = serde_json::json!({
            "agent": { "name": "Minecraft", "version": 1 },
            "username": login,
            "password": password,
            "clientToken": client_token,
            "requestUser": false
        });

        let (resp_res, ep) = self
            .post_json_with_fallback(resolver, cfg, preferred_route, "/authserver/authenticate", &payload)
            .await;

        let resp = resp_res.map_err(|e| {
            LauncherError::new(
                ErrorCode::Offline,
                "Сервер авторизации недоступен",
                format!(
                    "Не удалось подключиться к {}: {e}",
                    ep.status.active_yggdrasil_url
                ),
            )
            .with_hint("Убедитесь, что есть подключение к интернету и сервер авторизации работает.")
        })?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_dto = resp.json::<YggdrasilErrorResponse>().await.ok();
            let msg = err_dto
                .and_then(|d| d.error_message.or(d.error))
                .unwrap_or_else(|| format!("Сервер авторизации вернул статус {status}"));
            return Err(LauncherError::new(
                ErrorCode::NoProfile,
                "Ошибка входа",
                msg,
            ));
        }

        let auth: YggdrasilAuthResponse = resp.json().await.map_err(|e| {
            LauncherError::new(
                ErrorCode::DownloadFailed,
                "Некорректный ответ сервера",
                format!("Ошибка разбора ответа авторизации: {e}"),
            )
        })?;

        let new_session = AuthSession {
            username: auth.selected_profile.name,
            uuid: auth.selected_profile.id.clone(),
            access_token: auth.access_token.clone(),
            client_token: auth.client_token.clone(),
            site_url: cfg.site_url.clone(),
            yggdrasil_url: cfg.yggdrasil_url.clone(),
            expired: false,
        };

        let mut next_state = self.get_state().await;
        if let Some(existing) = next_state
            .accounts
            .iter_mut()
            .find(|a| a.uuid == new_session.uuid)
        {
            *existing = new_session;
        } else if next_state.accounts.len() >= MAX_SAVED_ACCOUNTS {
            // Best-effort аннулируем свежевыданный токен, так как слоты заполнены
            let inv_url = format!(
                "{}/authserver/invalidate",
                ep.request_yggdrasil_url.trim_end_matches('/')
            );
            let _ = ep
                .client
                .post(&inv_url)
                .timeout(Duration::from_secs(4))
                .json(&serde_json::json!({
                    "accessToken": auth.access_token,
                    "clientToken": auth.client_token
                }))
                .send()
                .await;
            return Err(LauncherError::new(
                ErrorCode::NoProfile,
                format!("Достигнут лимит аккаунтов ({MAX_SAVED_ACCOUNTS})"),
                "Удалите один из сохранённых аккаунтов, чтобы добавить новый.",
            ));
        } else {
            next_state.accounts.push(new_session);
        }

        next_state.active_uuid = Some(auth.selected_profile.id);
        self.save_state(next_state).await
    }

    pub async fn validate_or_refresh_uuid(
        &self,
        resolver: &AuthEndpointResolver,
        cfg: &AuthConfig,
        preferred_route: Option<&str>,
        target_uuid: Option<&str>,
    ) -> AppResult<AuthState> {
        let mut state = self.get_state().await;
        let uuid = match target_uuid
            .map(str::to_string)
            .or_else(|| state.active_uuid.clone())
        {
            Some(u) => u,
            None => {
                let _ = resolver.resolve_with_preference(cfg, preferred_route, false).await;
                return Ok(state);
            }
        };

        let Some(idx) = state.accounts.iter().position(|a| a.uuid == uuid) else {
            let _ = resolver.resolve_with_preference(cfg, preferred_route, false).await;
            return Ok(state);
        };

        let mut session = state.accounts[idx].clone();
        let url_changed =
            session.site_url != cfg.site_url || session.yggdrasil_url != cfg.yggdrasil_url;
        session.site_url = cfg.site_url.clone();
        session.yggdrasil_url = cfg.yggdrasil_url.clone();

        let val_payload = serde_json::json!({
            "accessToken": session.access_token,
            "clientToken": session.client_token
        });
        let (val_res, _) = self
            .post_json_with_fallback(resolver, cfg, preferred_route, "/authserver/validate", &val_payload)
            .await;

        match val_res {
            Ok(resp) if resp.status().as_u16() == 204 || resp.status().is_success() => {
                let was_expired = session.expired;
                session.expired = false;
                if url_changed || was_expired {
                    state.accounts[idx] = session;
                    return self.save_state(state).await;
                }
                return Ok(state);
            }
            Err(_) => {
                // Сервер недоступен по сети — не сбрасываем локальную сессию
                return Ok(state);
            }
            Ok(_) => {
                // Токен невалиден или истёк — пробуем refresh
            }
        }

        let (ref_res, _) = self
            .post_json_with_fallback(resolver, cfg, preferred_route, "/authserver/refresh", &val_payload)
            .await;

        match ref_res {
            Ok(resp) if resp.status().is_success() => {
                let auth: YggdrasilAuthResponse = resp.json().await.map_err(|e| {
                    LauncherError::new(
                        ErrorCode::DownloadFailed,
                        "Ошибка обновления сессии",
                        e.to_string(),
                    )
                })?;
                state.accounts[idx] = AuthSession {
                    username: auth.selected_profile.name,
                    uuid: auth.selected_profile.id,
                    access_token: auth.access_token,
                    client_token: auth.client_token,
                    site_url: cfg.site_url.clone(),
                    yggdrasil_url: cfg.yggdrasil_url.clone(),
                    expired: false,
                };
                self.save_state(state).await
            }
            Ok(_) => {
                // Сервер явно отклонил refresh — помечаем сессию истёкшей, но оставляем аккаунт в списке
                session.expired = true;
                state.accounts[idx] = session;
                self.save_state(state).await
            }
            Err(_) => Ok(state),
        }
    }

    pub async fn validate_or_refresh(
        &self,
        resolver: &AuthEndpointResolver,
        cfg: &AuthConfig,
    ) -> AppResult<AuthState> {
        self.validate_or_refresh_with_route(resolver, cfg, None).await
    }

    pub async fn validate_or_refresh_with_route(
        &self,
        resolver: &AuthEndpointResolver,
        cfg: &AuthConfig,
        preferred_route: Option<&str>,
    ) -> AppResult<AuthState> {
        self.validate_or_refresh_uuid(resolver, cfg, preferred_route, None)
            .await
    }

    pub async fn switch_account(
        &self,
        resolver: &AuthEndpointResolver,
        cfg: &AuthConfig,
        uuid: &str,
    ) -> AppResult<AuthSwitchResult> {
        self.switch_account_with_route(resolver, cfg, None, uuid).await
    }

    pub async fn switch_account_with_route(
        &self,
        resolver: &AuthEndpointResolver,
        cfg: &AuthConfig,
        preferred_route: Option<&str>,
        uuid: &str,
    ) -> AppResult<AuthSwitchResult> {
        let mut state = self.get_state().await;
        if !state.accounts.iter().any(|a| a.uuid == uuid) {
            return Err(LauncherError::new(
                ErrorCode::NoProfile,
                "Аккаунт не найден",
                "Выбранный аккаунт отсутствует в списке сохранённых.",
            ));
        }

        state.active_uuid = Some(uuid.to_string());
        self.save_state(state).await?;

        let validated_state = self
            .validate_or_refresh_uuid(resolver, cfg, preferred_route, Some(uuid))
            .await?;

        let active = validated_state.active_session();
        let needs_relogin = active.is_some_and(|s| s.expired);
        let relogin_username = if needs_relogin {
            active.map(|s| s.username.clone())
        } else {
            None
        };

        Ok(AuthSwitchResult {
            state: validated_state,
            needs_relogin,
            relogin_username,
        })
    }

    pub async fn logout(
        &self,
        resolver: &AuthEndpointResolver,
        cfg: &AuthConfig,
        target_uuid: Option<&str>,
    ) -> AppResult<AuthState> {
        self.logout_with_route(resolver, cfg, None, target_uuid).await
    }

    pub async fn logout_with_route(
        &self,
        resolver: &AuthEndpointResolver,
        cfg: &AuthConfig,
        preferred_route: Option<&str>,
        target_uuid: Option<&str>,
    ) -> AppResult<AuthState> {
        let mut state = self.get_state().await;
        let uuid = target_uuid
            .map(str::to_string)
            .or_else(|| state.active_uuid.clone());

        if let Some(ref target) = uuid {
            if let Some(session) = state.accounts.iter().find(|a| &a.uuid == target).cloned() {
                let payload = serde_json::json!({
                    "accessToken": session.access_token,
                    "clientToken": session.client_token
                });
                let _ = self
                    .post_json_with_fallback(resolver, cfg, preferred_route, "/authserver/invalidate", &payload)
                    .await;
            }
            state.accounts.retain(|a| &a.uuid != target);
            if state.active_uuid.as_deref() == Some(target.as_str()) {
                state.active_uuid = state.accounts.first().map(|a| a.uuid.clone());
            }
            return self.save_state(state).await;
        }

        Ok(state)
    }
}

async fn sha256_file_hex(path: &Path) -> Option<String> {
    let bytes = tokio::fs::read(path).await.ok()?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Some(hex::encode(hasher.finalize()))
}

fn allowed_authlib_url(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else { return false };
    if !url.username().is_empty() || url.password().is_some() || !url.has_host() {
        return false;
    }
    url.scheme() == "https"
        || (cfg!(debug_assertions) && url.scheme() == "http"
            && matches!(url.host_str(), Some("localhost" | "127.0.0.1")))
}

#[test]
fn authlib_requires_https_outside_local_development() {
    assert!(allowed_authlib_url("https://abiclub.of.by/agent.jar"));
    assert_eq!(allowed_authlib_url("http://localhost:3000/agent.jar"), cfg!(debug_assertions));
    for url in ["http://localhost.example.org", "http://127.0.0.1.example.org",
                "http://localhost@example.org", "https://user@example.org", "file:///agent.jar"] {
        assert!(!allowed_authlib_url(url));
    }
}

pub async fn ensure_authlib_injector(
    ep: &ResolvedAuthEndpoint,
    fallback_http: &Client,
    shared_dir: &Path,
    log: &AppLogger,
    cancel: &CancelToken,
) -> AppResult<PathBuf> {
    ensure_dir(shared_dir).await?;
    let jar_path = shared_dir.join("authlib-injector.jar");

    // 1. Пытаемся получить метаданные с нашего сайта (с учётом активного домена/IP)
    let site_base = ep.request_site_url.trim_end_matches('/');
    let site_meta_url = format!("{site_base}/api/launcher/authlib-injector");
    let mut download_url: Option<String> = None;
    let mut download_client: &Client = &ep.client;
    let mut expected_sha: Option<String> = None;

    if let Ok(resp) = ep
        .client
        .get(&site_meta_url)
        .timeout(AUTH_REQUEST_TIMEOUT)
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(meta) = resp.json::<SiteInjectorMeta>().await {
                if meta
                    .download_url
                    .contains("/api/launcher/authlib-injector")
                {
                    download_url = Some(format!("{site_base}/api/launcher/authlib-injector?download=1"));
                } else {
                    download_url = Some(meta.download_url);
                }
                expected_sha = Some(meta.sha256.to_lowercase());
            }
        }
    }

    // 2. Fallback на официальный релиз yushi.moe, если сайт не ответил
    if download_url.is_none() {
        if let Ok(resp) = fallback_http
            .get(AUTHLIB_UPSTREAM_LATEST)
            .timeout(AUTH_REQUEST_TIMEOUT)
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(up) = resp.json::<UpstreamInjectorMeta>().await {
                    download_url = Some(up.download_url);
                    download_client = fallback_http;
                    expected_sha = up
                        .checksums
                        .and_then(|c| c.sha256.map(|s| s.to_lowercase()));
                }
            }
        }
    }

    // 3. Проверяем уже скачанный authlib-injector.jar (только при наличии SHA-256)
    if jar_path.is_file() {
        if let Some(ref exp) = expected_sha {
            if let Some(actual) = sha256_file_hex(&jar_path).await {
                if actual.eq_ignore_ascii_case(exp) {
                    return Ok(jar_path);
                }
            }
        }
    }

    let Some(dl_url) = download_url else {
        return Err(LauncherError::new(
            ErrorCode::DownloadFailed,
            "Не удалось получить authlib-injector.jar",
            "Ни сайт авторизации, ни зеркало authlib-injector.yushi.moe не ответили.",
        ));
    };

    if !allowed_authlib_url(&dl_url) {
        return Err(LauncherError::new(
            ErrorCode::Integrity,
            "Небезопасный URL для authlib-injector",
            "Для загрузки authlib-injector нужен HTTPS-адрес без логина и пароля.",
        ));
    }

    let Some(exp) = expected_sha else {
        return Err(LauncherError::new(
            ErrorCode::Integrity,
            "Отсутствует SHA-256 для authlib-injector",
            "Сервер не предоставил контрольную сумму SHA-256 для проверки целостности.",
        ));
    };

    cancel.check()?;
    log.info("auth", format!("Загрузка authlib-injector.jar из {dl_url}"));

    let resp = download_client.get(&dl_url).send().await.map_err(|e| {
        LauncherError::new(
            ErrorCode::DownloadFailed,
            "Ошибка загрузки authlib-injector",
            e.to_string(),
        )
    })?;
    if !resp.status().is_success() {
        return Err(LauncherError::new(
            ErrorCode::DownloadFailed,
            "Ошибка загрузки authlib-injector",
            format!("HTTP {} при загрузке {}", resp.status(), dl_url),
        ));
    }
    let bytes = resp.bytes().await.map_err(|e| {
        LauncherError::new(
            ErrorCode::DownloadFailed,
            "Ошибка чтения authlib-injector",
            e.to_string(),
        )
    })?;

    let mut h = Sha256::new();
    h.update(&bytes);
    let actual = hex::encode(h.finalize());
    if !actual.eq_ignore_ascii_case(&exp) {
        return Err(LauncherError::new(
            ErrorCode::Integrity,
            "Ошибка контрольной суммы authlib-injector",
            format!("Ожидалось {exp}, получено {actual}"),
        ));
    }

    let tmp_path = shared_dir.join("authlib-injector.jar.part");
    tokio::fs::write(&tmp_path, &bytes).await?;
    let _ = tokio::fs::remove_file(&jar_path).await;
    tokio::fs::rename(&tmp_path, &jar_path).await?;

    Ok(jar_path)
}
