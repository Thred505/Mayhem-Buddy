#!/usr/bin/env bash
# Tests for scripts/data-guards.sh. Each bad copy of data/ must fail with its guard, and the real
# tree must pass. Works on temp copies and a temp git repo only. Run: bash scripts/data-guards-test.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/.." && pwd)
guards="$here/data-guards.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# The list puts its hand styles first; cases that touch auto styles start past them.
hand=$(jq '[.styles[] | select(.source != "auto")] | length' "$repo/data/styles.json")
passed=0
failed=0

ok() { passed=$((passed + 1)); }
not_ok() {
  failed=$((failed + 1))
  printf 'not ok: %s\n%s\n' "$1" "$2"
}
expect_pass() {
  local name=$1 out
  shift
  if out=$("$@" 2>&1); then ok; else not_ok "$name should pass" "$out"; fi
}
# expect_fail <name> <guard number> <command...>: fails, with a "FAIL <n> " line.
expect_fail() {
  local name=$1 want=$2 out
  shift 2
  if out=$("$@" 2>&1); then
    not_ok "$name should fail" "$out"
  elif grep -q "^FAIL $want " <<<"$out"; then
    ok
  else
    not_ok "$name should fail with guard $want" "$out"
  fi
}
# expect_warn <name> <guard number> <command...>: passes, with a "WARN <n> " line.
expect_warn() {
  local name=$1 want=$2 out
  shift 2
  if ! out=$("$@" 2>&1); then
    not_ok "$name should pass" "$out"
  elif grep -q "^WARN $want " <<<"$out"; then
    ok
  else
    not_ok "$name should warn with guard $want" "$out"
  fi
}
# expect_quiet <name> <guard number> <command...>: passes, with no "WARN <n> " line.
expect_quiet() {
  local name=$1 want=$2 out
  shift 2
  if ! out=$("$@" 2>&1); then
    not_ok "$name should pass" "$out"
  elif grep -q "^WARN $want " <<<"$out"; then
    not_ok "$name should not warn with guard $want" "$out"
  else
    ok
  fi
}
# expect_usage <name> <command...>: exits 2, the usage error.
expect_usage() {
  local name=$1 code=0
  shift
  "$@" >/dev/null 2>&1 || code=$?
  if [[ $code == 2 ]]; then ok; else not_ok "$name should be a usage error" "exit $code"; fi
}

fresh() {
  rm -rf "$tmp/before" "$tmp/after"
  cp -R "$repo/data" "$tmp/before"
  cp -R "$repo/data" "$tmp/after"
}
# jqa <file> <filter>: rewrite after/<file> with a jq filter, compact. jq's pretty print puts each
# array item on a line of its own, which nearly doubles styles.json and can push it past its cap.
jqa() {
  jq -c "$2" "$tmp/after/$1" >"$tmp/x.json"
  mv "$tmp/x.json" "$tmp/after/$1"
}
# jqb <file> <filter>: the same for before/<file>.
jqb() {
  jq -c "$2" "$tmp/before/$1" >"$tmp/x.json"
  mv "$tmp/x.json" "$tmp/before/$1"
}
# own_tips <dir>: every hand style's play in <dir>/styles.json as its edits write it, as a build
# does, so a guard 14 case reads the same on the committed list and on a rebuilt one.
own_tips() {
  jq -c --slurpfile e "$1/styles.edits.json" \
    '(($e[0].styles // []) | map({(.id): .play}) | add // {}) as $plays | .styles |= map(.play = ($plays[.id] // .play))' \
    "$1/styles.json" >"$tmp/x.json"
  mv "$tmp/x.json" "$1/styles.json"
}
# icons_v <n>: set after/icons.bin's version (bytes 4..11, little endian; n < 256).
icons_v() {
  printf '%b' "\\x$(printf %02x "$1")\\0\\0\\0\\0\\0\\0\\0" |
    dd of="$tmp/after/icons.bin" bs=1 seek=4 conv=notrunc status=none
}
# A real-looking new list: the first auto style's play line changes and the version goes up with
# its icons. (A hand style's play differing from its edits warns 14.)
new_list() {
  local v
  v=$(($(jq .version "$tmp/before/styles.json") + 1))
  jqa styles.json ".styles[$hand].play = \"Alternate the loop spells.\" | .version = $v"
  icons_v "$v"
}
# pad <file> <bytes>: grow after/<file> by about that many bytes.
pad() {
  head -c "$2" /dev/zero | tr '\0' x >"$tmp/pad"
  jq --rawfile p "$tmp/pad" '.pad = $p' "$tmp/after/$1" >"$tmp/x.json"
  mv "$tmp/x.json" "$tmp/after/$1"
}
# sized_list <bytes>: a fresh copy whose list is one version up (with its icons), written compact
# and padded with trailing spaces to exactly that many bytes.
sized_list() {
  local v n
  fresh
  v=$(($(jq .version "$tmp/before/styles.json") + 1))
  jq -c ".version = $v" "$tmp/before/styles.json" >"$tmp/after/styles.json"
  icons_v "$v"
  n=$(wc -c <"$tmp/after/styles.json" | tr -d ' ')
  # A negative count would make GNU head read /dev/zero forever ("all but the last N bytes").
  (($1 >= n)) || {
    printf 'sized_list: the list is already %s bytes, over %s\n' "$n" "$1" >&2
    exit 1
  }
  head -c "$(($1 - n))" /dev/zero | tr '\0' ' ' >>"$tmp/after/styles.json"
}
files() { "$guards" files "$tmp/before" "$tmp/after"; }
# files_out: one files run; its output in $out, its exit code in $code.
files_out() {
  code=0
  out=$(files 2>&1) || code=$?
}
# saw <name> <pass|fail> <line>: the last files_out passed (exit 0) or failed (non-zero) and printed <line>.
saw() {
  local got
  if ((code == 0)); then got=pass; else got=fail; fi
  if [[ $got == "$2" ]] && grep -qxF "$3" <<<"$out"; then ok; else not_ok "$1" "exit $code: $out"; fi
}

# --- files mode ---
fresh
files_out
real=$out
if ((code == 0)); then ok; else not_ok "the real data unchanged should pass" "$out"; fi
s=$(jq '.spells | length' "$repo/data/starter.json")
n=$(jq '[(.traps // {})[] | length] | add // 0' "$repo/data/styles.json")
if grep -qxF "PASS 7 counts: starter.json .spells | length $s -> $s" <<<"$real" &&
  grep -qxF "PASS 7 counts: styles.json trap augments $n -> $n" <<<"$real"; then ok; else not_ok "today's spell pairs and traps PASS" "$real"; fi
fresh
new_list
expect_pass "a new list one version up" files
expect_usage "a missing folder" "$guards" files "$tmp/before" "$tmp/nowhere"
expect_usage "a missing argument" "$guards" files "$tmp/before"

sized_list $((512 * 1024))
expect_quiet "styles.json at what Augur before 0.6.0 takes" 2 files
sized_list $((512 * 1024 + 1))
expect_warn "styles.json over what Augur before 0.6.0 takes" 2 files
want="WARN 2 size: styles.json is 524289 bytes, over 524288: Augur older than 0.6.0 keeps its old data"
if grep -qxF "$want" <<<"$(files)"; then ok; else not_ok "the size WARN names older Augurs" "$(files)"; fi
sized_list $((2 * 1024 * 1024))
expect_warn "styles.json at its cap" 2 files
sized_list $((2 * 1024 * 1024 + 1))
expect_fail "styles.json over its cap" 2 files
fresh
pad sources/aramkit.json 300000
expect_fail "the ARAMKit digest over its cap" 2 files
fresh
pad starter.json 200000
expect_fail "starter.json past 150% of its old size" 2 files

fresh
jqa styles.json '.styles[0].play = "changed"'
expect_fail "a changed list at the same version" 3 files
fresh
jqa reasons.json '.version -= 1'
expect_fail "reasons going down a version" 3 files
fresh
jqa styles.json '.styles[0].play = "changed" | .version += 1'
expect_fail "icons.bin left at the old version" 3 files

fresh
jqa reasons.json '.version += 2'
expect_warn "reasons two versions up" 3 files
fresh
jqa reasons.json '.version += 101'
expect_fail "reasons 101 versions up (a typo)" 3 files
fresh
jqa reasons.json '.version += 100'
expect_warn "reasons 100 versions up" 3 files

# Guard 3 on the pack. A copy from before versions reads as v0; a new one must carry a version.
line() { grep -qxF "$2" <<<"$(files)" && ok || not_ok "$1" "$(files)"; }
fresh; jqb starter.json 'del(.version)'; jqa starter.json '.version = 1 | .aramhex_seq += 1'
expect_pass "the first versioned pack over one without" files
line "the first versioned pack reads v0 -> v1" "PASS 3 version: starter.json v0 -> v1"
fresh; jqb starter.json '.version = 4'; jqa starter.json '.version = 4 | .aramhex_seq += 1'
expect_fail "a changed pack at the same version" 3 files
fresh; jqb starter.json '.version = 4'; jqa starter.json '.version = 6 | .aramhex_seq += 1'
expect_warn "a pack two versions up" 3 files
fresh; jqb starter.json '.version = 4'; cp "$tmp/before/starter.json" "$tmp/after/starter.json"
line "an unchanged pack" "PASS 3 version: starter.json unchanged at v4"
fresh; jqb starter.json '.version = 4'; jqa starter.json 'del(.version) | .aramhex_seq += 1'
expect_fail "a new pack without a version" 3 files
fresh; jqb starter.json 'del(.version)'; cp "$tmp/before/starter.json" "$tmp/after/starter.json"
expect_pass "an unchanged pack from before versions" files
line "an unchanged pack from before versions" "PASS 3 version: starter.json unchanged at v0"

fresh
rm "$tmp/after/reasons.json"
expect_fail "a deleted file" 4 files
fresh
echo '{}' >"$tmp/after/extra.json"
expect_fail "a new file" 5 files
fresh
jqa styles.edits.json '.odd_kits.Ryze = "changed"'
expect_fail "a changed hand file" 5 files
fresh
pad sources/card-text.json 300000
expect_fail "the card-text record over its cap" 2 files
fresh
jqa sources/card-text.json '.confirmed["archmage-loop"]["2087"].text = "changed"'
expect_fail "a changed card-text record" 5 files
fresh
own_tips "$tmp/after"
cp "$tmp/after/styles.json" "$tmp/before/styles.json"
# The old list's tip differs, so the PASS shows the guard reads the edits, not the old list.
jqb styles.json '(.styles[] | select(.id == "archmage-loop") | .play) = "An older tip."'
jqa styles.json '.version += 1'
icons_v "$(jq .version "$tmp/after/styles.json")"
want="PASS 14 held tips: every hand style ships its own tip"
if grep -qxF "$want" <<<"$(files)"; then ok; else not_ok "every hand style with its own tip" "$(files)"; fi
fresh
# The other hand styles' plays as their edits write them, so this one alone differs.
own_tips "$tmp/after"
jqa styles.json '(.styles[] | select(.id == "archmage-loop") | .play) = "Archmage, then Recursion" | .version += 1'
icons_v "$(jq .version "$tmp/after/styles.json")"
expect_warn "a hand style shipping its card names" 14 files
want="WARN 14 held tips: hand styles shipping their card names, not their tip: archmage-loop"
if grep -qxF "$want" <<<"$(files)"; then ok; else not_ok "the held-tips WARN names the style" "$(files)"; fi

fresh
printf '{' >>"$tmp/after/tags.auto.json"
expect_fail "broken JSON" 6 files

fresh
: >"$tmp/after/tags.auto.json"
expect_fail "an empty JSON file" 6 files

fresh
jqa starter.json '.champions |= .[: (length * 8 / 10 | floor)]'
expect_fail "a fifth of the champions gone" 7 files
fresh
jqa styles.json '.champions |= (to_entries | .[: (length * 8 / 10 | floor)] | from_entries) | .version += 1'
icons_v "$(jq .version "$tmp/after/styles.json")"
expect_fail "a fifth of the list's champions gone" 7 files
if grep -q '^FAIL 7 counts: styles.json .champions | length fell from ' <<<"$(files)"; then
  ok
else
  not_ok "the FAIL names the list's champions" "$(files)"
fi
# The edge, from the list's own count: keeping k of n (a fall of a tenth at most) passes, k - 1 FAILs.
n=$(jq '.champions | length' "$tmp/before/styles.json")
k=$(((n * 90 + 99) / 100))
for keep in "$k" "$((k - 1))"; do
  fresh
  jqa styles.json ".champions |= (to_entries | .[:$keep] | from_entries) | .version += 1"
  icons_v "$(jq .version "$tmp/after/styles.json")"
  if ((keep == k)); then
    expect_pass "the list's champions down to $keep of $n" files
  else
    expect_fail "the list's champions down to $keep of $n" 7 files
  fi
done
# Every entry stays but most go blank: guard 7 counts each part's champions, not just the entries.
# Cooldowns blank as the build writes them: every ability key there, each with no ranks.
fresh
jqa styles.json '.champions |= map_values(.paths = [] | .starts = [] | .builds = [] | .roles = []
  | .core_items = [] | .cooldowns = {"q": [], "w": [], "e": [], "r": []} | .wod = [] | .fourth = []
  | .destiny = [])
  | .version += 1'
icons_v "$(jq .version "$tmp/after/styles.json")"
expect_fail "every champion's parts blank" 7 files
out=$(files || true)
for part in roles core_items cooldowns builds wod paths fourth starts destiny; do
  n=$(jq "[.champions[] | select((.$part // []) | if type == \"object\" then [.[] | arrays[]] else . end
    | length > 0)] | length" "$tmp/before/styles.json")
  # A part no champion has yet (a list from before it) stays at 0, a PASS.
  if ((n == 0)); then
    want="PASS 7 counts: styles.json champions with $part 0 -> 0"
  else
    want="FAIL 7 counts: styles.json champions with $part fell from $n to 0 (more than 25%)"
  fi
  if grep -qxF "$want" <<<"$out"; then ok; else not_ok "the line names $part" "$out"; fi
done
# The edge, from the list's own count: paths kept by k of the n champions with paths (a fall of a
# quarter at most) passes, k - 1 FAILs. Only champions with paths count toward the k kept.
n=$(jq '[.champions[] | select((.paths // []) | length > 0)] | length' "$repo/data/styles.json")
k=$(((n * 75 + 99) / 100))
for keep in "$k" "$((k - 1))"; do
  fresh
  jqa styles.json ".champions |= (to_entries | [foreach .[] as \$e (0;
    . + (if ((\$e.value.paths // []) | length) > 0 then 1 else 0 end);
    if . <= $keep then \$e else (\$e | .value.paths = []) end)] | from_entries) | .version += 1"
  icons_v "$(jq .version "$tmp/after/styles.json")"
  if ((keep == k)); then
    expect_pass "paths kept by $keep of $n champions" files
  else
    expect_fail "paths kept by $keep of $n champions" 7 files
  fi
done
# A part the list before didn't have (starts, before 16.24) is new, not a fall. One version down
# before, so guard 3 sees the after side go up.
fresh
jqb styles.json '.champions |= map_values(del(.starts)) | .version -= 1'
expect_pass "starts new in this list" files
n=$(jq '[.champions[] | select((.starts // []) | length > 0)] | length' "$tmp/after/styles.json")
want="PASS 7 counts: styles.json champions with starts 0 -> $n"
out=$(files || true)
if grep -qxF "$want" <<<"$out"; then ok; else not_ok "a new part counts from 0" "$out"; fi
# Destiny's items (16.24): per champion [id, rate, built, best], best = AramMeta's pick. Today's data
# has none, so each case writes them. destf <champions with destiny> <of them with a best entry>.
destf() {
  echo ".champions |= (to_entries | to_entries | map(.key as \$i | .value | .value.destiny = [[7, 0.5, true, (\$i < $2)]]
    | if \$i < $1 then . else (.value |= del(.destiny)) end) | from_entries)"
}
# destiny_case <before: with> <before: best> <after: with> <after: best>: a fresh pair, the after
# list one version up (with its icons).
destiny_case() {
  fresh
  jqb styles.json "$(destf "$1" "$2")"
  jqa styles.json "$(destf "$3" "$4") | .version += 1"
  icons_v "$(jq .version "$tmp/after/styles.json")"
}
bestrow="7 counts: styles.json champions with an AramMeta Destiny item"
n=$(jq '.champions | length' "$repo/data/styles.json")
low=$((n * 70 / 100))
# AramMeta's picks fall 30 % (the champions keep their Destiny items): a WARN, not a FAIL.
destiny_case "$n" "$n" "$n" "$low"
expect_warn "AramMeta's picks down 30 %" 7 files
if grep -qxF "WARN $bestrow fell from $n to $low (more than 25%)" <<<"$(files)"; then ok; else not_ok "the WARN names the fall" "$(files)"; fi
# A fall to 0 from more than 0.
destiny_case "$n" "$n" "$n" 0
expect_warn "AramMeta's picks gone" 7 files
# The same count: a PASS, and no warning.
destiny_case "$n" "$n" "$n" "$n"
expect_quiet "AramMeta's picks the same" 7 files
if grep -qxF "PASS $bestrow $n -> $n" <<<"$(files)"; then ok; else not_ok "the PASS names the count" "$(files)"; fi
# Champions with Destiny items fall 30 %: a content part, so a FAIL.
destiny_case "$n" "$n" "$low" "$low"
expect_fail "champions with Destiny items down 30 %" 7 files
if grep -qxF "FAIL 7 counts: styles.json champions with destiny fell from $n to $low (more than 25%)" <<<"$(files || true)"; then ok; else not_ok "the FAIL names destiny" "$(files || true)"; fi
# An old list without the field (0 before and after, whatever data/ carries): PASS on both rows.
destiny_case 0 0 0 0
out=$(files)
if grep -qxF "PASS $bestrow 0 -> 0" <<<"$out" && grep -qxF "PASS 7 counts: styles.json champions with destiny 0 -> 0" <<<"$out"; then ok; else not_ok "an old list without destiny" "$out"; fi
# The first build that writes destiny: 0 -> many is a PASS on both rows, no warning.
destiny_case 0 0 "$n" "$n"
expect_quiet "the first list with Destiny items" 7 files
out=$(files)
if grep -qxF "PASS $bestrow 0 -> $n" <<<"$out" && grep -qxF "PASS 7 counts: styles.json champions with destiny 0 -> $n" <<<"$out"; then ok; else not_ok "0 to many passes both rows" "$out"; fi
# A count that isn't a whole number FAILs, naming its side; a bad before side doesn't shift the after one.
fresh
n=$(jq '.champions | length' "$tmp/before/styles.json")
st=$(jq '.styles | length' "$tmp/before/styles.json")
tr=$(jq '[(.traps // {})[] | length] | add // 0' "$tmp/before/styles.json")
jqa styles.json '.champions = true | .version += 1'
icons_v "$(jq .version "$tmp/after/styles.json")"
files_out
saw "the FAIL names the after side" fail "FAIL 7 counts: styles.json .champions | length isn't a whole number ($n -> none)"
# The counts beside it still read, and the run goes on past it.
saw "the list's other counts still read" fail "PASS 7 counts: styles.json .styles | length $st -> $st"
saw "the list's count after champions still reads" fail "PASS 7 counts: styles.json trap augments $tr -> $tr"
saw "the run goes on past a count that isn't a number" fail "PASS 7 counts: every hand style is in styles.json"
# Each part's line names the after side too, with no count shifted into another part's place.
n=$(jq '[.champions[] | select((.paths // []) | length > 0)] | length' "$tmp/before/styles.json")
saw "the parts' FAIL names the after side" fail "FAIL 7 counts: styles.json champions with paths isn't a whole number ($n -> none)"
fresh
t=$(jq '.tiers | length' "$tmp/after/starter.json")
c=$(jq '.champions | length' "$tmp/after/starter.json")
a=$(jq '.augments | length' "$tmp/after/starter.json")
jqb starter.json '.tiers = true'
files_out
saw "the FAIL names the before side" fail "FAIL 7 counts: starter.json .tiers | length isn't a whole number (none -> $t)"
saw "the pack count before tiers still reads" fail "PASS 7 counts: starter.json .champions | length $c -> $c"
saw "the pack count after tiers still reads" fail "PASS 7 counts: starter.json .augments | length $a -> $a"
# An old pack that doesn't read at all: every pack count is none on its side. (Guard 6 stops an after
# file that doesn't parse first, so only the before side gets here.)
fresh
c=$(jq '.champions | length' "$tmp/after/starter.json")
echo '{' >"$tmp/before/starter.json"
files_out
saw "an unreadable old pack: its counts are none" fail "FAIL 7 counts: starter.json .champions | length isn't a whole number (none -> $c)"
# An old pack of two JSON documents gives a line of counts for each: none on its side too.
fresh
jq -c . "$tmp/before/starter.json" >"$tmp/x.json"
cat "$tmp/x.json" "$tmp/x.json" >"$tmp/before/starter.json"
files_out
saw "an old pack of two documents: its counts are none" fail "FAIL 7 counts: starter.json .champions | length isn't a whole number (none -> $c)"
fresh
jqa starter.json '.tiers |= with_entries(select(.key | tonumber % 5 != 0))'
expect_fail "a fifth of the tier rows gone" 7 files
fresh
jqb starter.json '.champion_rates = ([range(1; 11)] | map({key: tostring, value: 5000}) | from_entries)'
jqa starter.json '.champion_rates = ([range(1; 9)] | map({key: tostring, value: 5000}) | from_entries)'
expect_fail "a fifth of the champion win rates gone" 7 files
# Spell pairs: the starter's .spells is a pack count (a fall of over a tenth FAILs).
fresh
s=$(jq '.spells | length' "$tmp/before/starter.json")
jqa starter.json '.spells |= with_entries(select(.key | tonumber % 5 != 0))'
files_out
saw "a fifth of the spell pairs gone" fail "FAIL 7 counts: starter.json .spells | length fell from $s to $(jq '.spells | length' "$tmp/after/starter.json") (more than 10%)"
# Traps: styles.json .traps (champion -> augment ids), counted as augments.
# traps_case <before> <after>: a fresh pair with that many traps (one a champion), the after list one up.
trapf() { echo ".traps = ([range(0; $1)] | map({key: tostring, value: [1]}) | from_entries)"; }
traps_case() {
  fresh
  jqb styles.json "$(trapf "$1")"
  jqa styles.json "$(trapf "$2") | .version += 1"
  icons_v "$(jq .version "$tmp/after/styles.json")"
  files_out
}
traprow="7 counts: styles.json trap augments"
traps_case 20 14
saw "traps down 30 % WARN" pass "WARN $traprow fell from 20 to 14 (more than 25%)"
traps_case 20 15
saw "traps down 25 % PASS" pass "PASS $traprow 20 -> 15"
traps_case 20 0
saw "traps gone FAIL" fail "FAIL $traprow fell from 20 to 0 (arammayhem's trap label moved, or its combos file read empty)"
traps_case 5 0
saw "five traps gone FAIL" fail "FAIL $traprow fell from 5 to 0 (arammayhem's trap label moved, or its combos file read empty)"
traps_case 4 0
saw "four traps gone only WARNs" pass "WARN $traprow fell from 4 to 0 (more than 25%)"
traps_case 5 1
saw "five traps down to one only WARNs" pass "WARN $traprow fell from 5 to 1 (more than 25%)"
fresh
jqb styles.json 'del(.traps)'
jqa styles.json 'del(.traps) | .version += 1'
icons_v "$(jq .version "$tmp/after/styles.json")"
files_out
saw "a list without traps" pass "PASS $traprow 0 -> 0"
fresh
n=$(jq '[(.traps // {})[] | length] | add // 0' "$tmp/before/styles.json")
jqa styles.json '.traps = true | .version += 1'
icons_v "$(jq .version "$tmp/after/styles.json")"
files_out
saw "traps not a map FAIL" fail "FAIL $traprow isn't a whole number ($n -> none)"
fresh
jqb styles.json '.traps = true'
jqa styles.json '.version += 1'
icons_v "$(jq .version "$tmp/after/styles.json")"
files_out
saw "old traps not a map FAIL" fail "FAIL $traprow isn't a whole number (none -> $n)"
fresh
jqa styles.json '.styles |= map(select(.id != "archmage-loop")) | .version += 1'
icons_v "$(jq .version "$tmp/after/styles.json")"
expect_fail "a hand style missing" 7 files
fresh
jqa reasons.json '.strong = {} | .version += 1'
expect_fail "most card lines gone" 7 files

fresh
jqb styles.json '.styles |= .[:100]'
expect_fail "the play styles more than doubling" 7 files
fresh
# Just under half of the list's own count before, all of it after.
jqb styles.json '.champions |= (to_entries | .[: (length / 2 | floor) - 1] | from_entries)'
expect_fail "the list's champions more than doubling" 7 files
if grep -q '^FAIL 7 counts: styles.json .champions | length rose from ' <<<"$(files)"; then
  ok
else
  not_ok "the doubling FAIL names the list's champions" "$(files)"
fi
fresh
jqb reasons.json '.strong = {} | .weak = {}'
expect_fail "the card lines more than doubling" 7 files

fresh
jqa starter.json '.aramhex_seq -= 1'
expect_fail "the AramHex seq going back" 8 files
fresh
jqa starter.json '.aramhex_seq += 101'
expect_fail "an AramHex seq 101 up (a typo)" 8 files
fresh
jqa starter.json '.aramhex_seq += 100 | .version = (.version // 0) + 1'
expect_pass "an AramHex seq exactly 100 up" files
fresh
jqa starter.json '.patch = "16.9"'
expect_fail "the patch going back (16.23 -> 16.9)" 8 files
fresh
jqa starter.json '.patch = "16.100" | .version = (.version // 0) + 1'
expect_pass "the patch going forward (16.23 -> 16.100)" files

styles=$(jq '.styles | length' "$repo/data/styles.json")
# A new field changes every champion, plus some styles (v0.6.0: 184 of 435): a WARN, no FAIL.
# A third of the styles keeps it over 40% of the entries while there are under 9 styles a champion.
fresh
k=$((styles / 3))
jqa styles.json ".champions |= with_entries(.value.note = \"x\") | .styles |= (.[:$k] | map(.play = \"x\")) + .[$k:]"
jqa styles.json '.version += 1'
icons_v "$(jq .version "$tmp/after/styles.json")"
expect_warn "every champion and a third of the styles changed at once" 12 files
# Half the old styles may change; one more is a FAIL.
for k in $((styles / 2)) $((styles / 2 + 1)); do
  fresh
  jqa styles.json ".styles |= (.[:$k] | map(.play = \"x\")) + .[$k:] | .version += 1"
  icons_v "$(jq .version "$tmp/after/styles.json")"
  if ((k * 2 > styles)); then
    expect_fail "$k of $styles styles changed at once" 12 files
  else
    expect_pass "$k of $styles styles changed at once" files
  fi
done
# New styles don't count against the old ones; a renamed style counts once, as removed. The
# renames skip the hand styles, which come first (guard 7 would FAIL on a renamed one).
fresh
# Guard 7 FAILs a list that more than doubles, so the new ones stop at exactly as many as there were.
jqa styles.json '.styles += (.styles | map(.id += "-new")) | .version += 1'
icons_v "$(jq .version "$tmp/after/styles.json")"
expect_pass "as many new styles as there were" files
for k in $((styles / 2)) $((styles / 2 + 1)); do
  fresh
  jqa styles.json ".styles |= .[:$hand] + (.[$hand:$((hand + k))] | map(.id += \"-new\")) + .[$((hand + k)):] | .version += 1"
  icons_v "$(jq .version "$tmp/after/styles.json")"
  if ((k * 2 > styles)); then
    expect_fail "$k of $styles styles renamed" 12 files
  else
    expect_pass "$k of $styles styles renamed" files
  fi
done

fresh
jqa tags.auto.json '.["1001"] = ["/home/runner/work"]'
expect_fail "a local path in the data" 13 files

fresh
jqa tags.auto.json '.["1001"] = ["C:\\Users\\runner"]'
expect_fail "a Windows home path in the data" 13 files

fresh
jqa tags.auto.json '.["1001"] = ["/Users/runner"]'
expect_fail "a macOS home path in the data" 13 files

fresh
jqa tags.auto.json '.["1001"] = ["/tmp/augur-build"]'
expect_fail "a /tmp/ path in the data" 13 files

# The machine's user and host name: stand-ins through GUARD_USER and GUARD_HOST (the guard reads
# the real ones at run time when these are unset). Never the real names here: the repo is public.
for word in augurstandin standinhost; do
  fresh
  jqa tags.auto.json ".[\"1001\"] = [\"x $word y\"]"
  GUARD_USER=augurstandin GUARD_HOST=standinhost expect_fail "a machine name in the data ($word)" 13 files
done
fresh
GUARD_USER=augurstandin GUARD_HOST=standinhost expect_pass "no machine name in unchanged data" files

# --- message mode ---
fresh
expect_pass "a message for unchanged lists" "$guards" message "$tmp/before" "$tmp/after"
msg=$("$guards" message "$tmp/before" "$tmp/after" || true)
patch=$(jq -r .patch "$repo/data/starter.json")
seq=$(jq -r .aramhex_seq "$repo/data/starter.json")
want="Data: refresh for patch $patch (AramHex seq $seq)"
if [[ $msg == "$want" ]]; then ok; else not_ok "one-line message" "$msg"; fi
new_list
jqa reasons.json '.version += 1'
msg=$("$guards" message "$tmp/before" "$tmp/after" || true)
sv=$(jq .version "$tmp/after/styles.json")
rv=$(jq .version "$tmp/after/reasons.json")
want=$(printf '%s\n\nstyles v%s, reasons v%s' "Data: refresh for patch $patch (AramHex seq $seq)" "$sv" "$rv")
if [[ $msg == "$want" ]]; then ok; else not_ok "message with moved versions" "$msg"; fi
# A build whose only change is the record of its inputs says so; with any other change too, or with no
# record before it, the message is as it was. Under a German locale too (diff's own line is matched).
fresh
printf '{"inputs": "%s"}\n' "$(printf 'b%.0s' {1..64})" >"$tmp/after/sources/inputs.json"
msg=$("$guards" message "$tmp/before" "$tmp/after" || true)
want=$(printf '%s\n\n%s' "Data: refresh for patch $patch (AramHex seq $seq)" "Only sources/inputs.json changed.")
if [[ $msg == "$want" ]]; then ok; else not_ok "message for a record-only change" "$msg"; fi
# grep reads the whole list: with -q it can stop first, and under pipefail locale's broken pipe would skip the case.
if locale -a 2>/dev/null | grep -x 'de_DE.utf8' > /dev/null; then
  msg=$(LANGUAGE=de LC_ALL=de_DE.utf8 "$guards" message "$tmp/before" "$tmp/after" || true)
  if [[ $msg == "$want" ]]; then ok; else not_ok "message for a record-only change, German locale" "$msg"; fi
else
  echo "note: no de_DE.utf8 locale here, so the diff-locale check proves nothing on this machine"
fi
new_list
msg=$("$guards" message "$tmp/before" "$tmp/after" || true)
want=$(printf '%s\n\nstyles v%s' "Data: refresh for patch $patch (AramHex seq $seq)" "$(jq .version "$tmp/after/styles.json")")
if [[ $msg == "$want" ]]; then ok; else not_ok "the record and the list changed: no record-only line" "$msg"; fi
fresh
rm "$tmp/before/sources/inputs.json"
msg=$("$guards" message "$tmp/before" "$tmp/after" || true)
if [[ $msg == "Data: refresh for patch $patch (AramHex seq $seq)" ]]; then ok; else not_ok "a new record is not record-only" "$msg"; fi

# --- paths mode, in a throwaway repo ---
g() {
  git -C "$tmp/repo" -c user.name=test -c user.email=test@example.invalid \
    -c commit.gpgsign=false -c core.hooksPath=/dev/null "$@"
}
rm -rf "$tmp/repo"
mkdir -p "$tmp/repo"
cp -R "$repo/data" "$tmp/repo/data"
echo readme >"$tmp/repo/README.md"
g init -q
g add -A
g commit -q -m base
base=$(g rev-parse HEAD)
paths() { (cd "$tmp/repo" && "$guards" paths "$base"); }
expect_pass "nothing changed" paths
jq '.version += 1' "$tmp/repo/data/reasons.json" >"$tmp/x.json"
mv "$tmp/x.json" "$tmp/repo/data/reasons.json"
expect_pass "only data/ changed" paths
g commit -q -am "data"
expect_pass "only data/ changed, committed" paths
echo more >>"$tmp/repo/README.md"
expect_fail "a file outside data/ changed" 5 paths
g checkout -q -- README.md
echo x >"$tmp/repo/notes.txt"
expect_fail "a new file outside data/" 5 paths
paths_from_data() { (cd "$tmp/repo/data" && "$guards" paths "$base"); }
expect_fail "a new file outside data/, run from data/" 5 paths_from_data
rm "$tmp/repo/notes.txt"
rm "$tmp/repo/data/tags.edits.json"
expect_fail "a deleted data file" 4 paths
g checkout -q -- data
g mv README.md data/README.md
expect_fail "a file moved into data/" 4 paths

echo "data-guards-test: $passed passed, $failed failed"
[[ $failed == 0 ]]
