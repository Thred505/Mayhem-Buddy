#!/usr/bin/env bash
# The check job: may this run publish, and did a source, or main's own data inputs, move enough to build?
# Prints GITHUB_OUTPUT lines only, each checked against a strict pattern; everything else goes to stderr.
# Every run also writes one line to its summary (GITHUB_STEP_SUMMARY): what it decided and why, or that
# the HOLD held it.
# Env: EVENT, REF, AUTOPUBLISH, IN_PUBLISH, IN_FORCE; GH_TOKEN and GITHUB_REPOSITORY to read the issue.
# Run from the root of a full clone: it dates the play styles and the tiers by their last commits and lists
# the tags.
# Tests: bash scripts/data-jobs-test.sh
set -uo pipefail
emit() {
  [[ $2 =~ $3 ]] || {
    echo "bad $1" >&2
    exit 1
  }
  printf '%s=%s\n' "$1" "$2"
}
summary() { printf '%s\n' "$1" >> "${GITHUB_STEP_SUMMARY:-/dev/null}"; }
: "${EVENT:=}" "${REF:=}" "${AUTOPUBLISH:=}" "${IN_PUBLISH:=}" "${IN_FORCE:=}" # set -u: unset reads as empty
# shellcheck source=scripts/data-intent.sh
source scripts/data-intent.sh || exit 1
publish=$(intent)
emit publish "$publish" '^(true|false)$'
if [[ $EVENT == schedule && $publish != true ]]; then # the HOLD: fetch nothing, build nothing
  emit build false '^false$'
  emit alarm false '^false$'
  emit stale false '^false$'
  emit stale_pack false '^false$'
  summary "Held: DATA_AUTOPUBLISH is not true"
  exit 0
fi
ix=$(mktemp -d) || exit 1
trap 'rm -rf "$ix"' EXIT
bash scripts/data-indexes.sh "$ix" >&2 || true
now=$(date +%s)
# The list is data/ outside the pack's two files. Its age and its pack (below) come from its last commit, so both
# read this one path filter.
list=(data/ ':(exclude)data/starter.json' ':(exclude)data/tags.auto.json')
# The play styles' age: the list's last commit; the tiers' age: data/starter.json's.
last=$(git log -1 --format=%ct -- "${list[@]}") &&
  [[ $last =~ ^[0-9]+$ ]] || {
  echo "no commit of data/ to date it by" >&2
  exit 1
}
last_pack=$(git log -1 --format=%ct -- data/starter.json) && [[ $last_pack =~ ^[0-9]+$ ]] || {
  echo "no commit of data/starter.json to date it by" >&2
  exit 1
}
age=$(((now - last) / 86400)) pack_age=$(((now - last_pack) / 86400))
# The key the bot's open data-build issue stores, or nothing. Unreadable: decide without it, so a
# stop on these sources builds once more and raises the same issue.
stopped=$(bash scripts/data-issue.sh stopped-key) || {
  echo "could not read the stopped key; deciding without it" >&2
  stopped=""
}
force=""
[[ $IN_FORCE == true ]] && force=--force
tree=$(python3 -I scripts/data-action.py tree) && base=$(git rev-parse HEAD) || exit 1
# What main's data is built from (data-action.py inputs); decide compares it with the published data's record.
inputs=$(python3 -I scripts/data-action.py inputs) || exit 1
# The pack the list's last commit had: the list's seq when the record of what it was built from has none.
list_commit=$(git log -1 --format=%H -- "${list[@]}") || exit 1
list_pack=$ix/list-pack.json # in $ix: gone with it however the job ends
git show "$list_commit:data/starter.json" > "$list_pack" 2> /dev/null || : > "$list_pack"
d=$(python3 -I scripts/data-action.py decide --indexes "$ix" --data data --rule-file crates/augur-data/src/aramkit.rs \
  --age-days "$age" --pack-age-days "$pack_age" --list-pack "$list_pack" --tree "$tree" --inputs "$inputs" \
  ${stopped:+--stopped-key "$stopped"} ${force:+"$force"}) || exit 1
v() { sed -n "s/^$1=//p" <<< "$d"; }
emit build "$(v build)" '^(true|false)$'
emit alarm "$(v alarm)" '^(true|false)$'
emit stale "$(v stale)" '^(true|false)$'
emit stale_pack "$(v stale_pack)" '^(true|false)$'
emit why "$(v why)" '^[A-Za-z0-9 ._:;,>/+|#-]{0,300}$'
emit key "$(v key)" '^[0-9a-f]{64}$' # the report's when the build's own key.txt is missing
emit base "$base" '^[0-9a-f]{40}$'
git tag -l 'v*' > "$ix/tags" || exit 1
t=$(python3 -I scripts/data-action.py tags --git-tags "$ix/tags" --base "$base") || exit 1
emit tags "$t" '^\["v[0-9.]+"(,"v[0-9.]+")?,"[0-9a-f]{40}"\]$'
emit legs "$(grep -o '"' <<< "$t" | wc -l | awk '{print $1 / 2}')" '^[0-9]+$'
summary "Check: build $(v build): $(v why)" # both passed their patterns above
