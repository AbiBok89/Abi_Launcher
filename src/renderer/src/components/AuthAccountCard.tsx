import { SkinPreview } from "./SkinPreview"
import { useEffect, useRef, useState } from 'react'
import {
  Check,
  ChevronUp,
  Loader2,
  LogIn,
  Newspaper,
  Palette,
  Plus,
  RefreshCw,
  Trash2
} from 'lucide-react'
import { AnimatePresence, motion } from 'motion/react'
import type { AuthEndpointStatus, AuthSession, AuthState } from '@shared/types'

interface AuthAccountCardProps {
  authState: AuthState
  endpointStatus: AuthEndpointStatus | null
  siteUrl: string
  switchingUuid: string | null
  probingEndpoint: boolean
  onOpenLogin: (mode: 'login' | 'add' | 'relogin', initialLogin?: string) => void
  onSwitchAccount: (uuid: string) => Promise<void>
  onLogout: (uuid?: string) => Promise<void>
  onProbeEndpoint: () => Promise<void>
  onOpenSitePage: (pagePath: string) => void
}

function AccountAvatar({
  username,
  siteBase,
  sizeClass = 'w-7 h-7'
}: {
  username: string
  siteBase: string
  sizeClass?: string
}) {
  const [imgFailed, setImgFailed] = useState(false)

  useEffect(() => {
    setImgFailed(false)
  }, [username, siteBase])

  const avatarUrl = `${siteBase}/api/avatar/${encodeURIComponent(username)}?size=64`

  return (
    <div
      className={`${sizeClass} rounded-md overflow-hidden border border-slate-300 dark:border-slate-700 bg-emerald-600/15 flex items-center justify-center shrink-0 text-xs font-bold text-emerald-700 dark:text-emerald-400`}
    >
      {!imgFailed ? (
        <img
          src={avatarUrl}
          alt={username}
          onError={() => setImgFailed(true)}
          className="w-full h-full object-cover"
        />
      ) : (
        username[0]?.toUpperCase() || '?'
      )}
    </div>
  )
}

function getEndpointSummary(endpointStatus: AuthEndpointStatus | null, fallbackSiteUrl: string) {
  if (!endpointStatus) {
    return {
      dotClass: 'bg-emerald-500',
      label: fallbackSiteUrl.replace(/^https?:\/\//, '')
    }
  }
  if (endpointStatus.mode === 'direct-ip-tls') {
    return {
      dotClass: 'bg-amber-500',
      label: `Резервный IP · ${endpointStatus.fallbackIp || '202.49.176.97'} (TLS)`
    }
  }
  if (endpointStatus.mode === 'cloudflare-proxy') {
    const proxyHost = (endpointStatus.proxySiteUrl || endpointStatus.activeSiteUrl).replace(
      /^https?:\/\//,
      ''
    )
    return {
      dotClass: 'bg-sky-500',
      label: `${proxyHost} (Cloudflare)`
    }
  }
  if (endpointStatus.mode === 'direct-ip-http') {
    return {
      dotClass: 'bg-amber-500',
      label: `Резервный IP · ${endpointStatus.fallbackIp || '202.49.176.97'} (HTTP)`
    }
  }
  if (endpointStatus.lastError) {
    return {
      dotClass: 'bg-rose-500',
      label: 'Сервер авторизации недоступен'
    }
  }
  return {
    dotClass: 'bg-emerald-500',
    label: `${endpointStatus.primarySiteUrl.replace(/^https?:\/\//, '')} (HTTPS)`
  }
}

export function AuthAccountCard({
  authState,
  endpointStatus,
  siteUrl,
  switchingUuid,
  probingEndpoint,
  onOpenLogin,
  onSwitchAccount,
  onLogout,
  onProbeEndpoint,
  onOpenSitePage
}: AuthAccountCardProps) {
  const [preview,setPreview] = useState(false)
  const [menuOpen, setMenuOpen] = useState(false)
  const ref = useRef<HTMLDivElement>(null)

  const activeSession: AuthSession | null =
    authState.accounts.find((a) => a.uuid === authState.activeUuid) ??
    authState.accounts[0] ??
    null
  const activeSiteBase = (endpointStatus?.activeSiteUrl || siteUrl).replace(/\/+$/, '')
  const epSummary = getEndpointSummary(endpointStatus, siteUrl)
  const canAddMore = authState.accounts.length < authState.maxAccounts

  useEffect(() => {
    if (!menuOpen) return
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) {
        setMenuOpen(false)
      }
    }
    document.addEventListener('mousedown', onDown)
    return () => document.removeEventListener('mousedown', onDown)
  }, [menuOpen])

  if (!activeSession) {
    return (
      <div className="space-y-1.5 w-full">
        <button
          type="button"
          onClick={() => onOpenLogin('login')}
          className="w-full flex items-center gap-2.5 px-2.5 py-2 rounded-lg border border-amber-500/60 bg-amber-500/10 hover:bg-amber-500/15 text-amber-800 dark:text-amber-300 text-left transition-colors"
        >
          <div className="w-7 h-7 rounded-md bg-amber-500/20 flex items-center justify-center shrink-0">
            <LogIn className="w-3.5 h-3.5" />
          </div>
          <div className="min-w-0 flex-1">
            <div className="text-xs font-semibold truncate leading-tight">Войти в аккаунт</div>
            <div className="text-[11px] opacity-80 truncate leading-tight mt-0.5">
              Требуется авторизация
            </div>
          </div>
        </button>

        {endpointStatus && (endpointStatus.mode !== 'domain' || endpointStatus.lastError) && (
          <div className="flex items-center justify-between gap-1.5 px-2 py-1 rounded-md bg-slate-100/80 dark:bg-slate-900/60 text-[10px] text-slate-600 dark:text-slate-400">
            <span className="inline-flex items-center gap-1.5 min-w-0 truncate">
              <span className={`w-1.5 h-1.5 rounded-full shrink-0 ${epSummary.dotClass}`} />
              <span className="truncate">{epSummary.label}</span>
            </span>
            <button
              type="button"
              onClick={() => void onProbeEndpoint()}
              disabled={probingEndpoint}
              title="Перепроверить домен"
              className="p-0.5 rounded hover:bg-slate-200 dark:hover:bg-slate-800 shrink-0 disabled:opacity-50"
            >
              <RefreshCw className={`w-3 h-3 ${probingEndpoint ? 'animate-spin' : ''}`} />
            </button>
          </div>
        )}
      </div>
    )
  }

  return (
    <div ref={ref} className="relative w-full">
      <button
        type="button"
        onClick={() => setMenuOpen((v) => !v)}
        className={`w-full flex items-center gap-2.5 px-2.5 py-2 rounded-lg border text-left transition-colors ${
          activeSession.expired
            ? 'border-amber-500/60 bg-amber-500/10 hover:bg-amber-500/15 text-slate-900 dark:text-slate-100'
            : 'border-slate-200 dark:border-slate-700/80 bg-slate-50 dark:bg-[#121b2a] hover:bg-slate-100 dark:hover:bg-[#182336] text-slate-900 dark:text-slate-100'
        }`}
        aria-expanded={menuOpen}
      >
        <div className="relative shrink-0">
          <AccountAvatar username={activeSession.username} siteBase={activeSiteBase} />
          <span
            className={`absolute -bottom-0.5 -right-0.5 w-2 h-2 rounded-full ring-2 ring-white dark:ring-[#121b2a] ${epSummary.dotClass}`}
            title={epSummary.label}
          />
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5 min-w-0">
            <span className="text-xs font-semibold truncate leading-tight">
              {activeSession.username}
            </span>
            {authState.accounts.length > 1 && (
              <span className="px-1 py-0.2 rounded bg-slate-200/80 dark:bg-slate-800 text-[10px] font-mono-tabular text-slate-600 dark:text-slate-300 shrink-0">
                {authState.accounts.length}/{authState.maxAccounts}
              </span>
            )}
          </div>
          {activeSession.expired ? (
            <div className="text-[11px] text-amber-700 dark:text-amber-400 truncate leading-tight mt-0.5">
              Сессия истекла · Войти
            </div>
          ) : (
            <div className="text-[11px] text-emerald-700 dark:text-emerald-400 truncate font-mono-tabular leading-tight mt-0.5">
              Yggdrasil · {activeSession.uuid.slice(0, 8)}
            </div>
          )}
        </div>
        <ChevronUp
          className={`w-4 h-4 text-slate-400 shrink-0 transition-transform duration-150 ${
            menuOpen ? 'rotate-180' : ''
          }`}
        />
      </button>

      <AnimatePresence>
        {menuOpen && (
          <motion.div
            initial={{ opacity: 0, y: 8, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 6, scale: 0.98 }}
            transition={{ duration: 0.14 }}
            className="absolute bottom-full left-0 mb-2 w-72 rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#0f1724] shadow-2xl max-h-[72vh] overflow-y-auto z-50 p-1.5 space-y-1 text-xs"
          >
            <div className="px-2.5 pt-1 pb-0.5 flex items-center justify-between text-[11px] font-semibold text-slate-500 dark:text-slate-400">
              <span>
                Аккаунты ({authState.accounts.length}/{authState.maxAccounts})
              </span>
            </div>

            <button type="button" aria-expanded={preview} className="text-emerald-600 dark:text-emerald-300 px-2.5 py-1.5" onClick={()=>setPreview(!preview)}>{preview?'Скрыть модель':'Скин и плащ · 3D'}</button>
            {preview && <SkinPreview key={activeSession.uuid}/>}
            <div className="space-y-1">
              {authState.accounts.map((acc) => {
                const isActive = acc.uuid === activeSession.uuid
                const isSwitching = switchingUuid === acc.uuid
                return (
                  <div
                    key={acc.uuid}
                    className={`flex items-center gap-1.5 rounded-lg p-1 transition-colors ${
                      isActive
                        ? 'bg-emerald-500/10 border border-emerald-500/30'
                        : 'hover:bg-slate-100 dark:hover:bg-slate-800/80 border border-transparent'
                    }`}
                  >
                    <button
                      type="button"
                      disabled={Boolean(switchingUuid)}
                      onClick={async () => {
                        if (isActive && acc.expired) {
                          setMenuOpen(false)
                          onOpenLogin('relogin', acc.username)
                          return
                        }
                        if (isActive) {
                          setMenuOpen(false)
                          return
                        }
                        setMenuOpen(false)
                        await onSwitchAccount(acc.uuid)
                      }}
                      className="flex-1 min-w-0 flex items-center gap-2 px-1.5 py-1 text-left"
                    >
                      <AccountAvatar
                        username={acc.username}
                        siteBase={activeSiteBase}
                        sizeClass="w-6 h-6"
                      />
                      <div className="min-w-0 flex-1">
                        <div className="font-semibold text-slate-900 dark:text-slate-100 truncate leading-tight">
                          {acc.username}
                        </div>
                        <div
                          className={`text-[10px] truncate leading-tight mt-0.5 ${
                            acc.expired
                              ? 'text-amber-600 dark:text-amber-400'
                              : isActive
                                ? 'text-emerald-700 dark:text-emerald-400'
                                : 'text-slate-500 dark:text-slate-400'
                          }`}
                        >
                          {acc.expired ? 'Нужен вход' : isActive ? 'Активен' : 'Переключить'}
                        </div>
                      </div>
                      {isSwitching ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin text-emerald-500 shrink-0" />
                      ) : isActive ? (
                        <Check className="w-3.5 h-3.5 text-emerald-500 shrink-0" />
                      ) : null}
                    </button>

                    <button
                      type="button"
                      disabled={Boolean(switchingUuid)}
                      onClick={async () => {
                        setMenuOpen(false)
                        await onLogout(acc.uuid)
                      }}
                      title="Выйти и удалить аккаунт"
                      aria-label={`Удалить аккаунт ${acc.username}`}
                      className="p-1.5 rounded-md text-slate-400 hover:text-rose-600 dark:hover:text-rose-400 hover:bg-rose-500/10 transition-colors shrink-0"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  </div>
                )
              })}
            </div>

            {canAddMore && (
              <button
                type="button"
                onClick={() => {
                  setMenuOpen(false)
                  onOpenLogin('add')
                }}
                className="w-full flex items-center gap-2 px-3 py-1.5 rounded-lg text-emerald-700 dark:text-emerald-400 hover:bg-emerald-500/10 font-semibold transition-colors"
              >
                <Plus className="w-3.5 h-3.5" />
                <span>Добавить аккаунт</span>
              </button>
            )}

            <div className="border-t border-slate-200 dark:border-slate-800 my-1" />

            <div className="flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg bg-slate-50 dark:bg-slate-900/70">
              <div className="flex items-center gap-2 min-w-0">
                <span className={`w-2 h-2 rounded-full shrink-0 ${epSummary.dotClass}`} />
                <span className="text-[11px] text-slate-600 dark:text-slate-300 truncate">
                  {epSummary.label}
                </span>
              </div>
              <button
                type="button"
                onClick={() => void onProbeEndpoint()}
                disabled={probingEndpoint}
                title="Перепроверить домен"
                className="p-1 rounded text-slate-500 hover:text-slate-800 dark:hover:text-white hover:bg-slate-200 dark:hover:bg-slate-800 shrink-0 disabled:opacity-50"
              >
                <RefreshCw className={`w-3.5 h-3.5 ${probingEndpoint ? 'animate-spin' : ''}`} />
              </button>
            </div>

            <div className="border-t border-slate-200 dark:border-slate-800 my-1" />

            <button
              type="button"
              onClick={() => {
                setMenuOpen(false)
                onOpenSitePage('/cabinet')
              }}
              className="w-full flex items-center gap-2 px-3 py-2 rounded-lg text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
            >
              <Palette className="w-4 h-4 text-emerald-500" />
              <span>Сменить скин / ЛК</span>
            </button>

            <button
              type="button"
              onClick={() => {
                setMenuOpen(false)
                onOpenSitePage('/news')
              }}
              className="w-full flex items-center gap-2 px-3 py-2 rounded-lg text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
            >
              <Newspaper className="w-4 h-4 text-emerald-500" />
              <span>Новости сборок</span>
            </button>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  )
}
