//! The play-style list: augment chains we curate, who they suit, how to play them, which items fit,
//! and the goal some of them chase. `augur-data build` writes it to `data/styles.json` with the
//! game data it needs; Augur embeds that copy and refreshes it from our GitHub repo at startup.

use crate::cache;
use crate::fetch::{Fetch, text};
use crate::goals::HOLD_MIN;
use crate::icons::Icons;
use crate::pack::DataPack;
use crate::refresh::Outcome;
use crate::update::Step;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

/// The newest list format this Augur reads. Lists with a higher number are refused whole.
pub const SCHEMA: u32 = 1;
/// Where the list is published: the `data/` folder on our repo's main branch.
pub const BASE: &str = "https://raw.githubusercontent.com/Thred505/Mayhem-Buddy/main/data";
pub const STYLES_FILE: &str = "styles.json";
pub const ICONS_FILE: &str = "icons.bin";
/// A newer list or card-reasons file this far above ours is a typo at publish, not news: taken, it
/// would beat every later file below it. The publish guard (data-guards.sh guard 3) FAILs a jump
/// over 100; this ceiling is wider so an Augur that missed many updates still takes the next one.
pub const MAX_VERSION_JUMP: u64 = 1000;
/// Augur refuses a bigger list and keeps the one it has. Augurs before 0.6.0 refuse a list over
/// 512 KiB.
pub const MAX_STYLES_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_ICONS_BYTES: usize = 2 * 1024 * 1024;
pub const SLOTS: [&str; 4] = ["Q", "W", "E", "R"];
/// Weapon of Destiny, the augment whose first finished item grows per takedown.
pub const WEAPON_OF_DESTINY: i64 = 3081;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Suits every champion with one of its `roles`.
    Generic,
    /// Suits only the champions it names.
    Champion,
}

/// Where an entry comes from. Hand entries are written and reviewed in `styles.edits.json`; auto
/// entries are made from published data by every `augur-data build`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    #[default]
    Hand,
    Auto,
}

impl Source {
    fn is_hand(&self) -> bool {
        *self == Source::Hand
    }
}

/// Which item list a champion gets: ability power or attack damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Damage {
    Ap,
    Ad,
}

/// What a build's items add up to: ability power, attack damage, or health and resists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Ap,
    Ad,
    Tank,
}

/// One of a champion's builds, read from ARAMKit's measured item sets: item ids, no counts or rates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BuildOption {
    pub family: Family,
    /// The most-played item set, in its most-played purchase order.
    #[serde(default)]
    pub items: Vec<i64>,
    /// Up to three items that order buys next. Never boots.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub next: Vec<i64>,
    /// Up to five item sets, most played first, each in its most-played purchase order; the first
    /// is `items`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sets: Vec<Vec<i64>>,
    /// Augment ids that lean to this build. Only champions with two or more builds have them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cards: Vec<i64>,
    /// The most-played starting items for this build, in buying order, a repeated item once per copy
    /// (two potions are the id twice). Lists from before it have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub starters: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Goal {
    /// Two spells refunding each other's cooldowns (Archmage). The target is ability haste.
    SpellLoop { loop_s: f64, refund: f64 },
    /// A stat threshold, e.g. `crit` 1.0 for 100 % crit. Values use the Live Client's units.
    Stat { stat: String, target: f64 },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StyleItems {
    #[serde(default)]
    pub ap: Vec<i64>,
    #[serde(default)]
    pub ad: Vec<i64>,
}

impl StyleItems {
    fn is_empty(&self) -> bool {
        self.ap.is_empty() && self.ad.is_empty()
    }
}

/// A goal worked out for one champion.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Target {
    /// The two loop spells, e.g. ["Q", "W"]. Empty for a stat goal.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spells: Vec<String>,
    /// Ability haste for a loop with both spells at max rank; the stat's value for a stat goal.
    pub value: f64,
    /// A loop only: lower ranks that need less haste than max ranks. Augurs from before holds
    /// skip this field and keep showing `value`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<Hold>,
}

impl Target {
    /// The hold Augur shows: one that saves at least `HOLD_MIN` haste.
    pub fn shown_hold(&self) -> Option<&Hold> {
        self.hold.as_ref().filter(|h| self.value - h.value >= HOLD_MIN)
    }

    /// The target Augur shows: the held one when its hold shows, else `value`.
    pub fn shown_value(&self) -> f64 {
        self.shown_hold().map_or(self.value, |h| h.value)
    }
}

/// Loop spells held below max rank, and the haste the loop needs then.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hold {
    /// Spell -> the rank it's held at, e.g. {"Q": 1}. A loop spell not named stays at max rank.
    pub ranks: BTreeMap<String, u32>,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Style {
    /// Stable, e.g. "archmage-loop".
    pub id: String,
    /// What the screen says, e.g. "Archmage loop".
    pub name: String,
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<String>,
    /// Champion ids this style names (all of them for a champion style).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub champions: Vec<i64>,
    /// Champion ids it never suits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skip: Vec<i64>,
    /// Augment ids. Taking any one starts the style.
    pub core: Vec<i64>,
    /// Augment ids that build the style once it has started.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub support: Vec<i64>,
    /// How many picked members (core + support) complete it: "Builds X (n of full)".
    pub full: u32,
    /// One line on how to play it. Blank on an auto entry until a reviewed line replaces it.
    pub play: String,
    #[serde(default, skip_serializing_if = "StyleItems::is_empty")]
    pub items: StyleItems,
    /// Champion id -> items that replace `items` for that champion.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub champion_items: BTreeMap<i64, Vec<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<Goal>,
    /// Champion id -> the goal for that champion. A champion without a row gets no goal numbers,
    /// except in an Archmage loop, where the target falls back to `goals::LOOP_FALLBACK`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub targets: BTreeMap<i64, Target>,
    /// `auto` for entries made from data. Those may have a blank `play` and never skip the
    /// in-game tier gate.
    #[serde(default, skip_serializing_if = "Source::is_hand")]
    pub source: Source,
    /// A unique play style (✦): its notes show on any tier, a measured style wins over it in
    /// "Unlocks" and in ties, and the card note and tracker title carry the ✦. Lists from before
    /// it have none.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fun: bool,
    /// One sentence on why the cards work together, our words (at most 120 characters, no digit,
    /// no "%", none of the pick words). Empty when the style has none, or while the card-text
    /// guard holds it. Shown once a game above the cards.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
}

impl Style {
    /// It names `champion`, or is generic and shares one of the champion's `roles`; and doesn't
    /// skip it.
    pub fn suits(&self, champion: i64, roles: &[String]) -> bool {
        !self.skip.contains(&champion)
            && (self.champions.contains(&champion)
                || (self.kind == Kind::Generic && roles.iter().any(|r| self.roles.contains(r))))
    }
}

/// Base cooldowns in seconds, indexed by rank − 1 (Q/W/E five ranks, R three).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cooldowns {
    #[serde(default)]
    pub q: Vec<f64>,
    #[serde(default)]
    pub w: Vec<f64>,
    #[serde(default)]
    pub e: Vec<f64>,
    #[serde(default)]
    pub r: Vec<f64>,
}

impl Cooldowns {
    /// "Q", "W", "E" or "R".
    pub fn slot(&self, slot: &str) -> Option<&[f64]> {
        match slot {
            "Q" => Some(&self.q),
            "W" => Some(&self.w),
            "E" => Some(&self.e),
            "R" => Some(&self.r),
            _ => None,
        }
    }
}

/// One measured way to build a champion's first three finished items: the items in buying order
/// (base ids), and how much more its games win than the champion's games on average, in tenths of
/// a percentage point (34 = +3.4, -14 = −1.4). Written as `[a, b, c, lift]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "[i64; 4]", into = "[i64; 4]")]
pub struct ItemPath {
    pub items: [i64; 3],
    pub lift: i16,
}

impl TryFrom<[i64; 4]> for ItemPath {
    type Error = String;

    fn try_from([a, b, c, lift]: [i64; 4]) -> Result<ItemPath, String> {
        let lift = i16::try_from(lift).map_err(|_| format!("a path's lift {lift} is out of range"))?;
        Ok(ItemPath { items: [a, b, c], lift })
    }
}

impl From<ItemPath> for [i64; 4] {
    fn from(p: ItemPath) -> [i64; 4] {
        let [a, b, c] = p.items;
        [a, b, c, i64::from(p.lift)]
    }
}

/// A 4th item to buy after a path: its base id and its lift as the 4th buy, in tenths of a
/// percentage point. Written as `[id, lift]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "[i64; 2]", into = "[i64; 2]")]
pub struct FourthItem {
    pub id: i64,
    pub lift: i16,
}

impl TryFrom<[i64; 2]> for FourthItem {
    type Error = String;

    fn try_from([id, lift]: [i64; 2]) -> Result<FourthItem, String> {
        let lift = i16::try_from(lift).map_err(|_| format!("a 4th item's lift {lift} is out of range"))?;
        Ok(FourthItem { id, lift })
    }
}

impl From<FourthItem> for [i64; 2] {
    fn from(f: FourthItem) -> [i64; 2] {
        [f.id, i64::from(f.lift)]
    }
}

/// The most starting sets a champion has: the most played and, when another wins clearly more, that
/// one.
pub const MAX_STARTS: usize = 2;

/// One starting set for the Start: its items in buying order, a repeated item once per copy (base ids;
/// potions as bought, which the Start leaves out), and how much more its games win than all the games
/// of the routes it started on, in tenths of a percentage point (28 = +2.8). Written as
/// `{"items": [...], "lift": n}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartSet {
    pub items: Vec<i64>,
    #[serde(default)]
    pub lift: i16,
}

/// The most Weapon of Destiny items a champion shows (`ChampionData::destiny`).
pub const MAX_DESTINY: usize = 2;

/// One Weapon of Destiny item to show, with its win rate (`ChampionData::destiny`). Written as
/// `[id, rate, built, best]`, a rate of none as `null`. Never grow the tuple: an Augur that reads four
/// drops every entry of five (`lenient_list`); a new fact needs a new field beside `destiny`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "(i64, Option<u16>, bool, bool)", into = "(i64, Option<u16>, bool, bool)")]
pub struct DestinyItem {
    /// The item, by the id the list knows it by (`builds::list_id`).
    pub id: i64,
    /// Its win rate with Weapon of Destiny in basis points (5293 = 52.93 %), as `champion_rates`:
    /// AramHex's for that item; none when AramHex has no rate for it (AramMeta's pick then shows without
    /// one).
    pub rate: Option<u16>,
    /// AramHex's most built first with Weapon of Destiny (`wod`'s first).
    pub built: bool,
    /// AramMeta's best item held with Weapon of Destiny.
    pub best: bool,
}

impl From<(i64, Option<u16>, bool, bool)> for DestinyItem {
    fn from((id, rate, built, best): (i64, Option<u16>, bool, bool)) -> DestinyItem {
        DestinyItem { id, rate, built, best }
    }
}

impl From<DestinyItem> for (i64, Option<u16>, bool, bool) {
    fn from(d: DestinyItem) -> (i64, Option<u16>, bool, bool) {
        (d.id, d.rate, d.built, d.best)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChampionData {
    /// CommunityDragon roles: "mage", "marksman", "tank", …
    #[serde(default)]
    pub roles: Vec<String>,
    pub damage: Damage,
    /// The most-played AramHex core build, as item ids.
    #[serde(default)]
    pub core_items: Vec<i64>,
    #[serde(default)]
    pub cooldowns: Cooldowns,
    /// The champion's builds from ARAMKit, the most-played first. Lists from before builds have
    /// none, and Augurs from before builds skip the field.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "lenient_list")]
    pub builds: Vec<BuildOption>,
    /// The items champions most often finish first with Weapon of Destiny, from AramHex, most played
    /// first, at most three. Lists from before it have none, and older Augurs skip the field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wod: Vec<i64>,
    /// Weapon of Destiny's items to show with their win rates: AramHex's most built first (`wod`'s
    /// first), then AramMeta's best when it's another item; one entry when they're the same; a champion
    /// without `wod` shows AramMeta's alone; at most `MAX_DESTINY`. Lists from before it have none, and
    /// older Augurs skip the field.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "lenient_list")]
    pub destiny: Vec<DestinyItem>,
    /// The champion's measured 3-item paths, best lift first (ARAMKit; AramHex's core builds for a
    /// champion ARAMKit has none for). Lists from before them have none; older Augurs skip it.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "lenient_list")]
    pub paths: Vec<ItemPath>,
    /// The champion's 4th-item candidates, best lift first. Lists from before them have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "lenient_list")]
    pub fourth: Vec<FourthItem>,
    /// The champion's starting sets on its first item path: the most played first, then, when another
    /// start there wins clearly more, that one. At most `MAX_STARTS`. Lists from before them have
    /// none, and older Augurs skip the field and read `builds[0].starters`, the first set's items.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "lenient_list")]
    pub starts: Vec<StartSet>,
}

/// Reads the entries this Augur understands and skips the rest (a build family a newer list adds,
/// a malformed path), so one unreadable entry never fails the whole list. `StylePack::from_json`
/// counts what it skips (`Written`) and says so in its warnings: a new field read this way needs its
/// own count there.
fn lenient_list<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let raw = Vec::<Value>::deserialize(d)?;
    Ok(raw.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect())
}

/// How many entries each list `lenient_list` reads holds as the file writes it: what it skipped is the
/// difference.
#[derive(Clone, Copy, Default)]
struct Written {
    builds: usize,
    destiny: usize,
    paths: usize,
    fourth: usize,
    starts: usize,
}

impl Written {
    fn of(champion: &Value) -> Written {
        let n = |field| champion.get(field).and_then(Value::as_array).map_or(0, Vec::len);
        Written {
            builds: n("builds"),
            destiny: n("destiny"),
            paths: n("paths"),
            fourth: n("fourth"),
            starts: n("starts"),
        }
    }

    /// At least what was read: serde also reads a champion written as an array, whose lists `of`
    /// can't find by name.
    fn at_least(self, c: &ChampionData) -> Written {
        Written {
            builds: self.builds.max(c.builds.len()),
            destiny: self.destiny.max(c.destiny.len()),
            paths: self.paths.max(c.paths.len()),
            fourth: self.fourth.max(c.fourth.len()),
            starts: self.starts.max(c.starts.len()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StylePack {
    pub schema: u32,
    /// Rises with every change. A refresh only takes a higher version.
    pub version: u64,
    /// The game patch the game data was read from, e.g. "16.23".
    pub patch: String,
    pub styles: Vec<Style>,
    pub champions: BTreeMap<i64, ChampionData>,
    /// Augment id -> stat -> what taking it adds, e.g. {"haste": 60}.
    #[serde(default)]
    pub grants: BTreeMap<i64, BTreeMap<String, f64>>,
    /// Item id -> name: every item the list shows (styles, core items, builds, paths, 4th items, starts,
    /// Weapon of Destiny) and every part in `parts`. Older lists name only the parts some list holds.
    #[serde(default)]
    pub items: BTreeMap<i64, String>,
    /// Summoner spell id -> name: every spell Mayhem allows, and any other spell the data pack's
    /// spell pairs name. Lists from before spell pairs have none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub spells: BTreeMap<i64, String>,
    /// Champion id -> augment ids that are traps on that champion: no chain note offers them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub traps: BTreeMap<i64, Vec<i64>>,
    /// Item id -> total gold: every finished item (2000 gold or more, not boots) the Abyss sells, and
    /// every component in `parts`. Older lists hold only the finished items in a build.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub item_gold: BTreeMap<i64, u32>,
    /// Component id (800 gold or more) -> the finished items in any build or Weapon of Destiny list
    /// that are made from it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<i64, Vec<i64>>,
}

/// The file as it arrives: entries stay loose so one bad entry can't sink the rest.
#[derive(Deserialize)]
struct Loose {
    schema: u32,
    version: u64,
    #[serde(default)]
    patch: String,
    #[serde(default)]
    styles: Vec<Value>,
    /// Read one by one in `from_json`, as styles are.
    #[serde(default)]
    champions: BTreeMap<String, Value>,
    #[serde(default)]
    grants: BTreeMap<i64, BTreeMap<String, f64>>,
    #[serde(default)]
    items: BTreeMap<i64, String>,
    #[serde(default)]
    spells: BTreeMap<i64, String>,
    #[serde(default)]
    traps: BTreeMap<i64, Vec<i64>>,
    #[serde(default)]
    item_gold: BTreeMap<i64, u32>,
    #[serde(default)]
    parts: BTreeMap<i64, Vec<i64>>,
}

impl StylePack {
    /// Parse a list. A champion or a style that doesn't parse or doesn't check out is dropped and
    /// named in the warnings (the first 20, each cut to one line of 200 characters, then a count: see
    /// `Warnings`); the rest load, and a style that needs a dropped champion fails its check the same
    /// way. What a champion that loads loses (an entry this Augur can't read, an item the list doesn't
    /// name, one past a list's limit) is said after the styles' lines, so those stay among the kept
    /// ones. A broken top level or a newer schema is an error.
    pub fn from_json(json: &str) -> Result<(StylePack, Vec<String>), String> {
        let loose: Loose = serde_json::from_str(json).map_err(|e| format!("styles: {e}"))?;
        if loose.schema == 0 || loose.schema > SCHEMA {
            return Err(format!("styles: schema {} (this Augur reads up to {SCHEMA})", loose.schema));
        }
        let mut pack = StylePack {
            schema: loose.schema,
            version: loose.version,
            patch: loose.patch,
            styles: Vec::new(),
            champions: BTreeMap::new(),
            grants: loose.grants,
            items: loose.items,
            spells: loose.spells,
            traps: loose.traps,
            item_gold: loose.item_gold,
            parts: loose.parts,
        };
        let mut warnings = Warnings::default();
        let mut written: BTreeMap<i64, Written> = BTreeMap::new();
        for (key, value) in loose.champions {
            // Written as `to_json` writes an id, so no two keys name one champion.
            match key.parse::<i64>().ok().filter(|id| id.to_string() == key) {
                None => warnings.push(format!("champion {key}: not a champion id, dropped")),
                Some(id) => {
                    let counts = Written::of(&value);
                    match serde_json::from_value::<ChampionData>(value) {
                        Ok(champion) => {
                            written.insert(id, counts.at_least(&champion));
                            pack.champions.insert(id, champion);
                        }
                        Err(e) => warnings.push(format!("champion {id}: {e}, dropped")),
                    }
                }
            }
        }
        let unnamed = |list: &mut Vec<i64>| {
            let before = list.len();
            list.retain(|item| pack.items.contains_key(item));
            before - list.len()
        };
        // What each champion lost, said after the styles' lines, kept as they are.
        let mut lost_lines = Warnings::default();
        for (id, champion) in pack.champions.iter_mut() {
            let w = written.get(id).copied().unwrap_or_default();
            let lost = unnamed(&mut champion.core_items);
            if lost > 0 {
                lost_lines.push(format!("champion {id}: {lost} core item(s) aren't in the item list"));
            }
            let before = w.destiny;
            let mut seen: HashSet<i64> = HashSet::new();
            champion
                .destiny
                .retain(|d| (d.built || d.best) && pack.items.contains_key(&d.id) && seen.insert(d.id));
            champion.destiny.truncate(MAX_DESTINY);
            let mut cleared = 0;
            for d in &mut champion.destiny {
                if d.rate.is_some_and(|r| r > 10_000) {
                    d.rate = None;
                    cleared += 1;
                }
            }
            if champion.destiny.len() < before || cleared > 0 {
                let lost = before.saturating_sub(champion.destiny.len());
                lost_lines.push(format!(
                    "champion {id}: {lost} Destiny item(s) dropped (unreadable, unnamed, flagless, repeated or \
                     past {MAX_DESTINY}), {cleared} rate(s) past 100 % cleared"
                ));
            }
            // A build's sets need no names; its items and next items are shown, so they do.
            let lost: usize =
                champion.builds.iter_mut().map(|b| unnamed(&mut b.items) + unnamed(&mut b.next)).sum();
            champion.builds.retain(|b| !b.items.is_empty());
            if lost > 0 {
                lost_lines.push(format!("champion {id}: {lost} build item(s) aren't in the item list"));
            }
            let dropped = w.builds.saturating_sub(champion.builds.len());
            if dropped > 0 {
                lost_lines.push(format!(
                    "champion {id}: {dropped} build(s) dropped (unreadable, or no named item)"
                ));
            }
            for (left, before, what) in [
                (champion.paths.len(), w.paths, "item path(s)"),
                (champion.fourth.len(), w.fourth, "4th item(s)"),
            ] {
                let dropped = before.saturating_sub(left);
                if dropped > 0 {
                    lost_lines.push(format!("champion {id}: {dropped} {what} dropped (unreadable)"));
                }
            }
            // A start shows whole or not at all: a set with an item the list doesn't name goes, and so
            // do a set with the same items as one before it and any past `MAX_STARTS`.
            let mut kept: Vec<StartSet> = Vec::new();
            let before = w.starts;
            for set in std::mem::take(&mut champion.starts) {
                let sorted = |items: &[i64]| {
                    let mut s = items.to_vec();
                    s.sort();
                    s
                };
                let named = !set.items.is_empty() && set.items.iter().all(|i| pack.items.contains_key(i));
                let repeat = kept.iter().any(|k| sorted(&k.items) == sorted(&set.items));
                if named && !repeat && kept.len() < MAX_STARTS {
                    kept.push(set);
                }
            }
            let dropped = before.saturating_sub(kept.len());
            champion.starts = kept;
            if dropped > 0 {
                lost_lines.push(format!(
                    "champion {id}: {dropped} starting set(s) dropped (unreadable, an unnamed item, a repeat, or \
                     past {MAX_STARTS})"
                ));
            }
        }
        let mut seen = HashSet::new();
        for (i, value) in loose.styles.into_iter().enumerate() {
            match parse_style(value, &pack) {
                Ok((style, w)) if seen.insert(style.id.clone()) => {
                    for warning in w {
                        warnings.push(warning);
                    }
                    pack.styles.push(style);
                }
                Ok((style, _)) => {
                    warnings.push(format!("style {}: a second entry with this id, dropped", style.id))
                }
                Err(e) => warnings.push(format!("style #{}: {e}, dropped", i + 1)),
            }
        }
        for line in lost_lines.kept {
            warnings.push(line);
        }
        warnings.more += lost_lines.more;
        Ok((pack, warnings.into_lines()))
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a style pack always serializes")
    }

    pub fn style(&self, id: &str) -> Option<&Style> {
        self.styles.iter().find(|s| s.id == id)
    }

    /// Fit the list to the augments this patch has. Unknown augment ids are taken out of
    /// `core` and `support`; a style left with no core is dropped, and so is an auto chain left
    /// with fewer than two members (its `full` shrinks with it). Returns what changed, kept as
    /// `from_json`'s warnings are.
    pub fn retain_known(&mut self, data: &DataPack) -> Vec<String> {
        let mut warnings = Warnings::default();
        for s in &mut self.styles {
            for (list, what) in [(&mut s.core, "core"), (&mut s.support, "support")] {
                let before = list.len();
                list.retain(|id| data.augment(*id).is_some());
                if list.len() < before {
                    warnings.push(format!(
                        "style {}: {} {what} augment(s) aren't in this patch's Mayhem list",
                        s.id,
                        before - list.len()
                    ));
                }
            }
        }
        for s in self.styles.iter_mut().filter(|s| s.source == Source::Auto) {
            s.full = s.full.min((s.core.len() + s.support.len()) as u32);
        }
        self.styles.retain(|s| {
            let keep = !s.core.is_empty() && (s.source == Source::Hand || s.full >= 2);
            if !keep {
                warnings.push(format!("style {}: too few augments left, dropped", s.id));
            }
            keep
        });
        for traps in self.traps.values_mut() {
            traps.retain(|id| data.augment(*id).is_some());
        }
        self.traps.retain(|_, t| !t.is_empty());
        warnings.into_lines()
    }
}

/// How many of a list's warnings are kept, and how many characters each keeps. A hand-edited cache
/// can hold hundreds of thousands of bad entries in its 2 MiB, or one entry quoting megabytes, and
/// a cached list's warnings are said in augur.log at every start.
const KEPT_WARNINGS: usize = 20;
const WARNING_CHARS: usize = 200;

/// A list's warnings as they're kept: the first `KEPT_WARNINGS`, each on one line and cut to
/// `WARNING_CHARS` characters. The rest are only counted, in one last line.
#[derive(Default)]
struct Warnings {
    kept: Vec<String>,
    more: usize,
}

impl Warnings {
    fn push(&mut self, warning: String) {
        if self.kept.len() < KEPT_WARNINGS {
            self.kept.push(one_line(&warning));
        } else {
            self.more += 1;
        }
    }

    fn into_lines(mut self) -> Vec<String> {
        match self.more {
            0 => {}
            1 => self.kept.push("1 more warning".into()),
            n => self.kept.push(format!("{n} more warnings")),
        }
        self.kept
    }
}

/// A character data text must not hold: a control character (line breaks and tabs among them),
/// the line and paragraph separators, or an invisible format character (zero-width spaces and
/// joiners, direction marks (the Arabic letter mark among them), embeddings, overrides and
/// isolates, the word joiner and the old shaping marks after it, the byte-order mark). On the
/// overlay each breaks the line, draws a box or nothing, or turns the text around; quoted in
/// augur.log, a line break would start a line of its own.
pub(crate) fn unshowable(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{2028}'
                | '\u{2029}'
                | '\u{061C}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{FEFF}'
        )
}

/// `text` on one line of at most `WARNING_CHARS` characters, with "…" when it was cut. A style's id
/// is quoted as it's written, so a line break in it would start a line of its own in augur.log:
/// the characters `unshowable` names become spaces.
fn one_line(text: &str) -> String {
    let mut line: String =
        text.chars().take(WARNING_CHARS).map(|c| if unshowable(c) { ' ' } else { c }).collect();
    if text.chars().nth(WARNING_CHARS).is_some() {
        line.push('…');
    }
    line
}

fn parse_style(mut value: Value, pack: &StylePack) -> Result<(Style, Vec<String>), String> {
    let goal = value.as_object_mut().ok_or("not an object")?.remove("goal");
    let mut style: Style = serde_json::from_value(value).map_err(|e| e.to_string())?;
    let mut warnings = Vec::new();
    style.goal = match goal {
        None | Some(Value::Null) => None,
        Some(g) => {
            let known = matches!(g.get("type").and_then(Value::as_str), Some("spell_loop" | "stat"));
            match serde_json::from_value::<Goal>(g) {
                Ok(g) => Some(g),
                Err(e) if known => return Err(format!("bad goal: {e}")),
                Err(e) => {
                    warnings.push(format!("style {}: goal skipped ({e})", style.id));
                    None
                }
            }
        }
    };
    if style.goal.is_none() {
        style.targets.clear();
    }
    // A why is optional (empty while the card-text guard holds it): one that can't be shown goes,
    // and the style stays.
    if style.why.chars().any(unshowable) {
        warnings.push(format!(
            "style {}: why dropped (a line break, a control or an invisible character)",
            style.id
        ));
        style.why.clear();
    }
    check(&style, pack).map_err(|e| format!("{}: {e}", style.id))?;
    Ok((style, warnings))
}

fn check(s: &Style, pack: &StylePack) -> Result<(), String> {
    if s.id.trim().is_empty() || s.name.trim().is_empty() {
        return Err("id and name can't be blank".into());
    }
    if s.play.trim().is_empty() && s.source == Source::Hand {
        return Err("play can't be blank on a hand entry".into());
    }
    if [&s.name, &s.play].iter().any(|text| text.chars().any(unshowable)) {
        return Err("name and play must each be one line, without control or invisible characters".into());
    }
    if s.core.is_empty() {
        return Err("no core augments".into());
    }
    if s.full == 0 {
        return Err("full must be at least 1".into());
    }
    match s.kind {
        Kind::Generic if s.roles.is_empty() => return Err("a generic style needs roles".into()),
        Kind::Champion if s.champions.is_empty() => return Err("a champion style needs champions".into()),
        _ => {}
    }
    let items = s.items.ap.iter().chain(&s.items.ad).chain(s.champion_items.values().flatten());
    if let Some(id) = items.into_iter().find(|id| !pack.items.contains_key(id)) {
        return Err(format!("unknown item {id}"));
    }
    let champions = s.champions.iter().chain(&s.skip).chain(s.champion_items.keys()).chain(s.targets.keys());
    if let Some(id) = champions.into_iter().find(|id| !pack.champions.contains_key(id)) {
        return Err(format!("unknown champion {id}"));
    }
    let finite_pos = |x: f64| x.is_finite() && x > 0.0;
    let goal_ok = match &s.goal {
        Some(Goal::SpellLoop { loop_s, refund }) => {
            finite_pos(*loop_s) && finite_pos(*refund) && *refund < 1.0
        }
        Some(Goal::Stat { stat, target }) => !stat.trim().is_empty() && finite_pos(*target),
        None => true,
    };
    if !goal_ok {
        return Err(
            "bad goal: spell_loop needs loop_s > 0 and 0 < refund < 1, stat needs a stat and a target > 0"
                .into(),
        );
    }
    let loop_goal = matches!(s.goal, Some(Goal::SpellLoop { .. }));
    for (champ, t) in &s.targets {
        let spells_ok = t.spells.iter().all(|x| SLOTS.contains(&x.as_str()))
            && if loop_goal {
                t.spells.len() == 2 && t.spells[0] != t.spells[1]
            } else {
                t.spells.is_empty()
            };
        // After the spells: a hold is checked against them, one by one.
        let held_ok = || t.hold.as_ref().is_none_or(|h| hold_ok(t, h));
        if !(t.value.is_finite() && t.value >= 0.0) || !spells_ok || !held_ok() {
            return Err(format!("bad target for champion {champ}"));
        }
    }
    Ok(())
}

/// A hold names one or both loop spells, each at a rank from 1 to below its top rank (R 3, the
/// others 5), and needs less haste than max ranks do. A stat target has no spells, so no hold.
fn hold_ok(t: &Target, h: &Hold) -> bool {
    let top = |slot: &str| if slot == "R" { 3 } else { 5 };
    !h.ranks.is_empty()
        && h.ranks.iter().all(|(slot, rank)| t.spells.contains(slot) && (1..top(slot)).contains(rank))
        && h.value.is_finite()
        && h.value >= 0.0
        && h.value < t.value
}

/// The list to start with: the cache when it loads and is strictly newer than the built-in copy.
///
/// This does not call `retain_known`. The caller runs it on whichever list it ends up with
/// (built-in, cached or refreshed), against the current `DataPack`.
pub fn load(cache_dir: &Path, starter: &StylePack) -> StylePack {
    load_noted(cache_dir, starter).0
}

/// `load`, and when a cache file was there but refused, a note saying why, and the cached list's
/// own warnings, kept as `from_json`'s are (empty when the built-in list is used). No cache file,
/// and a cache that is simply not newer, give no note.
pub fn load_noted(cache_dir: &Path, starter: &StylePack) -> (StylePack, Option<String>, Vec<String>) {
    let path = cache_dir.join(STYLES_FILE);
    if !path.exists() {
        return (starter.clone(), None, Vec::new());
    }
    let cached = cache::read_capped(&path, MAX_STYLES_BYTES).and_then(|bytes| {
        let json = String::from_utf8(bytes).map_err(|_| format!("cached {STYLES_FILE} isn't text"))?;
        StylePack::from_json(&json).map_err(|e| format!("cached {STYLES_FILE} refused: {e}"))
    });
    match cached {
        // A list from before spell names loses to a built-in one that has them, as a pack without
        // rates or spell pairs does (see `refresh::load`).
        Ok((c, warnings))
            if c.version > starter.version && (!c.spells.is_empty() || starter.spells.is_empty()) =>
        {
            (c, None, warnings)
        }
        // A list that loses to the built-in one loses at every start of this build: removed, so the
        // next start doesn't read it. A newer download is saved as before.
        Ok(_) => {
            let _ = std::fs::remove_file(&path);
            (starter.clone(), None, Vec::new())
        }
        Err(e) => (starter.clone(), Some(e), Vec::new()),
    }
}

/// The icons to start with: the cache when it decodes, is strictly newer than the built-in copy
/// and is for `list_version`, the version of the play-style list they go with.
pub fn load_icons(cache_dir: &Path, starter: &Icons, list_version: u64) -> Icons {
    load_icons_noted(cache_dir, starter, list_version).0
}

/// `load_icons`, and when a cache file was there but refused, a note saying why.
pub fn load_icons_noted(cache_dir: &Path, starter: &Icons, list_version: u64) -> (Icons, Option<String>) {
    let path = cache_dir.join(ICONS_FILE);
    if !path.exists() {
        return (starter.clone(), None);
    }
    let cached = cache::read_capped(&path, MAX_ICONS_BYTES)
        .and_then(|b| Icons::decode(&b).map_err(|e| format!("cached {ICONS_FILE} refused: {e}")));
    match cached {
        Ok(c) => {
            // No newer than the built-in icons: this build never uses them, so they're removed and
            // the next start doesn't read them. Newer ones for another list are kept: that list may
            // load at the next start.
            if c.version <= starter.version {
                let _ = std::fs::remove_file(&path);
            }
            if c.version != list_version {
                let note = format!("cached {ICONS_FILE} is v{}, the list is v{list_version}", c.version);
                (starter.clone(), Some(note))
            } else if c.version > starter.version {
                (c, None)
            } else {
                (starter.clone(), None)
            }
        }
        Err(e) => (starter.clone(), Some(e)),
    }
}

pub struct Refreshed {
    pub styles: StylePack,
    /// New icons, when the list changed and its icons arrived. `None` keeps the current ones.
    pub icons: Option<Icons>,
    pub outcome: Outcome,
    /// Styles dropped or trimmed while loading the new list, kept as `from_json`'s are.
    pub warnings: Vec<String>,
}

/// A higher-version list from our repo, found by `find_newer`; `apply` fetches its icons.
#[derive(Clone, Debug)]
pub struct Newer {
    json: String,
    list: StylePack,
    /// The list's own warnings, kept as `from_json`'s are.
    warnings: Vec<String>,
}

impl Newer {
    /// The step that fetches the rest: the list itself came with the check, its icons are left.
    pub fn step(&self) -> Step {
        Step::Styles { version: self.list.version }
    }
}

/// Ask our repo once whether its list is newer than `current`.
pub fn find_newer(fetch: &dyn Fetch, base: &str, current: &StylePack) -> Result<Option<Newer>, String> {
    let bytes = fetch.get_capped(&format!("{base}/{STYLES_FILE}"), MAX_STYLES_BYTES as u64)?;
    let json = text(bytes)?;
    let (list, warnings) = StylePack::from_json(&json)?;
    if list.version <= current.version {
        return Ok(None);
    }
    if list.version > current.version.saturating_add(MAX_VERSION_JUMP) {
        return Err(format!(
            "the newer list (v{}) is more than {MAX_VERSION_JUMP} versions above ours (v{}); keeping the current list",
            list.version, current.version
        ));
    }
    // A list refused below goes with its warnings, so its refusal quotes the first of the kinds that
    // explain it, in order: for its styles a style's, else a champion's (a champion this Augur can't
    // read takes the styles that name it along); for its champions a champion's only. None without.
    let first = |kinds: &[&str]| {
        let of = |kind: &&str| warnings.iter().find(|w| w.starts_with(*kind));
        kinds.iter().find_map(of).map_or(String::new(), |w| format!(" (its first warning: {w})"))
    };
    // A list that parses but carries nothing would take away what the current one gives.
    if list.styles.is_empty() && !current.styles.is_empty() {
        return Err(format!(
            "the newer list (v{}) has no styles{}; keeping the current list",
            list.version,
            first(&["style ", "champion "])
        ));
    }
    if list.spells.is_empty() && !current.spells.is_empty() {
        return Err(format!(
            "the newer list (v{}) has no spell names; keeping the current list",
            list.version
        ));
    }
    // A list cut to a sliver still parses, and once cached it beats the built-in list at every
    // start. Under a quarter of ours is refused: guard 7 stops any one publish from dropping 30 %
    // or more than doubling, so only a broken file falls that far.
    if list.styles.len() * 4 < current.styles.len() {
        return Err(format!(
            "the newer list (v{}) keeps {} of {} styles{}; keeping the current list",
            list.version,
            list.styles.len(),
            current.styles.len(),
            first(&["style ", "champion "])
        ));
    }
    // The same for champions: each one's builds, first items, starts and haste targets are in the
    // list. Guard 7 stops any one publish from dropping more than a tenth of them or more than
    // doubling.
    if list.champions.len() * 4 < current.champions.len() {
        return Err(format!(
            "the newer list (v{}) keeps {} of {} champions{}; keeping the current list",
            list.version,
            list.champions.len(),
            current.champions.len(),
            first(&["champion "])
        ));
    }
    Ok(Some(Newer { json, list, warnings }))
}

/// Fetch the new list's icons and cache both. A list whose icons fail is kept in memory but not
/// cached, so the next start tries both again.
///
/// `Refreshed.styles` is always the list to use, even when `outcome` is `Failed` because of the
/// icons (the new list is in memory then), so never gate on `Outcome::Updated`.
///
/// Like `load`, this does not call `retain_known`. The caller runs it on whichever list it ends
/// up with (built-in, cached or refreshed), against the current `DataPack`.
pub fn apply(fetch: &dyn Fetch, base: &str, cache_dir: &Path, newer: Newer) -> Refreshed {
    let Newer { json, list: next, warnings } = newer;
    let icons = fetch_icons(fetch, base, next.version);
    // Nothing is cached unless the icons arrived, so a failed icons fetch is retried at next start.
    // The icons are saved before the list: a list without its icons is worse. If the second save
    // fails, icons.bin is ahead of styles.json, and `load_icons` catches that mismatch at load and
    // uses the built-in icons.
    let saved = match &icons {
        Ok(i) => cache::save_file(cache_dir, ICONS_FILE, &i.encode())
            .and_then(|()| cache::save_file(cache_dir, STYLES_FILE, json.as_bytes())),
        Err(_) => Ok(()),
    };
    let outcome = match (&icons, saved) {
        (_, Err(e)) => Outcome::Failed(format!("updated, but saving the cache failed: {e}")),
        (Err(e), Ok(())) => Outcome::Failed(format!("styles updated to v{}, but icons: {e}", next.version)),
        (Ok(_), Ok(())) => Outcome::Updated,
    };
    Refreshed { styles: next, icons: icons.ok(), outcome, warnings }
}

/// The current list kept as it is.
pub fn keep(current: &StylePack, outcome: Outcome) -> Refreshed {
    Refreshed { styles: current.clone(), icons: None, outcome, warnings: Vec::new() }
}

fn fetch_icons(fetch: &dyn Fetch, base: &str, version: u64) -> Result<Icons, String> {
    let bytes = fetch.get_capped(&format!("{base}/{ICONS_FILE}"), MAX_ICONS_BYTES as u64)?;
    let icons = Icons::decode(&bytes)?;
    if icons.version != version {
        return Err(format!("{ICONS_FILE} is for v{}, not v{version}", icons.version));
    }
    Ok(icons)
}

/// A small list for tests: one loop style with a target for Annie (1), one champion style for
/// Wukong (62). Augments and champions match `pack::sample_pack`.
#[cfg(test)]
pub(crate) fn sample_styles(version: u64) -> StylePack {
    let cooldowns = Cooldowns {
        q: vec![4.0; 5],
        w: vec![14.0, 13.0, 12.0, 11.0, 10.0],
        e: vec![14.0; 5],
        r: vec![130.0, 115.0, 100.0],
    };
    StylePack {
        schema: SCHEMA,
        version,
        patch: "16.23".into(),
        styles: vec![
            Style {
                id: "missile-loop".into(),
                name: "Missile loop".into(),
                kind: Kind::Generic,
                roles: vec!["mage".into()],
                champions: vec![],
                skip: vec![],
                core: vec![1001],
                support: vec![1003],
                full: 2,
                play: "Alternate Q and W.".into(),
                items: StyleItems { ap: vec![3118], ad: vec![] },
                champion_items: BTreeMap::new(),
                goal: Some(Goal::SpellLoop { loop_s: 0.75, refund: 0.3 }),
                targets: BTreeMap::from([(
                    1,
                    Target { spells: vec!["Q".into(), "W".into()], value: 135.0, hold: None },
                )]),
                source: Source::Hand,
                fun: false,
                why: String::new(),
            },
            Style {
                id: "waltz-wukong".into(),
                name: "Waltz Wukong".into(),
                kind: Kind::Champion,
                roles: vec![],
                champions: vec![62],
                skip: vec![],
                core: vec![1002, 1004],
                support: vec![],
                full: 2,
                play: "Dash in, waltz out.".into(),
                items: StyleItems::default(),
                champion_items: BTreeMap::from([(62, vec![4629])]),
                goal: None,
                targets: BTreeMap::new(),
                source: Source::Hand,
                fun: false,
                why: String::new(),
            },
        ],
        champions: BTreeMap::from([
            (
                1,
                ChampionData {
                    roles: vec!["mage".into()],
                    damage: Damage::Ap,
                    core_items: vec![3118],
                    cooldowns,
                    builds: vec![],
                    wod: vec![],
                    destiny: vec![],
                    paths: vec![],
                    fourth: vec![],
                    starts: vec![],
                },
            ),
            (
                62,
                ChampionData {
                    roles: vec!["fighter".into()],
                    damage: Damage::Ad,
                    core_items: vec![],
                    cooldowns: Cooldowns::default(),
                    builds: vec![],
                    wod: vec![],
                    destiny: vec![],
                    paths: vec![],
                    fourth: vec![],
                    starts: vec![],
                },
            ),
        ]),
        grants: BTreeMap::from([(1003, BTreeMap::from([("haste".to_string(), 60.0)]))]),
        items: BTreeMap::from([(3118, "Malignance".into()), (4629, "Cosmic Drive".into())]),
        spells: BTreeMap::from([
            (4, "Flash".into()),
            (6, "Ghost".into()),
            (13, "Clarity".into()),
            (32, "Mark".into()),
        ]),
        traps: BTreeMap::new(),
        item_gold: BTreeMap::new(),
        parts: BTreeMap::new(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::icons::sample_icons;
    use crate::pack::sample_pack;
    use crate::testkit::{FakeFetch, temp_dir};

    fn with_style(edit: impl FnOnce(&mut Value)) -> String {
        let mut v: Value = serde_json::from_str(&sample_styles(1).to_json()).unwrap();
        edit(&mut v["styles"][0]);
        v.to_string()
    }

    #[test]
    fn round_trips_through_json() {
        let pack = sample_styles(3);
        let (back, warnings) = StylePack::from_json(&pack.to_json()).unwrap();
        assert_eq!(back, pack);
        assert!(warnings.is_empty());
    }

    #[test]
    fn refuses_a_newer_schema_or_a_broken_file() {
        let mut v: Value = serde_json::from_str(&sample_styles(1).to_json()).unwrap();
        v["schema"] = (SCHEMA + 1).into();
        assert!(StylePack::from_json(&v.to_string()).unwrap_err().contains("schema 2"));
        assert!(StylePack::from_json("[]").unwrap_err().starts_with("styles:"));
    }

    #[test]
    fn drops_a_bad_entry_and_keeps_the_rest() {
        type Edit = Box<dyn Fn(&mut Value)>;
        let cases: [(&str, Edit); 6] = [
            ("unknown item 999", Box::new(|s| s["items"]["ap"] = serde_json::json!([999]))),
            ("unknown champion 7", Box::new(|s| s["skip"] = serde_json::json!([7]))),
            ("no core augments", Box::new(|s| s["core"] = serde_json::json!([]))),
            ("needs roles", Box::new(|s| s["roles"] = serde_json::json!([]))),
            (
                "bad target for champion 1",
                Box::new(|s| s["targets"]["1"]["spells"] = serde_json::json!(["Q"])),
            ),
            (
                "missing field `play`",
                Box::new(|s| {
                    s.as_object_mut().unwrap().remove("play");
                }),
            ),
        ];
        for (want, edit) in cases {
            let (pack, warnings) = StylePack::from_json(&with_style(edit)).unwrap();
            assert_eq!(pack.styles.len(), 1, "{want}");
            assert_eq!(pack.styles[0].id, "waltz-wukong");
            assert!(warnings.len() == 1 && warnings[0].contains(want), "{want}: {warnings:?}");
        }
    }

    #[test]
    fn an_unknown_goal_type_keeps_the_style_without_its_goal() {
        let json = with_style(|s| s["goal"] = serde_json::json!({"type": "teleport_loop", "x": 1}));
        let (pack, warnings) = StylePack::from_json(&json).unwrap();
        let style = pack.style("missile-loop").unwrap();
        assert!(style.goal.is_none() && style.targets.is_empty());
        assert!(warnings[0].contains("goal skipped"));
    }

    #[test]
    fn a_goal_with_an_extra_field_still_loads() {
        let json = with_style(|s| s["goal"]["future_knob"] = 1.into());
        let (pack, warnings) = StylePack::from_json(&json).unwrap();
        assert!(pack.style("missile-loop").unwrap().goal.is_some());
        assert!(warnings.is_empty());
    }

    /// Annie's loop target (Q + W, 135 at max ranks) with W held at rank 1 needing 75.
    fn held(t: &mut Target) {
        t.hold = Some(Hold { ranks: BTreeMap::from([("W".to_string(), 1)]), value: 75.0 });
    }

    #[test]
    fn a_hold_round_trips_and_shows_when_it_saves_50() {
        let mut pack = sample_styles(1);
        let t = pack.styles[0].targets.get_mut(&1).unwrap();
        assert_eq!((t.shown_hold(), t.shown_value()), (None, 135.0));
        held(t);
        assert_eq!(t.shown_value(), 75.0);
        let (back, warnings) = StylePack::from_json(&pack.to_json()).unwrap();
        assert_eq!(back, pack);
        assert!(warnings.is_empty(), "{warnings:?}");
        let t = pack.styles[0].targets.get_mut(&1).unwrap();
        t.hold.as_mut().unwrap().value = 85.0; // saves exactly 50
        assert_eq!(t.shown_value(), 85.0);
        t.hold.as_mut().unwrap().value = 90.0; // saves 45: kept in the list, not shown
        assert_eq!((t.shown_hold(), t.shown_value()), (None, 135.0));
    }

    #[test]
    fn an_older_augur_reads_a_held_target_as_the_max_rank_one() {
        // The target as Augurs from before holds read it: serde skips the field they don't know.
        #[derive(Deserialize)]
        struct Before {
            spells: Vec<String>,
            value: f64,
        }
        let mut t = sample_styles(1).styles[0].targets[&1].clone();
        held(&mut t);
        let json = serde_json::to_string(&t).unwrap();
        assert_eq!(json, r#"{"spells":["Q","W"],"value":135.0,"hold":{"ranks":{"W":1},"value":75.0}}"#);
        let before: Before = serde_json::from_str(&json).unwrap();
        assert_eq!((before.spells.join("+"), before.value), ("Q+W".to_string(), 135.0));
    }

    #[test]
    fn a_bad_hold_drops_the_style() {
        let hold = |ranks: Value, value: f64| {
            with_style(move |s| {
                s["targets"]["1"]["hold"] = serde_json::json!({"ranks": ranks, "value": value})
            })
        };
        let cases = [
            ("a spell not in the loop", hold(serde_json::json!({"E": 1}), 75.0)),
            ("the top rank", hold(serde_json::json!({"W": 5}), 75.0)),
            ("rank 0", hold(serde_json::json!({"W": 0}), 75.0)),
            ("no spells", hold(serde_json::json!({}), 75.0)),
            ("no less haste", hold(serde_json::json!({"W": 1}), 135.0)),
        ];
        for (why, json) in cases {
            let (pack, warnings) = StylePack::from_json(&json).unwrap();
            assert!(pack.style("missile-loop").is_none(), "{why}");
            assert!(warnings[0].contains("bad target for champion 1"), "{why}: {warnings:?}");
        }
        let both = hold(serde_json::json!({"Q": 4, "W": 1}), 75.0);
        assert!(StylePack::from_json(&both).unwrap().0.style("missile-loop").is_some());
        let r = Target { spells: vec!["Q".into(), "R".into()], value: 300.0, hold: None };
        let at = |slot: &str, rank| Hold { ranks: BTreeMap::from([(slot.to_string(), rank)]), value: 200.0 };
        assert!(hold_ok(&r, &at("R", 2)) && !hold_ok(&r, &at("R", 3)), "R has three ranks");
        // A stat goal's target has no loop spells, so it can't hold any.
        let stat = |hold: bool| {
            with_style(move |s| {
                s["goal"] = serde_json::json!({"type": "stat", "stat": "crit", "target": 1.0});
                s["targets"]["1"] = serde_json::json!({"value": 0.7});
                if hold {
                    s["targets"]["1"]["hold"] = serde_json::json!({"ranks": {"Q": 1}, "value": 0.5});
                }
            })
        };
        assert!(StylePack::from_json(&stat(false)).unwrap().0.style("missile-loop").is_some());
        assert!(StylePack::from_json(&stat(true)).unwrap().0.style("missile-loop").is_none());
    }

    #[test]
    fn checks_goal_values() {
        let json = with_style(|s| s["goal"]["refund"] = 1.5.into());
        let (pack, warnings) = StylePack::from_json(&json).unwrap();
        assert!(pack.style("missile-loop").is_none());
        assert!(warnings[0].contains("0 < refund < 1"));
    }

    #[test]
    fn a_second_entry_with_the_same_id_is_dropped() {
        let mut v: Value = serde_json::from_str(&sample_styles(1).to_json()).unwrap();
        let first = v["styles"][0].clone();
        v["styles"].as_array_mut().unwrap().push(first);
        let (pack, warnings) = StylePack::from_json(&v.to_string()).unwrap();
        assert_eq!(pack.styles.len(), 2);
        assert!(warnings[0].contains("second entry"));
    }

    #[test]
    fn retain_known_trims_augments_the_patch_lacks() {
        let mut styles = sample_styles(1);
        styles.styles[0].support.push(4242);
        let mut data = sample_pack();
        data.augments.retain(|a| a.id != 1002); // Wukong's style keeps 1004 as core
        let warnings = styles.retain_known(&data);
        assert_eq!(styles.styles[0].support, vec![1003]);
        assert_eq!(styles.styles[1].core, vec![1004]);
        assert_eq!(warnings.len(), 2);
        data.augments.retain(|a| a.id != 1004);
        styles.retain_known(&data);
        assert!(styles.style("waltz-wukong").is_none());
    }

    #[test]
    fn a_shown_text_that_cannot_be_shown_drops_the_style_or_its_why() {
        // The overlay draws a style's name, play and why, each on one line.
        for (field, bad) in [("name", "Missile\nLoop"), ("play", "Cast,\tthen"), ("play", "Cast\u{200B}it")] {
            let (pack, warnings) = StylePack::from_json(&with_style(|s| s[field] = bad.into())).unwrap();
            assert!(pack.style("missile-loop").is_none(), "{field}: {bad:?}");
            assert!(pack.style("waltz-wukong").is_some(), "{field}: the other styles load");
            assert!(warnings[0].contains("name and play must each be one line"), "{field}: {warnings:?}");
        }
        // A why is optional: a broken one goes, and the style stays.
        let (pack, warnings) =
            StylePack::from_json(&with_style(|s| s["why"] = "Refunds\u{2029}it".into())).unwrap();
        assert_eq!(pack.style("missile-loop").map(|s| s.why.as_str()), Some(""));
        assert_eq!(
            warnings,
            ["style missile-loop: why dropped (a line break, a control or an invisible character)"]
        );
    }

    #[test]
    fn a_blank_play_line_is_fine_only_on_an_auto_entry() {
        let blank = with_style(|s| s["play"] = "".into());
        let (pack, warnings) = StylePack::from_json(&blank).unwrap();
        assert!(pack.style("missile-loop").is_none());
        assert!(warnings[0].contains("play can't be blank on a hand entry"), "{warnings:?}");
        let auto = with_style(|s| {
            s["play"] = "".into();
            s["source"] = "auto".into();
        });
        let (pack, warnings) = StylePack::from_json(&auto).unwrap();
        assert_eq!(pack.style("missile-loop").unwrap().source, Source::Auto);
        assert!(warnings.is_empty());
    }

    #[test]
    fn new_fields_round_trip_and_unknown_fields_are_skipped() {
        // Older Augurs read newer lists the same way: fields they don't know are skipped.
        let mut v: Value = serde_json::from_str(&sample_styles(1).to_json()).unwrap();
        v["traps"] = serde_json::json!({"62": [1001]});
        v["later"] = true.into();
        v["styles"][0]["later"] = true.into();
        let (pack, warnings) = StylePack::from_json(&v.to_string()).unwrap();
        assert_eq!(pack.traps[&62], vec![1001]);
        assert!(warnings.is_empty());
        let json = sample_styles(1).to_json();
        assert!(
            !json.contains("\"source\"") && !json.contains("\"traps\""),
            "a hand-only list names neither"
        );
        assert!(
            !json.contains("\"skip\"") && !json.contains("\"support\": []") && !json.contains("\"hold\""),
            "empty fields aren't written"
        );
        assert_eq!(StylePack::from_json(&json).unwrap().0, sample_styles(1), "and still read back the same");
    }

    #[test]
    fn spell_names_round_trip_and_a_list_from_before_them_has_none() {
        let json = sample_styles(1).to_json();
        assert!(json.contains(r#""32": "Mark""#), "{json}");
        assert_eq!(StylePack::from_json(&json).unwrap().0, sample_styles(1));
        let mut old = sample_styles(1);
        old.spells.clear();
        let json = old.to_json();
        assert!(!json.contains(r#""spells": {"#), "an empty table isn't written");
        assert!(StylePack::from_json(&json).unwrap().0.spells.is_empty());
    }

    #[test]
    fn retain_known_shrinks_auto_chains_and_traps() {
        let mut styles = sample_styles(1);
        styles.styles[1].source = Source::Auto; // Waltz Wukong: core 1002 and 1004, full 2
        styles.traps.insert(62, vec![1001, 1002]);
        let mut data = sample_pack();
        data.augments.retain(|a| a.id != 1002);
        let warnings = styles.retain_known(&data);
        assert!(styles.style("waltz-wukong").is_none(), "one member left isn't a chain");
        assert!(warnings.iter().any(|w| w.contains("waltz-wukong: too few augments left")), "{warnings:?}");
        assert_eq!(styles.traps[&62], vec![1001]);
    }

    #[test]
    fn an_auto_chain_that_shrinks_but_survives_keeps_a_smaller_full() {
        let mut styles = sample_styles(1);
        let waltz = &mut styles.styles[1];
        waltz.source = Source::Auto;
        waltz.support = vec![1003];
        waltz.full = 3;
        let mut data = sample_pack();
        data.augments.retain(|a| a.id != 1003);
        styles.retain_known(&data);
        let waltz = styles.style("waltz-wukong").unwrap();
        assert_eq!((waltz.core.len() + waltz.support.len(), waltz.full), (2, 2));
    }

    #[test]
    fn cooldowns_by_slot() {
        let c = &sample_styles(1).champions[&1].cooldowns;
        assert_eq!(c.slot("W").unwrap()[4], 10.0);
        assert_eq!(c.slot("R").unwrap().len(), 3);
        assert!(c.slot("P").is_none());
    }

    /// `find_newer` then `apply`, as `update::run` does.
    fn refresh(fetch: &FakeFetch, base: &str, dir: &Path, current: &StylePack) -> Refreshed {
        match find_newer(fetch, base, current) {
            Ok(None) => keep(current, Outcome::Unchanged),
            Err(e) => keep(current, Outcome::Failed(e)),
            Ok(Some(newer)) => {
                assert_eq!(newer.step(), Step::Styles { version: newer.list.version });
                apply(fetch, base, dir, newer)
            }
        }
    }

    pub(crate) fn network(styles: &StylePack, icons: &Icons) -> FakeFetch {
        let fake = FakeFetch::new().with("GH/styles.json", &styles.to_json());
        fake.with_bytes("GH/icons.bin", icons.encode())
    }

    #[test]
    fn refresh_takes_a_higher_version_with_its_icons() {
        let dir = temp_dir("styles-refresh-new");
        let net = network(&sample_styles(5), &sample_icons(5));
        let r = refresh(&net, "GH", &dir, &sample_styles(4));
        assert_eq!(r.outcome, Outcome::Updated);
        assert_eq!(r.styles.version, 5);
        assert_eq!(r.icons, Some(sample_icons(5)));
        assert_eq!(load(&dir, &sample_styles(4)).version, 5);
        assert_eq!(load_icons(&dir, &sample_icons(4), 5), sample_icons(5));
    }

    #[test]
    fn refresh_ignores_the_same_or_an_older_version() {
        let dir = temp_dir("styles-refresh-same");
        let net = network(&sample_styles(5), &sample_icons(5));
        let r = refresh(&net, "GH", &dir, &sample_styles(5));
        assert_eq!(r.outcome, Outcome::Unchanged);
        assert!(r.icons.is_none());
        assert!(!net.was_asked("GH/icons.bin"));
        assert!(!dir.join(STYLES_FILE).exists());
    }

    #[test]
    fn refresh_takes_the_list_in_memory_when_its_icons_are_wrong() {
        let dir = temp_dir("styles-refresh-icons");
        let net = network(&sample_styles(5), &sample_icons(4));
        let r = refresh(&net, "GH", &dir, &sample_styles(4));
        assert!(matches!(r.outcome, Outcome::Failed(ref e) if e.contains("icons.bin is for v4, not v5")));
        assert_eq!(r.styles.version, 5);
        assert!(r.icons.is_none());
        assert!(!dir.join(ICONS_FILE).exists());
        assert!(!dir.join(STYLES_FILE).exists());
    }

    #[test]
    fn a_known_goal_type_with_a_missing_field_drops_the_style() {
        let json = with_style(|s| {
            s["goal"].as_object_mut().unwrap().remove("refund");
        });
        let (pack, warnings) = StylePack::from_json(&json).unwrap();
        assert!(pack.style("missile-loop").is_none());
        assert!(pack.style("waltz-wukong").is_some());
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("bad goal"));
    }

    #[test]
    fn unknown_core_items_are_trimmed() {
        let mut pack = sample_styles(1);
        pack.champions.get_mut(&1).unwrap().core_items.push(999);
        let (back, warnings) = StylePack::from_json(&pack.to_json()).unwrap();
        assert_eq!(back.champions[&1].core_items, vec![3118]);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("champion 1"));
    }

    #[test]
    fn refresh_keeps_the_current_list_on_any_list_failure() {
        let dir = temp_dir("styles-refresh-fail");
        let offline = refresh(&FakeFetch::new(), "GH", &dir, &sample_styles(4));
        assert!(matches!(offline.outcome, Outcome::Failed(ref e) if e.contains("404")));
        assert_eq!(offline.styles, sample_styles(4));
        let huge = FakeFetch::new().with("GH/styles.json", &" ".repeat(MAX_STYLES_BYTES + 1));
        let r = refresh(&huge, "GH", &dir, &sample_styles(4));
        assert!(matches!(r.outcome, Outcome::Failed(ref e) if e.contains("cap")));
        let broken = FakeFetch::new().with("GH/styles.json", "{\"schema\": 1}");
        let r = refresh(&broken, "GH", &dir, &sample_styles(4));
        assert!(matches!(r.outcome, Outcome::Failed(ref e) if e.contains("version")));
        assert!(!dir.join(STYLES_FILE).exists());
    }

    fn sparse(path: &std::path::Path, len: usize) {
        std::fs::File::create(path).unwrap().set_len(len as u64).unwrap();
    }

    #[test]
    fn a_styles_cache_over_the_size_cap_is_not_read() {
        let dir = temp_dir("styles-load-big");
        let starter = sample_styles(3);
        sparse(&dir.join(STYLES_FILE), MAX_STYLES_BYTES + 1);
        let (pack, note, _) = load_noted(&dir, &starter);
        assert_eq!(pack, starter);
        assert!(note.unwrap().contains("cap"));
    }

    #[test]
    fn an_icons_cache_over_the_size_cap_is_not_read() {
        let dir = temp_dir("icons-load-big");
        let starter = sample_icons(3);
        sparse(&dir.join(ICONS_FILE), MAX_ICONS_BYTES + 1);
        let (icons, note) = load_icons_noted(&dir, &starter, 4);
        assert_eq!(icons, starter);
        assert!(note.unwrap().contains("cap"));
    }

    #[test]
    fn load_noted_says_why_a_styles_cache_is_refused_and_is_quiet_otherwise() {
        let dir = temp_dir("styles-load-noted");
        let starter = sample_styles(3);
        assert_eq!(load_noted(&dir, &starter), (starter.clone(), None, vec![]), "no cache");
        std::fs::write(dir.join(STYLES_FILE), "not json").unwrap();
        let (pack, note, _) = load_noted(&dir, &starter);
        assert_eq!(pack, starter);
        assert!(note.unwrap().contains("refused"));
        std::fs::write(dir.join(STYLES_FILE), sample_styles(4).to_json()).unwrap();
        assert_eq!(load_noted(&dir, &starter), (sample_styles(4), None, vec![]), "a newer cache is used");
    }

    #[test]
    fn load_noted_gives_a_cached_list_s_own_warnings() {
        let dir = temp_dir("styles-load-warnings");
        let starter = sample_styles(3);
        // A newer list, one of its styles with a blank name.
        let mut cached: Value = serde_json::from_str(&sample_styles(4).to_json()).unwrap();
        cached["styles"][0]["name"] = "".into();
        std::fs::write(dir.join(STYLES_FILE), cached.to_string()).unwrap();
        let (pack, note, warnings) = load_noted(&dir, &starter);
        assert_eq!((pack.version, note), (4, None));
        assert!(warnings.iter().any(|w| w.contains("can't be blank")), "{warnings:?}");
        // The same list, no newer than the built-in one: the built-in list is used, with no warnings.
        cached["version"] = 3.into();
        std::fs::write(dir.join(STYLES_FILE), cached.to_string()).unwrap();
        assert_eq!(load_noted(&dir, &starter), (starter.clone(), None, vec![]));
    }

    /// `sample_styles(4)`'s JSON with `n` copies of `entry` ahead of its two styles.
    fn with_entries(entry: &str, n: usize) -> String {
        let head = sample_styles(4).to_json();
        let at = head.find("\"styles\": [").unwrap() + "\"styles\": [".len();
        let entries = format!("{entry},").repeat(n);
        format!("{}{entries}{}", &head[..at], &head[at..])
    }

    #[test]
    fn a_list_keeps_its_first_twenty_warnings_and_counts_the_rest() {
        for (bad, more) in [(20, None), (21, Some("1 more warning")), (25, Some("5 more warnings"))] {
            let (pack, warnings) = StylePack::from_json(&with_entries("{}", bad)).unwrap();
            assert_eq!(pack.styles.len(), 2, "{bad}: the good styles still load");
            assert_eq!(warnings.get(20).map(String::as_str), more, "{bad}");
            assert_eq!(warnings.len(), 20 + usize::from(more.is_some()), "{bad}: {warnings:?}");
            assert_eq!(warnings[0], "style #1: missing field `id`, dropped");
            assert_eq!(warnings[19], "style #20: missing field `id`, dropped");
        }
    }

    #[test]
    fn each_kept_warning_is_one_line_of_at_most_200_characters() {
        // serde quotes the value it refused, whole: a hand edit can make that megabytes.
        let long = format!(r#"{{"full": "{}"}}"#, "é".repeat(1 << 20));
        let (_, warnings) = StylePack::from_json(&with_entries(&long, 1)).unwrap();
        let w = &warnings[0];
        let start: String = w.chars().take(60).collect();
        assert_eq!(w.chars().count(), 201, "{start}");
        assert!(w.starts_with("style #1: invalid type: string \"é") && w.ends_with("é…"), "{start}");
        // Exactly 200 characters, multi-byte ones too, stay whole.
        assert_eq!(one_line(&"€".repeat(200)), "€".repeat(200));
        assert_eq!(one_line(&"€".repeat(201)), format!("{}…", "€".repeat(200)));
    }

    #[test]
    fn a_style_id_s_line_break_stays_on_its_line() {
        // A style's id is quoted as it's written: a line break in it must not start a line in
        // augur.log (a lone \r does in Notepad, U+2028 and U+2029 do in a browser).
        let mut v: Value = serde_json::from_str(&sample_styles(4).to_json()).unwrap();
        v["styles"][0]["id"] = "missile\r\n\tloop\u{2028}\u{2029}x".into();
        let first = v["styles"][0].clone();
        v["styles"].as_array_mut().unwrap().push(first);
        let (_, warnings) = StylePack::from_json(&v.to_string()).unwrap();
        assert_eq!(warnings, vec!["style missile   loop  x: a second entry with this id, dropped"]);
    }

    #[test]
    fn a_champion_that_doesnt_read_is_dropped_with_its_styles_and_the_rest_load() {
        let mut v: Value = serde_json::from_str(&sample_styles(4).to_json()).unwrap();
        v["champions"]["1"]["damage"] = 5.into(); // Annie's entry no longer reads
        v["champions"]["x"] = v["champions"]["62"].clone(); // nor does a key that isn't an id
        v["champions"]["01"] = v["champions"]["62"].clone(); // nor one that isn't written as one
        let (pack, warnings) = StylePack::from_json(&v.to_string()).unwrap();
        assert_eq!(pack.champions.keys().copied().collect::<Vec<_>>(), vec![62], "Wukong stays");
        assert!(
            warnings.iter().any(|w| w.starts_with("champion 1: ") && w.ends_with(", dropped")),
            "{warnings:?}"
        );
        assert!(warnings.contains(&"champion x: not a champion id, dropped".to_string()), "{warnings:?}");
        assert!(warnings.contains(&"champion 01: not a champion id, dropped".to_string()), "{warnings:?}");
        // The loop style has a target for Annie, so it goes too; Wukong's style loads.
        let ids: Vec<&str> = pack.styles.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["waltz-wukong"]);
        // `parse_style` puts the style's id before its error.
        assert!(
            warnings.contains(&"style #1: missile-loop: unknown champion 1, dropped".to_string()),
            "{warnings:?}"
        );
    }

    #[test]
    fn retain_known_keeps_its_first_twenty_warnings_and_counts_the_rest() {
        let mut styles = sample_styles(1);
        let loop_style = styles.styles[0].clone();
        for i in 0..30 {
            styles.styles.push(Style { id: format!("loop-{i}"), ..loop_style.clone() });
        }
        let mut data = sample_pack();
        data.augments.retain(|a| a.id != 1003); // each of the 31 loops loses its support augment
        let warnings = styles.retain_known(&data);
        assert_eq!(warnings.len(), 21, "{warnings:?}");
        assert_eq!(
            warnings[0],
            "style missile-loop: 1 support augment(s) aren't in this patch's Mayhem list"
        );
        assert_eq!(warnings[20], "11 more warnings");
        assert_eq!(styles.styles.len(), 32, "the styles themselves are all kept");
    }

    #[test]
    fn a_cache_at_the_size_cap_full_of_bad_entries_keeps_21_short_warnings() {
        let dir = temp_dir("styles-load-many-warnings");
        let n = (MAX_STYLES_BYTES - sample_styles(4).to_json().len()) / 3;
        let json = with_entries("{}", n);
        assert!(json.len() <= MAX_STYLES_BYTES, "{} B", json.len());
        std::fs::write(dir.join(STYLES_FILE), &json).unwrap();
        let (pack, note, warnings) = load_noted(&dir, &sample_styles(3));
        assert_eq!((pack.version, pack.styles.len(), note), (4, 2, None));
        assert_eq!(warnings.len(), 21);
        assert_eq!(warnings[20], format!("{} more warnings", n - 20));
        let bytes: usize = warnings.iter().map(String::len).sum();
        assert!(bytes < 2048, "{bytes} B kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_icons_noted_says_why_an_icons_cache_is_refused_and_is_quiet_otherwise() {
        let dir = temp_dir("icons-load-noted");
        let starter = sample_icons(3);
        assert_eq!(load_icons_noted(&dir, &starter, 4), (starter.clone(), None), "no cache");
        std::fs::write(dir.join(ICONS_FILE), b"junk").unwrap();
        let (icons, note) = load_icons_noted(&dir, &starter, 4);
        assert_eq!(icons, starter);
        assert!(note.unwrap().contains("refused"));
        std::fs::write(dir.join(ICONS_FILE), sample_icons(4).encode()).unwrap();
        assert_eq!(load_icons_noted(&dir, &starter, 4), (sample_icons(4), None), "a newer cache is used");
    }

    #[test]
    fn cached_icons_for_another_list_version_are_not_used() {
        let dir = temp_dir("icons-load-mismatch");
        let starter = sample_icons(3);
        std::fs::write(dir.join(ICONS_FILE), sample_icons(4).encode()).unwrap();
        let (icons, note) = load_icons_noted(&dir, &starter, 5);
        assert_eq!(icons, starter);
        assert_eq!(note.as_deref(), Some("cached icons.bin is v4, the list is v5"));
        assert_eq!(load_icons(&dir, &starter, 5), starter);
    }

    #[test]
    fn a_cached_list_that_loses_to_the_built_in_one_is_removed() {
        let dir = temp_dir("styles-load-stale");
        std::fs::write(dir.join(STYLES_FILE), sample_styles(3).to_json()).unwrap();
        assert_eq!(load(&dir, &sample_styles(3)), sample_styles(3));
        assert!(!dir.join(STYLES_FILE).exists());
        std::fs::write(dir.join(STYLES_FILE), "not json").unwrap();
        load(&dir, &sample_styles(3));
        assert!(dir.join(STYLES_FILE).exists(), "a damaged file stays");
    }

    #[test]
    fn cached_icons_no_newer_than_the_built_in_ones_are_removed_and_newer_ones_kept() {
        let dir = temp_dir("icons-load-stale");
        // As a real log had it: cached icons older than the built-in ones and the list.
        std::fs::write(dir.join(ICONS_FILE), sample_icons(2).encode()).unwrap();
        let (icons, note) = load_icons_noted(&dir, &sample_icons(3), 3);
        assert_eq!(
            (icons, note.as_deref()),
            (sample_icons(3), Some("cached icons.bin is v2, the list is v3"))
        );
        assert!(!dir.join(ICONS_FILE).exists(), "gone: the next start has no note");
        // Newer than the built-in ones, for another list: kept, as that list may load next start.
        std::fs::write(dir.join(ICONS_FILE), sample_icons(4).encode()).unwrap();
        load_icons_noted(&dir, &sample_icons(3), 5);
        assert!(dir.join(ICONS_FILE).exists());
        std::fs::write(dir.join(ICONS_FILE), b"junk").unwrap();
        load_icons_noted(&dir, &sample_icons(3), 3);
        assert!(dir.join(ICONS_FILE).exists(), "a damaged file stays");
    }

    #[test]
    fn cached_icons_for_this_list_version_are_used() {
        let dir = temp_dir("icons-load-match");
        std::fs::write(dir.join(ICONS_FILE), sample_icons(5).encode()).unwrap();
        assert_eq!(load_icons_noted(&dir, &sample_icons(3), 5), (sample_icons(5), None));
        // Newer than the built-in is still required.
        assert_eq!(load_icons_noted(&dir, &sample_icons(5), 5), (sample_icons(5), None));
    }

    fn without_styles(version: u64) -> StylePack {
        StylePack { styles: vec![], ..sample_styles(version) }
    }

    fn without_spell_names(version: u64) -> StylePack {
        StylePack { spells: BTreeMap::new(), ..sample_styles(version) }
    }

    #[test]
    fn an_empty_newer_list_is_refused() {
        let dir = temp_dir("styles-refresh-empty");
        let net = network(&without_styles(5), &sample_icons(5));
        let r = refresh(&net, "GH", &dir, &sample_styles(4));
        assert!(
            matches!(&r.outcome, Outcome::Failed(e) if e.contains("keeping the current list")),
            "{:?}",
            r.outcome
        );
        assert_eq!(r.styles, sample_styles(4));
        assert!(r.icons.is_none());
        assert!(!dir.join(STYLES_FILE).exists() && !dir.join(ICONS_FILE).exists());
    }

    #[test]
    fn a_newer_list_without_spell_names_is_refused() {
        let dir = temp_dir("styles-refresh-no-spells");
        let net = network(&without_spell_names(5), &sample_icons(5));
        let r = refresh(&net, "GH", &dir, &sample_styles(4));
        assert!(
            matches!(&r.outcome, Outcome::Failed(e) if e.contains("keeping the current list")),
            "{:?}",
            r.outcome
        );
        assert_eq!(r.styles, sample_styles(4));
        assert!(!dir.join(STYLES_FILE).exists() && !dir.join(ICONS_FILE).exists());
    }

    /// `sample_styles(version)` with each of its two styles under `copies` ids: 2 × `copies` styles.
    fn with_copies(version: u64, copies: usize) -> StylePack {
        let base = sample_styles(version);
        let mut styles = Vec::new();
        for i in 0..copies {
            for s in &base.styles {
                styles.push(Style { id: format!("{}-{i}", s.id), ..s.clone() });
            }
        }
        StylePack { styles, ..base }
    }

    #[test]
    fn a_newer_list_with_under_a_quarter_of_the_styles_is_refused() {
        let dir = temp_dir("styles-refresh-sliver");
        let current = with_copies(4, 4);
        let sliver = StylePack { styles: sample_styles(5).styles[..1].to_vec(), ..sample_styles(5) };
        let r = refresh(&network(&sliver, &sample_icons(5)), "GH", &dir, &current);
        assert!(
            matches!(&r.outcome, Outcome::Failed(e)
                if e == "the newer list (v5) keeps 1 of 8 styles; keeping the current list"),
            "{:?}",
            r.outcome
        );
        assert_eq!(r.styles, current);
        assert!(!dir.join(STYLES_FILE).exists() && !dir.join(ICONS_FILE).exists());
        let quarter = refresh(&network(&sample_styles(5), &sample_icons(5)), "GH", &dir, &current);
        assert_eq!(quarter.outcome, Outcome::Updated, "two of eight is still taken");
    }

    /// `sample_styles(version)` with `extra` more champions: copies of Annie under ids 100, 101, ….
    fn with_champions(version: u64, extra: i64) -> StylePack {
        let mut list = sample_styles(version);
        let annie = list.champions[&1].clone();
        list.champions.extend((100..100 + extra).map(|id| (id, annie.clone())));
        list
    }

    #[test]
    fn a_newer_list_with_under_a_quarter_of_the_champions_is_refused() {
        // Each champion's builds, first items, starts and haste targets are in the list: once cached,
        // a list that lost most of them would take those away at every start.
        let dir = temp_dir("styles-refresh-few-champions");
        // Twenty of ours: four is under a quarter, five is a quarter.
        let current = with_champions(4, 18);
        let r = refresh(&network(&with_champions(5, 2), &sample_icons(5)), "GH", &dir, &current);
        assert!(
            matches!(&r.outcome, Outcome::Failed(e)
                if e == "the newer list (v5) keeps 4 of 20 champions; keeping the current list"),
            "{:?}",
            r.outcome
        );
        assert_eq!(r.styles, current);
        assert!(!dir.join(STYLES_FILE).exists() && !dir.join(ICONS_FILE).exists());
        let quarter = refresh(&network(&with_champions(5, 3), &sample_icons(5)), "GH", &dir, &current);
        assert_eq!(quarter.outcome, Outcome::Updated, "five of twenty is still taken");
    }

    #[test]
    fn a_list_refused_for_its_champions_quotes_its_first_warning() {
        // Champions this Augur can't read are dropped, with a warning each: the refusal says the first.
        let dir = temp_dir("styles-refresh-champions-warning");
        let current = with_champions(4, 18);
        let mut bad: Value = serde_json::from_str(&sample_styles(5).to_json()).unwrap();
        for id in 200..218 {
            bad["champions"][id.to_string()] = "not a champion".into();
        }
        let net = FakeFetch::new()
            .with("GH/styles.json", &bad.to_string())
            .with_bytes("GH/icons.bin", sample_icons(5).encode());
        // The list's own first warning, as `from_json` keeps it: champions are read first.
        let (_, warnings) = StylePack::from_json(&bad.to_string()).unwrap();
        let first = &warnings[0];
        assert!(first.starts_with("champion 200: ") && first.ends_with(", dropped"), "{first}");
        let r = refresh(&net, "GH", &dir, &current);
        let Outcome::Failed(e) = &r.outcome else { panic!("{:?}", r.outcome) };
        assert_eq!(
            e,
            &format!(
                "the newer list (v5) keeps 2 of 20 champions (its first warning: {first}); keeping the current list"
            )
        );
    }

    #[test]
    fn a_list_refused_for_its_styles_quotes_its_first_warning() {
        // The same for styles: eight of ours, and a newer list whose second style doesn't read.
        let dir = temp_dir("styles-refresh-styles-warning");
        let current = with_copies(4, 4);
        let mut bad: Value = serde_json::from_str(&sample_styles(5).to_json()).unwrap();
        bad["styles"][1] = "not a style".into();
        let (_, warnings) = StylePack::from_json(&bad.to_string()).unwrap();
        let first = &warnings[0];
        assert!(first.starts_with("style #2: ") && first.ends_with(", dropped"), "{first}");
        let net = FakeFetch::new()
            .with("GH/styles.json", &bad.to_string())
            .with_bytes("GH/icons.bin", sample_icons(5).encode());
        let r = refresh(&net, "GH", &dir, &current);
        let Outcome::Failed(e) = &r.outcome else { panic!("{:?}", r.outcome) };
        assert_eq!(
            e,
            &format!(
                "the newer list (v5) keeps 1 of 8 styles (its first warning: {first}); keeping the current list"
            )
        );
    }

    #[test]
    fn each_refusal_quotes_the_kind_of_warning_that_explains_it() {
        // A champion dropped as well as a style: the styles refusal quotes the style's warning, though
        // the champion's comes first (`from_json` reads champions first).
        let dir = temp_dir("styles-refresh-own-kind");
        let mut bad: Value = serde_json::from_str(&sample_styles(5).to_json()).unwrap();
        bad["styles"][1] = "not a style".into();
        bad["champions"]["200"] = "not a champion".into();
        let net = |bad: &Value| {
            FakeFetch::new()
                .with("GH/styles.json", &bad.to_string())
                .with_bytes("GH/icons.bin", sample_icons(5).encode())
        };
        let r = refresh(&net(&bad), "GH", &dir, &with_copies(4, 4));
        let Outcome::Failed(e) = &r.outcome else { panic!("{:?}", r.outcome) };
        assert!(e.contains("(its first warning: style #2: not an object, dropped)"), "{e}");
        // Refused for its styles with only a champion's warning: champions this Augur can't read take
        // the styles that name them along, so the champion's warning is the reason.
        let mut cascade: Value = serde_json::from_str(&sample_styles(5).to_json()).unwrap();
        cascade["styles"].as_array_mut().unwrap().truncate(1);
        cascade["champions"]["200"] = "not a champion".into();
        let r = refresh(&net(&cascade), "GH", &dir, &with_copies(4, 4));
        let Outcome::Failed(e) = &r.outcome else { panic!("{:?}", r.outcome) };
        assert!(e.contains("styles (its first warning: champion 200: "), "{e}");
        // Refused for its champions with only a style's warning: no quote, rather than the wrong kind.
        bad["champions"].as_object_mut().unwrap().remove("200");
        let r = refresh(&net(&bad), "GH", &dir, &with_champions(4, 18));
        let Outcome::Failed(e) = &r.outcome else { panic!("{:?}", r.outcome) };
        assert_eq!(e, "the newer list (v5) keeps 2 of 20 champions; keeping the current list");
    }

    #[test]
    fn a_list_with_no_styles_left_quotes_its_first_warning() {
        // Every style unreadable, the likeliest shape of a format this Augur doesn't know.
        let dir = temp_dir("styles-refresh-no-styles-warning");
        let mut bad: Value = serde_json::from_str(&sample_styles(5).to_json()).unwrap();
        let n = bad["styles"].as_array().unwrap().len();
        bad["styles"] = vec![Value::from("not a style"); n].into();
        let net = FakeFetch::new()
            .with("GH/styles.json", &bad.to_string())
            .with_bytes("GH/icons.bin", sample_icons(5).encode());
        let r = refresh(&net, "GH", &dir, &sample_styles(4));
        let Outcome::Failed(e) = &r.outcome else { panic!("{:?}", r.outcome) };
        assert_eq!(
            e,
            "the newer list (v5) has no styles (its first warning: style #1: not an object, dropped); keeping the current list"
        );
    }

    #[test]
    fn a_newer_list_more_than_a_thousand_versions_up_is_refused() {
        let dir = temp_dir("styles-refresh-ceiling");
        let far = 4 + MAX_VERSION_JUMP + 1;
        let r = refresh(&network(&sample_styles(far), &sample_icons(far)), "GH", &dir, &sample_styles(4));
        assert!(
            matches!(&r.outcome, Outcome::Failed(e)
                if e == &format!("the newer list (v{far}) is more than 1000 versions above ours (v4); keeping the current list")),
            "{:?}",
            r.outcome
        );
        assert!(!dir.join(STYLES_FILE).exists());
        let top = 4 + MAX_VERSION_JUMP;
        let taken = refresh(&network(&sample_styles(top), &sample_icons(top)), "GH", &dir, &sample_styles(4));
        assert_eq!(taken.outcome, Outcome::Updated);
    }

    #[test]
    fn a_cached_list_without_spell_names_loses_to_the_built_in_one() {
        let dir = temp_dir("styles-load-no-spells");
        std::fs::write(dir.join(STYLES_FILE), without_spell_names(4).to_json()).unwrap();
        assert_eq!(load(&dir, &sample_styles(3)), sample_styles(3));
        let plain = without_spell_names(3);
        // A losing load removes the file: written again.
        std::fs::write(dir.join(STYLES_FILE), without_spell_names(4).to_json()).unwrap();
        assert_eq!(load(&dir, &plain).version, 4, "unless the built-in list has none either");
    }

    #[test]
    fn load_falls_back_to_the_starter() {
        let dir = temp_dir("styles-load");
        let starter = sample_styles(3);
        assert_eq!(load(&dir, &starter), starter); // no cache
        std::fs::write(dir.join(STYLES_FILE), "not json").unwrap();
        assert_eq!(load(&dir, &starter), starter); // corrupt cache
        std::fs::write(dir.join(STYLES_FILE), sample_styles(3).to_json()).unwrap();
        assert_eq!(load(&dir, &starter), starter); // same version: the built-in copy wins
        std::fs::write(dir.join(ICONS_FILE), b"junk").unwrap();
        assert_eq!(load_icons(&dir, &sample_icons(3), 3), sample_icons(3));
    }

    /// sample_styles with two builds for Annie (1), the finished items' gold and one component.
    fn with_builds() -> StylePack {
        let mut pack = sample_styles(1);
        pack.items.insert(3161, "Spear of Shojin".into());
        pack.champions.get_mut(&1).unwrap().builds = vec![
            BuildOption {
                family: Family::Ap,
                items: vec![3118, 4629],
                next: vec![],
                sets: vec![vec![3118, 4629], vec![3118, 9999]],
                cards: vec![1001],
                starters: vec![],
            },
            BuildOption {
                family: Family::Ad,
                items: vec![3161],
                next: vec![],
                sets: vec![vec![3161]],
                cards: vec![1003],
                starters: vec![],
            },
        ];
        pack.item_gold = BTreeMap::from([(1058, 1200), (3118, 2700), (3161, 3100), (4629, 2900)]);
        pack.parts = BTreeMap::from([(1058, vec![3118])]);
        pack
    }

    #[test]
    fn builds_round_trip_and_a_list_without_them_names_none() {
        let pack = with_builds();
        let json = pack.to_json();
        for want in [r#""family": "ap""#, r#""item_gold": {"#, r#""parts": {"#, r#""cards": ["#] {
            assert!(json.contains(want), "{want} in {json}");
        }
        let (back, warnings) = StylePack::from_json(&json).unwrap();
        assert_eq!(back, pack);
        assert!(warnings.is_empty(), "a set's items need no names: {warnings:?}");
        let plain = sample_styles(1).to_json();
        for field in ["builds", "item_gold", "parts", "next", "sets", "cards"] {
            assert!(!plain.contains(&format!("\"{field}\"")), "{field} isn't written when empty");
        }
    }

    #[test]
    fn a_build_with_a_family_this_augur_does_not_know_is_skipped() {
        let mut json: Value = serde_json::from_str(&with_builds().to_json()).unwrap();
        json["champions"]["1"]["builds"] = serde_json::json!([
            {"family": "mage", "items": [3118]},
            {"family": "ad", "items": [3161]},
        ]);
        let (back, warnings) = StylePack::from_json(&json.to_string()).unwrap();
        assert_eq!(warnings, vec!["champion 1: 1 build(s) dropped (unreadable, or no named item)"]);
        let annie = &back.champions[&1];
        assert_eq!(annie.builds.len(), 1);
        assert_eq!((annie.builds[0].family, &annie.builds[0].items), (Family::Ad, &vec![3161]));
        assert_eq!(back.champions.len(), with_builds().champions.len());
        assert_eq!(back.items, with_builds().items);
    }

    #[test]
    fn build_items_without_a_name_are_trimmed() {
        let mut pack = with_builds();
        let builds = &mut pack.champions.get_mut(&1).unwrap().builds;
        builds[0].next.push(999);
        builds[1].items = vec![998];
        let (back, warnings) = StylePack::from_json(&pack.to_json()).unwrap();
        let builds = &back.champions[&1].builds;
        assert_eq!(builds.len(), 1, "a build left with no items is dropped");
        assert_eq!((&builds[0].items, &builds[0].next), (&vec![3118, 4629], &vec![]));
        assert_eq!(
            warnings,
            vec![
                "champion 1: 2 build item(s) aren't in the item list",
                "champion 1: 1 build(s) dropped (unreadable, or no named item)"
            ]
        );
    }

    #[test]
    fn an_entry_this_augur_cant_read_is_counted_in_its_list_s_line() {
        // Annie with every item these lists name, and each list in turn: one entry this Augur can't read
        // (an unknown family, a name for an id, a short row, a lift past what it holds) beside a good one.
        let mut pack = with_paths();
        pack.items.extend(with_destiny().items);
        pack.items.extend(with_starts().items);
        let base: Value = serde_json::from_str(&pack.to_json()).unwrap();
        let cases = [
            (
                "builds",
                serde_json::json!([{"family": "mage", "items": [3118]}, {"family": "ad", "items": [3161]}]),
                "1 build(s) dropped (unreadable, or no named item)".to_string(),
            ),
            (
                "destiny",
                serde_json::json!([["x", null, true, false], [4646, 5293, true, false]]),
                format!(
                    "1 Destiny item(s) dropped (unreadable, unnamed, flagless, repeated or past {MAX_DESTINY}), \
                     0 rate(s) past 100 % cleared"
                ),
            ),
            (
                "paths",
                serde_json::json!(["3118", [3118, 4629, 3161, 34]]),
                "1 item path(s) dropped (unreadable)".to_string(),
            ),
            (
                "fourth",
                serde_json::json!([[3161], [3161, 22]]),
                "1 4th item(s) dropped (unreadable)".to_string(),
            ),
            (
                "starts",
                serde_json::json!([{"items": [1055], "lift": 99999}, {"items": [1036, 3177], "lift": 28}]),
                format!(
                    "1 starting set(s) dropped (unreadable, an unnamed item, a repeat, or past {MAX_STARTS})"
                ),
            ),
        ];
        for (field, list, line) in cases {
            let mut v = base.clone();
            let annie = v["champions"]["1"].as_object_mut().unwrap();
            for other in ["builds", "destiny", "paths", "fourth", "starts"] {
                annie.remove(other);
            }
            annie.insert(field.into(), list);
            let (back, warnings) = StylePack::from_json(&v.to_string()).unwrap();
            assert_eq!(warnings, vec![format!("champion 1: {line}")], "{field}");
            let a = &back.champions[&1];
            let kept = [a.builds.len(), a.destiny.len(), a.paths.len(), a.fourth.len(), a.starts.len()];
            assert_eq!(kept.iter().sum::<usize>(), 1, "{field}: the good entry stays");
        }
    }

    #[test]
    fn a_newer_list_with_an_entry_this_augur_cant_read_is_still_taken() {
        // A later list's new shape for one entry costs that entry and a line, never the list.
        let mut v: Value = serde_json::from_str(&sample_styles(5).to_json()).unwrap();
        v["champions"]["1"]["paths"] = serde_json::json!([{"a later": "shape"}]);
        let net = FakeFetch::new().with("GH/styles.json", &v.to_string());
        let newer = find_newer(&net, "GH", &sample_styles(4)).unwrap().expect("a newer list");
        let line = "champion 1: 1 item path(s) dropped (unreadable)";
        assert_eq!((newer.list.version, newer.warnings), (5, vec![line.to_string()]));
        // And cached, at the next start.
        let dir = temp_dir("styles-unreadable-entry");
        std::fs::write(dir.join(STYLES_FILE), v.to_string()).unwrap();
        let (pack, note, warnings) = load_noted(&dir, &sample_styles(4));
        assert_eq!((pack.version, note, warnings), (5, None, vec![line.to_string()]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_style_s_warning_comes_before_the_lines_on_what_a_champion_lost() {
        // A champion that doesn't read, 25 each with a core item the list doesn't name, and a style that
        // doesn't read: the champion's line, then the style's, stay among the kept twenty, where a refusal
        // quotes them.
        let mut v: Value = serde_json::from_str(&sample_styles(5).to_json()).unwrap();
        let mut annie = v["champions"]["1"].clone();
        annie["core_items"] = serde_json::json!([9999]);
        let champions = v["champions"].as_object_mut().unwrap();
        for id in 100..125 {
            champions.insert(id.to_string(), annie.clone());
        }
        champions.insert("200".into(), "not a champion".into());
        v["styles"][1] = "not a style".into();
        let (_, warnings) = StylePack::from_json(&v.to_string()).unwrap();
        let dropped = |w: &str, start: &str| w.starts_with(start) && w.ends_with(", dropped");
        assert!(dropped(&warnings[0], "champion 200: "), "{warnings:?}");
        assert!(dropped(&warnings[1], "style #2: "), "{warnings:?}");
        assert_eq!(warnings[2], "champion 100: 1 core item(s) aren't in the item list");
        assert_eq!(warnings.last().map(String::as_str), Some("7 more warnings"));
    }

    #[test]
    fn a_champion_written_as_a_row_still_says_what_it_loses() {
        // serde reads a champion written as an array, field by field: its lists have no names to count
        // by, so at least what was read was written, and the lines from before counts stay.
        let mut v: Value = serde_json::from_str(&with_destiny().to_json()).unwrap();
        let annie = v["champions"]["1"].as_object().unwrap().clone();
        let mut row: Vec<Value> = ["roles", "damage", "core_items", "cooldowns", "builds", "wod"]
            .iter()
            .map(|k| annie.get(*k).cloned().unwrap_or(serde_json::json!([])))
            .collect();
        row.push(serde_json::json!([[4646, 5293, true, false], [4629, null, false, false]]));
        v["champions"]["1"] = Value::Array(row);
        let (pack, warnings) = StylePack::from_json(&v.to_string()).unwrap();
        assert_eq!(pack.champions[&1].destiny.len(), 1, "the flagless one goes");
        let line = format!(
            "champion 1: 1 Destiny item(s) dropped (unreadable, unnamed, flagless, repeated or past {MAX_DESTINY}), \
             0 rate(s) past 100 % cleared"
        );
        assert_eq!(warnings, vec![line]);
    }

    /// `with_builds` plus Weapon of Destiny items for Annie, and starting items on her AP build:
    /// two potions and a Doran's Blade.
    fn with_wod_and_starters() -> StylePack {
        let mut pack = with_builds();
        let annie = pack.champions.get_mut(&1).unwrap();
        annie.wod = vec![4646, 3118];
        annie.builds[0].starters = vec![2003, 2003, 1055];
        pack
    }

    fn with_destiny() -> StylePack {
        let mut pack = with_wod_and_starters(); // Annie: wod [4646, 3118]
        pack.items.insert(4646, "Stormsurge".into());
        pack.champions.get_mut(&1).unwrap().destiny = vec![
            DestinyItem { id: 4646, rate: Some(5293), built: true, best: false },
            DestinyItem { id: 3118, rate: None, built: false, best: true },
        ];
        pack
    }

    #[test]
    fn destiny_s_items_round_trip_as_short_rows_and_a_list_without_them_has_none() {
        let pack = with_destiny();
        let json = pack.to_json();
        let v: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            v["champions"]["1"]["destiny"],
            serde_json::json!([[4646, 5293, true, false], [3118, null, false, true]])
        );
        let (back, warnings) = StylePack::from_json(&json).unwrap();
        assert_eq!(
            (back.champions[&1].destiny.clone(), warnings),
            (pack.champions[&1].destiny.clone(), vec![])
        );
        let (old, _) = StylePack::from_json(&with_wod_and_starters().to_json()).unwrap();
        assert!(old.champions.values().all(|c| c.destiny.is_empty()), "a list from before has none");
        assert!(!with_wod_and_starters().to_json().contains("\"destiny\""), "an empty field isn't written");
    }

    #[test]
    fn an_augur_from_before_destiny_reads_a_list_with_it() {
        // Today's champion shape without `destiny`: serde skips the field it doesn't name.
        #[derive(Deserialize)]
        struct OldList {
            champions: BTreeMap<i64, OldChampion>,
        }
        #[derive(Deserialize)]
        struct OldChampion {
            #[serde(default)]
            wod: Vec<i64>,
        }
        let old: OldList = serde_json::from_str(&with_destiny().to_json()).unwrap();
        assert_eq!(old.champions[&1].wod, vec![4646, 3118]);
    }

    #[test]
    fn a_destiny_entry_that_doesnt_read_isnt_named_or_says_nothing_goes_and_two_at_most_stay() {
        let mut v: Value = serde_json::from_str(&with_destiny().to_json()).unwrap();
        let list = v["champions"]["1"]["destiny"].as_array_mut().unwrap();
        // Every bad entry sits between the two good ones, so `truncate` alone can't pass the test.
        *list = vec![
            serde_json::json!([4646, 5293, true, false]),
            serde_json::json!(["x", null, true, false]),
            serde_json::json!([9999, null, false, true]),
            serde_json::json!([4629, null, false, false]),
            serde_json::json!([4646, null, false, true]),
            serde_json::json!([3118, 10_001, false, true]),
            serde_json::json!([3161, null, false, true]),
        ];
        let (pack, warnings) = StylePack::from_json(&v.to_string()).unwrap();
        let d = &pack.champions[&1].destiny;
        assert_eq!(
            d.iter().map(|e| e.id).collect::<Vec<_>>(),
            vec![4646, 3118],
            "bad, unnamed, flagless, repeat, third"
        );
        assert_eq!(d[1].rate, None, "a rate past 100 % is no rate");
        assert_eq!(
            warnings,
            vec![format!(
                "champion 1: 5 Destiny item(s) dropped (unreadable, unnamed, flagless, repeated or past \
                 {MAX_DESTINY}), 1 rate(s) past 100 % cleared"
            )]
        );
    }

    #[test]
    fn wod_and_starting_items_round_trip_and_a_list_without_them_names_none() {
        let pack = with_wod_and_starters();
        let json = pack.to_json();
        let (back, warnings) = StylePack::from_json(&json).unwrap();
        assert_eq!(back, pack);
        assert!(warnings.is_empty(), "{warnings:?}");
        let annie = &back.champions[&1];
        assert_eq!(annie.wod, vec![4646, 3118]);
        assert_eq!(annie.builds[0].starters, vec![2003, 2003, 1055], "a repeated item stays twice");
        assert!(annie.builds[1].starters.is_empty());
        let plain = with_builds().to_json();
        for field in ["wod", "starters"] {
            assert!(!plain.contains(&format!("\"{field}\"")), "{field} isn't written when empty");
        }
        let (old, _) = StylePack::from_json(&plain).unwrap();
        assert!(old.champions.values().all(|c| c.wod.is_empty()), "a list from before has none");
        assert!(old.champions.values().flat_map(|c| &c.builds).all(|b| b.starters.is_empty()));
    }

    /// `with_wod_and_starters` plus Annie's two starting sets: the most played (her build's
    /// starters) and a better-winning one, Long Sword and Guardian's Blade.
    fn with_starts() -> StylePack {
        let mut pack = with_wod_and_starters();
        pack.items.extend([(1036, "Long Sword".to_string()), (3177, "Guardian's Blade".to_string())]);
        pack.items.extend([(2003, "Health Potion".to_string()), (1055, "Doran's Blade".to_string())]);
        pack.champions.get_mut(&1).unwrap().starts = vec![
            StartSet { items: vec![2003, 2003, 1055], lift: 4 },
            StartSet { items: vec![1036, 3177], lift: 28 },
        ];
        pack
    }

    #[test]
    fn starting_sets_round_trip_as_items_and_lift_and_a_list_without_them_has_none() {
        let pack = with_starts();
        let json = pack.to_json();
        assert!(json.contains("\"starts\": ["), "{json}");
        let v: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["champions"]["1"]["starts"][1], serde_json::json!({"items": [1036, 3177], "lift": 28}));
        let (back, warnings) = StylePack::from_json(&json).unwrap();
        assert_eq!((back, warnings), (pack, vec![]));
        let plain = with_wod_and_starters().to_json();
        assert!(!plain.contains("\"starts\""), "not written when empty");
        let (old, _) = StylePack::from_json(&plain).unwrap();
        assert!(old.champions.values().all(|c| c.starts.is_empty()), "a list from before has none");
    }

    #[test]
    fn a_set_with_an_unnamed_item_a_repeat_or_a_third_is_dropped_and_a_broken_one_skipped() {
        let mut pack = with_starts();
        let annie = pack.champions.get_mut(&1).unwrap();
        annie.starts.insert(0, StartSet { items: vec![1036, 9999], lift: 50 });
        annie.starts.push(StartSet { items: vec![3177, 1036], lift: 28 });
        annie.starts.push(StartSet { items: vec![1055], lift: 1 });
        let mut v: Value = serde_json::from_str(&pack.to_json()).unwrap();
        v["champions"]["1"]["starts"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"items": [1055], "lift": 99999}));
        let (back, warnings) = StylePack::from_json(&v.to_string()).unwrap();
        assert_eq!(
            back.champions[&1].starts,
            vec![
                StartSet { items: vec![2003, 2003, 1055], lift: 4 },
                StartSet { items: vec![1036, 3177], lift: 28 }
            ],
            "9999 has no name; [3177, 1036] repeats [1036, 3177]; a third is past MAX_STARTS; 99999 is out of range"
        );
        assert_eq!(
            warnings,
            vec![format!(
                "champion 1: 4 starting set(s) dropped (unreadable, an unnamed item, a repeat, or past {MAX_STARTS})"
            )]
        );
    }

    #[test]
    fn an_augur_from_before_starts_reads_a_list_with_them() {
        // Augur 0.6.6's champion shape, cut to the fields this checks. Serde skips the field it doesn't name.
        #[derive(Deserialize)]
        struct OldList {
            champions: BTreeMap<i64, OldChampion>,
        }
        #[derive(Deserialize)]
        struct OldChampion {
            #[serde(default)]
            builds: Vec<BuildOption>,
            #[serde(default)]
            paths: Vec<ItemPath>,
        }
        let json = with_starts().to_json();
        let old: OldList = serde_json::from_str(&json).unwrap();
        assert_eq!(old.champions[&1].builds[0].starters, vec![2003, 2003, 1055]);
        assert!(old.champions[&1].paths.is_empty());
    }

    #[test]
    fn fun_and_why_round_trip_and_a_list_without_them_names_none() {
        let mut pack = sample_styles(1);
        pack.styles[1].fun = true;
        pack.styles[1].why = "Each dash resets the waltz.".into();
        let json = pack.to_json();
        let (back, warnings) = StylePack::from_json(&json).unwrap();
        assert_eq!(back, pack);
        assert!(warnings.is_empty(), "{warnings:?}");
        let v: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["styles"][1]["fun"], serde_json::json!(true));
        assert_eq!(v["styles"][1]["why"], serde_json::json!("Each dash resets the waltz."));
        let plain = sample_styles(1).to_json();
        for field in ["fun", "why"] {
            assert!(!plain.contains(&format!("\"{field}\"")), "{field} isn't written when unset");
        }
        let (old, _) = StylePack::from_json(&plain).unwrap();
        assert!(old.styles.iter().all(|s| !s.fun && s.why.is_empty()), "a list from before has none");
    }

    #[test]
    fn an_augur_from_before_wod_and_starters_reads_a_list_with_them() {
        // The champion and build shapes of Augur 0.5.0. Serde skips the fields they don't name.
        #[derive(Deserialize)]
        struct OldList {
            champions: BTreeMap<i64, OldChampion>,
        }
        #[derive(Deserialize)]
        struct OldChampion {
            #[serde(default)]
            roles: Vec<String>,
            damage: Damage,
            #[serde(default)]
            core_items: Vec<i64>,
            #[serde(default)]
            cooldowns: Cooldowns,
            #[serde(default)]
            builds: Vec<OldBuild>,
        }
        #[derive(Deserialize)]
        struct OldBuild {
            family: Family,
            #[serde(default)]
            items: Vec<i64>,
            #[serde(default)]
            next: Vec<i64>,
            #[serde(default)]
            sets: Vec<Vec<i64>>,
            #[serde(default)]
            cards: Vec<i64>,
        }
        let json = with_wod_and_starters().to_json();
        assert!(json.contains("\"wod\": [") && json.contains("\"starters\": ["), "{json}");
        let old: OldList = serde_json::from_str(&json).unwrap();
        let annie = &old.champions[&1];
        assert_eq!(
            (&annie.roles, annie.damage, &annie.core_items),
            (&vec!["mage".to_string()], Damage::Ap, &vec![3118])
        );
        assert_eq!(annie.cooldowns.w, vec![14.0, 13.0, 12.0, 11.0, 10.0]);
        let ap = &annie.builds[0];
        assert_eq!(
            (ap.family, &ap.items, &ap.sets[1], &ap.cards),
            (Family::Ap, &vec![3118, 4629], &vec![3118, 9999], &vec![1001])
        );
        assert!(ap.next.is_empty());
        assert_eq!(annie.builds.len(), 2);
    }

    /// `with_builds` plus two measured paths and two 4th items for Annie.
    fn with_paths() -> StylePack {
        let mut pack = with_builds();
        let annie = pack.champions.get_mut(&1).unwrap();
        annie.paths = vec![
            ItemPath { items: [3118, 4629, 3161], lift: 34 },
            ItemPath { items: [4629, 3118, 3161], lift: -14 },
        ];
        annie.fourth = vec![FourthItem { id: 3161, lift: 22 }, FourthItem { id: 4629, lift: 0 }];
        pack
    }

    #[test]
    fn paths_and_fourth_items_round_trip_as_number_arrays_and_a_list_without_them_names_none() {
        let pack = with_paths();
        let json = pack.to_json();
        let (back, warnings) = StylePack::from_json(&json).unwrap();
        assert_eq!(back, pack);
        assert!(warnings.is_empty(), "{warnings:?}");
        let v: Value = serde_json::from_str(&json).unwrap();
        let annie = &v["champions"]["1"];
        assert_eq!(annie["paths"], serde_json::json!([[3118, 4629, 3161, 34], [4629, 3118, 3161, -14]]));
        assert_eq!(annie["fourth"], serde_json::json!([[3161, 22], [4629, 0]]));
        let plain = with_builds().to_json();
        for field in ["paths", "fourth"] {
            assert!(!plain.contains(&format!("\"{field}\"")), "{field} isn't written when empty");
        }
        let (old, _) = StylePack::from_json(&plain).unwrap();
        assert!(old.champions.values().all(|c| c.paths.is_empty() && c.fourth.is_empty()), "none before");
    }

    #[test]
    fn a_malformed_path_or_fourth_item_is_dropped_and_the_rest_are_kept() {
        let mut v: Value = serde_json::from_str(&with_paths().to_json()).unwrap();
        let annie = &mut v["champions"]["1"];
        annie["paths"] = serde_json::json!([
            [3118, 4629, 3161, 34],
            [3118, 4629, 34],
            [3118, 4629, 3161, 40000],
            "3118",
            {"items": [3118, 4629, 3161], "lift": 5}
        ]);
        annie["fourth"] = serde_json::json!([[3161, 22], [3161], [4629, -40000], [4629, 7]]);
        let (pack, warnings) = StylePack::from_json(&v.to_string()).unwrap();
        assert_eq!(
            warnings,
            vec![
                "champion 1: 4 item path(s) dropped (unreadable)",
                "champion 1: 2 4th item(s) dropped (unreadable)"
            ]
        );
        let annie = &pack.champions[&1];
        assert_eq!(annie.paths, vec![ItemPath { items: [3118, 4629, 3161], lift: 34 }]);
        assert_eq!(annie.fourth, vec![FourthItem { id: 3161, lift: 22 }, FourthItem { id: 4629, lift: 7 }]);
        assert_eq!(annie.builds.len(), 2, "the rest of the champion stays");
    }

    #[test]
    fn an_augur_from_before_item_paths_reads_a_list_with_them() {
        // The list and champion shapes of Augur 0.5.2. Serde skips the fields they don't name.
        #[derive(Deserialize)]
        struct OldList {
            version: u64,
            champions: BTreeMap<i64, OldChampion>,
        }
        #[derive(Deserialize)]
        struct OldChampion {
            #[serde(default)]
            core_items: Vec<i64>,
            #[serde(default)]
            builds: Vec<BuildOption>,
            #[serde(default)]
            wod: Vec<i64>,
        }
        let mut pack = with_paths();
        pack.champions.get_mut(&1).unwrap().wod = vec![4629];
        let json = pack.to_json();
        assert!(json.contains("\"paths\": [") && json.contains("\"fourth\": ["), "{json}");
        let old: OldList = serde_json::from_str(&json).unwrap();
        let annie = &old.champions[&1];
        assert_eq!((old.version, &annie.core_items, &annie.wod), (1, &vec![3118], &vec![4629]));
        assert_eq!(annie.builds, with_builds().champions[&1].builds);
    }

    /// `list` as JSON, padded with spaces to exactly `len` bytes: still a valid list.
    fn padded(list: &StylePack, len: usize) -> String {
        let json = list.to_json();
        let pad = len.checked_sub(json.len()).expect("the list fits");
        json + &" ".repeat(pad)
    }

    #[test]
    fn a_list_of_exactly_the_size_cap_loads_and_one_byte_more_is_refused() {
        assert_eq!(MAX_STYLES_BYTES, MAX_ICONS_BYTES, "a list may grow as large as its icons");
        let current = sample_styles(4);
        for (len, loads) in [(MAX_STYLES_BYTES, true), (MAX_STYLES_BYTES + 1, false)] {
            let body = padded(&sample_styles(5), len);
            assert_eq!(body.len(), len);
            let net = FakeFetch::new().with("GH/styles.json", &body);
            match find_newer(&net, "GH", &current) {
                Ok(Some(newer)) => assert!(loads && newer.list.version == 5, "{len} bytes downloaded"),
                Err(e) => assert!(!loads && e.contains("cap"), "{len} bytes downloaded: {e}"),
                Ok(None) => panic!("{len} bytes downloaded: not taken as newer"),
            }
            let dir = temp_dir(&format!("styles-cap-{len}"));
            std::fs::write(dir.join(STYLES_FILE), &body).unwrap();
            let (pack, note, _) = load_noted(&dir, &current);
            if loads {
                assert_eq!((pack.version, note), (5, None), "{len} bytes cached");
            } else {
                assert_eq!(pack, current, "{len} bytes cached");
                assert!(note.is_some_and(|n| n.contains("cap")), "{len} bytes cached");
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn weapon_of_destiny_is_the_augment_the_shipped_pack_names_so() {
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        assert_eq!(pack.augment(WEAPON_OF_DESTINY).map(|a| a.name.as_str()), Some("Weapon of Destiny"));
    }

    #[test]
    fn an_augur_from_before_builds_reads_a_list_with_them() {
        // The list and champion shapes of Augur 0.4.0. Serde skips the fields they don't name.
        #[derive(Deserialize)]
        struct OldList {
            version: u64,
            champions: BTreeMap<i64, OldChampion>,
            #[serde(default)]
            items: BTreeMap<i64, String>,
        }
        #[derive(Deserialize)]
        struct OldChampion {
            #[serde(default)]
            roles: Vec<String>,
            damage: Damage,
            #[serde(default)]
            core_items: Vec<i64>,
            #[serde(default)]
            cooldowns: Cooldowns,
        }
        let old: OldList = serde_json::from_str(&with_builds().to_json()).unwrap();
        let annie = &old.champions[&1];
        assert_eq!((old.version, old.items.len()), (1, 3));
        assert_eq!(
            (&annie.roles, annie.damage, &annie.core_items),
            (&vec!["mage".to_string()], Damage::Ap, &vec![3118])
        );
        assert_eq!(annie.cooldowns.w, vec![14.0, 13.0, 12.0, 11.0, 10.0]);
    }

    #[test]
    fn a_style_suits_the_champions_it_names_or_shares_a_role_with() {
        let styles = sample_styles(1);
        let (missile, waltz) = (&styles.styles[0], &styles.styles[1]);
        let mage = ["mage".to_string()];
        assert!(missile.suits(1, &mage) && !missile.suits(62, &["fighter".to_string()]));
        assert!(waltz.suits(62, &[]) && !waltz.suits(1, &mage));
        let mut skipped = missile.clone();
        skipped.skip = vec![1];
        assert!(!skipped.suits(1, &mage));
    }

    #[test]
    fn a_target_at_the_cap_whose_spells_fail_is_dropped_before_its_hold_is_checked() {
        // One target with as many spell names as the list's size cap allows, none a slot, and a
        // hold naming each: checking the hold against the spells takes seconds.
        let mut s = sample_styles(1);
        let names: Vec<String> = (0..43_000).map(|i| format!("S{i}")).collect();
        let ranks = names.iter().map(|n| (n.clone(), 1)).collect();
        let style = &mut s.styles[0];
        let champion = *style.targets.keys().next().unwrap();
        style.targets.insert(
            champion,
            Target { spells: names, value: 135.0, hold: Some(Hold { ranks, value: 10.0 }) },
        );
        let json = s.to_json();
        assert!(json.len() <= MAX_STYLES_BYTES, "{} bytes", json.len());
        // The check alone is timed: parsing a list this size takes a few hundred ms in a debug build,
        // and the list comes back so that freeing it isn't timed either.
        let checked = crate::testkit::within(std::time::Duration::from_secs(1), move || {
            let r = check(&s.styles[0], &s);
            (r, s)
        });
        assert_eq!(checked.map(|(r, _)| r), Some(Err(format!("bad target for champion {champion}"))));
    }
}
