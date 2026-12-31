import type { DiagnosticStatus } from './api/diagnostics'
import type { CurrentSaves, SaveBackup } from './api/saves'
import { type ModList } from './mods'
import { ShaderStats } from './shaderStats'
import {
  type Bindings,
  type BindingsPayload,
  type Bootstrap,
  type Config,
  type Definition,
  type GameDisplay,
  type Hardware,
  type LiveTelemetry,
  type LogFilter,
  type Package,
  type PackSource,
  type PathCheckState,
  type Paths,
  type RuntimeProgress,
  type SaveSource,
  type SettingsTab,
  type SetupCheck,
  type Tab,
  type UpdateInfo,
  type UpdateProgress,
  type Values,
} from './types'

type CacheEdit = { value: string; saved?: Promise<boolean> }

type NoticeAction = { label: string; action: string; primary?: boolean }

// Bootstrap supplies boot and config before any page is mounted.
class LauncherState {
  boot!: Bootstrap
  config!: Config
  /** Writes what the player was told into the log. */
  noteError: ((text: string) => void) | undefined = undefined
  tab: Tab = 'Play'
  subTab = ''
  hardware: Hardware | undefined
  hardwarePending = true
  /** Connected displays, once listed. */
  displays: GameDisplay[] | undefined
  settingsLoaded = false
  vramObserved?: import('./budget').VramObserved
  values: Values = {}
  definitions = new Map<string, Definition>()
  process: DiagnosticStatus | undefined
  starting = false
  stopping = false
  editingProfile = false
  runtimeAuto?: ReturnType<typeof import('./runtime-auto').createRuntimeAuto>
  coreMismatch?: import('./types').CoreMismatch
  keptCorePair = ''
  pairingBusy = false
  runtimeBusy = false
  runtimeLoading = false
  runtimeProgress: RuntimeProgress | undefined
  updateInfo: UpdateInfo | undefined
  updateChecking = false
  updateInstalling = false
  /** A VIrage benchmark owns the game until it finishes. */
  benchmarkActive = false
  updateRevision = 0
  updateProgress: UpdateProgress | undefined
  dismissedVersion = ''
  packages: Package[] = []
  /** Missing libraries that lie on this computer already. */
  librariesFound: { id: string, folder: string, own?: boolean }[] = []
  runtimesChecked = false
  runtimeRequest = 0
  settingsRequest = 0
  pendingPaths: Set<Promise<boolean>> | undefined
  cacheEdit: CacheEdit | undefined
  cacheWrite: { value: string; done: Promise<void> } | undefined
  configQueue: Promise<void> = Promise.resolve()
  settingsQueue: Promise<void> = Promise.resolve()
  pendingSettingWrites: Values = {}
  settingFlushTimer: number | undefined
  savingCount = 0
  saveError: { message: string; retry?: () => Promise<void> } | undefined
  saveFlashText = ''
  saveFlashTimer: number | undefined
  ready = false
  firstRunPending = false
  pathStates: Record<keyof Paths, PathCheckState> = {
    gameDir: { state: 'missing', detail: 'Checking…' },
    larpExe: { state: 'missing', detail: 'Checking…' },
    dataDir: { state: 'missing', detail: 'Checking…' },
    cacheDir: { state: 'missing', detail: 'Checking…' },
    bindings: { state: 'optional', detail: 'Optional' },
    shaderReplace: { state: 'optional', detail: 'Auto' },
    modsDir: { state: 'optional', detail: 'Optional' },
  }
  notice: { text: string; error: boolean; actions?: NoticeAction[] } | undefined
  logSearch = ''
  logFilter: LogFilter = 'all'
  autoScroll = true
  search = ''
  settingsTab: SettingsTab = 'graphics'
  changedOnly = false
  paletteOpen = false
  tokensOpen = false
  colorSaveTimer: number | undefined
  bindingsState: Bindings | undefined
  bindingsSource: BindingsPayload['source'] | undefined
  bindingsLoading = false
  bindingsError: string | undefined
  bindingsSaveTimer: number | undefined
  bindingsRevision = 0
  bindingsQueue: Promise<void> = Promise.resolve()
  lastSaveFailure: { error: unknown } | undefined
  capturedButton: number | null = null
  capturingBind: { action: string; index: number | null } | null = null
  /** The controller button row waiting for the button it is to press. */
  capturingRemap: string | null = null
  lookKeysOpen = false
  telemetry: LiveTelemetry = { startedAt: null, fps: null, frameMs: null }
  shaderStats = new ShaderStats()
  shaderResult: { interrupted: boolean; notice?: LauncherState['notice'] } | undefined
  mods: ModList | undefined
  modsBusy = false
  modsRequest = 0
  setupChecks: SetupCheck[] = []
  recheckCore = false
  setupLoading = false
  setupRevision = 0
  passedChecksOpen = false
  setupBusy: string | null = null
  setupResults: Record<string, string> = {}
  saveOverview?: {
    dataDir: string
    current?: CurrentSaves
    currentError?: string
    backups?: SaveBackup[]
    backupsError?: string
    sourcesError?: string
  }
  saveUndo?: { dataDir: string; backupId: string }
  saveSources: SaveSource[] | null = null
  /** Folders on this PC that hold the game, looked for while none is chosen. */
  gamesFound: string[] = []
  /** Whether the PC renderer's own files are made and still fit. */
  packReady = false
  /** An installed vodka-continued build, and what the pack in use was made from (`render.pack.source.json`). */
  shaderSources: { vodkaContinued: string | null; pack: PackSource | null } = { vodkaContinued: null, pack: null }
  /** The build that is played, by its project's name and number. */
  playedVersion = ''
  /** The build before the last update, its name and its tag. */
  previousBuild: [string, string] | null = null
  savesExtra: string | null = null
  saveSourcesRequest = 0
  saveSourcesNotice: LauncherState['notice']
}

const state = new LauncherState()

export { state, type CacheEdit, type NoticeAction }
