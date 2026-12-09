/// Why a progress write is being considered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncReason {
    /// Playback crossed the 80% watched threshold.
    Threshold,
    Pause,
    Stop,
    Close,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProgressDecision {
    pub episode: u32,
    pub reason: SyncReason,
    /// Watched fraction of the episode, 0..=1.
    pub fraction: f64,
}

/// Decides when progress is worth writing. It never performs I/O.
#[derive(Debug, Clone)]
pub struct ProgressReporter {
    threshold: f64,
    min_interval_ms: i64,
    last_write_ms: Option<i64>,
    last_threshold_episode: Option<u32>,
}

impl Default for ProgressReporter {
    fn default() -> Self {
        Self {
            threshold: 0.8,
            min_interval_ms: 10_000,
            last_write_ms: None,
            last_threshold_episode: None,
        }
    }
}

impl ProgressReporter {
    pub fn with_threshold(mut self, threshold: f64) -> Self {
        self.threshold = threshold.clamp(0.01, 1.0);
        self
    }

    pub fn with_min_interval_ms(mut self, ms: i64) -> Self {
        self.min_interval_ms = ms.max(0);
        self
    }

    pub fn threshold(&self) -> f64 {
        self.threshold
    }

    /// Consider a position report. Returns a decision when a write is due.
    ///
    /// * 80% fires once per episode, even across repeated pause/close events.
    /// * Other reasons fire at most once per `min_interval_ms`, and only when the
    ///   episode has actually started (>1 s) so opening a player does not write 0.
    pub fn consider(
        &mut self,
        episode: u32,
        position_seconds: f64,
        duration_seconds: f64,
        now_ms: i64,
        reason: SyncReason,
    ) -> Option<ProgressDecision> {
        if duration_seconds <= 0.0 || position_seconds <= 1.0 {
            return None;
        }
        let fraction = (position_seconds / duration_seconds).clamp(0.0, 1.0);

        if reason == SyncReason::Threshold {
            if fraction < self.threshold {
                return None;
            }
            if self.last_threshold_episode == Some(episode) {
                return None;
            }
        }

        if let Some(last) = self.last_write_ms {
            if now_ms.saturating_sub(last) < self.min_interval_ms {
                return None;
            }
        }

        self.last_write_ms = Some(now_ms);
        if fraction >= self.threshold {
            self.last_threshold_episode = Some(episode);
        }
        Some(ProgressDecision {
            episode,
            reason,
            fraction,
        })
    }

    /// Force the next report (e.g. after a manual "mark watched").
    pub fn reset(&mut self) {
        self.last_write_ms = None;
        self.last_threshold_episode = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn below_threshold_does_not_fire() {
        let mut r = ProgressReporter::default();
        assert!(r
            .consider(1, 0.79 * 1440.0, 1440.0, 0, SyncReason::Threshold)
            .is_none());
    }

    #[test]
    fn threshold_fires_once_per_episode() {
        let mut r = ProgressReporter::default().with_min_interval_ms(0);
        let d = r
            .consider(3, 0.81 * 1440.0, 1440.0, 1_000, SyncReason::Threshold)
            .unwrap();
        assert_eq!(d.episode, 3);
        assert!(d.fraction >= 0.8);
        // Re-triggering on the same episode is a no-op.
        assert!(r
            .consider(3, 0.9 * 1440.0, 1440.0, 2_000, SyncReason::Threshold)
            .is_none());
        // Next episode can fire.
        assert!(r
            .consider(4, 0.85 * 1440.0, 1440.0, 3_000, SyncReason::Threshold)
            .is_some());
    }

    #[test]
    fn pause_writes_are_debounced() {
        let mut r = ProgressReporter::default();
        assert!(r
            .consider(1, 200.0, 1440.0, 10_000, SyncReason::Pause)
            .is_some());
        assert!(r
            .consider(1, 400.0, 1440.0, 15_000, SyncReason::Pause)
            .is_none());
        assert!(r
            .consider(1, 400.0, 1440.0, 21_000, SyncReason::Pause)
            .is_some());
    }

    #[test]
    fn opening_player_does_not_write_zero() {
        let mut r = ProgressReporter::default();
        assert!(r.consider(1, 0.5, 1440.0, 0, SyncReason::Close).is_none());
        assert!(r.consider(1, 5.0, 1440.0, 0, SyncReason::Close).is_some());
    }

    #[test]
    fn threshold_write_suppresses_immediate_pause_write() {
        let mut r = ProgressReporter::default();
        assert!(r
            .consider(1, 0.85 * 1440.0, 1440.0, 100_000, SyncReason::Threshold)
            .is_some());
        assert!(r
            .consider(1, 0.86 * 1440.0, 1440.0, 102_000, SyncReason::Pause)
            .is_none());
    }

    #[test]
    fn zero_duration_is_ignored() {
        let mut r = ProgressReporter::default();
        assert!(r.consider(1, 100.0, 0.0, 0, SyncReason::Pause).is_none());
    }
}
