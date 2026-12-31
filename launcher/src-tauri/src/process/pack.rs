//! Preparing for the PC renderer: `hustler prepare` makes the program and the
//! renderer's files from the player's own copy, beside nothing of the game. It
//! tells its steps as JSON lines and goes on by itself where it was stopped.
use super::*;

pub(crate) const BUILDER: &str = "hustler.exe";
pub(crate) const LIBRARY: &str = "hustler_game.dll";
pub(crate) const PROGRAM: &str = "viceh.exe";
const PACK: &str = "render.pack";
/// Direct3D 12 as the program names it to Windows: without it there is no graphics device.
const D3D12: &str = "D3D12/D3D12Core.dll";
/// Written when all steps are done, with what they were done for.
const READY: &str = ".launcher-ready.json";
/// Written by `hustler prepare` beside the pack: which source of programs it was made from, and what that source gave.
const SOURCE: &str = "render.pack.source.json";
/// vodka-continued's own program, beside its `shader-replace` folder.
const VODKA_PROGRAM: &str = "vodka-continued.exe";

/// Whether `dir` is an installed vodka-continued build whose programs can be read.
pub(crate) fn is_vodka_continued(dir: &Path) -> bool {
    dir.join(VODKA_PROGRAM).is_file() && dir.join("shader-replace").is_dir()
}

/// Where vodka-continued's installer says it put the build (`HKCU\Software\Vodka Continued`, `InstallDir`).
#[cfg(windows)]
fn installed_vodka_continued() -> Option<PathBuf> {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::HSTRING;
    let (key, name) = (HSTRING::from(r"Software\Vodka Continued"), HSTRING::from("InstallDir"));
    let mut data = vec![0u16; 1024];
    let mut len = (data.len() * 2) as u32;
    // SAFETY: `len` is the writable byte capacity of `data`; the names are terminated.
    let status = unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_SZ, None, Some(data.as_mut_ptr().cast()), Some(&mut len)) };
    if status != ERROR_SUCCESS {
        return None;
    }
    data.truncate(len as usize / 2);
    let text = String::from_utf16(&data).ok()?;
    Some(PathBuf::from(text.trim_end_matches('\0')))
}

#[cfg(not(windows))]
fn installed_vodka_continued() -> Option<PathBuf> {
    None
}

/// An installed vodka-continued build: where its installer wrote it down, else its usual place.
pub(crate) fn vodka_continued() -> Option<PathBuf> {
    let usual = std::env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join("Vodka Continued"));
    [installed_vodka_continued(), usual].into_iter().flatten().find(|dir| is_vodka_continued(dir))
}

/// The folder of programs the choice names, besides the player's copy. `None` for the player's copy alone.
pub(crate) fn source_folder(config: &Config) -> Result<Option<PathBuf>> {
    match config.launch.shader_source.as_str() {
        "vodka-continued" => vodka_continued()
            .map(Some)
            .context("No installed vodka-continued build was found. Choose Your game files, or choose its folder"),
        "folder" => {
            let folder = &config.launch.shader_folder;
            ensure!(folder.is_dir(), "The chosen shader folder is not there: {}. Choose it again", folder.display());
            Ok(Some(folder.clone()))
        }
        _ => Ok(None),
    }
}

/// The options of `hustler prepare` for the shader source.
pub(crate) fn source_args(config: &Config) -> Result<Vec<std::ffi::OsString>> {
    Ok(match source_folder(config)? {
        Some(folder) => vec!["--shaders-from".into(), folder.into(), "--shaders-use".into(), config.launch.shader_use.clone().into()],
        None => vec![],
    })
}

/// What `hustler prepare` wrote about the pack in use, if it did.
pub(crate) fn pack_source(config: &Config) -> Option<serde_json::Value> {
    let text = fs::read(config.new_program_dir().join(SOURCE)).ok()?;
    serde_json::from_slice::<serde_json::Value>(&text).ok().filter(serde_json::Value::is_object)
}

/// The same for a report: no folder in it.
pub(crate) fn source_summary(config: &Config) -> Option<serde_json::Value> {
    let mut value = pack_source(config)?;
    value.as_object_mut()?.remove("folder");
    Some(value)
}
/// What the builder ends with when it was stopped, also by closing the window it shows while the game lists its pipelines.
pub(super) const STOPPED: i32 = 6;
/// In the order they come in. Later ones may join, so an unknown one is no error.
const STAGES: &[(&str, &str)] = &[
    ("validate", "Checking your copy of the game"),
    ("program", "Making the program from your copy"),
    ("containers", "Reading the game's shaders"),
    ("collect_pipelines", "The game opens without a picture for about a minute to list the shaders and closes by itself"),
    ("pack", "Translating the shaders for your graphics card"),
    ("compile_pipelines", "Your graphics driver compiles them"),
];

/// The builder in a folder, with the library it needs beside it.
pub(crate) fn core_in(dir: &Path) -> Option<PathBuf> {
    let core = dir.join(BUILDER);
    (core.is_file() && dir.join(LIBRARY).is_file()).then_some(core)
}

/// The builder: chosen itself, or beside what is chosen, or beside the launcher.
pub(crate) fn builder(config: &Config) -> Option<PathBuf> {
    let chosen = &config.paths.larp_exe;
    let beside = |path: &Path| path.parent().and_then(core_in);
    let own = std::env::current_exe().ok();
    beside(chosen).or_else(|| own.as_deref().and_then(beside))
}

/// What the program loads from beside itself, by the list the preparation and the packager read.
fn libraries() -> impl Iterator<Item = &'static str> {
    let list = include_str!("../../../../apps/game/runtime-files.txt").lines();
    list.filter_map(|line| line.strip_prefix("needed ").or_else(|| line.strip_prefix("optional "))).map(str::trim).filter(|path| *path != LIBRARY)
}

/// Before a start: the player's own libraries are where this version looks for them, and the program made from the player's copy has the same
/// ones beside it as its builder. One that was fetched after the preparation, or exchanged, needs no new preparation this way.
pub(crate) fn bring_libraries(config: &Config, base: &Path) -> Result<()> {
    let Some(home) = builder(config).and_then(|path| Some(path.parent()?.to_owned())) else { return Ok(()) };
    crate::runtimes::own::bring(base, &home)?;
    let out = config.new_program_dir();
    if !out.join(PROGRAM).is_file() {
        return Ok(());
    }
    for name in libraries() {
        let (from, to) = (home.join(name), out.join(name));
        if from.is_file() && !same(&from, &to) {
            settings::atomic_write(&to, &fs::read(&from)?)?;
            same(&from, &to);
        }
    }
    Ok(())
}

/// By size and date, and by content where the dates differ. Then both get the same date, so that the next look is short.
fn same(from: &Path, to: &Path) -> bool {
    let (Ok(a), Ok(b)) = (from.metadata(), to.metadata()) else { return false };
    let Ok(date) = a.modified() else { return false };
    if a.len() != b.len() {
        return false;
    }
    if b.modified().is_ok_and(|other| other == date) {
        return true;
    }
    let equal = matches!((fs::read(from), fs::read(to)), (Ok(a), Ok(b)) if a == b);
    if equal && let Ok(file) = fs::File::options().write(true).open(to) {
        let _ = file.set_modified(date);
    }
    equal
}

/// The program made from the player's copy, once it lies there whole.
pub(crate) fn made(config: &Config) -> Option<PathBuf> {
    let dir = config.new_program_dir();
    let program = dir.join(PROGRAM);
    [PROGRAM, LIBRARY, PACK, D3D12].iter().all(|name| dir.join(name).is_file()).then_some(program)
}

pub(super) fn command(ctx: &LaunchContext, config: &Config, root: &Path) -> Result<Command> {
    config::validate_path("gameDir", &config.paths.game_dir)?;
    config::data_dir(&config.paths.data_dir)?;
    config::validate_path("cacheDir", &config.paths.cache_dir)?;
    let mut child = ctx.child(config, root, Kind::Shaders);
    child
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .arg("prepare")
        .arg("--game")
        .arg(&config.paths.game_dir)
        .arg("--out")
        .arg(config.new_program_dir())
        .arg("--cache")
        .arg(&config.paths.cache_dir)
        .arg("--program-name")
        .arg(PROGRAM)
        .args(source_args(config)?);
    // For the window over the game while it lists its pipelines.
    let language = &config.launch.game_language;
    if !language.is_empty() && language != "auto" {
        child.env("LARP_GAME_LANGUAGE", language);
    }
    Ok(child)
}

/// What the result depends on. Another of any of these and it is made anew,
/// which takes little where nothing changed.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Inputs {
    game: PathBuf,
    game_file: (u64, u64),
    library: (u64, u64),
    builder: (u64, u64),
    gpu: Option<String>,
    /// The other source of programs and how much of it, if any. (Absent in what older launchers wrote: the player's copy alone.)
    #[serde(default)]
    source: Option<(PathBuf, String)>,
}

fn stamp(path: &Path) -> Option<(u64, u64)> {
    let meta = path.metadata().ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((meta.len(), modified.as_secs()))
}

fn inputs(config: &Config, gpu: Option<&str>) -> Option<Inputs> {
    let builder = builder(config)?;
    Some(Inputs {
        game: config.paths.game_dir.clone(),
        game_file: stamp(&config.paths.game_dir.join(config::GAME_EXE))?,
        library: stamp(&builder.with_file_name(LIBRARY))?,
        builder: stamp(&builder)?,
        gpu: gpu.map(str::to_owned),
        source: source_folder(config).ok().flatten().map(|folder| (folder, config.launch.shader_use.clone())),
    })
}

pub(crate) fn ready(config: &Config, gpu: Option<&str>) -> bool {
    let saved = fs::read(config.new_program_dir().join(READY)).ok().and_then(|text| serde_json::from_slice(&text).ok());
    made(config).is_some() && saved.is_some() && saved == inputs(config, gpu)
}

pub(super) fn mark_ready(config: &Config, gpu: Option<&str>) -> Result<()> {
    let inputs = inputs(config, gpu).context("The files it was prepared from are gone")?;
    settings::atomic_write(&config.new_program_dir().join(READY), &serde_json::to_vec(&inputs)?)
}

/// Not ready from the first moment on, so that a run that breaks off is not taken for a whole one.
pub(super) fn unmark(config: &Config) {
    let _ = fs::remove_file(config.new_program_dir().join(READY));
}

/// Puts what was made for another version of the game aside. Nothing is deleted.
pub(super) fn set_aside(config: &Config) -> Result<PathBuf> {
    let dir = config.new_program_dir();
    let target = (1..).map(|n| dir.with_file_name(format!("pc-program-old-{n}"))).find(|path| !path.exists()).expect("a free name");
    fs::rename(&dir, &target).with_context(|| format!("Moving {}", dir.display()))?;
    Ok(target)
}

#[derive(Deserialize)]
struct Event {
    event: String,
    #[serde(default)]
    stage: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    done: Option<u64>,
    #[serde(default)]
    total: Option<u64>,
    #[serde(default)]
    unit: String,
    /// How much of the step's work that is, where the count does not say it.
    #[serde(default)]
    part: Option<f64>,
    /// Of the last line: whether all pipelines the game creates were seen. (Older builders do not say.)
    #[serde(default)]
    pipelines_full: Option<bool>,
    /// And how many programs the game has, and how many of those the pack lacks because they do not translate.
    #[serde(default)]
    programs_of_game: u64,
    #[serde(default)]
    programs_missing: u64,
}

#[derive(Debug, PartialEq)]
pub(super) struct Shown {
    pub(super) message: String,
    pub(super) done: Option<u64>,
    pub(super) total: Option<u64>,
    /// Of the two long steps together.
    pub(super) part: Option<f64>,
}

/// Translating and compiling have one bar: so much of it is the first.
const TRANSLATING: f64 = 0.4;

#[derive(Default)]
pub(super) struct Steps {
    stage: String,
    complete: bool,
    /// Not everything the game draws with was seen: the next preparation adds to it.
    short: bool,
    /// Programs the pack lacks, and all the game has.
    missing: (u64, u64),
    /// The last thing it said about an error.
    error: String,
}

impl Steps {
    fn text(&self) -> String {
        match STAGES.iter().position(|(id, _)| *id == self.stage) {
            Some(at) => format!("Step {} of {}: {}", at + 1, STAGES.len(), STAGES[at].1),
            None => "Preparing for your PC".into(),
        }
    }

    /// How much of the bar is full with so much of the step done.
    fn whole(&self, step: f64) -> Option<f64> {
        match self.stage.as_str() {
            "pack" => Some(TRANSLATING * step),
            "compile_pipelines" => Some(TRANSLATING + (1.0 - TRANSLATING) * step),
            _ => None,
        }
    }

    /// What to show after this line, if it changes that, and whether the line belongs into the log.
    pub(super) fn observe(&mut self, line: &Line) -> (Option<Shown>, bool) {
        if line.source == "stderr" {
            if !line.text.trim().is_empty() {
                line.text.trim().clone_into(&mut self.error);
            }
            return (None, true);
        }
        let Ok(event) = serde_json::from_str::<Event>(&line.text) else { return (None, true) };
        match event.event.as_str() {
            "stage" if event.state == "started" => {
                self.stage = event.stage;
                (Some(Shown { message: self.text(), done: None, total: None, part: self.whole(0.0) }), true)
            }
            // Thousands of these come. Bytes of a growing file and seconds say nothing to a player.
            "progress" => {
                let counted = !matches!(event.unit.as_str(), "bytes" | "seconds");
                let total = event.total.filter(|total| *total > 0 && counted);
                let done = event.done.filter(|_| counted).map(|done| total.map_or(done, |total| done.min(total)));
                let step = event.part.or_else(|| Some(done? as f64 / total? as f64)).unwrap_or(0.0);
                (Some(Shown { message: self.text(), done, total, part: self.whole(step.clamp(0.0, 1.0)) }), false)
            }
            "complete" => {
                self.complete = true;
                self.short = event.pipelines_full == Some(false);
                self.missing = (event.programs_missing, event.programs_of_game);
                (None, true)
            }
            _ => (None, true),
        }
    }

    /// Whether it failed, and what to tell.
    pub(super) fn outcome(&self, code: Option<i32>) -> (bool, String) {
        let why = if self.error.is_empty() { "no reason given".to_owned() } else { self.error.trim_end_matches('.').to_owned() };
        let text = match code {
            Some(0) if self.complete && self.missing.0 > 0 => {
                let (missing, all) = self.missing;
                return (false, format!("Prepared, but {missing} of the game's {all} shaders could not be translated. You can play now. Something may be missing from the picture"));
            }
            Some(0) if self.complete && self.short => return (false, "Prepared, but the list of graphics programs is not complete. You can play now. Press Prepare again after you have played".into()),
            Some(0) if self.complete => return (false, "Prepared. You can play now".into()),
            Some(3) => format!("VIceH cannot use this copy of the game: {why}. Check the game folder"),
            Some(4) => format!("A file could not be read or written: {why}. Check the free space, then prepare again. It goes on where it stopped"),
            Some(5) => match STAGES.iter().position(|(id, _)| *id == self.stage) {
                Some(at) => format!("Preparing failed at step {}: {why}. Prepare again and it goes on where it stopped", at + 1),
                None => format!("Preparing failed: {why}. Prepare again and it goes on where it stopped"),
            },
            Some(7) => "What was prepared belongs to another version of the game and could not be moved aside".into(),
            // It says itself what is missing and where it comes from.
            Some(8) => format!("{why}."),
            _ => format!("Preparing ended early: {why}. Prepare again and it goes on where it stopped"),
        };
        (true, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(steps: &mut Steps, source: &'static str, text: &str) -> (Option<Shown>, bool) {
        steps.observe(&Line { source, text: text.into() })
    }

    #[test]
    fn each_step_is_told_and_counts_stay_out_of_the_log() {
        let mut steps = Steps::default();
        let (shown, logged) = say(&mut steps, "stdout", r#"{"schema":1,"event":"stage","stage":"containers","state":"started"}"#);
        assert_eq!(shown.unwrap().message, "Step 3 of 6: Reading the game's shaders");
        assert!(logged);
        let (shown, logged) = say(&mut steps, "stdout", r#"{"schema":1,"event":"progress","stage":"containers","done":120,"total":null,"unit":"files"}"#);
        assert_eq!(shown.unwrap(), Shown { message: "Step 3 of 6: Reading the game's shaders".into(), done: Some(120), total: None, part: None });
        assert!(!logged);
        say(&mut steps, "stdout", r#"{"schema":1,"event":"stage","stage":"collect_pipelines","state":"started"}"#);
        let (shown, _) = say(&mut steps, "stdout", r#"{"schema":1,"event":"progress","stage":"collect_pipelines","done":9000000,"total":null,"unit":"bytes"}"#);
        let shown = shown.unwrap();
        assert!(shown.message == "Step 4 of 6: The game opens without a picture for about a minute to list the shaders and closes by itself" && shown.done.is_none());
        let (shown, _) = say(&mut steps, "stdout", r#"{"schema":1,"event":"progress","stage":"collect_pipelines","done":60628,"total":null,"unit":"pipelines"}"#);
        let shown = shown.unwrap();
        assert_eq!((shown.done, shown.total), (Some(60_628), None));
        say(&mut steps, "stdout", r#"{"schema":1,"event":"stage","stage":"pack","state":"started"}"#);
        let (shown, _) = say(&mut steps, "stdout", r#"{"schema":1,"event":"progress","stage":"pack","done":480,"total":900,"unit":"programs"}"#);
        assert_eq!((shown.as_ref().unwrap().done, shown.unwrap().total), (Some(480), Some(900)));
        // Both long steps fill one bar, and seconds are no count.
        let part = |shown: Option<Shown>| shown.unwrap().part.map(|part| (part * 1000.0).round() / 1000.0);
        let (shown, _) = say(&mut steps, "stdout", r#"{"schema":1,"event":"progress","stage":"pack","done":900,"total":900,"unit":"programs"}"#);
        assert_eq!(part(shown), Some(0.4));
        let (shown, _) = say(&mut steps, "stdout", r#"{"schema":1,"event":"stage","stage":"compile_pipelines","state":"started"}"#);
        assert_eq!(part(shown), Some(0.4));
        let (shown, _) = say(&mut steps, "stdout", r#"{"schema":1,"event":"progress","stage":"compile_pipelines","done":14,"total":null,"unit":"seconds"}"#);
        assert_eq!(shown.unwrap().done, None);
        let (shown, _) = say(&mut steps, "stdout", r#"{"schema":1,"event":"progress","stage":"compile_pipelines","done":2000,"total":111000,"unit":"pipelines","part":0.5}"#);
        assert_eq!(shown.as_ref().map(|s| (s.done, s.total)), Some((Some(2000), Some(111_000))));
        assert_eq!(part(shown), Some(0.7));
        // One we do not know yet, and a line that is no event.
        let (shown, _) = say(&mut steps, "stdout", r#"{"schema":1,"event":"stage","stage":"textures","state":"started"}"#);
        assert_eq!(shown.unwrap().message, "Preparing for your PC");
        assert_eq!(say(&mut steps, "stdout", "hello"), (None, true));
    }

    #[test]
    fn only_a_run_that_says_so_is_complete() {
        let mut steps = Steps::default();
        assert!(steps.outcome(Some(0)).0);
        say(&mut steps, "stdout", r#"{"schema":1,"event":"stage","stage":"pack","state":"started"}"#);
        say(&mut steps, "stderr", "no space left.");
        assert_eq!(steps.outcome(Some(5)).1, "Preparing failed at step 5: no space left. Prepare again and it goes on where it stopped");
        assert!(steps.outcome(Some(4)).1.contains("free space"));
        assert!(steps.outcome(None).0);
        let missing = r"These files are missing beside hustler.exe: D3D12\D3D12Core.dll. Unpack the whole VIceH download again.";
        say(&mut steps, "stderr", missing);
        assert_eq!(steps.outcome(Some(8)), (true, missing.into()));
        say(&mut steps, "stdout", r#"{"schema":1,"event":"complete","out":"x"}"#);
        assert_eq!(steps.outcome(Some(0)), (false, "Prepared. You can play now".into()));
        assert!(steps.outcome(Some(5)).0);
        say(&mut steps, "stdout", r#"{"schema":1,"event":"complete","out":"x","pipelines":60699,"pipelines_full":false}"#);
        let (failed, text) = steps.outcome(Some(0));
        assert!(!failed && text.contains("not complete") && text.contains("Press Prepare again"));
        say(&mut steps, "stdout", r#"{"schema":1,"event":"complete","out":"x","programs_of_game":19152,"programs_missing":12,"pipelines_full":false}"#);
        assert_eq!(steps.outcome(Some(0)), (false, "Prepared, but 12 of the game's 19152 shaders could not be translated. You can play now. Something may be missing from the picture".into()));
    }

    #[test]
    fn a_library_that_came_or_changed_after_the_preparation_is_beside_the_program_at_the_next_start() {
        let temp = tempfile::tempdir().unwrap();
        let (tools, base) = (temp.path().join("tools"), temp.path().join("base"));
        let mut config = Config::default();
        config.paths.larp_exe = tools.join(BUILDER);
        config.paths.data_dir = temp.path().join("data");
        let out = config.new_program_dir();
        for dir in [&tools.join("D3D12"), &tools.join("fsr"), &base, &out] {
            fs::create_dir_all(dir).unwrap();
        }
        let fsr = "fsr/amd_fidelityfx_loader_dx12.dll";
        for (name, data) in [(BUILDER, "MZ"), (LIBRARY, "library"), (D3D12, "new"), (fsr, "fsr")] {
            fs::write(tools.join(name), data).unwrap();
        }
        bring_libraries(&config, &base).unwrap();
        assert!(!out.join(D3D12).exists(), "nothing is made yet");
        fs::write(out.join(PROGRAM), "made").unwrap();
        fs::create_dir_all(out.join("D3D12")).unwrap();
        fs::write(out.join(D3D12), "old").unwrap();
        bring_libraries(&config, &base).unwrap();
        assert_eq!(fs::read(out.join(D3D12)).unwrap(), b"new");
        assert_eq!(fs::read(out.join(fsr)).unwrap(), b"fsr");
        // One that is not beside the builder any more stays where the game has it, and what is ours is left to the preparation.
        fs::remove_file(tools.join(fsr)).unwrap();
        bring_libraries(&config, &base).unwrap();
        assert!(out.join(fsr).is_file() && !out.join(LIBRARY).exists());
    }

    #[test]
    fn another_shader_source_is_passed_on_and_makes_the_pack_not_ready() {
        let temp = tempfile::tempdir().unwrap();
        let (game, tools, folder) = (temp.path().join("game"), temp.path().join("tools"), temp.path().join("programs"));
        for dir in [&game, &tools, &folder] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(game.join(config::GAME_EXE), "game").unwrap();
        fs::write(tools.join(BUILDER), "MZ").unwrap();
        fs::write(tools.join(LIBRARY), "library").unwrap();
        let mut config = Config::default();
        config.paths.game_dir = game;
        config.paths.larp_exe = tools.join("vodka.exe");
        config.paths.data_dir = temp.path().join("data");
        assert!(source_args(&config).unwrap().is_empty());
        let out = config.new_program_dir();
        fs::create_dir_all(out.join("D3D12")).unwrap();
        for name in [PROGRAM, LIBRARY, PACK, D3D12] {
            fs::write(out.join(name), "made").unwrap();
        }
        mark_ready(&config, None).unwrap();
        assert!(ready(&config, None));
        config.launch.shader_source = "folder".into();
        config.launch.shader_folder = temp.path().join("gone");
        assert!(source_args(&config).unwrap_err().to_string().contains("is not there"));
        config.launch.shader_folder = folder.clone();
        let args: Vec<String> = source_args(&config).unwrap().into_iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, ["--shaders-from", &folder.to_string_lossy(), "--shaders-use", "rays"]);
        assert!(!ready(&config, None), "made from the player's copy alone");
        mark_ready(&config, None).unwrap();
        assert!(ready(&config, None));
        config.launch.shader_use = "everything".into();
        assert!(!ready(&config, None), "another use of the source");
        config.launch.shader_source = "game".into();
        assert!(!ready(&config, None));
    }

    #[test]
    fn a_vodka_continued_build_is_its_program_beside_its_programs() {
        let temp = tempfile::tempdir().unwrap();
        assert!(!is_vodka_continued(temp.path()));
        fs::write(temp.path().join(VODKA_PROGRAM), "MZ").unwrap();
        assert!(!is_vodka_continued(temp.path()), "no shader-replace folder");
        fs::create_dir_all(temp.path().join("shader-replace")).unwrap();
        assert!(is_vodka_continued(temp.path()));
    }

    #[test]
    fn the_report_names_the_source_of_the_pack_without_its_folder() {
        let temp = tempfile::tempdir().unwrap();
        let mut config = Config::default();
        config.paths.data_dir = temp.path().to_path_buf();
        assert!(source_summary(&config).is_none());
        fs::create_dir_all(config.new_program_dir()).unwrap();
        let written = r#"{"schema":1,"kind":"vodka-continued","folder":"C:/Users/a/vc/shader-replace","use":"rays","counts":{"rays_taken":60,"kept_own":2}}"#;
        fs::write(config.new_program_dir().join(SOURCE), written).unwrap();
        let summary = source_summary(&config).unwrap();
        assert_eq!(summary["kind"], "vodka-continued");
        assert_eq!(summary["counts"]["kept_own"], 2);
        assert!(summary.get("folder").is_none() && pack_source(&config).unwrap().get("folder").is_some());
    }

    #[test]
    fn it_is_ready_until_something_it_was_made_from_changes() {
        let temp = tempfile::tempdir().unwrap();
        let (game, tools) = (temp.path().join("game"), temp.path().join("tools"));
        for dir in [&game, &tools] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(game.join(config::GAME_EXE), "game").unwrap();
        fs::write(tools.join(BUILDER), "MZ").unwrap();
        let mut config = Config::default();
        config.paths.game_dir = game.clone();
        config.paths.larp_exe = tools.join("vodka.exe");
        config.paths.data_dir = temp.path().join("data");
        assert!(builder(&config).is_none(), "without its library");
        fs::write(tools.join(LIBRARY), "library").unwrap();
        assert_eq!(builder(&config), Some(tools.join(BUILDER)));

        let out = config.new_program_dir();
        fs::create_dir_all(&out).unwrap();
        for name in [config::GAME_EXE, LIBRARY] {
            fs::write(out.join(name), "made").unwrap();
        }
        assert!(made(&config).is_none(), "no pack yet");
        fs::write(out.join(PACK), "pack").unwrap();
        assert!(made(&config).is_none(), "the original executable name is not a prepared program");
        fs::write(out.join(PROGRAM), "made").unwrap();
        assert!(made(&config).is_none(), "Windows would find no Direct3D 12 beside it");
        fs::create_dir(out.join("D3D12")).unwrap();
        fs::write(out.join(D3D12), "runtime").unwrap();
        assert_eq!(made(&config), Some(out.join(PROGRAM)));
        assert!(!ready(&config, Some("RX")));
        mark_ready(&config, Some("RX")).unwrap();
        assert!(ready(&config, Some("RX")) && !ready(&config, Some("RTX")));
        fs::write(tools.join(LIBRARY), "a newer library").unwrap();
        assert!(!ready(&config, Some("RX")));
        mark_ready(&config, Some("RX")).unwrap();
        unmark(&config);
        assert!(!ready(&config, Some("RX")));
        let aside = set_aside(&config).unwrap();
        assert!(aside.join(PACK).is_file() && !out.exists());
    }
}
