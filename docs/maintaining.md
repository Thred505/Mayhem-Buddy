# Maintaining Augur

How Augur is built, tested, released and fed its data. What the app does is in the
[README](../README.md). The builds, releases and daily data runs happen on GitHub Actions; the
commands here are for working on the code and the hand-edited data files.

## One-time setup (Linux dev machine)

    rustup target add x86_64-pc-windows-gnu
    cargo install --locked cargo-zigbuild@0.24.1
    mise install            # zig 0.14.1, from mise.toml

## Everyday commands

    cargo test                                   # all logic tests, on Linux
    scripts/build-windows.sh                     # augur.exe and augur-app.exe in target/x86_64-pc-windows-gnu/release/
    cargo run -p augur-preview -- <folder> [<fonts folder>]   # the windows and the app icon as PNGs

`augur-preview` draws the windows exactly as the app lays them out, without a display. Give it a
folder holding `segoeui.ttf`, `seguisb.ttf` and `seguisbi.ttf` to preview them in Segoe UI; otherwise DejaVu Sans
stands in. Its `icon-256.png` is the one in `crates/augur/assets/`.

## Data

`data/starter.json` is compiled into augur-app.exe so it always starts, even offline. At startup
Augur checks AramHex and this repo for newer data (and CommunityDragon for a new patch's augment and
champion lists), shows what it downloads, and keeps it in `%LOCALAPPDATA%\Augur\data`.

    cargo run -p augur-data -- build      # re-download everything, rewrite data/ (about 65 MB)
    python3 -I scripts/data-action.py inputs --write data/sources/inputs.json   # record what it was built from
    cargo run -p augur-data -- score Annie "Magic Missile" "Giant Slayer" --picked "Hand of Baron"

Rebuild once per patch, then commit `data/`.

### How the data updates

Once a day, GitHub checks whether AramHex, ARAMKit or Data Dragon has moved on from what `data/` was
built from (it waits while CommunityDragon is still on another patch than Data Dragon), and whether main's
own inputs to it have changed since: the files edited by hand and the code that builds it (not the
workflow's own scripts: after a change there, start a run by hand with force ticked). When either has, it
rebuilds `data/`, runs every check and test a rebuild by hand runs, and checks that the last two
Augur releases still read the new files. Only when all of them pass does it commit the new `data/` to main,
and every Augur takes it at its next start. When anything stops it, nothing is published and an issue on
this repo says why; the next publish closes it. When only the play-style checks stop and the tiers
changed, the tiers publish on their own: the play styles stay as they were and the issue stays open. The
issue also tells the owner when AramHex has had newer numbers to build from for a while: after 2 days
without new tiers, or 7 without new play styles. An AramHex it can't read counts only after 7 days for
either, and an issue raised for an unreadable source alone closes on the next run that reads every source.
The daily run publishes only while the repository variable `DATA_AUTOPUBLISH` is `true`. A run started
by hand from the Actions tab only checks, unless you tick publish; while `DATA_AUTOPUBLISH` is `false`,
nothing publishes, ticked or not. The workflow is `.github/workflows/data.yml`.

### Tags

Synergy tags are drafted from each augment's text by keyword rules into `data/tags.auto.json`.
Never edit that file; the next build overwrites it. To change an augment's tags, add it to
`data/tags.edits.json` by name. The entry replaces the draft, and `[]` clears it:

    { "Magic Missile": ["ap"], "Giant Slayer": ["ad", "mobility"] }

Known tags: ap, ad, on-hit, crit, attack-speed, haste, tank, heal, shield, mobility, burn, execute.

### Play styles

Play styles are augment chains: which augments start and build one, who it suits, one line on how
to play it, and the items that fit. There are two kinds in `data/styles.json`:

- **Hand entries**, written in `data/styles.edits.json` by name and reviewed.
- **Auto entries** (`"source": "auto"`), made by every build from published data:
  - [arammayhem.com](https://arammayhem.com/data/)'s curated champion chains;
  - [ARAMKit](https://aramkit.com) augment pairs that do much better together than the champion's
    other pairs.

  Each augment in a chain must be C tier or better for that champion in AramHex (or have too few
  games to tell). Chains of one champion that share two augments are combined. An auto entry has
  no play line yet, so the line above the cards lists the augments still to pick; with only the one
  the chain is named after left, it says the chain's name alone. Its id names the champion and its
  first two augments, e.g. `auto-pantheon-steel-your-heart-tank-engine`.

The build checks every name and writes `data/styles.json` and `data/icons.bin`; never edit those
two. Their version goes up by one whenever anything in them changes. Never delete
`data/styles.json`; fix it instead, because a rebuilt list starts again at version 1, and every
installed Augur with a higher version ignores it.

    {
      "odd_kits": { "Jayce": "transforms" },
      "grants": { "haste": { "Recursion": "AbilityHaste" } },
      "styles": [{
        "id": "archmage-loop", "name": "Archmage loop", "kind": "generic",
        "roles": ["mage", "support", "tank"],
        "core": ["Archmage"], "support": ["Infinite Recursion", "Recursion"], "full": 3,
        "play": "Alternate your two loop spells; keep the others ready.",
        "items": { "ap": ["Cosmic Drive"], "ad": ["Spear of Shojin"] },
        "goal": { "type": "spell_loop", "loop_s": 0.75 },
        "overrides": { "Miss Fortune": { "spells": ["W", "E"] }, "Zilean": { "target": 200 } }
      }]
    }

- `kind`: `generic` suits every champion with one of its `roles` (assassin, fighter, mage,
  marksman, support, tank); `champion` suits only the `champions` it names.
- `core`: taking any one starts the style. `support`: augments that build it. `full`: how many
  picked members complete it (default 3).
- `items`: by the champion's damage type, AP or AD. That comes from its most-played ARAMKit build,
  else from the items of its most-played AramHex core build, else from its role.
- `goal`: `spell_loop` works out, per champion, the ability haste a two-spell Archmage loop needs.
  Each cast refunds `refund` (default: the first core augment's `RefundPercent`) of its base
  cooldown to the other spell; `loop_s` is how soon a spell must be back. The build also tries
  every rank of the two (1–5, R 1–3) and, when lower ranks need less haste than max ranks, keeps
  the best as the target's `hold`; when that saves 50 haste or more, Augur shows it:
  "Keep Q at rank 1 · haste 85 / 255 (510 maxed)". The two loop spells are the two basic spells
  with the shortest max-rank cooldown, unless another pair of basic spells shows a target at
  least 50 haste lower (its hold when Augur shows it, else max ranks) and needs no more at max
  ranks; then the pair that shows the lowest. `stat` sets one threshold, e.g.
  `{ "type": "stat", "stat": "crit", "target": 1.0 }`.
- `overrides`, per champion: `skip`, `spells`, `items`, `target` (a hand-set number instead of the
  math), and with a loop `target`, `hold` (e.g. `{ "ranks": { "E": 4 }, "value": 205 }`: lower
  ranks and the haste they need; it needs `spells` and must save 50 haste or more, the least
  Augur shows).
- `odd_kits`: champions whose kit breaks the cooldown math. They get no loop target unless an
  override sets their `spells` or `target`. Champions with an ammo, passive or zero-cooldown basic
  spell are flagged by themselves. The build prints every flagged champion as `review:`.
- `grants`: which data value of an augment counts toward a goal's stat, e.g. Recursion's
  `AbilityHaste` (60) counts as haste.
- **To fix an auto entry**, write a hand entry with the same `id`, e.g. to give it a play line or
  items. It replaces the auto one. `"skip_auto": ["<id>", …]` at the top leaves auto entries out.
  The build warns when a hand entry's `auto-` id no longer exists, or when it no longer shares two
  augments with the auto entry it replaces.
- **Traps:** arammayhem's single-augment "trap" labels become `traps` in the list. A trap gets no
  chain note on that champion's cards and never sits in that champion's auto chains. A combo of two
  or more augments labelled "trap" is left out: it's no chain.

The build also reads ARAMKit's champion files, one a second and only when ARAMKit publishes a new
data set. It keeps what passed in `data/sources/aramkit.json`, with no game counts and no rates but
the lifts of item paths and 4th items, and a stopped download resumes from there. Review files go to
`target/` and aren't committed:
`style-candidates.json` (augment pairs on eight or more champions' chains, ideas for hand entries)
and `style-auto-sources.json` (where each auto entry came from).

The build also reads from AramMeta (github.com/Lanternko/arammeta) once per build: git's ref list for
main's commit, then one file, `docs/api/tier-list.json`, at that commit. From it the list
keeps each champion's Weapon of Destiny item (the best legendary item held with it) when it is in at
least 20 % of that champion's Weapon of Destiny games and is a finished item the Abyss sells, with
AramHex's win rate for it when AramHex has one; without one, the item shows with no number. Picks
carried over from the previous patch are left out. The build prints the commit it read.

After a build, push `data/` to main: Augur fetches `data/styles.json` and `data/icons.bin` from
this repo at startup and takes them when their version is higher than the copy it has.

**Card reasons.** The build also writes `data/reasons.json`: for each champion, one short line on
each card that stands out (S and A: why it's strong; D: why it's weak), the pairs ARAMKit measures
as strong for that champion, and the cards that feed each other ("Feeds Goliath: size"). The lines
come from rules over Riot's spell tags (CommunityDragon's champion files, one a second), Data
Dragon's champion data, the AramHex tiers and DeepARAM's augment catalog and kit numbers. A hand
line in `data/styles.edits.json` replaces a computed one, and `""` removes it:

    "reasons": { "Tahm Kench": { "Goliath": "Big Tahm: size for the frontline" } }

Every line fits in 38 characters and never says which card to take or shows a rate; the build
stops on one that breaks either rule, and Augur refuses a downloaded or cached file with a line
over 38 characters or a '%' in it. `target/reasons-review.md` lists every champion's lines and the
rule behind each. Augur fetches `data/reasons.json` with the play-style list and takes it when
its version is higher. Never delete `data/reasons.json`; fix it instead, because a rebuild without
it starts again at version 1, and every installed Augur with a higher version ignores it.

## Builds on GitHub

Every push to main and every pull request runs the format check, both lints and the tests, then
builds `augur.exe` and `augur-app.exe` the same way `scripts/build-windows.sh` does. The exes are
attached to the run as the artifact `augur-exe` (Actions tab, kept 90 days).

To publish a release, tag a commit on main and push the tag:

    git tag v0.1.0
    git push origin v0.1.0

The same workflow then creates the release `v0.1.0` on the Releases page, with `augur.exe` to
download, and `augur-app.exe` with its signed manifest (`augur-app.json` and `augur-app.json.sig`)
for the launcher. It signs with the `release` environment's secret `AUGUR_SIGNING_KEY` and checks
the signature against the key built into the launcher (`crates/augur-sign/src/lib.rs`) before it
publishes anything. The tag must be `v` plus the version in Cargo.toml. It must also be on main:
a tag on any other commit publishes nothing.

A release that changes the launcher (`crates/augur-launcher`, what it uses of `crates/augur-sign`,
or their dependencies in `Cargo.lock`) sets `LAUNCHER_WANTED` in `crates/augur/src/main.rs` to its
own version, and moves the version rows of the two tests that pin it (in `main.rs` and
`run/tests/reader.rs`), in its version commit. Players on an older `augur.exe` (v0.6.5 or later;
earlier ones don't say their version) then see a line in the main window saying where the new one
is. A test fails while it is past the version in Cargo.toml, so it can't go in before the version
bump. Changes to tests or build scripts alone don't count.

## Card reader checks

On Windows, with League in Borderless or Windowed mode:

    augur.exe --check            # is English OCR installed, is a League game window open?
    augur.exe --check <folder>   # read every screenshot in the folder: PASS/FAIL, names, time, pixel check
    augur.exe --watch            # read the cards whenever they're up in a real game (Ctrl+C stops)

`--watch` captures nothing until a League game window is open and in front. It writes what it read to
`%LOCALAPPDATA%\Augur\logs\watch.log` (moved to `watch.old.log` past 5 MB) and keeps the
last 20 title bands it couldn't read as PNGs beside it. If `--check` says English OCR is
missing, add English (United States) in Windows Settings > Time & language > Language & region.
