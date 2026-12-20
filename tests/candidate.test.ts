import { describe, expect, it } from 'vitest'
import { JobQueue, type QueueItem } from '../src/renderer/src/utils/jobs'
import { addonWarnings, dependents, outsideRange } from '../src/renderer/src/utils/addons'
import type { PackAddonItem, Result } from '../src/shared/types'

describe('download queue', () => {
  it('serializes requests, rejects duplicates and skips a cancelled waiting job', async () => {
    let waiting: QueueItem[] = []
    const queue = new JobQueue(items => { waiting = items })
    const called: string[] = []
    let finish!: (r: Result<boolean>) => void
    const first = queue.run({kind:'install',packKey:'a'}, () => new Promise<Result<boolean>>(resolve => {
      called.push('a')
      finish = resolve
    }))
    const enqueue = (packKey:string) => queue.run({kind:'repair',packKey}, async () => {
      called.push(packKey)
      return {ok:true, value:true}
    })
    const second = enqueue('b'), third = enqueue('c')
    expect(await enqueue('c')).toMatchObject({ok:false,error:{code:'busy'}})
    expect(waiting.map(j=>j.packKey)).toEqual(['b','c'])
    expect(called).toEqual(['a'])
    queue.cancel(waiting[0].id)
    expect(await second).toMatchObject({ok:false,error:{code:'cancelled'}})
    finish({ok:true,value:true})
    await Promise.all([first,third])
    expect(called).toEqual(['a','c'])
    expect(waiting).toEqual([])
  })
  it('keeps processing after IPC failure', async () => {
    const q = new JobQueue(()=>{})
    const a = q.run({kind:'check',packKey:'p'},async()=>{throw Error('simulated')})
    const b = q.run({kind:'play',packKey:'s',joinServer:true},async()=>({ok:true,value:1}))
    expect(await a).toMatchObject({ok:false})
    expect(await b).toEqual({ok:true,value:1})
  })
})
describe('mod metadata', () => {
  const mod = (name: string, data: Partial<PackAddonItem>={}): PackAddonItem => ({
    category:'mod', fileName:name+'.jar',name,modId:name,source:'user', enabled:true, sizeBytes:1,...data
  })
  it('respects dependency aliases, disabled files and loader-provided IDs', () => {
    const items=[mod('core',{provides:['alias']}),mod('main',{dependencies:['java','minecraft','alias','off']}),mod('off',{enabled:false})]
    expect(addonWarnings(items,'1.20.1','forge')).toEqual(['main — не найдены зависимости off'])
    expect(dependents(items,['core.jar'])).toEqual(['main'])
    expect(dependents(items,['core.jar','main.jar'])).toEqual([])
  })
  it('flags only recognized version constraints',()=>{
    expect(outsideRange('1.20.1','[1.20,1.21)')).toBe(false)
    expect(outsideRange('1.21','[1.20,1.21)')).toBe(true)
    expect(outsideRange('1.19','>=1.20 <1.21')).toBe(true)
    expect(outsideRange('1.20.2','[1.20.1]')).toBe(true)
    expect(outsideRange('snapshot','1.20.1')).toBe(false)
    expect(outsideRange('1.21.1','~1.20')).toBe(false)
  })
})
