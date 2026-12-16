const MAX_WHILE_ACTIVE: f64 = 0.99;
const MIN_COVERAGE: f64 = 0.05;

/// Combines block streaming and furigana requests into one monotonic progress value. Blocks arrive in reading order,
/// so the translation counts by how far down the image they reach. Readings count by how many have completed out of
/// those requested plus those to be expected for the rest of the image.
#[derive(Clone, Debug, Default)]
pub struct ProgressTracker {
    readings_only: bool,
    covered: f64,
    stream_done: bool,
    readings_requested: u32,
    readings_done: u32,
    shown: f64,
}

impl ProgressTracker {
    pub fn new() -> ProgressTracker {
        ProgressTracker::default()
    }

    /// Progress of readings requested after the translation has completed.
    pub fn for_readings() -> ProgressTracker {
        ProgressTracker {
            readings_only: true,
            stream_done: true,
            ..ProgressTracker::default()
        }
    }

    pub fn is_active(&self) -> bool {
        !self.stream_done || self.readings_done < self.readings_requested
    }

    /// None until the first block arrives. The value never decreases.
    pub fn fraction(&mut self) -> Option<f64> {
        if !self.is_active() {
            return Some(1.0);
        }
        if !self.stream_done && self.covered == 0.0 {
            return None;
        }
        let translated = if self.stream_done { 1.0 } else { self.covered };
        let requested = self.readings_requested as f64;
        let done = self.readings_done as f64;
        let value = if self.readings_only {
            done / requested
        } else if self.readings_requested == 0 {
            translated
        } else {
            let expected = requested / translated.max(MIN_COVERAGE);
            (translated + done / expected) / 2.0
        };
        self.shown = self.shown.max(value.min(MAX_WHILE_ACTIVE));
        Some(self.shown)
    }

    /// bottom is the lower edge of the block as a fraction of the image height.
    pub fn block_received(&mut self, bottom: f64) {
        self.covered = self.covered.max(bottom);
    }

    pub fn stream_completed(&mut self) {
        self.stream_done = true;
    }

    pub fn reading_requested(&mut self) {
        self.readings_requested += 1;
    }

    pub fn reading_completed(&mut self) {
        self.readings_done += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indeterminate_until_the_first_block_arrives() {
        let mut progress = ProgressTracker::new();

        assert!(progress.is_active());
        assert_eq!(progress.fraction(), None);

        progress.block_received(0.25);
        assert_eq!(progress.fraction(), Some(0.25));
    }

    #[test]
    fn streaming_follows_how_far_down_the_blocks_reach() {
        let mut progress = ProgressTracker::new();
        progress.block_received(0.4);
        progress.block_received(0.3);
        assert_eq!(progress.fraction(), Some(0.4));

        progress.block_received(0.7);
        assert_eq!(progress.fraction(), Some(0.7));
    }

    #[test]
    fn readings_are_extrapolated_to_the_rest_of_the_image() {
        let mut progress = ProgressTracker::new();
        progress.block_received(0.5);
        assert_eq!(progress.fraction(), Some(0.5));
        progress.reading_requested();
        progress.reading_requested();
        progress.reading_completed();

        // Two readings for half the image suggest four in all: (0.5 + 1 / 4) / 2 is below what was shown.
        assert_eq!(progress.fraction(), Some(0.5));
        progress.block_received(1.0);
        progress.reading_completed();
        assert_eq!(progress.fraction(), Some(0.99));

        let mut finishing = ProgressTracker::new();
        finishing.block_received(0.5);
        finishing.reading_requested();
        finishing.reading_requested();
        finishing.stream_completed();
        finishing.reading_completed();
        assert_eq!(finishing.fraction(), Some(0.75));
        finishing.reading_completed();
        assert!(!finishing.is_active());
        assert_eq!(finishing.fraction(), Some(1.0));
    }

    #[test]
    fn never_goes_back() {
        let mut progress = ProgressTracker::new();
        progress.block_received(0.8);
        assert_eq!(progress.fraction(), Some(0.8));

        progress.reading_requested();

        assert_eq!(progress.fraction(), Some(0.8));
        progress.stream_completed();
        assert_eq!(progress.fraction(), Some(0.8));
        progress.reading_completed();
        assert_eq!(progress.fraction(), Some(1.0));
    }

    #[test]
    fn stays_below_complete_while_active() {
        let mut progress = ProgressTracker::new();
        progress.block_received(1.0);

        assert!(progress.fraction().unwrap() < 1.0);
    }

    #[test]
    fn readings_after_the_translation_start_from_zero() {
        let mut progress = ProgressTracker::for_readings();
        assert!(!progress.is_active());

        progress.reading_requested();
        progress.reading_requested();
        assert_eq!(progress.fraction(), Some(0.0));

        progress.reading_completed();
        assert_eq!(progress.fraction(), Some(0.5));
        progress.reading_completed();
        assert!(!progress.is_active());
    }
}
