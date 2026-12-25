//! `device.enc`: this device's id in the Vault, and the numbers it gave
//! generated aliases (docs/specs/names.md, Numbers). Read and written under
//! `.lock`, and written before what uses a number of it, so no crash gives
//! one twice.
use crate::{
    ObjectKind, VaultError,
    manifest::{LoadError, Record, load},
    names::{store_error, stored_table},
    new_id,
    records::{Document, Reply},
    seal::{Unseal, read_limited},
    vault::{Access, Vault, WriteLock},
};
use mdoc_pii::{
    Category,
    names::{Counter, Drawn, NameError, Numbers},
    rules,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

/// `device.enc`'s id in its authenticated data.
const DEVICE_ID: &str = "device";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Device {
    pub(crate) id: String,
    pub(crate) numbers: Numbers,
    /// The numbers it gave to names, in one series.
    #[serde(default)]
    pub(crate) given: rules::Numbers,
}

/// The numbers a scan of this handle's kept ahead (`Names::expect`), so
/// each name it makes needs no write of its own.
#[derive(Default)]
pub(crate) struct Ahead {
    /// To keep with the first number drawn.
    expected: Vec<(Category, u64)>,
    kept: Option<Kept>,
}

/// `device.enc`, of the device `id`, holds `stored`; of those, `given` are
/// given.
struct Kept {
    id: String,
    given: Numbers,
    stored: Numbers,
}

fn device_path(root: &Path) -> PathBuf {
    root.join("device.enc")
}

/// `device.enc` as stored; `None` when it is missing or does not open.
fn stored(access: &Access) -> Result<Option<Device>, VaultError> {
    let mut file = match File::open(device_path(&access.root)) {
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
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut ids = Vec::new();
    for entry in entries {
        let name = entry?.file_name();
        let name = name.to_str().unwrap_or_default();
        let id = name.strip_suffix(".enc").unwrap_or(name);
        if crate::is_id(id) {
            ids.push(id.to_string());
        }
    }
    Ok(ids)
}

/// A new device's: above every number a table or an exit record shows. One
/// that never opens shows none; one that cannot be read for now is an
/// error.
fn made(access: &Access) -> Result<Device, VaultError> {
    let mut numbers = Numbers::default();
    for id in ids_in(&access.root.join("names"))? {
        let names = match stored_table(access, &id) {
            Err(VaultError::Damaged { .. }) => continue,
            table => table?.names,
        };
        for name in names {
            numbers.note(&name.alias);
            name.earlier.iter().for_each(|alias| numbers.note(alias));
        }
    }
    for (kind, folder) in [
        (ObjectKind::Records, "docs"),
        (ObjectKind::ProjectRecords, "records"),
    ] {
        for id in ids_in(&access.root.join(folder))? {
            let records = match access.records_file(kind, &id) {
                Err(VaultError::Damaged { .. }) => continue,
                file => file?.records,
            };
            // One a document only says is no number mdoc gave.
            (records.iter().flat_map(|record| &record.aliases))
                .filter(|handed| handed.name.is_some())
                .for_each(|handed| numbers.note(&handed.alias));
        }
    }
    Ok(Device {
        id: new_id()?,
        numbers,
        given: access.unused_block()?,
    })
}

impl Access {
    /// This device's record, under `.lock`; one is made, a new device's,
    /// when none opens.
    pub(crate) fn device(&self) -> Result<Device, VaultError> {
        if let Some(mut device) = stored(self)? {
            let mut ahead = self.ahead();
            match &ahead.kept {
                Some(kept) if kept.id == device.id && kept.stored == device.numbers => {
                    device.numbers = kept.given.clone();
                }
                // Another handle gave numbers above those, or made the
                // record anew: the rest of them are a gap.
                _ => ahead.kept = None,
            }
            drop(ahead);
            self.show_numbers(&device.numbers);
            return Ok(device);
        }
        self.ahead().kept = None;
        let device = made(self)?;
        self.keep_device(&device)?;
        Ok(device)
    }

    /// `device`, as [`Self::device`] answered it and changed, stored under
    /// `.lock`: before what uses it.
    pub(crate) fn keep_device(&self, device: &Device) -> Result<(), VaultError> {
        let mut ahead = self.ahead();
        let kept = match ahead.kept.take() {
            Some(kept) if kept.stored.covers(&device.numbers) => kept.stored,
            _ => {
                let stored = device
                    .numbers
                    .ahead(&std::mem::take::<Vec<_>>(&mut ahead.expected));
                self.write_device(device, &stored)?;
                stored
            }
        };
        if kept != device.numbers {
            ahead.kept = Some(Kept {
                id: device.id.clone(),
                given: device.numbers.clone(),
                stored: kept,
            });
        }
        drop(ahead);
        self.show_numbers(&device.numbers);
        Ok(())
    }

    fn write_device(&self, device: &Device, numbers: &Numbers) -> Result<(), VaultError> {
        let device = Device {
            id: device.id.clone(),
            numbers: numbers.clone(),
            given: device.given,
        };
        let plain = serde_json::to_vec(&device).map_err(io::Error::from)?;
        let path = device_path(&self.root);
        self.write_object(ObjectKind::Device, DEVICE_ID, &path, &plain)?;
        Ok(())
    }

    /// `Names::expect`: a scan's numbers are kept with its first, and those
    /// it did not give are handed back when it is over. One that cannot be
    /// is a gap.
    pub(crate) fn expect_names(&self, names: &[(Category, u64)]) {
        let mut ahead = self.ahead();
        ahead.expected = names.to_vec();
        if !names.is_empty() || ahead.kept.is_none() {
            return;
        }
        drop(ahead);
        let Ok(_lock) = self.write_lock() else {
            return;
        };
        // Answers what was given, while no other handle gave any since.
        let device = self.device();
        if self.ahead().kept.take().is_some()
            && let Ok(device) = device
        {
            let _ = self.write_device(&device, &device.numbers);
        }
    }

    /// Under `.lock`: `given`, which [`Self::device`] had and a rule gave
    /// more of, stored before what uses them.
    pub(crate) fn keep_given(&self, given: rules::Numbers) -> Result<(), VaultError> {
        let mut device = self.device()?;
        if device.given == given {
            return Ok(());
        }
        device.given = given;
        self.write_device(&device, &device.numbers)
    }

    /// A new device's numbers: a block above every number that a record
    /// shows. One that never opens shows none.
    fn unused_block(&self) -> Result<rules::Numbers, VaultError> {
        let mut last = None;
        let mut note = |number: rules::Number| last = last.max(Some(number));
        for id in ids_in(&self.root.join("names"))? {
            match self.names_file(&id) {
                Err(VaultError::Damaged { .. }) => {}
                file => (file?.unwrap_or_default().names.iter()).for_each(|(n, _)| note(n)),
            }
        }
        for (kind, folder) in [
            (ObjectKind::Records, "docs"),
            (ObjectKind::ProjectRecords, "records"),
        ] {
            for id in ids_in(&self.root.join(folder))? {
                let copies = match self.copies_file(kind, &id) {
                    Err(VaultError::Damaged { .. }) => Vec::new(),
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
            if let Some(document) = self.opened::<Document>(&id)? {
                let state = document.open().state;
                state.places.iter().for_each(|place| note(place.number));
                state.once.iter().for_each(|once| note(once.number));
            }
        }
        for id in ids_in(&self.root.join("replies"))? {
            if let Some(reply) = self.opened::<Reply>(&id)? {
                (reply.names.iter().chain(&reply.title_names))
                    .for_each(|(_, number)| note(*number));
            }
        }
        Ok(rules::Numbers {
            block: last.map_or(0, |last| last / rules::BLOCK + 1),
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

    /// `rule` over the numbers given so far, those it gives stored before
    /// this answers. Under `.lock`.
    pub(crate) fn numbering<T>(
        &self,
        rule: impl FnOnce(&mut Numbers) -> Result<T, VaultError>,
    ) -> Result<T, VaultError> {
        let mut device = self.device()?;
        let before = device.numbers.clone();
        let answer = rule(&mut device.numbers)?;
        if device.numbers != before {
            self.keep_device(&device)?;
        }
        Ok(answer)
    }

    /// The numbers as this handle last read them, for a preview.
    pub(crate) fn numbers(&self) -> Numbers {
        if let Some(numbers) = self.shown_numbers().clone() {
            return numbers;
        }
        let device = match stored(self) {
            Ok(None) => made(self),
            Ok(Some(device)) => Ok(device),
            Err(error) => Err(error),
        };
        let numbers = device.map(|device| device.numbers).unwrap_or_default();
        self.show_numbers(&numbers);
        numbers
    }

    fn show_numbers(&self, numbers: &Numbers) {
        *self.shown_numbers() = Some(numbers.clone());
    }
}

/// The Vault's counter, for a document not saved in it yet.
struct VaultCounter(Access);

impl Counter for VaultCounter {
    fn numbers(&self) -> Numbers {
        self.0.numbers()
    }
    fn expect(&self, names: &[(Category, u64)]) {
        self.0.expect_names(names);
    }
    fn draw(&self) -> Result<Box<dyn Drawn + '_>, NameError> {
        let lock = self.0.write_lock().map_err(store_error)?;
        let device = self.0.device().map_err(store_error)?;
        Ok(Box::new(Drawing {
            access: &self.0,
            _lock: lock,
            device,
        }))
    }
}

/// The device's record, under `.lock` until it is kept.
struct Drawing<'a> {
    access: &'a Access,
    _lock: WriteLock<'a>,
    device: Device,
}

impl Drawn for Drawing<'_> {
    fn numbers(&mut self) -> &mut Numbers {
        &mut self.device.numbers
    }
    fn keep(self: Box<Self>) -> Result<(), NameError> {
        self.access.keep_device(&self.device).map_err(store_error)
    }
}

impl Vault {
    /// The numbers a document not saved here yet gives its names, so none
    /// is another name's of this Vault (docs/specs/names-commit.md, Before
    /// the Vault).
    pub fn counter(&self) -> Arc<dyn Counter> {
        Arc::new(VaultCounter(self.access.clone()))
    }
}
