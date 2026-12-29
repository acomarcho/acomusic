# Releasing

## The short way: GitHub builds everything

1. Set the new version in `app/Cargo.toml`, run `cargo update --manifest-path app/Cargo.toml -p acomusic` so the lock file has it too, raise `versionCode` in `app/android/AndroidManifest.xml`, and merge that.
2. Tag it: `git tag v1.2.3 && git push origin v1.2.3`
3. About 15 minutes later there is a draft under Releases with all downloads. Try them, then press Publish.

Publishing also tells everyone's app. It reads `SHA256SUMS` of the newest release, takes the version from the file names in it, and offers the download that fits. So don't rename the downloads or leave that file out. A draft or a pre-release stays unseen. To take a bad release back, make it a pre-release: whoever didn't get it yet is offered nothing, and the others need a higher version.

Nothing of yours is needed for it, no Mac and no Windows computer. `.github/workflows/release.yml` rents them from GitHub, which is free for a public repo. A pull request that changes the build makes the same files without a release, at the bottom of its workflow run.

A fork needs a key of its own for Android, once. Android only updates an app when the new one has the same key, so keep a copy.

```sh
keytool -genkeypair -keystore acomusic.jks -alias acomusic -keyalg RSA -keysize 4096 -validity 10000
base64 < acomusic.jks | gh secret set ANDROID_KEYSTORE
gh secret set ANDROID_KEYSTORE_PASSWORD
```

## On your own computer

```sh
scripts/setup.sh linux windows android     # once: gets what these builds need, or says what to install
scripts/release.sh                         # everything this computer can make, into dist/
```

| Download | Built on | Script |
|---|---|---|
| Linux `.tar.gz` | Linux | `scripts/build-linux.sh` |
| Windows portable `.exe` and installer | Linux | `scripts/build-windows.sh` |
| Android `.apk` | Linux | `scripts/build-android.sh` |
| Mac `.dmg` | a Mac | `scripts/build-mac.sh` |

- A Mac makes only the Mac app. From Linux, `MAC=host scripts/release.sh` also builds on a Mac that `ssh host` reaches, and brings the result back. Run `scripts/setup.sh mac` on it once.
- Tools and SDKs go to `~/.cache/acomusic-build`. Another place: `ACOMUSIC_WORK`. An SDK you already have: `ANDROID_HOME` for Android, `SDK` for Microsoft's libraries (made by [xwin](https://github.com/Jake-Shadle/xwin)).
- Your key for Android: `ANDROID_KEYSTORE` (the file, with one key in it) and `ANDROID_KEYSTORE_PASSWORD`. Without them the APK gets a debug key.
- A Linux build runs on systems with the same or a newer glibc, so build it on an old one.
- To add a system: write `scripts/build-NAME.sh` that puts `acomusic-VERSION-NAME...` in `dist/`, add what it needs to `scripts/setup.sh`, and add a line to `matrix` in the workflow.

The Mac and Windows apps aren't signed by Apple or Microsoft. That needs paid accounts, so both systems ask before the first start.

## Trying an update before a release

Test builds take a folder in place of GitHub: `ACOMUSIC_RELEASES=folder`, with a download in it, named as in a release with a higher version. `scripts/mac/update.txt` presses the button, restarts, and runs again in the new version. On Linux `scripts/test_update.py` does all of that by itself.

## Desktop test builds

```sh
MAC=host ACOMUSIC_QUICK=1 OUT=drive scripts/build-mac.sh --features drive
MAC=host OUT=drive scripts/mac-drive.sh --parallel play repeat back
MAC=host OUT=drive scripts/playback_mac.py
ACOMUSIC_QUICK=1 scripts/build-windows.sh --features drive
```

The Mac keeps a signed, verified app. Windows gets `dist/acomusic-quick.exe`. These builds skip the disk image and installer. Use a different `OUT` for each concurrent Mac build. On a Mac with APFS, add `WARM_FROM=drive` when building a fresh `OUT` to clone an idle quick build's dependencies. The app, audio stretch code and Blood core build again from the new sources.

Run two or three different scripts from `play`, `repeat`, `back`, `queue` and `keep` together. Run other scripts alone. macOS chooses which player gets media keys, overlapping windows can stop drawing, and another app can take focus from the tray panel.

Use `scripts/release.sh` before shipping and for size, speed, crash reports, installation and updates. Quick builds keep panic handling, symbol stripping and audio optimisation. They skip whole-program optimisation and split compilation across more units. That can hide link failures, bugs in optimised code and timing problems. Scripted builds also have different startup and sound settings.
