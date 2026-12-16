use crate::settings::{AppSettings, LanguageSettings};

pub const NATIVE_PLACEHOLDER: &str = "{native}";
pub const FIRST_PLACEHOLDER: &str = "{first}";
pub const SECOND_PLACEHOLDER: &str = "{second}";
pub const TARGET_PLACEHOLDER: &str = "{target}";

const SYSTEM: &str = concat!(
    "You translate the text in screenshots into {target}.\n",
    "Text that is already in the target language stays as it is.\n",
    "Keep code, identifiers, file paths, URLs, numbers and product names unchanged.\n",
    "Use natural, concise wording that fits UI and technical text."
);

/// Stands for {target} when the screenshot decides the target language.
const AUTO_TARGET: &str = "the target language, which is {first} when all text in the screenshot is {native} and {native} otherwise";

const LAYOUT: &str = concat!(
    "The image is a screenshot of {width}x{height} pixels. List every block of text in it ",
    "(a paragraph, heading, label, list item or table cell) in reading order.\n",
    "Output one line per block and nothing else, no code fences. The fields of a line are separated by a tab ",
    "character and written as they are, without quotes and without escaping anything. The first line names ",
    "the target language you translate into, exactly as the system prompt spells it:\n",
    "target\t...\n",
    "Each following line is one block:\n",
    "{block}\n",
    "x0,y0,x1,y1 is the tight bounding box of the block in image pixels.\n",
    "lines is the number of text lines the block occupies in the image.\n",
    "bold is 1 for bold text and 0 otherwise.\n",
    "lang is the language of source: N for {native}, F for {first}, S for {second}, O for any other.\n",
    "source is the text of the block exactly as written, with \u{21B5} at every hard line break, ",
    "not where a paragraph merely wraps.\n",
    "text is the translation of source as the system prompt instructs, with \u{21B5} for its line breaks as well. ",
    "End the line after source when the block is not to be translated or its translation would equal source."
);

const BLOCK: &str = "x0,y0,x1,y1\tlines\tbold\tlang\tsource\ttext";

const BLOCK_WITH_FONTS: &str = "x0,y0,x1,y1\tlines\tbold\tlang\tfont\tsource\ttfont\ttext";

const FONTS: &str = concat!(
    "\nfont is the installed font that looks most like the typeface of source in the image and has glyphs for ",
    "its language. tfont is the installed font for text: closest to that typeface in style (serif, sans-serif, ",
    "monospace, handwritten and so on) and with glyphs for the target language. Blocks set in the same typeface ",
    "get the same fonts. Name both exactly as in this list of the installed fonts: "
);

pub(crate) const FURIGANA_SYSTEM: &str = "You give the readings of Japanese text.";

const FURIGANA_REQUEST: &str = concat!(
    "List every kanji run of the Japanese text below, in order of appearance, with its hiragana reading as ",
    "[[kanji|reading]], choosing each reading from the context. A kanji run is a stretch of consecutive kanji; ",
    "okurigana stay outside, so \u{98DF}\u{3079}\u{7269} gives [[\u{98DF}|\u{305F}]][[\u{7269}|\u{3082}\u{306E}]]. ",
    "Output only these annotations.\n\n"
);

/// The built-in translation system prompt, used while the settings hold none.
pub fn default_system_prompt() -> &'static str {
    SYSTEM
}

/// None as the target lets the screenshot decide it.
pub fn build_system(settings: &AppSettings, target: Option<&str>) -> String {
    let template = settings.system_prompt.as_deref().unwrap_or(SYSTEM);
    let mut prompt = fill_languages(template, &settings.languages, target);
    let mut preferences = settings
        .preferences
        .iter()
        .filter(|p| p.enabled && !p.text.trim().is_empty())
        .peekable();
    if preferences.peek().is_some() {
        prompt.push_str("\n\nTranslation preferences:");
        for preference in preferences {
            prompt.push_str("\n- ");
            prompt.push_str(&replace_line_endings(preference.text.trim(), "\n  "));
        }
    }
    prompt
}

/// With installed fonts, Claude also names the fonts that match each block.
pub fn build_layout_request(
    languages: &LanguageSettings,
    width: u32,
    height: u32,
    fonts: Option<&[String]>,
) -> String {
    let request = fill_languages(LAYOUT, languages, None)
        .replace("{width}", &width.to_string())
        .replace("{height}", &height.to_string())
        .replace(
            "{block}",
            if fonts.is_some() {
                BLOCK_WITH_FONTS
            } else {
                BLOCK
            },
        );
    match fonts {
        Some(fonts) => request + FONTS + &fonts.join(", "),
        None => request,
    }
}

pub fn build_furigana_request(text: &str) -> String {
    format!("{FURIGANA_REQUEST}{text}")
}

fn fill_languages(template: &str, languages: &LanguageSettings, target: Option<&str>) -> String {
    template
        .replace(TARGET_PLACEHOLDER, target.unwrap_or(AUTO_TARGET))
        .replace(NATIVE_PLACEHOLDER, &languages.native)
        .replace(FIRST_PLACEHOLDER, &languages.first)
        .replace(SECOND_PLACEHOLDER, &languages.second)
}

fn replace_line_endings(text: &str, replacement: &str) -> String {
    text.replace("\r\n", "\n")
        .split(['\n', '\r', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}'])
        .collect::<Vec<_>>()
        .join(replacement)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::PreferencePrompt;

    fn settings() -> AppSettings {
        AppSettings {
            languages: LanguageSettings {
                native: "Klingon".to_owned(),
                first: "Elvish".to_owned(),
                second: "Dothraki".to_owned(),
            },
            ..AppSettings::default()
        }
    }

    #[test]
    fn default_prompts_name_no_concrete_language() {
        for name in ["chinese", "english", "japanese"] {
            for prompt in [SYSTEM, AUTO_TARGET, LAYOUT, FONTS] {
                assert!(!prompt.to_lowercase().contains(name));
            }
        }
    }

    #[test]
    fn explicit_target_is_named() {
        assert_eq!(
            build_system(&settings(), Some("Elvish")),
            concat!(
                "You translate the text in screenshots into Elvish.\n",
                "Text that is already in the target language stays as it is.\n",
                "Keep code, identifiers, file paths, URLs, numbers and product names unchanged.\n",
                "Use natural, concise wording that fits UI and technical text."
            )
        );
    }

    #[test]
    fn automatic_target_is_described_with_the_configured_languages() {
        assert!(build_system(&settings(), None).starts_with(
            "You translate the text in screenshots into the target language, which is Elvish when all text in the screenshot is Klingon and Klingon otherwise.\n"
        ));
    }

    #[test]
    fn custom_system_prompt_replaces_placeholders() {
        let mut settings = settings();
        settings.system_prompt =
            Some("To {target} for a {native} reader ({first}, {second}).".to_owned());

        assert_eq!(
            build_system(&settings, Some("Dothraki")),
            "To Dothraki for a Klingon reader (Elvish, Dothraki)."
        );
        assert_eq!(
            build_system(&settings, None),
            "To the target language, which is Elvish when all text in the screenshot is Klingon and Klingon otherwise for a Klingon reader (Elvish, Dothraki)."
        );
    }

    #[test]
    fn only_enabled_preferences_are_sent() {
        let mut settings = settings();
        let preference = |enabled: bool, text: &str| PreferencePrompt {
            enabled,
            text: text.to_owned(),
        };
        settings.preferences = vec![
            preference(true, "Keep it formal.\r\nUse metric units."),
            preference(false, "Rhyme everything."),
            preference(true, "   "),
        ];

        let prompt = build_system(&settings, Some("Klingon"));

        assert!(prompt.ends_with(
            "technical text.\n\nTranslation preferences:\n- Keep it formal.\n  Use metric units."
        ));
        assert!(!prompt.contains("Rhyme"));
    }

    #[test]
    fn no_preference_section_without_preferences() {
        assert!(!build_system(&settings(), Some("Klingon")).contains("preferences"));
    }

    #[test]
    fn layout_request_states_image_size_and_language_codes() {
        let request = build_layout_request(&settings().languages, 1457, 711, None);

        assert!(request.starts_with("The image is a screenshot of 1457x711 pixels."));
        assert!(request.contains(
            "lang is the language of source: N for Klingon, F for Elvish, S for Dothraki, O for any other.\n"
        ));
        assert!(request.contains(
            "target\t...\nEach following line is one block:\nx0,y0,x1,y1\tlines\tbold\tlang\tsource\ttext\n"
        ));
        assert!(request.contains("with \u{21B5} at every hard line break"));
        assert!(!request.contains('{'));
        assert!(!request.contains("font"));
    }

    #[test]
    fn layout_request_with_fonts_asks_for_fonts_from_the_installed_list() {
        let fonts = ["Georgia".to_owned(), "SimSun".to_owned()];

        let request = build_layout_request(&settings().languages, 100, 50, Some(&fonts));

        assert!(request.contains(
            "Each following line is one block:\nx0,y0,x1,y1\tlines\tbold\tlang\tfont\tsource\ttfont\ttext\n"
        ));
        assert!(request.ends_with(
            "Name both exactly as in this list of the installed fonts: Georgia, SimSun"
        ));
        assert!(!request.contains('{'));
    }

    #[test]
    fn furigana_request_ends_with_the_text() {
        assert!(
            build_furigana_request("\u{6771}\u{4EAC}")
                .ends_with("Output only these annotations.\n\n\u{6771}\u{4EAC}")
        );
    }
}
