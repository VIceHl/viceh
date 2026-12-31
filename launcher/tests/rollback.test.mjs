import assert from 'node:assert/strict'
import { setImmediate as tick } from 'node:timers/promises'
import { Script } from 'node:vm'
import test from 'node:test'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'

// Run the actual event handlers without booting Tauri, making network calls,
// opening native dialogs, or starting a process. Replace only their host APIs.
const names = ['drawUpdateUi', 'showCheckResult', 'releaseSummary', 'showUpdate', 'dismissUpdate', 'guardRepeat', 'updateBusy', 'showPreviousVersions', 'installUpdate', 'isBusyProcess', 'checkForUpdates', 'updateLocksClose',
  'setUpdateEditingLocked', 'keepUpdates', 'skipUpdate', 'showSkipped', 'setTellUpdates', 'takeOverSkipped', 'goBack', 'pickPath', 'changePath', 'savePath', 'flushPendingWrites', 'saveConfig', 'reportSaveFailure']
const handlers = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
assert.equal(handlers.length, names.length)
const script = new Script(launcherScript("const laterKey = 'vodka.updateLater'\n" + handlers.map(node => node.getText().replace(/^export /, '')).join('\n')), { filename: 'launcher:updater' })
const releases = [{ latestVersion: '0.6.2', assetSize: 123 }, { latestVersion: '0.5.5' }]
const core = 'F:\\fixture\\vodka.exe'

function fixture(renderMenu = false) {
  const requests = [], notices = []
  const regions = Array.from({ length: 5 }, () => ({ inert: false }))
  const state = {
    NOTHING_YET: 'nothing yet', closeDropdown() {}, syncDropdowns() {}, dropdownTarget: field => field,
    modsBusy: false, setupBusy: null, updateRevision: 0, capturingBind: null, regions,
    pathFields: [], cacheEdit: undefined, el: () => null, esc: String, backendText: String,
    starting: false, process: undefined, runtimeBusy: false, updateInstalling: false, updateChecking: false,
    config: { paths: { larpExe: core }, launch: { renderer: 'pc' }, updates: { tell: null, skipped: '', previous: null, beside: null } }, playedVersion: 'VIceH 0.7.1', dismissedVersion: '',
    localStorage: { getItem: () => null, setItem() { assert.fail('the choice belongs to the launcher\'s file') }, removeItem() {} }, refreshSettingsViewPreservingFocus() {},
    chosen: [], async chooseRenderer(...args) { state.chosen.push(args) }, async select(...args) { state.chosen.push(args) }, notices, requests, icons: { chevron: '' },
    t: (text, arg) => text.replace('{0}', arg), tx: (text, arg) => text.replace('{0}', arg), formatBytes: String,
    setNotice: error => notices.push(String(error)),
    updateChrome() {}, boot: {}, updateInfo: null, colorSaveTimer: undefined, bindingsSaveTimer: undefined,
    settingFlushTimer: undefined, configQueue: Promise.resolve(), settingsQueue: Promise.resolve(),
    bindingsQueue: Promise.resolve(), lastSaveFailure: null, flushSettingWrites() {},
    structuredClone, savingCount: 0, updateSyncPill() {},
    invoke(command, args) {
      const request = Promise.withResolvers()
      requests.push({ command, args, ...request })
      return request.promise
    },
    app: { append(dialog) { state.dialog = dialog } },
    Option: class { constructor(text, value) { this.text = text; this.value = value } },
    document: {
      querySelector: key => key === '#app' ? state.app : state.dialog,
      querySelectorAll: () => regions,
      createElement(tag) {
        assert.equal(tag, 'dialog')
        const button = () => ({
          click(detail = 1) { if (!this.disabled && !this.hidden) this.onclick({ detail }) },
          focus() { state.focus = this },
        })
        const fields = {
          h2: {}, p: {},
          '[name="update-what"]:checked': { value: 'both' },
          select: {
            parentElement: { hidden: true }, options: [], value: '',
            add(option) { this.options.push(option) },
            choose(value) { this.value = value; this.onchange() },
            focus() { state.focus = this },
          },
        }
        const cancel = button(), next = { ...button(), hidden: true, disabled: true }
        return {
          cancel, next, picker: fields.select, title: fields.h2, status: fields.p,
          setAttribute() {}, querySelector: key => fields[key], querySelectorAll: () => [cancel, next],
          showModal() { this.open = true }, close() { this.open = false; this.onclose() },
          remove() { state.dialog = null },
        }
      },
    },
  }
  script.runInNewContext(state)
  if (!renderMenu) state.drawUpdateUi = () => {}
  return state
}

async function open(state, list = releases) {
  const ready = state.showPreviousVersions()
  const request = state.requests.at(-1)
  assert.equal(request.command, 'previous_releases')
  request.resolve(list)
  await ready
  return state.dialog
}

test('closing before a deferred reply leaves a fresh picker untouched', async () => {
  const s = fixture()
  const late = s.showPreviousVersions()
  const old = s.dialog
  await s.showPreviousVersions()
  assert.equal(s.requests.length, 1)
  old.cancel.click()
  const fresh = await open(s)
  s.requests[0].resolve([{ latestVersion: '0.4.15' }])
  await late
  assert.equal(old.picker.options.length, 0)
  assert.equal(s.dialog, fresh)
  assert.deepEqual(fresh.picker.options.map(o => o.value), ['', '0.6.2', '0.5.5'])
  assert.equal(fresh.next.disabled, true)
  fresh.picker.choose('0.5.5')
  fresh.next.click()
  fresh.cancel.click()
  fresh.next.click()
  await tick()
  assert.equal(s.requests.length, 2)
  const again = await open(s)
  assert.equal(again.picker.value, '')
  assert.equal(again.next.disabled, true)
})

test('approval pins the selected tag across a concurrent latest check and waits for save completion', async () => {
  const s = fixture(), save = Promise.withResolvers()
  s.flushPendingWrites = () => save.promise
  const latest = s.checkForUpdates(false)
  const dialog = await open(s)
  dialog.picker.choose('0.4.0')
  dialog.next.click()
  assert.equal(dialog.picker.parentElement.hidden, false)
  dialog.picker.choose('0.5.5')
  dialog.next.click()
  assert.match(dialog.title.textContent, /0\.5\.5/)
  assert.equal(s.focus, dialog.cancel)
  dialog.next.click(2) // second half of double click is not confirmation
  assert.equal(dialog.open, true)
  s.requests[0].resolve({ updateAvailable: true, latestVersion: '0.7.0' })
  await latest
  dialog.picker.value = '0.6.2'
  for (const [key, repeat, suppressed] of [['Enter', true, true], [' ', true, true], ['Enter', false, false], ['Escape', true, false]]) {
    let prevented = false
    dialog.onkeydown({ key, repeat, preventDefault() { prevented = true } })
    assert.equal(prevented, suppressed)
  }
  dialog.next.click(0) // keyboard approval
  assert.equal(s.updateInstalling, true)
  await s.installUpdate()
  await s.showPreviousVersions()
  assert.equal(s.requests.length, 2)
  save.resolve()
  await tick()
  assert.equal(s.requests.length, 3)
  const request = s.requests[2]
  assert.equal(request.command, 'install_update')
  assert.equal(request.args.version, 'v0.5.5')
  assert.equal(s.updateInfo.latestVersion, '0.7.0')
  request.reject('fixture install failed')
  await tick()
  assert.equal(s.updateInstalling, false)
  assert.equal(s.updateProgress, undefined)
  assert.deepEqual(s.notices, ['fixture install failed'])
  const forward = s.installUpdate()
  await tick()
  assert.equal(s.requests[3].args.version, null)
  s.requests[3].resolve({})
  await forward
})

test('busy or unsaved state stops a previously opened rollback', async () => {
  for (const block of [{ starting: true }, { process: { active: true } }, { runtimeBusy: true },
    { async flushPendingWrites() { throw new Error('fixture save failure') } }]) {
    const s = fixture(), dialog = await open(s)
    dialog.picker.choose('0.6.2')
    dialog.next.click()
    Object.assign(s, block)
    dialog.next.click()
    await tick()
    assert.equal(s.requests.length, 1)
    assert.equal(s.notices.length, 1)
    assert.equal(s.updateInstalling, false)
  }
})

test('failed and empty histories never expose an install action and can be retried', async () => {
  const s = fixture()
  const failed = s.showPreviousVersions()
  s.requests[0].reject('offline')
  await failed
  assert.match(s.dialog.status.textContent, /Could not load/)
  assert.equal(s.dialog.next.hidden, true)
  s.dialog.cancel.click()
  const empty = await open(s, [])
  assert.match(empty.status.textContent, /No older versions/)
  assert.equal(empty.next.hidden, true)
  empty.cancel.click()
  assert.equal((await open(s)).next.hidden, false)
})

test('user close stays available until files are being installed and returns on failure', () => {
  const s = fixture()
  s.updateInstalling = true
  for (const stage of ['checking', 'downloading', 'verifying', 'installing', 'restarting']) {
    s.updateProgress = { stage }
    assert.equal(s.updateLocksClose(), stage === 'installing' || stage === 'restarting')
  }
  s.updateInstalling = false
  assert.equal(s.updateLocksClose(), false)
})

test('a failed runner save cannot redirect a later update or unrelated write', async () => {
  const s = fixture()
  const other = 'F:/other/vodka.exe'
  const editing = s.changePath('larpExe', other)
  s.requests[0].resolve()
  await tick()
  assert.equal(s.requests[1].command, 'save_config')
  assert.equal(s.requests[1].args.config.paths.larpExe, other)
  assert.equal(s.config.paths.larpExe, core)
  const unrelated = s.saveConfig()
  s.requests[1].reject('fixture write failure')
  assert.equal(await editing, false)
  await tick()
  assert.equal(s.requests[2].args.config.paths.larpExe, core)
  s.requests[2].resolve()
  await unrelated
  const update = s.installUpdate()
  await tick()
  assert.equal(s.requests[3].command, 'install_update')
  s.requests[3].resolve({})
  await update
})

test('rollback drains nested writes and ignores late path validation and stale picker replies', async () => {
  const s = fixture(), picker = Promise.withResolvers(), pendingConfig = Promise.withResolvers()
  s.open = () => picker.promise
  const choosing = s.pickPath('larpExe')
  const validating = s.changePath('larpExe', 'F:/other/vodka.exe')
  assert.equal(s.requests[0].command, 'check_path')
  const bindings = Promise.withResolvers()
  s.bindingsQueue = bindings.promise.then(() => { s.configQueue = pendingConfig.promise })
  const install = s.installUpdate('v0.5.5')
  assert.ok(s.regions.every(region => region.inert))
  bindings.resolve()
  await tick()
  assert.equal(s.requests.length, 1)
  pendingConfig.resolve()
  await tick()
  assert.equal(s.requests[1].command, 'install_update')
  await s.changePath('larpExe', 'F:/changed/vodka.exe')
  s.requests[0].resolve()
  await validating
  assert.equal(s.config.paths.larpExe, core)
  s.requests[1].reject('download failed')
  await install
  assert.ok(s.regions.every(region => !region.inert))
  picker.resolve('F:/stale/vodka.exe')
  await choosing
  assert.equal(s.requests.length, 2)
  assert.equal(s.config.paths.larpExe, core)
})

test('forward review guards double clicks, held keys, concurrent work and repeated approval', async () => {
  const s = fixture()
  s.updateInfo = { latestVersion: '0.7.2', updateAvailable: true, notes: '## Changes\n- Fix a display issue' }
  assert.equal(s.releaseSummary(s.updateInfo), 'Fix a display issue')
  for (const lock of ['starting', 'runtimeBusy', 'modsBusy', 'setupBusy', 'updateInstalling', 'updateChecking']) {
    s[lock] = true
    s.showUpdate()
    assert.equal(s.dialog, undefined, lock)
    s[lock] = false
  }
  s.showUpdate()
  const dialog = s.dialog
  assert.match(dialog.innerHTML, /Fix a display issue/)
  assert.match(dialog.innerHTML, /settings, saves and shader cache are kept/)
  assert.match(dialog.innerHTML, /will verify the download against the SHA-256 checksum/)
  assert.doesNotMatch(dialog.innerHTML, /Verified with SHA-256/)
  let repeats = 0
  for (const key of ['Enter', ' ', 'Escape']) dialog.onkeydown({ key, repeat: true, preventDefault() { repeats++ } })
  assert.equal(repeats, 2)
  dialog.next.onclick({ detail: 2 })
  assert.equal(dialog.open, true)
  s.runtimeBusy = true
  dialog.next.onclick({ detail: 1 })
  assert.equal(s.requests.length, 0)
  s.runtimeBusy = false
  s.showUpdate()
  const next = s.dialog.next
  next.onclick({ detail: 0 })
  next.onclick({ detail: 0 })
  await tick()
  assert.equal(s.requests.length, 1)
  assert.equal(s.requests[0].command, 'install_update')
  assert.equal(s.requests[0].args.version, null)
  s.requests[0].resolve({})
})

test('manual checking keeps the trigger focusable, ignores duplicates and shows both versions', async () => {
  const s = fixture(true)
  const button = () => ({ classList: { toggle() {} }, setAttribute(key, value) { this[key] = value } })
  const rail = button(), check = button()
  const elements = { 'menu-check': check, 'rail-update-btn': rail, 'update-result': button(), 'update-menu': { matches: () => true } }
  s.boot = { appVersion: '0.7.1' }
  s.icons.download = '<svg/>'
  s.el = id => elements[id]
  for (const error of [false, true]) {
    const before = s.requests.length
    const pending = s.checkForUpdates(true)
    assert.equal(check['aria-disabled'], 'true')
    assert.ok(!check.disabled)
    await s.checkForUpdates(true)
    assert.equal(s.requests.length, before + 1)
    if (error) s.requests.at(-1).reject('offline')
    else s.requests.at(-1).resolve({ updateAvailable: true, latestVersion: '0.7.2' })
    await pending
    assert.equal(check['aria-disabled'], 'false')
    assert.ok(!check.disabled)
    assert.match(rail['aria-label'], /0\.7\.1.*0\.7\.2/)
    assert.match(rail.innerHTML, /rail-update-ver.*0\.7\.1.*rail-update-label.*0\.7\.2/)
  }
})

/** The page with a banner, and what it shows after a check that found this. */
function withBanner(updates = {}) {
  const s = fixture(true)
  const node = () => ({ dataset: {}, classList: { toggle(name, on) { this[name] = on } }, setAttribute() {}, matches: () => true, querySelector: () => ({}), focus() {} })
  s.elements = { 'update-banner': node(), 'rail-update-btn': node(), 'update-result': node(), 'update-menu': node() }
  s.el = id => s.elements[id]
  s.boot = { appVersion: '0.7.1' }
  s.icons.download = ''
  s.ready = true
  Object.assign(s.config.updates, updates)
  s.banner = () => s.elements['update-banner'].hidden ? '' : s.elements['update-banner'].innerHTML
  s.find = async (manual, found) => {
    s.updateInfo = undefined
    const done = s.checkForUpdates(manual)
    const request = s.requests.at(-1)
    if (request?.command === 'check_update') request.resolve({ releaseName: 'x', notes: 'Shorter waits.', updateAvailable: true, takesBuild: true, ...found })
    await done
  }
  return s
}

test('Later is for this start only, and nothing is saved', async () => {
  const s = withBanner()
  await s.find(false, { latestVersion: '0.7.2' })
  assert.match(s.banner(), /VIceH 0\.7\.2 is available[\s\S]*Shorter waits\.[\s\S]*Skip this version[\s\S]*Later[\s\S]*Update/)
  s.dismissUpdate()
  assert.equal(s.banner(), '')
  assert.deepEqual(s.requests.map(r => r.command), ['check_update'])
  const next = withBanner()
  await next.find(false, { latestVersion: '0.7.2' })
  assert.notEqual(next.banner(), '')
})

test('a skipped version stays away after a start, the next one shows', async () => {
  const s = withBanner()
  await s.find(false, { latestVersion: '0.7.2' })
  s.skipUpdate()
  await tick()
  assert.equal(s.banner(), '')
  assert.equal(s.requests.at(-1).command, 'save_config')
  const { updates } = s.requests.at(-1).args.config
  assert.equal(updates.skipped, '0.7.2')
  const next = withBanner(updates)
  await next.find(false, { latestVersion: '0.7.2' })
  assert.equal(next.banner(), '')
  await next.find(false, { latestVersion: '0.7.3' })
  assert.match(next.banner(), /0\.7\.3/)
})

test('Never asks nobody at the start, and the check by hand still works', async () => {
  const s = withBanner({ tell: 'never' })
  await s.checkForUpdates(false)
  assert.equal(s.requests.length, 0)
  await s.find(true, { latestVersion: '0.7.2' })
  assert.match(s.elements['update-result'].textContent, /VIceH 0\.7\.2 is available/)
  assert.match(s.banner(), /0\.7\.2/)
})

test('a new choice is saved before the next check asks, and Never asks nothing', async () => {
  const s = withBanner()
  await s.find(false, { latestVersion: '0.7.2-rc1' })
  const done = s.setTellUpdates('finished')
  await tick()
  assert.equal(s.banner(), '')
  assert.deepEqual(s.requests.map(r => r.command), ['check_update', 'save_config'])
  assert.equal(s.requests[1].args.config.updates.tell, 'finished')
  s.requests[1].resolve()
  await done
  assert.equal(s.requests.at(-1).command, 'check_update')
  s.requests.at(-1).resolve({ updateAvailable: false })
  await tick()
  const before = s.requests.length
  const never = s.setTellUpdates('never')
  await tick()
  s.requests.at(-1).resolve()
  await never
  assert.deepEqual(s.requests.slice(before).map(r => r.command), ['save_config'])
})

test('Show again forgets the skipped version and what was put off', async () => {
  const s = withBanner({ skipped: '0.7.2' })
  s.dismissedVersion = '0.7.2'
  s.showSkipped()
  assert.equal(s.config.updates.skipped, '')
  const check = s.requests.find(r => r.command === 'check_update')
  check.resolve({ updateAvailable: true, latestVersion: '0.7.2', releaseName: '', notes: '' })
  await tick()
  assert.match(s.banner(), /0\.7\.2/)
})

test('a version skipped in the earlier place moves to the launcher\'s file once', async () => {
  const saved = new Map([['vodka.updateLater', '0.7.2']])
  const storage = { getItem: key => saved.get(key), removeItem: key => saved.delete(key) }
  const s = withBanner()
  s.localStorage = storage
  await s.find(false, { latestVersion: '0.7.2' })
  await tick()
  assert.equal(s.banner(), '')
  const write = s.requests.find(r => r.command === 'save_config')
  assert.equal(write.args.config.updates.skipped, '0.7.2')
  assert.equal(saved.size, 1, 'kept until the file has it')
  write.resolve()
  await tick()
  assert.equal(saved.size, 0)
  // What the file says wins over an old value.
  saved.set('vodka.updateLater', '0.7.1')
  const next = withBanner({ skipped: '0.7.2' })
  next.localStorage = storage
  await next.find(false, { latestVersion: '0.7.3' })
  assert.equal(next.config.updates.skipped, '0.7.2')
  assert.equal(saved.size, 0)
})

test('the choice goes to the backend: both, or the launcher only', async () => {
  for (const [value, build] of [['both', true], ['launcher', false]]) {
    const s = withBanner()
    await s.find(false, { latestVersion: '0.7.2' })
    s.dialog = undefined
    s.showUpdate()
    assert.match(s.dialog.innerHTML, /value="both" checked[\s\S]*value="launcher">/)
    s.dialog.querySelector('[name="update-what"]:checked').value = value
    s.dialog.next.onclick({ detail: 1 })
    await tick()
    const request = s.requests.at(-1)
    assert.equal(request.command, 'install_update')
    assert.deepEqual({ ...request.args }, { version: null, build })
    request.resolve({})
  }
})

test('an update that leaves the build out by itself says why', async () => {
  for (const [takesBuild, why] of [[true, false], [false, true]]) {
    const s = withBanner()
    await s.find(false, { latestVersion: '0.7.2', takesBuild })
    s.dialog = undefined
    s.showUpdate()
    assert.equal(/value="launcher" checked/.test(s.dialog.innerHTML), why)
    assert.equal(/did not come with this launcher/.test(s.dialog.innerHTML), why)
  }
})

test('another project\'s renderer is not exchanged, and a build alone opens the list of versions', async () => {
  const other = withBanner()
  other.config.launch.renderer = 'classic'
  await other.find(false, { latestVersion: '0.7.2', takesBuild: false })
  other.dialog = undefined
  other.showUpdate()
  assert.doesNotMatch(other.dialog.innerHTML, /update-why/)
  assert.match(other.dialog.innerHTML, /updates only the launcher/)
  assert.doesNotMatch(other.dialog.innerHTML, /update-what/)
  const build = withBanner()
  await build.find(false, { latestVersion: '0.7.2', updateAvailable: false, buildAvailable: true })
  assert.notEqual(build.banner(), '')
  build.dialog = undefined
  build.showUpdate()
  assert.deepEqual(build.chosen, [['pc', true, '0.7.2']])
})

test('Go back takes the earlier build with one click and does not offer the one it left', async () => {
  const s = withBanner()
  s.updateInfo = { latestVersion: '0.7.2' }
  s.previousBuild = ['0.7.1', 'v0.7.1']
  await s.goBack()
  assert.deepEqual(s.chosen, [['pc', 'v0.7.1']])
  assert.equal(s.config.updates.skipped, '0.7.2')
  s.config.updates.skipped = ''
  s.select = async () => { throw new Error('in use') }
  await s.goBack()
  assert.equal(s.config.updates.skipped, '')
  assert.deepEqual(s.notices, ['Error: in use'])
  s.previousBuild = null
  s.select = async () => assert.fail('nothing to go back to')
  await s.goBack()
})

test('manual checks always give feedback', async () => {
  const s = withBanner()
  const result = s.elements['update-result']
  await s.find(true, { updateAvailable: false })
  assert.equal(result.textContent, "You're up to date")
  for (const [answer, error] of [['offline', true], ['nothing yet', false]]) {
    const pending = s.checkForUpdates(true)
    s.requests.at(-1).reject(answer)
    await pending
    assert.equal(result.textContent, answer)
    assert.equal(result.classList.error, error)
  }
})
