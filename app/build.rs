//! Builds the Blood core and links it. Blood has no static library for Android and Windows, so they
//! get a shared one. It ships next to this crate's own library in the APK, and next to the exe on Windows.

use std::{env, path::Path, process::Command};

fn main() {
    let out = env::var("OUT_DIR").unwrap();
    let core = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../core");
    // Not the whole folder: Blood keeps its cache in there, so every build would count as a change.
    // A new file counts once one of these uses it.
    for folder in [core.clone(), core.join("yt")] {
        for file in std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()) {
            if file.extension().is_some_and(|e| e == "blood" || e == "lock") { println!("cargo:rerun-if-changed={}", file.display()) }
        }
    }
    println!("cargo:rerun-if-env-changed=BLOOD");
    let blood = env::var("BLOOD").unwrap_or_else(|_| env::home_dir().unwrap().join(".blood/toolchains/v0.0.21/blood").display().to_string());
    let target = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let (emit, file, kind) = match target.as_str() {
        "android" => ("cdylib", "libacomusic_core.so", "dylib"),
        "windows" => ("cdylib", "acomusic_core.dll", "dylib"),
        _ => ("staticlib", "libacomusic_core.a", "static"),
    };
    // Blood 0.0.21 can't link a link-time optimised core with Apple clang 16: anomalyco/blood#1926.
    let lto = if cfg!(target_os = "macos") { "off" } else { "full" };
    let mut cmd = Command::new(blood);
    cmd.current_dir(&core).args(["build", "acomusic", "--release", "--opt", "z", "--lto", lto, "--emit", emit, "-o"]).arg(Path::new(&out).join(file));
    match target.as_str() {
        "android" => { cmd.args(["--target", "android-arm64"]); }
        "windows" => { cmd.args(["--target", "x86_64-pc-windows-msvc"]); }
        _ => {}
    }
    assert!(cmd.status().expect("run blood").success(), "the Blood core did not build");
    if target == "windows" {
        println!("cargo:rerun-if-changed=icon.ico");
        // Number 1 is the icon Explorer shows. `start` in lib.rs gives it to the window too.
        let (script, icon) = (Path::new(&out).join("icon.rc"), Path::new(&out).join("icon.res"));
        std::fs::write(&script, "1 ICON \"icon.ico\"").unwrap();
        assert!(Command::new("llvm-rc").arg("/FO").arg(&icon).arg(&script).status().expect("run llvm-rc").success(), "the icon did not build");
        println!("cargo:rustc-link-arg-bins={}", icon.display());
    }
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib={kind}=acomusic_core");
}
