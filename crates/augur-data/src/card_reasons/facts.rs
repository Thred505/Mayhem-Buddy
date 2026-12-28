//! What the card-reason rules know: about an augment, from its text and DeepARAM's catalog; about
//! a champion, from its kit, roles, damage type, core build and DeepARAM's kit numbers. Only what a
//! rule reads is kept.

use super::kit::{Kit, Slot};
use super::tables::{self, ItemRow};
use crate::deeparam::{DeepKit, Entry};
use augur_core::pack::{self, DataPack, Tier};
use augur_core::styles::{ChampionData, Damage};
use regex::Regex;
use std::collections::BTreeMap;
use std::sync::LazyLock;

static ATTACKS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\battacks? (apply|deal|grant)").expect("attacks regex"));
static CRIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bcrit").expect("crit regex"));
static ALLY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bally\b").expect("ally regex"));
static RESETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"resets? the cooldown").expect("resets regex"));
/// Haste for the Snowball, a summoner spell: not more casts of your spells.
static SNOWBALL_HASTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"ability haste on (?:your )?snowball|snowball gains ability haste").expect("snowball regex")
});
/// Health, armor or magic resist the card gives you: a gain word, maybe "you", maybe an amount or
/// "bonus"/"max", then the stat. The word after it is read too, to drop a "max Health Shield" or an
/// "Armor Penetration".
static GAIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(?:gain|gains|gaining|grant|grants|granting|increase|increases|increasing)\s+(?:you\s+)?(?:(?:n%?|a|bonus|max|%i:[^%\s]+%(?:n%?)?)\s+)*(?:health|armor|magic resist)\b(?:\s+(\w+))?",
    )
    .expect("gain regex")
});
/// The word after a gained stat that makes it something else.
const NOT_BULK_AFTER: &[&str] =
    &["shield", "regen", "regeneration", "damage", "penetration", "shred", "true", "magic", "physical"];

/// What an augment does, as the rules read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AugmentFacts {
    pub range: bool,
    /// More casts: haste, cooldown cuts, refunds, or all attack speed turned into haste.
    pub casts: bool,
    pub attack_speed: bool,
    /// "Your Abilities apply on-hit effects".
    pub onhit_spells: bool,
    pub onhit: bool,
    pub crit: bool,
    pub ap_only: bool,
    pub ad_only: bool,
    /// "…cannot use your Ultimate".
    pub no_ult: bool,
    pub ult: bool,
    /// Heals or shields allies.
    pub ally_hs: bool,
    pub takedown: bool,
    /// Makes you small.
    pub small: bool,
    /// "Replace a Summoner Spell".
    pub loses_summoner: bool,
    /// Turns attack damage into ability power or back (ADAPt, escAPADe): either damage works.
    pub converts: bool,
    /// Health, armor or magic resist for you, as the text says it (not damage that scales with
    /// health, shred, a health cost or a buff on an ally). The catalog isn't asked: its "health"
    /// also marks buffs on allies and either/or cards.
    pub bulk: bool,
}

impl AugmentFacts {
    /// From the cleaned text (`plain_augment`, case kept) and the augment's catalog entry.
    pub fn new(text: &str, entry: Option<&Entry>) -> AugmentFacts {
        let t = text.to_lowercase();
        let empty = Entry::default();
        let e = entry.unwrap_or(&empty);
        let has = |w: &str| t.contains(w);
        let gives = |k: &str| e.gives.contains(k);
        let uses = |k: &str| e.uses.contains(k);
        let convert = has("convert all of your attack speed");
        let ap = has("ability power") || has("magic penetration");
        let ad = has("attack damage") || has("lethality") || has("armor penetration");
        let adaptive = has("adaptive force");
        let no_ult = has("cannot use your ultimate");
        let haste = SNOWBALL_HASTE.replace_all(&t, "").contains("ability haste");
        AugmentFacts {
            range: has("attack range") || gives("range"),
            casts: convert
                || haste
                || has("cooldown reduction")
                || has("refund")
                || RESETS.is_match(&t)
                || gives("casts")
                || gives("haste_stat"),
            attack_speed: !convert && (has("attack speed") || gives("attack_speed")),
            onhit_spells: has("abilities apply {{ item_keyword_onhit"),
            onhit: has("on-hit") || ATTACKS.is_match(&t) || has("basic attack") || gives("onhit"),
            crit: has("critical") || CRIT.is_match(&t) || gives("crit") || uses("crit"),
            ap_only: ap && !ad && !adaptive,
            ad_only: ad && !ap && !adaptive,
            no_ult,
            ult: !no_ult
                && (has("ultimate") || gives("ult_casts") || uses("ult_casts") || gives("ult_haste")),
            ally_hs: ((has("allies") || ALLY.is_match(&t)) && (has("heal") || has("shield")))
                || gives("ally_hs")
                || gives("ally_hs_power")
                || e.kit.contains("allies"),
            takedown: has("takedown") || uses("takedown"),
            small: has("become tiny") || has("shrink") || gives("small"),
            loses_summoner: has("replace a summoner spell"),
            converts: has("convert bonus attack damage to ability power")
                || has("convert ability power to bonus attack damage"),
            bulk: GAIN
                .captures_iter(&t)
                .any(|c| c.get(1).is_none_or(|next| !NOT_BULK_AFTER.contains(&next.as_str()))),
        }
    }
}

/// A core-build item with the name the style list gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct CoreItem {
    pub id: i64,
    pub name: String,
}

/// What the rules know about a champion.
#[derive(Clone, Debug, PartialEq)]
pub struct Champion {
    pub id: i64,
    pub name: String,
    /// Data Dragon roles, lowercased.
    pub roles: Vec<String>,
    pub damage: Damage,
    /// Attack range.
    pub range: f64,
    pub kit: Kit,
    /// Dashes and blinks: the larger of Riot's tagged spells and DeepARAM's count.
    pub moves: u32,
    /// Both counts agree, so a line may say the number.
    pub moves_sure: bool,
    /// DeepARAM's on-hit hits in the kit.
    pub onhit: u32,
    /// Ultimate cooldown: the kit's, else DeepARAM's, else the style list's last R rank.
    pub ult_cd: f64,
    /// The AramHex core build, in order.
    pub core: Vec<CoreItem>,
    /// The second-fastest basic spell with a cooldown is 6 s or less at max rank (a 0 counts only
    /// for `tables::STACKED_COOLDOWNS`).
    pub short_cds: bool,
    pub long_ult: bool,
    pub frontline: bool,
    pub caster: bool,
    pub attacker: bool,
    pub armor_scaling: bool,
    pub mr_scaling: bool,
    /// The Archmage loop's haste target for this champion.
    pub archmage: Option<f64>,
}

pub struct ChampionInputs<'a> {
    pub champion: &'a pack::Champion,
    pub data: &'a ChampionData,
    pub kit: Kit,
    pub deep: Option<&'a DeepKit>,
    /// Item id -> name (`StylePack::items`).
    pub items: &'a BTreeMap<i64, String>,
    pub archmage: Option<f64>,
}

impl Champion {
    pub fn new(input: ChampionInputs) -> Champion {
        let ChampionInputs { champion, data, kit, deep, items, archmage } = input;
        let has = |r: &str| data.roles.iter().any(|x| x == r);
        let range = kit.attack_range;
        let onhit = deep.map_or(0, |d| d.onhit_hits);
        let tagged = kit.dashes.len() as u32;
        let deep_moves = deep.and_then(|d| d.moves);
        let r_last = data.cooldowns.r.last().copied().unwrap_or(0.0);
        let ult_cd =
            [kit.ult_cd, deep.map_or(0.0, |d| d.ult_cd)].into_iter().find(|cd| *cd != 0.0).unwrap_or(r_last);
        // A 0 is no plain cooldown (an ammo, stack or passive spell, `champdata`), so it isn't a short
        // spell, except the few whose real cooldown is short in play.
        let cds = &data.cooldowns;
        let mut basics: Vec<f64> = [(Slot::Q, &cds.q), (Slot::W, &cds.w), (Slot::E, &cds.e)]
            .into_iter()
            .filter_map(|(slot, c)| {
                c.last().copied().filter(|cd| *cd > 0.0 || tables::stacked_cooldown(champion.id, slot))
            })
            .collect();
        basics.sort_by(f64::total_cmp);
        let ratio = |keys: [&str; 2]| deep.is_some_and(|d| keys.iter().any(|k| d.ratios.contains(*k)));
        let attacker = has("marksman") || onhit > 0 || (data.damage == Damage::Ad && !kit.steroid.is_empty());
        Champion {
            id: champion.id,
            name: champion.name.clone(),
            roles: data.roles.clone(),
            damage: data.damage,
            range,
            moves: deep_moves.unwrap_or(0).max(tagged),
            moves_sure: deep_moves == Some(tagged),
            onhit,
            ult_cd,
            core: data
                .core_items
                .iter()
                .map(|id| CoreItem { id: *id, name: items.get(id).cloned().unwrap_or_default() })
                .collect(),
            short_cds: basics.len() >= 2 && basics[1] <= 6.0,
            long_ult: tables::LONG_ULT.iter().any(|(id, _)| *id == champion.id),
            frontline: has("tank") || (has("fighter") && range < 300.0 && !has("assassin")),
            caster: data.damage == Damage::Ap && !has("marksman"),
            attacker,
            armor_scaling: ratio(["bonus_armor", "armor"]),
            mr_scaling: ratio(["bonus_mr", "mr"]),
            archmage,
            kit,
        }
    }

    pub fn melee(&self) -> bool {
        self.range < 300.0
    }

    pub fn ranged(&self) -> bool {
        self.range >= 300.0
    }

    pub fn has_role(&self, role: &str) -> bool {
        self.roles.iter().any(|r| r == role)
    }

    pub fn spell(&self, slot: Slot) -> &str {
        self.kit.spell(slot)
    }

    pub fn has_core(&self, item: i64) -> bool {
        self.core.iter().any(|i| i.id == item)
    }

    pub fn has_any_core(&self, list: &[ItemRow]) -> bool {
        self.core.iter().any(|i| list.iter().any(|(id, _)| *id == i.id))
    }

    /// The first core item, in build order, that's on `list`, by the style list's name.
    pub fn first_core_in(&self, list: &[ItemRow]) -> Option<&str> {
        self.core.iter().find(|i| list.iter().any(|(id, _)| *id == i.id)).map(|i| i.name.as_str())
    }

    pub fn crit_build(&self) -> bool {
        self.core.iter().filter(|i| tables::CRIT_ITEMS.iter().any(|(id, _)| *id == i.id)).count() >= 2
    }

    pub fn onhit_build(&self) -> bool {
        self.has_any_core(tables::ONHIT_ITEMS)
    }
}

/// Augment id -> the share of S and A among the champions with a measured letter (S to D with a
/// number behind it, `DataPack::measured_tier`) for it; 0 when none has one.
pub fn broad(pack: &DataPack) -> BTreeMap<i64, f64> {
    pack.augments
        .iter()
        .map(|a| {
            let letters: Vec<Tier> = pack
                .tiers
                .keys()
                .map(|&c| pack.measured_tier(c, a.id))
                .filter(|t| matches!(t, Tier::S | Tier::A | Tier::B | Tier::C | Tier::D))
                .collect();
            let strong = letters.iter().filter(|t| matches!(t, Tier::S | Tier::A)).count();
            (a.id, strong as f64 / letters.len().max(1) as f64)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card_reasons::kit::Slots;
    use augur_core::styles::Cooldowns;

    fn entry(gives: &[&str], uses: &[&str], kit: &str) -> Entry {
        Entry {
            gives: gives.iter().map(|s| s.to_string()).collect(),
            uses: uses.iter().map(|s| s.to_string()).collect(),
            kit: kit.into(),
        }
    }

    // Real augment texts (16.23), cleaned by `plain_augment`, with their DeepARAM entries.
    #[test]
    fn augment_facts_from_text_and_the_catalog() {
        let big_shot = AugmentFacts::new(
            "Gain N Critical Strike Damage and N bonus Attack Damage. N of your Attack Speed is converted into Critical Strike Damage.",
            Some(&entry(&[], &["attack_speed"], "")),
        );
        assert!(big_shot.crit && big_shot.attack_speed && big_shot.ad_only && !big_shot.casts);
        let purist = AugmentFacts::new(
            "Gain percent cooldown reduction and convert all of your Attack Speed into Ability Haste.",
            Some(&entry(&["casts"], &[], "")),
        );
        assert!(purist.casts && !purist.attack_speed, "all attack speed becomes haste");
        let ethereal = AugmentFacts::new(
            "Your Abilities apply {{ Item_Keyword_OnHit }} effects. 1 second Cooldown per target.",
            Some(&entry(&["onhit"], &[], "")),
        );
        assert!(ethereal.onhit_spells && ethereal.onhit);
        let basics = AugmentFacts::new(
            "Gain increased Ability Damage, Healing, Shielding, and Ability Haste, but you cannot use your Ultimate Ability.",
            Some(&entry(&["hs_power", "casts", "haste_stat"], &[], "")),
        );
        assert!(basics.no_ult && !basics.ult && basics.casts && !basics.ap_only);
        let swing = AugmentFacts::new(
            "Replace a Summoner Spell with Heroic Swing. While swinging, automatically Attack the nearest enemy.",
            None,
        );
        assert!(swing.loses_summoner);
        let shrink = AugmentFacts::new(
            "Takedowns makes you smaller and grant Ability Haste and Movement Speed. Lose N% stacks on death.",
            Some(&entry(&["casts", "haste_stat", "move_speed", "small"], &["takedown"], "")),
        );
        assert!(shrink.small && shrink.casts && shrink.takedown);
        let goliath = AugmentFacts::new("Become large, gaining N% Health and N% Adaptive Force.", None);
        assert_eq!(
            goliath,
            AugmentFacts { bulk: true, ..AugmentFacts::default() },
            "adaptive force is neither AP-only nor AD-only"
        );
        let lich = AugmentFacts::new("Gain N Ability Power.", None);
        assert!(lich.ap_only && !lich.ad_only);
        let hug = AugmentFacts::new(
            "Healing or Shielding an allied champion with {{SpellName}} casts that spell again on N other nearby allied champions.",
            Some(&entry(&["ally_hs"], &[], "ally-targeted heal or shield")),
        );
        assert!(hug.ally_hs);
        let revolution = AugmentFacts::new(
            "Refresh your Ultimate after casting it (N seconds Cooldown or reset on death).",
            Some(&entry(&["ult_casts"], &[], "")),
        );
        assert!(revolution.ult && !revolution.no_ult);
        let typhoon = AugmentFacts::new(
            "Your Attacks shoot a missile at an additional target, dealing reduced damage.",
            None,
        );
        assert!(!typhoon.onhit, "\"attacks shoot\" isn't \"attacks apply\"");
        assert!(AugmentFacts::new("Your basic attacks hit harder.", None).onhit);
        assert!(AugmentFacts::new("Your critical strikes burn.", None).crit);
        assert!(AugmentFacts::new("x", Some(&entry(&[], &[], "heals or shields on allies"))).ally_hs);
    }

    #[test]
    fn armor_penetration_is_ad_text() {
        let thread = AugmentFacts::new(
            "Gain N% %i:scaleAPen% Armor Penetration and %i:scaleMPen% Magic Penetration.",
            None,
        );
        assert!(!thread.ap_only && !thread.ad_only, "Thread the Needle names both");
        assert!(AugmentFacts::new("Gain N% Armor Penetration.", None).ad_only);
    }

    // Real texts (16.23): the Snowball is a summoner spell, so its haste isn't more casts.
    #[test]
    fn ability_haste_on_the_snowball_isnt_more_casts() {
        let snowball = [
            (
                "Snowday",
                "Gain 100 Ability Haste on your Snowball. It deals additional magic damage when hitting an enemy. If you don't have one, gain a Snowball.",
            ),
            (
                "Biggest Snowball Ever",
                "Gain N Ability Haste on Snowball. Your snowball is BIG and will pass through minions. It Slows, Knocks Up champions, and deals additional damage. If you don't have one, gain a Snowball.",
            ),
            (
                "Holy Snowball",
                "Gain N Ability Haste on Snowball. You are briefly Invulnerable when you dash with Snowball. If you don't have one, gain a Snowball.",
            ),
            (
                "Pinball",
                "Your Snowball gains Ability Haste and deals extra True Damage. When the Snowball bounces off walls, it increases in size and damage and has a reduced Cooldown.",
            ),
        ];
        for (name, text) in snowball {
            assert!(!AugmentFacts::new(text, None).casts, "{name}");
        }
        assert!(AugmentFacts::new("Gain N Ability Haste. Gain a Snowball.", None).casts, "haste for you");
    }

    #[test]
    fn converters_and_bulk_for_the_build_leans() {
        let adapt =
            AugmentFacts::new("Convert Bonus Attack Damage to Ability Power. Gain N% Ability Power.", None);
        let escapade =
            AugmentFacts::new("Convert Ability Power to Bonus Attack Damage. Gain N% Attack Damage.", None);
        assert!(adapt.converts && escapade.converts && !adapt.ap_only && !escapade.ad_only);
        assert!(AugmentFacts::new("Gain N Health.", None).bulk);
        assert!(AugmentFacts::new("Gain N Armor and Magic Resist.", None).bulk);
        assert!(!AugmentFacts::new("Armored foes take more damage.", None).bulk, "armored isn't armor");
    }

    // Real augment texts (16.23), cleaned by `plain_augment`: bulk is health, armor or magic resist
    // the card gives you, said in the text.
    #[test]
    fn bulk_is_health_or_resists_you_gain() {
        let gains = [
            ("Celestial Body", "Gain N Health, but you deal N% less damage."),
            ("Goliath", "Become large, gaining N% Health and N% Adaptive Force."),
            ("Mind to Matter", "Increase max Health by half of your Mana."),
            (
                "Soul Eater",
                "Immobilizing an enemy champion grants N max Health. If taken as your second Augment, starts with N Health.",
            ),
            (
                "Growth Spurt",
                "Gain Growth Spurt as a Summoner Spell. Growth Spurt suddenly increases your size, Knocking Up nearby enemies and granting max Health.",
            ),
            (
                "Outlaw's Grit",
                "After using a Dash, Blink, or Teleport Ability you gain N Armor and Magic Resist up to N stacks.",
            ),
            (
                "Stay Resolute",
                "When {{Spellname}} damages enemy champions, gain N Armor and Magic Resistance.",
            ),
            (
                "Adaptive Ward",
                "Striking an enemy champion with {{SpellName}} grants you N Armor or Magic Resist based on their damage type for N seconds. This effect can stack.",
            ),
            (
                "Mosh Monster",
                "Casting {{SpellName}} grants N bonus Health and Slows nearby enemies for the duration of {{SpellName}} Getting a takedown permanently increases this effect.",
            ),
        ];
        for (name, text) in gains {
            assert!(AugmentFacts::new(text, None).bulk, "{name}");
        }
    }

    // Damage that scales with health, shred, a health cost, a buff on an ally and scaling on resists
    // you already have are not bulk; neither is a catalog "health" with no gain in the text.
    #[test]
    fn damage_shred_and_others_resists_are_not_bulk() {
        let not_bulk = [
            (
                "Apex Inventor",
                "Gain N Item Haste (equivalent to N% Item CDR). Item Haste reduces the cooldown %i:cooldown% of all Item Abilities.",
            ),
            (
                "Circle of Death",
                "Healing and Health Regen also deals magic damage to the nearest enemy champion.",
            ),
            ("Erosion", "Damaging enemies adds a stacking Armor and Magic Resist shred for Ns."),
            ("Glass Cannon", "Reduce max Health by N%. Deal an extra N damage as true damage."),
            (
                "Magic Missile",
                "Dealing Ability damage fires N missiles, each dealing percent max Health true damage based on distance traveled.",
            ),
            (
                "Mad Scientist",
                "On each Revive, you grow large (gaining Adaptive Force and Health) or tiny (gaining Ability Haste and Movement Speed).",
            ),
            (
                "En Passant",
                "Periodically identify Vitals on enemy champions. Hitting them with Attacks or Abilities deals max Health true damage, restores Health, and grants Movement Speed. These effects can stack.",
            ),
            (
                "Windspeaker's Blessing",
                "Your Healing and Shielding also increases the target's Armor and Magic Resist for 3 seconds.",
            ),
            (
                "Protein Shake",
                "Gain %i:scaleHealShield%N% Heal and Shield Power based on bonus Armor and Magic Resist.",
            ),
            (
                "Final Form",
                "After casting your Ultimate, gain a max Health Shield, Omnivamp and Movement Speed for N seconds.",
            ),
            (
                "Dawnbringer's Resolve",
                "When dropping below N% Health, heal for N% max Health over 3 seconds. Resets on death or every N seconds.",
            ),
            (
                "Upgrade Stormsurge",
                "Stormsurge's Squall now always detonates in an area, dealing max Health magic damage. Enemy champions caught in the initial blast are marked by Squall. Gain %i:goldCoins% N Gold.",
            ),
            ("Heavy Hitter", "Your Attacks deal additional physical damage equal to N% of your max Health."),
            (
                "Mercy's Strike",
                "After healing or shielding your ally with {{SpellName}}, your next basic attack gains attack range, attack speed and deals bonus max Health magic damage.",
            ),
            (
                "Gift of the Drowned",
                "%i:scaleHealth% Bonus Health is converted into %i:scaleAPen% Lethality. Gain N Lethality.",
            ),
            (
                "Thread the Needle",
                "Gain N% %i:scaleAPen% Armor Penetration and %i:scaleMPen% Magic Penetration.",
            ),
        ];
        for (name, text) in not_bulk {
            assert!(!AugmentFacts::new(text, None).bulk, "{name}");
        }
        let windspeaker = entry(&["armor", "magic_resist"], &[], "");
        assert!(
            !AugmentFacts::new(
                "Your Healing and Shielding also increases the target's Armor.",
                Some(&windspeaker)
            )
            .bulk,
            "the catalog's gives include buffs on allies"
        );
        assert!(!AugmentFacts::new("Become large.", Some(&entry(&["health", "big"], &[], ""))).bulk);
        assert!(!AugmentFacts::new("Gain N Health Regeneration.", None).bulk, "regeneration isn't health");
    }

    fn data(roles: &[&str], damage: Damage, q: &[f64], w: &[f64], e: &[f64], core: &[i64]) -> ChampionData {
        ChampionData {
            roles: roles.iter().map(|r| r.to_string()).collect(),
            damage,
            core_items: core.to_vec(),
            cooldowns: Cooldowns { q: q.to_vec(), w: w.to_vec(), e: e.to_vec(), r: vec![] },
            builds: vec![],
            wod: vec![],
            destiny: vec![],
            paths: vec![],
            fourth: vec![],
            starts: vec![],
        }
    }

    fn deep(moves: Option<u32>, onhit_hits: u32, ult_cd: f64, ratios: &[&str]) -> DeepKit {
        DeepKit { moves, onhit_hits, ult_cd, ratios: ratios.iter().map(|r| r.to_string()).collect() }
    }

    fn champ(id: i64, name: &str) -> pack::Champion {
        pack::Champion { id, name: name.into(), alias: name.into() }
    }

    #[test]
    fn champion_facts_from_the_kit_and_build() {
        let items = BTreeMap::from([
            (3031, "Infinity Edge".to_string()),
            (6675, "Navori Flickerblade".to_string()),
            (3084, "Heartsteel".to_string()),
        ]);
        // Tahm Kench: Data Dragon lists no R cooldown, so DeepARAM's 80 s stands; Riot's tags
        // and DeepARAM agree on one dash.
        let tahm = Champion::new(ChampionInputs {
            champion: &champ(223, "Tahm Kench"),
            data: &data(&["tank", "support"], Damage::Ap, &[7.0, 5.0], &[21.0, 17.0], &[3.0], &[3084]),
            kit: Kit { attack_range: 175.0, dashes: Slots::of(&[Slot::W]), ..Kit::default() },
            deep: Some(&deep(Some(1), 0, 80.0, &["ap"])),
            items: &items,
            archmage: None,
        });
        assert_eq!((tahm.moves, tahm.moves_sure, tahm.ult_cd), (1, true, 80.0));
        assert!(tahm.frontline && tahm.caster && !tahm.attacker && tahm.melee());
        assert!(tahm.short_cds, "second-fastest basic spell (Q 5 s) is 6 s or less");
        assert!(tahm.has_core(3084) && tahm.core[0].name == "Heartsteel");
        // Master Yi: an AD kit with attack-speed steroids is an attacker; two crit items make a crit build.
        let yi = Champion::new(ChampionInputs {
            champion: &champ(11, "Master Yi"),
            data: &data(&["fighter", "assassin"], Damage::Ad, &[18.0], &[10.0], &[14.0], &[3031, 6675]),
            kit: Kit {
                attack_range: 175.0,
                dashes: Slots::of(&[Slot::Q]),
                steroid: Slots::of(&[Slot::E, Slot::R]),
                ult_cd: 85.0,
                ..Kit::default()
            },
            deep: Some(&deep(Some(1), 0, 85.0, &["bonus_ad"])),
            items: &items,
            archmage: Some(330.0),
        });
        assert!(yi.attacker && yi.crit_build() && !yi.onhit_build() && !yi.frontline && !yi.caster);
        assert!(!yi.short_cds && !yi.armor_scaling && yi.archmage == Some(330.0));
        assert_eq!(yi.first_core_in(tables::CRIT_ITEMS), Some("Infinity Edge"));
        // Ashe without DeepARAM data: no dash count is ever sure; the kit's ult cooldown stands.
        let ashe = Champion::new(ChampionInputs {
            champion: &champ(22, "Ashe"),
            data: &data(&["marksman", "support"], Damage::Ad, &[0.0], &[4.0], &[], &[]),
            kit: Kit { attack_range: 600.0, ult_cd: 60.0, ..Kit::default() },
            deep: None,
            items: &items,
            archmage: None,
        });
        assert_eq!((ashe.moves, ashe.moves_sure, ashe.onhit, ashe.ult_cd), (0, false, 0, 60.0));
        assert!(ashe.long_ult && ashe.attacker && ashe.ranged());
        assert!(!ashe.short_cds, "Q has no cooldown (0), so W is her only short spell");
        let armored = Champion::new(ChampionInputs {
            champion: &champ(54, "Malphite"),
            data: &data(&["tank"], Damage::Ap, &[], &[], &[], &[]),
            kit: Kit::default(),
            deep: Some(&deep(None, 0, 0.0, &["bonus_armor", "ap"])),
            items: &items,
            archmage: None,
        });
        assert!(armored.armor_scaling && !armored.mr_scaling && !armored.moves_sure);
    }

    #[test]
    fn a_zero_cooldown_is_no_short_spell_except_a_stacked_one() {
        let items = BTreeMap::new();
        let make = |id: i64, name: &str, q: &[f64], w: &[f64], e: &[f64]| {
            Champion::new(ChampionInputs {
                champion: &champ(id, name),
                data: &data(&["mage"], Damage::Ap, q, w, e, &[]),
                kit: Kit { attack_range: 550.0, ..Kit::default() },
                deep: None,
                items: &items,
                archmage: None,
            })
        };
        // Vayne: W is passive (0); Q 2 s and E 12 s leave one short spell.
        assert!(!make(67, "Vayne", &[2.0], &[0.0], &[12.0]).short_cds, "a 0 isn't the fastest spell");
        // Veigar: Data Dragon gives W no plain cooldown, but his stacks cut its real one short.
        assert!(make(45, "Veigar", &[4.0], &[0.0], &[14.0]).short_cds, "STACKED_COOLDOWNS counts his W");
        // The same kit on another champion has one short spell.
        assert!(!make(1, "Annie", &[4.0], &[0.0], &[14.0]).short_cds);
    }

    #[test]
    fn broad_leaves_out_letters_from_fewer_games() {
        // As below, with rates: C's D on One has no number (fewer games), so only S and A count.
        let pack = DataPack::from_json(
            r#"{"patch": "16.23", "aramhex_seq": 1,
              "augments": [{"id": 1, "name": "One", "rarity": "gold"}, {"id": 2, "name": "Two", "rarity": "gold"}],
              "champions": [{"id": 10, "name": "A", "alias": "A"}, {"id": 11, "name": "B", "alias": "B"},
                            {"id": 12, "name": "C", "alias": "C"}],
              "tiers": {"10": "S?", "11": "A-", "12": "D-"},
              "rates": {"10": "5500 0", "11": "5200 0", "12": "0 0"}}"#,
        )
        .unwrap();
        assert_eq!(broad(&pack)[&1], 1.0);
    }

    #[test]
    fn broad_counts_s_and_a_among_champions_with_a_letter() {
        let pack = DataPack::from_json(
            r#"{"patch": "16.23", "aramhex_seq": 1,
              "augments": [{"id": 1, "name": "One", "rarity": "gold"}, {"id": 2, "name": "Two", "rarity": "gold"}],
              "champions": [{"id": 10, "name": "A", "alias": "A"}, {"id": 11, "name": "B", "alias": "B"},
                            {"id": 12, "name": "C", "alias": "C"}],
              "tiers": {"10": "S?", "11": "A-", "12": "D-"}}"#,
        )
        .unwrap();
        let b = broad(&pack);
        assert!((b[&1] - 2.0 / 3.0).abs() < 1e-9);
        assert_eq!(b[&2], 0.0, "no letter anywhere: no share");
    }
}
