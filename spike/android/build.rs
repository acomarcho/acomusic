//! Links the Blood library that scripts/build-android.sh built just before.
fn main() {
    println!("cargo:rerun-if-env-changed=PULSE_BLOOD_LIB_DIR");
    let dir = std::env::var("PULSE_BLOOD_LIB_DIR").expect("run scripts/build-android.sh");
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib=dylib=spike");
}
