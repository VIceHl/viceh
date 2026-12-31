import { NOTHING_YET, backendText } from './backend-text'
import { icons } from './controls'
import { closeDropdown, dropdownTarget, syncDropdowns } from './dropdown'
import { flashNotice, setNotice } from './feedback'
import { t } from './i18n'
import { flushPendingWrites } from './pages/settings'
import { saveConfig } from './persistence'
import { chooseRenderer, playedVersion } from './renderer-choice'
import { el, formatBytes, isBusyProcess, tx } from './render'
import { state } from './state'
import { type UpdateInfo, type Updates } from './types'
import { esc } from './ui'
import { views } from './views'
import { invoke } from '@tauri-apps/api/core'

const laterKey = 'vodka.updateLater'

/** Until the launcher starts again. */
function dismissUpdate(): void {
  const version = state.updateInfo?.latestVersion
  if (!version) return
  state.dismissedVersion = version
  drawUpdateUi()
  el('rail-update-btn')?.focus({ preventScroll: true })
}

async function keepUpdates(change: Partial<Updates>, label: string): Promise<void> {
  Object.assign(state.config.updates, change)
  drawUpdateUi()
  const saved = saveConfig(label).catch(() => undefined)
  if (state.tab === 'Settings') views.refreshSettingsViewPreservingFocus()
  await saved
}

/** This version is not shown again. The next one is. */
function skipUpdate(): void {
  const version = state.updateInfo?.latestVersion
  if (!version) return
  void keepUpdates({ skipped: version }, 'Skip this version')
  el('rail-update-btn')?.focus({ preventScroll: true })
}

function showSkipped(): void {
  state.dismissedVersion = ''
  void keepUpdates({ skipped: '' }, 'Updates')
  void checkForUpdates(true)
}

async function setTellUpdates(value: string): Promise<void> {
  // What was found before may not be meant by the new choice, which the check reads from the saved file.
  state.updateInfo = undefined
  await keepUpdates({ tell: value as Updates['tell'] }, 'Tell me about updates')
  if (value !== 'never') void checkForUpdates(false)
}

/** Skipped versions were kept in the page's own storage before. */
function takeOverSkipped(): void {
  try {
    const version = localStorage.getItem(laterKey)
    if (!version) return
    if (!state.config.updates.skipped) {
      state.config.updates.skipped = version
      void saveConfig().then(() => localStorage.removeItem(laterKey)).catch(() => undefined)
    } else localStorage.removeItem(laterKey)
  } catch { /* No storage, nothing kept. */ }
}

function updateBusy(): boolean {
  return state.editingProfile || isBusyProcess() || state.runtimeBusy || state.modsBusy || !!state.setupBusy || state.updateInstalling
}

function releaseSummary(info: UpdateInfo): string {
  const lines = info.notes.split(/\r?\n/).map(line => line.trim())
  const first = lines.find(line => line && !line.startsWith('#') && !line.startsWith('<!--'))
  return (first ?? info.releaseName).replace(/^[-*+]\s+/, '').replace(/\[([^\]]+)\]\([^)]+\)/g, '$1').replace(/[*\x60]/g, '')
}

function updateMenu(): string {
  return `<button type="button" class="rail-update-btn" id="rail-update-btn" popovertarget="update-menu"
      aria-label="${tx('Launcher {0}', state.boot.appVersion)}"></button>
    <div class="action-menu" popover id="update-menu" role="group" aria-label="${tx('VIceH update')}">
      <p>${tx('Launcher {0}', state.boot.appVersion)}</p>
      ${state.boot.platform?.updateMode === 'manual' ? `
      <p>${tx('Download {0} and extract it into a new folder.', state.boot.platform.archive)}</p>
      <button type="button" data-action="open-link" data-link="releases">${icons.download}${tx('Open releases')}</button>` : `
      <button type="button" data-action="review-update" id="menu-update" hidden></button>
      <button type="button" data-action="check-update" id="menu-check">${icons.refresh}${tx('Check for updates')}</button>
      <button type="button" data-action="previous-versions" id="menu-versions">${icons.revert}${tx('Other versions')}</button>
      <p role="status" id="update-result" hidden></p>`}
    </div>`
}

export function positionUpdateMenu(): void {
  const menu = el('update-menu')
  const trigger = el('rail-update-btn')
  if (!menu?.matches(':popover-open') || !trigger) return
  const anchor = trigger.getBoundingClientRect()
  const { width, height } = menu.getBoundingClientRect()
  const margin = 12
  const gap = 6
  const left = document.documentElement.dir === 'rtl' ? anchor.right - width : anchor.left
  const above = anchor.top - height - gap
  const below = anchor.bottom + gap
  const top = above >= margin || anchor.top > window.innerHeight - anchor.bottom ? above : below
  menu.style.left = Math.max(margin, Math.min(left, window.innerWidth - width - margin)) + 'px'
  menu.style.top = Math.max(margin, Math.min(top, window.innerHeight - height - margin)) + 'px'
}

/** Names the build that is played now, at the start and after another core is chosen. */
export async function refreshPlayedVersion(): Promise<void> {
  const core = state.config.paths.larpExe
  // Without an answer no version is named, rather than the one before.
  const { version, previous } = await playedVersion().catch(() => ({ version: '', previous: null }))
  if (core !== state.config.paths.larpExe) return
  state.playedVersion = version
  state.previousBuild = previous
  drawUpdateUi()
  if (state.tab === 'Settings') views.refreshSettingsViewPreservingFocus()
}

function drawUpdateUi(): void {
  const close = document.querySelector<HTMLButtonElement>('[data-action="win-close"]')
  if (close) close.disabled = updateLocksClose()
  const info = state.updateInfo
  const available = state.boot.platform?.updateMode !== 'manual' && info?.updateAvailable ? info : null
  const news = state.boot.platform?.updateMode !== 'manual' && (info?.updateAvailable || info?.buildAvailable) ? info : null
  const quiet = !news || news.latestVersion === state.config.updates?.skipped || news.latestVersion === state.dismissedVersion
  // What is really played, which need not be of the launcher's version.
  const played = state.playedVersion || t('Launcher {0}', state.boot.appVersion)
  const rail = el<HTMLButtonElement>('rail-update-btn')
  if (rail) {
    rail.disabled = state.updateInstalling
    rail.classList.toggle('has-update', !quiet && !state.updateInstalling)
    const label = state.updateInstalling ? t('Updating…') : state.updateChecking ? t('Checking…')
      : news && !quiet ? t('Update v{0}', news.latestVersion) : state.boot.platform?.updateMode === 'manual' ? t('Updates') : t('Check for updates')
    rail.innerHTML = `<bdi dir="ltr" class="rail-update-ver">${esc(played)}</bdi><span class="rail-update-label">${esc(label)}</span>`
    rail.title = `${played} · ${label}`
    rail.setAttribute('aria-label', rail.title)
  }
  const review = el<HTMLButtonElement>('menu-update')
  if (review) {
    review.hidden = !news
    review.disabled = updateBusy() || state.updateChecking
    if (news) review.innerHTML = icons.download + tx('Update v{0}', news.latestVersion)
  }
  const check = el<HTMLButtonElement>('menu-check')
  if (check) check.setAttribute('aria-disabled', String(state.updateChecking || state.updateInstalling))
  const versions = el<HTMLButtonElement>('menu-versions')
  if (versions) versions.disabled = updateBusy()
  const progress = el('update-progress')
  if (progress) {
    progress.hidden = !state.updateInstalling
    if (state.updateInstalling) drawInstallProgress(progress)
  }
  const banner = el('update-banner')
  if (!banner) return
  banner.hidden = quiet || !state.ready || !!state.process?.active || state.updateInstalling
  if (!news || banner.hidden) return
  const shown = news.latestVersion + (available ? '' : ' build')
  if (banner.dataset.version !== shown) {
    banner.dataset.version = shown
    banner.innerHTML = `
      <div class="update-banner-head">
        ${icons.download}
        <div class="update-banner-copy">
          <strong>${tx('VIceH {0} is available', news.latestVersion)}</strong>
          <small>${esc(releaseSummary(news))}</small>
        </div>
        <div class="update-banner-actions">
          <button type="button" class="btn sm ghost" data-action="skip-update">${tx('Skip this version')}</button>
          <button type="button" class="btn sm ghost" data-action="dismiss-update">${tx('Later')}</button>
          <button type="button" class="btn sm primary" data-action="review-update">${tx('Update')}</button>
        </div>
      </div>`
  }
  banner.querySelector<HTMLButtonElement>('[data-action="review-update"]')!.disabled = updateBusy() || state.updateChecking
}

function drawInstallProgress(banner: HTMLElement): void {
  const p = state.updateProgress
  const msg = p?.message ? backendText(p.message) : t('Preparing update…')
  const hasTotal = p?.total != null && p.total > 0
  const pct = hasTotal ? Math.min(100, Math.round((p!.bytes / p!.total!) * 100)) : null
  const detail =
    p?.stage === 'downloading' && hasTotal
      ? `${t('{0} / {1}', formatBytes(p.bytes), formatBytes(p.total!))} (${pct}%)`
      : p?.stage === 'downloading' && p.bytes > 0
        ? formatBytes(p.bytes)
        : ''
  banner.innerHTML = `
    <div class="update-banner-head">
      <div class="update-banner-copy">
        <strong>${esc(msg)}</strong>
        ${detail ? `<small>${esc(detail)}</small>` : ''}
      </div>
    </div>
    <div class="update-banner-track${pct == null ? ' indeterminate' : ''}">
      <div class="update-banner-fill" style="width:${pct ?? 35}%"></div>
    </div>`
}

function showCheckResult(text: string, error = false, pending = false): void {
  const result = el('update-result')
  if (!result) return
  result.hidden = false
  result.classList.toggle('error', error)
  result.textContent = text
  if (!pending && !el('update-menu')?.matches(':popover-open')) {
    // A version that waits stays named, an answer without a next step does not.
    if (error || state.updateInfo?.updateAvailable || state.updateInfo?.buildAvailable) setNotice(text, error)
    else flashNotice(text)
  }
}

async function checkForUpdates(manual: boolean): Promise<void> {
  if (state.boot?.platform?.updateMode === 'manual') return
  if (state.updateChecking || state.updateInstalling || (!manual && state.updateInfo)) return
  takeOverSkipped()
  if (!manual && state.config.updates?.tell === 'never') return
  state.updateChecking = true
  if (manual) showCheckResult(t('Checking…'), false, true)
  drawUpdateUi()
  try {
    const info = await invoke<UpdateInfo>('check_update')
    state.updateInfo = info
    if (manual) showCheckResult(info.updateAvailable || info.buildAvailable
      ? t('VIceH {0} is available', info.latestVersion)
      : t("You're up to date"))
  } catch (error) {
    // Nothing published yet is an answer, no failure.
    if (manual) showCheckResult(backendText(String(error)), String(error) !== NOTHING_YET)
  } finally {
    state.updateChecking = false
    drawUpdateUi()
  }
}

function guardRepeat(event: KeyboardEvent): void {
  if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault()
}

function showUpdate(): void {
  if (state.boot?.platform?.updateMode === 'manual') return
  const info = state.updateInfo
  if (info?.buildAvailable && !updateBusy()) {
    void chooseRenderer('pc', true, info.latestVersion)
    return
  }
  if (!info?.updateAvailable || state.updateChecking || updateBusy() || document.querySelector('dialog.version-picker')) return
  const dialog = document.createElement('dialog')
  dialog.className = 'version-picker'
  dialog.setAttribute('aria-labelledby', 'version-title')
  const size = info.assetSize ? ` · ${formatBytes(info.assetSize)}` : ''
  // Another project's renderer is not exchanged, so there only the launcher can be updated.
  const both = state.config.launch.renderer === 'pc'
  const choice = (value: string, label: string, detail: string, checked: boolean) => `
      <label class="update-choice"><input type="radio" name="update-what" value="${value}"${checked ? ' checked' : ''}>
        <span><strong>${tx(label)}</strong><small>${tx(detail)}</small></span></label>`
  dialog.innerHTML = `
    <h2 id="version-title">${tx('VIceH {0} is available', info.latestVersion)}${esc(size)}</h2>
    <p><bdi>${esc(state.playedVersion)}</bdi> · <bdi>${tx('Launcher {0}', info.currentVersion)}</bdi></p>
    <p>${tx('VIceH will verify the download against the SHA-256 checksum from {0}.', info.source ?? 'git.gtahub.st')}</p>
    <div class="release-notes" tabindex="0" dir="auto">${esc(info.notes.trim() || info.releaseName)}</div>
    ${both ? `<fieldset class="update-what"><legend>${tx('What to update')}</legend>
      ${choice('both', 'Launcher and game', 'The game is prepared again before you play. The present build stays, and Renderer and version brings it back with one click.', info.takesBuild)}
      ${choice('launcher', 'Launcher only', 'The game build stays as it is, and you are not told about this version again.', !info.takesBuild)}
      ${info.takesBuild ? '' : `<p class="update-why">${tx('Launcher only is selected because your game build did not come with this launcher.')}</p>`}
    </fieldset>` : `<p>${tx('This updates only the launcher. The renderer you use stays as it is.')}</p>`}
    <p>${tx('Your settings, saves and shader cache are kept.')}</p>
    <div class="version-actions">
      <button class="btn" type="button" autofocus>${tx('Cancel')}</button>
      <button class="btn primary" type="button">${tx('Update & Restart')}</button>
    </div>`
  const [cancel, next] = dialog.querySelectorAll('button')
  dialog.onkeydown = guardRepeat
  dialog.onclose = () => dialog.remove()
  cancel.onclick = () => dialog.close()
  next.onclick = event => {
    if (!dialog.open || event.detail > 1 || info.latestVersion !== state.updateInfo?.latestVersion) return
    const build = dialog.querySelector<HTMLInputElement>('[name="update-what"]:checked')?.value === 'both'
    dialog.close()
    void installUpdate(undefined, build)
  }
  document.querySelector('#app')!.append(dialog)
  dialog.showModal()
}

// Lock the editable regions, keeping the progress banner and window buttons
// available. A picker opened before the lock may return even after a failed
// update. Its result belongs to the previous revision and must be discarded.
function setUpdateEditingLocked(locked: boolean): void {
  state.updateInstalling = locked
  if (locked) {
    state.updateRevision++
    state.cacheEdit = undefined
    const cache = el<HTMLInputElement>('path-cacheDir')
    if (cache) cache.value = cache.title = state.config.paths.cacheDir
    state.capturingBind = null
  }
  for (const region of document.querySelectorAll<HTMLElement>('.rail, .page-head, #pane, .actionbar, #palette-drawer')) {
    region.inert = locked
  }
}

function updateLocksClose(): boolean {
  return state.updateInstalling && (state.updateProgress?.stage === 'installing' || state.updateProgress?.stage === 'restarting')
}

// Fetch only on request. Keep the selected tag local to this dialog, separate
// from the latest-version banner and any in-flight startup update check.
async function showPreviousVersions(): Promise<void> {
  if (state.boot?.platform?.updateMode === 'manual') return
  if (updateBusy() || document.querySelector('dialog.version-picker')) return
  const dialog = document.createElement('dialog')
  dialog.className = 'version-picker'
  dialog.setAttribute('aria-labelledby', 'version-title')
  dialog.innerHTML = `
    <h2 id="version-title">${tx('Previous versions')}</h2>
    <p role="status">${tx('Loading versions…')}</p>
    <div class="select-wrap" hidden>
      <select class="select-native" aria-label="${tx('Choose a version')}"></select>
      <span class="select-chevron">${icons.chevron}</span>
    </div>
    <div class="version-actions">
      <button class="btn" type="button" autofocus>${tx('Cancel')}</button>
      <button class="btn primary" type="button" hidden disabled>${tx('Roll back')}</button>
    </div>`
  const title = dialog.querySelector('h2')!
  const status = dialog.querySelector('p')!
  const picker = dialog.querySelector('select')!
  const [cancel, next] = dialog.querySelectorAll('button')
  dialog.onkeydown = guardRepeat
  cancel.onclick = () => dialog.close()
  dialog.onclose = () => {
    closeDropdown(dialog)
    dialog.remove()
  }
  document.querySelector('#app')!.append(dialog)
  dialog.showModal()
  try {
    const versions = await invoke<UpdateInfo[]>('previous_releases')
    if (!dialog.open) return
    if (!versions.length) {
      status.textContent = t('No older versions available.')
      return
    }
    status.textContent = t('Choose a version')
    picker.add(new Option(t('Choose a version'), '', true, true))
    for (const { latestVersion, assetSize } of versions) {
      const size = assetSize ? ' · ' + formatBytes(assetSize) : ''
      const option = new Option('v' + latestVersion + size, latestVersion)
      option.dir = 'ltr'
      picker.add(option)
    }
    picker.parentElement!.hidden = next.hidden = false
    picker.onchange = () => { next.disabled = !picker.value }
    syncDropdowns(picker)
    dropdownTarget(picker)?.focus()
    next.onclick = () => {
      const version = picker.value
      if (!versions.some(v => v.latestVersion === version)) return
      title.textContent = t('Install launcher {0}?', version)
      status.textContent = t('This replaces only the launcher. The VIceH build, your game and your saves stay as they are. Older versions may ignore newer settings.')
      closeDropdown(dialog)
      picker.parentElement!.hidden = true
      next.textContent = t('Install and restart')
      cancel.focus()
      next.onclick = event => {
        // A double-click on Roll back must not approve the replacement.
        if (!dialog.open || event.detail > 1) return
        dialog.close()
        void installUpdate('v' + version)
      }
    }
  } catch (error) {
    status.textContent = String(error) === NOTHING_YET ? t(NOTHING_YET) : t('Could not load previous versions. Check your connection and try again.')
  }
}

async function installUpdate(version?: string, build = false): Promise<void> {
  if (state.boot?.platform?.updateMode === 'manual') return
  if (state.updateInstalling) return
  if (state.editingProfile || state.modsBusy || state.setupBusy) {
    setNotice(t('Wait for the current task to finish before updating.'), true)
    return
  }
  if (isBusyProcess()) {
    setNotice(t('Stop VIceH before installing an update.'), true)
    return
  }
  if (state.runtimeBusy) {
    setNotice(t('Wait until the libraries are there before updating.'), true)
    return
  }
  setUpdateEditingLocked(true)
  state.updateProgress = { stage: 'checking', message: 'Starting update…', bytes: 0, total: null }
  views.updateChrome()
  try {
    if (state.runtimeAuto?.active) await state.runtimeAuto.stop()
    await flushPendingWrites()
    await invoke<UpdateInfo>('install_update', { version: version ?? null, build })
  } catch (error) {
    setUpdateEditingLocked(false)
    state.updateProgress = undefined
    setNotice(error, true)
    views.updateChrome()
    state.runtimeAuto?.settled()
  }
}

export { checkForUpdates, dismissUpdate, drawUpdateUi, guardRepeat, setTellUpdates, showPreviousVersions, showSkipped, showUpdate, skipUpdate, updateLocksClose, updateMenu }
