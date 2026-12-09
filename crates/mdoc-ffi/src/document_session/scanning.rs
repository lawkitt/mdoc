//! A phone's scan as the platform sees it: no fixed deadline
//! but a stall guard, a free-memory check at the start, the time left as
//! windows finish, and a pause while the phone is at the critical thermal
//! state.
use super::{JobProgress, JobStage};
use crate::{
    CoreError,
    setup::{DETECTOR_FREE_BYTES, DetectorSpeed},
};
use mdoc_detect::{ScanObserver, ScanProgress};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

/// The device's thermal state, in iOS's four steps. Android maps its
/// statuses onto them: none nominal, light fair, moderate and severe
/// serious, critical and worse critical.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Thermal {
    Nominal,
    Fair,
    Serious,
    Critical,
}

/// Refuses a scan that starts with less memory free than the detector
/// needs, because the system would end the app partway instead.
pub(crate) fn check_free_memory(progress: Option<&dyn JobProgress>) -> Result<(), CoreError> {
    match progress.and_then(|p| p.free_memory()) {
        Some(free) if free < DETECTOR_FREE_BYTES => Err(CoreError::Detect {
            message: "Not enough memory is free to find names right now. Close other apps, then try again.".into(),
        }),
        _ => Ok(()),
    }
}

/// The detector's observer on a phone.
pub(crate) struct PhoneScan<'a> {
    progress: Option<&'a dyn JobProgress>,
    speed: Option<DetectorSpeed>,
    /// When the first window started, after the engine loaded.
    started: Cell<Option<Instant>>,
    /// Since when the scan has been paused to cool down.
    cooling: Cell<Option<Instant>>,
    cooled: Cell<Duration>,
    /// Passes windows and time left on; the timed run passes on only its
    /// pause, as its windows are not the scan the bar shows.
    reports: bool,
}

impl<'a> PhoneScan<'a> {
    pub(crate) fn new(progress: Option<&'a dyn JobProgress>, speed: Option<DetectorSpeed>) -> Self {
        Self {
            progress,
            speed,
            started: Cell::new(None),
            cooling: Cell::new(None),
            cooled: Cell::new(Duration::ZERO),
            reports: true,
        }
    }

    /// For the detector's timed run: memory and heat as a scan, no progress.
    pub(crate) fn quiet(progress: Option<&'a dyn JobProgress>) -> Self {
        Self {
            reports: false,
            ..Self::new(progress, None)
        }
    }

    /// Seconds left: the device's timed run until a fifth of the text is
    /// done, because the first windows are too few to judge a pace by; then
    /// the pace since the first window, time paused to cool down left out.
    fn remaining(&self, scan: ScanProgress) -> Option<u64> {
        let left = scan.chars.saturating_sub(scan.chars_done);
        let seconds = match self.speed {
            Some(speed) if scan.done == 0 => speed.seconds(scan.chars),
            Some(speed) if scan.chars_done * 5 < scan.chars => {
                speed.seconds_per_thousand_chars * left as f64 / 1000.
            }
            _ if scan.done == 0 => return None,
            _ => {
                let elapsed = self
                    .started
                    .get()?
                    .elapsed()
                    .saturating_sub(self.cooled.get());
                elapsed.as_secs_f64() * left as f64 / scan.chars_done.max(1) as f64
            }
        };
        Some(seconds.round() as u64)
    }
}

impl ScanObserver for PhoneScan<'_> {
    fn progress(&self, scan: ScanProgress) {
        let Some(progress) = self.progress.filter(|_| self.reports) else {
            return;
        };
        progress.advanced(scan.done as u64, scan.windows as u64);
        if let Some(seconds) = self.remaining(scan) {
            progress.remaining(seconds);
        }
    }

    /// Paused at the critical state; going on once the phone has cooled to
    /// serious or below.
    fn paused(&self) -> bool {
        // Asked first right before the first window: the pace starts there.
        if self.started.get().is_none() {
            self.started.set(Some(Instant::now()));
        }
        let Some(progress) = self.progress else {
            return false;
        };
        let critical = progress.thermal() == Thermal::Critical;
        match (critical, self.cooling.get()) {
            (true, None) => {
                self.cooling.set(Some(Instant::now()));
                progress.stage(JobStage::CoolingDown);
            }
            (false, Some(since)) => {
                self.cooled.set(self.cooled.get() + since.elapsed());
                self.cooling.set(None);
                progress.stage(JobStage::Scanning);
            }
            _ => {}
        }
        critical
    }
}
