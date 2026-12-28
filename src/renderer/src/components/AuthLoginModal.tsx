import { useEffect, useState, type FormEvent } from 'react'
import { Eye, EyeOff, ExternalLink, Info, Loader2, LogIn, ShieldAlert, UserPlus, X } from 'lucide-react'
import { AnimatePresence, motion } from 'motion/react'
import type { AuthEndpointStatus, AuthState } from '@shared/types'

interface AuthLoginModalProps {
  open: boolean
  mode: 'login' | 'add' | 'relogin'
  initialLogin?: string
  launchPackName?: string
  joinServer?: boolean
  accountsCount: number
  maxAccounts: number
  endpointStatus: AuthEndpointStatus | null
  siteUrl: string
  onClose: () => void
  onSuccess: (state: AuthState) => void
  onOpenSitePage: (pagePath: string) => void
}

export function AuthLoginModal({
  open,
  mode,
  initialLogin,
  launchPackName,
  joinServer,
  accountsCount,
  maxAccounts,
  endpointStatus,
  siteUrl,
  onClose,
  onSuccess,
  onOpenSitePage
}: AuthLoginModalProps) {
  const [route,setRoute]=useState('')
  const [probing,setProbing]=useState(false)
  const [login, setLogin] = useState('')
  const [password, setPassword] = useState('')
  const [shown,setShown]=useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    setShown(false)
    if (!open) { setPassword(''); return }
    setLogin(initialLogin?.trim() || '')
    setRoute('')
    setPassword('')
    setError(null)
  }, [open, initialLogin, mode])

  const handleSubmit = async (e: FormEvent) => {
    e.preventDefault()
    if (!login.trim() || !password || busy) return
    setBusy(true)
    setError(null)
    try {
      const res = await window.abi.authLogin(login.trim(), password)
      if (!res.ok) {
        setError(res.error.message || res.error.title)
        return
      }
      setPassword('')
      onSuccess(res.value)
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err))
    } finally {
      setBusy(false)
    }
  }

  const title =
    mode === 'add'
      ? `Добавить аккаунт (${accountsCount}/${maxAccounts})`
      : mode === 'relogin'
        ? 'Повторный вход в аккаунт'
        : 'Вход в AbiLauncher'

  const isCloudflareProxy = endpointStatus?.mode === 'cloudflare-proxy'
  const isIpFallback = Boolean(
    endpointStatus &&
      (endpointStatus.mode === 'direct-ip-tls' || endpointStatus.mode === 'direct-ip-http')
  )
  const isFallback = isCloudflareProxy || isIpFallback
  const endpointSubtitle = isCloudflareProxy
    ? `Cloudflare-зеркало: ${(endpointStatus?.proxySiteUrl || endpointStatus?.activeSiteUrl || 'eu.abiclub.of.by').replace(/^https?:\/\//, '')}`
    : isIpFallback
      ? `Резервный IP: ${endpointStatus?.fallbackIp || '202.49.176.97'}`
      : endpointStatus?.primarySiteUrl || siteUrl

  return (
    <AnimatePresence>
      {open && (
        <div className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/70 backdrop-blur-xs">
          <motion.div
            initial={{ opacity: 0, scale: 0.96, y: 8 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.96, y: 8 }}
            transition={{ duration: 0.15 }}
            role="dialog" aria-modal="true"
            aria-label={title}
            className="w-full max-w-md rounded-2xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#0f1724] shadow-2xl overflow-hidden"
          >
            <div className="px-6 py-4 border-b border-slate-200 dark:border-slate-800 flex items-center justify-between">
              <div>
                <h2 className="text-base font-bold text-slate-900 dark:text-slate-100">{title}</h2>
                <p
                  className={`text-[11px] font-mono truncate max-w-[320px] ${
                    isCloudflareProxy
                      ? 'text-sky-600 dark:text-sky-400'
                      : isIpFallback
                        ? 'text-amber-600 dark:text-amber-400'
                        : 'text-slate-500 dark:text-slate-400'
                  }`}
                >
                  {endpointSubtitle}
                </p>
              </div>
              <button
                type="button"
                onClick={onClose}
                className="p-1.5 rounded-lg text-slate-400 hover:text-slate-700 dark:hover:text-white hover:bg-slate-100 dark:hover:bg-slate-800"
                aria-label="Закрыть"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <form onSubmit={(e) => void handleSubmit(e)} className="p-6 space-y-4">
              {launchPackName && (
                <p className="text-sm break-words">
                  {joinServer === true
                    ? `После входа вы подключитесь к серверу сборки «${launchPackName}».`
                    : joinServer === false
                      ? `После входа откроется главное меню сборки «${launchPackName}».`
                      : `После входа запустится сборка «${launchPackName}».`}
                </p>
              )}
              {mode === 'relogin' && !error && (
                <div className="p-3 rounded-xl border border-amber-500/40 bg-amber-500/10 text-xs text-amber-800 dark:text-amber-200 flex items-start gap-2">
                  <Info className="w-4 h-4 shrink-0 mt-0.5 text-amber-500" />
                  <span>Срок действия сессии истёк — введите пароль заново.</span>
                </div>
              )}

              {error && (
                <div className="p-3 rounded-xl border border-rose-500/40 bg-rose-500/10 text-xs text-rose-700 dark:text-rose-200 flex items-start gap-2">
                  <ShieldAlert className="w-4 h-4 shrink-0 mt-0.5 text-rose-500" />
                  <div>{error}
                    <button type="button" className="block mt-2 underline" disabled={probing || busy} onClick={async()=>{
                      setProbing(true)
                      try {
                        const r=await window.abi.probeAuthEndpoint()
                        setRoute(r.ok && !r.value.lastError ? 'Сервер доступен · '+r.value.activeSiteUrl : 'Проверьте подключение и доступность сайта. Пароль повторно не отправлялся.')
                      } catch {setRoute('Не удалось проверить маршрут')} finally {setProbing(false)}
                    }}>{probing?'Проверка…':'Проверить сервер входа'}</button>
                    <p role="status">{route}</p>
                  </div>
                </div>
              )}

              <div className="space-y-1.5">
                <label className="text-xs font-medium text-slate-700 dark:text-slate-300">
                  Никнейм или Email
                </label>
                <input
                  autoFocus={!initialLogin} autoComplete="username" aria-label="Ник или email"
                  required
                  value={login}
                  onChange={(e) => setLogin(e.target.value)}
                  placeholder="Ваш ник или email"
                  className="w-full px-3.5 py-2.5 text-sm rounded-xl border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-900 text-slate-900 dark:text-slate-100 focus:outline-none focus:border-emerald-500"
                />
              </div>

              <div className="space-y-1.5">
                <label className="text-xs font-medium text-slate-700 dark:text-slate-300">
                  Пароль
                </label>
                <div className="pass-entry"><input
                  autoFocus={Boolean(initialLogin)}
                  required
                  type={shown?"text":"password"} autoComplete="current-password" aria-label="Пароль"
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  placeholder="••••••••"
                  className="w-full px-3.5 py-2.5 text-sm rounded-xl border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-900 text-slate-900 dark:text-slate-100 focus:outline-none focus:border-emerald-500"
                />
                  <button type="button" onClick={()=>setShown(v=>!v)} aria-label={shown?'Скрыть пароль':'Показать пароль'}>{shown?<EyeOff size={17}/>:<Eye size={17}/>}</button>
                </div>
              </div>

              <button
                type="submit"
                disabled={busy}
                className="w-full inline-flex items-center justify-center gap-2 py-2.5 rounded-xl bg-emerald-600 hover:bg-emerald-500 text-white text-sm font-bold disabled:opacity-50 transition-colors"
              >
                {busy ? <Loader2 className="w-4 h-4 animate-spin" /> : <LogIn className="w-4 h-4" />}
                <span>{launchPackName ? 'Войти и играть' : mode === 'add' ? 'Добавить и войти' : 'Войти'}</span>
              </button>

              <div className="pt-3 border-t border-slate-200 dark:border-slate-800 flex items-center justify-between text-xs">
                <button
                  type="button"
                  onClick={() => onOpenSitePage('/register')}
                  className="inline-flex items-center gap-1.5 text-emerald-700 dark:text-emerald-400 font-semibold hover:underline"
                >
                  <UserPlus className="w-3.5 h-3.5" />
                  <span>Регистрация</span>
                </button>
                <button
                  type="button"
                  onClick={() => onOpenSitePage('/news')}
                  className="inline-flex items-center gap-1 text-slate-500 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200"
                >
                  <span>Новости на сайте</span>
                  <ExternalLink className="w-3 h-3" />
                </button>
              </div>
            </form>
          </motion.div>
        </div>
      )}
    </AnimatePresence>
  )
}
