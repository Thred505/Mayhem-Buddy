//! The play-style build: our hand-written `data/styles.edits.json` plus game data becomes
//! `data/styles.json`. Every name is resolved to an id here, and every goal is worked out per
//! champion, so Augur only looks things up during a game.

use crate::aramkit::Family;
use crate::arammeta::MIN_BEST_PICK;
use crate::builds::{ChampionBuilds, same_items};
use crate::card_text;
use crate::chains::Auto;
use crate::champdata::ROLES;
use crate::items::{self, Items};
use crate::layout;
use crate::starts::Starts;
use augur_core::goals::{HOLD_MIN, best_ranks, loop_target};
use augur_core::pack::{DataPack, Tier};
use augur_core::styles::{
    BuildOption, ChampionData, Cooldowns, Damage, DestinyItem, FourthItem, Goal, Hold, ItemPath, Kind,
    SCHEMA, SLOTS, Source, StartSet, Style, StyleItems, StylePack, Target,
};
use regex::Regex;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::LazyLock;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edits {
    /// Champion name -> why its kit breaks the cooldown math ("transforms", "resets cooldowns").
    /// These get no loop target unless an override names their spells.
    #[serde(default)]
    pub odd_kits: BTreeMap<String, String>,
    /// Stat -> augment name -> the data value holding what the augment adds,
    /// e.g. "haste" -> "Recursion" -> "AbilityHaste".
    #[serde(default)]
    pub grants: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    pub styles: Vec<EditStyle>,
    /// Ids of auto entries to leave out of the list.
    #[serde(default)]
    pub skip_auto: Vec<String>,
    /// Champion name -> augment name -> a hand-written card reason (`card_reasons::hand`). It
    /// replaces the computed line; "" removes it.
    #[serde(default)]
    pub reasons: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditStyle {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub champions: Vec<String>,
    pub core: Vec<String>,
    #[serde(default)]
    pub support: Vec<String>,
    #[serde(default = "default_full")]
    pub full: u32,
    pub play: String,
    #[serde(default)]
    pub items: EditItems,
    #[serde(default)]
    pub goal: Option<EditGoal>,
    /// Champion name -> changes for that champion.
    #[serde(default)]
    pub overrides: BTreeMap<String, Override>,
    /// A unique play style (✦), copied to the list.
    #[serde(default)]
    pub fun: bool,
    /// One line on why the cards work together, copied to the list (`check_words`).
    #[serde(default)]
    pub why: String,
}

fn default_full() -> u32 {
    3
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditItems {
    #[serde(default)]
    pub ap: Vec<String>,
    #[serde(default)]
    pub ad: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum EditGoal {
    /// `refund` defaults to the first core augment's `RefundPercent` data value.
    SpellLoop {
        loop_s: f64,
        #[serde(default)]
        refund: Option<f64>,
    },
    Stat {
        stat: String,
        target: f64,
    },
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Override {
    #[serde(default)]
    pub skip: bool,
    /// The two loop spells, e.g. ["W", "E"], instead of the pair the build picks (`loop_spells`; the
    /// two fastest beside a hand-set `target`).
    #[serde(default)]
    pub spells: Option<Vec<String>>,
    /// Items instead of the style's AP/AD list.
    #[serde(default)]
    pub items: Option<Vec<String>>,
    /// A hand-set target instead of the math.
    #[serde(default)]
    pub target: Option<f64>,
    /// With `target` and `spells` on a loop: lower ranks and the haste they need, from a source
    /// (Ashe's ammo E has no cooldown for the maths). It must save `HOLD_MIN` or more, the least
    /// Augur shows.
    #[serde(default)]
    pub hold: Option<EditHold>,
}

/// A hand-set hold beside a hand-set loop `target`: the spells held below their top rank and the
/// haste the loop needs then.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditHold {
    pub ranks: BTreeMap<String, u32>,
    pub value: f64,
}

pub fn load_edits(json: &str) -> Result<Edits, String> {
    serde_json::from_str(json).map_err(|e| format!("styles.edits.json: {e}"))
}

/// Everything the build reads besides the edits.
pub struct GameData<'a> {
    pub pack: &'a DataPack,
    /// Data Dragon's patch, e.g. "16.23".
    pub patch: &'a str,
    pub roles: &'a BTreeMap<i64, Vec<String>>,
    pub cooldowns: &'a BTreeMap<i64, Cooldowns>,
    /// Augment id -> data values (`kiwi::augment_values`).
    pub values: &'a HashMap<i64, BTreeMap<String, f64>>,
    /// Augment id -> tooltip text as kiwi has it (`kiwi::augment_texts`), for the card-text guard.
    pub texts: &'a HashMap<i64, String>,
    /// What a person confirmed each hand style's cards said (`card_text`).
    pub card_text: &'a card_text::Record,
    pub items: &'a Items,
    /// Summoner spell id -> name, carried into the list as it is.
    pub spells: &'a BTreeMap<i64, String>,
    pub core_builds: &'a BTreeMap<i64, Vec<i64>>,
    /// Champion id -> its Weapon of Destiny items, most played first (`wod::read`).
    pub wod: &'a BTreeMap<i64, Vec<crate::wod::Row>>,
    /// AramMeta's Weapon of Destiny picks (arammeta::picks_for); empty without them.
    pub best: &'a crate::arammeta::Picks,
    /// Champion id -> the family of its most-played ARAMKit build (`aramkit::Digest::main_build`).
    pub main_build: &'a BTreeMap<i64, Family>,
    /// Champion id -> its ARAMKit builds (`aramkit::Digest::builds`).
    pub builds: &'a BTreeMap<i64, ChampionBuilds>,
    /// Champion id -> its ARAMKit item paths and 4th items (`aramkit::Digest::paths`, `fourth`).
    pub paths: &'a BTreeMap<i64, Vec<ItemPath>>,
    pub fourth: &'a BTreeMap<i64, Vec<FourthItem>>,
    /// Champion id -> AramHex's paths, for a champion without ARAMKit ones (`paths::aramhex_paths`).
    pub fallback_paths: &'a BTreeMap<i64, Vec<ItemPath>>,
    /// Champion id -> its starting sets (`aramkit::Digest::starts`).
    pub starts: &'a BTreeMap<i64, Starts>,
    /// Champion id -> the cards that lean to each of its builds, in the builds' order (`leans::cards`).
    pub cards: &'a BTreeMap<i64, Vec<Vec<i64>>>,
    /// Chains made from published data (`chains::build`), and their traps.
    pub auto: &'a Auto,
}

pub struct Built {
    pub styles: StylePack,
    /// What goes into `data/styles.json` (`file_text`).
    pub json: String,
    /// "style: Champion (why)" for every champion a loop suits but got no target. An override
    /// with `spells` or `target` fixes one.
    pub review: Vec<String>,
    /// Hand edits that no longer match an auto entry, for the build log.
    pub log: Vec<String>,
    /// `never_offered`'s lines, for the build log: each champion a hand style names that is never
    /// offered one of its cards, and each generic style's count.
    pub offered: Vec<String>,
    /// Hand styles shipped without their tip and why (`card_text::held`): a card was never
    /// confirmed for the style, reads differently now, has no text, or is no longer a member.
    pub held: Vec<card_text::Held>,
    /// The champions whose paths are AramHex's: no ARAMKit path of theirs is still sold.
    pub fallback: BTreeSet<i64>,
    /// One line for the build log: how many champions Destiny shows items for, where each rate came
    /// from, and which AramMeta picks were left out.
    pub destiny_line: String,
}

/// What Destiny's choice did across the champions, for `Built::destiny_line`.
#[derive(Default)]
struct DestinyTally {
    champions: usize,
    /// Champions where AramMeta's pick shows.
    best: usize,
    /// Of those, where it is AramHex's item too.
    same: usize,
    thin: usize,
    unsold: usize,
    /// Items shown with AramHex's rate, and with none.
    hex_rates: usize,
    no_rates: usize,
}

/// Build the list: the hand entries, then the auto entries a hand entry doesn't replace (same
/// id) and `skip_auto` doesn't drop. `previous` is the current `styles.json`: the version stays
/// when nothing changed and goes up by one when anything did. `None` starts at version 1; a `previous` that
/// doesn't parse is an error, so a damaged file can't silently reset the version. A hand style
/// whose cards don't read as confirmed (`card_text`) ships with its card names as `play` and no
/// `why`.
pub fn build(edits: &Edits, game: &GameData, previous: Option<&str>) -> Result<Built, String> {
    let pack = game.pack;
    let mut champions = BTreeMap::new();
    let mut fallback = BTreeSet::new();
    let mut tally = DestinyTally::default();
    for c in &pack.champions {
        let roles = game.roles.get(&c.id).cloned().unwrap_or_default();
        let core_items: Vec<i64> = game
            .core_builds
            .get(&c.id)
            .into_iter()
            .flatten()
            .copied()
            .filter(|id| game.items.by_id.contains_key(id))
            .collect();
        // AP or AD from the champion's most-played build; a tank or mixed build says nothing, so
        // the core build's items (then the role) decide.
        let damage = match game.main_build.get(&c.id) {
            Some(Family::Ap) => Damage::Ap,
            Some(Family::Ad) => Damage::Ad,
            _ => items::damage(&core_items, game.items, &roles),
        };
        let cooldowns = game.cooldowns.get(&c.id).cloned().unwrap_or_default();
        let builds = options(game.builds.get(&c.id), game.cards.get(&c.id), game.items);
        // Only finished items the Abyss sells: each one shown has a name, an icon and its gold.
        let wod: Vec<i64> = game
            .wod
            .get(&c.id)
            .into_iter()
            .flatten()
            .map(|r| r.item)
            .filter(|id| game.items.finished(*id))
            .take(crate::wod::MAX_WOD)
            .collect();
        // Destiny's items to show: AramHex's most built first, then AramMeta's pick when it's another item
        // that clears the share floor and is a finished item the Abyss sells. Each rate is AramHex's when
        // one of its rows has a rate for the item; none otherwise (AramMeta's pick then shows without one).
        let rows = game.wod.get(&c.id).map(Vec::as_slice).unwrap_or(&[]);
        let hex =
            |id: i64| rows.iter().find(|r| r.item == id).and_then(|r| crate::wod::rate_bp(r.wins?, r.games));
        let mut destiny: Vec<DestinyItem> = wod
            .first()
            .map(|&id| DestinyItem { id, rate: hex(id), built: true, best: false })
            .into_iter()
            .collect();
        match game.best.by_champion.get(&c.id) {
            Some(p) if p.pick < MIN_BEST_PICK => tally.thin += 1,
            Some(p) if !game.items.finished(p.item) => tally.unsold += 1,
            Some(p) => {
                tally.best += 1;
                match destiny.first_mut() {
                    Some(first) if first.id == p.item => {
                        first.best = true;
                        tally.same += 1;
                    }
                    _ => {
                        destiny.push(DestinyItem { id: p.item, rate: hex(p.item), built: false, best: true })
                    }
                }
            }
            None => {}
        }
        tally.champions += usize::from(!destiny.is_empty());
        for e in &destiny {
            if e.rate.is_some() {
                tally.hex_rates += 1;
            } else {
                tally.no_rates += 1;
            }
        }
        // A digest can be older than this patch's items: a path stays only while all three of
        // its items are still finished items the Abyss sells.
        let sold = |p: &&ItemPath| p.items.iter().all(|id| game.items.finished(*id));
        let mut paths: Vec<ItemPath> =
            game.paths.get(&c.id).into_iter().flatten().filter(sold).copied().collect();
        if paths.is_empty() {
            paths = game.fallback_paths.get(&c.id).into_iter().flatten().filter(sold).copied().collect();
            if !paths.is_empty() {
                fallback.insert(c.id);
            }
        }
        let fourth: Vec<FourthItem> = game
            .fourth
            .get(&c.id)
            .into_iter()
            .flatten()
            .filter(|f| game.items.finished(f.id))
            .copied()
            .collect();
        // The starts follow the first item path the digest had: kept while the list's first path is
        // still that one; each set shows whole or not at all.
        let first_path = game.paths.get(&c.id).and_then(|p| p.first());
        let starts: Vec<StartSet> = match game.starts.get(&c.id) {
            Some(s) if !s.on_path || paths.first() == first_path => (s.sets.iter())
                .filter(|set| set.items.iter().all(|id| game.items.by_id.contains_key(id)))
                .cloned()
                .collect(),
            _ => Vec::new(),
        };
        champions.insert(
            c.id,
            ChampionData {
                roles,
                damage,
                core_items,
                cooldowns,
                builds,
                wod,
                destiny,
                paths,
                fourth,
                starts,
            },
        );
    }

    let mut grants: BTreeMap<i64, BTreeMap<String, f64>> = BTreeMap::new();
    for (stat, by_augment) in &edits.grants {
        for (name, key) in by_augment {
            let id = augment_id(pack, name).map_err(|e| format!("grants: {e}"))?;
            let value = game
                .values
                .get(&id)
                .and_then(|v| v.get(key))
                .ok_or_else(|| format!("grants: {name} has no data value {key}"))?;
            grants.entry(id).or_default().insert(stat.clone(), *value);
        }
    }

    let mut odd = BTreeMap::new();
    for (name, why) in &edits.odd_kits {
        odd.insert(champion_id(pack, name).map_err(|e| format!("odd_kits: {e}"))?, why.clone());
    }

    let mut styles = Vec::new();
    let mut review = Vec::new();
    let mut offered = Vec::new();
    let mut seen = BTreeSet::new();
    for e in &edits.styles {
        if !seen.insert(e.id.clone()) {
            return Err(format!("style {}: the id is used twice", e.id));
        }
        let style = build_style(e, game, &champions, &odd, &mut review)
            .map_err(|err| format!("style {}: {err}", e.id))?;
        offered
            .extend(never_offered(&style, pack, &champions).map_err(|err| format!("style {}: {err}", e.id))?);
        styles.push(style);
    }

    // The card-text guard: a hand style whose cards don't read as a person confirmed ships its card
    // names in place of its tip, and no why. It never fails the build. Only hand entries are in
    // `styles` here; the auto entries come below.
    let mut held = Vec::new();
    for s in &mut styles {
        let members: Vec<i64> = s.core.iter().chain(&s.support).copied().collect();
        if let Some(h) = card_text::held(&s.id, &members, game.card_text, game.texts, pack) {
            s.play = card_text::member_line(&s.core, &s.support, pack);
            s.why.clear();
            held.push(h);
        }
    }

    let mut log = Vec::new();
    let is_auto = |id: &str| game.auto.styles.iter().any(|a| a.id == id);
    for id in edits.skip_auto.iter().filter(|id| !is_auto(id)) {
        log.push(format!("skip_auto: no auto entry is called {id} any more"));
    }
    for e in edits.styles.iter().filter(|e| e.id.starts_with("auto-") && !is_auto(&e.id)) {
        log.push(format!("hand entry {}: no auto entry has this id any more; check it still applies", e.id));
    }
    // An id names a chain by its first two members, which can change as sources change: a hand fix
    // should still share at least two augments with the entry it replaces.
    for h in styles.iter().filter(|h| h.id.starts_with("auto-")) {
        if let Some(a) = game.auto.styles.iter().find(|a| a.id == h.id) {
            let shared = h.core.iter().chain(&h.support).filter(|m| a.core.contains(m)).count();
            if shared < 2 {
                log.push(format!(
                    "hand entry {}: shares {shared} augment(s) with the auto entry it replaces; check it still applies",
                    h.id
                ));
            }
        }
    }
    let hand: BTreeSet<String> = styles.iter().map(|s| s.id.clone()).collect();
    styles.extend(
        game.auto
            .styles
            .iter()
            .filter(|a| !hand.contains(&a.id) && !edits.skip_auto.contains(&a.id))
            .cloned(),
    );

    let (item_gold, parts) = gold_and_parts(&champions, game.items);
    let used: BTreeSet<i64> = styles
        .iter()
        .flat_map(|s| s.items.ap.iter().chain(&s.items.ad).chain(s.champion_items.values().flatten()))
        .chain(champions.values().flat_map(|c| &c.core_items))
        .chain(champions.values().flat_map(|c| &c.builds).flat_map(build_items))
        .chain(champions.values().flat_map(|c| &c.builds).flat_map(|b| &b.starters))
        .chain(champions.values().flat_map(|c| &c.wod))
        .chain(champions.values().flat_map(|c| &c.destiny).map(|d| &d.id))
        .chain(champions.values().flat_map(|c| &c.paths).flat_map(|p| &p.items))
        .chain(champions.values().flat_map(|c| &c.fourth).map(|f| &f.id))
        .chain(champions.values().flat_map(|c| &c.starts).flat_map(|s| &s.items))
        // Every part, so Weapon of Destiny's start (the costliest part starting gold buys) can name it;
        // its icon comes with the name.
        .chain(parts.keys())
        .copied()
        .collect();
    let items = used.into_iter().map(|id| (id, game.items.by_id[&id].name.clone())).collect();

    let mut next = StylePack {
        schema: SCHEMA,
        version: 1,
        patch: game.patch.to_string(),
        styles,
        champions,
        grants,
        items,
        spells: game.spells.clone(),
        traps: game.auto.traps.clone(),
        item_gold,
        parts,
    };
    let prev =
        previous.map(StylePack::from_json).transpose().map_err(|e| format!("previous styles.json: {e}"))?;
    if let Some((prev, _)) = prev {
        next.version = prev.version;
        if prev != next {
            next.version = prev.version + 1;
        }
    }

    let json = file_text(&next);
    loads_cleanly(&json, &next, pack)?;
    let t = tally;
    let destiny_line = format!(
        "Destiny: {} champions; AramMeta's pick shows for {} ({} the same item as AramHex's); rates AramHex {}, \
         none {}; left out: under {MIN_BEST_PICK}: {}, not sold: {}",
        t.champions, t.best, t.same, t.hex_rates, t.no_rates, t.thin, t.unsold
    );
    Ok(Built { styles: next, json, review, log, offered, held, fallback, destiny_line })
}

/// What Augur will load must load whole, and the file's layout must change nothing in it.
fn loads_cleanly(json: &str, next: &StylePack, pack: &DataPack) -> Result<(), String> {
    let (mut check, warnings) = StylePack::from_json(json)?;
    if check != StylePack::from_json(&next.to_json())?.0 {
        return Err("styles.json's layout changed what it holds".into());
    }
    let trimmed = check.retain_known(pack);
    if let Some(w) = warnings.iter().chain(&trimmed).next() {
        return Err(format!("the built list doesn't load cleanly: {w}"));
    }
    Ok(())
}

/// The list as `data/styles.json` holds it (`layout::one_line_lists`).
pub fn file_text(styles: &StylePack) -> String {
    layout::one_line_lists(&styles.to_json()) + "\n"
}

/// A champion's builds for the list, each with the cards that lean to it and its starting items. A
/// digest can be older than this patch's items, so only items the Abyss still sells, never boots
/// outside the start, and no build left without items.
fn options(
    builds: Option<&ChampionBuilds>,
    cards: Option<&Vec<Vec<i64>>>,
    items: &Items,
) -> Vec<BuildOption> {
    let sold = |ids: &[i64]| -> Vec<i64> {
        ids.iter().copied().filter(|id| items.by_id.get(id).is_some_and(|i| !i.boots)).collect()
    };
    let mut options: Vec<BuildOption> = builds
        .into_iter()
        .flat_map(|c| &c.builds)
        .enumerate()
        .map(|(k, b)| {
            // Two sets that differed only in items no longer sold are now one: the first stays.
            let mut sets: Vec<Vec<i64>> = Vec::new();
            for s in b.sets.iter().map(|s| sold(s)).filter(|s| !s.is_empty()) {
                if !sets.iter().any(|kept| same_items(kept, &s)) {
                    sets.push(s);
                }
            }
            // A start is shown whole or not at all, boots and repeats included.
            let starters = if b.starters.iter().all(|id| items.by_id.contains_key(id)) {
                b.starters.clone()
            } else {
                Vec::new()
            };
            BuildOption {
                family: b.family,
                items: sold(&b.items),
                next: sold(&b.next),
                sets,
                cards: cards.and_then(|c| c.get(k)).cloned().unwrap_or_default(),
                starters,
            }
        })
        .filter(|b| !b.items.is_empty())
        .collect();
    // Cards say which of several builds an augment leans to: a lone build has none.
    if let [only] = options.as_mut_slice() {
        only.cards.clear();
    }
    options
}

/// Every item a build names: its items, next items and sets.
fn build_items(b: &BuildOption) -> impl Iterator<Item = &i64> {
    b.items.iter().chain(&b.next).chain(b.sets.iter().flatten())
}

/// Gold for every finished item the Abyss sells and for each part (`Items::parts`) of a finished
/// item in any build or Weapon of Destiny list, and the finished items of those lists each part
/// goes into.
fn gold_and_parts(
    champions: &BTreeMap<i64, ChampionData>,
    items: &Items,
) -> (BTreeMap<i64, u32>, BTreeMap<i64, Vec<i64>>) {
    let listed: BTreeSet<i64> = champions
        .values()
        .flat_map(|c| {
            c.builds.iter().flat_map(build_items).chain(&c.wod).chain(c.destiny.iter().map(|d| &d.id))
        })
        .copied()
        .filter(|id| items.finished(*id))
        .collect();
    let mut parts: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    for id in &listed {
        for part in items.parts(*id) {
            parts.entry(part).or_default().push(*id);
        }
    }
    // Every finished item, listed or not, so the app can tell when you own one.
    let finished = items.by_id.keys().filter(|id| items.finished(**id));
    let gold = finished.chain(parts.keys()).map(|id| (*id, items.by_id[id].gold)).collect();
    (gold, parts)
}

fn augment_id(pack: &DataPack, name: &str) -> Result<i64, String> {
    pack.augment_by_name(name).map(|a| a.id).ok_or_else(|| format!("no Mayhem augment called \"{name}\""))
}

fn champion_id(pack: &DataPack, name: &str) -> Result<i64, String> {
    pack.champion_by_name(name).map(|c| c.id).ok_or_else(|| format!("no champion called \"{name}\""))
}

/// A hand entry's core and support augments by id; a name not in Mayhem, or a card listed twice,
/// is an error.
pub(crate) fn member_ids(e: &EditStyle, pack: &DataPack) -> Result<(Vec<i64>, Vec<i64>), String> {
    let core = e.core.iter().map(|n| augment_id(pack, n)).collect::<Result<Vec<_>, _>>()?;
    let support = e.support.iter().map(|n| augment_id(pack, n)).collect::<Result<Vec<_>, _>>()?;
    let mut members = BTreeSet::new();
    if let Some(dup) = core.iter().chain(&support).find(|id| !members.insert(**id)) {
        return Err(format!("augment {} is listed twice", pack.augment(*dup).expect("resolved").name));
    }
    Ok((core, support))
}

/// The longest `why`, in characters.
const MAX_WHY: usize = 120;
/// Words that tell the player what to take (the import checker's list, hyphenated forms too): a
/// why line explains, it doesn't direct.
static PICK_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(pick|choose|always[ -]take|must[ -]take)\b").expect("pick words regex")
});

/// A hand entry's `play` and `why` quote no number, since the card-text guard ignores a number
/// change. `why` is short, has no "%", and never says what to take.
pub(crate) fn check_words(e: &EditStyle) -> Result<(), String> {
    let n = e.why.chars().count();
    if n > MAX_WHY {
        return Err(format!("why is {n} characters, over {MAX_WHY}"));
    }
    for (what, text) in [("play", &e.play), ("why", &e.why)] {
        if text.chars().any(|c| c.is_ascii_digit()) {
            return Err(format!("{what} has a digit: {text:?}"));
        }
    }
    if e.why.contains('%') {
        return Err(format!("why has a %: {:?}", e.why));
    }
    if PICK_WORDS.is_match(&e.why) {
        return Err(format!("why tells the player what to take: {:?}", e.why));
    }
    Ok(())
}

fn build_style(
    e: &EditStyle,
    game: &GameData,
    champions: &BTreeMap<i64, ChampionData>,
    odd: &BTreeMap<i64, String>,
    review: &mut Vec<String>,
) -> Result<Style, String> {
    let pack = game.pack;
    check_words(e)?;
    if let Some(r) = e.roles.iter().find(|r| !ROLES.contains(&r.as_str())) {
        return Err(format!("unknown role \"{r}\" (roles are {ROLES:?})"));
    }
    if e.core.is_empty() {
        return Err("no core augments".into());
    }
    let named = e.champions.iter().map(|n| champion_id(pack, n)).collect::<Result<Vec<_>, _>>()?;
    let (core, support) = member_ids(e, pack)?;
    let item_ids =
        |names: &[String]| names.iter().map(|n| game.items.resolve(n)).collect::<Result<Vec<_>, _>>();
    let items = StyleItems { ap: item_ids(&e.items.ap)?, ad: item_ids(&e.items.ad)? };

    let mut overrides = BTreeMap::new();
    let mut holds = BTreeMap::new();
    for (name, o) in &e.overrides {
        if let Some(bad) = o.spells.iter().flatten().find(|s| !SLOTS.contains(&s.as_str())) {
            return Err(format!("{name}: \"{bad}\" isn't Q, W, E or R"));
        }
        if o.hold.is_some() && !matches!(e.goal, Some(EditGoal::SpellLoop { .. })) {
            return Err(format!("{name}: a hold is for a spell_loop goal"));
        }
        if let Some(t) = o.target.filter(|t| *t <= 0.0) {
            return Err(format!("{name}: the target {t} isn't above 0"));
        }
        let id = champion_id(pack, name)?;
        if let Some(hold) = hand_hold(name, o)? {
            holds.insert(id, hold);
        }
        // A name and an alias (or two spellings) reach the same champion; two entries would mix.
        if overrides.insert(id, o).is_some() {
            return Err(format!("{name}: this champion has two overrides"));
        }
    }
    let skip: Vec<i64> = overrides.iter().filter(|(_, o)| o.skip).map(|(id, _)| *id).collect();
    let mut champion_items = BTreeMap::new();
    for (id, o) in &overrides {
        if let Some(names) = &o.items {
            champion_items.insert(*id, item_ids(names)?);
        }
    }

    let suits = |id: i64, data: &ChampionData| {
        !skip.contains(&id)
            && match e.kind {
                Kind::Champion => named.contains(&id),
                Kind::Generic => named.contains(&id) || data.roles.iter().any(|r| e.roles.contains(r)),
            }
    };
    let name_of =
        |id: i64| pack.champions.iter().find(|c| c.id == id).map_or("?", |c| c.name.as_str()).to_string();

    // A style that fills one damage list and not the other, while giving a champion of the other
    // damage its own items, shows that champion nothing in a reader that picks by damage. A style
    // with no lists at all leaves every champion to its own items, on purpose.
    let filled = !items.ap.is_empty() || !items.ad.is_empty();
    for id in champion_items.keys() {
        let Some(data) = champions.get(id) else { continue };
        let (list, key) = match data.damage {
            Damage::Ap => (&items.ap, "ap"),
            Damage::Ad => (&items.ad, "ad"),
        };
        if filled && list.is_empty() {
            let who = name_of(*id);
            return Err(format!(
                "{who} deals {key} damage, but items.{key} is empty while the other list isn't; list the \
                 items there too (overrides.{who}.items has them), so a reader that picks by damage shows them"
            ));
        }
    }

    let mut targets = BTreeMap::new();
    let goal = match &e.goal {
        None => None,
        Some(EditGoal::Stat { stat, target }) => {
            for (id, o) in &overrides {
                if let Some(value) = o.target {
                    targets.insert(*id, Target { spells: Vec::new(), value, hold: None });
                }
            }
            Some(Goal::Stat { stat: stat.clone(), target: *target })
        }
        Some(EditGoal::SpellLoop { loop_s, refund }) => {
            let refund = match refund {
                Some(r) => *r,
                None => game
                    .values
                    .get(&core[0])
                    .and_then(|v| v.get("RefundPercent"))
                    .copied()
                    .ok_or_else(|| format!("{} has no RefundPercent; set goal.refund", e.core[0]))?,
            };
            for (&id, data) in champions.iter().filter(|(id, data)| suits(**id, data)) {
                let o = overrides.get(&id);
                let spells = o.and_then(|o| o.spells.clone());
                let why = odd.get(&id).cloned().or_else(|| odd_cooldowns(&data.cooldowns));
                let hand = o.and_then(|o| o.target);
                let spells = match (spells, why) {
                    (Some(s), _) => s,
                    (None, Some(why)) if hand.is_none() => {
                        review.push(format!("{}: {} ({why})", e.id, name_of(id)));
                        continue;
                    }
                    // A hand-set target keeps the two fastest as its spells; a computed one loops the
                    // pair `loop_spells` picks.
                    (None, _) if hand.is_some() => two_fastest(&data.cooldowns).unwrap_or_default(),
                    (None, _) => loop_spells(&data.cooldowns, refund, *loop_s).unwrap_or_default(),
                };
                let (value, hold) = match hand {
                    Some(t) => (t, holds.get(&id).cloned()),
                    None => match loop_of(&data.cooldowns, &spells, refund, *loop_s) {
                        Some(computed) => computed,
                        None => {
                            review.push(format!("{}: {} (no cooldowns for {spells:?})", e.id, name_of(id)));
                            continue;
                        }
                    },
                };
                if spells.len() != 2 {
                    review.push(format!("{}: {} (a target needs two spells)", e.id, name_of(id)));
                    continue;
                }
                targets.insert(id, Target { spells, value, hold });
            }
            Some(Goal::SpellLoop { loop_s: *loop_s, refund })
        }
    };

    Ok(Style {
        id: e.id.clone(),
        name: e.name.clone(),
        kind: e.kind,
        roles: e.roles.clone(),
        champions: named,
        skip,
        core,
        support,
        full: e.full,
        play: e.play.clone(),
        items,
        champion_items,
        goal,
        targets,
        source: Source::Hand,
        fun: e.fun,
        why: e.why.clone(),
    })
}

/// Whether a hand style's champions are ever offered its cards (`Tier::NoData`: no games at all
/// in the pack's snapshot). That can flap for a rarely played pair, so only a style that no
/// champion can start (none is offered any of its core cards) is an error. Each champion the
/// style names that isn't offered one of its cards gets a line. A generic style also gets one
/// count over the champions it suits that have tiers; a line for each of those would be hundreds.
fn never_offered(
    s: &Style,
    pack: &DataPack,
    champions: &BTreeMap<i64, ChampionData>,
) -> Result<Vec<String>, String> {
    let offered = |c: i64, m: i64| pack.tier(c, m) != Tier::NoData;
    let can_start = |c: i64| s.core.iter().any(|m| offered(c, *m));
    let card = |m: i64| pack.augment(m).map_or_else(|| m.to_string(), |a| a.name.clone());
    let champion =
        |c: i64| pack.champions.iter().find(|x| x.id == c).map_or_else(|| c.to_string(), |x| x.name.clone());
    let named: Vec<i64> = s.champions.iter().copied().filter(|c| !s.skip.contains(c)).collect();
    let mut lines = Vec::new();
    match s.kind {
        // With no champions at all, the list's own check refuses the style.
        Kind::Champion if named.is_empty() && !s.champions.is_empty() => {
            lines.push(format!("style {}: every champion it names is skipped", s.id));
        }
        Kind::Champion if !named.is_empty() && !named.iter().any(|c| can_start(*c)) => {
            return Err("no champion it names is offered any of its core cards".into());
        }
        Kind::Champion => {}
        Kind::Generic => {
            let suiting: Vec<i64> = champions
                .iter()
                .filter(|(id, data)| pack.tiers.contains_key(*id) && s.suits(**id, &data.roles))
                .map(|(id, _)| *id)
                .collect();
            if !suiting.is_empty() && !suiting.iter().any(|c| can_start(*c)) {
                return Err("no champion it suits is offered any of its core cards".into());
            }
            let every = suiting.iter().filter(|c| s.core.iter().all(|m| offered(**c, *m))).count();
            lines.push(format!(
                "style {}: {every} of {} suiting champions are offered every core card",
                s.id,
                suiting.len()
            ));
        }
    }
    for c in &named {
        for (what, cards) in [("core", &s.core), ("support", &s.support)] {
            for m in cards.iter().filter(|m| !offered(*c, **m)) {
                lines.push(format!(
                    "style {}: {} is never offered {}, a {what} card",
                    s.id,
                    champion(*c),
                    card(*m)
                ));
            }
        }
    }
    Ok(lines)
}

/// An override's hand-set hold, checked: it needs a hand-set `target` and the spells, names only
/// loop spells, each at a rank below its top (Q, W, E 5; R 3), and saves `HOLD_MIN` or more, since
/// Augur shows no smaller hold.
fn hand_hold(name: &str, o: &Override) -> Result<Option<Hold>, String> {
    let Some(h) = &o.hold else { return Ok(None) };
    let (Some(target), Some(spells)) = (o.target, &o.spells) else {
        return Err(format!("{name}: a hold needs a hand-set target and its spells"));
    };
    if h.ranks.is_empty() {
        return Err(format!("{name}: the hold names no rank"));
    }
    for (slot, rank) in &h.ranks {
        if !spells.contains(slot) {
            return Err(format!("{name}: the hold's {slot} isn't one of its loop spells"));
        }
        let top = if slot == "R" { 3 } else { 5 };
        if *rank < 1 || *rank >= top {
            return Err(format!("{name}: the hold keeps {slot} at rank {rank}; it must be 1 to {}", top - 1));
        }
    }
    if h.value <= 0.0 {
        return Err(format!("{name}: the hold's {} haste isn't above 0", h.value));
    }
    if target - h.value < HOLD_MIN {
        return Err(format!(
            "{name}: the hold's {} haste saves under {HOLD_MIN} on {target}, so Augur never shows it",
            h.value
        ));
    }
    Ok(Some(Hold { ranks: h.ranks.clone(), value: h.value }))
}

/// The ranks of `spells` that need the least haste (`goals::best_ranks`), when they need less than
/// max ranks do (`maxed`). Only the spells held below their top rank are named.
fn loop_hold(spells: &[String], a: &[f64], b: &[f64], maxed: f64, refund: f64, loop_s: f64) -> Option<Hold> {
    let (ranks, value) = best_ranks(a, b, refund, loop_s).filter(|(_, value)| *value < maxed)?;
    let tops = [a.len() as u32, b.len() as u32];
    let ranks = spells.iter().zip(ranks).zip(tops).filter(|((_, rank), top)| rank < top);
    Some(Hold { ranks: ranks.map(|((slot, rank), _)| (slot.clone(), rank)).collect(), value })
}

/// The two basic spells a loop should alternate: the two fastest (`two_fastest`), unless another
/// pair of basic spells shows a target at least `HOLD_MIN` lower. Both sides count as
/// `Target::shown_value`, so a hold that shows counts. Only a pair that needs no more than the two
/// fastest at max ranks is tried. Between pairs that show the same, the lower max-rank target wins,
/// then slot order. The faster spell of a pair leads. A pair with a spell that has no cooldown is
/// never tried (`loop_of` gives it none).
fn loop_spells(c: &Cooldowns, refund: f64, loop_s: f64) -> Option<Vec<String>> {
    let fastest = two_fastest(c)?;
    // (shown target, max-rank target) for `spells`.
    let needs = |spells: &[String]| {
        let (value, hold) = loop_of(c, spells, refund, loop_s)?;
        Some((Target { spells: Vec::new(), value, hold }.shown_value(), value))
    };
    let (fastest_shown, fastest_max) = needs(&fastest)?;
    let best = [["Q", "W"], ["Q", "E"], ["W", "E"]]
        .into_iter()
        .map(|p| by_speed(c, &p).into_iter().map(String::from).collect::<Vec<_>>())
        .filter_map(|p| Some((needs(&p)?, p)))
        // A pair that needs more than the two fastest at max ranks saves early and costs late.
        .filter(|((_, max), _)| *max <= fastest_max)
        .min_by(|(a, _), (b, _)| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    Some(match best {
        Some(((shown, _), p)) if fastest_shown - shown >= HOLD_MIN => p,
        _ => fastest,
    })
}

/// A two-spell loop's target at max ranks, and the ranks that need less (`loop_hold`). `None`
/// unless both spells have a cooldown above 0 at their top rank.
fn loop_of(c: &Cooldowns, spells: &[String], refund: f64, loop_s: f64) -> Option<(f64, Option<Hold>)> {
    let by_rank = |i: usize| {
        let c = c.slot(spells.get(i)?)?;
        Some((c, c.last().copied().filter(|x| *x > 0.0)?))
    };
    let ((a, top_a), (b, top_b)) = (by_rank(0)?, by_rank(1)?);
    let value = loop_target(top_a, top_b, refund, loop_s);
    Some((value, loop_hold(spells, a, b, value, refund, loop_s)))
}

/// Why a champion's basic spells can't feed the loop math, if they can't: a spell with no
/// readable or non-zero cooldown (ammo, resource or passive-driven spells).
fn odd_cooldowns(c: &Cooldowns) -> Option<String> {
    let plain = |v: &[f64]| v.len() == 5 && v.iter().all(|x| *x > 0.0);
    let odd: Vec<&str> = ["Q", "W", "E"].into_iter().filter(|s| !plain(c.slot(s).unwrap_or(&[]))).collect();
    (!odd.is_empty()).then(|| format!("no plain cooldown on {}", odd.join("/")))
}

/// The two basic spells with the shortest max-rank cooldown, in slot order on a tie.
fn two_fastest(c: &Cooldowns) -> Option<Vec<String>> {
    let basic = by_speed(c, &["Q", "W", "E"]);
    (basic.len() >= 2).then(|| basic[..2].iter().map(|s| s.to_string()).collect())
}

/// `slots` that have a max-rank cooldown above 0, the shortest first, in slot order on a tie.
fn by_speed<'a>(c: &Cooldowns, slots: &[&'a str]) -> Vec<&'a str> {
    let mut timed: Vec<(&str, f64)> =
        slots.iter().filter_map(|s| Some((*s, *c.slot(s)?.last()?))).filter(|(_, cd)| *cd > 0.0).collect();
    timed.sort_by(|a, b| a.1.total_cmp(&b.1));
    timed.into_iter().map(|(s, _)| s).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::ITEMS_SAMPLE;
    use augur_core::styles::MAX_STARTS;

    #[test]
    fn the_shipped_list_names_each_champions_styles_apart() {
        let (list, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let mut clashes = Vec::new();
        for c in &pack.champions {
            let roles = list.champions.get(&c.id).map(|f| f.roles.clone()).unwrap_or_default();
            let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
            for s in list.styles.iter().filter(|s| s.suits(c.id, &roles)) {
                if let Some(other) = seen.insert(s.name.as_str(), s.id.as_str()) {
                    clashes.push(format!("{}: {other} and {} are both {:?}", c.name, s.id, s.name));
                }
            }
        }
        assert!(clashes.is_empty(), "{clashes:#?}");
    }

    #[test]
    fn the_hand_styles_fill_both_damage_lists_where_a_champion_has_its_own_items() {
        // The hand file against the shipped champions' damage: what the next build checks.
        let edits = load_edits(include_str!("../../../data/styles.edits.json")).unwrap();
        let (list, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let damage = |style: &str, who: &str| {
            let c = pack
                .champion_by_name(who)
                .unwrap_or_else(|| panic!("{style}: the override key {who:?} names no shipped champion"));
            list.champions
                .get(&c.id)
                .unwrap_or_else(|| panic!("{style}: {who:?} is missing from the list's champions"))
                .damage
        };
        for e in &edits.styles {
            let filled = !e.items.ap.is_empty() || !e.items.ad.is_empty();
            for (who, o) in &e.overrides {
                if !(filled && o.items.is_some()) {
                    continue;
                }
                let empty = match damage(&e.id, who) {
                    Damage::Ap => e.items.ap.is_empty(),
                    Damage::Ad => e.items.ad.is_empty(),
                };
                assert!(!empty, "{}: {who} has its own items, but its damage's list is empty", e.id);
            }
        }
    }

    #[test]
    fn the_shipped_list_takes_these_champions_damage_from_their_main_build() {
        let (list, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let want = [
            ("Sylas", Damage::Ap),
            ("Volibear", Damage::Ap),
            ("Xin Zhao", Damage::Ap),
            ("Kog'Maw", Damage::Ad),
            ("Shaco", Damage::Ad),
            ("Warwick", Damage::Ad),
            ("Senna", Damage::Ad),
        ];
        for (name, damage) in want {
            let id = pack.champion_by_name(name).unwrap_or_else(|| panic!("{name} is in the pack")).id;
            assert_eq!(list.champions[&id].damage, damage, "{name}");
        }
    }

    #[test]
    fn the_shipped_archmage_loop_gives_ashe_and_miss_fortune_their_loops() {
        let (list, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let style = list.style("archmage-loop").unwrap();
        let t = |id: i64| {
            let t = style.targets.get(&id)?;
            let hold = t.hold.as_ref().map(|h| (h.ranks.clone().into_iter().collect::<Vec<_>>(), h.value));
            Some((t.spells.join("+"), t.value, hold))
        };
        // Ashe (22), set by hand from DeepARAM's ashe_archmage.json (Archmage alone, R rank 3, no
        // ultimate haste): Hawkshot charges ammo, so the loop runs at its 5 s gap, and its table
        // gives the least haste at which R is back for 90 % of the Hawkshots, in steps of 5: 205
        // with E at rank 4 (60 s recharge), 265 at rank 5 (50 s).
        assert_eq!(t(22), Some(("E+R".to_string(), 265.0, Some((vec![("E".to_string(), 4)], 205.0)))));
        // Those numbers rest on R's 100/80/60 s; a patch that moves it fails here, and the edit
        // needs a new number from the source. (E's recharge isn't in the list, so it can't be checked.)
        assert_eq!(list.champions[&22].cooldowns.r, [100.0, 80.0, 60.0]);
        // Miss Fortune (21), from the build's maths: W 12 s, E 14 s. E needs
        // 100 × (14 / (0.75 + 0.3 × 12) − 1) = 221.8 and W 100 × (12 / (0.75 + 0.3 × 14) − 1) = 142.4,
        // so 225.
        assert_eq!(t(21), Some(("W+E".to_string(), 225.0, None)));
    }

    #[test]
    fn the_shipped_list_keeps_the_archmage_goal_on_ashe_and_zilean_with_their_usual_partners() {
        use augur_core::notes::Scene;
        use augur_core::reasons::Reasons;
        use augur_core::riot::Build;
        let (list, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let reasons = Reasons::from_json(include_str!("../../../data/reasons.json")).unwrap();
        // The auto chains that took the active style off archmage-loop there, so its goal went.
        for gone in [
            "auto-ashe-eureka-archmage",
            "auto-ashe-infinite-recursion-archmage",
            "auto-ashe-purist-caster-archmage",
            "auto-ashe-shrink-engine-infinite-recursion",
            "auto-zilean-archmage-blue-barrier",
        ] {
            assert!(list.style(gone).is_none(), "{gone} is left out");
        }
        let id = |name: &str| pack.augment_by_name(name).unwrap_or_else(|| panic!("{name}")).id;
        let build =
            Build { stats: BTreeMap::from([("abilityHaste".to_string(), 100.0)]), ..Build::default() };
        let cases: [(i64, &[&str], &str); 7] = [
            (22, &["Archmage", "Purist - Caster"], "Keep E at rank 4 · haste 100 / 205 (265 maxed)"),
            (22, &["Purist - Caster", "Archmage"], "Keep E at rank 4 · haste 100 / 205 (265 maxed)"),
            (22, &["Archmage", "Eureka"], "Keep E at rank 4 · haste 100 / 205 (265 maxed)"),
            (22, &["Archmage", "Infinite Recursion"], "Keep E at rank 4 · haste 100 / 205 (265 maxed)"),
            (
                22,
                &["Archmage", "Purist - Caster", "Eureka"],
                "Keep E at rank 4 · haste 100 / 205 (265 maxed)",
            ),
            (26, &["Archmage", "Blue Barrier"], "Keep W at rank 4 · haste 100 / 155 (215 maxed)"),
            (26, &["Blue Barrier", "Archmage"], "Keep W at rank 4 · haste 100 / 155 (215 maxed)"),
        ];
        for (champion, names, goal) in cases {
            let picks: Vec<i64> = names.iter().map(|n| id(n)).collect();
            let scene = Scene {
                pack: &pack,
                styles: &list,
                champion: Some(champion),
                picks: &picks,
                build: Some(&build),
                reasons: &reasons,
            };
            assert_eq!(scene.active().map(|s| s.id.as_str()), Some("archmage-loop"), "{champion} {names:?}");
            assert_eq!(scene.goal_line().as_deref(), Some(goal), "{champion} {names:?}");
        }
    }

    #[test]
    fn the_shipped_list_carries_builds_with_named_items_and_icons() {
        use augur_core::icons::Icons;
        use augur_core::styles::Family::{Ad, Ap};
        let (list, warnings) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        assert!(warnings.is_empty(), "every build item is named: {warnings:?}");
        let icons = Icons::decode(include_bytes!("../../../data/icons.bin")).unwrap();
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let families = |name: &str| -> Vec<augur_core::styles::Family> {
            let id = pack.champion_by_name(name).unwrap_or_else(|| panic!("{name} is in the pack")).id;
            list.champions[&id].builds.iter().map(|b| b.family).collect()
        };
        assert_eq!(families("Kayle"), vec![Ap], "her on-hit builds join her AP build");
        assert_eq!(families("Ashe"), vec![Ap, Ad]);
        let with = list.champions.values().filter(|c| !c.builds.is_empty()).count();
        let multi = list.champions.values().filter(|c| c.builds.len() > 1).count();
        assert!(
            with * 20 >= list.champions.len() * 19,
            "{with} of {} champions have builds",
            list.champions.len()
        );
        assert!((25..=50).contains(&multi), "{multi} champions with two or more builds");
        for (id, c) in &list.champions {
            for b in &c.builds {
                let mut shown = b.items.iter().chain(&b.next).chain(b.sets.iter().flatten());
                assert!(shown.all(|i| icons.png.contains_key(i)), "champion {id}: an item without an icon");
                assert!(c.builds.len() > 1 || b.cards.is_empty(), "champion {id}: cards on a single build");
            }
        }
        for (part, made) in &list.parts {
            assert!(list.item_gold.contains_key(part) && made.iter().all(|f| list.item_gold.contains_key(f)));
        }
    }

    #[test]
    fn the_shipped_list_gives_first_items_and_starting_items_with_names_and_icons() {
        use augur_core::icons::Icons;
        let (list, warnings) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let icons = Icons::decode(include_bytes!("../../../data/icons.bin")).unwrap();
        let shown = |id: &i64| list.items.contains_key(id) && icons.png.contains_key(id);
        let champions = list.champions.len();
        let with_wod = list.champions.values().filter(|c| !c.wod.is_empty()).count();
        assert!(with_wod * 100 >= champions * 93, "{with_wod} of {champions} champions have a first item");
        let mains: Vec<&BuildOption> = list.champions.values().filter_map(|c| c.builds.first()).collect();
        let started = mains.iter().filter(|b| !b.starters.is_empty()).count();
        assert!(
            started * 20 >= mains.len() * 19,
            "{started} of {} main builds have starting items",
            mains.len()
        );
        // From the digest that ships the starts on (rule 8), almost every champion with builds has them.
        let digest: serde_json::Value =
            serde_json::from_str(include_str!("../../../data/sources/aramkit.json")).unwrap();
        let with_builds = list.champions.values().filter(|c| !c.builds.is_empty()).count();
        let with_starts = list.champions.values().filter(|c| !c.starts.is_empty()).count();
        if digest["rule"].as_u64().unwrap_or(0) >= 8 {
            assert!(
                with_starts * 20 >= with_builds * 19,
                "{with_starts} of {with_builds} champions have starts"
            );
        }
        for (id, c) in &list.champions {
            assert!(c.starts.len() <= MAX_STARTS, "champion {id}: {:?}", c.starts);
            for s in &c.starts {
                assert!(s.items.len() <= 6 && s.items.iter().all(shown), "champion {id}: {:?}", s.items);
            }
            if let [a, b] = &c.starts[..] {
                let sorted = |v: &[i64]| {
                    let mut v = v.to_vec();
                    v.sort();
                    v
                };
                assert_ne!(sorted(&a.items), sorted(&b.items), "champion {id}");
            }
            if let Some(first) = c.starts.first() {
                // Installed Augurs read the first set; a main build dropped for unsold items fails this, and
                // that's worth knowing before a release.
                assert_eq!(Some(&first.items), c.builds.first().map(|b| &b.starters), "champion {id}");
            }
        }
        for (id, c) in &list.champions {
            let once: BTreeSet<&i64> = c.wod.iter().collect();
            assert!(
                c.wod.len() <= crate::wod::MAX_WOD && once.len() == c.wod.len(),
                "champion {id}: {:?}",
                c.wod
            );
            for item in &c.wod {
                assert!(shown(item), "champion {id}: first item {item} without a name or icon");
                assert!(
                    list.item_gold.get(item).is_some_and(|g| *g >= items::FINISHED_GOLD),
                    "champion {id}: first item {item} isn't a finished item in item_gold"
                );
            }
            for b in &c.builds {
                assert!(
                    b.starters.len() <= 6 && b.starters.iter().all(shown),
                    "champion {id}: {:?}",
                    b.starters
                );
            }
        }
    }

    /// Every item id the list holds anywhere: names, gold, parts, champions' lists and styles' items.
    fn every_item_id(styles: &StylePack) -> Vec<i64> {
        let mut ids: Vec<i64> = styles.items.keys().chain(styles.item_gold.keys()).copied().collect();
        for d in styles.champions.values() {
            ids.extend(d.core_items.iter().chain(&d.wod));
            ids.extend(d.destiny.iter().map(|e| e.id));
            ids.extend(d.paths.iter().flat_map(|p| p.items));
            ids.extend(d.fourth.iter().map(|f| f.id));
            ids.extend(d.starts.iter().flat_map(|s| s.items.iter().copied()));
            for b in &d.builds {
                ids.extend(b.items.iter().chain(&b.next).chain(&b.starters).chain(b.sets.iter().flatten()));
            }
        }
        for s in &styles.styles {
            ids.extend(s.items.ap.iter().chain(&s.items.ad).chain(s.champion_items.values().flatten()));
        }
        ids.extend(styles.parts.iter().flat_map(|(k, v)| std::iter::once(*k).chain(v.iter().copied())));
        ids
    }

    /// The ids in `styles` that name an item by what it turns into (`augur_core::builds::TRANSFORMS`).
    fn transformed_ids(styles: &StylePack) -> Vec<i64> {
        let turned = |id: &i64| augur_core::builds::list_id(*id) != augur_core::builds::base_item(*id);
        every_item_id(styles).into_iter().filter(turned).collect()
    }

    #[test]
    fn the_shipped_list_names_no_item_by_its_transformed_id() {
        // The build gives the item you buy (`items::base_id`); this catches a hand edit or a path round it.
        // Read as written: `StylePack::from_json` would drop an unnamed id before the check sees it.
        let styles: StylePack = serde_json::from_str(include_str!("../../../data/styles.json")).unwrap();
        let found = transformed_ids(&styles);
        assert!(found.is_empty(), "the list names transformed items {found:?}: name the item you buy");
    }

    /// A name, an icon and the gold of a finished item (so never boots).
    fn shown(styles: &StylePack, icons: &augur_core::icons::Icons, id: i64) -> bool {
        styles.items.contains_key(&id)
            && icons.png.contains_key(&id)
            && styles.item_gold.get(&id).is_some_and(|g| *g >= items::FINISHED_GOLD)
    }

    /// Weapon of Destiny's rules for every champion's `destiny`; the first problem found.
    fn destiny_rules(styles: &StylePack, icons: &augur_core::icons::Icons) -> Result<(), String> {
        let any = styles.champions.values().any(|c| !c.destiny.is_empty());
        for (id, c) in &styles.champions {
            let d = &c.destiny;
            let ids: BTreeSet<i64> = d.iter().map(|e| e.id).collect();
            let fail = |why: &str| Err(format!("champion {id}: {why}: {d:?}"));
            if d.len() > augur_core::styles::MAX_DESTINY || ids.len() != d.len() {
                return fail("at most two, each once");
            }
            let leads = c
                .wod
                .first()
                .filter(|_| any)
                .is_none_or(|w| d.first().is_some_and(|e| e.built && e.id == *w));
            if !leads {
                return fail("wod's first leads, built");
            }
            if !d.iter().skip(1).all(|e| e.best && !e.built) {
                return fail("a second is the best alone");
            }
            if !d.iter().all(|e| e.built || e.best) {
                return fail("every entry is one or the other");
            }
            if !d.iter().filter(|e| e.built).all(|e| Some(&e.id) == c.wod.first()) {
                return fail("a built entry is wod's first item");
            }
            if !d.iter().all(|e| e.rate.is_none_or(|r| r <= 10_000)) {
                return fail("rates are shares");
            }
            if let Some(e) = d.iter().find(|e| !shown(styles, icons, e.id)) {
                return Err(format!("champion {id}: Destiny item {} lacks a name, an icon or gold", e.id));
            }
        }
        Ok(())
    }

    #[test]
    fn the_shipped_list_keeps_destiny_s_rules() {
        let (styles, warnings) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        assert!(warnings.is_empty(), "the loader cut or cleared something: {warnings:?}");
        let icons = augur_core::icons::Icons::decode(include_bytes!("../../../data/icons.bin")).unwrap();
        destiny_rules(&styles, &icons).unwrap();
    }

    #[test]
    fn destiny_s_rules_fail_on_each_broken_rule_and_pass_on_a_good_entry() {
        let (mut styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let icons = augur_core::icons::Icons::decode(include_bytes!("../../../data/icons.bin")).unwrap();
        // Items the shipped list already names, with icons and gold.
        let ids: Vec<i64> =
            styles.items.keys().copied().filter(|id| shown(&styles, &icons, *id)).take(3).collect();
        let d = |id, built, best| augur_core::styles::DestinyItem { id, rate: Some(5000), built, best };
        let champion = *styles.champions.keys().next().unwrap();
        // Whatever the shipped list carries, start clean: give every champion a built entry as a list with
        // Destiny items would, then clear both fields.
        styles.champions.values_mut().for_each(|c| {
            c.wod = vec![ids[0]];
            c.destiny = vec![d(ids[0], true, false)];
        });
        styles.champions.values_mut().for_each(|c| {
            c.wod.clear();
            c.destiny.clear();
        });
        let set = |styles: &mut StylePack, wod: &[i64], destiny: Vec<augur_core::styles::DestinyItem>| {
            let c = styles.champions.get_mut(&champion).unwrap();
            c.wod = wod.to_vec();
            c.destiny = destiny;
            destiny_rules(styles, &icons)
        };
        let broken = |styles: &mut StylePack, wod: &[i64], destiny, rule: &str| {
            let err = set(styles, wod, destiny).unwrap_err();
            assert!(err.contains(rule), "wanted {rule:?}: {err}");
        };
        assert_eq!(set(&mut styles, &[ids[0]], vec![d(ids[0], true, false), d(ids[1], false, true)]), Ok(()));
        assert_eq!(set(&mut styles, &[], vec![d(ids[1], false, true)]), Ok(()), "AramMeta's alone");
        broken(&mut styles, &[], vec![d(ids[0], true, false)], "a built entry is wod's first item");
        broken(
            &mut styles,
            &[ids[0]],
            vec![d(ids[0], true, false), d(ids[1], true, false)],
            "a second is the best alone",
        );
        broken(
            &mut styles,
            &[ids[0]],
            vec![d(ids[0], true, false), d(ids[1], false, true), d(ids[2], false, true)],
            "at most two, each once",
        );
        broken(
            &mut styles,
            &[ids[0]],
            vec![d(ids[0], true, false), d(ids[0], false, true)],
            "at most two, each once",
        );
        broken(&mut styles, &[ids[0]], vec![d(ids[1], false, true)], "wod's first leads");
        broken(&mut styles, &[], vec![d(ids[1], false, false)], "every entry is one or the other");
        let mut over = d(ids[1], false, true);
        over.rate = Some(10_001);
        broken(&mut styles, &[], vec![over], "rates are shares");
        broken(&mut styles, &[], vec![d(i64::MAX, false, true)], "lacks a name, an icon or gold");
    }

    #[test]
    fn the_shipped_list_gives_paths_and_fourth_items_with_names_icons_and_gold() {
        use augur_core::icons::Icons;
        let json = include_str!("../../../data/styles.json");
        assert!(json.len() <= crate::MAX_LIST_BYTES, "styles.json is {} bytes", json.len());
        let (list, warnings) = StylePack::from_json(json).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let icons = Icons::decode(include_bytes!("../../../data/icons.bin")).unwrap();
        let shown = |id: &i64| shown(&list, &icons, *id);
        let with_builds: Vec<&ChampionData> =
            list.champions.values().filter(|c| !c.builds.is_empty()).collect();
        let two = with_builds.iter().filter(|c| c.paths.len() >= 2).count();
        assert!(
            two * 20 >= with_builds.len() * 19,
            "{two} of {} champions with builds have two or more paths",
            with_builds.len()
        );
        for (id, c) in &list.champions {
            assert!(c.paths.len() <= crate::paths::MAX_PATHS, "champion {id}: {} paths", c.paths.len());
            assert!(
                c.fourth.len() <= crate::paths::MAX_FOURTH,
                "champion {id}: {} 4th items",
                c.fourth.len()
            );
            assert!(c.paths.windows(2).all(|w| w[0].lift >= w[1].lift), "champion {id}: best path first");
            assert!(
                c.fourth.windows(2).all(|w| w[0].lift >= w[1].lift),
                "champion {id}: best 4th item first"
            );
            let mut sets = BTreeSet::new();
            for p in &c.paths {
                let set: BTreeSet<&i64> = p.items.iter().collect();
                assert!(set.len() == 3 && p.items.iter().all(shown), "champion {id}: path {:?}", p.items);
                assert!(sets.insert(set), "champion {id}: {:?} twice", p.items);
            }
            let ids: BTreeSet<i64> = c.fourth.iter().map(|f| f.id).collect();
            assert!(ids.len() == c.fourth.len() && ids.iter().all(shown), "champion {id}: {:?}", c.fourth);
        }
    }

    #[test]
    fn the_shipped_list_names_every_item_part_with_its_icon_and_gold() {
        use augur_core::icons::Icons;
        let (list, warnings) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let icons = Icons::decode(include_bytes!("../../../data/icons.bin")).unwrap();
        assert!(!list.parts.is_empty(), "the list carries the items' parts");
        // A Weapon of Destiny start shows a part by its name and icon, priced against starting gold.
        let unshown: Vec<&i64> = list
            .parts
            .keys()
            .filter(|id| {
                !list.items.contains_key(id)
                    || !icons.png.contains_key(id)
                    || !list.item_gold.contains_key(id)
            })
            .collect();
        assert!(unshown.is_empty(), "parts without a name, an icon or gold: {unshown:?}");
    }

    const PACK: &str = r#"{"patch": "16.23", "aramhex_seq": 24,
      "augments": [{"id": 1068, "name": "Recursion", "rarity": "gold"},
                   {"id": 1388, "name": "Infinite Recursion", "rarity": "prismatic"},
                   {"id": 2087, "name": "Archmage", "rarity": "prismatic"}],
      "champions": [{"id": 1, "name": "Annie", "alias": "Annie"},
                    {"id": 12, "name": "Alistar", "alias": "Alistar"},
                    {"id": 21, "name": "Miss Fortune", "alias": "MissFortune"},
                    {"id": 50, "name": "Swain", "alias": "Swain"},
                    {"id": 62, "name": "Wukong", "alias": "MonkeyKing"},
                    {"id": 122, "name": "Darius", "alias": "Darius"},
                    {"id": 126, "name": "Jayce", "alias": "Jayce"}],
      "tiers": {"1": "BBB", "12": "BBB", "21": "BBB", "50": "BBB", "62": "BBB", "122": "BBB", "126": "BBB"}}"#;

    const EDITS: &str = r#"{
      "odd_kits": {"Jayce": "transforms"},
      "grants": {"haste": {"Recursion": "AbilityHaste", "Infinite Recursion": "StartingHaste"}},
      "styles": [{
        "id": "archmage-loop", "name": "Archmage loop", "kind": "generic",
        "roles": ["mage", "tank", "marksman"],
        "core": ["Archmage"], "support": ["Recursion", "Infinite Recursion"],
        "play": "Alternate your two loop spells; keep the others ready.",
        "items": {"ap": ["Cosmic Drive", "Malignance"], "ad": ["Spear of Shojin"]},
        "goal": {"type": "spell_loop", "loop_s": 0.75},
        "overrides": {"Miss Fortune": {"spells": ["W", "E"], "items": ["Ionian Boots of Lucidity"]},
                      "Wukong": {"skip": true}}
      }]
    }"#;

    /// EDITS' play line, for tests that add a field after it.
    const PLAY: &str = r#""play": "Alternate your two loop spells; keep the others ready.","#;

    /// EDITS with `field` (e.g. `"why": "…"`) added after the play line.
    fn with_field(field: &str) -> String {
        let edits = EDITS.replace(PLAY, &format!("{PLAY} {field},"));
        assert_ne!(edits, EDITS, "EDITS' play line changed");
        edits
    }

    struct Fixture {
        pack: DataPack,
        roles: BTreeMap<i64, Vec<String>>,
        cooldowns: BTreeMap<i64, Cooldowns>,
        values: HashMap<i64, BTreeMap<String, f64>>,
        items: Items,
        core_builds: BTreeMap<i64, Vec<i64>>,
        wod: BTreeMap<i64, Vec<crate::wod::Row>>,
        best: crate::arammeta::Picks,
        main_build: BTreeMap<i64, Family>,
        builds: BTreeMap<i64, ChampionBuilds>,
        cards: BTreeMap<i64, Vec<Vec<i64>>>,
        paths: BTreeMap<i64, Vec<ItemPath>>,
        fourth: BTreeMap<i64, Vec<FourthItem>>,
        fallback_paths: BTreeMap<i64, Vec<ItemPath>>,
        starts: BTreeMap<i64, Starts>,
        /// Augment id -> raw kiwi text (the real 2026-12-05 strings for the three test augments).
        texts: HashMap<i64, String>,
        /// The card-text record; `None` confirms every style in the edits as its cards read in `texts`.
        confirmed: Option<card_text::Record>,
    }

    fn cd(q: f64, w: f64, e: f64) -> Cooldowns {
        Cooldowns { q: vec![q; 5], w: vec![w; 5], e: vec![e; 5], r: vec![100.0; 3] }
    }

    /// Cooldowns by rank, Q, W and E, from Data Dragon (16.23).
    fn ranked(q: [f64; 5], w: [f64; 5], e: [f64; 5]) -> Cooldowns {
        Cooldowns { q: q.to_vec(), w: w.to_vec(), e: e.to_vec(), r: vec![120.0, 100.0, 80.0] }
    }

    fn fixture() -> Fixture {
        let roles = |r: &[&str]| r.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        Fixture {
            pack: DataPack::from_json(PACK).unwrap(),
            roles: BTreeMap::from([
                (1, roles(&["mage"])),
                (12, roles(&["tank", "support"])),
                (21, roles(&["marksman"])),
                (50, roles(&["mage", "support"])),
                (62, roles(&["fighter", "tank"])),
                (122, roles(&["fighter", "tank"])),
                (126, roles(&["fighter", "marksman"])),
            ]),
            cooldowns: BTreeMap::from([
                (1, cd(4.0, 8.0, 14.0)),
                (12, ranked([14.0, 13.0, 12.0, 11.0, 10.0], [14.0, 13.0, 12.0, 11.0, 10.0], [12.0; 5])),
                (21, cd(7.0, 12.0, 14.0)),
                (
                    50,
                    ranked(
                        [7.0, 6.0, 5.0, 4.0, 3.0],
                        [20.0, 19.0, 18.0, 17.0, 16.0],
                        [12.0, 11.5, 11.0, 10.5, 10.0],
                    ),
                ),
                (122, ranked([9.0, 7.75, 6.5, 5.25, 4.0], [5.0; 5], [26.0, 23.5, 21.0, 18.5, 16.0])),
                (126, cd(4.0, 6.0, 8.0)),
            ]),
            values: HashMap::from([
                (2087, BTreeMap::from([("RefundPercent".to_string(), 0.3)])),
                (1068, BTreeMap::from([("AbilityHaste".to_string(), 60.0)])),
                (
                    1388,
                    BTreeMap::from([("StartingHaste".to_string(), 60.0), ("HastePerStack".to_string(), 3.0)]),
                ),
            ]),
            items: Items::parse(ITEMS_SAMPLE).unwrap(),
            core_builds: BTreeMap::from([(1, vec![3118, 4629, 3161, 9999])]),
            wod: BTreeMap::new(),
            best: crate::arammeta::Picks::default(),
            main_build: BTreeMap::new(),
            builds: BTreeMap::new(),
            cards: BTreeMap::new(),
            paths: BTreeMap::new(),
            fourth: BTreeMap::new(),
            fallback_paths: BTreeMap::new(),
            starts: BTreeMap::new(),
            texts: HashMap::from([
                (1068, "Gain @AbilityHaste@ Ability Haste.".to_string()),
                (
                    1388,
                    "Gain @StartingHaste@ Ability Haste, plus @HastePerStack@ Ability Haste per takedown."
                        .to_string(),
                ),
                (
                    2087,
                    "Casting a spell refunds another random spell's cost by @RefundPercent*100@% of the \
                     original spell's Cooldown."
                        .to_string(),
                ),
            ]),
            confirmed: None,
        }
    }

    fn run(edits: &str, previous: Option<&str>) -> Result<Built, String> {
        run_auto(edits, previous, &Auto::default())
    }

    fn run_auto(edits: &str, previous: Option<&str>, auto: &Auto) -> Result<Built, String> {
        run_with(edits, previous, auto, BTreeMap::new())
    }

    fn run_with(
        edits: &str,
        previous: Option<&str>,
        auto: &Auto,
        main_build: BTreeMap<i64, Family>,
    ) -> Result<Built, String> {
        run_fixture(edits, previous, auto, &Fixture { main_build, ..fixture() })
    }

    fn run_fixture(edits: &str, previous: Option<&str>, auto: &Auto, f: &Fixture) -> Result<Built, String> {
        let edits = load_edits(edits)?;
        let record = f.confirmed.clone().unwrap_or_else(|| confirm_all(&edits, &f.pack, &f.texts));
        let spells = BTreeMap::from([(4, "Flash".to_string()), (32, "Mark".to_string())]);
        let game = GameData {
            pack: &f.pack,
            patch: "16.23",
            roles: &f.roles,
            cooldowns: &f.cooldowns,
            values: &f.values,
            items: &f.items,
            spells: &spells,
            core_builds: &f.core_builds,
            wod: &f.wod,
            best: &f.best,
            main_build: &f.main_build,
            builds: &f.builds,
            cards: &f.cards,
            paths: &f.paths,
            fourth: &f.fourth,
            fallback_paths: &f.fallback_paths,
            starts: &f.starts,
            texts: &f.texts,
            card_text: &record,
            auto,
        };
        build(&edits, &game, previous)
    }

    /// A record that confirms every style in `edits` as its cards read in `texts` (a style whose
    /// names don't resolve is left out; the build then reports the name).
    fn confirm_all(edits: &Edits, pack: &DataPack, texts: &HashMap<i64, String>) -> card_text::Record {
        let mut r = card_text::Record::default();
        for e in &edits.styles {
            if let Ok((core, support)) = member_ids(e, pack) {
                let members: Vec<i64> = core.into_iter().chain(support).collect();
                if let Ok(entry) = card_text::entry(&members, texts, pack) {
                    r.confirmed.insert(e.id.clone(), entry);
                }
            }
        }
        r
    }

    #[test]
    fn a_style_whose_cards_read_differently_ships_its_card_names_without_its_why() {
        let edits = with_field(r#""why": "Each refund lands on the loop""#);
        let confirmed = confirm_all(&load_edits(&edits).unwrap(), &fixture().pack, &fixture().texts);
        let on = |texts: HashMap<i64, String>, record: card_text::Record| {
            let f = Fixture { texts, confirmed: Some(record), ..fixture() };
            run_fixture(&edits, None, &Auto::default(), &f).unwrap()
        };
        let built = on(fixture().texts, confirmed.clone());
        let s = &built.styles.styles[0];
        assert_eq!(
            (s.play.as_str(), s.why.as_str()),
            ("Alternate your two loop spells; keep the others ready.", "Each refund lands on the loop")
        );
        assert!(built.held.is_empty());
        let mut texts = fixture().texts;
        texts.insert(1068, "Gain @AbilityHaste@ Ability Haste and a shield.".into());
        let built = on(texts, confirmed);
        let s = &built.styles.styles[0];
        assert_eq!((s.play.as_str(), s.why.as_str()), ("Archmage, then Recursion, Infinite Recursion", ""));
        assert_eq!(built.held.len(), 1);
        assert_eq!(
            card_text::line(&built.held[0]),
            "Card text changed: archmage-loop (Recursion); its tip is held"
        );
        // Never confirmed: held too, and the list still loads (the build checks that).
        let built = on(fixture().texts, card_text::Record::default());
        assert_eq!(built.styles.styles[0].play, "Archmage, then Recursion, Infinite Recursion");
    }

    #[test]
    fn auto_entries_are_never_held() {
        let auto =
            Auto { styles: vec![auto_entry("auto-annie-archmage", 1, vec![2087, 1068])], ..Auto::default() };
        let f = Fixture { confirmed: Some(card_text::Record::default()), ..fixture() };
        let built = run_fixture(EDITS, None, &auto, &f).unwrap();
        assert_eq!(built.held.iter().map(|h| h.style.as_str()).collect::<Vec<_>>(), vec!["archmage-loop"]);
        assert_eq!(built.styles.style("auto-annie-archmage").unwrap().play, "");
    }

    fn auto_entry(id: &str, champion: i64, core: Vec<i64>) -> Style {
        Style {
            id: id.into(),
            name: "Archmage chain".into(),
            kind: Kind::Champion,
            roles: vec![],
            champions: vec![champion],
            skip: vec![],
            full: core.len() as u32,
            core,
            support: vec![],
            play: String::new(),
            items: StyleItems::default(),
            champion_items: BTreeMap::new(),
            goal: None,
            targets: BTreeMap::new(),
            source: Source::Auto,
            fun: false,
            why: String::new(),
        }
    }

    #[test]
    fn fun_and_why_reach_the_list_and_a_style_without_them_has_neither() {
        let built = run(&with_field(r#""fun": true, "why": "Each refund lands on the loop""#), None).unwrap();
        let s = &built.styles.styles[0];
        assert!(s.fun);
        assert_eq!(s.why, "Each refund lands on the loop");
        assert!(built.json.contains(r#""fun": true"#) && built.json.contains(r#""why": "Each refund"#));
        // Each on its own.
        let fun = &run(&with_field(r#""fun": true"#), None).unwrap().styles.styles[0];
        assert!(fun.fun && fun.why.is_empty());
        let why =
            &run(&with_field(r#""why": "Each refund lands on the loop""#), None).unwrap().styles.styles[0];
        assert!(!why.fun && why.why == "Each refund lands on the loop");
        let plain = run(EDITS, None).unwrap();
        assert!(!plain.styles.styles[0].fun && plain.styles.styles[0].why.is_empty());
        assert!(!plain.json.contains(r#""fun""#) && !plain.json.contains(r#""why""#));
    }

    #[test]
    fn a_why_or_play_that_quotes_a_number_or_says_what_to_take_is_an_error() {
        let long = format!(r#""why": "{}""#, "a".repeat(121));
        let cases = [
            (long.as_str(), "why is 121 characters, over 120"),
            (r#""why": "Blade Waltz strikes up to 8 times""#, "why has a digit"),
            (r#""why": "Most of it as % health""#, "why has a %"),
            (r#""why": "Pick the haste when you can""#, "why tells the player what to take"),
            (r#""why": "Choose haste over damage""#, "why tells the player what to take"),
            (r#""why": "You must take the refund""#, "why tells the player what to take"),
            (r#""why": "ALWAYS TAKE the loop""#, "why tells the player what to take"),
            (r#""why": "A must-take for loop mages""#, "why tells the player what to take"),
        ];
        for (field, want) in cases {
            let err = run(&with_field(field), None).err().expect("an error");
            assert!(err.starts_with("style archmage-loop: ") && err.contains(want), "{field}: {err}");
        }
        let err =
            run(&with_field(r#""why": "Blade Waltz strikes up to 8 times""#), None).err().expect("an error");
        assert_eq!(err, r#"style archmage-loop: why has a digit: "Blade Waltz strikes up to 8 times""#);
        let digit = EDITS.replace("keep the others ready.", "keep the other 2 ready.");
        assert!(run(&digit, None).err().expect("an error").contains("play has a digit"));
        // At the limit, counted in characters, and words that only contain a pick word, pass.
        let edge = format!(r#""why": "{}""#, "é".repeat(120));
        assert!(run(&with_field(&edge), None).is_ok());
        assert!(run(&with_field(r#""why": "Each refund lands on the spell you picked""#), None).is_ok());
    }

    /// The fixture with Annie's (1) tiers for Recursion, Infinite Recursion and Archmage.
    fn annie_tiers(letters: &str) -> Fixture {
        let mut f = fixture();
        f.pack.tiers.insert(1, letters.into());
        f
    }

    #[test]
    fn a_hand_style_whose_champions_are_never_offered_its_cards_is_flagged() {
        let edits = r#"{"styles": [{"id": "annie-haste", "name": "Haste Annie", "kind": "champion",
            "champions": ["Annie", "Alistar"], "core": ["Recursion", "Archmage"],
            "support": ["Infinite Recursion"], "play": "Stack haste early."}]}"#;
        let run_on = |f: &Fixture| run_fixture(edits, None, &Auto::default(), f);
        // Every card offered: no lines.
        assert!(run_on(&fixture()).unwrap().offered.is_empty());
        // Annie is never offered Archmage (a core card) or Infinite Recursion (support): a line each.
        let built = run_on(&annie_tiers("B--")).unwrap();
        assert_eq!(
            built.offered,
            vec![
                "style annie-haste: Annie is never offered Archmage, a core card",
                "style annie-haste: Annie is never offered Infinite Recursion, a support card",
            ]
        );
        // Neither champion is offered any core card: the style can't start, an error.
        let mut f = annie_tiers("-B-");
        f.pack.tiers.insert(12, "-B-".into());
        let err = run_on(&f).err().expect("an error");
        assert_eq!(err, "style annie-haste: no champion it names is offered any of its core cards");
        // One of them is offered one core card: it can start, so lines only.
        f.pack.tiers.insert(12, "BB-".into());
        assert_eq!(run_on(&f).unwrap().offered.len(), 3, "Annie: both core cards; Alistar: Archmage");
        // A support card alone never offered: lines, never an error.
        let mut f = annie_tiers("B-B");
        f.pack.tiers.insert(12, "B-B".into());
        assert_eq!(
            run_on(&f).unwrap().offered,
            vec![
                "style annie-haste: Annie is never offered Infinite Recursion, a support card",
                "style annie-haste: Alistar is never offered Infinite Recursion, a support card",
            ]
        );
        // Every champion it names skipped: one line.
        let skipped = edits.replace(
            r#""play": "Stack haste early.""#,
            r#""play": "Stack haste early.", "overrides": {"Annie": {"skip": true}, "Alistar": {"skip": true}}"#,
        );
        let built = run_fixture(&skipped, None, &Auto::default(), &fixture()).unwrap();
        assert_eq!(built.offered, vec!["style annie-haste: every champion it names is skipped"]);
    }

    #[test]
    fn a_generic_style_gets_one_count_of_its_suiting_champions_offered_every_core_card() {
        // archmage-loop suits mages, tanks and marksmen except Wukong: Annie, Alistar, Miss Fortune,
        // Swain, Darius, Jayce.
        let built = run(EDITS, None).unwrap();
        assert_eq!(
            built.offered,
            vec!["style archmage-loop: 6 of 6 suiting champions are offered every core card"]
        );
        let mut f = annie_tiers("BB-");
        f.pack.tiers.remove(&12); // Alistar has no tier row: not counted
        let built = run_fixture(EDITS, None, &Auto::default(), &f).unwrap();
        assert_eq!(
            built.offered,
            vec!["style archmage-loop: 4 of 5 suiting champions are offered every core card"]
        );
        // A champion it names also gets its own line.
        let named =
            run_fixture(&with_field(r#""champions": ["Annie"]"#), None, &Auto::default(), &f).unwrap();
        assert_eq!(
            named.offered,
            vec![
                "style archmage-loop: 4 of 5 suiting champions are offered every core card",
                "style archmage-loop: Annie is never offered Archmage, a core card",
            ]
        );
        // No champion it suits is offered Archmage: no one can start it, an error.
        let mut f = fixture();
        for t in f.pack.tiers.values_mut() {
            *t = "BB-".into();
        }
        let err = run_fixture(EDITS, None, &Auto::default(), &f).err().expect("an error");
        assert_eq!(err, "style archmage-loop: no champion it suits is offered any of its core cards");
    }

    #[test]
    fn damage_follows_the_main_build_then_the_core_build() {
        let damage = |main: &[(i64, Family)]| {
            let built = run_with(EDITS, None, &Auto::default(), main.iter().copied().collect()).unwrap();
            (built.styles.champions[&1].damage, built.styles.champions[&122].damage)
        };
        // Annie's core items are mostly AP and Darius has no core build (a fighter: AD).
        assert_eq!(damage(&[]), (Damage::Ap, Damage::Ad));
        assert_eq!(damage(&[(1, Family::Ad), (122, Family::Ap)]), (Damage::Ad, Damage::Ap));
        for unsure in [Family::Tank, Family::Mix] {
            assert_eq!(damage(&[(1, unsure), (122, unsure)]), (Damage::Ap, Damage::Ad), "{unsure:?}");
        }
    }

    /// Items with gold and a recipe, under the names `EDITS` uses: Malignance (3118) from Lost
    /// Chapter (3802), Cosmic Drive (4629), Spear of Shojin (3161), Ionian Boots (3158) and Twin
    /// (7050), a 1500-gold item.
    const BUILD_ITEMS: &str = r#"{"data": {
      "3118": {"name": "Malignance", "maps": {"12": true}, "gold": {"purchasable": true, "total": 2700},
               "from": ["3802"], "stats": {"FlatMagicDamageMod": 90}},
      "3802": {"name": "Lost Chapter", "maps": {"12": true}, "gold": {"purchasable": true, "total": 1200}},
      "4629": {"name": "Cosmic Drive", "maps": {"12": true}, "gold": {"purchasable": true, "total": 3000}},
      "3161": {"name": "Spear of Shojin", "maps": {"12": true}, "gold": {"purchasable": true, "total": 3100}},
      "3158": {"name": "Ionian Boots of Lucidity", "maps": {"12": true},
               "gold": {"purchasable": true, "total": 900}, "tags": ["Boots"]},
      "7050": {"name": "Twin", "maps": {"12": true}, "gold": {"purchasable": true, "total": 1500}}
    }}"#;

    /// Annie (1) with an AP build that names boots and an unknown item, and an AD build of only an
    /// unknown item; a card leans to each.
    fn with_builds() -> Fixture {
        use augur_core::styles::Family::{Ad, Ap};
        let build = |family, items: &[i64], next: &[i64], sets: &[&[i64]]| crate::builds::Build {
            family,
            keys: vec![],
            items: items.to_vec(),
            next: next.to_vec(),
            sets: sets.iter().map(|s| s.to_vec()).collect(),
            linked: vec![],
            starters: vec![],
        };
        let annie = ChampionBuilds {
            builds: vec![
                build(Ap, &[3118, 4629], &[3158, 9999, 3161], &[&[3118, 4629], &[3118, 7050], &[9999]]),
                build(Ad, &[9999], &[], &[]),
            ],
            ..ChampionBuilds::default()
        };
        Fixture {
            items: Items::parse(BUILD_ITEMS).unwrap(),
            builds: BTreeMap::from([(1, annie)]),
            cards: BTreeMap::from([(1, vec![vec![1068], vec![1388]])]),
            ..fixture()
        }
    }

    #[test]
    fn the_starts_ship_while_their_first_path_is_the_list_s_and_each_set_only_whole() {
        // `with_builds` sells (BUILD_ITEMS) Malignance, Cosmic Drive and Spear of Shojin as finished items,
        // and Lost Chapter as a part and Ionian Boots as boots; 9999 isn't sold. Doran's Ring is sold and
        // only the start holds it, so only the starts can name it.
        let path = ItemPath { items: [3118, 4629, 3161], lift: 15 };
        let sets = vec![
            StartSet { items: vec![1056, 3158], lift: 4 },
            StartSet { items: vec![3802, 9999], lift: 30 },
        ];
        let mut sample: serde_json::Value = serde_json::from_str(BUILD_ITEMS).unwrap();
        sample["data"].as_object_mut().unwrap().insert(
            "1056".into(),
            serde_json::json!({"name": "Doran's Ring", "maps": {"12": true},
                               "gold": {"purchasable": true, "total": 400}}),
        );
        let mut f = Fixture { items: Items::parse(&sample.to_string()).unwrap(), ..with_builds() };
        f.paths = BTreeMap::from([(1, vec![path])]);
        f.starts = BTreeMap::from([(1, Starts { on_path: true, sets: sets.clone() })]);
        let s = run_fixture(EDITS, None, &Auto::default(), &f).unwrap().styles;
        assert_eq!(s.champions[&1].starts, vec![sets[0].clone()], "9999 isn't sold: that set goes");
        assert_eq!(s.items[&1056], "Doran's Ring", "a start's items are named");
        // The list's first path is no longer the digest's (one item isn't sold): the starts don't follow it.
        f.paths = BTreeMap::from([(1, vec![ItemPath { items: [3118, 4629, 9999], lift: 20 }, path])]);
        let s = run_fixture(EDITS, None, &Auto::default(), &f).unwrap().styles;
        assert!(s.champions[&1].starts.is_empty());
        // From the main build's routes, they don't depend on the path.
        f.starts.get_mut(&1).unwrap().on_path = false;
        let s = run_fixture(EDITS, None, &Auto::default(), &f).unwrap().styles;
        assert_eq!(s.champions[&1].starts, vec![sets[0].clone()]);
    }

    #[test]
    fn a_built_list_that_loses_an_entry_on_load_doesnt_load_cleanly() {
        let shipped = include_str!("../../../data/styles.json");
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let (list, _) = StylePack::from_json(shipped).unwrap();
        assert_eq!(loads_cleanly(&file_text(&list), &list, &pack), Ok(()), "the shipped list");
        // A path written in a shape the loader can't read, lost from the file and the list alike.
        let mut v: serde_json::Value = serde_json::from_str(shipped).unwrap();
        let (id, champion) = v["champions"]
            .as_object_mut()
            .unwrap()
            .iter_mut()
            .find(|(_, c)| c["paths"].as_array().is_some_and(|p| !p.is_empty()))
            .expect("a champion with paths");
        let id = id.clone();
        champion["paths"][0] = "3118".into();
        let json = v.to_string();
        let (lossy, _) = StylePack::from_json(&json).unwrap();
        let e = loads_cleanly(&json, &lossy, &pack).unwrap_err();
        let want = format!(
            "the built list doesn't load cleanly: champion {id}: 1 item path(s) dropped (unreadable)"
        );
        assert_eq!(e, want);
    }

    #[test]
    fn builds_bring_their_item_names_gold_and_parts() {
        let built = run_fixture(EDITS, None, &Auto::default(), &with_builds()).unwrap();
        let s = &built.styles;
        let ap = BuildOption {
            family: augur_core::styles::Family::Ap,
            items: vec![3118, 4629],
            next: vec![3161],
            sets: vec![vec![3118, 4629], vec![3118, 7050]],
            cards: vec![],
            starters: vec![],
        };
        assert_eq!(
            s.champions[&1].builds,
            vec![ap],
            "no boots or unknown items, no build left empty, and a lone build has no cards"
        );
        assert!(s.champions[&122].builds.is_empty(), "none in the digest, none in the list");
        assert_eq!(s.items[&7050], "Twin", "a set's items are named too");
        assert_eq!(
            s.item_gold,
            BTreeMap::from([(3118, 2700), (3161, 3100), (3802, 1200), (4629, 3000)]),
            "finished items and their parts; Twin is neither"
        );
        assert_eq!(s.parts, BTreeMap::from([(3802, vec![3118])]));
    }

    #[test]
    fn every_part_is_named_so_a_destiny_start_can_show_it() {
        // Lost Chapter (3802) is Malignance's part and no list holds it.
        let f = with_builds();
        let s = run_fixture(EDITS, None, &Auto::default(), &f).unwrap().styles;
        assert!(!s.parts.is_empty());
        for id in s.parts.keys() {
            assert_eq!(s.items.get(id), Some(&f.items.by_id[id].name), "part {id} is named");
        }
        assert_eq!(s.items[&3802], "Lost Chapter");
    }

    #[test]
    fn wod_items_keep_finished_ones_the_abyss_sells_up_to_three_with_their_names_and_gold() {
        // Stormsurge is in no build: the list still names it and has its gold. Twin (7050) costs
        // 1,500, and 9999 isn't sold.
        let mut sample: serde_json::Value = serde_json::from_str(BUILD_ITEMS).unwrap();
        sample["data"].as_object_mut().unwrap().insert(
            "4646".into(),
            serde_json::json!({"name": "Stormsurge", "maps": {"12": true},
                               "gold": {"purchasable": true, "total": 2800}}),
        );
        let row = |item, games| crate::wod::Row { item, games, wins: None };
        let f = Fixture {
            items: Items::parse(&sample.to_string()).unwrap(),
            wod: BTreeMap::from([
                (
                    1,
                    vec![
                        row(9999, 50_000),
                        row(7050, 30_000),
                        row(4629, 20_000),
                        row(3118, 15_000),
                        row(3161, 12_000),
                        row(4646, 11_000),
                    ],
                ),
                (12, vec![row(4646, 3_000)]),
            ]),
            ..with_builds()
        };
        let built = run_fixture(EDITS, None, &Auto::default(), &f).unwrap();
        let s = &built.styles;
        assert_eq!(
            s.champions[&1].wod,
            vec![4629, 3118, 3161],
            "no unsold or unfinished item, and three at most"
        );
        assert_eq!(s.champions[&12].wod, vec![4646]);
        assert!(s.champions[&122].wod.is_empty(), "no rows, none");
        assert_eq!(s.items[&4646], "Stormsurge");
        assert_eq!(s.item_gold.get(&4646), Some(&2800), "a finished item you may own first");
        assert!(built.json.contains(r#""wod": [4629, 3118, 3161]"#), "{}", built.json);
    }

    fn picks(list: &[(i64, crate::arammeta::Pick)]) -> crate::arammeta::Picks {
        crate::arammeta::Picks { by_champion: list.iter().copied().collect(), ..Default::default() }
    }

    #[test]
    fn destiny_shows_aramhex_s_most_built_then_arammeta_s_pick_each_with_aramhex_s_rate_or_none() {
        let mut sample: serde_json::Value = serde_json::from_str(BUILD_ITEMS).unwrap();
        let data = sample["data"].as_object_mut().unwrap();
        data.insert(
            "4646".into(),
            serde_json::json!({"name": "Stormsurge", "maps": {"12": true},
                               "gold": {"purchasable": true, "total": 2800}}),
        );
        data.insert(
            "3065".into(),
            serde_json::json!({"name": "Spirit Visage", "maps": {"12": true}, "from": ["3802"],
                               "gold": {"purchasable": true, "total": 2700}}),
        );
        let row = |item, games, wins| crate::wod::Row { item, games, wins: Some(wins) };
        let pick = |item, pick| crate::arammeta::Pick { item, pick };
        let d = |id, rate, built, best| DestinyItem { id, rate, built, best };
        let f = Fixture {
            items: Items::parse(&sample.to_string()).unwrap(),
            wod: BTreeMap::from([
                (1, vec![row(4629, 20_000, 11_000), row(3118, 15_000, 8_000)]),
                (12, vec![row(4646, 3_000, 1_500)]),
                (21, vec![crate::wod::Row { item: 3118, games: 2_000, wins: None }]),
            ]),
            best: picks(&[
                (1, pick(3118, 0.5)),
                (12, pick(4646, 0.9)),
                (21, pick(3118, 0.4)),
                (122, pick(3065, 0.3)),
            ]),
            ..with_builds()
        };
        let built = run_fixture(EDITS, None, &Auto::default(), &f).unwrap();
        let c = &built.styles.champions;
        assert_eq!(
            c[&1].destiny,
            vec![d(4629, Some(5500), true, false), d(3118, Some(5333), false, true)],
            "AramHex's rate for the pick too, since AramHex has a row for it"
        );
        assert_eq!(c[&12].destiny, vec![d(4646, Some(5000), true, true)], "the same item: one entry");
        assert_eq!(
            c[&21].destiny,
            vec![d(3118, None, true, true)],
            "the same item, AramHex's row without wins: no rate, never AramMeta's"
        );
        assert_eq!(
            c[&122].destiny,
            vec![d(3065, None, false, true)],
            "no AramHex row: the pick shows without a rate"
        );
        assert_eq!(
            built.styles.items.get(&3065).map(String::as_str),
            Some("Spirit Visage"),
            "only destiny names it"
        );
        assert_eq!(built.styles.item_gold.get(&3065), Some(&2700));
        assert!(
            built.styles.parts.get(&3802).is_some_and(|v| v.contains(&3065)),
            "a pick only Destiny shows still brings its parts: {:?}",
            built.styles.parts
        );
        assert_eq!(c[&1].wod, vec![4629, 3118], "wod as before");
        assert_eq!(
            built.destiny_line,
            "Destiny: 4 champions; AramMeta's pick shows for 4 (2 the same item as AramHex's); \
             rates AramHex 3, none 2; left out: under 0.2: 0, not sold: 0"
        );
    }

    #[test]
    fn a_thin_or_unsold_pick_leaves_aramhex_s_item_alone() {
        let row = |item, games, wins| crate::wod::Row { item, games, wins: Some(wins) };
        let pick = |item, pick| crate::arammeta::Pick { item, pick };
        let f = Fixture {
            wod: BTreeMap::from([
                (1, vec![row(4629, 20_000, 11_000)]),
                (12, vec![row(3118, 3_000, 1_500)]),
                (122, vec![crate::wod::Row { item: 3161, games: 2_000, wins: None }]),
            ]),
            best: picks(&[(1, pick(3161, 0.19)), (12, pick(9999, 0.9))]),
            ..with_builds()
        };
        let built = run_fixture(EDITS, None, &Auto::default(), &f).unwrap();
        let ids = |id: i64| built.styles.champions[&id].destiny.iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(
            (ids(1), ids(12)),
            (vec![4629], vec![3118]),
            "under the floor; not an item the Abyss sells"
        );
        assert_eq!(
            built.styles.champions[&122].destiny[0].rate, None,
            "a row without wins: no rate, never 0 %"
        );
        let line = &built.destiny_line;
        assert!(line.contains("under 0.2: 1") && line.contains("not sold: 1"), "{line}");
    }

    #[test]
    fn paths_come_from_aramkit_else_aramhex_and_bring_their_item_names() {
        // Stormsurge is only on Alistar's AramHex path and Spirit Visage only a 4th item: the list
        // names both. Annie's second ARAMKit path holds an item this patch doesn't sell (9999), and
        // champion 122's only ARAMKit path does, so AramHex's takes its place.
        let mut sample: serde_json::Value = serde_json::from_str(BUILD_ITEMS).unwrap();
        let data = sample["data"].as_object_mut().unwrap();
        for (id, name, gold) in [("4646", "Stormsurge", 2800), ("3065", "Spirit Visage", 2900)] {
            let item = serde_json::json!({"name": name, "maps": {"12": true}, "gold": {"purchasable": true, "total": gold}});
            data.insert(id.into(), item);
        }
        let path = |items, lift| ItemPath { items, lift };
        let f = Fixture {
            items: Items::parse(&sample.to_string()).unwrap(),
            paths: BTreeMap::from([
                (1, vec![path([3118, 4629, 3161], 34), path([3118, 9999, 3161], 20)]),
                (122, vec![path([3118, 9999, 3161], 40)]),
            ]),
            fourth: BTreeMap::from([
                (1, vec![FourthItem { id: 7050, lift: 30 }, FourthItem { id: 3161, lift: 12 }]),
                (12, vec![FourthItem { id: 3065, lift: 5 }]),
            ]),
            fallback_paths: BTreeMap::from([
                (1, vec![path([4629, 3118, 3161], 50)]),
                (12, vec![path([4646, 3161, 3118], -3)]),
                (122, vec![path([4629, 3118, 3161], 15)]),
            ]),
            ..with_builds()
        };
        let built = run_fixture(EDITS, None, &Auto::default(), &f).unwrap();
        let s = &built.styles;
        assert_eq!(s.champions[&1].paths, vec![path([3118, 4629, 3161], 34)], "ARAMKit's, still sold");
        assert_eq!(s.champions[&1].fourth, vec![FourthItem { id: 3161, lift: 12 }], "Twin isn't finished");
        assert_eq!(s.champions[&12].paths, vec![path([4646, 3161, 3118], -3)], "AramHex stands in");
        assert_eq!(
            s.champions[&12].fourth,
            vec![FourthItem { id: 3065, lift: 5 }],
            "and ARAMKit's 4th items"
        );
        assert_eq!(
            s.champions[&122].paths,
            vec![path([4629, 3118, 3161], 15)],
            "its ARAMKit path isn't sold"
        );
        assert!(s.champions[&122].fourth.is_empty());
        assert_eq!(built.fallback, BTreeSet::from([12, 122]));
        assert_eq!((s.items[&4646].as_str(), s.items[&3065].as_str()), ("Stormsurge", "Spirit Visage"));
        assert!(
            built.json.contains("[3118, 4629, 3161, 34]") && built.json.contains("[3065, 5]"),
            "{}",
            built.json
        );
    }

    #[test]
    fn every_finished_item_the_abyss_sells_has_its_gold_but_only_listed_ones_bring_parts() {
        // Spirit Visage, made from Kindlegem, is in no build and no Weapon of Destiny list.
        // Guardian Angel isn't sold on the Abyss.
        let mut sample: serde_json::Value = serde_json::from_str(BUILD_ITEMS).unwrap();
        let data = sample["data"].as_object_mut().unwrap();
        let item = |name: &str, abyss: bool, gold: u32, from: &[&str]| {
            serde_json::json!({"name": name, "maps": {"12": abyss}, "from": from,
                               "gold": {"purchasable": true, "total": gold}})
        };
        data.insert("3065".into(), item("Spirit Visage", true, 2900, &["3067"]));
        data.insert("3067".into(), item("Kindlegem", true, 800, &[]));
        data.insert("3026".into(), item("Guardian Angel", false, 3200, &[]));
        let f = Fixture { items: Items::parse(&sample.to_string()).unwrap(), ..with_builds() };
        let s = run_fixture(EDITS, None, &Auto::default(), &f).unwrap().styles;
        assert_eq!(
            s.item_gold,
            BTreeMap::from([(3065, 2900), (3118, 2700), (3161, 3100), (3802, 1200), (4629, 3000)]),
            "every finished item, listed or not; no boots, none off the Abyss, no unlisted item's part"
        );
        assert_eq!(s.parts, BTreeMap::from([(3802, vec![3118])]), "parts only of listed items");
        assert!(!s.items.contains_key(&3065), "gold only: nothing names it");
        assert!(!s.items.contains_key(&3067), "no unlisted item's part is named");
    }

    #[test]
    fn starting_items_keep_their_repeats_and_names_and_go_whole_when_one_is_not_sold() {
        let mut sample: serde_json::Value = serde_json::from_str(BUILD_ITEMS).unwrap();
        let data = sample["data"].as_object_mut().unwrap();
        let sold = |name: &str, gold: u32| {
            serde_json::json!({"name": name, "maps": {"12": true},
                               "gold": {"purchasable": true, "total": gold}})
        };
        data.insert("2003".into(), sold("Health Potion", 50));
        data.insert("1055".into(), sold("Doran's Blade", 450));
        let mut f = Fixture { items: Items::parse(&sample.to_string()).unwrap(), ..with_builds() };
        let annie = &mut f.builds.get_mut(&1).unwrap().builds;
        annie[0].starters = vec![3158, 2003, 2003, 1055];
        annie[1].items = vec![3161];
        annie[1].starters = vec![1055, 9999];
        let built = run_fixture(EDITS, None, &Auto::default(), &f).unwrap();
        let s = &built.styles;
        let builds = &s.champions[&1].builds;
        assert_eq!(builds[0].starters, vec![3158, 2003, 2003, 1055], "boots stay in the start");
        assert!(builds[1].starters.is_empty(), "9999 isn't sold any more: no start in part");
        assert_eq!((s.items[&2003].as_str(), s.items[&1055].as_str()), ("Health Potion", "Doran's Blade"));
        assert!(!s.item_gold.contains_key(&1055), "a starting item is no finished item");
        assert_eq!(s.items[&3158], "Ionian Boots of Lucidity", "starting boots are named");
        assert!(!s.item_gold.contains_key(&3158), "and have no gold of their own");
        assert!(built.json.contains(r#""starters": [3158, 2003, 2003, 1055]"#), "{}", built.json);
    }

    #[test]
    fn cards_stay_only_on_champions_with_two_or_more_builds_and_repeated_sets_are_dropped() {
        // 9998 and 9999 aren't sold. The second set, after dropping them, repeats the first.
        let mut f = with_builds();
        f.builds.get_mut(&1).unwrap().builds[0].sets =
            vec![vec![3118, 4629, 9999], vec![3118, 4629, 9998], vec![3118, 7050]];
        f.builds.get_mut(&1).unwrap().builds[1].items = vec![3161];
        let built = run_fixture(EDITS, None, &Auto::default(), &f).unwrap();
        let builds = &built.styles.champions[&1].builds;
        assert_eq!(builds.len(), 2);
        assert_eq!(builds[0].sets, vec![vec![3118, 4629], vec![3118, 7050]]);
        assert_eq!((&builds[0].cards, &builds[1].cards), (&vec![1068], &vec![1388]));
        // The second build loses every item: one build is left, with no cards.
        f.builds.get_mut(&1).unwrap().builds[1].items = vec![9999];
        let built = run_fixture(EDITS, None, &Auto::default(), &f).unwrap();
        let builds = &built.styles.champions[&1].builds;
        assert_eq!(builds.len(), 1);
        assert!(builds[0].cards.is_empty());
    }

    #[test]
    fn the_file_keeps_each_list_of_plain_values_on_one_line() {
        let built = run_fixture(EDITS, None, &Auto::default(), &with_builds()).unwrap();
        let json = &built.json;
        for want in [
            r#""support": [1068, 1388]"#,
            r#""roles": ["mage", "tank", "marksman"]"#,
            r#""items": [3118, 4629]"#,
        ] {
            assert!(json.contains(want), "{want} in {json}");
        }
        assert!(json.lines().any(|l| l.trim() == "[3118, 7050]"), "a list of lists keeps a line each");
        assert!(json.ends_with("}\n") && json.len() < built.styles.to_json().len());
        assert_eq!(StylePack::from_json(json).unwrap().0, built.styles);
        let mut odd = built.styles.clone();
        odd.champions.get_mut(&1).unwrap().roles.push(r#"a "quoted", role"#.into());
        let text = file_text(&odd);
        assert!(text.contains(r#""roles": ["mage", "a \"quoted\", role"]"#), "{text}");
        assert_eq!(StylePack::from_json(&text).unwrap().0, odd);
    }

    #[test]
    fn a_hand_fix_that_no_longer_matches_its_auto_entry_is_logged() {
        let auto =
            Auto { styles: vec![auto_entry("auto-annie-recursion", 1, vec![1068, 1388])], ..Auto::default() };
        let edits = r#"{"styles": [{"id": "auto-annie-recursion", "name": "Recursion chain", "kind": "champion",
            "champions": ["Annie"], "core": ["Recursion", "Archmage"], "play": "Stack haste early."}]}"#;
        let built = run_auto(edits, None, &auto).unwrap();
        assert_eq!(built.log.len(), 1, "{:?}", built.log);
        assert!(built.log[0].contains("shares 1 augment(s)"), "{:?}", built.log);
        let matching = edits.replace(r#""Archmage""#, r#""Infinite Recursion""#);
        assert!(run_auto(&matching, None, &auto).unwrap().log.is_empty());
    }

    #[test]
    fn auto_entries_follow_the_hand_entries_and_hand_edits_win() {
        let auto = Auto {
            styles: vec![
                auto_entry("auto-annie-archmage", 1, vec![2087, 1068]),
                auto_entry("auto-annie-recursion", 1, vec![1068, 1388]),
                auto_entry("auto-alistar-archmage", 12, vec![2087, 1388]),
            ],
            traps: BTreeMap::from([(12, vec![2087])]),
            ..Auto::default()
        };
        let edits = EDITS
            .replacen("{\n", "{\"skip_auto\": [\"auto-alistar-archmage\", \"auto-gone\"],\n", 1)
            .replace(
                r#""styles": [{"#,
                r#""styles": [{"id": "auto-annie-recursion", "name": "Recursion chain", "kind": "champion",
                  "champions": ["Annie"], "core": ["Recursion", "Infinite Recursion"], "full": 2,
                  "play": "Stack haste early."},
                 {"id": "auto-annie-old", "name": "Old", "kind": "champion", "champions": ["Annie"],
                  "core": ["Recursion"], "play": "x"}, {"#,
            );
        let built = run_auto(&edits, None, &auto).unwrap();
        let ids: Vec<&str> = built.styles.styles.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["auto-annie-recursion", "auto-annie-old", "archmage-loop", "auto-annie-archmage"]
        );
        let fixed = built.styles.style("auto-annie-recursion").unwrap();
        assert_eq!((fixed.play.as_str(), fixed.source), ("Stack haste early.", Source::Hand));
        assert_eq!(built.styles.style("auto-annie-archmage").unwrap().source, Source::Auto);
        assert_eq!(built.styles.traps, auto.traps);
        assert_eq!(built.log.len(), 2, "{:?}", built.log);
        assert!(built.log[0].contains("auto-gone") && built.log[1].contains("auto-annie-old"));
    }

    #[test]
    fn works_out_a_loop_target_per_champion() {
        let built = run(EDITS, None).unwrap();
        let style = built.styles.style("archmage-loop").unwrap();
        let t = |id| style.targets.get(&id).map(|t| (t.spells.join("+"), t.value));
        assert_eq!(t(1), Some(("Q+W".into(), 315.0))); // Annie: Q 4 s, W 8 s
        assert_eq!(t(12), Some(("Q+W".into(), 170.0))); // Alistar: 10 s and 10 s
        assert_eq!(t(21), Some(("W+E".into(), 225.0))); // Miss Fortune, spells from the override
        assert_eq!(t(62), None); // Wukong: skipped (a tank, so the role match would take him)
        assert_eq!(t(126), None); // Jayce: odd kit
        assert_eq!(built.review, vec!["archmage-loop: Jayce (transforms)"]);
        assert_eq!(style.goal, Some(Goal::SpellLoop { loop_s: 0.75, refund: 0.3 }));
        assert_eq!(style.skip, vec![62]);
    }

    #[test]
    fn a_loop_target_keeps_the_ranks_that_need_less_haste() {
        let built = run(EDITS, None).unwrap();
        let style = built.styles.style("archmage-loop").unwrap();
        let held =
            |id| style.targets[&id].hold.clone().map(|h| (h.ranks.into_iter().collect::<Vec<_>>(), h.value));
        // Swain Q + E: 510 at max ranks, 255 with Q at rank 1.
        assert_eq!((style.targets[&50].spells.join("+"), style.targets[&50].value), ("Q+E".into(), 510.0));
        assert_eq!(held(50), Some((vec![("Q".to_string(), 1)], 255.0)));
        // Darius Q + W: Q at rank 4 saves 25. Kept; Augur shows holds that save 50 or more.
        assert_eq!(style.targets[&122].value, 160.0);
        assert_eq!(held(122), Some((vec![("Q".to_string(), 4)], 135.0)));
        // Alistar: nothing beats max ranks. Annie: flat cooldowns.
        assert_eq!((style.targets[&12].value, held(12)), (170.0, None));
        assert_eq!(held(1), None);
    }

    #[test]
    fn a_hand_set_target_drops_the_computed_hold() {
        let edits = EDITS
            .replace(r#""Wukong": {"skip": true}"#, r#""Wukong": {"skip": true}, "Swain": {"target": 300}"#);
        let built = run(&edits, None).unwrap();
        let t = &built.styles.style("archmage-loop").unwrap().targets[&50];
        assert_eq!((t.value, &t.hold), (300.0, &None));
    }

    #[test]
    fn a_hand_set_hold_ships_beside_a_hand_set_target() {
        // Wukong has no cooldowns in the fixture, as Ashe's ammo E has none in Data Dragon: his
        // spells, target and hold all come from the override, and he gets no review line.
        let edits = EDITS.replace(
            r#""Wukong": {"skip": true}"#,
            r#""Wukong": {"spells": ["E", "R"], "target": 265, "hold": {"ranks": {"E": 4}, "value": 205}}"#,
        );
        let built = run(&edits, None).unwrap();
        let t = &built.styles.style("archmage-loop").unwrap().targets[&62];
        let hold = Hold { ranks: BTreeMap::from([("E".to_string(), 4)]), value: 205.0 };
        let want = Target { spells: vec!["E".to_string(), "R".to_string()], value: 265.0, hold: Some(hold) };
        assert_eq!(t, &want);
        assert_eq!(t.shown_value(), 205.0, "it saves 60, so Augur shows it");
        assert!(!built.review.iter().any(|l| l.contains("Wukong")), "{:?}", built.review);
        // A hold that saves exactly `HOLD_MIN` is the least Augur shows, so the build keeps it.
        let edits = EDITS.replace(
            r#""Wukong": {"skip": true}"#,
            r#""Wukong": {"spells": ["E", "R"], "target": 265, "hold": {"ranks": {"E": 4}, "value": 215}}"#,
        );
        let built = run(&edits, None).unwrap();
        assert_eq!(built.styles.style("archmage-loop").unwrap().targets[&62].shown_value(), 215.0);
    }

    #[test]
    fn a_hand_set_hold_is_checked() {
        let wukong = |o: &str| EDITS.replace(r#""Wukong": {"skip": true}"#, &format!(r#""Wukong": {o}"#));
        let cases = [
            (
                r#"{"spells": ["E", "R"], "hold": {"ranks": {"E": 4}, "value": 205}}"#,
                "Wukong: a hold needs a hand-set target and its spells",
            ),
            (
                r#"{"target": 265, "hold": {"ranks": {"E": 4}, "value": 205}}"#,
                "Wukong: a hold needs a hand-set target and its spells",
            ),
            (
                r#"{"spells": ["E", "R"], "target": 265, "hold": {"ranks": {"Q": 1}, "value": 205}}"#,
                "Wukong: the hold's Q isn't one of its loop spells",
            ),
            (
                r#"{"spells": ["E", "R"], "target": 265, "hold": {"ranks": {"E": 5}, "value": 205}}"#,
                "Wukong: the hold keeps E at rank 5; it must be 1 to 4",
            ),
            (
                r#"{"spells": ["E", "R"], "target": 265, "hold": {"ranks": {"R": 0}, "value": 205}}"#,
                "Wukong: the hold keeps R at rank 0; it must be 1 to 2",
            ),
            (
                r#"{"spells": ["E", "R"], "target": 265, "hold": {"ranks": {}, "value": 205}}"#,
                "Wukong: the hold names no rank",
            ),
            (
                r#"{"spells": ["E", "R"], "target": 265, "hold": {"ranks": {"E": 4}, "value": 230}}"#,
                "Wukong: the hold's 230 haste saves under 50 on 265, so Augur never shows it",
            ),
            (
                r#"{"spells": ["E", "R"], "target": 265, "hold": {"ranks": {"E": 4}, "value": 0}}"#,
                "Wukong: the hold's 0 haste isn't above 0",
            ),
            (
                r#"{"spells": ["E", "R"], "target": 265, "hold": {"ranks": {"E": 4}, "value": 205, "rank": 4}}"#,
                "unknown field `rank`",
            ),
        ];
        for (o, want) in cases {
            let err = run(&wukong(o), None).err().unwrap_or_default();
            assert!(err.contains(want), "{o}: got {err:?}");
        }
        // A hold is for a loop goal only.
        let stat = r#"{"styles": [{"id": "crit", "name": "Crit spells", "kind": "champion",
            "champions": ["Annie"], "core": ["Archmage"], "play": "Crit everything.",
            "goal": {"type": "stat", "stat": "crit", "target": 1.0},
            "overrides": {"Annie": {"spells": ["Q", "W"], "target": 0.7, "hold": {"ranks": {"Q": 1}, "value": 0.1}}}}]}"#;
        let err = run(stat, None).err().unwrap_or_default();
        assert!(err.contains("Annie: a hold is for a spell_loop goal"), "got {err:?}");
        let no_goal =
            wukong(r#"{"spells": ["E", "R"], "target": 265, "hold": {"ranks": {"E": 4}, "value": 205}}"#)
                .replace(r#""goal": {"type": "spell_loop", "loop_s": 0.75},"#, "");
        let err = run(&no_goal, None).err().unwrap_or_default();
        assert!(err.contains("Wukong: a hold is for a spell_loop goal"), "got {err:?}");
        // The whole message, as the build prints it.
        let err =
            run(&wukong(r#"{"spells": ["E", "R"], "hold": {"ranks": {"E": 4}, "value": 205}}"#), None).err();
        assert_eq!(
            err.as_deref(),
            Some("style archmage-loop: Wukong: a hold needs a hand-set target and its spells")
        );
    }

    #[test]
    fn a_style_that_fills_one_damage_list_fills_the_other_for_a_champions_own_items() {
        // Miss Fortune has her own items (an override); with an AD main build she reads as AD.
        let ad = || BTreeMap::from([(21, Family::Ad)]);
        let ap_only = EDITS.replace(r#", "ad": ["Spear of Shojin"]"#, "");
        assert_ne!(ap_only, EDITS, "EDITS' items line changed");
        let err = run_with(&ap_only, None, &Auto::default(), ad()).err().expect("refused");
        assert!(err.contains("Miss Fortune deals ad damage, but items.ad is empty"), "{err}");
        assert!(run_with(EDITS, None, &Auto::default(), ad()).is_ok(), "both lists filled");
        // Her own items with no style-level lists at all: the shape ten hand styles use.
        let none = EDITS
            .replace(r#""items": {"ap": ["Cosmic Drive", "Malignance"], "ad": ["Spear of Shojin"]},"#, "");
        assert_ne!(none, EDITS, "EDITS' items line changed");
        assert!(run_with(&none, None, &Auto::default(), ad()).is_ok());
        // No own items: either list may be empty.
        let no_own = ap_only.replace(r#", "items": ["Ionian Boots of Lucidity"]"#, "");
        assert_ne!(no_own, ap_only, "EDITS' override line changed");
        assert!(run_with(&no_own, None, &Auto::default(), ad()).is_ok());
    }

    #[test]
    fn a_champion_named_twice_in_the_overrides_is_an_error() {
        // "MonkeyKing" is Wukong's alias: both keys reach champion 62.
        let edits = EDITS.replace(
            r#""Wukong": {"skip": true}"#,
            r#""Wukong": {"skip": true}, "MonkeyKing": {"skip": true}"#,
        );
        let err = run(&edits, None).err().unwrap_or_default();
        assert!(err.contains("this champion has two overrides"), "got {err:?}");
    }

    #[test]
    fn a_hold_names_only_the_spells_below_their_top_rank() {
        let spells = ["Q".to_string(), "E".to_string()];
        let (q, e) = ([19.0, 16.5, 14.0, 11.5, 9.0], [13.0, 12.25, 11.5, 10.75, 10.0]); // Thresh
        let both = loop_hold(&spells, &q, &e, 190.0, 0.3, 0.75).unwrap();
        assert_eq!(both.ranks, BTreeMap::from([("E".to_string(), 3), ("Q".to_string(), 4)]));
        assert_eq!(both.value, 175.0);
        assert_eq!(loop_hold(&spells, &[4.0; 5], &[7.0; 5], 260.0, 0.3, 0.75), None, "max ranks are best");
    }

    #[test]
    fn an_abyss_only_item_stays_in_the_core_build_aramhex_names_by_its_copy() {
        // Data Dragon has Hubris on the Abyss only as its copy 126697, and AramHex names it so too.
        let mut sample: serde_json::Value = serde_json::from_str(ITEMS_SAMPLE).unwrap();
        let data = sample["data"].as_object_mut().unwrap();
        data.insert(
            "6697".into(),
            serde_json::json!({"name": "Hubris", "maps": {"12": false}, "gold": {"purchasable": true, "total": 2800}}),
        );
        data.insert(
            "126697".into(),
            serde_json::json!({"name": "Hubris", "maps": {"12": true}, "gold": {"purchasable": true, "total": 2950}}),
        );
        let f = Fixture {
            items: Items::parse(&sample.to_string()).unwrap(),
            core_builds: items::core_builds(r#"{"1": [{"games": 1, "items": ["126697", "3118"]}]}"#).unwrap(),
            ..fixture()
        };
        let built = run_fixture(EDITS, None, &Auto::default(), &f).unwrap();
        assert_eq!(built.styles.champions[&1].core_items, vec![6697, 3118]);
        assert_eq!(built.styles.items.get(&6697).map(String::as_str), Some("Hubris"));
    }

    #[test]
    fn resolves_names_and_collects_the_items_it_uses() {
        let built = run(EDITS, None).unwrap();
        let s = &built.styles;
        let style = s.style("archmage-loop").unwrap();
        assert_eq!(style.core, vec![2087]);
        assert_eq!(style.support, vec![1068, 1388]);
        assert_eq!(style.items.ap, vec![4629, 3118]);
        assert_eq!(style.champion_items[&21], vec![3158]);
        // 9999 isn't an Abyss item, so Annie's core build drops it.
        assert_eq!(s.champions[&1].core_items, vec![3118, 4629, 3161]);
        let ids: Vec<i64> = s.items.keys().copied().collect();
        assert_eq!(ids, vec![3118, 3158, 3161, 4629]);
        assert_eq!(s.grants[&1068]["haste"], 60.0);
        assert_eq!(s.grants[&1388]["haste"], 60.0);
        assert_eq!(s.patch, "16.23");
    }

    #[test]
    fn the_version_moves_only_when_something_changed() {
        let first = run(EDITS, None).unwrap().styles;
        assert_eq!(first.version, 1);
        let same = run(EDITS, Some(&first.to_json())).unwrap().styles;
        assert_eq!(same.version, 1);
        let changed = EDITS.replace("keep the others ready", "keep E and R ready");
        assert_eq!(run(&changed, Some(&first.to_json())).unwrap().styles.version, 2);
        let mut v7 = first.clone();
        v7.version = 7;
        assert_eq!(run(EDITS, Some(&v7.to_json())).unwrap().styles.version, 7);
        assert_eq!(run(&changed, Some(&v7.to_json())).unwrap().styles.version, 8);
        let err = run(EDITS, Some("not json")).err().unwrap();
        assert!(err.contains("previous styles.json"), "got {err:?}");
    }

    #[test]
    fn the_list_carries_the_spell_names_and_new_ones_move_the_version() {
        let first = run(EDITS, None).unwrap().styles;
        assert_eq!(first.spells[&32], "Mark");
        let mut before = first.clone();
        before.spells.clear();
        assert_eq!(run(EDITS, Some(&before.to_json())).unwrap().styles.version, 2);
    }

    #[test]
    fn an_empty_core_is_an_error() {
        let edits = EDITS.replace(r#""core": ["Archmage"]"#, r#""core": []"#);
        let err = run(&edits, None).err().unwrap_or_default();
        assert!(err.contains("no core augments"), "got {err:?}");
    }

    #[test]
    fn an_override_target_replaces_the_math() {
        let edits = EDITS
            .replace(r#""Wukong": {"skip": true}"#, r#""Wukong": {"skip": true}, "Jayce": {"target": 300}"#);
        let built = run(&edits, None).unwrap();
        let t = &built.styles.style("archmage-loop").unwrap().targets[&126];
        assert_eq!((t.spells.join("+"), t.value), ("Q+W".into(), 300.0));
        assert!(built.review.is_empty());
    }

    #[test]
    fn a_champion_without_cooldowns_goes_to_review() {
        let edits = EDITS
            .replace(r#""roles": ["mage", "tank", "marksman"]"#, r#""roles": ["fighter"]"#)
            .replace(r#""Wukong": {"skip": true}"#, r#""Annie": {"skip": true}"#);
        let built = run(&edits, None).unwrap();
        assert!(built.review.contains(&"archmage-loop: Wukong (no plain cooldown on Q/W/E)".to_string()));
    }

    #[test]
    fn a_stat_goal_takes_targets_from_overrides_only() {
        let edits = r#"{"styles": [{"id": "crit", "name": "Crit spells", "kind": "champion",
            "champions": ["Annie", "Alistar"], "core": ["Archmage"], "play": "Crit everything.",
            "goal": {"type": "stat", "stat": "crit", "target": 1.0},
            "overrides": {"Annie": {"target": 0.7}}}]}"#;
        let built = run(edits, None).unwrap();
        let style = built.styles.style("crit").unwrap();
        assert_eq!(style.targets.len(), 1);
        assert_eq!(style.targets[&1], Target { spells: vec![], value: 0.7, hold: None });
        assert_eq!(style.champions, vec![1, 12]);
        assert_eq!(style.full, 3);
    }

    #[test]
    fn fails_on_names_it_cannot_resolve() {
        let cases = [
            (
                EDITS.replace(r#""core": ["Archmage"]"#, r#""core": ["Archmagi"]"#),
                "no Mayhem augment called \"Archmagi\"",
            ),
            (EDITS.replace("\"Malignance\"", "\"Malignant\""), "no Howling Abyss item called \"Malignant\""),
            (EDITS.replace("\"Wukong\": {", "\"Wukang\": {"), "no champion called \"Wukang\""),
            (EDITS.replace("\"tank\",", "\"tanky\","), "unknown role \"tanky\""),
            (
                EDITS.replace(r#""support": ["Recursion","#, r#""support": ["Archmage","#),
                "Archmage is listed twice",
            ),
            (EDITS.replace(r#"["W", "E"]"#, r#"["W", "P"]"#), "\"P\" isn't Q, W, E or R"),
            (
                EDITS.replace("StartingHaste", "Startinghaste"),
                "Infinite Recursion has no data value Startinghaste",
            ),
            (EDITS.replace("\"odd_kits\"", "\"odd_kit\""), "unknown field `odd_kit`"),
        ];
        for (edits, want) in cases {
            let err = run(&edits, None).err().unwrap_or_default();
            assert!(err.contains(want), "want {want:?}, got {err:?}");
        }
    }

    #[test]
    fn fails_on_a_repeated_id_or_a_missing_refund() {
        let twice = EDITS.replace(r#""styles": [{"#, r#""styles": [{"id": "archmage-loop", "name": "x", "kind": "champion", "champions": ["Annie"], "core": ["Recursion"], "play": "x"}, {"#);
        assert!(run(&twice, None).err().unwrap().contains("the id is used twice"));
        let no_refund = EDITS.replace(
            r#""core": ["Archmage"], "support": ["Recursion", "Infinite Recursion"]"#,
            r#""core": ["Recursion"]"#,
        );
        assert!(run(&no_refund, None).err().unwrap().contains("Recursion has no RefundPercent"));
    }

    #[test]
    fn helpers_pick_spells_and_spot_odd_kits() {
        assert_eq!(two_fastest(&cd(7.0, 12.0, 14.0)), Some(vec!["Q".into(), "W".into()]));
        assert_eq!(two_fastest(&cd(9.0, 6.0, 6.0)), Some(vec!["W".into(), "E".into()]));
        let mut ammo = cd(0.0, 12.0, 14.0);
        assert_eq!(odd_cooldowns(&ammo), Some("no plain cooldown on Q".into()));
        ammo.w.clear();
        assert_eq!(two_fastest(&ammo), None);
        assert_eq!(odd_cooldowns(&cd(1.0, 2.0, 3.0)), None);
    }

    // Cooldowns by rank, rank 1 first, from Data Dragon (16.24), as data/styles.json ships them.
    fn trundle() -> Cooldowns {
        ranked([3.5; 5], [18.0, 17.0, 16.0, 15.0, 14.0], [21.0, 19.5, 18.0, 16.5, 15.0])
    }
    fn blitzcrank() -> Cooldowns {
        ranked([20.0, 19.0, 18.0, 17.0, 16.0], [15.0; 5], [7.0, 6.5, 6.0, 5.5, 5.0])
    }
    fn shen() -> Cooldowns {
        ranked([8.0, 7.25, 6.5, 5.75, 5.0], [16.0, 14.5, 13.0, 11.5, 10.0], [18.0, 16.0, 14.0, 12.0, 10.0])
    }
    fn sejuani() -> Cooldowns {
        ranked([18.0, 16.5, 15.0, 13.5, 12.0], [9.0, 8.0, 7.0, 6.0, 5.0], [1.5; 5])
    }
    fn volibear() -> Cooldowns {
        ranked([12.0, 11.5, 11.0, 10.5, 10.0], [5.0; 5], [16.0; 5])
    }
    fn yorick() -> Cooldowns {
        ranked([6.0, 5.5, 5.0, 4.5, 4.0], [20.0, 18.0, 16.0, 14.0, 12.0], [12.0, 11.0, 10.0, 9.0, 8.0])
    }

    #[test]
    fn a_loop_of_two_spells_is_its_max_rank_target_and_the_hold_that_needs_less() {
        let spells = |s: &str| s.split('+').map(String::from).collect::<Vec<_>>();
        let hold = Hold { ranks: BTreeMap::from([("W".to_string(), 4)]), value: 190.0 };
        assert_eq!(loop_of(&trundle(), &spells("W+E"), 0.3, 0.75), Some((205.0, Some(hold))));
        assert_eq!(loop_of(&trundle(), &spells("Q+W"), 0.3, 0.75), Some((680.0, None)));
        let no_e = Cooldowns { e: vec![], ..trundle() };
        assert_eq!(loop_of(&no_e, &spells("W+E"), 0.3, 0.75), None);
        assert_eq!(loop_of(&trundle(), &spells("W"), 0.3, 0.75), None);
    }

    fn pair(c: &Cooldowns) -> Option<String> {
        loop_spells(c, 0.3, 0.75).map(|s| s.join("+"))
    }

    #[test]
    fn a_loop_takes_the_pair_that_shows_50_or_more_less_haste_than_the_two_fastest() {
        // Trundle: Q+W need 680; W+E 205.
        assert_eq!(pair(&trundle()), Some("W+E".into()));
        // Blitzcrank: E+W 570, 430 with E at rank 1; W+Q 205. W's 15 s leads Q's 16 s.
        assert_eq!(pair(&blitzcrank()), Some("W+Q".into()));
        // Shen: Q+W shows 220 (Q at rank 1); W+E 170 saves exactly 50, the least that switches.
        assert_eq!(pair(&shen()), Some("W+E".into()));
        // Volibear: W+Q 345; Q+E 330 maxed shows 270 with Q at rank 1. Its hold makes the switch, and
        // it needs no more than W+Q at max ranks.
        assert_eq!(pair(&volibear()), Some("Q+E".into()));
        // Two pairs show 180: Q+E holding Q at rank 3 and E at rank 4 (235 maxed), and W+E at max
        // ranks. The one that needs less once the hold is passed wins. Q+W shows 235.
        let tie = ranked(
            [15.5, 14.0, 12.5, 11.0, 9.5],
            [18.0, 16.5, 15.0, 13.5, 12.0],
            [14.0, 13.5, 13.0, 12.5, 12.0],
        );
        assert_eq!(pair(&tie), Some("W+E".into()));
    }

    #[test]
    fn a_loop_keeps_the_two_fastest_when_no_pair_saves_50_without_needing_more_at_max_ranks() {
        // Annie (16.24): Q+W 260, W+E 255.
        assert_eq!(pair(&cd(4.0, 7.0, 10.0)), Some("Q+W".into()));
        // Kog'Maw: Q+E 325, E+W 295.
        assert_eq!(pair(&cd(7.0, 17.0, 12.0)), Some("Q+E".into()));
        // Yorick: Q+E 315 maxed shows 215 (Q at rank 1); E+W shows 180. 35 apart, so it keeps Q+E,
        // though its max rank alone is 135 over E+W's shown 180.
        assert_eq!(pair(&yorick()), Some("Q+E".into()));
        // Sejuani: E+W 320. W+Q shows 250 with W at rank 1, but needs 435 once W is maxed. A pair
        // that saves early and costs more late isn't tried.
        assert_eq!(pair(&sejuani()), Some("E+W".into()));
        // A kit with fewer than two plain basic cooldowns has no pair, as before.
        let one = Cooldowns { q: vec![4.0; 5], w: vec![], e: vec![0.0; 5], r: vec![100.0; 3] };
        assert_eq!(pair(&one), None);
        // With one spell unreadable, the other two are the only pair.
        let two = Cooldowns { q: vec![4.0; 5], w: vec![8.0; 5], e: vec![], r: vec![100.0; 3] };
        assert_eq!(pair(&two), Some("Q+W".into()));
    }

    #[test]
    fn a_loop_target_takes_the_cheaper_pair_and_a_hand_set_target_keeps_the_two_fastest() {
        // Annie (1) given Trundle's cooldowns: W+E 205. W at rank 4 needs 190, which saves 15, so it
        // ships, but Augur doesn't show it.
        let mut f = fixture();
        f.cooldowns.insert(1, trundle());
        let built = run_fixture(EDITS, None, &Auto::default(), &f).unwrap();
        let t = &built.styles.style("archmage-loop").unwrap().targets[&1];
        let hold = Hold { ranks: BTreeMap::from([("W".to_string(), 4)]), value: 190.0 };
        assert_eq!(t, &Target { spells: vec!["W".into(), "E".into()], value: 205.0, hold: Some(hold) });
        // A hand-set target with no spells keeps the two fastest as its spells.
        let edits = EDITS
            .replace(r#""Wukong": {"skip": true}"#, r#""Wukong": {"skip": true}, "Annie": {"target": 300}"#);
        let built = run_fixture(&edits, None, &Auto::default(), &f).unwrap();
        let t = &built.styles.style("archmage-loop").unwrap().targets[&1];
        assert_eq!((t.spells.join("+"), t.value, &t.hold), ("Q+W".to_string(), 300.0, &None));
        // An override's spells win over the search: Q+W at its own 680.
        let edits = EDITS.replace(
            r#""Wukong": {"skip": true}"#,
            r#""Wukong": {"skip": true}, "Annie": {"spells": ["Q", "W"]}"#,
        );
        let built = run_fixture(&edits, None, &Auto::default(), &f).unwrap();
        let t = &built.styles.style("archmage-loop").unwrap().targets[&1];
        assert_eq!((t.spells.join("+"), t.value, &t.hold), ("Q+W".to_string(), 680.0, &None));
    }

    #[test]
    fn a_loop_without_two_spells_or_their_cooldowns_gets_a_review_line_and_no_target() {
        // Wukong has no cooldowns in the fixture; Annie names three spells.
        let edits = EDITS.replace(
            r#""Wukong": {"skip": true}"#,
            r#""Wukong": {"spells": ["Q", "W"]}, "Annie": {"spells": ["Q", "W", "E"]}"#,
        );
        let built = run(&edits, None).unwrap();
        let style = built.styles.style("archmage-loop").unwrap();
        assert_eq!((style.targets.get(&62), style.targets.get(&1)), (None, None));
        for line in [
            r#"archmage-loop: Wukong (no cooldowns for ["Q", "W"])"#,
            "archmage-loop: Annie (a target needs two spells)",
        ] {
            assert!(built.review.iter().any(|l| l == line), "{line}: {:?}", built.review);
        }
    }

    #[test]
    fn on_the_shipped_cooldowns_a_loop_never_shows_50_more_than_another_pair() {
        // From the shipped cooldowns, not its targets, so it holds before and after the next publish.
        let (list, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let goal = list.style("archmage-loop").unwrap().goal.clone();
        let Some(Goal::SpellLoop { loop_s, refund }) = goal else { panic!("archmage-loop is a spell loop") };
        // (shown target, max-rank target)
        let needs = |c: &Cooldowns, spells: Vec<String>| {
            let (value, hold) = loop_of(c, &spells, refund, loop_s).unwrap();
            (Target { spells, value, hold }.shown_value(), value)
        };
        let mut switched = 0;
        for (id, champion) in &list.champions {
            let c = &champion.cooldowns;
            if odd_cooldowns(c).is_some() {
                continue;
            }
            let (fastest, chosen) = (two_fastest(c).unwrap(), loop_spells(c, refund, loop_s).unwrap());
            let ((mine, mine_max), (now, now_max)) = (needs(c, chosen.clone()), needs(c, fastest.clone()));
            for other in [["Q", "W"], ["Q", "E"], ["W", "E"]] {
                let (other, other_max) = needs(c, other.map(String::from).to_vec());
                if other_max <= now_max {
                    assert!(mine - other < HOLD_MIN, "{id}: {chosen:?} shows {mine}, another pair {other}");
                }
            }
            if chosen != fastest {
                switched += 1;
                assert!(now - mine >= HOLD_MIN && mine_max <= now_max, "{id}: {fastest:?} → {chosen:?}");
            }
        }
        assert!(
            switched > 0,
            "the shipped cooldowns have champions whose two fastest spells loop badly (Trundle in 16.24)"
        );
    }

    #[test]
    fn hand_reasons_load_with_the_edits() {
        let edits =
            load_edits(r#"{"reasons": {"Tahm Kench": {"Goliath": "Big Tahm: size for the frontline"}}}"#)
                .unwrap();
        assert_eq!(edits.reasons["Tahm Kench"]["Goliath"], "Big Tahm: size for the frontline");
        assert!(load_edits(r#"{"reason": {}}"#).unwrap_err().contains("unknown field `reason`"));
    }

    /// The Data Action reads a spell loop's "review: <id>: …" lines only for the ids in its LOOP_STYLES;
    /// a loop style it doesn't list would stop every build as an unknown line.
    #[test]
    fn the_data_actions_loop_list_is_every_spell_loop_style() {
        let script = include_str!("../../../scripts/data-action.py");
        let line = Regex::new(r"(?m)^LOOP_STYLES = \(([^)]*)\)$").unwrap();
        let list = &line.captures(script).expect("scripts/data-action.py has its LOOP_STYLES line")[1];
        let listed: BTreeSet<String> =
            Regex::new(r#""([^"]+)""#).unwrap().captures_iter(list).map(|c| c[1].to_string()).collect();
        let edits = load_edits(include_str!("../../../data/styles.edits.json")).unwrap();
        let loops: BTreeSet<String> = edits
            .styles
            .iter()
            .filter(|s| matches!(s.goal, Some(EditGoal::SpellLoop { .. })))
            .map(|s| s.id.clone())
            .collect();
        assert!(!loops.is_empty(), "the hand list has a spell loop");
        assert_eq!(listed, loops, "scripts/data-action.py LOOP_STYLES must name every spell_loop style");
    }

    /// A goal number out of range stops the build through augur-core's load check, whichever way it came in.
    #[test]
    fn a_goal_number_out_of_range_stops_the_build() {
        let goal = r#""goal": {"type": "spell_loop", "loop_s": 0.75}"#;
        let with_goal = |g: &str| {
            let edits = EDITS.replace(goal, g);
            assert_ne!(edits, EDITS, "EDITS' goal changed");
            edits
        };
        for bad in [
            r#""goal": {"type": "spell_loop", "loop_s": 0}"#,
            r#""goal": {"type": "spell_loop", "loop_s": 0.75, "refund": 30}"#,
            r#""goal": {"type": "spell_loop", "loop_s": 0.75, "refund": 1}"#,
            r#""goal": {"type": "spell_loop", "loop_s": 0.75, "refund": 0}"#,
        ] {
            let err = run(&with_goal(bad), None).err().expect("an error");
            assert!(err.contains("archmage-loop: bad goal"), "{bad}: {err}");
        }
        let near = with_goal(r#""goal": {"type": "spell_loop", "loop_s": 0.75, "refund": 0.99}"#);
        assert!(run(&near, None).is_ok(), "a refund under 1 is a share");
        let mut f = fixture();
        f.values.get_mut(&2087).unwrap().insert("RefundPercent".into(), 30.0);
        let err = run_fixture(EDITS, None, &Auto::default(), &f).err().expect("an error");
        assert!(err.contains("archmage-loop: bad goal"), "a percent where a share belongs: {err}");
        let stat = r#"{"styles": [{"id": "crit", "name": "Crit spells", "kind": "champion",
            "champions": ["Annie"], "core": ["Archmage"], "play": "Crit everything.",
            "goal": {"type": "stat", "stat": "crit", "target": 0}}]}"#;
        assert!(run(stat, None).err().unwrap().contains("crit: bad goal"));
    }

    #[test]
    fn a_hand_target_of_nothing_stops_the_build_with_its_style() {
        let target = EDITS
            .replace(r#""spells": ["W", "E"], "items""#, r#""spells": ["W", "E"], "target": 0, "items""#);
        assert_ne!(target, EDITS);
        let err = run(&target, None).err().expect("an error");
        assert_eq!(err, "style archmage-loop: Miss Fortune: the target 0 isn't above 0");
        let stat = r#"{"styles": [{"id": "crit", "name": "Crit spells", "kind": "champion",
            "champions": ["Annie"], "core": ["Archmage"], "play": "Crit everything.",
            "goal": {"type": "stat", "stat": "crit", "target": 1.0},
            "overrides": {"Annie": {"target": -0.5}}}]}"#;
        assert_eq!(run(stat, None).err().unwrap(), "style crit: Annie: the target -0.5 isn't above 0");
    }
}
