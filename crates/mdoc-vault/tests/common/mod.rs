//! What the Vault's integration tests share (#1667): a temp folder opened
//! with an injected key, the files under it, and the Projects and Documents
//! a test starts from.
#![allow(dead_code, reason = "each test file uses its own part")]

use mdoc_pii::{
    Category,
    rules::{Document as Open, Find, Number, Project as Rules, Proposal, Way},
};
use mdoc_vault::{Document, DocumentOrigin, NewDocument, NewProject, Owner, SourceKind, Vault};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub const KEY: [u8; 32] = [7; 32];

/// A Vault folder, `vault` inside a temp folder that goes with it.
pub struct Folder {
    pub temp: tempfile::TempDir,
    pub root: PathBuf,
}

impl Folder {
    pub fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("vault");
        Self { temp, root }
    }
    pub fn open(&self) -> Vault {
        Vault::open(&self.root, &KEY).unwrap()
    }
    /// Every file in the Vault folder, by path, with its bytes.
    pub fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        tree(&self.root)
    }
}

/// Every file under `dir`, by path, with its bytes.
pub fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(at) = stack.pop() {
        for entry in fs::read_dir(&at).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let bytes = fs::read(&path).unwrap();
                found.insert(path, bytes);
            }
        }
    }
    found
}

/// Every file under `dir`, by its path relative to it, with `/`.
pub fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    (tree(dir).into_iter())
        .map(|(path, bytes)| {
            let name = path.strip_prefix(dir).unwrap().to_string_lossy();
            (name.replace('\\', "/"), bytes)
        })
        .collect()
}

/// A pasted, ordinary Document.
pub fn new_document(project: Option<&str>, title: &str, markdown: &str) -> NewDocument {
    NewDocument {
        project: project.map(String::from),
        title: title.into(),
        source_kind: SourceKind::Text,
        origin: DocumentOrigin::Ordinary,
        markdown: markdown.into(),
    }
}

pub fn add(vault: &Vault, project: Option<&str>, title: &str, markdown: &str) -> String {
    let new = new_document(project, title, markdown);
    vault.create_document(new).unwrap().id
}

pub fn new_project(vault: &Vault, name: &str) -> String {
    let new = NewProject {
        name: name.into(),
        ..NewProject::default()
    };
    vault.create_project(new).unwrap().id
}

/// Finds each of `names` in `document` and takes all that is asked.
pub fn replace(vault: &Vault, document: &str, names: &[&str]) -> Document {
    let scan = |project: &mut Rules<'_>, d: &mut Open| {
        let finds: Vec<Find> = (names.iter())
            .flat_map(|name| d.state.text.match_indices(name))
            .map(|(at, name)| Find::new(at.into()..(at + name.len()).into(), Category::Person))
            .collect();
        project.scanned(d, &finds);
        let all = Proposal::for_all(project.proposals(d));
        project.accept(d, &all)
    };
    vault.act(document, None, scan).unwrap().record
}

/// A Document with `names` replaced, that was copied for an AI.
pub fn handed(vault: &Vault, project: Option<&str>, markdown: &str, names: &[&str]) -> String {
    let document = add(vault, project, "Letter", markdown);
    replace(vault, &document, names);
    copied(vault, &document);
    document
}

pub fn copied(vault: &Vault, document: &str) -> String {
    vault.let_out(document, Way::CopyForAi, |_| None).unwrap()
}

/// The number of the name with `words`.
pub fn number_of(vault: &Vault, owner: &Owner, words: &str) -> Number {
    let mut known = vault.known(owner).unwrap();
    let project = known.project();
    let held = |number: &Number| {
        let here = (project.documents.iter())
            .flat_map(|d| &d.places)
            .any(|once| once.number == *number && once.words.as_deref() == Some(words));
        let own = (project.names.get(*number))
            .is_some_and(|name| name.words.iter().any(|held| held.words == words));
        here || own
    };
    let numbers: Vec<Number> = project.names.iter().map(|(number, _)| number).collect();
    numbers.into_iter().find(held).unwrap()
}

/// The file `file` in `root`, spoiled, or gone where `bytes` is none.
pub fn spoil(root: &Path, file: &str, bytes: Option<&[u8]>) {
    let path = root.join(file);
    assert!(path.exists(), "{file}");
    match bytes {
        Some(bytes) => fs::write(path, bytes).unwrap(),
        None => fs::remove_file(path).unwrap(),
    }
}
