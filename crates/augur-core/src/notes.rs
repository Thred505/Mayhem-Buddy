//! What the play styles and the card reasons add to a pick: one note per card, the lines under the
//! cards, and what shows while you're dead. Pure: the run loop and the overlay only display what this
//! returns.

use crate::builds::FINISHED_GOLD;
use crate::goals::{base_at_rank, cooldown_now};
use crate::pack::{DataPack, Tier};
use crate::reasons::Reasons;
use crate::riot::Build;
use crate::styles::{Damage, Goal, Hold, Kind, SLOTS, Source, Style, StylePack, WEAPON_OF_DESTINY};

/// The title while you're dead with no style started.
pub const CORE_BUILD: &str = "Core build";
/// The most items suggested at once, while fighting and while dead.
pub const ITEMS: usize = 4;
/// Every item Data Dragon 16.23.1 tags "Boots", by base id. They're never suggested.
pub const BOOTS: [i64; 21] = [
    1001, 1111, 2422, 3005, 3006, 3008, 3009, 3010, 3013, 3020, 3047, 3111, 3117, 3158, 3168, 3170, 3171,
    3173, 3174, 3175, 3176,
];

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    /// "+25 haste → 110 / 230": the offer adds to the stat your running goal needs.
    Goal { stat: String, add: f64, now: f64, target: f64 },
    /// "Builds Spellblade (2 of 3)": the offer belongs to a style you've started; `n` counts it.
    Builds { style: String, n: u32, full: u32 },
    /// "Strong with Goliath": the offer and one of your picks are measured strong together on
    /// your champion.
    Pair { line: String },
    /// "Feeds Goliath: size" or "Goliath feeds it: size": one of the two powers the other.
    Feed { line: String },
    /// "Unlocks Archmage loop": taking the offer starts a style that suits your champion.
    Unlocks { style: String },
    /// Why the card is strong (S, A) or weak (D) on your champion.
    Reason { line: String },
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
            Note::Pair { line } | Note::Feed { line } | Note::Reason { line } => line.clone(),
        }
    }
}

/// What shows while you're dead: the style and its goal, and up to `ITEMS` item ids.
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

pub(crate) fn label(stat: &str) -> &str {
    match stat {
        "attack-speed" => "attack speed",
        "ap" => "AP",
        "ad" => "AD",
        s => s,
    }
}

/// Crit is a fraction in the game (0.25) and a percent on screen; attack speed keeps two decimals;
/// everything else is a whole number.
pub(crate) fn amount(stat: &str, x: f64) -> String {
    match stat {
        "crit" => format!("{:.0}%", shown(stat, x) * 100.0),
        "attack-speed" => format!("{:.2}", shown(stat, x)),
        _ => format!("{:.0}", shown(stat, x)),
    }
}

/// `x` rounded the way `amount` writes it, so a ratio of two shown numbers matches the screen.
pub(crate) fn shown(stat: &str, x: f64) -> f64 {
    match stat {
        "crit" | "attack-speed" => (x * 100.0).round() / 100.0,
        _ => x.round(),
    }
}

/// "haste 85 / 135": your value now and your target, in the stat's on-screen form.
fn progress(stat: &str, now: f64, target: f64) -> String {
    format!("{} {} / {}", label(stat), amount(stat, now), amount(stat, target))
}

/// The held ranks, in loop order: "Keep Q at rank 1", "Keep Q and W at rank 1", "Keep Q at rank 4
/// and E at rank 3".
fn keep(spells: &[String], hold: &Hold) -> String {
    let held: Vec<(&str, u32)> =
        spells.iter().filter_map(|s| Some((s.as_str(), *hold.ranks.get(s)?))).collect();
    match held.as_slice() {
        [(a, x), (b, y)] if x == y => format!("Keep {a} and {b} at rank {x}"),
        parts => {
            let parts: Vec<String> = parts.iter().map(|(s, r)| format!("{s} at rank {r}")).collect();
            format!("Keep {}", parts.join(" and "))
        }
    }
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
    /// The card reasons: pairs, feeds and the line for each card that stands out.
    pub reasons: &'a Reasons,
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
            .filter(|s| (s.source == Source::Hand && s.kind != Kind::Champion) || self.suits(s))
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
        s.suits(c, roles)
    }

    /// The running goal: its style, stat, your value now and your champion's target (the held one
    /// when its hold shows).
    pub(crate) fn goal(&self) -> Option<(&Style, &str, f64, f64)> {
        let style = self.active()?;
        let c = self.champion?;
        let goal = style.goal.as_ref()?;
        let stat = goal_stat(goal);
        let target = match goal {
            Goal::SpellLoop { .. } => style.targets.get(&c)?.shown_value(),
            Goal::Stat { target, .. } => style.targets.get(&c).map_or(*target, |t| t.value),
        };
        let now = *self.build?.stats.get(live_stat(stat)?)?;
        Some((style, stat, now, target))
    }

    /// The offer is a trap on your champion: no style note offers it.
    fn is_trap(&self, offer: i64) -> bool {
        self.champion.and_then(|c| self.styles.traps.get(&c)).is_some_and(|t| t.contains(&offer))
    }

    /// One note for an offered augment, the first that applies: goal progress, a chain you've
    /// started, a strong pair with a pick, a pick it feeds or that feeds it, a style it unlocks,
    /// then why it's strong (S, A) or weak (D) on your champion; Weapon of Destiny's line, the item
    /// to finish first, shows at any tier. A trap on your champion gets no chain, pair, feed, unlock
    /// or strong line (a D card keeps its weak line, Weapon of Destiny its line), and a D card no
    /// pair or feed, so a note never argues with the letter.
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
        let tier = self.champion.map_or(Tier::NoData, |c| self.pack.tier(c, offer));
        if !trap
            && tier != Tier::D
            && let Some(note) = self.link(offer)
        {
            return Some(note);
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
        let c = self.champion?;
        let line = match tier {
            // It names the item to finish first, which is worth knowing whatever the letter says.
            _ if offer == WEAPON_OF_DESTINY => {
                self.reasons.strong(c, offer).or_else(|| self.reasons.weak(c, offer))
            }
            Tier::S | Tier::A if !trap => self.reasons.strong(c, offer),
            Tier::D => self.reasons.weak(c, offer),
            _ => None,
        }?;
        Some(Note::Reason { line: line.to_string() })
    }

    /// A measured strong pair with one of your picks, else a pick the offer feeds or that feeds
    /// it; the most recent pick first in each. The offer itself never counts as a pick.
    fn link(&self, offer: i64) -> Option<Note> {
        let recent = || self.picks.iter().rev().copied().filter(move |p| *p != offer);
        let pair = self.champion.and_then(|c| recent().find_map(|p| self.reasons.pair(c, offer, p)));
        if let Some(line) = pair {
            return Some(Note::Pair { line: line.to_string() });
        }
        recent().find_map(|p| self.reasons.feed(offer, p)).map(|line| Note::Feed { line: line.to_string() })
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
            let left = self.left(style);
            if left.is_empty() { style.name.clone() } else { format!("{}: {}", style.name, left.join(", ")) }
        } else {
            format!("{}: {}", style.name, style.play)
        };
        let mut lines = vec![first];
        if let Some((_, stat, now, target)) = self.goal() {
            let mut line = self.goal_text(style, stat, now, target);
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

    /// The names of `style`'s members you haven't picked yet, in list order, traps on your
    /// champion left out.
    pub(crate) fn left(&self, style: &Style) -> Vec<String> {
        style
            .core
            .iter()
            .chain(&style.support)
            .filter(|id| !self.picks.contains(id) && !self.is_trap(**id))
            .filter_map(|id| self.pack.augment(*id).map(|a| a.name.clone()))
            .collect()
    }

    /// "Keep Q at rank 1": the ranks to hold, when `style`'s hold shows for your champion.
    pub(crate) fn hold_line(&self, style: &Style) -> Option<String> {
        let t = style.targets.get(&self.champion?)?;
        Some(keep(&t.spells, t.shown_hold()?))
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
    /// a goal or without fresh stats. With a hold that shows, the hold leads and the max-rank
    /// target follows: "Keep Q at rank 1 · haste 85 / 255 (510 maxed)".
    pub fn goal_line(&self) -> Option<String> {
        self.goal().map(|(style, stat, now, target)| self.goal_text(style, stat, now, target))
    }

    fn goal_text(&self, style: &Style, stat: &str, now: f64, target: f64) -> String {
        let line = progress(stat, now, target);
        let held = self.champion.and_then(|c| style.targets.get(&c)).and_then(|t| Some((t, t.shown_hold()?)));
        match held {
            Some((t, hold)) => {
                format!("{} · {line} ({} maxed)", keep(&t.spells, hold), amount(stat, t.value))
            }
            None => line,
        }
    }

    /// The champion's `wod[0]`, while Weapon of Destiny is in your picks and you own no finished item
    /// yet (`builds::FINISHED_GOLD` or more by `styles.item_gold`), and the list has its name.
    pub fn destiny(&self) -> Option<i64> {
        if !self.picks.contains(&WEAPON_OF_DESTINY) {
            return None;
        }
        // The first finished item you buy is the one that grows: once you own one, it's done its
        // work. Without a fresh answer you own nothing yet, as in `items_left`.
        let finished =
            |id: &i64| self.styles.item_gold.get(&base_item(*id)).is_some_and(|g| *g >= FINISHED_GOLD);
        if self.build.is_some_and(|b| b.items.iter().any(finished)) {
            return None;
        }
        let id = *self.champion.and_then(|c| self.styles.champions.get(&c))?.wod.first()?;
        self.styles.items.contains_key(&id).then_some(id)
    }

    /// Up to `ITEMS` items you don't own yet, in order: the Weapon of Destiny item while it shows
    /// (`destiny`), the active style's own items (your champion's, else its AP or AD list by your
    /// champion's damage), then your champion's core build. Boots, repeats and items the list has no
    /// name for are left out; without a build you own nothing yet.
    pub fn items_left(&self) -> Vec<i64> {
        let data = self.champion.and_then(|c| self.styles.champions.get(&c));
        let for_style = match self.active() {
            None => &[][..],
            Some(style) => match (self.champion.and_then(|c| style.champion_items.get(&c)), data) {
                (Some(own), _) => own.as_slice(),
                (None, Some(d)) if d.damage == Damage::Ad => style.items.ad.as_slice(),
                (None, _) => style.items.ap.as_slice(),
            },
        };
        let core = data.map(|d| d.core_items.as_slice()).unwrap_or(&[]);
        let owned: Vec<i64> =
            self.build.map(|b| b.items.iter().map(|i| base_item(*i)).collect()).unwrap_or_default();
        let mut items: Vec<i64> = Vec::new();
        // The Weapon of Destiny item first; when the usual list has it too, it isn't repeated.
        for id in self.destiny().iter().chain(for_style).chain(core) {
            if items.len() < ITEMS
                && !owned.contains(id)
                && !items.contains(id)
                && !BOOTS.contains(&base_item(*id))
                && self.styles.items.contains_key(id)
            {
                items.push(*id);
            }
        }
        items
    }

    /// While you're dead: with a style started, the style (and goal) and `items_left`. With none
    /// started, "Core build" and `items_left`; `None` when there are none left.
    pub fn dead(&self) -> Option<Dead> {
        self.build.filter(|b| b.dead)?;
        let style = self.active();
        let title = match (style, self.goal_line()) {
            (Some(style), Some(goal)) => format!("{} · {goal}", style.name),
            (Some(style), None) => style.name.clone(),
            (None, _) => CORE_BUILD.to_string(),
        };
        let items = self.items_left();
        if style.is_none() && items.is_empty() {
            return None;
        }
        Some(Dead { title, items })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn amount_writes_the_value_shown_rounds_at_a_tie() {
        assert_eq!(super::amount("haste", 134.5), "135");
        assert_eq!(super::amount("crit", 0.125), "13%");
        assert_eq!(super::amount("attack-speed", 1.125), "1.13");
    }

    use super::*;
    use crate::pack::{Augment, Rarity, sample_pack};
    use crate::reasons::{Reasons, sample_reasons};
    use crate::styles::sample_styles;
    use std::collections::BTreeMap;
    use std::sync::LazyLock;

    static NO_REASONS: LazyLock<Reasons> = LazyLock::new(Reasons::default);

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
        Scene { pack, styles, champion: Some(champion), picks, build, reasons: &NO_REASONS }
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
    fn a_shared_tag_alone_makes_no_note() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        // Shield Bash shares "tank" with Upgrade Immolate: that used to read "Fits Upgrade Immolate".
        let s = scene(&pack, &styles, 1, &[1003], None);
        assert_eq!(s.note(1004), None);
    }

    #[test]
    fn a_pick_measured_strong_with_the_offer_says_so() {
        let (pack, styles, reasons) = (sample_pack(), sample_styles(1), sample_reasons(1));
        // Wukong holds Blade Waltz; Upgrade Immolate (C for him) is measured strong with it.
        let w = Scene { reasons: &reasons, ..scene(&pack, &styles, 62, &[1002], None) };
        assert_eq!(w.note(1003), Some(Note::Pair { line: "Strong with Blade Waltz".into() }));
        let a = Scene { reasons: &reasons, ..scene(&pack, &styles, 1, &[1002], None) };
        assert_eq!(
            a.note(1003).unwrap().text(),
            "Feeds Blade Waltz: dashes",
            "pairs are per champion; Annie gets the feed"
        );
    }

    #[test]
    fn the_pair_beats_the_feed_then_the_latest_pick_wins() {
        let (pack, styles, reasons) = (sample_pack(), sample_styles(1), sample_reasons(1));
        // Shield Bash, picked later, feeds Upgrade Immolate; the pair with Blade Waltz still wins.
        let w = Scene { reasons: &reasons, ..scene(&pack, &styles, 62, &[1002, 1004], None) };
        assert_eq!(w.note(1003).unwrap().text(), "Strong with Blade Waltz");
        // Annie has no pairs: of her two feeds, the latest pick's.
        let a = Scene { reasons: &reasons, ..scene(&pack, &styles, 1, &[1002, 1004], None) };
        assert_eq!(a.note(1003), Some(Note::Feed { line: "Shield Bash feeds it: shields".into() }));
        let a = Scene { reasons: &reasons, ..scene(&pack, &styles, 1, &[1004, 1002], None) };
        assert_eq!(a.note(1003).unwrap().text(), "Feeds Blade Waltz: dashes");
    }

    #[test]
    fn a_d_card_or_a_trap_gets_no_pair_or_feed() {
        let (pack, reasons) = (sample_pack(), sample_reasons(1));
        let mut styles = sample_styles(1);
        // Magic Missile is D for Wukong and measured strong with Blade Waltz: its weak line shows.
        let w = Scene { reasons: &reasons, ..scene(&pack, &styles, 62, &[1002], None) };
        assert_eq!(w.note(1001), Some(Note::Reason { line: "AP augment, you're AD".into() }));
        styles.traps.insert(62, vec![1003]);
        let w = Scene { reasons: &reasons, ..scene(&pack, &styles, 62, &[1002], None) };
        assert_eq!(w.note(1003), None, "a trap: no pair, no feed, and a C card has no line");
    }

    #[test]
    fn the_champion_line_comes_last_and_only_on_s_a_and_d() {
        let (pack, styles, reasons) = (sample_pack(), sample_styles(1), sample_reasons(1));
        let a = Scene { reasons: &reasons, ..scene(&pack, &styles, 1, &[], None) };
        assert_eq!(a.note(1001).unwrap().text(), "Unlocks Missile loop", "Unlocks beats the line");
        let mut none = sample_styles(1);
        none.styles.clear();
        let a = Scene { reasons: &reasons, ..scene(&pack, &none, 1, &[], None) };
        assert_eq!(a.note(1001), Some(Note::Reason { line: "Missiles for your spells".into() }));
        assert_eq!(a.note(1002), None, "Blade Waltz is B for Annie: its line never shows");
        // A line kept as the other kind doesn't show: Wukong's Blade Waltz (A) with only a weak line.
        let mut swapped = sample_reasons(1);
        let line = swapped.strong.get_mut(&62).unwrap().remove(&1002).unwrap();
        swapped.weak.get_mut(&62).unwrap().insert(1002, line);
        let w = Scene { reasons: &swapped, ..scene(&pack, &none, 62, &[], None) };
        assert_eq!(w.note(1002), None);
    }

    #[test]
    fn a_trap_gets_no_champion_line_even_on_an_a_card() {
        let (pack, mut styles, reasons) = (sample_pack(), sample_styles(1), sample_reasons(1));
        styles.styles.clear();
        let w = Scene { reasons: &reasons, ..scene(&pack, &styles, 62, &[], None) };
        assert_eq!(w.note(1002), Some(Note::Reason { line: "Untargetable dashes for a diver".into() }));
        styles.traps.insert(62, vec![1002]);
        let w = Scene { reasons: &reasons, ..scene(&pack, &styles, 62, &[], None) };
        assert_eq!(w.note(1002), None, "an A card that is a trap for Wukong has no strong line");
        styles.traps.insert(62, vec![1001]);
        styles.traps.insert(1, vec![1002]);
        let w = Scene { reasons: &reasons, ..scene(&pack, &styles, 62, &[], None) };
        assert!(w.note(1002).is_some(), "a trap for another champion doesn't count");
    }

    #[test]
    fn in_the_shipped_data_a_trap_on_an_s_or_a_card_has_no_champion_line() {
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let reasons = Reasons::from_json(include_str!("../../../data/reasons.json")).unwrap();
        let azir = pack.champion_by_name("Azir").unwrap().id;
        let minionmancer = pack.augment_by_name("Minionmancer").unwrap().id;
        assert!(matches!(pack.tier(azir, minionmancer), Tier::S | Tier::A), "S or A for Azir");
        assert!(styles.traps[&azir].contains(&minionmancer), "a trap for Azir");
        assert!(reasons.strong(azir, minionmancer).is_some(), "the data still holds a strong line for it");
        let scene = Scene {
            pack: &pack,
            styles: &styles,
            champion: Some(azir),
            picks: &[],
            build: None,
            reasons: &reasons,
        };
        assert_eq!(scene.note(minionmancer), None);
    }

    #[test]
    fn notes_keep_their_order() {
        let (pack, styles, reasons) = (sample_pack(), sample_styles(1), sample_reasons(1));
        // A chain beats a pair: Shield Bash builds Waltz Wukong, though it's paired with Blade Waltz here.
        let mut paired = sample_reasons(1);
        paired.pairs.get_mut(&62).unwrap().insert(1004, vec![[1002, 4]]);
        let w = Scene { reasons: &paired, ..scene(&pack, &styles, 62, &[1002], None) };
        assert_eq!(w.note(1004).unwrap().text(), "Builds Waltz Wukong (2 of 2)");
        // A pair beats Unlocks: Blade Waltz would unlock Waltz Wukong, but it's paired with Upgrade Immolate.
        let w = Scene { reasons: &reasons, ..scene(&pack, &styles, 62, &[1003], None) };
        assert_eq!(w.note(1002).unwrap().text(), "Strong with Upgrade Immolate");
        let w = scene(&pack, &styles, 62, &[1003], None);
        assert_eq!(w.note(1002).unwrap().text(), "Unlocks Waltz Wukong", "without reasons");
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

    /// sample_styles with held ranks on Annie's loop (Q + W, 135 at max ranks).
    fn held(ranks: &[(&str, u32)], value: f64) -> StylePack {
        let mut styles = sample_styles(1);
        let ranks = ranks.iter().map(|(s, r)| (s.to_string(), *r)).collect();
        styles.styles[0].targets.get_mut(&1).unwrap().hold = Some(Hold { ranks, value });
        styles
    }

    #[test]
    fn a_hold_that_saves_50_leads_the_goal_line() {
        let (pack, styles) = (sample_pack(), held(&[("W", 1)], 75.0));
        let b = build(85.0);
        let s = scene(&pack, &styles, 1, &[1001], Some(&b));
        assert_eq!(
            s.under(),
            vec![
                "Missile loop: Alternate Q and W.",
                "Keep W at rank 1 · haste 85 / 75 (135 maxed) · Q 2.2 s, W 7.6 s"
            ]
        );
        assert_eq!(s.goal_line().as_deref(), Some("Keep W at rank 1 · haste 85 / 75 (135 maxed)"));
        assert_eq!(
            s.note(1003).unwrap().text(),
            "+60 haste → 145 / 75",
            "offers count toward the held target"
        );
        let dead = Build { dead: true, ..build(85.0) };
        let s = scene(&pack, &styles, 1, &[1001], Some(&dead));
        assert_eq!(s.dead().unwrap().title, "Missile loop · Keep W at rank 1 · haste 85 / 75 (135 maxed)");
    }

    #[test]
    fn the_hold_line_stays_the_same_at_any_rank() {
        // Annie's Q is at rank 3 already: the line still says rank 1, and her cooldowns are today's.
        let (pack, styles) = (sample_pack(), held(&[("Q", 1)], 75.0));
        let b = build(85.0);
        let s = scene(&pack, &styles, 1, &[1001], Some(&b));
        assert_eq!(s.under()[1], "Keep Q at rank 1 · haste 85 / 75 (135 maxed) · Q 2.2 s, W 7.6 s");
    }

    #[test]
    fn a_hold_that_saves_less_than_50_stays_quiet() {
        let pack = sample_pack();
        let b = build(85.0);
        let styles = held(&[("W", 1)], 90.0);
        let s = scene(&pack, &styles, 1, &[1001], Some(&b));
        assert_eq!(s.under()[1], "haste 85 / 135 · Q 2.2 s, W 7.6 s");
        assert_eq!(s.note(1003).unwrap().text(), "+60 haste → 145 / 135");
        let styles = held(&[("W", 1)], 85.0);
        let s = scene(&pack, &styles, 1, &[1001], Some(&b));
        assert_eq!(
            s.goal_line().as_deref(),
            Some("Keep W at rank 1 · haste 85 / 85 (135 maxed)"),
            "exactly 50"
        );
    }

    #[test]
    fn two_held_spells_read_in_loop_order() {
        let pack = sample_pack();
        let b = build(85.0);
        let line = |styles: &StylePack| scene(&pack, styles, 1, &[1001], Some(&b)).goal_line().unwrap();
        assert_eq!(
            line(&held(&[("Q", 1), ("W", 1)], 60.0)),
            "Keep Q and W at rank 1 · haste 85 / 60 (135 maxed)"
        );
        assert_eq!(
            line(&held(&[("W", 1), ("Q", 4)], 60.0)),
            "Keep Q at rank 4 and W at rank 1 · haste 85 / 60 (135 maxed)"
        );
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
        assert_eq!(Note::Feed { line: "Feeds Goliath: size".into() }.text(), "Feeds Goliath: size");
    }

    #[test]
    fn while_dead_an_ad_champion_gets_the_ad_list_then_core_items_up_to_four() {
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
            vec![3161, 6694, 3078, 6610],
            "style's AD items, then core, four at most"
        );
        b.items = vec![776694]; // a mode copy of Serylda's Grudge
        let w = scene(&pack, &styles, 62, &[1001], Some(&b));
        assert_eq!(w.dead().unwrap().items, vec![3161, 3078, 6610, 3071]);
        assert_eq!(w.items_left(), w.dead().unwrap().items, "the same list while fighting");
        let unknown = scene(&pack, &styles, 62, &[1001], None);
        assert_eq!(unknown.items_left(), vec![3161, 6694, 3078, 6610], "no build: nothing owned yet");
    }

    #[test]
    fn boots_are_never_suggested() {
        let pack = sample_pack();
        let mut styles = sample_styles(1);
        styles.items.insert(3158, "Ionian Boots of Lucidity".into());
        styles.styles[0].items.ap = vec![3158, 3118];
        styles.champions.get_mut(&1).unwrap().core_items = vec![3020, 3118];
        styles.items.insert(3020, "Sorcerer's Shoes".into());
        let s = scene(&pack, &styles, 1, &[1001], None);
        assert_eq!(s.items_left(), vec![3118]);
    }

    #[test]
    fn the_built_in_play_styles_list_no_boots() {
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let lists = styles
            .styles
            .iter()
            .flat_map(|s| s.items.ap.iter().chain(&s.items.ad).chain(s.champion_items.values().flatten()));
        let core = styles.champions.values().flat_map(|c| &c.core_items);
        let builds = styles.champions.values().flat_map(|c| &c.builds).flat_map(|b| &b.items);
        let boots: Vec<&i64> =
            lists.chain(core).chain(builds).filter(|id| BOOTS.contains(&base_item(**id))).collect();
        assert!(boots.is_empty(), "{boots:?}");
        // A start may buy boots, so boots are named only when some build starts with them.
        let started: Vec<i64> = styles
            .champions
            .values()
            .flat_map(|c| &c.builds)
            .flat_map(|b| b.starters.iter().map(|id| base_item(*id)))
            .collect();
        let named: Vec<&i64> =
            BOOTS.iter().filter(|id| styles.items.contains_key(*id) && !started.contains(*id)).collect();
        assert!(named.is_empty(), "boots named but in no start: {named:?}");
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
        assert_eq!(w.note(1004), None, "no unlock, and the tag match is gone");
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

    /// sample_styles with Annie's core build Malignance, Zhonya's, Cosmic Drive and Void Staff, her
    /// Weapon of Destiny items Rabadon's then Malignance, and their gold. Spirit Visage is finished
    /// but in none of her lists, as `item_gold` holds every finished item; Blasting Wand and Needlessly
    /// Large Rod are components.
    fn destined() -> StylePack {
        let mut styles = sample_styles(1);
        for (id, name, gold) in [
            (3089, "Rabadon's Deathcap", 3500),
            (3157, "Zhonya's Hourglass", 3250),
            (3135, "Void Staff", 3000),
            (4629, "Cosmic Drive", 2900),
            (3118, "Malignance", 2700),
        ] {
            styles.items.insert(id, name.into());
            styles.item_gold.insert(id, gold);
        }
        styles.item_gold.extend([(3065, 2700), (1026, 850), (1058, 1250)]);
        let annie = styles.champions.get_mut(&1).unwrap();
        (annie.core_items, annie.wod) = (vec![3118, 3157, 4629, 3135], vec![3089, 3118]);
        styles
    }

    /// Alive, owning `items`.
    fn owning(items: &[i64]) -> Build {
        Build { items: items.to_vec(), ..build(0.0) }
    }

    const WOD: [i64; 1] = [WEAPON_OF_DESTINY];

    #[test]
    fn with_weapon_of_destiny_its_item_comes_first_until_you_own_a_finished_item() {
        let (pack, styles) = (sample_pack(), destined());
        let none = owning(&[]);
        let annie = scene(&pack, &styles, 1, &WOD, Some(&none));
        assert_eq!(annie.destiny(), Some(3089));
        assert_eq!(annie.items_left(), vec![3089, 3118, 3157, 4629], "Rabadon's first, still four");
        let wand = owning(&[1026]);
        let annie = scene(&pack, &styles, 1, &WOD, Some(&wand));
        assert_eq!(annie.items_left(), vec![3089, 3118, 3157, 4629], "a Blasting Wand is only a component");
        let parts = owning(&[1026, 1058]);
        let annie = scene(&pack, &styles, 1, &WOD, Some(&parts));
        assert_eq!(annie.destiny(), Some(3089), "two components are still no finished item");
        let zhonyas = owning(&[3157]);
        let annie = scene(&pack, &styles, 1, &WOD, Some(&zhonyas));
        assert_eq!(annie.destiny(), None, "Zhonya's came first, so it's the one that grows");
        assert_eq!(annie.items_left(), vec![3118, 4629, 3135]);
        let visage = owning(&[3065]);
        assert_eq!(
            scene(&pack, &styles, 1, &WOD, Some(&visage)).destiny(),
            None,
            "in no build, still finished"
        );
        let copy = owning(&[773089]);
        assert_eq!(scene(&pack, &styles, 1, &WOD, Some(&copy)).destiny(), None, "a mode copy of Rabadon's");
        let unknown = scene(&pack, &styles, 1, &WOD, None);
        assert_eq!(unknown.destiny(), Some(3089), "no fresh answer: you own nothing yet");
    }

    #[test]
    fn without_the_pick_or_a_named_item_of_its_own_the_list_is_the_usual_one() {
        let (pack, mut styles) = (sample_pack(), destined());
        let none = owning(&[]);
        let usual = vec![3118, 3157, 4629, 3135];
        let annie = scene(&pack, &styles, 1, &[], Some(&none));
        assert_eq!((annie.destiny(), annie.items_left()), (None, usual.clone()), "not picked");
        let picks = [1002, WEAPON_OF_DESTINY];
        let wukong = scene(&pack, &styles, 62, &picks, Some(&none));
        assert_eq!((wukong.destiny(), wukong.items_left()), (None, vec![4629]), "Wukong has no items for it");
        styles.champions.get_mut(&1).unwrap().wod = vec![9999, 3089];
        let unnamed = scene(&pack, &styles, 1, &WOD, Some(&none));
        assert_eq!((unnamed.destiny(), unnamed.items_left()), (None, usual), "the first has no name");
    }

    #[test]
    fn a_destiny_item_already_listed_moves_to_the_front_once_also_while_dead() {
        let (pack, mut styles) = (sample_pack(), destined());
        styles.champions.get_mut(&1).unwrap().wod = vec![4629];
        let none = owning(&[]);
        let annie = scene(&pack, &styles, 1, &WOD, Some(&none));
        assert_eq!(annie.items_left(), vec![4629, 3118, 3157, 3135], "Cosmic Drive from third to first");
        let dead = Build { dead: true, ..owning(&[]) };
        let annie = scene(&pack, &styles, 1, &WOD, Some(&dead));
        let items = vec![4629, 3118, 3157, 3135];
        assert_eq!(annie.dead(), Some(Dead { title: "Core build".into(), items: items.clone() }));
        let picks = [1001, WEAPON_OF_DESTINY];
        let missile = scene(&pack, &styles, 1, &picks, Some(&dead)).dead().unwrap();
        assert_eq!(missile.items, items, "the style's Malignance after it");
        assert_eq!(missile.title, scene(&pack, &styles, 1, &[1001], Some(&dead)).dead().unwrap().title);
    }

    #[test]
    fn on_the_shipped_list_destiny_leads_until_the_first_core_item_and_moves_nothing_else() {
        let (shipped, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = sample_pack();
        let mut without = shipped.clone();
        without.champions.values_mut().for_each(|d| d.wod.clear());
        let mut with = without.clone();
        let finished: Vec<i64> = (shipped.item_gold.iter())
            .filter(|(id, gold)| **gold >= FINISHED_GOLD && shipped.items.contains_key(*id))
            .map(|(id, _)| *id)
            .collect();
        let (mut steps, mut first) = (0, 0);
        for (champion, data) in &shipped.champions {
            let core = &data.core_items;
            // Each core item as the destiny item, and one finished item outside the core.
            let outside = finished.iter().copied().find(|id| !core.contains(id));
            let destinies: Vec<i64> = core.iter().copied().chain(outside).collect();
            // Picked alone, and after the first augment of a style that suits the champion.
            let suits = |s: &&Style| scene(&pack, &without, *champion, &[], None).suits(s);
            let style = without.styles.iter().filter(suits).find(|s| s.core[0] != WEAPON_OF_DESTINY);
            let picks: Vec<Vec<i64>> = std::iter::once(vec![WEAPON_OF_DESTINY])
                .chain(style.map(|s| vec![s.core[0], WEAPON_OF_DESTINY]))
                .collect();
            // From nothing, and from each component of the first core item; then the core bought in order.
            let parts =
                shipped.parts.iter().filter(|(_, into)| core.first().is_some_and(|f| into.contains(f)));
            let starts: Vec<Option<i64>> =
                std::iter::once(None).chain(parts.map(|(p, _)| Some(*p))).collect();
            for (picks, start) in picks.iter().flat_map(|p| starts.iter().map(move |s| (p, s))) {
                for n in 0..=core.len() {
                    let owned: Vec<i64> = start.iter().chain(&core[..n]).copied().collect();
                    let b = Build { dead: true, items: owned.clone(), ..build(0.0) };
                    let off = scene(&pack, &without, *champion, picks, Some(&b));
                    let (usual, title) = (off.items_left(), off.dead().map(|d| d.title));
                    for destiny in &destinies {
                        with.champions.get_mut(champion).unwrap().wod = vec![*destiny];
                        let on = scene(&pack, &with, *champion, picks, Some(&b));
                        steps += 1;
                        let at =
                            || format!("champion {champion}, destiny {destiny}, {picks:?}, owning {owned:?}");
                        // Every core item on the list is finished, and no component is.
                        assert_eq!(on.destiny(), (n == 0).then_some(*destiny), "{}", at());
                        if n > 0 {
                            continue; // only `destiny` reads `wod`, so nothing else can differ
                        }
                        first += 1;
                        let rest = usual.iter().copied().filter(|i| i != destiny);
                        let expect: Vec<i64> = std::iter::once(*destiny).chain(rest).take(ITEMS).collect();
                        assert_eq!(on.items_left(), expect, "{}", at());
                        assert_eq!(on.dead().map(|d| d.title), title, "{}", at());
                    }
                }
            }
        }
        assert!(steps > 8_000 && first > 2_000, "{steps} steps, {first} with the destiny item first");
    }

    /// sample_pack with Weapon of Destiny as a fifth augment, at `tier` for Annie and C for Wukong,
    /// and the reasons with its line for her ("First item: Stormsurge"): a strong line, or a weak one
    /// on a D card. A copy: the shared `sample_pack` stays as it is.
    fn wod_card(tier: char) -> (DataPack, Reasons) {
        let mut pack = sample_pack();
        let name = "Weapon of Destiny".into();
        pack.augments.push(Augment { id: WEAPON_OF_DESTINY, name, rarity: Rarity::Prismatic, tags: vec![] });
        for (champion, letter, rate) in [(1, tier, 5300), (62, 'C', 4800)] {
            pack.tiers.get_mut(&champion).unwrap().push(letter);
            pack.rates.get_mut(&champion).unwrap().push(rate);
        }
        let mut reasons = sample_reasons(1);
        reasons.strings.push("First item: Stormsurge".into());
        let line = reasons.strings.len() as u32 - 1;
        let lines = if tier == 'D' { &mut reasons.weak } else { &mut reasons.strong };
        lines.entry(1).or_default().insert(WEAPON_OF_DESTINY, line);
        (pack, reasons)
    }

    #[test]
    fn weapon_of_destiny_names_its_first_item_at_any_tier_traps_included() {
        let mut styles = sample_styles(1);
        styles.styles.clear();
        let first = Some(Note::Reason { line: "First item: Stormsurge".into() });
        for tier in ['S', 'A', 'B', 'C', 'D', '?', '-'] {
            let (pack, reasons) = wod_card(tier);
            assert_eq!(pack.tier(1, WEAPON_OF_DESTINY), Tier::from_char(tier));
            let a = Scene { reasons: &reasons, ..scene(&pack, &styles, 1, &[], None) };
            assert_eq!(a.note(WEAPON_OF_DESTINY), first, "tier {tier}");
            assert_eq!(a.note(1002), None, "Blade Waltz is still B for Annie: its line never shows");
        }
        styles.traps.insert(1, vec![WEAPON_OF_DESTINY]);
        for tier in ['A', 'B'] {
            let (pack, reasons) = wod_card(tier);
            let a = Scene { reasons: &reasons, ..scene(&pack, &styles, 1, &[], None) };
            assert_eq!(a.note(WEAPON_OF_DESTINY), first, "a trap at {tier} keeps it");
        }
        let (pack, _) = wod_card('B');
        assert_eq!(scene(&pack, &styles, 1, &[], None).note(WEAPON_OF_DESTINY), None, "no line, no note");
    }

    #[test]
    fn the_notes_that_beat_a_strong_line_still_beat_weapon_of_destinys() {
        let (pack, mut reasons) = wod_card('B');
        let mut styles = sample_styles(1);
        styles.styles[0].core.push(WEAPON_OF_DESTINY);
        let a = Scene { reasons: &reasons, ..scene(&pack, &styles, 1, &[], None) };
        assert_eq!(a.note(WEAPON_OF_DESTINY).unwrap().text(), "Unlocks Missile loop");
        let a = Scene { reasons: &reasons, ..scene(&pack, &styles, 1, &[1001], None) };
        assert_eq!(a.note(WEAPON_OF_DESTINY).unwrap().text(), "Builds Missile loop (2 of 2)");
        styles.grants.insert(WEAPON_OF_DESTINY, BTreeMap::from([("haste".to_string(), 20.0)]));
        let b = build(85.0);
        let a = Scene { reasons: &reasons, ..scene(&pack, &styles, 1, &[1001], Some(&b)) };
        assert_eq!(a.note(WEAPON_OF_DESTINY).unwrap().text(), "+20 haste → 105 / 135");
        reasons.pairs.entry(1).or_default().insert(WEAPON_OF_DESTINY, vec![[1002, 4]]);
        let plain = sample_styles(1);
        let a = Scene { reasons: &reasons, ..scene(&pack, &plain, 1, &[1002], None) };
        assert_eq!(a.note(WEAPON_OF_DESTINY).unwrap().text(), "Strong with Blade Waltz");
    }
}
