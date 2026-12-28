import type {PackOverride,PackView} from '@shared/types'
export function Performance({pack,ram,current,save}:{pack:PackView;ram:number;current?:PackOverride;save:(data:PackOverride)=>Promise<void>}){
  const recommended=pack.recommendedMemoryMb||6144
  const cap=Math.max(1024,Math.floor(ram*0.75/512)*512)
  const plans=[
    ['Авто',null,null],['Экономичный',Math.max(3072,pack.minMemoryMb??4096),1280],
    ['Баланс',recommended,1600],['Производительность',Math.max(8192,recommended),1920],['Steam Deck',Math.max(6144,recommended),1280]
  ] as const
  return <section className="rounded-xl border border-emerald-500/25 bg-emerald-500/5 p-4 text-xs text-slate-600 dark:text-slate-300">
    <strong className="text-sm">Профиль производительности</strong>
    <p className="my-2">Применяется к этой сборке. Меняет память, разрешение и профиль JVM. Java и дополнительные аргументы сохраняются.</p>
    <div className="flex flex-wrap gap-2">{plans.map(([name,m,w])=>{
      const memory=m?Math.min(m,cap):null
      const size=w?{width:w,height:name==='Steam Deck'?800:w*9/16,fullscreen:name==='Steam Deck'}:null
      const jvmPreset=m?'standard':null
      const selected=(current?.memoryMb??null)===memory&&(current?.jvmPreset??null)===jvmPreset&&(current?.resolution?.width??null)===(size?.width??null)&&(current?.resolution?.fullscreen??false)===(size?.fullscreen??false)
      return <button key={name} aria-pressed={selected} className="rounded-lg border border-slate-500/30 p-2 text-left hover:border-emerald-500 aria-pressed:bg-emerald-400 aria-pressed:text-slate-950" onClick={()=>void save({memoryMb:memory,resolution:size,jvmPreset})}>{name}<small className="block mt-1">{size?memory+' МБ · '+size.width+'×'+size.height:'Общие параметры'}</small></button>
    })}</div>
    <label className="mt-3 flex flex-wrap items-center gap-2">Своё разрешение
      <select className="rounded bg-white p-2 dark:bg-slate-800" value={current?.resolution?current.resolution.width+'x'+current.resolution.height:''}
        onChange={e=>{const [width,height]=e.target.value.split('x').map(Number);void save({resolution:width?{width,height,fullscreen:current?.resolution?.fullscreen??false}:null})}}>
        <option value="">Общее</option>{['1280x720','1280x800','1600x900','1920x1080','2560x1440','3840x2160'].map(s=><option key={s}>{s}</option>)}
      </select>
      {current?.resolution&&<label><input type="checkbox" checked={current.resolution.fullscreen} onChange={e=>void save({resolution:{...current.resolution!,fullscreen:e.target.checked}})}/> На весь экран</label>}
    </label>
  </section>
}