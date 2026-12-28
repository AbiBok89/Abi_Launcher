import { Workshop } from './Workshop'
import { addonWarnings, dependents } from '../utils/addons'
import { useCallback, useEffect, useMemo, useState } from 'react'
import {
  Archive,
  FolderOpen,
  Info,
  Loader2,
  Lock,
  Palette,
  Plus,
  Puzzle,
  RefreshCw,
  RotateCcw,
  Search,
  ShieldCheck,
  Sparkles,
  Trash2,
  Wrench
} from 'lucide-react'
import { AnimatePresence, motion } from 'motion/react'
import type {
  PackAddonCategory,
  PackContentView,
  PackSubfolder,
  PackView
} from '@shared/types'
import { formatBytes, formatDateTimeRu } from '../utils/format'

type ContentSection = PackAddonCategory | 'integrity'

export interface PackRepairSummary {
  repairedFiles: number
  totalChecked: number
  at: string
}

interface PackContentManagerProps {
  pack: PackView
  isBusy: boolean
  isRepairing: boolean
  lastRepairResult: PackRepairSummary | null
  onCheckPack: () => Promise<void>
  onRepairPack: () => Promise<void>
  onSafePlay: () => void
  onOpenFolder: (subfolder?: PackSubfolder) => void
  onToast: (message: string, tone?: 'info' | 'ok' | 'warn') => void
}

const CATEGORY_META: Record<
  PackAddonCategory,
  {
    label: string
    subfolder: PackSubfolder
    addLabel: string
    emptyHint: string
  }
> = {
  mod: {
    label: 'Моды',
    subfolder: 'mods',
    addLabel: 'Добавить мод (.jar)',
    emptyHint:
      'Пользовательских модов пока нет — можно добавить клиентский мод вроде мини-карты через кнопку выше.'
  },
  shader: {
    label: 'Шейдеры',
    subfolder: 'shaderpacks',
    addLabel: 'Добавить шейдер (.zip)',
    emptyHint: 'Шейдеры пока не добавлены. Добавьте архив шейдеров (.zip) с диска или откройте папку.'
  },
  resourcepack: {
    label: 'Ресурс-паки',
    subfolder: 'resourcepacks',
    addLabel: 'Добавить текстуры (.zip)',
    emptyHint: 'Дополнительных ресурс-паков пока нет.'
  }
}

export function PackContentManager({
  pack,
  isBusy,
  isRepairing,
  lastRepairResult,
  onCheckPack,
  onRepairPack,
  onSafePlay,
  onOpenFolder,
  onToast
}: PackContentManagerProps) {
  const [section, setSection] = useState<ContentSection>('mod')
  const [query, setQuery] = useState('')
  const [origin,setOrigin]=useState('any')
  const [enabled,setEnabled]=useState('any')
  const [sort,setSort]=useState('name')
  const onlyUser=origin==='user'
  const [content, setContent] = useState<PackContentView | null>(null)
  const [loading, setLoading] = useState(false)
  const [busyFile, setBusyFile] = useState<string | null>(null)
  const [busyBackup, setBusyBackup] = useState<string | null>(null)
  const [visiblePackCount, setVisiblePackCount] = useState(120)
  const [restoreSummary, setRestoreSummary] = useState<{
    backupName: string
    restoredFiles: number
    safetyBackupName: string | null
  } | null>(null)
  const [dragActive, setDragActive] = useState(false)

  useEffect(() => {
    if (section === 'integrity' || !('__TAURI_INTERNALS__' in window)) {
      setDragActive(false)
      return
    }
    let unlisten: (() => void) | undefined
    let disposed = false
    const activeCategory = section
    void import('@tauri-apps/api/webview')
      .then(({ getCurrentWebview }) =>
        getCurrentWebview().onDragDropEvent((event) => {
          if (disposed) return
          if (event.payload.type === 'enter' || event.payload.type === 'over') {
            setDragActive(true)
          } else if (event.payload.type === 'leave') {
            setDragActive(false)
          } else if (event.payload.type === 'drop') {
            setDragActive(false)
            const paths = event.payload.paths.filter((p) => {
              const lower = p.toLowerCase()
              return activeCategory === 'mod' ? lower.endsWith('.jar') : lower.endsWith('.zip')
            })
            if (paths.length === 0) {
              onToast(
                activeCategory === 'mod'
                  ? 'Для раздела «Моды» перетащите файлы .jar'
                  : 'Для этого раздела перетащите архивы .zip',
                'warn'
              )
              return
            }
            void window.abi.importPackAddonPaths(pack.key, activeCategory, paths).then((res) => {
              if (res.ok) {
                setContent(res.value)
                onToast(`Добавлено файлов: ${paths.length}`, 'ok')
              } else {
                onToast(res.error.message, 'warn')
              }
            })
          }
        })
      )
      .then((fn) => {
        if (disposed) fn()
        else unlisten = fn
      })
      .catch(() => {
        /* ignore outside Tauri */
      })
    return () => {
      disposed = true
      unlisten?.()
    }
  }, [onToast, pack.key, section])

  const loadContent = useCallback(async () => {
    setLoading(true)
    try {
      const res = await window.abi.listPackContent(pack.key)
      if (res.ok) {
        setContent(res.value)
      } else {
        onToast(res.error.message, 'warn')
      }
    } finally {
      setLoading(false)
    }
  }, [onToast, pack.key])

  useEffect(() => {
    void loadContent()
  }, [loadContent, pack.installedVersion, pack.status])

  const addons = content?.addons ?? []
  const backups = content?.backups ?? []

  const counts = useMemo(() => {
    let mod = 0
    let shader = 0
    let resourcepack = 0
    for (const a of addons) {
      if (a.category === 'mod') mod++
      else if (a.category === 'shader') shader++
      else resourcepack++
    }
    return { mod, shader, resourcepack }
  }, [addons])

  const filteredItems = useMemo(() => {
    if (section === 'integrity') return []
    const q = query.trim().toLowerCase()
    return addons.filter((item) => {
      if (item.category !== section) return false
      if (origin!=='any' && origin!==item.source) return false
      if(enabled!=='any' && item.enabled!==(enabled==='on'))return false
      if (
        q &&
        !item.name.toLowerCase().includes(q) &&
        !item.fileName.toLowerCase().includes(q) &&
        !(item.modId ?? '').toLowerCase().includes(q) &&
        !(item.author ?? '').toLowerCase().includes(q) &&
        !(item.description ?? '').toLowerCase().includes(q)
      ) {
        return false
      }
      return true
    }).sort((a,b)=>sort==='size'? b.sizeBytes-a.sizeBytes : a.name.localeCompare(b.name,'ru',{numeric:true}))
  }, [addons, origin, enabled, sort, query, section])

  useEffect(() => {
    setVisiblePackCount(120)
  }, [section, query, origin, enabled, sort, pack.key])

  const userItems = filteredItems.filter((i) => i.source === 'user')
  const packItems = filteredItems.filter((i) => i.source === 'pack')
  const shownPackItems = packItems.slice(0, visiblePackCount)
  const remainingPackItems = Math.max(0, packItems.length - shownPackItems.length)

  const duplicateInfo = useMemo(() => {
    const names = new Set<string>()
    let byMeta = false
    if (section !== 'mod') return { names, byMeta }
    const stemKey = (fileName: string) =>
      fileName
        .toLowerCase()
        .replace(/\.disabled$/, '')
        .replace(/\.jar$/, '')
        .replace(/[-_+]v?\d[\d.a-z+-]*$/i, '')
        .replace(/[^a-z0-9]/g, '')
    const countsByModId = new Map<string, number>()
    const countsByStem = new Map<string, number>()
    for (const a of addons) {
      if (a.category !== 'mod' || !a.enabled) continue
      if (a.modId) {
        const id = a.modId.toLowerCase()
        countsByModId.set(id, (countsByModId.get(id) ?? 0) + 1)
      } else {
        const k = stemKey(a.fileName)
        if (k.length >= 3) countsByStem.set(k, (countsByStem.get(k) ?? 0) + 1)
      }
    }
    for (const a of addons) {
      if (a.category !== 'mod' || !a.enabled) continue
      if (a.modId) {
        if ((countsByModId.get(a.modId.toLowerCase()) ?? 0) > 1) {
          names.add(a.fileName)
          byMeta = true
        }
      } else {
        const k = stemKey(a.fileName)
        if ((countsByStem.get(k) ?? 0) > 1) names.add(a.fileName)
      }
    }
    return { names, byMeta }
  }, [addons, section])
  const duplicateNames = duplicateInfo.names
  const warnings = useMemo(() => addonWarnings(addons, pack.minecraft, pack.loader.type),
    [addons, pack.minecraft, pack.loader.type])
  const allowDisable = (names: string[]) => {
    const affected = dependents(addons, names)
    return !affected.length || window.confirm('Без выбранных модов могут не запуститься ' +
      affected.slice(0,8).join(', ') + (affected.length > 8 ? ' и другие' : '') + '. Продолжить?')
  }

  const handleBulkToggle = async (targetEnabled: boolean) => {
    const targets = userItems.filter((i) => i.enabled !== targetEnabled)
    if (targets.length === 0 || (!targetEnabled && section === 'mod' && !allowDisable(targets.map(i=>i.fileName)))) return
    let changed = 0
    for (const item of targets) {
      setBusyFile(item.fileName)
      const res = await window.abi.togglePackAddon(pack.key, item.category, item.fileName)
      if (res.ok) {
        setContent(res.value)
        changed++
      } else {
        onToast(`${item.name}: ${res.error.message}`, 'warn')
        break
      }
    }
    setBusyFile(null)
    if (changed > 0) {
      onToast(
        `${targetEnabled ? 'Включено' : 'Отключено'} дополнений: ${changed}`,
        'ok'
      )
    }
  }

  const handleToggle = async (category: PackAddonCategory, fileName: string, displayName: string, currentlyEnabled: boolean) => {
    if (currentlyEnabled && category === 'mod' && !allowDisable([fileName])) return
    setBusyFile(fileName)
    try {
      const res = await window.abi.togglePackAddon(pack.key, category, fileName)
      if (res.ok) {
        setContent(res.value)
        onToast(`${displayName} ${currentlyEnabled ? 'отключён' : 'включён'}`, 'info')
      } else {
        onToast(res.error.message, 'warn')
      }
    } finally {
      setBusyFile(null)
    }
  }

  const handleDelete = async (category: PackAddonCategory, fileName: string, displayName: string) => {
    setBusyFile(fileName)
    try {
      const res = await window.abi.deletePackAddon(pack.key, category, fileName)
      if (res.ok) {
        setContent(res.value)
        onToast(`Удалён файл «${displayName}»`, 'info')
      } else if (res.error.code !== 'cancelled') {
        onToast(res.error.message, 'warn')
      }
    } finally {
      setBusyFile(null)
    }
  }

  const handleImport = async (category: PackAddonCategory) => {
    const res = await window.abi.importPackAddon(pack.key, category)
    if (res.ok) {
      if (res.value) {
        setContent(res.value)
        onToast('Файлы добавлены в сборку', 'ok')
      }
    } else {
      onToast(res.error.message, 'warn')
    }
  }

  const handleRestoreBackup = async (backupName: string) => {
    setBusyBackup(backupName)
    try {
      const res = await window.abi.restorePackBackup(pack.key, backupName)
      if (res.ok) {
        setContent(res.value.content)
        setRestoreSummary({
          backupName,
          restoredFiles: res.value.restoredFiles,
          safetyBackupName: res.value.safetyBackupName
        })
        onToast(`Восстановлено файлов: ${res.value.restoredFiles}`, 'ok')
      } else if (res.error.code !== 'cancelled') {
        onToast(res.error.message, 'warn')
      }
    } finally {
      setBusyBackup(null)
    }
  }

  const handleDeleteBackup = async (backupName: string) => {
    setBusyBackup(backupName)
    try {
      const res = await window.abi.deletePackBackup(pack.key, backupName)
      if (res.ok) {
        setContent(res.value)
        onToast(`Резервная копия «${backupName}» удалена`, 'info')
      } else if (res.error.code !== 'cancelled') {
        onToast(res.error.message, 'warn')
      }
    } finally {
      setBusyBackup(null)
    }
  }

  return (
    <div className="space-y-5">
      {/* Category Switcher */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div
          className="inline-flex flex-wrap items-center gap-1 p-1 rounded-lg bg-slate-200/75 dark:bg-slate-800/80"
          role="tablist"
          aria-label="Категории файлов сборки"
        >
          {(
            [
              ['mod', `Моды (${counts.mod})`, Puzzle],
              ['shader', `Шейдеры (${counts.shader})`, Sparkles],
              ['resourcepack', `Ресурс-паки (${counts.resourcepack})`, Palette],
              ['integrity', 'Целостность и бэкапы', ShieldCheck]
            ] as Array<[ContentSection, string, typeof Puzzle]>
          ).map(([id, label, Icon]) => {
            const active = section === id
            return (
              <button
                key={id}
                type="button"
                role="tab"
                aria-selected={active}
                onClick={() => {setSection(id);setQuery('');setOrigin('any');setEnabled('any')}}
                className={`relative inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-md transition-colors whitespace-nowrap shrink-0 ${
                  active
                    ? 'text-slate-900 dark:text-slate-100'
                    : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
                }`}
              >
                {active && (
                  <motion.span
                    layoutId="content-section-indicator"
                    transition={{ type: 'spring', stiffness: 520, damping: 38 }}
                    className="absolute inset-0 rounded-md bg-white dark:bg-slate-900 shadow-xs"
                  />
                )}
                <Icon className="w-3.5 h-3.5 relative z-10" />
                <span className="relative z-10">{label}</span>
              </button>
            )
          })}
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => void loadContent()}
            disabled={loading}
            title="Перечитать папку сборки"
            className="p-1.5 rounded-lg border border-slate-300 dark:border-slate-700 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
          </button>

          {section !== 'integrity' && (
            <>
              <button
                type="button"
                onClick={() => onOpenFolder(CATEGORY_META[section].subfolder)}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors whitespace-nowrap shrink-0"
              >
                <FolderOpen className="w-3.5 h-3.5" />
                <span>Папка</span>
              </button>
              <button
                type="button"
                onClick={() => void handleImport(section)}
                className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-semibold rounded-lg bg-emerald-600 hover:bg-emerald-700 dark:bg-emerald-500 dark:hover:bg-emerald-400 text-white dark:text-[#042117] transition-colors whitespace-nowrap shrink-0"
              >
                <Plus className="w-3.5 h-3.5" />
                <span>{CATEGORY_META[section].addLabel}</span>
              </button>
            </>
          )}
        </div>
      </div>

      {/* SECTION BODY */}
      <AnimatePresence mode="wait" initial={false}>
        <motion.div
          key={section}
          initial={{ opacity: 0, y: 5 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: -3 }}
          transition={{ duration: 0.14, ease: [0.16, 1, 0.3, 1] }}
        >
          {section !== 'integrity' && (
            <div
              className={`space-y-4 rounded-xl transition-colors ${
                dragActive ? 'ring-2 ring-emerald-500 ring-offset-2 ring-offset-transparent bg-emerald-500/[0.04]' : ''
              }`}
            >
              {dragActive && (
                <div className="px-4 py-3 rounded-xl border-2 border-dashed border-emerald-500 bg-emerald-500/10 text-center text-xs font-semibold text-emerald-700 dark:text-emerald-300">
                  Отпустите {section === 'mod' ? 'файлы модов (.jar)' : 'архивы (.zip)'}, чтобы добавить их в «{CATEGORY_META[section].label}»
                </div>
              )}
              {section==='mod'&&content?.instanceExists&&pack.loader.type!=='vanilla'&&<Workshop key={pack.key} items={content.addons} pack={pack} refresh={loadContent} blocked={isBusy||!!busyFile||loading}/>}
              {section === 'mod' && pack.server && (
                <div className="px-4 py-3 rounded-xl border border-slate-200 dark:border-slate-800 bg-white/80 dark:bg-[#0e1521] flex items-start gap-2.5 text-xs text-slate-600 dark:text-slate-400">
                  <Info className="w-4 h-4 text-sky-600 dark:text-sky-400 shrink-0 mt-0.5" />
                  <span>
                    Моды из основы сборки защищены от отключения, чтобы вы всегда могли зайти на
                    сервер{' '}
                    <span className="font-mono-tabular text-slate-800 dark:text-slate-200">
                      {pack.server.host}
                    </span>
                    . Клиентские дополнения (мини-карта, интерфейс, шейдеры) можно свободно включать
                    и выключать.
                  </span>
                </div>
              )}

              {content && !content.instanceExists && (
                <div className="p-5 rounded-xl border border-dashed border-slate-300 dark:border-slate-800 text-center text-xs text-slate-500 dark:text-slate-400">
                  Сборка ещё не установлена на диск. После установки здесь появятся все установленные
                  моды, шейдеры и ресурс-паки.
                </div>
              )}

              {/* Search & Filter */}
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="relative flex-1 min-w-[220px] max-w-sm">
                  <Search className="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
                  <input
                    type="text"
                    value={query}
                    onChange={(e) => setQuery(e.target.value)}
                    placeholder={`Поиск в разделе «${CATEGORY_META[section].label}»…`}
                    className="w-full pl-8 pr-3 py-1.5 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-[#0e1521] text-slate-900 dark:text-slate-100 placeholder:text-slate-400 focus:outline-none focus:ring-2 focus:ring-emerald-500/40"
                  />
                </div>

                <div className="addon-filters">
                  <select value={origin} aria-label="Источник" onChange={e=>setOrigin(e.target.value)}><option value="any">Все файлы</option><option value="user">Мои</option><option value="pack">Из сборки</option></select>
                  <select value={enabled} aria-label="Состояние" onChange={e=>setEnabled(e.target.value)}><option value="any">Все состояния</option><option value="on">Включены</option><option value="off">Отключены</option></select>
                  <select value={sort} aria-label="Сортировка" onChange={e=>setSort(e.target.value)}><option value="name">По имени</option><option value="size">По размеру</option></select>
                </div>
              </div>

              <div className="line quiet" aria-live="polite"><span>Найдено {filteredItems.length} · {formatBytes(filteredItems.reduce((total,a)=>total+a.sizeBytes,0))}</span>
                {(origin!=='any'||enabled!=='any'||query)&&<button className="link" onClick={()=>{setOrigin('any');setEnabled('any');setQuery('')}}>Сбросить фильтры</button>}
              </div>
              {origin!=='pack'&&<>
              {/* Group 1: User-added items */}
              <section className="space-y-2">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <h3 className="text-xs font-semibold text-slate-500 dark:text-slate-400">
                    Добавленные вами ({userItems.length})
                  </h3>
                  <div className="flex flex-wrap items-center gap-2">
                    {userItems.some((i) => !i.enabled) && (
                      <button
                        type="button"
                        disabled={Boolean(busyFile)}
                        onClick={() => void handleBulkToggle(true)}
                        className="text-[11px] font-medium text-emerald-700 dark:text-emerald-400 hover:underline disabled:opacity-50"
                      >
                        Включить все
                      </button>
                    )}
                    {userItems.some((i) => i.enabled) && (
                      <button
                        type="button"
                        disabled={Boolean(busyFile)}
                        onClick={() => void handleBulkToggle(false)}
                        className="text-[11px] font-medium text-slate-600 dark:text-slate-400 hover:underline disabled:opacity-50"
                      >
                        Отключить все
                      </button>
                    )}
                    <span className="text-[11px] text-slate-400">
                      Сохраняются при обновлении сборки
                    </span>
                  </div>
                </div>

                {section === 'mod' && warnings.length > 0 && (
                  <details className="rounded-lg border border-amber-500/30 bg-amber-500/10 p-3 text-xs text-amber-900 dark:text-amber-200">
                    <summary className="cursor-pointer font-semibold">Проверить совместимость · {warnings.length}</summary>
                    <p className="py-2">По данным архивов. Встроенные зависимости и адаптеры могут не определиться.</p>
                    <ul className="max-h-40 overflow-auto">{warnings.map((text,i)=><li className="py-1" key={i}>{text}</li>)}</ul>
                  </details>
                )}
                {duplicateNames.size > 0 && (
                  <div
                    role="status"
                    className="px-3.5 py-2.5 rounded-lg border border-amber-500/35 bg-amber-500/[0.08] text-[11px] text-amber-800 dark:text-amber-200"
                  >
                    {duplicateInfo.byMeta
                      ? `Найдены возможные дубликаты включённых модов (по modId или имени файла): ${duplicateNames.size}.`
                      : `Возможные дубликаты включённых модов (проверка по имени файла): ${duplicateNames.size}.`}{' '}
                    Проверьте перед запуском, чтобы избежать конфликтов.
                  </div>
                )}

                {userItems.length === 0 ? (
                  <div className="p-5 rounded-xl border border-dashed border-slate-300 dark:border-slate-800 text-center text-xs text-slate-500 dark:text-slate-400">
                    {query
                      ? 'Ничего не найдено среди ваших файлов.'
                      : CATEGORY_META[section].emptyHint}
                  </div>
                ) : (
                  <div className="divide-y divide-slate-200 dark:divide-slate-800 border border-slate-200 dark:border-slate-800 rounded-xl bg-white dark:bg-[#0e1521]">
                    {userItems.map((item) => {
                      const rowBusy = busyFile === item.fileName
                      return (
                        <div
                          key={item.fileName}
                          className={`px-4 py-3 flex items-center justify-between gap-4 transition-opacity ${
                            item.enabled ? '' : 'opacity-65'
                          }`}
                        >
                          <div className="min-w-0 flex-1 space-y-0.5">
                            <div className="flex flex-wrap items-baseline gap-2">
                              <span className="text-xs font-bold text-slate-900 dark:text-slate-100 truncate">
                                {item.name}
                              </span>
                              {item.version && (
                                <span className="text-[11px] font-mono-tabular text-emerald-700 dark:text-emerald-400">
                                  v{item.version.replace(/^[vV]/, '')}
                                </span>
                              )}
                              {item.loaderHint && (
                                <span className="px-1.5 py-0.5 rounded text-[10px] font-medium bg-slate-200/70 dark:bg-slate-800 text-slate-600 dark:text-slate-300">
                                  {item.loaderHint}
                                </span>
                              )}
                              {typeof item.packFormat === 'number' && (
                                <span className="text-[10px] font-mono-tabular text-slate-500 dark:text-slate-400">
                                  format {item.packFormat}
                                </span>
                              )}
                              {duplicateNames.has(item.fileName) && (
                                <span
                                  title="Повторяющийся modId или похожее имя файла среди включённых модов"
                                  className="px-1.5 py-0.5 rounded text-[10px] font-semibold bg-amber-500/15 text-amber-700 dark:text-amber-300 border border-amber-500/30"
                                >
                                  Возможный дубликат
                                </span>
                              )}
                              {item.sizeBytes > 0 && (
                                <span className="text-[11px] font-mono-tabular text-slate-500 dark:text-slate-400">
                                  {formatBytes(item.sizeBytes)}
                                </span>
                              )}
                            </div>
                            {item.description && (
                              <div className="text-[11px] text-slate-600 dark:text-slate-400 line-clamp-1">
                                {item.description}
                              </div>
                            )}
                            <div className="text-[11px] font-mono-tabular text-slate-400 dark:text-slate-500 truncate">
                              {item.fileName}
                              {item.author ? ` · ${item.author}` : ''}
                            </div>
                          </div>

                          <div className="flex items-center gap-3 shrink-0">
                            <button
                              type="button"
                              role="switch"
                              disabled={rowBusy}
                              aria-checked={item.enabled}
                              aria-label={`${item.enabled ? 'Отключить' : 'Включить'} ${item.name}`}
                              onClick={() =>
                                void handleToggle(item.category, item.fileName, item.name, item.enabled)
                              }
                              className={`relative inline-flex h-5 w-9 items-center rounded-full transition-colors ${
                                item.enabled
                                  ? 'bg-emerald-600 dark:bg-emerald-500'
                                  : 'bg-slate-300 dark:bg-slate-700'
                              }`}
                            >
                              <span
                                className={`inline-block h-3.5 w-3.5 rounded-full bg-white transition-transform ${
                                  item.enabled ? 'translate-x-4.5' : 'translate-x-1'
                                }`}
                              />
                            </button>

                            <button
                              type="button"
                              disabled={rowBusy}
                              onClick={() =>
                                void handleDelete(item.category, item.fileName, item.name)
                              }
                              title="Удалить файл"
                              aria-label={`Удалить ${item.name}`}
                              className="p-1.5 rounded-md text-slate-400 hover:text-rose-600 dark:hover:text-rose-400 hover:bg-rose-500/10 transition-colors"
                            >
                              <Trash2 className="w-3.5 h-3.5" />
                            </button>
                          </div>
                        </div>
                      )
                    })}
                  </div>
                )}
              </section>

              {/* Group 2: Protected Pack Base items */}
              </>}
              {!onlyUser && (
                <section className="space-y-2 pt-1">
                  <div className="flex items-baseline justify-between">
                    <h3 className="text-xs font-semibold text-slate-500 dark:text-slate-400">
                      Основа сборки ({packItems.length})
                    </h3>
                    <span className="text-[11px] text-slate-400">
                      Управляется манифестом · защищено
                    </span>
                  </div>

                  {packItems.length === 0 ? (
                    <div className="py-4 text-xs text-slate-500 dark:text-slate-400">
                      {query
                        ? 'Ничего не найдено в основе сборки.'
                        : `В папке сборки нет файлов манифеста для раздела «${CATEGORY_META[section].label}».`}
                    </div>
                  ) : (
                    <div className="divide-y divide-slate-200 dark:divide-slate-800 border border-slate-200 dark:border-slate-800 rounded-xl bg-white/75 dark:bg-[#0e1521]/80 max-h-80 overflow-y-auto">
                      {shownPackItems.map((item) => (
                        <div
                          key={item.fileName}
                          className="px-4 py-2.5 flex items-center justify-between gap-4"
                        >
                          <div className="min-w-0 flex-1 space-y-0.5">
                            <div className="flex flex-wrap items-baseline gap-2">
                              <span className="text-xs font-semibold text-slate-900 dark:text-slate-100 truncate">
                                {item.name}
                              </span>
                              {item.version && (
                                <span className="text-[11px] font-mono-tabular text-emerald-700 dark:text-emerald-400">
                                  v{item.version.replace(/^[vV]/, '')}
                                </span>
                              )}
                              {item.sizeBytes > 0 && (
                                <span className="text-[11px] font-mono-tabular text-slate-500 dark:text-slate-400">
                                  {formatBytes(item.sizeBytes)}
                                </span>
                              )}
                            </div>
                            <div className="text-[11px] font-mono-tabular text-slate-400 dark:text-slate-500 truncate">
                              {item.fileName}
                              {item.author ? ` · ${item.author}` : ''}
                            </div>
                          </div>
                          <span
                            title="Обязательный файл из манифеста сборки"
                            className="inline-flex items-center gap-1.5 text-[11px] text-slate-400 dark:text-slate-500 whitespace-nowrap shrink-0"
                          >
                            <Lock className="w-3 h-3" />
                            <span>Из сборки</span>
                          </span>
                        </div>
                      ))}
                      {remainingPackItems > 0 && (
                        <div className="px-4 py-2.5 flex flex-wrap items-center justify-center gap-3 bg-slate-50/70 dark:bg-slate-900/40 text-xs">
                          <span className="text-slate-500 dark:text-slate-400">
                            Показано {shownPackItems.length} из {packItems.length}
                          </span>
                          <button
                            type="button"
                            onClick={() => setVisiblePackCount((c) => c + 200)}
                            className="font-medium text-emerald-700 dark:text-emerald-400 hover:underline"
                          >
                            Показать ещё {Math.min(200, remainingPackItems)}
                          </button>
                          <button
                            type="button"
                            onClick={() => setVisiblePackCount(packItems.length)}
                            className="font-medium text-slate-600 dark:text-slate-300 hover:underline"
                          >
                            Показать все
                          </button>
                        </div>
                      )}
                    </div>
                  )}
                </section>
              )}
            </div>
          )}

          {/* SECTION: INTEGRITY & BACKUPS */}
          {section === 'integrity' && (
            <div className="space-y-6">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <h2 className="text-sm font-bold text-slate-900 dark:text-slate-100">
                    Целостность файлов и мягкий ремонт
                  </h2>
                  <p className="text-xs text-slate-500 dark:text-slate-400 mt-0.5">
                    Перепроверяет хеши файлов сборки и докачивает только отсутствующие или повреждённые,
                    не затрагивая настройки, сохранения (<span className="font-mono-tabular">saves</span>),
                    скриншоты, карты и ваши моды.
                  </p>
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    disabled={isBusy || isRepairing}
                    onClick={() => void onCheckPack()}
                    className="inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-800 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors disabled:opacity-50"
                  >
                    {isBusy && !isRepairing ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin text-emerald-500" />
                    ) : (
                      <ShieldCheck className="w-3.5 h-3.5 text-emerald-600 dark:text-emerald-400" />
                    )}
                    <span>Проверить целостность</span>
                  </button>

                  {pack.installedVersion && (
                    <button
                      type="button"
                      disabled={isBusy || isRepairing}
                      onClick={() => void onRepairPack()}
                      className="inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-semibold rounded-lg bg-emerald-600 hover:bg-emerald-700 dark:bg-emerald-500 dark:hover:bg-emerald-400 text-white dark:text-[#042117] transition-colors disabled:opacity-50"
                    >
                      {isRepairing ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <Wrench className="w-3.5 h-3.5" />
                      )}
                      <span>{isRepairing ? 'Ремонт…' : 'Починить сборку'}</span>
                    </button>
                  )}
                </div>
              </div>

              {lastRepairResult && (
                <div className="px-4 py-3 rounded-xl border border-emerald-500/30 bg-emerald-500/[0.07] text-xs flex flex-wrap items-center justify-between gap-2">
                  <span className="font-medium text-emerald-800 dark:text-emerald-300">
                    {lastRepairResult.repairedFiles > 0
                      ? `Ремонт завершён: проверено ${lastRepairResult.totalChecked} файлов, восстановлено ${lastRepairResult.repairedFiles}.`
                      : `Проверка при ремонте завершена: все ${lastRepairResult.totalChecked} файлов в порядке, восстановление не потребовалось.`}
                  </span>
                  <span className="font-mono-tabular text-[11px] text-slate-500 dark:text-slate-400">
                    {formatDateTimeRu(lastRepairResult.at)}
                  </span>
                </div>
              )}

              {restoreSummary && (
                <div className="px-4 py-3 rounded-xl border border-emerald-500/30 bg-emerald-500/[0.07] text-xs flex flex-wrap items-center justify-between gap-2">
                  <span className="font-medium text-emerald-800 dark:text-emerald-300">
                    Копия «{restoreSummary.backupName}» восстановлена ({restoreSummary.restoredFiles} ф.).
                    {restoreSummary.safetyBackupName
                      ? ` Текущие файлы сохранены в «${restoreSummary.safetyBackupName}».`
                      : ''}
                  </span>
                  <button
                    type="button"
                    onClick={() => setRestoreSummary(null)}
                    className="text-[11px] text-slate-500 hover:text-slate-800 dark:hover:text-slate-200"
                  >
                    Скрыть
                  </button>
                </div>
              )}

              <section className="space-y-3">
                <div className="flex items-center justify-between">
                  <h3 className="text-xs font-semibold text-slate-500 dark:text-slate-400 flex items-center gap-1.5">
                    <Archive className="w-3.5 h-3.5" />
                    <span>Резервные копии (.abilauncher/backups)</span>
                  </h3>
                  <button
                    type="button"
                    onClick={() => onOpenFolder('backups')}
                    className="text-xs font-medium text-emerald-700 dark:text-emerald-400 hover:underline"
                  >
                    Открыть папку бэкапов
                  </button>
                </div>

                <div className="space-y-2 text-xs">
                  <div className="flex flex-wrap gap-2">
                    <button className="rounded-lg px-3 py-2 bg-emerald-500 text-slate-950 font-semibold disabled:opacity-50"
                      disabled={!window.abi.snapshotPack || !!busyBackup || isBusy || isRepairing || pack.status==='running'}
                      onClick={async () => {
                        setBusyBackup('snapshot')
                        try {
                          const r=await window.abi.snapshotPack!(pack.key)
                          if(r.ok){setContent(r.value);onToast('Миры и настройки сохранены','ok')}
                          else onToast(r.error.message,'warn')
                        } finally {setBusyBackup(null)}
                      }}>{busyBackup==='snapshot'?'Копирование…':'Сохранить миры и настройки'}</button>
                    <button className="rounded-lg border border-emerald-600 px-3 py-2 disabled:opacity-50"
                      disabled={!!busyBackup || isBusy || isRepairing || pack.status!=='ready'} onClick={onSafePlay}>
                      Запустить без своих модов
                    </button>
                  </div>
                  <p className="text-slate-500 dark:text-slate-400">Копия включает миры, config, options.txt и servers.dat. При восстановлении файлы с совпадающими именами заменяются. Дополнительные моды отключаются только для одного запуска и вернутся после выхода из игры.</p>
                </div>
                {!!content?.history?.length && <details className="rounded-lg border border-slate-500/25 p-3 text-xs">
                  <summary className="cursor-pointer font-semibold">История изменений модов · {content.history.length}</summary>
                  {content.history.map(entry=><details key={entry.date+entry.version} className="mt-3">
                    <summary className="cursor-pointer">{entry.version} · {new Date(entry.date).toLocaleString('ru-RU')} · +{entry.added.length} / ~{entry.updated.length} / −{entry.removed.length}</summary>
                    {([['Добавлены',entry.added],['Обновлены',entry.updated],['Удалены',entry.removed]] as const).map(([label,files])=>files.length>0&&<div key={label} className="mt-2">
                      <strong>{label}</strong><ul className="max-h-40 overflow-auto break-all">{files.map(f=><li key={f}>{f.slice(5)}</li>)}</ul>
                    </div>)}
                  </details>)}
                </details>}
                {backups.length === 0 ? (
                  <div className="p-6 rounded-xl border border-dashed border-slate-300 dark:border-slate-800 text-center text-xs text-slate-500">
                    Резервных копий пока нет. Они создаются автоматически при замене изменённых
                    пользователем файлов во время обновления сборки.
                  </div>
                ) : (
                  <div className="divide-y divide-slate-200 dark:divide-slate-800 border border-slate-200 dark:border-slate-800 rounded-xl bg-white dark:bg-[#0e1521]">
                    {backups.map((bk) => {
                      const bkBusy = busyBackup === bk.name
                      return (
                        <div
                          key={bk.name}
                          className="px-4 py-3 flex flex-wrap items-center justify-between gap-3 text-xs"
                        >
                          <div className="min-w-0">
                            <div className="font-mono-tabular font-medium text-slate-900 dark:text-slate-100 truncate">
                              {bk.name}
                            </div>
                            <div className="text-[11px] text-slate-500 dark:text-slate-400 font-mono-tabular">
                              {bk.modifiedAt ? formatDateTimeRu(bk.modifiedAt) : '—'} · файлов:{' '}
                              {bk.filesCount}
                              {bk.sizeBytes > 0 ? ` · ${formatBytes(bk.sizeBytes)}` : ''}
                            </div>
                          </div>
                          <div className="flex items-center gap-2 shrink-0">
                            <button
                              type="button"
                              disabled={bkBusy || isBusy || isRepairing}
                              onClick={() => void handleRestoreBackup(bk.name)}
                              className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-semibold rounded-md border border-emerald-600/35 bg-emerald-600/10 hover:bg-emerald-600/20 text-emerald-800 dark:text-emerald-300 transition-colors disabled:opacity-50"
                            >
                              {bkBusy ? (
                                <Loader2 className="w-3 h-3 animate-spin" />
                              ) : (
                                <RotateCcw className="w-3 h-3" />
                              )}
                              <span>Восстановить</span>
                            </button>
                            <button
                              type="button"
                              disabled={bkBusy}
                              onClick={() => onOpenFolder('backups')}
                              className="text-xs font-medium text-slate-600 dark:text-slate-300 hover:underline whitespace-nowrap"
                            >
                              Открыть
                            </button>
                            <button
                              type="button"
                              disabled={bkBusy || isBusy || isRepairing}
                              onClick={() => void handleDeleteBackup(bk.name)}
                              title="Удалить резервную копию"
                              aria-label={`Удалить копию ${bk.name}`}
                              className="p-1.5 rounded-md text-slate-400 hover:text-rose-600 dark:hover:text-rose-400 hover:bg-rose-500/10 transition-colors disabled:opacity-50"
                            >
                              <Trash2 className="w-3.5 h-3.5" />
                            </button>
                          </div>
                        </div>
                      )
                    })}
                  </div>
                )}
              </section>
            </div>
          )}
        </motion.div>
      </AnimatePresence>
    </div>
  )
}
