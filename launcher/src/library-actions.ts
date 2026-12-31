import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import { confirmAction } from './confirm'
import { flashNotice, setNotice } from './feedback'
import { t } from './i18n'
import { agreeToLibraries } from './libraries'
import { saveConfig } from './persistence'
import { finishRuntimeInstall, refreshRuntimes } from './pages/system'
import { isBusyProcess, tx } from './render'
import { state } from './state'
import type { Package } from './types'
import { helpText } from './ui'
import { views } from './views'

function blocked(): boolean {
  return state.runtimeBusy || !!state.runtimeAuto?.active || !!state.setupBusy || state.updateInstalling || isBusyProcess() || !state.config.paths.larpExe
}

async function change(command: string, args: Record<string, unknown>, done: string): Promise<void> {
  state.runtimeBusy = true
  const request = ++state.runtimeRequest
  views.updateChrome()
  try {
    const packages = await invoke<Package[]>(command, { larpExe: state.config.paths.larpExe, ...args })
    if (request === state.runtimeRequest) state.packages = packages
    if (done) flashNotice(done)
  } catch (error) {
    setNotice(error, true)
    if (request === state.runtimeRequest) await refreshRuntimes(false)
  } finally {
    finishRuntimeInstall()
  }
}

async function openPage(button: HTMLElement): Promise<void> {
  const args = { id: button.dataset.libraryPage, file: button.dataset.file ?? null, license: button.dataset.license !== undefined }
  try {
    await invoke('open_library_page', args)
  } catch {
    await navigator.clipboard.writeText(await invoke<string>('library_page', args))
    setNotice(t('No browser could be opened. The link is copied.'))
  }
}

const shown = new WeakMap<HTMLElement, number>()
async function copyHash(button: HTMLElement): Promise<void> {
  await navigator.clipboard.writeText(button.dataset.copyHash!)
  const text = button.querySelector('bdi')!
  window.clearTimeout(shown.get(button))
  text.textContent = t('Copied')
  shown.set(button, window.setTimeout(() => { text.textContent = button.dataset.copyHash! }, 1200))
}

async function chooseOwn(id: string, name: string): Promise<void> {
  const file = await open({ title: t('Use your own {0}…', name), filters: [{ name: 'DLL', extensions: ['dll'] }] })
  if (typeof file !== 'string' || blocked()) return
  const sure = await confirmAction(t('Use your own file?'), `<div class="library-lead"><p>${tx('VIceH cannot check this file. It may not be the maker’s original.')}</p>
    ${helpText(t('What this means'), [t('A DLL of your own can be a different or changed file. VIceH cannot check it. It may crash the game or do harm, so use only files you trust.'),
      t('It stays through updates, and problem reports name it as your own file. Use the original brings the maker’s file back.')])}</div>`, t('Use this file'))
  if (sure && !blocked()) await change('choose_library', { id, name, file }, t('Your own file is in use.'))
}

export async function switchLibraries(key: 'autoRuntimes' | 'autoUpdateLibraries', on: boolean): Promise<void> {
  state.config.launch[key] = on
  await saveConfig()
  state.runtimeAuto?.changed()
}

/** True when the click was one of the libraries'. */
export async function libraryClick(button: HTMLElement, install: (ids: string[]) => Promise<void>): Promise<boolean> {
  const { libraryPage, copyHash: sum, libraryOwn, libraryOriginal, libraryFolder } = button.dataset
  if (libraryPage) await openPage(button)
  else if (sum) await copyHash(button)
  else if (blocked()) return libraryOwn !== undefined || libraryOriginal !== undefined || libraryFolder !== undefined
  else if (libraryOwn) await chooseOwn(libraryOwn, button.dataset.file!)
  else if (libraryOriginal) {
    await agreeToLibraries()
    await change('choose_library', { id: libraryOriginal, name: '', file: null }, '')
    await install([libraryOriginal])
  } else if (libraryFolder !== undefined) {
    const folder = await open({ title: t('Choose the folder with the files'), directory: true })
    if (typeof folder === 'string' && !blocked()) await change('import_libraries', { folder }, t('The files are in place and checked.'))
  } else return false
  return true
}
