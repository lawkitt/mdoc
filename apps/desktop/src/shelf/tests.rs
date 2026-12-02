use super::*;
use crate::review::refusal::Step;
use mdoc_pii::Category;
use std::time::Duration;

fn identity(alias: &str, category: Category, originals: &[&str]) -> ExportedIdentity {
    ExportedIdentity {
        id: String::new(),
        absorbed: Vec::new(),
        alias: alias.into(),
        previous: Vec::new(),
        category,
        custom: false,
        originals: originals.iter().map(|o| (*o).into()).collect(),
    }
}

fn names() -> Vec<ExportedIdentity> {
    vec![
        identity("PERSON_1", Category::Person, &["Anna Petrova"]),
        identity("ORG_1", Category::Organization, &["Northwind Ltd"]),
    ]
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
        names: names(),
        project: None,
        edited: at(id),
        stored: None,
    }
    .checked()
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

#[test]
fn a_ready_tab_copies_the_editor_text_and_previews_aliases() {
    let text = "# PERSON_1 and ORG_1\n\n> PERSON_1 signed it today.\n\nThird.\nFourth.";
    let row = ShelfDocument::of_tab(tab(1, "Anna Petrova.md", text, 0)).unwrap();
    assert_eq!(row.readiness, Readiness::Ready);
    assert_eq!(row.title, "PERSON_1.md");
    assert_eq!(row.display_title(), "PERSON_1");
    assert_eq!(
        row.text_for_ai(),
        Some(mdoc_pii::handoff::for_ai(text, ["PERSON_1", "ORG_1"]).as_str())
    );
    // The heading and the one-word lines are not prose.
    let preview = row.preview.as_ref().unwrap();
    assert_eq!(preview.text, "PERSON_1 signed it today.");
    assert_eq!(preview.aliases, vec![0..8; 1]);
    assert_eq!(
        row.replaced,
        [(Category::Person, 1), (Category::Organization, 1)]
    );
    // PERSON_1 twice and ORG_1: three mentions of two names (#304).
    assert_eq!(row.replaced_count(), 3);
    assert_eq!(row.names_count(), 2);
    assert_eq!(row.words, 9, "Markdown markers are not words");
    assert_dated(&row.file_name());
    assert_eq!(
        row.drag_card(),
        Some((
            "PERSON_1".to_string(),
            "PERSON_1 signed it today.".to_string()
        ))
    );
}

#[test]
fn a_tab_without_aliases_is_not_listed_and_one_with_proposals_is_not_ready() {
    let mut none = tab(1, "a.md", "Anna Petrova", 0);
    none.aliases.clear();
    assert!(ShelfDocument::of_tab(none).is_none());
    // Pending names mask the title even before they are applied.
    let mut pending = tab(2, "Boris Ivanov.md", "PERSON_1 met Boris Ivanov.", 2);
    pending
        .names
        .push(identity("PERSON_2", Category::Person, &["Boris Ivanov"]));
    let row = ShelfDocument::of_tab(pending).unwrap();
    assert_eq!(row.readiness, Readiness::LeftToReview(2));
    assert_eq!(row.readiness.label(), "2 left to review");
    assert_eq!(row.step(), Some(Step::ReplaceAndCopy(2)));
    assert_eq!(row.title, "PERSON_2.md");
    assert_eq!(row.text_for_ai(), None);
    assert!(row.preview.is_none(), "no text of a document not ready");
    assert_eq!(row.drag_card(), None);
}

#[test]
fn a_kept_original_or_a_scan_in_progress_keeps_an_open_tab_from_leaving() {
    // Anna applied once and kept once: nothing pending, an original left.
    let kept = ShelfDocument::of_tab(tab(1, "a.md", "PERSON_1 thanks Anna Petrova.", 0)).unwrap();
    assert_eq!(kept.readiness, Readiness::NamesNotReplaced(1));
    assert_eq!(kept.text_for_ai(), None);
    assert!(kept.preview.is_none());
    // Just edited: pending mentions are being found again.
    let mut checking = tab(2, "b.md", "PERSON_1 met ORG_1.", 0);
    checking.checking = true;
    let row = ShelfDocument::of_tab(checking).unwrap();
    assert_eq!(row.readiness, Readiness::Checking);
    assert_eq!(row.text_for_ai(), None);
    // A kept name stays masked in the title of a row that is not ready.
    let mut titled = tab(3, "Boris Ivanov.md", "PERSON_1 met ORG_1.", 1);
    titled
        .names
        .push(identity("PERSON_2", Category::Person, &["Boris Ivanov"]));
    assert_eq!(ShelfDocument::of_tab(titled).unwrap().title, "PERSON_2.md");
}

#[test]
fn a_lone_word_of_a_known_full_name_is_a_name_not_replaced() {
    // #301: "Anna" alone is a word of "Anna Petrova"; "Northwind" of an
    // organisation is no name.
    let row = ShelfDocument::of_tab(tab(1, "a.md", "PERSON_1 signed. Anna paid ORG_1.", 0));
    let row = row.unwrap();
    assert_eq!(row.readiness, Readiness::NamesNotReplaced(1));
    assert_eq!(row.readiness.label(), "1 name not replaced");
    assert_eq!(row.text_for_ai(), None);
    let row = ShelfDocument::of_tab(tab(2, "b.md", "PERSON_1 met Northwind staff.", 0));
    assert_eq!(row.unwrap().readiness, Readiness::Ready);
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

#[test]
fn a_stored_document_is_ready_only_when_the_outbound_check_passes() {
    let text = "PERSON_1 met ORG_1.";
    let sent = mdoc_pii::handoff::for_ai(text, ["PERSON_1", "ORG_1"]);
    let mut ready = stored(5, "Anna Petrova", text, Ok(sent.clone()));
    ready.project = Some(ProjectLink {
        id: "p".repeat(32),
        name: "Anna Petrova v Northwind Ltd".into(),
        colour: None,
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
    let written = format!("{text} {}", names()[0].originals[0]);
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

/// A stored document whose text holds no alias its names know would reopen
/// with none applied: like such a tab, it is not listed.
#[test]
fn a_stored_document_without_an_alias_is_not_listed() {
    let not_reviewed = || Err(mdoc_vault::Readiness::NotReviewed);
    let plain = stored(
        1,
        "Notes",
        "Anna Petrova met Northwind Ltd.",
        not_reviewed(),
    );
    assert!(ShelfDocument::of_stored(plain).is_none());
    // Only an alias written exactly counts, as reopening relinks it.
    let loose = stored(2, "Notes", "person 1 met them.", not_reviewed());
    assert!(ShelfDocument::of_stored(loose).is_none());
}

#[test]
fn the_list_puts_open_tabs_first_and_stops_at_eight() {
    let tab_row = |id| ShelfDocument::of_tab(tab(id, "t.md", "PERSON_1", 0)).unwrap();
    // Stored documents are newer than every tab; tabs still come first.
    let documents: Vec<_> = (100..106)
        .map(|n| {
            ShelfDocument::of_stored(stored(n, "s", "PERSON_1", Ok("PERSON_1".into()))).unwrap()
        })
        .collect();
    let list = list((1..=5).map(tab_row).collect(), documents);
    let keys: Vec<_> = list.iter().map(|r| r.key.clone()).collect();
    let mut expected: Vec<_> = (1..=5).rev().map(ShelfKey::Tab).collect();
    expected.extend((103..106).rev().map(|n| ShelfKey::Document(document_id(n))));
    assert_eq!(keys, expected);
    // Tabs alone: the latest edited eight.
    let keys: Vec<_> = super::list((1..=10).map(tab_row).collect(), Vec::new())
        .into_iter()
        .map(|r| r.key)
        .collect();
    assert_eq!(keys, (3..=10).rev().map(ShelfKey::Tab).collect::<Vec<_>>());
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

/// The broken twin: with the neutral name taken out, a file is named after
/// its title, and the check above catches it.
#[test]
fn taking_the_neutral_name_out_names_the_file_after_the_title() {
    let _taken = crate::exits::take_out(crate::exits::Gate::ShelfFileName);
    let row = ShelfDocument::of_tab(tab(1, "Clara Moss: Brightwater lease.md", "PERSON_1", 0));
    let name = row.unwrap().file_name();
    assert_eq!(
        title_words_in(&name, TITLES[1]),
        ["clara", "moss", "brightwater", "lease"]
    );
}

/// A row the Vault gave no name leaves under the day in UTC, as a Vault
/// document's name dates its creation.
#[test]
fn a_neutral_name_is_dated_in_utc() {
    assert_eq!(neutral_name(at(0)), "Document \u{2013} 1970-01-01");
    assert_eq!(
        neutral_name(at(1_795_651_199)),
        "Document \u{2013} 2026-11-25"
    );
    assert_eq!(
        neutral_name(at(1_795_651_200)),
        "Document \u{2013} 2026-11-26"
    );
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

#[test]
fn restore_clipboard_uses_one_project_and_counts_what_it_did() {
    let restored = restore_clipboard("PERSON_1 and person 1 thank ORG_1 and PERSON_9.", names());
    assert_eq!(
        restored.text,
        "Anna Petrova and Anna Petrova thank Northwind Ltd and PERSON_9."
    );
    assert_eq!(restored.summary(), "2 names restored · 1 unrecognized");
    let one = restore_clipboard("PERSON_1", names());
    assert_eq!(one.summary(), "1 name restored · 0 unrecognized");
}

fn preview_of(text: &str) -> Option<Preview> {
    preview_lines(text, &RestoreMap::new(names()))
}

#[test]
fn a_preview_skips_page_furniture_and_starts_at_the_first_prose() {
    let text = "—\n\n23456\n\nСтраница **1** из **5**\n\nPage 1 of 5\n\n---\n\n\
                | a | b |\n|---|---|\n\n```\ncode that is long enough to be prose\n```\n\n\
                ## A heading that is long enough\n\n\
                1. PERSON_1 agrees to pay ORG_1 the fee.\n";
    let preview = preview_of(text).unwrap();
    assert_eq!(preview.text, "PERSON_1 agrees to pay ORG_1 the fee.");
    assert_eq!(preview.aliases, [0..8, 23..28]);
    assert!(
        preview_of("23456\n\nPage 2 of 5\n").is_none(),
        "no prose, no preview"
    );
}

/// Review of #280: a fence closes only on its own kind and length.
#[test]
fn a_preview_skips_code_in_fences_of_any_kind_and_length() {
    let text = "~~~~\n```\nexample code that is long enough to read as prose\n```\n~~~~\n\n\
                ````md\n```\nnested example that is long enough as prose\n````\n\n\
                PERSON_1 signed the agreement today.\n";
    assert_eq!(
        preview_of(text).unwrap().text,
        "PERSON_1 signed the agreement today."
    );
    // Review of #280: quoted headings and fences are what they are.
    let quoted = "> # A heading long enough to read as prose\n>\n> ```\n\
                  > quoted code that is long enough to read as prose\n> ```\n\n\
                  > PERSON_1 signed the agreement today.\n";
    assert_eq!(
        preview_of(quoted).unwrap().text,
        "PERSON_1 signed the agreement today."
    );
    // Review of #280: nested containers show no markers.
    for nested in [
        "> - PERSON_1 signed the agreement today.",
        "- > PERSON_1 signed the agreement today.",
        "> [!NOTE]\n> PERSON_1 signed the agreement today.",
        "- [x] PERSON_1 signed the agreement today.",
    ] {
        assert_eq!(
            preview_of(nested).unwrap().text,
            "PERSON_1 signed the agreement today.",
            "{nested}"
        );
    }
    // Review of #280: a fence inside a list item, too.
    let listed = "- ```\n  example code long enough to read as prose\n  ```\n\n\
                  PERSON_1 signed the agreement today.\n";
    assert_eq!(
        preview_of(listed).unwrap().text,
        "PERSON_1 signed the agreement today."
    );
    // Review of #280: a quoted fence ends with its quote, and a fence
    // outside the quote opens a block of its own.
    let quote_ends = "> ```\n> quoted code that is long enough as prose\n```\n\
                      This is code, not the document prose.\n```\n\n\
                      PERSON_1 signed the agreement today.\n";
    assert_eq!(
        preview_of(quote_ends).unwrap().text,
        "PERSON_1 signed the agreement today."
    );
    // Review of #280: a fence in a list item ends with the item, at a
    // sibling item or at prose after the list.
    for ended in [
        "- ~~~\n  code example that is long enough as prose\n- PERSON_1 signed the agreement today.\n",
        "- ~~~\n  code example that is long enough as prose\nPERSON_1 signed the agreement today.\n",
        "> - ~~~\n>   code example that is long enough as prose\n> - PERSON_1 signed the agreement today.\n",
        "- > ~~~\n  > code example that is long enough as prose\n- > PERSON_1 signed the agreement today.\n",
        "- Notes\n\n  ~~~\n  code example that is long enough as prose\n- PERSON_1 signed the agreement today.\n",
        "> - Notes\n>\n>   ~~~\n>   code example that is long enough as prose\n> - PERSON_1 signed the agreement today.\n",
        "- Notes\n\n  > ~~~\n  > code example that is long enough as prose\n> PERSON_1 signed the agreement today.\n",
    ] {
        assert_eq!(
            preview_of(ended).unwrap().text,
            "PERSON_1 signed the agreement today.",
            "{ended:?}"
        );
    }
    // Code indented in the item stays code, list markers included.
    let indented = "- ```\n  - looks like an item but it is code here\n  ```\n\n\
                    PERSON_1 signed the agreement today.\n";
    assert_eq!(
        preview_of(indented).unwrap().text,
        "PERSON_1 signed the agreement today."
    );
    // Review of #280: a quoted fence inside a list item closes in its quote.
    let quoted_in_list = "- > ```\n  > example code long enough to read as prose\n  > ```\n\n\
                          PERSON_1 signed the agreement today.\n";
    assert_eq!(
        preview_of(quoted_in_list).unwrap().text,
        "PERSON_1 signed the agreement today."
    );
    // An unclosed fence hides the rest.
    assert!(preview_of("```\nPERSON_1 signed the agreement today.\n").is_none());
}

#[test]
fn a_preview_hides_markdown_syntax_and_keeps_bold_and_italic() {
    let preview =
        preview_of("> **Important:** PERSON_1 must _sign_ the [agreement](https://x.test) today.")
            .unwrap();
    assert_eq!(
        preview.text,
        "Important: PERSON_1 must sign the agreement today."
    );
    assert!(!preview.text.contains("**") && !preview.text.contains("]("));
    assert_eq!(&preview.text[preview.bold[0].clone()], "Important:");
    assert_eq!(&preview.text[preview.italic[0].clone()], "sign");
    assert_eq!(&preview.text[preview.aliases[0].clone()], "PERSON_1");
}

#[test]
fn a_preview_joins_prose_into_one_paragraph_cut_at_a_word_with_an_ellipsis() {
    let sentence = "PERSON_1 and ORG_1 agree on every term below.";
    let text = [sentence; 12].join("\n\n");
    let preview = preview_of(&text).unwrap();
    assert!(preview.text.ends_with('…'));
    let body = preview.text.trim_end_matches('…');
    assert!(body.chars().count() <= PREVIEW_CHARS);
    assert!(
        [sentence; 12].join(" ").starts_with(body),
        "lines join with one space: {body}"
    );
    assert!(!body.ends_with(' ') && !body.ends_with("PERSON_"));
    // Short text ends where it ends.
    assert_eq!(preview_of(sentence).unwrap().text, sentence);
    // More prose after a full preview still shows the ellipsis.
    let long = format!("{}\n\nMore prose follows here.", "word ".repeat(60));
    assert!(preview_of(&long).unwrap().text.ends_with('…'));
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
        let map = RestoreMap::new(names());
        assert_eq!(map.known_names(&preview.text), 0, "{}", preview.text);
        assert!(!preview.text.contains("**"), "{}", preview.text);
        for part in ["Anna", "Petrova", "&#"] {
            assert!(!preview.text.contains(part), "{}", preview.text);
        }
        assert!(preview.text.contains("PERSON_1"), "{}", preview.text);
    }
}

/// #304: "N replaced" counts mentions, as the editor's Share tab does; its
/// hover breaks the distinct names down by category, each once.
#[test]
fn replaced_counts_mentions_and_its_breakdown_distinct_names() {
    let mut open = tab(
        1,
        "a.md",
        "PERSON_1 met ORG_1, then PERSON_1 left. PERSON_9 is no one's.",
        0,
    );
    // The Project lists the same person again.
    open.names
        .push(identity("PERSON_1", Category::Person, &["Anna Petrova"]));
    let row = ShelfDocument::of_tab(open).unwrap();
    assert_eq!(row.replaced_count(), 3, "an unknown token is no mention");
    assert_eq!(row.names_count(), 2);
    assert_eq!(
        row.replaced,
        [(Category::Person, 1), (Category::Organization, 1)]
    );
}

#[test]
fn the_display_title_drops_only_a_markdown_extension() {
    let mut row = ShelfDocument::of_tab(tab(1, "a.md", "PERSON_1", 0)).unwrap();
    for (title, shown) in [
        ("PERSON_1 notice.md", "PERSON_1 notice"),
        ("Notes.MARKDOWN", "Notes"),
        ("report.txt", "report.txt"),
        (".md", ".md"),
    ] {
        row.title = title.into();
        assert_eq!(row.display_title(), shown);
    }
}

/// Review of #280: an original stored with a double space is masked once
/// the preview has collapsed it.
#[test]
fn a_preview_masks_an_original_stored_with_odd_spacing() {
    let names = RestoreMap::new(vec![identity(
        "PERSON_1",
        Category::Person,
        &["Anna  Petrova", "Boris\u{a0}Ivanov"],
    )]);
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

/// Review of #280: quote or list markers written inside code are its text,
/// not a closing fence.
#[test]
fn markers_inside_code_do_not_close_its_fence() {
    for text in [
        "```\n> ```\nliteral code that is long enough to read as prose\n```\n\nPERSON_1 signed the agreement today.",
        "```\n- ```\nliteral code that is long enough to read as prose\n```\n\nPERSON_1 signed the agreement today.",
        "> ```\n> code inside a quote that is long enough as prose\n> ```\n\nPERSON_1 signed the agreement today.",
    ] {
        assert_eq!(
            preview_of(text).unwrap().text,
            "PERSON_1 signed the agreement today.",
            "{text:?}"
        );
    }
}

/// Review of #280: one long paragraph of wrapped lines, with furniture
/// among them, is cleaned in one pass rather than a cut at a time.
#[test]
fn a_long_wrapped_paragraph_previews_in_linear_time() {
    let mut text = String::new();
    for line in 0..100_000 {
        if line % 50 == 49 {
            text.push_str("12\n");
        } else {
            text.push_str("PERSON_1 signed **the** agreement with ORG_1 today\n");
        }
    }
    let started = std::time::Instant::now();
    let preview = preview_of(&text).unwrap();
    assert!(
        preview
            .text
            .starts_with("PERSON_1 signed the agreement with ORG_1 today PERSON_1"),
        "{}",
        preview.text
    );
    assert!(preview.text.ends_with('…'));
    assert!(!preview.text.contains(LINE_MARK) && !preview.text.contains("12"));
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "took {:?}",
        started.elapsed()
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

/// Review of #280: the limit holds within one line too, cut at a character
/// boundary, so a line of many thousand spans never reaches the scanner whole.
#[test]
fn a_single_huge_line_is_read_only_up_to_the_limit() {
    let mut text = String::from("PERSON_1 agrees ");
    for _ in 0..65_536 {
        text.push_str("**слово** ");
    }
    let preview = preview_of(&text).unwrap();
    assert!(
        preview.text.starts_with("PERSON_1 agrees слово"),
        "{}",
        preview.text
    );
    assert!(preview.text.ends_with('…'));
}

/// Review of #280: an initial on its own line is half a name, not page
/// furniture, so the name is still masked whole.
#[test]
fn an_initial_on_its_own_line_keeps_the_name_masked() {
    let names = RestoreMap::new(vec![identity("PERSON_2", Category::Person, &["J. Smith"])]);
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
    let text = "ill ".repeat(51) + "Anna <wbr>Petrova signed the agreement with PERSON_1 today.";
    assert!(preview_of(&text).is_none());
}

/// Review of #280: indented code is code, after headings, in quotes, with
/// tabs; an indented line running on a paragraph, or a paragraph indented
/// within its list item, is prose.
#[test]
fn indented_code_is_not_prose() {
    for code in [
        "    This literal code example must never become preview prose.\n\n",
        "\tThis literal code example must never become preview prose.\n\n",
        "# Title\n    This literal code example must never become preview prose.\n\n",
        ">     This literal code example must never become preview prose.\n\n",
        "- Notes\n# Heading\n    This literal code example must never become preview prose.\n\n",
    ] {
        let text = format!("{code}PERSON_1 signed the agreement today.\n");
        assert_eq!(
            preview_of(&text).unwrap().text,
            "PERSON_1 signed the agreement today.",
            "{code:?}"
        );
    }
    assert_eq!(
        preview_of("PERSON_1 signed the agreement\n    with ORG_1 today.\n")
            .unwrap()
            .text,
        "PERSON_1 signed the agreement with ORG_1 today."
    );
    assert_eq!(
        preview_of("- PERSON_1 signed the agreement.\n\n    ORG_1 paid the agreed fee today.\n")
            .unwrap()
            .text,
        "PERSON_1 signed the agreement. ORG_1 paid the agreed fee today."
    );
}
