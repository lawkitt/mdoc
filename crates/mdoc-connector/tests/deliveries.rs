//! Deliveries and AI activity on a temp Vault with an injected key, with
//! no socket and no MCP: a delivery names documents read under the current share or is
//! refused, a reply restores by identity, a delivered Document links back
//! to its reply, and a read that can't be recorded hands nothing out.
use mdoc_connector::{Connector, ConnectorError, Delivered, Delivery, DeliveryKind, Read};
use mdoc_pii::{
    Category,
    rules::{self, Way},
};
use mdoc_store::settings::AiConnectorConfig;
use mdoc_vault::{
    DocumentOrigin, NewDocument, NewProject, Owner, ProjectDocuments, ReplyOwner, SourceKind,
    Vault, test_support::replace_all,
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

const PEOPLE: [&str; 2] = ["Anna Petrova", "Tom Reed"];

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
    fn project(&self, name: &str) -> String {
        let new = NewProject {
            name: name.into(),
            ..NewProject::default()
        };
        self.vault.create_project(new).unwrap().id
    }

    /// A document with each of [`PEOPLE`] in it replaced.
    fn ready(&self, project: Option<&str>, title: &str, markdown: &str) -> String {
        let id = self.draft(project, title, markdown);
        replace_all(&self.vault, &id, &PEOPLE).unwrap();
        id
    }

    fn move_to(&self, id: &str, project: Option<&str>) {
        self.vault.file_document(id, None, project).unwrap();
    }

    /// Add name, for each of `people`.
    fn add(&self, project: &str, people: &[&str]) {
        let owner = Owner::Project(project.into());
        for name in people {
            let add = |p: &mut rules::Project<'_>| p.add_name(Category::Person, name);
            self.vault.act_on_names(&owner, None, add).unwrap();
        }
    }

    /// The title of reply `id` as the user reads it.
    fn title(&self, id: &str) -> String {
        let (reply, mut known) = self.vault.open_reply(id).unwrap();
        known.project().shown(&reply.open_title())
    }

    /// Reply `id` as the user reads it.
    fn shown(&self, id: &str) -> String {
        let (reply, mut known) = self.vault.open_reply(id).unwrap();
        known.project().shown(&reply.open())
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
        let letter = self.ready(Some(&shared), "Letter", "Anna Petrova signed.");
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
    let elsewhere = f.ready(Some(&other), "Memo", "Anna Petrova wrote.");
    let unfiled = f.ready(None, "Note", "Anna Petrova called.");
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

    f.move_to(&letter, Some(&other));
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
    f.connector.list_documents(CLAUDE).unwrap();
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
    let memo = f.ready(Some(&shared), "Memo", "Anna Petrova wrote.");
    f.read(CLAUDE, &memo);
    f.vault.discard_documents(&[&letter], |_| true).unwrap();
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
    (f.vault)
        .discard_project(&shared, ProjectDocuments::MoveToUnfiled, None)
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

    f.add(&shared, &["Tom Reed"]);
    assert_eq!(
        f.shown(&delivered.reply),
        "Anna Petrova and PERSON_2 agree."
    );

    let memo = f.ready(Some(&shared), "Memo", "Tom Reed wrote.");
    f.read(CLAUDE, &memo);
    let titled = Delivery {
        title: Some("  Advice for PERSON_1\nand more".into()),
        ..reply(&[&letter, &memo, &letter], "PERSON_2 agrees.")
    };
    let delivered = f.deliver(titled).unwrap();
    assert_eq!(f.title(&delivered.reply), "Advice for Anna Petrova");
    assert_eq!(f.shown(&delivered.reply), "Tom Reed agrees.");
    let untitled = f.deliver(reply(&[&memo, &letter], "Done.")).unwrap();
    let saved = f.vault.reply(&untitled.reply).unwrap();
    assert_eq!(saved.title, "Reply to Memo and 1 more");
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
    assert!(document.open().state.needs_scan);
    let reply = f.vault.reply(&delivered.reply).unwrap();
    assert_eq!(reply.markdown, "# Draft\n\nPERSON_1 agrees.");
    assert_eq!(f.title(&reply.id), "Draft for Anna Petrova");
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
    let letter = f.ready(Some(&shared), "Letter", "Anna Petrova signed.");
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
    f.move_to(&letter, Some(&other));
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

/// An alias reads whom the app got under this share: not under one that
/// ended, and not by a name that starts as another app's.
#[test]
fn an_answer_reads_only_what_its_app_got_under_this_share() {
    let f = fixture();
    let project = f.project("Case");
    let filler = "No one is named here.\n\n".repeat(3_000);
    let text = format!("Anna Petrova wrote.\n\n{filler}\n\nTom Reed paid.");
    let lease = f.ready(Some(&project), "Lease", &text);
    f.connector.share(&project).unwrap();
    let answer = |app: &str, part: usize| {
        (f.connector.get_document(app, &lease, Some(part))).unwrap();
        let answer = reply(&[&lease], "PERSON_1 agrees with PERSON_2.");
        f.shown(&f.connector.deliver(app, answer).unwrap().reply)
    };
    assert_eq!(answer(CLAUDE, 1), "Anna Petrova agrees with PERSON_2.");
    assert_eq!(answer("Other", 2), "PERSON_1 agrees with Tom Reed.");
    f.connector.stop_sharing();
    f.connector.share(&project).unwrap();
    assert_eq!(answer(CLAUDE, 2), "PERSON_1 agrees with Tom Reed.");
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
            .discard_project(&shared, ProjectDocuments::Delete, None)
            .is_err()
    );
    assert!(f.vault.project(&shared).is_ok());
    assert_eq!(f.vault.documents_in(Some(&shared)).len(), 1);
    assert_eq!(f.vault.project_replies(&shared).len(), 1);
}

/// A delivered alias that no read the delivery names carried restores no one,
/// though the Project gives it to Tom and the user copied his letter by hand.
/// Who the user says is meant is named in that reply alone.
#[test]
fn a_delivered_alias_no_read_carried_restores_no_one_until_it_is_named() {
    let f = fixture();
    let (shared, letter) = f.shared_with_a_read_letter();
    let memo = f.ready(Some(&shared), "Memo", "Tom Reed wrote.");
    f.vault.let_out(&memo, Way::ByHand, |_| None).unwrap();
    let delivered = f
        .deliver(reply(&[&letter], "PERSON_1 and PERSON_2 agree."))
        .unwrap();
    assert_eq!(delivered.unresolved, ["PERSON_2"]);
    assert_eq!(
        f.shown(&delivered.reply),
        "Anna Petrova and PERSON_2 agree."
    );

    let tell = |p: &rules::Project<'_>, reply: &mut rules::Reply| {
        p.tell(reply, 13..21, 2);
        Ok(())
    };
    f.vault.act_on_reply(&delivered.reply, None, tell).unwrap();
    assert_eq!(
        f.shown(&delivered.reply),
        "Anna Petrova and Tom Reed agree."
    );
}

/// Two people had one alias when the answer came, and are apart now: its title
/// asks as its text does, and one choice in the text answers both.
#[test]
fn who_the_user_says_is_meant_is_named_in_the_title_too() {
    let f = fixture();
    let shared = f.project("Shared");
    let letter = f.ready(Some(&shared), "Letter", "Anna Petrova met Tom Reed.");
    let owner = Owner::Project(shared.clone());
    let names = |act: fn(&mut rules::Project<'_>) -> Result<(), rules::Refused>| {
        f.vault.act_on_names(&owner, None, act).unwrap();
    };
    names(|p| p.combine(2, 1));
    f.connector.share(&shared).unwrap();
    f.read(CLAUDE, &letter);
    let answer = Delivery {
        title: Some("What PERSON_1 says".into()),
        ..reply(&[&letter], "PERSON_1 agrees.")
    };
    let id = f.deliver(answer).unwrap().reply;
    let reads = || (f.title(&id), f.shown(&id));
    let both = |name: &str| (format!("What {name} says"), format!("{name} agrees."));
    assert_eq!(reads(), both("Anna Petrova"));
    names(|p| p.separate(2));
    assert_eq!(reads(), both("PERSON_1"));

    let tell = |p: &rules::Project<'_>, reply: &mut rules::Reply| {
        p.tell(reply, 0..8, 2);
        Ok(())
    };
    f.vault.act_on_reply(&id, None, tell).unwrap();
    assert_eq!(reads(), both("Tom Reed"));
    let made = f.vault.promote_answer(&id).unwrap();
    assert_eq!(made.title, "What Tom Reed says");
}

/// "Person 1" may be one of something, so what the user says for it and for
/// PERSON_1 stays apart in the title, too.
#[test]
fn whom_the_user_names_for_a_count_is_no_alias_in_the_title() {
    let f = fixture();
    let shared = f.project("Shared");
    let letter = f.ready(Some(&shared), "Letter", "Anna Petrova met Tom Reed.");
    let owner = Owner::Project(shared.clone());
    let names = |act: fn(&mut rules::Project<'_>) -> Result<(), rules::Refused>| {
        f.vault.act_on_names(&owner, None, act).unwrap();
    };
    names(|p| p.combine(2, 1));
    f.connector.share(&shared).unwrap();
    f.read(CLAUDE, &letter);
    let answer = Delivery {
        title: Some("What PERSON_1 gives person 1".into()),
        ..reply(&[&letter], "PERSON_1 agrees with Person 1.")
    };
    let id = f.deliver(answer).unwrap().reply;
    let tell = |at: std::ops::Range<usize>, number: u64| {
        let tell = |p: &rules::Project<'_>, reply: &mut rules::Reply| {
            p.tell(reply, at, number);
            Ok(())
        };
        f.vault.act_on_reply(&id, None, tell).unwrap();
    };
    tell(21..29, 1);
    assert_eq!(f.title(&id), "What Anna Petrova gives Anna Petrova");
    names(|p| p.separate(2));
    assert_eq!(f.title(&id), "What PERSON_1 gives Anna Petrova");
    tell(0..8, 2);
    assert_eq!(f.title(&id), "What Tom Reed gives Anna Petrova");
    assert_eq!(f.shown(&id), "Tom Reed agrees with Anna Petrova.");
}

/// A title is cut inside no number: "Person 12" is no "Person 1".
#[test]
fn a_long_title_is_cut_inside_no_number() {
    let f = fixture();
    let shared = twelve(&f);
    let id = f.showing(&shared, "PERSON_1 met PERSON_12.");
    f.connector.share(&shared).unwrap();
    f.read(CLAUDE, &id);
    let long = "x".repeat(111);
    let answer = Delivery {
        title: Some(format!("{long} Person 12 agrees")),
        ..reply(&[&id], "PERSON_1 agrees.")
    };
    let reply = f.deliver(answer).unwrap().reply;
    assert_eq!(f.title(&reply).trim_end(), format!("{long} Person"));
}

const TWELVE: [&str; 12] = [
    "Anna Petrova",
    "Tom Reed",
    "Ann Lee",
    "Bob Stone",
    "Eve Moss",
    "Carl Fox",
    "Dora Hale",
    "Finn Wood",
    "Gail Penrow",
    "Hugh Lane",
    "Iris Dale",
    "Jack Bloom",
];

/// A Project of twelve people, PERSON_1 to PERSON_12, but the third is
/// BUYER_3.
fn twelve(f: &Fixture) -> String {
    let project = f.project("Shared");
    f.add(&project, &TWELVE);
    let owner = Owner::Project(project.clone());
    let rename = |p: &mut rules::Project<'_>| p.rename(3, "Buyer");
    f.vault.act_on_names(&owner, None, rename).unwrap();
    project
}

impl Fixture {
    /// A Ready document that shows `text`, which has the aliases of
    /// [`twelve`].
    fn showing(&self, project: &str, text: &str) -> String {
        let mut real = text.replace("BUYER_3", TWELVE[2]);
        for (at, name) in TWELVE.iter().enumerate().rev() {
            real = real.replace(&format!("PERSON_{}", at + 1), name);
        }
        let id = self.draft(Some(project), "Lease", &real);
        let stored = replace_all(&self.vault, &id, &TWELVE).unwrap();
        assert_eq!(stored.markdown, text);
        id
    }
}

/// A heading with no space near its end, as in Japanese, is cut inside no
/// alias, nor in a word whose start alone reads as one.
#[test]
fn a_cut_heading_never_names_someone_else() {
    let f = fixture();
    let shared = twelve(&f);
    // Each cut would fall after `kept`, 79 characters in.
    for (kept, rest) in [
        ("PERSON_1", "2、と契約"),
        ("BUY", "ER_3、と契約"),
        ("BUYER", "S契約"),
        ("PERSON_", "12、と契約"),
    ] {
        let before = "約".repeat(78 - kept.chars().count()) + "、";
        let heading = format!("{before}{kept}{rest}");
        let filler = "本文です。\n\n".repeat(9_000);
        let id = f.showing(&shared, &format!("# {heading}\n\n{filler}"));
        f.connector.share(&shared).unwrap();
        let Read::Outline { parts, .. } = f.connector.get_document(CLAUDE, &id, None).unwrap()
        else {
            panic!("not an outline");
        };
        let listed = f.connector.list_documents(CLAUDE).unwrap();
        for cut in [&listed[0].label, &parts[0].headings[0].text] {
            assert!(cut.starts_with("約約約"), "{heading}: {cut}");
            assert!(
                !cut.contains(|c: char| c.is_ascii_alphanumeric()),
                "{heading}: {cut}"
            );
        }
        f.vault.discard_documents(&[&id], |_| true).unwrap();
    }
}

/// A text with no line end is cut into parts at no alias, so a reply about the
/// person in it restores them.
#[test]
fn a_part_cut_keeps_an_alias_whole() {
    let f = fixture();
    let shared = twelve(&f);
    let first = "PERSON_1、PERSON_2、";
    let room = mdoc_connector::PART_MAX - (first.to_owned() + "、PERSON_1").chars().count();
    for before in [
        "約".repeat(room) + "、",
        "x".repeat(room) + "-",
        "x-".repeat(room / 2) + "-",
    ] {
        let text = format!("{first}{before}PERSON_12、{}", "約".repeat(100));
        let id = f.showing(&shared, &text);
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
        assert_eq!(f.shown(&delivered.reply), "Jack Bloom agrees.");
    }
}

/// An answer tells the app nothing of the names it was not handed:
/// the same reply over the same read is answered alike whether or not the
/// Project holds the aliases it guesses.
#[test]
fn a_delivery_tells_nothing_of_names_not_read() {
    let guess = "PERSON_1, BUYER_3, person 4 and PERSON_5 agree.";
    let answers: Vec<_> = [false, true]
        .into_iter()
        .map(|held| {
            let f = fixture();
            let shared = if held {
                twelve(&f)
            } else {
                f.project("Shared")
            };
            let letter = f.ready(Some(&shared), "Letter", "Anna Petrova signed.");
            f.connector.share(&shared).unwrap();
            f.read(CLAUDE, &letter);
            let delivered = f.deliver(reply(&[&letter], guess)).unwrap();
            (delivered.restored, delivered.unresolved)
        })
        .collect();
    assert_eq!(answers[0], answers[1]);
    assert_eq!(answers[0], (1, vec!["PERSON_5".to_string()]));
}
