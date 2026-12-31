import assert from 'node:assert/strict'
import test from 'node:test'
import ts from 'typescript'
import { runInNewContext } from 'node:vm'
import { launcherScript, statements } from './launcher-source.mjs'

const pick = name => statements.find(item => ts.isFunctionDeclaration(item) ? item.name?.text === name
  : ts.isVariableStatement(item) && item.declarationList.declarations[0].name.getText() === name).getText().replace(/^export /, '')

test('the player sees each file of the report whole and as text', () => {
  const s = { esc: text => text.replaceAll('<', '&lt;'), tx: text => text, formatBytes: size => size + ' B', TextEncoder }
  runInNewContext(launcherScript(pick('about') + '\n' + pick('reportFiles')), s)
  const html = s.reportFiles([{ name: 'report.txt', text: 'from <HOME>\nend' }, { name: 'launcher-log.txt', text: 'é' }])
  assert.match(html, /report\.txt.*15 B/s)
  assert.match(html, /from &lt;HOME>\nend<\/pre>/)
  assert.match(html, /launcher-log\.txt.*2 B/s)
})

test('every failure leads to the log and to a report, and stands in the log itself', () => {
  const host = { classList: { toggle() {} }, scrollIntoView() {} }, written = []
  const s = { el: () => host, tx: text => text, t: text => text, esc: String, backendText: String, icons: {}, notice: undefined, noteError: text => written.push(text) }
  runInNewContext(launcherScript(['setNotice', 'renderNoticeActions', 'renderNotice'].map(pick).join('\n')), s)
  s.setNotice('The disk is full', true)
  assert.match(host.innerHTML, /The disk is full.*open-logs.*make-report/s)
  s.setNotice('Saved')
  assert.doesNotMatch(host.innerHTML, /open-logs/)
  s.setNotice('Game files are damaged', true, [{ label: 'Choose', action: 'notice-pick-game' }])
  assert.match(host.innerHTML, /notice-pick-game/)
  assert.deepEqual(written, ['The disk is full', 'Game files are damaged'])
})
