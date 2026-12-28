#!/usr/bin/env bash
# The four indexes a data build starts from, fetched anonymously.
#   data-indexes.sh <dir>  writes aramhex.json, aramkit.json, ddragon.json and cdragon.json into <dir>.
#                          A fetch that fails leaves its file out, and decide calls that source unreadable.
#   data-indexes.sh        fetches them into a temp folder and prints decide's sources line for them: one
#                          line, empty when a source was unreadable. The build compares the line from
#                          before the build with the one after; any difference, empty included, stops it.
# Exits 0 even when a fetch fails. curl's messages go to stderr.
# Tests: bash scripts/data-jobs-test.sh
set -uo pipefail
root=$(cd "$(dirname "$0")/.." && pwd) || exit 1

# fetch <dir> <file> <url>: a cut or refused transfer leaves no file behind. Up to three tries on any error, 5 s
# apart, so a blip neither skips a day nor throws away a build. curl waits longer when a 429 or 503 says
# Retry-After; no try starts after 90 s, so one fetch ends within 90 + 40 s, under the check job's 5 minutes.
fetch() {
  curl -sSfL --proto =https --proto-redir =https --max-time 40 --retry 2 --retry-delay 5 --retry-max-time 90 \
    --retry-all-errors --max-filesize 1048576 -A "Mayhem-Buddy data check" -o "$1/$2" "$3" >&2 || rm -f "$1/$2"
}
# fetch_all <dir>: the four at once, so the slowest bounds the wait.
fetch_all() {
  mkdir -p "$1" || return 1
  fetch "$1" aramhex.json https://raw.githubusercontent.com/czgreat/aramhex-data/main/latest.json &
  fetch "$1" aramkit.json https://data.aramkit.com/data/versions.json &
  fetch "$1" ddragon.json https://ddragon.leagueoflegends.com/api/versions.json &
  fetch "$1" cdragon.json https://raw.communitydragon.org/latest/content-metadata.json &
  wait
}

if [[ $# -gt 0 ]]; then
  fetch_all "$1"
  exit
fi
d=$(mktemp -d) || {
  echo
  exit 1
}
trap 'rm -rf "$d"' EXIT
fetch_all "$d" || {
  echo
  exit 1
}
out=$(python3 -I "$root/scripts/data-action.py" decide --indexes "$d" --data "$root/data" \
  --rule-file "$root/crates/augur-data/src/aramkit.rs" --age-days 0 \
  --tree 0000000000000000000000000000000000000000 --inputs "$(printf '0%.0s' {1..64})") || {
  echo
  exit 1
}
printf '%s\n' "$(sed -n 's/^sources=//p' <<< "$out")"
