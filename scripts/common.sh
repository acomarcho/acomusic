# For the build scripts, which read it from the top of the repo.
version=$(sed -n 's/^version = "\(.*\)"/\1/p' app/Cargo.toml | head -1)
# Where tools and SDKs are, see setup.sh.
work=${ACOMUSIC_WORK:-$HOME/.cache/acomusic-build}
export PATH=$HOME/.blood/toolchains/v0.0.21:$HOME/.cargo/bin:$work/bin:$PATH
# Whatever version is the default here. The `rune` command calls cargo too.
export RUSTUP_TOOLCHAIN=1.99.1
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/app/target}
mkdir -p dist

# Panic messages hold source paths. Cutting them short saves space and keeps the user name out.
short_paths() {
  printf '%s' "--remap-path-prefix=$PWD=."
  for d in "$HOME" ~/.cargo/registry/src/* ~/.cargo/git/checkouts/*/*/crates; do printf ' %s' "--remap-path-prefix=$d=."; done
}
