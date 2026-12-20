//! A move to a Project that forgot a name the document restores
//! (docs/specs/names-moves.md): it asks first, the name restores nothing
//! there, and everything restores again after a move back.
mod common;

use common::{Folder, new_document, new_project, person};
use mdoc_pii::names::{NameRef, Names};
use mdoc_pii::saved::{SavedApplied, SavedReview};
use mdoc_vault::{Move, NewReply, Owner, ReplyOwner, Vault};

/// "PERSON_1 signed.", PERSON_1 replaced as Anna Petrova, in Project
/// `project`.
fn letter(vault: &Vault, project: &str, anna: &NameRef) -> String {
    let new = new_document(Some(project), "Letter", "PERSON_1 signed.");
    let id = vault.create_document(new).unwrap().id;
    let applied = vec![SavedApplied {
        id: 1,
        range: 0..8,
        name: anna.clone(),
    }];
    let review = SavedReview {
        next_id: 2,
        applied,
        ..Default::default()
    };
    (vault.update_document(&id, |d| d.review = Some(review))).unwrap();
    id
}

fn reply(vault: &Vault, document: &str) -> String {
    let new = NewReply {
        owner: ReplyOwner::Document(document.into()),
        title: "Reply".into(),
        source_app: None,
        markdown: "PERSON_1 agrees.".into(),
    };
    vault.save_reply(new).unwrap().id
}

fn restored(vault: &Vault, reply: &str) -> String {
    vault.restore_reply(reply).unwrap().text
}

/// What the document's one replaced occurrence restores where it is.
fn occurrence(vault: &Vault, document: &str) -> Option<String> {
    let stored = vault.document(document).unwrap();
    let owner =
        (stored.project.clone()).map_or_else(|| Owner::Document(document.into()), Owner::Project);
    let names = vault.names(&owner).unwrap().table();
    let at = stored.review.unwrap().applied[0].name.clone();
    (names.name(&at.name)).and_then(|name| name.text(&at.wording).map(str::to_string))
}

fn done(answer: Move) -> mdoc_vault::Moved {
    answer.done().expect("it asks nothing")
}

/// A letter and a memo of Anna's in one Project, each with a reply; a
/// second Project the note took her to, which forgot her since.
struct Forgotten {
    folder: Folder,
    vault: Vault,
    home: String,
    there: String,
    anna: NameRef,
    letter: String,
    memo: String,
    replies: [String; 2],
}

impl Forgotten {
    fn new() -> Self {
        let folder = Folder::new();
        let vault = folder.open();
        let home = new_project(
            &vault,
            "Home",
            &[person("PERSON_1", &["Anna Petrova", "Anna"])],
        )
        .id;
        let name = vault.names(&Owner::Project(home.clone())).unwrap().names()[0].clone();
        let anna = NameRef {
            wording: name.wordings[0].0.clone(),
            name: name.id,
        };
        let [letter, memo, note] = [(); 3].map(|()| letter(&vault, &home, &anna));
        let there = new_project(&vault, "Lease", &[]).id;
        done(vault.move_document(&note, Some(&there), &[]).unwrap());
        let names = vault.names(&Owner::Project(there.clone())).unwrap();
        names.forget(&anna.name).unwrap();
        let replies = [reply(&vault, &letter), reply(&vault, &memo)];
        Self {
            folder,
            vault,
            home,
            there,
            anna,
            letter,
            memo,
            replies,
        }
    }

    fn restores(&self) -> [String; 2] {
        [0, 1].map(|n| restored(&self.vault, &self.replies[n]))
    }
}

/// The move asks and writes nothing until the user agreed to each name it
/// asks about; there the name restores nothing, in the text or a reply,
/// and every other document and reply restores as it did; back, by its
/// Undo or a move, all of it restores again.
#[test]
fn a_move_to_a_project_that_forgot_a_name_asks_and_a_move_back_restores_it() {
    for undo in [false, true] {
        let of = Forgotten::new();
        let vault = &of.vault;
        let (home, there) = (of.home.as_str(), of.there.as_str());
        let before = (of.folder.files(), vault.document(&of.letter).unwrap());
        let Move::Asks(names) = vault.move_document(&of.letter, Some(there), &[]).unwrap() else {
            panic!("it moved without asking");
        };
        let asked: Vec<_> = (names.iter()).map(|n| (&n.id, n.text.as_str())).collect();
        assert_eq!(asked, [(&of.anna.name, "Anna Petrova")]);
        assert_eq!(of.folder.files(), before.0, "nothing is written");

        let agreed = [of.anna.name.clone()];
        let moved = done((vault.move_document(&of.letter, Some(there), &agreed)).unwrap());
        assert_eq!(occurrence(vault, &of.letter), None);
        assert_eq!(of.restores(), ["PERSON_1 agrees.", "Anna Petrova agrees."]);
        assert_eq!(occurrence(vault, &of.memo).as_deref(), Some("Anna Petrova"));
        let table = vault.names(&Owner::Project(there.into())).unwrap().table();
        assert!(table.names.iter().all(|name| name.wordings.is_empty()));

        done(if undo {
            vault.undo_move(&moved.undo, &[]).unwrap()
        } else {
            vault.move_document(&of.letter, Some(home), &[]).unwrap()
        });
        assert_eq!(
            occurrence(vault, &of.letter).as_deref(),
            Some("Anna Petrova")
        );
        assert_eq!(of.restores(), ["Anna Petrova agrees."; 2].map(String::from));
        assert_eq!(
            vault.document(&of.letter).unwrap().markdown,
            before.1.markdown
        );
    }
}

/// An Undo asks too, when the Project the document left forgot a name
/// since.
#[test]
fn an_undo_asks_when_the_project_it_returns_to_forgot_a_name() {
    let of = Forgotten::new();
    let other = new_project(&of.vault, "Other", &[]).id;
    let moved = done((of.vault.move_document(&of.letter, Some(&other), &[])).unwrap());
    let names = of.vault.names(&Owner::Project(of.home.clone())).unwrap();
    names.forget(&of.anna.name).unwrap();
    let Move::Asks(asked) = of.vault.undo_move(&moved.undo, &[]).unwrap() else {
        panic!("it moved without asking");
    };
    assert_eq!(restored(&of.vault, &of.replies[0]), "Anna Petrova agrees.");
    let agreed: Vec<String> = asked.into_iter().map(|name| name.id).collect();
    done(of.vault.undo_move(&moved.undo, &agreed).unwrap());
    assert_eq!(restored(&of.vault, &of.replies[0]), "PERSON_1 agrees.");
}

/// A name only a reply restores is asked about; so is a second name
/// forgotten after the user was asked about the first.
#[test]
fn a_name_of_a_reply_alone_or_forgotten_since_is_asked_about() {
    let of = Forgotten::new();
    (of.vault)
        .update_document(&of.letter, |d| {
            (d.markdown, d.review) = ("Signed.".into(), None)
        })
        .unwrap();
    let home = of.vault.names(&Owner::Project(of.home.clone())).unwrap();
    let there = of.vault.names(&Owner::Project(of.there.clone())).unwrap();
    let boris = (home.new_name(mdoc_pii::Category::Person, &["Boris"], None)).unwrap()[0].clone();
    let alias = home.name(&boris.name).unwrap().alias;
    let bring = |text: &str| {
        let new = new_document(Some(&of.home), "Second", text);
        let id = of.vault.create_document(new).unwrap().id;
        let new = NewReply {
            owner: ReplyOwner::Document(id.clone()),
            title: "Reply".into(),
            source_app: None,
            markdown: format!("{alias} and PERSON_1."),
        };
        (id, of.vault.save_reply(new).unwrap().id)
    };
    let (first, second) = (bring("One."), bring("Two."));
    let agreed = [of.anna.name.clone()];
    let mover = |id: &str, agreed: &[String]| {
        (of.vault.move_document(id, Some(&of.there), agreed)).unwrap()
    };
    let Move::Asks(asked) = mover(&first.0, &[]) else {
        panic!("a reply's name is asked about");
    };
    assert_eq!(asked.len(), 1);
    done(mover(&first.0, &agreed));
    assert_eq!(restored(&of.vault, &first.1), "Boris and PERSON_1.");

    there.forget(&boris.name).unwrap();
    let Move::Asks(asked) = mover(&second.0, &agreed) else {
        panic!("a name forgotten since is asked about");
    };
    let texts: Vec<_> = asked.iter().map(|name| name.text.as_str()).collect();
    assert_eq!(texts, ["Anna Petrova", "Boris"]);
}

/// A name that only came forgotten is not forgotten there: a document that
/// brings it live makes it live, and nothing is asked.
#[test]
fn a_name_that_came_forgotten_is_live_once_a_document_brings_it_live() {
    let of = Forgotten::new();
    let vault = &of.vault;
    let [third, fourth] = ["Third", "Fourth"].map(|name| new_project(vault, name, &[]).id);
    done((vault.move_document(&of.memo, Some(&third), &[])).unwrap());
    let home = vault.names(&Owner::Project(of.home.clone())).unwrap();
    home.forget(&of.anna.name).unwrap();
    done((vault.move_document(&of.letter, Some(&fourth), &[])).unwrap());
    assert_eq!(occurrence(vault, &of.letter), None);
    done((vault.move_document(&of.memo, Some(&fourth), &[])).unwrap());
    for document in [&of.letter, &of.memo] {
        assert_eq!(occurrence(vault, document).as_deref(), Some("Anna Petrova"));
    }
    assert_eq!(of.restores(), ["Anna Petrova agrees."; 2].map(String::from));
    // Forgotten there by the user, it is asked about from then on.
    let names = vault.names(&Owner::Project(fourth.clone())).unwrap();
    names.forget(&of.anna.name).unwrap();
    done((vault.move_document(&of.letter, Some(&of.home), &[])).unwrap());
    assert_eq!(restored(vault, &of.replies[0]), "PERSON_1 agrees.");
}
