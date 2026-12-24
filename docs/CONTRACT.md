# Blood core <-> Rust app contract

The core is a C library with two functions (`core/`). Strings are UTF-8 JSON.

```c
int64_t acomusic_call(const uint8_t *dir, size_t, const uint8_t *req, size_t, uint8_t *out, size_t cap);
int64_t acomusic_fetch(const uint8_t *url, size_t, uint8_t *out, size_t cap);   // cover art bytes
// > 0: bytes written.  < 0: `out` is too small, needs -n.  0: failed or trapped.
```

`dir` is the folder for saved files. The library holds no state between calls, so any thread may call it.
Never retry a change after a negative return: it has already been applied. Pass a big buffer instead.

Request: `{"op":"search", ...}`. Reply: `{"ok":...}` or `{"err":"short message"}`.

Song: `{"id","title","artist","album","secs","art"}` (`art` = https thumbnail URL).

`search {query}` and `more {next, have: [ids]}` both answer `{"songs": [..], "next": token or null}`. `more` leaves out the songs in `have`. No songs but still a `next` means the last few pages had nothing new.

YouTube part, namespace `acomusic.yt` in `core/yt/`:

| Function | Returns |
|---|---|
| `acomusic.yt.search(query)` | `Page { songs, next }` |
| `acomusic.yt.more(next, have)` | `Page { songs, next }`, only songs not in `have` |
| `acomusic.yt.stream(id, mut visitor)` | `Stream { url, bytes, secs }`, and `visitor` holds a working id afterwards |
| `acomusic.yt.lyrics(song)` | `Lyrics { synced, source, lines: [{ ms, text }] }` |

All of them use `needs { http.Client }` so tests can swap in recorded replies.
