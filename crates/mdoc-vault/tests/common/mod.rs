//! What the Vault's integration tests share (#1667): a temp folder opened
//! with an injected key, the files under it, and the names (made in a
//! table), Projects and Documents a test starts from.
#![allow(dead_code, reason = "each test file uses its own part")]

use mdoc_pii::Category;
use mdoc_vault::{
    DocumentOrigin, NewDocument, NewProject, Owner, Project, SourceKind, Vault,
    names::{Incoming, IncomingName},
};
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

/// A name to make in a table: its alias, category and wordings.
pub struct Person {
    pub alias: String,
    pub category: Category,
    pub custom: bool,
    pub originals: Vec<Arc<str>>,
}

pub fn person(alias: &str, originals: &[&str]) -> Person {
    Person {
        alias: alias.into(),
        category: Category::Person,
        custom: false,
        originals: originals.iter().map(|o| Arc::from(*o)).collect(),
    }
}

/// `names` in `owner`'s table, each under its alias: they come there as a
/// document's names do, which keep theirs.
pub fn seed(vault: &Vault, owner: &Owner, names: &[Person]) {
    let names = (names.iter())
        .map(|name| {
            let words: Vec<&str> = name.originals.iter().map(|w| w.as_ref()).collect();
            IncomingName {
                custom: name.custom,
                ..IncomingName::new(&name.alias, name.category, &words)
            }
        })
        .collect();
    let incoming = Incoming {
        names,
        ..Default::default()
    };
    vault.admit_new(owner, &incoming).unwrap();
}

/// A Project holding `names` in its table.
pub fn new_project(vault: &Vault, name: &str, names: &[Person]) -> Project {
    let project = vault
        .create_project(NewProject {
            name: name.into(),
            ..NewProject::default()
        })
        .unwrap();
    seed(vault, &Owner::Project(project.id.clone()), names);
    project
}

/// The aliases Document `document`'s review places in its text, for one that
/// names everyone of its table.
pub fn placed(vault: &Vault, document: &str) -> std::collections::HashSet<String> {
    let owner = match vault.document(document).unwrap().project {
        Some(project) => Owner::Project(project),
        None => Owner::Document(document.into()),
    };
    let table = vault.names(&owner).unwrap().table();
    (table.names.iter())
        .flat_map(|name| std::iter::once(&name.alias).chain(&name.earlier))
        .cloned()
        .collect()
}

/// A hand copy of `text` from Document `document`, recorded as an exit: a
/// reply restores only an alias an exit carried (#1955 decision 9).
pub fn copied(vault: &Vault, document: &str, text: &str) {
    let placed = placed(vault, document);
    let exit = mdoc_vault::Exit::AsIs {
        document,
        text,
        placed: &placed,
    };
    vault.exit(exit).unwrap();
}

/// A Document of Project `project` that was copied by hand as `text`.
pub fn handed(vault: &Vault, project: &str, text: &str) -> String {
    let new = new_document(Some(project), "Copied", text);
    let document = vault.create_document(new).unwrap().id;
    copied(vault, &document, text);
    document
}

/// A hand copy of Document `document` as it is stored now.
pub fn copied_now(vault: &Vault, document: &str) {
    let text = vault.document(document).unwrap().markdown;
    copied(vault, document, &text);
}
