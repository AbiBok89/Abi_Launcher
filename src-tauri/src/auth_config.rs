use crate::fsutil::{read_json_file, write_json_atomic};
use crate::log::AppLogger;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;
use url::Url;

/// URL веб-портала (по умолчанию настроен на развёрнутый сервер; для локального теста замените на "http://localhost:3000"
/// или переопределите в файле `<AppData>/AbiLauncher/auth_config.json`).
pub const DEFAULT_SITE_URL: &str = "https://abiclub.of.by";

/// URL эндпоинта Yggdrasil API (authlib-injector).
/// Для локального теста замените на "http://localhost:3000/api/yggdrasil", для HTTPS-домена — "https://your-domain.ru/api/yggdrasil".
pub const DEFAULT_YGGDRASIL_URL: &str = "https://abiclub.of.by/api/yggdrasil";

/// Прямой резервный IP сервера авторизации (используется автоматически, если домен не резолвится или заблокирован).
pub const DEFAULT_FALLBACK_IP: &str = "202.49.176.97";

/// Резервный поддомен через прокси Cloudflare (для игроков из стран/сетей, где блокируется прямой IP VPS).
pub const DEFAULT_PROXY_SITE_URL: &str = "https://eu.abiclub.of.by";

const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const CACHE_TTL_OK: Duration = Duration::from_secs(300);
const CACHE_TTL_ERR: Duration = Duration::from_secs(15);

fn is_legacy_auth_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.contains("hm575903.webhm.cloud") || lower.contains("130.61.92.75:25607")
}

fn is_abiclub_domain(url: &str) -> bool {
    let Ok(u) = Url::parse(url.trim()) else {
        return false;
    };
    matches!(
        u.host_str().map(|h| h.to_ascii_lowercase()).as_deref(),
        Some("abiclub.of.by") | Some("www.abiclub.of.by")
    )
}

fn is_loopback_url(url: &str) -> bool {
    let Ok(u) = Url::parse(url.trim()) else {
        return false;
    };
    matches!(
        u.host_str().map(|h| h.to_ascii_lowercase()).as_deref(),
        Some("localhost") | Some("127.0.0.1") | Some("::1") | Some("[::1]")
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthConfig {
    pub site_url: String,
    pub yggdrasil_url: String,
    #[serde(default)]
    pub fallback_ip: Option<String>,
    #[serde(default)]
    pub proxy_site_url: Option<String>,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            site_url: DEFAULT_SITE_URL.to_string(),
            yggdrasil_url: DEFAULT_YGGDRASIL_URL.to_string(),
            fallback_ip: Some(DEFAULT_FALLBACK_IP.to_string()),
            proxy_site_url: Some(DEFAULT_PROXY_SITE_URL.to_string()),
        }
    }
}

impl AuthConfig {
    /// Возвращает IP для резервного подключения, если он валиден и основной URL не указывает на localhost.
    pub fn effective_fallback_ip(&self) -> Option<IpAddr> {
        if is_loopback_url(&self.site_url) || is_loopback_url(&self.yggdrasil_url) {
            return None;
        }
        let raw = self.fallback_ip.as_deref()?.trim();
        if raw.is_empty() {
            return None;
        }
        raw.parse::<IpAddr>().ok()
    }

    /// Возвращает URL Cloudflare-зеркала, если он валиден и основной URL не указывает на localhost.
    pub fn effective_proxy_site_url(&self) -> Option<String> {
        if is_loopback_url(&self.site_url) || is_loopback_url(&self.yggdrasil_url) {
            return None;
        }
        let raw = self.proxy_site_url.as_deref()?.trim().trim_end_matches('/');
        if raw.is_empty() {
            return None;
        }
        let Ok(parsed) = Url::parse(raw) else {
            return None;
        };
        if !matches!(parsed.scheme(), "https" | "http") {
            return None;
        }
        Some(raw.to_string())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum AuthConnectionMode {
    Domain,
    DirectIpTls,
    CloudflareProxy,
    DirectIpHttp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthEndpointStatus {
    pub mode: AuthConnectionMode,
    pub active_site_url: String,
    pub active_yggdrasil_url: String,
    pub primary_site_url: String,
    pub fallback_ip: Option<String>,
    pub proxy_site_url: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedAuthEndpoint {
    pub status: AuthEndpointStatus,
    pub client: Client,
    pub request_site_url: String,
    pub request_yggdrasil_url: String,
}

struct CachedEndpoint {
    resolved: ResolvedAuthEndpoint,
    checked_at: Instant,
    ttl: Duration,
}

pub struct AuthEndpointResolver {
    base_http: Client,
    log: AppLogger,
    cached: Mutex<Option<CachedEndpoint>>,
}

impl AuthEndpointResolver {
    pub fn new(base_http: Client, log: AppLogger) -> Self {
        Self {
            base_http,
            log,
            cached: Mutex::new(None),
        }
    }

    pub async fn current_status(&self, cfg: &AuthConfig) -> AuthEndpointStatus {
        {
            let g = self.cached.lock().await;
            if let Some(ref c) = *g {
                if c.checked_at.elapsed() < c.ttl
                    && c.resolved.status.primary_site_url == cfg.site_url
                {
                    return c.resolved.status.clone();
                }
            }
        }
        self.resolve(cfg, false).await.status
    }

    pub async fn resolve(&self, cfg: &AuthConfig, force: bool) -> ResolvedAuthEndpoint {
        if !force {
            let g = self.cached.lock().await;
            if let Some(ref c) = *g {
                if c.checked_at.elapsed() < c.ttl
                    && c.resolved.status.primary_site_url == cfg.site_url
                {
                    return c.resolved.clone();
                }
            }
        }

        let prev_mode = {
            let g = self.cached.lock().await;
            g.as_ref().map(|c| c.resolved.status.mode)
        };

        let (resolved, ok) = self.probe_endpoints(cfg).await;
        if prev_mode != Some(resolved.status.mode) {
            match resolved.status.mode {
                AuthConnectionMode::Domain => {
                    if ok {
                        self.log.info(
                            "auth",
                            format!("Сервер авторизации доступен по домену: {}", cfg.site_url),
                        );
                    } else if let Some(ref err) = resolved.status.last_error {
                        self.log.warn("auth", err.clone());
                    }
                }
                AuthConnectionMode::DirectIpTls => {
                    self.log.warn(
                        "auth",
                        format!(
                            "Домен {} недоступен — используется HTTPS через прямой IP {}",
                            cfg.site_url,
                            resolved.status.fallback_ip.as_deref().unwrap_or_default()
                        ),
                    );
                }
                AuthConnectionMode::CloudflareProxy => {
                    self.log.warn(
                        "auth",
                        format!(
                            "Домен {} недоступен — используется Cloudflare-зеркало {}",
                            cfg.site_url, resolved.status.active_site_url
                        ),
                    );
                }
                AuthConnectionMode::DirectIpHttp => {
                    self.log.warn(
                        "auth",
                        format!(
                            "Домен {} недоступен — используется прямой HTTP {}",
                            cfg.site_url, resolved.status.active_site_url
                        ),
                    );
                }
            }
        }

        let mut g = self.cached.lock().await;
        *g = Some(CachedEndpoint {
            resolved: resolved.clone(),
            checked_at: Instant::now(),
            ttl: if ok { CACHE_TTL_OK } else { CACHE_TTL_ERR },
        });
        resolved
    }

    async fn probe_endpoints(&self, cfg: &AuthConfig) -> (ResolvedAuthEndpoint, bool) {
        let fallback_ip = cfg.effective_fallback_ip();
        let fallback_ip_str = fallback_ip.map(|ip| ip.to_string());
        let proxy_site = cfg.effective_proxy_site_url();

        // 1. Основной режим: домен
        let domain_err = match probe_yggdrasil(&self.base_http, &cfg.yggdrasil_url).await {
            Ok(()) => {
                return (
                    ResolvedAuthEndpoint {
                        status: AuthEndpointStatus {
                            mode: AuthConnectionMode::Domain,
                            active_site_url: cfg.site_url.clone(),
                            active_yggdrasil_url: cfg.yggdrasil_url.clone(),
                            primary_site_url: cfg.site_url.clone(),
                            fallback_ip: fallback_ip_str,
                            proxy_site_url: proxy_site,
                            last_error: None,
                        },
                        client: self.base_http.clone(),
                        request_site_url: cfg.site_url.clone(),
                        request_yggdrasil_url: cfg.yggdrasil_url.clone(),
                    },
                    true,
                );
            }
            Err(e) => e,
        };

        let mut combined_errors = vec![format!("домен: {domain_err}")];

        // 2. Параллельно проверяем: (A) прямой IP:443 TLS (обход DNS в РФ) и (B) Cloudflare-зеркало (обход блокировки IP за рубежом)
        let direct_tls_fut = async {
            let ip = fallback_ip?;
            let parsed = Url::parse(&cfg.site_url).ok()?;
            if parsed.scheme() != "https" {
                return None;
            }
            let host = parsed.host_str()?;
            if host == ip.to_string() {
                return None;
            }
            let port = parsed.port_or_known_default().unwrap_or(443);
            let pinned_client = match Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(PROBE_TIMEOUT)
                .resolve(host, SocketAddr::new(ip, port))
                .build()
            {
                Ok(c) => c,
                Err(e) => return Some(Err(format!("IP TLS build: {e}"))),
            };
            Some(
                probe_yggdrasil(&pinned_client, &cfg.yggdrasil_url)
                    .await
                    .map(|()| (ip, pinned_client))
                    .map_err(|e| format!("IP TLS: {e}")),
            )
        };

        let cf_proxy_fut = async {
            let p_site = proxy_site.as_ref()?.clone();
            let p_ygg = format!("{p_site}/api/yggdrasil");
            Some(
                probe_yggdrasil(&self.base_http, &p_ygg)
                    .await
                    .map(|()| (p_site, p_ygg))
                    .map_err(|e| format!("Cloudflare: {e}")),
            )
        };

        let (tls_opt, cf_opt) = tokio::join!(direct_tls_fut, cf_proxy_fut);

        if let Some(Ok((ip, pinned_client))) = tls_opt {
            let http_site = format!("http://{ip}");
            let http_ygg = format!("{http_site}/api/yggdrasil");
            return (
                ResolvedAuthEndpoint {
                    status: AuthEndpointStatus {
                        mode: AuthConnectionMode::DirectIpTls,
                        active_site_url: http_site,
                        active_yggdrasil_url: http_ygg,
                        primary_site_url: cfg.site_url.clone(),
                        fallback_ip: fallback_ip_str,
                        proxy_site_url: proxy_site,
                        last_error: Some(domain_err),
                    },
                    client: pinned_client,
                    request_site_url: cfg.site_url.clone(),
                    request_yggdrasil_url: cfg.yggdrasil_url.clone(),
                },
                true,
            );
        }
        if let Some(Err(e)) = tls_opt {
            combined_errors.push(e);
        }

        if let Some(Ok((p_site, p_ygg))) = cf_opt {
            return (
                ResolvedAuthEndpoint {
                    status: AuthEndpointStatus {
                        mode: AuthConnectionMode::CloudflareProxy,
                        active_site_url: p_site.clone(),
                        active_yggdrasil_url: p_ygg.clone(),
                        primary_site_url: cfg.site_url.clone(),
                        fallback_ip: fallback_ip_str,
                        proxy_site_url: proxy_site,
                        last_error: Some(domain_err),
                    },
                    client: self.base_http.clone(),
                    request_site_url: p_site,
                    request_yggdrasil_url: p_ygg,
                },
                true,
            );
        }
        if let Some(Err(e)) = cf_opt {
            combined_errors.push(e);
        }

        // 3. Прямой HTTP по IP (если блокируется SNI/HTTPS и недоступно Cloudflare-зеркало)
        if let Some(ip) = fallback_ip {
            let http_site = format!("http://{ip}");
            let http_ygg = format!("{http_site}/api/yggdrasil");
            match probe_yggdrasil(&self.base_http, &http_ygg).await {
                Ok(()) => {
                    return (
                        ResolvedAuthEndpoint {
                            status: AuthEndpointStatus {
                                mode: AuthConnectionMode::DirectIpHttp,
                                active_site_url: http_site.clone(),
                                active_yggdrasil_url: http_ygg.clone(),
                                primary_site_url: cfg.site_url.clone(),
                                fallback_ip: fallback_ip_str,
                                proxy_site_url: proxy_site,
                                last_error: Some(domain_err),
                            },
                            client: self.base_http.clone(),
                            request_site_url: http_site,
                            request_yggdrasil_url: http_ygg,
                        },
                        true,
                    );
                }
                Err(e) => {
                    combined_errors.push(format!("IP HTTP: {e}"));
                }
            }
        }

        let summary = format!(
            "Сервер авторизации недоступен ({})",
            combined_errors.join("; ")
        );
        (
            ResolvedAuthEndpoint {
                status: AuthEndpointStatus {
                    mode: AuthConnectionMode::Domain,
                    active_site_url: cfg.site_url.clone(),
                    active_yggdrasil_url: cfg.yggdrasil_url.clone(),
                    primary_site_url: cfg.site_url.clone(),
                    fallback_ip: fallback_ip_str,
                    proxy_site_url: proxy_site,
                    last_error: Some(summary),
                },
                client: self.base_http.clone(),
                request_site_url: cfg.site_url.clone(),
                request_yggdrasil_url: cfg.yggdrasil_url.clone(),
            },
            false,
        )
    }
}

async fn probe_yggdrasil(client: &Client, yggdrasil_url: &str) -> Result<(), String> {
    let resp = client
        .get(yggdrasil_url)
        .timeout(PROBE_TIMEOUT)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("HTTP {status}"));
    }
    let body = resp.text().await.map_err(|e| e.to_string())?;
    if !body.contains("\"signaturePublickey\"") {
        return Err("ответ не является Yggdrasil API".to_string());
    }
    Ok(())
}

pub async fn load_auth_config(user_data_dir: &Path) -> AuthConfig {
    let config_path = user_data_dir.join("auth_config.json");
    let mut cfg = read_json_file::<AuthConfig>(&config_path)
        .await
        .ok()
        .flatten()
        .unwrap_or_default();

    let mut migrated = false;
    if is_legacy_auth_url(&cfg.site_url) || is_legacy_auth_url(&cfg.yggdrasil_url) {
        cfg.site_url = DEFAULT_SITE_URL.to_string();
        cfg.yggdrasil_url = DEFAULT_YGGDRASIL_URL.to_string();
        cfg.fallback_ip = Some(DEFAULT_FALLBACK_IP.to_string());
        cfg.proxy_site_url = Some(DEFAULT_PROXY_SITE_URL.to_string());
        migrated = true;
    }

    if cfg.fallback_ip.is_none() && is_abiclub_domain(&cfg.site_url) {
        cfg.fallback_ip = Some(DEFAULT_FALLBACK_IP.to_string());
        migrated = true;
    }

    if cfg.proxy_site_url.is_none() && is_abiclub_domain(&cfg.site_url) {
        cfg.proxy_site_url = Some(DEFAULT_PROXY_SITE_URL.to_string());
        migrated = true;
    }

    if let Ok(env_site) = std::env::var("AUTH_SITE_URL") {
        let trimmed = env_site.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            cfg.site_url = trimmed.to_string();
            if std::env::var("AUTH_YGGDRASIL_URL").is_err() {
                cfg.yggdrasil_url = format!("{trimmed}/api/yggdrasil");
            }
        }
    }

    if let Ok(env_ygg) = std::env::var("AUTH_YGGDRASIL_URL") {
        let trimmed = env_ygg.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            cfg.yggdrasil_url = trimmed.to_string();
        }
    }

    if let Ok(env_fb) = std::env::var("AUTH_FALLBACK_IP") {
        let trimmed = env_fb.trim();
        cfg.fallback_ip = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }

    if let Ok(env_proxy) = std::env::var("AUTH_PROXY_SITE_URL") {
        let trimmed = env_proxy.trim().trim_end_matches('/');
        cfg.proxy_site_url = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }

    cfg.site_url = cfg.site_url.trim_end_matches('/').to_string();
    cfg.yggdrasil_url = cfg.yggdrasil_url.trim_end_matches('/').to_string();

    if !config_path.exists() || migrated {
        let _ = write_json_atomic(&config_path, &cfg).await;
    }

    cfg
}
