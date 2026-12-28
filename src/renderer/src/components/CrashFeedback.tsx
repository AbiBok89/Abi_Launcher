import { useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { SmartCrashReport } from '@shared/types'
import { CheckCircle, Send, X } from 'lucide-react'

type Preview = {
  url: string
  nickname?:string
  files?: Record<string,string>
  summary: { pack:string; version:string; launcher:string; category:string; exit:number|null;
    added:number; updated:number; removed:number }
  archive: { minecraft:string; platform:string; loader:string; signals:string[];
    added:string[]; updated:string[]; removed:string[] }
}

export function CrashFeedback({report}:{report: SmartCrashReport}) {
  const dialog=useRef<HTMLDialogElement>(null)
  const [preview,setPreview]=useState<Preview>()
  const [allow,setAllow]=useState(true)
  const [attach,setAttach]=useState(true)
  const [shareName,setShareName]=useState(true)
  const [busy,setBusy]=useState(false)
  const [notice,setNotice]=useState('')
  const [sent,setSent]=useState('')
  const [id,setId]=useState('')
  async function submit(send:boolean){
    if (busy || (send && (!preview || !allow || !id))) return
    setBusy(true)
    setNotice('')
    try {
      const args={packKey:report.packKey,occurredAt:report.occurredAt}
      if(!send){
        const data = await invoke<Preview>('crash_feedback',{...args,confirmation:null})
        setId(previous=>previous || crypto.randomUUID())
        setPreview(data)
      } else {
        const ack = await invoke<{id:string}>('crash_feedback',{...args,
          confirmation:{id,preview,consent:allow,nicknameConsent:shareName && !!preview?.nickname,archiveConsent:attach,logConsent:attach && !!preview?.files}})
        setSent(ack.id)
      }
    } catch (e) {
      setNotice(typeof e==='string'?e:'Не удалось подготовить отчёт. Откройте установленный лаунчер.')
    } finally {setBusy(false)}
  }
  const sending=busy && !!preview
  return <>
    <button type="button" aria-haspopup="dialog"
      className="inline-flex items-center gap-1.5 px-4 py-2 text-xs font-semibold rounded-lg bg-emerald-600 hover:bg-emerald-700 dark:bg-emerald-500 dark:hover:bg-emerald-400 text-white dark:text-[#042117]"
      onClick={()=>{
        dialog.current?.showModal()
        if (!sent && !busy) {setPreview(undefined);void submit(false)}
      }}>
      {sent?<CheckCircle size={15}/>:<Send size={15}/>}
      {sent?'Отчёт принят':'Отправить отчёт'}
    </button>
    <dialog ref={dialog} aria-labelledby="feedback-heading" onCancel={e=>{if(sending)e.preventDefault()}}
      className="m-auto w-[min(30rem,92vw)] max-h-[90vh] overflow-y-auto rounded-2xl border border-slate-300 dark:border-slate-700 bg-white dark:bg-[#0f1724] text-slate-700 dark:text-slate-200 shadow-2xl backdrop:bg-slate-950/75 text-xs">
      <div className="flex items-center justify-between gap-3 px-5 py-4 border-b border-slate-400/20">
        <h3 id="feedback-heading" className="text-base font-bold">{sent?'Отчёт принят':'Отправить отчёт о сбое?'}</h3>
        <button type="button" disabled={sending} className="p-1 rounded hover:bg-slate-400/15" aria-label="Закрыть подтверждение" onClick={()=>dialog.current?.close()}><X size={17}/></button>
      </div>
      <div className="space-y-4 p-5 leading-relaxed">
        {sent ? <div role="status" className="space-y-2">
          <p className="flex items-center gap-2 font-semibold text-emerald-700 dark:text-emerald-300"><CheckCircle size={18}/> Спасибо! Разработчики получили отчёт.</p>
          <p>Если обратитесь в поддержку, укажите номер отчёта.</p>
          <code className="block break-all select-text">{sent}</code>
        </div> : preview ? <>
          <div className="rounded-xl bg-emerald-500/10 px-3 py-2">
            <p className="font-semibold">{report.packName} · {preview.summary.version}</p>
            <p>AbiLauncher {preview.summary.launcher} · Код выхода {preview.summary.exit ?? 'неизвестен'}</p>
          </div>
          <label className="flex gap-3 cursor-pointer items-start">
            <input className="mt-0.5 size-4 shrink-0 accent-emerald-500" type="checkbox" checked={allow} disabled={busy} onChange={e=>setAllow(e.target.checked)}/>
            <span><strong className="block">Разрешаю отправить отчёт разработчикам</strong>Версии сборки и лаунчера, тип ошибки, код выхода и количество изменений модов.</span>
          </label>
          <label className="flex gap-3 cursor-pointer items-start">
            <input className="mt-0.5 size-4 shrink-0 accent-emerald-500" type="checkbox" checked={attach} disabled={busy} onChange={e=>setAttach(e.target.checked)}/>
            <span><strong className="block">{preview.files?'Приложить журналы и диагностику одним ZIP':'Добавить диагностику без журналов'}</strong>
              {preview.files?'Журналы игры и лаунчера, сведения о системе, Java, модах и сбое. Большие журналы могут быть сокращены.':'Архив не удалось подготовить. Доступны сведения о системе, загрузчике и изменениях модов.'}</span>
          </label>
          {preview.nickname && <label className="flex gap-3 cursor-pointer items-start">
            <input className="mt-0.5 size-4 shrink-0 accent-emerald-500" type="checkbox" checked={shareName} disabled={busy} onChange={e=>setShareName(e.target.checked)}/>
            <span><strong className="block">Указать мой ник · {preview.nickname}</strong>Администратор увидит ник в отчёте, в уведомлении Telegram и в приложенном ZIP.</span>
          </label>}
          {attach && preview.files && <div className="space-y-2">
            <p className="text-amber-700 dark:text-amber-300">Проверьте файлы перед отправкой. Фильтр скрывает известные секреты и строки чата, но в журналах могут остаться личные данные.</p>
            <details>
              <summary className="cursor-pointer font-semibold text-emerald-700 dark:text-emerald-300">Проверить файлы ({Object.keys(preview.files).length})</summary>
              {Object.entries(preview.files).map(([name,text])=><details key={name} className="mt-1">
                <summary className="cursor-pointer break-all">{name} · {Math.ceil(new Blob([text]).size/1024)} КБ</summary>
                <pre className="max-h-44 overflow-auto bg-black/10 p-2 rounded-lg text-[11px] select-text">{text}</pre>
              </details>)}
            </details>
          </div>}
          <details>
            <summary className="cursor-pointer font-semibold text-emerald-700 dark:text-emerald-300">Посмотреть данные перед отправкой</summary>
            <p className="my-2 break-all">{preview.url}</p>
            <pre className="max-h-36 overflow-auto bg-black/10 p-2 rounded-lg text-[11px] select-text">{JSON.stringify({id,summary:{...preview.summary,nickname:shareName?preview.nickname:undefined},archive:attach?preview.archive:null},null,2)}</pre>
          </details>
          <p className="text-[11px] opacity-80">Отправка добровольная. Отчёт доступен администраторам 30 дней. При подключении служба видит IP. {!attach && 'Будет отправлена только сводка без файлов.'}</p>
        </> : busy ? <p role="status">Подготовка отчёта…</p> : null}
        {notice&&<p role="alert" className="text-amber-700 dark:text-amber-300">{notice}</p>}
      </div>
      <div className="sticky bottom-0 flex justify-end gap-2 border-t border-slate-400/20 bg-white dark:bg-[#0f1724] px-5 py-3">
        <button type="button" disabled={sending} className="rounded-lg px-4 py-2 border border-slate-400/30" onClick={()=>dialog.current?.close()}>{sent?'Готово':'Отмена'}</button>
        {!sent && preview && <button type="button" disabled={!allow||busy} onClick={()=>void submit(true)}
          className="rounded-lg inline-flex items-center gap-2 bg-emerald-400 text-slate-950 px-4 py-2 font-semibold hover:bg-emerald-300 disabled:opacity-40"><Send size={14}/>{busy?'Отправка…':'Подтвердить отправку'}</button>}
        {!sent && !preview && !busy && notice && <button type="button" className="px-3 py-2" onClick={()=>void submit(false)}>Повторить</button>}
      </div>
    </dialog>
  </>
}
