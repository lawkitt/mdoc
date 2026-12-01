//! The time the Vault stamps its records with: the system's, unless the dev
//! renderer pinned its own (#1478). The pinned clock is compiled only into
//! debug builds with the `headless-renders` feature.

/// Seconds since the Unix epoch, to stamp a record with. Under the pinned
/// render clock each call is a second later, so no two stamps are equal.
pub(crate) fn now() -> u64 {
    #[cfg(all(debug_assertions, feature = "headless-renders"))]
    if let Some(stamp) = RENDERS.stamp() {
        return stamp;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(all(debug_assertions, feature = "headless-renders"))]
use renders::RENDERS;
#[cfg(all(debug_assertions, feature = "headless-renders"))]
pub use renders::{pin_clock_for_renders, stamp_for_renders, time_for_renders};

#[cfg(all(debug_assertions, feature = "headless-renders"))]
mod renders {
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Where a pinned clock starts: 27 November 2026, 12:00 UTC.
    const START: u64 = 1_795_780_800;

    pub(super) static RENDERS: RenderClock = RenderClock(AtomicU64::new(0));

    /// Seconds since the Unix epoch; zero until pinned.
    pub(super) struct RenderClock(AtomicU64);

    impl RenderClock {
        fn pin(&self) {
            self.0.store(START, Ordering::SeqCst);
        }
        fn time(&self) -> Option<u64> {
            Some(self.0.load(Ordering::SeqCst)).filter(|&at| at != 0)
        }
        /// The time for a record: the clock's, which then moves on a second.
        pub(super) fn stamp(&self) -> Option<u64> {
            self.0
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |at| {
                    (at != 0).then_some(at + 1)
                })
                .ok()
        }
    }

    /// Dev renders only: set the clock, for this whole process, to its fixed
    /// start. From there only a stamp moves it, one second each, so pictures
    /// don't depend on the day or on how fast a run goes, and records stamped
    /// in turn keep that order.
    pub fn pin_clock_for_renders() {
        RENDERS.pin();
    }

    /// The pinned clock's time; `None` until it is pinned.
    pub fn time_for_renders() -> Option<u64> {
        RENDERS.time()
    }

    /// The pinned clock's next stamp; `None` until it is pinned.
    pub fn stamp_for_renders() -> Option<u64> {
        RENDERS.stamp()
    }

    /// On a clock of their own: a test never pins the process's.
    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn an_unpinned_clock_gives_no_time() {
            let clock = RenderClock(AtomicU64::new(0));
            assert_eq!((clock.stamp(), clock.time()), (None, None));
        }

        #[test]
        fn only_a_stamp_moves_a_pinned_clock_and_no_two_stamps_are_equal() {
            let clock = RenderClock(AtomicU64::new(0));
            clock.pin();
            assert_eq!((clock.time(), clock.time()), (Some(START), Some(START)));
            assert_eq!(clock.stamp(), Some(START));
            assert_eq!(clock.stamp(), Some(START + 1));
            assert_eq!(clock.time(), Some(START + 2));
            clock.pin();
            assert_eq!(clock.time(), Some(START));
        }
    }
}
