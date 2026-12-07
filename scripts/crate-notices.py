#!/usr/bin/env python3
"""Writes RUST-CRATES.md: the licences and copyright notices of the Rust crates inside augur.exe (the
launcher) and augur-app.exe (the app).

Run from the repository root:

    python3 -I scripts/crate-notices.py            rewrite RUST-CRATES.md
    python3 -I scripts/crate-notices.py --check    exit 1 if RUST-CRATES.md is out of date

The crate list comes from `cargo metadata` for the Windows target: everything the augur and
augur-launcher packages reach through normal and build dependencies, without the workspace's own crates. Each crate's licence files are
read from its sources in the cargo registry (so run `cargo fetch` first on a fresh machine). The
output holds no paths from this machine.

Standard library only.
"""

import json
import os
import re
import subprocess
import sys
from collections import Counter

TARGET = "x86_64-pc-windows-gnu"
# The packages whose exes ship: the app and the launcher.
ROOT_PACKAGES = ("augur", "augur-launcher")
OUTPUT = "RUST-CRATES.md"

# Files that carry licence text or notices, in a crate's top-level directory.
FILE_RE = re.compile(r"^(licen[sc]e|copying|notice)|^license-", re.IGNORECASE)

# What a licence file's name says it is: the part after "LICENSE-" (without .md / .txt), lowercased.
NAME_TOKENS = {
    "mit": "MIT",
    "apache": "Apache-2.0",
    "apache-2.0": "Apache-2.0",
    "isc": "ISC",
    "zlib": "Zlib",
    "bsd": "BSD",
    "0bsd": "0BSD",
    "unicode": "Unicode-3.0",
    "gplv2": "GPL-2.0-only",
}

# Phrases that identify a licence text; the first licence listed whose phrases all appear wins.
MARKERS = {
    "OFL-1.1": ["sil open font license"],
    "Ubuntu-font-1.0": ["ubuntu font licence"],
    "CDLA-Permissive-2.0": ["community data license agreement"],
    "Unicode-3.0": ["unicode license v3"],
    "Apache-2.0": ["apache license", "version 2.0, january 2004"],
    "Zlib": ["this software is provided 'as-is'", "altered source versions must be plainly marked"],
    "ISC": ["permission to use, copy, modify, and/or distribute"],
    "BSD-3-Clause": ["redistribution and use in source and binary forms", "neither the name"],
    "BSD-2-Clause": ["redistribution and use in source and binary forms"],
    "MIT": ["permission is hereby granted, free of charge"],
}

# Licences whose text is generic: the copyright line in the source file is swapped for one that
# points at the per-crate notices, so the notices plus the text make the whole notice.
GENERIC_COPYRIGHT = {"MIT", "ISC", "Zlib", "BSD-2-Clause", "BSD-3-Clause"}
GENERIC_LINE = "Copyright (c) the copyright holders listed under \"Copyright notices\" above"

# Some crates ship a licence text in a subdirectory only. Used when no top-level file has it.
TEXT_FALLBACKS = {
    "OFL-1.1": ["fonts/OFL.txt"],
    "Ubuntu-font-1.0": ["fonts/UFL.txt"],
}

# A copyright line has "copyright" with a year, (c) or the copyright sign next to it, which leaves
# out the licence texts' own talk of "the copyright owner" and "the above copyright notice".
COPYRIGHT_RE = re.compile(
    r"copyright\W{0,3}(\(c\)|©)|copyright\b[^\n]{0,40}\b(19|20)\d\d\b|(\(c\)|©)\s*(19|20)\d\d",
    re.IGNORECASE,
)


def fail(message):
    sys.exit("crate-notices: " + message)


# ---------------------------------------------------------------- licence expressions


def parse_expression(text):
    """Returns a tree: ("id", name), ("and", [..]) or ("or", [..]). A "/" counts as OR."""
    tokens = re.findall(r"\(|\)|[^\s()]+", text.replace("/", " OR "))
    pos = 0

    def peek():
        return tokens[pos] if pos < len(tokens) else None

    def take():
        nonlocal pos
        pos += 1
        return tokens[pos - 1]

    def parse_or():
        parts = [parse_and()]
        while peek() is not None and peek().upper() == "OR":
            take()
            parts.append(parse_and())
        return parts[0] if len(parts) == 1 else ("or", parts)

    def parse_and():
        parts = [parse_atom()]
        while peek() is not None and peek().upper() == "AND":
            take()
            parts.append(parse_atom())
        return parts[0] if len(parts) == 1 else ("and", parts)

    def parse_atom():
        token = take()
        if token == "(":
            node = parse_or()
            if peek() != ")":
                fail("unbalanced parentheses in licence expression: " + text)
            take()
            return node
        name = token
        if peek() is not None and peek().upper() == "WITH":
            take()
            name += " WITH " + take()
        return ("id", name)

    tree = parse_or()
    if pos != len(tokens):
        fail("cannot read licence expression: " + text)
    return tree


def licences_used(node):
    """The licences to comply with: for OR, MIT, then Apache-2.0, then the first one listed."""
    kind, body = node
    if kind == "id":
        return [body]
    if kind == "and":
        used = []
        for child in body:
            for name in licences_used(child):
                if name not in used:
                    used.append(name)
        return used
    options = [licences_used(child) for child in body]
    for wanted in (["MIT"], ["Apache-2.0"]):
        if wanted in options:
            return wanted
    return options[0]


def licences_offered(node):
    kind, body = node
    if kind == "id":
        return {body}
    found = set()
    for child in body:
        found |= licences_offered(child)
    return found


# ---------------------------------------------------------------- the crate list


def load_crates(root_dir):
    result = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--filter-platform", TARGET, "--locked"],
        cwd=root_dir,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    if result.returncode != 0:
        fail("cargo metadata failed:\n" + result.stderr)
    meta = json.loads(result.stdout)
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    workspace = set(meta["workspace_members"])
    roots = [p["id"] for p in meta["packages"] if p["name"] in ROOT_PACKAGES and p["id"] in workspace]
    if len(roots) != len(ROOT_PACKAGES):
        fail("cannot find the packages %s" % ", ".join(ROOT_PACKAGES))

    seen = set()
    stack = list(roots)
    while stack:
        package_id = stack.pop()
        if package_id in seen:
            continue
        seen.add(package_id)
        for dep in nodes[package_id]["deps"]:
            if any(kind["kind"] in (None, "build") for kind in dep["dep_kinds"]):
                stack.append(dep["pkg"])

    crates = []
    for package_id in seen - workspace:
        package = packages[package_id]
        if not package.get("license"):
            fail("%s %s declares no licence" % (package["name"], package["version"]))
        crates.append(
            {
                "name": package["name"],
                "version": package["version"],
                "expression": package["license"],
                "authors": package.get("authors") or [],
                "dir": os.path.dirname(package["manifest_path"]),
            }
        )
    crates.sort(key=lambda c: (c["name"], c["version"]))
    return crates


# ---------------------------------------------------------------- reading licence files


def read_text(path):
    with open(path, "rb") as handle:
        data = handle.read()
    try:
        text = data.decode("utf-8-sig")
    except UnicodeDecodeError:
        fail("%s is not UTF-8" % os.path.basename(path))
    lines = [line.rstrip() for line in text.replace("\r\n", "\n").replace("\r", "\n").split("\n")]
    while lines and not lines[-1]:
        lines.pop()
    while lines and not lines[0]:
        lines.pop(0)
    return "\n".join(lines)


def sniff(text):
    """Which licence a text is, by its phrases."""
    low = " ".join(text.lower().split())
    for name, phrases in MARKERS.items():
        if all(phrase in low for phrase in phrases):
            return name
    return None


def classify(filename, text):
    """The licence a file holds, or None for notices and unusual files."""
    stem = re.sub(r"\.(md|txt)$", "", filename, flags=re.IGNORECASE).lower()
    if stem.startswith("notice"):
        return None
    if stem.startswith("license-") or stem.startswith("licence-"):
        token = stem.split("-", 1)[1]
        if token in NAME_TOKENS:
            return NAME_TOKENS[token]
        return None
    if stem in ("license", "licence", "copying"):
        return sniff(text)
    return None


def collect_files(crate):
    files = []
    for name in sorted(os.listdir(crate["dir"])):
        path = os.path.join(crate["dir"], name)
        if os.path.isfile(path) and FILE_RE.search(name):
            text = read_text(path)
            files.append(
                {
                    "name": name,
                    "text": text,
                    "licence": classify(name, text),
                    "notice": re.sub(r"\.(md|txt)$", "", name, flags=re.IGNORECASE).lower().startswith("notice"),
                }
            )
    return files


def same_licence(file_licence, used, offered):
    """True when a file's licence is one the crate is offered under but isn't the one used."""
    if file_licence is None:
        return False
    if file_licence in used:
        return False
    if file_licence == "BSD":
        return not any(name.startswith("BSD") for name in used) and any(
            name.startswith("BSD") for name in offered
        )
    return file_licence in offered


def copyright_lines(text):
    found = []
    for raw in text.split("\n"):
        line = " ".join(raw.split())
        line = re.sub(r"^[*>#/\-\s]+", "", line).strip()
        if COPYRIGHT_RE.search(line) and line not in found:
            found.append(line)
    return found


def fence(text):
    longest = max([len(run) for run in re.findall(r"`+", text)] + [2])
    ticks = "`" * (longest + 1)
    return ticks + "text\n" + text + "\n" + ticks


def strip_email(author):
    return " ".join(re.sub(r"<[^>]*>", "", author).split())


# ---------------------------------------------------------------- the document


def build(root_dir):
    crates = load_crates(root_dir)
    entries = []
    for crate in crates:
        tree = parse_expression(crate["expression"])
        used = licences_used(tree)
        offered = licences_offered(tree)
        files = collect_files(crate)
        entries.append({"crate": crate, "used": used, "offered": offered, "files": files, "tree": tree})

    # Licences used, with counts.
    counts = Counter()
    for entry in entries:
        for name in entry["used"]:
            counts[name] += 1

    # The text of each licence used, from a crate that ships it.
    texts = {}
    for name in sorted(counts):
        candidates = []
        for entry in entries:
            if name not in entry["used"]:
                continue
            for file in entry["files"]:
                if file["licence"] == name and not file["notice"]:
                    candidates.append((entry["crate"]["name"], entry["crate"]["version"], file["text"]))
        if not candidates:
            for entry in entries:
                if name not in entry["used"]:
                    continue
                for relative in TEXT_FALLBACKS.get(name, []):
                    path = os.path.join(entry["crate"]["dir"], *relative.split("/"))
                    if os.path.isfile(path):
                        candidates.append((entry["crate"]["name"], entry["crate"]["version"], read_text(path)))
        candidates = [c for c in candidates if sniff(c[2]) == name or name not in MARKERS]
        if not candidates:
            fail("no crate ships the text of %s (used by %d crates)" % (name, counts[name]))
        if name in GENERIC_COPYRIGHT:
            texts[name] = generic_text(name, candidates)
        else:
            candidates.sort(key=lambda c: (c[0], c[1]))
            texts[name] = candidates[0][2]

    out = []
    out.append("# Rust crates in augur.exe and augur-app.exe")
    out.append("")
    out.append(
        "augur.exe (the launcher) and augur-app.exe (the app) include these Rust crates. Each is used "
        "under the licence named; the licence texts and each crate's copyright notices follow."
    )
    out.append("")
    out.append("Generated by `scripts/crate-notices.py`; don't edit it by hand.")
    out.append("")
    out.append("## Crates")
    out.append("")
    out.append("| Crate | Version | Licence used | Offered as |")
    out.append("| --- | --- | --- | --- |")
    for entry in entries:
        crate = entry["crate"]
        used = " and ".join(entry["used"])
        offered = crate["expression"] if crate["expression"] != used else ""
        out.append("| %s | %s | %s | %s |" % (crate["name"], crate["version"], used, offered))
    out.append("")
    out.append("## Copyright notices")
    out.append("")
    for entry in entries:
        crate = entry["crate"]
        out.append("### %s %s" % (crate["name"], crate["version"]))
        out.append("")
        used_files = [
            f for f in entry["files"] if not same_licence(f["licence"], entry["used"], entry["offered"])
        ]
        lines = []
        for file in used_files:
            for line in copyright_lines(file["text"]):
                if line not in lines:
                    lines.append(line)
        if not entry["files"]:
            out.append("The crate ships no licence file; its licence text is under \"Licence texts\" below.")
            out.append("")
        if lines:
            for line in lines:
                out.append("- " + line)
            out.append("")
        else:
            authors = [strip_email(a) for a in crate["authors"] if strip_email(a)]
            if authors:
                out.append("No copyright line in the crate's licence files. Authors named in its manifest: %s." % ", ".join(authors))
            else:
                out.append("No copyright line in the crate's licence files, and its manifest names no authors.")
            out.append("")
        for file in used_files:
            if file["notice"] or file["licence"] is None:
                out.append("`%s`:" % file["name"])
                out.append("")
                out.append(fence(file["text"]))
                out.append("")
    out.append("## Licence texts")
    out.append("")
    for name in sorted(texts):
        out.append("### %s" % name)
        out.append("")
        out.append("Used by %d %s." % (counts[name], "crate" if counts[name] == 1 else "crates"))
        out.append("")
        out.append(fence(texts[name]))
        out.append("")
    document = "\n".join(out).rstrip("\n") + "\n"

    # No machine paths in the output.
    forbidden = [".cargo/registry", "/home/", "/local/", root_dir]
    forbidden += [entry["crate"]["dir"] for entry in entries]
    for needle in forbidden:
        if needle and needle in document:
            fail("the output contains a machine path (%s)" % needle.split("/")[1:2])
    return document, entries, counts


def generic_text(name, candidates):
    """A text for a licence whose copyright line differs per crate: the most common wording, with
    its copyright lines replaced by one generic line."""
    cleaned = []
    for crate_name, crate_version, text in candidates:
        lines = text.split("\n")
        body = []
        placed = False
        for line in lines:
            if COPYRIGHT_RE.search(line):
                if not placed:
                    indent = line[: len(line) - len(line.lstrip())]
                    body.append(indent + GENERIC_LINE)
                    placed = True
                continue
            body.append(line)
        cleaned.append((crate_name, crate_version, "\n".join(body), placed))
    shape = Counter(" ".join(text.split()) for _, _, text, placed in cleaned if placed)
    if not shape:
        fail("no %s text has a copyright line to generalise" % name)
    best = max(shape.items(), key=lambda item: (item[1], item[0]))[0]
    for crate_name, crate_version, text, placed in sorted(cleaned):
        if placed and " ".join(text.split()) == best:
            return text
    fail("internal error picking the %s text" % name)


def main(argv):
    check = "--check" in argv
    unknown = [a for a in argv if a not in ("--check",)]
    if unknown:
        sys.exit("usage: python3 -I scripts/crate-notices.py [--check]")
    root_dir = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    document, entries, counts = build(root_dir)
    path = os.path.join(root_dir, OUTPUT)
    if check:
        try:
            with open(path, "rb") as handle:
                current = handle.read().decode("utf-8")
        except FileNotFoundError:
            current = None
        if current != document:
            sys.exit("%s is out of date; run: python3 -I scripts/crate-notices.py" % OUTPUT)
        print("%s is up to date (%d crates)" % (OUTPUT, len(entries)))
        return
    with open(path, "wb") as handle:
        handle.write(document.encode("utf-8"))
    print("wrote %s: %d crates" % (OUTPUT, len(entries)))
    for name, count in sorted(counts.items(), key=lambda item: (-item[1], item[0])):
        print("  %-22s %d" % (name, count))


if __name__ == "__main__":
    main(sys.argv[1:])
