use std::rc::Rc;

use glyphon::{Buffer, Color, Cursor, TextArea, TextBounds};
use sniptranslate_core::furigana::RubySpan;
use sniptranslate_core::layout::BlockLayout;
use sniptranslate_core::scripts;

use crate::render::{Layer, Quad};
use crate::text;

const LATIN_BASELINE_BELOW_CENTER: f64 = 0.27;
const CJK_BASELINE_BELOW_CENTER: f64 = 0.36;
const RUBY_BASELINE_ABOVE_BASELINE: f64 = 0.95;
pub const ACCENT: [u8; 3] = [0x2F, 0x86, 0xF6];
const SELECTION_ALPHA: u8 = 97;
const RAISED_ALPHA: u8 = 20;

/// A position in the overlay text. Blocks are numbered in reading order, so a selection is one continuous range
/// across blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TextPosition {
    pub block: usize,
    pub offset: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: TextPosition,
    pub focus: TextPosition,
}

impl Selection {
    fn ordered(&self) -> (TextPosition, TextPosition) {
        (self.anchor.min(self.focus), self.anchor.max(self.focus))
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.focus
    }

    /// The selected byte range inside one block, or none when the block is outside the selection.
    pub fn range_in(&self, block: usize, length: usize) -> Option<(usize, usize)> {
        let (start, end) = self.ordered();
        if block < start.block || block > end.block {
            return None;
        }
        let from = if block == start.block {
            start.offset
        } else {
            0
        };
        let to = if block == end.block {
            end.offset
        } else {
            length
        };
        (from < to).then_some((from, to))
    }
}

/// A shaped line whose origin lies at the image point.
struct Placed {
    buffer: Buffer,
    left: f64,
    top: f64,
}

impl Placed {
    fn new(buffer: Buffer, left: f64, baseline: f64) -> Placed {
        let line_y = buffer.layout_runs().next().map_or(0.0, |run| run.line_y);
        Placed {
            buffer,
            left,
            top: baseline - line_y as f64,
        }
    }

    fn width(&self) -> f64 {
        self.buffer
            .layout_runs()
            .next()
            .map_or(0.0, |run| run.line_w) as f64
    }

    /// Left and right edge of the byte range, relative to the line origin.
    fn span(&self, from: usize, to: usize) -> Option<(f64, f64)> {
        let run = self.buffer.layout_runs().next()?;
        run.highlight(Cursor::new(0, from), Cursor::new(0, to))
            .map(|(x, w)| (x as f64, (x + w) as f64))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }

    fn area(&self, scale: f64, bounds: TextBounds, color: Color) -> TextArea<'_> {
        TextArea {
            buffer: &self.buffer,
            left: (self.left * scale) as f32,
            top: (self.top * scale) as f32,
            scale: scale as f32,
            bounds,
            default_color: color,
            custom_glyphs: &[],
        }
    }
}

/// The shaped lines of one overlay block and its readings, in image pixels.
pub struct RenderedBlock {
    pub layout: BlockLayout,
    readings: Option<Rc<Vec<RubySpan>>>,
    lines: Vec<Placed>,
    ruby: Vec<Placed>,
}

impl RenderedBlock {
    fn new(layout: BlockLayout, readings: Option<Rc<Vec<RubySpan>>>) -> RenderedBlock {
        let style = &layout.style;
        let size = style.font_size;
        let mut fonts = text::fonts();
        let lines: Vec<Placed> = layout
            .lines
            .iter()
            .enumerate()
            .map(|(i, span)| {
                let text = &layout.text[span.start..span.start + span.len];
                let buffer = fonts.line(text, &style.font_family, style.bold, size as f32);
                let below = if scripts::cjk_fraction(text) >= 0.3 {
                    CJK_BASELINE_BELOW_CENTER
                } else {
                    LATIN_BASELINE_BELOW_CENTER
                };
                Placed::new(buffer, layout.left, layout.line_center(i) + below * size)
            })
            .collect();

        // A reading whose base text wraps onto the next line is split in proportion to the base characters.
        let mut ruby = Vec::new();
        for reading in readings.iter().flat_map(|r| r.iter()) {
            let reading_end = reading.start + reading.len;
            let base_chars = layout.text[reading.start..reading_end].chars().count();
            let reading_chars: Vec<char> = reading.reading.chars().collect();
            for (span, line) in layout.lines.iter().zip(&lines) {
                let start = reading.start.max(span.start);
                let end = reading_end.min(span.start + span.len);
                if start >= end {
                    continue;
                }
                let part = |offset: usize| {
                    let before = layout.text[reading.start..offset].chars().count();
                    (before as f64 / base_chars as f64 * reading_chars.len() as f64).round()
                        as usize
                };
                let (first, last) = (part(start), part(end));
                let Some((x0, x1)) = line.span(start - span.start, end - span.start) else {
                    continue;
                };
                if last <= first {
                    continue;
                }
                let text: String = reading_chars[first..last].iter().collect();
                let buffer = fonts.line(
                    &text,
                    &style.font_family,
                    false,
                    (size * BlockLayout::RUBY_SCALE) as f32,
                );
                let baseline = line.top
                    + line.buffer.layout_runs().next().map_or(0.0, |r| r.line_y) as f64
                    - size * RUBY_BASELINE_ABOVE_BASELINE;
                let mut placed = Placed::new(buffer, 0.0, baseline);
                placed.left = line.left + (x0 + x1) / 2.0 - placed.width() / 2.0;
                ruby.push(placed);
            }
        }
        RenderedBlock {
            layout,
            readings,
            lines,
            ruby,
        }
    }

    fn contains(&self, x: f64, y: f64) -> bool {
        self.layout.cover.contains(x, y)
    }

    /// The text offset nearest to the image point.
    fn offset_at(&self, x: f64, y: f64) -> usize {
        let Some(index) = (0..self.lines.len()).min_by(|&a, &b| {
            let distance = |i: usize| (y - self.layout.line_center(i)).abs();
            distance(a).total_cmp(&distance(b))
        }) else {
            return 0;
        };
        let line = &self.lines[index];
        let span = &self.layout.lines[index];
        let line_y = line.buffer.layout_runs().next().map_or(0.0, |r| r.line_y);
        let hit = line
            .buffer
            .hit((x - line.left) as f32, line_y)
            .map_or(if x < line.left { 0 } else { span.len }, |c| c.index);
        span.start + hit.min(span.len)
    }

    fn layer(
        &self,
        scale: f64,
        selected: Option<(usize, usize)>,
        show_ruby: bool,
        raised: bool,
    ) -> Layer<'_> {
        let cover = self.layout.cover;
        let [r, g, b] = [
            self.layout.background.r,
            self.layout.background.g,
            self.layout.background.b,
        ];
        let mut layer = Layer::default();
        let clip = |x: f64, y: f64, w: f64, h: f64| {
            let left = x.max(cover.x);
            let top = y.max(cover.y);
            let right = (x + w).min(cover.right());
            let bottom = (y + h).min(cover.bottom());
            Quad::new(
                left * scale,
                top * scale,
                (right - left).max(0.0) * scale,
                (bottom - top).max(0.0) * scale,
                [ACCENT[0], ACCENT[1], ACCENT[2], SELECTION_ALPHA],
            )
        };
        layer.quads.push(Quad::new(
            cover.x * scale,
            cover.y * scale,
            cover.width * scale,
            cover.height * scale,
            [r, g, b, 255],
        ));
        if raised {
            let mut tint = layer.quads[0];
            tint.color = [ACCENT[0], ACCENT[1], ACCENT[2], RAISED_ALPHA].map(|c| c as f32 / 255.0);
            layer.quads.push(tint);
        }
        if let Some((from, to)) = selected {
            for (span, line) in self.layout.lines.iter().zip(&self.lines) {
                let start = from.max(span.start);
                let end = to.min(span.start + span.len);
                if start >= end {
                    continue;
                }
                let run = line.buffer.layout_runs().next();
                if let (Some((x0, x1)), Some(run)) =
                    (line.span(start - span.start, end - span.start), run)
                {
                    layer.quads.push(clip(
                        line.left + x0,
                        line.top + run.line_top as f64,
                        x1 - x0,
                        run.line_height as f64,
                    ));
                }
            }
        }
        let bounds = TextBounds {
            left: (cover.x * scale).floor() as i32,
            top: (cover.y * scale).floor() as i32,
            right: (cover.right() * scale).ceil() as i32,
            bottom: (cover.bottom() * scale).ceil() as i32,
        };
        let fg = self.layout.foreground;
        let color = Color::rgb(fg.r, fg.g, fg.b);
        let ruby = if show_ruby { &self.ruby[..] } else { &[] };
        layer.texts = self
            .lines
            .iter()
            .chain(ruby)
            .map(|line| line.area(scale, bounds, color))
            .collect();
        layer
    }
}

/// The visible overlay blocks in reading order.
#[derive(Default)]
pub struct Document {
    blocks: Vec<Rc<RenderedBlock>>,
}

impl Document {
    /// Builds the document, reusing the blocks of the previous one whose layout and readings did not change.
    pub fn build<'a>(
        previous: &Document,
        layouts: impl Iterator<Item = &'a BlockLayout>,
        readings: impl Fn(&str) -> Option<Rc<Vec<RubySpan>>>,
    ) -> Document {
        let blocks = layouts
            .map(|layout| {
                let readings = readings(&layout.text);
                previous
                    .blocks
                    .iter()
                    .find(|b| {
                        b.layout == *layout
                            && match (&b.readings, &readings) {
                                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                                (a, b) => a.is_none() && b.is_none(),
                            }
                    })
                    .cloned()
                    .unwrap_or_else(|| Rc::new(RenderedBlock::new(layout.clone(), readings)))
            })
            .collect();
        Document { blocks }
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn block_at(&self, x: f64, y: f64, raised: Option<usize>) -> Option<usize> {
        if let Some(top) = raised.filter(|&i| i < self.len() && self.blocks[i].contains(x, y)) {
            return Some(top);
        }
        (0..self.len())
            .rev()
            .find(|&i| self.blocks[i].contains(x, y))
    }

    /// The text position at the image point; with nearest, the block nearest to a point outside every block.
    pub fn position_at(
        &self,
        x: f64,
        y: f64,
        raised: Option<usize>,
        nearest: bool,
    ) -> Option<TextPosition> {
        let block = self.block_at(x, y, raised).or_else(|| {
            nearest
                .then(|| {
                    (0..self.len()).min_by(|&a, &b| {
                        let distance = |i: usize| {
                            let c = self.blocks[i].layout.cover;
                            let dx = (c.x - x).max(x - c.right()).max(0.0);
                            let dy = (c.y - y).max(y - c.bottom()).max(0.0);
                            dx * dx + dy * dy
                        };
                        distance(a).total_cmp(&distance(b))
                    })
                })
                .flatten()
        })?;
        Some(TextPosition {
            block,
            offset: self.blocks[block].offset_at(x, y),
        })
    }

    pub fn select_all(&self) -> Option<Selection> {
        let last = self.blocks.last()?;
        Some(Selection {
            anchor: TextPosition {
                block: 0,
                offset: 0,
            },
            focus: TextPosition {
                block: self.len() - 1,
                offset: last.layout.text.len(),
            },
        })
    }

    /// The selected text in reading order, one block per line; all of it without a selection.
    pub fn copy_text(&self, selection: Option<&Selection>) -> String {
        let selection = selection
            .filter(|s| !s.is_empty())
            .copied()
            .or_else(|| self.select_all());
        let Some(selection) = selection else {
            return String::new();
        };
        self.blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| {
                let text = &b.layout.text;
                selection
                    .range_in(i, text.len())
                    .map(|(from, to)| &text[from..to])
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The layers that draw the blocks at the scale, the raised block last.
    pub fn layers(
        &self,
        scale: f64,
        selection: Option<&Selection>,
        raised: Option<usize>,
        show_ruby: bool,
    ) -> Vec<Layer<'_>> {
        let order = (0..self.len())
            .filter(|&i| Some(i) != raised)
            .chain(raised.filter(|&i| i < self.len()));
        order
            .map(|i| {
                let block = &self.blocks[i];
                let selected = selection.and_then(|s| s.range_in(i, block.layout.text.len()));
                block.layer(scale, selected, show_ruby, Some(i) == raised)
            })
            .collect()
    }
}
