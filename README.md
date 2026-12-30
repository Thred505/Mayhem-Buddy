# Augur

A small Windows overlay for League of Legends' ARAM: Mayhem. At each augment pick it shows a tier
letter for your champion on each card, with the win rate it comes from (a letter from fewer games shows
alone), plus a short line on why a card stands out for your champion or goes with what you already
took. It never says which card to pick.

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

## Installing and updating

Download `augur.exe` from the Releases page once and keep it anywhere; it updates itself from then on.
At each start it checks the latest release. When there's a newer app, it downloads it (a small window
shows the progress, with Skip), checks it against the signed manifest, installs it as
`%LOCALAPPDATA%\Augur\app\augur-app.exe` and starts it; the startup window then says "Updated to v…".
It never updates while a game or Augur is running, and if a new app won't start, it goes back to the
one before. Its log is `%LOCALAPPDATA%\Augur\logs\launcher.log`, beside the app's `augur.log`. To
uninstall, delete `%LOCALAPPDATA%\Augur` and `augur.exe`.

If you have Augur 0.4 or older, that `augur.exe` is the app itself and never updates: download the new
`augur.exe` by hand once, in its place. From then on it updates itself.

## Running Augur

On Windows, with League in Borderless or Windowed mode, start `augur.exe` and leave it open. A small
window checks for new game data and shows what it downloads; "Use saved data" skips that, and the
download finishes in the background. Then the Augur window says what it's doing: waiting for
League, League open, in lobby, in game, or reading cards. If League is in Fullscreen it asks for
Borderless instead, because it can't see the cards then. The Options window has "Open logs", which
opens the logs folder.
Closing the window stops Augur. Starting `augur.exe` again while it runs brings its window
forward instead of opening a second one.

The overlay draws over League and lets clicks through. Augur asks Windows to keep it out of screen
captures and recordings, so streams and clips don't show its marks. If Windows refuses, augur.log
says so, the overlay shows anyway, and the card reader blanks the overlay's own marks out of what it
reads.

In a Mayhem champion select, once you hold a champion, it writes each benched champion's win rate
under its portrait on the League client.

It waits for the League client, then for a Mayhem game, and only then looks at the screen. At each
pick its log records what the overlay shows, for example:

    Cards: S 54.2% Mystic Punch | B 49.8% Sneakerhead, Strong with Magic Missile | few games Symphony of War

Each card gets one note: the play-style list's (see "Play styles" above) when one fits, else its card
reason. The lines above the cards and what to buy while you're dead are logged too:

    Cards: S 53.6% Archmage, unlocks Archmage loop | B 49.8% Sneakerhead | few games Symphony of War
    Cards: B 50.4% Recursion, +60 haste → 145 / 230 | A 52.1% Blade Waltz | C 48.3% Spin To Win
    Above the cards: Archmage loop: Alternate your two loop spells; … / haste 85 / 230 · Q 2.2 s, W 7.6 s
    Dead: Archmage loop · haste 85 / 230; buy Cosmic Drive, Malignance

Once a game it also logs `Live stats:`, the names of the stats the game sends; ability haste
must be among them for goal numbers to show.

It records each pick from your click on a card, and after the game it checks its picks against the
match history. Everything goes to `%LOCALAPPDATA%\Augur\logs`: `augur.log` for the run, each game's
lines in it. Each start, and each time it passes 5 MB, moves it to `augur.old.log`, and the one
before to `augur.old-2.log` and then `augur.old-3.log`, so the last three are kept.
When it sees cards it can't read, it saves that title band as `band-<time>.png` in the same
folder, at most 5 a game; those images are deleted when the game ends, and any left over from an
earlier run are deleted at startup. Once a game, after your first pick, it logs how many fields the
game's live data has and which have "augment" in their name; only when one has does it save their
names, never the values, as `live-fields-<time>.txt` in the same folder (the last 20 are kept).
`augur.exe --check` also says whether the League client is running and answering, and its window
mode. `augur.exe --data` prints the data summary.

`--check`, `--watch` and `--data` print to the terminal they're started from. `augur.exe` has no
console of its own, so cmd shows its prompt before the output; `start /wait augur.exe --check`
waits for it, and in PowerShell so does
`Start-Process augur.exe -ArgumentList '--check' -Wait -NoNewWindow`.

Of Riot's services, Augur talks only to the local APIs on 127.0.0.1, and checks their certificates
against Riot's root (`crates/augur-core/certs/riotgames.pem`). It also downloads public game data
(AramHex and this repo on GitHub, CommunityDragon), and the launcher checks this repo's releases
and downloads updates from them.
While the cards are up, or hidden for a moment (Tab, the shop, the game's hide button), it records where you click,
with a low-level mouse hook. In champion select it can set your summoner spells when you click a
suggestion (the client's own local API, the same one rune and spell import tools use). It never
sends game input and never reads game memory.

## Reading the cards (build step 2)

On Windows, with League in Borderless or Windowed mode:

    augur.exe --check            # is English OCR installed, is a League game window open?
    augur.exe --check <folder>   # read every screenshot in the folder: PASS/FAIL, names, time, pixel check
    augur.exe --watch            # read the cards whenever they're up in a real game (Ctrl+C stops)

`--watch` captures nothing until a League game window is open and in front. It writes what it read to
`%LOCALAPPDATA%\Augur\logs\watch.log` (moved to `watch.old.log` past 5 MB) and keeps the
last 20 title bands it couldn't read as PNGs beside it. If `--check` says English OCR is
missing, add English (United States) in Windows Settings > Time & language > Language & region.

## Legal

Augur isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games and all associated properties are trademarks or registered trademarks of Riot Games, Inc.

The tier letters, the summoner-spell pairs, the win rates beside them and the bench's champion win rates come from AramHex's public stats (credited below). Weapon of Destiny's item win rates come from AramHex too; an item AramHex has no rate for shows without a number.

Data credits (each line includes what `augur.exe --data` prints):

- Augment, summoner-spell and champion stats: AramHex (github.com/czgreat/aramhex-data), CC BY-NC 4.0
- Augment chains: Data: arammayhem.com (CC BY 4.0), https://arammayhem.com/data/
- Augment pairs, build items, item paths and card-to-item links: Data: aramkit.com, https://aramkit.com
- Weapon of Destiny's best item held with it: Data: AramMeta, https://arammeta.com/?ref=mayhem-buddy (github.com/Lanternko/arammeta)
- Card reasons, and Ashe's Archmage target: DeepARAM (MIT), https://github.com/nicothomas02/DeepARAM

See `THIRD-PARTY-NOTICES.md` for data and art credits.
