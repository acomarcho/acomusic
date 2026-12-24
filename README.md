# acomusic

A small YouTube Music player for macOS and Android. No account, no ads.

Search songs, keep them in albums, play an album through, repeat all, one or nothing, follow synced lyrics, and look back through everything you played.

![Now playing with lyrics on the Mac](docs/shots/mac-lyrics-dark.webp)

| | Search | Library | Album | Now playing | Lyrics |
|---|---|---|---|---|---|
| Android | ![](docs/shots/android-search-light.webp) | ![](docs/shots/android-library-light.webp) | ![](docs/shots/android-album-light.webp) | ![](docs/shots/android-now-playing-light.webp) | ![](docs/shots/android-lyrics-light.webp) |
| | ![](docs/shots/android-search-dark.webp) | ![](docs/shots/android-library-dark.webp) | ![](docs/shots/android-album-dark.webp) | ![](docs/shots/android-now-playing-dark.webp) | ![](docs/shots/android-lyrics-dark.webp) |

| Mac, light | Mac, dark |
|---|---|
| ![](docs/shots/mac-results-light.webp) | ![](docs/shots/mac-library-dark.webp) |
| ![](docs/shots/mac-album-light.webp) | ![](docs/shots/mac-now-dark.webp) |

## Size

What someone downloads, and what it is made of.

| | Download | Rust + Rune | Blood |
|---|---|---|---|
| Mac | 9.28 MB (`.app` unpacked: 14.82 MB) | one binary, 14.79 MB | inside it |
| Android APK | 8.80 MB | 13.93 MB unpacked | 1.26 MB unpacked |

Most of it is Rune's own runtime. The Blood half, with its own HTTPS client, is a little over 1 MB.

## How it is built

| Part | Language | What it does |
|---|---|---|
| `core/` | [Blood](https://github.com/anomalyco/blood) | Talks to YouTube, decides what plays next, keeps albums and history |
| `app/` | Rust + [Rune](https://github.com/anomalyco/rune) | Draws the screens and hands audio links to the system's player |

Both apps share all of it. The two halves meet in two C functions, described in [docs/CONTRACT.md](docs/CONTRACT.md).

There is no server and no yt-dlp. The app asks YouTube directly, or [LRCLIB](https://lrclib.net) for lyrics YouTube doesn't have, and everything it saves stays in its own data folder as small JSON files.

## Build

Needs Rust 1.99.1 and Blood 0.0.21 (`blood toolchain install 0.0.21`). The build uses that version even when another one is the default.

```sh
cargo run --manifest-path app/Cargo.toml     # run it here
scripts/build-mac.sh                         # acomusic.app
scripts/build-android.sh                     # signed arm64 APK
```

## Test

```sh
cd core && blood test                        # queue, albums, history, saved YouTube replies
cargo build --manifest-path app/Cargo.toml && scripts/test_ui.py    # taps through the real app
scripts/shots.sh OUT_DIR 390x844             # a picture of every screen
scripts/test_android.py                      # taps through the APK in an emulator, see the top of the file
scripts/mac-drive.sh play                    # plays real songs on the Mac, silently, see the top of the file
```

Please don't run live searches in a loop. YouTube blocks the whole network address for a while, and it happened to us.

What was tried, what worked and what didn't: [docs/LOGBOOK.md](docs/LOGBOOK.md).

Icons are from [Lucide](https://lucide.dev) (ISC). Not affiliated with YouTube or Google.
