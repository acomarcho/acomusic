# Blood core <-> Rust app contract

The core is a C library with three functions (`core/`). Strings are UTF-8 JSON.

```c
int32_t pulse_open(const uint8_t *data_dir, size_t len);              // 0 = ok, call once
int64_t pulse_call(const uint8_t *req, size_t req_len, uint8_t *out, size_t out_cap);
// >= 0: bytes written to out.  < 0: buffer too small, needs -n bytes. Blocking; call off the UI thread.
```

Request: `{"op":"search", ...}`. Reply: `{"ok":...}` or `{"err":"short message"}`.

Song: `{"id","title","artist","album","secs","art"}` (`art` = https thumbnail URL).

YouTube part, namespace `pulse.yt` in `core/yt/`:

| Function | Returns |
|---|---|
| `pulse.yt.search(query)` | `Vec<Song>` |
| `pulse.yt.stream(id, visitor)` | `Stream { url, bytes, secs }` |
| `pulse.yt.visitor()` | `str`, cached by the caller |
| `pulse.yt.lyrics(song)` | `Lyrics { synced, source, lines: [{ ms, text }] }` |

All of them use `needs { http.Client }` so tests can swap in recorded replies.
