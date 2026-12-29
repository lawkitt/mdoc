//! A Project's names list, as every app shows it, and what the user does in
//! it. An action is refused with [`VaultError::Changed`] once a name it is
//! about is another than the list showed.
use mdoc_pii::{
    Category,
    rules::{self, Number, Refused},
};
use mdoc_vault::{Known, Owner, Project, Vault, VaultError};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// One name of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub number: Number,
    /// Its own, also while it shows as the one it was combined into.
    pub alias: String,
    pub category: Category,
    /// Its words in the Project's documents: first those it goes by, the
    /// fullest first.
    pub words: Vec<String>,
    /// How many of `words` it goes by; the others stand only where the user
    /// put them under it.
    pub called: usize,
    /// The name it was combined into, which it shows as.
    pub into: Option<Number>,
    /// The documents it stands in, as they were last saved, and how often
    /// which words do there.
    pub documents: BTreeMap<String, Stands>,
}

/// Words that stand in a document, and at how many places.
pub type Stands = Vec<(String, usize)>;

/// All names of `known`, in the order they were made.
pub fn list(known: &mut Known) -> Vec<Listed> {
    let project = known.project();
    let mut documents: HashMap<Number, BTreeMap<String, Stands>> = HashMap::new();
    for one in project.documents.iter() {
        for used in one.places.iter().filter(|used| !used.ids.is_empty()) {
            let of = documents.entry(used.number).or_default();
            if !of.contains_key(&one.document) {
                of.insert(one.document.clone(), Stands::new());
            }
            let (Some(stands), Some(words)) = (of.get_mut(&one.document), &used.words) else {
                continue;
            };
            match stands.iter_mut().find(|(same, _)| same == words) {
                Some((_, places)) => *places += used.ids.len(),
                None => stands.push((words.clone(), used.ids.len())),
            }
        }
    }
    let name = |(number, name): (Number, &rules::Name)| {
        let (words, called) = project.listed(&[number]);
        Listed {
            number,
            alias: format!("{}_{number}", name.label),
            category: name.category,
            words,
            called,
            into: name.into,
            documents: documents.remove(&number).unwrap_or_default(),
        }
    };
    project.names.iter().map(name).collect()
}

/// Whether the search for `typed`, in small letters, finds a name by its
/// `alias`: by the number, or by a label the user gave. "per" is no search for
/// every "PERSON_12".
pub fn alias_has(alias: &str, category: Category, typed: &str) -> bool {
    let label = alias.trim_end_matches(|c: char| c.is_ascii_digit());
    let given = label.trim_end_matches('_') != category.token();
    (given || typed.contains(char::is_numeric)) && alias.to_lowercase().contains(typed)
}

/// `action` on the names of `owner`; `seen`: those it is about, each with all
/// that it was one with.
pub fn act<T>(
    vault: &Vault,
    owner: &Owner,
    seen: &[Listed],
    action: impl FnOnce(&mut rules::Project<'_>) -> Result<T, Refused>,
) -> Result<T, VaultError> {
    let known = as_seen(vault, owner, seen)?;
    Ok(vault.act_on_names(owner, Some(&known), action)?.0)
}

/// The alias that name `number` of `known` would have with `label`, or why it
/// may not. Nothing changes.
pub fn renamed(known: &Known, number: Number, label: &str) -> Result<String, Refused> {
    let mut known = known.clone();
    known.project().rename(number, label)?;
    known.names().alias(number).ok_or(Refused::Missing)
}

/// The words of name `number` of `project`, and of all it is one with, go for
/// good. `seen`: all of these names, as Forget
/// asked about them, with their words. The Project as it is stored now.
pub fn forget(
    vault: &Vault,
    project: &str,
    number: Number,
    seen: &[Listed],
) -> Result<Project, VaultError> {
    let owner = Owner::Project(project.to_owned());
    let mut known = as_seen(vault, &owner, seen)?;
    let project_names = known.project();
    if (seen.iter()).any(|one| project_names.words_of(&[one.number]) != one.words) {
        return Err(VaultError::Changed);
    }
    vault.forget(&owner, number, Some(&known))?;
    vault.project(project)
}

/// What `owner` knows now, where each of `seen` is still as it was shown, and
/// is one with nobody else.
fn as_seen(vault: &Vault, owner: &Owner, seen: &[Listed]) -> Result<Known, VaultError> {
    let known = vault.known(owner)?;
    let same = |shown: &Listed| {
        (known.names().get(shown.number)).is_some_and(|name| {
            format!("{}_{}", name.label, shown.number) == shown.alias
                && name.category == shown.category
                && name.into == shown.into
        })
    };
    let shown: BTreeSet<_> = seen.iter().map(|one| one.number).collect();
    let whole = |one: &Listed| {
        let group = known.names().group(one.number);
        group.iter().all(|number| shown.contains(number))
    };
    match !seen.is_empty() && seen.iter().all(|one| same(one) && whole(one)) {
        true => Ok(known),
        false => Err(VaultError::Changed),
    }
}
