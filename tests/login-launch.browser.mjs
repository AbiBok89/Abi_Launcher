// Run after npm run build: node --test tests/login-launch.browser.mjs
// Uses the production renderer and its real Tauri bridge, with an offline IPC fixture.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { after, test } from 'node:test'
import { pathToFileURL } from 'node:url'

const browser = [
  process.env.CHROME_PATH,
  process.env.ProgramFiles && join(process.env.ProgramFiles, 'Google/Chrome/Application/chrome.exe'),
  process.env['ProgramFiles(x86)'] && join(process.env['ProgramFiles(x86)'], 'Microsoft/Edge/Application/msedge.exe'),
  '/usr/bin/chromium', '/usr/bin/google-chrome'
].find(file => file && existsSync(file))
assert.ok(browser, 'Set CHROME_PATH to a Chromium-based browser executable')

// Always compile the current sources. A previous demo can be stale after npm run build.
execFileSync(process.execPath, ['node_modules/vite/bin/vite.js','build','--config','vite.renderer.config.ts'], {
  cwd: resolve(import.meta.dirname,'..'), env:{...process.env,SINGLE_BUNDLE:'1'}, windowsHide:true
})
const dist = resolve(import.meta.dirname, '../dist-demo')
const html = readFileSync(join(dist, 'index.html'), 'utf8')
const js = readFileSync(join(dist, html.match(/src="([^"]+\.js)"/)[1]), 'utf8')
const css = readFileSync(join(dist, html.match(/href="([^"]+\.css)"/)[1]), 'utf8')
const tmp = join(import.meta.dirname, '.tmp')
mkdirSync(tmp, { recursive: true })
const dir = mkdtempSync(join(tmp, 'login-launch-'))
after(() => {
  assert.equal(dirname(realpathSync(dir)), realpathSync(tmp))
  rmSync(dir, { recursive: true, maxRetries: 3 })
})

// Executed in an isolated browser profile. No account data or network access.
function exercise(scenario) {
  // The headless virtual clock advances timers independently of compositor frames.
  // Use Motion's JS animation path so exit transitions complete on the same clock.
  delete Element.prototype.animate
  window.requestAnimationFrame = callback => setTimeout(() => callback(performance.now()), 16)
  window.cancelAnimationFrame = id => clearTimeout(id)
  const sleep = ms => new Promise(resolve => setTimeout(resolve, ms))
  const waitFor = async (check, description) => {
    for (let attempt = 0; attempt < 150; attempt++) {
      const result = check()
      if (result) return result
      await sleep(30)
    }
    throw Error('Timed out waiting for ' + description)
  }
  const pack = {
    key: 'fixture:pack', name: 'Тестовая сборка', source: { repo: 'test/pack', official: true },
    server: { host: 'test.abiclub.of.by', port: 25565 }, minecraft: '1.20.1', loader: { type: 'forge', version: '1' },
    version: '1', installedVersion: '1', status: 'ready', recommendedMemoryMb: 4096, conflicts: [], warnings: []
  }
  if (scenario === 'conflict') {
    pack.status = 'conflict'
    pack.conflicts = [{ path: 'config/player.cfg', kind: 'modified', canKeep: true }]
  }
  const session = { activeUuid: 'fixture', accounts: [{ uuid: 'fixture', username: 'Player' }], maxAccounts: 3 }
  // From the servers page the requested pack need not be the originally selected one.
  const packs = scenario === 'servers'
    ? [{ ...pack, key: 'fixture:other', name: 'Другая сборка', server: null }, pack]
    : [pack]
  const responses = {
    app_info: { version: 'test', platform: 'win32', totalMemoryMb: 16384 },
    settings_get: { theme: 'dark', packOverrides: {}, defaultMemoryMb: 8192, autoJoinServer: scenario === 'menu' },
    theme_get_system: 'dark', logs_get: [], launcher_update_get_state: { phase: 'up-to-date' },
    auth_get_config: { siteUrl: 'https://example.invalid' },
    auth_validate_or_refresh: scenario === 'expired' ? session : { activeUuid: null, accounts: [], maxAccounts: 3 },
    catalog_load: { packs, errors: [] }, news_load: { items: [], errors: [] },
    server_ping: { online: true }, java_list: []
  }
  const plays = []
  let logins = 0, erroneousInstalls = 0
  let decision
  let libraryAvailable = false
  const handlers = []
  const events = {}
  window.__TAURI_INTERNALS__ = {
    transformCallback: callback => handlers.push(callback) - 1,
    async invoke(command, args) {
      if (command === 'plugin:event|listen') {
        events[args.event] = handlers[args.handler]
        return args.handler
      }
      if (command === 'library_status' && scenario === 'drive') {
        return libraryAvailable ? { ok: true, value: 'example' }
          : { ok: false, error: { code: 'filesystem', message: 'Подключите диск' } }
      }
      if (command === 'pack_confirm_update') {
        decision = args
        events['pack:preview']({ payload: null })
        return { ok: true, value: true }
      }
      if (command === 'auth_login') {
        logins++
        if (scenario === 'dismiss') await sleep(450)
        if (scenario === 'retry' && logins === 1) {
          return { ok: false, error: { code: 'invalid', message: 'Ошибка входа' } }
        }
        return { ok: true, value: session }
      }
      if (command === 'pack_install') erroneousInstalls++
      if (command === 'pack_play') {
        plays.push(args)
        if (scenario.startsWith('history') && plays.length === 1) {
          return {ok:false,error:{code:'launch-failed',title:'Ошибка запуска',message:'Тест'}}
        }
        if (scenario === 'expired' && plays.length === 1) return { ok: false, error: { code: 'no-profile' } }
        return { ok: true, value: pack }
      }
      return { ok: true, value: responses[command] ?? null }
    }
  }
  const find = selector => document.querySelector(selector)
  const close = () => find('[role="dialog"] [aria-label="Закрыть"]').click()
  const button = text => [...document.querySelectorAll('button')].find(el => el.textContent.includes(text))
  const fill = (selector, value) => {
    const input = find(selector)
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, value)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  }
  const report = value => { document.body.textContent = JSON.stringify(value) }
  window.addEventListener('load', async () => {
    try {
      const loginForm = () => find('form input[aria-label="Ник или email"]')
      const launch = () => find('.game-actions .launch:not(:disabled)')
      await waitFor(launch, 'the selected pack')
      if (scenario !== 'expired') await waitFor(loginForm, 'the initial login form')
      if (scenario !== 'startup') {
        if (scenario !== 'expired') {
          close()
          await waitFor(() => !loginForm(), 'the initial dialog to close')
        }
        if (scenario === 'servers') {
          button('Все серверы').click()
          const join = await waitFor(() => button('Запустить и зайти'), 'server list')
          join.click()
        } else {
          find(['server', 'conflict', 'historyServer'].includes(scenario) ? '.game-actions .join' : '.game-actions .launch').click()
        }
        if (scenario === 'conflict') {
          const keep = await waitFor(() => document.querySelectorAll('input[type="radio"]')[1], 'conflict choices')
          keep.click()
          await waitFor(() => keep.checked, 'keep selected')
          button('Применить и запустить').click()
        }
        await waitFor(loginForm, 'the launch login form')
        if (scenario === 'cancel') {
          close()
          await waitFor(() => !loginForm(), 'launch cancellation')
          button('Войти в аккаунт').click()
          await waitFor(loginForm, 'account login')
        }
        if (scenario === 'removed') {
          events['pack:state']({ payload: { ...pack, packKey: pack.key, installedVersion: null, status: 'not-installed' } })
          await waitFor(() => launch()?.textContent.includes('Установить'), 'pack removal')
        }
      }
      const autoStart = !['startup', 'cancel'].includes(scenario)
      const expectedCaption = autoStart ? 'Войти и играть' : 'Войти'
      if (find('form button[type=submit]').textContent !== expectedCaption) throw Error('Unexpected login action')
      if (autoStart && !find('[role="dialog"]').textContent.includes(pack.name)) throw Error('Wrong pack in the login dialog')
      fill('input[aria-label="Ник или email"]', 'Player')
      fill('input[aria-label="Пароль"]', 'offline-fixture')
      await sleep(50)
      find('form button[type=submit]').click()
      await waitFor(() => logins > 0, 'authentication request')
      if (scenario === 'dismiss') close()
      if (scenario === 'retry') {
        await waitFor(() => document.body.innerText.includes('Ошибка входа'), 'failed login')
        if (plays.length) throw Error('Launch attempted after failed login')
        find('form button[type=submit]').click()
      }
      await waitFor(() => !loginForm(), 'completed login')
      await sleep(800)
      if (scenario === 'preview' || scenario === 'decline') {
        events['pack:preview']({ payload: {
          id: 14, name: pack.name, from: '1.0', to: '1.1', createdAt: '2026-12-20',
          download: 2359296, required: 5500000, added: ['mods/new.jar', 'config/test.toml'],
          removed: ['mods/old.jar'], replaced: ['mods/base.jar'], backups: ['mods/base.jar'], kept: []
        } })
        const modal = await waitFor(() => find('dialog[open]'), 'preview')
        const baseRows = [...modal.querySelectorAll('li')].filter(row => row.textContent.includes('mods/base.jar'))
        if (baseRows.length !== 1 || !baseRows[0].textContent.includes('С копией')) throw Error('Duplicate or missing backup marker')
        const bounds = modal.getBoundingClientRect()
        if (bounds.bottom > innerHeight || bounds.right > innerWidth) throw Error('Dialog overflow')
        fill('dialog input[aria-label="Поиск файлов"]','new.jar')
        await waitFor(() => modal.innerText.includes('new.jar') && !modal.innerText.includes('old.jar'), 'filtered list')
        const approve = scenario === 'preview'
        const action = [...modal.querySelectorAll('button')].find(el => el.textContent === (approve ? 'Обновить' : 'Отмена'))
        action.click()
        await waitFor(() => decision && !find('dialog[open]'), 'preview decision')
        if (decision.id !== 14 || decision.approved !== approve) throw Error('Wrong decision')
      }
      if (scenario === 'drive') {
        const banner = await waitFor(() => [...document.querySelectorAll('[role=alert]')].find(el => el.textContent.includes('Подключите диск')), 'drive warning')
        libraryAvailable = true
        ;[...banner.querySelectorAll('button')].find(el => el.textContent === 'Повторить').click()
        await waitFor(() => !banner.isConnected, 'drive recovery')
      }
      if (scenario.startsWith('history')) {
        button('Загрузки').click()
        const retry = await waitFor(() => [...document.querySelectorAll('button')].find(b =>
          b.textContent.trim()==='Повторить' && b.closest('[aria-label="История операций"]')), 'retry button')
        retry.click()
        await waitFor(() => plays.length === 2 || erroneousInstalls, 'repeat the correct operation')
        if (erroneousInstalls) throw Error('Retry installed a pack instead of launching it')
      }
      report({ logins, plays })
    } catch (error) {
      report({ error: String(error), logins, plays })
    }
  })
}

const cases = {
  historyPlay: [{joinServer:false}, {joinServer:false}],
  historyServer: [{joinServer:true}, {joinServer:true}],
  preview: [{ joinServer: false }], decline: [{ joinServer: false }], drive: [{ joinServer: false }],
  startup: [], cancel: [], dismiss: [], removed: [], servers: [{ joinServer: true }],
  play: [{ joinServer: false }], server: [{ joinServer: true }], menu: [{ joinServer: false }],
  retry: [{ joinServer: false }], expired: [{ joinServer: false }, { joinServer: false }],
  conflict: [{ joinServer: true, resolutions: { 'config/player.cfg': 'keep' } }]
}

for (const [scenario, options] of Object.entries(cases)) {
  test(scenario, () => {
    const file = join(dir, 'index.html')
    const csp = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:"
    const page = '<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="' + csp +
      '"><style>' + css + '</style><body><div id="root"></div><script>(' + exercise.toString() + ')(' + JSON.stringify(scenario) +
      ')</script><script type="module">' + js.replaceAll('</script', '<\\/script') + '</script>'
    writeFileSync(file, page)
    const output = execFileSync(browser, [
      '--headless', scenario === 'decline' ? '--window-size=800,600' : '--window-size=1240,800', '--disable-background-networking', '--disable-extensions', '--no-first-run', '--disable-sync',
      '--disable-component-update', '--user-data-dir=' + join(dir, 'profile'),
      '--virtual-time-budget=25000', '--dump-dom', pathToFileURL(file).href
    ], { encoding: 'utf8', windowsHide: true, timeout: 60000, maxBuffer: 4_000_000, stdio: ['ignore', 'pipe', 'pipe'] })
    const body = output.match(/<body>(.*?)<\/body>/s)?.[1]
    assert.ok(body?.startsWith('{'), 'Renderer did not report a result')
    assert.deepEqual(JSON.parse(body), {
      logins: scenario === 'retry' ? 2 : 1,
      plays: options.map(options => ({ packKey: 'fixture:pack', options }))
    })
  })
}
