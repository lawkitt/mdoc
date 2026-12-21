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

    pub fn load(settings: Option<&Path>) {
        let tag = settings.and_then(|path| {
            std::fs::read_to_string(path.with_file_name("interface-language")).ok()
        });
        ACTIVE.set(
            Self::all()
                .find(|language| Some(language.tag()) == tag.as_deref().map(str::trim))
                .unwrap_or_default(),
        );
    }

    // Desktop-only preference beside shared settings. Commit the short tag
    // atomically before the user can quit to change language.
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
    match Language::active().0 {
        0 => english,
        i => messages::lookup(english).map_or(english, |row| row[i - 1]),
    }
}
