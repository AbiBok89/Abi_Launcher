import { useEffect, useMemo, useRef, useState } from 'react'
import { ArrowRight, Download, HardDrive, Search, ShieldCheck, X } from 'lucide-react'
import type { UpdatePreview } from '@shared/types'
import { formatBytes, formatDateRu } from '../utils/format'

function category(path: string) {
  switch (path.split('/')[0].toLowerCase()) {
    case 'mods': return 'Моды'
    case 'kubejs': case 'scripts': return 'Скрипты и рецепты'
    case 'config': case 'defaultconfigs': return 'Настройки'
    case 'resourcepacks': return 'Ресурс-паки'
    case 'shaderpacks': return 'Шейдеры'
    default: return 'Прочее'
  }
}

export function UpdatePreviewDialog({ plan }: { plan: UpdatePreview }) {
  const dialog = useRef<HTMLDialogElement>(null)
  const [query, setQuery] = useState('')
  const [filter, setFilter] = useState('Все файлы')
  const [pending, setPending] = useState(false)
  const [error, setError] = useState('')
  useEffect(() => {
    const element = dialog.current!
    element.showModal()
    return () => element.close()
  }, [])

  const backups = useMemo(() => new Set(plan.backups), [plan.backups])
  const groups = useMemo(() => [
    { label: 'Добавить', paths: plan.added, color: 'text-emerald-300' },
    { label: 'Обновить', paths: plan.replaced, color: 'text-sky-300' },
    { label: 'Удалить', paths: plan.removed, color: 'text-rose-300' },
    { label: 'Оставить свои', paths: plan.kept, color: 'text-amber-200' }
  ], [plan])
  const visible = useMemo(() => groups.map(group => ({
    ...group,
    paths: group.paths.filter(path => (filter === 'Все файлы' || category(path) === filter) &&
      path.toLowerCase().includes(query.trim().toLowerCase()))
  })).filter(group => group.paths.length), [groups, query, filter])

  async function respond(approved: boolean) {
    if (pending || !window.abi.confirmUpdate) return
    setPending(true)
    const result = await window.abi.confirmUpdate(plan.id, approved)
    if (!result.ok || !result.value) {
      setError(result.ok ? 'План устарел. Повторите проверку.' : result.error.message)
      setPending(false)
    }
  }
  const names=(paths:string[])=>paths.map(p=>/^mods\/(.+?)[-_]([vV]?\d[^/]*?)\.jar$/i.exec(p)).filter(m=>m!==null)
  const old=names(plan.removed)
  const changes=names(plan.added).flatMap(m=>{
    const candidates=old.filter(o=>o[1]===m[1])
    return candidates.length===1?[m[1]+' · '+candidates[0][2]+' → '+m[2]]:[]
  })
  const counts=new Map<string,number>()
  for(const path of [...plan.added,...plan.replaced,...plan.removed])counts.set(category(path),(counts.get(category(path))??0)+1)
  const hasFiles = groups.some(group => group.paths.length)
  return (
    <dialog ref={dialog} aria-labelledby="preview-name" onCancel={e => { e.preventDefault(); void respond(false) }}
      className="m-auto w-[min(610px,94vw)] max-h-[92vh] overflow-hidden rounded-2xl border border-white/10 bg-[#101720] text-slate-100 shadow-2xl backdrop:bg-black/70">
      <div className="flex max-h-[91vh] flex-col text-sm">
        <header className="flex items-start justify-between gap-4 px-6 pb-4 pt-5">
          <div className="min-w-0">
            <div className="text-xs font-semibold text-emerald-300">Обновление сборки</div>
            <h2 id="preview-name" className="mt-1 truncate text-xl font-bold">{plan.name}</h2>
            <div className="mt-1 flex flex-wrap items-center gap-2 text-xs text-slate-400">
              {plan.from} <ArrowRight size={13}/><strong className="text-slate-100">{plan.to}</strong>
              {plan.createdAt && <span>· {formatDateRu(plan.createdAt)}</span>}
            </div>
          </div>
          <button aria-label="Закрыть без обновления" disabled={pending} onClick={() => void respond(false)} className="rounded-lg p-2 hover:bg-white/10"><X size={17}/></button>
        </header>
        <section className="min-h-0 space-y-4 overflow-y-auto px-6 pb-4">
          <div className="grid grid-cols-2 gap-4 rounded-xl bg-black/25 p-4">
            <div><span className="flex items-center gap-2 text-xs text-slate-400"><Download size={14}/>Загрузка до</span>
              <strong className="mt-1 block text-lg">{formatBytes(plan.download)}</strong></div>
            <div><span className="flex items-center gap-2 text-xs text-slate-400"><HardDrive size={14}/>Нужно на диске</span>
              <strong className="mt-1 block text-lg">{formatBytes(plan.required)}</strong></div>
          </div>
          <div className="flex flex-wrap gap-2 text-xs">
            {[...counts].map(([cat,n])=><button key={cat} onClick={()=>setFilter(cat)} className="rounded-lg border border-white/10 px-2 py-1 hover:border-emerald-400">{cat} · {n}</button>)}
            {!!plan.kept.length&&<span className="p-1 text-emerald-300">Останутся без замены · {plan.kept.length}</span>}
          </div>
          {changes.length>0&&<div className="text-xs text-slate-300">Смена версий по именам файлов{changes.slice(0,6).map((text,i)=><div key={i} className="mt-1 break-all font-mono text-emerald-300">{text}</div>)}</div>}
          {!!plan.requiredConfigs?.length&&<details className="text-xs text-amber-300"><summary className="cursor-pointer">Обязательные изменения настроек · {plan.requiredConfigs.length}</summary>{plan.requiredConfigs.map(p=><div key={p}>{p}</div>)}</details>}
          {!!plan.extraMods&&counts.has('Моды')&&<p className="text-xs text-amber-200">Своих модов · {plan.extraMods}. После обновления проверьте совместимость в разделе «Файлы и моды».</p>}
          {hasFiles ? <>
            <div className="flex items-center gap-2">
              <label className="flex min-w-0 flex-1 items-center gap-2 rounded-lg border border-white/15 px-3 focus-within:border-emerald-400">
                <Search size={15} className="shrink-0 text-slate-400"/>
                <input aria-label="Поиск файлов" placeholder="Найти файл" value={query} onChange={e => setQuery(e.target.value)} className="min-w-0 flex-1 bg-transparent py-2 outline-none"/>
              </label>
              <select aria-label="Категория файлов" className="rounded-lg border border-white/15 bg-[#101720] px-2 py-2"
                value={filter} onChange={e => setFilter(e.target.value)}>
                {['Все файлы','Моды','Скрипты и рецепты','Настройки','Ресурс-паки','Шейдеры','Прочее'].map(c => <option key={c}>{c}</option>)}
              </select>
            </div>
            <div className="divide-y divide-white/10">
              {visible.map(group => <details key={group.label} open={query !== '' || filter!=='Все файлы' || undefined}>
                <summary className={'cursor-pointer py-2 font-medium ' + group.color}>{group.label} · {group.paths.length}</summary>
                <ul className="max-h-40 overflow-auto pb-2 font-mono text-xs text-slate-300">
                  {group.paths.map(path => (
                    <li key={path} className="flex items-start justify-between gap-3 py-1">
                      <span className="min-w-0 break-all">{path}</span>
                      {backups.has(path) && (
                        <span className="shrink-0 font-sans text-amber-200">С копией</span>
                      )}
                    </li>
                  ))}
                </ul>
              </details>)}
              {!visible.length && <p className="py-2 text-slate-400">Файлы не найдены</p>}
            </div>
          </> : <p>Файлы совпадают. Обновится информация о версии сборки.</p>}
          <p className="flex items-start gap-2 text-xs leading-relaxed text-slate-400">
            <ShieldCheck size={16} className="shrink-0 text-emerald-300"/>
            {backups.size > 0
              ? `Перед обновлением AbiLauncher сохранит резервные копии отмеченных файлов (${backups.size}).`
              : 'Проверьте список файлов перед обновлением.'}
          </p>
          {error && <p role="alert" className="text-rose-300">{error}</p>}
        </section>
        <footer className="flex justify-end gap-3 border-t border-white/10 px-6 py-4">
          <button disabled={pending} className="rounded-lg px-4 py-2 hover:bg-white/10" onClick={() => void respond(false)}>Отмена</button>
          <button disabled={pending} className="rounded-lg bg-[#34dfaa] px-5 py-2 font-bold text-[#03271e] hover:bg-[#66eec2]" onClick={() => void respond(true)}>Обновить</button>
        </footer>
      </div>
    </dialog>
  )
}
