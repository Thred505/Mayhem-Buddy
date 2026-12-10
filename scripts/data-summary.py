#!/usr/bin/env python3
"""The review summary for a data refresh: what moved between two copies of data/, and the
build-option checks the guards don't make.

    python3 -I scripts/data-summary.py <before-dir> <after-dir>

Prints file versions and sizes, the starter pack's counts, the play-style list's counts, the card
leans per build family, the champions whose damage or core items moved, and the strong, weak,
pair and feed card reason lines that changed. Then "Checks: all
pass", or a PROBLEM line for each failed check and exit 1.
Names come from the two starter.json files, never from a download.

Run it after scripts/data-guards.sh, whose header has the steps of a refresh: it expects every
file to parse. Standard library only. Tests: python3 -I scripts/data-summary-test.py
"""

import json
import os
import struct
import sys
from collections import Counter, defaultdict

FAMILIES = ("tank", "ap", "ad")
# Data Dragon's boots as of patch 16.23. The build leaves boots out of every build; add new boots here.
BOOTS = {1001, 2422, 3005, 3006, 3009, 3010, 3013, 3020, 3047, 3111, 3117, 3158}
# Changed card-reason lines printed in full; the count covers the rest.
SHOWN_LINES = 50
# What the ARAMKit digest may hold for a champion and a build: ids and names, never counts or rates.
DIGEST_CHAMPION_FIELDS = {"builds", "links", "split"}
DIGEST_BUILD_FIELDS = {"family", "keys", "items", "next", "sets", "linked", "starters"}


def load(folder, name):
    with open(os.path.join(folder, name), encoding="utf-8") as f:
        return json.load(f)


def icons(folder):
    """icons.bin's list version and item ids. Little-endian: AUGI, version (u64), count (u32), then
    per icon: item id (i64), length (u32), PNG bytes."""
    with open(os.path.join(folder, "icons.bin"), "rb") as f:
        data = f.read()
    version, count = struct.unpack("<QI", data[4:16])
    at, ids = 16, set()
    for _ in range(count):
        item, length = struct.unpack("<qI", data[at : at + 12])
        ids.add(item)
        at += 12 + length
    return version, ids


def files(folder):
    out = set()
    for root, _, names in os.walk(folder):
        for name in names:
            out.add(os.path.relpath(os.path.join(root, name), folder).replace(os.sep, "/"))
    return out


def describe(folder, name):
    path = os.path.join(folder, name)
    if not os.path.isfile(path):
        return "absent"
    size = os.path.getsize(path)
    if name == "icons.bin":
        version, ids = icons(folder)
        return f"v{version}, {len(ids)} icons, {size} bytes"
    if name.endswith(".json"):
        value = load(folder, name)
        if isinstance(value, dict) and isinstance(value.get("version"), int):
            return f"v{value['version']}, {size} bytes"
    return f"{size} bytes"


def namer(*packs):
    """Champion and augment names by id, from starter packs (the later pack wins)."""
    champions, augments = {}, {}
    for pack in packs:
        champions.update({c["id"]: c["name"] for c in pack["champions"]})
        augments.update({a["id"]: a["name"] for a in pack["augments"]})
    return (lambda i: champions.get(int(i), str(i))), (lambda i: augments.get(int(i), str(i)))


def leans(styles):
    """Family -> card -> how many champions with two or more builds lean that card to it."""
    out = defaultdict(Counter)
    for c in styles["champions"].values():
        builds = c.get("builds", [])
        if len(builds) < 2:
            continue
        for b in builds:
            for card in b.get("cards", []):
                out[b["family"]][card] += 1
    return out


def reason_lines(reasons):
    """(kind, champion id, augment id, partner id) -> the line. Kinds: strong and weak (partner ""),
    pair (a measured strong pair on one champion) and feed (one card feeds the other on every
    champion; champion "*")."""
    out = {}
    for kind in ("strong", "weak"):
        for champion, by_card in reasons[kind].items():
            for card, i in by_card.items():
                out[(kind, champion, card, "")] = reasons["strings"][i]
    for champion, by_card in reasons.get("pairs", {}).items():
        for card, rows in by_card.items():
            for partner, i in rows:
                out[("pair", champion, card, str(partner))] = reasons["strings"][i]
    for card, rows in reasons.get("feeds", {}).items():
        for partner, i in rows:
            out[("feed", "*", card, str(partner))] = reasons["strings"][i]
    return out


def whole(value):
    if isinstance(value, float):
        return False
    if isinstance(value, list):
        return all(whole(x) for x in value)
    if isinstance(value, dict):
        return all(whole(x) for x in value.values())
    return True


def check(before, after):
    """The build-option checks the guards don't make, as the sentences that failed."""
    problems = []

    def need(ok, what):
        if not ok:
            problems.append(what)

    styles = load(after, "styles.json")
    digest, old_digest = load(after, "sources/aramkit.json"), load(before, "sources/aramkit.json")
    augments = {a["id"] for a in load(after, "starter.json")["augments"]}
    _, with_icon = icons(after)
    gold = styles.get("item_gold", {})

    need(digest.get("complete") is True, "the ARAMKit digest is complete")
    need(digest.get("rule", 0) >= old_digest.get("rule", 0), "the ARAMKit digest's rule doesn't go back")
    need(whole(digest), "the ARAMKit digest holds no fractions")
    builds = {c: d.get("builds", []) for c, d in styles["champions"].items()}
    need(whole(builds) and whole(gold) and whole(styles.get("parts", {})), "builds hold no fractions")
    with_builds = sum(1 for b in builds.values() if b)
    share = f"{with_builds} of {len(builds)}"
    need(with_builds * 20 >= len(builds) * 19, f"95% of champions have builds ({share})")

    named = {int(k) for k in styles.get("items", {})}
    priced = {int(k) for k in gold}
    for c, bs in builds.items():
        seen = set()
        for b in bs:
            nexts, sets, cards = b.get("next", []), b.get("sets", []), b.get("cards", [])
            ids = b["items"] + nexts + [i for s in sets for i in s]
            at = f"champion {c}: "
            unnamed = set(ids) - (named & with_icon)
            need(not unnamed, at + f"every build item has a name and an icon (not {sorted(unnamed)})")
            need(len(bs) > 1 or not cards, at + "cards only on champions with two or more builds")
            need(sets[:1] == [b["items"]], at + "the first set is the build's items")
            # 3 and 5 are augur-data's builds::MAX_NEXT and MAX_SETS: change them together.
            need(len(nexts) <= 3 and len(sets) <= 5, at + "at most 3 next items and 5 sets")
            need(all(i < 10000 for i in ids), at + "base item ids only")
            need(not (set(ids) & BOOTS), at + "no boots")
            need(not (set(nexts) & set(b["items"])), at + "next items aren't build items")
            unpriced = set(ids) - priced
            need(not unpriced, at + f"every build item has gold (not {sorted(unpriced)})")
            need(all(a in augments for a in cards), at + "cards are Mayhem augments")
            need(not (seen & set(cards)), at + "a card on at most one build")
            seen |= set(cards)
    for part, made in styles.get("parts", {}).items():
        need(part in gold and all(str(f) in gold for f in made), f"part {part} has gold")

    for c, d in digest.get("builds", {}).items():
        at = f"digest champion {c}: "
        need(set(d) <= DIGEST_CHAMPION_FIELDS, at + "no fields beyond builds, links, split")
        for b in d.get("builds", []):
            need(set(b) <= DIGEST_BUILD_FIELDS, at + "build fields")
            need(all(isinstance(k, str) for k in b.get("keys", [])), at + "archetype keys are names")
            item_ids = b.get("items", []) + b.get("next", []) + b.get("starters", [])
            item_ids += [i for s in b.get("sets", []) for i in s]
            for i in item_ids:
                need(1000 <= i < 1000000, at + f"{i} is an item id")
            need(all(a in augments for a in b.get("linked", [])), at + "linked cards are Mayhem augments")
        for ids in d.get("links", {}).values():
            need(all(a in augments for a in ids), at + "links are Mayhem augments")
        need(all(a in augments for a in d.get("split", [])), at + "split cards are Mayhem augments")
    return problems


def main(argv):
    if len(argv) != 3:
        print("usage: data-summary.py <before-dir> <after-dir>", file=sys.stderr)
        return 2
    before, after = argv[1], argv[2]
    old_pack, new_pack = load(before, "starter.json"), load(after, "starter.json")
    champion, augment = namer(old_pack, new_pack)
    old, new = load(before, "styles.json"), load(after, "styles.json")

    print("Files:")
    for name in sorted(files(before) | files(after)):
        print(f"  {name}: {describe(before, name)} -> {describe(after, name)}")

    def counts(p):
        return [
            ("patch", p["patch"]),
            ("AramHex seq", p["aramhex_seq"]),
            ("augments", len(p["augments"])),
            ("champions", len(p["champions"])),
            ("champions with tiers", len(p["tiers"])),
        ]

    pairs = zip(counts(old_pack), counts(new_pack))
    print("Starter: " + ", ".join(f"{what} {a} -> {b}" for (what, a), (_, b) in pairs))
    print(f"Styles: {len(old['styles'])} -> {len(new['styles'])}")

    def with_builds(s, least):
        return sum(1 for c in s["champions"].values() if len(c.get("builds", [])) >= least)

    print(
        f"Builds: champions with builds {with_builds(old, 1)} -> {with_builds(new, 1)}, "
        f"with two or more {with_builds(old, 2)} -> {with_builds(new, 2)}"
    )
    data_set = [load(d, "sources/aramkit.json").get("data_path") for d in (before, after)]
    print(f"ARAMKit data set: {data_set[0]} -> {data_set[1]}")

    print("Card leans (cards / champion-card pairs):")
    a, b = leans(old), leans(new)
    extra = sorted((set(a) | set(b)) - set(FAMILIES))
    for family in FAMILIES + tuple(extra):
        fa, fb = a[family], b[family]
        print(f"  {family}: {len(fa)} / {sum(fa.values())} -> {len(fb)} / {sum(fb.values())}")
        for card in sorted(set(fa) | set(fb), key=lambda k: (augment(k), k)):
            if fa[card] != fb[card]:
                print(f"    {augment(card)}: {fa[card]} -> {fb[card]}")

    both = sorted(set(old["champions"]) & set(new["champions"]), key=lambda c: (champion(c), c))

    def moved(field):
        was, now = old["champions"], new["champions"]
        return ", ".join(champion(c) for c in both if was[c].get(field) != now[c].get(field)) or "none"

    print(f"Damage moved: {moved('damage')}")
    print(f"Core items moved: {moved('core_items')}")

    ra, rb = reason_lines(load(before, "reasons.json")), reason_lines(load(after, "reasons.json"))

    def who(c):
        return "" if c == "*" else champion(c)

    changed = sorted(
        (k for k in set(ra) | set(rb) if ra.get(k) != rb.get(k)),
        key=lambda k: (augment(k[2]), k[0], who(k[1]), k),
    )

    def lines(r, kind):
        return sum(1 for k in r if k[0] == kind)

    counts = ", ".join(f"{kind} lines {lines(ra, kind)} -> {lines(rb, kind)}" for kind in ("strong", "weak", "pair", "feed"))
    print(f"Card reasons: {counts}, {len(changed)} changed")
    for k in changed[:SHOWN_LINES]:
        kind, c, card, partner = k
        if kind == "feed":
            where = f"(feed with {augment(partner)})"
        elif kind == "pair":
            where = f"on {who(c)} (pair with {augment(partner)})"
        else:
            where = f"on {who(c)} ({kind})"
        print(f"  {augment(card)} {where}: {ra.get(k)!r} -> {rb.get(k)!r}")
    if len(changed) > SHOWN_LINES:
        print(f"  ... and {len(changed) - SHOWN_LINES} more")

    problems = sorted(set(check(before, after)))
    for p in problems:
        print(f"PROBLEM: {p}")
    if problems:
        return 1
    print("Checks: all pass")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
