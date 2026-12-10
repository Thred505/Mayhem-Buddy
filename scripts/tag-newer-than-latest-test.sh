#!/usr/bin/env bash
# Tests for scripts/tag-newer-than-latest.sh, with a stand-in gh on PATH that answers what each case
# sets. Run: bash scripts/tag-newer-than-latest-test.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
check="$here/tag-newer-than-latest.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/bin"
cat >"$tmp/bin/gh" <<'EOF'
#!/usr/bin/env bash
# The stand-in gh: "api repos/<repo>/releases/latest --jq .tag_name" only.
[ "$*" = "api repos/owner/repo/releases/latest --jq .tag_name" ] || { echo "stand-in gh: unexpected $*" >&2; exit 2; }
[ -z "${STUB_ERR:-}" ] || echo "$STUB_ERR" >&2
[ -z "${STUB_OUT:-}" ] || echo "$STUB_OUT"
exit "${STUB_STATUS:-0}"
EOF
chmod +x "$tmp/bin/gh"
passed=0
failed=0

ok() { passed=$((passed + 1)); }
not_ok() {
  failed=$((failed + 1))
  printf 'not ok: %s\n%s\n' "$1" "$2"
}
# expect <name> pass|fail <text the output holds> <tag> <gh's stdout> [<gh's stderr> [<gh's status>]]
expect() {
  local name=$1 want=$2 text=$3 tag=$4 out status=0
  out=$(PATH="$tmp/bin:$PATH" GITHUB_REPOSITORY=owner/repo STUB_OUT=$5 STUB_ERR=${6:-} STUB_STATUS=${7:-0} \
    bash "$check" "$tag" 2>&1) || status=$?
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

expect "a newer patch" pass "v0.6.5 is newer than the latest release, v0.6.4" v0.6.5 v0.6.4
expect "a newer minor" pass "is newer" v0.7.0 v0.6.9
expect "a newer major" pass "is newer" v1.0.0 v0.99.99
expect "numbers, not text" pass "is newer" v0.10.0 v0.9.9
expect "the same tag" fail "v0.6.4 isn't newer than the latest release, v0.6.4" v0.6.4 v0.6.4
expect "an older minor with a bigger patch" fail "isn't newer" v0.5.9 v0.6.4
expect "an older patch" fail "isn't newer" v0.6.3 v0.6.4
expect "gh fails" fail "couldn't read the latest release" v0.6.5 "" "gh: Not Found (HTTP 404)" 1
expect "gh's message is in the log" fail "HTTP 404" v0.6.5 "" "gh: Not Found (HTTP 404)" 1
expect "a warning from gh with a good answer" pass "is newer" v0.6.5 v0.6.4 "warning: something" 0
expect "a tag with two numbers" fail "v0.6 isn't a version tag" v0.6 v0.6.4
expect "a tag with a leading zero" fail "v0.06.5 isn't a version tag" v0.06.5 v0.6.4
expect "a tag with no v" fail "isn't a version tag" 0.6.5 v0.6.4
expect "a Latest that isn't a version" fail "the latest release's tag, nightly, isn't a version tag" v0.6.5 nightly
if out=$(PATH="$tmp/bin:$PATH" bash "$check" 2>&1); then not_ok "no tag given should fail" "$out"; else ok; fi

printf '%s passed, %s failed\n' "$passed" "$failed"
[ "$failed" -eq 0 ]
