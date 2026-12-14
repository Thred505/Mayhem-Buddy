//! The Start's starting sets: on the routes of the champion's first item path, the most-played start
//! and, when another start there wins clearly more, that one. From ARAMKit's routes, each listing up
//! to five starting sets with their games and win rates. A start's win rate is judged against its own
//! route's, so a start that only shows on routes that win anyway gains nothing. The counts and rates
//! never leave this module: each set keeps its ids and a lift.

use crate::builds::{Archetype, Route, same_items};
use crate::items::{Items, base_id};
use crate::paths;
use augur_core::start::POTIONS;
use augur_core::styles::{ItemPath, StartSet, StylePack};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A start needs this many games, summed over the routes.
pub const MIN_START_GAMES: u64 = 1_000;
/// The second set needs this share of the games of all the pooled valid starts (not those skipped as
/// only potions, unsold or too big), so a rare odd start never shows…
pub const MIN_BEST_SHARE: f64 = 0.05;
/// …and to beat the most played by this much (half a point), so near ties stay one row.
pub const MIN_BEST_GAIN: f64 = 0.005;
/// A start's lift is shrunk as if it had this many more games level with its routes.
pub const SHRINK_GAMES: f64 = 1_000.0;
/// The most items a start holds, potions aside: a row has four slots.
pub const MAX_START_ITEMS: usize = 4;

/// A champion's starting sets as the digest keeps them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Starts {
    /// They come from the routes of the champion's first item path; else from its main build's.
    #[serde(default)]
    pub on_path: bool,
    /// The most played first, then the best win rate when that's another start (`pick`).
    pub sets: Vec<StartSet>,
}

/// One start over the pooled routes.
#[derive(Default)]
struct Pooled {
    /// Its games over all the routes.
    games: u64,
    /// The most games one route started it in, and that route's order.
    busiest: u64,
    order: Vec<i64>,
    /// Σ games × (its win rate − its route's), and those games, over the routes with both rates.
    gain: f64,
    rated: u64,
}

impl Pooled {
    /// Its route-adjusted win rate, shrunk (`SHRINK_GAMES`); `None` with no rated route.
    fn adjusted(&self) -> Option<f64> {
        (self.rated > 0).then(|| self.gain / (self.rated as f64 + SHRINK_GAMES))
    }

    fn set(&self) -> StartSet {
        let lift = self.adjusted().and_then(|a| paths::lift(a, 0.0)).unwrap_or(0);
        StartSet { items: self.order.clone(), lift }
    }
}

/// A win rate ARAMKit sent that means something: finite, from 0 to 1.
fn rate(r: Option<f64>) -> Option<f64> {
    r.filter(|r| r.is_finite() && (0.0..=1.0).contains(r))
}

/// The sets for `routes`. Starts with the same items but potions are one, in the order of the route
/// that started it most; a start of only potions, with an item the Abyss doesn't sell, or with more
/// than `MAX_START_ITEMS` other items is skipped. First the most played, with `MIN_START_GAMES` or
/// more (a tie goes to the lower ids); then the best route-adjusted win rate among the starts with
/// `MIN_START_GAMES` and `MIN_BEST_SHARE` of the starts' games, when it's another start and beats the
/// first by `MIN_BEST_GAIN`. Empty when no start reaches the floor.
pub fn pick(routes: &[&Route], items: &Items) -> Vec<StartSet> {
    let mut pool: BTreeMap<Vec<i64>, Pooled> = BTreeMap::new();
    for r in routes {
        let base = rate(r.win_rate);
        for s in &r.starters {
            let order: Vec<i64> = s.items.iter().map(|x| base_id(x.id)).collect();
            let mut key: Vec<i64> = order.iter().copied().filter(|id| !POTIONS.contains(id)).collect();
            if key.is_empty()
                || key.len() > MAX_START_ITEMS
                || !order.iter().all(|id| items.by_id.contains_key(id))
            {
                continue;
            }
            key.sort();
            let p = pool.entry(key).or_default();
            p.games += s.sample_count;
            if p.order.is_empty() || s.sample_count > p.busiest {
                (p.busiest, p.order) = (s.sample_count, order);
            }
            if let (Some(w), Some(b)) = (rate(s.win_rate), base) {
                p.gain += s.sample_count as f64 * (w - b);
                p.rated += s.sample_count;
            }
        }
    }
    let total: u64 = pool.values().map(|p| p.games).sum();
    let floor = || pool.iter().filter(|(_, p)| p.games >= MIN_START_GAMES);
    // The map runs from the lower ids up, so a tie keeps the first.
    let mut popular: Option<(&Vec<i64>, &Pooled)> = None;
    for (key, p) in floor() {
        if popular.is_none_or(|(_, b)| p.games > b.games) {
            popular = Some((key, p));
        }
    }
    let Some((top, popular)) = popular else { return Vec::new() };
    // A start inside the other (Long Sword inside Long Sword + Pickaxe) can't be a second row: holding the
    // smaller would end the Start halfway through the larger.
    let nested = |key: &[i64]| within(key, top) || within(top, key);
    let mut best: Option<(&Pooled, f64)> = None;
    for (_, p) in floor().filter(|(key, p)| p.games as f64 >= MIN_BEST_SHARE * total as f64 && !nested(key)) {
        let Some(a) = p.adjusted() else { continue };
        if best.is_none_or(|(b, ba)| a > ba || (a == ba && p.games > b.games)) {
            best = Some((p, a));
        }
    }
    let mut sets = vec![popular.set()];
    if let (Some((b, ba)), Some(pa)) = (best, popular.adjusted())
        && ba - pa >= MIN_BEST_GAIN
    {
        sets.push(b.set());
    }
    sets
}

/// Whether every copy in `small` is in `big`; both sorted.
fn within(small: &[i64], big: &[i64]) -> bool {
    let mut rest = big.iter().peekable();
    small.iter().all(|id| {
        while rest.next_if(|b| *b < id).is_some() {}
        rest.next_if_eq(&id).is_some()
    })
}

/// The routes of the profiles in `filtered` (the scope the item paths come from) whose three items
/// are `path`'s, in any order, over all its archetypes.
pub fn path_routes<'a>(filtered: &'a [Archetype], path: &ItemPath) -> Vec<&'a Route> {
    let matches = |ids: Vec<i64>| same_items(&ids, &path.items);
    (filtered.iter().flat_map(|a| &a.profiles))
        .filter(|p| matches(p.item_set.iter().map(|x| base_id(x.id)).collect()))
        .flat_map(|p| &p.routes)
        .collect()
}

/// The routes of the archetypes in `unfiltered` whose keys are the main build's (`keys`).
pub fn build_routes<'a>(unfiltered: &'a [Archetype], keys: &[String]) -> Vec<&'a Route> {
    (unfiltered.iter().filter(|a| keys.contains(&a.key)))
        .flat_map(|a| &a.profiles)
        .flat_map(|p| &p.routes)
        .collect()
}

/// A champion's starts: from its first item path's routes (`path_routes`), else from its main
/// build's (`build_routes`); `None` when neither gives one.
pub fn choose(
    filtered: &[Archetype],
    first: Option<&ItemPath>,
    unfiltered: &[Archetype],
    main_keys: Option<&[String]>,
    items: &Items,
) -> Option<Starts> {
    if let Some(path) = first {
        let sets = pick(&path_routes(filtered, path), items);
        if !sets.is_empty() {
            return Some(Starts { on_path: true, sets });
        }
    }
    let sets = pick(&build_routes(unfiltered, main_keys?), items);
    (!sets.is_empty()).then_some(Starts { on_path: false, sets })
}

/// The build's line on the starts: champions with two rows and with one, how many the list kept on their
/// first item path (`digest`), and how many show other items than `before` (the list before this build)
/// did, as the Start reads them (`start::sets`), potions aside (it never shows them); a lift alone isn't
/// a change.
pub fn line(now: &StylePack, digest: &BTreeMap<i64, Starts>, before: Option<&StylePack>) -> String {
    let count = |n: usize| if n == 1 { "champion" } else { "champions" };
    let two = now.champions.values().filter(|c| c.starts.len() == 2).count();
    let one = now.champions.values().filter(|c| augur_core::start::sets(c).len() == 1).count();
    let kept = |id: &i64| now.champions.get(id).is_some_and(|c| !c.starts.is_empty());
    let on_path = digest.iter().filter(|(id, s)| s.on_path && kept(id)).count();
    // The items the Start shows, not their lifts (a lift moves a tenth with every refresh) and not potions.
    let shown = |p: &StylePack, id: &i64| {
        p.champions.get(id).map(augur_core::start::sets).map(|sets| {
            (sets.into_iter())
                .map(|s| s.items.into_iter().filter(|i| !POTIONS.contains(i)).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        })
    };
    let changed =
        now.champions.keys().filter(|id| before.is_none_or(|b| shown(b, id) != shown(now, id))).count();
    format!(
        "Start: {two} {} with two rows, {one} with one; {on_path} {} the first item path; changed for {changed} of {} \
         since the last list.",
        count(two),
        if on_path == 1 { "follows" } else { "follow" },
        now.champions.len()
    )
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::builds::tests::items;
    use crate::builds::{Id, Starter};

    #[test]
    fn the_build_line_counts_two_rows_one_row_the_first_path_and_what_changed() {
        // Two champions with names for their starts' items.
        let pack = |one: &str, two: &str| {
            let json = format!(
                r#"{{"schema": 1, "version": 1, "patch": "16.23", "styles": [],
                     "champions": {{"1": {{"damage": "ap", "starts": {one}}}, "62": {{"damage": "ad", "starts": {two}}}}},
                     "items": {{"1036": "Long Sword", "1055": "Doran's Blade", "2003": "Health Potion",
                                "3802": "Lost Chapter"}}}}"#
            );
            StylePack::from_json(&json).unwrap().0
        };
        let now = pack(
            r#"[{"items": [1055], "lift": 0}, {"items": [1036], "lift": 20}]"#,
            r#"[{"items": [3802], "lift": 3}]"#,
        );
        let before = pack(r#"[{"items": [1055], "lift": 0}]"#, r#"[{"items": [3802], "lift": 1}]"#);
        let digest = BTreeMap::from([
            (1, Starts { on_path: true, sets: vec![] }),
            (62, Starts { on_path: false, sets: vec![] }),
        ]);
        assert_eq!(
            line(&now, &digest, Some(&before)),
            "Start: 1 champion with two rows, 1 with one; 1 follows the first item path; changed for 1 of 2 \
             since the last list."
        );
        assert!(line(&now, &digest, None).ends_with("changed for 2 of 2 since the last list."));
        // Potions are never shown: a different potion count or order isn't a change.
        let potions = pack(
            r#"[{"items": [2003, 2003, 1055], "lift": 0}, {"items": [1036], "lift": 20}]"#,
            r#"[{"items": [3802, 2003], "lift": 3}]"#,
        );
        assert!(line(&potions, &digest, Some(&now)).ends_with("changed for 0 of 2 since the last list."));
    }

    #[test]
    fn the_first_build_with_starts_is_judged_against_the_old_lists_first_starters() {
        // A list from before the starts has only each champion's main build's starters.
        let json = |one: &str, two: &str| {
            format!(
                r#"{{"schema": 1, "version": 1, "patch": "16.23", "styles": [],
                     "champions": {{"1": {{"damage": "ap", {one}}}, "62": {{"damage": "ad", {two}}}}},
                     "items": {{"1036": "Long Sword", "1055": "Doran's Blade", "2003": "Health Potion",
                                "3802": "Lost Chapter"}}}}"#
            )
        };
        let builds = |starters: &str| {
            format!(r#""builds": [{{"family": "ap", "items": [3802], "starters": {starters}}}]"#)
        };
        let before = StylePack::from_json(&json(&builds("[2003, 1055]"), &builds("[3802]"))).unwrap().0;
        let now = StylePack::from_json(&json(
            r#""starts": [{"items": [1055], "lift": 0}]"#,
            r#""starts": [{"items": [3802], "lift": 0}, {"items": [1036], "lift": 9}]"#,
        ))
        .unwrap()
        .0;
        assert!(
            line(&now, &BTreeMap::new(), Some(&before)).ends_with("changed for 1 of 2 since the last list.")
        );
    }

    /// A route of `games` won `rate` of the time, with its starting sets: (games, win rate, ids).
    fn route(games: u64, rate: Option<f64>, sets: &[(u64, Option<f64>, &[i64])]) -> Route {
        Route {
            sample_count: games,
            win_rate: rate,
            starters: (sets.iter())
                .map(|(n, w, ids)| Starter {
                    sample_count: *n,
                    win_rate: *w,
                    items: ids.iter().map(|id| Id { id: *id }).collect(),
                })
                .collect(),
            ..Route::default()
        }
    }

    fn picked(routes: &[Route]) -> Vec<StartSet> {
        pick(&routes.iter().collect::<Vec<_>>(), &items())
    }

    fn set(items: &[i64], lift: i16) -> StartSet {
        StartSet { items: items.to_vec(), lift }
    }

    #[test]
    fn the_most_played_comes_first_and_a_popular_start_that_wins_clearly_more_second() {
        // Long Sword + Lost Chapter, the most played, about even with its route; Doran's Blade, 20 % of the
        // starts, 3 points over its route.
        let r =
            route(20_000, Some(0.50), &[(8_000, Some(0.50), &[1036, 3802]), (2_000, Some(0.53), &[1055])]);
        // 2,000 × 0.03 / (2,000 + 1,000) = 0.02 → +2.0.
        assert_eq!(picked(&[r]), vec![set(&[1036, 3802], 0), set(&[1055], 20)]);
    }

    #[test]
    fn the_second_needs_a_thousand_games_five_percent_of_the_starts_and_half_a_point_more() {
        let best =
            |n: u64, w: f64| route(50_000, Some(0.5), &[(20_000, Some(0.5), &[3802]), (n, Some(w), &[1055])]);
        assert_eq!(picked(&[best(999, 0.60)]).len(), 1, "under 1,000 games");
        // 1,050 of 21,050 starts is 4.99 %.
        assert_eq!(picked(&[best(1_050, 0.60)]).len(), 1, "under 5 % of the starts");
        // 1,100 × 0.009 / 2,100 = 0.0047: under half a point.
        assert_eq!(picked(&[best(1_100, 0.509)]).len(), 1, "under half a point more");
        // 1,100 × 0.011 / 2,100 = 0.0058.
        assert_eq!(picked(&[best(1_100, 0.511)]), vec![set(&[3802], 0), set(&[1055], 6)]);
    }

    #[test]
    fn win_rates_are_judged_on_their_own_routes_and_summed_over_them() {
        // Lost Chapter only on a route that wins anyway, level with it: no better than Doran's Blade, which
        // is on both routes and beats each: 2,000 games 4 points over the rich one, 4,000 games 2 points over
        // the poor one. 2,000 × 0.04 + 4,000 × 0.02 = 160 over 6,000 + 1,000 games = 0.0229 → +23 (a start
        // that kept only one route's gain would show 80 over 7,000 = +11, or 16 over the poor route alone).
        let rich = route(10_000, Some(0.60), &[(3_000, Some(0.60), &[3802]), (2_000, Some(0.64), &[1055])]);
        let poor = route(30_000, Some(0.45), &[(9_000, Some(0.45), &[1036]), (4_000, Some(0.47), &[1055])]);
        assert_eq!(picked(&[rich, poor]), vec![set(&[1036], 0), set(&[1055], 23)]);
    }

    #[test]
    fn potions_merge_a_start_and_an_odd_one_is_skipped() {
        // Doran's Blade with two potions and without: one start of 1,500 games, in the order of its
        // busiest route.
        let r = route(
            9_000,
            Some(0.5),
            &[
                (900, Some(0.5), &[2003, 2003, 1055]),
                (600, Some(0.5), &[1055]),
                (1_400, Some(0.5), &[3802]),
                (5_000, Some(0.5), &[2003, 2003]),
                (5_000, Some(0.5), &[99999, 1036]),
                (5_000, Some(0.5), &[1036, 1036, 1036, 1036, 1036]),
            ],
        );
        assert_eq!(
            picked(&[r]),
            vec![set(&[2003, 2003, 1055], 0)],
            "only potions, unsold, five items: skipped"
        );
    }

    #[test]
    fn a_missing_or_broken_win_rate_never_makes_the_second_and_no_start_at_the_floor_gives_none() {
        for (route_rate, start_rate) in
            [(None, Some(0.6)), (Some(0.5), None), (Some(0.5), Some(f64::NAN)), (Some(1.5), Some(0.6))]
        {
            let r = route(50_000, route_rate, &[(20_000, Some(0.5), &[3802]), (5_000, start_rate, &[1055])]);
            assert_eq!(picked(&[r]).len(), 1, "{route_rate:?} {start_rate:?}");
        }
        assert!(picked(&[route(9_000, Some(0.5), &[(999, Some(0.5), &[3802])])]).is_empty());
        assert!(picked(&[]).is_empty());
        let tie = route(9_000, Some(0.5), &[(1_000, Some(0.5), &[3802]), (1_000, Some(0.5), &[1055])]);
        assert_eq!(picked(&[tie])[0].items, vec![1055], "a tie: the lower ids");
    }

    #[test]
    fn a_start_of_four_items_is_kept_and_a_most_played_start_nobody_rated_has_no_second_row() {
        // Four items besides potions is the most a row holds: Long Sword four times is kept.
        let four = route(9_000, Some(0.5), &[(2_000, Some(0.5), &[1036, 1036, 1036, 1036, 2003])]);
        assert_eq!(picked(&[four]), vec![set(&[1036, 1036, 1036, 1036, 2003], 0)]);
        // The most played has no win rate to judge by, so no start can beat it, however clearly it wins.
        let r = route(50_000, Some(0.5), &[(20_000, None, &[3802]), (5_000, Some(0.6), &[1055])]);
        assert_eq!(picked(&[r]), vec![set(&[3802], 0)]);
    }

    #[test]
    fn a_start_inside_the_most_played_one_or_around_it_is_never_the_second() {
        // Long Sword alone wins far more than Long Sword + Lost Chapter, and a third start with both and
        // Doran's Blade too; neither may be the second row. Doran's Blade alone may.
        let r = |extra: &[(u64, Option<f64>, &[i64])]| {
            let mut sets: Vec<(u64, Option<f64>, &[i64])> = vec![(8_000, Some(0.5), &[1036, 3802])];
            sets.extend_from_slice(extra);
            route(20_000, Some(0.5), &sets)
        };
        assert_eq!(picked(&[r(&[(2_000, Some(0.56), &[1036])])]).len(), 1, "inside");
        assert_eq!(picked(&[r(&[(2_000, Some(0.56), &[1036, 1055, 3802])])]).len(), 1, "around");
        let two = picked(&[r(&[(2_000, Some(0.56), &[1036]), (2_000, Some(0.53), &[1055])])]);
        assert_eq!(two, vec![set(&[1036, 3802], 0), set(&[1055], 20)]);
        assert!(within(&[1036, 1036], &[1036, 1036, 3802]) && !within(&[1036, 1036], &[1036, 3802]));
    }

    #[test]
    fn the_first_path_s_routes_come_first_and_the_main_build_s_stand_in() {
        use crate::builds::{Piece, Profile};
        let profile = |ids: &[i64], r: Route| Profile {
            sample_count: r.sample_count,
            item_set: ids.iter().map(|id| Piece { id: *id, ..Piece::default() }).collect(),
            routes: vec![r],
            ..Profile::default()
        };
        let archetype = |key: &str, profiles: Vec<Profile>| Archetype {
            key: key.into(),
            profiles,
            ..Archetype::default()
        };
        let path = ItemPath { items: [3089, 3118, 3135], lift: 15 };
        let on = route(9_000, Some(0.5), &[(2_000, Some(0.5), &[1055])]);
        // `Route` isn't `Clone`: each use builds its own.
        let off = || route(9_000, Some(0.5), &[(5_000, Some(0.5), &[3802])]);
        // The path's items in another order, beside a profile of other items.
        let filtered = vec![archetype(
            "ap",
            vec![profile(&[3118, 3089, 3135], on), profile(&[3089, 3118, 4005], off())],
        )];
        let unfiltered = vec![archetype("ap", vec![profile(&[3089, 3118, 4005], off())])];
        let keys = vec!["ap".to_string()];
        let s = choose(&filtered, Some(&path), &unfiltered, Some(&keys), &items()).unwrap();
        assert_eq!((s.on_path, s.sets), (true, vec![set(&[1055], 0)]));
        let other = ItemPath { items: [3089, 3100, 3135], lift: 5 };
        let s = choose(&filtered, Some(&other), &unfiltered, Some(&keys), &items()).unwrap();
        assert_eq!(
            (s.on_path, s.sets),
            (false, vec![set(&[3802], 0)]),
            "no profile of that path: the main build's"
        );
        assert_eq!(choose(&filtered, None, &unfiltered, None, &items()), None, "no path, no main build");
    }
}
