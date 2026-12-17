"""Usage: python3 -I scripts/data-renames.py <before-data> <after-data> [build.txt]
The autos on the rebuilt list not named "<first card> chain", a check that each one really collides
among the chains that ship (or that the build renamed it because the name didn't fit a card's note,
read from build.txt), and every other auto whose name changed by id. Tests: data-renames-test.py."""
import json
import re
import sys
from collections import Counter

before, after = sys.argv[1], sys.argv[2]
log = open(sys.argv[3]).read() if len(sys.argv) > 3 else ""
load = lambda d, f: json.load(open(f"{d}/{f}"))
new, old = load(after, "styles.json"), load(before, "styles.json")
names = {a["id"]: a["name"] for a in load(after, "starter.json")["augments"]}
champ = {str(c["id"]): c["name"] for c in load(after, "starter.json")["champions"]}
was = {s["id"]: s["name"] for s in old["styles"]}
autos = [s for s in new["styles"] if s.get("source") == "auto"]
plain = lambda s: f"{names[s['core'][0]]} chain"
shared = Counter((s["champions"][0], plain(s)) for s in autos)
fit = set(re.findall(r"^\s*(auto-\S+): \".*\" doesn't fit a card's note; named \"", log, re.M))
rows = sorted((champ[str(s["champions"][0])], s["id"], s["name"]) for s in autos if s["name"] != plain(s))
lone = [s["id"] for s in autos
        if s["name"] != plain(s) and shared[(s["champions"][0], plain(s))] < 2 and s["id"] not in fit]
print(f"RENAMED {len(rows)} of {len(autos)} autos; longest {max((len(r[2]) for r in rows), default=0)}")
for c, i, n in rows:
    print(f"  {c}: {i}: {was.get(i, '(new)')} -> {n}")
print(f"FIT RENAMED (the build's own line): {len(fit & {i for _, i, _ in rows})}")
print("LONE RENAMED (must be none):", lone or "none")
renamed = {i for _, i, _ in rows}
other = sorted((champ[str(s["champions"][0])], s["id"], was[s["id"]], s["name"])
               for s in autos if s["id"] in was and was[s["id"]] != s["name"] and s["id"] not in renamed)
print(f"OTHER NAME CHANGES (a merge, a renamed card): {len(other)}")
for c, i, o, n in other:
    print(f"  {c}: {i}: {o} -> {n}")
