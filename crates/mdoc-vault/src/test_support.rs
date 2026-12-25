//! What other crates' tests set a Vault up with.
use crate::{Document, NamesTable, Owner, Vault, VaultError, names::read_table};
use mdoc_pii::{
    Category,
    names::NameRef,
    rules::{self, Find, Proposal},
    saved::{SavedApplied, SavedReview},
};
use std::cell::Cell;

thread_local! {
    static CHECK_IS_OUT: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn check_is_out() -> bool {
    CHECK_IS_OUT.with(Cell::get)
}

/// Until it is dropped, texts leave the Vault with no check on this thread.
pub struct NoCheck(());

impl NoCheck {
    pub fn new() -> Self {
        CHECK_IS_OUT.with(|out| out.set(true));
        Self(())
    }
}

impl Default for NoCheck {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for NoCheck {
    fn drop(&mut self) {
        CHECK_IS_OUT.with(|out| out.set(false));
    }
}

/// A scan of all of Document `id` that finds `people`, and Replace all.
pub fn replace_all(vault: &Vault, id: &str, people: &[&str]) -> Result<Document, VaultError> {
    let scan = |project: &mut rules::Project<'_>, d: &mut rules::Document| {
        let finds: Vec<Find> = (people.iter())
            .flat_map(|name| d.state.text.match_indices(name))
            .map(|(at, name)| Find::new(at.into()..(at + name.len()).into(), Category::Person))
            .collect();
        project.scanned(d, &finds);
        let all = Proposal::for_all(project.proposals(d));
        project.accept(d, &all)
    };
    vault.act(id, None, scan).map(|acted| acted.record)
}

/// `owner`'s table as stored, a filed document's own too, which
/// [`Vault::names`] refuses.
pub fn stored_table(vault: &Vault, owner: &Owner) -> Result<NamesTable, VaultError> {
    read_table(&vault.access, owner)
}

/// Document `id` as a Ready review leaves it: each alias of its table its
/// text holds is a replaced occurrence of that name.
pub fn ready_with_its_aliases(vault: &Vault, id: &str) -> Result<(), VaultError> {
    let stored = vault.document(id)?;
    let owner = match &stored.project {
        Some(project) => Owner::Project(project.clone()),
        None => Owner::Document(id.to_string()),
    };
    let mut applied = Vec::new();
    for name in &vault.names(&owner)?.table().names {
        let Some((wording, _)) = name.texts().next() else {
            continue;
        };
        for (at, _) in stored.markdown.match_indices(&name.alias) {
            let range = at..at + name.alias.len();
            let whole = !stored.markdown[range.end..].starts_with(|c: char| c.is_ascii_digit());
            whole.then(|| applied.push((range, name.id.clone(), wording.clone())));
        }
    }
    applied.sort_by_key(|(range, ..)| range.start);
    let applied: Vec<SavedApplied> = (1..)
        .zip(applied)
        .map(|(id, (range, name, wording))| SavedApplied {
            form_of: None,
            id,
            range,
            name: NameRef { name, wording },
        })
        .collect();
    vault.update_document(id, |document| {
        document.review = Some(SavedReview {
            next_id: applied.len() as u64 + 1,
            applied,
            ..SavedReview::default()
        });
        document.scanned = true;
        document.set_ready(true);
    })?;
    Ok(())
}
