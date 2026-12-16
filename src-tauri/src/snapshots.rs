//! Renders pins offscreen with the code their windows draw with and saves the pictures to `artifacts/snapshots`.
//! The screenshots are synthesized with fonts that come with Windows and the recognized blocks are preset, so no
//! model is called.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use glyphon::Metrics;
use sniptranslate_core::analyzer;
use sniptranslate_core::furigana::RubySpan;
use sniptranslate_core::layout::{AnalyzedBlock, OverlayBlock, OverlayLayout};
use sniptranslate_core::output::RecognizedBlock;
use sniptranslate_core::pixels::Pixels;
use sniptranslate_core::rect::RectD;
use sniptranslate_core::settings::AppSettings;

use crate::overlay::{Document, Selection, TextPosition};
use crate::pin::{Progress, chrome};
use crate::render::render_image;
use crate::text::{self, Measurer};

/// One block of a synthesized screenshot, wrapped to the width with the line height.
struct Source<'a> {
    text: &'a str,
    font: &'a str,
    size: f64,
    bold: bool,
    x: f64,
    y: f64,
    max_width: f64,
    line_height: f64,
    language: &'a str,
    translation: String,
}

/// A screenshot with text drawn at known sizes, and the blocks a model would recognize in it.
struct Screenshot {
    pixels: Pixels,
    blocks: Vec<RecognizedBlock>,
}

/// Draws the screenshot with the system's own text renderer, as the windows of other applications are drawn, and
/// breaks the lines where the overlay layout would.
fn synthesize(
    width: u32,
    height: u32,
    background: [u8; 3],
    ink: [u8; 3],
    sources: Vec<Source>,
) -> Screenshot {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS,
        CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, FW_BOLD, FW_NORMAL, FillRect, OUT_TT_PRECIS,
        SelectObject, SetBkMode, SetTextAlign, SetTextColor, TA_BASELINE, TRANSPARENT, TextOutW,
    };

    let rgb = |[r, g, b]: [u8; 3]| r as u32 | (g as u32) << 8 | (b as u32) << 16;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut blocks = Vec::new();
    let mut fonts = text::fonts();
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let mut bits = std::ptr::null_mut();
        let dib = CreateDIBSection(
            dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        let previous = SelectObject(dc, dib);
        let brush = CreateSolidBrush(rgb(background));
        let page = RECT {
            left: 0,
            top: 0,
            right: width as i32,
            bottom: height as i32,
        };
        FillRect(dc, &page, brush);
        DeleteObject(brush);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, rgb(ink));
        SetTextAlign(dc, TA_BASELINE);
        for source in sources {
            let size = source.size as f32;
            let mut buffer = fonts.paragraph(
                source.text,
                source.font,
                source.bold,
                size,
                source.max_width as f32,
            );
            buffer.set_metrics(Metrics::new(size, source.line_height as f32));
            buffer.shape_until_scroll(&mut fonts.system, false);
            let face: Vec<u16> = source.font.encode_utf16().chain([0]).collect();
            let font = CreateFontW(
                -(source.size.round() as i32),
                0,
                0,
                0,
                if source.bold { FW_BOLD } else { FW_NORMAL } as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_TT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                ANTIALIASED_QUALITY as u32,
                0,
                face.as_ptr(),
            );
            let previous_font = SelectObject(dc, font);
            let mut lines = 0;
            let mut text_width: f32 = 0.0;
            for run in buffer.layout_runs() {
                let start = run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
                let end = run.glyphs.iter().map(|g| g.end).max().unwrap_or(0);
                let line: Vec<u16> = run.text[start..end].encode_utf16().collect();
                TextOutW(
                    dc,
                    source.x.round() as i32,
                    (source.y + run.line_y as f64).round() as i32,
                    line.as_ptr(),
                    line.len() as i32,
                );
                lines += 1;
                text_width = text_width.max(run.line_w);
            }
            SelectObject(dc, previous_font);
            DeleteObject(font);
            blocks.push(RecognizedBlock {
                bounds: RectD::new(
                    source.x.round(),
                    source.y.round(),
                    (text_width as f64).ceil(),
                    (lines as f64 * source.line_height).ceil(),
                ),
                lines,
                bold: source.bold,
                language: source.language.to_owned(),
                text: source.text.to_owned(),
                translation: Some(source.translation),
                font: String::new(),
                translation_font: String::new(),
            });
        }
        let bgra = std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize);
        let rgba = bgra
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[b, g, r, _]| [r, g, b, 255])
            .collect();
        SelectObject(dc, previous);
        DeleteObject(dib);
        DeleteDC(dc);
        Screenshot {
            pixels: Pixels {
                width,
                height,
                rgba,
            },
            blocks,
        }
    }
}

// Georgia: body and bold heading at 22px, caption at 15px.
fn english() -> Screenshot {
    let source = |text, size, bold, y, line_height, translation: &str| Source {
        text,
        font: "Georgia",
        size,
        bold,
        x: 32.0,
        y,
        max_width: 656.0,
        line_height,
        language: "English",
        translation: translation.to_owned(),
    };
    synthesize(
        720,
        300,
        [255, 255, 255],
        [0x22, 0x22, 0x22],
        vec![
            source(
                "Getting Started with the Field Guide",
                22.0,
                true,
                26.0,
                30.0,
                "\u{91CE}\u{5916}\u{6307}\u{5357}\u{5165}\u{95E8}",
            ),
            source(
                "The field guide describes how to plan a survey, record your observations and share the results with the rest of the team. Each chapter ends with a short checklist that you can print and take outside.",
                22.0,
                false,
                72.0,
                34.0,
                "\u{91CE}\u{5916}\u{6307}\u{5357}\u{4ECB}\u{7ECD}\u{4E86}\u{5982}\u{4F55}\u{89C4}\u{5212}\u{4E00}\u{6B21}\u{8C03}\u{67E5}\u{3001}\u{8BB0}\u{5F55}\u{89C2}\u{5BDF}\u{7ED3}\u{679C}\u{FF0C}\u{5E76}\u{4E0E}\u{56E2}\u{961F}\u{5176}\u{4ED6}\u{6210}\u{5458}\u{5206}\u{4EAB}\u{7ED3}\u{679C}\u{3002}\u{6BCF}\u{4E00}\u{7AE0}\u{7684}\u{7ED3}\u{5C3E}\u{90FD}\u{9644}\u{6709}\u{4E00}\u{4EFD}\u{7B80}\u{77ED}\u{7684}\u{68C0}\u{67E5}\u{6E05}\u{5355}\u{FF0C}\u{4F60}\u{53EF}\u{4EE5}\u{6253}\u{5370}\u{51FA}\u{6765}\u{5E26}\u{5230}\u{6237}\u{5916}\u{4F7F}\u{7528}\u{3002}",
            ),
            source(
                "Figure 1. Survey routes used during the spring season, drawn from volunteer reports.",
                15.0,
                false,
                232.0,
                22.0,
                "\u{56FE} 1\u{FF1A}\u{6625}\u{5B63}\u{4F7F}\u{7528}\u{7684}\u{8C03}\u{67E5}\u{8DEF}\u{7EBF}\u{FF0C}\u{6839}\u{636E}\u{5FD7}\u{613F}\u{8005}\u{7684}\u{62A5}\u{544A}\u{7ED8}\u{5236}\u{3002}",
            ),
        ],
    )
}

const TITLE_READINGS: &[(&str, &str)] = &[
    ("\u{90FD}\u{5E02}", "\u{3068}\u{3057}"),
    ("\u{306E}", ""),
    ("\u{591C}\u{9593}", "\u{3084}\u{304B}\u{3093}"),
    (
        "\u{30D0}\u{30FC}\u{30C9}\u{30A6}\u{30A9}\u{30C3}\u{30C1}\u{30F3}\u{30B0}",
        "",
    ),
    (
        "\u{5165}\u{9580}",
        "\u{306B}\u{3085}\u{3046}\u{3082}\u{3093}",
    ),
];

const BODY_READINGS: &[(&str, &str)] = &[
    ("\u{591C}", "\u{3088}\u{308B}"),
    ("\u{306E}", ""),
    ("\u{90FD}\u{5E02}", "\u{3068}\u{3057}"),
    ("\u{306F}", ""),
    ("\u{9759}", "\u{3057}\u{305A}"),
    (
        "\u{304B}\u{3067}\u{306F}\u{3042}\u{308A}\u{307E}\u{305B}\u{3093}\u{3002}",
        "",
    ),
    ("\u{591A}", "\u{304A}\u{304A}"),
    ("\u{304F}\u{306E}", ""),
    ("\u{6E21}", "\u{308F}\u{305F}"),
    ("\u{308A}", ""),
    ("\u{9CE5}", "\u{3069}\u{308A}"),
    ("\u{306F}", ""),
    ("\u{591C}\u{9593}", "\u{3084}\u{304B}\u{3093}"),
    ("\u{306B}", ""),
    ("\u{79FB}\u{52D5}", "\u{3044}\u{3069}\u{3046}"),
    ("\u{3057}\u{3001}", ""),
    ("\u{8857}\u{706F}", "\u{304C}\u{3044}\u{3068}\u{3046}"),
    ("\u{3084}", ""),
    ("\u{9AD8}", "\u{305F}\u{304B}"),
    ("\u{3044}", ""),
    ("\u{5EFA}\u{7269}", "\u{305F}\u{3066}\u{3082}\u{306E}"),
    ("\u{306E}\u{305B}\u{3044}\u{3067}", ""),
    ("\u{65B9}\u{5411}", "\u{307B}\u{3046}\u{3053}\u{3046}"),
    ("\u{3092}", ""),
    ("\u{898B}\u{5931}", "\u{307F}\u{3046}\u{3057}\u{306A}"),
    ("\u{3044}\u{304C}\u{3061}\u{3067}\u{3059}\u{3002}", ""),
    ("\u{89B3}\u{5BDF}", "\u{304B}\u{3093}\u{3055}\u{3064}"),
    ("\u{3059}\u{308B}\u{3068}\u{304D}\u{306F}", ""),
    ("\u{9759}", "\u{3057}\u{305A}"),
    ("\u{304B}\u{306B}\u{3057}\u{3001}", ""),
    ("\u{5F37}", "\u{3064}\u{3088}"),
    ("\u{3044}", ""),
    ("\u{5149}", "\u{3072}\u{304B}\u{308A}"),
    ("\u{3092}", ""),
    ("\u{5F53}", "\u{3042}"),
    (
        "\u{3066}\u{306A}\u{3044}\u{3067}\u{304F}\u{3060}\u{3055}\u{3044}\u{3002}",
        "",
    ),
];

const NOTE_READINGS: &[(&str, &str)] = &[
    ("\u{6CE8}", "\u{3061}\u{3085}\u{3046}"),
    (
        "\u{FF1A}\u{3053}\u{306E}\u{30AC}\u{30A4}\u{30C9}\u{306F}",
        "",
    ),
    ("\u{6625}", "\u{306F}\u{308B}"),
    ("\u{3068}", ""),
    ("\u{79CB}", "\u{3042}\u{304D}"),
    ("\u{306E}", ""),
    ("\u{6E21}", "\u{308F}\u{305F}"),
    ("\u{308A}\u{306E}\u{30D4}\u{30FC}\u{30AF}", ""),
    ("\u{6642}\u{671F}", "\u{3058}\u{304D}"),
    ("\u{306B}", ""),
    ("\u{9069}\u{7528}", "\u{3066}\u{304D}\u{3088}\u{3046}"),
    ("\u{3055}\u{308C}\u{307E}\u{3059}\u{3002}", ""),
];

/// Japanese text made of segments, with the readings of the segments that have one.
fn japanese(segments: &[(&str, &str)]) -> (String, Rc<Vec<RubySpan>>) {
    let mut text = String::new();
    let mut spans = Vec::new();
    for (base, reading) in segments {
        if !reading.is_empty() {
            spans.push(RubySpan {
                start: text.len(),
                len: base.len(),
                reading: reading.to_string(),
            });
        }
        text.push_str(base);
    }
    (text, Rc::new(spans))
}

// Microsoft YaHei: title 40px, body 28px, note 20px, translated into Japanese with readings.
fn chinese() -> (Screenshot, HashMap<String, Rc<Vec<RubySpan>>>) {
    let readings: HashMap<_, _> = [TITLE_READINGS, BODY_READINGS, NOTE_READINGS]
        .map(japanese)
        .into_iter()
        .collect();
    let source = |text, size, bold, y, line_height, segments| Source {
        text,
        font: "Microsoft YaHei",
        size,
        bold,
        x: 40.0,
        y,
        max_width: 680.0,
        line_height,
        language: "Simplified Chinese",
        translation: japanese(segments).0,
    };
    let screenshot = synthesize(
        760,
        330,
        [0xFB, 0xFA, 0xF7],
        [0x1F, 0x23, 0x28],
        vec![
            source(
                "\u{57CE}\u{5E02}\u{591C}\u{95F4}\u{89C2}\u{9E1F}\u{6307}\u{5357}",
                40.0,
                true,
                24.0,
                56.0,
                TITLE_READINGS,
            ),
            source(
                "\u{591C}\u{665A}\u{7684}\u{57CE}\u{5E02}\u{5E76}\u{4E0D}\u{5B89}\u{9759}\u{3002}\u{8BB8}\u{591A}\u{5019}\u{9E1F}\u{4F1A}\u{5728}\u{591C}\u{95F4}\u{8FC1}\u{5F99}\u{FF0C}\u{8DEF}\u{706F}\u{548C}\u{9AD8}\u{697C}\u{5E38}\u{5E38}\u{8BA9}\u{5B83}\u{4EEC}\u{8FF7}\u{5931}\u{65B9}\u{5411}\u{3002}\u{89C2}\u{5BDF}\u{65F6}\u{8BF7}\u{4FDD}\u{6301}\u{5B89}\u{9759}\u{FF0C}\u{4E0D}\u{8981}\u{7528}\u{5F3A}\u{5149}\u{7167}\u{5C04}\u{9E1F}\u{7FA4}\u{3002}",
                28.0,
                false,
                100.0,
                46.0,
                BODY_READINGS,
            ),
            source(
                "\u{6CE8}\u{FF1A}\u{672C}\u{6307}\u{5357}\u{9002}\u{7528}\u{4E8E}\u{6625}\u{79CB}\u{4E24}\u{5B63}\u{7684}\u{8FC1}\u{5F99}\u{9AD8}\u{5CF0}\u{671F}\u{FF0C}\u{5176}\u{4ED6}\u{5B63}\u{8282}\u{8BF7}\u{53C2}\u{8003}\u{9644}\u{5F55}\u{3002}",
                20.0,
                false,
                268.0,
                30.0,
                NOTE_READINGS,
            ),
        ],
    );
    (screenshot, readings)
}

/// The Chinese screenshot cut through the last line of its body, where the box of the title misses most of the title.
fn rough_chinese() -> (Screenshot, HashMap<String, Rc<Vec<RubySpan>>>) {
    let (mut document, readings) = chinese();
    document.blocks.truncate(2);
    document.blocks[0].bounds = RectD::new(40.0, 60.0, 360.0, 40.0);
    let pixels = &mut document.pixels;
    pixels.height = 215;
    pixels
        .rgba
        .truncate((4 * pixels.width * pixels.height) as usize);
    document.blocks[1].bounds.height = pixels.height as f64 - document.blocks[1].bounds.y;
    (document, readings)
}

fn settings() -> AppSettings {
    let mut settings = AppSettings::default();
    settings.fonts.native = vec!["Consolas".into(), "Microsoft YaHei".into()];
    settings.fonts.first = vec!["Georgia".into()];
    settings.fonts.second = vec!["Yu Gothic UI".into()];
    settings
}

struct Shot<'a> {
    name: &'a str,
    target: &'a str,
    original: bool,
    readings: HashMap<String, Rc<Vec<RubySpan>>>,
    scale: f64,
    selection: Option<Selection>,
    raised: Option<usize>,
    progress: Progress,
}

impl Default for Shot<'_> {
    fn default() -> Self {
        Shot {
            name: "",
            target: "Simplified Chinese",
            original: false,
            readings: HashMap::new(),
            scale: 1.0,
            selection: None,
            raised: None,
            progress: Progress::Hidden,
        }
    }
}

fn lay_out(document: &Screenshot, target: &str) -> Vec<OverlayBlock> {
    let analyzed: Vec<AnalyzedBlock> = document
        .blocks
        .iter()
        .map(|block| AnalyzedBlock {
            block: block.clone(),
            metrics: analyzer::analyze(&document.pixels, block),
        })
        .collect();
    OverlayLayout::default().build(
        &mut Measurer,
        &analyzed,
        target,
        &settings(),
        document.pixels.width,
        document.pixels.height,
    )
}

/// Draws the pin as its window would at the scale and saves the picture.
fn shoot(document: &Screenshot, shot: Shot) -> Vec<OverlayBlock> {
    let overlay = lay_out(document, shot.target);
    let layouts = overlay.iter().filter_map(|b| {
        if shot.original {
            Some(&b.original)
        } else {
            b.translation.as_ref()
        }
    });
    let view = Document::build(&Document::default(), layouts, |text| {
        shot.readings.get(text).cloned()
    });
    let width = (document.pixels.width as f64 * shot.scale).round();
    let height = (document.pixels.height as f64 * shot.scale).round();
    let mut layers = view.layers(shot.scale, shot.selection.as_ref(), shot.raised, true);
    layers.push(chrome(width, height, 1.0, shot.progress, None));
    let image = render_image(&document.pixels, width as u32, height as u32, layers).expect("a GPU");
    save(shot.name, &image);
    overlay
}

fn save(name: &str, image: &Pixels) {
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../artifacts/snapshots");
    std::fs::create_dir_all(&directory).expect("a snapshot directory");
    image::save_buffer(
        directory.join(format!("{name}.png")),
        &image.rgba,
        image.width,
        image.height,
        image::ExtendedColorType::Rgba8,
    )
    .expect("a saved snapshot");
}

fn assert_sizes(overlay: &[OverlayBlock], sizes: &[f64]) {
    let report: Vec<String> = overlay
        .iter()
        .zip(sizes)
        .map(|(block, size)| (block.original.style.font_size, size))
        .filter(|(measured, size)| (measured - *size).abs() > *size * 0.05)
        .map(|(measured, size)| format!("measured {measured:.2}px, drawn at {size}px"))
        .collect();
    assert!(report.is_empty(), "{report:?}");
}

fn assert_inside(overlay: &[OverlayBlock], width: u32, height: u32) {
    for block in overlay {
        for layout in block.translation.iter().chain([&block.original]) {
            let c = layout.cover;
            assert!(
                c.x >= 0.0
                    && c.y >= 0.0
                    && c.right() <= width as f64
                    && c.bottom() <= height as f64,
                "{:?} covers {c:?}",
                layout.text
            );
            let last = layout.line_center(layout.lines.len() - 1);
            assert!(
                last + layout.style.font_size * 0.6 <= height as f64 + 1e-6,
                "{:?} ends below the image",
                layout.text
            );
        }
    }
}

#[test]
fn english_to_chinese_with_monospace_fonts() {
    let document = english();
    save("english-source", &document.pixels);
    let overlay = shoot(
        &document,
        Shot {
            name: "english-translated",
            ..Default::default()
        },
    );
    assert_sizes(&overlay, &[22.0, 22.0, 15.0]);
    assert_inside(&overlay, document.pixels.width, document.pixels.height);
    let heading = overlay[0].translation.as_ref().expect("a translation");
    let body = overlay[1].translation.as_ref().expect("a translation");
    assert_eq!(heading.style.font_size, body.style.font_size);
    assert!(heading.style.bold);
}

#[test]
fn chinese_original_and_japanese_with_furigana() {
    let (document, readings) = chinese();
    save("chinese-source", &document.pixels);
    let overlay = shoot(
        &document,
        Shot {
            name: "chinese-original",
            original: true,
            ..Default::default()
        },
    );
    assert_sizes(&overlay, &[40.0, 28.0, 20.0]);
    let overlay = shoot(
        &document,
        Shot {
            name: "chinese-to-japanese-furigana",
            target: "Japanese",
            readings,
            ..Default::default()
        },
    );
    assert!(
        overlay
            .iter()
            .all(|b| b.translation.as_ref().is_some_and(|t| t.reserves_ruby))
    );
    assert_inside(&overlay, document.pixels.width, document.pixels.height);
}

#[test]
fn rough_boxes_and_a_cut_last_line() {
    let (document, readings) = rough_chinese();
    save("rough-source", &document.pixels);
    let overlay = shoot(
        &document,
        Shot {
            name: "rough-to-japanese-furigana",
            target: "Japanese",
            readings,
            ..Default::default()
        },
    );
    assert_sizes(&overlay, &[40.0, 28.0]);
    assert_inside(&overlay, document.pixels.width, document.pixels.height);
}

#[test]
fn zoomed_out_and_in() {
    let document = english();
    for (name, scale) in [("english-scale-0.6", 0.6), ("english-scale-1.8", 1.8)] {
        shoot(
            &document,
            Shot {
                name,
                scale,
                ..Default::default()
            },
        );
    }
}

#[test]
fn selection_and_raised_block() {
    let document = english();
    let position = |block, offset| TextPosition { block, offset };
    shoot(
        &document,
        Shot {
            name: "english-selection",
            selection: Some(Selection {
                anchor: position(0, 6),
                focus: position(1, 30),
            }),
            raised: Some(1),
            ..Default::default()
        },
    );
}

#[test]
fn progress_bar() {
    let document = english();
    for (name, progress) in [
        ("progress-moving", Progress::Moving(0.4)),
        ("progress-fraction", Progress::Fraction(0.65)),
    ] {
        shoot(
            &document,
            Shot {
                name,
                progress,
                ..Default::default()
            },
        );
    }
}
