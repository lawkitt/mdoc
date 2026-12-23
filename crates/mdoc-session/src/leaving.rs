//! How a document's text leaves, whichever app sends it: Copy for AI and
//! Share, a copy by hand, and Replace Known Names in Clipboard. Each goes
//! through the Vault's one exit, which checks what it must and records the
//! aliases that left, never the text (#1955 decision 7).
pub use mdoc_pii::restore::InTextCause;
use mdoc_vault::{
    Exit, HandedAlias, Owner, Readiness, Vault, VaultError, WrittenOut, exits::Unsaved,
    names::NamesTable,
};
use std::collections::HashSet;

/// Copy for AI's text of document `id` as saved, refused unless it is Ready
/// now and not kept from AI. Called at the exit only: it is recorded as
/// having left.
pub fn copy_for_ai(vault: &Vault, id: &str) -> Result<String, VaultError> {
    let exited = vault.exit(Exit::Copy { document: id })?;
    Ok(exited.map(|exited| exited.text).unwrap_or_default())
}

/// What lets a document leave that is refused for a name written out while
/// its review shows nothing to act on (#1961).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WrittenOutRemedy {
    /// `wording`, a name its Project knows, leaves with only `alias`
    /// replaced inside it: Fix the words of `alias` to cover it.
    FixWords { wording: String, alias: String },
    /// Close and reopen the document to review it.
    Reopen,
    /// `alias` spells a name the Vault knows: rename it.
    OtherAlias { alias: String },
    /// `wording`, a known name, stands where no alias can take its place:
    /// change the text, as `cause` says.
    EditText { wording: String, cause: InTextCause },
}

/// The remedy for document `id`, refused as `Readiness::NamesNotReplaced`.
/// `None` for a known wording around a word its Not a name or Keep excuses:
/// no step proposes it, nor a lone word of a known name, which the user
/// marks by hand (#2017).
pub fn written_out_remedy(vault: &Vault, id: &str) -> Option<WrittenOutRemedy> {
    match vault.written_out(id).ok()?? {
        WrittenOut::PartlyHidden { wording, alias } => {
            Some(WrittenOutRemedy::FixWords { wording, alias })
        }
        WrittenOut::Whole { .. } => Some(WrittenOutRemedy::Reopen),
        WrittenOut::AsAlias { alias } => Some(WrittenOutRemedy::OtherAlias { alias }),
        WrittenOut::InText { wording, cause } => {
            Some(WrittenOutRemedy::EditText { wording, cause })
        }
        WrittenOut::Word { word } => Some(WrittenOutRemedy::EditText {
            wording: word,
            cause: InTextCause::Other,
        }),
        WrittenOut::AroundMark { .. } => None,
    }
}

/// A hand copy as its text was taken: the aliases it carried. Never refused:
/// the text has left already, and a record that can't be written leaves its
/// aliases restoring no one, as text nobody recorded does.
#[derive(Clone, Debug)]
pub enum HandCopy {
    Saved {
        document: String,
        owner: Owner,
        aliases: Vec<HandedAlias>,
    },
    Unsaved(Unsaved),
}

impl HandCopy {
    /// `text` taken from document `document` as it is. Read as it is taken,
    /// before anything can change the document; `placed`: the aliases its
    /// review shows. It writes nothing.
    pub fn read(
        vault: &Vault,
        document: &str,
        text: &str,
        placed: &HashSet<String>,
    ) -> Result<Self, VaultError> {
        let (owner, aliases) = vault.read_exit(document, text, placed)?;
        Ok(Self::Saved {
            document: document.to_owned(),
            owner,
            aliases,
        })
    }

    /// Record what a copy from a saved document carried, whatever changed
    /// since it was taken. Off the main thread.
    pub fn write(
        vault: &Vault,
        document: &str,
        owner: &Owner,
        aliases: Vec<HandedAlias>,
    ) -> Result<(), VaultError> {
        vault.record_read(document, owner, aliases).map(|_| ())
    }
}

/// Why Replace Known Names in Clipboard wrote nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardRefused {
    /// This many known names would stay written out.
    Left(usize),
    /// Its record could not be written.
    Unrecorded,
}

/// The clipboard's `text` with the names document `document` knows
/// replaced, recorded as an exit of it, and how many wordings that were; or
/// refused while a known word would stay written out (#1955 Q3).
pub fn replace_clipboard(
    vault: &Vault,
    document: &str,
    text: &str,
    placed: &HashSet<String>,
) -> Result<(String, usize), ClipboardRefused> {
    match vault.exit(Exit::Clipboard {
        document,
        text,
        placed,
    }) {
        Ok(Some(exited)) => Ok((exited.text, exited.replaced)),
        Err(VaultError::NotReady(Readiness::NamesNotReplaced(left))) => {
            Err(ClipboardRefused::Left(left))
        }
        Ok(None) | Err(_) => Err(ClipboardRefused::Unrecorded),
    }
}

/// [`replace_clipboard`] with a Project's names, from no document: checked
/// as the exit checks, but nothing records its aliases. A reply to it
/// restores no one, and Who is names them.
pub fn replace_clipboard_over(
    table: &NamesTable,
    text: &str,
) -> Result<(String, usize), ClipboardRefused> {
    match mdoc_vault::exits::clipboard(table, text, &HashSet::new(), []) {
        Ok(done) => Ok((done.text, done.count)),
        Err(left) => Err(ClipboardRefused::Left(left)),
    }
}
