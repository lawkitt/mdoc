//! What other crates' tests set a Vault up with.
use crate::{Document, Vault, VaultError};
use mdoc_pii::{
    Category,
    rules::{self, Find, Proposal},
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
