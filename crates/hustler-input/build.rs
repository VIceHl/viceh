//! Takes the older program's way to give a pad's buttons other meanings out of its source: `src/remap.rs` has what stands around it.
use std::path::PathBuf;

fn main() {
    const SOURCE: &str = "../larp-hle/src/modules/gameinput/remap.rs";
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={SOURCE}");
    let text = std::fs::read_to_string(SOURCE).unwrap_or_else(|e| panic!("{SOURCE}: {e}")).replace('\r', "");
    let place = |what: &str| text.find(what).unwrap_or_else(|| panic!("{SOURCE} has no `{what}` any more"));
    let part = &text[place("use larp_game::settings::ControllerOption;")..place("#[cfg(test)]\nmod tests {")];
    // (It is included one module deeper than it stood, and the seats of this program are others.)
    let part = part.replace("crate::vehicle", "super::seats").replace("pub(super)", "pub(in crate::remap)");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo says where"));
    std::fs::write(out.join("shared_remap.rs"), part).unwrap_or_else(|e| panic!("the part of {SOURCE}: {e}"));
}
