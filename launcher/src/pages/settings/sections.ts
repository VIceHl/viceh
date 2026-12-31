import { controllerGroups, gameTabPathKeys, keybindGroups, neuralRenderingFields, settingsTabs, unreadBindings } from '../../controls'
import { lookKeys } from '../../look'
import type { Definition, SettingsTab } from '../../types'
import { state } from '../../state'

export type Section = { id: SettingsTab; label: string; keys: string[] }

export const parents: Partial<Record<SettingsTab, SettingsTab>> = {
  keybinds: 'controls', buttons: 'controls', experimental: 'advanced', version: 'launcher', folders: 'launcher',
}

export type Group = [string, string[]]
export const groups: Partial<Record<SettingsTab, Group[]>> = {
  graphics: [
    ['Preset', ['preset', 'console', 'pc_quality']],
    ['Image quality', ['pc_render_scale', 'upscaler', 'upscaler_mode', 'upscaler_sharpener', 'upscaler_sharpening', 'ray_reconstruction', 'raw_reflections', 'rrPreset', 'dlssPreset']],
    ['Frame generation', ['frame_generation', 'frame_generator', 'useMfgUnlocker']],
    ['Input delay', ['reflex', 'frame_warp']],
    ['Detail', ['pc_texture_limit', 'texture_detail', 'texture_sharpness', 'anisotropic_filtering', 'full_reflections', 'draw_scale', 'crowd_density', 'traffic_density']],
    ['Effects', ['motion_blur', 'depth_of_field', 'color_filter', 'vignette', 'aim_vignette', 'dark_edges', 'heat_haze']],
    ['Experimental', neuralRenderingFields],
  ],
  display: [
    ['Screen', ['display_mode', 'gameDisplay', 'aspectRatio', 'resolution', 'ultrawide', 'noLetterbox', 'vsync', 'frame_rate', 'frame_pacing', 'pc_vsync', 'pc_black_bars']],
    ['Brightness and HDR', ['gamma', 'hdr', 'hdr_peak_brightness', 'hdr_paper_white', 'hdr_black_level', 'hdr_brightness']],
    ['Overlays', ['perf_overlay', 'panel_scale', 'panel_key', 'perf_alerts', 'menu_key', 'first_person_key', 'hidePipelineBanner', 'panel_position', 'menu_scale', 'overlay_opacity', 'f9_opacity', 'f9_place', 'f9_simple', 'f9_bar_inside']],
    ['F9 figures', ['f9_all', 'f9_frames', 'f9_cpu_load', 'f9_cpu_clock', 'f9_cpu_power', 'f9_busiest_thread', 'f9_ram', 'f9_ram_reserved', 'f9_large_pages', 'f9_gpu_load', 'f9_gpu_clock', 'f9_gpu_temperature', 'f9_gpu_power', 'f9_vram', 'f9_limiter', 'f9_stutters', 'f9_picture']],
  ],
  controls: [
    ['General', ['enabled']],
    ['Mouse', ['nativeAim', 'aimSensitivity', 'sensitivity', 'invertY', 'menuMouse', 'wheelWeaponSwitch']],
    ['Keyboard', ['keybinds', 'prompts', 'nativeActions', 'aircraftBumperYaw', 'aircraftTenkeyless', 'autoPadLayout', 'keyboardDriving', 'vehicleAutoCenter', 'gasRiseMs', 'sprintMode']],
    ['DualSense', ['controller_connection', 'controller_vibration_strength', 'controller_haptics_boost', 'controller_trigger_strength', 'controller_trigger_aim', 'controller_trigger_shoot', 'controller_trigger_brake', 'controller_trigger_gas', 'controller_trigger_stiffness']],
    ['Sound and light', ['controller_speaker', 'controller_speaker_volume', 'controller_mute_button', 'controller_speaker_phone', 'controller_cop_scanner', 'controller_light_bar', 'controller_light_bar_color', 'controller_light_bar_jason', 'controller_light_bar_lucia', 'controller_wanted_stars']],
    ['Touchpad', ['controller_touchpad', 'controller_touchpad_sensitivity', 'controller_touchpad_invert', 'controller_swipe_up', 'controller_swipe_up_hold', 'controller_swipe_down', 'controller_swipe_down_hold', 'controller_swipe_left', 'controller_swipe_left_hold', 'controller_swipe_right', 'controller_swipe_right_hold']],
    ['Controller', ['buttons', 'dsInput', 'dsTriggers', 'dsTriggerStrength', 'dsHaptics', 'dsLightbar', 'left_stick_sensitivity', 'left_stick_curve', 'right_stick_sensitivity', 'right_stick_curve']],
  ],
  buttons: controllerGroups.map(({ label, keys }): Group => [label, keys]),
  game: [
    ['General', ['gameLanguage', 'skipIntro']],
    ['Camera', ['first_person', 'first_person_fov']],
    ['Fixes', ['steadierSound', 'weatherFix', 'rainFix', 'rain_fix']],
    ['Owned content', ['ultimateEdition', 'viceCityPack']],
  ],
  launcher: [
    ['Appearance', ['language', 'uiScale', 'theme', 'palette']],
    ['Look', lookKeys],
    ['Game', ['version', 'folders']],
    ['Updates', ['tellUpdates']],
    ['Behavior', ['autoMinimize', 'closeOnPlay', 'autoRuntimes', 'autoUpdateLibraries', 'rememberWindowState', 'playtime', 'startMenu', 'desktopShortcut', 'developer']],
  ],
  advanced: [
    ['Rendering', ['dlssInt8', 'frame_warp_reach', 'scaling_mode', 'taa', 'motion_blur_scale', 'motion_blur_limit', 'pc_ray_tracing']],
    ['Performance', ['asyncCompute', 'subrenderWorkers', 'prepareMode', 'lazyPipelines', 'gpuCrashDiagnostics', 'gpuCrashAuto', 'pc_prepare_shaders', 'pc_recording_threads']],
    ['Memory', ['largePages', 'cardBudget', 'streamBudget', 'keptMipsMb', 'mipBias', 'dstorageCacheGb', 'pc_kept_pipelines', 'pc_texture_cache']],
    ['Presentation', ['allowTearing', 'sync_interval']],
    ['Overrides', ['experimental', 'mfgUnlocker', 'shaderReplace', 'driverProfile']],
  ],
}

// The launcher's own options that the new program has no use for, with the name
// each is passed by. tests/program-reads.test.mjs compares them with its source.
export const unreadByNewProgram: Readonly<Record<string, string>> = {
  dlssPreset: 'LARP_DLSS_PRESET', rrPreset: 'LARP_RR_PRESET', dlssInt8: 'LARP_DLSS_INT8',
  useMfgUnlocker: 'LARP_MFG_UNLOCKER', mfgUnlocker: 'LARP_MFG_UNLOCKER',
  asyncCompute: 'LARP_ASYNC_COMPUTE', lazyPipelines: 'LARP_LAZY_PIPELINES',
  hidePipelineBanner: 'LARP_HIDE_PIPELINE_BANNER', keptMipsMb: 'LARP_KEPT_MIPS_MB', mipBias: 'LARP_MIP_BIAS',
  noLetterbox: 'LARP_NO_LETTERBOX', gameDisplay: 'LARP_DISPLAY', steadierSound: 'LARP_AUDIO_BUFFER_MS',
  shaderReplace: 'LARP_SHADER_REPLACE',
  // Read only to say that it is not there yet.
  ultrawide: 'LARP_ULTRAWIDE',
  // Arguments of the earlier program, and what prepares its shaders and driver profile.
  console: '--console', skipIntro: '-skipToIIS', cardBudget: '--card-budget', streamBudget: '--stream-budget',
  prepareMode: 'prepare-shaders', driverProfile: 'nvprofile',
}
// The new program has these among its own options, which are kept in the settings file.
export const ownInNewProgram: Readonly<Record<string, string>> = {
  vsync: 'pc_vsync', subrenderWorkers: 'pc_recording_threads', dstorageCacheGb: 'pc_texture_cache',
}
// The game's options are written in small letters with underscores, the launcher's own are not.
const gameOption = /^(?!pad:)[a-z0-9]+(_[a-z0-9]+)+$|^(hdr|upscaler|reflex|taa|gamma|vignette|resolution)$/
const newProgramOnly = (key: string) => /^(pc|f9)_|^(panel_position|menu_scale|overlay_opacity)$/.test(key) || lookKeys.includes(key)

export function settingsSections(definitions: Iterable<Definition>, overrides: readonly string[] = []): Section[] {
  const sections = settingsTabs.map(tab => {
    const keys = groups[tab.id]!.flatMap(([, keys]) => keys)
    if (tab.id === 'launcher') keys.push(...overrides.map(id => 'runner-' + id))
    return { ...tab, keys }
  })
  const all = [...definitions]
  const read = new Set(all.map(def => def.key))
  // The backend names the game's options a renderer reads; the launcher's own are told apart here.
  const pc = state.config?.launch.renderer === 'pc'
  const developer = !!state.config?.launch.developer
  for (const section of sections) {
    if (!developer) section.keys = section.keys.filter(key => key !== 'palette')
    section.keys = section.keys.filter(key => read.has(key) || (pc ? !(key in unreadByNewProgram) && !unreadBindings.includes(key) && !(key in ownInNewProgram) && !gameOption.test(key) && !(key === 'buttons' && !read.has('controller_remap_cross')) : !newProgramOnly(key)))
  }
  return [...sections,
    { id: 'keybinds', label: 'Key bindings', keys: keybindGroups.flatMap(group => group.actions.map(action => action.key)).filter(key => !pc || !unreadBindings.includes(key)) },
    { id: 'buttons', label: 'Controller buttons', keys: controllerGroups.flatMap(group => group.keys) },
    { id: 'experimental', label: 'Engine overrides', keys: all.filter(def => def.advanced).map(def => def.key) },
    { id: 'version', label: 'Renderer and version', keys: ['renderer', 'build', 'launcherVersion'] },
    { id: 'folders', label: 'Folders', keys: gameTabPathKeys },
  ]
}

// Only When::Start settings must wait for another launch. When::Reset
// settings can also take effect when the game recreates its renderer.
export const startOnly = new Set([
  'resolution', 'hdr', 'depth_of_field', 'vignette', 'aim_vignette', 'dark_edges',
  'heat_haze', 'reflection_quality', 'rt_local_shadows', 'enabled', 'prompts', 'texture_sharpness',
  'anisotropic_filtering', 'full_reflections', 'raw_reflections',
])
