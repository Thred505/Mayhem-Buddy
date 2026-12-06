#!/usr/bin/env bash
# Cross-compile augur.exe for Windows (x86_64-pc-windows-gnu) with zig as the linker.
# Paths from this machine (the home folder, the cargo and rustup folders, the repo) are rewritten
# in the exe to ~, /cargo, /rustup, /rustc/<commit> and /augur, so an exe built here names no
# user. The build fails if one is still there.
set -euo pipefail
cd "$(dirname "$0")/.."

# Each folder is remapped in both spellings: as given, and with symlinks resolved. When several
# remaps match a path, rustc applies the last one, so the home folder comes first.
remaps=()
private_dirs=()
remap() {
  [ -d "$1" ] || return 0
  local real
  real=$(cd "$1" && pwd -P)
  remaps+=("--remap-path-prefix=$1=$2")
  private_dirs+=("$1")
  if [ "$real" != "$1" ]; then
    remaps+=("--remap-path-prefix=$real=$2")
    private_dirs+=("$real")
  fi
}
sysroot=$(mise exec -- rustc --print sysroot)
commit=$(mise exec -- rustc -vV | sed -n 's/^commit-hash: //p')
remap "$HOME" "~"
remap "${CARGO_HOME:-$HOME/.cargo}" /cargo
remap "${RUSTUP_HOME:-$HOME/.rustup}" /rustup
# The standard library's sources, as rustc's own builds name them.
remap "$sysroot/lib/rustlib/src/rust" "/rustc/${commit:-unknown}"
remap "$(pwd)" /augur

# The remaps go after any flags the caller set, in cargo's \x1f-separated form so paths with
# spaces survive.
flags=()
if [ -n "${CARGO_ENCODED_RUSTFLAGS+set}" ]; then
  [ -z "$CARGO_ENCODED_RUSTFLAGS" ] || IFS=$'\x1f' read -r -a flags <<<"$CARGO_ENCODED_RUSTFLAGS"
elif [ -n "${RUSTFLAGS:-}" ]; then
  read -r -a flags <<<"$RUSTFLAGS"
fi
flags+=("${remaps[@]}")
CARGO_ENCODED_RUSTFLAGS=$(IFS=$'\x1f'; printf '%s' "${flags[*]}")
export CARGO_ENCODED_RUSTFLAGS
unset RUSTFLAGS

mise exec -- cargo zigbuild --release --target x86_64-pc-windows-gnu -p augur
exe=target/x86_64-pc-windows-gnu/release/augur.exe
file "$exe"
ls -la "$exe"

leaked=0
for dir in "${private_dirs[@]}"; do
  [ "${#dir}" -gt 1 ] || continue
  if LC_ALL=C grep -a -F -q -- "$dir/" "$exe"; then
    echo "error: $exe still contains the path $dir/" >&2
    leaked=1
  fi
done
exit "$leaked"
