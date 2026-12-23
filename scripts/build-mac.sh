#!/usr/bin/env bash
# Builds Pulse.app on the Mac from this PC and brings the zip back.
#
#   scripts/build-mac.sh [cargo flags, such as --features snap]
#
# Settings (environment):
#   APP_DIR=spike/mac        folder of the Rust app
#   CORE_DIR=spike/mac/core  folder of the Blood package
#   CORE_PKG=spike           its name
#   MAC=macbook              ssh host. Everything there stays under ~/pulse-build
#   VERSION=0.0.1
set -euo pipefail
cd "$(dirname "$0")/.."
: "${APP_DIR:=spike/mac}" "${CORE_DIR:=spike/mac/core}" "${CORE_PKG:=spike}" "${MAC:=macbook}" "${VERSION:=0.0.1}"

# Without keepalives a dropped connection leaves ssh waiting forever.
ssh_opts=(-o ConnectTimeout=10 -o ServerAliveInterval=10 -o ServerAliveCountMax=3)
ssh "${ssh_opts[@]}" "$MAC" 'mkdir -p ~/pulse-build/src'
rsync -a -e "ssh ${ssh_opts[*]}" --delete --exclude .git --exclude target --exclude .blood --exclude dist ./ "$MAC:pulse-build/src/"
ssh "${ssh_opts[@]}" "$MAC" "caffeinate -i zsh -s -- $(printf '%q ' "$APP_DIR" "$CORE_DIR" "$CORE_PKG" "$VERSION" "$@")" < scripts/build-mac-remote.sh
mkdir -p dist
scp -q "${ssh_opts[@]}" "$MAC:pulse-build/out/Pulse.app.zip" dist/
echo "dist/Pulse.app.zip ($(stat -c %s dist/Pulse.app.zip) bytes); on the Mac: ~/pulse-build/out/Pulse.app"
