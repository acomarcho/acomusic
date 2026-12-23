# pulse logbook

## Goal
A YouTube Music client with no account and no ads, written in Blood (all logic) and Rune (all UI).
Targets: macOS arm64 `.app` and Android arm64 APK, from this one repo with shared code.

Done means, on both targets:
- search songs and play one
- library of albums: create, add songs, play one song, play the album through
- play/pause, next/prev, repeat off / one / all (off = stops when the queue ends)
- lyrics when they exist, synced when possible
- searchable play history

## Constraints
- UI: minimal like Vercel/Linear. Mostly icons, text only where needed. One set of spacing, radius, type and colour tokens. Generous white space.
- Small bundles. Measure and report every size.
- No account, no ads, no yt-dlp shipped.
- Max 5 active agent threads, all Opus 5.6.
- Test on the real flow. Screenshots of both targets.
- Report evidence, not vibes.

## Decisions
1. **Rune is a Rust framework; Blood is its own language.** Blood also ships its own `ui` package, but the ask was Rune. So: Blood owns everything that is not pixels or sound output (YouTube calls, library, history, lyrics, queue) and is built as a C library. A thin Rust layer draws with Rune and plays audio with Rune's native media player.
2. **YouTube backend is written in Blood, not wrapped yt-dlp.** Evidence (2026-12-23): 8 of 8 songs gave full audio with two plain JSON calls, no JavaScript and no token. See "YouTube facts".

## YouTube facts (measured 2026-12-23 from acobox)
- Search: `POST music.youtube.com/youtubei/v1/search`, client `WEB_REMIX`.
- Audio link: `POST www.youtube.com/youtubei/v1/player`, client `VISIONOS` 1.02, itag 140 (AAC m4a, about 3 MB a song).
- `visitorData` from `/visitor_id` is required: 8/8 OK with it, 8/8 "Sign in to confirm you're not a bot" without.
- Clients `ANDROID_VR` and `IOS` look fine but return 403 past the first ~1 MB. `ANDROID` gives no URLs. A test that only fetches the first bytes would miss this.
- Links carry the caller's `ip=`, so they must be used from the device that asked.

## Log
