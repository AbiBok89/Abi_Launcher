import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
type ChannelState = { choices: Record<string,string>, signed: boolean, updates: boolean }
export function Channels(){
 const [repo,setRepo]=useState(''), [channel,setChannel]=useState('stable'), [code,setCode]=useState('')
 const [settings,setSettings]=useState<ChannelState>(),[message,setMessage]=useState(''),[busy,setBusy]=useState(false)
 useEffect(()=>{void invoke<ChannelState>('distribution_settings',{change:null}).then(setSettings).catch(()=>setMessage('Каналы доступны в приложении'))},[])
 async function save(){
  setBusy(true)
  try{setSettings(await invoke<ChannelState>('distribution_settings',{change:{repo,channel,code}}));setCode('');setMessage('Перезапустите лаунчер для смены канала.')}
  catch(e){setMessage(String(e))}finally{setBusy(false)}
 }
 const input='min-w-0 rounded-lg border border-slate-400/30 bg-transparent px-3 py-2 dark:bg-slate-900'
 return <section className="space-y-3 rounded-xl border border-emerald-500/25 p-4 text-xs">
  <h3 className="text-sm font-bold">Каналы обновлений</h3>
  <p>По умолчанию используется Stable. Тестовые сборки устанавливаются отдельно. Код для доступа выдаёт автор сборки.</p>
  {settings && Object.entries(settings.choices).map(([key,c])=><button type="button" className="block text-emerald-500" key={key} onClick={()=>{setRepo(key);setChannel('stable')}}>{key} · {c} → перейти на Stable</button>)}
  <div className="flex flex-wrap gap-2">
  <input className={input} value={repo} aria-label="Репозиторий сборки" placeholder="Владелец/репозиторий" onChange={e=>setRepo(e.target.value)}/>
  <select className={input} aria-label="Канал обновлений" value={channel} onChange={e=>setChannel(e.target.value)}><option value="stable">Stable</option><option value="beta">Beta</option><option value="development">Development</option></select>
  {channel!=='stable'&&<input className={input} placeholder="Код приглашения" type="password" autoComplete="off" value={code} onChange={e=>setCode(e.target.value)}/>}
  <button type="button" className="rounded-lg bg-emerald-400 px-4 py-2 font-semibold text-slate-950 disabled:opacity-50" onClick={save} disabled={!repo.trim()||busy||!settings}>Сохранить</button></div>
  {message&&<div role="status">{message}</div>}
  {settings&&<p className="opacity-75">Проверка официальных сборок — {settings.signed?'Ed25519 + SHA-256':'SHA-256'}. Обновления лаунчера — {settings.updates?'Ed25519 + SHA-256':'SHA-256'}.</p>}
 </section>
}