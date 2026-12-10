#!/usr/bin/env bash
# Fails unless a release tag is newer than the latest published release, so an older tag never
# becomes Latest, which every new install downloads. The release workflow runs it (job on-main)
# before the release job.
#
# Usage: scripts/tag-newer-than-latest.sh <tag, e.g. v1.2.3>. Needs gh with GH_TOKEN, and
# GITHUB_REPOSITORY.
set -euo pipefail
tag=${1:?usage: tag-newer-than-latest.sh <tag>}

fail() {
  echo "::error::$*; nothing is published"
  exit 1
}

# vX.Y.Z, with no leading zeros, as augur-sign reads versions.
part='(0|[1-9][0-9]*)'
re="^v$part\.$part\.$part\$"
[[ $tag =~ $re ]] || fail "$tag isn't a version tag (vX.Y.Z)"
new=("${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}" "${BASH_REMATCH[3]}")
# gh's own message, if any, goes to the log on stderr.
latest=$(gh api "repos/${GITHUB_REPOSITORY:?}/releases/latest" --jq .tag_name) ||
  fail "couldn't read the latest release"
[[ $latest =~ $re ]] || fail "the latest release's tag, $latest, isn't a version tag"
old=("${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}" "${BASH_REMATCH[3]}")
for i in 0 1 2; do
  if ((new[i] > old[i])); then
    echo "$tag is newer than the latest release, $latest"
    exit 0
  fi
  ((new[i] == old[i])) || break
done
fail "$tag isn't newer than the latest release, $latest"
