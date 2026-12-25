#!/usr/bin/env python3
"""What fills the Mac binary, from the linker's map: scripts/mac-sizes.py LINK_MAP [top N]

build-mac.sh leaves the map at ~/acomusic-build/$OUT/link.map on the Mac.
"""
import collections, re, sys

top = int(sys.argv[2]) if len(sys.argv) > 2 else 25
part, sections, owner, names = "", [], collections.Counter(), collections.Counter()
for line in open(sys.argv[1], errors="replace"):
    if line.startswith("# "):
        if line.rstrip().endswith(":"): part = line[2:].strip()
        continue
    f = line.rstrip("\n").split("\t")
    if part == "Sections:" and len(f) >= 4 and f[0].startswith("0x"):
        sections.append((int(f[1], 16), f"{f[2]},{f[3]}"))
    elif part == "Symbols:" and len(f) >= 3 and f[0].startswith("0x"):
        name = re.sub(r"^\[ *\d+\] ", "", f[2])
        size = int(f[1], 16)
        # Rust mangling: `Cs<hash>_9rune_text` holds the crate; the first one is where the code was written.
        crate = re.findall(r"C(?:s[0-9A-Za-z]*_)?(\d+)([a-z_][a-z0-9_]*)", name)
        legacy = re.match(r"_*ZN(\d+)([A-Za-z_]\w*)", name)
        if crate:
            n, rest = crate[0]
            who = rest[: int(n)]
        elif legacy:
            who = legacy[2][: int(legacy[1])]
        else:
            who = re.sub(r"[.\d$].*", "", name)[:24] or "?"
        owner[who] += size
        names[name[:150]] += size
for title, rows in ("sections", sorted(((s, n) for s, n in sections), reverse=True)), ("owners", [(s, n) for n, s in owner.most_common(top)]), ("symbols", [(s, n) for n, s in names.most_common(top)]):
    print(f"\n{title}")
    for size, name in rows[:top]:
        print(f"{size:>10,}  {name}")
