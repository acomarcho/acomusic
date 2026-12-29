# acomusic

A small YouTube Music player for Mac, Windows, Linux and Android. No account, no ads.

**[Download it](https://github.com/acomarcho/acomusic/releases/latest)**

Search songs, albums, artists, playlists and videos. Open one, play or shuffle all of it, however long it is, and put it in your library as an album of your own.

Keep songs in albums, play an album through, repeat all, one or nothing, follow synced lyrics, also in Latin letters when they are in Japanese, Korean, Chinese, Russian or Ukrainian, and look back through everything you played.

Have music files of your own? Add their folder to the library and play them from there: MP3, M4A, AAC, FLAC, OGG, Opus, WAV and AIFF. New files show up each time you open it. Taking the folder out of the library leaves the files alone.

Turn a song up to 7 semitones higher or lower, or play it at half to double speed, each without the other. Voices keep their character. Drag for the usual values, tap a value for an exact one.

Repeat just a part of a song, from one moment to another, for as long as you like. Drag both ends, set them while you listen, or type the exact times.

On a computer, the speaker icon has the volume: point at it, scroll over it, or press it to mute.

Close the window and the music plays on, on a Mac and on Windows. A small icon in the menu bar or the taskbar has the controls, brings the window back, and quits with a right click.

Press the arrow on a song or a whole album to have it offline, with its cover and lyrics. When the network goes away while a song plays, the music waits and goes on from the same spot.

The app asks GitHub a few times a day whether there is a new version, and says so in the settings. One press there gets it, one more restarts. Nothing is downloaded without that press, and the settings have a switch to stop asking.

On a computer, friends on Discord can see what you listen to: title, artist, cover and how far along the song is. This is off until you switch it on in the settings, and pausing takes it away.

Changing phones? Export albums from the library, one, some or all, into a small JSON file, and import it on the other device. Albums that are there already are not doubled.

<picture><source media="(prefers-color-scheme: dark)" srcset="docs/shots/mac-lyrics-dark.webp"><img src="docs/shots/mac-lyrics-light.webp" alt="Lyrics that follow the song, on a Mac" width="100%"></picture>

### Desktop

| | |
|---|---|
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/shots/mac-results-dark.webp"><img src="docs/shots/mac-results-light.webp" alt="Search" width="420"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/shots/mac-library-dark.webp"><img src="docs/shots/mac-library-light.webp" alt="Library" width="420"></picture> |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/shots/mac-album-dark.webp"><img src="docs/shots/mac-album-light.webp" alt="An album" width="420"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/shots/mac-tune-dark.webp"><img src="docs/shots/mac-tune-light.webp" alt="Pitch and speed" width="420"></picture> |

<details><summary>Windows</summary>

<img src="docs/shots/windows-now-dark.webp" alt="Now playing on Windows" width="640">

</details>

### Phone

| Now playing | Lyrics | Library | Album |
|---|---|---|---|
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/shots/android-now-playing-dark.webp"><img src="docs/shots/android-now-playing-light.webp" alt="Now playing" width="210"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/shots/android-lyrics-dark.webp"><img src="docs/shots/android-lyrics-light.webp" alt="Lyrics" width="210"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/shots/android-library-dark.webp"><img src="docs/shots/android-library-light.webp" alt="Library" width="210"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/shots/android-album-dark.webp"><img src="docs/shots/android-album-light.webp" alt="An album" width="210"></picture> |

| Search | Offline | Pitch and speed |
|---|---|---|
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/shots/android-search-dark.webp"><img src="docs/shots/android-search-light.webp" alt="Search" width="210"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/shots/android-offline-dark.webp"><img src="docs/shots/android-offline-light.webp" alt="Offline" width="210"></picture> | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/shots/android-tune-dark.webp"><img src="docs/shots/android-tune-light.webp" alt="Pitch and speed" width="210"></picture> |

All pictures are the real app, on a Mac, a Windows laptop and the Android emulator. They follow your light or dark theme.

## Size

| | Download | On your device |
|---|---|---|
| Mac | 7.6 MB `.dmg` | 15.3 MB |
| Windows | 8.2 MB installer, or 20.8 MB as one portable `.exe` | 20.8 MB |
| Android | 9.1 MB `.apk` | 15.6 MB |
| Linux | 11.9 MB `.tar.gz` | 24.2 MB |

Most of it is Rune's own runtime. The Blood half, with its own HTTPS client, is about 1.4 MB.

## How it is built

| Part | Language | What it does |
|---|---|---|
| `core/` | [Blood](https://github.com/anomalyco/blood) | Talks to YouTube, fetches songs into files, decides what plays next, keeps albums and history |
| `app/` | Rust + [Rune](https://github.com/anomalyco/rune) | Draws the screens and lets the system's player read the song file while it grows. The ones of Windows and many Linux systems can't read YouTube's files, so there the app plays them itself |
| `app/romanize/` | Rust | Writes lyrics in Latin letters, on the device. The first Japanese song needs a file of 3.4 MB, which the app fetches from this repo and keeps |
| `app/stretch/` | Rust | Changes the pitch and speed of the music, only used when one of them isn't normal or a part repeats, and for every song on Windows and Linux |

All apps share all of it. The two halves meet in three C functions, described in [docs/CONTRACT.md](docs/CONTRACT.md).

What differs between systems is behind one trait, `Platform` in `app/src/platform.rs`: the system's player, media keys, the lock screen, certificates, and where that player behaves in its own way. Each system has a file in `app/src/platform/` with only what is different there. The app gets one handed to it when it starts, and tests hand it a made-up one. To add a system, write its file and name it at the top of `platform.rs`.

There is no server and no yt-dlp. The app asks YouTube directly, or [LRCLIB](https://lrclib.net) for lyrics YouTube doesn't have or knows no times for, or [VocaDB](https://vocadb.net) for how the kanji of a Japanese song are sung, or this repo for how Japanese is read, and everything it saves stays in its own data folder: small JSON files, and one `.m4a` per song. Covers it has shown are kept in the system's cache folder, at most 1,000 of them or 32 MB. If you switched it on, the app also tells the Discord app on the same computer which song plays.

Files from a folder are played by the app itself on every system, and a kind it can't read goes to the system's player. `Disk` in `app/src/local.rs` is how the app gets at folders: plain paths on a computer, and on Android the system's own folder access, so the app needs no permission to read storage.

A song plays the same way whether it is kept or not. Blood fetches it in pieces of up to 1 MB into a file, and the player reads that file from the first piece on. Closing the app or losing the network costs at most one piece. Songs nobody keeps are a cache of at most 256 MB.

## Build

Needs Rust 1.99.1 and Blood 0.0.21 (`blood toolchain install 0.0.21`). The build uses that version even when another one is the default.

```sh
cargo run --manifest-path app/Cargo.toml     # run it here
scripts/setup.sh linux                       # get what a build needs: linux, windows, android or mac
scripts/release.sh linux                     # make the download, into dist/
```

One tag builds all of them on GitHub. That and the rest: [docs/RELEASING.md](docs/RELEASING.md).

## Test

On Linux, `scripts/check.sh` builds the app and runs the Blood, Rust, audio, certificate and headless UI tests together. The UI uses saved replies and each case gets a fresh data folder. Linux debug builds skip Blood optimisation, except on GitHub.

Before the first build in a new Linux checkout, `scripts/seed-linux.sh /path/to/warm/checkout` can copy the dependencies from a trusted build on the same computer. It needs rsync and flock, matching Cargo files and an idle source. Keep a separate target directory in each checkout so one build can't replace another's app.

```sh
(cd core && blood check && blood test)      # queue, albums, history, song files, saved YouTube replies
cargo build --manifest-path app/Cargo.toml && scripts/test_ui.py    # taps through the real app
scripts/test_update.py                       # the app replaces itself with a new version, on Linux
scripts/test_mpris.py                        # Linux' media controls, with a desktop bus and a silent speaker of its own
scripts/test_certs.py                        # an https server on this machine, with certificates the app holds
scripts/shots.sh OUT_DIR 390x844             # a picture of every screen
scripts/test_android.py                      # taps through the APK in an emulator, see the top of the file
scripts/mac-drive.sh play                    # plays real songs on the Mac, silently, see the top of the file
scripts/playback_mac.py                      # the short playback check on the Mac
scripts/playback_android.py                  # the same in the emulator
```

**A test run takes about 2 minutes and never more than 5**, for releases too. Builds don't count. So there are no runs of whole playlists here: the playback checks play one short song from start to natural end and jump near the end of longer ones. They can't see trouble in the middle of a long song.

Please don't run live searches in a loop. YouTube blocks the whole network address for a while, and it happened to us.

Every pull request runs what `scripts/check.sh` runs on GitHub by itself (`.github/workflows/check.yml`), in about 4 minutes. So while coding, run only the cases a change is about, like `scripts/test_ui.py add_to_the_queue`. The emulator, the Mac and real playback stay by hand.

What was tried, what worked and what didn't: [docs/LOGBOOK.md](docs/LOGBOOK.md).

MIT, see [LICENSE](LICENSE). Icons are from [Lucide](https://lucide.dev) (ISC), and what `app/romanize/` knows about languages is from others too, see its [NOTICE](app/romanize/data/NOTICE). Not affiliated with YouTube or Google.
