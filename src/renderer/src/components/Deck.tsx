import { useEffect, useState } from 'react'

type Field=HTMLInputElement|HTMLTextAreaElement
const key='abi-deck'
const event='abi-deck-change'
function enabled(){return localStorage.getItem(key)!=='off'}

export function DeckSettings(){
  const [active,setActive]=useState(enabled)
  return <label className="flex items-start gap-3 text-sm">
    <input className="mt-1 accent-emerald-500" type="checkbox" checked={active} onChange={e=>{
      const value=e.target.checked
      localStorage.setItem(key,value?'on':'off')
      setActive(value)
      window.dispatchEvent(new Event(event))
    }}/>
    <span>Управление геймпадом
      <small className="block text-slate-500 dark:text-slate-400">Крестовина или левый стик — выбор, A — нажать, B — назад, X — клавиатура в поле ввода. В Steam Input выберите раскладку геймпада.</small>
    </span>
  </label>
}

function controls(){
  const dialogs=Array.from(document.querySelectorAll<HTMLElement>('[role=dialog],dialog[open]')).filter(e=>e.getClientRects().length)
  const root=document.querySelector<HTMLElement>('.abi-keys')??dialogs.at(-1)??document
  return Array.from(root.querySelectorAll<HTMLElement>('button,a[href],input,select,textarea,[tabindex="0"]'))
    .filter(e=>!e.matches(':disabled,[aria-disabled=true]')&&!e.closest('[inert],[aria-hidden=true]')&&e.offsetWidth&&e.offsetHeight&&getComputedStyle(e).visibility==='visible')
}
function field(el:Element|null):el is Field {
  return (el instanceof HTMLTextAreaElement || (el instanceof HTMLInputElement && ['text','search','password','url','email','tel'].includes(el.type)))&&!el.readOnly
}

function navigate(dx:number,dy:number){
  const items=controls()
  const el=document.activeElement
  if(!(el instanceof HTMLElement)||!items.includes(el)){items[0]?.focus();return}
  if(el instanceof HTMLSelectElement && dx){
    el.selectedIndex=Math.min(el.options.length-1,Math.max(0,el.selectedIndex+dx))
    el.dispatchEvent(new Event('change',{bubbles:true}))
    return
  }
  if(el instanceof HTMLInputElement&&el.type==='range'&&dx){
    if(dx>0)el.stepUp();else el.stepDown()
    el.dispatchEvent(new Event('input',{bubbles:true}));return
  }
  const a=el.getBoundingClientRect()
  let best:HTMLElement|undefined, score=Infinity
  for(const item of items){
    const b=item.getBoundingClientRect()
    const x=(b.left+b.right-a.left-a.right)/2,y=(b.top+b.bottom-a.top-a.bottom)/2
    const forward=x*dx+y*dy, cross=Math.abs(dx*y-dy*x)
    const cost=forward+cross*2
    if(forward>3 && cost<score){score=cost;best=item}
  }
  best?.focus({preventScroll:true})
  best?.scrollIntoView({block:'nearest',inline:'nearest'})
}

export function Deck(){
  const [target,setTarget]=useState<Field|null>(null)
  const [ru,setRu]=useState(false)
  const [upper,setUpper]=useState(false)
  useEffect(()=>{
    let active=enabled(),previous='',next=0
    const settings=()=>{active=enabled();if(!active)setTarget(null)}
    const close=()=>{setTarget(null);target?.focus()}
    const esc=(e:KeyboardEvent)=>{if(target&&e.key==='Escape'){e.stopPropagation();close()}}
    if(target)controls()[0]?.focus()
    const timer=setInterval(()=>{
      if(target&&!target.isConnected){setTarget(null);return}
      if(!active||!document.hasFocus()||!navigator.getGamepads){previous='';return}
      const pad=Array.from(navigator.getGamepads()).find(p=>p?.connected && p.mapping==='standard')
      if(!pad){previous='';return}
      const down=(i:number)=>pad.buttons[i]?.pressed
      const x=pad.axes[0],y=pad.axes[1]
      const action=down(0)?'a':down(1)?'b':down(2)?'x':down(12)||y<-.6?'up':down(13)||y>.6?'down':down(14)||x<-.6?'left':down(15)||x>.6?'right':''
      const now=performance.now()
      if(!action){previous='';return}
      if(action===previous&&(action.length===1||now<next))return
      next=now+(action===previous?130:380);previous=action
      const current=document.activeElement
      if(action==='b'){
        if(target)close()
        else document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))
      }else if(action==='a'||action==='x'){
        if(field(current)&&!target)setTarget(current)
        else if(action==='a'&&current instanceof HTMLElement&&controls().includes(current))current.click()
        else controls()[0]?.focus()
      }else navigate(action==='left'?-1:action==='right'?1:0,action==='up'?-1:action==='down'?1:0)
    },60)
    window.addEventListener(event,settings)
    window.addEventListener('keydown',esc,true)
    return ()=>{clearInterval(timer);window.removeEventListener(event,settings);window.removeEventListener('keydown',esc,true)}
  },[target])
  if(!target)return null
  const rows=['1234567890-=',...(ru?['йцукенгшщзхъ','фывапролджэ','ячсмитьбюё']:['qwertyuiop','asdfghjkl','zxcvbnm']),"@._+!?#$%&*/"]
  function insert(value:string){
    if(!target)return
    const pos=target.selectionStart??target.value.length,end=target.selectionEnd??pos
    const from=value||end!==pos?pos:Math.max(0,pos-1)
    const updated=target.value.slice(0,from)+value+target.value.slice(end)
    if(target.maxLength>=0&&updated.length>target.maxLength)return
    const proto=target instanceof HTMLInputElement?HTMLInputElement.prototype:HTMLTextAreaElement.prototype
    Object.getOwnPropertyDescriptor(proto,'value')?.set?.call(target,updated)
    if(target.selectionStart!==null)target.setSelectionRange(from+value.length,from+value.length)
    target.dispatchEvent(new Event('input',{bubbles:true}))
  }
  return <div className="abi-keys" role="dialog" aria-label="Экранная клавиатура">
    {rows.map(row=><div key={row}>{Array.from(upper?row.toUpperCase():row).map(k=><button key={k} onClick={()=>insert(k)}>{k}</button>)}</div>)}
    <div><button onClick={()=>setRu(!ru)}>{ru?'EN':'РУ'}</button><button aria-pressed={upper} onClick={()=>setUpper(!upper)}>Shift</button>
    <button onClick={()=>insert(' ')}>Пробел</button><button onClick={()=>insert('')}>⌫</button>
    <button onClick={()=>{setTarget(null);target.focus()}}>Готово</button></div>
  </div>
}
