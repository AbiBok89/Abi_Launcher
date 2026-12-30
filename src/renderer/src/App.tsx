import { Performance } from './components/Performance'
import { restorable } from './utils/jobs'
import {Activity,reportCrash,notify,restoreDesign} from './components/Activity'
import { useSaved } from './utils/useSaved'
import { JobQueue, jobNames, type Job, type QueueItem } from './utils/jobs'
import { UpdatePreviewDialog } from './components/UpdatePreview'
import type { UpdatePreview } from '@shared/types'
import { Library, GameCover, Brief } from './components/PlusHome'
import { readFavorites, selectPack, remainingTime } from './utils/library'
import { LibraryBig } from 'lucide-react'
import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { openUrl } from '@tauri-apps/plugin-opener'
import {
  AlertTriangle,
  Bug,
  Camera,
  Check,
  Clock,
  Copy,
  Download,
  FolderOpen,
  HardDrive,
  Info,
  Loader2,
  Minus,
  Monitor,
  Moon,
  Newspaper,
  Package,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Server,
  Settings as SettingsIcon,
  ShieldAlert,
  ShieldCheck,
  SlidersHorizontal,
  Square,
  Sun,
  Terminal,
  WifiOff,
  Wrench,
  X
} from 'lucide-react'
import { AnimatePresence, MotionConfig, motion } from 'motion/react'
import type {
  ActiveRouteInfo,
  AppInfo,
  AuthConfig,
  AuthEndpointStatus,
  AuthState,
  CatalogResult,
  ConflictChoice,
  JavaInfoView,
  JvmPreset,
  LauncherUpdateState,
  LogEntry,
  NewsResult,
  PackSubfolder,
  PackView,
  ProfilesState,
  ProgressEvent,
  Result,
  ServerStatus,
  Settings,
  SiteAnnouncement,
  SmartCrashReport,
  UserError
} from '@shared/types'
import type { AbiApi, SystemTheme } from '../../preload/api'
import { AbiLogo } from './components/AbiLogo'
import { AddRepoModal } from './components/AddRepoModal'
import { ConflictModal } from './components/ConflictModal'
import { ConsoleDrawer, type PackCrashInfo } from './components/ConsoleDrawer'
import { CrashReportModal } from './components/CrashReportModal'
import { DownloadsDrawer, type CompletedTaskItem } from './components/DownloadsDrawer'
import { ErrorBanner } from './components/ErrorBanner'

import { MarkdownContent } from './components/MarkdownContent'
import { MemoryAllocationBar } from './components/MemoryAllocationBar'
import type { PackRepairSummary } from './components/PackContentManager'
import { PackCover } from './components/PackCover'
import { AuthAccountCard } from './components/AuthAccountCard'
import { AuthLoginModal } from './components/AuthLoginModal'
import { PreflightCard, type PackPreflightStatus } from './components/PreflightCard'
import { Tooltip } from './components/Tooltip'
import {
  STAGE_LABELS,
  STATUS_LABELS,
  formatBytes,
  formatDateRu,
  formatDateTimeRu,
  formatLoader,
  formatMemoryGb,
  formatPackVersion,
  formatPlaytimeRu,
  formatServerAddress,
  formatSpeed,
  requiredJavaMajorForMinecraft
} from './utils/format'

const AllServersView = lazy(() => import('./components/GlobalViews').then(m => ({ default: m.AllServersView })))
const GlobalSettingsView = lazy(() => import('./components/GlobalViews').then(m => ({ default: m.GlobalSettingsView })))
const PackContentManager = lazy(() => import('./components/PackContentManager').then(m => ({ default: m.PackContentManager })))

type MainView = 'library' | 'pack' | 'servers' | 'settings'
type PackSubTab = 'overview' | 'news' | 'settings' | 'files'

type PlayOptions = NonNullable<Parameters<AbiApi['playPack']>[1]>

interface AuthPrompt {
  open: boolean
  mode: 'login' | 'add' | 'relogin'
  initialLogin?: string
  play?: { packKey: string; options: PlayOptions }
}

interface ToastItem {
  id: string
  message: string
  tone: 'info' | 'ok' | 'warn'
}

const ANNOUNCEMENT_DISMISS_KEY = 'abi:dismissedAnnouncementAt'

function unwrap<T>(res: Result<T>): T {
  if (!res.ok) throw new Error(`${res.error.title}: ${res.error.message}`)
  return res.value
}

function serverKey(host: string, port?: number): string {
  return `${host}:${port ?? 25565}`
}

function isAllowedServerHost(host?: string | null): boolean {
  if (!host) return false
  const clean = host.trim().replace(/\.+$/, '').toLowerCase()
  return clean.endsWith('.abiclub.of.by') && clean.length > '.abiclub.of.by'.length
}

export function App() {
  const [mainView, setMainView] = useState<MainView>('pack')
  const [packTab, setPackTab] = useState<PackSubTab>('overview')
  const [downloadsOpen, setDownloadsOpen] = useState(false)
  const [consoleOpen, setConsoleOpen] = useState(false)
  const [reducedMotion, setReducedMotion] = useState<boolean>(() => {
    try {
      return window.localStorage.getItem('plus.reducedMotion') === '1'
    } catch {
      return false
    }
  })
  const handleToggleReducedMotion = useCallback((next: boolean) => {
    setReducedMotion(next)
    try {
      window.localStorage.setItem('plus.reducedMotion', next ? '1' : '0')
    } catch {
      /* ignore */
    }
  }, [])
  const [addRepoOpen, setAddRepoOpen] = useState(false)
  const [authModalState, showAuthPrompt] = useState<AuthPrompt>({ open: false, mode: 'login' })
  // An IPC login can finish after its dialog was dismissed or replaced.
  const currentPrompt = useRef(authModalState)
  const setAuthModalState = useCallback((prompt: AuthPrompt) => {
    currentPrompt.current = prompt
    showAuthPrompt(prompt)
  }, [])
  const [authConfig, setAuthConfig] = useState<AuthConfig>({
    siteUrl: 'https://abiclub.of.by',
    yggdrasilUrl: 'https://abiclub.of.by/api/yggdrasil',
    fallbackIp: '202.49.176.97',
    proxySiteUrl: 'https://eu.abiclub.of.by'
  })
  const [authState, setAuthState] = useState<AuthState>({
    accounts: [],
    activeUuid: null,
    maxAccounts: 3
  })
  const [authEndpoint, setAuthEndpoint] = useState<AuthEndpointStatus | null>(null)
  const [switchingAccountUuid, setSwitchingAccountUuid] = useState<string | null>(null)
  const [probingEndpoint, setProbingEndpoint] = useState(false)
  const [conflictModal, setConflictModal] = useState<{
    packKey: string
    mode: 'install' | 'play'
    joinServer?: boolean
  } | null>(null)

  const [appInfo, setAppInfo] = useState<AppInfo | null>(null)
  const [settings, setSettings] = useState<Settings | null>(null)
  const [systemTheme, setSystemTheme] = useState<SystemTheme>('dark')
  const [catalog, setCatalog] = useState<CatalogResult | null>(null)
  const [loadingCatalog, setLoadingCatalog] = useState(false)
  const [selectedPackKey, setSelectedPackKey] = useState<string | null>(()=>{try {return localStorage.getItem('plus.selected')} catch {return null}})
  const [stars,setStars]=useState<string[]>(readFavorites)
  const [article,setArticle]=useState<string>()
  const scroll=useRef<HTMLDivElement>(null)
  const [checkingAccount,setCheckingAccount]=useState(true)
  const [starting,setStarting]=useState<string|null>(null)
  const startLock=useRef(false)
  const star=(key:string)=>{
    const next=stars.includes(key)?stars.filter(k=>k!==key):[...stars,key]
    setStars(next)
    try { localStorage.setItem('plus.favorites',JSON.stringify(next)) } catch { /* memory only */ }
  }
  useEffect(()=>{if(selectedPackKey)try {localStorage.setItem('plus.selected',selectedPackKey)} catch {/* memory only */}},[selectedPackKey])
  useEffect(()=>{scroll.current?.scrollTo(0,0)},[packTab,selectedPackKey,mainView])
  const showPack=(key:string)=>{setActionError(null);setSelectedPackKey(key);setMainView('pack');setPackTab('overview');setArticle(undefined)}

  const [progressByPack, setProgressByPack] = useState<Record<string, ProgressEvent>>({})
  const [queued, setQueued] = useState<QueueItem[]>([])
  const [queue] = useState(() => new JobQueue(setQueued,jobs=>{
    try{localStorage.setItem('jobs.v1',JSON.stringify(jobs))}catch{}
  }))
  const [schedule,setSchedule]=useSaved<Record<string,string>>('schedule.v1',{})
  const [lastRun,setLastRun]=useSaved<Record<string,string>>('lastRun.v1',{})
  const [replay,setReplay]=useSaved<Job[]>('jobs.v1',[])
  const restored=useRef(false)
  const lastJobs = useRef(new Map<string, Job>())
  const [paused, setPaused] = useState<Record<string, boolean>>({})
  const [limitKib, setLimitKib] = useState(() => {
    try { return Number(localStorage.getItem('plus.speed')) || 0 } catch { return 0 }
  })
  useEffect(() => {
    void window.abi.transfer?.({limitKib})
    try { localStorage.setItem('plus.speed', String(limitKib)) } catch { /* session only */ }
  }, [limitKib])
  const [completedTasks, setCompletedTasks] = useState<CompletedTaskItem[]>([])
  const [javaList, setJavaList] = useState<JavaInfoView[]>([])
  const [serverStatuses, setServerStatuses] = useState<Record<string, ServerStatus>>({})
  const [serverCheckedAt, setServerCheckedAt] = useState<Record<string, string>>({})
  const [pingingServers, setPingingServers] = useState<Record<string, boolean>>({})
  const [freeDiskBytes, setFreeDiskBytes] = useState<number | null>(null)
  const [newsOnlyUnread, setNewsOnlyUnread] = useState(false)
  const [readNewsIds, setReadNewsIds] = useState<string[]>(() => {
    try {
      const raw: unknown = JSON.parse(window.localStorage.getItem('plus.news.read') || '[]')
      return Array.isArray(raw) ? raw.filter((id): id is string => typeof id === 'string') : []
    } catch {
      return []
    }
  })
  const markNewsRead = useCallback((ids: string[]) => {
    if (!ids.length) return
    setReadNewsIds((prev) => {
      const merged = Array.from(new Set([...prev, ...ids])).slice(-200)
      try {
        window.localStorage.setItem('plus.news.read', JSON.stringify(merged))
      } catch {
        /* ignore */
      }
      return merged
    })
  }, [])
  const [news, setNews] = useState<NewsResult | null>(null)
  const [loadingNews, setLoadingNews] = useState(false)
  const [logs, setLogs] = useState<LogEntry[]>([])
  const [updateState, setUpdateState] = useState<LauncherUpdateState | null>(null)
  const [lastCrashByPack, setLastCrashByPack] = useState<Record<string, PackCrashInfo>>({})
  const [smartCrashByPack, setSmartCrashByPack] = useState<Record<string, SmartCrashReport>>({})
  const [activeCrashModal, setActiveCrashModal] = useState<SmartCrashReport | null>(null)
  const [announcement, setAnnouncement] = useState<SiteAnnouncement | null>(null)
  const [dismissedAnnouncementAt, setDismissedAnnouncementAt] = useState<string | null>(() => {
    try {
      return window.localStorage.getItem(ANNOUNCEMENT_DISMISS_KEY)
    } catch {
      return null
    }
  })
  const [activeRoute, setActiveRoute] = useState<ActiveRouteInfo | null>(null)
  const [checkingRoute, setCheckingRoute] = useState(false)
  const [repairingPackKey, setRepairingPackKey] = useState<string | null>(null)
  const [lastRepairByPack, setLastRepairByPack] = useState<Record<string, PackRepairSummary>>({})
  const [preview, setPreview] = useState<UpdatePreview | null>(null)
  const [actionError, setActionError] = useState<UserError | null>(null)
  const [packJvmInput, setPackJvmInput] = useState('')
  const [toasts, setToasts] = useState<ToastItem[]>([])

  const packsRef = useRef<PackView[]>([])
  const progressRef = useRef<Record<string, ProgressEvent>>({})

  const pushToast = useCallback((message: string, tone: 'info' | 'ok' | 'warn' = 'info') => {
    const id = `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`
    notify(message)
    setToasts((prev) => [...prev.slice(-3), { id, message, tone }])
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id))
    }, 3400)
  }, [])

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey) return
      const target = e.target as HTMLElement | null
      if (target && target.closest('input, textarea, select, [contenteditable="true"]')) return
      const key = e.key.toLowerCase()
      if (key === 'k' || key === 'l') {
        e.preventDefault()
        setMainView('library')
      } else if (key === ',') {
        e.preventDefault()
        setMainView('settings')
      } else if (key === 'j') {
        e.preventDefault()
        setDownloadsOpen((v) => !v)
      } else if (e.key === '`') {
        e.preventDefault()
        setConsoleOpen((v) => !v)
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [])

  // Sync theme to documentElement (both .dark class for Tailwind v4 and data-theme)
  useEffect(() => {
    const effective = !settings || settings.theme === 'system' ? systemTheme : settings.theme
    document.documentElement.setAttribute('data-theme', effective)
    document.documentElement.classList.toggle('dark', effective === 'dark')
  }, [settings, systemTheme])

  const pingOneServer = useCallback(async (host: string, port?: number) => {
    const key = serverKey(host, port)
    setPingingServers((prev) => ({ ...prev, [key]: true }))
    try {
      const status = unwrap(await window.abi.pingServer(host, port))
      setServerStatuses((prev) => ({ ...prev, [key]: status }))
      setServerCheckedAt((prev) => ({
        ...prev,
        [key]: new Date().toLocaleTimeString('ru-RU', {
          hour: '2-digit',
          minute: '2-digit',
          second: '2-digit'
        })
      }))
    } catch {
      /* ignore */
    } finally {
      setPingingServers((prev) => ({ ...prev, [key]: false }))
    }
  }, [])

  const reloadNews = useCallback(async () => {
    setLoadingNews(true)
    try {
      const res = unwrap(await window.abi.loadNews())
      setNews(res)
    } catch {
      /* ignore */
    } finally {
      setLoadingNews(false)
    }
  }, [])

  const [libraryIssue, setLibraryIssue] = useState<string | null>(null)
  const checkLibrary = useCallback(async () => {
    const result = await window.abi.libraryStatus?.()
    if (result) setLibraryIssue(result.ok ? null : result.error.message)
    if (!result || result.ok) {
      const space = await window.abi.libraryFreeSpace?.().catch(() => null)
      if (space && space.ok) setFreeDiskBytes(space.value)
    } else {
      setFreeDiskBytes(null)
    }
    return !result || result.ok
  }, [])

  useEffect(() => {
    const onFocus = () => { void checkLibrary() }
    onFocus()
    window.addEventListener('focus', onFocus)
    return () => window.removeEventListener('focus', onFocus)
  }, [checkLibrary])

  const reloadCatalog = useCallback(async () => {
    setLoadingCatalog(true)
    try {
      const res = unwrap(await window.abi.loadCatalog())
      setCatalog(res)
      packsRef.current = res.packs
      if (res.packs.length > 0) {
        setSelectedPackKey((cur) =>
          selectPack(res.packs,cur)
        )
        for (const p of res.packs) {
          if (p.server && isAllowedServerHost(p.server.host)) {
            void pingOneServer(p.server.host, p.server.port)
          }
        }
        void reloadNews()
      }
    } catch (err) {
      pushToast(err instanceof Error ? err.message : String(err), 'warn')
    } finally {
      setLoadingCatalog(false)
    }
  }, [pingOneServer, pushToast, reloadNews])

  const refreshJava = useCallback(async () => {
    const list = unwrap(await window.abi.listJava())
    setJavaList(list)
  }, [])

  useEffect(() => {
    let disposed = false
    void (async () => {
      void reloadCatalog()
      const validating = window.abi.authValidateOrRefresh()
      const [infoRes, settingsRes, themeRes, logsRes, updateRes, authCfgRes] =
        await Promise.all([
          window.abi.getAppInfo(),
          window.abi.getSettings(),
          window.abi.getSystemTheme(),
          window.abi.getLogs(),
          window.abi.getLauncherUpdateState(),
          window.abi.getAuthConfig(),

        ])
      if (infoRes.ok) setAppInfo(infoRes.value)
      if (settingsRes.ok) setSettings(settingsRes.value)
      if (themeRes.ok) setSystemTheme(themeRes.value)
      if (logsRes.ok) setLogs(logsRes.value)
      if (updateRes.ok) setUpdateState(updateRes.value)
      if (authCfgRes.ok) setAuthConfig(authCfgRes.value)
      void validating.then(authRes=>{
        if (disposed) return
        if(authRes.ok) setAuthState(authRes.value)
        const account=authRes.ok?(authRes.value.accounts.find(a=>a.uuid===authRes.value.activeUuid)??authRes.value.accounts[0]):null
        if(!account)setAuthModalState({open:true,mode:'login'})
        else if(account.expired)setAuthModalState({open:true,mode:'relogin',initialLogin:account.username})
      }).finally(() => { if (!disposed) setCheckingAccount(false) })
      void window.abi.getAuthEndpointStatus().then((epRes) => {
        if (epRes.ok) setAuthEndpoint(epRes.value)
      })
      void window.abi.getActiveRoute().then((routeRes) => {
        if (routeRes.ok) setActiveRoute(routeRes.value)
      })
      void window.abi.getSiteAnnouncement().then((annRes) => {
        if (annRes.ok && annRes.value) setAnnouncement(annRes.value)
      })
      void refreshJava()
    })()

    const unsubTheme = window.abi.onSystemThemeChanged((t) => setSystemTheme(t))
    const unsubUpdater = window.abi.onLauncherUpdateState((st) => {
      setUpdateState(st)
      if (st.phase === 'installing') {
        pushToast(`Устанавливается обновление v${st.latestVersion ?? ''} — перезапуск…`, 'ok')
      }
    })
    const unsubPreview = window.abi.onUpdatePreview?.(setPreview)
    const unsubProgress = window.abi.onProgress((ev) => {
      progressRef.current = { ...progressRef.current, [ev.packKey]: ev }
      setProgressByPack((prev) => ({ ...prev, [ev.packKey]: ev }))
    })
    const unsubState = window.abi.onPackState((ev) => {
      setCatalog((prev) => {
        if (!prev) return prev
        const nextPacks = prev.packs.map((p) =>
          p.key === ev.packKey
            ? {
                ...p,
                status: ev.status,
                installedVersion: ev.installedVersion,
                lastError: ev.lastError,
                conflicts: ev.conflicts,
                warnings: ev.warnings,
                playtimeSeconds: ev.playtimeSeconds ?? p.playtimeSeconds,
                lastPlayedAt: ev.lastPlayedAt !== undefined ? ev.lastPlayedAt : p.lastPlayedAt
              }
            : p
        )
        packsRef.current = nextPacks
        return { ...prev, packs: nextPacks }
      })

      if (
        ev.status === 'ready' ||
        ev.status === 'error' ||
        ev.status === 'conflict' ||
        ev.status === 'not-installed' ||
        ev.status === 'update-available' ||
        ev.status === 'running'
      ) {
        const hadOp = progressRef.current[ev.packKey]
        if (hadOp) {
          const nextProg = { ...progressRef.current }
          delete nextProg[ev.packKey]
          progressRef.current = nextProg
          setProgressByPack((prev) => {
            if (!prev[ev.packKey]) return prev
            const copy = { ...prev }
            delete copy[ev.packKey]
            return copy
          })
        }
      }
    })
    const unsubGame = window.abi.onGameEvent((ev) => {
      if (ev.state === 'started') {
        setSmartCrashByPack(prev => {
          const next = { ...prev }
          delete next[ev.packKey]
          return next
        })
        setLastCrashByPack((prev) => {
          if (!prev[ev.packKey]) return prev
          const next = { ...prev }
          delete next[ev.packKey]
          return next
        })
        return
      }
      if (ev.state === 'exited') {
        const failed = ev.exitCode !== null && ev.exitCode !== undefined && ev.exitCode !== 0
        if (failed || ev.crashReport) {
          setLastCrashByPack((prev) => ({
            ...prev,
            [ev.packKey]: {
              packKey: ev.packKey,
              exitCode: ev.exitCode ?? null,
              crashReport: ev.crashReport ?? null,
              crashReportPath: ev.crashReportPath ?? null,
              ts: new Date().toISOString()
            }
          }))
        }
      }
    })
    const unsubLog = window.abi.onLog((entry) => {
      if (entry.scope === 'hang-result') pushToast(entry.message, entry.level === 'info' ? 'ok' : 'warn')
      setLogs((prev) => [...prev.slice(-1199), entry])
    })
    const unsubGameCrashed = window.abi.onGameCrashed((report) => {
      reportCrash(report)
      setSmartCrashByPack((prev) => ({ ...prev, [report.packKey]: report }))
      setActiveCrashModal(report)
    })

    return () => {
      disposed = true
      unsubTheme()
      unsubUpdater()
      unsubPreview?.()
      unsubProgress()
      unsubState()
      unsubGame()
      unsubLog()
      unsubGameCrashed()
    }
  }, [refreshJava, reloadCatalog, setAuthModalState, pushToast])

  const packs = catalog?.packs ?? []
  const selected = useMemo(
    () => packs.find((p) => p.key === selectedPackKey) ?? packs[0] ?? null,
    [packs, selectedPackKey]
  )

  const selectedOverride = selected && settings ? settings.packOverrides[selected.key] : undefined

  useEffect(() => {
    setPackJvmInput(selectedOverride?.extraJvmArgs ?? '')
  }, [selected?.key, selectedOverride?.extraJvmArgs])

  useEffect(() => {
    if (!selected?.key) return
    const packKey = selected.key
    void window.abi.getLastCrashReport(packKey).then((res) => {
      if (res.ok && res.value) {
        setSmartCrashByPack((prev) => ({ ...prev, [packKey]: res.value! }))
      }
    })
  }, [selected?.key])

  const activeAuthSession = useMemo(() => {
    const found =
      authState.accounts.find((a) => a.uuid === authState.activeUuid) ??
      authState.accounts[0] ??
      null
    return found && !found.expired ? found : null
  }, [authState])

  const activeProfile = useMemo(
    () =>
      activeAuthSession
        ? {
            id: activeAuthSession.uuid,
            name: activeAuthSession.username,
            uuid: activeAuthSession.uuid,
            createdAt: ''
          }
        : null,
    [activeAuthSession]
  )

  const openPromptForActiveAuth = useCallback((play?: AuthPrompt['play']) => {
    const rawActive =
      authState.accounts.find((a) => a.uuid === authState.activeUuid) ??
      authState.accounts[0] ??
      null
    if (rawActive?.expired) {
      setAuthModalState({ open: true, mode: 'relogin', initialLogin: rawActive.username, play })
    } else {
      setAuthModalState({ open: true, mode: 'login', play })
    }
  }, [authState, setAuthModalState])

  const refreshAuthEndpointStatus = useCallback(async () => {
    const [epRes, routeRes] = await Promise.all([
      window.abi.getAuthEndpointStatus(),
      window.abi.getActiveRoute()
    ])
    if (epRes.ok) setAuthEndpoint(epRes.value)
    if (routeRes.ok) setActiveRoute(routeRes.value)
  }, [])

  const refreshActiveRoute = useCallback(async () => {
    setCheckingRoute(true)
    try {
      await window.abi.probeAuthEndpoint()
      await refreshAuthEndpointStatus()
    } finally {
      setCheckingRoute(false)
    }
  }, [refreshAuthEndpointStatus])

  const handleSwitchAccount = useCallback(
    async (uuid: string) => {
      setSwitchingAccountUuid(uuid)
      try {
        const res = await window.abi.authSwitchAccount(uuid)
        if (!res.ok) {
          pushToast(res.error.message || res.error.title, 'warn')
          return
        }
        setAuthState(res.value.state)
        if (res.value.needsRelogin) {
          setAuthModalState({
            open: true,
            mode: 'relogin',
            initialLogin: res.value.reloginUsername ?? undefined
          })
          pushToast('Сессия истекла — введите пароль заново', 'warn')
        } else {
          const next = res.value.state.accounts.find((a) => a.uuid === res.value.state.activeUuid)
          if (next) {
            pushToast(`Аккаунт переключён: ${next.username}`, 'ok')
          }
        }
      } finally {
        setSwitchingAccountUuid(null)
        void refreshAuthEndpointStatus()
      }
    },
    [pushToast, refreshAuthEndpointStatus, setAuthModalState]
  )

  const handleLogoutAccount = useCallback(
    async (uuid?: string) => {
      const res = await window.abi.authLogout(uuid)
      if (!res.ok) {
        pushToast(res.error.message || res.error.title, 'warn')
        return
      }
      setAuthState(res.value)
      const next = res.value.accounts.find((a) => a.uuid === res.value.activeUuid)
      pushToast(
        next ? `Аккаунт удалён. Активен: ${next.username}` : 'Вы вышли из аккаунта',
        'info'
      )
    },
    [pushToast]
  )

  const handleProbeAuthEndpoint = useCallback(async () => {
    setProbingEndpoint(true)
    try {
      const res = await window.abi.probeAuthEndpoint()
      if (!res.ok) {
        pushToast(res.error.message || res.error.title, 'warn')
        return
      }
      setAuthEndpoint(res.value)
      if (res.value.mode === 'domain' && !res.value.lastError) {
        pushToast(`Подключено по домену ${res.value.primarySiteUrl.replace(/^https?:\/\//, '')}`, 'ok')
      } else if (res.value.mode === 'cloudflare-proxy') {
        const proxyHost = (res.value.proxySiteUrl || res.value.activeSiteUrl).replace(
          /^https?:\/\//,
          ''
        )
        pushToast(`Используется Cloudflare-зеркало: ${proxyHost}`, 'info')
      } else if (res.value.mode !== 'domain') {
        pushToast(`Используется резервный IP: ${res.value.fallbackIp || '202.49.176.97'}`, 'warn')
      } else if (res.value.lastError) {
        pushToast(res.value.lastError, 'warn')
      }
    } finally {
      setProbingEndpoint(false)
      void window.abi.getActiveRoute().then((routeRes) => {
        if (routeRes.ok) setActiveRoute(routeRes.value)
      })
    }
  }, [pushToast])

  const systemMemMb = appInfo?.totalMemoryMb ?? 16384
  const sliderMaxMb = Math.max(4096, Math.min(32768, Math.floor(systemMemMb / 512) * 512))

  const updateSettings = async (patch: Partial<Settings>) => {
    const next = unwrap(await window.abi.updateSettings(patch))
    setSettings(next)
    if (patch.installDir !== undefined) await checkLibrary()
    if (patch.catalogUrl !== undefined || patch.installDir !== undefined) {
      void reloadCatalog()
    }
  }

  const updatePackOverride = async (
    packKey: string,
    patch: {
      memoryMb?: number | null
      javaPath?: string | null
      extraJvmArgs?: string | null
      resolution?: Settings["resolution"] | null
      jvmPreset?: JvmPreset | null
    }
  ) => {
    if (!settings) return
    const current = settings.packOverrides[packKey] ?? {}
    await updateSettings({
      packOverrides: {
        ...settings.packOverrides,
        [packKey]: { ...current, ...patch }
      }
    })
  }

  const resetPackOverrides = async (packKey: string) => {
    if (!settings) return
    const nextOverrides = { ...settings.packOverrides }
    delete nextOverrides[packKey]
    await updateSettings({ packOverrides: nextOverrides })
    pushToast('Параметры сборки сброшены к общим', 'info')
  }

  // Compute real pre-flight status for selected pack
  const selectedPreflight: PackPreflightStatus | null = useMemo(() => {
    if (!selected || !settings) return null
    const requiredJavaMajor = requiredJavaMajorForMinecraft(selected.minecraft)
    const activeJavaPath = selectedOverride?.javaPath ?? settings.javaPath ?? null
    const matchedActiveJava = activeJavaPath
      ? javaList.find((j) => j.path === activeJavaPath) ?? null
      : null
    const isAutoJava = !activeJavaPath
    const javaOk = isAutoJava || (matchedActiveJava ? matchedActiveJava.majorVersion === requiredJavaMajor : true)

    const recommendedJava =
      javaList.find((j) => j.majorVersion === requiredJavaMajor && j.managed) ??
      javaList.find((j) => j.majorVersion === requiredJavaMajor) ??
      null

    const defaultEffectiveMem =
      settings.defaultMemoryMb ??
      Math.min(selected.recommendedMemoryMb, Math.max(2048, systemMemMb - 2048))
    const activeMemoryMb = selectedOverride?.memoryMb ?? defaultEffectiveMem
    const safeRecommendedMem = Math.min(
      selected.recommendedMemoryMb,
      Math.max(2048, Math.floor((systemMemMb - 2048) / 512) * 512)
    )
    const memoryOk = activeMemoryMb >= safeRecommendedMem
    const profileOk = Boolean(activeProfile)

    const diskWarn = typeof freeDiskBytes === 'number' && freeDiskBytes < 5 * 1024 * 1024 * 1024
    const diskCritical = typeof freeDiskBytes === 'number' && freeDiskBytes < 2 * 1024 * 1024 * 1024

    return {
      requiredJavaMajor,
      activeJavaMajor: matchedActiveJava?.majorVersion ?? null,
      isAutoJava,
      recommendedJavaPath: recommendedJava?.path ?? null,
      recommendedJavaLabel: recommendedJava
        ? `Java ${recommendedJava.majorVersion} (${recommendedJava.version})`
        : null,
      javaOk,
      recommendedMemoryMb: safeRecommendedMem,
      activeMemoryMb,
      systemMemoryMb: systemMemMb,
      memoryOk,
      profileOk,
      freeDiskBytes,
      diskOk: !diskWarn,
      allReady: javaOk && memoryOk && profileOk && !diskCritical
    }
  }, [activeProfile, freeDiskBytes, javaList, selected, selectedOverride, settings, systemMemMb])

  const applyPreflightFix = async (packKey: string, mode: 'java' | 'memory' | 'all') => {
    if (!selectedPreflight || !selected || selected.key !== packKey) return
    const patch: { memoryMb?: number | null; javaPath?: string | null } = {}
    if (mode === 'java' || mode === 'all') {
      patch.javaPath = selectedPreflight.recommendedJavaPath ?? null
    }
    if (mode === 'memory' || mode === 'all') {
      patch.memoryMb = selectedPreflight.recommendedMemoryMb
    }
    await updatePackOverride(packKey, patch)
    if (mode === 'all') {
      pushToast(
        `Для «${selected.name}» настроены Java ${selectedPreflight.requiredJavaMajor} и ${formatMemoryGb(selectedPreflight.recommendedMemoryMb)} ОЗУ`,
        'ok'
      )
    } else if (mode === 'java') {
      pushToast(`Для «${selected.name}» выбрана Java ${selectedPreflight.requiredJavaMajor}`, 'ok')
    } else {
      pushToast(
        `Для «${selected.name}» выделено ${formatMemoryGb(selectedPreflight.recommendedMemoryMb)} ОЗУ`,
        'ok'
      )
    }
  }

  const handleAddRepo = async (repo: string, branch?: string) => {
    unwrap(await window.abi.addCustomRepo(repo, branch))
    const s = unwrap(await window.abi.getSettings())
    setSettings(s)
    await reloadCatalog()
    pushToast(`Репозиторий ${repo} добавлен`, 'ok')
  }

  const handleRemoveRepo = async (repo: string) => {
    unwrap(await window.abi.removeCustomRepo(repo))
    const s = unwrap(await window.abi.getSettings())
    setSettings(s)
    await reloadCatalog()
  }

  const execute = async <T,>(job: Job, invoke: () => Promise<Result<T>>): Promise<Result<T>> => {
    const { packKey, kind } = job
    if (queue.has(packKey)) {
      pushToast('Задача для этой сборки уже есть в загрузках', 'info')
      return {ok:false, error:{code:'cancelled',title:'Повторное действие',message:'Задача уже запущена.'}}
    }
    const result = await queue.run(job, () => {
      lastJobs.current.set(packKey, job)
      return invoke()
    })
    setPaused(prev => ({...prev, [packKey]: false}))
    if (!result.ok && ['conflict','no-profile'].includes(result.error.code)) return result
    const status = result.ok ? 'ok' : result.error.code === 'cancelled' ? 'cancelled' : 'error'
    const title = job.joinServer ? 'Вход на сервер' : jobNames[kind]
    const action = result.ok ? (kind === 'play' ? 'Игра запущена' : title + ' · готово') :
      title + ' · ' + (status === 'cancelled' ? 'отменено' : result.error.title)
    const record: CompletedTaskItem = {
      id: crypto.randomUUID(), job, packKey, action, status,
      packName: packsRef.current.find(p => p.key === packKey)?.name ?? packKey,
      finishedAt: new Date().toLocaleTimeString('ru-RU', { hour: '2-digit', minute: '2-digit' })
    }
    notify(record.packName+' · '+record.action)
    setCompletedTasks(prev => [record, ...prev.slice(0, 19)])
    if (!result.ok && result.error.code === 'filesystem') void checkLibrary()
    return result
  }

  const handleCheckPack = async (packKey: string) => {
    setActionError(null)
    const res = await execute({packKey, kind: 'check'}, () => window.abi.checkPack(packKey))
    if (!res.ok) {
      if (res.error.code !== "cancelled") setActionError(res.error)
    } else {
      pushToast('Проверка файлов завершена', 'ok')
    }
  }

  const handleRepairPack = async (packKey: string) => {
    setActionError(null)
    setRepairingPackKey(packKey)
    try {
      const res = await execute({packKey, kind: 'repair'}, () => window.abi.repairPack(packKey))
      if (!res.ok) {
        if (res.error.code !== "cancelled") setActionError(res.error)
        return
      }
      const { pack, repairedFiles, totalChecked } = res.value
      setCatalog((prev) => {
        if (!prev) return prev
        const nextPacks = prev.packs.map((p) => (p.key === pack.key ? pack : p))
        packsRef.current = nextPacks
        return { ...prev, packs: nextPacks }
      })
      setLastRepairByPack((prev) => ({
        ...prev,
        [packKey]: {
          repairedFiles,
          totalChecked,
          at: new Date().toISOString()
        }
      }))
      pushToast(
        repairedFiles > 0
          ? `Сборка «${pack.name}» починена: восстановлено ${repairedFiles} из ${totalChecked} файлов`
          : `Сборка «${pack.name}» в порядке: проверено ${totalChecked} файлов`,
        'ok'
      )
    } finally {
      setRepairingPackKey((cur) => (cur === packKey ? null : cur))
    }
  }

  const openCrashModalForPack = async (packKey: string) => {
    const cached = smartCrashByPack[packKey]
    if (cached) {
      setActiveCrashModal(cached)
      return
    }
    const res = await window.abi.getLastCrashReport(packKey)
    if (res.ok && res.value) {
      setSmartCrashByPack((prev) => ({ ...prev, [packKey]: res.value! }))
      setActiveCrashModal(res.value)
      return
    }
    setConsoleOpen(true)
  }

  const dismissAnnouncement = () => {
    if (!announcement) return
    setDismissedAnnouncementAt(announcement.updatedAt)
    try {
      window.localStorage.setItem(ANNOUNCEMENT_DISMISS_KEY, announcement.updatedAt)
    } catch {
      /* ignore */
    }
  }

  const handleInstallPack = async (
    packKey: string,
    resolutions?: Record<string, ConflictChoice>
  ): Promise<boolean> => {
    setActionError(null)
    const res = await execute({packKey, kind: 'install'}, () => window.abi.installPack(packKey, resolutions))
    if (!res.ok && res.error.code === 'cancelled') return false
    if (!res.ok) {
      if (res.error.code === 'conflict') {
        setConflictModal({ packKey, mode: 'install' })
      } else {
        setActionError(res.error)
      }
      return false
    }
    return true
  }

  useEffect(()=>{
    if(!activeProfile || !packs.length || !settings)return
    if(!restored.current) {
      restored.current=true
      const jobs=restorable(replay).filter(job=>packs.some(p=>p.key===job.packKey))
      if(jobs.length){
        setDownloadsOpen(true)
        pushToast('Восстановлено задач · '+jobs.length,'info')
        for(const job of jobs) {
          if(job.kind==='install')void handleInstallPack(job.packKey)
          if(job.kind==='repair')void handleRepairPack(job.packKey)
          if(job.kind==='check')void handleCheckPack(job.packKey)
        }
      } else setReplay([])
    }
    const tick=()=>{
      const now=new Date(),date=now.toLocaleDateString('sv-SE')
      const at=now.toTimeString().slice(0,5)
      const today={...lastRun}
      for(const pack of packs){
        const time=schedule[pack.key]
        if(!time||at<time||today[pack.key]===date||!pack.installedVersion||queue.has(pack.key)||pack.status==='running')continue
        today[pack.key]=date
        void handleInstallPack(pack.key)
      }
      if(JSON.stringify(today)!==JSON.stringify(lastRun))setLastRun(today)
    }
    tick()
    const timer=setInterval(tick,30000)
    return ()=>clearInterval(timer)
  },[activeProfile,catalog,settings,schedule,lastRun])

  const handlePlayPack = async (packKey: string, options: PlayOptions) => {
    const res = await execute({packKey, kind: 'play', joinServer: options.joinServer}, () => window.abi.playPack(packKey, options))
    if (res.ok || res.error.code === 'cancelled') return
    if (res.error.code === 'conflict') {
      setConflictModal({ packKey, mode: 'play', joinServer: options.joinServer })
    } else if (res.error.code === 'no-profile') {
      openPromptForActiveAuth({ packKey, options })
      void refreshAuthEndpointStatus()
      pushToast('Войдите в аккаунт перед запуском игры', 'warn')
    } else {
      setActionError(res.error)
    }
  }

  const runPack = async (pack: PackView, options: PlayOptions, signedIn: boolean) => {
    setActionError(null)
    if (pack.status === 'checking' || pack.status === 'downloading' || pack.status === 'launching') {
      return
    }
    if (pack.status === 'running') {
      setConsoleOpen(true)
      return
    }
    if (pack.status === 'conflict' && !options.resolutions) {
      setConflictModal({
        packKey: pack.key,
        mode: pack.installedVersion ? 'play' : 'install',
        joinServer: options.joinServer
      })
      return
    }
    if (!pack.installedVersion) {
      await handleInstallPack(pack.key)
      return
    }
    if (!signedIn) {
      openPromptForActiveAuth({ packKey: pack.key, options })
      return
    }
    await handlePlayPack(pack.key, options)
  }

  const handlePrimaryAction = async (
    pack: PackView,
    options: PlayOptions = {},
    signedIn = Boolean(activeProfile)
  ) => {
    if (startLock.current || checkingAccount || repairingPackKey === pack.key) return
    startLock.current = true
    setStarting(pack.key)
    try {
      await runPack(pack, { ...options, joinServer: options.joinServer === true }, signedIn)
    } finally {
      startLock.current = false
      setStarting(null)
    }
  }

  const retryJob = (job: Job) => {
    const pack = packsRef.current.find(p => p.key === job.packKey)
    if (!pack) return
    setDownloadsOpen(false)
    showPack(job.packKey)
    switch (job.kind) {
      case 'play':
        if (!pack.installedVersion || (job.joinServer && !pack.server)) {
          pushToast('Сборка или сервер больше недоступны. Проверьте библиотеку.', 'warn')
          return
        }
        void handlePrimaryAction(pack, { joinServer: job.joinServer === true })
        break
      case 'install': void handleInstallPack(job.packKey); break
      case 'repair': void handleRepairPack(job.packKey); break
      case 'check': void handleCheckPack(job.packKey); break
    }
  }

  const closeAuthPrompt = () => {
    if (currentPrompt.current === authModalState) {
      setAuthModalState({ open: false, mode: 'login' })
    }
  }

  const handleLoginSuccess = (nextState: AuthState) => {
    setAuthState(nextState)
    void refreshAuthEndpointStatus()
    if (currentPrompt.current !== authModalState) return

    const { play } = authModalState
    closeAuthPrompt()
    const active = nextState.accounts.find(account => account.uuid === nextState.activeUuid)
    if (!active || active.expired) return
    pushToast(`Добро пожаловать, ${active.username}!`, 'ok')
    if (!play) return

    const pack = packsRef.current.find(item => item.key === play.packKey)
    if (!pack?.installedVersion || pack.status === 'not-installed') {
      pushToast('Сборка больше не установлена. Выберите её в библиотеке.', 'warn')
      return
    }
    // The render that submitted the form still has the previous account.
    void handlePrimaryAction(pack, play.options, true)
  }

  const handleOpenFolder = (packKey: string, subfolder?: PackSubfolder) => {
    void window.abi.openInstanceFolder(packKey, subfolder).then((res) => {
      if (!res.ok) pushToast(res.error.message, 'warn')
    })
  }

  const handleCopyAddress = (addr: string) => {
    if(!navigator.clipboard) {pushToast(addr);return}
    void navigator.clipboard.writeText(addr).then(()=>pushToast('Адрес сервера скопирован','ok'),()=>pushToast(addr))
  }

  const cycleTheme = () => {
    if (!settings) return
    const next =
      settings.theme === 'dark' ? 'light' : settings.theme === 'light' ? 'system' : 'dark'
    void updateSettings({ theme: next })
  }

  const ThemeIcon =
    !settings || settings.theme === 'system'
      ? Monitor
      : settings.theme === 'dark'
        ? Moon
        : Sun

  const activeOpsCount = Object.keys(progressByPack).length
  const updatesCount = packs.filter(
    (p) => p.status === 'update-available' || p.status === 'conflict'
  ).length
  const runningCount = packs.filter(
    (p) => p.status === 'running' || p.status === 'launching'
  ).length
  const crashes = Object.values(lastCrashByPack)
  const hasLauncherUpdate =
    updateState?.phase === 'available' ||
    updateState?.phase === 'downloading' ||
    updateState?.phase === 'downloaded' ||
    updateState?.phase === 'installing'
  const updatePct =
    updateState && updateState.progressBytesTotal > 0
      ? Math.min(
          100,
          Math.round((updateState.progressBytesDone / updateState.progressBytesTotal) * 100)
        )
      : 0

  const packNews = useMemo(
    () => (selected && news ? news.items.filter((n) => n.packKey === selected.key) : []),
    [news, selected]
  )

  const selectedProgress = selected ? progressByPack[selected.key] : undefined
  const selectedIsBusy =
    selected !== null &&
    (selected.status === 'checking' ||
      selected.status === 'downloading' ||
      selected.status === 'launching' ||
      selected.status === 'running')

  const effectiveMemoryMb =
    selectedOverride?.memoryMb ??
    settings?.defaultMemoryMb ??
    selected?.recommendedMemoryMb ??
    8192
  const hasAnyOverride = Boolean(
    selectedOverride?.resolution || selectedOverride?.memoryMb ||
      selectedOverride?.javaPath ||
      selectedOverride?.extraJvmArgs ||
      selectedOverride?.jvmPreset
  )

  const showAnnouncement = Boolean(
    announcement &&
      announcement.active &&
      announcement.updatedAt !== dismissedAnnouncementAt
  )

  const canJoin = !!selected?.server && isAllowedServerHost(selected.server.host)
  const launchLabel = (pack: PackView) => {
    if (checkingAccount) return 'Проверяем вход…'
    if (!activeProfile && pack.installedVersion && !selectedIsBusy && pack.status !== 'conflict') {
      return 'Войти и играть'
    }
    switch (pack.status) {
      case 'not-installed':
        return 'Установить сборку'
      case 'checking':
        return 'Проверка…'
      case 'downloading':
        return 'Загрузка…'
      case 'update-available':
        return 'Обновить и играть'
      case 'conflict':
        return 'Решить конфликты'
      case 'launching':
        return progressByPack[pack.key]?.label === 'Запуск Java' ? 'Запуск Java…' : progressByPack[pack.key]?.label === 'Проверка модуля авторизации' ? 'Авторизация…' : 'Запуск игры…'
      case 'running':
        return 'Открыть консоль'
      case 'error':
        return 'Повторить'
      case 'ready':
        return 'Играть'
    }
  }

  const statusToneClass = (status: PackView['status']) => {
    switch (status) {
      case 'ready':
      case 'running':
        return 'text-emerald-700 dark:text-emerald-400'
      case 'update-available':
      case 'conflict':
        return 'text-amber-700 dark:text-amber-400'
      case 'downloading':
      case 'checking':
      case 'launching':
        return 'text-sky-700 dark:text-sky-400'
      case 'error':
        return 'text-rose-700 dark:text-rose-400'
      default:
        return 'text-slate-500 dark:text-slate-400'
    }
  }

  const linkedKey = selected?.server ? serverKey(selected.server.host, selected.server.port) : ''
  const conflictPack = conflictModal
    ? packs.find((p) => p.key === conflictModal.packKey) ?? null
    : null

  return (
    <MotionConfig reducedMotion={reducedMotion ? 'always' : 'user'}>
      <div ref={restoreDesign} className={`plus-app flex flex-col h-screen w-screen bg-[#edf2f8] dark:bg-[#080c12] text-slate-900 dark:text-slate-100 overflow-hidden relative${reducedMotion ? ' plus-reduced-motion' : ''}`}>
        {/* Frameless Desktop Titlebar */}
        <header
          data-tauri-drag-region
          className="titlebar-drag h-11 pl-4 flex items-center justify-between gap-4 border-b border-slate-200 dark:border-slate-800/90 bg-white/95 dark:bg-[#0b1019]/95 shrink-0 z-40"
        >
          <div data-tauri-drag-region className="flex items-center gap-2.5 min-w-0">
            <AbiLogo size={24} />
            <span
              data-tauri-drag-region
              className="font-display text-sm font-bold tracking-tight whitespace-nowrap shrink-0"
            >
              AbiLauncher
            </span>
            <span
              data-tauri-drag-region
              className="text-xs font-mono-tabular text-slate-400 dark:text-slate-500 whitespace-nowrap shrink-0"
            >
              v{appInfo?.version ?? '0.8.1'}
            </span>
            {(updateState?.phase === 'downloading' || updateState?.phase === 'installing') && (
              <span className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-md bg-emerald-600/12 dark:bg-emerald-500/15 text-[11px] font-mono-tabular font-semibold text-emerald-700 dark:text-emerald-400 whitespace-nowrap shrink-0">
                <Loader2 className="w-3 h-3 animate-spin" />
                {updateState.phase === 'installing'
                  ? `Установка v${updateState.latestVersion ?? ''}…`
                  : `Обновление v${updateState.latestVersion ?? ''}: ${updatePct}%`}
              </span>
            )}
          </div>

          <div className="titlebar-no-drag flex items-center h-full">
            <div className="flex items-center gap-1 pr-2">
              <Activity packs={packs} version={appInfo?.version}/>
              <button
                type="button"
                onClick={() => setDownloadsOpen((v) => !v)}
                className={`inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-xs font-medium transition-colors whitespace-nowrap shrink-0 ${
                  downloadsOpen
                    ? 'bg-emerald-600/12 dark:bg-emerald-500/15 text-emerald-700 dark:text-emerald-400'
                    : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800/80'
                }`}
                title="Открыть выдвижную панель загрузок"
              >
                {activeOpsCount > 0 ? (
                  <Loader2 className="w-3.5 h-3.5 animate-spin text-emerald-500" />
                ) : (
                  <Download className="w-3.5 h-3.5" />
                )}
                <span>Загрузки</span>
                {(activeOpsCount > 0 || updatesCount > 0) && (
                  <span className="font-mono-tabular text-[11px] font-semibold text-emerald-700 dark:text-emerald-400">
                    ({activeOpsCount > 0 ? activeOpsCount : updatesCount})
                  </span>
                )}
              </button>

              <button
                type="button"
                onClick={() => setConsoleOpen((v) => !v)}
                className={`inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-xs font-medium transition-colors whitespace-nowrap shrink-0 ${
                  consoleOpen
                    ? 'bg-emerald-600/12 dark:bg-emerald-500/15 text-emerald-700 dark:text-emerald-400'
                    : crashes.length > 0
                      ? 'text-rose-600 dark:text-rose-400 hover:bg-rose-500/10'
                      : 'text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800/80'
                }`}
                title="Открыть выдвижную консоль игры"
              >
                <Terminal className="w-3.5 h-3.5" />
                <span>Консоль</span>
                {(runningCount > 0 || crashes.length > 0) && (
                  <span
                    className={`font-mono-tabular text-[11px] font-semibold ${
                      crashes.length > 0
                        ? 'text-rose-600 dark:text-rose-400'
                        : 'text-emerald-700 dark:text-emerald-400'
                    }`}
                  >
                    · {crashes.length > 0 ? 'краш' : 'активна'}
                  </span>
                )}
              </button>

              <span className="h-4 w-px bg-slate-200 dark:bg-slate-800 mx-1" aria-hidden="true" />

              {settings && (
                <button
                  type="button"
                  onClick={cycleTheme}
                  className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-xs font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800/80 transition-colors whitespace-nowrap shrink-0"
                  title="Переключить тему оформления"
                >
                  <ThemeIcon className="w-3.5 h-3.5" />
                  <span>
                    {settings.theme === 'dark'
                      ? 'Тёмная'
                      : settings.theme === 'light'
                        ? 'Светлая'
                        : 'Системная'}
                  </span>
                </button>
              )}
            </div>

            {/* Native window controls */}
            <div className="flex items-stretch h-full border-l border-slate-200 dark:border-slate-800/80">
              <button
                type="button"
                aria-label="Свернуть окно"
                title="Свернуть"
                onClick={() => void window.abi.windowMinimize()}
                className="w-11 h-full flex items-center justify-center text-slate-500 dark:text-slate-400 hover:bg-slate-200/70 dark:hover:bg-slate-800 hover:text-slate-900 dark:hover:text-slate-100 transition-colors"
              >
                <Minus className="w-3.5 h-3.5" />
              </button>
              {settings?.resizableWindow && (
                <button
                  type="button"
                  aria-label="Развернуть или восстановить окно"
                  title="Развернуть / Восстановить"
                  onClick={() => void window.abi.windowToggleMaximize()}
                  className="w-11 h-full flex items-center justify-center text-slate-500 dark:text-slate-400 hover:bg-slate-200/70 dark:hover:bg-slate-800 hover:text-slate-900 dark:hover:text-slate-100 transition-colors"
                >
                  <Square className="w-3 h-3" />
                </button>
              )}
              <button
                type="button"
                aria-label="Закрыть лаунчер"
                title="Закрыть"
                onClick={() => void window.abi.windowClose()}
                className="w-11 h-full flex items-center justify-center text-slate-500 dark:text-slate-400 hover:bg-rose-600 hover:text-white transition-colors"
              >
                <X className="w-4 h-4" />
              </button>
            </div>
          </div>
        </header>

        {/* Site Announcement / Maintenance Banner */}
        <AnimatePresence>
          {showAnnouncement && announcement && (
            <motion.div
              initial={{ height: 0, opacity: 0 }}
              animate={{ height: 'auto', opacity: 1 }}
              exit={{ height: 0, opacity: 0 }}
              transition={{ duration: 0.18 }}
              className={`border-b px-4 py-2 shrink-0 overflow-hidden ${
                announcement.level === 'danger'
                  ? 'border-rose-500/35 bg-rose-500/12 text-rose-900 dark:text-rose-200'
                  : announcement.level === 'warning'
                    ? 'border-amber-500/35 bg-amber-500/12 text-amber-900 dark:text-amber-200'
                    : 'border-sky-500/30 bg-sky-500/10 text-sky-900 dark:text-sky-200'
              }`}
              role="region"
              aria-label="Объявление сервера"
            >
              <div className="flex items-center justify-between gap-3 text-xs">
                <div className="flex items-start sm:items-center gap-2.5 min-w-0 flex-1">
                  {announcement.level === 'danger' ? (
                    <ShieldAlert className="w-4 h-4 text-rose-600 dark:text-rose-400 shrink-0 mt-0.5 sm:mt-0" />
                  ) : announcement.level === 'warning' ? (
                    <AlertTriangle className="w-4 h-4 text-amber-600 dark:text-amber-400 shrink-0 mt-0.5 sm:mt-0" />
                  ) : (
                    <Info className="w-4 h-4 text-sky-600 dark:text-sky-400 shrink-0 mt-0.5 sm:mt-0" />
                  )}
                  <div className="min-w-0 flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
                    {announcement.title && (
                      <span className="font-bold shrink-0">{announcement.title}</span>
                    )}
                    {announcement.message && (
                      <span className="opacity-90 break-words">{announcement.message}</span>
                    )}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={dismissAnnouncement}
                  aria-label="Закрыть объявление"
                  title="Скрыть объявление"
                  className="p-1 rounded-md hover:bg-black/10 dark:hover:bg-white/10 transition-colors shrink-0"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        {/* Main Split Body */}
        <div className="flex flex-1 min-h-0 relative">
          {/* Left Pack-First Sidebar */}
          <aside className="pack-rail w-[264px] shrink-0 border-r border-slate-200 dark:border-slate-800/90 bg-white/80 dark:bg-[#0b111c] flex flex-col">
            <button className="library-toggle" aria-pressed={mainView==='library'} onClick={()=>setMainView('library')}><LibraryBig size={18}/>Библиотека</button>
            <div className="px-4 pt-4 pb-2.5 flex items-center justify-between gap-2">
              <span className="text-xs font-semibold text-slate-500 dark:text-slate-400">
                Мои сборки ({packs.length})
              </span>
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => void reloadCatalog()}
                  disabled={loadingCatalog}
                  title="Обновить каталог из GitHub"
                  aria-label="Обновить каталог"
                  className="p-1.5 rounded-md text-slate-500 hover:text-slate-900 dark:hover:text-slate-100 hover:bg-slate-200/70 dark:hover:bg-slate-800 transition-colors"
                >
                  <RefreshCw className={`w-3.5 h-3.5 ${loadingCatalog ? 'animate-spin' : ''}`} />
                </button>
                <button
                  type="button"
                  onClick={() => setAddRepoOpen(true)}
                  title="Добавить сборку по ссылке GitHub"
                  aria-label="Добавить сборку по ссылке GitHub"
                  className="p-1.5 rounded-md text-slate-500 hover:text-emerald-700 dark:hover:text-emerald-400 hover:bg-emerald-500/10 transition-colors"
                >
                  <Plus className="w-3.5 h-3.5" />
                </button>
              </div>
            </div>

            {/* Pack List */}
            <nav className="flex-1 overflow-y-auto px-2.5 space-y-1" aria-label="Библиотека сборок">
              {packs.length === 0 && loadingCatalog && (
                <div className="py-8 text-center text-xs text-slate-500 dark:text-slate-400 flex flex-col items-center gap-2">
                  <Loader2 className="w-4 h-4 animate-spin text-emerald-500" />
                  <span>Загрузка каталога…</span>
                </div>
              )}

              {[...packs].sort((a,b)=>Number(stars.includes(b.key))-Number(stars.includes(a.key))).map((pack) => {
                const isSelected = mainView === 'pack' && selected?.key === pack.key
                const op = progressByPack[pack.key]
                const opPct =
                  op && op.bytesTotal > 0
                    ? Math.min(100, Math.round((op.bytesDone / op.bytesTotal) * 100))
                    : null

                return (
                  <button
                    key={pack.key}
                    aria-current={isSelected?"page":undefined}
                    type="button"
                    onClick={() => {
                      setActionError(null)
                      showPack(pack.key)
                    }}
                    className={`w-full text-left p-2.5 rounded-lg transition-colors flex items-start gap-3 ${
                      isSelected
                        ? 'bg-emerald-600/12 dark:bg-emerald-500/14 text-slate-950 dark:text-white'
                        : 'hover:bg-slate-200/60 dark:hover:bg-slate-800/60 text-slate-800 dark:text-slate-200'
                    }`}
                  >
                    <PackCover
                      src={pack.coverDataUrl}
                      alt={pack.name}
                      name={pack.name}
                      className="w-11 h-11 rounded-md shrink-0 border border-slate-300/60 dark:border-slate-700/70"
                    />
                    <div className="min-w-0 flex-1 space-y-0.5">
                      <div className="flex items-center justify-between gap-1.5">
                        <span className="text-xs font-bold truncate leading-snug">{pack.name}</span>
                        {(smartCrashByPack[pack.key] || lastCrashByPack[pack.key]) && (
                          <span
                            title="Есть отчёт о последнем краше"
                            className="shrink-0 text-rose-600 dark:text-rose-400"
                          >
                            <Bug className="w-3 h-3" />
                          </span>
                        )}
                      </div>
                      <div className="text-[11px] text-slate-500 dark:text-slate-400 truncate font-mono-tabular">
                        {pack.installedVersion
                          ? formatPackVersion(pack.installedVersion)
                          : formatPackVersion(pack.version)}
                        {(pack.playtimeSeconds ?? 0) > 0
                          ? ` · ${formatPlaytimeRu(pack.playtimeSeconds!)}`
                          : ''}
                      </div>
                      <div
                        title={
                          pack.status === 'update-available'
                            ? `Доступна версия ${formatPackVersion(pack.version)}`
                            : undefined
                        }
                        className={`text-[11px] font-medium truncate ${statusToneClass(pack.status)}`}
                      >
                        {op
                          ? opPct !== null
                            ? `${STAGE_LABELS[op.stage]} ${opPct}%`
                            : STAGE_LABELS[op.stage]
                          : pack.status === 'conflict'
                            ? `Конфликт (${pack.conflicts.length})`
                            : STATUS_LABELS[pack.status].label}
                      </div>
                      {op && (
                        <div className="h-1 w-full rounded-full bg-slate-200 dark:bg-slate-800 overflow-hidden mt-1">
                          <div
                            className={`h-full bg-emerald-500 transition-[width] duration-200 ${
                              opPct === null ? 'w-1/3 animate-pulse' : ''
                            }`}
                            style={opPct !== null ? { width: `${opPct}%` } : undefined}
                          />
                        </div>
                      )}
                    </div>
                  </button>
                )
              })}

              <button
                type="button"
                onClick={() => setAddRepoOpen(true)}
                className="w-full mt-2 px-3 py-2.5 rounded-lg border border-dashed border-slate-300 dark:border-slate-700/80 text-xs font-medium text-slate-500 dark:text-slate-400 hover:text-emerald-700 dark:hover:text-emerald-400 hover:border-emerald-500/50 transition-colors flex items-center justify-center gap-1.5"
              >
                <Plus className="w-3.5 h-3.5" />
                <span>Добавить сборку</span>
              </button>
            </nav>

            {/* Bottom Global Utilities */}
            <div className="p-2.5 border-t border-slate-200 dark:border-slate-800/90 space-y-1">
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => setMainView('servers')}
                  className={`flex-1 min-w-0 px-2 py-2 rounded-lg text-xs font-medium flex items-center justify-between gap-1.5 transition-colors ${
                    mainView === 'servers'
                      ? 'bg-emerald-600/12 dark:bg-emerald-500/14 text-emerald-800 dark:text-emerald-300 font-semibold'
                      : 'text-slate-700 dark:text-slate-300 hover:bg-slate-200/60 dark:hover:bg-slate-800/60'
                  }`}
                >
                  <span className="inline-flex items-center gap-1.5 min-w-0">
                    <Server className="w-4 h-4 shrink-0" />
                    <span className="truncate">Все серверы</span>
                  </span>
                  <span className="font-mono-tabular text-[11px] text-slate-400 shrink-0">
                    {packs.filter((p) => p.server && isAllowedServerHost(p.server.host)).length}
                  </span>
                </button>

                <Tooltip content="Discord-сервер" compact>
                  <button
                    type="button"
                    aria-label="Discord"
                    onClick={() => {
                      void openUrl('https://discord.gg/AmCY3MCvtw').catch(() => {
                        window.open('https://discord.gg/AmCY3MCvtw', '_blank', 'noopener,noreferrer')
                      })
                    }}
                    className="w-7 h-7 shrink-0 rounded-lg border border-slate-200/80 dark:border-slate-800/90 bg-slate-100/70 dark:bg-slate-900/60 text-slate-600 dark:text-slate-300 hover:border-[#5865F2]/50 hover:bg-[#5865F2]/12 hover:text-[#5865F2] dark:hover:text-[#7984F5] flex items-center justify-center transition-colors"
                  >
                    <svg className="w-3.5 h-3.5" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                      <path d="M20.317 4.37a19.791 19.791 0 0 0-4.885-1.515.074.074 0 0 0-.079.037c-.21.375-.444.864-.608 1.25a18.27 18.27 0 0 0-5.487 0 12.64 12.64 0 0 0-.617-1.25.077.077 0 0 0-.079-.037A19.736 19.736 0 0 0 3.677 4.37a.07.07 0 0 0-.032.027C.533 9.046-.32 13.58.099 18.057a.082.082 0 0 0 .031.057 19.9 19.9 0 0 0 5.993 3.03.078.078 0 0 0 .084-.028c.462-.63.874-1.295 1.226-1.994.021-.041.001-.09-.041-.106a13.107 13.107 0 0 1-1.872-.892.077.077 0 0 1-.008-.128 10.2 10.2 0 0 0 .372-.292.074.074 0 0 1 .077-.01c3.928 1.793 8.18 1.793 12.061 0a.074.074 0 0 1 .078.01c.12.098.246.198.373.292a.077.077 0 0 1-.006.127 12.299 12.299 0 0 1-1.873.892.077.077 0 0 0-.041.107c.36.698.772 1.362 1.225 1.993a.076.076 0 0 0 .084.028 19.839 19.839 0 0 0 6.002-3.03.077.077 0 0 0 .032-.054c.5-5.177-.838-9.674-3.549-13.66a.061.061 0 0 0-.031-.028zM8.02 15.33c-1.183 0-2.157-1.085-2.157-2.419 0-1.333.956-2.419 2.157-2.419 1.21 0 2.176 1.096 2.157 2.42 0 1.333-.956 2.418-2.157 2.418zm7.975 0c-1.183 0-2.157-1.085-2.157-2.419 0-1.333.955-2.419 2.157-2.419 1.21 0 2.176 1.096 2.157 2.42 0 1.333-.946 2.418-2.157 2.418z" />
                    </svg>
                  </button>
                </Tooltip>

                <Tooltip content="Telegram-канал" compact>
                  <button
                    type="button"
                    aria-label="Telegram"
                    onClick={() => {
                      void openUrl('https://t.me/AbiBok_TFG').catch(() => {
                        window.open('https://t.me/AbiBok_TFG', '_blank', 'noopener,noreferrer')
                      })
                    }}
                    className="w-7 h-7 shrink-0 rounded-lg border border-slate-200/80 dark:border-slate-800/90 bg-slate-100/70 dark:bg-slate-900/60 text-slate-600 dark:text-slate-300 hover:border-[#229ED9]/50 hover:bg-[#229ED9]/12 hover:text-[#229ED9] dark:hover:text-[#38BDF8] flex items-center justify-center transition-colors"
                  >
                    <svg className="w-3.5 h-3.5" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                      <path d="M11.944 0A12 12 0 0 0 0 12a12 12 0 0 0 12 12 12 12 0 0 0 12-12A12 12 0 0 0 12 0a12 12 0 0 0-.056 0zm4.962 7.224c.1-.002.321.023.465.14a.506.506 0 0 1 .171.325c.016.093.036.306.02.472-.18 1.898-.962 6.502-1.36 8.627-.168.9-.499 1.201-.82 1.23-.696.065-1.225-.46-1.9-.902-1.056-.693-1.653-1.124-2.678-1.8-1.185-.78-.417-1.21.258-1.91.177-.184 3.247-2.977 3.307-3.23.007-.032.014-.15-.056-.212s-.174-.041-.249-.024c-.106.024-1.793 1.14-5.061 3.345-.48.33-.913.49-1.302.48-.428-.008-1.252-.241-1.865-.44-.752-.245-1.349-.374-1.297-.789.027-.216.325-.437.893-.663 3.498-1.524 5.83-2.529 6.998-3.014 3.332-1.386 4.025-1.627 4.476-1.635z" />
                    </svg>
                  </button>
                </Tooltip>
              </div>

              <button
                type="button"
                onClick={() => setMainView('settings')}
                className={`w-full px-3 py-2 rounded-lg text-xs font-medium flex items-center justify-between transition-colors ${
                  mainView === 'settings'
                    ? 'bg-emerald-600/12 dark:bg-emerald-500/14 text-emerald-800 dark:text-emerald-300 font-semibold'
                    : 'text-slate-700 dark:text-slate-300 hover:bg-slate-200/60 dark:hover:bg-slate-800/60'
                }`}
              >
                <span className="inline-flex items-center gap-2">
                  <SettingsIcon className="w-4 h-4 shrink-0" />
                  <span>Настройки</span>
                </span>
                {hasLauncherUpdate && updateState?.latestVersion && (
                  <span className="text-[11px] font-mono-tabular font-medium text-emerald-700 dark:text-emerald-400">
                    v{updateState.latestVersion}
                  </span>
                )}
              </button>

              {activeRoute && (
                <button
                  type="button"
                  onClick={() => setMainView('settings')}
                  title={`Активный маршрут подключения: ${activeRoute.baseUrl}`}
                  className="w-full px-3 py-1 rounded-md text-[11px] text-slate-500 dark:text-slate-400 hover:bg-slate-200/50 dark:hover:bg-slate-800/50 flex items-center justify-between gap-2 transition-colors"
                >
                  <span className="inline-flex items-center gap-1.5 min-w-0 truncate">
                    <span
                      className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                        activeRoute.route === 'domain'
                          ? 'bg-emerald-500'
                          : activeRoute.route === 'cloudflare'
                            ? 'bg-sky-500'
                            : 'bg-amber-500'
                      }`}
                    />
                    <span className="truncate font-mono-tabular">
                      {activeRoute.route === 'domain'
                        ? 'abiclub.of.by'
                        : activeRoute.route === 'cloudflare'
                          ? 'eu.abiclub.of.by'
                          : 'Прямой IP'}
                    </span>
                  </span>
                  <span className="text-[10px] opacity-75 shrink-0">Маршрут</span>
                </button>
              )}

              <div className="pt-1.5 mt-1 border-t border-slate-200/80 dark:border-slate-800/80">
                <AuthAccountCard
                  authState={authState}
                  endpointStatus={authEndpoint}
                  siteUrl={authConfig.siteUrl}
                  switchingUuid={switchingAccountUuid}
                  probingEndpoint={probingEndpoint}
                  onOpenLogin={(mode, initialLogin) =>
                    setAuthModalState({ open: true, mode, initialLogin })
                  }
                  onSwitchAccount={handleSwitchAccount}
                  onLogout={handleLogoutAccount}
                  onProbeEndpoint={handleProbeAuthEndpoint}
                  onOpenSitePage={(pagePath) => {
                    void window.abi.authOpenSitePage(pagePath)
                  }}
                />
              </div>
            </div>
          </aside>

          {/* Main Viewport */}
          <main className="flex-1 min-w-0 flex flex-col bg-[#f5f8fc] dark:bg-[#080c12]">
            {libraryIssue && (
              <div role="alert" className="flex flex-wrap items-center gap-3 border-b border-amber-500/30 bg-amber-500/10 px-5 py-3 text-xs text-amber-900 dark:text-amber-100">
                <HardDrive size={18} aria-hidden />
                <div className="min-w-0 flex-1 basis-52 break-words">
                  <strong>Проверьте папку игр</strong>
                  <p className="mt-1">{libraryIssue}</p>
                </div>
                <button className="underline" onClick={async () => {
                  const result = await window.abi.libraryStatus?.(true)
                  if (result && !result.ok) pushToast(result.error.message, 'warn')
                }}>Открыть доступную папку</button>
                <button className="rounded-lg border border-amber-500/50 px-3 py-2 font-semibold"
                  onClick={async () => { if (await checkLibrary()) await reloadCatalog() }}>Повторить</button>
              </div>
            )}
            {mainView==='library'&&<Library packs={packs} stars={stars} star={star} open={p=>showPack(p.key)} add={()=>setAddRepoOpen(true)} openFolder={packKey=>handleOpenFolder(packKey,'root')} play={(p,join)=>{showPack(p.key);void handlePrimaryAction(p,join?{joinServer:true}:undefined)}}/>}
            {mainView === 'servers' && (
              <div className="flex-1 overflow-y-auto">
                <Suspense fallback={<div role="status" className="p-6 text-sm text-slate-400">Открываем раздел…</div>}>
<AllServersView
                  packs={packs}
                  serverStatuses={serverStatuses}
                  serverCheckedAt={serverCheckedAt}
                  pingingServers={pingingServers}
                  onPingServer={(h, p) => void pingOneServer(h, p)}
                  onJoinPack={(packKey) => {
                    showPack(packKey)
                    const target = packs.find((p) => p.key === packKey)
                    if (target) void handlePrimaryAction(target, { joinServer: true })
                  }}
                  onToast={pushToast}
                />
</Suspense>
              </div>
            )}

            {mainView === 'settings' && settings && (
              <div className="flex-1 overflow-y-auto">
                <Suspense fallback={<div role="status" className="p-6 text-sm text-slate-400">Открываем раздел…</div>}>
<GlobalSettingsView
                  hangAccount={activeAuthSession ?? undefined}
                  appInfo={appInfo}
                  settings={settings}
                  systemTheme={systemTheme}
                  packs={packs}
                  javaList={javaList}
                  updateState={updateState}
                  activeRoute={activeRoute}
                  checkingRoute={checkingRoute}
                  onRefreshRoute={refreshActiveRoute}
                  onUpdateSettings={updateSettings}
                  onPickDirectory={async () => {
                    const dir = unwrap(await window.abi.pickDirectory(settings.installDir))
                    if (dir) await updateSettings({ installDir: dir })
                  }}
                  onPickJava={async () => unwrap(await window.abi.pickJavaExecutable())}
                  onRefreshJava={refreshJava}
                  onTestJava={async (p) => unwrap(await window.abi.testJava(p))}
                  onOpenAddRepo={() => setAddRepoOpen(true)}
                  onRemoveRepo={handleRemoveRepo}
                  onExportDiagnostics={async () => unwrap(await window.abi.exportDiagnostics())}
                  onCheckUpdate={async () =>
                    setUpdateState(unwrap(await window.abi.checkLauncherUpdate()))
                  }
                  onDownloadUpdate={async () =>
                    setUpdateState(unwrap(await window.abi.downloadLauncherUpdate()))
                  }
                  onCancelUpdateDownload={async () => {
                    unwrap(await window.abi.cancelLauncherUpdateDownload())
                  }}
                  onInstallUpdate={async () => {
                    unwrap(await window.abi.installLauncherUpdate())
                  }}
                  onOpenReleasePage={async () => {
                    unwrap(await window.abi.openLauncherReleasePage())
                  }}
                  onOpenConsole={() => setConsoleOpen(true)}
                  onToast={pushToast}
                  reducedMotion={reducedMotion}
                  onToggleReducedMotion={handleToggleReducedMotion}
                />
</Suspense>
              </div>
            )}

            {mainView === 'pack' && !selected && (
              <div className="flex-1 flex items-center justify-center p-8">
                <div className="max-w-md text-center space-y-4">
                  <h2 className="text-lg font-bold text-slate-900 dark:text-slate-100">
                    {loadingCatalog ? 'Загружаем каталог сборок…' : 'Каталог сборок пуст'}
                  </h2>
                  <p className="text-xs text-slate-600 dark:text-slate-400">
                    {loadingCatalog
                      ? 'Подключаемся к GitHub для получения списка сборок AbiLauncher.'
                      : 'Проверьте подключение к интернету, адрес каталога в настройках или подключите репозиторий сборки вручную.'}
                  </p>
                  {!loadingCatalog && (
                    <div className="flex items-center justify-center gap-2.5">
                      <button
                        type="button"
                        onClick={() => void reloadCatalog()}
                        className="inline-flex items-center gap-1.5 px-4 py-2 text-xs font-semibold rounded-lg bg-emerald-600 hover:bg-emerald-700 text-white"
                      >
                        <RefreshCw className="w-3.5 h-3.5" />
                        <span>Повторить</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => setAddRepoOpen(true)}
                        className="inline-flex items-center gap-1.5 px-4 py-2 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700"
                      >
                        <Plus className="w-3.5 h-3.5" />
                        <span>Добавить репозиторий</span>
                      </button>
                    </div>
                  )}
                </div>
              </div>
            )}

            {mainView === 'pack' && selected && (
              <>
                <div ref={scroll} className="pack-scroll flex-1 overflow-y-auto">
                  <GameCover p={selected} compact={packTab!=='overview'} stars={stars} star={star}
                    label={launchLabel(selected)}
                    busy={checkingAccount||starting!==null||repairingPackKey===selected.key}
                    server={serverStatuses[linkedKey]} canJoin={canJoin}
                    launch={joinServer => void handlePrimaryAction(selected, { joinServer })}/>
                  {/* Live Operation Strip */}
                  {selectedProgress && (
                    <div className="px-6 py-3 bg-emerald-600/[0.08] dark:bg-emerald-500/[0.1] border-b border-emerald-500/20 flex flex-wrap items-center justify-between gap-4">
                      {(() => {
                        const pct =
                          selectedProgress.bytesTotal > 0
                            ? Math.min(
                                100,
                                Math.round(
                                  (selectedProgress.bytesDone / selectedProgress.bytesTotal) * 100
                                )
                              )
                            : null
                        return (
                          <>
                            <div className="flex-1 min-w-[220px] space-y-1.5">
                              <div className="flex items-center justify-between text-xs gap-2">
                                <span className="font-semibold text-slate-900 dark:text-slate-100 inline-flex items-center gap-1.5 truncate">
                                  <Loader2 className="w-3.5 h-3.5 animate-spin text-emerald-600 dark:text-emerald-400 shrink-0" />
                                  <span className="truncate">
                                    {STAGE_LABELS[selectedProgress.stage]} — {selectedProgress.label}
                                  </span>
                                </span>
                                <span className="font-mono-tabular text-emerald-700 dark:text-emerald-400 font-semibold whitespace-nowrap shrink-0">
                                  {pct !== null ? `${pct}%` : '…'}
                                  {selectedProgress.speed > 0
                                    ? ` · ${formatSpeed(selectedProgress.speed)} ${remainingTime(selectedProgress)}`
                                    : ''}
                                </span>
                              </div>
                              <div className="h-1.5 w-full rounded-full bg-slate-200 dark:bg-slate-800 overflow-hidden">
                                <div
                                  className={`h-full bg-emerald-600 dark:bg-emerald-500 transition-[width] duration-200 ${
                                    pct === null ? 'w-1/3 animate-pulse' : ''
                                  }`}
                                  style={pct !== null ? { width: `${pct}%` } : undefined}
                                />
                              </div>
                            </div>
                            <div className="flex items-center gap-2 shrink-0">
                              <span className="text-xs font-mono-tabular text-slate-600 dark:text-slate-400">
                                {selectedProgress.bytesTotal > 0
                                  ? `${formatBytes(selectedProgress.bytesDone)} / ${formatBytes(selectedProgress.bytesTotal)}`
                                  : selectedProgress.filesTotal > 0
                                    ? `${selectedProgress.filesDone} / ${selectedProgress.filesTotal} файлов`
                                    : ''}
                              </span>
                              {selectedProgress.cancellable && (
                                <button
                                  type="button"
                                  onClick={() => void window.abi.cancelOperation(selected.key)}
                                  className="px-3 py-1 text-xs font-medium rounded-lg border border-rose-500/40 text-rose-700 dark:text-rose-400 hover:bg-rose-500/10 transition-colors"
                                >
                                  Отмена
                                </button>
                              )}
                            </div>
                          </>
                        )
                      })()}
                    </div>
                  )}

                  {/* Contextual Pack Sub-Tabs */}
                  <div className="plus-tabs px-6 border-b border-slate-200 dark:border-slate-800 bg-white/80 dark:bg-[#0b111c]/80 flex items-center justify-between gap-4">
                    <nav className="flex items-center gap-6" aria-label="Разделы сборки">
                      {(
                        [
                          ['overview', 'Обзор', Package],
                          ['news', `Новости (${packNews.length})`, Newspaper],
                          [
                            'settings',
                            hasAnyOverride ? 'Параметры · изм.' : 'Параметры',
                            SlidersHorizontal
                          ],
                          [
                            'files',
                            selected.conflicts.length > 0
                              ? `Файлы и моды · конфликт (${selected.conflicts.length})`
                              : 'Файлы и моды',
                            HardDrive
                          ]
                        ] as Array<[PackSubTab, string, typeof Package]>
                      ).map(([tabId, label, Icon]) => {
                        const active = packTab === tabId
                        return (
                          <button
                            key={tabId}
                            type="button"
                            onClick={() => {setArticle(undefined);setPackTab(tabId)}}
                            className={`relative py-3 text-xs font-semibold inline-flex items-center gap-1.5 transition-colors whitespace-nowrap shrink-0 ${
                              active
                                ? 'text-emerald-700 dark:text-emerald-400'
                                : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
                            }`}
                          >
                            <Icon className="w-3.5 h-3.5" />
                            <span>{label}</span>
                            {active && (
                              <motion.span
                                layoutId="pack-subtab-indicator"
                                transition={{ type: 'spring', stiffness: 520, damping: 38 }}
                                className="absolute inset-x-0 bottom-0 h-0.5 bg-emerald-600 dark:bg-emerald-400 rounded-full"
                              />
                            )}
                          </button>
                        )
                      })}
                    </nav>

                    <div className="hidden xl:flex items-center gap-2 text-xs text-slate-500 dark:text-slate-400 font-mono-tabular whitespace-nowrap shrink-0">
                      <span>ОЗУ: {formatMemoryGb(effectiveMemoryMb)}</span>
                      <span aria-hidden="true">·</span>
                      <span>
                        {selected.installedVersion
                          ? `Установлена ${selected.installedVersion}`
                          : 'Не установлена'}
                      </span>
                      {(selected.playtimeSeconds ?? 0) > 0 && (
                        <>
                          <span aria-hidden="true">·</span>
                          <span>Наиграно: {formatPlaytimeRu(selected.playtimeSeconds!)}</span>
                        </>
                      )}
                      {(smartCrashByPack[selected.key] || lastCrashByPack[selected.key]) && (
                        <>
                          <span aria-hidden="true">·</span>
                          <button
                            type="button"
                            onClick={() => void openCrashModalForPack(selected.key)}
                            className="inline-flex items-center gap-1 font-sans font-semibold text-rose-600 dark:text-rose-400 hover:underline"
                            title="Открыть разбор последнего краша"
                          >
                            <Bug className="w-3.5 h-3.5" />
                            <span>Краш-репорт</span>
                          </button>
                        </>
                      )}
                    </div>
                  </div>

                  {/* Contextual Tab Body */}
                  <div className="plus-content p-6 space-y-5">
                    {/* Offline / Cache Notice */}
                    {catalog?.fromCache && (
                      <div className="p-3.5 rounded-xl border border-amber-500/35 bg-amber-500/[0.08] flex flex-wrap items-center justify-between gap-3 text-xs">
                        <div className="flex items-center gap-2 text-amber-800 dark:text-amber-300 font-medium">
                          <WifiOff className="w-4 h-4 shrink-0" />
                          <span>
                            Показан сохранённый каталог. Для проверки обновлений перед запуском нужен доступ к GitHub.
                          </span>
                        </div>
                        <button
                          type="button"
                          onClick={() => void reloadCatalog()}
                          className="px-2.5 py-1 text-xs font-medium rounded-lg border border-amber-500/40 text-amber-800 dark:text-amber-300 hover:bg-amber-500/15"
                        >
                          Повторить
                        </button>
                      </div>
                    )}

                    {/* Error banners */}
                    {actionError && (
                      <ErrorBanner
                        error={actionError}
                        onRetry={() => retryJob(lastJobs.current.get(selected.key) ?? {kind: selected.installedVersion ? "play" : "install",packKey:selected.key})}
                      />
                    )}
                    {selected.lastError && !actionError && (
                      <ErrorBanner
                        error={selected.lastError}
                        onRetry={() => retryJob(lastJobs.current.get(selected.key) ?? {kind: selected.installedVersion ? "play" : "install",packKey:selected.key})}
                      />
                    )}

                    {/* Conflict Banner */}
                    {selected.conflicts.length > 0 && (
                      <div className="p-4 rounded-xl border border-amber-500/40 bg-amber-500/[0.08] flex flex-wrap items-center justify-between gap-4">
                        <div className="flex items-start gap-3 min-w-0 flex-1">
                          <AlertTriangle className="w-5 h-5 text-amber-600 dark:text-amber-400 shrink-0 mt-0.5" />
                          <div className="space-y-0.5">
                            <div className="text-xs font-bold text-slate-900 dark:text-slate-100">
                              Найдены локальные изменения в файлах сборки ({selected.conflicts.length})
                            </div>
                            <p className="text-xs text-slate-600 dark:text-slate-400">
                              Перед заменой лаунчер автоматически сохранит копию в{' '}
                              <span className="font-mono-tabular">.abilauncher/backups</span>.
                            </p>
                          </div>
                        </div>
                        <button
                          type="button"
                          onClick={() =>
                            setConflictModal({
                              packKey: selected.key,
                              mode: selected.installedVersion ? 'play' : 'install'
                            })
                          }
                          className="px-3.5 py-2 text-xs font-semibold rounded-lg bg-amber-500 hover:bg-amber-600 text-slate-950 transition-colors whitespace-nowrap shrink-0"
                        >
                          Разобрать конфликты
                        </button>
                      </div>
                    )}

                    {/* Crash Banner */}
                    {(smartCrashByPack[selected.key] || lastCrashByPack[selected.key]) && (
                      <div className="p-4 rounded-xl border border-rose-500/40 bg-rose-500/[0.08] flex flex-wrap items-center justify-between gap-4">
                        <div className="flex items-start gap-3 min-w-0 flex-1">
                          <Bug className="w-5 h-5 text-rose-600 dark:text-rose-400 shrink-0 mt-0.5" />
                          <div className="space-y-0.5 min-w-0">
                            <div className="text-xs font-bold text-rose-800 dark:text-rose-300">
                              {smartCrashByPack[selected.key]?.diagnosisTitle ||
                                `Последний запуск завершился с ошибкой (код ${
                                  lastCrashByPack[selected.key]?.exitCode ?? '?'
                                })`}
                            </div>
                            <p className="text-xs text-slate-600 dark:text-slate-300">
                              {smartCrashByPack[selected.key]?.diagnosisAdvice ||
                                'Откройте разбор краша или консоль, чтобы посмотреть краш-репорт и журнал Minecraft.'}
                            </p>
                          </div>
                        </div>
                        <div className="flex items-center gap-2 shrink-0">
                          <button
                            type="button"
                            onClick={() => void openCrashModalForPack(selected.key)}
                            className="px-3.5 py-2 text-xs font-semibold rounded-lg bg-rose-600 hover:bg-rose-700 text-white transition-colors whitespace-nowrap shrink-0"
                          >
                            Открыть краш-репорт
                          </button>
                          <button
                            type="button"
                            onClick={() => setConsoleOpen(true)}
                            className="px-3 py-2 text-xs font-medium rounded-lg border border-rose-500/40 text-rose-700 dark:text-rose-300 hover:bg-rose-500/15 transition-colors whitespace-nowrap shrink-0"
                          >
                            Консоль
                          </button>
                        </div>
                      </div>
                    )}

                    {/* Warnings */}
                    {selected.warnings.length > 0 && (
                      <div className="p-3.5 rounded-xl border border-amber-500/30 bg-amber-500/[0.06] space-y-1 text-xs">
                        {selected.warnings.map((w, i) => (
                          <div key={i} className="text-amber-800 dark:text-amber-300">
                            {w}
                          </div>
                        ))}
                      </div>
                    )}

                    {/* Animated Tab Body */}
                    <AnimatePresence mode="wait" initial={false}>
                      <motion.div
                        key={`${selected.key}:${packTab}`}
                        initial={{ opacity: 0, y: 6 }}
                        animate={{ opacity: 1, y: 0 }}
                        exit={{ opacity: 0, y: -4 }}
                        transition={{ duration: 0.15, ease: [0.16, 1, 0.3, 1] }}
                      >
                        {/* TAB: OVERVIEW */}
                        {packTab === 'overview' && (
                          <div className="space-y-6">
                            {selectedPreflight && !selectedPreflight.allReady && (
                              <PreflightCard
                                packName={selected.name}
                                minecraftVersion={selected.minecraft}
                                activeProfileName={activeProfile?.name ?? null}
                                preflight={selectedPreflight}
                                onFixJava={() => void applyPreflightFix(selected.key, 'java')}
                                onFixMemory={() => void applyPreflightFix(selected.key, 'memory')}
                                onFixAll={() => void applyPreflightFix(selected.key, 'all')}
                                onSelectProfile={() => openPromptForActiveAuth()}
                              />
                            )}

                            <Brief p={selected} news={packNews} canJoin={canJoin} server={serverStatuses[linkedKey]}
                              pinging={!!pingingServers[linkedKey]} refresh={()=>{if(selected.server)void pingOneServer(selected.server.host,selected.server.port)}}
                              copy={addr=>{handleCopyAddress(addr)}} folder={sub=>handleOpenFolder(selected.key,sub)}
                              goNews={id=>{setArticle(id);setPackTab('news')}} settings={()=>setPackTab('settings')}
                              ram={effectiveMemoryMb} java={selectedPreflight?.isAutoJava ? (selectedPreflight.requiredJavaMajor+' · авто') : String(selectedPreflight?.activeJavaMajor??'Вручную')}
                              ready={!!selectedPreflight?.allReady}/>
                          </div>
                        )}

                        {/* TAB: NEWS */}
                        {packTab === 'news' && (() => {
                          const unreadCount = packNews.filter((n) => !readNewsIds.includes(n.id)).length
                          const visibleNews = packNews
                            .filter((item) => !article || !packNews.some((n) => n.id === article) || item.id === article)
                            .filter((item) => !newsOnlyUnread || article || !readNewsIds.includes(item.id))
                          return (
                          <div className="space-y-4">
                            <div className="flex flex-wrap items-center justify-between gap-2">
                              <div className="flex flex-wrap items-center gap-2">
                                <h2 className="text-base font-bold text-slate-900 dark:text-slate-100">
                                  Журнал обновлений — {selected.name}
                                </h2>
                                {unreadCount > 0 && (
                                  <span className="px-2 py-0.5 rounded-full text-[11px] font-semibold bg-emerald-500/15 text-emerald-700 dark:text-emerald-300">
                                    {unreadCount} новых
                                  </span>
                                )}
                              </div>
                              <div className="flex flex-wrap items-center gap-2">
                                {packNews.length > 0 && !article && (
                                  <button
                                    type="button"
                                    onClick={() => setNewsOnlyUnread((v) => !v)}
                                    aria-pressed={newsOnlyUnread}
                                    className={`px-2.5 py-1.5 text-xs font-medium rounded-lg border transition-colors ${
                                      newsOnlyUnread
                                        ? 'border-emerald-500/50 bg-emerald-500/12 text-emerald-800 dark:text-emerald-300'
                                        : 'border-slate-300 dark:border-slate-700 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
                                    }`}
                                  >
                                    Только новые
                                  </button>
                                )}
                                {unreadCount > 0 && (
                                  <button
                                    type="button"
                                    onClick={() => markNewsRead(packNews.map((n) => n.id))}
                                    className="px-2.5 py-1.5 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
                                  >
                                    Прочитано всё
                                  </button>
                                )}
                                <button
                                  type="button"
                                  disabled={loadingNews}
                                  onClick={() => void reloadNews()}
                                  className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
                                >
                                  <RefreshCw
                                    className={`w-3.5 h-3.5 ${loadingNews ? 'animate-spin' : ''}`}
                                  />
                                  <span>Обновить</span>
                                </button>
                              </div>
                            </div>

                            {article && <button className="link" onClick={() => setArticle(undefined)}>← Все новости</button>}
                            {visibleNews.length === 0 ? (
                              <div className="py-10 text-center text-xs text-slate-500">
                                {newsOnlyUnread ? 'Все новости уже прочитаны.' : 'Новостей пока нет.'}
                              </div>
                            ) : (
                              <div className="divide-y divide-slate-200 dark:divide-slate-800 border border-slate-200 dark:border-slate-800 rounded-xl bg-white dark:bg-[#0e1521]">
                                {visibleNews.map((item) => {
                                  const isRead = readNewsIds.includes(item.id)
                                  return (
                                    <article
                                      key={item.id}
                                      onClick={() => {
                                        if (!isRead) markNewsRead([item.id])
                                      }}
                                      className="p-5 space-y-2"
                                    >
                                      <div className="flex flex-wrap items-baseline justify-between gap-2">
                                        <h3 className="text-sm font-bold text-slate-900 dark:text-slate-100 inline-flex items-center gap-2">
                                          {!isRead && (
                                            <span
                                              className="w-2 h-2 rounded-full bg-emerald-500 shrink-0"
                                              aria-label="Непрочитанная новость"
                                            />
                                          )}
                                          <span>{item.title}</span>
                                        </h3>
                                        <span className="text-xs font-mono-tabular text-slate-500 dark:text-slate-400">
                                          {formatDateRu(item.date)}
                                          {item.packVersion ? ` · ${item.packVersion}` : ''}
                                        </span>
                                      </div>
                                      <MarkdownContent content={item.body} />
                                    </article>
                                  )
                                })}
                              </div>
                            )}
                          </div>
                          )
                        })()}

                        {/* TAB: PACK SETTINGS */}
                        {packTab === 'settings' && settings && (
                          <div className="space-y-6">
                            <Performance key={selected.key} pack={selected} ram={systemMemMb} current={selectedOverride} save={patch=>updatePackOverride(selected.key,patch)}/>
                            <div className="flex flex-wrap items-center justify-between gap-3">
                              <div>
                                <h2 className="text-base font-bold text-slate-900 dark:text-slate-100">
                                  Индивидуальные параметры запуска
                                </h2>
                                <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
                                  Переопределяют глобальные настройки только для «{selected.name}».
                                </p>
                              </div>
                              {hasAnyOverride && (
                                <button
                                  type="button"
                                  onClick={() => void resetPackOverrides(selected.key)}
                                  className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
                                >
                                  <RotateCcw className="w-3.5 h-3.5" />
                                  <span>Сбросить к общим</span>
                                </button>
                              )}
                            </div>

                            <div className="p-5 rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-[#0e1521] space-y-6">
                              {/* RAM Override */}
                              <div className="space-y-2.5">
                                <div className="flex flex-wrap items-baseline justify-between gap-2">
                                  <label className="text-xs font-semibold text-slate-900 dark:text-slate-100">
                                    Оперативная память (ОЗУ)
                                  </label>
                                  <div className="flex items-center gap-2 text-xs font-mono-tabular">
                                    <span className="font-semibold text-emerald-700 dark:text-emerald-400">
                                      {effectiveMemoryMb} МБ ({formatMemoryGb(effectiveMemoryMb)})
                                    </span>
                                    <span className="text-slate-400">
                                      {selectedOverride?.memoryMb ? '· своё значение' : '· по умолчанию'}
                                    </span>
                                  </div>
                                </div>
                                <input
                                  type="range"
                                  min={2048}
                                  max={sliderMaxMb}
                                  step={512}
                                  value={Math.min(effectiveMemoryMb, sliderMaxMb)}
                                  onChange={(e) =>
                                    void updatePackOverride(selected.key, {
                                      memoryMb: Number(e.target.value)
                                    })
                                  }
                                  className="w-full accent-emerald-600 dark:accent-emerald-500"
                                />
                                <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                                  <span className="text-slate-500 dark:text-slate-400">
                                    Рекомендация сборки:{' '}
                                    <span className="font-mono-tabular font-medium text-slate-800 dark:text-slate-200">
                                      {selected.recommendedMemoryMb} МБ
                                    </span>
                                  </span>
                                  <Tooltip
                                    content={`Для стабильного FPS в «${selected.name}» оптимально ${formatMemoryGb(selectedPreflight?.recommendedMemoryMb ?? selected.recommendedMemoryMb)} из ${formatMemoryGb(systemMemMb)} ОЗУ вашего ПК — с запасом для операционной системы.`}
                                    placement="top"
                                    align="right"
                                  >
                                    <button
                                      type="button"
                                      onClick={() =>
                                        void updatePackOverride(selected.key, {
                                          memoryMb:
                                            selectedPreflight?.recommendedMemoryMb ??
                                            selected.recommendedMemoryMb
                                        })
                                      }
                                      className="text-emerald-700 dark:text-emerald-400 font-medium hover:underline"
                                    >
                                      Поставить рекомендуемые{' '}
                                      {formatMemoryGb(
                                        selectedPreflight?.recommendedMemoryMb ??
                                          selected.recommendedMemoryMb
                                      )}
                                    </button>
                                  </Tooltip>
                                </div>
                                <MemoryAllocationBar
                                  activeMemoryMb={effectiveMemoryMb}
                                  recommendedMemoryMb={
                                    selectedPreflight?.recommendedMemoryMb ??
                                    selected.recommendedMemoryMb
                                  }
                                  systemMemoryMb={systemMemMb}
                                />
                              </div>

                              <hr className="border-slate-200 dark:border-slate-800" />

                              {/* Java Override */}
                              <div className="space-y-2">
                                <label className="block text-xs font-semibold text-slate-900 dark:text-slate-100">
                                  Среда выполнения Java
                                </label>
                                <select
                                  value={selectedOverride?.javaPath ?? ''}
                                  onChange={(e) =>
                                    void updatePackOverride(selected.key, {
                                      javaPath: e.target.value || null
                                    })
                                  }
                                  className="w-full px-3 py-2 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-900 text-slate-900 dark:text-slate-100 focus:outline-none focus:ring-2 focus:ring-emerald-500/40"
                                >
                                  <option value="">
                                    Авто / из общих настроек (рекомендуемая Java{' '}
                                    {requiredJavaMajorForMinecraft(selected.minecraft)})
                                  </option>
                                  {javaList.map((j) => (
                                    <option key={j.path} value={j.path}>
                                      Java {j.majorVersion} ({j.version}) ·{' '}
                                      {j.managed ? 'AbiLauncher' : 'Системная'}
                                    </option>
                                  ))}
                                </select>
                              </div>

                              <hr className="border-slate-200 dark:border-slate-800" />

                              {/* JVM Preset Override */}
                              <div className="space-y-2">
                                <label
                                  htmlFor="pack-jvm-preset"
                                  className="block text-xs font-semibold text-slate-900 dark:text-slate-100"
                                >
                                  Пресет флагов JVM для этой сборки
                                </label>
                                <select
                                  id="pack-jvm-preset"
                                  value={selectedOverride?.jvmPreset ?? ''}
                                  onChange={(e) =>
                                    void updatePackOverride(selected.key, {
                                      jvmPreset: (e.target.value as JvmPreset) || null
                                    })
                                  }
                                  className="w-full px-3 py-2 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-900 text-slate-900 dark:text-slate-100 focus:outline-none focus:ring-2 focus:ring-emerald-500/40"
                                >
                                  <option value="">
                                    Как в общих настройках (
                                    {(settings.jvmPreset ?? 'standard') === 'aikar'
                                      ? 'Оптимизированный для модпаков (Aikar)'
                                      : (settings.jvmPreset ?? 'standard') === 'zgc'
                                        ? 'Минимум фризов (ZGC)'
                                        : 'Стандартный'}
                                    )
                                  </option>
                                  <option value="standard">Стандартный</option>
                                  <option value="aikar">Оптимизированный для модпаков (Aikar)</option>
                                  <option value="zgc">Минимум фризов (ZGC, от 8 ГБ ОЗУ)</option>
                                </select>
                              </div>

                              <hr className="border-slate-200 dark:border-slate-800" />

                              {/* JVM Args */}
                              <div className="space-y-2">
                                <label className="block text-xs font-semibold text-slate-900 dark:text-slate-100">
                                  Дополнительные JVM-аргументы для этой сборки
                                </label>
                                <div className="flex items-center gap-2">
                                  <input
                                    type="text"
                                    value={packJvmInput}
                                    onChange={(e) => setPackJvmInput(e.target.value)}
                                    placeholder={
                                      settings.extraJvmArgs
                                        ? `По умолчанию: ${settings.extraJvmArgs}`
                                        : 'Например: -Dfile.encoding=UTF-8 -Dfml.readTimeout=120'
                                    }
                                    className="flex-1 px-3 py-2 text-xs font-mono-tabular rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-900 text-slate-900 dark:text-slate-100 placeholder:text-slate-400 focus:outline-none focus:ring-2 focus:ring-emerald-500/40"
                                  />
                                  <button
                                    type="button"
                                    onClick={() => {
                                      void updatePackOverride(selected.key, {
                                        extraJvmArgs: packJvmInput.trim() || null
                                      })
                                      pushToast('JVM-аргументы сборки сохранены', 'ok')
                                    }}
                                    className="px-3.5 py-2 text-xs font-semibold rounded-lg bg-emerald-600 hover:bg-emerald-700 dark:bg-emerald-500 dark:hover:bg-emerald-400 text-white dark:text-[#042117] transition-colors whitespace-nowrap shrink-0"
                                  >
                                    Сохранить
                                  </button>
                                </div>
                              </div>
                            </div>
                          </div>
                        )}

                        {/* TAB: FILES, MODS, SHADERS & INTEGRITY */}
                        {packTab === 'files' && (
                          <Suspense fallback={<div role="status" className="p-6 text-sm text-slate-400">Открываем раздел…</div>}>
<PackContentManager
                            onSafePlay={() => void handlePrimaryAction(selected, { safeMode: true })}
                            pack={selected}
                            isBusy={selectedIsBusy}
                            isRepairing={repairingPackKey === selected.key}
                            lastRepairResult={lastRepairByPack[selected.key] ?? null}
                            onCheckPack={() => handleCheckPack(selected.key)}
                            onRepairPack={() => handleRepairPack(selected.key)}
                            onOpenFolder={(sub) => handleOpenFolder(selected.key, sub)}
                            onToast={pushToast}
                          />
</Suspense>
                        )}
                      </motion.div>
                    </AnimatePresence>
                  </div>
                </div>

                {/* Sticky Bottom Launch Bar */}
                <footer className="launch-bar px-6 py-3.5 border-t border-slate-200 dark:border-slate-800 bg-white/95 dark:bg-[#0b111c]/95 flex flex-wrap items-center justify-between gap-4 shrink-0">
                  <div className="min-w-0 flex items-center gap-2.5 text-xs">
                    <span className={`font-semibold ${statusToneClass(selected.status)}`}>
                      {STATUS_LABELS[selected.status].label}
                    </span>
                    <span className="text-slate-300 dark:text-slate-700" aria-hidden="true">
                      ·
                    </span>
                    <span className="font-mono-tabular text-slate-500 dark:text-slate-400 truncate">
                      {selected.installedVersion
                        ? selected.installedVersion === selected.version
                          ? `v${selected.installedVersion}`
                          : `v${selected.installedVersion} → v${selected.version}`
                        : `v${selected.version}`}
                    </span>
                  </div>

                  <div className="flex flex-wrap items-center gap-2.5">
                    {selectedPreflight &&
                      (!selectedPreflight.javaOk || !selectedPreflight.memoryOk) &&
                      !selectedIsBusy && (
                        <Tooltip
                          placement="top"
                          align="right"
                          content={
                            !selectedPreflight.javaOk && !selectedPreflight.memoryOk
                              ? `Для MC ${selected.minecraft} выберется ${selectedPreflight.recommendedJavaLabel ?? `Java ${selectedPreflight.requiredJavaMajor}`}, а память увеличится до ${formatMemoryGb(selectedPreflight.recommendedMemoryMb)} из ${formatMemoryGb(selectedPreflight.systemMemoryMb)} ОЗУ вашего ПК.`
                              : !selectedPreflight.javaOk
                                ? `Minecraft ${selected.minecraft} требует Java ${selectedPreflight.requiredJavaMajor}. Параметр применится только к «${selected.name}».`
                                : `Для «${selected.name}» оптимально ${formatMemoryGb(selectedPreflight.recommendedMemoryMb)} из ${formatMemoryGb(selectedPreflight.systemMemoryMb)} ОЗУ вашего ПК — с запасом для системы.`
                          }
                        >
                          <button
                            type="button"
                            onClick={() =>
                              void applyPreflightFix(
                                selected.key,
                                !selectedPreflight.javaOk && !selectedPreflight.memoryOk
                                  ? 'all'
                                  : !selectedPreflight.javaOk
                                    ? 'java'
                                    : 'memory'
                              )
                            }
                            className="inline-flex items-center gap-1.5 px-3 py-2.5 text-xs font-medium rounded-lg border border-amber-500/45 bg-amber-500/10 text-amber-800 dark:text-amber-300 hover:bg-amber-500/20 transition-colors whitespace-nowrap shrink-0"
                          >
                            <Wrench className="w-3.5 h-3.5" />
                            <span>
                              {!selectedPreflight.javaOk && !selectedPreflight.memoryOk
                                ? 'Поправить Java и ОЗУ'
                                : !selectedPreflight.javaOk
                                  ? `Нужна Java ${selectedPreflight.requiredJavaMajor} · Исправить`
                                  : `Мало ОЗУ · ${formatMemoryGb(selectedPreflight.recommendedMemoryMb)}`}
                            </span>
                          </button>
                        </Tooltip>
                      )}

                    <button
                      type="button"
                      disabled={selectedIsBusy || repairingPackKey === selected.key}
                      onClick={() => void handleCheckPack(selected.key)}
                      title="Проверить целостность файлов сборки"
                      className="inline-flex items-center gap-1.5 px-3 py-2.5 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors whitespace-nowrap shrink-0 disabled:opacity-50"
                    >
                      <ShieldCheck className="w-3.5 h-3.5" />
                      <span>Проверить</span>
                    </button>

                    {selected.installedVersion && (
                      <Tooltip
                        placement="top"
                        align="right"
                        content="Мягкий ремонт сборки: перепроверит и восстановит повреждённые файлы без потери настроек, карт и скриншотов."
                      >
                        <button
                          type="button"
                          disabled={selectedIsBusy || repairingPackKey === selected.key}
                          onClick={() => void handleRepairPack(selected.key)}
                          className="inline-flex items-center gap-1.5 px-3 py-2.5 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors whitespace-nowrap shrink-0 disabled:opacity-50"
                        >
                          {repairingPackKey === selected.key ? (
                            <Loader2 className="w-3.5 h-3.5 animate-spin text-emerald-500" />
                          ) : (
                            <Wrench className="w-3.5 h-3.5" />
                          )}
                          <span>
                            {repairingPackKey === selected.key ? 'Ремонт…' : 'Починить сборку'}
                          </span>
                        </button>
                      </Tooltip>
                    )}

                    {packTab!=='overview'&&<button
                      type="button"
                      disabled={
                        checkingAccount || starting!==null || repairingPackKey===selected.key ||
                        selected.status === 'checking' ||
                        selected.status === 'downloading' ||
                        selected.status === 'launching'
                      }
                      onClick={() => void handlePrimaryAction(selected)}
                      className={`inline-flex items-center gap-2 px-5 py-2.5 text-xs font-bold rounded-lg transition-colors whitespace-nowrap shrink-0 ${
                        selected.status === 'conflict'
                          ? 'bg-amber-500 hover:bg-amber-600 text-slate-950'
                          : selected.status === 'running'
                            ? 'bg-emerald-600/15 dark:bg-emerald-500/20 text-emerald-700 dark:text-emerald-300 border border-emerald-500/40'
                            : 'bg-emerald-600 hover:bg-emerald-700 dark:bg-emerald-500 dark:hover:bg-emerald-400 text-white dark:text-[#042117] shadow-sm'
                      } disabled:opacity-60`}
                    >
                      {selected.status === 'checking' ||
                      selected.status === 'downloading' ||
                      selected.status === 'launching' ? (
                        <Loader2 className="w-4 h-4 animate-spin" />
                      ) : selected.status === 'not-installed' ||
                        selected.status === 'update-available' ? (
                        <Download className="w-4 h-4" />
                      ) : selected.status === 'conflict' ? (
                        <AlertTriangle className="w-4 h-4" />
                      ) : (
                        <Play className="w-4 h-4 fill-current" />
                      )}
                      <span>{launchLabel(selected)}</span>
                    </button>}
                  </div>
                </footer>
              </>
            )}
          </main>

          {/* Slide-out Drawers */}
          <DownloadsDrawer
            open={downloadsOpen}
            onClose={() => setDownloadsOpen(false)}
            packs={packs}
            progressByPack={progressByPack}
            completedTasks={completedTasks}
            queued={queued}
                    schedule={schedule} promote={id=>queue.promote(id)}
                    setTime={(key,time)=>{const copy={...schedule};if(time)copy[key]=time;else delete copy[key];setSchedule(copy)}}
            removeQueued={id => queue.cancel(id)}
            paused={paused}
            limitKib={limitKib}
            changeLimit={setLimitKib}
            onPause={async (packKey, value) => {
              const res = await window.abi.transfer?.({packKey, paused:value})
              if (res?.ok && res.value) setPaused(prev => ({...prev,[packKey]:value}))
              else pushToast('Загрузка уже завершена или приостановка недоступна', 'info')
            }}
            onRetry={retryJob}
            onCancelOp={(packKey) => void window.abi.cancelOperation(packKey)}
            onTriggerUpdate={(packKey) => {
              const target = packs.find((p) => p.key === packKey)
              if (!target) return
              if (target.conflicts.length > 0) {
                setDownloadsOpen(false)
                setConflictModal({ packKey, mode: 'install' })
              } else {
                void handleInstallPack(packKey)
              }
            }}
            onSelectPack={(packKey) => {
              showPack(packKey)
            }}
            onClearHistory={() => setCompletedTasks([])}
          />

          <ConsoleDrawer
            open={consoleOpen}
            onClose={() => setConsoleOpen(false)}
            packs={packs}
            logs={logs}
            crashes={crashes}
            onClearLogs={() => setLogs([])}
            onClearCrash={(packKey) =>
              setLastCrashByPack((prev) => {
                const next = { ...prev }
                delete next[packKey]
                return next
              })
            }
            onOpenFolder={(packKey, sub) => handleOpenFolder(packKey, sub)}
            onCopyNotice={() => pushToast('Логи скопированы в буфер обмена', 'info')}
            onExportDiagnostics={() => {
              void window.abi.exportDiagnostics().then((res) => {
                if (res.ok && res.value) {
                  pushToast('Диагностический отчёт сохранён', 'ok')
                } else if (!res.ok && res.error.code !== 'cancelled') {
                  pushToast(res.error.message, 'warn')
                }
              })
            }}
            onOpenHangs={appInfo?.platform === 'win32' ? async () => {
              const res = await window.abi.openHangArchives?.()
              if (res && !res.ok) pushToast(res.error.message, 'warn')
            } : undefined}
            onExportHang={async (packKey) => {
              const res = await window.abi.exportCrashBundle?.(packKey, true)
              if (res?.ok && res.value) {
                pushToast('Дамп потоков и журналы сохранены. Перед передачей проверьте архив на личные данные.', 'ok')
              } else if (res && !res.ok && res.error.code !== 'cancelled') {
                pushToast(res.error.message, 'warn')
              }
            }}
            onExportCrashBundle={(packKey) => {
              void window.abi.exportCrashBundle?.(packKey).then((res) => {
                if (res?.ok && res.value) {
                  pushToast('Архив сохранён. Перед отправкой проверьте логи на личные данные.', 'ok')
                } else if (res && !res.ok && res.error.code !== 'cancelled') {
                  pushToast(res.error.message, 'warn')
                }
              })
            }}
          />
        </div>

        {/* Shared Modals */}
        {preview && <UpdatePreviewDialog key={preview.id} plan={preview} />}
        {addRepoOpen && (
          <AddRepoModal onClose={() => setAddRepoOpen(false)} onAdd={handleAddRepo} />
        )}

        {conflictModal && conflictPack && (
          <ConflictModal
            packName={conflictPack.name}
            conflicts={conflictPack.conflicts}
            actionLabel={
              conflictModal.mode === 'play' ? 'Применить и запустить' : 'Применить и установить'
            }
            onCancel={() => setConflictModal(null)}
            onApply={(resolutions) => {
              const { packKey, mode } = conflictModal
              setConflictModal(null)
              if (mode === 'play') {
                void handlePrimaryAction(conflictPack, { resolutions, joinServer: conflictModal.joinServer })
              } else {
                void handleInstallPack(packKey, resolutions)
              }
            }}
          />
        )}

        <CrashReportModal
          report={activeCrashModal}
          onResolve={(key,target)=>{
            setActiveCrashModal(null)
            showPack(key)
            if(target==='console')setConsoleOpen(true)
            else setPackTab(target)
          }}
          onClose={() => setActiveCrashModal(null)}
          onOpenFolder={(packKey, sub) => handleOpenFolder(packKey, sub)}
          onExportBundle={async (packKey) => {
            const res = await window.abi.exportCrashBundle?.(packKey)
            if (res?.ok && res.value) {
              pushToast('Архив сохранён. Перед отправкой проверьте логи на личные данные.', 'ok')
            } else if (res && !res.ok && res.error.code !== 'cancelled') {
              pushToast(res.error.message, 'warn')
            }
          }}
          onCopyNotice={() => pushToast('Краш-репорт скопирован в буфер обмена', 'ok')}
        />

        <AuthLoginModal
          open={authModalState.open}
          mode={authModalState.mode}
          initialLogin={authModalState.initialLogin}
          accountsCount={authState.accounts.length}
          maxAccounts={authState.maxAccounts}
          endpointStatus={authEndpoint}
          siteUrl={authConfig.siteUrl}
          launchPackName={authModalState.play && packs.find(p => p.key === authModalState.play?.packKey)?.name}
          joinServer={authModalState.play?.options.joinServer}
          onClose={closeAuthPrompt}
          onSuccess={handleLoginSuccess}
          onOpenSitePage={(pagePath) => {
            void window.abi.authOpenSitePage(pagePath)
          }}
        />

        {/* Toast Stack */}
        <div
          aria-live="polite"
          className="fixed bottom-16 right-5 z-50 flex flex-col gap-2 pointer-events-none"
        >
          <AnimatePresence>
            {toasts.map((toast) => (
              <motion.div
                key={toast.id}
                initial={{ opacity: 0, y: 10, scale: 0.96 }}
                animate={{ opacity: 1, y: 0, scale: 1 }}
                exit={{ opacity: 0, y: 6, scale: 0.96 }}
                transition={{ duration: 0.16, ease: [0.16, 1, 0.3, 1] }}
                className={`pointer-events-auto px-3.5 py-2.5 rounded-lg border shadow-xl text-xs font-medium max-w-xs ${
                  toast.tone === 'ok'
                    ? 'bg-emerald-950/95 border-emerald-500/40 text-emerald-100'
                    : toast.tone === 'warn'
                      ? 'bg-amber-950/95 border-amber-500/40 text-amber-100'
                      : 'bg-slate-900/95 border-slate-700 text-slate-100'
                }`}
              >
                {toast.message}
              </motion.div>
            ))}
          </AnimatePresence>
        </div>
      </div>
    </MotionConfig>
  )
}
