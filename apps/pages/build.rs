fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // (The libraries it is linked to come out of Windows' own folder, whatever lies beside it.)
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
}
