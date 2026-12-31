import { createDesktopShortcut, removeDesktopShortcut, type CreateShortcutResult, type RemoveShortcutResult } from '../api/launcherShell'
import { invoke } from '@tauri-apps/api/core'
import { confirmAction } from '../confirm'
import { anyHidden } from '../hidden-notices'
import { flashSaved, setNotice } from '../feedback'
import { t } from '../i18n'
import { saveConfig } from '../persistence'
import { el, isBusyProcess, tx } from '../render'
import { icons } from '../controls'
import { renderStartMenuRow } from '../start-menu'
import { state } from '../state'
import type { Updates } from '../types'
import { renderSwitch } from '../ui'
import { views } from '../views'

let savingWindowState: boolean | undefined
let editingShortcut = false
let shortcutError: typeof state.notice

type Tell = NonNullable<Updates['tell']>
export const tellLabels: Record<Tell, string> = { all: 'All versions', finished: 'Finished versions only', never: 'Never' }

/** A candidate is for people who want to hear of the next one. */
export const defaultTell = (): Tell => /-rc\d+$/.test(state.boot?.appVersion ?? '') ? 'all' : 'finished'

/** Everything the launcher tells by itself. */
export function renderUpdateRows(): string {
  return (state.boot?.platform?.updateMode === 'manual' ? '' : renderTellRows()) + (anyHidden() ? `<div class="setting-row" data-row-key="hiddenNotices">
      <div class="setting-info"><span class="setting-label">${tx('Show hidden notices again')}</span></div>
      <div class="setting-control-cell"><button type="button" class="btn sm" data-action="show-hidden-notices">${tx('Show again')}</button></div>
    </div>` : '')
}

function renderTellRows(): string {
  const { tell, skipped } = state.config.updates ?? {}
  const now = tell ?? defaultTell()
  return `<div class="setting-row" data-row-key="tellUpdates">
      <div class="setting-info">
        <label class="setting-label" for="launcher-tellUpdates">${tx('Tell me about updates')}</label>
        <p class="setting-desc">${tx('Nothing is downloaded or changed without your click. Check for updates works with every choice.')}</p>
      </div>
      <div class="setting-control-cell wide"><div class="select-wrap">
        <select id="launcher-tellUpdates" class="select-native" data-launcher="tellUpdates">
          ${(Object.keys(tellLabels) as Tell[]).map(id => `<option value="${id}"${id === now ? ' selected' : ''}>${tx(tellLabels[id])}</option>`).join('')}
        </select>
        <span class="select-chevron">${icons.chevron}</span>
      </div></div>
    </div>
    ${skipped ? `<div class="setting-row" data-row-key="skippedUpdate">
      <div class="setting-info"><span class="setting-label">${tx('Skipped: {0}', skipped)}</span></div>
      <div class="setting-control-cell"><button type="button" class="btn sm" data-action="show-skipped">${tx('Show again')}</button></div>
    </div>` : ''}`
}

export function renderLauncherRows(): string {
  const checked = savingWindowState ?? state.config.rememberWindowState ?? true
  const disabled = editingShortcut ? ' disabled' : ''
  return `
    <div class="setting-row" data-row-key="rememberWindowState">
      <div class="setting-info">
        <label class="setting-label" for="launcher-rememberWindowState">${tx('Remember window size and maximized state')}</label>
      </div>
      <div class="setting-control-cell">
        ${renderSwitch('launcher', 'rememberWindowState', 'Remember window size and maximized state', checked, savingWindowState !== undefined)}
      </div>
    </div>
    <div class="setting-row" data-row-key="playtime">
      <div class="setting-info">
        <span class="setting-label">${tx('Total playtime')}</span>
      </div>
      <div class="setting-control-cell">
        <button type="button" class="btn sm" id="reset-playtime" data-action="reset-playtime">${tx('Reset')}</button>
      </div>
    </div>
    ${renderStartMenuRow()}
    ${state.boot?.platform?.shortcut === false ? '' : `<div class="setting-row" data-row-key="desktopShortcut">
      <div class="setting-info">
        <span class="setting-label" id="shortcut-label">${tx('Desktop shortcut')}</span>
        <p class="setting-desc">${tx('Creates a shortcut that launches straight into the game.')}</p>
      </div>
      <div class="setting-control-cell shortcut-actions" role="group" aria-labelledby="shortcut-label">
        <button type="button" class="btn sm" id="shortcut-create" data-shortcut="create"${disabled}>${tx('Create shortcut')}</button>
        <button type="button" class="btn sm ghost" id="shortcut-remove" data-shortcut="remove"${disabled}>${tx('Remove shortcut')}</button>
      </div>
    </div>`}`
}

export async function resetPlaytime(): Promise<void> {
  if (isBusyProcess() || state.updateInstalling) return
  const confirmed = await confirmAction(t('Reset total playtime?'),
    `<p>${tx('This clears the local counter for all profiles. Saves are unaffected.')}</p>`, t('Reset'))
  if (!confirmed || isBusyProcess() || state.updateInstalling) return
  try {
    await invoke<void>('reset_playtime')
    flashSaved(t('Saved'))
  } catch {
    setNotice(t('Could not reset playtime.'), true)
  }
}

export async function setWindowPreference(input: HTMLInputElement, value = input.checked): Promise<void> {
  if (state.updateInstalling || savingWindowState !== undefined) return
  savingWindowState = value
  input.disabled = true
  try {
    await saveConfig(undefined, { key: 'rememberWindowState', value }, async () => {
      // The row may have been rebuilt by search or a background refresh.
      const current = el<HTMLInputElement>('launcher-rememberWindowState') ?? input
      await setWindowPreference(current, value)
      views.refreshSettingsViewPreservingFocus()
    })
    flashSaved(t('Saved'))
  } catch {
    // The shared queue reports the error and leaves the committed value intact.
  } finally {
    savingWindowState = undefined
    const current = el<HTMLInputElement>('launcher-rememberWindowState')
    if (current) {
      current.checked = state.config.rememberWindowState ?? true
      current.disabled = false
      if (document.activeElement === document.body) current.focus({ preventScroll: true })
    }
  }
}

function shortcutMessage(result: CreateShortcutResult | RemoveShortcutResult): string {
  switch (result) {
    case 'created': return t('Shortcut "VIceH" created on the desktop')
    case 'updated': return t('Shortcut "VIceH" updated on the desktop')
    case 'removed': return t('Desktop shortcut removed')
    case 'absent': return t('No quick-play shortcut found')
  }
}

export async function editShortcut(action: string, flush: () => Promise<void>): Promise<void> {
  if (state.boot?.platform?.shortcut === false || editingShortcut || state.updateInstalling || (action !== 'create' && action !== 'remove')) return
  const revision = state.updateRevision
  const disable = (disabled: boolean) => {
    editingShortcut = disabled
    for (const btn of document.querySelectorAll<HTMLButtonElement>('[data-shortcut]')) btn.disabled = disabled
  }
  disable(true)
  el('shortcut-toast')?.remove()
  if (shortcutError && state.notice === shortcutError) setNotice()
  try {
    if (action === 'create') await flush()
    if (state.updateInstalling || revision !== state.updateRevision) return
    const result = await (action === 'create' ? createDesktopShortcut() : removeDesktopShortcut())
    const toast = document.createElement('div')
    toast.id = 'shortcut-toast'
    toast.setAttribute('role', 'status')
    document.body.append(toast)
    toast.textContent = shortcutMessage(result)
    window.setTimeout(() => toast.remove(), 3200)
  } catch (error) {
    setNotice(error, true)
    shortcutError = state.notice
    el('notice')?.scrollIntoView({ block: 'nearest' })
  } finally {
    disable(false)
    if (document.activeElement === document.body) el('shortcut-' + action)?.focus({ preventScroll: true })
  }
}
