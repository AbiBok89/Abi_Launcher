import {describe,it,expect} from 'vitest'
import { JobQueue, restorable, type Job } from '../src/renderer/src/utils/jobs'

describe('restartable queue',()=>{
  it('only restores valid file operations once, never auto-starts Minecraft',()=>{
    expect(restorable([null,{packKey:'a',kind:'play'},{packKey:'b',kind:'install',joinServer:true},{packKey:'b',kind:'repair'},{packKey:'c',kind:'bad'}])).toEqual([{packKey:'b',kind:'install'}])
  })
  it('persists priority and cancellation including a running operation',async()=>{
    let saved:Job[]=[]
    const queue=new JobQueue(()=>{},items=>{saved=items})
    const start=(packKey:string)=>queue.run({packKey,kind:'check'},async()=>({ok:true as const,value:1}))
    const a=start('one'),b=start('two'),c=start('three')
    queue.promote(3)
    expect(saved.map(i=>i.packKey)).toEqual(['one','three','two'])
    queue.cancel(2)
    expect(saved.map(i=>i.packKey)).toEqual(['one','three'])
    expect((await b).ok).toBe(false)
    await Promise.all([a,c])
    expect(saved).toEqual([])
  })
})
