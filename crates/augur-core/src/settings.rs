//! Augur's options, as `settings.json` keeps them: the tracker's size and spot, and the card
//! notes' size and look. Pure: `augur::settings_file` reads and writes the file.
//!
//! A value this app doesn't take as it is (a newer look, a size off its range or its steps, a
//! wrong type) falls back to its default for this run, with one line for augur.log, and is written
//! back as it was until the player changes that setting. So an older Augur never loses a newer
//! one's values. Keys it doesn't know are written back too.

use serde_json::{Map, Value, json};

/// The file's version. A higher one is read for the keys this app knows and written back as is.
pub const VERSION: u64 = 1;
/// The tracker's size range and the card notes', in percent, both in `STEP`s.
pub const TRACKER_SIZES: (u32, u32) = (75, 145);
pub const CARD_SIZES: (u32, u32) = (65, 100);
pub const STEP: u32 = 5;
/// A file bigger than this isn't ours: it's read as damaged.
pub const MAX_BYTES: usize = 64 * 1024;

/// The card notes' look: the tier mark, the win rate, the note and the lines above the cards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CardLook {
    /// Today's: the brush letter and its pen stroke, the lines in Caveat.
    #[default]
    RedPen,
    /// An upright sans letter with the rate after it; the lines in the sans.
    Clean,
    /// The win rate alone, and a smaller note; the lines in the sans.
    Minimal,
}

impl CardLook {
    pub const ALL: [CardLook; 3] = [CardLook::RedPen, CardLook::Clean, CardLook::Minimal];

    /// As the file writes it.
    pub fn key(self) -> &'static str {
        match self {
            CardLook::RedPen => "red-pen",
            CardLook::Clean => "clean",
            CardLook::Minimal => "minimal",
        }
    }

    /// As the Options window writes it.
    pub fn name(self) -> &'static str {
        match self {
            CardLook::RedPen => "Red pen",
            CardLook::Clean => "Clean",
            CardLook::Minimal => "Minimal",
        }
    }

    fn from_key(key: &str) -> Option<CardLook> {
        CardLook::ALL.into_iter().find(|l| l.key() == key)
    }
}

/// What the player chose. `tracker_at` is the tracker column's top-left as fractions of the game's
/// client width and height; `None` is today's spot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choice {
    pub tracker_size: u32,
    pub tracker_at: Option<[f32; 2]>,
    pub card_size: u32,
    pub card_look: CardLook,
}

impl Default for Choice {
    fn default() -> Choice {
        Choice { tracker_size: 100, tracker_at: None, card_size: 100, card_look: CardLook::RedPen }
    }
}

impl Choice {
    /// The tracker group's Reset: today's size and spot.
    pub fn reset_tracker(self) -> Choice {
        Choice { tracker_size: 100, tracker_at: None, ..self }
    }

    /// The card-notes group's Reset: today's size and look.
    pub fn reset_cards(self) -> Choice {
        Choice { card_size: 100, card_look: CardLook::RedPen, ..self }
    }
}

/// The file's four settings, as (group, key), in the order they're read.
const KEYS: [(&str, &str); 4] =
    [("tracker", "size"), ("tracker", "at"), ("card_notes", "size"), ("card_notes", "look")];

/// The file as read: every key it had, what this app takes from it, and which settings this run
/// changed (those, and the ones it lacked, are what a write replaces).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    root: Map<String, Value>,
    choice: Choice,
    touched: [bool; 4],
}

/// What `parse` made of a file.
#[derive(Debug)]
pub enum Parsed {
    /// Read, with a line for augur.log for each value it couldn't take.
    Read(Settings, Vec<String>),
    /// Not a settings file at all, and why: "empty", "not JSON: …".
    Damaged(String),
}

/// `bytes` as a settings file. Never panics.
pub fn parse(bytes: &[u8]) -> Parsed {
    if bytes.len() > MAX_BYTES {
        return Parsed::Damaged("over 64 KB".into());
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let Ok(text) = std::str::from_utf8(bytes) else { return Parsed::Damaged("not UTF-8".into()) };
    if text.trim().is_empty() {
        return Parsed::Damaged("empty".into());
    }
    let root = match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(root)) => root,
        Ok(_) => return Parsed::Damaged("not an object".into()),
        Err(e) => return Parsed::Damaged(format!("not JSON: {e}")),
    };
    let mut lines = Vec::new();
    for group in ["tracker", "card_notes"] {
        if root.get(group).is_some_and(|g| !g.is_object()) {
            lines.push(format!("Options: {group} isn't a group of settings; using its defaults"));
        }
    }
    let field =
        |(group, key): (&str, &str)| root.get(group).and_then(Value::as_object).and_then(|g| g.get(key));
    let tracker_size = size(field(KEYS[0]), TRACKER_SIZES, "tracker size", &mut lines);
    let tracker_at = match field(KEYS[1]) {
        None | Some(Value::Null) => None,
        Some(v) => fractions(v).or_else(|| {
            lines.push(format!(
                "Options: the tracker's spot {v} isn't two fractions of the screen; using today's"
            ));
            None
        }),
    };
    let card_size = size(field(KEYS[2]), CARD_SIZES, "card notes size", &mut lines);
    let card_look = match field(KEYS[3]) {
        None => CardLook::RedPen,
        Some(v) => v.as_str().and_then(CardLook::from_key).unwrap_or_else(|| {
            lines.push(format!("Options: card notes look {v} isn't one this Augur has; using Red pen"));
            CardLook::RedPen
        }),
    };
    let choice = Choice { tracker_size, tracker_at, card_size, card_look };
    Parsed::Read(Settings { root, choice, touched: [false; 4] }, lines)
}

/// A size setting: a whole percent in `range`, on a `STEP` (else the nearest one), or 100.
fn size(value: Option<&Value>, (lo, hi): (u32, u32), name: &str, lines: &mut Vec<String>) -> u32 {
    let Some(v) = value else { return 100 };
    match v.as_u64() {
        Some(n) if (u64::from(lo)..=u64::from(hi)).contains(&n) => {
            let n = n as u32;
            // `lo` and `hi` are on steps, so the nearest step stays in the range.
            let step = (n + STEP / 2) / STEP * STEP;
            if step != n {
                lines.push(format!("Options: {name} {n} % isn't on a 5 % step; using {step} %"));
            }
            step
        }
        Some(n) => {
            lines.push(format!("Options: {name} {n} % is out of range; using 100 %"));
            100
        }
        None => {
            lines.push(format!("Options: {name} {v} isn't a whole percent; using 100 %"));
            100
        }
    }
}

/// `[x, y]`, each a number from 0 to 1.
fn fractions(v: &Value) -> Option<[f32; 2]> {
    let [x, y] = v.as_array()?.as_slice() else { return None };
    let f = |v: &Value| v.as_f64().filter(|f| (0.0..=1.0).contains(f)).map(|f| f as f32);
    Some([f(x)?, f(y)?])
}

/// A fraction as the file writes it: four decimals.
fn four(f: f32) -> f64 {
    (f64::from(f) * 10_000.0).round() / 10_000.0
}

impl Settings {
    pub fn choice(&self) -> Choice {
        self.choice
    }

    /// The player's change: every setting that differs is marked to be written.
    pub fn set(&mut self, choice: Choice) {
        let c = self.choice;
        let differ = [
            c.tracker_size != choice.tracker_size,
            c.tracker_at != choice.tracker_at,
            c.card_size != choice.card_size,
            c.card_look != choice.card_look,
        ];
        for (touched, d) in self.touched.iter_mut().zip(differ) {
            *touched |= d;
        }
        self.choice = choice;
    }

    /// The file to write: every key read, with this run's changed settings and the ones the file
    /// lacked put in, and `version` if it had none.
    pub fn to_json(&self) -> String {
        let mut root = self.root.clone();
        root.entry("version").or_insert(json!(VERSION));
        let c = self.choice;
        let values = [
            json!(c.tracker_size),
            c.tracker_at.map_or(Value::Null, |[x, y]| json!([four(x), four(y)])),
            json!(c.card_size),
            json!(c.card_look.key()),
        ];
        for (((group, key), value), touched) in KEYS.into_iter().zip(values).zip(self.touched) {
            let present = root.get(group).and_then(Value::as_object).is_some_and(|g| g.contains_key(key));
            if touched || !present {
                let g = root.entry(group).or_insert_with(|| Value::Object(Map::new()));
                if !g.is_object() {
                    *g = Value::Object(Map::new());
                }
                if let Some(g) = g.as_object_mut() {
                    g.insert(key.into(), value);
                }
            }
        }
        serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default()
    }

    /// `fresh`, a file read only now, with this run's changes on top.
    pub fn rebase(&self, fresh: Settings) -> Settings {
        let (mut out, ours) = (fresh, self.choice);
        let t = self.touched;
        let c = &mut out.choice;
        if t[0] {
            c.tracker_size = ours.tracker_size;
        }
        if t[1] {
            c.tracker_at = ours.tracker_at;
        }
        if t[2] {
            c.card_size = ours.card_size;
        }
        if t[3] {
            c.card_look = ours.card_look;
        }
        for (o, t) in out.touched.iter_mut().zip(t) {
            *o |= t;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> (Settings, Vec<String>) {
        match parse(text.as_bytes()) {
            Parsed::Read(s, lines) => (s, lines),
            Parsed::Damaged(why) => panic!("damaged: {why}"),
        }
    }

    fn damaged(bytes: &[u8]) -> String {
        match parse(bytes) {
            Parsed::Damaged(why) => why,
            Parsed::Read(..) => panic!("read as good: {:?}", String::from_utf8_lossy(bytes)),
        }
    }

    fn json_of(s: &Settings) -> Value {
        serde_json::from_str(&s.to_json()).expect("it writes JSON")
    }

    const FULL: &str =
        r#"{"version":1,"tracker":{"size":120,"at":[0.836,0.22]},"card_notes":{"size":85,"look":"clean"}}"#;

    #[test]
    fn a_full_file_reads_every_setting_and_says_nothing() {
        let (s, lines) = read(FULL);
        let want = Choice {
            tracker_size: 120,
            tracker_at: Some([0.836, 0.22]),
            card_size: 85,
            card_look: CardLook::Clean,
        };
        assert_eq!(s.choice(), want);
        assert!(lines.is_empty(), "{lines:?}");
    }

    #[test]
    fn the_defaults_are_today_s_overlay_and_a_missing_key_takes_its_own() {
        let today =
            Choice { tracker_size: 100, tracker_at: None, card_size: 100, card_look: CardLook::RedPen };
        assert_eq!(Choice::default(), today);
        assert_eq!(Settings::default().choice(), today);
        let (s, lines) = read("{}");
        assert_eq!((s.choice(), lines.len()), (today, 0));
        let (s, lines) = read(r#"{"tracker":{"at":null},"card_notes":{"look":"minimal"}}"#);
        assert_eq!(s.choice(), Choice { card_look: CardLook::Minimal, ..today });
        assert!(lines.is_empty());
    }

    #[test]
    fn a_byte_order_mark_is_read_past() {
        let mut bytes = b"\xEF\xBB\xBF".to_vec();
        bytes.extend(FULL.as_bytes());
        let Parsed::Read(s, lines) = parse(&bytes) else { panic!("a BOM is fine") };
        assert_eq!((s.choice().card_look, lines.len()), (CardLook::Clean, 0));
    }

    #[test]
    fn a_damaged_file_says_what_is_wrong_with_it() {
        assert!(damaged(b"").contains("empty"));
        assert!(damaged(b"  \r\n").contains("empty"));
        assert!(damaged(b"[1, 2]").contains("not an object"));
        assert!(damaged(b"\"text\"").contains("not an object"));
        assert!(damaged(b"{\"tracker\":").contains("not JSON"));
        assert!(damaged(b"\xff\xfe{}").contains("not UTF-8"));
        let big = format!("{{\"pad\":\"{}\"}}", "x".repeat(MAX_BYTES));
        assert!(damaged(big.as_bytes()).contains("over 64 KB"));
    }

    #[test]
    fn a_value_this_app_can_t_take_falls_back_with_one_line_each() {
        let (s, lines) =
            read(r#"{"tracker":{"size":200,"at":[2,0.5]},"card_notes":{"size":"big","look":"neon"}}"#);
        assert_eq!(s.choice(), Choice::default());
        assert_eq!(
            lines,
            [
                "Options: tracker size 200 % is out of range; using 100 %",
                "Options: the tracker's spot [2,0.5] isn't two fractions of the screen; using today's",
                "Options: card notes size \"big\" isn't a whole percent; using 100 %",
                "Options: card notes look \"neon\" isn't one this Augur has; using Red pen",
            ]
        );
        let (_, lines) = read(r#"{"card_notes":{"size":125}}"#);
        assert_eq!(lines, ["Options: card notes size 125 % is out of range; using 100 %"]);
        let (_, lines) = read(r#"{"tracker":7}"#);
        assert_eq!(lines, ["Options: tracker isn't a group of settings; using its defaults"]);
        let (_, lines) = read(r#"{"tracker":{"at":[0.5]}}"#);
        assert_eq!(lines.len(), 1, "one number isn't a spot");
    }

    #[test]
    fn a_size_off_the_steps_takes_the_nearest_step_with_a_line() {
        let (s, lines) = read(r#"{"tracker":{"size":87},"card_notes":{"size":68}}"#);
        assert_eq!((s.choice().tracker_size, s.choice().card_size), (85, 70));
        assert_eq!(
            lines,
            [
                "Options: tracker size 87 % isn't on a 5 % step; using 85 %",
                "Options: card notes size 68 % isn't on a 5 % step; using 70 %",
            ]
        );
        for n in TRACKER_SIZES.0..=TRACKER_SIZES.1 {
            let (s, _) = read(&format!(r#"{{"tracker":{{"size":{n}}}}}"#));
            let k = s.choice().tracker_size;
            assert!(k % STEP == 0 && k.abs_diff(n) <= 2, "{n} → {k}");
        }
    }

    #[test]
    fn what_this_app_didn_t_take_is_written_back_as_it_was_until_it_changes() {
        let text = r#"{"version":3,"tracker":{"size":87,"at":null,"snap":true},"card_notes":{"size":125,"look":"neon"},"presets":[1]}"#;
        let (mut s, _) = read(text);
        assert_eq!(
            json_of(&s),
            serde_json::from_str::<Value>(text).unwrap(),
            "nothing changed: the same JSON"
        );
        s.set(Choice { card_look: CardLook::Minimal, ..s.choice() });
        let back = json_of(&s);
        assert_eq!(back["card_notes"]["look"], "minimal", "the changed one is written");
        assert_eq!(back["card_notes"]["size"], 125, "its neighbour stays raw");
        assert_eq!(back["tracker"]["size"], 87, "an off-step size stays raw");
        assert_eq!(
            (&back["version"], &back["presets"], &back["tracker"]["snap"]),
            (&json!(3), &json!([1]), &json!(true))
        );
    }

    #[test]
    fn a_new_file_has_every_setting_and_the_version_and_spots_to_four_decimals() {
        let mut s = Settings::default();
        s.set(Choice { tracker_at: Some([0.836_04, 0.22]), ..Choice::default() });
        let want = json!({
            "version": 1,
            "tracker": { "size": 100, "at": [0.836, 0.22] },
            "card_notes": { "size": 100, "look": "red-pen" }
        });
        assert_eq!(json_of(&s), want);
        // A group that wasn't an object is made one when written.
        let (mut s, _) = read(r#"{"tracker":7}"#);
        s.set(Choice { tracker_size: 110, ..s.choice() });
        assert_eq!(json_of(&s)["tracker"], json!({ "size": 110, "at": null }));
    }

    #[test]
    fn a_late_read_keeps_the_file_and_puts_this_run_s_changes_on_top() {
        let mut ours = Settings::default();
        ours.set(Choice { card_size: 80, ..Choice::default() });
        let (fresh, _) =
            read(r#"{"tracker":{"size":120,"at":null},"card_notes":{"size":100,"look":"clean"},"x":1}"#);
        let merged = ours.rebase(fresh);
        let want = Choice { tracker_size: 120, tracker_at: None, card_size: 80, card_look: CardLook::Clean };
        assert_eq!(merged.choice(), want);
        assert_eq!(json_of(&merged)["x"], 1);
        assert_eq!(json_of(&merged)["card_notes"]["size"], 80);
    }

    #[test]
    fn each_reset_puts_back_its_own_group_only() {
        let c = Choice {
            tracker_size: 120,
            tracker_at: Some([0.5, 0.5]),
            card_size: 70,
            card_look: CardLook::Minimal,
        };
        assert_eq!(c.reset_tracker(), Choice { tracker_size: 100, tracker_at: None, ..c });
        assert_eq!(c.reset_cards(), Choice { card_size: 100, card_look: CardLook::RedPen, ..c });
    }

    #[test]
    fn the_looks_have_their_keys_and_names() {
        let keys: Vec<&str> = CardLook::ALL.iter().map(|l| l.key()).collect();
        let names: Vec<&str> = CardLook::ALL.iter().map(|l| l.name()).collect();
        assert_eq!(keys, ["red-pen", "clean", "minimal"]);
        assert_eq!(names, ["Red pen", "Clean", "Minimal"]);
    }

    #[test]
    fn no_input_makes_the_parser_or_the_writer_panic() {
        let parts = [
            "{",
            "}",
            "[",
            "]",
            ",",
            ":",
            "\"tracker\"",
            "\"card_notes\"",
            "\"size\"",
            "\"at\"",
            "\"look\"",
            "\"version\"",
            "null",
            "true",
            "-1",
            "1e309",
            "0.5",
            "145",
            "\"clean\"",
            "\u{feff}",
            "\\",
            "\"\\ud800\"",
            "1.5",
            "[0.1,0.2]",
            "18446744073709551616",
        ];
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize
        };
        for _ in 0..20_000 {
            let n = next() % 24;
            let text: String = (0..n).map(|_| parts[next() % parts.len()]).collect();
            if let Parsed::Read(mut s, _) = parse(text.as_bytes()) {
                s.set(Choice { tracker_at: Some([0.25, 0.75]), ..s.choice() });
                let _ = s.to_json();
            }
        }
    }
}
