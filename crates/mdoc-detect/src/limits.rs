//! How long a scan may run, and its pause for heat. Desktop stops a scan
//! two minutes after it starts. A phone lets a scan run to the end and
//! stops only one that makes no progress for a minute, because older
//! phones need several minutes for a long document. While the platform
//! asks the scan to pause (a phone at the critical thermal state), the scan
//! waits between windows and the wait counts toward neither limit.
use super::DetectError;
use std::{
    cell::Cell,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// How long a scan may run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanLimit {
    /// Stop once the scan has run this long.
    Total(Duration),
    /// Stop once the scan has gone this long without finishing a step.
    Stall(Duration),
}

impl ScanLimit {
    /// Desktop's two-minute cooperative deadline.
    pub const DESKTOP: Self = Self::Total(Duration::from_secs(120));
    /// A phone's stall guard.
    pub const PHONE: Self = Self::Stall(Duration::from_secs(60));
}

/// Model windows a scan has finished, out of all of the source's windows. A
/// window repeated word for word runs and counts once. `chars` counts the
/// characters of those windows, so time per character can be measured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScanProgress {
    pub done: usize,
    pub windows: usize,
    pub chars_done: usize,
    pub chars: usize,
}

/// What a scan tells the caller and asks it, on the scanning thread.
pub trait ScanObserver {
    /// Once with no window done when the windows are known, then after
    /// each window.
    fn progress(&self, _progress: ScanProgress) {}
    /// Asked between windows: while true the scan waits.
    fn paused(&self) -> bool {
        false
    }
}

/// A closure as an observer that never pauses.
impl<F: Fn(ScanProgress)> ScanObserver for F {
    fn progress(&self, progress: ScanProgress) {
        self(progress)
    }
}

/// How often a paused scan asks again whether it may go on.
const PAUSE_POLL: Duration = Duration::from_millis(500);

/// One scan's clock against its [`ScanLimit`].
pub(crate) struct Clock {
    /// `Instant::now`, or a test's time set by hand.
    now: fn() -> Instant,
    started: Instant,
    limit: ScanLimit,
    /// When the scan last finished a step or came out of a pause.
    last: Cell<Instant>,
    /// Time spent paused, which the total limit does not count.
    paused: Cell<Duration>,
}

impl Clock {
    pub(crate) fn new(limit: ScanLimit) -> Self {
        Self::telling(Instant::now, limit)
    }

    fn telling(now: fn() -> Instant, limit: ScanLimit) -> Self {
        let started = now();
        Self {
            now,
            started,
            limit,
            last: Cell::new(started),
            paused: Cell::new(Duration::ZERO),
        }
    }

    /// Cancelled, or past the limit.
    pub(crate) fn check(&self, cancel: &AtomicBool) -> Result<(), DetectError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(DetectError::Cancelled);
        }
        let now = (self.now)();
        match self.limit {
            ScanLimit::Total(limit) if now - self.started > limit + self.paused.get() => {
                Err(DetectError::TooSlow)
            }
            ScanLimit::Stall(limit) if now - self.last.get() > limit => Err(DetectError::Stalled),
            _ => Ok(()),
        }
    }

    /// The scan finished a step: the stall guard starts over.
    pub(crate) fn advanced(&self) {
        self.last.set((self.now)());
    }

    /// A step returned: checked against the limit first, so a step that ran
    /// past it stops the scan rather than counting as progress.
    pub(crate) fn step_done(&self, cancel: &AtomicBool) -> Result<(), DetectError> {
        self.check(cancel)?;
        self.advanced();
        Ok(())
    }

    /// Waits while `observer` asks the scan to pause, until cancelled. The
    /// wait counts toward neither limit.
    pub(crate) fn wait_out_pause(
        &self,
        cancel: &AtomicBool,
        observer: &dyn ScanObserver,
    ) -> Result<(), DetectError> {
        self.wait_out_pause_every(cancel, observer, PAUSE_POLL)
    }

    fn wait_out_pause_every(
        &self,
        cancel: &AtomicBool,
        observer: &dyn ScanObserver,
        poll: Duration,
    ) -> Result<(), DetectError> {
        let start = (self.now)();
        let mut waited = false;
        while observer.paused() {
            waited = true;
            if cancel.load(Ordering::Relaxed) {
                return Err(DetectError::Cancelled);
            }
            std::thread::sleep(poll);
        }
        if waited {
            self.paused.set(self.paused.get() + ((self.now)() - start));
            self.advanced();
        }
        self.check(cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        static NOW: Cell<Instant> = Cell::new(Instant::now());
    }

    /// Moves the time every clock of [`by_hand`] tells.
    fn pass(seconds: u64) {
        NOW.set(NOW.get() + Duration::from_secs(seconds));
    }

    fn by_hand(limit: ScanLimit) -> Clock {
        Clock::telling(|| NOW.get(), limit)
    }

    #[test]
    fn desktop_stops_two_minutes_after_the_start_whatever_the_progress() {
        let cancel = AtomicBool::new(false);
        let clock = by_hand(ScanLimit::DESKTOP);
        pass(119);
        assert!(clock.step_done(&cancel).is_ok());
        pass(2);
        assert!(matches!(clock.check(&cancel), Err(DetectError::TooSlow)));
    }

    #[test]
    fn a_phone_runs_past_two_minutes_while_it_progresses_and_stops_after_a_minute_without() {
        let cancel = AtomicBool::new(false);
        let clock = by_hand(ScanLimit::PHONE);
        for _ in 0..3 {
            pass(59);
            assert!(clock.step_done(&cancel).is_ok());
        }
        pass(61);
        assert!(matches!(clock.check(&cancel), Err(DetectError::Stalled)));
    }

    /// Too hot for three minutes, asked once a minute.
    struct Hot(Cell<usize>);
    impl ScanObserver for Hot {
        fn paused(&self) -> bool {
            let left = self.0.get();
            if left > 0 {
                self.0.set(left - 1);
                pass(60);
            }
            left > 0
        }
    }

    #[test]
    fn a_pause_longer_than_the_limit_stops_neither_limit() {
        let cancel = AtomicBool::new(false);
        for limit in [ScanLimit::DESKTOP, ScanLimit::PHONE] {
            let clock = by_hand(limit);
            pass(50);
            let hot = Hot(Cell::new(3));
            clock
                .wait_out_pause_every(&cancel, &hot, Duration::ZERO)
                .unwrap();
            assert_eq!(hot.0.get(), 0, "it waited until the observer let it go");
            pass(50);
            assert!(clock.check(&cancel).is_ok(), "{limit:?}");
        }
    }

    #[test]
    fn cancelling_ends_a_pause() {
        struct Always;
        impl ScanObserver for Always {
            fn paused(&self) -> bool {
                true
            }
        }
        let clock = Clock::new(ScanLimit::PHONE);
        assert!(matches!(
            clock.wait_out_pause_every(&AtomicBool::new(true), &Always, Duration::ZERO),
            Err(DetectError::Cancelled)
        ));
    }
}
