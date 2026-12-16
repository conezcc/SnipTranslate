use crate::analyzer::BlockMetrics;
use crate::output::RecognizedBlock;
use crate::pixels::Rgb;
use crate::rect::RectD;

use super::{LineSpan, TextMeasurer, TextStyle};

const PLAIN_ADVANCE: f64 = 1.15;
const RUBY_ADVANCE: f64 = 1.6;
const SINGLE_LINE_ADVANCE: f64 = 1.3;
const GLYPH_HALF_HEIGHT: f64 = 0.6;
const COVER_PADDING: f64 = 0.15;

/// One block of overlay text in image pixel coordinates. Line i is centered on line_center(i).
#[derive(Clone, Debug, PartialEq)]
pub struct BlockLayout {
    /// The area the overlay paints over.
    pub cover: RectD,
    pub text: String,
    pub style: TextStyle,
    pub lines: Vec<LineSpan>,
    pub left: f64,
    pub first_line_center: f64,
    pub line_advance: f64,
    /// Room above each line is kept for readings.
    pub reserves_ruby: bool,
    pub background: Rgb,
    pub foreground: Rgb,
}

impl BlockLayout {
    /// Size of readings relative to the font size.
    pub const RUBY_SCALE: f64 = 0.5;

    pub fn line_center(&self, index: usize) -> f64 {
        self.first_line_center + index as f64 * self.line_advance
    }
}

/// Fits text into the place of a block in an image of the given size.
pub struct BlockFitter<'a> {
    measurer: &'a mut dyn TextMeasurer,
    image_width: f64,
    image_height: f64,
}

impl<'a> BlockFitter<'a> {
    pub const MIN_SHRINK: f64 = 0.6;
    pub const MIN_FONT_SIZE: f64 = 8.0;

    pub fn new(measurer: &'a mut dyn TextMeasurer, image_width: f64, image_height: f64) -> Self {
        BlockFitter {
            measurer,
            image_width,
            image_height,
        }
    }

    /// Wraps the text at the font size within the width of the glyphs, then within the free space on their right,
    /// and shrinks the font, down to a limit, only when the lines still do not fit. Ruby moves the text down as far
    /// as the readings do not fit into the free space above. At the bottom of the image the text moves up into that
    /// space.
    pub fn fit(
        &mut self,
        block: &RecognizedBlock,
        metrics: &BlockMetrics,
        font_size: f64,
        text: &str,
        font_family: &str,
        ruby: bool,
    ) -> BlockLayout {
        let line_count = if metrics.bands.is_empty() {
            block.lines
        } else {
            metrics.bands.len()
        };
        let min_advance = if ruby { RUBY_ADVANCE } else { PLAIN_ADVANCE };
        let pitch = metrics
            .line_pitch
            .unwrap_or(font_size * SINGLE_LINE_ADVANCE);
        let advance = |size: f64| (pitch * size / font_size).max(size * min_advance);
        let available = (line_count as f64 * pitch).max(advance(font_size)) + pitch * 0.04;
        let ink = metrics.ink_box;
        let ruby_room = if ruby {
            BlockLayout::RUBY_SCALE * 1.1
        } else {
            0.0
        };
        let above = |size: f64| size * (GLYPH_HALF_HEIGHT + ruby_room);
        let below = |lines: usize, size: f64| {
            (lines as f64 - 1.0) * advance(size) + size * GLYPH_HALF_HEIGHT
        };
        // The center of the first line.
        let place = |lines: usize, size: f64| {
            let first_band_height = metrics
                .bands
                .first()
                .map_or(size * 0.8, |band| band.height() as f64);
            let mut center = ink.y + first_band_height * size / font_size / 2.0;
            let highest = metrics.free_top + above(size);
            if ruby {
                center = center.max(highest);
            }
            center.min((self.image_height - below(lines, size)).max(highest))
        };
        let fits = |lines: usize, size: f64| {
            lines as f64 * advance(size) <= available
                && place(lines, size) <= self.image_height - below(lines, size)
        };

        let narrow = ink.width * 1.02 + 1.0;
        let wide = narrow.max(metrics.free_right.min(self.image_width) - ink.x);
        let mut style = TextStyle {
            font_family: font_family.to_owned(),
            font_size,
            bold: block.bold,
        };
        let mut lines = self.measurer.wrap(text, &style, narrow);
        if !fits(lines.len(), font_size) {
            lines = self.measurer.wrap(text, &style, wide);
        }
        if !fits(lines.len(), font_size) {
            let mut low = font_size.min(Self::MIN_FONT_SIZE.max(font_size * Self::MIN_SHRINK));
            let mut high = font_size;
            style.font_size = low;
            lines = self.measurer.wrap(text, &style, wide);
            for _ in 0..7 {
                if !fits(lines.len(), low) {
                    break;
                }
                let middle = (low + high) / 2.0;
                let candidate_style = TextStyle {
                    font_size: middle,
                    ..style.clone()
                };
                let candidate = self.measurer.wrap(text, &candidate_style, wide);
                if fits(candidate.len(), middle) {
                    low = middle;
                    style = candidate_style;
                    lines = candidate;
                } else {
                    high = middle;
                }
            }
        }

        let size = style.font_size;
        // Text that is still too long covers what is above it rather than leaving the image.
        let first_center = place(lines.len(), size)
            .min((self.image_height - below(lines.len(), size)).max(above(size)));
        let text_top = first_center - above(size);
        let text_bottom = first_center + below(lines.len(), size);
        let text_right = ink.x + lines.iter().map(|l| l.width).fold(0.0, f64::max);
        let pad = (font_size * COVER_PADDING).max(1.0);
        let cover = RectD::from_edges(
            ink.x - pad,
            (ink.y - pad).min(text_top),
            ink.right().max(text_right) + pad,
            (ink.bottom() + pad).max(text_bottom),
        )
        .intersect(RectD::new(0.0, 0.0, self.image_width, self.image_height));
        BlockLayout {
            cover,
            text: text.to_owned(),
            style,
            lines,
            left: ink.x,
            first_line_center: first_center,
            line_advance: advance(size),
            reserves_ruby: ruby,
            background: metrics.background,
            foreground: metrics.foreground,
        }
    }
}
