import { useState } from 'react'

export function useSaved<T>(key:string, fallback:T):[T,(value:T)=>void] {
  const [value,setValue]=useState<T>(()=>{
    try {
      const saved=JSON.parse(localStorage.getItem(key)??'null')
      return saved!=null&&typeof saved===typeof fallback&&Array.isArray(saved)===Array.isArray(fallback)?saved:fallback
    }catch{return fallback}
  })
  return [value,next=>{setValue(next);try{localStorage.setItem(key,JSON.stringify(next))}catch{}}]
}
