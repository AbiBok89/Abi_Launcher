import { jobNames, type Job, type QueueItem } from '../utils/jobs'
import { useEffect, useRef, useState } from 'react'
import {
  ArrowUpCircle,
  CheckCircle2,
  Download,
  Loader2,
  RotateCcw,
  Trash2,
  X,
  XCircle
} from 'lucide-react'
import { AnimatePresence, motion } from 'motion/react'
import type { PackView, ProgressEvent } from '@shared/types'
import { STAGE_LABELS, formatBytes, formatSpeed } from '../utils/format'
import { remainingTime } from '../utils/library'

export interface CompletedTaskItem {
  id: string
  packKey: string
  job: Job
  packName: string
  action: string
  finishedAt: string
  status: 'ok' | 'error' | 'cancelled'
}

interface DownloadsDrawerProps {
  open: boolean
  onClose: () => void
  packs: PackView[]
  progressByPack: Record<string, ProgressEvent>
  completedTasks: CompletedTaskItem[]
  queued: QueueItem[]
  promote: (id:number)=>void
  schedule: Record<string,string>
  setTime: (packKey:string,time:string)=>void
  removeQueued: (id: number) => void
  paused: Record<string, boolean>
  limitKib: number
  changeLimit: (value:number) => void
  onPause: (key:string,value:boolean) => void
  onRetry: (job: Job) => void
  onCancelOp: (packKey: string) => void
  onTriggerUpdate: (packKey: string) => void
  onSelectPack: (packKey: string) => void
  onClearHistory?: () => void
}

export function DownloadsDrawer({
  open,
  onClose,
  packs,
  progressByPack,
  completedTasks,
  queued, promote, schedule, setTime, removeQueued, paused, limitKib, changeLimit, onPause, onRetry,
  onCancelOp,
  onTriggerUpdate,
  onSelectPack,
  onClearHistory
}: DownloadsDrawerProps) {
  useEffect(() => {
    if (!open) return
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose()
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [onClose, open])

  const activeOps = Object.values(progressByPack).map(op => paused[op.packKey] ? { ...op, speed: 0 } : op)
  const pendingUpdates = packs.filter(
    (p) => (p.status === 'update-available' || p.status === 'conflict') && !progressByPack[p.key] && !queued.some(job => job.packKey === p.key)
  )

  const totalBytesDone = activeOps.reduce((sum, op) => sum + (op.bytesTotal > 0 ? op.bytesDone : 0), 0)
  const totalBytes = activeOps.reduce((sum, op) => sum + (op.bytesTotal > 0 ? op.bytesTotal : 0), 0)
  const totalSpeed = activeOps.reduce((sum, op) => sum + Math.max(0, op.speed || 0), 0)
  const latest=useRef(totalSpeed)
  latest.current=totalSpeed
  const [history,setHistory]=useState<number[]>([])
  useEffect(()=>{
    const timer=setInterval(()=>setHistory(s=>[...s.slice(-59),latest.current]),1000)
    return ()=>clearInterval(timer)
  },[])
  const [key,setKey]=useState('')
  const [time,setLocalTime]=useState('20:00')
  const overallPercent =
    totalBytes > 0 ? Math.min(100, Math.round((totalBytesDone / totalBytes) * 100)) : null
  const overallEta =
    totalBytes > totalBytesDone && totalSpeed > 0
      ? (() => {
          const s = Math.ceil((totalBytes - totalBytesDone) / totalSpeed)
          if (!Number.isFinite(s) || s <= 0) return ''
          return s >= 60 ? `≈ ${Math.ceil(s / 60)} мин` : `≈ ${s} с`
        })()
      : ''

  return (
    <AnimatePresence>
      {open && (
        <div className="absolute inset-0 z-30 flex justify-end overflow-hidden">
          <motion.div
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.16, ease: 'easeOut' }}
            className="flex-1 bg-slate-950/35 backdrop-blur-[1px]"
            onClick={onClose}
            aria-hidden="true"
          />
          <motion.aside
            initial={{ x: '100%' }}
            animate={{ x: 0 }}
            exit={{ x: '100%' }}
            transition={{ duration: 0.2, ease: [0.16, 1, 0.3, 1] }}
            aria-label="Загрузки и задачи"
            className="w-full max-w-md h-full bg-white dark:bg-[#0d1420] border-l border-slate-200 dark:border-slate-800 shadow-2xl flex flex-col"
          >
            <div className="px-5 py-4 border-b border-slate-200 dark:border-slate-800 flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Download className="w-4 h-4 text-emerald-600 dark:text-emerald-400" />
                <h3 className="text-sm font-bold text-slate-900 dark:text-slate-100">
                  Загрузки и задачи
                </h3>
              </div>
              <button
                type="button"
                onClick={onClose}
                aria-label="Закрыть панель загрузок"
                className="p-1.5 rounded-lg text-slate-500 hover:text-slate-900 dark:hover:text-slate-100 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            <div className="flex-1 overflow-y-auto p-5 space-y-6">
              <label className="flex items-center justify-between gap-2 text-xs text-slate-600 dark:text-slate-300">
                Скорость загрузки
                <select className="rounded-lg bg-slate-100 dark:bg-slate-800 px-3 py-2" value={limitKib}
                  onChange={e => changeLimit(Number(e.target.value))}>
                  <option value={0}>Без ограничения</option>
                  {[512,1024,2048,5120,10240,20480,51200].map(rate =>
                    <option key={rate} value={rate}>{rate === 512 ? '512 КБ/с' : rate / 1024 + ' МБ/с'}</option>)}
                </select>
              </label>
              {(totalSpeed>0||history.some(Boolean))&&<div className="text-xs text-emerald-500">
                <div className="flex justify-between"><span>Последняя минута</span><strong>{formatSpeed(totalSpeed)}</strong></div>
                <svg viewBox="0 0 300 44" className="mt-1 w-full rounded-lg bg-emerald-500/5" aria-label="График скорости загрузок">
                  <polyline stroke="currentColor" fill="none" strokeWidth="2" points={history.map((v,i)=>((60-history.length+i)*5)+','+(42-39*v/Math.max(1,...history))).join(' ')}/>
                </svg>
              </div>}
              <details className="text-xs text-slate-600 dark:text-slate-300">
                <summary className="cursor-pointer">Расписание обновлений · {Object.keys(schedule).length}</summary>
                <p className="my-2">Каждый день по местному времени, пока лаунчер открыт. Пропущенная проверка начнётся после входа. Применение изменений требует подтверждения.</p>
                {Object.entries(schedule).map(([k,t])=><div key={k} className="flex items-center justify-between gap-2 py-1"><span>{packs.find(p=>p.key===k)?.name??k} · {t}</span><button onClick={()=>setTime(k,'')} className="text-rose-400">Убрать</button></div>)}
                <div className="mt-2 flex gap-2">
                  <select className="min-w-0 flex-1 rounded bg-slate-100 p-2 dark:bg-slate-800" value={key} onChange={e=>setKey(e.target.value)} aria-label="Сборка для обновления"><option value="">Выберите сборку</option>{packs.filter(p=>p.installedVersion).map(p=><option key={p.key} value={p.key}>{p.name}</option>)}</select>
                  <input aria-label="Время обновления" type="time" value={time} onChange={e=>setLocalTime(e.target.value)} className="rounded bg-slate-100 p-1 dark:bg-slate-800"/>
                  <button disabled={!key||!time} className="text-emerald-500 disabled:opacity-40" onClick={()=>setTime(key,time)}>Сохранить</button>
                </div>
              </details>
              {queued.length > 0 && <section aria-label="Очередь" className="space-y-2 text-xs dark:text-slate-200">
                <h4 className="font-semibold">В очереди · {queued.length}</h4>
                {queued.map((item, index) => <div key={item.id} className="flex items-center gap-3 rounded-lg border border-slate-500/20 p-3">
                  <span className="text-emerald-500">{index+1}</span>
                  <span className="min-w-0 flex-1 truncate">{packs.find(p=>p.key===item.packKey)?.name ?? item.packKey} · {jobNames[item.kind]}</span>
                  {index>0&&<button className="text-emerald-500" onClick={()=>promote(item.id)}>В начало</button>}
                  <button className="text-rose-400" onClick={()=>removeQueued(item.id)}>Убрать</button>
                </div>)}
              </section>}
              {/* Overall summary when multiple or byte-tracked ops run */}
              {activeOps.length > 0 && (totalBytes > 0 || activeOps.length > 1) && (
                <section
                  aria-label="Общий прогресс загрузок"
                  className="p-3.5 rounded-lg border border-emerald-500/25 bg-emerald-500/[0.06] dark:bg-emerald-500/[0.08] space-y-2"
                >
                  <div className="flex items-center justify-between text-xs gap-2">
                    <span className="font-semibold text-emerald-800 dark:text-emerald-300">
                      Всего операций: {activeOps.length}
                    </span>
                    <span className="font-mono-tabular text-[11px] text-slate-600 dark:text-slate-300">
                      {overallPercent !== null ? `${overallPercent}%` : 'В процессе'}
                      {totalSpeed > 0 ? ` · ${formatSpeed(totalSpeed)}` : ''}
                      {overallEta ? ` · ${overallEta}` : ''}
                    </span>
                  </div>
                  {overallPercent !== null && (
                    <div className="h-1.5 w-full rounded-full bg-emerald-950/15 dark:bg-slate-800 overflow-hidden">
                      <div
                        className="h-full bg-emerald-600 dark:bg-emerald-400 transition-[width] duration-200"
                        style={{ width: `${overallPercent}%` }}
                      />
                    </div>
                  )}
                  {totalBytes > 0 && (
                    <div className="text-[11px] font-mono-tabular text-slate-600 dark:text-slate-400">
                      {formatBytes(totalBytesDone)} / {formatBytes(totalBytes)}
                    </div>
                  )}
                </section>
              )}

              {/* Active operations */}
              <section className="space-y-3">
                <div className="flex items-center justify-between">
                  <h4 className="text-xs font-semibold text-slate-500 dark:text-slate-400">
                    Активные операции
                  </h4>
                  <span className="text-xs font-mono-tabular text-slate-500 dark:text-slate-400">
                    {activeOps.length}
                  </span>
                </div>

                {activeOps.length === 0 ? (
                  <div className="py-6 px-4 rounded-lg border border-dashed border-slate-200 dark:border-slate-800 text-center text-xs text-slate-500 dark:text-slate-400">
                    Нет активных загрузок. Установите сборку или запустите проверку — прогресс
                    отобразится здесь без ухода с текущей страницы. При обрыве сети или отмене уже
                    проверенные файлы сохраняются в кеше.
                  </div>
                ) : (
                  <div className="space-y-3">
                    {activeOps.map((op) => {
                      const packName = packs.find((p) => p.key === op.packKey)?.name ?? op.packKey
                      const percent =
                        op.bytesTotal > 0
                          ? Math.min(100, Math.round((op.bytesDone / op.bytesTotal) * 100))
                          : op.filesTotal > 0
                            ? Math.min(100, Math.round((op.filesDone / op.filesTotal) * 100))
                            : null
                      const eta = remainingTime(op)

                      return (
                        <div
                          key={op.packKey}
                          className="p-4 rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/60 space-y-2.5"
                        >
                          <div className="flex items-center justify-between gap-2">
                            <button
                              type="button"
                              onClick={() => {
                                onSelectPack(op.packKey)
                                onClose()
                              }}
                              className="text-xs font-bold text-slate-900 dark:text-slate-100 hover:text-emerald-600 dark:hover:text-emerald-400 truncate text-left"
                            >
                              {packName}
                            </button>
                            {op.cancellable && (paused[op.packKey] || ['download','java','minecraft','loader'].includes(op.stage)) &&
                              <button className="shrink-0 text-xs font-semibold text-emerald-500 hover:underline"
                                onClick={() => onPause(op.packKey,!paused[op.packKey])}>
                                {paused[op.packKey] ? 'Продолжить' : 'Пауза'}
                              </button>}
                            {op.cancellable && (
                              <button
                                type="button"
                                onClick={() => onCancelOp(op.packKey)}
                                className="text-xs font-medium text-rose-600 dark:text-rose-400 hover:underline whitespace-nowrap shrink-0"
                              >
                                Отменить
                              </button>
                            )}
                          </div>

                          <div className="flex items-center justify-between text-[11px] text-slate-600 dark:text-slate-400 gap-2">
                            <span className="inline-flex items-center gap-1.5 min-w-0 truncate">
                              <Loader2 className="w-3 h-3 animate-spin text-emerald-500 shrink-0" />
                              <span className="truncate">{paused[op.packKey] ? 'Загрузка приостановлена' : STAGE_LABELS[op.stage]}</span>
                            </span>
                            <span className="font-mono-tabular whitespace-nowrap shrink-0">
                              {percent !== null ? `${percent}%` : '…'}
                              {op.speed > 0 ? ` · ${formatSpeed(op.speed)}` : ''}
                              {eta ? ` · ${eta}` : ''}
                            </span>
                          </div>

                          <div className="h-1.5 w-full rounded-full bg-slate-200 dark:bg-slate-800 overflow-hidden">
                            <div
                              className={`h-full bg-emerald-600 dark:bg-emerald-500 transition-[width] duration-200 ${
                                percent === null ? 'w-1/3 animate-pulse' : ''
                              }`}
                              style={percent !== null ? { width: `${percent}%` } : undefined}
                            />
                          </div>

                          <div className="flex flex-wrap items-center justify-between text-[11px] text-slate-500 dark:text-slate-400 gap-x-2 gap-y-1">
                            <span className="truncate max-w-full">{op.label}</span>
                            <span className="font-mono-tabular whitespace-nowrap shrink-0 ml-auto">
                              {op.filesTotal > 0 ? `${op.filesDone}/${op.filesTotal} файлов` : ''}
                              {op.filesTotal > 0 && op.bytesTotal > 0 ? ' · ' : ''}
                              {op.bytesTotal > 0
                                ? `${formatBytes(op.bytesDone)} / ${formatBytes(op.bytesTotal)}`
                                : ''}
                            </span>
                          </div>
                        </div>
                      )
                    })}
                  </div>
                )}
              </section>

              {/* Available updates */}
              {pendingUpdates.length > 0 && (
                <section className="space-y-3">
                  <h4 className="text-xs font-semibold text-slate-500 dark:text-slate-400">
                    Требуют внимания ({pendingUpdates.length})
                  </h4>
                  <div className="divide-y divide-slate-200 dark:divide-slate-800 border border-slate-200 dark:border-slate-800 rounded-lg overflow-hidden">
                    {pendingUpdates.map((pack) => (
                      <div
                        key={pack.key}
                        className="p-3.5 flex items-center justify-between gap-3 bg-white dark:bg-slate-900/40"
                      >
                        <div className="min-w-0">
                          <div className="text-xs font-semibold text-slate-900 dark:text-slate-100 truncate">
                            {pack.name}
                          </div>
                          <div className="text-[11px] text-slate-500 dark:text-slate-400 font-mono-tabular">
                            {pack.installedVersion ?? '—'} → {pack.version}
                            {pack.conflicts.length > 0 ? ` · ${pack.conflicts.length} конфл.` : ''}
                          </div>
                        </div>
                        <button
                          type="button"
                          onClick={() => onTriggerUpdate(pack.key)}
                          className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-semibold rounded-lg bg-emerald-600 hover:bg-emerald-700 dark:bg-emerald-500 dark:hover:bg-emerald-400 text-white dark:text-[#042117] transition-colors whitespace-nowrap shrink-0"
                        >
                          <ArrowUpCircle className="w-3.5 h-3.5" />
                          <span>{pack.conflicts.length > 0 ? 'Решить' : 'Обновить'}</span>
                        </button>
                      </div>
                    ))}
                  </div>
                </section>
              )}

              {/* Completed history */}
              <section className="space-y-3">
                <div className="flex items-center justify-between">
                  <h4 className="text-xs font-semibold text-slate-500 dark:text-slate-400">
                    Недавние операции за сессию
                  </h4>
                  {completedTasks.length > 0 && onClearHistory && (
                    <button
                      type="button"
                      onClick={onClearHistory}
                      className="inline-flex items-center gap-1 text-[11px] text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-200 transition-colors"
                    >
                      <Trash2 className="w-3 h-3" />
                      <span>Очистить</span>
                    </button>
                  )}
                </div>
                {completedTasks.length === 0 ? (
                  <div className="text-xs text-slate-400 dark:text-slate-500">
                    Завершённые операции этой сессии появятся здесь.
                  </div>
                ) : (
                  <div aria-label="История операций" className="divide-y divide-slate-100 dark:divide-slate-800/70">
                    {completedTasks.map((task) => {
                      const canRetry =
                        (task.status === 'error' || task.status === 'cancelled') &&
                        Boolean(task.packKey) &&
                        packs.some((p) => p.key === task.packKey)
                      return (
                        <div
                          key={task.id}
                          className="py-2.5 flex items-center justify-between gap-2 text-xs"
                        >
                          <div className="flex items-center gap-2 min-w-0">
                            {task.status === 'ok' ? (
                              <CheckCircle2 className="w-3.5 h-3.5 text-emerald-600 dark:text-emerald-400 shrink-0" />
                            ) : task.status === 'cancelled' ? (
                              <RotateCcw className="w-3.5 h-3.5 text-amber-500 shrink-0" />
                            ) : (
                              <XCircle className="w-3.5 h-3.5 text-rose-500 shrink-0" />
                            )}
                            <div className="min-w-0">
                              <div className="font-medium text-slate-800 dark:text-slate-200 truncate">
                                {task.packName}
                              </div>
                              <div className="text-[11px] text-slate-500 dark:text-slate-400 truncate">
                                {task.action}
                              </div>
                            </div>
                          </div>
                          <div className="flex items-center gap-2 shrink-0">
                            {canRetry && (
                              <button
                                type="button"
                                onClick={() => onRetry(task.job)}
                                className="text-[11px] font-medium text-emerald-700 dark:text-emerald-400 hover:underline whitespace-nowrap"
                              >
                                Повторить
                              </button>
                            )}
                            <span className="text-[11px] font-mono-tabular text-slate-400">
                              {task.finishedAt}
                            </span>
                          </div>
                        </div>
                      )
                    })}
                  </div>
                )}
              </section>
            </div>
          </motion.aside>
        </div>
      )}
    </AnimatePresence>
  )
}
