use super::*;
use crate::review::refusal::Step;
use mdoc_pii::Category;
use std::time::Duration;

fn identity(alias: &str, category: Category, originals: &[&str]) -> NameView {
    NameView {
        id: alias.to_lowercase(),
        alias: alias.into(),
        custom: false,
        earlier: Vec::new(),
        category,
        wordings: (originals.iter().enumerate())
            .map(|(n, o)| (n.to_string(), (*o).into()))
            .collect(),
        held: Vec::new(),
        corrected: Vec::new(),
        forgotten: false,
        merged_into: None,
    }
}

fn names() -> Restorable {
    Restorable {
        names: vec![
            identity("PERSON_1", Category::Person, &["Anna Petrova"]),
            identity("ORG_1", Category::Organization, &["Northwind Ltd"]),
        ],
        pending: Vec::new(),
    }
}

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

fn tab<'a>(id: u64, title: &'a str, text: &'a str, pending: usize) -> OpenTab<'a> {
    OpenTab {
        id,
        title,
        text,
        aliases: vec!["PERSON_1", "ORG_1"],
        pending,
        checking: false,
        unscanned: false,
        names: names(),
        project: None,
        edited: at(id),
        stored: None,
    }
    .checked()
}

fn preview_of(text: &str) -> Option<Preview> {
    preview_lines(text, &names())
}

#[test]
fn a_preview_never_shows_an_original_even_one_the_syntax_split() {
    for text in [
        "Anna Petrova signed the agreement with Northwind Ltd today.",
        "Anna **Petrova** signed the agreement with Northwind Ltd today.",
        "Signed by *Anna* Petrova for Northwind Ltd on the day.",
        // Review of #280: formatting inside a link's label.
        "PERSON_1 met [Anna **Petrova**](https://example.test) about the agreement today.",
        // Review of #280: an entity inside a link's label.
        "PERSON_1 met [Anna&#32;Petrova](https://example.test) about the agreement today.",
        // Review of #280: whitespace the preview collapses.
        "ORG_1 met Anna \u{a0}**Petrova** about the agreement today.",
    ] {
        let preview = preview_of(text).unwrap();
        let map = RestoreMap::from_restorable(names());
        assert_eq!(map.known_names(&preview.text), 0, "{}", preview.text);
        assert!(!preview.text.contains("**"), "{}", preview.text);
        for part in ["Anna", "Petrova", "&#"] {
            assert!(!preview.text.contains(part), "{}", preview.text);
        }
        assert!(preview.text.contains("PERSON_1"), "{}", preview.text);
    }
}

/// Review of #280: an original stored with a double space is masked once
/// the preview has collapsed it.
#[test]
fn a_preview_masks_an_original_stored_with_odd_spacing() {
    let names = Restorable {
        names: vec![identity(
            "PERSON_1",
            Category::Person,
            &["Anna  Petrova", "Boris\u{a0}Ivanov"],
        )],
        pending: Vec::new(),
    };
    for text in [
        "ORG_1 met Anna  **Petrova** about the agreement today.",
        "ORG_1 met Boris\u{a0}Ivanov about the agreement today.",
    ] {
        let preview = preview_lines(text, &names).unwrap();
        for part in ["Anna", "Petrova", "Boris", "Ivanov"] {
            assert!(!preview.text.contains(part), "{}", preview.text);
        }
        assert!(preview.text.contains("PERSON_1"), "{}", preview.text);
    }
}

/// Review of #280: a name written over two lines of one paragraph, or with
/// an entity, is masked whole: the paragraph is masked before short lines
/// could be judged on their own.
#[test]
fn a_preview_masks_a_name_split_over_the_lines_of_a_paragraph() {
    for text in [
        "PERSON_1 signed the agreement for Ann&#97;\nPetrova today.",
        "PERSON_1 signed for Anna\nPetrova",
        "> PERSON_1 signed the agreement for Anna\n> Petrova today.",
    ] {
        let preview = preview_of(text).unwrap();
        for part in ["Anna", "Petrova"] {
            assert!(!preview.text.contains(part), "{text:?}: {}", preview.text);
        }
    }
    // Emphasis running over two lines (review of #280).
    let preview = preview_of("PERSON_1 met Anna **Petrova\nat the office** yesterday.").unwrap();
    assert!(
        !preview.text.contains("Anna") && !preview.text.contains("**"),
        "{}",
        preview.text
    );
    // A hard line break inside the name (review of #280).
    for text in [
        "ORG_1 met Anna\\\nPetrova about the agreement today.",
        "ORG_1 met Anna<br>\nPetrova about the agreement today.",
    ] {
        let preview = preview_of(text).unwrap();
        assert_eq!(
            preview.text, "ORG_1 met PERSON_1 about the agreement today.",
            "{text:?}"
        );
    }
    // Furniture right above prose, without a blank line (review of #280).
    assert_eq!(
        preview_of("23456\nPage 1 of 5\nORG_1 signed the **agreement** today.")
            .unwrap()
            .text,
        "ORG_1 signed the agreement today."
    );
    // Page furniture in its own paragraph is still skipped.
    assert_eq!(
        preview_of("Page 1 of 5\n\nPERSON_1 signed the agreement today.")
            .unwrap()
            .text,
        "PERSON_1 signed the agreement today."
    );
}

/// A paragraph cut short may end in half a name: it shows only when its
/// text runs well past the preview, so that end is never in sight.
#[test]
fn a_paragraph_cut_short_never_shows_its_end() {
    let link = format!("[x](https://example.com/{})", "a".repeat(300));
    let mut text = String::from("PERSON_1 signed the agreement today.\n\n");
    while text.len() < 2 * PARAGRAPH_BYTES {
        text.push_str(&link);
        text.push('\n');
    }
    // Mostly hidden link targets: too little text shows, so only the
    // paragraph before it does, and the preview says there is more.
    let preview = preview_of(&text).unwrap();
    assert_eq!(preview.text, "PERSON_1 signed the agreement today.…");
}

/// Review of #280: an initial on its own line is half a name, not page
/// furniture, so the name is still masked whole.
#[test]
fn an_initial_on_its_own_line_keeps_the_name_masked() {
    let names = Restorable {
        names: vec![identity("PERSON_2", Category::Person, &["J. Smith"])],
        pending: Vec::new(),
    };
    let preview = preview_lines(
        "J.\nSmith signed the agreement with the employer today.\n",
        &names,
    )
    .unwrap();
    assert!(!preview.text.contains("Smith"), "{}", preview.text);
    assert!(
        preview.text.starts_with("PERSON_2 signed"),
        "{}",
        preview.text
    );
}

/// Review of #280: a `<br>` inside a line reads as a space, so a name it
/// breaks is masked whole; any other split that still spells a name out
/// gives no preview at all.
#[test]
fn a_break_inside_a_line_never_shows_an_original() {
    for text in [
        "PERSON_1 met Anna<br>Petrova about the agreement today.",
        "PERSON_1 met Anna<BR />Petrova about the agreement today.",
    ] {
        let preview = preview_of(text).unwrap();
        assert_eq!(
            preview.text, "PERSON_1 met PERSON_1 about the agreement today.",
            "{text}"
        );
    }
    assert!(
        preview_of("PERSON_1 met Anna<wbr>Petrova about the agreement today.").is_none(),
        "a split the masking misses spells the name: no preview"
    );
}

/// Review of #280: a name the masking missed is caught before the preview
/// is cut, not only in what is left after the cut.
#[test]
fn a_missed_name_at_the_cut_gives_no_preview() {
    let text = "ill ".repeat(51) + "Anna<wbr>Petrova signed the agreement with PERSON_1 today.";
    assert!(preview_of(&text).is_none());
}

#[test]
fn exports_are_private_fresh_files_cleared_at_quit() {
    let dir = tempfile::tempdir().unwrap();
    let ready = ShelfDocument::of_tab(tab(1, "Anna Petrova.md", "PERSON_1 met ORG_1.", 0)).unwrap();
    let pending = ShelfDocument::of_tab(tab(2, "b.md", "PERSON_1 met ORG_1.", 1)).unwrap();
    let exports = ShelfExports::create_in(dir.path()).unwrap();
    let first = exports.export(&ready).unwrap().unwrap();
    let second = exports.export(&ready).unwrap().unwrap();
    assert_ne!(first, second, "every drag writes a fresh export");
    // One name in folders of their own: the drags don't collide.
    assert_eq!(first.file_name(), second.file_name());
    assert_dated(&first.file_name().unwrap().to_string_lossy());
    assert!(first.starts_with(exports.root()));
    assert_eq!(
        std::fs::read_to_string(&first).unwrap(),
        ready.text_for_ai().unwrap()
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(exports.root()), 0o700);
        assert_eq!(mode(&first), 0o600);
    }
    assert_eq!(exports.export(&pending).unwrap(), None);
    exports.clear();
    assert!(!first.exists() && !second.exists());
    assert!(
        exports.root().exists(),
        "the folder stays until the process ends"
    );
    let root = exports.root().to_path_buf();
    drop(exports);
    assert!(!root.exists());
}

#[test]
fn a_launch_removes_exports_a_crashed_process_left() {
    let dir = tempfile::tempdir().unwrap();
    let live = ShelfExports::create_in(dir.path()).unwrap();
    // A folder whose owner is gone: its lock file is not held.
    let stale = dir.path().join("mdoc-shelf-1-1");
    std::fs::create_dir(&stale).unwrap();
    std::fs::write(stale.join(".lock"), "").unwrap();
    std::fs::write(stale.join("PERSON_1.md"), "left behind").unwrap();
    let other = dir.path().join("unrelated");
    std::fs::create_dir(&other).unwrap();
    let next = ShelfExports::create_in(dir.path()).unwrap();
    assert!(!stale.exists());
    assert!(live.root().exists(), "a running process keeps its folder");
    assert!(other.exists());
    drop(next);
    drop(live);
}

/// Done when (#1208): no shelf file name holds a word of the title, for a
/// row the Vault gave no name, a tab in the Vault and a stored document.
#[test]
fn no_file_name_holds_a_word_of_the_title() {
    let vault_name = || Some("Document 3 \u{2013} 2026-11-25".to_string());
    for title in TITLES {
        let unnamed = ShelfDocument::of_tab(tab(1, title, "PERSON_1", 0)).unwrap();
        let mut in_vault = ShelfDocument::of_tab(tab(2, title, "PERSON_1", 0)).unwrap();
        in_vault.set_share_name(vault_name());
        let document = stored(3, title, "PERSON_1", Ok("PERSON_1".into()));
        let mut document = ShelfDocument::of_stored(document).unwrap();
        document.set_share_name(vault_name());
        for row in [&unnamed, &in_vault, &document] {
            let name = row.file_name();
            assert_eq!(title_words_in(&name, title), Vec::<String>::new(), "{name}");
            assert!(
                name.ends_with(".md") && !name.contains(['/', ':']),
                "{name}"
            );
        }
        assert_eq!(in_vault.file_name(), "Document 3 \u{2013} 2026-11-25.md");
        assert_eq!(document.file_name(), "Document 3 \u{2013} 2026-11-25.md");
        assert_dated(&unnamed.file_name());
    }
}

#[test]
fn a_stored_document_is_ready_only_when_the_outbound_check_passes() {
    let text = "PERSON_1 met ORG_1.";
    let sent = mdoc_pii::handoff::for_ai(text, ["PERSON_1", "ORG_1"]);
    let mut ready = stored(5, "Anna Petrova", text, Ok(sent.clone()));
    ready.project = Some(ProjectLink {
        id: "p".repeat(32),
        name: "Anna Petrova v Northwind Ltd".into(),
    });
    let mut row = ShelfDocument::of_stored(ready).unwrap();
    row.set_share_name(Some("Document 5 \u{2013} 2026-11-25".into()));
    assert_eq!(row.readiness, Readiness::Ready);
    assert_eq!(row.key, ShelfKey::Document(document_id(5)));
    assert_eq!(row.title, "PERSON_1");
    assert_eq!(row.project_label.as_deref(), Some("PERSON_1 v ORG_1"));
    assert_eq!(row.text_for_ai(), Some(sent.as_str()));
    assert_eq!(row.preview.as_ref().unwrap().text, text);
    assert_eq!(row.file_name(), "Document 5 \u{2013} 2026-11-25.md");

    let refused = |outbound| ShelfDocument::of_stored(stored(6, "a", text, Err(outbound))).unwrap();
    let changed = refused(mdoc_vault::Readiness::ChangedSinceReview);
    assert_eq!(changed.readiness, Readiness::ChangedSinceReview);
    assert_eq!(changed.readiness.label(), "Changed since review");
    assert_eq!(changed.text_for_ai(), None);
    assert!(changed.preview.is_none());
    assert_eq!(changed.drag_card(), None);
    assert_eq!(changed.step(), Some(Step::Review));
    // Never saved while ready: its own state, not "Changed since review"
    // (#1209). Scanned, its review is to finish; never scanned, its names
    // are to find.
    let never = refused(mdoc_vault::Readiness::NotReviewed);
    assert_eq!(never.readiness, Readiness::NotReviewed);
    assert_eq!(never.readiness.label(), "Not reviewed");
    assert_eq!(never.step(), Some(Step::Review));
    let unscanned = ShelfDocument::of_stored(StoredDocument {
        scanned: false,
        ..stored(7, "b", text, Err(mdoc_vault::Readiness::NotReviewed))
    })
    .unwrap();
    assert_eq!(unscanned.state(), "Names not looked for yet");
    assert_eq!(never.state(), "Not reviewed");
    assert_eq!(unscanned.step(), Some(Step::FindNames));
    // Moved since it was saved Ready (#1292): opening it saves it Ready.
    let moved = ShelfDocument::of_stored(StoredDocument {
        moved: true,
        ..stored(8, "b", text, Err(mdoc_vault::Readiness::NotReviewed))
    })
    .unwrap();
    assert_eq!(moved.state(), "Moved · open it to share");
    assert_eq!(moved.step(), Some(Step::Review));
    assert_eq!(moved.text_for_ai(), None);
    // Moved where a name it holds as written is known: opening it leaves
    // that name to review, so it does not say "open it to share".
    let written = format!("{text} {}", names().names[0].wordings[0].1);
    let known = ShelfDocument::of_stored(StoredDocument {
        moved: true,
        ..stored(9, "b", &written, Err(mdoc_vault::Readiness::NotReviewed))
    })
    .unwrap();
    assert_eq!(known.state(), "Not reviewed");
    assert_eq!(known.step(), Some(Step::Review));
    let missed = refused(mdoc_vault::Readiness::NamesNotReplaced(2));
    assert_eq!(missed.readiness, Readiness::NamesNotReplaced(2));
    assert_eq!(missed.readiness.label(), "2 names not replaced");
    assert_eq!(missed.text_for_ai(), None);
    assert_eq!(missed.step(), Some(Step::Review));
    // Its Project's names, or a move of it, not written yet: not asked.
    let mut waiting = stored(7, "a", text, Ok(sent));
    waiting.outbound = None;
    let row = ShelfDocument::of_stored(waiting).unwrap();
    assert_eq!(row.readiness, Readiness::Checking);
    assert_eq!(row.text_for_ai(), None);
}

/// An open tab is ready only once what it shows is written and the
/// Vault's outbound check passes; what leaves is that check's text.
#[test]
fn an_open_tab_is_ready_only_once_its_written_text_passes_the_outbound_check() {
    let text = "PERSON_1 met ORG_1.";
    let mut unwritten = tab(1, "a.md", text, 0);
    unwritten.stored = None;
    let row = ShelfDocument::of_tab(unwritten).unwrap();
    assert_eq!(row.readiness, Readiness::Checking);
    assert_eq!(row.text_for_ai(), None);
    assert!(row.preview.is_none());

    // A name another document added to its Project since.
    let mut refused = tab(2, "b.md", text, 0);
    refused.stored = Some(Err(mdoc_vault::Readiness::NamesNotReplaced(1)));
    let row = ShelfDocument::of_tab(refused).unwrap();
    assert_eq!(row.readiness, Readiness::NamesNotReplaced(1));
    assert_eq!(row.text_for_ai(), None);
    assert_eq!(row.drag_card(), None);

    let mut changed = tab(3, "c.md", text, 0);
    changed.stored = Some(Err(mdoc_vault::Readiness::ChangedSinceReview));
    let row = ShelfDocument::of_tab(changed).unwrap();
    assert_eq!(row.readiness, Readiness::ChangedSinceReview);

    let mut checked = tab(4, "d.md", text, 0);
    checked.stored = Some(Ok("the Vault's text".into()));
    let row = ShelfDocument::of_tab(checked).unwrap();
    assert_eq!(row.readiness, Readiness::Ready);
    assert_eq!(row.text_for_ai(), Some("the Vault's text"));

    // A review not ready stays so, whatever the Vault says.
    let mut pending = tab(5, "e.md", text, 1);
    pending.stored = Some(Ok("the Vault's text".into()));
    let row = ShelfDocument::of_tab(pending).unwrap();
    assert_eq!(row.readiness, Readiness::LeftToReview(1));
    assert_eq!(row.text_for_ai(), None);
}

/// `name` is "Document – <a UTC day>.md", whatever day it is now.
fn assert_dated(name: &str) {
    let day = (name.strip_prefix("Document \u{2013} "))
        .and_then(|rest| rest.strip_suffix(".md"))
        .unwrap_or_else(|| panic!("{name}"));
    assert!(
        chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok(),
        "{name}"
    );
}

fn document_id(n: u8) -> VaultId {
    VaultId::parse(&format!("{n:032x}")).unwrap()
}

fn stored<'a>(n: u8, title: &'a str, text: &'a str, outbound: Outbound) -> StoredDocument<'a> {
    StoredDocument {
        id: document_id(n),
        title,
        text,
        names: names(),
        project: None,
        edited: at(n.into()),
        scanned: true,
        moved: false,
        outbound: Some(outbound),
    }
}

/// The words of `title` that `file_name` holds, ignoring case and a
/// Markdown extension.
fn title_words_in(file_name: &str, title: &str) -> Vec<String> {
    let lower = title.to_lowercase();
    let title = [".md", ".markdown"]
        .iter()
        .find_map(|ext| lower.strip_suffix(ext))
        .unwrap_or(&lower);
    let name = file_name.to_lowercase();
    (title.split(|c: char| !c.is_alphanumeric()))
        .filter(|word| word.chars().any(char::is_alphabetic) && name.contains(word))
        .map(str::to_owned)
        .collect()
}

/// Titles a drag's file could have been named after: Project names, a real
/// name nobody reviewed, a title that is only an alias, Cyrillic, a path.
const TITLES: [&str; 5] = [
    "Anna Petrova v Northwind Ltd.md",
    "Clara Moss: Brightwater lease.md",
    "PERSON_1.md",
    "Иван Петров договор",
    "Brief/notes: v2?.docx",
];

/// Done when (#1913, the maintainer's decision): a known wording joined to
/// letters or digits, written with a character reference or a zero-width
/// space, or in another case, is masked in a row's title; a wording under
/// 4 letters still needs whole-word bounds, so "Ann" leaves "Annual" be.
#[test]
fn a_known_name_joined_to_other_letters_is_masked_in_a_title() {
    for (title, shown) in [
        ("Northwind Ltd notes.md", "ORG_1 notes.md"),
        ("Northwind Ltdnotes.md", "ORG_1notes.md"),
        ("Anna Petrova2026.md", "PERSON_12026.md"),
        ("Anna&#32;Petrova.md", "PERSON_1.md"),
        ("Anna\u{200B}Petrova.md", "PERSON_1.md"),
        ("ANNA PETROVA.md", "PERSON_1.md"),
        ("Anna_Petrova contract.md", "PERSON_1 contract.md"),
        ("annapetrova-2026.md", "PERSON_1-2026.md"),
    ] {
        let row = ShelfDocument::of_tab(tab(1, title, "PERSON_1 signed.", 0)).unwrap();
        assert_eq!(row.title, shown, "{title}");
    }

    let mut short = tab(2, "Annual report, Ann.md", "PERSON_2 signed.", 0);
    short
        .names
        .names
        .push(identity("PERSON_2", Category::Person, &["Ann"]));
    short.aliases.push("PERSON_2");
    let row = ShelfDocument::of_tab(short).unwrap();
    assert_eq!(row.title, "Annual report, PERSON_2.md");

    // Case beyond ASCII, an invisible character or a no-break space
    // written as a reference, and separators that differ word to word.
    for (title, name, shown) in [
        ("ИВАН_ПЕТРОВ2026.md", "Иван Петров", "PERSON_22026.md"),
        ("JOSÉ_GARCÍA.md", "José García", "PERSON_2.md"),
        ("Anna_Maria-Petrova.md", "Anna Maria Petrova", "PERSON_2.md"),
        ("Anna&#8203;Petrova.md", "Anna Petrova", "PERSON_1.md"),
        ("Anna&nbsp;Petrova.md", "Anna Petrova", "PERSON_1.md"),
    ] {
        let mut tab = tab(3, title, "PERSON_2 signed.", 0);
        tab.names
            .names
            .push(identity("PERSON_2", Category::Person, &[name]));
        tab.aliases.push("PERSON_2");
        let row = ShelfDocument::of_tab(tab).unwrap();
        assert_eq!(row.title, shown, "{title}");
    }
}
