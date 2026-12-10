#!/usr/bin/env bash
# Tests for scripts/build-windows.sh without building anything: a copy of it runs in a temp repo
# with a stand-in mise on PATH, which records each cargo run and writes a dummy exe for the
# script's checks. Run: bash scripts/build-windows-test.sh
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
    # Where cargo puts it: under CARGO_TARGET_DIR when it's set.
    release=${CARGO_TARGET_DIR:-target}/x86_64-pc-windows-gnu/release
    mkdir -p "$release"
    printf 'MZ stand-in\n' >"$release/$exe"
    # A path a real exe holds, given as is, or the target folder's own full path when it leaked.
    [ -z "${STUB_EXE_PATH:-}" ] || printf '%s\n' "$STUB_EXE_PATH" >>"$release/$exe"
    [ -z "${STUB_LEAK:-}" ] || printf '%s/build/x.rs\n' "$(cd "$release/../.." && pwd)" >>"$release/$exe"
    ;;
  *) echo "stand-in mise: unexpected exec $*" >&2; exit 2 ;;
esac
EOF
chmod +x "$tmp/bin/mise"
passed=0
failed=0
ok() { passed=$((passed + 1)); }
not_ok() {
  failed=$((failed + 1))
  printf 'not ok: %s\n%s\n' "$1" "$2"
}

status=0
out=$(env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS -u RUSTC -u CARGO_TARGET_DIR PATH="$tmp/bin:$PATH" \
  STUB_SYSROOT="$tmp/sysroot" STUB_LOG="$log" bash "$tmp/repo/scripts/build-windows.sh" 2>&1) || status=$?
if [ "$status" -eq 0 ]; then ok; else not_ok "the script should succeed with the stand-in" "$out"; fi
runs=$(grep -cx zigbuild "$log" || true)
if [ "$runs" = 2 ]; then ok; else not_ok "two cargo zigbuild runs, got $runs" "$(cat "$log")"; fi
locked=$(grep -cx -- --locked "$log" || true)
if [ "$locked" = 2 ]; then ok; else not_ok "each cargo zigbuild run has --locked, got $locked" "$(cat "$log")"; fi
for package in augur augur-launcher; do
  if grep -qx -- "$package" "$log"; then ok; else not_ok "a run builds $package" "$(cat "$log")"; fi
done

# With CARGO_TARGET_DIR set (each worktree has its own), the exes are checked and kept there,
# and that folder is remapped like the others.
other=$tmp/other-target
: >"$log"
rm -rf "$tmp/repo/target"
status=0
out=$(env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS -u RUSTC CARGO_TARGET_DIR="$other" PATH="$tmp/bin:$PATH" \
  STUB_SYSROOT="$tmp/sysroot" STUB_LOG="$log" bash "$tmp/repo/scripts/build-windows.sh" 2>&1) || status=$?
if [ "$status" -eq 0 ]; then ok; else not_ok "the script should succeed with CARGO_TARGET_DIR set" "$out"; fi
for exe in augur-app.exe augur.exe; do
  if [ -f "$other/x86_64-pc-windows-gnu/release/$exe" ]; then ok; else
    not_ok "$exe is kept under CARGO_TARGET_DIR" "$out"
  fi
done
if [ ! -e "$tmp/repo/target" ]; then ok; else not_ok "nothing goes to the repo's target folder" "$out"; fi
if grep -qF -- "--remap-path-prefix=$other=/target" "$log"; then ok; else
  not_ok "CARGO_TARGET_DIR is remapped to /target" "$(cat "$log")"
fi

# A relative CARGO_TARGET_DIR is from the repo root, where the script runs cargo.
: >"$log"
status=0
out=$(cd "$tmp" && env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS -u RUSTC CARGO_TARGET_DIR=rel-target \
  PATH="$tmp/bin:$PATH" STUB_SYSROOT="$tmp/sysroot" STUB_LOG="$log" bash "$tmp/repo/scripts/build-windows.sh" 2>&1) ||
  status=$?
if [ "$status" -eq 0 ] && [ -f "$tmp/repo/rel-target/x86_64-pc-windows-gnu/release/augur-app.exe" ]; then ok; else
  not_ok "a relative CARGO_TARGET_DIR is from the repo root" "$out"
fi
if grep -qF -- "--remap-path-prefix=$tmp/repo/rel-target=/target" "$log"; then ok; else
  not_ok "a relative CARGO_TARGET_DIR is remapped by its full path" "$(cat "$log")"
fi

# A target folder with a common name (here "target", as cargo's own): the exe holds its remapped
# paths, /target/…, and is kept.
status=0
out=$(cd "$tmp" && env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS -u RUSTC CARGO_TARGET_DIR=target \
  STUB_EXE_PATH=/target/x86_64-pc-windows-gnu/release/build/ring-0/out/x.rs PATH="$tmp/bin:$PATH" \
  STUB_SYSROOT="$tmp/sysroot" STUB_LOG="$log" bash "$tmp/repo/scripts/build-windows.sh" 2>&1) || status=$?
if [ "$status" -eq 0 ] && [ ! -e "$tmp/repo/target/x86_64-pc-windows-gnu/release/augur-app.exe.paths-left" ]; then
  ok
else
  not_ok "an exe holding only /target/… paths is kept, whatever the folder is called" "$out"
fi

# An exe that still holds CARGO_TARGET_DIR's own path is refused and kept aside.
leak=$tmp/leak-target
status=0
out=$(env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS -u RUSTC CARGO_TARGET_DIR="$leak" STUB_LEAK=1 \
  PATH="$tmp/bin:$PATH" STUB_SYSROOT="$tmp/sysroot" STUB_LOG="$log" bash "$tmp/repo/scripts/build-windows.sh" 2>&1) ||
  status=$?
if [ "$status" -ne 0 ] && [ -f "$leak/x86_64-pc-windows-gnu/release/augur-app.exe.paths-left" ]; then ok; else
  not_ok "an exe holding CARGO_TARGET_DIR's path is refused" "$out"
fi

printf '%s passed, %s failed\n' "$passed" "$failed"
[ "$failed" -eq 0 ]
