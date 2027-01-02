//! Whom mdoc asks about, over letters in a Project, and what an answer does.
#[allow(dead_code)]
mod common;

use common::{Editor, Folder};
use mdoc_pii::{
    Category, Detection, Recognizer,
    rules::{Number, Refused},
};
use mdoc_session::{
    may_be, names,
    open::{Choice, Done, Looked, OpenDocument, Reach, Spot, Who, Whom},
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
    assert_eq!(own.text(), "PERSON_1 wrote. PERSON_4 left.");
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

/// A name that no letter has is nobody's to ask about, but may be the one whom
/// a letter means.
#[test]
fn a_name_in_no_letter_is_only_somebody_who_fits() {
    let letters = Letters::new();
    letters.replaced("Daniel Okafor rents it.", &["Daniel Okafor"]);
    let owner = Owner::Project(letters.project.clone());
    let add = |words: &str| {
        let add = |p: &mut mdoc_pii::rules::Project<'_>| p.add_name(Category::Person, words);
        letters.vault.act_on_names(&owner, None, add).unwrap();
    };
    add("D. Okafor");
    assert_eq!(letters.asked(&[]), []);
    add("Samuel Okafor");
    letters.replaced("Okafor called.", &["Okafor"]);
    let asked = letters.asked(&[]);
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, "Okafor");
    assert!(asked[0].1.contains(&"Samuel Okafor".to_owned()));
    // Their first letter has them, not somebody new.
    let samuel = letters.replaced("Samuel Okafor paid.", &["Samuel Okafor"]);
    assert_eq!(samuel.text(), "PERSON_3 paid.");
}

/// Nor is a name whose only places went: Replace was undone, or the user said
/// who they are.
#[test]
fn a_name_whose_places_went_is_not_asked_about() {
    for undone in [true, false] {
        let letters = Letters::new();
        letters.replaced("Ayla Demir rents it.", &["Ayla Demir"]);
        let mut letter = letters.letter("Demir called.", &["Demir"]);
        let mut editor = Editor::of(&letter);
        let done = letter.replace_all(Some(&letters.vault), None).unwrap();
        editor.act(&mut letter, &done.edits, done.step);
        assert_eq!(letters.asked(&[]).len(), 1);
        if undone {
            assert!(editor.travel(&mut letter, true));
            letter.save(&letters.vault).unwrap();
        } else {
            letter.asks();
            let this = Choice {
                at: letter.mentions()[0].at,
                reach: Reach::This,
            };
            let done = letter.same_as(Some(&letters.vault), &[this], Whom::Name(1), &[]);
            done.expect("Ayla");
        }
        assert_eq!(letters.asked(&[]), [], "undone: {undone}");
    }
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

/// Somebody known only by the surname, whom a title or the user keeps apart
/// from the full name with it: a new letter asks with both, and the answer is
/// for that letter. Whom its own title rules out is not among them.
#[test]
fn one_kept_apart_from_the_full_name_is_asked_about_with_it() {
    // Also where the title was replaced with the name.
    for found in ["Whitlock", "Mr Whitlock"] {
        let letters = Letters::new();
        letters.replaced("Mrs Agnes Whitlock came.", &["Agnes Whitlock"]);
        letters.replaced("Mr Whitlock rang.", &[found]);
        let asked = |text: &str| {
            let mut open = letters.letter(text, &["Whitlock"]);
            open.asks();
            let rows = open.rows(&open.mentions());
            let mut asked = open.may_be(&rows, &[], &[]).into_iter();
            asked.next().map(|one| (one.fits, one.everywhere))
        };
        let (agnes, he) = (Who::Known(1), Who::Known(2));
        let both = (vec![agnes.clone(), he], false);
        assert_eq!(asked("Whitlock called."), Some(both), "{found}");
        let hers = asked("Mrs Whitlock has it.").map(|(fits, _)| fits);
        assert_eq!(hers, Some(vec![agnes]), "{found}");
        assert_eq!(asked("Mr Whitlock left."), None, "{found}");
    }

    let letters = Letters::new();
    letters.replaced("Nora Falk paid.", &["Nora Falk"]);
    letters.replaced("Falk wrote.", &["Falk"]);
    assert_eq!(
        letters.replaced("Falk sat.", &["Falk"]).text(),
        "PERSON_2 sat."
    );
    let apart = |project: &mut mdoc_vault::Project| {
        project.dismiss(2, 1);
    };
    letters
        .vault
        .update_project(&letters.project, apart)
        .unwrap();
    assert_eq!(
        letters.replaced("Falk left.", &["Falk"]).text(),
        "PERSON_3 left."
    );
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

/// "Daniel Okafor" in a letter is his brother Samuel, says the user: nobody
/// asks whether the two are one because of it, whoever has the lower number.
/// Undo brings back what was asked.
#[test]
fn words_given_by_hand_ask_nothing() {
    let brothers = ["Samuel Okafor", "Daniel Okafor"];
    for first in [0, 1] {
        let letters = Letters::new();
        letters.replaced("Okafor called.", &["Okafor"]);
        for name in [brothers[first], brothers[1 - first]] {
            letters.replaced(&format!("{name} signed."), &[name]);
        }
        let text = "Daniel Okafor rang. Daniel Okafor wrote.";
        let mut letter = letters.replaced(text, &brothers[1..]);
        let mut editor = Editor::of(&letter);
        let (before, on_page) = (asked_in(&mut letter, &[]), letters.asked(&[]));
        assert_eq!((before.len(), on_page.len()), (0, 1));
        let list = names::list(&mut letter.known().clone());
        let samuel = list.iter().find(|one| one.words == brothers[..1]);
        let samuel = samuel.expect("his name").number;
        let give = |letter: &mut OpenDocument, editor: &mut Editor, reach| {
            let mentions = letter.mentions();
            let mut his = mentions.iter().filter(|one| one.who != Who::Known(samuel));
            let at = his.next().expect("a place").at;
            let whom = Whom::Name(samuel);
            let done = letter.same_as(Some(&letters.vault), &[Choice { at, reach }], whom, &[]);
            let done = done.expect("his brother's");
            editor.act(letter, &done.edits, done.step);
            assert_eq!(asked_in(letter, &[]), []);
            assert_eq!(letters.asked(&[]), on_page);
        };
        // One of the two places, and then the other: all are given by hand.
        give(&mut letter, &mut editor, Reach::This);
        give(&mut letter, &mut editor, Reach::All);
        while editor.travel(&mut letter, true) {}
        assert_eq!(asked_in(&mut letter, &[]), before);
        assert_eq!(letter.text().matches("PERSON").count(), 2);
    }
}

/// Nor where all that another letter has of Samuel is given by hand, too.
#[test]
fn words_given_by_hand_ask_nothing_beside_others() {
    let letters = Letters::new();
    letters.replaced("Daniel Okafor paid.", &["Daniel Okafor"]);
    let mut other = letters.letter("Samuel Okafor wrote.", &["Samuel Okafor"]);
    let first = |open: &OpenDocument| Choice {
        at: open.mentions()[0].at,
        reach: Reach::This,
    };
    let vault = Some(&letters.vault);
    let this = first(&other);
    let samuel = other.new_alias(vault, this, None).expect("a name").answer;
    let mut letter = letters.replaced("Daniel Okafor rang.", &["Daniel Okafor"]);
    let this = first(&letter);
    let done = letter.same_as(vault, &[this], Whom::Name(samuel), &[]);
    done.expect("his brother's");
    assert_eq!(asked_in(&mut letter, &[]), []);
}

/// Somebody all of whose places are given by hand, and who stands nowhere
/// else, goes by those words: "Hart" may be Maya Hart.
#[test]
fn words_given_by_hand_ask_where_there_are_no_others() {
    let letters = Letters::new();
    let found = ["Ann Lee", "Maya Hart"];
    let mut letter = letters.replaced("Ann Lee met Maya Hart.", &found);
    for from in ["Ann Lee", "Maya Hart"] {
        let mentions = letter.mentions();
        let at = |words: &str| {
            let mut of = mentions.iter();
            let of = of.find(|one| one.words.as_deref() == Some(words));
            of.expect("a place").at
        };
        let this = Choice {
            at: at(from),
            reach: Reach::This,
        };
        let vault = Some(&letters.vault);
        match from {
            "Ann Lee" => drop(letter.new_alias(vault, this, None).expect("somebody new")),
            _ => drop(
                letter
                    .same_as(vault, &[this], Whom::At(at("Ann Lee")), &[])
                    .expect("the same"),
            ),
        }
    }
    let at = letter.text().len();
    let done = letter.act(Some(&letters.vault), |p, d| {
        p.edit(d, at..at, " Hart left.")?;
        p.point(d, (at + 1).into()..(at + 5).into(), Category::Person);
        Ok(())
    });
    done.expect("pointed at");
    let asked = asked_in(&mut letter, &[]);
    assert_eq!(asked.len(), 1, "{asked:?}");
}

/// Two stay two, too, where no alias can replace the full name of the one, who
/// is somebody new, and "Lee" alone gets the number.
#[test]
fn a_full_name_that_stays_in_the_text_counts() {
    let letters = Letters::new();
    let vault = Some(&letters.vault);
    letters.replaced("Miriam Reed called.", &["Miriam Reed"]);
    let text = "Miriam Reed met Lee. The old Ann** Lee left.";
    let mut letter = letters.replaced(text, &["Miriam Reed"]);
    // The user corrects how long her name is, and then makes a part bold.
    for real in [16..19, 25..38, 29..38] {
        let at = letter.shown(&real);
        letter.point(vault, at, Category::Person).expect("a name");
    }
    let bold = letter.act(vault, |p, d| {
        let at = d.state.text.find("old").ok_or(Refused::Missing)?;
        p.edit(d, at..at, "**")
    });
    bold.expect("typed");
    letter.asks();
    let miriam = Choice {
        at: Spot { start: 0, end: 11 },
        reach: Reach::All,
    };
    let lee = Whom::At(Spot { start: 16, end: 19 });
    letter
        .same_as(vault, &[miriam], lee, &[])
        .expect("Lee's place");
    assert!((letter.names().iter()).all(|(_, name)| name.into.is_none()));
}

/// "J. Lee" is no full name, whatever is bold in it.
#[test]
fn a_bold_initial_is_no_full_name() {
    let letters = Letters::new();
    let letter = letters.replaced("**J.** Lee met Ann Lee.", &["**J.** Lee", "Ann Lee"]);
    let [j, ann] = [0, 1].map(|at| letter.state().places[at].number);
    let only = letter.only_here(&[]);
    assert!(!only.has(j, &Who::Known(ann)) && !only.has(ann, &Who::Known(j)));
}

/// All of "Okafor" in `letter` is `whom`, says the user in its card: what
/// Undo and Redo go through.
fn same_as(
    letters: &Letters,
    letter: &mut OpenDocument,
    whom: Number,
    apart: &[(Number, Number)],
) -> Editor {
    let mut editor = Editor::of(letter);
    letter.asks();
    let mentions = letter.mentions();
    let okafor = mentions
        .iter()
        .find(|one| one.words.as_deref() == Some("Okafor"));
    let all = Choice {
        at: okafor.expect("a place").at,
        reach: Reach::All,
    };
    let done = letter.same_as(Some(&letters.vault), &[all], Whom::Name(whom), apart);
    let done = done.expect("whom the user chose");
    editor.act(letter, &done.edits, done.step);
    editor
}

/// Whose each place of `letter` is, also where Replace waits.
fn whose(letter: &mut OpenDocument) -> Vec<Who> {
    letter.asks();
    letter.mentions().into_iter().map(|one| one.who).collect()
}

/// "Okafor" may be Daniel or Samuel: "Same as…" says it of this letter, before
/// Replace and after, and the other one stays whose it was, whether the user
/// said "None of them" there or nothing.
#[test]
fn same_as_of_a_name_that_two_have_is_for_this_letter() {
    for (none_of_them, replaced) in [(false, false), (false, true), (true, false), (true, true)] {
        let case = format!("none of them: {none_of_them}, replaced: {replaced}");
        let letters = Letters::new();
        let brothers = ["Daniel Okafor", "Samuel Okafor"];
        let both = letters.replaced("Daniel Okafor met Samuel Okafor.", &brothers);
        let [daniel, samuel] = [0, 1].map(|at| both.state().places[at].number);
        let first = letters.replaced("Okafor cut the hedge on Monday.", &["Okafor"]);
        let own = first.state().places[0].number;
        assert!(own != daniel && own != samuel, "{case}");
        if none_of_them {
            let kept = letters.vault.update_project(&letters.project, |project| {
                project.dismiss(own, daniel);
                project.dismiss(own, samuel);
            });
            kept.expect("kept apart");
        }
        let text = "Okafor put the bins out. The bill went to Okafor.";
        let mut second = match replaced {
            true => letters.replaced(text, &["Okafor"]),
            false => letters.letter(text, &["Okafor"]),
        };
        let (before, shown) = (whose(&mut second), second.text().to_owned());
        // What the menu says.
        let kept = letters.vault.project(&letters.project).unwrap().dismissed;
        // After "None of them" a new letter has somebody new, with no number
        // before Replace.
        assert_eq!(matches!(before[0], Who::New(_)), none_of_them && !replaced);
        if let Who::Known(name) = before[0] {
            let only = second.only_here(&kept);
            assert!(only.has(name, &Who::Known(samuel)), "{case}");
        }
        let mut editor = same_as(&letters, &mut second, samuel, &[]);
        let his = [Who::Known(samuel), Who::Known(samuel)];
        assert_eq!(whose(&mut second), his, "{case}");
        assert_eq!(second.text().matches("PERSON").count(), 2, "{case}");
        let there = || {
            let mut first = OpenDocument::open(&letters.vault, first.id().unwrap()).unwrap();
            whose(&mut first)
        };
        assert_eq!(there(), [Who::Known(own)], "{case}");
        assert!(editor.travel(&mut second, true), "{case}");
        assert_eq!(
            (whose(&mut second), second.text()),
            (before, &*shown),
            "{case}"
        );
        assert!(editor.travel(&mut second, false), "{case}");
        assert_eq!(whose(&mut second), his, "{case}");
        assert_eq!(there(), [Who::Known(own)], "{case}");
    }
}

/// Where only Daniel is an Okafor, "Same as…" makes the two one: in the other
/// letter and in this one, whose places wait or are replaced. But not where the
/// user said that they are two.
#[test]
fn same_as_of_a_name_that_one_has_is_for_every_letter() {
    for (not_the_same, replaced) in [(false, false), (false, true), (true, false), (true, true)] {
        let case = format!("not the same: {not_the_same}, replaced: {replaced}");
        let letters = Letters::new();
        let first = letters.replaced("Okafor cut the hedge on Monday.", &["Okafor"]);
        let own = first.state().places[0].number;
        let full = letters.replaced("Daniel Okafor paid.", &["Daniel Okafor"]);
        let daniel = full.state().places[0].number;
        assert_ne!(own, daniel, "{case}");
        // Said a moment ago: the Project doesn't have it yet.
        let apart = [(own, daniel)];
        let apart = if not_the_same { &apart[..] } else { &[] };
        let text = "Okafor put the bins out. The bill went to Okafor.";
        let mut second = match replaced {
            true => letters.replaced(text, &["Okafor"]),
            false => letters.letter(text, &["Okafor"]),
        };
        assert_eq!(
            whose(&mut second),
            [Who::Known(own), Who::Known(own)],
            "{case}"
        );
        // What the menu says.
        let only = second.only_here(apart).has(own, &Who::Known(daniel));
        assert_eq!(only, not_the_same, "{case}");
        same_as(&letters, &mut second, daniel, apart);
        let his = [Who::Known(daniel), Who::Known(daniel)];
        assert_eq!(whose(&mut second), his, "{case}");
        let mut first = OpenDocument::open(&letters.vault, first.id().unwrap()).unwrap();
        let there = if not_the_same { own } else { daniel };
        assert_eq!(whose(&mut first), [Who::Known(there)], "{case}");
    }
}

/// Samuel Okafor is new, and the letter calls him Mr Okafor, too: a surname
/// that Dana has as well, but she is a Mrs. He is himself all the same, so
/// Nadia is him in every letter, wherever in this one the user points at him.
#[test]
fn same_as_somebody_new_with_a_full_name_is_for_every_letter() {
    for his in [1, 2] {
        let letters = Letters::new();
        letters.replaced("Mrs Dana Okafor paid.", &["Dana Okafor"]);
        let first = letters.replaced("Nadia called.", &["Nadia"]);
        let nadia = first.state().places[0].number;
        let found = ["Nadia", "Samuel Okafor", "Okafor"];
        let mut second = letters.letter("Nadia met Samuel Okafor. Mr Okafor left.", &found);
        let who = whose(&mut second);
        assert!(
            matches!(&who[1], Who::New(_)) && who[1] == who[2],
            "{who:?}"
        );
        assert!(!second.only_here(&[]).has(nadia, &who[his]), "{his}");
        let [all, him] = [0, his].map(|one| second.mentions()[one].at);
        let all = Choice {
            at: all,
            reach: Reach::All,
        };
        let done = second.same_as(Some(&letters.vault), &[all], Whom::At(him), &[]);
        let samuel = Who::Known(done.expect("whom the user chose").answer);
        assert_eq!(whose(&mut second)[0], samuel, "{his}");
        let mut first = OpenDocument::open(&letters.vault, first.id().unwrap()).unwrap();
        assert_eq!(whose(&mut first), [samuel], "{his}");
    }
}

/// "Mr Okafor" is a lone surname of two, too: he is Sam in this letter alone.
#[test]
fn same_as_of_a_surname_with_a_title_is_for_this_letter() {
    let letters = Letters::new();
    let brothers = ["Daniel Okafor", "Samuel Okafor"];
    letters.replaced("Daniel Okafor met Samuel Okafor.", &brothers);
    let sam = letters.replaced("Sam called.", &["Sam"]).state().places[0].number;
    let add = |p: &mut mdoc_pii::rules::Project<'_>| p.add_name(Category::Person, "Mr Okafor");
    let owner = Owner::Project(letters.project.clone());
    let (own, _) = letters
        .vault
        .act_on_names(&owner, None, add)
        .expect("a name");
    let text = "Mr Okafor cut the hedge.";
    let first = letters.replaced(text, &["Mr Okafor"]);
    let second = letters.replaced(text, &["Mr Okafor"]);
    let of = |open: &OpenDocument| open.state().places[0].number;
    assert_eq!([of(&first), of(&second)], [own, own]);
    assert!(second.only_here(&[]).has(own, &Who::Known(sam)));
}

/// But "Mr Okafor" is no full name: where only Daniel is an Okafor, he is
/// Daniel in every letter, whether a scan found the title or the user typed it
/// in Add name. Not where the user said that they are two, nor if he is Mr
/// Samuel Okafor.
#[test]
fn a_title_makes_no_full_name() {
    let titled = ["Mr Okafor", "Mr Samuel Okafor"];
    for (words, found, added, apart, everywhere) in [
        (titled[0], titled[0], false, false, true),
        (titled[0], "Okafor", true, false, true),
        (titled[0], titled[0], false, true, false),
        (titled[0], "Okafor", true, true, false),
        (titled[1], titled[1], false, false, false),
    ] {
        let case = format!("{found} of {words}, added: {added}, apart: {apart}");
        let letters = Letters::new();
        if added {
            let owner = Owner::Project(letters.project.clone());
            let add = |p: &mut mdoc_pii::rules::Project<'_>| p.add_name(Category::Person, words);
            letters
                .vault
                .act_on_names(&owner, None, add)
                .expect("a name");
        }
        let text = format!("{words} cut the hedge.");
        let first = letters.replaced(&text, &[found]);
        let full = letters.replaced("Daniel Okafor paid.", &["Daniel Okafor"]);
        let mut second = letters.replaced(&text, &[found]);
        let [own, daniel, his] = [&first, &full, &second].map(|open| open.state().places[0].number);
        assert!(own == his && own != daniel, "{case}");
        let apart = if apart { &[(own, daniel)][..] } else { &[] };
        second.asks();
        let all = Choice {
            at: second.mentions()[0].at,
            reach: Reach::All,
        };
        let only = second.only_here(apart).has(own, &Who::Known(daniel));
        assert_eq!(only, !everywhere, "{case}");
        let done = second.same_as(Some(&letters.vault), &[all], Whom::Name(daniel), apart);
        done.expect("whom the user chose");
        assert_eq!(whose(&mut second), [Who::Known(daniel)], "{case}");
        let mut first = OpenDocument::open(&letters.vault, first.id().unwrap()).unwrap();
        let there = if everywhere { daniel } else { own };
        assert_eq!(whose(&mut first), [Who::Known(there)], "{case}");
    }
    // A firm's "Dr" is a word of its name.
    let firm = may_be::fullness("Dr Oakes", Category::Organization);
    assert_eq!(firm, (2, 2));
}

/// Nor is "Mr D. Okafor" one: a question about "Okafor" names only Daniel, whom
/// both may be.
#[test]
fn a_title_and_an_initial_make_no_full_name() {
    for short in ["D. Okafor", "Mr D. Okafor"] {
        let letters = Letters::new();
        letters.replaced("Okafor called.", &["Okafor"]);
        letters.replaced(&format!("{short} signed."), &[short]);
        letters.replaced("Daniel Okafor paid.", &["Daniel Okafor"]);
        let asked = letters.asked(&[]);
        let okafor = asked.iter().find(|(name, _)| name == "Okafor");
        let daniel = vec!["Daniel Okafor".to_owned()];
        assert_eq!(okafor.map(|(_, fits)| fits), Some(&daniel), "{short}");
    }
}

/// The same for "Same person", the answer to the question of a letter: the
/// other letter with that open "Okafor" keeps its question.
#[test]
fn the_same_person_is_for_this_letter_where_two_fit() {
    for replaced in [false, true] {
        let letters = Letters::new();
        letters.replaced("Daniel Okafor rents it.", &["Daniel Okafor"]);
        letters.replaced("Samuel Okafor pays.", &["Samuel Okafor"]);
        let first = letters.replaced("Okafor cut the hedge.", &["Okafor"]);
        let text = "Okafor put the bins out. The bill went to Okafor.";
        let mut second = match replaced {
            true => letters.replaced(text, &["Okafor"]),
            false => letters.letter(text, &["Okafor"]),
        };
        let open = Who::Known(first.state().places[0].number);
        let (before, shown) = (whose(&mut second), second.text().to_owned());
        assert_eq!(before, [open.clone(), open.clone()]);
        let mut editor = Editor::of(&second);
        let samuel = Who::Known(2);
        let done = say_same(&letters, &mut second, &open, &samuel);
        editor.act(&mut second, &done.edits, done.step);
        assert_eq!(whose(&mut second), [samuel.clone(), samuel.clone()]);
        assert_eq!(asked_in(&mut second, &[]), []);
        let mut there = OpenDocument::open(&letters.vault, first.id().unwrap()).unwrap();
        assert_eq!(whose(&mut there), [open]);
        assert_eq!(asked_in(&mut there, &[]).len(), 1);
        assert!(editor.travel(&mut second, true));
        assert_eq!((whose(&mut second), second.text()), (before, &*shown));
        assert!(editor.travel(&mut second, false));
        assert_eq!(whose(&mut second), [samuel.clone(), samuel]);
    }
}

/// Letter 2's "Mr Whitlock" is a person of his own: whoever the "Whitlock" of
/// this letter is, he stays himself there.
#[test]
fn an_answer_leaves_one_kept_apart_alone() {
    let agnes = Who::Known(1);
    for text in ["Whitlock called.", "Mrs Whitlock called."] {
        for replaced in [false, true] {
            for answers in [false, true] {
                let letters = Letters::new();
                letters.replaced("Mrs Agnes Whitlock came.", &["Agnes Whitlock"]);
                let he = letters.replaced("Mr Whitlock rang.", &["Whitlock"]);
                let mut open = match replaced {
                    true => letters.replaced(text, &["Whitlock"]),
                    false => letters.letter(text, &["Whitlock"]),
                };
                let who = whose(&mut open).remove(0);
                if answers {
                    same(&letters, &mut open, &who, &agnes);
                } else {
                    let all = Choice {
                        at: open.mentions()[0].at,
                        reach: Reach::All,
                    };
                    let done = open.same_as(Some(&letters.vault), &[all], Whom::Name(1), &[]);
                    done.expect("whom the user chose");
                }
                assert_eq!(whose(&mut open), std::slice::from_ref(&agnes));
                let mut there = OpenDocument::open(&letters.vault, he.id().unwrap()).unwrap();
                assert_eq!(whose(&mut there), [Who::Known(2)]);
                assert_eq!(there.text(), "Mr PERSON_2 rang.");
            }
        }
    }
}

/// Samuel Okafor of this letter is the open "Okafor", says the user: the other
/// letter's Okafor is not Samuel for that.
#[test]
fn who_is_given_to_an_open_name_is_so_in_this_letter() {
    let letters = Letters::new();
    letters.replaced("Daniel Okafor rents it.", &["Daniel Okafor"]);
    letters.replaced("Samuel Okafor pays.", &["Samuel Okafor"]);
    let first = letters.replaced("Okafor cut the hedge.", &["Okafor"]);
    let mut own = letters.replaced("Samuel Okafor wrote.", &["Samuel Okafor"]);
    let open = first.state().places[0].number;
    let Who::Known(samuel) = whose(&mut own)[0] else {
        panic!("he has a number");
    };
    assert!(own.only_here(&[]).has(samuel, &Who::Known(open)));
    let all = Choice {
        at: own.mentions()[0].at,
        reach: Reach::All,
    };
    let done = own.same_as(Some(&letters.vault), &[all], Whom::Name(open), &[]);
    done.expect("whom the user chose");
    assert_eq!(whose(&mut own), [Who::Known(open)]);
    let mut there = OpenDocument::open(&letters.vault, first.id().unwrap()).unwrap();
    assert_eq!(whose(&mut there), [Who::Known(open)]);
    assert!((own.names().iter()).all(|(_, name)| name.into.is_none()));
}

/// "Okafor" is a lone surname before it has a number, too: the menu says that
/// Danno is he in this letter alone, and so it is.
#[test]
fn who_is_given_to_a_new_name_that_fits_two_is_so_in_this_letter() {
    let letters = Letters::new();
    letters.replaced("Daniel Okafor rents it.", &["Daniel Okafor"]);
    letters.replaced("Samuel Okafor pays.", &["Samuel Okafor"]);
    let first = letters.replaced("Danno cut the hedge.", &["Danno"]);
    let danno = first.state().places[0].number;
    let mut second = letters.letter("Danno rang. Okafor wrote.", &["Danno", "Okafor"]);
    let mentions = second.mentions();
    let [one, okafor] = &mentions[..] else {
        panic!("two names");
    };
    assert!(matches!(okafor.who, Who::New(_)));
    assert!(second.only_here(&[]).has(danno, &okafor.who));
    let all = Choice {
        at: one.at,
        reach: Reach::All,
    };
    let done = second.same_as(Some(&letters.vault), &[all], Whom::At(okafor.at), &[]);
    done.expect("whom the user chose");
    let mut there = OpenDocument::open(&letters.vault, first.id().unwrap()).unwrap();
    assert_eq!(whose(&mut there), [Who::Known(danno)]);
    assert!((second.names().iter()).all(|(_, name)| name.into.is_none()));
}

/// Who was joined into Samuel and stands first here takes nothing with them
/// that was given to him.
#[test]
fn what_is_given_to_samuel_stays_his_when_another_is_separated() {
    let letters = Letters::new();
    let vault = &letters.vault;
    letters.replaced("Daniel Okafor rents it.", &["Daniel Okafor"]);
    letters.replaced("Samuel Okafor pays.", &["Samuel Okafor"]);
    let first = letters.replaced("Okafor cut the hedge.", &["Okafor"]);
    let open = Who::Known(first.state().places[0].number);
    let mut second = letters.replaced("Alex rang. Okafor wrote.", &["Alex", "Okafor"]);
    let alex = second.state().places[0].number;
    let owner = Owner::Project(letters.project.clone());
    let join = |p: &mut mdoc_pii::rules::Project<'_>| p.combine(alex, 2);
    vault.act_on_names(&owner, None, join).expect("one person");
    second.follow(vault).unwrap();
    same(&letters, &mut second, &open, &Who::Known(2));
    second.separate(vault, alex).unwrap();
    assert_eq!(whose(&mut second), [Who::Known(alex), Who::Known(2)]);
}

/// "Mark, only this place" keeps the same words elsewhere and a part of them,
/// where they are the same person's, and nobody else.
#[test]
fn a_mark_for_one_place_keeps_no_other_name() {
    let letters = Letters::new();
    let text = "Maya called. I met Maya Hart. I met Daniel Hart. Then Maya left.";
    let mut open = letters.letter(text, &[]);
    open.point_at(None, std::slice::from_ref(&(0..4)), Category::Person, true)
        .unwrap();
    let asked: Vec<_> = open.asks().iter().map(|one| one.words.clone()).collect();
    assert_eq!(asked, ["Maya", "Maya Hart", "Daniel Hart"]);

    for (text, mark, still) in [
        (
            "Ann Lee met Ann Lee. Lee left.",
            "Ann Lee",
            &["Ann Lee"][..],
        ),
        (
            "Mr Daniel Hart sat. Mrs Hart left.",
            "Daniel Hart",
            &["Daniel Hart", "Hart"],
        ),
    ] {
        let mut open = letters.letter(text, &[]);
        let at = text.find(mark).unwrap();
        open.point_at(
            None,
            std::slice::from_ref(&(at..at + mark.len())),
            Category::Person,
            true,
        )
        .unwrap();
        let asked: Vec<_> = open.asks().iter().map(|one| one.words.clone()).collect();
        assert_eq!(asked, still, "{text}");
    }
}
