import { useEffect, useState } from 'react'
import {
  AlertTriangle,
  Bug,
  Check,
  Copy,
  Cpu,
  FileArchive,
  FolderOpen,
  HardDrive,
  Lightbulb,
  Loader2,
  MemoryStick,
  Monitor,
  Puzzle,
  X
} from 'lucide-react'
import { AnimatePresence, motion } from 'motion/react'
import type { CrashDiagnosisCategory, PackSubfolder, SmartCrashReport } from '@shared/types'
import { formatDateTimeRu } from '../utils/format'

interface CrashReportModalProps {
  report: SmartCrashReport | null
  onClose: () => void
  onOpenFolder: (packKey: string, subfolder?: PackSubfolder) => void
  onResolve:(packKey:string,tab:'settings'|'files'|'console')=>void
  onExportBundle?: (packKey: string) => Promise<void>
  onCopyNotice?: () => void
}

const CATEGORY_META: Record<
  CrashDiagnosisCategory,
  { label: string; Icon: typeof Bug; badgeClass: string }
> = {
  oom: {
    label: 'Нехватка памяти (ОЗУ)',
    Icon: MemoryStick,
    badgeClass: 'bg-amber-500/15 text-amber-700 dark:text-amber-300 border-amber-500/30'
  },
  opengl: {
    label: 'Графика / OpenGL',
    Icon: Monitor,
    badgeClass: 'bg-sky-500/15 text-sky-700 dark:text-sky-300 border-sky-500/30'
  },
  java: {
    label: 'Версия Java',
    Icon: Cpu,
    badgeClass: 'bg-violet-500/15 text-violet-700 dark:text-violet-300 border-violet-500/30'
  },
  mod: {
    label: 'Ошибка мода',
    Icon: Puzzle,
    badgeClass: 'bg-rose-500/15 text-rose-700 dark:text-rose-300 border-rose-500/30'
  },
  disk: {
    label: 'Диск / файлы',
    Icon: HardDrive,
    badgeClass: 'bg-amber-500/15 text-amber-700 dark:text-amber-300 border-amber-500/30'
  },
  unknown: {
    label: 'Аварийное завершение',
    Icon: AlertTriangle,
    badgeClass: 'bg-rose-500/15 text-rose-700 dark:text-rose-300 border-rose-500/30'
  }
}

export function CrashReportModal({
  report,
  onClose,
  onOpenFolder,
  onResolve, onExportBundle, onCopyNotice
}: CrashReportModalProps) {
  const [copied, setCopied] = useState(false)
  const [exporting, setExporting] = useState(false)

  useEffect(() => {
    setCopied(false)
  }, [report?.occurredAt, report?.packKey])

  useEffect(() => {
    if (!report) return
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose()
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [onClose, report])

  const handleCopy = async () => {
    if (!report) return
    try {
      await navigator.clipboard?.writeText(report.fullReportText)
      setCopied(true)
      onCopyNotice?.()
      window.setTimeout(() => setCopied(false), 2000)
    } catch {
      /* ignore */
    }
  }

  const handleExportBundle = async () => {
    if (!report || !onExportBundle || exporting) return
    setExporting(true)
    try {
      await onExportBundle(report.packKey)
    } finally {
      setExporting(false)
    }
  }

  return (
    <AnimatePresence>
      {report && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/65 backdrop-blur-xs p-4"
          role="dialog"
          aria-modal="true"
          aria-labelledby="crash-modal-title"
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) onClose()
          }}
        >
          <motion.div
            initial={{ opacity: 0, scale: 0.96, y: 8 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.96, y: 8 }}
            transition={{ duration: 0.16, ease: [0.16, 1, 0.3, 1] }}
            className="w-full max-w-2xl rounded-2xl border border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#0f1724] shadow-2xl overflow-hidden flex flex-col max-h-[88vh]"
          >
            {/* Header */}
            <div className="px-6 py-4 border-b border-slate-200 dark:border-slate-800 flex items-start justify-between gap-4">
              <div className="space-y-1.5 min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  {(() => {
                    const meta = CATEGORY_META[report.diagnosisCategory] ?? CATEGORY_META.unknown
                    const Icon = meta.Icon
                    return (
                      <span
                        className={`inline-flex items-center gap-1.5 px-2 py-0.5 rounded-md border text-[11px] font-semibold ${meta.badgeClass}`}
                      >
                        <Icon className="w-3 h-3" />
                        <span>{meta.label}</span>
                      </span>
                    )
                  })()}
                  <span className="text-[11px] font-mono-tabular text-slate-500 dark:text-slate-400">
                    Код выхода: {report.exitCode ?? '—'}
                  </span>
                  <span className="text-[11px] font-mono-tabular text-slate-500 dark:text-slate-400">
                    · {formatDateTimeRu(report.occurredAt)}
                  </span>
                </div>

                <h3
                  id="crash-modal-title"
                  className="text-base font-bold text-slate-900 dark:text-slate-100 leading-snug"
                >
                  {report.diagnosisTitle}
                </h3>
                <p className="text-xs text-slate-500 dark:text-slate-400 truncate">
                  Сборка: <span className="font-semibold text-slate-700 dark:text-slate-200">{report.packName}</span>
                </p>
              </div>

              <button
                type="button"
                onClick={onClose}
                aria-label="Закрыть окно краш-репорта"
                className="p-1.5 rounded-lg text-slate-500 hover:text-slate-900 dark:hover:text-slate-100 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors shrink-0"
              >
                <X className="w-4 h-4" />
              </button>
            </div>

            {/* Body */}
            <div className="flex-1 overflow-y-auto p-6 space-y-4">
              {/* Diagnosis Advice */}
              <div className="p-4 rounded-xl border border-emerald-500/30 bg-emerald-500/[0.07] flex items-start gap-3">
                <Lightbulb className="w-4 h-4 text-emerald-600 dark:text-emerald-400 shrink-0 mt-0.5" />
                <div className="space-y-1 min-w-0">
                  <div className="text-xs font-bold text-slate-900 dark:text-slate-100">
                    Рекомендация по исправлению
                  </div>
                  <p className="text-xs text-slate-700 dark:text-slate-300 leading-relaxed whitespace-pre-line">
                    {report.diagnosisAdvice}
                  </p>
                </div>
              </div>

              <div className="shortcuts">
                {(report.diagnosisCategory==='oom'||report.diagnosisCategory==='java')&&<button className="thinBtn" onClick={()=>onResolve(report.packKey,'settings')}>Проверить Java и память</button>}
                <button className="thinBtn" onClick={()=>onResolve(report.packKey,'files')}>Проверить файлы и моды</button>
                <button className="thinBtn" onClick={()=>onResolve(report.packKey,'console')}>Открыть консоль</button>
              </div>
              {/* Crash File Path */}
              {report.crashFilePath && (
                <div className="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5 rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/50 text-xs">
                  <span className="font-mono-tabular text-[11px] text-slate-600 dark:text-slate-400 truncate">
                    {report.crashFilePath}
                  </span>
                  <button
                    type="button"
                    onClick={() => onOpenFolder(report.packKey, 'crash-reports')}
                    className="inline-flex items-center gap-1 text-xs font-medium text-emerald-700 dark:text-emerald-400 hover:underline shrink-0"
                  >
                    <FolderOpen className="w-3.5 h-3.5" />
                    <span>Открыть crash-reports/</span>
                  </button>
                </div>
              )}

              {/* Log Excerpt */}
              <div className="space-y-1.5">
                <div className="flex items-center justify-between text-xs">
                  <span className="font-semibold text-slate-700 dark:text-slate-300">
                    Фрагмент журнала / краш-лога
                  </span>
                  <span className="text-[11px] text-slate-400">
                    Секретные токены автоматически скрыты
                  </span>
                </div>
                <pre className="p-3.5 rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-950 text-slate-200 font-mono-tabular text-[11px] leading-relaxed whitespace-pre-wrap break-words max-h-64 overflow-y-auto select-text">
                  {report.excerpt || report.fullReportText || 'Фрагмент лога отсутствует.'}
                </pre>
              </div>
            </div>

            {/* Footer */}
            <div className="px-6 py-4 border-t border-slate-200 dark:border-slate-800 flex flex-wrap items-center justify-between gap-3 bg-slate-50/70 dark:bg-slate-900/40">
              <button
                type="button"
                onClick={() => onOpenFolder(report.packKey, 'logs')}
                className="inline-flex items-center gap-1.5 px-3 py-2 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
              >
                <FolderOpen className="w-3.5 h-3.5" />
                <span>Папка логов</span>
              </button>

              <div className="flex flex-wrap items-center gap-2.5">
                {onExportBundle && (
                  <button
                    type="button"
                    disabled={exporting}
                    onClick={() => void handleExportBundle()}
                    title="Сохранить доступные логи, список модов и запрос для Gemini. Перед отправкой проверьте содержимое архива."
                    className="inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-semibold rounded-lg border border-emerald-500/40 bg-emerald-500/12 hover:bg-emerald-500/20 text-emerald-800 dark:text-emerald-300 transition-colors disabled:opacity-50"
                  >
                    {exporting ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <FileArchive className="w-3.5 h-3.5" />
                    )}
                    <span>{exporting ? 'Сборка…' : 'Архив логов (.zip)'}</span>
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => void handleCopy()}
                  className={`inline-flex items-center gap-1.5 px-4 py-2 text-xs font-semibold rounded-lg transition-colors ${
                    copied
                      ? 'bg-emerald-600/15 border border-emerald-500/40 text-emerald-700 dark:text-emerald-300'
                      : 'bg-emerald-600 hover:bg-emerald-700 dark:bg-emerald-500 dark:hover:bg-emerald-400 text-white dark:text-[#042117]'
                  }`}
                >
                  {copied ? <Check className="w-3.5 h-3.5" /> : <Copy className="w-3.5 h-3.5" />}
                  <span>{copied ? 'Скопировано' : 'Скопировать краш-репорт'}</span>
                </button>
                <button
                  type="button"
                  onClick={onClose}
                  className="px-4 py-2 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 transition-colors"
                >
                  Закрыть
                </button>
              </div>
            </div>
          </motion.div>
        </div>
      )}
    </AnimatePresence>
  )
}
