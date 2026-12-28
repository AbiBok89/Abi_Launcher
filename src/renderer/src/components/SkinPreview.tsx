import { useEffect, useRef, useState } from 'react'
import type { SkinViewer } from 'skinview3d'

export function SkinPreview() {
  const canvas = useRef<HTMLCanvasElement>(null)
  const [message,setMessage] = useState('Загружаем скин…')
  useEffect(()=>{
    let disposed=false
    let viewer:SkinViewer|undefined
    const load=async()=>{
      const [lib,data]=await Promise.all([import('skinview3d'),window.abi.appearance?.()])
      if(disposed||!canvas.current)return
      if(!data?.ok){setMessage(data?.error.message || 'Нет данных о скине');return}
      viewer=new lib.SkinViewer({canvas:canvas.current,width:240,height:208})
      await viewer.loadSkin(data.value.skin,{model:data.value.slim?'slim':'default'})
      if(disposed)return
      if(data.value.cape)await viewer.loadCape(data.value.cape)
      if(disposed)return
      viewer.autoRotate=!window.matchMedia('(prefers-reduced-motion: reduce)').matches
      viewer.autoRotateSpeed=0.55
      setMessage('Потяните мышью, чтобы повернуть')
    }
    void load().catch(()=>{if(!disposed)setMessage('Не удалось показать 3D-модель')})
    return ()=>{disposed=true;viewer?.dispose()}
  },[])
  return <div className="text-center rounded-lg bg-emerald-500/5 py-2">
    <canvas className="mx-auto max-w-full" ref={canvas} aria-label="Скин и плащ игрока" />
    <p role="status" className="text-[11px] opacity-80">{message}</p>
  </div>
}
