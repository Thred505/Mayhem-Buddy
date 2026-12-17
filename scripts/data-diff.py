"""Usage: python3 -I scripts/data-diff.py <before-data> <after-data>
The augments CommunityDragon added, removed or renamed, and the champions whose builds, item paths,
4th items or core items moved (ARAMKit and AramHex)."""
import json, sys
b, a = sys.argv[1], sys.argv[2]
L = lambda d, f: json.load(open(f"{d}/{f}"))
sb, sa = L(b, "starter.json"), L(a, "starter.json")
ab = {x["id"]: x["name"] for x in sb["augments"]}
aa = {x["id"]: x["name"] for x in sa["augments"]}
print("AUGMENTS added:", sorted((i, aa[i]) for i in aa.keys() - ab.keys()) or "none")
print("AUGMENTS removed:", sorted((i, ab[i]) for i in ab.keys() - aa.keys()) or "none")
print("AUGMENTS renamed:", sorted((i, ab[i], aa[i]) for i in ab.keys() & aa.keys() if ab[i] != aa[i]) or "none")
cn = {str(x["id"]): x["name"] for x in sa["champions"]}
cb, ca = L(b, "styles.json")["champions"], L(a, "styles.json")["champions"]
for field in ("builds", "paths", "fourth", "core_items"):
    moved = sorted(cn.get(c, c) for c in cb.keys() & ca.keys() if cb[c].get(field) != ca[c].get(field))
    print(f"CHAMPIONS {field} moved: {len(moved)}" + (": " + ", ".join(moved) if moved else ""))
