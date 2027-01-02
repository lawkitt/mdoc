//! Titles and roles beside a name, read apart from the rest of the pack: the
//! app asks for them in UI code, where compiling all of the pack's patterns
//! would hold up the window for seconds.
use super::load::{File, rust_classes};
use super::{FILES, Never};
use regex::Regex;
use std::{
    collections::{BTreeSet, HashSet},
    sync::LazyLock,
};

/// What of the pack says that a word is no part of the name beside it.
/// `Pack::load` checks the same entries.
#[derive(Default)]
pub(super) struct Roles {
    /// The `person_role` entries.
    pub(super) never: Vec<Never>,
    /// Lowercase words of the span fixes: titles, person documents' words and
    /// nouns after a person's name.
    pub(super) words: HashSet<String>,
    /// The PERSON fixes' `trim`: titles alone.
    pub(super) titles: HashSet<String>,
    /// The PERSON fixes' `trim_start`.
    pub(super) prefixes: Vec<Regex>,
}

/// The pack's roles, read once.
static ROLES: LazyLock<Roles> = LazyLock::new(|| {
    let mut roles = Roles::default();
    for (_, source) in &FILES {
        let file: File = toml::from_str(source).expect("rule pack");
        file.add_roles(&mut roles);
    }
    roles
});

/// The titles and roles in `source`, as [`crate::role_words`] gives them.
pub(crate) fn role_words(source: &str) -> Vec<String> {
    ROLES.within(source)
}

/// Whether `before`, the text of a line up to a name, ends with a person's
/// title: "mrs", "Dr.", "HHJ", "notary public", "г-жа".
pub(crate) fn ends_with_title(before: &str) -> bool {
    let words: Vec<&str> = before.split_whitespace().collect();
    let apart = before.ends_with(char::is_whitespace);
    // No title of the pack is longer than five words.
    apart
        && (words.len().saturating_sub(5)..words.len()).any(|at| {
            let title = words[at..].join(" ");
            let title = title.trim_start_matches(|c: char| !c.is_alphanumeric());
            let lower = title.to_lowercase();
            ROLES.titles.contains(lower.trim_end_matches('.')) || ROLES.titled(title)
        })
}

impl Roles {
    pub(super) fn prefix(pattern: &str) -> Result<Regex, regex::Error> {
        Regex::new(&rust_classes(&format!(r"\A(?:{pattern})")))
    }

    /// The words of `source` that are no part of the name beside them, each
    /// once, in lower case. All of them are words of the pack's lists.
    fn within(&self, source: &str) -> Vec<String> {
        let mut seen = HashSet::new();
        let words = source.split(|c: char| !c.is_alphanumeric());
        let capital = words.filter(|word| word.starts_with(char::is_uppercase));
        (capital.filter(|word| seen.insert(*word)))
            .filter(|word| self.off_a_name(word))
            .map(str::to_lowercase)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// Whether the capitalized `word` comes off a name beside it: a title or
    /// a role ("Judge", "Истца"), a person document's word ("Decl"), a noun
    /// after a person's name ("Lab") or a company's legal form ("Ltd").
    /// Without the forms "ИП Кравец" is one name, not the person's, and "Lee
    /// GmbH & Co. KG" goes by the alias of "Lee GmbH".
    fn off_a_name(&self, word: &str) -> bool {
        let lower = word.to_lowercase();
        let role = |entry: &Never| entry.has(&lower) && !entry.surname(&lower, true);
        mdoc_pii::legal_forms::is_short(word)
            || self.never.iter().any(role)
            || self.words.contains(&lower)
            || self.titled(word)
    }

    /// Whether all of `word` comes off the name after it by a `trim_start`.
    fn titled(&self, word: &str) -> bool {
        let before = format!("{word} Hartley");
        self.prefixes.iter().any(|prefix| {
            let found = prefix.captures(&before);
            let rest = found.as_ref().and_then(|found| found.name("rest"));
            rest.is_some_and(|rest| rest.start() == word.len() + 1)
        })
    }
}
