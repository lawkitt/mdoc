//! Refusals in the editor: a kept name leaves as written, and marks by
//! hand taken back, undone or redone leave no name behind and bring none
//! back. What may leave is still the readiness check's
//! (`workspace::tests::exits`).
use super::*;
use crate::{review::CopyForAi, review::refusal::Refusal};
use mdoc_pii::Category::{Other, Person};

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
    kept_first_name(tabs, cx, dir, CLAIM, &["Павлова Марина Сергеевна"])
}

/// A new Unfiled document holding `text`, its `names` replaced and the
/// lone first name "Марина" kept as written, as the popup's Keep does.
fn kept_first_name(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    dir: &std::path::Path,
    text: &str,
    names: &[&str],
) -> Entity<DocumentView> {
    let path = dir.join("claim.md");
    std::fs::write(&path, text).unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let view = active(tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.pii.set_reviewing(true);
        let detections = (names.iter())
            .map(|name| {
                let start = text.find(name).unwrap();
                mdoc_pii::Detection {
                    range: start..start + name.len(),
                    category: Person,
                    score: 1.,
                    recognizer: mdoc_pii::Recognizer::Model,
                }
            })
            .collect();
        (view.pii.review_mut()).ingest(text, detections).unwrap();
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
    let text = copied(&view, cx);
    assert!(text.ends_with(CLAIMED), "{text}");
}

/// What Copy for AI of `view` leaves on a clipboard that held "before".
fn copied(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> String {
    before(cx);
    copy_for_ai(view, cx);
    clipboard(cx)
}

/// [`CLAIM`] as it leaves: its full name replaced, the kept one as written.
const CLAIMED: &str = "PERSON_1 работала аналитиком. Марина обратилась в суд.";

/// Done when: once a reply of its own names the kept name, the keeper is
/// refused (names-saved.md): Copy for AI copies nothing.
#[gpui::test]
fn a_kept_name_a_reply_names_is_refused(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = kept_claim(&tabs, cx, dir.path());
    let first = copied(&view, cx);
    assert!(
        first.ends_with(CLAIMED),
        "it copies before the reply: {first}"
    );
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
        "PERSON_1 обратилась в суд.".into(),
    ));
    view.update_in(cx, |view, window, cx| {
        view.paste_ai_response(&crate::workspace::PasteAiResponse, window, cx)
    });
    written(cx);
    assert_eq!(copied(&view, cx), "before");
}

/// Done when: a kept name still copies once the name it keeps is merged
/// into another and the document is reopened: its Keep excuses the name
/// its group shows as now.
#[gpui::test]
fn a_kept_name_merged_into_another_copies_once_reopened(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = "Павлова Марина Сергеевна встретила Boris Ivanov. Марина обратилась в суд.";
    let names = ["Павлова Марина Сергеевна", "Boris Ivanov"];
    let view = kept_first_name(&tabs, cx, dir.path(), text, &names);
    view.update(cx, |view, cx| {
        let review = view.pii.review();
        let from = crate::names::identity_of(review, &key_of(review, "PERSON_1")).unwrap();
        let into = crate::names::identity_of(review, &key_of(review, "PERSON_2")).unwrap();
        view.merge_identities(from, into, cx);
    });
    written(cx);
    let id = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let view = reopened(&tabs, cx, id);
    let text = copied(&view, cx);
    assert!(text.ends_with(". Марина обратилась в суд."), "{text}");
}

/// The key of the identity of `review` called `alias`.
fn key_of(review: &mdoc_pii::Review, alias: &str) -> String {
    let id = crate::names::called(review, alias).unwrap();
    review.identity(id).unwrap().key.clone()
}

/// Done when: a value kept in one place and marked Not a name in another
/// copies: each mention excuses the value where it stands.
#[gpui::test]
fn a_value_kept_once_and_not_a_name_once_copies(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = "Anna Petrova paid 18,500 in May and 18,500 in June.";
    open_applied(
        &tabs,
        cx,
        dir.path(),
        "paid.md",
        text,
        &[("Anna Petrova", Person)],
    );
    let view = active(&tabs, cx);
    view.update_in(cx, |view, _, cx| {
        let source = view.editor.read(cx).text().to_owned();
        let start = source.find("18,500").unwrap();
        let review = view.pii.review_mut();
        let value = (review.add_manual(&source, start..start + 6, Other)).unwrap();
        let mentions = review.variant(value).unwrap().mentions.clone();
        assert_eq!(mentions.len(), 2, "both places");
        let second = mentions[1].clone();
        review.keep_mentions(mentions.into_iter().map(|range| (value, range)));
        let silenced = std::iter::once((second.start, second.end)).collect();
        review.not_a_name_mentions(Vec::new(), &silenced);
        view.review_changed(cx);
    });
    written(cx);
    let text = copied(&view, cx);
    assert!(
        text.ends_with("PERSON_1 paid 18,500 in May and 18,500 in June."),
        "{text}"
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

/// Guard of #1451: a mark saved into a Project, which another document
/// there proposes by now, stays the Project's name when it is cancelled.
/// Left off here, it is excused: a proposal pending in another document
/// hides nothing (names-saved.md, Readiness).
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
    assert_eq!(refused, None);
    assert!(copied.ends_with("about the lease."), "{copied}");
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
/// Proposed there, it hides nothing; once the member replaces it, the
/// word left off here no longer leaves (names-saved.md, Readiness).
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
    view.read_with(cx, |v, _| assert_eq!(v.pii.review().remaining(), 1));
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(letter, window, cx));
    let (_, refused, copied) = leaves(&view, cx);
    assert_eq!(refused, None);
    assert!(copied.ends_with("about the lease."), "{copied}");

    tabs.update_in(cx, |tabs, window, cx| tabs.activate(other, window, cx));
    cx.run_until_parked();
    member.update_in(cx, |member, window, cx| {
        member.apply_all_pii(&PiiApplyAll, window, cx)
    });
    written(cx);
    member.read_with(cx, |m, cx| {
        assert!(!m.editor.read(cx).text().contains("lease"))
    });
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(letter, window, cx));
    cx.run_until_parked();
    let (_, refused, copied) = leaves(&view, cx);
    assert_eq!(copied, "before");
    assert!(
        refused.is_some_and(|r| r.starts_with("1 known name")),
        "replaced there"
    );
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
    let (_, refused, copied) = leaves(&view, cx);
    assert!(refused.is_some());
    assert_eq!(copied, "before");

    // A scan that finds no other name.
    view.update(cx, |view, cx| view.scan_finding(Vec::new(), cx));
    cx.run_until_parked();
    let (_, refused, copied) = leaves(&view, cx);
    assert_eq!(refused, None);
    assert!(
        copied.ends_with("PERSON_1 wrote about the lease."),
        "{copied}"
    );
}
