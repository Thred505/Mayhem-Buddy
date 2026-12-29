#!/usr/bin/env bash
# Runs the script test suites one after another, each with an empty temp dir of its own (TMPDIR) and none of the
# job's GitHub files. A suite fails the run when it exits non-zero, leaves anything in its temp dir, or removes or
# locks that dir; every suite runs all the same, and the run fails at the end. CI runs this
# (.github/workflows/build.yml), and so does the Data build on the data it just made
# (scripts/data-build-and-check.sh), so a publish can't leave main's script tests red.
# Run: bash scripts/script-tests.sh [<suite file>...]   (none: every suite below)
#      bash scripts/script-tests.sh --list               (the suites, one a line)
# Exit 0 when every suite passed, 1 when one failed, 2 when the runner itself can't run.
# Tests: bash scripts/script-tests-test.sh
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# Every scripts/*-test.sh and *-test.py, each once (script-tests-test.sh checks): a new suite goes here.
suites=(
  tag-on-main-test.sh tag-newer-than-latest-test.sh build-windows-test.sh
  data-guards-test.sh data-action-test.py data-uniq-test.py data-renames-test.py data-diff-test.py
  data-summary-test.py data-build-and-check-test.sh data-preview-test.sh data-publish-test.sh data-issue-test.sh
  data-jobs-test.sh data-workflow-test.sh script-tests-test.sh
)
if [[ ${1:-} == --list ]]; then
  printf '%s\n' "${suites[@]}"
  exit 0
fi
(($#)) || set -- "${suites[@]/#/$here/}"
base=$(mktemp -d) || exit 2
# A suite may lock its own temp dir: make it writable again so rm can remove it.
trap 'chmod -R u+rwx "$base" 2> /dev/null; rm -rf "$base"' EXIT
n=0
bad=0
for s in "$@"; do
  n=$((n + 1))
  name=${s##*/}
  t="$base/$n"
  mkdir "$t" || exit 2
  start=$SECONDS
  case $name in
  *.py) run=(python3 -I "$s") ;;
  *) run=(bash "$s") ;;
  esac
  env -u GITHUB_OUTPUT -u GITHUB_ENV -u GITHUB_PATH -u GITHUB_STATE -u GITHUB_STEP_SUMMARY TMPDIR="$t" "${run[@]}"
  code=$?
  left=0 names="" gone=""
  if [[ -d $t && -r $t && -x $t ]]; then
    left=$(find "$t" -mindepth 1 -maxdepth 1 | wc -l)
    names=$(cd "$t" && find . -mindepth 1 -maxdepth 1 | LC_ALL=C sort | head -5 | tr '\n' ' ')
  else
    gone=1
  fi
  ((code == 0)) || echo "FAILED $name: exit $code"
  [[ -z $gone ]] || echo "FAILED $name: its temp dir is gone or unreadable"
  # The count on the FAILED line, the names (random) below it: the stop's reasons stay the same from run to run.
  if ((left > 0)); then
    echo "FAILED $name: left $left in its temp dir"
    echo "  left: ${names% }"
  fi
  if ((code == 0 && left == 0)) && [[ -z $gone ]]; then
    echo "ok $name ($((SECONDS - start)) s)"
  else
    bad=$((bad + 1))
  fi
done
echo "script-tests: $n suites, $bad failed"
((bad == 0))
