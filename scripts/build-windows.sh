#!/usr/bin/env bash
# Cross-compile the app (augur-app.exe) and the launcher (augur.exe) for Windows
# (x86_64-pc-windows-gnu) with zig as the linker.
# Paths from this machine (the home folder, the cargo and rustup folders, the standard library's
# sources, the repo) are rewritten in the exe to ~, /cargo, /rustup, /rustc/<commit> and /augur,
# so an exe built here names no user. The build fails if one is still there.
# Both build with --locked: cargo stops rather than change Cargo.lock, so a release never takes a
# crate version the lock doesn't name. (CI's earlier lint and test runs are locked too.)
set -euo pipefail
cd "$(dirname "$0")/.."
rustc=${RUSTC:-rustc}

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
sysroot=$(mise exec -- "$rustc" --print sysroot)
commit=$(mise exec -- "$rustc" -vV | sed -n 's/^commit-hash: //p')
home=${HOME:-}
remap "$home" "~"
remap "${CARGO_HOME:-$home/.cargo}" /cargo
remap "${RUSTUP_HOME:-$home/.rustup}" /rustup
# Only there when the rust-src component is installed (not in CI).
remap "$sysroot/lib/rustlib/src/rust" "/rustc/${commit:-unknown}"
remap "$(pwd)" /augur

# RUSTFLAGS and CARGO_ENCODED_RUSTFLAGS override every other rustflags source in cargo, so when
# the caller set one, the remaps are added to it. Otherwise they go in as build.rustflags, which
# cargo merges with build.rustflags from config files and CARGO_BUILD_RUSTFLAGS.
config=()
if [ -n "${CARGO_ENCODED_RUSTFLAGS+set}" ] || [ -n "${RUSTFLAGS+set}" ]; then
  flags=()
  if [ -n "${CARGO_ENCODED_RUSTFLAGS+set}" ]; then
    IFS=$'\x1f' read -r -d '' -a flags < <(printf '%s' "$CARGO_ENCODED_RUSTFLAGS") || true
  else
    read -r -d '' -a flags <<<"$RUSTFLAGS" || true
  fi
  flags+=("${remaps[@]}")
  CARGO_ENCODED_RUSTFLAGS=$(IFS=$'\x1f'; printf '%s' "${flags[*]}")
  export CARGO_ENCODED_RUSTFLAGS
  unset RUSTFLAGS
else
  list=""
  for flag in "${remaps[@]}"; do
    # TOML literal strings, which take any character but ' and a line break.
    case $flag in *"'"* | *$'\n'*)
      echo "error: can't pass a path with ' or a line break to cargo: $flag" >&2
      exit 1
    esac
    list+="${list:+, }'$flag'"
  done
  config=(--config "build.rustflags = [$list]")
fi

release=target/x86_64-pc-windows-gnu/release
leaked=0
# Off CI, the user name must not be there at all, for example in a path outside the home folder.
# CI's "runner" is too common a word to look for, and short names likewise.
user=$(id -un 2>/dev/null || true)
check() {
  local exe=$1 left=0
  file "$exe"
  ls -la "$exe"
  for dir in "${private_dirs[@]}"; do
    [ "${#dir}" -gt 1 ] || continue
    if LC_ALL=C grep -a -F -q -- "$dir/" "$exe"; then
      echo "error: $exe still contains the path $dir/" >&2
      left=1
    fi
  done
  if [ -z "${GITHUB_ACTIONS:-}" ] && [ "${#user}" -ge 5 ] && LC_ALL=C grep -a -F -w -q -- "$user" "$exe"; then
    echo "error: $exe still contains the user name $user" >&2
    left=1
  fi
  if [ "$left" -ne 0 ]; then
    mv -f "$exe" "$exe.paths-left"
    echo "  $exe is kept as $exe.paths-left, not to be handed out." >&2
    leaked=1
  fi
}

# augur.exe carries a load config (crates/augur-launcher/src/main.rs, _load_config_used), so Windows
# loads its DLLs from System32 only, never from the folder it's in (often Downloads). objdump's line
# for it reads "Entry a <RVA> <size> Load Configuration Directory": no RVA means there is none.
bad=0
load_config() {
  local exe=$1 line rva size
  line=$(LC_ALL=C objdump -p "$exe" 2>/dev/null | grep 'Load Configuration Directory' || true)
  read -r _ _ rva size _ <<<"$line"
  if [ -z "$line" ] || [ "$((16#${rva:-0}))" -eq 0 ] || [ "${size:-}" != 00000070 ]; then
    echo "error: $exe has no load config (objdump: ${line:-nothing}), so Windows would look for its DLLs in its own folder first" >&2
    mv -f "$exe" "$exe.load-config-missing"
    echo "  $exe is kept as $exe.load-config-missing, not to be handed out." >&2
    bad=1
  fi
}

# The app and the launcher are built in separate runs: in one run cargo would give the app the
# launcher's ureq features too. Each exe is checked as soon as it's built, so a failed second build
# never leaves an unchecked first one. (The ${config[@]+...} form keeps bash before 4.4 from calling
# an empty array unbound.)
for build in augur:augur-app.exe augur-launcher:augur.exe; do
  package=${build%%:*}
  exe=$release/${build#*:}
  rm -f "$exe.paths-left" "$exe.load-config-missing"
  mise exec -- cargo zigbuild --release --locked --target x86_64-pc-windows-gnu -p "$package" ${config[@]+"${config[@]}"}
  check "$exe"
  if [ "$package" = augur-launcher ] && [ -f "$exe" ]; then
    load_config "$exe"
  fi
done

if [ "$leaked" -ne 0 ]; then
  echo "(One cause: a target.<triple> or target.'cfg(...)' rustflags setting, or" >&2
  echo "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS, makes cargo ignore build.rustflags and so the" >&2
  echo "remaps; set RUSTFLAGS instead.)" >&2
fi
exit $((leaked || bad))
