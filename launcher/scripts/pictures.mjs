// Takes a picture of every page and state of the launcher without the program behind it, and looks for faults in each.
//   node scripts/pictures.mjs PROGRAM.json FOLDER [--only TEXT] [--accept]
// PROGRAM.json: what the test data_for_the_pictures_of_the_pages prints after "PICTURES " (cargo test -- --ignored --nocapture).
// FOLDER gets the pictures, index.html, sheet-*.png and faults.txt. --accept keeps them as the set the next run is compared with.
// BROWSER names a Chromium or Edge. Build the page first: pnpm build.
import { spawn } from 'node:child_process'
import { createHash } from 'node:crypto'
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { homedir, tmpdir } from 'node:os'
import { extname, join, resolve } from 'node:path'

const [dataFile, folder, ...flags] = process.argv.slice(2)
if (!folder) { console.error('pictures.mjs PROGRAM.json FOLDER [--only TEXT] [--accept]'); process.exit(2) }
const only = flags.includes('--only') ? flags[flags.indexOf('--only') + 1] : ''
const here = import.meta.dirname, dist = join(here, '../dist'), out = resolve(folder), now = join(out, 'now'), accepted = join(out, 'accepted')
const data = readFileSync(dataFile, 'utf8'), standIn = readFileSync(join(here, 'stand-in.js'), 'utf8'), faultsOf = readFileSync(join(here, 'page-faults.js'), 'utf8')
rmSync(now, { recursive: true, force: true }); mkdirSync(now, { recursive: true })

function browserPath() {
  if (process.env.BROWSER) return process.env.BROWSER
  const kept = join(homedir(), '.cache/ms-playwright')
  const shells = existsSync(kept) ? readdirSync(kept).filter(n => n.startsWith('chromium_headless_shell-')).sort() : []
  const found = [...shells.reverse().map(n => join(kept, n, 'chrome-headless-shell-linux64/chrome-headless-shell')),
    'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe', '/usr/bin/chromium'].find(existsSync)
  if (!found) throw new Error('No browser found. Name one in BROWSER.')
  return found
}

const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.png': 'image/png', '.woff2': 'font/woff2' }
const server = createServer((request, answer) => {
  const path = join(request.url.startsWith('/out/') ? out : dist, decodeURIComponent(new URL(request.url, 'http://x').pathname).replace(/^\/out/, '').replace(/^\/$/, '/index.html'))
  if (!existsSync(path)) { answer.writeHead(404); return answer.end() }
  answer.writeHead(200, { 'content-type': types[extname(path)] ?? 'application/octet-stream' }); answer.end(readFileSync(path))
})
await new Promise(done => server.listen(0, '127.0.0.1', done))
const site = `http://127.0.0.1:${server.address().port}`

const profile = mkdtempSync(join(tmpdir(), 'pictures-'))
const browser = spawn(browserPath(), ['--headless', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--hide-scrollbars=false', '--force-color-profile=srgb', '--disable-gpu', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] })
const address = await new Promise((found, failed) => {
  let text = ''
  browser.stderr.on('data', part => { text += part; const hit = text.match(/ws:\/\/\S+/); if (hit) found(hit[0]) })
  browser.on('exit', () => failed(new Error('The browser ended: ' + text)))
})
const socket = new WebSocket(address), waiting = new Map(), events = new Map()
await new Promise(done => { socket.onopen = done })
let serial = 0
socket.onmessage = ({ data }) => {
  const message = JSON.parse(data)
  if (message.id) { const [done, failed] = waiting.get(message.id); waiting.delete(message.id); message.error ? failed(new Error(message.error.message)) : done(message.result) }
  else { events.get(message.sessionId + message.method)?.(message.params) }
}
const send = (method, params = {}, sessionId) => new Promise((done, failed) => { const id = ++serial; waiting.set(id, [done, failed]); socket.send(JSON.stringify({ id, method, params, sessionId })) })
const sleep = ms => new Promise(done => setTimeout(done, ms))

async function open(url, size, script) {
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' })
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true })
  const call = (method, params) => send(method, params, sessionId), errors = []
  events.set(sessionId + 'Runtime.exceptionThrown', ({ exceptionDetails }) => errors.push('error in the page: ' + (exceptionDetails.exception?.description ?? exceptionDetails.text).split('\n')[0]))
  await call('Page.enable'); await call('Runtime.enable')
  await call('Emulation.setDeviceMetricsOverride', { width: Math.round(size.width / size.scale), height: Math.round(size.height / size.scale), deviceScaleFactor: size.scale, mobile: false })
  // Without movement a picture does not depend on the moment.
  await call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] })
  if (script) await call('Page.addScriptToEvaluateOnNewDocument', { source: script })
  const loaded = new Promise(done => events.set(sessionId + 'Page.loadEventFired', done))
  await call('Page.navigate', { url }); await loaded
  const run = async expression => {
    const { result, exceptionDetails } = await call('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true })
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text)
    return result.value
  }
  return { run, call, errors, close: () => send('Target.closeTarget', { targetId }),
    picture: async (path, whole) => {
      const more = whole ? { captureBeyondViewport: true, clip: { ...(await call('Page.getLayoutMetrics')).cssContentSize, scale: 1 } } : {}
      writeFileSync(path, Buffer.from((await call('Page.captureScreenshot', { format: 'png', ...more })).data, 'base64'))
    } }
}

const sizes = { narrow: { width: 1040, height: 700, scale: 1 }, small: { width: 1280, height: 720, scale: 1 }, scaled: { width: 1920, height: 1080, scale: 1.5 }, large: { width: 2560, height: 1440, scale: 1 } }
const click = selector => `(() => { const hit = document.querySelector(${JSON.stringify(selector)}); if (!hit) return 'nothing to click: ' + ${JSON.stringify(selector)}; hit.click() })()`
const settingsTabs = ['graphics', 'display', 'controls', 'keybinds', 'buttons', 'game', 'launcher', 'version', 'folders', 'advanced', 'experimental']
const within = { keybinds: 'controls', buttons: 'controls', version: 'launcher', folders: 'launcher', experimental: 'advanced' }
const settings = settingsTabs.map(tab => ['settings-' + tab, `document.querySelector('[data-tab=Settings]').click(); ${within[tab] ? click(`[data-settings-tab=${within[tab]}]`) + ';' : ''} ${click(`[data-settings-tab=${tab}]`)}`])
const others = [['saves', click('[data-tab=Saves]')], ['mods', click('[data-tab=Mods]')], ['system-health', click('[data-tab=System]')],
  ...['Runtimes'].map(sub => ['system-' + sub.toLowerCase(), click(`[data-sub=${sub}]`)])]
const pages = [['play', click('[data-tab=Play]')], ...settings.flatMap(page => page[0] === 'settings-advanced'
  ? [page, ['settings-large-pages-details', `(() => { const details = document.querySelector('[data-row-key=largePages] details'); if (!details?.checkVisibility()) return 'Missing visible large pages details'; details.open = true; details.scrollIntoView({ block: 'center' }) })()`]]
  : [page]), ...others]
const pickRenderer = click('[data-tab=Settings]') + ';' + click('[data-settings-tab=launcher]') + ';' + click('[data-settings-tab=version]') + `; (() => { const list = document.querySelector('[data-row-key=renderer] select'); list.value = 'classic'; list.dispatchEvent(new Event('change', { bubbles: true })) })()`
const openDialog = [['page', '0']]
// name of the state: what to do, each step a picture
const states = {
  ready: [...pages, ['launch-menu', click('#launch-more')], ['profiles', `document.querySelector('#launch-menu').hidePopover(); document.querySelector('[data-tab=Settings]').click(); ${click('[popovertarget=settings-profile-bar]')}`],
    ['previous-versions', `document.querySelector('#settings-profile-bar').hidePopover(); document.querySelector('[data-settings-tab=launcher]').click(); document.querySelector('[data-settings-tab=version]').click(); ${click('[data-action=previous-versions]')}`]],
  renderer: [['dialog', pickRenderer], ['download', "document.querySelector('dialog .primary').click(); new Promise(done => setTimeout(() => { pictures.emit('renderer-progress', { stage: 'downloading', bytes: 12e6, total: 34e6 }); done() }, 50))"]],
  'first-run': openDialog, 'first-run-offer': openDialog, 'first-run-found': openDialog,
  update: [['page', '0'], ['dialog', click('#update-banner [data-action=review-update]')]],
  'update-kept': [['dialog', click('#update-banner [data-action=review-update]')]],
  updated: [['launcher', `document.querySelector('[data-tab=Settings]').click(); ${click('[data-settings-tab=launcher]')}; document.querySelector('[data-row-key=tellUpdates]').scrollIntoView({ block: 'center' })`],
    ['version', click('[data-settings-tab=version]')], ['menu', click('#rail-update-btn')]],
  downloading: [['page', "pictures.emit('update-progress', { stage: 'downloading', message: 'Downloading…', bytes: 14e6, total: 38e6 })"]],
  'no-network': [['version', click('[data-tab=Settings]') + ';' + click('[data-settings-tab=launcher]') + ';' + click('[data-settings-tab=version]')], ['check', click('[data-action=check-update]')], ['renderer', pickRenderer]],
  unprepared: [['page', '0'], ['step-4', "pictures.status({ kind: 'shaders', active: true, message: 'Step 4 of 6: The game opens without a picture for about a minute to list the shaders and closes by itself', done: null, total: null })"],
    ['step-5', "pictures.status({ kind: 'shaders', active: true, message: 'Step 5 of 6: Translating the shaders for your graphics card', done: 4210, total: 11800 })"],
    ['failed', "pictures.status({ kind: 'shaders', active: false, failed: true, message: 'A file could not be read or written: C:\\\\Games\\\\VIceH\\\\data\\\\pc-program\\\\render.pack: There is not enough space on the disk. (os error 112). Check the free space, then prepare again. It goes on where it stopped' })"]],
  preparing: [['page', "pictures.status({ kind: 'shaders', active: true, message: 'Preparing shaders', done: 4210, total: 11800 })"]],
  playing: [['page', "pictures.status({ active: true, message: 'Running' })"], ['question', "pictures.emit('force-quit-required')"]],
  fault: [['page', "pictures.status({ active: true }); pictures.status({ failed: true, message: 'The game closed unexpectedly', crash: { id: '20261220-183000', exitCode: 3221225477, faultingModule: 'nvwgf2umx.dll', likelyCause: 'The crash occurred in a graphics driver or frame generation component.', nextSteps: ['Review the PC checks in System.', 'Try again without mods.'], confidence: 'likely' } })"]],
  'pc-problems': [['play', '0'], ['health', click('[data-tab=System]')], ['runtimes', click('[data-sub=Runtimes]')]],
  'libraries-none': [['play', '0'], ['page', click('[data-tab=System]') + ';' + click('[data-sub=Runtimes]')], ['help', "document.querySelector('.library-lead details').open = true"]],
  'libraries-own': [['play', '0'], ['page', click('[data-tab=System]') + ';' + click('[data-sub=Runtimes]')], ['row', "document.querySelector('#package-fsr').scrollIntoView({ block: 'start' })"], ['menu', click('#more-fsr')],
    ['dialog', `pictures.choose = 'C:\\\\My files\\\\amd_fidelityfx_loader_dx12.dll'; ${click('#actions-fsr [data-library-own]')}`], ['more', "document.querySelector('dialog details').open = true"]],
  report: [['dialog', `document.querySelector('[data-tab=System]').click(); ${click('[data-action=make-report]')}`], ['open', click('.report-files details:last-child summary')]],
  'earlier-renderer': [['play', '0'], ...settings],
  developer: [['launcher', `document.querySelector('[data-tab=Settings]').click(); ${click('[data-settings-tab=launcher]')}`],
    ['colours', click('[data-action=open-palette]')], ['close-colours', click('[data-action=close-palette]')],
    ['benchmark', `document.querySelector('[data-tab=Developer]').click(); ${click('[data-sub=Benchmark]')}`], ['logs', click('[data-sub=Logs]')]],
}
// Edges come out a shade different from run to run: a few pixels are no change.
const same = name => `(async () => {
  const [a, b] = await Promise.all(['now', 'accepted'].map(async set => {
    const picture = await createImageBitmap(await (await fetch('/out/' + set + '/${name}.png')).blob()), canvas = new OffscreenCanvas(picture.width, picture.height).getContext('2d')
    canvas.drawImage(picture, 0, 0); return canvas.getImageData(0, 0, picture.width, picture.height)
  }))
  if (a.width !== b.width || a.height !== b.height) return false
  let other = 0
  for (let i = 0; i < a.data.length; i += 4) if (Math.max(Math.abs(a.data[i] - b.data[i]), Math.abs(a.data[i + 1] - b.data[i + 1]), Math.abs(a.data[i + 2] - b.data[i + 2])) > 16) other++
  return other < 12
})()`
// The longest button there is stands beside the name of a row in the smallest window.
const languages = ['ar', 'de', 'es', 'fr', 'it', 'ja', 'ko', 'pl', 'pt-BR', 'ru', 'tr', 'vi', 'zh-CN', 'zh-TW']
const base = { size: 'small', language: 'en', theme: 'vice' }
const jobs = [
  ...Object.keys(states).map(state => ({ ...base, state })),
  ...['scaled', 'large'].flatMap(size => ['ready', 'first-run-found', 'playing', 'fault', 'update'].map(state => ({ ...base, size, state }))),
  ...['pt-BR', 'ru'].flatMap(language => Object.keys(states).filter(state => state !== 'earlier-renderer').map(state => ({ ...base, language, state }))),
  ...['en', ...languages].flatMap(language => ['updated', 'update-kept'].map(state => ({ ...base, size: 'narrow', language, state }))),
  ...['ru'].map(language => ({ ...base, size: 'scaled', language, state: 'ready' })),
  ...['ember-vodka', 'obsidian', 'paper', 'ocean', 'leonida', 'sunrise'].map(theme => ({ ...base, theme, state: 'ready' })),
  ...Object.keys(states).map(state => ({ ...base, design: 'VIceH-Marina', state })),
  ...['obsidian', 'paper', 'ocean', 'coast', 'sunrise'].map(theme => ({ ...base, design: 'VIceH-Marina', theme, state: 'ready' })),
  ...['scaled', 'large'].map(size => ({ ...base, size, design: 'VIceH-Marina', state: 'ready' })),
  ...['updated', 'update-kept'].map(state => ({ ...base, size: 'narrow', language: 'ru', design: 'VIceH-Marina', state })),
  { ...base, design: 'Classic', state: 'ready' },
]
const taken = [], faults = []
// What each scene says in each language. Words that are the same in English and here were forgotten, but for names.
const said = new Map()
const wordsOf = `[...new Set([...document.querySelectorAll('body *')].flatMap(x => [
  ...[...x.childNodes].filter(n => n.nodeType === 3).map(n => n.data), ...['title', 'aria-label', 'placeholder'].map(a => x.getAttribute(a) ?? '')])
  .map(text => text.trim()).filter(text => /[a-z]{3}/.test(text)))]`
// How large each kind of text and control is, to see that one kind has one size on every page.
const sizeOf = new Map()
const sizesOf = `[...document.querySelectorAll('body *')].filter(x => x.checkVisibility() && ([...x.childNodes].some(n => n.nodeType === 3 && n.data.trim()) || x.matches('button, input, .setting-row, .card, dialog'))).map(x => {
  const style = getComputedStyle(x), name = y => y.tagName.toLowerCase() + [...y.classList].slice(0, 2).map(c => '.' + c).join('')
  return [name(x.parentElement) + ' > ' + name(x), [style.fontSize, style.fontWeight, style.lineHeight, x.matches('button, input, .setting-row') ? 'high ' + Math.round(x.offsetHeight) : ''].join(' ').trim(), (x.textContent || x.value || '').trim().slice(0, 40)]
})`
async function take(job) {
  const { state } = job, size = sizes[job.size]
  const scene = { ...size, name: state, language: job.language, theme: job.theme, renderer: ['earlier-renderer', 'preparing'].includes(state) ? 'classic' : 'pc', launch: { developer: state === 'developer', librariesAgreed: !/^(first-run|libraries-none)/.test(state) }, values: job.design ? { panel_design: job.design } : {} }
  const tab = await open(site, size, standIn.replace('= SCENE', () => '= ' + JSON.stringify(scene)).replace('= DATA', () => '= ' + data).replace(/^\/\/.*$/gm, '').replace(/data = DATA/, () => 'data = ' + data))
  const group = [job.size, job.language, job.theme, job.design].filter(Boolean).join('-')
  const keep = async (step, more = []) => {
    const name = `${group}--${state}--${step}`, found = [...new Set([...more, ...await tab.run(faultsOf), ...tab.errors.splice(0)])]
    await tab.picture(join(now, name + '.png'))
    if (flags.includes('--sizes') && group === 'small-en-vice') for (const [kind, size, text] of await tab.run(sizesOf)) {
      const all = sizeOf.get(size) ?? new Map(); sizeOf.set(size, all.set(kind, all.get(kind) ?? `${state}/${step}: ${text}`))
    }
    said.set([job.size, job.language, job.theme + (job.design ?? ''), state, step].join('|'), await tab.run(wordsOf))
    const old = join(accepted, name + '.png'), hash = path => createHash('sha256').update(readFileSync(path)).digest('hex')
    const change = !existsSync(accepted) ? '' : !existsSync(old) ? 'new' : hash(old) === hash(join(now, name + '.png')) || await tab.run(same(name)) ? '' : 'changed'
    taken.push({ name, group, state, step, found, change })
    for (const fault of found) faults.push(`${name}: ${fault}`)
  }
  await sleep(1900) // the check for an update waits 1.2 s
  for (const [step, action] of states[state]) {
    if (job.theme !== 'vice' && !/^(settings-graphics|settings-launcher|system-health|saves|profiles|colours|close-colours)$/.test(step)) continue
    const missing = await tab.run(action); await sleep(220)
    if (!step.startsWith('close-')) await keep(step, typeof missing === 'string' ? [missing] : [])
    // Every list, open. Pictures in one language, the look for faults in all.
    if (state === 'ready' && job.theme === 'vice' && job.size === 'small' && step !== 'settings-large-pages-details' && /^(settings|system|saves|mods)/.test(step)) {
      const count = await tab.run(`[...document.querySelectorAll('#pane .dropdown-trigger')].filter(x => x.checkVisibility() && !x.disabled).length`)
      for (let i = 0; i < count; i++) {
        const label = await tab.run(`(() => { const list = [...document.querySelectorAll('#pane .dropdown-trigger')].filter(x => x.checkVisibility() && !x.disabled)[${i}]; if (!list) return ''; list.scrollIntoView({ block: 'center' }); list.click(); return list.closest('[data-row-key]')?.dataset.rowKey ?? list.id })()`)
        if (!label) continue
        await sleep(60)
        if (job.language === 'en') await keep(`${step}--list-${label.replace(/[^\w-]/g, '_')}`)
        else for (const fault of await tab.run(faultsOf)) faults.push(`${group}--${state}--${step}--list-${label}: ${fault}`)
        await tab.run(`document.querySelectorAll('#pane .dropdown-trigger[aria-expanded=true]').forEach(x => x.click())`)
      }
    }
  }
  await tab.close()
}
const queue = jobs.filter(job => !only || [job.size, job.language, job.theme, job.design, job.state].filter(Boolean).join('-').includes(only))
let broken = 0
await Promise.all(Array.from({ length: 4 }, async () => { for (let job; job = queue.shift();) await take(job).catch(error => { broken++; faults.push(`${Object.values(job).join('-')}: no picture: ${error.message.split('\n')[0]}`) }) }))

if (flags.includes('--sizes')) writeFileSync(join(out, 'sizes.json'), JSON.stringify(Object.fromEntries([...sizeOf].sort().map(([size, all]) => [size, Object.fromEntries(all)])), null, 1))
if (flags.includes('--words')) {
  const same = {}
  for (const [key, texts] of said) {
    const [size, language, ...rest] = key.split('|'), english = said.get([size, 'en', ...rest].join('|'))
    if (language !== 'en' && english) for (const text of texts) if (english.includes(text)) (same[language] ??= new Set()).add(text)
  }
  writeFileSync(join(out, 'words.json'), JSON.stringify(Object.fromEntries(Object.entries(same).map(([language, texts]) => [language, [...texts].sort()])), null, 1))
}

// One sheet for each kind, small enough to be read at a glance.
const esc = text => text.replace(/[&<>"]/g, c => `&#${c.charCodeAt()};`)
const page = (items, wide) => `<!doctype html><meta charset=utf-8><title>Launcher pictures</title><style>body{margin:16px;background:#ddd;font:13px system-ui;color:#111;display:grid;grid-template-columns:repeat(auto-fill,minmax(${wide}px,1fr));gap:14px}figure{margin:0}img{width:100%;border:2px solid #999;box-sizing:border-box}.bad img{border-color:#c00}.other img{border-color:#06c}</style>` +
  items.map(({ name, state, step, found, change }) => `<figure class="${found.length ? 'bad' : change ? 'other' : ''}"><a href="/out/now/${name}.png"><img src="/out/now/${name}.png"></a><figcaption>${esc(state)} · ${esc(step)}${found.length ? ` · ${found.length} faults` : ''}${change ? ' · ' + change : ''}</figcaption></figure>`).join('')
taken.sort((a, b) => a.name < b.name ? -1 : 1)
for (const group of new Set(taken.map(item => item.group))) for (const lists of [false, true]) {
  const items = taken.filter(item => item.group === group && item.step.includes('--list-') === lists)
  if (!items.length) continue
  const file = `sheet-${group}${lists ? '-lists' : ''}`
  writeFileSync(join(out, file + '.html'), page(items, 480))
  const tab = await open(`${site}/out/${file}.html`, { width: 2000, height: 1200, scale: 1 })
  await sleep(400); await tab.picture(join(out, file + '.png'), true); await tab.close()
}
writeFileSync(join(out, 'index.html'), page(taken, 480).replaceAll('/out/now/', 'now/'))
writeFileSync(join(out, 'faults.txt'), faults.sort().join('\n') + '\n')
if (flags.includes('--accept')) { rmSync(accepted, { recursive: true, force: true }); cpSync(now, accepted, { recursive: true }) }
console.log(`${taken.length} pictures, ${taken.filter(item => item.change).length} other than accepted, ${faults.length} faults, ${broken} scenes without a picture`)
socket.close(); browser.kill(); server.close()
await new Promise(done => browser.on('exit', done)); rmSync(profile, { recursive: true, force: true, maxRetries: 5 })
process.exit(faults.length ? 1 : 0)
