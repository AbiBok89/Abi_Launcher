use crate::auth_config::{
    active_route_from_status, load_auth_config, AuthConfig, AuthEndpointResolver,
    AuthEndpointStatus,
};
use crate::catalog_service::{
    filter_allowed_server, read_installed_pack_version, read_local_servers_dat_allowed,
    save_local_pack_meta, CatalogService, LoadedPackEntry, LocalPackMeta, PackSourceRef,
};
use crate::diagnostics::build_diagnostics_report;
use crate::discord_rpc::DiscordRpcHandle;
use crate::error::{AppResult, CancelToken, ErrorCode, LauncherError};
use crate::fsutil::{assert_real_inside, ensure_dir};
use crate::game_launcher::{launch_game, YggdrasilLaunchAuth};
use crate::github::parse_repo_input;
use crate::http::{build_http_client, HostPolicy};
use crate::java_manager::{discover_java_installations, probe_java_executable};
use crate::log::AppLogger;
use crate::minecraft_installer::{ensure_minecraft_and_loader, PreparedRuntime};
use crate::pack_updater::{
    apply_pack_sync, plan_pack_repair, plan_pack_sync, read_local_manifest, read_pack_state,
    SyncProgressUpdate,
};
use crate::paths::{check_relative_path, LAUNCHER_META_DIR};
use crate::server_ping::{default_pack_server, ping_minecraft_server};
use crate::storage::{
    compute_default_memory_mb, total_system_memory_mb, PlaytimeStore, ProfileStore, SettingsStore,
};
use crate::types::{
    ActiveRouteInfo, AppInfo, BackupRestoreResult, CatalogResult, ConflictChoice,
    CrashFileReportView, CrashReportView, CustomRepo, GameEvent, JavaInfoView, ManifestJson,
    NewsResult, PackAddonCategory, PackAddonItem, PackAddonSource, PackBackupItem,
    PackContentView, PackInfoJson, PackStateEvent, PackStatus, PackView, PlayOptions, Profile,
    ProfilesState, ProgressEvent, RepairPackResult, ServerStatus, Settings, SettingsPatch,
    SiteAnnouncement, Stage,
};
use crate::yggdrasil_auth::{
    ensure_authlib_injector, AuthSession, AuthState, AuthSwitchResult, YggdrasilAuthStore,
};
use reqwest::Client;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use tokio::sync::Mutex;

type ProgressEmitter = Arc<dyn Fn(ProgressEvent) + Send + Sync>;
type StateEmitter = Arc<dyn Fn(PackStateEvent) + Send + Sync>;
type GameEmitter = Arc<dyn Fn(GameEvent) + Send + Sync>;
type CrashEmitter = Arc<dyn Fn(CrashReportView) + Send + Sync>;

pub(crate) struct ActiveOpGuard {
    ops: Arc<StdMutex<HashMap<String, CancelToken>>>,
    key: String,
}

impl Drop for ActiveOpGuard {
    fn drop(&mut self) {
        if let Ok(mut g) = self.ops.lock() {
            g.remove(&self.key);
        }
    }
}

#[derive(Clone)]
pub struct LauncherService {
    pub preview: Arc<crate::update_preview::Gate>,
    user_data_dir: PathBuf,
    launcher_version: String,
    http: Client,
    log: AppLogger,
    settings_store: Arc<SettingsStore>,
    profile_store: Arc<ProfileStore>,
    playtime_store: Arc<PlaytimeStore>,
    auth_store: Arc<YggdrasilAuthStore>,
    auth_resolver: Arc<AuthEndpointResolver>,
    catalog: Arc<Mutex<CatalogService>>,
    discord_rpc: DiscordRpcHandle,
    active_ops: Arc<StdMutex<HashMap<String, CancelToken>>>,
    live_games: Arc<StdMutex<HashMap<String, Arc<crate::live_jvm::LiveJvm>>>>,
    running_packs: Arc<StdMutex<HashSet<String>>>,
    last_crash_reports: Arc<StdMutex<HashMap<String, CrashReportView>>>,
    progress_emitter: Arc<StdMutex<Option<ProgressEmitter>>>,
    state_emitter: Arc<StdMutex<Option<StateEmitter>>>,
    game_emitter: Arc<StdMutex<Option<GameEmitter>>>,
    crash_emitter: Arc<StdMutex<Option<CrashEmitter>>>,
}

impl LauncherService {
    pub fn new(user_data_dir: PathBuf, launcher_version: String, log: AppLogger) -> Self {
        let http = build_http_client();
        let catalog = CatalogService::new(user_data_dir.clone(), http.clone(), log.clone());
        let initial_discord = std::fs::read(user_data_dir.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Settings>(&b).ok())
            .map(|s| s.discord_rpc_enabled)
            .unwrap_or(true);
        let discord_rpc = DiscordRpcHandle::spawn(log.clone(), initial_discord);
        Self {
            settings_store: Arc::new(SettingsStore::new(user_data_dir.clone())),
            profile_store: Arc::new(ProfileStore::new(user_data_dir.clone())),
            playtime_store: Arc::new(PlaytimeStore::new(user_data_dir.clone())),
            auth_store: Arc::new(YggdrasilAuthStore::new(user_data_dir.clone())),
            auth_resolver: Arc::new(AuthEndpointResolver::new(http.clone(), log.clone())),
            catalog: Arc::new(Mutex::new(catalog)),
            discord_rpc,
            user_data_dir,
            launcher_version,
            http,
            log,
            preview: Arc::default(),
            active_ops: Arc::new(StdMutex::new(HashMap::new())),
            live_games: Arc::new(StdMutex::new(HashMap::new())),
            running_packs: Arc::new(StdMutex::new(HashSet::new())),
            last_crash_reports: Arc::new(StdMutex::new(HashMap::new())),
            progress_emitter: Arc::new(StdMutex::new(None)),
            state_emitter: Arc::new(StdMutex::new(None)),
            game_emitter: Arc::new(StdMutex::new(None)),
            crash_emitter: Arc::new(StdMutex::new(None)),
        }
    }

    pub fn http_client(&self) -> &Client {
        &self.http
    }

    pub fn log(&self) -> &AppLogger {
        &self.log
    }

    pub fn user_data_dir(&self) -> &Path {
        &self.user_data_dir
    }

    pub fn set_progress_emitter<F>(&self, f: F)
    where
        F: Fn(ProgressEvent) + Send + Sync + 'static,
    {
        if let Ok(mut g) = self.progress_emitter.lock() {
            *g = Some(Arc::new(f));
        }
    }

    pub fn set_state_emitter<F>(&self, f: F)
    where
        F: Fn(PackStateEvent) + Send + Sync + 'static,
    {
        if let Ok(mut g) = self.state_emitter.lock() {
            *g = Some(Arc::new(f));
        }
    }

    pub fn set_game_emitter<F>(&self, f: F)
    where
        F: Fn(GameEvent) + Send + Sync + 'static,
    {
        if let Ok(mut g) = self.game_emitter.lock() {
            *g = Some(Arc::new(f));
        }
    }

    pub fn set_crash_emitter<F>(&self, f: F)
    where
        F: Fn(CrashReportView) + Send + Sync + 'static,
    {
        if let Ok(mut g) = self.crash_emitter.lock() {
            *g = Some(Arc::new(f));
        }
    }

    fn emit_crash(&self, ev: CrashReportView) {
        if let Ok(g) = self.crash_emitter.lock() {
            if let Some(ref f) = *g {
                f(ev);
            }
        }
    }

    fn emit_progress(&self, ev: ProgressEvent) {
        if let Ok(g) = self.progress_emitter.lock() {
            if let Some(ref f) = *g {
                f(ev);
            }
        }
    }

    fn emit_state(&self, ev: PackStateEvent) {
        if let Ok(g) = self.state_emitter.lock() {
            if let Some(ref f) = *g {
                f(ev);
            }
        }
    }

    fn emit_game(&self, ev: GameEvent) {
        if let Ok(g) = self.game_emitter.lock() {
            if let Some(ref f) = *g {
                f(ev);
            }
        }
    }

    pub(crate) fn acquire_op(&self, pack_key: &str) -> AppResult<(CancelToken, ActiveOpGuard)> {
        if self
            .running_packs
            .lock()
            .is_ok_and(|g| g.contains(pack_key))
        {
            return Err(LauncherError::new(
                ErrorCode::Busy,
                "Игра уже запущена",
                "Дождитесь завершения игры, прежде чем проверять или обновлять эту сборку.",
            ));
        }
        let mut ops = self.active_ops.lock().map_err(|_| {
            LauncherError::new(ErrorCode::Unknown, "Внутренняя ошибка блокировки", "")
        })?;
        if ops.contains_key(pack_key) {
            return Err(LauncherError::new(
                ErrorCode::Busy,
                "Операция уже выполняется",
                "Дождитесь завершения текущей операции или нажмите «Отменить».",
            ));
        }
        let tok = CancelToken::new();
        ops.insert(pack_key.to_string(), tok.clone());
        Ok((
            tok,
            ActiveOpGuard {
                ops: Arc::clone(&self.active_ops),
                key: pack_key.to_string(),
            },
        ))
    }

    pub async fn library_root(&self, writing: bool) -> AppResult<PathBuf> {
        let cached = self.settings_store.load().await?;
        crate::library::check_root(&self.user_data_dir, Path::new(&cached.install_dir), writing)
    }

    pub async fn lock_library(&self, pack_key: &str, runtime: bool)
        -> AppResult<(std::fs::File, Option<std::fs::File>)>
    {
        let root = self.library_root(true).await?;
        let lease = crate::library::acquire(&root, pack_key, runtime)?;
        crate::recovery::recover(&root.join("instances").join(pack_key))?;
        crate::restore::recover(&root.join("instances").join(pack_key)).await?;
        Ok(lease)
    }

    pub fn pause_download(&self, key: &str, paused: bool) -> bool {
        let Ok(active) = self.active_ops.lock() else { return false };
        let Some(token) = active.get(key) else { return false };
        token.pause(paused);
        true
    }

    pub fn cancel_operation(&self, pack_key: &str) -> bool {
        if let Ok(ops) = self.active_ops.lock() {
            if let Some(tok) = ops.get(pack_key) {
                tok.abort();
                return true;
            }
        }
        false
    }

    pub fn has_active_ops_or_games(&self) -> bool {
        let has_ops = self.active_ops.lock().is_ok_and(|g| !g.is_empty());
        let has_games = self.running_packs.lock().is_ok_and(|g| !g.is_empty());
        has_ops || has_games
    }

    pub async fn get_app_info(&self) -> AppInfo {
        AppInfo {
            version: self.launcher_version.clone(),
            electron: "Tauri 2".to_string(),
            node: "Rust".to_string(),
            platform: if cfg!(windows) {
                "win32".to_string()
            } else if cfg!(target_os = "macos") {
                "darwin".to_string()
            } else {
                "linux".to_string()
            },
            arch: if cfg!(target_arch = "x86_64") {
                "x64".to_string()
            } else if cfg!(target_arch = "aarch64") {
                "arm64".to_string()
            } else {
                std::env::consts::ARCH.to_string()
            },
            total_memory_mb: total_system_memory_mb(),
            user_data_dir: self.user_data_dir.to_string_lossy().into_owned(),
            default_install_dir: crate::storage::game_root(&self.user_data_dir)
                .to_string_lossy()
                .into_owned(),
        }
    }

    pub async fn get_settings(&self) -> AppResult<Settings> {
        self.settings_store.load().await
    }

    pub async fn update_settings(&self, patch: SettingsPatch) -> AppResult<Settings> {
        if patch.install_dir.is_some() && self.has_active_ops_or_games() {
            return Err(LauncherError::new(ErrorCode::Busy, "Папка игр занята",
                "Закройте игру и дождитесь завершения операций перед сменой папки."));
        }
        let route_changed = patch.preferred_route.is_some();
        let discord_changed = patch.discord_rpc_enabled;
        let updated = self.settings_store.update(patch).await?;
        if route_changed {
            self.auth_resolver.invalidate().await;
        }
        if discord_changed.is_some() {
            self.discord_rpc.set_enabled(updated.discord_rpc_enabled);
            if updated.discord_rpc_enabled {
                let any_running = self.running_packs.lock().is_ok_and(|g| !g.is_empty());
                if !any_running {
                    self.discord_rpc.set_launcher_idle();
                }
            }
        }
        Ok(updated)
    }

    async fn preferred_route(&self) -> Option<String> {
        self.settings_store
            .load()
            .await
            .ok()
            .and_then(|s| s.preferred_route)
    }

    pub async fn get_auth_config(&self) -> AuthConfig {
        load_auth_config(&self.user_data_dir).await
    }

    pub async fn get_auth_endpoint_status(&self) -> AuthEndpointStatus {
        let cfg = load_auth_config(&self.user_data_dir).await;
        let pref = self.preferred_route().await;
        self.auth_resolver
            .current_status_with_preference(&cfg, pref.as_deref())
            .await
    }

    pub async fn probe_auth_endpoint(&self) -> AuthEndpointStatus {
        let cfg = load_auth_config(&self.user_data_dir).await;
        let pref = self.preferred_route().await;
        self.auth_resolver
            .resolve_with_preference(&cfg, pref.as_deref(), true)
            .await
            .status
    }

    pub async fn get_active_route(&self) -> ActiveRouteInfo {
        let status = self.get_auth_endpoint_status().await;
        active_route_from_status(&status)
    }

    pub async fn get_site_announcement(&self) -> Option<SiteAnnouncement> {
        let cfg = load_auth_config(&self.user_data_dir).await;
        let pref = self.preferred_route().await;
        self.auth_resolver
            .fetch_site_announcement(&cfg, pref.as_deref())
            .await
    }

    pub async fn get_auth_state(&self) -> AuthState {
        self.auth_store.get_state().await
    }

    pub async fn get_auth_session(&self) -> Option<AuthSession> {
        self.auth_store.get_session().await
    }

    pub async fn auth_login(&self, login: &str, password: &str) -> AppResult<AuthState> {
        let cfg = load_auth_config(&self.user_data_dir).await;
        let pref = self.preferred_route().await;
        self.auth_store
            .login_with_route(&self.auth_resolver, &cfg, pref.as_deref(), login, password)
            .await
    }

    pub async fn auth_validate_or_refresh(&self) -> AppResult<AuthState> {
        let cfg = load_auth_config(&self.user_data_dir).await;
        let pref = self.preferred_route().await;
        self.auth_store
            .validate_or_refresh_with_route(&self.auth_resolver, &cfg, pref.as_deref())
            .await
    }

    pub async fn auth_switch_account(&self, uuid: &str) -> AppResult<AuthSwitchResult> {
        let cfg = load_auth_config(&self.user_data_dir).await;
        let pref = self.preferred_route().await;
        self.auth_store
            .switch_account_with_route(&self.auth_resolver, &cfg, pref.as_deref(), uuid)
            .await
    }

    pub async fn auth_logout(&self, uuid: Option<&str>) -> AppResult<AuthState> {
        let cfg = load_auth_config(&self.user_data_dir).await;
        let pref = self.preferred_route().await;
        self.auth_store
            .logout_with_route(&self.auth_resolver, &cfg, pref.as_deref(), uuid)
            .await
    }

    pub async fn get_profiles(&self) -> AppResult<ProfilesState> {
        self.profile_store.load().await
    }

    pub async fn create_profile(&self, name: &str) -> AppResult<ProfilesState> {
        self.profile_store.create_profile(name).await
    }

    pub async fn rename_profile(&self, id: &str, name: &str) -> AppResult<ProfilesState> {
        self.profile_store.rename_profile(id, name).await
    }

    pub async fn delete_profile(&self, id: &str) -> AppResult<ProfilesState> {
        self.profile_store.delete_profile(id).await
    }

    pub async fn select_profile(&self, id: &str) -> AppResult<ProfilesState> {
        self.profile_store.select_profile(id).await
    }

    pub async fn load_catalog(&self) -> AppResult<CatalogResult> {
        let settings = self.settings_store.load().await?;
        let cancel = CancelToken::new();
        let playtime_map = self.playtime_store.get_all().await;
        let mut cat = self.catalog.lock().await;
        let mut res = cat.load_catalog(&settings, &cancel).await?;

        let running_snap: HashSet<String> = self
            .running_packs
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        for p in &mut res.packs {
            if running_snap.contains(&p.key) {
                p.status = PackStatus::Running;
            }
            if let Some(pt) = playtime_map.get(&p.key) {
                p.playtime_seconds = pt.playtime_seconds;
                p.last_played_at = pt.last_played_at.clone();
            }
            if let Some(entry) = cat.get_entry_mut(&p.key) {
                entry.view.playtime_seconds = p.playtime_seconds;
                entry.view.last_played_at = p.last_played_at.clone();
            }
        }
        Ok(res)
    }

    pub async fn add_custom_repo(
        &self,
        repo_input: &str,
        branch: Option<&str>,
    ) -> AppResult<Settings> {
        let parsed = parse_repo_input(repo_input, branch)?;
        let cur = self.settings_store.load().await?;
        let mut repos: Vec<CustomRepo> = cur
            .custom_repos
            .into_iter()
            .filter(|r| !r.repo.eq_ignore_ascii_case(&parsed.repo))
            .collect();
        repos.push(parsed);
        self.settings_store
            .update(SettingsPatch {
                custom_repos: Some(repos),
                ..Default::default()
            })
            .await
    }

    pub async fn remove_custom_repo(&self, repo: &str) -> AppResult<Settings> {
        let cur = self.settings_store.load().await?;
        let repos: Vec<CustomRepo> = cur
            .custom_repos
            .into_iter()
            .filter(|r| !r.repo.eq_ignore_ascii_case(repo))
            .collect();
        self.settings_store
            .update(SettingsPatch {
                custom_repos: Some(repos),
                ..Default::default()
            })
            .await
    }

    pub async fn instance_dir_for_pack(&self, pack_key: &str) -> AppResult<PathBuf> {
        if check_relative_path(pack_key).is_some() || pack_key.contains('/') {
            return Err(LauncherError::new(
                ErrorCode::ManifestInvalid,
                "Некорректный идентификатор сборки",
                pack_key.to_string(),
            ));
        }
        let settings = self.settings_store.load().await?;
        Ok(Path::new(&settings.install_dir)
            .join("instances")
            .join(pack_key))
    }

    async fn get_loaded_entry(&self, pack_key: &str) -> AppResult<LoadedPackEntry> {
        let cat = self.catalog.lock().await;
        cat.get_entry(pack_key).cloned().ok_or_else(|| {
            LauncherError::new(
                ErrorCode::PackMismatch,
                "Сборка не найдена",
                format!("Сборка «{pack_key}» не загружена в каталоге. Обновите список сборок."),
            )
        })
    }

    async fn update_cached_view(&self, updated: &PackView) {
        let mut cat = self.catalog.lock().await;
        if let Some(entry) = cat.get_entry_mut(&updated.key) {
            entry.view = updated.clone();
        }
    }

    async fn emit_pack_state(&self, view: &PackView) {
        self.update_cached_view(view).await;
        self.emit_state(PackStateEvent {
            pack_key: view.key.clone(),
            status: view.status,
            installed_version: view.installed_version.clone(),
            last_error: view.last_error.clone(),
            conflicts: view.conflicts.clone(),
            warnings: view.warnings.clone(),
            playtime_seconds: view.playtime_seconds,
            last_played_at: view.last_played_at.clone(),
        });
    }

    fn make_sync_progress_cb(&self, pack_key: &str, op: &str, cancellable: bool) -> impl Fn(SyncProgressUpdate) + Send + Sync + Clone + 'static {
        let this = self.clone();
        let key = pack_key.to_string();
        let op = op.to_string();
        move |u: SyncProgressUpdate| {
            this.emit_progress(ProgressEvent {
                pack_key: key.clone(),
                operation: op.clone(),
                stage: u.stage,
                label: u.label,
                bytes_done: u.bytes_done,
                bytes_total: u.bytes_total,
                files_done: u.files_done,
                files_total: u.files_total,
                speed: u.speed,
                cancellable: cancellable && u.stage != Stage::Apply,
            });
        }
    }

    fn make_runtime_progress_cb(
        &self,
        pack_key: &str,
        op: &str,
        cancellable: bool,
    ) -> crate::minecraft_installer::ProgressCallback {
        let this = self.clone();
        let key = pack_key.to_string();
        let op = op.to_string();
        Arc::new(move |u| {
            this.emit_progress(ProgressEvent {
                pack_key: key.clone(),
                operation: op.clone(),
                stage: u.stage,
                label: u.label,
                bytes_done: u.bytes_done,
                bytes_total: u.bytes_total,
                files_done: u.files_done,
                files_total: u.files_total,
                speed: u.speed,
                cancellable,
            });
        })
    }

    pub async fn check_pack(&self, pack_key: &str) -> AppResult<PackView> {
        let (cancel, _guard) = self.acquire_op(pack_key)?;
        let (_pack_lease, _runtime_lease) = self.lock_library(pack_key, false).await?;
        let entry = self.get_loaded_entry(pack_key).await?;
        let settings = self.settings_store.load().await?;
        let instance_dir = self.instance_dir_for_pack(pack_key).await?;

        let mut view = entry.view.clone();
        view.status = PackStatus::Checking;
        view.last_error = None;
        self.emit_pack_state(&view).await;

        self.emit_progress(ProgressEvent {
            pack_key: pack_key.to_string(),
            operation: "check".to_string(),
            stage: Stage::Check,
            label: "Загрузка описания сборки...".to_string(),
            bytes_done: 0,
            bytes_total: 0,
            files_done: 0,
            files_total: 0,
            speed: 0,
            cancellable: true,
        });

        let res: AppResult<PackView> = async {
            let (pack_info, manifest, resolved_server) = {
                let cat = self.catalog.lock().await;
                let (p, m) = cat.fetch_pack_and_manifest(&entry.source_ref, &cancel).await?;
                let srv = cat
                    .resolve_pack_server(&entry.source_ref, &instance_dir, &p, &cancel)
                    .await;
                (p, m, srv)
            };

            let sync_cb = self.make_sync_progress_cb(pack_key, "check", true);
            let plan = plan_pack_sync(&instance_dir, &manifest, false, &cancel, sync_cb).await?;
            let installed_version =
                read_installed_pack_version(&settings.install_dir, pack_key).await;

            view.version = pack_info.version.clone();
            view.name = pack_info.name.clone();
            view.summary = pack_info.summary.clone();
            view.description = pack_info.description.clone();
            view.minecraft = pack_info.minecraft.clone();
            view.loader = pack_info.loader.clone();
            view.recommended_memory_mb = pack_info.recommended_memory_mb;
            view.min_memory_mb = pack_info.min_memory_mb;
            view.server = resolved_server;
            view.installed_version = installed_version.clone();
            view.conflicts = plan.conflicts;
            view.warnings = plan.warnings;
            let pt = self.playtime_store.get(pack_key).await;
            view.playtime_seconds = pt.playtime_seconds;
            view.last_played_at = pt.last_played_at;
            view.status = if !view.conflicts.is_empty() {
                PackStatus::Conflict
            } else if installed_version.is_none() {
                PackStatus::NotInstalled
            } else if installed_version.as_deref() != Some(&manifest.version)
                || !plan.to_download.is_empty()
                || !plan.to_delete.is_empty()
            {
                PackStatus::UpdateAvailable
            } else {
                PackStatus::Ready
            };
            Ok(view.clone())
        }
        .await;

        match res {
            Ok(updated) => {
                self.emit_pack_state(&updated).await;
                Ok(updated)
            }
            Err(e) => {
                if !e.is_cancelled() {
                    view.status = PackStatus::Error;
                    view.last_error = Some(e.to_user_error());
                } else {
                    view.installed_version =
                        read_installed_pack_version(&settings.install_dir, pack_key).await;
                    view.status = if view.installed_version.is_some() {
                        PackStatus::Ready
                    } else {
                        PackStatus::NotInstalled
                    };
                }
                self.emit_pack_state(&view).await;
                Err(e)
            }
        }
    }

    async fn sync_and_prepare_inner(
        &self,
        pack_key: &str,
        op_name: &str,
        resolutions: &HashMap<String, ConflictChoice>,
        full_verify_runtime: bool,
        cancel: &CancelToken,
    ) -> AppResult<(PackView, PackInfoJson, ManifestJson, PreparedRuntime, PathBuf)> {
        let entry = self.get_loaded_entry(pack_key).await?;
        let settings = self.settings_store.load().await?;
        let instance_dir = self.instance_dir_for_pack(pack_key).await?;
        let install_dir = PathBuf::from(&settings.install_dir);

        let mut view = entry.view.clone();
        view.status = PackStatus::Checking;
        view.last_error = None;
        self.emit_pack_state(&view).await;

        self.emit_progress(ProgressEvent {
            pack_key: pack_key.to_string(),
            operation: op_name.to_string(),
            stage: Stage::Check,
            label: "Проверка наличия новой версии сборки...".to_string(),
            bytes_done: 0,
            bytes_total: 0,
            files_done: 0,
            files_total: 0,
            speed: 0,
            cancellable: true,
        });

        // При обычном запуске «Играть»: скачиваем/проверяем файлы ТОЛЬКО если вышла новая версия в релизах
        // (или пользователь явно включил полную проверку / нажал «Проверить» / решает конфликты).
        let can_skip_sync_if_same_version = op_name == "play"
            && resolutions.is_empty()
            && !settings.full_verify_on_launch
            && entry.view.status != PackStatus::UpdateAvailable
            && entry.view.status != PackStatus::Conflict;

        if can_skip_sync_if_same_version {
            let installed_ver = read_installed_pack_version(&settings.install_dir, pack_key).await;
            if let (Some(inst_v), Some(local_manifest)) = (
                installed_ver,
                read_local_manifest(&instance_dir).await,
            ) {
                let info_res = {
                    let cat = self.catalog.lock().await;
                    cat.fetch_pack_info(&entry.source_ref, cancel).await
                };
                match info_res {
                    Ok(latest_info) if latest_info.version == inst_v && latest_info.digest.is_none() => {
                        self.log.info(
                            "launcher",
                            format!(
                                "Сборка {pack_key} (v{inst_v}) соответствует последнему релизу — пропускаем скачивание файлов"
                            ),
                        );
                        let custom_java = settings
                            .pack_overrides
                            .get(pack_key)
                            .and_then(|o| o.java_path.as_deref())
                            .or(settings.java_path.as_deref());
                        let rt_cb = self.make_runtime_progress_cb(pack_key, op_name, true);
                        let rt = ensure_minecraft_and_loader(
                            &self.http,
                            &self.log,
                            &install_dir,
                            &instance_dir,
                            &local_manifest,
                            custom_java,
                            full_verify_runtime,
                            cancel,
                            rt_cb,
                        )
                        .await?;
                        let mut latest_info = latest_info;
                        let resolved_srv = read_local_servers_dat_allowed(&instance_dir)
                            .await
                            .or_else(|| filter_allowed_server(latest_info.server.clone()))
                            .or_else(|| default_pack_server(&latest_info.id));
                        latest_info.server = resolved_srv.clone();

                        let _ = save_local_pack_meta(
                            &instance_dir,
                            &LocalPackMeta {
                                schema_version: 1,
                                pack_key: pack_key.to_string(),
                                source_ref: PackSourceRef {
                                    pack_id: Some(latest_info.id.clone()),
                                    news_path: Some(latest_info.news.clone()),
                                    ..entry.source_ref
                                },
                                pack_info: latest_info.clone(),
                                cover_data_url: view.cover_data_url.clone(),
                            },
                        )
                        .await;
                        view.version = latest_info.version.clone();
                        view.name = latest_info.name.clone();
                        view.summary = latest_info.summary.clone();
                        view.description = latest_info.description.clone();
                        view.server = resolved_srv;
                        view.installed_version = Some(inst_v);
                        view.conflicts.clear();
                        view.status = PackStatus::Ready;
                        return Ok((view, latest_info, local_manifest, rt, instance_dir));
                    }
                    Err(err)
                        if matches!(err.code, ErrorCode::Offline | ErrorCode::GithubUnavailable) =>
                    {
                        self.log.warn(
                            "launcher",
                            format!("Офлайн-запуск {pack_key} (GitHub недоступен)"),
                        );
                        let custom_java = settings
                            .pack_overrides
                            .get(pack_key)
                            .and_then(|o| o.java_path.as_deref())
                            .or(settings.java_path.as_deref());
                        let rt_cb = self.make_runtime_progress_cb(pack_key, op_name, true);
                        let rt = ensure_minecraft_and_loader(
                            &self.http,
                            &self.log,
                            &install_dir,
                            &instance_dir,
                            &local_manifest,
                            custom_java,
                            false,
                            cancel,
                            rt_cb,
                        )
                        .await?;
                        view.status = PackStatus::Ready;
                        view.warnings = vec![
                            "Запуск в офлайн-режиме: не удалось проверить обновления на GitHub."
                                .to_string(),
                        ];
                        return Ok((view, entry.pack_info, local_manifest, rt, instance_dir));
                    }
                    Ok(latest_info) => {
                        self.log.info(
                            "launcher",
                            format!(
                                "Обнаружен новый релиз {pack_key}: v{inst_v} -> v{}, начинаем обновление",
                                latest_info.version
                            ),
                        );
                    }
                    Err(err) => return Err(err),
                }
            }
        }

        let (pack_info, manifest, plan) = {
            let fetch_res = {
                let cat = self.catalog.lock().await;
                cat.fetch_pack_and_manifest(&entry.source_ref, cancel).await
            };
            match fetch_res {
                Ok((p, m)) => {
                    let sync_cb = self.make_sync_progress_cb(pack_key, op_name, true);
                    let pl = plan_pack_sync(
                        &instance_dir,
                        &m,
                        settings.full_verify_on_launch,
                        cancel,
                        sync_cb,
                    )
                    .await?;
                    (p, m, pl)
                }
                Err(err) => {
                    // В режиме play: если нет сети и сборка уже установлена, разрешаем офлайн-запуск!
                    if op_name == "play"
                        && matches!(err.code, ErrorCode::Offline | ErrorCode::GithubUnavailable)
                        && read_installed_pack_version(&settings.install_dir, pack_key)
                            .await
                            .is_some()
                    {
                        if let Some(local_manifest) = read_local_manifest(&instance_dir).await {
                            self.log.warn(
                                "launcher",
                                format!("Офлайн-запуск {pack_key} (GitHub недоступен)"),
                            );
                            let custom_java = settings
                                .pack_overrides
                                .get(pack_key)
                                .and_then(|o| o.java_path.as_deref())
                                .or(settings.java_path.as_deref());
                            let rt_cb = self.make_runtime_progress_cb(pack_key, op_name, true);
                            let rt = ensure_minecraft_and_loader(
                                &self.http,
                                &self.log,
                                &install_dir,
                                &instance_dir,
                                &local_manifest,
                                custom_java,
                                false,
                                cancel,
                                rt_cb,
                            )
                            .await?;
                            view.status = PackStatus::Ready;
                            view.warnings = vec![
                                "Запуск в офлайн-режиме: не удалось проверить обновления на GitHub."
                                    .to_string(),
                            ];
                            return Ok((view, entry.pack_info, local_manifest, rt, instance_dir));
                        }
                    }
                    return Err(err);
                }
            }
        };

        // Проверяем конфликты
        let unresolved: Vec<_> = plan
            .conflicts
            .iter()
            .filter(|c| !resolutions.contains_key(&c.path))
            .cloned()
            .collect();
        if !unresolved.is_empty() {
            view.conflicts = plan.conflicts;
            view.warnings = plan.warnings;
            view.status = PackStatus::Conflict;
            self.emit_pack_state(&view).await;
            return Err(
                LauncherError::new(
                    ErrorCode::Conflict,
                    "Требуется решение по изменённым файлам",
                    format!(
                        "Обнаружены изменённые файлы ({}). Выберите действие для каждого файла.",
                        unresolved.len()
                    ),
                )
                .with_hint("Отметьте «Заменить» (с резервной копией) или «Оставить»."),
            );
        }

        let needs_apply = !plan.to_download.is_empty()
            || !plan.to_delete.is_empty()
            || !plan.conflicts.is_empty()
            || read_pack_state(&instance_dir)
                .await
                .is_none_or(|s| s.version != manifest.version);

        view.warnings = plan.warnings.clone();

        if needs_apply {
            view.status = PackStatus::Downloading;
            self.emit_pack_state(&view).await;

            let apply_cb = self.make_sync_progress_cb(pack_key, op_name, true);
            let _next_state = apply_pack_sync(
                &self.http,
                &self.log,
                &instance_dir,
                &manifest,
                plan,
                resolutions,
                Some(crate::update_preview::Request {
                    gate: &self.preview,
                    name: &pack_info.name,
                    profile: &self.user_data_dir,
                    root: &install_dir,
                }),
                cancel,
                apply_cb,
            )
            .await?;
        }

        let custom_java = settings
            .pack_overrides
            .get(pack_key)
            .and_then(|o| o.java_path.as_deref())
            .or(settings.java_path.as_deref());
        let rt_cb = self.make_runtime_progress_cb(pack_key, op_name, true);
        let rt = ensure_minecraft_and_loader(
            &self.http,
            &self.log,
            &install_dir,
            &instance_dir,
            &manifest,
            custom_java,
            full_verify_runtime || settings.full_verify_on_launch,
            cancel,
            rt_cb,
        )
        .await?;

        let mut pack_info = pack_info;
        let resolved_srv = {
            let cat = self.catalog.lock().await;
            cat.resolve_pack_server(&entry.source_ref, &instance_dir, &pack_info, cancel)
                .await
        };
        pack_info.server = resolved_srv.clone();

        let _ = save_local_pack_meta(
            &instance_dir,
            &LocalPackMeta {
                schema_version: 1,
                pack_key: pack_key.to_string(),
                source_ref: PackSourceRef {
                    pack_id: Some(pack_info.id.clone()),
                    news_path: Some(pack_info.news.clone()),
                    ..entry.source_ref
                },
                pack_info: pack_info.clone(),
                cover_data_url: view.cover_data_url.clone(),
            },
        )
        .await;

        view.version = pack_info.version.clone();
        view.server = resolved_srv;
        view.installed_version = Some(manifest.version.clone());
        let pt = self.playtime_store.get(pack_key).await;
        view.playtime_seconds = pt.playtime_seconds;
        view.last_played_at = pt.last_played_at;
        view.conflicts.clear();
        view.status = PackStatus::Ready;
        Ok((view, pack_info, manifest, rt, instance_dir))
    }

    pub async fn repair_pack(&self, pack_key: &str) -> AppResult<RepairPackResult> {
        let (cancel, _guard) = self.acquire_op(pack_key)?;
        let (_pack_lease, _runtime_lease) = self.lock_library(pack_key, true).await?;
        let entry = self.get_loaded_entry(pack_key).await?;
        let settings = self.settings_store.load().await?;
        let instance_dir = self.instance_dir_for_pack(pack_key).await?;
        let install_dir = PathBuf::from(&settings.install_dir);

        let mut view = entry.view.clone();
        let prev_pt = self.playtime_store.get(pack_key).await;
        view.playtime_seconds = prev_pt.playtime_seconds;
        view.last_played_at = prev_pt.last_played_at;
        view.status = PackStatus::Checking;
        view.last_error = None;
        self.emit_pack_state(&view).await;

        self.emit_progress(ProgressEvent {
            pack_key: pack_key.to_string(),
            operation: "verify".to_string(),
            stage: Stage::Verify,
            label: "Загрузка манифеста для проверки целостности...".to_string(),
            bytes_done: 0,
            bytes_total: 0,
            files_done: 0,
            files_total: 0,
            speed: 0,
            cancellable: true,
        });

        let res: AppResult<RepairPackResult> = async {
            let fetched = {
                let cat = self.catalog.lock().await;
                cat.fetch_pack_and_manifest(&entry.source_ref, &cancel).await
            };
            let manifest = match fetched {
                Ok((_, m)) => m,
                Err(err) => {
                    if !matches!(err.code, ErrorCode::Offline | ErrorCode::GithubUnavailable){return Err(err)}
                    if let Some(local_m) = read_local_manifest(&instance_dir).await {
                        self.log.warn(
                            "repair",
                            format!("Используется локальный манифест для ремонта {pack_key}: {err}"),
                        );
                        local_m
                    } else {
                        return Err(err);
                    }
                }
            };

            let sync_cb = self.make_sync_progress_cb(pack_key, "verify", true);
            let plan = plan_pack_repair(&instance_dir, &manifest, &cancel, sync_cb).await?;
            let total_checked = manifest.files.len();
            let repaired_files = plan.to_download.len();

            if repaired_files > 0 || read_pack_state(&instance_dir).await.is_none() {
                view.status = PackStatus::Downloading;
                self.emit_pack_state(&view).await;
                let apply_cb = self.make_sync_progress_cb(pack_key, "verify", true);
                let _ = apply_pack_sync(
                    &self.http,
                    &self.log,
                    &instance_dir,
                    &manifest,
                    plan,
                    &HashMap::new(),
                    Some(crate::update_preview::Request {
                        gate: &self.preview, name: &view.name,
                        profile: &self.user_data_dir, root: &install_dir,
                    }),
                    &cancel,
                    apply_cb,
                )
                .await?;
            }

            let custom_java = settings
                .pack_overrides
                .get(pack_key)
                .and_then(|o| o.java_path.as_deref())
                .or(settings.java_path.as_deref());
            let rt_cb = self.make_runtime_progress_cb(pack_key, "verify", true);
            let _rt = ensure_minecraft_and_loader(
                &self.http,
                &self.log,
                &install_dir,
                &instance_dir,
                &manifest,
                custom_java,
                true,
                &cancel,
                rt_cb,
            )
            .await?;

            view.installed_version = Some(manifest.version.clone());
            view.conflicts.clear();
            view.status = PackStatus::Ready;
            self.log.info(
                "repair",
                format!(
                    "Мягкий ремонт {pack_key} завершён: проверено {total_checked}, восстановлено {repaired_files}"
                ),
            );
            Ok(RepairPackResult {
                pack: view.clone(),
                repaired_files,
                total_checked,
            })
        }
        .await;

        match res {
            Ok(out) => {
                self.emit_pack_state(&out.pack).await;
                Ok(out)
            }
            Err(e) => {
                if !e.is_cancelled() {
                    view.status = PackStatus::Error;
                    view.last_error = Some(e.to_user_error());
                } else {
                    view.installed_version =
                        read_installed_pack_version(&settings.install_dir, pack_key).await;
                    view.status = if view.installed_version.is_some() {
                        PackStatus::Ready
                    } else {
                        PackStatus::NotInstalled
                    };
                }
                self.emit_pack_state(&view).await;
                Err(e)
            }
        }
    }

    pub async fn install_pack(
        &self,
        pack_key: &str,
        resolutions: HashMap<String, ConflictChoice>,
    ) -> AppResult<PackView> {
        let (cancel, _guard) = self.acquire_op(pack_key)?;
        let (_pack_lease, _runtime_lease) = self.lock_library(pack_key, true).await?;
        let prev_entry = self.get_loaded_entry(pack_key).await?;
        let mut fallback_view = prev_entry.view.clone();

        match self
            .sync_and_prepare_inner(pack_key, "install", &resolutions, false, &cancel)
            .await
        {
            Ok((view, _, _, _, _)) => {
                self.emit_pack_state(&view).await;
                Ok(view)
            }
            Err(e) => {
                if e.code != ErrorCode::Conflict {
                    if e.is_cancelled() {
                        let settings = self.settings_store.load().await.ok();
                        let inst = settings.and_then(|s| {
                            tokio::task::block_in_place(|| {
                                let p = Path::new(&s.install_dir)
                                    .join("instances")
                                    .join(pack_key)
                                    .join(".abilauncher")
                                    .join("state.json");
                                p.exists().then_some(true)
                            })
                        });
                        fallback_view.status = if inst.is_some() {
                            PackStatus::UpdateAvailable
                        } else {
                            PackStatus::NotInstalled
                        };
                    } else {
                        fallback_view.status = PackStatus::Error;
                        fallback_view.last_error = Some(e.to_user_error());
                    }
                    self.emit_pack_state(&fallback_view).await;
                }
                Err(e)
            }
        }
    }

    pub async fn play_pack(&self, pack_key: &str, options: PlayOptions) -> AppResult<PackView> {
        let (cancel, _guard) = self.acquire_op(pack_key)?;
        let (game_lease, _runtime_lease) = self.lock_library(pack_key, true).await?;
        let auth_cfg = load_auth_config(&self.user_data_dir).await;
        let pref_route = self.preferred_route().await;
        let auth_state = self
            .auth_store
            .validate_or_refresh_with_route(&self.auth_resolver, &auth_cfg, pref_route.as_deref())
            .await?;
        let Some(session) = auth_state
            .active_session()
            .filter(|s| !s.expired)
            .cloned()
        else {
            let expired = auth_state.active_session().is_some_and(|s| s.expired);
            return Err(
                LauncherError::new(
                    ErrorCode::NoProfile,
                    if expired {
                        "Сессия аккаунта истекла"
                    } else {
                        "Требуется вход в аккаунт"
                    },
                    if expired {
                        "Войдите повторно с паролем выбранного аккаунта перед запуском игры."
                    } else {
                        "Войдите под логином/email и паролем вашего аккаунта перед запуском игры."
                    },
                )
                .with_hint("Откройте окно входа в левой нижней панели."),
            );
        };
        let profile = Profile {
            id: session.uuid.clone(),
            name: session.username.clone(),
            uuid: session.uuid.clone(),
            created_at: String::new(),
        };

        let prev_entry = self.get_loaded_entry(pack_key).await?;
        let mut fallback_view = prev_entry.view.clone();
        let resolutions = options.resolutions.unwrap_or_default();

        let prepared = self
            .sync_and_prepare_inner(pack_key, "play", &resolutions, false, &cancel)
            .await;

        let (mut view, pack_info, launch_manifest, runtime, instance_dir) = match prepared {
            Ok(v) => v,
            Err(e) => {
                if e.code != ErrorCode::Conflict {
                    if !e.is_cancelled() {
                        fallback_view.status = PackStatus::Error;
                        fallback_view.last_error = Some(e.to_user_error());
                    }
                    self.emit_pack_state(&fallback_view).await;
                }
                return Err(e);
            }
        };

        let settings = self.settings_store.load().await?;
        let ov = settings.pack_overrides.get(pack_key);

        let memory_mb = ov
            .and_then(|o| o.memory_mb)
            .or(settings.default_memory_mb)
            .unwrap_or_else(|| {
                let def = compute_default_memory_mb(total_system_memory_mb());
                pack_info.recommended_memory_mb.max(def)
            });

        let extra_jvm = ov
            .and_then(|o| o.extra_jvm_args.as_deref())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                (!settings.extra_jvm_args.trim().is_empty()).then_some(settings.extra_jvm_args.as_str())
            });

        let jvm_preset = ov
            .and_then(|o| o.jvm_preset.as_deref())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| settings.jvm_preset.as_deref().filter(|s| !s.trim().is_empty()));

        let auto_join = options.join_server.unwrap_or(false);

        view.status = PackStatus::Launching;
        self.emit_pack_state(&view).await;
        self.emit_progress(ProgressEvent {
            pack_key: pack_key.to_string(),
            operation: "play".to_string(),
            stage: Stage::Launch,
            label: "Проверка модуля авторизации".to_string(),
            bytes_done: 0,
            bytes_total: 0,
            files_done: 0,
            files_total: 0,
            speed: 0,
            cancellable: false,
        });

        let ep = self
            .auth_resolver
            .resolve_with_preference(&auth_cfg, pref_route.as_deref(), false)
            .await;
        let agent_path = ensure_authlib_injector(
            &ep,
            &self.http,
            &runtime.shared_dir,
            &self.log,
            &cancel,
        )
        .await?;

        self.emit_progress(ProgressEvent {
            pack_key: pack_key.into(), operation:"play".into(), stage: Stage::Launch,
            label: if options.safe_mode==Some(true) {"Запуск без дополнительных модов"} else {"Запуск Java"}.into(),
            bytes_done:0, bytes_total:0,files_done:0,files_total:0,speed:0,cancellable:false,
        });
        let yggdrasil_auth = Some(YggdrasilLaunchAuth {
            access_token: &session.access_token,
            authlib_injector_path: &agent_path,
            yggdrasil_url: &ep.status.active_yggdrasil_url,
        });

        let safe_mods = if options.safe_mode.unwrap_or(false) {
            let mut managed = Self::managed_paths_set(&instance_dir).await;
            managed.extend(launch_manifest.files.iter().map(|f| f.path.to_ascii_lowercase()));
            match crate::recovery::disable(&instance_dir, &managed) {
                Ok(guard) => Some(guard),
                Err(e) => {
                    view.status = PackStatus::Error;
                    view.last_error = Some(e.to_user_error());
                    self.emit_pack_state(&view).await;
                    return Err(e);
                }
            }
        } else { None };
        let this_start = self.clone();
        let key_start = pack_key.to_string();
        let pack_name_start = view.name.clone();
        let mut start_view = view.clone();

        let successful_root=(!options.safe_mode.unwrap_or(false)).then(||instance_dir.clone());
        let this_exit = self.clone();
        let key_exit = pack_key.to_string();
        let exit_view_template = view.clone();

        if let Err(e) = launch_game(
            &self.log,
            pack_key,
            &view.name,
            &runtime,
            &instance_dir,
            &profile,
            memory_mb,
            ov.and_then(|o|o.resolution.as_ref()).unwrap_or(&settings.resolution),
            extra_jvm,
            jvm_preset,
            pack_info.server.as_ref(),
            auto_join,
            &self.launcher_version,
            yggdrasil_auth,
            move |jvm| {
                if let Ok(mut games) = this_start.live_games.lock() {
                    games.insert(key_start.clone(), jvm.clone());
                }
                if let Ok(mut rp) = this_start.running_packs.lock() {
                    rp.insert(key_start.clone());
                }
                if let Ok(mut crashes) = this_start.last_crash_reports.lock() {
                    crashes.remove(&key_start);
                }
                #[cfg(windows)]
                tokio::spawn(crate::hang_watch::watch(this_start.clone(), key_start.clone(), jvm, session.uuid.clone()));
                this_start.discord_rpc.set_playing(pack_name_start);
                start_view.status = PackStatus::Running;
                let this2 = this_start.clone();
                let ev = GameEvent {
                    pack_key: key_start,
                    state: "started".to_string(),
                    exit_code: None,
                    crash_report: None,
                    crash_report_path: None,
                };
                tokio::spawn(async move {
                    this2.emit_pack_state(&start_view).await;
                    this2.emit_game(ev);
                });
            },
            move |report| {
                // Keep the pack locked until the game exits, even after play_pack returns.
                drop(safe_mods);
                if let Ok(mut games) = this_exit.live_games.lock() {
                    games.remove(&key_exit);
                }
                if let Some(smart) = &report.smart_crash {
                    if let Ok(mut crashes) = this_exit.last_crash_reports.lock() {
                        crashes.insert(key_exit.clone(), smart.clone());
                    }
                }
                let any_still_running = if let Ok(mut rp) = this_exit.running_packs.lock() {
                    rp.remove(&key_exit);
                    !rp.is_empty()
                } else {
                    false
                };
                if !any_still_running {
                    this_exit.discord_rpc.set_launcher_idle();
                }

                let mut next_view = exit_view_template;
                next_view.status = PackStatus::Ready;
                let this2 = this_exit.clone();
                tokio::spawn(async move {
                    if let Ok(updated_pt) = this2
                        .playtime_store
                        .record_session(&report.pack_key, report.duration_seconds, report.started_at_iso)
                        .await
                    {
                        next_view.playtime_seconds = updated_pt.playtime_seconds;
                        next_view.last_played_at = updated_pt.last_played_at;
                    }
                    if report.exit_code==Some(0)&&report.smart_crash.is_none(){
                        if let Some(root)=successful_root { let _=crate::vault::mark_success(root).await; }
                    }
                    if let Some(smart) = report.smart_crash {
                        this2.emit_crash(smart);
                    }
                    drop(game_lease);
                    this2.emit_pack_state(&next_view).await;
                    this2.emit_game(GameEvent {
                        pack_key: report.pack_key,
                        state: "exited".to_string(),
                        exit_code: report.exit_code,
                        crash_report: report.legacy_crash_report,
                        crash_report_path: report.legacy_crash_report_path,
                    });
                });
            },
        )
        .await
        {
            view.status = PackStatus::Error;
            view.last_error = Some(e.to_user_error());
            self.emit_pack_state(&view).await;
            return Err(e);
        }

        view.status = PackStatus::Running;
        Ok(view)
    }

    pub async fn play_stats(&self) -> [u64; 3] {
        let now=chrono::Utc::now().timestamp();
        let mut totals=[0_u64;3];
        for record in self.playtime_store.get_all().await.into_values() {
            totals[2]=totals[2].saturating_add(record.sessions);
            for (start,duration) in record.recent {
                for (i,days) in [7,30].iter().enumerate() {
                    let end=start.saturating_add(duration.min(i64::MAX as u64) as i64).min(now);
                    let seconds=(end-start.max(now-days*86400)).max(0);
                    totals[i]=totals[i].saturating_add(seconds as u64);
                }
            }
        }
        totals
    }

    pub async fn list_java(&self) -> AppResult<Vec<JavaInfoView>> {
        let settings = self.settings_store.load().await?;
        Ok(discover_java_installations(Path::new(&settings.install_dir)).await)
    }

    pub async fn test_java(&self, java_path: &str) -> AppResult<JavaInfoView> {
        probe_java_executable(Path::new(java_path)).await
    }

    pub async fn ping_server(&self, host: &str, port: Option<u16>) -> ServerStatus {
        ping_minecraft_server(host, port, 4000).await
    }

    pub async fn load_news(&self) -> AppResult<NewsResult> {
        let cancel = CancelToken::new();
        let cat = self.catalog.lock().await;
        cat.load_news(&cancel).await
    }

    pub async fn get_latest_crash_report(&self, pack_key: &str) -> AppResult<Option<CrashFileReportView>> {
        Ok(self.get_last_crash_report(pack_key).and_then(|report| report.session_file))
    }

    pub fn get_last_crash_report(&self, pack_key: &str) -> Option<CrashReportView> {
        self.last_crash_reports
            .lock()
            .ok()
            .and_then(|g| g.get(pack_key).cloned())
    }

    fn addon_folder_name(category: PackAddonCategory) -> &'static str {
        match category {
            PackAddonCategory::Mod => "mods",
            PackAddonCategory::Shader => "shaderpacks",
            PackAddonCategory::Resourcepack => "resourcepacks",
        }
    }

    fn validate_addon_filename(file_name: &str) -> AppResult<&str> {
        let trimmed = file_name.trim();
        if check_relative_path(trimmed).is_some()
            || trimmed == "."
            || trimmed == ".."
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains('\0')
        {
            return Err(LauncherError::new(
                ErrorCode::Filesystem,
                "Некорректное имя файла",
                format!("Имя «{file_name}» содержит недопустимые символы."),
            ));
        }
        Ok(trimmed)
    }

    fn format_addon_display_name(file_name: &str) -> String {
        let mut s = file_name.to_string();
        for suffix in [".disabled", ".jar", ".zip"] {
            if s.to_ascii_lowercase().ends_with(suffix) {
                let new_len = s.len() - suffix.len();
                s.truncate(new_len);
            }
        }
        let cleaned = s.replace(['_', '-'], " ");
        let compact: Vec<&str> = cleaned.split_whitespace().collect();
        if compact.is_empty() {
            file_name.to_string()
        } else {
            compact.join(" ")
        }
    }

    fn is_valid_addon_entry(category: PackAddonCategory, file_name: &str, is_dir: bool) -> bool {
        let lower = file_name.to_ascii_lowercase();
        let base = lower.strip_suffix(".disabled").unwrap_or(&lower);
        match category {
            PackAddonCategory::Mod => !is_dir && base.ends_with(".jar"),
            PackAddonCategory::Shader | PackAddonCategory::Resourcepack => {
                base.ends_with(".zip") || is_dir
            }
        }
    }

    pub(crate) async fn managed_paths_set(instance_dir: &Path) -> HashSet<String> {
        let mut set = HashSet::new();
        if let Some(state) = read_pack_state(instance_dir).await {
            for rel in state.managed.keys() {
                set.insert(rel.replace('\\', "/").to_ascii_lowercase());
            }
        }
        set
    }

    pub async fn list_pack_content(&self, pack_key: &str) -> AppResult<PackContentView> {
        let instance_dir = self.instance_dir_for_pack(pack_key).await?;
        let instance_exists = tokio::fs::try_exists(&instance_dir).await.unwrap_or(false);
        if !instance_exists {
            return Ok(PackContentView {
                addons: Vec::new(),
                backups: Vec::new(),
                history: vec![],
                instance_exists: false,
            });
        }

        let managed = Self::managed_paths_set(&instance_dir).await;
        let mut addons = Vec::new();

        for category in [
            PackAddonCategory::Mod,
            PackAddonCategory::Shader,
            PackAddonCategory::Resourcepack,
        ] {
            let folder = Self::addon_folder_name(category);
            let dir_path = instance_dir.join(folder);
            let Ok(mut rd) = tokio::fs::read_dir(&dir_path).await else {
                continue;
            };
            while let Ok(Some(entry)) = rd.next_entry().await {
                let Ok(meta) = entry.metadata().await else {
                    continue;
                };
                let file_name = entry.file_name().to_string_lossy().into_owned();
                if !Self::is_valid_addon_entry(category, &file_name, meta.is_dir()) {
                    continue;
                }
                let lower = file_name.to_ascii_lowercase();
                let enabled = !lower.ends_with(".disabled");
                let active_name = if enabled {
                    file_name.as_str()
                } else {
                    &file_name[..file_name.len() - ".disabled".len()]
                };
                let rel_key = format!("{folder}/{active_name}").to_ascii_lowercase();
                let source = if managed.contains(&rel_key) {
                    PackAddonSource::Pack
                } else {
                    PackAddonSource::User
                };

                let entry_path = entry.path();
                let is_file = meta.is_file();
                addons.push(PackAddonItem {
                    name: Self::format_addon_display_name(&file_name),
                    file_name,
                    category,
                    source,
                    enabled,
                    size_bytes: if is_file { meta.len() } else { 0 },
                    mod_id: None,
                    version: None,
                    author: None,
                    description: None,
                    pack_format: None,
                    loader_hint: None, dependencies: vec![], provides: vec![], game_range: None,
                });
                let _ = entry_path;
            }
        }

        // Безопасно читаем метаданные JAR/ZIP без исполнения кода (в отдельном blocking-потоке).
        // Read the full enabled mod set so dependencies after item 500 are visible.
        let scan_targets: Vec<(usize, PathBuf, PackAddonCategory)> = addons
            .iter()
            .enumerate()
            .filter(|(_, a)| a.size_bytes > 0)
            .map(|(i, a)| {
                let path = instance_dir
                    .join(Self::addon_folder_name(a.category))
                    .join(&a.file_name);
                (i, path, a.category)
            })
            .collect();
        if !scan_targets.is_empty() {
            if let Ok(parsed) = tokio::task::spawn_blocking(move || {
                scan_targets
                    .into_iter()
                    .map(|(idx, path, cat)| (idx, crate::addon_meta::read_addon_meta(&path, cat)))
                    .collect::<Vec<_>>()
            })
            .await
            {
                for (idx, meta) in parsed {
                    if let Some(item) = addons.get_mut(idx) {
                        if let Some(dn) = meta.display_name {
                            if !dn.is_empty() {
                                item.name = dn;
                            }
                        }
                        item.mod_id = meta.mod_id;
                        item.version = meta.version;
                        item.author = meta.author;
                        item.description = meta.description;
                        item.pack_format = meta.pack_format;
                        item.loader_hint = meta.loader_hint;
                        item.dependencies=meta.dependencies;
                        item.provides=meta.provides;
                        item.game_range=meta.game_range;
                    }
                }
            }
        }

        addons.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });

        let mut backups = Vec::new();
        let backups_dir = instance_dir.join(LAUNCHER_META_DIR).join("backups");
        if let Ok(mut rd) = tokio::fs::read_dir(&backups_dir).await {
            while let Ok(Some(entry)) = rd.next_entry().await {
                let Ok(meta) = entry.metadata().await else {
                    continue;
                };
                if !meta.is_dir() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                let modified_at = meta
                    .modified()
                    .ok()
                    .map(|t| {
                        let dt: chrono::DateTime<chrono::Utc> = t.into();
                        dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
                    })
                    .unwrap_or_default();
                let mut files_count = 0usize;
                let mut size_bytes = 0u64;
                let mut stack = vec![entry.path()];
                while let Some(cur) = stack.pop() {
                    if let Ok(mut sub) = tokio::fs::read_dir(&cur).await {
                        while let Ok(Some(child)) = sub.next_entry().await {
                            if let Ok(cm) = child.metadata().await {
                                if cm.is_dir() {
                                    stack.push(child.path());
                                } else if cm.is_file() {
                                    files_count += 1;
                                    size_bytes = size_bytes.saturating_add(cm.len());
                                }
                            }
                        }
                    }
                }
                backups.push(PackBackupItem {
                    name,
                    modified_at,
                    files_count,
                    size_bytes,
                });
            }
        }
        backups.sort_by(|a, b| b.modified_at.cmp(&a.modified_at));

        Ok(PackContentView {
            addons,
            backups,
            history: crate::pack_updater::mod_history(&instance_dir).await,
            instance_exists: true,
        })
    }

    pub async fn toggle_pack_addon(
        &self,
        pack_key: &str,
        category: PackAddonCategory,
        file_name: &str,
    ) -> AppResult<PackContentView> {
        let (_cancel, _guard) = self.acquire_op(pack_key)?;
        let (_pack_lease, _runtime_lease) = self.lock_library(pack_key, false).await?;
        let safe_name = Self::validate_addon_filename(file_name)?;
        let instance_dir = self.instance_dir_for_pack(pack_key).await?;
        let folder = Self::addon_folder_name(category);
        let managed = Self::managed_paths_set(&instance_dir).await;
        let active_name = if safe_name.to_ascii_lowercase().ends_with(".disabled") {
            &safe_name[..safe_name.len() - ".disabled".len()]
        } else {
            safe_name
        };
        let rel_key = format!("{folder}/{active_name}").to_ascii_lowercase();
        if managed.contains(&rel_key) {
            return Err(LauncherError::new(
                ErrorCode::Filesystem,
                "Файл защищён манифестом сборки",
                "Основные файлы сборки нельзя отключать, чтобы сохранить совместимость с сервером.",
            ));
        }

        let dir_path = instance_dir.join(folder);
        let src = dir_path.join(safe_name);
        crate::fsutil::assert_real_inside(&instance_dir, &src).await?;
        if !tokio::fs::try_exists(&src).await.unwrap_or(false) {
            return Err(LauncherError::new(
                ErrorCode::Filesystem,
                "Файл не найден",
                format!("Файл «{safe_name}» не существует в папке {folder}/."),
            ));
        }

        let target_name = if safe_name.to_ascii_lowercase().ends_with(".disabled") {
            safe_name[..safe_name.len() - ".disabled".len()].to_string()
        } else {
            format!("{safe_name}.disabled")
        };
        let dst = dir_path.join(&target_name);
        if tokio::fs::symlink_metadata(&dst).await.is_ok() {
            return Err(LauncherError::new(ErrorCode::Conflict, "Файл уже существует", target_name));
        }
        tokio::fs::rename(&src, &dst).await?;
        self.list_pack_content(pack_key).await
    }

    pub async fn delete_pack_addon(
        &self,
        pack_key: &str,
        category: PackAddonCategory,
        file_name: &str,
    ) -> AppResult<PackContentView> {
        let (_cancel, _guard) = self.acquire_op(pack_key)?;
        let (_pack_lease, _runtime_lease) = self.lock_library(pack_key, false).await?;
        let safe_name = Self::validate_addon_filename(file_name)?;
        let instance_dir = self.instance_dir_for_pack(pack_key).await?;
        let folder = Self::addon_folder_name(category);
        let managed = Self::managed_paths_set(&instance_dir).await;
        let active_name = if safe_name.to_ascii_lowercase().ends_with(".disabled") {
            &safe_name[..safe_name.len() - ".disabled".len()]
        } else {
            safe_name
        };
        let rel_key = format!("{folder}/{active_name}").to_ascii_lowercase();
        if managed.contains(&rel_key) {
            return Err(LauncherError::new(
                ErrorCode::Filesystem,
                "Файл защищён манифестом сборки",
                "Нельзя удалить обязательный файл из основы сборки.",
            ));
        }

        let target = instance_dir.join(folder).join(safe_name);
        crate::fsutil::assert_real_inside(&instance_dir, &target).await?;
        if let Ok(meta) = tokio::fs::metadata(&target).await {
            if meta.is_dir() {
                tokio::fs::remove_dir_all(&target).await?;
            } else {
                tokio::fs::remove_file(&target).await?;
            }
        }
        self.list_pack_content(pack_key).await
    }

    pub async fn import_pack_addons(
        &self,
        pack_key: &str,
        category: PackAddonCategory,
        source_paths: Vec<PathBuf>,
    ) -> AppResult<PackContentView> {
        let (_cancel, _guard) = self.acquire_op(pack_key)?;
        let (_pack_lease, _runtime_lease) = self.lock_library(pack_key, false).await?;
        let instance_dir = self.instance_dir_for_pack(pack_key).await?;
        let folder = Self::addon_folder_name(category);
        let dest_dir = instance_dir.join(folder);
        crate::fsutil::assert_real_inside(&instance_dir, &dest_dir.join("entry")).await?;
        ensure_dir(&dest_dir).await?;
        let managed = Self::managed_paths_set(&instance_dir).await;

        for src in source_paths {
            let Some(name_os) = src.file_name() else {
                continue;
            };
            let name = name_os.to_string_lossy().into_owned();
            let safe_name = Self::validate_addon_filename(&name)?;
            let dst = dest_dir.join(safe_name);
            let lower = safe_name.to_ascii_lowercase();
            let active = lower.strip_suffix(".disabled").unwrap_or(&lower);
            if !Self::is_valid_addon_entry(category, safe_name, false)
                || !tokio::fs::symlink_metadata(&src).await?.is_file()
                || managed.contains(&format!("{folder}/{active}"))
            {
                return Err(LauncherError::new(ErrorCode::Filesystem, "Нельзя импортировать файл",
                    format!("«{safe_name}» не подходит для этой папки или входит в основу сборки.")));
            }
            let mut input = tokio::fs::File::open(&src).await?;
            let mut output = tokio::fs::File::create_new(&dst).await.map_err(|err| {
                if err.kind() == std::io::ErrorKind::AlreadyExists {
                    LauncherError::new(ErrorCode::Conflict, "Файл уже существует",
                        format!("«{safe_name}» сохранён без изменений. Переименуйте импортируемый файл."))
                } else { err.into() }
            })?;
            let result: std::io::Result<()> = async {
                tokio::io::copy(&mut input, &mut output).await?;
                output.sync_all().await
            }.await;
            if let Err(err) = result {
                drop(output);
                let _ = tokio::fs::remove_file(&dst).await;
                return Err(err.into());
            }
        }
        self.list_pack_content(pack_key).await
    }

    pub(crate) async fn resolve_backup_dir(
        instance_dir: &Path,
        backup_name: &str,
    ) -> AppResult<PathBuf> {
        let trimmed = backup_name.trim();
        if trimmed.is_empty()
            || trimmed == "."
            || trimmed == ".."
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains(':')
            || trimmed.contains('\0')
        {
            return Err(LauncherError::new(
                ErrorCode::Filesystem,
                "Некорректное имя резервной копии",
                format!("Имя «{backup_name}» содержит недопустимые символы."),
            ));
        }
        let backups_root = instance_dir.join(LAUNCHER_META_DIR).join("backups");
        let candidate = backups_root.join(trimmed);
        assert_real_inside(&backups_root, &candidate).await?;
        let meta = tokio::fs::symlink_metadata(&candidate).await.map_err(|_| {
            LauncherError::new(
                ErrorCode::Filesystem,
                "Резервная копия не найдена",
                format!("Папка «{trimmed}» отсутствует в {LAUNCHER_META_DIR}/backups."),
            )
        })?;
        if !meta.is_dir() || meta.file_type().is_symlink() {
            return Err(LauncherError::new(
                ErrorCode::Filesystem,
                "Некорректная резервная копия",
                format!("«{trimmed}» не является обычной папкой резервной копии."),
            ));
        }
        Ok(candidate)
    }

    async fn collect_backup_files(backup_dir: &Path) -> AppResult<Vec<String>> {
        let mut rel_files = Vec::new();
        let mut stack = vec![backup_dir.to_path_buf()];
        while let Some(cur) = stack.pop() {
            let mut rd = tokio::fs::read_dir(&cur).await?;
            while let Some(entry) = rd.next_entry().await? {
                let path = entry.path();
                let meta = tokio::fs::symlink_metadata(&path).await?;
                if meta.file_type().is_symlink() {
                    continue;
                }
                if meta.is_dir() {
                    stack.push(path);
                } else if meta.is_file() {
                    let rel = path
                        .strip_prefix(backup_dir)
                        .map_err(|_| {
                            LauncherError::new(
                                ErrorCode::Filesystem,
                                "Некорректный путь файла в резервной копии",
                                path.display().to_string(),
                            )
                        })?
                        .to_string_lossy()
                        .replace('\\', "/");
                    if let Some(reason) = check_relative_path(&rel) {
                        return Err(LauncherError::new(
                            ErrorCode::Filesystem,
                            "Некорректный путь файла в резервной копии",
                            format!("{rel}: {reason}"),
                        ));
                    }
                    rel_files.push(rel);
                }
            }
        }
        rel_files.sort();
        Ok(rel_files)
    }

    pub async fn snapshot_pack(&self, key: &str) -> AppResult<PackContentView> {
        let (cancel, _guard) = self.acquire_op(key)?;
        let _lease = self.lock_library(key, false).await?;
        let dir = self.instance_dir_for_pack(key).await?;
        crate::recovery::snapshot(&dir, &cancel).await?;
        self.list_pack_content(key).await
    }

    pub async fn restore_pack_backup(
        &self,
        pack_key: &str,
        backup_name: &str,
    ) -> AppResult<BackupRestoreResult> {
        let (_cancel, _guard) = self.acquire_op(pack_key)?;
        let _library = self.lock_library(pack_key, false).await?;
        let instance_dir = self.instance_dir_for_pack(pack_key).await?;
        let backup_dir = Self::resolve_backup_dir(&instance_dir, backup_name).await?;
        let rel_files = Self::collect_backup_files(&backup_dir).await?;
        if rel_files.is_empty() {
            return Err(LauncherError::new(
                ErrorCode::Filesystem,
                "Резервная копия пуста",
                format!("В папке «{backup_name}» нет файлов для восстановления."),
            ));
        }

        let safety_name = crate::restore::restore(&instance_dir, &backup_dir, &rel_files, &_cancel).await?;
        let restored_files = rel_files.len();
        self.log.info("backup", format!("Восстановлено файлов из «{backup_name}» — {restored_files}"));

        let content = self.list_pack_content(pack_key).await?;
        Ok(BackupRestoreResult {
            restored_files,
            safety_backup_name: safety_name,
            content,
        })
    }

    pub async fn delete_pack_backup(
        &self,
        pack_key: &str,
        backup_name: &str,
    ) -> AppResult<PackContentView> {
        let (_cancel, _guard) = self.acquire_op(pack_key)?;
        let _library = self.lock_library(pack_key, false).await?;
        let instance_dir = self.instance_dir_for_pack(pack_key).await?;
        let backup_dir = Self::resolve_backup_dir(&instance_dir, backup_name).await?;
        tokio::fs::remove_dir_all(&backup_dir).await?;
        self.log.info(
            "backup",
            format!("Удалена резервная копия «{backup_name}» для {pack_key}"),
        );
        self.list_pack_content(pack_key).await
    }

    pub async fn export_crash_bundle_zip(&self, pack_key: &str) -> AppResult<(String, Vec<u8>)> {
        self.build_game_zip(pack_key, None).await
    }

    pub async fn export_hang_zip(&self, pack_key: &str) -> AppResult<(String, Vec<u8>)> {
        let jvm = self.live_games.lock().ok().and_then(|m| m.get(pack_key).cloned())
            .ok_or_else(|| LauncherError::new(ErrorCode::Java, "Нет активной игры", "Снимите дамп до закрытия Minecraft."))?;
        let dump = jvm.dump().await?;
        self.build_game_zip(pack_key, Some(dump)).await
    }

    pub(crate) async fn build_game_zip(&self, pack_key: &str, threads: Option<String>) -> AppResult<(String, Vec<u8>)> {
        let settings = self.settings_store.load().await?;
        let instance_dir = self.instance_dir_for_pack(pack_key).await?;
        let pack_view = {
            let cat = self.catalog.lock().await;
            cat.all_entries()
                .into_iter()
                .find(|e| e.view.key == pack_key)
                .map(|e| e.view)
        };
        let pack_name = pack_view
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_else(|| pack_key.to_string());
        let minecraft = pack_view
            .as_ref()
            .map(|p| p.minecraft.clone())
            .unwrap_or_else(|| "неизвестно".to_string());
        let loader = match pack_view.as_ref().map(|p| &p.loader) {
            Some(crate::types::Loader::Vanilla) => "Vanilla".to_string(),
            Some(crate::types::Loader::Fabric { version }) => format!("Fabric {version}"),
            Some(crate::types::Loader::Forge { version }) => format!("Forge {version}"),
            Some(crate::types::Loader::Neoforge { version }) => format!("NeoForge {version}"),
            None => "неизвестно".to_string(),
        };
        let pack_version = pack_view
            .as_ref()
            .and_then(|p| p.installed_version.clone().or_else(|| Some(p.version.clone())))
            .unwrap_or_else(|| "неизвестно".to_string());
        let memory_mb = settings
            .pack_overrides
            .get(pack_key)
            .and_then(|o| o.memory_mb)
            .or(settings.default_memory_mb)
            .unwrap_or_else(|| compute_default_memory_mb(total_system_memory_mb()));

        let managed = Self::managed_paths_set(&instance_dir).await;
        let javas = discover_java_installations(Path::new(&settings.install_dir)).await;
        let crash = if threads.is_none() { self.get_last_crash_report(pack_key) } else { None };

        let bytes = crate::crash_bundle::build_crash_bundle_zip(crate::crash_bundle::CrashBundleInput {
            launcher_version: &self.launcher_version,
            pack_key,
            pack_name: &pack_name,
            minecraft: &minecraft,
            loader: &loader,
            pack_version: &pack_version,
            memory_mb,
            instance_dir: &instance_dir,
            managed_paths: &managed,
            java_list: &javas,
            crash: crash.as_ref(),
            threads: threads.as_deref(),
            log: &self.log,
        })
        .await?;

        let slug: String = pack_name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let slug = slug.trim_matches('-');
        let safe_slug = if slug.is_empty() { "pack" } else { slug };
        let stamp = chrono::Utc::now().format("%Y%m%d-%H%M").to_string();
        let suggested_name = if threads.is_some() {
            format!("hang-{safe_slug}-{}.zip", chrono::Utc::now().format("%Y%m%d-%H%M%S"))
        } else {format!("crash-{safe_slug}-{stamp}.zip")};
        Ok((suggested_name, bytes))
    }

    pub async fn build_diagnostics_json(&self) -> AppResult<String> {
        let settings = self.settings_store.load().await?;
        let profiles = self.profile_store.load().await?;
        let packs: Vec<PackView> = {
            let cat = self.catalog.lock().await;
            cat.all_entries().into_iter().map(|e| e.view).collect()
        };
        let javas = discover_java_installations(Path::new(&settings.install_dir)).await;
        Ok(build_diagnostics_report(
            &self.launcher_version,
            &settings,
            profiles.profiles.len(),
            &packs,
            &javas,
            &self.log,
        ))
    }

    #[allow(dead_code)]
    pub fn host_policy() -> HostPolicy {
        HostPolicy::PackAssetsOnly
    }
}
