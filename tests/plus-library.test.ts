import { describe, expect, it } from 'vitest'
import type { PackView, ProgressEvent } from '../src/shared/types'
import { selectPack, shelfPacks, remainingTime } from '../src/renderer/src/utils/library'

const available = {key:'one',name:'SkyGreg',minecraft:'1.20.1',loader:{type:'forge'},source:{repo:'demo/sky'},status:'not-installed',installedVersion:null} as PackView
const installed = {...available,key:'two',name:'TerraFirma',source:{repo:'demo/terra',branch:'main',official:true},installedVersion:'1',status:'ready',lastPlayedAt:'2026-03-01'} as PackView
const newer = {...installed,key:'three',name:'Journey',status:'update-available',lastPlayedAt:'2026-05-01',server:{host:'journey.example.org'}} as PackView
const packs = [available,installed,newer]
describe('Launcher library',()=>{
  it('restores a previously selected pack',()=>{
    expect(selectPack(packs,'two')).toBe('two')
  })
  it('falls back to the most recently played installed pack',()=>{
    expect(selectPack(packs,'missing')).toBe('three')
    expect(selectPack([],null)).toBeNull()
  })
  it('intersects words, server, loader and update filters',()=>{
    expect(shelfPacks(packs,[],'updates','1.20  JOURNEY.EXAMPLE forge')).toEqual([newer])
    expect(shelfPacks(packs,[],'installed','Sky')).toEqual([])
  })
  it('pins favorites without changing the catalog',()=>{
    expect(shelfPacks(packs,['three'],'all','')[0]).toBe(newer)
    expect(shelfPacks(packs,['two'],'favorites','')).toEqual([installed])
    expect(packs[0]).toBe(available)
  })
  it('only estimates time during a measurable download',()=>{
    const e={stage:'download',bytesDone:100,bytesTotal:800,speed:10} as ProgressEvent
    expect(remainingTime(e)).toBe('≈ 2 мин')
    expect(remainingTime({...e,speed:0})).toBe('')
    expect(remainingTime({...e,stage:'extract'})).toBe('')
    expect(remainingTime({...e,bytesDone:800})).toBe('')
  })
  it('supports recent, not-installed shelves and sorting modes',()=>{
    expect(shelfPacks(packs,[],'not-installed','')).toEqual([available])
    expect(shelfPacks(packs,[],'recent','').map(p=>p.key)).toEqual(['three','two'])
    expect(shelfPacks(packs,[],'all','','name').map(p=>p.key)).toEqual(['three','one','two'])
    const withTime=[{...available,playtimeSeconds:100},{...installed,playtimeSeconds:900},{...newer,playtimeSeconds:300}] as PackView[]
    expect(shelfPacks(withTime,[],'all','','playtime').map(p=>p.key)).toEqual(['two','three','one'])
  })
})
