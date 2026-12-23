//! Removing a wording from a Project's Always or Never list through the
//! exported `Vault` (#1091, Testing Decisions seam 2), on a temp folder
//! with an injected key.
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

/// Delete Project as it was asked about: a document or a reply it holds by
/// now that the question did not count stops it, whichever answer, and
/// everything stays (#2041).
#[test]
fn a_project_changed_since_the_question_is_not_deleted() {
    for documents in [ProjectDocuments::MoveToUnfiled, ProjectDocuments::Delete] {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let reply = |title: &str| {
            let id = project.clone();
            let from = SharedFrom::Project { id };
            (vault.save_reply(from, title.into(), None, "Noted.".into())).unwrap()
        };
        let first = reply("First").id;
        let late = reply("Late").id;
        let delete = |replies: &[&String]| {
            let replies = replies.iter().map(|id| (*id).clone()).collect();
            (vault.delete_project_with(project.clone(), documents, Vec::new(), replies)).unwrap()
        };
        assert!(!delete(&[&first]));
        assert_eq!(vault.replies_of_project(project.clone()).len(), 2);
        assert!(delete(&[&first, &late]));
        assert!(vault.projects().is_empty());
    }
}
