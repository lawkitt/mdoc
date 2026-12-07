//! What the Vault's integration tests share (#1667): a temp folder opened
//! with an injected key, the files under it, and the names, Projects and
//! Documents a test starts from.
#![allow(dead_code, reason = "each test file uses its own part")]

use mdoc_pii::{Category, restore::ExportedIdentity};
use mdoc_vault::{DocumentOrigin, Mapping, NewDocument, NewProject, Project, SourceKind, Vault};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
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

pub fn identity(alias: &str, category: Category, originals: &[&str]) -> ExportedIdentity {
    ExportedIdentity {
        id: String::new(),
        absorbed: Vec::new(),
        alias: alias.into(),
        previous: Vec::new(),
        category,
        custom: false,
        originals: originals.iter().map(|o| Arc::from(*o)).collect(),
    }
}

pub fn person(alias: &str, originals: &[&str]) -> ExportedIdentity {
    identity(alias, Category::Person, originals)
}

pub fn mapping(exported: &[ExportedIdentity]) -> Mapping {
    let mut mapping = Mapping::default();
    mapping.merge(exported);
    mapping
}

/// A Project holding `names`.
pub fn new_project(vault: &Vault, name: &str, names: &[ExportedIdentity]) -> Project {
    let project = vault
        .create_project(NewProject {
            name: name.into(),
            ..NewProject::default()
        })
        .unwrap();
    vault
        .update_project(&project.id, |p| p.mapping.merge(names))
        .unwrap()
}
