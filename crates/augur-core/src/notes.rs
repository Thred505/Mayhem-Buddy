//! What the play styles and the card reasons add to a pick: one note per card, the lines above the
//! cards, and what shows while you're dead. Pure: the run loop and the overlay only display what this
//! returns.

use crate::builds::{self, PathRow, RowItem};
/// The boots list and base ids live with the builds; the app, the game reader, the combo tracker
/// and the data tool read them here.
pub use crate::builds::{BOOTS, base_item};
use crate::combo::{ChainCount, Combo};
use crate::geometry::PickAt;
use crate::goals::{
    ARCHMAGE, LOOP_FALLBACK, LOOP_FALLBACK_PURIST, LOOP_TIP, PURIST_CASTER, base_at_rank, cooldown_now,
};
use crate::overlay::{Item, PickBlock, PickWhy};
use crate::pack::{DataPack, Tier};
use crate::reasons::Reasons;
use crate::riot::Build;
use crate::styles::{
    ChampionData, Damage, Family, Goal, Hold, ItemPath, Kind, MAX_DESTINY, SLOTS, Source, Style, StylePack,
    Target, WEAPON_OF_DESTINY,
};
use std::collections::BTreeSet;

/// The title with no style started when there's no one build family to name (`Scene::title_for`).
pub const CORE_BUILD: &str = "Core build";
/// The most items suggested at once, while fighting and while dead.
pub const ITEMS: usize = 4;
/// The mark before a unique style's note ("✦ Unlocks Kamikaze"). The overlay draws it as a shape
/// and lays the rest of the note out after it.
pub const STAR: &str = "✦ ";

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    /// "+25 haste → 110 / 230": the offer adds to the stat your running goal needs.
    Goal { stat: String, add: f64, now: f64, target: f64 },
    /// "Builds Spellblade (2 of 3)": the offer belongs to a style you've started; `n` counts it.
    /// `star` for a unique style (`Style::fun`), whose note starts with `STAR`.
    Builds { style: String, n: u32, full: u32, star: bool },
    /// "Strong with Goliath": the offer and one of your picks are measured strong together on
    /// your champion.
    Pair { line: String },
    /// "Feeds Goliath: size" or "Goliath feeds it: size": one of the two powers the other.
    Feed { line: String },
    /// "Unlocks Archmage loop · haste 220": taking the offer starts a style that suits your
    /// champion. `star` for a unique style, as in `Builds`. `target`, the goal's stat and your
    /// target, for an Archmage loop (`Scene::offer_target`).
    Unlocks { style: String, star: bool, target: Option<(String, f64)> },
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
            Note::Builds { style, n, full, star } if n <= full => {
                format!("{}Builds {style} ({n} of {full})", mark(*star))
            }
            Note::Builds { style, star, .. } => format!("{}Builds {style}", mark(*star)),
            Note::Unlocks { style, star, target } => {
                let target = target
                    .as_ref()
                    .map_or(String::new(), |(stat, t)| format!(" · {} {}", label(stat), amount(stat, *t)));
                format!("{}Unlocks {style}{target}", mark(*star))
            }
            Note::Pair { line } | Note::Feed { line } | Note::Reason { line } => line.clone(),
        }
    }

    /// The note as a few-games card shows it, shorter than `text`: without its verb where the ✦ or
    /// the count says it ("✦ Flash dance", "Bloodlust medic (2 of 3)"), and a plain unlock as its
    /// style's name alone ("Archmage loop"), with no target. Past full a note keeps "Builds", which
    /// dropped would read as the unlock. Any other note as `text` writes it.
    pub fn narrow_text(&self) -> String {
        match self {
            Note::Unlocks { style, star: true, .. } => format!("{STAR}{style}"),
            Note::Builds { style, n, full, star } if n <= full => {
                format!("{}{style} ({n} of {full})", mark(*star))
            }
            Note::Unlocks { style, star: false, .. } => style.clone(),
            note => note.text(),
        }
    }
}

/// `text` without the count it ends in: "✦ Bloodlust medic" from "✦ Bloodlust medic (2 of 3)".
/// The overlay's count-keeping cut finds the count with it. `None` when it ends in no count.
pub fn without_count(text: &str) -> Option<&str> {
    let (head, count) = text.strip_suffix(')')?.rsplit_once(" (")?;
    let (n, full) = count.split_once(" of ")?;
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (number(n) && number(full)).then_some(head)
}

/// `STAR` for a unique style's note, else nothing.
fn mark(star: bool) -> &'static str {
    if star { STAR } else { "" }
}

/// What shows while you're dead: the style and its goal, up to `ITEMS` item ids to buy next, and
/// the item paths' rows (`Scene::rows`).
#[derive(Clone, Debug, PartialEq)]
pub struct Dead {
    /// The style's name, then " · " and the running goal's line (`Scene::goal_line`) when there is
    /// one; `Scene::title_for` with no style.
    pub title: String,
    /// Up to `ITEMS` item ids to buy next (`Scene::next_items`).
    pub items: Vec<i64>,
    /// The rows (`Scene::rows`): a style's items or an item path each; none, one or two.
    pub rows: Vec<PathRow>,
}

/// A style's why line (`Style::why`) for the window to show once a game, above the cards.
#[derive(Clone, Debug, PartialEq)]
pub struct Why {
    pub id: String,
    pub name: String,
    pub why: String,
}

/// One Weapon of Destiny candidate: the item and its win rate with Destiny, in basis points
/// (5290 = 52.90 %).
#[derive(Clone, Debug, PartialEq)]
pub struct DestinyChoice {
    pub item: Item,
    pub rate: Option<u16>,
}

/// Weapon of Destiny's note as the data writes it: the champion's most built first item.
pub fn first_item_line(name: &str) -> String {
    format!("First item: {name}")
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

/// The running goal's line in its parts, so the lines above the cards and the pick block say the
/// same: "Keep Q at rank 1 · haste 85 / 255 (510 maxed) · Q 5.4 s, W 7.6 s".
struct GoalParts {
    /// "Keep Q at rank 1", while the hold shows; or `LOOP_TIP` with a fallback target.
    hold: Option<String>,
    /// "haste 85 / 255".
    progress: String,
    /// "(510 maxed)", after a hold's target.
    maxed: Option<String>,
    /// "Q 5.4 s", "W 7.6 s": a spell loop's cooldowns.
    cooldowns: Vec<String>,
}

impl GoalParts {
    /// The hold, the numbers and "(… maxed)", without the cooldowns (`Scene::goal_line`).
    fn line(&self) -> String {
        let numbers = match &self.maxed {
            Some(maxed) => format!("{} {maxed}", self.progress),
            None => self.progress.clone(),
        };
        match &self.hold {
            Some(hold) => format!("{hold} · {numbers}"),
            None => numbers,
        }
    }
}

/// `text` as one line of words: runs of spaces and line breaks become one space, the rule the
/// tracker's tip follows (`Combo::new`).
fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn goal_stat(goal: &Goal) -> &str {
    match goal {
        Goal::SpellLoop { .. } => "haste",
        Goal::Stat { stat, .. } => stat,
    }
}

/// A spell loop whose core holds Archmage: the loop the fallback and an offer's target are for.
pub fn archmage_loop(style: &Style) -> bool {
    matches!(style.goal, Some(Goal::SpellLoop { .. })) && style.core.contains(&ARCHMAGE)
}

/// One moment of a game: your champion, your picks so far (in order) and your build.
pub struct Scene<'a> {
    pub pack: &'a DataPack,
    pub styles: &'a StylePack,
    pub champion: Option<i64>,
    pub picks: &'a [i64],
    /// `None` when the game hasn't answered lately: notes that need numbers are left out; an
    /// unlock's target still shows (`Scene::target` needs no stats).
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
            // The cheap test first: most styles hold none of your picks.
            .filter(|s| self.picks.iter().any(|p| s.core.contains(p)))
            // A generic hand style starts for anyone who takes its card (the haste loop works for
            // all champions), but a unique one only for a champion it suits.
            .filter(|s| (s.source == Source::Hand && s.kind != Kind::Champion && !s.fun) || self.suits(s))
            .filter_map(|s| {
                let held = self.picks.iter().filter(|p| Self::is_member(s, **p)).count() as u32;
                let last = self.picks.iter().rposition(|p| Self::is_member(s, *p))?;
                Some((s, held, last))
            })
            .collect()
    }

    /// The style you're on: the started one with the most members picked; on a tie, the one you
    /// added to most recently, then a measured style before a unique one (`Style::fun`), then the
    /// earlier in the list.
    pub fn active(&self) -> Option<&Style> {
        Self::best(self.started()).map(|(s, _)| s)
    }

    /// How far along `active` is in picks: its members you hold, as `started` counts them (the
    /// card's "Builds X (n of full)"), never over its `full`. From your picks alone, so a build
    /// kept from earlier keeps it. `None` with no style started.
    pub fn chain_count(&self) -> Option<ChainCount> {
        let (s, held) = Self::best(self.started())?;
        Some(ChainCount { picked: held.min(s.full), full: s.full })
    }

    /// The started style with a goal: the active one when it has a goal, else the first of the
    /// others that do, in `active`'s order. So the loop's goal shows while Archmage is held under
    /// a chain you've added to since.
    pub(crate) fn goal_style(&self) -> Option<&Style> {
        Self::best(self.started().into_iter().filter(|(s, _, _)| s.goal.is_some()).collect()).map(|(s, _)| s)
    }

    /// `active`'s order: the most members picked, then the latest pick, then a measured style
    /// before a unique one, then the earlier in the list. With the members it holds.
    fn best(started: Vec<(&Style, u32, usize)>) -> Option<(&Style, u32)> {
        let mut best: Option<(&Style, (u32, usize, bool))> = None;
        for (s, held, last) in started {
            let key = (held, last, !s.fun);
            if best.is_none_or(|(_, k)| key > k) {
                best = Some((s, key));
            }
        }
        best.map(|(s, (held, ..))| (s, held))
    }

    /// The hold that shows on `t` (`Target::shown_hold`) until one of its spells passes the rank
    /// it's held at; then the max-rank target counts. Ranks only rise in a game, so a passed hold
    /// stays gone. Without a fresh answer from the game, no spell has passed.
    fn hold<'t>(&self, t: &'t Target) -> Option<&'t Hold> {
        let ranks = self.build.map_or([0; 4], |b| b.ranks);
        let passed = |(slot, held): (&String, &u32)| {
            SLOTS.iter().position(|s| s == slot).is_some_and(|i| ranks[i] > *held)
        };
        t.shown_hold().filter(|h| !h.ranks.iter().any(passed))
    }

    /// The style names your champion, or is generic and shares one of its roles; and doesn't skip it.
    pub fn suits(&self, s: &Style) -> bool {
        let Some(c) = self.champion else { return false };
        let roles = self.styles.champions.get(&c).map(|d| d.roles.as_slice()).unwrap_or(&[]);
        s.suits(c, roles)
    }

    /// The running goal: its style (`goal_style`), stat, your value now and your champion's target
    /// (`target`).
    pub(crate) fn goal(&self) -> Option<(&Style, &str, f64, f64)> {
        let style = self.goal_style()?;
        let stat = goal_stat(style.goal.as_ref()?);
        let target = self.target(style)?;
        let now = *self.build?.stats.get(live_stat(stat)?)?;
        Some((style, stat, now, target))
    }

    /// Your champion's target for `style`'s goal: the row's (the held one while its hold shows,
    /// `hold`), a stat goal's own without a row, or the fallback (`loop_fallback`).
    // `goal` runs several times a pass; not inlined into it, this costs a goal pass about 10 %.
    #[inline(always)]
    pub(crate) fn target(&self, style: &Style) -> Option<f64> {
        let c = self.champion?;
        match style.goal.as_ref()? {
            Goal::SpellLoop { .. } => match style.targets.get(&c) {
                Some(t) => Some(self.hold(t).map_or(t.value, |h| h.value)),
                None => self.loop_fallback(style),
            },
            Goal::Stat { target, .. } => Some(style.targets.get(&c).map_or(*target, |t| t.value)),
        }
    }

    /// The offer is a trap on your champion: no style note offers it.
    fn is_trap(&self, offer: i64) -> bool {
        self.champion.and_then(|c| self.styles.traps.get(&c)).is_some_and(|t| t.contains(&offer))
    }

    /// One note for an offered augment, the first that applies: goal progress, a chain you've
    /// started, a strong pair with a pick, a pick it feeds or that feeds it, a style it unlocks,
    /// then why it's strong (S, A) or weak (D) on your champion; Weapon of Destiny's line, the item
    /// to finish first, shows at any tier until you own a finished item (`owns_finished`). A trap on
    /// your champion gets no chain, pair, feed, unlock or strong line (a D card keeps its weak line,
    /// Weapon of Destiny its line until then), and a D card no pair or feed, so a note never argues
    /// with the letter.
    pub fn note(&self, offer: i64) -> Option<Note> {
        self.noted(offer).map(|(note, _)| note)
    }

    /// The first style whose why hasn't shown yet (`shown` holds style ids): the active style, then
    /// the style behind each offer's note, left to right, when that note is Builds or Unlocks. The
    /// note's own choice gives the style, by id, since auto names repeat. `None` when no style there
    /// has a why left to show.
    pub fn why(&self, offers: &[i64], shown: &BTreeSet<String>) -> Option<Why> {
        let s = self.why_styles(offers).find(|s| !s.why.is_empty() && !shown.contains(&s.id))?;
        Some(Why { id: s.id.clone(), name: s.name.clone(), why: s.why.clone() })
    }

    /// Whether style `id`'s why can come from this moment with `offers` up: the styles `why` walks
    /// hold it. A why whose card is rerolled away is no longer up.
    pub fn why_up(&self, offers: &[i64], id: &str) -> bool {
        self.why_styles(offers).any(|s| s.id == id)
    }

    /// The offers whose note leads to style `id`, in their order: the cards a why from these offers
    /// comes with. The active style's why comes with none of them.
    pub fn why_cards(&self, offers: &[i64], id: &str) -> Vec<i64> {
        let leads = |o: &i64| self.noted(*o).and_then(|(_, s)| s).is_some_and(|s| s.id == id);
        offers.iter().copied().filter(leads).collect()
    }

    /// The styles a why comes from, in `why`'s order: the active style, then the style behind each
    /// offer's note, left to right, when that note is Builds or Unlocks.
    fn why_styles<'s>(&'s self, offers: &'s [i64]) -> impl Iterator<Item = &'s Style> + 's {
        let behind = offers.iter().filter_map(|o| self.noted(*o).and_then(|(_, s)| s));
        self.active().into_iter().chain(behind)
    }

    /// `note`, with the style behind it when the note is Builds or Unlocks.
    fn noted(&self, offer: i64) -> Option<(Note, Option<&Style>)> {
        if let Some((_, stat, now, target)) = self.goal()
            && let Some(add) = self.styles.grants.get(&offer).and_then(|g| g.get(stat)).filter(|a| **a > 0.0)
        {
            return Some((Note::Goal { stat: stat.to_string(), add: *add, now, target }, None));
        }
        let trap = self.is_trap(offer);
        let started = self.started();
        let active = self.active().map(|s| s.id.as_str());
        let builds = started
            .iter()
            .filter(|_| !trap)
            .filter(|(s, _, _)| Self::is_member(s, offer) && !self.picks.contains(&offer))
            // The active style first, then a measured one before a unique one, then list order.
            .min_by_key(|(s, _, _)| (Some(s.id.as_str()) != active, s.fun));
        if let Some((s, held, _)) = builds {
            return Some((
                Note::Builds { style: s.name.clone(), n: held + 1, full: s.full, star: s.fun },
                Some(*s),
            ));
        }
        let tier = self.champion.map_or(Tier::NoData, |c| self.pack.tier(c, offer));
        if !trap
            && tier != Tier::D
            && let Some(note) = self.link(offer)
        {
            return Some((note, None));
        }
        let unlocks = self
            .styles
            .styles
            .iter()
            .filter(|_| !trap)
            .filter(|s| s.core.contains(&offer) && !started.iter().any(|(t, _, _)| t.id == s.id))
            .filter(|s| self.suits(s) && self.passes_gate(s, offer))
            // Measured before unique, then champion before generic, then list order.
            .min_by_key(|s| (s.fun, s.kind != Kind::Champion));
        if let Some(s) = unlocks {
            let target = self.offer_target(s);
            return Some((Note::Unlocks { style: s.name.clone(), star: s.fun, target }, Some(s)));
        }
        let c = self.champion?;
        let line = match tier {
            // It names the item to finish first, which is worth knowing whatever the letter says, until
            // you own a finished item: that one is the one that grows (`destiny`).
            _ if offer == WEAPON_OF_DESTINY => {
                if self.owns_finished() {
                    None
                } else {
                    self.reasons.strong(c, offer).or_else(|| self.reasons.weak(c, offer))
                }
            }
            Tier::S | Tier::A if !trap => self.reasons.strong(c, offer),
            Tier::D => self.reasons.weak(c, offer),
            _ => None,
        }?;
        Some((Note::Reason { line: line.to_string() }, None))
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

    /// A unique style (`Style::fun`, generic ones too) and a hand style that names your champion
    /// always pass; otherwise the offer's tier for your champion must be C or better (or "few
    /// games"). Auto entries never skip it, so a chain whose augment has gone bad since the list
    /// was built goes quiet.
    fn passes_gate(&self, s: &Style, offer: i64) -> bool {
        let Some(c) = self.champion else { return false };
        s.fun || (s.champions.contains(&c) && s.source == Source::Hand) || self.pack.tier(c, offer) != Tier::D
    }

    /// The lines above the cards: "<style>: <play>" (`plan_line`), then the running goal's numbers
    /// (`goal_line`) and a loop's cooldowns when there's a goal.
    /// With no play line yet: "<style>: <members not picked yet>", or just the name once all are.
    pub fn under(&self) -> Vec<String> {
        let Some(style) = self.active() else { return Vec::new() };
        let first = match self.plan_line(style) {
            Some(play) => format!("{}: {play}", style.name),
            None => {
                let left = self.left(style);
                match left.as_slice() {
                    [] => style.name.clone(),
                    // A chain named after the one card it still needs says that name once.
                    [only] if style.name.strip_suffix(" chain") == Some(only.as_str()) => style.name.clone(),
                    _ => format!("{}: {}", style.name, left.join(", ")),
                }
            }
        };
        let mut lines = vec![first];
        // The goal's own style: the active one, or the loop held under a chain.
        if let Some(goal) = self.goal_parts() {
            let line = goal.line();
            lines.push(if goal.cooldowns.is_empty() {
                line
            } else {
                format!("{line} · {}", goal.cooldowns.join(", "))
            });
        }
        lines
    }

    /// `style`'s play line, as written; `None` when it has none (an auto chain's, until a reviewed
    /// line replaces it). The lines above the cards and the pick block's plan both say it.
    pub fn plan_line<'s>(&self, style: &'s Style) -> Option<&'s str> {
        Some(style.play.as_str()).filter(|play| !play.trim().is_empty())
    }

    /// The pick block at `at`: the compact tracker (`Combo::at_pick`), the active style's plan
    /// (`plan_line`, as one line of words), the goal's parts that go on the progress row, and `why`.
    /// `fresh`: the build is a fresh answer from the game; on the one kept from earlier this game the
    /// progress numbers, "(… maxed)" and the cooldowns go. The why is named when its style isn't the
    /// tracker's (by id, since auto names repeat), and whenever no tracker is drawn.
    pub fn pick_block(&self, at: PickAt, why: Option<&Why>, fresh: bool) -> PickBlock {
        let combo = Combo::at_pick(self, fresh);
        // The tracker's style and its count: none when no tracker is drawn.
        let style = combo.as_ref().and_then(|_| self.active());
        let count = combo.as_ref().and_then(|_| self.chain_count());
        let goal = style.filter(|_| fresh).and_then(|_| self.goal_parts());
        let (maxed, cooldowns) = goal.map_or((None, Vec::new()), |g| (g.maxed, g.cooldowns));
        let why = why.map(|w| PickWhy {
            named: (style.map(|s| s.id.as_str()) != Some(w.id.as_str())).then(|| w.name.clone()),
            text: w.why.clone(),
        });
        PickBlock {
            at,
            combo,
            count,
            plan: style.and_then(|s| self.plan_line(s)).map(words),
            maxed,
            cooldowns,
            fresh,
            why,
        }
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

    /// What leads the goal: the ranks to hold, "Keep Q at rank 1", while `style`'s hold shows for
    /// your champion (`hold`); or `LOOP_TIP` with a fallback target (`loop_fallback`).
    pub(crate) fn hold_line(&self, style: &Style) -> Option<String> {
        match style.targets.get(&self.champion?) {
            Some(t) => Some(keep(&t.spells, self.hold(t)?)),
            None => self.loop_fallback(style).map(|_| LOOP_TIP.to_string()),
        }
    }

    /// A spell loop's target when the list gives your champion none, for a style whose core holds
    /// Archmage: `LOOP_FALLBACK`, or `LOOP_FALLBACK_PURIST` with Purist - Caster among your picks.
    /// `None` with a row, for another loop, or for a goal that isn't a spell loop.
    fn loop_fallback(&self, style: &Style) -> Option<f64> {
        let c = self.champion?;
        let archmage = archmage_loop(style);
        let purist = self.picks.contains(&PURIST_CASTER);
        (archmage && !style.targets.contains_key(&c)).then_some(if purist {
            LOOP_FALLBACK_PURIST
        } else {
            LOOP_FALLBACK
        })
    }

    /// What an offer that unlocks `style` says it needs: the goal's stat and your target, for an
    /// Archmage loop (`archmage_loop`). `None` for any other style.
    fn offer_target(&self, style: &Style) -> Option<(String, f64)> {
        if !archmage_loop(style) {
            return None;
        }
        Some((goal_stat(style.goal.as_ref()?).to_string(), self.target(style)?))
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
    /// target follows: "Keep Q at rank 1 · haste 85 / 255 (510 maxed)". With a fallback target,
    /// `LOOP_TIP` leads: "Two spells, close cooldowns · haste 85 / 220".
    pub fn goal_line(&self) -> Option<String> {
        self.goal_parts().map(|goal| goal.line())
    }

    /// The running goal's line in its parts; `None` without a goal or without fresh stats.
    fn goal_parts(&self) -> Option<GoalParts> {
        let (style, stat, now, target) = self.goal()?;
        let held = self.champion.and_then(|c| style.targets.get(&c)).and_then(|t| Some((t, self.hold(t)?)));
        let cooldowns = if matches!(style.goal, Some(Goal::SpellLoop { .. })) {
            self.loop_cooldowns(style, now)
        } else {
            Vec::new()
        };
        Some(GoalParts {
            hold: self.hold_line(style),
            progress: progress(stat, now, target),
            maxed: held.map(|(t, _)| format!("({} maxed)", amount(stat, t.value))),
            cooldowns,
        })
    }

    /// Your champion's data in the list.
    fn data(&self) -> Option<&ChampionData> {
        self.champion.and_then(|c| self.styles.champions.get(&c))
    }

    /// What you own, by the ids the list knows them by (`builds::list_id`: a copy is its base item,
    /// Seraph's Embrace is Archangel's Staff); nothing without a fresh answer from the game.
    fn owned(&self) -> Vec<i64> {
        self.build.map(|b| b.items.iter().map(|i| builds::list_id(*i)).collect()).unwrap_or_default()
    }

    /// Whether you own a finished item (`builds::finished`): with Weapon of Destiny, the first one
    /// is the one that grows. Without a fresh answer from the game you own nothing yet.
    pub(crate) fn owns_finished(&self) -> bool {
        !builds::finished(self.styles, &self.owned()).is_empty()
    }

    /// The items `style` names for you: its list for your champion, else its AP or AD list by your
    /// champion's damage.
    fn style_items<'s>(&self, style: &'s Style) -> &'s [i64] {
        match (self.champion.and_then(|c| style.champion_items.get(&c)), self.data()) {
            (Some(own), _) => own,
            (None, Some(d)) if d.damage == Damage::Ad => &style.items.ad,
            (None, _) => &style.items.ap,
        }
    }

    /// Whether `id` is one to buy: you don't own it (`owned` holds list ids, `builds::list_id`) and the
    /// tracker may show it (`builds::named`).
    fn to_buy(&self, owned: &[i64], id: i64) -> bool {
        !owned.contains(&id) && builds::named(self.styles, id)
    }

    /// Your champion's Weapon of Destiny candidates (`ChampionData::destiny`): the most built first,
    /// each one the list names, at most `MAX_DESTINY`, each once. A list from before them: `wod[0]`
    /// alone, with no rate.
    pub fn destiny_choices(&self) -> Vec<DestinyChoice> {
        let Some(data) = self.data() else { return vec![] };
        let named = |id: i64, rate| {
            Some(DestinyChoice { item: Item { id, name: self.styles.items.get(&id)?.clone() }, rate })
        };
        if data.destiny.is_empty() {
            return data.wod.first().and_then(|id| named(*id, None)).into_iter().collect();
        }
        let mut out: Vec<DestinyChoice> = Vec::new();
        for d in &data.destiny {
            if out.len() < MAX_DESTINY && !out.iter().any(|c| c.item.id == d.id) {
                out.extend(named(d.id, d.rate));
            }
        }
        out
    }

    /// `destiny_choices` while `destiny` shows (picked, no finished item owned yet), else none.
    pub fn destiny_items(&self) -> Vec<DestinyChoice> {
        if self.destiny().is_none() {
            return vec![];
        }
        self.destiny_choices()
    }

    /// Whether the list gives your champion its Destiny candidates (`ChampionData::destiny`); with a
    /// list from before them the card keeps its text and the Start is today's.
    pub fn destiny_listed(&self) -> bool {
        self.data().is_some_and(|d| !d.destiny.is_empty())
    }

    /// Your champion's Weapon of Destiny item: the list's first candidate it names
    /// (`ChampionData::destiny`: the most built, else AramMeta's best), or `wod[0]` from a list
    /// before them; while Weapon of Destiny is in your picks and you own no finished item yet
    /// (`builds::finished`).
    pub fn destiny(&self) -> Option<i64> {
        if !self.picks.contains(&WEAPON_OF_DESTINY) {
            return None;
        }
        // The first finished item you buy is the one that grows: once you own one, it's done its
        // work. Without a fresh answer you own nothing yet, as in `items_left`.
        if self.owns_finished() {
            return None;
        }
        let data = self.data()?;
        let named = |id: &i64| self.styles.items.contains_key(id);
        if data.destiny.is_empty() {
            return data.wod.first().copied().filter(named);
        }
        data.destiny.iter().map(|d| d.id).find(named)
    }

    /// Up to `ITEMS` items you don't own yet, in order: the Weapon of Destiny item while it shows
    /// (`destiny`), the active style's own items (`style_items`), then your champion's core build.
    /// Boots, repeats and items the list has no name for are left out; without a build you own
    /// nothing yet.
    pub fn items_left(&self) -> Vec<i64> {
        let for_style = self.active().map_or(&[][..], |style| self.style_items(style));
        let core = self.data().map(|d| d.core_items.as_slice()).unwrap_or(&[]);
        let owned = self.owned();
        let mut items: Vec<i64> = Vec::new();
        // The Weapon of Destiny item first; when the usual list has it too, it isn't repeated.
        for id in self.destiny().iter().chain(for_style).chain(core) {
            if items.len() < ITEMS && !items.contains(id) && self.to_buy(&owned, *id) {
                items.push(*id);
            }
        }
        items
    }

    /// The expanded tracker's rows, from your champion's item paths (`builds::chosen`): the first is
    /// the active style's items (as `items_left` gives them) when the style has items of its own and
    /// one is left to buy, else the best path that fits what you own; or, when your picks lean to a build
    /// (`builds::leaning`) whose best fitting path isn't that one, its path, with the best overall
    /// second; else the second is the next path.
    /// Each path row holds the path's 3 items and a 4th (`builds::measured`), with Weapon of Destiny's
    /// item first on the first row while it shows. Only paths with an item the list names count
    /// (`builds::named_paths`); empty without one. A second row leaving the same items to buy as the
    /// first, in any order (`same_to_buy`), doesn't show, unless it leads with the other Weapon of
    /// Destiny candidate: the next path with other items left takes its place, else one row shows;
    /// under a style's own row, the path's row shows alone. Each row holds only what you don't own; a
    /// row with nothing left doesn't show.
    pub fn rows(&self) -> Vec<PathRow> {
        self.shown_rows().rows
    }

    /// `rows`, and the paths their path rows measure (`ShownRows`).
    pub(crate) fn shown_rows(&self) -> ShownRows {
        let none = || ShownRows { rows: vec![], paths: [None; 2], lean: None, done: false };
        let Some(data) = self.data() else { return none() };
        let paths = builds::named_paths(self.styles, &data.paths);
        if paths.is_empty() {
            return none();
        }
        let owned = self.owned();
        // A style's row stays while one of its own items is left to buy; then the paths take over.
        let left = |s: &&Style| self.style_items(s).iter().any(|id| self.to_buy(&owned, *id));
        let style = self.active().filter(left).map(|_| {
            let items = (self.items_left().into_iter())
                .filter_map(|id| Some(Item { id, name: self.styles.items.get(&id)?.clone() }))
                .enumerate()
                .map(|(k, item)| RowItem { item, fourth: k == 3 });
            PathRow { items: items.collect(), lift: None, popular: false }
        });
        let destiny = self.destiny();
        let finished = builds::finished(self.styles, &owned);
        let styled = style.is_some();
        let (best, next) = builds::chosen(&paths, &finished, destiny, styled);
        // Your picks' lean gives row 1 to its build's best fitting path, and the best overall moves to
        // row 2. When that path is the best overall, the rows are as without a lean. Not while a
        // style's own row shows.
        let lean = (!styled)
            .then(|| builds::leaning(&data.builds, self.picks))
            .flatten()
            .and_then(|f| Some((f, builds::lean_first(&paths, &finished, destiny, &data.builds, f)?)))
            .filter(|(_, p)| Some(*p) != best);
        let (first, second) = match lean {
            Some((_, p)) => (Some(p), best),
            None => (best, next),
        };
        let lean = lean.map(|(f, _)| f);
        let row = |path, destiny| builds::measured(self.styles, path, &data.fourth, &owned, destiny);
        // The rows, at most two, and each one's path in its place (a style's row has none).
        let (mut rows, mut measures) = (Vec::with_capacity(2), [None; 2]);
        let picked = (style.map(|r| (r, None)).into_iter())
            .chain(first.map(|p| (row(p, destiny), Some(*p))))
            .chain(second.map(|p| (row(p, None), Some(*p))));
        for ((r, path), slot) in picked.zip(&mut measures) {
            rows.push(r);
            *slot = path;
        }
        // A row leading with the other Weapon of Destiny candidate is the other choice (the tracker makes
        // it glow, `Combo::destiny_ids`): never row 1 again. Else two rows leaving the same items to buy,
        // in any order, say one thing twice. Of a style's row and a path's, the path's stays alone (it
        // keeps its ±). Of two paths, the first stays and the next path with other items left takes row
        // 2, picked as `chosen` picks it (the next that fits, else the next); one row when there is none.
        let lead = |r: &PathRow| r.items.first().map(|i| i.item.id);
        // Read only for two rows with the same items and other first items, while Destiny's item shows.
        let candidate = |id| destiny.is_some() && self.destiny_choices().iter().any(|c| c.item.id == id);
        let again = |r: &PathRow, first: &PathRow| {
            same_to_buy(r, first) && !lead(r).is_some_and(|id| lead(first) != Some(id) && candidate(id))
        };
        if let [one, two] = rows.as_slice()
            && again(two, one)
        {
            if styled {
                // The path's row alone, measured as row 1 is: Weapon of Destiny's item first while it
                // shows (the style's row led with it, and the items are the same).
                rows = second.map(|p| row(p, destiny)).into_iter().collect();
                measures = [second.copied(), None];
            } else {
                // The two shown are passed over without measuring them again.
                let taken = |p: &&ItemPath| Some(*p) != first && Some(*p) != second;
                let next = (builds::fitting(&paths, &finished).into_iter().filter(taken))
                    .chain(paths.iter().filter(taken))
                    .find_map(|p| Some((row(p, None), *p)).filter(|(r, _)| !again(r, &rows[0])));
                match next {
                    Some((r, p)) => (rows[1], measures[1]) = (r, Some(p)),
                    None => {
                        rows.truncate(1);
                        measures[1] = None;
                    }
                }
            }
        }
        // A row with nothing left to buy (its path and every 4th owned: a full build) doesn't show; the
        // others keep their order, each with its path, so the title names only what shows. A lean whose
        // row went names nothing. With none left, nothing is left to buy (`done`).
        let done = !rows.is_empty() && rows.iter().all(|r| r.items.is_empty());
        let lean = lean.filter(|_| rows.first().is_some_and(|r| !r.items.is_empty()));
        let (mut kept, mut paths) = (Vec::with_capacity(2), [None; 2]);
        for (r, path) in rows.into_iter().zip(measures) {
            if !r.items.is_empty() {
                paths[kept.len()] = path;
                kept.push(r);
            }
        }
        ShownRows { rows: kept, paths, lean, done }
    }

    /// Up to `ITEMS` items to buy next: the first of the rows that show (`shown_rows`), else, when every
    /// path row had nothing left (`ShownRows::done`), none, else `items_left`.
    pub(crate) fn next_items(&self, shown: &ShownRows) -> Vec<i64> {
        match shown.rows.first() {
            Some(row) => still_to_buy(row).take(ITEMS).collect(),
            None if shown.done => vec![],
            None => self.items_left(),
        }
    }

    /// `title_for` the path rows that show (`shown_rows`). Tests only: the callers draw the rows too, so
    /// they call `title_for` with what `shown_rows` gave.
    #[cfg(test)]
    fn build_title(&self) -> String {
        self.title_for(&self.shown_rows())
    }

    /// The title with no style started, for what `shown_rows` gave. When your picks' lean moved row 1
    /// (`ShownRows::lean`), that build's name; else "AD build" (or "AP", "Tank") when your champion has
    /// two builds or more and each path row that shows is that build's, the build listing most of its
    /// path (`builds::family_of`); else "Core build", also when the two rows are two builds' paths.
    pub(crate) fn title_for(&self, shown: &ShownRows) -> String {
        if let Some(f) = shown.lean {
            return format!("{} build", builds::family_name(f));
        }
        let family = self.data().filter(|d| d.builds.len() > 1).and_then(|d| {
            let mut families = shown.paths.iter().flatten().map(|p| builds::family_of(&d.builds, p));
            let first = families.next()??;
            families.all(|f| f == Some(first)).then_some(first)
        });
        family.map_or_else(|| CORE_BUILD.to_string(), |f| format!("{} build", builds::family_name(f)))
    }

    /// Your picks that lean to each of your champion's builds (`builds::lean_counts`), by family in the
    /// builds' order, leaving out a build none leans to, and the build whose path moved row 1
    /// (`ShownRows::lean`); nothing with fewer than two builds.
    pub fn leans(&self) -> Leans {
        let Some(data) = self.data().filter(|d| d.builds.len() > 1) else { return Leans::default() };
        let counts = builds::lean_counts(&data.builds, self.picks);
        let counts = (data.builds.iter().zip(counts)).filter(|(_, n)| *n > 0).map(|(b, n)| (b.family, n));
        Leans { counts: counts.collect(), led: self.shown_rows().lean }
    }

    /// Your finished items when none is on any of your champion's paths (`builds::off_paths`), for the
    /// `Dead:` line; 0 otherwise, and with no paths.
    pub fn off_path(&self) -> usize {
        let Some(data) = self.data() else { return 0 };
        let paths = builds::named_paths(self.styles, &data.paths);
        if paths.is_empty() {
            return 0;
        }
        builds::off_paths(&paths, &builds::finished(self.styles, &self.owned()))
    }

    /// While you're dead: with a style started, the style (and goal); with none, the build title
    /// (`title_for`). Then the items to buy next (`next_items`) and the rows (`rows`). `None` with no
    /// style, no items left and no rows.
    pub fn dead(&self) -> Option<Dead> {
        self.build.filter(|b| b.dead)?;
        let style = self.active();
        let shown = self.shown_rows();
        let title = match (style, self.goal_line()) {
            (Some(style), Some(goal)) => format!("{} · {goal}", style.name),
            (Some(style), None) => style.name.clone(),
            (None, _) => self.title_for(&shown),
        };
        let items = self.next_items(&shown);
        let rows = shown.rows;
        if style.is_none() && items.is_empty() && rows.is_empty() {
            return None;
        }
        Some(Dead { title, items, rows })
    }
}

/// The rows `Scene::rows` gives, at most two, and the path each one measures in its place (a style's
/// own row, or no row, has none): what `Scene::title_for` names.
pub(crate) struct ShownRows {
    pub rows: Vec<PathRow>,
    pub paths: [Option<ItemPath>; 2],
    /// The build your picks lean to, when its path moved row 1 (`builds::leaning`,
    /// `builds::lean_first`); else `None`.
    pub lean: Option<Family>,
    /// Every path row had nothing left to buy: the tracker shows no items either.
    pub done: bool,
}

/// How your picks lean (`Scene::leans`): each build's leaning picks by family, in the builds' order,
/// leaving out a build none leans to; and the build whose path moved row 1 (`ShownRows::lean`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Leans {
    pub counts: Vec<(Family, usize)>,
    pub led: Option<Family>,
}

/// A row's items, all of them to buy (a row holds nothing you own).
pub(crate) fn still_to_buy(row: &PathRow) -> impl Iterator<Item = i64> + '_ {
    row.items.iter().map(|i| i.item.id)
}

/// Whether two rows leave the same items to buy (`still_to_buy`) in any order, each copy counted: one
/// says the other again (the death screen's rows, the Start's).
pub(crate) fn same_to_buy(a: &PathRow, b: &PathRow) -> bool {
    // How many and their sum, in one pass each, tell most rows apart; equal, each id's copies decide.
    let sum = |r| still_to_buy(r).fold((0, 0i64), |(n, s), id| (n + 1, s.wrapping_add(id)));
    let count = |r: &PathRow, id: i64| still_to_buy(r).filter(|i| *i == id).count();
    sum(a) == sum(b) && still_to_buy(a).all(|id| count(a, id) == count(b, id))
}

/// sample_styles with "Waltz chain" last, for the tests here and in the tracker: an auto chain of
/// Annie's (1), core Blade Waltz (1002) and Shield Bash (1004), no goal and no play line. Taken
/// after Magic Missile (1001), it ties Missile loop on members and is the more recent, so it's the
/// active style.
#[cfg(test)]
pub(crate) fn with_chain() -> StylePack {
    let mut styles = crate::styles::sample_styles(1);
    let mut chain = styles.styles[1].clone();
    chain.id = "auto-annie-waltz".into();
    chain.name = "Waltz chain".into();
    chain.champions = vec![1];
    chain.champion_items.clear();
    chain.play.clear();
    chain.source = Source::Auto;
    styles.styles.push(chain);
    styles
}

/// sample_styles with Archmage in Missile loop's core: a loop the fallback covers.
#[cfg(test)]
pub(crate) fn archmage_styles() -> StylePack {
    let mut styles = crate::styles::sample_styles(1);
    styles.styles[0].core.push(crate::goals::ARCHMAGE);
    styles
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
    use crate::builds::fixtures;
    use crate::combo::{ChainCount, Combo, Progress, Track};
    use crate::geometry::{PickAt, Rect};
    use crate::goals::{ARCHMAGE, LOOP_TIP, PURIST_CASTER};
    use crate::overlay::{PickBlock, PickWhy};
    use crate::pack::{Augment, DataPack, Rarity, sample_pack};
    use crate::reasons::{Reasons, sample_reasons};
    use crate::styles::{DestinyItem, sample_styles};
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
        assert_eq!(
            s.note(1001),
            Some(Note::Unlocks { style: "Missile loop".into(), star: false, target: None })
        );
        assert_eq!(s.note(1002), None); // Wukong's style doesn't suit Annie
        let w = scene(&pack, &styles, 62, &[], None);
        assert_eq!(w.note(1002).unwrap().text(), "Unlocks Waltz Wukong");
    }

    #[test]
    fn an_offered_archmage_loop_says_your_target() {
        let (pack, mut styles) = (sample_pack(), archmage_styles());
        styles.styles[0].roles.push("fighter".into()); // Missile loop suits Wukong too
        let b = build(85.0);
        let note = |champion, picks: &[i64], offer| {
            scene(&pack, &styles, champion, picks, Some(&b)).note(offer).map(|n| n.text())
        };
        // Annie's own row, for either core card; Purist - Caster doesn't move a row.
        assert_eq!(note(1, &[], ARCHMAGE).as_deref(), Some("Unlocks Missile loop · haste 135"));
        assert_eq!(note(1, &[], 1001).as_deref(), Some("Unlocks Missile loop · haste 135"));
        assert_eq!(note(1, &[PURIST_CASTER], ARCHMAGE).as_deref(), Some("Unlocks Missile loop · haste 135"));
        // Wukong has no row: the fallback, 160 with Purist - Caster held.
        assert_eq!(note(62, &[], ARCHMAGE).as_deref(), Some("Unlocks Missile loop · haste 220"));
        assert_eq!(note(62, &[PURIST_CASTER], ARCHMAGE).as_deref(), Some("Unlocks Missile loop · haste 160"));
        // The number the goal shows once it's picked.
        let picked = scene(&pack, &styles, 62, &[ARCHMAGE], Some(&b)).goal().map(|g| g.3);
        assert_eq!(picked, Some(220.0));
        // No stats from the game yet: the target needs none.
        let early = scene(&pack, &styles, 62, &[], None).note(ARCHMAGE).unwrap();
        assert_eq!(early.text(), "Unlocks Missile loop · haste 220");
        // A few-games card leaves it out, and the verb: the name alone.
        assert_eq!(early.narrow_text(), "Missile loop");
    }

    #[test]
    fn an_offered_hold_says_the_held_target_while_the_hold_shows() {
        let (pack, mut styles) = (sample_pack(), held(&[("W", 1)], 75.0));
        styles.styles[0].core.push(ARCHMAGE);
        let note = |ranks| {
            let b = ranked(85.0, ranks);
            scene(&pack, &styles, 1, &[], Some(&b)).note(ARCHMAGE).unwrap().text()
        };
        assert_eq!(note([3, 1, 0, 0]), "Unlocks Missile loop · haste 75");
        assert_eq!(note([3, 2, 0, 0]), "Unlocks Missile loop · haste 135", "W past rank 1: the row");
        // No answer from the game: no rank has passed, so the hold's.
        let early = scene(&pack, &styles, 1, &[], None).note(ARCHMAGE).unwrap().text();
        assert_eq!(early, "Unlocks Missile loop · haste 75");
    }

    #[test]
    fn only_an_archmage_loop_s_unlock_says_a_target() {
        let pack = sample_pack();
        // Missile loop without Archmage in its core: Annie's row, but no target at the offer.
        let plain = sample_styles(1);
        let note = scene(&pack, &plain, 1, &[], None).note(1001).unwrap();
        assert_eq!(note, Note::Unlocks { style: "Missile loop".into(), star: false, target: None });
        // A stat goal: none either.
        let mut stat = archmage_styles();
        stat.styles[0].goal = Some(Goal::Stat { stat: "haste".into(), target: 300.0 });
        assert_eq!(scene(&pack, &stat, 1, &[], None).note(ARCHMAGE).unwrap().text(), "Unlocks Missile loop");
        // A style with no goal: none.
        let w = scene(&pack, &plain, 62, &[], None);
        assert_eq!(w.note(1002).unwrap().text(), "Unlocks Waltz Wukong");
    }

    #[test]
    fn a_target_follows_the_name_and_a_few_games_card_leaves_it_out() {
        let at = Some(("haste".to_string(), 220.0));
        let n = Note::Unlocks { style: "Archmage loop".into(), star: false, target: at.clone() };
        assert_eq!(
            (n.text(), n.narrow_text()),
            ("Unlocks Archmage loop · haste 220".into(), "Archmage loop".into())
        );
        let starred = Note::Unlocks { style: "Kamikaze".into(), star: true, target: at };
        assert_eq!(
            (starred.text(), starred.narrow_text()),
            ("✦ Unlocks Kamikaze · haste 220".into(), "✦ Kamikaze".into())
        );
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
    fn above_the_cards_the_style_then_its_goal() {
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
        assert_eq!(
            s.dead(),
            Some(Dead { title: "Missile loop · haste 85 / 135".into(), items: vec![3118], rows: vec![] })
        );
        b.items = vec![773118]; // a mode copy of Malignance counts as owning it
        let s = scene(&pack, &styles, 1, &[1001], Some(&b));
        assert_eq!(s.dead().unwrap().items, Vec::<i64>::new());
        let w = scene(&pack, &styles, 62, &[1002], Some(&b));
        assert_eq!(w.dead(), Some(Dead { title: "Waltz Wukong".into(), items: vec![4629], rows: vec![] }));
        let alive = build(85.0);
        assert_eq!(scene(&pack, &styles, 1, &[1001], Some(&alive)).dead(), None);
        let fresh = Build { dead: true, ..build(85.0) };
        assert_eq!(
            scene(&pack, &styles, 1, &[], Some(&fresh)).dead(),
            Some(Dead { title: "Core build".into(), items: vec![3118], rows: vec![] }),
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

    /// `build(haste)` with Q, W, E and R at `ranks`.
    fn ranked(haste: f64, ranks: [u32; 4]) -> Build {
        Build { ranks, ..build(haste) }
    }

    #[test]
    fn a_hold_shows_up_to_its_rank_and_goes_once_the_spell_passes_it() {
        let (pack, styles) = (sample_pack(), held(&[("W", 1)], 75.0));
        let at = |ranks| {
            let b = ranked(85.0, ranks);
            let s = scene(&pack, &styles, 1, &[1001], Some(&b));
            (s.goal_line(), s.under().pop(), s.note(1003).map(|n| n.text()))
        };
        let kept = (
            Some("Keep W at rank 1 · haste 85 / 75 (135 maxed)".to_string()),
            Some("Keep W at rank 1 · haste 85 / 75 (135 maxed) · Q 2.2 s, W 7.6 s".to_string()),
            Some("+60 haste → 145 / 75".to_string()),
        );
        assert_eq!(at([0, 0, 0, 0]), kept, "W not learned yet");
        assert_eq!(at([3, 1, 0, 0]), kept, "W at its rank");
        // W at rank 2: the hold has passed, so the target is the max-rank one, and W's cooldown is
        // rank 2's 13 s at 85 haste.
        let passed = (
            Some("haste 85 / 135".to_string()),
            Some("haste 85 / 135 · Q 2.2 s, W 7.0 s".to_string()),
            Some("+60 haste → 145 / 135".to_string()),
        );
        assert_eq!(at([3, 2, 0, 0]), passed);
        assert_eq!(
            at([5, 5, 1, 1]),
            (passed.0.clone(), Some("haste 85 / 135 · Q 2.2 s, W 5.4 s".into()), passed.2)
        );
        let dead = Build { dead: true, ..ranked(85.0, [3, 2, 0, 0]) };
        let s = scene(&pack, &styles, 1, &[1001], Some(&dead));
        assert_eq!(s.dead().unwrap().title, "Missile loop · haste 85 / 135");
        // Another spell's rank never counts.
        let b = ranked(85.0, [5, 1, 5, 3]);
        assert_eq!(scene(&pack, &styles, 1, &[1001], Some(&b)).goal_line(), kept.0);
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
        let b = ranked(85.0, [1, 1, 0, 0]);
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
    fn a_two_spell_hold_goes_when_either_spell_passes_it() {
        let (pack, styles) = (sample_pack(), held(&[("Q", 1), ("W", 1)], 60.0));
        let line = |ranks| scene(&pack, &styles, 1, &[1001], Some(&ranked(85.0, ranks))).goal_line();
        assert_eq!(line([1, 1, 0, 0]).as_deref(), Some("Keep Q and W at rank 1 · haste 85 / 60 (135 maxed)"));
        assert_eq!(line([2, 1, 0, 0]).as_deref(), Some("haste 85 / 135"), "Q passed");
        assert_eq!(line([1, 2, 0, 0]).as_deref(), Some("haste 85 / 135"), "W passed");
    }

    #[test]
    fn the_loop_s_goal_shows_under_a_chain_you_added_to_after_it() {
        let (pack, mut styles) = (sample_pack(), with_chain());
        let b = build(85.0);
        let s = scene(&pack, &styles, 1, &[1001, 1002], Some(&b));
        assert_eq!(s.active().map(|a| a.name.as_str()), Some("Waltz chain"));
        assert_eq!(s.goal_line().as_deref(), Some("haste 85 / 135"));
        assert_eq!(s.under(), vec!["Waltz chain: Shield Bash", "haste 85 / 135 · Q 2.2 s, W 7.6 s"]);
        assert_eq!(s.note(1003).unwrap().text(), "+60 haste → 145 / 135", "offers count toward it");
        let dead = Build { dead: true, ..build(85.0) };
        let title = scene(&pack, &styles, 1, &[1001, 1002], Some(&dead)).dead().unwrap().title;
        assert_eq!(title, "Waltz chain · haste 85 / 135");
        // The hold is the loop's, so it leads the line under the chain too.
        styles.styles[0].targets.get_mut(&1).unwrap().hold =
            Some(Hold { ranks: BTreeMap::from([("W".to_string(), 1)]), value: 75.0 });
        let s = scene(&pack, &styles, 1, &[1001, 1002], Some(&b));
        assert_eq!(s.under()[1], "Keep W at rank 1 · haste 85 / 75 (135 maxed) · Q 2.2 s, W 7.6 s");
        // Without Magic Missile there's no loop, so no goal.
        let s = scene(&pack, &styles, 1, &[1002], Some(&b));
        assert_eq!((s.goal_line(), s.under()), (None, vec!["Waltz chain: Shield Bash".to_string()]));
    }

    #[test]
    fn a_chain_with_only_its_namesake_left_says_its_name_alone() {
        // Katarina's "Spin To Win chain: Spin To Win" in the v0.7.7 log: an auto chain named after the one
        // card it still needs says the name once. A chain named otherwise, or with more left, lists them.
        let pack = sample_pack();
        let chain = |name: &str| {
            let mut styles = with_chain();
            let c = styles.styles.last_mut().unwrap();
            (c.name, c.core, c.full) = (name.into(), vec![1003, 1002, 1004], 3);
            styles
        };
        let under = |styles: &StylePack, picks: &[i64]| {
            let s = scene(&pack, styles, 1, picks, None);
            assert_eq!(s.active().map(|a| a.id.as_str()), Some("auto-annie-waltz"), "{picks:?}");
            s.under()
        };
        let named = chain("Shield Bash chain");
        assert_eq!(under(&named, &[1003, 1002]), ["Shield Bash chain"]);
        assert_eq!(under(&named, &[1003]), ["Shield Bash chain: Blade Waltz, Shield Bash"]);
        let both = chain("Blade Waltz + Shield Bash chain");
        assert_eq!(under(&both, &[1003, 1002]), ["Blade Waltz + Shield Bash chain: Shield Bash"]);
    }

    #[test]
    fn on_the_shipped_list_the_archmage_goal_shows_whatever_chain_you_add_to_after_it() {
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let archmage = styles.style("archmage-loop").unwrap();
        let members: Vec<i64> = archmage.core.iter().chain(&archmage.support).copied().collect();
        let b = Build { ranks: [0; 4], ..build(100.0) };
        let (mut under_a_chain, mut without_a_row) = (BTreeSet::new(), BTreeSet::new());
        // Every champion: a row's goal, or the fallback's for one without.
        for &c in styles.champions.keys() {
            let alone = scene(&pack, &styles, c, &archmage.core, Some(&b)).goal_line();
            assert!(alone.is_some(), "champion {c}");
            // Each chain of yours with a card the loop doesn't count, taken after Archmage.
            let chains =
                styles.styles.iter().filter(|s| s.source == Source::Auto && s.champions.contains(&c));
            for card in chains.flat_map(|s| &s.core).filter(|id| !members.contains(id)) {
                let picks = [archmage.core[0], *card];
                let s = scene(&pack, &styles, c, &picks, Some(&b));
                if s.active().is_some_and(|a| a.id != archmage.id) {
                    let row = archmage.targets.contains_key(&c);
                    // A chain card that is Purist - Caster lowers a fallback (Jayce's chain).
                    let want = if *card == PURIST_CASTER && !row {
                        Some("Two spells, close cooldowns · haste 100 / 160".to_string())
                    } else {
                        alone.clone()
                    };
                    assert_eq!(s.goal_line(), want, "champion {c}, card {card}");
                    under_a_chain.insert(c);
                    if !row {
                        without_a_row.insert(c);
                    }
                }
            }
        }
        assert!(!under_a_chain.is_empty() && !without_a_row.is_empty());
    }

    #[test]
    fn on_the_shipped_list_every_champion_has_an_archmage_goal() {
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let archmage = styles.style("archmage-loop").unwrap();
        // The fallback is for a spell loop with Archmage in its core: the list has the one.
        let loops = styles.styles.iter().filter(|s| matches!(s.goal, Some(Goal::SpellLoop { .. })));
        let loops: Vec<&str> = loops.map(|s| s.id.as_str()).collect();
        assert_eq!((loops, archmage.core.contains(&ARCHMAGE)), (vec!["archmage-loop"], true));
        let b = Build { ranks: [0; 4], ..build(100.0) };
        let (mut with_row, mut without) = (0, 0);
        for &c in styles.champions.keys() {
            let line = |picks: &[i64]| scene(&pack, &styles, c, picks, Some(&b)).goal_line();
            if archmage.targets.contains_key(&c) {
                assert!(line(&[ARCHMAGE]).is_some(), "champion {c}");
                with_row += 1;
                continue;
            }
            let fallback = Some("Two spells, close cooldowns · haste 100 / 220");
            assert_eq!(line(&[ARCHMAGE]).as_deref(), fallback, "champion {c}");
            let purist = Some("Two spells, close cooldowns · haste 100 / 160");
            assert_eq!(line(&[ARCHMAGE, PURIST_CASTER]).as_deref(), purist, "champion {c}");
            without += 1;
        }
        // Every champion is one or the other, and both kinds are on the list (97 and 76 when this
        // was written; a data build moves them).
        assert_eq!(with_row + without, styles.champions.len());
        assert!(with_row > 0 && without > 0, "{with_row} with a row, {without} without");
    }

    #[test]
    fn ryze_who_has_no_loop_target_gets_the_fallback_once_he_picks_archmage() {
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        const RYZE: i64 = 13;
        // His passive resets cooldowns (a hand edit), so the list has no loop maths for him.
        assert!(!styles.style("archmage-loop").unwrap().targets.contains_key(&RYZE));
        // Phenomenal Evil, Back To Basics and Witchful Thinking picked, then Archmage.
        let b = build(100.0);
        // Offered: a D tier, a trap or a chain of his holding Archmage gives another note or none,
        // and then there's nothing to check (the shipped walk is the guard).
        let offered = scene(&pack, &styles, RYZE, &[1390, 1004, 1097], Some(&b)).note(ARCHMAGE);
        if let Some(n @ Note::Unlocks { .. }) = offered {
            assert_eq!(n.text(), "Unlocks Archmage loop · haste 220");
        }
        let line = |picks: &[i64]| scene(&pack, &styles, RYZE, picks, Some(&b)).goal_line();
        let picked = line(&[1390, 1004, 1097, ARCHMAGE]);
        assert_eq!(picked.as_deref(), Some("Two spells, close cooldowns · haste 100 / 220"));
        let purist = line(&[1390, PURIST_CASTER, 1097, ARCHMAGE]);
        assert_eq!(purist.as_deref(), Some("Two spells, close cooldowns · haste 100 / 160"));
    }

    #[test]
    fn on_the_shipped_list_an_offered_archmage_says_the_target_its_goal_shows_once_picked() {
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let archmage = styles.style("archmage-loop").unwrap();
        let b = build(100.0);
        let (mut with_row, mut without) = (0, 0);
        for &c in styles.champions.keys() {
            // A D tier or a trap gives no unlock note, and a chain of yours with Archmage in its core
            // (none today) would unlock first: nothing to check there.
            let note = scene(&pack, &styles, c, &[], Some(&b)).note(ARCHMAGE);
            let Some(Note::Unlocks { style, target, .. }) = note else { continue };
            if style != archmage.name {
                continue;
            }
            let goal =
                scene(&pack, &styles, c, &[ARCHMAGE], Some(&b)).goal().map(|g| ("haste".to_string(), g.3));
            assert_eq!(target, goal, "champion {c}");
            if archmage.targets.contains_key(&c) {
                with_row += 1;
            } else {
                without += 1;
            }
        }
        // Both kinds seen (a data build moves the counts).
        assert!(with_row > 0 && without > 0, "{with_row} with a row, {without} without");
    }

    #[test]
    fn above_the_cards_the_shipped_archmage_loop_reads_its_name_and_play_then_its_goal() {
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let archmage = styles.style("archmage-loop").unwrap();
        let picks = [archmage.core[0]];
        // Q at rank 1 and W at rank 2, 100 haste: half of each base cooldown.
        let b = ranked(100.0, [1, 2, 0, 0]);
        // The play line is the list's to word; it still starts by saying what to cast.
        assert!(archmage.play.starts_with("Alternate your two loop spells; "), "{:?}", archmage.play);
        let play = format!("Archmage loop: {}", archmage.play);
        let play = play.as_str();
        // Xin Zhao (5) holds Q at rank 1 for 185 (260 maxed); Annie (1) has no hold (260).
        for (champion, goal) in [
            (5, "Keep Q at rank 1 · haste 100 / 185 (260 maxed) · Q 3.5 s, W 5.5 s"),
            (1, "haste 100 / 260 · Q 2.0 s, W 3.5 s"),
        ] {
            let s = scene(&pack, &styles, champion, &picks, Some(&b));
            assert_eq!(s.under(), vec![play, goal], "champion {champion}");
        }
        // A style with no goal: its one line.
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let w = scene(&pack, &styles, 62, &[1002], Some(&b));
        assert_eq!(w.under(), vec!["Waltz Wukong: Dash in, waltz out."]);
    }

    /// The pick block's spot in the tests: the default tracker's at 1080p, and a mask under it.
    const AT: PickAt =
        PickAt { left: 34.0, top: 480.0, col: 300.0, mask: Rect { x: -12, y: 380, w: 387, h: 347 } };

    /// The goal's line above the cards, put back together from the pick block's parts: the hold, the
    /// progress row, "(… maxed)" and the cooldowns.
    fn rebuilt(block: &PickBlock) -> String {
        let c = block.combo.as_ref().expect("a tracker");
        let Some(Track::Stat { label, now, target, .. }) = &c.track else { panic!("{:?}", c.track) };
        let mut line = format!("{label} {now} / {target}");
        if let Some(maxed) = &block.maxed {
            line = format!("{line} {maxed}");
        }
        if let Some(hold) = &c.condition {
            line = format!("{hold} · {line}");
        }
        if !block.cooldowns.is_empty() {
            line = format!("{line} · {}", block.cooldowns.join(", "));
        }
        line
    }

    #[test]
    fn the_pick_block_s_goal_parts_make_the_line_above_the_cards() {
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let archmage = styles.style("archmage-loop").unwrap();
        let (picks, b) = ([archmage.core[0]], ranked(100.0, [1, 2, 0, 0]));
        for (champion, maxed) in [(5, Some("(260 maxed)")), (1, None)] {
            let s = scene(&pack, &styles, champion, &picks, Some(&b));
            let block = s.pick_block(AT, None, true);
            assert_eq!(block.maxed.as_deref(), maxed, "champion {champion}");
            assert_eq!(block.cooldowns.len(), 2, "champion {champion}: Q and W, each whole");
            assert_eq!(rebuilt(&block), s.under()[1], "champion {champion}");
        }
        let (pack, styles) = (sample_pack(), held(&[("W", 1)], 75.0));
        let b = build(85.0);
        let s = scene(&pack, &styles, 1, &[1001], Some(&b));
        let block = s.pick_block(AT, None, true);
        assert_eq!(block.maxed.as_deref(), Some("(135 maxed)"));
        assert_eq!(block.cooldowns, vec!["Q 2.2 s", "W 7.6 s"]);
        assert_eq!(rebuilt(&block), "Keep W at rank 1 · haste 85 / 75 (135 maxed) · Q 2.2 s, W 7.6 s");
        assert_eq!(rebuilt(&block), s.under()[1]);
        // A style with no goal has no parts.
        let plain = sample_styles(1);
        let block = scene(&pack, &plain, 62, &[1002], Some(&b)).pick_block(AT, None, true);
        assert_eq!((block.maxed, block.cooldowns), (None, Vec::<String>::new()));
    }

    #[test]
    fn a_champion_the_list_gives_no_loop_target_gets_the_fallback_and_its_tip() {
        let (pack, styles) = (sample_pack(), archmage_styles());
        let b = build(85.0);
        let line = |champion, picks: &[i64]| scene(&pack, &styles, champion, picks, Some(&b)).goal_line();
        assert_eq!(line(62, &[1001]).as_deref(), Some("Two spells, close cooldowns · haste 85 / 220"));
        // Purist - Caster picked, in either order (only picks count: `Scene.picks`).
        let purist = Some("Two spells, close cooldowns · haste 85 / 160");
        assert_eq!(line(62, &[1001, PURIST_CASTER]).as_deref(), purist);
        assert_eq!(line(62, &[PURIST_CASTER, 1001]).as_deref(), purist);
        // A champion the list doesn't have is one without a row.
        assert_eq!(line(999, &[1001]).as_deref(), Some("Two spells, close cooldowns · haste 85 / 220"));
        // A champion with a row keeps it, held or not, with no tip.
        assert_eq!(line(1, &[1001, PURIST_CASTER]).as_deref(), Some("haste 85 / 135"));
        // The tip is the condition; an offer that adds haste says the numbers; dead, the title.
        let w = scene(&pack, &styles, 62, &[1001], Some(&b));
        assert_eq!(w.hold_line(&styles.styles[0]).as_deref(), Some(LOOP_TIP));
        assert_eq!(w.note(1003).unwrap().text(), "+60 haste → 145 / 220");
        let dead = Build { dead: true, ..build(85.0) };
        let title = scene(&pack, &styles, 62, &[1001], Some(&dead)).dead().unwrap().title;
        assert_eq!(title, "Missile loop · Two spells, close cooldowns · haste 85 / 220");
    }

    #[test]
    fn only_a_loop_with_archmage_in_its_core_falls_back() {
        let pack = sample_pack();
        let b = build(85.0);
        // Missile loop as the fixture has it: no Archmage in its core, so no fallback.
        let plain = sample_styles(1);
        assert_eq!(scene(&pack, &plain, 62, &[1001], Some(&b)).goal_line(), None);
        assert_eq!(scene(&pack, &plain, 62, &[1001], Some(&b)).hold_line(&plain.styles[0]), None);
        // A stat goal without a row keeps its own target, with no tip.
        let mut stat = archmage_styles();
        stat.styles[0].goal = Some(Goal::Stat { stat: "haste".into(), target: 300.0 });
        stat.styles[0].targets.clear();
        let line = scene(&pack, &stat, 62, &[1001, PURIST_CASTER], Some(&b)).goal_line();
        assert_eq!(line.as_deref(), Some("haste 85 / 300"));
        // A stat goal with a row takes the row.
        let mut stat = archmage_styles();
        stat.styles[0].goal = Some(Goal::Stat { stat: "haste".into(), target: 300.0 });
        let line = scene(&pack, &stat, 1, &[1001], Some(&b)).goal_line();
        assert_eq!(line.as_deref(), Some("haste 85 / 135"));
    }

    #[test]
    fn a_fallback_s_tip_leads_the_line_above_the_cards_and_the_pick_block() {
        let (pack, styles) = (sample_pack(), archmage_styles());
        let b = build(85.0);
        let s = scene(&pack, &styles, 62, &[1001], Some(&b));
        // No row names the spells, so no cooldowns follow the numbers.
        assert_eq!(s.under()[1], "Two spells, close cooldowns · haste 85 / 220");
        let block = s.pick_block(AT, None, true);
        assert_eq!((block.maxed.as_deref(), block.cooldowns.len()), (None, 0));
        assert_eq!(rebuilt(&block), s.under()[1], "the pick block says the same");
    }

    #[test]
    fn the_pick_block_is_the_compact_tracker_with_the_plan_under_it() {
        let (pack, styles) = (sample_pack(), held(&[("W", 1)], 75.0));
        let b = build(85.0);
        let s = scene(&pack, &styles, 1, &[1001], Some(&b));
        let block = s.pick_block(AT, None, true);
        assert_eq!((block.at, block.fresh, &block.why), (AT, true, &None));
        assert_eq!(block.plan.as_deref(), Some("Alternate Q and W."));
        assert_eq!(block.combo, Combo::at_pick(&s, true));
        let c = block.combo.unwrap();
        assert_eq!(
            (c.title.as_str(), c.expanded, c.condition.as_deref()),
            ("Missile loop", false, Some("Keep W at rank 1"))
        );
        let stat = Track::Stat {
            label: "haste".into(),
            now: "85".into(),
            target: "75".into(),
            progress: Progress::Reached,
        };
        assert_eq!(c.track, Some(stat));
        assert_eq!(block.at.mask, Rect { x: -12, y: 380, w: 387, h: 347 }, "the decision's, as it came");
    }

    #[test]
    fn the_plan_is_the_play_line_in_the_block_and_above_the_cards() {
        let (pack, mut styles) = (sample_pack(), sample_styles(1));
        let b = build(85.0);
        let w = scene(&pack, &styles, 62, &[1002], Some(&b));
        assert_eq!(w.plan_line(w.active().unwrap()), Some("Dash in, waltz out."));
        assert_eq!(w.under(), vec!["Waltz Wukong: Dash in, waltz out."]);
        // A champion's own style: its line shows once, as the plan, not as the tracker's tip too.
        let block = w.pick_block(AT, None, true);
        assert_eq!(block.plan.as_deref(), Some("Dash in, waltz out."));
        assert_eq!(block.combo.unwrap().tip, None);
        // One line of words in the block, as the tip is; above the cards as written, as before.
        styles.styles[1].play = "Grow huge;\nwith AP,\n\n  Q reaches far".into();
        let w = scene(&pack, &styles, 62, &[1002], Some(&b));
        assert_eq!(w.pick_block(AT, None, true).plan.as_deref(), Some("Grow huge; with AP, Q reaches far"));
        assert_eq!(w.under(), vec!["Waltz Wukong: Grow huge;\nwith AP,\n\n  Q reaches far"]);
        // No play line: the tracker's "needs …" row lists what's left, so the block has no plan.
        styles.styles[1].play = "  ".into();
        let w = scene(&pack, &styles, 62, &[1002], Some(&b));
        assert_eq!(w.plan_line(w.active().unwrap()), None);
        assert_eq!(w.under(), vec!["Waltz Wukong: Shield Bash"]);
        let block = w.pick_block(AT, None, true);
        let needs = Track::Needs { picks: vec!["Shield Bash".into()], progress: Progress::Near };
        assert_eq!((block.plan, block.combo.and_then(|c| c.track)), (None, Some(needs)), "the members once");
    }

    #[test]
    fn the_why_in_the_pick_block_is_named_unless_it_is_the_tracker_s_style() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(85.0);
        let text = "Each waltz strike stacks.";
        let why = |id: &str, name: &str| Why { id: id.into(), name: name.into(), why: text.into() };
        let named = |name: Option<&str>| Some(PickWhy { named: name.map(String::from), text: text.into() });
        let w = scene(&pack, &styles, 62, &[1002], Some(&b));
        let own = why("waltz-wukong", "Waltz Wukong");
        assert_eq!(w.pick_block(AT, Some(&own), true).why, named(None), "the block's own style");
        let other = why("missile-loop", "Missile loop");
        assert_eq!(w.pick_block(AT, Some(&other), true).why, named(Some("Missile loop")));
        let alike = why("auto-wukong-waltz", "Waltz Wukong");
        assert_eq!(
            w.pick_block(AT, Some(&alike), true).why,
            named(Some("Waltz Wukong")),
            "by id, not by name"
        );
        // No style started: no tracker, so the why stands alone, named.
        let none = scene(&pack, &styles, 62, &[], Some(&b)).pick_block(AT, Some(&own), true);
        assert_eq!((none.combo, none.plan, none.why), (None, None, named(Some("Waltz Wukong"))));
        // No answer from the game this game: no tracker either.
        let unknown = scene(&pack, &styles, 62, &[1002], None).pick_block(AT, Some(&own), false);
        assert_eq!((unknown.combo, unknown.plan, unknown.why), (None, None, named(Some("Waltz Wukong"))));
    }

    #[test]
    fn under_a_chain_the_block_is_the_chain_s_with_the_loop_s_goal() {
        let (pack, mut styles) = (sample_pack(), with_chain());
        styles.styles[0].targets.get_mut(&1).unwrap().hold =
            Some(Hold { ranks: BTreeMap::from([("W".to_string(), 1)]), value: 75.0 });
        styles.styles[2].play = "Waltz in, bash out.".into();
        let b = build(85.0);
        let s = scene(&pack, &styles, 1, &[1001, 1002], Some(&b));
        let why = |id: &str, name: &str| Why { id: id.into(), name: name.into(), why: "It adds up.".into() };
        let chain = why("auto-annie-waltz", "Waltz chain");
        let block = s.pick_block(AT, Some(&chain), true);
        // The tracker's style is the chain: its title and its plan, and its own why unnamed.
        let c = block.combo.clone().expect("a tracker");
        assert_eq!((c.title.as_str(), block.plan.as_deref()), ("Waltz chain", Some("Waltz in, bash out.")));
        assert_eq!(block.why, Some(PickWhy { named: None, text: "It adds up.".into() }));
        let looped = s.pick_block(AT, Some(&why("missile-loop", "Missile loop")), true);
        assert_eq!(looped.why.and_then(|w| w.named).as_deref(), Some("Missile loop"), "the loop's, named");
        // The goal's parts are the loop's held under it: its numbers, its hold, its max and cooldowns.
        let stat = Track::Stat {
            label: "haste".into(),
            now: "85".into(),
            target: "75".into(),
            progress: Progress::Reached,
        };
        assert_eq!((c.track, c.condition.as_deref()), (Some(stat), Some("Keep W at rank 1")));
        assert_eq!(block.maxed.as_deref(), Some("(135 maxed)"));
        assert_eq!(block.cooldowns, vec!["Q 2.2 s", "W 7.6 s"]);
        assert_eq!(rebuilt(&block), s.under()[1], "the line above the cards, from the same parts");
    }

    #[test]
    fn on_a_kept_build_the_block_keeps_its_icons_destiny_and_hold_and_empties_the_progress_row() {
        let (pack, mut styles) = (sample_pack(), held(&[("W", 1)], 75.0));
        styles.items.insert(3089, "Rabadon's Deathcap".into());
        styles.champions.get_mut(&1).unwrap().wod = vec![3089];
        let b = build(85.0);
        let picks = [1001, WEAPON_OF_DESTINY];
        let s = scene(&pack, &styles, 1, &picks, Some(&b));
        let (fresh, kept) = (s.pick_block(AT, None, true), s.pick_block(AT, None, false));
        let (now, old) = (fresh.combo.clone().unwrap(), kept.combo.clone().unwrap());
        let ids: Vec<i64> = old.items.iter().map(|i| i.id).collect();
        assert_eq!(
            (ids, old.destiny, old.condition.as_deref()),
            (vec![3089, 3118], true, Some("Keep W at rank 1"))
        );
        assert_eq!((&old.items, old.destiny, &old.condition), (&now.items, now.destiny, &now.condition));
        // The row stays where it was, with nothing on it.
        let Some(Track::Stat { progress, .. }) = now.track else { panic!("{:?}", now.track) };
        let empty = Track::Stat { label: String::new(), now: String::new(), target: String::new(), progress };
        assert_eq!(old.track, Some(empty));
        assert_eq!(Combo { track: now.track.clone(), ..old }, now, "nothing else changes");
        assert_eq!((kept.fresh, &kept.maxed, kept.cooldowns.len()), (false, &None, 0));
        assert_eq!((fresh.maxed.as_deref(), fresh.cooldowns.len()), (Some("(135 maxed)"), 2));
        assert_eq!((kept.plan, kept.at), (fresh.plan, fresh.at));
    }

    #[test]
    fn the_chain_count_is_the_active_style_s_members_held_never_over_full() {
        let (pack, mut styles) = (sample_pack(), sample_styles(1));
        styles.styles[1].support.push(1003); // Waltz Wukong: three members, full 2
        let count = |picks: &[i64]| scene(&pack, &styles, 62, picks, None).chain_count();
        let of = |picked| Some(ChainCount { picked, full: 2 });
        assert_eq!((count(&[]), count(&[1003])), (None, None), "no style started");
        assert_eq!(count(&[1002]), of(1), "from the picks, without an answer from the game");
        assert_eq!(count(&[1002, 1004, 1003]), of(2), "never over full");
        // A member picked twice counts twice, as the card's "Builds X (n of full)" counts it.
        assert_eq!(count(&[1002, 1002]), of(2));
        let w = scene(&pack, &styles, 62, &[1002], None);
        assert_eq!(w.note(1004).unwrap().text(), "Builds Waltz Wukong (2 of 2)", "the offer makes it 2");
        // The active style's: the chain with two members picked, not the loop with one.
        let (pack, styles) = (sample_pack(), with_chain());
        let s = scene(&pack, &styles, 1, &[1001, 1002, 1004], None);
        assert_eq!(s.active().map(|s| s.name.as_str()), Some("Waltz chain"));
        assert_eq!(s.chain_count(), of(2));
    }

    #[test]
    fn the_pick_block_counts_the_tracker_s_chain_and_a_kept_build_keeps_it() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(85.0);
        let w = scene(&pack, &styles, 62, &[1002], Some(&b));
        let one = Some(ChainCount { picked: 1, full: 2 });
        assert_eq!(w.pick_block(AT, None, true).count, one);
        assert_eq!(w.pick_block(AT, None, false).count, one, "from your picks, not the game");
        assert_eq!(w.pick_block(AT, None, true).count, w.chain_count(), "one count");
        // Only with a tracker: no style started, or no answer from the game this game.
        assert_eq!(scene(&pack, &styles, 62, &[], Some(&b)).pick_block(AT, None, true).count, None);
        let unknown = scene(&pack, &styles, 62, &[1002], None);
        assert_eq!((unknown.chain_count(), unknown.pick_block(AT, None, false).count), (one, None));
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
            .flat_map(|c| {
                c.builds.iter().flat_map(|b| &b.starters).chain(c.starts.iter().flat_map(|s| &s.items))
            })
            .map(|id| base_item(*id))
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

    /// A Weapon of Destiny candidate as the list writes it: `id` with its win rate in basis points,
    /// AramHex's most built (`built`), AramMeta's best (`best`), or both.
    fn candidate(id: i64, rate: Option<u16>, built: bool, best: bool) -> DestinyItem {
        DestinyItem { id, rate, built, best }
    }

    /// `destined()` with Annie's Destiny candidates `list` (her `wod` stays Rabadon's, Malignance).
    fn candidates(list: Vec<DestinyItem>) -> StylePack {
        let mut styles = destined();
        styles.champions.get_mut(&1).unwrap().destiny = list;
        styles
    }

    /// The candidates' ids and rates, in order.
    fn chosen(choices: &[DestinyChoice]) -> Vec<(i64, Option<u16>)> {
        choices.iter().map(|c| (c.item.id, c.rate)).collect()
    }

    #[test]
    fn destiny_choices_keep_as_many_candidates_as_the_list_does() {
        // One more named, flagged, distinct candidate than a list keeps, set past the loader's cut.
        let ids: Vec<i64> = destined().items.keys().copied().take(MAX_DESTINY + 1).collect();
        assert_eq!(ids.len(), MAX_DESTINY + 1, "the fixture names enough items");
        let styles = candidates(ids.iter().map(|&id| candidate(id, Some(5000), false, true)).collect());
        let (pack, none) = (sample_pack(), owning(&[]));
        let choices = scene(&pack, &styles, 1, &WOD, Some(&none)).destiny_choices();
        let shown: Vec<i64> = choices.iter().map(|c| c.item.id).collect();
        assert_eq!(shown, ids[..MAX_DESTINY], "as many as the list keeps");
        let (loaded, _) = StylePack::from_json(&styles.to_json()).unwrap();
        let kept: Vec<i64> = loaded.champions[&1].destiny.iter().map(|d| d.id).collect();
        assert_eq!(kept, shown, "the loader keeps the same ones");
    }

    #[test]
    fn the_destiny_choices_are_the_list_s_built_then_best_each_with_its_rate() {
        let pack = sample_pack();
        let none = owning(&[]);
        let two =
            candidates(vec![candidate(3089, Some(5290), true, false), candidate(3118, None, false, true)]);
        assert_eq!(
            scene(&pack, &two, 1, &WOD, Some(&none)).destiny_choices(),
            vec![
                DestinyChoice {
                    item: Item { id: 3089, name: "Rabadon's Deathcap".into() },
                    rate: Some(5290)
                },
                DestinyChoice { item: Item { id: 3118, name: "Malignance".into() }, rate: None },
            ]
        );
        let agree = candidates(vec![candidate(3089, Some(5290), true, true)]);
        let annie = scene(&pack, &agree, 1, &WOD, Some(&none));
        assert_eq!(chosen(&annie.destiny_choices()), vec![(3089, Some(5290))], "both lists agree: one");
        let twice = candidates(vec![
            candidate(3089, Some(5290), true, false),
            candidate(3089, Some(5100), false, true),
        ]);
        let annie = scene(&pack, &twice, 1, &WOD, Some(&none));
        assert_eq!(chosen(&annie.destiny_choices()), vec![(3089, Some(5290))], "the same item once");
        let unnamed = candidates(vec![
            candidate(9999, Some(5000), true, false),
            candidate(3118, Some(5140), false, true),
        ]);
        let annie = scene(&pack, &unnamed, 1, &WOD, Some(&none));
        assert_eq!(
            chosen(&annie.destiny_choices()),
            vec![(3118, Some(5140))],
            "an item with no name is left out"
        );
        let three = candidates(vec![
            candidate(3089, Some(5290), true, false),
            candidate(3118, Some(5140), false, true),
            candidate(3157, Some(5000), false, true),
        ]);
        let annie = scene(&pack, &three, 1, &WOD, Some(&none));
        let all = [(3089, Some(5290)), (3118, Some(5140)), (3157, Some(5000))];
        assert_eq!(chosen(&annie.destiny_choices()), all[..MAX_DESTINY.min(3)], "as many as the list keeps");
        let before = destined();
        let annie = scene(&pack, &before, 1, &WOD, Some(&none));
        assert_eq!(
            chosen(&annie.destiny_choices()),
            vec![(3089, None)],
            "a list from before them: wod's first"
        );
        let nobody = scene(&pack, &two, 999, &WOD, Some(&none));
        assert_eq!(nobody.destiny_choices(), vec![], "a champion the list doesn't know");
    }

    #[test]
    fn destiny_items_follow_today_s_destiny_rule() {
        let pack = sample_pack();
        let two =
            candidates(vec![candidate(3089, Some(5290), true, false), candidate(3118, None, false, true)]);
        let none = owning(&[]);
        let unpicked = scene(&pack, &two, 1, &[], Some(&none));
        assert_eq!((unpicked.destiny(), unpicked.destiny_items()), (None, vec![]), "not picked");
        let picked = scene(&pack, &two, 1, &WOD, Some(&none));
        assert_eq!(picked.destiny(), Some(3089));
        assert_eq!(chosen(&picked.destiny_items()), vec![(3089, Some(5290)), (3118, None)]);
        let zhonyas = owning(&[3157]);
        let done = scene(&pack, &two, 1, &WOD, Some(&zhonyas));
        assert_eq!((done.destiny(), done.destiny_items()), (None, vec![]), "a finished item owned");
    }

    #[test]
    fn destiny_reads_the_candidates_first_and_wod_only_without_them() {
        let pack = sample_pack();
        let none = owning(&[]);
        let mut best_only = candidates(vec![candidate(3118, Some(5140), false, true)]);
        best_only.champions.get_mut(&1).unwrap().wod.clear();
        let annie = scene(&pack, &best_only, 1, &WOD, Some(&none));
        assert_eq!(annie.destiny(), Some(3118), "AramMeta's best alone is the Destiny item");
        assert_eq!(chosen(&annie.destiny_items()), vec![(3118, Some(5140))]);
        assert!(annie.destiny_listed());
        let built = candidates(vec![candidate(3157, Some(5000), true, false)]);
        let annie = scene(&pack, &built, 1, &WOD, Some(&none));
        assert_eq!(annie.destiny(), Some(3157), "the candidates, not wod's Rabadon's");
        assert!(annie.destiny_listed());
        let unnamed = candidates(vec![
            candidate(9999, Some(5000), true, false),
            candidate(3118, Some(5140), false, true),
        ]);
        let annie = scene(&pack, &unnamed, 1, &WOD, Some(&none));
        assert_eq!(annie.destiny(), Some(3118), "the first the list names");
        assert!(annie.destiny_listed());
        let before = destined();
        let annie = scene(&pack, &before, 1, &WOD, Some(&none));
        assert_eq!(annie.destiny(), Some(3089), "a list from before them: wod's first");
        assert!(!annie.destiny_listed());
        assert!(
            !scene(&pack, &built, 999, &WOD, Some(&none)).destiny_listed(),
            "a champion the list doesn't know"
        );
    }

    #[test]
    fn the_first_item_line_is_the_one_the_data_writes() {
        assert_eq!(first_item_line("Stormsurge"), "First item: Stormsurge");
    }

    #[test]
    fn on_the_shipped_list_destiny_is_wod_s_first_wherever_there_is_one() {
        // The list's candidates lead with `wod[0]`, built (augur-data's `destiny_rules`), so reading
        // them first moves `destiny` only for a champion with AramMeta's best alone.
        let (shipped, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = sample_pack();
        let mut checked = 0;
        for (champion, data) in &shipped.champions {
            let Some(first) = data.wod.first().filter(|id| shipped.items.contains_key(*id)) else { continue };
            let annie = scene(&pack, &shipped, *champion, &WOD, None);
            assert_eq!(annie.destiny(), Some(*first), "champion {champion}");
            checked += 1;
        }
        assert!(checked > 100, "{checked} champions with a Weapon of Destiny item");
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
        assert_eq!(
            annie.dead(),
            Some(Dead { title: "Core build".into(), items: items.clone(), rows: vec![] })
        );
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
        // `wod` drives `destiny` here: with no candidates in the way.
        without.champions.values_mut().for_each(|d| {
            d.wod.clear();
            d.destiny.clear();
        });
        let mut with = without.clone();
        let finished: Vec<i64> = (shipped.item_gold.iter())
            .filter(|(id, gold)| **gold >= builds::FINISHED_GOLD && shipped.items.contains_key(*id))
            .map(|(id, _)| *id)
            .collect();
        let (mut steps, mut first, mut moved) = (0, 0, 0);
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
                            // Only `destiny` reads `wod`, and it's `None` here, so nothing else can differ
                            continue;
                        }
                        first += 1;
                        let rest = usual.iter().copied().filter(|i| i != destiny);
                        let expect: Vec<i64> = std::iter::once(*destiny).chain(rest).take(ITEMS).collect();
                        assert_eq!(on.items_left(), expect, "{}", at());
                        // The first row leads with it too, a style's row or a path's.
                        let lead = on.rows().first().map(|r| r.items.first().map(|i| i.item.id));
                        assert!(lead.is_none_or(|id| id == Some(*destiny)), "{}: row 1 leads {lead:?}", at());
                        let data = &with.champions[champion];
                        let paths = |s: &Scene| s.shown_rows().paths;
                        let lean = |s: &Scene| s.shown_rows().lean;
                        if on.active().is_some()
                            || data.builds.len() < 2
                            || (paths(&on) == paths(&off) && lean(&on) == lean(&off))
                        {
                            assert_eq!(on.dead().map(|d| d.title), title, "{}", at());
                        } else {
                            // The title follows the rows, which Weapon of Destiny's item moved.
                            moved += 1;
                            let families: Vec<_> = paths(&on)
                                .iter()
                                .flatten()
                                .map(|p| builds::family_of(&data.builds, p))
                                .collect();
                            let want = match (lean(&on), families.split_first()) {
                                (Some(f), _) => format!("{} build", builds::family_name(f)),
                                (None, Some((Some(f), rest))) if rest.iter().all(|g| *g == Some(*f)) => {
                                    format!("{} build", builds::family_name(*f))
                                }
                                _ => CORE_BUILD.to_string(),
                            };
                            assert_eq!(on.dead().map(|d| d.title), Some(want), "{}", at());
                        }
                    }
                }
            }
        }
        assert!(
            steps > 8_000 && first > 2_000 && moved > 0,
            "{steps} steps, {first} with the destiny item first, {moved} with other rows for it"
        );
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

    // Item paths. builds::fixtures::styles: Jinx (222) has one build and three paths (Yun Tal → Runaan's
    // → IE +3.4, The Collector → Runaan's → IE +2.5, The Collector → IE → Lord Dominik's +1.2), and 4th
    // items IE, Hexoptics, Mortal Reminder, Lord Dominik's. Urgot (6): Tank and AD builds, a tank path
    // (Heartsteel → Warmog's → Bloodmail +5.9) and a bruiser one (Heartsteel → Titanic → Black Cleaver
    // +3.0). Ahri (103): one AP build, two paths. Trundle (48): three builds, no paths.

    /// Dead, owning `items`.
    fn dead_owning(items: &[i64]) -> Build {
        Build { dead: true, ..owning(items) }
    }

    /// Each row's item ids and lift.
    fn shape(rows: &[PathRow]) -> Vec<(Vec<i64>, Option<i16>)> {
        rows.iter().map(|r| (r.items.iter().map(|i| i.item.id).collect(), r.lift)).collect()
    }

    #[test]
    fn jinx_starts_on_yun_tal_and_after_the_collector_its_path_leads_and_yun_tal_is_gone() {
        let (pack, styles) = (sample_pack(), fixtures::styles());
        let none = dead_owning(&[]);
        let jinx = scene(&pack, &styles, 222, &[], Some(&none));
        let dead = jinx.dead().unwrap();
        assert_eq!(
            shape(&dead.rows),
            vec![(vec![3032, 3085, 3031, 2523], Some(34)), (vec![6676, 3085, 3031, 2523], Some(25))]
        );
        assert_eq!((dead.title.as_str(), dead.items), ("Core build", vec![3032, 3085, 3031, 2523]));
        assert_eq!(dead.rows[0].items[0].item.name, "Yun Tal Wildarrows");
        let collector = dead_owning(&[6676]);
        let dead = scene(&pack, &styles, 222, &[], Some(&collector)).dead().unwrap();
        assert_eq!(
            shape(&dead.rows),
            vec![(vec![3085, 3031, 2523], Some(25)), (vec![3031, 3036, 2523], Some(12))],
            "The Collector owned: gone"
        );
        assert_eq!(dead.items, vec![3085, 3031, 2523], "the first row's items you don't own");
    }

    #[test]
    fn urgot_goes_tank_or_bruiser_by_what_he_owns() {
        let (pack, styles) = (sample_pack(), fixtures::styles());
        let none = dead_owning(&[]);
        let dead = scene(&pack, &styles, 6, &[], Some(&none)).dead().unwrap();
        assert_eq!(dead.title, "Core build", "the tank row and the bruiser row: two builds");
        assert_eq!(shape(&dead.rows)[0], (vec![3084, 3083, 2501, 6665], Some(59)));
        let cleaver = dead_owning(&[3084, 3071]);
        let dead = scene(&pack, &styles, 6, &[], Some(&cleaver)).dead().unwrap();
        assert_eq!(dead.title, "Core build", "the bruiser row first, the tank one after");
        assert_eq!(
            shape(&dead.rows),
            vec![(vec![3748, 6665], Some(30)), (vec![3083, 2501, 6665], Some(59))],
            "only the bruiser path fits; the tank path is still the other"
        );
    }

    /// What the rows cost a pass, on the biggest shape the list has: three builds of 46 lean cards, ten
    /// paths, six picks, two items owned. Run it with `--ignored`; it prints µs a pass (a debug build).
    #[test]
    #[ignore]
    fn the_rows_cost_little_a_pass() {
        let pack = sample_pack();
        let mut styles = fixtures::styles();
        let urgot = styles.champions.get_mut(&6).unwrap();
        let mut third = urgot.builds[1].clone();
        third.family = crate::styles::Family::Ap;
        urgot.builds.push(third);
        for (k, b) in urgot.builds.iter_mut().enumerate() {
            b.cards = (0..46).map(|i| 20_000 + 100 * k as i64 + i).collect();
        }
        let thirds = [3071, 2501, 3083, 6333, 2502, 6665, 3053, 3065, 3075, 2517];
        urgot.paths = (0..10).map(|i| fixtures::path([3084, 3748, thirds[i]], 50 - i as i16)).collect();
        let picks = [20_000, 20_001, 20_100, 1001, 1002, 1003];
        let b = dead_owning(&[3084, 3748]);
        let s = scene(&pack, &styles, 6, &picks, Some(&b));
        const ROUNDS: u32 = 20_000;
        let started = std::time::Instant::now();
        for _ in 0..ROUNDS {
            std::hint::black_box(s.shown_rows());
        }
        let each = started.elapsed().as_secs_f64() * 1e6 / f64::from(ROUNDS);
        println!("rows: {each:.1} µs a pass ({ROUNDS} rounds)");
        assert!(each <= 200.0, "{each:.1} µs a pass");
    }

    #[test]
    fn picks_that_lean_ad_put_urgot_s_best_ad_path_first_and_the_best_overall_second() {
        let (pack, styles) = (sample_pack(), fixtures::styles());
        let none = dead_owning(&[]);
        let rows = |picks: &[i64], b: &Build| shape(&scene(&pack, &styles, 6, picks, Some(b)).rows());
        let tank = (vec![3084, 3083, 2501, 6665], Some(59));
        let bruiser = (vec![3084, 3748, 3071, 6665], Some(30));
        assert_eq!(rows(&[], &none), vec![tank.clone(), bruiser.clone()], "no lean: today's rows");
        assert_eq!(
            rows(&[9002], &none),
            vec![bruiser.clone(), tank.clone()],
            "AD's first, the best overall second"
        );
        assert_eq!(
            rows(&[9001], &none),
            vec![tank.clone(), bruiser.clone()],
            "Tank's best is the best overall"
        );
        assert_eq!(rows(&[9001, 9002], &none), rows(&[], &none), "a tie: today's rows");
        let warmogs = dead_owning(&[3083]);
        assert_eq!(rows(&[9002], &warmogs), rows(&[], &warmogs), "no AD path fits Warmog's: today's rows");
        let lean = |picks: &[i64], b: &Build| scene(&pack, &styles, 6, picks, Some(b)).shown_rows().lean;
        assert_eq!(lean(&[9002], &none), Some(Family::Ad));
        assert_eq!(lean(&[9001], &none), None, "Tank's best is row 1 already: the lean moved nothing");
        assert_eq!((lean(&[], &none), lean(&[9002], &warmogs)), (None, None));
        let mut before = fixtures::styles();
        before.champions.get_mut(&6).unwrap().builds.iter_mut().for_each(|b| b.cards.clear());
        let old = scene(&pack, &before, 6, &[9002], Some(&none));
        assert_eq!(
            (shape(&old.rows()), old.shown_rows().lean),
            (rows(&[], &none), None),
            "a list from before"
        );
    }

    #[test]
    fn with_weapon_of_destiny_a_lean_s_row_leads_with_its_item() {
        let pack = sample_pack();
        let mut styles = fixtures::styles();
        styles.champions.get_mut(&6).unwrap().wod = vec![3748];
        let none = dead_owning(&[]);
        let rows = scene(&pack, &styles, 6, &[WEAPON_OF_DESTINY, 9002], Some(&none)).rows();
        assert_eq!(
            shape(&rows),
            vec![(vec![3748, 3084, 3071, 6665], Some(30)), (vec![3084, 3083, 2501, 6665], Some(59))],
            "Titanic Hydra moves up in the AD path; the best overall follows without it"
        );
    }

    #[test]
    fn a_lean_moves_the_best_overall_to_row_2_and_never_shows_a_path_twice() {
        let pack = sample_pack();
        let none = dead_owning(&[]);
        // Destiny on Titanic Hydra, a Tank lean: Tank's best is row 1 already, so row 2 stays the bruiser
        // path, not the tank path again without Destiny's item.
        let mut styles = fixtures::styles();
        styles.champions.get_mut(&6).unwrap().wod = vec![3748];
        let s = scene(&pack, &styles, 6, &[WEAPON_OF_DESTINY, 9001], Some(&none));
        assert_eq!(
            (shape(&s.rows()), s.shown_rows().lean),
            (vec![(vec![3748, 3083, 2501, 3084], Some(59)), (vec![3084, 3748, 3071, 6665], Some(30))], None)
        );
        // Three paths, an AD lean: row 2 is the best overall (Bloodmail), not the next (Unending Despair).
        let mut styles = fixtures::styles();
        styles.champions.get_mut(&6).unwrap().paths.insert(1, fixtures::path([3084, 3083, 2502], 40));
        let rows = scene(&pack, &styles, 6, &[9002], Some(&none)).rows();
        assert_eq!(
            shape(&rows),
            vec![(vec![3084, 3748, 3071, 6665], Some(30)), (vec![3084, 3083, 2501, 6665], Some(59))]
        );
    }

    #[test]
    fn after_a_lean_moves_row_1_a_best_path_that_leaves_the_same_items_gives_way_to_the_next() {
        // Owning Heartsteel and Titanic Hydra: the AD path (Black Cleaver, then Bloodmail 4th) and the best
        // path (Bloodmail, then Black Cleaver 4th) leave the same two to buy, so row 2 is the next path.
        let pack = sample_pack();
        let mut styles = fixtures::styles();
        let urgot = styles.champions.get_mut(&6).unwrap();
        urgot.paths = vec![
            fixtures::path([3084, 3748, 2501], 50),
            fixtures::path([3084, 3748, 3071], 40),
            fixtures::path([3084, 3748, 6333], 30),
        ];
        urgot.fourth = fixtures::fourth(&[(2501, 20), (3071, 10)]);
        let owned = dead_owning(&[3084, 3748]);
        let shown = |picks: &[i64]| scene(&pack, &styles, 6, picks, Some(&owned)).shown_rows();
        let ad = shown(&[9002]);
        assert_eq!(
            (shape(&ad.rows), ad.lean),
            (vec![(vec![3071, 2501], Some(40)), (vec![6333, 2501], Some(30))], Some(Family::Ad))
        );
        assert_eq!(
            shape(&shown(&[]).rows),
            vec![(vec![2501, 3071], Some(50)), (vec![6333, 2501], Some(30))],
            "without a lean the same rule gives way after the best path"
        );
    }

    #[test]
    fn a_lean_to_a_build_without_a_path_then_a_tie_keep_today_s_rows() {
        // A second build that owns no path: the first pick leans to it, the second to the other build,
        // two lean nowhere, and what he owns is on no path. Both paths are Tank's here, so AD owns none;
        // Sunfire and Thornmail are on no path.
        let pack = sample_pack();
        let mut styles = fixtures::styles();
        styles.champions.get_mut(&6).unwrap().paths =
            vec![fixtures::path([3084, 3083, 2501], 59), fixtures::path([3084, 3083, 2502], 40)];
        let off = dead_owning(&[3068, 3075]);
        let shown = |picks: &[i64]| scene(&pack, &styles, 6, picks, Some(&off)).shown_rows();
        let today = vec![(vec![3084, 3083, 2501, 6665], Some(59)), (vec![3084, 3083, 2502, 6665], Some(40))];
        assert_eq!(shape(&shown(&[]).rows), today, "owning only items on no path: the best two");
        for picks in [&[9002][..], &[9002, 9001], &[9002, 9001, 7001, 7002]] {
            let s = shown(picks);
            assert_eq!((shape(&s.rows), s.lean), (today.clone(), None), "{picks:?}");
        }
    }

    #[test]
    fn under_a_style_s_own_row_the_lean_changes_nothing_and_after_it_the_paths_follow_it() {
        let pack = sample_pack();
        let mut styles = fixtures::styles();
        let urgot = styles.champions[&6].clone();
        let wukong = styles.champions.get_mut(&62).unwrap();
        (wukong.builds, wukong.paths, wukong.fourth) = (urgot.builds, urgot.paths, urgot.fourth);
        let shown = |picks: &[i64], b: &Build| scene(&pack, &styles, 62, picks, Some(b)).shown_rows();
        let none = dead_owning(&[]);
        assert_eq!(shape(&shown(&[1002, 9002], &none).rows), shape(&shown(&[1002], &none).rows));
        assert_eq!(shown(&[1002, 9002], &none).lean, None, "the style's own row shows");
        let drive = dead_owning(&[4629]);
        assert_eq!(
            shape(&shown(&[1002, 9002], &drive).rows),
            vec![(vec![3084, 3748, 3071, 6665], Some(30)), (vec![3084, 3083, 2501, 6665], Some(59))],
            "its own items owned: the paths, AD's first"
        );
    }

    #[test]
    fn trundle_s_three_builds_lean_by_the_same_rule() {
        let pack = sample_pack();
        let mut styles = fixtures::styles();
        let ap = fixtures::path([4005, 3118, 6653], 20);
        let tank = fixtures::path([3084, 3083, 3065], 40);
        styles.champions.get_mut(&48).unwrap().paths = vec![tank, ap];
        let none = dead_owning(&[]);
        let first = |picks: &[i64]| scene(&pack, &styles, 48, picks, Some(&none)).shown_rows().paths[0];
        assert_eq!(first(&[]), Some(tank));
        assert_eq!(first(&[9003]), Some(ap), "AP's");
        assert_eq!(first(&[9003, 9001]), Some(tank), "a tie: today's");
        assert_eq!(first(&[9002]), Some(tank), "AD owns no path: today's");
    }

    #[test]
    fn a_lean_that_moves_row_1_names_its_build_in_the_title_and_the_tracker_follows_row_1() {
        let (pack, styles) = (sample_pack(), fixtures::styles());
        let none = dead_owning(&[]);
        let title = |picks: &[i64]| scene(&pack, &styles, 6, picks, Some(&none)).dead().unwrap().title;
        assert_eq!(title(&[]), "Core build", "a tank row and an AD row");
        assert_eq!(title(&[9002]), "AD build");
        assert_eq!(title(&[9001]), "Core build", "Tank's best leads anyway: the lean moved nothing");
        assert_eq!(title(&[9001, 9002]), "Core build", "a tie");
        let s = scene(&pack, &styles, 6, &[9002], Some(&none));
        let c = Combo::new(&s, true).unwrap();
        assert_eq!(c.title, "AD build");
        assert_eq!(c.items.iter().map(|i| i.id).collect::<Vec<_>>(), vec![3084, 3748, 3071, 6665], "row 1's");
        assert_eq!(s.dead().unwrap().items, vec![3084, 3748, 3071, 6665]);
    }

    #[test]
    fn the_leans_count_each_build_s_leaning_picks_and_name_the_build_that_moved_row_1() {
        let (pack, styles) = (sample_pack(), fixtures::styles());
        let none = dead_owning(&[]);
        let leans = |champion, picks: &[i64]| scene(&pack, &styles, champion, picks, Some(&none)).leans();
        let of = |counts: Vec<(Family, usize)>, led| Leans { counts, led };
        let (tank, ad) = (Family::Tank, Family::Ad);
        assert_eq!(leans(6, &[9002, 9004, 9001]), of(vec![(tank, 1), (ad, 2)], Some(ad)));
        assert_eq!(leans(6, &[9001]), of(vec![(tank, 1)], None), "Tank's best is row 1 already");
        assert_eq!(leans(6, &[9002, 9001]), of(vec![(tank, 1), (ad, 1)], None), "a tie");
        assert_eq!(leans(6, &[]), Leans::default());
        assert_eq!(leans(222, &[9002]), Leans::default(), "Jinx has one build");
        let mut destined = fixtures::styles();
        destined.champions.get_mut(&6).unwrap().builds[1].cards.push(WEAPON_OF_DESTINY);
        let s = scene(&pack, &destined, 6, &[WEAPON_OF_DESTINY], Some(&none));
        assert_eq!(s.leans(), Leans::default(), "Weapon of Destiny on AD's list isn't counted");
    }

    #[test]
    fn a_scene_counts_your_finished_items_off_every_path_and_nothing_without_paths() {
        let (pack, styles) = (sample_pack(), fixtures::styles());
        let off = |champion, owned: &[i64]| {
            scene(&pack, &styles, champion, &[], Some(&dead_owning(owned))).off_path()
        };
        assert_eq!(off(6, &[3068, 3075]), 2, "Sunfire and Thornmail: on none of Urgot's paths");
        assert_eq!(off(6, &[3068, 3083]), 0, "Warmog's is on one");
        assert_eq!(off(6, &[1031]), 0, "a component isn't finished");
        assert_eq!(off(6, &[]), 0);
        assert_eq!(off(48, &[3068]), 0, "Trundle has no paths");
    }

    #[test]
    fn ahri_has_one_build_so_her_title_stays_core_build() {
        let (pack, styles) = (sample_pack(), fixtures::styles());
        let none = dead_owning(&[]);
        let ahri = scene(&pack, &styles, 103, &[], Some(&none));
        assert_eq!(ahri.build_title(), "Core build");
        assert_eq!(
            shape(&ahri.rows()),
            vec![(vec![2503, 4645, 3089, 3135], Some(20)), (vec![3118, 4645, 3089, 3135], Some(8))]
        );
    }

    #[test]
    fn when_no_path_holds_all_you_own_the_paths_holding_the_most_of_it_count() {
        let (pack, styles) = (sample_pack(), fixtures::styles());
        let both = dead_owning(&[3032, 3036]);
        let rows = scene(&pack, &styles, 222, &[], Some(&both)).rows();
        assert_eq!(
            shape(&rows),
            vec![(vec![3085, 3031, 2523], Some(34)), (vec![6676, 3031, 2523], Some(12))],
            "Yun Tal and Lord Dominik's owned: gone"
        );
    }

    #[test]
    fn a_stacked_slot_counts_its_item_once() {
        let (pack, styles) = (sample_pack(), fixtures::styles());
        // Lord Dominik's twice: counted twice, the Collector path holding it would win alone.
        let stacked = dead_owning(&[3032, 3036, 3036, 2003, 2003]);
        let rows = scene(&pack, &styles, 222, &[], Some(&stacked)).rows();
        assert_eq!(shape(&rows)[0], (vec![3085, 3031, 2523], Some(34)), "one each: a tie, best lift");
    }

    #[test]
    fn a_second_row_that_would_repeat_the_first_gives_way_to_the_next_path_with_other_items() {
        let (pack, styles) = (sample_pack(), fixtures::styles());
        // Yun Tal and The Collector owned: the two best paths differ only in their first item, so both
        // are down to Runaan's, IE and Hexoptics. The next that fits, The Collector → IE → Lord
        // Dominik's, leaves other items: it takes row 2, dead or expanded.
        let both = dead_owning(&[3032, 6676]);
        let jinx = scene(&pack, &styles, 222, &[], Some(&both));
        let dead = jinx.dead().unwrap();
        assert_eq!(
            shape(&dead.rows),
            vec![(vec![3085, 3031, 2523], Some(34)), (vec![3031, 3036, 2523], Some(12))]
        );
        assert_eq!(dead.items, vec![3085, 3031, 2523], "the items to buy are the first row's, as before");
        assert_eq!(
            crate::combo::Combo::new(&jinx, true).unwrap().rows,
            dead.rows,
            "the overlay shows the same rows"
        );
    }

    #[test]
    fn the_path_after_a_repeat_is_the_next_fitting_one_else_the_next_one_with_other_items() {
        let pack = sample_pack();
        let both = dead_owning(&[3032, 6676]);
        let rows_with = |paths: &[([i64; 3], i16)]| {
            let mut styles = fixtures::styles();
            styles.champions.get_mut(&222).unwrap().paths =
                paths.iter().map(|&(items, lift)| fixtures::path(items, lift)).collect();
            shape(&scene(&pack, &styles, 222, &[], Some(&both)).rows())
        };
        let (yun_tal, collector) = (([3032, 3085, 3031], 34), ([6676, 3085, 3031], 25));
        let first = (vec![3085, 3031, 2523], Some(34));
        // No other path: one row.
        assert_eq!(rows_with(&[yun_tal, collector]), vec![first.clone()], "no other path");
        // A third that repeats them too is passed over for the next with other items.
        assert_eq!(
            rows_with(&[yun_tal, collector, ([6676, 3085, 3031], 20), ([6676, 3031, 3036], 12)]),
            vec![first.clone(), (vec![3031, 3036, 2523], Some(12))],
            "a third that repeats"
        );
        // No other path fits: the next path, as row 2 is chosen anyway.
        assert_eq!(
            rows_with(&[yun_tal, collector, ([3085, 3031, 3036], 20)]),
            vec![first.clone(), (vec![3085, 3031, 3036, 2523], Some(20))],
            "none other fits"
        );
        // A path that fits comes before one that doesn't, whatever their order in the list.
        assert_eq!(
            rows_with(&[yun_tal, collector, ([3085, 3031, 3036], 20), ([6676, 3031, 3036], 12)]),
            vec![first, (vec![3031, 3036, 2523], Some(12))],
            "fitting first"
        );
    }

    #[test]
    fn a_second_row_with_the_same_items_left_in_another_order_gives_way_and_other_items_still_show() {
        let pack = sample_pack();
        let both = dead_owning(&[3032, 6676]);
        let rows_with = |second: [i64; 3]| {
            let mut styles = fixtures::styles();
            styles.champions.get_mut(&222).unwrap().paths[1].items = second;
            shape(&scene(&pack, &styles, 222, &[], Some(&both)).rows())
        };
        // IE before Runaan's: the same three left, in another order. An "or" with the same items reads as
        // nothing new, so the next path takes row 2.
        assert_eq!(
            rows_with([6676, 3031, 3085]),
            vec![(vec![3085, 3031, 2523], Some(34)), (vec![3031, 3036, 2523], Some(12))]
        );
        // Runaan's first on both, then other items: not the same.
        assert_eq!(
            rows_with([6676, 3085, 3036]),
            vec![(vec![3085, 3031, 2523], Some(34)), (vec![3085, 3036, 3031], Some(25))]
        );
    }

    #[test]
    fn a_styles_row_with_the_same_items_left_as_the_path_under_it_gives_way_to_the_path() {
        let (pack, mut styles) = (sample_pack(), fixtures::styles());
        // Waltz Wukong's own item is Cosmic Drive, and his one path is Cosmic Drive then two the list
        // doesn't name: both rows would be Cosmic Drive. The path's row stays, with its ±.
        let wukong = styles.champions.get_mut(&62).unwrap();
        (wukong.paths, wukong.fourth) = (vec![fixtures::path([4629, 9902, 9903], 50)], vec![]);
        let none = dead_owning(&[]);
        let dead = scene(&pack, &styles, 62, &[1002], Some(&none)).dead().unwrap();
        assert_eq!(shape(&dead.rows), vec![(vec![4629], Some(50))], "the path's row, not the style's alone");
        assert_eq!((dead.title.as_str(), dead.items), ("Waltz Wukong", vec![4629]));
    }

    #[test]
    fn a_style_with_items_of_its_own_takes_the_first_row_and_the_best_path_the_second() {
        let pack = sample_pack();
        let mut styles = fixtures::styles();
        let jinx = styles.champions[&222].clone();
        let wukong = styles.champions.get_mut(&62).unwrap();
        (wukong.paths, wukong.fourth) = (jinx.paths, jinx.fourth);
        let none = dead_owning(&[]);
        let dead = scene(&pack, &styles, 62, &[1002], Some(&none)).dead().unwrap();
        assert_eq!(dead.title, "Waltz Wukong");
        assert_eq!(
            shape(&dead.rows),
            vec![(vec![4629], None), (vec![3032, 3085, 3031, 2523], Some(34))],
            "Cosmic Drive, his style's own, then the best path"
        );
        let paths = scene(&pack, &styles, 62, &[1002], Some(&none)).shown_rows().paths;
        assert_eq!(paths, [None, Some(fixtures::path([3032, 3085, 3031], 34))], "the style's row has none");
        assert_eq!(dead.items, vec![4629]);
        let drive = dead_owning(&[4629]);
        let dead = scene(&pack, &styles, 62, &[1002], Some(&drive)).dead().unwrap();
        assert_eq!(dead.title, "Waltz Wukong", "its items all owned: the paths, under its name");
        assert_eq!(
            shape(&dead.rows),
            vec![(vec![3032, 3085, 3031, 2523], Some(34)), (vec![6676, 3085, 3031, 2523], Some(25))]
        );
    }

    #[test]
    fn a_style_s_row_of_four_marks_its_4th_as_a_path_row_does() {
        let pack = sample_pack();
        let mut styles = fixtures::styles();
        let jinx = styles.champions[&222].clone();
        let wukong = styles.champions.get_mut(&62).unwrap();
        (wukong.paths, wukong.fourth, wukong.core_items) = (jinx.paths, jinx.fourth, vec![3118, 4005, 4628]);
        let rows = scene(&pack, &styles, 62, &[1002], Some(&dead_owning(&[]))).rows();
        let marks: Vec<(i64, bool)> = rows[0].items.iter().map(|i| (i.item.id, i.fourth)).collect();
        assert_eq!(
            marks,
            vec![(4629, false), (3118, false), (4005, false), (4628, true)],
            "Cosmic Drive, his style's own, then his core build"
        );
    }

    #[test]
    fn a_style_whose_own_items_are_all_owned_gives_the_first_row_to_the_best_path() {
        let pack = sample_pack();
        let mut styles = fixtures::styles();
        let jinx = styles.champions[&222].clone();
        let wukong = styles.champions.get_mut(&62).unwrap();
        (wukong.paths, wukong.fourth, wukong.core_items) = (jinx.paths, jinx.fourth, vec![3118]);
        let drive = dead_owning(&[4629]);
        let s = scene(&pack, &styles, 62, &[1002], Some(&drive));
        assert_eq!(s.items_left(), vec![3118], "Malignance, from his core build, is still left");
        let rows = s.rows();
        assert_eq!(shape(&rows)[0], (vec![3032, 3085, 3031, 2523], Some(34)), "the best path, measured");
        assert_eq!(s.dead().unwrap().title, "Waltz Wukong");
        assert_eq!(s.next_items(&s.shown_rows()), vec![3032, 3085, 3031, 2523], "the compact shows that row");
    }

    #[test]
    fn a_style_with_no_items_of_its_own_puts_the_best_path_first_under_its_title() {
        let pack = sample_pack();
        let mut styles = fixtures::styles();
        styles.styles[0].items.ap.clear();
        let ahri = styles.champions[&103].clone();
        let annie = styles.champions.get_mut(&1).unwrap();
        (annie.paths, annie.fourth) = (ahri.paths, ahri.fourth);
        let none = dead_owning(&[]);
        let dead = scene(&pack, &styles, 1, &[1001], Some(&none)).dead().unwrap();
        assert!(dead.title.starts_with("Missile loop"), "{}", dead.title);
        assert_eq!(
            shape(&dead.rows),
            vec![(vec![2503, 4645, 3089, 3135], Some(20)), (vec![3118, 4645, 3089, 3135], Some(8))]
        );
    }

    #[test]
    fn with_weapon_of_destiny_its_item_leads_the_first_row_until_a_finished_item() {
        let pack = sample_pack();
        let mut styles = fixtures::styles();
        let first = |styles: &StylePack, wod: i64, items: &[i64]| {
            let mut styles = styles.clone();
            styles.champions.get_mut(&222).unwrap().wod = vec![wod];
            let b = dead_owning(items);
            shape(&scene(&pack, &styles, 222, &WOD, Some(&b)).rows())
        };
        assert_eq!(
            first(&styles, 6676, &[]),
            vec![(vec![6676, 3085, 3031, 2523], Some(25)), (vec![3032, 3085, 3031, 2523], Some(34))],
            "the best path starting with it"
        );
        assert_eq!(
            first(&styles, 3036, &[])[0],
            (vec![3036, 3085, 3031, 3032], Some(34)),
            "none starts with it or holds it: it comes first, Yun Tal 4th"
        );
        assert_eq!(
            first(&styles, 3031, &[])[0],
            (vec![3031, 3032, 3085, 2523], Some(34)),
            "the best path holds it later: it moves up"
        );
        assert_eq!(first(&styles, 3036, &[3032])[0], (vec![3085, 3031, 2523], Some(34)), "a finished item");
        styles.champions.get_mut(&222).unwrap().paths.insert(0, fixtures::path([3036, 9902, 9903], 50));
        assert_eq!(
            first(&styles, 3036, &[])[0],
            (vec![3036, 3031], Some(50)),
            "its path shows even when only its item has a name"
        );
        styles.champions.get_mut(&222).unwrap().paths.clear();
        assert_eq!(first(&styles, 3036, &[]), vec![], "no paths, no rows");
    }

    #[test]
    fn one_path_gives_one_row_and_a_list_without_paths_none() {
        let (pack, mut styles) = (sample_pack(), fixtures::styles());
        styles.champions.get_mut(&103).unwrap().paths.truncate(1);
        let none = dead_owning(&[]);
        assert_eq!(scene(&pack, &styles, 103, &[], Some(&none)).rows().len(), 1);
        let trundle = scene(&pack, &styles, 48, &[], Some(&none));
        assert_eq!(
            (trundle.rows(), trundle.build_title()),
            (vec![], CORE_BUILD.to_string()),
            "builds, no paths"
        );
        let annie = scene(&pack, &styles, 1, &[], Some(&none));
        assert_eq!(annie.dead(), Some(Dead { title: "Core build".into(), items: vec![3118], rows: vec![] }));
    }

    #[test]
    fn a_row_with_nothing_left_to_buy_goes_and_the_other_shows_alone() {
        let (pack, styles) = (sample_pack(), fixtures::styles());
        let all = dead_owning(&[2503, 4645, 3089, 3135]);
        let s = scene(&pack, &styles, 103, &[], Some(&all));
        let dead = s.dead().unwrap();
        assert_eq!(shape(&dead.rows), vec![(vec![3118], Some(8))], "row 1 all owned: row 2 alone, first");
        assert_eq!(dead.items, vec![3118]);
        let shown = s.shown_rows();
        assert_eq!((shown.paths, shown.done), ([Some(fixtures::path([3118, 4645, 3089], 8)), None], false));
    }

    #[test]
    fn with_nothing_left_on_any_row_the_dead_panel_has_nothing_to_show() {
        let (pack, mut styles) = (sample_pack(), fixtures::styles());
        let ahri = styles.champions.get_mut(&103).unwrap();
        ahri.paths.truncate(1);
        ahri.core_items = vec![3118];
        let all = dead_owning(&[2503, 4645, 3089, 3135]);
        let s = scene(&pack, &styles, 103, &[], Some(&all));
        let shown = s.shown_rows();
        assert!(shown.rows.is_empty() && shown.done && shown.paths == [None, None]);
        assert_eq!(s.next_items(&shown), Vec::<i64>::new(), "not the core build's Malignance");
        assert_eq!(s.dead(), None);
    }

    #[test]
    fn a_lean_whose_row_empties_names_nothing() {
        // Urgot, picks leaning AD: the bruiser path leads. Everything on both paths and every 4th
        // owned: no rows.
        let (pack, styles) = (sample_pack(), fixtures::styles());
        let all = dead_owning(&[3084, 3748, 3071, 3083, 2501, 6665, 3053]);
        let shown = scene(&pack, &styles, 6, &[9002], Some(&all)).shown_rows();
        assert!(shown.rows.is_empty() && shown.done);
        assert_eq!(shown.lean, None, "the row it led is gone");
    }

    #[test]
    fn a_mode_copy_you_own_counts_as_its_base_item_in_the_rows() {
        let (pack, styles) = (sample_pack(), fixtures::styles());
        let rows = |items: &[i64]| scene(&pack, &styles, 222, &[], Some(&dead_owning(items))).rows();
        // 226676 is a mode copy of The Collector (`base_item` 6676).
        assert_eq!(rows(&[226676]), rows(&[6676]));
        assert!(
            rows(&[226676])[0].items.iter().all(|i| base_item(i.item.id) != 6676),
            "its copy owned: gone"
        );
    }

    #[test]
    fn ryze_holding_seraphs_embrace_is_asked_for_archangels_staff_no_more() {
        // Archangel's Staff came back to the Dead list once it turned into Seraph's Embrace.
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = sample_pack();
        let dead = |items: &[i64]| scene(&pack, &styles, 13, &[], Some(&dead_owning(items))).dead().unwrap();
        let bought = dead(&[6657, 3003]); // Rod of Ages, Archangel's Staff
        assert!(!bought.items.contains(&3003));
        assert_eq!(dead(&[6657, 3040]), bought, "Seraph's Embrace");
        assert_eq!(dead(&[6657, 773040]), bought, "its Abyss copy");
        assert_eq!(dead(&[6657, 3040, 3121]), dead(&[6657, 3003, 3119]), "and Fimbulwinter");
    }

    #[test]
    fn a_transformed_finished_item_ends_weapon_of_destiny_as_the_one_you_bought() {
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = sample_pack();
        let destiny = |items: &[i64]| scene(&pack, &styles, 13, &WOD, Some(&dead_owning(items))).destiny();
        assert!(destiny(&[]).is_some(), "Ryze has a Destiny item");
        assert_eq!((destiny(&[3003]), destiny(&[3040])), (None, None));
    }

    #[test]
    fn on_the_shipped_list_each_transformed_item_counts_as_the_one_you_bought() {
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = sample_pack();
        let mut checked = 0;
        for (&champion, data) in &styles.champions {
            for path in &data.paths {
                // Each holding of the path's first 1, 2 or 3 items that has a bought item which transforms.
                for n in 1..=3 {
                    let bought: Vec<i64> = path.items[..n].to_vec();
                    for (to, from) in builds::TRANSFORMS.iter().filter(|(_, f)| bought.contains(f)) {
                        let turned: Vec<i64> =
                            bought.iter().map(|id| if id == from { *to } else { *id }).collect();
                        for picks in [&[][..], &WOD[..]] {
                            let view = |items: &[i64]| {
                                let b = dead_owning(items);
                                let s = scene(&pack, &styles, champion, picks, Some(&b));
                                (s.dead(), s.next_items(&s.shown_rows()), s.destiny())
                            };
                            assert_eq!(
                                view(&turned),
                                view(&bought),
                                "champion {champion}: {to} for {from} in {bought:?}"
                            );
                        }
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked >= 100, "only {checked} paths hold a bought item that transforms");
    }

    #[test]
    fn a_path_the_list_names_none_of_is_passed_over_for_the_next() {
        let (pack, mut styles) = (sample_pack(), fixtures::styles());
        styles.champions.get_mut(&222).unwrap().paths.insert(0, fixtures::path([9901, 9902, 9903], 50));
        let none = dead_owning(&[]);
        let rows = scene(&pack, &styles, 222, &[], Some(&none)).rows();
        assert_eq!(
            shape(&rows),
            vec![(vec![3032, 3085, 3031, 2523], Some(34)), (vec![6676, 3085, 3031, 2523], Some(25))],
            "not Infinity Edge alone under +5.0"
        );
        styles.champions.get_mut(&222).unwrap().fourth.clear();
        let rows = scene(&pack, &styles, 222, &[], Some(&none)).rows();
        assert_eq!(
            shape(&rows),
            vec![(vec![3032, 3085, 3031], Some(34)), (vec![6676, 3085, 3031], Some(25))],
            "no empty row with a bare lift"
        );
    }

    #[test]
    fn the_build_title_names_the_paths_the_rows_show_not_one_that_cant_show() {
        let (pack, mut styles) = (sample_pack(), fixtures::styles());
        // Only Urgot's AD build lists Black Cleaver, Death's Dance and Endless Hunger; with their
        // names gone, a path of the three shows nowhere.
        for id in [3071, 6333, 2517] {
            styles.items.remove(&id);
        }
        styles.champions.get_mut(&6).unwrap().paths.insert(0, fixtures::path([3071, 6333, 2517], 70));
        let none = dead_owning(&[]);
        let urgot = scene(&pack, &styles, 6, &[], Some(&none));
        assert_eq!(shape(&urgot.rows())[0], (vec![3084, 3083, 2501, 6665], Some(59)));
        assert_eq!(urgot.build_title(), "Core build", "the tank row, then the bruiser row");
        assert_eq!(
            shape(&urgot.rows())[1],
            (vec![3084, 3748, 6665], Some(30)),
            "a path with one unnamed item still shows"
        );
        // With the AD path that can't show and the tank path alone: one tank row.
        styles.champions.get_mut(&6).unwrap().paths.truncate(2);
        let urgot = scene(&pack, &styles, 6, &[], Some(&none));
        assert_eq!(shape(&urgot.rows()), vec![(vec![3084, 3083, 2501, 6665], Some(59))]);
        assert_eq!(urgot.build_title(), "Tank build", "not the AD path that shows nowhere");
    }

    #[test]
    fn the_title_names_a_build_only_when_both_rows_are_its_paths() {
        let (pack, mut styles) = (sample_pack(), fixtures::styles());
        let title = |styles: &StylePack, owned: &[i64]| {
            let b = dead_owning(owned);
            let s = scene(&pack, styles, 6, &[], Some(&b));
            let dead = s.dead().unwrap();
            assert_eq!(
                Combo::new(&s, true).map(|c| c.title),
                Some(dead.title.clone()),
                "the tracker says it too"
            );
            dead.title
        };
        // Urgot as in the fixtures: the tank path, then the bruiser one (Black Cleaver).
        assert_eq!(title(&styles, &[]), "Core build", "a tank row and an AD row");
        assert_eq!(title(&styles, &[3084, 3071]), "Core build", "the AD row first, the tank one after");
        styles.champions.get_mut(&6).unwrap().paths = vec![
            fixtures::path([3084, 3083, 2501], 59),
            fixtures::path([3084, 3083, 2502], 40),
            fixtures::path([3084, 3748, 3071], 30),
            fixtures::path([3084, 3748, 6333], 20),
        ];
        assert_eq!(title(&styles, &[]), "Tank build", "two tank rows");
        assert_eq!(title(&styles, &[3084, 3748]), "AD build", "two AD rows");
        assert_eq!(
            title(&styles, &[3084, 3071]),
            "Core build",
            "one AD path fits; the tank one is the other"
        );
    }

    #[test]
    fn the_title_follows_the_row_that_takes_the_place_of_a_reordered_one() {
        let (pack, mut styles) = (sample_pack(), fixtures::styles());
        // Trundle (AP, AD, Tank): Heartsteel → Warmog's → Spirit Visage is the tank build's. Heartsteel →
        // Blade of the Ruined King → Spirit Visage, with Warmog's as its 4th, holds the same items and is the
        // AD build's (a tie with Tank, AD the more played).
        styles.champions.get_mut(&48).unwrap().fourth = fixtures::fourth(&[(3153, 20), (3083, 10)]);
        let set = |styles: &mut StylePack, second: [i64; 3], third: [i64; 3]| {
            styles.champions.get_mut(&48).unwrap().paths = vec![
                fixtures::path([3084, 3083, 3065], 40),
                fixtures::path(second, 30),
                fixtures::path(third, 20),
            ];
        };
        let title = |styles: &StylePack| {
            let none = dead_owning(&[]);
            let s = scene(&pack, styles, 48, &[], Some(&none));
            (s.rows()[1].lift, s.build_title())
        };
        // The AD reorder gives way to a tank path: two tank rows.
        set(&mut styles, [3084, 3153, 3065], [3084, 3083, 2502]);
        assert_eq!(title(&styles), (Some(20), "Tank build".to_string()), "not the AD path that gave way");
        // A tank reorder gives way to an AD path: two builds.
        set(&mut styles, [3084, 3065, 3083], [3078, 3153, 3074]);
        assert_eq!(title(&styles), (Some(20), "Core build".to_string()), "the AD row that took its place");
    }

    #[test]
    fn on_the_shipped_list_a_build_title_holds_only_over_its_own_paths_and_the_dead_line_and_tracker_agree() {
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = sample_pack();
        let (mut mixed, mut named) = (0, 0);
        let many = styles.champions.iter().filter(|(_, d)| d.builds.len() > 1 && !d.paths.is_empty());
        for (champion, data) in many {
            for path in &data.paths {
                for n in 0..=2 {
                    let owned = &path.items[..n];
                    let b = dead_owning(owned);
                    let s = scene(&pack, &styles, *champion, &[], Some(&b));
                    let Some(dead) = s.dead() else { continue };
                    let at = || format!("champion {champion}, owning {owned:?}");
                    assert_eq!(Combo::new(&s, true).map(|c| c.title), Some(dead.title.clone()), "{}", at());
                    let shown = s.shown_rows();
                    assert_eq!(shown.rows, dead.rows, "{}", at());
                    let measured: Vec<PathRow> = (shown.paths.iter().flatten())
                        .map(|p| builds::measured(&styles, p, &data.fourth, owned, None))
                        .collect();
                    assert_eq!(measured, shown.rows, "{}: each row is its path's", at());
                    let families: Vec<_> =
                        shown.paths.iter().flatten().map(|p| builds::family_of(&data.builds, p)).collect();
                    if families.windows(2).any(|w| w[0] != w[1]) {
                        mixed += 1;
                        assert_eq!(dead.title, CORE_BUILD, "{}: two builds' rows", at());
                    } else if let Some(Some(f)) = families.first() {
                        named += 1;
                        assert_eq!(dead.title, format!("{} build", builds::family_name(*f)), "{}", at());
                    }
                }
            }
        }
        assert!(mixed > 0 && named > 0, "{mixed} mixed, {named} named: the list has both");
    }

    #[test]
    fn with_no_path_to_show_a_style_falls_back_to_its_items_and_one_shown_path_is_one_row() {
        let (pack, mut styles) = (sample_pack(), fixtures::styles());
        let fourth = styles.champions[&222].fourth.clone();
        let wukong = styles.champions.get_mut(&62).unwrap();
        (wukong.paths, wukong.fourth) = (vec![fixtures::path([9901, 9902, 9903], 50)], fourth);
        let none = dead_owning(&[]);
        let w = scene(&pack, &styles, 62, &[1002], Some(&none));
        assert_eq!(w.rows(), vec![], "not the style's row alone");
        assert_eq!(w.dead(), Some(Dead { title: "Waltz Wukong".into(), items: vec![4629], rows: vec![] }));
        let ahri = styles.champions.get_mut(&103).unwrap();
        ahri.paths.truncate(1);
        ahri.paths.insert(0, fixtures::path([9901, 9902, 9903], 50));
        let rows = scene(&pack, &styles, 103, &[], Some(&none)).rows();
        assert_eq!(shape(&rows), vec![(vec![2503, 4645, 3089, 3135], Some(20))], "one row, so no or");
    }

    #[test]
    fn a_second_row_with_the_first_rows_items_in_another_order_gives_way_to_the_next_path() {
        let (pack, mut styles) = (sample_pack(), fixtures::styles());
        // Ahri: Blackfire → Shadowflame → Rabadon's (+2.0) with Void Staff 4th, then Malignance's path
        // (+0.8). Blackfire → Shadowflame → Void Staff (+1.5) takes Rabadon's as its 4th: row 1's items
        // again.
        let ahri = styles.champions.get_mut(&103).unwrap();
        ahri.paths.insert(1, fixtures::path([2503, 4645, 3135], 15));
        let none = dead_owning(&[]);
        let rows = scene(&pack, &styles, 103, &[], Some(&none)).rows();
        assert_eq!(
            shape(&rows),
            vec![(vec![2503, 4645, 3089, 3135], Some(20)), (vec![3118, 4645, 3089, 3135], Some(8))],
            "the reordered path gives way to the next one"
        );
        // Owning Blackfire: both still leave Shadowflame, Rabadon's and Void Staff.
        let torch = dead_owning(&[2503]);
        let rows = scene(&pack, &styles, 103, &[], Some(&torch)).rows();
        assert_eq!((rows.len(), rows[1].lift), (2, Some(8)), "owning one: still the same items left");
        // With no other path: one row, no "or".
        let paths = scene(&pack, &styles, 103, &[], Some(&none)).shown_rows().paths;
        assert_eq!(
            paths,
            [Some(fixtures::path([2503, 4645, 3089], 20)), Some(fixtures::path([3118, 4645, 3089], 8))]
        );
        styles.champions.get_mut(&103).unwrap().paths.remove(2);
        let shown = scene(&pack, &styles, 103, &[], Some(&none)).shown_rows();
        assert_eq!(shape(&shown.rows), vec![(vec![2503, 4645, 3089, 3135], Some(20))]);
        assert_eq!(shown.paths, [Some(fixtures::path([2503, 4645, 3089], 20)), None], "one row, one path");
    }

    #[test]
    fn rows_say_the_same_with_the_same_items_left_in_any_order_each_copy_counted() {
        let row = |ids: &[i64]| PathRow {
            items: (ids.iter())
                .map(|&id| RowItem { item: Item { id, name: String::new() }, fourth: false })
                .collect(),
            lift: None,
            popular: false,
        };
        let abc = row(&[1, 2, 3]);
        assert!(same_to_buy(&abc, &row(&[3, 1, 2])), "another order");
        let (two_ones, two_twos) = (row(&[1, 1, 2]), row(&[1, 2, 2]));
        assert!(!same_to_buy(&two_ones, &two_twos), "each copy counts");
        assert!(same_to_buy(&two_ones, &row(&[1, 2, 1])));
        assert!(!same_to_buy(&row(&[1, 2]), &abc), "one item fewer");
        assert!(!same_to_buy(&abc, &row(&[1, 2])), "one item more");
        assert!(same_to_buy(&row(&[]), &row(&[])), "both empty");
        let (one_four, two_three) = (row(&[1, 4]), row(&[2, 3]));
        assert!(!same_to_buy(&one_four, &two_three), "as many items with the same sum: other items");
    }

    #[test]
    fn a_row_leading_with_the_other_destiny_candidate_stays_though_it_holds_the_same_items() {
        let (pack, mut styles) = (sample_pack(), fixtures::styles());
        let both = vec![candidate(2503, None, true, false), candidate(4645, None, false, true)];
        let ahri = styles.champions.get_mut(&103).unwrap();
        // Blackfire and Shadowflame are Ahri's Weapon of Destiny candidates, Blackfire the most built.
        ahri.destiny = both.clone();
        // Shadowflame first, then Blackfire and Rabadon's.
        ahri.paths.insert(1, fixtures::path([4645, 2503, 3089], 15));
        let none = dead_owning(&[]);
        let on = scene(&pack, &styles, 103, &WOD, Some(&none));
        assert_eq!(on.destiny(), Some(2503));
        assert_eq!(
            shape(&on.rows()),
            vec![(vec![2503, 4645, 3089, 3135], Some(20)), (vec![4645, 2503, 3089, 3135], Some(15))],
            "the item that grows is the first one bought: the other candidate first is the other choice"
        );
        // Without Weapon of Destiny the two rows say one thing.
        assert_eq!(scene(&pack, &styles, 103, &[], Some(&none)).rows()[1].lift, Some(8));
        // A list with one Destiny item (`wod`): Shadowflame is no candidate, so leading with it is no choice.
        let ahri = styles.champions.get_mut(&103).unwrap();
        (ahri.destiny, ahri.wod) = (vec![], vec![2503]);
        assert_eq!(scene(&pack, &styles, 103, &WOD, Some(&none)).rows()[1].lift, Some(8));
        // With the candidates, the same first item in another order still gives way.
        let ahri = styles.champions.get_mut(&103).unwrap();
        (ahri.destiny, ahri.wod) = (both, vec![]);
        ahri.paths[1] = fixtures::path([2503, 3089, 4645], 15);
        assert_eq!(scene(&pack, &styles, 103, &WOD, Some(&none)).rows()[1].lift, Some(8));
    }

    #[test]
    fn a_styles_row_with_the_paths_items_in_another_order_leaves_the_paths_row_alone() {
        let (pack, mut styles) = (sample_pack(), fixtures::styles());
        // Waltz Wukong's own item, then Wukong's core Malignance; his one path holds both, Malignance first.
        let wukong = styles.champions.get_mut(&62).unwrap();
        (wukong.core_items, wukong.paths, wukong.fourth) =
            (vec![3118], vec![fixtures::path([3118, 4629, 9903], 50)], vec![]);
        let none = dead_owning(&[]);
        let rows = scene(&pack, &styles, 62, &[1002], Some(&none)).rows();
        assert_eq!(shape(&rows), vec![(vec![3118, 4629], Some(50))], "the path's row keeps its ±");
    }

    #[test]
    fn under_a_style_the_paths_row_that_takes_its_place_still_leads_with_the_destiny_item() {
        let (pack, mut styles) = (sample_pack(), fixtures::styles());
        // Waltz Wukong's own item is Wukong's Weapon of Destiny item; his one path holds it second.
        let wukong = styles.champions.get_mut(&62).unwrap();
        (wukong.core_items, wukong.paths, wukong.fourth, wukong.wod) =
            (vec![3118], vec![fixtures::path([3118, 4629, 9903], 50)], vec![], vec![4629]);
        let none = dead_owning(&[]);
        let s = scene(&pack, &styles, 62, &[1002, WEAPON_OF_DESTINY], Some(&none));
        assert_eq!(s.destiny(), Some(4629));
        assert_eq!(shape(&s.rows()), vec![(vec![4629, 3118], Some(50))], "the item that grows comes first");
        assert!(Combo::new(&s, true).is_some_and(|c| c.destiny), "and the tracker marks it");
        assert_eq!(s.shown_rows().paths, [Some(fixtures::path([3118, 4629, 9903], 50)), None]);
        // Its item as the path's 4th: it still comes first, the path's first item 4th.
        let wukong = styles.champions.get_mut(&62).unwrap();
        (wukong.paths, wukong.fourth) =
            (vec![fixtures::path([3118, 9902, 9903], 50)], fixtures::fourth(&[(4629, 10)]));
        let s = scene(&pack, &styles, 62, &[1002, WEAPON_OF_DESTINY], Some(&none));
        assert_eq!(shape(&s.rows()), vec![(vec![4629, 3118], Some(50))]);
    }

    #[test]
    fn on_the_shipped_list_with_any_style_and_weapon_of_destiny_row_1_leads_with_its_item() {
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let pack = sample_pack();
        let none = dead_owning(&[]);
        let mut checked = 0;
        for (champion, data) in styles.champions.iter().filter(|(_, d)| !d.paths.is_empty()) {
            let suits = |s: &&Style| scene(&pack, &styles, *champion, &[], None).suits(s);
            for style in styles.styles.iter().filter(suits).filter(|s| s.core[0] != WEAPON_OF_DESTINY) {
                let picks = [style.core[0], WEAPON_OF_DESTINY];
                let s = scene(&pack, &styles, *champion, &picks, Some(&none));
                let (Some(destiny), Some(row)) = (s.destiny(), s.rows().into_iter().next()) else { continue };
                checked += 1;
                let lead = row.items.first().map(|i| i.item.id);
                assert_eq!(lead, Some(destiny), "champion {champion}, {}: {:?}", style.name, data.destiny);
            }
        }
        assert!(checked > 1_000, "{checked} champion and style pairs with Destiny's item");
    }

    #[test]
    fn after_a_reorder_gives_way_the_other_destiny_choice_may_take_row_2() {
        let (pack, mut styles) = (sample_pack(), fixtures::styles());
        let ahri = styles.champions.get_mut(&103).unwrap();
        ahri.destiny = vec![candidate(2503, None, true, false), candidate(4645, None, false, true)];
        // Rabadon's first holds row 1's items: it gives way. Shadowflame first holds them too, led by the
        // other candidate: the other choice.
        ahri.paths.insert(1, fixtures::path([3089, 2503, 4645], 15));
        ahri.paths.insert(2, fixtures::path([4645, 2503, 3089], 12));
        let none = dead_owning(&[]);
        let rows = scene(&pack, &styles, 103, &WOD, Some(&none)).rows();
        assert_eq!(
            shape(&rows),
            vec![(vec![2503, 4645, 3089, 3135], Some(20)), (vec![4645, 2503, 3089, 3135], Some(12))]
        );
    }

    #[test]
    fn on_the_shipped_list_buying_a_paths_items_keeps_the_first_row_on_a_path_holding_them() {
        let (mut styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        // A list from before paths: each champion's build sets stand in for them, most played first.
        for data in styles.champions.values_mut().filter(|d| d.paths.is_empty()) {
            let mut paths: Vec<crate::styles::ItemPath> = Vec::new();
            for set in data.builds.iter().flat_map(|b| &b.sets).filter(|s| s.len() == 3) {
                let items = [set[0], set[1], set[2]];
                let same = |p: &crate::styles::ItemPath| items.iter().all(|i| p.items.contains(i));
                if !paths.iter().any(same) {
                    let lift = 100 - paths.len() as i16;
                    paths.push(crate::styles::ItemPath { items, lift });
                }
            }
            data.paths = paths;
        }
        let pack = sample_pack();
        let mut walks = 0;
        // The items a row leaves to buy, in any order.
        let left = |r: &PathRow| {
            let mut ids: Vec<i64> = still_to_buy(r).collect();
            ids.sort_unstable();
            ids
        };
        for (champion, data) in styles.champions.iter().filter(|(_, d)| !d.paths.is_empty()) {
            // Owning nothing but potions: row 2 never says row 1's items again.
            let potions = dead_owning(&[2003, 2003]);
            let rows = scene(&pack, &styles, *champion, &[], Some(&potions)).rows();
            let repeats = rows.len() == 2 && left(&rows[0]) == left(&rows[1]);
            assert!(!repeats, "champion {champion}: row 2 says row 1's items again owning nothing");
            for path in &data.paths {
                let mut on = false;
                for n in 1..=3 {
                    // A stacked potion with the items, as the game lists two.
                    let owned: Vec<i64> = path.items[..n].iter().copied().chain([2003, 2003]).collect();
                    let b = dead_owning(&owned);
                    let shown = scene(&pack, &styles, *champion, &[], Some(&b)).shown_rows();
                    let rows = &shown.rows;
                    for id in builds::finished(&styles, &owned) {
                        let gone =
                            rows.iter().flat_map(|r| &r.items).all(|i| builds::list_id(i.item.id) != id);
                        assert!(gone, "champion {champion}: {owned:?} still shows {id}");
                    }
                    let here = shown.paths[0] == Some(*path);
                    assert!(!on || here, "champion {champion}: off {:?} again at {owned:?}", path.items);
                    on |= here;
                    // One row only when every path would say the first row again (`rows`); else two, and
                    // row 2 never repeats row 1.
                    let says_the_first = |p: &ItemPath| {
                        let row = builds::measured(&styles, p, &data.fourth, &owned, None);
                        left(&row) == left(&rows[0])
                    };
                    let met = rows.len() == 1
                        && builds::named_paths(&styles, &data.paths).iter().all(says_the_first);
                    assert!(
                        rows.len() == 2 || data.paths.len() == 1 || met,
                        "champion {champion}: no second row"
                    );
                    let repeats = rows.len() == 2 && left(&rows[0]) == left(&rows[1]);
                    assert!(!repeats, "champion {champion}: row 2 says row 1's items again at {owned:?}");
                    for row in rows {
                        let ids: Vec<i64> = row.items.iter().map(|i| base_item(i.item.id)).collect();
                        assert!(
                            ids.iter().all(|id| !BOOTS.contains(id)),
                            "champion {champion}: boots {ids:?}"
                        );
                        assert!(ids.iter().enumerate().all(|(k, id)| !ids[..k].contains(id)), "{ids:?}");
                    }
                }
                if builds::finished(&styles, &path.items).len() == 3 {
                    assert!(on, "champion {champion}: never reached {:?}", path.items);
                }
                walks += 1;
            }
        }
        assert!(walks >= 300, "{walks} walks: the list has its champions' paths");
    }

    #[test]
    fn a_unique_style_s_note_starts_with_the_star() {
        let unlocks = |star| Note::Unlocks { style: "Kamikaze".into(), star, target: None }.text();
        assert_eq!((unlocks(true), unlocks(false)), ("✦ Unlocks Kamikaze".into(), "Unlocks Kamikaze".into()));
        let builds = |n, star| Note::Builds { style: "Bloodlust medic".into(), n, full: 3, star }.text();
        assert_eq!(builds(2, true), "✦ Builds Bloodlust medic (2 of 3)");
        assert_eq!(builds(4, true), "✦ Builds Bloodlust medic", "past full");
        assert_eq!(builds(2, false), "Builds Bloodlust medic (2 of 3)");
        assert!(unlocks(true).starts_with(STAR));
        let (pack, mut styles) = (sample_pack(), sample_styles(1));
        styles.styles[0].fun = true;
        let s = scene(&pack, &styles, 1, &[], None);
        assert_eq!(
            s.note(1001),
            Some(Note::Unlocks { style: "Missile loop".into(), star: true, target: None })
        );
        // Started (no build, so no goal note): its next card builds it, with the star.
        let on = scene(&pack, &styles, 1, &[1001], None);
        assert_eq!(
            on.note(1003),
            Some(Note::Builds { style: "Missile loop".into(), n: 2, full: 2, star: true })
        );
    }

    #[test]
    fn a_unique_style_unlocks_on_a_d_card_unless_the_card_is_a_trap() {
        let (pack, mut styles) = (sample_pack(), sample_styles(1));
        // Missile loop suits Wukong (62) too, whose Magic Missile is D.
        styles.styles[0].roles.push("fighter".into());
        let note = |styles: &StylePack| scene(&pack, styles, 62, &[], None).note(1001);
        assert_eq!(note(&styles), None, "a measured generic style stays gated on D");
        styles.styles[0].fun = true;
        assert_eq!(
            note(&styles),
            Some(Note::Unlocks { style: "Missile loop".into(), star: true, target: None })
        );
        styles.traps.insert(62, vec![1001]);
        assert_eq!(note(&styles), None, "a trap still wins");
    }

    #[test]
    fn a_unique_generic_style_starts_only_for_a_champion_it_suits() {
        // Tristana (18), a marksman, takes Clown College (here Magic Missile, 1001): Kamikaze is
        // for tanks and fighters.
        let (pack, mut styles) = (sample_pack(), sample_styles(1));
        let kamikaze = &mut styles.styles[0];
        (kamikaze.name, kamikaze.roles, kamikaze.fun) =
            ("Kamikaze".into(), vec!["tank".into(), "fighter".into()], true);
        let annie = styles.champions[&1].clone();
        styles.champions.insert(18, ChampionData { roles: vec!["marksman".into()], ..annie });
        let tristana = scene(&pack, &styles, 18, &[1001], None);
        assert_eq!(tristana.active(), None);
        assert_eq!(tristana.note(1003), None, "no ✦ Builds Kamikaze");
        // A measured generic style keeps today's rule: it starts for anyone (archmage-loop's).
        styles.styles[0].fun = false;
        let plain = scene(&pack, &styles, 18, &[1001], None);
        assert_eq!(plain.active().map(|s| s.name.as_str()), Some("Kamikaze"));
        assert_eq!(
            plain.note(1003),
            Some(Note::Builds { style: "Kamikaze".into(), n: 2, full: 2, star: false })
        );
    }

    /// Wukong (62) styles cloned from Waltz Wukong (core 1002 and 1004, full 2).
    fn wukong_style(styles: &StylePack, id: &str, kind: Kind, fun: bool) -> Style {
        let base = styles.styles[1].clone();
        Style { id: id.into(), name: id.into(), kind, roles: vec!["fighter".into()], fun, ..base }
    }

    #[test]
    fn inside_unlocks_a_measured_style_wins_over_a_unique_one() {
        let (pack, mut styles) = (sample_pack(), sample_styles(1));
        styles.styles = vec![
            wukong_style(&styles, "fun-generic", Kind::Generic, true),
            wukong_style(&styles, "fun-champion", Kind::Champion, true),
            wukong_style(&styles, "generic", Kind::Generic, false),
            wukong_style(&styles, "champion", Kind::Champion, false),
        ];
        for want in ["champion", "generic", "fun-champion", "fun-generic"] {
            let note = scene(&pack, &styles, 62, &[], None).note(1002);
            assert_eq!(
                note,
                Some(Note::Unlocks { style: want.into(), star: want.starts_with("fun"), target: None })
            );
            styles.styles.retain(|s| s.id != want);
        }
    }

    #[test]
    fn on_a_tie_the_measured_style_is_the_one_you_re_on() {
        let (pack, mut styles) = (sample_pack(), sample_styles(1));
        let fun = wukong_style(&styles, "fun-wukong", Kind::Champion, true);
        styles.styles.insert(1, fun);
        let w = scene(&pack, &styles, 62, &[1002], None);
        assert_eq!(w.active().map(|s| s.id.as_str()), Some("waltz-wukong"), "same members, same pick");
        assert_eq!(
            w.note(1004),
            Some(Note::Builds { style: "Waltz Wukong".into(), n: 2, full: 2, star: false })
        );
        // The latest pick comes before the measured one: a unique style picked later is yours.
        let mut later = sample_styles(1);
        let fun = Style { core: vec![1003], ..wukong_style(&later, "fun-later", Kind::Champion, true) };
        later.styles.push(fun);
        let w = scene(&pack, &later, 62, &[1002, 1003], None);
        assert_eq!(w.active().map(|s| s.id.as_str()), Some("fun-later"), "the later pick still wins");
    }

    #[test]
    fn builds_names_a_measured_style_before_a_unique_one_after_the_active_one() {
        let (pack, mut styles) = (sample_pack(), sample_styles(1));
        let style = |id: &str, support: i64, fun: bool| Style {
            core: vec![1002],
            support: vec![support],
            full: 3,
            ..wukong_style(&styles, id, Kind::Champion, fun)
        };
        styles.styles =
            vec![style("lead", 1004, false), style("fun-side", 1003, true), style("side", 1003, false)];
        let w = scene(&pack, &styles, 62, &[1002, 1004], None);
        assert_eq!(w.active().map(|s| s.id.as_str()), Some("lead"));
        assert_eq!(w.note(1003), Some(Note::Builds { style: "side".into(), n: 2, full: 3, star: false }));
    }

    #[test]
    fn builds_names_the_style_you_re_on_first_even_a_unique_one() {
        let (pack, mut styles) = (sample_pack(), sample_styles(1));
        let base = wukong_style(&styles, "base", Kind::Champion, false);
        let style = |id: &str, support: Vec<i64>, fun: bool| Style {
            id: id.into(),
            name: id.into(),
            core: vec![1002],
            support,
            full: 3,
            fun,
            ..base.clone()
        };
        styles.styles = vec![style("side", vec![1003], false), style("fun-lead", vec![1004, 1003], true)];
        let w = scene(&pack, &styles, 62, &[1002, 1004], None);
        assert_eq!(w.active().map(|s| s.id.as_str()), Some("fun-lead"));
        assert_eq!(w.note(1003), Some(Note::Builds { style: "fun-lead".into(), n: 3, full: 3, star: true }));
    }

    #[test]
    fn the_why_is_the_active_style_s_then_each_noted_style_s_left_to_right_once() {
        let (pack, mut styles) = (sample_pack(), sample_styles(1));
        styles.styles[0].roles.push("fighter".into());
        (styles.styles[0].fun, styles.styles[0].why) = (true, "Missiles refund the loop.".into());
        styles.styles[1].why = "Each waltz strike stacks.".into();
        let none = BTreeSet::new();
        let id = |w: Option<Why>| w.map(|w| w.id);
        // Wukong, nothing picked: 1003 has no note, 1002 unlocks Waltz Wukong, 1001 ✦ Missile loop.
        let w = scene(&pack, &styles, 62, &[], None);
        assert_eq!(id(w.why(&[1003, 1002, 1001], &none)), Some("waltz-wukong".into()), "left to right");
        let shown = BTreeSet::from(["waltz-wukong".to_string()]);
        assert_eq!(id(w.why(&[1003, 1002, 1001], &shown)), Some("missile-loop".into()), "shown once");
        // Started: your style first, before the one behind 1001's note (✦ Unlocks Missile loop).
        let on = scene(&pack, &styles, 62, &[1002], None);
        assert_eq!(
            on.why(&[1001], &none),
            Some(Why {
                id: "waltz-wukong".into(),
                name: "Waltz Wukong".into(),
                why: "Each waltz strike stacks.".into()
            })
        );
        // Missile loop is yours (the later pick) and shown; 1004 builds Waltz Wukong, so its why.
        let both = scene(&pack, &styles, 62, &[1002, 1001], None);
        let mine = BTreeSet::from(["missile-loop".to_string()]);
        assert_eq!(
            id(both.why(&[1004], &mine)),
            Some("waltz-wukong".into()),
            "the style behind a Builds note"
        );
        styles.styles[0].why.clear();
        let w = scene(&pack, &styles, 62, &[], None);
        assert_eq!(w.why(&[1003, 1002, 1001], &shown), None, "a style with no why is passed over");
    }

    #[test]
    fn a_why_is_up_while_the_active_style_is_it_or_an_offered_card_leads_to_it() {
        let (pack, mut styles) = (sample_pack(), sample_styles(1));
        styles.styles[0].roles.push("fighter".into());
        (styles.styles[0].fun, styles.styles[0].why) = (true, "Missiles refund the loop.".into());
        styles.styles[1].why = "Each waltz strike stacks.".into();
        // Wukong, nothing picked: 1002 and 1004 unlock Waltz Wukong, 1001 ✦ Missile loop.
        let w = scene(&pack, &styles, 62, &[], None);
        assert!(w.why_up(&[1003, 1002, 1001], "waltz-wukong"));
        assert!(!w.why_up(&[1003, 1001], "waltz-wukong"), "its card rerolled away");
        assert!(w.why_up(&[1004, 1003], "waltz-wukong"), "another card leads to it too");
        assert!(!w.why_up(&[], "missile-loop"));
        // Started: your style's why is up whatever the cards.
        let on = scene(&pack, &styles, 62, &[1002], None);
        assert!(on.why_up(&[], "waltz-wukong"), "the active style's");
        assert!(!on.why_up(&[1003], "missile-loop"));
        // Whatever `why` gives from these cards is up.
        let none = BTreeSet::new();
        for (s, offers) in [(&w, &[1003, 1002, 1001][..]), (&w, &[1001]), (&w, &[1004]), (&on, &[1001])] {
            let why = s.why(offers, &none).expect("a why");
            assert!(s.why_up(offers, &why.id), "{offers:?}: {}", why.id);
        }
    }

    #[test]
    fn a_why_comes_with_the_offered_cards_whose_note_leads_to_its_style() {
        let (pack, mut styles) = (sample_pack(), sample_styles(1));
        styles.styles[0].roles.push("fighter".into());
        (styles.styles[0].fun, styles.styles[0].why) = (true, "Missiles refund the loop.".into());
        styles.styles[1].why = "Each waltz strike stacks.".into();
        // Wukong, nothing picked: 1002 and 1004 unlock Waltz Wukong, 1001 ✦ Missile loop.
        let w = scene(&pack, &styles, 62, &[], None);
        assert_eq!(w.why_cards(&[1003, 1002, 1001], "waltz-wukong"), [1002]);
        assert_eq!(w.why_cards(&[1004, 1003, 1002], "waltz-wukong"), [1004, 1002]);
        assert_eq!(w.why_cards(&[1003, 1002, 1001], "missile-loop"), [1001]);
        assert!(w.why_cards(&[1003, 1001], "waltz-wukong").is_empty(), "no card up leads to it");
        // Started: your style's why comes with no card.
        let on = scene(&pack, &styles, 62, &[1002], None);
        assert!(on.why_cards(&[1003], "waltz-wukong").is_empty());
    }

    #[test]
    fn the_why_follows_the_style_the_note_names_by_id() {
        // Two entries named alike (auto names repeat): the note names the measured one, so its why
        // shows, not the first one's by name.
        let (pack, mut styles) = (sample_pack(), sample_styles(1));
        let named = |id: &str, fun: bool, why: &str| Style {
            name: "Chain".into(),
            why: why.into(),
            ..wukong_style(&styles, id, Kind::Champion, fun)
        };
        styles.styles = vec![
            named("chain-fun", true, "The unique one's why."),
            named("chain", false, "The measured one's why."),
        ];
        let w = scene(&pack, &styles, 62, &[], None);
        assert_eq!(w.note(1002), Some(Note::Unlocks { style: "Chain".into(), star: false, target: None }));
        assert_eq!(w.why(&[1002], &BTreeSet::new()).map(|y| y.why), Some("The measured one's why.".into()));
    }

    #[test]
    fn a_narrow_note_drops_its_verb_plain_ones_too_and_keeps_its_count() {
        let unlocks = |star| Note::Unlocks { style: "Flash dance".into(), star, target: None };
        let builds = |n, star| Note::Builds { style: "Bloodlust medic".into(), n, full: 3, star };
        assert_eq!(unlocks(true).narrow_text(), "✦ Flash dance");
        assert_eq!(unlocks(false).narrow_text(), "Flash dance", "a plain unlock: the name alone");
        assert_eq!(builds(2, true).narrow_text(), "✦ Bloodlust medic (2 of 3)");
        assert_eq!(
            builds(2, false).narrow_text(),
            "Bloodlust medic (2 of 3)",
            "a plain build: name and count"
        );
        assert_eq!(builds(4, true).narrow_text(), "✦ Builds Bloodlust medic", "past full keeps its verb");
        assert_eq!(builds(4, false).narrow_text(), "Builds Bloodlust medic", "plain too");
        let plain = [
            builds(4, false),
            Note::Goal { stat: "haste".into(), add: 25.0, now: 85.0, target: 230.0 },
            Note::Pair { line: "Strong with Goliath".into() },
            Note::Feed { line: "Feeds Goliath: size".into() },
            Note::Reason { line: "Missiles for your spells".into() },
        ];
        assert!(plain.iter().all(|n| n.narrow_text() == n.text()), "every other note as it reads wide");
    }

    #[test]
    fn a_narrow_note_s_count_comes_off_and_nothing_else_does() {
        assert_eq!(without_count("✦ Bloodlust medic (2 of 3)"), Some("✦ Bloodlust medic"));
        assert_eq!(without_count("Walking statue (12 of 13)"), Some("Walking statue"));
        assert_eq!(
            without_count("Crit Culling (Lucian) (2 of 3)"),
            Some("Crit Culling (Lucian)"),
            "the last one"
        );
        let others =
            ["✦ Flash dance", "✦ Builds Bloodlust medic", "Crit Culling (Lucian)", "x ( of 3)", "x (2 of )"];
        for text in others.into_iter().chain(["x (2 of y)", "x (y of 2)"]) {
            assert_eq!(without_count(text), None, "{text}");
        }
        // A style named as if counted would lose part of its name.
        let (list, _) =
            StylePack::from_json(include_str!("../../../data/styles.json")).expect("the list loads");
        assert!(list.styles.iter().all(|s| without_count(&s.name).is_none()));
    }
}
