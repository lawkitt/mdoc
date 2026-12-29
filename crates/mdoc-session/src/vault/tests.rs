//! The exported `Vault` (#1091, Testing Decisions seam 2), on a temp folder
//! with an injected key.
use super::*;
use crate::test_support::Scratch;

const KEY: [u8; 32] = [7; 32];

fn vault(scratch: &Scratch) -> Arc<Vault> {
    Vault::open(
        scratch.path().join("vault").display().to_string(),
        KEY.to_vec(),
    )
    .unwrap()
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
