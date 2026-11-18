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

## Data

`data/starter.json` is compiled into augur.exe so it always starts, even offline. At startup
Augur fetches newer AramHex stats into `%LOCALAPPDATA%\Augur\data`.

    cargo run -p augur-data -- build      # re-download everything, rewrite data/ (about 50 MB)
    cargo run -p augur-data -- score Annie "Magic Missile" "Giant Slayer" --picked "Hand of Baron"

Rebuild once per patch, then commit `data/`.

### Tags

Synergy tags are drafted from each augment's text by keyword rules into `data/tags.auto.json`.
Never edit that file; the next build overwrites it. To change an augment's tags, add it to
`data/tags.edits.json` by name. The entry replaces the draft, and `[]` clears it:

    { "Magic Missile": ["ap"], "Giant Slayer": ["ad", "mobility"] }

Known tags: ap, ad, on-hit, crit, attack-speed, haste, tank, heal, shield, mobility, burn, execute.

## Reading the cards (build step 2)

On Windows, with League in Borderless or Windowed mode:

    augur.exe --check            # is English OCR installed, is a League game window open?
    augur.exe --check <folder>   # read every screenshot in the folder: PASS/FAIL, names, time, pixel check
    augur.exe --watch            # read the cards whenever they're up in a real game (Ctrl+C stops)

`--watch` captures nothing until a League game window is open and in front. It writes what it read to
`%LOCALAPPDATA%\Augur\logs\watch.log` and keeps the last 20 title bands it couldn't read as PNGs
beside it. If `--check` says English OCR is missing, add English (United States) in Windows
Settings > Time & language > Language & region.
