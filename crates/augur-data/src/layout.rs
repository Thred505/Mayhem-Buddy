//! The layout of the JSON files the data build commits: serde's pretty layout with every list of
//! plain values (ids, names, numbers) on one line. Builds add thousands of ids, and a line each
//! would double the files; a list a line keeps them small and their diffs readable.

use regex::Regex;
use std::sync::LazyLock;

static LIST: LazyLock<Regex> = LazyLock::new(|| {
    let plain = r#"(?:-?[0-9][0-9.eE+-]*|"(?:[^"\\]|\\.)*"|true|false|null)"#;
    Regex::new(&format!(r"\[\n\s*({plain}(?:,\n\s*{plain})*)\n\s*\]")).expect("list regex")
});
static BREAK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r",\n\s*").expect("break regex"));

/// `pretty` (serde_json's pretty output) with each list of plain values on one line. A string
/// never holds a raw line break in JSON, so only the layout's own breaks are joined.
pub fn one_line_lists(pretty: &str) -> String {
    LIST.replace_all(pretty, |c: &regex::Captures| format!("[{}]", BREAK.replace_all(&c[1], ", ")))
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn lists_of_plain_values_go_on_one_line_and_mean_the_same() {
        let v = json!({
            "ids": [1, -2, 3.5, 1e-7],
            "sets": [[3118, 4629], [3161]],
            "names": ["a \"quoted\", name", "back\\slash"],
            "mixed": [true, null, {"x": [1]}],
            "empty": [],
            "map": {"7": "Seven"}
        });
        let pretty = serde_json::to_string_pretty(&v).unwrap();
        let text = one_line_lists(&pretty);
        for want in [
            r#""ids": [1, -2, 3.5, 1e-7]"#,
            r#""names": ["a \"quoted\", name", "back\\slash"]"#,
            r#""x": [1]"#,
            r#""empty": []"#,
        ] {
            assert!(text.contains(want), "{want} in {text}");
        }
        assert!(
            text.lines().any(|l| l.trim() == "[3118, 4629],"),
            "a list of lists keeps a line each: {text}"
        );
        assert!(text.contains("\"mixed\": [\n"), "a list holding an object stays as it was");
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), v);
        assert!(text.len() < pretty.len());
    }

    #[test]
    fn strings_that_look_like_layout_and_empty_lists_survive() {
        let v = json!({
            "brackets": ["]", "[", "],\n["],
            "wide": ["日本\u{2028}", "a\nb"],
            "nested": [[], [[]]],
            "after": [1, 2]
        });
        let pretty = serde_json::to_string_pretty(&v).unwrap();
        assert!(pretty.contains(r#""],\n[""#), "the JSON string holds an escaped newline: {pretty}");
        let text = one_line_lists(&pretty);
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), v, "{text}");
        assert!(text.contains(r#""brackets": ["]", "[", "],\n["]"#), "{text}");
        assert!(text.contains(r#""after": [1, 2]"#), "{text}");
    }
}
