"""Calls the built Blood library through its C interface: try_core.py libpulse.so DATA_DIR"""
import ctypes, json, sys, time, threading
L = ctypes.CDLL(sys.argv[1]); d = sys.argv[2].encode()
sig = [ctypes.c_char_p, ctypes.c_size_t]
L.pulse_call.restype = L.pulse_fetch.restype = ctypes.c_int64
L.pulse_call.argtypes = sig * 3; L.pulse_fetch.argtypes = sig * 2
def call(**o):
    r = json.dumps(o).encode(); b = ctypes.create_string_buffer(8 << 20); t = time.time()
    n = L.pulse_call(d, len(d), r, len(r), b, len(b)); return round(time.time() - t, 2), json.loads(b.raw[:n]) if n > 0 else n
def song(q):
    ts, s = call(op="search", query=q); s = s["ok"][0]
    tl, u = call(op="stream", id=s["id"]); tw, w = call(op="lyrics", song=s)
    b = ctypes.create_string_buffer(4 << 20); a = s["art"].encode(); t = time.time(); n = L.pulse_fetch(a, len(a), b, len(b))
    print(q, "|", s["title"], "|", s["artist"], "| search", ts, "stream", tl, u.get("err") or u["ok"]["bytes"], "| lyrics", tw, len(w["ok"]["lines"]), w["ok"]["synced"], "| art", n, round(time.time() - t, 2))
print(call(op="load"))
ts = [threading.Thread(target=song, args=(q,)) for q in ["nujabes feather", "queen bohemian rhapsody", "yoasobi idol", "radiohead creep"]]
[t.start() for t in ts]; [t.join() for t in ts]
