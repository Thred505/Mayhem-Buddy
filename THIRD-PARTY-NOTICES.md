# Third-party notices

## AramHex

Augment, summoner-spell and champion stats: AramHex (github.com/czgreat/aramhex-data), CC BY-NC 4.0
(https://creativecommons.org/licenses/by-nc/4.0/). Augur turns its champion × augment win rates
into tier letters and shows each letter's win rate beside it. A champion × augment AramHex marks as
low sample, with 1,000 games or more, can get a letter from its win rate pulled toward (a little
under) the median of that champion's augments of the same rarity that AramHex doesn't mark as low
sample; Augur shows that letter without a number. It also ranks AramHex's champion × spell-pair win
rates (pairs with 3,000 games or more, by win rate) to show each champion's best three pairs with
their win rates, and takes each champion's most-played item build as its core build, the first
items champions build most with Weapon of Destiny, and the win rates of Weapon of Destiny items.
For a champion ARAMKit has no item paths for, it takes AramHex's core builds as the paths, each
with its win-rate lift against the champion's AramHex average, rounded to a tenth of a point. In
champion select it shows each champion's own win rate in the casual band (champions with 3,000
games or more), rounded to a tenth of a point, under its portrait on the bench. Augur is free and
non-commercial.

## arammayhem.com

Champion and augment chains ("combos") and trap labels: arammayhem.com
(https://arammayhem.com/data/), licensed CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/).
Data: arammayhem.com. Augur reads the augment names, labels and page links only, filters the chains
against AramHex tiers and combines them with ARAMKit's pairs; that is a change to the material.

## ARAMKit

Augment pairs, build items, item paths and card-to-item links per champion: ARAMKit
(https://aramkit.com). Its terms (https://aramkit.com/en-US/terms) allow republishing its data with
credit: Data: aramkit.com. Augur keeps which pairs do much better together than its other pairs for
that champion, each build's item ids in order, each build's most-played starting items, the starting
items on each champion's first item path (or, with no path or too few games on it, the main
build's): the most played and, when one wins clearly more, that one, each with its win-rate lift
against all the games of the routes it started on, rounded to a tenth of a point. It also keeps
which cards go with each build, and the family (AP, AD, tank or mixed) of the champion's most-played
build, which decides whether its play styles list AP or AD items. For each champion it keeps its
item paths (three items in buying order) and the items bought 4th, each with its win-rate lift
against the champion's average, rounded to a tenth of a point. The tracker shows each path's lift
and, with two starts, each start's lift; a 4th item's lift only decides which 4th item it shows. No
game counts are stored in data/ or shown, and no other rates. The build's tests keep two cut-down
ARAMKit files with their counts and rates (crates/augur-data/testdata/aramkit-ashe.json and
aramkit-kayle.json), and a few of Jinx's 16.23 numbers in crates/augur-data/src/aramkit.rs and
paths.rs.

## DeepARAM

Card reasons and card leans read DeepARAM's augment catalog (what each augment gives and what it
uses) and its per-champion kit numbers (dash count, on-hit hits, armor and magic resist ratios,
ultimate cooldown), from github.com/nicothomas02/DeepARAM at version 0347a6b; credited "DeepARAM (MIT)".
Augur keeps only yes/no facts and counts from them and writes its own lines; none of DeepARAM's
text is copied. Ashe's Archmage loop target (265 haste, 205 with E held at rank 4) is two numbers
from its `data/estimates/ashe_archmage.json` at the same version, set by hand in data/styles.edits.json.
Used under the MIT License:

```
MIT License

Copyright (c) 2026 Nico Thomas

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## AramMeta

Weapon of Destiny's best item held with it, per champion: AramMeta (github.com/Lanternko/arammeta),
credited "Data: AramMeta, https://arammeta.com/?ref=mayhem-buddy". Once per data build Augur reads
main's commit from the repo's ref list, then `docs/api/tier-list.json` at that commit; the build
prints the commit. Per champion it keeps the chosen item and the rate shown: AramHex's win rate for
that item when AramHex has one, else AramMeta's. It keeps a champion's pick only when it is in at
least 20 % of that champion's Weapon of Destiny games and is a finished item the Abyss sells, and
leaves out picks carried over from the previous patch. AramMeta's data terms ask for credit, no
republished raw tables, light access and no implied endorsement: Augur reads git's ref list and one
file per build and keeps no raw tables. AramMeta's author agreed to this use and to no link in the
overlay (2026-12-16). AramMeta doesn't endorse Augur. No AramMeta code is copied.

## CommunityDragon

Augment names, rarities, text and champion lists come from CommunityDragon
(https://www.communitydragon.org/), a mirror of League of Legends game data. Card reasons also
read each champion's spell trait tags from its CommunityDragon champion file; only yes/no facts
are kept.

## Caveat Brush

The brush lettering in Augur's windows, the overlay's grade letters, the combo tracker's title and the app icon is Caveat
Brush by Pablo Impallari, from Google Fonts, bundled as
`crates/augur-ui/fonts/CaveatBrush-Regular.ttf`. Copyright 2015 Google Inc. Used under the SIL
Open Font License 1.1, in `crates/augur-ui/fonts/OFL-CaveatBrush.txt`.

## Caveat

The overlay's handwriting (the lines above the cards) is Caveat SemiBold by Pablo
Impallari, from Google Fonts, bundled as `crates/augur-ui/fonts/Caveat-SemiBold.ttf`.
Copyright 2014 The Caveat Project Authors (https://github.com/googlefonts/caveat). Used
under the SIL Open Font License 1.1, in `crates/augur-ui/fonts/OFL-Caveat.txt`.

## Data Dragon

Item names, item stats, item icons, summoner spell names and icons, and champion roles, cooldowns
and spell names, ranges and text come from Riot Games' Data Dragon
(https://developer.riotgames.com/docs/lol#data-dragon). `data/icons.bin` holds item and summoner
spell icons scaled down from Data Dragon; they are Riot Games' art, used
under Riot's Legal Jibber Jabber policy (https://www.riotgames.com/en/legal).

## egui's built-in fonts

Augur's windows use Segoe UI where Windows has it. When it's missing, egui's own fonts, which
are built into augur-app.exe, take its place; they are also the last stop for any sign the other
faces lack. They come with egui's `epaint_default_fonts` crate (github.com/emilk/egui), and the
build includes these:

- Hack Regular, Copyright 2018 Source Foundry Authors, under the MIT License. Hack builds on
  DejaVu (public domain) and Bitstream Vera Sans Mono (Copyright 2003 Bitstream, Inc., under the
  Bitstream Vera License).
- Ubuntu Light, by Canonical Ltd and Dalton Maag, under the Ubuntu Font Licence 1.0
  (https://ubuntu.com/legal/font-licence).
- A five-glyph subset of Emoji Icon Font (the Android, Windows, GitHub, git and Apple logos),
  Copyright 2014 John Slegers, under the MIT License.

## AramHex's app

The bench's places in champion select (ten portraits 72 px square, 88 px apart, from x 528 and
y 16 on a 1920x1080 client area, as fractions of the client area) are adapted from AramHex's app
(github.com/czgreat/aramhex, `lolhex/vision/champselect.py`). Used under the MIT License:

```
MIT License

Copyright (c) 2026 czgreat

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Hexsight

The card geometry, the cards-on-screen pixel check, the name matcher, the title-band handling, the
Windows OCR wrapper and the GDI capture are adapted from Hexsight (github.com/bard58/hexsight,
version 7444e03). The game watcher's phase groups, pick levels and scan pauses, the pick screens'
"two misses close the cards" and "two of the same cards mean the same screen" rules, the match
history tries, and the League client lookup are adapted from Hexsight version 11e3e70. The test
images in `crates/augur-core/tests/fixtures/card_band/` are Hexsight's. Used under the MIT License:

```
MIT License

Copyright (c) 2026 bard58

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Riot Games

`crates/augur-core/certs/riotgames.pem` is Riot's public root certificate for its local game APIs,
from developer.riotgames.com/docs/lol. Augur uses it to check those APIs' certificates.

Augur isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or
anyone officially involved in producing or managing Riot Games properties. Riot Games and all
associated properties are trademarks or registered trademarks of Riot Games, Inc.

## Rust crates

augur.exe and augur-app.exe are built from open-source Rust crates under MIT, Apache-2.0 and other
permissive licences. RUST-CRATES.md lists each one with its licence, copyright notices and the licence texts;
`scripts/crate-notices.py` regenerates it.
