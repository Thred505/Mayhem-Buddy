//! The play styles the list ships: each hand style below with its why, and none of the auto chains
//! they took over. It reads the data the repo carries, so it passes once `data/` is built from the
//! edits that name them.

use augur_core::pack::DataPack;
use augur_core::styles::{Source, StylePack};

const STYLES: &str = include_str!("../../../data/styles.json");
const PACK: &str = include_str!("../../../data/starter.json");

/// The hand styles that carry the ✦.
const STARRED: [&str; 60] = [
    "big-tahm",
    "spark-veigar",
    "bloodlust-medic",
    "double-snowball",
    "walking-statue",
    "waltz-stuns",
    "pillar-mage",
    "burning-arena",
    "four-sad-ults",
    "duality-xin",
    "storm-battery",
    "poison-sprint",
    "healing-hurts",
    "long-arm",
    "kamikaze",
    "double-jewel",
    "tongue-on-hit",
    "heartsteel-pantheon",
    "crit-shield",
    "ap-sweeping-blade",
    "bonk-stacks",
    "duality-loop",
    "shield-mom",
    "whimsy-spam",
    "jaws-loop",
    "javelin",
    "dash-bomb",
    "barrage-gun",
    "buster-bowling",
    "impact-loop",
    "cocoon-turret",
    "spiked-shell",
    "slingshot-shell",
    "whip-medic",
    "bravado-punch",
    "spell-blade-irelia",
    "vital-waltz",
    "hate-spike-spam",
    "always-shielded",
    "spin-cycle",
    "melee-urgot",
    "drain-tank",
    "durand-shield",
    "big-tibbers",
    "warpath-sprint",
    "lethal-juggernaut",
    "pet-army",
    "stack-forever",
    "armored-medic",
    "bowling",
    "chaos-roll",
    "snowball-cannon",
    "pocket-slayer",
    "mana-battery",
    "ult-encore",
    "flash-dance",
    "speed-is-damage",
    "long-shot",
    "one-big-spell",
    "autopilot",
];
/// The hand style without it: Lucian's crit route, measured.
const CRIT_CULLING: &str = "lucian-crit-culling";

/// (champion, cards): no auto chain on the champion holds two or more of the cards. Each is a route
/// a hand style took over, checked by members because a chain's id can change when chains merge.
const REPLACED: [(&str, &[&str]); 22] = [
    ("Lucian", &["Jeweled Gauntlet", "Big Shot", "Vulnerability", "Jeweled Bracelet"]),
    ("Tahm Kench", &["Steel Your Heart", "Tank Engine"]),
    ("Zoe", &["Biggest Snowball Ever", "Holy Snowball"]),
    ("Yuumi", &["Circle of Death", "Critical Healing"]),
    ("Pantheon", &["Goliath", "Steel Your Heart", "Tank Engine"]),
    ("Rammus", &["Armored Impact", "The Boom and the Bass"]),
    ("Nocturne", &["Dive Bomber", "Clown College"]),
    ("Brand", &["Transmute: Prismatic", "Transmute: Chaos"]),
    ("LeBlanc", &["Mind to Matter", "Ocean Soul", "Overflow"]),
    ("Jayce", &["Infinite Recursion", "One Hit Wonder"]),
    ("Aatrox", &["Infinite Recursion", "One Hit Wonder"]),
    ("Lillia", &["Infinite Recursion", "One Hit Wonder"]),
    ("Urgot", &["Back To Basics", "Draw Your Sword", "Steel Your Heart"]),
    ("Xin Zhao", &["Master of Duality", "Zealot"]),
    ("Trundle", &["Scopier Weapons", "Scopiest Weapons"]),
    ("Varus", &["Master of Duality", "Marksmage", "ADAPt"]),
    ("Yasuo", &["Deft", "Mighty Shield"]),
    ("Cassiopeia", &["Overflow", "Blue Barrier"]),
    ("Taric", &["Protein Shake", "Enchanting Butterflies"]),
    ("Taliyah", &["Eureka", "One Hit Wonder"]),
    ("Aurora", &["Don't Blink", "Shadow Runner"]),
    ("Hwei", &["Giant Slayer", "Shrink Engine"]),
];

/// (style, roles, champions named, champions skipped).
type Rule = (&'static str, &'static [&'static str], &'static [&'static str], &'static [&'static str]);

/// Who each generic style suits, as its rules set it, and the four Spin cycle names.
const SUITS: [Rule; 12] = [
    ("kamikaze", &["tank", "fighter"], &[], &[]),
    ("chaos-roll", ALL_ROLES, &[], &[]),
    ("snowball-cannon", &["tank", "fighter"], &[], &[]),
    ("pocket-slayer", &["marksman", "mage", "assassin", "fighter"], &[], &["Pantheon", "Sion"]),
    ("mana-battery", &["mage"], &[], &["Anivia", "Seraphine", "Nunu & Willump", "Ryze", "Zilean"]),
    ("ult-encore", &["tank", "mage"], &[], &["Amumu", "Annie"]),
    ("flash-dance", ALL_ROLES, &[], &[]),
    ("speed-is-damage", &["fighter", "assassin"], SPEED_NAMED, &["Hecarim"]),
    ("long-shot", &["mage"], &[], &[]),
    ("one-big-spell", &["mage", "marksman", "fighter", "assassin"], &[], ONE_BIG_SKIPPED),
    ("autopilot", &["tank"], &[], &[]),
    ("spin-cycle", &[], &["Wukong", "Katarina", "Samira", "Jax"], &[]),
];
/// The three whose second measured chain holds One Hit Wonder.
const ONE_BIG_SKIPPED: &[&str] = &["Teemo", "Zilean", "Rumble"];
const ALL_ROLES: &[&str] = &["assassin", "fighter", "mage", "marksman", "support", "tank"];
/// Janna, whose build it is, and Don't Blink's best users with no chain on it.
const SPEED_NAMED: &[&str] = &[
    "Janna",
    "Brand",
    "Syndra",
    "Miss Fortune",
    "Ashe",
    "Caitlyn",
    "Cassiopeia",
    "Kennen",
    "Lux",
    "Draven",
    "Jhin",
    "Zeri",
    "Bard",
];

/// The shipped list, which loads with no warning: any warning fails these tests, since the build
/// refuses a list that doesn't load clean.
fn list() -> StylePack {
    let (list, warnings) = StylePack::from_json(STYLES).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    list
}

#[test]
fn the_shipped_list_carries_each_play_style_with_its_why_and_only_crit_culling_has_no_star() {
    let list = list();
    for id in STARRED.into_iter().chain([CRIT_CULLING]) {
        let s = list.styles.iter().find(|s| s.id == id).unwrap_or_else(|| panic!("{id} isn't in the list"));
        assert_eq!(s.source, Source::Hand, "{id}");
        assert!(!s.why.is_empty(), "{id} has no why: a card's text changed and its tip is held");
        assert_eq!(s.fun, id != CRIT_CULLING, "{id}");
    }
}

#[test]
fn the_shipped_list_names_lucian_only_in_crit_culling() {
    let (list, pack) = (list(), DataPack::from_json(PACK).unwrap());
    let lucian = pack.champion_by_name("Lucian").expect("Lucian is in starter.json").id;
    let named: Vec<&str> = list
        .styles
        .iter()
        .filter(|s| s.source == Source::Hand && s.champions.contains(&lucian))
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(named, [CRIT_CULLING]);
}

#[test]
fn the_shipped_list_has_no_auto_chain_on_a_route_a_hand_style_took_over() {
    let (list, pack) = (list(), DataPack::from_json(PACK).unwrap());
    let mut back = Vec::new();
    for (who, cards) in REPLACED {
        let champion = pack.champion_by_name(who).unwrap_or_else(|| panic!("{who} isn't in starter.json")).id;
        let ids: Vec<i64> = cards
            .iter()
            .map(|n| pack.augment_by_name(n).unwrap_or_else(|| panic!("{n} isn't in starter.json")).id)
            .collect();
        for s in list.styles.iter().filter(|s| s.source == Source::Auto && s.champions.contains(&champion)) {
            let held = s.core.iter().chain(&s.support).filter(|a| ids.contains(a)).count();
            if held >= 2 {
                back.push(format!("{} on {who} holds {held} of {cards:?}", s.id));
            }
        }
    }
    assert!(back.is_empty(), "{back:#?}");
}

#[test]
fn the_shipped_list_keeps_each_style_to_the_champions_its_rules_name() {
    let (list, pack) = (list(), DataPack::from_json(PACK).unwrap());
    let ids = |names: &[&str]| {
        let mut ids: Vec<i64> = names
            .iter()
            .map(|n| pack.champion_by_name(n).unwrap_or_else(|| panic!("{n} isn't in starter.json")).id)
            .collect();
        ids.sort_unstable();
        ids
    };
    let sorted = |v: &[i64]| {
        let mut v = v.to_vec();
        v.sort_unstable();
        v
    };
    for (id, roles, named, skip) in SUITS {
        let s = list.styles.iter().find(|s| s.id == id).unwrap_or_else(|| panic!("{id} isn't in the list"));
        let (mut have, mut want) = (s.roles.clone(), roles.to_vec());
        have.sort_unstable();
        want.sort_unstable();
        assert_eq!(have, want, "{id}'s roles");
        assert_eq!(sorted(&s.champions), ids(named), "{id}'s champions");
        assert_eq!(sorted(&s.skip), ids(skip), "{id}'s skips");
    }
}
