"""Two rules on a built styles.json. No two ✦ styles share a core card on a champion they both suit
(SAME CORE), and no auto chain on a champion sits wholly inside a ✦ generic that suits that champion and
holds one of its core cards (INSIDE GENERIC: the same cards under two names).
Usage: python3 -I scripts/data-uniq.py <styles.json> [--inject <styles.edits.json> <starter.json>]
--inject adds the edits' generic ✦ entries (names turned into ids) to the list first: a planning
simulation on a list built without them. Exit 1 on any finding."""
import json, sys
st = json.load(open(sys.argv[1]))
styles = st["styles"]
roles = {int(k): v.get("roles", []) for k, v in st["champions"].items()}
if "--inject" in sys.argv:
    i = sys.argv.index("--inject")
    edits, pack = json.load(open(sys.argv[i + 1])), json.load(open(sys.argv[i + 2]))
    aug = {a["name"]: a["id"] for a in pack["augments"]}
    ch = {c["name"]: c["id"] for c in pack["champions"]}
    have = {s["id"] for s in styles}
    for e in edits["styles"]:
        if e["kind"] == "generic" and e.get("fun") and e["id"] not in have:
            styles.append({"id": e["id"], "kind": "generic", "fun": True, "roles": e["roles"],
                           "champions": [ch[n] for n in e.get("champions", [])],
                           "skip": [ch[n] for n, o in e.get("overrides", {}).items() if o.get("skip")],
                           "core": [aug[n] for n in e["core"]], "support": [aug[n] for n in e.get("support", [])]})
def suits(s, c):
    if c in s.get("skip", []):
        return False
    if s["kind"] == "champion":
        return c in s.get("champions", [])
    return c in s.get("champions", []) or bool(set(s.get("roles", [])) & set(roles.get(c, [])))
star = [s for s in styles if s.get("fun") and s.get("source", "hand") != "auto"]
autos = [s for s in styles if s.get("source") == "auto"]
bad = 0
for c in sorted(roles):
    mine = [s for s in star if suits(s, c)]
    for a in range(len(mine)):
        for b in range(a + 1, len(mine)):
            shared = set(mine[a]["core"]) & set(mine[b]["core"])
            if shared:
                bad += 1
                print(f"SAME CORE champion {c}: {mine[a]['id']} and {mine[b]['id']} share core {sorted(shared)}")
    for g in (s for s in mine if s["kind"] == "generic"):
        members = set(g["core"]) | set(g.get("support", []))
        for a in (x for x in autos if c in x.get("champions", [])):
            held = set(a["core"]) | set(a.get("support", []))
            if held <= members and held & set(g["core"]):
                bad += 1
                print(f"INSIDE GENERIC champion {c}: {a['id']} sits inside {g['id']}")
print(f"{len(star)} ✦ styles, {len(autos)} auto chains, {len(roles)} champions: {bad} finding(s)")
sys.exit(1 if bad else 0)
