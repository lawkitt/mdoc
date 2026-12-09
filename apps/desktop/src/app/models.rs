//! What setup and Settings show for each downloadable model. Settings hold
//! plain model IDs; each engine knows its own manifest, languages and
//! downloads, so these dispatch to the OCR module and `mdoc_detect`.
use mdoc_import::{model_download::Pending, ocr};
use mdoc_store::settings::Model;

pub(crate) use super::text::{setup_label, short_name};

pub fn check_status(result: Result<bool, String>) -> mdoc_store::model_state::Status {
    use mdoc_store::model_state::Status;
    if !ocr::SUPPORTED {
        return Status::Unavailable(super::text::UNSUPPORTED.into());
    }
    match result {
        Ok(true) => Status::Ready,
        Ok(false) => Status::Missing,
        Err(error) => Status::Unavailable(error),
    }
}

/// Metadata only; unit tests never inspect the real profile's installations.
pub fn files(model: Model) -> Vec<std::path::PathBuf> {
    if cfg!(test) {
        return Vec::new();
    }
    let Ok(root) = ocr::root() else {
        return Vec::new();
    };
    match model {
        Model::Ocr(m) => ocr::model_files(&root, m),
        Model::Pii(m) => mdoc_detect::root_for(m)
            .map(|path| mdoc_detect::model_files(&path, &root, m))
            .unwrap_or_default(),
    }
}

/// Plain-language row title, e.g. "English & Russian" or "Standard".
pub fn title(model: Model) -> String {
    match model {
        Model::Ocr(m) => ocr::title(m),
        Model::Pii(m) => m.title().into(),
    }
}

pub fn pending(model: Model) -> Pending {
    match model {
        // Tests never read the real profile's installed models.
        Model::Ocr(m) => ocr::pending(ocr::root().ok().filter(|_| !cfg!(test)).as_deref(), m),
        Model::Pii(m) => mdoc_detect::pending(
            m,
            mdoc_detect::root_for(m)
                .ok()
                .filter(|_| !cfg!(test))
                .as_deref(),
            ocr::root().ok().filter(|_| !cfg!(test)).as_deref(),
        ),
    }
}

/// Attribution for exactly the files setup offers, including ONNX exports.
pub fn source_and_license(model: Model) -> (String, String) {
    match model {
        Model::Ocr(m) => ocr::source_and_license(m),
        Model::Pii(m) => mdoc_detect::source_and_license(m),
    }
}

pub fn attribution_label(model: Model) -> String {
    let (source, license) = source_and_license(model);
    super::text::attribution(source, license)
}
