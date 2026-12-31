// Runs in the page before the launcher's own code: answers what the program would.
// DATA comes from the program itself (see pictures.mjs), SCENE from the picture to be taken.
(() => {
  const GB = 2 ** 30, scene = SCENE, data = DATA
  const callbacks = new Map(), listeners = new Map(), unknown = new Set()
  let next = 1
  const never = () => new Promise(() => {})
  const game = 'C:\\Games\\Game', core = 'C:\\Games\\VIceH\\core\\larp.exe'
  const config = structuredClone(data.config)
  config.language = scene.language
  config.theme.preset = scene.theme
  config.launch.renderer = scene.renderer
  config.launch = { autoInstallLibraries: true, autoUpdateLibraries: true, ...config.launch, ...scene.launch }
  if (!['first-run', 'first-run-offer'].includes(scene.name)) { config.paths.gameDir = game; config.paths.larpExe = core }
  if (scene.name === 'updated') {
    config.updates = { tell: null, skipped: '0.9.2-vh.1-rc3', previous: { tag: 'v0.9.2-vh.1-rc1', version: '0.9.2-vh.1-rc1', build: '' } }
    config.hiddenNotices = ['pagefile']
  }
  const now = Math.floor(Date.UTC(2026, 11, 20, 18, 30) / 1000)
  const release = (version, newer = false) => ({ currentVersion: data.version, latestVersion: version, updateAvailable: newer, takesBuild: newer && scene.name !== 'update-kept', buildAvailable: false,
    releaseName: 'VIceH ' + version, releaseUrl: '', notes: 'Fixes for the picture on wide monitors.\nShorter start after an update.', assetUrl: null, assetSize: 38_400_000, checksumsUrl: null })
  const pack = (id, title, detail, folder, status = 'Verified') => ({ id, title, detail, folder, status, missing: [], mismatched: [] })
  const check = (id, title, status, detail, more = {}) => ({ id, title, status, detail, fix: null, admin: false, reboot: false, ...more })
  const bad = scene.name === 'pc-problems'
  const saves = { dataDir: 'D:\\Old\\data', label: 'VODKA', slots: 3, otherProfiles: 0, newest: now, importable: true, checked: true }
  const answers = {
    bootstrap: () => ({ platform: data.platform, startupStatus: null, firstRun: scene.name.startsWith('first-run'), appVersion: data.version,
      systemLanguage: 'en', config, configPath: 'C:\\Games\\VIceH\\launcher-config.json', defaultLaunch: data.defaultLaunch,
      singleKeyActions: data.singleKeyActions, definitions: data.definitions[scene.renderer], notice: null }),
    load_settings: () => ({ ...data.values, ...scene.values }),
    save_settings: ({ changes }) => ({ ...data.values, ...changes }),
    pack_ready: () => !['unprepared', 'first-run', 'first-run-offer'].includes(scene.name),
    load_vram_observed: () => null,
    start_menu_shortcut: () => ({ state: 'off' }),
    set_start_menu_shortcut: ({ on }) => ({ state: on ? 'on' : 'off' }),
    load_bindings: () => data.bindings,
    inspect_game_dir: ({ path }) => path ? '1.0.0' : Promise.reject('Choose the game folder'),
    check_path: ({ key, path }) => path || key === 'bindings' ? null : Promise.reject('Choose a folder'),
    hardware_info: () => ({ displayWidth: 2560, displayHeight: 1440, arch: 'ada', gpu: 'NVIDIA GeForce RTX 4070', vendorId: 0x10de,
      vramBytes: 12 * GB, driverVersion: bad ? '560.94' : '591.44', additionalAdapters: [], logicalCores: 16, os: 'Windows 11 25H2' }),
    game_displays: () => ({ displays: [
      { id: 'a', device: '\\\\.\\DISPLAY1', name: 'Monitor 27', width: 2560, height: 1440, primary: true, number: 1 },
      { id: 'b', device: '\\\\.\\DISPLAY2', name: 'TV 55', width: 3840, height: 2160, primary: false, number: 2 }], width: 2560, height: 1440 }),
    runtime_status: () => ({ mismatch: null, packages: answers.packages() }),
    install_runtimes: () => answers.packages(),
    packages: () => {
      const got = !['first-run', 'first-run-offer', 'libraries-none'].includes(scene.name), own = scene.name === 'libraries-own'
      const library = (id, title, detail, folder, maker, version, download, files) => ({
        ...pack(id, title, detail, folder, got && !(bad && id === 'xess') ? 'Verified' : 'Missing'), maker, version, download, license: 'https://example.com', outdated: false,
        from: got ? 'maker' : null, files: files.map(([name, size, sha256], at) => ({ name, size, sha256, actual: own && id === 'fsr' && !at ? 'c0ffee42'.repeat(8) : null, own: own && id === 'fsr' && !at })) })
      return [
        library('agility', 'Direct3D 12 Agility SDK 1.620.2', 'Microsoft’s Direct3D 12 runtime.', 'D3D12', 'Microsoft', '1.620.2', 35006223, [
          ['D3D12Core.dll', 4874024, '70a6d47d335b4a15180544c01a35b84474522a369dc582d85fe057313a3aeaa0']]),
        pack('sdl', 'SDL3 3.4.20', 'Window and controller support.', ''),
        library('fsr', 'AMD FidelityFX 2.4.0', 'FSR upscaling and 2× frame generation.', 'fsr', 'AMD', '2.4.0', 87448602, [
          ['amd_fidelityfx_loader_dx12.dll', 39184, 'e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb'],
          ['amd_fidelityfx_upscaler_dx12.dll', 57664272, 'aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace'],
          ['amd_fidelityfx_framegeneration_dx12.dll', 29679376, 'e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6']]),
        library('xess', 'Intel XeSS 3.0.2', 'XeSS upscaling and frame generation.', 'xess', 'Intel', '3.0.2', 76839749, [
          ['libxess.dll', 77795704, '251659dd84a3e84de67c886a4186e01f3eca49b00641906fe38bb6b807e5d5b7'],
          ['libxess_fg.dll', 22957432, 'ec5e0c65e075570c6ede72618bb666d0be0c2e10b2ea9762c0fe8cb8e375ab27'],
          ['libxell.dll', 415368, 'd2030dcd694fda8f2ec7e044b13e6db8f0b56d4ba9113a5efad334e3f3ded8c7']])]
    },
    find_libraries: () => scene.name === 'libraries-none' ? [{ id: 'xess', folder: 'D:\\Games\\Another port\\xess', own: false }] : [],
    pc_checks: () => [
      check('gpu', 'Graphics card', 'ok', 'NVIDIA GeForce RTX 4070 \u00b7 12 GB VRAM'),
      check('driver', 'NVIDIA driver', bad ? 'warn' : 'ok', bad ? 'Version 560.94. Older than 570.00: update for DLSS 4 / Frame Generation and fewer driver resets.' : 'Version 591.44.'),
      check('pagefile', 'Windows pagefile', bad ? 'warn' : 'ok', bad ? 'Custom and small (up to 4 GB; commit limit ~20 GB). The game and shader compiler can crash with os error 1455 / 0xC0000409 when commit runs out.' : 'Custom, up to 32 GB.', bad ? { review: 'Review fix', admin: true, reboot: true } : {}),
      check('gamefiles', 'Game files', bad ? 'bad' : 'ok', bad ? 'game_scarlett_master.exe is damaged or was not copied to the end. Copy it again from your own copy of the game.' : 'The files the game checks at start are there.'),
      check('disk', 'Game drive', 'ok', 'The game drive reads about 2400 MB/s.')],
    check_update: () => scene.name === 'no-network' ? Promise.reject('Could not reach git.gtahub.st: error sending request')
      : release(['update', 'update-kept'].includes(scene.name) ? '0.9.2-vh.2' : data.version, ['update', 'update-kept'].includes(scene.name)),
    previous_releases: () => scene.name === 'no-network' ? Promise.reject('offline') : [release('0.0.9'), release('0.0.8')],
    current_saves: () => ({ dataDir: config.paths.dataDir, path: config.paths.dataDir + '\\saves', slots: 4, otherProfiles: 0, newest: now, label: 'Chapter 3' }),
    find_saves: () => [saves],
    list_save_backups: () => [
      { id: '1', path: '', created: now - 86400, slots: 4, readable: 4, reason: 'Manual backup' }, { id: '2', path: '', created: now - 864000, slots: 2, readable: 2, reason: 'Before import' }],
    preview_save_import: () => ({ source: saves.dataDir, dataDir: config.paths.dataDir, slots: 3, newest: now, currentNewest: now - 9000, older: false,
      replacedSlots: [{ profile: '1', title: 'Chapter 3', name: 'SAVE0001' }] }),
    prepare_report: () => [{ name: 'report.txt', text: 'VIceH diagnostics\nLauncher ' + data.version + '\nOS: Windows 11 25H2\n' },
      { name: 'launcher-log.txt', text: '18:30:01 INFO started from <LAUNCHER>\n'.repeat(60) }],
    find_game: () => scene.name === 'first-run-offer' ? ['D:\\Games\\The game'] : [],
    note_error: () => null,
    shader_sources: () => ({ vodkaContinued: null, pack: null }),
    playtime_seconds: () => 151_200,
    list_mods: () => ({ folders: [{ path: 'C:\\Games\\VIceH\\mods', exists: true, default: true, fromEnv: false }], noMods: false, warnings: [], vise: null, updates: {},
      mods: ['Better Skies.asi', 'Longer Days.asi'].map((name, i) => ({ name, path: 'C:\\Games\\VIceH\\mods\\' + name, folder: 'C:\\Games\\VIceH\\mods', kind: 'asi', enabled: !i, size: 240_000, conflict: false, shadowed: false, viaViceHook: false })) }),
    list_mod_profiles: () => null,
    benchmark_history: () => ({ active: false, cacheReady: true, virageInstalled: true, downloading: false, virageVersion: '0.7.3', runs: [] }),
    renderer_list: () => [{ renderer: 'pc', project: 'VIceH', ours: true, tracker: 'x', installed: [['0.9.2-vh.1', '0.9.2-vh.1']], inUse: '0.9.2-vh.1',
      played: scene.name === 'updated' ? '0.9.2-vh.1-rc2' : data.version, previous: scene.name === 'updated' ? ['0.9.2-vh.1-rc1', 'v0.9.2-vh.1-rc1'] : null },
      { renderer: 'classic', project: 'Vodka Continued', ours: false, tracker: 'x', installed: [['1.1.2', 'vodka-continued-1.1.2']], inUse: null, played: '1.1.2', previous: null }],
    renderer_versions: ({ renderer }) => scene.name === 'no-network' ? Promise.reject('Could not reach git.gtahub.st') : renderer === 'pc' ? Promise.reject('VIceH has no public release yet') : [['1.1.4-beta.2', 'candidate'], ['1.1.3', 'stable'], ['1.1.2', 'stable']]
      .map(([version, channel]) => ({ tag: 'vodka-continued-' + version, version, channel, published: '', size: 34_899_590, notes: '' })),
    select_renderer: () => never(),
    begin_runtime_batch: () => 1,
    is_bundled_shader_dir: () => true,
    finish_close: () => false,
  }
  const plugin = (command, args) => {
    if (command === 'plugin:event|listen') {
      listeners.set(args.event, [...listeners.get(args.event) ?? [], args.handler]); return args.handler
    }
    if (command === 'plugin:dialog|open') return globalThis.pictures.choose ?? null
    if (command.endsWith('|is_maximized')) return false
    if (command.endsWith('|scale_factor')) return devicePixelRatio
    if (command.endsWith('|inner_size')) return { width: scene.width, height: scene.height }
    if (command.endsWith('|set_webview_zoom')) { document.documentElement.style.zoom = args.value; return null }
    return null
  }
  globalThis.isTauri = true
  globalThis.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } },
    transformCallback: (callback, once) => { const id = next++; callbacks.set(id, once ? value => { callbacks.delete(id); callback(value) } : callback); return id },
    unregisterCallback: id => callbacks.delete(id),
    convertFileSrc: path => path,
    invoke: async (command, args = {}) => {
      if (scene.waits?.includes(command)) return never()
      if (command.startsWith('plugin:')) return plugin(command, args)
      if (command in answers) return structuredClone(await answers[command](args))
      if (!/^(check_|save_|open_|start_|stop_|toggle_)/.test(command)) unknown.add(command)
      return null
    },
  }
  globalThis.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} }
  globalThis.pictures = {
    unknown,
    emit: (event, payload) => { for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ event, id, payload }) },
    status: more => pictures.emit('process-status', { kind: 'play', active: false, message: '', done: null, total: null, failed: false, cancelled: false, startupError: null, crash: null, ...more }),
  }
})()
