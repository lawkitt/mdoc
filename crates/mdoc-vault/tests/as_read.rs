//! A known wording written with formatting, a line break or another space
//! inside, or in a footnote label, is written out all the same (#2024,
//! #1912), through the Vault's public interface.
mod common;

use common::Folder;
use mdoc_pii::{
    Category, Review,
    names::{How, Names},
    restore::{InTextCause, RestoreMap},
    saved::{SavedApplied, SavedExclusion, SavedReview},
};
use mdoc_vault::{Owner, Readiness, Vault, WrittenOut};

const ADDRESS: &str = "12 Harbour Street, Leeds";

/// A Project that knows `known` alone, under one name.
fn matter(vault: &Vault, category: Category, known: &str) -> String {
    let project = common::new_project(vault, "Matter", &[]).id;
    let door = vault.names(&Owner::Project(project.clone())).unwrap();
    door.new_name(category, &[known], None).unwrap();
    project
}

/// `text` saved Ready in `project` with `excused`, each a Not a name
/// (`true`) or a Keep.
fn letter(vault: &Vault, project: Option<&str>, text: &str, excused: &[(&str, bool)]) -> String {
    let new = common::new_document(project, "Letter", "");
    let id = vault.create_document(new).unwrap().id;
    let exclusions = (excused.iter().enumerate())
        .map(|(at, (marked, silent))| {
            let start = text.find(marked).unwrap();
            SavedExclusion {
                id: at as u64 + 1,
                range: start..start + marked.len(),
                name: None,
                silent: *silent,
                category: None,
            }
        })
        .collect();
    ready(vault, &id, text, exclusions);
    id
}

fn ready(vault: &Vault, id: &str, text: &str, exclusions: Vec<SavedExclusion>) {
    let review = SavedReview {
        exclusions,
        next_id: 100,
        ..Default::default()
    };
    (vault.update_document(id, |d| {
        d.markdown = text.into();
        d.review = Some(review);
        d.scanned = true;
        d.set_ready(true);
    }))
    .unwrap();
}

/// What a review opened over `text` in `project` proposes.
fn proposed(vault: &Vault, project: &str, text: &str) -> Vec<String> {
    let door = vault.names(&Owner::Project(project.into())).unwrap();
    let empty = SavedReview {
        next_id: 100,
        ..Default::default()
    };
    let mut review = Review::restore_names(empty, text, door, 0).unwrap();
    review.propose_known(text);
    (review.candidates().iter())
        .map(|c| text[c.range.clone()].to_string())
        .collect()
}

/// Every shape an AI reads as the known address blocks, and is proposed
/// with its formatting whole.
#[test]
fn a_known_wording_blocks_and_is_proposed_as_an_ai_reads_it() {
    let folder = Folder::new();
    let vault = folder.open();
    for written in [
        ADDRESS,
        "**12 Harbour Street**, Leeds",
        "12 *Harbour* Street, Leeds",
        "12 _Harbour_ Street, Leeds",
        "_12 Harbour Street_, Leeds",
        "***12 Harbour*** Street, **Leeds**",
        "12 ~~Harbour~~ Street, Leeds",
        "12 ==Harbour== Street, Leeds",
        "12 `Harbour` Street, Leeds",
        "12 [Harbour](https://x.invalid) Street, Leeds",
        "[12 Harbour Street](https://x.invalid), Leeds",
        "12 [Harbour Street, Leeds](https://x.invalid)",
        "12 <u>Harbour</u> Street, Leeds",
        "12 <span class=\"a\">Harbour</span> Street, Leeds",
        "12 Harbour <!-- x --> Street, Leeds",
        "12 Harbour Street\\, Leeds",
        "12 Harbour\nStreet, Leeds",
        "12 Harbour\r\nStreet, Leeds",
        "12 Harbour  \nStreet, Leeds",
        "12 Harbour\\\nStreet, Leeds",
        "12 Harbour<br>Street, Leeds",
        "12 Harbour Street<br>Leeds",
        "12 **Harbour\nStreet**, Leeds",
        "12\u{a0}Harbour Street, Leeds",
        "12&nbsp;Harbour Street, Leeds",
        "12&#32;Harbour Street, Leeds",
        "12\u{202f}Harbour\u{2009}Street, Leeds",
        "12  Harbour\tStreet, Leeds",
        "12 Har\u{ad}bour Street, Leeds",
        "12 Har\u{200b}bour Street, Leeds",
        "12 Har\u{200e}bour Street, Leeds",
        "12 Har\u{202a}bour Street, Leeds",
        "12 Har\u{2067}bour Street, Leeds",
        "12 Har\u{34f}bour Street, Leeds",
        "12 Har\u{fe0f}bour Street, Leeds",
        "12 Har&shy;bour Street, Leeds",
        "12 Har&#8203;&zwnj;bour Street, Leeds",
        "12 Har&#x200E;bour Street, Leeds",
        "12 Harbour[^1] Street, Leeds",
        "**12 HARBOUR STREET**, LEEDS",
    ] {
        let project = matter(&vault, Category::Address, ADDRESS);
        let text = format!("Dee met {written}.");
        let id = letter(&vault, Some(&project), &text, &[]);
        assert_eq!(
            vault.readiness(&id).unwrap(),
            Readiness::NamesNotReplaced(1),
            "{text:?}"
        );
        assert!(vault.text_for_ai(&id).is_err(), "{text:?}");
        assert!(
            matches!(
                vault.written_out(&id).unwrap(),
                Some(WrittenOut::Whole { .. })
            ),
            "{text:?}"
        );
        assert_eq!(proposed(&vault, &project, &text), [written], "{text:?}");
    }
    // A quote's and a list item's own lines.
    for (text, written) in [
        (
            "> Dee met 12 Harbour\n> Street, Leeds.",
            "12 Harbour\n> Street, Leeds",
        ),
        (
            "- Dee met 12 Harbour\n  Street, Leeds.",
            "12 Harbour\n  Street, Leeds",
        ),
    ] {
        let project = matter(&vault, Category::Address, ADDRESS);
        let id = letter(&vault, Some(&project), text, &[]);
        assert!(!vault.readiness(&id).unwrap().is_ready(), "{text:?}");
        assert_eq!(proposed(&vault, &project, text), [written], "{text:?}");
    }
}

/// Two blocks are two texts: words that only together spell a known name
/// name no one.
#[test]
fn a_wording_is_never_read_across_blocks() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = matter(&vault, Category::Address, ADDRESS);
    for text in [
        "Dee met 12 Harbour\n\nStreet, Leeds.",
        "- 12 Harbour\n- Street, Leeds.",
        "1. 12 Harbour\n2. Street, Leeds.",
        "| 12 Harbour | Street, Leeds |\n| --- | --- |\n| a | b |",
        "| a |\n| --- |\n| 12 Harbour |\n| Street, Leeds |",
        "# 12 Harbour\nStreet, Leeds.",
        "12 Harbour\n===\nStreet, Leeds.",
        "12 Harbour\n# Street, Leeds",
        "12 Harbour\n> Street, Leeds",
        "<p>12 Harbour</p><p>Street, Leeds</p>",
    ] {
        let id = letter(&vault, Some(&project), text, &[]);
        assert_eq!(vault.readiness(&id).unwrap(), Readiness::Ready, "{text:?}");
    }
    // Nor is a list's marker a name's own dash.
    let project = matter(&vault, Category::Organization, "Elm - Row Ltd");
    let id = letter(&vault, Some(&project), "Dee met Elm\n- Row Ltd paid.", &[]);
    assert_eq!(vault.readiness(&id).unwrap(), Readiness::Ready);
}

/// Where an alias can't stand, the refusal says which words and why.
#[test]
fn a_place_no_alias_can_take_is_named() {
    let folder = Folder::new();
    let vault = folder.open();
    for (category, known, text, wording, cause) in [
        (
            Category::Address,
            ADDRESS,
            "**Dee of 12 Harbour Street**, Leeds",
            ADDRESS,
            InTextCause::Formatting,
        ),
        (
            Category::Address,
            ADDRESS,
            "<b>Dee of 12 Harbour</b> Street, Leeds",
            ADDRESS,
            InTextCause::Formatting,
        ),
        (
            Category::Address,
            ADDRESS,
            "[Dee at 12 Harbour](https://x.invalid) Street, Leeds",
            ADDRESS,
            InTextCause::Link,
        ),
        (
            Category::Organization,
            "Elm Row LLP",
            "Pay Elm Row ![LLP](x.png) now.",
            "Elm Row LLP",
            InTextCause::Formatting,
        ),
        (
            Category::Person,
            "Ann Lee",
            "It is signed.[^Lee]",
            "Lee",
            InTextCause::FootnoteLabel,
        ),
        (
            Category::Person,
            "Ann Lee",
            "It is signed.[^Lee-2024]",
            "Lee",
            InTextCause::FootnoteLabel,
        ),
        (
            Category::Person,
            "Ann Lee",
            "M L**ee** paid.",
            "Lee",
            InTextCause::Other,
        ),
        (
            Category::Organization,
            "Elm Row LLP",
            "Elm *Row LLP*1 paid.",
            "Elm Row LLP",
            InTextCause::RunsOn,
        ),
        (
            Category::Organization,
            "Elm Row L.L.P.",
            "Elm Row L.L.P.1 paid.",
            "Elm Row L.L.P.",
            InTextCause::RunsOn,
        ),
    ] {
        let project = matter(&vault, category, known);
        let id = letter(&vault, Some(&project), text, &[]);
        assert_eq!(
            vault.readiness(&id).unwrap(),
            Readiness::NamesNotReplaced(1),
            "{text:?}"
        );
        assert_eq!(
            vault.written_out(&id).unwrap(),
            Some(WrittenOut::InText {
                wording: wording.into(),
                cause
            }),
            "{text:?}"
        );
    }
}

/// What reads as nothing beside a name ends it all the same: an invisible
/// character, as Persian writes between a word and its ending, a source's
/// number in brackets, a mark of formatting.
#[test]
fn a_name_ends_at_what_the_reading_passes_over() {
    let folder = Folder::new();
    let vault = folder.open();
    let elm = "Elm Row LLP";
    for (known, text, written) in [
        (elm, "Paid by Elm Row LLP\u{200e}and Dee.", elm),
        (elm, "Paid by Elm Row LLP&zwnj;and Dee.", elm),
        (elm, "Paid by Dee\u{200d}Elm Row LLP.", elm),
        ("بانک ملت", "بانک ملت\u{200c}ها", "بانک ملت"),
        (elm, "Paid by **Elm** Row LLP[1].", "**Elm** Row LLP"),
        (elm, "Paid by Elm\nRow LLP[1][2].", "Elm\nRow LLP"),
        (elm, "Paid by [1]Elm\nRow LLP.", "Elm\nRow LLP"),
        (elm, "Paid by Elm\nRow LLP**1**.", "Elm\nRow LLP"),
    ] {
        let project = matter(&vault, Category::Organization, known);
        let id = letter(&vault, Some(&project), text, &[]);
        assert!(vault.text_for_ai(&id).is_err(), "{text:?}");
        assert_eq!(proposed(&vault, &project, text), [written], "{text:?}");
        let door = vault.names(&Owner::Project(project)).unwrap();
        let (left, count) = RestoreMap::from_names(door.names()).pseudonymize(text);
        assert_eq!(count, 1, "{text:?}");
        assert_eq!(left, text.replace(written, &door.names()[0].alias));
    }
    // A letter there does not, written as a character reference too.
    for text in ["Paid by Elm\nRow LLPs.", "Paid by Elm\nRow LLP&#97;."] {
        let project = matter(&vault, Category::Organization, elm);
        assert!(proposed(&vault, &project, text).is_empty(), "{text:?}");
    }
}

/// A lone surname ends at a direction mark, or at any mark written as a
/// reference, but not at a hyphen the reader doesn't see.
#[test]
fn a_surname_ends_at_a_direction_mark() {
    let folder = Folder::new();
    let vault = folder.open();
    for (text, count) in [
        ("We told Lee\u{200f}Ann so.", 1),
        ("We told Dee\u{61c}Lee so.", 1),
        ("We told Dee\u{34f}Lee so.", 1),
        // Written as a reference, any of them, as "&" itself would.
        ("We told Lee&lrm;and Dee.", 1),
        ("We told Dee&shy;Lee so.", 1),
        ("We told Ann&#8203;Lee so.", 1),
        // Beside a mark of formatting too.
        ("We told _Lee_\u{200e}and Dee.", 1),
        ("The Lee\u{ad}way is wide.", 0),
    ] {
        let project = matter(&vault, Category::Person, "Ann Lee");
        let id = letter(&vault, Some(&project), text, &[]);
        let ready = match count {
            0 => Readiness::Ready,
            _ => Readiness::NamesNotReplaced(count),
        };
        assert_eq!(vault.readiness(&id).unwrap(), ready, "{text:?}");
    }
}

/// A wording kept from a letter with its link's label reads without it in
/// another letter's reply, where the label's definition isn't.
#[test]
fn a_reply_never_reads_a_link_s_label() {
    for wordings in [
        &["Elm Row LLP", "[Elm][r] Row LLP"][..],
        &["[Elm][r] Row LLP"],
        &["[Elm][] Row LLP"],
    ] {
        let folder = Folder::new();
        let vault = folder.open();
        let project = matter(&vault, Category::Organization, wordings[0]);
        let door = vault.names(&Owner::Project(project)).unwrap();
        for other in &wordings[1..] {
            let name = door.names()[0].id.clone();
            door.add_wording(&name, other, How::Found).unwrap();
        }
        let reply = RestoreMap::from_names(door.names()).restore_in_place("ORG_1 agreed.");
        assert_eq!(reply.text, "Elm Row LLP agreed.");
    }
}

/// #1912: a known name that is a footnote label blocks, with its
/// definition in the text or not, and is proposed in both places.
#[test]
fn a_known_name_in_a_footnote_label_blocks() {
    let folder = Folder::new();
    let vault = folder.open();
    for (known, text, places) in [
        ("Northwind", "It is signed.[^Northwind]", vec!["Northwind"]),
        (
            "Northwind",
            "It is signed.[^Northwind]\n\n[^Northwind]: Note.",
            vec!["Northwind", "Northwind"],
        ),
        (
            "Elm Row LLP",
            "It is signed.[^Elm_Row-LLP]",
            vec!["Elm_Row-LLP"],
        ),
    ] {
        let project = matter(&vault, Category::Organization, known);
        let id = letter(&vault, Some(&project), text, &[]);
        assert!(!vault.readiness(&id).unwrap().is_ready(), "{text:?}");
        assert_eq!(proposed(&vault, &project, text), places, "{text:?}");
    }
}

/// Not a name, and an Unfiled Keep, let what they were made on leave,
/// however the text around it reads.
#[test]
fn a_mark_excuses_its_own_words_in_a_text_with_formatting() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = matter(&vault, Category::Address, ADDRESS);
    for (text, marked) in [
        ("**Dee** met 12 Harbour Street, Leeds &amp; left.", ADDRESS),
        (
            "Dee met **12 Harbour Street**, Leeds.",
            "**12 Harbour Street**, Leeds",
        ),
        ("See [the lease](https://x.invalid/Northwind).", "Northwind"),
    ] {
        let id = letter(&vault, Some(&project), text, &[(marked, true)]);
        assert_eq!(vault.readiness(&id).unwrap(), Readiness::Ready, "{text:?}");
        // A selection copied by hand is held to the names left.
        let left = vault.known_identities(&id).unwrap();
        let wordings = left.iter().flat_map(|name| &name.wordings).count();
        assert_eq!(wordings, usize::from(marked == "Northwind"), "{text:?}");
    }
    let id = letter(&vault, None, "", &[]);
    let door = vault.names(&Owner::Document(id.clone())).unwrap();
    door.new_name(Category::Address, &[ADDRESS], None).unwrap();
    let text = "**Dee** met 12 Harbour\nStreet, Leeds.";
    let kept = SavedExclusion {
        id: 1,
        range: 12..text.len() - 1,
        name: None,
        silent: false,
        category: None,
    };
    ready(&vault, &id, text, vec![kept]);
    assert_eq!(vault.readiness(&id).unwrap(), Readiness::Ready);
}

/// A mark excuses what the user read there, not a name in something it
/// reaches over: a link's target, a comment, a footnote label.
#[test]
fn a_mark_excuses_nothing_it_passes_over() {
    let folder = Folder::new();
    let vault = folder.open();
    for marked in [
        "[Elm](https://x.invalid/Northwind) Row",
        "Elm <!-- Northwind --> Row",
        "Elm[^Northwind] Row",
        "Elm <span title=\"Northwind\">Row</span>",
        // A decoded bracket ends no target, nor does one in its title.
        "[Elm](https://x.invalid/a&#41;/Northwind) Row",
        "[Elm](https://x.invalid 'a) Northwind') Row",
    ] {
        let project = matter(&vault, Category::Organization, "Northwind");
        let text = format!("Dee paid {marked} today.");
        let id = letter(&vault, Some(&project), &text, &[(marked, true)]);
        assert!(!vault.readiness(&id).unwrap().is_ready(), "{text:?}");
        assert!(vault.text_for_ai(&id).is_err(), "{text:?}");
        // Marked in there itself, it is excused.
        let id = letter(&vault, Some(&project), &text, &[("Northwind", true)]);
        assert_eq!(vault.readiness(&id).unwrap(), Readiness::Ready, "{text:?}");
    }
}

/// #2030: a mark an Undo left behind no longer stands on whole words of the
/// text, or on any: it excuses nothing.
#[test]
fn a_stale_mark_excuses_nothing() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = matter(&vault, Category::Organization, "Northwind");
    let text = "Dee paid Northwind today.";
    for range in [7..20, 9..400, 300..320] {
        let id = letter(&vault, Some(&project), "", &[]);
        let stale = SavedExclusion {
            id: 1,
            range: range.clone(),
            name: None,
            silent: true,
            category: None,
        };
        ready(&vault, &id, text, vec![stale]);
        assert!(!vault.readiness(&id).unwrap().is_ready(), "{range:?}");
        assert!(vault.text_for_ai(&id).is_err(), "{range:?}");
    }
}

/// The review of #2076: a name in a comment, a tag or a link's target counts
/// with other spaces in it too; and words in brackets that are no link's
/// target are the text's own, never part of a name around them.
#[test]
fn what_stands_beside_the_words_is_read_on_its_own() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = matter(&vault, Category::Organization, "Elm Row LLP");
    for text in [
        "Signed. <!-- Elm  Row LLP -->",
        "Signed. <!-- **Elm** Row LLP -->",
        "Signed. <!-- Elm\nRow LLP -->",
        "See [it](https://x.invalid \"Elm  Row LLP\").",
        "See <span title=\"Elm\u{a0}Row LLP\">it</span>.",
        "Elm [Row][the lease] LLP\n\n[The  Lease]: https://x.invalid",
    ] {
        let id = letter(&vault, Some(&project), text, &[]);
        assert!(!vault.readiness(&id).unwrap().is_ready(), "{text:?}");
        assert!(vault.text_for_ai(&id).is_err(), "{text:?}");
    }
    for text in [
        "Elm [Row][disputed] LLP signed.",
        "Elm [Row](disputed by Dee) LLP signed.",
    ] {
        let id = letter(&vault, Some(&project), text, &[]);
        assert_eq!(vault.readiness(&id).unwrap(), Readiness::Ready, "{text:?}");
        assert!(proposed(&vault, &project, text).is_empty(), "{text:?}");
    }
}

/// The review of #2076: a wording kept with its formatting is hidden in part
/// by an alias in a text that has none, and blocks.
#[test]
fn a_wording_kept_with_formatting_blocks_when_hidden_in_part() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = matter(&vault, Category::Address, "**12 Harbour Street**, Leeds");
    let door = vault.names(&Owner::Project(project.clone())).unwrap();
    let leeds = door.new_name(Category::Address, &["Leeds"], None).unwrap()[0].clone();
    let alias = door.name(&leeds.name).unwrap().alias;
    let text = format!("Dee met 12 Harbour Street, {alias}.");
    let id = letter(&vault, Some(&project), "", &[]);
    let start = text.find(&alias).unwrap();
    let applied = SavedApplied {
        form_of: None,
        id: 1,
        range: start..start + alias.len(),
        name: leeds,
    };
    (vault.update_document(&id, |d| {
        d.markdown = text.clone();
        d.review = Some(SavedReview {
            applied: vec![applied],
            next_id: 100,
            ..Default::default()
        });
        d.scanned = true;
        d.set_ready(true);
    }))
    .unwrap();
    assert!(!vault.readiness(&id).unwrap().is_ready());
    assert!(vault.text_for_ai(&id).is_err());
}
