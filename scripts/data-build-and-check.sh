#!/usr/bin/env bash
# Builds data/ once and runs every check the manual refresh runs, then sorts the result:
# <report-dir>/verdict.txt says publish, unchanged, pack or stop. Run from a clean checkout: a second build
# in the same tree would bump the versions again. Exit 0 with a verdict; exit 2 when the script itself can't
# run (a dirty tree, a compile error). A good build also writes data/sources/inputs.json, the record of the
# inputs and the pack it was made from. The tests are cargo's and the script suites CI runs
# (scripts/script-tests.sh), on the data this build made.
# pack: only the play styles' checks stopped and the build changed the tiers (data/starter.json). data/ then
# becomes the published copy with the new data/starter.json and data/tags.auto.json, goes through the guards,
# the coverage check and the tests again as it will be published, and a second classify gives the verdict:
# pack (the tiers publish alone) or stop.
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
  # Both modes run whatever the first says, so a FAIL in files still prints paths' rows (a missing row would hold
  # both parts). A subshell: exit inside { } would end the script.
  ( scripts/data-guards.sh files "$before" data; a=$?; scripts/data-guards.sh paths "$base"; b=$?; exit $((a | b)) ) > "$r/guards.txt" 2>&1
  echo $? > "$r/guards.exit"
  python3 -I scripts/data-summary.py "$before" data > "$r/summary.txt" 2>&1
  echo $? > "$r/summary.exit"
  python3 -I scripts/data-renames.py "$before" data "$r/build.txt" > "$r/renames.txt" 2>&1
  echo $? > "$r/renames.exit"
  python3 -I scripts/data-diff.py "$before" data > "$r/diff.txt" 2>&1
  echo $? > "$r/diff.exit"
  python3 -I scripts/data-uniq.py data/styles.json > "$r/uniq.txt" 2>&1
  echo $? > "$r/uniq.exit"
  COVER_DATA="$root/data" COVER_BEFORE="$before" COVER_OUT="$r/coverage.txt" \
    cargo test --locked -p augur-data --test coverage -- --ignored > "$r/coverage.log" 2>&1
  echo $? > "$r/coverage.exit"
  if [[ $tests == all ]]; then
    { cargo test --locked --workspace && bash scripts/script-tests.sh; } > "$r/tests.txt" 2>&1
  else
    { cargo test --locked -p augur-core && cargo test --locked -p augur-data; } > "$r/tests.txt" 2>&1
  fi
  echo $? > "$r/tests.exit"
  if diff -r "$snap" data > /dev/null; then echo same; else echo changed; fi > "$r/same-after-tests.txt"
  scripts/data-guards.sh message "$before" data > "$r/message.txt"
  # What the build read: the indexes' line after it, and the AramMeta commit it printed.
  { sed -n 1p "$r/sources-after.txt"; grep -m1 '^AramMeta [0-9a-f]\{40\} ' "$r/build.txt"; } > "$r/sources.txt"
fi
python3 -I scripts/data-action.py classify "$r" scripts/data-accepted.txt > "$r/classify.txt"
c=$?
if [[ $c == 0 && $(cat "$r/verdict.txt") == pack ]]; then
  # The play styles stopped and the pack moved: data/ becomes the published copy with the new pack, and goes
  # through the guards, the coverage check and the tests again as it will be published, so main stays green
  # after the commit.
  # $before keeps the published sources/inputs.json and sources/aramkit.json, so the list's record stays at the
  # seq it was built from.
  hold=$(mktemp -d) && cp data/starter.json data/tags.auto.json "$hold/" || exit 2
  rm -rf data && cp -R "$before" data && cp "$hold/starter.json" "$hold/tags.auto.json" data/ || exit 2
  listing() { (cd "$1" && find . -type f | sort); }
  [[ $(listing "$before") == "$(listing data)" ]] || exit 2
  while IFS= read -r f; do
    case $f in ./starter.json | ./tags.auto.json) ;; *) cmp -s "$before/$f" "data/$f" || exit 2 ;; esac
  done < <(listing data)
  find data -type f | sort | xargs sha256sum > "$r/manifest.txt"
  ( scripts/data-guards.sh files "$before" data; a=$?; scripts/data-guards.sh paths "$base"; b=$?; exit $((a | b)) ) > "$r/pack-guards.txt" 2>&1
  echo $? > "$r/pack-guards.exit"
  # Coverage reads the tiers (a card is offered where it has tier data), so the published list is checked
  # again against the new pack; its stops hold both parts here.
  COVER_DATA="$root/data" COVER_BEFORE="$before" COVER_OUT="$r/pack-coverage.txt" \
    cargo test --locked -p augur-data --test coverage -- --ignored > "$r/pack-coverage.log" 2>&1
  echo $? > "$r/pack-coverage.exit"
  snap2=$(mktemp -d) && cp -R data/. "$snap2/" || exit 2
  { cargo test --locked --workspace && bash scripts/script-tests.sh; } > "$r/pack-tests.txt" 2>&1
  echo $? > "$r/pack-tests.exit"
  if diff -r "$snap2" data > /dev/null; then echo same; else echo changed; fi > "$r/pack-same-after-tests.txt"
  python3 -I scripts/data-action.py classify "$r" scripts/data-accepted.txt > "$r/classify.txt"
  c=$?
fi
quiet "$r/build.txt"
[[ -f $r/report.md ]] && quiet "$r/report.md"
[[ $c == 0 || $c == 1 ]] || exit 2
exit 0
