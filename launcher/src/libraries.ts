import { invoke } from '@tauri-apps/api/core'
import { icons } from './controls'
import { t } from './i18n'
import { saveConfig } from './persistence'
import { formatBytes, selectedRuntimes, tx } from './render'
import { state } from './state'
import type { LibraryFile, Package } from './types'
import { esc, helpText, renderSwitch } from './ui'
import { views } from './views'

/** Direct3D is the one library the PC renderer cannot start without. */
const NEEDED = 'agility'

export function libraryIsMissing(): boolean {
  return state.runtimesChecked && state.packages.some(pkg => pkg.id === NEEDED && pkg.status === 'Missing')
}

/** What there is to fetch, in bytes. */
export function libraryBytes(packages: Package[]): number {
  return packages.reduce((sum, pkg) => sum + (pkg.download ?? 0), 0)
}

/** The button that says what it does is what the player agrees with. Before that nothing is fetched. */
export async function agreeToLibraries(): Promise<void> {
  if (state.config.launch.librariesAgreed) return
  state.config.launch.librariesAgreed = true
  await saveConfig()
}

/** Which of the missing ones lie on this computer already, shown before anything is copied. */
export async function findLibraries(): Promise<void> {
  if (!state.config.paths.larpExe || !state.packages.some(pkg => pkg.status === 'Missing')) {
    state.librariesFound = []
    return
  }
  const before = JSON.stringify(state.librariesFound)
  state.librariesFound = await invoke<typeof state.librariesFound>('find_libraries', { config: state.config }).catch(() => []) ?? []
  if (state.tab === 'System' && before !== JSON.stringify(state.librariesFound)) views.renderPane()
}

export function libraryHelp(): string {
  return helpText(t('About the libraries'), [
    t('VIceH does not bring these files along. It gets each one from its maker’s own page, or copies it from another port on this PC if the file is exactly the same.'),
    t('The SHA-256 beside each file was recorded by VIceH from the file on that page. The makers do not always show one themselves.'),
    t('To check a file yourself, run Get-FileHash with its path in PowerShell and compare the result.'),
    t('Without internet: download the files on another PC from the linked pages, put them into one folder and choose From a folder.'),
    t('Updates go only to the version this release of VIceH was tested with, never to whatever is newest.'),
    t('A DLL of your own can be a different or changed file. VIceH cannot check it. It may crash the game or do harm, so use only files you trust.'),
  ])
}

export function librarySwitches(): string {
  if (!state.config.launch.librariesAgreed) return ''
  const line = (key: 'autoRuntimes' | 'autoUpdateLibraries', label: string) => `<div class="library-switch"><span>${esc(label)}</span>
    ${renderSwitch('library-switch', key, label, state.config.launch[key], false)}</div>`
  return `<div class="library-switches">
    ${line('autoRuntimes', t('Install libraries automatically'))}
    ${line('autoUpdateLibraries', t('Update libraries automatically'))}
  </div>`
}

/** Maker, version, size, whether the game starts without it, and the licence. */
export function libraryFacts(pkg: Package): string {
  const facts = [
    pkg.maker && esc(pkg.maker),
    pkg.version && !pkg.title.includes(pkg.version) && tx('Version {0}', pkg.version),
    pkg.download && esc(formatBytes(pkg.download)),
    state.config.launch.renderer === 'pc' && (pkg.id === NEEDED ? tx('Needed to start') : tx('Optional')),
  ].filter(Boolean).join(' · ')
  const license = pkg.license ? `<button type="button" class="link-btn" data-library-page="${esc(pkg.id)}" data-license>${tx('License')}</button>` : ''
  return facts || license ? `<p class="runtime-detail">${facts}${facts && license ? ' · ' : ''}${license}</p>` : ''
}

function origin(pkg: Package): string {
  if (pkg.status === 'Missing') {
    const found = state.librariesFound.find(item => item.id === pkg.id)
    return found ? tx('Found on this PC: {0}', '⁨' + found.folder + '⁩') : pkg.maker ? tx('Comes from {0}', pkg.maker) : ''
  }
  return pkg.from === 'maker' ? tx('Downloaded from {0}', pkg.maker ?? '')
    : pkg.from === 'computer' ? tx('Copied from another folder on this PC')
    : pkg.from === 'hand' ? tx('Added by hand') : ''
}

function warning(pkg: Package, file: LibraryFile): string {
  if (!file.actual) return ''
  if (pkg.outdated && !file.own) return `<p class="library-note">${tx('An update is ready.')}</p>`
  if (!file.own) return `<p class="library-note bad" role="note">${tx('Not the maker’s original file. It may have been changed.')}</p>`
  return `<p class="library-note bad" role="note">${tx('Your own file, not the maker’s original. VIceH cannot check it.')}
    <button type="button" class="link-btn" data-library-original="${esc(pkg.id)}" data-unavailable="false">${tx('Use the original')}</button></p>`
}

function hash(sum: string, label: string): string {
  return `<button type="button" class="library-hash" data-copy-hash="${esc(sum)}" title="${esc(label)}" aria-label="${esc(label + ': ' + sum)}"><bdi dir="ltr">${esc(sum)}</bdi></button>`
}

export function libraryFiles(pkg: Package): string {
  if (!pkg.files?.length) return ''
  const from = origin(pkg)
  return `<ul class="library-files">${pkg.files.map(file => `<li>
      <div class="library-file"><bdi dir="ltr">${esc(file.name)}</bdi>
        <button type="button" class="btn sm ghost icon-only" data-library-page="${esc(pkg.id)}" data-file="${esc(file.name)}"
          title="${tx('Open the official page')}" aria-label="${tx('Open the official page')}">${icons.openPage}</button></div>
      <div class="library-sum"><span>SHA-256</span>${hash(file.actual ?? file.sha256, t('Copy the SHA-256'))}</div>
      ${warning(pkg, file)}
    </li>`).join('')}</ul>${from ? `<p class="library-note">${from}</p>` : ''}`
}

/** In the menu of a package: one entry for each file. */
export function libraryOwnChoices(pkg: Package, unavailable: boolean): string {
  return (pkg.files ?? []).map(file => `<button type="button" class="btn sm ghost" data-library-own="${esc(pkg.id)}" data-file="${esc(file.name)}" data-unavailable="${unavailable}">
    ${icons.folder}${tx('Use your own {0}…', file.name)}</button>`).join('')
}

/** What the first start says about them. */
export function librarySetup(): { done: boolean, detail: string, actions: string } {
  const { pending, recommended } = selectedRuntimes()
  const done = state.runtimesChecked && !!recommended.length && !pending.length
  if (done) return { done, detail: `<small>${tx('The libraries are there and checked.')}</small>`, actions: '' }
  const busy = state.runtimeBusy || state.runtimeLoading || !!state.runtimeAuto?.active
  return {
    done,
    detail: `<small>${pending.length ? tx('Direct3D 12 from Microsoft, FSR from AMD and XeSS from Intel. Up to {0} to download.', formatBytes(libraryBytes(pending)))
      : tx('Files from other makers that the game needs. VIceH gets them from the official pages and checks each one.')}</small>`,
    actions: `<button type="button" class="btn sm ghost" data-tab="Runtimes">${tx('Show')}</button>
      <button type="button" class="btn sm primary" id="setup-libraries" data-runtime="all"${busy || !state.runtimesChecked ? ' disabled' : ''}>${icons.download}${tx('Get libraries')}</button>`,
  }
}
