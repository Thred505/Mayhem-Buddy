#!/usr/bin/env bash
# Cross-compile augur.exe for Windows (x86_64-pc-windows-gnu) with zig as the linker.
set -euo pipefail
cd "$(dirname "$0")/.."
mise exec -- cargo zigbuild --release --target x86_64-pc-windows-gnu -p augur
exe=target/x86_64-pc-windows-gnu/release/augur.exe
file "$exe"
ls -la "$exe"
