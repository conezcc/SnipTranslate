/// An opaque color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }

    /// The largest difference of the channels.
    pub fn distance_to(self, other: Rgb) -> i32 {
        self.r
            .abs_diff(other.r)
            .max(self.g.abs_diff(other.g))
            .max(self.b.abs_diff(other.b)) as i32
    }

    pub fn luminance(self) -> f64 {
        (0.2126 * self.r as f64 + 0.7152 * self.g as f64 + 0.0722 * self.b as f64) / 255.0
    }
}

/// An image of RGBA8 pixels, rows top-down without padding.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Pixels {
    /// Decodes a PNG or JPEG file.
    pub fn decode(encoded: &[u8]) -> Result<Pixels, image::ImageError> {
        let image = image::load_from_memory(encoded)?.into_rgba8();
        Ok(Pixels {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
        })
    }

    pub fn pixel(&self, x: u32, y: u32) -> Rgb {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        Rgb::new(self.rgba[i], self.rgba[i + 1], self.rgba[i + 2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::payload::ImagePayload;

    #[test]
    fn distance_is_the_largest_channel_difference() {
        assert_eq!(
            Rgb::new(10, 200, 30).distance_to(Rgb::new(20, 100, 35)),
            100
        );
    }

    #[test]
    fn decodes_what_the_payload_encodes() {
        let image = Pixels {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 0, 255, 255],
        };

        let decoded = Pixels::decode(&ImagePayload::encode(&image).data).unwrap();

        assert_eq!(decoded, image);
        assert_eq!(decoded.pixel(1, 0), Rgb::new(0, 0, 255));
    }

    #[test]
    fn rejects_other_data() {
        assert!(Pixels::decode(b"not an image").is_err());
    }
}
