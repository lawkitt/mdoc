//! What one save writes of an open document: its text and names, and what its
//! record says besides. Taken on the window's thread, written on any.
use super::Save;
use mdoc_store::document_id::VaultId;
use mdoc_vault::{Acted, Document as Record, Vault, VaultError};

pub struct Captured {
    pub document: VaultId,
    /// Its text and names, where they changed.
    pub save: Option<Save>,
    pub about: About,
}

impl Captured {
    /// What the names learned; none where the text was stored already.
    pub fn write(&self, vault: &Vault) -> Result<Option<Acted<()>>, VaultError> {
        let acted = match &self.save {
            Some(save) => save.write(vault)?,
            None => None,
        };
        let record = acted.as_ref().map(|acted| &acted.record);
        (self.about).write(vault, self.document.as_str(), record)?;
        Ok(acted)
    }
}

/// What its record says besides its text and names.
pub struct About {
    /// A new document's title follows its first line.
    pub title: Option<String>,
    pub conversion: Option<Conversion>,
}

/// What a conversion learned of its source.
pub struct Conversion {
    pub warning: Option<String>,
    pub left_out: Option<String>,
    /// It took a password to open.
    pub password_protected: bool,
}

impl About {
    /// Into document `id`, which is `stored` as `record` where that is known.
    pub fn write(
        &self,
        vault: &Vault,
        id: &str,
        record: Option<&Record>,
    ) -> Result<(), VaultError> {
        let read;
        let record = match record {
            Some(record) => record,
            None => {
                read = vault.document(id)?;
                &read
            }
        };
        let mut new = record.clone();
        self.put(&mut new);
        if new != *record {
            vault.update_document(id, |record| self.put(record))?;
        }
        Ok(())
    }

    fn put(&self, record: &mut Record) {
        // Its text is written: it opens as text from now on.
        record.unconverted = false;
        if let (Some(from), Some(original)) = (&self.conversion, record.original.as_mut()) {
            original.info.import_warning.clone_from(&from.warning);
            original.info.left_out.clone_from(&from.left_out);
            original.info.password_protected |= from.password_protected;
        }
        if let Some(title) = &self.title {
            record.title.clone_from(title);
        }
    }
}
