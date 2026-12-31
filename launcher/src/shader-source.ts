import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import { t } from './i18n'
import { saveConfig } from './persistence'
import { isBusyProcess, tx } from './render'
import { state } from './state'
import type { LaunchOptions, PackSource } from './types'
import { esc } from './ui'

type ShaderSource = LaunchOptions['shaderSource']
type ShaderUse = LaunchOptions['shaderUse']

/** Asks the backend for an installed vodka-continued build and what the pack in use was made from. */
async function refreshShaderSources(): Promise<void> {
  state.shaderSources = await invoke<typeof state.shaderSources>('shader_sources', { config: state.config })
    .catch(() => ({ vodkaContinued: null, pack: null }))
}

function shaderSourceName(kind: PackSource['kind'] | ShaderSource): string {
  if (kind === 'vodka-continued') return t('An installed vodka-continued build')
  if (kind === 'folder') return t('A chosen folder')
  return t('Your game files')
}

/** The line that says what the pack in use was made from, with the experimental programs it took. */
function shaderPackLine(): string {
  const pack = state.shaderSources.pack
  if (!pack) return t('Not made yet')
  const made = t('The current pack is made from: {0}', shaderSourceName(pack.kind))
  const experimental = pack.counts?.experimental_taken ?? 0
  return experimental ? `${made} ${t('{0} programs are experimental: not yet seen working with VIceH.', String(experimental))}` : made
}

/** The one plain offer when preparing from the game files failed and a vodka-continued build is there. It never switches by itself. */
function shaderSourceOffer(): string {
  const { launch } = state.config
  const failed = state.process?.kind === 'shaders' && state.process.failed && !state.process.active
  if (!failed || launch.shaderSource !== 'game' || !state.shaderSources.vodkaContinued) return ''
  return `<p class="setting-desc" role="status">${tx('Preparing from your game files failed. You can try the shaders of your installed vodka-continued build instead.')}</p>
    <button type="button" class="btn sm" data-shader-source="vodka-continued">${tx('Use vodka-continued')}</button>`
}

function shaderRadio(name: string, value: string, label: string, checked: boolean, disabled: boolean): string {
  return `<label class="shader-choice"><input type="radio" name="${name}" value="${esc(value)}" data-shader-${name === 'shader-source' ? 'source' : 'use'}="${esc(value)}"${checked ? ' checked' : ''}${disabled ? ' disabled' : ''}> <span>${esc(label)}</span></label>`
}

/** The Prepare step's choice of shader source and how much of it to use, the pack's source and Make again. */
function renderShaderSource(): string {
  const { launch } = state.config
  const busy = isBusyProcess()
  const found = state.shaderSources.vodkaContinued
  const sources: [ShaderSource, string][] = [
    ['game', t('Your game files (recommended)')],
    ...(found || launch.shaderSource === 'vodka-continued' ? [['vodka-continued', t('An installed vodka-continued build')] as [ShaderSource, string]] : []),
    ['folder', t('Choose a folder')],
  ]
  const uses: [ShaderUse, string][] = [['rays', t('Ray tracing only (standard)')], ['everything', t('Everything that fits')]]
  const other = launch.shaderSource !== 'game'
  return `<div class="play-row shader-source" id="play-row-shader-source">
    <h2>${tx('Shader source')}</h2>
    <div class="shader-source-body">
    <p id="shader-pack-line"><bdi>${esc(shaderPackLine())}</bdi></p>
    <fieldset class="shader-source-choices" aria-label="${tx('Shader source')}">
      ${sources.map(([value, label]) => shaderRadio('shader-source', value, label, launch.shaderSource === value, busy)).join('')}
      ${launch.shaderSource === 'folder' ? `<p><bdi>${esc(launch.shaderFolder || t('No folder chosen'))}</bdi>
        <button type="button" class="btn sm" data-shader-folder>${tx('Browse')}</button></p>` : ''}
    </fieldset>
    ${other ? `<fieldset class="shader-source-choices" aria-label="${tx('How much to use')}">
      <legend>${tx('How much to use')}</legend>
      ${uses.map(([value, label]) => shaderRadio('shader-use', value, label, launch.shaderUse === value, busy)).join('')}
      <p class="setting-desc">${launch.shaderUse === 'rays'
        ? tx('Only ray tracing programs come from the other source. The rest comes from your game files.')
        : tx('Programs that do not fit come from your game files. Programs not yet seen working with VIceH are marked experimental.')}</p>
    </fieldset>` : ''}
    ${shaderSourceOffer()}
    </div>
    <button type="button" class="btn sm" id="shader-source-make" data-process="shaders"${busy ? ' disabled' : ''}>${tx('Make again')}</button>
  </div>`
}

/** Saves a changed choice. The pack stays as it is until it is made again. */
async function setShaderChoice(change: Partial<Pick<LaunchOptions, 'shaderSource' | 'shaderFolder' | 'shaderUse'>>): Promise<void> {
  const { launch } = state.config
  const previous = { shaderSource: launch.shaderSource, shaderFolder: launch.shaderFolder, shaderUse: launch.shaderUse }
  Object.assign(launch, change)
  try {
    await saveConfig(t('Shader source'))
  } catch (error) {
    Object.assign(launch, previous)
    throw error
  }
}

/** Picks the folder of `Choose a folder`: an install folder with `shader-replace` in it, or that folder itself. */
async function pickShaderFolder(): Promise<void> {
  const chosen = await open({ title: t('Choose a folder'), directory: true, multiple: false, defaultPath: state.config.launch.shaderFolder || undefined })
  if (typeof chosen === 'string') await setShaderChoice({ shaderSource: 'folder', shaderFolder: chosen })
}

export { pickShaderFolder, refreshShaderSources, renderShaderSource, setShaderChoice, shaderPackLine, shaderSourceName, shaderSourceOffer }
