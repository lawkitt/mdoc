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
