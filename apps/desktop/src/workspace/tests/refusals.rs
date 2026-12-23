//! Refusals in the editor: a kept name leaves as written, and marks by
//! hand taken back, undone or redone leave no name behind and bring none
//! back. What may leave is still the readiness check's
//! (`workspace::tests::exits`).
use super::*;
use crate::{review::CopyForAi, review::refusal::Refusal};
use mdoc_pii::Category::Person;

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

/// Copy for AI as the menu and the shortcut run it: what it refused.
fn copy_for_ai(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> Option<Refusal> {
    view.update_in(cx, |view, window, cx| {
        view.copy_refusal = None;
        view.copy_for_ai(&CopyForAi, window, cx)
    });
    written(cx);
    view.read_with(cx, |view, _| view.copy_refusal.clone())
}

const CLAIM: &str = "Павлова Марина Сергеевна работала аналитиком. Марина обратилась в суд.";

/// A new Unfiled document holding [`CLAIM`], its full name replaced and the
/// lone first name kept as written, as the popup's Keep does.
fn kept_claim(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    dir: &std::path::Path,
) -> Entity<DocumentView> {
    let path = dir.join("claim.md");
    std::fs::write(&path, CLAIM).unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let view = active(tabs, cx);
    view.update_in(cx, |view, window, cx| {
        let name = "Павлова Марина Сергеевна";
        view.pii.set_reviewing(true);
        (view.pii.review_mut())
            .ingest(
                CLAIM,
                vec![mdoc_pii::Detection {
                    range: 0..name.len(),
                    category: Person,
                    score: 1.,
                    recognizer: mdoc_pii::Recognizer::Model,
                }],
            )
            .unwrap();
        // Propagation proposes the lone first name.
        let lone = (view.pii.review().variants().iter())
            .find(|variant| variant.original.as_ref() == "Марина")
            .expect("propagated first name");
        let mentions: Vec<_> = (lone.mentions.iter())
            .map(|range| (lone.id, range.clone()))
            .collect();
        view.pii.review_mut().keep_mentions(mentions);
        // The finds stand for a scan's (#1821).
        (view.pii).add_scan(mdoc_store::settings::PiiConfig::default());
        view.review_changed(cx);
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    written(cx);
    view
}

/// Done when: a name the review kept as written leaves as written: an
/// Unfiled document with a Keep is Ready, and Copy for AI copies the kept
/// wording with every name replaced (names-saved.md; the maintainer,
/// 2026-12-17).
#[gpui::test]
fn a_kept_name_copies_as_written(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = kept_claim(&tabs, cx, dir.path());
    before(cx);
    assert_eq!(copy_for_ai(&view, cx), None);
    let copied = clipboard(cx);
    assert!(
        copied.ends_with("PERSON_1 работала аналитиком. Марина обратилась в суд."),
        "{copied}"
    );
}

/// Done when: a reply naming the kept name since takes the Keep back no
/// more (#1429): the Unfiled keeper still copies as written.
#[gpui::test]
fn a_kept_name_still_copies_after_a_reply_names_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = kept_claim(&tabs, cx, dir.path());
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
        "PERSON_1 обратилась в суд.".into(),
    ));
    view.update_in(cx, |view, window, cx| {
        view.paste_ai_response(&crate::workspace::PasteAiResponse, window, cx)
    });
    written(cx);
    before(cx);
    assert_eq!(copy_for_ai(&view, cx), None);
    assert!(clipboard(cx).ends_with("Марина обратилась в суд."));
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
    let refused = copy_for_ai(view, cx).map(|refusal| refusal.reason());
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

/// Guard of #1451: a mark saved into a Project, which another document
/// there proposes by now, stays the Project's name when it is cancelled:
/// that document uses it, so the Undo hands nothing back, and here it is a
/// proposal again (Q5 on #1961).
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
    assert_eq!(other.read_with(cx, |v, _| v.pii.review().remaining()), 1);
    cancel_mark(cx);
    let (_, refused, copied) = leaves(&view, cx);
    assert_eq!(refused.as_deref(), Some("1 proposal is left to review."));
    assert_eq!(copied, "before");
    assert_eq!(other.read_with(cx, |v, _| v.pii.review().remaining()), 1);
    let stored = table_names(
        &vault(&tabs, cx),
        mdoc_vault::Owner::Project(project.clone()),
    );
    assert!((stored.iter()).any(|name| name.originals.iter().any(|o| &**o == "lease")));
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

/// Codex on #1465: a word whose mark was taken back before any save is
/// proposed when another member gives it to the Project. The member's scan
/// asks the Project's names, which keep the name the mark made, so it takes
/// that name and alias: one name, never two (#1633; `name_wordings`).
/// Proposed there, the name is the Project's again, and here the word is
/// a proposal again (Q5 on #1961).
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
    // The member's open review proposes the word by then, saved or not: a
    // use, so the Cancel leaves the name, and the word is a proposal here
    // (reader P on #2014, P1).
    let (left, refused, _) = leaves(&view, cx);
    assert_eq!(
        (left, refused.as_deref()),
        (1, Some("1 proposal is left to review."))
    );

    tabs.update_in(cx, |tabs, window, cx| tabs.activate(other, window, cx));
    cx.run_until_parked();
    let member = active(&tabs, cx);
    mark_as(&member, cx, "lease", Person);
    let (alias, name) = member.read_with(cx, |v, _| {
        let review = v.pii.review();
        let variant = review.variant(review.candidates()[0].variant).unwrap();
        let identity = review.identity(variant.identity).unwrap();
        (variant.replacement.clone(), identity.key.clone())
    });
    let here = view.read_with(cx, |v, _| {
        let review = v.pii.review();
        crate::names::called(review, &alias).map(|id| review.identity(id).unwrap().key.clone())
    });
    assert_eq!(here, Some(name), "{alias}: the name the mark made");
    key(cx, "escape");
    written(cx);
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(letter, window, cx));
    let (_, refused, copied) = leaves(&view, cx);
    assert!(refused.is_some());
    assert_eq!(copied, "before");
}

/// #1821: a name marked by hand and replaced does not count its document
/// reviewed. Copy for AI refuses it as never scanned, and sends nothing,
/// until a scan ran; then it copies as before.
#[gpui::test]
fn a_mark_by_hand_alone_is_not_reviewed(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let path = dir.path().join("letter.md");
    std::fs::write(&path, "Anna Petrova wrote about the lease.").unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let view = active(&tabs, cx);
    view.update(cx, |view, _| view.pii.set_reviewing(true));
    mark_by_hand(&view, cx, "Anna Petrova");
    cx.dispatch_action(crate::review::PiiConfirm);
    view.update_in(cx, |view, window, cx| view.show_replies(window, cx));
    draw(cx);
    assert!(
        cx.debug_bounds("replies-unchecked").is_some(),
        "Replies must warn before a copy is attempted"
    );
    let (_, refused, copied) = leaves(&view, cx);
    assert!(refused.is_some());
    assert_eq!(copied, "before");
    // For AI's line says so too, not Ready to copy (#1922 review).
    assert_eq!(
        view.read_with(cx, |view, cx| view.for_ai_state(cx)),
        crate::review::drawing::ForAiState::Step(crate::review::refusal::Step::FindNames)
    );

    // A scan that finds no other name.
    view.update(cx, |view, cx| view.scan_finding(Vec::new(), cx));
    cx.run_until_parked();
    view.update_in(cx, |view, window, cx| view.show_replies(window, cx));
    draw(cx);
    assert!(cx.debug_bounds("share-reply-box").is_some());
    assert!(cx.debug_bounds("replies-unchecked").is_none());
    let (_, refused, copied) = leaves(&view, cx);
    assert_eq!(refused, None);
    assert!(
        copied.ends_with("PERSON_1 wrote about the lease."),
        "{copied}"
    );
}

/// Replies still leads back to the pending name after a first replacement.
#[gpui::test]
fn replies_warns_about_a_name_found_after_another_was_replaced(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    open_applied(
        &tabs,
        cx,
        dir.path(),
        "letter.md",
        TEXT,
        &[("Anna Petrova", Person)],
    );
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        let name = "Boris Ivanov";
        let start = view.editor.read(cx).text().find(name).unwrap();
        view.scan_finding(
            vec![mdoc_pii::Detection {
                range: start..start + name.len(),
                category: Person,
                score: 1.,
                recognizer: mdoc_pii::Recognizer::Model,
            }],
            cx,
        );
    });
    cx.run_until_parked();
    view.update_in(cx, |view, window, cx| view.show_replies(window, cx));
    draw(cx);
    assert!(cx.debug_bounds("share-reply-box").is_some());
    assert!(cx.debug_bounds("replies-written-out").is_some());
    click_toolbar(cx, "replies-review");
    draw(cx);
    assert!(cx.debug_bounds("review-rescan").is_some());
}

/// Done when: a copy refused for a known name the text hides only in part,
/// while the review shows nothing to act on, says which name and how to
/// hide all of it; done as it says, the copy goes, and Undo brings the
/// shorter mark back as it was (#1961).
#[gpui::test]
fn a_copy_refused_for_a_name_hidden_in_part_says_how_to_hide_it(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Address;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = "Dee paid 12 Harbour Street, Leeds today.";
    let id = open_applied(&tabs, cx, dir.path(), "a.md", text, &[("Leeds", Address)]);
    let project = new_project(&tabs, cx, id);
    // Another document of the Project knows the whole address.
    seed_name(
        &vault(&tabs, cx),
        &project,
        Address,
        &["12 Harbour Street, Leeds"],
        "",
    );
    written(cx);
    let view = active(&tabs, cx);
    let shown = |view: &Entity<DocumentView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.editor.read(cx).text().to_string())
    };
    let shorter = shown(&view, cx);
    assert_eq!(shorter, "Dee paid 12 Harbour Street, ADDRESS_1 today.");
    let refusal = copy_for_ai(&view, cx).expect("refused");
    assert_eq!(
        refusal.reason(),
        "“12 Harbour Street, Leeds” is only partly hidden. Choose Review again on ADDRESS_1, \
         then select all of it and replace it."
    );
    // As it says.
    view.update_in(cx, |view, window, cx| {
        let id = view.pii.review().applied()[0].id;
        view.activate_annotation(crate::review::APPLIED_ID | id, window, cx);
    });
    draw(cx);
    cx.dispatch_action(crate::review::KeepThis);
    draw(cx);
    mark_by_hand(&view, cx, "12 Harbour Street, Leeds");
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    written(cx);
    before(cx);
    assert_eq!(copy_for_ai(&view, cx), None);
    assert!(!clipboard(cx).contains("Harbour"), "{}", clipboard(cx));
    // Each step undone: the shorter mark is back as it was.
    for _ in 0..3 {
        view.update_in(cx, |view, window, cx| {
            (view.editor).update(cx, |editor, cx| editor.undo(&mdoc_editor::Undo, window, cx))
        });
        written(cx);
    }
    assert_eq!(shown(&view, cx), shorter);
}

/// Done when: a copy refused for a known name written out whole, while the
/// review shows nothing to act on, says to reopen the document; reopened,
/// it proposes the name (#1961).
#[gpui::test]
fn a_copy_refused_for_a_name_the_review_does_not_show_says_to_reopen(cx: &mut TestAppContext) {
    use mdoc_pii::Category::Person;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = "Bob met Ann Lee today.";
    let tab = open_applied(&tabs, cx, dir.path(), "a.md", text, &[("Bob", Person)]);
    let project = new_project(&tabs, cx, tab);
    // Another document of the Project knows Ann Lee.
    seed_name(&vault(&tabs, cx), &project, Person, &["Ann Lee"], "");
    written(cx);
    let view = active(&tabs, cx);
    let refusal = copy_for_ai(&view, cx).expect("refused");
    assert_eq!(
        refusal.reason(),
        "A name its Project knows is still written out. Close and reopen the document to \
         review it."
    );
    let id = document_of(&tabs, tab, cx);
    tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
    cx.run_until_parked();
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_vault_document(id.try_into().unwrap(), window, cx)
    });
    cx.run_until_parked();
    let view = active(&tabs, cx);
    let proposed = view.read_with(cx, |view, _| {
        (view.pii.review().variants().iter()).any(|variant| variant.original.as_ref() == "Ann Lee")
    });
    assert!(proposed, "reopened, Ann Lee is proposed");
}
