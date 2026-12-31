import assert from 'node:assert/strict'
import test from 'node:test'
import ts from 'typescript'
import { runInNewContext } from 'node:vm'
import { launcherScript, statements } from './launcher-source.mjs'

const node = statements.find(item => ts.isFunctionDeclaration(item) && item.name?.text === 'versionChoices')
const s = { t: text => text, config: { launch: { developer: false } } }
runInNewContext(launcherScript(node.getText().replace(/^export /, '')), s)
const of = (version, channel) => ({ version, channel, tag: 'v-' + version, size: 1 })
const labels = versions => JSON.parse(JSON.stringify(s.versionChoices('Vodka Continued', versions).map(choice => choice.label)))

test('each kind names the version it stands for, with the project beside it', () => {
  assert.deepEqual(labels([of('test-3', 'trial'), of('1.1.4-beta.2', 'candidate'), of('1.1.3', 'stable'), of('1.1.2', 'stable')]), [
    'Stable · Vodka Continued 1.1.3', 'Latest · Vodka Continued 1.1.4-beta.2', 'Vodka Continued 1.1.2',
  ])
})

test('kinds that lead to one version are named once, and tests are not offered', () => {
  assert.deepEqual(labels([of('1.1.3', 'stable'), of('1.1.3-beta.1', 'candidate')]), [
    'Stable · Vodka Continued 1.1.3', 'Release candidate · Vodka Continued 1.1.3-beta.1',
  ])
  assert.deepEqual(labels([of('test-3', 'trial')]), [])
})

test('developer mode names test builds as such, never as the latest', () => {
  s.config.launch.developer = true
  assert.deepEqual(labels([of('test-3', 'trial'), of('1.1.3', 'stable')]), [
    'Stable · Vodka Continued 1.1.3', 'Test build · Vodka Continued test-3',
  ])
})
