//! A Project page's Always and Never lists through the exported `Vault`
//! (#1091, Testing Decisions seam 2), on a temp folder with an injected
//! key.
use super::*;
use crate::test_support::Scratch;
use mdoc_pii::Category as PiiCategory;

const KEY: [u8; 32] = [7; 32];

fn vault(scratch: &Scratch) -> Arc<Vault> {
    Vault::open(
        scratch.path().join("vault").display().to_string(),
        KEY.to_vec(),
    )
    .unwrap()
}

/// A Project whose lists hold "Riverside Ltd" (Always, an organization),
/// "Maya Ellison" (Always, a person) and "Plaintiff" (Never).
fn listed(vault: &Vault) -> String {
    let project = vault.create_project("Riverside".into()).unwrap();
    vault
        .store()
        .update_project(&project.id, |project| {
            project
                .lists
                .add_always("Riverside Ltd", PiiCategory::Organization);
            project
                .lists
                .add_always("Maya Ellison", PiiCategory::Person);
            project.lists.add_never("Plaintiff");
        })
        .unwrap();
    project.id
}

fn always(page: &ProjectPage) -> Vec<(&str, Category)> {
    (page.always.iter())
        .map(|entry| (entry.wording.as_str(), entry.category))
        .collect()
}

#[test]
fn a_project_page_shows_its_always_and_never_lists() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let id = listed(&vault);
    let page = vault.project_page(id).unwrap();
    assert_eq!(
        always(&page),
        [
            ("Riverside Ltd", Category::Organization),
            ("Maya Ellison", Category::Person)
        ]
    );
    assert_eq!(page.never, ["Plaintiff"]);

    // A new Project's lists are empty.
    let empty = vault.create_project("Empty".into()).unwrap();
    let page = vault.project_page(empty.id).unwrap();
    assert!(page.always.is_empty() && page.never.is_empty());
}

#[test]
fn remove_listed_takes_a_wording_off_one_list_only() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let id = listed(&vault);

    // Compared as the lists compare: case and spacing aside.
    vault
        .remove_listed(id.clone(), " maya   ELLISON ".into(), true)
        .unwrap();
    let page = vault.project_page(id.clone()).unwrap();
    assert_eq!(always(&page), [("Riverside Ltd", Category::Organization)]);
    assert_eq!(page.never, ["Plaintiff"], "Never is untouched");

    // A Never wording is not on Always, so removing it there does nothing.
    vault
        .remove_listed(id.clone(), "Plaintiff".into(), true)
        .unwrap();
    assert_eq!(vault.project_page(id.clone()).unwrap().never, ["Plaintiff"]);

    vault
        .remove_listed(id.clone(), "plaintiff".into(), false)
        .unwrap();
    let page = vault.project_page(id.clone()).unwrap();
    assert!(page.never.is_empty());
    assert_eq!(always(&page), [("Riverside Ltd", Category::Organization)]);

    // Kept for a fresh handle: the change is in the Vault.
    drop(vault);
    let reopened = self::vault(&scratch);
    let page = reopened.project_page(id).unwrap();
    assert_eq!(always(&page), [("Riverside Ltd", Category::Organization)]);
    assert!(page.never.is_empty());
}

#[test]
fn removing_a_wording_not_listed_writes_nothing() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let id = listed(&vault);
    let before = vault.store().project(&id).unwrap().revision;
    vault
        .remove_listed(id.clone(), "Nobody".into(), true)
        .unwrap();
    vault
        .remove_listed(id.clone(), "Nobody".into(), false)
        .unwrap();
    assert_eq!(vault.store().project(&id).unwrap().revision, before);

    assert!(
        vault
            .remove_listed("0".repeat(32), "Plaintiff".into(), false)
            .is_err(),
        "a Project that is not there is refused"
    );
}

/// A Project page reads its names in time linear in the mapping
/// (#1653 item 10): each root found once and each group gathered once,
/// not a scan of the mapping per name or per member. Three shapes: one in
/// five names merged into the name before it, one chain of merges, one
/// group of every name. Each page is timed against loading its Project,
/// which it includes, so the bound holds on a slow runner: 1.2-1.6 times
/// the load here, against 46 (the group) and 200 (the chain) when each
/// walk and each member scanned again.
#[test]
fn a_project_page_reads_a_large_mapping_linearly() {
    const GROUP: usize = 40_000;
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let id = |n: usize| format!("{n:032x}");
    let page = |shape: &str, names: usize, into: &dyn Fn(usize) -> Option<usize>| {
        let project = vault.create_project(shape.into()).unwrap();
        vault
            .store()
            .update_project(&project.id, |project| {
                project.mapping.identities = (0..names)
                    .map(|n| mdoc_vault::Identity {
                        id: id(n),
                        alias: format!("PERSON_{}", n + 1),
                        previous: Vec::new(),
                        category: "PERSON".into(),
                        custom: false,
                        originals: vec![format!("Name {n}")],
                        not_a_name_by: None,
                        folded: Vec::new(),
                        merged_into: into(n).map(id),
                    })
                    .collect();
            })
            .unwrap();
        let started = std::time::Instant::now();
        vault.store().project(&project.id).unwrap();
        let load = started.elapsed();
        let started = std::time::Instant::now();
        let page = vault.project_page(project.id).unwrap();
        let took = started.elapsed();
        let bound = load * 4 + std::time::Duration::from_millis(50);
        assert!(
            took < bound,
            "{shape}: {names} names read in {took:?}, loaded in {load:?}"
        );
        page.names
    };

    let fifths = page("fifths", 10_000, &|n| (n % 5 == 4).then(|| n - 1));
    assert_eq!(fifths.len(), 8_000, "one row per group");
    let merged = fifths.iter().find(|name| name.alias == "PERSON_4").unwrap();
    assert_eq!(merged.originals, ["Name 3", "Name 4"]);

    let chain = page("chain", 10_000, &|n| (n + 1 < 10_000).then_some(n + 1));
    assert_eq!(chain.len(), 1);
    assert_eq!(chain[0].alias, "PERSON_10000");
    assert_eq!(chain[0].originals.len(), 10_000);

    let group = page("group", GROUP, &|n| (n > 0).then_some(0));
    assert_eq!(group.len(), 1);
    assert_eq!(group[0].originals.len(), GROUP);
}
