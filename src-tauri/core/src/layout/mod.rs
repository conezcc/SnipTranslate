mod fit;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

pub use fit::{BlockFitter, BlockLayout};

use crate::analyzer::BlockMetrics;
use crate::output::RecognizedBlock;
use crate::scripts;
use crate::settings::AppSettings;
use crate::target::{self, TargetChoice};

#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    /// A comma-separated fallback chain; an empty chain means the default UI font.
    pub font_family: String,
    pub font_size: f64,
    pub bold: bool,
}

/// One line of wrapped text: a byte range of the text and its width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineSpan {
    pub start: usize,
    pub len: usize,
    pub width: f64,
}

pub trait TextMeasurer {
    /// Breaks text into lines no wider than max_width where possible. '\n' always breaks and belongs to no line.
    fn wrap(&mut self, text: &str, style: &TextStyle, max_width: f64) -> Vec<LineSpan>;
}

/// Text of one level (body, same-level headings) gets one size even though the estimate of each block differs
/// slightly: sizes within this factor of the smallest size of a level join the level.
pub const LEVEL_SPREAD: f64 = 1.12;

/// The median size of the level of each size.
pub fn share_font_sizes(sizes: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|&a, &b| sizes[a].total_cmp(&sizes[b]));
    let mut shared = vec![0.0; sizes.len()];
    let mut start = 0;
    for end in 1..=order.len() {
        if end < order.len() && sizes[order[end]] <= sizes[order[start]] * LEVEL_SPREAD {
            continue;
        }
        let level = &order[start..end];
        let middle = level.len() / 2;
        let median = if level.len() % 2 == 1 {
            sizes[level[middle]]
        } else {
            (sizes[level[middle - 1]] + sizes[level[middle]]) / 2.0
        };
        for &i in level {
            shared[i] = median;
        }
        start = end;
    }
    shared
}

/// The font chain configured for the language, comma-separated.
pub fn font_chain(language: &str, settings: &AppSettings) -> String {
    let fonts = &settings.fonts;
    let chain = match target::choice_of(language, &settings.languages) {
        TargetChoice::Native => &fonts.native,
        TargetChoice::First => &fonts.first,
        TargetChoice::Second => &fonts.second,
        TargetChoice::Auto => &fonts.other,
    };
    chain
        .iter()
        .map(|f| f.trim())
        .filter(|f| !f.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnalyzedBlock {
    pub block: RecognizedBlock,
    pub metrics: BlockMetrics,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverlayBlock {
    /// None when the block is already in the target language and the original pixels stay visible.
    pub translation: Option<BlockLayout>,
    pub original: BlockLayout,
}

/// Lays out the blocks of one image. Results are kept from one build to the next, so a build only lays out blocks
/// that are new or whose shared font size, target or fonts changed.
#[derive(Debug, Default)]
pub struct OverlayLayout {
    cache: HashMap<FitKey, BlockLayout>,
}

impl OverlayLayout {
    /// The layouts of the blocks in their order.
    pub fn build(
        &mut self,
        measurer: &mut dyn TextMeasurer,
        blocks: &[AnalyzedBlock],
        target: &str,
        settings: &AppSettings,
        width: u32,
        height: u32,
    ) -> Vec<OverlayBlock> {
        let sizes = share_font_sizes(
            &blocks
                .iter()
                .map(|b| b.metrics.font_size)
                .collect::<Vec<_>>(),
        );
        let target_fonts = font_chain(target, settings);
        let mut fitter = BlockFitter::new(measurer, width as f64, height as f64);
        let mut used = HashMap::new();
        let mut fit = |analyzed: &AnalyzedBlock, size: f64, text: &str, fonts: &str, ruby: bool| {
            let key = FitKey {
                block: analyzed.clone(),
                size,
                text: text.to_owned(),
                fonts: fonts.to_owned(),
                ruby,
            };
            let layout = self.cache.get(&key).cloned().unwrap_or_else(|| {
                fitter.fit(&analyzed.block, &analyzed.metrics, size, text, fonts, ruby)
            });
            used.insert(key, layout.clone());
            layout
        };
        let result = blocks
            .iter()
            .zip(sizes)
            .map(|(analyzed, size)| {
                let block = &analyzed.block;
                let translation = block.translation.as_deref().map(|translation| {
                    fit(
                        analyzed,
                        size,
                        translation,
                        matched(&block.translation_font, &target_fonts),
                        scripts::needs_furigana(target, translation),
                    )
                });
                let original = fit(
                    analyzed,
                    size,
                    &block.text,
                    matched(&block.font, &font_chain(&block.language, settings)),
                    scripts::needs_furigana(&block.language, &block.text),
                );
                OverlayBlock {
                    translation,
                    original,
                }
            })
            .collect();
        self.cache = used;
        result
    }
}

/// A font Claude matched to the text replaces the chain configured for its language.
fn matched<'a>(font: &'a str, chain: &'a str) -> &'a str {
    if font.is_empty() { chain } else { font }
}

/// Everything a fit depends on. Hashing leaves out the floating-point parts.
#[derive(Debug, PartialEq)]
struct FitKey {
    block: AnalyzedBlock,
    size: f64,
    text: String,
    fonts: String,
    ruby: bool,
}

impl Eq for FitKey {}

impl Hash for FitKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.text.hash(state);
        self.fonts.hash(state);
        self.ruby.hash(state);
    }
}
