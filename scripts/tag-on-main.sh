#!/usr/bin/env bash
# Fails unless a release tag's commit is on main, so a tag on any other commit publishes nothing.
# The release workflow runs it (.github/workflows/build.yml, job on-main) before the release job,
# which signs, can start.
#
# This catches a mistake, such as a tag on a branch that never merged. It doesn't stop an attacker:
# a tag push runs the workflow file of the tagged commit, and that file can leave this step out. The
# release environment's required reviewer, the v* tag ruleset and the owner's 2FA, in GitHub's
# settings, are what stop that.
#
# Usage: scripts/tag-on-main.sh <commit or tag> [<main ref>, default origin/main]
set -euo pipefail
want=${1:?usage: tag-on-main.sh <commit or tag> [<main ref>]}
name=${2:-origin/main}
# The full ref, so a tag or a branch that is also called origin/main can't stand in for it.
main=refs/remotes/$name

fail() {
  echo "::error::$*; nothing is published"
  exit 1
}

shallow=$(git rev-parse --is-shallow-repository) || fail "this isn't a git checkout"
# A shallow clone hides main's older commits, so the answer would be wrong.
[ "$shallow" = false ] || fail "the checkout is shallow (the workflow needs fetch-depth: 0)"
tip=$(git rev-parse --verify --quiet "$main^{commit}") || fail "$name isn't in this checkout"
commit=$(git rev-parse --verify --quiet "$want^{commit}") || fail "$want isn't a commit in this checkout"
if git merge-base --is-ancestor "$commit" "$tip"; then
  echo "$commit is on $name"
else
  fail "$commit isn't on $name: tag a commit on main"
fi
