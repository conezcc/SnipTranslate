use crate::model::ModelRequest;
use crate::prompts;
use crate::settings::Effort;

/// Readings requests running at once, shared by all pins.
pub const CONCURRENCY: usize = 8;

const MAX_TOKENS: u32 = 32000;

/// The reading of the kanji run at a byte range of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RubySpan {
    pub start: usize,
    pub len: usize,
    pub reading: String,
}

/// A small request at low effort for the readings of the text. A transient error or an answer without readings is
/// worth one retry.
pub fn request(text: &str) -> ModelRequest {
    ModelRequest {
        system: prompts::FURIGANA_SYSTEM.to_owned(),
        user_text: prompts::build_furigana_request(text),
        image: None,
        max_tokens: MAX_TOKENS,
        effort: Some(Effort::Low),
    }
}

/// Attaches each [[kanji|reading]] annotation of the answer to the next occurrence of its kanji in the text.
/// Annotations whose kanji do not occur there, as when the model rewrote the text, are skipped. None when no
/// annotation is left.
pub fn parse(text: &str, answer: &str) -> Option<Vec<RubySpan>> {
    let mut spans = Vec::new();
    let mut position = 0;
    let mut rest = answer;
    while let Some(open) = rest.find("[[") {
        let Some((kanji, reading, length)) = annotation(&rest[open + 2..]) else {
            rest = &rest[open + 1..];
            continue;
        };
        if let Some(index) = text[position..].find(kanji) {
            let start = position + index;
            spans.push(RubySpan {
                start,
                len: kanji.len(),
                reading: reading.to_owned(),
            });
            position = start + kanji.len();
        }
        rest = &rest[open + 2 + length..];
    }
    (!spans.is_empty()).then_some(spans)
}

/// Matches "kanji|reading]]" at the start of the text, where neither part is empty or holds brackets or bars.
/// Gives both parts and the length of the match.
fn annotation(text: &str) -> Option<(&str, &str, usize)> {
    let kanji = annotation_part(text);
    let after_kanji = text[kanji.len()..].strip_prefix('|')?;
    let reading = annotation_part(after_kanji);
    if kanji.is_empty() || reading.is_empty() || !after_kanji[reading.len()..].starts_with("]]") {
        return None;
    }
    Some((kanji, reading, kanji.len() + 1 + reading.len() + 2))
}

fn annotation_part(text: &str) -> &str {
    &text[..text.find(['[', ']', '|']).unwrap_or(text.len())]
}

#[cfg(test)]
mod tests {
    use super::*;

    // Nihongo o benkyou suru.
    const TEXT: &str = "\u{65E5}\u{672C}\u{8A9E}\u{3092}\u{52C9}\u{5F37}\u{3059}\u{308B}";
    const NIHONGO: &str = "[[\u{65E5}\u{672C}\u{8A9E}|\u{306B}\u{307B}\u{3093}\u{3054}]]";
    const BENKYOU: &str = "[[\u{52C9}\u{5F37}|\u{3079}\u{3093}\u{304D}\u{3087}\u{3046}]]";

    fn span(start: usize, len: usize, reading: &str) -> RubySpan {
        RubySpan {
            start,
            len,
            reading: reading.to_owned(),
        }
    }

    fn nihongo() -> RubySpan {
        span(0, 9, "\u{306B}\u{307B}\u{3093}\u{3054}")
    }

    fn benkyou() -> RubySpan {
        span(12, 6, "\u{3079}\u{3093}\u{304D}\u{3087}\u{3046}")
    }

    #[test]
    fn parses_annotations_into_spans() {
        assert_eq!(
            parse(TEXT, &format!("{NIHONGO}{BENKYOU}")),
            Some(vec![nihongo(), benkyou()])
        );
    }

    #[test]
    fn spans_are_byte_ranges_of_the_text() {
        let spans = parse(TEXT, &format!("{NIHONGO}{BENKYOU}")).unwrap();

        assert_eq!(
            &TEXT[spans[1].start..spans[1].start + spans[1].len],
            "\u{52C9}\u{5F37}"
        );
    }

    #[test]
    fn ignores_text_around_the_annotations() {
        let answer = format!("Readings:\n- {NIHONGO} (language)\n- {BENKYOU}\n");

        assert_eq!(parse(TEXT, &answer), Some(vec![nihongo(), benkyou()]));
    }

    // Haiku tends to rewrite the text: other kanji forms, okurigana inside the run, words that are not there.
    #[test]
    fn skips_annotations_of_rewritten_text() {
        let answer = format!(
            "{NIHONGO}{}{}{BENKYOU}",
            "[[\u{5B66}\u{7FD2}|\u{304C}\u{304F}\u{3057}\u{3085}\u{3046}]]",
            "[[\u{52C9}\u{5F37}\u{3059}\u{308B}\u{3088}|\u{3079}\u{3093}\u{304D}\u{3087}\u{3046}\u{3059}\u{308B}\u{3088}]]"
        );

        assert_eq!(parse(TEXT, &answer), Some(vec![nihongo(), benkyou()]));
    }

    #[test]
    fn repeated_kanji_are_matched_in_order() {
        // Jouzu na ue: the second annotation belongs to the second occurrence of the kanji.
        let text = "\u{4E0A}\u{624B}\u{306A}\u{4E0A}";

        let spans = parse(
            text,
            "[[\u{4E0A}\u{624B}|\u{3058}\u{3087}\u{3046}\u{305A}]][[\u{4E0A}|\u{3046}\u{3048}]]",
        );

        assert_eq!(
            spans,
            Some(vec![
                span(0, 6, "\u{3058}\u{3087}\u{3046}\u{305A}"),
                span(9, 3, "\u{3046}\u{3048}")
            ])
        );
    }

    #[test]
    fn annotations_out_of_order_do_not_move_back() {
        assert_eq!(
            parse(TEXT, &format!("{BENKYOU}{NIHONGO}")),
            Some(vec![benkyou()])
        );
    }

    #[test]
    fn supplementary_kanji_are_whole_characters() {
        // Shikaru, written with the CJK Extension B form of its kanji.
        let text = "\u{20B9F}\u{308B}";

        assert_eq!(
            parse(text, "[[\u{20B9F}|\u{3057}\u{304B}]]"),
            Some(vec![span(0, 4, "\u{3057}\u{304B}")])
        );
    }

    #[test]
    fn malformed_brackets_are_skipped() {
        assert_eq!(
            parse(TEXT, &format!("[[|x]] [[\u{65E5}|]] [[[{}", &NIHONGO[2..])),
            Some(vec![nihongo()])
        );
    }

    #[test]
    fn an_answer_without_readings_gives_none() {
        assert_eq!(parse(TEXT, ""), None);
        assert_eq!(parse(TEXT, "No kanji here."), None);
    }

    #[test]
    fn requests_readings_at_low_effort_without_image() {
        let request = request(TEXT);

        assert_eq!(request.image, None);
        assert_eq!(request.effort, Some(Effort::Low));
        assert_eq!(request.system, "You give the readings of Japanese text.");
        assert!(
            request
                .user_text
                .ends_with(&format!("Output only these annotations.\n\n{TEXT}"))
        );
    }
}
