import { countsInDesign, lookKeys } from '../../look'
import { experimentalOverrides } from '../../graphics-presets'
import { renderPins } from '../../runner-settings'
import { advancedGroup, advancedGroups, controllerGroups, gameTabPathKeys, hdrSliderFields, icons, padActionOf, remapFieldsOf } from '../../controls'
import { renderSubviewLink } from './links'
import { settingCopy } from './copy'
import { groups } from './sections'
import { settingValue, unlockerRelevant } from '../../render'
import { LAUNCHER_LANGUAGES, t } from '../../i18n'
import {
  PALETTE_PRESETS, detectActivePreset, getPreset, hasCustomTokenOverrides, resolveEffectiveTokens,
} from '../../palette'
import { isNvidiaGpu, renderFieldByKey, renderLaunchFieldRow, renderPathSettingRow, tx } from '../../render'
import { renderUiScaleControl } from '../../scale'
import { state } from '../../state'
import { esc } from '../../ui'
import { renderKeybindsTab } from '../keybinds'
import { renderRemapNote, renderRemapRow } from '../remap'
import { renderLauncherRows, renderUpdateRows } from '../settings-launcher-rows'
import { renderPresetRow, consoleField, renderConsoleProfileControl } from './presets'
import type { Section } from './sections'

function renderAppearanceSection(): string {
  const active = detectActivePreset(state.config.theme)
  const custom = hasCustomTokenOverrides(state.config.theme)
  const preset = getPreset(active)
  const resolved = resolveEffectiveTokens(state.config.theme)
  const chips = PALETTE_PRESETS.map(p => {
    const pressed = p.id === active && !custom
    return `<button type="button" class="theme-chip" data-preset="${p.id}" aria-pressed="${pressed}" title="${tx(p.name)} · ${tx(p.tagline)}">
      <span class="theme-chip-dots" aria-hidden="true">
        <span style="background:${p.tokens.bg}"></span>
        <span style="background:${p.tokens.surface}"></span>
        <span style="background:${p.tokens.accent}"></span>
      </span>
      <span class="theme-chip-name">${tx(p.name)}</span>
    </button>`
  }).join('')

  const currentLang = state.config.language
  const langSelectHtml = `
    <div class="select-wrap">
      <select id="launcher-language" class="select-native" data-launcher-language="1">
        ${LAUNCHER_LANGUAGES.map(([code, label]) => `<option value="${esc(code)}"${currentLang === code ? ' selected' : ''}>${esc(code === 'auto' ? t(label) : label)}</option>`).join('')}
      </select>
      <span class="select-chevron">${icons.chevron}</span>
    </div>`

  return `
    <div class="adv-section">
      <h3 class="adv-section-title">${esc(t('Appearance'))}</h3>
      <div class="flat-rows">
        <div class="setting-row" data-row-key="language">
          <div class="setting-info">
            <div class="setting-label-row">
              <label class="setting-label" for="launcher-language">${esc(t('Launcher Language'))}</label>
            </div>
          </div>
          <div class="setting-control-cell wide">${langSelectHtml}</div>
        </div>
        <div class="setting-row" data-row-key="uiScale">
          <div class="setting-info">
            <div class="setting-label-row">
              <span class="setting-label">${esc(t('Interface size'))}</span>
            </div>
          </div>
          <div class="setting-control-cell">${renderUiScaleControl()}</div>
        </div>
        <div class="setting-row" data-row-key="theme">
          <div class="setting-info">
            <div class="setting-label-row">
              <span class="setting-label">${esc(t('Color Theme'))}</span>
            </div>
          </div>
          <div class="setting-control-cell">
            <div class="theme-presets-inline" role="group" aria-label="${tx('Color Theme')}">${chips}</div>
          </div>
        </div>
        ${!state.config.launch.developer ? '' : `<div class="setting-row" data-row-key="palette">
          <div class="setting-info">
            <div class="setting-label-row">
              <span class="setting-label">${esc(t('Palette Studio'))}</span>
            </div>
          </div>
          <div class="setting-control-cell">
            <button type="button" class="palette-trigger" id="palette-trigger"
              data-action="open-palette" aria-haspopup="dialog" aria-expanded="${state.paletteOpen}" aria-controls="palette-drawer">
              <span class="swatch-trio" id="palette-trigger-swatches" aria-hidden="true">
                ${[resolved.bg, resolved.surface, resolved.accent].map(c => `<span class="swatch-dot" style="background:${c}"></span>`).join('')}
              </span>
              <span id="palette-trigger-name">${esc(custom ? t('{0} (Custom)', t(preset.name)) : t(preset.name))}</span>
            </button>
          </div>
        </div>`}
      </div>
    </div>`
}

function fields(keys: string[], filtering = false): string {
  return `<div class="flat-rows">${keys.map(key => {
    if (key === 'rain_fix' && settingValue(key) === 'default') return ''
    // The launcher never sets the light details for a Linux runner.
    if (key === 'gpuCrashAuto' && state.boot?.platform?.profile === false) return ''
    if (!filtering) {
      if (!countsInDesign(key)) return ''
      if (hdrSliderFields.includes(key) && settingValue('hdr') !== 'on') return ''
      if (key === 'panel_scale' && ['default', 'off'].includes(settingValue('perf_overlay'))) return ''
      if (key === 'useMfgUnlocker' && !unlockerRelevant()) return ''
    }
    if (key.startsWith('pad:')) {
      const action = padActionOf(key)
      return action && state.definitions.has(remapFieldsOf(action.set ?? 'foot')[0]) ? renderRemapRow(key) : ''
    }
    switch (key) {
      case 'preset': return renderPresetRow()
      case 'console': return renderLaunchFieldRow(consoleField, renderConsoleProfileControl())
      case 'experimental': return renderSubviewLink('experimental')
      case 'buttons': return renderSubviewLink('buttons')
      case 'shaderReplace': return renderPathSettingRow('shaderReplace')
      case 'driverProfile': return state.boot?.platform?.profile !== false && isNvidiaGpu() ? `<div class="setting-row" data-row-key="driverProfile">
        <div class="setting-info">
          <div class="setting-label-row">
            <span class="setting-label">${tx('NVIDIA Driver Shader Profile')}</span>
          </div>
          <p class="setting-desc">${tx('Changes NVIDIA driver settings. May ask for administrator approval.')}</p>
        </div>
        <div class="setting-control-cell">
          <button type="button" class="btn sm" data-process="profile">${icons.spark}<span>${tx('Apply NV Profile')}</span></button>
        </div>
      </div>` : ''
      default: return renderFieldByKey(key)
    }
  }).join('')}</div>`
}

function group(label: string, contents: string): string {
  return `<div class="adv-section"><h3 class="adv-section-title">${tx(label)}</h3>${contents}</div>`
}

/** A row like every other one, with buttons in place of a value. */
function actionRow(key: string, value: string, buttons: string): string {
  return `<div class="setting-row" data-row-key="${key}">
    <div class="setting-info"><span class="setting-label">${tx(settingCopy[key].label)}</span></div>
    <div class="setting-control-cell shortcut-actions"><bdi class="row-value">${esc(value)}</bdi>${buttons}</div></div>`
}

export function renderSection(section: Section, filtering: boolean): string {
  // Only what the chosen renderer reads, and no heading over nothing.
  const some = (label: string, keys: string[]) => {
    const read = keys.filter(key => section.keys.includes(key))
    return read.length ? group(label, fields(read, filtering)) : ''
  }
  switch (section.id) {
    case 'controls':
      return renderKeybindsTab(false) + groups.controls!.slice(3).map(([label, keys]) => some(label, keys)).join('')
    case 'keybinds':
      return renderKeybindsTab()
    case 'buttons':
      return controllerGroups.map(({ label, keys, note }, at) =>
        group(label, (at === 0 && !filtering ? renderRemapNote() : '') +
          (note && !filtering ? `<div class="remap-note"><p class="setting-desc">${tx(note)}</p></div>` : '') +
          fields(keys, filtering))).join('')
    case 'launcher': {
      const rows = renderUpdateRows()
      const updates = rows && group('Updates', rows)
      return renderAppearanceSection() +
        some('Look', lookKeys) +
        group('Game', renderSubviewLink('version') + renderSubviewLink('folders')) +
        updates +
        group('Behavior', fields(['autoMinimize', 'closeOnPlay', 'autoRuntimes', 'autoUpdateLibraries']) + renderLauncherRows() + fields(['developer'])) +
        (state.boot?.platform?.runnerChoices.length ? renderPins() : '')
    }
    case 'version':
      return fields(['renderer']) +
        actionRow('build', state.playedVersion,
          `<button type="button" class="btn sm" data-action="build-versions">${icons.download}${tx('Choose a version')}</button>${state.previousBuild ? `
            <button type="button" class="btn sm ghost" data-action="go-back">${icons.revert}${tx('Go back to {0}', state.previousBuild[0])}</button>` : ''}`) +
        actionRow('launcherVersion', state.boot.appVersion, state.boot.platform?.updateMode === 'manual'
          ? ''
          : `<button type="button" class="btn sm" data-action="check-update">${icons.refresh}${tx('Check for updates')}</button>
            <button type="button" class="btn sm ghost" data-action="previous-versions">${icons.revert}${tx('Other versions')}</button>`) +
        `<div class="setting-row">
          <div class="setting-info"><span class="setting-label">${tx('Open releases')}</span></div>
          <div class="setting-control-cell shortcut-actions">
            <button type="button" class="btn sm" data-action="open-link" data-link="releases">GTaHub</button>
            <button type="button" class="btn sm" data-action="open-link" data-link="release-mirror">GitHub</button>
          </div>
        </div>`
    case 'folders':
      return gameTabPathKeys.map(renderPathSettingRow).join('')
    case 'experimental': {
      const count = experimentalOverrides().length
      return `<div class="experimental-warning" role="note">
          <strong>${tx('Untested engine settings')}</strong>
          ${tx('Untested on PC. May cause rendering errors.')}
          ${count ? `<span>${tx('{0} experimental overrides active', count)}</span>
            <button type="button" class="btn sm" data-action="reset-experimental">${tx('Reset')}</button>` : ''}
        </div>` + advancedGroups.map(label => {
          const keys = section.keys.filter(key => advancedGroup(state.definitions.get(key)!) === label)
          return keys.length ? group(label, fields(keys)) : ''
        }).join('')
    }
    case 'graphics':
      // Presets sit above the list. Search still finds them as a row.
      if (!filtering) return fields(['console'].filter(key => section.keys.includes(key))) +
        groups.graphics!.slice(1).map(([label, keys]) => some(label, keys)).join('')
    // falls through
    default:
      return groups[section.id]!.map(([label, keys]) => some(label, keys)).join('')
  }
}
