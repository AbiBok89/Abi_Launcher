// Responsive layout audit against release/AbiLauncher-Demo.html across 9 resolutions.
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'

const browser = [
  process.env.CHROME_PATH,
  process.env.ProgramFiles && join(process.env.ProgramFiles, 'Google/Chrome/Application/chrome.exe'),
  process.env['ProgramFiles(x86)'] && join(process.env['ProgramFiles(x86)'], 'Microsoft/Edge/Application/msedge.exe'),
  '/usr/bin/chromium', '/usr/bin/google-chrome'
].find(file => file && existsSync(file))
if (!browser) throw Error('Set CHROME_PATH to a Chromium-based browser executable')

const demoHtml = readFileSync(resolve(import.meta.dirname, '../release/AbiLauncher-Demo.html'), 'utf8')
const tmpRoot = join(import.meta.dirname, '.tmp')
mkdirSync(tmpRoot, { recursive: true })
const dir = mkdtempSync(join(tmpRoot, 'responsive-'))

const probeFn = () => {
  const sleep = ms => new Promise(r => setTimeout(r, ms))
  window.addEventListener('load', async () => {
    for(let i=0; i<100 && !document.querySelector('.game-actions .launch'); i++) await sleep(70)
    await document.fonts.ready
    await sleep(300)
    const rootOverflow = document.documentElement.scrollWidth - window.innerWidth
    const aside = document.querySelector('aside.pack-rail')
    const asideRect = aside ? aside.getBoundingClientRect() : null
    const truncated = []
    if (aside) {
      for (const el of aside.querySelectorAll('button span.truncate')) {
        if (el.scrollWidth > el.clientWidth + 1 && el.textContent.trim()) {
          truncated.push(el.textContent.trim())
        }
      }
    }
    const clippedButtons = []
    for (const btn of document.querySelectorAll('header button, main button')) {
      const r = btn.getBoundingClientRect()
      if (r.width === 0 || r.height === 0) continue
      if (r.right > window.innerWidth + 2) {
        clippedButtons.push((btn.textContent || btn.getAttribute('aria-label') || '').trim().slice(0, 40))
      }
    }
    const launchBtn = document.querySelector('.game-actions .launch')
    const launchRect = launchBtn ? launchBtn.getBoundingClientRect() : null
    document.body.textContent = JSON.stringify({
      w: window.innerWidth,
      h: window.innerHeight,
      rootOverflow,
      asideWidth: asideRect ? Math.round(asideRect.width) : 0,
      launchVisible: launchRect ? launchRect.bottom <= window.innerHeight && launchRect.right <= window.innerWidth : false,
      truncated,
      clippedButtons
    })
  })
}

const sizes = [
  [800, 560],
  [800, 600],
  [1024, 768],
  [1280, 720],
  [1280, 800],
  [1366, 768],
  [1600, 900],
  [1920, 1080],
  [2560, 1440]
]

const htmlFile = join(dir, 'probe.html')
writeFileSync(
  htmlFile,
  demoHtml.replace('</body>', () => `<script>(${probeFn.toString()})()</script></body>`)
)

const results = []
try {
  let dx = 0, dy = 0
  for (const [w, h] of sizes) {
    for (let attempt=0; attempt<3; attempt++) {
    const out = execFileSync(browser, [
      '--headless',
      `--window-size=${w+dx},${h+dy}`,
      '--disable-background-networking',
      '--disable-extensions',
      '--no-first-run',
      '--disable-sync',
      '--disable-component-update',
      '--user-data-dir=' + join(dir, 'profile'),
      '--virtual-time-budget=12000',
      '--dump-dom',
      pathToFileURL(htmlFile).href
    ], { encoding: 'utf8', windowsHide: true, timeout: 45000, maxBuffer: 4_000_000, stdio: ['ignore', 'pipe', 'pipe'] })
    const body = out.match(/<body>(.*?)<\/body>/s)?.[1]
    if (!body?.startsWith('{')) throw Error(`No JSON output for ${w}x${h}`)
    const result=JSON.parse(body)
    if (result.w === w && result.h === h) {results.push(result); break}
    dx+=w-result.w
    dy+=h-result.h
    if (attempt===2) throw Error('Browser viewport did not match '+w+'×'+h)
    }
  }
} finally {
  try { rmSync(dir, { recursive: true, force: true }) } catch { /* ignore */ }
}

let issues = 0
for (const r of results) {
  const ok = r.rootOverflow <= 0 && r.truncated.length === 0 && r.clippedButtons.length === 0 && r.launchVisible
  if (!ok) issues++
  console.log(`${ok ? 'OK' : 'WARN'} ${r.w}x${r.h} | overflow=${r.rootOverflow} | aside=${r.asideWidth}px | launch=${r.launchVisible} | trunc=${JSON.stringify(r.truncated)} | clip=${JSON.stringify(r.clippedButtons)}`)
}
if (issues > 0) process.exitCode = 1
