#!/usr/bin/env bash
# The report job: one issue for a stop (the next publish closes it; a good read also closes one raised for an
# unreadable source alone), one for a publish's notes. Exits 0 unless it breaks; a failed issue call is a
# break, so the run goes red and GitHub mails the owner. The one exception is that good read's close: it can
# wait, so a failure only warns.
#   data-report-job.sh <report-dir>
# <report-dir> holds the build's files (key.txt, reasons.txt, report.md, notice.md) and old-loaders/, with
# each leg's ol-<index>.txt, log-<index>.txt and notes-<index>.txt. Env: EVENT, REF, AUTOPUBLISH,
# IN_PUBLISH, CHECK, BUILD_WANTED, ALARM, STALE, STALE_PACK, WHY, KEY, LEGS, BUILD_RESULT, VERDICT, TRANSIENT,
# LOADERS, PUBLISH, OUTCOME, COMMIT, RUN_URL; GH_TOKEN and GITHUB_REPOSITORY for the issues.
# Tests: bash scripts/data-jobs-test.sh
set -uo pipefail
r=${1:?usage: data-report-job.sh <report-dir>}
: "${CHECK:=}" "${BUILD_WANTED:=}" "${ALARM:=}" "${STALE:=}" "${STALE_PACK:=}" "${WHY:=}" "${BUILD_RESULT:=}" \
  "${VERDICT:=}" "${TRANSIENT:=}" "${LOADERS:=}" "${PUBLISH:=}" "${OUTCOME:=}" "${COMMIT:=}" "${KEY:=}" "${LEGS:=}" "${RUN_URL:=}"
# shellcheck source=scripts/data-intent.sh
source scripts/data-intent.sh || exit 1
[[ $(intent) == true ]] || exit 0 # a dry run or the HOLD: no issues
text=$(mktemp) || exit 1
trap 'rm -f "$text"' EXIT
summary() { printf '%s\n' "$1" >> "${GITHUB_STEP_SUMMARY:-/dev/null}"; }
norm() { sed -E 's/[+-]?[0-9]+([.,][0-9]+)*/#/g'; }
# legkey: a failing leg as the hash sees it: which leg failed (its tag, or the base commit), not its exit
# code or how many checks passed.
legkey() { sed -E 's/ exit [^ ]*, [0-9]+ of 4 OK$/ failed/; s/[0-9]+ (leg\(s\) left no result)$/# \1/'; }
rhash() { # the stop text with its digits normalized, classify's reasons and the failing legs; never the run URL
  {
    printf '%s\n' "$1" | norm
    [[ -f $r/reasons.txt ]] && cat "$r/reasons.txt"
    legs | legkey
  } | LC_ALL=C sort | sha256sum | cut -c1-64
}
legs() { # every leg that isn't a clean pass, and every leg with no result file; nothing when the matrix didn't run
  case $LOADERS in success | failure | cancelled) ;; *) return 0 ;; esac
  local n=0 f
  for f in "$r"/old-loaders/ol-*.txt; do
    [[ -f $f ]] || continue
    n=$((n + 1))
    grep -vE ' exit 0, 4 of 4 OK$' "$f" | sed 's/^/- old loader: /'
  done
  [[ $n == "${LEGS:-$n}" ]] || echo "- old loader: $((${LEGS:-$n} - n)) leg(s) left no result"
}
# A failing leg whose log shows cargo testing or compiling, or any cargo error but a network one, would
# fail the same way tomorrow (a lock file out of date, no such test target): it is keyed. A network
# error, a leg with no log and a cancelled leg are transient.
NET_ERRORS="failed to download|failed to get|failed to fetch|spurious network error|Couldn't resolve host|timed out|Connection reset"
legs_transient() { # true only when no failing leg failed the way it would fail again
  local f i log
  for f in "$r"/old-loaders/ol-*.txt; do
    [[ -f $f ]] || continue
    grep -qE ' exit 0, 4 of 4 OK$' "$f" && continue
    i=${f##*/ol-}
    i=${i%.txt}
    log="$r/old-loaders/log-$i.txt"
    [[ -f $log ]] || continue
    if grep -qE '^test result:|could not compile|error\[E[0-9]+\]' "$log" ||
      grep -E '^error: ' "$log" | grep -vE "$NET_ERRORS" > /dev/null; then # (no -q: it would cut the pipe short)
      echo false
      return
    fi
  done
  echo true
}
stop() { # <text> <transient true|false>: the data-build issue; a key only when no reason is transient
  {
    echo "## Data build stopped"
    echo
    printf '%s\n\n' "$1"
    legs
    echo
    [[ -f $r/report.md ]] && cat "$r/report.md"
    echo
    echo "Run: $RUN_URL"
  } > "$text"
  local key=""
  if [[ $2 == false ]]; then # the build's own key; the check job's when the report folder didn't download
    key=$(grep -xE '[0-9a-f]{64}' "$r/key.txt" 2> /dev/null || true)
    [[ -n $key || ! $KEY =~ ^[0-9a-f]{64}$ || $KEY =~ ^0{64}$ ]] || key=$KEY
  fi
  summary "Stopped: $1"
  bash scripts/data-issue.sh stopped "$text" "$(rhash "$1")" "$key" || exit 1
  exit 0
}
quiet() { # <text>: a run that ends without a publish and without a stop
  summary "$1"
  local late=""
  [[ ${STALE_PACK:-false} == true ]] && late="No tiers published for 2 days or more."
  [[ ${STALE:-false} == true ]] && late+="${late:+ }No play styles published for 7 days or more."
  [[ -n $late ]] && stop "$late This run: $1" true
  # Every source read: an alarm raised for an unreadable one alone is over.
  if [[ $WHY != unreadable:* ]]; then
    local closed
    if closed=$(bash scripts/data-issue.sh settled "The sources read fine again; nothing else was waiting."); then
      [[ -z $closed ]] || summary "$closed"
    else # it can wait: the next quiet run that reads every source tries again, so no red run and no mail
      local warn="Couldn't close any alarm raised for an unreadable source; the next run tries again."
      echo "$warn" >&2
      summary "$warn"
    fi
  fi
  exit 0
}
[[ $CHECK == success ]] || stop "The check job failed." true
if [[ $BUILD_WANTED != true ]]; then
  [[ $ALARM == true ]] && stop "Waiting: $WHY" true
  quiet "No build: $WHY"
fi
case $BUILD_RESULT in
  success) ;;
  cancelled) stop "The build job was cancelled." true ;;
  *) stop "The build job ended: $BUILD_RESULT." true ;;
esac
case $VERDICT in
  publish | pack) ;;
  unchanged) quiet "The build changed nothing in data/." ;;
  *) stop "A check stopped the publish." "${TRANSIENT:-true}" ;;
esac
case $LOADERS in
  success) ;;
  cancelled) stop "The old-loader legs were cancelled." true ;;
  *) stop "An old Augur couldn't read the new data." "$(legs_transient)" ;;
esac
# A cancelled publish may have pushed before it stopped.
case $PUBLISH in
  success | failure) ;;
  cancelled) stop "The publish job was cancelled; check main for a Data commit before dispatching again." true ;;
  *) stop "The publish job ended: $PUBLISH." true ;;
esac
# refused is keyed: the same main and sources would be refused again, so a person fixes the rule on main
# and dispatches with force.
case ${OUTCOME:-} in
  published)
    # The issue stays open for the play styles; the commit stays out of its text, so its hash holds from day to day.
    if [[ $VERDICT == pack ]]; then
      summary "Published the tiers alone: $COMMIT."
      stop "The play styles stopped; the tiers were published alone." "${TRANSIENT:-true}"
    fi
    summary "Published $COMMIT."
    bash scripts/data-issue.sh published "$COMMIT" || exit 1
    python3 -I scripts/data-action.py notes "$r/old-loaders" >> "$r/notice.md" || exit 1
    if [[ -s $r/notice.md ]]; then
      bash scripts/data-issue.sh notice "$r/notice.md" "$(norm < "$r/notice.md" | sha256sum | cut -c1-64)" || exit 1
    fi
    ;;
  moved) quiet "Main moved during the run; nothing published; the next run builds on the new main." ;;
  unchanged) quiet "data/ already equals main's; nothing published." ;;
  refused) stop "The push to main failed: a rule, a permission or the login refused it. After fixing it, dispatch with force." false ;;
  unverified) stop "Pushed $COMMIT, but a raw file didn't read back with its sha256." true ;;
  failed) stop "The publish failed before main took the commit; nothing published. The next run tries again." true ;;
  *)
    if [[ -n ${COMMIT:-} ]]; then stop "Pushed $COMMIT; the read-back didn't finish." true; fi
    stop "The publish ended without an outcome (${OUTCOME:-none}); check main for a Data commit before dispatching again." true
    ;;
esac
exit 0
