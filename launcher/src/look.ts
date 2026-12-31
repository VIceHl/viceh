import { state } from './state'

/** The options of how the launcher, F9, F10 and the notices look (crates/hustler-pc/src/settings/ours.rs). */
export const lookKeys = [
  'panel_design', 'panel_theme', 'panel_glass', 'panel_blur', 'panel_bend', 'panel_rim', 'panel_round', 'panel_slant', 'panel_calm', 'panel_readable',
]

type Design = 'VIceH' | 'VIceH-Marina' | 'Classic'

const read = (key: string) => state.pendingSettingWrites[key] ?? state.values[key] ?? 'default'

export function design(): Design {
  const saved = read('panel_design')
  return saved === 'VIceH-Marina' || saved === 'Classic' ? saved : 'VIceH'
}

/** What an option is without a choice, where the design says it. tests/look.test.mjs compares it with the program's. */
export function usualInDesign(key: string, of: Design = design()): string | undefined {
  const marina = of === 'VIceH-Marina'
  switch (key) {
    case 'panel_glass': case 'panel_rim': case 'panel_round': case 'panel_calm': return marina ? 'on' : 'off'
    case 'panel_slant': return marina ? 'off' : 'on'
    case 'panel_blur': return 'medium'
    case 'panel_bend': return 'on'
    case 'overlay_opacity': return of === 'Classic' ? '100%' : marina ? '60%' : '80%'
  }
  return undefined
}

/** Whether an option does something in the design that is chosen. */
export function countsInDesign(key: string): boolean {
  const classic = design() === 'Classic'
  if (key === 'panel_design' || key === 'panel_theme') return true
  if (key === 'panel_blur' || key === 'panel_bend') return !classic && on('panel_glass')
  if (key === 'f9_bar_inside') return !classic && read('f9_simple') === 'bar'
  if (lookKeys.includes(key) || ['f9_opacity', 'f9_place', 'f9_simple', 'f9_limiter', 'f9_stutters', 'f9_picture'].includes(key)) return !classic
  return true
}

function on(key: string): boolean {
  const saved = read(key)
  return (saved === 'default' ? usualInDesign(key) : saved) === 'on'
}

/** Gives the page the look. The classic one is the page without any of these marks. */
export function applyLook(): void {
  const root = document.documentElement, now = design(), classic = now === 'Classic'
  root.toggleAttribute('data-rail', now === 'VIceH-Marina')
  root.toggleAttribute('data-upright', !classic && !on('panel_slant'))
  root.toggleAttribute('data-round', !classic && on('panel_round'))
  root.toggleAttribute('data-calm', !classic && on('panel_calm'))
  for (const [key, def] of state.definitions ?? []) {
    const usual = usualInDesign(key, now)
    if (usual) def.defaultDetail = usual
  }
}
