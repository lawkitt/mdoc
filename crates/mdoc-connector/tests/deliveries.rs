//! Deliveries and AI activity on a temp Vault with an injected key, with
//! no socket and no MCP (#1164 Decisions 8, 25-27):
//! a delivery names documents read under the current share or is
//! refused, a reply restores by identity, a delivered Document links back
//! to its reply, and a read that can't be recorded hands nothing out.
use mdoc_connector::{Connector, ConnectorError, Delivered, Delivery, DeliveryKind, Read};
use mdoc_pii::{Category, names::Names};
use mdoc_store::settings::AiConnectorConfig;
use mdoc_vault::{
    DocumentOrigin, NewDocument, NewProject, Owner, ProjectDocuments, Readiness, ReplyOwner,
    SourceKind, Vault,
};
use std::sync::Arc;

const KEY: [u8; 32] = [7; 32];
const ON: AiConnectorConfig = AiConnectorConfig {
    preview: true,
    open_deliveries: false,
    ask: mdoc_store::settings::AskWith::Claude,
    hotkey: mdoc_store::settings::Hotkey::COMPANION,
    hotkey_off: false,
};
const CLAUDE: &str = "Claude";

struct Fixture {
    temp: tempfile::TempDir,
    vault: Arc<Vault>,
    connector: Connector,
}

/// `wording` named in Project `project`'s table, under its next alias.
fn name_in(vault: &Vault, project: &str, wording: &str) {
    let door = vault.names(&Owner::Project(project.into())).unwrap();
    door.new_name(Category::Person, &[wording], None).unwrap();
}

fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let vault = Arc::new(Vault::open(temp.path().join("vault"), &KEY).unwrap());
    let connector = Connector::start(vault.clone(), &ON).unwrap();
    Fixture {
        temp,
        vault,
        connector,
    }
}

/// A reply delivery of `markdown`, naming `read`.
fn reply(read: &[&str], markdown: &str) -> Delivery {
    Delivery {
        kind: DeliveryKind::Reply,
        title: None,
        read: read.iter().map(|id| id.to_string()).collect(),
        markdown: markdown.into(),
    }
}

impl Fixture {
    /// A Project that knows Anna Petrova as PERSON_1.
    fn project(&self, name: &str) -> String {
        let project = (self.vault)
            .create_project(NewProject {
                name: name.into(),
                ..NewProject::default()
            })
            .unwrap()
            .id;
        name_in(&self.vault, &project, "Anna Petrova");
        project
    }

    /// A document saved as the review saves a Ready text.
    fn ready(&self, project: Option<&str>, title: &str, markdown: &str) -> String {
        let id = self.draft(project, title, markdown);
        mdoc_vault::test_support::ready_with_its_aliases(&self.vault, &id).unwrap();
        id
    }

    /// A document never reviewed.
    fn draft(&self, project: Option<&str>, title: &str, markdown: &str) -> String {
        (self.vault)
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

    /// Read document `id` as `app`, which must hand its text out.
    fn read(&self, app: &str, id: &str) {
        match self.connector.get_document(app, id, None).unwrap() {
            Read::Text { .. } => {}
            other => panic!("not a text: {other:?}"),
        }
    }

    fn deliver(&self, delivery: Delivery) -> Result<Delivered, ConnectorError> {
        self.connector.deliver(CLAUDE, delivery)
    }

    /// A Project shared with a Ready letter read from it.
    fn shared_with_a_read_letter(&self) -> (String, String) {
        let shared = self.project("Shared");
        let letter = self.ready(Some(&shared), "Letter", "PERSON_1 signed.");
        self.connector.share(&shared).unwrap();
        self.read(CLAUDE, &letter);
        (shared, letter)
    }
}

/// Done when: one that names a document outside the AI project is
/// refused. Another Project's, Unfiled, unknown and none at all are
/// refused before anything is written, and so is a document read and then
/// moved out of the AI project.
#[test]
fn a_delivery_naming_a_document_outside_the_ai_project_is_refused() {
    let f = fixture();
    let (_, letter) = f.shared_with_a_read_letter();
    let other = f.project("Other");
    let elsewhere = f.ready(Some(&other), "Memo", "PERSON_1 wrote.");
    let unfiled = f.ready(None, "Note", "PERSON_1 called.");
    for named in [
        vec![],
        vec![elsewhere.as_str()],
        vec![unfiled.as_str()],
        vec![letter.as_str(), elsewhere.as_str()],
    ] {
        assert!(
            matches!(
                f.deliver(reply(&named, "PERSON_1 agrees.")),
                Err(ConnectorError::NotRead)
            ),
            "{named:?}"
        );
    }
    assert!(f.vault.replies().is_empty());

    f.vault
        .move_document(&letter, Some(&other), &[])
        .unwrap()
        .done()
        .unwrap();
    assert!(matches!(
        f.deliver(reply(&[&letter], "PERSON_1 agrees.")),
        Err(ConnectorError::NotShared)
    ));
    assert!(f.vault.replies().is_empty());
    assert!(f.vault.documents_in(Some(&other)).len() == 2);
}

/// Done when: refused outside what was served under the current share. A
/// document read before a switch, before Stop sharing, or before sharing
/// the same Project again, only listed, or answered "needs review", was
/// not read under this share.
#[test]
fn a_delivery_names_only_documents_read_under_the_current_share() {
    let f = fixture();
    let (shared, letter) = f.shared_with_a_read_letter();
    let other = f.project("Other");
    f.connector.share(&other).unwrap();
    f.connector.share(&shared).unwrap();
    assert!(matches!(
        f.deliver(reply(&[&letter], "PERSON_1 agrees.")),
        Err(ConnectorError::NotRead)
    ));
    f.connector.stop_sharing();
    assert!(matches!(
        f.deliver(reply(&[&letter], "PERSON_1 agrees.")),
        Err(ConnectorError::NothingShared)
    ));

    f.connector.share(&shared).unwrap();
    let draft = f.draft(Some(&shared), "Draft", "Anna Petrova wrote.");
    f.connector.list_documents().unwrap();
    assert!(matches!(
        f.connector.get_document(CLAUDE, &draft, None).unwrap(),
        Read::NeedsReview { .. }
    ));
    for named in [&letter, &draft] {
        assert!(matches!(
            f.deliver(reply(&[named], "PERSON_1 agrees.")),
            Err(ConnectorError::NotRead)
        ));
    }
    assert!(f.vault.replies().is_empty());
    f.read(CLAUDE, &letter);
    assert!(f.deliver(reply(&[&letter], "PERSON_1 agrees.")).is_ok());
}

/// Done when: a deleted document is refused. So is one excluded from AI
/// after it was read, and a delivery whose Project was deleted, which
/// shares nothing from then on.
#[test]
fn a_delivery_naming_a_deleted_or_excluded_document_is_refused() {
    let f = fixture();
    let (shared, letter) = f.shared_with_a_read_letter();
    let memo = f.ready(Some(&shared), "Memo", "PERSON_1 wrote.");
    f.read(CLAUDE, &memo);
    f.vault.delete_document(&letter).unwrap();
    assert!(matches!(
        f.deliver(reply(&[&memo, &letter], "PERSON_1 agrees.")),
        Err(ConnectorError::NotShared)
    ));
    (f.vault.update_document(&memo, |d| d.exclude_from_ai = true)).unwrap();
    assert!(matches!(
        f.deliver(reply(&[&memo], "PERSON_1 agrees.")),
        Err(ConnectorError::NotShared)
    ));
    assert!(f.vault.replies().is_empty());

    (f.vault
        .update_document(&memo, |d| d.exclude_from_ai = false))
    .unwrap();
    f.vault
        .delete_project(&shared, ProjectDocuments::MoveToUnfiled)
        .unwrap();
    assert!(matches!(
        f.deliver(reply(&[&memo], "PERSON_1 agrees.")),
        Err(ConnectorError::NothingShared)
    ));
    assert_eq!(f.connector.ai_project(), None);
    assert!(f.vault.replies().is_empty());
}

/// Done when: a reply restoring by identity. It is the AI project's
/// reply, as received, from its app, bound to the identities its aliases
/// mean now: an alias the Project learns later is not read into it. Its
/// title is restored now; without one it is "Reply to" the document read.
/// The answer holds ids and counts and the unknown aliases only.
#[test]
fn a_delivered_reply_restores_by_identity() {
    let f = fixture();
    let (shared, letter) = f.shared_with_a_read_letter();
    let delivered = f
        .deliver(reply(&[&letter], "PERSON_1 and PERSON_2 agree."))
        .unwrap();
    assert_eq!(delivered.document, None);
    assert_eq!(delivered.restored, 1);
    assert_eq!(delivered.unresolved, ["PERSON_2"]);
    assert!(!format!("{delivered:?}").contains("Anna"));

    let saved = f.vault.reply(&delivered.reply).unwrap();
    assert_eq!(saved.owner, ReplyOwner::Project(shared.clone()));
    assert_eq!(saved.markdown, "PERSON_1 and PERSON_2 agree.");
    assert_eq!(saved.source_app.as_deref(), Some(CLAUDE));
    assert_eq!(saved.title, "Reply to Letter");
    let listed: Vec<_> = (f.vault.project_replies(&shared).into_iter())
        .map(|r| r.id)
        .collect();
    assert_eq!(listed, std::slice::from_ref(&delivered.reply));

    name_in(&f.vault, &shared, "Tom Reed");
    assert_eq!(
        f.vault.restore_reply(&delivered.reply).unwrap().text,
        "Anna Petrova and PERSON_2 agree."
    );

    let memo = f.ready(Some(&shared), "Memo", "PERSON_2 wrote.");
    f.read(CLAUDE, &memo);
    let titled = Delivery {
        title: Some("  Advice for PERSON_1\nand more".into()),
        ..reply(&[&letter, &memo, &letter], "PERSON_2 agrees.")
    };
    let delivered = f.deliver(titled).unwrap();
    let saved = f.vault.reply(&delivered.reply).unwrap();
    assert_eq!(saved.title, "Advice for Anna Petrova");
    assert_eq!(
        f.vault.restore_reply(&delivered.reply).unwrap().text,
        "Tom Reed agrees."
    );
    let untitled = f.deliver(reply(&[&memo, &letter], "Done.")).unwrap();
    let saved = f.vault.reply(&untitled.reply).unwrap();
    assert_eq!(saved.title, "Reply to Memo and 1 more");

    // A merged group's title restores as its body does: by the wording of
    // the name it shows as, not of the name named first. The memo's read
    // carried `PERSON_2` (#1955 correction 7).
    let door = f.vault.names(&Owner::Project(shared.clone())).unwrap();
    let (anna, tom) = (door.alias_holder("PERSON_1"), door.alias_holder("PERSON_2"));
    door.merge(&anna.unwrap(), &tom.unwrap()).unwrap();
    let merged = Delivery {
        title: Some("Advice for PERSON_2".into()),
        ..reply(&[&letter, &memo], "PERSON_2 agrees.")
    };
    let merged = f.deliver(merged).unwrap();
    assert_eq!(
        f.vault.reply(&merged.reply).unwrap().title,
        "Advice for Tom Reed"
    );
    assert_eq!(
        f.vault.restore_reply(&merged.reply).unwrap().text,
        "Tom Reed agrees."
    );
}

/// Done when: a delivered Document linking back. It lands in the AI
/// project as Markdown with its names restored, unreviewed, named by the
/// reply it was saved as too; the connector answers "needs review" for it
/// until it is reviewed. A Document needs a title, and any delivery text.
#[test]
fn a_delivered_document_links_back_to_its_reply() {
    let f = fixture();
    let (shared, letter) = f.shared_with_a_read_letter();
    let untitled = Delivery {
        kind: DeliveryKind::Document,
        title: Some("  ".into()),
        ..reply(&[&letter], "PERSON_1 agrees.")
    };
    assert!(matches!(
        f.deliver(untitled),
        Err(ConnectorError::TitleNeeded)
    ));
    assert!(matches!(
        f.deliver(reply(&[&letter], " \n")),
        Err(ConnectorError::Empty)
    ));
    assert!(f.vault.replies().is_empty());

    let delivery = Delivery {
        kind: DeliveryKind::Document,
        title: Some("Draft for PERSON_1".into()),
        ..reply(&[&letter], "# Draft\n\nPERSON_1 agrees.")
    };
    let delivered = f.deliver(delivery).unwrap();
    assert!(!format!("{delivered:?}").contains("Anna"));
    let id = delivered.document.expect("a document");
    let document = f.vault.document(&id).unwrap();
    assert_eq!(document.project.as_deref(), Some(shared.as_str()));
    assert_eq!(
        document.from_reply.as_deref(),
        Some(delivered.reply.as_str())
    );
    assert_eq!(document.markdown, "# Draft\n\nAnna Petrova agrees.");
    assert_eq!(document.title, "Draft for Anna Petrova");
    assert_eq!(document.source_kind, SourceKind::Markdown);
    assert_eq!(f.vault.readiness(&id).unwrap(), Readiness::NotReviewed);
    let reply = f.vault.reply(&delivered.reply).unwrap();
    assert_eq!(reply.markdown, "# Draft\n\nPERSON_1 agrees.");
    assert_eq!(reply.title, "Draft for Anna Petrova");
    assert!(matches!(
        f.connector.get_document(CLAUDE, &id, None).unwrap(),
        Read::NeedsReview { .. }
    ));
}

/// A read whose activity line can't be written hands nothing out, and so
/// counts as no read for a delivery.
#[test]
fn a_read_that_cannot_be_recorded_hands_nothing_out() {
    let f = fixture();
    let shared = f.project("Shared");
    let letter = f.ready(Some(&shared), "Letter", "PERSON_1 signed.");
    f.connector.share(&shared).unwrap();
    let file = f
        .temp
        .path()
        .join("vault/activity")
        .join(format!("{shared}.enc"));
    std::fs::create_dir_all(&file).unwrap();
    assert!(matches!(
        f.connector.get_document(CLAUDE, &letter, None),
        Err(ConnectorError::Vault(_))
    ));
    assert!(matches!(
        f.deliver(reply(&[&letter], "PERSON_1 agrees.")),
        Err(ConnectorError::NotRead)
    ));
    std::fs::remove_dir(&file).unwrap();
    f.read(CLAUDE, &letter);
    assert_eq!(f.vault.ai_activity(&shared).unwrap().len(), 1);
}

/// Review 5: a delivery names documents its own app read. Another app's
/// read of the same document, in the Project shared after a move, does
/// not let an answer about the first Project through.
#[test]
fn an_apps_delivery_names_only_what_that_app_read() {
    let f = fixture();
    let (_, letter) = f.shared_with_a_read_letter();
    let other = f.project("Other");
    f.vault
        .move_document(&letter, Some(&other), &[])
        .unwrap()
        .done()
        .unwrap();
    (f.vault.update_document(&letter, |d| d.set_ready(true))).unwrap();
    f.connector.share(&other).unwrap();
    f.read("ChatGPT", &letter);
    assert!(matches!(
        f.deliver(reply(&[&letter], "PERSON_1 agrees.")),
        Err(ConnectorError::NotRead)
    ));
    let theirs = f
        .connector
        .deliver("ChatGPT", reply(&[&letter], "PERSON_1 agrees."));
    assert!(theirs.is_ok());
    assert_eq!(f.vault.replies().len(), 1);
}

/// Review 3: deleting a Project whose activity can't be removed fails
/// before any of its Documents or replies change.
#[test]
fn a_project_whose_activity_cannot_go_stays_whole() {
    let f = fixture();
    let (shared, letter) = f.shared_with_a_read_letter();
    f.deliver(reply(&[&letter], "PERSON_1 agrees.")).unwrap();
    let file = (f.temp.path().join("vault/activity")).join(format!("{shared}.enc"));
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(file.join("held")).unwrap();
    assert!(
        f.vault
            .delete_project(&shared, ProjectDocuments::Delete)
            .is_err()
    );
    assert!(f.vault.project(&shared).is_ok());
    assert_eq!(f.vault.documents_in(Some(&shared)).len(), 1);
    assert_eq!(f.vault.project_replies(&shared).len(), 1);
}

/// #1955 decision 10: a delivered reply's alias no read the delivery names
/// carried restores no one, though the Project gives it to Tom, never read
/// by its holder; a hand copy of a member is no connector read
/// (correction 7). Who is names it in that reply alone.
#[test]
fn a_delivered_alias_no_read_carried_restores_no_one_until_it_is_named() {
    let f = fixture();
    let (shared, letter) = f.shared_with_a_read_letter();
    name_in(&f.vault, &shared, "Tom Reed");
    let memo = f.ready(Some(&shared), "Memo", "PERSON_2 wrote.");
    let copy = mdoc_vault::Exit::AsIs {
        document: &memo,
        text: "PERSON_2 wrote.",
        placed: &["PERSON_2".to_string()].into(),
    };
    f.vault.exit(copy).unwrap();
    let delivered = f
        .deliver(reply(&[&letter], "PERSON_1 and PERSON_2 agree."))
        .unwrap();
    assert_eq!(delivered.unresolved, ["PERSON_2"]);
    let restored = |f: &Fixture| f.vault.restore_reply(&delivered.reply).unwrap().text;
    assert_eq!(restored(&f), "Anna Petrova and PERSON_2 agree.");

    let door = f.vault.names(&Owner::Project(shared)).unwrap();
    let tom = door.alias_holder("PERSON_2").unwrap();
    (f.vault
        .assign_reply_alias(&delivered.reply, "PERSON_2", &tom))
    .unwrap();
    assert_eq!(restored(&f), "Anna Petrova and Tom Reed agree.");
}

/// A Project of twelve people, PERSON_1 to PERSON_12, the third renamed to
/// the custom alias `BUYER`.
fn twelve(f: &Fixture) -> String {
    let project = f.project("Shared");
    for n in 2..=12 {
        name_in(&f.vault, &project, &format!("Tom Reed{n}"));
    }
    let door = f.vault.names(&Owner::Project(project.clone())).unwrap();
    let third = door.alias_holder("PERSON_3").unwrap();
    door.rename(&third, "BUYER").unwrap();
    project
}

/// #2066: a heading with no space near its end, as in Japanese, was cut at
/// 80 characters inside an alias, so a label and an outline's heading named
/// someone else. The alias is left out whole, a custom one too, and so is a
/// word whose start alone reads as an alias.
#[test]
fn a_cut_heading_never_names_someone_else() {
    let f = fixture();
    let shared = twelve(&f);
    // Each cut would fall after `kept`, 79 characters in.
    for (kept, rest) in [
        ("PERSON_1", "2と契約"),
        ("BUY", "ERと契約"),
        ("BUYER", "S契約"),
        ("BUYER", "É契約"),
        ("PERSON_1", "２契約"),
        ("PERSON_", "12と契約"),
    ] {
        let before = "約".repeat(79 - kept.chars().count());
        let heading = format!("{before}{kept}{rest}");
        let filler = "本文です。\n\n".repeat(9_000);
        let id = f.ready(Some(&shared), "Lease", &format!("# {heading}\n\n{filler}"));
        f.connector.share(&shared).unwrap();
        let Read::Outline { label, parts, .. } =
            f.connector.get_document(CLAUDE, &id, None).unwrap()
        else {
            panic!("not an outline");
        };
        let listed = f.connector.list_documents().unwrap();
        for cut in [&label, &listed[0].label, &parts[0].headings[0].text] {
            assert!(cut.starts_with("約約約"), "{heading}: {cut}");
            assert!(
                !cut.contains(|c: char| c.is_ascii_alphanumeric()),
                "{heading}: {cut}"
            );
        }
        f.vault.delete_document(&id).unwrap();
    }
}

/// #2066: a part cut inside an alias, in a text with no line end, handed
/// out someone else's, and a reply naming the person read about restored no
/// one.
#[test]
fn a_part_cut_keeps_an_alias_whole() {
    let f = fixture();
    let shared = twelve(&f);
    // The note before each part names the first two, never PERSON_12.
    let first = "PERSON_1、PERSON_2、";
    let room = mdoc_connector::PART_MAX - (first.to_owned() + "、PERSON_1").chars().count();
    for before in [
        "約".repeat(room) + "、",
        "x".repeat(room) + "-",
        "x-".repeat(room / 2) + "-",
    ] {
        let text = format!("{first}{before}PERSON_12、{}", "約".repeat(100));
        let id = f.ready(Some(&shared), "Lease", &text);
        f.connector.share(&shared).unwrap();
        let mut joined = String::new();
        for part in [1, 2] {
            let Read::Part { text, of, .. } =
                (f.connector.get_document(CLAUDE, &id, Some(part))).unwrap()
            else {
                panic!("not a part");
            };
            assert_eq!(of, 2);
            joined.push_str(text.rsplit("---\n\n").next().unwrap());
        }
        assert_eq!(joined, text);
        let delivered = f.deliver(reply(&[&id], "PERSON_12 agrees.")).unwrap();
        assert_eq!(
            f.vault.restore_reply(&delivered.reply).unwrap().text,
            "Tom Reed12 agrees."
        );
    }
}

/// #2082: a part never starts with an alias the whole text does not hold:
/// a letter with its accent apart keeps a word from being one, and stays
/// beside it.
#[test]
fn a_part_starts_with_no_alias_the_text_does_not_hold() {
    let f = fixture();
    let shared = twelve(&f);
    let accented = "e\u{301}";
    let room = mdoc_connector::PART_MAX - accented.chars().count();
    let text = format!("{}{accented}BUYER、{}", "約".repeat(room), "約".repeat(100));
    let id = f.ready(Some(&shared), "Lease", &text);
    f.connector.share(&shared).unwrap();
    let mut joined = String::new();
    for part in [1, 2] {
        let Read::Part { text, .. } = (f.connector.get_document(CLAUDE, &id, Some(part))).unwrap()
        else {
            panic!("not a part");
        };
        let text = text.rsplit("---\n\n").next().unwrap();
        assert!(!text.starts_with("BUYER"));
        joined.push_str(text);
    }
    assert_eq!(joined, text);
}

/// #2066: an answer tells the app nothing of the names it was not handed:
/// the same reply over the same read is answered alike whether or not the
/// Project holds the aliases it guesses.
#[test]
fn a_delivery_tells_nothing_of_names_not_read() {
    let guess = "PERSON_1, BUYER, person 4 and PERSON_5 agree.";
    let answers: Vec<_> = [false, true]
        .into_iter()
        .map(|held| {
            let f = fixture();
            let shared = if held {
                twelve(&f)
            } else {
                f.project("Shared")
            };
            let letter = f.ready(Some(&shared), "Letter", "PERSON_1 signed.");
            f.connector.share(&shared).unwrap();
            f.read(CLAUDE, &letter);
            let delivered = f.deliver(reply(&[&letter], guess)).unwrap();
            (delivered.restored, delivered.unresolved)
        })
        .collect();
    assert_eq!(answers[0], answers[1]);
    assert_eq!(answers[0], (1, vec!["PERSON_5".to_string()]));
}
