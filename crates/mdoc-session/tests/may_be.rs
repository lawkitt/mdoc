//! Whom mdoc asks about, over letters in a Project, and what an answer does.
#[allow(dead_code)]
mod common;

use common::{Editor, Folder};
use mdoc_pii::{Category, Detection, Recognizer, rules::Number};
use mdoc_session::{
    may_be, names,
    open::{Done, Looked, OpenDocument, Who, Whom},
};
use mdoc_store::lists::Lists;
use mdoc_vault::{DocumentOrigin, NewDocument, NewProject, Owner, SourceKind, Vault};
use std::collections::HashSet;

struct Letters {
    _folder: Folder,
    vault: Vault,
    project: String,
}

impl Letters {
    fn new() -> Self {
        let folder = Folder::new();
        let vault = Vault::open(&folder.0, &[7; 32]).unwrap();
        let new = NewProject {
            name: "Lease".into(),
            ..NewProject::default()
        };
        let project = vault.create_project(new).unwrap().id;
        Self {
            _folder: folder,
            vault,
            project,
        }
    }

    /// A letter in the Project, scanned: `found` stand in it.
    fn letter(&self, text: &str, found: &[&str]) -> OpenDocument {
        let new = NewDocument {
            project: Some(self.project.clone()),
            title: "Letter".into(),
            source_kind: SourceKind::Markdown,
            origin: DocumentOrigin::Ordinary,
            markdown: text.to_owned(),
        };
        let id = self.vault.create_document(new).unwrap().id;
        let mut open = OpenDocument::open(&self.vault, &id).unwrap();
        let of = |name: &&str| {
            let all = text.match_indices(*name);
            all.map(|(at, name)| Detection {
                range: at..at + name.len(),
                category: Category::Person,
                score: 1.,
                recognizer: Recognizer::Model,
            })
            .collect::<Vec<_>>()
        };
        let found = found.iter().flat_map(of).collect();
        let (lists, skip) = (Lists::default(), HashSet::new());
        let scan = open.to_scan().expect("a new letter");
        let read = open
            .look()
            .read(&scan, found, Looked::Through, &lists, &skip);
        assert!(open.take_scan(read.expect("the same text")));
        open.asks();
        open
    }

    fn replaced(&self, text: &str, found: &[&str]) -> OpenDocument {
        let mut open = self.letter(text, found);
        open.replace_all(Some(&self.vault), None).unwrap();
        open
    }

    /// The questions of the Names page, in the words of each.
    fn asked(&self, dismissed: &[(Number, Number)]) -> Vec<(String, Vec<String>)> {
        let owner = Owner::Project(self.project.clone());
        let mut known = self.vault.known(&owner).unwrap();
        let list = names::list(&mut known);
        let words = |number: &Number| {
            let listed = list.iter().find(|one| one.number == *number).unwrap();
            listed.words[0].clone()
        };
        (may_be::of_project(&mut known, &list, dismissed).iter())
            .map(|one| (words(&one.name), one.fits.iter().map(words).collect()))
            .collect()
    }
}

/// The questions in `open`.
fn asked_in(open: &mut OpenDocument, apart: &[(Who, Who)]) -> Vec<(Who, Vec<Who>)> {
    open.asks();
    let mentions = open.mentions();
    let rows = open.rows(&mentions);
    let asked = open.may_be(&rows, &[], apart).into_iter();
    asked.map(|one| (one.name, one.fits)).collect()
}

/// The user says that `name` is `whom`.
fn same(letters: &Letters, open: &mut OpenDocument, name: &Who, whom: &Who) -> (Number, Number) {
    say_same(letters, open, name, whom).answer
}

fn say_same(
    letters: &Letters,
    open: &mut OpenDocument,
    name: &Who,
    whom: &Who,
) -> Done<(Number, Number)> {
    let mentions = open.mentions();
    let at = |who: &Who| Some(mentions.iter().find(|one| one.who == *who)?.at);
    let whom = match (at(whom), whom) {
        (Some(at), _) => Whom::At(at),
        (None, Who::Known(number)) => Whom::Name(*number),
        _ => panic!("nobody"),
    };
    let done = open.same_person(Some(&letters.vault), at(name).unwrap(), whom);
    done.expect("the same person")
}

/// "Okafor" of the third letter is one of two; nobody else is asked about.
#[test]
fn a_loose_name_is_asked_about_across_letters() {
    let letters = Letters::new();
    letters.replaced("Daniel Okafor rents it.", &["Daniel Okafor"]);
    letters.replaced("Samuel Okafor pays.", &["Samuel Okafor"]);
    letters.replaced("Okafor called.", &["Okafor"]);
    let both = vec!["Daniel Okafor".to_owned(), "Samuel Okafor".to_owned()];
    assert_eq!(letters.asked(&[]), [("Okafor".to_owned(), both)]);
    // Not Daniel, then not Samuel either.
    let samuel = vec!["Samuel Okafor".to_owned()];
    assert_eq!(letters.asked(&[(1, 3)]), [("Okafor".to_owned(), samuel)]);
    assert_eq!(letters.asked(&[(1, 3), (3, 2)]), []);
}

/// The answer counts for the letter, before Replace too, and a new one asks
/// again, as two people have that name; Separate takes it back.
#[test]
fn the_same_person_before_replace_is_that_letters_where_two_fit() {
    let letters = Letters::new();
    letters.replaced("Daniel Okafor rents it.", &["Daniel Okafor"]);
    letters.replaced("Samuel Okafor pays.", &["Samuel Okafor"]);
    let mut open = letters.letter("Okafor called.", &["Okafor"]);
    let [(name, fits)] = &asked_in(&mut open, &[])[..] else {
        panic!("one question");
    };
    assert!(matches!(name, Who::New(_)), "{name:?}");
    assert_eq!(fits, &[Who::Known(1), Who::Known(2)]);
    // Kept apart here, before it has a number.
    let apart = [(name.clone(), Who::Known(1))];
    assert_eq!(asked_in(&mut open, &apart)[0].1, [Who::Known(2)]);
    let (okafor, samuel) = same(&letters, &mut open, name, &Who::Known(2));
    assert_eq!((samuel, asked_in(&mut open, &[]).len()), (2, 0));
    assert_eq!(open.text(), "PERSON_2 called.");
    let own = letters.replaced(
        "Daniel Okafor wrote. Okafor left.",
        &["Daniel Okafor", "Okafor"],
    );
    assert_eq!(own.text(), "PERSON_1 wrote. PERSON_1 left.");
    let other = letters.replaced("Okafor wrote.", &["Okafor"]);
    assert_eq!(other.text(), "PERSON_4 wrote.");
    assert_eq!(letters.asked(&[]).len(), 1);
    open.follow(&letters.vault).unwrap();
    open.separate(&letters.vault, okafor).unwrap();
    assert_eq!(letters.asked(&[]).len(), 2);
}

/// A question says how far its answer goes: also where the user kept one of
/// the two apart, a new letter asks again.
#[test]
fn a_question_says_whether_its_answer_counts_everywhere() {
    let letters = Letters::new();
    letters.replaced("Samuel Okafor pays.", &["Samuel Okafor"]);
    letters.replaced("Okafor called.", &["Okafor"]);
    let everywhere = |dismissed: &[(Number, Number)]| {
        let owner = Owner::Project(letters.project.clone());
        let mut known = letters.vault.known(&owner).unwrap();
        let list = names::list(&mut known);
        let asked = may_be::of_project(&mut known, &list, dismissed);
        asked.iter().map(|one| one.everywhere).collect::<Vec<_>>()
    };
    assert_eq!(everywhere(&[]), [true]);
    letters.replaced("D. Okafor sat.", &["D. Okafor"]);
    letters.replaced("Daniel Okafor rents it.", &["Daniel Okafor"]);
    // "Okafor" is one of two, "D. Okafor" is Daniel or nobody.
    assert_eq!(everywhere(&[]), [false, true]);
    assert_eq!(everywhere(&[(2, 4), (2, 3)]), [false, true]);
}

/// Also where the second one's name was typed over in this letter: the next
/// letter asks again, and Review says so.
#[test]
fn a_name_typed_over_counts_for_how_far_an_answer_goes() {
    let letters = Letters::new();
    letters.replaced("Samuel Okafor pays.", &["Samuel Okafor"]);
    let mut open = letters.replaced("Daniel Okafor left.", &["Daniel Okafor"]);
    let mut editor = Editor::of(&open);
    editor.typed(&mut open, 0..8, "He");
    let end = open.text().len();
    editor.typed(&mut open, end..end, " Okafor called.");
    assert_eq!(open.text(), "He left. Okafor called.");
    open.asks();
    let mentions = open.mentions();
    let rows = open.rows(&mentions);
    let asked = open.may_be(&rows, &[], &[]);
    let [one] = &asked[..] else {
        panic!("one question: {asked:?}");
    };
    assert!(!one.everywhere);
    let samuel = Who::Known(1);
    same(&letters, &mut open, &one.name, &samuel);
    assert_eq!(open.text(), "He left. PERSON_1 called.");
    let next = letters.replaced("Okafor wrote.", &["Okafor"]);
    assert_eq!(next.text(), "PERSON_4 wrote.");
}

/// Neither has a number yet, where the letter has two whom it may be.
#[test]
fn two_new_names_are_one_before_replace() {
    let letters = Letters::new();
    let names = ["Daniel Okafor", "Samuel Okafor", "Okafor"];
    let text = "Daniel Okafor met Samuel Okafor.\n\nOkafor paid.";
    let mut open = letters.letter(text, &names);
    let asked = asked_in(&mut open, &[]);
    let [(name, fits)] = &asked[..] else {
        panic!("one question: {asked:?}");
    };
    same(&letters, &mut open, name, &fits[1]);
    open.asks();
    open.replace_all(Some(&letters.vault), None).unwrap();
    let [daniel, samuel, okafor] = [0, 1, 2].map(|at| {
        let place = &open.state().places[at];
        open.state().text[place.range.clone()].to_owned()
    });
    assert_ne!(daniel, samuel);
    assert_eq!(okafor, samuel);
}

/// The titles say that they are two, in other letters and here.
#[test]
fn a_mrs_is_never_asked_to_be_a_mr() {
    let letters = Letters::new();
    letters.replaced("Mr Daniel Okafor rents it.", &["Daniel Okafor"]);
    let mut open = letters.letter("Mrs Okafor called.", &["Okafor"]);
    assert_eq!(asked_in(&mut open, &[]), []);
    open.replace_all(Some(&letters.vault), None).unwrap();
    assert_eq!(asked_in(&mut open, &[]), []);
    assert_eq!(letters.asked(&[]), []);
}

/// The shorter one stands first: its alias is shorter or longer than its
/// words, and the other is still found.
#[test]
fn the_shorter_name_may_stand_first() {
    let letters = Letters::new();
    let names = ["Daniel Christensen", "Samuel Christensen", "Christensen"];
    let text = "Christensen called. Daniel Christensen met Samuel Christensen.";
    let mut open = letters.letter(text, &names);
    let mut editor = Editor::of(&open);
    let (name, fits) = asked_in(&mut open, &[]).remove(0);
    let done = say_same(&letters, &mut open, &name, &fits[1]);
    let alias = format!("PERSON_{}", done.answer.1);
    let wanted = format!("{alias} called. Daniel Christensen met {alias}.");
    assert_eq!(open.text(), wanted);
    // Undone, nothing in the letter is settled.
    editor.act(&mut open, &done.edits, true);
    assert!(editor.travel(&mut open, true));
    assert_eq!(open.text(), text);
    assert_eq!(asked_in(&mut open, &[]), [(name, fits)]);
}

/// Both have a number from other letters, and wait here.
#[test]
fn the_same_person_replaces_known_names_that_wait() {
    let letters = Letters::new();
    letters.replaced("Олег Титов живёт тут.", &["Олег Титов"]);
    letters.replaced("Титова звонила.", &["Титова"]);
    let mut open = letters.letter("Титова писала.", &["Титова"]);
    let (name, fits) = asked_in(&mut open, &[]).remove(0);
    assert_eq!((&name, &fits[..]), (&Who::Known(2), &[Who::Known(1)][..]));
    same(&letters, &mut open, &name, &fits[0]);
    assert_eq!(open.text(), "PERSON_1 писала.");
}

/// Changed here and not saved yet: what the letter said before is no title.
#[test]
fn an_unsaved_title_counts_as_it_is_now() {
    let letters = Letters::new();
    letters.replaced("Mr Daniel Okafor rents it.", &["Daniel Okafor"]);
    let mut open = letters.replaced("Mr Okafor called.", &["Okafor"]);
    assert_eq!(asked_in(&mut open, &[]).len(), 1);
    Editor::of(&open).typed(&mut open, 0..2, "Mrs");
    assert_eq!(asked_in(&mut open, &[]), []);
}

/// Two full names of which one may be a case of the other.
#[test]
fn a_first_name_fits_both_full_names() {
    let letters = Letters::new();
    letters.replaced("Daniel Robert pays.", &["Daniel Robert"]);
    letters.replaced("Daniel Roberts pays.", &["Daniel Roberts"]);
    letters.replaced("Daniel called.", &["Daniel"]);
    letters.replaced("Daniel James Robert pays.", &["Daniel James Robert"]);
    let all = ["Daniel Robert", "Daniel Roberts", "Daniel James Robert"];
    let all = all.map(str::to_owned).to_vec();
    assert!(letters.asked(&[]).contains(&("Daniel".to_owned(), all)));
}
