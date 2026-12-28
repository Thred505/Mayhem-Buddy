#!/usr/bin/env bash
# Cross-compile the app (augur-app.exe) and the launcher (augur.exe) for Windows
# (x86_64-pc-windows-gnu) with zig as the linker.
# Paths from this machine (the home folder, the cargo and rustup folders, the standard library's
# sources, the repo, and the target folder: CARGO_TARGET_DIR, or the repo's target/) are rewritten
# in the exe to ~, /cargo, /rustup, /rustc/<commit>, /augur and /target, so an exe built here
# names no user. The build fails if one is still there.
# lld would write the link time into each exe's header; -Brepro has it write a hash of the exe
# there instead, so two builds of the same code give the same files. The build fails if an exe's
# header stamp isn't that hash.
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
# Cargo builds under CARGO_TARGET_DIR when it's set (each worktree can have its own), else in the
# repo's target/. Either way that folder is remapped to /target, after the repo's remap so that it
# wins for a folder inside the repo: an exe then names it the same wherever it was built. It's
# made first so that its first build is remapped too. A relative one is from the repo root, where
# cargo runs; it's made absolute first, so only full paths are looked for in the exe (a bare
# "target/" is in every remapped path).
target_dir=${CARGO_TARGET_DIR:-target}
mkdir -p "$target_dir"
remap "$(cd "$target_dir" && pwd)" /target
# zig takes -Brepro (not GNU ld's --no-insert-timestamp) and passes it on to lld, which then also
# writes a "repro" debug entry holding the hash. It's a rustflag for the Windows units only
# (cargo gives build scripts none when --target is given). A change of rustflags rebuilds the
# Windows units, so no exe linked before keeps its link time. It needs quotes for shellcheck only.
rustflags=("${remaps[@]}" '-Clink-arg=-Wl,-Brepro')

# RUSTFLAGS and CARGO_ENCODED_RUSTFLAGS override every other rustflags source in cargo, so when
# the caller set one, the remaps and -Brepro are added to it. Otherwise they go in as
# build.rustflags, which cargo merges with build.rustflags from config files and
# CARGO_BUILD_RUSTFLAGS.
config=()
if [ -n "${CARGO_ENCODED_RUSTFLAGS+set}" ] || [ -n "${RUSTFLAGS+set}" ]; then
  flags=()
  if [ -n "${CARGO_ENCODED_RUSTFLAGS+set}" ]; then
    IFS=$'\x1f' read -r -d '' -a flags < <(printf '%s' "$CARGO_ENCODED_RUSTFLAGS") || true
  else
    read -r -d '' -a flags <<<"$RUSTFLAGS" || true
  fi
  flags+=("${rustflags[@]}")
  CARGO_ENCODED_RUSTFLAGS=$(IFS=$'\x1f'; printf '%s' "${flags[*]}")
  export CARGO_ENCODED_RUSTFLAGS
  unset RUSTFLAGS
else
  list=""
  for flag in "${rustflags[@]}"; do
    # TOML literal strings, which take any character but ' and a line break.
    case $flag in *"'"* | *$'\n'*)
      echo "error: can't pass a path with ' or a line break to cargo: $flag" >&2
      exit 1
    esac
    list+="${list:+, }'$flag'"
  done
  config=(--config "build.rustflags = [$list]")
fi

release=$target_dir/x86_64-pc-windows-gnu/release
leaked=0
unstamped=0
# Off CI, the user name must not be there at all, for example in a path outside the home folder.
# CI's "runner" is too common a word to look for, and short names likewise.
user=$(id -un 2>/dev/null || true)
check() {
  local exe=$1 left=0
  file "$exe"
  ls -la "$exe"
  # The header stamp must be the hash -Brepro writes, which lld puts in a repro debug entry too.
  if ! python3 -I - "$exe" <<'EOF'
import struct, sys

path = sys.argv[1]
try:
    b = open(path, "rb").read()
    pe = struct.unpack_from("<I", b, 0x3C)[0]
    if b[pe:pe + 4] != b"PE\0\0":
        raise ValueError("no PE signature")
    sections, stamp = struct.unpack_from("<HI", b, pe + 6)
    opt_size = struct.unpack_from("<H", b, pe + 20)[0]
    opt = pe + 24
    count_at, dirs_at = {0x10B: (92, 96), 0x20B: (108, 112)}[struct.unpack_from("<H", b, opt)[0]]
    rva, size = struct.unpack_from("<II", b, opt + dirs_at + 6 * 8)
    if struct.unpack_from("<I", b, opt + count_at)[0] < 7:
        size = 0
    repro = []
    for i in range(sections):
        vsize, va, raw_size, raw = struct.unpack_from("<8xIIII", b, opt + opt_size + 40 * i)
        if size and va <= rva < va + max(vsize, raw_size):
            for e in range(size // 28):
                entry_stamp, kind = struct.unpack_from("<4xI4xI", b, raw + rva - va + 28 * e)
                if kind == 16:
                    repro.append(entry_stamp)
except (OSError, KeyError, ValueError, struct.error) as e:
    sys.exit(f"error: {path}: its PE header can't be read ({e})")
if stamp not in repro:
    sys.exit(f"error: {path}: its header stamp 0x{stamp:08x} is not a build hash (no -Brepro), so two builds"
             " of the same code would differ")
print(f"  header stamp 0x{stamp:08x}, the build's hash")
EOF
  then
    unstamped=1
  fi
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

# The app and the launcher are built in separate runs: in one run cargo would give the app the
# launcher's ureq features too. Each exe is checked as soon as it's built, so a failed second build
# never leaves an unchecked first one. (The ${config[@]+...} form keeps bash before 4.4 from calling
# an empty array unbound.)
for build in augur:augur-app.exe augur-launcher:augur.exe; do
  package=${build%%:*}
  exe=$release/${build#*:}
  rm -f "$exe.paths-left"
  mise exec -- cargo zigbuild --release --locked --target x86_64-pc-windows-gnu -p "$package" ${config[@]+"${config[@]}"}
  check "$exe"
done

if [ "$leaked" -ne 0 ] || [ "$unstamped" -ne 0 ]; then
  echo "(One cause: a target.<triple> or target.'cfg(...)' rustflags setting, or" >&2
  echo "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS, makes cargo ignore build.rustflags and so the" >&2
  echo "remaps and -Brepro; set RUSTFLAGS instead.)" >&2
fi
[ "$leaked" -eq 0 ] && [ "$unstamped" -eq 0 ]
