//! A champion's kit as the card-reason rules read it: Riot's trait tags on each spell
//! (`bins::SlotTags`) and Data Dragon's spell names, ranges, cooldowns and text. Port of
//! kitfacts.py (K:33-124), keeping only the facts a surviving rule reads.

use super::text::plain_spell;
use crate::bins::SlotTags;
use crate::champdata::ChampionFacts;
use regex::Regex;
use std::collections::BTreeSet;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slot {
    Q,
    W,
    E,
    R,
}

impl Slot {
    pub const ALL: [Slot; 4] = [Slot::Q, Slot::W, Slot::E, Slot::R];

    pub fn index(self) -> usize {
        self as usize
    }
}

impl std::fmt::Display for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(["Q", "W", "E", "R"][self.index()])
    }
}

/// A set of Q, W, E, R.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Slots(u8);

impl Slots {
    #[cfg(test)]
    pub fn of(slots: &[Slot]) -> Slots {
        Slots(slots.iter().fold(0, |m, s| m | (1 << s.index())))
    }

    fn insert(&mut self, s: Slot) {
        self.0 |= 1 << s.index();
    }

    pub fn has(self, s: Slot) -> bool {
        self.0 & (1 << s.index()) != 0
    }

    pub fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn without_r(self) -> Slots {
        Slots(self.0 & !(1 << Slot::R.index()))
    }

    pub fn intersects(self, other: Slots) -> bool {
        self.0 & other.0 != 0
    }

    /// The one slot in the set, when there's exactly one (prototype `only`, P:181).
    pub fn only(self) -> Option<Slot> {
        if self.len() == 1 { Slot::ALL.into_iter().find(|s| self.has(*s)) } else { None }
    }
}

/// What the rules know about a kit. "Slots" facts name the spells that have the trait.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kit {
    /// Spell names, Q to R; a two-form name keeps its first part.
    pub names: [String; 4],
    /// Riot's trait tags per slot.
    pub tags: [BTreeSet<String>; 4],
    pub dashes: Slots,
    /// Spells that root, stun or otherwise lock a foe down.
    pub cc: Slots,
    pub knockback: Slots,
    pub shields: Slots,
    /// Heals or shields that reach allies.
    pub ally_hs: Slots,
    pub channel: Slots,
    /// Q/W/E damage spells with 900 to 20,000 range (25,000 is Data Dragon's "self").
    pub long_range: Slots,
    /// Attack-speed steroids.
    pub steroid: Slots,
    pub terrain: Slots,
    /// How many spells' text slows.
    pub slows: usize,
    /// Heals itself: a self heal, or any heal in the passive.
    pub heals: bool,
    pub self_shield: bool,
    /// Summons, clones, turrets.
    pub pets: bool,
    pub dot: bool,
    pub stealth: bool,
    /// The passive or a basic spell says "permanent".
    pub stacks: bool,
    pub r_damage: bool,
    /// R's last listed cooldown; 0 when it has none.
    pub ult_cd: f64,
    pub mana: bool,
    pub partype: String,
    /// The passive says critical strikes deal no bonus damage (Ashe).
    pub crit_no_bonus: bool,
    pub attack_range: f64,
}

const DASH: &[&str] =
    &["PositiveEffect_MoveBlock", "PositiveEffect_Teleport", "Trait_PlayerSelectedDashDirection"];
const CC: &[&str] =
    &["Trait_ImmobilizingCCSpell", "Trait_ImmobilizingCCAbility", "Trait_SwapsIntoImmobilizingCCAbility"];
const HEALS: &[&str] = &["Trait_ActiveHeal", "Trait_SelfHeal"];
const SHIELDS: &[&str] = &["Trait_Shield", "Trait_PassiveShield"];

const SELF_HEAL_WORDS: &str = r"heal(s|ing)? (him|her|it)self|heals? (him|her)\b|restores? (\w+ )?health|drains? (\w+ )?health|steals? (\w+ )?(life|health)|life ?steal|omnivamp|regenerat\w* (\w+ )?health|heals? for ";
static SELF_HEAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(SELF_HEAL_WORDS).expect("self-heal regex"));
static PASSIVE_HEAL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"{SELF_HEAL_WORDS}|\bheals?\b")).expect("passive-heal regex"));
static ALLY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\ball(y|ies|ied)\b").expect("ally regex"));
static PERMANENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"permanent(ly)?\b").expect("permanent regex"));
static PET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bsummon(s|ed)?\b|\bturret\b|tibbers|daisy|spiderling|voidling|ghoul|maiden|tentacle|sand soldier|\bplant\b|seeds?\b|packmate|clone|jack in the box|\bwall\b")
        .expect("pet regex")
});
static SLOW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bslow(s|ing|ed)?\b").expect("slow regex"));

impl Kit {
    pub fn new(dd: &ChampionFacts, tags: &SlotTags) -> Kit {
        let spell = |s: Slot| dd.spells.get(s.index());
        let text: [String; 4] = Slot::ALL.map(|s| {
            spell(s).map_or(String::new(), |sp| {
                format!("{} {}", plain_spell(&sp.description), plain_spell(&sp.tooltip)).to_lowercase()
            })
        });
        let range = |s: Slot| spell(s).map_or(0.0, |sp| sp.range.iter().copied().fold(0.0, f64::max));
        let passive = plain_spell(&dd.passive).to_lowercase();
        let having = |set: &[&str]| {
            let mut out = Slots::default();
            for s in Slot::ALL {
                if tags.slots[s.index()].iter().any(|t| set.contains(&t.as_str())) {
                    out.insert(s);
                }
            }
            out
        };
        let heals = having(HEALS);
        let shields = having(SHIELDS);
        let boon = having(&["PositiveEffect_Boon"]);
        let mut ally_hs = Slots::default();
        for s in Slot::ALL {
            if (heals.has(s) || shields.has(s)) && (boon.has(s) || ALLY.is_match(&text[s.index()])) {
                ally_hs.insert(s);
            }
        }
        let self_heal = Slot::ALL
            .into_iter()
            .any(|s| heals.has(s) && (!ally_hs.has(s) || SELF_HEAL.is_match(&text[s.index()])));
        let self_shield = Slot::ALL.into_iter().any(|s| {
            let t = &text[s.index()];
            shields.has(s) && (!ally_hs.has(s) || t.contains("himself") || t.contains("herself"))
        });
        let basic = [Slot::Q, Slot::W, Slot::E];
        let mut long_range = Slots::default();
        for s in basic {
            if (900.0..20000.0).contains(&range(s)) && tags.slots[s.index()].contains("Trait_DamageAbility") {
                long_range.insert(s);
            }
        }
        Kit {
            names: Slot::ALL.map(|s| {
                spell(s).map_or(String::new(), |sp| sp.name.split(" / ").next().unwrap_or("").to_string())
            }),
            tags: tags.slots.clone(),
            dashes: having(DASH),
            cc: having(CC),
            knockback: having(&["Trait_KnockBack"]),
            shields,
            ally_hs,
            channel: having(&["Trait_ChannelSpell"]),
            long_range,
            steroid: having(&["Trait_AttackBuff_Duration"]),
            terrain: having(&["Trait_CreateTerrain"]),
            slows: Slot::ALL.into_iter().filter(|s| SLOW.is_match(&text[s.index()])).count(),
            heals: self_heal || PASSIVE_HEAL.is_match(&passive),
            self_shield,
            pets: !having(&["Trait_Pet", "Trait_CreateClone"]).is_empty()
                || (PET.is_match(&passive) && passive.contains("summon")),
            dot: !having(&["Trait_DoT"]).is_empty(),
            stealth: !having(&["Trait_Invisibility", "Trait_Camouflage"]).is_empty()
                || tags.passive.contains("Trait_Invisibility"),
            stacks: PERMANENT.is_match(&passive)
                || basic.iter().any(|s| PERMANENT.is_match(&text[s.index()])),
            r_damage: tags.slots[Slot::R.index()].contains("Trait_DamageAbility"),
            ult_cd: spell(Slot::R).and_then(|sp| sp.cooldown.last().copied()).unwrap_or(0.0),
            mana: dd.partype == "Mana",
            partype: dd.partype.clone(),
            crit_no_bonus: passive.contains("critical strikes deal no bonus damage"),
            attack_range: dd.attack_range,
        }
    }

    pub fn spell(&self, s: Slot) -> &str {
        &self.names[s.index()]
    }

    /// The one slot whose tags hold `tag` (prototype `only(c, None, tag)`).
    pub fn only_tag(&self, tag: &str) -> Option<Slot> {
        let mut s = Slots::default();
        for x in Slot::ALL {
            if self.tags[x.index()].contains(tag) {
                s.insert(x);
            }
        }
        s.only()
    }

    pub fn r_has(&self, tag: &str) -> bool {
        self.tags[Slot::R.index()].contains(tag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::champdata::Spell;

    fn spell(name: &str, text: &str, range: f64, cooldown: &[f64]) -> Spell {
        Spell {
            name: name.into(),
            description: text.into(),
            tooltip: String::new(),
            range: vec![range],
            cooldown: cooldown.to_vec(),
        }
    }

    fn tags(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn graves_dashes_once_and_pokes_from_range() {
        let dd = ChampionFacts {
            partype: "Mana".into(),
            attack_range: 425.0,
            passive: "Graves's shotgun fires several bullets.".into(),
            spells: vec![
                spell(
                    "End of the Line",
                    "Graves fires a powder round that deals {{ e1 }} damage.",
                    925.0,
                    &[13.0, 6.0],
                ),
                spell(
                    "Smoke Screen",
                    "Graves throws a canister that <status>slows</status> foes.",
                    950.0,
                    &[26.0, 18.0],
                ),
                spell("Quickdraw", "Graves dashes and reloads.", 425.0, &[16.0, 12.0]),
                spell("Collateral Damage", "Graves fires an explosive shell.", 1000.0, &[100.0, 80.0, 60.0]),
            ],
            ..ChampionFacts::default()
        };
        let bin = SlotTags {
            slots: [
                tags(&["Trait_DamageAbility", "Trait_SignatureSpell", "Trait_AoE"]),
                tags(&["Trait_DamageAbility", "Trait_Target_Area", "Trait_AoE"]),
                tags(&["PositiveEffect_MoveBlock", "Trait_PlayerSelectedDashDirection"]),
                tags(&["Trait_Ultimate", "Trait_DamageAbility", "Trait_AoE"]),
            ],
            passive: BTreeSet::new(),
        };
        let k = Kit::new(&dd, &bin);
        assert_eq!(k.spell(Slot::W), "Smoke Screen");
        assert_eq!(k.dashes, Slots::of(&[Slot::E]));
        assert_eq!(k.long_range, Slots::of(&[Slot::Q, Slot::W]), "900+ range and a damage spell");
        assert_eq!((k.slows, k.r_damage, k.ult_cd, k.mana), (1, true, 60.0, true));
        assert_eq!((k.partype.as_str(), k.attack_range), ("Mana", 425.0));
        assert!(k.cc.is_empty() && !k.heals && !k.stacks && !k.pets && !k.stealth && !k.crit_no_bonus);
    }

    #[test]
    fn heals_shields_pets_and_the_passive() {
        let dd = ChampionFacts {
            partype: "Energy".into(),
            attack_range: 550.0,
            passive: "Summons a turret.<br>Her Critical Strikes deal no bonus damage.".into(),
            spells: vec![
                spell("Heal Burst / Mend", "Heals an ally. Also heals herself.", 800.0, &[8.0]),
                spell("Barrier", "Shields an ally and permanently gains armor.", 700.0, &[12.0]),
                spell("Snare", "Roots the target, slowing foes nearby.", 1100.0, &[10.0]),
                spell("Big Ult", "Stuns everyone.", 25000.0, &[120.0]),
            ],
            ..ChampionFacts::default()
        };
        let bin = SlotTags {
            slots: [
                tags(&["Trait_ActiveHeal"]),
                tags(&["Trait_Shield", "PositiveEffect_Boon"]),
                tags(&["Trait_ImmobilizingCCSpell", "Trait_DamageAbility"]),
                tags(&["Trait_ImmobilizingCCSpell", "Trait_Ultimate"]),
            ],
            passive: tags(&["Trait_Invisibility"]),
        };
        let k = Kit::new(&dd, &bin);
        assert_eq!(k.spell(Slot::Q), "Heal Burst", "a two-form name keeps its first");
        assert_eq!(k.ally_hs, Slots::of(&[Slot::Q, Slot::W]), "Q's text says ally, W is a boon");
        assert!(k.heals, "Q also heals herself");
        assert!(!k.self_shield, "W only shields allies");
        assert_eq!(k.cc.without_r().only(), Some(Slot::E));
        assert_eq!(k.long_range, Slots::of(&[Slot::E]));
        assert_eq!(k.slows, 1);
        assert!(k.stacks && k.pets && k.stealth && k.crit_no_bonus);
        assert!(!k.mana && !k.r_damage);
        assert_eq!(k.ult_cd, 120.0);
        assert_eq!(k.only_tag("PositiveEffect_Boon"), Some(Slot::W));
        assert!(k.r_has("Trait_Ultimate") && !k.r_has("Trait_Shield"));
    }

    #[test]
    fn a_kit_with_no_spells_is_empty_not_a_panic() {
        let k = Kit::new(&ChampionFacts::default(), &SlotTags::default());
        assert_eq!((k.spell(Slot::R), k.ult_cd, k.dashes.len()), ("", 0.0, 0));
    }

    #[test]
    fn slot_sets() {
        let s = Slots::of(&[Slot::W, Slot::R]);
        assert_eq!((s.len(), s.only(), s.without_r().only()), (2, None, Some(Slot::W)));
        assert!(s.intersects(Slots::of(&[Slot::R])) && !s.intersects(Slots::of(&[Slot::Q])));
        assert_eq!(format!("{}", Slot::E), "E");
    }
}
