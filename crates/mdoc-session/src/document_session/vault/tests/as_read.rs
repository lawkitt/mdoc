//! A name its Project knows, written with formatting, a line break or
//! another space inside, or as a footnote label (#2024, #1912): proposed,
//! replaced, taken back and opened again.
use super::*;
use crate::leaving::{self, ClipboardRefused, InTextCause};

const TEXTS: [(&str, &str); 10] = [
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
