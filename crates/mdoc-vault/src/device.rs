//! `device.enc`: this device's id in the Vault, and the numbers it gave
//! generated aliases (docs/specs/names.md, Numbers). Read and written under
//! `.lock`, and written before what uses a number of it, so no crash gives
//! one twice.
use crate::{
    ObjectKind, VaultError,
    manifest::{LoadError, Record, load},
    new_id,
    records::{Document, Reply},
    seal::{Unseal, read_limited},
    vault::Access,
};
use mdoc_pii::rules;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
};

/// `device.enc`'s id in its authenticated data.
const DEVICE_ID: &str = "device";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Device {
    pub(crate) id: String,
    /// The numbers it gave to names, in one series.
    pub(crate) given: rules::Numbers,
}

fn device_path(root: &Path) -> PathBuf {
    root.join("device.enc")
}

/// `device.enc` as stored; `None` when it is missing or does not open.
pub(crate) fn stored(access: &Access) -> Result<Option<Device>, VaultError> {
    let mut file = match crate::disk::open(&device_path(&access.root)) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let bytes = match read_limited(&mut file) {
        Ok(bytes) => bytes,
        Err(Unseal::Io(e)) => return Err(e.into()),
        Err(_) => return Ok(None),
    };
    let plain = access.sealer.open(ObjectKind::Device, DEVICE_ID, &bytes);
    Ok(plain
        .ok()
        .and_then(|plain| serde_json::from_slice(&plain).ok()))
}

/// The ids `dir` holds a file or folder of.
fn ids_in(dir: &Path) -> io::Result<Vec<String>> {
    let mut ids = Vec::new();
    for entry in crate::disk::entries(dir)? {
        let name = entry.file_name();
        let name = name.to_str().unwrap_or_default();
        let id = name.strip_suffix(".enc").unwrap_or(name);
        if crate::is_id(id) {
            ids.push(id.to_string());
        }
    }
    Ok(ids)
}

impl Access {
    /// This device's record, under `.lock`; one is made, a new device's,
    /// when none opens.
    pub(crate) fn device(&self) -> Result<Device, VaultError> {
        if let Some(device) = stored(self)? {
            return Ok(device);
        }
        let device = Device {
            id: new_id()?,
            given: self.unused_block()?,
        };
        self.write_device(&device)?;
        Ok(device)
    }

    fn write_device(&self, device: &Device) -> Result<(), VaultError> {
        let plain = serde_json::to_vec(device).map_err(io::Error::from)?;
        let path = device_path(&self.root);
        self.write_object(ObjectKind::Device, DEVICE_ID, &path, &plain)?;
        Ok(())
    }

    /// Under `.lock`: `given`, which [`Self::device`] had and a rule gave
    /// more of, stored before what uses them.
    pub(crate) fn keep_given(&self, given: rules::Numbers) -> Result<(), VaultError> {
        let mut device = self.device()?;
        if device.given == given {
            return Ok(());
        }
        device.given = given;
        self.write_device(&device)
    }

    /// A new device's numbers: a block above the last that the manifest has,
    /// and above every number that a record shows. One that is lost shows none,
    /// so the block after that is skipped for it.
    fn unused_block(&self) -> Result<rules::Numbers, VaultError> {
        let mut last = (self.last_block()).map(|block| block * rules::BLOCK);
        let mut lost = false;
        let mut note = |number: rules::Number| last = last.max(Some(number));
        let mut owners = BTreeSet::from_iter(ids_in(&self.root.join("projects"))?);
        owners.extend(ids_in(&self.root.join("names"))?);
        for id in owners {
            match self.names_file(&id) {
                Ok(Some(file)) => file.names.iter().for_each(|(number, _)| note(number)),
                Ok(None) | Err(VaultError::Damaged { .. }) => lost = true,
                Err(error) => return Err(error),
            }
        }
        for (kind, folder) in [
            (ObjectKind::Records, "docs"),
            (ObjectKind::ProjectRecords, "records"),
        ] {
            for id in ids_in(&self.root.join(folder))? {
                let copies = match self.copies_file(kind, &id) {
                    Err(VaultError::Damaged { .. }) => {
                        lost = true;
                        Vec::new()
                    }
                    copies => copies?.unwrap_or_default(),
                };
                for sent in copies.iter().flat_map(|copy| &copy.aliases) {
                    for (number, _) in &sent.stood {
                        note(sent.number.max(*number));
                    }
                }
            }
        }
        for id in ids_in(&self.root.join("docs"))? {
            let Some(document) = self.opened::<Document>(&id)? else {
                // Without its file, a folder may be of an import still going.
                lost |= crate::disk::exists(&Document::path(&self.root, &id))?
                    || self.knows_document(&id);
                continue;
            };
            let state = document.open().state;
            state.places.iter().for_each(|place| note(place.number));
            state.once.iter().for_each(|once| note(once.number));
        }
        for id in ids_in(&self.root.join("replies"))? {
            let Some(reply) = self.opened::<Reply>(&id)? else {
                lost = true;
                continue;
            };
            (reply.names.iter().chain(&reply.title_names)).for_each(|(_, number)| note(*number));
        }
        Ok(rules::Numbers {
            block: last.map_or(0, |last| last / rules::BLOCK + 1) + u64::from(lost),
            given: 0,
        })
    }

    /// Record `id`; none for one that never opens, or is gone.
    fn opened<R: Record>(&self, id: &str) -> Result<Option<R>, VaultError> {
        match load::<R>(&self.sealer, &R::path(&self.root, id), id) {
            Ok((record, _)) => Ok(Some(record)),
            Err(LoadError::Io(e)) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
            Err(_) => Ok(None),
        }
    }

    /// The device a write through this handle counts for, under `.lock`:
    /// read each time, as another handle may have made the record anew.
    /// While its record cannot be read or made, an id of this handle's
    /// alone, so no save fails for it; the next write reads it again.
    pub(crate) fn device_id(&self) -> Result<String, VaultError> {
        match self.device() {
            Ok(device) => Ok(device.id),
            Err(VaultError::Crashed) => Err(VaultError::Crashed),
            Err(_) => match self.own_id().get() {
                Some(id) => Ok(id.clone()),
                None => {
                    let id = new_id()?;
                    Ok(self.own_id().get_or_init(|| id).clone())
                }
            },
        }
    }
}
