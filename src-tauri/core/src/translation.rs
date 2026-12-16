use crate::model::ModelRequest;
use crate::output::{OutputLine, OutputParser, RecognizedBlock};
use crate::payload::ImagePayload;
use crate::prompts;
use crate::rect::RectD;
use crate::settings::{AppSettings, LanguageSettings};
use crate::target::{self, TargetChoice};

const MAX_TOKENS: u32 = 32000;

#[derive(Clone, Debug, PartialEq)]
pub enum TranslationEvent {
    /// The target language was decided or changed.
    TargetDecided(String),
    /// A block in the pixel coordinates of the captured image.
    BlockReceived(RecognizedBlock),
}

/// One translation of a screenshot: interprets the streamed answer to the request it starts with.
#[derive(Clone, Debug)]
pub struct Translation {
    parser: OutputParser,
    target: TargetTracker,
    scale: f64,
    bounds: RectD,
}

impl Translation {
    /// Installed fonts are offered to Claude only while settings.auto_fonts is on.
    pub fn start(
        settings: &AppSettings,
        payload: &ImagePayload,
        choice: TargetChoice,
        installed_fonts: Option<&[String]>,
    ) -> (ModelRequest, Translation) {
        let target = TargetTracker::new(choice, &settings.languages);
        let fonts = installed_fonts.filter(|_| settings.auto_fonts);
        let request = ModelRequest {
            system: prompts::build_system(settings, target.current.as_deref()),
            user_text: prompts::build_layout_request(
                &settings.languages,
                payload.width,
                payload.height,
                fonts,
            ),
            image: Some(payload.clone()),
            max_tokens: MAX_TOKENS,
            effort: None,
        };
        let scale = payload.scale_to_original;
        let translation = Translation {
            parser: OutputParser::new(settings.languages.clone(), fonts.is_some()),
            target,
            scale,
            bounds: RectD::new(
                0.0,
                0.0,
                payload.width as f64 * scale,
                payload.height as f64 * scale,
            ),
        };
        (request, translation)
    }

    /// The target language as far as it is decided; an explicit choice decides it from the start.
    pub fn target(&self) -> Option<&str> {
        self.target.current.as_deref()
    }

    pub fn feed(&mut self, chunk: &str) -> Vec<TranslationEvent> {
        let lines = self.parser.feed(chunk);
        self.interpret(lines)
    }

    /// Interprets the rest of the answer once the stream has ended.
    pub fn finish(&mut self) -> Vec<TranslationEvent> {
        let lines = self.parser.flush();
        self.interpret(lines)
    }

    fn interpret(&mut self, lines: Vec<OutputLine>) -> Vec<TranslationEvent> {
        let mut events = Vec::new();
        for line in lines {
            match line {
                OutputLine::Target(stated) => {
                    if self.target.state(&stated) {
                        events.push(TranslationEvent::TargetDecided(stated));
                    }
                }
                OutputLine::Block(block) => {
                    if let Some(decided) = self.target.observe(&block.language) {
                        events.push(TranslationEvent::TargetDecided(decided));
                    }
                    if let Some(mapped) = self.to_original(block) {
                        events.push(TranslationEvent::BlockReceived(mapped));
                    }
                }
            }
        }
        events
    }

    /// Drops blocks outside the image and the translation of blocks already in the target language.
    fn to_original(&self, block: RecognizedBlock) -> Option<RecognizedBlock> {
        let bounds = block.bounds.scale(self.scale).intersect(self.bounds);
        if bounds.width < 1.0 || bounds.height < 1.0 {
            return None;
        }
        let in_target = self
            .target()
            .is_some_and(|target| target::same(&block.language, target));
        let translation = if in_target { None } else { block.translation };
        Some(RecognizedBlock {
            bounds,
            translation,
            ..block
        })
    }
}

/// An automatic target comes from the target line of the answer; without one, the languages of the blocks received
/// so far decide it.
#[derive(Clone, Debug)]
struct TargetTracker {
    languages: LanguageSettings,
    current: Option<String>,
    stated: bool,
    block_languages: Vec<String>,
}

impl TargetTracker {
    fn new(choice: TargetChoice, languages: &LanguageSettings) -> TargetTracker {
        let current =
            (choice != TargetChoice::Auto).then(|| target::resolve(choice, languages, &[]));
        TargetTracker {
            languages: languages.clone(),
            stated: current.is_some(),
            current,
            block_languages: Vec::new(),
        }
    }

    fn state(&mut self, target: &str) -> bool {
        if self.stated {
            return false;
        }
        self.stated = true;
        self.current = Some(target.to_owned());
        true
    }

    /// The target when the block language changes it.
    fn observe(&mut self, language: &str) -> Option<String> {
        if self.stated {
            return None;
        }
        self.block_languages.push(language.to_owned());
        let resolved = target::resolve(TargetChoice::Auto, &self.languages, &self.block_languages);
        if self.current.as_ref() == Some(&resolved) {
            return None;
        }
        self.current = Some(resolved.clone());
        Some(resolved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload() -> ImagePayload {
        ImagePayload {
            data: vec![1, 2, 3],
            media_type: ImagePayload::PNG,
            width: 100,
            height: 50,
            scale_to_original: 2.0,
        }
    }

    fn installed_fonts() -> Vec<String> {
        vec!["Georgia".to_owned(), "SimSun".to_owned()]
    }

    struct Run {
        request: ModelRequest,
        target: Option<String>,
        events: Vec<TranslationEvent>,
    }

    impl Run {
        fn targets(&self) -> Vec<&str> {
            self.events
                .iter()
                .filter_map(|e| match e {
                    TranslationEvent::TargetDecided(target) => Some(target.as_str()),
                    TranslationEvent::BlockReceived(_) => None,
                })
                .collect()
        }

        fn blocks(&self) -> Vec<&RecognizedBlock> {
            self.events
                .iter()
                .filter_map(|e| match e {
                    TranslationEvent::BlockReceived(block) => Some(block),
                    TranslationEvent::TargetDecided(_) => None,
                })
                .collect()
        }
    }

    /// Feeds the answer in chunks of seven characters, as a stream delivers it.
    fn run(answer: &str, choice: TargetChoice, settings: &AppSettings) -> Run {
        let fonts = installed_fonts();
        let (request, mut translation) =
            Translation::start(settings, &payload(), choice, Some(&fonts));
        let target = translation.target().map(str::to_owned);
        let chars: Vec<char> = answer.chars().collect();
        let mut events = Vec::new();
        for chunk in chars.chunks(7) {
            events.extend(translation.feed(&chunk.iter().collect::<String>()));
        }
        events.extend(translation.finish());
        Run {
            request,
            target,
            events,
        }
    }

    fn run_auto(answer: &str) -> Run {
        run(answer, TargetChoice::Auto, &AppSettings::default())
    }

    #[test]
    fn streams_blocks_in_original_image_coordinates() {
        let run =
            run_auto("target\tSimplified Chinese\n10,5,50,15\t1\t0\tF\tHello\t\u{4F60}\u{597D}\n");

        assert_eq!(
            run.events[0],
            TranslationEvent::TargetDecided("Simplified Chinese".to_owned())
        );
        let TranslationEvent::BlockReceived(block) = &run.events[1] else {
            panic!("not a block: {:?}", run.events[1]);
        };
        assert_eq!(block.bounds, RectD::new(20.0, 10.0, 80.0, 20.0));
        assert_eq!(block.translation.as_deref(), Some("\u{4F60}\u{597D}"));
        assert_eq!(run.request.image, Some(payload()));
        assert_eq!(run.request.max_tokens, 32000);
        assert_eq!(run.request.effort, None);
        assert!(run.request.user_text.contains("100x50 pixels"));
    }

    #[test]
    fn automatic_target_is_decided_in_the_same_request() {
        let run = run_auto("target\tEnglish\n1,1,10,10\t1\t0\tN\t\u{4F60}\u{597D}\tHello\n");

        assert!(run.request.system.contains(
            "into the target language, which is English when all text in the screenshot is Simplified Chinese and Simplified Chinese otherwise."
        ));
        assert_eq!(run.target, None);
        assert_eq!(run.targets(), ["English"]);
        assert_eq!(run.blocks()[0].translation.as_deref(), Some("Hello"));
    }

    #[test]
    fn without_target_line_the_block_languages_decide() {
        let run = run_auto(
            "1,1,10,10\t1\t0\tN\t\u{4F60}\u{597D}\tHello\n1,20,10,30\t1\t0\tF\tHi\t\u{55E8}\n",
        );

        assert_eq!(run.targets(), ["English", "Simplified Chinese"]);
        assert!(matches!(run.events[0], TranslationEvent::TargetDecided(_)));
        assert!(matches!(run.events[1], TranslationEvent::BlockReceived(_)));
        assert_eq!(run.blocks().len(), 2);
    }

    #[test]
    fn explicit_target_is_named_in_the_prompt_and_kept() {
        let run = run(
            "target\tEnglish\n1,1,10,10\t1\t0\tF\tHi\t\u{3084}\u{3042}\n",
            TargetChoice::Second,
            &AppSettings::default(),
        );

        assert!(
            run.request
                .system
                .starts_with("You translate the text in screenshots into Japanese.\n")
        );
        assert_eq!(run.target.as_deref(), Some("Japanese"));
        assert!(run.targets().is_empty());
    }

    #[test]
    fn blocks_already_in_target_language_keep_no_translation() {
        let run = run_auto(concat!(
            "target\tSimplified Chinese\n",
            "1,1,10,10\t1\t0\tN\t\u{4F60}\u{597D}\t\u{60A8}\u{597D}\n",
            "1,20,10,30\t1\t0\tF\tHi\t\u{55E8}\n"
        ));

        let blocks = run.blocks();
        assert_eq!(blocks[0].translation, None);
        assert_eq!(blocks[1].translation.as_deref(), Some("\u{55E8}"));
    }

    #[test]
    fn auto_fonts_sends_the_installed_fonts_and_keeps_the_matched_fonts() {
        let settings = AppSettings {
            auto_fonts: true,
            ..AppSettings::default()
        };

        let run = run(
            concat!(
                "target\tSimplified Chinese\n",
                "1,1,10,10\t1\t0\tF\tGeorgia\tHi\tSimSun\t\u{55E8}\n",
                "1,20,10,30\t1\t0\tO\tGeorgia\tmain()\n"
            ),
            TargetChoice::Auto,
            &settings,
        );

        assert!(
            run.request
                .user_text
                .ends_with("installed fonts: Georgia, SimSun")
        );
        let blocks = run.blocks();
        assert_eq!(
            (
                blocks[0].font.as_str(),
                blocks[0].translation_font.as_str(),
                blocks[0].translation.as_deref()
            ),
            ("Georgia", "SimSun", Some("\u{55E8}"))
        );
        assert_eq!(
            (
                blocks[1].font.as_str(),
                blocks[1].translation_font.as_str(),
                blocks[1].translation.as_deref()
            ),
            ("Georgia", "", None)
        );
    }

    #[test]
    fn configured_fonts_send_no_font_list() {
        let run = run_auto("target\tSimplified Chinese\n1,1,10,10\t1\t0\tF\tHi\t\u{55E8}\n");

        assert!(!run.request.user_text.contains("Georgia"));
        let block = run.blocks()[0];
        assert_eq!(
            (
                block.font.as_str(),
                block.translation_font.as_str(),
                block.translation.as_deref()
            ),
            ("", "", Some("\u{55E8}"))
        );
    }

    #[test]
    fn blocks_outside_the_image_are_dropped() {
        let run = run_auto(
            "target\tSimplified Chinese\n200,1,300,10\t1\t0\tF\tOut\t\u{5916}\n1,1,10,10\t1\t0\tF\tIn\t\u{5185}\n",
        );

        let blocks = run.blocks();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].text, "In");
    }

    #[test]
    fn the_last_line_is_read_when_the_stream_ends() {
        let run = run_auto("target\tSimplified Chinese\n1,1,10,10\t1\t0\tF\tHi\t\u{55E8}");

        assert_eq!(run.blocks().len(), 1);
    }
}
