import assert from 'node:assert/strict'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { LAUNCHER_LANGUAGES } from '../src/i18n.ts'
import { launcherScript, statements } from './launcher-source.mjs'

// The Prepare step's shader source choice, as the page renders it.
const names = ['shaderSourceName', 'shaderPackLine', 'shaderSourceOffer', 'shaderRadio', 'renderShaderSource']
const parts = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
assert.equal(parts.length, names.length)
const script = launcherScript(parts.map(node => node.getText().replace(/^export /, '')).join('\n'))

function fixture({ source = 'game', use = 'rays', found = null, pack = null, process } = {}) {
  const state = {
    config: { launch: { shaderSource: source, shaderFolder: source === 'folder' ? 'D:/programs' : '', shaderUse: use } },
    shaderSources: { vodkaContinued: found, pack },
    process,
    t: (key, ...values) => key.replace(/\{(\d+)\}/g, (_, index) => values[index]),
    tx: (key, ...values) => state.t(key, ...values),
    esc: String,
    isBusyProcess: () => !!process?.active,
  }
  runInNewContext(script, state)
  return state
}

const radios = html => [...html.matchAll(/data-shader-source="([^"]+)"/g)].map(m => m[1])

test('the vodka-continued choice is offered only when a build is found', () => {
  assert.deepEqual(radios(fixture().renderShaderSource()), ['game', 'folder'])
  assert.deepEqual(radios(fixture({ found: 'C:/Users/a/AppData/Local/Vodka Continued' }).renderShaderSource()), ['game', 'vodka-continued', 'folder'])
  // A saved choice stays visible, so that the player sees what is chosen even when the build has gone.
  assert.deepEqual(radios(fixture({ source: 'vodka-continued' }).renderShaderSource()), ['game', 'vodka-continued', 'folder'])
})

test('how much to use is asked only for another source, and rays alone is the standard', () => {
  assert.doesNotMatch(fixture().renderShaderSource(), /data-shader-use/)
  const html = fixture({ source: 'folder' }).renderShaderSource()
  assert.match(html, /value="rays" data-shader-use="rays" checked/)
  assert.match(html, /Ray tracing only \(standard\)/)
  assert.match(html, /D:\/programs/)
  assert.match(fixture({ source: 'folder', use: 'everything' }).renderShaderSource(), /value="everything" data-shader-use="everything" checked[^]*marked experimental/)
})

test('the pack line names its source and its experimental programs', () => {
  assert.equal(fixture().shaderPackLine(), 'Not made yet')
  assert.equal(fixture({ pack: { kind: 'game' } }).shaderPackLine(), 'The current pack is made from: Your game files')
  const pack = { kind: 'vodka-continued', use: 'rays', counts: { rays_taken: 60, others_taken: 0, known_bad_skipped: 0, experimental_taken: 60, kept_own: 4, left_out: 0 } }
  assert.equal(fixture({ pack }).shaderPackLine(),
    'The current pack is made from: An installed vodka-continued build 60 programs are experimental: not yet seen working with VIceH.')
  assert.match(fixture({ pack }).renderShaderSource(), /id="shader-source-make" data-process="shaders">Make again/)
})

test('a failure with the game files offers vodka-continued in plain words and changes nothing by itself', () => {
  const failed = { kind: 'shaders', active: false, failed: true }
  const s = fixture({ found: 'C:/vc', process: failed })
  assert.match(s.shaderSourceOffer(), /Preparing from your game files failed\.[^]*data-shader-source="vodka-continued"/)
  assert.equal(s.config.launch.shaderSource, 'game')
  assert.equal(fixture({ process: failed }).shaderSourceOffer(), '', 'no build, no offer')
  assert.equal(fixture({ found: 'C:/vc', source: 'folder', process: failed }).shaderSourceOffer(), '', 'not after another source')
  assert.equal(fixture({ found: 'C:/vc', process: { kind: 'shaders', active: false } }).shaderSourceOffer(), '', 'not after success')
})

test('the shader source texts are in every catalog, without first person plural', async () => {
  const keys = ['Shader source', 'Your game files (recommended)', 'An installed vodka-continued build', 'Choose a folder', 'A chosen folder',
    'Your game files', 'Not made yet', 'The current pack is made from: {0}', '{0} programs are experimental: not yet seen working with VIceH.',
    'Preparing from your game files failed. You can try the shaders of your installed vodka-continued build instead.', 'Use vodka-continued',
    'No folder chosen', 'How much to use', 'Ray tracing only (standard)', 'Everything that fits',
    'Only ray tracing programs come from the other source. The rest comes from your game files.',
    'Programs that do not fit come from your game files. Programs not yet seen working with VIceH are marked experimental.', 'Make again',
    'No installed vodka-continued build was found. Choose Your game files, or choose its folder',
    'The chosen shader folder is not there: {0}. Choose it again']
  for (const key of keys) assert.doesNotMatch(key, /\b(we|us|our|ours)\b/i, key)
  const languages = LAUNCHER_LANGUAGES.map(([code]) => code).filter(code => !['en', 'auto'].includes(code))
  assert.equal(languages.length, 14)
  for (const code of languages) {
    const catalog = (await import('../src/locales/' + code + '.ts')).default
    for (const key of keys) {
      assert.ok(catalog[key]?.trim(), code + ' missing ' + key)
      assert.notEqual(catalog[key], key, code + ' untranslated ' + key)
      assert.doesNotMatch(catalog[key], /[\u003f\ufffd\u2014]/u, code + ' ' + key)
      assert.deepEqual(catalog[key].match(/\{\d\}/g), key.match(/\{\d\}/g), code + ' ' + key)
    }
  }
})
