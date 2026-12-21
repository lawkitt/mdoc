//! Settings through the window: Categories to detect as the default for
//! documents outside a Project and each new Project's start, and automatic
//! update checks.
use super::*;
use mdoc_pii::Category;

/// Tick or untick `category` in Settings and save, as a chip click does.
fn set_default(tabs: &Entity<Workspace>, cx: &mut VisualTestContext, category: Category, on: bool) {
    let panel = cx.update(|_, cx| tabs.read(cx).settings.clone());
    panel.update(cx, |panel, cx| panel.set_detects(category, on, cx));
    cx.run_until_parked();
}

fn projects(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<mdoc_vault::Project> {
    cx.update(|_, cx| {
        let w = tabs.read(cx);
        (w.projects.summaries().into_iter())
            .filter_map(|summary| w.projects.project(&summary.id).cloned())
            .collect()
    })
}

fn originals(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| {
        view.read(cx)
            .pii
            .review()
            .variants()
            .iter()
            .map(|v| v.original.to_string())
            .collect()
    })
}

/// Scan proposals for `names` in the active tab, as a finished scan adds them.
fn detect(view: &Entity<DocumentView>, cx: &mut VisualTestContext, names: &[(&str, Category)]) {
    view.update(cx, |view, cx| {
        let text = view.editor.read(cx).text().to_owned();
        let detections = names
            .iter()
            .map(|(name, category)| {
                let start = text.find(name).unwrap();
                mdoc_pii::Detection {
                    range: start..start + name.len(),
                    category: *category,
                    score: 0.9,
                    recognizer: mdoc_pii::Recognizer::Model,
                }
            })
            .collect();
        view.pii.review_mut().ingest(&text, detections).unwrap();
        view.review_changed(cx);
    });
    cx.run_until_parked();
}

#[gpui::test]
fn a_saved_mapping_project_starts_from_the_default_and_keeps_its_list(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    set_default(&tabs, cx, Category::Address, false);
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let id = new_project(&tabs, cx, tab);
    assert_eq!(projects(&tabs, cx)[0].skip, ["ADDRESS"]);
    let view = active(&tabs, cx);
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).scan_skip(), [Category::Address].into());
    });

    // A later Settings change leaves the existing Project and its member
    // alone.
    set_default(&tabs, cx, Category::Address, true);
    set_default(&tabs, cx, Category::Email, false);
    assert_eq!(projects(&tabs, cx)[0].skip, ["ADDRESS"]);
    assert_eq!(vault(&tabs, cx).project(&id).unwrap().skip, ["ADDRESS"]);
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).scan_skip(), [Category::Address].into());
    });
    // Leaving the Project hands the tab back to the default.
    move_tab(&tabs, cx, tab, None);
    cx.update(|_, cx| {
        assert_eq!(view.read(cx).scan_skip(), [Category::Email].into());
    });
}

#[gpui::test]
fn unticking_withdraws_unapplied_proposals_only_in_tabs_without_a_project(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let text = "Anna Petrova met Bob Day and Cara Lin at 1 Main St.";
    // A Project's document: its Project decides, whatever Settings says.
    let member = open_applied(
        &tabs,
        cx,
        dir.path(),
        "member.md",
        text,
        &[("Anna Petrova", Category::Person)],
    );
    new_project(&tabs, cx, member);
    let member_view = active(&tabs, cx);
    detect(&member_view, cx, &[("Bob Day", Category::Person)]);
    // A document without a Project: an applied name, a manual one and scan proposals.
    open_applied(
        &tabs,
        cx,
        dir.path(),
        "loose.md",
        &format!("{text} "),
        &[("Anna Petrova", Category::Person)],
    );
    let loose = active(&tabs, cx);
    detect(
        &loose,
        cx,
        &[
            ("Bob Day", Category::Person),
            ("1 Main St", Category::Address),
        ],
    );
    loose.update(cx, |view, cx| {
        let source = view.editor.read(cx).text().to_owned();
        let start = source.find("Cara Lin").unwrap();
        view.pii
            .review_mut()
            .add_manual(&source, start..start + 8, Category::Person)
            .unwrap();
    });
    let before = originals(&loose, cx);
    assert!(before.contains(&"Bob Day".to_string()), "{before:?}");

    set_default(&tabs, cx, Category::Person, false);
    let after = originals(&loose, cx);
    assert!(!after.contains(&"Bob Day".to_string()), "{after:?}");
    assert!(
        after.contains(&"Cara Lin".to_string()),
        "manual additions stay"
    );
    assert!(
        after.contains(&"1 Main St".to_string()),
        "other categories stay"
    );
    cx.update(|_, cx| {
        let view = loose.read(cx);
        assert!(view.editor.read(cx).text().starts_with("PERSON_1 met"));
        assert_eq!(view.pii.review().applied().len(), 1, "applied stays");
    });
    assert!(
        originals(&member_view, cx).contains(&"Bob Day".to_string()),
        "the document follows its Project"
    );
}

/// With automatic checks off, launch makes no update request: only a check
/// the user starts goes online.
#[gpui::test]
fn turning_automatic_checks_off_stops_the_launch_check(cx: &mut TestAppContext) {
    let (tabs, cx) = boot(cx, Session::default());
    let fetches = || crate::app::updater::TEST_FETCHES.load(std::sync::atomic::Ordering::SeqCst);
    for (automatic, sent) in [(false, 0), (true, 1)] {
        tabs.update(cx, |tabs, cx| {
            let mut preferences = tabs
                .window
                .preferences
                .borrow()
                .snapshot()
                .unwrap_or_default();
            preferences.updates.check_automatically = automatic;
            tabs.window.preferences.borrow_mut().current = Some(preferences);
            tabs.check_for_updates_at_launch(cx);
        });
        cx.run_until_parked();
        assert_eq!(fetches(), sent);
    }
}

/// #1920 review: the shelf's Settings opens the page; it never leaves an
/// open one, which only ⌘, and the menu toggle.
#[gpui::test]
fn the_shelf_s_settings_keeps_an_open_page_open(cx: &mut TestAppContext) {
    let (tabs, cx) = boot(cx, Session::default());
    tabs.update_in(cx, |tabs, window, cx| tabs.show_settings(window, cx));
    cx.run_until_parked();
    tabs.update_in(cx, |tabs, window, cx| tabs.settings_from_shelf(window, cx));
    cx.run_until_parked();
    cx.update(|_, cx| assert!(tabs.read(cx).settings.read(cx).open));
}

/// A saved channel change requests an automatic recheck. Cancelling the
/// download must not offer the old channel's release again.
#[gpui::test]
fn cancelling_a_download_after_opting_out_withdraws_the_beta(cx: &mut TestAppContext) {
    use crate::app::updater::{self, Asset, Install, UpdateAvailable, UpdateState};
    let (_tabs, cx) = boot(cx, Session::default());
    cx.update(|_, cx| {
        let version = "9.0.0-beta.1".to_owned();
        let mut state = UpdateState::default();
        state.eligibility = Some(Ok(()));
        state.available = Some(UpdateAvailable {
            version: version.clone(),
            html_url: String::new(),
            notes: String::new(),
            dmg: Some(Asset {
                url: String::new(),
                size: 100,
            }),
            checksums: Some(String::new()),
        });
        state.install = Install::Downloading {
            version,
            received: 1,
            total: 100,
            progress: Default::default(),
        };
        cx.set_global(state);
        updater::preferences_changed(mdoc_store::settings::UpdatesConfig::default(), cx);
        updater::cancel_install(cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let state = updater::state(cx);
        assert!(
            state.installable().is_err(),
            "beta offered after opting out"
        );
        assert!(state.available.is_none());
    });
}
