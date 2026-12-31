# Augur

A small Windows overlay for League of Legends' ARAM: Mayhem. It reads the augment cards as they come
up and marks each one with how it does for your champion, follows your picks through the game, and
suggests what to buy. It never says which card to pick.

## What it shows

**On the augment cards.** Each card gets a tier letter for your champion, with the win rate it comes
from (a letter from fewer games shows alone; with too few to tell, "?"), and one short note, the first
that applies: the haste it adds to your Archmage loop, the play style you've started that it builds,
how it goes with a card you already took, the play style it starts, else why it's strong (S, A) or
weak (D) on your champion.

**At each pick.** Once your picks are on a play style (augments that work together), a small tracker
beside the cards names it, counts its picks, shows the next items, and says how to play it or lists
its augments still to pick. An Archmage loop also shows the ability haste it needs against what you
have, e.g. "haste 85 / 230". Where the tracker doesn't fit beside the cards (four cards, or a 4:3
screen), the lines above the cards say the same.

**Starting items.** About 10 seconds into the game, the item tracker shows up to two starting sets for
your champion: the one that wins more, then the most played, marked "popular". They go once you hold
one, buy an item neither lists, or after 90 seconds. With Weapon of Destiny picked, they're the parts of
its items your starting gold buys.

**Items to buy.** While you're dead, the tracker shows two item paths for your champion (three
finished items, then a fourth), each with how much more its games win than the champion's average,
and follows what you've bought, leaving out what you own. When your picks lean to one of the champion's builds (AP, AD or Tank),
that build's best path comes first; a play style's own items come first while any are left to buy. With
Weapon of Destiny, its item leads: the item built most with it and AramMeta's best item held with it
are both offered, once when they're the same.

**Champion select.** In a Mayhem champion select, once you hold a champion, it writes each benched
champion's win rate under its portrait on the League client, and a small window beside the client
lists summoner-spell pairs for your champion with their win rates.

## Installing and updating

Download `augur.exe` from the Releases page once and keep it anywhere; it keeps Augur up to date. At
each start it checks the latest release. When there's a newer app, it downloads it (a small window
shows the progress, with Skip), checks it against the signed manifest, installs it as
`%LOCALAPPDATA%\Augur\app\augur-app.exe` and starts it; the startup window then says "Updated to v…".
It never updates while a game or Augur is running, and if a new app won't start, it goes back to the
one before. To uninstall, delete `%LOCALAPPDATA%\Augur` and `augur.exe`.

`augur.exe` doesn't update itself. When a release changes it, the main window says so while you run
an older one: download the new `augur.exe` from the Releases page once, in place of yours, then quit
Augur and start it from the new one.

If you have Augur 0.4 or older, that `augur.exe` is the app itself and never updates: download the new
`augur.exe` by hand once, in its place. From then on it keeps Augur up to date.

## Running Augur

On Windows, with League in Borderless or Windowed mode, start `augur.exe` and leave it open. A small
window checks for new game data and shows what it downloads; "Use saved data" skips that, and the
download finishes in the background. Then the Augur window says what it's doing: waiting for
League, League open, in lobby, in game, or reading cards. If League is in Fullscreen it asks for
Borderless instead, because it can't see the cards then. Closing the window stops Augur. Starting
`augur.exe` again while it runs brings its window forward instead of opening a second one.

The gear on the Augur window opens Options: the size and look of the card notes, the tracker's size
and where it sits ("Place on screen"), "Open logs" and "Clear logs", and "Reset all".

## What it reads and sends

It waits for the League client, then for a Mayhem game, and only then looks at the screen. The overlay
draws over League and lets clicks through. Augur asks Windows to keep it out of screen captures and
recordings, so streams and clips don't show its marks (the champion-select spells window isn't kept
out). If Windows refuses, augur.log says so, the
overlay shows anyway, and the card reader blanks the overlay's own marks out of what it reads.

Of Riot's services, Augur talks only to the local APIs on 127.0.0.1, and checks their certificates
against Riot's root (`crates/augur-core/certs/riotgames.pem`). It also downloads public game data
(AramHex and this repo on GitHub, CommunityDragon), and the launcher checks this repo's releases
and downloads updates from them. While the cards are up, or hidden for a moment (Tab, the shop, the
game's hide button), it records where you click, with a low-level mouse hook, to know which card you
picked; after the game it checks its picks against the match history. In champion select it can set
your summoner spells when you click a suggestion (the client's own local API, the same one rune and
spell import tools use). It never sends game input and never reads game memory.

## Logs and checks

Everything goes to `%LOCALAPPDATA%\Augur\logs`: `augur.log` for the run, with what the overlay showed
at each pick, for example:

    Cards: S 54.2% Mystic Punch | B 49.8% Sneakerhead, Strong with Magic Missile | few games Symphony of War

Each start, and each time it passes 5 MB, moves it to `augur.old.log`, and the one before to
`augur.old-2.log` and then `augur.old-3.log`, so the last three are kept. The launcher's own log,
`launcher.log`, is beside it. Once a game it logs `Live stats:`, the names of the stats the game
sends; ability haste must be among them for the haste numbers to show. When it sees cards it can't
read, it saves that title band as `band-<time>.png` in the same folder, at most 5 a game; they're
deleted when the game ends, and any left from an earlier run at the next start. Once a game, when the game's live data has fields with "augment" in their
name, it saves their names, never the values, as `live-fields-<time>.txt` (the last 20 are kept).

`augur.exe --check` says whether English OCR is installed, whether a League game window is open,
whether the League client is running and answering, and its window mode. If English OCR is missing,
add English (United States) in Windows Settings > Time & language > Language & region.
`augur.exe --data` prints the data summary. Both print to the terminal they're started from; cmd shows
its prompt before the output, so use `start /wait augur.exe --check`, or in PowerShell
`Start-Process augur.exe -ArgumentList '--check' -Wait -NoNewWindow`.

## Where the data comes from

Augur's tier letters and win rates come from public ARAM: Mayhem stats (credited below):

- AramHex: the tier letters and their win rates, the summoner-spell pairs, the bench's champion win
  rates, and Weapon of Destiny's most-built item and its win rates.
- arammayhem.com: its curated champion chains, which become play styles, and its "trap" labels.
- ARAMKit: augment pairs that do much better together, the item paths, 4th items and starting items,
  and which augments lean to which build.
- AramMeta: Weapon of Destiny's best item held with it.
- DeepARAM's augment catalog and kit numbers, with Riot's champion data (Data Dragon and
  CommunityDragon): the card reasons, and the Archmage loop's haste targets.

The data updates by itself. At each start, Augur checks AramHex for newer stats and works out the
tier letters, spell pairs and bench win rates from them. Once a day, a GitHub Action checks whether
AramHex, ARAMKit or Data Dragon has moved on, rebuilds the play styles, card reasons, item paths and
starting items, and runs every check on them, including that the last two Augur releases still read
them. It publishes only what passes, to this repo, and every Augur takes it at its next start. Augur
keeps what it downloads in `%LOCALAPPDATA%\Augur\data`, and a copy is built into `augur-app.exe`, so
it starts even offline.

How the data is built and what can be edited by hand is in [docs/maintaining.md](docs/maintaining.md),
with the builds and releases.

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
