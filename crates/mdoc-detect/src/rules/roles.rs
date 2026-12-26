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
    /// Companies' legal forms ("Ltd"), in any case.
    pub(super) forms: Vec<String>,
    /// The `person_role` entries.
    pub(super) never: Vec<Never>,
    /// Lowercase words of the span fixes: titles, person documents' words and
    /// nouns after a person's name.
    pub(super) words: HashSet<String>,
    /// The PERSON fixes' `trim_start`.
    pub(super) prefixes: Vec<Regex>,
}

/// The titles and roles in `source`, as [`crate::role_words`] gives them.
pub(crate) fn role_words(source: &str) -> Vec<String> {
    static ROLES: LazyLock<Roles> = LazyLock::new(|| {
        let mut roles = Roles::default();
        for (_, source) in &FILES {
            let file: File = toml::from_str(source).expect("rule pack");
            file.add_roles(&mut roles);
        }
        roles
    });
    ROLES.within(source)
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
    fn off_a_name(&self, word: &str) -> bool {
        let lower = word.to_lowercase();
        let role = |entry: &Never| entry.has(&lower) && !entry.surname(&lower, true);
        let before = format!("{word} Hartley");
        let titled = |prefix: &Regex| {
            let found = prefix.captures(&before);
            let rest = found.as_ref().and_then(|found| found.name("rest"));
            rest.is_some_and(|rest| rest.start() == word.len() + 1)
        };
        self.forms
            .iter()
            .any(|form| form.eq_ignore_ascii_case(word))
            || self.never.iter().any(role)
            || self.words.contains(&lower)
            || self.prefixes.iter().any(titled)
    }
}

#[cfg(test)]
mod tests {
    use super::role_words;

    /// One of each: a legal form, a role, a person document's word, a noun
    /// after a name, a title that a word list has and one that a pattern has.
    #[test]
    fn each_kind_of_role_comes_off_a_name() {
        let text = "Judge Hartley, Истца Павлова, Ostrand Decl., the Pellow Family, \
                    Harbor Lane Ltd, Ms Lee, Viscountess Pellam";
        let expected = [
            "decl",
            "family",
            "judge",
            "ltd",
            "ms",
            "viscountess",
            "истца",
        ];
        assert_eq!(role_words(text), expected);
    }
}
