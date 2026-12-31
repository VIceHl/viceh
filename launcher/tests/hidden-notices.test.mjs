import assert from 'node:assert/strict'
import { Script } from 'node:vm'
import test from 'node:test'
import ts from 'typescript'
import { launcherScript, statements } from './launcher-source.mjs'

const names = ['mayHide', 'isHidden', 'keptCoreKeys', 'anyHidden', 'hideNotice', 'showHiddenNotices']
const functions = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
const script = new Script(launcherScript("const keptCores = 'vodka.keep-core.'\n" + functions.map(node => node.getText().replace(/^export /, '')).join('\n')))

function fixture() {
  const s = {
    saves: 0, config: { hiddenNotices: [] }, keptCorePair: '', boot: { platform: { requiredChecks: ['cpu', 'shaders'] } },
    localStorage: Object.defineProperty({ 'vodka.keep-core.a.b': '1', 'vodka.saveFolders': '[]' }, 'removeItem', { value(key) { delete this[key] } }),
    renderPane() {}, updateChrome() {}, refreshSettingsViewPreservingFocus() {},
    async saveConfig() { s.saves++ },
  }
  script.runInNewContext(s)
  return s
}

test('only advice can be hidden, never what is broken, required or about space for saves', () => {
  const s = fixture()
  assert.ok(s.mayHide({ id: 'hags', status: 'warn' }))
  assert.ok(s.mayHide({ id: 'preset', status: 'info' }))
  for (const check of [{ id: 'hags', status: 'bad' }, { id: 'hags', status: 'ok' }, { id: 'hags', status: 'warn', pendingRestart: true },
    { id: 'shaders', status: 'warn' }, { id: 'gamefiles', status: 'warn' }, { id: 'disk', status: 'warn' }]) assert.ok(!s.mayHide(check), JSON.stringify(check))
})

test('hidden advice returns when it gets worse, and all of it with one click', () => {
  const s = fixture()
  s.hideNotice('hags')
  s.hideNotice('hags')
  assert.deepEqual([...s.config.hiddenNotices], ['hags'])
  assert.equal(s.saves, 1)
  assert.ok(s.isHidden({ id: 'hags', status: 'warn' }))
  assert.ok(!s.isHidden({ id: 'hags', status: 'bad' }))
  assert.ok(!s.isHidden({ id: 'pcie', status: 'warn' }))
  s.keptCorePair = 'vodka.keep-core.a.b'
  assert.ok(s.anyHidden())
  s.showHiddenNotices()
  assert.ok(!s.anyHidden())
  assert.deepEqual(Object.keys(s.localStorage), ['vodka.saveFolders'])
})
