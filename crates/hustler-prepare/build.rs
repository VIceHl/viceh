// SPDX-License-Identifier: GPL-3.0-or-later
//! The reserve folder for the tests: when `DXC` names a compiler, the programs of `shaders/replace` are compiled into
//! `OUT_DIR/reserve/shader-replace`, laid out as a source of programs is (`src/source.rs`), with their tables beside them. The tests then
//! read that folder as they would an installed vodka-continued build. Nothing of it goes into the program. Without `DXC` there is no
//! reserve folder, and the tests that need it say so and do nothing.
//!
//! Flags as `apps/larp/build.rs` uses them for replacements: `-O3`, `-HV 2021`, `-Qstrip_reflect`.
use std::path::{Path, PathBuf};
use std::process::Command;

const PROFILES: [(&str, &str); 4] = [("compute", "cs_6_6"), ("pixel", "ps_6_6"), ("vertex", "vs_6_6"), ("mesh", "ms_6_6")];
const TABLES: [&str; 6] = ["views", "cbvs", "srvs", "tsrvs", "tuavs", "interface"];

fn main() {
    println!("cargo:rerun-if-env-changed=DXC");
    println!("cargo:rustc-check-cfg=cfg(reserve_folder)");
    let Some(dxc) = std::env::var_os("DXC").filter(|d| !d.is_empty()).map(PathBuf::from) else { return };
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let replace = manifest.join("../../shaders/replace");
    println!("cargo:rerun-if-changed={}", replace.display());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("reserve").join("shader-replace");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let mut sources: Vec<PathBuf> = std::fs::read_dir(&replace).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "hlsl")).collect();
    sources.sort();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failed = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from).min(8) {
            s.spawn(|| {
                while let Some(from) = sources.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    if let Err(why) = compile(&dxc, &replace, from, &out) {
                        failed.lock().unwrap().push(why);
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    // A program the compiler refuses is not in the folder; the tests count what is.
    std::fs::write(out.with_file_name("refused.txt"), failed.join("\n")).unwrap();
    println!("cargo:rustc-cfg=reserve_folder");
}

fn compile(dxc: &Path, replace: &Path, from: &Path, out: &Path) -> Result<(), String> {
    let name = from.file_name().unwrap().to_string_lossy().into_owned();
    let stem = name.trim_end_matches(".hlsl");
    let stage = stem.rsplit('.').next().unwrap_or_default();
    let Some((_, profile)) = PROFILES.iter().find(|(s, _)| *s == stage) else { return Err(format!("{name}: no stage")) };
    let to = out.join(format!("{stem}.dxil"));
    let run = Command::new(dxc)
        .args(["-nologo", "-T", profile, "-E", "main", "-HV", "2021", "-O3", "-Qstrip_reflect"])
        .arg(from)
        .arg("-Fo")
        .arg(&to)
        .output()
        .map_err(|e| format!("{name}: dxc ({}) did not start: {e}", dxc.display()))?;
    if !run.status.success() {
        let _ = std::fs::remove_file(&to);
        return Err(format!("{name}: {}", String::from_utf8_lossy(&run.stderr).lines().next().unwrap_or_default()));
    }
    for table in TABLES {
        let file = replace.join(format!("{stem}.{table}"));
        if file.is_file() {
            std::fs::copy(&file, out.join(format!("{stem}.{table}"))).map_err(|e| format!("{}: {e}", file.display()))?;
        }
    }
    Ok(())
}
