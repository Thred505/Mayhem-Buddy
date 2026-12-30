#!/usr/bin/env bash
# What tomorrow's scheduled Data run would do with a commit on today's sources, run before a push. It checks
# the commit out into a scratch worktree and runs that commit's own Data workflow steps there:
#   - the check job's decision (scripts/data-check-job.sh), as the schedule runs it with publishing on;
#   - then the build job's build and checks (scripts/data-build-and-check.sh), which end in the verdict.
# It prints the report the run would post, and the accept keys. It publishes nothing and doesn't touch this
# checkout.
# Run: bash scripts/data-preview.sh [--rev <commit>] [--tests all|crates] [--force] [<work-dir>]
#   --rev <commit>  the commit to judge (default HEAD); uncommitted changes are never in it
#   --tests crates  only augur-core's and augur-data's tests; the run also tests the whole workspace and runs
#                   the script suites
#   --force         build even when the check says the run wouldn't, as a dispatch's force does (it can't get
#                   past an unreadable source, a version wait, AramHex going back or out of its normal mode, or a
#                   set without rank bands)
#   <work-dir>      a new or empty directory outside the checkout (default: a new temp dir); it keeps the report
#                   (report/) and the built data (data-built/)
# Not run here: the old-loader legs, which the run starts only after a publish or pack verdict.
# Cargo builds in ${CARGO_TARGET_DIR:-target}/data-preview, a target of its own. After a kill -9, run
# git worktree remove --force <work-dir>/checkout.
# Exit 0: no build, publish, pack or unchanged; 1: a stop; 2: inconclusive (a source failed here) or it couldn't run.
# Tests: bash scripts/data-preview-test.sh
set -uo pipefail
usage() {
  echo "usage: $0 [--rev <commit>] [--tests all|crates] [--force] [<work-dir>]" >&2
  exit 2
}
rev="" tests=all force=false w=""
here=$PWD
while (($#)); do
  case $1 in
  --rev)
    [[ -n ${2:-} ]] || usage
    rev=$2
    shift 2
    ;;
  --tests)
    [[ ${2:-} == all || ${2:-} == crates ]] || usage
    tests=$2
    shift 2
    ;;
  --force) force=true && shift ;;
  -*) usage ;;
  *)
    [[ -z $w ]] || usage
    w=$1
    shift
    ;;
  esac
done
root=$(cd "$(dirname "$0")/.." && pwd -P) || exit 2
# Paths the caller gave are read from the caller's directory, as cargo and the shell would.
[[ -z $w || $w == /* ]] || w="$here/$w"
t=${CARGO_TARGET_DIR:-$root/target}
[[ $t == /* ]] || t="$here/$t"
cd "$root" || exit 2
commit=$(git rev-parse --verify --quiet "${rev:-HEAD}^{commit}") || {
  echo "not a commit: ${rev:-HEAD}" >&2
  exit 2
}
if [[ $tests == crates ]] && ! grep -q DATA_TESTS < <(git show "$commit:scripts/data-build-and-check.sh"); then
  echo "${commit:0:7}'s build script has no DATA_TESTS; preview it with --tests all" >&2
  exit 2
fi
# Never a push, commit, tag or GitHub call: nothing on this path runs one. As a backstop, two walls hold for every
# git process started from here. They are set in the environment (GIT_CONFIG_COUNT), so no config file changes.
#   1. URL rules: a push to any remote's URL as written, or to GitHub, goes to a path that doesn't exist. git takes
#      the longest match, and a remote's whole URL is longer than any rule of the person's for it (one naming that
#      very URL aside). A remote with a push URL of its own skips these, so its push URLs get a rule below.
#   2. A pre-push hook (after the work dir is made) refuses any push from this repository, whatever the URL.
nopush=file:///nonexistent/the-data-preview-never-pushes
n=${GIT_CONFIG_COUNT:-0}
# add_config <key> <value>: one more config entry in the environment of every git started from here.
add_config() {
  export "GIT_CONFIG_KEY_$n=$1" "GIT_CONFIG_VALUE_$n=$2"
  n=$((n + 1))
  export GIT_CONFIG_COUNT=$n
}
while read -r _ url; do
  [[ -z $url ]] || add_config "url.$nopush.pushInsteadOf" "$url"
done < <(git config --get-regexp '^remote\..*\.url$')
for prefix in git@github.com: ssh://git@github.com/ https://github.com/; do
  add_config "url.$nopush.pushInsteadOf" "$prefix"
done
unset GITHUB_REPOSITORY GH_TOKEN GITHUB_TOKEN
export CARGO_TARGET_DIR="$t/data-preview"
mkdir -p "$t" || exit 2
# One preview at a time on a target: cargo can take another scratch path's crates as fresh by their file times.
# Taken before the work dir is made, so a refused preview leaves nothing behind.
exec 9> "$t/data-preview.lock" || exit 2
flock -n 9 || {
  echo "another preview is using $CARGO_TARGET_DIR; wait for it, or give this one its own CARGO_TARGET_DIR" >&2
  exit 2
}
if [[ -z $w ]]; then
  w=$(mktemp -d) || exit 2
else
  # Resolved before anything is made: a new directory inside the checkout would dirty it.
  parent=$(cd "$(dirname "$w")" 2> /dev/null && pwd -P) || {
    echo "the work dir's parent doesn't exist: $w" >&2
    exit 2
  }
  w="$parent/$(basename "$w")"
  if [[ $w/ == "$root"/* || (-e $w && -n $(ls -A "$w" 2> /dev/null)) ]]; then
    echo "the work dir must be outside the checkout and empty: $w" >&2
    exit 2
  fi
  mkdir -p "$w" || exit 2
fi
# Wall 2: git runs pre-push for every push. This hook refuses one from this repository (the scratch checkout is a
# worktree of it) and lets one from any other repo pass, as the script suites make to their temp repos. It also keeps
# the repository's own hooks out of the scratch checkout, as the Action's checkout has none.
common=$(cd "$(git rev-parse --path-format=absolute --git-common-dir)" && pwd -P) || exit 2
printf -v q '%q' "$common"
hook=$(cat << HOOK
#!/usr/bin/env bash
c=\$(git rev-parse --path-format=absolute --git-common-dir 2> /dev/null) && c=\$(cd "\$c" && pwd -P)
[[ -n \$c && \$c != $q ]] && exit 0
echo "the data preview never pushes" >&2
exit 1
HOOK
)
if ! { mkdir -p "$w/hooks" && printf '%s\n' "$hook" > "$w/hooks/pre-push" && chmod +x "$w/hooks/pre-push"; }; then
  echo "couldn't check ${commit:0:7} out into $w/checkout: the work dir can't be written" >&2
  exit 2
fi
add_config core.hooksPath "$w/hooks"
co="$w/checkout"
made=false
cleanup() {
  [[ $made == true ]] || return 0
  if [[ ! -e $co/.git ]]; then
    # The add made no checkout, or was cut short: nothing of git's to take off, unless it got as far as the list.
    rm -rf "$co"
    grep -qxF "worktree $co" < <(git worktree list --porcelain 2> /dev/null) &&
      { git worktree remove --force "$co" 2> /dev/null || git worktree prune; }
    made=false
    return 0
  fi
  if ! git worktree remove --force "$co" 2>> "$w/worktree.txt"; then
    echo "the scratch checkout didn't come off cleanly (git's line is in $w/worktree.txt); removing its dir" >&2
    rm -rf "$co"
    # Its entry, if still there, now with no dir: remove takes off this one alone. A prune takes every entry whose
    # dir is gone, the person's own too, so only if that fails and the entry is still listed.
    git worktree remove --force "$co" 2>> "$w/worktree.txt" ||
      ! grep -qxF "worktree $co" < <(git worktree list --porcelain 2> /dev/null) || git worktree prune 2>> "$w/worktree.txt"
  fi
  made=false
}
trap cleanup EXIT
for s in INT:130 TERM:143 HUP:129; do
  # shellcheck disable=SC2064 # the code is fixed here, on purpose
  trap "cleanup; echo 'interrupted; the scratch checkout is removed' >&2; exit ${s#*:}" "${s%%:*}"
done
short=$(git log -1 --format='%h (%s)' "$commit")
echo "Data preview of $short on today's sources; work dir $w"
[[ -z $rev && -n $(git status --porcelain) ]] && echo "Your uncommitted changes are not in what's judged."
# The base: the run builds on GitHub's main as it is then.
base_note=""
# Never a prompt: batch-mode ssh unless the person has their own ssh (GIT_SSH_COMMAND, GIT_SSH or
# core.sshCommand), which wins.
ssh_cmd=${GIT_SSH_COMMAND:-}
[[ -n $ssh_cmd || -n ${GIT_SSH:-} || -n $(git config core.sshCommand) ]] ||
  ssh_cmd="ssh -o BatchMode=yes -o ConnectTimeout=10"
# --foreground: a Ctrl-C reaches git at once (timeout otherwise runs it in a group of its own).
if main=$(env GIT_TERMINAL_PROMPT=0 ${ssh_cmd:+"GIT_SSH_COMMAND=$ssh_cmd"} \
  timeout --foreground 30 git ls-remote origin refs/heads/main 2> /dev/null | cut -f1) &&
  [[ $main =~ ^[0-9a-f]{40}$ ]]; then
  git merge-base --is-ancestor "$main" "$commit" 2> /dev/null ||
    base_note="Base: GitHub's main is at ${main:0:7}, which ${commit:0:7} doesn't contain: the run builds on main; pull and rebase, then preview again."
else
  base_note="Base: GitHub's main couldn't be read; not checked."
fi
[[ -z $base_note ]] || echo "$base_note"
made=true # before the add: a signal right after it still removes the checkout (cleanup copes with no dir)
if ! git worktree add --quiet --detach "$co" "$commit" > "$w/worktree.txt" 2>&1; then
  echo "couldn't check ${commit:0:7} out into $co:" >&2
  cat "$w/worktree.txt" >&2 2> /dev/null # unreadable when the work dir took no file
  exit 2
fi
# Wall 1 for a remote's own push URLs: insteadOf, which pushes and reads alike take. It comes after the base check
# and the scratch checkout (where a partial clone fetches the blobs it lacks), the only reads of a remote on this
# path, so a push URL that is also the fetch URL breaks neither. A partial clone that would fetch later can't then:
# the preview fails rather than pushes.
while read -r _ url; do
  [[ -z $url ]] || add_config "url.$nopush.insteadOf" "$url"
done < <(git config --get-regexp '^remote\..*\.pushurl$')
pinned=$(sed -n 's/^ *toolchain: *//p' "$co/.github/workflows/data.yml" | head -1)
have=$(rustc --version 2> /dev/null | cut -d' ' -f2)
[[ -z $pinned || $have == "$pinned" ]] || echo "Note: rustc here is ${have:-missing}; the run uses $pinned."
# The check job, as the schedule runs it on main with publishing on. With GITHUB_REPOSITORY unset it doesn't
# read an open stop issue's key (no GitHub call), and decides without it, as the run does when that read fails.
(cd "$co" && env -u AUGUR_DATA_BIN EVENT=schedule REF=refs/heads/main AUTOPUBLISH=true IN_PUBLISH="" \
  IN_FORCE=$force GITHUB_STEP_SUMMARY=/dev/null bash scripts/data-check-job.sh > "$w/check.txt" 2> "$w/check.log") || {
  echo "the check job failed; its log: $w/check.log" >&2
  tail -5 "$w/check.log" >&2
  exit 2
}
out() { sed -n "s/^$1=//p" "$w/check.txt"; }
why=$(out why)
# The run's alarms, in the words of its issue.
alarms() {
  [[ $(out stale_pack) == true ]] && echo "No tiers published for 2 days or more."
  [[ $(out stale) == true ]] && echo "No play styles published for 7 days or more."
}
if grep -q '^could not read the stopped key' "$w/check.log"; then
  echo "An open stop issue's key isn't read here (the preview makes no GitHub call): a stop on these very sources and this commit would build once more."
fi
if [[ $why == unreadable:* ]]; then
  echo "Couldn't read a source here ($why); this says nothing about tomorrow: run it again." >&2
  exit 2
fi
if [[ $(out build) != true ]]; then
  echo "Tomorrow's run would not build: $why$([[ $(out alarm) == true ]] && echo ' (an alarm: the run raises an issue)')"
  alarms
  [[ -z $base_note ]] || echo "$base_note"
  exit 0
fi
echo "Check: the run would build: $why"
alarms
start=$SECONDS
(cd "$co" && env -u AUGUR_DATA_BIN DECIDE_WHY="$why" DATA_TESTS="$tests" \
  bash scripts/data-build-and-check.sh "$w/report" scripts/data-indexes.sh > "$w/run.txt" 2>&1)
code=$?
cp -R "$co/data" "$w/data-built" || {
  echo "couldn't copy the built data to $w/data-built" >&2
  exit 2
}
mkdir -p "$w/review" && find "$co/target" -maxdepth 1 -type f \( -name '*.md' -o -name '*.json' \) \
  -exec cp {} "$w/review/" \; 2> /dev/null
cleanup
v=$(cat "$w/report/verdict.txt" 2> /dev/null)
if [[ $code == 2 && -s $w/report/compile.txt && ! -e $w/report/build.exit ]]; then
  echo "augur-data didn't compile; see $w/report/compile.txt" >&2
  exit 2
fi
if [[ $code != 0 || ! $v =~ ^(publish|stop|unchanged|pack)$ ]]; then
  echo "the build script stopped (exit $code); see $w/run.txt" >&2
  exit 2
fi
echo "Built and checked in $(((SECONDS - start + 30) / 60)) min."
[[ $tests == crates ]] && echo "tests: augur-core and augur-data only; the run also tests the whole workspace and runs the script suites"
transient=$(cat "$w/report/transient.txt")
echo "Verdict: $v"
[[ $v == pack ]] && echo "Only the tiers would publish: a check stopped the play styles (the report says why)."
cat "$w/report/report.md"
if [[ -s $w/report/accept-keys.txt ]]; then
  echo "Accept keys (exactly as they go in scripts/data-accepted.txt):"
  sed 's/^/  /' "$w/report/accept-keys.txt"
fi
[[ -s $w/report/notice.md ]] && cat "$w/report/notice.md"
echo "Not run here: the old-loader legs (the run starts them after a publish or pack verdict)."
echo "Assumed: the run publishes only when DATA_AUTOPUBLISH is true, as it is set now; sources can move by then, and its 7-day staleness is counted at its own time."
held=""
[[ -d $w/report/data-built ]] && held="; the list this build made, held back: $w/report/data-built"
echo "Report: $w/report (report.md is the issue text); the built data: $w/data-built; the build's review files: $w/review$held"
[[ -z $base_note ]] || echo "$base_note"
if [[ $v == stop && $transient == true ]]; then
  echo "Every reason is a source failing here; this says nothing certain about tomorrow: run it again." >&2
  exit 2
fi
[[ $v == stop ]] && exit 1
exit 0
