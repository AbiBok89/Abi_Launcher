import type {
  ActiveRouteInfo,
  AppInfo,
  AuthConfig,
  AuthEndpointStatus,
  AuthSession,
  AuthState,
  AuthSwitchResult,
  CatalogResult,
  ConflictChoice,
  CrashReportView,
  GameEvent,
  JavaInfoView,
  LauncherUpdateState,
  LogEntry,
  NewsResult,
  PackAddonCategory,
  PackContentView,
  BackupRestoreResult,
  PackStateEvent,
  PackSubfolder,
  PackView,
  ProfilesState,
  ProgressEvent,
  RepairPackResult,
  Result,
  ServerStatus,
  Settings,
  SiteAnnouncement,
  SmartCrashReport
} from '@shared/types'

export type SystemTheme = 'light' | 'dark'

export interface AbiApi {
  getAppInfo(): Promise<Result<AppInfo>>
  getSettings(): Promise<Result<Settings>>
  updateSettings(patch: Partial<Settings>): Promise<Result<Settings>>
  pickDirectory(defaultPath?: string): Promise<Result<string | null>>
  pickJavaExecutable(): Promise<Result<string | null>>

  getSystemTheme(): Promise<Result<SystemTheme>>
  onSystemThemeChanged(cb: (theme: SystemTheme) => void): () => void

  windowMinimize(): Promise<Result<void>>
  windowToggleMaximize(): Promise<Result<boolean>>
  windowClose(): Promise<Result<void>>
  windowIsMaximized(): Promise<Result<boolean>>
  onWindowMaximizedChanged(cb: (maximized: boolean) => void): () => void

  getProfiles(): Promise<Result<ProfilesState>>
  createProfile(name: string): Promise<Result<ProfilesState>>
  renameProfile(id: string, name: string): Promise<Result<ProfilesState>>
  deleteProfile(id: string): Promise<Result<ProfilesState>>
  selectProfile(id: string): Promise<Result<ProfilesState>>

  getAuthConfig(): Promise<Result<AuthConfig>>
  appearance?(): Promise<Result<{skin:string;cape:string|null;slim:boolean}>>
  getAuthState(): Promise<Result<AuthState>>
  getAuthSession(): Promise<Result<AuthSession | null>>
  getAuthEndpointStatus(): Promise<Result<AuthEndpointStatus>>
  probeAuthEndpoint(): Promise<Result<AuthEndpointStatus>>
  getActiveRoute(): Promise<Result<ActiveRouteInfo>>
  getSiteAnnouncement(): Promise<Result<SiteAnnouncement | null>>
  authLogin(login: string, password: string): Promise<Result<AuthState>>
  authValidateOrRefresh(): Promise<Result<AuthState>>
  authSwitchAccount(uuid: string): Promise<Result<AuthSwitchResult>>
  authLogout(uuid?: string): Promise<Result<AuthState>>
  authOpenSitePage(pagePath: string): Promise<Result<void>>

  libraryStatus?(openFolder?: boolean): Promise<Result<string>>
  libraryFreeSpace?(): Promise<Result<number | null>>
  loadCatalog(): Promise<Result<CatalogResult>>
  addCustomRepo(repoInput: string, branch?: string): Promise<Result<CatalogResult>>
  removeCustomRepo(repo: string): Promise<Result<CatalogResult>>

  checkPack(packKey: string): Promise<Result<PackView>>
  installPack(packKey: string, resolutions?: Record<string, ConflictChoice>): Promise<Result<PackView>>
  playPack(
    packKey: string,
    options?: { resolutions?: Record<string, ConflictChoice>; joinServer?: boolean; safeMode?: boolean }
  ): Promise<Result<PackView>>
  playStats?(): Promise<Result<[number,number,number]>>
  transfer?(control: {packKey?: string; paused?: boolean; limitKib?: number}): Promise<Result<boolean>>
  cancelOperation(packKey: string): Promise<Result<boolean>>

  openInstanceFolder(packKey: string, subfolder?: PackSubfolder): Promise<Result<boolean>>
  getLatestCrashReport(packKey: string): Promise<Result<CrashReportView | null>>
  getLastCrashReport(packKey: string): Promise<Result<SmartCrashReport | null>>
  hangConsent?(account: string, allow?: boolean): Promise<Result<boolean>>
  openHangArchives?(): Promise<Result<string>>
  exportCrashBundle?(packKey: string, hang?: boolean): Promise<Result<string | null>>
  repairPack(packKey: string): Promise<Result<RepairPackResult>>
  listPackContent(packKey: string): Promise<Result<PackContentView>>
  togglePackAddon(
    packKey: string,
    category: PackAddonCategory,
    fileName: string
  ): Promise<Result<PackContentView>>
  deletePackAddon(
    packKey: string,
    category: PackAddonCategory,
    fileName: string
  ): Promise<Result<PackContentView>>
  importPackAddon(
    packKey: string,
    category: PackAddonCategory
  ): Promise<Result<PackContentView | null>>
  importPackAddonPaths(
    packKey: string,
    category: PackAddonCategory,
    paths: string[]
  ): Promise<Result<PackContentView>>
  snapshotPack?(packKey: string): Promise<Result<PackContentView>>
  restorePackBackup(packKey: string, backupName: string): Promise<Result<BackupRestoreResult>>
  deletePackBackup(packKey: string, backupName: string): Promise<Result<PackContentView>>
  listJava(): Promise<Result<JavaInfoView[]>>
  testJava(javaPath: string): Promise<Result<JavaInfoView>>

  pingServer(host: string, port?: number): Promise<Result<ServerStatus>>
  loadNews(): Promise<Result<NewsResult>>

  getLogs(): Promise<Result<LogEntry[]>>
  onLog(cb: (entry: LogEntry) => void): () => void
  exportDiagnostics(): Promise<Result<string | null>>

  getLauncherUpdateState(): Promise<Result<LauncherUpdateState>>
  checkLauncherUpdate(): Promise<Result<LauncherUpdateState>>
  downloadLauncherUpdate(): Promise<Result<LauncherUpdateState>>
  cancelLauncherUpdateDownload(): Promise<Result<boolean>>
  installLauncherUpdate(): Promise<Result<void>>
  openLauncherReleasePage(): Promise<Result<boolean>>
  onLauncherUpdateState(cb: (state: LauncherUpdateState) => void): () => void

  onUpdatePreview?(cb: (plan: import('../shared/types').UpdatePreview | null) => void): () => void
  confirmUpdate?(id: number, approved: boolean): Promise<Result<boolean>>
  onProgress(cb: (ev: ProgressEvent) => void): () => void
  onPackState(cb: (ev: PackStateEvent) => void): () => void
  onGameEvent(cb: (ev: GameEvent) => void): () => void
  onGameCrashed(cb: (report: SmartCrashReport) => void): () => void
}

declare global {
  interface Window {
    abi: AbiApi
  }
}
