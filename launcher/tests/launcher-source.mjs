import { readdirSync, readFileSync } from 'node:fs'
import ts from 'typescript'

// Keep each node attached to its own source file for getText() and parent traversal.
const root = new URL('../src/', import.meta.url)
export const modules = readdirSync(root, { recursive: true })
  .map(path => path.replaceAll('\\', '/'))
  .filter(path => path.endsWith('.ts') && !path.startsWith('locales/'))
  .sort()
  .map(path => ts.createSourceFile(path, readFileSync(new URL(path, root), 'utf8'), ts.ScriptTarget.Latest, true))
export const statements = modules.flatMap(file => [...file.statements])

// The VM fixtures supply both mutable state and redraw callbacks on their global object.
// A fixture that says nothing about the look gets a page where it changes nothing.
const look = 'globalThis.applyLook ??= () => {}; globalThis.countsInDesign ??= () => true; globalThis.lookKeys ??= []\n'
export function launcherScript(source) {
  return ts.transpileModule('const state = globalThis, views = globalThis\n' + look + source, {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.None },
  }).outputText
}
