// Verify the split production entry and its lazy chunks, with demo IPC and no real profile.
import { createServer } from 'node:http'
import { execFile } from 'node:child_process'
import { promisify } from 'node:util'
import { readFileSync, existsSync, mkdtempSync, readdirSync, rmSync } from 'node:fs'
import { join, resolve } from 'node:path'
import assert from 'node:assert/strict'
import { test } from 'node:test'

const root=resolve(import.meta.dirname,'..')
const browser=[process.env.CHROME_PATH,process.env.ProgramFiles && join(process.env.ProgramFiles,'Google/Chrome/Application/chrome.exe'),
  process.env['ProgramFiles(x86)'] && join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'),
  '/usr/bin/google-chrome','/usr/bin/chromium'].find(p=>p && existsSync(p))
assert.ok(browser,'Set CHROME_PATH')
const html=readFileSync(join(root,'dist-renderer','index.html'),'utf8')
const demo=readFileSync(join(root,'release','AbiLauncher-Demo.html'),'utf8')
const stub=demo.match(/<script>([\s\S]+?)<\/script><script type="module">/)?.[1]
assert.ok(stub)
function check() {
  // Drive Motion on the same virtual clock as the headless browser timers.
  delete Element.prototype.animate
  window.requestAnimationFrame = cb => setTimeout(()=>cb(performance.now()),16)
  window.cancelAnimationFrame = id => clearTimeout(id)
  const waitFor = async selector => {
    for (let i=0;i<200;i++) {
      if (selector()) return
      await new Promise(r=>setTimeout(r,50))
    }
    throw Error('Timeout '+selector.toString()+' '+document.querySelector('main')?.innerText?.slice(-100))
  }
  const button=text=>[...document.querySelectorAll('button')].find(b=>b.textContent.trim().startsWith(text))
  const key=key=>document.body.dispatchEvent(new KeyboardEvent('keydown',{key,ctrlKey:true,bubbles:true}))
  window.addEventListener('load',async()=>{
    try {
      await waitFor(()=>document.querySelector('.game-actions .launch'))
      const r=document.querySelector('.game-actions .launch').getBoundingClientRect()
      if (r.bottom>innerHeight || r.right>innerWidth || r.width<30) throw Error('Launch button clipped')
      button('Файлы и моды').click()
      await waitFor(()=>button('Добавить мод'))
      key(',')
      await waitFor(()=>document.querySelector('input[placeholder*="настрой"]') || document.body.innerText.includes('Основные настройки'))
      key('k')
      await waitFor(()=>document.querySelector('.shelf-search'))
      key('j')
      await waitFor(()=>document.body.innerText.includes('Скорость загрузки'))
      document.body.textContent='CANDIDATE_OK'
    } catch(error) { document.body.textContent='CANDIDATE_FAILURE '+String(error) }
  })
}
const index=html.replace('</head>',()=>'<style></style><script>'+stub+'</script><script>('+check.toString()+')()</script></head>')
const dir=join(root,'dist-renderer','assets')
const files=new Map(readdirSync(dir).filter(n=>/\.(css|js)$/.test(n)).map(n=>['/assets/'+n,readFileSync(join(dir,n))]))
test('split production build loads on scaled windows', { timeout:180000 }, async t=>{
  const server=createServer((req,res)=>{
    const asset=files.get(req.url)
    if(req.url==='/'){res.setHeader('Content-Type','text/html; charset=utf-8');res.end(index)}
    else if(asset){res.setHeader('Content-Type',req.url.endsWith('.js')?'text/javascript':'text/css');res.end(asset)}
    else{res.statusCode=404;res.end()}
  })
  await new Promise(done=>server.listen(0,'127.0.0.1',done))
  const profile=mkdtempSync(join(root,'src-tauri','target','production-'))
  try {
    for(const scale of [1,1.25,1.5,1.75]) {
      const {stdout}=await promisify(execFile)(browser,['--headless','--disable-background-networking','--no-first-run','--disable-sync','--disable-extensions',
        '--user-data-dir='+profile,'--virtual-time-budget=18000','--window-size=1240,800','--force-device-scale-factor='+scale,
        '--dump-dom','http://127.0.0.1:'+server.address().port+'/'],{windowsHide:true,timeout:40000,maxBuffer:16000000})
      const body=stdout.match(/<body>(.*?)<\/body>/s)?.[1] ?? ''
      assert.equal(body.slice(0,180),'CANDIDATE_OK')
      t.diagnostic('Production renderer '+scale*100+'% OK')
    }
  } finally {
    server.close()
    rmSync(profile,{recursive:true,force:true,maxRetries:4})
  }
})
