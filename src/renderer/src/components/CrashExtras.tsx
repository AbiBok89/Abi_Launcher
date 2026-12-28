import { useState } from 'react'
import type { SmartCrashReport } from '@shared/types'
import { formatBytes } from '../utils/format'
import { vault } from './Vault'

interface Delta { changed:string[]; gone:string[] }
interface FilePreview {name:string; size:number; text:string}
const button='rounded-lg px-3 py-2 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/20 disabled:opacity-40'

export function CrashExtras({report}:{report:SmartCrashReport}){
  const [busy,working]=useState(false)
  const [note,say]=useState('')
  const [files,list]=useState<FilePreview[]>([])
  const [delta,show]=useState<Delta|null>(null)
  const [matches,suggest]=useState<string[]>([])
  const key=report.packKey
  async function inspect(archive:boolean){
    if(busy)return
    working(true);say('')
    try{
      if(archive){
        list(await vault<FilePreview[]>(key,'preview'))
        return
      }
      const changes=await vault<Delta|null>(key,'changes')
      show(changes)
      if(!changes)say('Ещё нет снимка модов. Он появится после обычного выхода из игры с кодом 0.')
      const result=await window.abi.listPackContent(key)
      if(!result.ok)throw result.error.message
      const log=(report.excerpt||report.fullReportText.slice(0,16000)).toLowerCase()
      const mentions=new Set(log.split(/[^a-z0-9_-]+/))
      suggest(result.value.addons.filter(m=>m.category==='mod'&&m.enabled&&(
        log.includes(m.fileName.toLowerCase())||m.modId&&m.modId.length>2&&mentions.has(m.modId.toLowerCase())
      )).sort((a,b)=>Number(changes?.changed.includes(b.fileName)??false)-Number(changes?.changed.includes(a.fileName)??false))
        .slice(0,8).map(m=>m.fileName+(changes?.changed.includes(m.fileName)?' · изменён':'')))
    }catch(e){say(String(e))}finally{working(false)}
  }
  return <section className="space-y-2 text-xs">
    <div className="flex flex-wrap gap-2">
      <button disabled={busy} className={button} onClick={()=>void inspect(false)}>Что изменилось после успешного запуска?</button>
      <button disabled={busy} className={button} onClick={()=>files.length?list([]):void inspect(true)}>{files.length?'Скрыть архив':'Проверить содержимое архива'}</button>
    </div>
    {(note||busy)&&<p role="status">{busy?'Проверяем файлы…':note}</p>}
    {!!matches.length&&<div className="break-all"><strong>Моды из фрагмента журнала</strong><p>Упоминание само по себе не доказывает причину сбоя. Проверьте изменения и зависимости.</p>{matches.map(name=><p key={name}>{name}</p>)}</div>}
    {delta&&<details className="break-all max-h-40 overflow-auto"><summary className="cursor-pointer">Изменено или добавлено · {delta.changed.length} / удалено или отключено · {delta.gone.length}</summary>
      <p>Сравнение по имени, размеру и дате изменения файла.</p>
      {delta.changed.map(n=><p key={n}>+ {n}</p>)}{delta.gone.map(n=><p key={n}>− {n}</p>)}</details>}
    {!!files.length&&<div className="space-y-1">
      <p>Это локальный просмотр. Журналы могут содержать личные данные. При сохранении архив собирается заново, проверьте его перед отправкой.</p>
      {files.map(f=><details key={f.name}><summary className="cursor-pointer break-all">{f.name} · {formatBytes(f.size)}{f.size>2097152?' · начало файла':''}</summary>
        <pre className="select-text whitespace-pre-wrap break-all max-h-56 overflow-auto bg-slate-500/10 p-2 text-[11px]">{f.text}</pre></details>)}
    </div>}
  </section>
}
