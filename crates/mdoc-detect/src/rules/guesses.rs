//! What a manual selection is guessed to be, read apart from the rest of the
//! pack: the app asks in UI code, where compiling all of the pack's patterns
//! would hold up the window for seconds.
use super::FILES;
use super::load::{File, rust_classes};
use mdoc_pii::Category;
use regex::Regex;
use std::sync::LazyLock;

/// A category's `guess` patterns and `guess_words`. `Pack::load` checks them.
pub(super) struct Guess {
    pub(super) category: Category,
    pub(super) patterns: Vec<Regex>,
    pub(super) words: Vec<String>,
}

impl Guess {
    pub(super) fn pattern(pattern: &str) -> Result<Regex, regex::Error> {
        Regex::new(&format!("^(?:{})$", rust_classes(pattern)))
    }

    fn takes(&self, text: &str) -> bool {
        let listed = |word: &str| (self.words.iter()).any(|one| one.eq_ignore_ascii_case(word));
        self.patterns.iter().any(|pattern| pattern.is_match(text))
            || text.split(|c: char| !c.is_alphanumeric()).any(listed)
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
