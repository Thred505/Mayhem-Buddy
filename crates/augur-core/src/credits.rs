//! Every credit line Augur owes its data sources. `augur --data` prints them, and a window can
//! show the same list.

pub const CREDITS: &[&str] = &[
    "Augment, summoner-spell and champion stats: AramHex (github.com/czgreat/aramhex-data), CC BY-NC 4.0",
    "Data: arammayhem.com (CC BY 4.0)",
    "Data: aramkit.com",
    "Data: AramMeta, https://arammeta.com/?ref=mayhem-buddy",
    "DeepARAM (MIT)",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_every_data_source_with_its_license() {
        for (source, license) in [
            ("AramHex", Some("CC BY-NC 4.0")),
            ("arammayhem.com", Some("CC BY 4.0")),
            ("aramkit.com", None),
            ("AramMeta", None),
            ("DeepARAM", Some("MIT")),
        ] {
            let line =
                CREDITS.iter().find(|c| c.contains(source)).unwrap_or_else(|| panic!("{source} is credited"));
            if let Some(license) = license {
                assert!(line.contains(license), "{line:?} names {license}");
            }
        }
    }

    #[test]
    fn the_readme_carries_every_credit_line() {
        let readme = include_str!("../../../README.md");
        for line in CREDITS {
            assert!(readme.contains(line), "README.md lacks the credit line {line:?}");
        }
    }
}
