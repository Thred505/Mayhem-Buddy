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
# shellcheck source=scripts/testdata/data-build-fakes.sh
source "$here/testdata/data-build-fakes.sh"
data_build_fakes "$fakes" "$fix" || exit 1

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
patch=$(jq -r .patch "$tmp/clean/repo/data/starter.json")
seq=$(jq .aramhex_seq "$tmp/clean/repo/data/starter.json")
expect "the build wrote the inputs record, with its pack's patch and seq" "$(cat "$tmp/clean/repo/data/sources/inputs.json")" \
  "{\"inputs\": \"$want\", \"patch\": \"$patch\", \"aramhex_seq\": $seq}"
check "the manifest has the record as written" grep -qx "$(cd "$tmp/clean/repo" && sha256sum data/sources/inputs.json)" "$tmp/clean/report/manifest.txt"
check "a failed build leaves the record as committed" bash -c "cd '$tmp/fail/repo' && git diff --quiet -- data/sources/inputs.json"

# 9. A build that changes nothing: with the record already right it is unchanged; with an old record the
# record alone changes, and that publishes (the check would otherwise build again every day).
mk settled && (cd "$tmp/settled/repo" && python3 -I scripts/data-action.py inputs --write data/sources/inputs.json --pack data/starter.json &&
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
# A FAIL in the files mode doesn't keep the paths mode from running, and the guards' exit is still the FAIL's.
check "no record before the build: the paths rows still print" bash -c "
  grep -q '^PASS 5 only data/' '$tmp/noseed/report/guards.txt' && grep -q '^PASS 4 no deletion (git)' '$tmp/noseed/report/guards.txt'"
expect "no record before the build: the guards exit 1" "$(cat "$tmp/noseed/report/guards.exit")" 1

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

# 13. A judge stop on the play styles alone, with a new pack: the tiers publish alone, checked again as published.
# Its temp dirs go in a TMPDIR of its own, which must be empty after (the EXIT trap runs on exit 0 too).
SKIP='FAKE_BUILD_EXTRA=skip_auto: no auto entry is called auto-x any more'
mk tiers && mkdir "$tmp/tiers/tmpdir" && run tiers FAKE_PACK=1 TMPDIR="$tmp/tiers/tmpdir" "$SKIP"
expect "tiers alone: exit 0" "$(code tiers)" 0 "$(cat "$tmp/tiers/err.txt")"
expect "tiers alone: pack" "$(verdict tiers)" pack "$(cat "$tmp/tiers/report/report.md" 2> /dev/null)"
expect "tiers alone: only the pack changed" \
  "$(cd "$tmp/tiers/repo" && git status --porcelain -- data | awk '{print $2}' | tr '\n' ' ')" "data/starter.json "
check "tiers alone: the manifest is the published copy's" \
  bash -c "cd '$tmp/tiers/repo' && sha256sum -c --quiet '$tmp/tiers/report/manifest.txt'"
check "tiers alone: the second pass passed" \
  bash -c "[[ \$(cat '$tmp/tiers/report/pack-guards.exit') == 0 && \$(cat '$tmp/tiers/report/pack-coverage.exit') == 0 && \$(cat '$tmp/tiers/report/pack-tests.exit') == 0 ]]"
expect "tiers alone: two workspace test runs" "$(grep -c '^test --locked --workspace' "$tmp/tiers/cargo.log")" 2
# Coverage counts a card as offered where it has tier data: the second run reads the published list, on the new pack.
pub=$(cd "$tmp/tiers/repo" && git show HEAD:data/styles.json | sha256sum | cut -c1-64)
expect "tiers alone: two coverage runs, the second on the published list" \
  "$(grep '^cover ' "$tmp/tiers/cargo.log" | cut -d' ' -f2 | sed "s/^$pub\$/published/; t; s/.*/built/" | tr '\n' ' ')" \
  "built published "
check "tiers alone: pack-coverage.txt is the second coverage run's" cmp "$fix/coverage.txt" "$tmp/tiers/report/pack-coverage.txt"
check "tiers alone: the subject" bash -c "head -1 '$tmp/tiers/report/body.txt' | grep -q '^Data: tiers for patch '"
check "tiers alone: the list's record stays" bash -c "cd '$tmp/tiers/repo' && git diff --quiet -- data/sources"
expect "tiers alone: no temp dir left" "$(ls -A "$tmp/tiers/tmpdir")" ""

# 14. The second pass's tests fail: nothing publishes.
mk tiers2 && run tiers2 FAKE_PACK=1 FAKE_TESTS_FAIL_SECOND=1 "$SKIP"
expect "tiers, second tests fail: stop" "$(verdict tiers2)" stop
check "tiers, second tests fail: named" grep -q 'the tests on the tiers-only data' "$tmp/tiers2/report/reasons.txt"

# 14b. The second pass's coverage finds the published list overlapping on the new tiers: nothing publishes.
mk tiers3 && run tiers3 FAKE_PACK=1 FAKE_COVER_FAIL_SECOND=1 "$SKIP"
expect "tiers, second coverage fails: stop" "$(verdict tiers3)" stop
check "tiers, second coverage fails: named" grep -q 'the coverage check on the tiers-only data exited' \
  "$tmp/tiers3/report/reasons.txt"
check "tiers, second coverage fails: its overlap holds the tiers" \
  grep -qxF 'two star styles start on one card (pack-coverage.txt): OVERLAP Ashe: a ~ b' "$tmp/tiers3/report/reasons.txt"

# 15. The same stop with the pack unchanged: a stop, one test run, no second pass.
mk notiers && run notiers "$SKIP"
expect "no new pack: stop" "$(verdict notiers)" stop
check "no new pack: no second pass" bash -c "[[ ! -e '$tmp/notiers/report/pack-guards.exit' ]]"
expect "no new pack: one workspace test run" "$(grep -c '^test --locked --workspace' "$tmp/notiers/cargo.log")" 1

# 16. The key leaves out the pack's files.
check "the key reads the tree without the pack" bash -c "cd '$tmp/clean/repo' && [[ \$(cat '$tmp/clean/report/key.txt') == \
  \$(python3 -I scripts/data-action.py key --sources \"\$(cat '$tmp/clean/report/sources-before.txt')\" --tree \"\$(python3 -I scripts/data-action.py tree)\") ]]"

printf 'data-build-and-check-test: %d passed, %d failed\n' "$passed" "$failed"
((failed == 0))
