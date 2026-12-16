use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::imageops::{self, FilterType};
use image::{ExtendedColorType, ImageBuffer, ImageEncoder, Rgba};

use crate::pixels::Pixels;

/// The image as sent to Claude; scale_to_original maps its pixel coordinates back to the captured image.
#[derive(Clone, Debug, PartialEq)]
pub struct ImagePayload {
    pub data: Vec<u8>,
    pub media_type: &'static str,
    pub width: u32,
    pub height: u32,
    pub scale_to_original: f64,
}

impl ImagePayload {
    pub const PNG: &str = "image/png";
    pub const JPEG: &str = "image/jpeg";
    pub const MAX_LONG_EDGE: u32 = 2576;
    pub const MAX_PIXELS: f64 = 3_750_000.0;
    /// Keeps the base64 payload under the 5 MB per-image API limit; a larger PNG is sent as JPEG instead.
    pub const MAX_PNG_BYTES: usize = 3_750_000;
    pub const JPEG_QUALITY: u8 = 90;

    /// The scale at which Claude reads the image without resampling it.
    pub fn fit_scale(width: u32, height: u32) -> f64 {
        let scale = (Self::MAX_LONG_EDGE as f64 / width.max(height) as f64).min(1.0);
        scale.min((Self::MAX_PIXELS / (width as f64 * height as f64)).sqrt())
    }

    /// Downscales to the fit scale, then encodes as PNG, or as JPEG when the PNG is too large.
    pub fn encode(image: &Pixels) -> ImagePayload {
        let scale = Self::fit_scale(image.width, image.height);
        if scale >= 1.0 {
            return Self::encode_rgba(&image.rgba, image.width, image.height, 1.0);
        }
        let width = ((image.width as f64 * scale) as u32).max(1);
        let height = ((image.height as f64 * scale) as u32).max(1);
        let source =
            ImageBuffer::<Rgba<u8>, &[u8]>::from_raw(image.width, image.height, &image.rgba)
                .expect("the pixel buffer holds the whole image");
        let resized = imageops::resize(&source, width, height, FilterType::CatmullRom);
        Self::encode_rgba(
            resized.as_raw(),
            width,
            height,
            image.width as f64 / width as f64,
        )
    }

    fn encode_rgba(rgba: &[u8], width: u32, height: u32, scale_to_original: f64) -> ImagePayload {
        let mut data = Vec::new();
        PngEncoder::new(&mut data)
            .write_image(rgba, width, height, ExtendedColorType::Rgba8)
            .expect("PNG encoding to memory");
        let mut media_type = Self::PNG;
        if data.len() > Self::MAX_PNG_BYTES {
            let rgb: Vec<u8> = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|&[r, g, b, _]| [r, g, b])
                .collect();
            data.clear();
            JpegEncoder::new_with_quality(&mut data, Self::JPEG_QUALITY)
                .write_image(&rgb, width, height, ExtendedColorType::Rgb8)
                .expect("JPEG encoding to memory");
            media_type = Self::JPEG;
        }
        ImagePayload {
            data,
            media_type,
            width,
            height,
            scale_to_original,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32) -> Pixels {
        Pixels {
            width,
            height,
            rgba: [250, 248, 240, 255].repeat((width * height) as usize),
        }
    }

    #[test]
    fn large_images_are_fitted_to_claude_limits() {
        assert_eq!(ImagePayload::fit_scale(1920, 1080), 1.0);
        assert!(ImagePayload::fit_scale(3000, 1500) * 3000.0 <= ImagePayload::MAX_LONG_EDGE as f64);
        let scale = ImagePayload::fit_scale(2400, 2400);
        assert!(2400.0 * scale * 2400.0 * scale <= ImagePayload::MAX_PIXELS);
    }

    #[test]
    fn small_images_are_sent_as_png_at_full_size() {
        let payload = ImagePayload::encode(&solid(40, 30));

        assert_eq!(payload.media_type, ImagePayload::PNG);
        assert!(payload.data.starts_with(b"\x89PNG"));
        assert_eq!(
            (payload.width, payload.height, payload.scale_to_original),
            (40, 30, 1.0)
        );
    }

    #[test]
    fn long_images_are_scaled_down_and_map_back() {
        let payload = ImagePayload::encode(&solid(5152, 10));

        assert_eq!((payload.width, payload.height), (2576, 5));
        assert_eq!(payload.scale_to_original, 2.0);
        let decoded = Pixels::decode(&payload.data).unwrap();
        assert_eq!((decoded.width, decoded.height), (2576, 5));
    }

    #[test]
    fn oversized_png_falls_back_to_jpeg() {
        let mut state = 0x2545_f491_u32;
        let rgba = (0..1100 * 1100 * 4)
            .map(|i| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                if i % 4 == 3 { 255 } else { state as u8 }
            })
            .collect();
        let image = Pixels {
            width: 1100,
            height: 1100,
            rgba,
        };

        let payload = ImagePayload::encode(&image);

        assert_eq!(payload.media_type, ImagePayload::JPEG);
        assert!(payload.data.starts_with(&[0xFF, 0xD8]));
        assert_eq!((payload.width, payload.height), (1100, 1100));
    }
}
