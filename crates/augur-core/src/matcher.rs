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
    let n = a.len().max(b.len());
    if n == 0 {
        return 0.0;
    }
    1.0 - levenshtein(&a, &b) as f32 / n as f32
}

/// The similarity a line in the free column of the title row needs to be the third card.
const THIRD_CARD_BAR: f32 = 0.6;

/// One card pitch as a fraction of the width of a 16:9 capture (368 of 1536 pixels at 1080p), the
/// one `find` assumes. Column distances below are in pitches, so `find_in` with the real pitch
/// works on 21:9 and 32:9 screens too.
pub const PITCH_16_9: f32 = 0.2393;
/// A wrapped title's second line sits within this many pitches of its first: 0.08 of a 16:9 capture.
const WRAP_PITCHES: f32 = 0.08 / PITCH_16_9;
/// Two names closer than this many pitches are one card column: 0.1 of a 16:9 capture.
const COLUMN_PITCHES: f32 = 0.1 / PITCH_16_9;
/// The third card sits at least this many pitches from each of the other two: 0.12 of a 16:9 capture.
const THIRD_CARD_PITCHES: f32 = 0.12 / PITCH_16_9;

pub struct Matcher {
    /// (shaped name, augment id).
    names: Vec<(String, i64)>,
}

impl Matcher {
    pub fn new<'a>(names: impl Iterator<Item = (i64, &'a str)>) -> Matcher {
        let mut v: Vec<(String, i64)> =
            names.map(|(id, n)| (shape(n), id)).filter(|(n, _)| n.len() >= 3).collect();
        v.sort();
        v.dedup();
        Matcher { names: v }
    }

    pub fn from_pack(pack: &DataPack) -> Matcher {
        Matcher::new(pack.augments.iter().map(|a| (a.id, a.name.as_str())))
    }

    fn best(&self, text: &str) -> Option<(i64, f32)> {
        self.best_with(text, None, &[])
    }

    /// The best name for `text`, leaving out the ids in `skip`. `floor` lowers the bar for names
    /// of 7 letters or more.
    fn best_with(&self, text: &str, floor: Option<f32>, skip: &[i64]) -> Option<(i64, f32)> {
        let t = shape(text);
        if t.len() < 3 {
            return None;
        }
        let max_gap = if floor.is_some() { 0.5 } else { 0.35 };
        let mut best: Option<(i64, f32)> = None;
        for (name, id) in &self.names {
            // Titles are whole lines: skip far length differences early.
            let (ln, lt) = (name.chars().count() as f32, t.chars().count() as f32);
            if (ln - lt).abs() / ln.max(lt) > max_gap || skip.contains(id) {
                continue;
            }
            let s = similarity(&t, name);
            // Short names must be near exact, even in the free column: a fragment of a longer title
            // ("Down") is often a near miss of one ("DOOM"). Long names allow more OCR noise.
            let need = match ln as usize {
                0..7 => 0.9,
                7..15 => floor.unwrap_or(0.78),
                _ => floor.unwrap_or(0.72),
            };
            if s >= need && best.is_none_or(|b| s > b.1) {
                best = Some((*id, s));
            }
        }
        best
    }

    /// With two cards found, the third title sits in the same row, in the free column. OCR often
    /// garbles a title of 7 letters or more, so a line there gets the lower `THIRD_CARD_BAR`.
    fn third_card(&self, lines: &[Line], two: &[Card], pitch: f32) -> Option<Card> {
        let (a, b) = (two[0], two[1]);
        lines
            .iter()
            .map(|l| (Card { id: 0, x: l.x, y: l.y, h: l.h }, l))
            .filter(|(c, _)| {
                on_one_row(c, &a)
                    && on_one_row(c, &b)
                    && (c.x - a.x).abs() >= THIRD_CARD_PITCHES * pitch
                    && (c.x - b.x).abs() >= THIRD_CARD_PITCHES * pitch
            })
            .filter_map(|(c, l)| {
                self.best_with(&l.text, Some(THIRD_CARD_BAR), &[a.id, b.id])
                    .map(|(id, s)| (Card { id, ..c }, s))
            })
            .max_by(|x, y| x.1.total_cmp(&y.1))
            .map(|h| h.0)
    }

    /// Offered augments, left to right, at most 4 (the Maestro Headliner shows four), each with the
    /// place of its title line. Only names that share one row count, so a name in the chat never
    /// joins the cards. Assumes a 16:9 screen; `find_in` takes the capture's card pitch.
    pub fn find(&self, lines: &[Line]) -> Vec<Card> {
        self.find_in(lines, PITCH_16_9)
    }

    /// `find` for a capture whose card pitch is `pitch` of its width (`geometry::pitch`).
    pub fn find_in(&self, lines: &[Line], pitch: f32) -> Vec<Card> {
        let mut hits: Vec<(Card, f32)> = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            let one = self.best(&l.text).map(|(id, s)| (Card { id, x: l.x, y: l.y, h: l.h }, s));
            // A long title can wrap to two lines on its card: keep the better reading.
            let two = lines
                .get(i + 1)
                .filter(|n| (n.x - l.x).abs() < WRAP_PITCHES * pitch && (n.y - l.y).abs() < l.h * 2.5)
                .and_then(|n| {
                    self.best(&format!("{} {}", l.text, n.text))
                        .map(|(id, s)| (Card { id, x: (l.x + n.x) / 2.0, y: l.y, h: l.h }, s))
                });
            if let Some(h) = [one, two].into_iter().flatten().max_by(|a, b| a.1.total_cmp(&b.1)) {
                hits.push(h);
            }
        }
        // One augment per card column: the best score per id, then per column.
        let mut by_id: HashMap<i64, (Card, f32)> = HashMap::new();
        for (card, s) in hits {
            let e = by_id.entry(card.id).or_insert((card, s));
            if s > e.1 {
                *e = (card, s);
            }
        }
        let mut v: Vec<(Card, f32)> = by_id.into_values().collect();
        v.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
        let mut cols: Vec<(Card, f32)> = Vec::new();
        for h in v {
            match cols.last_mut() {
                Some(last) if (h.0.x - last.0.x).abs() < COLUMN_PITCHES * pitch => {
                    if h.1 > last.1 {
                        *last = h;
                    }
                }
                _ => cols.push(h),
            }
        }
        let mut row: Vec<Card> = same_row(cols).into_iter().take(4).map(|h| h.0).collect();
        if row.len() == 2
            && let Some(third) = self.third_card(lines, &row, pitch)
        {
            row.push(third);
            row.sort_by(|a, b| a.x.total_cmp(&b.x));
        }
        row
    }
}

/// Two title lines sit in one row when their centers differ by at most one title height.
fn on_one_row(a: &Card, b: &Card) -> bool {
    (a.y - b.y).abs() <= a.h.max(b.h)
}

/// Keep the cards that share one row. The row with the most cards wins, then the better scores.
fn same_row(cols: Vec<(Card, f32)>) -> Vec<(Card, f32)> {
    let mut best: Vec<usize> = Vec::new();
    let mut best_score = f32::MIN;
    for anchor in &cols {
        let row: Vec<usize> = (0..cols.len()).filter(|&i| on_one_row(&anchor.0, &cols[i].0)).collect();
        let score: f32 = row.iter().map(|&i| cols[i].1).sum();
        if row.len() > best.len() || (row.len() == best.len() && score > best_score) {
            best = row;
            best_score = score;
        }
    }
    cols.into_iter().enumerate().filter(|(i, _)| best.contains(i)).map(|(_, c)| c).collect()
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

    /// Timing, not a check: `find_in` with the built-in names on recorded lines. Run in release:
    /// `cargo test -p augur-core --release -- --ignored --nocapture timing_`.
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
        for (name, lines) in [("pick screen", &screen), ("wrapped title", &wrapped), ("text only", &text)] {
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
}
