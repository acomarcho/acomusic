//! Builds the Blood core and links it. Blood has no Android static library, so Android gets a
//! shared one that ships next to this crate's own library in the APK.

use std::{env, path::Path, process::Command};

fn main() {
    let out = env::var("OUT_DIR").unwrap();
    let core = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../core");
    println!("cargo:rerun-if-changed={}", core.display());
    let blood = env::var("BLOOD").unwrap_or_else(|_| format!("{}/.blood/bin/blood", env::var("HOME").unwrap()));
    let android = env::var("CARGO_CFG_TARGET_OS").unwrap() == "android";
    let (emit, file, kind) = if android {
        ("cdylib", "libpulse_core.so", "dylib")
    } else {
        ("staticlib", "libpulse_core.a", "static")
    };
    let mut cmd = Command::new(blood);
    cmd.current_dir(&core).args(["build", "pulse", "--release", "--opt", "z", "--lto", "full", "--emit", emit, "-o"]).arg(Path::new(&out).join(file));
    if android {
        cmd.args(["--target", "android-arm64"]);
    }
    assert!(cmd.status().expect("run blood").success(), "the Blood core did not build");
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib={kind}=pulse_core");
}
