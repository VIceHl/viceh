//! What both files of this crate are linked with, and the build they say they are of.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    build_id();
    pipelines();
    static_vcruntime();
    icon();
}

/// `VODKA_BUILD_ID` as in `apps/larp/build.rs`: `<12 hex of the commit>-<14 digits of the time>`, or `dev`. The launcher and
/// `scripts/package-viceh.py` read it out of the finished files to tell which of them belong together.
fn build_id() {
    println!("cargo:rerun-if-env-changed=VODKA_BUILD_ID");
    let id = std::env::var("VODKA_BUILD_ID").ok().filter(|v| !v.is_empty());
    println!("cargo:rustc-env=VODKA_BUILD_ID={}", id.as_deref().unwrap_or("dev"));
}

/// The list of pipelines, for `prepare` to read (`crates/hustler-prepare/src/list.rs`). A source without one builds as well: then it is empty.
fn pipelines() {
    const FILE: &str = "pipelines.list.z";
    println!("cargo:rerun-if-changed={FILE}");
    let list = if std::path::Path::new(FILE).exists() { std::fs::read(FILE).unwrap_or_else(|e| panic!("{FILE}: {e}")) } else { Vec::new() };
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join(FILE);
    std::fs::write(&out, list).unwrap_or_else(|e| panic!("{}: {e}", out.display()));
}

/// Links the C++ runtime (`VCRUNTIME140.dll`) in, as the launcher does: Windows does not bring it, so a new installation could not start these files.
/// The C library stays Windows' own (`ucrtbase.dll`).
fn static_vcruntime() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    for library in ["libvcruntimed", "vcruntime", "vcruntimed", "libcmtd", "msvcrt", "msvcrtd", "libucrt", "libucrtd"] {
        println!("cargo:rustc-link-arg=/NODEFAULTLIB:{library}.lib");
    }
    for library in ["libcmt", "libvcruntime", "ucrt"] {
        println!("cargo:rustc-link-arg=/DEFAULTLIB:{library}.lib");
    }
}

/// Gives `hustler.exe` the project's icon: the `.ico` file written as the resources Microsoft's linker takes (`.res`).
fn icon() {
    const FILE: &str = "../../crates/hustler-pc/assets/viceh.ico";
    println!("cargo:rerun-if-changed={FILE}");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let file = std::fs::read(FILE).unwrap_or_else(|e| panic!("{FILE}: {e}"));
    let word = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().expect("four bytes")) as usize;
    let mut out = Vec::new();
    let mut put = |kind: u16, number: u16, bytes: &[u8]| {
        for n in [bytes.len() as u32, 32] {
            out.extend(n.to_le_bytes());
        }
        for n in [0xFFFF, kind, 0xFFFF, number] {
            out.extend(n.to_le_bytes());
        }
        out.extend([0; 16]);
        out.extend(bytes);
        out.resize(out.len().next_multiple_of(4), 0);
    };
    // (Such a file begins with an empty one.)
    put(0, 0, &[]);
    let mut group = file[..6].to_vec();
    for i in 0..u16::from_le_bytes([file[4], file[5]]) {
        let row = 6 + 16 * usize::from(i);
        put(3, i + 1, &file[word(row + 12)..][..word(row + 8)]);
        group.extend(&file[row..row + 12]);
        group.extend((i + 1).to_le_bytes());
    }
    put(14, 1, &group);
    let to = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("viceh.res");
    std::fs::write(&to, out).unwrap_or_else(|e| panic!("{}: {e}", to.display()));
    println!("cargo:rustc-link-arg-bins={}", to.display());
}
