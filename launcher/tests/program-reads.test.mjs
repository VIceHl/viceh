// Every option shown for the new program is one it reads, and the other way round.
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { registerHooks } from 'node:module'
import test from 'node:test'
registerHooks({
  resolve(specifier, context, next) {
    return next(specifier.startsWith('.') && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
  },
})
const { ownInNewProgram, unreadByNewProgram } = await import('../src/pages/settings/sections.ts')
const { unreadBindings } = await import('../src/controls.ts')
const at = path => new URL(path, import.meta.url)

/** The crates the program is made of, from its own manifest and theirs. */
function crates(name, found = new Set()) {
  if (found.has(name)) return found
  found.add(name)
  const needs = readFileSync(at(`../../crates/${name}/Cargo.toml`), 'utf8').split('[dev-dependencies]')[0]
  for (const [, next] of needs.matchAll(/^((?:hustler|larp)-[\w-]+)\s*[.=]/gm)) crates(next, found)
  return found
}
const program = [...crates('hustler-pc')].flatMap(name =>
  readdirSync(at(`../../crates/${name}/src`), { recursive: true })
    .filter(file => file.endsWith('.rs') && !/tests?\.rs$/.test(file))
    .map(file => readFileSync(at(`../../crates/${name}/src/${file.replaceAll('\\', '/')}`), 'utf8'))).join('\n')
const reads = name => new RegExp(`"${name}"`).test(program)

test('what is hidden for the new program is not read by it', () => {
  for (const [key, name] of Object.entries(unreadByNewProgram)) {
    if (/^(LARP|VICEH)_/.test(name) && key !== 'ultrawide') assert.ok(!reads(name), `${key} is hidden, but ${name} is read`)
  }
})

test('a key the new program does not know is not offered for it', () => {
  for (const key of unreadBindings) assert.ok(!reads(key[0].toUpperCase() + key.slice(1)), key)
})

test('an option the new program has itself is not offered twice', () => {
  const start = readFileSync(at('../src-tauri/src/process/new_program.rs'), 'utf8')
  for (const own of Object.values(ownInNewProgram)) assert.ok(reads(own), own)
  assert.doesNotMatch(start, /LARP_(VSYNC|SUBRENDER_WORKERS|DSTORAGE_CACHE_GB)/)
})

test('what the launcher tells the new program is read by it', () => {
  const start = readFileSync(at('../src-tauri/src/process/new_program.rs'), 'utf8')
  const environment = readFileSync(at('../src-tauri/src/process/environment.rs'), 'utf8')
  const shared = environment.split('pub(super) fn shared_options')[1].split('\n}\n')[0]
  const names = [...(start + shared).matchAll(/"((?:LARP|VICEH)_\w+)"/g)].map(match => match[1])
  assert.ok(names.length > 15)
  for (const name of new Set(names)) assert.ok(reads(name), `${name} is set, but not read`)
})
