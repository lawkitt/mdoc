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

/// The words `view` asks about.
fn asked(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |view, _| {
        let places = view.pii.shown().places.iter();
        let asked = places.filter(|place| place.kind == crate::review::shown::Kind::Asked);
        asked.map(|place| place.label().to_string()).collect()
    })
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
fn unticking_withdraws_questions_only_outside_a_project(cx: &mut TestAppContext) {
    use mdoc_pii::Category::{Address, Person};
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot(cx, Session::default());
    let text = "Anna Petrova met Bob Day at 1 Main St.";
    let anna = [("Anna Petrova", Person)];
    let more = [("Bob Day", Person), ("1 Main St", Address)];
    let member = open_applied(&tabs, cx, dir.path(), "member.md", text, &anna);
    new_project(&tabs, cx, member);
    let member = active(&tabs, cx);
    open_applied(
        &tabs,
        cx,
        dir.path(),
        "loose.md",
        &format!("{text} "),
        &anna,
    );
    let loose = active(&tabs, cx);
    for view in [&member, &loose] {
        view.update(cx, |view, cx| view.scan_names(&more, cx));
        assert_eq!(asked(view, cx), ["Bob Day", "1 Main St"]);
    }

    set_default(&tabs, cx, Person, false);
    assert_eq!(asked(&loose, cx), ["1 Main St"]);
    loose.read_with(cx, |view, cx| {
        let text = view.editor.read(cx).text();
        assert!(!text.contains("Anna Petrova"), "replaced stays: {text}");
    });
    assert_eq!(
        asked(&member, cx),
        ["Bob Day", "1 Main St"],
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
