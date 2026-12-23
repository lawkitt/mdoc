//! The first run (#1437): from the welcome to the sample's restored reply
//! with no model, and the sample going as one unit.
use super::*;

/// The Done-when: on a fresh profile with no model, the welcome leads to
/// the sample, its For AI and its reply with the real names back; the
/// sample never needs review, and Remove sample leaves the Vault empty.
#[gpui::test]
fn the_welcome_leads_to_the_samples_restored_reply(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), root.path());
    cx.simulate_resize(size(px(1400.), px(850.)));
    tabs.update(cx, |tabs, cx| tabs.start_welcome(cx));
    click_toolbar(cx, "welcome-continue");
    cx.run_until_parked();
    click_toolbar(cx, "welcome-not-now");
    cx.run_until_parked();
    assert!(
        cx.update(|_, cx| tabs.read(cx).welcome.is_none()),
        "Not now ends the welcome"
    );
    // Ready for Copy for AI with no model (review of #1925, finding 2).
    let sample = (vault(&tabs, cx).documents().into_iter().next()).expect("the sample");
    assert_eq!(
        vault(&tabs, cx).readiness(&sample.id).unwrap(),
        mdoc_vault::Readiness::Ready
    );
    let library = cx.update(|_, cx| tabs.read(cx).home_library_now(cx));
    assert_eq!(
        library.expect("the library").need_review,
        0,
        "the sample needs no review"
    );
    click_toolbar(cx, "home-try-sample");
    cx.run_until_parked();
    click_toolbar(cx, "sample-guide-next");
    cx.run_until_parked();
    click_toolbar(cx, "sample-guide-next");
    cx.run_until_parked();
    let restored = cx.update(|_, cx| {
        let page = tabs
            .read(cx)
            .reply_page
            .as_ref()
            .expect("the sample's reply");
        page.restored().text.clone()
    });
    assert!(restored.contains("Ms Maya Bennett"), "{restored}");
    assert!(restored.contains("Harrow & Finch Ltd"), "{restored}");

    // Remove sample: its Project, document and reply all go.
    let project = (vault(&tabs, cx).projects().into_iter().next())
        .expect("the sample's Project")
        .id;
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.remove_sample(project, window, cx)
    });
    cx.run_until_parked();
    let vault = vault(&tabs, cx);
    assert!(vault.projects().is_empty());
    assert!(vault.documents().is_empty());
    assert!(vault.replies().is_empty());
}

/// #2130: Review again and Replace must leave Bennett's highlight on
/// her name, even with the claim number already replaced above it.
#[gpui::test]
fn replacing_again_in_the_sample_highlights_the_right_name(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), root.path());
    tabs.update(cx, |tabs, cx| tabs.run_sample(cx));
    click_toolbar(cx, "home-try-sample");
    let view = active(&tabs, cx);
    let bennett = |view: &DocumentView| {
        let review = view.pii.review();
        let place = review
            .applied()
            .iter()
            .find(|a| review.applied_wording(a).as_ref() == "Ms Maya Bennett")
            .unwrap();
        crate::review::APPLIED_ID | place.id
    };
    view.update_in(cx, |view, window, cx| {
        view.middle_click_mention(bennett(view), gpui::Modifiers::none(), false, window, cx);
        assert!(view.editor.read(cx).text().contains("Ms Maya Bennett"));
        view.apply_all_pii(&PiiApplyAll, window, cx);
    });
    view.read_with(cx, |view, cx| {
        let editor = view.editor.read(cx);
        let highlight = editor.annotation(bennett(view)).unwrap();
        assert_eq!(&editor.text()[highlight.range.clone()], "PERSON_1");
    });
}

/// A document of the user's in the sample's Project makes it theirs:
/// Remove sample no longer takes it, unasked, with the sample (review of
/// #1925, finding 1).
#[gpui::test]
fn remove_sample_never_takes_a_document_of_the_users(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let (project, mine) = {
        let vault = mdoc_vault::Vault::open(root.path().to_path_buf(), &[3; 32]).unwrap();
        let project = crate::workspace::sample::seed(&vault).unwrap();
        let mine = (vault.create_document(mdoc_vault::NewDocument {
            project: Some(project.clone()),
            title: "My notes".into(),
            source_kind: mdoc_vault::SourceKind::Text,
            origin: mdoc_vault::DocumentOrigin::Ordinary,
            markdown: "My own text.".into(),
        }))
        .unwrap()
        .id;
        (project, mine)
    };
    let (tabs, cx) = boot_on_vault(cx, Session::default(), root.path());
    draw(cx);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.remove_sample(project, window, cx)
    });
    cx.run_until_parked();
    // Asked as any Project is: the question goes unanswered here.
    if cx.has_pending_prompt() {
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
    }
    let left: Vec<String> = (vault(&tabs, cx).documents().into_iter())
        .map(|summary| summary.id)
        .collect();
    assert!(
        left.contains(&mine),
        "the user's document is kept: {left:?}"
    );
}

/// New (⌘N) does nothing under the welcome: no document starts behind it
/// (review of #1925, finding 5).
#[gpui::test]
fn new_waits_for_the_welcome(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), root.path());
    tabs.update(cx, |tabs, cx| tabs.start_welcome(cx));
    draw(cx);
    cx.dispatch_action(crate::workspace::New);
    cx.run_until_parked();
    assert!(
        cx.update(|_, cx| tabs.read(cx).showing_overview(cx)),
        "Home stays under the welcome: no new document"
    );
}

/// A reply the user saved in the sample's Project is theirs too: Remove
/// sample asks before taking it.
#[gpui::test]
fn remove_sample_never_takes_a_reply_of_the_users_unasked(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let (project, mine) = {
        let vault = mdoc_vault::Vault::open(root.path().to_path_buf(), &[3; 32]).unwrap();
        let project = crate::workspace::sample::seed(&vault).unwrap();
        let mine = (vault.save_reply(mdoc_vault::NewReply {
            owner: mdoc_vault::ReplyOwner::Project(project.clone()),
            title: "My answer".into(),
            source_app: None,
            markdown: "An answer.".into(),
        }))
        .unwrap()
        .id;
        (project, mine)
    };
    let (tabs, cx) = boot_on_vault(cx, Session::default(), root.path());
    draw(cx);
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.remove_sample(project, window, cx)
    });
    cx.run_until_parked();
    if cx.has_pending_prompt() {
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
    }
    assert!(
        vault(&tabs, cx).reply(&mine).is_ok(),
        "the user's reply is kept"
    );
}
