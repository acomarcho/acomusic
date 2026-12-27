//! Builds the Blood core and links it. Blood has no static library for Android, so that gets a shared one, which ships
//! next to this crate's own library in the APK. It has none for Windows either, but there its compiled parts are taken
//! before they become a DLL, so the exe is one file.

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
    // The icon in the menu bar or the taskbar, see src/tray.rs. Test builds for Linux have it to take pictures of its panel.
    println!("cargo:rustc-check-cfg=cfg(tray)");
    if ["macos", "windows"].contains(&target.as_str()) || target == "linux" && env::var_os("CARGO_FEATURE_DEV").is_some() { println!("cargo:rustc-cfg=tray") }
    let (emit, file, kind) = match target.as_str() {
        "android" => ("cdylib", "libacomusic_core.so", "dylib"),
        "windows" => ("cdylib", "not_used.dll", "static"),
        _ => ("staticlib", "libacomusic_core.a", "static"),
    };
    // Blood 0.0.21 can't link a link-time optimised core with Apple clang 16: anomalyco/blood#1926.
    // For Windows the compiled parts are wanted, and those of a link-time optimised one are no machine code yet.
    // Skip optimisation only for local Linux tests. Release builds use the same core as before, and so do the checks on
    // GitHub, which sets CI, so the headless tests still run on the core that ships.
    println!("cargo:rerun-if-env-changed=CI");
    let quick = target == "linux" && env::var("PROFILE").as_deref() == Ok("debug") && env::var_os("CARGO_FEATURE_DEV").is_some() && env::var_os("CI").is_none();
    let opt = if quick { "0" } else { "z" };
    // Quick Android builds are for testing too. They only skip the slow link.
    println!("cargo:rerun-if-env-changed=ACOMUSIC_QUICK");
    let quick_android = target == "android" && env::var_os("ACOMUSIC_QUICK").is_some_and(|v| !v.is_empty());
    let lto = if quick || quick_android || cfg!(target_os = "macos") || target == "windows" { "off" } else { "full" };
    let mut cmd = Command::new(blood);
    cmd.current_dir(&core).args(["build", "acomusic", "--release", "--opt", opt, "--lto", lto, "--emit", emit, "-o"]).arg(Path::new(&out).join(file));
    match target.as_str() {
        "android" => { cmd.args(["--target", "android-arm64"]); }
        "windows" => {
            // Blood hands clang a list of the parts when it links. The last one only holds a version number.
            let linker = Path::new(&out).join("linker.sh");
            std::fs::write(&linker, format!(r#"#!/bin/sh
set -e
for a; do case "$a" in @*) llvm-lib "/out:{out}/acomusic_core.lib" $(tr -d '"' < "${{a#@}}" | grep '\.o$') ;; esac; done
exec clang "$@"
"#)).unwrap();
            assert!(Command::new("chmod").arg("+x").arg(&linker).status().unwrap().success());
            cmd.args(["--target", "x86_64-pc-windows-msvc"]).env("BLOOD_CC", linker);
        }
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
        // What Blood itself links with, as far as Rust doesn't.
        for lib in ["bcrypt", "synchronization", "ws2_32", "legacy_stdio_definitions"] { println!("cargo:rustc-link-lib={lib}") }
    }
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib={kind}=acomusic_core");
}
