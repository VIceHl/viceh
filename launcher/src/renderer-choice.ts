import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { backendText } from './backend-text'
import { closeDropdown, syncDropdowns } from './dropdown'
import { setNotice } from './feedback'
import { icons } from './controls'
import { t } from './i18n'
import { flushPendingWrites } from './flush'
import { formatBytes, isBusyProcess, tx } from './render'
import { state } from './state'
import type { Config, LaunchOptions } from './types'
import { esc } from './ui'

type Renderer = LaunchOptions['renderer']
export interface Listed {
  renderer: Renderer
  project: string
  ours: boolean
  tracker: string
  /** Pairs of the version as the project writes it, and its tag. */
  installed: [string, string][]
  inUse: string | null
  /** The version of the build in use, or its build ID when no release says one. */
  played: string | null
  /** The build before the last update, while another one is in use. */
  previous: [string, string] | null
}
export interface Version {
  tag: string
  version: string
  channel: 'stable' | 'candidate' | 'trial'
  published: string
  size: number
  notes: string
}

/** The kinds a player can ask for, each with the version it stands for now, then the single versions. */
export function versionChoices(project: string, versions: Version[]): { label: string, tag: string, size: number }[] {
  const shown = versions.filter(version => version.channel !== 'trial' || state.config.launch.developer)
  const kinds: [string, Version | undefined][] = [
    ['Stable', shown.find(version => version.channel === 'stable')],
    ['Latest', shown.find(version => version.channel !== 'trial')],
    ['Release candidate', shown.find(version => version.channel === 'candidate')],
  ]
  const named = kinds.filter((kind): kind is [string, Version] => !!kind[1])
  // A kind that leads to the same version as one before says nothing new.
    .filter(([, version], at, all) => all.findIndex(([, other]) => other.tag === version.tag) === at)
  return [
    ...named.map(([kind, version]) => ({ label: `${t(kind)} · ${project} ${version.version}`, tag: version.tag, size: version.size })),
    ...shown.filter(version => !named.some(([, other]) => other.tag === version.tag))
      .map(version => ({ label: `${version.channel === 'trial' ? t('Test build') + ' · ' : ''}${project} ${version.version}`, tag: version.tag, size: version.size })),
  ]
}

async function select(renderer: Renderer, version: string | null): Promise<void> {
  // What is chosen is not skipped.
  if (version && version === state.config.updates.skipped) state.config.updates.skipped = ''
  // What was typed last belongs to the renderer before.
  await flushPendingWrites()
  await invoke<Config>('select_renderer', { config: state.config, renderer, version })
  window.location.reload()
}

/** Which version of the renderer in use is played, as its project writes it. */
export async function playedVersion(): Promise<{ version: string, previous: Listed['previous'] }> {
  const entry = (await invoke<Listed[]>('renderer_list', { config: state.config })).find(item => item.renderer === state.config.launch.renderer)
  return { version: entry ? `${entry.project} ${entry.played ?? ''}`.trim() : '', previous: entry?.previous ?? null }
}

/** One click back to the build before the update. It is still there, so nothing is fetched. */
export async function goBack(): Promise<void> {
  const before = state.previousBuild
  if (!before || isBusyProcess() || state.updateInstalling) return
  const { skipped } = state.config.updates
  // Whoever goes back need not be told at once of the build they left.
  state.config.updates.skipped = state.updateInfo?.latestVersion ?? state.boot.appVersion
  try {
    await select(state.config.launch.renderer, before[1])
  } catch (error) {
    state.config.updates.skipped = skipped
    setNotice(error, true)
  }
}

/** `ask`: its versions are shown even when it can be played as it is. `wanted`: the version that is offered first. */
export async function chooseRenderer(renderer: Renderer, ask = false, wanted = ''): Promise<void> {
  if (isBusyProcess() || document.querySelector('dialog.version-picker')) return
  try {
    const entry = (await invoke<Listed[]>('renderer_list', { config: state.config })).find(item => item.renderer === renderer)
    if (!entry) return
    if (entry.ours && !ask) await select(renderer, null)
    else await showVersions(entry, wanted)
  } catch (error) {
    setNotice(error, true)
  }
}

async function showVersions(entry: Listed, wanted: string): Promise<void> {
  const dialog = document.createElement('dialog')
  dialog.className = 'version-picker'
  dialog.setAttribute('aria-labelledby', 'renderer-title')
  dialog.innerHTML = `
    <h2 id="renderer-title">${entry.ours ? tx('PC renderer') : tx('Earlier renderer')} · ${esc(entry.project)}</h2>
    ${entry.ours ? `<p>${tx('Each build stays in its own folder. Your saves and settings are kept.')}</p>` : `    <p>${tx('This is another project. Try it when the PC renderer does not start or draws something wrong on your card.')}</p>
    <p>${tx('It gets its own folder, settings and caches. Your saves are copied over the first time, the originals stay as they are.')}</p>
    <p>${tx('Report problems with it to {0}, not to VIceH.', entry.project)}
      <button type="button" class="link-btn" data-tracker>${tx('Open its tracker')}</button></p>`}
    <p role="status">${tx('Loading versions…')}</p>
    <div class="select-wrap" hidden>
      <select class="select-native" aria-label="${tx('Choose a version')}"></select>
      <span class="select-chevron">${icons.chevron}</span>
    </div>
    <div class="progress-track" role="progressbar" aria-label="${tx('Download')}" hidden><div class="progress-fill"></div></div>
    <div class="version-actions">
      <button class="btn" type="button" autofocus>${tx('Cancel')}</button>
      <button class="btn primary" type="button" disabled>${tx('Download and use')}</button>
    </div>`
  const status = dialog.querySelector<HTMLElement>('[role=status]')!
  const picker = dialog.querySelector('select')!
  const track = dialog.querySelector<HTMLElement>('.progress-track')!
  const [cancel, next] = dialog.querySelectorAll<HTMLButtonElement>('.version-actions button')
  let working = false
  const tracker = dialog.querySelector<HTMLButtonElement>('[data-tracker]')
  if (tracker) tracker.onclick = () => {
    invoke('open_renderer_tracker', { renderer: entry.renderer }).catch(error => { status.textContent = String(error) })
  }
  cancel.onclick = () => { if (!working) dialog.close() }
  dialog.oncancel = event => { if (working) event.preventDefault() }
  dialog.onclose = () => { closeDropdown(dialog); dialog.remove() }
  document.querySelector('#app')!.append(dialog)
  dialog.showModal()

  const installed = new Map(entry.installed.map(([version, tag]) => [tag, version]))
  let versions: Version[] = []
  let offline = ''
  try {
    versions = await invoke<Version[]>('renderer_versions', { renderer: entry.renderer })
  } catch (error) {
    offline = backendText(String(error))
  }
  if (!dialog.open) return
  // The build beside the launcher is one of the releases, so it is not listed twice.
  const beside = installed.get('bundled')
  versions = versions.map(version => version.version === beside && !installed.has(version.tag) ? { ...version, tag: 'bundled' } : version)
  const choices = versionChoices(entry.project, versions)
  for (const [tag, version] of installed) {
    if (!choices.some(choice => choice.tag === tag)) choices.push({ label: `${entry.project} ${version}`, tag, size: 0 })
  }
  if (!choices.length) {
    status.textContent = offline || t('No versions available.')
    return
  }
  for (const { label, tag, size } of choices) {
    picker.add(new Option(label + (installed.has(tag) ? ' · ' + t('Installed') : size ? ' · ' + formatBytes(size) : ''), tag))
  }
  const start = [versions.find(({ version }) => version === wanted)?.tag, entry.inUse, choices[0].tag].find(tag => tag && choices.some(choice => choice.tag === tag))
  if (start) picker.value = start
  const label = () => { next.textContent = installed.has(picker.value) ? t('Use this version') : t('Download and use') }
  picker.onchange = label
  label()
  status.textContent = offline || t('No versions available.')
  picker.parentElement!.hidden = false
  next.disabled = false
  syncDropdowns(picker)

  next.onclick = async () => {
    if (working) return
    working = true
    next.disabled = cancel.disabled = true
    closeDropdown(dialog)
    picker.parentElement!.hidden = true
    const fill = track.querySelector<HTMLElement>('.progress-fill')!
    const stop = await listen<{ stage: string, bytes: number, total: number }>('renderer-progress', ({ payload }) => {
      const part = payload.total ? Math.min(100, Math.round(payload.bytes * 100 / payload.total)) : 0
      track.hidden = false
      track.setAttribute('aria-valuenow', String(part))
      fill.style.width = part + '%'
      status.textContent = payload.stage === 'downloading' ? t('Downloading · {0} %', part) : payload.stage === 'unpacking' ? t('Unpacking…') : t('Checking…')
    })
    try {
      status.textContent = t('Checking…')
      await select(entry.renderer, picker.value)
    } catch (error) {
      status.textContent = backendText(String(error))
      track.hidden = true
      picker.parentElement!.hidden = false
      next.disabled = cancel.disabled = false
      working = false
    } finally {
      stop()
    }
  }
}
