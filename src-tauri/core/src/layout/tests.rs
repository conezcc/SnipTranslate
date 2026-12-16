use super::*;
use crate::analyzer::LineBand;
use crate::pixels::Rgb;
use crate::rect::RectD;
use crate::settings::FontSettings;
use crate::testing::assert_near;

const IMAGE_WIDTH: u32 = 600;
const IMAGE_HEIGHT: u32 = 300;

/// Latin characters are half an em wide, CJK characters a full em; Latin breaks after spaces, CJK anywhere.
#[derive(Default)]
struct FakeMeasurer {
    measured: Vec<String>,
}

impl TextMeasurer for FakeMeasurer {
    fn wrap(&mut self, text: &str, style: &TextStyle, max_width: f64) -> Vec<LineSpan> {
        self.measured.push(text.to_owned());
        let advance = |c: char| if scripts::is_cjk(c) { 1.0 } else { 0.5 } * style.font_size;
        let width = |s: &str| s.chars().map(advance).sum::<f64>();
        let mut spans = Vec::new();
        let mut offset = 0;
        for paragraph in text.split('\n') {
            let mut start = 0;
            let mut line_width = 0.0;
            let mut last_break = None;
            for (i, c) in paragraph.char_indices() {
                if line_width + advance(c) > max_width && i > start {
                    let end = last_break.filter(|&b| b > start).unwrap_or(i);
                    spans.push(LineSpan {
                        start: offset + start,
                        len: end - start,
                        width: width(&paragraph[start..end]),
                    });
                    start = end;
                    line_width = width(&paragraph[start..i + c.len_utf8()]);
                    last_break = None;
                    continue;
                }
                line_width += advance(c);
                if c == ' ' || scripts::is_cjk(c) {
                    last_break = Some(i + c.len_utf8());
                }
            }
            spans.push(LineSpan {
                start: offset + start,
                len: paragraph.len() - start,
                width: width(&paragraph[start..]),
            });
            offset += paragraph.len() + 1;
        }
        spans
    }
}

fn block(
    x: f64,
    y: f64,
    width: f64,
    lines: usize,
    font_size: f64,
    free_right: f64,
    pitch: Option<f64>,
) -> AnalyzedBlock {
    let band_height = font_size * 0.88;
    let step = pitch.unwrap_or(0.0);
    let bands: Vec<LineBand> = (0..lines.max(1))
        .map(|i| LineBand {
            top: (y + i as f64 * step) as i32,
            bottom: (y + i as f64 * step + band_height) as i32,
            ink_height: band_height,
        })
        .collect();
    let ink = RectD::from_edges(x, y, x + width, bands[bands.len() - 1].bottom as f64);
    AnalyzedBlock {
        block: RecognizedBlock {
            bounds: ink,
            lines: bands.len(),
            bold: false,
            language: "Simplified Chinese".to_owned(),
            text: "\u{539F}\u{6587}".to_owned(),
            translation: Some("x".to_owned()),
            font: String::new(),
            translation_font: String::new(),
        },
        metrics: BlockMetrics {
            ink_box: ink,
            background: Rgb::new(255, 255, 255),
            foreground: Rgb::new(0, 0, 0),
            bands,
            font_size,
            line_pitch: pitch,
            free_right,
            free_top: 0.0,
        },
    }
}

fn single(x: f64, y: f64, width: f64, font_size: f64, free_right: f64) -> AnalyzedBlock {
    block(x, y, width, 1, font_size, free_right, None)
}

fn with_free_top(mut analyzed: AnalyzedBlock, free_top: f64) -> AnalyzedBlock {
    analyzed.metrics.free_top = free_top;
    analyzed
}

fn fit(analyzed: &AnalyzedBlock, size: f64, text: &str, ruby: bool) -> BlockLayout {
    let mut measurer = FakeMeasurer::default();
    BlockFitter::new(&mut measurer, IMAGE_WIDTH as f64, IMAGE_HEIGHT as f64).fit(
        &analyzed.block,
        &analyzed.metrics,
        size,
        text,
        "",
        ruby,
    )
}

fn fonts(names: &[&str]) -> Vec<String> {
    names.iter().map(|&n| n.to_owned()).collect()
}

#[test]
fn same_level_text_shares_one_size() {
    let shared = share_font_sizes(&[22.4, 15.2, 21.7, 22.9, 14.6]);

    assert_eq!(shared[0], shared[2]);
    assert_eq!(shared[0], shared[3]);
    assert_eq!(shared[1], shared[4]);
    assert_near(shared[0], 22.4, 0.05);
    assert_near(shared[1], 14.9, 0.05);
}

#[test]
fn distinct_levels_stay_apart() {
    let mut shared = share_font_sizes(&[40.0, 28.0, 20.0, 27.5, 40.8, 19.6]);

    shared.sort_by(f64::total_cmp);
    shared.dedup();
    assert_eq!(shared.len(), 3);
}

#[test]
fn no_sizes_share_nothing() {
    assert!(share_font_sizes(&[]).is_empty());
}

#[test]
fn text_that_fits_keeps_the_original_size() {
    let analyzed = single(10.0, 10.0, 200.0, 20.0, 220.0);
    let ink = analyzed.metrics.ink_box;

    let layout = fit(&analyzed, 20.0, "\u{4F60}\u{597D}", false);

    assert_eq!(layout.style.font_size, 20.0);
    assert_eq!(layout.lines.len(), 1);
    assert!(layout.cover.x <= ink.x && layout.cover.right() >= ink.right());
    assert!(layout.cover.y <= ink.y && layout.cover.bottom() >= ink.bottom());
}

#[test]
fn uses_free_space_on_the_right_before_shrinking() {
    let analyzed = single(10.0, 10.0, 100.0, 20.0, 400.0);

    let layout = fit(&analyzed, 20.0, &"\u{5B57}".repeat(8), false);

    assert_eq!(layout.style.font_size, 20.0);
    assert_eq!(layout.lines.len(), 1);
    assert_eq!(layout.lines[0].width, 160.0);
    assert!(layout.cover.right() >= 170.0);
}

#[test]
fn shrinks_only_as_much_as_needed() {
    let analyzed = single(10.0, 10.0, 100.0, 20.0, 110.0);

    let layout = fit(&analyzed, 20.0, &"\u{5B57}".repeat(8), false);

    assert!((12.0..=14.0).contains(&layout.style.font_size));
    assert_eq!(layout.lines.len(), 1);
}

#[test]
fn shrinking_stops_at_the_lower_bound() {
    let analyzed = single(10.0, 10.0, 100.0, 20.0, 110.0);

    let layout = fit(&analyzed, 20.0, &"\u{5B57}".repeat(60), false);

    assert_near(layout.style.font_size, 20.0 * BlockFitter::MIN_SHRINK, 1e-6);
}

#[test]
fn multi_line_blocks_follow_the_original_line_pitch() {
    let analyzed = block(10.0, 10.0, 200.0, 3, 20.0, 220.0, Some(32.0));

    let layout = fit(&analyzed, 20.0, &"\u{5B57}".repeat(25), false);

    assert_eq!(layout.style.font_size, 20.0);
    assert_eq!(layout.lines.len(), 3);
    assert_eq!(layout.line_advance, 32.0);
    assert_eq!(layout.line_center(2), layout.first_line_center + 64.0);
}

#[test]
fn japanese_with_kanji_reserves_room_for_furigana() {
    let analyzed = single(10.0, 50.0, 300.0, 20.0, 320.0);

    let layout = fit(
        &analyzed,
        20.0,
        "\u{65E5}\u{672C}\u{8A9E}\u{3067}\u{3059}",
        true,
    );

    assert!(layout.reserves_ruby);
    assert_eq!(layout.style.font_size, 20.0);
    assert!(layout.cover.y < analyzed.metrics.ink_box.y - 0.5 * 20.0);
}

#[test]
fn furigana_rises_only_into_the_free_space_above() {
    let text = "\u{65E5}\u{672C}\u{8A9E}\u{3067}\u{3059}";
    let open = single(10.0, 50.0, 300.0, 20.0, 320.0);
    let crowded = with_free_top(single(10.0, 50.0, 300.0, 20.0, 320.0), 45.0);

    let free = fit(&open, 20.0, text, true);
    let limited = fit(&crowded, 20.0, text, true);

    assert_near(limited.cover.y, 45.0, 1e-6);
    assert_near(
        free.cover.y + (limited.first_line_center - free.first_line_center),
        45.0,
        1e-6,
    );
    assert!(limited.first_line_center > free.first_line_center);
}

#[test]
fn plain_text_ignores_the_free_space_above() {
    let open = single(10.0, 50.0, 300.0, 20.0, 320.0);
    let crowded = with_free_top(single(10.0, 50.0, 300.0, 20.0, 320.0), 49.0);

    let free = fit(&open, 20.0, "\u{4F60}\u{597D}", false);
    let limited = fit(&crowded, 20.0, "\u{4F60}\u{597D}", false);

    assert_eq!(free.cover, limited.cover);
    assert_eq!(free.first_line_center, limited.first_line_center);
}

fn bottom_block(free_top: f64) -> AnalyzedBlock {
    with_free_top(
        block(10.0, 250.0, 200.0, 2, 20.0, 220.0, Some(32.0)),
        free_top,
    )
}

fn text_bottom(layout: &BlockLayout) -> f64 {
    layout.line_center(layout.lines.len() - 1) + layout.style.font_size * 0.6
}

#[test]
fn text_at_the_bottom_of_the_image_moves_up_into_the_blank_space() {
    let text = "\u{65E5}".repeat(15);

    let layout = fit(&bottom_block(220.0), 20.0, &text, true);

    assert_eq!(layout.lines.len(), 2);
    assert_eq!(layout.style.font_size, 20.0);
    assert_near(text_bottom(&layout), IMAGE_HEIGHT as f64, 1e-6);
}

#[test]
fn text_at_the_bottom_of_the_image_shrinks_when_there_is_no_blank_space_above() {
    let text = "\u{65E5}".repeat(15);

    let layout = fit(&bottom_block(245.0), 20.0, &text, true);

    assert!((14.0..20.0).contains(&layout.style.font_size));
    assert!(layout.cover.y >= 245.0 - 1e-6);
    assert!(text_bottom(&layout) <= IMAGE_HEIGHT as f64 + 1e-6);
}

#[test]
fn text_too_long_for_the_lower_bound_still_ends_within_the_image() {
    let text = "\u{65E5}".repeat(40);

    let layout = fit(&bottom_block(245.0), 20.0, &text, true);

    assert_near(layout.style.font_size, 20.0 * BlockFitter::MIN_SHRINK, 1e-6);
    assert!(text_bottom(&layout) <= IMAGE_HEIGHT as f64 + 1e-6);
}

#[test]
fn layouts_are_reused_until_their_inputs_change() {
    let mut measurer = FakeMeasurer::default();
    let mut layout = OverlayLayout::default();
    let settings = AppSettings {
        fonts: FontSettings {
            first: fonts(&["Fira Code"]),
            second: fonts(&["Yu Gothic UI"]),
            ..FontSettings::default()
        },
        ..AppSettings::default()
    };
    let with_translation = |mut analyzed: AnalyzedBlock, translation: &str| {
        analyzed.block.text = format!("{translation} source");
        analyzed.block.translation = Some(translation.to_owned());
        analyzed
    };
    let mut blocks = vec![
        with_translation(single(10.0, 10.0, 200.0, 20.0, 220.0), "alpha"),
        with_translation(single(10.0, 60.0, 200.0, 20.0, 220.0), "beta"),
    ];
    let build = |layout: &mut OverlayLayout,
                 measurer: &mut FakeMeasurer,
                 blocks: &[AnalyzedBlock],
                 target: &str| {
        layout.build(
            measurer,
            blocks,
            target,
            &settings,
            IMAGE_WIDTH,
            IMAGE_HEIGHT,
        )
    };

    let first = build(&mut layout, &mut measurer, &blocks, "English");
    measurer.measured.clear();
    blocks.push(with_translation(
        single(10.0, 120.0, 200.0, 40.0, 220.0),
        "gamma",
    ));
    let second = build(&mut layout, &mut measurer, &blocks, "English");

    assert_eq!(first[..], second[..2]);
    assert!(!measurer.measured.is_empty());
    assert!(
        measurer
            .measured
            .iter()
            .all(|text| text.starts_with("gamma"))
    );

    measurer.measured.clear();
    let retargeted = build(&mut layout, &mut measurer, &blocks, "Japanese");

    assert_eq!(retargeted[0].original, second[0].original);
    assert_ne!(retargeted[0].translation, second[0].translation);
    assert_eq!(
        retargeted[0]
            .translation
            .as_ref()
            .unwrap()
            .style
            .font_family,
        "Yu Gothic UI"
    );
    assert!(
        !measurer
            .measured
            .iter()
            .any(|text| text.ends_with(" source"))
    );
}

#[test]
fn overlay_never_leaves_the_image_at_any_scale() {
    let blocks: Vec<AnalyzedBlock> = [
        single(0.0, 0.0, 590.0, 20.0, 600.0),
        single(500.0, 270.0, 100.0, 20.0, 600.0),
        block(5.0, 150.0, 50.0, 2, 12.0, 60.0, Some(15.0)),
    ]
    .into_iter()
    .map(|mut analyzed| {
        analyzed.block.translation = Some("W".repeat(400));
        analyzed
    })
    .collect();

    let overlay = OverlayLayout::default().build(
        &mut FakeMeasurer::default(),
        &blocks,
        "English",
        &AppSettings::default(),
        IMAGE_WIDTH,
        IMAGE_HEIGHT,
    );

    for scale in [0.37, 0.6, 1.0, 1.8, 3.3] {
        let image = RectD::new(
            0.0,
            0.0,
            IMAGE_WIDTH as f64 * scale,
            IMAGE_HEIGHT as f64 * scale,
        );
        for block in &overlay {
            for layout in [block.translation.as_ref().unwrap(), &block.original] {
                let cover = layout.cover.scale(scale);
                assert!(cover.x >= image.x && cover.y >= image.y);
                assert!(cover.right() <= image.right() + 1e-9);
                assert!(cover.bottom() <= image.bottom() + 1e-9);
            }
        }
    }
}

#[test]
fn matched_fonts_replace_the_language_chains() {
    let settings = AppSettings {
        fonts: FontSettings {
            native: fonts(&["Microsoft YaHei"]),
            first: fonts(&["Fira Code"]),
            ..FontSettings::default()
        },
        ..AppSettings::default()
    };
    let mut matched = single(10.0, 10.0, 200.0, 20.0, 220.0);
    matched.block.language = "English".to_owned();
    matched.block.text = "Hi".to_owned();
    matched.block.translation = Some("\u{55E8}".to_owned());
    matched.block.font = "Georgia".to_owned();
    matched.block.translation_font = "SimSun".to_owned();
    let mut configured = matched.clone();
    configured.block.font.clear();
    configured.block.translation_font.clear();
    let mut layout = OverlayLayout::default();
    let mut measurer = FakeMeasurer::default();
    let mut families = |analyzed: AnalyzedBlock| {
        let built = layout.build(
            &mut measurer,
            &[analyzed],
            "Simplified Chinese",
            &settings,
            IMAGE_WIDTH,
            IMAGE_HEIGHT,
        );
        let block = &built[0];
        (
            block.original.style.font_family.clone(),
            block
                .translation
                .as_ref()
                .unwrap()
                .style
                .font_family
                .clone(),
        )
    };

    assert_eq!(
        families(matched),
        ("Georgia".to_owned(), "SimSun".to_owned())
    );
    assert_eq!(
        families(configured),
        ("Fira Code".to_owned(), "Microsoft YaHei".to_owned())
    );
}

#[test]
fn font_chain_follows_the_language() {
    let settings = AppSettings {
        fonts: FontSettings {
            native: fonts(&["Microsoft YaHei"]),
            first: fonts(&["Fira Code", " ", " PingFang SC "]),
            other: fonts(&["Arial"]),
            ..FontSettings::default()
        },
        ..AppSettings::default()
    };

    assert_eq!(font_chain("english", &settings), "Fira Code, PingFang SC");
    assert_eq!(
        font_chain("Simplified Chinese", &settings),
        "Microsoft YaHei"
    );
    assert_eq!(font_chain("Korean", &settings), "Arial");
    assert_eq!(font_chain("Japanese", &settings), "");
}

#[test]
fn fake_measurer_breaks_after_spaces_and_counts_bytes() {
    let style = TextStyle {
        font_family: String::new(),
        font_size: 10.0,
        bold: false,
    };

    let spans = FakeMeasurer::default().wrap("ab cd\n\u{4F60}\u{597D}", &style, 15.0);

    assert_eq!(
        spans,
        [
            LineSpan {
                start: 0,
                len: 3,
                width: 15.0
            },
            LineSpan {
                start: 3,
                len: 2,
                width: 10.0
            },
            LineSpan {
                start: 6,
                len: 3,
                width: 10.0
            },
            LineSpan {
                start: 9,
                len: 3,
                width: 10.0
            },
        ]
    );
}
