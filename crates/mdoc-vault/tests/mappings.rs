//! Mappings in the Vault through its public interface (#1091, Testing
//! Decisions, seam 1: move and alias reconciliation, Project deletion):
//! the desktop's earlier mapping tests and the mobile core's move tests
//! (`mdoc_ffi::document_session`), with Document ids in place of paths and
//! Unfiled beside Projects.
use mdoc_pii::{Category, restore::ExportedIdentity, restore::RestoreMap};
use mdoc_vault::{
    DocumentOrigin, Fault, FaultHook, Identity, Mapping, MoveUndo, NewDocument, NewProject,
    ObjectKind, Project, ProjectDocuments, Saved, SourceKind, Stage, UserLists, Vault, VaultError,
};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const KEY: [u8; 32] = [7; 32];

struct Folder {
    _temp: tempfile::TempDir,
    root: PathBuf,
}

impl Folder {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("vault");
        Self { _temp: temp, root }
    }
    fn open(&self) -> Vault {
        Vault::open(&self.root, &KEY).unwrap()
    }
}

fn identity(alias: &str, category: Category, originals: &[&str]) -> ExportedIdentity {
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

fn person(alias: &str, originals: &[&str]) -> ExportedIdentity {
    identity(alias, Category::Person, originals)
}

fn mapping(exported: &[ExportedIdentity]) -> Mapping {
    let mut mapping = Mapping::default();
    mapping.merge(exported);
    mapping
}

fn new_project(vault: &Vault, name: &str, names: &[ExportedIdentity]) -> Project {
    let project = vault
        .create_project(NewProject {
            name: name.into(),
            ..NewProject::default()
        })
        .unwrap();
    vault
        .update_project(&project.id, |p| {
            p.mapping.merge(names);
        })
        .unwrap()
}

fn new_document(vault: &Vault, project: Option<&str>, title: &str, markdown: &str) -> String {
    vault
        .create_document(NewDocument {
            project: project.map(String::from),
            title: title.into(),
            source_kind: SourceKind::Text,
            origin: DocumentOrigin::Ordinary,
            markdown: markdown.into(),
        })
        .unwrap()
        .id
}

/// A reviewed document as a save leaves it: its text in aliases, in a
/// Project of its own that knows its names.
fn saved(
    vault: &Vault,
    markdown: &str,
    names: &[ExportedIdentity],
    title: &str,
) -> (String, String) {
    let project = new_project(vault, title, names);
    let document = new_document(vault, Some(&project.id), title, markdown);
    (project.id, document)
}

fn restored(mapping: &Mapping, reply: &str) -> String {
    RestoreMap::new(mapping.exported())
        .restore_in_place(reply)
        .text
}

fn restored_in(vault: &Vault, project: &str, reply: &str) -> String {
    restored(&vault.project(project).unwrap().mapping, reply)
}

fn text(vault: &Vault, document: &str) -> String {
    vault.document(document).unwrap().markdown
}

fn aliases(mapping: &Mapping, ids: &[String]) -> Vec<String> {
    ids.iter()
        .map(|id| mapping.identity(id).unwrap().alias.clone())
        .collect()
}

fn ids_in(vault: &Vault, project: Option<&str>) -> Vec<String> {
    let mut ids: Vec<_> = vault
        .documents_in(project)
        .into_iter()
        .map(|d| d.id)
        .collect();
    ids.sort();
    ids
}

/// Every alias, current or earlier, names one identity, and every id one.
fn assert_aliases_unique(mapping: &Mapping) {
    let (mut aliases, mut ids) = (HashSet::new(), HashSet::new());
    for identity in &mapping.identities {
        assert!(ids.insert(identity.id.clone()), "{} twice", identity.id);
        for alias in std::iter::once(&identity.alias).chain(&identity.previous) {
            assert!(aliases.insert(alias.clone()), "{alias} names two entries");
        }
    }
}

fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

// The mapping rules.

#[test]
fn identities_have_stable_random_ids() {
    let mut mapping = mapping(&[
        person("PERSON_1", &["Anna Petrova"]),
        identity("ORG_1", Category::Organization, &["Northwind Ltd"]),
    ]);
    let ids: Vec<_> = mapping.identities.iter().map(|i| i.id.clone()).collect();
    assert!(ids.iter().all(|id| is_id(id)), "{ids:?}");
    assert_ne!(ids[0], ids[1]);
    // A rename, a new variant and a category change keep the id.
    let mut renamed = with_id(person("BUYER", &["Anna Petrova", "A. Petrova"]), &ids[0]);
    renamed.previous.push("PERSON_1".into());
    mapping.merge(&[
        renamed,
        with_id(person("ORG_1", &["Northwind Ltd"]), &ids[1]),
    ]);
    assert_eq!(mapping.identity(&ids[0]).unwrap().alias, "BUYER");
    assert_eq!(mapping.identity(&ids[1]).unwrap().category, "PERSON");
    assert_eq!(mapping.identity_named("PERSON_1").unwrap().id, ids[0]);
}

/// Web address only added a token: every token saved before it reads back
/// as the same category, and a URL identity round trips.
#[test]
fn category_tokens_load_unchanged() {
    for token in [
        "PERSON", "ORG", "EMAIL", "PHONE", "ADDRESS", "IDENTITY", "TAX", "BANK", "CASE", "DATE",
        "REDACTED", "URL",
    ] {
        let stored: Identity = serde_json::from_value(serde_json::json!({
            "id": "0".repeat(32),
            "alias": format!("{token}_1"),
            "category": token,
            "originals": ["x"],
        }))
        .unwrap();
        let exported = stored.exported().unwrap();
        assert_eq!(exported.category.token(), token);
        let mut again = mapping(&[exported]);
        again.identities[0].id = stored.id.clone();
        assert_eq!(again.identities[0], stored);
    }
}

#[test]
fn a_projects_mapping_round_trips_sealed_and_never_in_plaintext() {
    let folder = Folder::new();
    let project = {
        let vault = folder.open();
        let project = new_project(&vault, "Matter", &[person("PERSON_1", &["Anna Petrova"])]);
        vault
            .update_project(&project.id, |p| {
                p.dismissed_hints
                    .push(("Ms Petrova".into(), "Anna Petrova".into()));
                p.lists.add_always("Acme Holdings", Category::Organization);
                p.skip.push("DATE".into());
            })
            .unwrap()
    };
    let reopened = folder.open().project(&project.id).unwrap();
    assert_eq!(reopened, project);
    assert_eq!(reopened.skipped(), HashSet::from([Category::Date]));
    assert_eq!(reopened.mapping.exported()[0].wording(), "Anna Petrova");
    let path = folder
        .root
        .join("projects")
        .join(format!("{}.enc", project.id));
    let bytes = String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned();
    for secret in [
        "Anna",
        "Petrova",
        "PERSON_1",
        "Acme",
        &project.mapping.identities[0].id,
    ] {
        assert!(!bytes.contains(secret), "{secret} is stored in plaintext");
    }
}

#[test]
fn a_project_saved_before_mappings_opens_empty() {
    let mut json = serde_json::to_value(Project {
        id: "0".repeat(32),
        name: "Old".into(),
        colour: None,
        pinned: false,
        created: 1,
        updated: 1,
        revision: 1,
        mapping: Mapping::default(),
        lists: Default::default(),
        skip: Vec::new(),
        dismissed_hints: Vec::new(),
    })
    .unwrap();
    let object = json.as_object_mut().unwrap();
    for field in ["mapping", "lists", "skip", "dismissed_hints"] {
        object.remove(field).unwrap();
    }
    let old: Project = serde_json::from_value(json).unwrap();
    assert!(old.mapping.is_empty() && old.lists.is_empty() && old.dismissed_hints.is_empty());
}

/// `identity` as a document exports it, with mapping id `id`.
fn with_id(mut identity: ExportedIdentity, id: &str) -> ExportedIdentity {
    identity.id = id.into();
    identity
}

/// Renames and category changes are found by id, a merge's absorbed ids
/// with the identity they went into.
#[test]
fn renames_are_matched_by_id() {
    let before = mapping(&[
        with_id(person("PERSON_1", &["Maya Bennett"]), "a"),
        with_id(person("PERSON_2", &["Ms Bennett"]), "b"),
        with_id(
            identity("ORG_1", Category::Organization, &["Northwind Ltd"]),
            "c",
        ),
    ]);
    let mut merged = with_id(person("PERSON_1", &["Maya Bennett", "Ms Bennett"]), "a");
    merged.previous.push("PERSON_2".into());
    merged.absorbed.push("b".into());
    let mut after = before.clone();
    let own = with_id(person("PERSON_2", &["Ms Bennett"]), "b");
    assert!((after.fold_document(&[merged], &[(own, "a".into())], None)).is_empty());
    assert_eq!(after.identities.len(), 3, "b keeps its record");
    let renames = after.renames_since(&before);
    assert_eq!(renames.len(), 1);
    assert_eq!(
        (renames[0].id.as_str(), &renames[0].absorbed[..]),
        ("a", &["b".to_string()][..])
    );
    let mut org = with_id(
        identity("COMPANY", Category::Organization, &["Northwind Ltd"]),
        "c",
    );
    org.previous.push("ORG_1".into());
    let middle = after.clone();
    after.merge(std::slice::from_ref(&org));
    after.identities.reverse();
    let renames = after.renames_since(&middle);
    assert_eq!(renames.len(), 1);
    assert_eq!(
        (renames[0].id.as_str(), renames[0].alias.as_str()),
        ("c", "COMPANY")
    );
}

/// #1527 Decision 15: a merge is a link. The merged identity keeps its own
/// record and shows and restores as the one it went into; a save naming
/// its id alone follows that one; a stale save neither merges nor splits.
/// A Project's mapping is never split (#1527 Decision 19); only an Unfiled
/// document's Undo, in the mapping no other document writes, splits it,
/// with its own aliases and wordings.
#[test]
fn a_merge_is_a_link() {
    let mut mapping = mapping(&[
        with_id(person("PERSON_1", &["Maya Bennett"]), "a"),
        with_id(person("PERSON_2", &["Ms Bennett"]), "b"),
    ]);
    let own = with_id(person("PERSON_1", &["Maya Bennett"]), "a");
    let mut merged = with_id(person("PERSON_2", &["Ms Bennett", "Maya Bennett"]), "b");
    merged.previous = vec!["PERSON_1".into()];
    merged.absorbed = vec!["a".into()];
    let follow = mapping.fold_document(&[merged.clone()], &[(own, "b".into())], None);
    assert!(follow.is_empty());
    assert_aliases_unique(&mapping);
    let a = mapping.identity("a").unwrap();
    assert_eq!(a.merged_into.as_deref(), Some("b"));
    assert_eq!(a.originals, ["Maya Bennett"], "it keeps its own wordings");
    assert_eq!(mapping.identity("b").unwrap().originals, ["Ms Bennett"]);
    let shown = mapping.exported();
    assert_eq!(shown.len(), 1);
    assert_eq!(
        (shown[0].id.as_str(), shown[0].alias.as_str()),
        ("b", "PERSON_2")
    );
    assert_eq!(shown[0].previous, ["PERSON_1"]);
    assert_eq!(shown[0].absorbed, ["a"]);
    assert_eq!(shown[0].originals.len(), 2);
    assert_eq!(mapping.identity_named("PERSON_1").unwrap().id, "a");
    assert_eq!(mapping.bound("a").unwrap().id, "b");
    assert_eq!(restored(&mapping, "PERSON_1."), "Ms Bennett.");
    let expected = mapping.clone();
    // Another member that never saw the merge: its PERSON_1 follows.
    let follow = mapping.merge_from(&[with_id(person("PERSON_1", &["Maya Bennett"]), "a")], None);
    assert_eq!(mapping, expected);
    assert_eq!(follow.len(), 1);
    assert_eq!(
        (follow[0].id.as_str(), follow[0].alias.as_str()),
        ("b", "PERSON_2")
    );
    // A stale save that never saw the merge names both: it splits nothing.
    let stale = [
        with_id(person("PERSON_1", &["Maya Bennett"]), "a"),
        with_id(person("PERSON_2", &["Ms Bennett"]), "b"),
    ];
    mapping.merge(&stale);
    assert_eq!(mapping, expected, "a save never splits a merge by itself");
    // An Unfiled document that merged undoes it and says so: its own
    // mapping, which no other document writes, splits them. A Project's
    // never does (#1527 Decision 19).
    mapping.split(&["a".to_string()]);
    mapping.fold_document(&stale, &[], None);
    assert_aliases_unique(&mapping);
    let a = mapping.identity("a").unwrap();
    let b = mapping.identity("b").unwrap();
    assert_eq!(a.merged_into, None);
    assert_eq!(
        (a.alias.as_str(), &a.originals[..]),
        ("PERSON_1", &["Maya Bennett".to_string()][..])
    );
    assert_eq!(
        (b.alias.as_str(), &b.originals[..]),
        ("PERSON_2", &["Ms Bennett".to_string()][..])
    );
    // A member that followed the merge still says b absorbed a: it merges
    // nothing again, and follows the split.
    let before = mapping.clone();
    let follow = mapping.merge_from(&[merged], None);
    assert_eq!(mapping.identity("a").unwrap().merged_into, None);
    assert_eq!(mapping.identity("b"), before.identity("b"));
    let mut ids: Vec<_> = follow.iter().map(|f| f.id.as_str()).collect();
    ids.sort();
    assert_eq!(ids, ["a", "b"]);
}

/// Review of the last step of #1542, finding 1: what the Project holds
/// wins. A stale member that never saw A merged into B merges A into C;
/// A stays B's, nothing links B and C, and the document follows: A's
/// occurrences go with B, C keeps its own.
#[test]
fn a_stale_merge_never_moves_a_linked_identity() {
    let mut mapping = mapping(&[
        with_id(person("PERSON_1", &["Anna Petrova"]), "a"),
        with_id(person("PERSON_2", &["Boris Ivanov"]), "b"),
        with_id(person("PERSON_3", &["Carl Diaz"]), "c"),
    ]);
    let own = with_id(person("PERSON_1", &["Anna Petrova"]), "a");
    let mut into_b = with_id(person("PERSON_2", &["Boris Ivanov", "Anna Petrova"]), "b");
    into_b.previous = vec!["PERSON_1".into()];
    into_b.absorbed = vec!["a".into()];
    assert!((mapping.fold_document(&[into_b], &[(own.clone(), "b".into())], None)).is_empty());
    let committed = mapping.clone();
    let mut into_c = with_id(person("PERSON_3", &["Carl Diaz", "Anna Petrova"]), "c");
    into_c.previous = vec!["PERSON_1".into()];
    into_c.absorbed = vec!["a".into()];
    let follow = mapping.fold_document(&[into_c], &[(own, "c".into())], None);
    assert_eq!(mapping, committed, "the Project's link stays");
    assert_eq!(mapping.bound("a").unwrap().id, "b");
    assert_eq!(restored(&mapping, "PERSON_1."), "Boris Ivanov.");
    assert_eq!(restored(&mapping, "PERSON_3."), "Carl Diaz.");
    let mut followed: Vec<_> = (follow.iter())
        .map(|f| (f.id.as_str(), f.absorbed.clone()))
        .collect();
    followed.sort();
    assert_eq!(
        followed,
        [("b", vec!["a".to_string()]), ("c", Vec::new())],
        "the document takes A back into B's group"
    );
}

/// Review of #1528, round 2, finding 6: a renamed identity merged and
/// split again in an Unfiled document's mapping keeps every alias it had;
/// `PERSON_1` never names the identity it was merged into.
#[test]
fn an_undone_merge_keeps_every_alias_of_the_merged_identity() {
    let mut mapping = mapping(&[
        with_id(person("PERSON_1", &["Anna Petrova"]), "a"),
        with_id(person("PERSON_2", &["Boris Ivanov"]), "b"),
    ]);
    let mut renamed = with_id(person("WITNESS", &["Anna Petrova"]), "a");
    renamed.custom = true;
    mapping.merge(std::slice::from_ref(&renamed));
    assert_eq!(mapping.identity("a").unwrap().previous, ["PERSON_1"]);
    let mut own = renamed.clone();
    own.previous = vec!["PERSON_1".into()];
    let mut merged = with_id(person("PERSON_2", &["Boris Ivanov", "Anna Petrova"]), "b");
    merged.previous = vec!["WITNESS".into(), "PERSON_1".into()];
    merged.absorbed = vec!["a".into()];
    mapping.fold_document(&[merged], &[(own.clone(), "b".into())], None);
    assert_eq!(
        restored(&mapping, "WITNESS, PERSON_1."),
        "Boris Ivanov, Boris Ivanov."
    );
    let b = with_id(person("PERSON_2", &["Boris Ivanov"]), "b");
    mapping.split(&["a".to_string()]);
    mapping.fold_document(&[own, b], &[], None);
    assert_aliases_unique(&mapping);
    assert_eq!(mapping.identity_named("PERSON_1").unwrap().id, "a");
    assert_eq!(mapping.identity_named("WITNESS").unwrap().id, "a");
    assert_eq!(
        restored(&mapping, "PERSON_1, WITNESS, PERSON_2."),
        "Anna Petrova, Anna Petrova, Boris Ivanov."
    );
}

/// #1527 Decision 16: forgetting an identity forgets every identity merged
/// into it; a save after an Undo of the merge brings no wording back.
#[test]
fn forget_takes_the_identities_merged_in() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = new_project(
        &vault,
        "Bennett",
        &[
            with_id(person("PERSON_1", &["Maya Bennett"]), "a"),
            with_id(person("PERSON_2", &["Ms Bennett"]), "b"),
        ],
    );
    let own = with_id(person("PERSON_1", &["Maya Bennett"]), "a");
    let mut merged = with_id(person("PERSON_2", &["Ms Bennett", "Maya Bennett"]), "b");
    merged.absorbed = vec!["a".into()];
    let project = vault
        .update_project(&project.id, |p| {
            p.mapping
                .fold_document(&[merged], &[(own.clone(), "b".into())], None);
            assert!(p.forget_identity("b"));
            p.mapping.fold_document(&[own], &[], None);
        })
        .unwrap();
    assert!(project.mapping.exported().is_empty());
    assert!(
        project
            .mapping
            .identities
            .iter()
            .all(|i| i.originals.is_empty())
    );
    assert!(
        project
            .mapping
            .reserved_aliases()
            .contains(&"PERSON_1".to_string())
    );
}

/// Review of #1528, round 2, finding 2: moved into a Project that merged
/// one of its names into another, the document's occurrences of that name
/// take the other's alias; none keeps an alias that names a third person
/// there.
#[test]
fn a_move_follows_a_merge_the_project_joined_made() {
    let folder = Folder::new();
    let vault = folder.open();
    let from = new_project(
        &vault,
        "From",
        &[
            with_id(person("PERSON_1", &["Anna Petrova"]), "a"),
            with_id(person("PERSON_2", &["Boris Ivanov"]), "b"),
        ],
    );
    let note = new_document(&vault, Some(&from.id), "Note", "PERSON_1 met PERSON_2.");
    let to = new_project(
        &vault,
        "To",
        &[
            with_id(person("PERSON_1", &["Carl Diaz"]), "c"),
            with_id(person("PERSON_2", &["Boris Ivanov"]), "b"),
            with_id(person("PERSON_3", &["Anna Petrova"]), "a"),
        ],
    );
    let own = with_id(person("PERSON_3", &["Anna Petrova"]), "a");
    let mut merged = with_id(person("PERSON_2", &["Boris Ivanov", "Anna Petrova"]), "b");
    merged.absorbed = vec!["a".into()];
    vault
        .update_project(&to.id, |p| {
            p.mapping
                .fold_document(&[merged], &[(own, "b".into())], None);
        })
        .unwrap();
    let moved = vault.move_document(&note, Some(&to.id)).unwrap();
    assert_eq!(moved.document.markdown, "PERSON_2 met PERSON_2.");
    assert_eq!(
        restored_in(&vault, &to.id, &moved.document.markdown),
        "Boris Ivanov met Boris Ivanov."
    );
}

/// A mapping stored by v0.4.0 kept a merge as folded ids: it reads and
/// restores as before.
#[test]
fn a_merge_stored_by_v0_4_0_reads_as_before() {
    let stored = r#"{"identities": [{"id": "b", "alias": "PERSON_2",
        "previous": ["PERSON_1"], "category": "PERSON",
        "originals": ["Ms Bennett", "Maya Bennett"], "folded": ["a"]}]}"#;
    let mapping: Mapping = serde_json::from_str(stored).unwrap();
    assert_eq!(mapping.bound("a").unwrap().id, "b");
    assert_eq!(mapping.exported()[0].absorbed, ["a"]);
    assert_eq!(restored(&mapping, "PERSON_1."), "Ms Bennett.");
    assert!(
        !serde_json::to_string(&mapping)
            .unwrap()
            .contains("merged_into")
    );
}

/// Two ids with one alias: the mapping's holder keeps it, and the other
/// takes the next number no identity and nothing in the batch has, for
/// its document to follow.
#[test]
fn two_ids_with_one_alias_renumber_the_newcomer() {
    let mut mapping = mapping(&[with_id(person("PERSON_1", &["Anna Petrova"]), "a")]);
    let follow = mapping.merge_from(
        &[
            with_id(person("PERSON_1", &["Boris Ivanov"]), "b"),
            with_id(person("PERSON_2", &["Clara Moss"]), "c"),
        ],
        None,
    );
    assert_aliases_unique(&mapping);
    assert_eq!(mapping.identity("a").unwrap().alias, "PERSON_1");
    assert_eq!(mapping.identity("b").unwrap().alias, "PERSON_3");
    assert_eq!(mapping.identity("c").unwrap().alias, "PERSON_2");
    assert_eq!(follow.len(), 1);
    assert_eq!(
        (follow[0].id.as_str(), follow[0].alias.as_str()),
        ("b", "PERSON_3")
    );
    // A rename onto another's alias, earlier ones included, is refused too.
    let follow = mapping.merge_from(&[with_id(person("PERSON_1", &["Clara Moss"]), "c")], None);
    assert_eq!(mapping.identity("c").unwrap().alias, "PERSON_2");
    assert_eq!(follow[0].alias, "PERSON_2");
}

/// One wording, two ids: two people. Nothing joins them by wording.
#[test]
fn homonyms_stay_apart_by_id() {
    let mut mapping = mapping(&[with_id(person("PERSON_1", &["Alex Smith"]), "a")]);
    mapping.merge(&[with_id(person("PERSON_2", &["Alex Smith"]), "b")]);
    assert_eq!(mapping.identities.len(), 2);
    let renamed = with_id(person("CLIENT", &["Alexander Smith"]), "b");
    let before = mapping.clone();
    mapping.merge(&[renamed]);
    assert_eq!(mapping.identity("a").unwrap().alias, "PERSON_1");
    assert_eq!(mapping.identity("b").unwrap().alias, "CLIENT");
    assert_eq!(mapping.renames_since(&before)[0].id, "b");
}

#[test]
fn forgotten_originals_cannot_return_from_a_stale_document() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = new_project(
        &vault,
        "Petrova v Northwind",
        &[
            person("PERSON_1", &["Anna Petrova", "A. Petrova"]),
            identity("ORG_1", Category::Organization, &["Northwind Ltd"]),
        ],
    );
    let old = project.mapping.exported();
    let (id, alias) = (old[0].id.clone(), old[0].alias.clone());
    let wording = old[0].wording().to_string();
    let mut forgot = false;
    let project = vault
        .update_project(&project.id, |p| {
            p.dismissed_hints = vec![
                ("Short form".into(), wording.clone()),
                (wording.clone(), "Other variant".into()),
                ("Unrelated short".into(), "Unrelated full".into()),
            ];
            forgot = p.forget_identity(&id);
        })
        .unwrap();
    assert!(forgot);
    assert_eq!(
        project.dismissed_hints,
        [("Unrelated short".into(), "Unrelated full".into())]
    );
    let mut stale = project.clone();
    assert!(!stale.forget_identity(&id));
    let project = vault
        .update_project(&project.id, |p| {
            p.mapping.merge(&old);
        })
        .unwrap();
    assert!(!project.mapping.exported().iter().any(|e| e.alias == alias));
    assert!(project.mapping.identity(&id).unwrap().originals.is_empty());
    assert!(project.mapping.reserved_aliases().contains(&alias));
    assert_ne!(project.mapping.next_alias(old[0].category), alias);
    drop(vault);
    assert_eq!(folder.open().project(&project.id).unwrap(), project);
}

#[test]
fn merging_keeps_unused_identities_and_renamed_aliases() {
    let mut mapping = mapping(&[
        with_id(person("PERSON_1", &["Anna Petrova"]), "a"),
        with_id(
            identity("ORG_1", Category::Organization, &["Northwind Ltd"]),
            "o",
        ),
    ]);
    // The document renamed PERSON_1, learned a variant and dropped ORG_1.
    let mut renamed = with_id(person("BUYER", &["Anna Petrova", "A. Petrova"]), "a");
    renamed.custom = true;
    mapping.merge(&[renamed, with_id(person("PERSON_2", &["Ivan Ivanov"]), "i")]);
    assert_eq!(mapping.identities.len(), 3);
    let anna = &mapping.identities[0];
    assert_eq!(anna.alias, "BUYER");
    assert_eq!(anna.previous, ["PERSON_1"]);
    assert_eq!(anna.originals, ["Anna Petrova", "A. Petrova"]);
    assert_eq!(mapping.identities[1].alias, "ORG_1");
    assert_eq!(mapping.identities[2].alias, "PERSON_2");
    // Renaming back moves the alias, never duplicating it.
    mapping.merge(&[with_id(person("PERSON_1", &["Anna Petrova"]), "a")]);
    let anna = &mapping.identities[0];
    assert_eq!(
        (anna.alias.as_str(), anna.previous.as_slice()),
        ("PERSON_1", &["BUYER".to_string()][..])
    );
}

/// Not a name drops a wording from the identity it names by id only,
/// never a homonym's; the Document's undo refills it, and its own
/// reservation is not reserved for it.
#[test]
fn not_a_name_drops_one_identitys_wording_and_its_undo_refills_it() {
    let mut mapping = mapping(&[
        with_id(person("PERSON_1", &["Alex Kim"]), "a"),
        with_id(person("PERSON_2", &["Alex Kim"]), "b"),
    ]);
    let (document, other) = ("a".repeat(32), "b".repeat(32));
    let pair = [("a".to_string(), "Alex Kim".to_string())];
    mapping.drop_wordings(&pair, &document, |_| false);
    assert!(mapping.identities[0].originals.is_empty());
    assert_eq!(
        mapping.identities[0].not_a_name_by.as_deref(),
        Some(document.as_str())
    );
    assert_eq!(mapping.identities[1].originals, ["Alex Kim"]);
    assert!(mapping.reserved_aliases().contains(&"PERSON_1".to_string()));
    assert!(mapping.reserved_aliases_for(&document).is_empty());
    assert!(mapping.not_names.is_empty());

    mapping.refill(&pair, &other);
    assert!(
        mapping.identities[0].originals.is_empty(),
        "another document can't refill it"
    );
    mapping.refill(&pair, &document);
    assert_eq!(mapping.identities[0].originals, ["Alex Kim"]);

    // Two wordings of one identity come back together.
    mapping.identities[0].originals = vec!["Alex Kim".into(), "A. Kim".into()];
    let both = [
        ("a".to_string(), "Alex Kim".to_string()),
        ("a".to_string(), "A. Kim".to_string()),
    ];
    mapping.drop_wordings(&both, &document, |_| false);
    assert!(mapping.identities[0].originals.is_empty());
    mapping.refill(&both, &document);
    assert_eq!(mapping.identities[0].originals, ["Alex Kim", "A. Kim"]);
    mapping.identities[0].originals = vec!["Alex Kim".into()];

    // Kept for another Document's sake: noted for this one instead.
    mapping.drop_wordings(&pair, &document, |_| true);
    assert_eq!(mapping.identities[0].originals, ["Alex Kim"]);
    assert_eq!(mapping.not_names_of(&document), pair);
    mapping.drop_wordings(&[], &document, |_| true);
    assert!(
        mapping.not_names.is_empty(),
        "an undone Not a name is no longer noted"
    );
}

/// A forgotten identity stays forgotten even for the Document whose Not a
/// name emptied part of it: its undo gives nothing back.
#[test]
fn a_forgotten_identity_is_not_refilled_by_a_not_a_name_undo() {
    let folder = Folder::new();
    let vault = folder.open();
    let names = [person("PERSON_1", &["Alex Kim", "A. Kim"])];
    let (project, document) = saved(&vault, "PERSON_1 wrote.", &names, "Lease");
    let id = vault.project(&project).unwrap().mapping.identities[0]
        .id
        .clone();
    let names = [with_id(names[0].clone(), &id)];
    let dropped = [(id.clone(), "A. Kim".to_string())];
    let mut forgot = false;
    let project = vault
        .update_project(&project, |p| {
            p.mapping.drop_wordings(&dropped, &document, |_| false);
            forgot = p.forget_identity(&id);
        })
        .unwrap();
    assert!(forgot);
    let mut mapping = project.mapping.clone();
    mapping.merge_from(&names, Some(&document));
    mapping.refill(&dropped, &document);
    assert!(mapping.identities[0].originals.is_empty());
    assert!((mapping.reserved_aliases_for(&document)).contains(&"PERSON_1".to_string()));
}

/// A note kept for another Document names its identity by id, so a rename
/// changes nothing; the Document is named by its id, which no rename or
/// move changes.
#[test]
fn not_a_name_notes_name_their_identity_by_id() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, document) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Alex Kim"])],
        "Lease",
    );
    let id = vault.project(&project).unwrap().mapping.identities[0]
        .id
        .clone();
    let pair = [(id.clone(), "Alex Kim".to_string())];
    let project = vault
        .update_project(&project, |p| {
            p.mapping.drop_wordings(&pair, &document, |_| true);
            let identity = &mut p.mapping.identities[0];
            identity.previous.push("PERSON_1".into());
            identity.alias = "Seller".into();
        })
        .unwrap();
    assert_eq!(project.mapping.not_names_of(&document), pair);
    let project = vault
        .update_project(&project.id, |p| {
            p.mapping.drop_wordings(&pair, &document, |_| false);
        })
        .unwrap();
    drop(vault);
    let reopened = folder.open().project(&project.id).unwrap();
    assert!(reopened.mapping.identities[0].originals.is_empty());
    assert_eq!(
        reopened.mapping.identities[0].not_a_name_by.as_deref(),
        Some(document.as_str())
    );
    assert!(reopened.mapping.reserved_aliases_for(&document).is_empty());
}

/// A note v0.4.0 wrote names its identity by alias: it takes the id once,
/// as the mapping is read.
#[test]
fn a_note_from_v0_4_0_takes_its_identitys_id() {
    let json = r#"{"identities":[{"id":"a","alias":"Seller","previous":["PERSON_1"],
        "category":"PERSON","originals":["Alex Kim"]}],
        "not_names":[{"document":"d","alias":"PERSON_1","wording":"Alex Kim"},
        {"document":"d","alias":"PERSON_9","wording":"Gone"}]}"#;
    let mapping: Mapping = serde_json::from_str(json).unwrap();
    assert_eq!(
        mapping.not_names_of("d"),
        [("a".to_string(), "Alex Kim".to_string())]
    );
    let again: Mapping = serde_json::from_str(&serde_json::to_string(&mapping).unwrap()).unwrap();
    assert_eq!(again, mapping);
}

#[test]
fn user_lists_are_sealed_and_survive_a_reopen() {
    let folder = Folder::new();
    assert_eq!(folder.open().user_lists().unwrap(), UserLists::default());
    let saved = folder
        .open()
        .update_user_lists(|lists| {
            lists.add_never("Supreme Court");
            lists.add_always("Acme Holdings", Category::Organization);
        })
        .unwrap();
    assert_eq!(saved.revision, 1);
    // A second handle, or the next launch, reads them.
    assert_eq!(folder.open().user_lists().unwrap(), saved);
    let bytes = std::fs::read(folder.root.join("user-lists.enc")).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("Acme"));
    // They are no Project or Document.
    let vault = folder.open();
    assert!(vault.projects().is_empty() && vault.documents().is_empty());
    // With only the lists in it, another key opens nothing and writes
    // nothing.
    let manifest = std::fs::read(folder.root.join("manifest.enc")).unwrap();
    assert!(matches!(
        Vault::open(&folder.root, &[8; 32]),
        Err(VaultError::WrongKey)
    ));
    assert_eq!(
        std::fs::read(folder.root.join("manifest.enc")).unwrap(),
        manifest
    );
    // Lists sealed under another key in a Vault that opens are damaged,
    // and never overwritten.
    let foreign = Folder::new();
    Vault::open(&foreign.root, &[8; 32])
        .unwrap()
        .update_user_lists(|lists| {
            lists.add_never("Elsewhere");
        })
        .unwrap();
    let other = Folder::new();
    new_project(&other.open(), "Matter", &[]);
    let copied = std::fs::read(foreign.root.join("user-lists.enc")).unwrap();
    std::fs::write(other.root.join("user-lists.enc"), &copied).unwrap();
    let other_vault = other.open();
    assert!(matches!(
        other_vault.user_lists(),
        Err(VaultError::Damaged {
            kind: ObjectKind::UserLists,
            ..
        })
    ));
    assert!(other_vault.update_user_lists(|_| {}).is_err());
    assert_eq!(
        std::fs::read(other.root.join("user-lists.enc")).unwrap(),
        copied,
        "never overwritten"
    );
    // An older revision never overwrites a newer one.
    let mut newer = saved.clone();
    newer.revision = 3;
    newer.lists.add_never("Riverside");
    assert_eq!(vault.save_user_lists(&newer).unwrap(), Saved::Written);
    assert_eq!(vault.save_user_lists(&saved).unwrap(), Saved::Skipped);
    assert_eq!(folder.open().user_lists().unwrap(), newer);
    assert_eq!(vault.update_user_lists(|_| {}).unwrap().revision, 4);
}

#[test]
fn a_project_keeps_its_own_lists() {
    let folder = Folder::new();
    let vault = folder.open();
    let a = new_project(&vault, "A", &[]);
    let b = new_project(&vault, "B", &[]);
    vault
        .update_project(&a.id, |p| {
            p.lists.add_never("Maya Bennett");
        })
        .unwrap();
    drop(vault);
    let vault = folder.open();
    assert!(
        vault
            .project(&a.id)
            .unwrap()
            .lists
            .never_has("maya bennett")
    );
    assert!(vault.project(&b.id).unwrap().lists.is_empty());
}

/// A Document in a Project shares its mapping and keeps none of its own.
#[test]
fn a_document_in_a_project_keeps_no_mapping_of_its_own() {
    let folder = Folder::new();
    let vault = folder.open();
    let (_, filed) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Ann Lee"])],
        "A",
    );
    let names = [person("PERSON_1", &["Ann Lee"])];
    let filed = vault
        .update_document(&filed, |d| d.mapping.merge(&names))
        .unwrap();
    assert!(filed.mapping.is_empty());
    let unfiled = new_document(&vault, None, "Note", "PERSON_1 wrote.");
    let unfiled = vault
        .update_document(&unfiled, |d| d.mapping.merge(&names))
        .unwrap();
    let exported = unfiled.mapping.exported();
    assert!(is_id(&exported[0].id));
    assert_eq!(exported, [with_id(names[0].clone(), &exported[0].id)]);
    drop(vault);
    assert_eq!(folder.open().document(&unfiled.id).unwrap(), unfiled);
}

// The mobile core's move.

/// Moving re-aliases the document for the Project it joins (`plan_join`):
/// a shared name takes the Project's alias, a clashing one the next free
/// number, and the Project's other names are proposed. The Project it left
/// keeps its names. Moving back gives the names their old aliases and
/// takes out of the Project it leaves the names the move added there.
#[test]
fn a_moved_document_takes_the_projects_aliases() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter_project, letter) = saved(
        &vault,
        "PERSON_1 wrote to PERSON_2 about Carl Diaz.",
        &[
            person("PERSON_1", &["Ann Lee"]),
            person("PERSON_2", &["Bob Hart"]),
        ],
        "Letter",
    );
    vault
        .update_document(&letter, |d| d.ready_fingerprint = Some("ab12".into()))
        .unwrap();
    let (memo_project, memo) = saved(
        &vault,
        "PERSON_1 met PERSON_2.",
        &[
            person("PERSON_1", &["Bob Hart"]),
            person("PERSON_2", &["Carl Diaz"]),
        ],
        "Memo",
    );
    let bob = (vault.project(&memo_project).unwrap().mapping)
        .identity_named("PERSON_1")
        .unwrap()
        .id
        .clone();
    let stale = vault.document(&letter).unwrap();
    let moved = vault.move_document(&letter, Some(&memo_project)).unwrap();
    let joined = moved.project.clone().unwrap();
    assert_eq!(joined.id, memo_project);
    assert_eq!(
        moved.document.project.as_deref(),
        Some(memo_project.as_str())
    );
    assert!(moved.document.mapping.is_empty());
    assert_eq!(
        moved.document.ready_fingerprint, None,
        "readiness leaves with it"
    );
    assert_eq!(ids_in(&vault, Some(&memo_project)), {
        let mut both = vec![memo.clone(), letter.clone()];
        both.sort();
        both
    });
    assert_eq!(
        aliases(&joined.mapping, &moved.undo.added),
        ["PERSON_3"],
        "Ann; Bob and Carl were known"
    );
    assert_eq!(joined.mapping.identity(&bob).unwrap().alias, "PERSON_1");
    assert_eq!(joined.mapping.identities.len(), 3);
    assert_aliases_unique(&joined.mapping);
    let left = moved.left.clone().unwrap();
    assert_eq!(left.id, letter_project);
    assert!(ids_in(&vault, Some(&letter_project)).is_empty());
    assert_eq!(
        text(&vault, &letter),
        "PERSON_3 wrote to PERSON_1 about Carl Diaz."
    );
    assert_eq!(
        restored_in(&vault, &memo_project, "PERSON_3, PERSON_1, PERSON_2."),
        "Ann Lee, Bob Hart, Carl Diaz."
    );
    // The Project left restores replies to what was sent before.
    assert_eq!(
        restored_in(&vault, &letter_project, "PERSON_1 thanks PERSON_2."),
        "Ann Lee thanks Bob Hart."
    );
    // A copy from before the move cannot undo it.
    assert_eq!(vault.save_document(&stale).unwrap(), Saved::Skipped);
    assert_eq!(
        text(&vault, &letter),
        "PERSON_3 wrote to PERSON_1 about Carl Diaz."
    );
    // Undo: moving back gives the names their old aliases, and Memo's
    // Project forgets Ann.
    let back = vault.undo_move(&moved.undo).unwrap();
    assert_eq!(back.project.unwrap().id, letter_project);
    assert_eq!(back.left.clone().unwrap().id, memo_project);
    assert_eq!(
        ids_in(&vault, Some(&memo_project)),
        std::slice::from_ref(&memo)
    );
    assert_eq!(
        text(&vault, &letter),
        "PERSON_1 wrote to PERSON_2 about Carl Diaz."
    );
    assert_eq!(
        restored_in(&vault, &letter_project, "PERSON_1, PERSON_2."),
        "Ann Lee, Bob Hart."
    );
    let memo_mapping = vault.project(&memo_project).unwrap().mapping;
    assert!(
        memo_mapping
            .identities
            .iter()
            .all(|i| i.alias != "PERSON_3")
    );
    assert_eq!(memo_mapping.identities.len(), 2);
    assert_eq!(back.left.unwrap().mapping, memo_mapping);
}

/// The Project a document leaves stays, even empty (a Project is deleted
/// only on its own). Moving back keeps the names the move added where
/// something still uses them: another document of that Project, or a
/// reply to text shared from it, which the caller knows of.
#[test]
fn a_project_left_stays_and_moving_back_keeps_names_in_use() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter_project, letter) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Ann Lee"])],
        "Letter",
    );
    let (memo_project, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Bob Hart"])],
        "Memo",
    );
    let moved = vault.move_document(&letter, Some(&memo_project)).unwrap();
    let memo_mapping = &moved.project.as_ref().unwrap().mapping;
    assert_eq!(aliases(memo_mapping, &moved.undo.added), ["PERSON_2"]);
    assert!(ids_in(&vault, Some(&letter_project)).is_empty());
    assert_eq!(vault.projects().len(), 2);
    assert_eq!(restored_in(&vault, &letter_project, "PERSON_1"), "Ann Lee");
    assert_eq!(text(&vault, &letter), "PERSON_2 wrote.");
    // Another document of Memo's Project names Ann now.
    new_document(&vault, Some(&memo_project), "Note", "PERSON_2 called.");
    let back = vault.undo_move(&moved.undo).unwrap();
    assert_eq!(back.project.unwrap().id, letter_project);
    assert_eq!(text(&vault, &letter), "PERSON_1 wrote.");
    assert_eq!(restored_in(&vault, &memo_project, "PERSON_2"), "Ann Lee");
    // Moved into a Project shared from since: a reply may name Ann there,
    // so the caller moves it back without the names it added.
    let (other_project, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Dan Roe"])],
        "Other",
    );
    let moved = vault.move_document(&letter, Some(&other_project)).unwrap();
    let other_mapping = &moved.project.as_ref().unwrap().mapping;
    assert_eq!(aliases(other_mapping, &moved.undo.added), ["PERSON_2"]);
    let shared = MoveUndo {
        added: Vec::new(),
        ..moved.undo.clone()
    };
    vault.undo_move(&shared).unwrap();
    assert_eq!(restored_in(&vault, &other_project, "PERSON_2"), "Ann Lee");
    // Moving back into the Project it is in is refused, as a move is.
    assert!(matches!(
        vault.undo_move(&moved.undo),
        Err(VaultError::AlreadyThere)
    ));
}

/// The Undo offered after a move is refused, writing nothing, once either
/// mapping changed since: the one it went to, or the one it left (#1527
/// Decision 20). Names numbered meanwhile and never used change nothing.
#[test]
fn a_move_is_not_undone_once_either_mapping_changed() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter_project, letter) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Ann Lee"])],
        "Letter",
    );
    let (memo_project, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Bob Hart"])],
        "Memo",
    );
    let refused = |undo: &MoveUndo, place: Option<&str>| {
        let before = (vault.document(&letter).unwrap(), vault.projects());
        assert!(
            matches!(vault.undo_move(undo), Err(VaultError::ChangedSinceMove)),
            "refused"
        );
        let after = (vault.document(&letter).unwrap(), vault.projects());
        assert_eq!(before, after, "nothing written");
        assert_eq!(after.0.project.as_deref(), place);
    };
    let rename = |project: &str, alias: &str, to: &str| {
        (vault.update_project(project, |p| {
            let ann = p.mapping.identity_named(alias).unwrap().id.clone();
            let identity = p.mapping.identities.iter_mut().find(|i| i.id == ann);
            identity.unwrap().alias = to.into();
        }))
        .unwrap();
    };
    // The Project it went to: Ann renamed there.
    let moved = vault.move_document(&letter, Some(&memo_project)).unwrap();
    vault
        .update_project(&memo_project, |p| {
            p.mapping.given.push(("PERSON".into(), 9))
        })
        .unwrap();
    assert_eq!(text(&vault, &letter), "PERSON_2 wrote.");
    rename(&memo_project, "PERSON_2", "WITNESS");
    refused(&moved.undo, Some(&memo_project));
    // The Project it left: Bob renamed there.
    let (other_project, _) = saved(&vault, "", &[], "Other");
    let moved = vault.move_document(&letter, Some(&other_project)).unwrap();
    rename(&memo_project, "PERSON_1", "CLIENT");
    refused(&moved.undo, Some(&other_project));
    // Unfiled, its own mapping: a name added there.
    let moved = vault.move_document(&letter, None).unwrap();
    (vault.update_document(&letter, |d| {
        d.mapping.merge(&[person("PERSON_2", &["Carl Diaz"])]);
    }))
    .unwrap();
    refused(&moved.undo, None);
    // Untouched, it moves back.
    let moved = vault.move_document(&letter, Some(&letter_project)).unwrap();
    let back = vault.undo_move(&moved.undo).unwrap();
    assert_eq!(back.document.project, None);
}

/// Project `id`'s names holding `wordings`, each with whether a merge's link
/// joins it to another.
fn linked_names(vault: &Vault, id: &str, wordings: &[&str]) -> Vec<(String, bool)> {
    let mapping = vault.project(id).unwrap().mapping;
    (mapping.identities.iter())
        .filter(|i| i.originals.iter().any(|o| wordings.contains(&o.as_str())))
        .map(|i| {
            let linked = i.merged_into.is_some()
                || (mapping.identities.iter()).any(|j| j.merged_into.as_ref() == Some(&i.id));
            (i.alias.clone(), linked)
        })
        .collect()
}

/// An Unfiled document whose Ann is merged into Bob.
fn merged_unfiled(vault: &Vault) -> String {
    let letter = new_document(vault, None, "Letter", "PERSON_2 met PERSON_2.");
    let names = mapping(&[
        person("PERSON_1", &["Ann Lee"]),
        person("PERSON_2", &["Bob Hart"]),
    ]);
    (vault.update_document(&letter, |d| {
        d.mapping = names;
        let bob = d.mapping.identity_named("PERSON_2").unwrap().id.clone();
        let ann = d
            .mapping
            .identities
            .iter_mut()
            .find(|i| i.alias == "PERSON_1");
        ann.unwrap().merged_into = Some(bob);
    }))
    .unwrap();
    letter
}

/// A merged group arrives whole where none of its names is held, link and
/// all; that move's Undo never leaves the two apart there: they go with the
/// document, or stay linked (#1527 Decision 19).
#[test]
fn undoing_a_move_that_brought_a_whole_merge_never_splits_it() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Carl Diaz"])],
        "Memo",
    );
    let letter = merged_unfiled(&vault);
    let moved = vault.move_document(&letter, Some(&project)).unwrap();
    assert!(!moved.apart);
    let arrived = linked_names(&vault, &project, &["Ann Lee", "Bob Hart"]);
    assert_eq!(arrived.len(), 2, "{arrived:?}");
    assert!(arrived.iter().all(|(_, linked)| *linked), "{arrived:?}");
    let back = vault.undo_move(&moved.undo).unwrap();
    assert_eq!(back.document.project, None);
    let after = linked_names(&vault, &project, &["Ann Lee", "Bob Hart"]);
    assert!(
        after.iter().all(|(_, linked)| *linked),
        "never apart: {after:?}"
    );
}

/// A merged group meets a Project holding its names apart: the move takes
/// it apart there and links nothing, and neither does its Undo.
#[test]
fn undoing_a_move_that_took_a_merge_apart_links_nothing() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = saved(
        &vault,
        "PERSON_1 met PERSON_2.",
        &[
            person("PERSON_1", &["Ann Lee"]),
            person("PERSON_2", &["Bob Hart"]),
        ],
        "Memo",
    );
    let letter = merged_unfiled(&vault);
    let before = linked_names(&vault, &project, &["Ann Lee", "Bob Hart"]);
    assert!(before.iter().all(|(_, linked)| !linked));
    let moved = vault.move_document(&letter, Some(&project)).unwrap();
    assert!(moved.apart, "taken apart");
    assert_eq!(
        linked_names(&vault, &project, &["Ann Lee", "Bob Hart"]),
        before
    );
    let back = vault.undo_move(&moved.undo).unwrap();
    assert_eq!(back.document.project, None);
    assert_eq!(
        linked_names(&vault, &project, &["Ann Lee", "Bob Hart"]),
        before
    );
}

#[test]
fn a_move_into_where_it_is_or_a_missing_project_is_refused() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, letter) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Ann Lee"])],
        "Letter",
    );
    assert!(matches!(
        vault.move_document(&letter, Some(&project)),
        Err(VaultError::AlreadyThere)
    ));
    assert!(matches!(
        vault.move_document(&letter, Some(&"0".repeat(32))),
        Err(VaultError::NotFound {
            kind: ObjectKind::Project,
            ..
        })
    ));
    assert!(matches!(
        vault.move_document(&letter, Some("not an id")),
        Err(VaultError::InvalidId)
    ));
    assert!(matches!(
        vault.move_document("not an id", None),
        Err(VaultError::InvalidId)
    ));
    let unfiled = new_document(&vault, None, "Note", "Ann Lee");
    assert!(matches!(
        vault.move_document(&unfiled, None),
        Err(VaultError::AlreadyThere)
    ));
    assert_eq!(text(&vault, &letter), "PERSON_1 wrote.");
    assert_eq!(ids_in(&vault, Some(&project)), [letter]);
    assert_eq!(vault.projects().len(), 1);
}

/// New Project…: the document's names keep their aliases in a Project of
/// their own; the Project it left stays.
#[test]
fn a_document_moves_into_a_new_project() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, letter) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Ann Lee"])],
        "Letter",
    );
    let ann = vault.project(&project).unwrap().mapping.identities[0]
        .id
        .clone();
    let moved = vault
        .move_document_to_new_project(
            &letter,
            NewProject {
                name: "Ivanov".into(),
                ..NewProject::default()
            },
        )
        .unwrap();
    let joined = moved.project.unwrap();
    assert_eq!(joined.name, "Ivanov");
    assert_eq!(joined.mapping.exported().len(), 1);
    assert_eq!(aliases(&joined.mapping, &moved.undo.added), ["PERSON_1"]);
    assert_eq!(moved.undo.added, [ann], "the name keeps its id");
    assert_eq!(text(&vault, &letter), "PERSON_1 wrote.");
    assert_eq!(restored_in(&vault, &joined.id, "PERSON_1"), "Ann Lee");
    assert_eq!(vault.projects().len(), 2);
    assert!(ids_in(&vault, Some(&project)).is_empty());
}

/// Review of #1145, round 2 (P2): a new Project's settings are written
/// with the move that makes it, and kept by the move's own write of it.
#[test]
fn a_new_projects_settings_come_with_the_move() {
    let folder = Folder::new();
    let vault = folder.open();
    let letter = new_document(&vault, None, "Letter", "Ann wrote.");
    let hint = ("Ann Le".to_string(), "Ann Lee".to_string());
    let moved = vault
        .move_document_to_new_project_with(
            &letter,
            NewProject {
                name: "Lee".into(),
                ..NewProject::default()
            },
            |project| {
                project.skip = vec!["money".into()];
                project.dismissed_hints = vec![hint.clone()];
            },
        )
        .unwrap();
    let joined = moved.project.unwrap();
    drop(vault);
    let stored = folder.open().project(&joined.id).unwrap();
    assert_eq!(stored.skip, ["money"]);
    assert_eq!(stored.dismissed_hints, [hint]);
    assert_eq!(stored, joined);
}

/// A document that cannot be written leaves it where it was, and the
/// Project it was joining as it was; a new Project made for it goes.
#[test]
#[cfg(unix)]
fn a_move_whose_document_cannot_be_written_changes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    let vault = folder.open();
    let (letter_project, letter) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Ann Lee"])],
        "Letter",
    );
    let (memo_project, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Bob Hart"])],
        "Memo",
    );
    let before = vault.project(&memo_project).unwrap();
    let dir = folder.root.join("docs").join(&letter);
    let mode =
        |mode| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o555);
    if std::fs::File::create(dir.join("probe")).is_ok() {
        mode(0o755);
        return; // Running as root: permissions do not apply.
    }
    let moved = vault.move_document(&letter, Some(&memo_project));
    let to_new = vault.move_document_to_new_project(
        &letter,
        NewProject {
            name: "New".into(),
            ..NewProject::default()
        },
    );
    mode(0o755);
    assert!(matches!(moved, Err(VaultError::Io(_))), "{moved:?}");
    assert!(matches!(to_new, Err(VaultError::Io(_))), "{to_new:?}");
    assert_eq!(text(&vault, &letter), "PERSON_1 wrote.");
    assert_eq!(
        vault.project(&memo_project).unwrap().mapping,
        before.mapping
    );
    assert_eq!(ids_in(&vault, Some(&letter_project)), [letter]);
    assert_eq!(vault.projects().len(), 2, "no new Project is left");
    drop(vault);
    assert_eq!(folder.open().projects().len(), 2);
}

/// A crash between the move's writes loses nothing: the document stays
/// where it was, in its old aliases, and moving it again finishes.
#[test]
fn a_crash_during_a_move_loses_nothing() {
    let folder = Folder::new();
    let (letter_project, letter, memo_project) = {
        let vault = folder.open();
        let (letter_project, letter) = saved(
            &vault,
            "PERSON_1 wrote to PERSON_2.",
            &[
                person("PERSON_1", &["Ann Lee"]),
                person("PERSON_2", &["Bob Hart"]),
            ],
            "Letter",
        );
        let (memo_project, _) = saved(
            &vault,
            "PERSON_1 met.",
            &[person("PERSON_1", &["Bob Hart"])],
            "Memo",
        );
        (letter_project, letter, memo_project)
    };
    // Before or after the Project joined is written, or before the
    // Document is: after the Document is written, the move has happened.
    let crashes = [
        (
            ObjectKind::Project,
            memo_project.clone(),
            Stage::BeforeRename,
        ),
        (
            ObjectKind::Project,
            memo_project.clone(),
            Stage::AfterRename,
        ),
        (ObjectKind::Document, letter.clone(), Stage::BeforeRename),
    ];
    for (kind, id, stage) in crashes {
        let armed = Arc::new(AtomicBool::new(true));
        let hook: FaultHook = Arc::new(move |step| {
            if (step.kind, step.id, step.stage) == (kind, id.as_str(), stage)
                && armed.swap(false, Ordering::SeqCst)
            {
                return Fault::Crash;
            }
            Fault::Continue
        });
        let vault = Vault::open_with_hook(&folder.root, &KEY, hook).unwrap();
        assert!(matches!(
            vault.move_document(&letter, Some(&memo_project)),
            Err(VaultError::Crashed)
        ));
        drop(vault);
        let vault = folder.open();
        assert_eq!(text(&vault, &letter), "PERSON_1 wrote to PERSON_2.");
        assert_eq!(
            ids_in(&vault, Some(&letter_project)),
            std::slice::from_ref(&letter)
        );
    }
    let vault = folder.open();
    let moved = vault.move_document(&letter, Some(&memo_project)).unwrap();
    assert_eq!(moved.document.markdown, "PERSON_3 wrote to PERSON_1.");
    assert_eq!(
        restored_in(&vault, &memo_project, "PERSON_3, PERSON_1."),
        "Ann Lee, Bob Hart."
    );
    assert_aliases_unique(&vault.project(&memo_project).unwrap().mapping);
}

// Unfiled.

/// An Unfiled document's own mapping follows it into a Project: its names
/// keep their ids there, and moving back gives it its mapping again.
#[test]
fn an_unfiled_documents_mapping_follows_it_into_a_project() {
    let folder = Folder::new();
    let vault = folder.open();
    let note = new_document(&vault, None, "Note", "PERSON_1 wrote to PERSON_2.");
    let local = mapping(&[
        person("PERSON_1", &["Ann Lee"]),
        person("PERSON_2", &["Bob Hart"]),
    ]);
    let note_doc = vault
        .update_document(&note, |d| d.mapping = local.clone())
        .unwrap();
    assert_eq!(note_doc.mapping, local);
    let (memo_project, _) = saved(
        &vault,
        "PERSON_1 met PERSON_2.",
        &[
            person("PERSON_1", &["Bob Hart"]),
            person("PERSON_2", &["Carl Diaz"]),
        ],
        "Memo",
    );
    let ann = local.identity_named("PERSON_1").unwrap().id.clone();
    let moved = vault.move_document(&note, Some(&memo_project)).unwrap();
    assert_eq!(moved.left, None);
    assert_eq!(moved.document.markdown, "PERSON_3 wrote to PERSON_1.");
    assert!(moved.document.mapping.is_empty());
    let joined = moved.project.clone().unwrap();
    assert_eq!(moved.undo.added, std::slice::from_ref(&ann));
    assert_eq!(joined.mapping.identity(&ann).unwrap().alias, "PERSON_3");
    assert_eq!(moved.undo.mapping, local);
    assert!(ids_in(&vault, None).is_empty());
    let back = vault.undo_move(&moved.undo).unwrap();
    assert_eq!(back.project, None);
    assert_eq!(back.document.markdown, "PERSON_1 wrote to PERSON_2.");
    // Its names, aliases and ids; Bob also answers to the Memo's Bob, so a
    // reply saved for it there still finds him.
    let memo_bob = joined
        .mapping
        .identity_named("PERSON_1")
        .unwrap()
        .id
        .clone();
    let mut expected = local.clone();
    expected.identities[1].folded = vec![memo_bob];
    assert_eq!(back.document.mapping, expected);
    assert_eq!(ids_in(&vault, None), std::slice::from_ref(&note));
    let memo_mapping = vault.project(&memo_project).unwrap().mapping;
    assert!(memo_mapping.identity(&ann).is_none(), "Ann goes with it");
    assert_eq!(back.left.unwrap().mapping, memo_mapping);
    drop(vault);
    assert_eq!(folder.open().document(&note).unwrap().mapping, expected);
}

/// A document moved out of a Project keeps, as its own mapping, the names
/// its text uses, with their ids; the Project keeps them all.
#[test]
fn a_document_moved_to_unfiled_keeps_the_names_it_uses() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, memo) = saved(
        &vault,
        "PERSON_1 met PERSON_2 and Carl Diaz.",
        &[
            person("PERSON_1", &["Bob Hart"]),
            person("PERSON_2", &["Ann Lee"]),
            person("PERSON_3", &["Carl Diaz"]),
            person("PERSON_4", &["Dan Roe"]),
        ],
        "Memo",
    );
    let before = vault.project(&project).unwrap().mapping;
    let moved = vault.move_document(&memo, None).unwrap();
    assert_eq!(moved.project, None);
    assert_eq!(moved.document.project, None);
    assert_eq!(
        moved.document.markdown,
        "PERSON_1 met PERSON_2 and Carl Diaz."
    );
    let local = &moved.document.mapping;
    let kept: Vec<_> = (local.identities.iter())
        .map(|i| (i.alias.as_str(), i.id.as_str()))
        .collect();
    let id = |alias| before.identity_named(alias).unwrap().id.as_str();
    assert_eq!(
        kept,
        [
            ("PERSON_1", id("PERSON_1")),
            ("PERSON_2", id("PERSON_2")),
            ("PERSON_3", id("PERSON_3")),
        ],
        "the names it uses, proposed ones too; no Dan"
    );
    assert!(local.identities.iter().all(|i| i.previous.is_empty()));
    assert_eq!(
        restored(local, "PERSON_2 and PERSON_1"),
        "Ann Lee and Bob Hart"
    );
    assert_eq!(
        moved.left.unwrap().mapping,
        before,
        "the Project keeps them"
    );
    assert_eq!(ids_in(&vault, None), std::slice::from_ref(&memo));
    let back = vault.undo_move(&moved.undo).unwrap();
    assert_eq!(back.document.project.as_deref(), Some(project.as_str()));
    assert!(back.document.mapping.is_empty());
    assert_eq!(
        back.document.markdown,
        "PERSON_1 met PERSON_2 and Carl Diaz."
    );
    assert_eq!(vault.project(&project).unwrap().mapping, before);
}

/// A wording a Document took off as Not a name, kept in the Project for
/// another Document, does not come back as a name when it moves.
#[test]
fn a_moved_document_leaves_its_not_a_name_wordings_off() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Alex Kim"])],
        "Lease",
    );
    let street = new_document(&vault, Some(&project), "Street", "Alex Kim Street is long.");
    let id = vault.project(&project).unwrap().mapping.identities[0]
        .id
        .clone();
    let pair = [(id, "Alex Kim".to_string())];
    vault
        .update_project(&project, |p| {
            p.mapping.drop_wordings(&pair, &street, |_| true)
        })
        .unwrap();
    let moved = vault.move_document(&street, None).unwrap();
    assert!(
        moved.document.mapping.is_empty(),
        "{:?}",
        moved.document.mapping
    );
    assert_eq!(moved.document.markdown, "Alex Kim Street is long.");
}

/// A Document that does not open may be in the Project, so moving back
/// keeps the names the move added.
#[test]
fn moving_back_keeps_added_names_while_a_document_does_not_open() {
    let folder = Folder::new();
    let vault = folder.open();
    let (_, letter) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Ann Lee"])],
        "Letter",
    );
    let (memo_project, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Bob Hart"])],
        "Memo",
    );
    let moved = vault.move_document(&letter, Some(&memo_project)).unwrap();
    let note = new_document(&vault, Some(&memo_project), "Note", "PERSON_2 called.");
    let file = folder.root.join("docs").join(&note).join("doc.enc");
    let mut bytes = std::fs::read(&file).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    std::fs::write(&file, bytes).unwrap();
    vault.undo_move(&moved.undo).unwrap();
    assert_eq!(restored_in(&vault, &memo_project, "PERSON_2"), "Ann Lee");
}

/// A crash part way through moving into a new Project leaves the document
/// where it was; at most the new Project stays, empty.
#[test]
fn a_crash_moving_into_a_new_project_loses_nothing() {
    let folder = Folder::new();
    let (project, letter) = {
        let vault = folder.open();
        saved(
            &vault,
            "PERSON_1 wrote.",
            &[person("PERSON_1", &["Ann Lee"])],
            "Letter",
        )
    };
    let hook: FaultHook = {
        let letter = letter.clone();
        Arc::new(move |step| {
            if step.kind == ObjectKind::Document && step.id == letter {
                return Fault::Crash;
            }
            Fault::Continue
        })
    };
    let vault = Vault::open_with_hook(&folder.root, &KEY, hook).unwrap();
    let new = NewProject {
        name: "New".into(),
        ..NewProject::default()
    };
    assert!(matches!(
        vault.move_document_to_new_project(&letter, new),
        Err(VaultError::Crashed)
    ));
    drop(vault);
    let vault = folder.open();
    assert_eq!(text(&vault, &letter), "PERSON_1 wrote.");
    assert_eq!(
        ids_in(&vault, Some(&project)),
        std::slice::from_ref(&letter)
    );
    for other in vault.projects().into_iter().filter(|p| p.id != project) {
        assert_eq!(other.name, "New");
        assert!(ids_in(&vault, Some(&other.id)).is_empty());
    }
}

// Deleting a Project.

/// A crash part way through deleting a Project keeps it with the
/// Documents not yet moved; deleting again finishes.
/// Review of #1145 (P1-2): a delete confirmed for some Documents deletes
/// nothing once another is filed in, and goes ahead with the ones asked
/// about.
#[test]
fn a_project_delete_goes_only_with_the_documents_it_asked_about() {
    let folder = Folder::new();
    let vault = folder.open();
    let names = [person("PERSON_1", &["Ann Lee"])];
    let (project, first) = saved(&vault, "PERSON_1 wrote.", &names, "Lease");
    let asked = vec![first.clone()];
    // Filed in while the question was up, as an import finishing would.
    let late = new_document(&vault, Some(&project), "Late", "PERSON_1 called.");
    let deleted = vault
        .delete_project_with(&project, ProjectDocuments::Delete, &asked)
        .unwrap();
    assert!(!deleted);
    assert!(vault.project(&project).is_ok());
    let mut both = vec![first.clone(), late.clone()];
    both.sort();
    assert_eq!(ids_in(&vault, Some(&project)), both);
    // Asked again about both: they go with it.
    assert!(
        vault
            .delete_project_with(&project, ProjectDocuments::Delete, &[late, first])
            .unwrap()
    );
    assert!(vault.projects().is_empty());
    assert!(ids_in(&vault, None).is_empty());
}

/// Review of #1145, round 2 (P1): an Unfiled delete goes only while every
/// document it asked about is still Unfiled; one moved into a Project
/// meanwhile stops it, and nothing is deleted.
#[test]
fn an_unfiled_delete_stops_when_a_document_moved_into_a_project() {
    let folder = Folder::new();
    let vault = folder.open();
    let first = new_document(&vault, None, "First", "Ann wrote.");
    let second = new_document(&vault, None, "Second", "Ben wrote.");
    let project = new_project(&vault, "Lease", &[]);
    let asked = vec![first.clone(), second.clone()];
    // Moved in while the question was up, as a folder sheet finishing would.
    vault.move_document(&second, Some(&project.id)).unwrap();
    assert!(!vault.delete_unfiled_documents(&asked).unwrap());
    assert_eq!(ids_in(&vault, None), vec![first.clone()]);
    assert_eq!(ids_in(&vault, Some(&project.id)), vec![second.clone()]);
    // Asked again about the one still Unfiled: it goes.
    assert!(
        vault
            .delete_unfiled_documents(std::slice::from_ref(&first))
            .unwrap()
    );
    assert!(ids_in(&vault, None).is_empty());
    assert!(vault.document(&first).is_err());
    assert_eq!(text(&vault, &second), "Ben wrote.");
}

#[test]
fn a_crash_deleting_a_project_is_finished_by_deleting_again() {
    let folder = Folder::new();
    let (project, documents) = {
        let vault = folder.open();
        let names = [person("PERSON_1", &["Ann Lee"])];
        let (project, first) = saved(&vault, "PERSON_1 wrote.", &names, "Lease");
        let second = new_document(&vault, Some(&project), "Second", "PERSON_1 called.");
        let mut documents = vec![first, second];
        documents.sort();
        (project, documents)
    };
    let writes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hook: FaultHook = {
        let writes = writes.clone();
        Arc::new(move |step| {
            let document = step.kind == ObjectKind::Document && step.stage == Stage::BeforeRename;
            if document && writes.fetch_add(1, Ordering::SeqCst) == 1 {
                return Fault::Crash;
            }
            Fault::Continue
        })
    };
    let vault = Vault::open_with_hook(&folder.root, &KEY, hook).unwrap();
    assert!(matches!(
        vault.delete_project(&project, ProjectDocuments::MoveToUnfiled),
        Err(VaultError::Crashed)
    ));
    drop(vault);
    let vault = folder.open();
    assert!(vault.project(&project).is_ok());
    assert_eq!(ids_in(&vault, Some(&project)).len(), 1);
    assert_eq!(ids_in(&vault, None).len(), 1);
    vault
        .delete_project(&project, ProjectDocuments::MoveToUnfiled)
        .unwrap();
    assert!(vault.projects().is_empty());
    assert_eq!(ids_in(&vault, None), documents);
    for document in &documents {
        let document = vault.document(document).unwrap();
        assert_eq!(restored(&document.mapping, "PERSON_1"), "Ann Lee");
    }
}

/// A Document that cannot be read for now may be in the Project: the
/// delete is refused and nothing goes.
#[test]
#[cfg(unix)]
fn a_document_unreadable_for_now_refuses_a_project_delete() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    let vault = folder.open();
    let (project, document) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Ann Lee"])],
        "Lease",
    );
    let file = folder.root.join("docs").join(&document).join("doc.enc");
    let mode =
        |mode| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    if std::fs::read(&file).is_ok() {
        mode(0o644);
        return; // Running as root: permissions do not apply.
    }
    let deleted = vault.delete_project(&project, ProjectDocuments::Delete);
    mode(0o644);
    assert!(matches!(deleted, Err(VaultError::Io(_))), "{deleted:?}");
    drop(vault);
    let vault = folder.open();
    assert!(vault.project(&project).is_ok());
    assert_eq!(ids_in(&vault, Some(&project)), [document]);
}

#[test]
fn deleting_a_project_moves_its_documents_to_unfiled_or_deletes_them() {
    let folder = Folder::new();
    let vault = folder.open();
    let (kept_project, brief) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[
            person("PERSON_1", &["Ann Lee"]),
            person("PERSON_2", &["Bob Hart"]),
        ],
        "Kept",
    );
    let notes = new_document(&vault, Some(&kept_project), "Notes", "No names.");
    let stale = vault.project(&kept_project).unwrap();
    vault
        .delete_project(&kept_project, ProjectDocuments::MoveToUnfiled)
        .unwrap();
    assert!(vault.projects().is_empty());
    assert!(matches!(
        vault.project(&kept_project),
        Err(VaultError::NotFound { .. })
    ));
    assert_eq!(vault.save_project(&stale).unwrap(), Saved::Skipped);
    let mut both = vec![brief.clone(), notes.clone()];
    both.sort();
    assert_eq!(ids_in(&vault, None), both);
    let brief_doc = vault.document(&brief).unwrap();
    assert_eq!(brief_doc.markdown, "PERSON_1 wrote.");
    assert_eq!(restored(&brief_doc.mapping, "PERSON_1"), "Ann Lee");
    assert_eq!(
        brief_doc.mapping.identities.len(),
        1,
        "only the names it uses"
    );
    assert!(vault.document(&notes).unwrap().mapping.is_empty());

    let (gone_project, gone) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Ann Lee"])],
        "Gone",
    );
    vault
        .delete_project(&gone_project, ProjectDocuments::Delete)
        .unwrap();
    assert!(matches!(
        vault.document(&gone),
        Err(VaultError::NotFound { .. })
    ));
    assert_eq!(ids_in(&vault, None), both);
    assert!(matches!(
        vault.delete_project(&gone_project, ProjectDocuments::Delete),
        Err(VaultError::NotFound { .. })
    ));
    drop(vault);
    let vault = folder.open();
    assert!(vault.projects().is_empty());
    assert_eq!(ids_in(&vault, None), both);
}

/// #1513: a review saved before its names were found again in a changed text
/// may hold names no mapping has, and the move clears it: the document moves
/// as not scanned, and cannot leave. One a newer mdoc saved stops the move,
/// and nothing changes.
#[test]
fn a_move_of_a_document_still_finding_its_names_is_not_scanned() {
    let folder = Folder::new();
    let vault = folder.open();
    let mut saved = serde_json::to_value(mdoc_pii::Review::default().save()).unwrap();
    let text = "Boris Ivanov signed.";
    for (awaits, title) in [(true, "Changed"), (false, "Found")] {
        saved["awaiting_discovery"] = awaits.into();
        let review: mdoc_pii::saved::SavedReview = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(review.awaits_discovery(), awaits);
        let document = new_document(&vault, None, title, text);
        vault
            .update_document(&document, |d| {
                d.review = Some(review);
                d.scanned = true;
                d.set_ready(true);
            })
            .unwrap();
        let project = new_project(&vault, title, &[]).id;
        let moved = vault.move_document(&document, Some(&project)).unwrap();
        assert_eq!(moved.document.scanned, !awaits, "{title}");
        assert!(vault.text_for_ai(&document).is_err());
    }
    saved["awaiting_discovery"] = true.into();
    saved["format"] = 9999.into();
    let project = new_project(&vault, "Newer", &[]).id;
    let newer = new_document(&vault, None, "Newer", text);
    let review = serde_json::from_value(saved).unwrap();
    (vault.update_document(&newer, |d| d.review = Some(review))).unwrap();
    assert!(vault.move_document(&newer, Some(&project)).is_err());
    let stored = vault.document(&newer).unwrap();
    assert!(stored.review.is_some() && stored.project.is_none());
    // Review of #1580 on aba3ab09, finding 3: a closed member whose saved
    // review loses a name its Project forgot is still finding its names,
    // and moves as not scanned.
    let text = "PERSON_1 met PERSON_2.";
    let from = new_project(
        &vault,
        "From",
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
        ],
    )
    .id;
    let names = vault.project(&from).unwrap().mapping.exported();
    let memo = closed_member(&vault, &from, text, &names);
    vault
        .update_document(&memo, |d| {
            let mut json = serde_json::to_value(d.review.take().unwrap()).unwrap();
            json["awaiting_discovery"] = true.into();
            d.review = Some(serde_json::from_value(json).unwrap());
            d.scanned = true;
            d.set_ready(true);
        })
        .unwrap();
    (vault.update_project(&from, |p| assert!(p.forget_identity(&names[0].id)))).unwrap();
    let read = vault.document(&memo).unwrap().review.unwrap();
    assert!(read.awaits_discovery(), "the scrub keeps it finding");
    let to = new_project(&vault, "To", &[]).id;
    let moved = vault.move_document(&memo, Some(&to)).unwrap();
    assert!(!moved.document.scanned);
}

/// #1518, not fixed: a name only such a review has is lost, and a later scan
/// that misses it makes the document Ready.
#[test]
#[ignore = "#1518"]
fn a_move_loses_no_name_only_a_review_still_finding_has() {
    let folder = Folder::new();
    let vault = folder.open();
    let text = "Boris Ivanov signed.";
    let mut review = mdoc_pii::Review::default();
    review.refresh(text);
    review.add_manual(text, 0..12, Category::Person).unwrap();
    let mut saved = serde_json::to_value(review.save()).unwrap();
    saved["awaiting_discovery"] = true.into();
    let document = new_document(&vault, None, "Letter", text);
    let review = serde_json::from_value(saved).unwrap();
    (vault.update_document(&document, |d| d.review = Some(review))).unwrap();
    let project = new_project(&vault, "Matter", &[]).id;
    if vault.move_document(&document, Some(&project)).is_ok() {
        vault
            .update_document(&document, |d| {
                d.scanned = true;
                d.set_ready(true);
            })
            .unwrap();
        assert!(vault.text_for_ai(&document).is_err());
    }
}

/// A document whose review holds two forms of one name under one alias,
/// replaced: its text and its saved review.
fn reviewed(text: &str, forms: &[&str]) -> (String, mdoc_pii::saved::SavedReview) {
    let mut review = mdoc_pii::Review::default();
    review.refresh(text);
    let mut ids = Vec::new();
    for form in forms {
        let at = text.find(form).unwrap();
        let group = review
            .add_manual(text, at..at + form.len(), Category::Person)
            .unwrap();
        ids.push(review.variant_identity(group).unwrap());
    }
    for from in &ids[1..] {
        review.merge_identity(*from, ids[0]).unwrap();
    }
    let plans = review.pending_plans(text, &Default::default()).unwrap();
    let replaced = review.rewrite(text, &plans, 0);
    review.refresh(&replaced);
    (replaced, review.save())
}

/// A move keeps a document's saved review, renumbered with its text: moved
/// into a Project and back, every occurrence restores as it was written,
/// with no new scan, though Ready is cleared.
#[test]
fn a_move_keeps_the_documents_saved_review() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Ann Lee"])],
        "Brief",
    );
    let (text, review) = reviewed("Peter Jackson met Peter.", &["Peter Jackson", "Peter"]);
    assert_eq!(text, "PERSON_1 met PERSON_1.");
    let memo = new_document(&vault, None, "Memo", &text);
    vault
        .update_document(&memo, |d| {
            d.review = Some(review.clone());
            d.scanned = true;
            d.set_ready(true);
            d.mapping.merge(
                &mdoc_pii::Review::restore(review.clone(), &text, 0)
                    .unwrap()
                    .export_identities(),
            );
        })
        .unwrap();
    let as_written = |vault: &Vault| {
        let stored = vault.document(&memo).unwrap();
        let review =
            mdoc_pii::Review::restore(stored.review.clone().unwrap(), &stored.markdown, 0).unwrap();
        // Each applied occurrence back to the wording it replaced.
        let mut text = stored.markdown.clone();
        for applied in review.applied().iter().rev() {
            text.replace_range(applied.range.clone(), applied.step.original());
        }
        (text, stored)
    };
    let moved = vault.move_document(&memo, Some(&project)).unwrap();
    assert_eq!(moved.document.markdown, "PERSON_2 met PERSON_2.");
    let (restored, stored) = as_written(&vault);
    assert_eq!(restored, "Peter Jackson met Peter.");
    assert!(stored.scanned, "no new scan");
    assert!(stored.ready_fingerprint.is_none(), "Ready is cleared");
    vault.move_document(&memo, None).unwrap();
    let (restored, _) = as_written(&vault);
    assert_eq!(restored, "Peter Jackson met Peter.");
}

/// A wording two of a Project's identities hold joins neither as a document
/// moves in: it stays a name of its own, proposed under its own alias.
#[test]
fn a_wording_two_identities_hold_joins_neither() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = saved(
        &vault,
        "PERSON_1 met PERSON_2.",
        &[
            person("PERSON_1", &["J. L. Penrow", "Penrow"]),
            person("PERSON_2", &["M. K. Penrow", "Penrow"]),
        ],
        "Brief",
    );
    let (text, review) = reviewed("Penrow signed.", &["Penrow"]);
    let memo = new_document(&vault, None, "Memo", &text);
    vault
        .update_document(&memo, |d| {
            d.review = Some(review.clone());
            d.mapping.merge(
                &mdoc_pii::Review::restore(review.clone(), &text, 0)
                    .unwrap()
                    .export_identities(),
            );
        })
        .unwrap();
    let moved = vault.move_document(&memo, Some(&project)).unwrap();
    assert_eq!(moved.document.markdown, "PERSON_3 signed.");
    let mapping = vault.project(&project).unwrap().mapping;
    assert_eq!(
        mapping.identity_named("PERSON_3").unwrap().originals,
        ["Penrow"]
    );
    assert_eq!(mapping.identities.len(), 3);
}

/// A Project member as a save leaves it: its review seeded with the
/// Project's names and the occurrences of `replace` replaced. Its text,
/// written into a new member called `title`.
fn member(vault: &Vault, project: &str, text: &str, replace: &[&str], title: &str) -> String {
    let mapping = vault.project(project).unwrap().mapping;
    let mut review = mdoc_pii::Review::default();
    review.seed(&mapping.exported(), text);
    let plans: Vec<_> = (review.pending_plans(text, &Default::default()).unwrap())
        .into_iter()
        .filter(|plan| replace.contains(&&text[plan.range.clone()]))
        .collect();
    let replaced = review.rewrite(text, &plans, 0);
    review.refresh(&replaced);
    let document = new_document(vault, Some(project), title, &replaced);
    vault
        .update_document(&document, |d| {
            d.review = Some(review.save());
            d.scanned = true;
        })
        .unwrap();
    document
}

/// The moved document's saved review.
fn moved_review(vault: &Vault, document: &str) -> (mdoc_vault::Document, mdoc_pii::Review) {
    let stored = vault.document(document).unwrap();
    let review =
        mdoc_pii::Review::restore(stored.review.clone().unwrap(), &stored.markdown, 0).unwrap();
    (stored, review)
}

/// Review of #1531: a move proposes a wording its old Project learned
/// since the save, though the document replaced another wording of that
/// name already, and carries it into its new mapping.
#[test]
fn a_move_proposes_a_wording_its_project_learned_since() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Jane Smith"])],
        "Brief",
    );
    let memo = member(
        &vault,
        &project,
        "Jane Smith met Janet Williams.",
        &["Jane Smith"],
        "Memo",
    );
    assert_eq!(text(&vault, &memo), "PERSON_1 met Janet Williams.");
    // Another member links Janet Williams to Jane.
    vault
        .update_project(&project, |p| {
            p.mapping.identities[0]
                .originals
                .push("Janet Williams".into());
        })
        .unwrap();
    vault.move_document(&memo, None).unwrap();
    let (stored, review) = moved_review(&vault, &memo);
    let proposed: Vec<_> = (review.candidates().iter())
        .map(|c| &stored.markdown[c.range.clone()])
        .collect();
    assert_eq!(proposed, ["Janet Williams"]);
    let jane = stored.mapping.identity_named("PERSON_1").unwrap();
    assert!(jane.originals.contains(&"Janet Williams".to_string()));
}

/// Review of #1531: an identity the old Project forgot since the save does
/// not come back with a move.
#[test]
fn a_move_does_not_bring_back_a_forgotten_identity() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = saved(
        &vault,
        "PERSON_1 met PERSON_2.",
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
        ],
        "Brief",
    );
    let memo = member(
        &vault,
        &project,
        "Anna Petrova met Boris Ivanov.",
        &["Anna Petrova", "Boris Ivanov"],
        "Memo",
    );
    vault
        .update_project(&project, |p| {
            let anna = p.mapping.identity_named("PERSON_1").unwrap().id.clone();
            assert!(p.forget_identity(&anna));
        })
        .unwrap();
    vault.move_document(&memo, None).unwrap();
    let (stored, review) = moved_review(&vault, &memo);
    assert!(
        !(stored.mapping.exported().iter())
            .any(|e| e.originals.iter().any(|o| &**o == "Anna Petrova")),
        "Anna stays forgotten"
    );
    assert!(
        review
            .applied()
            .iter()
            .all(|a| a.step.original() != "Anna Petrova")
    );
    assert_eq!(restored(&stored.mapping, "PERSON_2."), "Boris Ivanov.");
}

/// Review of #1531: an alias pasted into the text as a plain token means
/// whom it meant in the old Project, so a move renumbers it with the
/// occurrence it was copied from.
#[test]
fn a_pasted_alias_moves_with_the_name_it_meant() {
    let folder = Folder::new();
    let vault = folder.open();
    let (from, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Alice Moore"])],
        "Brief",
    );
    let memo = member(
        &vault,
        &from,
        "Alice Moore wrote. PERSON_1 agreed.",
        &["Alice Moore"],
        "Memo",
    );
    assert_eq!(text(&vault, &memo), "PERSON_1 wrote. PERSON_1 agreed.");
    let (to, _) = saved(
        &vault,
        "PERSON_1 sued.",
        &[person("PERSON_1", &["Bob Stone"])],
        "Lease",
    );
    let moved = vault.move_document(&memo, Some(&to)).unwrap();
    assert_eq!(moved.document.markdown, "PERSON_2 wrote. PERSON_2 agreed.");
    assert_eq!(
        restored_in(&vault, &to, &moved.document.markdown),
        "Alice Moore wrote. Alice Moore agreed."
    );
}

/// A mark taken back (#1451) is noted by its own (identity, wording) pair
/// and stays in the mapping; another wording of its identity that is Not a
/// name goes, and so does the same one once it is Not a name itself.
#[test]
fn a_mark_taken_back_is_left_off_by_its_own_pair() {
    let document = "a".repeat(32);
    let pair = |id: &str, wording: &str| (id.to_string(), wording.to_string());
    let mut mapping = mapping(&[with_id(person("PERSON_1", &["ACME", "acme"]), "PERSON_1")]);
    let cancelled = [pair("PERSON_1", "acme")];
    let none = Default::default();
    let bound = Some(&none);
    mapping.leave_off(
        &[pair("PERSON_1", "ACME")],
        &cancelled,
        &[],
        bound,
        &document,
    );
    assert_eq!(mapping.identities[0].originals, ["acme"]);
    assert_eq!(mapping.not_names_of(&document), [pair("PERSON_1", "acme")]);
    // Reopened without its review, the document calls it Not a name: it
    // stays, as a reply may be bound to it since.
    mapping.leave_off(&[pair("PERSON_1", "acme")], &[], &[], None, &document);
    assert_eq!(mapping.identities[0].originals, ["acme"]);
    assert_eq!(mapping.not_names_of(&document), [pair("PERSON_1", "acme")]);
    // Bound by a reply, or not known not to be, it is not left off.
    let ids = mapping.identities[0].ids().cloned().collect();
    for bound in [Some(&ids), None] {
        mapping.leave_off(&[], &cancelled, &[], bound, &document);
        assert!(mapping.not_names.is_empty());
        assert_eq!(mapping.identities[0].originals, ["acme"]);
    }
    // Known again: no longer left off, and a Not a name of it then goes.
    mapping.leave_off(&[], &cancelled, &[], bound, &document);
    let known = mapping.exported();
    mapping.leave_off(&[], &[], &known, bound, &document);
    assert!(mapping.not_names.is_empty());
    mapping.leave_off(
        &[pair("PERSON_1", "acme")],
        &cancelled,
        &[],
        bound,
        &document,
    );
    assert!(mapping.identities[0].originals.is_empty());
    assert!(mapping.not_names.is_empty());
}

/// Review of #1528, round 2: a mark taken back is noted under its own
/// identity by id, never under another that holds the same wording.
#[test]
fn a_mark_taken_back_is_noted_under_its_identity_only() {
    let document = "a".repeat(32);
    let pair = |id: &str, wording: &str| (id.to_string(), wording.to_string());
    let mut mapping = mapping(&[
        with_id(person("PERSON_1", &["J. L. Penrow", "Penrow"]), "a"),
        with_id(person("PERSON_2", &["M. K. Penrow", "Penrow"]), "b"),
    ]);
    let none = Default::default();
    mapping.leave_off(&[], &[pair("a", "Penrow")], &[], Some(&none), &document);
    assert_eq!(mapping.not_names_of(&document), [pair("a", "Penrow")]);
}

/// A review v0.4.0 saved: format 1, its identities without ids.
fn as_v0_4_0(review: &mdoc_pii::saved::SavedReview) -> mdoc_pii::saved::SavedReview {
    let mut json = serde_json::to_value(review).unwrap();
    json["format"] = 1.into();
    fn strip(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                map.remove("key");
                map.remove("absorbed");
                map.values_mut().for_each(strip);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut json);
    let old: mdoc_pii::saved::SavedReview = serde_json::from_value(json).unwrap();
    assert!(old.lacks_keys());
    old
}

/// A Vault v0.4.0 wrote opens with its saved reviews intact: each identity
/// takes the id of its mapping's identity its alias names, once, as the
/// document is read, and a name the mapping never knew gets an id of its
/// own.
/// Review of #1528, round 2, finding 3: a v0.4.0 review whose names were
/// merged in the Project before it was read gives each its own id: the
/// merged name's alias still names its own record. With a merge v0.4.0
/// stored (its alias poured into the other), the identity whose alias is
/// the record's alias now takes the id, never the merged one.
#[test]
fn a_v0_4_0_review_read_after_a_merge_keeps_each_name_its_id() {
    for v0_4_0_merge in [false, true] {
        let folder = Folder::new();
        let vault = folder.open();
        let names = [
            with_id(person("PERSON_1", &["Anna Petrova"]), "a"),
            with_id(person("PERSON_2", &["Boris Ivanov"]), "b"),
        ];
        let text = "PERSON_1 met PERSON_2.";
        let (project, document) = saved(&vault, text, &names, "Lease");
        let mut review = mdoc_pii::Review::default();
        review.refresh(text);
        let exported = mapping(&names).exported();
        let seeded = review.seed(&exported, text);
        review.relink(text, &exported, &seeded, 0);
        let old = as_v0_4_0(&review.save());
        vault
            .update_project(&project, |p| {
                if v0_4_0_merge {
                    let b = &mut p.mapping.identities[1];
                    b.previous.push("PERSON_1".into());
                    b.originals.push("Anna Petrova".into());
                    b.folded.push("a".into());
                    p.mapping.identities.remove(0);
                } else {
                    let mut merged =
                        with_id(person("PERSON_2", &["Boris Ivanov", "Anna Petrova"]), "b");
                    merged.absorbed = vec!["a".into()];
                    p.mapping
                        .fold_document(&[merged], &[(names[0].clone(), "b".into())], None);
                }
            })
            .unwrap();
        vault
            .update_document(&document, |d| d.review = Some(old.clone()))
            .unwrap();
        drop(vault);
        let vault = folder.open();
        let reopened = vault.document(&document).unwrap().review.unwrap();
        let restored = mdoc_pii::Review::restore(reopened, text, 0).unwrap();
        let exported = restored.export_identities();
        let key = |alias: &str| {
            exported
                .iter()
                .find(|e| e.alias == alias)
                .unwrap()
                .id
                .clone()
        };
        assert_eq!(key("PERSON_2"), "b", "{v0_4_0_merge}");
        match v0_4_0_merge {
            false => assert_eq!(key("PERSON_1"), "a"),
            // A merge v0.4.0 stored: the merged name takes the id folded
            // into the survivor, so it follows the merge.
            true => assert_eq!(key("PERSON_1"), "a"),
        }
        // Review of #1542, round 3, finding 9: its first save after the
        // upgrade follows the merge; the Project shows no second row.
        let mut mapping = vault.project(&project).unwrap().mapping;
        mapping.merge_from(&exported, Some(&document));
        assert_eq!(mapping.exported().len(), 1, "{v0_4_0_merge}: {mapping:?}");
    }
}

#[test]
fn a_review_saved_by_v0_4_0_opens_with_its_mappings_ids() {
    let folder = Folder::new();
    let vault = folder.open();
    let names = [
        person("PERSON_1", &["Anna Petrova"]),
        person("PERSON_2", &["Boris Ivanov"]),
    ];
    let text = "PERSON_1 met PERSON_2 and Clara Moss.";
    let (project, document) = saved(&vault, text, &names, "Lease");
    let mut unfiled_names = Mapping::default();
    unfiled_names.merge(&[person("PERSON_1", &["Dmitry Orlov"])]);
    let unfiled = new_document(&vault, None, "Note", "PERSON_1 wrote.");
    let mapping = vault.project(&project).unwrap().mapping;
    let review = |mapping: &Mapping, text: &str| {
        let mut review = mdoc_pii::Review::default();
        review.refresh(text);
        let exported = mapping.exported();
        let seeded = review.seed(&exported, text);
        review.relink(text, &exported, &seeded, 0);
        review.save()
    };
    // Clara Moss: a name its review knew that the Project never took in.
    let mut known = mapping.clone();
    known.merge(&[person("PERSON_3", &["Clara Moss"])]);
    let saved_now = review(&known, text);
    let old = as_v0_4_0(&saved_now);
    let old_unfiled = as_v0_4_0(&review(&unfiled_names, "PERSON_1 wrote."));
    vault
        .update_document(&document, |d| d.review = Some(old.clone()))
        .unwrap();
    vault
        .update_document(&unfiled, |d| {
            d.mapping = unfiled_names.clone();
            d.review = Some(old_unfiled.clone());
        })
        .unwrap();
    drop(vault);

    let vault = folder.open();
    let reopened = vault.document(&document).unwrap().review.unwrap();
    assert!(!reopened.lacks_keys());
    let restored = mdoc_pii::Review::restore(reopened, text, 0).unwrap();
    let exported = restored.export_identities();
    for alias in ["PERSON_1", "PERSON_2"] {
        let identity = exported.iter().find(|e| e.alias == alias).unwrap();
        assert_eq!(
            identity.id,
            mapping.identity_named(alias).unwrap().id,
            "{alias}"
        );
    }
    assert_eq!(restored.applied().len(), 2, "its replacements are intact");
    let clara = (restored.variants().iter())
        .find(|v| v.original.as_ref() == "Clara Moss")
        .and_then(|v| restored.identity(v.identity))
        .unwrap();
    assert!(is_id(&clara.key) && mapping.identity(&clara.key).is_none());
    // Read again before any save: the same ids, Clara's included.
    let again = vault.document(&document).unwrap().review.unwrap();
    let again = mdoc_pii::Review::restore(again, text, 0).unwrap();
    assert_eq!(again.export_identities(), restored.export_identities());
    let note = vault.document(&unfiled).unwrap();
    let restored = mdoc_pii::Review::restore(note.review.unwrap(), "PERSON_1 wrote.", 0).unwrap();
    assert_eq!(
        restored.export_identities()[0].id,
        note.mapping.identities[0].id
    );
}

/// A mapping with A (`a`, Ann Lee) merged into B (`b`, Bob Hart), as the
/// merging document's save leaves it.
fn a_merged_into_b() -> Mapping {
    let mut mapping = mapping(&[
        with_id(person("PERSON_1", &["Ann Lee"]), "a"),
        with_id(person("PERSON_2", &["Bob Hart"]), "b"),
    ]);
    let own = with_id(person("PERSON_1", &["Ann Lee"]), "a");
    let mut merged = with_id(person("PERSON_2", &["Bob Hart", "Ann Lee"]), "b");
    merged.previous = vec!["PERSON_1".into()];
    merged.absorbed = vec!["a".into()];
    mapping.fold_document(&[merged], &[(own, "b".into())], None);
    mapping
}

/// Review of #1542, round 3, finding 1: the merge target's last wording
/// taken off as Not a name leaves the group shown, and checked, with the
/// wording a merged identity still has.
#[test]
fn a_group_whose_target_lost_its_wordings_still_shows() {
    let mut mapping = a_merged_into_b();
    let document = "d".repeat(32);
    mapping.drop_wordings(&[("b".into(), "Bob Hart".into())], &document, |_| false);
    let shown = mapping.exported();
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert_eq!(&*shown[0].originals[0], "Ann Lee");
    assert_eq!(restored(&mapping, "PERSON_2."), "Ann Lee.");
}

/// Review of #1542, round 3, finding 6: Not a name of a merged identity's
/// wording asks whether the group's alias is in use elsewhere, and keeps
/// the wording when it is.
#[test]
fn not_a_name_of_a_linked_wording_asks_by_the_groups_alias() {
    let mut mapping = a_merged_into_b();
    let document = "d".repeat(32);
    mapping.drop_wordings(&[("b".into(), "Ann Lee".into())], &document, |identity| {
        identity.alias == "PERSON_2"
    });
    assert_eq!(mapping.identity("a").unwrap().originals, ["Ann Lee"]);
    assert_eq!(
        mapping.not_names_of(&document),
        [("b".to_string(), "Ann Lee".to_string())]
    );
}

/// Three names saved, then merged in a chain before the next save, as
/// `first` into `second` and `second` into `third` (indices into Ann, Bob,
/// Cy): a Project with their mapping and the document's review.
fn chain(first: usize, second: usize, third: usize) -> (Folder, String, [String; 3]) {
    let folder = Folder::new();
    let vault = folder.open();
    let text = "Ann Lee, Bob Hart and Cy Moss.";
    let mut review = mdoc_pii::Review::default();
    review.refresh(text);
    let ids: Vec<u64> = ["Ann Lee", "Bob Hart", "Cy Moss"]
        .iter()
        .map(|name| {
            let at = text.find(name).unwrap();
            let group = review
                .add_manual(text, at..at + name.len(), Category::Person)
                .unwrap();
            review.variant_identity(group).unwrap()
        })
        .collect();
    let keys: Vec<String> = (ids.iter())
        .map(|id| review.identity(*id).unwrap().key.clone())
        .collect();
    let project = new_project(&vault, "Chain", &review.export_identities());
    review.merge_identity(ids[first], ids[second]).unwrap();
    review.merge_identity(ids[second], ids[third]).unwrap();
    let (exported, merges) = (review.export_identities(), review.unsent_merge_ops());
    vault
        .update_project(&project.id, |p| {
            p.mapping.fold_document(&exported, &merges, None);
        })
        .unwrap();
    drop(vault);
    (
        folder,
        project.id,
        [keys[0].clone(), keys[1].clone(), keys[2].clone()],
    )
}

/// Review of #1542, round 3, finding 2 and the Decision 16 line: two
/// merges in one save link both, each identity keeping its own wordings,
/// in either order; Forget of the last forgets all three.
#[test]
fn two_merges_in_one_save_link_both() {
    for (first, second, third) in [(0, 1, 2), (1, 2, 0)] {
        let (folder, project, keys) = chain(first, second, third);
        let vault = folder.open();
        let mapping = vault.project(&project).unwrap().mapping;
        let names = ["Ann Lee", "Bob Hart", "Cy Moss"];
        for at in [first, second] {
            let identity = mapping.identity(&keys[at]).unwrap();
            assert_eq!(identity.originals, [names[at]], "{mapping:?}");
            assert_eq!(mapping.bound(&keys[at]).unwrap().id, keys[third]);
        }
        let end = mapping.identity(&keys[third]).unwrap();
        assert_eq!(end.originals, [names[third]], "{mapping:?}");
        assert_eq!(mapping.exported().len(), 1);
        let stored = vault
            .update_project(&project, |p| {
                assert!(p.forget_identity(&keys[third]));
            })
            .unwrap();
        let known: Vec<_> = (stored.mapping.identities.iter())
            .flat_map(|i| i.originals.clone())
            .collect();
        assert!(known.is_empty(), "{known:?}");
    }
}

/// A document moving in keeps no alias the destination ever gave, a gap
/// left by an undone mark included.
#[test]
fn a_move_fills_no_gap_the_destination_gave() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = saved(
        &vault,
        "PERSON_2 wrote.",
        &[person("PERSON_2", &["Bob Hart"])],
        "Lease",
    );
    vault
        .update_project(&project, |p| p.mapping.keep_given(&[(Category::Person, 2)]))
        .unwrap();
    let memo = new_document(&vault, None, "Memo", "PERSON_1 wrote.");
    vault
        .update_document(&memo, |d| {
            d.mapping.merge(&[person("PERSON_1", &["Clara Moss"])])
        })
        .unwrap();
    let moved = vault.move_document(&memo, Some(&project)).unwrap();
    assert_eq!(moved.document.markdown, "PERSON_3 wrote.");
}

/// Review of #1529, round 2, finding 1: a custom alias spelled like a huge
/// generated one lists no numbers on a move, and hides no number a mark
/// was given: numbering and its record read aliases the same way.
#[test]
fn a_huge_custom_alias_hides_no_number_given() {
    use mdoc_pii::numbering::Numbering;
    let folder = Folder::new();
    let vault = folder.open();
    let mut huge = person("PERSON_1000000000", &["Bob Hart"]);
    huge.custom = true;
    let (project, _) = saved(&vault, "PERSON_1000000000 wrote.", &[huge], "Lease");
    let stored = vault
        .update_project(&project, |p| p.mapping.keep_given(&[(Category::Person, 1)]))
        .unwrap();
    let none = |_: &str| false;
    assert_ne!(
        stored.mapping.numbers(0).next(Category::Person, &none),
        "PERSON_1"
    );
    let memo = new_document(&vault, None, "Memo", "PERSON_1 wrote.");
    vault
        .update_document(&memo, |d| {
            d.mapping.merge(&[person("PERSON_1", &["Clara Moss"])])
        })
        .unwrap();
    let moved = vault.move_document(&memo, Some(&project)).unwrap();
    assert_eq!(moved.document.markdown, "PERSON_2 wrote.");
}

/// Review of #1529, round 2, finding 3: a move's Undo that drops the
/// identity it brought keeps the number the move gave it, after a restart
/// too.
#[test]
fn a_move_undone_keeps_the_number_it_gave() {
    use mdoc_pii::numbering::Numbering;
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Ann Lee"])],
        "Lease",
    );
    let memo = new_document(&vault, None, "Memo", "PERSON_1 paid.");
    vault
        .update_document(&memo, |d| {
            d.mapping.merge(&[person("PERSON_1", &["Bob Hart"])])
        })
        .unwrap();
    let moved = vault.move_document(&memo, Some(&project)).unwrap();
    assert_eq!(moved.document.markdown, "PERSON_2 paid.");
    vault.undo_move(&moved.undo).unwrap();
    drop(vault);
    let vault = folder.open();
    let mapping = vault.project(&project).unwrap().mapping;
    assert!(mapping.identities.iter().all(|i| i.alias != "PERSON_2"));
    let none = |_: &str| false;
    assert_eq!(mapping.numbers(0).next(Category::Person, &none), "PERSON_3");
}

/// The moved document's text with each applied occurrence back to the
/// wording it replaced.
fn as_written(vault: &Vault, document: &str) -> String {
    let (stored, review) = moved_review(vault, document);
    let mut text = stored.markdown.clone();
    for applied in review.applied().iter().rev() {
        text.replace_range(applied.range.clone(), applied.step.original());
    }
    text
}

/// Review of #1531, round 2, finding 2: a merge another member made in the
/// old Project while the document was closed survives its move: both
/// occurrences share the survivor's alias and restore as written.
#[test]
fn a_move_keeps_a_merge_its_old_project_made() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = saved(
        &vault,
        "PERSON_1 met PERSON_2.",
        &[
            person("PERSON_1", &["Peter Jackson"]),
            person("PERSON_2", &["Peter"]),
        ],
        "Brief",
    );
    let memo = member(
        &vault,
        &project,
        "Peter Jackson met Peter.",
        &["Peter Jackson", "Peter"],
        "Memo",
    );
    assert_eq!(text(&vault, &memo), "PERSON_1 met PERSON_2.");
    vault
        .update_project(&project, |p| {
            let id = |alias: &str| p.mapping.identity_named(alias).unwrap().id.clone();
            let (a, b) = (id("PERSON_1"), id("PERSON_2"));
            let own = with_id(person("PERSON_2", &["Peter"]), &b);
            let mut merged = with_id(person("PERSON_1", &["Peter Jackson", "Peter"]), &a);
            merged.previous = vec!["PERSON_2".into()];
            merged.absorbed = vec![b.clone()];
            p.mapping.fold_document(&[merged], &[(own, a)], None);
        })
        .unwrap();
    let moved = vault.move_document(&memo, None).unwrap();
    assert_eq!(moved.document.markdown, "PERSON_1 met PERSON_1.");
    assert_eq!(as_written(&vault, &memo), "Peter Jackson met Peter.");
    assert_eq!(moved.document.mapping.exported().len(), 1);
}

/// Review of #1531, round 2, finding 4: a wording two of the joined
/// Project's identities hold is proposed under neither, though the
/// document's name matched one of them by its full wording; one only that
/// name holds is proposed for it.
#[test]
fn a_shared_wording_is_proposed_under_neither_holder() {
    let folder = Folder::new();
    let vault = folder.open();
    let proposed_for = |vault: &Vault, memo: &str, project: &str| {
        let (stored, review) = moved_review(vault, memo);
        let mapping = vault.project(project).unwrap().mapping;
        (review.candidates().iter())
            .filter(|c| &stored.markdown[c.range.clone()] == "Penrow")
            .map(|c| {
                let id = review.variant_identity(c.variant).unwrap();
                let key = review.identity(id).unwrap().key.clone();
                mapping.identity(&key).map(|i| i.alias.clone())
            })
            .collect::<Vec<_>>()
    };
    let memo_in = |vault: &Vault| {
        // J. L. Penrow replaced; the plain Penrow left in the text.
        let source = "J. L. Penrow signed. Penrow left.";
        let mut review = mdoc_pii::Review::default();
        review.refresh(source);
        review.add_manual(source, 0..12, Category::Person).unwrap();
        let plans: Vec<_> = (review.pending_plans(source, &Default::default()).unwrap())
            .into_iter()
            .filter(|plan| plan.range == (0..12))
            .collect();
        let text = review.rewrite(source, &plans, 0);
        review.refresh(&text);
        assert_eq!(text, "PERSON_1 signed. Penrow left.");
        let review = review.save();
        let memo = new_document(vault, None, "Memo", &text);
        vault
            .update_document(&memo, |d| {
                d.review = Some(review.clone());
                d.mapping.merge(
                    &mdoc_pii::Review::restore(review.clone(), &text, 0)
                        .unwrap()
                        .export_identities(),
                );
            })
            .unwrap();
        memo
    };
    let (both, _) = saved(
        &vault,
        "PERSON_1 met PERSON_2.",
        &[
            person("PERSON_1", &["J. L. Penrow", "Penrow"]),
            person("PERSON_2", &["M. K. Penrow", "Penrow"]),
        ],
        "Brief",
    );
    let memo = memo_in(&vault);
    vault.move_document(&memo, Some(&both)).unwrap();
    let proposed = proposed_for(&vault, &memo, &both);
    assert_eq!(proposed.len(), 1, "Penrow is proposed");
    assert!(
        (proposed.iter())
            .all(|alias| alias.as_deref() != Some("PERSON_1")
                && alias.as_deref() != Some("PERSON_2")),
        "{proposed:?}"
    );
    let (sole, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["J. L. Penrow", "Penrow"])],
        "Lease",
    );
    let memo = memo_in(&vault);
    vault.move_document(&memo, Some(&sole)).unwrap();
    assert_eq!(
        proposed_for(&vault, &memo, &sole),
        [Some("PERSON_1".to_string())]
    );
}

fn reply(vault: &Vault, owner: mdoc_vault::ReplyOwner, markdown: &str) -> String {
    vault
        .save_reply(mdoc_vault::NewReply {
            owner,
            title: "Reply".into(),
            source_app: Some("Claude".into()),
            markdown: markdown.into(),
        })
        .unwrap()
        .id
}

/// Review of #1542, round 3, finding 4: a move keeps the name a merged
/// group restores as: a reply bound to it restores the same wording after
/// the member that holds both names moves.
#[test]
fn a_move_keeps_the_name_a_merged_group_restores_as() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = saved(
        &vault,
        "PERSON_1 met PERSON_2.",
        &[
            person("PERSON_1", &["Alexandria Stone"]),
            person("PERSON_2", &["Robin Fox"]),
        ],
        "Brief",
    );
    let memo = member(
        &vault,
        &project,
        "Alexandria Stone met Robin Fox.",
        &["Alexandria Stone", "Robin Fox"],
        "Memo",
    );
    vault
        .update_project(&project, |p| {
            let id = |alias: &str| p.mapping.identity_named(alias).unwrap().id.clone();
            let (a, r) = (id("PERSON_1"), id("PERSON_2"));
            let own = with_id(person("PERSON_1", &["Alexandria Stone"]), &a);
            let mut merged = with_id(person("PERSON_2", &["Robin Fox", "Alexandria Stone"]), &r);
            merged.previous = vec!["PERSON_1".into()];
            merged.absorbed = vec![a.clone()];
            p.mapping.fold_document(&[merged], &[(own, r)], None);
        })
        .unwrap();
    let answer = reply(
        &vault,
        mdoc_vault::ReplyOwner::Document(memo.clone()),
        "PERSON_2 agrees.",
    );
    assert_eq!(
        vault.restore_reply(&answer).unwrap().text,
        "Robin Fox agrees."
    );
    vault.move_document(&memo, None).unwrap();
    assert_eq!(
        vault.restore_reply(&answer).unwrap().text,
        "Robin Fox agrees."
    );
}

/// Review of #1542, round 3, finding 5: a reply-only homonym of the name a
/// moving member's text uses keeps that name from matching, by the wording
/// they share, a destination identity that holds it.
#[test]
fn a_reply_only_homonym_keeps_a_shared_wording_from_matching() {
    let folder = Folder::new();
    let vault = folder.open();
    let (from, _) = saved(
        &vault,
        "PERSON_1 met PERSON_2.",
        &[
            person("PERSON_1", &["J. L. Penrow", "Penrow"]),
            person("PERSON_2", &["M. K. Penrow", "Penrow"]),
        ],
        "Brief",
    );
    let memo = member(
        &vault,
        &from,
        "J. L. Penrow left.",
        &["J. L. Penrow"],
        "Memo",
    );
    let answer = reply(
        &vault,
        mdoc_vault::ReplyOwner::Document(memo.clone()),
        "PERSON_1, PERSON_2.",
    );
    let (to, _) = saved(
        &vault,
        "PERSON_1 sued.",
        &[person("PERSON_1", &["Mia Penrow", "Penrow"])],
        "Lease",
    );
    vault.move_document(&memo, Some(&to)).unwrap();
    assert_eq!(
        vault.restore_reply(&answer).unwrap().text,
        "J. L. Penrow, M. K. Penrow."
    );
}

/// An Unfiled document with J. L. Penrow replaced and its plain `Penrow`
/// mention, pinned to J. L., kept; `awaiting`: saved while its review was
/// still finding names again after an edit.
fn kept_penrow(vault: &Vault, awaiting: bool) -> String {
    let source = "J. L. Penrow signed. Penrow left.";
    let mut review = mdoc_pii::Review::default();
    review.refresh(source);
    let full = review.add_manual(source, 0..12, Category::Person).unwrap();
    let jl = review.variant_identity(full).unwrap();
    let plans: Vec<_> = (review.pending_plans(source, &Default::default()).unwrap())
        .into_iter()
        .filter(|plan| plan.range == (0..12))
        .collect();
    let text = review.rewrite(source, &plans, 0);
    review.refresh(&text);
    let plain = (review.candidates().iter())
        .find(|c| &text[c.range.clone()] == "Penrow")
        .map(|c| (c.variant, c.range.clone()))
        .unwrap();
    review.commit_assignment(1, plain.1.clone(), jl);
    review.keep_mentions([plain]);
    assert_eq!(review.kept_mentions().len(), 1);
    let mut saved = review.save();
    if awaiting {
        let mut json = serde_json::to_value(&saved).unwrap();
        json["awaiting_discovery"] = true.into();
        saved = serde_json::from_value(json).unwrap();
        assert!(saved.awaits_discovery());
    }
    let memo = new_document(vault, None, "Memo", &text);
    vault
        .update_document(&memo, |d| {
            d.mapping.merge(&review.export_identities());
            d.review = Some(saved.clone());
            d.scanned = true;
        })
        .unwrap();
    memo
}

/// Review of #1542, round 3, finding 8: a Keep pinned to a name reopens,
/// after a move into a Project where two names hold its wording, under
/// neither of them.
#[test]
fn an_ambiguous_pinned_keep_reopens_under_neither_holder() {
    let folder = Folder::new();
    let vault = folder.open();
    let (both, _) = saved(
        &vault,
        "PERSON_1 met PERSON_2.",
        &[
            person("PERSON_1", &["J. L. Penrow", "Penrow"]),
            person("PERSON_2", &["M. K. Penrow", "Penrow"]),
        ],
        "Brief",
    );
    let memo = kept_penrow(&vault, false);
    let holders: Vec<String> = (vault.project(&both).unwrap().mapping.identities.iter())
        .filter(|i| i.originals.iter().any(|o| o == "Penrow"))
        .map(|i| i.id.clone())
        .collect();
    vault.move_document(&memo, Some(&both)).unwrap();
    let (stored, review) = moved_review(&vault, &memo);
    let proposed: Vec<String> = (review.candidates().iter())
        .filter(|c| &stored.markdown[c.range.clone()] == "Penrow")
        .map(|c| {
            let id = review.occurrence_identity(c.variant, &c.range).unwrap();
            review.identity(id).unwrap().key.clone()
        })
        .collect();
    assert_eq!(proposed.len(), 1, "asked again");
    assert!(!holders.contains(&proposed[0]), "{proposed:?} {holders:?}");
}

/// Review of #1542, round 3, the Decision 17 line: a Keep survives a move
/// to where no name holds its wording, though the review was saved still
/// finding names again.
#[test]
fn a_keep_survives_a_move_while_its_review_is_still_finding() {
    let folder = Folder::new();
    let vault = folder.open();
    let memo = kept_penrow(&vault, true);
    let (empty, _) = saved(&vault, "Nothing here.", &[], "Empty");
    vault.move_document(&memo, Some(&empty)).unwrap();
    let stored = vault.document(&memo).unwrap();
    let review = stored.review.clone().expect("the review comes along");
    let review = mdoc_pii::Review::restore(review, &stored.markdown, 0).unwrap();
    assert_eq!(review.kept_mentions().len(), 1);
}

/// #1547: a Forget reaches a member that was closed at the time. Its saved
/// review, read again, knows neither forgotten name, though the Forget
/// never wrote the Document; its text keeps the aliases as they stood.
#[test]
fn a_forget_reaches_the_saved_review_of_a_closed_member() {
    let folder = Folder::new();
    let vault = folder.open();
    let text = "PERSON_2 paid PERSON_1.";
    let (project, document) = saved(
        &vault,
        text,
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
        ],
        "Case",
    );
    let names = vault.project(&project).unwrap().mapping.exported();
    let mut review = mdoc_pii::Review::default();
    let seeded = review.seed(&names, text);
    review.relink(text, &names, &seeded, 0);
    (vault.update_document(&document, |d| d.review = Some(review.save()))).unwrap();
    let known = |vault: &Vault| -> Vec<String> {
        let stored = vault.document(&document).unwrap();
        let review = mdoc_pii::Review::restore(stored.review.unwrap(), &stored.markdown, 0);
        (review.unwrap().export_identities().into_iter())
            .flat_map(|e| e.originals.into_iter().map(|o| o.to_string()))
            .collect()
    };
    assert_eq!(known(&vault).len(), 2, "the review knows both names");
    let revision = vault.document(&document).unwrap().revision;
    vault
        .update_project(&project, |p| {
            for name in &names {
                assert!(p.forget_identity(&name.id));
            }
        })
        .unwrap();
    assert!(known(&vault).is_empty(), "{:?}", known(&vault));
    assert!(
        known(&folder.open()).is_empty(),
        "another handle reads it so"
    );
    let stored = vault.document(&document).unwrap();
    assert_eq!(
        (stored.markdown.as_str(), stored.revision),
        (text, revision)
    );
    // A write of something else keeps it so.
    (vault.update_document(&document, |d| d.title = "Case 2".into())).unwrap();
    assert!(known(&vault).is_empty());
}

/// A closed member's saved review holding `names` apart, as saved before
/// anything since; the wordings it knows, read back.
fn closed_member(vault: &Vault, project: &str, text: &str, names: &[ExportedIdentity]) -> String {
    let document = new_document(vault, Some(project), "Memo", text);
    let mut review = mdoc_pii::Review::default();
    let seeded = review.seed(names, text);
    review.relink(text, names, &seeded, 0);
    (vault.update_document(&document, |d| d.review = Some(review.save()))).unwrap();
    document
}

fn known_in(vault: &Vault, document: &str) -> Vec<String> {
    let stored = vault.document(document).unwrap();
    let review = mdoc_pii::Review::restore(stored.review.unwrap(), &stored.markdown, 0);
    (review.unwrap().export_identities().into_iter())
        .flat_map(|e| e.originals.into_iter().map(|o| o.to_string()))
        .collect()
}

/// #1547 with #1527 Decision 16: a member closed before a merge reached it
/// holds the two names apart. Forgetting the name the other was merged
/// into takes both out of its saved review.
#[test]
fn a_forget_takes_a_linked_name_out_of_a_closed_member() {
    let folder = Folder::new();
    let vault = folder.open();
    let text = "ORG_1 paid ORG_2.";
    let project = new_project(
        &vault,
        "Case",
        &[
            org("ORG_1", &["Northwind Ltd"]),
            org("ORG_2", &["Elm Row LLP"]),
        ],
    )
    .id;
    let names = vault.project(&project).unwrap().mapping.exported();
    let memo = closed_member(&vault, &project, text, &names);
    merge_named(&vault, &project, "ORG_2", "ORG_1");
    assert_eq!(known_in(&vault, &memo).len(), 2);
    let northwind = names
        .iter()
        .find(|n| n.alias == "ORG_1")
        .unwrap()
        .id
        .clone();
    (vault.update_project(&project, |p| assert!(p.forget_identity(&northwind)))).unwrap();
    assert!(
        known_in(&vault, &memo).is_empty(),
        "{:?}",
        known_in(&vault, &memo)
    );
    assert_eq!(vault.document(&memo).unwrap().markdown, text);
}

/// Review of #1580, finding 2: a member whose Project can't be read fails
/// to load rather than show its saved review, which may hold a name the
/// Project forgot.
#[test]
fn a_member_whose_project_cannot_be_read_does_not_load() {
    let folder = Folder::new();
    let vault = folder.open();
    let text = "PERSON_1 wrote.";
    let (project, _) = saved(
        &vault,
        text,
        &[person("PERSON_1", &["Anna Petrova"])],
        "Case",
    );
    let names = vault.project(&project).unwrap().mapping.exported();
    let memo = closed_member(&vault, &project, text, &names);
    let path = folder.root.join("projects").join(format!("{project}.enc"));
    std::fs::write(&path, b"damaged").unwrap();
    assert!(matches!(
        folder.open().document(&memo),
        Err(VaultError::Damaged { .. })
    ));
}

/// Review of #1580 on aba3ab09, finding 1: an Unfiled delete asked about
/// a document since moved into a Project keeps it, though that Project
/// can't be read (damaged, or gone) and so neither can its review.
#[test]
fn an_unfiled_delete_keeps_a_member_whose_project_cannot_be_read() {
    for gone in [false, true] {
        let folder = Folder::new();
        let vault = folder.open();
        let text = "PERSON_1 wrote.";
        let (project, _) = saved(
            &vault,
            text,
            &[person("PERSON_1", &["Anna Petrova"])],
            "Case",
        );
        let names = vault.project(&project).unwrap().mapping.exported();
        let memo = closed_member(&vault, &project, text, &names);
        let path = folder.root.join("projects").join(format!("{project}.enc"));
        if gone {
            std::fs::remove_file(&path).unwrap();
        } else {
            std::fs::write(&path, b"damaged").unwrap();
        }
        let vault = folder.open();
        assert!(
            !(vault.delete_unfiled_documents(std::slice::from_ref(&memo))).unwrap(),
            "gone: {gone}"
        );
        assert!(
            (folder.root.join("docs").join(&memo).join("doc.enc")).exists(),
            "gone: {gone}"
        );
    }
}

/// Review of #1580 on aba3ab09, finding 2: a v0.4.0 review holding one
/// Project name under two aliases (its earlier alias apart, no folded id)
/// loses both once the Project forgot that name: the one migration gives
/// the Project's id, and the one it gives a fallback id. Review of #1580
/// on 2350dbc2, finding 1: so too when a write of something else kept its
/// migration before the Forget. Review of #1580 on 1d867894: and when the
/// Forget comes before the review is first lined up with its mapping (a
/// write lines it up as a read does, so this is a v0.4.0 file read after
/// the Forget).
#[test]
fn a_v0_4_0_review_loses_a_forgotten_name_under_its_earlier_alias_too() {
    for (migrated, forgotten_first) in [(false, false), (true, false), (false, true)] {
        let folder = Folder::new();
        let vault = folder.open();
        let text = "PERSON_1 met PERSON_3.";
        let (project, document) = saved(
            &vault,
            text,
            &[with_id(
                person("PERSON_1", &["Anna Petrova", "A. Petrova"]),
                "a",
            )],
            "Case",
        );
        (vault.update_project(&project, |p| {
            p.mapping.identities[0].previous.push("PERSON_3".into());
        }))
        .unwrap();
        let apart = [
            with_id(person("PERSON_1", &["Anna Petrova"]), "a"),
            with_id(person("PERSON_3", &["A. Petrova"]), "c"),
        ];
        let mut review = mdoc_pii::Review::default();
        review.refresh(text);
        let seeded = review.seed(&apart, text);
        review.relink(text, &apart, &seeded, 0);
        let old = as_v0_4_0(&review.save());
        if forgotten_first {
            (vault.update_project(&project, |p| assert!(p.forget_identity("a")))).unwrap();
            (vault.update_document(&document, |d| d.review = Some(old))).unwrap();
            assert!(
                known_in(&folder.open(), &document).is_empty(),
                "{:?}",
                known_in(&folder.open(), &document)
            );
            continue;
        }
        (vault.update_document(&document, |d| d.review = Some(old))).unwrap();
        assert_eq!(known_in(&vault, &document).len(), 2, "both read back");
        if migrated {
            (vault.update_document(&document, |d| d.title = "Case 2".into())).unwrap();
            let stored = vault.document(&document).unwrap().review.unwrap();
            assert!(!stored.lacks_keys());
        }
        (vault.update_project(&project, |p| assert!(p.forget_identity("a")))).unwrap();
        assert!(
            known_in(&folder.open(), &document).is_empty(),
            "migrated: {migrated}: {:?}",
            known_in(&folder.open(), &document)
        );
    }
}

/// Review of #1580 on 2350dbc2, finding 3: a stale copy saved after a
/// Forget through another handle, or a review put back by an update,
/// is written without the forgotten name: a Project that knows it again
/// finds it nowhere.
#[test]
fn a_stale_save_after_a_forget_writes_no_forgotten_name() {
    for by_update in [false, true] {
        let folder = Folder::new();
        let vault = folder.open();
        let text = "PERSON_1 wrote.";
        let (project, _) = saved(
            &vault,
            text,
            &[person("PERSON_1", &["Anna Petrova"])],
            "Case",
        );
        let names = vault.project(&project).unwrap().mapping.exported();
        let memo = closed_member(&vault, &project, text, &names);
        let stale = vault.document(&memo).unwrap();
        let other = folder.open();
        (other.update_project(&project, |p| assert!(p.forget_identity(&names[0].id)))).unwrap();
        if by_update {
            let review = stale.review.clone();
            (vault.update_document(&memo, |d| d.review = review)).unwrap();
        } else {
            assert!(matches!(
                vault.save_document(&stale).unwrap(),
                mdoc_vault::Saved::Written
            ));
        }
        // Known again, as only a test can make it: the file says what was
        // written.
        (vault.update_project(&project, |p| {
            p.mapping.identities[0].originals = vec!["Anna Petrova".into()];
        }))
        .unwrap();
        assert!(
            known_in(&folder.open(), &memo).is_empty(),
            "by update: {by_update}"
        );
    }
}

/// Review of #1580 on 2350dbc2, finding 4: a member whose Project is gone
/// still moves to Unfiled, its text kept: a review with ids comes along
/// as saved, as before #1547.
#[test]
fn a_member_whose_project_is_gone_still_moves_to_unfiled() {
    let folder = Folder::new();
    let vault = folder.open();
    let text = "PERSON_1 wrote.";
    let (project, _) = saved(
        &vault,
        text,
        &[person("PERSON_1", &["Anna Petrova"])],
        "Case",
    );
    let names = vault.project(&project).unwrap().mapping.exported();
    let memo = closed_member(&vault, &project, text, &names);
    std::fs::remove_file(folder.root.join("projects").join(format!("{project}.enc"))).unwrap();
    let vault = folder.open();
    let moved = vault.move_document(&memo, None).unwrap();
    assert_eq!(moved.document.project, None);
    assert_eq!(moved.document.markdown, text);
}

/// Review of #1580 on 0857eeb0, finding 1: a member whose Project file is
/// gone can't be lined up, and says so as its Project damaged, never as a
/// Document not found, which a writer takes for a deleted one: its notes
/// are not written, and not taken as saved.
#[test]
fn a_member_whose_project_is_gone_reads_as_damaged_never_deleted() {
    let folder = Folder::new();
    let vault = folder.open();
    let text = "PERSON_1 wrote.";
    let (project, _) = saved(
        &vault,
        text,
        &[person("PERSON_1", &["Anna Petrova"])],
        "Case",
    );
    let names = vault.project(&project).unwrap().mapping.exported();
    let memo = closed_member(&vault, &project, text, &names);
    std::fs::remove_file(folder.root.join("projects").join(format!("{project}.enc"))).unwrap();
    let vault = folder.open();
    let damaged = |result: Result<_, VaultError>| {
        matches!(
            result,
            Err(VaultError::Damaged {
                kind: mdoc_vault::ObjectKind::Project,
                ..
            })
        )
    };
    assert!(damaged(vault.document(&memo).map(|_| ())));
    assert!(damaged(
        vault.set_notes(&memo, "Call back.".into()).map(|_| ())
    ));
}

/// Review of #1580 on 0857eeb0, finding 2: an id folded into a forgotten
/// record that names a live record again (a Not a name undone refilled
/// it) is not forgotten: a closed member keeps that name.
#[test]
fn a_forget_keeps_a_folded_name_that_lives_again() {
    let folder = Folder::new();
    let vault = folder.open();
    let text = "PERSON_1 met PERSON_2.";
    let (project, _) = saved(
        &vault,
        text,
        &[
            with_id(person("PERSON_1", &["Anna Petrova"]), "a"),
            with_id(person("PERSON_2", &["Boris Ivanov"]), "b"),
        ],
        "Case",
    );
    let names = vault.project(&project).unwrap().mapping.exported();
    let memo = closed_member(&vault, &project, text, &names);
    (vault.update_project(&project, |p| {
        let b = (p.mapping.identities.iter_mut())
            .find(|i| i.id == "b")
            .unwrap();
        b.folded.push("a".into());
    }))
    .unwrap();
    (vault.update_project(&project, |p| assert!(p.forget_identity("b")))).unwrap();
    assert!(
        vault
            .project(&project)
            .unwrap()
            .mapping
            .identity("a")
            .is_some_and(|a| !a.originals.is_empty()),
        "Anna lives"
    );
    assert_eq!(known_in(&folder.open(), &memo), ["Anna Petrova"]);
}

fn org(alias: &str, originals: &[&str]) -> ExportedIdentity {
    identity(alias, Category::Organization, originals)
}

/// In `project`, the identity aliased `merged` merged into the one aliased
/// `into`, as the merging document's save leaves it: a link.
fn merge_named(vault: &Vault, project: &str, merged: &str, into: &str) {
    vault
        .update_project(project, |p| {
            let named = |alias: &str| p.mapping.identity_named(alias).unwrap().clone();
            let (from, to) = (named(merged), named(into));
            let own = p.mapping.export_of(&from.id).unwrap();
            let mut group = p.mapping.export_of(&to.id).unwrap();
            group.originals.extend(own.originals.iter().cloned());
            group.previous.push(from.alias.clone());
            group.absorbed.push(from.id.clone());
            p.mapping
                .fold_document(&[group], &[(own, to.id.clone())], None);
        })
        .unwrap();
}

/// After a move, settled: each wording is one shown name's, so no name is
/// held both merged and apart, and no alias names two ids.
fn assert_one_holder_each(mapping: &Mapping) {
    assert_aliases_unique(mapping);
    let shown = mapping.exported();
    let mut wordings = HashSet::new();
    for name in &shown {
        for wording in &name.originals {
            assert!(
                wordings.insert(wording.clone()),
                "{wording} twice: {shown:?}"
            );
        }
    }
}

/// A Project named `title` holding the two names apart: with the ids of
/// `like`'s, or with its own.
fn held_apart(vault: &Vault, like: &str, same_ids: bool, title: &str) -> String {
    let names = [
        org("ORG_1", &["Northwind Ltd"]),
        org("ORG_2", &["Elm Row LLP"]),
    ];
    let (project, _) = saved(vault, "ORG_1 or ORG_2.", &names, title);
    if same_ids {
        let mapping = vault.project(like).unwrap().mapping;
        vault
            .update_project(&project, |p| p.mapping = mapping.clone())
            .unwrap();
    }
    project
}

/// Property test seed 672 (class F): a document whose old Project merged
/// Northwind into Elm Row moves into a Project holding the two apart. The
/// merge is the state of where it left, not an operation it sends: it
/// follows the destination, each occurrence the name that holds its own
/// wording there, and no third name is made.
#[test]
fn a_merge_where_a_document_leaves_follows_a_destination_holding_the_names_apart() {
    for same_ids in [false, true] {
        a_merge_where_it_leaves_follows_one_holding_them_apart(same_ids);
    }
}

fn a_merge_where_it_leaves_follows_one_holding_them_apart(same_ids: bool) {
    let folder = Folder::new();
    let vault = folder.open();
    let names = [
        org("ORG_1", &["Northwind Ltd"]),
        org("ORG_2", &["Elm Row LLP"]),
    ];
    let (from, _) = saved(&vault, "ORG_1 and ORG_2.", &names, "Brief");
    let memo = member(
        &vault,
        &from,
        "Northwind Ltd, also Elm Row LLP.",
        &["Northwind Ltd", "Elm Row LLP"],
        "Memo",
    );
    let apart = held_apart(&vault, &from, same_ids, "Lease");
    merge_named(&vault, &from, "ORG_1", "ORG_2");
    let moved = vault.move_document(&memo, Some(&apart)).unwrap();
    assert_eq!(moved.document.markdown, "ORG_1, also ORG_2.");
    assert_eq!(
        as_written(&vault, &memo),
        "Northwind Ltd, also Elm Row LLP."
    );
    let mapping = vault.project(&apart).unwrap().mapping;
    assert_eq!(mapping.identities.len(), 2, "{mapping:?}");
    assert_one_holder_each(&mapping);
    // One reviewed after the merge holds both wordings in one name, and
    // knows the wording of each occurrence.
    let after = member(
        &vault,
        &from,
        "Elm Row LLP, then Northwind Ltd.",
        &["Northwind Ltd", "Elm Row LLP"],
        "After",
    );
    assert_eq!(text(&vault, &after), "ORG_2, then ORG_2.");
    let moved = vault.move_document(&after, Some(&apart)).unwrap();
    assert_eq!(moved.document.markdown, "ORG_2, then ORG_1.");
    assert_eq!(
        as_written(&vault, &after),
        "Elm Row LLP, then Northwind Ltd."
    );
    let mapping = vault.project(&apart).unwrap().mapping;
    assert_eq!(mapping.identities.len(), 2, "{mapping:?}");
    assert_one_holder_each(&mapping);
    // Without a saved review only the primary wording is known.
    let note = new_document(&vault, Some(&from), "Note", "ORG_2 wrote.");
    let moved = vault.move_document(&note, Some(&apart)).unwrap();
    assert_eq!(moved.document.markdown, "ORG_2 wrote.");
    let mapping = vault.project(&apart).unwrap().mapping;
    assert_eq!(mapping.identities.len(), 2, "{mapping:?}");
    assert_one_holder_each(&mapping);
}

/// Property test seed 453 (class F), the other way: a document holding
/// Northwind and Elm Row apart moves into a Project holding them merged.
/// Each matches the record holding its wording in the group and shows the
/// group's alias; nothing takes a new alias beside it.
#[test]
fn names_held_apart_follow_a_destination_holding_them_merged() {
    for same_ids in [false, true] {
        names_held_apart_follow_one_holding_them_merged(same_ids);
    }
}

fn names_held_apart_follow_one_holding_them_merged(same_ids: bool) {
    let folder = Folder::new();
    let vault = folder.open();
    let names = [
        org("ORG_1", &["Northwind Ltd"]),
        org("ORG_2", &["Elm Row LLP"]),
    ];
    let (from, _) = saved(&vault, "ORG_1 and ORG_2.", &names, "Brief");
    let memo = member(
        &vault,
        &from,
        "Northwind Ltd, also Elm Row LLP.",
        &["Northwind Ltd", "Elm Row LLP"],
        "Memo",
    );
    let merged = held_apart(&vault, &from, same_ids, "Lease");
    merge_named(&vault, &merged, "ORG_1", "ORG_2");
    let moved = vault.move_document(&memo, Some(&merged)).unwrap();
    assert_eq!(moved.document.markdown, "ORG_2, also ORG_2.");
    assert_eq!(
        as_written(&vault, &memo),
        "Northwind Ltd, also Elm Row LLP."
    );
    let mapping = vault.project(&merged).unwrap().mapping;
    assert_eq!(mapping.identities.len(), 2, "{mapping:?}");
    assert_eq!(mapping.exported().len(), 1, "{mapping:?}");
    assert_one_holder_each(&mapping);
}

/// Seed 453 as the property test reaches it: the destination holds the
/// merged pair as one record with both wordings (a group that arrived
/// whole). The document's two names both follow that record.
#[test]
fn names_held_apart_follow_one_record_holding_both() {
    let folder = Folder::new();
    let vault = folder.open();
    let names = [
        org("ORG_1", &["Northwind Ltd"]),
        org("ORG_2", &["Elm Row LLP"]),
    ];
    let (from, _) = saved(&vault, "ORG_1 and ORG_2.", &names, "Brief");
    let memo = member(
        &vault,
        &from,
        "Northwind Ltd, also Elm Row LLP.",
        &["Northwind Ltd", "Elm Row LLP"],
        "Memo",
    );
    let (whole, _) = saved(
        &vault,
        "ORG_2 wrote.",
        &[org("ORG_2", &["Elm Row LLP", "Northwind Ltd"])],
        "Lease",
    );
    let moved = vault.move_document(&memo, Some(&whole)).unwrap();
    assert_eq!(moved.document.markdown, "ORG_2, also ORG_2.");
    assert_eq!(
        as_written(&vault, &memo),
        "Northwind Ltd, also Elm Row LLP."
    );
    let mapping = vault.project(&whole).unwrap().mapping;
    assert_eq!(mapping.exported().len(), 1, "{mapping:?}");
    assert_one_holder_each(&mapping);
}

/// An Unfiled document naming `names` (people) in `source`, each marked by
/// hand, with `merges` (indices, merged into) made before its names were
/// applied, saved with its review and its mapping's links.
fn unfiled_merged(
    vault: &Vault,
    source: &str,
    names: &[&str],
    merges: &[(usize, usize)],
) -> String {
    let mut review = mdoc_pii::Review::default();
    review.refresh(source);
    let ids: Vec<u64> = (names.iter())
        .map(|name| {
            let at = source.find(name).unwrap();
            let group = review
                .add_manual(source, at..at + name.len(), Category::Person)
                .unwrap();
            review.variant_identity(group).unwrap()
        })
        .collect();
    for (from, into) in merges {
        review.merge_identity(ids[*from], ids[*into]).unwrap();
    }
    let plans = review.pending_plans(source, &Default::default()).unwrap();
    let text = review.rewrite(source, &plans, 0);
    review.refresh(&text);
    let (exported, links) = (review.export_identities(), review.unsent_merge_ops());
    review.mark_merges_sent(&links);
    let memo = new_document(vault, None, "Memo", &text);
    vault
        .update_document(&memo, |d| {
            d.review = Some(review.save());
            d.scanned = true;
            d.mapping.fold_document(&exported, &links, None);
        })
        .unwrap();
    memo
}

/// The document's text as stored.
fn shown(vault: &Vault, document: &str) -> String {
    vault.document(document).unwrap().markdown
}

/// #1527 Decision 21: an Unfiled document merged Anna and Dmitry, and
/// moves into a Project holding only Anna. Dmitry arrives as a new record
/// linked into the Project's Anna, the document shows Anna's alias for
/// both, and Anna's record keeps its alias, wording and links. The
/// direction of the document's merge does not matter: the newcomer always
/// points at the name already there.
#[test]
fn a_moved_merge_matching_one_name_there_links_the_other_to_it() {
    // Anna into Dmitry, then Dmitry into Anna.
    for merge in [(0, 1), (1, 0)] {
        one_name_there_links_the_other(merge);
    }
}

fn one_name_there_links_the_other(merge: (usize, usize)) {
    let folder = Folder::new();
    let vault = folder.open();
    let memo = unfiled_merged(
        &vault,
        "Anna Petrova met Dmitry Orlov.",
        &["Anna Petrova", "Dmitry Orlov"],
        &[merge],
    );
    let (project, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Anna Petrova"])],
        "Brief",
    );
    let before = vault.project(&project).unwrap().mapping;
    let moved = vault.move_document(&memo, Some(&project)).unwrap();
    assert!(!moved.apart, "no notice when names arrive linked");
    assert_eq!(moved.document.markdown, "PERSON_1 met PERSON_1.");
    assert_eq!(as_written(&vault, &memo), "Anna Petrova met Dmitry Orlov.");
    let mapping = vault.project(&project).unwrap().mapping;
    let anna = before.identity_named("PERSON_1").unwrap();
    let after = mapping.identity(&anna.id).unwrap();
    assert_eq!(
        (&after.alias, &after.originals, &after.merged_into),
        (&anna.alias, &anna.originals, &anna.merged_into)
    );
    let dmitry = (mapping.identities.iter())
        .find(|i| i.originals == ["Dmitry Orlov"])
        .unwrap();
    assert_eq!(dmitry.merged_into.as_deref(), Some(anna.id.as_str()));
    assert_eq!(dmitry.alias, "PERSON_2", "a number the Project never gave");
    assert_eq!(mapping.identities.len(), 2, "{mapping:?}");
    assert_eq!(mapping.exported().len(), 1, "{mapping:?}");
    assert_eq!(
        restored_in(&vault, &project, &moved.document.markdown),
        "Anna Petrova met Anna Petrova."
    );
    assert_one_holder_each(&mapping);
}

/// Decision 21, the names held there lying in one group: a document
/// merging Anna, Boris and Clara moves into a Project that holds Anna and
/// Boris merged. Clara arrives linked into that group; Anna's and Boris's
/// records stay as they were.
#[test]
fn a_moved_merge_whose_held_names_are_merged_there_links_the_rest() {
    let folder = Folder::new();
    let vault = folder.open();
    let memo = unfiled_merged(
        &vault,
        "Anna Petrova, Boris Ivanov and Clara Moss.",
        &["Anna Petrova", "Boris Ivanov", "Clara Moss"],
        &[(1, 0), (2, 0)],
    );
    let (project, _) = saved(
        &vault,
        "PERSON_1 and PERSON_2.",
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
        ],
        "Brief",
    );
    merge_named(&vault, &project, "PERSON_1", "PERSON_2");
    let before = vault.project(&project).unwrap().mapping;
    let moved = vault.move_document(&memo, Some(&project)).unwrap();
    assert!(!moved.apart);
    assert_eq!(moved.document.markdown, "PERSON_2, PERSON_2 and PERSON_2.");
    assert_eq!(
        as_written(&vault, &memo),
        "Anna Petrova, Boris Ivanov and Clara Moss."
    );
    let mapping = vault.project(&project).unwrap().mapping;
    for old in &before.identities {
        let new = mapping.identity(&old.id).unwrap();
        assert_eq!(
            (&new.alias, &new.originals, &new.merged_into),
            (&old.alias, &old.originals, &old.merged_into),
            "{mapping:?}"
        );
    }
    let boris = before.identity_named("PERSON_2").unwrap();
    let clara = (mapping.identities.iter())
        .find(|i| i.originals == ["Clara Moss"])
        .unwrap();
    assert_eq!(clara.merged_into.as_deref(), Some(boris.id.as_str()));
    assert_eq!(mapping.exported().len(), 1, "{mapping:?}");
    assert_one_holder_each(&mapping);
}

/// The hub rule, both names held apart there: the Project keeps them
/// apart and the document follows, each occurrence the name holding its
/// wording.
#[test]
fn a_moved_merge_whose_names_are_both_held_apart_comes_apart() {
    let folder = Folder::new();
    let vault = folder.open();
    let memo = unfiled_merged(
        &vault,
        "Anna Petrova met Dmitry Orlov.",
        &["Anna Petrova", "Dmitry Orlov"],
        &[(0, 1)],
    );
    let (project, _) = saved(
        &vault,
        "PERSON_1 and PERSON_2.",
        &[
            person("PERSON_1", &["Dmitry Orlov"]),
            person("PERSON_2", &["Anna Petrova"]),
        ],
        "Brief",
    );
    let moved = vault.move_document(&memo, Some(&project)).unwrap();
    assert!(moved.apart);
    assert_eq!(moved.document.markdown, "PERSON_2 met PERSON_1.");
    let mapping = vault.project(&project).unwrap().mapping;
    assert_eq!(mapping.identities.len(), 2, "{mapping:?}");
    assert!(
        mapping.identities.iter().all(|i| i.merged_into.is_none()),
        "{mapping:?}"
    );
    assert_one_holder_each(&mapping);
}

/// The hub rule, no name of the group held there: it arrives whole, its
/// records added with their link.
#[test]
fn a_moved_merge_matching_nothing_there_arrives_whole() {
    let folder = Folder::new();
    let vault = folder.open();
    let memo = unfiled_merged(
        &vault,
        "Anna Petrova met Dmitry Orlov.",
        &["Anna Petrova", "Dmitry Orlov"],
        &[(0, 1)],
    );
    let (project, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Clara Moss"])],
        "Brief",
    );
    let moved = vault.move_document(&memo, Some(&project)).unwrap();
    assert!(!moved.apart);
    // Its alias is the group's, taking no number the Project gave.
    let group = moved.document.markdown[..8].to_string();
    assert_ne!(group, "PERSON_1");
    assert_eq!(moved.document.markdown, format!("{group} met {group}."));
    let mapping = vault.project(&project).unwrap().mapping;
    assert_eq!(mapping.exported().len(), 2, "{mapping:?}");
    assert_eq!(
        mapping.identities.len(),
        3,
        "each record its own: {mapping:?}"
    );
    let anna = (mapping.identities.iter())
        .find(|i| i.originals == ["Anna Petrova"])
        .unwrap();
    let dmitry = mapping.identity_named(&group).unwrap();
    assert_eq!(
        anna.merged_into.as_deref(),
        Some(dmitry.id.as_str()),
        "{mapping:?}"
    );
    assert_one_holder_each(&mapping);
}

/// Decision 21, a group of three of which one name is held there: the
/// other two arrive as new records linked into it, and the document shows
/// its alias for all three.
#[test]
fn a_moved_group_of_three_with_one_name_held_there_links_the_other_two() {
    let folder = Folder::new();
    let vault = folder.open();
    let memo = unfiled_merged(
        &vault,
        "Anna Petrova, Boris Ivanov and Clara Moss.",
        &["Anna Petrova", "Boris Ivanov", "Clara Moss"],
        &[(1, 0), (2, 0)],
    );
    assert_eq!(shown(&vault, &memo), "PERSON_1, PERSON_1 and PERSON_1.");
    let (project, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Boris Ivanov"])],
        "Brief",
    );
    let before = vault.project(&project).unwrap().mapping;
    let moved = vault.move_document(&memo, Some(&project)).unwrap();
    assert!(!moved.apart);
    assert_eq!(moved.document.markdown, "PERSON_1, PERSON_1 and PERSON_1.");
    assert_eq!(
        as_written(&vault, &memo),
        "Anna Petrova, Boris Ivanov and Clara Moss."
    );
    let mapping = vault.project(&project).unwrap().mapping;
    let boris = before.identity_named("PERSON_1").unwrap();
    let after = mapping.identity(&boris.id).unwrap();
    assert_eq!(
        (&after.alias, &after.originals, &after.merged_into),
        (&boris.alias, &boris.originals, &boris.merged_into)
    );
    for wording in ["Anna Petrova", "Clara Moss"] {
        let newcomer = (mapping.identities.iter())
            .find(|i| i.originals == [wording])
            .unwrap();
        assert_eq!(newcomer.merged_into.as_deref(), Some(boris.id.as_str()));
    }
    assert_eq!(mapping.exported().len(), 1, "{mapping:?}");
    assert_aliases_unique(&mapping);
    assert_one_holder_each(&mapping);
}

/// Property test seed 672, the move rule: an Unfiled document with the
/// Project's ids merges Elm Row into Northwind, and its review also holds
/// records of Elm Row's id with no mention (as earlier joins leave them).
/// Moved back, the merge comes apart: Elm Row's wordings leave with its
/// record, whichever record of that id the review lists first, and the
/// Project's Northwind keeps its own wording only.
#[test]
fn a_merge_coming_apart_takes_its_wordings_from_a_record_with_mentions() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, _) = saved(
        &vault,
        "ORG_1 and ORG_2.",
        &[
            org("ORG_1", &["Northwind Ltd"]),
            org("ORG_2", &["Elm Row LLP"]),
        ],
        "Brief",
    );
    let before = vault.project(&project).unwrap().mapping;
    let source = "Northwind Ltd, also Elm Row LLP.";
    let mut review = mdoc_pii::Review::default();
    review.seed(&before.exported(), source);
    let northwind = review.identity_by_alias("ORG_1").unwrap();
    let elm = review.identity_by_alias("ORG_2").unwrap();
    let elm_key = review.identity(elm).unwrap().key.clone();
    review.merge_identity(elm, northwind).unwrap();
    for _ in 0..8 {
        let idle = review.new_identity(Category::Organization);
        review.rekey(idle, &elm_key).unwrap();
    }
    let plans = review.pending_plans(source, &Default::default()).unwrap();
    let text = review.rewrite(source, &plans, 0);
    assert_eq!(text, "ORG_1, also ORG_1.");
    review.refresh(&text);
    let (exported, links) = (review.export_identities(), review.unsent_merge_ops());
    review.mark_merges_sent(&links);
    let memo = new_document(&vault, None, "Memo", &text);
    vault
        .update_document(&memo, |d| {
            d.review = Some(review.save());
            d.scanned = true;
            d.mapping.fold_document(&exported, &links, None);
        })
        .unwrap();
    let moved = vault.move_document(&memo, Some(&project)).unwrap();
    assert!(moved.apart);
    assert_eq!(moved.document.markdown, "ORG_1, also ORG_2.");
    assert_eq!(as_written(&vault, &memo), source);
    let mapping = vault.project(&project).unwrap().mapping;
    for old in &before.identities {
        let new = mapping.identity(&old.id).unwrap();
        assert_eq!(
            (&new.alias, &new.originals, &new.merged_into),
            (&old.alias, &old.originals, &old.merged_into),
            "{mapping:?}"
        );
    }
    assert_one_holder_each(&mapping);
}

/// Property test seed 882, the move rule: the Project forgot a merged pair
/// and has since taken Anna again as a new name. A document from where the
/// pair is still merged moves in: the forgotten group holds neither name,
/// so Anna's occurrences take the new name, which keeps its own wording
/// only, and Boris arrives as a new record, under a new id, linked into it
/// (Decision 21).
#[test]
fn a_merge_the_destination_forgot_links_to_the_name_there_now() {
    let folder = Folder::new();
    let vault = folder.open();
    let (from, _) = saved(
        &vault,
        "PERSON_1 and PERSON_2.",
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
        ],
        "Brief",
    );
    merge_named(&vault, &from, "PERSON_1", "PERSON_2");
    let memo = member(
        &vault,
        &from,
        "Anna Petrova met Boris Ivanov.",
        &["Anna Petrova", "Boris Ivanov"],
        "Memo",
    );
    assert_eq!(text(&vault, &memo), "PERSON_2 met PERSON_2.");
    let (to, _) = saved(&vault, "PERSON_1 wrote.", &[], "Lease");
    let held = vault.project(&from).unwrap().mapping;
    let boris = held.identity_named("PERSON_2").unwrap().id.clone();
    let to_mapping = vault
        .update_project(&to, |p| {
            p.mapping = held.clone();
            assert!(p.forget_identity(&boris));
            p.mapping.merge(&[person("PERSON_3", &["Anna Petrova"])]);
        })
        .unwrap()
        .mapping;
    let anna = to_mapping.identity_named("PERSON_3").unwrap().clone();
    let moved = vault.move_document(&memo, Some(&to)).unwrap();
    assert!(!moved.apart);
    assert_eq!(moved.document.markdown, "PERSON_3 met PERSON_3.");
    assert_eq!(as_written(&vault, &memo), "Anna Petrova met Boris Ivanov.");
    let mapping = vault.project(&to).unwrap().mapping;
    for old in &to_mapping.identities {
        let new = mapping.identity(&old.id).unwrap();
        assert_eq!(
            (&new.alias, &new.originals, &new.merged_into),
            (&old.alias, &old.originals, &old.merged_into),
            "{mapping:?}"
        );
    }
    assert_eq!(
        mapping.identity(&anna.id).unwrap().originals,
        ["Anna Petrova"]
    );
    let newcomer = (mapping.identities.iter())
        .find(|i| i.originals == ["Boris Ivanov"])
        .unwrap();
    assert_eq!(newcomer.merged_into.as_deref(), Some(anna.id.as_str()));
    assert!(to_mapping.identity(&newcomer.id).is_none(), "a new id");
    assert_one_holder_each(&mapping);
}

/// In `document`, of `project`, the name aliased `merged` merged into the
/// one aliased `into` by the mapping panel, and saved: its occurrences
/// take that alias, and the Project takes the merge as a link.
fn merge_in(vault: &Vault, document: &str, project: &str, merged: &str, into: &str) {
    let (stored, mut review) = moved_review(vault, document);
    let from = review.identity_by_alias(merged).unwrap();
    let target = review.identity_by_alias(into).unwrap();
    review.merge_identity(from, target).unwrap();
    let plans: Vec<_> = (review.applied().iter())
        .filter(|a| a.step.identity == from)
        .map(|a| mdoc_pii::tracking::ReplacementPlan {
            range: a.range.clone(),
            before: a.step.after.clone(),
            after: into.into(),
            category: Category::Person,
            identity: target,
        })
        .collect();
    let text = review.rewrite(&stored.markdown, &plans, 0);
    review.refresh(&text);
    let (exported, links) = (review.export_identities(), review.unsent_merge_ops());
    review.mark_merges_sent(&links);
    vault
        .update_document(document, |d| {
            d.markdown = text.clone();
            d.review = Some(review.save());
        })
        .unwrap();
    vault
        .update_project(project, |p| {
            p.mapping.fold_document(&exported, &links, None);
        })
        .unwrap();
}

/// Property test seed 684: a member merges Anna into Boris, moves to a new
/// Project, merges Boris's group into Dmitry there, and moves back. The
/// Project holds Dmitry and Boris's group apart, so the document's group
/// comes apart; Anna leaves with Boris, her wording too, and Dmitry's
/// record takes none of it. Also with the first merge made in the Project
/// before the member's review, which then holds Anna and Boris as one.
#[test]
fn a_nested_merge_coming_apart_takes_the_names_merged_into_each() {
    for seeded_whole in [false, true] {
        a_nested_merge_comes_apart(seeded_whole);
    }
}

fn a_nested_merge_comes_apart(seeded_whole: bool) {
    let folder = Folder::new();
    let vault = folder.open();
    let (from, _) = saved(
        &vault,
        "PERSON_1, PERSON_2 and PERSON_3.",
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
            person("PERSON_3", &["Dmitry Orlov"]),
        ],
        "Brief",
    );
    if seeded_whole {
        merge_named(&vault, &from, "PERSON_1", "PERSON_2");
    }
    let source = "Anna Petrova met Boris Ivanov and Dmitry Orlov.";
    let memo = member(
        &vault,
        &from,
        source,
        &["Anna Petrova", "Boris Ivanov", "Dmitry Orlov"],
        "Memo",
    );
    if !seeded_whole {
        merge_in(&vault, &memo, &from, "PERSON_1", "PERSON_2");
    }
    assert_eq!(text(&vault, &memo), "PERSON_2 met PERSON_2 and PERSON_3.");
    let before = vault.project(&from).unwrap().mapping;
    let moved = vault
        .move_document_to_new_project(
            &memo,
            NewProject {
                name: "Lease".into(),
                ..NewProject::default()
            },
        )
        .unwrap();
    let new = moved.project.unwrap().id;
    let named = |wording: &str| {
        let mapping = vault.project(&new).unwrap().mapping;
        (mapping.exported().into_iter())
            .find(|e| e.originals.iter().any(|o| o.as_ref() == wording))
            .unwrap()
            .alias
    };
    let (boris, dmitry) = (named("Boris Ivanov"), named("Dmitry Orlov"));
    merge_in(&vault, &memo, &new, &boris, &dmitry);
    let back = vault.move_document(&memo, Some(&from)).unwrap();
    assert!(back.apart);
    assert_eq!(
        back.document.markdown,
        "PERSON_2 met PERSON_2 and PERSON_3."
    );
    assert_eq!(as_written(&vault, &memo), source);
    let mapping = vault.project(&from).unwrap().mapping;
    for old in &before.identities {
        let new = mapping.identity(&old.id).unwrap();
        assert_eq!(
            (&new.alias, &new.originals, &new.merged_into),
            (&old.alias, &old.originals, &old.merged_into),
            "{mapping:?}"
        );
    }
    assert_one_holder_each(&mapping);
}

/// A name forgotten in a Project leaves its alias in a Document's text
/// (#1550, property test seeds 1954 and 1752). Moved into a Project that
/// gives that alias to another name, the text never restores that name
/// there: the forgotten alias is rewritten to one the Project never gave,
/// which stays reserved and restores nothing.
#[test]
fn a_forgotten_alias_a_moved_text_shows_never_names_another_where_it_goes() {
    let folder = Folder::new();
    let vault = folder.open();
    let (lease_project, lease) = saved(
        &vault,
        "PERSON_1 met PERSON_2.",
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
        ],
        "Lease",
    );
    let boris = (vault.project(&lease_project).unwrap().mapping)
        .identity_named("PERSON_2")
        .unwrap()
        .id
        .clone();
    vault
        .update_project(&lease_project, |p| assert!(p.forget_identity(&boris)))
        .unwrap();
    let (memo_project, _) = saved(
        &vault,
        "PERSON_2 wrote.",
        &[
            person("PERSON_1", &["Dmitry Orlov"]),
            person("PERSON_2", &["Clara Moss"]),
        ],
        "Memo",
    );
    vault.move_document(&lease, Some(&memo_project)).unwrap();
    let moved = text(&vault, &lease);
    let restored = restored_in(&vault, &memo_project, &moved);
    assert!(
        !restored.contains("Clara Moss") && !restored.contains("Dmitry Orlov"),
        "{moved:?} restores as {restored:?}"
    );
    assert!(restored.starts_with("Anna Petrova met "), "{restored:?}");
    let mapping = vault.project(&memo_project).unwrap().mapping;
    assert_aliases_unique(&mapping);
    let stray = moved
        .strip_prefix("PERSON_3 met ")
        .or(moved.strip_prefix("PERSON_4 met "));
    let stray = stray
        .and_then(|s| s.strip_suffix('.'))
        .expect(&moved)
        .to_string();
    assert!(
        mapping.reserved_aliases().contains(&stray),
        "{stray} is reserved there"
    );
}

/// The same alias moved into a Project that has not given it: it stays
/// reserved there, so no name arriving later takes it (#1550).
#[test]
fn a_forgotten_alias_a_moved_text_shows_stays_reserved_where_it_goes() {
    let folder = Folder::new();
    let vault = folder.open();
    let (lease_project, lease) = saved(
        &vault,
        "PERSON_1 met PERSON_2.",
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
        ],
        "Lease",
    );
    let boris = (vault.project(&lease_project).unwrap().mapping)
        .identity_named("PERSON_2")
        .unwrap()
        .id
        .clone();
    vault
        .update_project(&lease_project, |p| assert!(p.forget_identity(&boris)))
        .unwrap();
    let empty = new_project(&vault, "Empty", &[]);
    vault.move_document(&lease, Some(&empty.id)).unwrap();
    assert_eq!(text(&vault, &lease), "PERSON_1 met PERSON_2.");
    assert!(
        (vault.project(&empty.id).unwrap().mapping)
            .reserved_aliases()
            .contains(&"PERSON_2".to_string())
    );
    let (_, note) = saved(
        &vault,
        "PERSON_2 wrote.",
        &[person("PERSON_2", &["Clara Moss"])],
        "Note",
    );
    vault.move_document(&note, Some(&empty.id)).unwrap();
    assert_ne!(text(&vault, &note), "PERSON_2 wrote.", "renumbered");
    assert_eq!(
        restored_in(&vault, &empty.id, &text(&vault, &lease)),
        "Anna Petrova met PERSON_2."
    );
    assert_aliases_unique(&vault.project(&empty.id).unwrap().mapping);
}

/// A forgotten Document's name and its Project, as a Forget leaves them:
/// the text "{text}" in Project "Lease" whose `names` are saved there, the
/// identity named `forget` forgotten.
fn forgotten_in(
    vault: &Vault,
    text: &str,
    names: &[ExportedIdentity],
    forget: &[&str],
) -> (String, String) {
    let (project, document) = saved(vault, text, names, "Lease");
    let ids: Vec<String> = forget
        .iter()
        .map(|alias| {
            (vault.project(&project).unwrap().mapping)
                .identity_named(alias)
                .unwrap()
                .id
                .clone()
        })
        .collect();
    vault
        .update_project(&project, |p| {
            for id in &ids {
                assert!(p.forget_identity(id));
            }
        })
        .unwrap();
    (project, document)
}

/// A forgotten custom alias a restore reads as a generated one
/// ("PERSON-1" as PERSON_1) is rewritten, though no name holds it as
/// written: where it goes, PERSON_1 names Clara (#1550, review finding 2).
#[test]
fn a_forgotten_custom_alias_read_as_generated_never_names_another() {
    let folder = Folder::new();
    let vault = folder.open();
    let mut boris = person("PERSON-1", &["Boris Ivanov"]);
    boris.custom = true;
    let (_, lease) = forgotten_in(&vault, "PERSON-1 wrote.", &[boris], &["PERSON-1"]);
    let (memo, _) = saved(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Clara Moss"])],
        "Memo",
    );
    vault.move_document(&lease, Some(&memo)).unwrap();
    let moved = text(&vault, &lease);
    let restored = restored_in(&vault, &memo, &moved);
    assert!(
        !restored.contains("Clara Moss"),
        "{moved:?} restores as {restored:?}"
    );
    assert_aliases_unique(&vault.project(&memo).unwrap().mapping);
}

/// Only the forgotten alias as written is rewritten: a heading "Date 1"
/// a restore would read as DATE_1 stays (#1550, review finding 3).
#[test]
fn a_move_rewrites_a_forgotten_alias_only_as_written() {
    let folder = Folder::new();
    let vault = folder.open();
    let date = identity("DATE_1", Category::Date, &["1 May 1990"]);
    let (_, lease) = forgotten_in(&vault, "Date 1. Born DATE_1.", &[date], &["DATE_1"]);
    let (memo, _) = saved(
        &vault,
        "DATE_1.",
        &[identity("DATE_1", Category::Date, &["2 June 1991"])],
        "Memo",
    );
    vault.move_document(&lease, Some(&memo)).unwrap();
    let moved = text(&vault, &lease);
    assert!(moved.starts_with("Date 1. Born DATE_"), "{moved:?}");
    assert_ne!(
        moved, "Date 1. Born DATE_1.",
        "the alias as written is rewritten"
    );
    let rewritten = moved.strip_prefix("Date 1. Born ").unwrap().to_string();
    let restored = restored_in(&vault, &memo, &moved);
    assert!(
        restored.ends_with(&format!("Born {rewritten}")),
        "{restored:?}"
    );
}

/// Two forgotten aliases stay two: one that clashes takes a number the
/// other, which stays, does not hold (#1550, review finding 6).
#[test]
fn two_forgotten_aliases_never_become_one() {
    let folder = Folder::new();
    let vault = folder.open();
    let (_, lease) = forgotten_in(
        &vault,
        "PERSON_1 met PERSON_2.",
        &[
            person("PERSON_1", &["Anna Petrova"]),
            person("PERSON_2", &["Boris Ivanov"]),
        ],
        &["PERSON_1", "PERSON_2"],
    );
    let memo = new_project(&vault, "Memo", &[person("PERSON_1", &["Clara Moss"])]);
    vault.move_document(&lease, Some(&memo.id)).unwrap();
    let moved = text(&vault, &lease);
    let (first, second) = moved
        .strip_suffix('.')
        .and_then(|s| s.split_once(" met "))
        .expect(&moved);
    assert_ne!(first, second, "{moved:?}");
    assert_ne!(first, "PERSON_1", "{moved:?}");
    assert_eq!(
        restored_in(&vault, &memo.id, &moved),
        moved,
        "restores no one"
    );
}

/// Undo of a move that rewrote a forgotten alias brings the alias back:
/// the Project it returns to forgot that name under the same id (#1550,
/// review finding 5).
#[test]
fn undoing_a_move_gives_a_rewritten_forgotten_alias_back() {
    let folder = Folder::new();
    let vault = folder.open();
    let (_, lease) = forgotten_in(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Boris Ivanov"])],
        &["PERSON_1"],
    );
    let memo = new_project(&vault, "Memo", &[person("PERSON_1", &["Clara Moss"])]);
    let moved = vault.move_document(&lease, Some(&memo.id)).unwrap();
    assert_ne!(text(&vault, &lease), "PERSON_1 wrote.");
    vault.undo_move(&moved.undo).unwrap();
    assert_eq!(text(&vault, &lease), "PERSON_1 wrote.");
}

/// Review of #1576 (Gemini, finding 2): a merged group whose root id the
/// Project it joins forgot arrives under a new id, and its merged name is
/// linked into that new id, never into the forgotten one: there the
/// forgotten alias restores nothing.
#[test]
fn a_merged_group_whose_root_the_place_forgot_never_links_into_it() {
    let folder = Folder::new();
    let vault = folder.open();
    let first = new_project(
        &vault,
        "First",
        &[
            with_id(person("PERSON_1", &["Clara Moss"]), "x"),
            with_id(person("PERSON_2", &["Boris Ivanov"]), "b"),
        ],
    );
    vault
        .update_project(&first.id, |p| {
            let own = with_id(person("PERSON_2", &["Boris Ivanov"]), "b");
            let mut merged = with_id(person("PERSON_1", &["Clara Moss", "Boris Ivanov"]), "x");
            merged.previous = vec!["PERSON_2".into()];
            merged.absorbed = vec!["b".into()];
            p.mapping
                .fold_document(&[merged], &[(own, "x".into())], None);
        })
        .unwrap();
    let letter = new_document(&vault, Some(&first.id), "Letter", "PERSON_1 met PERSON_1.");
    let (second, _) = forgotten_in(
        &vault,
        "PERSON_1 wrote.",
        &[with_id(person("PERSON_1", &["Clara Moss"]), "x")],
        &["PERSON_1"],
    );
    vault.move_document(&letter, Some(&second)).unwrap();
    let mapping = vault.project(&second).unwrap().mapping;
    assert_eq!(
        restored(&mapping, "PERSON_1 wrote."),
        "PERSON_1 wrote.",
        "{mapping:?}"
    );
    let moved = text(&vault, &letter);
    let restored = restored(&mapping, &moved);
    assert!(
        restored.contains("Clara Moss") || restored.contains("Boris Ivanov"),
        "{moved:?} restores as {restored:?}"
    );
    assert_aliases_unique(&mapping);
}

/// Review of #1576 (Gemini, finding 3A): a merged group whose target's own
/// wording went as Not a name still shows, so its alias is no forgotten
/// one: it moves as the group's and restores where it goes.
#[test]
fn a_group_whose_target_lost_its_wordings_moves_as_a_live_name() {
    let folder = Folder::new();
    let vault = folder.open();
    let first = new_project(
        &vault,
        "First",
        &[
            with_id(person("PERSON_1", &["Ann Lee"]), "a"),
            with_id(person("PERSON_2", &["Bob Hart"]), "b"),
        ],
    );
    let letter = new_document(&vault, Some(&first.id), "Letter", "PERSON_2 signed.");
    vault
        .update_project(&first.id, |p| {
            let own = with_id(person("PERSON_1", &["Ann Lee"]), "a");
            let mut merged = with_id(person("PERSON_2", &["Bob Hart", "Ann Lee"]), "b");
            merged.previous = vec!["PERSON_1".into()];
            merged.absorbed = vec!["a".into()];
            p.mapping
                .fold_document(&[merged], &[(own, "b".into())], None);
            p.mapping
                .drop_wordings(&[("b".into(), "Bob Hart".into())], &letter, |_| false);
        })
        .unwrap();
    assert_eq!(
        restored_in(&vault, &first.id, "PERSON_2 signed."),
        "Ann Lee signed."
    );
    for held in [&[][..], &[person("PERSON_2", &["Clara Moss"])][..]] {
        let (to, _) = saved(&vault, "Nothing.", held, "To");
        vault.move_document(&letter, Some(&to)).unwrap();
        let moved = text(&vault, &letter);
        assert_eq!(
            restored_in(&vault, &to, &moved),
            "Ann Lee signed.",
            "{moved:?} in {:?}",
            vault.project(&to).unwrap().mapping
        );
    }
}

fn custom(alias: &str, originals: &[&str]) -> ExportedIdentity {
    ExportedIdentity {
        custom: true,
        ..person(alias, originals)
    }
}

/// `moved`'s first word, the alias it shows: reserved in `mapping`, and a
/// name `mapping` gives next never restores it.
fn assert_shown_alias_kept(mapping: &Mapping, moved: &str) {
    let shown = moved.split(' ').next().unwrap();
    assert!(
        mapping.reserved_aliases().iter().any(|a| a == shown),
        "{shown:?} is reserved in {mapping:?}"
    );
    let mut later = mapping.clone();
    later.merge(&[person(&mapping.next_alias(Category::Person), &["Zoe Kent"])]);
    let restored = restored(&later, moved);
    assert!(
        !restored.contains("Zoe Kent"),
        "{moved:?} restores as {restored:?}"
    );
}

/// Review of #1576 (Gemini, finding 3B): a forgotten alias inside a live
/// custom one ("WITNESS" in "KEY-WITNESS") is the live one's text, never
/// rewritten as a stray.
#[test]
fn a_forgotten_alias_inside_a_live_one_is_never_rewritten() {
    let folder = Folder::new();
    let vault = folder.open();
    let (_, letter) = forgotten_in(
        &vault,
        "KEY-WITNESS signed.",
        &[
            custom("WITNESS", &["Boris Ivanov"]),
            custom("KEY-WITNESS", &["Clara Moss"]),
        ],
        &["WITNESS"],
    );
    let (to, _) = saved(
        &vault,
        "Nothing.",
        &[custom("WITNESS", &["Dmitry Orlov"])],
        "To",
    );
    vault.move_document(&letter, Some(&to)).unwrap();
    let moved = text(&vault, &letter);
    assert_eq!(
        restored_in(&vault, &to, &moved),
        "Clara Moss signed.",
        "{moved:?}"
    );
}

/// Review of #1576 (Gemini, finding 4A): a forgotten custom alias where
/// the place forgot a name with that generated reading but holds the
/// custom alias live never restores as the live name.
#[test]
fn a_forgotten_custom_alias_a_live_one_holds_there_is_rewritten() {
    let folder = Folder::new();
    let vault = folder.open();
    let (_, letter) = forgotten_in(
        &vault,
        "PERSON-1 wrote.",
        &[custom("PERSON-1", &["Boris Ivanov"])],
        &["PERSON-1"],
    );
    let (to, _) = forgotten_in(
        &vault,
        "PERSON_1 and PERSON-1.",
        &[
            person("PERSON_1", &["Anna Petrova"]),
            custom("PERSON-1", &["Clara Moss"]),
        ],
        &["PERSON_1"],
    );
    vault.move_document(&letter, Some(&to)).unwrap();
    let moved = text(&vault, &letter);
    let restored = restored_in(&vault, &to, &moved);
    assert!(
        !restored.contains("Clara Moss"),
        "{moved:?} restores as {restored:?}"
    );
}

/// Review of #1576 (Gemini, finding 4B): one where the place forgot only
/// the generated reading stays reserved as it reads in the text.
#[test]
fn a_forgotten_custom_alias_read_as_a_forgotten_one_there_stays_reserved() {
    let folder = Folder::new();
    let vault = folder.open();
    let (_, letter) = forgotten_in(
        &vault,
        "PERSON-1 wrote.",
        &[custom("PERSON-1", &["Boris Ivanov"])],
        &["PERSON-1"],
    );
    let (to, _) = forgotten_in(
        &vault,
        "PERSON_1 wrote.",
        &[person("PERSON_1", &["Anna Petrova"])],
        &["PERSON_1"],
    );
    vault.move_document(&letter, Some(&to)).unwrap();
    let moved = text(&vault, &letter);
    assert_shown_alias_kept(&vault.project(&to).unwrap().mapping, &moved);
}

/// Review of #1576 (Gemini, finding 4C): a forgotten custom alias holding
/// a generated one ("MR-PERSON_1") or a generated one in another spelling
/// ("PERSON_01") never restores as a name the place has or gives.
#[test]
fn a_forgotten_custom_alias_holding_a_generated_one_never_names_another() {
    for alias in ["MR-PERSON_1", "PERSON_01"] {
        let folder = Folder::new();
        let vault = folder.open();
        let (_, letter) = forgotten_in(
            &vault,
            &format!("{alias} wrote."),
            &[custom(alias, &["Boris Ivanov"])],
            &[alias],
        );
        let (to, _) = saved(&vault, "Nothing.", &[], "To");
        vault.move_document(&letter, Some(&to)).unwrap();
        let moved = text(&vault, &letter);
        assert_shown_alias_kept(&vault.project(&to).unwrap().mapping, &moved);
        let (held, _) = saved(
            &vault,
            "PERSON_1.",
            &[person("PERSON_1", &["Clara Moss"])],
            "Held",
        );
        vault.move_document(&letter, Some(&held)).unwrap();
        let moved = text(&vault, &letter);
        let restored = restored_in(&vault, &held, &moved);
        assert!(
            !restored.contains("Clara Moss"),
            "{alias}: {moved:?} restores as {restored:?}"
        );
    }
}

/// Review of #1576 (Gemini, finding 4D): two forgotten aliases never
/// become one where the place forgot one of them under another alias.
#[test]
fn two_forgotten_aliases_stay_two_where_one_was_forgotten_as_the_other() {
    let folder = Folder::new();
    let vault = folder.open();
    let (_, letter) = forgotten_in(
        &vault,
        "PERSON_2 met PERSON_1.",
        &[
            with_id(person("PERSON_1", &["Zara Lane"]), "z"),
            with_id(person("PERSON_2", &["Xena Holt"]), "x"),
        ],
        &["PERSON_1", "PERSON_2"],
    );
    let (to, _) = forgotten_in(
        &vault,
        "PERSON_1 wrote.",
        &[with_id(person("PERSON_1", &["Xena Holt"]), "x")],
        &["PERSON_1"],
    );
    vault.move_document(&letter, Some(&to)).unwrap();
    let moved = text(&vault, &letter);
    let words: Vec<&str> = moved.trim_end_matches('.').split(" met ").collect();
    assert_ne!(words[0], words[1], "{moved:?}");
}
