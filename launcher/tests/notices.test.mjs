import assert from 'node:assert/strict'
import test from 'node:test'
import ts from 'typescript'
import { runInNewContext } from 'node:vm'
import { launcherScript, statements } from './launcher-source.mjs'

function fixture(names, extra = {}) {
  const nodes = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
  assert.equal(nodes.length, names.length)
  const timers = []
  const host = { held: false, matches: () => host.held }
  const s = {
    timers, host, renderNotice() {}, el: id => id === 'notice' ? host : null, t: String,
    window: { setTimeout(run, ms) { timers.push({ run, ms }) } }, ...extra,
  }
  runInNewContext(launcherScript(nodes.map(node => node.getText().replace(/^export /, '')).join('\n')), s)
  return s
}
const notices = ['setNotice', 'flashNotice']

test('a message that something is done goes away by itself, an error stays', () => {
  const s = fixture(notices)
  s.flashNotice('Saves backed up.')
  assert.equal(s.notice.text, 'Saves backed up.')
  s.timers.shift().run()
  assert.equal(s.notice, undefined)
  s.setNotice('Disk full', true)
  assert.equal(s.timers.length, 0)
})

test('a message never takes a later one with it, not even one with the same words', () => {
  const s = fixture(notices)
  s.flashNotice('Reloaded')
  s.setNotice('Disk full', true)
  s.timers.shift().run()
  assert.equal(s.notice.text, 'Disk full')
  s.flashNotice('Reloaded')
  s.flashNotice('Reloaded')
  s.timers.shift().run()
  assert.equal(s.notice.text, 'Reloaded')
  s.timers.shift().run()
  assert.equal(s.notice, undefined)
})

test('a message waits while the pointer or the focus is on it', () => {
  const s = fixture(notices)
  s.flashNotice('Reloaded')
  s.host.held = true
  s.timers.shift().run()
  assert.equal(s.notice.text, 'Reloaded')
  s.host.held = false
  s.timers.shift().run()
  assert.equal(s.notice, undefined)
})

function reloading(saveSettings) {
  const calls = []
  const s = fixture([...notices, 'refreshSettings', 'flushSettingWrites'], {
    calls, config: { paths: { dataDir: 'data' }, activeProfile: 'Mine' }, definitions: new Map(), values: {}, tab: 'Play',
    settingsQueue: Promise.resolve(), configQueue: Promise.resolve(), pendingSettingWrites: { gamma: '15' },
    savingCount: 0, settingsRequest: 0, updateSyncPill() {}, updateQuickGraphics() {}, flashSaved() {},
    reportSaveFailure(error) { s.saveError = { message: String(error) } },
    async invoke(command, args) {
      calls.push(command)
      if (command === 'save_settings') return saveSettings(args.changes)
      return command === 'load_settings' ? { gamma: '15' } : null
    },
  })
  s.window.clearTimeout = () => {}
  return s
}

test('Reload INI writes the last change first and says that changes are saved', async () => {
  const s = reloading(async changes => changes)
  await s.refreshSettings(true)
  assert.deepEqual(s.calls, ['save_settings', 'load_settings', 'load_vram_observed'])
  assert.equal(s.notice.text, 'Reloaded settings.ini from disk.\nChanges save automatically')
  assert.equal(s.timers.length, 1)
})

test('Reload INI does not speak of saved changes after a failed write', async () => {
  const s = reloading(async () => { throw 'Read only' })
  await s.refreshSettings(true)
  assert.equal(s.notice.text, 'Reloaded settings.ini from disk.')
})

test('the version follows the chosen core, and a late answer for the core before is dropped', async () => {
  const answers = []
  const s = fixture(['refreshPlayedVersion'], {
    config: { paths: { larpExe: 'old' } }, tab: 'Settings', drawn: 0, redrawn: 0,
    drawUpdateUi() { s.drawn++ }, refreshSettingsViewPreservingFocus() { s.redrawn++ },
  })
  // The fixture's state and functions share one object, so the answer takes the place of the function.
  const ask = () => { const answer = Promise.withResolvers(); answers.push(answer); return answer.promise }
  s.playedVersion = ask
  const before = s.refreshPlayedVersion()
  s.config.paths.larpExe = 'new'
  const after = s.refreshPlayedVersion()
  answers[1].resolve({ version: 'VIceH 2', previous: null })
  await after
  answers[0].resolve({ version: 'VIceH 1', previous: null })
  await before
  assert.equal(s.playedVersion, 'VIceH 2')
  assert.deepEqual([s.drawn, s.redrawn], [1, 1])
  s.playedVersion = ask
  const failed = s.refreshPlayedVersion()
  answers[2].reject('unreadable')
  await failed
  assert.equal(s.playedVersion, '')
})

test('Reload INI is answered when a newer read overtakes it, also when it fails', async () => {
  const s = reloading(async changes => changes)
  const invoke = s.invoke
  s.invoke = async (command, args) => {
    if (command === 'load_settings') s.settingsRequest++
    return invoke(command, args)
  }
  await s.refreshSettings(true)
  assert.match(s.notice.text, /^Reloaded settings\.ini/)
  assert.deepEqual(structuredClone(s.values), { gamma: '15' })
  s.invoke = async command => {
    s.settingsRequest++
    if (command === 'load_settings') throw 'Unreadable'
  }
  await s.refreshSettings(true)
  assert.equal(s.notice.text, 'Unreadable')
  s.setNotice()
  await s.refreshSettings()
  assert.equal(s.notice, undefined)
})

test('a key conflict leaves once another key is taken, another message stays', () => {
  const s = fixture([...notices, 'clearNotice', 'commitCapturedKey'], {
    boot: { singleKeyActions: [] }, bindingsState: { keys: { B: [] } }, values: {}, saved: 0,
    shortcutConflict: (_, key) => key === 'F1', bindingKeyId: String, drawSettingsTabContent() {}, persistBindings() { s.saved++ },
  })
  const press = key => { s.capturingBind = { action: 'B', index: null }; s.commitCapturedKey(key) }
  press('F1')
  assert.equal(s.notice.text, 'That key is already in use.')
  press('G')
  assert.equal(s.notice, undefined)
  s.setNotice('Disk full', true)
  press('H')
  assert.equal(s.notice.text, 'Disk full')
  assert.equal(s.saved, 2)
})

test('PC checks run again when what they were asked about changed, and skip console advice for the PC renderer', async () => {
  const answers = []
  const s = fixture(['refreshPcChecks'], {
    config: { launch: { renderer: 'classic', console: 'series-x' } }, tab: 'Play', texture: 'full', setupRevision: 0, setupChecks: [],
    pictureProfile: launch => launch.renderer === 'pc' ? 'pc' : launch.console, settingValue: () => s.texture,
    updateChrome() {}, updateSetupBadge() {}, setNotice() {}, setupReport: {},
    invoke(_, { config, texture }) {
      const answer = Promise.withResolvers()
      answers.push({ asked: [config.launch.renderer, texture], answer })
      return answer.promise
    },
  })
  const rows = [{ id: 'preset' }, { id: 'pagefile' }]
  const run = s.refreshPcChecks()
  s.texture = '1 level down'
  answers[0].answer.resolve([{ id: 'stale' }])
  while (answers.length < 2) await new Promise(setImmediate)
  answers[1].answer.resolve(rows)
  await run
  assert.deepEqual(answers.map(({ asked }) => asked[1]), ['full', '1 level down'])
  assert.deepEqual(Array.from(s.setupChecks, check => check.id), ['preset', 'pagefile'])
  s.config.launch.renderer = 'pc'
  const pc = s.refreshPcChecks()
  answers[2].answer.resolve(rows)
  await pc
  assert.equal(answers.length, 3)
  assert.deepEqual(Array.from(s.setupChecks, check => check.id), ['pagefile'])
})
