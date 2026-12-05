//! What the play styles add to a pick: one note per card, the lines under the cards, and what
//! shows while you're dead. Pure: the run loop and the overlay only display what this returns.

use crate::goals::{base_at_rank, cooldown_now};
use crate::pack::{DataPack, Tier};
use crate::riot::Build;
use crate::score;
use crate::styles::{Damage, Goal, Kind, SLOTS, Source, Style, StylePack};

/// The most item suggestions shown while you're dead.
pub const DEAD_ITEMS: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    /// "+25 haste → 110 / 230": the offer adds to the stat your running goal needs.
    Goal { stat: String, add: f64, now: f64, target: f64 },
    /// "Builds Spellblade (2 of 3)": the offer belongs to a style you've started; `n` counts it.
    Builds { style: String, n: u32, full: u32 },
    /// "Unlocks Archmage loop": taking the offer starts a style that suits your champion.
    Unlocks { style: String },
    /// "Fits Magic Missile": the offer shares tags with an augment you picked.
    Fits { augment: String },
}

impl Note {
    pub fn text(&self) -> String {
        match self {
            Note::Goal { stat, add, now, target } => format!(
                "+{} {} → {} / {}",
                amount(stat, *add),
                label(stat),
                amount(stat, now + add),
                amount(stat, *target)
            ),
            Note::Builds { style, n, full } if n <= full => format!("Builds {style} ({n} of {full})"),
            Note::Builds { style, .. } => format!("Builds {style}"),
            Note::Unlocks { style } => format!("Unlocks {style}"),
            Note::Fits { augment } => format!("Fits {augment}"),
        }
    }
}

/// What shows while you're dead: the style and its goal, and up to `DEAD_ITEMS` item ids.
#[derive(Clone, Debug, PartialEq)]
pub struct Dead {
    pub title: String,
    pub items: Vec<i64>,
}

/// The Live Client's name for a goal stat ("haste" is `abilityHaste`). `None` for a stat Augur
/// doesn't know how to read.
pub fn live_stat(stat: &str) -> Option<&'static str> {
    match stat {
        "haste" => Some("abilityHaste"),
        "crit" => Some("critChance"),
        "attack-speed" => Some("attackSpeed"),
        "health" => Some("maxHealth"),
        "ap" => Some("abilityPower"),
        "ad" => Some("attackDamage"),
        _ => None,
    }
}

/// An item's base id: Riot gives mode copies of items ids like 773115 for 3115.
pub fn base_item(id: i64) -> i64 {
    if id >= 10000 { id % 10000 } else { id }
}

fn label(stat: &str) -> &str {
    match stat {
        "attack-speed" => "attack speed",
        "ap" => "AP",
        "ad" => "AD",
        s => s,
    }
}

/// Crit is a fraction in the game (0.25) and a percent on screen; attack speed keeps two decimals;
/// everything else is a whole number.
fn amount(stat: &str, x: f64) -> String {
    match stat {
        "crit" => format!("{:.0}%", x * 100.0),
        "attack-speed" => format!("{x:.2}"),
        _ => format!("{x:.0}"),
    }
}

/// "haste 85 / 135": your value now and your target, in the stat's on-screen form.
fn progress(stat: &str, now: f64, target: f64) -> String {
    format!("{} {} / {}", label(stat), amount(stat, now), amount(stat, target))
}

fn goal_stat(goal: &Goal) -> &str {
    match goal {
        Goal::SpellLoop { .. } => "haste",
        Goal::Stat { stat, .. } => stat,
    }
}

/// One moment of a game: your champion, your picks so far (in order) and your build.
pub struct Scene<'a> {
    pub pack: &'a DataPack,
    pub styles: &'a StylePack,
    pub champion: Option<i64>,
    pub picks: &'a [i64],
    /// `None` when the game hasn't answered lately: notes that need numbers are left out.
    pub build: Option<&'a Build>,
}

impl Scene<'_> {
    fn is_member(s: &Style, id: i64) -> bool {
        s.core.contains(&id) || s.support.contains(&id)
    }

    /// Styles you've started (a core augment picked): how many members you hold, and the index
    /// of the latest one in your picks.
    fn started(&self) -> Vec<(&Style, u32, usize)> {
        self.styles
            .styles
            .iter()
            .filter(|s| s.source == Source::Hand || self.suits(s))
            .filter(|s| self.picks.iter().any(|p| s.core.contains(p)))
            .filter_map(|s| {
                let held = self.picks.iter().filter(|p| Self::is_member(s, **p)).count() as u32;
                let last = self.picks.iter().rposition(|p| Self::is_member(s, *p))?;
                Some((s, held, last))
            })
            .collect()
    }

    /// The style you're on: the started one with the most members picked; on a tie, the one you
    /// added to most recently, then the earlier in the list.
    pub fn active(&self) -> Option<&Style> {
        let mut best: Option<(&Style, u32, usize)> = None;
        for (s, held, last) in self.started() {
            if best.is_none_or(|(_, h, l)| (held, last) > (h, l)) {
                best = Some((s, held, last));
            }
        }
        best.map(|(s, _, _)| s)
    }

    /// The style names your champion, or is generic and shares one of its roles; and doesn't skip it.
    pub fn suits(&self, s: &Style) -> bool {
        let Some(c) = self.champion else { return false };
        let roles = self.styles.champions.get(&c).map(|d| d.roles.as_slice()).unwrap_or(&[]);
        !s.skip.contains(&c)
            && (s.champions.contains(&c)
                || (s.kind == Kind::Generic && roles.iter().any(|r| s.roles.contains(r))))
    }

    /// The running goal: its style, stat, your value now and your champion's target.
    fn goal(&self) -> Option<(&Style, &str, f64, f64)> {
        let style = self.active()?;
        let c = self.champion?;
        let goal = style.goal.as_ref()?;
        let stat = goal_stat(goal);
        let target = match goal {
            Goal::SpellLoop { .. } => style.targets.get(&c)?.value,
            Goal::Stat { target, .. } => style.targets.get(&c).map_or(*target, |t| t.value),
        };
        let now = *self.build?.stats.get(live_stat(stat)?)?;
        Some((style, stat, now, target))
    }

    /// The offer is a trap on your champion: no style note offers it.
    fn is_trap(&self, offer: i64) -> bool {
        self.champion.and_then(|c| self.styles.traps.get(&c)).is_some_and(|t| t.contains(&offer))
    }

    /// One note for an offered augment, the first that applies: goal progress, then a chain you've
    /// started, then a style it unlocks, then a tag match with a pick. A trap on your champion
    /// gets no chain or unlock note.
    pub fn note(&self, offer: i64) -> Option<Note> {
        if let Some((_, stat, now, target)) = self.goal()
            && let Some(add) = self.styles.grants.get(&offer).and_then(|g| g.get(stat)).filter(|a| **a > 0.0)
        {
            return Some(Note::Goal { stat: stat.to_string(), add: *add, now, target });
        }
        let trap = self.is_trap(offer);
        let started = self.started();
        let active = self.active().map(|s| s.id.as_str());
        let builds = started
            .iter()
            .filter(|_| !trap)
            .filter(|(s, _, _)| Self::is_member(s, offer) && !self.picks.contains(&offer))
            .min_by_key(|(s, _, _)| Some(s.id.as_str()) != active);
        if let Some((s, held, _)) = builds {
            return Some(Note::Builds { style: s.name.clone(), n: held + 1, full: s.full });
        }
        let unlocks = self
            .styles
            .styles
            .iter()
            .filter(|_| !trap)
            .filter(|s| s.core.contains(&offer) && !started.iter().any(|(t, _, _)| t.id == s.id))
            .filter(|s| self.suits(s) && self.passes_gate(s, offer))
            .min_by_key(|s| s.kind != Kind::Champion);
        if let Some(s) = unlocks {
            return Some(Note::Unlocks { style: s.name.clone() });
        }
        let view = score::score(self.pack, self.champion, &[offer], self.picks).pop()?;
        view.fits.map(|augment| Note::Fits { augment })
    }

    /// A hand style that names your champion always passes; otherwise the offer's tier for your
    /// champion must be C or better (or "few games"). Auto entries never skip it, so a chain
    /// whose augment has gone bad since the list was built goes quiet.
    fn passes_gate(&self, s: &Style, offer: i64) -> bool {
        let Some(c) = self.champion else { return false };
        (s.champions.contains(&c) && s.source == Source::Hand) || self.pack.tier(c, offer) != Tier::D
    }

    /// The lines under the cards: "<style>: <play>", then the goal's numbers when there's a goal.
    /// With no play line yet: "<style>: <members not picked yet>", or just the name once all are.
    pub fn under(&self) -> Vec<String> {
        let Some(style) = self.active() else { return Vec::new() };
        let first = if style.play.trim().is_empty() {
            let left: Vec<&str> = style
                .core
                .iter()
                .chain(&style.support)
                .filter(|id| !self.picks.contains(id) && !self.is_trap(**id))
                .filter_map(|id| self.pack.augment(*id).map(|a| a.name.as_str()))
                .collect();
            if left.is_empty() { style.name.clone() } else { format!("{}: {}", style.name, left.join(", ")) }
        } else {
            format!("{}: {}", style.name, style.play)
        };
        let mut lines = vec![first];
        if let Some((_, stat, now, target)) = self.goal() {
            let mut line = progress(stat, now, target);
            if matches!(style.goal, Some(Goal::SpellLoop { .. })) {
                let spells = self.loop_cooldowns(style, now);
                if !spells.is_empty() {
                    line = format!("{line} · {}", spells.join(", "));
                }
            }
            lines.push(line);
        }
        lines
    }

    /// "Q 2.1 s" for each loop spell, at your current rank and haste.
    fn loop_cooldowns(&self, style: &Style, haste: f64) -> Vec<String> {
        let (Some(c), Some(build)) = (self.champion, self.build) else { return Vec::new() };
        let Some(cooldowns) = self.styles.champions.get(&c).map(|d| &d.cooldowns) else { return Vec::new() };
        let Some(target) = style.targets.get(&c) else { return Vec::new() };
        target
            .spells
            .iter()
            .filter_map(|slot| {
                let rank = build.ranks[SLOTS.iter().position(|s| s == slot)?];
                let base = base_at_rank(cooldowns.slot(slot)?, rank)?;
                Some(format!("{slot} {:.1} s", cooldown_now(base, haste)))
            })
            .collect()
    }

    /// "haste 85 / 220": the running goal's stat, your value now and your target. `None` without
    /// a goal or without fresh stats.
    pub fn goal_line(&self) -> Option<String> {
        self.goal().map(|(_, stat, now, target)| progress(stat, now, target))
    }

    /// While you're dead: with a style started, the style (and goal) and items for it you don't
    /// own yet, topped up from your champion's core build. With none started, "Core build" and the
    /// core items you don't own yet; `None` when there are none left.
    pub fn dead(&self) -> Option<Dead> {
        let build = self.build.filter(|b| b.dead)?;
        let style = self.active();
        let title = match (style, self.goal_line()) {
            (Some(style), Some(goal)) => format!("{} · {goal}", style.name),
            (Some(style), None) => style.name.clone(),
            (None, _) => "Core build".to_string(),
        };
        let data = self.champion.and_then(|c| self.styles.champions.get(&c));
        let for_style = match (style, data) {
            (None, _) => &[],
            (Some(style), data) => match (self.champion.and_then(|c| style.champion_items.get(&c)), data) {
                (Some(own), _) => own.as_slice(),
                (None, Some(d)) if d.damage == Damage::Ad => style.items.ad.as_slice(),
                (None, _) => style.items.ap.as_slice(),
            },
        };
        let core = data.map(|d| d.core_items.as_slice()).unwrap_or(&[]);
        let owned: Vec<i64> = build.items.iter().map(|i| base_item(*i)).collect();
        let mut items: Vec<i64> = Vec::new();
        for id in for_style.iter().chain(core) {
            if items.len() < DEAD_ITEMS
                && !owned.contains(id)
                && !items.contains(id)
                && self.styles.items.contains_key(id)
            {
                items.push(*id);
            }
        }
        if style.is_none() && items.is_empty() {
            return None;
        }
        Some(Dead { title, items })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::sample_pack;
    use crate::styles::sample_styles;
    use std::collections::BTreeMap;

    // sample_pack: Magic Missile 1001 (ap), Blade Waltz 1002 (ad), Upgrade Immolate 1003 (tank,
    // burn), Shield Bash 1004 (tank, shield); Annie (1) is S, B, few games, no data; Wukong (62)
    // is D, A, C, B. sample_styles: "Missile loop" (generic, mage; core 1001, support 1003; goal
    // with Annie's target Q+W 135) and "Waltz Wukong" (Wukong only; core 1002 and 1004).

    fn build(haste: f64) -> Build {
        Build {
            stats: BTreeMap::from([("abilityHaste".to_string(), haste)]),
            ranks: [3, 1, 0, 0],
            dead: false,
            items: vec![],
        }
    }

    fn scene<'a>(
        pack: &'a DataPack,
        styles: &'a StylePack,
        champion: i64,
        picks: &'a [i64],
        build: Option<&'a Build>,
    ) -> Scene<'a> {
        Scene { pack, styles, champion: Some(champion), picks, build }
    }

    #[test]
    fn an_offer_that_starts_a_style_unlocks_it() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let s = scene(&pack, &styles, 1, &[], None);
        assert_eq!(s.note(1001), Some(Note::Unlocks { style: "Missile loop".into() }));
        assert_eq!(s.note(1002), None); // Wukong's style doesn't suit Annie
        let w = scene(&pack, &styles, 62, &[], None);
        assert_eq!(w.note(1002).unwrap().text(), "Unlocks Waltz Wukong");
    }

    #[test]
    fn a_weak_tier_hides_the_unlock_unless_the_style_names_you() {
        let pack = sample_pack();
        let mut styles = sample_styles(1);
        styles.styles[0].core.push(1003);
        styles.styles[0].support.clear();
        let a = scene(&pack, &styles, 1, &[], None);
        assert_eq!(a.note(1003).unwrap().text(), "Unlocks Missile loop", "few games passes the gate");
        styles.styles[0].roles = vec!["fighter".into()]; // now it suits Wukong too
        let w = scene(&pack, &styles, 62, &[], None);
        assert_eq!(w.note(1001), None, "Magic Missile is D for Wukong");
        styles.styles[0].champions = vec![62];
        let w = scene(&pack, &styles, 62, &[], None);
        assert_eq!(w.note(1001).unwrap().text(), "Unlocks Missile loop");
    }

    #[test]
    fn an_offer_in_a_started_style_builds_it() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let s = scene(&pack, &styles, 1, &[1001], None); // no build: no goal numbers
        assert_eq!(s.note(1003).unwrap().text(), "Builds Missile loop (2 of 2)");
        let w = scene(&pack, &styles, 62, &[1002], None);
        assert_eq!(w.note(1004).unwrap().text(), "Builds Waltz Wukong (2 of 2)");
        let mut more = sample_styles(1);
        more.styles[1].support = vec![1003];
        let w = scene(&pack, &more, 62, &[1002, 1004], None);
        assert_eq!(w.note(1003).unwrap().text(), "Builds Waltz Wukong", "past full");
    }

    #[test]
    fn an_offer_that_adds_to_the_running_goal_shows_the_numbers() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(85.0);
        let s = scene(&pack, &styles, 1, &[1001], Some(&b));
        assert_eq!(s.note(1003).unwrap().text(), "+60 haste → 145 / 135");
        // The game doesn't send haste: no numbers, so the chain note shows instead.
        let none = Build { stats: BTreeMap::new(), ..build(0.0) };
        let s = scene(&pack, &styles, 1, &[1001], Some(&none));
        assert_eq!(s.note(1003).unwrap().text(), "Builds Missile loop (2 of 2)");
    }

    #[test]
    fn otherwise_the_tag_match_shows() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        // Upgrade Immolate alone doesn't start the loop (it's support); Shield Bash shares "tank".
        let s = scene(&pack, &styles, 1, &[1003], None);
        assert_eq!(s.note(1004).unwrap().text(), "Fits Upgrade Immolate");
    }

    #[test]
    fn the_active_style_has_the_most_picks_then_the_latest() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let s = scene(&pack, &styles, 62, &[1002, 1001], None);
        assert_eq!(s.active().unwrap().id, "missile-loop", "a tie goes to the latest pick");
        let s = scene(&pack, &styles, 62, &[1002, 1001, 1004], None);
        assert_eq!(s.active().unwrap().id, "waltz-wukong");
        assert!(scene(&pack, &styles, 1, &[1003], None).active().is_none());
    }

    #[test]
    fn under_the_cards_the_style_then_its_goal() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(85.0);
        let s = scene(&pack, &styles, 1, &[1001], Some(&b));
        // Annie Q rank 3 is 4 s and W rank 1 is 14 s; with 85 haste: 2.2 s and 7.6 s.
        assert_eq!(s.under(), vec!["Missile loop: Alternate Q and W.", "haste 85 / 135 · Q 2.2 s, W 7.6 s"]);
        assert_eq!(scene(&pack, &styles, 1, &[1001], None).under(), vec!["Missile loop: Alternate Q and W."]);
        assert!(scene(&pack, &styles, 1, &[], Some(&b)).under().is_empty());
        let w = scene(&pack, &styles, 62, &[1002], Some(&b));
        assert_eq!(w.under(), vec!["Waltz Wukong: Dash in, waltz out."]);
    }

    #[test]
    fn while_dead_the_goal_and_items_you_dont_own() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let mut b = Build { dead: true, ..build(85.0) };
        let s = scene(&pack, &styles, 1, &[1001], Some(&b));
        // Annie is AP: the style's AP items, then her core build; 3118 once.
        assert_eq!(s.dead(), Some(Dead { title: "Missile loop · haste 85 / 135".into(), items: vec![3118] }));
        b.items = vec![773118]; // a mode copy of Malignance counts as owning it
        let s = scene(&pack, &styles, 1, &[1001], Some(&b));
        assert_eq!(s.dead().unwrap().items, Vec::<i64>::new());
        let w = scene(&pack, &styles, 62, &[1002], Some(&b));
        assert_eq!(w.dead(), Some(Dead { title: "Waltz Wukong".into(), items: vec![4629] }));
        let alive = build(85.0);
        assert_eq!(scene(&pack, &styles, 1, &[1001], Some(&alive)).dead(), None);
        let fresh = Build { dead: true, ..build(85.0) };
        assert_eq!(
            scene(&pack, &styles, 1, &[], Some(&fresh)).dead(),
            Some(Dead { title: "Core build".into(), items: vec![3118] }),
            "no style started: the core build"
        );
        assert_eq!(scene(&pack, &styles, 1, &[], Some(&b)).dead(), None, "owning every core item");
        assert_eq!(scene(&pack, &styles, 62, &[], Some(&fresh)).dead(), None, "no core build to show");
        assert_eq!(scene(&pack, &styles, 1, &[], Some(&build(85.0))).dead(), None, "alive");
    }

    #[test]
    fn the_goal_line_is_the_numbers_alone() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(85.0);
        assert_eq!(
            scene(&pack, &styles, 1, &[1001], Some(&b)).goal_line().as_deref(),
            Some("haste 85 / 135")
        );
        assert_eq!(scene(&pack, &styles, 1, &[1001], None).goal_line(), None, "no fresh stats");
        assert_eq!(scene(&pack, &styles, 62, &[1002], Some(&b)).goal_line(), None, "a style without a goal");
    }

    #[test]
    fn stats_read_as_they_show_in_game() {
        let crit = Note::Goal { stat: "crit".into(), add: 0.25, now: 0.6, target: 1.0 };
        assert_eq!(crit.text(), "+25% crit → 85% / 100%");
        let speed = Note::Goal { stat: "attack-speed".into(), add: 0.3, now: 1.85, target: 2.5 };
        assert_eq!(speed.text(), "+0.30 attack speed → 2.15 / 2.50");
        assert_eq!(live_stat("haste"), Some("abilityHaste"));
        assert_eq!(live_stat("mana"), None);
        assert_eq!((base_item(773115), base_item(3115)), (3115, 3115));
    }

    #[test]
    fn while_dead_an_ad_champion_gets_the_ad_list_then_core_items_up_to_three() {
        let pack = sample_pack();
        let mut styles = sample_styles(1);
        for (id, name) in [
            (3161, "Spear of Shojin"),
            (6694, "Serylda's Grudge"),
            (3078, "Trinity Force"),
            (6610, "Sundered Sky"),
            (3071, "Black Cleaver"),
        ] {
            styles.items.insert(id, name.into());
        }
        // Missile loop now names Wukong: AD, and no item override of his own.
        styles.styles[0].champions = vec![62];
        styles.styles[0].items.ad = vec![3161, 6694];
        styles.champions.get_mut(&62).unwrap().core_items = vec![3078, 6610, 3071];
        let mut b = Build { dead: true, ..build(0.0) };
        let w = scene(&pack, &styles, 62, &[1001], Some(&b));
        assert_eq!(
            w.dead().unwrap().items,
            vec![3161, 6694, 3078],
            "style's AD items, then core, three at most"
        );
        b.items = vec![776694]; // a mode copy of Serylda's Grudge
        let w = scene(&pack, &styles, 62, &[1001], Some(&b));
        assert_eq!(w.dead().unwrap().items, vec![3161, 3078, 6610]);
    }

    /// Waltz Wukong as an auto chain: no play line, made from data.
    fn auto_waltz() -> StylePack {
        let mut styles = sample_styles(1);
        styles.styles[1].play = String::new();
        styles.styles[1].source = Source::Auto;
        styles
    }

    #[test]
    fn an_auto_chain_without_a_play_line_lists_what_is_left() {
        let (pack, styles) = (sample_pack(), auto_waltz());
        let w = scene(&pack, &styles, 62, &[1002], None);
        assert_eq!(w.under(), vec!["Waltz Wukong: Shield Bash"]);
        let w = scene(&pack, &styles, 62, &[1002, 1004], None);
        assert_eq!(w.under(), vec!["Waltz Wukong"], "every member picked");
    }

    #[test]
    fn an_auto_chain_with_a_play_line_shows_it() {
        let (pack, mut styles) = (sample_pack(), auto_waltz());
        styles.styles[1].play = "Dash in, waltz out.".into();
        let w = scene(&pack, &styles, 62, &[1002], None);
        assert_eq!(w.under(), vec!["Waltz Wukong: Dash in, waltz out."]);
    }

    #[test]
    fn the_chain_line_leaves_out_your_traps() {
        let (pack, mut styles) = (sample_pack(), auto_waltz());
        styles.styles[1].support = vec![1003];
        styles.traps.insert(62, vec![1004]);
        let w = scene(&pack, &styles, 62, &[1002], None);
        assert_eq!(w.under(), vec!["Waltz Wukong: Upgrade Immolate"], "Shield Bash is a trap for Wukong");
    }

    #[test]
    fn an_auto_chain_does_not_skip_the_tier_gate() {
        let pack = sample_pack();
        let mut styles = auto_waltz();
        styles.styles[1].core = vec![1001, 1002]; // Magic Missile is D for Wukong
        let w = scene(&pack, &styles, 62, &[], None);
        assert_eq!(w.note(1001), None);
        assert_eq!(w.note(1002).unwrap().text(), "Unlocks Waltz Wukong", "Blade Waltz is A");
        styles.styles[1].source = Source::Hand;
        let w = scene(&pack, &styles, 62, &[], None);
        assert_eq!(w.note(1001).unwrap().text(), "Unlocks Waltz Wukong", "a hand entry naming you passes");
    }

    #[test]
    fn a_trap_gets_no_chain_or_unlock_note() {
        let pack = sample_pack();
        let mut styles = sample_styles(1);
        styles.traps.insert(62, vec![1002, 1004]);
        let w = scene(&pack, &styles, 62, &[], None);
        assert_eq!(w.note(1002), None, "no unlock");
        let w = scene(&pack, &styles, 62, &[1003], None);
        assert_eq!(w.note(1004).unwrap().text(), "Fits Upgrade Immolate", "falls through to the tag match");
        let a = scene(&pack, &styles, 1, &[], None);
        assert_eq!(a.note(1001).unwrap().text(), "Unlocks Missile loop", "traps are per champion");
    }

    #[test]
    fn builds_names_the_active_style_when_the_offer_is_in_two() {
        let pack = sample_pack();
        let mut styles = sample_styles(1);
        styles.styles[1].support = vec![1003]; // Upgrade Immolate is in both styles now
        // Wukong holds two of Waltz Wukong and one of Missile loop: Waltz Wukong is his.
        let w = scene(&pack, &styles, 62, &[1002, 1004, 1001], None);
        assert_eq!(w.active().unwrap().id, "waltz-wukong");
        assert_eq!(w.note(1003).unwrap().text(), "Builds Waltz Wukong");
    }

    #[test]
    fn another_champions_auto_chain_stays_out() {
        let pack = sample_pack();
        let styles = auto_waltz();
        // Annie picks Blade Waltz: Wukong's chain is not hers.
        let a = scene(&pack, &styles, 1, &[1002], None);
        assert!(a.active().is_none());
        assert!(a.under().is_empty());
        assert_eq!(a.note(1004), None, "no Builds note on the other member");
        let w = scene(&pack, &styles, 62, &[1002], None);
        assert_eq!(w.note(1004).unwrap().text(), "Builds Waltz Wukong (2 of 2)");
    }

    #[test]
    fn a_trap_blocks_the_builds_note() {
        let pack = sample_pack();
        let mut styles = sample_styles(1);
        let w = scene(&pack, &styles, 62, &[1002], None);
        assert_eq!(w.note(1004).unwrap().text(), "Builds Waltz Wukong (2 of 2)");
        styles.traps.insert(62, vec![1004]);
        let w = scene(&pack, &styles, 62, &[1002], None);
        assert!(!matches!(w.note(1004), Some(Note::Builds { .. })), "{:?}", w.note(1004));
    }
}
