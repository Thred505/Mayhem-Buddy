#!/usr/bin/env python3
"""The data workflow's logic: whether to build, which old loaders to run, and what a build's output means.

    python3 -I scripts/data-action.py decide --indexes DIR --data DIR --rule-file F --age-days N --tree SHA
                                             [--stopped-key HEX] [--force]
    python3 -I scripts/data-action.py key --sources LINE --tree SHA
    python3 -I scripts/data-action.py tags --git-tags FILE --base SHA
Standard library only. Prints key=value lines; the workflow checks each against a pattern before GITHUB_OUTPUT.
"""
import argparse, hashlib, json, os, re, sys

STALE_DAYS = 7
PATTERNS = {
    "aramhex_patch": re.compile(r"^[0-9]{1,3}\.[0-9]{1,3}$"),
    "ddragon": re.compile(r"^[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}$"),
    "cdragon": re.compile(r"^[0-9]{1,3}\.[0-9]{1,3}\.[0-9A-Za-z.+_-]{1,80}$"),
    "aramkit_version": re.compile(r"^[0-9]{1,3}\.[0-9]{1,3}$"),
    "data_path": re.compile(r"^data/[0-9]{1,3}\.[0-9]{1,3}-[0-9]{8}-[0-9a-f]{12}$"),
}
SAFE = re.compile(r"[^A-Za-z0-9 ._:;,>/+|#-]")


def clean(s, cap=300):
    return " ".join(SAFE.sub(" ", str(s)).split())[:cap]


def key2(p):
    return tuple(int(x) for x in p.split("."))


def read(path):
    try:
        with open(path, encoding="utf-8") as h:
            return json.load(h)
    except (OSError, ValueError):
        return None


def sources(ix):
    """(fields, unreadable names). Every field checked; a source with one bad field is unreadable."""
    got, bad = {}, []
    ah = read(os.path.join(ix, "aramhex.json"))
    try:
        assert PATTERNS["aramhex_patch"].fullmatch(ah["patch"]) and type(ah["seq"]) is int and ah["seq"] >= 0
        got.update(ah_patch=ah["patch"], ah_seq=ah["seq"], bands=ah.get("bands") is True, mode=ah.get("mode"))
    except Exception:
        bad.append("AramHex")
    ak = read(os.path.join(ix, "aramkit.json"))
    try:
        v = next(x for x in ak["versions"] if x["version"] == ak["latest"])
        assert PATTERNS["aramkit_version"].fullmatch(v["version"]) and PATTERNS["data_path"].fullmatch(v["dataPath"])
        got.update(ak_patch=v["version"], ak_path=v["dataPath"])
    except Exception:
        bad.append("ARAMKit")
    dd = read(os.path.join(ix, "ddragon.json"))
    try:
        assert PATTERNS["ddragon"].fullmatch(dd[0])
        got.update(dd=dd[0])
    except Exception:
        bad.append("Data Dragon")
    cd = read(os.path.join(ix, "cdragon.json"))
    try:
        assert PATTERNS["cdragon"].fullmatch(cd["version"])
        got.update(cd=cd["version"])
    except Exception:
        bad.append("CommunityDragon")
    return got, bad


def stop_key(line, tree):
    return hashlib.sha256(f"{line}|{tree}".encode()).hexdigest()


def decide(ix, data, rule, age_days, tree, stopped, force):
    starter = read(os.path.join(data, "starter.json"))
    if starter is None:
        raise SystemExit(2)
    digest = read(os.path.join(data, "sources", "aramkit.json")) or {}
    have = (key2(starter["patch"]), int(starter["aramhex_seq"]))
    s, bad = sources(ix)
    newer = "ah_patch" in s and (key2(s["ah_patch"]), s["ah_seq"]) > have
    stale = age_days >= STALE_DAYS and (newer or "AramHex" in bad)
    out = {"build": False, "alarm": False, "stale": stale, "why": "", "sources": "", "key": "0" * 64}
    if bad:
        out.update(why="unreadable: " + ", ".join(bad), alarm=stale)
        return out
    line = (f"dd {s['dd']} | cd {s['cd']} | aramhex {s['ah_patch']} seq {s['ah_seq']} | aramkit {s['ak_path']}"
            f" | rule {rule}")
    key = stop_key(line, tree)
    out.update(sources=line, key=key)
    mm = lambda v: ".".join(v.split(".")[:2])
    if (key2(s["ah_patch"]), s["ah_seq"]) < have:
        out.update(why=f"AramHex went back: {s['ah_patch']} seq {s['ah_seq']} under ours "
                       f"{starter['patch']} seq {starter['aramhex_seq']}", alarm=True)
        return out
    if mm(s["dd"]) != mm(s["cd"]):
        out.update(why=f"waiting for Data Dragon and CommunityDragon to agree: {s['dd']} vs {mm(s['cd'])}", alarm=stale)
        return out
    if s["mode"] != "normal":
        out.update(why="AramHex latest is not in its normal mode", alarm=stale)
        return out
    if not s["bands"]:
        out.update(why=f"AramHex {s['ah_patch']} seq {s['ah_seq']} has no rank bands yet", alarm=stale)
        return out
    moved = []
    if newer:
        moved.append(f"AramHex {starter['patch']} seq {starter['aramhex_seq']} -> {s['ah_patch']} seq {s['ah_seq']}")
    if not digest:
        moved.append("ARAMKit digest missing")
    else:
        if s["ak_path"] != digest.get("data_path"):
            moved.append(f"ARAMKit {digest.get('data_path')} -> {s['ak_path']}")
        if s["dd"] != digest.get("ddragon"):
            moved.append(f"Data Dragon {digest.get('ddragon')} -> {s['dd']}")
        if rule != digest.get("rule"):
            moved.append(f"ARAMKit rule {digest.get('rule')} -> {rule}")
    if force:
        moved.append("asked")
    elif moved and stopped == key:
        out.update(why="stopped on these sources and this main; waiting for one to move")
        return out
    mixed = [f"{n} {p}" for n, p in (("AramHex", s["ah_patch"]), ("ARAMKit", s["ak_patch"])) if p != mm(s["dd"])]
    if moved and mixed:
        moved.append("mixed: " + ", ".join(mixed))
    out.update(build=bool(moved), why="; ".join(moved) or "nothing moved")
    return out


def tags(path, base):
    if not re.fullmatch(r"[0-9a-f]{40}|[0-9a-f]{64}", base):
        raise SystemExit(2)
    try:
        with open(path, encoding="utf-8") as h:
            names = h.read().split()
    except OSError:
        raise SystemExit(2)
    pat = re.compile(r"^v([0-9]+)\.([0-9]+)\.([0-9]+)$")
    found = []
    for n in names:
        m = pat.fullmatch(n)
        if m:
            v = tuple(int(x) for x in m.groups())
            if v >= (0, 4, 1):
                found.append((v, n))
    return [n for _, n in sorted(set(found))] + [base]


def rule_from(path):
    try:
        with open(path, encoding="utf-8") as h:
            text = h.read()
    except OSError:
        raise SystemExit(2)
    found = re.findall(r"^pub const RULE: u32 = (\d+);$", text, re.M)
    if len(found) != 1:
        raise SystemExit(2)
    return int(found[0])


def show(out):
    for k, v in out.items():
        print(f"{k}={'true' if v is True else 'false' if v is False else clean(v)}")


def main(argv=None):
    ap = argparse.ArgumentParser(prog="data-action.py")
    sub = ap.add_subparsers(dest="cmd", required=True)
    d = sub.add_parser("decide")
    d.add_argument("--indexes", required=True)
    d.add_argument("--data", required=True)
    d.add_argument("--rule-file", required=True)
    d.add_argument("--age-days", type=int, required=True)
    d.add_argument("--tree", required=True)
    d.add_argument("--stopped-key", default="")
    d.add_argument("--force", action="store_true")
    k = sub.add_parser("key")
    k.add_argument("--sources", required=True)
    k.add_argument("--tree", required=True)
    t = sub.add_parser("tags")
    t.add_argument("--git-tags", required=True)
    t.add_argument("--base", required=True)
    a = ap.parse_args(argv)
    if a.cmd == "decide":
        show(decide(a.indexes, a.data, rule_from(a.rule_file), a.age_days, a.tree, a.stopped_key, a.force))
    elif a.cmd == "key":
        print(stop_key(a.sources, a.tree))
    else:
        print(json.dumps(tags(a.git_tags, a.base), separators=(",", ":")))
    return 0


if __name__ == "__main__":
    sys.exit(main())

