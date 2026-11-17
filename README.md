# Augur

A small Windows overlay for League of Legends' ARAM: Mayhem. At each augment pick it shows a tier
letter for your champion above each card, plus a line when an offer fits an augment you already
took. It never shows win rates and never says which card to pick.

## One-time setup (Linux dev machine)

    rustup target add x86_64-pc-windows-gnu
    cargo install --locked cargo-zigbuild@0.24.1
    mise install            # zig 0.14.1, from mise.toml

## Everyday commands

    cargo test                                   # all logic tests, on Linux
    scripts/build-windows.sh                     # target/x86_64-pc-windows-gnu/release/augur.exe
