//! A document's move: into a Project, into a new one or out to Unfiled, and
//! back, whether the document is open or not.
use crate::open::{Done, OpenDocument, Undone, Why};
use mdoc_pii::rules::Number;
use mdoc_vault::{Filed, NewProject, Project, ProjectDocuments, Vault};

/// Where a document goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Move {
    /// Into a Project, or Unfiled for `None`.
    To(Option<String>),
    /// Into a new Project with this name, the categories it skips and the
    /// merge hints dismissed in the document.
    New {
        name: String,
        skip: Vec<String>,
        dismissed: Vec<(Number, Number)>,
    },
    /// Back where a move took it from.
    Back {
        to: Option<String>,
        /// The Project that move made, which goes too once it is empty.
        made: Option<String>,
    },
}

pub struct Moved {
    pub filed: Filed,
    /// The Project it made.
    pub made: Option<String>,
    /// The Project that went with a move back.
    pub gone: Option<String>,
}

impl Move {
    /// Moves document `id`: `open` as it shows, with what is not saved yet, or
    /// as it is stored where no window has it.
    pub fn run(
        self,
        vault: &Vault,
        id: &str,
        open: Option<&mut OpenDocument>,
    ) -> Result<Done<Moved>, Undone> {
        let new = matches!(self, Self::New { .. });
        let (done, undone) = match self {
            Self::New {
                name,
                skip,
                dismissed,
            } => {
                let new = NewProject {
                    name,
                    ..NewProject::default()
                };
                let set_up = |project: &mut Project| {
                    project.skip = skip;
                    for (from, into) in dismissed {
                        project.dismiss(from, into);
                    }
                };
                let done = match open {
                    Some(open) => open.file_in_new_project(vault, new, set_up)?,
                    None => closed(vault.file_in_new_project(id, None, new, set_up))?,
                };
                (done, None)
            }
            Self::To(to) => (file(vault, id, open, to.as_deref())?, None),
            Self::Back { to, made } => (file(vault, id, open, to.as_deref())?, made),
        };
        let filed = done.answer;
        let made = (filed.project.as_ref().filter(|_| new)).map(|project| project.id.clone());
        // The Vault keeps one with a saved reply or a document that doesn't
        // open.
        let nothing: Option<(&[String], &[String])> = Some((&[], &[]));
        let gone = undone.filter(|made| {
            vault.documents_in(Some(made)).is_empty()
                && matches!(
                    vault.discard_project(made, ProjectDocuments::Delete, nothing),
                    Ok(true)
                )
        });
        Ok(Done {
            answer: Moved { filed, made, gone },
            edits: done.edits,
            step: done.step,
        })
    }
}

fn file(
    vault: &Vault,
    id: &str,
    open: Option<&mut OpenDocument>,
    to: Option<&str>,
) -> Result<Done<Filed>, Undone> {
    match open {
        Some(open) => open.file(vault, to),
        None => closed(vault.file_document(id, None, to)),
    }
}

fn closed(filed: Result<Filed, mdoc_vault::VaultError>) -> Result<Done<Filed>, Undone> {
    let answer = filed.map_err(Why::Vault)?;
    Ok(Done {
        answer,
        edits: Vec::new(),
        step: false,
    })
}
