# acomusic logbook

The app was called pulse until 2026-12-23. Older notes and the v0.1.0 release still use that name. The app id changed from `dev.pulse.app` to `dev.acomusic.app`, so Android installs it as a new app: the old one stays, and albums saved in it don't move over.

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
3. **The core keeps nothing in memory.** Each call reads and writes small files, so killing the app loses nothing and the queue comes back after a restart. A call takes 0.1 to 0.2 ms.
4. **One big reply buffer, never a retry.** Retrying a too-small reply would apply the change twice (two albums made).

## YouTube facts (measured 2026-12-23)
- Search: `POST music.youtube.com/youtubei/v1/search`, client `WEB_REMIX`.
- Audio link: `POST www.youtube.com/youtubei/v1/player`, client `VISIONOS` 1.02, itag 140 (AAC m4a, about 3 MB a song).
- `visitorData` from `/visitor_id` is required: without it, 8/8 "Sign in to confirm you're not a bot".
- **Not every visitor id is good.** 16 of 48 fresh ids gave links that 403 after ~1 MB, on every song, and the same 16 failed again later. They share experiment group 52227522. My first "8/8 OK" came from one lucky id. So `stream` asks for the last byte, swaps a bad id for a new one, and the good one is saved.
- Clients `ANDROID_VR` and `IOS` look fine but return 403 past the first ~1 MB. `ANDROID` gives no URLs. A test that only fetches the first bytes would miss this.
- Links carry the caller's `ip=`, so they must be used from the device that asked.

## Log
- Core first (queue, albums, history): type-checked on the first try, 345 KB as a shared library.
- YouTube in pure Blood, including TLS: search ~0.4 s, audio link ~0.2 s, lyrics ~0.2 s, four songs in parallel in 1.2 s. The library grows to 2.3 MB on Linux x86-64 with HTTP and TLS in it.
- Screens first rendered headlessly on Linux with `--snap`, which made layout work fast: change, build in 9 s, look at ten screens at two sizes.
- **We got this address blocked from YouTube Music search.** Stress tests sent several hundred searches in under an hour, and Google started answering 403 "automated queries". Playback, visitor ids and lyrics kept working. We stopped searching, did not try to get around it, and moved screenshots and tests to a saved reply (`app/fixtures/songs.json`). Search answered again about 40 minutes after we stopped. Lesson: recorded replies first, live checks one at a time.
- Covers downloaded but never showed on the search screen. Waking the window isn't enough: Rune only rebuilds a screen when state says it changed. Fixed by reporting a change when a cover arrives.
- Lists build only the rows in view, so a long history draws like a short one. With 5,000 plays saved (the cap), reading them takes 5 ms, a filtered search 2 to 4 ms and starting a song 6 ms on this PC.
- `scripts/test_ui.py` taps the real buttons headlessly and checks the files Blood saved: 12 cases, a few seconds.
- Blood size: 2.30 MB with the full HTTP client, 1.97 MB with the single-request one, 1.47 MB after `--opt z --lto full`.
- Rune size: about 13 of the 16 MB of code on Linux is Rune's own runtime. Turning features off helps a little, but the famous 400 KB hello world uses a different, much smaller core without scrolling lists or text fields.
- YouTube adds " - Topic" to artist names on about 1 in 10 replies, at random. We strip it.
- One song took 17.9 s once. 360 later requests never did it again. Later a plain search failed because the connection itself hung for 10 s, which would explain it. A connection that isn't up in 3 s is now tried once more, and a request gives up after 20 s instead of 60.

- A fresh reviewer found what we had missed: a damaged save file broke every button for good, a full disk looked like an empty library, and a double tap on the bin deleted an album. All fixed with a test that failed first.
- Songs now enter the history after 5 seconds of listening, so skipping through a list doesn't fill it. This also took the biggest file write out of the tap that starts a song.
- Repeat one and "back to the start" now jump inside the loaded song. Before, each round asked YouTube for a new link and left a gap.
- A song whose link dies gets a fresh link once and carries on where it was. Links last about 6 hours and only work from the network that asked.
- Mac: every song ran twice as long. YouTube's m4a states its length up front and again piece by piece, and Apple's player adds the two up, then plays silence. We halve it and end the song on time.
- Mac size: 18.15 MB with all of Rune, 14.25 MB shipped, 8.94 MB zipped. Without `layer-effects` covers vanish and fades turn into hard cuts. Without the menu features Cmd+W stops working. So both stay. Dropping `svg` changed no pixel.
- Panic messages carried the full source paths, user name included. `--remap-path-prefix` cut 0.1 MB and the name.
- Mac in use: first window 0.2 s after launch, sound usually 1 to 1.5 s after a click (2.8 s once). Playing takes 78 MB and 2 to 4% of one core, idle 44 MB and 0.1%. Paused and hidden takes 0.02%.
- Mac tests run the real app at volume 0 without taking focus: `--features drive` plus `scripts/mac-drive.sh`. Rune stops drawing a covered window, so for pictures it floats past the screen edge with a strip showing.
- Rune's media keys only work while its window is in front. The Now Playing panel and keys that always work took 75 lines of our own (`nowplaying.rs`).
- Android plays on with the screen off. Rune pauses every player when the app leaves the screen, drops its own message about it, and then ignores a plain "play". So `Sound.kt` nudges the app after each stop, and we send pause, then play.
- Rune's player goes quiet when a call takes the sound but keeps saying it plays. `Sound.kt` now asks Android for the sound itself: it pauses for calls and other players, and carries on after a call.
- Leaving out Rune's full shader set saved 0.4 MB, passed every playback test and drew no covers. The Android test now counts colours in the cover.
- The APK went from 10.3 to 9.0 MB: no unwind tables, identical functions folded, no layer effects. On the emulator a tap takes 0.4 to 0.5 s to sound, and the app uses 86 MB while playing.
- `scripts/test_android.py` taps the real app in the emulator: 16 cases, plus a full first run with one live search when asked.
- Screen reader support on the Mac costs 0.57 MB (0.34 zipped). It stays, because nearly every button is only an icon. Not tried with VoiceOver yet.
- Dropping `svg` on Android too took the APK from 8.97 to 8.80 MB.
- Final sizes: Mac binary 14,820,800 bytes, `.app` 14,851,024, zip 9,283,099. APK 8,803,021 (`libpulse.so` 13,925,560, `libpulse_core.so` 1,266,352, dex 315,216).

## Not done or not known
- Nobody has listened to it. Tests read the player's clock and Android's mixer, with the sound off.
- No real phone. Android ran only in an arm64 emulator on the Mac.
- VoiceOver, physical media keys and the edge swipe back were not tried.
- After a network cut mid-song, the clock on Android's lock screen ran ahead by about the length of the cut. (Fixed in round 2.)
- Songs didn't start when the disk was full, because the queue is saved first. (Fixed in round 2.)
- The Mac app has no Apple developer signature and the APK uses a debug key.
- It all rests on YouTube's private API, which can change any day.

## Where Blood helped
- `check` plus 27 tests runs in about 3 s, and `needs`/`fails` in a signature show exactly which functions touch the network or disk.
- Faking the network takes 15 lines, so "first visitor id is bad, second works" is a plain test.
- Most errors name the fix. One library file works from Rust through a two-function C interface, on Linux, macOS and Android.

## Where Blood fought us
- Returning something found inside a borrowed JSON document is refused; the owned `Value` type works.
- `let x = list.get_view(i) ?? return` followed by using `x` fails with an internal "UseUninit" error. Looks like a compiler bug.
- No Android static library and no x86-64 Android, so Android ships two `.so` files and needs an arm64 emulator.
- DNS on Android is broken in 0.0.19: it reads the system's address record in the wrong field order. Worked around with 20 lines of C.
- No decompression in the HTTP client. Asking YouTube for only the fields we use took a lyrics reply from 634 KB to 5 KB.
- TLS is Blood's own, 1.3 only and not audited. IPv4 only.
- `--lto` doesn't build on a Mac in 0.0.19: "use of undefined value '@llvm.fshr.i64'". The Mac core uses `--opt z` alone.

## Where Rune helped
- Media playback, media keys, back gestures, virtual lists, fades and headless screenshots are built in.
- Same screens on Linux, macOS and Android from one file.

## Where Rune fought us
- There is no text-changed event, so live filters compare the text before each frame.
- A row inside a virtual list silently loses its own key to the list's key.

# Round 2: endless search, offline songs, playback that never breaks (2026-12-24)

Branch `feat/offline-and-endless-search`, from `main` at fc978bb. One PR.

## Goal of this round
Done means one open PR with:
1. Search keeps loading through YouTube's own continuation until there really is no more. No duplicates, no jumping list, a quiet loading state, a retry when a page fails.
2. Songs and whole albums can be kept offline and play with no network. Written in Blood, no yt-dlp.
3. Playback never breaks, streamed or offline, on the Mac and on Android. **A test run takes about 2 minutes and never more than 5** (see "How long tests may take"). Renewing a link mid-song only as a last resort, and written down.
4. Bugs found by using both apps like a person, and fixed.
5. Real Blood and Rune bugs reported with a clear repro, after a duplicate search and a check on the newest version.

The PR shows both apps, sizes before and after, playback counts per platform, and what doesn't work.

Not in this round: accounts, playlists from YouTube, video, other platforms, a real phone.

Sizes to beat (v0.1.1): Mac binary 14,787,584, `.app` 14,817,817, zip 9,279,186, APK 8,803,027 bytes.

## Decisions of this round
1. **One path for streaming and offline.** Blood fetches a song in 1 MB pieces into a file, one call per piece, and the player reads that file while it grows (Rune's `ByteStream`). Stopping is not calling again. Resuming is calling again. A killed app loses at most one piece. Link trouble stays in the fetcher, so the player never meets a dead link.
   Looked at instead: (a) keep streaming by link and add a separate downloader: two paths to keep right, and a dead link still reaches the player; (b) download whole songs before playing: simplest, but an hour-long song would take about 10 s to start; (c) a small web server inside the app: works with any player, but more parts and an open port.
2. **Song files are named by YouTube id**, so a song in three albums is stored once.

## Log of this round
- Search pages, recorded once: the next page asks the same address with `&ctoken=T&continuation=T&type=next`. The last page has no `continuations`. Pages repeat songs (5 of 20 on one page). 1 of 10 pages timed out, so retry is a normal case.
- A 1 MB piece takes 0.2 to 0.35 s. A whole 2.8 MB song took 0.8 s.
- Replay after the end once stayed silent on Android (`stops_after_the_last_song`). Rune's Kotlin worker reads its orders, then decides to sleep. A jump landing in between makes it skip the sleep with its old "all played" flags, so it reports the end a second time and stays there. From reading the source; the proof is still to come.
- Endless search: the app asks for the next page when 8 rows are left below the ones in view. Blood drops repeats and passes over up to 3 pages without a new song. After that, or after a failure, only a tap on the last row asks again.
- All nine recorded pages went through the Blood code: 54 different songs from 60 rows, 71 from 80, and 36 from 36 where the list ended by itself. Live, with the trimmed `fields=`, page 1 gave 20 songs in 0.35 s and page 2 gave 15 new ones in 0.83 s, both with a token.
- A new search answered within about 0.2 s opened scrolled down to where the old list was, because Rune still had the old list's position. The results now have their own key per search.
- Asking again on every scroll after a page with nothing new made 3 requests in one swipe. A test caught it, hence the tap.
- **Apple's player walks through every fragment before the first sound.** The first marathon showed it: 7 s of waiting for a 9 minute song, 16 s for 19 minutes, 27 s for 42 minutes. YouTube's files are cut into 10 s fragments. I tried the length in seven places in the header, a reader that says it can't jump, and a plain local web server: all the same on macOS 26.3. A playlist (HLS) with each fragment's place and length starts in 0.6 s, gives the exact length and seeks exactly. The file's own index (`sidx`) has all the numbers.
- So on the Mac the growing file goes to Apple's player as a playlist, over a web server only this computer can reach (`app/src/playlist.rs`, option c above, now needed). The old trick that halved Apple's doubled length is gone, and so is my first fix, which blanked lengths in the header.
- Held all data back for 107 s: Apple's player waits, gives no error, asks for nothing twice and goes on from the same spot.
- Android's replay bug: a player that reached its end is never used again. A new one opens on the same local file.
- Rune refuses every playlist on a Mac: it asks for an audio track before playing, and Apple lists none for a playlist yet (rune#11950). So the Mac app talks to Apple's player directly (`app/src/apple.rs`, about 100 lines) and no longer links Rune's Mac player, which made the app 90 KB smaller.
- Proven with a standalone Rune app: the stale end after a jump, 10 of 300 rounds, 0 with a fix (rune#11947). After a sound ends its thread keeps using 95% of a core, paused or not (rune#11948). The last 70 ms of a sound are never heard on Android (rune#11949). The first two can't reach us any more, because a player that ended is thrown away. The third is still there.
- 100 s without network, 1 s after a song began: a minute of music plays on, then it waits, and it goes on from the same second when the network is back. If the queue gets to a song that isn't here yet, the app now also waits (up to 5 minutes) where it used to give up.
- The next song is fetched as soon as the current one is whole, so it starts at once, also without network.
- **Blood 0.0.21** replaces 0.0.19. Its fix for Android's name lookups let us drop 20 lines of C and a Blood file. It shares the connect time between a server's addresses, and YouTube has 8, so our 3 s became 375 ms each. Servers 360 ms away connected in 3 of 3 tries on 0.0.19, 0 of 3 on 0.0.21, and 3 of 3 once the second try may take 8 s (blood#3254). Cost: a dead network is noticed after 11 s instead of 6, the zip grew 32 KB and the APK 45 KB.
- Review, first round. Fixed: a full disk left no room to save the library, so nothing would play (the unfinished song now goes); jumping back during an outage stayed silent on Android, because Rune's thread waits for bytes and hears nothing (it gets a new player); bytes without their link could mix two files (they start over); a cover that failed on a lost network was never tried again; one song YouTube changed held up the rest of an album; a phone waiting to play for hours could not sleep (after about 5 minutes the music is paused, and the fetching goes on).
- Not changed: letting go of an album also lets go of its songs in other albums. A song is on the device or it isn't, and every row shows which.
- Review, second to fourth round. Fixed: the lock screen kept saying "playing" after the app had given up, and the phone stayed awake; a song without a cover held up every download behind it; a busy YouTube server (429, 503) counted as a refused song, so good songs were skipped; the next song was fetched ahead only once, so a queue built by hand had gaps; pressing play after a long outage could do nothing for a minute; a song without lyrics showed an error offline.
- The long outage test then found that Rune's Android player tells an old position right after play, and the lock screen kept it. The app now corrects the lock screen when it strays by more than 1.5 s, and gives Android's clock speed 0 while the music waits. (Android's own "buffering" state takes the pause button away.)
- Six minutes without network: Android pauses after about 5 minutes and lets the phone sleep, and the next press of play goes on at once. On the Mac Apple's player gives up after 4.5 minutes of waiting, gets a successor, and goes on from the same second.
- Not changed: "Saving songs" shows no notification on Android 13 and later unless the user allows notifications, because the app doesn't ask. The songs are saved anyway and the app shows the progress.
- Review, fifth and last round: fine in normal use. Not changed: if `library.json` got damaged while songs are being saved, that song would be fetched again and again. Only the app writes that file, whole or not at all, so this needs a broken disk.
- Not changed: after the app was swiped away during a download, saving goes on, but Android may stop it when the app is left again before the next song is done. It goes on when the app is opened.

## How long tests may take
**About 2 minutes for a test run, never more than 5. Builds don't count. This holds for releases too.** Marchotridyo decided this on 2026-12-24, because hours of playback held everything up. Please don't bring the long runs back.

| | What it does | Time |
|---|---|---|
| `scripts/playback_mac.py` | an 88 s song from start to natural end and into the next; a song without network; a 42 minute song's start and end | 94 s |
| `scripts/playback_android.py`, two emulators | the same, judged by Android's own log | 99 s |
| `scripts/test_android.py`, two emulators | all 23 normal cases | 182 s |
| its two outage cases, two emulators | only when named | 79 s |

- The outage cases used to wait 6 minutes. Test builds now pause the music after 45 s without network instead of 5 minutes (`ACOMUSIC_PATIENCE`), so they check the same thing sooner.
- **What the short check can't see: trouble in the middle of a long song.** It only hears the start and the end of those.
- One case failed twice in the full run and passed alone. The cause was the phone call case before it: for a moment after a call Android's call banner takes every tap. Android's log named it (`Interaction with: NotificationShade`). That case now waits 3 s, and 8 of 8 taps arrived. The app was fine.
- A picture of the emulator's screen is 10 MB, up to 9 s from the Mac. Zipped on the emulator first it takes under half a second.

## Playback results of round 2
From the long runs, before they were dropped: 24 songs from 88 s to 42 minutes (pop, rock, jazz, classical, game music, 1959 to 2017), 3 hours of music, no jumps, on 02e2f1b. The app code after that only changed settings for test builds.

| | Streamed | Kept offline, no network |
|---|---|---|
| Mac | 24 of 24 whole | 24 of 24 whole |
| Android emulator | 24 of 24 whole | stopped early: 22 of 22 finished songs whole, 2 long ones cut off by the stop |

- Mac: Apple's player, five silent copies side by side, 0 failures and 0 s standing still. The offline copies ran in a sandbox where only this computer itself can be reached. Streamed sound began after 2.3 to 2.8 s with ten copies starting at once, normally after about 1 s. The next song in a queue starts within 0.5 s.
- The very first pass on the Mac showed the 7 to 27 s wait for long songs.
- Android: judged by Android's own log, which has the exact time of every change. Songs ran for their length within 0.3 s, and the next one began about 0.1 s later. Three ran 0.6 to 0.8 s longer. Two of those were in the same three minutes on both emulators, which points to the busy Mac, but that isn't proven.
- No link was renewed or swapped in the middle of a song in a way the player could notice: it only ever sees a local file.

## Workarounds in this round, and why
1. **A playlist and a web server on the Mac** (`playlist.rs`), only reachable from the same computer. Apple's player reads a whole YouTube file's fragments before the first sound. Tried first: the length in seven places of the header, a reader without jumps, a plain web server.
2. **Apple's player directly** (`apple.rs`), because Rune's can't open a playlist (rune#11950).
3. **A fresh Android player after the end, and for a jump or play while the music waits for bytes.** Rune's player reports an old end again (rune#11947), burns a core (rune#11948), and hears nothing while it waits in a read.
4. **The lock screen's clock is checked against the real position**, because Rune tells an old one right after play.

## What doesn't work, or wasn't tried (round 2)
- Trouble in the middle of a long song isn't covered by the tests any more, see "How long tests may take".
- No real phone, and nobody has listened. Sound was checked through Android's mixer and the position of Apple's player.
- The last 0.07 s of every song is cut on Android (rune#11949).
- A long song arrives front to back. Jumping far ahead right after it started waits until it is that far, about 10 s for a 42 minute song on a fast line and a minute on a slow one.
- Songs are AAC at 128 kbit/s, about 1 MB a minute. There is no list of how much space they take.
- Letting go of an album lets go of its songs in every album.

# Round 3: changing an album while it plays (2026-12-24)

Branch `fix/album-changes-while-playing`, on top of round 2.

## The bug and its cause
An album with a and b plays on repeat all. c, d, e and f are added to it. Only a and b keep playing. Pressing play handed the queue a copy of the album's songs, and nothing said where they came from, so a change to the album had nowhere to go.

## The rule
**The queue remembers the album it was started from. A song that joins or leaves that album does the same in the queue.** The app now says "play album 3 from song 0" and the core takes the songs itself.

- Joining: at the end of the queue, unless the song is in the queue already.
- Leaving: gone from the queue. The song that plays is left alone, and goes when the music moves on (`queue.leaving`).
- Deleting an album is every song leaving.

Looked at instead: no list in the queue at all, just "album 3, song 2", worked out from the album each time. But people also queue songs by hand and drop them, so that needs lists of extra and dropped songs on top. And with a, b and a hand-queued x, a song added while x plays would land before x, and without repeat never be heard. So the queue keeps its own order.

## What follows from it
- Repeat one keeps repeating its song, also one that was taken out, until someone presses next.
- A song dropped from the queue by hand stays dropped when others join.
- A song queued by hand and then added to the album is heard once a round, not twice. Taking it out of the album takes it out of the queue too, because nothing marks who put it there.
- Without repeat, a hand-queued song that has already played doesn't come again when it is added to the album.
- After the only song left was taken out, the music stops at its end, also on repeat all.
- After the last song ended, adding to the album doesn't start the music. "Add to queue" still does.
- Another album, or a single song played from search or history, changes nothing.
- A restart changes nothing: the album is saved with the queue.
- A `library.json` from 0.2.0 opens with everything, the queue too. That queue doesn't know its album, so it follows it from the next time the album is played.
- The app can't reorder songs, so there was nothing to check there.

## Log of this round
- The first version of "leaving" walked the list by its old length and crashed the core (the app said "something broke", the music played on). The random test found it before the first tap on a phone did.
- `scripts/mac-drive.sh` can now click: the app hands its own window a mouse event, so the pointer and the focus on the Mac stay where they are.
- A fresh reviewer ran 9,000 random steps against the rule and found nothing that sticks, loops or restarts. The choices above are the ones it questioned.

## Results of this round
| | Result |
|---|---|
| Core tests (`blood test`) | 60 of 60, 12 of them new. The first one failed before the fix |
| Buttons, headless (`test_ui.py`) | 23 of 23, 2 new. Both failed before the fix |
| Android, two emulators on the PC (`test_android.py`) | 24 of 24 in 295 s, 1 new of 67 s |
| Mac (`mac-drive.sh album`, new) | ran through in 62 s |

The tests jump near the end of each song. Once, by hand, nothing was jumped: an album of 2 songs was started, 4 more were added with taps and clicks while the first one played, then every song ran to its natural end, all 6 and into the next round:
- Android, screen off: 7 changes of song in 18 minutes, sound at every look (about one a second).
- Mac: 6 changes of song in 22 minutes, the next song within about half a second.

Two older Android cases failed once each on the way, both because of the test:
- `network_lost_mid_song` cut the network when only 30 s of the song had arrived, then expected music at 1:40. It now waits for 2 MB first.
- `paused_stays_paused`: on the PC's slow emulator a tap right after coming back from Home can get lost before the app hears of it. "Repeat" got lost 7 times in 16 as well, and never with 1.5 s more. The build from before this change did it too.

## Not done
- No real phone, and nobody listened: the sound was off, as in round 2.
- The Offline page's "Play all" has the same gap: it plays a copy of the kept songs, so a song kept meanwhile doesn't join. (Fixed in round 4.)

# Round 4: changing the Offline page while it plays (2026-12-24)

Branch `fix/offline-changes-while-playing`, from `main` at 05ff77e.

## The bug and its cause
Songs a and b are kept offline and "Play all" plays them on repeat all. c is kept meanwhile. It shows on the page, but only a and b keep playing. The same cause as in round 3: "Play all", and a tap on a song there, gave the queue a copy of the list.

## The rule
**The queue remembers the list it was started from, an album or the Offline page (`queue.source`). A song that joins or leaves that list does the same in the queue.** Everything in "What follows from it" of round 3 now holds for the Offline page too. Keeping an album is all its songs joining, letting it go is all of them leaving.

The app says `play_list` with the album or the page. `play_album` and `queue.album` are gone. `join` and `leave` in `queue.blood` say which list changed, and do nothing when another one plays. So an album doesn't notice songs being kept, and the page doesn't notice albums being changed.

## A song that joins before it is here
A song joins as soon as it is kept, not when its download is done. Otherwise its place would depend on the download, and the downloader would have to write to the library from its own thread, at the same time as the app does.

- **With network:** nothing special. The player and the downloader want the same file and take turns, as before.
- **Without network:** the music used to wait for the song, and was paused after 5 minutes, with other songs ready on the device. Now the Offline page passes over it: after the second failed try the next song that is here plays (`missing`). The song stays in the queue and plays in a later round, once it has arrived.
- The same when the network goes in the middle of a song that is only partly here: what is here plays first.
- With nothing else to play it waits, as before: without repeat when no later song is here, or when no song is here at all.
- On repeat one it waits too. That is the one song someone wants to hear.
- Albums and single songs still wait, so a tunnel costs an album no song.
- Also when the disk is full. Songs YouTube refuses are passed over, as before.
- Without repeat, a song that was passed over isn't played later. It would come out of order, or start by itself after the end.
- Where the network is there but swallows everything, one try takes about 11 s, so it can be quiet for over 20 s before the next song comes.

## Old files
Albums, history and kept songs stay, and so does the queue. It only forgets which album it was started from, until that is played the next time. Tested with a `library.json` from 0.2.0 and with one that has round 3's `queue.album`.

## Log of this round
- A fresh reviewer read the change and ran random steps through the core. The rules for joining and leaving held. Fixed from its list:
  - On the Mac a song that is only partly here still got stuck. Apple's player stops at the end of the last whole 10 s fragment, before the last byte, so the app didn't see that the music had run out. Now a player that says it waits counts too. Proven with a 42 minute song whose download was cut: it played to 29.8 s, and 4 s later the next song played.
  - A full disk could cut off music that was still playing.
  - On repeat one the music moved to another song and stayed there.
  - Every failed try woke the downloader early, for albums too.
- Two runs broke off because of the test, not the app. On the Mac "previous" restarted the song, because more than 3 s of it had played. On Android the history got new rows on top while music played, so a tap learned earlier hit another song.
- The first full Android run was too long: 22 of 22 passed, but in 320 s, with slower downloads than in round 3. Cases that showed the same thing twice are now one: `repeat_all_goes_round`, `next_song_by_itself`, `stops_after_the_last_song` and `quiet_after_the_end` are part of others. Two cases about saving use an album of two songs instead of five, and the long cases go first.
- The next two full runs failed (2 of 20, and 6 before it was stopped) while two other threads were building on the same PC. Sound, covers and downloads came too late for the tests. Heavy jobs on that PC now take turns (`~/emu-work/turn.sh`).

## Results of this round
| | Result |
|---|---|
| Core tests (`blood test`) | 69 of 69, 9 of them new. The first one failed before the fix: "a b a b a b a" instead of "a b c a b c a" |
| Buttons, headless (`test_ui.py`) | 25 of 25 in 21 s, 2 new |
| Android, two emulators on the PC (`test_android.py`) | 20 of 20 in 297 s, the offline case is new (it replaces a shorter one). After that run it got faster and was run alone: 79 s instead of 145 |
| Mac (`mac-drive.sh offline`, new) | ran through in 62 s |
| Mac (`mac-drive.sh album`) | ran through in 60 s |

## Not done
- No real phone, and nobody listened: the sound was off. The tests jump near the end of each song.
- A full disk while the Offline page plays was only read in the code, not tried. If the disk fills in the middle of a song, the music still stops with an error where the downloaded part ends, as before.

# Round 5: albums out to a file and back in (2026-12-24)

Branch `feat/album-export`, on top of round 4.

## Goal of this round
Albums survive a new phone: pick one, some or all, save them to a file with the system's own save screen, and import that file on any device with acomusic, Android or Mac. Albums that are there already are not doubled.

## Decisions
1. **The file is JSON with everything the library knows about a song** (YouTube id, title, artist, album, length, cover link), indented so a person can read it. The id is what brings a song back; the names still say what it was if YouTube ever drops it. CSV was the other candidate: no good place for a song list inside an album.
2. **Left out: album ids and which songs are kept offline.** Both mean something on one device only.
3. **Import goes by title.** Same title is the same album: it gets the songs it misses at its end and keeps its own. Two albums may share a title ("New album" is the default), so first every album of the file whose songs are all in one of that name is done. The others go to an album of that name that holds none of the file's, or become new. Looked at instead: a lasting id in every album. It would survive a rename, but albums made so far don't have one.
4. **Import takes the same steps as a person** (create album, add song), so it follows every rule those have. For example, songs imported into the album that plays join the queue.
5. **Picking has its own page**, with the library's grid and a tick on every cover. One button ticks all. Nothing is ticked at first, so a tap on an album always adds it: one, some and all are each three taps. An extra export button on the album page would have saved one tap for a single album, but on a phone that header has no room left.
6. **Save and open, not share.** Android's save screen offers the phone's folders, and the Mac has its own window. Rune has both (`pick_save_file`, `pick_file`).
7. **At most 5,000 songs in a file, and an import stops before the library is larger than 6 MB.** The app takes the library in one piece of up to 8 MB, so one bigger file could have locked it for good. Found by the reviewer.

## Log of this round
- The Mac needs Rune's `native-file-dialog` feature for its save and open windows. Without it Rune answers with an error text.
- In one of three runs Android's file list showed the new file as "0 B". The file itself was whole each time. Rune tells Android the file is finished before writing it. With a pause of 2 s before the write it stays "0 B" every time. Reported: https://github.com/anomalyco/rune/issues/11963.
- A script can't press Save in the Mac's window: its inside belongs to another process, and a picture of it comes out blank. So `mac-drive.sh transfer` opens the real window and then answers it with a path. On Android the test taps the real buttons.
- The first rule for albums with one name matched identical ones first and then took any with that title. A reviewer broke it: export two called "New album", delete one, add a song to the other, import. The deleted one's song landed in the wrong album and another was doubled. The rule in decision 3 replaced it. A random test now changes albums between export and import, and checks that nothing of the file is missing, nothing here is lost, no album is doubled, and a second import changes nothing (300 random runs).

## Results of this round
| | Result |
|---|---|
| Core tests | 80 of 80, 11 new |
| Button tests, headless | 29 of 29, 4 new |
| Android, real app, two emulators | 7 of 7 in 280 s, 1 new: tap through Android's own save screen, wipe the app, import, import again |
| Mac, real app, new `transfer` script, light and dark | export, delete both albums, import, import again |
| Android to Mac | the file the Android app wrote gave the Mac app the same 4 albums, song for song |
| Mac playback, `album` and `offline` scripts | ran through |

The other 15 Android cases ran afterwards: 15 of 15 in 171 s.

## Not done
- No real phone, and Google Drive as a place to save was not tried: the emulator has no account. Because of https://github.com/anomalyco/rune/issues/11963 it could take the file while it is still empty, so save into Downloads and copy it from there.
- An album renamed after the export comes back under its old name, next to the renamed one.
- An album that is deleted, while another of the same name has all its songs, does not come back: every song is still there.
- From reading Rune, not tried: if Android closes the app while its save screen is open, the file stays empty and the app doesn't say so. "Exported" doesn't show either.
- A cover link in a file is taken as it is, so a file made by someone else could point one at their own server.

# Round 6: no page feels empty (2026-12-24)

Branch `feat/empty-states`, on top of round 5.

## Goal and constraints
- Every page that has nothing to show says what it is and what to do next, in as few words as possible. Every text field has a placeholder. Also pages that aren't empty but feel dead.
- Marchotridyo: "its a good minimum ui but a bit too minimum. add minimum text and make sure it looks good, professional, it can still breathe good."
- Both platforms the same, light and dark. No new colours, sizes or radii.

## Decisions
1. **One shape for every blank page** (`ui::blank`): a small icon in a thin frame, one line, at most one hint, at most one button with words. The frame is the one the "Add to" sheet already had.
2. **Search shows recent searches before typing**, not suggestions. Suggestions would need a request to YouTube at every start, and recent songs are what History is for. Six at most, saved in `library.json`, only searches that found something, each with a cross to remove it.
3. **The cross in the search field starts over**: it also takes the old results away. Before, 20 results stayed under an empty field, and the recent searches could only be seen right after a start.
4. **Tooltips**: round 5 gave every icon button one. A test now checks that none is missing.
5. **The empty library keeps its header**, because Import matters most on a new phone, and the hint mentions it. This came with the move onto round 5: the first version had one button and no header, and would have hidden Import.
6. **"Press"** in the hints, because the same words show on a phone and on a Mac.

## Pages looked at and left alone
Results, album, Offline and history with songs, the export page (it only opens when there are albums), the big player, the player bar, the short messages and the tabs. The three tab icons stay without words, because the pages now say what they are.

## Log of this round
- `scenes.rs` has a scene for every blank page, and the Mac's test builds can show them too (`scene` in drive.rs, `EMPTY=1 scripts/mac-drive.sh blank`). `scripts/shots.sh` now pictures every scene, light too.
- With a relative output folder `shots.sh` saved into the real `~/.local/share`, and all scenes shared it. It makes the path absolute now.
- `blood test` (0.0.21 and 0.0.22) can run without an end at 3 cores when the code has a type error that several tests reach. `blood check` names the error at once, so run that first. Not reported: the smallest version that shows it is still four of our own tests, and a small made-up project doesn't.
- The Android case `blank_pages` runs only by name. Inside the normal run, before the move onto round 5, it took 84 s and brought the whole run to 328 s, over the 5 minutes a run may take. The headless tests check the same pages every time.
- YouTube finds something for any nonsense word, so "No songs found" is only checked headless and on the Mac, not in the real Android app.

## Results
| Check | Result |
|---|---|
| Core tests | 81 of 81, 1 new |
| Button tests, headless | 33 of 33, 4 new and 1 rewritten |
| Android, all normal cases and `blank_pages`, two emulators, before the move onto round 5 | 21 of 21, 328 s |
| Android after the move: `blank_pages`, `pictures`, `albums_move_to_a_fresh_install`, `letting_go_deletes` | 4 of 4, 156 s, 14 blank states in light and dark looked at |
| Android after the move: the other 19 normal cases | 18 of 19 in 150 and 134 s, see below. The failed one then passed 4 of 4 |
| Mac app, `EMPTY=1 scripts/mac-drive.sh blank` | 15 states in light and dark looked at |

**Open: a song that stopped a second before its end.** `an_album_changes_while_it_plays` failed once in 6 runs. The song stood at 2:38 of 2:39 with the pause button showing, and the next one didn't start within 20 s. This round changes nothing in `player.rs` or the queue. The cause isn't known, and round 5 alone wasn't run often enough to say whether it happens there too.

Not checked: a real phone, and hovering for a tooltip on a real Mac (only that every icon button has its text).

# Round 7: another pitch and speed (2026-12-24)

Branch `feat/transpose-and-speed`, on top of round 6.

## Goal and constraints
- Pitch from -7 to +7 semitones without changing the tempo, and speed without changing the pitch, both at once, on both platforms. Marchotridyo: "must be hq not chipmunk like".
- "Chipmunk" has two causes. One is speed that drags the pitch along. The other is that a voice also has a character: resonances of the throat and mouth (formants), which stay where they are when a singer sings higher. Moving them along makes a small creature out of a grown-up.
- At normal pitch and speed the sound takes the same path as before.
- A panel that isn't cramped, for a thumb and for a mouse. The speed slider stops every 0.5, and any other value can be set too.

## Which way to change the sound
Seven ways on two real songs and one made-up mix, all with vocals, drums and bass, at -7, -3, +3, +7 semitones and 0.75, 1.25 and 1.5 times the speed. Means over those 21 cases, smaller is better:

| | Pitch error, cents | Length error, ms | Timing drift, ms | Smeared drum hits, dB | Moved formants, semitones | Changed tone colour, dB | Clicks | Samples too loud | CPU, one PC core |
|---|---|---|---|---|---|---|---|---|---|
| Sonic, what Android's `PlaybackParams` uses | 0.97 | 8 | 1.2 | 2.5 | 2.83 | 4.3 | 312 | 3 | 0.3% |
| SoundTouch (LGPL) | 0.12 | 0 | 10.4 | 4.5 | 2.85 | 3.6 | 9 | 1644 | 0.3% |
| Signalsmith Stretch (MIT) | 1.34 | 0 | 1.1 | 5.9 | 0.11 | 2.9 | 0 | 7933 | 2% |
| Rubber Band 2 (GPL), 14 cases | 0.66 | 0 | 5.7 | 6.7 | 1.33 | 2.7 | 0.2 | 3066 | 7% |
| Rubber Band 3 (GPL) | 0.12 | 0 | 2.7 | 1.8 | 0.07 | 3.4 | 0.05 | 10991 | 16% |
| Apple's `AVAudioUnitTimePitch` | 0.19 | 0 | 3.9 | 4.7 | 2.83 | 3.3 | 0 | 5124 | not measured |
| **Our own, `app/stretch`** | **0.09** | **0** | **0.4** | **1.7** | **0.06** | **2.0** | **0.05** | **0** | **6%** |

A made-up singer, where the right answer is known, says the same: 5.6 dB off for ours, 6.6 for Rubber Band 3, 8.0 for Signalsmith, 8.7 for Sonic.

**Ours**, because it is best or level in every column, costs a third of Rubber Band 3, which is GPL besides, and is the same on both platforms. The measurements were also what it was tuned with, so the ears have the last word. Nobody has listened yet.

How it works, in `app/stretch/src/lib.rs`: it cuts the music into overlapping pieces, takes each apart into its frequencies and puts them back closer together or further apart. Long pieces for bass, middle ones for voices, short ones for cymbals and drum hits. Neighbouring frequencies keep their timing to each other, or it sounds like a bathroom. A drum hit starts all of them afresh. For the pitch, the overall shape of the spectrum, which is the formants, is measured first and put back where it was. A limiter that looks ahead catches peaks.

## Decisions
1. **Two players.** The system's player at normal pitch and speed, ours for everything else. `AVPlayer` can't transpose, and Apple's audio taps don't work with the HLS playlist it plays here. Android's could, in the quality above.
2. **Trading places without a gap.** When a setting changes, the other player starts silently, gets in step until both are within 8 ms (15 on Android), and one fades into the other in 60 ms. Going back waits for one second of rest, because dragging a slider passes the middle too. A change while ours plays is just played on with, from the next bit of sound.
3. **Ours decodes the song itself** with `rune-audio` (MIT, part of Rune, pure Rust) from the same growing file. It knows to the packet what is here, fades out before a hole and goes on from the same sample.
4. **Speed from 0.5 to 2**, exact to 0.01. Slower or faster than that isn't music any more.
5. **Kept after a restart, and from song to song**, like repeat. The danger is wondering why everything sounds odd. So the values stand between the two clocks, and next to the song in the small player, whenever they aren't normal, and one tap on the page takes both back.
6. **The history counts listening**: a song counts as played after the same five seconds at any speed. "Previous" goes back to the start of the song after the same time, too.
7. **A page in the place of the cover**, see below.

## Four designs, all built in the app
Pictures of the ones turned down: `docs/shots/tune-turned-down.webp`.

| | Why not, or why |
|---|---|
| A card that comes up from the bottom | hides the song and its buttons, just when you want to hear and compare |
| Two tapes to pull along under a fixed mark | pretty, but they aren't the sliders that were asked for, and nothing else in the app works like that |
| Two chips and one slider under the position line | cramped, pushes the cover up, and only one of the two can be changed at a time |
| **A page with two sliders, where the lyrics and the queue go too** | covers nothing, song and buttons stay in reach, the sliders look like the position line |

It starts with only the two sliders. A tap on a value turns it into a text box and brings minus and plus for small steps. Round by round: the dots of the stops got the track's own height, the fill starts at the normal value, the page keeps its layout when a box opens, the icon lights up while the page is open, the values went into the phone's small player, and a phone's keyboard now hides the transport instead of squashing the page.

## Log of this round
- Notes near the seams between long, middle and short pieces partly cancelled themselves out, which wobbled at 0.75. The pieces now share their timing there.
- A lone note got 15 to 27 dB quieter when transposed, because the "shape of the spectrum" of one note is that note. A limit on how much quieter it may get brought that to 3.5 dB.
- Very clean chords had side tones at -18 dB, now -42.
- `ACOMUSIC_TUNE=3,100 scripts/test_android.py` runs any Android case with our player instead of Android's.
- **The emulator can record what it plays** (`-audio wav` with `QEMU_AUDIO_DRV=wav QEMU_WAV_PATH=...`), and the recording can be compared with the song. It showed three things the app's own log hid:
  - Rune's Android player tells its position in steps of about 0.12 s, because it fills its buffer in bursts. My check wanted a smooth clock, so on Android the players never traded places. Right after a step the position is right, so now the furthest reading in 0.4 s counts.
  - It also takes a new volume only between two bursts. Going back to normal lost a drum hit: 0.13 s at 5 to 10 dB too quiet. Now it is turned up first, and our fade waits until its position has moved.
  - The place in the song jumped by 37 ms at a trade. That was the next bug.
- **A bug the reviewer found: a hole of 23 ms every 10 s.** Most of YouTube's files begin with 1600 samples that an encoder needs and that aren't music. Only the edit list (`elst`) in the header tells of them, and the index leaves them out of the first fragment's length. So we looked up the wrong packet in every later fragment. Our fixture didn't have these samples, so no test could see it. It has them now, and in two real songs every sample is where ffmpeg puts it.
- After both fixes, the place moved by 9 and 2 ms at two trades in the recording. While both players overlap on the way back, it is about 4 dB louder for 0.1 s on Android.
- Going back to normal took over 5 s on the Mac when Apple's player started late, because playing 3% faster only makes up 30 ms in a second. The silent player now jumps again with what it learned from the first try.
- **A text box lost the phone's keyboard as soon as it opened.** With the keyboard open the page leaves out the buttons below, and that moved the box to another place in the tree, so Rune took its focus. Leaving out the last child instead of the parent keeps it. Headless runs have no keyboard, so the Android case types a value.
- **A quick drag lost its end**, about 4 in 10 on the busy emulator: the value stopped where the finger came down. When frames are slow, Rune tells of the finger coming down and going up with no move between, and the slider ignored where it went up. Now that counts, and 45 drags in a row were right. A headless test has this case.
- `ACOMUSIC_TUNE` can't be used for `network_lost_mid_song`: it asks Android's mixer whether anything plays, and our player plays silence while it waits for bytes. That ends after 5 minutes at the latest, when the app gives up waiting.
- The Android run had grown to 314 s. Its slowest step is asking what is on screen, 2 s each time, so the cases now take all they need from one look. They also jump to 2.6 s before the end of any song, not to 97% of it. Importing the same albums twice is left to the headless and core tests, which had it already.
- Other fixes from the review: leaving the app in the middle of a trade can't end in silence; the lock screen gets the new speed when it is heard and not when it is asked for; a file our player can't read plays normally instead of not at all; players that never get in step change at once after 12 s; the Android buffer is measured each time, because headphones change it.

## Results
| Check | Result |
|---|---|
| Engine and player tests in Rust | 20 of 20, 1.4 s |
| Core tests | 82 of 82 |
| Button tests, headless | 37 of 37, 38 s |
| Mac app, playback check at normal pitch and speed | 3 of 3, 94 s |
| Mac app, `scripts/mac-drive.sh tune`, `play` and `album` | pass, 22 to 60 s each. Both players within 6 ms at every trade |
| Android, all 20 normal cases, two emulators | 20 of 20, 292 s |
| Android, the same with `ACOMUSIC_TUNE=3,100` | 18 of 20 in 301 s. One case can't work like that (see above), the other was the lost drag, fixed since |
| Download, Mac and Android | 9.39 to 9.48 MB and 8.95 to 9.03 MB |
| Processor, Mac with the window hidden | 2% of a core at normal, 22 to 30% with both on. macOS puts a hidden app on its slow cores; it is 4.3% of a fast one |
| Processor, ARM emulator on the MacBook | 6% at normal, 15% in the background and 19% with the screen off with both on |

**Failed runs on the way:** the lock screen's clock was checked before the new speed was heard (318 s); a run while the position line was still hidden by the phone's keyboard (323 s), a mistake in the test; and in that same run **`pauses_for_a_phone_call` failed once, not explained**: the call rang for 12 s and the song played on. This round doesn't change how calls are heard. 40 calls in a row after that, half of them with our player on, all paused the music within 0.6 to 4.1 s. The emulator was busy, so Android was probably late to say so. In one more run a tap on the small player got lost while the test was being timed.

Not checked: a real phone, real headphones, and how it sounds. Nobody has listened yet: samples of one song are outside the repo, on the PC in `~/acomusic-pitch-work/samples`. On the Mac the recording trick doesn't exist, so there the trades are only known from what both players tell (within 6 ms).

# The Mac window moves again (2026-12-24)

## Goal
Marcho couldn't move the window by its top, and thought it couldn't be resized either. Both should work as in any Mac app.

## Cause
Ours, not Rune's. With `App::titlebar` the app draws its own title bar, so Rune switches off macOS's way of moving the window (`own_window_dragging` in Rune's `chrome/mac.rs`) and only moves it from elements marked `.window_drag()`. The docs of `App::titlebar` say so. We never marked one.

Reproduced before the fix in the same kind of build as we ship: 21 presses on empty places at the top, 0 requests to macOS to move the window, and two double clicks did nothing. Resizing was never broken: macOS does it, and the right, top and bottom edges worked in that build. Our edges are as thin as those of a plain Apple window, 2 to 3 points inside the frame, compared point by point.

The Mac runs Rectangle. It plays no part: the app never asked macOS to move, and that is counted inside the app.

## Decisions
1. **One see-through strip (`handle` in view.rs) behind the controls of each layer**: the page, the big player and the Add to sheet. Rune gives a press to the topmost thing that takes it, so buttons, text boxes and sliders keep theirs without a list of exceptions.
2. **As tall as a page's header (100 points).** People also grab the space between the buttons, as in Safari or Music. Over the sheet it is only the title bar (52), because a press beside the card closes the sheet.
3. **The box around a text field belongs to the field**, so its icon doesn't move the window.
4. **None in full screen or on a phone**, where there is no window to move.

## Tests
- `only_the_empty_top_of_a_window_moves_it` presses a grid of points at the top of every scene in two sizes. It found that a 16 point strip under the big player's header reached the page behind.
- `scripts/mac-drive.sh window` sends mouse events through the real app's queue and says WRONG when something is off. Scripted events do resize a window. They can't move one, not even a plain Apple window, because macOS follows the real pointer from there. So the script counts the requests to move that carry the press.
- `scripts/mac-drive.sh fullscreen` takes over the screen for some seconds, so run it only while nobody uses the Mac.

| Check | Result |
|---|---|
| `mac-drive.sh window`: every page, all sides of the big player, the sheet, 8 edges and corners, down to 360x560, double click and back, yellow and red button | 56 of 56, 26 s |
| `mac-drive.sh fullscreen` | in and out, no move asked for in full screen |
| Rust tests | 15 of 15 |
| Button tests, headless | 37 of 37 |

Not checked: the last bit with a real hand, which is the window following the pointer, and the look of the pointer at the edges. The Mac was in use.

# Round 8: the pitch and speed page, restyled (2026-12-24)

Branch `feat/pitch-speed-polish`, on top of round 7.

Marchotridyo, after using it on the Mac: the speed slider should move by 0.05; the values between the clocks look random, cramped and too loud; the sliders look too basic. "ui needs to be vercel-grade professional."

## Decisions
1. **The sliders are scales now**, like on a radio: one mark for every value they stop at, longer marks where a number stands, and a thin needle. The marks between normal and now are lit. The step is visible that way: 31 marks for speed, 15 for pitch. The old round knob with dots is gone.
2. **Minus, value and plus always show**, in one thin frame. Before, a tap on the value brought them, and everything next to it moved. A tap on the value still opens the text box, now in the same place.
3. **One frame around both**, with a line between. Next to the cover it starts level with the cover, and the two stand in the middle of the window together.
4. **What is changed stands across from the artist**, not above the play button: a small icon and the value for each, in the grey of the artist. The page with the sliders doesn't show it, as it says the same.
5. **The phone's small player only shows the sliders icon** when something is changed. The values took the space of the song's name.
6. **Three greys carry the order**: what you set is the brightest, then names and numbers, then marks nobody needs to read.

## Log of this round
- Numbers have digits of one width (`digits`), or the value wobbles while it is dragged.
- On a phone on its side the panel ran under the header. Below 560 points of height it scrolls now. From 800 points on it stands in the middle, below that it starts higher, so all of it fits on a 360 by 740 phone.
- `cmd uimode night yes` returns before the app has changed colour. A picture taken right after it can still be light, so check its brightness first.
- `connect()` in the emulator's `test_local.py` starts a `sleep infinity`. When a run breaks off, that sleep stays behind and keeps the output open, so `all.sh` and any `| tail` never end. End the leftover sleep.

## Results

| Check | Where | Result |
|---|---|---|
| Rust app tests, with the window fix of #8 in | Linux | 15 of 15 |
| Button tests (`test_ui.py`), with #8 in | headless | 38 of 38 |
| `tune` script, dark and light | the real Mac app | pass, 36 s each |
| `repeat_one_at_another_pitch_and_speed` | Android emulator | pass on the second try; the first pressed play while the song was still downloading |
| `lock_screen_buttons` | Android emulator | pass in all three runs |
| `pictures` | Android emulator | broke off at "the album offline" (slow download), before the pages of this round |

In two of the runs the other emulator gave up before its first case ("'Library' on screen"). Android's log shows the app open and idle there. The emulator's own Google services were busy after the start, one look at the screen took about 11 s, and the test waits 12.

The sound code is untouched, so the full sound tests weren't run again. Not tried: a real phone.

# Presses went through the big player (2026-12-24)

## Goal
With the big player open, a press on an empty place played a song of the page behind it. Nothing behind a layer that covers it may be reached: no press, drag, scroll, hover, keyboard or screen reader. All that lies on top must still work.

## Cause
Ours, not Rune's, and the same code on the Mac and on Android. Rune gives a press to the topmost element that listens for one. `now_playing` fills the window with a colour, but a colour doesn't listen (Rune's docs say so), so its empty parts passed everything on to the page. The wheel, hover and Tab went the same way.

In the real Mac app, three clicks on empty places changed the song three times in 2 s, opened History behind the player and closed the player. On Android a tap behind the cover did the same.

## Two rules
1. **What is covered stops listening.** `root` makes the page `.inert()` while the player is open.
2. **Inert isn't enough for a screen reader.** On the Mac and on Android it still reads what is inert, so the page is `.a11y_hidden()` too. I had this wrong at first, and only the look at the real Mac app (`heard`) showed it. Rune's web page export does leave inert things out, so a headless run can't see the difference.

## Looked at instead
| | Why not |
|---|---|
| `.modal()` on the player, like the sheet | puts the keyboard on its first button, so the space bar would close the player and not pause |
| A player that swallows presses | hover, Tab and the screen reader still reach the page, and it would take the drag that moves the Mac window |
| Not drawing the page | it loses its place in the list |

## Other layers
- **The "Add to" sheet** held while it was open. But the second half of a double press beside it, or on Close, landed on what had just been uncovered and played it. Rune counts presses per element, so a row can't know. Now everything ignores presses for 0.3 s after a layer closes (`closing` in lib.rs), in one place for all layers.
- **Short messages** let presses through to the row or button under them. On a phone one lies over the player's Close. Now a press sends the message away.
- Two older button tests pressed "Load more" while a message lay exactly over it. They now start without that message.
- **Over the sheet, the strip that moves a Mac's window** (the round before last) keeps its presses, so the sheet stays open there. Nothing behind it is reached.

## Tests
- `scripts/test_ui.py`: nine new cases use nine kinds of mouse and finger input and the keyboard on every control that lies hidden, for all four sides of the player, every page, the sheet and messages, wide and on a phone. Eight of them fail on the code from before. The ninth checks that all that lies on top still works.
- `scripts/mac-drive.sh covered`: clicks, double and right clicks, the wheel and hover in the real app. `heard` lists what a screen reader finds. These events only go to the app's own window.
- `nothing_behind_the_player_or_the_sheet_can_be_reached` in `scripts/test_android.py`: taps, holds, swipes, a double tap and the screen reader's list.

## Results
With the window strip and the new pitch and speed page in.

| Check | Result |
|---|---|
| Button tests, headless | 47 of 47, 54 s |
| Rust tests, with the one for the window strip | 15 of 15 |
| Mac, `mac-drive.sh covered` | the song stays until the last click, on a page that is open again. `heard` lists only the player or only the sheet, 21 s |
| Mac, `mac-drive.sh window` | 56 of 56 |
| Android: the new case, back, lyrics, playing from the library, lock screen buttons | 5 of 5, 72 s |

**Runs that failed on the way:** an emulator was too slow to show the app, or was still shutting down from the run before, three times. When that happens, the test's own `sleep` stays behind and `all.sh` hangs until it is stopped. Once, with the old pitch and speed page, the app saved its file during the taps with nothing changed in it. Not explained, and it didn't happen again with the new page.

Not checked: a real phone, a real hand on the Mac, and VoiceOver or TalkBack themselves. The tests read the lists that these two read. A headless test can't guard the screen reader part, only the Mac and Android ones do.

# Only what changes is animated (2026-12-25)

## Goal
From the cover to the lyrics, the title, position line, times and buttons faded out and in again. Only the part that really changes may.

## Cause
Rune knows an element by its place in the tree: its keys, or its number among its siblings where it has no key. An element in a new place is a new one, and by default Rune fades in what is new and fades out what is gone, in about 0.3 s.

`now_playing` built a different tree for the cover than for the other views. So the same controls had another place, and Rune faded out one set and faded in a second one. Going between two views beside each other (lyrics and queue on a phone) was already right, which is why it looked random. While both sets were there, the phone's controls also slid 24 points.

The view function runs for the whole window on every change. That is how Rune works and costs little; it then compares, and only touches what differs. So the fix is the tree and not less rendering.

## Fix
- One tree for all views: header, middle, controls. Only the middle has a key per view, so one view fades into the next.
- In a wide window the cover and controls keep their place in the tree too. They slide over to make room, and stay put between lyrics, queue and pitch.
- The artist's line has the same shape with and without the small pitch and speed values beside it.
- **The other way round:** from Search to Library the search icon *became* the word "Library", which slid over from there, because both were child 0. The headers and empty pages have keys now.

## Rule
What stays on screen keeps its place in the tree, whatever is around it. What only happens to be in the same place gets a key. In debug builds Rune warns about it: "unkeyed sibling shift".

## What looks different at rest
Nothing on a phone (18 screens, no pixel differs). In a wide window the controls are right under the cover, as they already were beside the lyrics, and not at the bottom of the window. The pitch panel is in the middle of the column the lyrics use.

## Looked at
Each switch, frame by frame, on a phone and in a wide window: which elements fade, come, go or move.

| Switch | What changes |
|---|---|
| Between cover, lyrics, queue and pitch, every way | the middle, and the dot under the button |
| Open and close the player | the player, as one layer. The page and tabs behind it don't change |
| Search, Library, History, with and without content | the page. The tabs and small player stay |
| Library to an album and back | the page, but not the frame of its header |
| "Add to" sheet, repeat, a changed pitch | the sheet, the dot, the value |

## Tests
- `only_the_middle_of_the_player_changes_with_its_view`: 14 switches, two sizes, with and without a changed pitch. Looks at 14 parts in each of 60 frames. On the old code 9 of them fade.
- `a_tab_changes_the_page_and_nothing_slides`: the three tabs, with and without content.

A mistake on the way: in a low window the cover was at the left and not in the middle. The pictures of small windows showed it, no test does.

## Results
| Check | Result |
|---|---|
| Rust tests | 17 of 17, 2 of them new |
| Button tests, headless | 47 of 47 |
| Frames of the switch to the lyrics on a phone, pixels that change in the controls | before up to 44,157, now 483 (the dot) |
| The Android app on the emulator, filmed | 222,000 pixels change in the middle, at most 278 in the controls |
| Android: back, lyrics, turning the phone, blank pages, nothing behind the player | pass |

`back_closes_one_thing_at_a_time` failed in the first run: the page was right on the screenshot, but Android's tool that reads the screen was too slow while other pictures were made on the same machine. It passed twice after. The case for what lies behind the player ran on the build before the last change, which only moves the cover in low wide windows.

Playback code is untouched, so its tests weren't run. Not tried: a real phone, and the real Mac app.

# What belongs to a song follows the song (2026-12-25)

## Goal
Reported from a real phone: with the lyrics open, another song leaves the grey bars up. Fix it for every way to change the song, make the same kind of mistake impossible, and look for it everywhere else.

## Cause
Lyrics were fetched by hand from two places: the lyrics button, and the arrival of a song's sound while the lyrics were in view. So:
1. The lyrics stay chosen when the big player closes. Pick a song from any page, open the player again, and neither place had run for the new song. The bars stayed for good.
2. With the lyrics in view they were only asked for once the new song's sound was there, and never if that didn't come.

Lyrics exist for both songs in the report and take 0.2 s to fetch, so neither YouTube nor LRCLIB was to blame. Why they came at 0:07 in one of the pictures is not explained: that is longer than the second cause accounts for.

## Decisions
1. **The song decides, not the button.** `words.rs` is told before every frame which song's lyrics are in view, and asks when that is another one. Rune's `Latest::request_if_changed` does this; its guide for React people names it as the counterpart of `useEffect`. Blood's effects are something else: they list what a function may touch, such as files or the network, and don't watch values.
2. **Lyrics carry the id of their song**, and the screen can only get them by naming a song. A late answer for another one can't be drawn.
3. **They no longer wait for the sound**, but follow the same rule as songs: skipped past within 0.4 s, never asked for.
4. **The rest stays as it is where it is worked out from the current song on each frame** (title, cover, badges, queue). Nothing there can be left over. Only what is stored next to the song can, so that is what was looked through.
5. **Failed lyrics are asked for again when the song's sound arrives.** That means the network is back.

## Everything else that belongs to one song
| What | Found | Now |
|---|---|---|
| Lyrics | left on grey bars | fixed |
| The line being sung | timing right. The next song's lyrics opened where the last one's were scrolled to, and a repeated song didn't go back to its first line | fixed |
| Pitch and speed | right: one setting for all songs, given to every new player before it sounds, also when the song changes while the two players trade places | tests added |
| Repeat | right: kept. There is no shuffle | test added |
| Place in the queue | right: the core decides | |
| Cover, title, artist | right: worked out from the current song on every frame | |
| Position and length | start over. But a finger holding the position line when the next song began made that one jump | fixed |
| Offline badge, kept or not | right: by the song's id | |
| History | right: 5 seconds count anew for every song | |
| Lock screen, notification, Mac panel | right, also while nothing is drawn. A cover that comes late is dropped. On the Mac, the pause key did nothing while the next song was loading | the key is fixed, not tried on a real keyboard |
| Passing over songs YouTube refuses | the count went on into the next queue, so after a queue of only such songs the next one stopped at its first | fixed |
| Giving a song a new player when its own breaks off, once per 30 s | the 30 s went on into the next song | fixed, no test: nothing here breaks on demand |
| Short messages | stay for their 4 seconds when the song changes | left like that, or nobody could read why a song was passed over |

## Seen on the way
- On the Mac every request spends 0.2 s reading the system's certificates, and only one can do that at a time. Eight covers and the lyrics at once: the lyrics take 1.1 s, or 3.6 s on the slow cores. curl needs 0.04 s for a cover. Blood knows (anomalyco/blood#372). We pay it per request because the core keeps nothing between calls. Android reads its certificates in under 10 ms.
- `Latest` runs four requests at a time. Four lyrics that hang on a dead network hold up a fifth until one gives up.

## Tests
- `scripts/test_ui.py`: every way to change the song in the player and from each page, on a desktop and a phone, streamed and saved; late answers; failures; quick skipping; the place in the song. All six cases fail on the code from before. Lyrics now come from saved replies here too.
- Runs with a real clock wait 1.2 s before the first tap and share ten places. On a busy computer two taps fell into one frame, and the second found no button.
- `cargo test`: eight ways to another song at four settings of pitch and speed.
- `lyrics_pitch_and_speed_go_along` in `scripts/test_android.py`, with real songs and lyrics. It took the place of `lyrics`.
- `scripts/mac-drive.sh change`. The drive script now waits until a command is done, because `until` could see the state from before it.
- Three Android cases failed, the same way with the app from before this change. What closes (a sheet, the big player) takes every tap until it has faded out. On the emulator that needs up to a second, the cases waited 0.5 to 0.7 s, and the tap got lost or the next one hit another page. They wait in one place now, `gone()`. The speed is only measured once it has settled: right after a start the emulator's clock lags.

## Results
With the change from "Only what changes is animated" merged in.

| Check | Result |
|---|---|
| Button tests, headless | 53 of 53, 79 s |
| Rust tests | 20 of 20 |
| Blood core, not changed | 82 of 82 |
| Mac, `mac-drive.sh change` | pass. One run each: lyrics 1.0 s after "next", before 3.2 s |
| Android emulator, all cases | 21 of 21, 354 s. That is over the 5 minutes these should take |
| The new Android case with the app from before | fails when a song is picked on the Offline page, as reported |

Not tried: a real phone, and a real pause key on the Mac.

# Windows (2026-12-26)

## Goal
The same app on Windows, built on Linux and tried on a real laptop.

## Decisions
- Built on Linux with `lld-link` and Microsoft's libraries from `xwin` (`scripts/build-windows.sh`), so the laptop needs no tools.
- The app is one `.exe` that needs nothing installed. Blood has no static library for Windows, only a DLL. But it hands clang a list of its compiled parts for that, so `app/build.rs` takes them from there (`BLOOD_CC`) and links them into the exe. Microsoft's runtime is inside too (`crt-static`). Before, there was an `acomusic_core.dll` next to it, and `VCRUNTIME140.dll` had to be on the computer. The core isn't optimised at link time this way, which costs about 0.1 MB.
- Windows draws its three buttons over the top right corner of the page. The pages leave room there, and a test looks at every scene for something under them.
- Our own player plays every song, not only those with another pitch or speed.

## No sound
The first build played in silence: the time ran, nothing was heard, no error. The scripted runs had passed, because they play at volume 0, where Rune doesn't even open the speaker.

Windows' media reader says "end of file" at the first read when a file comes in fragments, has an edit list with a length, and has no index of the fragments (`mfra`). YouTube's files are like that. With any one of these three changed it plays. `fixtures/stairs.m4a` fails the same way: it has that index, but it points to the wrong places. Reported as rune#12158. Rune's Windows player also jumps back when it is paused (rune#12159), which no longer matters here.

`--loud 0.002` lets a scripted run play too quietly to hear but loud enough for Windows' own meter.

## Results
| Check | Result |
|---|---|
| Level at the speaker, volume 0.002 | 0.002 from the first second, 0.000 with the system's player |
| Rust tests on the laptop | 54 of 54, 49 s |
| The one-file `.exe` on the laptop, with no DLL next to it | starts; 58 of 58 tests and the scripted `play` pass with a test build made the same way |
| Blood core on the laptop | 97 of 97 |
| Scripted: pause, seek, next, end of a song and of the queue, search, album, lyrics, pitch and speed, export and import | pass |
| Start, idle, memory | window after 0.1 s, 0 % of the processor, about 100 MB |

Not tried: media keys, an ARM computer, a second screen, changing the speaker while a song plays.

# One place for what differs between systems (2026-12-26)

## Goal
The code asked "is this Android?" or "is this a Mac?" in about 45 places in 9 files. Now the app is handed the system it runs on.

## Decisions
- One trait, `Platform`, where every method has a default. Linux changes nothing, Windows two things. A `Playback` or an `App` made with another one behaves like on that system, on any computer.
- Quirks of a system's player are values with a name (`Habits`): it can't read YouTube's files, it hangs before the end, it stops when the app is hidden, it takes a new volume late. The code that deals with them only knows the quirk, not whose it is.
- Every player, the system's or ours, is a `Player`.
- The checks left are the list at the top of `platform.rs`, the same for the scripted runs in `drive.rs`, and one helper of a test.
- The Mac's panel now hears of a change by the same rule as Android's lock screen. Before, it had its own.

## Results
| Check | Result |
|---|---|
| Rust tests on Linux, and on the Windows laptop | 58 of 58 each. 4 are new and run the app on made-up systems |
| Button tests, headless | 47 of 47 |
| Windows laptop, scripted `play` | pass |
| Mac, `mac-drive.sh` play, change and tune, and `playback_mac.py` | pass |
| Android emulator, the 8 cases about sound, lock screen, network and saving | 8 of 8, 116 s |

Not tried: a real phone.

# Releases and Linux (2026-12-26)

## Goal
Anyone can make all downloads, without the computers they were first made on.

## Decisions
- One script per download, `scripts/setup.sh` for what it needs, `scripts/release.sh` for all of them, and a GitHub workflow that runs the same scripts for a tag. It stops at a draft, so a person tries the files first.
- The Windows installer is NSIS, because that also runs on Linux. It installs for one user and asks for no administrator.
- The Mac app comes in a disk image now, not a zip.
- On Linux our own player plays every song, as on Windows. GStreamer needs an extra package for AAC that many systems don't have: songs came in, and then stood still with the retry button.

## Lessons
- `yes | sdkmanager` fails with `pipefail` after everything went well, because `yes` is cut off.
- The `rune` command builds with the default Rust, whatever that is. On GitHub it was another version, without the Android parts. The build scripts now set the version for everything they start.
- Rune refuses a signing key without its name. We sign the APK ourselves at the end, so only that step gets the key.
- A fresh computer needs `blood pkg fetch` before the core builds. Here it had been done long ago.

# Playlists, albums and artists of YouTube (2026-12-26)

## Goal
Search only found songs. Now it also finds albums, artists, playlists and videos. Each opens a page to play, shuffle, save and keep offline.

## What YouTube sends
One real reply of each kind was recorded, and everything is built and tested on those (`app/fixtures/youtube.json`, `core/yt/lists_replies_tests.blood`).
- A search without a filter gives the best matches of all kinds, but songs come without their length and there is no second page.
- The page of an album lists its music videos: other files, with other ids than the same songs in a search. Its audio playlist (`OLAK5uy_...`) has the right ones.
- A playlist comes in pages of 100, each with a token for the next. Songs that can't be played any more are left out by YouTube.
- An artist has five top songs, a list with all of them, and shelves of albums and singles.

## Decisions
1. **What a search shows.** Compared: one mixed list (no lengths, no second page, so no endless list as before), a filter button that opens a menu (hides the feature), tabs. Tabs won: All, Albums, Artists, Playlists, Videos. "All" is a row of best matches above the same endless songs. Podcasts and profiles are left out.
2. **How a saved list lives in the library.** Compared: a link that is fetched each time (nothing to see without a network, can't be edited), a link that is kept in step with YouTube (what wins when someone edited their copy?), one of our own albums. The last won: everything an album can do works, also export. It is a copy of that moment. `from` holds the list's id, so saving again finds the copy, however it is called by then.
3. **How a long list plays.** Compared: get all pages before the music begins (up to many seconds), only play what is in view (a surprise after 100 songs), start at once and let the rest come. In the last one the queue, an album and an open page each remember the token of what is missing. One loader asks for it, and everyone who waits for that token takes the songs. The token is saved, so it goes on after a restart. If a page can't be had, what is here plays on, and the app tries again after 1, 3, 10 and then every 60 s. If YouTube says the page is gone, the list ends there and a message says so.
4. **Artists** are bookmarks in the library, round, and not albums: an artist has no end and changes without us. Their top songs and every release can be saved.
5. **Keeping a list offline also puts it in the library**, because without a network only the library opens. A message says so.
6. **Shuffle** starts a list in a random order. Songs that come later are mixed in among those still to be heard.
7. A list where all songs have the same cover shows numbers instead, and names the artist only where it isn't the one on top.
8. A song that is twice in a list is there once. Rows, joining and leaving all go by the song's id.

## Lessons
- The add sheet is centred, so its rows move with the number of albums. `scripts/mac/offline.txt` had pressed "Add to queue" instead of "Offline".
- Two buttons called "Play" or "Search" on one page confuse a screen reader, and our Android tests. The page says "Play all", the box "Search music".
- Whether music should go on once more songs come is what someone wants right now, so the app holds it and not the saved library. In the library it made music start by itself after a pause or a restart.
- A test's recorded answers can come before the press they were meant to come after. Give late ones 5 s.

## Results
| Check | Result |
|---|---|
| Blood core | 119 of 119, 13 of them about playing, saving and keeping lists, 9 about YouTube's replies |
| Rust tests | 59 of 59 |
| Button tests, headless | 61 of 61 |
| Android emulator, all normal cases | each of the 15 passes, but not in one run: 14 passed together, and the last one, which looked for a button's old label, passed by itself after its fix |
| Android emulator, real YouTube | playlist of 77 songs shuffled, an artist's 112 top songs from two pages, an album of 26 kept and played without a network after a restart |
| Mac, real YouTube (`mac-drive.sh found`) | a playlist shuffled, that album kept and played without a network |
| Mac, `mac-drive.sh` album, offline, transfer, covered, change, keep | pass |
| Windows laptop, the `found` script | pass, 26 songs kept in 78 s. Not run again after the last two small fixes (pause from outside, double press on the plus) |
| Playback check | Mac 3 of 3, Android 2 of 2 |
| 5,000 songs in a list | saving 23 to 32 ms, next 14 to 23 ms |

Not tried: a real phone, a list of thousands of songs on the real YouTube.

# Playlists, albums and artists: the first review (2026-12-26)

## What was wrong
- The limit of 6 MB was on every change, and the queue counted. With 100 bytes left, playing an album was refused, and at the limit an album stopped at song 11, because its place took one more digit.
- One list whose page kept failing without YouTube saying "gone" held up all other lists for good. A test with four lists, two of them stuck, showed it: nobody got a song.
- A list that YouTube broke off stayed incomplete, and adding it again did nothing. An answer without the part we read even counted as the end of the list.
- Three artists' top songs were three tiles called "Top songs".

## Decisions
- **Only adding asks for room.** The library and the queue may each be 6 MB. Both can be full at once, such as the Offline page playing from a full library, so the app now reads 16 MB instead of 8.
- **Lists take turns.** Each one that failed has a time for its next try, and healthy ones go on meanwhile. The playing list goes first, unless it just failed. While nothing works, there is one request per pause in all, as before, not one per list.
- **An album knows that songs are missing.** It says "Incomplete" and has a button that asks for the list from the start. Songs that someone took out meanwhile are remembered, so they don't come back.
- **The maker under the title** in the library, the add sheet and the export page. A longer title such as "Nujabes, Top songs" would be cut off on a phone.
- **Waiting counts as on.** While the music waits for the rest of its list, the lock screen and the Mac's media panel were told "paused". A play/pause key then asked for play, so nobody could stop the wait from outside, and the button in the app said "Play" and started the finished song again. Now it is told as on with a clock that stands still, one press stops the wait, and giving up is told too. The Mac was also told "paused" while a song loads, which is fixed the same way. Windows is told nothing, there keys arrive as presses.
- Known and left: after getting missing songs, one that was taken out of the queue only, not out of the album, is in the queue again.
- The tabs, also those of the app itself, tell a screen reader which one is open.
- Private people's names don't belong in recorded replies. A profile's handle, id and picture were in one, and three lesser known artists were in the other.

## Results
| Check | Result |
|---|---|
| Blood core | 121 of 121 |
| Rust tests | 60 of 60 |
| Button tests, headless | 65 of 65 |
| Android emulator | all 15 normal cases before the last fix (waiting counts as on). After it: four about the lock screen, calls and pausing, blank pages, the real YouTube case, playback check 2 of 2 |
| Mac | `playback_mac.py` 3 of 3. `mac-drive.sh` found, album, offline, keys pass, and before the last fix transfer, covered, change, keep |
| Windows laptop, the `found` script | pass, 26 songs kept in 58 s and played without a network |
| Saving 5,000 songs in one go | 22 to 45 ms |

The wait itself was only tried with a made-up system, not on a real lock screen or headset.

# Playing on without the window (2026-12-26)

## Goal
Closing the window on a Mac or on Windows doesn't stop the music. A small icon stays, with a few controls, a way back to the window and a real way to quit. Linux and Android stay as they are.

## Decisions
- `app/src/tray.rs` has the icon, its menu and the panel. Rune has the parts: tray icons, windows that share the app's state, and `keep_running`. `cfg(tray)` leaves all of it out on Linux and Android. Test builds for Linux keep it, for pictures and `test_ui.py`.
- The panel's window is made at the click and thrown away when it closes, so it costs nothing in between. One that is always there and hidden would open sooner and keep drawing.
- A press on the icon while the panel is open first takes its focus, which closes it. The press that follows within half a second must not open it again.
- The panel closes when it loses the focus. Windows may open one that never gets it, so that one goes by itself after 8 s, but not while the pointer is over it.
- A Mac tells the place of the icon on one screen only, though it shows one on each. If the pointer is in the bar of another screen, the panel opens there. If the system says nothing useful, it opens in the corner where the icons are, never outside the screen.
- Windows 11 puts new icons behind the "^". Nobody looks there for music that plays on. So the first time the window closes with music on, the panel opens by itself where the icon is, once per computer. It needs no words and no system message, and a Mac needs no such help because of its Dock.
- Rune's media keys on Windows only work while the window has the focus. `platform/windows_panel.rs` uses Windows' own media controls, as `platform/mac/panel.rs` does on a Mac. That also gives title and artist in Windows' panel. A global hotkey would take the keys from every other player.
- Waiting for the rest of a list counts as on here too, also after a song that YouTube refused. Before, the buttons said "Try again" then, and Windows was told that nothing is loaded. Its key asks for play in that case, which can't end the wait.
- A second start on Windows shows the window of the first (`rune::single_instance`). A Mac does that by itself.
- Messages start with a capital everywhere now, unless they start with a song's title. Before, only some did.

## Lessons
- A button inside a pressable row keeps the press to itself, even when it does nothing with it.
- To end a Mac's menu from a script, ask that menu. Asking the main menu closes it too, but swallows the next press on the icon. A small program without Rune does the same, so it isn't Rune's.
- Windows says "the pointer left" right after a made-up move, because the real one is elsewhere. A made-up wheel has to be sent together with the move.
- `WM_ENDSESSION` goes to Rune's hidden window `RuneSession`, not to the app's own.
- A full menu bar hides new icons on a Mac without a word.
- After Cmd+H, a press on the icon shows the panel, and macOS brings the hidden window back with it.
- Rune's default for a second start does nothing while any window shows, and on Windows the panel counts. `on_reopen` closes it first.
- A scripted run without `RUNE_DIRS_ROOT` plays with the library of whoever uses the computer. That happened once, through a quoting mistake outside of this repo. Test builds now refuse to start without it.

## Results
All on the real Mac and the real Windows laptop, unless it says something else. Presses came from scripts, not from a hand.

| Check | Result |
|---|---|
| `mac-drive.sh tray`, light and dark, and the same on Windows: panel, pause, next, menu, back to the window | pass |
| `mac-drive.sh hidden`, and the same on Windows: page and scroll position after coming back; 3 downloads and 4 songs in a row without the window | pass |
| Quit with Cmd+Q, the Dock and the menu (Mac), the menu and a log-out message (Windows) | the app ends. Started again on the Mac, the queue and song are there |
| Second start while hidden | one app, window back, also with the panel open |
| Panel loses the focus | closes, with real focus on both |
| A panel that never got the focus (Windows) | closes by itself after 8 s |
| Media keys without the window, and after a song that failed (Windows) | pass |
| `mac-drive.sh unfinished`, and the same on Windows: the panel shows the wait for more songs as on, and one press of a media key or of its button ends it | pass |
| Playing without the window | 2 to 3 % of a core on the Mac, 5 to 10 % on Windows, about the same as with it. Paused on Windows 0 % |
| `playback_mac.py` | 3 of 3, 94 s |
| Blood core, Rust tests, `test_ui.py`, on Linux | 121 of 121, 68 of 68, 66 of 66, together with the playlists |
| Download sizes | the same to 0.1 MB, on all four systems |

After the last change to the playlists, the panel, the hidden window, quitting, the second start, the media keys and the tests ran again. The real focus, `playback_mac.py` and the download sizes are from before it.

Not tried: a real mouse on the icon, a light taskbar, a taskbar at another edge and several screens (both only as tests of the numbers), Explorer starting anew (only its message), a real log-out.

# Folders of your own music (2026-12-27)

## Goal
Add a folder from the device to the library and play the music files in it. The list is up to date each time the folder opens, and a button looks again. The folder can leave the library, and its files stay. Folders are in no exported file. On Android, Windows, Mac and Linux, with what differs between them behind an adapter.

## Decisions
- The library only saves the way to a folder. Which files are in it comes from the folder itself, each time it opens. What the files say about themselves is kept in `folders/ID.json`, so only new and changed ones are read again. That list shows at once, and the new one takes its place.
- Compared: songs of a folder saved in `library.json` like an album (they would be in exports, and count against its 6 MB), watching folders all the time (four systems, four ways, and Android has none), and this. Looking takes 0.03 s for 5,000 songs, so watching gains nothing.
- `Disk` in `app/src/local.rs` is the adapter: choose, list, open, forget. `Paths` does it for the three desktops, and `platform/android/folders.rs` with `Folders.kt` for Android, through the system's folder access. So the app asks for no permission to read storage. Tests have a made-up one.
- Compared for playing: the system's player (it can't read all these kinds anywhere, each system knows others, and it knows no pitch), one more library with every decoder (larger), and our own player with the decoders that Rune has already. The last one won. `track.rs` finds the packets in each kind of file. What it can't read goes to the system's player, and what that can't play either is skipped with a message.
- A file is read into memory as a whole, up to 200 MB. On Android a file can come from an app that only streams it, and there jumping back isn't sure to work.
- A song is `file:FOLDER/PATH`, and a folder's number comes from its place. So history and the queue still work when a folder leaves and comes back.
- A folder that plays keeps the queue in step, as an album does.
- Songs of a folder have no buttons for albums and offline: they are offline already, and an album is there to be exported.
- Taking a folder out takes two presses, like deleting an album. The message says that the files stay, because that is what one would worry about.

## Lessons
- A Vorbis page that is decoded right after a jump starts at an unknown place. One packet before it has to be decoded and thrown away.
- Macs put a hidden twin next to each song on a stick, with the same ending: `._Song.mp3`. Names that start with a dot are left out.
- The frames of our pitch engine had a fixed number of samples. At 96 kHz half of the loudness was gone at 7 semitones up, and at 192 kHz it crashed. YouTube never sends such songs. The frames now last as long at every rate, and nothing changed for 44.1 and 48 kHz.
- A file can say that one packet lasts for days. Whoever makes room for it has to check first.
- The core has to let go of the source of a queue when a folder leaves, or it follows the folder again when that comes back.
- To test a Windows build with the files of this repo, put them on a drive letter of their own (`subst`) at the path of the build.

## Known limits
- Apple Lossless, high-efficiency AAC, more than two channels, rates above 192 kHz and files over 200 MB only play where the system's player can.
- No `folder.jpg` covers, only pictures inside the files.
- More than about 20,000 songs in one queue are more than a request to the core may have.

## Results
Files for the tests are made by `scripts/make_sounds.sh`: MP3 (steady, changing rate, without a head), AAC in M4A and alone, FLAC, Vorbis, Opus, WAV, AIFF, one that is no music and one hidden twin.

| Check | Result |
|---|---|
| Blood core | 126 of 126 |
| Rust tests | 80 of 80 on Linux and on the Windows laptop, and 6 of 6 of the pitch engine |
| `test_ui.py` | 69 of 69, 3 of them new |
| Mac, `mac-drive.sh folder`: through the system's own window, every kind plays, a new file shows up, the folder leaves | pass. `tune` and `play`, for YouTube's songs, too |
| Windows laptop, the same script | pass. FLAC with 96 and 192 kHz at 5 semitones up plays too |
| Android emulator | 16 of 16 normal cases. In the new one a folder is chosen in the system's window, plays, also behind the home screen, shows a new file and leaves |
| A folder of 5,000 songs | 0.10 s the first time, then 0.03 s (Linux, files in memory) |
| 740,000 damaged files through `track.rs` and the tag reader | no crash, the slowest took 0.46 s |
| Linux download | 12.5 MB, was 11.9 |

Nobody has listened to it. That it sounds right is measured: each kind has its tones at the right place, also after a jump.

# Media controls of each system (2026-12-27)

## Goal
Each system's own media controls show and do all they can for acomusic, whatever app is in front: cover, title, artist, album, length, place and jumps, and repeat where there is a place for it. No new interface in the app.

## Decisions
- `app/src/remote.rs` has what a system can ask for (`Ask`) and does it. Each system only translates. After each ask the system is told right away, since no frames run while the window is hidden.
- Linux had nothing before. `platform/mpris.rs` puts the player on the session's D-Bus with `rune-dbus`, which Rune brings along already. zbus or souvlaki would each add many crates for the same.
- Shuffle is left out everywhere. The app starts a list in random order, but has no shuffle to turn on or off. Volume over MPRIS is left out too.
- Repeat is there on Linux, on Windows and as a button on Android 13 and later. The Mac's panel isn't told.
- "Next" is only offered when there is a next song. Songs of a list that are still on their way count.
- A song that waits for bytes counts as playing, with a clock that stands still. Otherwise the next press would ask for play, and nobody could stop the wait.
- Stop is a pause that goes back to the start of the song.
- Mac and Windows want the cover itself. `platform/cover.rs` gets it once per song, from the saved file or the network.
- A song of a folder has its cover inside of the file, and `App::cover_link()` takes it out. All four systems get it that way. With the folders this was only on for Android (`Habits::shows_covers`), as the only one that showed covers then. That switch is gone: with it, the other three would have lost the cover of every song.
- Windows doesn't move the time along, so it is told every 5 s while music plays, and only then.
- Unplugging headphones pauses on Android. On a computer the music goes on through the next output.

## Lessons
- `VarDict` of `rune-dbus` is a hash map. Two of the same song had their fields in another order, so desktops were told about it again and again.
- A D-Bus address can't have a space, so `test_mpris.py` has only the music in a folder with one.
- Windows names a player after its exe. A test copy with another name can run beside the user's own, and a script then can't reach the wrong one.
- From outside of the app, a Mac tells what it knows through `MediaRemote`, asked by a script of `osascript`.
- A place and a speed that desktops count on by themselves drift by many small errors, each too small to tell. MPRIS keeps in mind where a desktop thinks the song is, not where it is.

## Results
Each system was asked what it knows from outside of the app, and got real commands. Every command acted once.

| System | Shows | Does | How |
|---|---|---|---|
| Mac (macOS 26) | cover, title, artist, album, length, place | play, pause, next, previous, jump | asked macOS with a script; `mac-drive.sh controls`, `keys`, `change`, `unfinished`. Without a network the clock stands still, and goes on right after |
| Windows 11 laptop | the same | the same, stop, repeat | asked Windows with a script, window closed, also at 1.5 times the speed. The cover has the size of the download |
| Linux | the same | the same, stop, repeat, speed | `test_mpris.py`: the real app with busctl and playerctl, on a bus of its own |
| Android 15 emulator | the same | play, pause, next, previous, jump, repeat | `test_android.py`: 6 cases with the notification, a headset's button, pulled headphones, a call and the lock screen |

Rust tests 74 of 74, `test_ui.py` 66 of 66. That was before the folders of your own music came in below.

With the folders, on all four systems: a song with a picture in its file shows that picture, one without shows none, and "next" is off on the last song of the folder. `scripts/check.sh`, `test_mpris.py`, the notification case and the folder case of `test_android.py` pass. The Mac and Windows were asked with a script again.

Not tried: a Linux desktop with its own panel, real headphones, a real phone.

# The song on Discord (2026-12-27)

## Goal
On a Mac, Windows and Linux, friends on Discord see "Listening to" with title, artist, cover and a time bar. Off until someone switches it on in Settings, which is new and has one row. Android has neither.

## Decisions
- `app/src/discord.rs` does the talking with nothing new to depend on. The crate `discord-rich-presence` brings six more, waits while it reads, and would leave the thread, the retries and the limit to us. We need one command.
- One thread holds only the latest state. A song has to stay for 1 s, songs are 5 s apart, and Discord is looked for every 15 s. Discord names a limit only for its old game SDK, 5 updates in 20 s, so we keep to that one. Taking a song away counts too, and a song never uses the last place, so that never has to wait.
- Pause, stop and off tell Discord to show nothing and then hang up. The real one answered that, and nobody has seen it clear a profile when an app only hangs up. A quit only hangs up. The stand-in keeps the song then, so a test fails when the message is missing.
- The link and the cover are left out when a song isn't from YouTube or its cover is a file.
- A faster song gets a shorter time bar, because friends' clocks run at normal speed.
- Test builds never look for a real Discord. `dev` looks where `ACOMUSIC_DISCORD` says, and `drive` at its own stand-in, `discord/standin.rs`, which speaks the same protocol on all three systems.
- The gear is at the bottom of the side rail. A narrow window on a computer has it in the bottom row, or nobody could get to Settings there.
- A new setting is one more `setting(...)` in `view/settings.rs`.

## Lessons
- `Instant` stands still while a Mac or Linux sleeps. The app then didn't notice that the song's time was off, and the time bar would have been wrong after waking up. `player.rs` uses the clock on the wall for that now.
- Apps from Flatpak and Snap put Discord's socket into a folder of their own, so those are looked at too.
- A computer without a sound device can't play a song on Linux, since our own player needs one. So `test_ui.py` only checks the switch, and `player_tests.rs` checks with a made-up player what Discord hears. For a run in a real window, a PulseAudio with only a `module-null-sink` does it.
- Space presses a button or a switch that has the focus. Enter only presses rows and links.
- Discord answers each update with what it took. A cover link comes back as `mp:external/...`, so it made its own copy.

## Results
On top of the folders and the media controls, unless it says something else.

| Check | Result |
|---|---|
| A real Discord on a Mac, once, for 20 s, before those two came in | took the title, the artist, the cover, the link and the time bar. Asked to clear after the pause, it answered that nothing is shown |
| `mac-drive.sh discord` with the stand-in, light and dark, and the same on Windows: off, on, seek, pause, two quick skips, speed, Discord quits and comes back, closed window, off | pass. Shown 1.1 s after switching on, gone 0.1 s after a pause, never more than five messages in 20 s, nothing refused |
| A real window on Linux, on a virtual screen: nothing before the switch, on, pause, on again, quit | pass |
| `scripts/check.sh` on Linux | Blood core, certificates, pitch engine and Rust pass, 14 of the Rust tests are about Discord. `test_ui.py` 69 of 70: `a_list_that_is_stuck_does_not_hold_up_the_others` failed while the disk was busy, and passed 5 of 5 on another computer |
| The same on GitHub | Rust 100 of 100, `test_ui.py` 70 of 70, Blood core pass |
| A song of a folder with a cover in its file | friends see its title and artist, no cover, link or name of the file |
| Settings, off and on, light and dark, from 1080x760 to 360x560, before those two came in | looked at |

Not tried: what a friend sees, whether the real Discord clears the profile when the app quits, which only hangs up, many pauses in a row there, a real Discord on Windows and Linux, and a computer that sleeps in the middle of a song.

# More lyrics, and lyrics in Latin letters (2026-12-27)

## Goal
A song whose lyrics are somewhere shows them, with times when anyone has those, and never those of another song. Someone who can't read the script can sing along.

## What was wrong
YouTube sends the words of many songs in the form it uses for timed lyrics, with every time missing. The app took them for synced, so it lit the last line from start to end. An earlier entry here says YouTube has lyrics synced or not at all. That is only true of the form.

Asked for 62 songs in seven languages, hits and songs few people know. The answers were saved, and the app's own code ran on them:

| Of 62 songs | Before | Now |
|---|---|---|
| Have lyrics | 51 | 53 |
| Have them with times | 23 | 42 |
| Of another song | 0 | 0 |

34 of them, without the words, are a test: `core/yt/lyrics_set_tests.blood`.

## Decisions
- LRCLIB is asked for exactly the song, and then searched, also when YouTube has the words without times. Title, version ("Live", "Japanese ver.") and an artist have to be the same, and the length within 2 seconds. Where YouTube has the words, a third of its lines have to be there too. Right ones share half or more and wrong ones none. That also turned down an exact match of LRCLIB's with the words of another song.
- YouTube's words stay when nothing better comes within a few seconds.
- Kept songs saved with the old mistake are looked up once more.
- Not added: Unison had one more of the 62, without times, and wants two links per song. Asking YouTube for names in the song's language found nothing more. The other collections need a key or ask other apps to stay away.
- The Latin letters are made on the device. Of 33 Japanese, Korean and Chinese songs LRCLIB had only one written that way. Google's service, which others use, isn't meant for apps, would get every song someone looks at and doesn't work offline.
- `app/romanize/` knows Korean by its rules, Chinese by a table of 149 KB, Russian and Ukrainian by letter. How a kanji is read depends on the words around it, so Japanese needs a dictionary: 3.4 MB, made by `scripts/make-dictionaries.py` from MeCab's IPADIC. It comes from `main` of this repo the first time someone wants it, is checked by its sum, and stays. The file there is never changed or removed, a new one gets the next number, and a test holds it to the sum. A tag or a release would be one more thing to look after. Keeping a Japanese song brings it too.
- One background job gets the dictionary, however many songs wait for it. Rune's `Latest` runs four at a time in the whole app, so one per song could hold up all lyrics.
- The switch is a small icon above the lyrics, only there when there is something to write, and off until someone presses it.

## How good the letters are
Read line by line, on real lyrics:

| | Lines | Wrong |
|---|---|---|
| Japanese, 18 songs the word list was improved with | 605 | about 6 |
| Japanese, 6 songs it had never seen | 200 | 11, of which 8 in 千本桜, which has old spelling |

About half of 333 Korean and 197 Chinese lines were read, and all 49 Russian and Ukrainian ones. The only mistakes seen in them are listed below.

Known mistakes: a kanji sung another way than written (宇宙 as "sora"), rare names, old spelling, now and then a space ("anata totomoni"). Chinese tones are the dictionary's, so 一 and 不 don't change theirs. A Cantonese song written in standard Chinese gets Mandarin. One written in Cantonese gets nothing.

## Lessons
- Saying "synced" because of the form a reply came in hid this for half of the songs. A picture of the real app far into a song showed it.
- Rune's `Latest` drops an answer nobody wants, but the job runs on and keeps its place.

## Results
| Check | Result |
|---|---|
| Blood core | 147 of 147 |
| Rust tests, romanizer | 100 of 100, 11 of 11 |
| Button tests, headless Linux | 73 of 73 |
| Mac, `mac-drive.sh roman` in light and dark: Japanese with its dictionary from the network, Korean, Chinese, Russian, a kept song without a network. `change` | pass. After the rebase the dictionary was put in place by hand |
| Windows 11 laptop, dark and light: the same four scripts, a kept song without a network | pass. All four have proper letters in Windows' own fonts |
| Android emulator, 16 cases | all pass, but not all in one run. Three failed at first: this had added songs to the test library, which now only the new case gets. One of them, `saving_survives...`, failed once more and then passed. After the rebase only the two lyrics cases ran again, with the dictionary put in place by hand: pass |
| Android download for arm64, beside a build without this | 8.24 MB, now 8.44 MB |

About `saving_survives...`: when the first piece of a song fails just as someone lets go of it, an empty `.part` file stays, because `save_song` stops before it cleans up. Seen in 1 of 6 tries here and in none of 3 without this change. This change doesn't touch those lines, and it happens before any lyrics are looked up. Not fixed here.

Not tried: a real phone, and someone who knows the languages. The message about the dictionary was only seen with a made-up slow one.

# Volume, and repeating a part of a song (2026-12-27)

## Goal
A volume on Mac, Windows and Linux, which the app never had. And on every system a loop: a part of the song from one moment to another, again and again, as tight as possible, for practising.

## Decisions
- One speaker icon, no slider that is always there. Pointing at it brings the slider, which goes 0.9 s after nobody uses it. A press mutes, the wheel and the arrow keys work on the icon itself. In windows narrower than 900 points only the open player has it, because the bar has no room.
- A phone has its own volume, so Android has none of this (`Platform::has_volume`).
- What the ear hears is a ratio, so the level is cubed. Half way is 18 dB down.
- The user's volume and the fades between two players are two numbers that are multiplied at the very end. Neither knows of the other, so no fade can undo a mute.
- Both players take about 30 ms from one volume to another. Our own does it in the samples, the system's gets it in steps of a tenth. All at once, it clicked in a recording.
- The loop is the third part of the panel for pitch and speed (`ab.rs`). Each end is dragged, set to what is heard now with A and B, or typed.
- The end that was set last counts, and the other one makes room: a start after the end moves the end to the song's end, an end before the start moves the start to 0:00, and a loop has at least half a second.
- Three ways to go back were compared. A jump leaves a hole. Starting the sound anew leaves a dip. So our own player writes the end of the loop over into its start, 12 ms long, in the music itself (`seam.rs`), before pitch and speed are changed. Nobody has to be awake for it but the speaker, so it works with the window closed and the screen off.
- While a loop is on, our own player plays on every system, as it does for another pitch. The system's player only loops with a jump, until ours has taken over, or if ours can't read the song.
- Someone who drags the position line past the loop wants to hear that part. The music plays on to the end of the song, and then goes to the loop instead of the next song.
- The loop belongs to the song that plays. It isn't saved, and off means gone.
- The system's time line is told of every turn, or it would run away with a short loop. Discord isn't: it takes five messages in 20 s, and the end of the song never comes anyway. So it shows the song without times while a loop is on, which is one message when it goes on and one when it goes off.
- Files of one's own at 88 to 192 kHz need two or four times the samples, so the seam gets its lengths from the stretcher.

## Lessons
- Making the seam reads music ahead. When that isn't here yet, the read waits for the network, and the speaker's thread with it. So such a loop waits at its start, and the seam is only made of what is here.
- The position line of a song tells nothing about a loop under 1.5 s, because the system is only told when the place is that far off. The player has to say that it turned.
- A muted app must not come back when someone turns the volume down, or when a trackpad says "the fingers are gone" with a distance of zero.
- Rune's wheel event has the notches in `ticks`, also parts of one. Counting events makes a fine wheel run away.
- Windows overlooks a made-up move to where the pointer was, and a made-up wheel after it goes nowhere.

## Results
The sound was recorded from a silent sound card on Linux, with the real app, real clicks and a song whose tone tells the second. The system's player there is GStreamer, in a build that never hands over to ours. A Mac and a phone can't record what they play without asking their owner, so their own players weren't measured.

| Loop from 0:03 to 0:05, six times around | Our player | The system's player |
|---|---|---|
| One time around, 2 s is right | 2.0000 s, every time | 2.0032 to 2.0043 s |
| Silence where it goes back | none | 9 to 19 ms |
| The same at 1.2 times the speed, 1.6667 s is right | 1.6663 to 1.6666 s | always handed over |

| Volume, 100 to 80 to mute and back, all the way down and up | Our player | The system's player |
|---|---|---|
| From the press to the first change, with the recorder's own delay | 135 to 190 ms, of which 100 are our queue | under 40 ms |
| Mute is done after that in | 32 ms | 26 ms |
| Biggest leap between two samples when muting. The tone itself has up to 0.05 | 0.02 | 0.05, and 0.24 before it went in steps |

| Check, all with folders, media controls, Discord and lyrics in | Result |
|---|---|
| `scripts/check.sh` on Linux: Blood core, Rust, stretcher, `test_ui.py` | all pass, with 148 core tests, 122 Rust tests and 78 UI cases |
| A loop and the volume in 12 kinds of file, up to 192 kHz | no hole, right tones, right loudness |
| Discord, with the stand-in: loops of 1 s and 3 s, 12 s long | one message each. The next song shows within 3 s, and off again is one more |
| `mac-drive.sh loop`, dark and light: at 1x, at +3 and 1.25x, changed, without the window, off again, to the end of the song, the next song. With the system's panel and Discord | pass. The panel has the place of the last turn, Discord got 5 messages in all, the two players are 2 and 4 ms apart when they change |
| `mac-drive.sh volume`: slider, wheel, mute, both places, the next song, saved when it quits right after a change | pass |
| Both scripts on the Windows laptop | pass, at next to no volume |
| Android emulator: a loop behind the notification and with the screen off, repeat one at another pitch, the notification, lyrics at another pitch | pass |

The Mac played without a sound. Nobody has listened yet. Not tried: a real mouse wheel or trackpad, a screen reader, a real phone.

# The newest Rune, and what it made unnecessary (2026-12-28)

## Goal
Rune at `26f9694c0` on all four systems, without the workarounds it no longer needs. Nobody should notice, except where something got better.

## Decisions
- **Gone, because Rune does it now:** our own Apple player on the Mac (rune#11950) and most of the Now Playing panel's code there, the watch for songs that hang before their end (rune#12038), the nudge after leaving the screen (rune#11938), a new player for a jump or a play while the music waits for bytes (rune#12710), the guess of how far Rune's place is ahead of the sound (rune#12708), `css-grid` (rune#12037) and hiding inert parts from screen readers (rune#12503).
- **Rune's player is still asked early for its volume on Android** (`slow_volume`). Without that, one of four changes back to it was silent for 50 ms: rune#13222.
- **`App.kt` still hides Android's audio service from Rune.** Android gives the sound to one asker, also inside an app, so Rune's player would take it from ours. Without this, the music paused itself after 0.05 s.
- **Only the Mac's panel uses Rune's `MediaSession`.** It has no repeat, which Windows, Linux and Android show: rune#13223.
- **Our own decoder stays for YouTube on Windows and Linux** (rune#12158, rune#12504).
- **A player still goes at the end of its song.** That is one way to replay everywhere, no longer a workaround.

## Lessons
- Rune's place on Android is now counted where the sound leaves the speaker. Ours was counted where it enters the mixer, so the music moved by 95 ms at a change of players, though both told the same place. `Speaker.kt` counts like Rune now, and it is 32 ms. Before all this it was 50. Each is the middle of 12 to 15 changes in recordings, and single ones are much further off.
- With twice as many jobs as cores, `repeat_one_at_another_pitch_and_speed` and `test_mpris.py` fail about every second time, also with the app from before. Look at the load before looking for a bug.
- The late volume and the wrong place passed every test. Only recordings of the emulator's sound showed them.

# Rune's media session on Windows (2026-12-28)

## Decisions
- Rune at `57c5d5a05`, the first one with repeat in `MediaSession` (rune#13223).
- **Gone:** our 254 lines of Windows' media controls. The Mac and Windows share `platform/panel.rs` now.
- **Rune's player is still asked early for its volume on Android** (`slow_volume`). Rune sets it at once now (rune#13222), but in recordings all 4 changes back to it were silent for 50 to 60 ms without this. With it 8 of 8 are clean.
- **Linux keeps `mpris.rs`.** Desktops can set our speed over MPRIS. Rune's `Rate` can only be read (rune#13252).
- **Android keeps the session in `Sound.kt`.** It asks Android to keep the place of "next" empty on the last song, or repeat would move there. Rune can't ask for that (rune#13253).

## Lessons
- Rune's session switches Windows' controls off while it is "stopped", and the play key with them. So a song that failed counts as paused, and the key tries it again.
- A second `MediaSession` for the same window would switch the first one off when it goes, so `listen` opens only one.

# Tray icon, Discord and settings without questions about the system (2026-12-28)

## Goal
Shared code never asks which system it runs on. It says what it wants, and what the platform hands it decides how. Nothing looks or works differently.

## Decisions
- **The bar.** `tray.rs` says what the icon does and draws the panel. `platform/bar.rs` has `Bar`: put the icon there, make the panel's window, the screens, the pointer, the edge. The Mac and Windows have one of their own. Everyone else gets `NoBar`, which puts no icon anywhere and still lets test builds take pictures. That replaces `cfg(tray)` in `build.rs`.
- **Icon, menu and clicks go to `Bar::put` as plain values.** Phones have no tray in their Rune, so only the files of the Mac and Windows may name it.
- **Discord.** The app tells `Platform::friends` what plays. Android has none. `Discord` gets a `Wire` to talk over: sockets, or Windows' named pipes. The stand-in for tests listens on the same one.
- **Settings are a list.** Each entry says whether the system has what it is about. Without entries there is no tab.
- **A second start** is `Platform::runs_already`, which only Windows needs.
- **Still there:** `main.rs` keeps the line that stops Windows from opening a console, which has to be in that file. `Sound::path` is only built for the Mac. `drive/` and some tests differ by system too.

## Lessons
- Two worktrees with one `CARGO_TARGET_DIR` can mix up their build scripts: the older one was built with the other's, without an error. Give each its own.
- `nonactivating_panel` is one of Rune's options for the Mac, but it also tells Windows which windows a second start may bring back. In the first try it was only in the Mac's file. Then a second start on Windows closed the panel and left the app without any window (rune#13328). Only running the real thing twice showed that.
- On a locked Windows computer no menu opens and pictures of the screen show the lock screen.

# Updates (2026-12-29)

## Goal
The app says when there is a new version, and installs it with one press on every system.

## How it works
1. `core/updates.blood` gets `SHA256SUMS` of the newest release. The names in it have the version, so older releases work too and there is no limit on asking, unlike GitHub's API (60 an hour for each address).
2. A press gets the download in pieces of 1 MB. It goes on where it stopped. The checksum has to be right.
3. `Platform::updates` puts it in place while the music goes on. The next start is the new version.

| System | How | Tried |
|---|---|---|
| Linux | The new program is renamed over the old one. The icon and menu entry stay | `scripts/test_update.py` |
| Mac | The new app is copied out of the image next to the old one, and both change places in one step | Real app, 0.4.1 to a made-up 9.9.9 |
| Windows, one file | The running exe is renamed, the new one gets its name. The next start removes the old one | Real app |
| Windows, installed | The installer runs with `/S /UPDATE` and puts the new exe next to the running one. Then as with one file | Real app |
| Android | `PackageInstaller`. Android checks the key, may ask first, and closes the app | Emulator, Android 15 |

Where the app can't be changed, as in a package manager's folder or on the disk image, a press opens the page of the release instead. The same when installing fails: the old version stays.

## Decisions
- **Rune's own updater stays out.** It replaces the whole folder the app is in, which would be `~/.local` or Downloads here, needs other files in each release, and has no Android.
- **A new program must start before it gets the place of the old one**, with `--version`. That catches one that needs a newer system.
- **No signature of our own.** Https and the checksum say that the file is what GitHub has, which is what someone gets who downloads by hand. A key in GitHub's secrets would fall with the account it should protect against. One that is kept off GitHub would help, at the price of a step by hand in each release. Android checks the app's key, but that one is in GitHub's secrets too.
- **Nothing is downloaded without a press.** Some have slow or paid networks.

## Lessons
- Linux and Windows don't let anyone write to a running program, but renaming works everywhere.
- After the rename Linux no longer knows the running program by its old name, so Rune's `relaunch` would not start the new one. The app remembers its place at the start.
- Windows doesn't warn about a new exe that the app got by itself. The warning is for files from a browser.
- Blood's client takes only https and public addresses, so a server on this computer can't stand in for GitHub. The core's tests have made-up answers, and `cargo test --lib -- --ignored github` asks the real one.
- When a new version for Windows doesn't start, the old one stays, but Windows' list of apps shows the new number until the next update.
- Android doesn't open a question while the app is in the background, and doesn't say so either. It is kept until someone is back.
- Home and then the app's icon closes Android's question without an answer to anyone. So 10 seconds after someone is back without one, the row offers the update again.
- The installer for Windows used to write over the program's own place. A power cut or a quit in those seconds could leave none. Now all that is slow happens next to it, and only two renames are left.

## Not tried
- A power cut between those two renames. The program is then there as `acomusic.old.exe`.
- A Mac app in `/Applications` that macOS asks to approve first ("App Management"). If it says no, the press opens the page.
- Windows with Smart App Control on, which blocks unsigned programs.
- From 2027 Android wants developers to register, also for apps from outside a store. Without that, updates and new installs will need extra steps.

# Kanji the way they are sung (2026-12-29)

## Goal
The Latin letters are what one hears. In アスノヨゾラ哨戒班 the app wrote "ashita yo" and "ika shiyō", and the singer sings "asu yo" and "dō shiyō".

## What was wrong
A dictionary gives one reading, made from newspapers. In printed lyrics that say how 明日 is read, "ashita" and "asu" are equally common (171 and 168, [Yao](https://shijieyao.github.io/files/ba_thesis.pdf)), and the sentence doesn't tell which.

## How it works
1. The lyrics are written with the dictionary, at once.
2. `core/yt/vocadb.blood` asks VocaDB for the title. It takes the entry that shares a third of the lines and has a version in Latin letters, typed by someone.
3. `app/romanize/src/sung.rs` lays each line along that text. The kana hold the place, and what is between them is how the kanji are sung. Only that is taken. A line that isn't found keeps the dictionary's readings.
4. The answer is kept beside the song. The end of the lyrics says "Readings from VocaDB".

Without an entry, 明日 is "ashita/asu". 如何 before し, す, も, か and や is "dō".

## Looked at and left out
- **LRCLIB in Latin letters**: 2 of 40 songs had that.
- **The time a line takes**: one syllable is 0.17 s, and the same line differs by that much from one time to the next.
- **Listening to the song**: possible, but the models are 100 MB and more, or not free to use, and none was tested on singing for this.
- **A bigger dictionary or a language model**: 40 MB and more, and it still can't know 明日.
- **UtaTen, NetEase, QQ Music, Musixmatch**: their terms forbid it or they want a key.

## Results
| | |
|---|---|
| Songs with an entry | 38 of 57 well known ones. Nearly all Vocaloid songs, about half of the others |
| 28 songs it was made with | 94 of 1,418 lines changed |
| 10 songs it had never seen | 54 of 446 lines changed |

All changed lines were read, by comparing them with the words and not by ear. Most are clear corrections: 身体 "karada", 宇宙 "sora", 開かない "akanai", 皆 "minna". About ten are worse or odd: mistakes in what was typed ("attarui"), or a word the typed text leaves out.

## Known gaps
- VocaDB says its lyrics belong to their authors, as with every lyrics site. The app shows none of them, only its own letters with other readings. The text is kept on the device.
- VocaDB asks apps not to send thousands of requests a day. Each person asks from their own address, once per song that has an entry.
- Songs without an entry are as good as the dictionary.
