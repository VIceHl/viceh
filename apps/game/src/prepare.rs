// SPDX-License-Identifier: GPL-3.0-or-later
//! Preparation flow adapted from the native launcher in Vodka Continued.
//! The base program, shader maker and pack tool were contributed by Ibn_razzi:
//! https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/a6283edbb1a3fde3354647f7a74f2a1f6b9d03b1
//! Launcher staging and progress were contributed by ClemEsBot1:
//! https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/d2f03b64da16f63a679ca2e7eb2eed7c1d251f1e
//! https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/051cdf312eb89384f1f54b928fa35287fd4b7543
use std::collections::{HashMap, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use hustler_pc::system::program;
use hustler_pc::title;
use hustler_prepare::list;
use hustler_prepare::pack::{PackFailure, PackPaths};
use hustler_prepare::source::{self, Choice, Counts, Family, Source, Use};
use hustler_prepare::ScanProgress;

const STATE_NAME: &str = ".prepare-manifest";
/// Beside the pack: which source of programs it was made from, for the launcher and the diagnostic report.
const SOURCE_NAME: &str = "render.pack.source.json";
/// What the collection run draws with, in its own data folder.
const EMPTY_PACK: &str = "empty.pack";
/// So many pipelines the game creates at least when both its lots were recorded (some 84,000 in a run, 60,700 before its menu). The list only says
/// what is compiled before play: the pack has every program with a short one as well, and the report says that it is short.
const FULL_COLLECTION: usize = 80_000;
/// What the program loads from its own folder, the same list the archive is packed by.
const RUNTIME_FILES: &str = include_str!("../runtime-files.txt");
/// The list of pipelines this program was built with. Empty if its source had none.
const PIPELINES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pipelines.list.z"));
/// In the manifest once a collection run came to its own end. Another one would record the same again; the second lot comes when somebody plays.
const COLLECTED: &str = "collected";
static CANCELLED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy)]
enum Failure {
    Unsupported,
    Io,
    Processing,
    Canceled,
    ResumeMismatch,
    /// Files of the download are not beside hustler.exe, or Windows lacks what the program needs of it. The text says what to do.
    Incomplete,
}

struct Reporter {
    stdout: Mutex<std::io::Stdout>,
    cancel: &'static AtomicBool,
}

impl Reporter {
    fn event(&self, value: serde_json::Value) -> bool {
        if self.cancel.load(Ordering::Acquire) {
            return false;
        }
        let line = match serde_json::to_vec(&value) {
            Ok(line) => line,
            Err(_) => {
                self.cancel.store(true, Ordering::Release);
                return false;
            }
        };
        let mut stdout = self.stdout.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if stdout.write_all(&line).and_then(|()| stdout.write_all(b"\n")).and_then(|()| stdout.flush()).is_err() {
            self.cancel.store(true, Ordering::Release);
            return false;
        }
        true
    }

    fn stage(&self, stage: &str, state: &str) -> bool {
        self.event(serde_json::json!({"schema":1,"event":"stage","stage":stage,"state":state}))
    }

    fn progress(&self, stage: &str, done: u64, total: Option<u64>, unit: &str) -> bool {
        self.event(serde_json::json!({"schema":1,"event":"progress","stage":stage,"done":done,"total":total,"unit":unit}))
    }
}

#[cfg(windows)]
unsafe extern "system" fn console_control(kind: u32) -> windows_sys::core::BOOL {
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT};
    if matches!(kind, CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT) {
        CANCELLED.store(true, Ordering::Release);
        1
    } else {
        0
    }
}

pub fn run(args: &[std::ffi::OsString]) -> ExitCode {
    // The translator and the program maker need far more stack than the main thread's 1 MiB.
    let args = args.to_vec();
    match std::thread::Builder::new().stack_size(256 << 20).spawn(move || run_here(&args)) {
        Ok(worker) => worker.join().unwrap_or(ExitCode::from(5)),
        Err(e) => {
            eprintln!("starting the preparation thread: {e}");
            ExitCode::from(4)
        }
    }
}

fn run_here(args: &[std::ffi::OsString]) -> ExitCode {
    CANCELLED.store(false, Ordering::Release);
    #[cfg(windows)]
    unsafe {
        let _ = windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(console_control), 1);
    }
    let options = match parse_args(args) {
        Ok(options) => options,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::from(2);
        }
    };
    let reporter = Reporter { stdout: Mutex::new(std::io::stdout()), cancel: &CANCELLED };
    match prepare(&options, &reporter) {
        Ok(()) => ExitCode::SUCCESS,
        Err((why, code)) => {
            eprintln!("{why}");
            let code = match code {
                Failure::Unsupported => 3,
                Failure::Io => 4,
                Failure::Processing => 5,
                Failure::Canceled => 6,
                Failure::ResumeMismatch => 7,
                Failure::Incomplete => 8,
            };
            ExitCode::from(code)
        }
    }
}

/// Another source of programs, as the command line names it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ShaderArgs {
    from: PathBuf,
    use_: String,
    only: Option<String>,
    not: Option<String>,
}

impl ShaderArgs {
    /// The choice it names: the source read, the list of this program, `--only` and `--not`.
    fn choice(&self) -> Result<Choice, String> {
        Ok(Choice {
            source: Source::read(&self.from)?,
            use_: Use::parse(&self.use_)?,
            only: self.only.as_deref().map(source::parse_hashes).transpose()?,
            not: self.not.as_deref().map(source::parse_hashes).transpose()?.unwrap_or_default(),
            list: source::parse_list(source::LIST)?,
        })
    }

    /// The same as options of `prepare-shard`.
    fn shard_args(&self) -> Vec<std::ffi::OsString> {
        let mut out: Vec<std::ffi::OsString> = vec!["--source".into(), self.from.clone().into(), "--use".into(), self.use_.clone().into()];
        for (key, value) in [("--only", &self.only), ("--not", &self.not)] {
            if let Some(value) = value {
                out.extend([key.into(), value.into()]);
            }
        }
        out
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Options {
    game: PathBuf,
    out: PathBuf,
    /// The folder the game is played with (`LARP_CACHE_DIR`): what the driver compiles goes there. Without it, into the one under `out`.
    cache: Option<PathBuf>,
    offline: bool,
    program_name: String,
    shaders: Option<ShaderArgs>,
}

const USAGE: &str = "hustler prepare --game <folder> --out <folder> [--cache <folder>] [--shaders-from <folder> [--shaders-use rays|everything] [--only HASH,...] [--not HASH,...]]";

fn parse_args(args: &[std::ffi::OsString]) -> Result<Options, String> {
    let mut game = None;
    let mut out = None;
    let mut cache = None;
    let mut offline = false;
    let mut program_name = String::from("viceh.exe");
    let (mut from, mut use_, mut only, mut not) = (None, None, None, None);
    let mut at = 0;
    while at < args.len() {
        let key = args[at].to_string_lossy();
        if key == "--without-title-runs" {
            offline = true;
            at += 1;
            continue;
        }
        let Some(value) = args.get(at + 1) else { return Err(format!("missing value for {key}")) };
        match key.as_ref() {
            "--game" => game = Some(PathBuf::from(value)),
            "--out" => out = Some(PathBuf::from(value)),
            "--cache" => cache = Some(PathBuf::from(value)),
            "--program-name" => {
                let name = value.to_string_lossy().into_owned();
                if !name.ends_with(".exe") || name.contains(['/', '\\']) {
                    return Err("--program-name: a file name ending in .exe".into());
                }
                program_name = name;
            }
            "--shaders-from" => from = Some(PathBuf::from(value)),
            "--shaders-use" => {
                let word = value.to_string_lossy().into_owned();
                Use::parse(&word)?;
                use_ = Some(word);
            }
            "--only" => only = Some(value.to_string_lossy().into_owned()),
            "--not" => not = Some(value.to_string_lossy().into_owned()),
            _ => return Err(format!("unknown prepare option: {key}")),
        }
        at += 2;
    }
    for text in [&only, &not].into_iter().flatten() {
        source::parse_hashes(text)?;
    }
    let shaders = match from {
        Some(from) => Some(ShaderArgs { from, use_: use_.unwrap_or_else(|| Use::Rays.name().to_owned()), only, not }),
        None if use_.is_some() || only.is_some() || not.is_some() => return Err("--shaders-use, --only and --not need --shaders-from".into()),
        None => None,
    };
    Ok(Options { game: game.ok_or(USAGE)?, out: out.ok_or(USAGE)?, cache, offline, program_name, shaders })
}

fn prepare(options: &Options, reporter: &Reporter) -> Result<(), (String, Failure)> {
    let (game, out, offline, program_name) = (options.game.as_path(), options.out.as_path(), options.offline, options.program_name.as_str());
    // Read at the start: a folder that holds no programs is said before anything takes time.
    let choice = options.shaders.as_ref().map(ShaderArgs::choice).transpose().map_err(|e| (format!("the shader source: {e}"), Failure::Io))?;
    let own = std::env::current_exe().map_err(|e| (e.to_string(), Failure::Io))?;
    let home = own.parent().ok_or_else(|| ("hustler's folder is unknown".into(), Failure::Io))?;
    runtime_files_there(home)?;
    if !reporter.stage("validate", "started") {
        return Err(("canceled".into(), Failure::Canceled));
    }
    let game_exe = game.join(title::PROGRAM);
    let game_bytes = std::fs::read(&game_exe).map_err(|e| (format!("{}: {e}", game_exe.display()), Failure::Io))?;
    let game_hash = blake3::hash(&game_bytes);
    if game_hash.to_hex().as_str() != title::BUILD {
        return Err((format!("{} is not an accepted game build", game_exe.display()), Failure::Unsupported));
    }
    let missing = program::cpp_runtime_missing(&game_bytes, &program::windows_has).map_err(|e| (e, Failure::Processing))?;
    if !missing.is_empty() {
        return Err((cpp_runtime_text(&missing), Failure::Incomplete));
    }
    std::fs::create_dir_all(out).map_err(|e| (format!("{}: {e}", out.display()), Failure::Io))?;
    let manifest_path = out.join(STATE_NAME);
    let shaders = game.join("shaders.rpf");
    let shader_hash = hash_file(&shaders)?;
    let input_hash = blake3::hash(format!("{}:{shader_hash}", game_hash.to_hex()).as_bytes()).to_hex().to_string();
    let mut manifest = load_manifest(&manifest_path, &input_hash)?;
    if !reporter.stage("validate", "completed") {
        return Err(("canceled".into(), Failure::Canceled));
    }

    if !reporter.stage("program", "started") {
        return Err(("canceled".into(), Failure::Canceled));
    }
    let program_path = out.join(program_name);
    let made = program::make(&game_bytes, *game_hash.as_bytes(), "", &program::windows_has)
        .map_err(|e| (e, Failure::Processing))?;
    atomic_write(&program_path, &made.bytes)?;
    bring_runtime_files(home, out)?;
    manifest.insert("program".to_owned(), blake3::hash(&made.bytes).to_hex().to_string());
    manifest.insert("library".to_owned(), hash_file(&out.join("hustler_game.dll"))?);
    save_manifest(&manifest_path, &manifest)?;
    if !reporter.stage("program", "completed") {
        return Err(("canceled".into(), Failure::Canceled));
    }

    if !reporter.stage("containers", "started") {
        return Err(("canceled".into(), Failure::Canceled));
    }
    let containers = out.join("cache").join("containers.bin");
    let scan = hustler_prepare::extract_containers(game, &containers, reporter.cancel, |p: ScanProgress| {
        reporter.progress("containers", p.files, None, "files")
    })
    .map_err(|e| (e, if reporter.cancel.load(Ordering::Acquire) { Failure::Canceled } else { Failure::Processing }))?;
    if reporter.cancel.load(Ordering::Acquire) {
        return Err(("canceled".into(), Failure::Canceled));
    }
    if scan.unique_containers == 0 {
        return Err(("no shader containers were found under the game folder".into(), Failure::Unsupported));
    }
    manifest.insert("containers".to_owned(), hash_file(&containers)?);
    manifest.insert("input".to_owned(), input_hash);
    save_manifest(&manifest_path, &manifest)?;
    if !reporter.stage("containers", "completed") {
        return Err(("canceled".into(), Failure::Canceled));
    }

    let pipelines_dir = out.join("cache").join("pipelines").join("pc");
    let pipelines = pipelines_dir.join("created.bin");
    let recorded = count_records(&pipelines, b"VICPSOS1").unwrap_or(0);
    let collected = recorded >= FULL_COLLECTION || (recorded > 0 && manifest.contains_key(COLLECTED));
    // The list this program brings does for the run that would record one. Without it, or if it is not in order, that run is made.
    let shipped = shipped(PIPELINES).unwrap_or_else(|why| {
        eprintln!("the list of pipelines: {why}; they are recorded instead");
        None
    });
    let collected = collected || shipped.is_some();
    if offline && !collected {
        return Err(("no collected pipelines in the cache; collecting starts the title, so run this without --without-title-runs".into(), Failure::Processing));
    }
    if !collected {
        let data = out.join("collect-data");
        std::fs::create_dir_all(&data).map_err(|e| (format!("{}: {e}", data.display()), Failure::Io))?;
        // A pack of its own: the renderer does not write down what the list beside its pack names, and a run that breaks off must not leave an
        // empty pack where the finished one belongs.
        let pack = data.join(EMPTY_PACK);
        write_empty_pack(&pack)?;
        if !reporter.stage("collect_pipelines", "started") {
            return Err(("canceled".into(), Failure::Canceled));
        }
        // The game shows nothing in this run, and without a word that looks stuck.
        let window = hustler_pc::panels::Collection::open();
        // No person is needed: -skipToIIS takes the title past its start screen, and the run closes itself once no new pipeline came for 20 s.
        let mut child = Command::new(&program_path)
            .arg("-skipToIIS")
            .env("LARP_GAME_DIR", game)
            .env("LARP_DATA_DIR", &data)
            .env("LARP_CACHE_DIR", out.join("cache"))
            .env("LARP_PC_RENDER_PACK", pack)
            .env("LARP_PC_RENDER_WAIT", "0")
            .env("LARP_PC_RENDER_KEEP", "1")
            .env("LARP_NO_MODS", "1")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| (format!("starting the collection run: {e}"), Failure::Processing))?;
        let waited = wait_collect(&mut child, reporter, &pipelines, &window);
        drop(window);
        if let Err((_, Failure::Canceled)) = &waited {
            drop_collection(&data, &pipelines);
        }
        waited?;
        if count_records(&pipelines, b"VICPSOS1").unwrap_or(0) == 0 {
            return Err(("the collection run recorded no pipeline".into(), Failure::Processing));
        }
        manifest.insert(COLLECTED.to_owned(), "yes".to_owned());
        save_manifest(&manifest_path, &manifest)?;
        if !reporter.stage("collect_pipelines", "completed") {
            return Err(("canceled".into(), Failure::Canceled));
        }
    } else {
        let _ = reporter.stage("collect_pipelines", "skipped");
    }

    // What the game met while it was played comes in as well: a pipeline in no list, a program the pack did not have.
    let played = play_cache(options).join("pipelines").join("pc");
    let mut folders = vec![pipelines_dir.as_path()];
    if played != pipelines_dir {
        folders.push(&played);
    }
    let wanted: Vec<_> = folders.iter().map(|folder| folder.join("programs-wanted.bin")).filter(|file| file.is_file()).collect();
    for file in &wanted {
        merge_containers(&containers, file)?;
    }
    if !wanted.is_empty() {
        manifest.insert("containers".to_owned(), hash_file(&containers)?);
        save_manifest(&manifest_path, &manifest)?;
    }
    let final_pipelines = out.join("render.pipelines");
    let list_version = shipped.as_ref().map(|(version, _)| *version);
    let mut lists: Vec<_> = shipped.into_iter().map(|(_, records)| records).collect();
    for file in folders.iter().map(|folder| folder.join("created.bin")).filter(|file| file.is_file()) {
        lists.push(std::fs::read(&file).map_err(|e| (format!("{}: {e}", file.display()), Failure::Io))?);
    }
    // (A program this copy of the game does not have: the pack would lack it, and the pipeline could not be made.)
    let (pipeline_bytes, unknown) = list::with_programs(&merge_lists(&lists)?, &containers).map_err(|e| (e, Failure::Io))?;
    let known = split_records(&pipeline_bytes)?.len();
    atomic_write(&final_pipelines, &pipeline_bytes)?;
    manifest.insert("pipelines".to_owned(), blake3::hash(&pipeline_bytes).to_hex().to_string());
    save_manifest(&manifest_path, &manifest)?;

    if !reporter.stage("pack", "started") {
        return Err(("canceled".into(), Failure::Canceled));
    }
    let adapter = hustler_prepare::pack::detected_adapter().map_err(|e| (e, Failure::Processing))?;
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let found = hustler_prepare::pack::programs(&containers).map_err(|e| (e, Failure::Io))?;
    if found.all.is_empty() {
        return Err(("no program the renderer can use was found in the game's shaders".into(), Failure::Unsupported));
    }
    let paths = PackPaths {
        containers,
        programs: out.join("cache").join("programs"),
        views: out.join("no-replacements"),
        compiled: out.join("no-replacements"),
        output: out.join("render.pack"),
        work: out.join("pack-work"),
    };
    // (Single programs are of use to a later preparation as long as the translator and the card stay the same.)
    let translator = format!("{}:{:08x}:{:08x}", blake3::Hash::from(hustler_prepare::pack::translator_identity()).to_hex(), adapter.0, adapter.1);
    if manifest.get("translator") != Some(&translator) {
        let _ = std::fs::remove_dir_all(&paths.work);
        manifest.insert("translator".to_owned(), translator);
        save_manifest(&manifest_path, &manifest)?;
    }
    let family = Family::of_vendor(adapter.0);
    let shaders = options.shaders.as_ref().zip(choice.as_ref());
    let parts = parts_folder(out, choice.as_ref(), family).join(shard_cache_key(&own, &paths, adapter)?);
    let mut report = build_pack_sharded(&parts, &paths, &found.all, workers, reporter, shaders)?;
    if !found.unreadable.is_empty() {
        report.failures.push(PackFailure { reason: "a shader of the game does not read".into(), entries: found.unreadable });
    }
    let missing = hustler_prepare::pack::missing(&paths.output, &found.all).map_err(|e| (e, Failure::Io))?;
    if let Some((unexplained, first)) = unexplained(&missing, &report.failures) {
        // (No pack is better than one that looks whole: what is translated stays, so that the next preparation takes little.)
        let _ = std::fs::remove_file(&paths.output);
        let _ = std::fs::remove_dir_all(&parts);
        return Err((format!("the shader pack lacks {unexplained} of the game's {} programs, {first:016x} among them", found.all.len()), Failure::Processing));
    }
    let source = source_record(shaders, &report.counts);
    atomic_write(&out.join(SOURCE_NAME), source.to_string().as_bytes())?;
    manifest.insert("pack".to_owned(), hash_file(&paths.output)?);
    manifest.insert("shader_source".to_owned(), source["kind"].as_str().unwrap_or_default().to_owned());
    save_manifest(&manifest_path, &manifest)?;
    drop_parts(out);
    if !reporter.stage("pack", "completed") {
        return Err(("canceled".into(), Failure::Canceled));
    }
    if offline {
        if !reporter.stage("compile_pipelines", "skipped") {
            return Err(("canceled".into(), Failure::Canceled));
        }
    } else {
        if !reporter.stage("compile_pipelines", "started") {
            return Err(("canceled".into(), Failure::Canceled));
        }
        let data = out.join("collect-data");
        std::fs::create_dir_all(&data).map_err(|e| (format!("{}: {e}", data.display()), Failure::Io))?;
        let told = data.join("compiled.txt");
        let _ = std::fs::remove_file(&told);
        let mut child = Command::new(&program_path)
            .env("LARP_GAME_DIR", game)
            .env("LARP_DATA_DIR", &data)
            .env("VICEH_COMPILE_TOLD", &told)
            .env("LARP_CACHE_DIR", play_cache(options))
            .env_remove("LARP_PC_RENDER_PACK")
            .env("LARP_PC_RENDER_COMPILE", workers.to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| (format!("starting pipeline compilation: {e}"), Failure::Processing))?;
        let waited = wait_compile(&mut child, reporter, &told);
        let _ = std::fs::remove_file(&told);
        waited?;
        if !reporter.stage("compile_pipelines", "completed") {
            return Err(("canceled".into(), Failure::Canceled));
        }
    }
    let failures: Vec<_> = report.failures.iter().map(|failure| serde_json::json!({"reason":failure.reason,"entries":failure.entries})).collect();
    if !reporter.event(serde_json::json!({"schema":1,"event":"complete","out":out,"programs":report.programs,"programs_of_game":found.all.len(),"programs_missing":missing.len(),"containers_other":found.others,"pipelines":known,"pipelines_full":known >= FULL_COLLECTION,"pipelines_unknown":unknown,"pipelines_list":list_version,"pack_bytes":report.bytes,"adapter":{"vendor":adapter.0,"device":adapter.1},"joined_keys":report.joined_keys,"shader_source":source,"translation_failures":failures})) {
        return Err(("canceled".into(), Failure::Canceled));
    }
    Ok(())
}

/// What the compiling process wrote down: pipelines made and to make, and the part of the work that is done.
fn compiled(text: &str) -> Option<(u64, u64, f64)> {
    let numbers = text.strip_suffix('\n')?.split(' ').map(|n| n.parse::<u64>().ok()).collect::<Option<Vec<_>>>()?;
    let [made, missing, done, work] = numbers[..] else { return None };
    (work > 0).then(|| (made.min(missing), missing, done.min(work) as f64 / work as f64))
}

/// Waits for the process that compiles, and passes on how far it is.
fn wait_compile(child: &mut Child, reporter: &Reporter, told: &Path) -> Result<(), (String, Failure)> {
    const STAGE: &str = "compile_pipelines";
    // Until it says something the seconds are reported, every two seconds, so that a closed stdout is noticed there too.
    let started = std::time::Instant::now();
    let mut reported = started;
    loop {
        if reporter.cancel.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(("canceled".into(), Failure::Canceled));
        }
        match std::fs::read_to_string(told).ok().as_deref().and_then(compiled) {
            Some((made, missing, part)) => {
                if !reporter.event(serde_json::json!({"schema":1,"event":"progress","stage":STAGE,"done":made,"total":missing,"unit":"pipelines","part":part})) {
                    continue;
                }
            }
            None if reported.elapsed() >= Duration::from_secs(2) => {
                reported = std::time::Instant::now();
                if !reporter.progress(STAGE, started.elapsed().as_secs(), None, "seconds") {
                    continue;
                }
            }
            None => {}
        }
        if let Some(status) = child.try_wait().map_err(|e| (e.to_string(), Failure::Processing))? {
            if !status.success() {
                return Err((format!("{STAGE} process exited with {status}"), Failure::Processing));
            }
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// The collection run is over so long after its first record, whatever still comes.
const MOST: Duration = Duration::from_secs(180);

/// Waits for a collection run. When it has given what it will ([`enough`]) its window is asked to close (not killed); a run still there 30 s
/// later is stopped. It is stopped as well when the preparation is, or when the player closes `window`.
fn wait_collect(child: &mut Child, reporter: &Reporter, watched: &Path, window: &hustler_pc::panels::Collection) -> Result<(), (String, Failure)> {
    const GRACE: Duration = Duration::from_secs(30);
    // (Whoever stops it does not want to wait: what it wrote down is whole as far as it goes, and the rest is cut off.)
    const STOP_GRACE: Duration = Duration::from_secs(3);
    // Without a single record by then the game does not get anywhere.
    const LIMIT: Duration = Duration::from_secs(600);
    let ask = |child: &Child| {
        let _ = Command::new("taskkill").arg("/PID").arg(child.id().to_string()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    };
    let mut seen = Seen::default();
    seen.look(watched);
    // An earlier run's records: this one may have nothing to add to them, and then it writes nothing.
    let had = seen.count > 0;
    window.found(seen.count);
    let began = std::time::Instant::now();
    let mut last_change = began;
    let mut first: Option<std::time::Instant> = None;
    let mut asked: Option<std::time::Instant> = None;
    loop {
        if window.closed() {
            reporter.cancel.store(true, Ordering::Release);
        }
        if reporter.cancel.load(Ordering::Acquire) {
            ask(child);
            let stops = std::time::Instant::now();
            while stops.elapsed() < STOP_GRACE && matches!(child.try_wait(), Ok(None)) {
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(("canceled".into(), Failure::Canceled));
        }
        // (What an earlier run left is there from the start: only what comes to it counts.)
        if seen.look(watched) {
            first.get_or_insert_with(std::time::Instant::now);
            last_change = std::time::Instant::now();
            window.found(seen.count);
            if !reporter.progress("collect_pipelines", seen.count, None, "pipelines") {
                reporter.cancel.store(true, Ordering::Release);
            }
        }
        if let Some(status) = child.try_wait().map_err(|e| (e.to_string(), Failure::Processing))? {
            return if asked.is_some() { Ok(()) } else { Err((format!("the collection run ended early: {status}"), Failure::Processing)) };
        }
        let full = seen.count >= FULL_COLLECTION as u64;
        let over = enough(full, first.map(|at| at.elapsed()), last_change.elapsed()) || (had && began.elapsed() >= MOST);
        if asked.is_none() && over {
            ask(child);
            asked = Some(std::time::Instant::now());
        }
        if let Some(when) = asked
            && when.elapsed() >= GRACE
        {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(());
        }
        if first.is_none() && began.elapsed() >= LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(("the collection run recorded no pipeline in ten minutes".into(), Failure::Processing));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// The records of a list that grows, counted without reading the whole of it each time.
#[derive(Default)]
struct Seen {
    /// Up to here all records are whole.
    at: u64,
    count: u64,
}

impl Seen {
    /// Whether more whole records are there than the last time.
    fn look(&mut self, path: &Path) -> bool {
        self.read(path).unwrap_or(false)
    }

    fn read(&mut self, path: &Path) -> std::io::Result<bool> {
        const TAG: &[u8; 8] = b"VICPSOS1";
        let mut file = std::fs::File::open(path)?;
        if self.at == 0 {
            let mut tag = [0; 8];
            file.read_exact(&mut tag)?;
            if tag != *TAG {
                return Ok(false);
            }
            self.at = TAG.len() as u64;
        }
        file.seek(SeekFrom::Start(self.at))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let (count, whole) = whole_records(&bytes);
        self.at += whole as u64;
        self.count += count as u64;
        Ok(count > 0)
    }
}

/// How many whole records these bytes begin with, and how long those are.
fn whole_records(bytes: &[u8]) -> (usize, usize) {
    let (mut rest, mut count) = (bytes, 0);
    while let Some((len, tail)) = rest.split_first_chunk::<4>()
        && let Some((_, more)) = tail.split_at_checked(u32::from_le_bytes(*len) as usize)
    {
        rest = more;
        count += 1;
    }
    (count, bytes.len() - rest.len())
}

/// Leaves nothing half made behind a collection run that was stopped: its own data folder goes, and the list keeps its whole records, so that the
/// next one adds to them.
fn drop_collection(data: &Path, list: &Path) {
    let mut seen = Seen::default();
    seen.look(list);
    if seen.at > 0
        && let Ok(file) = std::fs::OpenOptions::new().write(true).open(list)
        && file.metadata().is_ok_and(|meta| meta.len() > seen.at)
    {
        let _ = file.set_len(seen.at);
    }
    // (Windows lets go of a stopped program's files a moment later.)
    for _ in 0..20 {
        if std::fs::remove_dir_all(data).is_ok() || !data.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Whether the collection run has given what it will. The game creates its pipelines in two lots, before its menu and when its world loads.
/// With both, 20 s without a new one are enough. With less the second lot may still come, on a slow disk late, so it gets a minute; and
/// three minutes after the first record it is over in any case.
fn enough(full: bool, since_first: Option<Duration>, quiet: Duration) -> bool {
    let Some(since_first) = since_first else { return false };
    quiet >= Duration::from_secs(if full { 20 } else { 60 }) || since_first >= MOST
}

/// Where the game looks for compiled pipelines when it is played.
fn play_cache(options: &Options) -> PathBuf {
    options.cache.clone().unwrap_or_else(|| options.out.join("cache"))
}

fn write_empty_pack(path: &Path) -> Result<(), (String, Failure)> {
    let mut bytes = b"HUSTLER2".to_vec();
    bytes.extend(0u32.to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    atomic_write(path, &bytes)
}

fn count_records(path: &Path, tag: &[u8; 8]) -> Result<usize, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let Some(records) = bytes.strip_prefix(tag) else { return Err(format!("{} has an unknown header", path.display())) };
    Ok(whole_records(records).0)
}

fn merge_containers(target: &Path, source: &Path) -> Result<(), (String, Failure)> {
    let read = |path: &Path| -> Result<Vec<Vec<u8>>, (String, Failure)> {
        let bytes = std::fs::read(path).map_err(|e| (format!("{}: {e}", path.display()), Failure::Io))?;
        let Some(mut rest) = bytes.strip_prefix(b"VICPSHD1") else { return Err((format!("{} has an unknown header", path.display()), Failure::Processing)) };
        let mut out = Vec::new();
        while let Some((len, tail)) = rest.split_first_chunk::<4>()
            && let Some((record, more)) = tail.split_at_checked(u32::from_le_bytes(*len) as usize)
        {
            out.push(record.to_vec());
            rest = more;
        }
        Ok(out)
    };
    let existing = read(target)?;
    let mut hashes: std::collections::HashSet<_> = existing.iter().map(|b| blake3::hash(b)).collect();
    let mut file = OpenOptions::new().append(true).open(target).map_err(|e| (format!("{}: {e}", target.display()), Failure::Io))?;
    for record in read(source)? {
        if hashes.insert(blake3::hash(&record)) {
            let len = u32::try_from(record.len()).map_err(|_| ("shader container exceeds supported size".into(), Failure::Processing))?;
            file.write_all(&len.to_le_bytes()).and_then(|()| file.write_all(&record)).map_err(|e| (format!("{}: {e}", target.display()), Failure::Io))?;
        }
    }
    file.flush().map_err(|e| (format!("{}: {e}", target.display()), Failure::Io))
}

/// The paths of the list with that word before them.
fn runtime_files(word: &str) -> impl Iterator<Item = PathBuf> {
    RUNTIME_FILES.lines().filter_map(move |line| line.strip_prefix(word)?.strip_prefix(' ')).map(|path| path.trim().split('/').collect())
}

/// Says all that is missing at once, before anything takes time.
fn runtime_files_there(home: &Path) -> Result<(), (String, Failure)> {
    let missing: Vec<_> = runtime_files("needed").filter(|file| !home.join(file).is_file()).map(|file| file.display().to_string()).collect();
    if missing.is_empty() {
        return Ok(());
    }
    // (The archive does not bring the libraries of others along.)
    if missing.iter().all(|file| Path::new(file).components().count() > 1) {
        return Err((format!("These libraries are missing beside hustler.exe: {}. The launcher gets them under Libraries.", missing.join(", ")), Failure::Incomplete));
    }
    Err((format!("These files are missing beside hustler.exe: {}. Unpack the whole VIceH download again.", missing.join(", ")), Failure::Incomplete))
}

/// (Read by the launcher as well, `launcher/src/backend-text.ts`.)
fn cpp_runtime_text(missing: &[String]) -> String {
    format!(
        "Windows lacks the Microsoft Visual C++ runtime (x64) that the game needs: {}. Install it from https://aka.ms/vc14/vc_redist.x64.exe, then prepare again.",
        missing.join(", ")
    )
}

/// Brings what the program loads from its own folder there, and looks at each file once it lies there.
fn bring_runtime_files(home: &Path, out: &Path) -> Result<(), (String, Failure)> {
    runtime_files_there(home)?;
    let of = |path: &Path, e: std::io::Error| (format!("{}: {e}", path.display()), Failure::Io);
    let there = |file: &PathBuf| home.join(file).is_file();
    for file in runtime_files("needed").chain(runtime_files("optional").chain(runtime_files("licence")).filter(there)) {
        let (from, to) = (home.join(&file), out.join(&file));
        let bytes = std::fs::read(&from).map_err(|e| of(&from, e))?;
        // (One that is there already stays: another program may have it open.)
        if std::fs::read(&to).is_ok_and(|there| there == bytes) {
            continue;
        }
        atomic_write(&to, &bytes)?;
        if std::fs::read(&to).map_err(|e| of(&to, e))? != bytes {
            return Err((format!("{} is not what was copied from {}", to.display(), from.display()), Failure::Io));
        }
    }
    Ok(())
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), (String, Failure)> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| (format!("{}: {e}", parent.display()), Failure::Io))?;
    }
    let temp = path.with_extension("new");
    std::fs::write(&temp, bytes).map_err(|e| (format!("{}: {e}", temp.display()), Failure::Io))?;
    std::fs::rename(&temp, path).map_err(|e| (format!("{}: {e}", path.display()), Failure::Io))
}

fn hash_file(path: &Path) -> Result<String, (String, Failure)> {
    let mut file = File::open(path).map_err(|e| (format!("{}: {e}", path.display()), Failure::Io))?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf).map_err(|e| (format!("{}: {e}", path.display()), Failure::Io))?;
        if n == 0 { break }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

fn load_manifest(path: &Path, game_hash: &str) -> Result<HashMap<String, String>, (String, Failure)> {
    let mut values = HashMap::new();
    if path.exists() {
        let text = std::fs::read_to_string(path).map_err(|e| (format!("{}: {e}", path.display()), Failure::Io))?;
        for line in text.lines() {
            if let Some((key, value)) = line.split_once('=') { values.insert(key.to_owned(), value.to_owned()); }
        }
        if values.get("schema").is_some_and(|v| v != "1") || values.get("game").is_some_and(|v| v != game_hash) {
            return Err(("output manifest belongs to another game build or schema; choose a new output folder".into(), Failure::ResumeMismatch));
        }
    }
    values.insert("schema".into(), "1".into());
    values.insert("game".into(), game_hash.to_owned());
    Ok(values)
}

fn save_manifest(path: &Path, values: &HashMap<String, String>) -> Result<(), (String, Failure)> {
    let mut keys: Vec<_> = values.keys().collect();
    keys.sort();
    let text = keys.into_iter().map(|key| format!("{key}={}\n", values[key])).collect::<String>();
    atomic_write(path, text.as_bytes())
}

/// Shard processes run at once. Each translates its own pipeline records, so a crash ends one shard only.
const SHARDS_AT_ONCE: usize = 2;
/// No program takes the translator nearly as long (most take milliseconds): one that does is left out, and named.
const MOST_FOR_ONE: Duration = Duration::from_secs(120);
/// A part ends with this when it met such a program. Its hash stands in `<part>.stuck`, which stays: the next preparation does not wait for it again.
const STUCK: u8 = 9;

/// The pipeline records of a list (VICPSOS1), each without its length.
fn split_records(list: &[u8]) -> Result<Vec<&[u8]>, (String, Failure)> {
    let Some(mut rest) = list.strip_prefix(b"VICPSOS1") else {
        return Err(("pipeline list has an unknown header".into(), Failure::Processing));
    };
    let mut out = Vec::new();
    while let Some((len, tail)) = rest.split_first_chunk::<4>()
        && let Some((record, more)) = tail.split_at_checked(u32::from_le_bytes(*len) as usize)
    {
        out.push(record);
        rest = more;
    }
    Ok(out)
}

/// A pipeline list holding the given records.
/// Every record of `lists` once, in the order they come.
fn merge_lists(lists: &[Vec<u8>]) -> Result<Vec<u8>, (String, Failure)> {
    let mut seen = std::collections::HashSet::new();
    let mut all = Vec::new();
    for list in lists {
        all.extend(split_records(list)?.into_iter().filter(|record| seen.insert(*record)));
    }
    Ok(shard_list(&all))
}

fn shard_list(records: &[&[u8]]) -> Vec<u8> {
    let mut bytes = b"VICPSOS1".to_vec();
    for record in records {
        bytes.extend((record.len() as u32).to_le_bytes());
        bytes.extend_from_slice(record);
    }
    bytes
}

/// How many programs the pack lacks without a word why, and the first of them. (One that does not translate is named among the failures.)
fn unexplained(missing: &[(u64, u8)], failures: &[PackFailure]) -> Option<(usize, u64)> {
    let named: std::collections::HashSet<&str> =
        failures.iter().filter(|f| !f.reason.starts_with("(note)")).flat_map(|f| &f.entries).filter_map(|entry| entry.get(..16)).collect();
    let mut left = missing.iter().map(|m| m.0).filter(|hash| !named.contains(format!("{hash:016x}").as_str()));
    left.next().map(|first| (1 + left.count(), first))
}

fn shard_cache_key(builder: &Path, paths: &PackPaths, adapter: (u32, u32)) -> Result<String, (String, Failure)> {
    let key = format!("{}:{}:{:08x}:{:08x}", hash_file(builder)?, hash_file(&paths.containers)?, adapter.0, adapter.1);
    Ok(blake3::hash(key.as_bytes()).to_hex().to_string())
}

/// What the pack was made from: `game` alone, or another source with how it was used and what it gave.
fn source_record(shaders: Option<(&ShaderArgs, &Choice)>, counts: &Counts) -> serde_json::Value {
    match shaders {
        None => serde_json::json!({"schema":1,"kind":"game"}),
        Some((args, choice)) => serde_json::json!({
            "schema": 1,
            "kind": choice.source.kind.name(),
            "folder": choice.source.folder,
            "use": choice.use_.name(),
            "only": args.only,
            "not": args.not,
            "counts": counts_json(counts),
        }),
    }
}

fn counts_json(c: &Counts) -> serde_json::Value {
    serde_json::json!({
        "rays_taken": c.rays_taken,
        "others_taken": c.others_taken,
        "known_bad_skipped": c.known_bad_skipped,
        "experimental_taken": c.experimental_taken,
        "kept_own": c.kept_own,
        "left_out": c.left_out,
    })
}

fn counts_of(value: &serde_json::Value) -> Counts {
    let n = |key: &str| value[key].as_u64().unwrap_or(0) as usize;
    Counts {
        rays_taken: n("rays_taken"),
        others_taken: n("others_taken"),
        known_bad_skipped: n("known_bad_skipped"),
        experimental_taken: n("experimental_taken"),
        kept_own: n("kept_own"),
        left_out: n("left_out"),
    }
}

/// The folder of the finished shards of one choice of programs. The player's copy alone keeps the folder it always had, so going back
/// to it after another source takes the shards that are there.
fn parts_folder(out: &Path, choice: Option<&Choice>, family: Family) -> PathBuf {
    match choice {
        None => out.join("pack-parts"),
        Some(choice) => out.join(format!("pack-parts-{}", &blake3::Hash::from(choice.identity(family)).to_hex()[..16])),
    }
}

/// The finished shards go once they are joined in the pack: another build of this program would not take them, and single programs are in `pack-work`.
fn drop_parts(out: &Path) {
    for entry in std::fs::read_dir(out).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with("pack-parts") && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// How many of `len` programs a shard that still runs is through with, as it wrote it down.
fn within(part: &Path, len: usize) -> usize {
    let said = std::fs::read_to_string(part.with_extension("count")).ok();
    let of = said.as_deref().and_then(|text| text.strip_suffix('\n')?.split_once(' ')).and_then(|(n, all)| Some((n.parse::<usize>().ok()?, all.parse::<usize>().ok()?)));
    of.map_or(0, |(n, all)| len * n.min(all) / all.max(1))
}

/// Translates the pipeline records in shard processes of this program, then joins their packs.
/// A shard that ends without a report is split in two and tried again; a single record that
/// still fails is named in the report. Finished shards stay in `pack-parts` until the pack is whole, and are reused on resume.
fn build_pack_sharded(
    parts_dir: &Path,
    paths: &PackPaths,
    programs: &[(u64, u8)],
    workers: usize,
    reporter: &Reporter,
    shaders: Option<(&ShaderArgs, &Choice)>,
) -> Result<hustler_prepare::pack::PackReport, (String, Failure)> {
    use hustler_prepare::pack::{merge_packs, write_programs, PackReport};
    write_programs(&paths.programs, programs).map_err(|e| (e, Failure::Io))?;
    let shard_args = shaders.map(|(args, _)| args.shard_args()).unwrap_or_default();
    let mut counts = Counts::default();
    std::fs::create_dir_all(parts_dir).map_err(|e| (format!("{}: {e}", parts_dir.display()), Failure::Io))?;
    let own = std::env::current_exe().map_err(|e| (e.to_string(), Failure::Io))?;
    let threads = (workers / SHARDS_AT_ONCE).max(1).to_string();
    let size = (programs.len() / (SHARDS_AT_ONCE * 8)).max(1);
    let mut queue: VecDeque<Range<usize>> = (0..programs.len()).step_by(size).map(|s| s..(s + size).min(programs.len())).collect();
    let mut running: Vec<(Child, Range<usize>, PathBuf, PathBuf)> = Vec::new();
    let mut parts: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut failures: Vec<PackFailure> = Vec::new();
    let (mut finished, mut said) = (0usize, 0usize);
    loop {
        if reporter.cancel.load(Ordering::Acquire) {
            for (mut child, ..) in running {
                let _ = child.kill();
                let _ = child.wait();
            }
            return Err(("canceled".into(), Failure::Canceled));
        }
        while running.len() < SHARDS_AT_ONCE {
            let Some(range) = queue.pop_front() else { break };
            let name = format!("{:06}-{:06}", range.start, range.end);
            let part = parts_dir.join(format!("{name}.pack"));
            let report = parts_dir.join(format!("{name}.json"));
            if let Some(at) = stuck_in(&parts_dir.join(format!("{name}.stuck")), &programs[range.clone()]) {
                let at = range.start + at;
                failures.push(PackFailure {
                    reason: format!("the translator is not done with it after {} s", MOST_FOR_ONE.as_secs()),
                    entries: vec![format!("{:016x}", programs[at].0)],
                });
                finished += 1;
                queue.extend([range.start..at, at + 1..range.end].into_iter().filter(|rest| !rest.is_empty()));
                continue;
            }
            if part.is_file() && report.is_file() {
                parts.push((part, report));
                finished += range.len();
                continue;
            }
            let child = Command::new(&own)
                .arg("prepare-shard")
                .arg("--containers").arg(&paths.containers)
                .arg("--programs").arg(&paths.programs)
                .arg("--from").arg(range.start.to_string())
                .arg("--to").arg(range.end.to_string())
                .arg("--views").arg(&paths.views)
                .arg("--compiled").arg(&paths.compiled)
                .arg("--work").arg(&paths.work)
                .arg("--out").arg(&part)
                .arg("--report").arg(&report)
                .arg("--threads").arg(&threads)
                .args(&shard_args)
                .stdout(Stdio::null())
                .stderr(Stdio::inherit())
                .spawn()
                .map_err(|e| (format!("starting a pack shard: {e}"), Failure::Processing))?;
            running.push((child, range, part, report));
        }
        if running.is_empty() && queue.is_empty() {
            break;
        }
        let mut at = 0;
        while at < running.len() {
            let status = running[at].0.try_wait().map_err(|e| (e.to_string(), Failure::Processing))?;
            let Some(status) = status else {
                at += 1;
                continue;
            };
            let (_, range, part, report) = running.swap_remove(at);
            if status.success() && report.is_file() {
                parts.push((part, report));
                finished += range.len();
            } else if stuck_in(&part.with_extension("stuck"), &programs[range.clone()]).is_some() {
                // (Looked at above, where it is divided.)
                queue.push_front(range);
            } else if range.len() > 1 {
                let mid = range.start + range.len() / 2;
                queue.push_front(mid..range.end);
                queue.push_front(range.start..mid);
            } else {
                failures.push(PackFailure {
                    reason: "a translation process ended without a result".into(),
                    entries: vec![format!("{:016x}", programs[range.start].0)],
                });
                finished += 1;
            }
        }
        // (A shard that is divided begins anew: what was said stays.)
        said = said.max(finished + running.iter().map(|(_, range, part, _)| within(part, range.len())).sum::<usize>());
        if !reporter.progress("pack", said as u64, Some(programs.len() as u64), "programs") {
            reporter.cancel.store(true, Ordering::Release);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let mut joined_keys = std::collections::BTreeSet::new();
    for (_, report) in &parts {
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(report).map_err(|e| (format!("{}: {e}", report.display()), Failure::Io))?)
            .map_err(|e| (format!("{}: {e}", report.display()), Failure::Processing))?;
        joined_keys.extend(value["joined_keys"].as_array().into_iter().flatten().filter_map(|k| k.as_str().map(str::to_owned)));
        counts.add(&counts_of(&value["counts"]));
        for failure in value["failures"].as_array().into_iter().flatten() {
            failures.push(PackFailure {
                reason: failure["reason"].as_str().unwrap_or_default().to_owned(),
                entries: failure["entries"].as_array().into_iter().flatten().filter_map(|e| e.as_str().map(str::to_owned)).collect(),
            });
        }
    }
    let part_packs: Vec<PathBuf> = parts.into_iter().map(|(pack, _)| pack).collect();
    let bytes = merge_packs(&part_packs, &paths.output).map_err(|e| (e, Failure::Processing))?;
    let mut head = [0u8; 12];
    File::open(&paths.output).and_then(|mut f| f.read_exact(&mut head)).map_err(|e| (format!("{}: {e}", paths.output.display()), Failure::Io))?;
    Ok(PackReport {
        programs: u32::from_le_bytes(head[8..12].try_into().unwrap()) as usize,
        bytes,
        joined_keys: joined_keys.into_iter().collect(),
        failures,
        counts,
    })
}

/// Which of these programs a part was ended for.
fn stuck_in(file: &Path, programs: &[(u64, u8)]) -> Option<usize> {
    let hash = u64::from_str_radix(std::fs::read_to_string(file).ok()?.trim(), 16).ok()?;
    programs.iter().position(|p| p.0 == hash)
}

/// The version and the records of a packed list. `None` of an empty one.
fn shipped(packed: &[u8]) -> Result<Option<(u32, Vec<u8>)>, String> {
    if packed.is_empty() {
        return Ok(None);
    }
    let file = list::unpacked(packed)?;
    list::open(&file, title::BUILD).map(|(version, records)| Some((version, records.to_vec())))
}

const LIST_USAGE: &str = "hustler pipeline-list <render.pipelines or pipelines.list> [--show <records>] [--out apps/game/pipelines.list.z [--version <number>]]";

/// `hustler pipeline-list`: shows what the records of a list hold, and makes the file `hustler.exe` is built with from it. Only hashes of
/// programs and settings of Direct3D get into that; it says what it left out. The file of an earlier release keeps its version unless one is given.
pub fn pipeline_list(args: &[std::ffi::OsString]) -> ExitCode {
    let made = (|| -> Result<(), String> {
        let (from, rest) = args.split_first().ok_or(LIST_USAGE)?;
        let (mut show, mut out, mut version) = (0, None, None);
        for pair in rest.chunks(2) {
            let [key, value] = pair else { return Err(LIST_USAGE.into()) };
            let number = || value.to_string_lossy().parse::<u32>().map_err(|_| LIST_USAGE.to_owned());
            match key.to_string_lossy().as_ref() {
                "--show" => show = number()? as usize,
                "--out" => out = Some(PathBuf::from(value)),
                "--version" => version = Some(number()?),
                _ => return Err(LIST_USAGE.into()),
            }
        }
        let mut raw = std::fs::read(from).map_err(|e| format!("{}: {e}", from.display()))?;
        if list::is_release(&raw) {
            let (its, records) = list::open(&raw, title::BUILD)?;
            version = version.or(Some(its));
            raw = records.to_vec();
        }
        let (records, whole) = list::records(&raw)?;
        // (Spread over the whole list: its beginning is all of one kind.)
        for at in (0..records.len()).step_by((records.len() / show.max(1)).max(1)).take(show) {
            match list::describe(records[at]) {
                Ok(says) => println!("{at}: {} bytes: {says}", records[at].len()),
                Err(why) => println!("{at}: {} bytes: left out: {why}", records[at].len()),
            }
        }
        let (file, made) = list::make(&raw, title::BUILD, version.unwrap_or(0))?;
        println!("{} records{}; {} pass, each once", records.len(), if whole { "" } else { " and one cut short" }, made.taken);
        made.left_out.iter().for_each(|(why, n)| println!("{n} left out: {why}"));
        let Some(out) = out else { return Ok(()) };
        if version.is_none() {
            return Err(LIST_USAGE.into());
        }
        list::open(&file, title::BUILD)?;
        let packed = list::packed(&file)?;
        if shipped(&packed)?.is_none_or(|(_, records)| !file.ends_with(&records)) {
            return Err("the packed list does not read back as it was".into());
        }
        atomic_write(&out, &packed).map_err(|(why, _)| why)?;
        println!("wrote {} ({} bytes, {} unpacked)", out.display(), packed.len(), file.len());
        Ok(())
    })();
    match made {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

/// `hustler prepare-shard`: translates one part of the game's programs into its pack and report. Run by `prepare`, not by hand.
pub fn shard(args: &[std::ffi::OsString]) -> ExitCode {
    let args = args.to_vec();
    match std::thread::Builder::new().stack_size(256 << 20).spawn(move || shard_here(&args)) {
        Ok(worker) => worker.join().unwrap_or(ExitCode::from(5)),
        Err(e) => {
            eprintln!("starting the shard thread: {e}");
            ExitCode::from(4)
        }
    }
}

fn shard_here(args: &[std::ffi::OsString]) -> ExitCode {
    let mut values: HashMap<String, PathBuf> = HashMap::new();
    let mut at = 0;
    while at + 1 < args.len() {
        values.insert(args[at].to_string_lossy().into_owned(), PathBuf::from(&args[at + 1]));
        at += 2;
    }
    let need = |key: &str| values.get(key).cloned().ok_or_else(|| format!("prepare-shard: missing {key}"));
    let result = (|| -> Result<(), String> {
        let paths = PackPaths {
            containers: need("--containers")?,
            programs: need("--programs")?,
            views: need("--views")?,
            compiled: need("--compiled")?,
            output: need("--out")?,
            work: need("--work")?,
        };
        let report_path = need("--report")?;
        let threads: usize = values.get("--threads").and_then(|v| v.to_string_lossy().parse().ok()).unwrap_or(1);
        let text = |key: &str| values.get(key).map(|v| v.to_string_lossy().into_owned());
        let choice = values
            .get("--source")
            .map(|from| ShaderArgs { from: from.clone(), use_: text("--use").unwrap_or_else(|| Use::Rays.name().to_owned()), only: text("--only"), not: text("--not") }.choice())
            .transpose()?;
        let number = |key: &str| text(key).and_then(|v| v.parse::<usize>().ok()).ok_or_else(|| format!("prepare-shard: missing {key}"));
        let part = number("--from")?..number("--to")?;
        let adapter = hustler_prepare::pack::detected_adapter()?;
        let cancel = AtomicBool::new(false);
        let watch = std::sync::Arc::new(hustler_prepare::pack::Watch::default());
        let (looks, stuck) = (watch.clone(), paths.output.with_extension("stuck"));
        static THROUGH: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
        let count = paths.output.with_extension("count");
        // (It ends with the process.)
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(1));
            let [n, all] = [&THROUGH[0], &THROUGH[1]].map(|n| n.load(Ordering::Relaxed));
            let _ = std::fs::write(&count, format!("{n} {all}\n"));
            if let Some(hash) = looks.look(MOST_FOR_ONE.as_secs() as u32)
                && std::fs::write(&stuck, format!("{hash:016x}")).is_ok()
            {
                eprintln!("the translator is not done with program {hash:016x} after {} s", MOST_FOR_ONE.as_secs());
                std::process::exit(STUCK.into());
            }
        });
        let report = hustler_prepare::pack::build(&paths, part, &hustler_pc::render::joined::FORMS, adapter, threads, &cancel, &|n, all| {
            THROUGH[0].fetch_max(n, Ordering::Relaxed);
            THROUGH[1].store(all, Ordering::Relaxed);
            true
        }, choice.as_ref(), &hustler_pc::render::program_check::compiles, &watch)?;
        let json = serde_json::json!({
            "programs": report.programs,
            "bytes": report.bytes,
            "joined_keys": report.joined_keys,
            "counts": counts_json(&report.counts),
            "failures": report.failures.iter().map(|f| serde_json::json!({"reason": f.reason, "entries": f.entries})).collect::<Vec<_>>(),
        });
        std::fs::write(&report_path, json.to_string()).map_err(|e| format!("{}: {e}", report_path.display()))
    })();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::from(5)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<std::ffi::OsString> {
        words.iter().map(Into::into).collect()
    }

    /// A folder of its own for a test, gone with it.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("hustler-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        /// The archive's files and all libraries: every file of the list, each with its own content.
        fn unpacked(&self) -> PathBuf {
            let home = self.0.join("home");
            for file in runtime_files("needed").chain(runtime_files("optional")).chain(runtime_files("licence")) {
                let path = home.join(&file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, format!("content of {}", file.display())).unwrap();
            }
            home
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn how_far_a_process_is_is_read_only_when_it_is_whole() {
        assert_eq!(compiled("12 48 300 400\n"), Some((12, 48, 0.75)));
        for text in ["", "12 48 300 400", "12 48 300\n", "0 0 0 0\n", "a b c d\n"] {
            assert_eq!(compiled(text), None, "{text:?}");
        }
        let dir = Folder::new("count");
        let part = dir.0.join("000000-001600.pack");
        assert_eq!(within(&part, 1600), 0);
        std::fs::write(part.with_extension("count"), "500 2000\n").unwrap();
        assert_eq!(within(&part, 1600), 400);
    }

    #[test]
    fn what_is_joined_goes_and_what_a_later_preparation_takes_stays() {
        let dir = Folder::new("parts");
        for name in ["pack-parts/a", "pack-parts-0123/b", "pack-work"] {
            std::fs::create_dir_all(dir.0.join(name)).unwrap();
        }
        std::fs::write(dir.0.join("render.pack"), "pack").unwrap();
        drop_parts(&dir.0);
        let mut left: Vec<_> = std::fs::read_dir(&dir.0).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["pack-work", "render.pack"]);
    }

    #[test]
    fn the_list_of_the_source_is_in_order() {
        assert!(shipped(&[]).unwrap().is_none());
        assert!(shipped(b"VICPSLZ1").is_err());
        if let Err(why) = shipped(PIPELINES) {
            panic!("apps/game/pipelines.list.z: {why}");
        }
    }

    #[test]
    fn an_empty_folder_gets_everything_the_program_loads_from_beside_itself() {
        let folder = Folder::new("brings");
        let (home, out) = (folder.unpacked(), folder.0.join("out"));
        bring_runtime_files(&home, &out).unwrap();
        for name in [
            "hustler_game.dll", "D3D12/D3D12Core.dll", "fsr/amd_fidelityfx_loader_dx12.dll", "fsr/amd_fidelityfx_upscaler_dx12.dll",
            "fsr/amd_fidelityfx_framegeneration_dx12.dll", "xess/libxess.dll", "xess/libxess_fg.dll", "xess/libxell.dll", "D3D12/LICENSE.txt",
        ] {
            assert_eq!(std::fs::read(out.join(name)).unwrap(), std::fs::read(home.join(name)).unwrap(), "{name}");
        }
        // A newer one replaces the one there, and nothing half written stays.
        std::fs::write(home.join("xess/libxess.dll"), "newer").unwrap();
        bring_runtime_files(&home, &out).unwrap();
        assert_eq!(std::fs::read(out.join("xess/libxess.dll")).unwrap(), b"newer");
        assert_eq!(std::fs::read_dir(out.join("xess")).unwrap().count(), 4);
    }

    #[test]
    fn each_file_that_is_missing_is_named_and_nothing_is_copied() {
        let folder = Folder::new("missing");
        let (home, out) = (folder.unpacked(), folder.0.join("out"));
        for file in runtime_files("needed") {
            let (path, aside) = (home.join(&file), home.join("aside"));
            std::fs::rename(&path, &aside).unwrap();
            let (why, failure) = bring_runtime_files(&home, &out).unwrap_err();
            assert!(matches!(failure, Failure::Incomplete));
            assert_eq!(why, match file.components().count() {
                1 => format!("These files are missing beside hustler.exe: {}. Unpack the whole VIceH download again.", file.display()),
                _ => format!("These libraries are missing beside hustler.exe: {}. The launcher gets them under Libraries.", file.display()),
            });
            assert!(!out.exists());
            std::fs::rename(&aside, &path).unwrap();
        }
        std::fs::remove_file(home.join("D3D12/LICENSE.txt")).unwrap();
        bring_runtime_files(&home, &out).unwrap();
        std::fs::remove_file(home.join("hustler_game.dll")).unwrap();
        std::fs::remove_dir_all(home.join("D3D12")).unwrap();
        let why = runtime_files_there(&home).unwrap_err().0;
        assert!(why.contains("hustler_game.dll, ") && why.contains("D3D12Core.dll. "), "{why}");
    }

    #[test]
    fn without_fsr_and_xess_the_program_is_made_all_the_same() {
        let folder = Folder::new("optional");
        let (home, out) = (folder.unpacked(), folder.0.join("out"));
        std::fs::remove_dir_all(home.join("xess")).unwrap();
        std::fs::remove_file(home.join("fsr/amd_fidelityfx_upscaler_dx12.dll")).unwrap();
        bring_runtime_files(&home, &out).unwrap();
        assert!(out.join("D3D12/D3D12Core.dll").is_file() && out.join("fsr/amd_fidelityfx_loader_dx12.dll").is_file());
        assert!(!out.join("xess").exists() && !out.join("fsr/amd_fidelityfx_upscaler_dx12.dll").exists());
    }

    #[test]
    fn the_player_copy_alone_needs_no_shader_options() {
        let options = parse_args(&args(&["--game", "g", "--out", "o"])).unwrap();
        assert_eq!((options.game, options.out, options.shaders), (PathBuf::from("g"), PathBuf::from("o"), None));
    }

    #[test]
    fn the_collection_run_ends_when_nothing_new_comes_and_after_three_minutes_at_most() {
        let s = Duration::from_secs;
        assert!(!enough(false, None, s(300)), "no record yet: only the limit of the whole run ends it");
        assert!(enough(true, Some(s(30)), s(20)) && !enough(true, Some(s(30)), s(19)));
        assert!(!enough(false, Some(s(50)), s(40)) && enough(false, Some(s(70)), s(60)), "the second lot may still come");
        assert!(enough(false, Some(s(180)), s(0)) && enough(true, Some(s(180)), s(0)));
    }

    #[test]
    fn a_growing_list_is_counted_as_it_grows_and_a_stopped_run_leaves_nothing_half_made() {
        let home = std::env::temp_dir().join(format!("hustler-stopped-{}", std::process::id()));
        let (data, file) = (home.join("collect-data"), home.join("created.bin"));
        std::fs::create_dir_all(data.join("deeper")).unwrap();
        std::fs::write(data.join(EMPTY_PACK), b"x").unwrap();
        let mut seen = Seen::default();
        assert!(!seen.look(&file), "there is none yet");
        let mut bytes = b"VICPSOS1".to_vec();
        let mut add = |more: &[u8]| {
            bytes.extend(more);
            std::fs::write(&file, &bytes).unwrap();
        };
        add(&[]);
        assert!(!seen.look(&file));
        add(&[3, 0, 0, 0, 1, 2, 3, 2, 0]);
        assert!(seen.look(&file) && seen.count == 1);
        add(&[0, 0, 7]);
        assert!(!seen.look(&file), "the second is not whole");
        add(&[8, 1, 0, 0, 0, 9, 5, 0, 0, 0, 1]);
        assert!(seen.look(&file) && seen.count == 3);
        assert!(!seen.look(&file));
        drop_collection(&data, &file);
        assert!(!data.exists());
        assert_eq!(std::fs::read(&file).unwrap(), bytes[..bytes.len() - 5]);
        assert_eq!(count_records(&file, b"VICPSOS1").unwrap(), 3);
        // Nothing was written yet, and nothing is there: that is fine as well.
        std::fs::remove_file(&file).unwrap();
        drop_collection(&data, &file);
        assert!(!file.exists());
        // What is no such list is not touched.
        std::fs::write(&file, b"something else").unwrap();
        drop_collection(&data, &file);
        assert_eq!(std::fs::read(&file).unwrap(), b"something else");
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// The list of a release must not leave out what the renderer draws, nor bring what it cannot.
    #[test]
    fn a_list_takes_the_topologies_the_renderer_has_and_no_other() {
        let hashes = [&[2, 0][..], &7u64.to_le_bytes(), &[1], &8u64.to_le_bytes(), &[1]].concat();
        for topology in 0..1024i32 {
            let record = [&hashes[..], &14u32.to_le_bytes(), &4u32.to_le_bytes(), &topology.to_le_bytes()].concat();
            assert_eq!(list::plain(&record).is_ok(), hustler_pc::render::desc::topology_on_pc(topology).is_some(), "topology {topology}");
        }
    }

    #[test]
    fn a_part_that_was_ended_for_a_program_says_which() {
        let file = std::env::temp_dir().join(format!("hustler-stuck-{}", std::process::id()));
        let programs = [(5, 2), (0xabc, 3), (0xffff_0000_0000_0001, 4)];
        assert_eq!(stuck_in(&file, &programs), None);
        for (text, at) in [("0000000000000abc", Some(1)), ("ffff000000000001", Some(2)), ("0000000000000009", None), ("no hash", None)] {
            std::fs::write(&file, text).unwrap();
            assert_eq!(stuck_in(&file, &programs), at, "{text}");
        }
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_program_the_pack_lacks_without_a_word_why_is_found() {
        let failure = |reason: &str, entry: &str| PackFailure { reason: reason.into(), entries: vec![entry.into()] };
        let failures = [failure("does not translate", "0000000000000007 2: an opcode"), failure("(note) second translator", "0000000000000008 3: rows")];
        assert_eq!(unexplained(&[(7, 2)], &failures), None);
        assert_eq!(unexplained(&[(7, 2), (8, 3), (9, 1)], &failures), Some((2, 8)));
        assert_eq!(unexplained(&[], &[]), None);
    }

    #[test]
    fn lists_are_joined_without_doubles_and_a_record_cut_short_is_left_out() {
        let (first, mut second) = (shard_list(&[b"one", b"two"]), shard_list(&[b"two", b"three"]));
        second.extend([9, 0, 0, 0, 1]);
        let joined = merge_lists(&[first, second]).unwrap();
        assert_eq!(split_records(&joined).unwrap(), [&b"one"[..], b"two", b"three"]);
        assert!(merge_lists(&[b"something else".to_vec()]).is_err());
    }

    #[test]
    fn what_the_driver_compiles_goes_where_the_game_is_played_from() {
        let alone = parse_args(&args(&["--game", "g", "--out", "o"])).unwrap();
        assert_eq!(play_cache(&alone), Path::new("o").join("cache"));
        let named = parse_args(&args(&["--game", "g", "--out", "o", "--cache", "c"])).unwrap();
        assert_eq!(play_cache(&named), Path::new("c"));
    }

    #[test]
    fn another_source_takes_its_use_and_its_filters() {
        let options = parse_args(&args(&["--game", "g", "--out", "o", "--shaders-from", "v", "--only", "191ecaed66eea3b1,08e50a381bf0a55d", "--not", "0908c3a85098c08c"])).unwrap();
        let shaders = options.shaders.unwrap();
        assert_eq!((shaders.from, shaders.use_.as_str()), (PathBuf::from("v"), "rays"));
        assert_eq!(shaders.only.as_deref(), Some("191ecaed66eea3b1,08e50a381bf0a55d"));
        let to_shard = args(&["--source", "v", "--use", "rays", "--only", "191ecaed66eea3b1,08e50a381bf0a55d", "--not", "0908c3a85098c08c"]);
        let options = parse_args(&args(&["--game", "g", "--out", "o", "--shaders-from", "v", "--only", "191ecaed66eea3b1,08e50a381bf0a55d", "--not", "0908c3a85098c08c"])).unwrap();
        assert_eq!(options.shaders.unwrap().shard_args(), to_shard);
        let everything = parse_args(&args(&["--game", "g", "--out", "o", "--shaders-from", "v", "--shaders-use", "everything"])).unwrap();
        assert_eq!(everything.shaders.unwrap().use_, "everything");
    }

    #[test]
    fn shader_options_without_a_source_or_with_bad_hashes_are_refused() {
        assert_eq!(parse_args(&args(&["--game", "g", "--out", "o", "--only", "191ecaed66eea3b1"])).unwrap_err(), "--shaders-use, --only and --not need --shaders-from");
        assert!(parse_args(&args(&["--game", "g", "--out", "o", "--shaders-from", "v", "--not", "191ecaed"])).unwrap_err().starts_with("not a program hash"));
        assert!(parse_args(&args(&["--game", "g", "--out", "o", "--shaders-from", "v", "--shaders-use", "half"])).unwrap_err().starts_with("--shaders-use"));
    }

    #[test]
    fn the_player_copy_keeps_its_shard_folder_and_another_choice_has_its_own() {
        let out = Path::new("o");
        assert_eq!(parts_folder(out, None, Family::Amd), out.join("pack-parts"));
        let source = Source { kind: source::Kind::Folder, folder: PathBuf::new(), items: Default::default() };
        let choice = |use_| Choice { source: source.clone(), use_, only: None, not: Default::default(), list: vec![] };
        let rays = parts_folder(out, Some(&choice(Use::Rays)), Family::Amd);
        assert_ne!(rays, out.join("pack-parts"));
        assert_ne!(rays, parts_folder(out, Some(&choice(Use::Everything)), Family::Amd));
    }
}
