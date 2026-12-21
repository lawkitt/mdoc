//! Desktop interface language. Load on the UI thread before building menus.
//! Workers, input languages and document text never use this choice.
mod messages;
use std::{
    cell::Cell,
    io::{self, Write},
    path::Path,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Language(usize);

// Order matches the translation columns in messages.
const LANGUAGES: [(&str, &str); 10] = [
    ("en", "English"),
    ("ru", "Русский"),
    ("es", "Español"),
    ("pt-BR", "Português (Brasil)"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("zh-Hans", "简体中文"),
    ("ja", "日本語"),
    ("hi", "हिन्दी"),
    ("ko", "한국어"),
];
thread_local! {
    static ACTIVE: Cell<Language> = const { Cell::new(Language(0)) };
}

impl Language {
    pub fn all() -> impl Iterator<Item = Self> {
        (0..LANGUAGES.len()).map(Self)
    }
    pub fn tag(self) -> &'static str {
        LANGUAGES[self.0].0
    }
    pub fn name(self) -> &'static str {
        LANGUAGES[self.0].1
    }
    pub fn active() -> Self {
        ACTIVE.get()
    }

    /// Change only interface copy on the UI thread.
    pub fn activate(self) {
        ACTIVE.set(self);
    }

    pub fn translate(self, english: &'static str) -> &'static str {
        self.translation(english).unwrap_or(english)
    }

    fn translation(self, english: &str) -> Option<&'static str> {
        match self.0 {
            0 => None,
            i => messages::lookup(english).map(|row| row[i - 1]),
        }
    }

    pub fn load(settings: Option<&Path>) {
        Self::saved(settings).activate();
    }

    pub fn saved(settings: Option<&Path>) -> Self {
        let tag = settings.and_then(|path| {
            std::fs::read_to_string(path.with_file_name("interface-language")).ok()
        });
        Self::all()
            .find(|language| Some(language.tag()) == tag.as_deref().map(str::trim))
            .unwrap_or_default()
    }

    // Desktop-only preference beside shared settings. Commit the short tag
    // atomically before changing the visible language.
    pub fn save(self, settings: &Path) -> io::Result<()> {
        let dir = settings.parent().ok_or(io::ErrorKind::InvalidInput)?;
        std::fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(self.tag().as_bytes())?;
        file.persist(dir.join("interface-language"))?;
        Ok(())
    }
}

/// Only static display copy. Selectors and command identities stay stable.
pub(crate) fn t(english: &'static str) -> &'static str {
    Language::active().translate(english)
}

pub(crate) fn translation(english: &str) -> Option<&'static str> {
    Language::active().translation(english)
}

/// Translate a stored interface message at display time. Unrecognized
/// diagnostics keep their full detail. Never pass document content here.
pub(crate) fn message(english: String) -> String {
    translation(&english).map(str::to_owned).unwrap_or(english)
}

/// Keep the original English formatter, including its singular and plural
/// forms, whenever the current language has no template for a review label.
pub(crate) fn localized(
    key: &'static str,
    values: &[(&str, &dyn std::fmt::Display)],
    english: impl FnOnce() -> String,
) -> String {
    if translation(key).is_some() {
        phrase(key, values)
    } else {
        english()
    }
}

/// Substitute named values in translation order. Never interpret braces in
/// a title, project name or any other inserted value as another placeholder.
pub(crate) fn phrase(english: &'static str, values: &[(&str, &dyn std::fmt::Display)]) -> String {
    use std::fmt::Write;
    let mut rest = t(english);
    let mut out = String::new();
    while let Some((before, tail)) = rest.split_once('{') {
        let Some((key, after)) = tail.split_once('}') else {
            break;
        };
        let Some((_, value)) = values.iter().find(|(name, _)| *name == key) else {
            break;
        };
        out.push_str(before);
        write!(out, "{value}").expect("write to String");
        rest = after;
    }
    out.push_str(rest);
    out
}
