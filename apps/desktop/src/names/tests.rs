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
