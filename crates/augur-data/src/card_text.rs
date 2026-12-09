//! The card-text guard. A hand style's tip (`play`) and `why` were written against its cards'
//! text. `data/sources/card-text.json` keeps that text, per style, as a person confirmed it. A
//! style that was never confirmed, or whose cards read differently now, ships without them
//! ("held") until a person re-reads the cards and runs `augur-data texts --confirm <style id>`.

use augur_core::pack::DataPack;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

/// Under `data/`. Only `augur-data texts --confirm` writes it; the build reads it, and Augur never
/// downloads it.
pub const FILE: &str = "sources/card-text.json";
const SCHEMA: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub schema: u32,
    /// Style id -> augment id -> the card as it read when the style was confirmed. A card two
    /// styles share is kept once per style, so confirming one never confirms the other.
    pub confirmed: BTreeMap<String, BTreeMap<i64, Card>>,
}

impl Default for Record {
    fn default() -> Self {
        Record { schema: SCHEMA, confirmed: BTreeMap::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub name: String,
    /// `normalize`d.
    pub text: String,
}

impl Record {
    pub fn from_json(json: &str) -> Result<Record, String> {
        let r: Record = serde_json::from_str(json).map_err(|e| format!("data/{FILE}: {e}"))?;
        if r.schema != SCHEMA {
            return Err(format!("data/{FILE}: schema {} (this tool reads {SCHEMA})", r.schema));
        }
        Ok(r)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("the record serializes") + "\n"
    }
}

// No space inside an icon or a value, and no `<` inside a tag: a stray `<`, `@` or `%i:` then
// matches nothing, rather than swallowing the words up to the next one.
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^<>]*>").expect("tag regex"));
static ICON: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"%i:[^%\s]*%").expect("icon regex"));
static VALUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"@[^@\s]*@").expect("value regex"));
static NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[0-9]+(?:[.,][0-9]+)*").expect("number regex"));
static INCLUDE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{\s*([^}]*?)\s*\}\}").expect("include regex"));
static SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("space regex"));

/// A card's text as the guard compares it, in this order:
/// 1. each `<…>` tag becomes a space;
/// 2. each `%i:…%` icon goes;
/// 3. each `@…@` value becomes `#`;
/// 4. each number becomes `#`;
/// 5. `{{ name }}` becomes `{{name}}`;
/// 6. lowercase, with runs of space made one, and trimmed.
///
/// So a number change alone keeps the tip (no tip quotes a number), but a changed word or include
/// doesn't. A digit inside an include's name counts as a number too: `{{ Spell_Q1 }}` and
/// `{{ Spell_Q2 }}` read the same.
pub fn normalize(raw: &str) -> String {
    let t = TAG.replace_all(raw, " ");
    let t = ICON.replace_all(&t, "");
    let t = VALUE.replace_all(&t, "#");
    let t = NUMBER.replace_all(&t, "#");
    let t = INCLUDE.replace_all(&t, "{{${1}}}");
    SPACE.replace_all(&t.to_lowercase(), " ").trim().to_string()
}

/// Why one card holds its style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The style's entry doesn't have it.
    NotConfirmed,
    /// It reads differently from the entry.
    Changed,
    /// kiwi has no text for it.
    NoText,
    /// The entry has it, but the style no longer lists it.
    NotAMember,
}

impl Reason {
    fn words(self) -> &'static str {
        match self {
            Reason::NotConfirmed => "not confirmed",
            Reason::Changed => "changed",
            Reason::NoText => "no text",
            Reason::NotAMember => "no longer a member",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HeldCard {
    pub id: i64,
    pub name: String,
    pub reason: Reason,
    /// As confirmed, and as it reads now (normalized).
    pub was: Option<String>,
    pub now: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub style: String,
    pub cards: Vec<HeldCard>,
}

fn name(pack: &DataPack, id: i64) -> String {
    pack.augment(id).map_or_else(|| id.to_string(), |a| a.name.clone())
}

/// `None` when the style's own entry holds exactly its `members` (core, then support), each as
/// it reads now. Otherwise the cards that hold it, members first.
pub fn held(
    style: &str,
    members: &[i64],
    record: &Record,
    texts: &HashMap<i64, String>,
    pack: &DataPack,
) -> Option<Held> {
    let entry = record.confirmed.get(style);
    let mut cards = Vec::new();
    for &id in members {
        let now = texts.get(&id).map(|t| normalize(t));
        let was = entry.and_then(|e| e.get(&id)).map(|c| c.text.clone());
        let reason = match (&was, &now) {
            (_, None) => Reason::NoText,
            (None, Some(_)) => Reason::NotConfirmed,
            (Some(w), Some(n)) if w != n => Reason::Changed,
            _ => continue,
        };
        cards.push(HeldCard { id, name: name(pack, id), reason, was, now });
    }
    for (id, card) in entry.into_iter().flatten().filter(|(id, _)| !members.contains(id)) {
        cards.push(HeldCard {
            id: *id,
            name: card.name.clone(),
            reason: Reason::NotAMember,
            was: Some(card.text.clone()),
            now: None,
        });
    }
    (!cards.is_empty()).then(|| Held { style: style.to_string(), cards })
}

/// The build's line for a held style: each card by name, with why when it isn't a plain change.
pub fn line(h: &Held) -> String {
    let cards: Vec<String> = h
        .cards
        .iter()
        .map(|c| match c.reason {
            Reason::Changed => c.name.clone(),
            r => format!("{}: {}", c.name, r.words()),
        })
        .collect();
    format!("Card text changed: {} ({}); its tip is held", h.style, cards.join(", "))
}

/// What a held style shows in place of its tip: its cards by name.
pub fn member_line(core: &[i64], support: &[i64], pack: &DataPack) -> String {
    let names = |ids: &[i64]| ids.iter().map(|id| name(pack, *id)).collect::<Vec<_>>().join(", ");
    if support.is_empty() { names(core) } else { format!("{}, then {}", names(core), names(support)) }
}

/// A style's entry, as its cards read now. Every member needs a text.
pub fn entry(
    members: &[i64],
    texts: &HashMap<i64, String>,
    pack: &DataPack,
) -> Result<BTreeMap<i64, Card>, String> {
    members
        .iter()
        .map(|&id| {
            let text = texts
                .get(&id)
                .ok_or_else(|| format!("{} has no text in kiwi; nothing to confirm", name(pack, id)))?;
            Ok((id, Card { name: name(pack, id), text: normalize(text) }))
        })
        .collect()
}

/// What `augur-data texts <style id>` prints: the style's play and why, then each card raw and as
/// the guard compares it, and whether that's how it was confirmed for this style.
pub fn show(
    e: &crate::style_build::EditStyle,
    core: &[i64],
    support: &[i64],
    record: &Record,
    texts: &HashMap<i64, String>,
    pack: &DataPack,
) -> String {
    let entry = record.confirmed.get(&e.id);
    let or_none = |s: &str| if s.is_empty() { "(none)".to_string() } else { s.to_string() };
    let mut out = format!("{}: {}\nplay: {}\nwhy: {}\n", e.id, e.name, or_none(&e.play), or_none(&e.why));
    for (what, ids) in [("core", core), ("support", support)] {
        for &id in ids {
            let raw = texts.get(&id);
            let now = raw.map(|t| normalize(t));
            let was = entry.and_then(|c| c.get(&id)).map(|c| c.text.as_str());
            let state = match (was, now.as_deref()) {
                (_, None) => "no text",
                (None, Some(_)) => "not confirmed",
                (Some(w), Some(n)) if w == n => "as confirmed",
                _ => "changed",
            };
            out.push_str(&format!("\n{what} {} ({id}): {state}\n", name(pack, id)));
            if let (Some(raw), Some(now)) = (raw, &now) {
                out.push_str(&format!("  raw:  {raw}\n  text: {now}\n"));
            }
            if let (Some(was), "changed") = (was, state) {
                out.push_str(&format!("  confirmed: {was}\n"));
            }
        }
    }
    let members: Vec<i64> = core.iter().chain(support).copied().collect();
    for (id, card) in entry.into_iter().flatten().filter(|(id, _)| !members.contains(id)) {
        out.push_str(&format!("\n{} ({id}): no longer a member\n  confirmed: {}\n", card.name, card.text));
    }
    out
}

/// The record with each `(style id, members)` entry replaced by its cards as they read now. All
/// or nothing: one card without text is an error, and the record passed in stays as it was.
pub fn confirm(
    record: &Record,
    styles: &[(&str, Vec<i64>)],
    texts: &HashMap<i64, String>,
    pack: &DataPack,
) -> Result<Record, String> {
    let mut next = record.clone();
    for (style, members) in styles {
        let e = entry(members, texts, pack).map_err(|err| format!("style {style}: {err}"))?;
        next.confirmed.insert(style.to_string(), e);
    }
    Ok(next)
}

/// `target/card-text.md`: each held style's cards, as confirmed and as they read now.
pub fn review(held: &[Held]) -> String {
    let mut out = String::from("# Card text\n\n");
    if held.is_empty() {
        out.push_str("No style is held: every hand style's cards read as confirmed.\n");
        return out;
    }
    for h in held {
        out.push_str(&format!("## {}\n\n", h.style));
        for c in &h.cards {
            out.push_str(&format!(
                "- {} ({}): {}\n  - confirmed: {}\n  - now: {}\n",
                c.name,
                c.id,
                c.reason.words(),
                c.was.as_deref().unwrap_or("none"),
                c.now.as_deref().unwrap_or("none")
            ));
        }
        out.push('\n');
    }
    out.push_str(
        "Re-read each card against the style's play and why in data/styles.edits.json and fix them \
         there if needed. Then run `augur-data texts --confirm <style id>` in a reviewed commit of its \
         own and rebuild.\n",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOLIATH: &str = "Become large, gaining <scaleHealth>@HealthAmp*100@% Health</scaleHealth> and \
                           <scaleAF>@AFAmp*100@% Adaptive Force</scaleAF>.";
    const PROTEIN_SHAKE: &str = "Gain <healing>%i:scaleHealShield%@BonusHSPower@% Heal and Shield Power</healing> \
                                 based on bonus <scaleArmor>Armor</scaleArmor> and <scaleMR>Magic Resist</scaleMR>.";
    const JEWELED_BRACELET: &str = "{{SpellName}} can <crit>Critically Strike</crit>. <br><br>Gain %i:scaleCrit% \
                                    <crit>@CritChance@ Critical Strike Chance</crit>.";
    const SNOWDAY: &str = "Gain 100 Ability Haste on your Snowball. It deals additional magic damage when hitting \
                           an enemy. If you don't have one, gain a Snowball.";

    #[test]
    fn card_text_is_compared_without_markup_icons_or_numbers() {
        assert_eq!(normalize(GOLIATH), "become large, gaining #% health and #% adaptive force .");
        assert_eq!(
            normalize(PROTEIN_SHAKE),
            "gain #% heal and shield power based on bonus armor and magic resist ."
        );
        assert_eq!(
            normalize(JEWELED_BRACELET),
            "{{spellname}} can critically strike . gain # critical strike chance ."
        );
        assert_eq!(
            normalize(SNOWDAY),
            "gain # ability haste on your snowball. it deals additional magic damage when hitting an enemy. \
             if you don't have one, gain a snowball."
        );
        // A number alone changing reads the same; a word or a named include changing doesn't.
        assert_eq!(normalize(&SNOWDAY.replace("100", "1,200.5")), normalize(SNOWDAY));
        assert_eq!(normalize("<font color = '#8347ff'>Gain</font> 3"), "gain #");
        assert_eq!(normalize("{{ Item_Keyword_OnHit }} x"), normalize("{{Item_Keyword_OnHit}}  X"));
        assert_ne!(normalize("{{ Item_Keyword_OnHit }}"), normalize("{{ Item_Keyword_OnKill }}"));
        assert_ne!(normalize(&GOLIATH.replace("Health", "Armor")), normalize(GOLIATH));
        // A stray `@`, `<` or `%i:` doesn't swallow the words after it.
        assert_ne!(normalize("x @ word one here @A@ y"), normalize("x @ word two here @A@ y"));
        assert_ne!(
            normalize("below 50% < health, deal <b>more</b>"),
            normalize("below 50% < wealth, deal <b>more</b>")
        );
        assert_eq!(normalize("%i:scaleAP gain @A@% Power"), "%i:scaleap gain #% power");
    }

    /// Augments 1068 Recursion, 1388 Infinite Recursion, 2087 Archmage.
    fn pack() -> DataPack {
        DataPack::from_json(
            r#"{"patch": "16.23", "aramhex_seq": 24,
              "augments": [{"id": 1068, "name": "Recursion", "rarity": "gold"},
                           {"id": 1388, "name": "Infinite Recursion", "rarity": "prismatic"},
                           {"id": 2087, "name": "Archmage", "rarity": "prismatic"}],
              "champions": [{"id": 1, "name": "Annie", "alias": "Annie"}], "tiers": {}}"#,
        )
        .unwrap()
    }

    fn texts() -> HashMap<i64, String> {
        HashMap::from([
            (1068, "Gain @AbilityHaste@ Ability Haste.".to_string()),
            (1388, "Gain @StartingHaste@ Ability Haste, plus @HastePerStack@ Ability Haste per takedown.".to_string()),
            (
                2087,
                "Casting a spell refunds another random spell's cost by @RefundPercent*100@% of the original \
                 spell's Cooldown."
                    .to_string(),
            ),
        ])
    }

    const MEMBERS: [i64; 3] = [2087, 1068, 1388];

    fn confirmed(style: &str) -> Record {
        let mut r = Record::default();
        r.confirmed.insert(style.into(), entry(&MEMBERS, &texts(), &pack()).unwrap());
        r
    }

    #[test]
    fn a_style_holds_until_its_own_entry_has_exactly_its_cards_as_they_read_now() {
        let (pack, texts) = (pack(), texts());
        let held = |r: &Record, t: &HashMap<i64, String>| {
            held("archmage-loop", &MEMBERS, r, t, &pack).map(|h| line(&h))
        };
        assert_eq!(held(&confirmed("archmage-loop"), &texts), None);
        assert_eq!(
            held(&Record::default(), &texts).unwrap(),
            "Card text changed: archmage-loop (Archmage: not confirmed, Recursion: not confirmed, \
             Infinite Recursion: not confirmed); its tip is held"
        );
        // Another style's entry for the same cards confirms nothing here.
        assert!(held(&confirmed("other-loop"), &texts).is_some());
        let mut changed = texts.clone();
        changed.insert(1068, "Gain @AbilityHaste@ Ability Haste and a shield.".into());
        assert_eq!(
            held(&confirmed("archmage-loop"), &changed).unwrap(),
            "Card text changed: archmage-loop (Recursion); its tip is held"
        );
        let mut number = texts.clone();
        number.insert(1068, "Gain 60 Ability Haste.".into());
        assert_eq!(held(&confirmed("archmage-loop"), &number), None, "only a number changed");
        let mut none = texts.clone();
        none.remove(&1388);
        assert_eq!(
            held(&confirmed("archmage-loop"), &none).unwrap(),
            "Card text changed: archmage-loop (Infinite Recursion: no text); its tip is held"
        );
        let mut extra = confirmed("archmage-loop");
        extra
            .confirmed
            .get_mut("archmage-loop")
            .unwrap()
            .insert(9, Card { name: "Old Card".into(), text: "x".into() });
        assert_eq!(
            held(&extra, &texts).unwrap(),
            "Card text changed: archmage-loop (Old Card: no longer a member); its tip is held"
        );
    }

    #[test]
    fn a_held_style_names_its_cards_and_the_record_round_trips() {
        let pack = pack();
        assert_eq!(
            member_line(&[2087], &[1068, 1388], &pack),
            "Archmage, then Recursion, Infinite Recursion"
        );
        assert_eq!(member_line(&[2087, 1068], &[], &pack), "Archmage, Recursion");
        let r = confirmed("archmage-loop");
        let json = r.to_json();
        assert!(json.contains(r#""2087": {"#), "augment ids are string keys: {json}");
        assert_eq!(Record::from_json(&json).unwrap(), r);
        assert!(
            Record::from_json(&json.replace(r#""schema": 1"#, r#""schema": 2"#))
                .unwrap_err()
                .contains("schema 2")
        );
        assert!(Record::from_json(r#"{"schema": 1, "confirmed": {}, "extra": 1}"#).is_err());
        let mut none = texts();
        none.remove(&1068);
        assert_eq!(
            entry(&MEMBERS, &none, &pack).unwrap_err(),
            "Recursion has no text in kiwi; nothing to confirm"
        );
    }

    fn edit_style(json: &str) -> crate::style_build::EditStyle {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn texts_shows_each_card_raw_and_compared_beside_the_play_and_why() {
        let e = edit_style(
            r#"{"id": "archmage-loop", "name": "Archmage loop", "kind": "generic", "roles": ["mage"],
                "core": ["Archmage"], "support": ["Recursion", "Infinite Recursion"],
                "play": "Alternate your loop spells.", "why": "Each refund lands on the loop"}"#,
        );
        let mut changed = texts();
        changed.insert(1068, "Gain @AbilityHaste@ Ability Haste and a shield.".into());
        changed.remove(&1388);
        let out = show(&e, &[2087], &[1068, 1388], &confirmed("archmage-loop"), &changed, &pack());
        for want in [
            "archmage-loop: Archmage loop",
            "play: Alternate your loop spells.",
            "why: Each refund lands on the loop",
            "core Archmage (2087): as confirmed",
            "  raw:  Casting a spell refunds",
            "  text: casting a spell refunds another random spell's cost by #% of the original spell's cooldown.",
            "support Recursion (1068): changed",
            "  confirmed: gain # ability haste.",
            "support Infinite Recursion (1388): no text",
        ] {
            assert!(out.contains(want), "{want:?} not in:\n{out}");
        }
        let fresh = show(&e, &[2087], &[1068, 1388], &Record::default(), &texts(), &pack());
        assert!(fresh.contains("core Archmage (2087): not confirmed"), "{fresh}");
        // A card the entry has but the style no longer lists.
        let gone = show(&e, &[2087], &[1068], &confirmed("archmage-loop"), &texts(), &pack());
        assert!(gone.contains("Infinite Recursion (1388): no longer a member"), "{gone}");
        let bare =
            edit_style(r#"{"id": "x", "name": "X", "kind": "generic", "core": ["Archmage"], "play": "p"}"#);
        assert!(show(&bare, &[2087], &[], &Record::default(), &texts(), &pack()).contains("why: (none)"));
    }

    #[test]
    fn the_shipped_record_confirms_every_hand_style_with_its_members_and_their_words_pass() {
        // Ids only: whether the text still reads the same needs kiwi, so the build checks that. The
        // words are checked too, so a digit or a pick word fails here before any rebuild.
        let edits = crate::style_build::load_edits(include_str!("../../../data/styles.edits.json")).unwrap();
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let record = Record::from_json(include_str!("../../../data/sources/card-text.json")).unwrap();
        for e in &edits.styles {
            let (core, support) = crate::style_build::member_ids(e, &pack)
                .unwrap_or_else(|err| panic!("style {}: {err}", e.id));
            let want: std::collections::BTreeSet<i64> = core.into_iter().chain(support).collect();
            let have: std::collections::BTreeSet<i64> =
                record.confirmed.get(&e.id).map(|c| c.keys().copied().collect()).unwrap_or_default();
            assert_eq!(have, want, "style {}: run augur-data texts --confirm {}", e.id, e.id);
            for (id, card) in &record.confirmed[&e.id] {
                assert_eq!(
                    normalize(&card.text),
                    card.text,
                    "style {} card {id}: only the tool writes the record",
                    e.id
                );
            }
            crate::style_build::check_words(e).unwrap_or_else(|err| panic!("style {}: {err}", e.id));
        }
    }

    #[test]
    fn confirm_replaces_only_the_named_styles_and_writes_nothing_when_a_card_has_no_text() {
        let (pack, texts) = (pack(), texts());
        let mut record = confirmed("other-loop");
        record.confirmed.insert("archmage-loop".into(), BTreeMap::new());
        let next = confirm(&record, &[("archmage-loop", MEMBERS.to_vec())], &texts, &pack).unwrap();
        assert_eq!(next.confirmed["archmage-loop"], confirmed("archmage-loop").confirmed["archmage-loop"]);
        assert_eq!(next.confirmed["other-loop"], record.confirmed["other-loop"], "the other entry stays");
        let mut none = texts.clone();
        none.remove(&1388);
        let both = [("new-loop", vec![2087]), ("archmage-loop", MEMBERS.to_vec())];
        let err = confirm(&record, &both, &none, &pack).unwrap_err();
        assert_eq!(err, "style archmage-loop: Infinite Recursion has no text in kiwi; nothing to confirm");
    }

    #[test]
    fn the_review_file_shows_each_held_card_as_confirmed_and_as_it_reads_now() {
        let mut changed = texts();
        changed.insert(1068, "Gain @AbilityHaste@ Ability Haste and a shield.".into());
        let h = held("archmage-loop", &MEMBERS, &confirmed("archmage-loop"), &changed, &pack()).unwrap();
        let text = review(&[h]);
        assert!(text.contains("## archmage-loop"), "{text}");
        assert!(text.contains("- Recursion (1068): changed"), "{text}");
        assert!(text.contains("  - confirmed: gain # ability haste."), "{text}");
        assert!(text.contains("  - now: gain # ability haste and a shield."), "{text}");
        assert!(text.contains("texts --confirm"), "it says what to do: {text}");
        assert!(review(&[]).contains("No style is held"));
    }
}
