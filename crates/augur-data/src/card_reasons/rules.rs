//! The card-reason rules. S and A cards run the strong list, D cards the weak list; the first
//! rule that writes something wins. There are no
//! universal, measured or "by games" lines, and a card that is S or A on at least half the
//! champions with a letter for it gets no description once the champion-specific rules have had
//! their turn.

use super::facts::{AugmentFacts, Champion};
use super::kit::Slot;
use super::tables::{self, Case, SlotKind};
use augur_core::styles::Damage;
use regex::Regex;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// The longest line that fits under one card in the overlay's hand-lettered font.
pub const MAX_CHARS: usize = augur_core::reasons::MAX_LINE_CHARS;
/// A card S or A on this share of the champions with a letter for it gets no description line.
pub const BROAD_GATE: f64 = 0.5;

static BANNED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(pick|take|choose|grab) (this|it)\b|%|\d+\s*(%|percent)|win rate|winrate|pick rate")
        .expect("banned regex")
});

/// A line fits under a card, never says which card to take and never shows a rate.
pub fn check_line(text: &str) -> Result<(), String> {
    if !clean(text) {
        return Err(format!("{text:?} isn't trimmed or has a double space; a name is probably missing"));
    }
    let n = text.chars().count();
    if n > MAX_CHARS {
        return Err(format!("{text:?} is {n} characters, over {MAX_CHARS}"));
    }
    if let Some(m) = BANNED.find(text) {
        return Err(format!(
            "{text:?} says {:?}; a line never tells you what to take or shows a rate",
            m.as_str()
        ));
    }
    Ok(())
}

/// Text with no stray space at either end and no double space. A spell name that went missing
/// leaves exactly that behind ("Empowers your E, ").
pub fn clean(text: &str) -> bool {
    text.trim() == text && !text.contains("  ")
}

/// The first candidate that fits and reads clean.
pub fn fit(candidates: &[String]) -> Option<String> {
    candidates.iter().find(|c| !c.is_empty() && clean(c) && c.chars().count() <= MAX_CHARS).cloned()
}

/// "Swain's", "Graves'".
pub fn poss(name: &str) -> String {
    if name.ends_with('s') { format!("{name}'") } else { format!("{name}'s") }
}

/// A line naming the spell, else the shorter one naming its slot.
pub fn named(long: String, short: String) -> Option<String> {
    fit(&[long, short])
}

/// "<what> your 3 dashes" when both counts agree, else "your dash" or "your dashes".
pub fn dash_line(c: &Champion, what: &str) -> String {
    let n = c.moves;
    if n >= 2 && c.moves_sure {
        format!("{what} your {n} dashes")
    } else if n == 1 {
        format!("{what} your dash")
    } else {
        format!("{what} your dashes")
    }
}

/// "Your 2 CC spells stack adaptive force", "Your CC spell stacks adaptive force".
pub fn cc_line(c: &Champion, many: &str, one: &str, obj: &str, short: &str) -> Option<String> {
    let n = c.kit.cc.len();
    if n >= 2 {
        fit(&[format!("Your {n} CC spells {many} {obj}"), format!("Your {n} CC spells {many} {short}")])
    } else {
        fit(&[format!("Your CC spell {one} {obj}"), format!("Your CC spell {one} {short}")])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// S and A cards: why it's strong.
    Strong,
    /// D cards: why it's weak.
    Weak,
}

/// What the rules read about one offered augment.
pub struct Card<'a> {
    pub id: i64,
    /// The cleaned text, case kept (`plain_augment`).
    pub text: &'a str,
    pub facts: &'a AugmentFacts,
    /// Its S/A share (`facts::broad`).
    pub broad: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    Line {
        rule: &'static str,
        text: String,
    },
    /// Strong almost everywhere: the letter says enough.
    Broad,
    NoRule,
}

fn said(rule: &'static str, text: impl Into<String>) -> Said {
    Said::Line { rule, text: text.into() }
}

/// The rule tables, looked up by augment id.
pub struct Rules {
    strong: BTreeMap<i64, Vec<Case>>,
    weak: BTreeMap<i64, Vec<Case>>,
    what: BTreeMap<i64, &'static str>,
    slots: BTreeMap<i64, (Slot, SlotKind)>,
    upgrades: BTreeMap<i64, (i64, &'static str)>,
}

impl Rules {
    pub fn from_tables() -> Rules {
        let by_id = |rows: Vec<tables::Row>| rows.into_iter().map(|r| (r.id, r.cases)).collect();
        Rules {
            strong: by_id(tables::strong_rows()),
            weak: by_id(tables::weak_rows()),
            what: tables::WHAT.iter().map(|(id, _, text)| (*id, *text)).collect(),
            slots: tables::SLOT_AUGMENTS.iter().map(|(id, _, slot, kind)| (*id, (*slot, *kind))).collect(),
            upgrades: tables::UPGRADES.iter().map(|(id, _, item, name)| (*id, (*item, *name))).collect(),
        }
    }

    pub fn line(&self, kind: Kind, card: &Card, c: &Champion) -> Said {
        match kind {
            Kind::Strong => self.strong_line(card, c),
            Kind::Weak => self.weak_line(card, c),
        }
    }

    /// Strong rules, in order: spell slot, the augment's own rules, a core item, the generic rules, the broad
    /// gate, the description.
    fn strong_line(&self, a: &Card, c: &Champion) -> Said {
        let f = a.facts;
        if let Some(text) = self.slots.get(&a.id).and_then(|(s, k)| slot_line(*s, *k, c)) {
            return said("spell_slot", text);
        }
        if let Some(text) = self.kit_line(Kind::Strong, a.id, c) {
            return said("aug_kit", text);
        }
        if let Some(item) = core_match(a.text, c) {
            let text = if item == "Hydras" {
                Some("Hydras are in your build".to_string())
            } else {
                fit(&[format!("{item} is in your build"), "Uses an item in your build".into()])
            };
            if let Some(text) = text {
                return said("core_item", text);
            }
        }
        let marksman = c.has_role("marksman");
        if f.range && marksman && c.range <= 550.0 {
            return said("range_short_adc", "Range for a short-range marksman");
        }
        if f.range && marksman {
            return said("range_adc", "More range for your autos");
        }
        if f.crit && (marksman || c.crit_build()) && !c.kit.crit_no_bonus {
            return said(
                "crit_adc",
                if c.crit_build() { "Crit for your crit build" } else { "Crit for your autos" },
            );
        }
        if f.attack_speed && c.attacker {
            return said("as_autos", "Attack speed for your autos");
        }
        if f.onhit && c.attacker {
            return said("onhit_autos", "On-hit for your autos");
        }
        if f.ult
            && c.ult_cd >= 100.0
            && let Some(text) = fit(&[
                format!("{} comes back sooner", c.spell(Slot::R)),
                "Your big ult comes back sooner".into(),
            ])
        {
            return said("ult_big", text);
        }
        if f.casts && c.damage == Damage::Ap && c.short_cds {
            return said("casts_mage", "More casts of your short spells");
        }
        if f.ally_hs && !c.kit.ally_hs.is_empty() {
            return said("ally_support", "Boosts your heals and shields");
        }
        if f.takedown && (c.has_role("assassin") || c.has_role("fighter")) {
            return said("takedown_diver", "Snowballs off your takedowns");
        }
        if a.broad >= BROAD_GATE {
            return Said::Broad;
        }
        self.what.get(&a.id).map_or(Said::NoRule, |text| said("what", *text))
    }

    /// Weak rules, in order: a lost summoner spell, the augment's own rules, the hard mismatches, a single
    /// slot, the description.
    fn weak_line(&self, a: &Card, c: &Champion) -> Said {
        let f = a.facts;
        if f.loses_summoner {
            return said("loses_summoner", "Costs you a summoner spell");
        }
        if let Some(text) = self.kit_line(Kind::Weak, a.id, c) {
            return said("aug_kit", text);
        }
        if f.ap_only && c.damage == Damage::Ad {
            return said("ap_on_ad", "AP augment, you're AD");
        }
        if f.ad_only && c.damage == Damage::Ap {
            return said("ad_on_ap", "AD augment, you're AP");
        }
        if (f.onhit || f.attack_speed) && !f.onhit_spells && c.caster && c.onhit == 0 {
            return said("autos_on_caster", "Wants autos; you cast spells");
        }
        if f.crit && c.damage == Damage::Ap {
            return said("crit_on_ap", "Crit does little for an AP kit");
        }
        if f.small && c.has_role("tank") {
            return said("small_tank", "Shrinks a frontliner");
        }
        if f.no_ult
            && let Some(text) = fit(&[format!("Costs you {}", c.spell(Slot::R)), "Costs you your ult".into()])
        {
            return said("no_ult_key", text);
        }
        if f.ally_hs && c.kit.ally_hs.is_empty() {
            return said("ally_non_support", "No ally heals or shields to boost");
        }
        if let Some(text) = self.slots.get(&a.id).and_then(|(s, k)| slot_only_line(*s, *k, c)) {
            return said("slot_only", text);
        }
        self.what.get(&a.id).map_or(Said::NoRule, |text| said("what", *text))
    }

    /// The augment's own rules: its item-upgrade row first, then its cases in order;
    /// the first that applies decides, and a line of nothing hands over to the next rule.
    fn kit_line(&self, kind: Kind, id: i64, c: &Champion) -> Option<String> {
        if let Some(&(item, name)) = self.upgrades.get(&id) {
            let built = c.has_core(item);
            let words = item_words(name);
            match kind {
                Kind::Strong if built => {
                    return fit(&[format!("Upgrades your {words}"), "Upgrades an item in your build".into()]);
                }
                Kind::Weak if !built => {
                    return fit(&[
                        format!("No {words} in your core build"),
                        format!("No {words} in your build"),
                    ]);
                }
                _ => {}
            }
        }
        let table = match kind {
            Kind::Strong => &self.strong,
            Kind::Weak => &self.weak,
        };
        table.get(&id)?.iter().find(|case| (case.when)(c)).and_then(|case| case.say.text(c))
    }
}

/// An item's name as a line says it after "your" or "No": "The Collector" reads "Collector".
fn item_words(name: &str) -> &str {
    name.strip_prefix("The ").unwrap_or(name)
}

fn slot_line(s: Slot, kind: SlotKind, c: &Champion) -> Option<String> {
    let name = c.spell(s);
    match kind {
        SlotKind::Empowers => fit(&[
            format!("Empowers your {s}, {name}"),
            format!("Empowers {name}"),
            format!("Haste and damage on your {s}"),
        ]),
        SlotKind::Hastes => fit(&[
            format!("Haste on your {s}, {name}"),
            format!("Haste on {name}"),
            format!("More casts of your {s}"),
        ]),
    }
}

fn slot_only_line(s: Slot, kind: SlotKind, c: &Champion) -> Option<String> {
    let verb = match kind {
        SlotKind::Empowers => "empowers",
        SlotKind::Hastes => "hastes",
    };
    let name = c.spell(s);
    fit(&[
        format!("Only {verb} your {s}, {name}"),
        format!("Only {verb} {name}"),
        format!("Only {verb} your {s}"),
    ])
}

/// A core item the augment's text names: a Spellblade item for "Spellblade",
/// "Hydras" for a Hydra quest, else the first core item whose name is in the text.
pub fn core_match<'a>(text: &str, c: &'a Champion) -> Option<&'a str> {
    if text.contains("Spellblade")
        && let Some(name) = c.first_core_in(tables::SHEEN)
    {
        return Some(name);
    }
    if text.contains("Hydra Item") && c.has_any_core(tables::HYDRAS) {
        return Some("Hydras");
    }
    c.core.iter().map(|i| i.name.as_str()).find(|n| !n.is_empty() && text.contains(n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card_reasons::facts::CoreItem;
    use crate::card_reasons::kit::{Kit, Slot, Slots};
    use Kind::{Strong, Weak};
    use augur_core::styles::Damage;
    use std::collections::BTreeSet;

    fn champion(id: i64, name: &str, roles: &[&str], damage: Damage, kit: Kit) -> Champion {
        Champion {
            id,
            name: name.into(),
            roles: roles.iter().map(|r| r.to_string()).collect(),
            damage,
            range: kit.attack_range,
            moves: 0,
            moves_sure: true,
            onhit: 0,
            ult_cd: kit.ult_cd,
            core: Vec::new(),
            short_cds: false,
            long_ult: false,
            frontline: false,
            caster: false,
            attacker: false,
            armor_scaling: false,
            mr_scaling: false,
            archmage: None,
            kit,
        }
    }

    #[test]
    fn a_line_fits_under_a_card_and_never_pushes_or_rates() {
        for ok in [
            "Your 2 CC spells stack force",
            "Upgrades your Sword of Blossoming Dawn",
            "Haste on your 3 dashes",
        ] {
            check_line(ok).unwrap();
        }
        assert!(check_line("Upgrades your Sword of Blossoming Dawns").unwrap_err().contains("39 characters"));
        for bad in [
            "Pick this for crit",
            "Take it early",
            "CHOOSE THIS",
            "grab it",
            "+20% size",
            "Gain 20 percent more",
            "Best win rate",
            "Top winrate",
            "Low pick rate",
        ] {
            assert!(check_line(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn fit_skips_a_name_that_went_missing() {
        let got = fit(&["Empowers your E, ".into(), "Empowers ".into(), "Haste and damage on your E".into()]);
        assert_eq!(got, Some("Haste and damage on your E".into()));
        assert!(check_line("Costs you ").is_err());
        assert!(check_line("Two  spaces").is_err());
        assert!(check_line(" comes back sooner").is_err());
        assert!(check_line("Costs you your ult").is_ok());
    }

    #[test]
    fn the_shipped_reasons_pass_the_line_rules() {
        let text = include_str!("../../../../data/reasons.json");
        let reasons = augur_core::reasons::Reasons::from_json(text).unwrap();
        assert!(!reasons.strings.is_empty());
        for s in &reasons.strings {
            check_line(s).unwrap();
        }
    }

    #[test]
    fn a_champion_without_spell_names_gets_the_fallback_wording() {
        let mut t = tahm();
        t.kit.names = names(["", "", "", ""]);
        let none = AugmentFacts::default();
        assert_eq!(
            said(Strong, &t, 3172, none.clone(), 0.3),
            line("spell_slot", "Haste and damage on your E")
        );
        let no_ult = AugmentFacts { no_ult: true, ..none.clone() };
        assert_eq!(said(Weak, &t, 1, no_ult, 0.1), line("no_ult_key", "Costs you your ult"));
        let ult = AugmentFacts { ult: true, ..none };
        t.ult_cd = 120.0;
        assert_eq!(said(Strong, &t, 1, ult, 0.1), line("ult_big", "Your big ult comes back sooner"));
    }

    #[test]
    fn fit_takes_the_first_that_fits() {
        let long = "x".repeat(39);
        assert_eq!(fit(&[long.clone(), "short".into()]), Some("short".into()));
        assert_eq!(fit(&[long, String::new()]), None);
        assert_eq!(fit(&["é".repeat(38)]), Some("é".repeat(38)), "characters, not bytes");
        assert_eq!((poss("Swain"), poss("Graves")), ("Swain's".to_string(), "Graves'".to_string()));
    }

    #[test]
    fn dash_and_cc_wording() {
        let mut c = champion(1, "Test", &["fighter"], Damage::Ad, Kit::default());
        c.moves = 3;
        assert_eq!(dash_line(&c, "Haste on"), "Haste on your 3 dashes");
        c.moves_sure = false;
        assert_eq!(dash_line(&c, "Haste on"), "Haste on your dashes", "a count only when both sources agree");
        c.moves = 1;
        assert_eq!(dash_line(&c, "Haste on"), "Haste on your dash");
        c.kit.cc = Slots::of(&[Slot::Q, Slot::E]);
        assert_eq!(
            cc_line(&c, "stack", "stacks", "adaptive force", "force").as_deref(),
            Some("Your 2 CC spells stack adaptive force")
        );
        c.kit.cc = Slots::of(&[Slot::E]);
        assert_eq!(
            cc_line(&c, "give", "gives", "you shields", "shields").as_deref(),
            Some("Your CC spell gives you shields")
        );
    }

    fn names(spells: [&str; 4]) -> [String; 4] {
        spells.map(String::from)
    }

    fn item(id: i64, name: &str) -> CoreItem {
        CoreItem { id, name: name.into() }
    }

    fn said(kind: Kind, c: &Champion, id: i64, facts: AugmentFacts, broad: f64) -> Said {
        Rules::from_tables().line(kind, &Card { id, text: "", facts: &facts, broad }, c)
    }

    fn line(rule: &'static str, text: &str) -> Said {
        Said::Line { rule, text: text.to_string() }
    }

    fn graves() -> Champion {
        let kit = Kit {
            names: names(["End of the Line", "Smoke Screen", "Quickdraw", "Collateral Damage"]),
            dashes: Slots::of(&[Slot::E]),
            long_range: Slots::of(&[Slot::Q, Slot::W]),
            slows: 1,
            r_damage: true,
            ult_cd: 60.0,
            mana: true,
            attack_range: 425.0,
            ..Kit::default()
        };
        Champion { moves: 1, attacker: true, ..champion(104, "Graves", &["marksman"], Damage::Ad, kit) }
    }

    fn tahm() -> Champion {
        let kit = Kit {
            names: names(["Tongue Lash", "Abyssal Dive", "Thick Skin", "Devour"]),
            dashes: Slots::of(&[Slot::W]),
            cc: Slots::of(&[Slot::Q, Slot::W, Slot::R]),
            shields: Slots::of(&[Slot::E, Slot::R]),
            ally_hs: Slots::of(&[Slot::E, Slot::R]),
            heals: true,
            attack_range: 175.0,
            ..Kit::default()
        };
        Champion {
            moves: 1,
            ult_cd: 80.0,
            frontline: true,
            caster: true,
            ..champion(223, "Tahm Kench", &["tank", "support"], Damage::Ap, kit)
        }
    }

    fn swain() -> Champion {
        let kit = Kit {
            names: names(["Death's Hand", "Vision of Empire", "Nevermove", "Demonic Ascension"]),
            cc: Slots::of(&[Slot::E]),
            heals: true,
            dot: true,
            long_range: Slots::of(&[Slot::W]),
            slows: 2,
            stacks: true,
            r_damage: true,
            ult_cd: 120.0,
            mana: true,
            attack_range: 525.0,
            ..Kit::default()
        };
        Champion { caster: true, ..champion(50, "Swain", &["mage", "support"], Damage::Ap, kit) }
    }

    fn ashe() -> Champion {
        let kit = Kit {
            names: names(["Ranger's Focus", "Volley", "Hawkshot", "Enchanted Crystal Arrow"]),
            steroid: Slots::of(&[Slot::Q]),
            cc: Slots::of(&[Slot::R]),
            long_range: Slots::of(&[Slot::W]),
            crit_no_bonus: true,
            ult_cd: 60.0,
            mana: true,
            attack_range: 600.0,
            ..Kit::default()
        };
        Champion {
            long_ult: true,
            attacker: true,
            ..champion(22, "Ashe", &["marksman", "support"], Damage::Ad, kit)
        }
    }

    fn lux() -> Champion {
        let kit = Kit {
            names: names(["Light Binding", "Prismatic Barrier", "Lucent Singularity", "Final Spark"]),
            cc: Slots::of(&[Slot::Q]),
            shields: Slots::of(&[Slot::W]),
            ally_hs: Slots::of(&[Slot::W]),
            long_range: Slots::of(&[Slot::Q, Slot::E]),
            ult_cd: 40.0,
            mana: true,
            attack_range: 550.0,
            ..Kit::default()
        };
        Champion {
            long_ult: true,
            caster: true,
            core: vec![item(3089, "Rabadon's Deathcap")],
            ..champion(99, "Lux", &["mage", "support"], Damage::Ap, kit)
        }
    }

    fn yi() -> Champion {
        let mut tags: [BTreeSet<String>; 4] = Default::default();
        tags[3] = BTreeSet::from(["Trait_AttackBuff_Duration".to_string(), "Trait_Ultimate".to_string()]);
        let kit = Kit {
            names: names(["Alpha Strike", "Meditate", "Wuju Style", "Highlander"]),
            tags,
            dashes: Slots::of(&[Slot::Q]),
            steroid: Slots::of(&[Slot::E, Slot::R]),
            channel: Slots::of(&[Slot::Q, Slot::W]),
            heals: true,
            ult_cd: 85.0,
            mana: true,
            attack_range: 175.0,
            ..Kit::default()
        };
        Champion {
            moves: 1,
            attacker: true,
            core: vec![item(3031, "Infinity Edge"), item(6675, "Navori Flickerblade")],
            ..champion(11, "Master Yi", &["fighter", "assassin"], Damage::Ad, kit)
        }
    }

    #[test]
    fn graves_lines() {
        let (g, none) = (graves(), AugmentFacts::default());
        assert_eq!(
            said(Strong, &g, 1134, none.clone(), 0.74),
            line("aug_kit", "You fight close; melee costs little")
        );
        assert_eq!(said(Strong, &g, 1315, none.clone(), 0.2), line("aug_kit", "A shield after your dash"));
        let range = AugmentFacts { range: true, ..none.clone() };
        assert_eq!(
            said(Strong, &g, 1071, range, 0.2),
            line("range_short_adc", "Range for a short-range marksman")
        );
        assert_eq!(
            said(Weak, &g, 1103, none.clone(), 0.2),
            line("slot_only", "Only hastes your Q, End of the Line")
        );
        let swap = AugmentFacts { loses_summoner: true, ..none.clone() };
        assert_eq!(said(Weak, &g, 1386, swap, 0.0), line("loses_summoner", "Costs you a summoner spell"));
        assert_eq!(said(Weak, &g, 1058, none, 0.1), line("aug_kit", "Cuts cooldowns; your damage is autos"));
    }

    #[test]
    fn tahm_kench_lines() {
        let (t, none) = (tahm(), AugmentFacts::default());
        assert_eq!(said(Weak, &t, 1019, none.clone(), 0.3), line("aug_kit", "Only speeds up your one dash"));
        let ult = AugmentFacts { ult: true, ..none.clone() };
        assert_eq!(said(Weak, &t, 1211, ult, 0.1), line("aug_kit", "Stores your damage; tanks deal little"));
        assert_eq!(
            said(Strong, &t, 3172, none.clone(), 0.3),
            line("spell_slot", "Empowers your E, Thick Skin")
        );
        let shrink = AugmentFacts { casts: true, small: true, takedown: true, ..none.clone() };
        assert_eq!(said(Weak, &t, 1373, shrink, 0.1), line("small_tank", "Shrinks a frontliner"));
        assert_eq!(said(Strong, &t, 1041, none, 0.58), line("aug_kit", "Size and health for the frontline"));
    }

    #[test]
    fn swain_lines() {
        let (s, none) = (swain(), AugmentFacts::default());
        assert_eq!(said(Strong, &s, 2077, none.clone(), 0.3), line("aug_kit", "Nevermove (E) heals you too"));
        assert_eq!(
            said(Strong, &s, 1015, none.clone(), 0.3),
            line("aug_kit", "Swain's heals also hit a foe")
        );
        assert_eq!(
            said(Strong, &s, 1375, none.clone(), 0.57),
            line("aug_kit", "Your CC spell stacks max health"),
            "a broad card still gets its kit line: the gate comes later"
        );
        assert_eq!(
            said(Strong, &s, 1001, none.clone(), 0.54),
            Said::Broad,
            "Titan's Resolve: no kit rule, and broad"
        );
        assert_eq!(said(Strong, &s, 1001, none.clone(), 0.3), line("what", "Fights stack force and resists"));
        let ap = AugmentFacts { ap_only: true, ..none };
        assert_eq!(said(Strong, &s, 3094, ap, 0.2), line("aug_kit", "Raw AP for your spells"));
    }

    #[test]
    fn ashe_lines() {
        let (a, none) = (ashe(), AugmentFacts::default());
        let big_shot = AugmentFacts { attack_speed: true, crit: true, ad_only: true, ..none.clone() };
        assert_eq!(said(Weak, &a, 3018, big_shot, 0.1), line("aug_kit", "Your crits deal no bonus damage"));
        let ult = AugmentFacts { ult: true, ..none.clone() };
        assert_eq!(said(Weak, &a, 1112, ult, 0.1), line("aug_kit", "You ult from afar; no CC to dodge"));
        assert_eq!(
            said(Strong, &a, 1134, none.clone(), 0.74),
            line("aug_kit", "Your long range turns into big stats")
        );
        let tap = AugmentFacts { attack_speed: true, onhit: true, ..none.clone() };
        assert_eq!(said(Strong, &a, 1081, tap, 0.3), line("as_autos", "Attack speed for your autos"));
        let range = AugmentFacts { range: true, ..none.clone() };
        assert_eq!(said(Strong, &a, 1115, range, 0.3), line("range_adc", "More range for your autos"));
        let zealot = AugmentFacts { attack_speed: true, crit: true, ..none };
        assert_eq!(
            said(Strong, &a, 2009, zealot, 0.3),
            line("as_autos", "Attack speed for your autos"),
            "her crits deal no bonus damage, so not the crit line"
        );
    }

    #[test]
    fn lux_lines() {
        let (l, none) = (lux(), AugmentFacts::default());
        assert_eq!(
            said(Strong, &l, 3173, none.clone(), 0.97),
            line("spell_slot", "Empowers your R, Final Spark")
        );
        assert_eq!(
            said(Strong, &l, 1105, none.clone(), 0.54),
            line("aug_kit", "You poke from afar; the speed stays")
        );
        assert_eq!(
            said(Weak, &l, 1054, none.clone(), 0.1),
            line("aug_kit", "Wants autos too; you cast spells")
        );
        assert_eq!(
            said(Weak, &l, 1996, none.clone(), 0.1),
            line("aug_kit", "No Sheen item in your core build")
        );
        assert_eq!(
            said(Strong, &l, 1156, none, 0.56),
            line("aug_kit", "Free rod; Rabadon's is in your build")
        );
    }

    #[test]
    fn master_yi_lines() {
        let (y, none) = (yi(), AugmentFacts::default());
        let basics = AugmentFacts { casts: true, no_ult: true, ..none.clone() };
        assert_eq!(said(Weak, &y, 1004, basics, 0.69), line("no_ult_key", "Costs you Highlander"));
        let ult = AugmentFacts { ult: true, ..none.clone() };
        assert_eq!(said(Weak, &y, 1088, ult, 0.1), line("aug_kit", "A second buff ult adds little"));
        assert_eq!(
            said(Weak, &y, 3171, none.clone(), 0.2),
            line("slot_only", "Only empowers your W, Meditate")
        );
        let casts = AugmentFacts { casts: true, ..none.clone() };
        assert_eq!(said(Weak, &y, 2087, casts, 0.3), line("aug_kit", "Suits AP casters; you're AD"));
        assert_eq!(
            said(Weak, &y, 2143, none.clone(), 0.1),
            line("aug_kit", "No Sundered Sky in your core build")
        );
        let zealot = AugmentFacts { attack_speed: true, crit: true, ..none.clone() };
        assert_eq!(said(Strong, &y, 2009, zealot, 0.3), line("crit_adc", "Crit for your crit build"));
        let recursion = AugmentFacts { casts: true, takedown: true, ..none };
        assert_eq!(
            said(Strong, &y, 1388, recursion, 0.54),
            line("takedown_diver", "Snowballs off your takedowns"),
            "the generic rules come before the broad gate"
        );
    }

    #[test]
    fn core_items_named_in_the_text() {
        let mut y = yi();
        y.core.push(item(3078, "Trinity Force"));
        assert_eq!(core_match("Your Spellblade effects deal more.", &y), Some("Trinity Force"));
        assert_eq!(core_match("Gain a Tiamat when completing a Hydra Item.", &y), None);
        y.core.push(item(3074, "Ravenous Hydra"));
        assert_eq!(core_match("Gain a Tiamat when completing a Hydra Item.", &y), Some("Hydras"));
        assert_eq!(core_match("Infinity Edge crits harder.", &y), Some("Infinity Edge"));
        let card = Card {
            id: 9999,
            text: "Infinity Edge crits harder.",
            facts: &AugmentFacts::default(),
            broad: 0.0,
        };
        assert_eq!(
            Rules::from_tables().line(Strong, &card, &y),
            line("core_item", "Infinity Edge is in your build")
        );
    }

    /// Every name-built case, on a champion whose name, spells, items and resource are all too long for
    /// a line: what it says still passes the line rules (a short form, or nothing).
    #[test]
    fn every_name_built_line_fits_with_long_names() {
        let long = "Abcdefghij Klmnopqrst Uvwxyzabcd Efgh";
        assert_eq!(long.chars().count(), 37);
        let mut c = champion(1, long, &["tank", "fighter", "marksman"], Damage::Ap, Kit::default());
        c.kit.names = names([long, long, long, long]);
        c.kit.partype = long.into();
        c.core = tables::SHEEN
            .iter()
            .chain(tables::CRIT_ITEMS)
            .chain(tables::HYDRAS)
            .map(|(id, _)| item(*id, long))
            .collect();
        let rows: Vec<tables::Row> = tables::strong_rows().into_iter().chain(tables::weak_rows()).collect();
        for row in &rows {
            for case in &row.cases {
                if let Some(text) = case.say.text(&c) {
                    check_line(&text).unwrap_or_else(|e| panic!("{}: {e}", row.name));
                }
            }
        }
        let none = AugmentFacts::default();
        assert_eq!(said(Strong, &c, 1996, none.clone(), 0.1), line("aug_kit", "Upgrades your Sheen item"));
        assert_eq!(said(Weak, &c, 1027, none.clone(), 0.1), line("aug_kit", "Needs dashes; you have none"));
        assert_eq!(said(Weak, &c, 1019, none, 0.1), line("aug_kit", "Needs dashes; you have none"));
    }

    #[test]
    fn an_item_upgrade_too_long_to_name_says_so_shorter() {
        let mut rules = Rules::from_tables();
        rules.upgrades.insert(1379, (4011, "Sword of Blossoming Dawns Mk II"));
        let mut c = champion(1, "Test", &["support"], Damage::Ap, Kit::default());
        c.core = vec![item(4011, "Sword of Blossoming Dawn")];
        let none = AugmentFacts::default();
        let card = Card { id: 1379, text: "", facts: &none, broad: 0.1 };
        assert_eq!(rules.line(Strong, &card, &c), line("aug_kit", "Upgrades an item in your build"));
        assert_eq!(
            Rules::from_tables().line(Strong, &card, &c),
            line("aug_kit", "Upgrades your Sword of Blossoming Dawn"),
            "38 characters still fits"
        );
    }

    #[test]
    fn a_core_item_too_long_to_name_says_so_shorter() {
        let mut c = champion(1, "Test", &["support"], Damage::Ap, Kit::default());
        c.core = vec![item(3190, "Locket of the Iron Solari")];
        let none = AugmentFacts::default();
        let card =
            Card { id: 9999, text: "Gain a Locket of the Iron Solari shield.", facts: &none, broad: 0.1 };
        assert_eq!(
            Rules::from_tables().line(Strong, &card, &c),
            line("core_item", "Uses an item in your build")
        );
        c.core = vec![item(3084, "Heartsteel")];
        let card = Card { text: "Heartsteel stacks twice.", ..card };
        assert_eq!(
            Rules::from_tables().line(Strong, &card, &c),
            line("core_item", "Heartsteel is in your build")
        );
    }

    /// Ashe's two cards: the short-spells rule doesn't speak for a champion with one short spell, so Mad
    /// Scientist (S or A nearly everywhere) gets the broad gate and Purist - Caster its description.
    #[test]
    fn a_marksman_mage_with_one_short_spell_gets_no_short_spells_line() {
        let kit = Kit { attack_range: 600.0, ..Kit::default() };
        let mut c = champion(22, "Ashe", &["marksman", "support"], Damage::Ap, kit);
        let casts = AugmentFacts { casts: true, ..AugmentFacts::default() };
        assert_eq!(said(Strong, &c, 1053, casts.clone(), 0.99), Said::Broad);
        assert_eq!(
            said(Strong, &c, 2018, casts.clone(), 0.08),
            line("what", "All your attack speed becomes haste")
        );
        c.short_cds = true;
        assert_eq!(
            said(Strong, &c, 2018, casts, 0.08),
            line("casts_mage", "More casts of your short spells")
        );
    }

    #[test]
    fn an_item_called_the_something_reads_without_its_article() {
        let mut c = champion(1, "Test", &["marksman"], Damage::Ad, Kit::default());
        let none = AugmentFacts::default();
        assert_eq!(
            said(Weak, &c, 1320, none.clone(), 0.1),
            line("aug_kit", "No Collector in your core build")
        );
        c.core = vec![item(6676, "The Collector")];
        assert_eq!(said(Strong, &c, 1320, none, 0.1), line("aug_kit", "Upgrades your Collector"));
    }
}
