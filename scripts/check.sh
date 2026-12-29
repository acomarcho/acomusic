#!/usr/bin/env bash
# All local checks on Linux, without a display or accounts.
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/common.sh
blood=${BLOOD:-$HOME/.blood/toolchains/v0.0.21/blood}
(cd core && "$blood" pkg fetch)

# Keep each failure together when several jobs finish at once.
mkdir -p "$work"
logs=$(mktemp -d "$work/check.XXXXXXXX")
trap 'rm -rf "$logs"' EXIT
export RUNE_DIRS_ROOT=$logs/data
jobs=()
start() {
    local name=$1
    shift
    "$@" > "$logs/$name" 2>&1 &
    jobs+=("$!" "$name")
}

# Only drive a binary just built from this checkout. Nothing else that builds Blood code may run beside it: a second
# build of the same sources stops the first ("superseded by a newer owner").
failed=()
start Stretch cargo test --locked --target-dir "$CARGO_TARGET_DIR/stretch" --manifest-path app/stretch/Cargo.toml
start Romanizer cargo test --locked --target-dir "$CARGO_TARGET_DIR/romanize" --manifest-path app/romanize/Cargo.toml
# The UI cases tap by a real clock, so all compiling is over before they start.
if cargo build --locked --manifest-path app/Cargo.toml && cargo test --no-run --locked --manifest-path app/Cargo.toml; then
    start UI python3 -E scripts/test_ui.py
    start Updates python3 -E scripts/test_update.py
    start Rust cargo test --locked --manifest-path app/Cargo.toml
else
    failed+=(Build)
fi
# Type errors can hang blood test. Never run it after a failed check.
core() { (cd core && "$blood" check && "$blood" test) && scripts/test_certs.py; }
start "Blood and certificates" core
for ((i=0; i<${#jobs[@]}; i+=2)); do
    name=${jobs[i+1]}
    if wait "${jobs[i]}"; then
        echo "pass  $name"
    else
        echo "FAIL  $name" >&2
        cat "$logs/$name" >&2
        failed+=("$name")
    fi
done
if ((${#failed[@]})); then
    echo "Failed checks: ${failed[*]}" >&2
    exit 1
fi
