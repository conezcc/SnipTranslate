use crate::rect::RectD;
use crate::settings::LanguageSettings;

/// Marks a hard line break inside a field of the answer.
pub const LINE_BREAK: char = '\u{21B5}';

/// A block of text Claude recognized in the screenshot.
#[derive(Clone, Debug, PartialEq)]
pub struct RecognizedBlock {
    /// Tight bounding box in image pixels.
    pub bounds: RectD,
    pub lines: usize,
    pub bold: bool,
    /// One of the configured language names, or empty for any other language.
    pub language: String,
    pub text: String,
    /// None when the block is not to be translated.
    pub translation: Option<String>,
    /// The installed font Claude matched to the text, empty when it was not asked for fonts.
    pub font: String,
    /// The installed font Claude matched to the translation, empty when it was not asked for fonts or gave none.
    pub translation_font: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum OutputLine {
    Target(String),
    Block(RecognizedBlock),
}

/// Incremental parser for the tab-separated answer: "target<TAB>language", then one block per line as
/// "x0,y0,x1,y1<TAB>lines<TAB>bold<TAB>lang<TAB>source<TAB>text". With fonts, the font of source follows lang and
/// the font of text follows source. Lines that do not match the format are skipped.
#[derive(Clone, Debug)]
pub struct OutputParser {
    languages: LanguageSettings,
    with_fonts: bool,
    pending: String,
}

impl OutputParser {
    pub fn new(languages: LanguageSettings, with_fonts: bool) -> OutputParser {
        OutputParser {
            languages,
            with_fonts,
            pending: String::new(),
        }
    }

    /// The lines completed by the chunk.
    pub fn feed(&mut self, chunk: &str) -> Vec<OutputLine> {
        self.pending.push_str(chunk);
        let Some(end) = self.pending.rfind('\n') else {
            return Vec::new();
        };
        let lines = self.pending[..end]
            .split('\n')
            .filter_map(|line| self.parse_line(line))
            .collect();
        self.pending.drain(..=end);
        lines
    }

    /// The last line, which has no line break after it.
    pub fn flush(&mut self) -> Vec<OutputLine> {
        let line = self.parse_line(&self.pending);
        self.pending.clear();
        line.into_iter().collect()
    }

    pub fn parse_line(&self, line: &str) -> Option<OutputLine> {
        let fields: Vec<&str> = line.trim().split('\t').map(str::trim).collect();
        if let ["target", target] = fields[..]
            && !target.is_empty()
        {
            return Some(OutputLine::Target(target.to_owned()));
        }
        let at = if self.with_fonts { 5 } else { 4 };
        let corners: Vec<&str> = fields[0].split(',').collect();
        if fields.len() <= at || corners.len() != 4 || fields[at].is_empty() {
            return None;
        }
        let mut edges = [0.0; 4];
        for (edge, corner) in edges.iter_mut().zip(&corners) {
            *edge = corner.trim().parse().ok()?;
        }
        let lines = fields[1].parse::<i32>().unwrap_or(0).max(1) as usize;
        let language = match fields[3] {
            "N" => &self.languages.native,
            "F" => &self.languages.first,
            "S" => &self.languages.second,
            _ => "",
        };
        let source = fields[at].replace(LINE_BREAK, "\n");
        let mut rest = &fields[at + 1..];
        let mut font = "";
        let mut translation_font = "";
        if self.with_fonts {
            font = fields[4];
            if let Some((first, others)) = rest.split_first() {
                translation_font = first;
                rest = others;
            }
        }
        let text = rest.join("\t").replace(LINE_BREAK, "\n");
        let translation = (!text.is_empty() && text != source).then_some(text);
        Some(OutputLine::Block(RecognizedBlock {
            bounds: RectD::from_edges(edges[0], edges[1], edges[2], edges[3]),
            lines,
            bold: fields[2] == "1",
            language: language.to_owned(),
            text: source,
            translation,
            font: font.to_owned(),
            translation_font: translation_font.to_owned(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parser() -> OutputParser {
        OutputParser::new(LanguageSettings::default(), false)
    }

    fn parse(line: &str) -> Option<OutputLine> {
        parser().parse_line(line)
    }

    fn block_of(line: Option<OutputLine>) -> RecognizedBlock {
        match line {
            Some(OutputLine::Block(block)) => block,
            other => panic!("not a block: {other:?}"),
        }
    }

    fn block(line: &str) -> RecognizedBlock {
        block_of(parse(line))
    }

    fn block_with_fonts(line: &str) -> RecognizedBlock {
        block_of(OutputParser::new(LanguageSettings::default(), true).parse_line(line))
    }

    #[test]
    fn target_line_names_the_language() {
        assert_eq!(
            parse("target\tEnglish"),
            Some(OutputLine::Target("English".to_owned()))
        );
    }

    #[test]
    fn block_line_gives_all_fields() {
        let block = block("10,20,110,60\t2\t1\tF\tsource text\ttranslated text");

        assert_eq!(block.bounds, RectD::new(10.0, 20.0, 100.0, 40.0));
        assert_eq!(block.lines, 2);
        assert!(block.bold);
        assert_eq!(block.language, "English");
        assert_eq!(block.text, "source text");
        assert_eq!(block.translation.as_deref(), Some("translated text"));
    }

    #[test]
    fn language_code_maps_to_the_configured_language() {
        for (code, language) in [
            ("N", "Simplified Chinese"),
            ("F", "English"),
            ("S", "Japanese"),
            ("O", ""),
        ] {
            assert_eq!(
                block(&format!("0,0,50,20\t1\t0\t{code}\tsource\ttext")).language,
                language
            );
        }
    }

    #[test]
    fn block_without_translation_of_its_own_has_none() {
        for line in [
            "0,0,50,20\t1\t0\tN\tsource",
            "0,0,50,20\t1\t0\tN\tsource\t",
            "0,0,50,20\t1\t0\tN\tsource\tsource",
        ] {
            assert_eq!(block(line).translation, None);
        }
    }

    #[test]
    fn line_break_marks_become_line_breaks() {
        let block = block("0,0,50,40\t2\t0\tN\tone\u{21B5}two\tuno\u{21B5}dos");

        assert_eq!(block.text, "one\ntwo");
        assert_eq!(block.translation.as_deref(), Some("uno\ndos"));
    }

    #[test]
    fn extra_tabs_belong_to_the_translation() {
        assert_eq!(
            block("0,0,50,20\t1\t0\tF\tsource\ta\tb")
                .translation
                .as_deref(),
            Some("a\tb")
        );
    }

    #[test]
    fn quotes_and_backslashes_are_kept_as_written() {
        let block =
            block("0,0,50,20\t1\t0\tF\tSay \"hi\" to C:\\temp\t\u{8BF4}\u{201C}\u{55E8}\u{201D}");

        assert_eq!(block.text, "Say \"hi\" to C:\\temp");
        assert_eq!(
            block.translation.as_deref(),
            Some("\u{8BF4}\u{201C}\u{55E8}\u{201D}")
        );
    }

    #[test]
    fn fonts_come_before_the_text_they_are_for() {
        let block = block_with_fonts(
            "10,20,110,60\t1\t0\tF\tGeorgia\tsource text\tSimSun\ttranslated\ttext",
        );

        assert_eq!(
            (block.font.as_str(), block.text.as_str()),
            ("Georgia", "source text")
        );
        assert_eq!(
            (
                block.translation_font.as_str(),
                block.translation.as_deref()
            ),
            ("SimSun", Some("translated\ttext"))
        );
    }

    #[test]
    fn untranslated_block_ends_after_its_source() {
        let block = block_with_fonts("0,0,50,20\t1\t0\tF\tConsolas\tcode");

        assert_eq!(block.font, "Consolas");
        assert_eq!(block.text, "code");
        assert_eq!(block.translation_font, "");
        assert_eq!(block.translation, None);
    }

    #[test]
    fn block_with_fonts_needs_its_source() {
        assert_eq!(
            OutputParser::new(LanguageSettings::default(), true)
                .parse_line("0,0,50,20\t1\t0\tF\tConsolas"),
            None
        );
    }

    #[test]
    fn missing_line_count_means_one_line() {
        assert_eq!(block("0,0,50,20\t?\t0\tF\tsource\ttext").lines, 1);
    }

    #[test]
    fn spaces_around_coordinates_are_allowed() {
        assert_eq!(
            block("1, 2, 30, 40\t1\t0\tF\tsource\ttext").bounds,
            RectD::new(1.0, 2.0, 29.0, 38.0)
        );
    }

    #[test]
    fn other_lines_are_skipped() {
        for line in [
            "",
            "Here are the blocks:",
            "```",
            "target\t",
            "a,b,c,d\t1\t0\tN\tsource\ttext",
            "0,0,50\t1\t0\tN\tsource\ttext",
            "0,0,50,20\t1\t0\tN\t\ttext",
            "0,0,50,20\t1\t0\tN",
        ] {
            assert_eq!(parse(line), None, "{line:?}");
        }
    }

    #[test]
    fn emits_each_line_as_soon_as_it_is_complete() {
        let mut parser = parser();
        let line = "1,2,30,40\t1\t0\tF\tHello\tHi\n";

        assert!(parser.feed(&line[..9]).is_empty());
        assert!(parser.feed(&line[9..line.len() - 1]).is_empty());
        assert_eq!(parser.feed("\n").len(), 1);
    }

    #[test]
    fn skips_malformed_lines_without_losing_others() {
        let mut parser = parser();
        let lines = parser.feed(
            &[
                "target\tSimplified Chinese",
                "1,2,30,40\t1\t0\tF\tfirst\t\u{7B2C}\u{4E00}",
                "1,2,30\t1\t0\tF\tthree numbers",
                "Here are the blocks:",
                "1,2,30,40\t1\t0\tF",
                "5,6,70,80\t1\t0\tF\tlast\t\u{6700}\u{540E}",
                "",
            ]
            .join("\n"),
        );

        assert_eq!(
            lines[0],
            OutputLine::Target("Simplified Chinese".to_owned())
        );
        let texts: Vec<&str> = lines
            .iter()
            .filter_map(|line| match line {
                OutputLine::Block(block) => Some(block.text.as_str()),
                OutputLine::Target(_) => None,
            })
            .collect();
        assert_eq!(texts, ["first", "last"]);
    }

    #[test]
    fn flush_parses_the_last_line_without_newline_and_carriage_returns() {
        let mut parser = parser();
        assert!(parser.feed("1,2,30,40\t1\t0\tF\ttail\tend\r").is_empty());

        let lines = parser.flush();

        assert_eq!(lines.len(), 1);
        assert_eq!(
            block_of(lines.into_iter().next()).translation.as_deref(),
            Some("end")
        );
    }
}
