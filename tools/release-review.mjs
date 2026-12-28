import {createHash,createPublicKey,verify} from 'node:crypto'
import {readFile} from 'node:fs/promises'
import {join,resolve} from 'node:path'
import {pathToFileURL} from 'node:url'
import {execFileSync} from 'node:child_process'
import {setTimeout as delay} from 'node:timers/promises'

const repo='AbiBok89/Abi_Launcher'
const names=['AbiLauncher.exe','AbiLauncher-linux-x86_64.AppImage']
const vt='https://www.virustotal.com/api/v3/'
const sha=bytes=>createHash('sha256').update(bytes).digest('hex')

export function findings(report,expected) {
  const attr=report?.data?.attributes
  if(attr?.sha256!==expected || !attr.last_analysis_results || !attr.last_analysis_stats?.undetected)
    throw Error('Нет полного отчёта для указанного SHA-256')
  const stats=attr.last_analysis_stats
  const engines=Object.values(attr.last_analysis_results)
  for(const category of ['undetected','suspicious','malicious']){
    if(engines.filter(v=>v.category===category).length!==stats[category])
      throw Error('Неполный отчёт VirusTotal')
  }
  return Object.entries(attr.last_analysis_results)
    .filter(([,v])=>['malicious','suspicious'].includes(v.category))
    .map(([vendor,v])=>vendor+' · '+v.category+' · '+(v.result||'')).sort()
}
export function assets(release){
  if(release.assets.length!==2)throw Error('В черновике должно быть два файла')
  return names.map(name=>{
    const f=release.assets.find(a=>a.name===name)
    if(!f?.size||!/^sha256:[0-9a-f]{64}$/.test(f.digest))throw Error('Нет файла или SHA-256: '+name)
    return {name,hash:f.digest.slice(7)}
  })
}
async function request(path,form){
  const res=await fetch(vt+path,{method:form?'POST':'GET',body:form,redirect:'error',
    headers:{'x-apikey':process.env.VT_API_KEY},signal:AbortSignal.timeout(60000)})
  if(res.status===404 && !form)return null
  if(!res.ok)throw Error('VirusTotal HTTP '+res.status)
  return res.json()
}
async function submit(file,dir){
  const bytes=await readFile(join(dir,file.name))
  if(sha(bytes)!==file.hash)throw Error('Локальный файл отличается от черновика')
  const body=new FormData()
  body.set('file',new Blob([bytes]),file.name)
  const upload=bytes.length>32000000?(await request('files/upload_url')).data:vt+'files'
  if(!upload.startsWith(vt))throw Error('Неожиданный адрес загрузки')
  const job=await request(upload.slice(vt.length),body)
  for(let n=0;n<16;n++){
    await delay(20000)
    const result=await request('analyses/'+encodeURIComponent(job.data.id))
    if(result?.data?.attributes.status==='completed')return request('files/'+file.hash)
  }
  throw Error('Отчёт ещё не готов')
}
export function verifiedAssets(draft,publicHex) {
  const files=assets(draft)
  const lines=(draft.body??'').split(/\r?\n/).map(s=>s.trim()).filter(s=>s.startsWith('<!-- ABI-ED25519 '))
  if(publicHex===undefined && !lines.length)return files
  if(!/^[a-f0-9]{64}$/i.test(publicHex?.trim()??''))throw Error('Для проверки подписей нужен ABI_UPDATE_PUBLIC_KEY')
  const key=createPublicKey({format:'jwk',key:{kty:'OKP',crv:'Ed25519',x:Buffer.from(publicHex.trim(),'hex').toString('base64url')}})
  if(lines.length!==files.length)throw Error('Проверьте количество подписей в описании релиза')
  for(const {name,hash} of files){
    const matches=lines.filter(s=>s.startsWith('<!-- ABI-ED25519 '+name+' '))
    const sig=matches.length===1 && matches[0].match(/ ([a-f0-9]{128}) -->$/i)?.[1]
    const message=Buffer.from(['AbiLauncher/update/v1',draft.tagName,name,hash].join('\n'))
    if(!sig || matches[0]!=='<!-- ABI-ED25519 '+name+' '+sig+' -->' || !verify(null,message,key,Buffer.from(sig,'hex')))
      throw Error('Не удалось подтвердить подпись '+name)
  }
  return files
}
function release(tag){
  return JSON.parse(execFileSync('gh',['release','view',...(tag?[tag]:[]),'--repo',repo,'--json','assets,tagName,isDraft,body'],{encoding:'utf8'}))
}
async function review(){
  const args=process.argv.slice(2)
  const tag=args.find(s=>!s.startsWith('--'))
  const flags=args.filter(s=>s.startsWith('--'))
  if(!/^v[0-9]+[.][0-9]+[.][0-9]+$/.test(tag))throw Error('Укажите тег vX.Y.Z')
  if(!process.env.VT_API_KEY)throw Error('Для проверки нужен VT_API_KEY. Публикация остановлена.')
  const current=release(tag)
  if(!current.isDraft||current.tagName!==tag)throw Error('Ожидался черновик')
  const files=verifiedAssets(current,process.env.ABI_UPDATE_PUBLIC_KEY)
  const rows=[]
  const previous=release()
  let hold=false
  for(const file of files){
    let report=await request('files/'+file.hash)
    if(!report && flags.includes('--submit'))report=await submit(file,join('release',tag))
    console.log(file.name,'https://www.virustotal.com/gui/file/'+file.hash)
    if(!report){hold=true;console.log('Отчёт отсутствует');continue}
    const hits=findings(report,file.hash)
    rows.push({file:file.name,sha256:file.hash,hits})
    const prior=previous.assets.find(a=>a.name===file.name)?.digest?.slice(7)
    const baseline=prior&&await request('files/'+prior)
    const old=baseline?findings(baseline,prior):[]
    console.log('Срабатывания:',hits,'Новые:',hits.filter(h=>!old.includes(h)), 'Прошлая версия:',baseline?previous.tagName:'нет отчёта')
    if(hits.length)hold=true
  }
  if(process.env.GITHUB_STEP_SUMMARY){
    const {appendFile}=await import('node:fs/promises')
    await appendFile(process.env.GITHUB_STEP_SUMMARY,'## Проверка файлов\n'+rows.map(r=>'- '+r.file+' · '+r.hits.length+' · [VirusTotal](https://www.virustotal.com/gui/file/'+r.sha256+')').join('\n')+'\n')
  }
  if(hold)throw Error('Нужна ручная проверка. Черновик сохранён.')
  if(flags.includes('--publish')){
    const checked=release(tag)
    if(!checked.isDraft || checked.tagName!==tag || checked.body!==current.body || JSON.stringify(verifiedAssets(checked,process.env.ABI_UPDATE_PUBLIC_KEY))!==JSON.stringify(files))throw Error('Состав или описание релиза изменились')
    execFileSync('gh',['release','edit',tag,'--repo',repo,'--draft=false','--latest'],{stdio:'inherit'})
  }
}
if(process.argv[1] && import.meta.url===pathToFileURL(resolve(process.argv[1])).href)
  review().catch(e=>{console.error(e.message);process.exitCode=1})
