//! The ids an app holds a review's names by: a name's own id, and a key of
//! the session for a find whose name could not be written.
use super::{super::super::ReviewAction, *};
use crate::ReviewError;
use std::sync::atomic::AtomicBool;

/// A letter's finds were forgotten in its Project, and the disk refuses
/// them new names as it opens: they have none. The app can still name one
/// to the review by its id, and the Vault takes that id for no name,
/// wherever it takes one.
#[test]
fn a_find_with_no_name_is_no_name_to_the_vault() {
    let scratch = Scratch::new();
    let project = vault(&scratch).create_project("Lease".into()).unwrap().id;
    saved(
        &vault(&scratch),
        Some(&project),
        "Cy left.",
        &["Cy"],
        "Memo",
    );
    let letter = session("Ann Lee met Bob Hart.", "Letter");
    (letter.join_project(vault(&scratch), project.clone())).unwrap();
    propose(&letter, &["Ann Lee", "Bob Hart"]);
    let id = letter.save_into_vault(vault(&scratch)).unwrap().id;
    let names = || vault(&scratch).project_names(project.clone()).unwrap();
    for name in names().iter().filter(|name| name.wordings != ["Cy"]) {
        forget_group(&vault(&scratch), &project, &name.id).unwrap();
    }

    let full = Arc::new(AtomicBool::new(false));
    let hook = {
        let full = full.clone();
        Arc::new(
            move |_: &mdoc_vault::WriteStep<'_>| match full.load(Ordering::SeqCst) {
                true => mdoc_vault::Fault::Crash,
                false => mdoc_vault::Fault::Continue,
            },
        )
    };
    let root = scratch.path().join("vault").display().to_string();
    let stopped = Vault::open_with_hook(root, &KEY, hook);
    full.store(true, Ordering::SeqCst);
    let letter = DocumentSession::new();
    let view = letter.open_from_vault(stopped, id.clone()).unwrap();
    let [ann, bob] = [0, 1].map(|at| view.identities[at].id.clone());

    let table = names();
    let cy = table.iter().find(|name| name.wordings == ["Cy"]).unwrap();
    let vault = vault(&scratch);
    let (at, cy) = (project.clone(), cy.id.clone());
    for refused in [
        vault.rename_name(at.clone(), ann.clone(), "WITNESS".into()),
        vault.set_name_category(at.clone(), ann.clone(), Category::Organization),
        vault.merge_name(at.clone(), ann.clone(), cy.clone()),
        vault.merge_name(at.clone(), cy.clone(), ann.clone()),
        vault.unmerge_name(at.clone(), ann.clone()),
        vault.forget_name(at.clone(), ann.clone(), vec![ann.clone()]),
        vault.forget_name(at.clone(), cy.clone(), vec![cy, ann.clone()]),
    ] {
        let why = refused.unwrap_err().to_string();
        assert_eq!(why, "That name isn't in the Vault yet.");
    }
    let moved = vault.move_document(id, None, vec![ann.clone()]);
    assert!(moved.is_err(), "{moved:?}");
    assert_eq!(names(), table);

    // The review knows them: the disk alone refuses this.
    let (from, into) = (bob, ann);
    let linked = letter.review(ReviewAction::Link { from, into });
    assert!(!matches!(linked, Ok(_) | Err(ReviewError::NotFound)));
}

/// Every find of this letter has its name, so its review gave out no
/// session key: one made up, or kept from a review before it, is no one's,
/// and links no two people.
#[test]
fn a_key_the_review_never_gave_is_no_ones() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let letter = session("Ann Lee met Bob Hart.", "Letter");
    letter.join_project(vault.clone(), project.clone()).unwrap();
    propose(&letter, &["Ann Lee", "Bob Hart"]);
    letter.save_into_vault(vault.clone()).unwrap();
    let view = letter.snapshot().unwrap();
    let table = vault.project_names(project.clone()).unwrap();
    for into in view.identities.iter().map(|row| &row.id) {
        for number in 0..20 {
            let from = format!("session-{number}");
            let into = into.clone();
            let linked = letter.review(ReviewAction::Link { from, into });
            assert!(matches!(linked, Err(ReviewError::NotFound)), "{number}");
        }
    }
    assert_eq!(vault.project_names(project).unwrap(), table);
}
