//! OCR text lines to offered augments. Adapted from Hexsight's `Matcher`
//! (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md), whose bars and row rules were
//! tuned on real pick screens.

use crate::pack::DataPack;
use std::collections::HashMap;

/// One line of OCR text. Its center and height are fractions of the read image (0..1).
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub h: f32,
}

/// An offered augment and the place of its title line (fractions of the read image).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Card {
    pub id: i64,
    pub x: f32,
    pub y: f32,
    pub h: f32,
}

/// Lowercase, drop accents, keep letters and digits only.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        let c = match c {
            'î' | 'ï' | 'í' | 'ì' => 'i',
            'ü' | 'û' | 'ú' | 'ù' => 'u',
            'ö' | 'ô' | 'ó' | 'ò' => 'o',
            'ç' => 'c',
            'â' | 'á' | 'à' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            c => c,
        };
        if c.is_alphanumeric() {
            out.push(c);
        }
    }
    out
}

/// Before folding, `|` becomes `i` (folding would otherwise drop it). Folding then drops
/// punctuation, including `!`. Last, l/1/j -> i, m -> n, q -> c, 0 -> o, 5 -> s, which merges the
/// letters Windows OCR confuses on the game's title font. Both sides of a match go through this.
pub fn shape(s: &str) -> String {
    let s: String = s.chars().map(|c| if c == '|' { 'i' } else { c }).collect();
    fold(&s)
        .chars()
        .map(|c| match c {
            'l' | '1' | 'j' => 'i',
            'm' => 'n',
            'q' => 'c',
            '0' => 'o',
            '5' => 's',
            c => c,
        })
        .collect()
}

fn levenshtein(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Similarity 0..1 of two shaped strings: 1 minus the edit distance over the longer length.
pub fn similarity(a: &str, b: &str) -> f32 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    score(&a, &b).0
}

/// `similarity` of two shaped strings as characters, and how many matched: the longer length less
/// the edit distance.
fn score(a: &[char], b: &[char]) -> (f32, usize) {
    let n = a.len().max(b.len());
    if n == 0 {
        return (0.0, 0);
    }
    let d = levenshtein(a, b);
    (1.0 - d as f32 / n as f32, n - d)
}

/// The similarity a line in the free column of the title row needs to be the third card.
const THIRD_CARD_BAR: f32 = 0.6;

/// One card pitch as a fraction of the width of a 16:9 capture (368 of 1536 pixels at 1080p). The
/// column distances below are in pitches, so `find_in` with the real pitch works on 21:9 and 32:9
/// screens too.
pub const PITCH_16_9: f32 = 0.2393;
/// A wrapped title's second line sits within this many pitches of its first: 0.08 of a 16:9 capture.
const WRAP_PITCHES: f32 = 0.08 / PITCH_16_9;
/// Two names closer than this many pitches are one card column: 0.1 of a 16:9 capture.
const COLUMN_PITCHES: f32 = 0.1 / PITCH_16_9;
/// The third card sits at least this many pitches from each of the other two: 0.12 of a 16:9 capture.
const THIRD_CARD_PITCHES: f32 = 0.12 / PITCH_16_9;

/// A wrapped title read with some noise may score this much under its first line read alone and
/// still win, when it matches more characters: "Heavy Is The Crwn" over a clean "HEAVY", but not
/// "Stats on Stats! Tank" (the line under a title) over a clean "Stats on Stats!".
const JOIN_SLACK: f32 = 0.1;

/// A name read off one line, or two (a wrapped title): where it sits, how well it reads, and how
/// many of the name's characters matched.
#[derive(Clone, Copy, Debug)]
struct Hit {
    card: Card,
    score: f32,
    matched: usize,
}

impl Hit {
    /// This join wins over its first line read alone (`one`): it reads at least as well, or it
    /// matches more characters and reads within `JOIN_SLACK`.
    fn joins_over(&self, one: &Hit) -> bool {
        self.score >= one.score || (self.matched > one.matched && self.score >= one.score - JOIN_SLACK)
    }
}

/// A name a pack lists under more than one id, as the pack writes it. Its card reads as the first
/// id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    pub name: String,
    /// Ascending.
    pub ids: Vec<i64>,
    /// Every id grades as the first (`DataPack::same_grades`), as one augment listed twice does.
    /// With no pack to compare (`new`), `true`.
    pub same: bool,
}

pub struct Matcher {
    /// (shaped name, augment id).
    names: Vec<(String, i64)>,
    /// The names under more than one id, for the log.
    shared: Vec<Shared>,
}

impl Matcher {
    pub fn new<'a>(names: impl Iterator<Item = (i64, &'a str)>) -> Matcher {
        let mut v: Vec<(String, i64, &str)> =
            names.map(|(id, n)| (shape(n), id, n)).filter(|(n, ..)| n.chars().count() >= 3).collect();
        v.sort();
        v.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1); // the same id twice is one entry
        let shared = v
            .chunk_by(|a, b| a.0 == b.0)
            .filter(|group| group.len() > 1)
            .map(|group| Shared {
                name: group[0].2.to_string(),
                ids: group.iter().map(|g| g.1).collect(),
                same: true,
            })
            .collect();
        // One id per name: the lowest, when a pack lists one name twice.
        v.dedup_by(|a, b| a.0 == b.0);
        Matcher { names: v.into_iter().map(|(s, id, _)| (s, id)).collect(), shared }
    }

    pub fn from_pack(pack: &DataPack) -> Matcher {
        let mut m = Matcher::new(pack.augments.iter().map(|a| (a.id, a.name.as_str())));
        for s in &mut m.shared {
            s.same = s.ids[1..].iter().all(|&id| pack.same_grades(s.ids[0], id));
        }
        m
    }

    /// The names under more than one id, in shaped-name order.
    pub fn shared(&self) -> &[Shared] {
        &self.shared
    }

    fn best(&self, text: &str) -> Option<(i64, f32, usize)> {
        self.best_with(text, None, &[])
    }

    /// The best name for `text`, leaving out the ids in `skip`: its id, its score and how many of
    /// its characters matched. `floor` lowers the bar for names of 7 letters or more. Two names
    /// that score the same are no answer: the text can't tell them apart ("Pursuit of" is as much
    /// Pursuit of Haste as Pursuit of Power), and the first in the list would be a guess.
    fn best_with(&self, text: &str, floor: Option<f32>, skip: &[i64]) -> Option<(i64, f32, usize)> {
        let t: Vec<char> = shape(text).chars().collect();
        if t.len() < 3 {
            return None;
        }
        let max_gap = if floor.is_some() { 0.5 } else { 0.35 };
        let mut best: Option<(i64, f32, usize)> = None;
        let mut tied = false;
        for (name, id) in &self.names {
            // Titles are whole lines: skip far length differences early. That is only a shortcut;
            // the bar decides.
            let (ln, lt) = (name.chars().count() as f32, t.len() as f32);
            if (ln - lt).abs() / ln.max(lt) > max_gap || skip.contains(id) {
                continue;
            }
            let name: Vec<char> = name.chars().collect();
            let (s, matched) = score(&t, &name);
            // Short names must be near exact, even in the free column: a fragment of a longer title
            // ("Down") is often a near miss of one ("DOOM"). Long names allow more OCR noise.
            let need = match name.len() {
                0..7 => 0.9,
                7..15 => floor.unwrap_or(0.78),
                _ => floor.unwrap_or(0.72),
            };
            if s < need {
                continue;
            }
            match best {
                Some((_, b, _)) if s == b => tied = true,
                Some((_, b, _)) if s < b => {}
                _ => (best, tied) = (Some((*id, s, matched)), false),
            }
        }
        best.filter(|_| !tied)
    }

    /// With two cards found, the third title sits in the same row, in the free column. OCR often
    /// garbles a title of 7 letters or more, so a line there gets the lower `THIRD_CARD_BAR`. A
    /// line another title used up as its second line (`tail`) stands for that title, never for its
    /// own name: a join that lost its column to a found card (a title split on the row, or wrapped)
    /// still reads by its line on the row. (A wrapped title stands on the row by its last line
    /// already, `hits`.)
    fn third_card(&self, lines: &[Line], tail: &[Option<Hit>], two: &[Card], pitch: f32) -> Option<Card> {
        let (a, b) = (two[0], two[1]);
        lines
            .iter()
            .zip(tail)
            .map(|(l, joined)| (Card { id: 0, x: l.x, y: l.y, h: l.h }, l, joined))
            .filter(|(c, _, _)| {
                on_one_row(c, &a)
                    && on_one_row(c, &b)
                    && (c.x - a.x).abs() >= THIRD_CARD_PITCHES * pitch
                    && (c.x - b.x).abs() >= THIRD_CARD_PITCHES * pitch
            })
            .filter_map(|(c, l, joined)| match joined {
                Some(t) => {
                    (t.card.id != a.id && t.card.id != b.id).then_some((Card { id: t.card.id, ..c }, t.score))
                }
                None => self
                    .best_with(&l.text, Some(THIRD_CARD_BAR), &[a.id, b.id])
                    .map(|(id, s, _)| (Card { id, ..c }, s)),
            })
            .max_by(|x, y| x.1.total_cmp(&y.1))
            .map(|h| h.0)
    }

    /// `find_in` at a 16:9 screen's pitch, for the tests.
    #[cfg(test)]
    fn find(&self, lines: &[Line]) -> Vec<Card> {
        self.find_in(lines, PITCH_16_9)
    }

    /// Offered augments, left to right, at most 4 (the Maestro Headliner shows four), each with the
    /// place of its title line, in a capture whose card pitch is `pitch` of its width
    /// (`geometry::pitch`). Only names that share one row count, so a name in the chat never joins
    /// the cards.
    pub fn find_in(&self, lines: &[Line], pitch: f32) -> Vec<Card> {
        let (hits, tail) = self.hits(lines, pitch);
        let mut row: Vec<Card> = best_row(&hits, pitch).into_iter().take(4).map(|h| h.card).collect();
        if row.len() == 2
            && let Some(third) = self.third_card(lines, &tail, &row, pitch)
        {
            row.push(third);
            row.sort_by(|a, b| a.x.total_cmp(&b.x));
        }
        row
    }

    /// The best reading of each line, in reading order (`reading_order`), and the join each line
    /// used up as another title's second line made. OCR can split a title line in two on its row,
    /// and a long title can wrap to two lines on its card, so a line is also read joined with its
    /// next part: the line just right of it on its row, then the nearest line below it in its
    /// column, the first whose join wins. A join wins when it reads at least as well as the line
    /// alone (or matches more of the card while reading nearly as well, `Hit::joins_over`), and the
    /// line it takes reads alone as no augment (the common case, "Symphony of" / "War"), as another
    /// augment, or as the same one but worse. That line is then the title's tail and no card of its
    /// own: "Infinite" / "Recursion" is never Recursion, while "Ok" / "Boomerang" still joins. A
    /// title wrapped onto the line below stands on either line's row, as the same reading: pick
    /// screens read in games set a two-line title's last line level with the one-line titles, so
    /// its first line sits above the row. A speck of art read above a title adds nothing to it, so
    /// the title keeps its own reading and place.
    fn hits(&self, lines: &[Line], pitch: f32) -> (Vec<Hit>, Vec<Option<Hit>>) {
        let at =
            |l: &Line, id, x, score, matched| Hit { card: Card { id, x, y: l.y, h: l.h }, score, matched };
        let ones: Vec<Option<Hit>> =
            lines.iter().map(|l| self.best(&l.text).map(|(id, s, m)| at(l, id, l.x, s, m))).collect();
        // Read already, as a title or as another's tail; and each tail's join.
        let mut used = vec![false; lines.len()];
        let mut tail: Vec<Option<Hit>> = vec![None; lines.len()];
        let mut hits = Vec::new();
        for i in reading_order(lines) {
            if used[i] {
                continue;
            }
            used[i] = true;
            let l = &lines[i];
            let two = tail_of(lines, i, &used, pitch).into_iter().flatten().find_map(|j| {
                let n = &lines[j];
                let (id, s, m) = self.best(&format!("{} {}", l.text, n.text))?;
                let t = at(l, id, (l.x + n.x) / 2.0, s, m);
                (ones[j].is_none_or(|own| own.card.id != id || s > own.score)
                    && ones[i].is_none_or(|o| t.joins_over(&o)))
                .then_some((j, t))
            });
            match (ones[i], two) {
                (_, Some((j, t))) => {
                    (used[j], tail[j]) = (true, Some(t));
                    hits.push(t);
                    // A wrap: it stands on its last line's row too.
                    let n = &lines[j];
                    if n.y - l.y > l.h / 2.0 {
                        hits.push(Hit { card: Card { y: n.y, h: n.h, ..t.card }, ..t });
                    }
                }
                (Some(one), _) => hits.push(one),
                (None, _) => {}
            }
        }
        (hits, tail)
    }
}

/// Two title lines sit in one row when their centers differ by at most one title height.
fn on_one_row(a: &Card, b: &Card) -> bool {
    (a.y - b.y).abs() <= a.h.max(b.h)
}

/// The lines' indices top to bottom, a row at a time, and left to right within a row: the topmost
/// line left and the lines within half its height below it. Each round takes at least that line, so
/// a line with no place (NaN, sorted first or last by its sign) can't stall it.
fn reading_order(lines: &[Line]) -> Vec<usize> {
    let mut by_y: Vec<usize> = (0..lines.len()).collect();
    by_y.sort_by(|&a, &b| lines[a].y.total_cmp(&lines[b].y));
    let mut order = Vec::with_capacity(lines.len());
    let mut rest = by_y.as_slice();
    while let Some(&top) = rest.first() {
        let t = &lines[top];
        let n = 1 + rest[1..].iter().take_while(|&&j| lines[j].y - t.y <= t.h / 2.0).count();
        let mut row = rest[..n].to_vec();
        row.sort_by(|&a, &b| lines[a].x.total_cmp(&lines[b].x));
        order.extend(row);
        rest = &rest[n..];
    }
    order
}

/// Line `i`'s next part, among the lines not `used` yet, in the order to try them: the nearest line
/// just right of it on its row (within half its height), then the nearest line below its row in its
/// column, close enough to be its title's second line.
fn tail_of(lines: &[Line], i: usize, used: &[bool], pitch: f32) -> [Option<usize>; 2] {
    let l = &lines[i];
    let free = |j: &usize| !used[*j] && (lines[*j].x - l.x).abs() < WRAP_PITCHES * pitch;
    let right = (0..lines.len())
        .filter(free)
        .filter(|&j| (lines[j].y - l.y).abs() <= l.h / 2.0 && lines[j].x > l.x)
        .min_by(|&a, &b| lines[a].x.total_cmp(&lines[b].x));
    let below = (0..lines.len())
        .filter(free)
        .filter(|&j| lines[j].y - l.y > l.h / 2.0 && lines[j].y - l.y < l.h * 2.5)
        .min_by(|&a, &b| lines[a].y.total_cmp(&lines[b].y));
    [right, below]
}

/// One augment per card column among `hits`, left to right: the best reading of each id, then of
/// each column (on a tie, the first reading, and the left one).
fn columns(hits: &[Hit], pitch: f32) -> Vec<Hit> {
    let mut by_id: HashMap<i64, Hit> = HashMap::new();
    for h in hits {
        let e = by_id.entry(h.card.id).or_insert(*h);
        if h.score > e.score {
            *e = *h;
        }
    }
    let mut v: Vec<Hit> = by_id.into_values().collect();
    v.sort_by(|a, b| a.card.x.total_cmp(&b.card.x));
    let mut cols: Vec<Hit> = Vec::new();
    for h in v {
        match cols.last_mut() {
            Some(last) if (h.card.x - last.card.x).abs() < COLUMN_PITCHES * pitch => {
                if h.score > last.score {
                    *last = h;
                }
            }
            _ => cols.push(h),
        }
    }
    cols
}

/// The cards of the title row. For each hit, the hits on its row, one per column; the row with the
/// most columns wins, then the better scores. The row comes first, so a line off it (a tooltip's
/// title under the cards, a wrapped title's tail) never takes a card's column.
fn best_row(hits: &[Hit], pitch: f32) -> Vec<Hit> {
    let mut best: Vec<Hit> = Vec::new();
    let mut best_score = f32::MIN;
    for anchor in hits {
        let on_row: Vec<Hit> = hits.iter().filter(|h| on_one_row(&anchor.card, &h.card)).copied().collect();
        let row = columns(&on_row, pitch);
        let score: f32 = row.iter().map(|h| h.score).sum();
        if row.len() > best.len() || (row.len() == best.len() && score > best_score) {
            (best, best_score) = (row, score);
        }
    }
    best
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn line(text: &str, x: f32, y: f32) -> Line {
        Line { text: text.into(), x, y, h: 0.03 }
    }

    fn ids(found: Vec<Card>) -> Vec<i64> {
        found.into_iter().map(|c| c.id).collect()
    }

    fn names() -> Matcher {
        Matcher::new(
            [
                (1079, "Symphony of War"),
                (1058, "Mystic Punch"),
                (1343, "Sneakerhead"),
                (1001, "Titan's Resolve"),
                (1205, "ADAPt"),
            ]
            .into_iter(),
        )
    }

    /// Real Windows OCR lines from an English ARAM: Mayhem pick screen at 1080p, as recorded in
    /// Hexsight's tests.
    pub(crate) fn real_pick_screen() -> Vec<Line> {
        vec![
            line("Symphony of War", 0.19, 0.51),
            line("Damage Speed", 0.19, 0.56),
            line("Cain the Lethal Tempo and Conqueror", 0.19, 0.64),
            line("Keystone Runes.", 0.19, 0.67),
            line("Mystic Punch", 0.50, 0.51),
            line("Speed", 0.50, 0.56),
            line("On-Hit reduce the cooldown of your", 0.51, 0.64),
            line("basic abilities by 20% of their remaining", 0.50, 0.67),
            line("cooldown.", 0.50, 0.70),
            line("Sneakerhead", 0.81, 0.51),
            line("Speed", 0.81, 0.56),
            line("Immediate: Cain a random pair of upgraded", 0.81, 0.64),
            line("boots.", 0.81, 0.67),
            line("Requirement: Complete its quest to swap", 0.81, 0.74),
            line("for another.", 0.81, 0.76),
            line("Reward: Jarvan I's Boot", 0.81, 0.83),
        ]
    }

    #[test]
    fn reads_a_real_pick_screen() {
        assert_eq!(ids(names().find(&real_pick_screen())), vec![1079, 1058, 1343]);
    }

    /// The median time of one call to `f`, over 7 batches of `n` calls.
    pub(crate) fn per_call(n: u32, mut f: impl FnMut()) -> std::time::Duration {
        let mut batches: Vec<std::time::Duration> = (0..7)
            .map(|_| {
                let t = std::time::Instant::now();
                (0..n).for_each(|_| f());
                t.elapsed() / n
            })
            .collect();
        batches.sort();
        batches[3]
    }

    /// Timing, not a check: `find_in` with the built-in names on recorded lines. Run in release,
    /// one test at a time:
    /// `cargo test -p augur-core --release -- --ignored --nocapture --test-threads=1 timing_`.
    #[test]
    #[ignore]
    fn timing_find_in_on_recorded_lines() {
        let pack = crate::pack::DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let m = Matcher::from_pack(&pack);
        let screen = real_pick_screen();
        // The left title wrapped in two, and the description lines alone (a full read, no cards).
        let mut wrapped = screen.clone();
        wrapped[0] = line("Symphony of", 0.19, 0.51);
        wrapped.insert(1, line("War", 0.188, 0.535));
        let text: Vec<Line> = screen.iter().filter(|l| l.y > 0.6).cloned().collect();
        // Four cards, the second title on two lines ending on the row, with the description lines.
        let mut four = vec![
            line("Upgrade Infinity Edge", 0.141, 0.51),
            line("Take'em Down Down", 0.38, 0.475),
            line("Down", 0.38, 0.51),
            line("Critical Rhythm", 0.62, 0.51),
            line("Pursuit of Haste", 0.859, 0.51),
        ];
        four.extend(text.iter().cloned());
        for (name, lines) in [
            ("pick screen", &screen),
            ("wrapped title", &wrapped),
            ("text only", &text),
            ("four cards", &four),
        ] {
            let t = per_call(200, || {
                std::hint::black_box(m.find_in(std::hint::black_box(lines), PITCH_16_9));
            });
            eprintln!("find_in, {name} ({} lines): {:.1} us", lines.len(), t.as_secs_f64() * 1e6);
        }
    }

    #[test]
    fn shapes_the_letters_ocr_confuses() {
        assert_eq!(shape("BEES!!!"), "bees");
        assert_eq!(shape("|ethal"), shape("Lethal"));
        assert_eq!(shape("Apex lnventor"), shape("Apex Inventor"));
        assert_eq!(shape("Critica1 Hea1ing"), shape("Critical Healing"));
        assert_eq!(fold("Café Crème!"), "cafecreme");
    }

    #[test]
    fn every_merged_letter_pair_reads_the_same() {
        // l/1/j -> i, m -> n, q -> c, 0 -> o, 5 -> s, on both sides of a match.
        for (ocr, name) in [
            ("jinx", "Iinx"),
            ("Mystic Punch", "Nystic Punch"),
            ("Qu1ck", "Cuick"),
            ("B0ard", "Board"),
            ("5hield", "Shield"),
            ("Ti|t", "Tilt"),
        ] {
            assert_eq!(shape(ocr), shape(name), "{ocr} vs {name}");
        }
        assert_eq!(fold("îïíì üûúù öôóò ç âáàä éèêë"), "iiiiuuuuooooc".to_string() + "aaaaeeee");
        assert_ne!(shape("Rush"), shape("Push"), "letters outside the pairs stay apart");
    }

    #[test]
    fn on_a_32_by_9_screen_the_third_card_is_one_narrow_pitch_away() {
        // A 32:9 capture is twice as wide, so one pitch is 0.12 of it, not 0.24. "Typhoon" read as
        // "Tyhon" needs the third-card path, and sits 0.115 from its neighbour.
        let m = Matcher::new([(1, "Mystic Punch"), (2, "Sneakerhead"), (3, "Typhoon")].into_iter());
        let lines = vec![
            line("Mystic Punch", 0.385, 0.44),
            line("Sneakerhead", 0.50, 0.44),
            line("Tyhon", 0.615, 0.44),
        ];
        assert_eq!(ids(m.find(&lines)), vec![1, 2], "a 16:9 pitch thinks it's too close");
        assert_eq!(ids(m.find_in(&lines, 0.1197)), vec![1, 2, 3]);
    }

    #[test]
    fn matches_noisy_ocr_and_orders_by_x() {
        let m = Matcher::new(
            [(1, "Titan's Resolve"), (3, "Goliath"), (4, "Apex Inventor"), (6, "Mystic Punch")].into_iter(),
        );
        let lines = vec![
            line("Gain 10 Ability Haste and deal more damage", 0.5, 0.6),
            line("Mystic Punch", 0.5, 0.3),
            line("Titans Resolue", 0.2, 0.3),
            line("Apex lnventor", 0.8, 0.3),
            line("Goliath grows", 0.2, 0.7),
        ];
        let found = m.find(&lines);
        assert_eq!(found.iter().map(|c| c.id).collect::<Vec<_>>(), vec![1, 6, 4]);
        for (c, x) in found.iter().zip([0.2, 0.5, 0.8]) {
            assert!((c.x - x).abs() < 0.001, "x {} for augment {}", c.x, c.id);
        }
    }

    #[test]
    fn the_third_card_gets_a_lower_bar_in_its_place() {
        let m = Matcher::new(
            [(1, "Mystic Punch"), (2, "Sneakerhead"), (3, "Typhoon"), (4, "Firebrand")].into_iter(),
        );
        // "Typhoon" garbled to "Tyhon" (similarity 0.71, under the usual 0.78 bar for 7 letters)
        // still wins its free column.
        let mut lines = vec![
            line("Mystic Punch", 0.26, 0.44),
            line("Sneakerhead", 0.50, 0.44),
            line("Tyhon", 0.74, 0.44),
        ];
        assert_eq!(ids(m.find(&lines)), vec![1, 2, 3]);
        // The same text in another row is no title.
        lines[2].y = 0.60;
        assert_eq!(ids(m.find(&lines)), vec![1, 2]);
        // In the row but in a found card's column: not the third card.
        lines[2] = line("Tyhon", 0.30, 0.44);
        assert_eq!(ids(m.find(&lines)), vec![1, 2]);
    }

    #[test]
    fn a_short_name_keeps_its_bar_in_the_free_column() {
        // Smolder's screen (2026-12-08): a lone "Down" from Take'em Down Down Down is DOOM at 0.75,
        // under a four-letter name's 0.9.
        let m = Matcher::new(
            [
                (1, "Mystic Punch"),
                (2, "Sneakerhead"),
                (3, "Symphony of War"),
                (12, "Take'em Down Down Down"),
                (13, "DOOM"),
            ]
            .into_iter(),
        );
        let right =
            vec![line("Mystic Punch", 0.26, 0.44), line("Sneakerhead", 0.50, 0.44), line("Down", 0.74, 0.44)];
        assert_eq!(ids(m.find(&right)), vec![1, 2]);
        let left = vec![
            line("Down", 0.26, 0.44),
            line("Sneakerhead", 0.50, 0.44),
            line("Symphony of War", 0.74, 0.44),
        ];
        assert_eq!(ids(m.find(&left)), vec![2, 3]);
        // The whole title still reads.
        let whole = vec![
            line("Mystic Punch", 0.26, 0.44),
            line("Sneakerhead", 0.50, 0.44),
            line("Take'em Down Down Down", 0.74, 0.44),
        ];
        assert_eq!(ids(m.find(&whole)), vec![1, 2, 12]);
    }

    #[test]
    fn description_lines_do_not_match() {
        let lines = vec![
            line("Gain stacks when taking or dealing damage.", 0.5, 0.6),
            line("For every 10 stacks, gain Adaptive Force,", 0.5, 0.64),
            line("Armor, Magic Resist, Size and Tenacity.", 0.5, 0.68),
        ];
        assert!(names().find(&lines).is_empty());
    }

    #[test]
    fn joins_wrapped_titles_and_keeps_the_first_lines_row() {
        let m = Matcher::new([(9, "Upgrade Sword of Blossoming Dawn"), (1058, "Mystic Punch")].into_iter());
        let lines = vec![
            line("Upgrade Sword of", 0.2, 0.50),
            line("Blossoming Dawn", 0.2, 0.53),
            line("Mystic Punch", 0.6, 0.51),
        ];
        assert_eq!(ids(m.find(&lines)), vec![9, 1058]);
    }

    #[test]
    fn names_on_different_rows_are_no_pick_screen() {
        let lines = vec![
            line("Symphony of War", 0.10, 0.20),
            line("Mystic Punch", 0.45, 0.35),
            line("Sneakerhead", 0.80, 0.50),
        ];
        assert!(names().find(&lines).len() < 2);
    }

    #[test]
    fn a_stray_name_in_the_chat_does_not_join_the_cards() {
        let lines = vec![
            line("Titans Resolve", 0.04, 0.90),
            line("Symphony of War", 0.19, 0.51),
            line("Mystic Punch", 0.50, 0.51),
            line("Sneakerhead", 0.81, 0.52),
        ];
        assert_eq!(ids(names().find(&lines)), vec![1079, 1058, 1343]);
    }

    #[test]
    fn the_row_tolerance_is_one_title_height() {
        let at = |dy: f32| vec![line("Symphony of War", 0.2, 0.50), line("Mystic Punch", 0.6, 0.50 + dy)];
        assert_eq!(names().find(&at(0.029)).len(), 2);
        assert_eq!(names().find(&at(-0.029)).len(), 2);
        assert!(names().find(&at(0.035)).len() < 2);
    }

    #[test]
    fn builds_from_the_pack() {
        let m = Matcher::from_pack(&crate::pack::sample_pack());
        let lines = vec![
            line("Magic Missile", 0.2, 0.5),
            line("Blade Waltz", 0.5, 0.5),
            line("Upgrade lmmolate", 0.8, 0.5),
        ];
        assert_eq!(ids(m.find(&lines)), vec![1001, 1002, 1003]);
    }

    /// Names whose last words are another augment's name, as in the built-in pack, and two pairs
    /// that differ in their last word or one letter.
    fn wraps() -> Matcher {
        Matcher::new(
            [
                (1, "Mystic Punch"),
                (2, "Sneakerhead"),
                (3, "Infinite Recursion"),
                (4, "Recursion"),
                (5, "Pursuit of Power"),
                (6, "POWER"),
                (7, "Stats on Stats on Stats!"),
                (8, "Stats!"),
                (9, "Stats on Stats!"),
                (10, "Heavy Is The Crown"),
                (11, "HEAVY"),
                (14, "Pursuit of Haste"),
                (15, "Scoped Weapons"),
                (16, "Scopier Weapons"),
                (17, "Ok Boomerang"),
                (18, "Upgrade Sword of Blossoming Dawn"),
            ]
            .into_iter(),
        )
    }

    /// Mystic Punch and Sneakerhead read cleanly in the left and middle columns, then `right`.
    fn with_right(right: Vec<Line>) -> Vec<Line> {
        let mut lines = vec![line("Mystic Punch", 0.26, 0.44), line("Sneakerhead", 0.50, 0.44)];
        lines.extend(right);
        lines
    }

    #[test]
    fn names_and_lines_under_three_letters_are_left_out_in_any_script() {
        // "ΩΩ" is two letters in four bytes.
        let m = Matcher::new([(1, "Mystic Punch"), (2, "Sneakerhead"), (3, "ΩΩ")].into_iter());
        assert_eq!(ids(m.find(&with_right(vec![line("ΩΩ", 0.74, 0.44)]))), vec![1, 2]);
        // Each guard on its own: such a name is left out, and so is such a line.
        assert!(Matcher::new([(3, "ΩΩ")].into_iter()).names.is_empty());
        let two_letters = Matcher { names: vec![("ωω".into(), 3)], shared: Vec::new() };
        assert_eq!(two_letters.best("ΩΩ"), None);
    }

    #[test]
    fn a_wrapped_title_read_with_noise_beats_its_first_word_alone() {
        // "Heavy" alone is HEAVY at 1.0. Joined, "Heavy Is The Crwn" is Heavy Is The Crown at 0.93,
        // matching 14 characters, not 5.
        let lines = with_right(vec![line("Heavy", 0.74, 0.44), line("Is The Crwn", 0.742, 0.465)]);
        assert_eq!(ids(wraps().find(&lines)), vec![1, 2, 10]);
    }

    #[test]
    fn a_join_that_reads_at_least_as_well_wins_whatever_it_matches() {
        // The join rule on readings made by hand (score, characters matched), against its first
        // line read alone at 0.85 with 12 matched.
        let hit = |score, matched| Hit { card: Card { id: 1, x: 0.5, y: 0.5, h: 0.03 }, score, matched };
        let one = hit(0.85, 12);
        assert!(hit(0.9, 10).joins_over(&one), "reads better, matches fewer");
        assert!(hit(0.85, 12).joins_over(&one), "reads and matches the same");
        assert!(hit(0.8, 13).joins_over(&one), "matches more, reads within the slack");
        assert!(!hit(0.7, 13).joins_over(&one), "matches more, reads worse than the slack");
        assert!(!hit(0.8, 12).joins_over(&one), "reads worse, matches no more");
    }

    #[test]
    fn a_title_keeps_its_own_reading_over_a_join_with_the_line_under_it() {
        // The line under a title can join it into a longer name that matches more characters but
        // reads far worse: "Stats on Stats! Tank" is Stats on Stats on Stats! at 0.74.
        for (title, under, id) in [("Stats on Stats!", "Tank", 9), ("Stats!", "Gain stats", 8)] {
            let lines = with_right(vec![line(title, 0.74, 0.44), line(under, 0.74, 0.49)]);
            assert_eq!(ids(wraps().find(&lines)), vec![1, 2, id], "{title} / {under}");
        }
    }

    #[test]
    fn a_line_that_reads_as_two_names_equally_names_neither() {
        // "Pursuit of", its last word unread, is 0.64 from Pursuit of Haste and Pursuit of Power
        // alike; "Scopied Weapons" is one letter from Scoped and Scopier Weapons. Neither goes to
        // the first name alphabetically: the card stays unread.
        for third in ["Pursuit of", "Scopied Weapons"] {
            let lines = with_right(vec![line(third, 0.74, 0.44)]);
            assert_eq!(ids(wraps().find(&lines)), vec![1, 2], "{third}");
        }
    }

    #[test]
    fn a_name_that_reads_better_than_a_tie_before_it_is_the_answer() {
        // "Barstown" is one letter from Barstowa and from Barstowb (0.875 each, a tie), and is
        // Barstown itself (1.0), listed after them: the better name answers, the tie is gone.
        let m = Matcher::new([(1, "Barstowa"), (2, "Barstowb"), (3, "Barstown")].into_iter());
        assert_eq!(m.best("Barstown"), Some((3, 1.0, 8)));
    }

    #[test]
    fn names_under_more_than_one_id_are_noted_and_still_read_as_the_lowest() {
        // Names that shape alike are one name; the same id listed twice is one entry, not shared.
        let m = Matcher::new(
            [(7, "Bees!"), (3, "BEES"), (1, "Mystic Punch"), (1, "Mystic Punch"), (2, "Sneakerhead")]
                .into_iter(),
        );
        assert_eq!(m.shared(), &[Shared { name: "BEES".into(), ids: vec![3, 7], same: true }]);
        assert_eq!(ids(m.find(&with_right(vec![line("Bees", 0.74, 0.44)]))), vec![1, 2, 3]);
        assert!(Matcher::new([(1, "Mystic Punch"), (2, "Sneakerhead")].into_iter()).shared().is_empty());
    }

    #[test]
    fn a_pack_s_shared_name_is_noted_with_whether_its_ids_grade_alike() {
        let mut p = crate::pack::sample_pack();
        p.augments[3].name = p.augments[2].name.clone(); // Shield Bash named Upgrade Immolate
        let m = Matcher::from_pack(&p);
        assert_eq!(
            m.shared(),
            &[Shared { name: "Upgrade Immolate".into(), ids: vec![1003, 1004], same: false }]
        );
        assert_eq!(m.best("Upgrade Immolate").map(|b| b.0), Some(1003), "still read as the lowest");
        p.tiers.insert(1, "SB??".into());
        p.tiers.insert(62, "DACC".into());
        p.rates.insert(62, vec![4610, 5260, 5130, 5130]);
        assert!(Matcher::from_pack(&p).shared()[0].same);
    }

    #[test]
    fn two_ids_under_one_name_read_as_the_lower() {
        // A refreshed pack can list one name under two ids. They are one name, not a tie.
        let m = Matcher::new(
            [(1, "Mystic Punch"), (2, "Sneakerhead"), (21, "Typhoon"), (20, "Typhoon")].into_iter(),
        );
        assert_eq!(ids(m.find(&with_right(vec![line("Typhoon", 0.74, 0.44)]))), vec![1, 2, 20]);
        assert_eq!(
            ids(m.find(&with_right(vec![line("Tyhon", 0.74, 0.44)]))),
            vec![1, 2, 20],
            "the third card"
        );
    }

    #[test]
    fn a_wrapped_titles_last_line_never_takes_its_column() {
        // Each tail is an augment's name of its own, read a little left of its head, one line
        // under it. Read alone, the tail would take the column: Recursion, Recursion, POWER,
        // Stats!.
        for (head, tail, id) in [
            ("Infinite", "Recursion", 3),
            ("Infinte", "Recursion", 3), // a letter dropped from the head
            ("Pursuit of", "Power", 5),
            ("Stats on Stats on", "Stats!", 7),
        ] {
            let lines = with_right(vec![line(head, 0.74, 0.44), line(tail, 0.738, 0.465)]);
            assert_eq!(ids(wraps().find(&lines)), vec![1, 2, id], "{head} / {tail}");
        }
    }

    #[test]
    fn a_wrapped_titles_tail_below_the_row_does_not_drop_its_card() {
        // The tail sits 0.035 under its head: off the title row (one title height is 0.03), still
        // the title's second line. Read alone, the tail would fall off the row, and the head alone
        // would read as Stats on Stats!.
        let lines = with_right(vec![line("Stats on Stats on", 0.74, 0.44), line("Stats!", 0.738, 0.475)]);
        assert_eq!(ids(wraps().find(&lines)), vec![1, 2, 7]);
    }

    #[test]
    fn a_wrapped_title_joins_the_line_below_it_wherever_ocr_lists_that_line() {
        // A line of the left card between the head and its tail.
        let between = vec![
            line("Mystic Punch", 0.26, 0.44),
            line("Sneakerhead", 0.50, 0.44),
            line("Infinite", 0.74, 0.44),
            line("Speed", 0.26, 0.49),
            line("Recursion", 0.738, 0.465),
        ];
        assert_eq!(ids(wraps().find(&between)), vec![1, 2, 3]);
        // The tail listed before its head.
        let tail_first = vec![
            line("Mystic Punch", 0.26, 0.44),
            line("Sneakerhead", 0.50, 0.44),
            line("Recursion", 0.738, 0.465),
            line("Infinite", 0.74, 0.44),
        ];
        assert_eq!(ids(wraps().find(&tail_first)), vec![1, 2, 3]);
    }

    #[test]
    fn a_title_ocr_split_in_two_on_its_row_still_joins() {
        // OCR can read one title line as two parts side by side. The left part joins its right
        // part, whichever OCR lists first and though one sits a little higher. Read alone, the
        // right part would take the card: Stats!, Recursion, POWER.
        for (left, right, id) in
            [("Stats on Stats on", "Stats!", 7), ("Infinite", "Recursion", 3), ("Pursuit of", "Power", 5)]
        {
            for dy in [0.0, -0.002, 0.002] {
                let (l, r) = (line(left, 0.715, 0.44), line(right, 0.785, 0.44 + dy));
                for parts in [vec![l.clone(), r.clone()], vec![r, l]] {
                    let first = parts[0].text.clone();
                    let lines = with_right(parts);
                    assert_eq!(ids(wraps().find(&lines)), vec![1, 2, id], "{first} first, {dy}");
                }
            }
        }
    }

    #[test]
    fn a_wrapped_title_that_reads_better_than_its_tail_alone_still_joins() {
        // Wrapped after a short first word, the tail alone reads as the whole name ("Boomerang" is
        // Ok Boomerang at 0.82), but the join reads it better. The tail sits 0.035 under its head,
        // off the row: read alone there, it would lose the card.
        for (head, tail, id) in [("Ok", "Boomerang", 17), ("Upgrade", "Sword of Blossoming Dawn", 18)] {
            let lines = with_right(vec![line(head, 0.74, 0.44), line(tail, 0.738, 0.475)]);
            assert_eq!(ids(wraps().find(&lines)), vec![1, 2, id], "{head} / {tail}");
        }
    }

    #[test]
    fn a_wrapped_title_that_starts_above_the_row_reads_as_its_title_not_its_tail() {
        // A two-line title whose first line sits above the one-line titles: the join stands on the
        // row by its last line, and that line is never a card of its own name (Recursion).
        for (head, tail, id) in [("Infinite", "Recursion", 3), ("Ok", "Boomerang", 17)] {
            let lines = with_right(vec![line(head, 0.74, 0.405), line(tail, 0.738, 0.44)]);
            assert_eq!(ids(wraps().find(&lines)), vec![1, 2, id], "{head} / {tail}");
        }
    }

    #[test]
    fn a_tail_whose_join_names_a_card_found_already_is_no_third_card() {
        // Two lines in the free column join into a found card's name, read worse than that card
        // itself: "Mystic" / "Pnch" reads Mystic Punch, "Sneaker" / "hed" Sneakerhead, each at
        // 0.91. The tail stands for that join, a card found already, so it is no third card, and
        // no card is read twice.
        for (head, tail) in [("Mystic", "Pnch"), ("Sneaker", "hed")] {
            let lines = with_right(vec![line(head, 0.74, 0.44), line(tail, 0.742, 0.465)]);
            assert_eq!(ids(wraps().find(&lines)), vec![1, 2], "{head} / {tail}");
        }
    }

    #[test]
    fn a_stray_line_beside_a_wrapped_titles_first_line_does_not_stop_its_join() {
        // A speck read just right of a wrapped title's first line, on its row: the join with it
        // reads nothing ("Infinite e"), or reads a name worse than the first line alone ("Stats on
        // Stats on e" is Stats on Stats! at 0.80, the line alone 0.86), so the line below is tried
        // next.
        for (head, tail, id) in [("Infinite", "Recursion", 3), ("Stats on Stats on", "Stats!", 7)] {
            let lines =
                with_right(vec![line(head, 0.74, 0.44), line("e", 0.79, 0.44), line(tail, 0.742, 0.465)]);
            assert_eq!(ids(wraps().find(&lines)), vec![1, 2, id], "{head} / {tail}");
        }
    }

    #[test]
    fn a_tooltip_title_under_the_row_does_not_take_a_cards_column() {
        // The middle title read with noise (0.82). A hover tooltip shows the same name cleanly,
        // under the row and in the right card's column. With the columns chosen before the row,
        // it would win the name, then the right column, and the row would fall apart.
        let lines = vec![
            line("Mystic Punch", 0.26, 0.44),
            line("Sneakerhaed", 0.50, 0.44),
            line("Pursuit of Power", 0.74, 0.44),
            line("Sneakerhead", 0.70, 0.56),
        ];
        assert_eq!(ids(wraps().find(&lines)), vec![1, 2, 5]);
    }

    #[test]
    fn a_short_line_above_a_title_does_not_take_its_place() {
        // A speck of card art read 0.04 above the left title. Joined with it, it still reads as
        // Mystic Punch, but worse: the title keeps its own reading, on the row.
        let lines =
            vec![line("e", 0.27, 0.40), line("Mystic Punch", 0.26, 0.44), line("Sneakerhead", 0.50, 0.44)];
        let found = wraps().find(&lines);
        assert_eq!(found.iter().map(|c| (c.id, c.y)).collect::<Vec<_>>(), [(1, 0.44), (2, 0.44)]);
    }

    #[test]
    fn a_line_with_no_place_or_no_lines_neither_hangs_nor_panics() {
        assert!(wraps().find(&[]).is_empty());
        // A line with no place (NaN, of either sign) still lets the cards around it read. (The
        // reader drops a line with no x before the matcher sees it.)
        for nan in [f32::NAN, -f32::NAN] {
            for odd in [line("Recursion", nan, 0.44), line("Recursion", 0.738, nan)] {
                let found = ids(wraps().find(&with_right(vec![line("Infinite", 0.74, 0.44), odd.clone()])));
                assert!(found.contains(&1) && found.contains(&2), "{odd:?}: {found:?}");
            }
        }
    }

    /// The names of a four-card offer from a game (2026-12-22), with DOOM and another long title.
    fn offer() -> Matcher {
        Matcher::new(
            [
                (12, "Take'em Down Down Down"),
                (13, "DOOM"),
                (14, "Pursuit of Haste"),
                (19, "Upgrade Infinity Edge"),
                (20, "Critical Rhythm"),
                (21, "Empowered By The Faithful"),
            ]
            .into_iter(),
        )
    }

    /// A four-card screen's other three cards, read cleanly in slots 1, 3 and 4 (places in a 16:9
    /// capture), then what OCR read in slot 2.
    fn four_with_second(second: Vec<Line>) -> Vec<Line> {
        let mut lines = vec![
            line("Upgrade Infinity Edge", 0.141, 0.44),
            line("Critical Rhythm", 0.620, 0.44),
            line("Pursuit of Haste", 0.859, 0.44),
        ];
        lines.extend(second);
        lines
    }

    #[test]
    fn a_title_wrapped_onto_the_row_reads_beside_three_cards() {
        // A two-line title ends level with the one-line titles. Placed at its first line, the join
        // sat above the row: on three cards the free column's tail rule read it, on four (three read
        // beside it) nothing did. The first line may sit anywhere a second line is looked for.
        for (head, tail) in [("Take'em Down Down", "Down"), ("Take'em Down", "Down Down")] {
            for above in [0.035, 0.04, 0.05, 0.07] {
                let lines = four_with_second(vec![line(head, 0.38, 0.44 - above), line(tail, 0.38, 0.44)]);
                let found = offer().find(&lines);
                let at: Vec<(i64, f32)> = found.iter().map(|c| (c.id, c.y)).collect();
                assert_eq!(at, [(19, 0.44), (12, 0.44), (20, 0.44), (14, 0.44)], "{head} / {tail}, {above}");
            }
        }
    }

    #[test]
    fn on_four_cards_a_title_wrapped_onto_the_row_is_never_its_last_lines_name() {
        // The last line read alone is an augment of its own (Boomerang is Ok Boomerang at 0.82,
        // Recursion is Recursion). Beside three read cards no free-column rule hides a wrong
        // reading: the card is the whole title.
        for (head, tail, id) in [("Ok", "Boomerang", 17), ("Infinite", "Recursion", 3)] {
            let lines = vec![
                line("Mystic Punch", 0.141, 0.44),
                line("Sneakerhead", 0.620, 0.44),
                line("Pursuit of Haste", 0.859, 0.44),
                line(head, 0.38, 0.405),
                line(tail, 0.38, 0.44),
            ];
            assert_eq!(ids(wraps().find(&lines)), vec![1, id, 2, 14], "{head} / {tail}");
        }
    }

    #[test]
    fn two_titles_wrapped_onto_the_row_leave_the_one_line_title_on_it() {
        // Wrapped the same way on three cards, the two first lines made a row of their own and the
        // one-line title fell off it.
        let lines = vec![
            line("Take'em Down Down", 0.26, 0.405),
            line("Down", 0.26, 0.44),
            line("Empowered By The", 0.50, 0.405),
            line("Faithful", 0.50, 0.44),
            line("Pursuit of Haste", 0.74, 0.44),
        ];
        assert_eq!(ids(offer().find(&lines)), vec![12, 21, 14]);
    }

    #[test]
    fn on_four_cards_part_of_a_long_title_is_still_no_card() {
        // No bar moved: a lone "Down" or "Down Down" in slot 2 is neither DOOM nor Take'em Down
        // Down Down.
        for second in ["Down", "Down Down"] {
            let lines = four_with_second(vec![line(second, 0.38, 0.44)]);
            assert_eq!(ids(offer().find(&lines)), vec![19, 20, 14], "{second}");
        }
    }

    #[test]
    fn a_title_wrapped_from_the_row_keeps_its_first_lines_place() {
        // Wrapped the other ways: the first line on the row and the last under it, or the two
        // around the row. The card stays at its first line.
        for (head_y, tail_y) in [(0.44, 0.475), (0.4275, 0.4525)] {
            let lines =
                four_with_second(vec![line("Take'em Down Down", 0.38, head_y), line("Down", 0.38, tail_y)]);
            let found = offer().find(&lines);
            assert_eq!(found.iter().map(|c| c.id).collect::<Vec<_>>(), vec![19, 12, 20, 14]);
            assert_eq!(found[1].y, head_y, "{head_y} / {tail_y}");
        }
    }

    #[test]
    fn a_split_title_whose_middle_falls_in_a_found_column_reads_by_its_right_part() {
        // OCR split the free card's title on the row, its left part close to the middle card: the
        // join's middle merges into that card's column, so the row keeps two, and the right part,
        // a tail of that join, stands for the title as the third card. Read alone it would be
        // Recursion.
        let lines = vec![
            line("Mystic Punch", 0.26, 0.44),
            line("Sneakerhead", 0.50, 0.44),
            line("Infinite", 0.555, 0.44),
            line("Recursion", 0.625, 0.44),
        ];
        assert_eq!(ids(wraps().find(&lines)), vec![1, 2, 3]);
    }

    /// Names that shape to fewer than three letters, or to another id's shape.
    fn shape_clashes<'a>(names: impl Iterator<Item = (i64, &'a str)>) -> Vec<String> {
        let mut seen: HashMap<String, (i64, &str)> = HashMap::new();
        let mut out = Vec::new();
        for (id, name) in names {
            let s = shape(name);
            if s.chars().count() < 3 {
                out.push(format!("{name} ({id}) shapes to {s:?}: too short to read"));
            }
            if let Some((other, was)) = seen.insert(s.clone(), (id, name))
                && other != id
            {
                out.push(format!("{was} ({other}) and {name} ({id}) both shape to {s:?}"));
            }
        }
        out
    }

    #[test]
    fn the_built_in_names_shape_to_distinct_readable_strings() {
        // The matcher can't tell apart two names that shape alike, and leaves out one under three.
        let pack = crate::pack::DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let clashes = shape_clashes(pack.augments.iter().map(|a| (a.id, a.name.as_str())));
        assert!(clashes.is_empty(), "{clashes:#?}");
        // The check finds both kinds: Mystic and Nystic Punch shape alike (m reads as n), and "Ox"
        // is short.
        let bad = shape_clashes([(1, "Mystic Punch"), (2, "Nystic Punch"), (3, "Ox")].into_iter());
        assert_eq!(bad.len(), 2, "{bad:#?}");
    }
}
