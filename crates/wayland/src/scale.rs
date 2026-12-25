#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScaleTracker {
    factor: u32,
}

impl Default for ScaleTracker {
    fn default() -> Self {
        Self { factor: 1 }
    }
}

impl ScaleTracker {
    #[must_use]
    pub fn new(factor: i32) -> Self {
        Self {
            factor: clamp_scale(factor),
        }
    }

    pub fn update(&mut self, factor: i32) -> bool {
        let next = clamp_scale(factor);
        if next == self.factor {
            return false;
        }
        self.factor = next;
        true
    }

    #[must_use]
    pub fn factor(&self) -> u32 {
        self.factor
    }

    #[must_use]
    pub fn factor_f64(&self) -> f64 {
        f64::from(self.factor)
    }
}

fn clamp_scale(factor: i32) -> u32 {
    u32::try_from(factor.max(1)).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_non_positive_scale_and_reports_changes() {
        let mut tracker = ScaleTracker::new(0);
        assert_eq!(tracker.factor(), 1);
        assert_eq!(tracker.factor_f64(), 1.0);

        assert!(!tracker.update(-2));
        assert!(!tracker.update(1));

        assert!(tracker.update(2));
        assert_eq!(tracker.factor(), 2);
        assert!(!tracker.update(2));
    }
}
