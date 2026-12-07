//! Which of a champion's builds each card leans to, for champions with two or more builds. First
//! the champion's own measured links (`builds`), then the links of other champions that have the
//! same choice (unless the card's text names another family), then what the card's text says. Ids
//! only.

use crate::builds::{Build, ChampionBuilds};
use crate::card_reasons::facts::AugmentFacts;
use crate::card_reasons::text::plain_augment;
use crate::deeparam::{self, Entry};
use augur_core::pack::DataPack;
use augur_core::styles::Family;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Other champions' links decide once at least this many other champions with a real choice link
/// the card to one family, and the runner-up family has at most half as many.
pub const MIN_OTHERS: usize = 3;

/// Every augment's text facts, as the card reasons read them.
pub fn augment_facts(
    pack: &DataPack,
    texts: &HashMap<i64, String>,
    catalog: &BTreeMap<String, Entry>,
) -> HashMap<i64, AugmentFacts> {
    // The catalog's warnings come out with the card reasons, which read it again.
    let (entries, _) = deeparam::by_augment(pack, catalog);
    pack.augments
        .iter()
        .map(|a| {
            let text = plain_augment(texts.get(&a.id).map_or("", String::as_str));
            (a.id, AugmentFacts::new(&text, entries.get(&a.id).copied()))
        })
        .collect()
}

/// Champion id -> one list of augment ids per build, in the builds' order, for every champion with
/// two or more builds. Every augment in the pack is asked; one without a lean is on no list.
pub fn cards(
    builds: &BTreeMap<i64, ChampionBuilds>,
    pack: &DataPack,
    facts: &HashMap<i64, AugmentFacts>,
) -> BTreeMap<i64, Vec<Vec<i64>>> {
    // Augment -> the champions and families it is linked to, over champions with a real choice.
    let mut linked: HashMap<i64, Vec<(i64, Family)>> = HashMap::new();
    for (champion, c) in builds {
        for (family, ids) in &c.links {
            for id in ids {
                linked.entry(*id).or_default().push((*champion, *family));
            }
        }
    }
    let mut out = BTreeMap::new();
    for (champion, c) in builds.iter().filter(|(_, c)| c.builds.len() > 1) {
        let mut lists = vec![Vec::new(); c.builds.len()];
        for a in &pack.augments {
            let others = linked.get(&a.id).map_or(&[][..], Vec::as_slice);
            let lean = lean(*champion, a.id, c, others, facts.get(&a.id));
            if let Some(k) = lean.and_then(|f| c.builds.iter().position(|b| b.family == f)) {
                lists[k].push(a.id);
            }
        }
        out.insert(*champion, lists);
    }
    out
}

/// The family one card leans to on one champion. `others` are every champion and family the card
/// is linked to.
fn lean(
    champion: i64,
    augment: i64,
    c: &ChampionBuilds,
    others: &[(i64, Family)],
    facts: Option<&AugmentFacts>,
) -> Option<Family> {
    if c.split.contains(&augment) {
        return None; // measured with two builds alike: that settles it
    }
    if let Some(b) = c.builds.iter().find(|b| b.linked.contains(&augment)) {
        return Some(b.family);
    }
    let families: Vec<Family> = c.builds.iter().map(|b| b.family).collect();
    if let Some(f) = elsewhere(champion, others).filter(|f| families.contains(f)) {
        // Other champions' links give way to the card's own text when it names another family.
        let named = facts.map(named).unwrap_or_default();
        if named.is_empty() || named.contains(&f) {
            return Some(f);
        }
    }
    facts.and_then(|f| from_text(f, &c.builds))
}

/// The family most other champions link the card to: at least `MIN_OTHERS` of them, and no other
/// family on more than half as many.
fn elsewhere(champion: i64, others: &[(i64, Family)]) -> Option<Family> {
    let mut count: BTreeMap<Family, usize> = BTreeMap::new();
    for (_, family) in others.iter().filter(|(c, _)| *c != champion) {
        *count.entry(*family).or_default() += 1;
    }
    let mut ranked: Vec<(Family, usize)> = count.into_iter().collect();
    ranked.sort_by_key(|(_, n)| Reverse(*n));
    match ranked.as_slice() {
        [(f, n), rest @ ..] if *n >= MIN_OTHERS && rest.first().is_none_or(|(_, m)| m * 2 <= *n) => Some(*f),
        _ => None,
    }
}

/// What the card's text says, read as the card reasons read it. AP-only text leans AP; AD-only or
/// crit text AD; attack speed or on-hit the build with an on-hit or crit archetype (AD when none
/// has one); haste and refunds AP when the champion's AD build is led by crit or on-hit (spells
/// over attacks); health and resists with nothing else Tank. A converter (ADAPt) says nothing,
/// and neither does text that points two ways or to a build the champion doesn't have.
fn from_text(f: &AugmentFacts, builds: &[Build]) -> Option<Family> {
    if f.converts {
        return None;
    }
    let attacks = |b: &&Build| b.keys.iter().any(|k| k == "on_hit" || k == "crit");
    let mut votes = BTreeSet::new();
    if f.ap_only {
        votes.insert(Family::Ap);
    }
    if f.ad_only || f.crit {
        votes.insert(Family::Ad);
    }
    if (f.attack_speed || f.onhit) && !f.ap_only {
        votes.insert(builds.iter().find(attacks).map_or(Family::Ad, |b| b.family));
    }
    if votes.is_empty() && f.casts && !f.onhit {
        let attack_led = builds
            .iter()
            .any(|b| b.family == Family::Ad && b.keys.first().is_some_and(|k| k == "on_hit" || k == "crit"));
        if attack_led && builds.iter().any(|b| b.family == Family::Ap) {
            votes.insert(Family::Ap);
        }
    }
    if votes.is_empty() && f.bulk {
        votes.insert(Family::Tank);
    }
    votes.retain(|v| builds.iter().any(|b| b.family == *v));
    match votes.len() {
        1 => votes.pop_first(),
        _ => None,
    }
}

/// The families the card's text names outright: AP-only text AP, AD-only or crit text AD, health
/// and resists Tank. Attack speed, on-hit and haste are read for a champion's builds, so they name
/// none; nor does a converter. Health names Tank even beside another family (`from_text` reads it
/// only alone), so text with AP and health keeps a Tank lean from other champions' links.
fn named(f: &AugmentFacts) -> BTreeSet<Family> {
    let mut out = BTreeSet::new();
    if f.converts {
        return out;
    }
    if f.ap_only {
        out.insert(Family::Ap);
    }
    if f.ad_only || f.crit {
        out.insert(Family::Ad);
    }
    if f.bulk {
        out.insert(Family::Tank);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use Family::{Ad, Ap, Tank};

    const PACK: &str = r#"{"patch": "16.23", "aramhex_seq": 24,
      "augments": [{"id": 1030, "name": "Eureka", "rarity": "gold"},
                   {"id": 1041, "name": "Goliath", "rarity": "gold"},
                   {"id": 1205, "name": "ADAPt", "rarity": "gold"},
                   {"id": 1328, "name": "Critical Rhythm", "rarity": "gold"},
                   {"id": 2087, "name": "Archmage", "rarity": "prismatic"},
                   {"id": 5000, "name": "Five", "rarity": "silver"}],
      "champions": [{"id": 22, "name": "Ashe", "alias": "Ashe"}], "tiers": {}}"#;

    /// A build with its archetype keys and its measured augments.
    fn build(family: Family, keys: &[&str], linked: &[i64]) -> Build {
        Build {
            family,
            keys: keys.iter().map(|k| k.to_string()).collect(),
            items: vec![],
            next: vec![],
            sets: vec![],
            linked: linked.to_vec(),
            starters: vec![],
        }
    }

    fn champion(builds: Vec<Build>) -> ChampionBuilds {
        ChampionBuilds { builds, ..ChampionBuilds::default() }
    }

    /// Text facts: AP-only (Eureka), crit (Critical Rhythm), casts (Archmage), a converter that
    /// names AP (ADAPt) and bulk (Goliath). 5000 has none.
    fn facts() -> HashMap<i64, AugmentFacts> {
        let none = AugmentFacts::default();
        HashMap::from([
            (1030, AugmentFacts { ap_only: true, casts: true, ..none.clone() }),
            (1328, AugmentFacts { crit: true, attack_speed: true, ..none.clone() }),
            (2087, AugmentFacts { casts: true, ..none.clone() }),
            (1205, AugmentFacts { converts: true, ap_only: true, ..none.clone() }),
            (1041, AugmentFacts { bulk: true, ..none.clone() }),
        ])
    }

    fn lean_on(c: &ChampionBuilds, augment: i64, others: &[(i64, Family)]) -> Option<Family> {
        lean(22, augment, c, others, facts().get(&augment))
    }

    #[test]
    fn the_champions_own_measured_link_comes_first() {
        let mut c = champion(vec![build(Ap, &["ap"], &[1328]), build(Ad, &["crit", "on_hit"], &[])]);
        assert_eq!(lean_on(&c, 1328, &[]), Some(Ap), "measured over the crit text");
        c.split = vec![1030];
        assert_eq!(
            lean_on(&c, 1030, &[(1, Ap), (2, Ap), (3, Ap)]),
            None,
            "measured on both: nothing else asked"
        );
    }

    #[test]
    fn other_champions_count_from_three_with_a_clear_lead() {
        let c = champion(vec![build(Ap, &["ap"], &[]), build(Tank, &["tank"], &[])]);
        let ad3 = [(1, Ad), (2, Ad), (3, Ad)];
        assert_eq!(lean_on(&c, 5000, &[(1, Tank), (2, Tank), (3, Tank)]), Some(Tank));
        assert_eq!(
            lean_on(&c, 5000, &[(1, Tank), (2, Tank), (22, Tank)]),
            None,
            "the champion itself doesn't count"
        );
        assert_eq!(
            lean_on(&c, 5000, &[(1, Tank), (2, Tank), (3, Tank), (4, Ap), (5, Ap)]),
            None,
            "2 is over half of 3"
        );
        assert_eq!(
            lean_on(&c, 5000, &[(1, Tank), (2, Tank), (3, Tank), (4, Tank), (5, Ap), (6, Ap)]),
            Some(Tank)
        );
        assert_eq!(lean_on(&c, 5000, &ad3), None, "AD isn't one of this champion's builds");
        assert_eq!(lean_on(&c, 1041, &ad3), Some(Tank), "then the text");
    }

    #[test]
    fn the_cards_own_text_vetoes_another_familys_lean_from_other_champions() {
        // Lich Brain: "Gain N Ability Power." Apex Inventor: item haste, no family named.
        let lich = AugmentFacts { ap_only: true, ..AugmentFacts::default() };
        let apex = AugmentFacts::default();
        let tank3 = [(1, Tank), (2, Tank), (3, Tank)];
        let darius = champion(vec![build(Ad, &["bruiser"], &[]), build(Tank, &["tank"], &[])]);
        assert_eq!(lean(22, 3094, &darius, &tank3, Some(&lich)), None, "AP text and no AP build: nothing");
        let amumu = champion(vec![build(Ap, &["ap"], &[]), build(Tank, &["tank"], &[])]);
        assert_eq!(lean(22, 3094, &amumu, &tank3, Some(&lich)), Some(Ap), "then the text decides");
        let measured = champion(vec![build(Ap, &["ap"], &[]), build(Tank, &["tank"], &[3094])]);
        assert_eq!(
            lean(22, 3094, &measured, &tank3, Some(&lich)),
            Some(Tank),
            "the champion's own link is never vetoed"
        );
        assert_eq!(
            lean(22, 1002, &darius, &tank3, Some(&apex)),
            Some(Tank),
            "text naming no family keeps it"
        );
        assert_eq!(lean(22, 1002, &darius, &tank3, None), Some(Tank), "and so does a card without text");
        let ap3 = [(1, Ap), (2, Ap), (3, Ap)];
        assert_eq!(lean(22, 3094, &amumu, &ap3, Some(&lich)), Some(Ap), "text that agrees keeps it");
    }

    #[test]
    fn only_a_family_the_text_names_vetoes_not_one_read_from_attacks_or_haste() {
        // Heavy Hitter: "Your Attacks deal additional physical damage equal to N% of your max Health."
        let heavy = AugmentFacts { onhit: true, ..AugmentFacts::default() };
        let darius = champion(vec![build(Ad, &["bruiser"], &[]), build(Tank, &["tank"], &[])]);
        let tank3 = [(1, Tank), (2, Tank), (3, Tank)];
        assert_eq!(lean(22, 1181, &darius, &tank3, Some(&heavy)), Some(Tank), "attacks don't name AD");
        // BEES!!!: "…your next Ability hit… Bees apply On-Hit effects."
        let bees = AugmentFacts { onhit: true, ..AugmentFacts::default() };
        let ezreal = champion(vec![build(Ad, &["crit"], &[]), build(Ap, &["ap"], &[])]);
        let ap3 = [(1, Ap), (2, Ap), (3, Ap)];
        assert_eq!(lean(22, 3086, &ezreal, &ap3, Some(&bees)), Some(Ap), "on-hit doesn't name AD");
        // Bread And Butter: "Your {{SpellName}} gains N Ability Haste."
        let haste = AugmentFacts { casts: true, ..AugmentFacts::default() };
        let ad3 = [(1, Ad), (2, Ad), (3, Ad)];
        assert_eq!(lean(22, 1103, &ezreal, &ad3, Some(&haste)), Some(Ad), "haste doesn't name AP");
        let erosion_like = AugmentFacts { ad_only: true, ..AugmentFacts::default() };
        assert_eq!(
            lean(22, 1103, &darius, &tank3, Some(&erosion_like)),
            Some(Ad),
            "AD named: the text decides"
        );
        let crit = AugmentFacts { crit: true, ..AugmentFacts::default() };
        assert_eq!(lean(22, 1328, &darius, &tank3, Some(&crit)), Some(Ad), "crit names AD");
        let bulk = AugmentFacts { bulk: true, ..AugmentFacts::default() };
        assert_eq!(lean(22, 1041, &ezreal, &ad3, Some(&bulk)), None, "health names Tank, which Ezreal lacks");
        let adapt = AugmentFacts { converts: true, ap_only: true, ..AugmentFacts::default() };
        assert_eq!(lean(22, 1205, &darius, &tank3, Some(&adapt)), Some(Tank), "a converter names nothing");
    }

    #[test]
    fn the_text_leans_by_what_it_names() {
        let ashe = champion(vec![build(Ap, &["ap", "hybrid"], &[]), build(Ad, &["crit", "on_hit"], &[])]);
        assert_eq!(lean_on(&ashe, 1030, &[]), Some(Ap), "AP alone");
        assert_eq!(lean_on(&ashe, 1328, &[]), Some(Ad), "crit, and attack speed for the crit build");
        assert_eq!(lean_on(&ashe, 2087, &[]), Some(Ap), "spells over attacks when the AD build is crit-led");
        assert_eq!(lean_on(&ashe, 1205, &[]), None, "a converter says nothing");
        assert_eq!(lean_on(&ashe, 1041, &[]), None, "no Tank build");
        assert_eq!(lean_on(&ashe, 5000, &[]), None, "no facts");
        let ezreal = champion(vec![build(Ad, &["bruiser", "crit"], &[]), build(Ap, &["ap"], &[])]);
        assert_eq!(lean_on(&ezreal, 2087, &[]), None, "the AD build is led by bruiser items");
        // Kayle-like: the on-hit archetype is in the AP build, so attack speed leans AP.
        let kayle = champion(vec![build(Ap, &["on_hit", "ap"], &[]), build(Tank, &["tank"], &[])]);
        let speed = AugmentFacts { attack_speed: true, ..AugmentFacts::default() };
        assert_eq!(from_text(&speed, &kayle.builds), Some(Ap));
        let both = AugmentFacts { ap_only: true, crit: true, ..AugmentFacts::default() };
        assert_eq!(from_text(&both, &ashe.builds), None, "two ways");
        let tank = champion(vec![build(Tank, &["tank"], &[]), build(Ad, &["bruiser"], &[])]);
        assert_eq!(from_text(&speed, &tank.builds), Some(Ad), "no on-hit or crit archetype: AD");
    }

    #[test]
    fn text_rules_keep_their_order() {
        let ashe = champion(vec![build(Ap, &["ap"], &[]), build(Ad, &["crit", "on_hit"], &[])]);
        let tank = champion(vec![build(Ap, &["ap"], &[]), build(Tank, &["tank"], &[])]);
        let none = AugmentFacts::default();
        let ap_and_bulk = AugmentFacts { ap_only: true, bulk: true, ..none.clone() };
        assert_eq!(
            from_text(&ap_and_bulk, &tank.builds),
            Some(Ap),
            "bulk is read only when nothing else votes"
        );
        let bulk = AugmentFacts { bulk: true, ..none.clone() };
        assert_eq!(from_text(&bulk, &tank.builds), Some(Tank));
        // Spells lean AP when the AD build is crit-led; an on-hit card is read as attacks instead.
        let casts = AugmentFacts { casts: true, ..none.clone() };
        assert_eq!(from_text(&casts, &ashe.builds), Some(Ap));
        let onhit_casts = AugmentFacts { onhit: true, casts: true, ..none };
        assert_eq!(from_text(&onhit_casts, &ashe.builds), Some(Ad), "the spells vote is skipped");
    }

    #[test]
    fn cards_lists_each_builds_cards_for_champions_with_two_or_more() {
        let ashe = champion(vec![build(Ap, &["ap"], &[]), build(Ad, &["crit"], &[1328])]);
        let annie = champion(vec![build(Ap, &["ap"], &[])]);
        let all = BTreeMap::from([(22, ashe), (1, annie)]);
        let pack = DataPack::from_json(PACK).unwrap();
        let cards = cards(&all, &pack, &facts());
        assert_eq!(cards.keys().copied().collect::<Vec<_>>(), vec![22], "Annie has one build");
        assert_eq!(cards[&22], vec![vec![1030, 2087], vec![1328]], "in the pack's order");
    }

    #[test]
    fn ashes_cards_from_her_real_file() {
        let ashe = crate::builds::tests::read_file(crate::builds::tests::ASHE).unwrap();
        let cards = cards(&BTreeMap::from([(22, ashe)]), &DataPack::from_json(PACK).unwrap(), &facts());
        // Eureka measured with Rabadon's, Archmage by its text; Critical Rhythm measured with crit.
        assert_eq!(cards[&22], vec![vec![1030, 2087], vec![1328]]);
    }

    #[test]
    fn augment_facts_read_the_cleaned_text_and_the_catalog() {
        let pack = DataPack::from_json(PACK).unwrap();
        let texts = HashMap::from([
            (1030, "Gain <scaleAP>@AP@ Ability Power</scaleAP>.".to_string()),
            (1041, "Become large, gaining <scaleHealth>@HealthPercent@%</scaleHealth> Health.".to_string()),
        ]);
        let catalog =
            deeparam::catalog(br#"{"augments": {"Archmage": {"gives": ["casts"], "uses": []}}}"#).unwrap();
        let facts = augment_facts(&pack, &texts, &catalog);
        assert_eq!(facts.len(), 6, "every augment, with or without text");
        assert!(facts[&1030].ap_only && facts[&1041].bulk && facts[&2087].casts);
        assert_eq!(facts[&5000], AugmentFacts::default());
    }
}
