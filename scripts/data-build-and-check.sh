#!/usr/bin/env bash
# Builds data/ once and runs every check the manual refresh runs, then sorts the result:
# <report-dir>/verdict.txt says publish, unchanged, pack or stop. Run from a clean checkout: a second build
# in the same tree would bump the versions again. Exit 0 with a verdict; exit 2 when the script itself can't
# run (a dirty tree, a compile error). A good build also writes data/sources/inputs.json, the record of the
# inputs and the pack it was made from. The tests are cargo's and the script suites CI runs
# (scripts/script-tests.sh), on the data this build made.
# pack: only the play styles' checks stopped and the build changed the tiers (data/starter.json). data/ then
# becomes the published copy with the new data/starter.json and data/tags.auto.json, goes through the guards,
# the summary, the coverage check and the tests again as it will be published (the pack-*.txt files), and a
# second classify gives the verdict: pack (the tiers publish alone) or stop. The data/ the build made, with the
# list that stopped, is first kept in <report-dir>/data-built/.
# <report-dir> is an absolute path outside the checkout (a directory inside it would dirty the tree).
# Env: CARGO_TARGET_DIR, AUGUR_DATA_BIN (the built binary), DECIDE_WHY (written to why.txt), DATA_TESTS: unset or
# "all", the tests CI runs, as the Data workflow does; "crates", only augur-core's and augur-data's, for a local
# run under one cargo job (scripts/data-preview.sh --tests crates).
# Tests: bash scripts/data-build-and-check-test.sh
set -uo pipefail
r=${1:?usage: $0 <report-dir> <indexes-script>}
ix=${2:?usage: $0 <report-dir> <indexes-script>}
[[ $r == /* ]] || {
  echo "the report directory must be an absolute path" >&2
  exit 2
}
tests=${DATA_TESTS:-all}
[[ $tests == all || $tests == crates ]] || {
  echo "DATA_TESTS must be all or crates, not: $tests" >&2
  exit 2
}
before="" snap="" hold="" snap2=""
trap '[[ -z $before ]] || rm -rf "$before"; [[ -z $snap ]] || rm -rf "$snap"; [[ -z ${hold:-} ]] || rm -rf "$hold"; [[ -z ${snap2:-} ]] || rm -rf "$snap2"' EXIT
root=$(cd "$(dirname "$0")/.." && pwd) && cd "$root" || exit 2
[[ -z $(git status --porcelain) ]] || {
  echo "not a clean checkout" >&2
  exit 2
}
mkdir -p "$r/before/sources" "$r/after/sources" || exit 2
before=$(mktemp -d) && cp -R data/. "$before/" || exit 2
base=$(git rev-parse HEAD) || exit 2
# quiet <file>: print a file of third-party text so that no line of it can act as a workflow command.
quiet() {
  local t
  t=$(od -An -N8 -tx1 /dev/urandom | tr -d ' \n')
  echo "::stop-commands::$t"
  cat "$1"
  [[ -s $1 && $(tail -c1 "$1") != "" ]] && echo
  echo "::$t::"
}
# The checks both passes run on data/, each writing $r/<stem><check>.txt and .exit: stem "" for the data the build
# made, "pack-" for data/ as a tiers-only commit publishes it. One set for both, so the passes can't drift apart.
# Both guard modes run whatever the first says, so a FAIL in files still prints paths' rows (a missing row would
# hold both parts). A subshell: exit inside { } would end the script.
run_guards() {
  ( scripts/data-guards.sh files "$before" data; a=$?; scripts/data-guards.sh paths "$base"; b=$?; exit $((a | b)) ) > "$r/${1}guards.txt" 2>&1
  echo $? > "$r/${1}guards.exit"
}
run_summary() {
  python3 -I scripts/data-summary.py "$before" data > "$r/${1}summary.txt" 2>&1
  echo $? > "$r/${1}summary.exit"
}
run_coverage() {
  COVER_DATA="$root/data" COVER_BEFORE="$before" COVER_OUT="$r/${1}coverage.txt" \
    cargo test --locked -p augur-data --test coverage -- --ignored > "$r/${1}coverage.log" 2>&1
  echo $? > "$r/${1}coverage.exit"
}
# run_tests <stem> <snapshot>: the tests DATA_TESTS names, then whether data/ is still the snapshot taken right
# after the pass's manifest (so a check or a test that wrote into data/ shows).
run_tests() {
  if [[ $tests == all ]]; then
    { cargo test --locked --workspace && bash scripts/script-tests.sh; } > "$r/${1}tests.txt" 2>&1
  else
    { cargo test --locked -p augur-core && cargo test --locked -p augur-data; } > "$r/${1}tests.txt" 2>&1
  fi
  echo $? > "$r/${1}tests.exit"
  if diff -r "$2" data > /dev/null; then echo same; else echo changed; fi > "$r/${1}same-after-tests.txt"
}
printf '%s\n' "${DECIDE_WHY:-}" > "$r/why.txt"
bash "$ix" > "$r/sources-before.txt" 2> "$r/sources-before.log"
line=$(cat "$r/sources-before.txt") # empty: a source was unreadable, so no key (the classifier stops, transient)
if [[ -n $line ]]; then
  # HEAD's tree without the pack's files, so a tiers-only commit doesn't clear a stop on the play styles.
  tree=$(python3 -I scripts/data-action.py tree) || exit 2
  python3 -I scripts/data-action.py key --sources "$line" --tree "$tree" > "$r/key.txt" || exit 2
else
  : > "$r/key.txt"
fi
cargo build --release --locked -p augur-data > "$r/compile.txt" 2>&1 || {
  quiet "$r/compile.txt"
  exit 2
}
bin=${AUGUR_DATA_BIN:-${CARGO_TARGET_DIR:-target}/release/augur-data}
"$bin" build > "$r/build.txt" 2>&1
echo $? > "$r/build.exit"
bash "$ix" > "$r/sources-after.txt" 2> "$r/sources-after.log"
cp "$before/sources/aramkit.json" "$r/before/sources/" 2> /dev/null
if [[ $(cat "$r/build.exit") == 0 ]]; then
  # What this build was made from; the check compares main's inputs with it (data-action.py inputs).
  python3 -I scripts/data-action.py inputs --write data/sources/inputs.json --pack data/starter.json || exit 2
  find data -type f | sort | xargs sha256sum > "$r/manifest.txt"
  { diff -r "$before" data > /dev/null && echo same || echo changed; } > "$r/same-as-before.txt"
  # starter.json only: it carries the applied tags, so a tags.auto.json change alone makes no commit any app reads.
  { cmp -s "$before/starter.json" data/starter.json && echo same || echo changed; } > "$r/pack-same.txt"
  snap=$(mktemp -d) && cp -R data/. "$snap/" || exit 2
  cp data/sources/aramkit.json "$r/after/sources/" 2> /dev/null
  run_guards ""
  run_summary ""
  python3 -I scripts/data-renames.py "$before" data "$r/build.txt" > "$r/renames.txt" 2>&1
  echo $? > "$r/renames.exit"
  python3 -I scripts/data-diff.py "$before" data > "$r/diff.txt" 2>&1
  echo $? > "$r/diff.exit"
  python3 -I scripts/data-uniq.py data/styles.json > "$r/uniq.txt" 2>&1
  echo $? > "$r/uniq.exit"
  run_coverage ""
  run_tests "" "$snap"
  scripts/data-guards.sh message "$before" data > "$r/message.txt"
  # What the build read: the indexes' line after it, and the AramMeta commit it printed.
  { sed -n 1p "$r/sources-after.txt"; grep -m1 '^AramMeta [0-9a-f]\{40\} ' "$r/build.txt"; } > "$r/sources.txt"
fi
python3 -I scripts/data-action.py classify "$r" scripts/data-accepted.txt > "$r/classify.txt"
c=$?
if [[ $c == 0 && $(cat "$r/verdict.txt") == pack ]]; then
  # The play styles stopped and the pack moved: data/ becomes the published copy with the new pack, and goes
  # through the guards, the summary, the coverage check and the tests again, in the first pass's order, as it
  # will be published, so main stays green after the commit. The summary checks the list against the pack
  # (cards are Mayhem augments, linked and split cards) and coverage counts a card as offered where it has tier
  # data, so a new pack alone can fail the published list.
  # $before keeps the published sources/inputs.json and sources/aramkit.json, so the list's record stays at the
  # seq it was built from.
  hold=$(mktemp -d) && cp data/starter.json data/tags.auto.json "$hold/" || exit 2
  # The list that stopped isn't published, but fixing the stop needs it: keep it with the report.
  cp -R data "$r/data-built" || exit 2
  rm -rf data && cp -R "$before" data && cp "$hold/starter.json" "$hold/tags.auto.json" data/ || exit 2
  # The checkout was clean at the start, so outside the pack's two files data/ must be HEAD's again; this also
  # catches a check that wrote into $before, which a comparison with $before can't.
  [[ -z $(git status --porcelain -- data ':!data/starter.json' ':!data/tags.auto.json') ]] || exit 2
  find data -type f | sort | xargs sha256sum > "$r/manifest.txt"
  snap2=$(mktemp -d) && cp -R data/. "$snap2/" || exit 2
  run_guards pack-
  run_summary pack-
  run_coverage pack-
  run_tests pack- "$snap2"
  python3 -I scripts/data-action.py classify "$r" scripts/data-accepted.txt > "$r/classify.txt"
  c=$?
fi
quiet "$r/build.txt"
[[ -f $r/report.md ]] && quiet "$r/report.md"
[[ $c == 0 || $c == 1 ]] || exit 2
exit 0
