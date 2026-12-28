//! Card reasons: one short line per champion for each card that stands out (S and A: why it's
//! strong; D: why it's weak) and for Weapon of Destiny (its first item), the pairs measured strong
//! for that champion, and the cards that feed each other. All worked out here; Augur only looks
//! them up (`augur_core::reasons`).

pub mod facts;
pub mod hand;
pub mod kit;
pub mod links;
pub mod review;
pub mod rules;
pub mod tables;
pub mod text;

use crate::bins::SlotTags;
use crate::champdata::ChampionFacts;
use crate::deeparam::{self, DeepKit, Entry};
use augur_core::pack::{self, DataPack};
use augur_core::reasons::{MAX_REASONS_BYTES, Reasons, SCHEMA};
use augur_core::styles::{ChampionData, Damage, Family, StylePack, WEAPON_OF_DESTINY};
use facts::{AugmentFacts, Champion, ChampionInputs};
use kit::Kit;
use links::Link;
use review::{Got, Review, Row};
use rules::{Card, Kind, Rules, Said};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Everything the card reasons are made from. All of it is downloaded or built earlier in
/// `augur-data build`.
pub struct Inputs<'a> {
    pub pack: &'a DataPack,
    /// The built play-style list: roles, damage, core builds, item names, chains, Archmage targets.
    pub styles: &'a StylePack,
    /// Augment id -> text with markup (`kiwi::augment_texts`).
    pub texts: &'a HashMap<i64, String>,
    pub ddragon: &'a BTreeMap<i64, ChampionFacts>,
    pub bins: &'a BTreeMap<i64, SlotTags>,
    /// DeepARAM's catalog, by its names.
    pub catalog: &'a BTreeMap<String, Entry>,
    /// DeepARAM's kit numbers, by lowercased alias.
    pub kits: &'a BTreeMap<String, DeepKit>,
    /// `aramkit::Digest::strong`.
    pub strong_pairs: &'a BTreeMap<i64, Vec<[i64; 2]>>,
    /// `styles.edits.json` `reasons`.
    pub hand: &'a BTreeMap<String, BTreeMap<String, String>>,
    /// Warnings from fetching the CommunityDragon champion files (`bins::fetch_all`).
    pub bin_warnings: &'a [String],
}

pub struct Built {
    pub reasons: Reasons,
    /// What goes into `data/reasons.json`.
    pub json: String,
    /// `target/reasons-review.md`.
    pub review: String,
    /// Warnings for the build log.
    pub log: Vec<String>,
}

/// Work out every line. `previous` is the current `data/reasons.json`: the version stays when
/// nothing changed and goes up by one when anything did; `None` starts at 1. A `previous` that
/// doesn't parse is an error, so a damaged file can't silently reset the version.
pub fn build(input: &Inputs, previous: Option<&str>) -> Result<Built, String> {
    let pack = input.pack;
    let mut log = input.bin_warnings.to_vec();
    log.extend(tables::check(pack, &input.styles.items));
    let (entries, catalog_log) = deeparam::by_augment(pack, input.catalog);
    log.extend(catalog_log);
    let hand = hand::resolve(pack, input.hand)?;
    log.extend(hand.warnings.iter().cloned());

    let plain: HashMap<i64, String> = pack
        .augments
        .iter()
        .map(|a| (a.id, text::plain_augment(input.texts.get(&a.id).map_or("", String::as_str))))
        .collect();
    let feats: HashMap<i64, AugmentFacts> = pack
        .augments
        .iter()
        .map(|a| (a.id, AugmentFacts::new(&plain[&a.id], entries.get(&a.id).copied())))
        .collect();
    let broad = facts::broad(pack);
    let engine = Rules::from_tables();

    let mut strong: BTreeMap<i64, BTreeMap<i64, String>> = BTreeMap::new();
    let mut weak: BTreeMap<i64, BTreeMap<i64, String>> = BTreeMap::new();
    let mut rows: Vec<(String, Vec<Row>)> = Vec::new();
    for c in &pack.champions {
        let Some(tiers) = pack.tiers.get(&c.id) else { continue };
        let ch = input.styles.champions.get(&c.id).and_then(|data| champion(input, c, data));
        let other = other_build(input, c);
        if ch.is_none() {
            log.push(format!(
                "{}: no kit facts (Data Dragon, CommunityDragon or the style list lacks it); hand lines only",
                c.name
            ));
        }
        let mut out = Vec::new();
        for (i, a) in pack.augments.iter().enumerate() {
            let tier = char::from(tiers.as_bytes()[i]);
            // Weapon of Destiny's line names the champion's first item, whatever the card's tier.
            // A hand line wins, so the first-item line is only worked out (and logged) without one.
            let wod_card = a.id == WEAPON_OF_DESTINY;
            let hand_line = hand.lines.get(&(c.id, a.id));
            let destiny =
                if wod_card && hand_line.is_none() { destiny_line(input.styles, c, &mut log) } else { None };
            let kind = match tier {
                'S' | 'A' => Kind::Strong,
                'D' => Kind::Weak,
                _ if destiny.is_some() || (wod_card && hand_line.is_some()) => Kind::Strong,
                _ => continue,
            };
            let got = match (hand_line, &ch, destiny) {
                (Some(line), _, _) if line.is_empty() => Got::Removed,
                (Some(line), _, _) => Got::Line { rule: "hand", text: line.clone() },
                (None, _, Some(text)) => Got::Line { rule: "wod", text },
                (None, None, None) => Got::NoKit,
                (None, Some(ch), None) => {
                    let card =
                        Card { id: a.id, text: &plain[&a.id], facts: &feats[&a.id], broad: broad[&a.id] };
                    // A weak line must hold on the build of the other damage type the card leans
                    // to, so "AP augment, you're AD" never lands on a card for the AP build.
                    let differs = |text: &str| {
                        other.as_ref().is_some_and(|(on_it, cards)| {
                            cards.contains(&a.id)
                                && !matches!(engine.line(kind, &card, on_it), Said::Line { text: t, .. } if t == text)
                        })
                    };
                    match engine.line(kind, &card, ch) {
                        Said::Line { text, .. } if kind == Kind::Weak && differs(&text) => Got::OtherBuild,
                        Said::Line { rule, text } => Got::Line { rule, text },
                        Said::Broad => Got::Broad,
                        Said::NoRule => Got::NoRule,
                    }
                }
            };
            if let Got::Line { text, .. } = &got {
                rules::check_line(text).map_err(|e| format!("card reasons: {} / {}: {e}", c.name, a.name))?;
                let map = if kind == Kind::Strong { &mut strong } else { &mut weak };
                map.entry(c.id).or_default().insert(a.id, text.clone());
            }
            out.push(Row { tier, augment: a.name.clone(), got });
        }
        rows.push((c.name.clone(), out));
    }
    let other_build = rows.iter().flat_map(|(_, r)| r).filter(|r| r.got == Got::OtherBuild).count();
    if other_build > 0 {
        log.push(format!(
            "weak lines left out, the card leaning to the build of the other damage type: {other_build}"
        ));
    }

    let (pairs, pair_counts) = links::strong_pairs(pack, input.styles, input.strong_pairs);
    log.extend(pair_counts.unclean.iter().cloned());
    let (feeds, feeds_too_long) = links::feeds(pack, &entries);
    for link in pairs.values().flatten().chain(&feeds) {
        rules::check_line(&link.text).map_err(|e| format!("card reasons: {e}"))?;
    }

    let mut next = table(&strong, &weak, &pairs, &feeds);
    if let Some(prev) = previous {
        let prev = Reasons::from_json_as_is(prev).map_err(|e| format!("previous reasons.json: {e}"))?;
        next.version = prev.version;
        // The bench switch is set by hand in data/reasons.json, not built: a rebuild keeps it.
        next.bench_labels = prev.bench_labels;
        if prev != next {
            next.version = prev.version + 1;
        }
    }
    let json = next.to_json() + "\n";
    if json.len() > MAX_REASONS_BYTES {
        return Err(format!(
            "reasons.json would be {} KB, over {} KB",
            json.len() / 1024,
            MAX_REASONS_BYTES / 1024
        ));
    }
    if Reasons::from_json(&json)? != next {
        return Err("reasons.json doesn't read back as written".into());
    }
    let review = Review {
        pack,
        version: next.version,
        bytes: json.len(),
        rows: &rows,
        pairs: &pairs,
        pair_counts: &pair_counts,
        feeds: &feeds,
        feeds_too_long,
        log: &log,
    }
    .render();
    Ok(Built { reasons: next, json, review, log })
}

/// "First item: <item>" for Weapon of Destiny, from the champion's most-played first item (`wod`),
/// when the item has a name and the line fits; otherwise `None`, and the log says why.
fn destiny_line(styles: &StylePack, c: &pack::Champion, log: &mut Vec<String>) -> Option<String> {
    let first = styles.champions.get(&c.id)?.wod.first()?;
    let Some(name) = styles.items.get(first) else {
        log.push(format!("{}: Weapon of Destiny's item {first} has no name; no first-item line", c.name));
        return None;
    };
    let text = augur_core::notes::first_item_line(name);
    match rules::check_line(&text) {
        Ok(()) => Some(text),
        Err(e) => {
            log.push(format!("{}: Weapon of Destiny's line left out: {e}", c.name));
            None
        }
    }
}

/// For a champion with a build of the damage type it isn't (an AD champion's AP build): the
/// rules' view of it on that build, and the cards that lean to that build.
fn other_build(input: &Inputs, c: &pack::Champion) -> Option<(Champion, BTreeSet<i64>)> {
    let data = input.styles.champions.get(&c.id)?;
    let (family, damage) = match data.damage {
        Damage::Ap => (Family::Ad, Damage::Ad),
        Damage::Ad => (Family::Ap, Damage::Ap),
    };
    let cards: BTreeSet<i64> =
        data.builds.iter().filter(|b| b.family == family).flat_map(|b| b.cards.iter().copied()).collect();
    if cards.is_empty() {
        return None;
    }
    Some((champion(input, c, &ChampionData { damage, ..data.clone() })?, cards))
}

/// Champion `id`'s Archmage loop target: from the first spell loop with Archmage in its core that has
/// one for it, whatever its id (`augur_core::notes::archmage_loop`, the test the app's notes use).
fn archmage_target(styles: &StylePack, id: i64) -> Option<f64> {
    let mut loops = styles.styles.iter().filter(|s| augur_core::notes::archmage_loop(s));
    loops.find_map(|s| s.targets.get(&id)).map(|t| t.value)
}

/// The rules' view of a champion with `data` from the style list, or `None` when a source lacks it.
fn champion(input: &Inputs, c: &pack::Champion, data: &ChampionData) -> Option<Champion> {
    let dd = input.ddragon.get(&c.id)?;
    let tags = input.bins.get(&c.id)?;
    let archmage = archmage_target(input.styles, c.id);
    Some(Champion::new(ChampionInputs {
        champion: c,
        data,
        kit: Kit::new(dd, tags),
        deep: input.kits.get(&c.alias.to_lowercase()),
        items: &input.styles.items,
        archmage,
    }))
}

/// The file: every line once, sorted, and each map pointing into that list. Version 1 until the
/// caller compares it with the previous file.
fn table(
    strong: &BTreeMap<i64, BTreeMap<i64, String>>,
    weak: &BTreeMap<i64, BTreeMap<i64, String>>,
    pairs: &BTreeMap<i64, Vec<Link>>,
    feeds: &[Link],
) -> Reasons {
    let all: BTreeSet<&str> = strong
        .values()
        .chain(weak.values())
        .flat_map(|m| m.values())
        .map(String::as_str)
        .chain(pairs.values().flatten().chain(feeds).map(|l| l.text.as_str()))
        .collect();
    let index: HashMap<&str, u32> = all.iter().enumerate().map(|(i, s)| (*s, i as u32)).collect();
    let lines = |m: &BTreeMap<i64, BTreeMap<i64, String>>| -> BTreeMap<i64, BTreeMap<i64, u32>> {
        m.iter().map(|(c, row)| (*c, row.iter().map(|(a, t)| (*a, index[t.as_str()])).collect())).collect()
    };
    let by_offer = |links: &[Link]| -> BTreeMap<i64, Vec<[i64; 2]>> {
        let mut out: BTreeMap<i64, Vec<[i64; 2]>> = BTreeMap::new();
        for l in links {
            out.entry(l.offer).or_default().push([l.pick, i64::from(index[l.text.as_str()])]);
        }
        out
    };
    Reasons {
        schema: SCHEMA,
        version: 1,
        strings: all.iter().map(|s| s.to_string()).collect(),
        strong: lines(strong),
        weak: lines(weak),
        pairs: pairs.iter().map(|(c, links)| (*c, by_offer(links))).collect(),
        feeds: by_offer(feeds),
        bench_labels: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::champdata::Spell;
    use augur_core::goals;
    use augur_core::styles::{
        ChampionData, Cooldowns, Damage, Goal, Kind as StyleKind, Source, Style, StyleItems, Target,
    };

    const PACK: &str = r#"{"patch": "16.23", "aramhex_seq": 24,
      "augments": [{"id": 1019, "name": "Dashing", "rarity": "gold"},
                   {"id": 1029, "name": "Ethereal Weapon", "rarity": "prismatic"},
                   {"id": 1041, "name": "Goliath", "rarity": "gold"},
                   {"id": 1134, "name": "Draw Your Sword", "rarity": "prismatic"}],
      "champions": [{"id": 104, "name": "Graves", "alias": "Graves"},
                    {"id": 223, "name": "Tahm Kench", "alias": "TahmKench"}],
      "tiers": {"104": "?DBS", "223": "DCSA"}}"#;

    const CATALOG: &str = r#"{"augments": {
      "Dashing": {"gives": ["casts"], "uses": []},
      "Draw Your Sword": {"gives": ["attack_speed", "health"], "uses": ["onhit"]},
      "Goliath": {"gives": ["health", "big"], "uses": []},
      "Ethereal Weapon": {"gives": ["onhit"], "uses": ["health"]}}}"#;

    const KITS: &str = r#"{"champions": {
      "Graves": {"kit": {"moves": 1, "onhit_hits": 0, "ult_cd": 60.0, "ratios": {"bonus_ad": 4.1}}},
      "TahmKench": {"kit": {"moves": 1, "onhit_hits": 0, "ult_cd": 80, "ratios": {"ap": 2.5}}}}}"#;

    struct Fixture {
        pack: DataPack,
        styles: StylePack,
        texts: HashMap<i64, String>,
        ddragon: BTreeMap<i64, ChampionFacts>,
        bins: BTreeMap<i64, SlotTags>,
        catalog: BTreeMap<String, Entry>,
        kits: BTreeMap<String, DeepKit>,
        strong_pairs: BTreeMap<i64, Vec<[i64; 2]>>,
        hand: BTreeMap<String, BTreeMap<String, String>>,
        bin_warnings: Vec<String>,
    }

    fn spell(name: &str) -> Spell {
        Spell { name: name.into(), ..Spell::default() }
    }

    fn dash_on(slot: usize) -> SlotTags {
        let mut slots: [BTreeSet<String>; 4] = Default::default();
        slots[slot] = BTreeSet::from(["PositiveEffect_MoveBlock".to_string()]);
        SlotTags { slots, passive: BTreeSet::new() }
    }

    fn data(roles: &[&str], damage: Damage) -> ChampionData {
        ChampionData {
            roles: roles.iter().map(|r| r.to_string()).collect(),
            damage,
            core_items: vec![],
            cooldowns: Cooldowns::default(),
            builds: vec![],
            wod: vec![],
            destiny: vec![],
            paths: vec![],
            fourth: vec![],
            starts: vec![],
        }
    }

    /// Graves and Tahm Kench on four cards. Graves: Draw Your Sword S, Ethereal Weapon D (a hand
    /// line removes it), Goliath B, Dashing few games; his Ethereal Weapon + Draw Your Sword is a
    /// chain. Tahm: Goliath S (a hand line), Draw Your Sword A (S or A everywhere: the broad gate),
    /// Dashing D, Ethereal Weapon C; Dashing + Goliath is measured strong for him.
    fn fixture() -> Fixture {
        let chain = Style {
            id: "auto-graves-ethereal-weapon-draw-your-sword".into(),
            name: "Ethereal Weapon chain".into(),
            kind: StyleKind::Champion,
            roles: vec![],
            champions: vec![104],
            skip: vec![],
            core: vec![1029, 1134],
            support: vec![],
            full: 2,
            play: String::new(),
            items: StyleItems::default(),
            champion_items: BTreeMap::new(),
            goal: None,
            targets: BTreeMap::new(),
            source: Source::Auto,
            fun: false,
            why: String::new(),
        };
        let styles = StylePack {
            schema: augur_core::styles::SCHEMA,
            version: 1,
            patch: "16.23".into(),
            styles: vec![chain],
            champions: BTreeMap::from([
                (104, data(&["marksman"], Damage::Ad)),
                (223, data(&["tank", "support"], Damage::Ap)),
            ]),
            grants: BTreeMap::new(),
            items: BTreeMap::new(),
            spells: BTreeMap::new(),
            traps: BTreeMap::new(),
            item_gold: BTreeMap::new(),
            parts: BTreeMap::new(),
        };
        let facts = |range: f64, spells: [&str; 4]| ChampionFacts {
            attack_range: range,
            partype: "Mana".into(),
            spells: spells.map(spell).to_vec(),
            ..ChampionFacts::default()
        };
        let hand = BTreeMap::from([
            (
                "Tahm Kench".to_string(),
                BTreeMap::from([("Goliath".to_string(), "Big Tahm: size for the frontline".to_string())]),
            ),
            ("Graves".to_string(), BTreeMap::from([("Ethereal Weapon".to_string(), String::new())])),
            ("Nobody".to_string(), BTreeMap::from([("Goliath".to_string(), "x".to_string())])),
        ]);
        Fixture {
            pack: DataPack::from_json(PACK).unwrap(),
            styles,
            texts: HashMap::new(),
            ddragon: BTreeMap::from([
                (104, facts(425.0, ["End of the Line", "Smoke Screen", "Quickdraw", "Collateral Damage"])),
                (223, facts(175.0, ["Tongue Lash", "Abyssal Dive", "Thick Skin", "Devour"])),
            ]),
            bins: BTreeMap::from([(104, dash_on(2)), (223, dash_on(1))]),
            catalog: deeparam::catalog(CATALOG.as_bytes()).unwrap(),
            kits: deeparam::kits(KITS.as_bytes()).unwrap(),
            strong_pairs: BTreeMap::from([(104, vec![[1029, 1134]]), (223, vec![[1019, 1041]])]),
            hand,
            bin_warnings: vec!["Tahm Kench: no spell tags (HTTP 404)".to_string()],
        }
    }

    fn run(f: &Fixture, previous: Option<&str>) -> Result<Built, String> {
        let input = Inputs {
            pack: &f.pack,
            styles: &f.styles,
            texts: &f.texts,
            ddragon: &f.ddragon,
            bins: &f.bins,
            catalog: &f.catalog,
            kits: &f.kits,
            strong_pairs: &f.strong_pairs,
            hand: &f.hand,
            bin_warnings: &f.bin_warnings,
        };
        build(&input, previous)
    }

    #[test]
    fn writes_the_lines_pairs_and_feeds_the_rules_find() {
        let built = run(&fixture(), None).unwrap();
        let r = &built.reasons;
        assert_eq!(r.version, 1);
        assert_eq!(r.strong(104, 1134), Some("You fight close; melee costs little"));
        assert_eq!(r.strong(223, 1041), Some("Big Tahm: size for the frontline"), "a hand line wins");
        assert_eq!(r.weak(223, 1019), Some("Only speeds up your one dash"));
        assert_eq!(r.weak(104, 1029), None, "an empty hand line removes it");
        assert_eq!(r.strong(223, 1134), None, "S or A on every champion: the broad gate");
        let lines: usize = r.strong.values().chain(r.weak.values()).map(BTreeMap::len).sum();
        assert_eq!(lines, 3, "B, C and few-games cards get none");
        assert_eq!(r.pair(223, 1019, 1041), Some("Strong with Goliath"));
        assert_eq!(r.pair(223, 1041, 1019), Some("Strong with Dashing"));
        assert_eq!(r.pair(104, 1029, 1134), None, "already one of Graves's chains");
        assert_eq!(r.feed(1029, 1134), Some("Feeds Draw Your Sword: on-hit"));
        assert_eq!(r.feed(1134, 1029), Some("Ethereal Weapon feeds it: on-hit"));
        assert_eq!(r.feeds.values().map(Vec::len).sum::<usize>(), 2, "health never counts");
        let mut sorted = r.strings.clone();
        sorted.sort();
        assert_eq!(r.strings, sorted, "the string table is sorted");
        assert!(built.log.iter().any(|l| l.contains("no champion called \"Nobody\"")), "{:?}", built.log);
        assert_eq!(Reasons::from_json(&built.json).unwrap(), built.reasons);
    }

    #[test]
    fn the_version_moves_only_when_a_line_changed() {
        let mut f = fixture();
        let first = run(&f, None).unwrap();
        assert_eq!(run(&f, Some(&first.json)).unwrap().reasons.version, 1);
        let v7 = first.json.replace("\"version\": 1", "\"version\": 7");
        assert_eq!(run(&f, Some(&v7)).unwrap().reasons.version, 7);
        let bootstrap = r#"{"schema": 1, "version": 0}"#;
        assert_eq!(run(&f, Some(bootstrap)).unwrap().reasons.version, 1);
        f.hand
            .get_mut("Tahm Kench")
            .unwrap()
            .insert("Goliath".into(), "Big Tahm swallows the frontline".into());
        assert_eq!(run(&f, Some(&first.json)).unwrap().reasons.version, 2);
        assert_eq!(run(&f, Some(&v7)).unwrap().reasons.version, 8);
        assert!(run(&f, Some("not json")).err().unwrap().contains("previous reasons.json"));
    }

    #[test]
    fn a_rebuild_keeps_the_bench_switch_of_the_file_before_it() {
        let f = fixture();
        let first = run(&f, None).unwrap();
        let off = first.json.replacen("\"version\": 1", "\"version\": 1,\n  \"bench_labels\": false", 1);
        let again = run(&f, Some(&off)).unwrap();
        assert_eq!(
            (again.reasons.bench_labels, again.reasons.version),
            (Some(false), 1),
            "kept, nothing else new"
        );
        assert_eq!(run(&f, Some(&first.json)).unwrap().reasons.bench_labels, None, "absent stays absent");
    }

    #[test]
    fn a_previous_file_with_a_line_no_app_can_show_is_still_built_over() {
        // The rebuild after a bad data push: the previous file is read only for its version and its
        // bench switch.
        let f = fixture();
        let mut bad = run(&f, None).unwrap().reasons;
        bad.version = 7;
        bad.bench_labels = Some(false);
        bad.strings[0] = "A bell\u{7}".into();
        let again = run(&f, Some(&bad.to_json())).unwrap().reasons;
        assert_eq!((again.version, again.bench_labels), (8, Some(false)));
    }

    #[test]
    fn a_line_that_breaks_the_rules_stops_the_build() {
        let mut f = fixture();
        f.hand.get_mut("Tahm Kench").unwrap().insert("Goliath".into(), "Take it: +20% size".into());
        assert!(run(&f, None).err().unwrap().contains("Tahm Kench / Goliath"));
    }

    #[test]
    fn a_champion_without_kit_facts_gets_hand_lines_only() {
        let mut f = fixture();
        f.bins.remove(&223);
        let built = run(&f, None).unwrap();
        assert_eq!(built.reasons.weak(223, 1019), None, "no kit, no computed line");
        assert_eq!(built.reasons.strong(223, 1041), Some("Big Tahm: size for the frontline"));
        assert!(built.log.iter().any(|l| l.starts_with("Tahm Kench: no kit facts")), "{:?}", built.log);
    }

    #[test]
    fn the_review_lists_the_builds_bin_warnings() {
        let built = run(&fixture(), None).unwrap();
        assert!(built.log.iter().any(|l| l.contains("Tahm Kench: no spell tags (")), "{:?}", built.log);
        let (_, warnings) = built.review.split_once("## Build warnings").unwrap();
        assert!(warnings.contains("- Tahm Kench: no spell tags ("), "{warnings}");
    }

    #[test]
    fn a_weak_line_must_hold_on_the_other_damage_build_its_card_leans_to() {
        use augur_core::styles::BuildOption;
        let mut f = fixture();
        // Graves (AD): Goliath is D and reads as an AP card.
        f.pack = DataPack::from_json(&PACK.replace(r#""104": "?DBS""#, r#""104": "?BDS""#)).unwrap();
        f.texts.insert(1041, "Gain N Ability Power.".into());
        assert_eq!(run(&f, None).unwrap().reasons.weak(104, 1041), Some("AP augment, you're AD"));
        let build = |family, cards: Vec<i64>| BuildOption {
            family,
            items: vec![3031],
            next: vec![],
            sets: vec![],
            cards,
            starters: vec![],
        };
        let graves = &mut f.styles.champions.get_mut(&104).unwrap().builds;
        *graves = vec![build(Family::Ad, vec![]), build(Family::Ap, vec![1041])];
        // Tahm (AP): Dashing (D) leans to his AD build, and "one dash" holds there too.
        let tahm = &mut f.styles.champions.get_mut(&223).unwrap().builds;
        *tahm = vec![build(Family::Ap, vec![]), build(Family::Ad, vec![1019])];
        let built = run(&f, None).unwrap();
        assert_eq!(built.reasons.weak(104, 1041), None, "Goliath leans to Graves's AP build");
        assert_eq!(built.reasons.weak(223, 1019), Some("Only speeds up your one dash"));
        assert!(built.review.contains(", 1 leaning to another build."), "{}", built.review);
        assert!(built.review.contains("- **D** Goliath — no line (leans to another build)"));
        assert!(built.log.iter().any(|l| l.ends_with("other damage type: 1")), "{:?}", built.log);
    }

    /// The fixture with Weapon of Destiny as a fifth card: S on Graves, made a fighter so the
    /// takedown rule writes a line for it, and B on Tahm Kench. Their first items are Blade of The
    /// Ruined King and Heartsteel.
    fn with_destiny() -> Fixture {
        let mut f = fixture();
        let pack = PACK
            .replace(
                r#"{"id": 1134, "name": "Draw Your Sword", "rarity": "prismatic"}"#,
                r#"{"id": 1134, "name": "Draw Your Sword", "rarity": "prismatic"},
                   {"id": 3081, "name": "Weapon of Destiny", "rarity": "gold"}"#,
            )
            .replace(r#""104": "?DBS""#, r#""104": "?DBSS""#)
            .replace(r#""223": "DCSA""#, r#""223": "DCSAB""#);
        f.pack = DataPack::from_json(&pack).unwrap();
        f.texts.insert(3081, "Your first item grows with each takedown.".into());
        let graves = f.styles.champions.get_mut(&104).unwrap();
        graves.roles = vec!["fighter".into()];
        graves.wod = vec![3153, 3084];
        f.styles.champions.get_mut(&223).unwrap().wod = vec![3084];
        f.styles.items =
            BTreeMap::from([(3084, "Heartsteel".into()), (3153, "Blade of The Ruined King".into())]);
        f
    }

    #[test]
    fn weapon_of_destinys_line_names_the_first_item_whatever_the_cards_tier() {
        let mut f = with_destiny();
        let built = run(&f, None).unwrap();
        let r = &built.reasons;
        assert_eq!(r.strong(104, 3081), Some("First item: Blade of The Ruined King"));
        assert_eq!(r.strong(223, 3081), Some("First item: Heartsteel"), "a B card gets it too");
        assert!(
            built.review.contains("- **S** Weapon of Destiny — First item: Blade of The Ruined King  `wod`")
        );
        assert!(built.review.contains("- strong `wod`: 2"), "{}", built.review);
        // Without a first item the computed line comes back, and a B card has none.
        f.styles.champions.values_mut().for_each(|c| c.wod.clear());
        let plain = run(&f, None).unwrap().reasons;
        assert_eq!(plain.strong(104, 3081), Some("Snowballs off your takedowns"));
        assert_eq!(plain.strong(223, 3081), None);
        // A D card's line is the first item too.
        let mut d = with_destiny();
        d.pack = DataPack::from_json(&d.pack.to_json().replace("DCSAB", "DCSAD")).unwrap();
        assert_eq!(run(&d, None).unwrap().reasons.weak(223, 3081), Some("First item: Heartsteel"));
    }

    #[test]
    fn a_hand_line_beats_weapon_of_destinys_and_a_long_or_unnamed_one_is_left_out() {
        let mut f = with_destiny();
        f.hand.insert("Graves".into(), BTreeMap::from([("Weapon of Destiny".into(), "Hand line".into())]));
        f.styles.items.insert(3084, "Heartsteel of the Very Long Name".into());
        let built = run(&f, None).unwrap();
        assert_eq!(built.reasons.strong(104, 3081), Some("Hand line"));
        assert_eq!(built.reasons.strong(223, 3081), None, "44 characters: no line");
        assert!(
            built.log.iter().any(|l| l.starts_with("Tahm Kench: Weapon of Destiny's line")),
            "{:?}",
            built.log
        );
        f.hand.remove("Graves");
        f.styles.items.remove(&3153);
        let unnamed = run(&f, None).unwrap();
        assert_eq!(
            unnamed.reasons.strong(104, 3081),
            Some("Snowballs off your takedowns"),
            "no name, no line"
        );
        assert!(
            unnamed.log.iter().any(|l| l.starts_with("Graves: Weapon of Destiny's item 3153")),
            "{:?}",
            unnamed.log
        );
    }

    #[test]
    fn a_hand_line_on_a_b_tier_weapon_of_destiny_card_wins_over_a_bad_first_item() {
        let mut f = with_destiny();
        f.hand
            .insert("Tahm Kench".into(), BTreeMap::from([("Weapon of Destiny".into(), "Hand line".into())]));
        // Too long for a line: the hand line is still written, and nothing is logged about it.
        f.styles.items.insert(3084, "Heartsteel of the Very Long Name".into());
        let long = run(&f, None).unwrap();
        assert_eq!(long.reasons.strong(223, 3081), Some("Hand line"), "B card, long first item");
        assert!(!long.log.iter().any(|l| l.starts_with("Tahm Kench: Weapon of Destiny's")), "{:?}", long.log);
        // No name for the first item: same, and no "has no name" line either.
        f.styles.items.remove(&3084);
        let unnamed = run(&f, None).unwrap();
        assert_eq!(unnamed.reasons.strong(223, 3081), Some("Hand line"), "B card, unnamed first item");
        assert!(
            !unnamed.log.iter().any(|l| l.starts_with("Tahm Kench: Weapon of Destiny's")),
            "{:?}",
            unnamed.log
        );
        // The hand-line warning doesn't claim the card shows no line.
        assert!(!unnamed.log.iter().any(|l| l.contains("Weapon of Destiny is B there")), "{:?}", unnamed.log);
    }

    #[test]
    fn the_card_line_summary_counts_a_removed_b_card_and_lists_it_after_the_s_rows() {
        let mut f = with_destiny();
        let base = run(&f, None).unwrap().review;
        assert!(base.contains("Also no line: 1 removed by a hand line,"), "{base}");
        f.hand.get_mut("Tahm Kench").unwrap().insert("Weapon of Destiny".into(), String::new());
        let built = run(&f, None).unwrap();
        assert_eq!(built.reasons.strong(223, 3081), None, "an empty hand line takes the line away");
        let summary = built.review;
        assert!(summary.contains("Also no line: 2 removed by a hand line,"), "{summary}");
        let tahm = &summary[summary.find("### Tahm Kench").unwrap()..];
        let s = tahm.find("- **S** Goliath").unwrap();
        let b = tahm.find("- **B** Weapon of Destiny — no line (removed by a hand line)").unwrap();
        assert!(s < b, "the B row follows the S row:\n{tahm}");
    }

    #[test]
    fn the_shipped_reasons_give_weapon_of_destiny_its_first_item() {
        use augur_core::pack::Tier;
        let (styles, _) = StylePack::from_json(include_str!("../../../../data/styles.json")).unwrap();
        let reasons = Reasons::from_json(include_str!("../../../../data/reasons.json")).unwrap();
        let pack = DataPack::from_json(include_str!("../../../../data/starter.json")).unwrap();
        let mut lines = 0;
        for (id, c) in styles.champions.iter().filter(|(_, c)| !c.wod.is_empty()) {
            let want = format!("First item: {}", styles.items[&c.wod[0]]);
            let got = match pack.tier(*id, WEAPON_OF_DESTINY) {
                Tier::D => reasons.weak(*id, WEAPON_OF_DESTINY),
                _ => reasons.strong(*id, WEAPON_OF_DESTINY),
            };
            if want.chars().count() <= augur_core::reasons::MAX_LINE_CHARS && pack.tiers.contains_key(id) {
                assert_eq!(got, Some(want.as_str()), "champion {id}");
                lines += 1;
            }
        }
        assert!(lines * 100 >= styles.champions.len() * 93, "{lines} first-item lines");
    }

    #[test]
    fn the_review_lists_each_champions_lines_and_what_got_none() {
        let built = run(&fixture(), None).unwrap();
        let r = &built.review;
        for want in [
            "Lines: 3 (S 2, A 0, D 1) over 2 champions",
            "No line by design: broad gate 1; no rule 0 (S/A) and 0 (D).",
            "Also no line: 1 removed by a hand line, 0 on champions without kit facts, 0 leaning to another build.",
            "- strong `aug_kit`: 1",
            "### Graves",
            "- **S** Draw Your Sword — You fight close; melee costs little  `aug_kit`",
            "- **D** Ethereal Weapon — no line (removed by a hand line)",
            "- **A** Draw Your Sword — no line (broad gate)",
            "- **S** Goliath — Big Tahm: size for the frontline  `hand`",
            "- Tahm Kench: Dashing + Goliath",
            "- Ethereal Weapon, with Draw Your Sword picked: Feeds Draw Your Sword: on-hit",
            "- reasons: no champion called \"Nobody\"",
        ] {
            assert!(r.contains(want), "{want:?} in\n{r}");
        }
    }

    #[test]
    fn the_archmage_target_comes_from_the_archmage_loop_whatever_its_id() {
        let loop_style = |id: &str, core: Vec<i64>, goal: Option<Goal>| Style {
            id: id.into(),
            name: "Loop".into(),
            kind: StyleKind::Generic,
            roles: vec![],
            champions: vec![],
            skip: vec![],
            core,
            support: vec![],
            full: 1,
            play: String::new(),
            items: StyleItems::default(),
            champion_items: BTreeMap::new(),
            goal,
            targets: BTreeMap::from([(
                104,
                Target { spells: vec!["Q".into(), "W".into()], value: 120.0, hold: None },
            )]),
            source: Source::Hand,
            fun: false,
            why: String::new(),
        };
        let spell_loop = Some(Goal::SpellLoop { loop_s: 0.75, refund: 0.3 });
        let mut styles = fixture().styles;
        styles.styles = vec![loop_style("archmage-loop-v2", vec![goals::ARCHMAGE], spell_loop.clone())];
        assert_eq!(archmage_target(&styles, 104), Some(120.0), "a renamed id still reaches the card reasons");
        assert_eq!(archmage_target(&styles, 223), None);
        styles.styles = vec![
            loop_style("no-archmage", vec![1068], spell_loop),
            loop_style("archmage-loop", vec![goals::ARCHMAGE], None),
        ];
        assert_eq!(archmage_target(&styles, 104), None, "only a spell loop with Archmage in its core counts");
        // Two Archmage loops: each champion's target comes from the loop that has one, as the app reads them.
        let mut first = loop_style(
            "archmage-first",
            vec![goals::ARCHMAGE],
            Some(Goal::SpellLoop { loop_s: 0.75, refund: 0.3 }),
        );
        first.targets =
            BTreeMap::from([(223, Target { spells: vec!["Q".into(), "E".into()], value: 90.0, hold: None })]);
        let second = loop_style(
            "archmage-loop",
            vec![goals::ARCHMAGE],
            Some(Goal::SpellLoop { loop_s: 0.75, refund: 0.3 }),
        );
        styles.styles = vec![first, second];
        assert_eq!((archmage_target(&styles, 223), archmage_target(&styles, 104)), (Some(90.0), Some(120.0)));
    }
}
