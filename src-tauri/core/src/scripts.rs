/// Beyond the basic plane only CJK Extension B and later count, which leaves out emoji and other symbols.
pub fn is_kanji(c: char) -> bool {
    matches!(
        c,
        '\u{4E00}'..='\u{9FFF}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{3005}'
            | '\u{20000}'..='\u{3FFFF}'
    )
}

pub fn is_kana(c: char) -> bool {
    matches!(
        c,
        '\u{3040}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}' | '\u{FF66}'..='\u{FF9F}'
    )
}

pub fn is_cjk(c: char) -> bool {
    is_kanji(c)
        || is_kana(c)
        || matches!(
            c,
            '\u{AC00}'..='\u{D7AF}' | '\u{3000}'..='\u{303F}' | '\u{FF00}'..='\u{FF60}'
        )
}

pub fn contains_kanji(text: &str) -> bool {
    text.chars().any(is_kanji)
}

/// Kana in the text marks Japanese even when the language name is unusual.
pub fn is_japanese(language: &str, text: &str) -> bool {
    language.to_lowercase().contains("japanese")
        || language.contains("\u{65E5}\u{672C}")
        || language.trim().eq_ignore_ascii_case("ja")
        || text.chars().any(is_kana)
}

pub fn needs_furigana(language: &str, text: &str) -> bool {
    contains_kanji(text) && is_japanese(language, text)
}

/// The share of CJK characters among the letters and digits of the text.
pub fn cjk_fraction(text: &str) -> f64 {
    let mut letters = 0;
    let mut cjk = 0;
    for c in text.chars() {
        if is_cjk(c) {
            cjk += 1;
            letters += 1;
        } else if c.is_alphanumeric() {
            letters += 1;
        }
    }
    if letters == 0 {
        0.0
    } else {
        cjk as f64 / letters as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_japanese_that_needs_furigana() {
        assert!(needs_furigana("Japanese", "\u{6771}\u{4EAC}"));
        assert!(needs_furigana(
            "Unknown",
            "\u{65E5}\u{672C}\u{8A9E}\u{3092}\u{52C9}\u{5F37}\u{3059}\u{308B}"
        ));
        assert!(needs_furigana("Japanese", "\u{20B9F}\u{308B}"));
        assert!(!needs_furigana("Simplified Chinese", "\u{4F60}\u{597D}"));
        assert!(!needs_furigana(
            "Japanese",
            "\u{3072}\u{3089}\u{304C}\u{306A}"
        ));
        assert!(!needs_furigana("Japanese", "\u{3042}\u{1F600}"));
    }

    #[test]
    fn kanji_are_judged_by_code_point() {
        assert!(is_kanji('\u{20B9F}'));
        assert!(is_kanji('\u{3005}'));
        assert!(!is_kanji('\u{1F600}'));
        assert!(!is_kanji('\u{1D11E}'));
        assert!(!is_kanji('\u{3042}'));
    }

    #[test]
    fn language_names_and_codes_mark_japanese() {
        assert!(is_japanese("japanese", "abc"));
        assert!(is_japanese("\u{65E5}\u{672C}\u{8A9E}", "abc"));
        assert!(is_japanese(" JA ", "abc"));
        assert!(!is_japanese("Korean", "abc"));
    }

    #[test]
    fn cjk_fraction_counts_letters_and_digits_only() {
        assert_eq!(cjk_fraction("\u{4F60}\u{597D} ab!"), 0.5);
        assert_eq!(cjk_fraction("..."), 0.0);
    }
}
