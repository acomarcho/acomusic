# pulse

A small YouTube Music player for macOS and Android. No account, no ads.

Search songs, keep them in albums, play an album through, repeat all, one or nothing, follow synced lyrics, and look back through everything you played.

![Now playing with lyrics](docs/shots/mac-lyrics.png)

## How it is built

| Part | Language | What it does |
|---|---|---|
| `core/` | [Blood](https://github.com/anomalyco/blood) | Talks to YouTube, decides what plays next, keeps albums and history |
| `app/` | Rust + [Rune](https://github.com/anomalyco/rune) | Draws the screens and hands audio links to the system's player |

Both apps share all of it. The two halves meet in two C functions, described in [docs/CONTRACT.md](docs/CONTRACT.md).

There is no server and no yt-dlp. The app asks YouTube directly, and everything it saves stays in its own data folder as small JSON files.

## Build

Needs Rust 1.99.1 and Blood 0.0.19.

```sh
cargo run --manifest-path app/Cargo.toml     # run it here
scripts/build-mac.sh                         # Pulse.app
scripts/build-android.sh                     # signed arm64 APK
```

## Test

```sh
cd core && blood test                        # queue, albums, history, saved YouTube replies
cargo build --manifest-path app/Cargo.toml && scripts/test_ui.py    # taps through the real app
scripts/shots.sh OUT_DIR 390x844             # a picture of every screen
```

Please don't run live searches in a loop. YouTube blocks the whole network address for a while, and it happened to us.

What was tried, what worked and what didn't: [docs/LOGBOOK.md](docs/LOGBOOK.md).

Icons are from [Lucide](https://lucide.dev) (ISC). Not affiliated with YouTube or Google.
