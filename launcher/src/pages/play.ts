import { backendText } from '../backend-text'
import { defaultUpscalerMode, icons, outputSize, pathsReady, pictureProfile } from '../controls'
import { updateFrameMetrics } from '../frameMetrics'
import { activeConsoleProfile, graphicsPresets, matchesPreset, mixLabel } from '../graphics-presets'
import { getLanguage, listSeparator, t } from '../i18n'
import {
  compactGpuName,
  displayChoice,
  el,
  formatBytes,
  formatDuration,
  formatChoiceLabel,
  isNvidiaGpu,
  replaceContent,
  selectedRuntimes,
  settingValue,
  tx,
} from '../render'
import { playWhenDone, shadersReady, usesPack } from '../preparation'
import { renderShaderSource } from '../shader-source'
import { ShaderStats } from '../shaderStats'
import { state } from '../state'
import { type LogLine, type ProcessKind } from '../types'
import { esc } from '../ui'
import { type Page, views } from '../views'
import { consoleField } from './settings/presets'
import { refreshPlaytime } from './saves'
import { firstRunPlayHint, firstRunReady, firstRunSubtitle, renderFirstRunSetup, showFirstRun, updateFirstRunActions } from './first-run'

function resetLiveMetrics(kind: ProcessKind): void {
  state.telemetry = { startedAt: Date.now(), fps: null, frameMs: null }
  if (kind === 'play') state.shaderResult = undefined
  if (kind === 'shaders') {
    state.shaderStats = new ShaderStats()
    state.shaderResult = undefined
  }
}

function ingestLogMetrics(line: LogLine): void {
  const text = line.text
  if (state.process?.active && state.process.kind === 'play') {
    updateFrameMetrics(state.telemetry, text)
  }
  if (state.process?.active && state.process.kind === 'shaders' && state.shaderStats.ingest(text)) updateShaderDrawer()
}

/** The step of the preparation that runs, and since when: each counts something of its own. */
let step = { message: '', since: 0, from: 0 }

function updateShaderDrawer(): void {
  const result = el('shader-result')
  const summary = el('shader-result-text')
  if (result && summary) {
    result.hidden = !state.shaderResult || !!state.process?.active || (state.firstRunPending && state.shaderResult.interrupted)
    if (state.shaderResult) summary.textContent = state.shaderStats.summary(state.shaderResult.interrupted, t, getLanguage())
  }
  const drawer = el('shader-drawer')
  const show = !!state.process?.active && state.process.kind === 'shaders'
  // The Play page says the step itself, in large.
  if (drawer) drawer.hidden = !show || usesPack() && state.tab === 'Play' && !showFirstRun()
  const limitEl = el('shader-compile-limit')
  if (limitEl) {
    const limit = show ? state.shaderStats.compileLimit : null
    const notice = !limit ? '' : limit.reason === 'commit'
      ? state.boot?.platform?.requiredChecks.includes('setup')
        ? t('Memory is low. Worker limit reduced to {0}.', limit.workers)
        : t('Windows is near its commit limit. Worker limit reduced to {0}.', limit.workers)
      : t('Available RAM is low. Worker limit reduced to {0}.', limit.workers)
    limitEl.hidden = !notice
    if (limitEl.textContent !== notice) limitEl.textContent = notice
  }
  if (!show || !state.process) return
  const pack = usesPack()
  for (const id of ['shader-c-cached', 'shader-c-pipelines']) {
    const counter = el(id)?.parentElement
    if (counter) counter.hidden = pack
  }

  const msgEl = el('shader-msg')
  const pctEl = el('shader-pct')
  const track = el('shader-track')
  const fill = el('shader-fill')
  const cTrans = el('shader-c-translated')
  const cCached = el('shader-c-cached')
  const cPipes = el('shader-c-pipelines')
  const cElapsed = el('shader-c-elapsed')

  const label = el('shader-counter-label')
  if (label) label.textContent = t(state.shaderStats.label)
  const done = state.process.done ?? state.shaderStats.done
  const total = state.process.total ?? state.shaderStats.total
  const hasDeterminate = done != null && total != null && total > 0
  // The PC renderer's two long steps share one bar.
  const part = state.process.part ?? null
  const pct = pack ? part == null ? null : Math.min(100, Math.floor(part * 100))
    : hasDeterminate ? Math.min(100, Math.round((Math.min(done, total) / total) * 100)) : null

  if (step.message !== state.process.message) step = { message: state.process.message, since: Date.now(), from: part ?? 0 }

  if (msgEl) {
    if (pack) {
      msgEl.textContent = backendText(state.process.message)
    } else if (hasDeterminate) {
      msgEl.textContent = state.shaderStats.compatibility ? t('Translating shaders in compatibility mode')
        : done >= total ? t('Finishing…') : t('Preparing shaders')
    } else if (!state.process.message || /^preparing shaders$/i.test(state.process.message.trim()) || /^starting/i.test(state.process.message.trim())) {
      msgEl.textContent = state.firstRunPending ? t('Scanning game shader archives…') : t('Scanning game shader archives (~1–2 min on first pass)…')
    } else {
      msgEl.textContent = backendText(state.process.message)
    }
  }

  if (pctEl) pctEl.textContent = pct != null ? `${pct}%` : '…'
  const eta = el('shader-eta')
  if (eta) {
    const left = (elapsed: number, done: number, rest: number) => t('About {0} left', formatDuration(Math.ceil(elapsed * rest / done / 1000) * 1000))
    if (pack) {
      // How long the last step takes is not known before it runs: with a full driver cache it is over at once.
      const elapsed = Date.now() - step.since
      const made = (part ?? 0) - step.from
      const last = /^Step (\d+) of \1:/.test(state.process.message)
      eta.textContent = !last || part == null ? '' : part >= 1 ? t('Finishing…')
        : elapsed >= 15_000 && made >= 0.02 ? left(elapsed, made, 1 - part) : hasDeterminate ? t('Estimating…') : ''
    } else {
      const elapsed = state.telemetry.startedAt ? Date.now() - state.telemetry.startedAt : 0
      eta.textContent = hasDeterminate && done > 0 && done < total && elapsed > 0 ? left(elapsed, done, total - done)
        : hasDeterminate && done >= total ? t('Finishing…') : t('Estimating…')
    }
  }
  if (track && fill) {
    if (pct == null) track.removeAttribute('aria-valuenow')
    else track.setAttribute('aria-valuenow', String(pct))
    track.classList.toggle('indeterminate', pct == null)
    fill.style.width = pct != null ? `${pct}%` : '34%'
  }

  if (cTrans) {
    cTrans.textContent =
      done != null && total != null ? t('{0} / {1}', done.toLocaleString(getLanguage()), total.toLocaleString(getLanguage())) : done != null ? done.toLocaleString(getLanguage()) : '—'
  }
  if (cCached) cCached.textContent = state.shaderStats.cached != null ? state.shaderStats.cached.toLocaleString(getLanguage()) : '—'
  if (cPipes) cPipes.textContent = state.shaderStats.pipelines != null ? state.shaderStats.pipelines.toLocaleString(getLanguage()) : '—'
  if (cElapsed) {
    cElapsed.textContent = state.telemetry.startedAt ? formatDuration(Date.now() - state.telemetry.startedAt) : '00:00'
  }
}

function isPlaying(): boolean {
  return !!state.process?.active && state.process.kind === 'play'
}

export function gameFileWarning(): string {
  return state.setupChecks.some(check => check.id === 'gamefiles' && check.status === 'bad')
    ? [t('Game files'), t('Fix needed')].join(' · ')
    : ''
}

/** The one step of the preparation that waits for the player. */
export function playersTurn(): boolean {
  return /: The game opens now\. /.test(state.process?.message ?? '')
}

function playHeading(): [string, string] {
  if (isPlaying()) return [t('Playing'), t('Changes here apply the next time you start the game. Press F10 in game to change settings now.').replace('F10', (state.values?.menu_key ?? 'f10').toUpperCase())]
  if (showFirstRun()) return [t('Set up VIceH'), firstRunSubtitle()]
  if (state.process?.active && state.process.kind === 'shaders') {
    if (usesPack()) {
      const text = backendText(state.process.message)
      return playersTurn() ? [t('Your turn'), text.replace(/^[^:]+: /, '')] : [t('Preparing for your PC'), text]
    }
    return [t('Preparing shaders'), playWhenDone()
      ? t('The game starts when preparation finishes.')
      : t('You can change settings while shaders are prepared.')]
  }
  if (state.process?.crash) {
    return [t('The game closed unexpectedly'), '']
  }
  const warning = firstRunReady() && gameFileWarning()
  if (warning) return [warning, [t('System'), t('Health')].join(' → ')]
  const gpu = compactGpuName(state.hardware?.gpu)
  const vram = state.hardware?.vramBytes
  return [firstRunReady() ? t('Ready to play') : firstRunPlayHint(), vram ? t('{0} · {1} VRAM', gpu, formatBytes(vram)) : gpu]
}

function renderFactsBarInner(): string {
  const { recommended, verified } = selectedRuntimes()
  const checked = state.runtimesChecked && !!recommended.length
  const gameProblem = gameFileWarning()
  const preparing = state.process?.active && state.process.kind === 'shaders'
  const ready = shadersReady()
  const fact = (id: string, status: 'ok' | 'warn' | 'idle', label: string, detail: string, action: string, button: string): string => `
    <div class="fact-item ${status}" id="fact-${id}">
      <span class="fact-mark" aria-hidden="true">${status === 'ok' ? icons.check : status === 'warn' ? icons.warn : icons.clock}</span>
      <div><h3>${esc(label)}</h3><p><bdi>${esc(detail)}</bdi></p></div>
      ${button && `<button type="button" class="btn sm${id === 'shaders' && !ready ? '' : ' ghost'}" id="fact-action-${id}" ${action}
        aria-label="${esc(label)} · ${esc(button)}">${esc(button)}</button>`}
    </div>`
  return [
    fact('shaders', ready ? 'ok' : 'idle', t('Shaders'),
      preparing ? t('Preparing shaders') : ready ? t('Shaders ready') : t('Not checked'),
      preparing || ready ? 'data-tab="Logs"' : 'data-process="shaders"',
      preparing || ready ? (state.config.launch.developer ? t('Logs') : '') : t('Prepare shaders')),
    fact('game', gameProblem ? 'warn' : 'ok', t('Game folder'), state.config.paths.gameDir,
      'data-jump-settings="launcher" data-focus-path="gameDir"', t('Change')),
    fact('runtimes', !checked ? 'idle' : verified < recommended.length ? 'warn' : 'ok', t('Libraries'),
      checked ? t('{0}/{1} Verified', verified, recommended.length) : t('Not checked'), 'data-tab="Runtimes"', t('Show')),
  ].join('')
}

const lastFacts = new WeakMap<HTMLElement, string>()

function updateFactsBar(): void {
  const bar = el('play-facts')
  if (!bar) return
  bar.hidden = state.tab !== 'System' || state.subTab !== 'Health'
  if (bar.hidden) return
  el('health-title')!.textContent = playHeading()[0]
  el('health-note')!.textContent = shadersReady() ? '' : usesPack() ? t('VIceH prepares the game for your PC once. This takes a while.') : t('Preparing shaders first reduces stutter in new areas.')
  const html = renderFactsBarInner()
  if (lastFacts.get(bar) !== html) {
    replaceContent(bar, html)
    lastFacts.set(bar, html)
  }
}

export function graphicsSummary(): string {
  const profile = activeConsoleProfile()
  const up = settingValue('upscaler')
  const provider = up === 'default' ? (isNvidiaGpu() ? 'dlss' : 'fsr') : up
  const mode = displayChoice('upscaler_mode')
  return [
    // The console profiles are the earlier renderer's.
    ...(state.config.launch.renderer === 'pc' ? [] : [t(consoleField.choices!.find(([id]) => id === profile)![1])]),
    provider === 'off' ? 'TAAU' :
      formatChoiceLabel(provider) + ' ' + formatChoiceLabel(mode === 'default' ? defaultUpscalerMode(pictureProfile(state.config.launch)) : mode),
    formatChoiceLabel(outputSize(pictureProfile(state.config.launch), state.config.launch.resolution, state.hardware, state.config.launch.ultrawide)),
  ].join(listSeparator())
}

function updateQuickGraphics(): void {
  if (state.tab === 'Settings') views.drawSettingsTabContent()
  views.updateChrome()
}

export function launchNotices(): string {
  return `
      <section id="crash-card" tabindex="-1" aria-labelledby="crash-title" hidden></section>
      <div class="update-banner" id="update-banner" role="region" aria-label="${tx('VIceH update')}" hidden></div>
      <div class="callout" id="shader-result" hidden>
        <p class="callout-text" id="shader-result-text" role="status"></p>
        <button type="button" class="btn sm ghost" data-action="dismiss-shader-result">${tx('Dismiss')}</button>
      </div>
      <div class="shader-drawer" id="shader-drawer" aria-label="${tx('Shader preparation')}" hidden>
        <div class="shader-drawer-top">
          <div class="shader-drawer-title">
            <span class="shader-drawer-msg" id="shader-msg">${tx('Starting…')}</span>
          </div>
        </div>
        <p class="callout-text" id="shader-compile-limit" role="status" hidden></p>
        <dl class="shader-counters">
          <div class="shader-counter"><dt id="shader-counter-label">${tx('Processed')}</dt><dd id="shader-c-translated">—</dd></div>
          <div class="shader-counter"><dt>${tx('Cached')}</dt><dd id="shader-c-cached">—</dd></div>
          <div class="shader-counter"><dt>${tx('Pipelines')}</dt><dd id="shader-c-pipelines">—</dd></div>
          <div class="shader-counter"><dt>${tx('Elapsed')}</dt><dd id="shader-c-elapsed">00:00</dd></div>
        </dl>
      </div>

      `
}

/** What a click on Play would start: three lines at most, each with the one place to change it. */
function playRows(): string {
  const row = (id: string, label: string, detail: string, button = '') => `
    <div class="play-row" id="play-row-${id}"><h2>${esc(label)}</h2><p><bdi>${esc(detail)}</bdi></p>${button}</div>`
  const preparing = state.process?.active && state.process.kind === 'shaders'
  const preset = graphicsPresets().find(matchesPreset)
  const files = gameFileWarning()
  return [
    files && row('files', t('Game files'), t('Fix needed'), `<button type="button" class="btn sm primary" id="play-files" data-tab="Setup">${tx('Show')}</button>`),
    row('graphics', t('Graphics'), [t(preset?.label ?? mixLabel()), graphicsSummary()].join(listSeparator()),
      `<button type="button" class="btn sm" id="play-change" data-tab="Settings">${tx('Change')}</button>`),
    // Our own renderer is the usual one and needs no line.
    state.config.launch.renderer === 'classic' ? row('renderer', t('Renderer'), 'Vodka Continued',
      `<button type="button" class="btn sm" id="play-renderer" data-jump-settings="version">${tx('Change')}</button>`) : '',
    preparing && usesPack() ? row('shaders', t('First start'), t('You can stop at any time. It goes on from there later.')) : '',
    shadersReady() || preparing || isPlaying() ? '' : usesPack()
      ? row('shaders', t('First start'), t('VIceH prepares the game for your PC once. This takes a while.'),
        `<button type="button" class="btn sm" id="play-prepare" data-process="shaders">${tx('Prepare only')}</button>`)
      : row('shaders', t('Shaders'), t('Preparing shaders first reduces stutter in new areas.'),
      `<button type="button" class="btn sm" id="play-prepare" data-process="shaders">${tx('Prepare shaders')}</button>`),
    usesPack() && !isPlaying() ? renderShaderSource() : '',
  ].join('')
}

function renderPlay(): string {
  const [title, note] = playHeading()
  return `<div class="play-page">
    <div class="page-head"><div><h1 id="play-title">${esc(title)}</h1><p id="play-note">${esc(note)}</p></div></div>
    <div id="play-rows">${playRows()}</div>
    <p class="runtime-detail" id="total-playtime" hidden></p>
  </div>`
}

function updatePlay(): void {
  const rows = el('play-rows')
  if (!rows) return updateFirstRunActions()
  const [title, note] = playHeading()
  const heading = el('play-title')!, line = el('play-note')!
  if (heading.textContent !== title) heading.textContent = title
  if (line.textContent !== note) line.textContent = note
  const html = playRows()
  if (lastFacts.get(rows) !== html) {
    replaceContent(rows, html)
    lastFacts.set(rows, html)
  }
  const prepare = el<HTMLButtonElement>('play-prepare')
  if (prepare) prepare.disabled = !firstRunReady() || !pathsReady('shaders', state.pathStates) || state.starting || state.runtimeBusy ||
    !!state.runtimeAuto?.active || !!state.setupBusy || state.updateInstalling
}

const playPage: Page = {
  render: () => showFirstRun() ? renderFirstRunSetup() : renderPlay(),
  restoreFocus: true,
  mounted: () => { void refreshPlaytime() },
  update: updatePlay,
}

export {
  ingestLogMetrics,
  playPage,
  resetLiveMetrics,
  updateFactsBar,
  playHeading,
  updateQuickGraphics,
  updateShaderDrawer,
}
