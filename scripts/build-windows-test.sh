#!/usr/bin/env bash
# Tests for scripts/build-windows.sh without building anything: a copy of it runs in a temp repo
# with a stand-in mise on PATH, which records each cargo run and writes a dummy exe for the
# script's checks, and a stand-in objdump, which reports a load config for a dummy exe that says
# it has one. Run: bash scripts/build-windows-test.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/repo/scripts" "$tmp/bin" "$tmp/sysroot"
cp "$here/build-windows.sh" "$tmp/repo/scripts/"
log=$tmp/cargo-runs
cat >"$tmp/bin/mise" <<'EOF'
#!/usr/bin/env bash
# The stand-in mise: "exec -- <tool> …" only.
[ "$1" = exec ] && [ "$2" = -- ] || { echo "stand-in mise: unexpected $*" >&2; exit 2; }
shift 2
case "$1 ${2:-}" in
  "rustc --print") echo "$STUB_SYSROOT" ;;
  "rustc -vV") echo "commit-hash: 0000000" ;;
  "cargo zigbuild")
    # One argument a line, then a line with "end".
    printf '%s\n' "$@" end >>"$STUB_LOG"
    exe=
    while [ $# -gt 0 ]; do
      [ "$1" = -p ] && case $2 in augur) exe=augur-app.exe ;; augur-launcher) exe=augur.exe ;; esac
      shift
    done
    mkdir -p target/x86_64-pc-windows-gnu/release
    if [ "$exe" = augur.exe ] && [ "${STUB_LOAD_CONFIG:-}" = yes ]; then
      printf 'MZ stand-in with a load config\n' >"target/x86_64-pc-windows-gnu/release/$exe"
    else
      printf 'MZ stand-in\n' >"target/x86_64-pc-windows-gnu/release/$exe"
    fi
    ;;
  *) echo "stand-in mise: unexpected exec $*" >&2; exit 2 ;;
esac
EOF
chmod +x "$tmp/bin/mise"
cat >"$tmp/bin/objdump" <<'EOF2'
#!/usr/bin/env bash
# The stand-in objdump: "-p <exe>" only, and only the load config's line.
[ "$1" = -p ] || { echo "stand-in objdump: unexpected $*" >&2; exit 2; }
if grep -q 'load config' "$2"; then
  echo 'Entry a 0000000000012340 00000070 Load Configuration Directory'
else
  echo 'Entry a 0000000000000000 00000000 Load Configuration Directory'
fi
EOF2
chmod +x "$tmp/bin/objdump"
passed=0
failed=0
ok() { passed=$((passed + 1)); }
not_ok() {
  failed=$((failed + 1))
  printf 'not ok: %s\n%s\n' "$1" "$2"
}

status=0
out=$(env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS -u RUSTC PATH="$tmp/bin:$PATH" STUB_LOAD_CONFIG=yes \
  STUB_SYSROOT="$tmp/sysroot" STUB_LOG="$log" bash "$tmp/repo/scripts/build-windows.sh" 2>&1) || status=$?
if [ "$status" -eq 0 ]; then ok; else not_ok "the script should succeed with the stand-in" "$out"; fi
runs=$(grep -cx zigbuild "$log" || true)
if [ "$runs" = 2 ]; then ok; else not_ok "two cargo zigbuild runs, got $runs" "$(cat "$log")"; fi
locked=$(grep -cx -- --locked "$log" || true)
if [ "$locked" = 2 ]; then ok; else not_ok "each cargo zigbuild run has --locked, got $locked" "$(cat "$log")"; fi
for package in augur augur-launcher; do
  if grep -qx -- "$package" "$log"; then ok; else not_ok "a run builds $package" "$(cat "$log")"; fi
done

# An augur.exe without a load config: the build fails, and the exe is kept aside, not handed out.
release=$tmp/repo/target/x86_64-pc-windows-gnu/release
rm -rf "$tmp/repo/target"
status=0
out=$(env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS -u RUSTC -u STUB_LOAD_CONFIG PATH="$tmp/bin:$PATH" \
  STUB_SYSROOT="$tmp/sysroot" STUB_LOG="$log" bash "$tmp/repo/scripts/build-windows.sh" 2>&1) || status=$?
if [ "$status" -ne 0 ]; then ok; else not_ok "an augur.exe with no load config should fail the build" "$out"; fi
if grep -qF "augur.exe has no load config" <<<"$out"; then ok; else not_ok "it should say so" "$out"; fi
if [ -f "$release/augur.exe.load-config-missing" ] && [ ! -e "$release/augur.exe" ]; then
  ok
else
  not_ok "augur.exe should be kept as augur.exe.load-config-missing" "$(ls -la "$release" 2>&1)"
fi
if [ -f "$release/augur-app.exe" ]; then ok; else not_ok "the app needs no load config" "$(ls -la "$release" 2>&1)"; fi

printf '%s passed, %s failed\n' "$passed" "$failed"
[ "$failed" -eq 0 ]
