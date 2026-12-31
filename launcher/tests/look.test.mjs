import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import test from 'node:test'

registerHooks({
  resolve(specifier, context, next) {
    return next(/^\.(?!.*\.(ts|js|json)$)/.test(specifier) ? specifier + '.ts' : specifier, context)
  },
})
const marks = new Set()
globalThis.document = { documentElement: { toggleAttribute: (name, on) => on ? marks.add(name) : marks.delete(name) } }
const { state } = await import('../src/state.ts')
const { applyLook, countsInDesign, lookKeys, usualInDesign } = await import('../src/look.ts')
const program = readFileSync(new URL('../../crates/hustler-pc/src/settings/ours.rs', import.meta.url), 'utf8')

function choose(values) {
  state.values = values
  state.pendingSettingWrites = {}
  applyLook()
  return [...marks].sort()
}

test('a design marks the page, and the classic one leaves it as it was', () => {
  state.definitions = new Map()
  assert.deepEqual(choose({}), [])
  assert.deepEqual(choose({ panel_design: 'Classic', panel_round: 'on', panel_calm: 'on' }), [])
  assert.deepEqual(choose({ panel_design: 'VIceH-Marina' }), ['data-calm', 'data-rail', 'data-round', 'data-upright'])
  assert.deepEqual(choose({ panel_design: 'VIceH-Marina', panel_round: 'off', panel_slant: 'on' }), ['data-calm', 'data-rail'])
  assert.deepEqual(choose({ panel_round: 'on' }), ['data-round'])
})

test('what an option is without a choice follows the design, as in the program', () => {
  const definition = { key: 'panel_glass', defaultDetail: 'off' }
  state.definitions = new Map([['panel_glass', definition]])
  choose({ panel_design: 'VIceH-Marina' })
  assert.equal(definition.defaultDetail, 'on')
  choose({})
  assert.equal(definition.defaultDetail, 'off')
  const rule = program.split('fn usual_in(')[1].split('\n}')[0]
  assert.match(rule, /"panel_glass" \| "panel_rim" \| "panel_round" \| "panel_calm" => switch\(marina\)/)
  assert.match(rule, /"panel_slant" => switch\(!marina\)/)
  assert.match(rule, /"panel_blur" => Some\("medium"\)/)
  assert.match(rule, /"panel_bend" => Some\("on"\)/)
  assert.match(rule, /if classic \{ "100%" \} else if marina \{ "60%" \} else \{ "80%" \}/)
  const ofDesign = [...program.split('OF_A_DESIGN: [&str; 8] =')[1].split(';')[0].matchAll(/"(\w+)"/g)].map(m => m[1])
  for (const design of ['VIceH', 'VIceH-Marina', 'Classic']) for (const key of ofDesign) assert.ok(usualInDesign(key, design), `${design} ${key}`)
  assert.deepEqual(lookKeys.filter(key => !program.includes(`"${key}"`)), [])
})

test('rows that do nothing in a design are not drawn', () => {
  choose({})
  assert.ok(!countsInDesign('panel_blur') && !countsInDesign('f9_bar_inside') && countsInDesign('panel_glass'))
  choose({ panel_design: 'VIceH-Marina', f9_simple: 'bar' })
  assert.ok(countsInDesign('panel_blur') && countsInDesign('f9_bar_inside'))
  choose({ panel_design: 'Classic', panel_glass: 'on' })
  assert.deepEqual(lookKeys.filter(countsInDesign), ['panel_design', 'panel_theme'])
  assert.ok(countsInDesign('overlay_opacity') && !countsInDesign('f9_opacity'))
})
