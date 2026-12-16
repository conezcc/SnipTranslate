use std::ops::BitOr;

use serde::{Deserialize, Serialize};

/// A screen rectangle in physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// The sides of the image an edge drag holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges(u8);

impl Edges {
    pub const NONE: Edges = Edges(0);
    pub const LEFT: Edges = Edges(1);
    pub const TOP: Edges = Edges(2);
    pub const RIGHT: Edges = Edges(4);
    pub const BOTTOM: Edges = Edges(8);

    pub fn contains(self, other: Edges) -> bool {
        self.0 & other.0 == other.0 && other.0 != 0
    }
}

impl BitOr for Edges {
    type Output = Edges;

    fn bitor(self, other: Edges) -> Edges {
        Edges(self.0 | other.0)
    }
}

/// Placement of a pinned image on the desktop in physical pixels; at scale 1 one image pixel is one physical pixel.
/// Wheel zoom and edge dragging both scale around an anchor, so the image point under the anchor never moves and
/// every edge moves monotonically with the scale.
pub struct PinGeometry {
    image_width: f64,
    image_height: f64,
    pub scale: f64,
    pub left: f64,
    pub top: f64,
    anchor: (f64, f64, f64, f64),
    drag: (f64, f64, f64),
}

impl PinGeometry {
    const MIN_SCALE: f64 = 0.05;
    const MAX_SCALE: f64 = 8.0;
    // Largest edge in physical pixels, the usual GPU texture limit.
    const MAX_PIXELS: f64 = 16384.0;
    const MIN_EXTENT: f64 = 24.0;

    pub fn new(rect: Rect) -> PinGeometry {
        PinGeometry {
            image_width: rect.width as f64,
            image_height: rect.height as f64,
            scale: 1.0,
            left: rect.x as f64,
            top: rect.y as f64,
            anchor: (0.0, 0.0, 0.0, 0.0),
            drag: (0.0, 0.0, 1.0),
        }
    }

    /// Each edge is rounded on its own, so the edges move monotonically with the scale.
    pub fn edges(&self) -> Rect {
        let left = self.left.round() as i32;
        let top = self.top.round() as i32;
        Rect {
            x: left,
            y: top,
            width: (self.left + self.image_width * self.scale).round() as i32 - left,
            height: (self.top + self.image_height * self.scale).round() as i32 - top,
        }
    }

    /// The size limit wins over the minimum, so a long thin strip never exceeds it.
    pub fn clamp_scale(&self, scale: f64) -> f64 {
        let minimum =
            Self::MIN_SCALE.max(Self::MIN_EXTENT / self.image_width.min(self.image_height));
        let maximum =
            Self::MAX_SCALE.min(Self::MAX_PIXELS / self.image_width.max(self.image_height));
        scale.max(minimum).min(maximum)
    }

    /// Fixes the image point under the desktop point, moved into the image when the point lies outside it.
    pub fn anchor_at(&mut self, x: f64, y: f64) {
        let u = ((x - self.left) / self.scale).clamp(0.0, self.image_width);
        let v = ((y - self.top) / self.scale).clamp(0.0, self.image_height);
        self.set_anchor(u, v);
    }

    pub fn scale_to(&mut self, scale: f64) {
        self.scale = self.clamp_scale(scale);
        let (u, v, x, y) = self.anchor;
        self.left = x - u * self.scale;
        self.top = y - v * self.scale;
    }

    pub fn move_to(&mut self, left: f64, top: f64) {
        self.left = left;
        self.top = top;
    }

    /// The anchor is the opposite edge's midpoint or the opposite corner.
    pub fn begin_edge_drag(&mut self, edges: Edges, x: f64, y: f64) {
        let (w, h) = (self.image_width, self.image_height);
        let pick = |low: Edges, high: Edges, size: f64| {
            if edges.contains(low) {
                (size, 0.0)
            } else if edges.contains(high) {
                (0.0, size)
            } else {
                (size / 2.0, size / 2.0)
            }
        };
        let (u, target_u) = pick(Edges::LEFT, Edges::RIGHT, w);
        let (v, target_v) = pick(Edges::TOP, Edges::BOTTOM, h);
        self.set_anchor(u, v);
        self.drag = (target_u, target_v, 1.0);
        let pointer = self.pointer_scale(x, y);
        self.drag.2 = if pointer > 0.0 {
            self.scale / pointer
        } else {
            1.0
        };
    }

    pub fn drag_edge_to(&mut self, x: f64, y: f64) {
        self.scale_to(self.pointer_scale(x, y) * self.drag.2);
    }

    fn set_anchor(&mut self, u: f64, v: f64) {
        self.anchor = (u, v, self.left + u * self.scale, self.top + v * self.scale);
    }

    /// Projects the pointer offset from the anchor onto the anchor-to-handle direction of the image.
    fn pointer_scale(&self, x: f64, y: f64) -> f64 {
        let (u, v, ax, ay) = self.anchor;
        let dx = self.drag.0 - u;
        let dy = self.drag.1 - v;
        ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)
    }
}

/// Pulls the zoom scale towards its target with a critically damped spring on the logarithm of the scale. Equal wheel
/// notches feel equal at every scale, and notches that arrive during a glide change its speed smoothly.
#[derive(Default)]
pub struct ZoomSpring {
    value: f64,
    target: f64,
    speed: f64,
}

impl ZoomSpring {
    const NOTCH_FACTOR: f64 = 1.1;
    const MIN_STEP: f64 = 0.004;
    const MAX_STEP: f64 = 0.05;
    // Angular frequency per second; the scale arrives after roughly five divided by this many seconds.
    const STIFFNESS: f64 = 26.0;
    const REST_DISTANCE: f64 = 5e-4;
    const REST_SPEED: f64 = 0.01;

    pub fn scale(&self) -> f64 {
        self.value.exp()
    }

    pub fn is_moving(&self) -> bool {
        self.value != self.target || self.speed != 0.0
    }

    /// Moves straight to the scale and stops there, as an edge drag does.
    pub fn jump_to(&mut self, scale: f64) {
        self.value = scale.ln();
        self.target = self.value;
        self.speed = 0.0;
    }

    pub fn notch(&mut self, notches: f64, clamp: impl Fn(f64) -> f64) {
        self.target = clamp(self.target.exp() * Self::NOTCH_FACTOR.powf(notches)).ln();
    }

    /// One implicit step, stable for any step length; the step is clamped so a stalled frame does not leap.
    pub fn step(&mut self, seconds: f64) {
        let k = Self::STIFFNESS;
        let step = seconds.clamp(Self::MIN_STEP, Self::MAX_STEP);
        let pull = step * k * k;
        let damping = 1.0 / (1.0 + 2.0 * step * k + step * pull);
        let mut next =
            ((1.0 + 2.0 * step * k) * self.value + step * self.speed + step * pull * self.target)
                * damping;
        self.speed = (self.speed + pull * (self.target - self.value)) * damping;
        if (self.target - next).abs() < Self::REST_DISTANCE && self.speed.abs() < Self::REST_SPEED {
            next = self.target;
            self.speed = 0.0;
        }
        self.value = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::assert_near;

    fn pin(x: i32, y: i32, width: i32, height: i32) -> PinGeometry {
        PinGeometry::new(Rect {
            x,
            y,
            width,
            height,
        })
    }

    fn image_point_at(pin: &PinGeometry, x: f64, y: f64) -> (f64, f64) {
        ((x - pin.left) / pin.scale, (y - pin.top) / pin.scale)
    }

    fn unclamped(scale: f64) -> f64 {
        scale
    }

    fn run(spring: &mut ZoomSpring, frame_seconds: f64) -> Vec<f64> {
        let mut scales = Vec::new();
        for _ in 0..1000 {
            if !spring.is_moving() {
                break;
            }
            spring.step(frame_seconds);
            scales.push(spring.scale());
        }
        scales
    }

    #[test]
    fn anchor_inside_the_image_stays_under_the_point() {
        let mut pin = pin(100, 50, 400, 200);

        pin.anchor_at(220.0, 130.0);
        pin.scale_to(1.7);

        let (u, v) = image_point_at(&pin, 220.0, 130.0);
        assert_near(u, 120.0, 1e-9);
        assert_near(v, 80.0, 1e-9);
        assert_eq!(pin.edges().width, 680);
    }

    #[test]
    fn edges_move_monotonically_while_zooming() {
        let mut pin = pin(1365, 524, 1457, 711);
        pin.anchor_at(1800.4, 777.7);
        let mut previous = pin.edges();
        let mut scale = 1.0;
        while scale < 2.5 {
            pin.scale_to(scale);
            let edges = pin.edges();
            assert!(edges.x <= previous.x && edges.y <= previous.y);
            assert!(edges.x + edges.width >= previous.x + previous.width);
            assert!(edges.y + edges.height >= previous.y + previous.height);
            previous = edges;
            scale *= 1.013;
        }
    }

    #[test]
    fn dragging_the_right_edge_keeps_the_left_edge_and_the_middle() {
        let mut pin = pin(100, 50, 400, 200);
        pin.begin_edge_drag(Edges::RIGHT, 498.0, 150.0);

        pin.drag_edge_to(698.0, 170.0);

        assert_near(pin.left, 100.0, 1e-9);
        assert_near(pin.top + 200.0 * pin.scale / 2.0, 150.0, 1e-9);
        let width = 400.0 * pin.scale;
        assert!(width > 590.0 && width < 610.0, "{width}");
    }

    #[test]
    fn dragging_a_corner_keeps_the_opposite_corner() {
        let mut pin = pin(100, 50, 400, 200);
        pin.begin_edge_drag(Edges::LEFT | Edges::TOP, 100.0, 50.0);

        pin.drag_edge_to(180.0, 90.0);

        assert_near(pin.left + 400.0 * pin.scale, 500.0, 1e-9);
        assert_near(pin.top + 200.0 * pin.scale, 250.0, 1e-9);
        assert_near(pin.scale, 0.8, 1e-9);
    }

    #[test]
    fn grabbing_an_edge_beside_its_line_does_not_jump() {
        let mut pin = pin(100, 50, 400, 200);
        pin.begin_edge_drag(Edges::BOTTOM, 300.0, 247.0);

        pin.drag_edge_to(300.0, 247.0);

        assert_near(pin.scale, 1.0, 1e-12);
        assert_eq!(
            pin.edges(),
            Rect {
                x: 100,
                y: 50,
                width: 400,
                height: 200
            }
        );
    }

    #[test]
    fn stays_proportional_outside_the_screen() {
        let mut pin = pin(0, 0, 3000, 1500);
        pin.move_to(-2500.0, -1200.0);

        pin.anchor_at(300.0, 200.0);
        pin.scale_to(1.8);

        let edges = pin.edges();
        assert_eq!((edges.width, edges.height), (5400, 2700));
        assert!(edges.x < 0 && edges.y < 0);
    }

    #[test]
    fn scale_is_clamped_to_a_usable_size() {
        let mut pin = pin(0, 0, 400, 200);

        pin.anchor_at(0.0, 0.0);
        pin.scale_to(0.001);

        assert!(200.0 * pin.scale >= 24.0 - 1e-9);
    }

    #[test]
    fn small_images_stop_at_the_maximum_scale() {
        let mut pin = pin(0, 0, 300, 150);

        pin.anchor_at(0.0, 0.0);
        pin.scale_to(100.0);

        assert_eq!(pin.scale, PinGeometry::MAX_SCALE);
    }

    #[test]
    fn each_edge_stays_within_the_texture_limit() {
        let mut pin = pin(0, 0, 3000, 1500);

        pin.anchor_at(0.0, 0.0);
        pin.scale_to(16.0);

        assert_near(3000.0 * pin.scale, PinGeometry::MAX_PIXELS, 1e-6);
        assert_near(1500.0 * pin.scale, PinGeometry::MAX_PIXELS / 2.0, 1e-6);
    }

    #[test]
    fn the_size_limit_wins_over_the_minimum() {
        let pin = pin(0, 0, 20000, 10);

        assert_near(
            pin.clamp_scale(0.001),
            PinGeometry::MAX_PIXELS / 20000.0,
            1e-12,
        );
    }

    #[test]
    fn anchor_outside_the_image_is_moved_onto_its_edge() {
        let mut pin = pin(100, 50, 400, 200);

        pin.anchor_at(90.0, 262.0);
        pin.scale_to(2.0);

        assert_near(pin.left, 100.0, 1e-9);
        assert_near(pin.top + 200.0 * pin.scale, 250.0, 1e-9);
    }

    #[test]
    fn edges_combine_and_contain_only_their_sides() {
        let corner = Edges::LEFT | Edges::TOP;

        assert!(corner.contains(Edges::LEFT) && corner.contains(Edges::TOP));
        assert!(!corner.contains(Edges::RIGHT));
        assert!(!corner.contains(Edges::NONE));
    }

    #[test]
    fn each_notch_multiplies_the_target() {
        let mut spring = ZoomSpring::default();
        spring.jump_to(1.0);

        spring.notch(1.0, unclamped);
        spring.notch(2.0, unclamped);

        assert_near(spring.target.exp(), ZoomSpring::NOTCH_FACTOR.powi(3), 1e-9);
        assert_near(spring.scale(), 1.0, 1e-9);
    }

    #[test]
    fn notches_in_both_directions_cancel() {
        let mut spring = ZoomSpring::default();
        spring.jump_to(2.0);

        spring.notch(1.0, unclamped);
        spring.notch(-1.0, unclamped);

        assert_near(spring.target.exp(), 2.0, 1e-9);
    }

    #[test]
    fn the_target_is_clamped() {
        let mut spring = ZoomSpring::default();
        spring.jump_to(1.0);

        spring.notch(100.0, |s| s.min(8.0));

        assert_near(spring.target.exp(), 8.0, 1e-9);
    }

    #[test]
    fn arrives_without_overshoot_within_a_third_of_a_second() {
        let mut spring = ZoomSpring::default();
        spring.jump_to(1.0);
        spring.notch(1.0, unclamped);

        let scales = run(&mut spring, 1.0 / 60.0);

        assert!((8..=22).contains(&scales.len()), "{}", scales.len());
        assert_near(scales[scales.len() - 1], ZoomSpring::NOTCH_FACTOR, 1e-12);
        for pair in scales.windows(2) {
            assert!(pair[1] >= pair[0] && pair[1] <= ZoomSpring::NOTCH_FACTOR);
        }
    }

    #[test]
    fn zooming_out_approaches_from_above() {
        let mut spring = ZoomSpring::default();
        spring.jump_to(3.0);
        spring.notch(-2.0, unclamped);

        let scales = run(&mut spring, 1.0 / 60.0);

        let target = spring.target.exp();
        for pair in scales.windows(2) {
            assert!(pair[1] <= pair[0] && pair[1] >= target - 1e-12);
        }
    }

    #[test]
    fn a_stalled_frame_moves_no_further_than_the_longest_step() {
        let mut stalled = ZoomSpring::default();
        let mut longest = ZoomSpring::default();
        for spring in [&mut stalled, &mut longest] {
            spring.jump_to(1.0);
            spring.notch(3.0, unclamped);
        }

        stalled.step(1.0);
        longest.step(ZoomSpring::MAX_STEP);

        assert_near(stalled.scale(), longest.scale(), 1e-12);
        assert!(stalled.is_moving());
    }

    #[test]
    fn a_notch_during_a_glide_keeps_the_motion_going_smoothly() {
        let mut spring = ZoomSpring::default();
        spring.jump_to(1.0);
        spring.notch(1.0, unclamped);
        for _ in 0..4 {
            spring.step(1.0 / 60.0);
        }
        let before = spring.scale();
        spring.step(1.0 / 60.0);
        let step_before = spring.scale() - before;

        spring.notch(1.0, unclamped);
        let at = spring.scale();
        spring.step(1.0 / 60.0);

        assert!(spring.scale() - at > step_before);
        assert!(spring.scale() - at < step_before * 3.0);
    }

    #[test]
    fn jump_to_stops_at_once() {
        let mut spring = ZoomSpring::default();
        spring.jump_to(1.0);
        spring.notch(4.0, unclamped);
        spring.step(1.0 / 60.0);

        spring.jump_to(2.5);

        assert_near(spring.scale(), 2.5, 1e-12);
        assert!(!spring.is_moving());
    }
}
