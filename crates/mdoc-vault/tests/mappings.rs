//! Mappings in the Vault through its public interface (#1091, Testing
//! Decisions, seam 1: move and alias reconciliation, Project deletion):
//! the desktop's earlier mapping tests and the mobile core's move tests
//! (`mdoc_ffi::document_session`), with Document ids in place of paths and
//! Unfiled beside Projects.
use mdoc_pii::{Category, restore::ExportedIdentity, restore::RestoreMap};
use mdoc_vault::{
    DocumentOrigin, Fault, FaultHook, Identity, Mapping, NewDocument, NewProject, ObjectKind,
    Project, ProjectDocuments, Saved, SourceKind, Stage, UserLists, Vault, VaultError,
};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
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
        dismissed_hint_ids: Vec::new(),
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

// Unfiled.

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

/// A crash at any write of a move into a new Project leaves it whole or
/// not at all: the document in the new Project, or where it was with no
/// new Project behind (#1527 Decision 38).
#[test]
fn a_crash_moving_into_a_new_project_loses_nothing() {
    for at in 0.. {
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
        let steps = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hook: FaultHook = {
            let steps = steps.clone();
            Arc::new(move |_| match steps.fetch_add(1, Ordering::SeqCst) == at {
                true => Fault::Crash,
                false => Fault::Continue,
            })
        };
        let vault = Vault::open_with_hook(&folder.root, &KEY, hook).unwrap();
        let new = NewProject {
            name: "New".into(),
            ..NewProject::default()
        };
        let moved = vault.move_document_to_new_project(&letter, new);
        let crashed = matches!(moved, Err(VaultError::Crashed));
        assert!(crashed || moved.is_ok(), "{moved:?}");
        drop(vault);
        let vault = folder.open();
        let others: Vec<_> = (vault.projects().into_iter())
            .filter(|p| p.id != project)
            .collect();
        match others.as_slice() {
            [] => assert_eq!(
                ids_in(&vault, Some(&project)),
                std::slice::from_ref(&letter),
                "crash at write {at}"
            ),
            [new] => {
                assert_eq!(new.name, "New");
                assert_eq!(ids_in(&vault, Some(&new.id)), std::slice::from_ref(&letter));
                assert!(ids_in(&vault, Some(&project)).is_empty());
            }
            more => panic!("crash at write {at}: {more:?}"),
        }
        if !crashed {
            break;
        }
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
            // Before the second move's commit lands.
            let commit = step.kind == ObjectKind::Commit && step.stage == Stage::BeforeRename;
            if commit && writes.fetch_add(1, Ordering::SeqCst) == 1 {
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

fn custom(alias: &str, originals: &[&str]) -> ExportedIdentity {
    ExportedIdentity {
        custom: true,
        ..person(alias, originals)
    }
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

/// `exported` finds each group once (#1653 item 10) and gives what
/// `export_of` gives each identity: chains of merges, a loop and walks
/// into it before and after it, a merge into a missing id, a repeated id
/// and a group whose root has no wording left.
#[test]
fn exported_is_export_of_each_identity() {
    let raw = |id: &str, originals: &[&str], into: Option<&str>| Identity {
        id: id.into(),
        alias: format!("PERSON_{}", id.len()),
        previous: vec![format!("P_{id}")],
        category: "PERSON".into(),
        custom: false,
        originals: originals.iter().map(|o| o.to_string()).collect(),
        not_a_name_by: None,
        folded: vec![format!("f{id}")],
        merged_into: into.map(Into::into),
    };
    let mapping = Mapping {
        identities: vec![
            raw("i", &["Ivo"], Some("e")),
            raw("c", &["Cy"], Some("b")),
            raw("a", &[], None),
            raw("b", &["Bo", "Cy"], Some("a")),
            raw("d", &["Di"], Some("e")),
            raw("e", &["Ed"], Some("d")),
            raw("f", &["Fa"], Some("missing")),
            raw("a", &["Second a"], None),
            raw("g", &["Gi"], Some("g")),
            raw("h", &["Hal"], Some("d")),
        ],
        ..Mapping::default()
    };
    let one_by_one: Vec<_> = (mapping.identities.iter())
        .filter_map(|identity| mapping.export_of(&identity.id))
        .collect();
    assert_eq!(mapping.exported(), one_by_one);
    let ids: Vec<_> = one_by_one.iter().map(|e| e.id.as_str()).collect();
    // The loop's walk stops after one step per identity, an even count
    // here, so d and e each end on themselves; a repeated id exports the
    // first record of it.
    assert_eq!(ids, ["a", "d", "e", "f", "a", "g"]);
    assert_eq!(
        one_by_one[0].originals.len(),
        2,
        "a's wordings are its group's"
    );
}
