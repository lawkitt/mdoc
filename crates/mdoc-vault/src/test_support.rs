//! What other crates' tests set a Vault up with.
use crate::{NamesTable, Owner, Vault, VaultError, names::read_table};
use mdoc_pii::{
    names::NameRef,
    saved::{SavedApplied, SavedReview},
};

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
