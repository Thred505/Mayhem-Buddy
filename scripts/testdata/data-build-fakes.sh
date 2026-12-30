#!/usr/bin/env bash
# The fakes the data build suites share: cargo, the augur-data build, its fit lines and an indexes script,
# written into <dir>. Sourced by data-build-and-check-test.sh and data-preview-test.sh; no network.
#   data_build_fakes <dir> <fixture-dir>
# The fake cargo logs each call to FAKE_LOG. On build: FAKE_MARKER (touched first), FAKE_CARGO_HOLD (waits
# up to 30 s for that file), FAKE_COMPILE_FAIL, FAKE_PLACE_BIN (the fake build copied to
# $CARGO_TARGET_DIR/release/augur-data). On the coverage test it also logs "cover <sha256 of the styles.json it
# read>"; FAKE_COVER_FAIL_SECOND (the second coverage run prints an overlap and fails), FAKE_COVER_WRITES_BEFORE
# (the first coverage run writes into COVER_BEFORE's styles.json). On the tests:
# FAKE_TESTS_FAIL_SECOND (the second --workspace run fails), FAKE_TOUCH, FAKE_TESTS_FAIL. The fake build:
# FAKE_BUILD_EXTRA (a line), FAKE_BUILD_MARKER, FAKE_BUILD_SLEEP, FAKE_REVIEW_FILE (target/card-text.md),
# FAKE_PUSH_PROBE with FAKE_PUSH_URL and FAKE_PUSH_OTHER (pushes tried with REAL_GIT), FAKE_URL_DUMP,
# FAKE_BUILD_EXIT, FAKE_BUILD_FAIL, FAKE_BUILD_SAME, FAKE_PACK (the pack's AramHex seq and version one up, and
# tags.auto.json rewritten compact).
data_build_fakes() {
  local fakes=$1 fix=$2
  mkdir -p "$fakes" || return 1
cat > "$fakes/cargo" << FAKE
#!/usr/bin/env bash
echo "\$*" >> "\$FAKE_LOG"
case \$1 in
build)
  [[ -z \${FAKE_MARKER:-} ]] || : > "\$FAKE_MARKER"
  if [[ -n \${FAKE_CARGO_HOLD:-} ]]; then
    for ((i = 0; i < 300; i++)); do [[ -e \$FAKE_CARGO_HOLD ]] && break; sleep 0.1; done
  fi
  if [[ -n \${FAKE_COMPILE_FAIL:-} ]]; then echo "error: could not compile"; exit 101; fi
  echo "   Compiling augur-data v0.0.0"
  echo "warning: something"
  # FAKE_PLACE_BIN: the fake build goes where the script finds it without AUGUR_DATA_BIN.
  if [[ -n \${FAKE_PLACE_BIN:-} ]]; then
    mkdir -p "\$CARGO_TARGET_DIR/release" && cp "$fakes/augur-data" "\$CARGO_TARGET_DIR/release/augur-data"
  fi
  ;;
test)
  if [[ \$* == *"--test coverage"* ]]; then
    # The list this run read, so a case can tell which data/ each coverage run saw.
    echo "cover \$(sha256sum < "\$COVER_DATA/styles.json" | cut -c1-64)" >> "\$FAKE_LOG"
    cp "$fix/coverage.txt" "\$COVER_OUT"
    n=\$(grep -c -- '--test coverage' "\$FAKE_LOG")
    if [[ -n \${FAKE_COVER_WRITES_BEFORE:-} && \$n == 1 ]]; then echo >> "\$COVER_BEFORE/styles.json"; fi
    if [[ -n \${FAKE_COVER_FAIL_SECOND:-} && \$n -ge 2 ]]; then echo "  OVERLAP Ashe: a ~ b" >> "\$COVER_OUT"; exit 101; fi
  elif [[ \$* == *"--workspace"* || \$* == *"-p augur-core"* || \$* == *"-p augur-data"* ]]; then
    n=\$(grep -c -- '--workspace' "\$FAKE_LOG")
    if [[ -n \${FAKE_TESTS_FAIL_SECOND:-} && \$n -ge 2 ]]; then echo "test result: FAILED. 0 passed; 1 failed"; exit 101; fi
    [[ -n \${FAKE_TOUCH:-} ]] && echo >> data/styles.json
    if [[ -n \${FAKE_TESTS_FAIL:-} ]]; then echo "test result: FAILED. 0 passed; 1 failed"; exit 101; fi
    echo "test result: ok. 1 passed"
  fi
  ;;
*) exit 1 ;;
esac
FAKE
# The build's line for each auto it renamed to fit a card's note, read from the list in <data-dir>: the
# renamed autos with no other auto of the champion's under the plain "<first card> chain" (what the
# rename check calls lone). The fixture's build.txt names only its own build's renames, so the fake
# build adds these: the rename check then reads any tree's list as a real build of it would print.
cat > "$fakes/fit-lines.py" << 'PY'
import json, sys
from collections import Counter

d = sys.argv[1]
styles = json.load(open(f"{d}/styles.json", encoding="utf-8"))["styles"]
names = {a["id"]: a["name"] for a in json.load(open(f"{d}/starter.json", encoding="utf-8"))["augments"]}
autos = [s for s in styles if s.get("source") == "auto"]
plain = lambda s: f"{names[s['core'][0]]} chain"
shared = Counter((s["champions"][0], plain(s)) for s in autos)
for s in autos:
    if s["name"] != plain(s) and shared[(s["champions"][0], plain(s))] < 2:
        print(f"  {s['id']}: \"{plain(s)}\" doesn't fit a card's note; named \"{s['name']}\"")
PY
# The fake build prints the fixture and the fit lines for the list it builds on, and changes data/ as
# the real one does: the list one version up, each hand style's play as its edits write it, the icons
# stamped with the version. It writes the list compact, smaller than the real build's, so the size
# cases live in data-guards-test.sh.
cat > "$fakes/augur-data" << FAKE
#!/usr/bin/env bash
cat "$fix/build.txt"
python3 -I "$fakes/fit-lines.py" data
[[ -n \${FAKE_BUILD_EXTRA:-} ]] && echo "\$FAKE_BUILD_EXTRA"
[[ -z \${FAKE_BUILD_MARKER:-} ]] || : > "\$FAKE_BUILD_MARKER"
[[ -z \${FAKE_BUILD_SLEEP:-} ]] || sleep "\$FAKE_BUILD_SLEEP"
if [[ -n \${FAKE_REVIEW_FILE:-} ]]; then mkdir -p target && echo "card text" > target/card-text.md; fi
# FAKE_PUSH_PROBE: try a push to origin from inside the caller's environment; its exit code goes there and its
# output to <that>.out. With it, FAKE_PUSH_URL: a push to that URL too (.url, .url.out); FAKE_PUSH_OTHER: a push
# from that other repo to its own origin (.other, .other.out). FAKE_URL_DUMP: the URL rules git sees, written there.
if [[ -n \${FAKE_PUSH_PROBE:-} ]]; then
  "\${REAL_GIT:-git}" push -q origin HEAD:refs/heads/probe > "\$FAKE_PUSH_PROBE.out" 2>&1
  echo \$? > "\$FAKE_PUSH_PROBE"
  if [[ -n \${FAKE_PUSH_URL:-} ]]; then
    "\${REAL_GIT:-git}" push -q "\$FAKE_PUSH_URL" HEAD:refs/heads/probe > "\$FAKE_PUSH_PROBE.url.out" 2>&1
    echo \$? > "\$FAKE_PUSH_PROBE.url"
  fi
  if [[ -n \${FAKE_PUSH_OTHER:-} ]]; then
    "\${REAL_GIT:-git}" -C "\$FAKE_PUSH_OTHER" push -q origin HEAD:refs/heads/probe > "\$FAKE_PUSH_PROBE.other.out" 2>&1
    echo \$? > "\$FAKE_PUSH_PROBE.other"
  fi
fi
[[ -z \${FAKE_URL_DUMP:-} ]] || "\${REAL_GIT:-git}" config --get-regexp '^url\\.' > "\$FAKE_URL_DUMP"
[[ -z \${FAKE_BUILD_EXIT:-} ]] || exit "\$FAKE_BUILD_EXIT"
if [[ -n \${FAKE_BUILD_FAIL:-} ]]; then echo "error: the build failed"; exit 1; fi
[[ -n \${FAKE_BUILD_SAME:-} ]] && exit 0
python3 -I - << 'PY'
import json, struct
s = json.load(open("data/styles.json", encoding="utf-8"))
plays = {h["id"]: h.get("play") for h in json.load(open("data/styles.edits.json", encoding="utf-8")).get("styles", [])}
for style in s["styles"]:
    if plays.get(style["id"]) is not None:
        style["play"] = plays[style["id"]]
v = s["version"] = s["version"] + 1
open("data/styles.json", "w", encoding="utf-8").write(json.dumps(s, ensure_ascii=False, separators=(",", ":")))
b = bytearray(open("data/icons.bin", "rb").read())
b[4:12] = struct.pack("<Q", v)
open("data/icons.bin", "wb").write(b)
import os
if os.environ.get("FAKE_PACK"):
    p = json.load(open("data/starter.json", encoding="utf-8"))
    p["aramhex_seq"] += 1
    p["version"] = p.get("version", 0) + 1
    open("data/starter.json", "w", encoding="utf-8").write(json.dumps(p, indent=2) + "\n")
    # The same tags in other bytes, so a run shows whether tags.auto.json reaches the published copy.
    t = json.load(open("data/tags.auto.json", encoding="utf-8"))
    open("data/tags.auto.json", "w", encoding="utf-8").write(json.dumps(t, ensure_ascii=False, separators=(",", ":")))
PY
FAKE
cat > "$fakes/indexes.sh" << FAKE
#!/usr/bin/env bash
n=\$(cat "\$FAKE_COUNT" 2> /dev/null || echo 0)
echo \$((n + 1)) > "\$FAKE_COUNT"
if [[ -n \${FAKE_MOVE:-} && \$n -ge 1 ]]; then echo "dd 16.24.2 | moved"; else cat "$fix/sources-before.txt"; fi
FAKE
  chmod +x "$fakes"/*
}
