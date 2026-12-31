//! What the builds go by: an item's base id, the boots never suggested, the gold that makes an item
//! finished, and the item paths the expanded tracker shows (the measured 3-item paths that fit what
//! you own, each with a 4th item). Pure: the notes and the combo tracker read what this returns.

use crate::overlay::Item;
use crate::styles::{BuildOption, Family, FourthItem, ItemPath, StylePack, WEAPON_OF_DESTINY};

/// A finished item costs this much gold or more (builds carry no boots).
pub const FINISHED_GOLD: u32 = 2000;

/// Every item Data Dragon 16.23.1 tags "Boots", by base id. They're never suggested.
pub const BOOTS: [i64; 21] = [
    1001, 1111, 2422, 3005, 3006, 3008, 3009, 3010, 3013, 3020, 3047, 3111, 3117, 3158, 3168, 3170, 3171,
    3173, 3174, 3175, 3176,
];

/// An item's base id: Riot gives mode copies of item ids like 773115 for 3115.
pub fn base_item(id: i64) -> i64 {
    if id >= 10000 { id % 10000 } else { id }
}

/// Items that turn into another once their condition is met (Data Dragon's `specialRecipe`), on
/// Howling Abyss, by base id: what it turns into, then what you buy. The list names only the item you
/// buy: the other can't be bought, so the data build never keeps it. Data Dragon 16.24.1 has these
/// four; Feral Flare (Wriggle's Lantern) is there too, as an Abyss copy the list never names.
pub const TRANSFORMS: [(i64, i64); 4] = [
    (2530, 2526), // Diadem of Songs, from Whispering Circlet
    (3040, 3003), // Seraph's Embrace, from Archangel's Staff
    (3042, 3004), // Muramana, from Manamune
    (3121, 3119), // Fimbulwinter, from Winter's Approach
];

/// The id the list knows an item by: its base id (`base_item`), and for an item that turned into
/// another (`TRANSFORMS`), the one you bought. Seraph's Embrace, 3040 or its copy 773040, is
/// Archangel's Staff, 3003. Item ids only: an augment's id can match a transformed item's (3121 is
/// also Fruitify), so never pass picks.
pub fn list_id(id: i64) -> i64 {
    let base = base_item(id);
    TRANSFORMS.iter().find(|(to, _)| *to == base).map_or(base, |(_, from)| *from)
}

/// Whether the tracker may show `id`: the list has its name and it isn't boots.
pub fn named(styles: &StylePack, id: i64) -> bool {
    styles.items.contains_key(&id) && !BOOTS.contains(&base_item(id))
}

/// An item of a path row, one you don't own yet.
#[derive(Clone, Debug, PartialEq)]
pub struct RowItem {
    /// The item, with its name from the list.
    pub item: Item,
    /// It was built into the row's 4th place, counting only the items the list names (a path's or a
    /// Start set's before what you own dropped out; a style's row counts its items left), so the
    /// expanded tracker keeps the wider gap before it.
    pub fourth: bool,
}

/// One row of the expanded tracker: a measured path (its 3 items in order, then a 4th) or a
/// style's own items.
#[derive(Clone, Debug, PartialEq)]
pub struct PathRow {
    /// Up to `notes::ITEMS` (4) items, in order.
    pub items: Vec<RowItem>,
    /// The path's lift in tenths of a percentage point (34 = +3.4); `None` for a style's own items.
    pub lift: Option<i16>,
    /// The Start's most-played row, beside a better-winning one: the tracker writes a quiet "popular"
    /// after its ±.
    pub popular: bool,
}

/// A lift as the tracker and the logs write it, without the "%": "+3.4", "−1.4" (a true minus,
/// U+2212), "0.0".
pub fn lift_number(tenths: i16) -> String {
    let (whole, tenth) = (tenths.unsigned_abs() / 10, tenths.unsigned_abs() % 10);
    match tenths.signum() {
        1 => format!("+{whole}.{tenth}"),
        -1 => format!("\u{2212}{whole}.{tenth}"),
        _ => "0.0".to_string(),
    }
}

/// "AP", "AD" or "Tank".
pub fn family_name(family: Family) -> &'static str {
    match family {
        Family::Ap => "AP",
        Family::Ad => "AD",
        Family::Tank => "Tank",
    }
}

/// Whether `build` lists `id`: in its main set, another of its sets or its next buys.
pub fn lists(build: &BuildOption, id: i64) -> bool {
    build.items.contains(&id) || build.sets.iter().any(|s| s.contains(&id)) || build.next.contains(&id)
}

/// The family of the build that lists the most of `path`'s items; the most played on a tie. `None`
/// without builds.
pub fn family_of(builds: &[BuildOption], path: &ItemPath) -> Option<Family> {
    let listed = |b: &BuildOption| path.items.iter().filter(|id| lists(b, **id)).count();
    let mut best: Option<(Family, usize)> = None;
    for build in builds {
        if best.is_none_or(|(_, n)| listed(build) > n) {
            best = Some((build.family, listed(build)));
        }
    }
    best.map(|(family, _)| family)
}

/// How many of `picks` lean to each of `builds` (its `cards`), in the builds' order. A card on two
/// lists counts for both; a pick on none counts for none. Weapon of Destiny never counts: its item
/// already leads row 1, and it is on most champions' lists.
pub fn lean_counts(builds: &[BuildOption], picks: &[i64]) -> Vec<usize> {
    let counted = || picks.iter().filter(|p| **p != WEAPON_OF_DESTINY);
    builds.iter().map(|b| counted().filter(|p| b.cards.contains(p)).count()).collect()
}

/// The family of the build your picks lean to: more of them lean to it than to any other build.
/// `None` with fewer than two builds, no pick that leans, or a tie for the most.
pub fn leaning(builds: &[BuildOption], picks: &[i64]) -> Option<Family> {
    if builds.len() < 2 {
        return None;
    }
    let counts = lean_counts(builds, picks);
    let most = *counts.iter().max()?;
    let mut top = builds.iter().zip(&counts).filter(|(_, n)| **n == most);
    let (build, _) = top.next()?;
    top.next().is_none().then_some(build.family)
}

/// The finished items in `owned`: each once by the id the list knows it by (`list_id`: a stacked slot
/// repeats its id, a copy is its base item, Seraph's Embrace is Archangel's Staff), with
/// `FINISHED_GOLD` or more by `styles.item_gold`.
pub fn finished(styles: &StylePack, owned: &[i64]) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    for id in owned.iter().map(|id| list_id(*id)) {
        if !out.contains(&id) && styles.item_gold.get(&id).is_some_and(|g| *g >= FINISHED_GOLD) {
            out.push(id);
        }
    }
    out
}

/// The paths that fit what you own: those holding every one of `finished`, else, when none does,
/// those holding the most of them. In the list's order, best lift first.
pub fn fitting<'p>(paths: &'p [ItemPath], finished: &[i64]) -> Vec<&'p ItemPath> {
    let held = |p: &ItemPath| finished.iter().filter(|id| p.items.contains(id)).count();
    let most = paths.iter().map(held).max().unwrap_or(0);
    paths.iter().filter(|p| held(p) == most).collect()
}

/// How many finished items you own when none of them is on any of `paths`: then every path fits
/// (`fitting`) and the rows can't follow what you bought. 0 when one is on a path or none is finished.
pub fn off_paths(paths: &[ItemPath], finished: &[i64]) -> usize {
    let on = |id: &i64| paths.iter().any(|p| p.items.contains(id));
    if finished.iter().any(on) { 0 } else { finished.len() }
}

/// The paths a row can show: those with an item the list names (`named`). A path of only unnamed
/// items would give a row of its 4th item (or Weapon of Destiny's) alone, or of nothing, under its
/// lift. A path with one named item still shows.
pub fn named_paths(styles: &StylePack, paths: &[ItemPath]) -> Vec<ItemPath> {
    paths.iter().filter(|p| p.items.iter().any(|id| named(styles, *id))).copied().collect()
}

/// The paths the two rows show. Under a lean, `Scene::shown_rows` may put `lean_first`'s path in
/// row 1 instead, and the first here moves to row 2. The first: the first fitting path (with Weapon
/// of Destiny's item `destiny`, the first fitting one that starts with it); `None` when a style's
/// items take the first row (`style_first`). The second: the first fitting path that isn't the first,
/// else the first path that isn't; `None` when there is no other. (`Scene::rows` passes over a second
/// that would repeat the first.)
pub fn chosen<'p>(
    paths: &'p [ItemPath],
    finished: &[i64],
    destiny: Option<i64>,
    style_first: bool,
) -> (Option<&'p ItemPath>, Option<&'p ItemPath>) {
    let fit = fitting(paths, finished);
    let first = if style_first {
        None
    } else {
        let starts = |p: &&ItemPath| destiny.is_some_and(|w| p.items[0] == w);
        fit.iter().copied().find(starts).or(fit.first().copied())
    };
    let other = |p: &&ItemPath| first.is_none_or(|f| **p != *f);
    let second = fit.iter().copied().find(other).or_else(|| paths.iter().find(other));
    (first, second)
}

/// Row 1 for picks that lean to `family` (`leaning`): the first path that fits what you own (`fitting`)
/// and is that build's (`family_of`, so a path two builds list alike is the most-played one's); with
/// Weapon of Destiny's item `destiny`, the first such starting with it, else the first such. `None`
/// when no fitting path is that build's. `family_of` runs only until the answer is known.
pub fn lean_first<'p>(
    paths: &'p [ItemPath],
    finished: &[i64],
    destiny: Option<i64>,
    builds: &[BuildOption],
    family: Family,
) -> Option<&'p ItemPath> {
    let mut theirs = fitting(paths, finished).into_iter().filter(|p| family_of(builds, p) == Some(family));
    let first = theirs.next()?;
    match destiny {
        Some(w) if first.items[0] != w => Some(theirs.find(|p| p.items[0] == w).unwrap_or(first)),
        _ => Some(first),
    }
}

/// A measured row: the path's 3 items in order, then the first of `fourth` you don't own that isn't
/// one of them. With Weapon of Destiny's item `destiny` when the path doesn't start with it, that
/// item comes first: the items before it in the path move back one, or, when the path doesn't hold
/// it, the path's first item moves to 4th in the candidate's place. `owned` holds list ids (`list_id`).
/// Items the list has no name for, boots and items you own are left out: a row is what's left to buy.
pub fn measured(
    styles: &StylePack,
    path: &ItemPath,
    fourth: &[FourthItem],
    owned: &[i64],
    destiny: Option<i64>,
) -> PathRow {
    let shows = |id: &i64| named(styles, *id);
    let mut ids = path.items.to_vec();
    let mut last =
        fourth.iter().map(|f| f.id).find(|id| !owned.contains(id) && !ids.contains(id) && shows(id));
    if let Some(w) = destiny.filter(|w| ids[0] != *w) {
        match ids.iter().position(|id| *id == w) {
            Some(at) => {
                ids.remove(at);
                ids.insert(0, w);
            }
            None => last = Some(std::mem::replace(&mut ids[0], w)),
        }
    }
    let items = ids
        .into_iter()
        .chain(last)
        .filter(shows)
        .enumerate()
        .filter(|(_, id)| !owned.contains(id))
        .filter_map(|(k, id)| {
            let item = Item { id, name: styles.items.get(&id)?.clone() };
            Some(RowItem { item, fourth: k == 3 })
        })
        .collect();
    PathRow { items, lift: Some(path.lift), popular: false }
}

/// Builds and paths from the 16.23 list, for the tests here and in the notes and the tracker.
#[cfg(test)]
pub(crate) mod fixtures {
    use crate::styles::{
        BuildOption, ChampionData, Cooldowns, Damage, Family, FourthItem, ItemPath, StylePack,
    };
    use std::collections::BTreeMap;

    /// A build whose main set is `sets[0]`.
    pub(crate) fn option(family: Family, sets: &[[i64; 3]], next: &[i64], cards: &[i64]) -> BuildOption {
        BuildOption {
            family,
            items: sets[0].to_vec(),
            next: next.to_vec(),
            sets: sets.iter().map(|s| s.to_vec()).collect(),
            cards: cards.to_vec(),
            starters: vec![],
        }
    }

    pub(crate) fn champion(damage: Damage, builds: Vec<BuildOption>) -> ChampionData {
        ChampionData {
            roles: vec![],
            damage,
            core_items: vec![],
            cooldowns: Cooldowns::default(),
            builds,
            wod: vec![],
            destiny: vec![],
            paths: vec![],
            fourth: vec![],
            starts: vec![],
        }
    }

    /// A path of `items` with `lift` tenths.
    pub(crate) fn path(items: [i64; 3], lift: i16) -> ItemPath {
        ItemPath { items, lift }
    }

    /// 4th-item candidates, each `(id, lift)`.
    pub(crate) fn fourth(list: &[(i64, i16)]) -> Vec<FourthItem> {
        list.iter().map(|(id, lift)| FourthItem { id: *id, lift: *lift }).collect()
    }

    /// Urgot (6) on 16.23: Tank, then AD, both starting Heartsteel and Titanic Hydra. Card 9001
    /// leans Tank; 9002 and 9004 lean AD.
    pub(crate) fn urgot() -> Vec<BuildOption> {
        use Family::*;
        vec![
            option(
                Tank,
                &[
                    [3084, 3748, 3083],
                    [3084, 3083, 2501],
                    [3084, 3083, 2502],
                    [3084, 3748, 6665],
                    [3084, 3748, 2502],
                ],
                &[2501, 6665, 3075],
                &[9001],
            ),
            option(
                Ad,
                &[
                    [3084, 3748, 2501],
                    [3084, 3748, 3071],
                    [3084, 3748, 6333],
                    [3748, 3071, 6333],
                    [2517, 3084, 3748],
                ],
                &[3083, 6665, 3071],
                &[9002, 9004],
            ),
        ]
    }

    /// Trundle (48) on 16.23: AP, AD, Tank; AD and Tank both start Heartsteel and Blade of the
    /// Ruined King. Card 9003 leans AP, 9002 AD, 9001 Tank.
    pub(crate) fn trundle() -> Vec<BuildOption> {
        use Family::*;
        vec![
            option(
                Ap,
                &[
                    [4005, 2503, 6653],
                    [4005, 3118, 6653],
                    [4005, 3118, 2503],
                    [4005, 2524, 3119],
                    [4005, 2503, 4628],
                ],
                &[3089, 4645, 3137],
                &[9003],
            ),
            option(
                Ad,
                &[
                    [3084, 3153, 3748],
                    [3084, 6610, 3153],
                    [3084, 3153, 3078],
                    [3078, 3153, 3074],
                    [3078, 3153, 6333],
                ],
                &[3065, 2501, 3078],
                &[9002],
            ),
            option(
                Tank,
                &[
                    [3084, 3153, 3065],
                    [3084, 3083, 2502],
                    [3084, 3083, 3153],
                    [3084, 3083, 3065],
                    [3084, 3083, 2501],
                ],
                &[3075, 3748, 6610],
                &[9001],
            ),
        ]
    }

    /// Item id, name and gold on 16.23.
    const ITEMS: [(i64, &str, u32); 37] = [
        (1031, "Chain Vest", 800),
        (2501, "Overlord's Bloodmail", 3300),
        (2502, "Unending Despair", 2800),
        (2503, "Blackfire Torch", 2800),
        (2517, "Endless Hunger", 3100),
        (2523, "Hexoptics C44", 2800),
        (2524, "Bandlepipes", 2300),
        (3031, "Infinity Edge", 3500),
        (3032, "Yun Tal Wildarrows", 3000),
        (3033, "Mortal Reminder", 3000),
        (3036, "Lord Dominik's Regards", 3300),
        (3053, "Sterak's Gage", 3200),
        (3065, "Spirit Visage", 2700),
        (3068, "Sunfire Aegis", 2800),
        (3071, "Black Cleaver", 3000),
        (3074, "Ravenous Hydra", 3300),
        (3075, "Thornmail", 2450),
        (3078, "Trinity Force", 3333),
        (3083, "Warmog's Armor", 3100),
        (3084, "Heartsteel", 3000),
        (3085, "Runaan's Hurricane", 2650),
        (3089, "Rabadon's Deathcap", 3500),
        (3118, "Malignance", 2700),
        (3119, "Winter's Approach", 2400),
        (3135, "Void Staff", 3000),
        (3137, "Cryptbloom", 3000),
        (3153, "Blade of The Ruined King", 3200),
        (3748, "Titanic Hydra", 3300),
        (4005, "Imperial Mandate", 2400),
        (4628, "Horizon Focus", 2700),
        (4645, "Shadowflame", 3200),
        (4646, "Stormsurge", 2800),
        (6333, "Death's Dance", 3300),
        (6610, "Sundered Sky", 3100),
        (6653, "Liandry's Torment", 3000),
        (6665, "Jak'Sho, The Protean", 3200),
        (6676, "The Collector", 3000),
    ];

    /// The sample list plus Urgot (6), Trundle (48), Jinx (222) and Ahri (103), their items' names
    /// and gold, and Chain Vest (a component of Unending Despair, Thornmail and Jak'Sho). Paths and
    /// 4th items are shaped like 16.23's: Jinx's Yun Tal path is +3.4 and her Collector path +2.5;
    /// Urgot's tank path is +5.9 and his bruiser path +3.0; Ahri has one family.
    pub(crate) fn styles() -> StylePack {
        let mut styles = crate::styles::sample_styles(1);
        let mut urgot = champion(Damage::Ad, urgot());
        urgot.paths = vec![path([3084, 3083, 2501], 59), path([3084, 3748, 3071], 30)];
        urgot.fourth = fourth(&[(6665, 21), (3053, 15), (3083, 9)]);
        let mut jinx = champion(Damage::Ad, vec![option(Family::Ad, &[[6676, 3085, 3031]], &[3036], &[])]);
        jinx.paths =
            vec![path([3032, 3085, 3031], 34), path([6676, 3085, 3031], 25), path([6676, 3031, 3036], 12)];
        jinx.fourth = fourth(&[(3031, 30), (2523, 22), (3033, 18), (3036, 15)]);
        let mut ahri = champion(Damage::Ap, vec![option(Family::Ap, &[[2503, 4645, 3089]], &[3135], &[])]);
        ahri.paths = vec![path([2503, 4645, 3089], 20), path([3118, 4645, 3089], 8)];
        ahri.fourth = fourth(&[(3135, 17), (3089, 12)]);
        styles.champions.extend([
            (6, urgot),
            (48, champion(Damage::Ad, trundle())),
            (222, jinx),
            (103, ahri),
        ]);
        styles.items.extend(ITEMS.map(|(id, name, _)| (id, name.to_string())));
        styles.item_gold = BTreeMap::from(ITEMS.map(|(id, _, gold)| (id, gold)));
        styles.parts = BTreeMap::from([(1031, vec![2502, 3075, 6665])]);
        styles
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{path, styles, trundle, urgot};
    use super::*;
    use crate::styles::Family::*;

    fn ids(row: &PathRow) -> Vec<i64> {
        row.items.iter().map(|i| i.item.id).collect()
    }

    #[test]
    fn a_lift_reads_signed_to_a_tenth_with_a_true_minus() {
        assert_eq!(lift_number(34), "+3.4");
        assert_eq!(lift_number(-14), "\u{2212}1.4");
        assert_eq!(lift_number(0), "0.0");
        assert_eq!(lift_number(5), "+0.5");
        assert_eq!(lift_number(-5), "\u{2212}0.5");
        assert_eq!(lift_number(100), "+10.0");
        assert_eq!(lift_number(i16::MIN), "\u{2212}3276.8");
    }

    #[test]
    fn finished_items_count_once_by_base_id_and_components_not_at_all() {
        let styles = styles();
        assert_eq!(finished(&styles, &[3084, 1031, 3084, 773083, 2003, 2003]), vec![3084, 3083]);
        assert_eq!(finished(&styles, &[9999]), Vec::<i64>::new(), "no gold, not finished");
        let mut exactly = styles.clone();
        exactly.item_gold.insert(3065, FINISHED_GOLD);
        assert_eq!(finished(&exactly, &[3065]), vec![3065], "2000 gold is finished");
    }

    #[test]
    fn an_item_that_turned_into_another_is_listed_as_the_one_you_bought() {
        assert_eq!(list_id(3040), 3003, "Seraph's Embrace is Archangel's Staff");
        assert_eq!(list_id(3042), 3004, "Muramana is Manamune");
        assert_eq!(list_id(3121), 3119, "Fimbulwinter is Winter's Approach");
        assert_eq!(list_id(2530), 2526, "Diadem of Songs is Whispering Circlet");
        // Mode copies: the Abyss's, Arena's and the Rift's.
        assert_eq!((list_id(773040), list_id(223121), list_id(322530)), (3003, 3119, 2526));
        // Anything else is its base id, as before.
        assert_eq!((list_id(3003), list_id(3089), list_id(773118), list_id(1001)), (3003, 3089, 3118, 1001));
    }

    #[test]
    fn the_transforms_are_one_step_by_base_id() {
        for (to, from) in TRANSFORMS {
            assert!((1000..10000).contains(&to) && (1000..10000).contains(&from), "{to} <- {from}: base ids");
            assert!(
                TRANSFORMS.iter().all(|(t, _)| *t != from),
                "{from} turns again: list_id would stop short"
            );
            assert_eq!(list_id(list_id(to)), list_id(to));
        }
    }

    #[test]
    fn a_transformed_item_you_own_is_finished_as_the_one_you_bought_once() {
        let mut styles = styles();
        styles.item_gold.insert(3003, 2900);
        assert_eq!(finished(&styles, &[3040]), vec![3003]);
        assert_eq!(finished(&styles, &[773040, 3003, 3121]), vec![3003, 3119], "a copy and its base are one");
    }

    #[test]
    fn the_paths_that_fit_hold_every_finished_item_you_own_else_the_most_of_them() {
        let paths = styles().champions[&222].paths.clone();
        let fit = |finished: &[i64]| fitting(&paths, finished).iter().map(|p| p.lift).collect::<Vec<_>>();
        assert_eq!(fit(&[]), vec![34, 25, 12], "owning nothing, every path fits");
        assert_eq!(fit(&[6676]), vec![25, 12], "The Collector: Yun Tal's path is gone");
        assert_eq!(fit(&[6676, 3036]), vec![12]);
        assert_eq!(fit(&[3032, 3036]), vec![34, 12], "none holds both: those holding one");
        assert_eq!(fit(&[3053]), vec![34, 25, 12], "in no path: none holds more than none");
        assert_eq!(fitting(&[], &[3084]), Vec::<&ItemPath>::new());
    }

    #[test]
    fn your_finished_items_are_off_every_path_only_when_none_is_on_one() {
        let paths = [path([3084, 3083, 2501], 59), path([3084, 3748, 3071], 30)];
        assert_eq!(off_paths(&paths, &[]), 0, "nothing finished");
        assert_eq!(off_paths(&paths, &[3068]), 1, "Sunfire is on no path");
        assert_eq!(off_paths(&paths, &[3068, 3075]), 2);
        assert_eq!(off_paths(&paths, &[3068, 3083]), 0, "Warmog's is on the tank path");
    }

    #[test]
    fn the_first_row_is_the_best_fitting_path_and_the_second_the_next_else_the_next_overall() {
        let paths = styles().champions[&222].paths.clone();
        let lifts = |(a, b): (Option<&ItemPath>, Option<&ItemPath>)| (a.map(|p| p.lift), b.map(|p| p.lift));
        assert_eq!(lifts(chosen(&paths, &[], None, false)), (Some(34), Some(25)));
        assert_eq!(lifts(chosen(&paths, &[6676], None, false)), (Some(25), Some(12)));
        assert_eq!(lifts(chosen(&paths, &[6676, 3036], None, false)), (Some(12), Some(34)), "one fits");
        assert_eq!(lifts(chosen(&paths, &[6676], None, true)), (None, Some(25)), "a style's row first");
        let one = [path([3032, 3085, 3031], 34)];
        assert_eq!(lifts(chosen(&one, &[], None, false)), (Some(34), None), "one path: no second");
        assert_eq!(lifts(chosen(&one, &[], None, true)), (None, Some(34)));
        assert_eq!(lifts(chosen(&[], &[], None, false)), (None, None));
    }

    #[test]
    fn with_weapon_of_destiny_the_first_row_is_the_best_path_starting_with_its_item() {
        let paths = styles().champions[&222].paths.clone();
        let lifts = |(a, b): (Option<&ItemPath>, Option<&ItemPath>)| (a.map(|p| p.lift), b.map(|p| p.lift));
        assert_eq!(lifts(chosen(&paths, &[], Some(6676), false)), (Some(25), Some(34)));
        assert_eq!(
            lifts(chosen(&paths, &[], Some(3089), false)),
            (Some(34), Some(25)),
            "none starts with it"
        );
        let later = [path([3032, 3031, 3085], 34), path([3031, 3085, 3036], 25)];
        assert_eq!(
            lifts(chosen(&later, &[], Some(3031), false)),
            (Some(25), Some(34)),
            "the path starting with it beats the best one holding it later"
        );
    }

    #[test]
    fn a_measured_row_is_the_path_then_the_best_4th_you_dont_own_that_isnt_in_it() {
        let styles = styles();
        let jinx = &styles.champions[&222];
        let row = measured(&styles, &jinx.paths[0], &jinx.fourth, &[], None);
        assert_eq!((ids(&row), row.lift), (vec![3032, 3085, 3031, 2523], Some(34)), "IE is in the path");
        assert_eq!(row.items[3].item.name, "Hexoptics C44");
        let row = measured(&styles, &jinx.paths[0], &jinx.fourth, &[3032, 2523], None);
        assert_eq!(ids(&row), vec![3085, 3031, 3033], "Yun Tal owned: gone; Hexoptics owned: the next 4th");
        let row = measured(&styles, &jinx.paths[0], &jinx.fourth, &[2523, 3033, 3036], None);
        assert_eq!(ids(&row), vec![3032, 3085, 3031], "no 4th left: three items");
    }

    #[test]
    fn a_measured_row_leaves_out_what_you_own_and_its_4th_refills() {
        let styles = styles();
        let jinx = &styles.champions[&222];
        let row = |owned: &[i64]| measured(&styles, &jinx.paths[0], &jinx.fourth, owned, None);
        assert_eq!(
            ids(&row(&[3032, 2523])),
            vec![3085, 3031, 3033],
            "Yun Tal and Hexoptics owned: the next 4th"
        );
        assert_eq!(ids(&row(&[3032, 3085, 3031])), vec![2523], "the path owned: its 4th alone");
        let all = row(&[3032, 3085, 3031, 2523, 3033, 3036]);
        assert!(all.items.is_empty(), "the path and every 4th owned: nothing left");
        assert_eq!(all.lift, Some(34), "the path keeps its lift");
    }

    fn fourths(row: &PathRow) -> Vec<bool> {
        row.items.iter().map(|i| i.fourth).collect()
    }

    #[test]
    fn the_4th_stays_marked_as_the_items_before_it_are_bought() {
        let styles = styles();
        let jinx = &styles.champions[&222];
        let row = |owned: &[i64]| measured(&styles, &jinx.paths[0], &jinx.fourth, owned, None);
        assert_eq!(fourths(&row(&[])), vec![false, false, false, true]);
        assert_eq!(fourths(&row(&[3032, 2523])), vec![false, false, true], "Mortal Reminder, now 3rd");
        assert_eq!(fourths(&row(&[3032, 3085, 3031])), vec![true], "alone");
        let nameless = fixtures::fourth(&[(2523, 22)]);
        let row = measured(&styles, &path([3032, 9999, 3031], 34), &nameless, &[], None);
        assert_eq!(fourths(&row), vec![false, false, false], "built 3rd (a nameless item): no gap, as today");
    }

    #[test]
    fn a_row_leaves_out_boots_and_items_the_list_has_no_name_for_and_takes_the_next_4th() {
        let styles = styles();
        let candidates = fixtures::fourth(&[(3006, 40), (9999, 35), (2523, 22)]);
        let row = measured(&styles, &path([3032, 3085, 3031], 34), &candidates, &[], None);
        assert_eq!(ids(&row), vec![3032, 3085, 3031, 2523], "Berserker's Greaves, then a nameless id");
        let row = measured(&styles, &path([3032, 9999, 3031], 34), &candidates, &[], None);
        assert_eq!(ids(&row), vec![3032, 3031, 2523]);
    }

    #[test]
    fn with_weapon_of_destiny_its_item_leads_the_row_and_the_path_keeps_its_own_lift() {
        let styles = styles();
        let jinx = &styles.champions[&222];
        let row = measured(&styles, &jinx.paths[1], &jinx.fourth, &[], Some(6676));
        assert_eq!((ids(&row), row.lift), (vec![6676, 3085, 3031, 2523], Some(25)), "it starts the path");
        let row = measured(&styles, &jinx.paths[0], &jinx.fourth, &[], Some(3036));
        assert_eq!((ids(&row), row.lift), (vec![3036, 3085, 3031, 3032], Some(34)), "its first moves to 4th");
        let row = measured(&styles, &jinx.paths[2], &jinx.fourth, &[], Some(3036));
        assert_eq!(
            (ids(&row), row.lift),
            (vec![3036, 6676, 3031, 2523], Some(12)),
            "held later: it moves to the front"
        );
    }

    #[test]
    fn the_title_family_is_the_build_listing_most_of_the_path_the_most_played_on_a_tie() {
        let urgot = urgot();
        assert_eq!(family_of(&urgot, &path([3084, 3748, 3071], 30)), Some(Ad), "Black Cleaver is AD's");
        assert_eq!(family_of(&urgot, &path([3084, 3083, 2501], 59)), Some(Tank), "both list all three");
        let trundle = trundle();
        assert_eq!(family_of(&trundle, &path([4005, 3118, 6653], 20)), Some(Ap));
        assert_eq!(family_of(&trundle, &path([3084, 3083, 3065], 20)), Some(Tank));
        assert_eq!(family_of(&[], &path([3084, 3083, 3065], 20)), None);
        assert_eq!([Ap, Ad, Tank].map(family_name), ["AP", "AD", "Tank"]);
        assert!(lists(&urgot[0], 3075) && lists(&urgot[0], 2502) && !lists(&urgot[0], 3071));
    }

    #[test]
    fn your_picks_lean_to_the_build_with_the_most_of_them_and_a_tie_leans_nowhere() {
        let (urgot, trundle) = (urgot(), trundle());
        assert_eq!(lean_counts(&urgot, &[9002, 9004, 9001, 1234]), vec![1, 2]);
        assert_eq!(leaning(&urgot, &[]), None, "no picks");
        assert_eq!(leaning(&urgot, &[1234]), None, "a pick on no list");
        assert_eq!(leaning(&urgot, &[9002]), Some(Ad));
        assert_eq!(leaning(&urgot, &[9001, 9002]), None, "one each: a tie");
        assert_eq!(leaning(&urgot, &[9001, 9002, 9004]), Some(Ad), "two to one");
        assert_eq!(leaning(&trundle, &[9003]), Some(Ap));
        assert_eq!(leaning(&trundle, &[9003, 9001]), None, "a tie between two of three");
        assert_eq!(leaning(&trundle, &[9003, 9001, 9001]), Some(Tank));
        assert_eq!(leaning(&urgot[..1], &[9001]), None, "one build: nothing to lean between");
        let mut before = urgot.clone();
        before.iter_mut().for_each(|b| b.cards.clear());
        assert_eq!(leaning(&before, &[9002]), None, "a list from before the lean lists");
        let mut both = urgot.clone();
        both[0].cards.push(9002);
        assert_eq!(lean_counts(&both, &[9002]), vec![1, 1], "a card on two lists counts for both");
        assert_eq!(leaning(&both, &[9002]), None);
        let mut destined = urgot.clone();
        destined[1].cards.push(WEAPON_OF_DESTINY);
        assert_eq!(
            lean_counts(&destined, &[WEAPON_OF_DESTINY]),
            vec![0, 0],
            "Weapon of Destiny isn't counted"
        );
        assert_eq!(leaning(&destined, &[WEAPON_OF_DESTINY, 9001]), Some(Tank));
    }

    #[test]
    fn a_lean_s_row_is_the_first_fitting_path_its_build_lists_most_of() {
        let urgot = urgot();
        let (tank, bruiser) = (path([3084, 3083, 2501], 59), path([3084, 3748, 3071], 30));
        let paths = [tank, bruiser];
        assert_eq!(lean_first(&paths, &[], None, &urgot, Ad), Some(&bruiser));
        assert_eq!(
            lean_first(&paths, &[], None, &urgot, Tank),
            Some(&tank),
            "a tie is the most-played build's"
        );
        assert_eq!(lean_first(&paths, &[3083], None, &urgot, Ad), None, "Warmog's owned: no AD path fits");
        assert_eq!(lean_first(&paths, &[3084], None, &urgot, Ad), Some(&bruiser));
        assert_eq!(lean_first(&paths, &[], None, &urgot, Ap), None, "no build of that family");
        // With Weapon of Destiny's item: the build's first fitting path starting with it, else its first.
        let led = path([3748, 3084, 3071], 10);
        let with = [tank, bruiser, led];
        assert_eq!(lean_first(&with, &[], Some(3748), &urgot, Ad), Some(&led));
        assert_eq!(lean_first(&with, &[], Some(3083), &urgot, Ad), Some(&bruiser));
        // Two of the build's paths lead with Destiny's item: the first of them.
        assert_eq!(lean_first(&[led, path([3748, 3071, 3084], 5)], &[], Some(3748), &urgot, Ad), Some(&led));
        // A Destiny-led path of the other build (a 3-3 tie goes to Tank) is passed over.
        assert_eq!(
            lean_first(&[path([3748, 3083, 2501], 40), bruiser], &[], Some(3748), &urgot, Ad),
            Some(&bruiser)
        );
    }
}
