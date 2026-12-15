//! Notification snooze for 1 hour, with automatic expiry.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const SNOOZE_DURATION: Duration = Duration::from_secs(3600);

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

#[derive(Clone, Copy, Default)]
pub struct Snooze {
    /// Unix time when the snooze ends.
    pub until: Option<f64>,
}

impl Snooze {
    pub fn is_snoozed(&self) -> bool {
        self.until.is_some_and(|u| now() < u)
    }

    pub fn snooze(&mut self) {
        self.until = Some(now() + SNOOZE_DURATION.as_secs_f64());
    }

    pub fn unsnooze(&mut self) {
        self.until = None;
    }

    /// Returns true if snoozed after the toggle.
    pub fn toggle(&mut self) -> bool {
        if self.is_snoozed() {
            self.unsnooze();
            false
        } else {
            self.snooze();
            true
        }
    }

    pub fn remaining_secs(&self) -> u64 {
        self.until.map_or(0, |u| (u - now()).max(0.0) as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_and_expiry() {
        let mut s = Snooze::default();
        assert!(!s.is_snoozed());
        assert!(s.toggle());
        assert!(s.is_snoozed());
        assert!(s.remaining_secs() > 3590);
        assert!(!s.toggle());
        assert!(!s.is_snoozed());
        s.until = Some(now() - 1.0);
        assert!(!s.is_snoozed());
        assert_eq!(s.remaining_secs(), 0);
    }
}
