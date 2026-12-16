use std::collections::HashMap;
use std::ops::Range;

use crate::output::RecognizedBlock;
use crate::pixels::{Pixels, Rgb};
use crate::rect::RectD;
use crate::scripts;

const MIN_CONTRAST: i32 = 24;
const INK_THRESHOLD: f64 = 0.4;
const FAINT_INK: f64 = 0.08;
const LATIN_ASCENDER: f64 = 0.75;
const LATIN_CAPITAL: f64 = 0.7;
const LATIN_DESCENDER: f64 = 0.21;
const LATIN_X_HEIGHT: f64 = 0.52;
const CJK_INK_HEIGHT: f64 = 0.95;
// Full-width commas and periods sit lower than ideographs, so lines with them have taller ink.
const CJK_PUNCTUATED_INK_HEIGHT: f64 = 1.0;
const LOW_CJK_PUNCTUATION: [char; 6] = [
    '\u{3001}', '\u{3002}', '\u{FF0C}', '\u{FF0E}', '\u{FF1A}', '\u{FF1B}',
];
const MERGE_GAP_EM: f64 = 0.15;
const MIN_BAND_PITCH: f64 = 0.4;
const MAX_BAND_PITCH: f64 = 1.3;
const MERGE_HEIGHT_RATIO: f64 = 0.5;
// The part of a line that the model's box covers at least when the line belongs to the block.
const MIN_COVERED: f64 = 0.2;

/// The rows of one line of text. ink_height measures anti-aliased edge rows by their coverage, so it is finer than
/// whole pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineBand {
    pub top: i32,
    pub bottom: i32,
    pub ink_height: f64,
}

impl LineBand {
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub fn center(&self) -> f64 {
        (self.top + self.bottom) as f64 / 2.0
    }
}

/// What the pixels say about a recognized block: where its glyphs are, their colors and their real font size.
/// free_right and free_top bound the blank space right of and above the glyphs.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockMetrics {
    pub ink_box: RectD,
    pub background: Rgb,
    pub foreground: Rgb,
    pub bands: Vec<LineBand>,
    pub font_size: f64,
    /// Distance between the tops of consecutive lines, None for a single line.
    pub line_pitch: Option<f64>,
    pub free_right: f64,
    pub free_top: f64,
}

pub fn analyze(image: &Pixels, block: &RecognizedBlock) -> BlockMetrics {
    let (width, height) = (image.width as i32, image.height as i32);
    let lines = block.lines.max(1);
    let bounds = block.bounds;
    let x0 = (bounds.x.floor() as i32).clamp(0, width - 1);
    let y0 = (bounds.y.floor() as i32).clamp(0, height - 1);
    let x1 = (bounds.right().ceil() as i32).clamp(x0 + 1, width);
    let y1 = (bounds.bottom().ceil() as i32).clamp(y0 + 1, height);
    let line_guess = (y1 - y0) as f64 / lines as f64;
    let margin = ((line_guess * 0.35).round_ties_even() as i32).clamp(2, 48);
    let mut region = Region {
        x0: (x0 - margin).max(0),
        y0: (y0 - margin).max(0),
        x1: (x1 + margin).min(width),
        y1: (y1 + margin).min(height),
    };

    let background = dominant_border_color(image, &region);
    let scan = Scan { image, background };
    let contrast = scan.high_percentile_distance(&region);
    if contrast < MIN_CONTRAST {
        return fallback(block, background);
    }
    let threshold = 16.max((contrast as f64 * INK_THRESHOLD) as i32);

    let columns = region.x0.max(x0 - margin / 2)..region.x1.min(x1 + margin / 2);
    let row_strength = |y| scan.row_strength(y, columns.clone(), contrast);
    // The box can cut through a line of text; the region then grows to the next row without ink.
    let reach = line_guess.ceil() as i32;
    let blank = |y: &i32| !(0..height).contains(y) || row_strength(*y) <= INK_THRESHOLD;
    if let Some(y) = (0..=reach).map(|d| region.y0 - d).find(blank) {
        region.y0 = y.max(0);
    }
    if let Some(y) = (0..=reach).map(|d| region.y1 - 1 + d).find(blank) {
        region.y1 = (y + 1).min(height);
    }

    let strength: Vec<f64> = (region.y0..region.y1).map(row_strength).collect();
    let mut bands = find_bands(&strength, region.y0);
    let keep_top = y0 as f64 - margin as f64 * 0.5;
    let keep_bottom = y1 as f64 + margin as f64 * 0.5;
    bands.retain(|b| {
        let covered = (b.bottom.min(y1) - b.top.max(y0)) as f64 / b.height() as f64;
        b.center() >= keep_top && b.center() <= keep_bottom || covered >= MIN_COVERED
    });
    let Some(tallest) = bands.iter().map(LineBand::height).max() else {
        return fallback(block, background);
    };
    merge_small_gaps(
        &mut bands,
        (MERGE_GAP_EM * tallest as f64 / ink_height_ratio(&block.text)).max(1.0),
    );
    for band in &mut bands {
        band.ink_height = ink_height(&strength, region.y0, band);
    }

    let ink_top = bands[0].top;
    let ink_bottom = bands[bands.len() - 1].bottom;
    let (ink_left, ink_right) = scan.horizontal_extent(&region, ink_top, ink_bottom, threshold);
    let ink = Region {
        x0: ink_left,
        y0: ink_top,
        x1: ink_right,
        y1: ink_bottom,
    };
    let foreground = scan.average_ink_color(&ink, (contrast as f64 * 0.75) as i32);
    let pitch = (bands.len() >= 2)
        .then(|| (bands[bands.len() - 1].top - bands[0].top) as f64 / (bands.len() - 1) as f64);
    let font_size = match pitch {
        Some(pitch) => estimate_font_size(&bands, &block.text, pitch, 0.7),
        None => estimate_font_size(
            &bands,
            &block.text,
            line_guess,
            if lines == 1 { 0.8 } else { 0.7 },
        ),
    };
    let free_threshold = 12.max(threshold / 2);
    BlockMetrics {
        ink_box: RectD::from_edges(
            ink_left as f64,
            ink_top as f64,
            ink_right as f64,
            ink_bottom as f64,
        ),
        background,
        foreground,
        free_right: scan.free_right(&ink, free_threshold, (font_size * 0.4).max(2.0)),
        free_top: scan.free_top(&ink, free_threshold, (font_size * 0.1).max(1.0), font_size),
        bands,
        font_size,
        line_pitch: pitch,
    }
}

/// Ink height of a line relative to the font size, from which glyph shapes the line contains.
pub fn ink_height_ratio(text: &str) -> f64 {
    if scripts::cjk_fraction(text) >= 0.3 {
        return if text.contains(LOW_CJK_PUNCTUATION) {
            CJK_PUNCTUATED_INK_HEIGHT
        } else {
            CJK_INK_HEIGHT
        };
    }
    let mut top: f64 = 0.0;
    let mut bottom: f64 = 0.0;
    for c in text.chars() {
        top = top.max(match c {
            'b' | 'd' | 'f' | 'h' | 'k' | 'l' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '/' => {
                LATIN_ASCENDER
            }
            'i' | 'j' | '!' | '?' | '\'' | '"' => LATIN_CAPITAL,
            _ if c.is_uppercase() || c.is_numeric() => LATIN_CAPITAL,
            't' => 0.61,
            _ if c.is_alphabetic() => LATIN_X_HEIGHT,
            _ => 0.0,
        });
        bottom = bottom.max(match c {
            'g' | 'j' | 'p' | 'q' | 'y' | '(' | ')' | '[' | ']' | '{' | '}' | '|' => {
                LATIN_DESCENDER
            }
            ',' | ';' => 0.12,
            _ => 0.0,
        });
    }
    if top > 0.0 {
        top + bottom
    } else {
        LATIN_CAPITAL
    }
}

/// Pixel bounds with exclusive right and bottom edges.
struct Region {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

fn fallback(block: &RecognizedBlock, background: Rgb) -> BlockMetrics {
    let lines = block.lines.max(1);
    let bounds = block.bounds;
    let foreground = if background.luminance() > 0.5 {
        Rgb::new(0, 0, 0)
    } else {
        Rgb::new(255, 255, 255)
    };
    BlockMetrics {
        ink_box: bounds,
        background,
        foreground,
        bands: Vec::new(),
        font_size: bounds.height / lines as f64 / 1.25,
        line_pitch: (lines >= 2).then(|| bounds.height / lines as f64),
        free_right: bounds.right(),
        free_top: bounds.y,
    }
}

/// A band is a line of text only when it is 0.4 to 1.3 line pitches high; otherwise the pitch tells the size, with
/// fallback_ratio font sizes per pitch.
fn estimate_font_size(bands: &[LineBand], text: &str, pitch: f64, fallback_ratio: f64) -> f64 {
    let mut heights: Vec<f64> = bands.iter().map(|b| b.ink_height).collect();
    heights.sort_by(f64::total_cmp);
    let height = if heights.len() <= 2 {
        heights[heights.len() - 1]
    } else {
        heights[(0.75 * (heights.len() - 1) as f64).floor() as usize]
    };
    if height >= pitch * MIN_BAND_PITCH && height <= pitch * MAX_BAND_PITCH {
        height / ink_height_ratio(text)
    } else {
        pitch * fallback_ratio
    }
}

/// The average of the most common quantized color along the region border; the first of equally common colors wins.
fn dominant_border_color(image: &Pixels, region: &Region) -> Rgb {
    #[derive(Default)]
    struct Bucket {
        count: u32,
        r: u32,
        g: u32,
        b: u32,
    }
    let mut index = HashMap::new();
    let mut buckets: Vec<Bucket> = Vec::new();
    let mut add = |x: i32, y: i32| {
        let c = image.pixel(x as u32, y as u32);
        let key = (c.r as u32 >> 3 << 10) | (c.g as u32 >> 3 << 5) | (c.b as u32 >> 3);
        let i = *index.entry(key).or_insert_with(|| {
            buckets.push(Bucket::default());
            buckets.len() - 1
        });
        let bucket = &mut buckets[i];
        bucket.count += 1;
        bucket.r += c.r as u32;
        bucket.g += c.g as u32;
        bucket.b += c.b as u32;
    };
    for x in region.x0..region.x1 {
        add(x, region.y0);
        add(x, region.y1 - 1);
    }
    for y in region.y0..region.y1 {
        add(region.x0, y);
        add(region.x1 - 1, y);
    }
    let best = buckets
        .iter()
        .rev()
        .max_by_key(|b| b.count)
        .expect("the region is not empty");
    Rgb::new(
        (best.r / best.count) as u8,
        (best.g / best.count) as u8,
        (best.b / best.count) as u8,
    )
}

fn find_bands(strength: &[f64], top: i32) -> Vec<LineBand> {
    let mut bands = Vec::new();
    let mut start = None;
    for i in 0..=strength.len() {
        let ink = i < strength.len() && strength[i] > INK_THRESHOLD;
        match start {
            None if ink => start = Some(i),
            Some(s) if !ink => {
                bands.push(LineBand {
                    top: top + s as i32,
                    bottom: top + i as i32,
                    ink_height: (i - s) as f64,
                });
                start = None;
            }
            _ => {}
        }
    }
    bands
}

/// Joins dots and accents to the line they belong to. Two lines stay separate even when they are set tightly or the
/// model reports fewer lines than there are, since a dot or an accent is far lower than a line.
fn merge_small_gaps(bands: &mut Vec<LineBand>, max_gap: f64) {
    for i in (1..bands.len()).rev() {
        let (upper, lower) = (bands[i - 1], bands[i]);
        let lower_height = upper.height().min(lower.height()) as f64;
        let higher_height = upper.height().max(lower.height()) as f64;
        if (lower.top - upper.bottom) as f64 <= max_gap
            && lower_height < MERGE_HEIGHT_RATIO * higher_height
        {
            bands[i - 1] = LineBand {
                top: upper.top,
                bottom: lower.bottom,
                ink_height: (lower.bottom - upper.top) as f64,
            };
            bands.remove(i);
        }
    }
}

/// Rows count by their coverage, including faint rows just outside the band.
fn ink_height(strength: &[f64], top: i32, band: &LineBand) -> f64 {
    let rows = (band.top - 1).max(top)..(band.bottom + 1).min(top + strength.len() as i32);
    rows.map(|y| (y, strength[(y - top) as usize]))
        .filter(|&(y, s)| (y >= band.top && y < band.bottom) || s > FAINT_INK)
        .map(|(_, s)| s)
        .sum()
}

/// Reads distances of pixels from the background color.
struct Scan<'a> {
    image: &'a Pixels,
    background: Rgb,
}

impl Scan<'_> {
    fn color(&self, x: i32, y: i32) -> Rgb {
        self.image.pixel(x as u32, y as u32)
    }

    fn distance(&self, x: i32, y: i32) -> i32 {
        self.color(x, y).distance_to(self.background)
    }

    /// The distance from the background that only one in 500 pixels of the region exceeds.
    fn high_percentile_distance(&self, region: &Region) -> i32 {
        let mut histogram = [0usize; 256];
        let mut total = 0;
        for y in region.y0..region.y1 {
            for x in region.x0..region.x1 {
                histogram[self.distance(x, y) as usize] += 1;
                total += 1;
            }
        }
        let skip = total / 500;
        let mut seen = 0;
        for d in (1..256).rev() {
            seen += histogram[d];
            if seen > skip {
                return d as i32;
            }
        }
        0
    }

    /// Strongest ink of a row relative to the text contrast, from 0 (background) to 1 (full ink).
    fn row_strength(&self, y: i32, columns: Range<i32>, contrast: i32) -> f64 {
        let strongest = columns.map(|x| self.distance(x, y)).max().unwrap_or(0);
        (strongest as f64 / contrast as f64).min(1.0)
    }

    fn horizontal_extent(
        &self,
        region: &Region,
        top: i32,
        bottom: i32,
        threshold: i32,
    ) -> (i32, i32) {
        let mut left = region.x1;
        let mut right = region.x0;
        for y in top..bottom {
            for x in region.x0..region.x1 {
                if self.distance(x, y) > threshold {
                    left = left.min(x);
                    right = right.max(x + 1);
                }
            }
        }
        if left < right {
            (left, right)
        } else {
            (region.x0, region.x1)
        }
    }

    fn average_ink_color(&self, ink: &Region, min_distance: i32) -> Rgb {
        let (mut r, mut g, mut b, mut count) = (0u64, 0u64, 0u64, 0u64);
        for y in ink.y0..ink.y1 {
            for x in ink.x0..ink.x1 {
                let c = self.color(x, y);
                if c.distance_to(self.background) >= min_distance {
                    r += c.r as u64;
                    g += c.g as u64;
                    b += c.b as u64;
                    count += 1;
                }
            }
        }
        let average = |sum: u64| sum.checked_div(count).unwrap_or(0) as u8;
        Rgb::new(average(r), average(g), average(b))
    }

    /// Ends gap short of the next ink right of the glyphs, or of the image edge.
    fn free_right(&self, ink: &Region, threshold: i32, gap: f64) -> f64 {
        let width = self.image.width as i32;
        let start = width.min(ink.x1 + gap.ceil() as i32);
        for x in start..width {
            if (ink.y0..ink.y1).any(|y| self.distance(x, y) > threshold) {
                return (x as f64 - gap).max(ink.x1 as f64);
            }
        }
        (width as f64 - gap).max(ink.x1 as f64)
    }

    /// Looks up to limit above the glyphs; the rows next to them are skipped as anti-aliasing of the glyphs themselves.
    fn free_top(&self, ink: &Region, threshold: i32, gap: f64, limit: f64) -> f64 {
        let stop = (ink.y0 - limit.ceil() as i32).max(0);
        for y in (stop..=ink.y0 - 2).rev() {
            if (ink.x0..ink.x1).any(|x| self.distance(x, y) > threshold) {
                return (y as f64 + 1.0 + gap).min(ink.y0 as f64);
            }
        }
        stop as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::assert_near;

    const PAPER: Rgb = Rgb::new(250, 248, 240);
    const INK: Rgb = Rgb::new(30, 40, 90);

    fn canvas(
        width: u32,
        height: u32,
        background: Rgb,
        rects: &[(u32, u32, u32, u32, Rgb)],
    ) -> Pixels {
        let mut rgba = vec![0; (width * height * 4) as usize];
        let mut paint = |x0: u32, y0: u32, w: u32, h: u32, c: Rgb| {
            for y in y0..y0 + h {
                for x in x0..x0 + w {
                    let i = ((y * width + x) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&[c.r, c.g, c.b, 255]);
                }
            }
        };
        paint(0, 0, width, height, background);
        for &(x, y, w, h, c) in rects {
            paint(x, y, w, h, c);
        }
        Pixels {
            width,
            height,
            rgba,
        }
    }

    fn block(x: f64, y: f64, width: f64, height: f64, lines: usize, text: &str) -> RecognizedBlock {
        RecognizedBlock {
            bounds: RectD::new(x, y, width, height),
            lines,
            bold: false,
            language: "English".to_owned(),
            text: text.to_owned(),
            translation: None,
            font: String::new(),
            translation_font: String::new(),
        }
    }

    fn band(top: i32, bottom: i32, ink_height: f64) -> LineBand {
        LineBand {
            top,
            bottom,
            ink_height,
        }
    }

    #[test]
    fn finds_lines_colors_and_tight_box() {
        let image = canvas(
            300,
            120,
            PAPER,
            &[(10, 20, 140, 16, INK), (10, 44, 90, 16, INK)],
        );
        let block = block(7.0, 17.0, 146.0, 46.0, 2, "Hold up\nagain");

        let metrics = analyze(&image, &block);

        assert_eq!(metrics.bands, [band(20, 36, 16.0), band(44, 60, 16.0)]);
        assert_eq!(metrics.ink_box, RectD::new(10.0, 20.0, 140.0, 40.0));
        assert_eq!(metrics.background, PAPER);
        assert_eq!(metrics.foreground, INK);
        assert_eq!(metrics.line_pitch, Some(24.0));
        assert_near(
            metrics.font_size,
            16.0 / ink_height_ratio(&block.text),
            1e-6,
        );
    }

    // Code editors set lines a couple of pixels apart; such lines must not join into one band twice as high, while a
    // dot that close still joins its line.
    #[test]
    fn tight_lines_stay_apart_and_dots_join_their_line() {
        let image = canvas(
            400,
            120,
            PAPER,
            &[
                (10, 20, 300, 16, INK),
                (10, 38, 280, 16, INK),
                (60, 60, 4, 3, INK),
                (10, 65, 200, 16, INK),
            ],
        );
        let block = block(7.0, 17.0, 306.0, 66.0, 3, "Hold up\nagain\nlater");

        let metrics = analyze(&image, &block);

        let tops: Vec<i32> = metrics.bands.iter().map(|b| b.top).collect();
        assert_eq!(tops, [20, 38, 60]);
        assert_near(metrics.font_size, 16.0 / ink_height_ratio(&block.text), 0.5);
    }

    #[test]
    fn a_line_the_box_cuts_through_is_read_in_full() {
        let glyphs: Vec<_> = [30, 75]
            .into_iter()
            .flat_map(|top| (0..10).map(move |i| (10 + 30 * i, top, 14, 28, INK)))
            .collect();
        let image = canvas(400, 160, PAPER, &glyphs);
        for (box_top, lines, expected) in [
            (51.0, 1, vec![band(30, 58, 28.0)]),
            (12.0, 1, vec![band(30, 58, 28.0)]),
            (55.0, 1, vec![band(75, 103, 28.0)]),
            (50.0, 2, vec![band(30, 58, 28.0), band(75, 103, 28.0)]),
        ] {
            let box_height = if lines == 1 { 28.0 } else { 73.0 };
            let block = block(10.0, box_top, 300.0, box_height, lines, "HOLD");

            let metrics = analyze(&image, &block);

            assert_eq!(metrics.bands, expected, "{box_top}");
            assert_near(metrics.font_size, 28.0 / ink_height_ratio("HOLD"), 1e-6);
        }
    }

    #[test]
    fn ink_without_an_end_nearby_does_not_grow_the_region() {
        let image = canvas(400, 160, PAPER, &[(10, 0, 4, 160, INK)]);
        let block = block(10.0, 60.0, 300.0, 28.0, 1, "HOLD");

        let ink_box = analyze(&image, &block).ink_box;

        assert_eq!((ink_box.y, ink_box.bottom()), (50.0, 98.0));
    }

    #[test]
    fn free_space_on_the_right_ends_at_the_next_ink() {
        let image = canvas(
            400,
            80,
            PAPER,
            &[(10, 20, 100, 16, INK), (250, 10, 30, 40, INK)],
        );
        let block = block(10.0, 20.0, 100.0, 16.0, 1, "Hold");

        let free_right = analyze(&image, &block).free_right;

        assert!((235.0..=250.0).contains(&free_right), "{free_right}");
    }

    #[test]
    fn free_space_reaches_the_image_edge_when_nothing_is_in_the_way() {
        let image = canvas(
            400,
            80,
            PAPER,
            &[(10, 20, 100, 16, INK), (250, 50, 30, 20, INK)],
        );
        let block = block(10.0, 20.0, 100.0, 16.0, 1, "Hold");

        let free_right = analyze(&image, &block).free_right;

        assert!((380.0..=400.0).contains(&free_right), "{free_right}");
    }

    #[test]
    fn dots_and_accents_join_their_line() {
        let image = canvas(
            300,
            100,
            PAPER,
            &[
                (10, 20, 100, 3, INK),
                (10, 25, 100, 14, INK),
                (10, 50, 100, 17, INK),
            ],
        );
        let block = block(8.0, 18.0, 110.0, 52.0, 2, "Hold\nagain");

        let metrics = analyze(&image, &block);

        assert_eq!(metrics.bands, [band(20, 39, 17.0), band(50, 67, 17.0)]);
    }

    #[test]
    fn lines_stay_separate_when_the_model_reports_fewer() {
        let image = canvas(
            300,
            120,
            PAPER,
            &[(10, 20, 140, 16, INK), (10, 44, 90, 16, INK)],
        );
        let block = block(7.0, 17.0, 146.0, 46.0, 1, "Hold up again");

        let metrics = analyze(&image, &block);

        assert_eq!(metrics.bands, [band(20, 36, 16.0), band(44, 60, 16.0)]);
        assert_eq!(metrics.line_pitch, Some(24.0));
        assert_near(
            metrics.font_size,
            16.0 / ink_height_ratio(&block.text),
            1e-6,
        );
    }

    #[test]
    fn band_outside_the_line_pitch_falls_back_to_the_pitch() {
        for (ink_top, ink_height, box_top, box_height, lines, expected) in
            [(20, 40, 10.0, 60.0, 3, 14.0), (30, 10, 20.0, 50.0, 1, 40.0)]
        {
            let image = canvas(300, 120, PAPER, &[(10, ink_top, 100, ink_height, INK)]);
            let block = block(10.0, box_top, 100.0, box_height, lines, "Hold");

            assert_near(analyze(&image, &block).font_size, expected, 1e-6);
        }
    }

    #[test]
    fn free_space_above_ends_below_the_next_ink() {
        let image = canvas(
            300,
            120,
            PAPER,
            &[(10, 25, 100, 3, INK), (10, 40, 100, 16, INK)],
        );
        let block = block(10.0, 40.0, 100.0, 16.0, 1, "Hold");

        let free_top = analyze(&image, &block).free_top;

        assert!((28.0..=31.0).contains(&free_top), "{free_top}");
    }

    #[test]
    fn free_space_above_is_looked_for_up_to_one_font_size() {
        let image = canvas(300, 120, PAPER, &[(10, 60, 100, 16, INK)]);
        let block = block(10.0, 60.0, 100.0, 16.0, 1, "Hold");

        let metrics = analyze(&image, &block);

        assert_eq!(metrics.free_top, 60.0 - metrics.font_size.ceil());
    }

    #[test]
    fn light_text_on_dark_background() {
        let dark = Rgb::new(20, 22, 28);
        let light = Rgb::new(230, 230, 230);
        let image = canvas(200, 60, dark, &[(20, 20, 120, 18, light)]);
        let mut block = block(18.0, 18.0, 124.0, 22.0, 1, "Bold");
        block.bold = true;

        let metrics = analyze(&image, &block);

        assert_eq!(metrics.background, dark);
        assert_eq!(metrics.foreground, light);
    }

    #[test]
    fn blank_area_falls_back_to_the_box() {
        let image = canvas(200, 100, PAPER, &[]);
        let block = block(10.0, 10.0, 100.0, 50.0, 2, "Hold");

        let metrics = analyze(&image, &block);

        assert_eq!(metrics.ink_box, block.bounds);
        assert!(metrics.bands.is_empty());
        assert_eq!(metrics.foreground, Rgb::new(0, 0, 0));
        assert_eq!(metrics.font_size, 20.0);
        assert_eq!(metrics.line_pitch, Some(25.0));
    }

    #[test]
    fn ink_height_ratio_depends_on_glyph_shapes() {
        for (text, expected) in [
            ("HEAR 42", 0.7),
            ("Hello", 0.75),
            ("hold up", 0.96),
            ("acorn", 0.52),
            ("\u{4F60}\u{597D}\u{4E16}\u{754C}", 0.95),
            ("\u{4F60}\u{597D}\u{FF0C}\u{4E16}\u{754C}\u{3002}", 1.0),
        ] {
            assert_near(ink_height_ratio(text), expected, 0.005);
        }
    }
}
