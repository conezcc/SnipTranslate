/// A rectangle in image pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectD {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl RectD {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> RectD {
        RectD {
            x,
            y,
            width,
            height,
        }
    }

    pub fn from_edges(left: f64, top: f64, right: f64, bottom: f64) -> RectD {
        RectD::new(left, top, right - left, bottom - top)
    }

    pub fn right(self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(self) -> f64 {
        self.y + self.height
    }

    pub fn scale(self, factor: f64) -> RectD {
        RectD::new(
            self.x * factor,
            self.y * factor,
            self.width * factor,
            self.height * factor,
        )
    }

    /// The overlap of both rectangles, empty when they do not overlap.
    pub fn intersect(self, other: RectD) -> RectD {
        let left = self.x.max(other.x);
        let top = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        if right > left && bottom > top {
            RectD::from_edges(left, top, right, bottom)
        } else {
            RectD::default()
        }
    }

    pub fn contains(self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}
