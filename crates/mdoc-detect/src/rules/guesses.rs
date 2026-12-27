//! What a manual selection is guessed to be, read apart from the rest of the
//! pack: the app asks in UI code, where compiling all of the pack's patterns
//! would hold up the window for seconds.
use super::FILES;
use super::load::{File, rust_classes};
use mdoc_pii::{Category, legal_forms};
use regex::Regex;
use std::sync::LazyLock;

/// A category's `guess` patterns, which `Pack::load` checks. A legal form is
/// an organization's.
pub(super) struct Guess {
    pub(super) category: Category,
    pub(super) patterns: Vec<Regex>,
}

impl Guess {
    pub(super) fn pattern(pattern: &str) -> Result<Regex, regex::Error> {
        Regex::new(&format!("^(?:{})$", rust_classes(pattern)))
    }

    fn takes(&self, text: &str) -> bool {
        let mut words = text.split(|c: char| !c.is_alphanumeric());
        self.patterns.iter().any(|pattern| pattern.is_match(text))
            || self.category == Category::Organization && words.any(legal_forms::is_short)
    }
}

/// The first category, in pack order, whose guesses take a manual selection.
pub(crate) fn guess(text: &str) -> Option<Category> {
    static GUESSES: LazyLock<Vec<Guess>> = LazyLock::new(|| {
        let mut guesses = Vec::new();
        for (_, source) in &FILES {
            let file: File = toml::from_str(source).expect("rule pack");
            file.add_guesses(&mut guesses);
        }
        guesses
    });
    let guess = GUESSES.iter().find(|guess| guess.takes(text));
    guess.map(|guess| guess.category)
}
