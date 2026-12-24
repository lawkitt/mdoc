//! A name its Project knows, written with formatting, a line break or
//! another space inside, or as a footnote label (#2024, #1912): proposed,
//! replaced, taken back and opened again.
use super::*;
use crate::leaving::{self, ClipboardRefused, InTextCause};

const TEXTS: [(&str, &str); 11] = [
    // First, while the table has no other spelling of it.
    ("Dee met _Ann&nbsp;Lee_ today.", "Dee met _PERSON_1_ today."),
    ("Dee met **Ann Lee** today.", "Dee met **PERSON_1** today."),
    ("Dee met **Ann** Lee today.", "Dee met PERSON_1 today."),
    ("Dee met *Ann* **Lee** today.", "Dee met PERSON_1 today."),
    ("Dee met Ann\nLee today.", "Dee met PERSON_1 today."),
    ("> Dee met Ann\n> Lee today.", "> Dee met PERSON_1 today."),
    ("Dee met Ann\u{a0}Lee today.", "Dee met PERSON_1 today."),
    ("Dee met Ann&nbsp;Lee today.", "Dee met PERSON_1 today."),
    ("Dee met Ann<br>Lee today.", "Dee met PERSON_1 today."),
    (
        "Dee met Ann [Lee](https://x.invalid) today.",
        "Dee met PERSON_1 today.",
    ),
    (
        "Signed.[^Ann_Lee]\n\n[^Ann_Lee]: Today.",
        "Signed.[^PERSON_1]\n\n[^PERSON_1]: Today.",
    ),
];

#[test]
fn a_known_name_is_replaced_and_taken_back_as_it_was_written() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    saved(
        &vault,
        Some(&project),
        "Ann Lee wrote.",
        &["Ann Lee"],
        "First",
    );
    for (text, hidden) in TEXTS {
        let letter = session(text, "Letter");
        letter.join_project(vault.clone(), project.clone()).unwrap();
        letter.add_candidates(Vec::new()).unwrap();
        // Joined, or opened from the Vault: the name waits to be decided.
        let id = letter.save_into_vault(vault.clone()).unwrap().id;
        assert!(vault.text_for_ai(id.clone()).is_err(), "{text:?}");
        let (letter, opened) = reopened(&vault, &id);
        assert!(
            (opened.mentions.iter()).any(|m| m.state == MentionState::Proposed),
            "{text:?}"
        );
        let replaced = letter.replace_all().unwrap();
        assert_eq!(replaced.text, hidden, "{text:?}");
        letter.save_into_vault(vault.clone()).unwrap();
        let left = vault.text_for_ai(id.clone()).unwrap();
        assert!(left.ends_with(hidden), "{text:?}: {left}");
        assert_eq!(letter.undo().unwrap().text, text);
        assert_eq!(letter.redo().unwrap().text, hidden, "{text:?}");
        letter.save_into_vault(vault.clone()).unwrap();
        let (_, again) = reopened(&vault, &id);
        assert_eq!(again.text, hidden, "{text:?}");
        assert!(
            (again.mentions.iter()).all(|m| m.state == MentionState::Replaced),
            "{text:?}"
        );
        // A reply reads the name in clean words, never its marks.
        let reply = letter.table_reads("PERSON_1 agreed.".into()).unwrap().text;
        assert!(
            ["Ann Lee agreed.", "Ann_Lee agreed."].contains(&reply.as_str()),
            "{text:?}: {reply}"
        );
    }
}

/// Every name is proposed at once, one inside a wording nothing can replace
/// too ("LEE" of "*Dee of ANN* LEE"): opened in another window later, the
/// letter gives no name more, so this one still saves.
#[test]
fn a_letter_opened_again_changes_nothing() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let door = (vault.store())
        .names(&mdoc_vault::Owner::Project(project.clone()))
        .unwrap();
    mdoc_pii::names::Names::new_name(door.as_ref(), Category::Person.into(), &["Ann Lee"], None)
        .unwrap();
    let text = "Ann Lee paid.\n\n**Dee of Ann**  Lee\n\nSee *Dee of ANN* LEE\\. And";
    let letter = session(text, "Letter");
    letter.join_project(vault.clone(), project).unwrap();
    letter.add_candidates(Vec::new()).unwrap();
    let id = letter.save_into_vault(vault.clone()).unwrap().id;
    let (letter, _) = reopened(&vault, &id);
    letter.replace_all().unwrap();
    letter.save_into_vault(vault.clone()).unwrap();
    let (_, other) = reopened(&vault, &id);
    assert!(
        (other.mentions.iter()).all(|m| m.state == MentionState::Replaced),
        "{:?}",
        other.mentions
    );
    letter.undo().unwrap();
    letter.save_into_vault(vault).unwrap();
}

/// A name no alias can replace until its neighbour is one is proposed once
/// it is, as the letter's next open would: opened in a second window then,
/// it has nothing new to save, so Undo in the first still saves.
#[test]
fn a_replace_proposes_what_it_let_an_alias_stand_for() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let door = (vault.store())
        .names(&mdoc_vault::Owner::Project(project.clone()))
        .unwrap();
    for (category, words) in [
        (Category::Person, "Ann Lee"),
        (Category::Person, "Bob Penrow"),
        (Category::Organization, "Elm Row LLP"),
    ] {
        mdoc_pii::names::Names::new_name(door.as_ref(), category.into(), &[words], None).unwrap();
    }
    for text in [
        "Bob [Penrow][^1]*Ann* Lee paid.\n\n[^1]: note",
        "Elm [Row LLP][^1]**Ann** Lee paid.\n\n[^1]: note",
    ] {
        for one_by_one in [false, true] {
            let letter = session(text, "Letter");
            (letter.join_project(vault.clone(), project.clone())).unwrap();
            letter.add_candidates(Vec::new()).unwrap();
            let id = letter.save_into_vault(vault.clone()).unwrap().id;
            let replaced = match one_by_one {
                true => {
                    let ann = letter.snapshot().unwrap().mentions[0].range;
                    letter.replace(ann, Scope::This).unwrap()
                }
                false => letter.replace_all().unwrap(),
            };
            assert_eq!(replaced.proposed, 1, "{text:?}");
            letter.save_into_vault(vault.clone()).unwrap();
            let (_, second) = reopened(&vault, &id);
            assert_eq!(second.proposed, 1, "{text:?}");
            assert_eq!(letter.undo().unwrap().text, text);
            letter.save_into_vault(vault.clone()).unwrap();
            // Replaced in turn, both names are hidden.
            letter.replace_all().unwrap();
            let hidden = letter.replace_all().unwrap();
            assert_eq!(hidden.proposed, 0, "{}", hidden.text);
            letter.save_into_vault(vault.clone()).unwrap();
            assert!(vault.text_for_ai(id).is_ok(), "{}", hidden.text);
        }
    }
}

/// Replacing a name takes the formatting that ended the word before it. That
/// word still ends there: its name stays proposed and the letter waits.
#[test]
fn a_name_right_before_an_alias_stays_proposed() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let door = (vault.store())
        .names(&mdoc_vault::Owner::Project(project.clone()))
        .unwrap();
    for (category, words) in [
        (Category::Person, "Ann Lee"),
        (Category::Person, "Bob Penrow"),
        (Category::Organization, "Elm Row LLP"),
        (Category::Email, "bob@elm.invalid"),
        (Category::Url, "https://elm.invalid/doc"),
        (Category::Phone, "(4999) 555-015"),
    ] {
        mdoc_pii::names::Names::new_name(door.as_ref(), category.into(), &[words], None).unwrap();
    }
    for (left, taken) in [
        ("Elm Row LLP", "*Ann* Lee"),
        ("Elm Row LLP", "[Ann](https://x.invalid) Lee"),
        ("Elm Row LLP", "(4999) 555-015"),
        ("Bob Penrow", "**Ann** Lee"),
        ("bob@elm.invalid", "*Ann* Lee"),
        ("https://elm.invalid/doc", "<b>Ann</b> Lee"),
    ] {
        let text = format!("So {left}{taken} paid.");
        for not_a_name in [false, true] {
            let letter = session(&text, "Letter");
            (letter.join_project(vault.clone(), project.clone())).unwrap();
            letter.add_candidates(Vec::new()).unwrap();
            let replaced = letter.replace(at(&text, taken, 0), Scope::This).unwrap();
            let still = |snapshot: &ReviewSnapshot| -> Vec<String> {
                (snapshot.mentions.iter())
                    .filter(|m| m.state == MentionState::Proposed)
                    .map(|m| m.original.clone())
                    .collect()
            };
            assert_eq!(still(&replaced), [left], "{}", replaced.text);
            let id = letter.save_into_vault(vault.clone()).unwrap().id;
            assert!(vault.text_for_ai(id.clone()).is_err(), "{}", replaced.text);
            assert_eq!(still(&reopened(&vault, &id).1), [left], "{text:?}");
            if not_a_name {
                // Said to be no name, it may leave as written.
                let mention = (letter.snapshot().unwrap().mentions.iter())
                    .find(|m| m.state == MentionState::Proposed)
                    .unwrap()
                    .id;
                let scope = Scope::This;
                (letter.review(ReviewAction::NotAName { mention, scope })).unwrap();
            } else {
                // Its own alias would run on, so it waits for a space.
                let refused = letter.replace_all().unwrap();
                assert_eq!(refused.text, replaced.text);
                let why = refused.refused.unwrap();
                assert!(why.ends_with("Put a space after it."), "{why}");
                let end = (3 + left.len()) as u64;
                let gap = TextRange { start: end, end };
                letter.type_text(gap, " ".into()).unwrap();
                letter.add_candidates(Vec::new()).unwrap();
                assert_eq!(letter.replace_all().unwrap().proposed, 0, "{text:?}");
            }
            letter.save_into_vault(vault.clone()).unwrap();
            let sent = vault.text_for_ai(id).unwrap();
            assert_eq!(sent.contains(left), not_a_name, "{sent}");
        }
    }
}

/// A Replace all with nothing to replace looks for nothing: a letter that
/// waits for its scan shows no names another has taught its Project since.
#[test]
fn an_empty_replace_all_proposes_nothing() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let letter = session("Dee met Ann Lee.", "Letter");
    letter.join_project(vault.clone(), project.clone()).unwrap();
    let first = "Ann Lee wrote.";
    saved(&vault, Some(&project), first, &["Ann Lee"], "First");
    let after = letter.replace_all().unwrap();
    assert_eq!(after.text, "Dee met Ann Lee.");
    assert_eq!(after.proposed, 0, "{:?}", after.mentions);
}

/// What a Replace proposes then is never a place the user kept or said is
/// not a name, and one Undo takes back one Replace all, no more.
#[test]
fn a_replace_proposes_nothing_the_user_decided() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    for (kept, not) in [
        ("ANN LEE", "ELM ROW LLP"),
        ("**Ann** Lee", "*Elm* Row LLP"),
        ("Elm Row LLP", "Ann Lee"),
    ] {
        let project = vault.create_project(kept.into()).unwrap().id;
        let door = (vault.store())
            .names(&mdoc_vault::Owner::Project(project.clone()))
            .unwrap();
        for (category, words) in [
            (Category::Person, "Ann Lee"),
            (Category::Organization, "Elm Row LLP"),
        ] {
            mdoc_pii::names::Names::new_name(door.as_ref(), category.into(), &[words], None)
                .unwrap();
        }
        let text =
            format!("Elm [Row LLP][^1]**Ann** Lee paid. So {kept} sat, {not} ran.\n\n[^1]: note");
        let letter = session(&text, "Letter");
        (letter.join_project(vault.clone(), project.clone())).unwrap();
        letter.add_candidates(Vec::new()).unwrap();
        let place = |words: &str| {
            let sentence = text.find("So ").unwrap();
            let start = (sentence + text[sentence..].find(words).unwrap()) as u64;
            let end = start + words.len() as u64;
            TextRange { start, end }
        };
        letter.keep(place(kept), Scope::This).unwrap();
        let marked = letter.snapshot().unwrap().mentions;
        let mention = (marked.iter()).find(|m| m.range == place(not)).unwrap().id;
        let scope = Scope::This;
        (letter.review(ReviewAction::NotAName { mention, scope })).unwrap();
        // What is marked in the sentence with both, as the user left it.
        let decided = |snapshot: &ReviewSnapshot| -> Vec<(MentionState, String)> {
            let sentence = snapshot.text.find("So ").unwrap() as u64;
            (snapshot.mentions.iter())
                .filter(|m| m.range.start >= sentence)
                .map(|m| (m.state, m.original.clone()))
                .collect()
        };
        let left = [(MentionState::Kept, kept.to_owned())];
        let replaced = letter.replace_all().unwrap();
        assert_eq!(replaced.proposed, 1, "{}", replaced.text);
        assert_eq!(decided(&replaced), left, "{}", replaced.text);
        for _ in 0..2 {
            let back = letter.undo().unwrap();
            assert_eq!(back.text, text);
            assert_eq!(decided(&back), left, "{text:?}");
            let replaced = letter.replace_all().unwrap();
            assert_eq!(decided(&replaced), left, "{}", replaced.text);
        }
        assert_eq!(letter.undo().unwrap().text, text);
        // The step before is the Not a name.
        let named = letter.undo().unwrap();
        assert_eq!(named.text, text);
        let not = (MentionState::Proposed, not.to_owned());
        assert!(decided(&named).contains(&not), "{:?}", decided(&named));
    }
}

/// A lone surname split by bold, which nothing proposes: the refusal names
/// it, and marked by hand it is replaced.
#[test]
fn a_surname_in_part_bold_is_marked_by_hand() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let first = "Ann Lee wrote.";
    saved(&vault, Some(&project), first, &["Ann Lee"], "First");
    let text = "Dee met L**ee** today.";
    let letter = session(text, "Letter");
    letter.join_project(vault.clone(), project).unwrap();
    letter.add_candidates(Vec::new()).unwrap();
    let id = letter.save_into_vault(vault.clone()).unwrap().id;
    assert_eq!(
        letter.written_out_remedy(vault.clone()),
        Some(WrittenOutRemedy::EditText {
            wording: "Lee".into(),
            cause: InTextCause::Other
        })
    );
    let mark = ReviewAction::Mark {
        range: at(text, "L**ee**", 0),
        category: Some(Category::Person),
    };
    letter.review(mark).unwrap();
    letter.replace_all().unwrap();
    letter.save_into_vault(vault.clone()).unwrap();
    let left = vault.text_for_ai(id).unwrap();
    assert!(!left.contains("ee**"), "{left}");
}

/// The clipboard's names are replaced with their formatting whole, or, where
/// a link or bold holds other words too, not at all (review of #2076).
#[test]
fn the_clipboard_never_cuts_a_link_or_bold_in_two() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let first = "Ann Lee wrote.";
    saved(&vault, Some(&project), first, &["Ann Lee"], "First");
    let table = (vault.store())
        .names(&mdoc_vault::Owner::Project(project))
        .unwrap()
        .table();
    let replace = |text: &str| leaving::replace_clipboard_over(&table, text);
    let (text, count) = replace("Dee met [Ann](https://x.invalid) Lee.").unwrap();
    assert_eq!((text.as_str(), count), ("Dee met PERSON_1.", 1));
    for text in [
        "[Dee and Ann](https://x.invalid) Lee.",
        "**Dee and Ann** Lee.",
    ] {
        assert!(
            matches!(replace(text), Err(ClipboardRefused::Left(_))),
            "{text}"
        );
    }
}

/// A letter that spells one name two ways goes where another letter spelled
/// it so too: one name there, and the letter opens, takes text and saves.
#[test]
fn a_letter_with_two_spellings_of_a_name_moves_and_saves() {
    use Category::{Address, Organization, Person};
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let spellings = [
        (Organization, "Elm Row LLP", "Elm\nRow LLP", "Elm Row\nLLP"),
        (
            Organization,
            "Elm Row LLP",
            "Elm&nbsp;Row LLP",
            "Elm\u{a0}Row LLP",
        ),
        (
            Organization,
            "Elm Row LLP",
            "Elm *Row* LLP",
            "Elm **Row** LLP",
        ),
        (
            Address,
            "12 Elm Row, Leeds",
            "12 Elm\nRow, Leeds",
            "12\nElm Row, Leeds",
        ),
        (Person, "Ann Lee", "Ann\nLee", "**Ann** Lee"),
        (Person, "Ann Lee", "ANN LEE", "Ann\nLee"),
        (Person, "Ann Lee", "[^Ann_Lee]", "Ann\nLee"),
    ];
    for (category, name, here, there) in spellings {
        for from in [None, Some("Sale")] {
            let case = format!("{here:?} beside {there:?}, from {from:?}");
            let letter = |spelling: &str, project: Option<&str>| {
                let letter = session(&format!("{name} paid. We told {spelling} so."), "Letter");
                if let Some(project) = project {
                    letter.join_project(vault.clone(), project.into()).unwrap();
                }
                let range = at(&letter.snapshot().unwrap().text, name, 0);
                let found = Candidate {
                    range,
                    category,
                    score: 0.9,
                };
                letter.add_candidates(vec![found]).unwrap();
                letter.replace_all().unwrap();
                letter.save_into_vault(vault.clone()).unwrap().id
            };
            let from = from.map(|name| vault.create_project(name.into()).unwrap().id);
            let lease = vault.create_project("Lease".into()).unwrap().id;
            letter(there, Some(&lease));
            let id = letter(here, from.as_deref());
            let moved =
                |allowed| (vault.move_document(id.clone(), Some(lease.clone()), allowed)).unwrap();
            if let crate::vault::MoveAnswer::Asks { names } = moved(Vec::new()) {
                moved(names.into_iter().map(|name| name.id).collect());
            }
            let (letter, opened) = reopened(&vault, &id);
            letter.save_into_vault(vault.clone()).unwrap();
            assert!(vault.text_for_ai(id.clone()).is_ok(), "{case}");
            let end = opened.text.len() as u64;
            let end = TextRange { start: end, end };
            letter.type_text(end, " More.".into()).unwrap();
            letter
                .save_into_vault(vault.clone())
                .unwrap_or_else(|refused| panic!("{case}: {refused:?}"));
            let (_, again) = reopened(&vault, &id);
            assert!(again.text.ends_with(" More."), "{case}");
            let names = table(&vault, mdoc_vault::Owner::Project(lease));
            assert_eq!(names.len(), 1, "{case}: {names:?}");
            assert_eq!(again.text.matches(&names[0].0).count(), 2, "{case}");
        }
    }
}

/// Only a person has forms: a company's shorter wording that another company
/// holds where the letter goes is no form kept apart, which a save would
/// refuse to read back.
#[test]
fn a_company_s_two_wordings_move_and_save() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = |name: &str, wordings: &[&str]| {
        let id = vault.create_project(name.into()).unwrap().id;
        let door = (vault.store())
            .names(&mdoc_vault::Owner::Project(id.clone()))
            .unwrap();
        let company = Category::Organization.into();
        mdoc_pii::names::Names::new_name(door.as_ref(), company, wordings, None).unwrap();
        id
    };
    let sale = project("Sale", &["Elm Row LLP", "Elm Row"]);
    let lease = project("Lease", &["Elm Row", "Elm Row Trust"]);
    let letter = session("Elm Row LLP paid. We told Elm Row so.", "Letter");
    letter.join_project(vault.clone(), sale).unwrap();
    letter.add_candidates(Vec::new()).unwrap();
    letter.replace_all().unwrap();
    let id = letter.save_into_vault(vault.clone()).unwrap().id;
    let moved = |allowed| (vault.move_document(id.clone(), Some(lease.clone()), allowed)).unwrap();
    if let crate::vault::MoveAnswer::Asks { names } = moved(Vec::new()) {
        moved(names.into_iter().map(|name| name.id).collect());
    }
    let (letter, opened) = reopened(&vault, &id);
    let end = opened.text.len() as u64;
    let end = TextRange { start: end, end };
    letter.type_text(end, " More.".into()).unwrap();
    letter.save_into_vault(vault).unwrap();
}

/// An alias right before a digit reads as another: "ORG_1" and "1" are
/// "ORG_11". So Replace leaves the name and says what to do, nothing of it
/// leaves, and a space after it is all it takes.
#[test]
fn a_name_right_before_a_digit_is_left_and_named() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let door = (vault.store())
        .names(&mdoc_vault::Owner::Project(project.clone()))
        .unwrap();
    for n in 1..=12 {
        let words = match n {
            1 => "Elm Row L.L.P.".to_owned(),
            2 => "Oak Row LLP".to_owned(),
            n => format!("Firm{n} Sons{n}"),
        };
        let category = Category::Organization.into();
        mdoc_pii::names::Names::new_name(door.as_ref(), category, &[&words], None).unwrap();
    }
    for (text, wording, hidden) in [
        (
            "Oak Row LLP paid Elm Row L.L.P.1 today.",
            "Elm Row L.L.P.",
            "ORG_2 paid Elm Row L.L.P.1 today.",
        ),
        (
            "Elm Row L.L.P. paid Oak *Row LLP*1 today.",
            "Oak *Row LLP*",
            "ORG_1 paid Oak *Row LLP*1 today.",
        ),
    ] {
        let why = format!(
            "“{wording}” can't be replaced, because a letter or digit comes right after it. Put \
             a space after it."
        );
        let letter = session(text, "Letter");
        (letter.join_project(vault.clone(), project.clone())).unwrap();
        letter
            .add_candidates(vec![Candidate {
                range: at(text, wording, 0),
                category: Category::Organization,
                score: 0.9,
            }])
            .unwrap();
        // A selection's own Replace and Copy copies nothing of it.
        let all = TextRange {
            start: 0,
            end: text.len() as u64,
        };
        let refused = letter.replace_selection(all).unwrap_err();
        assert!(refused.to_string().contains(&why), "{refused}");
        let replaced = letter.replace_all().unwrap();
        assert_eq!(replaced.text, hidden);
        assert_eq!(replaced.refused.as_deref(), Some(why.as_str()));
        let id = letter.save_into_vault(vault.clone()).unwrap().id;
        assert!(vault.text_for_ai(id.clone()).is_err(), "{text:?}");
        // With a space after it, it is replaced like any other.
        let now = replaced.text.find(wording).unwrap() + wording.len();
        let gap = TextRange {
            start: now as u64,
            end: now as u64,
        };
        letter.type_text(gap, " ".into()).unwrap();
        letter.add_candidates(Vec::new()).unwrap();
        let replaced = letter.replace_all().unwrap();
        assert_eq!(replaced.refused, None);
        assert!(!replaced.text.contains("Row"), "{}", replaced.text);
        letter.save_into_vault(vault.clone()).unwrap();
        let left = vault.text_for_ai(id).unwrap();
        assert!(!left.contains("Row"), "{left}");
    }
}

/// A known name that a link's or image's target spells as a file name does
/// is replaced by an alias of its own, so a reply gives the target back as
/// it was (#2094). A file name that only looks like one stays.
#[test]
fn a_known_name_in_a_file_name_is_replaced_and_restored() {
    let anna = [
        ("![A](anna-petrova.png)", "![A](PERSON_2.png)"),
        ("![A](Anna.petrova.png)", "![A](PERSON_2.png)"),
        (
            "[A](archive\\)/anna-petrova.png)",
            "[A](archive\\)/PERSON_2.png)",
        ),
        ("![A](фото_anna-petrova.png)", "![A](PERSON_2.png)"),
        ("![A](_anna-petrova_.png)", "![A](_PERSON_2_.png)"),
        ("![A](\n<Anna Petrova.png>)", "![A](\n<PERSON_1.png>)"),
        ("![A](Anna_Petrova.png)", "![A](PERSON_2.png)"),
        ("![A](Anna%20Petrova.png)", "![A](PERSON_2.png)"),
        ("![A](annapetrova.png)", "![A](PERSON_2.png)"),
        ("![A](scan-anna-petrova-2.png)", "![A](scan-PERSON_2-2.png)"),
        ("![A](anna_petrova_2.png)", "![A](PERSON_2.png)"),
        (
            "[A](https://x.invalid/anna-petrova?a=1)",
            "[A](https://x.invalid/PERSON_2?a=1)",
        ),
        (
            "![A][p]\n\n[p]: anna-petrova.png",
            "![A][p]\n\n[p]: PERSON_2.png",
        ),
        (
            "![A](banana-petrovas.png) ![B](anna.png)",
            "![A](banana-petrovas.png) ![B](anna.png)",
        ),
    ];
    let short = [("![A](王-小明.png)", "![A](PERSON_2.png)")];
    let named = |name| move |(target, hidden)| (name, target, hidden);
    let texts = (anna.into_iter().map(named("Anna Petrova")))
        .chain(short.into_iter().map(named("王 小明")));
    for (name, target, hidden) in texts {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let text = format!("{name} signed. {target}");
        let (letter, _) = saved(&vault, Some(&project), &text, &[name], "Letter");
        // The first Replace makes the name known; the file name is next.
        letter.replace_all().unwrap();
        let id = letter.save_into_vault(vault.clone()).unwrap().id;
        let sent = vault.text_for_ai(id.clone()).unwrap();
        let reply = format!("PERSON_1 signed. {hidden}");
        assert!(sent.ends_with(&reply), "{target}: {sent}");
        letter.record_copy(vault.clone(), sent).unwrap();
        let from = crate::vault::SharedFrom::Document { id };
        let info = (vault.save_reply(from, "Reply".into(), None, reply)).unwrap();
        assert_eq!(vault.restore_reply(info.id).unwrap().text, text);
    }
}
