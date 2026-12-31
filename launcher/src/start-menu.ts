import { readStartMenu, setStartMenu, type StartMenuShortcut } from './api/launcherShell'
import { icons } from './controls'
import { flashSaved, setNotice } from './feedback'
import { t } from './i18n'
import { el, tx } from './render'
import { state } from './state'
import { esc, renderSwitch } from './ui'
import { views } from './views'

// As it was read from the disk last. Undefined until then, null where it could not be read.
let shortcut: StartMenuShortcut | null | undefined
let changing = false
let told = false

const available = (): boolean => !!state.boot?.platform?.startMenu

function failed(error: unknown): void {
  setNotice(t('Could not change the Start menu shortcut.') + '\n' + String(error), true)
}

function redraw(): void {
  if (state.tab === 'Settings') views.refreshSettingsViewPreservingFocus()
  else if (state.tab === 'Play' && state.firstRunPending) views.renderPane()
}

/** Reads it again. The launcher corrects a shortcut to a program that was moved. */
export async function refreshStartMenu(): Promise<void> {
  if (!available() || changing) return
  const before = JSON.stringify(shortcut)
  try {
    const found = await readStartMenu()
    if (changing) return
    shortcut = found
  } catch (error) {
    if (changing) return
    shortcut = null
    // Once per start is enough: it is read again whenever the window gets the focus.
    if (!told) failed(error)
    told = true
  }
  if (JSON.stringify(shortcut) !== before) redraw()
}

export async function changeStartMenu(on: boolean): Promise<void> {
  if (!available() || changing || state.updateInstalling) return
  changing = true
  redraw()
  try {
    shortcut = await setStartMenu(on)
    if ((shortcut?.state === 'on') === on) flashSaved(t('Saved'))
  } catch (error) {
    failed(error)
  } finally {
    changing = false
    redraw()
    if (document.activeElement === document.body) el('launcher-startMenu')?.focus({ preventScroll: true })
  }
}

function explained(): string {
  if (shortcut?.state === 'elsewhere') return tx('The shortcut starts another copy of VIceH: {0}. Turn this on to start this copy instead.', shortcut.target)
  if (shortcut?.state === 'foreign') return tx('Another shortcut named VIceH is already in the Start menu. Rename or remove it first.')
  return tx('Windows search then finds VIceH.')
}

export function renderStartMenuRow(): string {
  if (!available()) return ''
  const locked = changing || shortcut === undefined || shortcut?.state === 'foreign'
  return `<div class="setting-row" data-row-key="startMenu">
      <div class="setting-info">
        <label class="setting-label" for="launcher-startMenu">${tx('Add to Start menu')}</label>
        <p class="setting-desc">${explained()}</p>
      </div>
      <div class="setting-control-cell">
        ${renderSwitch('launcher', 'startMenu', 'Add to Start menu', shortcut?.state === 'on', locked)}
      </div>
    </div>`
}

/** Offered during the guided setup only, and only while there is none. */
export function renderStartMenuOffer(): string {
  if (!available() || shortcut?.state !== 'off') return ''
  return `<div class="setup-pc-note" role="note">
    ${icons.search}
    <span>${tx('Add VIceH to the Start menu, so that Windows search finds it?')}</span>
    <button type="button" class="btn sm" id="setup-start-menu" data-action="add-start-menu"${changing ? ' disabled' : ''}>${esc(t('Add to Start menu'))}</button>
  </div>`
}
