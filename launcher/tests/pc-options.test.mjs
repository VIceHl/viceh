// With the PC renderer, what the page says about an option nobody chose is what the program does.
// src-tauri/src/settings.rs checks pc-options.json, and src-tauri/src/hardware.rs checks pc-resolution.json.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import test from 'node:test'

registerHooks({
  resolve(specifier, context, next) {
    if (specifier.endsWith('.css')) return { url: 'data:text/javascript,', shortCircuit: true }
    return next(/^\.(?!.*\.(ts|js|json)$)/.test(specifier) ? specifier + '.ts' : specifier, context)
  },
})
globalThis.document = { documentElement: {} }
const { state } = await import('../src/state.ts')
const { outputSize } = await import('../src/controls.ts')
const { formatChoiceLabel, formatSliderReadout, renderFieldByKey, settingValue } = await import('../src/render.ts')
const { graphicsSummary } = await import('../src/pages/play.ts')
const json = name => JSON.parse(readFileSync(new URL(name, import.meta.url), 'utf8'))
const options = json('pc-options.json')
const shown = html => html.replace(/<[^>]*>/g, ' ').replace(/[⁦⁩]/g, '').replace(/\s+/g, ' ').trim()

function setup(vendor, values = {}) {
  const launch = { renderer: 'pc', console: 'series-s', resolution: 'default', ultrawide: false }
  state.boot = { defaultLaunch: { ...launch }, singleKeyActions: [] }
  state.config = { activeProfile: 'Default', profiles: {}, language: 'en', theme: { preset: 'vice', colors: {} }, paths: {}, launch }
  state.hardware = { displayWidth: 3840, displayHeight: 2160, vendor }
  state.hardwarePending = false
  state.values = values
  state.pendingSettingWrites = {}
  state.definitions = new Map(options.map(def => [def.key, { label: def.key, description: '', ...def }]))
}

/** What the page says about an option where nobody chose. */
function said(key) {
  const html = renderFieldByKey(key)
  if (/data-slider/.test(html)) return formatSliderReadout(key, 'default').text
  const picked = html.match(/<option value="[^"]*" selected[^>]*>([^<]*)</)
    ?? html.match(/<button(?=[^>]*aria-checked="true")[^>]*>([^]*?)<\/button>/)
  if (picked) return shown(picked[1])
  const input = html.match(/<input(?=[^>]*type="checkbox")[^>]*>/)
  assert.ok(input, key)
  return / checked/.test(input[0]) ? 'on' : 'off'
}

test('every option says what the program does without a choice', () => {
  for (const vendor of [0x1002, 0x10de, 0x8086]) {
    setup(vendor)
    let named = 0
    for (const { key, defaultDetail: usual, choices, advanced } of options) {
      if (advanced || key === 'resolution' || key === 'upscaler_mode' || key === 'upscaler_sharpening') continue
      const text = said(key)
      if (text === 'Auto' || usual == null) {
        // The game decides, or it is a switch, which pages/settings/selector.ts sets from the same definition.
        const twoWays = (usual === 'on' || usual === 'off') && choices.join() === 'off,on'
        assert.match(text, /^Auto/, key)
        assert.ok(usual == null || usual === 'auto' || usual === 'launcher' || twoWays, `${key} does not say that Auto is ${usual}`)
        continue
      }
      const word = key === 'upscaler' ? 'TAAU' : usual === 'game' ? 'Default' : formatChoiceLabel(usual)
      assert.ok(text.toLowerCase().includes(word.toLowerCase()), `${key} says ${text}, the program takes ${usual}`)
      named++
    }
    assert.ok(named > 100)
    assert.equal(settingValue('upscaler'), 'off')
    assert.equal(said('upscaler_sharpening'), 'Auto (Off)')
    setup(vendor, { upscaler: 'fsr' })
    const usual = key => options.find(option => option.key === key).defaultDetail
    assert.equal(said('upscaler_sharpening'), `Auto (${usual('upscaler_sharpening')})`)
    assert.match(said('upscaler_mode'), new RegExp(`^Auto \\(${usual('upscaler_mode')}\\)`, 'i'))
  }
})

test('the resolution and the summary say the size the program is given', () => {
  for (const [display, size] of json('pc-resolution.json')) {
    setup(0x1002)
    const [displayWidth, displayHeight] = display ?? []
    state.hardware = { displayWidth, displayHeight, vendor: 0x1002 }
    assert.equal(outputSize('pc', 'default', state.hardware), size, String(display))
    const label = size.replace('x', '×')
    const lists = [...renderFieldByKey('resolution').matchAll(/<option value="default" selected[^>]*>([^<]*)</g)].map(match => shown(match[1]))
    assert.ok(lists.some(text => text.startsWith(`Auto (${label})`)), lists.join(' | '))
    assert.ok(graphicsSummary().endsWith(`TAAU, ${label}`), graphicsSummary())
  }
})

test('no choice the program does not have is offered', () => {
  setup(0x10de, { upscaler: 'dlss', frame_generation: '4x' })
  for (const { key, choices } of options) {
    const values = [...renderFieldByKey(key).matchAll(/data-seg-value="([^"]*)"/g)].map(match => match[1])
    for (const value of values) assert.ok(value === 'default' || choices.includes(value), `${key} offers ${value}`)
  }
  assert.equal(settingValue('upscaler'), 'off')
})
