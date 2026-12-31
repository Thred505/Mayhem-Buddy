//! The card reader: each look and why it is made, the picks it counts, the clicks on the cards, the
//! why line, and what it logs.

use super::*;
use augur_core::geometry::{band_rows, card_span, slot_of};
use augur_core::triggers::Trigger;

impl<'a> Runner<'a> {
    /// One look at the cards, when one is due: the cards are up, or a trigger holds (`scan_for`).
    pub(super) fn scan(&mut self, env: &mut dyn Env, now: Instant) {
        if self.reading_off {
            self.game.next_scan = None;
            self.game.reader.unknown(now);
            return;
        }
        // The loading screen, before the first level, isn't a minute of game.
        let Some(level) = self.watcher.game().map(|g| g.level).filter(|level| *level > 0) else {
            self.game.next_scan = None;
            self.game.reader.unknown(now);
            return;
        };
        // Every pass with the level known counts for the game's minutes, looking or not.
        self.game.reader.known(now);
        // While the cards are hidden, a click brings the next look sooner (though never within
        // `click_gap` of the last): if it was on the cards coming back, that look still finds them. In the
        // watch that gap is the watch's own pace; past it, a trigger that opens sooner keeps its time (a
        // death's first look).
        // Past the watch's 2 min (`HIDDEN_LOOKS`), it is what makes that look. Not while captures fail: the
        // tries keep their pace (the heartbeat past `FAILING_SLOW`), and the clicks wait for the next.
        if self.listening && self.game.tracker.hidden() && self.game.failing_since.is_none() {
            let clicks = env.clicks();
            if !clicks.is_empty() {
                self.game.clicks_waiting.extend(clicks);
                let gap_end = self.game.looked_at.map_or(now, |at| at + self.click_gap(now));
                let soon = if self.watching(now) { gap_end } else { self.floor(gap_end, now) };
                self.game.next_scan = Some(self.game.next_scan.map_or(soon, |at| at.min(soon)));
            }
        }
        let Some(why) = self.scan_for(level, now) else {
            // No look. A floor whose time has passed would wake the loop at every pass.
            self.game.next_scan = self.game.next_scan.filter(|at| *at > now);
            self.restart_deaf_hook(env);
            return;
        };
        let pause = why.pause();
        if self.game.next_scan.is_some_and(|at| now < at) {
            self.restart_deaf_hook(env);
            return;
        }
        self.game.next_scan = Some(self.floor_after(why, now));
        self.game.looked_at = Some(now);
        if self.fullscreen {
            // Clicks in Fullscreen can't be placed on the cards: drop them, and stop the hook until
            // League is in Borderless again. The look is missed, and the passes wait for the polls:
            // the settings' read that says Borderless again comes in one, and that pass looks.
            let _ = env.clicks();
            self.game.clicks_waiting.clear();
            if self.listening {
                self.listen(env, false);
            }
            self.game.triggers.look_missed();
            self.game.next_scan = None;
            return;
        }
        // Clicks first: they came before this look's picture. Clicks made while League isn't in
        // front belong to other apps: drop them.
        let mut clicks = std::mem::take(&mut self.game.clicks_waiting);
        clicks.extend(env.clicks());
        let Some(window) = self.read_window(env).filter(|w| w.foreground) else {
            // The next look in front turns the hook back on; the floor stays, so that comes quickly.
            if self.listening {
                self.listen(env, false);
            }
            self.game.triggers.look_missed();
            return;
        };
        for (x, y) in clicks {
            let events = self.game.tracker.click(x, y);
            self.report(events);
        }
        let cap = capture_rect(window.rect);
        let started = std::time::Instant::now();
        // The frame goes back once this look is done with it, on every path from here.
        let mut bgra = std::mem::take(&mut self.frame);
        // A capture area with no pixels (a window too small for one) fails as the real capture
        // does, before asking it.
        let Some((w, h)) = cap.pixel_size().and_then(|size| env.capture(cap, &mut bgra).then_some(size))
        else {
            self.frame = bgra;
            if !self.game.capture_failed {
                self.say("Capture failed");
                self.game.capture_failed = true;
            }
            self.game.tracker.no_look();
            self.game.triggers.look_missed();
            self.failed_capture(now, pause);
            return;
        };
        let captured = std::time::Instant::now();
        if self.game.capture_failed {
            self.say("Capture working again");
            self.game.capture_failed = false;
        }
        self.game.failing_since = None;
        self.game.triggers.looked(now);
        // While Augur can't tell whether you're dead, the reader looks as it did before the triggers:
        // said once a game, from level 3 (an answer early in the loading may have no entry for you yet).
        if level >= 3 && self.dead(now).is_none() && !std::mem::replace(&mut self.game.cant_tell_said, true) {
            self.say(&format!(
                "Card reader: can't tell from the Live Client whether you're dead (no entry for you, or no \
                 answer for {} s); looking as before until it can",
                BUILD_FRESH.as_secs()
            ));
        }
        // What the overlay draws now and drew a moment ago, followed even while it's kept out of
        // captures, so a change of that is known. While its marks show in captures, they're
        // blanked first; while card marks are blanked, carried ones too, the band stands in for
        // the pixel check, whose rows they cover.
        let on_screen = self.overlay();
        let ink = self.ink.at(&on_screen, now);
        let marks_up = self.ink_in_captures && self.ink.cards_blanked();
        if self.ink_in_captures {
            ink::blank(&mut bgra, w, &ink::in_capture(&ink, cap));
        }
        // After a card was chosen, cards left unread may be the next set coming in: a changed band is read
        // sooner.
        self.game
            .watch
            .read_soon(self.game.tracker.unread_after_choice().is_some(), self.game.tracker.just_clicked());
        let seen = self.game.watch.look(self.ocr, &self.matcher, &bgra, w, h, now, marks_up);
        self.game.reader.look(captured - started, captured.elapsed(), self.game.watch.read_text(), why);
        if self.game.watch.read_text() {
            self.game.last_ocr = Some(now);
        }
        self.game.cards_gone = matches!(seen, Seen::NoCards);
        // An unread look, or a `Same` that repeats one (a read's `Same` keeps its slots).
        let unread = matches!(seen, Seen::Unread { .. })
            || (matches!(seen, Seen::Same) && self.game.last_slots.is_none());
        let slots = match seen {
            Seen::Read { reading: r, overruled } => {
                if overruled && !self.game.pixel_missed {
                    self.game.pixel_missed = true;
                    self.say("Cards read though the pixel check missed them");
                }
                self.game.read_lines = r.lines;
                Some((r.layout, r.slots))
            }
            Seen::Same => self.game.last_slots.clone(),
            Seen::Unread { reading, evidence } => {
                if evidence {
                    self.unread_band(&bgra, w, h, reading.engine_failed, now);
                }
                None
            }
            Seen::NoCards => None,
        };
        if let Some((layout, read)) = &slots {
            self.unread_slots(read, *layout, w, h, now);
        }
        self.frame = bgra;
        self.game.last_slots = slots.clone();
        let mut events = match slots {
            Some((layout, slots)) => self.game.tracker.seen(&slots, click_areas(window.rect, layout)),
            None if unread => self.game.tracker.unread(),
            None => self.game.tracker.missed(),
        };
        // A new screen (not one reopened, whose cards come again) found by a trigger: how soon after its
        // cause, before this look's pick moves it. While Augur can't tell whether you're dead, no death is
        // a cause.
        if let ScanFor::By(t) = why
            && t != Trigger::CantTell
            && self.dead(now).is_some()
            && events.iter().any(|e| matches!(e, Event::Shown(_)))
            && !events.iter().any(|e| matches!(e, Event::Reopened))
        {
            self.game.reader.cards(t, self.game.triggers.since(t, now));
            // A screen at a death the count owes nothing at: a pick it missed, or an extra screen. Not while a
            // missed look holds it too: the card may be the one that look was owed. (`DeathCheck` comes after
            // `Missed` in `Trigger::ALL`, so for it this changes nothing.)
            if matches!(t, Trigger::DeathCheck | Trigger::LevelUpDead)
                && self.owed(level) == 0
                && !self.game.triggers.missed(now)
            {
                let n = self.regular_picks();
                let s = if n == 1 { "" } else { "s" };
                self.say(&format!("Cards at a death with nothing owed (level {level}, {n} pick{s} counted)"));
            }
        }
        if events.iter().any(|e| matches!(e, Event::Hidden { .. })) {
            (self.game.hidden_at, self.game.hides) = (Some(now), self.game.hides + 1);
            self.game.triggers.hidden(now + HIDDEN_WATCH);
        }
        // The watch is over with no Back: a card clicked as the cards went is the pick, and its cards close with
        // it.
        let mut settled = false;
        if self.game.hidden_at.is_some() && !self.watching(now) {
            let picked = self.game.tracker.settle();
            settled = !picked.is_empty();
            events.extend(picked);
        }
        if !self.game.tracker.hidden()
            && let Some(at) = self.game.hidden_at.take()
        {
            self.hide_ended(now.saturating_duration_since(at));
            // Cards back, or another screen, end the hidden cards' looks. A settle doesn't: while a pick is still
            // owed (an event's pick leaves the level's), their half-second looks keep their 2 min, and with none
            // owed the pick below ends their slow ones.
            if !settled {
                self.game.triggers.shown();
            }
        }
        self.count_picks(level, now);
        if events
            .iter()
            .any(|e| matches!(e, Event::Picked(_) | Event::PickedGoing(_) | Event::UnknownPick { .. }))
        {
            // A screen that follows a pick comes while the shop is still open.
            self.game.triggers.picked(now);
            // The next screen's cards are new: each slot may say its line again, and the hook may
            // be started again.
            (self.game.slot_unread, self.game.slot_said, self.game.hook_restarted) =
                ([None; 4], [false; 4], false);
        }
        let want = self.hook_wanted();
        if want != self.listening {
            self.listen(env, want);
        } else {
            self.restart_deaf_hook(env);
        }
        // The next look follows what this one found: cards that just came up get the cards-up pace,
        // a pick its looks after. With none due, this look's pause stays the floor.
        if let Some(next) = self.scan_for(level, now) {
            self.game.next_scan = Some(self.floor_after(next, now));
        }
        self.report(events);
        // After a click, cards this look couldn't read (another screen, or a hover) lost their marks.
        if let Some(k) = self.game.tracker.unread_after_choice()
            && !std::mem::replace(&mut self.marks_off_said, true)
        {
            self.say(&format!("Cards unread after the click on card {}: marks off until they read", k + 1));
        }
    }

    /// Why a look is due at `level` now: the cards (up, hidden in the watch, or a click waiting while hidden), else
    /// the first trigger that holds; `None`: no look.
    pub(super) fn scan_for(&self, level: i64, now: Instant) -> Option<ScanFor> {
        let hidden = self.game.tracker.hidden();
        if self.game.tracker.cards_up()
            || (hidden && (self.watching(now) || !self.game.clicks_waiting.is_empty()))
        {
            return Some(ScanFor::Cards);
        }
        self.game.triggers.holds(now, self.owed(level), self.dead(now)).map(ScanFor::By)
    }

    /// The next look's floor at `at`, or at the next trigger to open when that comes first (a death's first look, the
    /// start's): a slower look's pause never puts one off. `next_open` gives only opens after `now`, so a floor after
    /// `now` stays after it.
    pub(super) fn floor(&self, at: Instant, now: Instant) -> Instant {
        self.game.triggers.next_open(now).map_or(at, |open| at.min(open))
    }

    /// The floor a look for `why` at `now` leaves: its pause on, cut at the next trigger to open (`floor`) unless the
    /// cards are up or in the hide watch. Their 0.2 s pace looks sooner than any trigger's, so a cut would only add a
    /// look. A look made because a click waits while they're hidden past the watch has no such pace: cut, so it
    /// can't put off a death's first look.
    fn floor_after(&self, why: ScanFor, now: Instant) -> Instant {
        let at = now + why.pause();
        let paced = why == ScanFor::Cards && (self.game.tracker.cards_up() || self.watching(now));
        if paced { at } else { self.floor(at, now) }
    }

    /// The picks owed at `level`: the owed levels reached less the picks that count for them.
    pub(super) fn owed(&self, level: i64) -> usize {
        owed_levels(level).saturating_sub(self.regular_picks())
    }

    /// Dead, as the last answer said; `None` when Augur can't tell: that answer had no entry for you, or it is
    /// older than `BUILD_FRESH`. No death can be learned then.
    pub(super) fn dead(&self, now: Instant) -> Option<bool> {
        match &self.game.build {
            Some((b, at)) if !self.game.you_missing && now.saturating_duration_since(*at) <= BUILD_FRESH => {
                Some(b.dead)
            }
            _ => None,
        }
    }

    /// Follow the tracker's picks at `level`, at `now`. A new one is one of the owed levels'
    /// when a pick was due as it was recorded and its screen isn't an event's; else an extra, or an
    /// event's. So an extra screen (an event's, or a pick level's follow-up) doesn't count, a pick
    /// level's screen opened late does, and so does an unknown pick on a screen that was due. A pick
    /// taken back (the same cards back) goes. It goes by count, not by screen: an extra screen held
    /// open past the next pick level counts, and that level's own screen after it doesn't, so the
    /// total stays right. A pick level read within `FAST_WINDOW` after an extra's pick makes it that
    /// level's: its screen was picked before Augur read the level.
    fn count_picks(&mut self, level: i64, now: Instant) {
        let picks = self.game.tracker.picks().len();
        self.game.counts.truncate(picks);
        // An event's screen shows only its cards (`EVENT_CARDS`): one such card among others is a
        // misread.
        let screen = self.game.tracker.closed().unwrap_or_default();
        let read: Vec<i64> = screen.iter().flatten().copied().collect();
        let event = read.len() >= 2 && read.iter().all(|id| EVENT_CARDS.contains(id));
        for _ in self.game.counts.len()..picks {
            let due = owed_levels(level) > self.regular_picks();
            self.game.counts.push(match (due, event) {
                (_, true) => Counts::Event,
                (true, false) => Counts::Level,
                (false, false) => Counts::Extra(now),
            });
        }
        if owed_levels(level) > self.regular_picks()
            && let Some(late) =
                self.game.counts.iter_mut().rev().find(
                    |c| matches!(c, Counts::Extra(at) if now.saturating_duration_since(*at) <= FAST_WINDOW),
                )
        {
            *late = Counts::Level;
        }
    }

    /// The picks this game that count for the owed levels.
    pub(super) fn regular_picks(&self) -> usize {
        self.game.counts.iter().filter(|c| **c == Counts::Level).count()
    }

    /// A hide that lasted `took`.
    pub(super) fn hide_ended(&mut self, took: Duration) {
        self.game.hidden_for += took;
        self.game.longest_hide = self.game.longest_hide.max(took);
    }

    /// The hook stays on while the cards are up or hidden, so a click as they come back counts. A settled hide has
    /// closed them, which turns it off.
    fn hook_wanted(&self) -> bool {
        self.game.tracker.cards_up() || self.game.tracker.hidden()
    }

    /// Windows drops a hook that answers late, and its thread can end: while it is on for the cards, started again,
    /// once a screen, said at the game's first and counted at its end. Clicks it still holds wait for the next look.
    /// Asked at each pass, a look or not: past the hidden cards' looks, none may come before the click on them.
    fn restart_deaf_hook(&mut self, env: &mut dyn Env) {
        if !self.listening || !self.hook_wanted() || self.game.hook_restarted || env.hook_hears() {
            return;
        }
        self.game.hook_restarted = true;
        self.game.hook_restarts += 1;
        if self.game.hook_restarts == 1 {
            self.say("The mouse hook heard nothing while the mouse moved, so it was started again");
        }
        let held = env.clicks();
        self.game.clicks_waiting.extend(held);
        env.listen_clicks(false);
        self.listen(env, true);
    }

    /// Hidden cards still in `HIDDEN_WATCH`.
    fn watching(&self, now: Instant) -> bool {
        self.game.hidden_at.is_some_and(|at| now.saturating_duration_since(at) < HIDDEN_WATCH)
    }

    /// How soon after the last look a click while hidden can bring the next: the cards-up pace in
    /// the watch, then half a second, so a fight's clicks can't drive the captures up.
    pub(super) fn click_gap(&self, now: Instant) -> Duration {
        if self.watching(now) { SCAN_CARDS } else { SCAN_FAST }
    }

    /// The outside clicks past `OUTSIDE_SAID`, in one line, then the count starts again.
    pub(super) fn say_outside_more(&mut self) {
        let n = std::mem::take(&mut self.game.outside_more);
        self.game.outside_said = 0;
        if n > 0 {
            self.say(&format!("…and {n} more click{} outside the cards", if n == 1 { "" } else { "s" }));
        }
    }

    /// Where a click at (`x`, `y`), in screen pixels, landed in the game window: "x 0.308, y 0.417
    /// of the game window". `None` with no game window known.
    fn in_window(&self, x: i32, y: i32) -> Option<String> {
        let r = self.game_window.map(|w| w.rect).filter(|r| r.w > 0 && r.h > 0)?;
        Some(format!(
            "x {:.3}, y {:.3} of the game window",
            (x - r.x) as f32 / r.w as f32,
            (y - r.y) as f32 / r.h as f32
        ))
    }

    /// What follows "Clicked card N": where it landed, when the game window is known, and how it
    /// was made unless in view.
    fn click_place(&self, x: i32, y: i32, how: Made) -> String {
        let at = self.in_window(x, y).map(|at| format!(" at {at}")).unwrap_or_default();
        let how = match how {
            Made::InView => "",
            Made::Unread => ", with the cards unread",
            Made::Held => ", made while they were out of view",
            Made::Before => ", made before they read",
        };
        format!("{at}{how}")
    }

    /// A failed capture with League in front. The hook stays: clicks still count against the cards'
    /// last frames. After `FAILING_SLOW` of these, the reader looks at the heartbeat's pace.
    fn failed_capture(&mut self, now: Instant, pause: Duration) {
        self.game.failing_since.get_or_insert(now);
        if self.failing_slow(now) {
            self.game.next_scan = Some(now + pause.max(HEARTBEAT));
        }
    }

    /// Captures have failed for `FAILING_SLOW`: their tries come at the heartbeat's pace.
    pub(super) fn failing_slow(&self, now: Instant) -> bool {
        self.game.failing_since.is_some_and(|since| now.saturating_duration_since(since) >= FAILING_SLOW)
    }

    /// Start or stop recording clicks; say once a game when Windows refuses.
    fn listen(&mut self, env: &mut dyn Env, on: bool) {
        self.listening = on;
        let hooked = env.listen_clicks(on);
        if on {
            self.game.tracker.clicks_seen(hooked);
        }
        if !hooked && on && !self.game.hook_refused {
            self.game.hook_refused = true;
            self.say(
                "The mouse hook was refused, so picks will be unknown, and a card left unread shows no mark until it reads",
            );
        }
    }

    /// Say what OCR read in the column of each card slot still unread `UNREAD_SLOT_AFTER` after the
    /// cards around it read (`slots`, this look's, in `layout` in a capture `w` by `h`), once a
    /// pick's screen and `UNREAD_SLOT_LINES` a game: the text of a title the reader can't read beside
    /// ones it can, kept in augur.log past the game's end. Rerolls of the other cards keep the
    /// unread one, so they say nothing more; a slot that reads starts over. A card rerolled straight
    /// from one unread title to another says nothing more either: the first line names what was
    /// read there.
    pub(super) fn unread_slots(
        &mut self,
        slots: &[Option<i64>],
        layout: Layout,
        w: u32,
        h: u32,
        now: Instant,
    ) {
        for (k, slot) in slots.iter().enumerate().take(self.game.slot_unread.len()) {
            if slot.is_some() {
                (self.game.slot_unread[k], self.game.slot_said[k]) = (None, false);
                continue;
            }
            let since = *self.game.slot_unread[k].get_or_insert(now);
            if self.game.slot_said[k] || now.saturating_duration_since(since) < UNREAD_SLOT_AFTER {
                continue;
            }
            self.game.slot_said[k] = true;
            if self.game.slot_lines < UNREAD_SLOT_LINES {
                self.game.slot_lines += 1;
                let line = unread_slot_line(k, &self.game.read_lines, layout, w, h);
                self.say(&line);
            }
        }
    }

    /// Say that the cards are up but unread, saving the title band as evidence: `BANDS_PER_GAME` a
    /// game, then the line alone, at most once every `UNREAD_SAY_EVERY`.
    fn unread_band(&mut self, bgra: &[u8], w: u32, h: u32, engine_failed: bool, now: Instant) {
        let what = if engine_failed { "OCR engine failed" } else { "Cards up but unread" };
        if self.game.bands_saved < BANDS_PER_GAME {
            self.game.bands_saved += 1;
            match save_band(&self.logs, bgra, w, h, BANDS_KEPT) {
                Ok(path) => self.say(&format!("{what}. Saved {}", augur_core::cache::file_name(&path))),
                Err(e) => self.say(&format!("{what}. Couldn't save the title band: {e}")),
            }
        } else if self.game.unread_said.is_none_or(|at| now.saturating_duration_since(at) >= UNREAD_SAY_EVERY)
        {
            self.say(&format!("{what}. Not saved: this game has {BANDS_PER_GAME} card images already"));
        } else {
            return;
        }
        self.game.unread_said = Some(now);
    }

    pub(super) fn report(&mut self, events: Vec<Event>) {
        for event in events {
            // A why lasts for its screen. Cards that close or hide set it aside, but the same cards may
            // come back (that close wasn't a pick, or the hide is over), and its why with them.
            match &event {
                Event::Picked(_)
                | Event::PickedGoing(_)
                | Event::UnknownPick { .. }
                | Event::Hidden { .. } => {
                    // Only a why that's up: a pick settled while hidden finds it set aside already.
                    if let Some(why) = self.game.why_now.take() {
                        self.game.why_closed = Some(why);
                    }
                }
                Event::Reopened | Event::Back => {
                    if let Some(why) = self.game.why_closed.take() {
                        self.game.why_now = Some(why);
                    }
                }
                _ => {}
            }
            // The outside clicks past the lines, before the pick's line.
            if matches!(event, Event::Picked(_) | Event::PickedGoing(_) | Event::UnknownPick { .. }) {
                self.say_outside_more();
            }
            let line = match &event {
                Event::Shown(slots) => format!("Cards: {}", self.views(slots)),
                Event::Rerolled { slot, from, to } => {
                    let now = self.game.tracker.slots().map(|s| self.views(&s)).unwrap_or_default();
                    format!(
                        "Reroll, card {}: {} -> {}. Cards: {now}",
                        slot + 1,
                        self.name(*from),
                        self.name(*to)
                    )
                }
                Event::RerollUnread { slot, from } => {
                    let now = self.game.tracker.slots().map(|s| self.views(&s)).unwrap_or_default();
                    format!("Reroll, card {}: {} -> (unread). Cards: {now}", slot + 1, self.name(*from))
                }
                Event::ReadLate { slot, id } => format!("Card {} read: {}", slot + 1, self.name(*id)),
                Event::Chose { slot, x, y, how, earlier } => {
                    let mut line = format!("Clicked card {}{}", slot + 1, self.click_place(*x, *y, *how));
                    if let Some(e) = earlier {
                        line += &format!("; card {} was clicked {}", e.slot + 1, looks_before(e.looks));
                    }
                    line
                }
                Event::Kept { slot, x, y, earlier } => format!(
                    "Clicked card {}{}: card {}, clicked {}, stays chosen",
                    slot + 1,
                    self.click_place(*x, *y, Made::Unread),
                    earlier.slot + 1,
                    looks_before(earlier.looks)
                ),
                Event::Outside { x, y, held } => {
                    let Some(at) = self.in_window(*x, *y) else {
                        continue;
                    };
                    if self.game.outside_said == OUTSIDE_SAID {
                        self.game.outside_more += 1;
                        continue;
                    }
                    self.game.outside_said += 1;
                    let held = if *held { ", made while they were out of view" } else { "" };
                    format!("Click outside the cards at {at}{held}")
                }
                Event::ChoiceDropped(slot) => {
                    format!("The cards stayed after the click on card {}: it wasn't the pick", slot + 1)
                }
                Event::ChoiceCleared(slot) => {
                    format!("Card {} changed after the click: it was a reroll", slot + 1)
                }
                Event::PickMoved { slot, id } => {
                    let there = match id {
                        Some(id) => format!("picked {} there", self.name(*id)),
                        None => format!("card {} there, whose name was never read", slot + 1),
                    };
                    format!("The click made before these cards read was on the cards before them: {there}")
                }
                Event::Picked(id) => format!("Picked {}", self.name(*id)),
                Event::PickedGoing(id) => {
                    format!("Picked {} (clicked as the cards went out of view)", self.name(*id))
                }
                Event::UnknownPick { clicked: Some(k), .. } => {
                    format!(
                        "Cards closed after a click on card {}, whose name was never read: unknown pick",
                        k + 1
                    )
                }
                Event::UnknownPick { clicks, clicked: None } => {
                    let s = if *clicks == 1 { "" } else { "s" };
                    format!(
                        "Cards closed without a click on a card ({clicks} click{s} elsewhere): unknown pick"
                    )
                }
                Event::Hidden { went: Some(k), .. } => {
                    format!(
                        "Cards hidden right after a click on card {}: that's the pick unless they come back",
                        k + 1
                    )
                }
                Event::Hidden { clicks, went: None } => {
                    let s = if *clicks == 1 { "" } else { "s" };
                    format!("Cards hidden with no card clicked ({clicks} click{s} elsewhere): not a pick")
                }
                Event::Back => "The same cards are back".into(),
                Event::Reopened => "The same cards are back: that close wasn't a pick".into(),
            };
            self.say(&line);
            match &event {
                Event::Shown(slots) => {
                    self.marks_off_said = false;
                    // A new screen, or the cards that came back (whose why is back already).
                    self.game.why_closed = None;
                    if self.game.why_now.is_none() {
                        self.show_why(slots);
                    }
                    if let Some(line) = self.plan_said() {
                        self.say(&line);
                    }
                    self.pick_was = Some(self.pick_mode());
                }
                // A reroll takes away the why of the card it takes away, and it can bring one while
                // none shows; so can a card read late.
                Event::Rerolled { from, .. } | Event::RerollUnread { from, .. } => {
                    self.drop_gone_why(*from);
                    if self.game.why_now.is_none()
                        && let Some(slots) = self.game.tracker.slots()
                    {
                        self.show_why(&slots);
                    }
                }
                Event::ReadLate { .. } if self.game.why_now.is_none() => {
                    if let Some(slots) = self.game.tracker.slots() {
                        self.show_why(&slots);
                    }
                }
                _ => {}
            }
        }
    }

    /// What a screen's first look says of the plan, and a flip says again: "Plan on the left:
    /// <lines>; why <name>" where the pick block fits, else "Above the cards: <lines>", the why among
    /// them where it has room. `None` with nothing to say.
    fn plan_said(&self) -> Option<String> {
        let mut under = self.with_scene(|s| s.under()).unwrap_or_default();
        if self.pick_mode().is_none() {
            if let Some(why) = &self.game.why_now {
                with_why(&mut under, why);
            }
            return (!under.is_empty()).then(|| format!("Above the cards: {}", under.join(" / ")));
        }
        let why = self.game.why_now.as_ref().map(|why| format!("why {}", why.name));
        let lines = (!under.is_empty()).then(|| under.join(" / "));
        let said: Vec<String> = lines.into_iter().chain(why).collect();
        (!said.is_empty()).then(|| format!("Plan on the left: {}", said.join("; ")))
    }

    /// The pick block's place, followed once a pass while the cards are drawn: when it changes
    /// (League resized, or the look changed), the next style's why can come where the lines above
    /// the cards had no room for it, when none is up; and a flip between the block and the lines says
    /// the plan's place again. While the cards are hidden or their marks are off for a look, nothing
    /// is drawn, so nothing is said or spent; the change lands once they're drawn again.
    pub(super) fn follow_pick(&mut self) {
        if !self.game.tracker.cards_up() && !self.game.tracker.hidden() {
            // No screen: the next one's place is said with its cards.
            self.pick_was = None;
            return;
        }
        if !self.cards_drawn() {
            return;
        }
        let pick = self.pick_mode();
        let Some(was) = self.pick_was.replace(pick) else { return };
        if pick == was {
            return;
        }
        if self.game.why_now.is_none()
            && let Some(slots) = self.game.tracker.slots()
        {
            self.show_why(&slots);
        }
        if pick.is_some() != was.is_some()
            && let Some(line) = self.plan_said()
        {
            self.say(&line);
        }
    }

    /// The next style's why line, for the cards in `slots`, when one is left this game and it has
    /// room: always in the pick block, above the cards only under fewer than two lines. Said once a
    /// style a game.
    fn show_why(&mut self, slots: &[Option<i64>]) {
        let offers: Vec<i64> = slots.iter().flatten().copied().collect();
        let shown = &self.whys_shown;
        let block = self.pick_mode().is_some();
        let Some(Some((why, cards))) = self.with_scene(|s| {
            let why = s.why(&offers, shown).filter(|_| block || s.under().len() < 2)?;
            let cards = s.why_cards(&offers, &why.id);
            Some((why, cards))
        }) else {
            return;
        };
        self.say(&format!("Why: {}", why.name));
        self.whys_shown.insert(why.id.clone());
        self.game.why_now = Some(why);
        self.game.why_cards = cards;
    }

    /// After a card was rerolled from `from`: the why up goes when it came with `from`, none of the
    /// cards it came with is still up, and no card up now leads to it. It then no longer counts as
    /// shown, so it can come back with its card. A why the card didn't come with stays, whatever the
    /// cards now say.
    fn drop_gone_why(&mut self, from: i64) {
        let (Some(id), Some(slots)) =
            (self.game.why_now.as_ref().map(|w| w.id.clone()), self.game.tracker.slots())
        else {
            return;
        };
        let now: Vec<i64> = slots.iter().flatten().copied().collect();
        let cards = &self.game.why_cards;
        if !cards.contains(&from) || cards.iter().any(|c| now.contains(c)) {
            return;
        }
        if self.with_scene(|s| s.why_up(&now, &id)) != Some(false) {
            return;
        }
        if let Some(why) = self.game.why_now.take() {
            self.whys_shown.remove(&why.id);
            self.say(&format!("Why gone: {} (its card was rerolled away)", why.name));
        }
    }

    /// What the overlay would show: "S 54.2% Mystic Punch, unlocks Punch loop | B 49.8% Sneakerhead,
    /// Strong with Blade Waltz | few games ...". The notes come from the play styles and the card
    /// reasons.
    fn views(&self, slots: &[Option<i64>]) -> String {
        let champion = self.watcher.game().and_then(|g| g.champion);
        let picked = self.game.tracker.known();
        let cards: Vec<String> = slots
            .iter()
            .map(|slot| {
                let Some(id) = *slot else { return "(unread)".to_string() };
                let Some(view) = augur_core::score::score(&self.pack, champion, &[id], &picked).pop() else {
                    return self.name(id);
                };
                let tier = view.label();
                let note = self.with_scene(|s| s.note(id)).flatten();
                let note = note.map(|n| format!(", {}", after_comma(&n))).unwrap_or_default();
                format!("{tier} {}{note}", self.name(id))
            })
            .collect();
        cards.join(" | ")
    }
}

/// "Unlocks Punch loop" -> "unlocks Punch loop", to sit after a comma.
fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_lowercase().chain(chars).collect()).unwrap_or_default()
}

/// A note as it reads after a comma. Only a note that starts with a word of ours loses its
/// capital: a pair, a feed or a reason can start with a name or an acronym ("AP augment, you're
/// AD"), and a goal starts with "+". A unique style's star stays in front ("✦ unlocks Kamikaze").
pub(super) fn after_comma(note: &Note) -> String {
    match note {
        Note::Builds { .. } | Note::Unlocks { .. } => {
            let text = note.text();
            match text.strip_prefix(STAR) {
                Some(rest) => format!("{STAR}{}", lower_first(rest)),
                None => lower_first(&text),
            }
        }
        Note::Goal { .. } | Note::Pair { .. } | Note::Feed { .. } | Note::Reason { .. } => note.text(),
    }
}

/// The line said for card slot `k` still unread: what OCR read in its column of the title band
/// (`lines`, places as fractions of a capture `w` by `h` in `layout`; none outside the cards' span),
/// top to bottom, each text once, at most `UNREAD_TEXT_LINES` of them, each cut to
/// `UNREAD_TEXT_CHARS` letters.
pub(super) fn unread_slot_line(k: usize, lines: &[Line], layout: Layout, w: u32, h: u32) -> String {
    let (top, rows) = band_rows(h);
    let band = top as f32 / h as f32..=(top + rows) as f32 / h as f32;
    let (x0, x1) = card_span(w, h);
    let span = x0 as f32..=x1 as f32;
    let mut column: Vec<&Line> = lines
        .iter()
        .filter(|l| {
            band.contains(&l.y) && span.contains(&(l.x * w as f32)) && slot_of(layout, l.x, w, h) == k
        })
        .collect();
    column.sort_by(|a, b| a.y.total_cmp(&b.y));
    // The band's and the whole capture's reading of one title, merged when the whole filled a slot.
    let mut seen = std::collections::HashSet::new();
    column.retain(|l| seen.insert(l.text.as_str()));
    let head = format!("Card {} still unread after {} s", k + 1, UNREAD_SLOT_AFTER.as_secs());
    if column.is_empty() {
        return format!("{head}; nothing read there");
    }
    let shown: Vec<String> = column
        .iter()
        .take(UNREAD_TEXT_LINES)
        .map(|l| {
            let mut text: String = l.text.chars().take(UNREAD_TEXT_CHARS).collect();
            if l.text.chars().count() > UNREAD_TEXT_CHARS {
                text.push('…');
            }
            format!("\"{text}\" (y {:.3})", l.y)
        })
        .collect();
    let more = match column.len().saturating_sub(UNREAD_TEXT_LINES) {
        0 => String::new(),
        n => format!(", +{n} more"),
    };
    format!("{head}; read there: {}{more}", shown.join(", "))
}

/// The looks between two clicks on the cards: "4 looks before (1 read, 1 unread, 2 without cards)".
fn looks_before(l: Looks) -> String {
    let n = l.total();
    let s = if n == 1 { "" } else { "s" };
    format!("{n} look{s} before ({} read, {} unread, {} without cards)", l.read, l.unread, l.gone)
}
