//! A document mdoc makes by restoring an AI's text (#2082): it holds a real
//! name only where a review finds it again, and elsewhere the alias, which
//! still says who it is.
use super::*;
use crate::vault::Readiness;
use mdoc_pii::names::Names;
use mdoc_vault::{Exit, NewDelivery, SharedFrom};

pub(super) const ANNA: &str = "Anna Petrova";

/// How a restored text becomes a document.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum By {
    /// Promote to Document, of a reply saved in a Project or Unfiled.
    Promote { filed: bool },
    /// A connected app's answer, landed as a document.
    Delivery,
}

pub(super) const WAYS: [By; 3] = [
    By::Promote { filed: true },
    By::Promote { filed: false },
    By::Delivery,
];

/// What [`made`] gives: the letter, the document its answer became, and
/// their Project.
pub(super) struct Made {
    pub letter: String,
    pub id: String,
    pub project: Option<String>,
}

/// `name` replaced in a letter that left for an AI, whose answer `reply`
/// became a document.
pub(super) fn made(vault: &Arc<Vault>, name: &str, reply: &str, by: By) -> Made {
    let filed = by != By::Promote { filed: false };
    let project = filed.then(|| vault.create_project("Lease".into()).unwrap().id);
    let text = format!("{name} signed.");
    let (_, letter) = saved(vault, project.as_deref(), &text, &[name], "Letter");
    let letter = letter.id;
    let store = vault.store();
    let id = if let (By::Delivery, Some(project)) = (by, &project) {
        let read = store.text_for_ai_in(project, &letter).unwrap();
        let exit = Exit::Connector {
            project,
            app: "Claude",
            document: &letter,
            part: None,
            at: read.at,
            text: &read.checked.unwrap().markdown,
            request: None,
        };
        store.exit(exit).unwrap();
        let delivery = NewDelivery {
            read: vec![letter.clone()],
            title: None,
            app: "Claude".into(),
            markdown: reply.into(),
            as_document: true,
        };
        let landed = store.deliver_in(project, delivery).unwrap();
        landed.document.unwrap()
    } else {
        vault.text_for_ai(letter.clone()).unwrap();
        let from = SharedFrom::Document(letter.clone());
        let saved = store.save_shared_reply(&from, "Reply".into(), None, reply.into());
        let saved = saved.unwrap().id;
        // Reading it still shows the name.
        assert!(store.restore_reply(&saved).unwrap().text.contains(name));
        store.promote_reply(&saved).unwrap().id
    };
    Made {
        letter,
        id,
        project,
    }
}

/// Document `id` scanned with nothing found, every proposal replaced, and
/// copied for AI: what leaves.
pub(super) fn sent(vault: &Arc<Vault>, id: &str) -> String {
    let (session, _) = reopened(vault, id);
    session.add_candidates(Vec::new()).unwrap();
    if !session.snapshot().unwrap().mentions.is_empty() {
        session.replace_all().unwrap();
    }
    session.save_pending_into_vault(vault.clone()).unwrap();
    assert_eq!(vault.readiness(id.into()).unwrap(), Readiness::Ready);
    vault.text_for_ai(id.into()).unwrap()
}

/// `reply` to Document `id`, restored.
pub(super) fn answered(vault: &Vault, id: &str, reply: &str) -> String {
    let from = SharedFrom::Document(id.into());
    let store = vault.store();
    let saved = store.save_shared_reply(&from, "Reply".into(), None, reply.into());
    store.restore_reply(&saved.unwrap().id).unwrap().text
}

/// The document never holds a name no review could find: as a part of a
/// longer word, as written or as a character reference reads, the alias
/// stays. It gets Ready, and no name leaves.
#[test]
fn a_restored_name_no_review_would_find_stays_its_alias() {
    let left = [
        ("Петров", "PERSON_1у передали."),
        ("Петров", "- [ ] замPERSON_1 подписал"),
        ("Петров", "&#1103;PERSON_1 подписал."),
        ("أحمد", "وPERSON_1 وقع."),
        (ANNA, "3PERSON_1 agreed."),
    ];
    let restored = [
        (ANNA, "PERSON_1 agreed."),
        (ANNA, "契約「PERSON_1」と**PERSON_1**、PERSON_1。"),
        (ANNA, "Tom &amp; PERSON_1 agreed."),
        ("田中太郎", "| 名 |\n|---|\n| PERSON_1 |"),
        (ANNA, "契約PERSON_1と締結。"),
        (ANNA, "- [ ] 由PERSON_1签署"),
        (ANNA, "&#1103;PERSON_1 agreed."),
        ("Tanaka", "PERSON_1у передали."),
        ("Tanaka", "замPERSON_1 подписал."),
        ("田中太郎", "PERSON_1は同意した。"),
        ("Петров", "PERSON_1は同意した。"),
        ("田中太郎", "第3PERSON_1は同意した。"),
        ("Петров", "PERSON_1² agreed."),
    ];
    let rows = (left.iter().map(|row| (row, false))).chain(restored.iter().map(|r| (r, true)));
    for ((name, reply), back) in rows {
        for by in WAYS {
            let case = format!("{name} | {reply} | {by:?}");
            let scratch = Scratch::new();
            let vault = vault(&scratch);
            let id = made(&vault, name, reply, by).id;
            let text = vault.store().document(&id).unwrap().markdown;
            let expected = match back {
                true => reply.replace("PERSON_1", name),
                false => reply.to_string(),
            };
            assert_eq!(text, expected, "{case}");
            assert!(sent(&vault, &id).ends_with(reply), "{case}");
        }
    }
    // Each place by itself.
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let reply = "PERSON_1у передали. PERSON_1 agreed.";
    let id = made(&vault, "Петров", reply, WAYS[0]).id;
    let text = vault.store().document(&id).unwrap().markdown;
    assert_eq!(text, "PERSON_1у передали. Петров agreed.");
}

/// Copied for AI, that document's alias still restores: in a reply to it,
/// and in one to the letter, whose Project it shares; also once the name
/// was merged, or the document moved. A renamed person's, whose earlier
/// alias may be the text's own word, and a forgotten one's name no one.
#[test]
fn an_alias_left_in_a_document_still_restores_once_copied() {
    let reply = "PERSON_1 agreed.";
    let left = ["PERSON_1у передали.", "3PERSON_1 передали."];
    for (by, left) in WAYS.into_iter().flat_map(|by| left.map(|left| (by, left))) {
        for step in ["none", "rename", "merge", "move", "forget"] {
            let case = format!("{left} {by:?} {step}");
            let scratch = Scratch::new();
            let vault = vault(&scratch);
            let made = made(&vault, "Петров", left, by);
            let mut shows = "Петров";
            match (step, &made.project) {
                ("rename", Some(project)) => {
                    let anna = vault.project_names(project.clone()).unwrap()[0].id.clone();
                    let owner = mdoc_vault::Owner::Project(project.clone());
                    let names = vault.store().names(&owner).unwrap();
                    names.rename(&anna, "CLIENT").unwrap();
                    shows = "PERSON_1";
                }
                ("merge", Some(project)) => {
                    saved(
                        &vault,
                        Some(project),
                        "Bob Hart paid.",
                        &["Bob Hart"],
                        "Paid",
                    );
                    let owner = mdoc_vault::Owner::Project(project.clone());
                    let names = vault.store().names(&owner).unwrap();
                    let id = |alias: &str| names.alias_holder(alias).unwrap();
                    let (anna, bob) = (id("PERSON_1"), id("PERSON_2"));
                    vault.merge_name(project.clone(), anna, bob).unwrap();
                    shows = "Bob Hart";
                }
                ("move", project) => {
                    let to = match project {
                        Some(_) => None,
                        None => Some(vault.create_project("Other".into()).unwrap().id),
                    };
                    vault.move_document(made.id.clone(), to, vec![]).unwrap();
                }
                ("forget", Some(project)) => {
                    let anna = vault.project_names(project.clone()).unwrap()[0].id.clone();
                    forget_group(&vault, project, &anna).unwrap();
                    shows = "PERSON_1";
                }
                _ => {}
            }
            assert!(sent(&vault, &made.id).ends_with(left), "{case}");
            for to in [&made.id, &made.letter] {
                let expected = reply.replace("PERSON_1", shows);
                assert_eq!(answered(&vault, to, reply), expected, "{case}");
            }
        }
    }
}

/// An Unfiled document's own names decide, not the letter's: one it does not
/// have, "Gala Anna", hides no part of the name put back.
#[test]
fn a_new_documents_own_names_decide_what_it_finds() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let text = "Anna Petrova met Gala Anna.";
    let (_, letter) = saved(&vault, None, text, &[ANNA, "Gala Anna"], "Letter");
    let sent = vault.text_for_ai(letter.id.clone()).unwrap();
    assert!(sent.ends_with("PERSON_1 met PERSON_2."), "{sent}");
    let store = vault.store();
    let from = SharedFrom::Document(letter.id);
    let reply = "Gala PERSON_1 agreed.";
    let saved = store.save_shared_reply(&from, "Reply".into(), None, reply.into());
    let new = store.promote_reply(&saved.unwrap().id).unwrap();
    assert_eq!(new.markdown, "Gala Anna Petrova agreed.");
}
