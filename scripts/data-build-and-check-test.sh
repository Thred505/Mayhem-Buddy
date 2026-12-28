#!/usr/bin/env bash
# Tests for scripts/data-build-and-check.sh, on temp clones of this repo with a fake cargo, a fake
# augur-data and a fake indexes script first on the path. No network. Run: bash scripts/data-build-and-check-test.sh
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/.." && pwd)
fix="$here/testdata/data-action"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
passed=0
failed=0
ok() { passed=$((passed + 1)); }
not_ok() {
  failed=$((failed + 1))
  printf 'not ok: %s\n' "$1"
  [[ -n ${2:-} ]] && printf '%s\n' "$2" | head -30
}
# check <name> <command...>: ok when the command succeeds.
check() {
  local name=$1
  shift
  if "$@" > /dev/null 2>&1; then ok; else not_ok "$name"; fi
}

fakes="$tmp/fakes"
mkdir -p "$fakes"
cat > "$fakes/cargo" << FAKE
#!/usr/bin/env bash
echo "\$*" >> "\$FAKE_LOG"
case \$1 in
build)
  if [[ -n \${FAKE_COMPILE_FAIL:-} ]]; then echo "error: could not compile"; exit 101; fi
  echo "   Compiling augur-data v0.0.0"
  echo "warning: something"
  ;;
test)
  if [[ \$* == *"--test coverage"* ]]; then
    cp "$fix/coverage.txt" "\$COVER_OUT"
  elif [[ \$* == *"--workspace"* || \$* == *"-p augur-core"* || \$* == *"-p augur-data"* ]]; then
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
PY
FAKE
cat > "$fakes/indexes.sh" << FAKE
#!/usr/bin/env bash
n=\$(cat "\$FAKE_COUNT" 2> /dev/null || echo 0)
echo \$((n + 1)) > "\$FAKE_COUNT"
if [[ -n \${FAKE_MOVE:-} && \$n -ge 1 ]]; then echo "dd 16.24.2 | moved"; else cat "$fix/sources-before.txt"; fi
FAKE
chmod +x "$fakes"/*

# mk <name>: a clean clone with the scripts under test and the tree's data/ committed (in the Data build, that is
# the data the build just made). The script suites' runner is stubbed: CI runs the real one, and the build only has
# to run it after cargo's tests and pass its exit on. The guards' suite is stubbed too, so a tests line that still
# names it (an older build script) stays fast.
mk() {
  local d="$tmp/$1"
  mkdir -p "$d" && git clone -q "$repo" "$d/repo" || return 1
  cp "$here/data-build-and-check.sh" "$here/data-action.py" "$here/data-guards.sh" "$d/repo/scripts/" || return 1
  rm -rf "$d/repo/data" && cp -R "$repo/data" "$d/repo/data" || return 1
  printf '#!/usr/bin/env bash\necho "data-guards-test: stubbed"\n' > "$d/repo/scripts/data-guards-test.sh"
  cat > "$d/repo/scripts/script-tests.sh" << 'STUB'
#!/usr/bin/env bash
echo script-tests >> "$FAKE_LOG"
echo "script-tests: stubbed"
if [[ ${FAKE_SUITES_EXIT:-0} != 0 ]]; then echo "FAILED data-summary-test.py: exit 1"; fi
exit "${FAKE_SUITES_EXIT:-0}"
STUB
  (cd "$d/repo" && git add -A scripts data && git -c user.name=t -c user.email=t@example.com commit -qm scripts --allow-empty) || return 1
}
# run <name> [VAR=value...]: runs the script in the clone; out.txt has stdout, code.txt its exit code.
run() {
  local d="$tmp/$1"
  shift
  # -u first: env reads its options before the assignments, and "$@" may set DATA_TESTS again.
  (cd "$d/repo" && env -u DATA_TESTS PATH="$fakes:$PATH" AUGUR_DATA_BIN="$fakes/augur-data" FAKE_LOG="$d/cargo.log" \
    FAKE_COUNT="$d/count" DECIDE_WHY="a new patch" "$@" \
    bash scripts/data-build-and-check.sh "$d/report" "$fakes/indexes.sh" > "$d/out.txt" 2> "$d/err.txt"
  echo $? > "$d/code.txt")
}
# expect <name> <got> <want> [detail]: ok when they match.
expect() {
  if [[ $2 == "$3" ]]; then ok; else not_ok "$1 (got '$2', wanted '$3')" "${4:-}"; fi
}
code() { cat "$tmp/$1/code.txt"; }
verdict() { cat "$tmp/$1/report/verdict.txt" 2> /dev/null; }

# 1. A clean run publishes.
mk clean && run clean
expect "clean run exits 0" "$(code clean)" 0  "$(cat "$tmp/clean/err.txt")"
expect "clean run says publish" "$(verdict clean)" publish  "$(cat "$tmp/clean/report/report.md" 2> /dev/null)"
check "build.txt is the builder's own output only" bash -c "
  { cat '$fix/build.txt'; python3 -I '$fakes/fit-lines.py' '$tmp/clean/repo/data'; } | cmp - '$tmp/clean/report/build.txt'"
check "manifest lists every data file, after the build" bash -c "
  cd '$tmp/clean/repo' && find data -type f | sort | xargs sha256sum | cmp - '$tmp/clean/report/manifest.txt'"
check "the manifest was taken after the build" bash -c "cd '$tmp/clean/repo' && sha256sum -c --quiet '$tmp/clean/report/manifest.txt' && ! grep -q \$(git show HEAD:data/styles.json | sha256sum | cut -c1-64) '$tmp/clean/report/manifest.txt'"
check "data/ holds the new list, one version up" bash -c "cd '$tmp/clean/repo' &&
  [[ \$(jq .version data/styles.json) == \$((\$(git show HEAD:data/styles.json | jq .version) + 1)) ]]"
check "guards.txt has both the files and the paths rows" bash -c "grep -q '^PASS 6 JSON' '$tmp/clean/report/guards.txt' && grep -q '^PASS 5 only data/' '$tmp/clean/report/guards.txt'"
all_zero() {
  local f
  for f in build guards summary coverage uniq renames diff tests; do
    [[ -f $1/$f.exit && $(cat "$1/$f.exit") == 0 ]] || return 1
  done
}
check "the exit files are all there and 0" all_zero "$tmp/clean/report"
check "same-after-tests says same" bash -c "[[ \$(cat '$tmp/clean/report/same-after-tests.txt') == same ]]"
check "why.txt holds the reason" bash -c "[[ \$(cat '$tmp/clean/report/why.txt') == 'a new patch' ]]"
check "key.txt holds a key" bash -c "[[ \$(cat '$tmp/clean/report/key.txt') =~ ^[0-9a-f]{64}$ ]]"
check "sources.txt has the sources line and the AramMeta line" bash -c "[[ \$(wc -l < '$tmp/clean/report/sources.txt') == 2 ]]"
check "the cargo runs are locked and crate-scoped" bash -c "grep -q 'build --release --locked -p augur-data' '$tmp/clean/cargo.log' && grep -q 'test --locked -p augur-data --test coverage' '$tmp/clean/cargo.log' && grep -q 'test --locked --workspace' '$tmp/clean/cargo.log'"
check "the script suites run once, after cargo's tests" bash -c "
  [[ \$(grep -c '^script-tests\$' '$tmp/clean/cargo.log') == 1 ]] &&
  [[ \$(grep -n -e '^test --locked --workspace' -e '^script-tests\$' '$tmp/clean/cargo.log' | cut -d: -f2 | tr '\n' ' ') == 'test --locked --workspace script-tests ' ]]"

# 1b. DATA_TESTS=crates: the two crates' tests instead of the workspace's and the script suites.
mk crates && run crates DATA_TESTS=crates
expect "crates run exits 0" "$(code crates)" 0 "$(cat "$tmp/crates/err.txt")"
expect "crates run says publish" "$(verdict crates)" publish "$(cat "$tmp/crates/report/report.md" 2> /dev/null)"
check "crates: augur-core then augur-data, no workspace, no suites" bash -c "
  [[ \$(grep -e '^test --locked -p augur-core\$' -e '^test --locked -p augur-data\$' -e '--workspace' -e '^script-tests\$' \
    '$tmp/crates/cargo.log' | tr '\n' ' ') == 'test --locked -p augur-core test --locked -p augur-data ' ]]"

# 1c. Any other value stops before anything is fetched or built.
mk badtests && run badtests DATA_TESTS=workspace
expect "a bad DATA_TESTS exits 2" "$(code badtests)" 2
check "a bad DATA_TESTS says so" grep -q 'DATA_TESTS must be all or crates' "$tmp/badtests/err.txt"
check "a bad DATA_TESTS runs no cargo and writes no report" bash -c "[[ ! -s '$tmp/badtests/cargo.log' && ! -e '$tmp/badtests/report' ]]"

# 2. A dirty checkout is exit 2, with nothing built.
mk dirty && echo x >> "$tmp/dirty/repo/README.md" && run dirty
expect "dirty checkout exits 2" "$(code dirty)" 2
check "a dirty checkout built nothing" bash -c "[[ ! -e '$tmp/dirty/cargo.log' && ! -e '$tmp/dirty/report/build.txt' ]]"

# 2b. A relative report directory is exit 2, with nothing built.
mk rel && (cd "$tmp/rel/repo" && PATH="$fakes:$PATH" FAKE_LOG="$tmp/rel/cargo.log" bash scripts/data-build-and-check.sh report "$fakes/indexes.sh" > /dev/null 2>&1; echo $? > "$tmp/rel/code.txt")
expect "a relative report directory exits 2" "$(code rel)" 2
check "a relative report directory built nothing" bash -c "[[ ! -e '$tmp/rel/cargo.log' && ! -e '$tmp/rel/repo/report' ]]"

# 3. A compile error is exit 2.
mk compile && run compile FAKE_COMPILE_FAIL=1
expect "compile error exits 2" "$(code compile)" 2
check "the compile error is printed between markers" bash -c "grep -q 'could not compile' '$tmp/compile/out.txt' && grep -q '^::stop-commands::' '$tmp/compile/out.txt'"

# 4. A build that exits 1 stops, with no guards.
mk fail && run fail FAKE_BUILD_FAIL=1
expect "failed build still exits 0" "$(code fail)" 0
expect "failed build says stop" "$(verdict fail)" stop
check "a failed build has no guards.txt" bash -c "[[ ! -e '$tmp/fail/report/guards.txt' && ! -e '$tmp/fail/report/manifest.txt' ]]"
check "a failed build ran no tests" bash -c "! grep -q test '$tmp/fail/cargo.log'"

# 5. A source that moves during the build stops, as transient.
mk moved && run moved FAKE_MOVE=1
expect "a source that moved says stop" "$(verdict moved)" stop
check "a moved source is transient" bash -c "[[ \$(cat '$tmp/moved/report/transient.txt') == true ]]"

# 6. Tests that change data/ stop the run.
mk touch && run touch FAKE_TOUCH=1
expect "tests that touch data/ say stop" "$(verdict touch)" stop
check "the reason is data changed during the tests" grep -q 'data/ changed during the tests' "$tmp/touch/report/reasons.txt"

# 7. A workflow command in the build output is printed only between stop-commands markers.
mk cmd && run cmd 'FAKE_BUILD_EXTRA=::warning::x'
check "the command line is inside the markers" bash -c "
  awk '/^::stop-commands::/ {on=1; next} /^::[0-9a-f]+::\$/ {on=0; next} /^::warning::x\$/ {print on ? \"in\" : \"out\"}' '$tmp/cmd/out.txt' | sort -u | grep -qx in &&
  ! awk '/^::stop-commands::/ {on=1; next} /^::[0-9a-f]+::\$/ {on=0; next} /^::warning::x\$/ {print on ? \"in\" : \"out\"}' '$tmp/cmd/out.txt' | grep -qx out"
check "the markers pair up" bash -c "[[ \$(grep -c '^::stop-commands::' '$tmp/cmd/out.txt') == \$(grep -c '^::[0-9a-f]\{16\}::\$' '$tmp/cmd/out.txt') ]]"

# 8. A good build writes the record of what it was made from, before the manifest; a failed one doesn't.
want=$(cd "$tmp/clean/repo" && python3 -I scripts/data-action.py inputs)
expect "the build wrote the inputs record" "$(cat "$tmp/clean/repo/data/sources/inputs.json")" "{\"inputs\": \"$want\"}"
check "the manifest has the record as written" grep -qx "$(cd "$tmp/clean/repo" && sha256sum data/sources/inputs.json)" "$tmp/clean/report/manifest.txt"
check "a failed build leaves the record as committed" bash -c "cd '$tmp/fail/repo' && git diff --quiet -- data/sources/inputs.json"

# 9. A build that changes nothing: with the record already right it is unchanged; with an old record the
# record alone changes, and that publishes (the check would otherwise build again every day).
mk settled && (cd "$tmp/settled/repo" && python3 -I scripts/data-action.py inputs --write data/sources/inputs.json &&
  git add data && git -c user.name=t -c user.email=t@example.com commit -qm record --allow-empty)
run settled FAKE_BUILD_SAME=1
expect "nothing new, record right: same" "$(cat "$tmp/settled/report/same-as-before.txt")" same
expect "nothing new, record right: unchanged" "$(verdict settled)" unchanged "$(cat "$tmp/settled/report/report.md" 2> /dev/null)"
mk stale && (cd "$tmp/stale/repo" && printf '{"inputs": "%064d"}\n' 0 > data/sources/inputs.json &&
  git add data && git -c user.name=t -c user.email=t@example.com commit -qm "an old record")
run stale FAKE_BUILD_SAME=1
expect "nothing new, old record: changed" "$(cat "$tmp/stale/report/same-as-before.txt")" changed
expect "nothing new, old record: publish" "$(verdict stale)" publish "$(cat "$tmp/stale/report/report.md" 2> /dev/null)"
check "nothing new, old record: the message says so" grep -qx 'Only sources/inputs.json changed.' "$tmp/stale/report/message.txt"

# 10. No record in data/ (a deleted seed): the build's record is a file the old data lacks; guard 5 stops it.
mk noseed && (cd "$tmp/noseed/repo" && git rm -q data/sources/inputs.json &&
  git -c user.name=t -c user.email=t@example.com commit -qm noseed)
run noseed
expect "no record before the build: stop" "$(verdict noseed)" stop
check "no record before the build: guard 5 names it" \
  grep -qx 'FAIL 5 only known files: new: ./sources/inputs.json' "$tmp/noseed/report/guards.txt"

# 11. A script suite that fails on the new data stops the run, and the issue names the suite.
mk suites && run suites FAKE_SUITES_EXIT=1
expect "a failed script suite says stop" "$(verdict suites)" stop
check "the tests exit is the runner's" bash -c "[[ \$(cat '$tmp/suites/report/tests.exit') == 1 ]]"
# reasons.txt holds each reason with its digits as # (data-action.py norm); report.md has the line as printed.
check "the reasons name the suite" grep -qxF 'a failed test (tests.txt): FAILED data-summary-test.py: exit #' \
  "$tmp/suites/report/reasons.txt"
check "the report names the suite" grep -qF 'FAILED data-summary-test.py: exit 1' "$tmp/suites/report/report.md"

# 12. Failing Rust tests stop the run, and the script suites don't run after them.
mk cargo && run cargo FAKE_TESTS_FAIL=1
expect "failing Rust tests say stop" "$(verdict cargo)" stop
check "the tests exit is cargo's" bash -c "[[ \$(cat '$tmp/cargo/report/tests.exit') == 101 ]]"
check "the script suites didn't run" bash -c "! grep -qx script-tests '$tmp/cargo/cargo.log'"

printf 'data-build-and-check-test: %d passed, %d failed\n' "$passed" "$failed"
((failed == 0))
