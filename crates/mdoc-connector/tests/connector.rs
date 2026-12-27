//! The connector service's rules on a temp Vault with an injected key, with
//! no socket and no MCP: nothing outside the AI project, Ready re-checked on each
//! read, labels never from a stored title, the outline for long
//! documents, and nothing shared or started by default.
use mdoc_connector::{Connector, ConnectorError, LONG, PART_MAX, Read, Refused, State};
use mdoc_pii::rules::Way;
use mdoc_store::settings::AiConnectorConfig;
use mdoc_vault::{
    DocumentOrigin, NewDocument, NewProject, SourceKind, Vault, test_support::replace_all,
};
use std::sync::Arc;

const KEY: [u8; 32] = [7; 32];
const CLAUDE: &str = "Claude";
const ON: AiConnectorConfig = AiConnectorConfig {
    preview: true,
    open_deliveries: false,
    ask: mdoc_store::settings::AskWith::Claude,
    hotkey: mdoc_store::settings::Hotkey::COMPANION,
    hotkey_off: false,
};

struct Fixture {
    _temp: tempfile::TempDir,
    vault: Arc<Vault>,
    connector: Connector,
}

const PEOPLE: [&str; 2] = ["Anna Petrova", "Boris Ivanov"];

fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let vault = Arc::new(Vault::open(temp.path().join("vault"), &KEY).unwrap());
    let connector = Connector::start(vault.clone(), &ON).unwrap();
    Fixture {
        _temp: temp,
        vault,
        connector,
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

    /// What Copy for AI copies of `id`, without the note.
    fn copied(&self, id: &str) -> String {
        self.vault.let_out(id, Way::CopyForAi, |_| None).unwrap()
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

    /// The row of document `id`.
    fn row(&self, id: &str) -> (String, String, State) {
        (self.listed().into_iter().find(|row| row.0 == id)).expect("listed")
    }

    fn listed(&self) -> Vec<(String, String, State)> {
        (self.connector.list_documents(CLAUDE).unwrap().into_iter())
            .map(|listed| (listed.doc_id, listed.label, listed.state))
            .collect()
    }

    fn text(&self, id: &str) -> String {
        match self.connector.get_document(CLAUDE, id, None).unwrap() {
            Read::Text { text, .. } => text,
            other => panic!("not a text: {other:?}"),
        }
    }
}

/// Done when: no read reaches another Project or Unfiled. Neither is
/// listed, both are refused alike by id, and a document moved out of the
/// AI project is refused from then on.
#[test]
fn no_read_reaches_another_project_or_unfiled() {
    let f = fixture();
    let shared = f.project("Shared");
    let other = f.project("Other");
    let letter = f.ready(Some(&shared), "Letter", "Anna Petrova signed.");
    let elsewhere = f.ready(Some(&other), "Memo", "Anna Petrova wrote.");
    let unfiled = f.ready(None, "Note", "Anna Petrova called.");
    f.copied(&elsewhere);
    f.copied(&unfiled);
    f.connector.share(&shared).unwrap();

    let listed: Vec<_> = f.listed().into_iter().map(|row| row.0).collect();
    assert_eq!(listed, std::slice::from_ref(&letter));
    for id in [&elsewhere, &unfiled, &"0".repeat(32)] {
        for part in [None, Some(1)] {
            assert!(
                matches!(
                    f.connector.get_document(CLAUDE, id, part),
                    Err(ConnectorError::NotShared)
                ),
                "{id} {part:?}"
            );
        }
    }

    f.move_to(&letter, Some(&other));
    assert!(f.listed().is_empty());
    assert!(matches!(
        f.connector.get_document(CLAUDE, &letter, None),
        Err(ConnectorError::NotShared)
    ));
    f.move_to(&elsewhere, None);
    f.connector.share(&other).unwrap();
    assert!(matches!(
        f.connector.get_document(CLAUDE, &elsewhere, None),
        Err(ConnectorError::NotShared)
    ));
}

/// A name that the Project learns from another document makes a Ready one need
/// review on the next list and read, with no text.
#[test]
fn each_read_checks_the_projects_names() {
    let f = fixture();
    let project = f.project("Case");
    let text = "# Lease\n\nAnna Petrova met Boris Ivanov.";
    let letter = f.draft(Some(&project), "Letter", text);
    replace_all(&f.vault, &letter, &["Anna Petrova"]).unwrap();
    f.connector.share(&project).unwrap();
    assert_eq!(f.row(&letter).2, State::Ready);
    assert!(
        f.text(&letter)
            .ends_with("# Lease\n\nPERSON_1 met Boris Ivanov.")
    );

    f.ready(Some(&project), "Memo", "Boris Ivanov signed.");
    let number = 1 + (f.listed().iter().position(|row| row.0 == letter)).unwrap();
    let label = format!("Document {number}");
    let not_ready = State::NeedsReview(Refused::Undecided);
    let row = (letter.clone(), label.clone(), not_ready);
    assert_eq!(f.row(&letter), row);
    for part in [None, Some(1)] {
        assert_eq!(
            f.connector.get_document(CLAUDE, &letter, part).unwrap(),
            Read::NeedsReview {
                doc_id: letter.clone(),
                label: label.clone(),
                why: Refused::Undecided,
            }
        );
    }

    replace_all(&f.vault, &letter, &PEOPLE).unwrap();
    assert!(f.text(&letter).contains("PERSON_1 met PERSON_2."));
}

/// #2244: a known person's name in small letters leaves in no text, also of a
/// document that was Ready before the Project knew the name.
#[test]
fn a_known_name_in_small_letters_leaves_in_no_text() {
    let f = fixture();
    let project = f.project("Case");
    let letter = f.ready(Some(&project), "Letter", "i told ivanov no.");
    f.connector.share(&project).unwrap();
    assert!(f.text(&letter).ends_with("i told ivanov no."));

    f.ready(Some(&project), "Memo", "Anna Petrova met Boris Ivanov.");
    assert_eq!(f.row(&letter).2, State::NeedsReview(Refused::Undecided));
    let read = f.connector.get_document(CLAUDE, &letter, None).unwrap();
    assert!(matches!(read, Read::NeedsReview { .. }), "{read:?}");
}

/// Nor in a label.
#[test]
fn a_known_name_in_small_letters_leaves_in_no_label() {
    let f = fixture();
    let project = f.project("Case");
    let letter = f.ready(Some(&project), "Letter", "# Terms with petrova");
    f.connector.share(&project).unwrap();
    assert_eq!(f.row(&letter).1, "Terms with petrova");

    f.ready(Some(&project), "Memo", "Anna Petrova left.");
    for (_, label, _) in f.listed() {
        assert!(!label.contains("petrova"), "{label}");
    }
}

/// A label that says a known name, the person's own too, is refused, and one
/// that says a name known since holds the text back from an app.
#[test]
fn no_label_says_a_known_name() {
    let f = fixture();
    let project = f.project("Case");
    let owner = mdoc_vault::Owner::Project(project.clone());
    let letter = f.ready(Some(&project), "Letter", "Anna Petrova signed.");
    let rename = |label: &str| {
        let renamed = f
            .vault
            .act_on_names(&owner, None, |names| names.rename(1, label));
        renamed.is_ok()
    };
    assert!(rename("Smith-Jones"));
    f.connector.share(&project).unwrap();
    assert!(f.text(&letter).ends_with("SMITH_JONES_1 signed."));

    let memo = f.draft(Some(&project), "Memo", "Ann Smith-Jones wrote.");
    replace_all(&f.vault, &memo, &["Ann Smith-Jones"]).unwrap();
    let not_ready = State::NeedsReview(Refused::LabelSaysName(1));
    assert_eq!(f.row(&letter).2, not_ready);
    assert!(matches!(
        f.connector.get_document(CLAUDE, &letter, None).unwrap(),
        Read::NeedsReview { .. }
    ));
    for label in ["Jones", "Smith", "Smith-Jones"] {
        assert!(!rename(label), "{label}");
    }
    assert!(rename("Buyer"));
    assert!(f.text(&letter).ends_with("BUYER_1 signed."));
}

/// Done when: no label comes from a stored title. Titles hold real names;
/// a Ready document is named by its first heading, else "Document N", and
/// one that needs review by "Document N" whatever its text says.
#[test]
fn no_label_comes_from_a_stored_title() {
    let f = fixture();
    let project = f.project("Case");
    let lease = f.ready(
        Some(&project),
        "Anna Petrova lease.docx",
        "Intro.\n\n# Lease of Anna Petrova's flat\n\nSigned.",
    );
    let memo = f.ready(
        Some(&project),
        "Boris Ivanov memo.pdf",
        "Anna Petrova signed.",
    );
    let draft = f.draft(
        Some(&project),
        "Clara Moss draft",
        "# Clara Moss's claim\n\nDraft.",
    );
    let copy = f.ready(
        Some(&project),
        "Anna Petrova copy",
        "# Lease of Anna Petrova's flat\n",
    );
    f.connector.share(&project).unwrap();

    // Oldest first; documents made within one second by their ids.
    let mut order: Vec<_> = (f.vault.documents_in(Some(&project)).into_iter())
        .map(|summary| (summary.created, summary.id))
        .collect();
    order.sort();
    let listed = f.listed();
    let ids: Vec<_> = listed.iter().map(|row| row.0.clone()).collect();
    assert_eq!(ids, order.into_iter().map(|(_, id)| id).collect::<Vec<_>>());
    let label_of = |id: &str| (listed.iter().find(|row| row.0 == id)).unwrap().1.clone();
    let number = |id: &str| 1 + ids.iter().position(|listed| listed == id).unwrap();

    let heading = "Lease of PERSON_1's flat";
    let mut leases = [label_of(&lease), label_of(&copy)];
    if ids.iter().position(|id| *id == copy) < ids.iter().position(|id| *id == lease) {
        leases.reverse();
    }
    assert_eq!(leases, [heading.to_string(), format!("{heading} (2)")]);
    assert_eq!(label_of(&memo), format!("Document {}", number(&memo)));
    assert_eq!(label_of(&draft), format!("Document {}", number(&draft)));
    assert_eq!(f.row(&draft).2, State::NeedsReview(Refused::NeedsScan));
    for id in [&lease, &memo, &draft, &copy] {
        let read = f.connector.get_document(CLAUDE, id, None).unwrap();
        if let Read::NeedsReview { label, .. } = read {
            assert_eq!(label, label_of(id));
        }
    }
    for label in f.listed().into_iter().map(|row| row.1) {
        for name in ["Anna", "Boris", "Clara", "Petrova", ".docx", ".pdf"] {
            assert!(!label.contains(name), "{label}");
        }
    }
}

/// Done when: above about 60,000 characters a read is an outline with
/// numbered parts cut at headings; the parts give the text back, each read
/// alone carries the note, and a part past the last is refused. A shorter
/// document is its text, and its part 1 the same.
#[test]
fn a_long_document_is_read_as_an_outline_and_parts() {
    let f = fixture();
    let project = f.project("Case");
    let section = |n: usize| {
        format!(
            "## Clause {n}\n\n{}\n\n",
            "Anna Petrova agrees. ".to_owned() + &"Nobody else does. ".repeat(400)
        )
    };
    let body: String = (1..=15).map(section).collect();
    let long = f.ready(Some(&project), "Contract", &body);
    let body = body.replace("Anna Petrova", "PERSON_1");
    assert!(body.chars().count() > LONG);
    let short = f.ready(Some(&project), "Letter", "Anna Petrova signed.");
    f.connector.share(&project).unwrap();
    assert_eq!(f.copied(&long), body);

    let Read::Outline {
        note: outline_note,
        size,
        parts,
        ..
    } = f.connector.get_document(CLAUDE, &long, None).unwrap()
    else {
        panic!("not an outline");
    };
    // No heading names anybody.
    assert_eq!(outline_note, "");
    let note = mdoc_pii::handoff::note_for(["PERSON_1"]);
    assert_eq!(size.chars, body.chars().count());
    assert!(parts.len() > 1);
    let headings: usize = parts.iter().map(|part| part.headings.len()).sum();
    assert_eq!(headings, 15);

    let mut joined = String::new();
    for info in &parts {
        let Read::Part { part, of, text, .. } = f
            .connector
            .get_document(CLAUDE, &long, Some(info.part))
            .unwrap()
        else {
            panic!("not a part");
        };
        assert_eq!((part, of), (info.part, parts.len()));
        let text = text
            .strip_prefix(&note)
            .expect("each part carries the note");
        assert!(text.chars().count() <= PART_MAX);
        assert_eq!(text.chars().count(), info.chars);
        assert!(text.starts_with("## Clause "));
        joined.push_str(text);
    }
    assert_eq!(joined, body);
    let past = parts.len() + 1;
    for part in [0, past] {
        assert!(matches!(
            f.connector.get_document(CLAUDE, &long, Some(part)),
            Err(ConnectorError::NoSuchPart { of }) if of == parts.len()
        ));
    }

    let text = f.text(&short);
    assert_eq!(text, note.clone() + "PERSON_1 signed.");
    assert_eq!(
        f.connector.get_document(CLAUDE, &short, Some(1)).unwrap(),
        f.connector.get_document(CLAUDE, &short, None).unwrap()
    );
    assert!(matches!(
        f.connector.get_document(CLAUDE, &short, Some(2)),
        Err(ConnectorError::NoSuchPart { of: 1 })
    ));
}

/// Done when: with the AI project off, nothing is listed or read: no
/// connector while the setting is off, nothing shared when it starts, and
/// nothing again after Stop sharing.
#[test]
fn with_the_ai_project_off_nothing_is_listed() {
    let temp = tempfile::tempdir().unwrap();
    let vault = Arc::new(Vault::open(temp.path().join("vault"), &KEY).unwrap());
    let setting = mdoc_store::settings::Preferences::default().ai_connector;
    assert!(Connector::start(vault, &setting).is_none());

    let f = fixture();
    let project = f.project("Case");
    let letter = f.ready(Some(&project), "Letter", "Anna Petrova signed.");
    assert_eq!(f.connector.ai_project(), None);
    let nothing = |f: &Fixture| {
        assert!(matches!(
            f.connector.list_documents(CLAUDE),
            Err(ConnectorError::NothingShared)
        ));
        assert!(matches!(
            f.connector.get_document(CLAUDE, &letter, None),
            Err(ConnectorError::NothingShared)
        ));
    };
    nothing(&f);

    f.connector.share(&project).unwrap();
    assert_eq!(f.connector.ai_project(), Some(project.clone()));
    assert_eq!(f.listed().len(), 1);
    f.connector.stop_sharing();
    nothing(&f);
    assert!(f.connector.share(&"0".repeat(32)).is_err());
    nothing(&f);
}

/// A document excluded from AI is never offered: not listed, and refused
/// as one outside the share.
#[test]
fn a_document_excluded_from_ai_is_not_offered() {
    let f = fixture();
    let project = f.project("Case");
    let letter = f.ready(Some(&project), "Letter", "Anna Petrova signed.");
    let kept = f.ready(Some(&project), "Kept", "Anna Petrova kept.");
    (f.vault)
        .update_document(&kept, |d| d.exclude_from_ai = true)
        .unwrap();
    f.connector.share(&project).unwrap();
    let listed: Vec<_> = f.listed().into_iter().map(|row| (row.0, row.1)).collect();
    assert_eq!(listed, [(letter, "Document 1".to_string())]);
    assert!(matches!(
        f.connector.get_document(CLAUDE, &kept, None),
        Err(ConnectorError::NotShared)
    ));
}

/// The list and the outline show headings, and an answer to the document may
/// say what they say: each is noted for the app that got it, the parts it did
/// not get aside. What only the user sees is not.
#[test]
fn what_an_app_got_is_noted() {
    let f = fixture();
    let project = f.project("Case");
    let filler = "No one is named here.\n\n".repeat(3_000);
    let text = format!("# Anna Petrova's lease\n\n{filler}\n\nBoris Ivanov paid.");
    let lease = f.ready(Some(&project), "Lease", &text);
    f.connector.share(&project).unwrap();
    let owner = mdoc_vault::Owner::Project(project);
    let noted = |app: &str| -> Vec<u64> {
        let mut known = f.vault.known(&owner).unwrap();
        let copies = known.project().copies.iter();
        let own = copies.filter(|copy| matches!(&copy.way, Way::Connector(to) if to.app == app));
        let aliases = own.flat_map(|copy| copy.aliases.iter().map(|sent| sent.number));
        aliases.collect()
    };
    assert_eq!(f.connector.listed().unwrap()[0].label, "PERSON_1's lease");
    assert!(noted(CLAUDE).is_empty());
    assert_eq!(f.row(&lease).1, "PERSON_1's lease");
    assert_eq!(noted(CLAUDE), [1]);
    let outline = f.connector.get_document("ChatGPT", &lease, None).unwrap();
    assert!(matches!(outline, Read::Outline { .. }), "{outline:?}");
    assert_eq!(noted("ChatGPT"), [1]);
    f.connector
        .get_document("ChatGPT", &lease, Some(2))
        .unwrap();
    assert_eq!(noted("ChatGPT"), [1, 2]);
    assert_eq!(
        f.connector.label(&lease).unwrap().as_deref(),
        Some("PERSON_1's lease")
    );
    let mut known = f.vault.known(&owner).unwrap();
    let mut link = known.project().copies.iter();
    let link = link.find(|copy| copy.way == Way::Label).unwrap();
    assert_eq!(link.aliases[0].number, 1);
}

/// A document whose own text begins like the note keeps all of it: the
/// note comes from the Vault apart from the text, never parsed out of it.
#[test]
fn a_document_that_begins_like_the_note_keeps_its_text() {
    let f = fixture();
    let project = f.project("Case");
    let text = "Note: names and other identifying details in this document are                 listed below.

---

# Schedule

No one is named.";
    let id = f.ready(Some(&project), "Schedule", text);
    f.connector.share(&project).unwrap();
    assert_eq!(f.text(&id), text);
    let listed = f.connector.list_documents(CLAUDE).unwrap();
    assert_eq!(listed[0].size.chars, text.chars().count());
    assert_eq!(listed[0].label, "Schedule");
}
