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
# A small PE: one .rdata section holding a "repro" debug entry (type 16) whose stamp is the
# header's, as lld writes with -Brepro. "other" gives the entry another stamp; "codeview" makes it
# a CodeView entry (type 2) with the header's link time, as lld writes for an unstripped exe
# without the flag; "time" writes the entry but no debug directory pointing at it (a link time,
# as a stripped exe without the flag), so a reader must go through the directory; "none" writes
# no PE at all.
cat >"$tmp/pe.py" <<'EOF'
import struct, sys

path, mode = sys.argv[1:3]
if mode == "none":
    open(path, "wb").write(b"MZ stand-in\n")
    sys.exit()
stamp = 0x5A17C0DE if mode in ("repro", "other") else 0x6B32C0CE
kind = 2 if mode == "codeview" else 16
dos = bytearray(64)
dos[0:2] = b"MZ"
struct.pack_into("<I", dos, 0x3C, 64)
coff = b"PE\0\0" + struct.pack("<HHIIIHH", 0x8664, 1, stamp, 0, 0, 240, 0x22)
opt = bytearray(240)
struct.pack_into("<H", opt, 0, 0x20B)
struct.pack_into("<I", opt, 108, 16)
if mode != "time":
    struct.pack_into("<II", opt, 112 + 6 * 8, 0x1000, 28)
section = struct.pack("<8sIIIIIIHHI", b".rdata", 0x200, 0x1000, 0x200, 0x200, 0, 0, 0, 0, 0x40000040)
entry = struct.pack("<IIHHIIII", 0, stamp + (mode == "other"), 0, 0, kind, 0, 0, 0)
open(path, "wb").write((bytes(dos) + coff + bytes(opt) + section).ljust(0x200, b"\0") + entry.ljust(0x200, b"\0"))
EOF
export STUB_PE=$tmp/pe.py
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
    printf 'encoded rustflags: %s\n' "$(printf '%s' "${CARGO_ENCODED_RUSTFLAGS-}" | tr '\037' ' ')" >>"$STUB_LOG"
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
    python3 -I "$STUB_PE" "$release/$exe" "${STUB_STAMP:-repro}"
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
brepro=$(grep -c -- "'-Clink-arg=-Wl,-Brepro'" "$log" || true)
if [ "$brepro" = 2 ]; then ok; else not_ok "each run's build.rustflags has -Brepro, got $brepro" "$(cat "$log")"; fi
stamped=$(grep -c "header stamp 0x5a17c0de, the build's hash" <<<"$out" || true)
if [ "$stamped" = 2 ]; then ok; else not_ok "both exes' stamps are read as the build hash, got $stamped" "$out"; fi
# After the repo's /augur remap, since rustc applies the last one that matches.
config_line=$(grep -F -- "--remap-path-prefix=$tmp/repo/target=/target" "$log" | head -1 || true)
case $config_line in
  *"'--remap-path-prefix=$tmp/repo=/augur'"*"'--remap-path-prefix=$tmp/repo/target=/target'"*) ok ;;
  *) not_ok "the repo's own target/ is remapped to /target, after the repo's /augur" "$(cat "$log")" ;;
esac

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

# A caller's RUSTFLAGS: -Brepro joins it, with the remaps, in CARGO_ENCODED_RUSTFLAGS.
: >"$log"
status=0
out=$(env -u CARGO_ENCODED_RUSTFLAGS -u RUSTC -u CARGO_TARGET_DIR RUSTFLAGS=-Ctarget-cpu=x86-64 PATH="$tmp/bin:$PATH" \
  STUB_SYSROOT="$tmp/sysroot" STUB_LOG="$log" bash "$tmp/repo/scripts/build-windows.sh" 2>&1) || status=$?
both=$(grep -c '^encoded rustflags: -Ctarget-cpu=x86-64 .*-Clink-arg=-Wl,-Brepro' "$log" || true)
if [ "$status" -eq 0 ] && [ "$both" = 2 ]; then ok; else
  not_ok "with RUSTFLAGS set, each run's encoded rustflags hold it and -Brepro, got $both" "$(cat "$log")"
fi

# An exe without the build hash fails the build, and stays where it is (it holds nothing private).
for mode in time other codeview none; do
  status=0
  out=$(env -u RUSTFLAGS -u CARGO_ENCODED_RUSTFLAGS -u RUSTC -u CARGO_TARGET_DIR STUB_STAMP=$mode PATH="$tmp/bin:$PATH" \
    STUB_SYSROOT="$tmp/sysroot" STUB_LOG="$log" bash "$tmp/repo/scripts/build-windows.sh" 2>&1) || status=$?
  if [ "$status" -ne 0 ] && [ -f "$tmp/repo/target/x86_64-pc-windows-gnu/release/augur-app.exe" ]; then ok; else
    not_ok "an exe whose stamp isn't the build hash ($mode) fails the build and is kept" "$out"
  fi
done
case $out in *"can't be read"*) ok ;; *) not_ok "a file that isn't a PE is named as unreadable" "$out" ;; esac

printf '%s passed, %s failed\n' "$passed" "$failed"
[ "$failed" -eq 0 ]
