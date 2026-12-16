use crate::settings::LanguageSettings;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TargetChoice {
    /// The content of the screenshot decides.
    #[default]
    Auto,
    Native,
    First,
    Second,
}

/// Auto sends a screenshot in the native language only to the first language and everything else to the native
/// language.
pub fn resolve(choice: TargetChoice, languages: &LanguageSettings, detected: &[String]) -> String {
    let target = match choice {
        TargetChoice::Native => &languages.native,
        TargetChoice::First => &languages.first,
        TargetChoice::Second => &languages.second,
        TargetChoice::Auto
            if !detected.is_empty() && detected.iter().all(|l| same(l, &languages.native)) =>
        {
            &languages.first
        }
        TargetChoice::Auto => &languages.native,
    };
    target.clone()
}

/// The choice that names the language, Auto for a language that is not configured.
pub fn choice_of(language: &str, languages: &LanguageSettings) -> TargetChoice {
    if same(language, &languages.native) {
        TargetChoice::Native
    } else if same(language, &languages.first) {
        TargetChoice::First
    } else if same(language, &languages.second) {
        TargetChoice::Second
    } else {
        TargetChoice::Auto
    }
}

/// Language names compare without surrounding whitespace and case.
pub fn same(a: &str, b: &str) -> bool {
    a.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .eq(b.trim().chars().flat_map(char::to_lowercase))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn languages() -> LanguageSettings {
        LanguageSettings::default()
    }

    fn detected(names: &[&str]) -> Vec<String> {
        names.iter().map(|&n| n.to_owned()).collect()
    }

    #[test]
    fn only_native_text_goes_to_first_language() {
        assert_eq!(
            resolve(
                TargetChoice::Auto,
                &languages(),
                &detected(&["simplified chinese"])
            ),
            "English"
        );
    }

    #[test]
    fn foreign_text_goes_to_native_language() {
        assert_eq!(
            resolve(TargetChoice::Auto, &languages(), &detected(&["English"])),
            "Simplified Chinese"
        );
        assert_eq!(
            resolve(TargetChoice::Auto, &languages(), &detected(&["Korean"])),
            "Simplified Chinese"
        );
    }

    #[test]
    fn mixed_text_goes_to_native_language() {
        assert_eq!(
            resolve(
                TargetChoice::Auto,
                &languages(),
                &detected(&["Simplified Chinese", "English"])
            ),
            "Simplified Chinese"
        );
    }

    #[test]
    fn unknown_content_defaults_to_native_language() {
        assert_eq!(
            resolve(TargetChoice::Auto, &languages(), &[]),
            "Simplified Chinese"
        );
    }

    #[test]
    fn explicit_choice_ignores_content() {
        for (choice, expected) in [
            (TargetChoice::Native, "Simplified Chinese"),
            (TargetChoice::First, "English"),
            (TargetChoice::Second, "Japanese"),
        ] {
            assert_eq!(
                resolve(choice, &languages(), &detected(&["English"])),
                expected
            );
        }
    }

    #[test]
    fn choice_of_maps_language_names_back() {
        assert_eq!(choice_of(" japanese ", &languages()), TargetChoice::Second);
        assert_eq!(choice_of("Korean", &languages()), TargetChoice::Auto);
    }
}
