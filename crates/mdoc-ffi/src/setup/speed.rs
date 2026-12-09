//! How fast the detector runs on this device: one short detector run timed
//! right after the model installs, kept in the models folder (which stays
//! on the device), then each scan's estimate and the speed ceiling. Speed
//! is per character, not per window: a window holds whole paragraphs, from
//! a few dozen tokens to 512, so a window's time does not carry over from
//! one document to another.
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The timed run's text: a page of a made-up contract, English and
/// Russian, as the documents a phone scans.
pub(super) const PROBE: &str = include_str!("probe.txt");

/// A phone slower than this, per 10,000 characters, is below the floor.
const CEILING_SECONDS: f64 = 600.;
const CEILING_CHARS: usize = 10_000;
/// A page, for Settings' figure per 10 pages: the 37-page legal opinion
/// fixture holds about 3,200 characters a page.
pub(crate) const PAGE_CHARS: usize = 3_000;
/// A scan expected to take longer than this shows its estimate first.
const SHOWN_AFTER_SECONDS: f64 = 60.;

const FILE: &str = "detector-speed.json";

/// The timed run's result on this device.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, uniffi::Record)]
pub struct DetectorSpeed {
    /// Building the detector's sessions, which every scan does.
    pub load_seconds: f64,
    /// Inference per 1,000 characters of the model's windows.
    pub seconds_per_thousand_chars: f64,
}

impl DetectorSpeed {
    /// From one run: its engine load, and its windows' characters and time.
    pub(super) fn measured(load: f64, chars: usize, inference: f64) -> Self {
        Self {
            load_seconds: load,
            seconds_per_thousand_chars: inference * 1000. / chars.max(1) as f64,
        }
    }

    /// Seconds a scan of `chars` characters takes.
    pub(crate) fn seconds(&self, chars: usize) -> f64 {
        self.load_seconds + self.seconds_per_thousand_chars * chars as f64 / 1000.
    }

    /// Past the speed ceiling: the device counts as below the floor.
    pub(crate) fn too_slow(&self) -> bool {
        self.seconds(CEILING_CHARS) > CEILING_SECONDS
    }

    /// "About N minutes on this phone", for a scan expected to take more
    /// than about a minute; `None` for a shorter one.
    pub(crate) fn shown_minutes(&self, chars: usize) -> Option<u32> {
        let seconds = self.seconds(chars);
        (seconds > SHOWN_AFTER_SECONDS).then(|| (seconds / 60.).round().max(1.) as u32)
    }
}

/// What the file keeps: the speed, and the model folder it was timed with,
/// so a new model is timed again.
#[derive(Serialize, Deserialize)]
struct Record {
    model: String,
    speed: DetectorSpeed,
}

pub(super) fn read(root: &Path, model: &str) -> Option<DetectorSpeed> {
    let record: Record = serde_json::from_slice(&std::fs::read(root.join(FILE)).ok()?).ok()?;
    (record.model == model).then_some(record.speed)
}

pub(super) fn write(root: &Path, model: &str, speed: DetectorSpeed) -> std::io::Result<()> {
    std::fs::create_dir_all(root)?;
    let partial = root.join(format!("{FILE}.part"));
    let record = Record {
        model: model.into(),
        speed,
    };
    std::fs::write(&partial, serde_json::to_vec(&record)?)?;
    std::fs::rename(partial, root.join(FILE))
}
