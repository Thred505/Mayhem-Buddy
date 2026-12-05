//! Plain text for the card-reason rules, cleaned exactly as the prototype cleaned it: the rules
//! match its output word for word ("gain n health", "{{ item_keyword_onhit").

use regex::Regex;
use std::sync::LazyLock;

static BREAK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<br\s*/?>").expect("break regex"));
static MARKUP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").expect("markup regex"));
static VALUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"@[^@]*@").expect("value regex"));
static PLACEHOLDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{[^}]*\}\}").expect("placeholder regex"));
static SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("space regex"));

/// Augment text (kiwi + string table): `<br>` becomes a space, other markup goes, `@Value@`
/// becomes `N`, runs of space become one, the ends are trimmed. `{{ … }}` and `%i:…%` stay.
pub fn plain_augment(text: &str) -> String {
    let t = BREAK.replace_all(text, " ");
    let t = MARKUP.replace_all(&t, "");
    let t = VALUE.replace_all(&t, "N");
    SPACE.replace_all(&t, " ").trim().to_string()
}

/// Data Dragon spell and passive text: the same, except `{{ … }}` becomes `N` and `@…@` stays.
pub fn plain_spell(text: &str) -> String {
    let t = BREAK.replace_all(text, " ");
    let t = MARKUP.replace_all(&t, "");
    let t = PLACEHOLDER.replace_all(&t, "N");
    SPACE.replace_all(&t, " ").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each input with the output the prototype's Python cleaners gave for it (texts.py `plain`
    // for augment text, kitfacts.py `plain` for Data Dragon text).
    #[test]
    fn augment_text_matches_the_prototype() {
        let cases = [
            (
                "Your Abilities apply {{ Item_Keyword_OnHit }} effects.<br><br>1 second Cooldown per target.",
                "Your Abilities apply {{ Item_Keyword_OnHit }} effects. 1 second Cooldown per target.",
            ),
            ("Gain <scaleHealth>@HealthAmount@ Health</scaleHealth>.", "Gain N Health."),
            (
                "<scaleAP>+@APBonus*100@% %i:scaleAP%</scaleAP> Ability Power<br />and <speed>Move Speed</speed>",
                "+N% %i:scaleAP% Ability Power and Move Speed",
            ),
            (
                "  Replace a <spellName>Summoner Spell</spellName>\twith <b>Heroic Swing</b>.  ",
                "Replace a Summoner Spell with Heroic Swing.",
            ),
            (
                "Deal @Dmg@<br/>damage. Lose @StackLoss*100@% stacks on death.",
                "Deal N damage. Lose N% stacks on death.",
            ),
            ("a < b and c > d", "a d"),
        ];
        for (input, want) in cases {
            assert_eq!(plain_augment(input), want, "{input:?}");
        }
        let health = plain_augment("Gain <scaleHealth>@HealthAmount@ Health</scaleHealth>.").to_lowercase();
        assert!(health.contains("gain n health"), "a rule reads this exact phrase");
    }

    #[test]
    fn spell_text_matches_the_prototype() {
        let cases = [
            (
                "Graves fires a shell, dealing {{ e1 }} physical damage.<br><br>Slows by {{ e2 }}%.",
                "Graves fires a shell, dealing N physical damage. Slows by N%.",
            ),
            (
                "<mainText>Heals @x@ health <healing>{{ totalheal }}</healing></mainText>",
                "Heals @x@ health N",
            ),
            (
                "Ashe's Critical Strikes deal no bonus damage.<br/>{{ Spell_AsheQ_Tooltip }}",
                "Ashe's Critical Strikes deal no bonus damage. N",
            ),
            ("{{ a }}{{ b }} and {{c}", "NN and {{c}"),
        ];
        for (input, want) in cases {
            assert_eq!(plain_spell(input), want, "{input:?}");
        }
    }
}
