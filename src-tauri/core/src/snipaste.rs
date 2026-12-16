use crate::geometry::Rect;

/// The rectangle of the last screenshot in Snipaste's log that it saves to the file, in physical pixels. Snipaste
/// logs where it took a screenshot, and its destination, before it saves the screenshot.
pub fn last_snip(log: &str, file: &str) -> Option<Rect> {
    let target = normalize(file);
    log.lines().rev().find_map(|line| {
        let (rect, destination) = screenshot(line.trim_end_matches('\r'))?;
        normalize(destination).contains(&target).then_some(rect)
    })
}

fn normalize(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

/// Parses "Screenshot (x, y, w x h) destination: ..." anywhere in the line.
fn screenshot(line: &str) -> Option<(Rect, &str)> {
    line.match_indices("Screenshot (").find_map(|(at, prefix)| {
        let (numbers, destination) = line[at + prefix.len()..].split_once(") destination: ")?;
        let (x, rest) = numbers.split_once(", ")?;
        let (y, size) = rest.split_once(", ")?;
        let (width, height) = size.split_once(" x ")?;
        let rect = Rect {
            x: coordinate(x, true)?,
            y: coordinate(y, true)?,
            width: coordinate(width, false)?,
            height: coordinate(height, false)?,
        };
        Some((rect, destination))
    })
}

fn coordinate(text: &str, signed: bool) -> Option<i32> {
    let digits = if signed {
        text.strip_prefix('-').unwrap_or(text)
    } else {
        text
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SNIP_FILE: &str = r"C:\Users\me\AppData\Local\Temp\SnipTranslate.png";

    fn log(lines: &[&str]) -> String {
        lines.join("\r\n") + "\r\n"
    }

    fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn finds_the_last_screenshot_saved_to_the_file() {
        let log = log(&[
            r"[2026-11-19 17:44:16.738] [I] Screenshot (1, 2, 3 x 4) destination: files: C:\Users\me\AppData\Local\Temp\SnipTranslate.png",
            "[2026-11-19 17:44:16.755] [I] Image saved to: C:/Users/me/AppData/Local/Temp/SnipTranslate.png",
            r"[2026-11-19 17:46:01.196] [I] Screenshot (1365, 524, 1457 x 711) destination: files: C:\Users\me\AppData\Local\Temp\SnipTranslate.png",
            r"[2026-11-19 17:46:01.207] [I] Save with file names: C:\Users\me\AppData\Local\Temp\SnipTranslate.png",
        ]);

        assert_eq!(last_snip(&log, SNIP_FILE), Some(rect(1365, 524, 1457, 711)));
    }

    #[test]
    fn skips_later_screenshots_with_other_destinations() {
        let log = log(&[
            r"[I] Screenshot (-1910, -300, 640 x 480) destination: files: C:\Users\me\AppData\Local\Temp\SnipTranslate.png",
            "[I] Screenshot (10, 20, 30 x 40) destination: clipboard",
            r"[I] Screenshot (10, 20, 30 x 40) destination: files: D:\Shots\SnipTranslate.png",
        ]);

        assert_eq!(
            last_snip(&log, SNIP_FILE),
            Some(rect(-1910, -300, 640, 480))
        );
    }

    #[test]
    fn finds_nothing_without_a_screenshot_saved_to_the_file() {
        let log = log(&[
            "[I] Screenshot (10, 20, 30 x 40) destination: ocr_clipboard",
            "[I] Image saved to: C:/Users/me/AppData/Local/Temp/SnipTranslate.png",
        ]);

        assert_eq!(last_snip(&log, SNIP_FILE), None);
    }

    #[test]
    fn paths_compare_without_case_and_slash_style() {
        let log = log(&[
            "[I] Screenshot (5, 6, 7 x 8) destination: files: c:/users/ME/appdata/local/temp/sniptranslate.png",
        ]);

        assert_eq!(last_snip(&log, SNIP_FILE), Some(rect(5, 6, 7, 8)));
    }

    #[test]
    fn malformed_rectangles_are_skipped() {
        let log = log(&[
            r"[I] Screenshot (1, 2, 3 x 4) destination: files: C:\Users\me\AppData\Local\Temp\SnipTranslate.png",
            r"[I] Screenshot (1, 2, -3 x 4) destination: files: C:\Users\me\AppData\Local\Temp\SnipTranslate.png",
            r"[I] Screenshot (1, +2, 3 x 4) destination: files: C:\Users\me\AppData\Local\Temp\SnipTranslate.png",
        ]);

        assert_eq!(last_snip(&log, SNIP_FILE), Some(rect(1, 2, 3, 4)));
    }
}
