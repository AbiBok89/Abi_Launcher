use crate::error::UserError;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ThemeSetting {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AfterLaunch {
    Keep,
    Minimize,
    Hide,
    Close,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomRepo {
    pub repo: String,
    #[serde(default = "default_branch")]
    pub branch: String,
    #[serde(default = "default_pack_path")]
    pub path: String,
}

fn default_branch() -> String {
    "main".to_string()
}

pub fn default_pack_path() -> String {
    "ForLauncher/pack.json".to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackOverride {
    #[serde(default)]
    pub resolution: Option<Resolution>,
    #[serde(default)]
    pub memory_mb: Option<u32>,
    #[serde(default)]
    pub java_path: Option<String>,
    #[serde(default)]
    pub extra_jvm_args: Option<String>,
    #[serde(default)]
    pub jvm_preset: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub theme: ThemeSetting,
    pub install_dir: String,
    pub catalog_url: String,
    pub custom_repos: Vec<CustomRepo>,
    pub default_memory_mb: Option<u32>,
    pub java_path: Option<String>,
    pub resolution: Resolution,
    pub after_launch: AfterLaunch,
    pub full_verify_on_launch: bool,
    #[serde(default)]
    pub auto_join_server: bool,
    #[serde(default)]
    pub extra_jvm_args: String,
    #[serde(default = "default_true")]
    pub auto_check_launcher_updates: bool,
    #[serde(default)]
    pub resizable_window: bool,
    #[serde(default)]
    pub jvm_preset: Option<String>,
    #[serde(default = "default_true")]
    pub discord_rpc_enabled: bool,
    #[serde(default)]
    pub preferred_route: Option<String>,
    #[serde(default)]
    pub pack_overrides: HashMap<String, PackOverride>,
}

fn default_true() -> bool {
    true
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolutionPatch {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fullscreen: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub theme: Option<ThemeSetting>,
    pub install_dir: Option<String>,
    pub catalog_url: Option<String>,
    pub custom_repos: Option<Vec<CustomRepo>>,
    pub default_memory_mb: Option<Option<u32>>,
    pub java_path: Option<Option<String>>,
    pub resolution: Option<ResolutionPatch>,
    pub after_launch: Option<AfterLaunch>,
    pub full_verify_on_launch: Option<bool>,
    pub auto_join_server: Option<bool>,
    pub extra_jvm_args: Option<String>,
    pub auto_check_launcher_updates: Option<bool>,
    pub resizable_window: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub jvm_preset: Option<Option<String>>,
    pub discord_rpc_enabled: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub preferred_route: Option<Option<String>>,
    pub pack_overrides: Option<HashMap<String, PackOverride>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub uuid: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProfilesState {
    pub profiles: Vec<Profile>,
    pub selected_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Loader {
    Vanilla,
    Fabric { version: String },
    Forge { version: String },
    Neoforge { version: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerRef {
    pub name: String,
    pub host: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PackStatus {
    NotInstalled,
    Checking,
    Downloading,
    UpdateAvailable,
    Ready,
    Conflict,
    Error,
    Launching,
    Running,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackSourceView {
    pub repo: String,
    pub branch: String,
    pub official: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ConflictKind {
    Modified,
    Untracked,
    ObsoleteModified,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ConflictChoice {
    Replace,
    Keep,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictView {
    pub path: String,
    pub kind: ConflictKind,
    pub can_keep: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackView {
    pub key: String,
    pub id: String,
    pub source: PackSourceView,
    pub name: String,
    pub summary: String,
    pub description: String,
    pub cover_data_url: Option<String>,
    pub version: String,
    pub minecraft: String,
    pub loader: Loader,
    pub recommended_memory_mb: u32,
    pub min_memory_mb: Option<u32>,
    pub server: Option<ServerRef>,
    pub installed_version: Option<String>,
    pub status: PackStatus,
    pub last_error: Option<UserError>,
    pub conflicts: Vec<ConflictView>,
    pub warnings: Vec<String>,
    #[serde(default)]
    pub playtime_seconds: u64,
    #[serde(default)]
    pub last_played_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackLoadError {
    pub repo: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogResult {
    pub packs: Vec<PackView>,
    pub errors: Vec<PackLoadError>,
    pub from_cache: bool,
    pub catalog_error: Option<String>,
    pub loaded_at: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Check,
    Verify,
    Download,
    Extract,
    Apply,
    Java,
    Minecraft,
    Loader,
    Launch,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressEvent {
    pub pack_key: String,
    pub operation: String,
    pub stage: Stage,
    pub label: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub files_done: usize,
    pub files_total: usize,
    pub speed: u64,
    pub cancellable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub ts: String,
    pub level: String,
    pub scope: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaInfoView {
    pub path: String,
    pub version: String,
    pub major_version: u32,
    pub managed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    pub online: bool,
    pub players_online: Option<u32>,
    pub players_max: Option<u32>,
    pub version: Option<String>,
    pub motd: Option<String>,
    pub latency_ms: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewsItemView {
    pub id: String,
    pub date: String,
    pub title: String,
    pub body: String,
    pub pack_version: Option<String>,
    pub pack_key: String,
    pub pack_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewsResult {
    pub items: Vec<NewsItemView>,
    pub errors: Vec<PackLoadError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub electron: String,
    pub node: String,
    pub platform: String,
    pub arch: String,
    pub total_memory_mb: u64,
    pub user_data_dir: String,
    pub default_install_dir: String,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PackSubfolder {
    Root,
    Mods,
    Saves,
    Shaderpacks,
    Resourcepacks,
    Screenshots,
    CrashReports,
    Logs,
    Backups,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PackAddonCategory {
    Mod,
    Shader,
    Resourcepack,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PackAddonSource {
    Pack,
    User,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackAddonItem {
    pub file_name: String,
    pub name: String,
    pub category: PackAddonCategory,
    pub source: PackAddonSource,
    pub enabled: bool,
    pub size_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mod_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_format: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader_hint: Option<String>,
    #[serde(default, skip_serializing_if="Vec::is_empty")]
    pub dependencies: Vec<String>,
    #[serde(default, skip_serializing_if="Vec::is_empty")]
    pub provides: Vec<String>,
    #[serde(default, skip_serializing_if="Option::is_none")]
    pub game_range: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackBackupItem {
    pub name: String,
    pub modified_at: String,
    pub files_count: usize,
    #[serde(default)]
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupRestoreResult {
    pub restored_files: usize,
    pub safety_backup_name: Option<String>,
    pub content: PackContentView,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModChange {
    pub version:String,
    pub date:String,
    pub added:Vec<String>,
    pub updated:Vec<String>,
    pub removed:Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackContentView {
    #[serde(default)]
    pub history:Vec<ModChange>,
    pub addons: Vec<PackAddonItem>,
    pub backups: Vec<PackBackupItem>,
    pub instance_exists: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashFileReportView {
    pub file_name: String,
    pub modified_at: String,
    pub content: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CrashDiagnosisCategory {
    Oom,
    Opengl,
    Java,
    Mod,
    Disk,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashReportView {
    pub pack_key: String,
    pub pack_name: String,
    pub exit_code: Option<i32>,
    pub occurred_at: String,
    pub diagnosis_category: CrashDiagnosisCategory,
    pub diagnosis_title: String,
    pub diagnosis_advice: String,
    pub crash_file_path: Option<String>,
    pub excerpt: String,
    pub full_report_text: String,
    #[serde(skip)]
    pub session_file: Option<CrashFileReportView>,
    #[serde(skip)]
    pub fatal_log: Option<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveRouteInfo {
    pub route: String,
    pub base_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepairPackResult {
    pub pack: PackView,
    pub repaired_files: usize,
    pub total_checked: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteAnnouncement {
    pub active: bool,
    pub level: String,
    pub title: String,
    pub message: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameEvent {
    pub pack_key: String,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crash_report: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crash_report_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackStateEvent {
    pub pack_key: String,
    pub status: PackStatus,
    pub installed_version: Option<String>,
    pub last_error: Option<UserError>,
    pub conflicts: Vec<ConflictView>,
    pub warnings: Vec<String>,
    #[serde(default)]
    pub playtime_seconds: u64,
    #[serde(default)]
    pub last_played_at: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum LauncherUpdatePhase {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Downloaded,
    Installing,
    Error,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum InstallMode {
    Portable,
    Installer,
    Manual,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherReleaseAssetInfo {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherUpdateState {
    pub phase: LauncherUpdatePhase,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub release_name: Option<String>,
    pub release_notes: Option<String>,
    pub release_url: Option<String>,
    pub published_at: Option<String>,
    pub asset: Option<LauncherReleaseAssetInfo>,
    pub downloaded_path: Option<String>,
    pub progress_bytes_done: u64,
    pub progress_bytes_total: u64,
    pub progress_speed: u64,
    pub error: Option<String>,
    pub can_auto_install: bool,
    pub install_mode: InstallMode,
    pub checked_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PlayOptions {
    pub safe_mode: Option<bool>,
    pub resolutions: Option<HashMap<String, ConflictChoice>>,
    pub join_server: Option<bool>,
}

// --- Удалённые JSON-схемы ---

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogEntryJson {
    pub repo: String,
    #[serde(default = "default_branch")]
    pub branch: String,
    #[serde(default = "default_pack_path")]
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogJson {
    pub schema_version: u32,
    #[serde(default)]
    pub name: Option<String>,
    pub packs: Vec<CatalogEntryJson>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackInfoJson {
    #[serde(skip)] pub digest:Option<String>,
    #[serde(skip)] pub channel:String,
    #[serde(skip)] pub block:Option<String>,
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub cover: Option<String>,
    pub version: String,
    pub minecraft: String,
    pub loader: Loader,
    #[serde(default = "default_recommended_mem")]
    pub recommended_memory_mb: u32,
    #[serde(default)]
    pub min_memory_mb: Option<u32>,
    pub manifest_url: String,
    #[serde(default)]
    pub server: Option<ServerRef>,
    #[serde(default = "default_news_path")]
    pub news: String,
}

fn default_recommended_mem() -> u32 {
    8192
}

fn default_news_path() -> String {
    "ForLauncher/news.json".to_string()
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FileMode {
    Managed,
    Initial,
}

impl Default for FileMode {
    fn default() -> Self {
        FileMode::Managed
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ManifestFileSource {
    Url { url: String },
    Archive { archive: String, entry: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestFile {
    #[serde(default)]
    pub policy: Option<crate::config_policy::Policy>,
    pub path: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    pub mode: FileMode,
    #[serde(default = "default_true")]
    pub required: bool,
    pub source: ManifestFileSource,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawManifestFile {
    #[serde(default)]
    pub policy: Option<crate::config_policy::Policy>,
    pub path: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    pub mode: FileMode,
    #[serde(default = "default_true")]
    pub required: bool,
    #[serde(default)]
    pub source: Option<ManifestFileSource>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestArchive {
    pub id: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestJava {
    pub major: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestJson {
    pub schema_version: u32,
    pub pack_id: String,
    pub version: String,
    #[serde(default)]
    pub created_at: Option<String>,
    pub minecraft: String,
    pub loader: Loader,
    #[serde(default)]
    pub java: Option<ManifestJava>,
    #[serde(default)]
    pub archives: Vec<ManifestArchive>,
    pub files: Vec<ManifestFile>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawManifestJson {
    pub schema_version: u32,
    pub pack_id: String,
    pub version: String,
    #[serde(default)]
    pub created_at: Option<String>,
    pub minecraft: String,
    pub loader: Loader,
    #[serde(default)]
    pub java: Option<ManifestJava>,
    #[serde(default)]
    pub archives: Vec<ManifestArchive>,
    pub files: Vec<RawManifestFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewsItemJson {
    pub id: String,
    pub date: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub pack_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewsJson {
    pub schema_version: u32,
    pub items: Vec<NewsItemJson>,
}
