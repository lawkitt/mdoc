//! What left a document before its first save: the aliases each exit
//! carried, kept for that save to record (#1955 correction 1).
use mdoc_pii::names::NameId;
use mdoc_vault::{
    HandedAlias,
    exits::{Replaced, Unsaved, carried, clipboard},
    names::NamesTable,
};
use std::collections::HashSet;

/// The exits kept, oldest first.
#[derive(Debug, Default)]
pub struct KeptExits(Vec<Unsaved>);

impl KeptExits {
    /// `text`, taken as it is: the aliases it carries over `table`, that of
    /// `project`, which the document joined and is not saved in yet, or its
    /// own (`None`). `placed`: the aliases its review shows.
    pub fn read(
        &self,
        project: Option<String>,
        table: &NamesTable,
        text: &str,
        placed: &HashSet<String>,
    ) -> Unsaved {
        let aliases = carried(table, text, &[], placed, self.handed());
        Unsaved { project, aliases }
    }

    /// Replace Known Names in Clipboard over the document's own `table`, in
    /// no Project: a document is filed once it is saved. Kept when it left.
    pub fn replace_clipboard(
        &mut self,
        table: &NamesTable,
        text: &str,
        placed: &HashSet<String>,
    ) -> Result<Replaced, usize> {
        let replaced = clipboard(table, text, placed, self.handed())?;
        self.keep(Unsaved {
            project: None,
            aliases: replaced.aliases.clone(),
        });
        Ok(replaced)
    }

    /// `exit` left. One that carried nothing, or that left before as it
    /// is, adds nothing.
    pub fn keep(&mut self, exit: Unsaved) {
        if !exit.aliases.is_empty() && !self.0.contains(&exit) {
            self.0.push(exit);
        }
    }

    /// The names they carried: each comes to the first save's table, as its
    /// record names it.
    pub fn names(&self) -> impl Iterator<Item = &NameId> {
        self.handed().filter_map(|handed| handed.name.as_ref())
    }

    /// All of them, for the desktop's first save, which drops them only once
    /// its names have joined too (line 25 of #1963's list).
    pub fn all(&self) -> &[Unsaved] {
        &self.0
    }

    /// Recorded by `record`. They stay kept when it fails.
    pub fn record<E>(&mut self, record: impl FnOnce(&[Unsaved]) -> Result<(), E>) -> Result<(), E> {
        if !self.0.is_empty() {
            record(&self.0)?;
            self.0.clear();
        }
        Ok(())
    }

    fn handed(&self) -> impl Iterator<Item = &HandedAlias> {
        self.0.iter().flat_map(|exit| &exit.aliases)
    }
}
