//! What the overlay window draws at one moment: a mark on each card while the cards are up and the
//! lines above them, else the combo tracker; in champion select, a win rate under each bench
//! portrait. Pure: the game loop builds it and the window paints
//! it. Card frames are in pixels of the game's client area, from its top-left corner.

use crate::bench::Label;
use crate::combo::{ChainCount, Combo};
use crate::geometry::{Layout, PickAt, Rect, card_frames};
use crate::notes::{DestinyChoice, Note, Scene, Why, first_item_line};
use crate::pack::Tier;
use crate::settings::CardLook;
use crate::styles::WEAPON_OF_DESTINY;

/// The tier mark on a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grade {
    /// S, A, B, C or D.
    Letter(char),
    /// Too few games to tell, or no stats for your champion: "?" and "few games".
    FewGames,
}

impl Grade {
    pub fn of(tier: Tier) -> Grade {
        match tier {
            Tier::FewGames | Tier::NoData => Grade::FewGames,
            t => Grade::Letter(t.to_char()),
        }
    }
}

/// One card's mark.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    /// The card's frame, in client-area pixels.
    pub frame: Rect,
    pub grade: Grade,
    /// The win rate the letter came from, in percent (54.2): none with few games or no data, with
    /// a pack from before win rates, or for a letter from fewer games.
    pub win_rate: Option<f32>,
    /// The margin note: "Strong with Goliath", "+60 haste → 145 / 220", …
    pub note: Option<String>,
    /// The Weapon of Destiny candidates the note stands for: drawn as their icons and win rates in
    /// its place (the note's text stays for the log, and where an icon is missing). Empty elsewhere.
    pub destiny: Vec<DestinyChoice>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: i64,
    pub name: String,
}

/// How the overlay is drawn: the card notes' size and look, and the tracker's size and spot, as
/// the game loop resolved them for this screen (`augur_ui::place::look_for`). The painter and the
/// reader's ink both read it, so they always agree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The card notes' size, in percent.
    pub cards: u32,
    pub card_look: CardLook,
    /// The tracker's size as drawn, in percent (the chosen one, or the largest that fits).
    pub tracker: u32,
    /// The tracker column's top-left in client pixels, kept clear of the cards; `None` is today's
    /// spot.
    pub tracker_at: Option<(i32, i32)>,
}

impl Default for Look {
    fn default() -> Look {
        Look { cards: 100, card_look: CardLook::RedPen, tracker: 100, tracker_at: None }
    }
}

/// The pick block (`Scene::pick_block`): while the cards are up and it fits beside them, the tracker
/// stays at its spot with the style's plan under it, in place of the lines above the cards.
#[derive(Clone, Debug, PartialEq)]
pub struct PickBlock {
    /// Where it goes, decided once for the pick.
    pub at: PickAt,
    /// The compact tracker (`Combo::at_pick`); `None` with no style started, or no answer from the
    /// game this game.
    pub combo: Option<Combo>,
    /// The tracker's style in picks (`Scene::chain_count`), drawn as marks after its title: set
    /// whenever `combo` is. From your picks, so a kept build keeps it.
    pub count: Option<ChainCount>,
    /// The style's play line as one line of words (`Scene::plan_line`), under the icons. `None`
    /// without one: then the tracker's "needs …" row says what's left.
    pub plan: Option<String>,
    /// "(510 maxed)": the max-rank target, after a hold's target on the progress row.
    pub maxed: Option<String>,
    /// "Q 5.4 s", "W 7.6 s": the loop spells' cooldowns at your ranks and haste, each kept whole.
    pub cooldowns: Vec<String>,
    /// The build is a fresh answer from the game. `false` on the one kept from earlier this game:
    /// the progress row stays at its height with nothing on it, and there's no `maxed` and no
    /// `cooldowns`.
    pub fresh: bool,
    /// A style's why, once a game, under the plan.
    pub why: Option<PickWhy>,
}

/// The why in the pick block.
#[derive(Clone, Debug, PartialEq)]
pub struct PickWhy {
    /// The why's style, written before it ("Spark Veigar: "), when it isn't the tracker's style or
    /// no tracker is drawn.
    pub named: Option<String>,
    /// The why.
    pub text: String,
}

/// Everything the overlay shows. The default shows nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overlay {
    /// The client area it covers, in screen pixels: where the overlay window goes. League's, or in a
    /// Mayhem champion select the League client's.
    pub client: Rect,
    /// One per card that was read, left to right. Empty while the cards aren't up.
    pub cards: Vec<Card>,
    /// While the cards are up: the card row, from the first card's left edge to the last card's
    /// right edge, read or not. The lines above the cards span it.
    pub row: Option<Rect>,
    /// The lines above the cards: none, one or two. Only with card marks.
    pub under: Vec<String>,
    /// The combo tracker; never while the cards are up (they win).
    pub combo: Option<Combo>,
    /// In champion select: a win rate under each bench portrait that has one. Never with the rest.
    pub bench: Vec<Label>,
    /// How it's drawn: the card notes' size and look, the tracker's size and spot. The game loop
    /// sets it; the default is today's overlay.
    pub look: Look,
    /// The pick block, where it fits beside the cards; then `under` is empty. Only with card marks;
    /// `add_plan` sets it.
    pub pick: Option<PickBlock>,
}

impl Overlay {
    /// The overlay for `scene`. `cards` is the augment in each slot of the cards that are up (`None`
    /// while they aren't): three slots, or four on a Maestro screen. `client` is League's client
    /// area on screen. `expanded`: you're dead, or just respawned (the tracker names its items).
    pub fn new(scene: &Scene, cards: Option<&[Option<i64>]>, client: Rect, expanded: bool) -> Overlay {
        let Some(slots) = cards else {
            return Overlay { client, combo: Combo::new(scene, expanded), ..Overlay::default() };
        };
        let layout = if slots.len() == 4 { Layout::Four } else { Layout::Three };
        let frames = card_frames(Rect { x: 0, y: 0, w: client.w, h: client.h }, layout);
        let row = frames.first().zip(frames.last()).map(|(a, b)| Rect { w: b.x + b.w - a.x, ..*a });
        let cards: Vec<Card> = frames
            .into_iter()
            .zip(slots)
            .filter_map(|(frame, slot)| {
                let id = (*slot)?;
                let tier = scene.champion.map_or(Tier::NoData, |c| scene.pack.tier(c, id));
                let win_rate = scene.champion.and_then(|c| scene.pack.win_rate(c, id));
                let grade = Grade::of(tier);
                let noted = scene.note(id);
                let destiny =
                    if id == WEAPON_OF_DESTINY { destiny_in_place_of(scene, noted.as_ref()) } else { vec![] };
                // A few-games card's note is its shorter form.
                let note = noted.map(|n| if grade == Grade::FewGames { n.narrow_text() } else { n.text() });
                Some(Card { frame, grade, win_rate, note, destiny })
            })
            .collect();
        let under = if cards.is_empty() { Vec::new() } else { scene.under() };
        Overlay {
            client,
            cards,
            row,
            under,
            combo: None,
            bench: Vec::new(),
            look: Look::default(),
            pick: None,
        }
    }

    /// The plan and the why with the card marks: the pick block at `at`, which `block` makes, where it
    /// fits beside the cards (the lines above them go then); else the why in the lines above the
    /// cards, where they leave room (`with_why`). Nothing without card marks. The game loop and the
    /// preview both add them so.
    pub fn add_plan(
        &mut self,
        at: Option<PickAt>,
        why: Option<&Why>,
        block: impl FnOnce(PickAt, Option<&Why>) -> Option<PickBlock>,
    ) {
        if self.cards.is_empty() {
            return;
        }
        match at {
            Some(at) => {
                self.under.clear();
                self.pick = block(at, why);
            }
            None => {
                if let Some(why) = why {
                    with_why(&mut self.under, why);
                }
            }
        }
    }

    /// Nothing to draw: the overlay window can hide.
    pub fn is_empty(&self) -> bool {
        self.cards.is_empty() && self.combo.is_none() && self.bench.is_empty() && self.pick.is_none()
    }
}

/// The lines above the cards with `why` added where there's room: with no line, the style's name
/// and then its why; with one, the why as the second; with two, nothing. Never "<name>: <why>",
/// which would be cut.
pub fn with_why(under: &mut Vec<String>, why: &Why) {
    match under.len() {
        0 => under.extend([why.name.clone(), why.why.clone()]),
        1 => under.push(why.why.clone()),
        _ => {}
    }
}

/// The Weapon of Destiny candidates its card shows in place of `note`: where the note is the line
/// the data writes for the first one (`notes::first_item_line`) or there's none (AramMeta's item alone
/// gets no line: it isn't a first item). A hand line, another note, or a list from before the
/// candidates keep the text. Once you own a finished item, none: it is the one that grows, and the
/// card names no first item.
fn destiny_in_place_of(scene: &Scene, note: Option<&Note>) -> Vec<DestinyChoice> {
    if !scene.destiny_listed() || scene.owns_finished() {
        return vec![];
    }
    let choices = scene.destiny_choices();
    let auto = match note {
        None => true,
        Some(Note::Reason { line }) => {
            choices.first().is_some_and(|c| *line == first_item_line(&c.item.name))
        }
        Some(_) => false,
    };
    if auto { choices } else { vec![] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{Augment, Rarity};
    use crate::pack::{DataPack, sample_pack};
    use crate::reasons::Reasons;
    use crate::riot::Build;
    use crate::styles::{DestinyItem, StylePack, sample_styles};
    use std::collections::BTreeMap;
    use std::sync::LazyLock;

    #[test]
    fn the_default_look_is_today_s() {
        let look = Look::default();
        assert_eq!(
            (look.cards, look.card_look, look.tracker, look.tracker_at),
            (100, CardLook::RedPen, 100, None)
        );
        assert!(std::mem::size_of::<Look>() <= 32, "a small copy");
    }

    static NO_REASONS: LazyLock<Reasons> = LazyLock::new(Reasons::default);

    // sample_pack: Annie (1) is S, B, few games and no data on 1001 to 1004. sample_styles:
    // "Missile loop" starts with 1001 and has a haste goal for Annie; 1003 adds 60 haste.

    const CLIENT: Rect = Rect { x: 100, y: 50, w: 1920, h: 1080 };

    fn build(dead: bool) -> Build {
        Build {
            stats: BTreeMap::from([("abilityHaste".to_string(), 85.0)]),
            ranks: [3, 1, 0, 0],
            dead,
            items: vec![],
        }
    }

    fn scene<'a>(
        pack: &'a DataPack,
        styles: &'a StylePack,
        champion: Option<i64>,
        picks: &'a [i64],
        build: Option<&'a Build>,
    ) -> Scene<'a> {
        Scene { pack, styles, champion, picks, build, reasons: &NO_REASONS }
    }

    #[test]
    fn each_card_read_gets_its_grade_and_note_on_its_frame_in_client_pixels() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let s = scene(&pack, &styles, Some(1), &[], None);
        let o = Overlay::new(&s, Some(&[Some(1001), Some(1002), Some(1003)]), CLIENT, false);
        assert_eq!(o.client, CLIENT);
        let frames: Vec<i32> = o.cards.iter().map(|c| c.frame.x).collect();
        assert_eq!(frames, vec![443, 811, 1179], "from the client's corner, not the screen's");
        assert_eq!(o.cards[1].frame, Rect { x: 811, y: 227, w: 298, h: 464 });
        let grades: Vec<Grade> = o.cards.iter().map(|c| c.grade).collect();
        assert_eq!(grades, vec![Grade::Letter('S'), Grade::Letter('B'), Grade::FewGames]);
        let rates: Vec<Option<f32>> = o.cards.iter().map(|c| c.win_rate).collect();
        assert_eq!(
            rates,
            vec![Some(54.2), Some(49.8), None],
            "the number behind each letter; few games has none"
        );
        assert_eq!(o.cards[0].note.as_deref(), Some("Unlocks Missile loop"));
        assert_eq!((o.cards[1].note.as_ref(), o.cards[2].note.as_ref()), (None, None));
        assert!(o.under.is_empty() && o.combo.is_none() && !o.is_empty(), "{o:?}");
    }

    #[test]
    fn a_few_games_card_leaves_an_archmage_loop_s_target_out() {
        // Archmage has no data in the sample pack: its card is drawn as few games.
        let (pack, styles) = (sample_pack(), crate::notes::archmage_styles());
        let s = scene(&pack, &styles, Some(1), &[], None);
        let o = Overlay::new(&s, Some(&[Some(1001), Some(crate::goals::ARCHMAGE)]), CLIENT, false);
        let notes: Vec<Option<&str>> = o.cards.iter().map(|c| c.note.as_deref()).collect();
        assert_eq!(notes, [Some("Unlocks Missile loop · haste 135"), Some("Missile loop")]);
    }

    #[test]
    fn a_few_games_card_shows_a_unique_style_s_note_in_its_narrow_form() {
        let (pack, mut styles) = (sample_pack(), sample_styles(1));
        // Missile loop also starts with 1004, which has no data for Annie (few games); 1003 (few
        // games) builds it; 1001 is S.
        styles.styles[0].core.push(1004);
        let notes = |styles: &StylePack, picks: &[i64]| -> Vec<Option<String>> {
            let s = scene(&pack, styles, Some(1), picks, None);
            let o = Overlay::new(&s, Some(&[Some(1001), Some(1003), Some(1004)]), CLIENT, false);
            o.cards.iter().map(|c| c.note.clone()).collect()
        };
        let some = |text: &str| Some(text.to_string());
        assert_eq!(notes(&styles, &[]), [some("Unlocks Missile loop"), None, some("Missile loop")]);
        styles.styles[0].fun = true;
        assert_eq!(notes(&styles, &[]), [some("✦ Unlocks Missile loop"), None, some("✦ Missile loop")]);
        // A letter with no rate (here a pack from before win rates; a letter from fewer games is the
        // same): the S card keeps the wide form.
        let old = DataPack { rates: BTreeMap::new(), ..sample_pack() };
        let o = Overlay::new(&scene(&old, &styles, Some(1), &[], None), Some(&[Some(1001)]), CLIENT, false);
        assert_eq!(o.cards[0].note.as_deref(), Some("✦ Unlocks Missile loop"), "a letter, no rate");
        let started = [None, some("✦ Missile loop (2 of 2)"), some("✦ Missile loop (2 of 2)")];
        assert_eq!(notes(&styles, &[1001]), started);
        assert_eq!(notes(&styles, &[1001, 1004]), [None, some("✦ Builds Missile loop"), None], "past full");
    }

    #[test]
    fn a_card_not_read_gets_no_mark_and_no_data_reads_as_few_games() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let s = scene(&pack, &styles, Some(1), &[], None);
        let o = Overlay::new(&s, Some(&[Some(1001), None, Some(1004)]), CLIENT, false);
        let marks: Vec<(i32, Grade)> = o.cards.iter().map(|c| (c.frame.x, c.grade)).collect();
        assert_eq!(marks, vec![(443, Grade::Letter('S')), (1179, Grade::FewGames)]);
        assert_eq!(o.row, Some(Rect { x: 443, y: 227, w: 1034, h: 464 }), "the row counts every card");
        let none = scene(&pack, &styles, None, &[], None);
        let o = Overlay::new(&none, Some(&[Some(1001), Some(1002), Some(1003)]), CLIENT, false);
        assert!(o.cards.iter().all(|c| c.grade == Grade::FewGames), "no champion yet");
        assert!(o.cards.iter().all(|c| c.win_rate.is_none()), "no champion, no numbers");
    }

    #[test]
    fn four_slots_are_the_maestro_screen() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let s = scene(&pack, &styles, Some(62), &[], None);
        let o = Overlay::new(&s, Some(&[Some(1001), Some(1002), Some(1003), Some(1004)]), CLIENT, false);
        let centers: Vec<i32> = o.cards.iter().map(|c| c.frame.x + c.frame.w / 2).collect();
        assert_eq!(centers, vec![408, 776, 1144, 1512]);
        assert_eq!(o.row.map(|r| (r.x, r.w)), Some((259, 1402)));
        let grades: String = o
            .cards
            .iter()
            .map(|c| match c.grade {
                Grade::Letter(l) => l,
                Grade::FewGames => '?',
            })
            .collect();
        assert_eq!(grades, "DACB");
    }

    #[test]
    fn the_lines_above_the_cards_come_with_the_cards() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(false);
        let s = scene(&pack, &styles, Some(1), &[1001], Some(&b));
        let o = Overlay::new(&s, Some(&[Some(1002), Some(1003), Some(1004)]), CLIENT, false);
        assert_eq!(o.cards[1].note.as_deref(), Some("+60 haste → 145 / 135"));
        assert_eq!(o.under, vec!["Missile loop: Alternate Q and W.", "haste 85 / 135 · Q 2.2 s, W 7.6 s"]);
        assert_eq!(o.pick, None, "the game loop puts the pick block in, where it fits");
        let unread = Overlay::new(&s, Some(&[None, None, None]), CLIENT, false);
        assert!(unread.cards.is_empty() && unread.under.is_empty(), "no marks, no lines");
        assert!(unread.is_empty() && unread.row.is_some());
        let gone = Overlay::new(&s, None, CLIENT, false);
        assert!(gone.under.is_empty() && gone.row.is_none(), "no cards, no lines");
    }

    #[test]
    fn without_cards_the_combo_tracker_shows_expanded_while_dead() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(true);
        let s = scene(&pack, &styles, Some(1), &[1001], Some(&b));
        let o = Overlay::new(&s, None, CLIENT, true);
        assert_eq!(o.combo, Combo::new(&s, true));
        let combo = o.combo.as_ref().expect("dead with a style");
        assert_eq!((combo.title.as_str(), combo.expanded), ("Missile loop", true));
        assert_eq!(combo.items, vec![Item { id: 3118, name: "Malignance".into() }]);
        assert!(o.cards.is_empty() && o.under.is_empty() && !o.is_empty());
        let fresh = build(true);
        let none = scene(&pack, &styles, Some(1), &[], Some(&fresh));
        let core = Overlay::new(&none, None, CLIENT, true).combo.expect("no style: the core build");
        assert_eq!((core.title.as_str(), core.track), ("Core build", None));
        let alive = build(false);
        let fighting = scene(&pack, &styles, Some(1), &[1001], Some(&alive));
        let compact = Overlay::new(&fighting, None, CLIENT, false).combo.expect("a goal to track");
        assert!(!compact.expanded && compact.track.is_some());
    }

    #[test]
    fn the_combo_tracker_never_shows_while_card_slots_are_up() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        for dead in [false, true] {
            let b = build(dead);
            let s = scene(&pack, &styles, Some(1), &[1001], Some(&b));
            assert!(Combo::new(&s, dead).is_some(), "it would show");
            let slots: [&[Option<i64>]; 3] =
                [&[Some(1002), Some(1003), Some(1004)], &[None, None, None], &[None, Some(1002), None, None]];
            for slots in slots {
                for expanded in [false, true] {
                    let o = Overlay::new(&s, Some(slots), CLIENT, expanded);
                    assert_eq!(o.combo, None, "{slots:?}, dead {dead}, expanded {expanded}");
                }
            }
        }
    }

    #[test]
    fn alive_without_cards_or_anything_to_track_there_is_nothing_to_draw() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(false);
        let s = scene(&pack, &styles, Some(1), &[], Some(&b));
        assert!(Overlay::new(&s, None, CLIENT, false).is_empty(), "no style started");
        let owns_core = Build { dead: true, items: vec![3118], ..build(false) };
        let s = scene(&pack, &styles, Some(1), &[], Some(&owns_core));
        assert!(Overlay::new(&s, None, CLIENT, true).is_empty(), "dead, no style, every core item owned");
        assert!(Overlay::default().is_empty());
    }

    #[test]
    fn a_pick_block_alone_is_something_to_draw() {
        let at = PickAt { left: 34.0, top: 480.0, col: 300.0, mask: Rect { x: -12, y: 380, w: 387, h: 347 } };
        let pick = PickBlock {
            at,
            combo: None,
            count: None,
            plan: None,
            maxed: None,
            cooldowns: vec![],
            fresh: true,
            why: Some(PickWhy { named: Some("Missile loop".into()), text: "Alternate Q and W.".into() }),
        };
        // The game loop builds one only with card marks; on its own it still keeps the window up.
        assert!(!Overlay { client: CLIENT, pick: Some(pick), ..Overlay::default() }.is_empty());
    }

    #[test]
    fn bench_labels_alone_are_something_to_draw() {
        let label = crate::bench::Label { slot: Rect { x: 528, y: 16, w: 72, h: 72 }, rate: 50.03 };
        assert!(!Overlay { client: CLIENT, bench: vec![label], ..Overlay::default() }.is_empty());
        assert!(Overlay { client: CLIENT, ..Overlay::default() }.is_empty());
    }

    /// Annie (1) offered Weapon of Destiny at `tier` (with a rate), beside 1001; her `wod` Rabadon's
    /// then Malignance, her candidates `list`, and the reasons with `line` as Weapon of Destiny's
    /// line for her (augur-data writes "First item: Rabadon's Deathcap" from her `wod[0]`).
    fn destiny_offer(
        tier: char,
        list: Vec<DestinyItem>,
        line: Option<&str>,
    ) -> (DataPack, StylePack, Reasons) {
        let mut pack = sample_pack();
        let name = "Weapon of Destiny".into();
        pack.augments.push(Augment { id: WEAPON_OF_DESTINY, name, rarity: Rarity::Prismatic, tags: vec![] });
        for (champion, letter, rate) in [(1, tier, 5300), (62, 'C', 4800)] {
            pack.tiers.get_mut(&champion).unwrap().push(letter);
            pack.rates.get_mut(&champion).unwrap().push(rate);
        }
        let mut styles = sample_styles(1);
        styles.items.extend([(3089, "Rabadon's Deathcap".to_string()), (3118, "Malignance".to_string())]);
        let annie = styles.champions.get_mut(&1).unwrap();
        (annie.wod, annie.destiny) = (vec![3089, 3118], list);
        let mut reasons = Reasons::default();
        if let Some(line) = line {
            reasons.strings.push(line.into());
            reasons.strong.entry(1).or_default().insert(WEAPON_OF_DESTINY, 0);
        }
        (pack, styles, reasons)
    }

    const AUTO: Option<&str> = Some("First item: Rabadon's Deathcap");

    fn two() -> Vec<DestinyItem> {
        vec![
            DestinyItem { id: 3089, rate: Some(5290), built: true, best: false },
            DestinyItem { id: 3118, rate: Some(5140), built: false, best: true },
        ]
    }

    /// The cards for 1001 (its note a style's), Weapon of Destiny and 1002 (no note), offered to Annie.
    fn offered(pack: &DataPack, styles: &StylePack, reasons: &Reasons) -> Vec<Card> {
        let s = Scene { reasons, ..scene(pack, styles, Some(1), &[], None) };
        Overlay::new(&s, Some(&[Some(1001), Some(WEAPON_OF_DESTINY), Some(1002)]), CLIENT, false).cards
    }

    fn candidates(card: &Card) -> Vec<(i64, Option<u16>)> {
        card.destiny.iter().map(|c| (c.item.id, c.rate)).collect()
    }

    #[test]
    fn the_weapon_of_destiny_card_shows_its_candidates_where_its_note_names_the_first() {
        let (pack, styles, reasons) = destiny_offer('S', two(), AUTO);
        let cards = offered(&pack, &styles, &reasons);
        assert_eq!(candidates(&cards[1]), vec![(3089, Some(5290)), (3118, Some(5140))]);
        assert_eq!(cards[1].destiny[0].item.name, "Rabadon's Deathcap");
        assert_eq!(cards[1].note.as_deref(), AUTO, "the text stays, for the log and without an icon");
        assert_eq!((cards[0].destiny.clone(), cards[2].destiny.clone()), (vec![], vec![]), "other cards");
        assert_eq!(cards[2].note, None, "the other cards' own: one with no note");
        let (pack, styles, reasons) = destiny_offer('?', two(), AUTO);
        let cards = offered(&pack, &styles, &reasons);
        assert_eq!(cards[1].grade, Grade::FewGames);
        assert_eq!(candidates(&cards[1]), vec![(3089, Some(5290)), (3118, Some(5140))], "few games too");
    }

    #[test]
    fn the_weapon_of_destiny_card_keeps_its_text_for_any_other_note_or_an_older_list() {
        let hand = Some("Rabadon's first, then Malignance");
        let (pack, styles, reasons) = destiny_offer('S', two(), hand);
        let cards = offered(&pack, &styles, &reasons);
        assert_eq!((cards[1].destiny.clone(), cards[1].note.as_deref()), (vec![], hand), "a hand line");
        let (pack, mut styles, reasons) = destiny_offer('S', two(), AUTO);
        styles.items.insert(3089, "Rabadon's".into());
        let cards = offered(&pack, &styles, &reasons);
        assert_eq!((cards[1].destiny.clone(), cards[1].note.as_deref()), (vec![], AUTO), "renamed since");
        let (pack, styles, reasons) = destiny_offer('S', vec![], AUTO);
        let cards = offered(&pack, &styles, &reasons);
        assert_eq!((cards[1].destiny.clone(), cards[1].note.as_deref()), (vec![], AUTO), "an older list");
        let (pack, mut styles, reasons) = destiny_offer('S', two(), AUTO);
        styles.styles[0].core.push(WEAPON_OF_DESTINY);
        let cards = offered(&pack, &styles, &reasons);
        assert_eq!(cards[1].note.as_deref(), Some("Unlocks Missile loop"), "a style's note comes first");
        assert_eq!(cards[1].destiny, vec![], "a style's note");
    }

    #[test]
    fn with_no_note_the_weapon_of_destiny_card_shows_its_candidates() {
        let best = vec![DestinyItem { id: 3118, rate: Some(5140), built: false, best: true }];
        let (pack, mut styles, reasons) = destiny_offer('S', best, None);
        styles.champions.get_mut(&1).unwrap().wod.clear();
        let cards = offered(&pack, &styles, &reasons);
        assert_eq!(
            (candidates(&cards[1]), cards[1].note.as_deref()),
            (vec![(3118, Some(5140))], None),
            "best only"
        );
        let (pack, styles, reasons) = destiny_offer('S', two(), None);
        let cards = offered(&pack, &styles, &reasons);
        assert_eq!(candidates(&cards[1]), vec![(3089, Some(5290)), (3118, Some(5140))], "its line left out");
        let (pack, styles, reasons) = destiny_offer('S', vec![], None);
        assert_eq!(offered(&pack, &styles, &reasons)[1].destiny, vec![], "an older list, no note");
    }

    #[test]
    fn with_a_finished_item_owned_the_weapon_of_destiny_card_names_no_first_item() {
        let (pack, mut styles, reasons) = destiny_offer('S', two(), AUTO);
        styles.item_gold.extend([(3157, 3250), (1026, 1250)]);
        let card = |styles: &StylePack, items: &[i64]| {
            let owns = Build { items: items.to_vec(), ..build(false) };
            let s = Scene { reasons: &reasons, ..scene(&pack, styles, Some(1), &[], Some(&owns)) };
            let slots = [Some(1001), Some(WEAPON_OF_DESTINY), Some(1002)];
            Overlay::new(&s, Some(&slots), CLIENT, false).cards.remove(1)
        };
        let wand = card(&styles, &[1026]);
        assert_eq!(
            (candidates(&wand), wand.note.as_deref()),
            (vec![(3089, Some(5290)), (3118, Some(5140))], AUTO),
            "a Blasting Wand is only a component"
        );
        let zhonyas = card(&styles, &[3157]);
        assert_eq!((zhonyas.destiny, zhonyas.note), (vec![], None), "Zhonya's is the one that grows");
        styles.styles[0].core.push(WEAPON_OF_DESTINY);
        let style = card(&styles, &[3157]);
        assert_eq!(style.note.as_deref(), Some("Unlocks Missile loop"), "a style's note isn't a first item");
    }
}
