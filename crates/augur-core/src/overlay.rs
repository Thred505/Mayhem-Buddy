//! What the overlay window draws at one moment: a mark on each card while the cards are up, the
//! lines under them, and the item panel while you're dead. Pure: the game loop builds it and the
//! window paints it. Card frames are in pixels of the game's client area, from its top-left corner.

use crate::geometry::{Layout, Rect, card_frames};
use crate::notes::{CORE_BUILD, ITEMS, Scene};
use crate::pack::Tier;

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
    /// The win rate the letter came from, in percent (54.2): none with few games or no data, or
    /// with a pack from before win rates.
    pub win_rate: Option<f32>,
    /// The margin note: "Strong with Goliath", "+60 haste → 145 / 220", …
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: i64,
    pub name: String,
}

/// The panel while you're dead.
#[derive(Clone, Debug, PartialEq)]
pub struct DeadPanel {
    /// The style's name, or "Core build" with no style started.
    pub title: String,
    /// "haste 85 / 220", when the style has a goal and the stats are fresh. With held ranks:
    /// "Keep Q at rank 1 · haste 85 / 255 (510 maxed)", and each " · " part is a row of its own.
    pub goal: Option<String>,
    /// Up to three items to buy, in order.
    pub items: Vec<Item>,
}

/// Everything the overlay shows. The default shows nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overlay {
    /// League's client area, in screen pixels: where the overlay window goes.
    pub client: Rect,
    /// One per card that was read, left to right. Empty while the cards aren't up.
    pub cards: Vec<Card>,
    /// While the cards are up: the card row, from the first card's left edge to the last card's
    /// right edge, read or not. The lines under the cards span it.
    pub row: Option<Rect>,
    /// The lines under the cards: none, one or two. Only with card marks.
    pub under: Vec<String>,
    /// While dead: the active style's panel, or Core build; never with the cards (they win).
    pub dead: Option<DeadPanel>,
}

impl Overlay {
    /// The overlay for `scene`. `cards` is the augment in each slot of the cards that are up (`None`
    /// while they aren't): three slots, or four on a Maestro screen. `client` is League's client
    /// area on screen.
    pub fn new(scene: &Scene, cards: Option<&[Option<i64>]>, client: Rect) -> Overlay {
        let Some(slots) = cards else {
            return Overlay { client, dead: dead(scene), ..Overlay::default() };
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
                Some(Card { frame, grade: Grade::of(tier), win_rate, note: scene.note(id).map(|n| n.text()) })
            })
            .collect();
        let under = if cards.is_empty() { Vec::new() } else { scene.under() };
        Overlay { client, cards, row, under, dead: None }
    }

    /// Nothing to draw: the overlay window can hide.
    pub fn is_empty(&self) -> bool {
        self.cards.is_empty() && self.dead.is_none()
    }
}

fn dead(scene: &Scene) -> Option<DeadPanel> {
    let d = scene.dead()?;
    let items = d
        .items
        .iter()
        .take(ITEMS)
        .filter_map(|id| scene.styles.items.get(id).map(|name| Item { id: *id, name: name.clone() }))
        .collect();
    let (title, goal) = match scene.active() {
        Some(style) => (style.name.clone(), scene.goal_line()),
        None => (CORE_BUILD.to_string(), None),
    };
    Some(DeadPanel { title, goal, items })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{DataPack, sample_pack};
    use crate::reasons::Reasons;
    use crate::riot::Build;
    use crate::styles::{Hold, StylePack, sample_styles};
    use std::collections::BTreeMap;
    use std::sync::LazyLock;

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
        let o = Overlay::new(&s, Some(&[Some(1001), Some(1002), Some(1003)]), CLIENT);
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
        assert!(o.under.is_empty() && o.dead.is_none() && !o.is_empty(), "{o:?}");
    }

    #[test]
    fn a_card_not_read_gets_no_mark_and_no_data_reads_as_few_games() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let s = scene(&pack, &styles, Some(1), &[], None);
        let o = Overlay::new(&s, Some(&[Some(1001), None, Some(1004)]), CLIENT);
        let marks: Vec<(i32, Grade)> = o.cards.iter().map(|c| (c.frame.x, c.grade)).collect();
        assert_eq!(marks, vec![(443, Grade::Letter('S')), (1179, Grade::FewGames)]);
        assert_eq!(o.row, Some(Rect { x: 443, y: 227, w: 1034, h: 464 }), "the row counts every card");
        let none = scene(&pack, &styles, None, &[], None);
        let o = Overlay::new(&none, Some(&[Some(1001), Some(1002), Some(1003)]), CLIENT);
        assert!(o.cards.iter().all(|c| c.grade == Grade::FewGames), "no champion yet");
        assert!(o.cards.iter().all(|c| c.win_rate.is_none()), "no champion, no numbers");
    }

    #[test]
    fn four_slots_are_the_maestro_screen() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let s = scene(&pack, &styles, Some(62), &[], None);
        let o = Overlay::new(&s, Some(&[Some(1001), Some(1002), Some(1003), Some(1004)]), CLIENT);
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
    fn the_lines_under_the_cards_come_with_the_cards() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(false);
        let s = scene(&pack, &styles, Some(1), &[1001], Some(&b));
        let o = Overlay::new(&s, Some(&[Some(1002), Some(1003), Some(1004)]), CLIENT);
        assert_eq!(o.cards[1].note.as_deref(), Some("+60 haste → 145 / 135"));
        assert_eq!(o.under, vec!["Missile loop: Alternate Q and W.", "haste 85 / 135 · Q 2.2 s, W 7.6 s"]);
        let unread = Overlay::new(&s, Some(&[None, None, None]), CLIENT);
        assert!(unread.cards.is_empty() && unread.under.is_empty(), "no marks, no lines");
        assert!(unread.is_empty() && unread.row.is_some());
        let gone = Overlay::new(&s, None, CLIENT);
        assert!(gone.under.is_empty() && gone.row.is_none(), "no cards, no lines");
    }

    #[test]
    fn while_dead_the_panel_shows_unless_the_cards_are_up() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(true);
        let s = scene(&pack, &styles, Some(1), &[1001], Some(&b));
        let o = Overlay::new(&s, None, CLIENT);
        let panel = DeadPanel {
            title: "Missile loop".into(),
            goal: Some("haste 85 / 135".into()),
            items: vec![Item { id: 3118, name: "Malignance".into() }],
        };
        assert_eq!(o.dead, Some(panel));
        assert!(o.cards.is_empty() && !o.is_empty());
        let both = Overlay::new(&s, Some(&[Some(1002), Some(1003), Some(1004)]), CLIENT);
        assert!(both.dead.is_none() && !both.cards.is_empty(), "the cards win");
        let fresh = build(true);
        let none = scene(&pack, &styles, Some(1), &[], Some(&fresh));
        let o = Overlay::new(&none, None, CLIENT);
        let core = DeadPanel {
            title: "Core build".into(),
            goal: None,
            items: vec![Item { id: 3118, name: "Malignance".into() }],
        };
        assert_eq!(o.dead, Some(core), "no style started: the core build");
        assert!(!o.is_empty());
        let wukong = scene(&pack, &styles, Some(62), &[1002], Some(&b));
        let o = Overlay::new(&wukong, None, CLIENT);
        let panel = o.dead.expect("Waltz Wukong is started");
        assert_eq!((panel.title.as_str(), panel.goal), ("Waltz Wukong", None), "a style without a goal");
        assert_eq!(panel.items, vec![Item { id: 4629, name: "Cosmic Drive".into() }]);
    }

    #[test]
    fn a_hold_reaches_the_lines_under_the_cards_and_the_panel() {
        let pack = sample_pack();
        let mut styles = sample_styles(1);
        let hold = Hold { ranks: BTreeMap::from([("W".to_string(), 1)]), value: 75.0 };
        styles.styles[0].targets.get_mut(&1).unwrap().hold = Some(hold);
        let alive = build(false);
        let s = scene(&pack, &styles, Some(1), &[1001], Some(&alive));
        let o = Overlay::new(&s, Some(&[Some(1002), Some(1003), Some(1004)]), CLIENT);
        assert_eq!(o.under[1], "Keep W at rank 1 · haste 85 / 75 (135 maxed) · Q 2.2 s, W 7.6 s");
        let dead = build(true);
        let s = scene(&pack, &styles, Some(1), &[1001], Some(&dead));
        let panel = Overlay::new(&s, None, CLIENT).dead.unwrap();
        assert_eq!(panel.title, "Missile loop");
        assert_eq!(panel.goal.as_deref(), Some("Keep W at rank 1 · haste 85 / 75 (135 maxed)"));
    }

    #[test]
    fn alive_without_cards_there_is_nothing_to_draw() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(false);
        let s = scene(&pack, &styles, Some(1), &[1001], Some(&b));
        assert!(Overlay::new(&s, None, CLIENT).is_empty());
        let owns_core = Build { dead: true, items: vec![3118], ..build(false) };
        let s = scene(&pack, &styles, Some(1), &[], Some(&owns_core));
        assert!(Overlay::new(&s, None, CLIENT).is_empty(), "dead, no style, every core item owned");
        assert!(Overlay::default().is_empty());
    }
}
