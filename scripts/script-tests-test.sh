#!/usr/bin/env bash
# Tests for scripts/script-tests.sh, with fake suites in a temp dir. Run: bash scripts/script-tests-test.sh
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
runner="$here/script-tests.sh"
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
# expect <name> <got> <want> [detail]: ok when they match.
expect() {
  if [[ $2 == "$3" ]]; then ok; else not_ok "$1 (got '$2', wanted '$3')" "${4:-}"; fi
}
# has <name> <file> <line>: ok when the file has the line.
has() {
  if grep -qxF -- "$3" "$2"; then ok; else not_ok "$1" "$(cat "$2")"; fi
}

f="$tmp/fakes"
mkdir -p "$f"
# Each fake records that it ran, and what it saw, in $tmp/seen.
cat > "$f/pass-test.sh" << 'EOF'
echo "pass $TMPDIR $(ls -A "$TMPDIR" | wc -l) ${GITHUB_OUTPUT-unset} ${GITHUB_ENV-unset} ${GITHUB_PATH-unset}" \
  "${GITHUB_STATE-unset} ${GITHUB_STEP_SUMMARY-unset}" >> "$SEEN"
# A suite that writes the job's files where it finds them reaches none of them.
for g in "${GITHUB_OUTPUT:-}" "${GITHUB_ENV:-}" "${GITHUB_PATH:-}" "${GITHUB_STATE:-}" "${GITHUB_STEP_SUMMARY:-}"; do
  [[ -z $g ]] || echo "x=1" >> "$g"
done
EOF
cat > "$f/fail-test.sh" << 'EOF'
echo fail >> "$SEEN"
exit 3
EOF
cat > "$f/leak-test.py" << 'EOF'
import os, sys, tempfile
open(os.environ["SEEN"], "a").write(f"leak {sys.flags.isolated}\n")
tempfile.mkdtemp(prefix="left-")
EOF
cat > "$f/last-test.sh" << 'EOF'
echo last >> "$SEEN"
EOF
cat > "$f/gone-test.sh" << 'EOF'
rm -rf "$TMPDIR"
EOF
cat > "$f/locked-test.sh" << 'EOF'
mkdir "$TMPDIR/inner" && chmod 000 "$TMPDIR"
EOF
outer="$tmp/outer"
mkdir -p "$outer"
# run <out> <suite...>: the runner with fake job files set, under its own TMPDIR.
run() {
  local out=$1
  shift
  local g
  : > "$tmp/seen"
  for g in output env path state summary; do : > "$tmp/gh-$g"; done
  SEEN="$tmp/seen" TMPDIR="$outer" GITHUB_OUTPUT="$tmp/gh-output" GITHUB_ENV="$tmp/gh-env" GITHUB_PATH="$tmp/gh-path" \
    GITHUB_STATE="$tmp/gh-state" GITHUB_STEP_SUMMARY="$tmp/gh-summary" \
    bash "$runner" "$@" > "$out" 2>&1
  echo $? > "$out.code"
}

# 1. Suites that pass: exit 0, each named, a last count line, and the runner leaves nothing behind.
run "$tmp/a" "$f/pass-test.sh" "$f/pass-test.sh"
expect "passing suites exit 0" "$(cat "$tmp/a.code")" 0 "$(cat "$tmp/a")"
expect "each passing suite is named" "$(grep -c '^ok pass-test.sh ([0-9]* s)$' "$tmp/a")" 2
has "the last line counts them" "$tmp/a" "script-tests: 2 suites, 0 failed"
expect "the runner leaves nothing in the temp dir" "$(ls -A "$outer" | wc -l)" 0

# 2. Each suite gets its own empty temp dir, and none of the job's GitHub files.
expect "each suite's temp dir starts empty" "$(awk '{ print $3 }' "$tmp/seen" | sort -u)" 0
expect "each suite has a temp dir of its own" "$(awk '{ print $2 }' "$tmp/seen" | sort -u | wc -l)" 2
expect "the temp dirs are under the runner's TMPDIR" "$(awk -v o="$outer/" 'index($2, o) != 1' "$tmp/seen")" ""
expect "none of the job's five GitHub files in a suite" "$(awk '{ print $4, $5, $6, $7, $8 }' "$tmp/seen" | sort -u)" \
  "unset unset unset unset unset"
expect "nothing written to the job's files" "$(cat "$tmp"/gh-*)" ""

# 3. A failing suite and a leaking one fail the run, named, and every suite still runs.
run "$tmp/b" "$f/fail-test.sh" "$f/leak-test.py" "$f/last-test.sh"
expect "a failing run exits 1" "$(cat "$tmp/b.code")" 1 "$(cat "$tmp/b")"
expect "every suite ran" "$(tr '\n' ' ' < "$tmp/seen")" "fail leak 1 last "
has "the failing suite is named with its exit" "$tmp/b" "FAILED fail-test.sh: exit 3"
# The FAILED line has the count only, so the stop's reasons are the same on every run; the names follow.
has "the leaking suite is named with a count" "$tmp/b" "FAILED leak-test.py: left 1 in its temp dir"
expect "what it left is on the next line" \
  "$(grep -A1 '^FAILED leak-test.py: left' "$tmp/b" | grep -c '^  left: ./left-')" 1
expect "the last suite passed" "$(grep -c '^ok last-test.sh ([0-9]* s)$' "$tmp/b")" 1
has "the last line counts the failures" "$tmp/b" "script-tests: 3 suites, 2 failed"
expect "a leaking suite's dir goes all the same" "$(ls -A "$outer" | wc -l)" 0
# data-action.py classify quotes a failed tests line matching this; a passing line must not match it.
expect "the failure lines match classify's pattern" \
  "$(grep -cE 'FAILED|panicked| [1-9][0-9]* failed|^error' "$tmp/b")" 3
expect "passing lines don't" "$(grep -cE 'FAILED|panicked| [1-9][0-9]* failed|^error' "$tmp/a")" 0

# 4. A suite file that isn't there fails, and the rest still run.
run "$tmp/c" "$f/no-such-test.sh" "$f/last-test.sh"
expect "a missing suite fails the run" "$(cat "$tmp/c.code")" 1
expect "the rest still run" "$(cat "$tmp/seen")" last

# 4b. A suite that removes its temp dir, or locks it, fails: what it left can't be checked. The runner still
# leaves nothing behind.
run "$tmp/d" "$f/gone-test.sh" "$f/locked-test.sh"
expect "a gone or locked temp dir fails the run" "$(cat "$tmp/d.code")" 1 "$(cat "$tmp/d")"
has "a gone temp dir is named" "$tmp/d" "FAILED gone-test.sh: its temp dir is gone or unreadable"
# Run as root (a user namespace, say), a locked folder reads all the same: nothing to see there.
if [[ $(id -u) != 0 ]]; then
  has "a locked temp dir is named" "$tmp/d" "FAILED locked-test.sh: its temp dir is gone or unreadable"
fi
expect "a locked dir goes all the same" "$(ls -A "$outer" | wc -l)" 0

# 5. The list is every suite in scripts/, and only those.
expect "the list is scripts/*-test.sh and *-test.py" "$(bash "$runner" --list | LC_ALL=C sort)" \
  "$(cd "$here" && ls -- *-test.sh *-test.py | LC_ALL=C sort)"
expect "no suite twice" "$(bash "$runner" --list | sort | uniq -d)" ""

# 6. CI runs the runner, and no suite outside it.
wf="$here/../.github/workflows/build.yml"
expect "build.yml runs the runner" "$(grep -cE '^ +(run: )?bash scripts/script-tests\.sh$' "$wf")" 1
expect "build.yml names no suite itself" "$(grep -cE 'scripts/[a-z-]+-test\.(sh|py)' "$wf")" 0
# A red suite fails its step; the old-loader compile check is a step of its own, before it, so it is never hidden.
expect "the Script tests step runs the runner only" \
  "$(awk '/^      - name: Script tests$/ { getline; print; exit }' "$wf")" "        run: bash scripts/script-tests.sh"
expect "the old-loader compile check comes first, as its own step" \
  "$(grep -E '^      - name: (The old-loader test compiles|Script tests)$' "$wf" | sed 's/^ *- name: //' | tr '\n' '|')" \
  "The old-loader test compiles|Script tests|"

# 7. The Python suites make temp dirs only in ways that clean up: TemporaryDirectory with addCleanup (or a with).
# The runner catches a leak on a path that runs; this catches one on a path no case reaches yet.
expect "no mktemp, mkdtemp, mkstemp or delete=False in a Python suite" \
  "$(cd "$here" && grep -nE 'mk[sd]?temp\(|delete *= *False' -- *-test.py)" ""

printf 'script-tests-test: %d passed, %d failed\n' "$passed" "$failed"
((failed == 0))
