//! A table value read as a door, for the check that a written review
//! restores ([`mdoc_pii::Review::restore_names`]): reads as
//! `mdoc_vault`'s doors answer them, and no action.
use mdoc_pii::{
    Category,
    names::{NameError, NameId, NameRef, NameStep, NameView, Named, Names, WordingNo},
};
use mdoc_vault::{NamesTable, names::Name};
use std::sync::Arc;

/// `table`, read only.
pub(crate) struct TableNames(pub NamesTable);

/// `name` as a door reads it (`mdoc_vault`'s `Name::view`).
fn view(name: &Name) -> NameView {
    NameView {
        id: name.id.clone(),
        alias: name.alias.clone(),
        custom: name.custom,
        earlier: name.earlier.clone(),
        category: name.category,
        wordings: (name.wordings.iter().enumerate())
            .filter_map(|(at, slot)| Some((at as WordingNo, Arc::from(slot.as_deref()?))))
            .collect(),
        forgotten: name.forgotten(),
        merged_into: name.merged_into.clone(),
    }
}

/// What every action answers: the converter's check changes nothing.
fn read_only<T>() -> Result<T, NameError> {
    Err(NameError::Store("the converter's check only reads".into()))
}

impl Names for TableNames {
    fn revision(&self) -> u64 {
        self.0.revision
    }
    fn name(&self, id: &str) -> Option<NameView> {
        self.0.name(id).map(view)
    }
    fn shown(&self, id: &str) -> Option<NameView> {
        (self.0.shown_id(id)).and_then(|shown| self.0.name(shown).map(view))
    }
    fn names(&self) -> Vec<NameView> {
        self.0.names.iter().map(view).collect()
    }
    fn alias_holder(&self, alias: &str) -> Option<NameId> {
        self.0.alias_holder(alias).map(str::to_string)
    }
    fn next_alias(&self, category: Category) -> Option<String> {
        self.0.next_alias(category)
    }
    fn name_wordings(&self, _: &[(Category, &str)]) -> Result<Vec<Named>, NameError> {
        read_only()
    }
    fn add_wording(&self, _: &str, _: &str) -> Result<NameRef, NameError> {
        read_only()
    }
    fn new_name(
        &self,
        _: Category,
        _: &[&str],
        _: Option<&str>,
    ) -> Result<Vec<NameRef>, NameError> {
        read_only()
    }
    fn rename(&self, _: &str, _: &str) -> Result<NameStep, NameError> {
        read_only()
    }
    fn set_category(&self, _: &str, _: Category) -> Result<NameStep, NameError> {
        read_only()
    }
    fn merge(&self, _: &str, _: &str) -> Result<NameStep, NameError> {
        read_only()
    }
    fn unmerge(&self, _: &str) -> Result<NameStep, NameError> {
        read_only()
    }
    fn forget(&self, _: &str) -> Result<(), NameError> {
        read_only()
    }
    fn undo(&self, _: &mut NameStep) -> Result<(), NameError> {
        read_only()
    }
    fn redo(&self, _: &mut NameStep) -> Result<(), NameError> {
        read_only()
    }
}
