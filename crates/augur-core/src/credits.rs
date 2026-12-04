//! Every credit line Augur owes its data sources. `augur --data` prints them, and a window can
//! show the same list.

pub const CREDITS: &[&str] = &[
    "Augment stats: AramHex (github.com/czgreat/aramhex-data), CC BY-NC 4.0",
    "Data: arammayhem.com (CC BY 4.0)",
    "Data: aramkit.com",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_every_data_source() {
        for source in ["AramHex", "arammayhem.com", "aramkit.com"] {
            assert!(CREDITS.iter().any(|c| c.contains(source)), "{source} is credited");
        }
    }
}
