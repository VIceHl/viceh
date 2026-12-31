use std::process::Command;
pub fn command(path: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command
}

use crate::{
    config::{Config, GAME_EXE},
    process::{Kind, pack},
};
use anyhow::Result;
use std::{
    ffi::OsStr,
    path::Path,
    time::{Duration, Instant},
};

pub(crate) struct LaunchContext;
impl LaunchContext {
    pub(crate) fn new(config: &mut Config, kind: Kind) -> Result<Self> {
        if config.plays_new_program(kind) {
            crate::config::data_dir(&config.paths.data_dir)?;
            anyhow::ensure!(pack::made(config).is_some(), "The game is not prepared for this PC yet. Press Prepare on the Play page.");
        }
        if config.prepares_new_program(kind) {
            anyhow::ensure!(
                pack::builder(config).is_some(),
                "hustler.exe or hustler_game.dll is missing beside the launcher. Unpack the whole VIceH download again."
            );
        }
        Ok(Self)
    }
    pub(crate) fn child(&self, c: &Config, root: &Path, kind: Kind) -> Command {
        let program = if c.plays_new_program(kind) {
            c.new_program_dir().join(pack::PROGRAM)
        } else if c.prepares_new_program(kind) {
            pack::builder(c).unwrap_or_default()
        } else {
            c.paths.larp_exe.clone()
        };
        let mut cmd = command(program);
        cmd.current_dir(root);
        for (key, _) in std::env::vars_os() {
            if crate::process::is_managed_larp_env(&key.to_string_lossy().to_ascii_uppercase()) {
                cmd.env_remove(key);
            }
        }
        cmd
    }
    pub(crate) fn inherited(&self, _: &str) -> Option<&OsStr> {
        None
    }
    pub(crate) fn play(&self, cmd: &mut Command, c: &Config) {
        cmd.arg("run").arg(c.paths.game_dir.join(GAME_EXE)).arg("--execute");
    }
    pub(crate) fn preflight(&self, _: &Command, _: bool) -> Result<String> {
        Ok(String::new())
    }
}
pub(crate) fn prepare(cmd: &mut Command, c: &Config, translate: bool) {
    cmd.arg(if translate {
        "translate"
    } else {
        "prepare-shaders"
    })
    .arg(&c.paths.game_dir);
}
pub(crate) fn validate_runtime(_: &Path) -> Result<()> {
    Ok(())
}

pub(crate) struct RunningChild {
    pub(crate) child: std::process::Child,
    /// The program made from the player's copy, whose windows are all its own.
    new_program: bool,
    /// The builder of its files, ended by Ctrl+C, with all it started in here.
    builder: Option<Job>,
    /// The request to end that was answered last.
    asked: u32,
    /// Whether a window of the game has that request.
    told: bool,
    stop_deadline: Option<Instant>,
    force_prompted: bool,
}
impl RunningChild {
    pub(crate) fn spawn(
        cmd: Command,
        installation: &mut crate::instance::Installation,
    ) -> Result<Self> {
        use anyhow::Context;
        let builds = cmd.get_args().next() == Some(OsStr::new("prepare"));
        let new_program = !builds && Path::new(cmd.get_program()).parent().and_then(Path::file_name) == Some(OsStr::new("pc-program"));
        let what = Path::new(cmd.get_program()).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let child = installation.spawn(cmd).with_context(|| format!("Starting {what}"))?;
        let builder = builds.then(|| Job::of(&child));
        Ok(Self {
            child,
            new_program,
            builder,
            asked: 0,
            told: false,
            stop_deadline: None,
            force_prompted: false,
        })
    }
    /// `asked` counts the player's requests to end the game. Each one asks the
    /// game to close and gives it time. The second answer is whether the player
    /// has to decide on ending it by force, given once for each request.
    pub(crate) fn poll(&mut self, asked: u32, force: bool) -> Result<(Option<std::process::ExitStatus>, bool)> {
        let exit = self.child.try_wait()?;
        if asked == 0 || exit.is_some() {
            return Ok((exit, false));
        }
        let now = Instant::now();
        if let Some(job) = &self.builder {
            // Nothing of the player's is open in it, so nobody is asked. What is done stays done.
            match self.stop_deadline {
                None => {
                    interrupt(self.child.id());
                    self.stop_deadline = Some(now + BUILDER_GRACE);
                }
                Some(deadline) if now >= deadline => {
                    job.end();
                    self.child.kill()?;
                    return Ok((self.child.try_wait()?, false));
                }
                Some(_) => {}
            }
            return Ok((None, false));
        }
        if self.asked != asked {
            self.asked = asked;
            self.told = false;
            self.force_prompted = false;
            self.stop_deadline = None;
        }
        if !self.told {
            // The open child handle keeps this PID from being recycled.
            self.told = request_close(self.child.id(), self.new_program);
            // The new program shows its window a little after its start, so it is looked for until the time is up.
            let wait = self.told || self.new_program;
            self.stop_deadline.get_or_insert(if wait { now + CLOSE_GRACE } else { now });
        }
        let expired = self.stop_deadline.is_some_and(|deadline| now >= deadline);
        if expired && force {
            self.child.kill()?;
            return Ok((self.child.try_wait()?, false));
        }
        let ask = expired && !self.force_prompted;
        self.force_prompted |= ask;
        Ok((None, ask))
    }
}

// Leave time for saves, pipeline data and the renderer session marker to flush.
const CLOSE_GRACE: Duration = Duration::from_secs(5);

/// The builder looks for the request between two files or programs.
const BUILDER_GRACE: Duration = Duration::from_secs(10);

/// Sends Ctrl+C to a child, which has a console of its own that nobody sees.
fn interrupt(pid: u32) {
    use ::windows::Win32::System::Console::{AttachConsole, CTRL_C_EVENT, FreeConsole, GenerateConsoleCtrlEvent, SetConsoleCtrlHandler};
    // SAFETY: plain calls without pointers. The launcher is a window program, so
    // it has no console to lose, and it ignores the signal while it is attached.
    unsafe {
        if AttachConsole(pid).is_err() {
            return;
        }
        let _ = SetConsoleCtrlHandler(None, true);
        let _ = GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0);
        // It reaches everyone attached a moment later.
        std::thread::sleep(Duration::from_millis(50));
        let _ = FreeConsole();
        let _ = SetConsoleCtrlHandler(None, false);
    }
}

/// A child and all it starts. They end together, also when the launcher does.
struct Job(Option<std::os::windows::io::OwnedHandle>);

impl Job {
    /// Without the job the child runs all the same, only what it started may outlive it.
    fn of(child: &std::process::Child) -> Self {
        use ::windows::Win32::{Foundation::HANDLE, System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectExtendedLimitInformation, SetInformationJobObject,
        }};
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        // SAFETY: the handle made here is owned from the next line on, and the
        // structure lives through the call that reads it.
        unsafe {
            let Ok(job) = CreateJobObjectW(None, None) else { return Self(None) };
            let owned = OwnedHandle::from_raw_handle(job.0);
            let mut limit = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limit.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = size_of_val(&limit) as u32;
            let done = SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limit).cast(), size)
                .and_then(|()| AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())));
            Self(done.is_ok().then_some(owned))
        }
    }

    fn end(&self) {
        use ::windows::Win32::{Foundation::HANDLE, System::JobObjects::TerminateJobObject};
        use std::os::windows::io::AsRawHandle;
        if let Some(job) = &self.0 {
            // SAFETY: the handle is open as long as self is.
            let _ = unsafe { TerminateJobObject(HANDLE(job.as_raw_handle()), 1) };
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum GameWindow {
    /// The GPU layer's own window. It is only made to present in.
    Presenter,
    /// Made by the title and hooked by the HLE.
    Title,
}

/// Never matches mod windows, dialogs or the borderless backdrop.
fn game_window(hooked: bool, class: &[u16]) -> Option<GameWindow> {
    if class.iter().copied().eq("larp".encode_utf16()) {
        Some(GameWindow::Presenter)
    } else {
        hooked.then_some(GameWindow::Title)
    }
}

/// Posts one WM_CLOSE to the game window of `pid`, or with `every` to each window
/// a player could close there. Nothing here waits for that window's thread.
/// False without a window or if the post failed.
fn request_close(pid: u32, every: bool) -> bool {
    use ::windows::{
        Win32::{
            Foundation::{HWND, LPARAM, WPARAM},
            UI::WindowsAndMessaging::{
                EnumWindows, GA_ROOTOWNER, GetAncestor, GetClassNameW, GetPropW,
                GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
            },
        },
        core::{BOOL, w},
    };
    struct Target {
        pid: u32,
        window: Option<HWND>,
        every: bool,
        posted: bool,
    }
    extern "system" fn visit(hwnd: HWND, param: LPARAM) -> BOOL {
        // SAFETY: EnumWindows supplies hwnd and synchronously passes back the
        // live Target below. Only query the property, never dereference it.
        unsafe {
            let target = &mut *(param.0 as *mut Target);
            let mut owner = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut owner));
            if owner != target.pid
                || !IsWindowVisible(hwnd).as_bool()
                || GetAncestor(hwnd, GA_ROOTOWNER) != hwnd
            {
                return true.into();
            }
            if target.every {
                target.posted |= PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok();
                return true.into();
            }
            let mut class = [0; 32];
            let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
            let hooked = !GetPropW(hwnd, w!("larp.wndproc")).0.is_null();
            match game_window(hooked, &class[..len]) {
                Some(GameWindow::Presenter) => {
                    target.window = Some(hwnd);
                    return false.into();
                }
                Some(GameWindow::Title) if target.window.is_none() => target.window = Some(hwnd),
                _ => {}
            }
            true.into()
        }
    }
    let mut target = Target { pid, window: None, every, posted: false };
    // SAFETY: the callback borrows target only during this enumeration. The
    // message carries no pointers and Windows validates the handle.
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(&raw mut target as isize));
        target.posted || target
            .window
            .is_some_and(|hwnd| PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok())
    }
}

impl LaunchContext {
    pub(crate) fn settings_changes(
        &self,
        _: &Config,
        changes: crate::settings::Values,
    ) -> crate::settings::Values {
        changes
    }
    pub(crate) fn warp(&self) -> Option<std::ffi::OsString> {
        std::env::var_os("LARP_WARP")
    }
    pub(crate) fn mouse_override(&self) -> Option<std::ffi::OsString> {
        std::env::var_os("LARP_MOUSE_RAW_THREAD")
    }
}

#[cfg(test)]
mod stop_tests {
    use super::*;

    #[test]
    fn only_game_windows_are_closed() {
        let class = |name: &str| name.encode_utf16().collect::<Vec<_>>();
        assert_eq!(
            game_window(false, &class("larp")),
            Some(GameWindow::Presenter)
        );
        assert_eq!(
            game_window(true, &class("title")),
            Some(GameWindow::Title)
        );
        for other in ["", "larp-backdrop", "#32770", "ModOverlay"] {
            assert_eq!(game_window(false, &class(other)), None, "{other}");
        }
    }

    fn windowless() -> RunningChild {
        let child = command("ping.exe")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        RunningChild {
            child,
            new_program: false,
            builder: None,
            asked: 0,
            told: false,
            stop_deadline: None,
            force_prompted: false,
        }
    }

    fn stopped(running: &mut RunningChild) -> std::process::ExitStatus {
        stopped_after(running, 1)
    }

    fn stopped_after(running: &mut RunningChild, asked: u32) -> std::process::ExitStatus {
        let start = Instant::now();
        loop {
            if let Some(exit) = running.poll(asked, true).unwrap().0 {
                return exit;
            }
            assert!(start.elapsed() < CLOSE_GRACE, "the child was not killed");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_child_without_a_window_is_killed_at_once() {
        let mut running = windowless();
        assert!(running.poll(0, false).unwrap().0.is_none());
        assert!(running.stop_deadline.is_none());
        assert!(!request_close(running.child.id(), false));
        let (exit, ask) = running.poll(1, false).unwrap();
        assert!(exit.is_none() && ask);
        assert!(!stopped(&mut running).success());
        // Later polls report the same exit and kill nothing.
        assert!(running.poll(1, true).unwrap().0.is_some());
    }

    #[test]
    fn a_player_who_waits_is_asked_again_only_after_a_new_request() {
        let mut running = windowless();
        assert!(running.poll(1, false).unwrap().1);
        assert!(!running.poll(1, false).unwrap().1);
        assert!(running.poll(2, false).unwrap().1);
        assert!(running.child.try_wait().unwrap().is_none(), "nothing ends it without a yes");
        stopped_after(&mut running, 2);
    }

    #[test]
    fn the_new_program_has_time_to_show_the_window_that_is_closed() {
        let mut running = windowless();
        running.new_program = true;
        let (exit, ask) = running.poll(1, false).unwrap();
        assert!(exit.is_none() && !ask && !running.told);
        assert!(running.stop_deadline.unwrap() > Instant::now());
        running.child.kill().unwrap();
        running.child.wait().unwrap();
    }

    #[test]
    fn the_builder_ends_without_a_question() {
        let mut running = windowless();
        running.builder = Some(Job::of(&running.child));
        assert!(running.builder.as_ref().unwrap().0.is_some());
        assert!(!running.poll(1, false).unwrap().1);
        let start = Instant::now();
        let exit = loop {
            let (exit, ask) = running.poll(1, false).unwrap();
            assert!(!ask);
            if let Some(exit) = exit {
                break exit;
            }
            assert!(start.elapsed() < BUILDER_GRACE + Duration::from_secs(5), "it was not ended");
            std::thread::sleep(Duration::from_millis(20));
        };
        println!("ended after {:?} with {exit}", start.elapsed());
        assert!(!exit.success());
    }

    #[test]
    fn a_child_that_ignores_the_close_is_killed_after_the_grace() {
        let mut running = windowless();
        let until = Instant::now() + Duration::from_millis(300);
        (running.asked, running.told, running.stop_deadline) = (1, true, Some(until));
        assert!(running.poll(1, false).unwrap().0.is_none());
        std::thread::sleep(Duration::from_millis(310));
        let (exit, ask) = running.poll(1, false).unwrap();
        assert!(exit.is_none() && ask);
        assert!(!stopped(&mut running).success());
        assert!(Instant::now() >= until);
    }
}

#[cfg(test)]
mod renderer_tests {
    use super::*;
    use crate::config::Renderer;

    #[test]
    fn pc_renderer_starts_the_prepared_program_without_legacy_arguments() {
        let temp = tempfile::tempdir().unwrap();
        let mut config = Config::default();
        config.paths.data_dir = temp.path().join("data");
        let program = config.new_program_dir();
        std::fs::create_dir_all(&program).unwrap();
        std::fs::write(program.join(pack::PROGRAM), b"fixture").unwrap();
        std::fs::write(program.join("hustler_game.dll"), b"fixture").unwrap();
        assert!(LaunchContext::new(&mut config, Kind::Play).is_err(), "no pack");
        std::fs::write(program.join("render.pack"), b"fixture").unwrap();
        std::fs::create_dir(program.join("D3D12")).unwrap();
        std::fs::write(program.join("D3D12/D3D12Core.dll"), b"fixture").unwrap();
        let context = LaunchContext::new(&mut config, Kind::Play).unwrap();
        let command = context.child(&config, temp.path(), Kind::Play);
        assert_eq!(command.get_program(), program.join(pack::PROGRAM).as_os_str());
        assert_eq!(command.get_args().count(), 0);
        assert_eq!(config.launch.renderer, Renderer::Pc);
    }

    #[test]
    fn classic_renderer_keeps_the_previous_command_line() {
        let mut config = Config::default();
        config.launch.renderer = Renderer::Classic;
        config.paths.larp_exe = Path::new("classic.exe").to_owned();
        config.paths.game_dir = Path::new("copy").to_owned();
        let context = LaunchContext::new(&mut config, Kind::Play).unwrap();
        let mut command = context.child(&config, Path::new("."), Kind::Play);
        context.play(&mut command, &config);
        assert_eq!(command.get_program(), "classic.exe");
        let args: Vec<_> = command.get_args().map(|arg| arg.to_string_lossy().into_owned()).collect();
        assert_eq!(args, ["run", &Path::new("copy").join(GAME_EXE).to_string_lossy().into_owned(), "--execute"]);
    }
}
