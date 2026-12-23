//! Links the Blood core. `scripts/build-mac.sh` builds it and sets PULSE_CORE_DIR.
fn main() {
    println!("cargo:rerun-if-env-changed=PULSE_CORE_DIR");
    let dir = std::env::var("PULSE_CORE_DIR").expect("set PULSE_CORE_DIR to the folder holding libpulse.a");
    println!("cargo:rerun-if-changed={dir}/libpulse.a");
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib=static=pulse");
}
