//! Auto chains: every source's champion + augment chains, checked against AramHex tiers and
//! combined where they overlap, so each route shows once and agreement adds up. Pure: the build
//! downloads, this decides.

use crate::combos::Combo;
use augur_core::pack::{DataPack, Tier};
use augur_core::styles::{Kind, Source, Style, StyleItems};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub const ARAMMAYHEM: &str = "arammayhem";
pub const ARAMKIT: &str = "aramkit";
/// The most members a combined chain keeps.
pub const MAX_MEMBERS: usize = 5;
/// Two chains of one champion sharing this many members are one chain.
pub const SHARED_TO_COMBINE: usize = 2;
/// An augment pair in this many champions' chains is a generic candidate.
pub const CANDIDATE_CHAMPIONS: usize = 8;
/// A card the pack letters few games for a champion, held in fewer AramHex games than this,
/// reached the champion some other way (a random card, a transmute): Mayhem doesn't offer it to
/// that champion. The count is that of the AramHex file the build reads, a whole patch's games
/// once the patch has run a while. AramHex's cells split there: on 16.24 seq 28, 1,642 cells have
/// under 30 games and 66 have 30 to 299. Early in a patch a card that is offered but rarely taken
/// can fall under it too; its chains then re-form under new ids, and the data checks stop where a
/// `skip_auto` entry or a hand style names one.
pub const STRAY_GAMES: u64 = 30;

pub struct Inputs<'a> {
    pub pack: &'a DataPack,
    /// Champion id -> CommunityDragon roles, for the candidates file.
    pub roles: &'a BTreeMap<i64, Vec<String>>,
    pub combos: &'a [Combo],
    /// Champion id -> ARAMKit synergy pairs (`aramkit::Digest::pairs`).
    pub aramkit: &'a BTreeMap<i64, Vec<[i64; 2]>>,
    /// The ARAMKit file a champion's pairs came from, kept as a ref.
    pub aramkit_ref: &'a dyn Fn(i64) -> String,
    /// Auto ids that won't ship: `styles.edits.json`'s `skip_auto`, and the auto ids its hand entries
    /// replace. They take no part in naming, so a chain whose only twin is left out keeps its name.
    pub left_out: &'a BTreeSet<String>,
    /// Whether a style's name, with its `full`, shows whole in every note a card gives it: the
    /// overlay's own check, so that no chain ships a name its card would cut. A chain keeps its
    /// name while it fits.
    pub fits: &'a dyn Fn(&str, u32) -> bool,
    /// The same check with room to spare, for a name the naming rule gives a chain whose own name
    /// didn't fit, so that such a name never fits only just.
    pub fits_new: &'a dyn Fn(&str, u32) -> bool,
    /// Champion id, augment id -> the games AramHex has for the pair (the file the pack's letters
    /// came from), or `None` where it has no cell.
    pub games: &'a dyn Fn(i64, i64) -> Option<u64>,
}

#[derive(Debug, Default)]
pub struct Auto {
    /// Sorted by champion, then more sources, then more members, then members.
    pub styles: Vec<Style>,
    /// Champion id -> augment ids labelled "trap", sorted.
    pub traps: BTreeMap<i64, Vec<i64>>,
    /// Most champions first.
    pub candidates: Vec<Candidate>,
    /// Where each auto entry came from, by id, for review. Never shipped.
    pub review: Vec<Review>,
    /// Counts for the build log.
    pub log: Vec<String>,
}

/// An auto entry's sources and the pages and files behind it.
#[derive(Debug, PartialEq, Serialize)]
pub struct Review {
    pub id: String,
    /// The entry's augments by name, so an id kept in `styles.edits.json` can be checked again.
    pub core: Vec<String>,
    pub sources: Vec<String>,
    pub refs: Vec<String>,
}

/// An augment pair many champions' chains share: a generic entry to consider. Never shipped.
#[derive(Debug, PartialEq, Serialize)]
pub struct Candidate {
    pub pair: [String; 2],
    pub champions: Vec<String>,
    /// Role -> how many of those champions have it.
    pub roles: BTreeMap<String, usize>,
    /// On how many of those champions ARAMKit measures the pair as better together.
    pub aramkit_confirmed: usize,
    pub refs: Vec<String>,
}

/// One chain from one source, before combining.
struct Found {
    champion: i64,
    members: Vec<i64>,
    source: &'static str,
    reference: String,
    /// Its place among every chain found, for "first seen".
    order: usize,
    /// Members dropped because the champion is never offered them: no cell, or a stray under
    /// `STRAY_GAMES` (`offered`).
    dropped: usize,
}

/// A combined chain: its members, which sources and how many chains back each, and the first
/// chain each was seen in.
#[derive(Default)]
struct Group {
    members: Vec<i64>,
    sources: BTreeSet<&'static str>,
    member_sources: BTreeMap<i64, BTreeSet<&'static str>>,
    member_chains: BTreeMap<i64, usize>,
    first_seen: BTreeMap<i64, usize>,
    refs: Vec<String>,
}

impl Group {
    fn add(&mut self, f: &Found) {
        for m in &f.members {
            if !self.members.contains(m) {
                self.members.push(*m);
            }
            self.member_sources.entry(*m).or_default().insert(f.source);
            *self.member_chains.entry(*m).or_default() += 1;
            let seen = self.first_seen.entry(*m).or_insert(f.order);
            *seen = (*seen).min(f.order);
        }
        self.sources.insert(f.source);
        if !self.refs.contains(&f.reference) {
            self.refs.push(f.reference.clone());
        }
    }

    fn absorb(&mut self, other: Group) {
        for m in other.members {
            if !self.members.contains(&m) {
                self.members.push(m);
            }
        }
        for (m, s) in other.member_sources {
            self.member_sources.entry(m).or_default().extend(s);
        }
        for (m, n) in other.member_chains {
            *self.member_chains.entry(m).or_default() += n;
        }
        for (m, order) in other.first_seen {
            let seen = self.first_seen.entry(m).or_insert(order);
            *seen = (*seen).min(order);
        }
        self.sources.extend(other.sources);
        for r in other.refs {
            if !self.refs.contains(&r) {
                self.refs.push(r);
            }
        }
    }

    fn shared(&self, members: &[i64]) -> usize {
        members.iter().filter(|m| self.members.contains(m)).count()
    }

    /// Members backed by more sources first, then by more chains, then seen in an earlier chain,
    /// then by id; at most `MAX_MEMBERS`.
    fn ranked(&self) -> Vec<i64> {
        let mut ranked = self.members.clone();
        ranked.sort_by_key(|m| {
            (std::cmp::Reverse((self.member_sources[m].len(), self.member_chains[m])), self.first_seen[m], *m)
        });
        ranked.truncate(MAX_MEMBERS);
        ranked
    }
}

/// Our augment for a source's English name. Sources write "Quest: Steel Your Heart" where the
/// game data says "Steel Your Heart".
fn augment(pack: &DataPack, name: &str) -> Option<i64> {
    let found =
        pack.augment_by_name(name).or_else(|| pack.augment_by_name(name.trim().strip_prefix("Quest: ")?));
    found.map(|a| a.id)
}

/// Whether the champion is offered the augment: it has a letter, or few games from `STRAY_GAMES`
/// up. No data ("-") is never offered. A few-games cell AramHex has no games for is an error: the
/// letters came from those games, so the two inputs don't match.
fn offered(
    pack: &DataPack,
    games: &dyn Fn(i64, i64) -> Option<u64>,
    champion: i64,
    augment: i64,
) -> Result<bool, String> {
    match pack.tier(champion, augment) {
        Tier::NoData => Ok(false),
        Tier::FewGames => match games(champion, augment) {
            Some(n) => Ok(n >= STRAY_GAMES),
            None => {
                let champion = pack
                    .champions
                    .iter()
                    .find(|c| c.id == champion)
                    .map_or(champion.to_string(), |c| c.name.clone());
                let augment = pack.augment(augment).map_or(augment.to_string(), |a| a.name.clone());
                Err(format!(
                    "AramHex has no games for {champion} × {augment}, which the pack letters few games"
                ))
            }
        },
        Tier::S | Tier::A | Tier::B | Tier::C | Tier::D => Ok(true),
    }
}

/// C or better, or few games the champion is offered. The rescue has already taken out each member
/// the champion isn't offered, so such a member never reaches here; it still fails, to be safe.
fn passes(
    pack: &DataPack,
    games: &dyn Fn(i64, i64) -> Option<u64>,
    champion: i64,
    augment: i64,
) -> Result<bool, String> {
    match pack.tier(champion, augment) {
        Tier::S | Tier::A | Tier::B | Tier::C => Ok(true),
        Tier::FewGames => offered(pack, games, champion, augment),
        Tier::D | Tier::NoData => Ok(false),
    }
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

pub fn build(input: &Inputs) -> Result<Auto, String> {
    let pack = input.pack;
    let mut auto = Auto::default();
    let mut found: Vec<Found> = Vec::new();
    let (mut unknown_champions, mut trimmed, mut too_short, mut trap_combos) = (0, 0, 0, 0);
    let mut traps: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
    let mut combos: Vec<&Combo> = input.combos.iter().collect();
    combos.sort_by_key(|c| c.id);
    for c in combos {
        let Some(champion) = pack.champion_by_name(&c.champion).map(|ch| ch.id) else {
            unknown_champions += 1;
            continue;
        };
        let mut members = Vec::new();
        for name in &c.augments {
            match augment(pack, name) {
                Some(id) if !members.contains(&id) => members.push(id),
                Some(_) => {}
                None => trimmed += 1,
            }
        }
        if c.augments.len() == 1 {
            if c.types.iter().any(|t| t == "trap")
                && let Some(id) = members.first()
            {
                traps.entry(champion).or_default().insert(*id);
            }
            continue;
        }
        // A combo of two or more cards labelled "trap" says don't build it: no chain, and its cards
        // aren't traps one by one.
        if c.types.iter().any(|t| t == "trap") {
            trap_combos += 1;
            continue;
        }
        if members.len() < 2 {
            too_short += 1;
            continue;
        }
        let order = found.len();
        found.push(Found {
            champion,
            members,
            source: ARAMMAYHEM,
            reference: c.url.clone(),
            order,
            dropped: 0,
        });
    }
    for (champion, pairs) in input.aramkit {
        if pack.champions.binary_search_by_key(champion, |c| c.id).is_err() {
            unknown_champions += 1;
            continue;
        }
        for pair in pairs {
            if pair.iter().all(|id| pack.augment(*id).is_some()) {
                let reference = (input.aramkit_ref)(*champion);
                let order = found.len();
                found.push(Found {
                    champion: *champion,
                    members: pair.to_vec(),
                    source: ARAMKIT,
                    reference,
                    order,
                    dropped: 0,
                });
            } else {
                trimmed += 1;
            }
        }
    }
    // A champion's traps never sit in its own chains.
    let mut trap_members = 0;
    for f in &mut found {
        if let Some(t) = traps.get(&f.champion) {
            let before = f.members.len();
            f.members.retain(|m| !t.contains(m));
            trap_members += before - f.members.len();
        }
    }
    let before = found.len();
    found.retain(|f| f.members.len() >= 2);
    too_short += before - found.len();
    auto.candidates = candidates(input, &found);

    // The rescue: a member the champion is never offered (no data, or a stray's few games) can't
    // come up in a game, so it leaves the chain rather than taking the whole chain down. A chain
    // left with fewer than two members is dropped, and counted with the gate's drops.
    for f in &mut found {
        let before = f.members.len();
        let mut kept = Vec::with_capacity(before);
        for m in &f.members {
            if offered(pack, input.games, f.champion, *m)? {
                kept.push(*m);
            }
        }
        f.members = kept;
        f.dropped = before - f.members.len();
    }
    // Each chain's members that fail the gate, worked out once, since the check can fail.
    let mut failing: Vec<Vec<i64>> = Vec::with_capacity(found.len());
    for f in &found {
        let mut fails = Vec::new();
        for m in &f.members {
            if !passes(pack, input.games, f.champion, *m)? {
                fails.push(*m);
            }
        }
        failing.push(fails);
    }
    // The chains the gate drops only for letters from fewer games (a D with no number behind it),
    // named in the build log under its counts, sorted by champion; a chain two sources give in the
    // same order is named once.
    let fewer_games: BTreeSet<String> = found
        .iter()
        .zip(&failing)
        .filter(|(f, _)| f.members.len() >= 2)
        .filter_map(|(f, fails)| {
            let thin = |m: &i64| {
                pack.tier(f.champion, *m) == Tier::D && pack.measured_tier(f.champion, *m) == Tier::FewGames
            };
            (!fails.is_empty() && fails.iter().all(thin)).then(|| {
                let name = |id: &i64| pack.augment(*id).map_or(String::new(), |a| a.name.clone());
                let champion = pack
                    .champions
                    .iter()
                    .find(|c| c.id == f.champion)
                    .map_or(String::new(), |c| c.name.clone());
                let members: Vec<String> = f.members.iter().map(name).collect();
                let weak: Vec<String> = fails.iter().map(|m| format!("{} D", name(m))).collect();
                format!(
                    "  Tier gate, letter from fewer games: {champion}: {} ({})",
                    members.join(" + "),
                    weak.join(", ")
                )
            })
        })
        .collect();
    let before = found.len();
    let found: Vec<Found> = found
        .into_iter()
        .zip(&failing)
        .filter(|(f, fails)| f.members.len() >= 2 && fails.is_empty())
        .map(|(f, _)| f)
        .collect();
    let gated = before - found.len();
    let rescued = found.iter().filter(|f| f.dropped > 0).count();
    let never_offered: usize = found.iter().map(|f| f.dropped).sum();

    let mut groups: BTreeMap<i64, Vec<Group>> = BTreeMap::new();
    for f in &found {
        let list = groups.entry(f.champion).or_default();
        // The earliest group it shares enough with takes it in, so first-seen order holds; the
        // grown group may then reach later groups it now shares enough with.
        let mut merged = match list.iter().position(|g| g.shared(&f.members) >= SHARED_TO_COMBINE) {
            Some(i) => list.remove(i),
            None => Group::default(),
        };
        merged.add(f);
        while let Some(i) = list.iter().position(|g| g.shared(&merged.members) >= SHARED_TO_COMBINE) {
            let later = list.remove(i);
            merged.absorb(later);
        }
        list.push(merged);
    }

    let mut ids = BTreeSet::new();
    // The build lines for chains renamed or left out because a name didn't fit, after the counts.
    let mut renamed: Vec<String> = Vec::new();
    for (champion, list) in groups {
        let alias = pack
            .champions
            .iter()
            .find(|c| c.id == champion)
            .map_or(String::new(), |c| c.alias.to_lowercase());
        let name = |id: i64| pack.augment(id).expect("members are known augments").name.clone();
        let mut entries: Vec<(Style, Review)> = list
            .into_iter()
            .map(|g| {
                let members = g.ranked();
                let first = name(members[0]);
                let review = Review {
                    id: String::new(),
                    core: members.iter().map(|m| name(*m)).collect(),
                    sources: g.sources.iter().map(|s| s.to_string()).collect(),
                    refs: g.refs,
                };
                let style = Style {
                    // The first two members name it: chains that share two members are combined, so
                    // two of one champion's entries never share both.
                    id: format!("auto-{alias}-{}-{}", slug(&first), slug(&name(members[1]))),
                    name: format!("{first} chain"),
                    kind: Kind::Champion,
                    roles: Vec::new(),
                    champions: vec![champion],
                    skip: Vec::new(),
                    full: members.len() as u32,
                    core: members,
                    support: Vec::new(),
                    play: String::new(),
                    items: StyleItems::default(),
                    champion_items: BTreeMap::new(),
                    goal: None,
                    targets: BTreeMap::new(),
                    source: Source::Auto,
                    fun: false,
                    why: String::new(),
                };
                (style, review)
            })
            .collect();
        entries.sort_by(|(a, ra), (b, rb)| {
            (rb.sources.len(), b.core.len())
                .cmp(&(ra.sources.len(), a.core.len()))
                .then_with(|| a.core.cmp(&b.core))
        });
        // A shipped chain keeps its name when no other shipped chain of the champion has it and its
        // notes fit a card (`fits`, the overlay's own check). Any other takes the first name still
        // free that fits: the card that tells it apart, then its first card, then both; with none,
        // it's left out rather than shipped cut. A name given because the chain's own didn't fit
        // also leaves room to spare (`fits_new`); a plain collision's needs only to fit, as the
        // names that ship today were given. A chain that won't ship takes no part, but a twin this
        // pass leaves out still counted as a collision.
        let ships = |s: &Style| !input.left_out.contains(&s.id);
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        for (s, _) in entries.iter().filter(|(s, _)| ships(s)) {
            *seen.entry(s.name.clone()).or_default() += 1;
        }
        // Each name is measured once: a note's fit takes a layout pass.
        let kept: BTreeSet<String> = entries
            .iter()
            .filter(|(s, _)| ships(s) && seen[&s.name] == 1 && (input.fits)(&s.name, s.full))
            .map(|(s, _)| s.id.clone())
            .collect();
        let mut taken: BTreeSet<String> =
            entries.iter().filter(|(s, _)| kept.contains(&s.id)).map(|(s, _)| s.name.clone()).collect();
        let mut unnamed = BTreeSet::new();
        for (s, _) in &mut entries {
            if !ships(s) || kept.contains(&s.id) {
                continue;
            }
            // Not kept and alone: its name didn't fit. A twin's is measured here.
            let own_fits = seen[&s.name] > 1 && (input.fits)(&s.name, s.full);
            let fit = if own_fits { input.fits } else { input.fits_new };
            let (a, b) = (name(s.core[0]), name(s.core[1]));
            let pick = [format!("{b} chain"), format!("{a} chain"), format!("{a} + {b} chain")]
                .into_iter()
                .find(|n| !taken.contains(n) && fit(n, s.full));
            match pick {
                Some(n) => {
                    if !own_fits {
                        renamed.push(format!(
                            "  {}: \"{}\" doesn't fit a card's note; named \"{n}\"",
                            s.id, s.name
                        ));
                    }
                    taken.insert(n.clone());
                    s.name = n;
                }
                None => {
                    renamed.push(format!("  {}: no name fits a card's note; left out", s.id));
                    unnamed.insert(s.id.clone());
                }
            }
        }
        entries.retain(|(s, _)| !unnamed.contains(&s.id));
        for (mut e, mut r) in entries {
            let base = e.id.clone();
            let mut n = 2;
            while !ids.insert(e.id.clone()) {
                e.id = format!("{base}-{n}");
                n += 1;
            }
            r.id = e.id.clone();
            auto.styles.push(e);
            auto.review.push(r);
        }
    }
    auto.traps = traps.into_iter().map(|(c, t)| (c, t.into_iter().collect())).collect();
    let by_source = |s: &str| auto.review.iter().filter(|r| r.sources.iter().any(|x| x == s)).count();
    auto.log = vec![
        format!(
            "Auto chains: {} ({} with arammayhem, {} with ARAMKit, {} with both), {} traps, {} candidates.",
            auto.styles.len(),
            by_source(ARAMMAYHEM),
            by_source(ARAMKIT),
            auto.review.iter().filter(|r| r.sources.len() > 1).count(),
            auto.traps.values().map(Vec::len).sum::<usize>(),
            auto.candidates.len()
        ),
        format!(
            "Dropped: {gated} chains by the tier gate, {too_short} with under 2 known augments, \
             {trap_combos} combos labelled trap; {trimmed} augment names not in Mayhem; \
             {unknown_champions} unknown champions; \
             {trap_members} trap augments kept out of their champion's chains; \
             rescued {rescued} chains by dropping {never_offered} never-offered augments."
        ),
    ];
    auto.log.extend(fewer_games);
    auto.log.extend(renamed);
    Ok(auto)
}

/// Pairs that many champions' chains share, counted over every chain found (gated or not).
fn candidates(input: &Inputs, found: &[Found]) -> Vec<Candidate> {
    let pack = input.pack;
    let mut by_pair: BTreeMap<[i64; 2], (BTreeSet<i64>, Vec<String>)> = BTreeMap::new();
    for f in found {
        for (i, a) in f.members.iter().enumerate() {
            for b in &f.members[i + 1..] {
                let entry = by_pair.entry([*a.min(b), *a.max(b)]).or_default();
                entry.0.insert(f.champion);
                if f.source == ARAMMAYHEM && entry.1.len() < 5 && !entry.1.contains(&f.reference) {
                    entry.1.push(f.reference.clone());
                }
            }
        }
    }
    let name = |id: i64| pack.augment(id).map_or(id.to_string(), |a| a.name.clone());
    let champ =
        |id: i64| pack.champions.iter().find(|c| c.id == id).map_or(id.to_string(), |c| c.name.clone());
    let mut out: Vec<Candidate> = by_pair
        .into_iter()
        .filter(|(_, (champions, _))| champions.len() >= CANDIDATE_CHAMPIONS)
        .map(|(pair, (champions, refs))| {
            let mut roles = BTreeMap::new();
            for r in champions.iter().flat_map(|c| input.roles.get(c).into_iter().flatten()) {
                *roles.entry(r.clone()).or_default() += 1;
            }
            let aramkit_confirmed =
                champions.iter().filter(|c| input.aramkit.get(c).is_some_and(|p| p.contains(&pair))).count();
            Candidate {
                pair: [name(pair[0]), name(pair[1])],
                champions: champions.iter().map(|c| champ(*c)).collect(),
                roles,
                aramkit_confirmed,
                refs,
            }
        })
        .collect();
    out.sort_by(|a, b| b.champions.len().cmp(&a.champions.len()).then_with(|| a.pair.cmp(&b.pair)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // Augments: 1 Steel Your Heart, 2 Tank Engine, 3 Goliath, 4 Heavy Hitter, 5 Archmage,
    // 6 Shrink Engine. Champions: 1 Annie, 22 Ashe, 23 Tryndamere, 80 Pantheon.
    // Tiers by augment 1..6 — Pantheon: S A B C D ?   Ashe: B B B B S ?   Annie: A A - - - -
    // Tryndamere: A D - - - -
    const PACK: &str = r#"{"patch": "16.23", "aramhex_seq": 24,
      "augments": [{"id": 1, "name": "Steel Your Heart", "rarity": "prismatic"},
                   {"id": 2, "name": "Tank Engine", "rarity": "prismatic"},
                   {"id": 3, "name": "Goliath", "rarity": "gold"},
                   {"id": 4, "name": "Heavy Hitter", "rarity": "silver"},
                   {"id": 5, "name": "Archmage", "rarity": "prismatic"},
                   {"id": 6, "name": "Shrink Engine", "rarity": "gold"}],
      "champions": [{"id": 1, "name": "Annie", "alias": "Annie"},
                    {"id": 22, "name": "Ashe", "alias": "Ashe"},
                    {"id": 23, "name": "Tryndamere", "alias": "Tryndamere"},
                    {"id": 80, "name": "Pantheon", "alias": "Pantheon"}],
      "tiers": {"80": "SABCD?", "22": "BBBBS?", "1": "AA----", "23": "AD----"}}"#;

    fn combo(id: i64, champion: &str, augments: &[&str], types: &[&str]) -> Combo {
        Combo {
            id,
            champion: champion.into(),
            augments: augments.iter().map(|a| a.to_string()).collect(),
            types: types.iter().map(|t| t.to_string()).collect(),
            url: format!("https://arammayhem.com/combo/{id}/"),
        }
    }

    fn run(combos: &[Combo], aramkit: &[(i64, Vec<[i64; 2]>)]) -> Auto {
        run_on(&DataPack::from_json(PACK).unwrap(), combos, aramkit)
    }

    fn run_on(pack: &DataPack, combos: &[Combo], aramkit: &[(i64, Vec<[i64; 2]>)]) -> Auto {
        run_with_games(pack, combos, aramkit, &|_, _| Some(10_000)).unwrap()
    }

    /// `run_on` with AramHex games of its own, so a "?" cell can be a stray.
    fn run_with_games(
        pack: &DataPack,
        combos: &[Combo],
        aramkit: &[(i64, Vec<[i64; 2]>)],
        games: &dyn Fn(i64, i64) -> Option<u64>,
    ) -> Result<Auto, String> {
        let roles = BTreeMap::from([(80, vec!["fighter".to_string()]), (22, vec!["marksman".to_string()])]);
        let aramkit: BTreeMap<i64, Vec<[i64; 2]>> = aramkit.iter().cloned().collect();
        let refs = |id: i64| format!("ak/{id}.json");
        build(&Inputs {
            pack,
            roles: &roles,
            combos,
            aramkit: &aramkit,
            aramkit_ref: &refs,
            left_out: &BTreeSet::new(),
            fits: &|_, _| true,
            fits_new: &|_, _| true,
            games,
        })
    }

    fn members(s: &Style) -> Vec<i64> {
        s.core.clone()
    }

    #[test]
    fn a_curated_chain_becomes_an_auto_entry() {
        let a =
            run(&[combo(591, "Pantheon", &["Quest: Steel Your Heart", "Tank Engine", "Goliath"], &[])], &[]);
        assert_eq!(a.styles.len(), 1);
        let s = &a.styles[0];
        assert_eq!(s.id, "auto-pantheon-steel-your-heart-tank-engine");
        assert_eq!(s.name, "Steel Your Heart chain");
        assert_eq!((members(s), s.full, s.champions.clone()), (vec![1, 2, 3], 3, vec![80]));
        assert_eq!((s.kind, s.source, s.play.as_str()), (Kind::Champion, Source::Auto, ""));
        let r = &a.review[0];
        assert_eq!(r.core, vec!["Steel Your Heart", "Tank Engine", "Goliath"]);
        assert_eq!(
            (r.id.as_str(), r.sources.clone()),
            ("auto-pantheon-steel-your-heart-tank-engine", vec!["arammayhem".to_string()])
        );
        assert_eq!(r.refs, vec!["https://arammayhem.com/combo/591/"]);
    }

    #[test]
    fn the_gate_drops_a_chain_with_a_weak_augment_or_one_card_left() {
        // Archmage (5) is D on Pantheon: the gate drops that chain. It has no data on Annie, so it
        // leaves her chain, and one card is too few.
        let a = run(
            &[
                combo(1, "Pantheon", &["Tank Engine", "Archmage"], &[]),
                combo(2, "Annie", &["Steel Your Heart", "Archmage"], &[]),
                combo(3, "Pantheon", &["Tank Engine", "Shrink Engine"], &[]), // few games passes
            ],
            &[],
        );
        assert_eq!(a.styles.iter().map(members).collect::<Vec<_>>(), vec![vec![2, 6]]);
        assert!(a.log[1].contains("2 chains by the tier gate"), "{:?}", a.log);
    }

    #[test]
    fn the_log_names_the_chains_a_letter_from_fewer_games_drops() {
        // Archmage (5) is D on Pantheon with no number behind it (fewer games); Tank Engine (2) is D
        // on Tryndamere with a number. The gate drops both chains; only Pantheon's is named.
        let mut pack = DataPack::from_json(PACK).unwrap();
        pack.rates.insert(80, vec![5500, 5300, 5000, 4800, 0, 0]);
        pack.rates.insert(23, vec![5200, 4500, 0, 0, 0, 0]);
        let combos = [
            combo(1, "Pantheon", &["Tank Engine", "Archmage"], &[]),
            combo(2, "Tryndamere", &["Steel Your Heart", "Tank Engine"], &[]),
        ];
        let a = run_on(&pack, &combos, &[]);
        assert!(a.styles.is_empty());
        assert!(a.log[1].contains("2 chains by the tier gate"), "{:?}", a.log);
        let named: Vec<&String> = a.log.iter().filter(|l| l.contains("letter from fewer games")).collect();
        assert_eq!(
            named,
            ["  Tier gate, letter from fewer games: Pantheon: Tank Engine + Archmage (Archmage D)"]
        );
        assert_eq!(a.log.iter().position(|l| l == named[0]), Some(2), "right under the counts: {:?}", a.log);
    }

    #[test]
    fn a_chain_with_two_letters_from_fewer_games_names_both() {
        // Heavy Hitter (4) and Archmage (5) are both D on Pantheon with no number behind them.
        let mut pack = DataPack::from_json(PACK).unwrap();
        pack.tiers.insert(80, "SABDD?".into());
        pack.rates.insert(80, vec![5500, 5300, 5000, 0, 0, 0]);
        let a = run_on(&pack, &[combo(1, "Pantheon", &["Heavy Hitter", "Archmage"], &[])], &[]);
        let named: Vec<&String> = a.log.iter().filter(|l| l.contains("letter from fewer games")).collect();
        assert_eq!(
            named,
            [
                "  Tier gate, letter from fewer games: Pantheon: Heavy Hitter + Archmage (Heavy Hitter D, Archmage D)"
            ]
        );
    }

    #[test]
    fn a_chain_with_a_numbered_d_besides_the_thin_one_is_not_named() {
        // On Tryndamere, Tank Engine (2) is D with a number and Goliath (3) D without one: the
        // chain drops whatever the thin letter says, so it isn't named.
        let mut pack = DataPack::from_json(PACK).unwrap();
        pack.tiers.insert(23, "ADD---".into());
        pack.rates.insert(23, vec![5200, 4500, 0, 0, 0, 0]);
        let a = run_on(&pack, &[combo(1, "Tryndamere", &["Tank Engine", "Goliath"], &[])], &[]);
        assert!(a.styles.is_empty());
        assert!(!a.log.iter().any(|l| l.contains("letter from fewer games")), "{:?}", a.log);
    }

    /// AramHex games: Shrink Engine (6, few games on Pantheon) has `stray` games there; every other
    /// cell has plenty.
    fn stray_shrink_engine(stray: u64) -> impl Fn(i64, i64) -> Option<u64> {
        move |champion, augment| Some(if (champion, augment) == (80, 6) { stray } else { 10_000 })
    }

    fn run_stray(combos: &[Combo], stray: u64) -> Auto {
        run_with_games(&DataPack::from_json(PACK).unwrap(), combos, &[], &stray_shrink_engine(stray)).unwrap()
    }

    #[test]
    fn a_stray_member_leaves_its_chain_and_the_chain_stays_with_two_or_more() {
        // Shrink Engine reads few games on Pantheon, from 5 games in a patch: it came some other way.
        let a = run_stray(&[combo(1, "Pantheon", &["Tank Engine", "Goliath", "Shrink Engine"], &[])], 5);
        let kept: Vec<(&str, Vec<i64>)> = a.styles.iter().map(|s| (s.id.as_str(), members(s))).collect();
        assert_eq!(kept, vec![("auto-pantheon-tank-engine-goliath", vec![2, 3])]);
        assert!(
            a.log[1].ends_with("; rescued 1 chains by dropping 1 never-offered augments."),
            "{:?}",
            a.log
        );
    }

    #[test]
    fn a_stray_shared_member_no_longer_joins_two_chains() {
        // Shrink Engine is the second card the two chains share; without it they share one, so
        // each ships on its own and takes its id from the cards it has left.
        let combos = [
            combo(1, "Pantheon", &["Tank Engine", "Shrink Engine", "Goliath"], &[]),
            combo(2, "Pantheon", &["Tank Engine", "Shrink Engine", "Heavy Hitter"], &[]),
        ];
        let ids = |a: &Auto| a.styles.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&run_stray(&combos, 10_000)), ["auto-pantheon-tank-engine-shrink-engine"]);
        assert_eq!(
            ids(&run_stray(&combos, 5)),
            ["auto-pantheon-tank-engine-goliath", "auto-pantheon-tank-engine-heavy-hitter"]
        );
    }

    #[test]
    fn a_chain_left_with_one_member_after_a_stray_goes() {
        let a = run_stray(&[combo(1, "Pantheon", &["Tank Engine", "Shrink Engine"], &[])], 5);
        assert!(a.styles.is_empty(), "{:?}", a.styles);
        assert!(a.log[1].starts_with("Dropped: 1 chains by the tier gate,"), "{:?}", a.log);
    }

    #[test]
    fn the_stray_floor_is_thirty_games() {
        let chain = [combo(1, "Pantheon", &["Tank Engine", "Goliath", "Shrink Engine"], &[])];
        assert_eq!(members(&run_stray(&chain, 29).styles[0]), [2, 3]);
        assert_eq!(members(&run_stray(&chain, 30).styles[0]), [2, 3, 6]);
    }

    #[test]
    fn a_few_games_card_without_games_fails_the_build() {
        // Every "?" letter came from AramHex's games, so a missing cell is a mismatch, not a stray.
        let none_for_shrink_engine =
            |champion, augment| if (champion, augment) == (80, 6) { None } else { Some(10_000) };
        let chain = [combo(1, "Pantheon", &["Tank Engine", "Goliath", "Shrink Engine"], &[])];
        let err = run_with_games(&DataPack::from_json(PACK).unwrap(), &chain, &[], &none_for_shrink_engine)
            .map(|a| a.styles.len())
            .unwrap_err();
        assert!(err.contains("Pantheon") && err.contains("Shrink Engine"), "{err}");
    }

    #[test]
    fn a_lettered_member_stays_offered_whatever_its_games() {
        // A letter needs far more than a stray's games, so a letter never asks for them.
        let chain = [combo(1, "Pantheon", &["Steel Your Heart", "Tank Engine"], &[])];
        for games in [&(|_, _| None) as &dyn Fn(i64, i64) -> Option<u64>, &|_, _| Some(0)] {
            let a = run_with_games(&DataPack::from_json(PACK).unwrap(), &chain, &[], games).unwrap();
            assert_eq!(a.styles.iter().map(members).collect::<Vec<_>>(), [vec![1, 2]]);
        }
    }

    #[test]
    fn the_gate_passes_c_or_better_and_few_games_from_the_stray_floor() {
        let pack = DataPack::from_json(PACK).unwrap();
        let passes_at = |stray: u64, champion: i64, augment: i64| {
            passes(&pack, &stray_shrink_engine(stray), champion, augment).unwrap()
        };
        assert!(!passes_at(5, 80, 6), "few games from a stray's games");
        assert!(passes_at(30, 80, 6), "few games at the floor");
        assert!(passes_at(5, 80, 4), "C");
        assert!(!passes_at(5, 80, 5), "D");
        assert!(!passes_at(5, 1, 4), "no data (Annie, Heavy Hitter)");
        // A D is a letter: offered without asking for games, though the gate fails it.
        assert_eq!(offered(&pack, &|_, _| None, 80, 5), Ok(true), "D");
    }

    #[test]
    fn a_never_offered_member_leaves_its_chain_and_the_chain_stays_with_two_or_more() {
        let a = run(
            &[
                // Archmage has no data on Annie: it goes, and Steel Your Heart + Tank Engine stay.
                combo(1, "Annie", &["Steel Your Heart", "Tank Engine", "Archmage"], &[]),
                // One member left: dropped, and counted with the gate.
                combo(2, "Annie", &["Steel Your Heart", "Archmage"], &[]),
                // Archmage is D on Pantheon, offered but weak: the gate drops the chain as today.
                combo(3, "Pantheon", &["Tank Engine", "Archmage", "Goliath"], &[]),
                // Archmage goes (no data on Tryndamere), and then Tank Engine, D on him, gates the
                // two left. Not counted as rescued.
                combo(4, "Tryndamere", &["Steel Your Heart", "Tank Engine", "Archmage"], &[]),
            ],
            &[],
        );
        let kept: Vec<(Vec<i64>, Vec<i64>)> =
            a.styles.iter().map(|s| (s.champions.clone(), members(s))).collect();
        assert_eq!(kept, vec![(vec![1], vec![1, 2])]);
        let s = &a.styles[0];
        assert_eq!(s.id, "auto-annie-steel-your-heart-tank-engine");
        assert_eq!(
            (s.full, s.source, s.play.as_str(), s.fun, s.why.as_str()),
            (2, Source::Auto, "", false, "")
        );
        assert!(a.log[1].starts_with("Dropped: 3 chains by the tier gate,"), "{:?}", a.log);
        assert!(
            a.log[1].ends_with("; rescued 1 chains by dropping 1 never-offered augments."),
            "{:?}",
            a.log
        );
    }

    #[test]
    fn a_rescued_chain_combines_with_one_that_shares_two_members() {
        let a = run(
            &[
                combo(1, "Annie", &["Steel Your Heart", "Archmage", "Tank Engine"], &[]),
                combo(2, "Annie", &["Tank Engine", "Steel Your Heart"], &[]),
            ],
            &[],
        );
        assert_eq!(a.styles.len(), 1, "{:?}", a.styles);
        assert_eq!(members(&a.styles[0]).len(), 2);
        assert_eq!(a.review[0].refs.len(), 2, "both chains' pages stay on the entry");
        assert!(
            a.log[1].ends_with("; rescued 1 chains by dropping 1 never-offered augments."),
            "{:?}",
            a.log
        );
    }

    #[test]
    fn unknown_names_are_trimmed_and_short_chains_dropped() {
        let a = run(
            &[
                combo(1, "Pantheon", &["Tank Engine", "Void Rift", "Goliath"], &[]),
                combo(2, "Pantheon", &["Executioner", "Steel Your Heart"], &[]),
                combo(3, "Nobody", &["Tank Engine", "Goliath"], &[]),
            ],
            &[],
        );
        assert_eq!(a.styles.iter().map(members).collect::<Vec<_>>(), vec![vec![2, 3]]);
        assert!(a.log[1].contains("1 with under 2 known augments"), "{:?}", a.log);
        assert!(a.log[1].contains("2 augment names not in Mayhem; 1 unknown champions"), "{:?}", a.log);
    }

    #[test]
    fn chains_sharing_two_members_combine_and_one_member_does_not() {
        let a = run(
            &[
                combo(1, "Pantheon", &["Steel Your Heart", "Tank Engine"], &[]),
                combo(2, "Pantheon", &["Tank Engine", "Steel Your Heart", "Goliath"], &[]),
                combo(3, "Pantheon", &["Tank Engine", "Shrink Engine"], &[]), // shares only Tank Engine
            ],
            &[(80, vec![[2, 3]])], // ARAMKit: Tank Engine + Goliath on Pantheon
        );
        assert_eq!(a.styles.len(), 2);
        let tank = &a.styles[0];
        // Tank Engine: both sources, 3 chains. Goliath: both, 2. Steel Your Heart: one source, 2.
        assert_eq!(members(tank), vec![2, 3, 1]);
        assert_eq!(tank.id, "auto-pantheon-tank-engine-goliath");
        assert_eq!(a.review[0].sources, vec!["aramkit", "arammayhem"]);
        assert_eq!(a.review[0].refs.len(), 3);
        assert_eq!(members(&a.styles[1]), vec![2, 6], "one source sorts after two");
        assert_eq!(a.styles[1].id, "auto-pantheon-tank-engine-shrink-engine");
        assert!(a.log[0].contains("2 with arammayhem, 1 with ARAMKit, 1 with both"), "{:?}", a.log);
    }

    #[test]
    fn a_later_chain_can_join_two_groups() {
        let a = run(
            &[
                combo(1, "Ashe", &["Steel Your Heart", "Tank Engine"], &[]),
                combo(2, "Ashe", &["Goliath", "Heavy Hitter"], &[]),
                combo(3, "Ashe", &["Tank Engine", "Steel Your Heart", "Goliath", "Heavy Hitter"], &[]),
            ],
            &[],
        );
        assert_eq!(a.styles.len(), 1);
        assert_eq!(members(&a.styles[0]).len(), 4);
    }

    #[test]
    fn a_combined_chain_keeps_at_most_five_members() {
        let a = run(
            &[
                combo(1, "Ashe", &["Steel Your Heart", "Tank Engine", "Goliath"], &[]),
                combo(
                    2,
                    "Ashe",
                    &["Steel Your Heart", "Tank Engine", "Heavy Hitter", "Archmage", "Shrink Engine"],
                    &[],
                ),
            ],
            &[],
        );
        // Steel Your Heart and Tank Engine are in both chains, so they lead; Shrink Engine, seen
        // last with one chain, is the one left out.
        assert_eq!(members(&a.styles[0]), vec![1, 2, 3, 4, 5]);
        assert_eq!(a.styles[0].full, 5);
    }

    #[test]
    fn aramkit_pairs_add_chains_for_champions_curated_lists_miss() {
        let a = run(&[], &[(22, vec![[5, 6], [5, 77]]), (999, vec![[1, 2]])]);
        assert_eq!(a.styles.len(), 1, "77 isn't a Mayhem augment, 999 isn't a champion");
        let s = &a.styles[0];
        assert_eq!((s.id.as_str(), members(s)), ("auto-ashe-archmage-shrink-engine", vec![5, 6]));
        assert_eq!(a.review[0].sources, vec!["aramkit"]);
        assert_eq!(a.review[0].refs, vec!["ak/22.json"]);
    }

    #[test]
    fn single_augment_traps_become_a_block_list_and_other_labels_are_unused() {
        let a = run(
            &[
                combo(1, "Pantheon", &["Archmage"], &["trap"]),
                combo(2, "Pantheon", &["Goliath"], &["god"]),
                combo(3, "Ashe", &["Quest: Steel Your Heart"], &["trap", "entertainment"]),
            ],
            &[],
        );
        assert!(a.styles.is_empty());
        assert_eq!(a.traps, BTreeMap::from([(22, vec![1]), (80, vec![5])]));
    }

    #[test]
    fn a_combo_of_two_or_more_cards_labelled_trap_is_no_chain() {
        let a = run(
            &[
                combo(1, "Pantheon", &["Tank Engine", "Goliath"], &["trap"]),
                combo(2, "Pantheon", &["Steel Your Heart", "Heavy Hitter"], &["blackTech", "trap"]),
                combo(3, "Pantheon", &["Tank Engine", "Heavy Hitter"], &[]),
            ],
            &[],
        );
        let ids: Vec<&str> = a.styles.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["auto-pantheon-tank-engine-heavy-hitter"]);
        assert!(a.traps.is_empty(), "a trap combo's cards aren't traps one by one: {:?}", a.traps);
        assert_eq!(
            a.log[1],
            "Dropped: 0 chains by the tier gate, 0 with under 2 known augments, 2 combos labelled trap; 0 augment \
             names not in Mayhem; 0 unknown champions; 0 trap augments kept out of their champion's chains; \
             rescued 0 chains by dropping 0 never-offered augments."
        );
    }

    #[test]
    fn pairs_on_many_champions_become_candidates() {
        let few = run(
            &[
                combo(1, "Pantheon", &["Tank Engine", "Goliath"], &[]),
                combo(2, "Ashe", &["Tank Engine", "Goliath"], &[]),
            ],
            &[],
        );
        assert!(few.candidates.is_empty(), "2 champions are too few");
        let pack = DataPack::from_json(PACK).unwrap();
        let champions = [1, 2, 3, 4, 5, 6, 7, 22];
        let found: Vec<Found> = champions
            .iter()
            .enumerate()
            .map(|(order, c)| Found {
                champion: *c,
                members: vec![2, 3],
                source: ARAMMAYHEM,
                reference: format!("r{c}"),
                order,
                dropped: 0,
            })
            .collect();
        let aramkit = BTreeMap::from([(22, vec![[2, 3]])]);
        let roles = BTreeMap::from([(22, vec!["marksman".to_string()])]);
        let input = Inputs {
            pack: &pack,
            roles: &roles,
            combos: &[],
            aramkit: &aramkit,
            aramkit_ref: &|_| String::new(),
            left_out: &BTreeSet::new(),
            fits: &|_, _| true,
            fits_new: &|_, _| true,
            games: &|_, _| Some(10_000),
        };
        let c = candidates(&input, &found);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].pair, ["Tank Engine".to_string(), "Goliath".to_string()]);
        assert_eq!((c[0].champions.len(), c[0].refs.len(), c[0].aramkit_confirmed), (8, 5, 1));
        assert_eq!(c[0].roles, BTreeMap::from([("marksman".to_string(), 1)]));
    }

    #[test]
    fn ties_go_to_the_member_seen_in_the_earliest_chain() {
        // [SYH, TE], then [GOL, HH, SYH], then [GOL, HH, TE]: the third joins the second, then takes
        // in the first. Every member is in two chains of one source, so the earliest chain decides.
        let a = run(
            &[
                combo(1, "Ashe", &["Steel Your Heart", "Tank Engine"], &[]),
                combo(2, "Ashe", &["Goliath", "Heavy Hitter", "Steel Your Heart"], &[]),
                combo(3, "Ashe", &["Goliath", "Heavy Hitter", "Tank Engine"], &[]),
            ],
            &[],
        );
        assert_eq!(a.styles.len(), 1);
        assert_eq!(members(&a.styles[0]), vec![1, 2, 3, 4]);
        assert_eq!(a.styles[0].id, "auto-ashe-steel-your-heart-tank-engine");
    }

    #[test]
    fn a_champions_traps_stay_out_of_its_chains() {
        let a = run(
            &[
                combo(1, "Ashe", &["Goliath"], &["trap"]),
                combo(2, "Ashe", &["Steel Your Heart", "Tank Engine", "Goliath"], &[]),
                combo(3, "Ashe", &["Goliath", "Heavy Hitter"], &[]),
                combo(4, "Pantheon", &["Tank Engine", "Goliath"], &[]), // not a trap for Pantheon
            ],
            &[(22, vec![[3, 6]])],
        );
        let chains: Vec<(i64, Vec<i64>)> = a.styles.iter().map(|s| (s.champions[0], members(s))).collect();
        assert_eq!(chains, vec![(22, vec![1, 2]), (80, vec![2, 3])]);
        assert!(a.log[1].contains("3 trap augments kept out"), "{:?}", a.log);
        assert!(a.log[1].contains("2 with under 2 known augments"), "{:?}", a.log);
    }

    // One champion (Pantheon, every card B) with named cards, for the naming tests.
    fn named_run(cards: &[&str], chains: &[&[&str]]) -> Auto {
        named_run_leaving_out(cards, chains, &[])
    }

    fn named_run_leaving_out(cards: &[&str], chains: &[&[&str]], left_out: &[&str]) -> Auto {
        named_run_fitting(cards, chains, left_out, &|_, _| true, &|_, _| true)
    }

    /// `fits` for a name a chain keeps, `fits_new` for a name the rule gives it.
    fn named_run_fitting(
        cards: &[&str],
        chains: &[&[&str]],
        left_out: &[&str],
        fits: &dyn Fn(&str, u32) -> bool,
        fits_new: &dyn Fn(&str, u32) -> bool,
    ) -> Auto {
        let left_out: BTreeSet<String> = left_out.iter().map(|s| s.to_string()).collect();
        let augments: Vec<String> = cards
            .iter()
            .enumerate()
            .map(|(i, n)| format!(r#"{{"id": {}, "name": "{n}", "rarity": "gold"}}"#, i + 1))
            .collect();
        let json = format!(
            r#"{{"patch": "16.23", "aramhex_seq": 24, "augments": [{}],
              "champions": [{{"id": 80, "name": "Pantheon", "alias": "Pantheon"}}],
              "tiers": {{"80": "{}"}}}}"#,
            augments.join(","),
            "B".repeat(cards.len())
        );
        let pack = DataPack::from_json(&json).unwrap();
        let roles = BTreeMap::new();
        let combos: Vec<Combo> =
            chains.iter().enumerate().map(|(i, c)| combo(i as i64 + 1, "Pantheon", c, &[])).collect();
        let aramkit = BTreeMap::new();
        let refs = |id: i64| format!("ak/{id}.json");
        build(&Inputs {
            pack: &pack,
            roles: &roles,
            combos: &combos,
            aramkit: &aramkit,
            aramkit_ref: &refs,
            left_out: &left_out,
            fits,
            fits_new,
            games: &|_, _| Some(10_000),
        })
        .unwrap()
    }

    fn names(a: &Auto) -> Vec<(&str, &str)> {
        a.styles.iter().map(|s| (s.id.as_str(), s.name.as_str())).collect()
    }

    fn name_of<'a>(a: &'a Auto, id: &str) -> &'a str {
        &a.styles.iter().find(|s| s.id == id).unwrap_or_else(|| panic!("{id} in {:?}", names(a))).name
    }

    #[test]
    fn chains_that_share_a_first_card_are_named_by_the_card_that_tells_them_apart() {
        // A single chain lists its cards by id (nothing else tells them apart), so each chain's
        // first card has the lowest id of its chain.
        let a = named_run(
            &[
                "Eureka",
                "Mad Scientist",
                "X",
                "One Hit Wonder",
                "Jeweled Gauntlet",
                "Vulnerability",
                "Z",
                "Big Shot",
                "Y",
            ],
            &[
                &["Jeweled Gauntlet", "Vulnerability", "Z"],
                &["Jeweled Gauntlet", "Big Shot"],
                &["Eureka", "Mad Scientist", "X"],
                &["Eureka", "One Hit Wonder"],
                &["Big Shot", "Y"],
            ],
        );
        assert_eq!(a.styles.len(), 5, "{:?}", names(&a));
        assert_eq!(name_of(&a, "auto-pantheon-eureka-mad-scientist"), "Mad Scientist chain");
        assert_eq!(name_of(&a, "auto-pantheon-eureka-one-hit-wonder"), "One Hit Wonder chain");
        assert_eq!(name_of(&a, "auto-pantheon-big-shot-y"), "Big Shot chain");
        assert_eq!(name_of(&a, "auto-pantheon-jeweled-gauntlet-vulnerability"), "Vulnerability chain");
        // "Big Shot chain" is taken, so this one keeps its first card.
        assert_eq!(name_of(&a, "auto-pantheon-jeweled-gauntlet-big-shot"), "Jeweled Gauntlet chain");
    }

    /// A stand-in for the overlay's fit: a name fits when it has at most `max` characters.
    fn short(max: usize) -> impl Fn(&str, u32) -> bool {
        move |name, _| name.chars().count() <= max
    }

    #[test]
    fn a_chain_whose_name_does_not_fit_takes_the_card_that_tells_it_apart() {
        // "Ultimate Awakening chain" (24) is too long at 20; "Zealot chain" (12) fits.
        // Cards by id: Ultimate Awakening 1, Big Shot 2, Zealot 3, so each chain's first card leads.
        let a = named_run_fitting(
            &["Ultimate Awakening", "Big Shot", "Zealot"],
            &[&["Ultimate Awakening", "Zealot"], &["Big Shot", "Zealot"]],
            &[],
            &short(20),
            &short(20),
        );
        assert_eq!(name_of(&a, "auto-pantheon-ultimate-awakening-zealot"), "Zealot chain");
        // Big Shot's chain fits as it is and keeps its name.
        assert_eq!(name_of(&a, "auto-pantheon-big-shot-zealot"), "Big Shot chain");
        // The counts come first, then the rename.
        assert!(a.log[0].starts_with("Auto chains: 2 "), "{:?}", a.log);
        assert_eq!(
            a.log[2..],
            [
                r#"  auto-pantheon-ultimate-awakening-zealot: "Ultimate Awakening chain" doesn't fit a card's note; named "Zealot chain""#
            ]
        );
    }

    #[test]
    fn a_chain_with_no_fitting_free_name_is_left_out_and_said_so() {
        let a = named_run_fitting(
            &["Ultimate Awakening", "Ultimate Unstoppable"],
            &[&["Ultimate Awakening", "Ultimate Unstoppable"]],
            &[],
            &short(20),
            &short(20),
        );
        assert!(a.styles.is_empty(), "{:?}", names(&a));
        assert!(a.log[0].starts_with("Auto chains: 0 "), "{:?}", a.log);
        assert!(
            a.log.iter().any(|l| l.contains("auto-pantheon-ultimate-awakening-ultimate-unstoppable")
                && l.contains("no name fits a card's note")),
            "{:?}",
            a.log
        );
    }

    #[test]
    fn a_colliding_chain_skips_a_free_name_that_does_not_fit() {
        // Both start with Eureka; the second's distinct card makes too long a name, so it takes
        // its first card, which is free once the first chain has taken its own distinct card.
        let a = named_run_fitting(
            &["Eureka", "Mad Scientist", "The Boom and the Bass"],
            &[&["Eureka", "Mad Scientist"], &["Eureka", "The Boom and the Bass"]],
            &[],
            &short(20),
            &short(20),
        );
        assert_eq!(name_of(&a, "auto-pantheon-eureka-mad-scientist"), "Mad Scientist chain");
        assert_eq!(name_of(&a, "auto-pantheon-eureka-the-boom-and-the-bass"), "Eureka chain");
        assert_eq!(a.log.len(), 2, "a collision is renamed without a line: {:?}", a.log);
    }

    #[test]
    fn only_a_name_given_because_a_chain_s_own_did_not_fit_needs_room_to_spare() {
        // Names fit at 22 characters, and leave room to spare at 20. "Jeweled Gauntlet chain" (22)
        // stays. The Eureka chains collide, and a collision's name needs only to fit: "Scopier
        // Weapons chain" (21). "Ultimate Awakening chain" (24) doesn't fit, so its new name must
        // leave room, and "Phenomenal Evil chain" (21) doesn't: with no other, it's left out.
        let a = named_run_fitting(
            &[
                "Jeweled Gauntlet",
                "Vulnerability",
                "Eureka",
                "Mad Scientist",
                "Scopier Weapons",
                "Ultimate Awakening",
                "Phenomenal Evil",
            ],
            &[
                &["Jeweled Gauntlet", "Vulnerability"],
                &["Eureka", "Mad Scientist"],
                &["Eureka", "Scopier Weapons"],
                &["Ultimate Awakening", "Phenomenal Evil"],
            ],
            &[],
            &short(22),
            &short(20),
        );
        assert_eq!(name_of(&a, "auto-pantheon-jeweled-gauntlet-vulnerability"), "Jeweled Gauntlet chain");
        assert_eq!(name_of(&a, "auto-pantheon-eureka-mad-scientist"), "Mad Scientist chain");
        assert_eq!(name_of(&a, "auto-pantheon-eureka-scopier-weapons"), "Scopier Weapons chain");
        assert!(a.log[0].starts_with("Auto chains: 3 "), "{:?}", a.log);
        // The collisions are renamed without a line; the misfit is said.
        assert_eq!(
            a.log[2..],
            ["  auto-pantheon-ultimate-awakening-phenomenal-evil: no name fits a card's note; left out"]
        );
    }

    #[test]
    fn a_chain_whose_two_single_cards_are_taken_is_named_by_both() {
        let a = named_run(
            &["Eureka", "Big Shot", "Y", "Wonder", "V"],
            &[&["Eureka", "Big Shot"], &["Eureka", "Wonder"], &["Big Shot", "Y"], &["Wonder", "V"]],
        );
        assert_eq!(a.styles.len(), 4, "{:?}", names(&a));
        // "Big Shot chain" and "Wonder chain" belong to chains that don't collide.
        assert_eq!(name_of(&a, "auto-pantheon-big-shot-y"), "Big Shot chain");
        assert_eq!(name_of(&a, "auto-pantheon-wonder-v"), "Wonder chain");
        // The first of the two takes its first card; the other has neither card left.
        assert_eq!(name_of(&a, "auto-pantheon-eureka-big-shot"), "Eureka chain");
        assert_eq!(name_of(&a, "auto-pantheon-eureka-wonder"), "Eureka + Wonder chain");
    }

    #[test]
    fn names_that_do_not_collide_stay_as_they_are() {
        let a = named_run(
            &["Eureka", "Mad Scientist", "Big Shot", "Y"],
            &[&["Eureka", "Mad Scientist"], &["Big Shot", "Y"]],
        );
        assert_eq!(
            names(&a),
            vec![
                ("auto-pantheon-eureka-mad-scientist", "Eureka chain"),
                ("auto-pantheon-big-shot-y", "Big Shot chain")
            ]
        );
    }

    #[test]
    fn a_chain_whose_only_twin_is_left_out_keeps_its_name() {
        // Yuumi's shape: skip_auto drops one of her two Circle of Death chains.
        let a = named_run_leaving_out(
            &["Circle of Death", "Critical Healing", "X", "Tank Engine"],
            &[&["Circle of Death", "Critical Healing", "X"], &["Circle of Death", "Tank Engine"]],
            &["auto-pantheon-circle-of-death-critical-healing"],
        );
        assert_eq!(name_of(&a, "auto-pantheon-circle-of-death-tank-engine"), "Circle of Death chain");
    }

    #[test]
    fn chains_that_are_all_left_out_change_no_name() {
        // Lucian's shape: both Jeweled Gauntlet chains are skipped, and a shipped chain is called
        // after one's second card.
        let a = named_run_leaving_out(
            &["Jeweled Gauntlet", "Vulnerability", "Big Shot", "Y"],
            &[&["Jeweled Gauntlet", "Vulnerability"], &["Jeweled Gauntlet", "Big Shot"], &["Big Shot", "Y"]],
            &["auto-pantheon-jeweled-gauntlet-vulnerability", "auto-pantheon-jeweled-gauntlet-big-shot"],
        );
        assert_eq!(name_of(&a, "auto-pantheon-big-shot-y"), "Big Shot chain");
        assert_eq!(name_of(&a, "auto-pantheon-jeweled-gauntlet-vulnerability"), "Jeweled Gauntlet chain");
        assert_eq!(name_of(&a, "auto-pantheon-jeweled-gauntlet-big-shot"), "Jeweled Gauntlet chain");
    }

    #[test]
    fn a_chain_that_is_left_out_reserves_no_name() {
        // "Mad Scientist chain" belongs to a chain that won't ship, so a shipped twin may take it.
        let a = named_run_leaving_out(
            &["Eureka", "Mad Scientist", "One Hit Wonder", "Q"],
            &[&["Eureka", "Mad Scientist"], &["Eureka", "One Hit Wonder"], &["Mad Scientist", "Q"]],
            &["auto-pantheon-mad-scientist-q"],
        );
        assert_eq!(name_of(&a, "auto-pantheon-eureka-mad-scientist"), "Mad Scientist chain");
        assert_eq!(name_of(&a, "auto-pantheon-eureka-one-hit-wonder"), "One Hit Wonder chain");
    }

    #[test]
    fn slugs_are_plain() {
        assert_eq!(slug("Quest: Wooglet's Witchcap"), "quest-wooglet-s-witchcap");
        assert_eq!(slug("BEES!!!"), "bees");
    }
}
