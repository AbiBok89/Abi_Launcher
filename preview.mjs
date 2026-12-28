// Offline comparison using the actual Vite output. No access to Tauri, sessions or local games.
import fs from 'node:fs'
import { execFileSync } from 'node:child_process'
const read=p=>fs.readFileSync(p,'utf8').replace(/^\uFEFF/,'')
if(!process.argv.includes('--no-build')){
  execFileSync(process.execPath,['node_modules/vite/bin/vite.js','build','--config','vite.renderer.config.ts'],{
    env:{...process.env,SINGLE_BUNDLE:'1'},
    stdio:'inherit'
  })
}
const baseSample='examples/preview/'
const items=JSON.parse(read(baseSample+'projects.json'))
for (const {pack} of items) {
  const name=pack.coverDataUrl
  if(!/^[a-zA-Z0-9_-]+\.(png|jpg)$/.test(name))throw Error('Invalid fixture')
  pack.coverDataUrl='data:image/'+(name.endsWith('.png')?'png':'jpeg')+';base64,'+fs.readFileSync(baseSample+name,'base64')
}
function preview(items){
 const packs=items.map(i=>i.pack)
 const cfg={theme:'dark',resizableWindow:true,defaultMemoryMb:8192,installDir:'D:/Demo',javaPath:null,customRepos:[],resolution:{width:1280,height:720,fullscreen:false},afterLaunch:'keep',fullVerifyOnLaunch:false,autoJoinServer:false,extraJvmArgs:'',packOverrides:{},discordRpcEnabled:false}
 const acct={accounts:location.hash==='#login'?[]:[{username:'Player',uuid:'demo',expired:false}],activeUuid:'demo',maxAccounts:3}
 const content={instanceExists:true,history:[{version:packs[0].version,date:new Date().toISOString(),added:['mods/demo-map.jar'],updated:['mods/demo-tools.jar'],removed:[]}],backups:[],addons:['Jade','Oculus','TerraFirmaCraft','GregTech','Just Enough Items','FerriteCore','Embeddium','AppleSkin','Curios','FTB Chunks'].map((name,i)=>({category:'mod',fileName:name.toLowerCase().replaceAll(' ','-')+'.jar',name,source:i<2?'user':'pack',sizeBytes:(i+1)*455822,enabled:i!==1}))}
 let previewHandler
 const showUpdate=()=>previewHandler?.({
  id:1,name:packs[0].name,from:'0.13.20',to:packs[0].version,createdAt:'2026-12-18',
  download:87641216,required:258998272,
  added:['mods/embeddium.jar','config/client.toml','resourcepacks/Interface.zip'],
  replaced:['mods/jei.jar','mods/jade.jar','mods/gregtech.jar','shaderpacks/Example.zip'],
  removed:['mods/legacy.jar'],backups:['mods/jade.jar'],kept:[]
 })
 const appearance=()=>{
  const canvas=document.createElement('canvas')
  canvas.width=64;canvas.height=64
  const ctx=canvas.getContext('2d')
  for(const [color,x,y,w,h] of [['#c99370',0,0,32,16],['#312936',0,0,32,10],['#14223d',9,11,2,1],['#14223d',13,11,2,1],['#225261',0,16,16,16],['#225261',16,48,16,16],['#219878',16,16,40,16],['#219878',32,48,16,16]]){
   ctx.fillStyle=color;ctx.fillRect(x,y,w,h)
  }
  return {skin:canvas.toDataURL(),cape:null,slim:false}
 }
 const api={appearance,playStats:()=>[12600,35400,12],transfer:()=>true,libraryStatus:()=>cfg.installDir,confirmUpdate:()=>{previewHandler?.(null);return true},getAppInfo:()=>({version:'0.8.0',platform:'win32',arch:'x64',totalMemoryMb:16384}),getSettings:()=>cfg,updateSettings:patch=>Object.assign(cfg,patch),
 getSystemTheme:()=>'dark',getLogs:()=>[],getLauncherUpdateState:()=>({phase:'up-to-date',currentVersion:'0.8.0'}),
 authValidateOrRefresh:()=>acct,getAuthConfig:()=>({siteUrl:'https://abiclub.of.by'}),getAuthState:()=>acct,
 getAuthEndpointStatus:()=>null,getSiteAnnouncement:()=>null,getActiveRoute:()=>null,getLastCrashReport:()=>null,
 loadCatalog:()=>({packs,errors:[],fromCache:false,catalogError:null}),loadNews:()=>({items:items.flatMap(i=>i.news),errors:[]}),pingServer:()=>({online:true,playersOnline:12,playersMax:50,latencyMs:38}),listJava:()=>[],listPackContent:()=>content,
 togglePackAddon:(k,c,f)=>{const entry=content.addons.find(item=>item.fileName===f);entry.enabled=!entry.enabled;return {...content,addons:[...content.addons]}}}
 window.abi=new Proxy(api,{get(t,k){if(k==='onUpdatePreview')return cb=>{
  previewHandler=cb
  const timer=setTimeout(()=>{if(location.hash==='#update')showUpdate()},250)
  return ()=>{clearTimeout(timer);previewHandler=undefined}
 };if(k.startsWith('on'))return ()=>()=>{}; return async (...a)=>{if(k in t)return {ok:true,value:t[k](...a)};return {ok:false,error:{code:'demo',title:'Демонстрационный режим',message:'Для этого действия запустите приложение.'}}}}})
 document.addEventListener('keydown',e=>{
  if(e.key.toLowerCase()==='u' && !e.ctrlKey && !e.altKey && !e.metaKey && !e.target.closest('input,textarea,select') && location.hash!=='#login')showUpdate()
 })
 window.addEventListener('hashchange',()=>{if(location.hash==='#update')showUpdate()})
 document.addEventListener('submit',e=>{e.preventDefault();e.stopImmediatePropagation()},true)
 document.querySelector('style').textContent+='header.titlebar-drag>div:first-child::after{content:"Демо";font-size:11px;color:#5bdab1}'
}
{
 const base='dist-demo/'
 const html=read(base+'index.html')
 const css=read(base+html.match(/href="(.*?\.css)"/)[1]), js=read(base+html.match(/src="(.*?\.js)"/)[1])
 const start='('+preview.toString()+')('+JSON.stringify(items).replaceAll('<','\\u003c')+')'
 const packed=html.replace(/<script type="module".*?<\/script>/,'').replace(/<link rel="stylesheet".*?>/,()=>'<style>'+css+'</style>').replace('</body>',()=>'<script>'+start+'</script><script type="module">'+js.replaceAll('</script','<\\/script')+'</script></body>')
 fs.mkdirSync('release',{recursive:true})
 fs.writeFileSync('release/AbiLauncher-Demo.html',packed)
}
