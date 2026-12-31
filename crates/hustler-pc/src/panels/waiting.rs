//! What the player sees while something takes minutes before the game's own window is there (docs/PC_RENDER.md, "Pipelines before play"): what is being
//! done, how far it is, how long that takes, and a button to go on without waiting.
//!
//! It is a small window of its own, painted like a panel and with a thread of its own, so that it answers while the rest works. It stays until the
//! game's window is in front. If it went before that, Windows would hand the foreground to another program, and the game would begin behind that one.
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Release};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU8, AtomicU64};
use std::sync::mpsc::channel;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, ScreenToClient};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetThreadDpiAwarenessContext};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_RETURN, VK_SPACE};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::page::{ACCENT, CHOSEN, EDGE, How, LINE, ON_ACCENT, Page, QUIET, Side, TEXT};
#[cfg(test)]
use super::page::GROUND;
use super::paint::{Canvas, needs, paint};

/// What the player wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Wish {
    Wait,
    /// To play now.
    GoOn,
    /// Not to play at all: the window was closed.
    End,
}

/// What stands in the window.
#[derive(Clone, Debug, Default, PartialEq)]
struct Now {
    /// How far it is: all of it is one.
    part: f32,
    left: Option<Duration>,
    /// It is over, and the game is starting.
    begins: bool,
    step: Step,
    line: String,
    detail: Option<String>,
    /// The game lists its pipelines, and so many are found ([`Collection`]). How many there are nobody knows, so `part` is only where the moving
    /// piece of the bar stands.
    found: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Step {
    #[default]
    Checking,
    Compiling,
    Loading,
    Starting,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Progress {
    pub part: f32,
    pub step: Step,
    pub line: String,
    pub detail: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Plan {
    pub(crate) weights: [u64; 4],
    pub(crate) part: f32,
    pub(crate) measured: bool,
}

impl Plan {
    pub(crate) fn new(compile_ms: u64, previous: Option<[u64; 4]>) -> Plan {
        let weights = previous.map_or([15, 65, 15, 5], |mut times| {
            if compile_ms > 0 {
                times[1] = compile_ms;
            }
            times
        });
        Plan { weights, part: 0.0, measured: previous.is_some() }
    }

    pub(crate) fn leave_out(&mut self, step: Step) {
        self.weights[step as usize] = 0;
    }

    pub(crate) fn resume(weights: [u64; 4], part: f32) -> Plan {
        Plan { weights, part: part.clamp(0.0, 0.999), measured: true }
    }

    pub(crate) fn compile_weight(&mut self, compile_ms: u64) {
        if self.measured {
            self.weights[1] = compile_ms.max(1);
        }
    }

    pub(crate) fn at(&mut self, step: Step, in_step: f32) -> f32 {
        let total = self.weights.iter().sum::<u64>().max(1);
        let before: u64 = self.weights[..step as usize].iter().sum();
        let value = (before as f64 + self.weights[step as usize] as f64 * f64::from(in_step.clamp(0.0, 1.0))) / total as f64;
        self.part = self.part.max(value.clamp(0.0, 0.999) as f32);
        self.part
    }
}

/// What the pointer can be over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Spot {
    None,
    Button,
    Close,
}

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static TOTAL: AtomicU64 = AtomicU64::new(0);
/// How many of them are finished; the most there is: all.
static READY: AtomicU64 = AtomicU64::new(u64::MAX);
static TOTAL_KNOWN: AtomicBool = AtomicBool::new(false);
static WISH: AtomicU8 = AtomicU8::new(Wish::Wait as u8);
/// What stands there, and since when it says how long it takes.
static NOW: Mutex<(Now, Option<Instant>)> = Mutex::new((Now { part: 0.0, left: None, begins: false, step: Step::Checking, line: String::new(), detail: None, found: None }, None));
static PLAN: [AtomicU64; 4] = [AtomicU64::new(15), AtomicU64::new(65), AtomicU64::new(15), AtomicU64::new(5)];
static PLAN_PART: AtomicU32 = AtomicU32::new(0.0f32.to_bits());
static PLAN_MEASURED: AtomicBool = AtomicBool::new(false);
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);
static OVER: AtomicU8 = AtomicU8::new(Spot::None as u8);
static DOWN: AtomicU8 = AtomicU8::new(Spot::None as u8);
/// It is to be painted anew, and has been told so.
static STALE: AtomicBool = AtomicBool::new(false);

/// Messages of ours: something in it is new; it is not needed any more.
const NEW: u32 = WM_APP + 1;
const GOES: u32 = WM_APP + 2;
/// Windows': the pointer went.
const WM_MOUSELEAVE: u32 = 0x02A3;

fn now() -> MutexGuard<'static, (Now, Option<Instant>)> {
    NOW.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---- What others say to it ---------------------------------------------------------------------------------------------------------------

/// Shows it. Whether it is there: without it all goes on the same, only nobody sees it.
pub(crate) fn open() -> bool {
    // (Behind a restart it begins where the last start left it.)
    open_with(Now { part: snapshot().part, ..Now::default() })
}

fn open_with(first: Now) -> bool {
    if WINDOW.load(Acquire) != 0 {
        return true;
    }
    *now() = (first, None);
    WISH.store(Wish::Wait as u8, Release);
    let (tell, there) = channel();
    let lives = move || {
        let window = make();
        let _ = tell.send(window.is_some());
        if window.is_some() {
            // SAFETY: messages for this thread's window, with room for one.
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
    };
    std::thread::Builder::new().name("pc-waiting".into()).spawn(lives).is_ok() && there.recv() == Ok(true)
}

/// The window while `hustler prepare` has the game list its pipelines: the game shows no picture then, and without a word it looks stuck. It lies
/// over the game's window and never takes the keyboard from it. It goes when this is dropped.
pub struct Collection(());

impl Collection {
    /// Shows it. (Where no window can be made, all goes on without one.)
    pub fn open() -> Collection {
        open_with(Now { found: Some(0), ..Now::default() });
        Collection(())
    }

    /// So many pipelines are found.
    pub fn found(&self, pipelines: u64) {
        let was = now().0.found.replace(pipelines);
        if was != Some(pipelines) {
            anew();
        }
    }

    /// Whether the player closed it.
    pub fn closed(&self) -> bool {
        wish() == Wish::End
    }
}

impl Drop for Collection {
    fn drop(&mut self) {
        post(GOES);
    }
}

pub(crate) fn is_open() -> bool {
    WINDOW.load(Acquire) != 0
}

/// This part of it is done (all is one), and the rest takes so long.
pub(crate) fn at(progress: Progress, left: Option<Duration>) {
    /// (Or it would jump to and fro between two numbers.)
    const STAYS: Duration = Duration::from_secs(3);
    let mut n = now();
    let (was, since) = (n.0.clone(), n.1);
    let left = match (was.left, left) {
        (Some(before), Some(now)) => Some(before.min(now)),
        (Some(before), None) => Some(before),
        (None, now) if since.is_none_or(|s| s.elapsed() >= STAYS) => now,
        (None, now) => now,
    };
    let is = Now { part: progress.part.clamp(0.0, 0.999).max(was.part), left, step: progress.step, line: progress.line, detail: progress.detail, ..was };
    if is != was {
        *n = (is, if left == was.left { since } else { Some(Instant::now()) });
        drop(n);
        anew();
    }
}

pub(crate) fn plan(compile_ms: u64, previous: Option<[u64; 4]>) {
    set_plan(Plan::new(compile_ms, previous));
}

pub(crate) fn resume_plan(weights: [u64; 4], part: f32) {
    set_plan(Plan::resume(weights, part));
}

pub(crate) fn snapshot() -> Plan {
    Plan { weights: std::array::from_fn(|index| PLAN[index].load(Acquire)), part: f32::from_bits(PLAN_PART.load(Acquire)), measured: PLAN_MEASURED.load(Acquire) }
}

fn set_plan(plan: Plan) {
    PLAN.iter().zip(plan.weights).for_each(|(to, weight)| to.store(weight, Release));
    PLAN_PART.store(plan.part.to_bits(), Release);
    PLAN_MEASURED.store(plan.measured, Release);
}

pub(crate) fn leave_out(step: Step) {
    PLAN[step as usize].store(0, Release);
}

pub(crate) fn compile_weight(compile_ms: u64) {
    if PLAN_MEASURED.load(Acquire) {
        PLAN[Step::Compiling as usize].store(compile_ms.max(1), Release);
    }
}

pub(crate) fn part(step: Step, in_step: f32) -> f32 {
    let mut plan = snapshot();
    let next = plan.at(step, in_step).to_bits();
    f32::from_bits(PLAN_PART.fetch_max(next, AcqRel).max(next))
}

pub(crate) fn total(total: u64) {
    TOTAL.store(total, Release);
    TOTAL_KNOWN.store(true, Release);
}

pub(crate) fn total_if_empty(total: u64) {
    let _ = TOTAL.compare_exchange(0, total, AcqRel, Acquire);
}

pub(crate) fn total_value() -> u64 {
    TOTAL.load(Acquire)
}

pub(crate) fn has_total() -> bool {
    TOTAL_KNOWN.load(Acquire)
}

pub(crate) fn wish() -> Wish {
    match WISH.load(Acquire) {
        1 => Wish::GoOn,
        2 => Wish::End,
        _ => Wish::Wait,
    }
}

/// So many pipelines are finished, of all there are ([`total`]).
pub(crate) fn finished(programs: u64) {
    READY.store(programs, Release);
}

/// Nothing is compiled before play any more: what is left is the game's own loading.
pub(crate) fn begins() {
    let mut now = now();
    now.0.begins = true;
    now.0.step = Step::Loading;
    now.0.part = part(Step::Loading, 0.0);
    now.0.left = None;
    now.0.line = ready();
    now.0.detail = None;
    STARTED.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(Instant::now);
    drop(now);
    anew();
}

pub(crate) fn starting_time() -> Duration {
    STARTED.lock().unwrap_or_else(PoisonError::into_inner).map_or(Duration::ZERO, |at| at.elapsed())
}

/// The game shows its picture, or does without this window.
pub(crate) fn over() {
    {
        let mut now = now();
        now.0.step = Step::Starting;
        now.0.part = 1.0;
    }
    anew();
    post(GOES);
}

fn post(message: u32) {
    let window = WINDOW.load(Acquire);
    if window != 0 {
        // SAFETY: a message with nothing in it, for a window of ours. (If that has gone, Windows says no.)
        unsafe { PostMessageW(window as HWND, message, 0, 0) };
    }
}

fn anew() {
    if !STALE.swap(true, Release) {
        post(NEW);
    }
}

// ---- What stands in it -------------------------------------------------------------------------------------------------------------------

/// Its size, in the height of its text; how far everything is from its edges; and where one can press.
const SIZE_OF: [f32; 2] = [44.0, 19.8];
/// Without the steps and the button.
const LISTING_HEIGHT: f32 = 12.4;
const MARGIN: f32 = 2.2;
const BUTTON: [[f32; 2]; 2] = [[MARGIN, 15.6], [11.5, 2.5]];
const CLOSE: [[f32; 2]; 2] = [[SIZE_OF[0] - 3.4, 0.6], [2.8, 2.2]];

/// The height of its text on a screen that shows everything as large as it is.
const EM: f32 = 16.0;
/// A quiet blue grey: the name is what one is to read there.
const VERSION_TEXT: [u8; 3] = [0x8a, 0x94, 0xa8];

struct Text {
    code: &'static str,
    separator: &'static str,
    title: &'static str,
    why: &'static str,
    /// In place of `why` while the game lists its pipelines without a picture ([`Collection`]).
    listing: &'static str,
    found: &'static str,
    checking: &'static str,
    checking_count: &'static str,
    compiling: &'static str,
    compiling_all: &'static str,
    loading: &'static str,
    starting: &'static str,
    play: &'static str,
    later: &'static str,
    ready: &'static str,
    opening: &'static str,
    compiling_new: &'static str,
    minute: &'static str,
    minutes: &'static str,
    less: &'static str,
    about: &'static str,
}

// Loading-window strings stay here because the game can start without the launcher.
const TEXTS: &[Text] = &[
    Text {
        code: "en",
        separator: ",",
        title: "Preparing shaders",
        why: "This can take time after an update or a new graphics driver.",
        listing: "The game opens without a picture for about a minute to list the shaders and closes by itself.",
        found: "{0} shader pipelines found",
        checking: "Checking",
        checking_count: "Checking {0} shader pipelines",
        compiling: "Compiling",
        compiling_all: "Compiling shader pipelines: {0} of {1}",
        loading: "Loading from disk",
        starting: "Starting",
        play: "Play now",
        later: "The remaining shaders load when they are needed.",
        ready: "{0} of {1} shader pipelines ready",
        opening: "Loading the opening scene: {0} of {1}",
        compiling_new: "Compiling new shader pipelines: {0} of {1} ({2} already ready)",
        minute: "minute",
        minutes: "minutes",
        less: "less than a minute left",
        about: "about {0} {1} left",
    },
    Text {
        code: "ar",
        separator: "٬",
        title: "جارٍ تجهيز المظللات",
        why: "قد يستغرق هذا وقتًا بعد تحديث أو تثبيت برنامج تشغيل رسومات جديد.",
        listing: "تفتح اللعبة بلا صورة لمدة دقيقة تقريبًا لحصر المظللات، ثم تُغلق تلقائيًا.",
        found: "تم العثور على {0} من مسارات رسم المظللات",
        checking: "جارٍ الفحص",
        checking_count: "فحص {0} من مسارات رسم المظللات",
        compiling: "جارٍ التجميع",
        compiling_all: "تجميع مسارات رسم المظللات: {0} من {1}",
        loading: "التحميل من القرص",
        starting: "البدء",
        play: "العب الآن",
        later: "سيتم تحميل المظللات المتبقية عند الحاجة إليها.",
        ready: "{0} من {1} من مسارات رسم المظللات جاهزة",
        opening: "تحميل المشهد الافتتاحي: {0} من {1}",
        compiling_new: "تجميع مسارات رسم جديدة للمظللات: {0} من {1} ({2} جاهزة مسبقًا)",
        minute: "دقيقة",
        minutes: "دقائق",
        less: "أقل من دقيقة متبقية",
        about: "حوالي {0} {1} متبقية",
    },
    Text {
        code: "de",
        separator: ".",
        title: "Shader werden vorbereitet",
        why: "Nach einem Update oder einem neuen Grafiktreiber kann das dauern.",
        listing: "Das Spiel öffnet sich für etwa eine Minute ohne Bild, um die Shader zu erfassen, und schließt sich von selbst.",
        found: "{0} Shader-Pipelines gefunden",
        checking: "Prüfen",
        checking_count: "{0} Shader-Pipelines werden geprüft",
        compiling: "Kompilieren",
        compiling_all: "Shader-Pipelines werden kompiliert: {0} von {1}",
        loading: "Vom Datenträger laden",
        starting: "Starten",
        play: "Jetzt spielen",
        later: "Die übrigen Shader werden bei Bedarf geladen.",
        ready: "{0} von {1} Shader-Pipelines bereit",
        opening: "Startszene laden: {0} von {1}",
        compiling_new: "Neue Shader-Pipelines werden kompiliert: {0} von {1} ({2} bereits fertig)",
        minute: "Minute",
        minutes: "Minuten",
        less: "weniger als eine Minute",
        about: "etwa {0} {1} verbleibend",
    },
    Text {
        code: "es",
        separator: ".",
        title: "Preparando shaders",
        why: "Esto puede tardar tras una actualización o un nuevo controlador gráfico.",
        listing: "El juego se abre sin imagen durante cerca de un minuto para listar los shaders y se cierra solo.",
        found: "{0} pipelines de shaders encontrados",
        checking: "Comprobando",
        checking_count: "Comprobando {0} pipelines de shaders",
        compiling: "Compilando",
        compiling_all: "Compilando pipelines de shaders: {0} de {1}",
        loading: "Cargando del disco",
        starting: "Iniciando",
        play: "Jugar ahora",
        later: "Los demás shaders se cargarán cuando se necesiten.",
        ready: "{0} de {1} pipelines de shaders listos",
        opening: "Cargando la escena inicial: {0} de {1}",
        compiling_new: "Compilando nuevos pipelines de shaders: {0} de {1} ({2} ya listos)",
        minute: "minuto",
        minutes: "minutos",
        less: "queda menos de un minuto",
        about: "quedan unos {0} {1}",
    },
    Text {
        code: "fr",
        separator: "\u{202f}",
        title: "Préparation des shaders",
        why: "Cela peut prendre du temps après une mise à jour ou un nouveau pilote graphique.",
        listing: "Le jeu s’ouvre sans image pendant environ une minute pour recenser les shaders, puis se ferme tout seul.",
        found: "{0} pipelines de shaders trouvés",
        checking: "Vérification",
        checking_count: "Vérification de {0} pipelines de shaders",
        compiling: "Compilation",
        compiling_all: "Compilation des pipelines de shaders : {0} sur {1}",
        loading: "Chargement depuis le disque",
        starting: "Démarrage",
        play: "Jouer maintenant",
        later: "Les autres shaders seront chargés au besoin.",
        ready: "{0} pipelines de shaders prêts sur {1}",
        opening: "Chargement de la scène d’ouverture : {0} sur {1}",
        compiling_new: "Compilation des nouveaux pipelines de shaders : {0} sur {1} ({2} déjà prêts)",
        minute: "minute",
        minutes: "minutes",
        less: "moins d’une minute restante",
        about: "environ {0} {1} restantes",
    },
    Text {
        code: "it",
        separator: ".",
        title: "Preparazione shader",
        why: "Può servire tempo dopo un aggiornamento o un nuovo driver grafico.",
        listing: "Il gioco si apre senza immagine per circa un minuto per elencare gli shader e si chiude da solo.",
        found: "{0} pipeline di shader trovate",
        checking: "Controllo",
        checking_count: "Controllo di {0} pipeline di shader",
        compiling: "Compilazione",
        compiling_all: "Compilazione delle pipeline di shader: {0} di {1}",
        loading: "Caricamento dal disco",
        starting: "Avvio",
        play: "Gioca ora",
        later: "Gli altri shader verranno caricati quando servono.",
        ready: "{0} di {1} pipeline di shader pronte",
        opening: "Caricamento della scena iniziale: {0} di {1}",
        compiling_new: "Compilazione delle nuove pipeline di shader: {0} di {1} ({2} già pronte)",
        minute: "minuto",
        minutes: "minuti",
        less: "meno di un minuto",
        about: "circa {0} {1} rimanenti",
    },
    Text {
        code: "ja",
        separator: ",",
        title: "シェーダーを準備中",
        why: "更新後や新しいグラフィックスドライバーの導入後は時間がかかることがあります。",
        listing: "シェーダーを一覧にするため、ゲームが約 1 分間、映像なしで開き、自動的に閉じます。",
        found: "{0} 個のシェーダーパイプラインを検出",
        checking: "確認",
        checking_count: "{0} 個のシェーダーパイプラインを確認中",
        compiling: "コンパイル",
        compiling_all: "シェーダーパイプラインをコンパイル中: {1} 個中 {0} 個",
        loading: "ディスクから読み込み",
        starting: "開始",
        play: "今すぐプレイ",
        later: "残りのシェーダーは必要になったときに読み込みます。",
        ready: "{1} 個中 {0} 個のシェーダーパイプラインを準備済み",
        opening: "オープニングシーンを読み込み中: {1} 個中 {0} 個",
        compiling_new: "新しいシェーダーパイプラインをコンパイル中: {1} 個中 {0} 個 ({2} 個は準備済み)",
        minute: "分",
        minutes: "分",
        less: "1 分未満",
        about: "残り約 {0} {1}",
    },
    Text {
        code: "ko",
        separator: ",",
        title: "셰이더 준비 중",
        why: "업데이트 후 또는 새 그래픽 드라이버를 설치한 뒤에는 시간이 걸릴 수 있습니다.",
        listing: "셰이더 목록을 만들기 위해 게임이 약 1분 동안 화면 없이 열렸다가 저절로 닫힙니다.",
        found: "셰이더 파이프라인 {0}개 찾음",
        checking: "확인",
        checking_count: "셰이더 파이프라인 {0}개 확인 중",
        compiling: "컴파일",
        compiling_all: "셰이더 파이프라인 컴파일 중: {1}개 중 {0}개",
        loading: "디스크에서 불러오기",
        starting: "시작",
        play: "지금 플레이",
        later: "나머지 셰이더는 필요할 때 불러옵니다.",
        ready: "셰이더 파이프라인 {1}개 중 {0}개 준비됨",
        opening: "시작 장면 불러오는 중: {1}개 중 {0}개",
        compiling_new: "새 셰이더 파이프라인 컴파일 중: {1}개 중 {0}개 ({2}개 준비됨)",
        minute: "분",
        minutes: "분",
        less: "1분 미만 남음",
        about: "약 {0}{1} 남음",
    },
    Text {
        code: "pl",
        separator: "\u{a0}",
        title: "Przygotowywanie shaderów",
        why: "Po aktualizacji lub zmianie sterownika grafiki może to chwilę potrwać.",
        listing: "Gra otworzy się bez obrazu na około minutę, aby spisać shadery, i sama się zamknie.",
        found: "Znalezione potoki shaderów: {0}",
        checking: "Sprawdzanie",
        checking_count: "Sprawdzanie potoków shaderów: {0}",
        compiling: "Kompilowanie",
        compiling_all: "Kompilowanie potoków shaderów: {0} z {1}",
        loading: "Wczytywanie z dysku",
        starting: "Uruchamianie",
        play: "Graj teraz",
        later: "Pozostałe shadery zostaną wczytane w razie potrzeby.",
        ready: "Gotowe potoki shaderów: {0} z {1}",
        opening: "Wczytywanie sceny początkowej: {0} z {1}",
        compiling_new: "Kompilowanie nowych potoków shaderów: {0} z {1} (już gotowe: {2})",
        minute: "minuta",
        minutes: "minut",
        less: "mniej niż minuta",
        about: "około {0} {1} do końca",
    },
    Text {
        code: "pt-BR",
        separator: ".",
        title: "Preparando shaders",
        why: "Isso pode levar um tempo após uma atualização ou um novo driver gráfico.",
        listing: "O jogo abre sem imagem por cerca de um minuto para listar os shaders e fecha sozinho.",
        found: "{0} pipelines de shaders encontrados",
        checking: "Verificando",
        checking_count: "Verificando {0} pipelines de shaders",
        compiling: "Compilando",
        compiling_all: "Compilando pipelines de shaders: {0} de {1}",
        loading: "Carregando do disco",
        starting: "Iniciando",
        play: "Jogar agora",
        later: "Os demais shaders serão carregados quando forem necessários.",
        ready: "{0} de {1} pipelines de shaders prontos",
        opening: "Carregando a cena de abertura: {0} de {1}",
        compiling_new: "Compilando novos pipelines de shaders: {0} de {1} ({2} já prontos)",
        minute: "minuto",
        minutes: "minutos",
        less: "menos de um minuto restante",
        about: "cerca de {0} {1} restantes",
    },
    Text {
        code: "ru",
        separator: "\u{a0}",
        title: "Подготовка шейдеров",
        why: "Это может занять время после обновления или установки нового графического драйвера.",
        listing: "Игра откроется без изображения примерно на минуту, чтобы составить список шейдеров, и закроется сама.",
        found: "Найдено конвейеров шейдеров: {0}",
        checking: "Проверка",
        checking_count: "Проверка конвейеров шейдеров: {0}",
        compiling: "Компиляция",
        compiling_all: "Компиляция конвейеров шейдеров: {0} из {1}",
        loading: "Загрузка с диска",
        starting: "Запуск",
        play: "Играть сейчас",
        later: "Остальные шейдеры загрузятся по мере необходимости.",
        ready: "Готово конвейеров шейдеров: {0} из {1}",
        opening: "Загрузка начальной сцены: {0} из {1}",
        compiling_new: "Компиляция новых конвейеров шейдеров: {0} из {1} (уже готово: {2})",
        minute: "минута",
        minutes: "минут",
        less: "осталась меньше минуты",
        about: "осталось около {0} {1}",
    },
    Text {
        code: "tr",
        separator: ".",
        title: "Shader'lar hazırlanıyor",
        why: "Bir güncellemeden veya yeni grafik sürücüsünden sonra bu işlem zaman alabilir.",
        listing: "Oyun, shader'ları listelemek için yaklaşık bir dakika görüntüsüz açılır ve kendiliğinden kapanır.",
        found: "{0} shader işlem hattı bulundu",
        checking: "Denetleniyor",
        checking_count: "{0} shader işlem hattı denetleniyor",
        compiling: "Derleniyor",
        compiling_all: "Shader işlem hatları derleniyor: {0} / {1}",
        loading: "Diskten yükleniyor",
        starting: "Başlatılıyor",
        play: "Şimdi oyna",
        later: "Diğer shader'lar gerektiğinde yüklenir.",
        ready: "{1} shader işlem hattından {0} tanesi hazır",
        opening: "Açılış sahnesi yükleniyor: {0} / {1}",
        compiling_new: "Yeni shader işlem hatları derleniyor: {0} / {1} ({2} hazır)",
        minute: "dakika",
        minutes: "dakika",
        less: "bir dakikadan az kaldı",
        about: "yaklaşık {0} {1} kaldı",
    },
    Text {
        code: "vi",
        separator: ".",
        title: "Đang chuẩn bị shader",
        why: "Việc này có thể mất thời gian sau khi cập nhật hoặc cài trình điều khiển đồ họa mới.",
        listing: "Trò chơi mở không có hình trong khoảng một phút để liệt kê các shader rồi tự đóng.",
        found: "Đã tìm thấy {0} pipeline shader",
        checking: "Đang kiểm tra",
        checking_count: "Đang kiểm tra {0} pipeline shader",
        compiling: "Đang biên dịch",
        compiling_all: "Đang biên dịch pipeline shader: {0}/{1}",
        loading: "Đang tải từ đĩa",
        starting: "Đang khởi chạy",
        play: "Chơi ngay",
        later: "Các shader còn lại sẽ được tải khi cần.",
        ready: "Đã sẵn sàng {0}/{1} pipeline shader",
        opening: "Đang tải cảnh mở đầu: {0}/{1}",
        compiling_new: "Đang biên dịch pipeline shader mới: {0}/{1} ({2} đã sẵn sàng)",
        minute: "phút",
        minutes: "phút",
        less: "còn dưới một phút",
        about: "còn khoảng {0} {1}",
    },
    Text {
        code: "zh-CN",
        separator: ",",
        title: "正在准备着色器",
        why: "更新后或安装新显卡驱动后，此过程可能需要一些时间。",
        listing: "游戏会在没有画面的情况下打开约一分钟，以列出着色器，然后自动关闭。",
        found: "已找到 {0} 个着色器管线",
        checking: "正在检查",
        checking_count: "正在检查 {0} 个着色器管线",
        compiling: "正在编译",
        compiling_all: "正在编译着色器管线：{1} 个中有 {0} 个",
        loading: "正在从磁盘加载",
        starting: "正在启动",
        play: "立即游玩",
        later: "其余着色器会在需要时加载。",
        ready: "{1} 个着色器管线中有 {0} 个已就绪",
        opening: "正在加载开场场景：{1} 个中有 {0} 个",
        compiling_new: "正在编译新的着色器管线：{1} 个中有 {0} 个（{2} 个已就绪）",
        minute: "分钟",
        minutes: "分钟",
        less: "剩余不到一分钟",
        about: "约剩余 {0} {1}",
    },
    Text {
        code: "zh-TW",
        separator: ",",
        title: "正在準備著色器",
        why: "更新後或安裝新的顯示卡驅動程式後，這可能需要一些時間。",
        listing: "遊戲會在沒有畫面的情況下開啟約一分鐘，以列出著色器，然後自動關閉。",
        found: "已找到 {0} 個著色器管線",
        checking: "正在檢查",
        checking_count: "正在檢查 {0} 個著色器管線",
        compiling: "正在編譯",
        compiling_all: "正在編譯著色器管線：{1} 個中有 {0} 個",
        loading: "正在從磁碟載入",
        starting: "正在啟動",
        play: "立即遊玩",
        later: "其餘著色器會在需要時載入。",
        ready: "{1} 個著色器管線中有 {0} 個已就緒",
        opening: "正在載入開場場景：{1} 個中有 {0} 個",
        compiling_new: "正在編譯新的著色器管線：{1} 個中有 {0} 個（{2} 個已就緒）",
        minute: "分鐘",
        minutes: "分鐘",
        less: "剩餘不到一分鐘",
        about: "約剩餘 {0} {1}",
    },
];

fn text() -> &'static Text {
    fn locale() -> String {
        let supplied = std::env::var("LARP_GAME_LANGUAGE").ok().filter(|language| !language.eq_ignore_ascii_case("auto"));
        let Some(language) = supplied else {
            let mut locale = [0u16; 85];
            // SAFETY: room is the size required by GetUserDefaultLocaleName.
            let used = unsafe { windows_sys::Win32::Globalization::GetUserDefaultLocaleName(locale.as_mut_ptr(), locale.len() as i32) };
            return if used > 1 { String::from_utf16_lossy(&locale[..used as usize - 1]) } else { "en".into() };
        };
        language
    }
    let locale = locale().replace('_', "-").to_ascii_lowercase();
    let code = if locale.starts_with("zh-") && (locale.contains("hant") || locale.starts_with("zh-tw") || locale.starts_with("zh-hk")) {
        "zh-TW"
    } else if locale.starts_with("zh") {
        "zh-CN"
    } else if locale.starts_with("pt") {
        "pt-BR"
    } else {
        locale.split('-').next().unwrap_or("en")
    };
    let wanted = TEXTS.iter().position(|text| text.code.eq_ignore_ascii_case(code)).unwrap_or(0);
    let supported = FONT_SUPPORT.get_or_init(|| {
        TEXTS
            .iter()
            .map(|copy| {
                let fields = [copy.title, copy.why, copy.listing, copy.found, copy.checking, copy.checking_count, copy.compiling, copy.compiling_all, copy.loading, copy.starting, copy.play, copy.later, copy.ready, copy.opening, copy.compiling_new, copy.minute, copy.minutes, copy.less, copy.about, copy.separator];
                super::paint::has_glyphs(&fields)
            })
            .collect()
    });
    if supported[wanted] { &TEXTS[wanted] } else { &TEXTS[0] }
}

static FONT_SUPPORT: OnceLock<Vec<bool>> = OnceLock::new();

#[cfg(test)]
fn languages_without_glyphs() -> Vec<&'static str> {
    let _ = text();
    FONT_SUPPORT.get().unwrap().iter().zip(TEXTS).filter_map(|(supported, copy)| (!supported).then_some(copy.code)).collect()
}

fn number(value: u64, copy: &Text) -> String {
    let digits = value.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push_str(copy.separator);
        }
        grouped.push(digit);
    }
    grouped
}

fn fill(template: &str, values: &[String]) -> String {
    values.iter().enumerate().fold(template.to_owned(), |line, (index, value)| line.replace(&format!("{{{index}}}"), value))
}

pub(crate) fn checking(total: u64) -> String {
    let copy = text();
    fill(copy.checking_count, &[number(total, copy)])
}

pub(crate) fn compiling(done: u64, total: u64, already: u64) -> String {
    let copy = text();
    if already > 0 { fill(copy.compiling_new, &[number(done, copy), number(total, copy), number(already, copy)]) } else { fill(copy.compiling_all, &[number(done, copy), number(total, copy)]) }
}

pub(crate) fn ready() -> String {
    ready_of(READY.load(Acquire), TOTAL.load(Acquire))
}

fn ready_of(done: u64, total: u64) -> String {
    let copy = text();
    fill(copy.ready, &[number(done.min(total), copy), number(total, copy)])
}

pub(crate) fn opening(done: u64, total: u64) -> String {
    let copy = text();
    fill(copy.opening, &[number(done, copy), number(total, copy)])
}

fn how_long(left: Option<Duration>) -> Option<String> {
    how_long_in(left, text())
}

fn how_long_in(left: Option<Duration>, copy: &Text) -> Option<String> {
    match left.map(|l| l.as_secs()) {
        None => None,
        Some(0..60) => Some(copy.less.into()),
        Some(seconds) => {
            let minutes = seconds.div_ceil(60);
            Some(fill(copy.about, &[number(minutes, copy), if minutes == 1 { copy.minute } else { copy.minutes }.into()]))
        }
    }
}

/// How much of the bar is painted, in whole percent: all of it only at the end.
fn percent(part: f32) -> u32 {
    let whole = (part.clamp(0.0, 1.0) * 100.0 + 0.001) as u32;
    if part < 1.0 { whole.min(99) } else { 100 }
}

fn percent_in(part: f32, copy: &Text) -> String {
    let n = percent(part);
    match copy.code {
        "tr" => format!("%{n}"),
        "de" | "es" | "fr" | "ru" => format!("{n}\u{a0}%"),
        _ => format!("{n}%"),
    }
}

fn page(now: &Now, over: Spot) -> Page {
    page_for(now, over, text())
}

fn page_for(now: &Now, over: Spot, copy: &Text) -> Page {
    const ROOM: f32 = SIZE_OF[0] - 2.0 * MARGIN;
    let mut page = Page::wide(SIZE_OF[0]);
    page.more(if now.found.is_some() { LISTING_HEIGHT } else { SIZE_OF[1] });
    // (A window of its own, over whatever there is.)
    page.covers = 1.0;
    page.head([MARGIN, 0.9], [ROOM / 2.0, 1.7], VERSION_TEXT);
    let mark = How::of(if over == Spot::Close { TEXT } else { QUIET }).em(1.4).at(Side::Middle);
    page.words(CLOSE[0], CLOSE[1], "\u{d7}", mark);
    // What it does and why stand in the middle between the head and the bar, however many lines they take.
    const HEAD: f32 = 2.6;
    const BAR: f32 = 8.8;
    let explains = How::of(QUIET).wrap();
    let what = if now.found.is_some() { copy.listing } else { copy.why };
    let lines = needs(what, &explains, ROOM)[1];
    // (From the top of the title's capitals to the foot of the last line; both have some room of their own.)
    let free = (BAR - HEAD - (1.7 + lines)) / 2.0;
    let title = HEAD + free.max(0.0) - 0.6;
    page.words([MARGIN, title], [ROOM, 2.4], copy.title, How::of(TEXT).em(1.6).bold());
    page.words([MARGIN, title + 2.6], [ROOM, 2.9], what, explains);
    let part = now.part;
    page.fill([MARGIN, BAR], [ROOM, 0.5], LINE);
    if let Some(found) = now.found {
        // (A piece that goes from end to end: there is no share to show.)
        const PIECE: f32 = ROOM / 5.0;
        page.fill([MARGIN + (ROOM - PIECE) * part.clamp(0.0, 1.0), BAR], [PIECE, 0.5], ACCENT);
        page.words([MARGIN, 9.8], [ROOM, 1.5], &fill(copy.found, &[number(found, copy)]), How::of(TEXT).at(Side::Middle));
        return page;
    }
    if part > 0.0 {
        page.fill([MARGIN, BAR], [ROOM * part, 0.5], ACCENT);
    }
    let steps = [copy.checking, copy.compiling, copy.loading, copy.starting];
    page.words([MARGIN, 9.6], [ROOM, 1.5], percent_in(part, copy), How::of(TEXT).em(1.05).bold().at(Side::Middle));
    page.words([MARGIN, 11.1], [ROOM, 1.3], &now.line, How::of(TEXT).em(0.85).at(Side::Middle));
    let eta = how_long_in(now.left, copy);
    if let Some(detail) = now.detail.as_ref().or(eta.as_ref()) {
        page.words([MARGIN, 12.4], [ROOM, 1.2], detail, How::of(QUIET).em(0.8).at(Side::Middle));
    }
    // (Each step gets room by the length of its name.)
    let long = |step: &str| step.chars().count() as f32 + 4.0;
    let (all, mut x) = (steps.iter().map(|step| long(step)).sum::<f32>(), MARGIN);
    for (index, step) in steps.into_iter().enumerate() {
        let wide = ROOM * long(step) / all;
        let how = if index == now.step as usize { How::of(ACCENT).bold() } else { How::of(QUIET) };
        page.words([x, 13.8], [wide, 1.1], step, how.em(0.7).at(Side::Middle));
        x += wide;
    }
    if now.begins {
        return page;
    }
    page.fill(BUTTON[0], BUTTON[1], if over == Spot::Button { ACCENT } else { EDGE });
    let [[x, y], [w, h]] = BUTTON;
    if over != Spot::Button {
        page.fill([x + 0.07, y + 0.07], [w - 0.14, h - 0.14], CHOSEN);
    }
    page.words([x, y], [w, h], copy.play, How::of(if over == Spot::Button { ON_ACCENT } else { TEXT }).bold().at(Side::Middle));
    page.words([x + w + 1.2, y - 0.1], [ROOM - w - 1.2, h + 0.3], copy.later, How::of(QUIET).em(0.85).wrap());
    page
}

/// What of it a place in the window belongs to. `bare`: there is no button.
fn spot(at: [f32; 2], em: f32, bare: bool) -> Spot {
    let on = |[[x, y], [w, h]]: [[f32; 2]; 2]| at[0] >= x * em && at[0] < (x + w) * em && at[1] >= y * em && at[1] < (y + h) * em;
    if on(CLOSE) {
        Spot::Close
    } else if on(BUTTON) && !bare {
        Spot::Button
    } else {
        Spot::None
    }
}

// ---- The window --------------------------------------------------------------------------------------------------------------------------

fn em(window: HWND) -> f32 {
    // SAFETY: a plain question.
    EM * unsafe { GetDpiForWindow(window) }.max(96) as f32 / 96.0
}

/// How often the bar moves while there is no share to show, and how long it takes from one end to the other.
const MOVES: Duration = Duration::from_millis(66);
const ACROSS: Duration = Duration::from_millis(1800);

/// Where the moving piece stands after so long: to the end and back.
fn sways(since: Duration) -> f32 {
    let at = since.as_secs_f32() / ACROSS.as_secs_f32() % 2.0;
    if at > 1.0 { 2.0 - at } else { at }
}

fn make() -> Option<HWND> {
    let lists = now().0.found.is_some();
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (class, name) = (wide("hustler-waiting"), wide(larp_core::release::VERSION));
    // SAFETY: plain creations, with texts that have an end; the window belongs to this thread.
    unsafe {
        if lists {
            // (The preparing program does not say so of itself, and Windows would blow the picture up.)
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let module = GetModuleHandleW(null());
        let of = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: module,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        // (It may be there from the last time.)
        RegisterClassExW(&of);
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut screen: MONITORINFO = std::mem::zeroed();
        screen.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut screen);
        let r = screen.rcWork;
        let over_the_game = if lists { WS_EX_TOPMOST | WS_EX_NOACTIVATE } else { 0 };
        let (more, style) = (WS_EX_LAYERED | WS_EX_APPWINDOW | over_the_game, WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX);
        // (How large everything is shown is the screen's: the window is there first, and then as large as that makes it.)
        let window = CreateWindowExW(more, class.as_ptr(), name.as_ptr(), style, r.left, r.top, 1, 1, null_mut(), null_mut(), module, null());
        if window.is_null() {
            return None;
        }
        let size = [SIZE_OF[0], if lists { LISTING_HEIGHT } else { SIZE_OF[1] }].map(|n| (n * em(window)).ceil() as i32);
        let at = [(r.left + r.right - size[0]) / 2, (r.top + r.bottom - size[1]) / 2];
        SetWindowPos(window, null_mut(), at[0], at[1], 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        WINDOW.store(window as isize, Release);
        crate::system::window::set_vice_icon(window);
        show(window);
        if lists {
            // The game is to come to the front as it does without this window.
            SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            SetTimer(window, 1, MOVES.as_millis() as u32, None);
            return Some(window);
        }
        ShowWindow(window, SW_SHOW);
        SetForegroundWindow(window);
        Some(window)
    }
}

/// Paints it, and makes it as large as that is.
fn show(window: HWND) {
    STALE.store(false, Release);
    let mut is = now().0.clone();
    if is.found.is_some() {
        static SINCE: OnceLock<Instant> = OnceLock::new();
        is.part = sways(SINCE.get_or_init(Instant::now).elapsed());
    }
    let over = [Spot::None, Spot::Button, Spot::Close][usize::from(OVER.load(Acquire).min(2))];
    let painted = paint(&page(&is, over), em(window));
    let there = painted.and_then(|(size, texels)| {
        let mut canvas = Canvas::new(size.map(|n| n as usize))?;
        canvas.texels().copy_from_slice(&texels);
        Ok((size, canvas))
    });
    let Ok((size, canvas)) = there else { return };
    let size = SIZE { cx: size[0] as i32, cy: size[1] as i32 };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    // SAFETY: a window of this thread and a picture as large as is said.
    unsafe { UpdateLayeredWindow(window, null_mut(), null(), &size, canvas.dc(), &POINT { x: 0, y: 0 }, 0, &blend, ULW_ALPHA) };
}

/// The pointer is over something else.
fn over_is(window: HWND, spot: Spot) {
    if OVER.swap(spot as u8, Release) != spot as u8 {
        show(window);
    }
}

fn wants(what: Wish) {
    WISH.store(what as u8, Release);
}

/// Whether it has no button.
fn bare() -> bool {
    let now = now();
    now.0.begins || now.0.found.is_some()
}

extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    const STILL_DOWN: isize = 1 << 30;
    let place = |lparam: LPARAM| POINT { x: i32::from(lparam as i16), y: i32::from((lparam >> 16) as i16) };
    let on = |at: POINT| spot([at.x as f32, at.y as f32], em(window), bare());
    match message {
        NEW | WM_TIMER => show(window),
        // SAFETY: this thread's window.
        GOES => _ = unsafe { DestroyWindow(window) },
        WM_DESTROY => {
            WINDOW.store(0, Release);
            // SAFETY: a plain call: this thread is done.
            unsafe { PostQuitMessage(0) };
        }
        WM_CLOSE => {
            wants(Wish::End);
            // (What is begun comes to its end first; nobody has to look at that.)
            // SAFETY: this thread's window.
            unsafe {
                KillTimer(window, 1);
                ShowWindow(window, SW_HIDE);
            }
        }
        // Everywhere but where one can press it is held like by its title.
        WM_NCHITTEST => {
            let mut at = place(lparam);
            // SAFETY: a plain conversion.
            unsafe { ScreenToClient(window, &mut at) };
            return if on(at) == Spot::None { HTCAPTION } else { HTCLIENT } as LRESULT;
        }
        WM_MOUSEMOVE => {
            let mut leaves = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
            // SAFETY: a plain request.
            unsafe { TrackMouseEvent(&mut leaves) };
            over_is(window, on(place(lparam)));
        }
        WM_MOUSELEAVE => over_is(window, Spot::None),
        WM_LBUTTONDOWN => DOWN.store(on(place(lparam)) as u8, Release),
        WM_LBUTTONUP => {
            let was = DOWN.swap(Spot::None as u8, Release);
            match on(place(lparam)) {
                Spot::Button if was == Spot::Button as u8 => wants(Wish::GoOn),
                // SAFETY: a message for this thread's window.
                Spot::Close if was == Spot::Close as u8 => _ = unsafe { PostMessageW(window, WM_CLOSE, 0, 0) },
                _ => {}
            }
        }
        WM_KEYDOWN if lparam & STILL_DOWN == 0 && [VK_RETURN, VK_SPACE].contains(&(wparam as u16)) && !bare() => wants(Wish::GoOn),
        WM_DPICHANGED if lparam != 0 => {
            // SAFETY: Windows sends the place it proposes along.
            let r = unsafe { *(lparam as *const RECT) };
            // SAFETY: this thread's window.
            unsafe { SetWindowPos(window, null_mut(), r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
            show(window);
        }
        // SAFETY: as Windows gave them.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// There is one window at a time.
    static ALONE: Mutex<()> = Mutex::new(());

    #[test]
    fn vice_look_tests_waiting_panel_uses_current_identity() {
        assert_eq!(super::super::page::GROUND, [0x0b, 0x07, 0x14]);
        assert_eq!(ACCENT, [0xff, 0x4d, 0x8d]);
        assert_eq!(ON_ACCENT, [0x16, 0x05, 0x10]);
        let page = page(&Now::default(), Spot::None);
        assert!([larp_core::release::NAME, larp_core::release::VERSION].iter().all(|part| page.text().contains(part)));
        assert!(!page.text().iter().any(|line| {
            let line = line.to_ascii_lowercase();
            ["vodka", "hustler", "larp", "vodka.build"].iter().any(|old| line.contains(*old))
        }));
    }

    #[test]
    fn it_says_how_far_it_is_and_how_long_it_takes() {
        let is = Now { part: 0.439, left: Some(Duration::from_secs(341)), line: "Compiling shader pipelines: 23,054 of 116,208".into(), ..Now::default() };
        let text = page(&is, Spot::None).text().join("|");
        for part in ["Compiling shader pipelines: 23,054 of 116,208", "about 6 minutes left", "Play now"] {
            assert!(text.contains(part), "{part}: {text}");
        }
        let long = |s| how_long(Some(Duration::from_secs(s))).unwrap();
        assert_eq!([long(59), long(60), long(61)], ["less than a minute left", "about 1 minute left", "about 2 minutes left"]);
        let text = page(&Now { begins: true, line: ready_of(u64::MAX, 116_208), ..is }, Spot::None).text().join("|");
        assert!(text.contains("116,208 of 116,208 shader pipelines ready") && !text.contains("Play now"), "{text}");
    }

    #[test]
    fn the_four_progress_lines_use_real_counts_and_leave_out_programs() {
        assert_eq!(ready_of(u64::MAX, 116_208), "116,208 of 116,208 shader pipelines ready");
        assert_eq!(ready_of(23_054, 116_208), "23,054 of 116,208 shader pipelines ready", "somebody did not wait");
        assert_eq!(opening(4_120, 6_887), "Loading the opening scene: 4,120 of 6,887");
        assert_eq!(compiling(23_054, 116_208, 0), "Compiling shader pipelines: 23,054 of 116,208");
        assert_eq!(compiling(312, 1_940, 114_268), "Compiling new shader pipelines: 312 of 1,940 (114,268 already ready)");
        assert_eq!(checking(116_208), "Checking 116,208 shader pipelines");
        assert_eq!(number(116_198, TEXTS.iter().find(|copy| copy.code == "en").unwrap()), "116,198");
    }

    #[test]
    fn every_loading_window_translation_has_all_strings_and_uses_its_separator() {
        let fields = |copy: &Text| [copy.title, copy.why, copy.listing, copy.found, copy.checking, copy.checking_count, copy.compiling, copy.compiling_all, copy.loading, copy.starting, copy.play, copy.later, copy.ready, copy.opening, copy.compiling_new, copy.minute, copy.minutes, copy.less, copy.about];
        assert_eq!(TEXTS.len(), 15);
        assert_eq!(TEXTS.iter().map(|copy| copy.code).collect::<Vec<_>>(), ["en", "ar", "de", "es", "fr", "it", "ja", "ko", "pl", "pt-BR", "ru", "tr", "vi", "zh-CN", "zh-TW"]);
        for copy in TEXTS {
            assert!(fields(copy).iter().all(|text| !text.trim().is_empty()), "{}", copy.code);
        }
        assert_eq!(number(116_208, TEXTS.iter().find(|copy| copy.code == "en").unwrap()), "116,208");
        assert_eq!(number(116_208, TEXTS.iter().find(|copy| copy.code == "de").unwrap()), "116.208");
        assert_eq!(number(116_208, TEXTS.iter().find(|copy| copy.code == "fr").unwrap()), "116\u{202f}208");
        assert!(TEXTS.iter().all(|copy| !["we", "us", "our"].iter().any(|word| copy.why.to_ascii_lowercase().split_whitespace().any(|part| part == *word))));
        eprintln!("loading panel languages falling back to English for missing glyphs: {:?}", languages_without_glyphs());
    }

    #[test]
    fn loading_bar_cases_fit_at_four_window_sizes_and_long_translation() {
        let directory = std::env::var("HUSTLER_TEST_PICTURES_DIR").map(std::path::PathBuf::from).unwrap_or_else(|_| {
            let crossbuild = std::path::Path::new("/cache/one-loading-bar");
            if crossbuild.parent().is_some_and(|parent| parent.is_dir()) { crossbuild.to_path_buf() } else { std::env::temp_dir().join("hustler-one-loading-bar") }
        });
        let directory = directory.as_path();
        std::fs::create_dir_all(directory).unwrap();
        std::fs::write(directory.join("font-fallbacks.txt"), languages_without_glyphs().join("\n")).unwrap();
        for code in ["pt-BR", "ru"] {
            let copy = TEXTS.iter().find(|copy| copy.code == code).unwrap();
            let line = |of: &str, numbers: &[u64]| fill(of, &numbers.iter().map(|n| number(*n, copy)).collect::<Vec<_>>());
            // (The bar stands where the real sums put it.)
            let first = |step, done| Plan::new(0, None).at(step, done);
            let mut warm = Plan::new(0, None);
            warm.leave_out(Step::Checking);
            warm.leave_out(Step::Compiling);
            let cases = [
                ("checking", Now { part: first(Step::Checking, 0.6), line: line(copy.checking_count, &[116_208]), ..Now::default() }),
                (
                    "first",
                    Now {
                        part: first(Step::Compiling, 23_054.0 / 116_208.0),
                        left: Some(Duration::from_secs(341)),
                        step: Step::Compiling,
                        line: line(copy.compiling_all, &[23_054, 116_208]),
                        ..Now::default()
                    },
                ),
                (
                    "partial",
                    Now {
                        part: first(Step::Compiling, 312.0 / 1_940.0),
                        left: Some(Duration::from_secs(41)),
                        step: Step::Compiling,
                        line: line(copy.compiling_new, &[312, 1_940, 114_268]),
                        ..Now::default()
                    },
                ),
                // The start behind the one that compiled: all is ready, and the bar goes on from there.
                (
                    "restart",
                    Now {
                        begins: true,
                        part: Plan::resume([15, 65, 15, 5], 0.8).at(Step::Loading, 700.0 / 6_887.0),
                        step: Step::Loading,
                        line: line(copy.ready, &[116_208, 116_208]),
                        detail: Some(line(copy.opening, &[700, 6_887])),
                        ..Now::default()
                    },
                ),
                (
                    "warm",
                    Now {
                        begins: true,
                        part: warm.at(Step::Loading, 4_120.0 / 6_887.0),
                        step: Step::Loading,
                        line: line(copy.ready, &[116_208, 116_208]),
                        detail: Some(line(copy.opening, &[4_120, 6_887])),
                        ..Now::default()
                    },
                ),
            ];
            for [width, height] in [[1920, 1080], [2560, 1440], [3840, 2160], [3440, 1440]] {
                let scale = height as f32 / 1080.0;
                for (name, state) in &cases {
                    let ([w, h], texels) = paint(&page_for(state, Spot::None, copy), EM * scale).unwrap();
                    let rgb: Vec<u8> = texels.iter().flat_map(|texel| [(texel >> 16) as u8, (texel >> 8) as u8, *texel as u8]).collect();
                    let path = directory.join(format!("{name}-{code}-{width}x{height}.ppm"));
                    std::fs::write(path, [format!("P6 {w} {h} 255\n").as_bytes(), &rgb].concat()).unwrap();
                }
            }
        }
        // Every language once, with the two lines that are longest.
        for copy in TEXTS {
            let numbers = [312, 1_940, 114_268].map(|n| number(n, copy));
            let state = Now { part: 0.31, step: Step::Loading, line: fill(copy.compiling_new, &numbers), detail: Some(fill(copy.opening, &numbers)), ..Now::default() };
            let ([w, h], texels) = paint(&page_for(&state, Spot::None, copy), EM).unwrap();
            let rgb: Vec<u8> = texels.iter().flat_map(|texel| [(texel >> 16) as u8, (texel >> 8) as u8, *texel as u8]).collect();
            std::fs::write(directory.join(format!("language-{}.ppm", copy.code)), [format!("P6 {w} {h} 255\n").as_bytes(), &rgb].concat()).unwrap();
            let ([w, h], texels) = paint(&page_for(&Now { found: Some(60_628), part: 0.4, ..Now::default() }, Spot::None, copy), EM).unwrap();
            let rgb: Vec<u8> = texels.iter().flat_map(|texel| [(texel >> 16) as u8, (texel >> 8) as u8, *texel as u8]).collect();
            std::fs::write(directory.join(format!("listing-{}.ppm", copy.code)), [format!("P6 {w} {h} 255\n").as_bytes(), &rgb].concat()).unwrap();
        }
    }

    #[test]
    fn version_colour_has_readable_contrast_on_the_drawn_panel() {
        let background = GROUND.map(|channel| (f32::from(channel) * 0.94 + 255.0 * 0.06).round() as u8);
        let luminance = |colour: [u8; 3]| {
            let channel = |value: u8| {
                let value = f32::from(value) / 255.0;
                if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
            };
            let [red, green, blue] = colour.map(channel);
            0.2126 * red + 0.7152 * green + 0.0722 * blue
        };
        let (light, dark) = (luminance(VERSION_TEXT), luminance(background));
        assert!(VERSION_TEXT != [255; 3] && VERSION_TEXT != ACCENT);
        assert!((light + 0.05) / (dark + 0.05) >= 4.5, "{VERSION_TEXT:?} on {background:?}");
    }

    #[test]
    fn expected_time_shares_never_backtrack_or_finish_before_starting() {
        let mut first = Plan::new(0, None);
        let checked = first.at(Step::Checking, 1.0);
        let compiling = first.at(Step::Compiling, 1.0);
        assert!((checked - 0.15).abs() < 0.001 && (compiling - 0.80).abs() < 0.001);
        assert!(first.at(Step::Compiling, 1.2) == compiling && compiling < 1.0);
        assert!(first.at(Step::Loading, 0.4) >= compiling);
        first.compile_weight(900);
        assert_eq!(first.weights[Step::Compiling as usize], 65, "a first start keeps its fixed shares");

        let mut persisted = Plan::new(500, Some([100, 1, 200, 100]));
        let before = persisted.at(Step::Checking, 1.0);
        persisted.leave_out(Step::Compiling);
        let after = persisted.at(Step::Loading, 0.0);
        assert!(after >= before, "{before} then {after}");
        assert!((after - 100.0 / 400.0).abs() < 0.001, "{after}");

        let mut restart = Plan::resume([100, 200, 50, 50], 0.78);
        let resumed = restart.at(Step::Compiling, 0.2);
        assert!(resumed >= 0.78 && resumed < 1.0, "restart went from 0.78 to {resumed}");
    }

    #[test]
    fn the_number_is_the_painted_part_and_says_all_only_at_the_end() {
        assert_eq!([0.0, 0.29, 0.8, 0.999, 1.0].map(percent), [0, 29, 80, 99, 100]);
        let mut plan = Plan::new(0, None);
        let mut before = 0;
        for (step, done) in [(Step::Checking, 0.5), (Step::Compiling, 0.4), (Step::Compiling, 0.2), (Step::Checking, 1.0), (Step::Loading, 1.0), (Step::Starting, 1.0)] {
            let is = percent(plan.at(step, done));
            assert!(is >= before && is < 100, "{before} then {is}");
            before = is;
        }
        let now = Now { part: 0.43, ..Now::default() };
        for copy in TEXTS {
            assert!(page_for(&now, Spot::None, copy).text().join("|").contains(&percent_in(0.43, copy)), "{}", copy.code);
        }
    }

    #[test]
    fn every_language_says_shaders_and_nothing_is_cut_off() {
        const ROOM: f32 = SIZE_OF[0] - 2.0 * MARGIN;
        const OLD: [&str; 10] = ["program", "программ", "プログラム", "프로그램", "程序", "程式", "chương trình", "برامج", "برنامج", "البرامج"];
        let fits = |copy: &Text, text: &str, how: How, room: f32| {
            let wide = needs(text, &how, f32::MAX)[0];
            assert!(wide <= room, "{}: {text}: {wide} in {room}", copy.code);
        };
        for copy in TEXTS {
            let n = |n: u64| number(n, copy);
            let shaders = [copy.title, copy.listing, copy.found, copy.checking_count, copy.compiling_all, copy.later, copy.ready, copy.compiling_new, copy.opening];
            for text in shaders {
                assert!(!OLD.iter().any(|old| text.to_lowercase().contains(old)), "{}: {text}", copy.code);
            }
            let all = [n(116_208), n(116_208), n(116_208)];
            for line in [copy.checking_count, copy.compiling_all, copy.ready, copy.compiling_new] {
                fits(copy, &fill(line, &all), How::of(TEXT).em(0.85), ROOM);
            }
            fits(copy, &fill(copy.opening, &all), How::of(QUIET).em(0.8), ROOM);
            fits(copy, copy.title, How::of(TEXT).em(1.6).bold(), ROOM);
            fits(copy, copy.play, How::of(TEXT).bold(), BUTTON[1][0]);
            let lines = |text: &str, how: How, room: f32| needs(text, &how, room)[1];
            assert!(lines(copy.why, How::of(QUIET).wrap(), ROOM) <= 2.9, "{}: {}", copy.code, copy.why);
            assert!(lines(copy.listing, How::of(QUIET).wrap(), ROOM) <= 2.9, "{}: {}", copy.code, copy.listing);
            fits(copy, &fill(copy.found, &all), How::of(TEXT), ROOM);
            assert!(lines(copy.later, How::of(QUIET).em(0.85).wrap(), ROOM - BUTTON[1][0] - 1.2) <= BUTTON[1][1] + 0.3, "{}: {}", copy.code, copy.later);
        }
    }

    #[test]
    fn one_can_press_the_button_and_the_cross() {
        let at = |x: f32, y: f32| spot([x * 20.0, y * 20.0], 20.0, false);
        assert_eq!((at(5.0, 16.5), at(5.0, 14.5), at(42.0, 1.5), at(20.0, 3.0)), (Spot::Button, Spot::None, Spot::Close, Spot::None));
        assert_eq!(spot([100.0, 330.0], 20.0, true), Spot::None);
    }

    /// The window itself, as Windows has it: what is pressed on it is heard, and it goes when it is told to. (With `HUSTLER_TEST_PICTURE` it is
    /// written into that file, to be looked at.)
    #[test]
    fn the_window_hears_what_is_pressed_and_goes_when_it_is_told_to() {
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        assert!(open());
        let window = WINDOW.load(Acquire) as HWND;
        assert!(!window.is_null() && wish() == Wish::Wait);
        at(Progress { part: 0.43, step: Step::Compiling, line: compiling(23_054, 116_208, 0), detail: None }, Some(Duration::from_secs(341)));
        let em = em(window);
        let middle = |[[x, y], [w, h]]: [[f32; 2]; 2]| (((y + h / 2.0) * em) as isize) << 16 | ((x + w / 2.0) * em) as isize;
        // SAFETY: messages for a window of this process; they are answered before this goes on.
        let send = |message, wparam, lparam| unsafe { SendMessageW(window, message, wparam, lparam) };
        assert_ne!(send(WM_GETICON, ICON_SMALL as usize, 0), 0);
        assert_ne!(send(WM_GETICON, ICON_BIG as usize, 0), 0);
        let mut title = [0u16; 32];
        // SAFETY: the test window remains open and the buffer holds 32 UTF-16 units.
        let len = unsafe { GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32) } as usize;
        assert_eq!(String::from_utf16_lossy(&title[..len]), larp_core::release::VERSION);
        if let Ok(path) = std::env::var("HUSTLER_TEST_PICTURE") {
            let ([w, h], texels) = paint(&page(&now().0, Spot::Button), em).unwrap();
            let rgb: Vec<u8> = texels.iter().flat_map(|t| [(t >> 16) as u8, (t >> 8) as u8, *t as u8]).collect();
            std::fs::write(path, [format!("P6 {w} {h} 255\n").as_bytes(), &rgb].concat()).unwrap();
        }
        // Pressed beside the button and let go on it: that is nothing.
        send(WM_LBUTTONDOWN, 0, 0);
        send(WM_LBUTTONUP, 0, middle(BUTTON));
        assert_eq!(wish(), Wish::Wait);
        send(WM_LBUTTONDOWN, 0, middle(BUTTON));
        send(WM_LBUTTONUP, 0, middle(BUTTON));
        assert_eq!(wish(), Wish::GoOn);
        wants(Wish::Wait);
        // A key that was down before the window came is not for it.
        send(WM_KEYDOWN, usize::from(VK_RETURN), 1 << 30);
        assert_eq!(wish(), Wish::Wait);
        send(WM_CLOSE, 0, 0);
        assert_eq!(wish(), Wish::End);
        // SAFETY: plain questions.
        let there = || unsafe { IsWindow(window) } != 0;
        assert!(there());
        begins();
        over();
        let began = Instant::now();
        while there() && began.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!there() && WINDOW.load(Acquire) == 0);
        // (Nobody is there to hear it.)
        at(Progress { part: 0.5, step: Step::Loading, line: ready_of(u64::MAX, 116_208), detail: Some(opening(4_120, 6_887)) }, None);
        over();
    }

    #[test]
    fn while_the_game_lists_pipelines_it_shows_a_count_and_neither_a_share_nor_a_button() {
        for copy in TEXTS {
            let page = page_for(&Now { found: Some(60_628), part: 0.4, ..Now::default() }, Spot::None, copy);
            let text = page.text().join("|");
            for part in [copy.title, copy.listing, &number(60_628, copy), larp_core::release::NAME, larp_core::release::VERSION] {
                assert!(text.contains(part), "{}: {part}: {text}", copy.code);
            }
            for part in [copy.play, copy.later, copy.why, copy.starting, "%"] {
                assert!(!text.contains(part), "{}: {part}: {text}", copy.code);
            }
            assert!(copy.found.contains("{0}"), "{}", copy.code);
        }
        let ms = Duration::from_millis;
        assert_eq!([0, 900, 1800, 2700, 3600].map(|t| (sways(ms(t)) * 10.0).round()), [0.0, 5.0, 10.0, 5.0, 0.0]);
    }

    /// The same window over a game that shows nothing: above all others, never in front, and closed by its cross alone.
    #[test]
    fn the_listing_window_lies_on_top_takes_no_keys_and_is_closed_by_its_cross() {
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let collection = Collection::open();
        let window = WINDOW.load(Acquire) as HWND;
        assert!(!window.is_null() && !collection.closed());
        // SAFETY: plain questions about a window of this process, and messages for it that are answered before this goes on.
        let (more, send, there) = unsafe {
            (GetWindowLongPtrW(window, GWL_EXSTYLE) as u32, |message, wparam, lparam| SendMessageW(window, message, wparam, lparam), || IsWindow(window) != 0)
        };
        assert_eq!(more & (WS_EX_TOPMOST | WS_EX_NOACTIVATE), WS_EX_TOPMOST | WS_EX_NOACTIVATE);
        collection.found(60_628);
        assert_eq!(now().0.found, Some(60_628));
        let em = em(window);
        let middle = |[[x, y], [w, h]]: [[f32; 2]; 2]| (((y + h / 2.0) * em) as isize) << 16 | ((x + w / 2.0) * em) as isize;
        send(WM_KEYDOWN, usize::from(VK_RETURN), 0);
        send(WM_LBUTTONDOWN, 0, middle(BUTTON));
        send(WM_LBUTTONUP, 0, middle(BUTTON));
        assert!(wish() == Wish::Wait, "there is no button, and Enter means nothing");
        send(WM_LBUTTONDOWN, 0, middle(CLOSE));
        send(WM_LBUTTONUP, 0, middle(CLOSE));
        let began = Instant::now();
        while !collection.closed() && began.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(collection.closed() && there());
        drop(collection);
        while (there() || WINDOW.load(Acquire) != 0) && began.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!there() && WINDOW.load(Acquire) == 0);
    }
}
