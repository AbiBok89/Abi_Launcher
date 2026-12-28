import { useEffect, useRef, useState } from 'react'
import { Bell, X } from 'lucide-react'
import type { PackView,SmartCrashReport } from '@shared/types'
import { formatDateTimeRu,formatPlaytimeRu } from '../utils/format'
import { useSaved } from '../utils/useSaved'

interface EventRow {time:string; message:string}
function signal(message:string,crash=false){
  window.dispatchEvent(new CustomEvent('abi-notice',{detail:{time:new Date().toISOString(),message,crash}}))
}
export function reportCrash(r:SmartCrashReport){
  signal(r.packName+' · '+r.diagnosisTitle+' · код '+(r.exitCode??'неизвестен'),true)
}
export function notify(message:string){signal(message)}

export function Activity({packs,version}:{packs:PackView[];version?:string}){
  const [unread,count]=useState(0)
  const [events,setEvents]=useState<EventRow[]>([])
  const [crashes,save]=useSaved<EventRow[]>('recentFails',[])
  const [versions,remember]=useSaved<EventRow[]>('recentLauncher',[])
  const [open,toggle]=useState(false)
  const ref=useRef<HTMLDivElement>(null)
  useEffect(()=>{
    if(version&&versions[0]?.message!==version)remember([{message:version,time:new Date().toISOString()},...versions.slice(0,19)])
  },[version])
  useEffect(()=>{
    const onNotice=(ev:Event)=>{
      const item=(ev as CustomEvent<EventRow&{crash:boolean}>).detail
      setEvents(prev=>[item,...prev.slice(0,39)])
      if(!open)count(prev=>prev+1)
      if(item.crash)save([item,...crashes.slice(0,9)])
    }
    const hide=(ev:MouseEvent)=>{if(!ref.current?.contains(ev.target as Node))toggle(false)}
    const escape=(ev:KeyboardEvent)=>{if(ev.key==='Escape')toggle(false)}
    window.addEventListener('abi-notice',onNotice)
    document.addEventListener('mousedown',hide)
    window.addEventListener('keydown',escape)
    return ()=>{
      window.removeEventListener('abi-notice',onNotice)
      document.removeEventListener('mousedown',hide)
      window.removeEventListener('keydown',escape)
    }
  },[open,crashes])
  const history=(list:EventRow[])=>list.length?list.map((row,i)=><div key={i} className="my-1 border-b border-slate-500/15 py-2 break-words"><span className="block text-[11px] opacity-70">{formatDateTimeRu(row.time)}</span>{row.message}</div>):<p className="py-2 opacity-70">Событий пока нет</p>
  const active=packs.filter(p=>p.playtimeSeconds).sort((a,b)=>(b.playtimeSeconds??0)-(a.playtimeSeconds??0))
  const total=active.reduce((n,p)=>n+(p.playtimeSeconds??0),0)
  return <div ref={ref}>
    <button className="relative p-2 rounded-lg hover:bg-slate-500/10" aria-label="Уведомления и статистика" title="Уведомления и статистика" aria-expanded={open} onClick={()=>{toggle(!open);count(0)}}>
      <Bell size={16}/>{!!unread&&<span className="absolute right-1 top-1 h-2 w-2 rounded-full bg-emerald-500"/>}
    </button>
    {open&&<div className="fixed top-12 right-4 max-h-[78vh] w-96 overflow-auto text-xs border border-slate-500/20 shadow-xl rounded-2xl bg-white dark:bg-[#101823] p-4 space-y-3">
      <div className="flex items-center justify-between"><strong className="text-sm">Уведомления</strong>
        <button aria-label="Закрыть" onClick={()=>toggle(false)}><X size={16}/></button></div>
      <details><summary className="cursor-pointer">Время в игре · {formatPlaytimeRu(total)}</summary>
        {active.map(p=><div key={p.key} className="mt-2">{p.name} · {formatPlaytimeRu(p.playtimeSeconds!)}<progress className="w-full accent-emerald-500" max={total} value={p.playtimeSeconds}/></div>)}</details>
      <details><summary className="cursor-pointer">Последние сбои · {crashes.length} / 10</summary>{history(crashes)}{!!crashes.length&&<button onClick={()=>save([])}>Очистить историю сбоев</button>}</details>
      <details><summary className="cursor-pointer">История версий лаунчера</summary><p className="mt-2 opacity-70">Первый запуск каждой установленной версии на этом устройстве.</p>{history(versions)}</details>
      <div><div className="flex justify-between"><strong>За этот сеанс</strong><button onClick={()=>setEvents([])}>Очистить</button></div>{history(events)}</div>
    </div>}
  </div>
}

export function InterfaceSettings(){
  const [compact,shrink]=useSaved('abi.compact',false)
  const [art,change]=useSaved('abi.art','cover')
  const sync=(c:boolean,a:string)=>{
    const node=document.querySelector<HTMLElement>('.plus-app')
    if(node){node.classList.toggle('is-compact',c);node.dataset.art=a}
  }
  return <div className="flex flex-wrap gap-4 items-center text-sm py-2">
    <label className="flex gap-2"><input type="checkbox" checked={compact} onChange={e=>{shrink(e.target.checked);sync(e.target.checked,art)}}/>Компактный режим</label>
    <label>Фон сборки <select className="rounded-lg bg-slate-100 p-2 dark:bg-slate-800" value={art} onChange={e=>{change(e.target.value);sync(compact,e.target.value)}}>
      <option value="cover">Обложка</option><option value="soft">Размытая обложка</option><option value="green">Изумрудный</option><option value="night">Ночной</option>
    </select></label>
  </div>
}
export function restoreDesign(node:HTMLDivElement|null){
  if(!node)return
  try{
    node.classList.toggle('is-compact',localStorage.getItem('abi.compact')==='true')
    node.dataset.art=JSON.parse(localStorage.getItem('abi.art')??'"cover"')
  }catch{}
}
