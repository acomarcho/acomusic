#!/usr/bin/env python3
"""make-dictionaries.py [CACHE_DIR]: makes the files the romanizer reads, in app/romanize/data. Run it only to change them.

japanese-1.bin   how Japanese words are read, for telling which reading a kanji has in a sentence. The app fetches it from
                 this repo when it first needs it, and checks it against the SHA-256 in core/readings.blood. It never changes,
                 see README.md there: a new one gets the next number.
pinyin.bin       how Chinese characters are read, inside the app.

From mecab-ipadic (NAIST licence), pinyin-data and phrase-pinyin-data (MIT) and Unihan (Unicode licence), see NOTICE there."""
import collections, csv, gzip, hashlib, io, os, re, struct, sys, tarfile, urllib.request, zipfile

CACHE = sys.argv[1] if len(sys.argv) > 1 else os.path.expanduser("~/.cache/acomusic-dictionaries")
DATA = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../app/romanize/data")
MECAB = "https://codeload.github.com/taku910/mecab/tar.gz/61b90ba6e669dc2d7d533d4a80d206f3b31d52b1"
CHARS = "https://raw.githubusercontent.com/mozillazg/pinyin-data/5294a278fbb187bd8fe966b7e83151e0416f22b3/kMandarin.txt"
PHRASES = "https://raw.githubusercontent.com/mozillazg/phrase-pinyin-data/99b9fa87503f6598c94dd7c083c170b71675410b/pinyin.txt"
UNIHAN = "https://www.unicode.org/Public/16.0.0/ucd/Unihan.zip"

def fetched(url):
    path = os.path.join(CACHE, hashlib.sha256(url.encode()).hexdigest()[:16])
    if not os.path.exists(path):
        os.makedirs(CACHE, exist_ok=True)
        with urllib.request.urlopen(url) as r: data = r.read()
        with open(path, "wb") as f: f.write(data)
    with open(path, "rb") as f: return f.read()

def save(name, data):
    packed = gzip.compress(bytes(data), 9, mtime=0)
    path = os.path.join(DATA, name)
    if name.startswith("japanese") and os.path.exists(path) and open(path, "rb").read() != packed: sys.exit(f"{name} may never change, give the new one the next number")
    with open(path, "wb") as f: f.write(packed)
    print(f"{name}: {len(packed):,} bytes, {len(data):,} unpacked, sha256 {hashlib.sha256(packed).hexdigest()}")

def front_coded(words):
    """Sorted words, each as how many bytes it shares with the one before, how many are its own, and those."""
    out, last = bytearray(), b""
    for w in words:
        n = 0
        while n < min(len(w), len(last)) and w[n] == last[n]: n += 1
        out += bytes([n, len(w) - n]) + w[n:]
        last = w
    return out

def planes(numbers):
    """The low bytes, then the high bytes. Packs better than one after the other."""
    raw = struct.pack(f"<{len(numbers)}H", *(n & 0xFFFF for n in numbers))
    return raw[::2] + raw[1::2]

# How a word stands to the one before it. In Latin letters 食べ|まし|た is one word, "tabemashita".
ALONE, ENDING, TE, AFTER, BEFORE, VERB = range(6)

def kind(pos):
    a, b = pos[0], pos[1]
    if a == "助動詞": return ENDING
    if a == "助詞" and b == "接続助詞": return TE
    if a in ("動詞", "形容詞") and b == "接尾" or a == "名詞" and b == "接尾": return AFTER
    if a == "接頭詞": return BEFORE
    if a in ("動詞", "形容詞"): return VERB
    return ALONE

# What is sung another way than the dictionary says, which was made from newspapers, or isn't in it: the word, how it is
# said, its kind and its cost. Found by reading real lyrics. The kinds are the numbers in left-id.def.
SONGS = """奴 ヤツ 1285 4000,奴ら ヤツラ 1306 4000,二人 フタリ 1285 1500,一人 ヒトリ 1285 1500,獣 ケモノ 1285 3000,側 ソバ 1285 5500,後 アト 1310 4000
真っ新 マッサラ 1287 3000,水面 ミナモ 1285 3000,せーの セーノ 3 2000,あぶく アブク 1285 3000,昏い クライ 43 3000,昏 クラ 1285 6000,貴女 アナタ 1306 4000
者達 モノタチ 1285 4000,愛し方 アイシカタ 1285 3000,降り止む フリヤム 762 3000,一番星 イチバンボシ 1285 1000,他 ホカ 1285 3000,うで ウデ 1285 6000,という トイウ 98 0"""

def japanese():
    tar = tarfile.open(fileobj=io.BytesIO(fetched(MECAB)))
    files = {m.name.split("/")[-1]: tar.extractfile(m).read() for m in tar if "/mecab-ipadic/" in m.name and m.isfile()}
    text = lambda name: files[name].decode("euc-jp")
    kinds = bytearray()
    for line in text("left-id.def").splitlines(): kinds.append(kind(line.split(" ")[1].split(",")))
    best = {}
    for name in files:
        if not name.endswith(".csv"): continue
        for r in csv.reader(io.StringIO(text(name))):
            assert r[1] == r[2]
            key = (r[0].encode(), int(r[1]))
            # Two words, or it would be "hontōwa".
            if r[0] == "本当は": continue
            # Of two readings with the same place in a sentence only the cheaper one can ever win. "iu", not "yū".
            if key not in best or int(r[3]) < best[key][0]: best[key] = (int(r[3]), r[11] if r[11].endswith("イウ") else r[12])
    for line in SONGS.replace("\n", ",").split(","):
        word, said, id, cost = line.split()
        best[word.encode(), int(id)] = (int(cost), said)
    words = sorted(best)
    kana = lambda s: "".join(chr(ord(c) + 0x60) if "ぁ" <= c <= "ゖ" else c for c in s)
    readings = bytearray()
    for w in words:
        said = re.sub("[^ァ-ヺー]", "", best[w][1])
        # Nothing when it is said as it is written.
        readings += b"\0" if said == kana(w[0].decode()) else bytes([len(said)]) + bytes(ord(c) - 0x30A0 for c in said)
    rows = text("matrix.def").splitlines()
    n = int(rows[0].split()[0])
    assert n == len(kinds)
    costs = [0] * (n * n)
    for row in rows[1:]:
        a, b, c = row.split()
        costs[int(a) * n + int(b)] = int(c)
    surfaces = front_coded([w[0] for w in words])
    save("japanese-1.bin", struct.pack("<4sIII", b"aco1", n, len(words), len(surfaces)) + kinds + planes(costs) + surfaces
         + planes([w[1] for w in words]) + planes([best[w][0] for w in words]) + readings)

# In songs these are nearly always read this way. Words where they aren't are among the phrases.
SUNG = {"妳": "nǐ", "祢": "nǐ", "著": "zhe", "乾": "gān", "長": "cháng", "长": "cháng", "得": "de", "喔": "o", "哦": "o", "啊": "a", "谁": "shéi", "誰": "shéi"}
MORE = {"看着": "kàn zhe", "那些": "nà xiē", "重来": "chóng lái"}

def common(c):
    """In everyday use on the mainland or in Taiwan."""
    try: return bool(c.encode("gb2312"))
    except UnicodeEncodeError: pass
    try: return c.encode("big5")[0] < 0xC9
    except UnicodeEncodeError: return False

def chinese():
    lines = lambda data: [l.split("#")[0].strip() for l in data.decode().splitlines() if l and l[0] != "#"]
    say = {}
    for l in lines(fetched(CHARS)):
        code, said = l.split(": ")
        say[chr(int(code[2:], 16))] = said.split(",")[0].split()[0]
    unihan = zipfile.ZipFile(io.BytesIO(fetched(UNIHAN)))
    simple = {}
    for l in unihan.read("Unihan_Variants.txt").decode().splitlines():
        if "\tkSimplifiedVariant\t" in l:
            a, _, b = l.split("\t")
            a, b = chr(int(a[2:], 16)), [chr(int(x[2:], 16)) for x in b.split()]
            if a not in b and len(b) == 1 or a in "裡著乾": simple[a] = b[-1] if a in "裡乾" else b[0]
    say = {c: s for c, s in say.items() if common(c)} | SUNG
    phrases = {}
    for l in lines(fetched(PHRASES)):
        w, said = l.split(": ")
        said = said.split()
        # Written as said alone: yī and bù change their tone before others.
        said = [{"一": "yī", "不": "bù"}.get(c, s) for c, s in zip(w, said)]
        if len(said) == len(w) and all(c in say for c in w) and any(say.get(c) != s for c, s in zip(w, said)): phrases["".join(simple.get(c, c) for c in w)] = " ".join(said)
    phrases |= MORE
    body = "\n".join(f"{c}{say[c]}" for c in sorted(say)) + "\n\n" + "\n".join(f"{a}{b}" for a, b in sorted(simple.items()) if a in say and b in say) + "\n\n" + "\n".join(f"{w}\t{phrases[w]}" for w in sorted(phrases))
    print(len(say), "characters", len(simple), "simplified", len(phrases), "phrases")
    save("pinyin.bin", body.encode())

if "chinese" not in sys.argv[2:]: japanese()
chinese()
