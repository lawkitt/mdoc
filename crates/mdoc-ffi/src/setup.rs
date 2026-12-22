//! The bindings of the core's model setup (`mdoc_session::setup`).
use crate::{
    CoreError,
    document_session::{JobProgress, Progress},
};
use mdoc_session::Setup as CoreSetup;
pub use mdoc_session::{
    DetectorPaths, DetectorSpeed, FloorReason, ModelFile, ModelId, ModelInfo, OcrMeasurement,
    OcrPaths, Runtimes,
};
use std::sync::Arc;

/// The models that fit the device: the core's `Setup`.
#[derive(uniffi::Object)]
pub struct Setup(pub(crate) Arc<CoreSetup>);

/// Why a device offers no detector.
#[uniffi::remote(Enum)]
pub enum FloorReason {
    /// Under `DETECTOR_FLOOR_BYTES` of RAM.
    Memory,
    /// Its timed run is past the speed ceiling.
    Speed,
}

/// A downloadable model. Structured rules need none and run everywhere.
#[uniffi::remote(Enum)]
pub enum ModelId {
    /// GLiNER2 PII, FP16: the detector.
    Gliner2Fp16,
    /// PP-OCR, reading English.
    OcrEnglish,
    /// PP-OCR, reading English and Russian.
    OcrEnglishRussian,
}

/// One pinned file of a model.
#[uniffi::remote(Record)]
pub struct ModelFile {
    /// Where it goes in the model's folder; `install` names files by it.
    pub path: String,
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
}

#[uniffi::remote(Record)]
pub struct ModelInfo {
    pub id: ModelId,
    /// The model's name, as Settings shows it on desktop.
    pub name: String,
    /// What it does for the user: "Detector" or the languages it reads.
    pub title: String,
    pub bytes: u64,
    pub files: Vec<ModelFile>,
    /// Whether this device may offer it.
    pub offered: bool,
    /// Every file is in place at its pinned size.
    pub installed: bool,
    /// Bytes still to download.
    pub missing_bytes: u64,
}

/// What `DocumentSession::scan` runs the detector on.
#[uniffi::remote(Record)]
pub struct DetectorPaths {
    /// The GLiNER2 model folder.
    pub model: String,
    pub onnx: String,
    /// This device's timed run, once there is one: the scan's estimates.
    pub speed: Option<DetectorSpeed>,
}

/// What `DocumentSession::import_file` recognizes with.
#[uniffi::remote(Record)]
pub struct OcrPaths {
    /// The OCR root, in the desktop layout (`models/<id>/<revision>/…`).
    pub root: String,
    pub model: ModelId,
    pub pdfium: String,
    pub onnx: String,
}

/// One [`measure_ocr`] run.
#[uniffi::remote(Record)]
pub struct OcrMeasurement {
    pub markdown: String,
    /// Every recognized span's text, one per line.
    pub recognition: String,
    /// Wall time of the conversion, the engine's loading included.
    pub seconds: f64,
}

/// The native libraries the core loads.
#[uniffi::remote(Record)]
pub struct Runtimes {
    pub pdfium: String,
    pub onnx: String,
}

/// The timed run's result on this device.
#[uniffi::remote(Record)]
pub struct DetectorSpeed {
    /// Building the detector's sessions, which every scan does.
    pub load_seconds: f64,
    /// Inference per 1,000 characters of the model's windows.
    pub seconds_per_thousand_chars: f64,
}

#[uniffi::export]
impl Setup {
    /// Models under `models_root`, for a device with `physical_memory_bytes`
    /// of RAM (iOS: `ProcessInfo.physicalMemory`).
    #[uniffi::constructor]
    pub fn new(models_root: String, physical_memory_bytes: u64) -> Arc<Self> {
        Arc::new(Self(CoreSetup::new(models_root, physical_memory_bytes)))
    }

    /// Every model, offered or not, in setup order.
    pub fn catalog(&self) -> Vec<ModelInfo> {
        self.0.catalog()
    }

    /// Whether this device may offer `model`: OCR everywhere, the detector
    /// above the floor.
    pub fn offers(&self, model: ModelId) -> bool {
        self.0.offers(model)
    }

    /// Why this device offers no detector: too little RAM, or a timed run
    /// past the speed ceiling. `None` when it offers one.
    pub fn below_floor(&self) -> Option<FloorReason> {
        self.0.below_floor()
    }

    /// This device's timed detector run, once `time_detector` has run for
    /// the installed model.
    pub fn detector_speed(&self) -> Option<DetectorSpeed> {
        self.0.detector_speed()
    }

    /// Seconds a scan of 10 pages takes on this device, for Settings.
    pub fn ten_pages_seconds(&self) -> Option<u64> {
        self.0.ten_pages_seconds()
    }

    /// Time one short detector run and keep the result: the platform calls
    /// it right after the detector installs, or before the first scan of a
    /// detector installed untimed, off the main thread. It runs as
    /// a scan does: it needs the memory free, pauses while the phone is too
    /// hot (both through `progress`) and stops at `cancel_timing`. A device
    /// past the speed ceiling counts as below the floor from then on, and
    /// the model it cannot use is removed. `None` when the detector is not
    /// installed or not offered here.
    pub fn time_detector(
        &self,
        runtimes: Runtimes,
        progress: Option<Box<dyn JobProgress>>,
    ) -> Result<Option<DetectorSpeed>, CoreError> {
        self.0
            .time_detector(runtimes, progress.map(Progress::boxed))
    }

    /// Stops the running `time_detector`, or the next one if none runs yet.
    pub fn cancel_timing(&self) {
        self.0.cancel_timing()
    }

    /// Install `downloaded`, the platform's download of `model`'s file
    /// `file`: checked against the pinned size and SHA-256, then moved into
    /// the model folder in one step. A wrong file is refused and left where
    /// it is; nothing in the model folder changes.
    pub fn install(
        &self,
        model: ModelId,
        file: String,
        downloaded: String,
    ) -> Result<ModelInfo, CoreError> {
        self.0.install(model, file, downloaded)
    }

    /// The detector's paths once it is installed and offered here.
    pub fn detector_paths(&self, runtimes: Runtimes) -> Option<DetectorPaths> {
        self.0.detector_paths(runtimes)
    }

    /// OCR's paths for `model` once it is installed.
    pub fn ocr_paths(&self, model: ModelId, runtimes: Runtimes) -> Option<OcrPaths> {
        self.0.ocr_paths(model, runtimes)
    }
}

/// Measurement only, never called by the app: the PDF at `pdf` recognized
/// with `paths` as an import would, but rendered at `dpi` (the iOS
/// resolution test, `OCRResolutionTests`).
#[uniffi::export]
pub fn measure_ocr(paths: OcrPaths, pdf: String, dpi: u16) -> Result<OcrMeasurement, CoreError> {
    mdoc_session::measure_ocr(paths, pdf, dpi)
}

/// The runtimes that ship inside the app. iOS: linked into it. Android: the
/// APK's own `libpdfium.so` and `libonnxruntime.so` beside this library in
/// the app's native library folder, which needs the APK to extract its
/// libraries (`useLegacyPackaging`): PDFium is opened by file path. Elsewhere
/// there are none, and callers pass the desktop's
/// downloaded libraries instead.
#[uniffi::export]
pub fn linked_runtimes() -> Result<Runtimes, CoreError> {
    mdoc_session::linked_runtimes()
}
