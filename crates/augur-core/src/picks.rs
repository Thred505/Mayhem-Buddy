//! The pick tracker: turns what the card reader saw, and where the player clicked, into picks.
//! A click inside a card's click area chooses it; a name change in that card's slot afterwards means the
//! click was a reroll. Once the cards have gone from view after a card was chosen (or clicked as they
//! went), a click made while they can't be read (what's under the cursor once a pick makes them go: the
//! shop, while dead, passes the pixel check unread) doesn't change it, unless the cards are read in view
//! three times after the choice. Cards that go from view with a card chosen are that pick. Cards that go
//! without one are hidden (the scoreboard, a popup, the shop, the game's hide button), not picked:
//! they come back, or another screen (or the game's end) closes them as an unknown pick. Cards the
//! pixel check still sees but can't be read (a tooltip over the titles) are in view. Augur never
//! guesses. "A run of missed looks closes the cards" and "two of the same cards back means the same
//! screen" are Hexsight's rules from real games (adapted from Hexsight (github.com/bard58/hexsight,
//! MIT; see THIRD-PARTY-NOTICES.md)).

use crate::game::EVENT_CARDS;
use crate::geometry::{Rect, reroll_zone};

/// Looks without cards in a row before the cards count as gone: about a second at the cards-up
/// pace (`game::SCAN_CARDS`), so a flicker or a reroll's flip doesn't count.
const MISSES_TO_CLOSE: u8 = 5;
/// Unread looks (the pixel check sees cards, fewer than two names read) before the cards count as
/// hidden: 15 s at the cards-up pace. A tooltip over the titles lasts as long as the hover.
const UNREAD_TO_HIDE: u8 = 75;
/// Cards back in this many of the slots of the screen that just closed: the same screen.
const SAME_SCREEN: usize = 2;
/// Clicks held at most: the last ones.
const HELD_MAX: usize = 4;
/// Reads of the same cards after a choice made while they weren't read: if they're still read after
/// this many, that click wasn't the pick (a pick makes them go). The show control, a popup's close.
/// Also how long a choice (or a click as the cards went) stands against unread clicks once the cards
/// went from view after it (`Event::Kept`).
const TENTATIVE_READS: u8 = 3;
/// Looks at the next cards in view, read or not, within which they must go from view for clicks moved to them
/// from the cards before (`Made::Before`) to be their pick: a card the game takes makes its cards go at once.
/// A look without them pauses the count until they read again.
const MOVED_LOOKS: u8 = 3;
/// Looks that read a card's name as it was before a click on its reroll button, after which that click
/// changed nothing: 2 s at the cards-up pace (`game::SCAN_CARDS`). A reroll's new name reads within about a
/// second of its click.
const REROLL_WAIT: u8 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Known(i64),
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The cards came up, or their number changed: the augment in each slot, left to right, when
    /// it was read.
    Shown(Vec<Option<i64>>),
    Rerolled {
        slot: usize,
        from: i64,
        to: i64,
    },
    /// Card `slot` went unread at the first look since a click on its reroll button that read the
    /// other cards: it may be another card now, so its name `from` goes until it reads.
    RerollUnread {
        slot: usize,
        from: i64,
    },
    /// Card `slot`'s name read for the first time, after the cards came up.
    ReadLate {
        slot: usize,
        id: i64,
    },
    /// A click inside the click area of card `slot`, at (`x`, `y`) in screen pixels, made `how`;
    /// `earlier`, the card chosen (or clicked as the cards went) before it.
    Chose {
        slot: usize,
        x: i32,
        y: i32,
        how: Made,
        earlier: Option<Earlier>,
    },
    /// A click on card `slot` made after an unread look, once the cards had gone from view since
    /// card `earlier.slot` was chosen (or clicked as they went) and before they were read in view
    /// `TENTATIVE_READS` times: that card stays chosen, as firm or tentative as it was, and one clicked as
    /// they went stays the card the cards went with.
    Kept {
        slot: usize,
        x: i32,
        y: i32,
        earlier: Earlier,
    },
    /// The card a click chose while the cards weren't read, still read `TENTATIVE_READS` reads
    /// later: that click wasn't the pick.
    ChoiceDropped(usize),
    /// A click outside every card's click area, in screen pixels. `held` when it was made while the
    /// cards were out of view.
    Outside {
        x: i32,
        y: i32,
        held: bool,
    },
    /// Card `slot` changed after a click on it: that click was a reroll.
    ChoiceCleared(usize),
    /// Clicks counted on the cards up as made before they read (`Made::Before`) weren't their pick: these
    /// cards stayed in view three looks, or had a choice made, the card chosen rerolled or cleared, or none
    /// chosen by those clicks. The clicks were on the cards before, whose pick (the newest) becomes what they
    /// made it there, as when they're counted there: card `slot`, `id` when its name was read.
    PickMoved {
        slot: usize,
        id: Option<i64>,
    },
    Picked(i64),
    /// The card clicked as the cards went out of view, which didn't come back: the pick.
    PickedGoing(i64),
    /// The cards closed with no pick known. `clicks` is how many clicks the screen got while in
    /// view; `clicked` the card chosen, when its name was never read.
    UnknownPick {
        clicks: usize,
        clicked: Option<usize>,
    },
    /// The cards went from view with no card chosen: hidden, not picked. `clicks` so far; `went`
    /// the card clicked as they went, if any.
    Hidden {
        clicks: usize,
        went: Option<usize>,
    },
    /// The hidden cards are back.
    Back,
    /// The cards picked are back: that close wasn't a pick, and its pick is dropped.
    Reopened,
}

/// How a click on the cards was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    /// With the last look reading the cards: the choice is firm.
    InView,
    /// After an unread look (the pixel check saw cards, fewer than two names read): tentative.
    Unread,
    /// While the cards were out of view, held until a look read them: tentative.
    Held,
    /// After the cards went unread with a card chosen (or clicked as they went), before a look read the
    /// next cards, and counted on them: tentative.
    Before,
}

/// Looks since a card was chosen: ones that read the cards, ones the pixel check said had cards
/// but that read fewer than two names, and ones without the cards. Each stops at `u16::MAX`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Looks {
    pub read: u16,
    pub unread: u16,
    pub gone: u16,
}

impl Looks {
    /// All the looks counted.
    pub fn total(self) -> u32 {
        u32::from(self.read) + u32::from(self.unread) + u32::from(self.gone)
    }

    /// The looks counted since `earlier`, an earlier count of the same choice's.
    fn after(self, earlier: Looks) -> Looks {
        Looks {
            read: self.read.saturating_sub(earlier.read),
            unread: self.unread.saturating_sub(earlier.unread),
            gone: self.gone.saturating_sub(earlier.gone),
        }
    }
}

/// The card chosen (or clicked as the cards went) before a click on the cards, and the looks since that
/// click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Earlier {
    pub slot: usize,
    pub looks: Looks,
}

/// Clicks made before these cards read were counted on them (`Made::Before`); counted on the cards before,
/// they'd have left another card chosen there. While it's set a card is chosen on these cards: whatever
/// clears that choice also moves the clicks back (`Tracker::moved_back`).
#[derive(Clone, Copy, Debug)]
struct Moved {
    /// That card, on the cards before.
    there: usize,
    /// Its augment, as a pick of it there would have it (`Screen::name_of`).
    id: Option<i64>,
    /// Looks at these cards in view since.
    looks: u8,
    /// These cards showed the clicks weren't their pick: they were in view and taking clicks since (a choice
    /// made at a look that read them or by a click in view, the card chosen rerolled or cleared), the clicks
    /// chose none of them, or they were still in view at the `MOVED_LOOKS`th look.
    lost: bool,
    /// A look without these cards came since their last look in view. The count waits for them to read again:
    /// unread looks meanwhile may be another screen (the shards, the shop). A choice made meanwhile tells only
    /// if they read again.
    paused: bool,
}

/// A click on a card's reroll button that no look has shown the end of yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Reroll {
    /// Looks since the click that read the card's name as it was.
    same: u8,
    /// The card was chosen when its reroll was clicked, and no card has been chosen since.
    before: bool,
}

/// The name a card had before a look left it unread, kept until it reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Was {
    id: i64,
    /// The look said so (`Event::RerollUnread`); without one, the same name back says nothing.
    said: bool,
}

/// A look read the card since its reroll click; after `REROLL_WAIT` such looks the click changed nothing.
fn read_again(r: Option<Reroll>) -> Option<Reroll> {
    r.map(|r| Reroll { same: r.same.saturating_add(1), ..r }).filter(|r| r.same < REROLL_WAIT)
}

/// A card chosen (or clicked as they went) before a click with the cards unread stands against it
/// (`Event::Kept`): the cards went from view after it was clicked, and haven't read three times since.
fn stands(looks: Looks) -> bool {
    looks.gone > 0 && looks.read < u16::from(TENTATIVE_READS)
}

#[derive(Debug)]
struct Screen {
    slots: Vec<Option<i64>>,
    frames: Vec<Rect>,
    chosen: Option<usize>,
    /// Reads left before a tentative choice is dropped; 0 for a firm one (or none).
    tentative: u8,
    /// Looks since the last click that chose a card or, with none chosen, was made as the cards went (before
    /// either, since the cards came up).
    since: Looks,
    /// Looks without the cards since the last read.
    misses: u8,
    /// Unread looks since the last read.
    unread: u8,
    clicks: usize,
    /// Gone from view with no card chosen (`Event::Hidden`).
    hidden: bool,
    /// The last look's pixel check said no (or, with the marks up, it read fewer than two names):
    /// the cards were out of view, so a click now waits for the next look.
    away: bool,
    /// The last look was unread: a click now chooses, tentatively, or with a card chosen (or clicked as
    /// they went) waits for a look that tells which cards it was on.
    unread_last: bool,
    /// Clicks waiting for a look that reads the same cards, in screen pixels, the last `HELD_MAX`.
    held: Vec<(i32, i32)>,
    /// Clicks on a card after a look left the cards unread with one chosen (or clicked as they went), in
    /// screen pixels, each with the looks since that choice (or click) when it was made; the last `HELD_MAX`.
    /// The cards may be another set coming in: the next look that reads cards, or finds none, says which they
    /// were on. If the choice drops first (`Screen::moved`), they were on these cards, and a click on a card
    /// decided at once decides them before it.
    pending: Vec<(i32, i32, Looks)>,
    /// Set when clicks made before these cards read were counted on them and would have left another card
    /// chosen on the cards before: these cards must go from view within `MOVED_LOOKS` of their looks in view,
    /// taking no other choice, for those clicks to be their pick (`Tracker::moved_back`).
    moved: Option<Moved>,
    /// The card of the last click inside a click area after a pixel "no", before the hide.
    went: Option<usize>,
    /// A click on each card's reroll button, until a look shows what it did (`Reroll`).
    reroll: [Option<Reroll>; 4],
    /// The name each card had before it went unread since a click on its reroll button (or with no clicks to go
    /// by): it still counts when telling another screen from a reroll, until the card reads.
    was: [Option<Was>; 4],
}

impl Screen {
    fn new(slots: &[Option<i64>], frames: Vec<Rect>, clicks: usize) -> Screen {
        Screen {
            slots: slots.to_vec(),
            frames,
            chosen: None,
            tentative: 0,
            since: Looks::default(),
            misses: 0,
            unread: 0,
            clicks,
            hidden: false,
            away: false,
            unread_last: false,
            held: Vec::new(),
            pending: Vec::new(),
            moved: None,
            went: None,
            reroll: [None; 4],
            was: [None; 4],
        }
    }

    /// The card whose click area (`x`, `y`) is in.
    fn frame_of(&self, x: i32, y: i32) -> Option<usize> {
        self.frames.iter().position(|f| x >= f.x && x < f.x + f.w && y >= f.y && y < f.y + f.h)
    }

    /// The card whose reroll button (`x`, `y`) is on: the strip under its click area (`reroll_zone`).
    fn reroll_of(&self, x: i32, y: i32) -> Option<usize> {
        self.frames
            .iter()
            .map(|f| reroll_zone(*f))
            .position(|z| x >= z.x && x < z.x + z.w && y >= z.y && y < z.y + z.h)
    }

    /// A click on the cards: it chooses the card whose click area it's in, unless the card chosen (or
    /// clicked as they went) stands (`Event::Kept`).
    fn choose(&mut self, x: i32, y: i32, how: Made) -> Event {
        self.clicks += 1;
        let Some(slot) = self.frame_of(x, y) else {
            self.reroll_clicked(x, y, how);
            return Event::Outside { x, y, held: how == Made::Held };
        };
        let earlier = self.chosen.or(self.went).map(|k| Earlier { slot: k, looks: self.since });
        // A pick makes the cards go after a read, and what's under the cursor then (the shop, while dead) can
        // pass the pixel check unread, its items where the cards were. So once the cards have gone from view
        // after a choice (or a click as they went), a click after an unread look, on any card, leaves it
        // until they're read in view again. A click in view follows a look that read them, and a held one
        // counts only with one: those choose as they always did.
        if how == Made::Unread
            && let Some(e) = earlier.filter(|e| stands(e.looks))
        {
            return Event::Kept { slot, x, y, earlier: e };
        }
        self.chosen = Some(slot);
        self.moved_lost();
        self.tentative = if how == Made::InView { 0 } else { TENTATIVE_READS };
        self.since = Looks::default();
        // Reroll clicks before this choice: their cards weren't chosen before them any more. One chosen in view
        // after a look read its name since its reroll click: the player saw that name.
        for r in self.reroll.iter_mut().flatten() {
            r.before = false;
        }
        if let Some(r) = self.reroll.get_mut(slot)
            && how == Made::InView
            && r.is_some_and(|r| r.same > 0)
        {
            *r = None;
        }
        Event::Chose { slot, x, y, how, earlier }
    }

    /// A click outside the click areas, made `how`: on a card's reroll button, it waits for a look that shows
    /// what it did. Not after an unread look with a card clicked: what's under the cursor then may be the next
    /// screen, as for the marks (`Tracker::unread_after_choice`).
    fn reroll_clicked(&mut self, x: i32, y: i32, how: Made) {
        if how == Made::Unread && self.chosen.or(self.went).is_some() {
            return;
        }
        if let Some(k) = self.reroll_of(x, y)
            && let Some(r) = self.reroll.get_mut(k)
        {
            *r = Some(Reroll { same: 0, before: self.chosen == Some(k) });
        }
    }

    /// The augment on card `k`, unless its reroll was clicked and no look has read it since: which card a click
    /// then took can't be known. A choice of it made before that click and standing since keeps its name: a
    /// reroll never makes the cards go, so if they go, that click took it.
    fn name_of(&self, k: usize) -> Option<i64> {
        let chosen_before = |r: &Reroll| r.before && self.chosen == Some(k);
        let unseen = self.reroll.get(k).copied().flatten().is_some_and(|r| r.same == 0 && !chosen_before(&r));
        self.slots.get(k).copied().flatten().filter(|_| !unseen)
    }

    /// The clicks pending, on these cards: each chooses as it would have when it was made, with the looks
    /// counted then (`Event::Kept`, or a tentative `Event::Chose`), save that a click as the cards went no
    /// longer stands once a look reads them or at the long unread close.
    fn resolve(&mut self) -> Vec<Event> {
        let (now, mut base) = (self.since, Looks::default());
        let mut out = Vec::new();
        for (x, y, at) in std::mem::take(&mut self.pending) {
            self.since = at.after(base);
            let event = self.choose(x, y, Made::Unread);
            if matches!(event, Event::Chose { .. }) {
                base = at;
            }
            self.since = now.after(base);
            out.push(event);
        }
        out
    }

    /// The card the clicks pending would leave chosen on these cards (or standing, clicked as they went), as
    /// `resolve` counts them, without choosing it.
    fn chosen_if_resolved(&self) -> Option<usize> {
        let (mut chosen, mut base) = (self.chosen.or(self.went), Looks::default());
        for &(x, y, at) in &self.pending {
            if let Some(slot) = self.frame_of(x, y)
                && !(chosen.is_some() && stands(at.after(base)))
            {
                (chosen, base) = (Some(slot), at);
            }
        }
        chosen
    }

    /// These cards were in view and taking clicks: clicks moved here from the cards before weren't their pick.
    fn moved_lost(&mut self) {
        if let Some(m) = &mut self.moved {
            m.lost = true;
        }
    }

    /// One more look at these cards in view after clicks were moved here; `read` when it read them, which ends
    /// a pause. At the `MOVED_LOOKS`th they're still up: the game didn't take those clicks here, so they were on
    /// the cards before. The choice they made here drops, unless another has been made since.
    fn moved_look(&mut self, read: bool) -> Option<Event> {
        let m = self.moved.as_mut()?;
        m.paused &= !read;
        if m.paused {
            return None;
        }
        m.looks += 1;
        if m.looks < MOVED_LOOKS || m.lost {
            return None;
        }
        m.lost = true;
        let k = self.chosen.take()?;
        self.tentative = 0;
        Some(Event::ChoiceDropped(k))
    }
}

#[derive(Debug, Default)]
pub struct Tracker {
    screen: Option<Screen>,
    /// The slots and click count of the screen the newest pick came from: set as it closes (a hide
    /// that settles closes too). Kept through a new screen shown at the close; taken when cards
    /// show after none were up.
    closed: Option<(Vec<Option<i64>>, usize)>,
    picks: Vec<Pick>,
    /// The mouse hook gives no clicks (`clicks_seen`).
    no_clicks: bool,
}

impl Tracker {
    /// What the same game, started again after its session was lost, goes on from: its picks, and the screen
    /// the newest came from, so those cards back are that screen again (`Event::Reopened`). No cards up.
    pub fn for_restart(&self) -> Tracker {
        Tracker { screen: None, closed: self.closed.clone(), picks: self.picks.clone(), no_clicks: false }
    }

    /// The picks so far, in order.
    pub fn picks(&self) -> &[Pick] {
        &self.picks
    }

    /// The augments picked so far, in order, for the notes.
    pub fn known(&self) -> Vec<i64> {
        self.picks.iter().filter_map(|p| if let Pick::Known(id) = p { Some(*id) } else { None }).collect()
    }

    /// The slots of the screen the newest pick came from, as it closed (the runner's pick count reads it
    /// as the pick lands). A pick clicked as the cards went lands at the settle, the next screen or
    /// the game's end: each time this is still that hidden screen, never the next one.
    pub fn closed(&self) -> Option<&[Option<i64>]> {
        self.closed.as_ref().map(|(slots, _)| slots.as_slice())
    }

    /// Whether the mouse hook gives clicks. Without them a card left unread can't be told rerolled from hovered,
    /// so it shows no name until it reads.
    pub fn clicks_seen(&mut self, seen: bool) {
        self.no_clicks = !seen;
    }

    /// The cards are up and in view.
    pub fn cards_up(&self) -> bool {
        self.screen.as_ref().is_some_and(|s| !s.hidden)
    }

    /// The cards went from view with no card chosen, and haven't come back.
    pub fn hidden(&self) -> bool {
        self.screen.as_ref().is_some_and(|s| s.hidden)
    }

    /// The augment in each slot of the cards in view.
    pub fn slots(&self) -> Option<Vec<Option<i64>>> {
        self.screen.as_ref().filter(|s| !s.hidden).map(|s| s.slots.clone())
    }

    /// The augment on the card chosen on the cards in view, while they haven't closed: its pick lands at
    /// the close. `None` with no card chosen, or one whose name wasn't read.
    pub fn choosing(&self) -> Option<i64> {
        let s = self.screen.as_ref().filter(|s| !s.hidden)?;
        s.name_of(s.chosen?)
    }

    /// The card chosen on the cards in view (or, with none chosen, the card clicked as they went),
    /// when the last look, before or after the click, found cards it couldn't read: another screen in
    /// their frame (the shard cards that can follow a pick, the shop while dead), a hover the click was
    /// made in, or one after a click the game didn't take. Their marks go until a look reads cards.
    /// `None` with no card clicked: an unread look then is a hover over the titles.
    pub fn unread_after_choice(&self) -> Option<usize> {
        let s = self.screen.as_ref().filter(|s| s.unread_last)?;
        s.chosen.or(s.went)
    }

    /// A click on a card since the last look waits for the next to tell which cards it was on
    /// (`Screen::pending`). If the next set is coming in and the click took a card, that look may be
    /// the last to show the set.
    pub fn just_clicked(&self) -> bool {
        self.screen.as_ref().is_some_and(|s| s.pending.last().is_some_and(|&(_, _, at)| at == s.since))
    }

    /// The cards in view showed that clicks counted on them as made before they read weren't their pick
    /// (`Screen::moved`): those clicks were on the cards before, whose pick, the newest, becomes what they made
    /// it there.
    fn moved_back(&mut self) -> Option<Event> {
        let s = self.screen.as_mut()?;
        let Some(Moved { there, id, lost: true, paused: false, .. }) = s.moved else { return None };
        s.moved = None;
        self.closed.as_ref()?;
        *self.picks.last_mut()? = id.map_or(Pick::Unknown, Pick::Known);
        Some(Event::PickMoved { slot: there, id })
    }

    /// A look that read the cards: the augment read in each slot, and each card's click area on
    /// screen (one per slot).
    pub fn seen(&mut self, slots: &[Option<i64>], frames: Vec<Rect>) -> Vec<Event> {
        let mut out = Vec::new();
        let blind = self.no_clicks;
        if let Some(s) = self.screen.as_mut() {
            // A card that went unread since its reroll click counts with the name it had (`was`).
            let (mut changed, mut same) = (0usize, 0);
            for ((a, w), b) in s.slots.iter().zip(&s.was).zip(slots) {
                if let (Some(a), Some(b)) = (a.or(w.map(|w| w.id)), b) {
                    if a == *b {
                        same += 1;
                    } else {
                        changed += 1;
                    }
                }
            }
            // After a hide, which can last minutes, the same screen needs two cards the same, or
            // one and none changed. A screen in view only has to tell a reroll (one card changed)
            // from another screen.
            let back = same >= SAME_SCREEN || (same >= 1 && changed == 0);
            let other = changed >= 2 || (s.hidden && (s.slots.len() != slots.len() || !back));
            if other {
                // Clicks pending since the cards went unread were on these new cards, unless the card chosen
                // read three times after its click: the game didn't take it, so the cards stayed and the
                // clicks were on them. Or unless no card is chosen or clicked as they went: the choice
                // dropped as these cards stayed in view after the clicks.
                let stayed = s.since.read >= u16::from(TENTATIVE_READS) || s.chosen.or(s.went).is_none();
                let mut out = if stayed { s.resolve() } else { Vec::new() };
                // What they'd have made the pick here: if the new cards show they weren't theirs, it's that.
                let (had, then) = (s.chosen.or(s.went), s.chosen_if_resolved());
                let then_id = then.and_then(|k| s.name_of(k));
                let pending = std::mem::take(&mut s.pending);
                out.extend(self.close());
                let mut next = Screen::new(slots, frames, 0);
                out.push(Event::Shown(slots.to_vec()));
                out.extend(pending.into_iter().map(|(x, y, _)| next.choose(x, y, Made::Before)));
                // After the clicks' own choices, which mustn't count as another made. With none made (they
                // weren't in these cards' frames) they were on the cards before.
                if then != had
                    && let Some(there) = then
                {
                    next.moved = Some(Moved {
                        there,
                        id: then_id,
                        looks: 0,
                        lost: next.chosen.is_none(),
                        paused: false,
                    });
                }
                self.screen = Some(next);
                out.extend(self.moved_back());
                return out;
            }
            // Clicks pending for this look: it reads these cards, so they were on them, and a click as they
            // went wasn't the pick. Before this look counts.
            s.went = None;
            out.extend(s.resolve());
            out.extend(s.moved_look(true));
            let was_hidden = std::mem::take(&mut s.hidden);
            let held = std::mem::take(&mut s.held);
            (s.misses, s.unread, s.away, s.unread_last, s.went) = (0, 0, false, false, None);
            s.since.read = s.since.read.saturating_add(1);
            s.frames = frames;
            if s.slots.len() != slots.len() {
                // Read as three cards, then four (or back): start the slots again.
                (s.slots, s.chosen, s.tentative) = (slots.to_vec(), None, 0);
                (s.reroll, s.was) = ([None; 4], [None; 4]);
                s.moved_lost();
                out.push(Event::Shown(slots.to_vec()));
                out.extend(self.moved_back());
                return out;
            }
            if was_hidden {
                out.push(Event::Back);
                // Back on one card: a slot this look didn't read may hold another screen's card.
                if same < SAME_SCREEN {
                    for (k, (old, new)) in s.slots.iter_mut().zip(slots).enumerate() {
                        if new.is_none() {
                            *old = None;
                            if let Some(was) = s.was.get_mut(k) {
                                *was = None;
                            }
                        }
                    }
                }
            }
            // A tentative choice the cards outlast: that click wasn't the pick.
            if s.tentative > 0 {
                s.tentative -= 1;
                if s.tentative == 0
                    && let Some(k) = s.chosen.take()
                {
                    out.push(Event::ChoiceDropped(k));
                }
            }
            // Clicks waiting for this look: it reads the cards, so they were on them. Before the
            // rerolls, so a held click on a card that changed is cleared as one.
            for (x, y) in held {
                out.push(s.choose(x, y, Made::Held));
            }
            for (k, &read) in slots.iter().enumerate() {
                match (s.slots[k], read) {
                    (Some(from), Some(to)) if from != to => {
                        out.push(Event::Rerolled { slot: k, from, to });
                        if s.chosen == Some(k) {
                            (s.chosen, s.tentative) = (None, 0);
                            s.moved_lost();
                            out.push(Event::ChoiceCleared(k));
                        }
                        s.slots[k] = Some(to);
                        if let Some(r) = s.reroll.get_mut(k) {
                            *r = None;
                        }
                    }
                    // The same name: a reroll click changed nothing yet, or, after `REROLL_WAIT` such looks,
                    // at all.
                    (Some(_), Some(_)) => {
                        if let Some(r) = s.reroll.get_mut(k) {
                            *r = read_again(*r);
                        }
                    }
                    // Unread since a click on its reroll button, the other cards read: it may be another card
                    // now. Its name goes; a choice of it made before that click goes too, as a reroll's does.
                    // With no clicks to go by, any card left unread may be: its name goes without a word.
                    (Some(from), None) if s.reroll.get(k).is_some_and(|r| r.is_some() || blind) => {
                        let r = s.reroll[k].take();
                        (s.slots[k], s.was[k]) = (None, Some(Was { id: from, said: r.is_some() }));
                        if r.is_some() {
                            out.push(Event::RerollUnread { slot: k, from });
                        }
                        if r.is_some_and(|r| r.before) && s.chosen == Some(k) {
                            (s.chosen, s.tentative) = (None, 0);
                            s.moved_lost();
                            out.push(Event::ChoiceCleared(k));
                        }
                    }
                    // Read late: a read since a reroll click, which may still be the card from before it.
                    (None, Some(to)) => {
                        s.slots[k] = Some(to);
                        if let Some(r) = s.reroll.get_mut(k) {
                            *r = read_again(*r);
                        }
                        match s.was.get_mut(k).and_then(Option::take) {
                            // Its name gone without a word: back the same, nothing to say; another, a reroll.
                            Some(Was { id, said: false }) if id == to => {}
                            Some(Was { id: from, said: false }) => {
                                out.push(Event::Rerolled { slot: k, from, to })
                            }
                            _ => out.push(Event::ReadLate { slot: k, id: to }),
                        }
                    }
                    _ => {}
                }
            }
            out.extend(self.moved_back());
            return out;
        }
        let mut clicks = 0;
        if let Some((last, kept)) = self.closed.take() {
            let same = slots.iter().flatten().filter(|id| last.contains(&Some(**id))).count();
            if same >= SAME_SCREEN {
                self.picks.pop();
                out.push(Event::Reopened);
                clicks = kept;
            }
        }
        self.screen = Some(Screen::new(slots, frames, clicks));
        out.push(Event::Shown(slots.to_vec()));
        out
    }

    /// A look whose pixel check said no (or, with the marks up, that read fewer than two names).
    pub fn missed(&mut self) -> Vec<Event> {
        self.miss(false)
    }

    /// A look whose pixel check saw cards but that read fewer than two names: a tooltip, the cards
    /// fading in, or the shop. The cards are in view: a click now is on them, tentatively; with a card
    /// chosen (or clicked as they went) it waits for a look that tells which cards it was on: these
    /// (`Event::Kept` or `Event::Chose`, as when it was made) or the next set's (`Made::Before`).
    pub fn unread(&mut self) -> Vec<Event> {
        self.miss(true)
    }

    fn miss(&mut self, seen_by_pixels: bool) -> Vec<Event> {
        let Some(s) = self.screen.as_mut() else { return vec![] };
        if s.hidden {
            // Clicks while hidden count only with a look that reads the same cards; a look the
            // pixel check says has cards keeps them for it.
            if !seen_by_pixels {
                s.held.clear();
            }
            return vec![];
        }
        let mut out = if seen_by_pixels {
            (s.away, s.unread_last) = (false, true);
            s.unread = s.unread.saturating_add(1);
            s.since.unread = s.since.unread.saturating_add(1);
            // Still in view: one more look for clicks moved here, unless their count is paused.
            let dropped = s.moved_look(false);
            if s.unread < UNREAD_TO_HIDE {
                // Clicks pending stay for a look that reads cards or finds none.
                let mut out: Vec<Event> = dropped.into_iter().collect();
                out.extend(self.moved_back());
                return out;
            }
            // The cards stayed in view by the pixel check all that time: a click as they went
            // wasn't the pick, and clicks pending were on them.
            s.went = None;
            s.resolve()
        } else {
            // The cards went: clicks pending count as they would have when they were made, before
            // this look.
            let out = s.resolve();
            // The cards went from view: the count for clicks moved here waits for them to read again.
            if let Some(m) = &mut s.moved {
                m.paused = true;
            }
            s.held.clear();
            (s.away, s.unread_last) = (true, false);
            s.misses = s.misses.saturating_add(1);
            s.since.gone = s.since.gone.saturating_add(1);
            if s.misses < MISSES_TO_CLOSE {
                return out;
            }
            out
        };
        if s.chosen.is_some() {
            out.extend(self.close());
            return out;
        }
        (s.hidden, s.misses, s.unread, s.away) = (true, 0, 0, true);
        out.push(Event::Hidden { clicks: s.clicks, went: s.went });
        out
    }

    /// A look that couldn't capture: held clicks can't be checked against it, so they go. Clicks
    /// pending for a look that reads cards wait on.
    pub fn no_look(&mut self) {
        if let Some(s) = self.screen.as_mut() {
            s.held.clear();
        }
    }

    /// The hide outlasted the watch with no Back: the card clicked as the cards went is the pick, and the cards
    /// close with it, as a pick's do (`close`). Their slots stay in `closed`, so the same cards back still undo it
    /// (`Reopened`) at the next look that reads two of them; the mouse hook and the click check stop, as at any
    /// close. Nothing without such a click: those cards stay hidden.
    pub fn settle(&mut self) -> Vec<Event> {
        if !self.screen.as_ref().is_some_and(|s| s.hidden && s.went.is_some()) {
            return vec![];
        }
        self.close()
    }

    /// The game is over: cards still hidden close as their pick (unknown, or the card clicked as
    /// they went). Cards in view were never picked.
    pub fn finish(&mut self) -> Vec<Event> {
        if self.hidden() { self.close() } else { vec![] }
    }

    /// Close the screen that is up or hidden: record its pick, known if the card chosen (or
    /// clicked as the cards went) was read.
    fn close(&mut self) -> Vec<Event> {
        let Some(s) = self.screen.take() else { return vec![] };
        let clicked = s.chosen.or(s.went);
        let pick = clicked.and_then(|k| s.name_of(k));
        let (chosen, clicks) = (s.chosen, s.clicks);
        self.closed = Some((s.slots, clicks));
        match pick {
            Some(id) => {
                self.picks.push(Pick::Known(id));
                vec![if chosen.is_some() { Event::Picked(id) } else { Event::PickedGoing(id) }]
            }
            None => {
                self.picks.push(Pick::Unknown);
                vec![Event::UnknownPick { clicks, clicked }]
            }
        }
    }

    /// A left click at (`x`, `y`), in screen pixels. With the cards out of view (hidden, or the last look's
    /// pixel check said no), it waits for the next look; one inside a click area before the hide is
    /// remembered as the card clicked as they went. With the last look unread and a card chosen (or clicked
    /// as they went), a click on a card waits for the next look that reads cards or finds none
    /// (`Screen::pending`). A click on a card decided at once comes after the clicks still waiting.
    pub fn click(&mut self, x: i32, y: i32) -> Vec<Event> {
        let Some(s) = self.screen.as_mut() else { return vec![] };
        if s.hidden || s.away {
            if !s.hidden
                && let Some(k) = s.frame_of(x, y)
            {
                s.went = Some(k);
                // With no card chosen, the looks since count from this click: it stands as a choice would.
                if s.chosen.is_none() {
                    s.since = Looks::default();
                }
            }
            if s.held.len() == HELD_MAX {
                s.held.remove(0);
            }
            s.held.push((x, y));
            return vec![];
        }
        let how = if s.unread_last { Made::Unread } else { Made::InView };
        let mut out = Vec::new();
        if s.frame_of(x, y).is_some() {
            // A newer click on a card supersedes the ones held before it.
            s.held.clear();
            // Unread with a card chosen, or clicked as they went: the next set may be coming in. The next
            // look that reads cards, or finds none, says which cards this was on.
            if how == Made::Unread && s.chosen.or(s.went).is_some() {
                if s.pending.len() == HELD_MAX {
                    s.pending.remove(0);
                }
                s.pending.push((x, y, s.since));
                return vec![];
            }
            // Clicks still waiting, though the choice they came after dropped since: they were made first, on
            // these cards, as this one is.
            out = s.resolve();
        }
        out.push(s.choose(x, y, how));
        out.extend(self.moved_back());
        out
    }
}

/// One line of the post-game check: a recorded pick next to the match history's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Match(i64),
    Mismatch {
        recorded: i64,
        history: i64,
    },
    /// An unknown pick; the history says what it was.
    Unknown {
        history: i64,
    },
    /// Recorded, not in the history.
    Extra(Pick),
}

/// The post-game check: a line per recorded pick, in pick order, and the history's picks left
/// over.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PickCheck {
    pub lines: Vec<Check>,
    /// In the history, lined up with no recorded pick, in its order: an event's holder or extra
    /// picks, or a pick Augur didn't see.
    pub extras: Vec<i64>,
}

/// Line the recorded picks up with the match history's, where `known` says an id is an augment
/// (one that isn't, such as an event's holder, never stands for a pick). The history lists an
/// event's card (`EVENT_CARDS`) out of place, so: first an event's card matches wherever the history
/// has it; then the longest run of the other picks the two share in order; then a recorded pick
/// found elsewhere in the history matches out of place; then, between two picks matched in order,
/// what's left pairs up from the right when the history has more (its extras come first), from the
/// left otherwise; last, an unknown pick or an event's card still left stands for an event's card
/// still left.
pub fn check(recorded: &[Pick], history: &[i64], known: impl Fn(i64) -> bool) -> PickCheck {
    let n = recorded.len();
    // Each recorded pick's history index, and whether it matches.
    let mut paired: Vec<Option<(usize, bool)>> = vec![None; n];
    let mut used = vec![false; history.len()];
    let anywhere = |paired: &mut [Option<(usize, bool)>], used: &mut [bool], which: fn(i64) -> bool| {
        for i in 0..n {
            let Pick::Known(id) = recorded[i] else { continue };
            if paired[i].is_none()
                && which(id)
                && let Some(j) = (0..history.len()).find(|&j| !used[j] && history[j] == id)
            {
                (paired[i], used[j]) = (Some((j, true)), true);
            }
        }
    };
    anywhere(&mut paired, &mut used, |id| EVENT_CARDS.contains(&id));
    let rest: Vec<usize> = (0..n).filter(|&i| paired[i].is_none()).collect();
    let open: Vec<usize> = (0..history.len()).filter(|&j| !used[j] && known(history[j])).collect();
    let (r, m) = (rest.len(), open.len());
    let same = |a: usize, k: usize| recorded[rest[a]] == Pick::Known(history[open[k]]);
    // The longest shared run from each (a, k) on.
    let mut run = vec![vec![0usize; m + 1]; r + 1];
    for a in (0..r).rev() {
        for k in (0..m).rev() {
            run[a][k] = if same(a, k) { run[a + 1][k + 1] + 1 } else { run[a + 1][k].max(run[a][k + 1]) };
        }
    }
    let mut in_order = Vec::new();
    let (mut a, mut k) = (0, 0);
    while a < r && k < m {
        if same(a, k) {
            let (i, j) = (rest[a], open[k]);
            (paired[i], used[j]) = (Some((j, true)), true);
            in_order.push((i, j));
            (a, k) = (a + 1, k + 1);
        } else if run[a + 1][k] >= run[a][k + 1] {
            a += 1;
        } else {
            k += 1;
        }
    }
    anywhere(&mut paired, &mut used, |_| true);
    // The gaps before, between and after the picks matched in order.
    let mut from = (0, 0);
    for (end_i, end_j) in in_order.iter().copied().chain([(n, history.len())]) {
        let picks: Vec<usize> = (from.0..end_i).filter(|&i| paired[i].is_none()).collect();
        let left: Vec<usize> =
            open.iter().copied().filter(|&j| j >= from.1 && j < end_j && !used[j]).collect();
        let (picks, left) = if left.len() > picks.len() {
            (&picks[..], &left[left.len() - picks.len()..])
        } else {
            (&picks[..left.len()], &left[..])
        };
        for (&i, &j) in picks.iter().zip(left) {
            (paired[i], used[j]) = (Some((j, false)), true);
        }
        from = (end_i + 1, end_j + 1);
    }
    // A pick still left that is unknown or an event's card is an event's card the history still
    // has, in order: an event's screen closed without a click, or one card read as another.
    let left: Vec<usize> = (0..n)
        .filter(|&i| paired[i].is_none())
        .filter(|&i| {
            matches!(recorded[i], Pick::Unknown)
                || matches!(recorded[i], Pick::Known(id) if EVENT_CARDS.contains(&id))
        })
        .collect();
    let cards: Vec<usize> =
        (0..history.len()).filter(|&j| !used[j] && EVENT_CARDS.contains(&history[j])).collect();
    for (&i, &j) in left.iter().zip(&cards) {
        (paired[i], used[j]) = (Some((j, false)), true);
    }
    let lines = (0..n)
        .map(|i| match (recorded[i], paired[i]) {
            (_, Some((j, true))) => Check::Match(history[j]),
            (Pick::Known(r), Some((j, false))) => Check::Mismatch { recorded: r, history: history[j] },
            (Pick::Unknown, Some((j, _))) => Check::Unknown { history: history[j] },
            (p, None) => Check::Extra(p),
        })
        .collect();
    let extras = (0..history.len()).filter(|&j| !used[j]).map(|j| history[j]).collect();
    PickCheck { lines, extras }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Layout, card_frames};

    const GAME: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };
    // Card centers at 1080p: 592, 960, 1328. The rectangles here are the marks' frames (y 227 to
    // 691), inside the game loop's click areas (`click_areas`): the tracker takes any.
    const LEFT: (i32, i32) = (592, 450);
    const MIDDLE: (i32, i32) = (960, 450);
    const RIGHT: (i32, i32) = (1328, 450);
    const REROLL_BUTTON: (i32, i32) = (960, 760);

    /// Enough looks without cards to close them; returns what the last look said.
    fn close_cards(t: &mut Tracker) -> Vec<Event> {
        for _ in 1..MISSES_TO_CLOSE {
            assert_eq!(t.missed(), vec![], "still up");
        }
        t.missed()
    }

    fn frames() -> Vec<Rect> {
        card_frames(GAME, Layout::Three)
    }

    /// A click on card `slot` at `at`, made `how`, with no card chosen before it.
    fn chose(slot: usize, at: (i32, i32), how: Made) -> Event {
        Event::Chose { slot, x: at.0, y: at.1, how, earlier: None }
    }

    #[test]
    fn a_click_after_an_unread_look_doesnt_replace_a_card_chosen_before_the_cards_went() {
        // Dead: card 1 clicked in view, the cards go, the shop opens over them (unread looks,
        // which don't count toward the close), an item clicked where card 2 was. The game took
        // card 1.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        assert_eq!(t.click(LEFT.0, LEFT.1), vec![chose(0, LEFT, Made::InView)]);
        assert_eq!(t.seen(&ABC, frames()), vec![], "the click's own look: the cards still there as they go");
        assert_eq!(misses(&mut t, 2), vec![]);
        assert_eq!(t.unread(), vec![]);
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![], "waits for the next look");
        let earlier = Earlier { slot: 0, looks: Looks { read: 1, unread: 1, gone: 2 } };
        assert_eq!(t.missed(), vec![Event::Kept { slot: 1, x: MIDDLE.0, y: MIDDLE.1, earlier }]);
        assert_eq!(misses(&mut t, 1), vec![]);
        assert_eq!(t.missed(), vec![Event::Picked(1)], "the two looks without cards before the shop count");
        assert_eq!(t.picks(), &[Pick::Known(1)]);
        // A choice made after an unread look (a hover over its title) stands the same way once
        // the cards went.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.unread();
        assert_eq!(t.click(LEFT.0, LEFT.1), vec![chose(0, LEFT, Made::Unread)]);
        t.missed();
        t.unread();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![]);
        let earlier = Earlier { slot: 0, looks: Looks { read: 0, unread: 1, gone: 1 } };
        assert_eq!(t.missed(), vec![Event::Kept { slot: 1, x: MIDDLE.0, y: MIDDLE.1, earlier }]);
        assert_eq!(misses(&mut t, 2), vec![]);
        assert_eq!(t.missed(), vec![Event::Picked(1)]);
    }

    #[test]
    fn an_unread_look_after_a_choice_is_known_and_one_before_any_is_not() {
        // Lillia's 20:07 pick (the 2026-12-21 log): card 2 clicked in view, the cards go, the shard cards
        // come up in their frame (unread looks), one of them clicked, they go.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.unread();
        assert_eq!(t.unread_after_choice(), None, "a hover over the titles before any click");
        t.seen(&ABC, frames());
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![chose(1, MIDDLE, Made::InView)]);
        assert_eq!(t.unread_after_choice(), None, "the click's own look read the cards");
        t.seen(&ABC, frames());
        assert_eq!(t.unread_after_choice(), None, "still read as they go");
        t.missed();
        assert_eq!(t.unread_after_choice(), None, "a look without them is the pixel check's no, not this");
        t.unread();
        assert_eq!(t.unread_after_choice(), Some(1), "another screen in their frame");
        assert_eq!(t.click(RIGHT.0, RIGHT.1), vec![], "waits for the next look");
        assert_eq!(t.unread_after_choice(), Some(1), "a click on it changes nothing");
        t.unread();
        assert_eq!(t.unread_after_choice(), Some(1));
        assert!(
            matches!(t.seen(&ABC, frames())[..], [Event::Kept { slot: 2, .. }]),
            "on these cards: card 2 stands"
        );
        assert_eq!(t.unread_after_choice(), None, "the cards read again");
        t.unread();
        assert_eq!(t.unread_after_choice(), Some(1));
        assert_eq!(close_cards(&mut t), vec![Event::Picked(2)]);
        assert_eq!(t.unread_after_choice(), None, "no cards up");
        // A click on a card right after a look without them is held, as the card clicked as they went:
        // an unread look after it is another screen too.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.missed();
        assert_eq!(t.click(LEFT.0, LEFT.1), vec![], "held");
        t.unread();
        assert_eq!(t.unread_after_choice(), Some(0), "the card clicked as they went");
    }

    #[test]
    fn an_unread_look_with_no_card_chosen_is_not_after_a_choice() {
        // A reroll of the card clicked clears the choice: an unread look after it is a hover again.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.seen(&[Some(4), Some(2), Some(3)], frames());
        t.unread();
        assert_eq!(t.unread_after_choice(), None, "rerolled");
        // A choice made while unread counts at once, and a tentative one the cards outlast is gone.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.unread();
        assert_eq!(t.click(LEFT.0, LEFT.1), vec![chose(0, LEFT, Made::Unread)]);
        assert_eq!(t.unread_after_choice(), Some(0), "made with the cards unread");
        for _ in 0..TENTATIVE_READS {
            t.seen(&ABC, frames());
        }
        t.unread();
        assert_eq!(t.unread_after_choice(), None, "dropped");
        // Hidden cards have no card chosen.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        close_cards(&mut t);
        assert!(t.hidden());
        t.unread();
        assert_eq!(t.unread_after_choice(), None, "hidden");
        // The next set read right after a pick is a new screen with nothing chosen.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.seen(&[Some(4), Some(5), Some(6)], frames());
        t.unread();
        assert_eq!(t.unread_after_choice(), None, "a new screen");
    }

    #[test]
    fn a_shop_click_on_the_chosen_card_s_spot_keeps_it_for_the_next_one() {
        // A shop click on the picked card's own spot mustn't make the choice tentative, or the
        // next item clicked over another card wins.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.seen(&ABC, frames());
        t.missed();
        t.unread();
        assert_eq!(t.click(LEFT.0, LEFT.1), vec![]);
        t.unread();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![]);
        let first = Earlier { slot: 0, looks: Looks { read: 1, unread: 1, gone: 1 } };
        let second = Earlier { slot: 0, looks: Looks { read: 1, unread: 2, gone: 1 } };
        assert_eq!(
            t.seen(&ABC, frames()),
            vec![
                Event::Kept { slot: 0, x: LEFT.0, y: LEFT.1, earlier: first },
                Event::Kept { slot: 1, x: MIDDLE.0, y: MIDDLE.1, earlier: second },
            ]
        );
        // Still as firm as it was: three reads in all and it isn't dropped.
        for _ in 1..TENTATIVE_READS {
            assert_eq!(t.seen(&ABC, frames()), vec![]);
        }
        assert_eq!(close_cards(&mut t), vec![Event::Picked(1)]);
    }

    #[test]
    fn three_reads_in_view_after_a_click_show_the_game_didnt_take_it() {
        // Card 1 clicked, a flicker, the cards still read three looks in all: not the pick. A
        // tooltip over card 2's title, then the click that picks it.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.seen(&ABC, frames());
        t.missed();
        t.seen(&ABC, frames());
        t.seen(&ABC, frames());
        t.unread();
        let earlier = Some(Earlier { slot: 0, looks: Looks { read: 3, unread: 1, gone: 1 } });
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![]);
        assert_eq!(
            t.missed(),
            vec![Event::Chose { slot: 1, x: MIDDLE.0, y: MIDDLE.1, how: Made::Unread, earlier }]
        );
        assert_eq!(misses(&mut t, 3), vec![]);
        assert_eq!(t.missed(), vec![Event::Picked(2)]);
        // Two reads aren't enough: the cards can still be going.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.seen(&ABC, frames());
        t.missed();
        t.seen(&ABC, frames());
        t.unread();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![]);
        assert!(matches!(t.missed()[..], [Event::Kept { slot: 1, .. }]));
        assert_eq!(misses(&mut t, 3), vec![]);
        assert_eq!(t.missed(), vec![Event::Picked(1)]);
    }

    #[test]
    fn clicks_choose_as_before_while_the_cards_never_went_and_in_view_or_held() {
        // In view, even after the cards went: the look before it read them.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.seen(&ABC, frames());
        t.missed();
        t.seen(&ABC, frames());
        let earlier = Some(Earlier { slot: 0, looks: Looks { read: 2, unread: 0, gone: 1 } });
        assert_eq!(
            t.click(MIDDLE.0, MIDDLE.1),
            vec![Event::Chose { slot: 1, x: MIDDLE.0, y: MIDDLE.1, how: Made::InView, earlier }]
        );
        assert_eq!(close_cards(&mut t), vec![Event::Picked(2)]);
        // Held: it counts only with a look that reads the same cards, which a pick doesn't leave.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.missed();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![], "held");
        let earlier = Some(Earlier { slot: 0, looks: Looks { read: 1, unread: 0, gone: 1 } });
        assert_eq!(
            t.seen(&ABC, frames()),
            vec![Event::Chose { slot: 1, x: MIDDLE.0, y: MIDDLE.1, how: Made::Held, earlier }]
        );
        assert_eq!(close_cards(&mut t), vec![Event::Picked(2)]);
        // A click the game ignored, then a tooltip over two titles, never a look without the
        // cards: a click on another card replaces it.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        for _ in 0..5 {
            t.unread();
        }
        let earlier = Some(Earlier { slot: 0, looks: Looks { read: 0, unread: 5, gone: 0 } });
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![]);
        assert_eq!(
            t.missed(),
            vec![Event::Chose { slot: 1, x: MIDDLE.0, y: MIDDLE.1, how: Made::Unread, earlier }]
        );
        assert_eq!(misses(&mut t, 3), vec![]);
        assert_eq!(t.missed(), vec![Event::Picked(2)]);
        // A tentative choice, the cards never gone: any later click on a card replaces it.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.unread();
        t.click(LEFT.0, LEFT.1);
        t.unread();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![]);
        assert!(matches!(t.missed()[..], [Event::Chose { slot: 1, .. }]));
        assert_eq!(misses(&mut t, 3), vec![]);
        assert_eq!(t.missed(), vec![Event::Picked(2)]);
        // The same card again after an unread look, the cards never gone: tentative again, so
        // three reads drop it (neither click was taken).
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        assert_eq!(t.click(LEFT.0, LEFT.1), vec![]);
        assert!(matches!(t.seen(&ABC, frames())[..], [Event::Chose { slot: 0, how: Made::Unread, .. }]));
        assert_eq!(t.seen(&ABC, frames()), vec![]);
        assert_eq!(t.seen(&ABC, frames()), vec![Event::ChoiceDropped(0)]);
    }

    #[test]
    fn a_click_on_the_next_set_before_it_reads_is_its_pick() {
        // Two augment sets back to back: card 1 clicked, the cards go unread as the next set comes,
        // card 2 of that set clicked before a look reads it, then the look that does.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        assert_eq!(t.click(LEFT.0, LEFT.1), vec![chose(0, LEFT, Made::InView)]);
        t.unread();
        t.unread();
        assert!(!t.just_clicked());
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![], "waits for a look that tells which cards it was on");
        assert!(t.just_clicked(), "since the last look");
        assert_eq!(t.unread(), vec![], "unread again: still waiting");
        assert!(!t.just_clicked(), "a look since");
        assert_eq!(
            t.seen(&DEF, frames()),
            vec![Event::Picked(1), Event::Shown(DEF.to_vec()), chose(1, MIDDLE, Made::Before)]
        );
        assert_eq!(close_cards(&mut t), vec![Event::Picked(5)]);
        assert_eq!(t.picks(), &[Pick::Known(1), Pick::Known(5)]);
        // The game didn't take it: the next set is still up at its third look. Its choice drops, and the click
        // goes back to the first set, whose pick is card 2 again, as when it's counted there.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        t.seen(&DEF, frames());
        for _ in 1..TENTATIVE_READS {
            assert_eq!(t.seen(&DEF, frames()), vec![]);
        }
        assert_eq!(
            t.seen(&DEF, frames()),
            vec![Event::ChoiceDropped(1), Event::PickMoved { slot: 1, id: Some(2) }]
        );
        assert_eq!(t.picks(), &[Pick::Known(2)]);
        assert_eq!(t.click(RIGHT.0, RIGHT.1), vec![chose(2, RIGHT, Made::InView)]);
        assert_eq!(close_cards(&mut t), vec![Event::Picked(6)]);
        assert_eq!(t.picks(), &[Pick::Known(2), Pick::Known(6)]);
        // As that, with a click on the next set that waits at an unread look before its third, then another on
        // it once its choice dropped: the newest is its pick, as when the first counts on the first set.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        t.seen(&DEF, frames());
        t.unread();
        assert_eq!(t.click(LEFT.0, LEFT.1), vec![], "waits");
        t.unread();
        assert_eq!(t.unread(), vec![Event::ChoiceDropped(1), Event::PickMoved { slot: 1, id: Some(2) }]);
        assert!(
            matches!(
                t.click(RIGHT.0, RIGHT.1)[..],
                [
                    Event::Chose { slot: 0, how: Made::Unread, .. },
                    Event::Chose { slot: 2, how: Made::Unread, .. }
                ]
            ),
            "the click waiting, then this one"
        );
        assert!(!t.just_clicked(), "none waits");
        assert_eq!(close_cards(&mut t), vec![Event::Picked(6)]);
        assert_eq!(t.picks(), &[Pick::Known(2), Pick::Known(6)]);
        // As that, with a third set read once the next set's choice dropped: the click waiting was the next set's
        // pick, as when the first counts on the first set.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        t.seen(&DEF, frames());
        t.unread();
        t.click(LEFT.0, LEFT.1);
        t.unread();
        assert_eq!(t.unread(), vec![Event::ChoiceDropped(1), Event::PickMoved { slot: 1, id: Some(2) }]);
        let ghi = [Some(7), Some(8), Some(9)];
        assert_eq!(
            t.seen(&ghi, frames()),
            vec![chose(0, LEFT, Made::Unread), Event::Picked(4), Event::Shown(ghi.to_vec())]
        );
        assert_eq!(t.picks(), &[Pick::Known(2), Pick::Known(4)]);
        // Two clicks waiting across a look: the newest says whether one came since.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        t.unread();
        assert!(!t.just_clicked(), "a look since");
        assert_eq!(t.click(RIGHT.0, RIGHT.1), vec![], "waits too");
        assert!(t.just_clicked(), "the newest since the last look");
    }

    #[test]
    fn a_click_counted_on_the_next_set_goes_back_once_that_set_shows_it_wasn_t_its_pick() {
        // Card 1 clicked and the game didn't take it (read again), a hover over card 2's title and a click on
        // it that the game took, then the next set at once. The click is counted on the next set until a click
        // on that set in view shows it wasn't its pick: then the first set's pick is card 2, as today.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.seen(&ABC, frames());
        t.unread();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![]);
        assert_eq!(
            t.seen(&DEF, frames()),
            vec![Event::Picked(1), Event::Shown(DEF.to_vec()), chose(1, MIDDLE, Made::Before)]
        );
        let earlier = Some(Earlier { slot: 1, looks: Looks::default() });
        assert_eq!(
            t.click(RIGHT.0, RIGHT.1),
            vec![
                Event::Chose { slot: 2, x: RIGHT.0, y: RIGHT.1, how: Made::InView, earlier },
                Event::PickMoved { slot: 1, id: Some(2) },
            ]
        );
        assert_eq!(t.picks(), &[Pick::Known(2)], "the first set's pick, as today");
        assert_eq!(close_cards(&mut t), vec![Event::Picked(6)]);
        assert_eq!(t.picks(), &[Pick::Known(2), Pick::Known(6)]);
        // A click on the same card in view shows it too.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        t.seen(&DEF, frames());
        assert!(matches!(
            t.click(MIDDLE.0, MIDDLE.1)[..],
            [Event::Chose { slot: 1, how: Made::InView, .. }, Event::PickMoved { slot: 1, id: Some(2) }]
        ));
        // A first click made with the cards unread (a hover click) that the game didn't take, another in the
        // same unread stretch, then the next set, still up at its third look: it goes back.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.unread();
        assert_eq!(t.click(LEFT.0, LEFT.1), vec![chose(0, LEFT, Made::Unread)]);
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![]);
        t.seen(&DEF, frames());
        for _ in 1..MOVED_LOOKS {
            assert_eq!(t.seen(&DEF, frames()), vec![]);
        }
        assert_eq!(
            t.seen(&DEF, frames()),
            vec![Event::ChoiceDropped(1), Event::PickMoved { slot: 1, id: Some(2) }]
        );
        assert_eq!(t.picks(), &[Pick::Known(2)]);
        // A reroll of the card it chose shows it at once.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        t.seen(&DEF, frames());
        assert_eq!(
            t.seen(&[Some(4), Some(7), Some(6)], frames()),
            vec![
                Event::Rerolled { slot: 1, from: 5, to: 7 },
                Event::ChoiceCleared(1),
                Event::PickMoved { slot: 1, id: Some(2) },
            ]
        );
        // Card 2's spot is between two of four cards (a three-card set, then a four-card one): the moved click
        // chose nothing there, so it was on the cards before. With a pick before them, theirs is the one moved.
        let mut t = Tracker::default();
        t.seen(&[Some(8), Some(9), Some(10)], frames());
        t.click(LEFT.0, LEFT.1);
        assert_eq!(close_cards(&mut t), vec![Event::Picked(8)]);
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        let four = [Some(4), Some(5), Some(6), Some(7)];
        assert_eq!(
            t.seen(&four, card_frames(GAME, Layout::Four)),
            vec![
                Event::Picked(1),
                Event::Shown(four.to_vec()),
                Event::Outside { x: MIDDLE.0, y: MIDDLE.1, held: false },
                Event::PickMoved { slot: 1, id: Some(2) },
            ]
        );
        assert_eq!(t.picks(), &[Pick::Known(8), Pick::Known(2)]);
        // A click pending on the next set, decided at a read of it as it turns four cards: a choice made there.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        t.seen(&DEF, frames());
        t.unread();
        assert_eq!(t.click(RIGHT.0, RIGHT.1), vec![]);
        let earlier = Some(Earlier { slot: 1, looks: Looks { read: 0, unread: 1, gone: 0 } });
        assert_eq!(
            t.seen(&four, card_frames(GAME, Layout::Four)),
            vec![
                Event::Chose { slot: 2, x: RIGHT.0, y: RIGHT.1, how: Made::Unread, earlier },
                Event::Shown(four.to_vec()),
                Event::PickMoved { slot: 1, id: Some(2) },
            ]
        );
        // The next set read again as four cards, with no click: its choice is cleared, as today, so the moved
        // click goes back at once, as at a reroll.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        t.seen(&DEF, frames());
        assert_eq!(
            t.seen(&four, card_frames(GAME, Layout::Four)),
            vec![Event::Shown(four.to_vec()), Event::PickMoved { slot: 1, id: Some(2) }]
        );
        // A click pending on the next set, decided at a read that is its third look: the choice made there
        // stays, and the moved click goes back.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        t.seen(&DEF, frames());
        t.seen(&DEF, frames());
        t.unread();
        assert_eq!(t.click(RIGHT.0, RIGHT.1), vec![]);
        let earlier = Some(Earlier { slot: 1, looks: Looks { read: 1, unread: 1, gone: 0 } });
        assert_eq!(
            t.seen(&DEF, frames()),
            vec![
                Event::Chose { slot: 2, x: RIGHT.0, y: RIGHT.1, how: Made::Unread, earlier },
                Event::PickMoved { slot: 1, id: Some(2) },
            ]
        );
        assert_eq!(close_cards(&mut t), vec![Event::Picked(6)]);
        assert_eq!(t.picks(), &[Pick::Known(2), Pick::Known(6)]);
        // The card on the first set the click goes back to was never read: its pick is unknown, as today.
        let mut t = Tracker::default();
        t.seen(&[Some(1), None, Some(3)], frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        t.seen(&DEF, frames());
        t.seen(&DEF, frames());
        t.seen(&DEF, frames());
        assert_eq!(
            t.seen(&DEF, frames()),
            vec![Event::ChoiceDropped(1), Event::PickMoved { slot: 1, id: None }]
        );
        assert_eq!(t.picks(), &[Pick::Unknown]);
    }

    #[test]
    fn a_click_counted_on_the_next_set_is_its_pick_if_that_set_goes_within_three_looks() {
        // The game took it: the next set goes (a look without cards), the shard cards come and stay unread
        // (Lillia's shape), one is clicked. Those looks aren't the next set's, so nothing drops, and its pick
        // stays the moved click.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        t.seen(&DEF, frames());
        assert_eq!(t.missed(), vec![]);
        for _ in 0..3 {
            assert_eq!(t.unread(), vec![], "the shard cards, while the next set is gone");
        }
        assert_eq!(t.click(RIGHT.0, RIGHT.1), vec![]);
        assert!(matches!(t.missed()[..], [Event::Kept { slot: 2, .. }]));
        assert_eq!(misses(&mut t, 2), vec![]);
        assert_eq!(t.missed(), vec![Event::Picked(5)]);
        assert_eq!(t.picks(), &[Pick::Known(1), Pick::Known(5)]);
        // The shard cards straight after it, one clicked, decided at the look where they go: the first set keeps
        // card 1 while the next set is gone, and when it closes.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        t.seen(&DEF, frames());
        t.unread();
        assert_eq!(t.click(RIGHT.0, RIGHT.1), vec![]);
        let earlier = Some(Earlier { slot: 1, looks: Looks { read: 0, unread: 1, gone: 0 } });
        let shard = Event::Chose { slot: 2, x: RIGHT.0, y: RIGHT.1, how: Made::Unread, earlier };
        assert_eq!(t.missed(), vec![shard.clone()], "no move back while it's gone");
        assert_eq!(t.unread(), vec![], "nor at an unread look while it's gone");
        assert_eq!(misses(&mut t, 3), vec![]);
        assert_eq!(t.missed(), vec![Event::Picked(6)]);
        assert_eq!(t.picks(), &[Pick::Known(1), Pick::Known(6)]);
        // The same, but the next set reads again: it hadn't gone, so that click was on it in view, and the moved
        // click goes back.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        t.seen(&DEF, frames());
        t.unread();
        t.click(RIGHT.0, RIGHT.1);
        assert_eq!(t.missed(), vec![shard]);
        assert_eq!(
            t.seen(&DEF, frames()),
            vec![Event::PickMoved { slot: 1, id: Some(2) }],
            "read again: it hadn't gone"
        );
        assert_eq!(close_cards(&mut t), vec![Event::Picked(6)]);
        assert_eq!(t.picks(), &[Pick::Known(2), Pick::Known(6)]);
        // The next set still up at its third look, hovered (unread): the moved click wasn't taken there. Its
        // choice drops, the first set's pick goes back to card 2, and the next click on the set counts as today.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        t.seen(&DEF, frames());
        for _ in 0..2 {
            assert_eq!(t.unread(), vec![]);
        }
        assert_eq!(t.unread(), vec![Event::ChoiceDropped(1), Event::PickMoved { slot: 1, id: Some(2) }]);
        assert_eq!(t.click(RIGHT.0, RIGHT.1), vec![chose(2, RIGHT, Made::Unread)]);
        assert_eq!(close_cards(&mut t), vec![Event::Picked(6)]);
        assert_eq!(t.picks(), &[Pick::Known(2), Pick::Known(6)]);
        // A look without the next set (a flicker), two unread looks, then it reads again and a card on it is
        // clicked in view: it hadn't gone, so the moved click goes back. The looks while paused don't count.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.seen(&ABC, frames());
        t.unread();
        t.click(MIDDLE.0, MIDDLE.1);
        t.seen(&DEF, frames());
        assert_eq!(t.missed(), vec![]);
        for _ in 0..2 {
            assert_eq!(t.unread(), vec![]);
        }
        assert_eq!(t.seen(&DEF, frames()), vec![], "the first look in view since the move");
        let earlier = Some(Earlier { slot: 1, looks: Looks { read: 1, unread: 2, gone: 1 } });
        assert_eq!(
            t.click(RIGHT.0, RIGHT.1),
            vec![
                Event::Chose { slot: 2, x: RIGHT.0, y: RIGHT.1, how: Made::InView, earlier },
                Event::PickMoved { slot: 1, id: Some(2) },
            ]
        );
        assert_eq!(close_cards(&mut t), vec![Event::Picked(6)]);
        assert_eq!(t.picks(), &[Pick::Known(2), Pick::Known(6)]);
        // The cards went from view after card 1 was chosen, so the click would stay chosen there: it moves with
        // nothing to move back, and a click on the next set changes only the next set.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.missed();
        t.unread();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![]);
        assert_eq!(
            t.seen(&DEF, frames()),
            vec![Event::Picked(1), Event::Shown(DEF.to_vec()), chose(1, MIDDLE, Made::Before)]
        );
        assert!(matches!(t.click(RIGHT.0, RIGHT.1)[..], [Event::Chose { slot: 2, .. }]));
        assert_eq!(t.picks(), &[Pick::Known(1)]);
    }

    #[test]
    fn with_three_reads_after_the_choice_a_pending_click_stays_on_the_old_cards() {
        // Card 1 clicked and the cards stayed (three reads: the game didn't take it), a tooltip over
        // card 2's title, card 2 clicked, then the next set: the click was on the old cards.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        for _ in 0..TENTATIVE_READS {
            t.seen(&ABC, frames());
        }
        t.unread();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![]);
        let earlier = Some(Earlier { slot: 0, looks: Looks { read: 3, unread: 1, gone: 0 } });
        assert_eq!(
            t.seen(&DEF, frames()),
            vec![
                Event::Chose { slot: 1, x: MIDDLE.0, y: MIDDLE.1, how: Made::Unread, earlier },
                Event::Picked(2),
                Event::Shown(DEF.to_vec()),
            ]
        );
        assert_eq!(t.picks(), &[Pick::Known(2)]);
    }

    #[test]
    fn lillia_s_two_shop_clicks_stay_chosen_with_the_counts_they_were_made_with() {
        // Lillia's 20:12 pick (the 2026-12-21 log), dead: card 1 clicked, read once as the cards go, the
        // shop over their frame, two clicks on card 3's spot (at 9 looks: 1 read, 6 unread, 2 gone; at 19:
        // 1 read, 14 unread, 4 gone). Each waits for the next look without cards, and stays chosen.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.seen(&ABC, frames());
        assert_eq!(misses(&mut t, 2), vec![]);
        for _ in 0..6 {
            assert_eq!(t.unread(), vec![]);
        }
        assert_eq!(t.click(RIGHT.0, RIGHT.1), vec![]);
        for _ in 0..4 {
            assert_eq!(t.unread(), vec![], "the shop stays: the click waits");
        }
        let at_nine = Earlier { slot: 0, looks: Looks { read: 1, unread: 6, gone: 2 } };
        assert_eq!(t.missed(), vec![Event::Kept { slot: 2, x: RIGHT.0, y: RIGHT.1, earlier: at_nine }]);
        assert_eq!(t.missed(), vec![]);
        for _ in 0..4 {
            t.unread();
        }
        assert_eq!(t.click(RIGHT.0, RIGHT.1), vec![]);
        let at_nineteen = Earlier { slot: 0, looks: Looks { read: 1, unread: 14, gone: 4 } };
        assert_eq!(
            t.missed(),
            vec![Event::Kept { slot: 2, x: RIGHT.0, y: RIGHT.1, earlier: at_nineteen }, Event::Picked(1)],
            "the fifth look without cards since the read: decided, then closed"
        );
        assert_eq!(t.picks(), &[Pick::Known(1)]);
    }

    #[test]
    fn the_logged_shard_clicks_stay_chosen_and_the_card_picked_is_the_pick() {
        // The 14 shard clicks in the PC logs of 2026-12-21, -22 and -24: the card picked in view, then each
        // click on the shards with the looks since the pick as the log gives them (read, unread, without
        // cards). Looks without cards come before the unread ones: the last look before each click was
        // unread. The fifth screen's first click came one look without cards after the pick.
        let l = |read, unread, gone| Looks { read, unread, gone };
        let screens: [(usize, &[(usize, Looks)]); 9] = [
            (1, &[(2, l(0, 9, 3))]),
            (0, &[(2, l(1, 6, 2)), (2, l(1, 14, 4))]),
            (0, &[(2, l(0, 6, 3))]),
            (0, &[(1, l(0, 5, 2)), (1, l(0, 34, 4))]),
            (1, &[(0, l(0, 10, 1)), (0, l(0, 22, 3))]),
            (1, &[(1, l(0, 30, 3))]),
            (1, &[(2, l(1, 11, 2)), (0, l(1, 19, 4))]),
            (0, &[(1, l(1, 11, 3))]),
            (0, &[(1, l(0, 23, 2)), (0, l(0, 38, 4))]),
        ];
        let at = [LEFT, MIDDLE, RIGHT];
        for (n, &(picked, clicks)) in screens.iter().enumerate() {
            let mut t = Tracker::default();
            t.seen(&ABC, frames());
            t.click(at[picked].0, at[picked].1);
            let mut was = l(clicks[0].1.read, 0, 0);
            for _ in 0..was.read {
                t.seen(&ABC, frames());
            }
            let mut out = Vec::new();
            for &(slot, looks) in clicks {
                for _ in was.gone..looks.gone {
                    out.extend(t.missed());
                }
                for _ in was.unread..looks.unread {
                    out.extend(t.unread());
                }
                assert_eq!(t.click(at[slot].0, at[slot].1), vec![], "screen {n}: waits");
                was = looks;
            }
            for _ in was.gone..u16::from(MISSES_TO_CLOSE) {
                out.extend(t.missed());
            }
            let id = ABC[picked].unwrap();
            let mut want: Vec<Event> = (clicks.iter())
                .map(|&(slot, looks)| Event::Kept {
                    slot,
                    x: at[slot].0,
                    y: at[slot].1,
                    earlier: Earlier { slot: picked, looks },
                })
                .collect();
            want.push(Event::Picked(id));
            assert_eq!(out, want, "screen {n}");
            assert_eq!(t.picks(), &[Pick::Known(id)], "screen {n}");
        }
    }

    #[test]
    fn pending_clicks_are_decided_before_a_long_unread_close() {
        // A failed capture keeps them waiting; the 75th unread look (15 s) decides them, then closes.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        // Five clicks, the first on card 3: the oldest goes, the last four (card 2) are pending. One
        // outside the cards is said at once.
        assert_eq!(t.click(RIGHT.0, RIGHT.1), vec![]);
        for _ in 0..4 {
            assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![]);
        }
        assert_eq!(
            t.click(REROLL_BUTTON.0, REROLL_BUTTON.1),
            vec![Event::Outside { x: REROLL_BUTTON.0, y: REROLL_BUTTON.1, held: false }]
        );
        t.no_look();
        for _ in 2..UNREAD_TO_HIDE {
            assert_eq!(t.unread(), vec![]);
        }
        let first = Some(Earlier { slot: 0, looks: Looks { read: 0, unread: 1, gone: 0 } });
        let next = Some(Earlier { slot: 1, looks: Looks::default() });
        let at = |earlier| Event::Chose { slot: 1, x: MIDDLE.0, y: MIDDLE.1, how: Made::Unread, earlier };
        assert_eq!(t.unread(), vec![at(first), at(next), at(next), at(next), Event::Picked(2)]);
    }

    #[test]
    fn the_look_counts_stop_at_their_cap() {
        // About 3.6 hours of reads at the cards-up pace: the count holds at the cap.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        for _ in 0..u32::from(u16::MAX) + 10 {
            t.seen(&ABC, frames());
        }
        t.unread();
        let earlier = Some(Earlier { slot: 0, looks: Looks { read: u16::MAX, unread: 1, gone: 0 } });
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![]);
        assert_eq!(
            t.missed(),
            vec![Event::Chose { slot: 1, x: MIDDLE.0, y: MIDDLE.1, how: Made::Unread, earlier }]
        );
        assert_eq!(Looks { read: u16::MAX, unread: u16::MAX, gone: u16::MAX }.total(), 3 * 65_535);
    }

    #[test]
    fn a_card_click_says_where_it_landed_and_how_it_was_made() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![chose(1, MIDDLE, Made::InView)]);
        // After an unread look: a tooltip over the titles.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.unread();
        assert_eq!(t.click(LEFT.0, LEFT.1), vec![chose(0, LEFT, Made::Unread)]);
        // After a pixel "no": held until a look reads the cards.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.missed();
        assert_eq!(t.click(RIGHT.0, RIGHT.1), vec![], "held");
        assert_eq!(t.seen(&ABC, frames()), vec![chose(2, RIGHT, Made::Held)]);
    }

    const ABC: [Option<i64>; 3] = [Some(1), Some(2), Some(3)];

    #[test]
    fn a_click_on_a_card_then_the_cards_closing_is_a_pick() {
        let mut t = Tracker::default();
        assert_eq!(t.seen(&ABC, frames()), vec![Event::Shown(ABC.to_vec())]);
        assert!(t.cards_up());
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![chose(1, MIDDLE, Made::InView)]);
        for _ in 1..MISSES_TO_CLOSE {
            assert_eq!(t.missed(), vec![], "a flicker or a reroll's flip hides the cards for a moment");
        }
        assert_eq!(t.missed(), vec![Event::Picked(2)]);
        assert_eq!(t.picks(), &[Pick::Known(2)]);
        assert_eq!(t.known(), vec![2]);
        assert!(!t.cards_up());
    }

    #[test]
    fn the_chosen_card_s_augment_shows_until_its_screen_closes_and_nothing_else_holds_it() {
        let mut t = Tracker::default();
        assert_eq!(t.choosing(), None, "no cards");
        t.seen(&ABC, frames());
        assert_eq!(t.choosing(), None, "no card chosen");
        t.click(LEFT.0, LEFT.1);
        assert_eq!(t.choosing(), Some(1));
        for _ in 1..MISSES_TO_CLOSE {
            t.missed();
            assert_eq!(t.choosing(), Some(1), "the looks without cards below the close");
        }
        t.missed();
        assert_eq!((t.choosing(), t.known()), (None, vec![1]), "the close: the pick lands");

        // A reroll of the chosen card's slot clears the click.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(MIDDLE.0, MIDDLE.1);
        t.seen(&[Some(1), Some(9), Some(3)], frames());
        assert_eq!(t.choosing(), None, "ChoiceCleared");

        // A tentative click the cards outlast.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.unread();
        t.click(LEFT.0, LEFT.1);
        assert_eq!(t.choosing(), Some(1));
        for _ in 0..3 {
            t.seen(&ABC, frames());
        }
        assert_eq!(t.choosing(), None, "ChoiceDropped");

        // A change in slot count starts the slots again.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.seen(&[Some(1), Some(2), Some(3), Some(4)], card_frames(GAME, Layout::Four));
        assert_eq!(t.choosing(), None, "slot count");

        // A click outside the cards.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        assert_eq!(t.choosing(), None, "outside");

        // A click as the cards went: `went` is set, and nothing is chosen.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.missed();
        t.click(LEFT.0, LEFT.1);
        assert_eq!(t.choosing(), None, "went, not chosen");
        for _ in 2..MISSES_TO_CLOSE {
            t.missed();
            assert_eq!(t.choosing(), None);
        }

        // Cards hidden with no choice.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        close_cards(&mut t);
        assert_eq!(t.choosing(), None, "hidden");
    }

    #[test]
    fn a_found_look_between_misses_keeps_the_cards_up() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.missed();
        t.seen(&ABC, frames());
        assert_eq!(t.missed(), vec![]);
        assert!(t.cards_up());
    }

    #[test]
    fn clicks_outside_the_frames_choose_nothing() {
        let mut t = Tracker::default();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![], "no cards up");
        t.seen(&ABC, frames());
        assert_eq!(
            t.click(REROLL_BUTTON.0, REROLL_BUTTON.1),
            vec![Event::Outside { x: 960, y: 760, held: false }]
        );
        assert_eq!(
            t.click(776, 450),
            vec![Event::Outside { x: 776, y: 450, held: false }],
            "between two cards"
        );
        assert_eq!(close_cards(&mut t), vec![Event::Hidden { clicks: 2, went: None }]);
        assert_eq!(t.picks(), &[]);
    }

    #[test]
    fn a_reroll_changes_one_slot_and_clears_a_click_on_it() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        // A click on the middle card; then its slot rerolls: the click wasn't the pick.
        t.click(MIDDLE.0, 680);
        assert_eq!(
            t.seen(&[Some(1), Some(9), Some(3)], frames()),
            vec![Event::Rerolled { slot: 1, from: 2, to: 9 }, Event::ChoiceCleared(1)]
        );
        assert_eq!(t.slots(), Some(vec![Some(1), Some(9), Some(3)]));
        assert_eq!(close_cards(&mut t), vec![Event::Hidden { clicks: 1, went: None }]);
    }

    #[test]
    fn a_reroll_seen_while_another_card_is_unread_is_still_a_reroll() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        // A click on the left card; then its slot rerolls.
        t.click(592, 680);
        // The next look: the left card rerolled, and a tooltip hides the middle one.
        assert_eq!(
            t.seen(&[Some(9), None, Some(3)], frames()),
            vec![Event::Rerolled { slot: 0, from: 1, to: 9 }, Event::ChoiceCleared(0)]
        );
        assert_eq!(t.picks(), &[], "no pick recorded");
        assert!(t.cards_up());
    }

    #[test]
    fn two_cards_changed_while_a_third_is_unread_is_a_new_screen() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(
            t.seen(&[Some(4), None, Some(6)], frames()),
            vec![Event::Picked(2), Event::Shown(vec![Some(4), None, Some(6)])]
        );
    }

    #[test]
    fn closing_the_cards_takes_about_a_second_of_looks() {
        assert_eq!(
            crate::game::SCAN_CARDS * MISSES_TO_CLOSE as u32,
            std::time::Duration::from_secs(1),
            "the close waits out a reroll's flip at the cards-up pace"
        );
    }

    #[test]
    fn a_slot_read_late_fills_in_without_a_reroll() {
        let mut t = Tracker::default();
        t.seen(&[Some(1), None, Some(3)], frames());
        assert_eq!(t.seen(&ABC, frames()), vec![Event::ReadLate { slot: 1, id: 2 }]);
        assert_eq!(t.seen(&[Some(1), None, Some(3)], frames()), vec![], "an unread slot keeps its name");
        assert_eq!(t.slots(), Some(ABC.to_vec()));
    }

    // Rerolls: a click on a card's reroll button (`geometry::reroll_zone`), and what the looks after it show.

    #[test]
    fn a_reroll_to_an_unread_title_drops_its_name() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        assert_eq!(
            t.click(REROLL_BUTTON.0, REROLL_BUTTON.1),
            vec![Event::Outside { x: REROLL_BUTTON.0, y: REROLL_BUTTON.1, held: false }]
        );
        // The new card's title doesn't read: its name goes, and with it its mark.
        assert_eq!(
            t.seen(&[Some(1), None, Some(3)], frames()),
            vec![Event::RerollUnread { slot: 1, from: 2 }]
        );
        assert_eq!(t.slots(), Some(vec![Some(1), None, Some(3)]));
        // A click on it is an unknown pick, never the card it replaced.
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(close_cards(&mut t), vec![Event::UnknownPick { clicks: 2, clicked: Some(1) }]);
        assert_eq!(t.picks(), &[Pick::Unknown]);
    }

    #[test]
    fn a_choice_before_the_reroll_click_is_cleared_and_one_after_it_stays() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(MIDDLE.0, MIDDLE.1);
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        assert_eq!(
            t.seen(&[Some(1), None, Some(3)], frames()),
            vec![Event::RerollUnread { slot: 1, from: 2 }, Event::ChoiceCleared(1)]
        );
        assert_eq!(close_cards(&mut t), vec![Event::Hidden { clicks: 2, went: None }]);
        // Chosen again after the reroll click: that choice is on the new card.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(MIDDLE.0, MIDDLE.1);
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(
            t.seen(&[Some(1), None, Some(3)], frames()),
            vec![Event::RerollUnread { slot: 1, from: 2 }]
        );
        assert_eq!(close_cards(&mut t), vec![Event::UnknownPick { clicks: 3, clicked: Some(1) }]);
    }

    #[test]
    fn a_reroll_click_after_an_unread_look_with_a_card_clicked_marks_nothing() {
        // What's under the cursor then may be the next screen, as for the marks (`unread_after_choice`).
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        t.seen(&ABC, frames());
        assert_eq!(t.seen(&[Some(1), None, Some(3)], frames()), vec![], "a card chosen");
        assert_eq!(t.slots(), Some(ABC.to_vec()));
        // The same with a card clicked as the cards went, none chosen.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.missed();
        t.click(LEFT.0, LEFT.1);
        t.unread();
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        let events = t.seen(&[Some(1), None, Some(3)], frames());
        assert!(
            !events.iter().any(|e| matches!(e, Event::RerollUnread { .. })),
            "a card clicked as they went: {events:?}"
        );
    }

    #[test]
    fn an_unread_look_after_a_reroll_click_drops_nothing() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        assert_eq!(t.unread(), vec![]);
        assert_eq!(t.slots(), Some(ABC.to_vec()), "the marks stay, as for any unread look");
        // The click waits on for a look that reads the other cards.
        assert_eq!(
            t.seen(&[Some(1), None, Some(3)], frames()),
            vec![Event::RerollUnread { slot: 1, from: 2 }]
        );
    }

    #[test]
    fn a_reroll_click_waits_through_reads_of_the_old_name_then_ends() {
        // The flip can come a few looks after the click.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        for _ in 1..REROLL_WAIT {
            assert_eq!(t.seen(&ABC, frames()), vec![]);
        }
        assert_eq!(
            t.seen(&[Some(1), None, Some(3)], frames()),
            vec![Event::RerollUnread { slot: 1, from: 2 }]
        );
        // `REROLL_WAIT` reads of the same name: the click changed nothing, and an unread title is a hover again.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        for _ in 0..REROLL_WAIT {
            t.seen(&ABC, frames());
        }
        assert_eq!(t.seen(&[Some(1), None, Some(3)], frames()), vec![], "the hover rule");
    }

    #[test]
    fn a_reroll_click_waits_two_seconds_of_reads() {
        assert_eq!(
            crate::game::SCAN_CARDS * REROLL_WAIT as u32,
            std::time::Duration::from_secs(2),
            "a reroll's new name reads within about a second of its click"
        );
    }

    #[test]
    fn a_reroll_that_reads_is_a_reroll_and_ends_the_wait() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        assert_eq!(
            t.seen(&[Some(1), Some(9), Some(3)], frames()),
            vec![Event::Rerolled { slot: 1, from: 2, to: 9 }]
        );
        assert_eq!(t.seen(&[Some(1), None, Some(3)], frames()), vec![], "a hover over the new card");
        assert_eq!(t.slots(), Some(vec![Some(1), Some(9), Some(3)]));
    }

    #[test]
    fn a_reroll_click_ends_with_its_drop() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        t.seen(&[Some(1), None, Some(3)], frames());
        assert_eq!(t.seen(&[Some(1), Some(9), Some(3)], frames()), vec![Event::ReadLate { slot: 1, id: 9 }]);
        assert_eq!(t.seen(&[Some(1), None, Some(3)], frames()), vec![], "a hover over the new card");
    }

    #[test]
    fn a_held_reroll_click_counts_at_the_look_that_reads() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.missed();
        assert_eq!(t.click(REROLL_BUTTON.0, REROLL_BUTTON.1), vec![]);
        assert_eq!(
            t.seen(&[Some(1), None, Some(3)], frames()),
            vec![
                Event::Outside { x: REROLL_BUTTON.0, y: REROLL_BUTTON.1, held: true },
                Event::RerollUnread { slot: 1, from: 2 }
            ]
        );
    }

    #[test]
    fn a_card_clicked_before_any_read_since_its_reroll_click_closes_unknown() {
        // No look between: which card the click took can't be known.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(t.choosing(), None);
        assert_eq!(close_cards(&mut t), vec![Event::UnknownPick { clicks: 2, clicked: Some(1) }]);
        // The same as the cards went from view.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        t.missed();
        t.click(MIDDLE.0, MIDDLE.1);
        let events = misses(&mut t, MISSES_TO_CLOSE as usize - 1);
        assert_eq!(events, vec![Event::Hidden { clicks: 1, went: Some(1) }]);
        assert_eq!(t.settle(), vec![Event::UnknownPick { clicks: 1, clicked: Some(1) }]);
    }

    #[test]
    fn a_choice_in_view_after_a_read_ends_the_reroll_click() {
        // The player saw card 2's name after the reroll click, and clicked it.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        t.seen(&ABC, frames());
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(t.seen(&[Some(1), None, Some(3)], frames()), vec![], "the hover rule");
        assert_eq!(close_cards(&mut t), vec![Event::Picked(2)]);
    }

    #[test]
    fn a_click_under_another_card_or_past_the_zone_marks_nothing() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, REROLL_BUTTON.1);
        assert_eq!(t.seen(&[Some(1), None, Some(3)], frames()), vec![], "card 1's reroll");
        assert_eq!(
            t.seen(&[None, Some(2), Some(3)], frames()),
            vec![Event::RerollUnread { slot: 0, from: 1 }]
        );
        // The zone starts at the card's bottom edge and ends a fifth of its height under it.
        let f = frames()[1];
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        assert!(
            matches!(t.click(MIDDLE.0, f.y + f.h - 1)[..], [Event::Chose { slot: 1, .. }]),
            "the card's last row"
        );
        for (y, dropped) in [(f.y + f.h, true), (f.y + f.h + f.h / 5 - 1, true), (f.y + f.h + f.h / 5, false)]
        {
            let mut t = Tracker::default();
            t.seen(&ABC, frames());
            t.click(MIDDLE.0, y);
            let want = if dropped { vec![Event::RerollUnread { slot: 1, from: 2 }] } else { vec![] };
            assert_eq!(t.seen(&[Some(1), None, Some(3)], frames()), want, "a click at y {y}");
        }
    }

    #[test]
    fn a_reroll_under_the_fourth_card() {
        let four = card_frames(GAME, Layout::Four);
        let f = four[3];
        let mut t = Tracker::default();
        t.seen(&[Some(1), Some(2), Some(3), Some(4)], four.clone());
        t.click(f.x + f.w / 2, f.y + f.h + 10);
        assert_eq!(
            t.seen(&[Some(1), Some(2), Some(3), None], four),
            vec![Event::RerollUnread { slot: 3, from: 4 }]
        );
    }

    #[test]
    fn three_cards_then_four_forget_a_reroll_click() {
        let four = card_frames(GAME, Layout::Four);
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        let read = [Some(1), Some(2), Some(3), Some(4)];
        assert_eq!(t.seen(&read, four.clone()), vec![Event::Shown(read.to_vec())]);
        assert_eq!(t.seen(&[Some(1), None, Some(3), Some(4)], four), vec![]);
    }

    #[test]
    fn a_dropped_name_still_counts_for_another_screen() {
        // The next set read at once with one card unread: two cards changed, as before the drop.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        t.seen(&[Some(1), None, Some(3)], frames());
        assert_eq!(
            t.seen(&[Some(4), Some(5), None], frames()),
            vec![Event::UnknownPick { clicks: 1, clicked: None }, Event::Shown(vec![Some(4), Some(5), None])]
        );
    }

    #[test]
    fn back_on_one_card_forgets_a_dropped_name() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        t.seen(&[Some(1), None, Some(3)], frames());
        assert_eq!(close_cards(&mut t), vec![Event::Hidden { clicks: 1, went: None }]);
        assert_eq!(t.seen(&[Some(1), None, None], frames()), vec![Event::Back]);
        // As without the drop: card 1 changed and card 2 read are a reroll and a late read, not another screen.
        assert_eq!(
            t.seen(&[Some(7), Some(8), None], frames()),
            vec![Event::Rerolled { slot: 0, from: 1, to: 7 }, Event::ReadLate { slot: 1, id: 8 }]
        );
    }

    #[test]
    fn with_no_clicks_an_unread_card_drops_its_name_silently() {
        // Without the mouse hook a reroll can't be told from a hover: a card left unread shows no name until it reads.
        let mut t = Tracker::default();
        t.clicks_seen(false);
        t.seen(&ABC, frames());
        assert_eq!(t.seen(&[Some(1), None, Some(3)], frames()), vec![]);
        assert_eq!(t.slots(), Some(vec![Some(1), None, Some(3)]));
        assert_eq!(t.seen(&ABC, frames()), vec![], "the same name back says nothing");
        assert_eq!(t.slots(), Some(ABC.to_vec()));
        t.seen(&[Some(1), None, Some(3)], frames());
        assert_eq!(
            t.seen(&[Some(1), Some(9), Some(3)], frames()),
            vec![Event::Rerolled { slot: 1, from: 2, to: 9 }],
            "another name back is a reroll"
        );
        // The next set read at once, one card unread: still another screen.
        t.seen(&[Some(1), None, Some(3)], frames());
        assert_eq!(
            t.seen(&[Some(4), Some(5), None], frames())[1],
            Event::Shown(vec![Some(4), Some(5), None])
        );
        // With clicks again, the hover rule.
        t.clicks_seen(true);
        t.seen(&ABC, frames());
        assert_eq!(t.seen(&[Some(1), None, Some(3)], frames()), vec![]);
        assert_eq!(t.slots(), Some(ABC.to_vec()));
    }

    #[test]
    fn for_restart_keeps_the_picks_and_the_closed_screen() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(close_cards(&mut t), vec![Event::Picked(2)]);
        let mut again = t.for_restart();
        assert_eq!((again.picks(), again.cards_up()), (&[Pick::Known(2)][..], false));
        // Those cards back are that screen again: the close wasn't a pick.
        assert_eq!(again.seen(&ABC, frames()), vec![Event::Reopened, Event::Shown(ABC.to_vec())]);
        assert_eq!(again.picks(), &[]);
    }

    #[test]
    fn a_pick_moved_back_onto_a_card_unread_since_its_reroll_click_is_unknown() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(LEFT.0, LEFT.1);
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        t.unread();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![], "pending");
        let next = [Some(4), Some(5), Some(6)];
        t.seen(&next, frames());
        let events: Vec<Event> = (0..MOVED_LOOKS).flat_map(|_| t.seen(&next, frames())).collect();
        assert!(events.contains(&Event::PickMoved { slot: 1, id: None }), "{events:?}");
        assert_eq!(t.picks(), &[Pick::Unknown]);
    }

    #[test]
    fn a_card_chosen_before_its_reroll_click_is_the_pick_when_the_cards_go() {
        // A reroll never makes the cards go: if they go, the click on the card took it.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(MIDDLE.0, MIDDLE.1);
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        assert_eq!(t.choosing(), Some(2));
        assert_eq!(close_cards(&mut t), vec![Event::Picked(2)]);
    }

    #[test]
    fn a_card_read_late_since_its_reroll_click_counts_as_read() {
        let mut t = Tracker::default();
        t.seen(&[Some(1), None, Some(3)], frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        assert_eq!(t.seen(&ABC, frames()), vec![Event::ReadLate { slot: 1, id: 2 }]);
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(t.choosing(), Some(2));
        assert_eq!(close_cards(&mut t), vec![Event::Picked(2)]);
    }

    #[test]
    fn only_a_choice_in_view_ends_the_reroll_click() {
        // A click held while the cards were away chooses at the next look, after a read: the flag stays.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        t.seen(&ABC, frames());
        t.missed();
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(
            t.seen(&[Some(1), None, Some(3)], frames()),
            vec![chose(1, MIDDLE, Made::Held), Event::RerollUnread { slot: 1, from: 2 }]
        );
    }

    #[test]
    fn the_dropped_card_reads_late_and_a_click_on_it_since_stays() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        t.seen(&[Some(1), None, Some(3)], frames());
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(t.seen(&[Some(1), Some(9), Some(3)], frames()), vec![Event::ReadLate { slot: 1, id: 9 }]);
        assert_eq!(t.choosing(), Some(9));
    }

    /// Looks without the cards, `n` of them; what they said, in one list.
    fn misses(t: &mut Tracker, n: usize) -> Vec<Event> {
        (0..n).flat_map(|_| t.missed()).collect()
    }

    #[test]
    fn cards_gone_without_a_click_are_hidden_not_picked() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        assert_eq!(close_cards(&mut t), vec![Event::Hidden { clicks: 1, went: None }]);
        assert_eq!(t.picks(), &[], "the scoreboard, a popup or the shop: no pick");
        assert!(t.hidden() && !t.cards_up());
        assert_eq!(t.slots(), None, "no marks while hidden");
        assert_eq!(t.missed(), vec![]);
        assert_eq!(t.unread(), vec![], "hidden stays hidden");
        // The same cards are back, one rerolled while hidden.
        assert_eq!(
            t.seen(&[Some(1), Some(9), Some(3)], frames()),
            vec![Event::Back, Event::Rerolled { slot: 1, from: 2, to: 9 }]
        );
        assert!(t.cards_up() && !t.hidden());
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(close_cards(&mut t), vec![Event::Picked(9)]);
    }

    #[test]
    fn a_click_while_hidden_counts_when_the_next_look_reads_the_cards() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        close_cards(&mut t);
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![], "held");
        assert_eq!(t.unread(), vec![], "an unread look keeps it: the pixel check sees the cards");
        assert_eq!(t.seen(&ABC, frames()), vec![Event::Back, chose(1, MIDDLE, Made::Held)]);
        assert_eq!(close_cards(&mut t), vec![Event::Picked(2)]);
    }

    #[test]
    fn a_click_while_hidden_is_dropped_by_a_look_without_the_cards() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        close_cards(&mut t);
        t.click(MIDDLE.0, MIDDLE.1); // the scoreboard, where the middle card was
        assert_eq!(t.missed(), vec![]);
        assert_eq!(t.seen(&ABC, frames()), vec![Event::Back], "the click doesn't come back with them");
        assert_eq!(close_cards(&mut t), vec![Event::Hidden { clicks: 0, went: None }], "nor counts");
    }

    #[test]
    fn a_click_after_a_pixel_no_waits_for_the_next_look_and_after_an_unread_look_counts_at_once() {
        // Tab: the pixel check says no. A click then is held, and the next "no" drops it.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.missed();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![]);
        t.missed();
        assert_eq!(t.seen(&ABC, frames()), vec![], "dropped; nothing chosen");
        // A flicker: the next look reads the cards, so the click was on them.
        t.missed();
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(t.seen(&ABC, frames()), vec![chose(1, MIDDLE, Made::Held)]);
        // A tooltip: unread looks, then a click on the hovered card that picks it. Unread
        // looks don't count toward the close: five looks without the cards do.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.unread();
        t.unread();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![chose(1, MIDDLE, Made::Unread)]);
        assert_eq!(misses(&mut t, 4), vec![]);
        assert_eq!(t.missed(), vec![Event::Picked(2)]);
    }

    #[test]
    fn a_long_hover_keeps_the_cards_up_until_fifteen_seconds_of_unread_looks() {
        // A tooltip over two titles. The pixel check still sees the cards.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        for _ in 1..UNREAD_TO_HIDE {
            assert_eq!(t.unread(), vec![]);
        }
        assert!(t.cards_up(), "a 2.6 s hover, or a 14 s one, keeps them up");
        t.click(RIGHT.0, RIGHT.1);
        // The pick: the cards go.
        assert_eq!(close_cards(&mut t), vec![Event::Picked(3)]);
        // With no click, the cap hides them.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        let all: Vec<_> = (0..UNREAD_TO_HIDE).flat_map(|_| t.unread()).collect();
        assert_eq!(all, vec![Event::Hidden { clicks: 0, went: None }]);
        // A card clicked in view, then the pixel check stuck on "yes" for 15 s: that's the pick.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(MIDDLE.0, MIDDLE.1);
        let all: Vec<_> = (0..UNREAD_TO_HIDE).flat_map(|_| t.unread()).collect();
        assert_eq!(all, vec![Event::Picked(2)]);
    }

    #[test]
    fn a_held_click_the_cards_outlast_was_not_the_pick() {
        // The show control, or a popup's close button, over a card's area.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        close_cards(&mut t);
        t.click(LEFT.0, LEFT.1);
        assert_eq!(t.seen(&ABC, frames()), vec![Event::Back, chose(0, LEFT, Made::Held)]);
        assert_eq!(t.seen(&ABC, frames()), vec![]);
        assert_eq!(t.seen(&ABC, frames()), vec![]);
        assert_eq!(t.seen(&ABC, frames()), vec![Event::ChoiceDropped(0)], "three reads later: they stayed");
        t.click(1328, 712); // the pick, under the card: outside every area
        assert_eq!(close_cards(&mut t), vec![Event::Hidden { clicks: 2, went: None }], "not a wrong pick");
        // A held click the cards don't outlast is the pick: the cards go at once.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        close_cards(&mut t);
        t.click(LEFT.0, LEFT.1);
        t.seen(&ABC, frames());
        assert_eq!(close_cards(&mut t), vec![Event::Picked(1)]);
        // A click on the cards in view makes the choice firm again.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.unread();
        t.click(LEFT.0, LEFT.1); // tentative
        t.seen(&ABC, frames());
        t.click(MIDDLE.0, MIDDLE.1); // firm
        for _ in 0..4 {
            assert_eq!(t.seen(&ABC, frames()), vec![]);
        }
        assert_eq!(close_cards(&mut t), vec![Event::Picked(2)]);
    }

    #[test]
    fn other_cards_after_a_hide_close_it_as_an_unknown_pick() {
        let unknown = |clicks| Event::UnknownPick { clicks, clicked: None };
        let hidden_after = |first: &[Option<i64>]| {
            let mut t = Tracker::default();
            t.seen(first, frames());
            close_cards(&mut t);
            t
        };
        let mut t = hidden_after(&ABC);
        assert_eq!(t.seen(&DEF, frames()), vec![unknown(0), Event::Shown(DEF.to_vec())]);
        assert_eq!(t.picks(), &[Pick::Unknown]);
        // One the same and two changed: another screen.
        let mut t = hidden_after(&ABC);
        let next = [Some(1), Some(5), Some(6)];
        assert_eq!(t.seen(&next, frames()), vec![unknown(0), Event::Shown(next.to_vec())]);
        // One the same, one changed and one unread is too little after a hide.
        let mut t = hidden_after(&ABC);
        let next = [Some(1), Some(7), None];
        assert_eq!(t.seen(&next, frames()), vec![unknown(0), Event::Shown(next.to_vec())]);
        // Nothing the same.
        let mut t = hidden_after(&[Some(1), None, Some(3)]);
        assert_eq!(t.seen(&[None, Some(5), Some(6)], frames())[0], unknown(0));
        // Four cards after three.
        let mut t = hidden_after(&ABC);
        let four = [Some(1), Some(2), Some(3), Some(4)];
        assert_eq!(
            t.seen(&four, card_frames(GAME, Layout::Four)),
            vec![unknown(0), Event::Shown(four.to_vec())]
        );
    }

    #[test]
    fn back_on_one_card_forgets_a_slot_it_didnt_read_and_back_on_two_keeps_it() {
        // Back on one card, nothing changed: the slot that look left unread isn't trusted.
        let mut t = Tracker::default();
        t.seen(&[Some(1), None, Some(3)], frames());
        close_cards(&mut t);
        assert_eq!(
            t.seen(&[Some(1), Some(5), None], frames()),
            vec![Event::Back, Event::ReadLate { slot: 1, id: 5 }]
        );
        assert_eq!(t.slots(), Some(vec![Some(1), Some(5), None]));
        // Back on two: the third keeps its name, so a pick clicked as they come back is known.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        close_cards(&mut t);
        t.click(RIGHT.0, RIGHT.1);
        assert_eq!(
            t.seen(&[Some(1), Some(2), None], frames()),
            vec![Event::Back, chose(2, RIGHT, Made::Held)]
        );
        assert_eq!(close_cards(&mut t), vec![Event::Picked(3)]);
    }

    #[test]
    fn the_game_ending_with_the_cards_hidden_records_their_unknown_pick() {
        let mut t = Tracker::default();
        assert_eq!(t.finish(), vec![]);
        t.seen(&ABC, frames());
        assert_eq!(t.finish(), vec![], "cards in view at the end: no pick");
        close_cards(&mut t);
        assert_eq!(t.finish(), vec![Event::UnknownPick { clicks: 0, clicked: None }]);
        assert_eq!(t.picks(), &[Pick::Unknown]);
        assert!(!t.hidden());
    }

    #[test]
    fn a_click_on_a_card_never_read_is_an_unknown_pick_that_names_it() {
        let mut t = Tracker::default();
        t.seen(&[Some(1), None, Some(3)], frames());
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(close_cards(&mut t), vec![Event::UnknownPick { clicks: 1, clicked: Some(1) }]);
    }

    #[test]
    fn held_clicks_keep_the_last_four_and_a_failed_capture_drops_them() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        close_cards(&mut t);
        for x in [100, 200, 300, 400] {
            t.click(x, 100); // outside every area
        }
        t.click(MIDDLE.0, MIDDLE.1);
        let back = t.seen(&ABC, frames());
        assert_eq!(back.len(), 5, "Back and the last four clicks: {back:?}");
        assert_eq!(back[1], Event::Outside { x: 200, y: 100, held: true }, "the first click went");
        assert_eq!(back[4], chose(1, MIDDLE, Made::Held));
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        close_cards(&mut t);
        t.click(MIDDLE.0, MIDDLE.1);
        t.no_look();
        assert_eq!(t.seen(&ABC, frames()), vec![Event::Back]);
    }

    /// The cards up, a look without them (a popup starts), a click on the middle card, then four
    /// more looks without them: hidden, the click remembered.
    fn gone_after_a_click() -> Tracker {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.missed();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![], "held");
        assert_eq!(misses(&mut t, 4), vec![Event::Hidden { clicks: 0, went: Some(1) }]);
        t
    }

    #[test]
    fn a_click_on_a_card_in_view_supersedes_the_clicks_held_before_it() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.missed();
        assert_eq!(t.click(LEFT.0, LEFT.1), vec![], "held");
        assert_eq!(t.unread(), vec![]);
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![], "waits for the next look");
        assert_eq!(
            t.seen(&ABC, frames()),
            vec![chose(1, MIDDLE, Made::Unread)],
            "the older click doesn't come back"
        );
        assert_eq!(close_cards(&mut t), vec![Event::Picked(2)]);
    }

    #[test]
    fn a_click_before_fifteen_seconds_of_unread_looks_is_not_the_pick_as_they_go() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.missed();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![], "held");
        let all: Vec<_> = (0..UNREAD_TO_HIDE).flat_map(|_| t.unread()).collect();
        assert_eq!(all, vec![Event::Hidden { clicks: 0, went: None }]);
        assert_eq!(t.settle(), vec![]);
        assert_eq!(t.picks(), &[]);
    }

    #[test]
    fn a_click_as_the_cards_go_is_the_pick_when_they_dont_come_back() {
        // A pixel "no", then the pick click, then the cards are gone.
        let mut t = gone_after_a_click();
        assert_eq!(t.seen(&DEF, frames()), vec![Event::PickedGoing(2), Event::Shown(DEF.to_vec())]);
        assert_eq!(t.picks(), &[Pick::Known(2)]);
        let mut t = gone_after_a_click();
        assert_eq!(t.finish(), vec![Event::PickedGoing(2)]);
        assert_eq!(t.picks(), &[Pick::Known(2)]);
        // Never read: an unknown pick that names it.
        let mut t = Tracker::default();
        t.seen(&[Some(1), None, Some(3)], frames());
        t.missed();
        t.click(MIDDLE.0, MIDDLE.1);
        misses(&mut t, 4);
        assert_eq!(t.finish(), vec![Event::UnknownPick { clicks: 0, clicked: Some(1) }]);
    }

    #[test]
    fn a_click_as_the_cards_go_is_forgotten_when_they_come_back() {
        // The shop opens under the cursor: an item over the middle card's area.
        let mut t = gone_after_a_click();
        assert_eq!(t.seen(&ABC, frames()), vec![Event::Back]);
        t.click(LEFT.0, LEFT.1);
        assert_eq!(close_cards(&mut t), vec![Event::Picked(1)], "the real pick wins");
        // Back, then the pick clicked outside every area: no shop pick either.
        let mut t = gone_after_a_click();
        t.seen(&ABC, frames());
        t.click(1328, 712);
        assert_eq!(close_cards(&mut t), vec![Event::Hidden { clicks: 1, went: None }]);
        assert_eq!(t.finish(), vec![Event::UnknownPick { clicks: 1, clicked: None }]);
        // A click over a frame while hidden never names the pick.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        close_cards(&mut t);
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(t.settle(), vec![]);
        assert_eq!(t.finish(), vec![Event::UnknownPick { clicks: 0, clicked: None }]);
    }

    #[test]
    fn a_shard_click_after_a_click_as_the_cards_went_leaves_that_card_the_pick() {
        // The cards read, the pick click just after a look without them, another look without them, the
        // shards in their frame, a click on one: it waits, and the look without cards that decides it keeps
        // card 1, clicked as they went, as a chosen card is kept. The pick lands when the hide settles.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        for _ in 0..TENTATIVE_READS {
            t.seen(&ABC, frames());
        }
        t.missed();
        assert_eq!(t.click(LEFT.0, LEFT.1), vec![], "held");
        t.missed();
        for _ in 0..5 {
            assert_eq!(t.unread(), vec![]);
        }
        assert_eq!(t.unread_after_choice(), Some(0), "marks off, as before");
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![], "waits");
        assert!(t.just_clicked());
        let earlier = Earlier { slot: 0, looks: Looks { read: 0, unread: 5, gone: 1 } };
        assert_eq!(t.missed(), vec![Event::Kept { slot: 1, x: MIDDLE.0, y: MIDDLE.1, earlier }]);
        assert_eq!(misses(&mut t, 2), vec![Event::Hidden { clicks: 1, went: Some(0) }]);
        assert_eq!(t.settle(), vec![Event::PickedGoing(1)]);
        assert_eq!(t.picks(), &[Pick::Known(1)]);
        // The shards at the very next look: no look without the cards since that click, so it doesn't stand,
        // as a chosen card wouldn't. The shard's card is chosen.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        for _ in 0..TENTATIVE_READS {
            t.seen(&ABC, frames());
        }
        t.missed();
        t.click(LEFT.0, LEFT.1);
        for _ in 0..3 {
            t.unread();
        }
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![], "waits");
        let earlier = Some(Earlier { slot: 0, looks: Looks { read: 0, unread: 3, gone: 0 } });
        assert_eq!(
            t.missed(),
            vec![Event::Chose { slot: 1, x: MIDDLE.0, y: MIDDLE.1, how: Made::Unread, earlier }]
        );
        assert_eq!(misses(&mut t, 3), vec![Event::Picked(2)]);
    }

    #[test]
    fn a_click_on_the_next_set_after_a_click_as_the_cards_went_is_its_pick() {
        // Two sets back to back: the cards read, card 1 clicked as the first set went, the next set fading
        // in, card 2 of the next set clicked before it reads. The click moves to the next set, as after a
        // choice.
        let gone_then_clicked = |gone: usize| {
            let mut t = Tracker::default();
            t.seen(&ABC, frames());
            for _ in 0..TENTATIVE_READS {
                t.seen(&ABC, frames());
            }
            t.missed();
            t.click(LEFT.0, LEFT.1);
            for _ in 0..gone {
                t.missed();
            }
            for _ in 0..3 {
                t.unread();
            }
            assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![], "waits");
            t
        };
        let mut t = gone_then_clicked(1);
        assert_eq!(
            t.seen(&DEF, frames()),
            vec![Event::PickedGoing(1), Event::Shown(DEF.to_vec()), chose(1, MIDDLE, Made::Before)]
        );
        assert_eq!(close_cards(&mut t), vec![Event::Picked(5)]);
        assert_eq!(t.picks(), &[Pick::Known(1), Pick::Known(5)]);
        // The next set stays up: the click wasn't its pick. Card 1 stands on the first set, so nothing moves
        // back.
        let mut t = gone_then_clicked(1);
        t.seen(&DEF, frames());
        for _ in 1..TENTATIVE_READS {
            assert_eq!(t.seen(&DEF, frames()), vec![]);
        }
        assert_eq!(t.seen(&DEF, frames()), vec![Event::ChoiceDropped(1)]);
        assert_eq!(t.picks(), &[Pick::Known(1)]);
        // With no look without the first set after that click, card 1 doesn't stand. The next set read and
        // gone: the click was its pick, as after a choice.
        let mut t = gone_then_clicked(0);
        t.seen(&DEF, frames());
        assert_eq!(close_cards(&mut t), vec![Event::Picked(5)], "the next set read and gone: its pick");
        assert_eq!(t.picks(), &[Pick::Known(1), Pick::Known(5)]);
        // With the next set staying up, the click goes back to the first set, whose pick becomes card 2, as
        // for a chosen card.
        let mut t = gone_then_clicked(0);
        assert_eq!(
            t.seen(&DEF, frames()),
            vec![Event::PickedGoing(1), Event::Shown(DEF.to_vec()), chose(1, MIDDLE, Made::Before)]
        );
        for _ in 1..TENTATIVE_READS {
            assert_eq!(t.seen(&DEF, frames()), vec![]);
        }
        assert_eq!(
            t.seen(&DEF, frames()),
            vec![Event::ChoiceDropped(1), Event::PickMoved { slot: 1, id: Some(2) }]
        );
        assert_eq!(t.picks(), &[Pick::Known(2)]);
    }

    #[test]
    fn a_click_after_a_click_as_the_cards_went_is_decided_on_the_cards_at_the_long_unread_close() {
        // Fifteen seconds unread by the pixel check: the click as they went wasn't the pick, the later one
        // was.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        for _ in 0..TENTATIVE_READS {
            t.seen(&ABC, frames());
        }
        t.missed();
        t.click(LEFT.0, LEFT.1);
        t.unread();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![], "waits");
        for _ in 2..UNREAD_TO_HIDE {
            assert_eq!(t.unread(), vec![]);
        }
        assert_eq!(t.unread(), vec![chose(1, MIDDLE, Made::Unread), Event::Picked(2)]);
    }

    #[test]
    fn a_click_as_the_cards_went_after_a_choice_leaves_the_choice_standing() {
        // Card 1 chosen in view, a click on card 3 as the cards went, an unread look, a click on card 2: the
        // choice is what stands, not the click as they went.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        assert_eq!(t.click(LEFT.0, LEFT.1), vec![chose(0, LEFT, Made::InView)]);
        t.missed();
        assert_eq!(t.click(RIGHT.0, RIGHT.1), vec![], "held");
        t.unread();
        assert_eq!(t.click(MIDDLE.0, MIDDLE.1), vec![], "waits");
        let earlier = Earlier { slot: 0, looks: Looks { read: 0, unread: 1, gone: 1 } };
        assert_eq!(t.missed(), vec![Event::Kept { slot: 1, x: MIDDLE.0, y: MIDDLE.1, earlier }]);
        assert_eq!(misses(&mut t, 3), vec![Event::Picked(1)]);
    }

    #[test]
    fn a_settled_hide_closes_its_cards_and_the_same_cards_back_undo_its_pick() {
        let mut t = gone_after_a_click();
        assert_eq!(t.settle(), vec![Event::PickedGoing(2)]);
        assert_eq!(t.picks(), &[Pick::Known(2)], "for the notes, at once");
        assert!(!t.hidden() && !t.cards_up(), "closed, as a pick's cards are: the hook can stop");
        assert_eq!(t.closed(), Some(&ABC[..]), "its cards kept, to tell them back");
        assert_eq!(t.settle(), vec![], "once");
        // A click before the cards read back counts for nothing: no screen is up.
        assert_eq!(t.click(LEFT.0, LEFT.1), vec![]);
        // They come back after all: that wasn't the pick. They're up again, and a click now chooses.
        assert_eq!(t.seen(&ABC, frames()), vec![Event::Reopened, Event::Shown(ABC.to_vec())]);
        assert_eq!(t.picks(), &[]);
        assert_eq!(t.click(LEFT.0, LEFT.1), vec![chose(0, LEFT, Made::InView)]);
        assert_eq!(close_cards(&mut t), vec![Event::Picked(1)]);
        // Settled, then another screen: one pick.
        let mut t = gone_after_a_click();
        t.settle();
        assert_eq!(t.seen(&DEF, frames()), vec![Event::Shown(DEF.to_vec())]);
        assert_eq!(t.picks(), &[Pick::Known(2)]);
        // Settled, then the game ends: nothing more.
        let mut t = gone_after_a_click();
        t.settle();
        assert_eq!(t.finish(), vec![]);
        assert_eq!((t.picks(), t.hidden()), (&[Pick::Known(2)][..], false));
        // Settled, then the same game started again: its cards back still undo it.
        let mut t = gone_after_a_click();
        t.settle();
        let mut t = t.for_restart();
        assert_eq!(t.seen(&ABC, frames()), vec![Event::Reopened, Event::Shown(ABC.to_vec())]);
        assert_eq!(t.picks(), &[]);
        // Without a click as they went, settle does nothing: the cards stay hidden.
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        close_cards(&mut t);
        assert_eq!(t.settle(), vec![]);
        assert!(t.hidden());
        // A card never read: the unknown pick that names it, undone the same way.
        let mut t = Tracker::default();
        let read = [Some(1), None, Some(3)];
        t.seen(&read, frames());
        t.missed();
        t.click(MIDDLE.0, MIDDLE.1);
        misses(&mut t, 4);
        assert_eq!(t.settle(), vec![Event::UnknownPick { clicks: 0, clicked: Some(1) }]);
        assert!(!t.hidden());
        assert_eq!(t.seen(&read, frames()), vec![Event::Reopened, Event::Shown(read.to_vec())]);
        assert_eq!(t.picks(), &[]);
    }

    #[test]
    fn a_settled_screen_back_with_one_card_read_is_another_screen_as_after_any_pick() {
        // After a close the same screen needs two of its cards read (`SAME_SCREEN`). A hide's "one the same and
        // none changed" ends at the settle.
        let one = [Some(1), None, None];
        let mut t = gone_after_a_click();
        t.settle();
        assert_eq!(t.seen(&one, frames()), vec![Event::Shown(one.to_vec())]);
        assert_eq!(t.picks(), &[Pick::Known(2)], "the settled pick stays");
        // Before the settle, the same read is the hidden cards back.
        let mut t = gone_after_a_click();
        assert_eq!(t.seen(&one, frames()), vec![Event::Back]);
        assert_eq!(t.picks(), &[]);
    }

    #[test]
    fn the_screen_a_pick_came_from_is_the_hidden_one_wherever_its_pick_lands() {
        // The runner's pick count reads `closed()` as a pick lands. A pick clicked as the
        // cards went lands at the settle, the next screen or the game's end, from the hidden screen.
        let mut t = gone_after_a_click();
        assert_eq!(t.closed(), None, "nothing closed yet");
        t.settle();
        assert_eq!(t.closed(), Some(&ABC[..]), "at the settle, as the cards close");
        assert_eq!(t.seen(&DEF, frames()), vec![Event::Shown(DEF.to_vec())]);
        assert_eq!(t.closed(), None, "settled, then another screen: taken, as after any pick with none up");
        let mut t = gone_after_a_click();
        assert_eq!(t.seen(&DEF, frames()), vec![Event::PickedGoing(2), Event::Shown(DEF.to_vec())]);
        assert_eq!(t.closed(), Some(&ABC[..]), "at the next screen, not the new one");
        let mut t = gone_after_a_click();
        t.finish();
        assert_eq!(t.closed(), Some(&ABC[..]), "at the game's end");
        // The settled screen back: its pick goes, and so does the screen it came from.
        let mut t = gone_after_a_click();
        t.settle();
        assert_eq!(t.seen(&ABC, frames()), vec![Event::Reopened, Event::Shown(ABC.to_vec())]);
        assert_eq!(t.closed(), None);
    }

    const DEF: [Option<i64>; 3] = [Some(4), Some(5), Some(6)];

    #[test]
    fn a_screen_replaced_at_once_records_the_first_pick() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(t.seen(&DEF, frames()), vec![Event::Picked(2), Event::Shown(DEF.to_vec())]);
        assert_eq!(t.picks(), &[Pick::Known(2)]);
        assert_eq!(t.slots(), Some(DEF.to_vec()));
        assert_eq!(
            close_cards(&mut t),
            vec![Event::Hidden { clicks: 0, went: None }],
            "clicks do not carry over"
        );
        assert_eq!(t.picks(), &[Pick::Known(2)]);
    }

    #[test]
    fn a_screen_replaced_at_once_with_no_click_is_an_unknown_pick() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        assert_eq!(
            t.seen(&DEF, frames()),
            vec![Event::UnknownPick { clicks: 0, clicked: None }, Event::Shown(DEF.to_vec())]
        );
        assert_eq!(t.picks(), &[Pick::Unknown]);
    }

    #[test]
    fn a_reopen_after_a_known_pick_drops_that_pick() {
        let mut t = Tracker::default();
        t.seen(&ABC, frames());
        t.click(REROLL_BUTTON.0, REROLL_BUTTON.1);
        // A look reads card 2 after its reroll click, so the click on it took the card read.
        t.seen(&ABC, frames());
        t.click(MIDDLE.0, MIDDLE.1);
        assert_eq!(close_cards(&mut t), vec![Event::Picked(2)]);
        assert_eq!(t.picks(), &[Pick::Known(2)]);
        assert_eq!(t.seen(&ABC, frames()), vec![Event::Reopened, Event::Shown(ABC.to_vec())]);
        assert_eq!(t.picks(), &[]);
        assert_eq!(
            close_cards(&mut t),
            vec![Event::Hidden { clicks: 2, went: None }],
            "the click count carries over"
        );
    }

    #[test]
    fn four_cards_have_four_frames_to_click() {
        let mut t = Tracker::default();
        let four = [Some(1), Some(2), Some(3), Some(4)];
        assert_eq!(t.seen(&four, card_frames(GAME, Layout::Four)), vec![Event::Shown(four.to_vec())]);
        assert_eq!(
            t.click(1512, 450),
            vec![chose(3, (1512, 450), Made::InView)],
            "the fourth card, right of the three-card frames"
        );
        assert_eq!(close_cards(&mut t), vec![Event::Picked(4)]);
    }

    #[test]
    fn a_screen_read_again_as_four_cards_starts_its_slots_again() {
        let mut t = Tracker::default();
        t.seen(&[Some(1), Some(2), None], frames());
        t.click(MIDDLE.0, MIDDLE.1);
        let four = [Some(1), Some(2), Some(3), Some(4)];
        assert_eq!(t.seen(&four, card_frames(GAME, Layout::Four)), vec![Event::Shown(four.to_vec())]);
        assert_eq!(
            close_cards(&mut t),
            vec![Event::Hidden { clicks: 1, went: None }],
            "the click was on the old layout"
        );
    }

    #[test]
    fn checks_the_picks_against_the_match_history() {
        let any = |_| true;
        let recorded = [Pick::Known(1), Pick::Known(2), Pick::Unknown, Pick::Known(4)];
        let lines = vec![
            Check::Match(1),
            Check::Mismatch { recorded: 2, history: 5 },
            Check::Unknown { history: 3 },
            Check::Extra(Pick::Known(4)),
        ];
        assert_eq!(check(&recorded, &[1, 5, 3], any), PickCheck { lines, extras: vec![] });
        let one = check(&[Pick::Known(1)], &[1, 2], any);
        assert_eq!(one, PickCheck { lines: vec![Check::Match(1)], extras: vec![2] });
        assert_eq!(check(&[], &[], any), PickCheck::default());
        assert_eq!(check(&[], &[7], any), PickCheck { lines: vec![], extras: vec![7] });
    }

    /// The Pentakill event's holder (never a card), and its cards HEAVY, POWER, THRASH and DOOM.
    const HOLDER: i64 = 3176;
    const HEAVY: i64 = EVENT_CARDS[0];
    const POWER: i64 = EVENT_CARDS[1];
    const THRASH: i64 = EVENT_CARDS[2];
    const DOOM: i64 = EVENT_CARDS[3];

    fn augment(id: i64) -> bool {
        id != HOLDER
    }

    #[test]
    fn an_event_s_holder_and_picks_listed_first_shift_nothing() {
        // Riven: Pursuit of Haste (1), then HEAVY on the screen after it, Recursion (2), Slap Around
        // (3), Transmute: Chaos (4), and THRASH at 18; the history has six slots, the holder first.
        let k = Pick::Known;
        let recorded = [k(1), k(HEAVY), k(2), k(3), k(4), k(THRASH)];
        let c = check(&recorded, &[HOLDER, HEAVY, 1, 2, 3, 4], augment);
        let lines = vec![
            Check::Match(1),
            Check::Match(HEAVY),
            Check::Match(2),
            Check::Match(3),
            Check::Match(4),
            Check::Extra(k(THRASH)),
        ];
        assert_eq!(c, PickCheck { lines, extras: vec![HOLDER] });
        // Darius: the same, five picks.
        let c = check(&[k(5), k(HEAVY), k(6), k(7), k(8)], &[HOLDER, HEAVY, 5, 6, 7, 8], augment);
        assert_eq!(c.lines, [5, HEAVY, 6, 7, 8].map(Check::Match));
        assert_eq!(c.extras, vec![HOLDER]);
        // An event's card listed first doesn't take the place of the picks around it.
        let c = check(&[Pick::Unknown, k(1), k(HEAVY), k(2)], &[HEAVY, 9, 1, 2], augment);
        let lines =
            vec![Check::Unknown { history: 9 }, Check::Match(1), Check::Match(HEAVY), Check::Match(2)];
        assert_eq!(c, PickCheck { lines, extras: vec![] });
        // An event's screen closed without a click: the unknown pick is the history's card.
        let c = check(&[k(5), Pick::Unknown, k(6), k(7), k(8)], &[HOLDER, HEAVY, 5, 6, 7, 8], augment);
        let mut lines = vec![Check::Match(5), Check::Unknown { history: HEAVY }];
        lines.extend([6, 7, 8].map(Check::Match));
        assert_eq!(c, PickCheck { lines, extras: vec![HOLDER] });
        // An event's card read as another of them: a mismatch with the history's.
        let c = check(&[k(1), k(2), k(3), k(4), k(POWER)], &[HOLDER, HEAVY, 1, 2, 3, 4], augment);
        let mut lines = [1, 2, 3, 4].map(Check::Match).to_vec();
        lines.push(Check::Mismatch { recorded: POWER, history: HEAVY });
        assert_eq!(c, PickCheck { lines, extras: vec![HOLDER] });
        // The holder never stands for a pick, even beside an unknown one.
        let c = check(&[Pick::Unknown, k(9)], &[HOLDER, 10, 9], augment);
        assert_eq!(c.lines, vec![Check::Unknown { history: 10 }, Check::Match(9)]);
        assert_eq!(c.extras, vec![HOLDER]);
    }

    #[test]
    fn a_misread_pick_is_a_mismatch_in_its_place_and_extras_come_from_the_history_s_front() {
        let k = Pick::Known;
        // Smolder: an unknown pick, then Take'em Down Down Down (12) misread as DOOM.
        let c = check(&[Pick::Unknown, k(DOOM), k(13)], &[11, 12, 13], augment);
        let lines = vec![
            Check::Unknown { history: 11 },
            Check::Mismatch { recorded: DOOM, history: 12 },
            Check::Match(13),
        ];
        assert_eq!(c, PickCheck { lines, extras: vec![] });
        // More in the history than recorded between two matches: the first ones are the extras.
        let c = check(&[k(1), k(9), k(4)], &[1, 2, 3, 4], augment);
        assert_eq!(
            c.lines,
            vec![Check::Match(1), Check::Mismatch { recorded: 9, history: 3 }, Check::Match(4)]
        );
        assert_eq!(c.extras, vec![2]);
        // More recorded than the history has: the last ones aren't in it.
        let c = check(&[k(1), k(8), k(9)], &[1, 2], augment);
        assert_eq!(
            c.lines,
            vec![Check::Match(1), Check::Mismatch { recorded: 8, history: 2 }, Check::Extra(k(9))]
        );
        // A pick out of place matches there; the rest lines up around it.
        let c = check(&[k(1), k(2), k(3)], &[2, 1, 3], augment);
        assert_eq!(c.lines, [1, 2, 3].map(Check::Match));
    }
}
