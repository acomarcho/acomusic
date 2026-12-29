# Blood core <-> Rust app contract

The core is a C library with three functions (`core/`). Strings are UTF-8 JSON.

```c
int64_t acomusic_call(const uint8_t *dir, size_t, const uint8_t *req, size_t, const uint8_t *certs, size_t, uint8_t *out, size_t cap);
int64_t acomusic_fetch(const uint8_t *url, size_t, const uint8_t *certs, size_t, uint8_t *out, size_t cap);   // cover art bytes
int64_t acomusic_certs(uint8_t *out, size_t cap);   // Mac only: the certificates the system trusts and blocks
// > 0: bytes written.  < 0: `out` is too small, needs -n.  0: failed or trapped.  INT64_MIN: see `certs`.
```

`certs` is what `acomusic_certs` gave, or nothing. macOS takes 0.2 s to say which certificates it trusts, one request at a time, so the Mac app asks once, keeps the answer in memory and hands it back with each request that uses the network. The app never looks inside. With nothing, or something it can't read, the core asks the system itself, as it always does on Android and Linux. `INT64_MIN` means that a server's certificate was refused with this list: ask again without it. The app reads the list again after that, and in the background when a request finds it more than an hour old. Until then a certificate that the user blocks while the app is open is still accepted.

`dir` is the folder for saved files. The library holds no state between calls, so any thread may call it.
Never retry a change after a negative return (a change never ends in `INT64_MIN`): it has already been applied. Pass a big buffer instead.

Request: `{"op":"search", ...}`. Reply: `{"ok":...}` or `{"err":"short message"}`.

Song: `{"id","title","artist","album","secs","art"}` (`art` = https thumbnail URL). A song from a folder on the device has the id `file:FOLDER/PATH`, and `art` is that id with `?` and the time of the file when it has a picture inside, or empty.

`search {query, kind}` and `more {next, have: [ids]}` both answer `{"songs": [..], "links": [Link, ..], "next": token or null}`. `kind` is `songs` (also when left out), `videos`, `albums`, `artists`, `playlists`, or `top`: the best few of any kind but songs, without a `next`. `more` leaves out the songs in `have`. No songs but still a `next` means the last few pages had nothing new.

Link: `{"id","title","by","info","art"}`, a playlist, an album or an artist. The id tells which: `UC` an artist, `VLOLAK` an album, `MPAD` all releases of an artist, any other `VL` a playlist. `info` is the year of an album, or how many listen to an artist.

`open {id}` answers the page of a Link: `{"title","by","info","art","total","songs","next","list","shelves"}`. `total` counts songs that come later too, and is 0 when YouTube doesn't say. `rest {next}` answers more songs, like `more`. An artist also has `shelves` (`{"title","links","all"}`, where `all` is the id that opens the whole shelf) and `list`, the id of the playlist its songs are from. A page YouTube says isn't there is `refused`.

Changes (`load`, `play`, `next`, `keep`, ...) answer `{"state","start","saved"}`. `start` tells the player to begin the current song from the top. `state.kept` lists the songs to have offline, `saved` the ids of those that are there. `keep {songs}` and `let_go {ids}` change that list, and `let_go` deletes the files.

`play {songs, at}` plays loose songs. `play_list {list, at}` plays an album (`{"kind":"album","id":3}`) or the Offline page (`{"kind":"offline"}`), and the queue remembers which (`queue.source`). From then on every change to that list changes the queue too: `add_song`, `remove_song` and `delete_album` for an album, `keep` and `let_go` for the Offline page. A song taken out while it plays stays current with `queue.leaving` true, and goes at the next move.

`play_found {id, songs, next, at}` plays a list of YouTube. `queue.source` is then `{"kind":"you_tube","id"}`. With `mix`, any number, here and in `play_list`, the songs come in a random order.

A list of YouTube comes in pages of 100. `next` asks for the page after the songs that are here, and whoever wants the whole list keeps it: `queue.rest`, and `rest` of an album. The app asks `rest` with it and hands the answer over as `arrived {at, songs, next}`, where `at` is what it asked with. Everyone who waits for that page takes the songs. When YouTube says that the page is gone, `cut_off {at}` ends the list, and an album of it gets `cut`. When the music runs out before they come, the app remembers that and sends `next` once they are here.

`save_found {list: Link, songs, next, keep}` puts a list in the library as an album with `from`, the id of the list, `by` and `art`. Once it is there, only `keep` still does something, unless it has `cut`: then this gets the missing songs, from the start of the list. Songs that were taken out while some were missing are in `gone` and don't come back. `keep_album {id, on}` keeps an album offline or lets go of it, with the songs still to come (`keep_rest`). `save_artist {artist: Link}` and `forget_artist {id}` change `state.artists`.

`add_folder {folder: {"id","title","place"}}` puts a folder of music files in `state.folders`, and `forget_folder {id}` takes it out. The files stay. `place` is what the system finds it by: a path, or on Android a `content://` address. The core saves nothing else of it, and folders and their songs are in no exported file. The app looks which files are there each time the page opens. `play_folder {id, songs, at, mix}` plays them, with `{"kind":"folder","id"}` as `queue.source`, and `folder_changed {id, came, gone}` (songs and ids) then keeps the queue in step. Nothing of these songs is ever fetched, and lyrics come from LRCLIB only.

`set_tune {tune: {semitones, percent}}` changes the pitch and speed of the music, `state.tune`. It keeps semitones from -7 to 7 and percent from 50 to 200, and stays until the next change, also after a restart.

`set_discord {on}` remembers whether friends on Discord see what plays, `state.discord`. It starts as false. The app does the talking to Discord, on computers only.
`set_roman {on}` says whether lyrics are also written in Latin letters, `state.roman`. It stays until the next change too.

`set_volume {volume: {level, muted}}` keeps how loud the user wants it, `state.volume`. The level goes from 0 to 100. What that means for the sound is up to the app.

`missing` says that the current song can't be fetched now. If the Offline page plays and a later song in the queue is on the device, that one becomes current. Otherwise nothing changes, and the app keeps trying.

`export {albums: [ids]}` answers the text of an album file, and `import {text}` adds such a file to the library, answering like any change. The file, `acomusic-albums.json`, is plain JSON:

```json
{ "format": "acomusic-albums", "version": 1, "albums": [{ "title": "Late night", "songs": [Song, ...] }] }
```

An album that was saved from YouTube also has `from`, `by` and `art` there, and `rest`, `cut` and `gone` when songs of it were missing.

Import goes by title, and for albums saved from YouTube by `from`, whatever they are called now. An album whose songs are all in one of that name here is left alone, so importing twice changes nothing. Another adds its songs at the end of an album of that name, unless that one already stands for a different album of the file; then it becomes a new album. A file with another `format` or `version`, or with a song id that isn't a YouTube id, is refused as a whole, as is one with more than 5,000 songs. What would make the library larger than 6 MB, or the queue, is refused with "the library is full" (the app reads both in one piece of up to 16). Only adding is: a full library still plays, and lets go of things. `version` goes up only when an older app would read the new file wrong.

`searched {query}` puts a search on top of `state.searches`, which keeps the last 6, `forget_search {query}` takes one out, and `forget_searches` all of them. The app calls the first only for a search that found something.

`fetch {id}` adds the next piece of a song to its file and answers `{"file","have","bytes"}`. Call it until `have` equals `bytes`, or stop at any point: the next call goes on from there, also after a restart. `save {song}` does the same for a song to keep, and with the last piece also saves its cover and lyrics. When YouTube takes the network for a bot's five times, both answer with an error without asking it, for 10 minutes at a time. `ask_again`, `play`, `play_list` and `jump` end that.

Files live in `dir/songs`: `ID.part` while a song grows, `ID.m4a` when it is whole, `ID.link` in between, `ID.jpg` and `ID.lyrics` for kept songs. Songs nobody keeps are a cache of at most 256 MB.

`readings` answers the path of `dir/japanese-1.bin`, which says how Japanese words are read, and gets it from this repo first when it isn't there. With `get` false it only looks. The file is checked against a SHA-256 in `core/readings.blood` before it is saved. A Japanese song that is kept brings it along. `app/romanize/` reads it.

`sung {song, words}` answers a Japanese song in Latin letters as someone at VocaDB typed it, or `""`. `words` are the lines of its lyrics, and a third of them have to be the same there. The answer is kept in `dir/songs/ID.sung`, and a song that is kept brings it along. `app/romanize/` takes only the readings of the kanji from it.

`"refused":true` on an error means YouTube won't play the song at all, `"full":true` that the disk is full.

`"soon":true` on a `fetch` asks for a small piece, for when someone waits for sound.

YouTube part, namespace `acomusic.yt` in `core/yt/`:

| Function | Returns |
|---|---|
| `acomusic.yt.search(query, kind)` | `Page { songs, links, next }` |
| `acomusic.yt.more(next, have)` | `Page { songs, links, next }`, only what isn't in `have` |
| `acomusic.yt.open(id)` | `Opened { title, by, info, art, total, songs, next, list, shelves }` |
| `acomusic.yt.rest(next)` | `Page { songs, next }` |
| `acomusic.yt.stream(id, mut visitor)` | `Stream { url, bytes, version }`, and `visitor` holds a working id afterwards |
| `acomusic.yt.lyrics(song)` | `Lyrics { synced, source, lines: [{ ms, text }] }` |

All of them use `needs { http.Client }` so tests can swap in recorded replies.
