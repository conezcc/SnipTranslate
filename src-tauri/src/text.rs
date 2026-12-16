use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use sniptranslate_core::layout::{LineSpan, TextMeasurer, TextStyle};

use glyphon::cosmic_text::{
    Attrs, Buffer, Family, Font, FontSystem, Metrics, Shaping, Weight, Wrap, fontdb,
};

/// Line height of shaped text relative to its font size. It only sets the height of selection highlights, since
/// every line is placed by its baseline.
const LINE_HEIGHT: f32 = 1.25;

/// The installed fonts, shared by every pin. Layout runs on worker threads and drawing on the window thread, each
/// holding the lock for one piece of text at a time.
pub struct Fonts {
    pub system: FontSystem,
    faces: HashMap<(String, bool), Option<Arc<Font>>>,
}

static FONTS: LazyLock<Mutex<Fonts>> = LazyLock::new(|| {
    Mutex::new(Fonts {
        system: FontSystem::new(),
        faces: HashMap::new(),
    })
});

pub fn fonts() -> MutexGuard<'static, Fonts> {
    FONTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Family names of the installed fonts, sorted.
pub fn installed_families() -> Vec<String> {
    let fonts = fonts();
    let mut names: Vec<String> = fonts
        .system
        .db()
        .faces()
        .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
        .collect();
    names.sort_unstable_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

fn weight(bold: bool) -> Weight {
    if bold { Weight::BOLD } else { Weight::NORMAL }
}

impl Fonts {
    fn face(&mut self, family: &str, bold: bool) -> Option<Arc<Font>> {
        let key = (family.to_owned(), bold);
        if let Some(face) = self.faces.get(&key) {
            return face.clone();
        }
        let query = fontdb::Query {
            families: &[fontdb::Family::Name(family)],
            weight: weight(bold),
            ..Default::default()
        };
        let face = self
            .system
            .db()
            .query(&query)
            .and_then(|id| self.system.get_font(id, weight(bold)));
        self.faces.insert(key, face.clone());
        face
    }

    /// Splits the text into runs, each in the first font of the comma-separated chain that has its characters.
    /// Characters no font of the chain has go to the first font, whose own fallback then finds a font for them.
    fn runs(&mut self, text: &str, chain: &str, bold: bool) -> Vec<(Range<usize>, usize)> {
        let families: Vec<&str> = chain
            .split(',')
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .collect();
        let faces: Vec<Option<Arc<Font>>> = families.iter().map(|f| self.face(f, bold)).collect();
        let mut runs: Vec<(Range<usize>, usize)> = Vec::new();
        for (start, ch) in text.char_indices() {
            let index = faces
                .iter()
                .position(|face| {
                    face.as_ref()
                        .is_some_and(|f| f.as_swash().charmap().map(ch) != 0)
                })
                .unwrap_or(0);
            let end = start + ch.len_utf8();
            match runs.last_mut() {
                Some((range, last)) if *last == index || ch.is_whitespace() => range.end = end,
                _ => runs.push((start..end, index)),
            }
        }
        runs
    }

    fn set_text(&mut self, buffer: &mut Buffer, text: &str, chain: &str, bold: bool) {
        let families: Vec<String> = chain
            .split(',')
            .map(|f| f.trim().to_owned())
            .filter(|f| !f.is_empty())
            .collect();
        let runs = self.runs(text, chain, bold);
        let attrs = |index: usize| {
            let family = families
                .get(index)
                .map_or(Family::SansSerif, |name| Family::Name(name));
            Attrs::new().family(family).weight(weight(bold))
        };
        buffer.set_rich_text(
            runs.iter()
                .map(|(range, index)| (&text[range.clone()], attrs(*index))),
            &attrs(0),
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut self.system, false);
    }

    /// Shapes one line of text without wrapping.
    pub fn line(&mut self, text: &str, chain: &str, bold: bool, size: f32) -> Buffer {
        let mut buffer = Buffer::new(&mut self.system, Metrics::new(size, size * LINE_HEIGHT));
        buffer.set_wrap(Wrap::None);
        self.set_text(&mut buffer, text, chain, bold);
        buffer
    }

    /// Shapes text wrapped to the width.
    pub fn paragraph(
        &mut self,
        text: &str,
        chain: &str,
        bold: bool,
        size: f32,
        width: f32,
    ) -> Buffer {
        let mut buffer = Buffer::new(&mut self.system, Metrics::new(size, size * LINE_HEIGHT));
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_size(Some(width), None);
        self.set_text(&mut buffer, text, chain, bold);
        buffer
    }

    /// Breaks the text into lines no wider than the width where possible, as byte ranges with their widths. A line
    /// break always breaks and belongs to no line.
    pub fn wrap(
        &mut self,
        text: &str,
        chain: &str,
        bold: bool,
        size: f32,
        width: f32,
    ) -> Vec<(Range<usize>, f32)> {
        let buffer = self.paragraph(text, chain, bold, size, width);
        let mut paragraphs = Vec::new();
        let mut offset = 0;
        for paragraph in text.split('\n') {
            paragraphs.push(offset);
            offset += paragraph.len() + 1;
        }
        buffer
            .layout_runs()
            .map(|run| {
                let base = paragraphs[run.line_i];
                let start = run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
                let end = run.glyphs.iter().map(|g| g.end).max().unwrap_or(0);
                (base + start..base + end.max(start), run.line_w)
            })
            .collect()
    }
}

/// Measures overlay text with the installed fonts, the same way it is drawn.
pub struct Measurer;

impl TextMeasurer for Measurer {
    fn wrap(&mut self, text: &str, style: &TextStyle, max_width: f64) -> Vec<LineSpan> {
        fonts()
            .wrap(
                text,
                &style.font_family,
                style.bold,
                style.font_size as f32,
                max_width as f32,
            )
            .into_iter()
            .map(|(range, width)| LineSpan {
                start: range.start,
                len: range.len(),
                width: width as f64,
            })
            .collect()
    }
}
