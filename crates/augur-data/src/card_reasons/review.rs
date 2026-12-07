//! `target/reasons-review.md`: every champion's S, A and D lines (and Weapon of Destiny's on any
//! other tier) with the rule behind each, the cards that got no line and why, the strong pairs and
//! a sample of the feeds. Never committed.

use super::links::{Link, PairCounts};
use augur_core::pack::DataPack;
use std::collections::{BTreeMap, BTreeSet};

/// What one card got: an S, A or D card, or Weapon of Destiny's on any other tier.
#[derive(Clone, Debug, PartialEq)]
pub enum Got {
    Line {
        rule: &'static str,
        text: String,
    },
    /// S or A on at least half the champions with a letter for it.
    Broad,
    /// No rule wrote anything.
    NoRule,
    /// A hand line of "" took the line away.
    Removed,
    /// Data Dragon, CommunityDragon or the style list lacked the champion: hand lines only.
    NoKit,
    /// A weak line the card's build of the other damage type wouldn't give: left out.
    OtherBuild,
}

pub struct Row {
    pub tier: char,
    pub augment: String,
    pub got: Got,
}

pub struct Review<'a> {
    pub pack: &'a DataPack,
    pub version: u64,
    pub bytes: usize,
    /// Champion name and its rows, in champion id order.
    pub rows: &'a [(String, Vec<Row>)],
    pub pairs: &'a BTreeMap<i64, Vec<Link>>,
    pub pair_counts: &'a PairCounts,
    pub feeds: &'a [Link],
    pub feeds_too_long: usize,
    pub log: &'a [String],
}

impl Review<'_> {
    pub fn render(&self) -> String {
        let all: Vec<&Row> = self.rows.iter().flat_map(|(_, rows)| rows).collect();
        let lines: Vec<(&Row, &'static str, &str)> = all
            .iter()
            .filter_map(|r| match &r.got {
                Got::Line { rule, text } => Some((*r, *rule, text.as_str())),
                _ => None,
            })
            .collect();
        let tier = |t: char| lines.iter().filter(|(r, _, _)| r.tier == t).count();
        let got =
            |want: &Got, tiers: &str| all.iter().filter(|r| r.got == *want && tiers.contains(r.tier)).count();
        let removed = all.iter().filter(|r| r.got == Got::Removed).count();
        let distinct: BTreeSet<&str> = lines.iter().map(|(_, _, t)| *t).collect();
        let name = |id: i64| self.pack.augment(id).map_or("?", |a| a.name.as_str());
        let champion =
            |id: i64| self.pack.champions.iter().find(|c| c.id == id).map_or("?", |c| c.name.as_str());
        let pairs: BTreeMap<i64, BTreeSet<(i64, i64)>> = self
            .pairs
            .iter()
            .map(|(c, links)| {
                (*c, links.iter().map(|l| (l.offer.min(l.pick), l.offer.max(l.pick))).collect())
            })
            .collect();
        let most = pairs.values().map(BTreeSet::len).max().unwrap_or(0);
        let c = self.pair_counts;
        let mut out = vec![
            "# Card reasons review".to_string(),
            String::new(),
            format!(
                "reasons.json v{}, {} KB. Lines: {} (S {}, A {}, D {}) over {} champions; {} distinct wordings.",
                self.version,
                self.bytes / 1024,
                lines.len(),
                tier('S'),
                tier('A'),
                tier('D'),
                self.rows.len(),
                distinct.len()
            ),
            format!(
                "No line by design: broad gate {}; no rule {} (S/A) and {} (D).",
                got(&Got::Broad, "SA"),
                got(&Got::NoRule, "SA"),
                got(&Got::NoRule, "D")
            ),
            format!(
                "Also no line: {} removed by a hand line, {} on champions without kit facts, {} leaning to another build.",
                removed,
                got(&Got::NoKit, "SAD"),
                got(&Got::OtherBuild, "D")
            ),
            format!(
                "Strong pairs: {} kept on {} champions (at most {most} on one); left out as chains {}, past the cap {}; lines over 38 characters dropped {}.",
                c.kept,
                pairs.len(),
                c.chains,
                c.capped,
                c.too_long
            ),
            format!("Feeds: {} lines; {} dropped for length.", self.feeds.len(), self.feeds_too_long),
            String::new(),
            "## Build warnings".to_string(),
            String::new(),
        ];
        out.extend(self.log.iter().map(|l| format!("- {l}")));

        let mut hits: BTreeMap<(&str, &str), usize> = BTreeMap::new();
        for (r, rule, _) in &lines {
            *hits.entry((if r.tier == 'D' { "weak" } else { "strong" }, *rule)).or_default() += 1;
        }
        let mut hits: Vec<((&str, &str), usize)> = hits.into_iter().collect();
        hits.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        out.extend([String::new(), "## Rule hits".to_string(), String::new()]);
        out.extend(hits.iter().map(|((kind, rule), n)| format!("- {kind} `{rule}`: {n}")));

        let mut words: BTreeMap<&str, usize> = BTreeMap::new();
        for (_, _, text) in &lines {
            *words.entry(*text).or_default() += 1;
        }
        let mut words: Vec<(&str, usize)> = words.into_iter().collect();
        words.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        out.extend([String::new(), "## Most common wordings".to_string(), String::new()]);
        out.extend(words.iter().take(25).map(|(text, n)| format!("- {n} × {text}")));

        out.extend([
            String::new(),
            "## Per champion (S, A, D, then Weapon of Destiny on other tiers)".to_string(),
        ]);
        for (champion_name, rows) in self.rows {
            out.extend([String::new(), format!("### {champion_name}")]);
            let mut sorted: Vec<&Row> = rows.iter().collect();
            sorted.sort_by_key(|r| "SAD".find(r.tier).unwrap_or(3));
            for r in sorted {
                let why = match &r.got {
                    Got::Line { rule, text } => format!("{text}  `{rule}`"),
                    Got::Broad => "no line (broad gate)".to_string(),
                    Got::NoRule => "no line (no rule)".to_string(),
                    Got::Removed => "no line (removed by a hand line)".to_string(),
                    Got::NoKit => "no line (no kit facts)".to_string(),
                    Got::OtherBuild => "no line (leans to another build)".to_string(),
                };
                out.push(format!("- **{}** {} — {why}", r.tier, r.augment));
            }
        }

        out.extend([String::new(), "## Strong pairs".to_string(), String::new()]);
        for (id, set) in &pairs {
            out.extend(set.iter().map(|(a, b)| format!("- {}: {} + {}", champion(*id), name(*a), name(*b))));
        }
        out.extend([String::new(), "## Feeds sample".to_string(), String::new()]);
        out.extend(
            self.feeds
                .iter()
                .take(60)
                .map(|l| format!("- {}, with {} picked: {}", name(l.offer), name(l.pick), l.text)),
        );
        out.join("\n") + "\n"
    }
}
