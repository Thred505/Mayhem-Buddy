#!/usr/bin/env bash
# Checks .github/workflows/data.yml for what its safety rests on: the pinned actions, the permissions,
# the triggers, no expression inside a run block, and the settings every job and step must carry; and that
# every job in build.yml has a timeout too.
# Plain grep and awk on the files. Run: bash scripts/data-workflow-test.sh [<workflow file> [<build workflow file>]]
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
wf=${1:-$here/../.github/workflows/data.yml}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
passed=0
failed=0
ok() { passed=$((passed + 1)); }
not_ok() {
  failed=$((failed + 1))
  printf 'not ok: %s\n' "$1"
  [[ -z ${2:-} ]] || printf '%s\n' "$2" | head -20
}
# expect <name> <got> <want>: ok when they match.
expect() {
  if [[ $2 == "$3" ]]; then ok; else not_ok "$1" "got:
$2
wanted:
$3"; fi
}
# none <name> <text>: ok when the text is empty.
none() {
  if [[ -z $2 ]]; then ok; else not_ok "$1" "$2"; fi
}

if [[ ! -r $wf ]]; then
  not_ok "the workflow file is there ($wf)"
  printf 'data-workflow-test: %d passed, %d failed\n' "$passed" "$failed"
  exit 1
fi

# The file as rows: <job or -> TAB <step number, 0 outside steps> TAB <key|run> TAB <line>.
# A run block's lines (and an inline run: value) are "run" rows; everything else is "key" rows.
view="$tmp/view.tsv"
awk '
  function emit(kind, text) { printf "%s\t%d\t%s\t%s\n", (job == "" ? "-" : job), s, kind, text }
  BEGIN { runcol = -1 }
  {
    line = $0
    sub(/\r$/, "", line)
    if (line ~ /^[[:space:]]*$/) next
    match(line, /^ */)
    i = RLENGTH
    if (runcol >= 0) {
      if (i > runcol) { emit("run", line); next }
      runcol = -1
    }
    if (line ~ /^[[:space:]]*#/) next
    if (i == 0) { top = line; sub(/:.*$/, "", top); job = ""; step = 0; insteps = 0 }
    else if (top == "jobs" && i == 2) { job = line; sub(/^ +/, "", job); sub(/:.*$/, "", job); step = 0; insteps = 0 }
    else if (job != "" && i == 4) insteps = (line ~ /^    steps:[[:space:]]*$/)
    if (insteps && i == 6 && line ~ /^      - /) step++
    s = (insteps && i >= 6) ? step : 0
    emit("key", line)
    if (match(line, /^ *(- )?run:/)) {
      col = RLENGTH - 4
      v = substr(line, RLENGTH + 1)
      sub(/^ +/, "", v)
      if (v ~ /^[|>][-+0-9]*( +#.*)?$/) runcol = col
      else if (v != "") emit("run", v)
    }
  }
' "$wf" > "$view"

# The jobs, in order.
jobs=$(awk -F'\t' '$1 != "-" && !seen[$1]++ { print $1 }' "$view" | tr '\n' ' ')
expect "the jobs" "$jobs" "check build old-loaders publish report "

# 1. Every action is one of the five, pinned by its commit.
allowed='actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1
dtolnay/rust-toolchain@df2a88e9fe4098bad09cb42c3dec7187f15861fc
jdx/mise-action@7e2b3c3d1450331892809a84e22e30e3f52c1e92
actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9
actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333'
uses=$(grep -E '^[[:space:]]*(- )?uses:' "$wf" | sed -E 's/^[[:space:]]*(- )?uses:[[:space:]]*//; s/[[:space:]]+#.*$//')
bad=$(printf '%s\n' "$uses" | grep -vxF "$allowed" || true)
none "every uses: is one of the five actions at its pinned commit" "$bad"
odd=$(grep -n 'uses' "$wf" | grep -vE '^[0-9]+:[[:space:]]*#' | grep -vE '^[0-9]+:[[:space:]]*(- )?uses: ' || true)
none "uses appears only as a step's uses: key" "$odd"
n=$(printf '%s\n' "$uses" | grep -c .)
if [[ $n -ge 5 ]]; then ok; else not_ok "the steps use actions ($n found)"; fi

# 2. Permissions: none at the top, and exactly these per job.
top=$(grep -E '^permissions:' "$wf")
expect "top-level permissions: {}" "$top" "permissions: {}"
perms=$(awk -F'\t' '
  $3 != "key" || $1 == "-" || $2 != 0 { p = 0; next }
  $4 ~ /^    permissions:/ { p = 1; v = $4; sub(/^ +permissions: */, "", v); if (v != "") print $1 " permissions: " v; next }
  p && $4 ~ /^      [^ ]/ { v = $4; sub(/^ +/, "", v); print $1 " " v; next }
  { p = 0 }
' "$view")
expect "each job's permissions" "$perms" "check contents: read
check issues: read
build contents: read
old-loaders contents: read
publish contents: write
report contents: read
report issues: write"
expect "contents: write once" "$(grep -c 'contents: write' "$wf")" 1
expect "issues: write once" "$(grep -c 'issues: write' "$wf")" 1
expect "issues: read once" "$(grep -c 'issues: read' "$wf")" 1
none "no write-all or read-all" "$(grep -nE 'write-all|read-all' "$wf" || true)"

# 3. Triggers: the schedule and a manual run only; no secret but the run's own token.
on=$(awk '/^on:/ { f = 1; next } /^[^ #]/ { f = 0 } f && /^  [^ #]/ { print }' "$wf")
expect "the triggers" "$on" "  schedule:
  workflow_dispatch:"
none "no pull_request trigger" "$(grep -n 'pull_request' "$wf" || true)"
none "no secrets." "$(grep -n 'secrets\.' "$wf" || true)"
none "no environment" "$(grep -nE '^[[:space:]]+environment:' "$wf" || true)"
none "GH_TOKEN is only the run's token" "$(grep -E 'GH_TOKEN:' "$wf" | grep -vE '^[[:space:]]+GH_TOKEN: \$\{\{ github\.token \}\}$' || true)"
none "no token input to an action" "$(grep -nE '^[[:space:]]+token:' "$wf" || true)"

# 4. No expression inside a run block: every value reaches a script through env.
none "no \${{ inside a run block" "$(awk -F'\t' -v x='$''{{' '$3 == "run" && index($4, x)' "$view")"
runs=$(awk -F'\t' '$3 == "run"' "$view" | grep -c .)
if [[ $runs -ge 8 ]]; then ok; else not_ok "the run blocks were read ($runs lines)"; fi

# 5. One run at a time, none cancelled.
conc=$(awk '/^concurrency:/ { f = 1; next } /^[^ #]/ { f = 0 } f && /^  [^ #]/ { print }' "$wf")
expect "concurrency" "$conc" "  group: data-build
  cancel-in-progress: false"
none "no job-level concurrency" "$(grep -nE '^ {4}concurrency:' "$wf" || true)"

# 6. Every job has a timeout.
for j in $jobs; do
  if awk -F'\t' -v j="$j" '$1 == j && $2 == 0 && $3 == "key" && $4 ~ /^    timeout-minutes: [0-9]+$/ { f = 1 } END { exit !f }' "$view"; then
    ok
  else
    not_ok "$j has timeout-minutes"
  fi
done

# 6b. build.yml's jobs have timeouts too: a hung job would hold a tag's release for GitHub's 6 h default.
bw=${2:-$here/../.github/workflows/build.yml}
bjobs=$(awk '/^jobs:/ { j = 1; next } /^[^ #]/ { j = 0 } j && /^  [A-Za-z0-9_-]+:[[:space:]]*$/ { sub(/^ +/, ""); sub(/:.*/, ""); printf "%s ", $0 }' "$bw")
expect "build.yml's jobs" "$bjobs" "build on-main windows release "
untimed=$(awk '
  /^jobs:/ { j = 1; next }
  /^[^ #]/ { j = 0 }
  j && /^  [A-Za-z0-9_-]+:[[:space:]]*$/ { if (job != "" && !t) print job; job = $1; sub(/:$/, "", job); t = 0; next }
  j && /^    timeout-minutes: [0-9]+[[:space:]]*$/ { t = 1 }
  END { if (job != "" && !t) print job }
' "$bw")
none "every build.yml job has timeout-minutes" "$untimed"

# 7. Per step: checkouts keep no credentials (but publish's), uploads overwrite, run steps use bash.
steps=$(awk -F'\t' '
  $2 > 0 && $3 == "key" {
    id = $1 " step " $2
    if (!(id in order)) { order[id] = ++n; ids[n] = id; job[id] = $1 }
    if ($4 ~ /uses: actions\/checkout@/) co[id] = 1
    if ($4 ~ /^ +persist-credentials: false$/) pc[id] = 1
    if ($4 ~ /uses: actions\/upload-artifact@/) up[id] = 1
    if ($4 ~ /^ +overwrite: true$/) ow[id] = 1
    if ($4 ~ /^ *(- )?run:/) rn[id] = 1
    if ($4 ~ /^ *(- )?shell: bash$/) sh[id] = 1
  }
  END {
    for (k = 1; k <= n; k++) {
      id = ids[k]
      if (co[id] && job[id] != "publish" && !pc[id]) print id ": a checkout without persist-credentials: false"
      if (co[id] && job[id] == "publish" && pc[id]) print id ": publish needs its credentials to push"
      if (up[id] && !ow[id]) print id ": an upload without overwrite: true"
      if (rn[id] && !sh[id]) print id ": a run step without shell: bash"
      c += co[id]; u += up[id]; r += rn[id]
    }
    print "counted " c " checkouts, " u " uploads, " r " run steps"
  }
' "$view")
expect "checkouts, uploads and run steps" "$steps" "counted 5 checkouts, 3 uploads, 6 run steps"

# 8. Only main publishes or touches issues; the report job runs after any failure.
cond() { awk -F'\t' -v j="$1" '$1 == j && $2 == 0 && $3 == "key" && $4 ~ /^    if: / { sub(/^    if: */, "", $4); print $4 }' "$view"; }
for j in publish report; do
  case $(cond "$j") in
    *"github.ref == 'refs/heads/main'"*) ok ;;
    *) not_ok "$j's if: holds github.ref == 'refs/heads/main'" "$(cond "$j")" ;;
  esac
done
case $(cond report) in
  always\(\)*) ok ;;
  *) not_ok "report's if: starts with always()" "$(cond report)" ;;
esac
case $(cond report) in
  *vars.*) not_ok "report's if: names no vars." "$(cond report)" ;;
  *) ok ;;
esac
# Both verdicts that write data/ (publish, and pack: the tiers alone) take the same path.
# (The or is in parentheses on publish: it must not slip past the branch, the intent or the old loaders.)
both="needs.build.outputs.verdict == 'publish' || needs.build.outputs.verdict == 'pack'"
expect "old-loaders run for both verdicts" "$(cond old-loaders)" "$both"
expect "publish waits for the intent, the verdict and every old loader" "$(cond publish)" \
  "github.ref == 'refs/heads/main' && needs.check.outputs.publish == 'true' && ($both) && needs.old-loaders.result == 'success'"
expect "the build step passes on the four verdicts" \
  "$(awk -F'\t' '$1 == "build" && $3 == "run" && index($4, "verdict.txt") { sub(/^ +/, "", $4); print $4 }' "$view")" \
  "grep -xE 'publish|stop|unchanged|pack' \"\$r/verdict.txt\" | sed 's/^/verdict=/' >> \"\$GITHUB_OUTPUT\""
# keyed <job> <line>: how many of the job's lines are exactly this, but for the indent.
keyed() { awk -F'\t' -v j="$1" -v w="$2" '$1 == j && $3 == "key" { sub(/^ +/, "", $4); n += ($4 == w) } END { print n + 0 }' "$view"; }
expect "the check job outputs stale_pack" "$(keyed check "stale_pack: \${{ steps.decide.outputs.stale_pack }}")" 1
expect "the report reads stale_pack" "$(keyed report "STALE_PACK: \${{ needs.check.outputs.stale_pack }}")" 1
pub_run=$(awk -F'\t' '$1 == "publish" && $3 == "run" { print $4 }' "$view")
case $pub_run in
  *"source scripts/data-intent.sh"*"\$(intent)"*) ok ;;
  *) not_ok "publish reads the intent again before it pushes" ;;
esac
none "no merge-multiple: true" "$(grep -n 'merge-multiple: true' "$wf" || true)"
# Only report runs whatever came before; the rest run only when every job they need succeeded.
for j in build old-loaders publish; do
  case $(cond "$j") in
    *always\(\)* | *cancelled\(\)* | *failure\(\)* | *success\(\)*) not_ok "$j's if: names no status function" "$(cond "$j")" ;;
    *) ok ;;
  esac
done
# bash -e doesn't stop at a failing command inside an && list: such a line must end with || exit 1.
chains=$(awk -F'\t' '$3 == "run" { l = $4; gsub(/\[\[[^]]*\]\]/, "[[]]", l); if (l ~ / && / && l !~ /\|\| exit 1$/) print $1 ": " $4 }' "$view")
none "no run line chains commands with && unless it ends with || exit 1" "$chains"

# 8b. The report downloads an artifact only when the job that uploads it ran: no false "Artifact not found".
dl=$(awk -F'\t' '
  $1 == "report" && $2 > 0 && $3 == "key" {
    if ($4 ~ /^ +(- )?if: /) { c = $4; sub(/^ +(- )?if: */, "", c); cnd[$2] = c }
    if ($4 ~ /uses: actions\/download-artifact@/) d[$2] = 1
    if ($4 ~ /^ +(name|pattern): /) { w = $4; sub(/^ +(name|pattern): */, "", w); what[$2] = w }
  }
  END { for (s in d) print what[s] " <- " cnd[s] }
' "$view" | sort)
expect "the report downloads only what ran" "$dl" "data-report <- needs.build.result != 'skipped'
old-loader-* <- needs.old-loaders.result != 'skipped'"

# 9. The publish job outlasts its read-back: the deadline, then up to one slow fetch a file on each of
# the two refs, then five minutes for the checkout, the downloads and the push.
rb=$(grep -oE 'READBACK_SECONDS:-[0-9]+' "$here/data-publish.sh" | head -1 | cut -d- -f2)
# shellcheck disable=SC2016 # $raw is data-publish.sh's text, matched as it is written
ft=$(grep -oE 'curl [^|]*--max-time [0-9]+ "\$raw/' "$here/data-publish.sh" | grep -oE '[0-9]+' | head -1)
nf=$(find "$here/../data" -type f | grep -c .)
pt=$(awk -F'\t' '$1 == "publish" && $2 == 0 && $3 == "key" && $4 ~ /^    timeout-minutes: / { sub(/^ +timeout-minutes: */, "", $4); print $4 }' "$view")
none "the workflow leaves the read-back deadline alone" "$(grep -n 'READBACK_SECONDS' "$wf" || true)"
none "the workflow leaves DATA_TESTS unset: the Action runs the full tests" "$(grep -n 'DATA_TESTS' "$wf" || true)"
if [[ $rb =~ ^[0-9]+$ && $ft =~ ^[0-9]+$ && $nf -gt 0 && $pt =~ ^[0-9]+$ ]] &&
  ((pt * 60 >= rb + 2 * nf * ft + 300)); then
  ok
else
  not_ok "publish's timeout covers the read-back" "timeout ${pt:-?} min; deadline ${rb:-?} s, ${nf} files, ${ft:-?} s a fetch"
fi

# 10. The old-loader leg's result line: the leg step writes it, the tests' leg() fakes it and the report
# job's patterns read it. One format in all three.
fmt="printf '%s exit %s, %s of 4 OK\\n'"
expect "the leg step writes the result line" \
  "$(awk -F'\t' '$1 == "old-loaders" && $3 == "run"' "$view" | grep -cF "$fmt \"\$LEG\" \"\$s\" \"\$n\" > \"\$o/ol-\$INDEX.txt\"")" 1
# shellcheck disable=SC2016 # the step's own text, matched as it is written
expect "a leg passes only with exit 0 and all four checks" \
  "$(awk -F'\t' '$1 == "old-loaders" && $3 == "run" { last = $4 } END { sub(/^ +/, "", last); print last }' "$view")" \
  '[[ $s == 0 && $n == 4 ]]'
expect "the tests' leg() writes the same line" "$(grep -cF "$fmt \"\$2\" \"\$3\" \"\$4\"" "$here/data-jobs-test.sh")" 1
expect "the report reads a pass as the line" "$(grep -cF "' exit 0, 4 of 4 OK\$'" "$here/data-report-job.sh")" 2
expect "the report's hash drops the exit and the count" "$(grep -cF "s/ exit [^ ]*, [0-9]+ of 4 OK\$/ failed/" "$here/data-report-job.sh")" 1

printf 'data-workflow-test: %d passed, %d failed\n' "$passed" "$failed"
[[ $failed -eq 0 ]]
