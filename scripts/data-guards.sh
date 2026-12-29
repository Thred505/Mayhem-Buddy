#!/usr/bin/env bash
# Guards for a data refresh: the rebuilt data/ against the copy it replaces.
#   data-guards.sh files <before-dir> <after-dir>    sizes, versions, counts, hand files, local paths
#   data-guards.sh paths <base-rev>                  only data/ differs from <base-rev>, nothing deleted
#   data-guards.sh message <before-dir> <after-dir>  the commit message for the new data
# Each check prints a PASS, WARN or FAIL line; any FAIL exits 1, a WARN doesn't.
# Tests: bash scripts/data-guards-test.sh
#
# A refresh, by hand, once a patch: a week or two into it, once its stats have settled.
#   1. From the repo root, branch from main in a worktree of its own, and work there:
#        git fetch origin && git worktree add .worktrees/data-<patch> -b data/<patch> origin/main
#        cd .worktrees/data-<patch> && base=$(git rev-parse HEAD)
#   2. Keep the old data/ for the comparisons:  before=$(mktemp -d)/data && cp -r data "$before"
#      Forgot, and the build already ran? Take it from git instead:
#        before=$(mktemp -d)/data && git archive "$base" data | tar -x -C "$(dirname "$before")"
#   3. Rebuild from every source:  cargo run --release -p augur-data -- build
#      Then record what it was built from, as the Data workflow's build does (its check compares main's
#      inputs with it):  python3 -I scripts/data-action.py inputs --write data/sources/inputs.json
#      A failed build leaves data/ as it was, except sources/aramkit.json, which it keeps so the
#      next build resumes. Run it again.
#      "ARAMKit …: … Its format may have changed" stops the build: compare a champion file of
#      ARAMKit's by hand. If ARAMKit really has this little, delete data/sources/aramkit.json and
#      build again.
#      AramHex "… has a win rate of …; not taking it": the seq's own file is bad. Wait for
#      AramHex's next seq.
#      "CommunityDragon champion files: only … read with spell tags (…; a renamed field?)" stops the
#      build: compare one champion file with what crates/augur-data/src/bins.rs reads, and fix the
#      reader in a reviewed commit of its own on main. With only "N not found" in the brackets,
#      CommunityDragon lacks the files: wait a day.
#      "Data Dragon's item.json: … a stat may have been renamed" stops it the same way: compare
#      item.json's stats keys with what crates/augur-data/src/items.rs reads.
#      "Data Dragon is on X and CommunityDragon on Y" stops it too: wait a day, or pass
#      --patch-mix and say so in the hand-over.
#      A "Card text changed: <style id> (…)" line means that style ships its card names in place
#      of its tip (guard 14 WARNs). Re-read those cards (target/card-text.md) against the style's
#      play and why in data/styles.edits.json, fix the play or why there if needed, and run
#        cargo run --release -p augur-data -- texts --confirm <style id>
#      in a reviewed commit of its own on main (the record is a hand file: guard 5 FAILs a
#      refresh that changes it). Once that commit is on origin/main, remove this worktree and its
#      branch, then start again from step 1.
#      "… deals ad damage, but items.ad is empty …" (or ap) stops the build: the hand file needs
#      both lists. Fix data/styles.edits.json in a reviewed commit of its own on main first (guard
#      5 FAILs a hand-file change inside a refresh), then start again from step 1 as below.
#      A "no champion it names is offered any of its core cards" error stops the build: skip that
#      champion (overrides.<Champion>.skip in data/styles.edits.json) in a reviewed commit of its
#      own on main, then start again from step 1 in the same way.
#   4. Guards, with their output kept for the reviewer:
#        { scripts/data-guards.sh files "$before" data && scripts/data-guards.sh paths "$base"; } |
#          tee "$(dirname "$before")/guards.txt"
#      A FAIL stops the refresh: find the cause and fix it in a reviewed commit of its own, then
#      rebuild. A WARN goes to the reviewer with the summary. The reviewer reads every WARN. A
#      "14 held tips" WARN names styles shipping without their tip: step 3 was missed, so the
#      refresh goes back to step 3. Guard 7 also FAILs when the champions with any one part (paths,
#      starts, builds...) fall by more than a quarter, though every entry stays, and when the trap
#      augments fall to 0 from 5 or more (a fall of over a quarter only WARNs).
#   5. Tests:  cargo test --workspace
#      Some of them read the shipped data/: every build, first item, starting item, item path and
#      4th item has a name and an icon (first items, paths and 4th items also finished-item gold);
#      damage comes from the main build; no play style lists boots; and on the shipped list Weapon
#      of Destiny leads and buying a path's items keeps the tracker's first row on a path that
#      holds them; every hand style has its cards confirmed (sources/card-text.json) and its
#      words pass the build's checks; and on the shipped cooldowns an Archmage loop never shows 50
#      haste more than another pair it could loop. Alone:
#        cargo test -p augur-data the_shipped
#        cargo test -p augur-core -- on_the_shipped_list the_built_in_play_styles_list_no_boots
#      When any test fails on the new data (a build that flaps, a champion without its items),
#      stop and send the reviewer the champion and the items. Never loosen or skip a test.
#   6. Summary:  python3 -I scripts/data-summary.py "$before" data > "$(dirname "$before")/summary.txt"
#      Read it. A PROBLEM line stops the refresh like a FAIL.
#   7. One commit:  scripts/data-guards.sh message "$before" data > "$(dirname "$before")/message.txt"
#        git add data && git commit -F "$(dirname "$before")/message.txt"
#   8. Send the branch tip, guards.txt and summary.txt for review. The reviewer runs the
#      push gates and pushes; every Augur takes the new list, icons and card reasons at its next start.
#
# Rolling back a bad push. Augur takes a file only when its version is higher than the copy it has,
# so the last good files must come back one version above the bad ones.
#   0. Set the repository variable DATA_AUTOPUBLISH to false, and cancel any Data run in progress
#      (Actions tab): the Data workflow must not publish over the rollback.
#   1. Branch from main (it has the bad data) as in step 1 above, but as .worktrees/rollback-<patch>
#      on data/rollback-<patch>: the refresh's own branch may still be there.
#   2. Keep main's copy and the last good copy, then bring back the last good files:
#        bad=$(mktemp -d) && git archive "$base" data | tar -x -C "$bad"
#        good=$(mktemp -d) && git archive <good-commit> data | tar -x -C "$good"
#        git checkout <good-commit> -- data
#      The hand files (styles.edits.json, tags.edits.json, sources/card-text.json),
#      sources/aramkit.json and sources/inputs.json go back too: re-apply hand edits made since
#      <good-commit> after the rollback commit (step 7), in a commit of their own (they reach
#      styles.json at the next refresh's build; leave out one that caused the bad data). A file the
#      bad push added stays: git rm it. Except sources/card-text.json and sources/inputs.json: a
#      <good-commit> from before them has none, so keep main's and cp it into "$good/data" before
#      step 4 (the build and the tests need card-text.json; set inputs.json to {"inputs": ""} so the
#      next check builds once).
#      git checkout <good-commit> -- data also brings back the good commit's starter.json, so the
#      tiers go back too. When only the list is bad, restore only the bad files.
#      Augur refuses a play-style list or card reasons that keep under a quarter of the styles or
#      lines it holds, and newer Augurs a list under a quarter of its champions. Guard 7 FAILs a
#      publish that more than doubles them, so a rollback over one or two publishes stays inside
#      that (each publish at most doubles, so two give exactly a quarter). A change that would more
#      than double the styles, champions or card lines goes out in two publishes. A deliberate
#      rebuild that cuts more than three quarters reaches players only with a new app (its built-in
#      list).
#   3. Raise the versions above what main published, once (a second run raises them again):
#        cargo run --release -p augur-data -- bump
#   4. Guards against the good copy, so only the versions differ (the bad copy's patch and AramHex
#      seq may be newer):
#        scripts/data-guards.sh files "$good/data" data && scripts/data-guards.sh paths "$base"
#      A file removed with git rm in step 2 makes paths FAIL 4, naming only that file: expected.
#      Guard 3 WARNs "more than one up" for each rewritten file (bump goes one above what was
#      published); expected.
#      Then the versions against main's copy, the one installed apps hold:
#        scripts/data-guards.sh files "$bad/data" data | grep ' 3 version'
#      It must print four lines, all PASS (its other checks may FAIL: the patch or seq going back).
#      A FAIL means bump didn't run or didn't work, and no installed Augur would take the files.
#      bump keeps a file's version ("matches HEAD: stays at v<n>") only when it isn't below main's;
#      a file that matches main's but sits below it goes one above as well, so guard 3 passes for
#      every file bump raised. A file it kept is main's content at main's version: if guard 3 still
#      FAILs it ("changed but is v<n> (was v<n>)"), it is only in an older build's layout; take
#      main's copy (git checkout "$base" -- data/styles.json data/icons.bin, data/reasons.json or
#      data/starter.json) and check again.
#      No lines? The check stopped at guard 4 or 5: one copy has a file the other lacks. Make
#      "$bad/data" match (rm the file you git rm'd, cp the one the checkout brought back).
#   5. cargo test --workspace (the shipped-data tests too, as in the refresh's step 5). Data an older
#      build wrote can also fail shipped-data tests that main added with a newer build, as the
#      Weapon of Destiny and starting-item tests do for data from before ARAMKit digest rule 6; the
#      push gates run them too. When one fails, stop and send the reviewer the failing tests and
#      the two copies' rules, the good one's first:
#        jq .rule "$good/data/sources/aramkit.json" "$bad/data/sources/aramkit.json"
#   6. Summary against main's copy, before the commit:
#        python3 -I scripts/data-summary.py "$bad/data" data > "$bad/summary.txt"
#      Read it. A PROBLEM line stops the rollback like a FAIL. When the data you roll back to was
#      built with an older ARAMKit digest rule (the jq line in step 5), exactly one PROBLEM line is
#      expected: "the ARAMKit digest's rule doesn't go back". Any other PROBLEM, or that line on a
#      rollback that doesn't cross a rule change, stops the rollback. The next refresh then reads
#      all of ARAMKit again, not only what changed: expected, just slower.
#   7. One commit, then send the tip and summary.txt for review as in the refresh's step 8 above:
#        git add data && git commit -m "Data: back to the data from <good-commit>, above main's versions"
#   8. Once the rollback is on main and the cause of the bad data is fixed, set DATA_AUTOPUBLISH back
#      to true.
set -euo pipefail

# Limits. Change them only in a reviewed commit. Sizes with the item paths (patch 16.23, AramHex
# seq 25): styles.json 317356 bytes, icons.bin 754162, reasons.json 216859, starter.json 249533,
# tags.auto.json 18988, sources/aramkit.json 179661; sources/card-text.json 757 with archmage-loop
# alone (about 150 bytes a confirmed card).
# The build itself refuses a list over 1.5 MiB (augur-data's MAX_LIST_BYTES). Augur takes a list up
# to 2 MiB; Augur before 0.6.0 refuses one over 512 KiB and keeps its old data, so a list past that
# WARNs.
# STYLES_FAIL_PCT counts the old styles a refresh removes or changes; new styles don't count, and
# a renamed one counts once. Refreshes so far (same patch 16.23 only): 2.8% and 0.8%. Raise it only
# in a reviewed commit, for a deliberate rebuild of the styles: on main first (the paths guard
# fails a refresh branch that changes anything outside data/), and back down after that rebuild.
STYLES_CAP=$((2 * 1024 * 1024)) # MAX_STYLES_BYTES
STYLES_OLD_CAP=$((512 * 1024))  # what Augur before 0.6.0 takes
ICONS_CAP=$((2 * 1024 * 1024))  # MAX_ICONS_BYTES
REASONS_CAP=$((1024 * 1024))    # MAX_REASONS_BYTES
STARTER_CAP=$((1024 * 1024))
STARTER_GROWTH_PCT=150 # starter.json may grow to this share of its old size
TAGS_CAP=$((256 * 1024))
ARAMKIT_CAP=$((256 * 1024))
PACK_DROP_PCT=10     # champions (the pack's and the list's), champions with tiers, augments, champion win rates,
                     # spell pairs
STYLES_DROP_PCT=30   # styles in the list
REASONS_DROP_PCT=30  # card lines
# The list keeps an entry for every champion even when its parts go blank, so guard 7 also counts, per
# part, the champions that have it: a fall of more than CONTENT_DROP_PCT FAILs (the largest so far:
# wod's 6%). A real fall past it means raising it in a reviewed commit on main first: the paths guard
# FAILs a refresh branch that changes scripts/.
CONTENT_DROP_PCT=25
CONTENT_PARTS=(roles core_items cooldowns builds wod paths fourth starts destiny)
# The counts guard 7 reads from each file, one jq run a file a side (counts_in). The lines below take
# them by place, so a new count goes at the end.
PACK_COUNTS=('.champions | length' '.tiers | length' '.augments | length' '.champion_rates | length'
  '.spells | length')
LIST_COUNTS=('.styles | length' '.champions | length'
  '[.champions[] | select((.destiny // []) | any(.[3]))] | length' '[(.traps // {})[] | length] | add // 0')
# arammayhem's trap labels (styles.json .traps): a fall of more than CONTENT_DROP_PCT WARNs (a notice; the
# list is hand-kept upstream). A fall to 0 from TRAPS_GONE_FROM or more FAILs: the label most likely moved.
TRAPS_GONE_FROM=5
STYLES_CHANGE_PCT=40 # share of the list's entries (styles and champions) that changes without a WARN
STYLES_FAIL_PCT=50   # share of the old styles removed or changed before a FAIL (refreshes: under 3%)
VERSION_FAIL_JUMP=100 # a version this far above the old one is a typo: FAIL (more than one up WARNs)
SEQ_FAIL_JUMP=100      # the same for the AramHex seq
# Every card line Augur shows, as augur-core's Reasons::line_count counts them.
REASON_LINES='[(.strong[], .weak[] | length), (.pairs[][] | length), (.feeds[] | length)] | add // 0'
HAND_FILES=(styles.edits.json tags.edits.json sources/card-text.json)

failed=0
pass() { printf 'PASS %s\n' "$1"; }
warn() { printf 'WARN %s\n' "$1"; }
fail() {
  printf 'FAIL %s\n' "$1"
  failed=1
}
bytes() { wc -c <"$1" | tr -d ' '; }
listed() { paste -sd ' ' - <<<"$1"; }
# either <check> <what> <found>: FAIL naming what was found, or PASS when nothing was.
either() { if [[ -n $3 ]]; then fail "$1: $2: $(listed "$3")"; else pass "$1"; fi; }
is_number() { [[ $1 =~ ^[0-9]+$ ]]; }

# cap <file> <limit> [<warn size> <why>]: FAIL over the limit; WARN, saying why, over the warn size.
cap() {
  local n
  n=$(bytes "$after/$1")
  if ((n > $2)); then
    fail "2 size: $1 is $n bytes, over $2"
  elif (($# > 2)) && ((n > $3)); then
    warn "2 size: $1 is $n bytes, over $3: $4"
  else
    pass "2 size: $1 $n bytes (cap $2)"
  fi
}

# version_up <file> [<old default>]: a changed file must carry a higher version. starter.json from before
# versions has none: its old version reads as the default given (0); a new copy without one still fails.
version_up() {
  local old new
  # An old copy that doesn't read is "none": the run goes on, and guard 7 reports the file.
  old=$(jq -r --arg d "${2:-}" 'if has("version") then .version elif $d != "" then ($d | tonumber) else null end' "$before/$1") || old=none
  new=$(jq -r '.version' "$after/$1")
  # A file with a default that didn't change passes whatever it carries: today's unversioned pack.
  if [[ -n ${2:-} ]] && cmp -s "$before/$1" "$after/$1"; then
    pass "3 version: $1 unchanged at v$old"
    return
  fi
  if ! is_number "$old" || ! is_number "$new"; then
    fail "3 version: $1 has no whole-number version (v$old -> v$new)"
  elif cmp -s "$before/$1" "$after/$1"; then
    pass "3 version: $1 unchanged at v$new"
  elif ((new > old + VERSION_FAIL_JUMP)); then
    fail "3 version: $1 v$old -> v$new is more than $VERSION_FAIL_JUMP up (a typo?); every installed Augur would then wait for a higher one"
  elif ((new > old + 1)); then
    warn "3 version: $1 v$old -> v$new is more than one up"
  elif ((new > old)); then
    pass "3 version: $1 v$old -> v$new"
  else
    fail "3 version: $1 changed but is v$new (was v$old), so no installed Augur would take it"
  fi
}

# icons.bin: magic "AUGI", then the list version as 8 little-endian bytes.
icons_version() { od -An -t u8 -j 4 -N 8 "$1" | tr -d ' '; }

# drop <label> <old> <new> <pct>: fails when new is more than pct% below old, or when either count
# isn't a whole number (`count` and `counts_in` give "none" when a filter gives none).
drop() {
  if ! is_number "$2" || ! is_number "$3"; then
    fail "7 counts: $1 isn't a whole number ($2 -> $3)"
  elif (($3 * 100 < $2 * (100 - $4))); then
    fail "7 counts: $1 fell from $2 to $3 (more than $4%)"
  else
    pass "7 counts: $1 $2 -> $3"
  fi
}

# soft_drop <label> <old> <new> <pct>: drop's test, as a WARN. A count that isn't a whole number
# is the hard counts' to FAIL.
soft_drop() {
  if ! is_number "$2" || ! is_number "$3"; then
    return 0
  elif (($3 * 100 < $2 * (100 - $4))); then
    warn "7 counts: $1 fell from $2 to $3 (more than $4%)"
  else
    pass "7 counts: $1 $2 -> $3"
  fi
}

# grow <what> <old> <new>: FAIL when <new> is more than twice <old>. Augur refuses a newer list or
# card reasons that keep under a quarter of its own, so a publish must never more than double:
# a rollback over one or two publishes (each at most doubles; two give exactly a quarter) stays
# inside what Augur takes. A change that would more than double goes out in two publishes. A count
# that isn't a whole number is drop's to FAIL.
grow() {
  if ! is_number "$2" || ! is_number "$3"; then
    return 0
  fi
  if (($2 > 0 && $3 > 2 * $2)); then
    fail "7 counts: $1 rose from $2 to $3 (more than double; its rollback would fall under what Augur takes)"
  fi
}

# patch_at_least <old> <new>: "16.23" style, compared part by part as numbers.
patch_at_least() {
  local o1 o2 n1 n2
  IFS=. read -r o1 o2 _ <<<"$1"
  IFS=. read -r n1 n2 _ <<<"$2"
  if ! { is_number "$o1" && is_number "$o2" && is_number "$n1" && is_number "$n2"; }; then
    return 1
  fi
  ((n1 > o1 || (n1 == o1 && n2 >= o2)))
}

files_mode() {
  before=$1
  after=$2
  local listing_b listing_a f
  listing_b=$(cd "$before" && find . -type f | sort)
  listing_a=$(cd "$after" && find . -type f | sort)

  # 6 first: the later checks read the JSON.
  local broken=0
  while IFS= read -r f; do
    # Exactly one JSON object: jq empty would take an empty file.
    if ! jq -es 'length == 1 and (.[0] | type == "object")' "$after/$f" >/dev/null 2>&1; then
      fail "6 JSON: $f isn't a JSON object"
      broken=1
    fi
  done < <(grep '\.json$' <<<"$listing_a")
  if ((broken)); then
    echo "Stopped: the other checks need every JSON file to parse."
    return
  fi
  pass "6 JSON: every file parses"

  local missing extra
  missing=$(comm -23 <(echo "$listing_b") <(echo "$listing_a"))
  extra=$(comm -13 <(echo "$listing_b") <(echo "$listing_a"))
  either "4 no deletion" gone "$missing"
  either "5 only known files" new "$extra"
  if [[ -n $missing$extra ]]; then
    echo "Stopped: the other checks compare the same files."
    return
  fi
  for f in "${HAND_FILES[@]}"; do
    if cmp -s "$before/$f" "$after/$f"; then
      pass "5 hand file: $f unchanged"
    else
      fail "5 hand file: $f changed (only people edit it)"
    fi
  done

  cap styles.json "$STYLES_CAP" "$STYLES_OLD_CAP" "Augur older than 0.6.0 keeps its old data"
  cap icons.bin "$ICONS_CAP"
  cap reasons.json "$REASONS_CAP"
  cap starter.json "$STARTER_CAP"
  cap tags.auto.json "$TAGS_CAP"
  cap sources/aramkit.json "$ARAMKIT_CAP"
  cap sources/card-text.json "$ARAMKIT_CAP"
  local sb sa
  sb=$(bytes "$before/starter.json")
  sa=$(bytes "$after/starter.json")
  if ((sa * 100 > sb * STARTER_GROWTH_PCT)); then
    fail "2 size: starter.json grew from $sb to $sa bytes, past $STARTER_GROWTH_PCT%"
  else
    pass "2 size: starter.json growth $sb -> $sa bytes"
  fi

  version_up styles.json
  version_up reasons.json
  version_up starter.json 0
  local iv lv
  iv=$(icons_version "$after/icons.bin")
  lv=$(jq -r .version "$after/styles.json")
  if [[ $(head -c 4 "$after/icons.bin") != AUGI ]]; then
    fail "3 version: icons.bin isn't an Augur icon file"
  elif [[ $iv != "$lv" ]]; then
    fail "3 version: icons.bin is for v$iv, styles.json is v$lv (Augur would refuse the icons)"
  else
    pass "3 version: icons.bin matches styles.json v$lv"
  fi

  # count <file> <jq filter>: the filter's whole number before and after, each "none" when it gives
  # none, so a side that fails can't shift the other into its place.
  count_in() {
    local n
    # Inside $(…) bash drops -e, so a jq that fails here gives "none", not the end of the run.
    n=$(jq "$2" "$3/$1")
    if is_number "$n"; then echo "$n"; else echo none; fi
  }
  count() { echo "$(count_in "$1" "$2" "$before") $(count_in "$1" "$2" "$after")"; }
  # parts_in <dir>: for each of CONTENT_PARTS, how many of the list's champions have it, one jq run.
  # A map part (cooldowns) counts when any of its lists has something: the build writes every key.
  # "none" for every part when jq fails or doesn't give one whole number each.
  parts_in() {
    local out n
    out=$(jq -r --args '[$ARGS.positional[] as $p | [.champions[] | select((.[$p] // [])
      | if type == "object" then [.[] | arrays[]] else . end | length > 0)] | length] | join(" ")' \
      "${CONTENT_PARTS[@]}" <"$1/styles.json" 2>/dev/null) || out=
    # Not "${n[@]}": an empty array is unbound under set -u in bash before 4.4.
    read -ra n <<<"$out"
    if ((${#n[@]} == ${#CONTENT_PARTS[@]})) && is_number "${out// /}"; then
      echo "$out"
    else
      printf 'none %.0s' "${CONTENT_PARTS[@]}"
    fi
  }
  # counts_in <file> <dir> <filter>...: each filter's whole number, one jq run; "none" for a filter that
  # fails or gives anything else (each sits in its own try), and for all of them when jq can't read the
  # file or gives other than one line (a file of two JSON documents, a filter with no output or two), so
  # a bad field can't shift another into its place.
  counts_in() {
    local file=$1 dir=$2 prog out
    shift 2
    prog=$(printf '(try (%s) catch null), ' "$@")
    prog="[${prog%, }] | map(if type == \"number\" and . >= 0 and . == floor then tostring else \"none\" end)
      | join(\" \")"
    out=$(jq -r "$prog" "$dir/$file" 2>/dev/null) || out=
    local -a n
    read -ra n <<<"$out"
    if ((${#n[@]} == $#)) && [[ $out != *$'\n'* ]]; then echo "$out"; else printf 'none %.0s' "$@"; fi
  }
  local old new k
  local -a pb pa lb la
  read -ra pb <<<"$(counts_in starter.json "$before" "${PACK_COUNTS[@]}")"
  read -ra pa <<<"$(counts_in starter.json "$after" "${PACK_COUNTS[@]}")"
  for k in "${!PACK_COUNTS[@]}"; do
    drop "starter.json ${PACK_COUNTS[k]}" "${pb[k]}" "${pa[k]}" "$PACK_DROP_PCT"
  done
  read -ra lb <<<"$(counts_in styles.json "$before" "${LIST_COUNTS[@]}")"
  read -ra la <<<"$(counts_in styles.json "$after" "${LIST_COUNTS[@]}")"
  drop "styles.json .styles | length" "${lb[0]}" "${la[0]}" "$STYLES_DROP_PCT"
  grow "styles.json .styles | length" "${lb[0]}" "${la[0]}"
  # Augur refuses a newer list with under a quarter of its champions (styles::find_newer).
  # A fall of more than a tenth FAILs here, far inside that, and grow keeps a rollback over
  # two publishes inside it.
  drop "styles.json .champions | length" "${lb[1]}" "${la[1]}" "$PACK_DROP_PCT"
  grow "styles.json .champions | length" "${lb[1]}" "${la[1]}"
  local -a had has
  read -ra had <<<"$(parts_in "$before")"
  read -ra has <<<"$(parts_in "$after")"
  for k in "${!CONTENT_PARTS[@]}"; do
    drop "styles.json champions with ${CONTENT_PARTS[k]}" "${had[k]}" "${has[k]}" "$CONTENT_DROP_PCT"
  done
  # AramMeta's pick (best, the fourth of a Destiny item's four) is soft: losing it only WARNs. A list
  # from before Destiny has none (0 -> 0, or 0 -> many), a PASS.
  soft_drop "styles.json champions with an AramMeta Destiny item" "${lb[2]}" "${la[2]}" "$CONTENT_DROP_PCT"
  # Traps: no hard count covers them, so a count that isn't a whole number FAILs here.
  old=${lb[3]} new=${la[3]}
  if ! is_number "$old" || ! is_number "$new"; then
    fail "7 counts: styles.json trap augments isn't a whole number ($old -> $new)"
  elif ((old >= TRAPS_GONE_FROM && new == 0)); then
    fail "7 counts: styles.json trap augments fell from $old to 0 (arammayhem's trap label moved, or its combos file read empty)"
  else
    soft_drop "styles.json trap augments" "$old" "$new" "$CONTENT_DROP_PCT"
  fi
  read -r old new <<<"$(count reasons.json "$REASON_LINES")"
  drop "reasons.json card lines" "$old" "$new" "$REASONS_DROP_PCT"
  grow "reasons.json card lines" "$old" "$new"
  local lost
  lost=$(jq -rn --slurpfile e "$after/styles.edits.json" --slurpfile s "$after/styles.json" \
    '([$e[0].styles[]?.id] - [$s[0].styles[].id]) | join(" ")')
  if [[ -n $lost ]]; then
    fail "7 counts: hand styles missing from styles.json: $lost"
  else
    pass "7 counts: every hand style is in styles.json"
  fi

  local seq_b seq_a p_b p_a
  seq_b=$(jq -r .aramhex_seq "$before/starter.json")
  seq_a=$(jq -r .aramhex_seq "$after/starter.json")
  p_b=$(jq -r .patch "$before/starter.json")
  p_a=$(jq -r .patch "$after/starter.json")
  if ! is_number "$seq_b" || ! is_number "$seq_a" || ((seq_a < seq_b)); then
    fail "8 no going back: AramHex seq $seq_b -> $seq_a"
  elif ((seq_a > seq_b + SEQ_FAIL_JUMP)); then
    fail "8 no going back: AramHex seq $seq_b -> $seq_a is more than $SEQ_FAIL_JUMP up (a typo?)"
  else
    pass "8 no going back: AramHex seq $seq_b -> $seq_a"
  fi
  if patch_at_least "$p_b" "$p_a"; then
    pass "8 no going back: patch $p_b -> $p_a"
  else
    fail "8 no going back: patch $p_b -> $p_a"
  fi

  local share changed total gone was
  share=$(jq -rn --slurpfile a "$before/styles.json" --slurpfile b "$after/styles.json" '
    def entries(x): ((x.styles // []) | map({key: ("style " + .id), value: .}))
                  + ((x.champions // {}) | to_entries | map({key: ("champion " + .key), value: .value}))
                  | from_entries;
    def styles(x): (x.styles // []) | map({key: .id, value: .}) | from_entries;
    entries($a[0]) as $o | entries($b[0]) as $n
    | (($o | keys) + ($n | keys) | unique) as $ids
    | ([$ids[] | select($o[.] != $n[.])] | length) as $changed
    | styles($a[0]) as $os | styles($b[0]) as $ns
    | ([$os | keys[] | select($ns[.] != $os[.])] | length) as $gone
    | "\($changed) \($ids | length) \($gone) \($os | length)"')
  read -r changed total gone was <<<"$share"
  if ((was > 0 && gone * 100 > was * STYLES_FAIL_PCT)); then
    fail "12 change share: $gone of $was old styles removed or changed (over $STYLES_FAIL_PCT%)"
  else
    pass "12 change share: $gone of $was old styles removed or changed"
  fi
  if ((total > 0 && changed * 100 > total * STYLES_CHANGE_PCT)); then
    warn "12 change share: $changed of $total list entries changed (over $STYLES_CHANGE_PCT%)"
  else
    pass "12 change share: $changed of $total list entries changed"
  fi

  local leaks word
  # The ERE's \\Users\\ is a literal backslash path (C:\Users\...), not a quote escape.
  # shellcheck disable=SC1003
  leaks=$(grep -rlaE '/home/|/Users/|\\Users\\|/tmp/' "$after" || true)
  # Also this machine's user and short host name as whole words, 5+ characters (as build-windows.sh
  # does), read at run time and never written here: the repo is public. GUARD_USER and GUARD_HOST
  # stand in for them in the tests. On CI with neither set, none ("runner" is too common a word).
  local names=()
  if [[ -n ${GUARD_USER:-}${GUARD_HOST:-} ]]; then
    names=("${GUARD_USER:-}" "${GUARD_HOST:-}")
  elif [[ -z ${GITHUB_ACTIONS:-} ]]; then
    names=("$(id -un 2>/dev/null || true)" "$(hostname -s 2>/dev/null || true)")
  fi
  for word in ${names[@]+"${names[@]}"}; do
    ((${#word} >= 5)) || continue
    leaks+=$'\n'$(grep -rlaFw -- "$word" "$after" || true)
  done
  leaks=$(grep -v '^$' <<<"$leaks" | sort -u || true)
  if [[ -n $leaks ]]; then
    fail "13 no local paths: in $(listed "${leaks//"$after"\//}")"
  else
    pass "13 no local paths"
  fi

  # 14: a hand style ships its own tip unless the card-text guard held it (its cards read
  # differently from what a person confirmed); the build copies the tip as it is otherwise.
  local held
  held=$(jq -rn --slurpfile e "$after/styles.edits.json" --slurpfile s "$after/styles.json" '
    [$e[0].styles[]? as $h | $s[0].styles[] | select(.id == $h.id and .play != $h.play) | .id]
    | join(" ")')
  if [[ -n $held ]]; then
    warn "14 held tips: hand styles shipping their card names, not their tip: $held"
  else
    pass "14 held tips: every hand style ships its own tip"
  fi
}

paths_mode() {
  local base=$1 changed outside deleted
  cd "$(git rev-parse --show-toplevel)" # paths below are the repo root's, from any directory
  changed=$({
    git diff --no-renames --name-only "$base"
    git ls-files --others --exclude-standard
  } | sort -u)
  outside=$(grep -v '^data/' <<<"$changed" || true)
  deleted=$(git diff --no-renames --name-status "$base" | awk '$1 == "D" { print $2 }')
  either "5 only data/" "also changed" "$outside"
  either "4 no deletion (git)" deleted "$deleted"
}

message_mode() {
  local before=$1 after=$2 moved="" f old new
  printf 'Data: refresh for patch %s (AramHex seq %s)\n' \
    "$(jq -r .patch "$after/starter.json")" "$(jq -r .aramhex_seq "$after/starter.json")"
  for f in styles reasons; do
    old=$(jq -r .version "$before/$f.json")
    new=$(jq -r .version "$after/$f.json")
    if [[ $old != "$new" ]]; then moved+="${moved:+, }$f v$new"; fi
  done
  if [[ -n $moved ]]; then printf '\n%s\n' "$moved"; fi
  # A rebuild that changed only the record of its inputs (data-action.py inputs) says so. LC_ALL=C: diff's
  # line is matched as written, and other locales translate it.
  local only="Files $before/sources/inputs.json and $after/sources/inputs.json differ"
  if [[ $(LC_ALL=C diff -rq "$before" "$after") == "$only" ]]; then
    printf '\nOnly sources/inputs.json changed.\n'
  fi
}

usage() {
  echo "usage: $0 files <before-dir> <after-dir> | paths <base-rev> | message <before-dir> <after-dir>" >&2
  exit 2
}
two_dirs() { [[ $# == 2 && -d $1 && -d $2 ]] || usage; }

mode=${1:-}
shift || true
case $mode in
files)
  two_dirs "$@"
  files_mode "$1" "$2"
  ;;
paths)
  [[ $# == 1 ]] || usage
  paths_mode "$1"
  ;;
message)
  two_dirs "$@"
  message_mode "$1" "$2"
  ;;
*) usage ;;
esac
exit "$failed"
