import { useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type {PackView,PackAddonItem} from '@shared/types'
import { useSaved } from '../utils/useSaved'
import { formatBytes } from '../utils/format'

interface Hit {project_id:string;title:string;description:string;icon_url?:string;author?:string;version?:string}
interface Row {name:string;version:string;size:number;old?:string;sha:string}
const button='rounded-lg px-3 py-2 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/20 disabled:opacity-40'
export function Workshop({pack,items,refresh,blocked}:{pack:PackView;items:PackAddonItem[];refresh:()=>Promise<void>;blocked:boolean}){
  const [query,search]=useState('')
  const [hits,show]=useState<Hit[]>([])
  const [note,say]=useState('')
  const [working,start]=useState(false)
  const [plan,preview]=useState<{project:string;version?:string;plan:Row[]}|null>(null)
  const [label,setLabel]=useState('')
  const [sets,store]=useSaved<Record<string,string[]>>('sets.'+pack.key,{})
  type Session={original:string[];candidates:string[];tested:string[];stage:number}
  const [session,step]=useSaved<Session[]>('diagnose.'+pack.key,[])
  const current=session[0]
  const mods=items.filter(m=>m.category==='mod'&&m.source==='user')
  const call=<T,>(action:string,data:unknown)=>invoke<T>('workshop',{action,data,packKey:pack.key})
  const busy=working||blocked
  async function run(fn:()=>Promise<unknown>){
    if(busy)return
    start(true);say('')
    try{await fn()}catch(e){say(String(e))}finally{start(false)}
  }
  const enabled=mods.filter(m=>m.enabled).map(m=>m.fileName)
  const unchanged=current&&enabled.length===current.tested.length&&enabled.every(n=>current.tested.includes(n))
  async function next(crashed?:boolean){
    const original=current?.original??enabled
    const candidates=current?current.candidates.filter(n=>current.tested.includes(n)===crashed):original
    const tested=candidates.slice(0,Math.ceil(candidates.length/2))
    const entry={original,candidates,tested,stage:(current?.stage??0)+1}
    if(candidates.length===1){step([entry]);return}
    if(!current)step([{...entry,stage:0,tested:original}])
    if(await apply(tested))step([entry])
    else if(!current)step([])
  }
  async function apply(names:string[]){
    if(names.some(name=>!mods.some(m=>m.fileName.replace(/\.disabled$/i,'')===name)))throw 'Состав модов изменился. Верните недостающие файлы для восстановления набора.'
    const changed=mods.filter(m=>m.enabled!==names.includes(m.fileName.replace(/\.disabled$/i,'')))
    if(!changed.length){say('Набор уже применён');return true}
    if(!window.confirm('Включение и отключение затронет '+changed.length+' пользовательских модов. Продолжить?'))return
    const applied:string[]=[]
    try {
      for(const m of changed){
        const res=await window.abi.togglePackAddon(pack.key,'mod',m.fileName)
        if(!res.ok)throw res.error.message
        applied.push(m.enabled?m.fileName+'.disabled':m.fileName.replace(/\.disabled$/i,''))
      }
      say('Набор применён. Проверьте предупреждения о зависимостях.')
      return true
    }catch(error){
      for(const name of applied.reverse())await window.abi.togglePackAddon(pack.key,'mod',name)
      throw error
    }finally{await refresh()}
  }
  async function find(mode:string){
    preview(null);show([])
    const result=await call<Hit[]>(mode,query)
    if(!result.length)say(mode==='search'?'Совместимых модов не найдено':'Для распознанных пользовательских модов обновлений нет')
    show(result)
  }
  return <section className="space-y-2 text-xs text-slate-600 dark:text-slate-300">
    <details className="rounded-xl border border-emerald-500/25 p-3">
      <summary className="cursor-pointer font-semibold text-emerald-600 dark:text-emerald-300">Modrinth · {pack.minecraft} · {pack.loader.type}</summary>
      <p className="my-3">Поиск по версии установленной сборки. Для подбора зависимостей и обновлений Modrinth получит SHA-512 активных JAR. Не все моды есть в каталоге.</p>
      <form className="flex flex-wrap gap-2" onSubmit={e=>{e.preventDefault();void run(()=>find('search'))}}>
        <input className="rounded-lg flex-1 p-2 bg-slate-500/10" placeholder="Например, Jade" value={query} onChange={e=>search(e.target.value)}/>
        <button className={button} disabled={busy||!query.trim()}>Найти</button>
        <button type="button" className={button} disabled={busy} onClick={()=>void run(()=>find('updates'))}>Проверить обновления</button>
      </form>
      {plan?<div className="mt-3 space-y-2 rounded-lg bg-slate-500/10 p-3"><strong>Установка и обязательные зависимости</strong>
        {plan.plan.map(r=><p key={r.sha} className="break-all">{r.old&&r.old+' → '}{r.name} · {formatBytes(r.size)}</p>)}
        <p>Устанавливайте только доверенные моды. Прежняя версия будет отключена. Проверьте предупреждения после установки.</p>
        <button disabled={busy} className={button} onClick={()=>void run(async()=>{await call('install',plan);preview(null);show([]);await refresh();say('Моды установлены')})}>Установить · {formatBytes(plan.plan.reduce((n,r)=>n+r.size,0))}</button>
        <button className="px-3" disabled={busy} onClick={()=>preview(null)}>Назад</button></div>:
        <div className="max-h-64 overflow-auto divide-y divide-slate-500/20">{hits.map(h=><div key={h.project_id} className="flex items-center gap-3 py-3">
          {h.icon_url?.startsWith('https://cdn.modrinth.com/')&&<img loading="lazy" referrerPolicy="no-referrer" className="h-10 w-10 rounded-lg" src={h.icon_url} alt=""/>}
          <div className="min-w-0 flex-1"><strong className="break-all">{h.title}</strong> {h.author}<p className="line-clamp-2">{h.description}</p></div>
          <button disabled={busy} className={button} onClick={()=>void run(async()=>{const request={project:h.project_id,version:h.version}; const rows=await call<Row[]>('plan',request); if(rows.length)preview({...request,plan:rows});else say('Этот мод уже установлен')})}>Проверить</button>
        </div>)}</div>}
    </details>
    <details className="rounded-xl border border-slate-500/25 p-3"><summary className="cursor-pointer font-semibold">Наборы пользовательских модов · {Object.keys(sets).length}</summary>
      <p className="py-2">Сохраняются имена включённых файлов. Базовые моды остаются без изменений.</p>
      <input maxLength={45} value={label} onChange={e=>setLabel(e.target.value)} placeholder="Название набора" className="mr-2 rounded-lg p-2 bg-slate-500/10"/>
      <button className={button} disabled={busy||!label.trim()||label.trim() in sets} onClick={()=>{store({...sets,[label.trim()]:mods.filter(m=>m.enabled).map(m=>m.fileName)});setLabel('')}}>Сохранить текущий</button>
      {Object.entries(sets).map(([name,files])=><div key={name} className="flex items-center gap-3 pt-2"><span className="flex-1">{name} · {files.length}</span>
        <button className={button} disabled={busy} onClick={()=>void run(()=>apply(files))}>Применить</button>
        <button onClick={()=>{const copy={...sets};delete copy[name];store(copy)}}>Забыть</button></div>)}
    </details>
    <details className="rounded-xl border border-slate-500/25 p-3" open={!!current}>
      <summary className="cursor-pointer font-semibold">Поиск конфликтующего мода</summary>
      <p className="my-2">Проверяем половину активных пользовательских модов за один шаг. Запускайте игру до меню, не открывайте миры. Ошибки зависимостей или сочетание нескольких модов могут исказить результат.</p>
      {!current?<button className={button} disabled={busy||enabled.length<2} onClick={()=>void run(()=>next())}>Начать · нужно от двух модов</button>:<>
        <p>Шаг {current.stage} · кандидатов {current.candidates.length}</p>
        {current.candidates.length===1?<p className="my-2 break-all">Проверьте мод и его зависимости · {current.candidates[0]}</p>:
          unchanged&&current.stage>0?<><p className="my-2">Включено {current.tested.length}. После проверки закройте игру и укажите результат.</p>
            <button disabled={busy} className={button} onClick={()=>void run(()=>next(true))}>Тот же сбой</button>
            <button disabled={busy} className={button} onClick={()=>void run(()=>next(false))}>Меню открылось</button></>:<p>Набор был изменён. Верните исходное состояние перед повторной проверкой.</p>}
        <button disabled={busy} className={button} onClick={()=>void run(async()=>{if(await apply(current.original))step([])})}>Вернуть исходный набор</button>
        <button className="p-2" disabled={busy} onClick={()=>{if(window.confirm('Завершить проверку без восстановления исходных модов?'))step([])}}>Оставить как есть</button>
      </>}
    </details>
    {(note||working)&&<p role="status">{working?'Проверяем файлы…':note}</p>}
  </section>
}