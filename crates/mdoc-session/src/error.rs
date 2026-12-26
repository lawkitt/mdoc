/// Why a core call failed, in the words of the crate that failed.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("{message}")]
    Import { message: String },
    /// A PDF has pages without a text layer: import it again with OCR, or
    /// with native text only. Pages are 1-based.
    #[error("This PDF requires OCR.")]
    NeedsOcr { pages: Vec<u32>, page_count: u32 },
    /// A locked DOCX or PDF and no password: the app asks for one.
    #[error("{}", mdoc_import::import::ImportError::PasswordRequired)]
    NeedsPassword,
    /// The password given doesn't unlock the document: the app asks again.
    #[error("{}", mdoc_import::import::ImportError::WrongPassword)]
    WrongPassword,
    #[error("{message}")]
    Ocr { message: String },
    #[error("{message}")]
    Detect { message: String },
    /// The user cancelled the job, or a newer job replaced it.
    #[error("Cancelled.")]
    Cancelled,
    /// A review transition did not apply: the text or mention changed.
    #[error("{message}")]
    Review { message: String },
    /// Reading or writing the Vault, or one of its rules (one Project per
    /// document, a document saved elsewhere since it was read).
    #[error("{message}")]
    Project { message: String },
    /// Verifying or installing a model file.
    #[error("{message}")]
    Setup { message: String },
    /// An argument the platform passed is not one the core accepts.
    #[error("{message}")]
    Invalid { message: String },
    /// An edit made in a text that is another by now: the view reads the text
    /// again, and the user need not hear of it.
    #[error("The edit is of another text.")]
    AnotherText,
    #[error("{message}")]
    Io { message: String },
}

/// Why a review call (`DocumentSession::review`, `hand_off`) did not
/// apply, typed so each shows its own message.
#[derive(Debug, thiserror::Error)]
pub enum ReviewError {
    /// Copy for AI and Share wait, for `why`.
    #[error("The document may not leave for an AI yet.")]
    NotReady {
        why: crate::document_session::NotReady,
    },
    /// A label is made of Latin letters.
    #[error("Write the alias in Latin letters.")]
    NoLabel,
    /// A label may not be a word of a known name.
    #[error("That is a word of a name mdoc knows. Choose another one.")]
    KnownWord,
    /// The mention or identity named is not in the review now.
    #[error("That name is no longer in the document.")]
    NotFound,
    /// Another window or app changed what it was made for: the snapshot shows
    /// that now, and the user may do it again.
    #[error("The document changed in another window, so nothing was done. Check it and try again.")]
    ChangedElsewhere,
    /// The core refused the change (two names of different
    /// categories, no document), in its own words.
    #[error("{message}")]
    Refused { message: String },
    /// Reading or writing the document or its Project failed.
    #[error("{message}")]
    Storage { message: String },
}

impl From<CoreError> for ReviewError {
    fn from(error: CoreError) -> Self {
        match error {
            CoreError::Io { message } => Self::Storage { message },
            error => Self::Refused {
                message: error.to_string(),
            },
        }
    }
}

impl From<ReviewError> for CoreError {
    fn from(error: ReviewError) -> Self {
        match error {
            ReviewError::Storage { message } => Self::Io { message },
            error => Self::review(error.to_string()),
        }
    }
}

impl CoreError {
    pub(crate) fn review(message: impl Into<String>) -> Self {
        Self::Review {
            message: message.into(),
        }
    }
    pub(crate) fn project(message: impl Into<String>) -> Self {
        Self::Project {
            message: message.into(),
        }
    }
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid {
            message: message.into(),
        }
    }
}

impl From<mdoc_import::import::ImportError> for CoreError {
    fn from(error: mdoc_import::import::ImportError) -> Self {
        use mdoc_import::import::ImportError;
        match error {
            ImportError::Cancelled => Self::Cancelled,
            ImportError::NeedsOcr(_, pages, _, page_count) => Self::NeedsOcr { pages, page_count },
            ImportError::PasswordRequired => Self::NeedsPassword,
            ImportError::WrongPassword => Self::WrongPassword,
            error => Self::Import {
                message: error.to_string(),
            },
        }
    }
}

impl From<mdoc_import::ocr::SetupError> for CoreError {
    fn from(error: mdoc_import::ocr::SetupError) -> Self {
        Self::Ocr {
            message: error.to_string(),
        }
    }
}

impl From<mdoc_detect::DetectError> for CoreError {
    fn from(error: mdoc_detect::DetectError) -> Self {
        match error {
            mdoc_detect::DetectError::Cancelled => Self::Cancelled,
            error => Self::Detect {
                message: error.to_string(),
            },
        }
    }
}

impl From<mdoc_vault::VaultError> for CoreError {
    fn from(error: mdoc_vault::VaultError) -> Self {
        use mdoc_vault::VaultError;
        match error {
            VaultError::Io(error) => error.into(),
            VaultError::InvalidId => Self::invalid(error.to_string()),
            error => Self::project(error.to_string()),
        }
    }
}

impl From<mdoc_import::model_download::DownloadError> for CoreError {
    fn from(error: mdoc_import::model_download::DownloadError) -> Self {
        Self::Setup {
            message: error.to_string(),
        }
    }
}

impl From<std::io::Error> for CoreError {
    fn from(error: std::io::Error) -> Self {
        Self::Io {
            message: error.to_string(),
        }
    }
}
