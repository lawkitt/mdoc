//! Experimental, offline GLiNER2 integration. Network access belongs only to
//! explicit setup. One bounded scan runs at a time; each scan drops its engine.
#![forbid(unsafe_code)]
pub mod external;
mod limits;
pub mod lists;
pub mod recognition;
mod rules;
mod structured;
mod urls;
mod windows;
use gliner2_rs::{
    ExecutionMode, InferenceParams, SchemaTask, SpanConfig, SpanEngine,
    processor::SchemaTransformer,
};
use limits::Clock;
pub use limits::{ScanLimit, ScanObserver, ScanProgress};
use mdoc_pii::{Category, Detection};
use serde::{Deserialize, Serialize};

/// Why detection setup, its checks or a scan failed.
#[derive(Debug, thiserror::Error)]
pub enum DetectError {
    #[error(transparent)]
    Permit(#[from] mdoc_import::model_work::PermitError),
    #[error(transparent)]
    Download(#[from] mdoc_import::model_download::DownloadError),
    #[error(transparent)]
    Runtime(#[from] mdoc_import::ocr::SetupError),
    #[error("Could not find local application storage.")]
    NoStorage,
    #[error("Automatic scanning is unavailable on this platform. Manual review is available.")]
    SetupUnsupported,
    #[error("Automatic scanning is unavailable on this platform.")]
    ScanUnsupported,
    #[error("Detection threshold must be finite and between 0 and 1.")]
    InvalidThreshold,
    #[error("Set up the experimental model before scanning.")]
    NotSetUp,
    #[error(
        "Automatic scanning supports up to 2 MiB. Add selections manually in larger documents."
    )]
    TooLarge,
    #[error("Another document is scanning. Retry when it finishes.")]
    Busy,
    #[error("Scan cancelled.")]
    Cancelled,
    #[error("Scan exceeded two minutes. Review a smaller document or add selections manually.")]
    TooSlow,
    #[error(
        "The scan made no progress for a minute and stopped. Try again, or mark names by selecting them."
    )]
    Stalled,
    #[error(
        "A source word exceeds the model token limit. Add selections manually; no partial scan was accepted."
    )]
    WordTooLong,
    #[error("Detector returned invalid source offsets; scan discarded.")]
    InvalidOffsets,
    /// GLiNER2 or its tokenizer failed, in its words.
    #[error("{0}")]
    Engine(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}
use windows::bounded_windows;

use std::{
    fs,
    ops::Range,
    path::{Path, PathBuf},
    sync::{Mutex, atomic::AtomicBool},
    time::{Duration, Instant},
};

pub const SUPPORTED: bool = mdoc_import::ocr::SUPPORTED;

/// A name column's cell's score, as a `context` rule's value has (#397).
const COLUMN_SCORE: f32 = 0.95;

/// The score of bare initials after a person's role, and of their repeats
/// (#491), as a `context` rule's value has.
const ROLE_INITIALS_SCORE: f32 = 0.95;

/// Guess a manual selection's category without a model, correctable in the
/// popup: a structured rule covering exactly the selection
/// (evaluated on its line, so labels count), else the rule pack's guesses (a
/// date, a phone, a legal form, a name shape for Person), else a person where
/// a title stands before it ("mrs penhallow"), else Other.
pub fn guess_category(source: &str, range: std::ops::Range<usize>) -> Category {
    let line_start = source[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = source[range.end..]
        .find('\n')
        .map_or(source.len(), |i| range.end + i);
    let line = &source[line_start..line_end];
    let local = range.start - line_start..range.end - line_start;
    if let Some(detection) = structured::scan(line)
        .into_iter()
        .find(|d| d.range == local)
    {
        return detection.category;
    }
    if urls::whole(&source[range.clone()]) {
        return Category::Url;
    }
    let marked = &source[range];
    rules::guess(marked).unwrap_or_else(|| {
        let word = marked.starts_with(char::is_alphabetic);
        match word && rules::ends_with_title(&line[..local.start]) {
            true => Category::Person,
            false => Category::Other,
        }
    })
}

const MAX_SOURCE_BYTES: usize = 2 * 1024 * 1024;
const MAX_INPUT_TOKENS: usize = 512;
static INFERENCE: Mutex<()> = Mutex::new(());

const FAMILIES: &[&[(&str, Category)]] = &[
    &[
        ("person", Category::Person),
        ("full_name", Category::Person),
    ],
    &[("organization", Category::Organization)],
    &[
        ("email", Category::Email),
        ("phone_number", Category::Phone),
        ("address", Category::Address),
    ],
    &[
        ("passport_number", Category::Identity),
        ("national_id_number", Category::Identity),
        ("tax_id", Category::Tax),
    ],
    &[
        ("bank_account", Category::Bank),
        ("iban", Category::Bank),
        ("routing_number", Category::Bank),
    ],
];

#[derive(Deserialize)]
pub struct Manifest {
    pub id: String,
    pub revision: String,
    pub repository: String,
    pub license: String,
    pub files: Vec<Artifact>,
}
#[derive(Deserialize)]
pub struct Artifact {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    pub url: String,
    /// The file as setup re-saves it, weights beside it (the encoder only).
    #[serde(default)]
    pub external_data: Option<external::ExternalData>,
}

impl Artifact {
    /// The upstream file's pin.
    fn pin(&self) -> external::Pin {
        external::Pin {
            bytes: self.bytes,
            sha256: self.sha256.clone(),
        }
    }

    /// Re-saved with external data, at its pinned sizes, under `root`.
    fn converted(&self, root: &Path) -> bool {
        self.external_data
            .as_ref()
            .is_some_and(|pins| external::present(&root.join(&self.path), pins))
    }
}

/// Whether `artifact` is still to download into `root`: neither the
/// upstream file nor its re-saved layout is there at its pinned sizes.
pub fn artifact_missing(root: &Path, artifact: &Artifact) -> bool {
    mdoc_import::model_download::missing(&root.join(&artifact.path), artifact.bytes)
        && !artifact.converted(root)
}

/// Re-save each upstream encoder under `root` with its weights in a file
/// beside it ([`external`]); a converted or absent encoder is left alone.
/// The caller holds model admission. A failure keeps the verified upstream
/// layout, which still loads, only with about twice the memory.
pub fn convert_at(
    root: &Path,
    model: mdoc_store::settings::PiiModel,
    check: &dyn Fn() -> Result<(), DetectError>,
) -> Result<(), DetectError> {
    for artifact in manifest_for(model).files {
        let Some(pins) = &artifact.external_data else {
            continue;
        };
        let path = root.join(&artifact.path);
        if !mdoc_import::model_download::missing(&path, artifact.bytes) {
            external::convert(&path, &artifact.pin(), pins, check)?;
        }
    }
    Ok(())
}

pub fn manifest_for(model: mdoc_store::settings::PiiModel) -> Manifest {
    let source = match model {
        mdoc_store::settings::PiiModel::Fp16 => {
            include_str!("../../../resources/pseudonymization-model.json")
        }
        mdoc_store::settings::PiiModel::Fp32 => {
            include_str!("../../../resources/pseudonymization-fp32-model.json")
        }
    };
    serde_json::from_str(source).expect("pinned model manifest")
}
pub fn precision(model: mdoc_store::settings::PiiModel) -> gliner2_rs::Precision {
    match model {
        mdoc_store::settings::PiiModel::Fp16 => gliner2_rs::Precision::Fp16,
        mdoc_store::settings::PiiModel::Fp32 => gliner2_rs::Precision::Fp32,
    }
}
/// Attribution for exactly the files setup offers, including ONNX exports.
pub fn source_and_license(model: mdoc_store::settings::PiiModel) -> (String, String) {
    let manifest = manifest_for(model);
    (
        format!("Hugging Face · {}", manifest.repository),
        manifest.license,
    )
}
/// The pinned export's id and revision, as its folder is named
/// ("gliner2-pii-fp16-e5948986"); recognition snapshots record it.
pub fn model_name(model: mdoc_store::settings::PiiModel) -> String {
    let manifest = manifest_for(model);
    format!("{}-{}", manifest.id, &manifest.revision[..8])
}
pub fn root_for(model: mdoc_store::settings::PiiModel) -> Result<PathBuf, DetectError> {
    mdoc_store::app_paths::data_local_dir()
        .map(|root| root.join("mdoc/pseudonymization").join(model_name(model)))
        .ok_or(DetectError::NoStorage)
}

/// Model files and the shared runtime, matching `check_reserved`. A
/// re-saved encoder's data file is listed too, so an install that kept the
/// upstream layout reads as incomplete and is checked again.
pub fn model_files(
    root: &Path,
    ocr_root: &Path,
    model: mdoc_store::settings::PiiModel,
) -> Vec<PathBuf> {
    manifest_for(model)
        .files
        .iter()
        .flat_map(|file| {
            let path = root.join(&file.path);
            let data = file
                .external_data
                .as_ref()
                .map(|_| external::data_path(&path));
            std::iter::once(path).chain(data)
        })
        .chain(std::iter::once(mdoc_import::ocr::onnx_runtime_path(
            ocr_root,
        )))
        .collect()
}
/// Bytes setup still needs for `model` under `root` (see [`root_for`]),
/// including the shared ONNX Runtime under `ocr_root` (`ocr::root`). Without
/// a root, everything is still to download.
pub fn pending(
    model: mdoc_store::settings::PiiModel,
    root: Option<&Path>,
    ocr_root: Option<&Path>,
) -> mdoc_import::model_download::Pending {
    let files = manifest_for(model).files;
    let missing: Vec<u64> = files
        .iter()
        .filter(|file| root.is_none_or(|root| artifact_missing(root, file)))
        .map(|file| file.bytes)
        .collect();
    mdoc_import::model_download::Pending {
        full: files.iter().map(|file| file.bytes).sum::<u64>()
            + mdoc_import::ocr::onnx_runtime_size(),
        model: missing.iter().sum(),
        runtime: mdoc_import::ocr::onnx_runtime_pending(ocr_root),
    }
}
/// Every file against its pin; an encoder in either layout.
fn verify_model(root: &Path, model: mdoc_store::settings::PiiModel) -> Result<(), DetectError> {
    for artifact in manifest_for(model).files {
        let path = root.join(&artifact.path);
        match &artifact.external_data {
            Some(pins) if external::present(&path, pins) => external::verify(&path, pins)?,
            _ => mdoc_import::model_download::verify(&path, artifact.bytes, &artifact.sha256)?,
        }
    }
    Ok(())
}
pub fn setup_config(
    config: &mdoc_store::settings::PiiConfig,
    progress: &mdoc_import::model_download::Progress,
) -> Result<(), DetectError> {
    if !SUPPORTED {
        return Err(DetectError::SetupUnsupported);
    }
    let _permit =
        mdoc_import::model_work::Permit::acquire_for("installing pseudonymization model")?;
    setup_reserved(config, progress).map(|_| ())
}
/// The caller retains model admission through publishing its setup result.
/// Metadata is captured after downloads, immediately before final validation.
pub fn setup_reserved(
    config: &mdoc_store::settings::PiiConfig,
    progress: &mdoc_import::model_download::Progress,
) -> Result<mdoc_store::model_state::Files, DetectError> {
    if !SUPPORTED {
        return Err(DetectError::SetupUnsupported);
    }
    let root = root_for(config.model)?;
    fs::create_dir_all(&root)?;
    for artifact in manifest_for(config.model).files {
        if let Some(pins) = &artifact.external_data
            && artifact.converted(&root)
            && external::verify(&root.join(&artifact.path), pins).is_ok()
        {
            continue;
        }
        mdoc_import::model_download::fetch(
            &artifact.url,
            artifact.bytes,
            &artifact.sha256,
            &root.join(&artifact.path),
            progress,
        )?;
    }
    progress.check()?;
    progress.phase("Preparing model");
    convert_at(&root, config.model, &|| Ok(progress.check()?))?;
    mdoc_import::ocr::onnx_runtime_with_progress(progress)?;
    let licenses = root.join("licenses");
    fs::create_dir_all(&licenses)?;
    for (name, text) in [
        (
            "Apache-2.0.txt",
            include_str!("../../../resources/gliner2-license.txt"),
        ),
        (
            "gliner2-NOTICE.txt",
            include_str!("../../../resources/gliner2-notice.txt"),
        ),
        (
            "Microsoft-MIT.txt",
            include_str!("../../../resources/pseudonymization-microsoft-license.txt"),
        ),
    ] {
        fs::write(licenses.join(name), text)?;
    }
    fs::write(
        licenses.join("MODEL-NOTICE.txt"),
        format!(
            "Experimental unmodified {}.\nExport: Jugaad s.r.l., e594898629d452e8311796f5f329c7edbeda907c, Apache-2.0.\nBase: Fastino GLiNER2 privacy PII, 1cb4166094dc58fa8d836429f060d6c95f62b495, Apache-2.0.\nEncoder: Microsoft mDeBERTa-v3-base, MIT.\nPinned model card retained in README.md. Shared ONNX notices: mdoc/ocr/v1/licenses/onnx.\n",
            config.model.name()
        ),
    )?;
    progress.phase("Checking runtime");
    progress.check()?;
    let before = mdoc_store::model_state::Files::read(&model_files(
        &root,
        &mdoc_import::ocr::root()?,
        config.model,
    ));
    check_engine(&root, config.model)?;
    progress.check()?;
    Ok(before)
}
fn check_engine(root: &Path, model: mdoc_store::settings::PiiModel) -> Result<(), DetectError> {
    check_engine_in(root, &mdoc_import::ocr::root()?, model)
}
fn check_engine_in(
    root: &Path,
    ocr_root: &Path,
    model: mdoc_store::settings::PiiModel,
) -> Result<(), DetectError> {
    verify_model(root, model)?;
    mdoc_import::ocr::load_onnx_runtime(&mdoc_import::ocr::onnx_runtime_in(ocr_root)?)?;
    let _engine = SpanEngine::new(
        SpanConfig::new(root)
            .with_precision(precision(model))
            .with_execution(ExecutionMode::Standard)
            .with_intra_threads(intra_threads()),
    )
    .map_err(|e| DetectError::Engine(e.to_string()))?;
    Ok(())
}
pub fn check_reserved(model: mdoc_store::settings::PiiModel) -> Result<bool, DetectError> {
    if !SUPPORTED || cfg!(test) {
        return Ok(false);
    }
    check_reserved_in(&root_for(model)?, &mdoc_import::ocr::root()?, model)
}

/// The real reserved check with explicit roots; never reads the user's profile in tests.
pub fn check_reserved_in(
    root: &Path,
    ocr_root: &Path,
    model: mdoc_store::settings::PiiModel,
) -> Result<bool, DetectError> {
    match fs::metadata(root) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
        Ok(_) => {}
    }
    let result = check_engine_in(root, ocr_root, model);
    match result {
        Err(DetectError::Download(error)) if error.is_missing() => return Ok(false),
        Err(DetectError::Runtime(error)) if error.is_missing() => return Ok(false),
        other => other?,
    }
    Ok(true)
}
pub fn remove_model(model: mdoc_store::settings::PiiModel) -> Result<(), DetectError> {
    let _permit = mdoc_import::model_work::Permit::acquire_for("removing pseudonymization model")?;
    remove_reserved(model)
}
/// The caller retains model admission through remembering the removal.
pub fn remove_reserved(model: mdoc_store::settings::PiiModel) -> Result<(), DetectError> {
    let root = root_for(model)?;
    if root.exists() {
        fs::remove_dir_all(root)?;
    }
    Ok(())
}

fn checkpoint(cancel: &AtomicBool, clock: &Clock) -> Result<(), DetectError> {
    clock.check(cancel)
}

/// Full immutable Markdown source in, verified UTF-8 byte spans out. A scan
/// never writes a document or uses the network, including when setup is absent.
pub fn scan_config(
    source: &str,
    cancel: &AtomicBool,
    config: &mdoc_store::settings::PiiConfig,
) -> Result<Vec<Detection>, DetectError> {
    scan_config_with_progress(source, cancel, config, &|_| {})
}

/// [`scan_config`] that also reports which model windows are done, so a long
/// document can show a count. `progress` runs on the scanning thread: once
/// with no window done when the windows are known, then after each window.
/// The scan stops two minutes after it starts ([`ScanLimit::DESKTOP`]).
pub fn scan_config_with_progress(
    source: &str,
    cancel: &AtomicBool,
    config: &mdoc_store::settings::PiiConfig,
    progress: &dyn Fn(ScanProgress),
) -> Result<Vec<Detection>, DetectError> {
    let _permit = mdoc_import::model_work::Permit::acquire_for("pseudonymization scanning")?;
    scan_reserved_with(source, cancel, config, progress)
}

pub fn scan_reserved(
    source: &str,
    cancel: &AtomicBool,
    config: &mdoc_store::settings::PiiConfig,
) -> Result<Vec<Detection>, DetectError> {
    scan_reserved_with(source, cancel, config, &|_| {})
}

fn scan_reserved_with(
    source: &str,
    cancel: &AtomicBool,
    config: &mdoc_store::settings::PiiConfig,
    progress: &dyn Fn(ScanProgress),
) -> Result<Vec<Detection>, DetectError> {
    if !mdoc_store::settings::unit_interval(config.threshold) {
        return Err(DetectError::InvalidThreshold);
    }
    if !SUPPORTED {
        return Err(DetectError::ScanUnsupported);
    }
    scan_timed(
        source,
        cancel,
        &root_for(config.model)?,
        &mdoc_import::ocr::onnx_runtime(false).map_err(|_| DetectError::NotSetUp)?,
        config,
        ScanLimit::DESKTOP,
        &progress,
    )
    .map(|(detections, _)| detections)
}

/// Where one scan's time went. Only measurements read it (the mobile
/// feasibility spike); scanning behaves the same without it.
#[derive(Clone, Debug, Default)]
pub struct ScanTimings {
    /// Checking the model files against their pinned digests.
    pub verify: Duration,
    /// Loading ONNX Runtime into ort (instant after the first time).
    pub runtime: Duration,
    pub tokenizer: Duration,
    /// Splitting the source into token-bounded windows.
    pub windowing: Duration,
    /// Building the GLiNER2 sessions, which every scan does.
    pub engine_load: Duration,
    /// One entry per distinct model window, in source order.
    pub windows: Vec<WindowTiming>,
    /// The correction stage ([`correct`]): the shape filter and the
    /// structured rules over the whole source.
    pub structured: Duration,
    pub total: Duration,
}

#[derive(Clone, Debug)]
pub struct WindowTiming {
    pub bytes: usize,
    /// Schema and text tokens, at most 512.
    pub tokens: usize,
    pub inference: Duration,
}

/// The titles and roles in `source`, in lower case, that detection takes off
/// a name beside them: for [`mdoc_pii::rules::Document::saw_roles`].
pub fn role_words(source: &str) -> Vec<String> {
    rules::role_words(source)
}

/// The structured rules alone (emails, phones, IBAN, INN/SNILS and the
/// rest), with no model: the mobile UI tests seed candidates with it. No
/// device scans with the rules alone. Full scans add these same
/// detections.
pub fn scan_rules(source: &str) -> Result<Vec<Detection>, DetectError> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(DetectError::TooLarge);
    }
    let mut detections = structured::scan(source);
    detections.extend(urls::scan(source));
    Ok(detections)
}

/// [`scan_reserved`] on explicit model and runtime paths, with its timings,
/// under `limit`. The mobile core passes the runtime linked into the app
/// (`mdoc_import::ocr::linked_runtimes`) and [`ScanLimit::PHONE`]. `observer`
/// hears the model windows done, as [`scan_config_with_progress`]'s
/// `progress` does (a phone passes them on to the system, which stops a
/// background job that shows no progress), and may pause the scan between
/// windows. Takes the model work permit.
pub fn scan_at(
    source: &str,
    cancel: &AtomicBool,
    root: &Path,
    runtime: &Path,
    config: &mdoc_store::settings::PiiConfig,
    limit: ScanLimit,
    observer: &dyn ScanObserver,
) -> Result<(Vec<Detection>, ScanTimings), DetectError> {
    if !mdoc_store::settings::unit_interval(config.threshold) {
        return Err(DetectError::InvalidThreshold);
    }
    let _permit = mdoc_import::model_work::Permit::acquire_for("pseudonymization scanning")?;
    scan_timed(source, cancel, root, runtime, config, limit, observer)
}

fn scan_timed(
    source: &str,
    cancel: &AtomicBool,
    root: &Path,
    runtime: &Path,
    config: &mdoc_store::settings::PiiConfig,
    limit: ScanLimit,
    observer: &dyn ScanObserver,
) -> Result<(Vec<Detection>, ScanTimings), DetectError> {
    let started = Instant::now();
    let clock = Clock::new(limit);
    let (raw, mut timings) = model_stage(source, cancel, &clock, root, runtime, config, observer)?;
    checkpoint(cancel, &clock)?;
    let lap = Instant::now();
    let detections = correct(source, &raw);
    timings.structured = lap.elapsed();
    checkpoint(cancel, &clock)?;
    timings.total = started.elapsed();
    Ok((detections, timings))
}

/// One span the model proposed, in document byte offsets, before any
/// correction: its label from the schema, its score at the
/// configured threshold and its text. The model reads the source's
/// [`View`](mdoc_pii::view::View) (character references decoded); its
/// spans are mapped back to the source's offsets and text. Recognition
/// snapshots are these.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RawEntity {
    pub start: usize,
    pub end: usize,
    pub label: String,
    pub score: f32,
    pub text: String,
    /// Under the configured threshold: a find only where a sure one beside
    /// it says so ([`correct`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub weak: bool,
}

/// `L.L.C.` spends six of the pinned export's eight model words per span.
/// Spaces in place of its periods leave room for the company name, keeping
/// the same UTF-8 byte offsets. The whole law-firm form `P.L.L.C.` reads the
/// same way, and so do `L.L.C` without its final dot and lower-case
/// `l.l.c.`; a form glued to a letter, digit or dot before it
/// ("N.L.L.C.") is left alone. Other initialisms, including legal references
/// and person initials, keep their punctuation. This is model input only:
/// it returns the ranges of the rewritten forms (without a final dot), and
/// `to_source` restores the original text.
fn model_text(text: &str) -> (std::borrow::Cow<'_, str>, Vec<Range<usize>>) {
    static DOTTED_LLC: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b(?:P\.)?L\.L\.C(?:\.|\b)").expect("constant legal-form pattern")
    });
    let mut normalized = None;
    let mut forms = Vec::new();
    for found in DOTTED_LLC.find_iter(text) {
        let glued = text[..found.start()]
            .chars()
            .next_back()
            .is_some_and(|before| before == '.' || before.is_alphanumeric());
        if glued {
            continue;
        }
        let bytes = normalized.get_or_insert_with(|| text.as_bytes().to_vec());
        for byte in &mut bytes[found.range()] {
            if *byte == b'.' {
                *byte = b' ';
            }
        }
        let end = found.end() - usize::from(found.as_str().ends_with('.'));
        forms.push(found.start()..end);
    }
    let input = match normalized {
        None => std::borrow::Cow::Borrowed(text),
        Some(bytes) => {
            std::borrow::Cow::Owned(String::from_utf8(bytes).expect("ASCII spaces preserve UTF-8"))
        }
    };
    (input, forms)
}

/// `raw`, found in the model input, in `source`'s offsets and original text.
/// A span that starts or ends inside a rewritten legal form (`forms`, from
/// [`model_text`]) takes the whole form: "Center L L" is "Center L.L.C",
/// never a broken "Center L.L"; the final dot stays outside.
fn to_source(
    source: &str,
    view: &mdoc_pii::view::View,
    forms: &[Range<usize>],
    mut raw: Vec<RawEntity>,
) -> Vec<RawEntity> {
    for entity in &mut raw {
        for form in forms {
            if form.start < entity.start && entity.start < form.end {
                entity.start = form.start;
            }
            if form.start < entity.end && entity.end < form.end {
                entity.end = form.end;
            }
        }
        let range = view.source_range(entity.start..entity.end);
        entity.text = source[range.clone()].to_owned();
        (entity.start, entity.end) = (range.start, range.end);
    }
    // A span only over a table header the view inserted names no source text.
    raw.retain(|entity| entity.start < entity.end);
    raw
}

/// The table and column of a cell `range` lies in: the offset of its
/// table's first row and the number of unescaped pipes before it on its
/// line, or `None` outside a table row.
fn table_column(source: &str, range: &std::ops::Range<usize>) -> Option<(usize, usize)> {
    let line_start = source[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let row = |line: &str| line.trim_start().starts_with('|');
    if !row(&source[line_start..]) {
        return None;
    }
    let before = &source[line_start..range.start];
    let column = before
        .match_indices('|')
        .filter(|(i, _)| {
            before[..*i]
                .bytes()
                .rev()
                .take_while(|&b| b == b'\\')
                .count()
                % 2
                == 0
        })
        .count();
    // Back over the rows above to the table's first.
    let mut table = line_start;
    while table > 0 {
        let above = source[..table - 1].rfind('\n').map_or(0, |i| i + 1);
        if !row(&source[above..table - 1]) {
            break;
        }
        table = above;
    }
    Some((table, column))
}

/// The model's organizations that are bare initials a column, a reference
/// line or an "initials" label places as a known person's
/// ([`mdoc_pii::placed_initials`]) are that person: "| ЯВР |" under
/// "Исполнитель" beside «Яков Викторович Ростов» (guide rule 1, #387).
/// Not where the document names an organization so: another of the model's
/// organizations holds the word («ООО «ЯВР»»), it is quoted, or the same
/// column holds a model organization that is no known person's initials
/// ("СМУ" beside "ПСК": a column of companies).
fn initials_are_people(source: &str, detections: &mut [Detection]) {
    let organizations = || {
        detections
            .iter()
            .filter(|d| d.category == Category::Organization)
    };
    if organizations().next().is_none() {
        return;
    }
    let people: Vec<&str> = detections
        .iter()
        .filter(|d| d.category == Category::Person)
        .map(|d| &source[d.range.clone()])
        .collect();
    let placed = mdoc_pii::placed_initials(source, &people);
    if placed.is_empty() {
        return;
    }
    let named: Vec<&str> = organizations()
        .filter(|d| !placed.contains(&d.range))
        .map(|d| &source[d.range.clone()])
        .collect();
    let company_columns: Vec<(usize, usize)> = organizations()
        .filter(|d| !placed.contains(&d.range))
        .filter_map(|d| table_column(source, &d.range))
        .collect();
    for detection in detections.iter_mut() {
        if detection.category != Category::Organization || !placed.contains(&detection.range) {
            continue;
        }
        let token = &source[detection.range.clone()];
        let organization = named.iter().any(|name| {
            name.split(|c: char| !c.is_alphanumeric())
                .any(|word| word == token)
        }) || quoted(source, token)
            || table_column(source, &detection.range)
                .is_some_and(|column| company_columns.contains(&column));
        if !organization {
            detection.category = Category::Person;
        }
    }
}

/// Whether `source` writes `word` in quotes, as a company's name is:
/// «ЯВР».
fn quoted(source: &str, word: &str) -> bool {
    ["«{}»", "\"{}\"", "“{}”", "„{}“", "‘{}’", "'{}'"]
        .iter()
        .any(|quoted| source.contains(&quoted.replace("{}", word)))
}

/// A role before bare initials (#491): where it starts, and whether only
/// a person holds it (the rule pack's `initials_after`: «потерпевший»,
/// «ИП») or a company may too (`initials_after_party`: «ответчик»).
#[derive(Clone, Copy, PartialEq)]
struct Cue {
    start: usize,
    person: bool,
}

/// How bare initials in Cyrillic capitals stand in a document (#491).
#[derive(Clone, Copy, PartialEq)]
enum Initials {
    /// On their own in a sentence; `cued` after a role («потерпевший
    /// КЛМ»).
    Lone { cued: Option<Cue> },
    /// As a company's name: after a legal form («АО БАВ», «ООО «БАВ»»),
    /// or before one, in brackets too («БАВ ООО», «КЛМ (ООО)»).
    Company,
    /// Part of a longer name: before a word they qualify, a capitalised
    /// one or other bare initials («КЛМ Групп», «РК БАВ»). The review
    /// would spread a person's letters to such a mention, so the rule adds
    /// none of them where one stands.
    Qualifying,
    /// Neither: in an all-capitals heading, or before a quote («КЛМ
    /// «Кедр»»).
    Other,
}

/// Every whole word of two or three Cyrillic capitals in `source` that is
/// bare initials ([`mdoc_pii::lone_initials`]: no abbreviation such as
/// «ООО», «РФ», «МВД»), no word that never names anyone (the rule pack's
/// «ТКО», «АЗС»), none that is never initials after a role (its
/// `initials_never` and public bodies' words: «ЖКХ», «НЕ», «МЧС») and no
/// mask of «Х»s («гр. ХХХ»), with how it stands. Letters before a word
/// they qualify, a capitalised one or other bare initials («гражданин РК
/// БАВ», «КЛМ Групп»), are part of a longer name. After a
/// citizen's word («гражданин», «гр.») only three letters are cued: two
/// are a country («гражданин РА»).
fn cyrillic_initials(source: &str) -> Vec<(Range<usize>, Initials)> {
    let pack = rules::pack();
    let mut found = Vec::new();
    let mut words = source.char_indices().peekable();
    while let Some((start, c)) = words.next() {
        if !c.is_alphanumeric() {
            continue;
        }
        let mut end = start + c.len_utf8();
        while let Some(&(at, next)) = words.peek() {
            if !next.is_alphanumeric() {
                break;
            }
            end = at + next.len_utf8();
            words.next();
        }
        let range = start..end;
        let word = &source[range.clone()];
        let capitals = word.chars().all(|c| matches!(c, 'А'..='Я' | 'Ё'));
        let mask = word.chars().all(|c| c == 'Х');
        if !capitals
            || mask
            || !mdoc_pii::lone_initials(source, &range)
            || pack.never(word)
            || pack.initials_never(word)
        {
            continue;
        }
        let line_start = source[..start].rfind('\n').map_or(0, |i| i + 1);
        let line_end = source[end..].find('\n').map_or(source.len(), |i| end + i);
        let before = &source[line_start..start];
        let after = source[end..line_end]
            .trim_start_matches(['*', '_'])
            .trim_start();
        let first_word = |text: &str| -> String {
            text.split(|c: char| !c.is_alphanumeric())
                .next()
                .unwrap_or_default()
                .to_owned()
        };
        let next_word = first_word(after);
        let bracketed = after.strip_prefix('(').map(first_word).unwrap_or_default();
        // The next word qualifies the letters where it is a capitalised
        // word («Колос», «России», «Групп») or other bare initials
        // («гражданин РК БАВ»); never an identifier's label («ИНН»), a
        // date mask («ДД.ММ.ГГГГ», «ХХ.ХХ») or «ИЗЪЯТО».
        // `after` runs to the line's end, trimmed at its start only.
        let next_start = line_end - after.len();
        let next_range = next_start..next_start + next_word.len();
        let qualifying = next_word.chars().next().is_some_and(char::is_uppercase)
            && (next_word.chars().any(char::is_lowercase)
                || mdoc_pii::lone_initials(source, &next_range)
                    && !next_word.chars().all(|c| c == 'Х')
                    && !pack.never(&next_word)
                    && !pack.initials_never(&next_word));
        // A heading in capitals has no lowercase letter and some longer
        // word in capitals besides: «ПОТЕРПЕВШИЙ КЛМ».
        let line = &source[line_start..line_end];
        let heading = !line.chars().any(char::is_lowercase)
            && line
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| w.chars().count() > 3 && w.chars().all(char::is_uppercase));
        let standing = if pack.initials_company(before)
            || [&next_word, &bracketed]
                .iter()
                .any(|word| !word.is_empty() && pack.initials_company(word))
        {
            Initials::Company
        } else if qualifying {
            Initials::Qualifying
        } else if heading || after.starts_with(['«', '"', '„', '“']) {
            Initials::Other
        } else {
            Initials::Lone {
                cued: pack
                    .initials_role(before)
                    .filter(|role| !role.three || word.chars().count() == 3)
                    .map(|role| Cue {
                        start: line_start + role.start,
                        person: role.person,
                    }),
            }
        };
        found.push((range, standing));
    }
    found
}

/// Bare initials in a depersonalised act are a person (guide rule 1,
/// #491). After a role only a person has (the rule pack's
/// `initials_after`: «потерпевший КЛМ», «ИП ДРС», «гр. БАВ») the model's
/// organization exactly on the letters, or on the role and them («ИП
/// ДРС»), becomes the person, and where nothing marks them a span of
/// their own does; each lone repeat of the same letters is the person
/// too, the model's organization exactly on one relabelled, a span added
/// where nothing marks it. After a party's role, which a company may hold
/// too (`initials_after_party`: «ответчик КЛМ»), only the model's
/// organization exactly on the letters or a repeat becomes the person,
/// and only where the document gives the letters a person's evidence
/// elsewhere (a person's own role before them, or the model's person on
/// them: «Истец КЛМ … Потерпевший КЛМ»); no span is added. Where the document also writes the letters as a
/// company's (quoted, beside a legal form, inside another organization,
/// defined as one's short name: «ООО «ДРС»», «(далее – КСС)»), or as part
/// of a longer name («КЛМ Групп»), only the
/// model's organization on a mention after a person's own role becomes
/// the person and nothing is added, so the company keeps its name. A
/// mention another span overlaps («КЛМ Групп» as one organization) stays
/// as it is.
fn role_initials_are_people(source: &str, detections: &mut Vec<Detection>) {
    let found = cyrillic_initials(source);
    let cued = |word: &str, person_only: bool| {
        found.iter().any(|(range, standing)| {
            matches!(standing, Initials::Lone { cued: Some(cue) } if !person_only || cue.person)
                && &source[range.clone()] == word
        })
    };
    if !found
        .iter()
        .any(|(_, standing)| matches!(standing, Initials::Lone { cued: Some(_) }))
    {
        return;
    }
    // The lone initials a model organization at `range` is: exactly
    // them, or a role and them («ИП ДРС»).
    let initials_of = |range: &Range<usize>| {
        found.iter().find_map(|(lone, standing)| match standing {
            Initials::Lone { cued } if lone.end == range.end && lone.start >= range.start => {
                let whole =
                    lone.start == range.start || cued.is_some_and(|cue| cue.start <= range.start);
                whole.then(|| lone.clone())
            }
            _ => None,
        })
    };
    let named: Vec<&str> = detections
        .iter()
        .filter(|d| d.category == Category::Organization && initials_of(&d.range).is_none())
        .map(|d| &source[d.range.clone()])
        .collect();
    // The letters the model took for a person somewhere: a person's
    // evidence for a party's role, as a person's own role is.
    let model_people: Vec<&str> = detections
        .iter()
        .filter(|d| d.category == Category::Person && d.recognizer == mdoc_pii::Recognizer::Model)
        .map(|d| &source[d.range.clone()])
        .collect();
    let person = |word: &str| cued(word, true) || model_people.contains(&word);
    let pack = rules::pack();
    let company = |word: &str| {
        quoted(source, word)
            || pack.defined_company(source, word)
            || found.iter().any(|(range, standing)| {
                matches!(standing, Initials::Company | Initials::Qualifying)
                    && &source[range.clone()] == word
            })
            || named.iter().any(|name| {
                name.split(|c: char| !c.is_alphanumeric())
                    .any(|part| part == word)
            })
    };
    for (target, standing) in &found {
        let Initials::Lone { cued: cue } = *standing else {
            continue;
        };
        let word = &source[target.clone()];
        if !cued(word, false)
            || !pack.identifying_at(source, target.clone(), word, Category::Person)
        {
            continue;
        }
        let company = company(word);
        // What may change here: the model's organization, and a span of
        // the rule's own where nothing marks the letters.
        let (relabel, push) = match cue {
            Some(cue) if cue.person => (true, !company),
            Some(_) => (!company && person(word), false),
            None => (!company && person(word), !company && cued(word, true)),
        };
        if !relabel {
            continue;
        }
        // A span on exactly the letters, or after a person's own role on
        // the role and them; any other span over them leaves them be.
        let fits = |range: &Range<usize>| {
            *range == *target
                || cue.is_some_and(|cue| {
                    cue.person
                        && range.end == target.end
                        && cue.start <= range.start
                        && range.start <= target.start
                })
        };
        let overlapping =
            |range: &Range<usize>| range.start < target.end && target.start < range.end;
        if detections
            .iter()
            .any(|d| overlapping(&d.range) && !fits(&d.range))
        {
            continue;
        }
        for detection in detections.iter_mut() {
            if detection.category == Category::Organization && fits(&detection.range) {
                detection.range = target.clone();
                detection.category = Category::Person;
            }
        }
        let marked = detections
            .iter()
            .any(|d| d.category == Category::Person && overlapping(&d.range));
        if push && !marked {
            detections.push(Detection {
                range: target.clone(),
                category: Category::Person,
                score: ROLE_INITIALS_SCORE,
                recognizer: mdoc_pii::Recognizer::Context,
            });
        }
    }
}

/// Each raw entity's category from its label, but a model organization
/// that is a person's name OCR damaged is a person (the rule pack's
/// `ocr_letters`, #377): "A1ice M0rgan" beside "alice.morgan@…" is
/// Alice Morgan. Not where the document writes it in quotes, as it does a
/// company's name.
fn model_categories(
    source: &str,
    view: &mdoc_pii::view::View,
    raw: &[RawEntity],
) -> Vec<Option<Category>> {
    let text = |entity: &RawEntity| &view.text[view.view_range(entity.start..entity.end)];
    let labelled = |category: Category| -> Vec<&str> {
        raw.iter()
            .filter(|entity| category_of(&entity.label) == Some(category))
            .map(text)
            .collect()
    };
    let organizations = labelled(Category::Organization);
    let people = labelled(Category::Person);
    raw.iter()
        .map(|entity| {
            let category = category_of(&entity.label)?;
            let text = text(entity);
            let person = category == Category::Organization
                && !quoted(source, text.trim())
                && rules::pack().ocr_person(
                    &view.text,
                    view.view_range(entity.start..entity.end),
                    &organizations,
                    &people,
                );
            Some(if person { Category::Person } else { category })
        })
        .collect()
}

/// The correction stage: the model's raw entities through the
/// shape filter (`identifying`) and the rule pack's `span` fixes, then its
/// `context` rules and
/// the structured rules over the whole source, all reading it as the model
/// does, and web addresses as the source writes them. Rules win the review's
/// conflicts with the model. Pure: the same
/// source and entities give the same detections, in the order a scan
/// returns them. A weak entity counts only beside a sure find
/// (`rules::neighbours`), and then as the model's sure ones do.
pub fn correct(source: &str, raw: &[RawEntity]) -> Vec<Detection> {
    let (weak, mut sure): (Vec<_>, Vec<_>) = raw.iter().cloned().partition(|entity| entity.weak);
    let found = correct_sure(source, &sure);
    let beside = rules::pack().beside_sure(source, &found, &weak);
    if beside.is_empty() {
        return found;
    }
    sure.extend(beside);
    correct_sure(source, &sure)
}

fn correct_sure(source: &str, raw: &[RawEntity]) -> Vec<Detection> {
    let view = mdoc_pii::view::View::new(source);
    let categories = model_categories(source, &view, raw);
    // Establish model company names before filtering reference-looking
    // short names. A trading name needs no legal form (guide rule 2).
    let organizations: Vec<&str> = raw
        .iter()
        .zip(&categories)
        .filter(|(_, category)| **category == Some(Category::Organization))
        .filter_map(|(entity, _)| {
            let text = &view.text[view.view_range(entity.start..entity.end)];
            rules::pack()
                .identifying_at(
                    source,
                    entity.start..entity.end,
                    text,
                    Category::Organization,
                )
                .then_some(text)
        })
        .collect();
    let mut detections: Vec<Detection> = raw
        .iter()
        .zip(categories.iter().copied())
        .filter_map(|(entity, category)| {
            let mut category = category?;
            // Read as the model read it: "%41lice" in a link target is "Alice".
            let mut seen = view.view_range(entity.start..entity.end);
            let mut range = entity.start..entity.end;
            // A court's docket guessed as a tax, bank or identity value is
            // a case number (guide rule 5, #480): it stays hidden, and a
            // reference or a cited case around it still removes it.
            if let Some(case) = rules::pack().case_number(&view.text[seen.clone()], category) {
                category = Category::CaseNumber;
                seen = seen.start + case.start..seen.start + case.end;
                range = view.source_range(seen.clone());
            }
            // A company's name with a common noun after it: the model's
            // "Pellam airlines" is "⟦ORG|Pellam⟧ airlines" (guide rule 2,
            // #548), before the shape reads it as a heading's sentence case.
            if category == Category::Organization
                && let Some(end) = rules::pack().org_noun_name(&view.text[seen.clone()])
            {
                seen = seen.start..seen.start + end;
                range = view.source_range(seen.clone());
            }
            let text = &view.text[seen];
            rules::pack()
                .identifying_with_organizations(
                    source,
                    range.clone(),
                    text,
                    category,
                    &organizations,
                )
                .then_some(Detection {
                    range,
                    category,
                    score: entity.score,
                    recognizer: mdoc_pii::Recognizer::Model,
                })
        })
        .collect();
    initials_are_people(source, &mut detections);
    // A cell under a name part's header, or a value after a name part's
    // label (#397): before the span fixes, so their filters judge it as
    // they judge the model's names.
    detections.extend(
        mdoc_pii::columns::name_cells(source)
            .into_iter()
            .chain(mdoc_pii::columns::labelled_names(source))
            .filter(|range| {
                let text = &view.text[view.view_range(range.clone())];
                rules::pack().identifying_at(source, range.clone(), text, Category::Person)
            })
            .map(|range| Detection {
                range,
                category: Category::Person,
                score: COLUMN_SCORE,
                recognizer: mdoc_pii::Recognizer::Context,
            }),
    );
    let precedents = rules::pack().fix_spans(source, &view, &mut detections);
    // After the span fixes, so each spelling copies the fixed wording.
    let respelt = respelt(source, &view, &detections);
    detections.extend(respelt);
    let names: Vec<Detection> = detections
        .iter()
        .filter(|d| matches!(d.category, Category::Person | Category::Organization))
        .map(|d| Detection {
            range: view.view_range(d.range.clone()),
            ..d.clone()
        })
        .collect();
    // The model's people and companies as it gave them, those the fixes
    // dropped included: a public body's name is none of the city after it.
    let model_names: Vec<Range<usize>> = raw
        .iter()
        .zip(&categories)
        .filter(|(_, category)| matches!(category, Some(Category::Person | Category::Organization)))
        .map(|(entity, _)| view.view_range(entity.start..entity.end))
        .collect();
    // Each span with the whole match a split one was cut from.
    let mut cities = Vec::new();
    let spans: Vec<(Detection, Option<Range<usize>>, usize)> = rules::pack()
        .spans_beside(&view.text, &names, &model_names)
        .into_iter()
        .filter_map(|found| {
            let mut detection = found.detection;
            detection.range = view.source_range(detection.range);
            if found.city {
                cities.push(detection.range.clone());
            }
            // One only over an inserted table header names nothing, and a
            // case number inside a precedent's citation is part of it, as
            // for the `context` rules below (#506 item 3).
            let cited = detection.category == Category::CaseNumber
                && precedents.iter().any(|case| {
                    case.start <= detection.range.start && detection.range.end <= case.end
                });
            (!detection.range.is_empty() && !cited).then(|| {
                (
                    detection,
                    found.whole.map(|whole| view.source_range(whole)),
                    found.entry,
                )
            })
        })
        .collect();
    names_before_cities(source, &view, &mut detections, &cities);
    let rules: Vec<Detection> = rules::pack()
        .context(&view.text)
        .into_iter()
        .chain(structured::scan(&view.text))
        .filter_map(|mut detection| {
            detection.range = view.source_range(detection.range);
            (!detection.range.is_empty()).then_some(detection)
        })
        .collect();
    // A precedent's docket number is part of its citation, no case number
    // of the case at hand (guide rule 8, #506 item 3): "Grant v. Finecy,
    // Case No. 4:20-cv-1234 (N.D. Tex. 2024)".
    let rules: Vec<Detection> = rules
        .into_iter()
        .filter(|rule| {
            rule.category != Category::CaseNumber
                || !precedents
                    .iter()
                    .any(|case| case.start <= rule.range.start && rule.range.end <= case.end)
        })
        .collect();
    // A case number repeated in another letter case is the same number
    // ("33А-2090/2026" in an act's title after "по делу № 33а-2090/2026",
    // issue #364); the review finds each wording's exact repeats, where the
    // model read none of them as another value.
    let numbers: Vec<&Detection> = rules
        .iter()
        .chain(spans.iter().map(|(span, _, _)| span))
        .filter(|number| number.category == Category::CaseNumber)
        .collect();
    let rules: Vec<Detection> = case_repeats(
        source,
        &view,
        &numbers,
        &precedents,
        detections
            .iter()
            .chain(&rules)
            .chain(spans.iter().map(|(span, _, _)| span)),
    )
    .into_iter()
    .chain(rules)
    .collect();
    // A web address inside a labelled case number is part of it (guide rule
    // 8), and a domain inside an email is the email's
    // ("ismay&#64;crane-pith.invalid"); any other address wins over what is
    // inside it, a labelled value included.
    let addresses: Vec<Detection> = urls::scan(source)
        .into_iter()
        .filter(|url| {
            !rules.iter().any(|rule| {
                let inside = rule.range.start <= url.range.start && url.range.end <= rule.range.end;
                inside && matches!(rule.category, Category::CaseNumber | Category::Email)
            })
        })
        .collect();
    trim_at_birth_dates(source, &view, &mut detections, &rules);
    let rules = yield_to_whole_values(source, &mut detections, rules);
    names_beside_rule_values(source, &view, &mut detections, &rules);
    let rest = rest_beside_rule_values(
        source,
        &view,
        &detections,
        rules
            .iter()
            .chain(&addresses)
            .chain(spans.iter().map(|(span, _, _)| span)),
    );
    detections.extend(rest);
    detections.extend(rules);
    detections.extend(addresses);
    // A model span a match holds as its own part ("Harrow House" of an
    // address) is no evidence against it. It stays for the review, which
    // takes the match over it, or it where the review turns the match down.
    let absorbed = |detection: &Detection, span: &Detection, entry: usize| {
        detection.recognizer == mdoc_pii::Recognizer::Model
            && span.range.start <= detection.range.start
            && detection.range.end <= span.range.end
            && rules::pack().absorbs(
                &view.text,
                entry,
                view.view_range(span.range.clone()),
                detection.category,
                view.view_range(detection.range.clone()),
            )
    };
    // A model span inside the whole match a split span was cut from is no
    // evidence against it either: "KRENC<<LIDIIA" across a machine-readable
    // zone's filler holds two names, and the review turns it down for its
    // "<" (#495). Nor is one across a table row's cells against an address's
    // parts in them: the review turns it down for its "|" (#498).
    let held = |detection: &Detection, span: &Detection, whole: &Option<Range<usize>>| {
        detection.recognizer == mdoc_pii::Recognizer::Model
            && whole.as_ref().is_some_and(|whole| {
                (whole.start <= detection.range.start && detection.range.end <= whole.end)
                    || (span.category == Category::Address
                        && source[detection.range.clone()].contains('|'))
            })
    };
    // Span matches stand only where they are the widest evidence.
    let spans: Vec<Detection> = spans
        .into_iter()
        .filter(|(span, whole, entry)| {
            stands(
                detections.iter().filter(|detection| {
                    !absorbed(detection, span, *entry) && !held(detection, span, whole)
                }),
                span,
            )
        })
        .map(|(span, _, _)| span)
        .collect();
    detections.extend(spans);
    role_initials_are_people(source, &mut detections);
    detections
}

/// A model span running into a date of birth a label proposed keeps its
/// part on the side away from the label (#363): "Иванов Иван Иванович" of
/// "Иванов Иван Иванович, 01.01.1980" before "года рождения", "IVANOV,
/// Ivan" of "61 IVANOV, Ivan" after "DOB 3 Jun". The review takes the date
/// over any span it overlaps, which would drop the whole name. The part
/// stays when it is still of its category's shape; else, or when the label
/// side's part is all there is ("Иванов, дата рождения" of a span to the
/// date), the span stays as it was, for the review to drop.
fn trim_at_birth_dates(
    source: &str,
    view: &mdoc_pii::view::View,
    detections: &mut [Detection],
    rules: &[Detection],
) {
    let dates: Vec<(&Range<usize>, bool)> = rules
        .iter()
        .filter(|rule| rule.category == Category::Date)
        .filter_map(|rule| match rule.recognizer {
            mdoc_pii::Recognizer::Context => Some((&rule.range, false)),
            mdoc_pii::Recognizer::ContextAfter => Some((&rule.range, true)),
            _ => None,
        })
        .collect();
    // Spaces and the punctuation that joins a name to a date: "Иванов,
    // 01.01.1980", "ФИО2 (14 марта"; an initial's dot stays ("П. П.").
    let joint = |c: char| c.is_whitespace() || ",;:(–—-".contains(c);
    for detection in detections
        .iter_mut()
        .filter(|d| d.recognizer == mdoc_pii::Recognizer::Model && d.category != Category::Date)
    {
        let range = detection.range.clone();
        let Some((date, label_after)) = dates.iter().find(|(date, _)| {
            date.start < range.end
                && range.start < date.end
                && (range.start < date.start || date.end < range.end)
        }) else {
            continue;
        };
        let part = if *label_after {
            let before = &source[range.start..date.start.max(range.start)];
            range.start..range.start + before.trim_end_matches(joint).len()
        } else {
            let after = &source[date.end.min(range.end)..range.end];
            range.end - after.trim_start_matches(joint).len()..range.end
        };
        let text = &view.text[view.view_range(part.clone())];
        if !part.is_empty()
            && rules::pack().identifying_at(source, part.clone(), text, detection.category)
        {
            detection.range = part;
        }
    }
}

/// A labelled value that a model identifier span holds with a damaged
/// value's one or two characters beside it, digits, OCR letters or "?",
/// and "-" and blanks on its line ("770123456 7" after "ИНН", "4510
/// 12345?" after "Паспорт"), gives way to that span, which takes the
/// label's category whatever the model guessed (#381): the rule's
/// one-short shape would cut the value the model read whole. More beside
/// it is another field or noise ("1199900000011 500 руб.", "7701234567 1 0
/// 1 1 0 0 1 0"), and the rule keeps it; so does a valid value's own rule
/// (a checksum's), and the label's rule where the model has nothing.
/// A maiden name's rule gives way to a longer find that starts with it:
/// "née Garcia Lopez". Returns the rules left.
fn yield_to_whole_values(
    source: &str,
    detections: &mut [Detection],
    rules: Vec<Detection>,
) -> Vec<Detection> {
    let damaged = |c: char| c.is_ascii_digit() || "OОoIlІЗBВ?- \t\u{a0}".contains(c);
    let read = |c: char| c.is_alphanumeric() || c == '?';
    let read_count = |text: &str| text.chars().filter(|&c| read(c)).count();
    let checked: Vec<Range<usize>> = rules
        .iter()
        .filter(|rule| rule.recognizer != mdoc_pii::Recognizer::Context)
        .map(|rule| rule.range.clone())
        .collect();
    let mut left = Vec::with_capacity(rules.len());
    for rule in rules {
        if rule.category == Category::Person
            && detections.iter().any(|model| {
                model.recognizer == mdoc_pii::Recognizer::Model
                    && model.range.start == rule.range.start
                    && model.range.end > rule.range.end
            })
        {
            continue;
        }
        let whole = (rule.recognizer == mdoc_pii::Recognizer::Context
            && rules::identifier_field(rule.category)
            && !checked.contains(&rule.range))
        .then(|| {
            detections.iter_mut().find(|model| {
                let beside = || {
                    [
                        &source[model.range.start..rule.range.start],
                        &source[rule.range.end..model.range.end],
                    ]
                };
                model.recognizer == mdoc_pii::Recognizer::Model
                    && rules::identifier_field(model.category)
                    && model.range.start <= rule.range.start
                    && rule.range.end <= model.range.end
                    && model.range != rule.range
                    && beside().iter().all(|text| text.chars().all(damaged))
                    && (1..=2)
                        .contains(&beside().iter().map(|text| read_count(text)).sum::<usize>())
            })
        })
        .flatten();
        match whole {
            Some(model) => model.category = rule.category,
            None => left.push(rule),
        }
    }
    left
}

/// A person's or a company's model span that runs into a city, state and
/// ZIP whose start the rule found after a body's name (`cities`, #502)
/// ends before the city: the model's "Coastal Safety Board Wexmoor" before
/// ", DC 20598" is "Coastal Safety Board", and it goes where that part is
/// no name of its category ("Bureau of Permits Tarrow" is a public body's
/// name and its city). The review would otherwise take the span over the
/// city, or the city over the span.
fn names_before_cities(
    source: &str,
    view: &mdoc_pii::view::View,
    detections: &mut Vec<Detection>,
    cities: &[Range<usize>],
) {
    if cities.is_empty() {
        return;
    }
    detections.retain_mut(|detection| {
        if detection.recognizer != mdoc_pii::Recognizer::Model
            || !matches!(
                detection.category,
                Category::Person | Category::Organization
            )
        {
            return true;
        }
        let Some(city) = cities.iter().find(|city| {
            detection.range.start < city.start
                && city.start < detection.range.end
                && detection.range.end <= city.end
        }) else {
            return true;
        };
        let part = &source[detection.range.start..city.start];
        let end = detection.range.start
            + part
                .trim_end_matches(|c: char| c.is_whitespace() || c == ',')
                .len();
        let range = detection.range.start..end;
        let text = &view.text[view.view_range(range.clone())];
        if range.is_empty()
            || !rules::pack().identifying_at(source, range.clone(), text, detection.category)
        {
            return false;
        }
        detection.range = range;
        true
    });
}

/// A person's or a company's model span that runs into a labelled value
/// keeps its parts outside the values and their labels (#381): "Иванов
/// Иван" of "Иванов Иван, паспорт 4510 123456", "ООО «Ромашка»" of "ООО
/// «Ромашка», р/с …", "Иванов Пётр Сергеевич" of "731628, Иванов Пётр
/// Сергеевич" after "Табельный номер:", and "Claire Dubois" of "Claire
/// Dubois nee Moreau". The review takes the rule's value
/// over the span it overlaps, which would drop the name. Each part loses
/// the punctuation and spaces that join it to a label or a value and must
/// keep its category's shape; a person's part loses the lowercase words
/// it opens with too, and is then a name's shape or nothing ("Иванову И.
/// И." of "выдан Иванову И. И.", nothing of "серии АБ"). With no such part
/// the span stays as it was.
fn names_beside_rule_values(
    source: &str,
    view: &mdoc_pii::view::View,
    detections: &mut Vec<Detection>,
    rules: &[Detection],
) {
    let joint = |c: char| c.is_whitespace() || ",;:–—-()".contains(c);
    let mut parts_of: Vec<Detection> = Vec::new();
    for detection in detections.iter_mut().filter(|d| {
        d.recognizer == mdoc_pii::Recognizer::Model
            && matches!(d.category, Category::Person | Category::Organization)
    }) {
        let range = detection.range.clone();
        let mut values: Vec<&Detection> = rules
            .iter()
            .filter(|rule| {
                (rules::identifier_field(rule.category) || rule.category == Category::Person)
                    && rule.range.start < range.end
                    && range.start < rule.range.end
            })
            .collect();
        if values.is_empty() {
            continue;
        }
        values.sort_by_key(|rule| rule.range.start);
        let mut cuts = Vec::new();
        let mut at = range.start;
        for value in values {
            let label = rules::pack()
                .label_start(&view.text, &view.view_range(value.range.clone()))
                .map_or(value.range.start, |label| {
                    view.source_range(label..label).start
                })
                .min(value.range.start);
            if at < label {
                cuts.push(at..label);
            }
            at = at.max(value.range.end);
        }
        if at < range.end {
            cuts.push(at..range.end);
        }
        let parts: Vec<Range<usize>> = cuts
            .into_iter()
            .filter_map(|cut| {
                let text = &source[cut.clone()];
                let mut start = cut.start + (text.len() - text.trim_start_matches(joint).len());
                let end = cut.start + text.trim_end_matches(joint).len();
                if detection.category == Category::Person && start < end {
                    let opened = start;
                    while source[start..end].starts_with(char::is_lowercase) {
                        let word = source[start..end]
                            .find(char::is_whitespace)
                            .map_or(end, |at| start + at);
                        let rest = &source[word..end];
                        start = word + (rest.len() - rest.trim_start_matches(joint).len());
                    }
                    if start != opened && !name_shaped(&source[start..end]) {
                        return None;
                    }
                }
                (start < end).then_some(start..end)
            })
            .filter(|part| {
                let text = &view.text[view.view_range(part.clone())];
                rules::pack().identifying_at(source, part.clone(), text, detection.category)
            })
            .collect();
        let mut parts = parts.into_iter();
        let Some(first) = parts.next() else {
            continue;
        };
        detection.range = first;
        parts_of.extend(parts.map(|part| Detection {
            range: part,
            ..detection.clone()
        }));
    }
    detections.extend(parts_of);
}

/// The values a model identifier span holds beside a rule's narrower value
/// in it (#739): "7701234567, р/с 40702810900000012345" after "ИНН", one
/// bank account span, holds the account. The review takes the rule's value
/// over the span it overlaps, which would show the account; each other
/// value becomes a span of its own, its label left outside (guide rule 6).
/// A value just after a field's label (`Pack::field_label`: "р/с", "КПП",
/// "тел.") takes the label's category; one with no word before it the
/// model's, where it has that category's strict shape (`identifier_shaped`);
/// one after any other word (an amount's "на сумму", "индекс", "заказ №")
/// gives nothing. The wide span stays, for the review to drop; where the
/// review turns the rule's value down, the wide span wins over these
/// again. `rules` are the non-model spans, one of an identifier category
/// inside the model span the trigger; they and every other detection the
/// model span overlaps (a lower-scored address) bound the values, so none
/// takes a part of another span.
fn rest_beside_rule_values<'a>(
    source: &str,
    view: &mdoc_pii::view::View,
    detections: &[Detection],
    rules: impl Iterator<Item = &'a Detection>,
) -> Vec<Detection> {
    let rules: Vec<&Detection> = rules.collect();
    let mut found: Vec<Detection> = Vec::new();
    for (index, model) in detections.iter().enumerate() {
        if model.recognizer != mdoc_pii::Recognizer::Model
            || !rules::identifier_field(model.category)
        {
            continue;
        }
        let range = &model.range;
        if !rules.iter().any(|rule| {
            rules::identifier_field(rule.category)
                && range.start <= rule.range.start
                && rule.range.end <= range.end
                && rule.range != *range
        }) {
            continue;
        }
        let mut taken: Vec<&Range<usize>> = rules
            .iter()
            .copied()
            .chain(
                detections
                    .iter()
                    .enumerate()
                    .filter(|(other, _)| *other != index)
                    .map(|(_, other)| other),
            )
            .map(|other| &other.range)
            .filter(|taken| taken.start < range.end && range.start < taken.end)
            .collect();
        taken.sort_by_key(|taken| taken.start);
        let mut gaps = Vec::new();
        let mut at = range.start;
        for taken in taken {
            if at < taken.start {
                gaps.push(at..taken.start);
            }
            at = at.max(taken.end);
        }
        if at < range.end {
            gaps.push(at..range.end);
        }
        for gap in gaps {
            // A company's legal form and quoted name between the values is
            // the company's, each of them: "ПАО «Сбербанк»" of
            // "40702810900000012345 в ПАО «Сбербанк», к/с …" (#381), which
            // the wide span would lose. So is a person's name, two
            // capitalised words or more or a surname with its initials
            // ("получатель Иванов Иван Иванович", "IVAN PETROV" after a
            // card), outside the companies; what follows "выдан" or
            // "issued" is the issuer's, and stays out.
            let seen = view.view_range(gap.clone());
            let text = &view.text[seen.clone()];
            let companies = rules::pack().quoted_companies(text);
            let names: Vec<Range<usize>> = name_runs(&text[..issued_at(text)])
                .into_iter()
                .filter(|name| {
                    !companies
                        .iter()
                        .any(|company| company.start < name.end && name.start < company.end)
                })
                // Words just before a number are its label, no one's name
                // ("Invoice No. 12345678").
                .filter(|name| {
                    !text[name.end..]
                        .trim_start_matches(|c: char| c.is_whitespace() || ".:№#*_-".contains(c))
                        .starts_with(|c: char| c.is_numeric())
                })
                .collect();
            for (category, found_at) in companies
                .into_iter()
                .map(|company| (Category::Organization, company))
                .chain(names.into_iter().map(|name| (Category::Person, name)))
            {
                let at = seen.start + found_at.start..seen.start + found_at.end;
                let part = view.source_range(at.clone());
                if rules::pack().identifying_at(source, part.clone(), &view.text[at], category)
                    && !detections.iter().chain(&found).any(|d| d.range == part)
                {
                    found.push(Detection {
                        range: part,
                        category,
                        ..*model
                    });
                }
            }
            for (value, label) in values_in(&view.text, view.view_range(gap)) {
                let (category, labelled, whole) = match &label {
                    None => (model.category, false, None),
                    Some(label) => match rules::pack().field_label(label) {
                        Some(rules::FieldLabel::Labelled(category, whole)) => {
                            (category, true, whole)
                        }
                        Some(rules::FieldLabel::Strict(category)) => (category, false, None),
                        None => continue,
                    },
                };
                // A phone ends before a year after it ("8 495 123-45-67
                // 2026 г.").
                let value = if category == Category::Phone {
                    value.start..value.start + phone_end(&view.text[value.clone()])
                } else {
                    value
                };
                let part = view.source_range(value.clone());
                let text = &view.text[value];
                if part.is_empty()
                    // A context's own value, its groups' spaces aside (an
                    // IBAN in fours).
                    || whole.is_some_and(|whole| {
                        !whole.is_match(text)
                            && !whole.is_match(&text.split_whitespace().collect::<String>())
                    })
                    || !identifier_shaped(text, category, labelled)
                    || !rules::pack().identifying_at(source, part.clone(), text, category)
                    || detections.iter().chain(&found).any(|d| d.range == part)
                {
                    continue;
                }
                found.push(Detection {
                    range: part,
                    category,
                    ..*model
                });
            }
        }
    }
    found
}

/// The pattern of a person's name in an identifier span's leftover text
/// (#381): initials before a surname, a surname with its initials, two
/// capitalised words or more, or two Latin capitals' words or more ("IVAN
/// PETROV", as a card prints it).
fn name_pattern() -> &'static regex::Regex {
    static NAME: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let word = r"\p{Lu}\p{Ll}+(?:-\p{Lu}\p{Ll}+)?";
        let initials = r"\p{Lu}\.(?:[\p{Zs}\t]?\p{Lu}\.)?";
        regex::Regex::new(&format!(
            r"\b(?:{initials}[\p{{Zs}}\t]?{word}|{word}[\p{{Zs}}\t]+{initials}|{word}(?:[\p{{Zs}}\t]+{word})+|[A-Z]{{2,}}(?:[\p{{Zs}}\t]+[A-Z]{{2,}})+\b)"
        ))
        .expect("name pattern")
    })
}

/// The names `name_pattern` finds in `text`.
fn name_runs(text: &str) -> Vec<Range<usize>> {
    name_pattern().find_iter(text).map(|m| m.range()).collect()
}

/// Whether `text` is one name of `name_pattern`'s shape, whole.
fn name_shaped(text: &str) -> bool {
    name_pattern()
        .find(text)
        .is_some_and(|m| m.start() == 0 && m.end() == text.len())
}

/// Where an issuer's words start in `text` ("выдан ОВД …", "issued by
/// …"), or its end.
fn issued_at(text: &str) -> usize {
    static ISSUED: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    ISSUED
        .get_or_init(|| {
            regex::Regex::new(r"(?i)\b(?:выдан\p{Alphabetic}*|issued)\b").expect("issuer pattern")
        })
        .find(text)
        .map_or(text.len(), |m| m.start())
}

/// The values in `range` of `text`, each with the words just before it
/// (its label: "р/с", "паспорт серии", "Tel."), if any: runs of tokens
/// holding a digit, each line apart, ended by a word, a dotted or ISO date
/// ("01.02.2010", which is no part of a value) or a token's comma or
/// semicolon, and joined by punctuation alone ("№", "-"). A label's words
/// are those since the last value, date, comma or semicolon; a number
/// sign or "No." after them and a connector before them ("и", "and") are
/// left out. A run's edges lose their punctuation, but a phone's "+" and
/// parentheses stay.
fn values_in(text: &str, range: Range<usize>) -> Vec<(Range<usize>, Option<String>)> {
    type Run<'t> = (Range<usize>, Vec<&'t str>);
    static DATE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let date = DATE.get_or_init(|| {
        regex::Regex::new(r"^(?:\d{1,2}[./]\d{1,2}[./]\d{2,4}(?:г)?|\d{4}-\d{2}-\d{2})$")
            .expect("date token pattern")
    });
    static IBAN_START: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let iban_start = IBAN_START
        .get_or_init(|| regex::Regex::new(r"^[A-Z]{2}\d{2}").expect("IBAN start pattern"));
    let edge = |c: char| ",;:.!?«»\"'“”„*_[]{}".contains(c);
    fn close<'t>(run: &mut Option<Run<'t>>, runs: &mut Vec<Run<'t>>) {
        if let Some(found) = run.take() {
            runs.push(found);
        }
    }
    let mut runs: Vec<Run<'_>> = Vec::new();
    let mut at = range.start;
    for line in text[range].split_inclusive('\n') {
        let mut words: Vec<&str> = Vec::new();
        let mut run: Option<Run<'_>> = None;
        for token in line.split(char::is_whitespace).filter(|t| !t.is_empty()) {
            let start = at + (token.as_ptr() as usize - line.as_ptr() as usize);
            let core = token.trim_matches(edge);
            if date.is_match(core) {
                close(&mut run, &mut runs);
                words.clear();
            } else if core.chars().any(char::is_numeric) {
                let end = start + token.len();
                run = Some(match run.take() {
                    Some((found, label)) => (found.start..end, label),
                    None => (start..end, std::mem::take(&mut words)),
                });
            } else if let Some((found, _)) = run.as_mut().filter(|(found, _)| {
                iban_start.is_match(
                    text[found.clone()].trim_start_matches(|c: char| !c.is_alphanumeric()),
                ) && core
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            }) {
                // An IBAN's letter group ("GB29 NWBK 6016 …").
                found.end = start + token.len();
            } else if core.chars().any(char::is_alphabetic) {
                if run.is_some() {
                    close(&mut run, &mut runs);
                    words.clear();
                }
                words.push(token);
            }
            if token.ends_with([',', ';']) {
                close(&mut run, &mut runs);
                words.clear();
            }
        }
        close(&mut run, &mut runs);
        at += line.len();
    }
    let connector = |word: &str| {
        ["и", "а", "and", "&", "or", "или"].contains(&rules::label_words(word).as_str())
    };
    let sign = |word: &str| ["no", "n", "nr", "nº"].contains(&rules::label_words(word).as_str());
    runs.into_iter()
        .filter_map(|(found, mut label)| {
            while label.last().is_some_and(|word| sign(word)) {
                label.pop();
            }
            let skip = label.iter().take_while(|word| connector(word)).count();
            let label = (skip < label.len()).then(|| label[skip..].join(" "));
            let value = &text[found.clone()];
            let lead = value.len()
                - value
                    .trim_start_matches(|c: char| !(c.is_alphanumeric() || "+(".contains(c)))
                    .len();
            let trail = value.len()
                - value
                    .trim_end_matches(|c: char| !(c.is_alphanumeric() || c == ')'))
                    .len();
            (found.start + lead < found.end - trail)
                .then(|| (found.start + lead..found.end - trail, label))
        })
        .collect()
}

/// Whether twenty digits are a Russian account's: its currency code, the
/// sixth to eighth digits, is the rouble's or a common currency's
/// ("40702810…"); a payment's УИН ("18810177…") or a budget code
/// ("18210102…") has none.
fn russian_account(value: &str) -> bool {
    let digits: String = value.chars().filter(char::is_ascii_digit).collect();
    ["810", "643", "840", "978", "156", "826", "756"].contains(&&digits[5..8])
}

/// How much of a phone run `value` is the phone: it ends once it has ten
/// or eleven digits and four digits alone come next (a year: "212 555
/// 0142 2026").
fn phone_end(value: &str) -> usize {
    let mut digits = 0;
    for token in value.split(char::is_whitespace).filter(|t| !t.is_empty()) {
        let at = token.as_ptr() as usize - value.as_ptr() as usize;
        if (10..=11).contains(&digits)
            && token.len() == 4
            && token.bytes().all(|b| b.is_ascii_digit())
        {
            return value[..at].trim_end().len();
        }
        digits += token.chars().filter(char::is_ascii_digit).count();
    }
    value.len()
}

/// Whether `value` reads as one value of an identifier `category`: digits
/// with spaces or dashes (#739). After its field's label (`labelled`) an
/// account has 8 to 34 digits, a document's number 6 to 20, a tax number 8
/// to 15 and a phone 7 to 15. With no label only the strict shapes count:
/// a Russian account's twenty digits (`russian_account`) or an IBAN, a
/// passport's series and number, a
/// tax number's ten or twelve digits, a phone with "+" or a bracketed code
/// or ten or eleven digits from 7 or 8 in groups. Thousands groups ("10 000
/// 000"), a date ("2026-03-12"), a span of years or a ZIP code ("2019-2026",
/// "62704-1234"), single digits apart ("1 0 1 1 0"), decimals and dotted
/// dates are none.
fn identifier_shaped(value: &str, category: Category, labelled: bool) -> bool {
    static NOISE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static IBAN: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static PASSPORT: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static CODE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let noise = NOISE.get_or_init(|| {
        regex::Regex::new(
            r"^(?:\d{1,3}(?:\s\d{3})+|\d{4}-\d{2}-\d{2}|\d{4,5}[-‑]\d{4}|\d(?:\s+\d)+)$",
        )
        .expect("noise pattern")
    });
    let iban = IBAN.get_or_init(|| {
        regex::Regex::new(r"^[A-Z]{2}\d{2}(?:\s?[A-Z0-9]){11,30}$").expect("IBAN pattern")
    });
    let passport = PASSPORT.get_or_init(|| {
        regex::Regex::new(r"^\d{2}\s?\d{2}\s?(?:№\s?)?\d{6}$").expect("passport pattern")
    });
    let code = CODE.get_or_init(|| {
        regex::Regex::new(r"^(?:\+\d|[78]?[\s-]*\(\d{2,5}\))").expect("phone code pattern")
    });
    let digits = value.chars().filter(char::is_ascii_digit).count();
    let letters = value.chars().filter(char::is_ascii_alphabetic).count();
    let made_of = |extra: &str| {
        value.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || (c.is_whitespace() && c != '\n')
                || "-‑".contains(c)
                || extra.contains(c)
        })
    };
    if noise.is_match(value) {
        return false;
    }
    match category {
        Category::Phone => {
            let groups: Vec<&str> = value
                .split(|c: char| !c.is_ascii_digit())
                .filter(|group| !group.is_empty())
                .collect();
            letters == 0
                && made_of("+()")
                && (7..=15).contains(&digits)
                && (labelled
                    || code.is_match(value)
                    || (10..=11).contains(&digits)
                        && value.starts_with(['7', '8'])
                        && groups.len() >= 3
                        && groups.iter().all(|group| group.len() <= 4))
        }
        Category::Bank => {
            made_of("")
                && (iban.is_match(value)
                    || letters == 0
                        && (digits == 20 && (labelled || russian_account(value))
                            || labelled && (8..=34).contains(&digits)))
        }
        Category::Identity => {
            made_of("№")
                && (passport.is_match(value)
                    || labelled && letters <= 3 && (6..=20).contains(&digits))
        }
        Category::Tax => {
            letters == 0
                && made_of("")
                && (matches!(digits, 10 | 12) || labelled && (8..=15).contains(&digits))
        }
        _ => false,
    }
}

/// Each labelled case number's mentions in `source` in another letter case,
/// or in the same wording where the model read one as another value, as
/// whole values, outside a precedent's citation and outside any value of
/// another category in `others` that reaches past the mention.
fn case_repeats<'a>(
    source: &str,
    view: &mdoc_pii::view::View,
    numbers: &[&Detection],
    precedents: &[Range<usize>],
    others: impl Iterator<Item = &'a Detection> + Clone,
) -> Vec<Detection> {
    // Identifier values: one the model guessed may be a case number it read
    // as TAX or the like; one a rule found, or after its own category's
    // label ("UTR T20418893"), is that category's value in any letter case.
    let mut guessed = std::collections::HashSet::new();
    let mut labelled = std::collections::HashSet::new();
    for other in others
        .clone()
        .filter(|other| rules::identifier_field(other.category))
    {
        let value = (other.range.start, other.range.end);
        if other.recognizer != mdoc_pii::Recognizer::Model || labelled_as(view, other) {
            labelled.insert(value);
        } else {
            guessed.insert(value);
        }
    }
    // An email, an account, an address or a web address may hold the
    // number ("claims+cl-2026-000123@insurer.example", "account
    // gb-2031-4471-0098", "Suite 2a-1234, 12 Harbour Road"): it is theirs,
    // whoever found them.
    let others: Vec<Range<usize>> = others
        .filter(|other| other.category != Category::CaseNumber)
        .map(|other| other.range.clone())
        .chain(urls::scan(source).into_iter().map(|url| url.range))
        .collect();
    let mut seen = std::collections::HashSet::new();
    let mut found = Vec::new();
    for rule in numbers {
        let text = &source[rule.range.clone()];
        if !seen.insert(text.to_lowercase()) {
            continue;
        }
        let Ok(pattern) = regex::RegexBuilder::new(&regex::escape(text))
            .case_insensitive(true)
            .build()
        else {
            continue;
        };
        for mention in pattern.find_iter(source) {
            let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
            // A separator and a letter or digit beyond it join a longer
            // value, as the review's whole values have it ("+cl-…@", "…-0098").
            let joined = |separator: Option<char>, next: Option<char>| {
                separator.is_some_and(|c| r"-/.:_\@+".contains(c)) && word(next)
            };
            let mut back = source[..mention.start()].chars().rev();
            let mut ahead = source[mention.end()..].chars();
            let (b1, b2) = (back.next(), back.next());
            let (a1, a2) = (ahead.next(), ahead.next());
            // The review finds the wording's own repeats, unless the model's
            // guess on one of them, earlier in the text, names them all.
            let repeats = mention.as_str() == text
                && (mention.range() == rule.range
                    || !guessed.contains(&(mention.start(), mention.end())));
            if repeats
                || labelled.contains(&(mention.start(), mention.end()))
                || word(b1)
                || word(a1)
                || joined(b1, b2)
                || joined(a1, a2)
                // A value of another category on exactly the repeat's span
                // is the number itself, which the model read as TAX or
                // the like: the repeat makes it CASE.
                || others.iter().any(|other| {
                    other.start < mention.end()
                        && mention.start() < other.end
                        && (other.start, other.end) != (mention.start(), mention.end())
                })
                || precedents
                    .iter()
                    .any(|case| case.start <= mention.start() && mention.end() <= case.end)
            {
                continue;
            }
            found.push(Detection {
                range: mention.range(),
                ..(*rule).clone()
            });
        }
    }
    found
}

/// Whether `value` stands after a label of its own category on its line
/// ("UTR T20418893" for TAX).
fn labelled_as(view: &mdoc_pii::view::View, value: &Detection) -> bool {
    let start = view.view_range(value.range.clone()).start;
    let line = view.text[..start].rfind('\n').map_or(0, |at| at + 1);
    matches!(
        rules::pack().field_label(&view.text[line..start]),
        Some(rules::FieldLabel::Labelled(category, _) | rules::FieldLabel::Strict(category))
            if category == value.category
    )
}

/// The model's wordings where the source spells them otherwise and the view
/// reads them the same: "Liora%20Nesket" in a link target, "Alice_Morgan"
/// in a file name, for a detected "Liora Nesket". Each is a
/// wording of its own, so Copy for AI replaces it as written.
fn respelt(source: &str, view: &mdoc_pii::view::View, model: &[Detection]) -> Vec<Detection> {
    if view.is_source() {
        return Vec::new();
    }
    // Each wording once per category: a wording the model gave two
    // categories gets both, and the review's conflict rules choose, as they
    // do where it is visible.
    let mut seen = std::collections::HashSet::new();
    let proposed: std::collections::HashSet<_> =
        model.iter().map(|d| (d.range.start, d.range.end)).collect();
    let mut found = Vec::new();
    for detection in model {
        let text = view.text[view.view_range(detection.range.clone())].to_owned();
        if !seen.insert((text.clone(), detection.category)) {
            continue;
        }
        for (at, _) in view.text.match_indices(&text) {
            let end = at + text.len();
            let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
            if word(view.text[..at].chars().next_back()) || word(view.text[end..].chars().next()) {
                continue;
            }
            let range = view.source_range(at..end);
            if !range.is_empty()
                && source[range.clone()] != text
                && !proposed.contains(&(range.start, range.end))
            {
                found.push(Detection {
                    range,
                    ..*detection
                });
            }
        }
    }
    found
}

/// Whether a span pattern's match stands beside the other detections. Rules
/// win the review's conflicts, so the match gives way, and the others
/// compete as they would without it, wherever it is not the widest
/// evidence: a model span of its category that reaches past it (the model
/// found more of the address), a span of another category across one of
/// its edges ("John Smith" in "12 Oak Road, John Smith"), or another
/// rule's span anywhere in it (a valid email). A model span inside the
/// match ("Ленина" in "ул. Ленина, д. 5", "Larch Road" of a whole address)
/// loses to it.
fn stands<'a>(mut others: impl Iterator<Item = &'a Detection>, rule: &Detection) -> bool {
    let range = &rule.range;
    !others.any(|span| {
        let overlaps = span.range.start < range.end && range.start < span.range.end;
        let inside = range.start <= span.range.start && span.range.end <= range.end;
        let strictly_inside = range.start < span.range.start && span.range.end < range.end;
        overlaps
            && if span.recognizer != mdoc_pii::Recognizer::Model {
                true
            } else if span.category == rule.category {
                !inside
            } else {
                !strictly_inside
            }
    })
}

fn category_of(label: &str) -> Option<Category> {
    FAMILIES
        .iter()
        .flat_map(|family| family.iter())
        .find_map(|(name, category)| (*name == label).then_some(*category))
}

/// The model stage: windows, inference and offsets checked, with no
/// correction. `clock` holds the scan to its limit; each stage and window
/// done counts as progress.
fn model_stage(
    source: &str,
    cancel: &AtomicBool,
    clock: &Clock,
    root: &Path,
    runtime: &Path,
    config: &mdoc_store::settings::PiiConfig,
    observer: &dyn ScanObserver,
) -> Result<(Vec<RawEntity>, ScanTimings), DetectError> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(DetectError::TooLarge);
    }
    let mut timings = ScanTimings::default();
    let mut lap = Instant::now();
    // Each stage done is progress for the stall guard, unless it was itself
    // past the limit when it returned.
    let mut split = || {
        let now = Instant::now();
        let elapsed = now - lap;
        lap = now;
        clock.step_done(cancel).map(|()| elapsed)
    };
    checkpoint(cancel, clock)?;
    let _inference = INFERENCE.try_lock().map_err(|_| DetectError::Busy)?;
    split()?;
    verify_model(root, config.model).map_err(|_| DetectError::NotSetUp)?;
    timings.verify = split()?;
    checkpoint(cancel, clock)?;
    mdoc_import::ocr::load_onnx_runtime(runtime)?;
    timings.runtime = split()?;
    let tasks = schema_tasks();
    let transformer = transformer(root, config.model)?;
    timings.tokenizer = split()?;
    let view = mdoc_pii::view::View::new(source);
    let (input, forms) = model_text(&view.text);
    let windows = distinct_windows(&input, &transformer, &tasks, cancel, clock)?;
    timings.windowing = split()?;
    let mut progress = ScanProgress {
        windows: windows.len(),
        chars: windows.iter().map(|(text, ..)| text.chars().count()).sum(),
        ..ScanProgress::default()
    };
    observer.progress(progress);
    let mut engine = load_engine(root, config.model)?;
    timings.engine_load = split()?;
    let params = inference_params(config);
    let mut raw = Vec::new();
    for (text, tokens, starts) in windows {
        clock.wait_out_pause(cancel, observer)?;
        split()?;
        run_window(&mut engine, text, &starts, &tasks, &params, &mut raw)?;
        timings.windows.push(WindowTiming {
            bytes: text.len(),
            tokens,
            inference: split()?,
        });
        checkpoint(cancel, clock)?;
        progress.done += 1;
        progress.chars_done += text.chars().count();
        observer.progress(progress);
    }
    let raw = rules::mark_weak(raw, config.threshold);
    Ok((to_source(source, &view, &forms, raw), timings))
}

fn transformer(
    root: &Path,
    model: mdoc_store::settings::PiiModel,
) -> Result<SchemaTransformer, DetectError> {
    SchemaTransformer::from_tokenizer_file(&root.join(model.folder()).join("tokenizer.json"))
        .map_err(|e| DetectError::Engine(e.to_string()))
}

fn inference_params(config: &mdoc_store::settings::PiiConfig) -> InferenceParams {
    InferenceParams {
        threshold: config.threshold.min(rules::WEAK),
        flat_ner: true,
        ..Default::default()
    }
}

/// A distinct window's text, its token count and every start it occurs at.
type Window<'a> = (&'a str, usize, Vec<usize>);

/// The source's model windows, each distinct text once with its token count
/// and every start it occurs at.
fn distinct_windows<'a>(
    source: &'a str,
    transformer: &SchemaTransformer,
    tasks: &[SchemaTask],
    cancel: &AtomicBool,
    clock: &Clock,
) -> Result<Vec<Window<'a>>, DetectError> {
    // A window's proposals depend only on its text, so a repeated paragraph
    // runs once and its results land on every repeat.
    let mut windows: Vec<(&str, usize, Vec<usize>)> = Vec::new();
    let mut seen = std::collections::HashMap::new();
    for (range, tokens) in bounded_windows(source, transformer, tasks, cancel, clock)? {
        let text = &source[range.clone()];
        let index = *seen.entry(text).or_insert_with(|| {
            windows.push((text, tokens, Vec::new()));
            windows.len() - 1
        });
        windows[index].2.push(range.start);
    }
    Ok(windows)
}

/// One window's entities with a known label, at each of its starts. Offsets
/// that don't round-trip to the entity's text reject the whole scan.
fn run_window(
    engine: &mut SpanEngine,
    text: &str,
    starts: &[usize],
    tasks: &[SchemaTask],
    params: &InferenceParams,
    raw: &mut Vec<RawEntity>,
) -> Result<(), DetectError> {
    let output = engine
        .extract_with(text, tasks, params)
        .map_err(|e| DetectError::Engine(e.to_string()))?;
    for entity in output.entities {
        if category_of(&entity.label).is_none() {
            continue;
        }
        if text.get(entity.char_start..entity.char_end) != Some(entity.text.as_str())
            || entity.char_start >= entity.char_end
        {
            return Err(DetectError::InvalidOffsets);
        }
        raw.extend(starts.iter().map(|start| RawEntity {
            start: start + entity.char_start,
            end: start + entity.char_end,
            label: entity.label.clone(),
            score: entity.score,
            text: entity.text.clone(),
            weak: false,
        }));
    }
    Ok(())
}

/// The model stage loaded once for many sources: the recognition tool's
/// snapshots and the detection gate. The app scans through
/// [`scan_config`], which builds its engine per scan. Holds the
/// model work permit while it lives.
pub struct ModelSession {
    engine: SpanEngine,
    transformer: SchemaTransformer,
    tasks: Vec<SchemaTask>,
    params: InferenceParams,
    threshold: f32,
    _inference: std::sync::MutexGuard<'static, ()>,
    _permit: mdoc_import::model_work::Permit,
}

impl ModelSession {
    /// Verifies the model under `root` and loads it with the ONNX Runtime
    /// library at `runtime`; never downloads.
    pub fn load(
        root: &Path,
        runtime: &Path,
        config: &mdoc_store::settings::PiiConfig,
    ) -> Result<Self, DetectError> {
        if !mdoc_store::settings::unit_interval(config.threshold) {
            return Err(DetectError::InvalidThreshold);
        }
        let permit = mdoc_import::model_work::Permit::acquire_for("pseudonymization scanning")?;
        let inference = INFERENCE.try_lock().map_err(|_| DetectError::Busy)?;
        verify_model(root, config.model).map_err(|_| DetectError::NotSetUp)?;
        mdoc_import::ocr::load_onnx_runtime(runtime)?;
        Ok(Self {
            transformer: transformer(root, config.model)?,
            engine: load_engine(root, config.model)?,
            tasks: schema_tasks(),
            params: inference_params(config),
            threshold: config.threshold,
            _inference: inference,
            _permit: permit,
        })
    }

    /// The model stage over one source, as a scan runs it, with the scan's
    /// size limit and desktop's deadline.
    pub fn entities(&mut self, source: &str) -> Result<Vec<RawEntity>, DetectError> {
        if source.len() > MAX_SOURCE_BYTES {
            return Err(DetectError::TooLarge);
        }
        let cancel = AtomicBool::new(false);
        let clock = Clock::new(ScanLimit::DESKTOP);
        let view = mdoc_pii::view::View::new(source);
        let (input, forms) = model_text(&view.text);
        let windows = distinct_windows(&input, &self.transformer, &self.tasks, &cancel, &clock)?;
        let mut raw = Vec::new();
        for (text, _, starts) in windows {
            checkpoint(&cancel, &clock)?;
            run_window(
                &mut self.engine,
                text,
                &starts,
                &self.tasks,
                &self.params,
                &mut raw,
            )?;
        }
        let raw = rules::mark_weak(raw, self.threshold);
        Ok(to_source(source, &view, &forms, raw))
    }
}

fn schema_tasks() -> Vec<SchemaTask> {
    FAMILIES
        .iter()
        .map(|family| {
            SchemaTask::Entities(family.iter().map(|(label, _)| (*label).into()).collect())
        })
        .collect()
}

/// ONNX Runtime's threads for the detector: 4, unless `MDOC_DETECT_THREADS`
/// names another count. The Android spike times other counts with it;
/// nothing else sets it.
fn intra_threads() -> usize {
    std::env::var("MDOC_DETECT_THREADS")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|&threads| threads > 0)
        .unwrap_or(4)
}

fn load_engine(
    root: &Path,
    model: mdoc_store::settings::PiiModel,
) -> Result<SpanEngine, DetectError> {
    SpanEngine::new(
        SpanConfig::new(root)
            .with_precision(precision(model))
            .with_execution(ExecutionMode::Standard)
            .with_intra_threads(intra_threads()),
    )
    .map_err(|e| DetectError::Engine(e.to_string()))
}

/// One full model window timed on its own: the longest whole-word prefix of
/// `text` that fits 512 schema+text tokens.
#[derive(Clone, Debug)]
pub struct WindowProbe {
    pub tokens: usize,
    pub bytes: usize,
    /// Loading ONNX Runtime into ort; the first call in a process pays it.
    pub runtime: Duration,
    /// Building the sessions: cold on the first engine in a process.
    pub engine_load: Duration,
    /// Each timed inference over the window.
    pub runs: Vec<Duration>,
}

/// Measures [`WindowProbe`] `runs` times on explicit paths, as [`scan_at`]
/// loads them. Takes the model work permit.
pub fn probe_window(
    text: &str,
    root: &Path,
    runtime: &Path,
    config: &mdoc_store::settings::PiiConfig,
    runs: usize,
) -> Result<WindowProbe, DetectError> {
    let _permit = mdoc_import::model_work::Permit::acquire_for("pseudonymization scanning")?;
    let _inference = INFERENCE.try_lock().map_err(|_| DetectError::Busy)?;
    verify_model(root, config.model).map_err(|_| DetectError::NotSetUp)?;
    let started = Instant::now();
    mdoc_import::ocr::load_onnx_runtime(runtime)?;
    let runtime_load = started.elapsed();
    let (input, _) = model_text(text);
    let text = input.as_ref();
    let tasks = schema_tasks();
    let transformer = SchemaTransformer::from_tokenizer_file(
        &root.join(config.model.folder()).join("tokenizer.json"),
    )
    .map_err(|e| DetectError::Engine(e.to_string()))?;
    let tokens = |end: usize| -> Result<usize, DetectError> {
        transformer
            .transform(&text[..end], &tasks)
            .map(|record| record.input_ids.len())
            .map_err(|e| DetectError::Engine(e.to_string()))
    };
    // Word ends, then the last one whose prefix still fits.
    let ends: Vec<usize> = text
        .char_indices()
        .filter(|(_, c)| c.is_whitespace())
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .filter(|&end| end > 0)
        .collect();
    let (mut low, mut high) = (0, ends.len());
    while low < high {
        let mid = (low + high).div_ceil(2);
        if tokens(ends[mid - 1])? <= MAX_INPUT_TOKENS {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let end = *ends
        .get(low.checked_sub(1).ok_or(DetectError::WordTooLong)?)
        .ok_or(DetectError::WordTooLong)?;
    let window = &text[..end];
    let count = tokens(end)?;
    let started = Instant::now();
    let mut engine = load_engine(root, config.model)?;
    let engine_load = started.elapsed();
    let params = InferenceParams {
        threshold: config.threshold,
        flat_ner: true,
        ..Default::default()
    };
    let mut timed = Vec::with_capacity(runs);
    for _ in 0..runs {
        let started = Instant::now();
        engine
            .extract_with(window, &tasks, &params)
            .map_err(|e| DetectError::Engine(e.to_string()))?;
        timed.push(started.elapsed());
    }
    Ok(WindowProbe {
        tokens: count,
        bytes: window.len(),
        runtime: runtime_load,
        engine_load,
        runs: timed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_model_spans_restore_original_punctuation_and_source_offsets() {
        // (source, the spans the model proposes in its input, the source
        // text each becomes)
        for (source, proposed, expected) in [
            (
                "Орг: Pellam Company of Ohio L.L.C.;",
                &["Pellam Company of Ohio L L C"][..],
                &["Pellam Company of Ohio L.L.C"][..],
            ),
            (
                "Орг: Pellam&nbsp;Company of Ohio L.L.C.;",
                &["Pellam\u{a0}Company of Ohio L L C"],
                &["Pellam&nbsp;Company of Ohio L.L.C"],
            ),
            // A span ending inside the form takes all of it.
            (
                "Landlord: Taubman Creek Shopping Center L.L.C.;",
                &["Taubman Creek Shopping Center L L"],
                &["Taubman Creek Shopping Center L.L.C"],
            ),
            (
                "Counsel: Smith & Jones, P.L.L.C.",
                &["Smith & Jones, P L L"],
                &["Smith & Jones, P.L.L.C"],
            ),
            // So does a span starting inside it.
            ("Landlord: Ashmoor L.L.C. sued", &["L C"], &["L.L.C"]),
            // A period the Markdown view decodes.
            (
                "Landlord: Ashmoor Center L&#46;L.C.;",
                &["Ashmoor Center L L"],
                &["Ashmoor Center L&#46;L.C"],
            ),
            // Two forms in one window.
            (
                "Landlords: Ashmoor Center L.L.C.; Pellam Company of Ohio L.L.C.",
                &["Ashmoor Center L L", "Pellam Company of Ohio L L C"],
                &["Ashmoor Center L.L.C", "Pellam Company of Ohio L.L.C"],
            ),
        ] {
            let view = mdoc_pii::view::View::new(source);
            let (input, forms) = model_text(&view.text);
            assert_eq!(input.len(), view.text.len());
            let raw = proposed
                .iter()
                .map(|text| {
                    let start = input.find(text).unwrap();
                    RawEntity {
                        start,
                        end: start + text.len(),
                        label: "organization".into(),
                        score: 0.9,
                        text: (*text).into(),
                        weak: false,
                    }
                })
                .collect();
            let restored = to_source(source, &view, &forms, raw);
            let texts: Vec<&str> = restored.iter().map(|entity| entity.text.as_str()).collect();
            assert_eq!(texts, expected, "{source}");
            for entity in &restored {
                assert_eq!(&source[entity.start..entity.end], entity.text);
                // The final dot stays outside the span.
                assert_eq!(&source[entity.end..entity.end + 1], ".", "{source}");
            }
        }
    }

    #[test]
    fn manual_selections_guess_categories_without_a_model() {
        let guess = |source: &str, value: &str| {
            let start = source.find(value).unwrap();
            guess_category(source, start..start + value.len())
        };
        assert_eq!(
            guess("Write to anna@example.invalid.", "anna@example.invalid"),
            Category::Email
        );
        assert_eq!(guess("ИНН 500100732259", "500100732259"), Category::Tax);
        assert_eq!(
            guess("Call +7 (495) 123-45-67", "+7 (495) 123-45-67"),
            Category::Phone
        );
        assert_eq!(guess("Signed 12.03.2026", "12.03.2026"), Category::Date);
        assert_eq!(guess("On 2026-03-12", "2026-03-12"), Category::Date);
        assert_eq!(
            guess("От 12 марта 2026 г. до", "12 марта 2026 г."),
            Category::Date
        );
        assert_eq!(guess("On March 12, 2026", "March 12, 2026"), Category::Date);
        assert_eq!(
            guess(
                "Дата: «\\_\\__» __________ 2026 г.",
                "«\\_\\__» __________ 2026 г."
            ),
            Category::Date
        );
        assert_eq!(
            guess("В «12» марта 2026", "«12» марта 2026"),
            Category::Date
        );
        assert_eq!(guess("В 2026 г.", "2026 г."), Category::Other);
        assert_eq!(
            guess("Планируемая дата", "Планируемая дата"),
            Category::Other
        );
        assert_eq!(
            guess("Мария Петрова-Иванова", "Мария Петрова-Иванова"),
            Category::Person
        );
        assert_eq!(guess("J.R. Smith", "J.R. Smith"), Category::Person);
        // #2267: after a title, in small letters too; the title itself, or a
        // number after it, is nobody.
        for (source, value, category) in [
            ("ask mrs penhallow", "penhallow", Category::Person),
            ("(Mr. penhallow)", "penhallow", Category::Person),
            ("the judge penhallow", "penhallow", Category::Person),
            ("before HHJ penhallow", "penhallow", Category::Person),
            ("a notary public penhallow", "penhallow", Category::Person),
            ("для г-жа павлова", "павлова", Category::Person),
            ("иск гр. павлова", "павлова", Category::Person),
            ("mrs 4471", "4471", Category::Other),
            ("ask mrs penhallow", "mrs", Category::Other),
            ("the red penhallow", "penhallow", Category::Other),
            ("mrs\npenhallow", "penhallow", Category::Other),
        ] {
            assert_eq!(guess(source, value), category, "{source}");
        }
        assert_eq!(
            guess("ООО «Ромашка» agreed", "ООО «Ромашка»"),
            Category::Organization
        );
        assert_eq!(
            guess("Acme Ltd. agreed", "Acme Ltd."),
            Category::Organization
        );
        assert_eq!(
            guess("Павлова М.С. agreed", "Павлова М.С."),
            Category::Person
        );
    }
    /// #1023: the fictional people of a CSV imported from Windows-1251,
    /// KOI8-R, UTF-8 with a BOM or Windows-1252 are people to the scan's
    /// model-free stages: a selection of one guesses Person, and the model's
    /// span for one survives the correction stage.
    #[test]
    fn people_in_a_legacy_encoded_csv_are_found() {
        let fixtures =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/import");
        for (name, people) in [
            ("russian-utf8-bom.csv", RUSSIAN_PEOPLE),
            ("russian-windows-1251.csv", RUSSIAN_PEOPLE),
            ("russian-koi8-r.csv", RUSSIAN_PEOPLE),
            ("western-windows-1252.csv", WESTERN_PEOPLE),
        ] {
            let bytes = std::fs::read(fixtures.join(name)).unwrap();
            let source = mdoc_import::import::convert_bytes(&bytes, Some("csv"))
                .unwrap()
                .markdown;
            for person in people {
                let start = source
                    .find(person)
                    .unwrap_or_else(|| panic!("{name}: {person}"));
                let range = start..start + person.len();
                assert_eq!(
                    guess_category(&source, range.clone()),
                    Category::Person,
                    "{name}: {person}"
                );
                let raw = [RawEntity {
                    start,
                    end: range.end,
                    label: "person".into(),
                    score: 0.9,
                    text: person.to_string(),
                    weak: false,
                }];
                assert!(
                    correct(&source, &raw)
                        .iter()
                        .any(|d| d.range == range && d.category == Category::Person),
                    "{name}: {person}"
                );
            }
        }
    }
    const RUSSIAN_PEOPLE: &[&str] = &[
        "Белозёрова Анна Викторовна",
        "Кудрявцев Олег Петрович",
        "Шелестова Ирина Юрьевна",
    ];
    const WESTERN_PEOPLE: &[&str] = &["François Dupré", "Jürgen Weißmüller", "Inés Peñalosa"];

    /// #397: the model reads an identifier column's cells with their
    /// header; a span over the header and the value maps to the cell, one
    /// only over the header goes, and a label rule finds the value.
    #[test]
    fn identifier_columns_map_back_to_their_cells() {
        let source = "| Фамилия | Паспорт | ИНН |\n| --- | --- | --- |\n| Кий | 46 82 731609 | 508614729031 |\n";
        let view = mdoc_pii::view::View::new(source);
        // The first `text` in the view from `from` on.
        let entity = |from: &str, text: &str, label: &str| {
            let start = view.text.find(from).unwrap();
            RawEntity {
                start,
                end: start + text.len(),
                label: label.into(),
                score: 0.9,
                text: text.into(),
                weak: false,
            }
        };
        let raw = vec![
            entity("Кий", "Кий", "person"),
            entity("Паспорт: 4", "Паспорт: 46 82 731609", "passport"),
            entity("ИНН: 5", "ИНН", "tax"),
        ];
        let found: Vec<_> = to_source(source, &view, &[], raw)
            .into_iter()
            .map(|entity| (entity.text, entity.label))
            .collect();
        assert_eq!(
            found,
            [
                ("Кий".into(), "person".into()),
                ("46 82 731609".into(), "passport".into())
            ]
        );
        let found: Vec<_> = correct(source, &[])
            .into_iter()
            .map(|d| (&source[d.range], d.category))
            .collect();
        // The surname by its column (#397), the INN and the passport by
        // their labels' (#381).
        assert_eq!(
            found,
            [
                ("Кий", Category::Person),
                ("508614729031", Category::Tax),
                ("46 82 731609", Category::Identity)
            ]
        );
    }

    /// Issue #302: a section scans the same alone and repeated 40 times.
    #[test]
    #[ignore = "requires preverified qualification cache and installed native runtime; no downloads"]
    fn a_long_document_proposes_what_its_sections_do() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.qualification/models/gliner2-pii-fp16");
        let runtime = std::env::var_os("MDOC_ONNX_RUNTIME")
            .map(PathBuf::from)
            .unwrap_or_else(|| mdoc_import::ocr::onnx_runtime(false).unwrap());
        let scan = |source: &str| {
            let (detected, timings) = scan_timed(
                source,
                &AtomicBool::new(false),
                &root,
                &runtime,
                &mdoc_store::settings::PiiConfig::default(),
                ScanLimit::DESKTOP,
                &|_: ScanProgress| {},
            )
            .unwrap();
            let found: std::collections::BTreeSet<_> = detected
                .iter()
                .map(|d| (source[d.range.clone()].to_owned(), d.category.token()))
                .collect();
            (found, detected.len(), timings)
        };
        let section = windows::tests::settlement_section();
        let (alone, alone_count, _) = scan(&section);
        let long = section.repeat(40);
        let (repeated, repeated_count, timings) = scan(&long);
        eprintln!(
            "{} bytes: {} model windows, {:.2}s",
            long.len(),
            timings.windows.len(),
            timings.total.as_secs_f64()
        );
        assert_eq!(repeated, alone);
        assert_eq!(repeated_count, 40 * alone_count);
        for (text, _) in &alone {
            assert!(
                !["Ms", "adviser", "husband"].contains(&text.as_str()),
                "{text}"
            );
        }
    }

    /// #746: an escaped `_` and a plain one are one address, under one alias.
    /// (The addresses alone are cases in `cases/web-and-email.toml`.)
    #[test]
    fn an_escaped_and_a_plain_underscore_are_one_address() {
        let both = r"Write \_roman@kadry.invalid or [mail](mailto:_roman@kadry.invalid).";
        let asked = recognition::asked(both, correct(both, &[]))
            .unwrap()
            .into_iter();
        let aliases: Vec<_> = asked
            .map(|(span, alias)| (&both[span.range], alias))
            .collect();
        assert_eq!(
            aliases,
            [
                (r"\_roman@kadry.invalid", "EMAIL_1".to_owned()),
                ("_roman@kadry.invalid", "EMAIL_1".to_owned())
            ]
        );
    }
}
