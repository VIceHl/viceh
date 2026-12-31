//! Compiles the renderer's own shaders. How each is compiled stands in its source, as the command one would type:
//! `//   dxc -T cs_6_6 -E tile -Fo sheet_tile.dxil sheet.hlsl`. The outcome goes to Cargo's folder for this build and into the library from there.
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=shaders");
    println!("cargo:rerun-if-env-changed=DXC");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo says where"));
    // (The menu's rows and words are the older program's: `src/panels/catalog.rs`.)
    let menu = "../larp-hle/src/settings/menu/";
    taken(&format!("{menu}catalog.rs"), "#[derive(Clone, Copy, Debug)]\npub(super) struct Words {", "#[cfg(test)]\nmod tests {", &out.join("shared_menu.rs"));
    taken(&format!("{menu}catalog.rs"), "const BUTTONS: &[Group] = &[", "/// The row that puts every action back", &out.join("shared_buttons.rs"));
    taken(&format!("{menu}catalog.rs"), "/// A row of the Controller tab: an action,", "#[derive(Clone, Copy, Debug)]\npub(super) struct Words {", &out.join("shared_actions.rs"));
    taken(&format!("{menu}controls.rs"), "fn binding_words(", "\npub(super) fn words(", &out.join("shared_keys.rs"));
    let compiler = compiler();
    let mut sources: Vec<_> = std::fs::read_dir("shaders").expect("the shaders' folder").map(|e| e.expect("a file of it").path()).collect();
    sources.sort();
    let mut made = 0;
    for source in sources.iter().filter(|p| p.extension().is_some_and(|e| e == "hlsl")) {
        let text = std::fs::read_to_string(source).unwrap_or_else(|e| panic!("{}: {e}", source.display()));
        let name = source.file_name().and_then(|n| n.to_str()).expect("a plain name");
        for line in text.lines().filter_map(|l| l.trim_start_matches('/').trim().strip_prefix("dxc ")) {
            compile(&compiler, line, name, &out);
            made += 1;
        }
    }
    assert!(made > 0, "no shader says how it is compiled");
}

/// Writes what stands in a source of the older program's from `from` on, up to `to`, into a file of its own.
fn taken(source: &str, from: &str, to: &str, into: &Path) {
    println!("cargo:rerun-if-changed={source}");
    let text = std::fs::read_to_string(source).unwrap_or_else(|e| panic!("{source}: {e}")).replace('\r', "");
    let rest = text.find(from).map(|at| &text[at..]).unwrap_or_else(|| panic!("{source} has no `{from}` any more"));
    let part = rest.find(to).map(|at| &rest[..at]).unwrap_or_else(|| panic!("{source} has no `{to}` behind it any more"));
    // (It is included one module deeper than it stood.)
    std::fs::write(into, part.replace("pub(super)", "pub(in crate::panels)")).unwrap_or_else(|e| panic!("{}: {e}", into.display()));
}

/// Runs one line of a source, with its outcome in `out`.
fn compile(compiler: &Path, line: &str, source: &str, out: &Path) {
    let mut words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
    assert_eq!(words.pop().as_deref(), Some(source), "shaders/{source}: `dxc {line}` is about another file");
    let at = words.iter().position(|w| w == "-Fo").unwrap_or_else(|| panic!("shaders/{source}: `dxc {line}` has no -Fo"));
    let target = out.join(&words[at + 1]);
    words[at + 1] = target.display().to_string();
    let run = Command::new(compiler).current_dir("shaders").arg("-nologo").args(&words).arg(source).output();
    let run = run.unwrap_or_else(|e| panic!("{}: {e}. Install the Windows SDK, or name dxc.exe in DXC", compiler.display()));
    assert!(run.status.success(), "shaders/{source}: dxc {line}\n{}", String::from_utf8_lossy(&run.stderr));
    // (Four words behind the tag are the sum Windows checks. They are nought if dxil.dll was not beside the compiler.)
    let code = std::fs::read(&target).unwrap_or_else(|e| panic!("{}: {e}", target.display()));
    let signed = code.starts_with(b"DXBC") && code[4..20].iter().any(|&b| b != 0);
    assert!(signed, "{} is not signed: dxil.dll has to lie beside {}", target.display(), compiler.display());
}

/// The compiler: the one `DXC` names, else that of the newest Windows SDK, else the one on the path. (As `apps/larp/build.rs` does.)
fn compiler() -> PathBuf {
    if let Some(named) = std::env::var_os("DXC").filter(|d| !d.is_empty()) {
        return named.into();
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let number = |p: &Path| -> Vec<u32> {
        let version = p.parent().and_then(Path::parent).and_then(Path::file_name).and_then(|n| n.to_str()).unwrap_or_default();
        version.split('.').filter_map(|n| n.parse().ok()).collect()
    };
    let all = std::fs::read_dir(kits).into_iter().flatten().flatten().map(|e| e.path().join("x64").join("dxc.exe"));
    all.filter(|exe| exe.is_file()).max_by_key(|exe| number(exe)).unwrap_or_else(|| "dxc".into())
}
