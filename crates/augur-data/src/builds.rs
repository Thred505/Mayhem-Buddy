//! A champion's builds, read from the ARAMKit champion file the data build already fetches: the
//! families (AP, AD, Tank) played enough to count, each one's items, and the augments measured to
//! go with each. The counts and rates they're chosen by never leave this module; the digest keeps
//! ids only.

use crate::aramkit::{self, archetype_family};
use crate::items::{Items, base_id};
use augur_core::styles::Family;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A family is a build when it has this share of the champion's archetyped games…
pub const MIN_SHARE: f64 = 0.15;
/// …and this many games. The most-played family is a build anyway.
pub const MIN_GAMES: u64 = 20_000;
/// Two families with this share each give a champion a real choice: only those champions' links
/// say anything about other champions' cards.
pub const CHOICE_SHARE: f64 = 0.05;
/// A measured link: the augment's holders build the item in that slot at least this many times as
/// often as all of the champion's players…
pub const MIN_LIFT: f64 = 2.0;
/// …over at least this many games.
pub const MIN_LINK_GAMES: u64 = 1000;
/// An augment linked to two builds leans to one only when its link there is this many times the
/// other's.
pub const LINK_LEAD: f64 = 1.5;
pub const MAX_NEXT: usize = 3;
pub const MAX_SETS: usize = 5;
/// A starting set needs this many games, summed over the build's archetypes' routes.
pub const MIN_START_GAMES: u64 = 1_000;

/// `builds` in a champion file: the raw scope ("unfiltered") is the one with augment links; the
/// scope ARAMKit's site shows ("filtered") is the one item paths are read from.
#[derive(Debug, Default, Deserialize)]
pub struct Scopes {
    #[serde(default)]
    pub unfiltered: Scope,
    #[serde(default)]
    pub filtered: Scope,
}

#[derive(Debug, Default, Deserialize)]
pub struct Scope {
    #[serde(default)]
    pub archetypes: Vec<Archetype>,
}

/// One of ARAMKit's build kinds for the champion ("ap", "crit", "tank", …).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Archetype {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub sample_count: u64,
    #[serde(default)]
    pub profiles: Vec<Profile>,
}

impl Archetype {
    /// Its item sets: each one's games and item ids.
    pub fn sets(&self) -> impl Iterator<Item = (u64, impl Iterator<Item = i64> + '_)> + '_ {
        self.profiles.iter().map(|p| (p.sample_count, p.item_set.iter().map(|i| i.id)))
    }
}

/// An item set of three, with the orders it was bought in.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    #[serde(default)]
    pub sample_count: u64,
    /// How often its games were won, a fraction; read only for item paths.
    #[serde(default)]
    pub win_rate: Option<f64>,
    #[serde(default)]
    pub item_set: Vec<Piece>,
    #[serde(default)]
    pub routes: Vec<Route>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Piece {
    pub id: i64,
    /// Augments whose holders build this item in this slot, with how often they do.
    #[serde(default)]
    pub augment_specific: Vec<Holders>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Holders {
    pub id: i64,
    #[serde(default)]
    pub sample_count: u64,
    #[serde(default)]
    pub pick_rate: f64,
    #[serde(default)]
    pub slot: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Route {
    #[serde(default)]
    pub sample_count: u64,
    #[serde(default)]
    pub purchase_order: Vec<Id>,
    #[serde(default)]
    pub later_items: Vec<Later>,
    /// The items this route's games started with, at 0:00.
    #[serde(default)]
    pub starters: Vec<Starter>,
}

/// One starting set: its items in buying order, a repeated item once per copy.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Starter {
    #[serde(default)]
    pub sample_count: u64,
    #[serde(default)]
    pub items: Vec<Id>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Later {
    #[serde(default)]
    pub sample_count: u64,
    pub item: Id,
}

#[derive(Debug, Default, Deserialize)]
pub struct Id {
    pub id: i64,
}

/// `items` in a champion file: how often all of the champion's players build each item in each
/// slot, the base a link is measured against (unfiltered) and where 4th items come from (filtered).
#[derive(Debug, Default, Deserialize)]
pub struct ItemScopes {
    #[serde(default)]
    pub unfiltered: SlotScope,
    #[serde(default)]
    pub filtered: SlotScope,
}

#[derive(Debug, Default, Deserialize)]
pub struct SlotScope {
    #[serde(default)]
    pub slots: BTreeMap<String, Vec<SlotItem>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotItem {
    pub id: i64,
    /// Its share of all the champion's buys in that slot.
    #[serde(default)]
    pub pick_rate: f64,
    #[serde(default)]
    pub sample_count: u64,
    /// How often games with it in that slot were won, a fraction; read only for 4th items.
    #[serde(default)]
    pub win_rate: Option<f64>,
}

/// One build as the digest keeps it: ids and ARAMKit's archetype keys, no counts or rates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Build {
    pub family: Family,
    /// The archetypes it's made of, most played first ("crit", "on_hit"). The text leans read them.
    pub keys: Vec<String>,
    /// The most-played item set, in its most-played purchase order.
    pub items: Vec<i64>,
    /// Up to `MAX_NEXT` items that order buys next.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub next: Vec<i64>,
    /// Up to `MAX_SETS` item sets, most played first, each in its most-played purchase order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sets: Vec<Vec<i64>>,
    /// Augments measured to go with this build more than with the champion's other builds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked: Vec<i64>,
    /// The starting set its archetypes' routes began with most (`starters`), in buying order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub starters: Vec<i64>,
}

/// A champion's builds and the augments measured with them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChampionBuilds {
    /// The families at the bar, the most-played first.
    pub builds: Vec<Build>,
    /// Augments measured with two of the builds alike: they lean to neither, and nothing else is
    /// asked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub split: Vec<i64>,
    /// For a champion with a real choice (`CHOICE_SHARE`): each family's measured augments, over
    /// all of its archetypes. Other champions' cards read these.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub links: BTreeMap<Family, Vec<i64>>,
}

/// The builds in one champion file; `None` when it lists no archetypes.
pub fn read(archetypes: &[Archetype], slots: &SlotScope, items: &Items) -> Option<ChampionBuilds> {
    if archetypes.is_empty() {
        return None;
    }
    let families = families(archetypes, items);
    let mut order: Vec<usize> = (0..archetypes.len()).collect();
    order.sort_by_key(|&i| Reverse(archetypes[i].sample_count)); // stable: ties keep file order
    // Families in the order their most-played archetype comes, with their games and archetypes.
    let mut groups: Vec<(Family, u64, Vec<usize>)> = Vec::new();
    for i in order {
        let games = archetypes[i].sample_count;
        match groups.iter_mut().find(|g| g.0 == families[i]) {
            Some(g) => {
                g.1 += games;
                g.2.push(i);
            }
            None => groups.push((families[i], games, vec![i])),
        }
    }
    groups.sort_by_key(|g| Reverse(g.1));
    let total = archetypes.iter().map(|a| a.sample_count).sum::<u64>().max(1) as f64;
    let share = |games: u64| games as f64 / total;
    let kept: Vec<&(Family, u64, Vec<usize>)> = groups
        .iter()
        .enumerate()
        .filter(|(i, g)| *i == 0 || (share(g.1) >= MIN_SHARE && g.1 >= MIN_GAMES))
        .map(|(_, g)| g)
        .collect();
    let links = links(archetypes, &families, slots);
    let mut builds: Vec<Build> = kept.iter().map(|g| build(archetypes, &g.2, g.0, items)).collect();
    // A family whose every set is off the Abyss or unknown has no items to show: not a build.
    builds.retain(|b| !b.items.is_empty());
    let mut split = Vec::new();
    if builds.len() > 1 {
        let kept: Vec<Family> = builds.iter().map(|b| b.family).collect();
        let (linked, both) = measured(&links, &kept);
        for (b, l) in builds.iter_mut().zip(linked) {
            b.linked = l;
        }
        split = both;
    }
    let choice = groups.iter().filter(|g| share(g.1) >= CHOICE_SHARE).count() >= 2;
    let links = if choice {
        links.into_iter().map(|(f, by)| (f, by.into_keys().collect())).collect()
    } else {
        BTreeMap::new()
    };
    Some(ChampionBuilds { builds, split, links })
}

/// Each archetype's family by its items (`aramkit::archetype_family`). A mix, where neither side
/// reaches 1.5 times the other, joins the champion's most-played AP or AD family: Kayle's on-hit
/// builds, made on Nashor's Tooth, join her AP build. A champion with no AP or AD archetype gives a
/// mix its larger side.
fn families(archetypes: &[Archetype], items: &Items) -> Vec<Family> {
    let raw: Vec<aramkit::Family> =
        archetypes.iter().map(|a| archetype_family(&a.key, a.sets(), items)).collect();
    let games = |f: aramkit::Family| -> u64 {
        archetypes.iter().zip(&raw).filter(|(_, r)| **r == f).map(|(a, _)| a.sample_count).sum()
    };
    let (ap, ad) = (games(aramkit::Family::Ap), games(aramkit::Family::Ad));
    let larger = |ap: f64, ad: f64| if ap >= ad { Family::Ap } else { Family::Ad };
    archetypes
        .iter()
        .zip(&raw)
        .map(|(a, r)| match r {
            aramkit::Family::Ap => Family::Ap,
            aramkit::Family::Ad => Family::Ad,
            aramkit::Family::Tank => Family::Tank,
            aramkit::Family::Mix if ap + ad > 0 => larger(ap as f64, ad as f64),
            aramkit::Family::Mix => {
                let (x, y) = aramkit::weights(a.sets(), items);
                larger(x, y)
            }
        })
        .collect()
}

/// One build from its archetypes (`members`, most played first).
fn build(archetypes: &[Archetype], members: &[usize], family: Family, items: &Items) -> Build {
    let mut profiles: Vec<&Profile> = members.iter().flat_map(|&i| &archetypes[i].profiles).collect();
    profiles.sort_by_key(|p| Reverse(p.sample_count)); // stable: ties keep archetype order
    let mut sets: Vec<Vec<i64>> = Vec::new();
    let mut first_route = None;
    for p in profiles {
        let route = most_played(&p.routes);
        let ids = match route {
            Some(r) => known(r.purchase_order.iter().map(|x| x.id), items),
            None => known(p.item_set.iter().map(|x| x.id), items),
        };
        if ids.is_empty() || sets.iter().any(|s| same_items(s, &ids)) {
            continue;
        }
        if sets.is_empty() {
            first_route = route;
        }
        sets.push(ids);
        if sets.len() == MAX_SETS {
            break;
        }
    }
    let main = sets.first().cloned().unwrap_or_default();
    let mut later: Vec<&Later> = first_route.map(|r| r.later_items.iter().collect()).unwrap_or_default();
    later.sort_by_key(|x| Reverse(x.sample_count)); // stable
    let next: Vec<i64> = known(later.iter().map(|x| x.item.id), items)
        .into_iter()
        .filter(|id| !main.contains(id))
        .take(MAX_NEXT)
        .collect();
    let keys = members.iter().map(|&i| archetypes[i].key.clone()).collect();
    let starters = starters(archetypes, members, items);
    Build { family, keys, items: main, next, sets, linked: Vec::new(), starters }
}

/// The starting set the routes of a build's archetypes (`members`) began with most, summed over
/// them, when that's `MIN_START_GAMES` or more. Two sets with the same items in any order are one;
/// it keeps the order of the route that started it most and a repeated item once per copy. A set with an
/// item the Abyss doesn't sell is skipped, and a tie goes to the lower ids.
fn starters(archetypes: &[Archetype], members: &[usize], items: &Items) -> Vec<i64> {
    // Sorted ids -> (games in all, the most games one route started it in, that route's order).
    let mut sets: BTreeMap<Vec<i64>, (u64, u64, Vec<i64>)> = BTreeMap::new();
    let routes = members.iter().flat_map(|&i| &archetypes[i].profiles).flat_map(|p| &p.routes);
    for s in routes.flat_map(|r| &r.starters) {
        let order: Vec<i64> = s.items.iter().map(|x| base_id(x.id)).collect();
        if order.is_empty() || !order.iter().all(|id| items.by_id.contains_key(id)) {
            continue;
        }
        let mut key = order.clone();
        key.sort();
        let set = sets.entry(key).or_insert((0, 0, Vec::new()));
        set.0 += s.sample_count;
        if set.2.is_empty() || s.sample_count > set.1 {
            (set.1, set.2) = (s.sample_count, order);
        }
    }
    let mut best: Option<&(u64, u64, Vec<i64>)> = None;
    for set in sets.values() {
        // The map runs from the lower ids up, so a tie keeps the first.
        if best.is_none_or(|b| set.0 > b.0) {
            best = Some(set);
        }
    }
    best.filter(|b| b.0 >= MIN_START_GAMES).map(|b| b.2.clone()).unwrap_or_default()
}

/// The route most games took; the first of equals.
pub(crate) fn most_played(routes: &[Route]) -> Option<&Route> {
    // `max_by_key` keeps the last of equal maxima; reversed, that is the first.
    routes.iter().rev().max_by_key(|r| r.sample_count)
}

/// Ids as the style list names them: mode copies as their base item, only items the Abyss sells,
/// no boots, each once.
fn known(ids: impl Iterator<Item = i64>, items: &Items) -> Vec<i64> {
    let mut out = Vec::new();
    for id in ids.map(base_id) {
        if items.by_id.get(&id).is_some_and(|i| !i.boots) && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

pub(crate) fn same_items(a: &[i64], b: &[i64]) -> bool {
    a.iter().collect::<BTreeSet<_>>() == b.iter().collect::<BTreeSet<_>>()
}

/// Family -> augment -> its best lift over the family's items: how many times as often the
/// augment's holders build the item in that slot as all of the champion's players do. Only links
/// at `MIN_LIFT` over `MIN_LINK_GAMES` games are kept.
fn links(
    archetypes: &[Archetype],
    families: &[Family],
    slots: &SlotScope,
) -> BTreeMap<Family, BTreeMap<i64, f64>> {
    let base: HashMap<(u32, i64), f64> = slots
        .slots
        .iter()
        .filter_map(|(slot, list)| Some((slot.parse::<u32>().ok()?, list)))
        .flat_map(|(slot, list)| list.iter().map(move |x| ((slot, x.id), x.pick_rate)))
        .collect();
    let mut out: BTreeMap<Family, BTreeMap<i64, f64>> = BTreeMap::new();
    for (a, family) in archetypes.iter().zip(families) {
        for p in &a.profiles {
            for (pos, piece) in p.item_set.iter().enumerate() {
                for h in &piece.augment_specific {
                    let slot = h.slot.unwrap_or(pos as u32 + 1);
                    let Some(&all) = base.get(&(slot, piece.id)).filter(|b| **b > 0.0) else { continue };
                    let lift = h.pick_rate / all;
                    if h.sample_count < MIN_LINK_GAMES || lift < MIN_LIFT {
                        continue;
                    }
                    let best = out.entry(*family).or_default();
                    if best.get(&h.id).is_none_or(|b| lift > *b) {
                        best.insert(h.id, lift);
                    }
                }
            }
        }
    }
    out
}

/// For a champion with two or more builds (`kept`, in order): each build's measured augments, and
/// those linked to two builds with neither `LINK_LEAD` times the other. Each sorted by id.
fn measured(links: &BTreeMap<Family, BTreeMap<i64, f64>>, kept: &[Family]) -> (Vec<Vec<i64>>, Vec<i64>) {
    let ids: BTreeSet<i64> =
        kept.iter().filter_map(|f| links.get(f)).flat_map(|m| m.keys().copied()).collect();
    let mut linked = vec![Vec::new(); kept.len()];
    let mut split = Vec::new();
    for id in ids {
        let mut lifts: Vec<(usize, f64)> =
            kept.iter().enumerate().filter_map(|(k, f)| Some((k, *links.get(f)?.get(&id)?))).collect();
        lifts.sort_by(|a, b| b.1.total_cmp(&a.1));
        if lifts.len() == 1 || lifts[0].1 >= LINK_LEAD * lifts[1].1 {
            linked[lifts[0].0].push(id);
        } else {
            split.push(id);
        }
    }
    (linked, split)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Items on the Abyss, all finished: AP, AD, both, neither, and Berserker's Greaves (3006) as
    /// boots. Hubris (6697) is there only as its Abyss copy, 126697. They cover the cut-down
    /// ARAMKit files below.
    pub(crate) fn items() -> Items {
        let ap = [2510, 3089, 3100, 3115, 3118, 3135, 3137, 4005, 4628, 4629, 4633, 4645];
        let ad = [3031, 3032, 3033, 3036, 3073, 3153, 3302, 6672, 6696, 126697];
        let entry = |id: i64, stats: &str, tags: &str| {
            format!(
                r#""{id}": {{"name": "Item {id}", "maps": {{"12": true}}, "gold": {{"purchasable": true, "total": 3000}},
                    "stats": {{{stats}}}, "tags": [{tags}]}}"#
            )
        };
        let mut list: Vec<String> =
            ap.iter().map(|id| entry(*id, r#""FlatMagicDamageMod": 90"#, "")).collect();
        list.extend(ad.iter().map(|id| entry(*id, r#""FlatPhysicalDamageMod": 60"#, "")));
        list.push(entry(3124, r#""FlatMagicDamageMod": 30, "FlatPhysicalDamageMod": 30"#, ""));
        list.extend([2512, 3085, 3091, 3083, 3084].map(|id| entry(id, r#""FlatHPPoolMod": 400"#, "")));
        list.push(entry(3006, "", r#""Boots""#));
        // Starting items: Long Sword, B. F. Sword, Doran's Blade, Health Potion, Lost Chapter, Boots.
        list.extend([1036, 1038, 1055, 2003, 3802].map(|id| entry(id, "", "")));
        list.push(entry(1001, "", r#""Boots""#));
        Items::parse(&format!(r#"{{"data": {{{}}}}}"#, list.join(","))).unwrap()
    }

    /// A profile of `games` with `ids` as its set and its one route's order, and that route's
    /// later items with their games.
    fn profile(games: u64, ids: &[i64], later: &[(i64, u64)]) -> String {
        let order: Vec<String> = ids.iter().map(|i| format!(r#"{{"id": {i}}}"#)).collect();
        let later: Vec<String> =
            later.iter().map(|(i, g)| format!(r#"{{"sampleCount": {g}, "item": {{"id": {i}}}}}"#)).collect();
        format!(
            r#"{{"sampleCount": {games}, "itemSet": [{0}],
                 "routes": [{{"sampleCount": {games}, "purchaseOrder": [{0}], "laterItems": [{1}]}}]}}"#,
            order.join(","),
            later.join(",")
        )
    }

    /// Starting sets, each (games, item ids).
    type Starts<'a> = &'a [(u64, &'a [i64])];

    /// A profile of `games` with `ids` as its set and these routes in that order: each one's games
    /// and the starting sets its games began with.
    fn started(games: u64, ids: &[i64], routes: &[(u64, Starts)]) -> String {
        let list =
            |ids: &[i64]| ids.iter().map(|i| format!(r#"{{"id": {i}}}"#)).collect::<Vec<_>>().join(",");
        let routes: Vec<String> = routes
            .iter()
            .map(|(route_games, starters)| {
                let starters: Vec<String> = starters
                    .iter()
                    .enumerate()
                    .map(|(k, (n, set))| {
                        format!(
                            r#"{{"rank": {}, "sampleCount": {n}, "pickRate": 0.4, "winRate": 0.5, "items": [{}]}}"#,
                            k + 1,
                            list(set)
                        )
                    })
                    .collect();
                format!(
                    r#"{{"sampleCount": {route_games}, "purchaseOrder": [{}], "starters": [{}]}}"#,
                    list(ids),
                    starters.join(",")
                )
            })
            .collect();
        format!(r#"{{"sampleCount": {games}, "itemSet": [{}], "routes": [{}]}}"#, list(ids), routes.join(","))
    }

    fn archetype(key: &str, games: u64, profiles: &[String]) -> String {
        format!(r#"{{"key": "{key}", "sampleCount": {games}, "profiles": [{}]}}"#, profiles.join(","))
    }

    pub(crate) fn read_file(json: &str) -> Option<ChampionBuilds> {
        #[derive(Deserialize)]
        struct File {
            #[serde(default)]
            builds: Scopes,
            #[serde(default)]
            items: ItemScopes,
        }
        let f: File = serde_json::from_str(json).unwrap();
        read(&f.builds.unfiltered.archetypes, &f.items.unfiltered, &items())
    }

    fn read_archetypes(archetypes: &[String]) -> ChampionBuilds {
        let json = format!(r#"{{"builds": {{"unfiltered": {{"archetypes": [{}]}}}}}}"#, archetypes.join(","));
        read_file(&json).unwrap()
    }

    fn families(c: &ChampionBuilds) -> Vec<Family> {
        c.builds.iter().map(|b| b.family).collect()
    }

    #[test]
    fn families_at_the_bar_are_the_builds_most_played_first() {
        let c = read_archetypes(&[
            archetype("crit", 300_000, &[profile(300_000, &[3031, 3032, 3036], &[])]),
            archetype("ap", 600_000, &[profile(600_000, &[3089, 3118, 4645], &[])]),
            archetype("on_hit", 100_000, &[profile(100_000, &[6672, 3153, 3302], &[])]),
            archetype("tank", 90_000, &[profile(90_000, &[3083, 3084], &[])]),
        ]);
        assert_eq!(families(&c), vec![Family::Ap, Family::Ad], "Tank has 8% of the games");
        assert_eq!(c.builds[1].keys, vec!["crit", "on_hit"], "one family, one build");
        // A family needs both the share and the games; the most-played one is a build anyway.
        let c = read_archetypes(&[
            archetype("ap", 80_000, &[profile(80_000, &[3089], &[])]),
            archetype("crit", 19_000, &[profile(19_000, &[3031], &[])]),
        ]);
        assert_eq!(families(&c), vec![Family::Ap], "19% of the games but under 20,000");
        let c = read_archetypes(&[
            archetype("tank", 10, &[profile(10, &[3083], &[])]),
            archetype("ap", 20, &[profile(20, &[3089], &[])]),
        ]);
        assert_eq!(families(&c), vec![Family::Ap], "the most played, even with few games");
        assert_eq!(read_file(r#"{"builds": {"unfiltered": {"archetypes": []}}}"#), None);
        assert_eq!(read_file("{}"), None);
    }

    #[test]
    fn a_mix_joins_the_most_played_ap_or_ad_family() {
        // Nashor's Tooth, Guinsoo's (half each) and Kraken: 1.5 AP to 1.5 AD, a mix.
        let on_hit = || archetype("on_hit", 700_000, &[profile(700_000, &[3115, 3124, 6672], &[])]);
        let c =
            read_archetypes(&[on_hit(), archetype("ap", 300_000, &[profile(300_000, &[3115, 3089], &[])])]);
        assert_eq!(families(&c), vec![Family::Ap]);
        assert_eq!(c.builds[0].keys, vec!["on_hit", "ap"]);
        assert_eq!(c.builds[0].items, vec![3115, 3124, 6672], "the most-played set leads");
        let c = read_archetypes(&[on_hit(), archetype("crit", 300_000, &[profile(300_000, &[3031], &[])])]);
        assert_eq!(families(&c), vec![Family::Ad]);
        // With no AP or AD archetype, a mix takes its larger side: a second set of Kraken alone
        // tips it to AD without reaching 1.5 times.
        let leaning = [profile(700_000, &[3115, 3124, 6672], &[]), profile(100_000, &[6672], &[])];
        let c = read_archetypes(&[
            archetype("on_hit", 800_000, &leaning),
            archetype("tank", 300_000, &[profile(300_000, &[3083], &[])]),
        ]);
        assert_eq!(families(&c), vec![Family::Ad, Family::Tank]);
    }

    #[test]
    fn a_build_takes_its_top_set_in_route_order_then_next_items_and_five_sets() {
        let top = r#"{"sampleCount": 500, "itemSet": [{"id": 3031}, {"id": 3032}, {"id": 223036}],
            "routes": [{"sampleCount": 100, "purchaseOrder": [{"id": 3036}, {"id": 3031}, {"id": 3032}],
                        "laterItems": [{"sampleCount": 9, "item": {"id": 6672}}]},
                       {"sampleCount": 300, "purchaseOrder": [{"id": 3032}, {"id": 3036}, {"id": 3031}],
                        "laterItems": [{"sampleCount": 5, "item": {"id": 3033}}, {"sampleCount": 80, "item": {"id": 3006}},
                                       {"sampleCount": 70, "item": {"id": 3031}}, {"sampleCount": 60, "item": {"id": 9999}},
                                       {"sampleCount": 50, "item": {"id": 126697}}, {"sampleCount": 40, "item": {"id": 3153}},
                                       {"sampleCount": 30, "item": {"id": 3302}}]}]}"#;
        let others = [
            profile(400, &[3031, 3032, 3006], &[]),
            profile(300, &[3036, 3032, 3031], &[]),
            profile(200, &[6672, 3153, 3302], &[]),
            profile(100, &[9999], &[]),
            profile(90, &[6672, 3153, 3033], &[]),
            profile(80, &[3073, 3153, 3302], &[]),
            profile(70, &[6696, 3153, 3302], &[]),
        ];
        let mut profiles = vec![top.to_string()];
        profiles.extend(others);
        let c = read_archetypes(&[archetype("crit", 5000, &profiles)]);
        let b = &c.builds[0];
        assert_eq!(b.items, vec![3032, 3036, 3031], "the most-played route's order, as base ids");
        assert_eq!(
            b.next,
            vec![6697, 3153, 3302],
            "most played first, no boots, nothing in the set or unknown"
        );
        assert_eq!(
            b.sets,
            vec![
                vec![3032, 3036, 3031],
                vec![3031, 3032],
                vec![6672, 3153, 3302],
                vec![6672, 3153, 3033],
                vec![3073, 3153, 3302]
            ],
            "boots and unknown items left out, the same items twice kept once, at most five"
        );
        assert!(c.split.is_empty() && c.links.is_empty() && b.linked.is_empty());
    }

    #[test]
    fn a_build_starts_with_the_set_its_own_archetypes_routes_began_with_most() {
        // AD is crit and on-hit. Potion and Long Sword: 700 + 200 on crit's two routes and 150 on
        // on-hit's, 1,050 in all, over B. F. Sword's 650 and Doran's Blade and two potions' 300.
        // AP's Lost Chapter has more games, but they're AP's.
        let crit = started(
            600_000,
            &[3031, 3032, 3036],
            &[(400_000, &[(700, &[2003, 1036]), (650, &[1038])]), (200_000, &[(200, &[1036, 2003])])],
        );
        let on_hit = started(
            300_000,
            &[6672, 3153],
            &[(300_000, &[(300, &[2003, 2003, 1055]), (150, &[1036, 2003])])],
        );
        let ap = started(500_000, &[3089, 3118], &[(500_000, &[(5000, &[3802])])]);
        let c = read_archetypes(&[
            archetype("crit", 600_000, &[crit]),
            archetype("on_hit", 300_000, &[on_hit]),
            archetype("ap", 500_000, &[ap]),
        ]);
        assert_eq!(families(&c), vec![Family::Ad, Family::Ap]);
        assert_eq!(c.builds[0].starters, vec![2003, 1036], "the order of its most-played route");
        assert_eq!(c.builds[1].starters, vec![3802]);
    }

    #[test]
    fn a_starting_set_needs_a_thousand_games_and_keeps_its_repeated_item() {
        let starts = |routes: &[(u64, Starts)]| {
            let c = read_archetypes(&[archetype("ap", 9000, &[started(9000, &[3089], routes)])]);
            c.builds[0].starters.clone()
        };
        // Two potions and Doran's Blade, in either order: one set of 1,100 games.
        let two_potions: Starts = &[(999, &[3802]), (600, &[2003, 2003, 1055]), (500, &[2003, 1055, 2003])];
        assert_eq!(starts(&[(9000, two_potions)]), vec![2003, 2003, 1055]);
        assert_eq!(starts(&[(9000, &[(999, &[3802])])]), Vec::<i64>::new(), "under 1,000 games");
        // A mode copy is its base item; a set with an item the Abyss doesn't sell is skipped.
        let odd: Starts = &[(5000, &[99999, 2003]), (1200, &[222003, 1001])];
        assert_eq!(starts(&[(9000, odd)]), vec![2003, 1001], "boots count as a starting item");
        assert_eq!(
            starts(&[(9000, &[(1000, &[3802]), (1000, &[1055])])]),
            vec![1055],
            "a tie: the lower ids"
        );
        assert_eq!(starts(&[(9000, &[])]), Vec::<i64>::new(), "a route without starting sets");
        let bare = r#"{"sampleCount": 9000, "itemSet": [{"id": 3089}]}"#.to_string();
        for p in [profile(9000, &[3089], &[]), bare] {
            let c = read_archetypes(&[archetype("ap", 9000, &[p])]);
            assert!(c.builds[0].starters.is_empty(), "a route without starters, or no route");
        }
    }

    /// An AP archetype (Rabadon's 3089 in slot 1, Malignance 3118 in slot 2) and an AD one
    /// (Infinity Edge 3031, Yun Tal 3032), with the augments whose holders build each item.
    /// Holders: (augment, games, pick rate, slot); all players build each item 10% (slot 1) or
    /// 5% (slot 2) of the time.
    fn linked_champion(ap_games: u64, ad_games: u64) -> ChampionBuilds {
        let piece = |id: i64, holders: &[(i64, u64, f64, Option<u32>)]| {
            let h: Vec<String> = holders
                .iter()
                .map(|(a, g, rate, slot)| {
                    let slot = slot.map_or(String::new(), |s| format!(r#", "slot": {s}"#));
                    format!(r#"{{"id": {a}, "sampleCount": {g}, "pickRate": {rate}{slot}}}"#)
                })
                .collect();
            format!(r#"{{"id": {id}, "augmentSpecific": [{}]}}"#, h.join(","))
        };
        let ap = [
            piece(3089, &[(1001, 5000, 0.4, Some(1)), (1002, 5000, 0.25, Some(1)), (1007, 5000, 0.3, None)]),
            piece(
                3118,
                &[(1004, 900, 0.5, Some(2)), (1005, 5000, 0.09, Some(2)), (1006, 5000, 0.5, Some(3))],
            ),
        ];
        let ad = [
            piece(3031, &[(1001, 5000, 0.2, Some(1)), (1002, 5000, 0.3, Some(1))]),
            piece(3032, &[(1003, 5000, 0.15, Some(2))]),
        ];
        let json = format!(
            r#"{{"builds": {{"unfiltered": {{"archetypes": [
                 {{"key": "ap", "sampleCount": {ap_games}, "profiles": [{{"sampleCount": {ap_games}, "itemSet": [{}]}}]}},
                 {{"key": "crit", "sampleCount": {ad_games}, "profiles": [{{"sampleCount": {ad_games}, "itemSet": [{}]}}]}}]}}}},
               "items": {{"unfiltered": {{"slots": {{
                 "1": [{{"id": 3089, "pickRate": 0.1}}, {{"id": 3031, "pickRate": 0.1}}],
                 "2": [{{"id": 3118, "pickRate": 0.05}}, {{"id": 3032, "pickRate": 0.05}}]}}}}}}}}"#,
            ap.join(","),
            ad.join(",")
        );
        read_file(&json).unwrap()
    }

    #[test]
    fn a_link_needs_twice_the_rate_and_enough_games_and_leans_by_a_clear_lead() {
        let c = linked_champion(500_000, 400_000);
        assert_eq!(families(&c), vec![Family::Ap, Family::Ad]);
        // 1001: AP 4 times, AD 2 times: AP. 1002: AD 3 times, AP 2.5: no clear lead. 1007 has no
        // slot and sits first: slot 1, 3 times. 1004 has too few games, 1005 is under twice, and
        // 1006 names a slot with no base.
        assert_eq!(c.builds[0].linked, vec![1001, 1007]);
        assert_eq!(c.builds[1].linked, vec![1003]);
        assert_eq!(c.split, vec![1002]);
        assert_eq!(
            c.links,
            BTreeMap::from([(Family::Ap, vec![1001, 1002, 1007]), (Family::Ad, vec![1001, 1002, 1003])])
        );
    }

    #[test]
    fn a_family_with_no_items_the_abyss_sells_is_not_a_build_and_takes_no_links() {
        // The second family's items are unknown (99999) and boots (3006): no build, so the AP build
        // has nobody to be measured against and nothing is split or linked.
        let json = r#"{"builds": {"unfiltered": {"archetypes": [
              {"key": "ap", "sampleCount": 500000, "profiles": [{"sampleCount": 500000,
                "itemSet": [{"id": 3089, "augmentSpecific": [{"id": 1001, "sampleCount": 5000, "pickRate": 0.4, "slot": 1}]}]}]},
              {"key": "crit", "sampleCount": 400000, "profiles": [{"sampleCount": 400000,
                "itemSet": [{"id": 99999, "augmentSpecific": [{"id": 1002, "sampleCount": 5000, "pickRate": 0.4, "slot": 1}]}, {"id": 3006}]}]}]}},
            "items": {"unfiltered": {"slots": {"1": [{"id": 3089, "pickRate": 0.1}, {"id": 99999, "pickRate": 0.1}]}}}}"#;
        let c = read_file(json).unwrap();
        assert_eq!(families(&c), vec![Family::Ap], "the family left with no items is dropped");
        assert_eq!(c.builds[0].linked, Vec::<i64>::new());
        assert!(c.split.is_empty());
    }

    #[test]
    fn only_a_champion_with_a_real_choice_keeps_links_for_others() {
        let c = linked_champion(960_000, 40_000);
        assert_eq!(families(&c), vec![Family::Ap]);
        assert!(c.links.is_empty() && c.split.is_empty() && c.builds[0].linked.is_empty(), "AD has 4%");
        let c = linked_champion(900_000, 100_000);
        assert_eq!(families(&c), vec![Family::Ap], "AD has 10%: under the bar, but a choice");
        assert!(c.split.is_empty() && c.builds[0].linked.is_empty(), "one build: no leans");
        assert_eq!(c.links[&Family::Ad], vec![1001, 1002, 1003]);
    }

    // Cut down from ARAMKit's 16.23 champion files (Data: aramkit.com): their builds with each
    // set's most-played route, the later items of each archetype's top set, and the links of a
    // few augments.
    pub(crate) const ASHE: &str = include_str!("../testdata/aramkit-ashe.json");
    const KAYLE: &str = include_str!("../testdata/aramkit-kayle.json");

    #[test]
    fn ashe_has_an_ap_and_a_crit_build_from_her_real_file() {
        let c = read_file(ASHE).unwrap();
        let (ap, ad) = (&c.builds[0], &c.builds[1]);
        assert_eq!((ap.family, ap.keys.clone()), (Family::Ap, vec!["ap".to_string(), "hybrid".to_string()]));
        assert_eq!(
            (ad.family, ad.keys.clone()),
            (Family::Ad, vec!["crit".to_string(), "on_hit".to_string()])
        );
        // Imperial Mandate, Malignance, Horizon Focus; then Cryptbloom, Rabadon's, Shadowflame.
        assert_eq!((ap.items.clone(), ap.next.clone()), (vec![4005, 3118, 4628], vec![3137, 3089, 4645]));
        // Yun Tal, Runaan's, Blade of the Ruined King; then Infinity Edge, Lord Dominik's, Mortal Reminder.
        assert_eq!((ad.items.clone(), ad.next.clone()), (vec![3032, 3085, 3153], vec![3031, 3036, 3033]));
        assert_eq!(ap.sets.len(), 5);
        assert_eq!(ad.sets[1], vec![3032, 3085, 3031]);
        // Eureka with Rabadon's; Critical Rhythm, Draw Your Sword and Tickle Monster with crit items.
        assert_eq!((ap.linked.clone(), ad.linked.clone()), (vec![1030], vec![1134, 1328, 3058]));
    }

    #[test]
    fn kayles_on_hit_builds_join_her_ap_build() {
        let c = read_file(KAYLE).unwrap();
        assert_eq!(c.builds.len(), 1);
        let b = &c.builds[0];
        assert_eq!((b.family, b.keys.clone()), (Family::Ap, vec!["on_hit".to_string(), "ap".to_string()]));
        // Nashor's Tooth, Dusk and Dawn, Guinsoo's; then Rabadon's, Blade of the Ruined King, Terminus.
        assert_eq!((b.items.clone(), b.next.clone()), (vec![3115, 2510, 3124], vec![3089, 3153, 3302]));
        assert!(c.links.is_empty() && b.linked.is_empty(), "one family: no choice");
    }
}
