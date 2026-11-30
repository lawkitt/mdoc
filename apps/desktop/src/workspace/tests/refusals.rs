//! A refused Copy for AI or shelf row names its reason and carries the one
//! step that resolves it: every refusal
//! state on desktop, and one click from each ending in copied text or the
//! open review. What may leave is still the readiness check's
//! (`workspace::tests::exits`).
use super::*;
use crate::{
    document::Inspector,
    review::CopyForAi,
    review::refusal::{Refusal, Step},
    shelf::{Readiness, ShelfKey},
};
use mdoc_pii::{Category::Person, restore::ExportedIdentity};

const TEXT: &str = "Anna Petrova wrote to Boris Ivanov about the lease.";

/// Pending autosaves, and the Project writes they start, land.
fn written(cx: &mut VisualTestContext) {
    wait(cx, 800);
    wait(cx, 800);
}

fn clipboard(cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
        (cx.read_from_clipboard())
            .and_then(|item| item.text())
            .unwrap_or_default()
    })
}

fn before(cx: &mut VisualTestContext) {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
}

/// Open `text` as `name` with `names` proposed and not applied.
fn open_proposed(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    dir: &std::path::Path,
    name: &str,
    text: &str,
    names: &[&str],
) -> Entity<DocumentView> {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let view = active(tabs, cx);
    view.update_in(cx, |view, _, cx| {
        view.pii.set_reviewing(true);
        for original in names {
            let start = text.find(original).unwrap();
            (view.pii.review_mut())
                .add_manual(text, start..start + original.len(), Person)
                .unwrap();
        }
        view.review_changed(cx);
    });
    cx.run_until_parked();
    view
}

/// The Share tab showing in `view`'s Inspector.
fn show_share(view: &Entity<DocumentView>, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| {
        if !view.replacements_open() {
            view.toggle_replacements_panel(window, cx);
        }
        view.inspector = Inspector::Share;
        cx.notify();
    });
    draw(cx);
}

/// Copy for AI as the menu and the shortcut run it: what it refused.
fn copy_for_ai(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> Option<Refusal> {
    view.update_in(cx, |view, window, cx| {
        view.copy_refusal = None;
        view.copy_for_ai(&CopyForAi, window, cx)
    });
    written(cx);
    view.read_with(cx, |view, _| view.copy_refusal.clone())
}

/// The review is open on Review.
fn reviewing(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |view, _| {
        view.replacements_open() && view.inspector == Inspector::Review
    })
}

fn person(alias: &str, original: &str) -> ExportedIdentity {
    ExportedIdentity {
        alias: alias.into(),
        previous: vec![],
        category: Person,
        custom: false,
        originals: vec![original.into()],
    }
}

/// Done when: names still proposed show "Replace 2 and copy" on the Share
/// tab before the click, and that click replaces them and copies the
/// checked text; Copy for AI from the menu refuses with the same step in
/// its notice, and the notice's click copies.
#[gpui::test]
fn pending_names_offer_replace_and_copy(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = open_proposed(
        &tabs,
        cx,
        dir.path(),
        "lease.md",
        TEXT,
        &["Anna Petrova", "Boris Ivanov"],
    );
    written(cx);
    assert_eq!(
        view.read_with(cx, |view, cx| view.copy_step(cx)),
        Some(Step::ReplaceAndCopy(2))
    );

    // From the menu: refused, with the step in the notice.
    before(cx);
    let refused = copy_for_ai(&view, cx).expect("refused");
    assert_eq!(refused.reason, "2 proposals are left to review.");
    assert_eq!(refused.step, Some(Step::ReplaceAndCopy(2)));
    assert_eq!(clipboard(cx), "before");
    draw(cx);
    assert!(cx.debug_bounds("copy-refusal-notice").is_some());
    // Another name marked since: the shown step replaces nothing and shows
    // the count now.
    view.update_in(cx, |view, _, cx| {
        let start = TEXT.find("lease").unwrap();
        (view.pii.review_mut())
            .add_manual(TEXT, start..start + "lease".len(), Person)
            .unwrap();
        view.review_changed(cx);
    });
    click_toolbar(cx, "copy-refusal-step");
    view.read_with(cx, |view, cx| {
        assert_eq!(view.editor.read(cx).text(), TEXT);
        let refusal = view.copy_refusal.clone().expect("refreshed");
        assert_eq!(refusal.step, Some(Step::ReplaceAndCopy(3)));
    });
    click_toolbar(cx, "copy-refusal-step");
    written(cx);
    let copied = clipboard(cx);
    assert!(
        copied.ends_with("PERSON_1 wrote to PERSON_2 about the PERSON_3."),
        "{copied}"
    );
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(tabs.read(cx).tabs.active(), cx));
    let document = document.unwrap();
    assert_eq!(
        vault(&tabs, cx).text_for_ai(document.as_str()).unwrap(),
        copied
    );
    view.read_with(cx, |view, _| assert!(view.copy_refusal.is_none()));

    // On the Share tab the button says it before the click.
    let other = open_proposed(
        &tabs,
        cx,
        dir.path(),
        "memo.md",
        "Clara Moss signed.",
        &["Clara Moss"],
    );
    written(cx);
    show_share(&other, cx);
    before(cx);
    assert_eq!(
        other.read_with(cx, |view, cx| view.copy_step(cx).map(Step::label)),
        Some("Replace 1 and copy".into())
    );
    click_toolbar(cx, "share-copy-for-ai");
    written(cx);
    let copied = clipboard(cx);
    assert!(copied.ends_with("PERSON_1 signed."), "{copied}");
}

/// Done when: a name the tab doesn't know but its Project does (the Vault's
/// check alone sees it) refuses with "Review", and the click opens the
/// review.
#[gpui::test]
fn a_known_name_written_out_offers_review(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let letter = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        TEXT,
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, letter);
    written(cx);
    (vault(&tabs, cx).update_project(&project, |project| {
        project.mapping.merge(&[person("PERSON_2", "Boris Ivanov")])
    }))
    .unwrap();
    let view = active(&tabs, cx);
    // The tab can't know it before the click: its button copies.
    assert_eq!(view.read_with(cx, |view, cx| view.copy_step(cx)), None);
    before(cx);
    let refused = copy_for_ai(&view, cx).expect("refused");
    assert!(
        refused
            .reason
            .starts_with("1 known name is still written out"),
        "{refused:?}"
    );
    assert_eq!(refused.step, Some(Step::Review));
    assert_eq!(clipboard(cx), "before");
    click_toolbar(cx, "copy-refusal-step");
    assert!(reviewing(&view, cx));
    view.read_with(cx, |view, _| assert!(view.copy_refusal.is_none()));
}

/// Done when: a name the review kept as written (a Keep of a name the
/// Project knows) is refused with "Review" before and after the click, never
/// a dead end; the click opens the review. The rule that a Keep refuses is
/// unchanged.
#[gpui::test]
fn a_kept_name_offers_review(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = "Павлова Марина Сергеевна работала аналитиком. Марина обратилась в суд.";
    let path = dir.path().join("claim.md");
    std::fs::write(&path, text).unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        let name = "Павлова Марина Сергеевна";
        view.pii.set_reviewing(true);
        (view.pii.review_mut())
            .ingest(
                text,
                vec![mdoc_pii::Detection {
                    range: 0..name.len(),
                    category: Person,
                    score: 1.,
                    recognizer: mdoc_pii::Recognizer::Model,
                }],
            )
            .unwrap();
        // Propagation proposes the lone first name; keep it as written, as
        // the popup's Keep does.
        let lone = (view.pii.review().variants().iter())
            .find(|variant| variant.original.as_ref() == "Марина")
            .expect("propagated first name");
        let mentions: Vec<_> = (lone.mentions.iter())
            .map(|range| (lone.id, range.clone()))
            .collect();
        view.pii.review_mut().keep_mentions(mentions);
        view.review_changed(cx);
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    written(cx);
    view.read_with(cx, |view, cx| {
        assert_eq!(view.names_not_replaced(cx), 1);
        assert_eq!(view.copy_step(cx), Some(Step::Review));
    });
    before(cx);
    let refused = copy_for_ai(&view, cx).expect("refused");
    assert!(
        refused
            .reason
            .starts_with("1 known name is still written out"),
        "{refused:?}"
    );
    assert_eq!(refused.step, Some(Step::Review));
    assert_eq!(clipboard(cx), "before");
    // Both clicks open the kept mention itself, where Replace and Not a
    // name are.
    let kept = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let text = view.editor.read(cx).text();
            let start = text.find("Марина").expect("kept as written");
            (view.shown_kept_mention(), start..start + "Марина".len())
        })
    };
    click_toolbar(cx, "copy-refusal-step");
    assert!(reviewing(&view, cx));
    let (shown, expected) = kept(cx);
    assert_eq!(shown, Some(expected));
    view.update_in(cx, |view, window, cx| {
        view.close_pii_popup(&crate::review::PiiClosePopup, window, cx)
    });
    show_share(&view, cx);
    click_toolbar(cx, "share-copy-for-ai");
    assert!(reviewing(&view, cx));
    let (shown, expected) = kept(cx);
    assert_eq!(shown, Some(expected));
    assert_eq!(clipboard(cx), "before");
}

/// Done when: a document changed since its review elsewhere refuses with
/// "Review"; a document excluded from AI says so and offers no step, as
/// desktop has no control for it.
#[gpui::test]
fn changed_since_review_offers_review_and_excluded_offers_nothing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let letter = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        TEXT,
        &[("Anna Petrova", Person)],
    );
    new_project(&tabs, cx, letter);
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(letter, cx).unwrap());
    let vault = vault(&tabs, cx);
    (vault.update_document(document.as_str(), |d| {
        d.markdown.push_str(" Clara Moss signed.")
    }))
    .unwrap();
    let view = active(&tabs, cx);
    let refused = copy_for_ai(&view, cx).expect("refused");
    assert_eq!(
        refused,
        Refusal {
            reason: "The text changed since its review.".into(),
            step: Some(Step::Review),
        }
    );
    click_toolbar(cx, "copy-refusal-step");
    assert!(reviewing(&view, cx));

    (vault.update_document(document.as_str(), |d| d.exclude_from_ai = true)).unwrap();
    let refused = copy_for_ai(&view, cx).expect("refused");
    assert_eq!(refused, Refusal::excluded());
    // With a name proposed, the Share tab offers to replace it; kept from
    // AI, the click refuses and leaves the text as it was.
    view.update_in(cx, |view, _, cx| {
        let text = view.editor.read(cx).text().to_owned();
        let start = text.find("Boris Ivanov").unwrap();
        (view.pii.review_mut())
            .add_manual(&text, start..start + "Boris Ivanov".len(), Person)
            .unwrap();
        view.review_changed(cx);
    });
    let text = view.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned());
    show_share(&view, cx);
    click_toolbar(cx, "share-copy-for-ai");
    written(cx);
    view.read_with(cx, |view, cx| {
        assert_eq!(view.editor.read(cx).text(), text);
        assert_eq!(view.copy_refusal, Some(Refusal::excluded()));
    });
    draw(cx);
    assert!(cx.debug_bounds("copy-refusal-notice").is_some());
    assert!(cx.debug_bounds("copy-refusal-step").is_none());
}

/// Done when: a document never scanned shows "Find names" on the Share tab
/// and in the notice, and the click opens the review on its scan.
#[gpui::test]
fn a_document_never_scanned_offers_find_names(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let path = dir.path().join("lease.md");
    std::fs::write(&path, TEXT).unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let view = active(&tabs, cx);
    assert_eq!(
        view.read_with(cx, |view, cx| view.copy_step(cx)),
        Some(Step::FindNames)
    );
    let refused = copy_for_ai(&view, cx).expect("refused");
    assert_eq!(refused.reason, "Its names haven't been found yet.");
    assert_eq!(refused.step, Some(Step::FindNames));
    show_share(&view, cx);
    click_toolbar(cx, "share-copy-for-ai");
    assert!(reviewing(&view, cx));
    assert!(
        view.read_with(cx, |view, _| view.scan_asked()),
        "a scan starts"
    );
}

/// Done when: shelf rows that are not Ready carry their step: "Replace 1
/// and copy" on an open tab ends in copied text, "Review" on a stored
/// document opens its review, "Find names" on one never scanned opens it
/// on its scan; scanned with no review, as a move leaves it, reads "Moved ·
/// open it to share" (#1292); and Copy for AI (a click or ⌘C) on such a
/// row says why and focuses its step.
#[gpui::test]
fn shelf_rows_that_are_not_ready_carry_their_step(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let letter = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        TEXT,
        &[("Anna Petrova", Person)],
    );
    let project = new_project(&tabs, cx, letter);
    written(cx);
    let letter_document = cx.update(|_, cx| tabs.read(cx).tab_document(letter, cx).unwrap());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(letter, window, cx));
    cx.run_until_parked();
    let vault = vault(&tabs, cx);
    // Stored and never saved Ready: never scanned, and scanned with no
    // review, as a move leaves a document.
    let new = |title: &str| mdoc_vault::NewDocument {
        project: Some(project.clone()),
        title: title.into(),
        source_kind: mdoc_vault::SourceKind::Text,
        origin: mdoc_vault::DocumentOrigin::Ordinary,
        markdown: "PERSON_1 asked for a reply.".into(),
    };
    let unscanned = vault.create_document(new("Unscanned")).unwrap().id;
    let scanned = vault.create_document(new("Scanned")).unwrap().id;
    (vault.update_document(&scanned, |d| d.scanned = true)).unwrap();
    // An open tab moved in, the Project's name proposed; its own name
    // joins the Project, so the stored letter holds it as written.
    let memo = open_applied(
        &tabs,
        cx,
        dir.path(),
        "memo.md",
        "Boris Ivanov signed for Anna Petrova.",
        &[("Boris Ivanov", Person)],
    );
    move_tab(&tabs, cx, memo, Some(&project));
    written(cx);
    let note = memo;

    let shelf = open_shelf(cx);
    let rows = shelf
        .read_with(cx, |view, cx| view.content(cx).documents)
        .unwrap();
    let at = |key: ShelfKey| rows.iter().position(|row| row.key == key).unwrap();
    let id = |id: &str| ShelfKey::Document(mdoc_store::document_id::VaultId::parse(id).unwrap());
    let letter_row = at(ShelfKey::Document(letter_document.clone()));
    let unscanned_row = at(id(&unscanned));
    let scanned_row = at(id(&scanned));
    let note_row = at(ShelfKey::Tab(note));
    assert_eq!(rows[letter_row].readiness, Readiness::NamesNotReplaced(1));
    assert_eq!(rows[letter_row].step(), Some(Step::Review));
    assert_eq!(rows[unscanned_row].state(), "Names not looked for yet");
    assert_eq!(rows[unscanned_row].step(), Some(Step::FindNames));
    assert_eq!(rows[scanned_row].state(), "Moved · open it to share");
    assert_eq!(rows[scanned_row].step(), Some(Step::Review));
    let left = rows[note_row].readiness;
    assert!(matches!(left, Readiness::LeftToReview(_)), "{left:?}");
    let Some(Step::ReplaceAndCopy(n)) = rows[note_row].step() else {
        panic!("{:?}", rows[note_row].step());
    };

    // Copy for AI on a row that is not Ready says why and hands nothing out.
    before(cx);
    shelf
        .update(cx, |view, window, cx| view.copy(letter_row, window, cx))
        .unwrap();
    shelf
        .read_with(cx, |view, cx| {
            assert_eq!(view.refused(cx), Some(letter_row));
            assert_eq!(view.copied(cx), None);
        })
        .unwrap();
    assert_eq!(clipboard(cx), "before");

    // "Replace N and copy" on the open tab: replaced, then copied.
    shelf
        .update(cx, |view, window, cx| {
            view.run_step(note_row, Step::ReplaceAndCopy(n), window, cx)
        })
        .unwrap();
    written(cx);
    let copied = clipboard(cx);
    let memo_document = cx.update(|_, cx| tabs.read(cx).tab_document(note, cx).unwrap());
    assert_eq!(vault.text_for_ai(memo_document.as_str()).unwrap(), copied);
    assert!(
        !copied.contains("Anna") && !copied.contains("Boris"),
        "{copied}"
    );

    // "Review" on a stored document: it opens with its review showing.
    let shelf = open_shelf(cx);
    let index = shelf
        .read_with(cx, |view, cx| {
            let documents = view.content(cx).documents;
            let key = ShelfKey::Document(letter_document.clone());
            documents.iter().position(|row| row.key == key).unwrap()
        })
        .unwrap();
    shelf
        .update(cx, |view, window, cx| {
            view.run_step(index, Step::Review, window, cx)
        })
        .unwrap();
    written(cx);
    let view = active(&tabs, cx);
    let shown = cx.update(|_, cx| tabs.read(cx).tab_document(tabs.read(cx).tabs.active(), cx));
    assert_eq!(shown.as_ref(), Some(&letter_document));
    assert!(reviewing(&view, cx));

    // "Find names" on one never scanned: it opens on its scan.
    let shelf = open_shelf(cx);
    let index = shelf
        .read_with(cx, |view, cx| {
            let documents = view.content(cx).documents;
            documents
                .iter()
                .position(|row| row.key == id(&unscanned))
                .unwrap()
        })
        .unwrap();
    shelf
        .update(cx, |view, window, cx| {
            view.run_step(index, Step::FindNames, window, cx)
        })
        .unwrap();
    written(cx);
    let view = active(&tabs, cx);
    let shown = cx.update(|_, cx| tabs.read(cx).tab_document(tabs.read(cx).tabs.active(), cx));
    assert_eq!(shown.map(|d| d.as_str().to_owned()), Some(unscanned));
    assert!(reviewing(&view, cx));
    // Its alias relinks as applied on opening: that is no scan.
    assert!(
        view.read_with(cx, |view, _| view.scan_asked()),
        "a scan starts"
    );

    // A row listed ready that is gone by its Copy for AI says so too.
    let shelf = open_shelf(cx);
    let (index, ready) = shelf
        .read_with(cx, |view, cx| {
            let documents = view.content(cx).documents;
            let at = (documents.iter())
                .position(|row| row.key == ShelfKey::Tab(note))
                .unwrap();
            (at, documents[at].readiness)
        })
        .unwrap();
    assert_eq!(ready, Readiness::Ready);
    let memo_document = cx.update(|_, cx| tabs.read(cx).tab_document(note, cx).unwrap());
    (vault.update_document(memo_document.as_str(), |d| d.exclude_from_ai = true)).unwrap();
    before(cx);
    shelf
        .update(cx, |view, window, cx| view.copy(index, window, cx))
        .unwrap();
    shelf
        .read_with(cx, |view, cx| {
            assert_eq!(view.refused(cx), Some(index));
            assert_eq!(view.copied(cx), None);
        })
        .unwrap();
    assert_eq!(clipboard(cx), "before");
}

/// Done when: Copy for AI by key on a shelf row that is not ready (⌘C on
/// macOS runs this action) copies nothing, focuses the row's step, and
/// Enter on it replaces the names and copies the checked text.
#[gpui::test]
fn the_shelf_keys_reach_a_refused_rows_step(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    cx.update(|_, cx| crate::shelf::shelf_ui::bind_keys(cx));
    open_proposed(&tabs, cx, dir.path(), "lease.md", TEXT, &["Anna Petrova"]);
    // Listed: one alias applied, one name still proposed.
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    view.update_in(cx, |view, _, cx| {
        let start = TEXT.find("Boris Ivanov").unwrap();
        let text = view.editor.read(cx).text().to_owned();
        let start = text.find("Boris Ivanov").unwrap_or(start);
        (view.pii.review_mut())
            .add_manual(&text, start..start + "Boris Ivanov".len(), Person)
            .unwrap();
        view.review_changed(cx);
    });
    written(cx);
    let shelf = open_shelf(cx);
    let mut shelf_cx = VisualTestContext::from_window(shelf.into(), cx);
    let row = shelf
        .read_with(&shelf_cx, |view, cx| view.content(cx).documents[0].clone())
        .unwrap();
    assert_eq!(row.step(), Some(Step::ReplaceAndCopy(1)));
    shelf_cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
    shelf_cx.dispatch_action(crate::shelf::shelf_ui::ShelfCopyForAi);
    let focused = shelf
        .update(&mut shelf_cx, |view, window, cx| {
            assert_eq!(view.refused(cx), Some(0));
            view.rows().read(cx).step_focused(0, window)
        })
        .unwrap();
    assert!(focused, "focus moves to the step");
    assert_eq!(clipboard(&mut shelf_cx), "before");
    // Enter on the focused step; the shelf closes as mdoc runs it.
    shelf_cx.update(|window, cx| {
        use gpui::InputEvent;
        let keystroke = gpui::Keystroke::parse("enter").unwrap();
        let down = gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        };
        window.dispatch_event(down.to_platform_input(), cx);
        window.dispatch_event(gpui::KeyUpEvent { keystroke }.to_platform_input(), cx);
    });
    written(cx);
    let copied = clipboard(cx);
    assert!(
        copied.ends_with("PERSON_1 wrote to PERSON_2 about the lease."),
        "{copied}"
    );
}

/// Mark `word` by hand in `view`, as Ctrl+Alt+P on its selection does.
fn mark_by_hand(view: &Entity<DocumentView>, cx: &mut VisualTestContext, word: &str) {
    view.update_in(cx, |view, window, cx| {
        let start = view.editor.read(cx).text().find(word).unwrap();
        view.editor.update(cx, |editor, cx| {
            editor.set_selection(start..start + word.len(), cx)
        });
        view.add_pii_candidate(&crate::review::PiiAddCandidate, window, cx);
    });
    draw(cx);
}

fn cancel_mark(cx: &mut VisualTestContext) {
    click_toolbar(cx, "direct-cancel-addition");
}

/// What the editor's count and Copy for AI say of `view`: names left as
/// written, the refusal and the text copied.
fn leaves(
    view: &Entity<DocumentView>,
    cx: &mut VisualTestContext,
) -> (usize, Option<String>, String) {
    written(cx);
    before(cx);
    let refused = copy_for_ai(view, cx).map(|refusal| refusal.reason);
    let left = view.read_with(cx, |view, cx| view.names_not_replaced(cx));
    (left, refused, clipboard(cx))
}

/// The document tab `id` shows, closed and opened again.
fn reopened(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, id: u64) -> Entity<DocumentView> {
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(id, cx).unwrap());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(id, window, cx));
    written(cx);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(document, window, cx)
    });
    cx.run_until_parked();
    written(cx);
    active(tabs, cx)
}

/// #1451: Cancel on a name marked by hand leaves its word as it was, whether
/// or not the mark was applied or saved meanwhile: not known, not counted,
/// not refused, also once the document is reopened. Redo knows it again.
#[gpui::test]
fn a_cancelled_mark_leaves_no_known_name(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let cases = [(false, false), (true, false), (true, true)];
    for (n, (saved, applied)) in cases.into_iter().enumerate() {
        let id = open_applied(
            &tabs,
            cx,
            dir.path(),
            &format!("letter-{n}.md"),
            TEXT,
            &[("Anna Petrova", Person), ("Boris Ivanov", Person)],
        );
        let view = active(&tabs, cx);
        written(cx);
        mark_by_hand(&view, cx, "lease");
        assert_eq!(view.read_with(cx, |v, _| v.pii.review().remaining()), 1);
        if applied {
            cx.dispatch_action(crate::review::PiiConfirm);
            view.read_with(cx, |v, cx| {
                assert!(!v.editor.read(cx).text().contains("lease"))
            });
        }
        if saved {
            written(cx);
        }
        cancel_mark(cx);
        let expected = "PERSON_1 wrote to PERSON_2 about the lease.";
        let (left, refused, copied) = leaves(&view, cx);
        assert_eq!((left, refused), (0, None), "{n}");
        assert!(copied.ends_with(expected), "{n}: {copied}");
        // The category is picked anew, not the cancelled mark's.
        view.read_with(cx, |v, _| {
            assert_eq!(v.pii.review().proposed_wording_category("lease"), None)
        });

        view.update_in(cx, |view, window, cx| {
            window.focus(&view.editor.read(cx).focus_handle(cx), cx);
        });
        cx.dispatch_action(mdoc_editor::Redo);
        let (_, refused, copied) = leaves(&view, cx);
        assert_eq!(refused.as_deref(), Some("1 proposal is left to review."));
        assert_eq!(copied, "before");
        cx.dispatch_action(mdoc_editor::Undo);
        written(cx);

        let view = reopened(&tabs, cx, id);
        let (left, refused, copied) = leaves(&view, cx);
        assert_eq!((left, refused), (0, None), "{n}, reopened");
        assert!(copied.ends_with(expected), "{n}, reopened: {copied}");
    }
}

/// #1451: an Unfiled document an earlier build saved in the bad state, its
/// mapping still holding the word, comes right at its next save.
#[gpui::test]
fn a_cancelled_mark_saved_by_an_earlier_build_clears(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        TEXT,
        &[("Anna Petrova", Person), ("Boris Ivanov", Person)],
    );
    let view = active(&tabs, cx);
    written(cx);
    mark_by_hand(&view, cx, "lease");
    written(cx);
    cancel_mark(cx);
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(id, cx).unwrap());
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(id, window, cx));
    written(cx);
    let vault = vault(&tabs, cx);
    // As that build left it: nothing left off, not Ready.
    vault
        .update_document(document.as_str(), |d| {
            assert!(!d.mapping.not_names.is_empty());
            d.mapping.not_names.clear();
            d.set_ready(false);
        })
        .unwrap();
    assert!(vault.text_for_ai(document.as_str()).is_err());
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(document.clone(), window, cx)
    });
    cx.run_until_parked();
    let view = active(&tabs, cx);
    let (left, refused, copied) = leaves(&view, cx);
    assert_eq!((left, refused), (0, None));
    assert!(copied.ends_with("about the lease."), "{copied}");
}

/// Guard of #1451: Cancel on a mark of a name the user kept changes
/// nothing: it stays kept, known and refused.
#[gpui::test]
fn a_cancelled_mark_of_a_kept_name_still_refuses(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    open_applied(
        &tabs,
        cx,
        dir.path(),
        "kept.md",
        TEXT,
        &[("Anna Petrova", Person)],
    );
    let view = active(&tabs, cx);
    mark_by_hand(&view, cx, "Boris Ivanov");
    key(cx, "escape");
    view.update(cx, |view, cx| {
        let variant = (view.pii.review().variants().iter())
            .find(|v| &*v.original == "Boris Ivanov")
            .unwrap()
            .id;
        view.pii.review_mut().keep(variant, None);
        view.review_changed(cx);
    });
    cx.run_until_parked();
    mark_by_hand(&view, cx, "Boris Ivanov");
    written(cx);
    cancel_mark(cx);
    let (left, refused, copied) = leaves(&view, cx);
    assert_eq!((left, copied.as_str()), (1, "before"));
    assert!(refused.is_some());
}

/// Guard of #1451: a mark saved into a Project, which another document
/// there knows by now, stays the Project's name when it is cancelled.
#[gpui::test]
fn a_cancelled_mark_another_document_knows_stays_the_projects(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let other = open_applied(
        &tabs,
        cx,
        dir.path(),
        "other.md",
        "Clara Moss read the lease.",
        &[("Clara Moss", Person)],
    );
    let project = new_project(&tabs, cx, other);
    let other = active(&tabs, cx);
    let letter = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        TEXT,
        &[("Anna Petrova", Person), ("Boris Ivanov", Person)],
    );
    move_tab(&tabs, cx, letter, Some(&project));
    written(cx);
    let view = active(&tabs, cx);
    mark_by_hand(&view, cx, "lease");
    written(cx);
    // Closing its popup accepts it; Undo takes it back after.
    cx.dispatch_action(crate::review::PiiClosePopup);
    written(cx);
    assert_eq!(other.read_with(cx, |v, _| v.pii.review().remaining()), 1);
    cx.dispatch_action(mdoc_editor::Undo);
    written(cx);
    let (left, refused, copied) = leaves(&view, cx);
    assert_eq!((left, copied.as_str()), (1, "before"));
    assert!(refused.is_some());
    assert_eq!(other.read_with(cx, |v, _| v.pii.review().remaining()), 1);
    let stored = vault(&tabs, cx).project(&project).unwrap();
    assert!(
        (stored.mapping.exported().iter())
            .any(|name| name.originals.iter().any(|o| &**o == "lease"))
    );
}

/// Mark `word` by hand in `category`, as a pick in the pill's menu does.
fn mark_as(
    view: &Entity<DocumentView>,
    cx: &mut VisualTestContext,
    word: &str,
    category: mdoc_pii::Category,
) {
    view.update_in(cx, |view, window, cx| {
        let start = view.editor.read(cx).text().find(word).unwrap();
        view.editor.update(cx, |editor, cx| {
            editor.set_selection(start..start + word.len(), cx)
        });
        view.add_manual_candidate(Some(category), window, cx);
    });
    draw(cx);
}

/// Codex on #1465: a person a scan finds while marked as an organization is
/// the scan's person once the mark is undone, and the inflected surname
/// elsewhere never leaves as written.
#[gpui::test]
fn undoing_a_mark_keeps_the_person_a_scan_found(cx: &mut TestAppContext) {
    const FULL: &str = "Павлова Марина Сергеевна";
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = format!("Anna Petrova и {FULL} пришли. Позже Павлову ждали.");
    open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        &text,
        &[("Anna Petrova", Person)],
    );
    let view = active(&tabs, cx);
    mark_as(&view, cx, FULL, mdoc_pii::Category::Organization);
    view.update(cx, |view, cx| {
        let text = view.editor.read(cx).text().to_owned();
        let start = text.find(FULL).unwrap();
        let found = vec![mdoc_pii::Detection {
            range: start..start + FULL.len(),
            category: Person,
            score: 0.9,
            recognizer: mdoc_pii::Recognizer::Model,
        }];
        view.pii.review_mut().ingest(&text, found).unwrap();
        view.review_changed(cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let marked = (view.pii.review().variants().iter())
            .find(|v| &*v.original == FULL)
            .unwrap();
        assert_eq!(marked.category, mdoc_pii::Category::Organization);
    });
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.editor.read(cx).focus_handle(cx), cx);
    });
    cx.dispatch_action(mdoc_editor::Undo);
    written(cx);
    view.read_with(cx, |view, _| {
        let review = view.pii.review();
        let pending: Vec<_> = (review.candidates().iter())
            .map(|c| review.variant(c.variant).unwrap())
            .map(|v| (v.original.to_string(), v.category, v.replacement.clone()))
            .collect();
        assert_eq!(
            pending,
            [FULL, "Павлову"].map(|w| (w.to_string(), Person, "PERSON_2".to_string()))
        );
    });
    // Redo is the mark again, and Undo the scan's.
    cx.dispatch_action(mdoc_editor::Redo);
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let review = view.pii.review();
        let marked = review.variant(review.candidates()[0].variant).unwrap();
        assert_eq!(marked.category, mdoc_pii::Category::Organization);
    });
    cx.dispatch_action(mdoc_editor::Undo);
    cx.run_until_parked();
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    let (left, refused, copied) = leaves(&view, cx);
    assert_eq!((left, refused), (0, None));
    assert!(
        copied.ends_with("PERSON_1 и PERSON_2 пришли. Позже PERSON_2 ждали."),
        "{copied}"
    );
}

/// Codex on #1465: a second mark of a word, in another category, and its
/// Cancel bring no name back that the first one saved.
#[gpui::test]
fn a_second_cancelled_mark_brings_the_first_back_no_more(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        TEXT,
        &[("Anna Petrova", Person), ("Boris Ivanov", Person)],
    );
    let view = active(&tabs, cx);
    written(cx);
    mark_as(&view, cx, "lease", Person);
    written(cx);
    cancel_mark(cx);
    written(cx);
    mark_as(&view, cx, "lease", mdoc_pii::Category::Organization);
    cancel_mark(cx);
    let (left, refused, _) = leaves(&view, cx);
    assert_eq!((left, refused), (0, None));
    // Saved between, and reopened, it stays so.
    mark_as(&view, cx, "lease", mdoc_pii::Category::Organization);
    written(cx);
    cancel_mark(cx);
    let (left, refused, _) = leaves(&view, cx);
    assert_eq!((left, refused), (0, None));
    let view = reopened(&tabs, cx, id);
    let (left, refused, copied) = leaves(&view, cx);
    assert_eq!((left, refused), (0, None));
    assert!(copied.ends_with("about the lease."), "{copied}");
}

/// Codex on #1465: a mark taken back keeps only its own wording in the
/// mapping: Not a name on another of the same alias still removes that one.
#[gpui::test]
fn a_cancelled_mark_leaves_not_a_name_of_another_wording_alone(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let id = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        "Anna Petrova of ACME met acme.",
        &[("Anna Petrova", Person)],
    );
    let view = active(&tabs, cx);
    mark_as(&view, cx, "ACME", mdoc_pii::Category::Organization);
    written(cx);
    mark_as(&view, cx, "acme", mdoc_pii::Category::Organization);
    written(cx);
    cancel_mark(cx);
    view.update(cx, |view, cx| {
        let review = view.pii.review_mut();
        let mentions: Vec<_> = (review.candidates().iter())
            .map(|c| (c.variant, c.range.clone()))
            .collect();
        assert_eq!(mentions.len(), 1);
        review.not_a_name_mentions(mentions, &Default::default());
        view.review_changed(cx);
        view.save_now(cx);
    });
    written(cx);
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(id, cx).unwrap());
    let stored = vault(&tabs, cx).document(document.as_str()).unwrap();
    let wordings: Vec<_> = (stored.mapping.identities.iter())
        .flat_map(|i| i.originals.clone())
        .collect();
    assert_eq!(wordings, ["Anna Petrova", "acme"]);
}

/// Codex on #1465: a word whose mark was taken back before any save is
/// proposed when another member gives it to the Project, under the alias
/// the mark had here.
#[gpui::test]
fn a_members_name_is_proposed_where_its_mark_was_cancelled(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let other = open_applied(
        &tabs,
        cx,
        dir.path(),
        "other.md",
        "Clara Moss read the lease.",
        &[("Clara Moss", Person)],
    );
    let project = new_project(&tabs, cx, other);
    let letter = open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        TEXT,
        &[("Anna Petrova", Person), ("Boris Ivanov", Person)],
    );
    move_tab(&tabs, cx, letter, Some(&project));
    written(cx);
    let view = active(&tabs, cx);
    mark_as(&view, cx, "lease", Person);
    cancel_mark(cx);
    written(cx);
    let (left, refused, _) = leaves(&view, cx);
    assert_eq!((left, refused), (0, None));

    tabs.update_in(cx, |tabs, window, cx| tabs.activate(other, window, cx));
    cx.run_until_parked();
    let member = active(&tabs, cx);
    mark_as(&member, cx, "lease", Person);
    let alias = member.read_with(cx, |v, _| {
        let review = v.pii.review();
        (review.variant(review.candidates()[0].variant))
            .map(|v| v.replacement.clone())
            .unwrap()
    });
    assert!(
        view.read_with(cx, |v, _| v
            .pii
            .review()
            .identity_by_alias(&alias)
            .is_some()),
        "{alias}: the same next alias"
    );
    cx.dispatch_action(crate::review::PiiClosePopup);
    written(cx);
    view.read_with(cx, |v, _| assert_eq!(v.pii.review().remaining(), 1));
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(letter, window, cx));
    let (_, refused, copied) = leaves(&view, cx);
    assert_eq!(copied, "before");
    assert_eq!(refused.as_deref(), Some("1 proposal is left to review."));
}

/// A Project with two members whose text has "lease": the tabs of "other"
/// and, showing, "letter", and the Project's id.
fn two_members(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    dir: &std::path::Path,
) -> (u64, u64, String) {
    cx.simulate_resize(size(px(1400.), px(850.)));
    let other = open_applied(
        tabs,
        cx,
        dir,
        "other.md",
        "Clara Moss read the lease.",
        &[("Clara Moss", Person)],
    );
    let project = new_project(tabs, cx, other);
    let letter = open_applied(
        tabs,
        cx,
        dir,
        "letter.md",
        TEXT,
        &[("Anna Petrova", Person), ("Boris Ivanov", Person)],
    );
    move_tab(tabs, cx, letter, Some(&project));
    written(cx);
    (other, letter, project)
}

/// The wordings `project` knows, in the window and as stored, with those on
/// its Always list.
fn project_wordings(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    project: &str,
) -> Vec<String> {
    let of = |project: &mdoc_vault::Project| {
        let mut names: Vec<_> = (project.mapping.identities.iter())
            .flat_map(|i| i.originals.clone())
            .collect();
        if project.lists.always_for("lease").is_some() {
            names.push("always: lease".into());
        }
        names.sort();
        names
    };
    let stored = of(&vault(tabs, cx).project(project).unwrap());
    let shown = of(&super::project(tabs, cx, project));
    assert_eq!(stored, shown, "the window's Project is the stored one");
    stored
}

const NAMES: [&str; 3] = ["Anna Petrova", "Boris Ivanov", "Clara Moss"];
const WITH_LEASE: [&str; 5] = [
    "Anna Petrova",
    "Boris Ivanov",
    "Clara Moss",
    "always: lease",
    "lease",
];

fn left_to_review(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, id: u64) -> usize {
    tabs.read_with(cx, |tabs, cx| {
        let view = tabs.tabs.get(id).unwrap().view().unwrap();
        view.read(cx).pii.review().remaining()
    })
}

/// #1451, option b: while a mark's popup is open its Project does not know
/// it, the document saves as ever and may not leave; Cancel leaves nothing.
#[gpui::test]
fn an_undecided_mark_stays_out_of_its_project(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let (other, letter, project) = two_members(&tabs, cx, dir.path());
    let view = active(&tabs, cx);
    mark_as(&view, cx, "lease", Person);
    written(cx);
    wait(cx, 5000);
    assert_eq!(project_wordings(&tabs, cx, &project), NAMES);
    assert_eq!(left_to_review(&tabs, cx, other), 0);
    // Saved with its proposal, and not Ready.
    let document = cx.update(|_, cx| tabs.read(cx).tab_document(letter, cx).unwrap());
    let stored = vault(&tabs, cx).document(document.as_str()).unwrap();
    assert_eq!(stored.counts.unwrap().proposed, 1);
    assert!(stored.review.is_some() && stored.ready_fingerprint.is_none());
    assert!(
        vault(&tabs, cx).text_for_ai(document.as_str()).is_err(),
        "what the shelf, Share and the Ask card hand out"
    );
    let (_, refused, copied) = leaves(&view, cx);
    assert_eq!(copied, "before");
    assert_eq!(refused.as_deref(), Some("1 proposal is left to review."));
    // Another member still copies, as the Project knows no "lease".
    let member = tabs.read_with(cx, |tabs, _| {
        tabs.tabs.get(other).unwrap().view().unwrap().clone()
    });
    let (left, refused, copied) = leaves(&member, cx);
    assert_eq!((left, refused), (0, None));
    assert!(copied.ends_with("read the lease."), "{copied}");

    cancel_mark(cx);
    let (left, refused, copied) = leaves(&view, cx);
    assert_eq!((left, refused), (0, None));
    assert!(copied.ends_with("about the lease."), "{copied}");
    assert_eq!(project_wordings(&tabs, cx, &project), NAMES);
    assert_eq!(left_to_review(&tabs, cx, other), 0);
}

/// #1451, option b: a mark applied in its popup, which stays open, is the
/// Project's name, as before.
#[gpui::test]
fn an_applied_mark_reaches_its_project(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let (other, _, project) = two_members(&tabs, cx, dir.path());
    let view = active(&tabs, cx);
    mark_as(&view, cx, "lease", Person);
    written(cx);
    cx.dispatch_action(crate::review::PiiConfirm);
    written(cx);
    assert_eq!(project_wordings(&tabs, cx, &project), WITH_LEASE);
    assert_eq!(left_to_review(&tabs, cx, other), 1);
}

/// #1451, option b: a popup closed gives the Project its mark, as before.
#[gpui::test]
fn a_closed_popups_mark_reaches_its_project(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let (other, _, project) = two_members(&tabs, cx, dir.path());
    let view = active(&tabs, cx);
    mark_as(&view, cx, "lease", Person);
    written(cx);
    assert_eq!(project_wordings(&tabs, cx, &project), NAMES);
    cx.dispatch_action(crate::review::PiiClosePopup);
    // Until it is folded, the Project's other documents wait too.
    tabs.read_with(cx, |tabs, cx| assert!(tabs.project_unwritten(&project, cx)));
    written(cx);
    assert_eq!(project_wordings(&tabs, cx, &project), WITH_LEASE);
    assert_eq!(left_to_review(&tabs, cx, other), 1);
}

/// #1451, option b: closing the document with the popup open accepts the
/// mark, as closing the popup does.
#[gpui::test]
fn a_mark_left_undecided_by_a_close_is_its_projects(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let (other, letter, project) = two_members(&tabs, cx, dir.path());
    let view = active(&tabs, cx);
    mark_as(&view, cx, "lease", Person);
    written(cx);
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(letter, window, cx));
    written(cx);
    assert_eq!(project_wordings(&tabs, cx, &project), WITH_LEASE);
    assert_eq!(left_to_review(&tabs, cx, other), 1);
}

/// #1451, option b: so does quitting with the popup open.
#[gpui::test]
fn a_mark_left_undecided_by_a_quit_is_its_projects(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let (_, _, project) = two_members(&tabs, cx, dir.path());
    let view = active(&tabs, cx);
    mark_as(&view, cx, "lease", Person);
    written(cx);
    assert_eq!(project_wordings(&tabs, cx, &project), NAMES);
    let vault = vault(&tabs, cx);
    cx.dispatch_action(Quit);
    cx.run_until_parked();
    assert!(cx.cx.read(|cx| cx.windows().is_empty()));
    let stored = vault.project(&project).unwrap();
    assert!((stored.mapping.identities.iter()).any(|i| i.originals.iter().any(|o| o == "lease")));
}

/// #1451, option b: after a crash with the popup open the mark is a
/// proposal in its document, never replaced or ready, and becomes the
/// Project's name once the document opens.
#[gpui::test]
fn a_mark_left_undecided_by_a_crash_is_a_proposal(cx: &mut TestAppContext) {
    fn copy(from: &std::path::Path, to: &std::path::Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap().flatten() {
            let to = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy(&entry.path(), &to);
            } else if !entry.file_name().to_string_lossy().contains("lock") {
                std::fs::copy(entry.path(), to).unwrap();
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let crashed = tempfile::tempdir().unwrap();
    let (document, project) = {
        let (tabs, cx) = boot(cx, Session::default());
        let (_, letter, project) = two_members(&tabs, cx, dir.path());
        let view = active(&tabs, cx);
        mark_as(&view, cx, "lease", Person);
        written(cx);
        copy(vault(&tabs, cx).root(), crashed.path());
        let document = cx.update(|_, cx| tabs.read(cx).tab_document(letter, cx).unwrap());
        (document, project)
    };
    let (tabs, cx) = boot_on_vault(cx, Session::default(), crashed.path());
    cx.run_until_parked();
    assert!(vault(&tabs, cx).text_for_ai(document.as_str()).is_err());
    assert_eq!(project_wordings(&tabs, cx, &project), NAMES);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(document.clone(), window, cx)
    });
    cx.run_until_parked();
    written(cx);
    let view = active(&tabs, cx);
    view.read_with(cx, |view, cx| {
        assert_eq!(view.pii.review().remaining(), 1);
        assert!(view.editor.read(cx).text().ends_with("about the lease."));
    });
    let names = project_wordings(&tabs, cx, &project);
    assert!(names.contains(&"lease".to_string()), "{names:?}");
    let (_, refused, copied) = leaves(&view, cx);
    assert_eq!(copied, "before");
    assert_eq!(refused.as_deref(), Some("1 proposal is left to review."));
}

/// Guard of #1451, option b: names a document gained just before the mark
/// still reach its Project while the popup is open, and a name the Project
/// knew stays known, marked again or not.
#[gpui::test]
fn an_undecided_mark_holds_no_other_name_back(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let (other, letter, project) = two_members(&tabs, cx, dir.path());
    let view = active(&tabs, cx);
    mark_as(&view, cx, "wrote", Person);
    cx.dispatch_action(crate::review::PiiConfirm);
    cx.run_until_parked();
    mark_as(&view, cx, "lease", Person);
    written(cx);
    let names = project_wordings(&tabs, cx, &project);
    assert!(names.contains(&"wrote".to_string()), "{names:?}");
    assert!(!names.contains(&"lease".to_string()), "{names:?}");
    cx.dispatch_action(crate::review::PiiClosePopup);
    written(cx);

    // Known by now: marked again in the other member and cancelled, it
    // stays everyone's.
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(other, window, cx));
    cx.run_until_parked();
    let member = active(&tabs, cx);
    mark_as(&member, cx, "lease", Person);
    written(cx);
    cancel_mark(cx);
    written(cx);
    let names = project_wordings(&tabs, cx, &project);
    assert!(names.contains(&"lease".to_string()), "{names:?}");
    assert_eq!(left_to_review(&tabs, cx, other), 1);
    assert_eq!(left_to_review(&tabs, cx, letter), 1);
}
