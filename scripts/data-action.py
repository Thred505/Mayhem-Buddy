#!/usr/bin/env python3
"""The data workflow's logic: whether to build, which old loaders to run, and what a build's output means.

    python3 -I scripts/data-action.py decide --indexes DIR --data DIR --rule-file F --age-days N --tree SHA
                                             --inputs HEX [--stopped-key HEX] [--force]
                                             [--pack-age-days N] [--list-pack FILE]
    python3 -I scripts/data-action.py key --sources LINE --tree SHA
    python3 -I scripts/data-action.py inputs [--repo DIR] [--write FILE [--pack STARTER]]
    python3 -I scripts/data-action.py tree [--repo DIR]
    python3 -I scripts/data-action.py tags --git-tags FILE --base SHA
    python3 -I scripts/data-action.py classify REPORT_DIR ACCEPTED_FILE
    python3 -I scripts/data-action.py notes OLD_LOADERS_DIR
Standard library only. Prints key=value lines; the workflow checks each against a pattern before GITHUB_OUTPUT.
classify exits 0 on publish, pack or unchanged, 1 on stop, 2 if it can't run.
"""
import argparse, glob, hashlib, json, os, re, subprocess, sys

STALE_DAYS = 7
PACK_STALE_DAYS = 2  # the tiers: once Augur takes them only from here, a stuck pack reaches every player
PACK_FILES = ("data/starter.json", "data/tags.auto.json")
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


# What the published data is built from in this repo, besides the sources: the hand files, and the code that
# builds it: augur-data and the crates it builds on (augur-core, whose types it writes; augur-ui, whose note fit
# and fonts name the autos), plus Cargo.lock's crates from outside the repo. Tests, test data and docs sit
# outside these paths. The root Cargo.toml counts (its workspace dependencies, features and release profile) but
# for its workspace version line, which every release moves, its dev and test profiles, which the --release build
# doesn't read, and its comments; Cargo.lock's entries for our own crates are left out too: every release moves those.
# The workflow's own scripts and its pinned toolchain aren't inputs: a change there that should rebuild the
# data needs a forced run. The build writes the record (INPUTS_FILE); decide compares main's with it.
# data-action-test.py's InputSet checks this list against the crates' Cargo.toml and HAND_FILES.
INPUTS = ("crates/augur-core/Cargo.toml", "crates/augur-core/src", "crates/augur-data/Cargo.toml",
          "crates/augur-data/src", "crates/augur-ui/Cargo.toml", "crates/augur-ui/fonts", "crates/augur-ui/src",
          "data/sources/card-text.json", "data/styles.edits.json", "data/tags.edits.json")
LOCK, ROOT = "Cargo.lock", "Cargo.toml"
INPUTS_FILE = os.path.join("sources", "inputs.json")
HEX64 = re.compile(r"[0-9a-f]{64}")


def outside_crates(lock):
    """Cargo.lock's [[package]] entries with a source line: the crates from a registry or git."""
    return "\n\n".join(b.strip("\n") for b in lock.split("\n\n") if b.startswith("[[package]]") and "\nsource = " in b)


# Tables only debug and test builds read: the data is built with --release.
DEV_TABLE = re.compile(r"\[profile\.(dev|test)(\.[^\]]+)?\]")


def root_manifest(text):
    """The root Cargo.toml without what can't change the data: [workspace.package]'s version line, which every
    release moves; the [profile.dev…] and [profile.test…] tables, which only debug and test builds read; and
    comment-only and blank lines."""
    out, section = [], ""
    for line in text.splitlines():
        s = line.strip()
        if s.startswith("["):
            section = s.split("#", 1)[0].strip()
        if not s or s.startswith("#") or DEV_TABLE.fullmatch(section):
            continue
        if section == "[workspace.package]" and line.startswith("version = "):
            continue
        out.append(line)
    return "\n".join(out)


def inputs(repo):
    """sha256 over git's entries (mode, blob id, path) for INPUTS at HEAD, then HEAD's Cargo.lock entries for
    crates from outside and its root Cargo.toml as root_manifest reads it: the commit's inputs, not the working
    tree's."""
    git = ["git", "-C", repo]
    try:
        tree = subprocess.run([*git, "ls-tree", "-r", "-z", "--full-tree", "HEAD", "--", *INPUTS], capture_output=True)
        lock = subprocess.run([*git, "show", f"HEAD:{LOCK}"], capture_output=True)
        root = subprocess.run([*git, "show", f"HEAD:{ROOT}"], capture_output=True)
    except OSError as e:  # no git on the path
        print(f"inputs: {e}", file=sys.stderr)
        raise SystemExit(2)
    if tree.returncode or not tree.stdout or lock.returncode or root.returncode:
        print("inputs: git can't read HEAD's inputs, its Cargo.lock or its Cargo.toml", file=sys.stderr)
        raise SystemExit(2)
    h = hashlib.sha256(tree.stdout)
    for part in (outside_crates(lock.stdout.decode("utf-8", "replace")),
                 root_manifest(root.stdout.decode("utf-8", "replace"))):
        h.update(b"\0" + part.encode())
    return h.hexdigest()


def tree_key(repo):
    """HEAD's tree as the stop key reads it: every entry (mode, type, id, path) but PACK_FILES, so a tiers-only
    commit doesn't clear a stop on the play styles. sha256, 64 hex."""
    try:
        out = subprocess.run(["git", "-C", repo, "ls-tree", "-r", "-z", "--full-tree", "HEAD"], capture_output=True)
    except OSError as e:  # no git on the path
        print(f"tree: {e}", file=sys.stderr)
        raise SystemExit(2)
    if out.returncode or not out.stdout:
        print("tree: git can't read HEAD's tree", file=sys.stderr)
        raise SystemExit(2)
    keep = [e for e in out.stdout.split(b"\0")
            if e and e.split(b"\t", 1)[1].decode("utf-8", "replace") not in PACK_FILES]
    return hashlib.sha256(b"\0".join(keep)).hexdigest()


def list_have(record, pack_have):
    """The (patch, seq) the published list was built from, and its name: sources/inputs.json's patch and
    aramhex_seq. For a record without them (from before the tiers published alone), `pack_have` and no name: the
    pack the list's last commit had (--list-pack), else the current pack's."""
    try:
        p, s = record["patch"], record["aramhex_seq"]
        assert PATTERNS["aramhex_patch"].fullmatch(p) and type(s) is int and s >= 0
        return (key2(p), s), f"{p} seq {s}"
    except Exception:
        return pack_have, None


def decide(ix, data, rule, age_days, tree, stopped, force, inputs_now, pack_age_days=0, list_pack=None):
    starter = read(os.path.join(data, "starter.json"))
    if starter is None:
        raise SystemExit(2)
    digest = read(os.path.join(data, "sources", "aramkit.json")) or {}
    record = read(os.path.join(data, INPUTS_FILE))
    built_from = record.get("inputs") if isinstance(record, dict) else None
    have = (key2(starter["patch"]), int(starter["aramhex_seq"]))
    list_pack_have = list_have(read(list_pack) if list_pack else None, None)[0]
    lhave, lname = list_have(record, list_pack_have or have)
    lname = lname or f"{'.'.join(map(str, lhave[0]))} seq {lhave[1]}"
    s, bad = sources(ix)
    ah = (key2(s["ah_patch"]), s["ah_seq"]) if "ah_patch" in s else None
    newer_pack = ah is not None and ah > have
    newer_list = ah is not None and ah > lhave
    buildable = s.get("bands") and s.get("mode") == "normal"  # a seq with no rank bands can't become a pack
    stale = age_days >= STALE_DAYS and (newer_list or "AramHex" in bad)
    # A read that failed isn't proof the tiers are behind: it counts only at the list's age.
    stale_pack = bool((pack_age_days >= PACK_STALE_DAYS and newer_pack and buildable)
                      or (pack_age_days >= STALE_DAYS and "AramHex" in bad))
    out = {"build": False, "alarm": False, "stale": stale, "stale_pack": stale_pack, "why": "", "sources": "",
           "key": "0" * 64}
    if bad:
        out.update(why="unreadable: " + ", ".join(bad), alarm=stale or stale_pack)
        return out
    line = (f"dd {s['dd']} | cd {s['cd']} | aramhex {s['ah_patch']} seq {s['ah_seq']} | aramkit {s['ak_path']}"
            f" | rule {rule}")
    key = stop_key(line, tree)
    out.update(sources=line, key=key)
    mm = lambda v: ".".join(v.split(".")[:2])
    if ah < have:
        out.update(why=f"AramHex went back: {s['ah_patch']} seq {s['ah_seq']} under ours "
                       f"{starter['patch']} seq {starter['aramhex_seq']}", alarm=True)
        return out
    if mm(s["dd"]) != mm(s["cd"]):
        out.update(why=f"waiting for Data Dragon and CommunityDragon to agree: {s['dd']} vs {mm(s['cd'])}",
                   alarm=stale or stale_pack)
        return out
    if s["mode"] != "normal":
        out.update(why="AramHex latest is not in its normal mode", alarm=stale or stale_pack)
        return out
    if not s["bands"]:
        out.update(why=f"AramHex {s['ah_patch']} seq {s['ah_seq']} has no rank bands yet",
                   alarm=stale or stale_pack)
        return out
    moved = []
    if newer_pack:
        moved.append(f"AramHex {starter['patch']} seq {starter['aramhex_seq']} -> {s['ah_patch']} seq {s['ah_seq']}")
    elif newer_list:
        moved.append(f"play styles built from {lname} -> AramHex {s['ah_patch']} seq {s['ah_seq']}")
    if not digest:
        moved.append("ARAMKit digest missing")
    else:
        if s["ak_path"] != digest.get("data_path"):
            moved.append(f"ARAMKit {digest.get('data_path')} -> {s['ak_path']}")
        if s["dd"] != digest.get("ddragon"):
            moved.append(f"Data Dragon {digest.get('ddragon')} -> {s['dd']}")
        if rule != digest.get("rule"):
            moved.append(f"ARAMKit rule {digest.get('rule')} -> {rule}")
    if not (isinstance(built_from, str) and HEX64.fullmatch(built_from)):
        moved.append("no record of the hand files and data code")
    elif built_from != inputs_now:
        moved.append("hand files or data code changed")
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


# The old-loader legs: the newest TAG_LEGS releases, then main. The launcher (Augur 0.5.0 on) brings older Augurs up
# to date at their next start; the two releases cover players who haven't restarted since an update or whose update
# failed. Augur 0.4 never updates itself; only data-guards.sh's 512 KiB styles stop still speaks for it.
# data-check-job.sh's tags pattern takes at most two: change both together.
TAG_LEGS = 2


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
    return [n for _, n in sorted(set(found))[-TAG_LEGS:]] + [base]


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


# classify: what a build's report folder says. Every line a check printed is matched against its
# file's rows, first match wins. Kinds: stop (no publish), judge (a stop unless its key is in
# scripts/data-accepted.txt), notice (published, listed, and the data-notice issue hears of it), list
# (published and listed in the commit), head (the commit's header), info (nothing).

DIGITS = re.compile(r"[+-]?[0-9]+(?:[.,][0-9]+)*")
START_CHURN = 0.30  # over this share of champions with another Start, a person reads the change
LEANS_FLOOR = 0.7  # a card-lean family left with under this share of its champion-card pairs is a note
BODY_BYTES = 60_000
REPORT_CHARS = 60_000
LINE_CHARS = 500


def norm(line):
    return DIGITS.sub("#", line.strip())


def over(n):
    """A count row: a stop when its number is over n."""
    return lambda m, ctx: "stop" if int(m[1]) > n else "info"


def churn(m, ctx):
    changed, of = int(m[1]), int(m[2])
    if not (of and changed / of > START_CHURN):
        return "head"
    return "judge" if ctx["data_path"] else ("stop", "and the new ARAMKit data set couldn't be read for its key")


def under_section(header, kind):
    """A row that is `kind` under the given header row and info elsewhere."""
    return lambda m, ctx: kind if ctx["section"] == header else "info"


def leans(m, ctx):
    was, now = int(m[3]), int(m[5])  # champion-card pairs: `cards / pairs -> cards / pairs`
    return "notice" if ctx["section"] == "card leans" and now < LEANS_FLOOR * was else "info"


by_line = lambda line, m, ctx: norm(line)


def arammeta_unread(m, ctx):
    """AramMeta unread: a download another day may fix holds the publish a day (a transient stop), so the pack
    never ships thinner than the live one for a blip; a 404, a format change or the patch before publishes, with
    the notice."""
    if is_transient(m[1]):
        return "stop", "a download another day may fix; the next run reads it again", True
    return "notice"


def kind_parts(kind):
    """A row's kind as (kind, why, transient): a kind function gives the kind alone, with why, or with why and
    whether the next run may clear it."""
    t = kind if isinstance(kind, tuple) else (kind,)
    return t + ("", False)[len(t) - 1:]
# The styles with a spell_loop goal in data/styles.edits.json: the build prints `review: <id>: <Champion> (<why>)`
# for each champion one can't loop. A new one goes here; until then its lines stop as review lines no row knows.
LOOP_STYLES = ("archmage-loop",)

# (name, pattern on a build.txt line with its trailing blanks dropped, kind, key). Every line the build
# prints needs a row here: the last one stops on any other line until it has one.
BUILD_ROWS = [
    ("the build's error, read with its exit code", r"^error: ", "info", None),
    ("a Rust panic", r"^thread '[^']*' panicked at ", "stop", None),
    ("a Rust panic's backtrace hint", r"^note: run with `RUST_BACKTRACE=1` ", "info", None),
    ("a hand style's card text changed, so it ships card names, not its tip", r"^Card text changed: ", "stop",
     None),
    ("card text to re-read", r"^Re-read those cards: see target/card-text\.md \(not committed\)\.$", "info", None),
    ("card text confirmed", r"^Card text: every hand style's cards read as confirmed \(\d+ styles\)\.$", "info",
     None),
    ("a hand entry no longer matches its auto entry", r"^hand entry \S+: ", "stop", None),
    ("a style whose champions are all skipped", r"^style \S+: every champion it names is skipped$", "stop", None),
    ("AramHex augments outside the Mayhem list", r"^AramHex augment ids outside the Mayhem list: (\d+)$", over(0),
     None),
    ("AramHex champions CommunityDragon lacks",
     r"^AramHex champions missing from CommunityDragon's list \(tiers dropped\): (\d+)$", over(0), None),
    ("champions Data Dragon lacks", r"^Champions missing from Data Dragon: ", "stop", None),
    ("augments without text", r"^Augments without text: (\d+) \[.*\]$", over(0), None),
    ("augments without tags", r"^Augments without tags: \d+ \(add some in data/tags\.edits\.json\)$", "info", None),
    ("a build warning", r"^warning: ", "stop", None),
    ("a build across two patches", r"^PATCH MIX ", "stop", None),
    ("DeepARAM lists an augment Mayhem lacks", r"^reasons: DeepARAM's catalog lists .+, which no Mayhem augment "
     r"matches$", "stop", None),
    ("DeepARAM has two names for one augment",
     r"^reasons: DeepARAM's catalog has two names that normalise to one; one is ignored$", "stop", None),
    ("a card-reason table names something that moved", r"^reasons: card reasons(, |: )", "stop", None),
    ("a hand reason names no champion", r"^reasons: no champion called \".*\"; its lines are skipped$", "stop",
     None),
    ("a hand reason names no augment", r"^reasons: .+: no Mayhem augment called \".*\"; skipped$", "stop", None),
    ("a hand reason sits on a D card", r"^reasons: .+ / .+ is D there; its hand line shows as why it's weak$",
     "stop", None),
    ("a hand reason sits on a card that shows no line",
     r"^reasons: .+ / .+ there; only S, A and D cards show a line$", "stop", None),
    ("a champion without kit facts", r"^reasons: .+: no kit facts \(.*\); hand lines only$", "stop", None),
    ("a strong-pair link dropped", r"^reasons: dropped the link .*: it isn't trimmed or has a double space$", "stop",
     None),
    ("a Weapon of Destiny line left out",
     r"^reasons: .+: Weapon of Destiny's (item \d+ has no name; no first-item line|line left out: .*)$", "stop",
     None),
    ("Start churn", r"^Start: \d+ champions? with two rows, \d+ with one; \d+ follows? the first item path; "
     r"changed for (\d+) of (\d+) since the last list\.$", churn,
     lambda line, m, ctx: f"start-churn {ctx['data_path']} rule {ctx['rule']}"),
    ("a Start that leans to the other damage type", r"^review: Start: ", "judge", by_line),
    ("a skip_auto id no auto chain has", r"^skip_auto: no auto entry is called \S+ any more$", "judge", by_line),
    ("an auto chain left out for want of a name", r"^  \S+: no name fits a card's note; left out$", "judge",
     by_line),
    ("an augment DeepARAM's catalog lacks",
     r"^reasons: DeepARAM's catalog has no entry for .+; it gets text facts only$", "judge", by_line),
    ("a champion CommunityDragon has no file for",
     r"^reasons: .+: no spell tags \(https?://\S+: http status: 404\); only hand lines for it$", "notice", None),
    ("a champion without spell tags", r"^reasons: .+: no spell tags \(.*\); only hand lines for it$", "stop", None),
    ("an item transform the app's table doesn't match", r"^review: item transform( gone| chain)?: ", "notice",
     None),
    ("AramMeta unread", r"^review: arammeta: (.*)$", arammeta_unread, None),
    ("a loop style without a target", rf"^review: ({'|'.join(LOOP_STYLES)}): .+ \(.+\)$", "list", None),
    ("an auto chain renamed to fit a card's note", r"^  \S+: \".*\" doesn't fit a card's note; named \".*\"$", "list",
     None),
    ("a champion never offered a style's card", r"^style \S+: .+ is never offered .+, a (core|support) card$",
     "list", None),
    ("Destiny shows for champions but AramHex gave none of them a win rate (its wins field may be missing)",
     r"^Destiny: [1-9]\d* champions; .*; rates AramHex 0, ", "stop", None),
    ("Destiny", r"^Destiny: \d+ champions; AramMeta's pick shows for \d+ \(\d+ the same item as AramHex's\); rates "
     r"AramHex \d+, (AramMeta \d+, )?none \d+; left out: under [0-9.]+: \d+, not sold: \d+$", "head", None),
    ("AramMeta's commit", r"^AramMeta [0-9a-f]{40} \(\S+\), patch [0-9.]+$", "head", None),
    ("AramMeta's picks", r"^AramMeta picks: \d+, carried over \d+, unread \d+$", "head", None),
    ("a data file written", r"^Wrote data/(styles\.json v\d+ \(|icons\.bin \(|reasons\.json v\d+ \(|starter\.json: )",
     "head", None),
    ("the patch", r"^Patch [0-9.]+: Data Dragon [0-9.]+, CommunityDragon's [0-9.]+ folder\.$", "head", None),
    ("a chain the tier gate drops on a thin D", r"^  Tier gate, letter from fewer games: .+: .+ \(.+ D\)$", "list",
     None),
    ("Tier spread", r"^Tier spread: S [0-9.]+%  A [0-9.]+%  B [0-9.]+%  C [0-9.]+%  D [0-9.]+%   \(few games \d+, "
     r"no data \d+, letters from fewer games \d+\)$", "head", None),
    ("a generic style's champion count", r"^style \S+: \d+ of \d+ suiting champions are offered every core card$",
     "info", None),
    ("weak lines left out", r"^reasons: weak lines left out, the card leaning to the build of the other damage "
     r"type: \d+$", "info", None),
    ("auto chain counts", r"^Auto chains: \d+ \(\d+ with arammayhem, \d+ with ARAMKit, \d+ with both\), \d+ traps, "
     r"\d+ candidates\.$", "info", None),
    ("dropped chain counts", r"^Dropped: \d+ chains by the tier gate, \d+ with under 2 known augments, \d+ combos "
     r"labelled trap; \d+ augment names not in Mayhem; \d+ unknown champions; \d+ trap augments kept out of their "
     r"champion's chains; rescued \d+ chains by dropping \d+ never-offered augments\.$", "info", None),
    ("build counts", r"^Builds: \d+ champions, \d+ with two or more \(\d+ AP and AD\); gold for \d+ items, \d+ of "
     r"them parts\.$", "info", None),
    ("starting item counts", r"^Starting items: \d+ of \d+ builds, and \d+ of \d+ main builds\.$", "info", None),
    ("Weapon of Destiny counts", r"^Weapon of Destiny: a first item for \d+ of \d+ champions; their games are in "
     r"target/wod-items\.md \(not committed\)\.$", "info", None),
    ("item path counts", r"^Item paths: \d+ of \d+ champions with builds have two or more, and \d+ ha(s|ve) 4th "
     r"items; \d+ takes? AramHex's paths; ARAMKit and AramHex disagree on \d+ best paths?\. See "
     r"target/item-paths\.md \(not committed\)\.$", "info", None),
    ("spell pair counts", r"^Spell pairs: \d+ champions with three, \d+ with two, \d+ with one; \d+ with tiers have "
     r"none\.$", "info", None),
    ("champion win rate counts", r"^Champion win rates: \d+ champions; \d+ with tiers have none\.$", "info", None),
    ("the review files written", r"^Wrote target/style-candidates\.json \(\d+ generic candidates\) and "
     r"target/style-auto-sources\.json \(not committed\)\.$", "info", None),
    ("a champion ARAMKit has no file for",
     r"^ARAMKit has no file for .+ \(-?\d+\) in data/\S+; (its ARAMKit data is kept from the last set|it has no "
     r"ARAMKit data)$", "notice", None),
    ("a missing ARAMKit champion asked again", r"^ARAMKit champion -?\d+ asked again: .+; it stays missing$", "notice",
     None),
    ("a download tried again", r"^  .+; trying again in \d+ s$", "info", None),
    ("a stage", r"^(Data Dragon and CommunityDragon versions|CommunityDragon augment and champion lists|Augment text "
     r"\(about \d+ MB\)|AramHex stats|Play styles: .+|AramMeta's Weapon of Destiny picks|arammayhem combos|ARAMKit "
     r"pairs \(.+\)|Card leans and reasons: .+|CommunityDragon champion files for \d+ champions \(one a second\)|"
     r"Icons for \d+ items and \d+ summoner spells)…$", "info", None),
    ("a blank line", r"^$", "info", None),
    ("another review line", r"^review: ", "judge", by_line),
    ("a line no rule knows", r"", "judge", by_line),
]
# The build.txt rows that can stop, by the part they hold. The play-style stage's rows (build_styles: the list, its
# card reasons and icons, every review: line) hold the list alone, so a changed pack can still publish. The pack's
# own rows feed the tiers and the tags; a panic, a warning, a mix of patches or a line no row knows could come
# from anywhere: those hold both. data-action-test.py checks every row that can stop is in one of the two.
BUILD_LIST_ROWS = frozenset({
    "a hand style's card text changed, so it ships card names, not its tip",
    "a hand entry no longer matches its auto entry", "a style whose champions are all skipped",
    "champions Data Dragon lacks", "DeepARAM lists an augment Mayhem lacks", "DeepARAM has two names for one augment",
    "a card-reason table names something that moved", "a hand reason names no champion",
    "a hand reason names no augment", "a hand reason sits on a D card", "a hand reason sits on a card that shows no line",
    "a champion without kit facts", "a strong-pair link dropped", "a Weapon of Destiny line left out", "Start churn",
    "a Start that leans to the other damage type", "a skip_auto id no auto chain has",
    "an auto chain left out for want of a name", "an augment DeepARAM's catalog lacks", "a champion without spell tags",
    "AramMeta unread",
    "Destiny shows for champions but AramHex gave none of them a win rate (its wins field may be missing)",
    "another review line",
})
BUILD_BOTH_ROWS = frozenset({
    "a Rust panic", "AramHex augments outside the Mayhem list", "AramHex champions CommunityDragon lacks",
    "augments without text", "a build warning", "a build across two patches", "a line no rule knows",
})
GUARD_ROWS = [
    ("a guard passed", r"^PASS ", "info", None),
    ("a guard failed", r"^FAIL ", "stop", None),
    ("a version more than one up (only a rollback's bump does that)", r"^WARN 3 ", "stop", None),
    ("styles.json over what Augur before 0.6.0 reads", r"^WARN 2 size: styles\.json ", "stop", None),
    ("fewer champions with AramMeta's Destiny pick",
     r"^WARN 7 counts: styles\.json champions with an AramMeta Destiny item ", "notice", None),
    ("fewer trap augments from arammayhem",
     r"^WARN 7 counts: styles\.json trap augments ", "notice", None),
    ("a large share of the list changed", r"^WARN 12 change share: ", "list", None),
    ("a guard warned", r"^WARN ", "stop", None),
    ("a line the guards don't print", r"", "stop", None),
]
SUMMARY_ROWS = [
    ("the summary found a problem", r"^PROBLEM", "stop", None),
    ("card leans", r"^Card leans \(cards / champion-card pairs\):$", "info", None),
    ("a card-lean family thinned", r"^  (\S+): (\d+) / (\d+) -> (\d+) / (\d+)$", leans, None),
    ("a summary line", r"", "info", None),
]
COVER_ROWS = [
    ("the list's size", r"^COVER list v\d+: \d+ styles \(\d+ with a star\)$", "info", None),
    ("star styles that overlap", r"^COVER star x star start overlaps \(must be 0\): (\d+)$", over(0), None),
    ("two star styles start on one card", r"^  OVERLAP ", "stop", None),
    ("star styles never seen", r"^COVER invisible \(must be 0; re-check each by hand\): (\d+)$", over(0), None),
    ("a star style a champion never sees", r"^  INVISIBLE ", "stop", None),
    ("star styles that never show Unlocks", r"^COVER never star Unlocks: \d+$", "info", None),
    ("a star style that never shows Unlocks", r"^  NEVER ", "list", None),
    ("autos sharing a hand style's cards", r"^COVER auto x hand sharing 2\+ members: \d+$", "info", None),
    ("a published auto sharing a hand style's cards", r"^  SHARED .+ \[kept\] \S+ ~ \S+: .+$", "list", None),
    ("a new or changed auto sharing a hand style's cards", r"^  SHARED .+ \[(NEW|CHANGED)\] (\S+ ~ \S+: .+)$", "judge",
     lambda line, m, ctx: "shared " + m[2]),
    ("a line the coverage check doesn't print", r"", "stop", None),
]
UNIQ_ROWS = [
    ("two star styles share a core card", r"^SAME CORE champion ", "stop", None),
    ("an auto chain inside a star generic style", r"^INSIDE GENERIC champion ", "stop", None),
    ("uniq findings", r"^\d+ ✦ styles, \d+ auto chains, \d+ champions: (\d+) finding\(s\)$", over(0), None),
    ("a line uniq doesn't print", r"", "stop", None),
]
RENAME_ROWS = [
    ("renamed autos", r"^RENAMED \d+ of \d+ autos; longest \d+$", "info", None),
    ("renamed by the build", r"^FIT RENAMED \(the build's own line\): \d+$", "info", None),
    ("no lone renames", r"^LONE RENAMED \(must be none\): none$", "info", None),
    ("an auto renamed with nothing it collides with", r"^LONE RENAMED ", "stop", None),
    ("other name changes", r"^OTHER NAME CHANGES \(a merge, a renamed card\): \d+$", "info", None),
    ("another name change", r"^  \S.*: \S+: .+ -> .+$", under_section("other name changes", "list"), None),
    ("a line the rename check doesn't print", r"", "stop", None),
]
DIFF_ROWS = [
    ("no augments moved", r"^AUGMENTS (added|removed|renamed): none$", "info", None),
    ("augments CommunityDragon moved", r"^AUGMENTS (added|removed|renamed): ", "list", None),
    ("champions whose items moved", r"^CHAMPIONS (builds|paths|fourth|core_items) moved: \d+(: .+)?$", "head", None),
    ("a line the augment diff doesn't print", r"", "stop", None),
]
for table in (BUILD_ROWS, GUARD_ROWS, SUMMARY_ROWS, COVER_ROWS, UNIQ_ROWS, RENAME_ROWS, DIFF_ROWS):
    table[:] = [(name, re.compile(p), kind, key) for name, p, kind, key in table]

# The lines every build that exits 0 prints (main.rs: report, the Wrote lines, Destiny, the card-text lines).
BUILD_REQUIRED = [
    (r"^AramHex augment ids outside the Mayhem list: \d+$", "AramHex augment ids outside the Mayhem list: N"),
    (r"^Augments without text: \d+ ", "Augments without text: N […]"),
    (r"^Start: .+; changed for \d+ of \d+ since the last list\.$", "Start: … changed for C of N since the last list."),
    (r"^Card text: every hand style's cards read as confirmed |^Card text changed: ",
     "Card text: every hand style's cards read as confirmed (N styles). / Card text changed: …"),
    (r"^Tier spread: ", "Tier spread: …"),
    (r"^Destiny: ", "Destiny: …"),
    (r"^Wrote data/styles\.json v\d+ ", "Wrote data/styles.json vN …"),
]
# One row of each guard the guards print on every run that gets past their first checks (files, then paths).
GUARD_REQUIRED = [(rf"^(PASS|WARN|FAIL) {n} ", f"PASS {n} …") for n in (6, 4, 5, 2, 3, 7, 8, 12, 13, 14)] + [
    (r"^(PASS|FAIL) 5 only data/", "PASS 5 only data/"),
    (r"^(PASS|FAIL) 4 no deletion \(git\)", "PASS 4 no deletion (git)"),
]

# (file stem, what it's called, its rows, the lines it prints when it ran to its end)
CHECKS = [
    ("guards", "the guards", GUARD_ROWS, GUARD_REQUIRED),
    ("summary", "the summary", SUMMARY_ROWS, [(r"^Checks: all pass$", "Checks: all pass")]),
    ("coverage", "the coverage check", COVER_ROWS,
     [(r"^COVER star x star start overlaps \(must be 0\): \d+$", "COVER star x star start overlaps (must be 0): N"),
      (r"^COVER invisible \(must be 0; re-check each by hand\): \d+$",
       "COVER invisible (must be 0; re-check each by hand): N"),
      (r"^COVER never star Unlocks: \d+$", "COVER never star Unlocks: N"),
      (r"^COVER auto x hand sharing 2\+ members: \d+$", "COVER auto x hand sharing 2+ members: N")]),
    ("uniq", "uniq", UNIQ_ROWS,
     [(r"^\d+ ✦ styles, \d+ auto chains, \d+ champions: \d+ finding\(s\)$", "N ✦ styles, … : N finding(s)")]),
    ("renames", "the rename check", RENAME_ROWS,
     [(r"^LONE RENAMED \(must be none\): none$", "LONE RENAMED (must be none): none")]),
    ("diff", "the augment diff", DIFF_ROWS,
     [(r"^AUGMENTS added: ", "AUGMENTS added: …"), (r"^AUGMENTS removed: ", "AUGMENTS removed: …"),
      (r"^AUGMENTS renamed: ", "AUGMENTS renamed: …")]),
    ("tests", "the tests", None, []),
]
# The checks that read the play styles alone: their stops hold the list, not the pack.
LIST_CHECKS = ("coverage", "uniq", "renames")
# The checks a tiers-only run makes again on data/ as it will be published (pack-<stem>.txt and .exit).
PACK_CHECKS = ("guards", "summary", "coverage", "tests")
# Guards 12 and 14 read the list alone; guards 2, 3 and 7 name their file first, and these files (or "hand" styles)
# feed only the play styles and the card reasons. Any other guard line holds both.
LIST_GUARDS = ("12", "14")
NAMED_GUARDS = ("2", "3", "7")
LIST_FILES = ("styles.json", "icons.bin", "reasons.json", "sources/aramkit.json", "sources/card-text.json", "hand")
GUARD_LINE = re.compile(r"^(?:PASS|WARN|FAIL) ([0-9]+) (?:[^:]*: (\S+))?")
STATUS = re.compile(r"http status: ([0-9]{3})\b")
PANIC = re.compile(r"^thread '[^']*' panicked at ")
CONTROL = re.compile("[\x00-\x1f\x7f-\x9f\u200b-\u200f\u202a-\u202e\u2060-\u2069\ufeff]")
PATHS = re.compile(r"/home/|/tmp/|/Users/", re.I)
# The words the repo's commit scan refuses, as (length, first 16 hex of sha256) so this public file
# doesn't spell them: found anywhere in a run of letters, digits and dashes, and one only as a whole word.
SCAN_PARTS = {(11, "b745109ff7ccef76"), (6, "c857d09db23e6822"), (9, "c70eca6b0f88f44d"),
              (11, "b225390a8984c8de"), (8, "94a168d2da574b00"), (10, "8b3ed8af70bd3b1d"),
              (7, "249215fed826e1cf"), (3, "487b91042c7cf27a"), (6, "cbc62794911ff31b"),
              (7, "eca9f7b74aec4652"), (7, "23d99d8f921ce16c")}
SCAN_WORDS = {"32e83e92d45d71f6"}


class Item:
    """One finding: its kind, where it's from and why, the line it quotes, its accept key, and the part it holds
    when it stops: "list" (the play styles alone) or "both" (the tiers too)."""

    def __init__(self, kind, why, line="", key=None, transient=False, part="both"):
        self.kind, self.why, self.line, self.key, self.transient = kind, why, line, key, transient
        self.part = part

    def text(self):
        return f"{self.why}: {self.line}" if self.line else self.why


def defuse(s):
    """Third-party text made safe to quote: no fence breaks, mentions, issue links or markers."""
    s = CONTROL.sub(" ", s).replace("`", "'").replace("@", "(at)")
    s = re.sub(r"#(?=[0-9])", "# ", s).replace("<!--", "<! --").replace("-->", "-- >")
    return s if len(s) <= LINE_CHARS else s[:LINE_CHARS] + "…"


def hashed(s):
    return hashlib.sha256(s.encode()).hexdigest()[:16]


def carries(line):
    """Whether a commit line holds a local path or a word the repo's commit scan refuses."""
    low = line.lower()
    if PATHS.search(line) or any(hashed(w) in SCAN_WORDS for w in re.findall(r"[a-z0-9_]+", low)):
        return True
    lengths = {n for n, _ in SCAN_PARTS}
    return any((n, hashed(run[i:i + n])) in SCAN_PARTS
               for run in re.findall(r"[a-z0-9-]+", low) for n in lengths for i in range(len(run) - n + 1))


def lines_of(path):
    """A file's lines, split on newlines only; None when it can't be read."""
    try:
        with open(path, encoding="utf-8", errors="replace") as h:
            text = h.read()
    except OSError:
        return None
    return text.removesuffix("\n").split("\n") if text else []


def digest_at(r, where):
    d = read(os.path.join(r, where, "sources", "aramkit.json"))
    return d if isinstance(d, dict) else None


def exit_of(r, stem):
    got = lines_of(os.path.join(r, f"{stem}.exit"))
    if got is None:
        return None, f"{stem}.exit is missing"
    if len(got) != 1 or not re.fullmatch(r"[0-9]{1,3}", got[0].strip()):
        return None, f"{stem}.exit doesn't hold an exit code"
    return int(got[0]), ""


def accepted(path):
    with open(path, encoding="utf-8") as h:
        return {x.strip() for x in h.read().replace("\r", "").split("\n")
                if x.strip() and not x.lstrip().startswith("#")}


def sort_lines(name, rows, lines, ctx, found, part):
    """Each line's finding under the first row it matches; part(row name, line) says which part it holds."""
    ctx["section"] = ""
    for raw in lines:
        line = raw.rstrip()
        for row, rx, kind, key in rows:
            m = rx.search(line)
            if m:
                break
        else:  # every table ends with a row for any other line
            raise ValueError(f"{name}: no row for a line")
        kind, why, transient = kind_parts(kind(m, ctx) if callable(kind) else kind)
        if not line.startswith(" "):
            ctx["section"] = row
        if kind != "info":
            found.append(Item(kind, f"{row}{', ' + why if why else ''} ({name})", line.strip(),
                              key(line, m, ctx) if key and kind == "judge" else None, transient=transient,
                              part=part(row, line)))


def build_part(row, line):
    return "list" if row in BUILD_LIST_ROWS else "both"


def guard_part(line):
    """The part a guard line holds: the list for guards 12 and 14, and for guards 2, 3 and 7 on a file only the
    play styles and the card reasons read; both for any other line."""
    m = GUARD_LINE.match(line)
    if not m:
        return "both"
    return "list" if m[1] in LIST_GUARDS or (m[1] in NAMED_GUARDS and m[2] in LIST_FILES) else "both"


def guard_row_part(row, line):
    """guard_part as sort_lines asks it: a guard line names its part itself, whatever row it matched."""
    return guard_part(line)


def guards_exit_part(code, lines, items):
    """The part a guards run's non-zero exit holds. A FAIL exits 1 whichever file it names, so the exit is the
    list's only when it is 1, a FAIL line is there and every line that stops is the list's; any other exit, or 1
    with no FAIL line, is a guard that died partway."""
    on_list = all(it.part == "list" for it in items if it.kind == "stop")
    return "list" if code == 1 and on_list and any(x.startswith("FAIL ") for x in lines) else "both"


def is_transient(error):
    """retry.rs's is_final, turned round: a download error (`<url>: <error>`) another day may fix. Only a final
    status (the last one counts: a 4xx but 408 and 429) or a body over its cap keeps it."""
    if not re.search(r"https?://[^\s\"']+: ", error):
        return False
    status = [int(s) for s in STATUS.findall(error)]
    final = bool(status) and 400 <= status[-1] < 500 and status[-1] not in (408, 429)
    return not (final or "larger than request limit" in error or "-byte cap" in error)


def check_build(r, ctx, found):
    lines = lines_of(os.path.join(r, "build.txt"))
    code, why = exit_of(r, "build")
    if lines is None or code is None:
        found.append(Item("stop", "the build didn't run", why or "build.txt is missing"))
        return None
    errors = [x for x in lines if x.startswith("error: ")]
    lines, panics = panic_blocks(lines)
    if code == 101:
        found.append(Item("stop", "the build crashed (exit 101)", panics[-1] if panics else ""))
    else:
        found.extend(Item("stop", f"a Rust panic in a build that exited {code}", x) for x in panics)
        if code and errors:
            found.append(Item("stop", f"the build stopped (exit {code})", errors[-1].strip(),
                              transient=code == 1 and is_transient(errors[-1])))
        elif code:
            found.append(Item("stop", f"the build ended with exit {code} and no error line"))
        elif errors:
            found.append(Item("stop", "the build printed an error line but exited 0", errors[-1].strip()))
    if code == 0:
        required("the build", BUILD_REQUIRED, lines, found)
    sort_lines("build.txt", BUILD_ROWS, lines, ctx, found, build_part)
    return code


def panic_blocks(lines):
    """The lines without their panics, and each panic folded into one line: where, then its message (up to the
    backtrace hint, five lines at most)."""
    rest, panics, block = [], [], None
    for x in lines:
        if PANIC.search(x):
            block = [x.strip()]
            panics.append(block)
        elif block is not None and len(block) < 6 and not x.startswith("note: run with `RUST_BACKTRACE=1` "):
            block.append(x.strip())
        else:
            block = None
            rest.append(x)
    return rest, [" ".join(b) for b in panics]


def required(called, wants, lines, found, part="both"):
    for want, shown in wants:
        if not any(re.search(want, x.rstrip()) for x in lines):
            found.append(Item("stop", f"{called} printed no line like this", shown, part=part))


def failed_tests(lines, name):
    """The failed tests a test run printed, each its own stop (the first twenty)."""
    failed = [x for x in lines if re.search(r"FAILED|panicked| [1-9][0-9]* failed|^error", x)]
    return [Item("stop", f"a failed test ({name})", x.strip()) for x in failed[:20]]


def check_sources(r, found):
    before, after = (" ".join(lines_of(os.path.join(r, f"sources-{w}.txt")) or []).strip()
                     for w in ("before", "after"))
    if not before and not after:
        found.append(Item("stop", "a source couldn't be read before or after the build", transient=True))
    elif before != after:
        found.append(Item("stop", "a source moved during the build", f"before: {before or '(unread)'}; after: "
                                                                     f"{after or '(unread)'}", transient=True))


def check_after(r, ctx, found):
    """What only a build that exited 0 has: each check's output, the tests, and what data/ became."""
    for stem, called, rows, wants in CHECKS:
        lines = lines_of(os.path.join(r, f"{stem}.txt"))
        code, why = exit_of(r, stem)
        part = "list" if stem in LIST_CHECKS else "both"
        if lines is None:
            found.append(Item("stop", f"{called} didn't run", f"{stem}.txt is missing", part=part))
            continue
        items = []  # the check's own lines, sorted first: the guards' exit reads them
        if rows:
            sort_lines(f"{stem}.txt", rows, lines, ctx, items,
                       guard_row_part if stem == "guards" else lambda row, line, p=part: p)
        if code is None:
            found.append(Item("stop", f"{called} didn't run", why, part=part))
        elif code:
            found.append(Item("stop", f"{called} exited {code}",
                              part=guards_exit_part(code, lines, items) if stem == "guards" else part))
            if stem == "tests":
                found.extend(failed_tests(lines, "tests.txt"))
        # A check that stopped short of its last line holds what the check reads: a lone rename, for one, is
        # printed on that line in place of "none".
        required(called, wants, lines, found, part)
        found.extend(items)
    got = lines_of(os.path.join(r, "same-after-tests.txt"))
    if got is None or [x.strip() for x in got] != ["same"]:
        found.append(Item("stop", "data/ changed during the tests",
                          f"same-after-tests.txt says {' '.join(got or ['nothing'])[:60]}"))
    # sources.txt starts with the indexes' line after the build: unread, check_sources has stopped already,
    # transient, and this part adds no reason of its own.
    after_unread = not " ".join(lines_of(os.path.join(r, "sources-after.txt")) or []).strip()
    for name in ("message.txt", "sources.txt"):
        if not "".join(lines_of(os.path.join(r, name)) or []).strip():
            found.append(Item("stop", "the commit text is missing a part", f"{name} is missing or empty",
                              transient=name == "sources.txt" and after_unread))
    before, after = ctx["before"], ctx["after"]
    if after is None:
        found.append(Item("stop", "the new ARAMKit digest is missing or doesn't parse", "after/sources/aramkit.json"))
    elif before is not None:
        was, now = len(before.get("strong") or {}), len(after.get("strong") or {})
        if now < was and after.get("data_path") != before.get("data_path"):
            found.append(Item("judge", "ARAMKit's new set has strong pairs for fewer champions",
                              f"{now}, down from {was} ({before.get('data_path')} -> {after.get('data_path')})",
                              key=f"aramkit-set {after.get('data_path')}", part="list"))
    same = lines_of(os.path.join(r, "same-as-before.txt"))
    same = " ".join(same).strip() if same is not None else None
    if same not in ("same", "changed"):
        found.append(Item("stop", "same-as-before.txt says neither same nor changed", (same or "missing")[:60]))
    return same


def check_pack(r, found):
    """The tiers-only pass, after a pack verdict: data/ as it will be published (the published list with the new
    pack) through the guards, the summary, coverage and the tests again. Only what holds the tiers counts: the
    published list's own rows (guard 14 against main's styles.edits.json, for one) are live already. The summary
    checks the list against the pack (cards are Mayhem augments, linked and split cards) and coverage counts a card
    as offered where it has tier data, so the new pack alone can fail the live list: their stops hold both."""
    if not os.path.exists(os.path.join(r, "pack-guards.exit")):
        return
    for stem, called, rows, wants in CHECKS:
        if stem not in PACK_CHECKS:
            continue
        stem, called = f"pack-{stem}", f"{called} on the tiers-only data"
        lines = lines_of(os.path.join(r, f"{stem}.txt"))
        code, why = exit_of(r, stem)
        if lines is None:
            found.append(Item("stop", f"{called} didn't run", f"{stem}.txt is missing"))
            continue
        items = []
        if rows:
            sort_lines(f"{stem}.txt", rows, lines, {}, items,
                       guard_row_part if stem == "pack-guards" else lambda row, line: "both")
        if code is None:
            found.append(Item("stop", f"{called} didn't run", why))
        elif code and (stem != "pack-guards" or guards_exit_part(code, lines, items) == "both"):
            found.append(Item("stop", f"{called} exited {code}"))
            if stem == "pack-tests":
                found.extend(failed_tests(lines, "pack-tests.txt"))
        required(called, wants, lines, found)
        found.extend(it for it in items if it.kind in ("stop", "judge") and it.part == "both")
    got = lines_of(os.path.join(r, "pack-same-after-tests.txt"))
    if got is None or [x.strip() for x in got] != ["same"]:
        found.append(Item("stop", "data/ changed during the tests on the tiers-only data",
                          f"pack-same-after-tests.txt says {' '.join(got or ['nothing'])[:60]}"))


def header(r, ctx, found):
    out = []
    src = [x.strip() for x in lines_of(os.path.join(r, "sources.txt")) or [] if x.strip()][:3]
    if src:
        out.append("Sources: " + src[0])
        out += src[1:]
    a, b = ctx["after"] or {}, ctx["before"] or {}
    if a:
        was = ", ".join(f"{w}{b.get(k)}" for k, w in (("data_path", ""), ("rule", "rule "))
                        if b and a.get(k) != b.get(k))
        out.append(f"ARAMKit set: {a.get('data_path')}, rule {a.get('rule')}" + (f" (was {was})" if was else ""))
    out += [it.line for it in found if it.kind == "head" and it.line not in out]
    return out


def cut(lines, budget, size, indent):
    """As many lines as fit the budget, then one saying how many more there were."""
    out, used = [], 0
    for i, x in enumerate(lines):
        if used + size(x) + 1 > budget - 40:
            return out + [f"{indent}… and {len(lines) - i} more"]
        out.append(x)
        used += size(x) + 1
    return out


def fit(fixed, sections, limit, size):
    """`fixed` lines kept whole; each section (title, lines) cut in its turn to what is left."""
    budget = limit - sum(size(x) + 1 for x in fixed) - sum(size(t) + 2 for t, _ in sections)
    out = []
    for title, lines in sections:
        kept = cut(lines, budget, size, "  ")
        budget -= sum(size(x) + 1 for x in kept)
        out.append((title, kept))
    return out


def body_text(r, ctx, found, why, verdict):
    """The commit message: message.txt's subject and versions, the header, then the notes and the listed lines. A
    tiers-only commit has its own subject, the sources and why: the rest is the list's, which isn't published."""
    msg = [defuse(x.rstrip()) for x in lines_of(os.path.join(r, "message.txt")) or []][:5]
    # The commit text names its sources and links to none (GitHub would make a URL a link).
    head = [re.sub(r" \(https?://[^\s()]+\)", "", x) for x in header(r, ctx, found)]
    if verdict == "pack":
        subject = (msg or ["Data: refresh"])[0].replace("Data: refresh for", "Data: tiers for", 1)
        top = [subject, ""] + [defuse(x) for x in head if x.startswith("Sources: ")][:1]
    else:
        top = (msg or ["Data: refresh"]) + [""] + [defuse(x) for x in head]
    if why:
        top.append(f"Built because: {defuse(why)}")
    if verdict == "pack":
        return "\n".join(top) + ("\n\nOnly the tiers: a check stopped the play styles, which stay as they were (the "
                                 "data-build issue says why).\n")
    notes, listed = (grouped([it for it in found if it.kind == k]) for k in ("notice", "list"))
    size = lambda x: len(x.encode())
    parts = fit(top, [("Notes:", notes), ("Listed:", listed)], BODY_BYTES, size)
    text = "\n".join(top)
    for title, lines in parts:
        if lines:
            text += f"\n\n{title}\n" + "\n".join(lines)
    return text + "\n"


def fenced(title, intro, sections, tail):
    """Markdown: a title, a line of ours, then every quoted line inside one text fence."""
    size = len
    fixed = [title, "", intro, "", "```text", "```"] + tail
    out = [title, "", intro, "", "```text"]
    for name, lines in fit(fixed, sections, REPORT_CHARS - 200, size):
        if lines:
            out += [name] + lines + [""]
    return "\n".join(out + tail + ["```", ""])


def grouped(items):
    """Each finding's line under its reason, a reason once, with the key that would accept it."""
    by = {}
    for it in items:
        by.setdefault(it.why, []).append(it)
    out = []
    for why, its in by.items():
        out.append(defuse(why) + (":" if any(it.line for it in its) else ""))
        for it in its:
            out += ["  " + defuse(it.line)] if it.line else []
            out += ["    accept with: " + defuse(it.key)] if it.key is not None else []
    return out


def report_text(verdict, found, r, why):
    stops, notes, listed = (grouped([it for it in found if it.kind == k]) for k in ("stop", "notice", "list"))
    src = [defuse(x.strip()) for x in lines_of(os.path.join(r, "sources.txt")) or [] if x.strip()][:3]
    if not src:
        src = [defuse(" ".join(lines_of(os.path.join(r, "sources-before.txt")) or []).strip())]
    tail = ["Sources: " + (src[0] or "(unread)")] + src[1:] + [f"Why it built: {defuse(why or '(not given)')}"]
    intro = {"stop": "A check stopped the publish. Each reason is quoted below; one with an accept key stops no "
                     "more once a reviewed commit adds that key to scripts/data-accepted.txt. The keys shown are "
                     "defused: paste them from accept-keys.txt, which holds them exactly.",
             "pack": "The play styles stopped, so only the tiers publish. Each reason is quoted below; one with an "
                     "accept key stops no more once a reviewed commit adds that key to scripts/data-accepted.txt. "
                     "The keys shown are defused: paste them from accept-keys.txt, which holds them exactly.",
             "publish": "Every check passed. The commit lists what is below.",
             "unchanged": "The build changed nothing in data/, so there is nothing to publish."}[verdict]
    # On pack the notes and listed lines are the play styles' build, which this run doesn't publish.
    held = " (the play styles' build, not published)" if verdict == "pack" else ""
    return fenced(f"### Data build: {verdict}", intro,
                  [("Why it stopped", stops), ("Notes" + held, notes), ("Listed" + held, listed)], tail)


def notice_text(found):
    notes = grouped([it for it in found if it.kind == "notice"])
    return fenced("### Data build notes", "The data is right, but these want a look: a later app release, a hand "
                  "change, or a source that is missing a file.", [("Notes", notes)], [])


def verdict_of(found, pack_changed, same):
    """stop when a stop holds both parts; pack when every stop is the list's and the pack changed (the tiers
    publish alone); stop when the pack is the same; with no stop, publish or unchanged."""
    stops = [it for it in found if it.kind == "stop"]
    both = [it for it in stops if it.part == "both"]
    if both:
        return "stop"
    if stops:
        return "pack" if pack_changed else "stop"
    return "unchanged" if same == "same" else "publish"


def classify(r, accepted_file):
    if not os.path.isdir(r):
        raise SystemExit(2)
    acc = accepted(accepted_file)
    ctx = {"before": digest_at(r, "before"), "after": digest_at(r, "after")}
    path = (ctx["after"] or {}).get("data_path")
    ctx.update(data_path=path if isinstance(path, str) and PATTERNS["data_path"].fullmatch(path) else None,
               rule=(ctx["after"] or {}).get("rule"))
    found = []
    code = check_build(r, ctx, found)
    check_sources(r, found)
    same = check_after(r, ctx, found) if code == 0 else None
    check_pack(r, found)
    for it in found:
        if it.kind == "judge":
            it.kind = "accepted" if it.key in acc else "stop"
    why = " ".join(lines_of(os.path.join(r, "why.txt")) or []).strip()
    pack_changed = " ".join(lines_of(os.path.join(r, "pack-same.txt")) or []).strip() == "changed"
    # The commit text depends on the verdict, and a commit text the scan refuses stops both parts.
    body = body_text(r, ctx, found, why, verdict_of(found, pack_changed, same))
    bad = [i for i, x in enumerate(body.splitlines(), 1) if carries(x)]
    if bad:
        found.append(Item("stop", "the commit text would carry a local path or a word the repo's commit scan "
                                  "refuses", f"body.txt line {bad[0]}"))
    stops = [it for it in found if it.kind == "stop"]
    verdict = verdict_of(found, pack_changed, same)
    transient = verdict in ("stop", "pack") and all(it.transient for it in stops)
    keys = list(dict.fromkeys(it.key for it in stops if it.key is not None))
    notice = verdict == "publish" and any(it.kind == "notice" for it in found)
    out = {"verdict.txt": verdict + "\n", "transient.txt": f"{str(transient).lower()}\n",
           "reasons.txt": "".join(x + "\n" for x in sorted({norm(it.text()) for it in stops})),
           "accept-keys.txt": "".join(k + "\n" for k in keys), "body.txt": body,
           "report.md": report_text(verdict, found, r, why)}
    if notice:
        out["notice.md"] = notice_text(found)
    elif os.path.exists(os.path.join(r, "notice.md")):
        os.remove(os.path.join(r, "notice.md"))
    for name, text in out.items():
        with open(os.path.join(r, name), "w", encoding="utf-8") as h:
            h.write(text)
    print(f"verdict={verdict}\ntransient={str(transient).lower()}\nnotice={str(notice).lower()}")
    return 1 if verdict == "stop" else 0


def notes(folder):
    """The old-loader legs' notes: which old Augur releases drop which cards of the new list."""
    note = re.compile(r"OLD-LOADER NOTE \([^)]*\): the built-in pack drops \d+ cards: (.*)")
    legs = []
    for path in sorted(glob.glob(os.path.join(folder, "ol-*.txt"))):
        i = path[len(os.path.join(folder, "ol-")):-len(".txt")]
        leg = ((lines_of(path) or [""])[0].split() or [""])[0]
        got = [m[1] for x in lines_of(os.path.join(folder, f"notes-{i}.txt")) or [] if (m := note.fullmatch(x.strip()))]
        v = re.fullmatch(r"v([0-9]+)\.([0-9]+)\.([0-9]+)", leg)
        legs.append((tuple(int(x) for x in v.groups()) if v else None, leg, got))
    names = {n for _, _, got in legs for x in got for n in x.split(", ") if n.strip()}
    if not names:
        return ""
    tags = sorted((v, leg, got) for v, leg, got in legs if v)
    newest = max((v for v, _, got in tags if got), default=None)
    first = next((leg for v, leg, _ in tags if newest is None or v > newest), None)
    line = f"Augur before {first or 'this release'} drops {len(names)} cards: {', '.join(sorted(names))}"
    return "\n" + fenced("### Old Augur releases", "An old Augur shows the new list without these cards.",
                         [("Notes", ["- " + defuse(line)])], [])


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
    d.add_argument("--inputs", required=True)
    d.add_argument("--pack-age-days", type=int, default=0)
    d.add_argument("--list-pack", default="")
    k = sub.add_parser("key")
    k.add_argument("--sources", required=True)
    k.add_argument("--tree", required=True)
    i = sub.add_parser("inputs")
    i.add_argument("--repo", default=".")
    i.add_argument("--write", default="")
    i.add_argument("--pack", default="")
    sub.add_parser("tree").add_argument("--repo", default=".")
    t = sub.add_parser("tags")
    t.add_argument("--git-tags", required=True)
    t.add_argument("--base", required=True)
    c = sub.add_parser("classify")
    c.add_argument("report_dir")
    c.add_argument("accepted_file")
    n = sub.add_parser("notes")
    n.add_argument("folder")
    a = ap.parse_args(argv)
    if a.cmd == "classify":
        try:
            return classify(a.report_dir, a.accepted_file)
        except Exception as e:  # anything unforeseen: the workflow maps exit 2 to a stop
            print(f"classify: {type(e).__name__}: {e}", file=sys.stderr)
            return 2
    if a.cmd == "notes":
        print(notes(a.folder), end="")
        return 0
    if a.cmd == "decide":
        if not HEX64.fullmatch(a.inputs):
            print("decide: --inputs is not 64 lowercase hex", file=sys.stderr)
            return 2
        show(decide(a.indexes, a.data, rule_from(a.rule_file), a.age_days, a.tree, a.stopped_key, a.force,
                    a.inputs, a.pack_age_days, a.list_pack))
    elif a.cmd == "inputs":
        h = inputs(a.repo)
        record = {"inputs": h}
        if a.pack:
            pack = read(a.pack)
            if list_have(pack, None)[0] is None:
                print("inputs: --pack has no readable patch and aramhex_seq", file=sys.stderr)
                return 2
            record.update(patch=pack["patch"], aramhex_seq=pack["aramhex_seq"])
        if a.write:
            with open(a.write, "w", encoding="utf-8") as f:
                f.write(json.dumps(record) + "\n")
        else:
            print(h)
    elif a.cmd == "tree":
        print(tree_key(a.repo))
    elif a.cmd == "key":
        print(stop_key(a.sources, a.tree))
    else:
        print(json.dumps(tags(a.git_tags, a.base), separators=(",", ":")))
    return 0


if __name__ == "__main__":
    sys.exit(main())

