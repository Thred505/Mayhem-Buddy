#!/usr/bin/env bash
# Publishes the checked data/ as one commit on main, then reads every file back anonymously.
#   data-publish.sh <base-sha> <artifact-dir> <report-dir> 3><out-file>
# Run in a checkout of main with push credentials. fd 3 gets only outcome=... and commit=<sha> lines;
# everything else goes to stderr. Exit: 0 published and read back; 3 main moved (nothing published);
# 4 published, read-back failed; 5 the push failed: refused by a rule, a permission or the login (outcome
# refused), or on the network three times (outcome failed); 6 data/ already equals main's;
# 1 failed before the push. Env: RAW_BASE, READBACK_SECONDS (default 720), PUSH_PAUSE (seconds between push
# tries, default 10), RUN_URL, GIT_REMOTE.
set -uo pipefail
base=${1:-} art=${2:-} r=${3:-}
remote=${GIT_REMOTE:-origin}
out() { printf '%s=%s\n' "$1" "$2" >&3; }
fail() { echo "$1" >&2; out outcome "${2:-failed}"; exit "${3:-1}"; }

export LC_ALL=C
# No hook in the checkout runs: git here holds the job's write token.
export GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=core.hooksPath GIT_CONFIG_VALUE_0=/dev/null
[[ $base =~ ^[0-9a-f]{40}$ ]] || fail "bad base"
[[ -d $art/data && -r $r/manifest.txt && -r $r/body.txt ]] || fail "the artifact or the report is missing"
art=$(cd "$art" && pwd) || fail "the artifact is missing"
r=$(cd "$r" && pwd) || fail "the report is missing"
cd "$(git rev-parse --show-toplevel)" || fail "not in a git checkout"
# Everything the read-back needs is settled before anything is committed.
raw=${RAW_BASE:-}
[[ -n $raw ]] || raw=https://raw.githubusercontent.com/${GITHUB_REPOSITORY:-}
[[ $raw != https://raw.githubusercontent.com/ ]] || fail "neither RAW_BASE nor GITHUB_REPOSITORY is set"
seconds=${READBACK_SECONDS:-720}
[[ $seconds =~ ^[0-9]+$ ]] || fail "READBACK_SECONDS is not a number"
pause=${PUSH_PAUSE:-10}
[[ $pause =~ ^[0-9]+$ ]] || fail "PUSH_PAUSE is not a number"
git fetch -q "$remote" main >&2 || fail "fetch failed"
target=$(git rev-parse "$remote/main") || fail "no $remote/main"
[[ $target == "$base" ]] || fail "main moved: $base -> $target" moved 3
git checkout -q --detach "$target" >&2 || fail "checkout failed"

(cd "$art" && sha256sum -c --strict --quiet "$r/manifest.txt") >&2 || fail "the artifact doesn't match the manifest"
# sha256sum's 64 hex digits and two spaces come first. No grep -q here: an early exit would SIGPIPE cut.
bad=$(cut -c67- "$r/manifest.txt" | grep -v '^data/' || true)
[[ -z $bad ]] || fail "the manifest names a file outside data/"
listed=$(cut -c67- "$r/manifest.txt" | sort)
present=$(cd "$art" && find data -type f | sort)
[[ $listed == "$present" ]] || fail "the artifact holds files the manifest doesn't list"

rm -rf data
cp -R "$art/data" data || fail "copy failed"
[[ -z $(git status --porcelain | grep -v '^.. data/' || true) ]] || fail "a change outside data/"

body=$(mktemp) || fail "no temp file"
trap 'rm -f "$body"' EXIT
cp "$r/body.txt" "$body"
[[ ${RUN_URL:-} =~ ^https://github\.com/[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+/actions/runs/[0-9]+$ ]] &&
  printf '\nBuilt and checked by the Data workflow: %s\n' "$RUN_URL" >> "$body"
if grep -qiE '/home/|/tmp/|/Users/' "$body"; then fail "the commit text holds a local path"; fi

git add data >&2 || fail "add failed"
if git diff --cached --quiet; then fail "data/ already equals main's" unchanged 6; fi
GIT_AUTHOR_NAME='github-actions[bot]' GIT_COMMITTER_NAME='github-actions[bot]' \
  GIT_AUTHOR_EMAIL='41898282+github-actions[bot]@users.noreply.github.com' \
  GIT_COMMITTER_EMAIL='41898282+github-actions[bot]@users.noreply.github.com' \
  git commit -q -F "$body" >&2 || fail "commit failed"
sha=$(git rev-parse HEAD)
# The commit holds only data/ paths, and exactly the files the manifest lists (an ignored file would be missing).
outside=$(git diff --name-only "$base" HEAD | grep -v '^data/' || true)
[[ -z $outside ]] || fail "the commit changes a file outside data/"
tracked=$(git ls-tree -r --name-only HEAD -- data | sort)
[[ $tracked == "$listed" ]] || fail "the committed files are not the manifest's files"

# Three tries. A push whose answer got lost may still have landed; non-fast-forward means another commit came
# first; a rule, a permission or the login says no again on every try (refused, which waits for a person); anything
# else is the network: tried again, then failed, which is transient (nothing reached main; the next run pushes again).
for try in 1 2 3; do
  msg=$(git push "$remote" "HEAD:refs/heads/main" 2>&1) && break
  echo "$msg" >&2
  remote_main=$(git ls-remote "$remote" refs/heads/main | cut -f1)
  if [[ $remote_main == "$sha" ]]; then
    echo "the push reported a failure but main is at $sha" >&2
    break
  elif grep -qE 'non-fast-forward|fetch first' <<< "$msg"; then
    fail "main moved during the push" moved 3
  elif grep -qiE 'GH0[0-9]{2}|protected branch|rule violation|declined|denied|could not read Username|Authentication failed|returned error: 40[13]' <<< "$msg"; then
    fail "the push was refused" refused 5
  elif ((try == 3)); then
    fail "the push failed three times" failed 5
  fi
  sleep "$pause"
done
out commit "$sha"

deadline=$((SECONDS + seconds))
# readback <ref>: every manifest file reads back anonymously with its sha256 before the deadline.
readback() {
  local sum f got left
  while read -r sum f; do
    until got=$(curl -sSfL --proto-redir =https --max-time 30 "$raw/$1/$f" 2>/dev/null | sha256sum | cut -c1-64) && [[ $got == "$sum" ]]; do
      left=$((deadline - SECONDS))
      ((left > 0)) || { echo "read-back: $1/$f doesn't match" >&2; return 1; }
      sleep $((left < 15 ? left : 15))
    done
  done < "$r/manifest.txt"
}
if ! readback "$sha" || ! readback main; then out outcome unverified; exit 4; fi
out outcome published
