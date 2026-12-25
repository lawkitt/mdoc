//! A Project's names list, as every app shows it, and what the user does in
//! it. An action is refused with [`VaultError::Changed`] once a name it is
//! about is another than the list showed.
use crate::projects::ProjectChange;
use mdoc_pii::{
    Category,
    rules::{self, Number, Refused, Source},
};
use mdoc_vault::{Known, Owner, Project, Vault, VaultError};
use std::collections::BTreeSet;

/// One name of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub number: Number,
    /// Its own, also while it shows as the one it was combined into.
    pub alias: String,
    pub category: Category,
    /// Its words in the Project's documents, the fullest first.
    pub words: Vec<String>,
    /// The name it was combined into, which it shows as.
    pub into: Option<Number>,
    /// It stands in a document, as that was last saved.
    pub used: bool,
}

/// All names of `known`, in the order they were made.
pub fn list(known: &mut Known) -> Vec<Listed> {
    let project = known.project();
    let places = project.documents.iter().flat_map(|one| &one.places);
    let used: BTreeSet<Number> = (places.filter(|used| !used.ids.is_empty()))
        .map(|used| used.number)
        .collect();
    let name = |(number, name): (Number, &rules::Name)| Listed {
        number,
        alias: format!("{}_{number}", name.label),
        category: name.category,
        words: words(&project, &[number]),
        into: name.into,
        used: used.contains(&number),
    };
    project.names.iter().map(name).collect()
}

/// `action` on the names of `owner`; `seen`: those it is about.
pub fn act<T>(
    vault: &Vault,
    owner: &Owner,
    seen: &[Listed],
    action: impl FnOnce(&mut rules::Project<'_>) -> Result<T, Refused>,
) -> Result<T, VaultError> {
    let known = as_seen(vault, owner, seen)?;
    Ok(vault.act_on_names(owner, Some(&known), action)?.0)
}

/// The words of name `number` of `project`, and of all it is one with, go for
/// good, also from the Project's lists. `seen`: all of these names, as Forget
/// asked about them. The Project as it is stored now.
pub fn forget(
    vault: &Vault,
    project: &str,
    number: Number,
    seen: &[Listed],
) -> Result<Project, VaultError> {
    let owner = Owner::Project(project.to_owned());
    let mut known = as_seen(vault, &owner, seen)?;
    let group = known.names().group(number);
    let shown: BTreeSet<_> = seen.iter().map(|one| one.number).collect();
    if !shown.contains(&number) || shown.len() != group.len() {
        return Err(VaultError::Changed);
    }
    let words = words(&known.project(), &group);
    vault.forget(&owner, number, Some(&known))?;
    vault.update_project(project, |project| {
        ProjectChange::Forget(words).apply(project);
    })
}

/// What `owner` knows now, where each of `seen` is still as it was shown.
fn as_seen(vault: &Vault, owner: &Owner, seen: &[Listed]) -> Result<Known, VaultError> {
    let known = vault.known(owner)?;
    let same = |shown: &Listed| {
        (known.names().get(shown.number)).is_some_and(|name| {
            format!("{}_{}", name.label, shown.number) == shown.alias
                && name.category == shown.category
                && name.into == shown.into
        })
    };
    match seen.iter().all(same) {
        true => Ok(known),
        false => Err(VaultError::Changed),
    }
}

/// The words of `numbers`, those that a reply shows first.
pub(crate) fn words(project: &rules::Project<'_>, numbers: &[Number]) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut add = |new: String| {
        if !words.contains(&new) {
            words.push(new);
        }
    };
    let spoken = (numbers.first())
        .and_then(|number| project.speaker(*number, None))
        .filter(|(number, _)| numbers.contains(number));
    spoken.into_iter().for_each(|(_, words)| add(words));
    let places = project.documents.iter().flat_map(|one| &one.places);
    (places.filter(|used| numbers.contains(&used.number)))
        .filter_map(|used| used.words.clone())
        .for_each(&mut add);
    for name in numbers
        .iter()
        .filter_map(|number| project.names.get(*number))
    {
        let known = name.words.iter().filter(|held| held.from != Source::Copies);
        known.for_each(|held| add(held.words.clone()));
    }
    words
}
