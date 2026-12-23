//! A move to a Project that forgot a name the document restores
//! (docs/specs/names-moves.md): it asks first, the name restores nothing
//! there, and everything restores again after a move back.
mod common;

use common::{Folder, copied, copied_now, new_document, new_project, person, seed};
use mdoc_pii::names::{NameRef, Names};
use mdoc_pii::saved::{SavedApplied, SavedReview, SavedWording};
use mdoc_vault::{Move, NewReply, Owner, ProjectDocuments, ReplyOwner, Vault};

/// "PERSON_1 signed.", PERSON_1 replaced as Anna Petrova, in Project
/// `project`.
fn letter(vault: &Vault, project: &str, anna: &NameRef) -> String {
    let new = new_document(Some(project), "Letter", "PERSON_1 signed.");
    let id = vault.create_document(new).unwrap().id;
    replace(vault, &id, anna);
    id
}

fn replace(vault: &Vault, id: &str, anna: &NameRef) {
    let applied = vec![SavedApplied {
        form_of: None,
        id: 1,
        range: 0..8,
        name: anna.clone(),
    }];
    let review = SavedReview {
        next_id: 2,
        applied,
        ..Default::default()
    };
    (vault.update_document(id, |d| d.review = Some(review))).unwrap();
}

/// A reply to a hand copy of `document`.
fn reply(vault: &Vault, document: &str) -> String {
    copied_now(vault, document);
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

/// What Forget's question says (#2063): it reaches the Project's own names.
/// A letter that came from Unfiled or another Project restores the name
/// again once it is back there, by a move or its Project's delete.
#[test]
fn a_letter_back_where_it_came_from_restores_a_name_its_project_forgot() {
    for (unfiled, deleted) in [(true, false), (true, true), (false, false)] {
        let folder = Folder::new();
        let vault = folder.open();
        let anna = [person("PERSON_1", &["Anna Petrova"])];
        let home = (!unfiled).then(|| new_project(&vault, "Home", &anna).id);
        let new = new_document(home.as_deref(), "Letter", "PERSON_1 signed.");
        let letter = vault.create_document(new).unwrap().id;
        let own = Owner::Document(letter.clone());
        if unfiled {
            seed(&vault, &own, &anna);
        }
        let owner = home.clone().map_or(own, Owner::Project);
        let name = vault.names(&owner).unwrap().names()[0].clone();
        let anna = NameRef {
            wording: name.wordings[0].0.clone(),
            name: name.id,
        };
        replace(&vault, &letter, &anna);
        let reply = reply(&vault, &letter);
        let there = new_project(&vault, "Lease", &[]).id;
        done(vault.move_document(&letter, Some(&there), &[]).unwrap());
        let names = vault.names(&Owner::Project(there.clone())).unwrap();
        names.forget(&anna.name).unwrap();
        assert_eq!(restored(&vault, &reply), "PERSON_1 agrees.");

        if deleted {
            (vault.delete_project(&there, ProjectDocuments::MoveToUnfiled)).unwrap();
        } else {
            done(vault.move_document(&letter, home.as_deref(), &[]).unwrap());
        }
        assert_eq!(restored(&vault, &reply), "Anna Petrova agrees.");
        assert_eq!(occurrence(&vault, &letter).as_deref(), Some("Anna Petrova"));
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
        // Copied when its text still named both.
        let markdown = format!("{alias} and PERSON_1.");
        copied(&of.vault, &id, &markdown);
        let new = NewReply {
            owner: ReplyOwner::Document(id.clone()),
            title: "Reply".into(),
            source_app: None,
            markdown,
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

/// Boris, whom a reply alone names, merged into Anna at home. `there`, what
/// the Project the letter goes to has of her: forgotten, of another
/// category, or apart from a Clara she is one with at home.
fn merged_reply(there: &str) -> (Folder, Vault, String, String, String) {
    let folder = Folder::new();
    let vault = folder.open();
    let people = ["Anna Petrova", "Boris Ivanov", "Clara Moss"];
    let known: Vec<_> = (people.iter().enumerate())
        .map(|(n, name)| person(&format!("PERSON_{}", n + 1), &[name]))
        .collect();
    let home = new_project(&vault, "Home", &known).id;
    let names = vault.names(&Owner::Project(home.clone())).unwrap();
    let [anna, boris, clara] = [0, 1, 2].map(|n| {
        let name = names.names()[n].clone();
        NameRef {
            wording: name.wordings[0].0.clone(),
            name: name.id,
        }
    });
    let applied = |text: &str, names: &[&NameRef]| {
        let id = (vault.create_document(new_document(Some(&home), "Letter", text)))
            .unwrap()
            .id;
        let applied = (text.match_indices("PERSON_").zip(names).zip(1..))
            .map(|(((start, _), name), id)| SavedApplied {
                form_of: None,
                id,
                range: start..start + 8,
                name: (*name).clone(),
            })
            .collect();
        let review = SavedReview {
            next_id: 9,
            applied,
            ..Default::default()
        };
        (vault.update_document(&id, |d| d.review = Some(review))).unwrap();
        id
    };
    let lease = new_project(&vault, "Lease", &[]).id;
    let note = applied("PERSON_1 met PERSON_3.", &[&anna, &clara]);
    done(vault.move_document(&note, Some(&lease), &[]).unwrap());
    let table = vault.names(&Owner::Project(lease.clone())).unwrap();
    match there {
        "forgotten" => table.forget(&anna.name).unwrap(),
        "category" => {
            drop((table.set_category(&anna.name, mdoc_pii::Category::Organization)).unwrap())
        }
        _ => drop(names.merge(&clara.name, &anna.name).unwrap()),
    }
    let letter = applied("PERSON_3 signed.", &[&clara]);
    // Copied when its text still named Boris.
    copied(&vault, &letter, "PERSON_2 and PERSON_3.");
    let new = NewReply {
        owner: ReplyOwner::Document(letter.clone()),
        title: "Reply".into(),
        source_app: None,
        markdown: "PERSON_2 agrees.".into(),
    };
    let reply = vault.save_reply(new).unwrap().id;
    names.merge(&boris.name, &anna.name).unwrap();
    (folder, vault, lease, letter, reply)
}

/// A reply's name whose group does not come, or stands apart there, brings
/// its own words; one merged into a name forgotten there is asked about,
/// as the name the reply shows.
#[test]
fn a_reply_s_merged_name_restores_after_a_move_or_is_asked_about() {
    for there in ["forgotten", "category", "apart"] {
        let (_folder, vault, lease, letter, reply) = merged_reply(there);
        assert_eq!(restored(&vault, &reply), "Anna Petrova agrees.", "{there}");
        let answer = vault.move_document(&letter, Some(&lease), &[]).unwrap();
        if let Move::Asks(asked) = &answer {
            assert_eq!(there, "forgotten");
            let texts: Vec<_> = asked.iter().map(|name| name.text.as_str()).collect();
            assert_eq!(texts, ["Anna Petrova"]);
            let agreed = [asked[0].id.clone()];
            done((vault.move_document(&letter, Some(&lease), &agreed)).unwrap());
        } else {
            assert_ne!(there, "forgotten");
        }
        assert_eq!(restored(&vault, &reply), "Boris Ivanov agrees.", "{there}");
    }
}

/// Two names that are one: the question names the one forgotten where a
/// letter goes; both forgotten there, it names both, since each has words of
/// its own (#2013), and calls neither apart there; only proposed in a
/// letter, they are one where it goes, too.
#[test]
fn two_names_that_are_one_are_each_asked_about_and_stay_one() {
    const TEXT: &str = "Anna Petrova met Boris Ivanov.";
    let folder = Folder::new();
    let vault = folder.open();
    let known = [
        person("PERSON_1", &["Anna Petrova"]),
        person("PERSON_2", &["Boris Ivanov"]),
    ];
    let home = new_project(&vault, "Home", &known).id;
    let names = vault.names(&Owner::Project(home.clone())).unwrap();
    let [anna, boris] = [0, 1].map(|n| {
        let name = names.names()[n].clone();
        NameRef {
            wording: name.wordings[0].0.clone(),
            name: name.id,
        }
    });
    let document = |text: &str, review: SavedReview| {
        let id = (vault.create_document(new_document(Some(&home), "Letter", text))).unwrap();
        (vault.update_document(&id.id, |d| d.review = Some(review))).unwrap();
        id.id
    };
    let applied = || {
        let at = |(id, range, name): (u64, _, &NameRef)| SavedApplied {
            form_of: None,
            id,
            range,
            name: name.clone(),
        };
        let review = SavedReview {
            next_id: 3,
            applied: [(1, 0..8, &anna), (2, 13..21, &boris)].map(at).into(),
            ..Default::default()
        };
        document("PERSON_1 met PERSON_2.", review)
    };
    let found = |(id, range, name): (u64, _, &NameRef)| SavedWording {
        form_of: None,
        id,
        name: Some(name.clone()),
        category: None,
        mentions: vec![range],
        source: None,
        keep: None,
        keep_default: false,
        priority: 0,
        detected: false,
        recognizer: None,
        mid_sentence: false,
        cues: None,
        managed: false,
        own: None,
        every_mention: false,
        surname: false,
    };
    let proposed = SavedReview {
        next_id: 3,
        wordings: [(1, 0..12, &anna), (2, 17..29, &boris)].map(found).into(),
        ..Default::default()
    };
    let [note, letter] = [applied(), applied()];
    let proposal = document(TEXT, proposed);
    let there = new_project(&vault, "Lease", &[]).id;
    done(vault.move_document(&note, Some(&there), &[]).unwrap());
    let table = vault.names(&Owner::Project(there.clone())).unwrap();
    names.merge(&boris.name, &anna.name).unwrap();
    let mut agreed = Vec::new();
    let both = ["Anna Petrova", "Boris Ivanov"];
    for (forgotten, named) in [(&boris, &both[1..]), (&anna, &both[..])] {
        table.forget(&forgotten.name).unwrap();
        let Move::Asks(asked) = vault.move_document(&letter, Some(&there), &[]).unwrap() else {
            panic!("it moved without asking");
        };
        let texts: Vec<_> = asked.iter().map(|name| name.text.as_str()).collect();
        assert_eq!(texts, named);
        agreed = asked.iter().map(|name| name.id.clone()).collect();
    }
    let moved = done((vault.move_document(&letter, Some(&there), &agreed)).unwrap());
    assert!(!moved.apart);

    let other = new_project(&vault, "Other", &[]).id;
    done((vault.move_document(&proposal, Some(&other), &[])).unwrap());
    let names = vault.names(&Owner::Project(other)).unwrap();
    assert_eq!(names.shown(&boris.name).unwrap().id, anna.name);
}

/// Two names that are one, only one of them forgotten where a letter goes,
/// the letter and its reply showing the other. With the words the question
/// shows it restores no more there, as the user was told; with words of its
/// own it restores those. Moved back, by its Undo or a move, all restores.
#[test]
fn a_name_one_with_a_forgotten_one_comes_as_the_question_said() {
    const ANNA: &str = "Anna Petrova";
    for (words, there) in [(ANNA, None), ("Boris Ivanov", Some("Boris Ivanov"))] {
        for undo in [false, true] {
            let folder = Folder::new();
            let vault = folder.open();
            let known = [person("PERSON_2", &[ANNA]), person("PERSON_1", &[words])];
            let home = new_project(&vault, "Home", &known).id;
            let names = vault.names(&Owner::Project(home.clone())).unwrap();
            let [anna, other] = [0, 1].map(|n| {
                let name = names.names()[n].clone();
                NameRef {
                    wording: name.wordings[0].0.clone(),
                    name: name.id,
                }
            });
            names.merge(&other.name, &anna.name).unwrap();
            let note = letter(&vault, &home, &anna);
            let lease = new_project(&vault, "Lease", &[]).id;
            done(vault.move_document(&note, Some(&lease), &[]).unwrap());
            let table = vault.names(&Owner::Project(lease.clone())).unwrap();
            table.forget(&anna.name).unwrap();

            let letter = letter(&vault, &home, &other);
            let reply = reply(&vault, &letter);
            let before = (occurrence(&vault, &letter), restored(&vault, &reply));
            assert_eq!(before.1, "Anna Petrova agrees.");
            let Move::Asks(asked) = vault.move_document(&letter, Some(&lease), &[]).unwrap() else {
                panic!("it moved {words} without asking");
            };
            let texts: Vec<_> = asked.iter().map(|name| name.text.as_str()).collect();
            assert_eq!(texts, [ANNA]);
            let agreed: Vec<_> = asked.into_iter().map(|name| name.id).collect();
            let moved = done((vault.move_document(&letter, Some(&lease), &agreed)).unwrap());
            assert_eq!(occurrence(&vault, &letter).as_deref(), there);
            let reads = format!("{} agrees.", there.unwrap_or("PERSON_1"));
            assert_eq!(restored(&vault, &reply), reads);

            done(match undo {
                true => vault.undo_move(&moved.undo, &[]).unwrap(),
                false => vault.move_document(&letter, Some(&home), &[]).unwrap(),
            });
            let after = (occurrence(&vault, &letter), restored(&vault, &reply));
            assert_eq!(after, before, "{words}, moved back, undo {undo}");
        }
    }
}
