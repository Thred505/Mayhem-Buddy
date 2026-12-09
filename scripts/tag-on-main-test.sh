#!/usr/bin/env bash
# Tests for scripts/tag-on-main.sh, on temp git repos only. Run: bash scripts/tag-on-main-test.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
check="$here/tag-on-main.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# The tests' git ignores the user's and the system's settings (signing, hooks, the default branch),
# and never looks above the temp folder for a repository.
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_CEILING_DIRECTORIES=$tmp
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.invalid
export GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.invalid
passed=0
failed=0

ok() { passed=$((passed + 1)); }
not_ok() {
  failed=$((failed + 1))
  printf 'not ok: %s\n%s\n' "$1" "$2"
}
# expect <name> pass|fail <text the output holds> <folder to run in> <args...>
expect() {
  local name=$1 want=$2 text=$3 dir=$4 out status=0
  shift 4
  out=$(cd "$dir" && bash "$check" "$@" 2>&1) || status=$?
  if [ "$want" = pass ] && [ "$status" -ne 0 ]; then
    not_ok "$name should pass" "$out"
  elif [ "$want" = fail ] && [ "$status" -eq 0 ]; then
    not_ok "$name should fail" "$out"
  elif ! grep -qF -- "$text" <<<"$out"; then
    not_ok "$name should say: $text" "$out"
  else
    ok
  fi
}
commit() {
  git -C "$1" commit -q --allow-empty -m "$2"
  git -C "$1" rev-parse HEAD
}

# The origin: main has first and second, then a merge of the branch "merged"; "side" never merges.
origin=$tmp/origin
git init -q -b main "$origin"
first=$(commit "$origin" first)
second=$(commit "$origin" second)
git -C "$origin" switch -q -c side
side=$(commit "$origin" side)
git -C "$origin" switch -q -c merged main
merged=$(commit "$origin" merged)
git -C "$origin" switch -q main
git -C "$origin" merge -q --no-ff -m merge merged
tip=$(git -C "$origin" rev-parse main)
git -C "$origin" tag -a v9.9.9 -m "on main" "$second"
git -C "$origin" tag -a v9.9.8 -m "on side" "$side"

# A full clone, as the workflow's checkout with fetch-depth: 0 makes one (origin/*, every tag).
clone=$tmp/clone
git clone -q "file://$origin" "$clone"
expect "main's tip" pass "$tip is on origin/main" "$clone" "$tip"
expect "an older commit on main" pass "$first is on origin/main" "$clone" "$first"
expect "a merged branch's commit" pass "$merged is on origin/main" "$clone" "$merged"
expect "an annotated tag on main, by its object" pass "$second is on origin/main" "$clone" \
  "$(git -C "$origin" rev-parse v9.9.9)"
expect "an annotated tag on main, by name" pass "$second is on origin/main" "$clone" v9.9.9
expect "a commit only on another branch" fail "$side isn't on origin/main" "$clone" "$side"
expect "an annotated tag on another branch" fail "$side isn't on origin/main" "$clone" v9.9.8
expect "every failure publishes nothing" fail "nothing is published" "$clone" "$side"
expect "a main that isn't there" fail "origin/nope isn't in this checkout" "$clone" "$second" origin/nope
expect "an unknown commit" fail "isn't a commit in this checkout" "$clone" \
  0123456789abcdef0123456789abcdef01234567
shallow=$tmp/shallow
git clone -q --depth 1 "file://$origin" "$shallow"
expect "a shallow checkout" fail "the checkout is shallow" "$shallow" "$tip"
mkdir "$tmp/plain"
expect "a folder that isn't a checkout" fail "this isn't a git checkout" "$tmp/plain" "$tip"
expect "no commit given" fail "usage" "$clone"
# A tag called origin/main would win over the remote branch if the script looked up the short name.
git -C "$clone" tag origin/main "$side"
expect "a tag called origin/main" fail "$side isn't on origin/main" "$clone" "$side"

printf '%s passed, %s failed\n' "$passed" "$failed"
[ "$failed" -eq 0 ]
