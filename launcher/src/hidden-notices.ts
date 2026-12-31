import { saveConfig } from './persistence'
import { state } from './state'
import type { SetupCheck } from './types'
import { views } from './views'

const keptCores = 'vodka.keep-core.'

/** Advice about this PC may be hidden. What is broken, or what the game or its saves need, may not. */
export function mayHide(check: SetupCheck): boolean {
  return (check.status === 'warn' || check.status === 'info') && !check.pendingRestart
    && !['disk', 'gamefiles', ...state.boot?.platform?.requiredChecks ?? []].includes(check.id)
}

export function isHidden(check: SetupCheck): boolean {
  return mayHide(check) && !!state.config?.hiddenNotices?.includes(check.id)
}

function keptCoreKeys(): string[] {
  try {
    return Object.keys(localStorage).filter(key => key.startsWith(keptCores))
  } catch { return [] }
}

export function anyHidden(): boolean {
  return !!state.config.hiddenNotices?.length || !!state.keptCorePair || keptCoreKeys().length > 0
}

export function hideNotice(id: string): void {
  if (!id || state.config.hiddenNotices?.includes(id)) return
  state.config.hiddenNotices = [...state.config.hiddenNotices ?? [], id]
  views.renderPane()
  views.updateChrome()
  void saveConfig().catch(() => undefined)
}

export function showHiddenNotices(): void {
  state.config.hiddenNotices = []
  state.keptCorePair = ''
  for (const key of keptCoreKeys()) localStorage.removeItem(key)
  views.refreshSettingsViewPreservingFocus()
  views.updateChrome()
  void saveConfig().catch(() => undefined)
}
