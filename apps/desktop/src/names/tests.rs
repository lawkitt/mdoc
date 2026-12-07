//! The names list's own rules, on a Project's table in a test Vault. The
//! table's rules (refusals, merges, undo) are the Vault's, tested with its
//! names (`mdoc_vault`, names/rules.rs).
use super::{Names, list};
use mdoc_pii::Category;
use mdoc_vault::{NewProject, Owner, Vault, VaultNames};
use std::collections::HashSet;
use std::sync::Arc;

/// Ann and Bob, people; Acme, an organization holding Ann's wording too.
/// The Vault's folder goes with the first value.
fn table() -> (tempfile::TempDir, Arc<VaultNames>, [String; 3]) {
    let folder = tempfile::tempdir().unwrap();
    let vault = Vault::open(folder.path(), &[1; 32]).unwrap();
    let project = vault
        .create_project(NewProject {
            name: "Lee".into(),
            colour: None,
            pinned: false,
        })
        .unwrap();
    let names = vault.names(&Owner::Project(project.id)).unwrap();
    let new = |category, wordings: &[&str]| {
        names.new_name(category, wordings, None).unwrap()[0]
            .name
            .clone()
    };
    let ids = [
        new(Category::Person, &["Ann Lee"]),
        new(Category::Person, &["Bob Roe", "B. Roe"]),
        new(Category::Organization, &["Acme", "Ann Lee"]),
    ];
    (folder, names, ids)
}

#[test]
fn rows_mark_unused_names_duplicates_across_categories_and_members() {
    let (_folder, names, [a, b, c]) = table();
    names.merge(&b, &a).unwrap();
    let in_use: HashSet<String> = [b.clone()].into();
    let rows = list::rows(&names.names(), &in_use);
    let ids: Vec<_> = rows.iter().map(|r| r.name.id.clone()).collect();
    assert_eq!(ids, [a.clone(), c.clone()]);
    let members: Vec<_> = rows[0].members.iter().map(|m| m.id.clone()).collect();
    assert_eq!(members, [b]);
    assert_eq!((rows[0].unused, rows[1].unused), (false, true));
    assert_eq!(rows[0].duplicates.len(), 1);
    assert_eq!(rows[0].duplicates[0].other.id, c);
    assert_eq!(&*rows[0].duplicates[0].wording, "Ann Lee");
    assert_eq!(rows[1].duplicates[0].other.id, a);

    names.forget(&c).unwrap();
    let rows = list::rows(&names.names(), &in_use);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].duplicates.is_empty());
}

/// A Project's names as its clipboard source restores with them: a merged
/// name's token restores to its group's primary wording, the fullest of
/// the name it shows as even when a member's is fuller (Decision 58), and
/// a member's wording pseudonymizes to its group's alias (Codex on #1708).
#[test]
fn a_projects_known_names_restore_and_pseudonymize_as_their_group() {
    let (_folder, names, _) = table();
    let new = |wordings: &[&str]| {
        names.new_name(Category::Person, wordings, None).unwrap()[0]
            .name
            .clone()
    };
    let (bob, robert) = (new(&["Bob"]), new(&["Robert Hart"]));
    names.merge(&robert, &bob).unwrap();
    let alias = |id: &str| names.name(id).unwrap().alias;
    let map = mdoc_pii::restore::RestoreMap::from_names(names.table().views());
    let text = format!("{} met {}.", alias(&bob), alias(&robert));
    let mut out = text.clone();
    for (range, value) in map.restore(&text).edits.iter().rev() {
        out.replace_range(range.clone(), value);
    }
    assert_eq!(out, "Bob met Bob.");
    assert_eq!(
        map.pseudonymize("Robert Hart called.").0,
        format!("{} called.", alias(&bob))
    );
}

/// A live group root with no wording, as a move can leave one: it stays in
/// a Project's names, its members' tokens follow it, and it restores to the
/// fullest of its members' wordings (Codex on #1708).
#[test]
fn a_root_with_no_wording_stays_and_restores_its_members_fullest() {
    let name =
        |id: &str, alias: &str, wordings: &[&str], into: Option<&str>| mdoc_vault::names::Name {
            id: id.into(),
            alias: alias.into(),
            custom: false,
            earlier: Vec::new(),
            category: Category::Person,
            wordings: wordings.iter().map(|w| Some(w.to_string())).collect(),
            merged_into: into.map(Into::into),
            changed: 0,
        };
    let table = mdoc_vault::NamesTable {
        names: vec![
            name("a", "PERSON_1", &[], None),
            name("b", "PERSON_2", &["Bo"], Some("a")),
            name("c", "PERSON_3", &["Bo Lind"], Some("b")),
        ],
        ..Default::default()
    };
    let map = mdoc_pii::restore::RestoreMap::from_names(table.views());
    let text = "PERSON_1, PERSON_2, PERSON_3";
    let mut out = text.to_string();
    for (range, value) in map.restore(text).edits.iter().rev() {
        out.replace_range(range.clone(), value);
    }
    assert_eq!(out, "Bo Lind, Bo Lind, Bo Lind");
    assert_eq!(map.pseudonymize("Bo Lind left.").0, "PERSON_1 left.");
}
