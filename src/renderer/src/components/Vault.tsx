import { useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { JavaInfoView,PackView,Settings,PackBackupItem } from '@shared/types'
import { useSaved } from '../utils/useSaved'
import { formatBytes } from '../utils/format'

const button='rounded-lg px-3 py-2 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/20 disabled:opacity-40'
const colors=['#27c996','#64a8ee','#c695ef','#f3c05b','#e98090','#aaaabb','#97c554']
interface Usage {available?:number|null;counts:Record<string,number>;total:number;recoverable:number;shots:string[];java:number[]|null}
export function vault<T>(packKey:string,action:string,data:unknown=null){return invoke<T>('vault',{packKey,action,data})}
export function Vault({packs,settings,java,onUpdate}:{packs:PackView[];settings:Settings;java:JavaInfoView[];onUpdate:(p:Partial<Settings>)=>Promise<void>}){
  const installed=packs.filter(p=>p.installedVersion)
  const [selected,choose]=useState(installed[0]?.key??'')
  const [sizes,record]=useState<Record<string,Usage>>({})
  const [backups,list]=useState<PackBackupItem[]>([])
  const [keep,limit]=useSaved<number>('vault.keep',5)
  const [note,say]=useState('')
  const [busy,working]=useState(false)
  const [shot,open]=useState('')
  const [page,show]=useState(0)
  const [images,display]=useState<Record<string,string>>({})
  const key=installed.some(p=>p.key===selected)?selected:installed[0]?.key??''
  async function run(fn:()=>Promise<void>){
    if(busy)return
    working(true);say('')
    try{await fn()}catch(error){say(String(error))}finally{working(false)}
  }
  async function check(key:string){
    const value=await vault<Usage>(key,'scan')
    record(prev=>({...prev,[key]:value}))
    const files=await window.abi.listPackContent(key)
    if(files.ok)list(files.value.backups.slice().sort((a,b)=>b.modifiedAt.localeCompare(a.modifiedAt)))
    else throw files.error.message
  }
  async function gallery(start:number){
    const group=usage.shots.slice(start,start+4)
    const next:Record<string,string>={}
    for(const n of group) next[n]=await vault<string>(key,'shot',n)
    show(start);display(next)
  }
  const usage=sizes[key]
  const old=backups.slice(keep)
  const free=old.reduce((sum,b)=>sum+b.sizeBytes,0)
  const paths=[settings.javaPath,...Object.values(settings.packOverrides).map(p=>p.javaPath)]
  const unused=usage?.java?java.filter(j=>j.managed&&!usage.java!.includes(j.majorVersion)&&!paths.includes(j.path)):[]
  return <section className="space-y-3 rounded-xl border border-slate-500/25 bg-white p-4 text-xs text-slate-600 dark:bg-[#0e1521] dark:text-slate-300">
    <strong className="text-sm">Хранилище и снимки экрана</strong>
    <div className="flex flex-wrap gap-2">{installed.map(p=><button key={p.key} className={button+' aria-pressed:ring-1 aria-pressed:ring-emerald-500'} disabled={busy} aria-pressed={p.key===key} onClick={()=>void run(async()=>{choose(p.key);list([]);display({});open('');await check(p.key)})}>{p.name} · {sizes[p.key]?formatBytes(sizes[p.key].total):'Оценить'}</button>)}</div>
    {usage&&<>
      <p>Папка сборки · {formatBytes(usage.total)}{usage.available!=null&&' · на диске свободно '+formatBytes(usage.available)} · можно освободить {formatBytes(free+usage.recoverable)}</p>
      <div className="flex h-2 overflow-hidden rounded-full bg-slate-500/10">{Object.entries(usage.counts).map(([name,size],i)=><span key={name} title={name} style={{width:(100*size/Math.max(1,usage.total))+'%',background:colors[i%colors.length]}}/>)}</div>
      <div className="flex flex-wrap gap-x-4 gap-y-2">{Object.entries(usage.counts).map(([name,size],i)=><span key={name}><span style={{color:colors[i%colors.length]}}>●</span> {name} · {formatBytes(size)}</span>)}</div>
      {!!unused.length&&<p>Java вне требований установленных манифестов · {unused.map(j=>j.version).join(', ')}. Другие программы могут использовать эти версии.</p>}
      <div className="flex flex-wrap items-center gap-2">
        <button className={button} disabled={busy||!usage.recoverable} onClick={()=>void run(async()=>{
          if(!window.confirm('Удалить кеш обновлений старше 30 дней? Незавершённые старые загрузки потребуется скачать заново.'))return
          await vault(key,'clean',usage.recoverable);await check(key);say('Кеш очищен')
        })}>Очистить кеш · {formatBytes(usage.recoverable)}</button>
        <label>Хранить копий <select className="rounded bg-slate-100 p-2 dark:bg-slate-800" value={keep} disabled={busy} onChange={e=>limit(+e.target.value)}>{[1,3,5,10,20,50].map(n=><option key={n}>{n}</option>)}</select></label>
        <button className={button} disabled={busy||!old.length} onClick={()=>void run(async()=>{
          if(!window.confirm('Безвозвратно удалить '+old.length+' старых копий, включая ручные?\n'+old.map(b=>b.name).join('\n')))return
          try{for(const b of old){const r=await window.abi.deletePackBackup(key,b.name);if(!r.ok)throw r.error.message}}
          finally{await check(key)}
        })}>Удалить лишние · {formatBytes(free)}</button>
      </div>
      {!!usage.shots.length&&<div className="space-y-2">
        <button className={button} disabled={busy} onClick={()=>void run(()=>gallery(0))}>Галерея · {usage.shots.length}</button>
        {Object.keys(images).length>0&&<><button className={button} disabled={busy||page===0} onClick={()=>void run(()=>gallery(page-4))}>Назад</button>
        <button className={button} disabled={busy||page+4>=usage.shots.length} onClick={()=>void run(()=>gallery(page+4))}>Далее</button>
        <div className="grid grid-cols-2 gap-2">{Object.entries(images).map(([n,url])=><button key={n} onClick={()=>open(n)}><img className="aspect-video w-full rounded-lg object-cover" alt={n} src={url}/><span className="block truncate">{n}</span></button>)}</div>
        {shot&&<button className="fixed inset-0 z-50 flex items-center justify-center bg-black/90 p-8" aria-label="Закрыть снимок" onClick={()=>open('')}><img className="max-h-full max-w-full" src={images[shot]} alt={shot}/></button>}</>}
      </div>}
    </>}
    <details><summary className="cursor-pointer">Перенести библиотеку на другой диск</summary>
      <p className="my-2">Закройте игру. Скопируем все сборки, общие файлы и Java с проверкой SHA-256 в пустую папку. Исходная папка останется на диске. Пути к вручную выбранной Java проверьте отдельно.</p>
      <button className={button} disabled={busy||!installed.length} onClick={()=>void run(async()=>{
        const result=await window.abi.pickDirectory(settings.installDir)
        if(!result.ok)throw result.error.message
        if(!result.value||!window.confirm('Скопировать библиотеку в '+result.value+' и переключить папку игр?'))return
        const bytes=await vault<number>(key,'copy',result.value)
        await onUpdate({installDir:result.value})
        record({});list([]);say('Проверено '+formatBytes(bytes)+'. Проверьте путь в настройках папки игр.')
      })}>Выбрать папку</button>
    </details>
    {(note||busy)&&<p role="status">{busy?'Проверяем файлы. Не закрывайте лаунчер…':note}</p>}
  </section>
}