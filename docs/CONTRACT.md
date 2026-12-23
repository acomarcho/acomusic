# Blood core <-> Rust app contract

The core is a C library with two functions (`core/`). Strings are UTF-8 JSON.

```c
int64_t pulse_call(const uint8_t *dir, size_t, const uint8_t *req, size_t, uint8_t *out, size_t cap);
int64_t pulse_fetch(const uint8_t *url, size_t, uint8_t *out, size_t cap);   // cover art bytes
// > 0: bytes written.  < 0: `out` is too small, needs -n.  0: failed or trapped.
```

`dir` is the folder for saved files. The library holds no state between calls, so any thread may call it.
Never retry a change after a negative return: it has already been applied. Pass a big buffer instead.

Request: `{"op":"search", ...}`. Reply: `{"ok":...}` or `{"err":"short message"}`.

Song: `{"id","title","artist","album","secs","art"}` (`art` = https thumbnail URL).

YouTube part, namespace `pulse.yt` in `core/yt/`:

| Function | Returns |
|---|---|
| `pulse.yt.search(query)` | `Vec<Song>` |
| `pulse.yt.stream(id, mut visitor)` | `Stream { url, bytes, secs }`, and `visitor` holds a working id afterwards |
| `pulse.yt.lyrics(song)` | `Lyrics { synced, source, lines: [{ ms, text }] }` |

All of them use `needs { http.Client }` so tests can swap in recorded replies.
