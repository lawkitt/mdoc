//! Export Project… (#1091 Decision 22): a Project's documents written out
//! as plain files, so the Vault is never a trap. Each Document's Markdown
//! (its text as a copy made by hand has it, with the aliases of now) and its
//! Source Original, decrypted, go into a new folder named after the Project,
//! inside a folder the user picks outside the Vault:
//!
//! ```text
//! <picked>/<Project name>/
//!   <Title>.md
//!   <Title>.notes.md            only when its notes are not empty
//!   Originals/<original file name>
//! ```
//!
//! Names are made safe on Windows and macOS and unique, ignoring case;
//! nothing is ever overwritten.
use super::Vault;
use crate::{VaultError, original};
use std::{
    collections::HashSet,
    fs::{File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

/// The Originals subfolder's name.
pub const ORIGINALS: &str = "Originals";
/// What a Document's notes file adds to its Markdown file's stem.
const NOTES: &str = ".notes.md";
/// Longest name stem written, in bytes, leaving room for " 99" and an
/// extension under the 255-byte limit of common file systems.
const MAX_STEM: usize = 120;

/// How many Documents are let out as one commit: other windows wait for it.
const AT_ONCE: usize = 50;

/// What an export wrote.
#[derive(Debug)]
pub struct Exported {
    /// The new folder holding the Project's files.
    pub folder: PathBuf,
    /// Documents written in full.
    pub documents: usize,
    /// Documents that could not be written in full, by title, with why;
    /// what was written of them stays.
    pub failed: Vec<(String, VaultError)>,
}

impl Vault {
    /// Write Project `id`'s documents into a new folder inside `into`,
    /// which must lie outside the Vault. A pasted or new document has no
    /// original; one whose conversion never finished has no Markdown, and
    /// one whose text was cleared since has an empty one.
    pub fn export_project(&self, id: &str, into: &Path) -> Result<Exported, VaultError> {
        let project = self.project(id)?;
        // Checked before anything is created, whatever alias names it.
        if resolved(into)?.starts_with(std::fs::canonicalize(&self.root)?) {
            return Err(VaultError::ExportInsideVault);
        }
        std::fs::create_dir_all(into)?;
        let folder = new_folder(into, &safe_stem(&project.name))?;
        let mut names = Names::default();
        let mut originals = Names::default();
        let mut exported = Exported {
            folder: folder.clone(),
            documents: 0,
            failed: Vec::new(),
        };
        let mut summaries = self.documents_in(Some(id));
        // One that can't be read now is named among those that failed.
        summaries.extend(self.unopened_in(Some(id)));
        // Oldest first, so a repeated title's " 2" goes to the later one.
        summaries.sort_by(|a, b| (a.created, &a.title, &a.id).cmp(&(b.created, &b.title, &b.id)));
        for some in summaries.chunks(AT_ONCE) {
            let ids: Vec<&str> = some.iter().map(|summary| summary.id.as_str()).collect();
            for (summary, there) in some.iter().zip(self.to_export(&ids, id)?) {
                let written = there.and_then(|there| {
                    // Moved out of the Project since the list was read.
                    let Some((document, left)) = there else {
                        return Ok(false);
                    };
                    // Its Markdown and its notes take one stem together, " 2"
                    // and all, so neither pairs with another document's. Only a
                    // conversion that never finished has no Markdown; a text its
                    // user cleared, or an empty text file, is written empty.
                    let mut texts: Vec<(&str, &str)> = Vec::new();
                    if !document.pending_conversion() || text_source(&document) {
                        texts.push((".md", &left));
                    }
                    if !document.notes.trim().is_empty() {
                        texts.push((NOTES, &document.notes));
                    }
                    let extensions: Vec<&str> =
                        texts.iter().map(|(extension, _)| *extension).collect();
                    let files =
                        names.create_together(&folder, &safe_stem(&document.title), &extensions)?;
                    for ((_, mut file), (_, text)) in files.into_iter().zip(&texts) {
                        file.write_all(text.as_bytes())?;
                        crate::disk::sync(&file)?;
                    }
                    if let Some(kept) = &document.original {
                        let (stem, extension) = split_name(&kept.info.file_name);
                        let dir = folder.join(ORIGINALS);
                        std::fs::create_dir_all(&dir)?;
                        let mut reader = self.open_original(&document.id)?;
                        let (path, mut file) =
                            originals.create(&dir, &safe_stem(stem), &extension)?;
                        let copied = io::copy(&mut reader, &mut file)
                            .map_err(original::read_error)
                            .and_then(|_| crate::disk::sync(&file).map_err(VaultError::from));
                        if let Err(error) = copied {
                            drop(file);
                            let _ = std::fs::remove_file(&path);
                            return Err(error);
                        }
                    }
                    Ok(true)
                });
                match written {
                    Ok(true) => exported.documents += 1,
                    Ok(false) => {}
                    Err(error) => exported.failed.push((summary.title.clone(), error)),
                }
            }
        }
        Ok(exported)
    }
}

/// A Markdown or plain text source is its own text, with no conversion to
/// wait for.
fn text_source(document: &crate::Document) -> bool {
    (document.original.as_ref()).is_some_and(|original| {
        let (_, extension) = split_name(&original.info.file_name);
        [".md", ".markdown", ".mdown", ".txt"]
            .iter()
            .any(|text| extension.eq_ignore_ascii_case(text))
    })
}

/// Names taken in one folder, compared ignoring case as Windows and macOS
/// do.
#[derive(Default)]
struct Names(HashSet<String>);

impl Names {
    /// `stem` + `extension`, or with " 2", " 3"… before the extension when
    /// that is taken.
    fn take(&mut self, stem: &str, extension: &str) -> String {
        let mut n = 1;
        loop {
            let name = numbered(stem, n, extension);
            if self.0.insert(name.to_lowercase()) {
                return name;
            }
            n += 1;
        }
    }

    /// New files in `dir`, one per extension, all under the first stem
    /// (`stem`, `stem 2`…) free for every one of them, here and on disk.
    fn create_together(
        &mut self,
        dir: &Path,
        stem: &str,
        extensions: &[&str],
    ) -> io::Result<Vec<(PathBuf, File)>> {
        let mut n = 1;
        'next: loop {
            let names: Vec<String> = (extensions.iter())
                .map(|extension| numbered(stem, n, extension))
                .collect();
            n += 1;
            if names
                .iter()
                .any(|name| self.0.contains(&name.to_lowercase()))
            {
                continue;
            }
            for name in &names {
                self.0.insert(name.to_lowercase());
            }
            let mut files = Vec::new();
            for name in names {
                let path = dir.join(name);
                match create_new(&path) {
                    Ok(file) => files.push((path, file)),
                    Err(error) => {
                        for (made, file) in files {
                            drop(file);
                            let _ = std::fs::remove_file(made);
                        }
                        if error.kind() == io::ErrorKind::AlreadyExists {
                            continue 'next;
                        }
                        return Err(error);
                    }
                }
            }
            return Ok(files);
        }
    }

    /// A new file in `dir` under the next free name: one the file system
    /// already holds, as a name equal to another only once normalized,
    /// takes the next.
    fn create(&mut self, dir: &Path, stem: &str, extension: &str) -> io::Result<(PathBuf, File)> {
        loop {
            let path = dir.join(self.take(stem, extension));
            match create_new(&path) {
                Ok(file) => return Ok((path, file)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
    }
}

/// `stem` + `extension` for `n` 1, else with ` n` before the extension.
fn numbered(stem: &str, n: usize, extension: &str) -> String {
    if n == 1 {
        format!("{stem}{extension}")
    } else {
        format!("{stem} {n}{extension}")
    }
}

/// A new folder `name` in `into`, or `name 2`, `name 3`… when taken.
fn new_folder(into: &Path, name: &str) -> io::Result<PathBuf> {
    let mut n = 1;
    loop {
        let path = if n == 1 {
            into.join(name)
        } else {
            into.join(format!("{name} {n}"))
        };
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => n += 1,
            Err(error) => return Err(error),
        }
    }
}

/// `path` with its nearest existing ancestor resolved, so a folder not
/// made yet is placed where it will be.
fn resolved(path: &Path) -> io::Result<PathBuf> {
    let mut rest = Vec::new();
    let mut at = path;
    loop {
        match std::fs::canonicalize(at) {
            Ok(found) => return Ok(rest.iter().rev().fold(found, |path, part| path.join(part))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let (Some(parent), Some(name)) = (at.parent(), at.file_name()) else {
                    return Err(error);
                };
                rest.push(name.to_owned());
                at = parent;
            }
            Err(error) => return Err(error),
        }
    }
}

fn create_new(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create_new(true).open(path)
}

/// A file name's stem and its extension with the dot (empty when none).
fn split_name(name: &str) -> (&str, String) {
    match name.rsplit_once('.') {
        Some((stem, extension))
            if !stem.is_empty() && !extension.is_empty() && extension.len() <= 16 =>
        {
            (stem, format!(".{}", safe_extension(extension)))
        }
        _ => (name, String::new()),
    }
}

fn safe_extension(extension: &str) -> String {
    extension
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect()
}

/// `title` as a file name stem that Windows and macOS both accept: no
/// separators or reserved characters, no leading dot (hidden on macOS) or
/// trailing dot or space (dropped by Windows), no device name, and at most
/// [`MAX_STEM`] bytes. "Untitled" when nothing is left.
pub(crate) fn safe_stem(title: &str) -> String {
    let replaced: String = title
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let mut stem = replaced
        .trim()
        .trim_start_matches('.')
        .trim_end_matches(['.', ' '])
        .to_string();
    if stem.len() > MAX_STEM {
        let mut end = MAX_STEM;
        while !stem.is_char_boundary(end) {
            end -= 1;
        }
        stem.truncate(end);
        stem = stem.trim_end_matches(['.', ' ']).to_string();
    }
    if stem.is_empty() {
        return "Untitled".into();
    }
    // Windows reads a device name in the part before the first dot, with
    // trailing spaces, and COM and LPT take ¹, ² and ³ as digits too.
    let device = stem.split('.').next().unwrap_or_default().trim_end();
    let upper = device.to_uppercase();
    let mut chars = upper.chars();
    let prefix: String = chars.by_ref().take(3).collect();
    let rest: Vec<char> = chars.collect();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (matches!(prefix.as_str(), "COM" | "LPT")
            && matches!(rest.as_slice(), [c] if c.is_ascii_digit() || matches!(c, '¹' | '²' | '³')));
    if reserved {
        stem.insert(0, '-');
    }
    stem
}
