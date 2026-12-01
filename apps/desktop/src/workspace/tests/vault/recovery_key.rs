//! The recovery key through the window, with an
//! injected Vault and key store: Settings › Vault shows it, the bell nudges
//! once after the first Project, and the wrong-key screen opens a Vault
//! sealed with another key and keeps that key.
use crate::workspace::tests::*;
use crate::workspace::vault::{InjectedKey, Opening};
use mdoc_store::document_id::{DocumentId, VaultId};
use mdoc_vault::{DocumentOrigin, NewDocument, SourceKind, Vault, recovery};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const KEY: [u8; 32] = [3; 32];

fn key_store(key: Option<[u8; 32]>) -> Arc<Mutex<InjectedKey>> {
    Arc::new(Mutex::new(InjectedKey {
        key,
        ..InjectedKey::default()
    }))
}

fn panel(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> Entity<crate::settings::Panel> {
    cx.update(|_, cx| tabs.read(cx).settings.clone())
}

fn show_vault_settings(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let panel = panel(tabs, cx);
    panel.update_in(cx, |panel, window, cx| {
        panel.show_category(crate::settings::Category::Vault, window, cx)
    });
    draw(cx);
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    draw(cx);
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(bounds.center(), Default::default());
    cx.run_until_parked();
    draw(cx);
}

/// What a scanner reads from the recovery key's QR: the last frame's quads
/// in its bounds, its white border among them, as the pixels they paint.
fn scan_qr(cx: &mut VisualTestContext) -> String {
    draw(cx);
    let code = cx.debug_bounds("recovery-key-qr").expect("the QR is drawn");
    let (bounds, quads) =
        cx.update(|window, _| (code.scale(window.scale_factor()), window.painted_quads()));
    let edges = |b: gpui::Bounds<gpui::ScaledPixels>| {
        let [x, y, right, bottom] =
            [b.left(), b.top(), b.right(), b.bottom()].map(|edge| edge.as_f32().round() as i32);
        (x..right, y..bottom)
    };
    let (columns, rows) = edges(bounds);
    let width = columns.len();
    // Nothing painted reads as light; a faint module does too.
    let mut pixels = vec![1.; width * rows.len()];
    for quad in quads {
        let Some(color) = (quad.background.as_solid()).filter(|color| color.a > 0.) else {
            continue;
        };
        let (xs, ys) = edges(quad.bounds.intersect(&quad.content_mask.bounds));
        for y in ys.start.max(rows.start)..ys.end.min(rows.end) {
            for x in xs.start.max(columns.start)..xs.end.min(columns.end) {
                let at = (y - rows.start) as usize * width + (x - columns.start) as usize;
                pixels[at] += (color.l - pixels[at]) * color.a;
            }
        }
    }
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(width, rows.len(), |x, y| {
        if pixels[y * width + x] < 0.5 { 0 } else { 255 }
    });
    let codes = image.detect_grids();
    assert_eq!(codes.len(), 1, "one QR in {code:?}");
    codes[0].decode().expect("the QR decodes").1
}

#[gpui::test]
fn settings_vault_shows_the_recovery_key_and_its_qr_and_forgets_them(cx: &mut TestAppContext) {
    let store = key_store(Some(KEY));
    let (tabs, cx) = boot_home_with(cx, Session::default(), {
        let store = store.clone();
        move |tabs, _, _| {
            tabs.use_temp_vault();
            tabs.use_key_store(store);
        }
    });
    show_vault_settings(&tabs, cx);
    let panel = panel(&tabs, cx);
    // Nothing shows until asked.
    cx.update(|_, cx| assert_eq!(panel.read(cx).recovery_key_shown(), None));
    click(cx, "recovery-key-show");
    let shown = cx
        .update(|_, cx| panel.read(cx).recovery_key_shown())
        .unwrap();
    assert_eq!(shown, recovery::format(&KEY));
    assert_eq!(shown.split(' ').count(), 13);
    // A scanner reads the same key from the code as painted.
    assert_eq!(recovery::parse(&scan_qr(cx)), Ok(KEY));
    // Hide, another category and closing Settings all drop it.
    click(cx, "recovery-key-hide");
    cx.update(|_, cx| assert_eq!(panel.read(cx).recovery_key_shown(), None));
    click(cx, "recovery-key-show");
    panel.update_in(cx, |panel, window, cx| {
        panel.show_category(crate::settings::Category::About, window, cx)
    });
    cx.update(|_, cx| assert_eq!(panel.read(cx).recovery_key_shown(), None));
    show_vault_settings(&tabs, cx);
    click(cx, "recovery-key-show");
    panel.update_in(cx, |panel, window, cx| panel.close(window, cx));
    cx.update(|_, cx| assert_eq!(panel.read(cx).recovery_key_shown(), None));
    // Nothing was stored, and the key never reached a notice.
    assert!(store.lock().unwrap().stored.is_empty());
    cx.update(|_, cx| assert!(tabs.read(cx).notice_text().is_none()));
}

#[gpui::test]
fn a_key_that_does_not_open_these_documents_is_never_shown(cx: &mut TestAppContext) {
    let (tabs, cx) = boot_home_with(cx, Session::default(), |tabs, _, _| {
        tabs.use_temp_vault();
        tabs.use_key_store(key_store(Some([9; 32])));
    });
    show_vault_settings(&tabs, cx);
    click(cx, "recovery-key-show");
    let panel = panel(&tabs, cx);
    cx.update(|_, cx| assert_eq!(panel.read(cx).recovery_key_shown(), None));
}

#[gpui::test]
fn the_first_project_brings_one_nudge_that_stays_closed(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    tabs.update(cx, |tabs, _| tabs.use_key_store(key_store(Some(KEY))));
    draw(cx);
    cx.update(|_, cx| assert!(!tabs.read(cx).recovery_nudge()));
    // Move to New Project makes the first Project.
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    new_project(&tabs, cx, tab);
    draw(cx);
    // Counted on the bell, which it leaves closed over the new Project's
    // header (#1286); the bell shows it.
    draw(cx);
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        assert!(tabs.recovery_nudge());
        assert!(!tabs.window.title.notices_open.get());
        assert!(tabs.window.title.notices.get() >= 1);
    });
    assert!(cx.debug_bounds("notices-popover").is_none());
    click(cx, "header-notices");
    draw(cx);
    assert!(cx.debug_bounds("recovery-nudge").is_some());
    click(cx, "recovery-nudge-later");
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        assert!(!tabs.recovery_nudge());
        let preferences = tabs.window.preferences.borrow();
        assert!(
            (preferences.current.as_ref().unwrap())
                .general
                .recovery_key_nudge_dismissed
        );
    });
    // Closed for good: the next frame shows none.
    draw(cx);
    cx.update(|_, cx| assert!(!tabs.read(cx).recovery_nudge()));
    assert!(cx.debug_bounds("recovery-nudge").is_none());
}

/// Done when (#1286): a launch with the nudge still due, on a Vault that
/// has a Project, counts it on the bell and leaves the popover closed.
#[gpui::test]
fn a_launch_with_the_nudge_due_leaves_the_popover_closed(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    Vault::open(&root, &[3; 32])
        .unwrap()
        .create_project(mdoc_vault::NewProject {
            name: "Lease".into(),
            ..mdoc_vault::NewProject::default()
        })
        .unwrap();
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    cx.simulate_resize(size(px(1100.), px(760.)));
    draw(cx);
    draw(cx);
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        assert!(tabs.recovery_nudge(), "the nudge is due");
        assert!(!tabs.window.title.notices_open.get());
        assert!(tabs.window.title.notices.get() >= 1);
    });
    assert!(cx.debug_bounds("notices-popover").is_none());
    assert!(cx.debug_bounds("header-notices").is_some());
}

#[gpui::test]
fn the_nudges_show_opens_settings_with_the_key_and_retires_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    tabs.update(cx, |tabs, _| tabs.use_key_store(key_store(Some(KEY))));
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    new_project(&tabs, cx, tab);
    draw(cx);
    // The bell shows the nudge; it doesn't open by itself (#1286).
    click(cx, "header-notices");
    draw(cx);
    click(cx, "recovery-nudge-show");
    let panel = panel(&tabs, cx);
    let vault = cx.update(|_, cx| tabs.read(cx).opened_vault()).unwrap();
    cx.update(|_, cx| {
        let panel = panel.read(cx);
        assert!(panel.open);
        assert_eq!(panel.category(), crate::settings::Category::Vault);
        assert!(panel.recovery_key_shown().is_some());
        assert!(!tabs.read(cx).recovery_nudge());
    });
    // The temporary Vault's key is the injected one shown.
    let shown = cx
        .update(|_, cx| panel.read(cx).recovery_key_shown())
        .unwrap();
    assert!(vault.opens_with(&recovery::parse(&shown).unwrap()));
}

#[gpui::test]
fn export_project_in_the_project_menu_writes_its_files(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let id = new_project(&tabs, cx, tab);
    let name = vault_of(&tabs, cx).project(&id).unwrap().name;
    // The Project row's menu, as a right-click opens it.
    draw(cx);
    let row: &'static str = Box::leak(format!("tree-project-{id}").into_boxed_str());
    let row = cx.debug_bounds(row).unwrap().center();
    cx.simulate_mouse_down(row, gpui::MouseButton::Right, Default::default());
    cx.simulate_mouse_up(row, gpui::MouseButton::Right, Default::default());
    cx.run_until_parked();
    click(cx, "project-action-export");
    assert!(cx.did_prompt_for_paths());
    let picked = tempfile::tempdir().unwrap();
    let into = picked.path().to_path_buf();
    cx.simulate_path_prompt_response(move |_| Some(vec![into]));
    cx.run_until_parked();
    let folder = picked.path().join(&name);
    let markdown = std::fs::read_to_string(folder.join(format!("{name}.md"))).unwrap();
    assert_eq!(markdown, "PERSON_1 met ORG_1.");
    assert_eq!(
        std::fs::read_to_string(folder.join("Originals").join("contract.md")).unwrap(),
        "Anna Petrova met Northwind Traders Ltd."
    );
    let notice = cx.update(|_, cx| tabs.read(cx).notice_text()).unwrap();
    assert!(notice.starts_with("Exported 1 document"), "{notice}");
}

fn vault_of(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> Arc<Vault> {
    cx.update(|_, cx| tabs.read(cx).opened_vault()).unwrap()
}

/// A Vault sealed with `sealed_with`, holding one Unfiled document, and a
/// session whose tab names it.
fn sealed_vault(dir: &Path, sealed_with: &[u8; 32]) -> (PathBuf, Session, String) {
    let root = dir.join("vault");
    let stored = Vault::open(&root, sealed_with)
        .unwrap()
        .create_document(NewDocument {
            project: None,
            title: "Lease".into(),
            source_kind: SourceKind::Text,
            origin: DocumentOrigin::Ordinary,
            markdown: "# Lease\n\nThe tenant pays rent.".into(),
        })
        .unwrap();
    let mut tab = TabRecord::default();
    tab.set_document(DocumentId::Vault(VaultId::parse(&stored.id).unwrap()));
    let session = Session {
        tabs: vec![tab],
        ..Session::default()
    };
    (root, session, stored.markdown)
}

/// Launch on `root` with this computer's key `own`, as the window does.
fn launch_with(
    root: PathBuf,
    own: [u8; 32],
    store: Arc<Mutex<InjectedKey>>,
) -> impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static {
    move |tabs, window, cx| {
        tabs.use_key_store(store);
        let opening = match Vault::open(&root, &own) {
            Ok(vault) => Opening::Opened(Box::new(vault)),
            Err(mdoc_vault::VaultError::WrongKey) => Opening::WrongKey(root),
            Err(error) => Opening::Vault(error),
        };
        tabs.vault_opened(opening, window, cx);
    }
}

fn type_key(tabs: &Entity<Workspace>, text: &str, cx: &mut VisualTestContext) {
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.type_recovery_key(text, window, cx)
    });
}

fn screen_error(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| tabs.read(cx).recovery.error.clone())
}

#[gpui::test]
fn a_vault_copied_to_a_fresh_profile_opens_with_its_recovery_key(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let sealed_with = [1; 32];
    let (root, session, markdown) = sealed_vault(dir.path(), &sealed_with);
    // The fresh profile's own key is another one.
    let store = key_store(Some([2; 32]));
    let (tabs, cx) = boot_home_with(cx, session, launch_with(root, [2; 32], store.clone()));
    draw(cx);
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        assert!(tabs.vault.vault().is_none());
        let (line, action) = tabs.vault_banner().unwrap();
        assert!(line.contains("recovery key"), "{line}");
        assert_eq!(action, None);
    });
    assert!(cx.debug_bounds("home-recovery").is_some());
    // The restored tab waits; nothing can be added meanwhile.
    assert_eq!(
        active(&tabs, cx).read_with(cx, |view, cx| view.editor.read(cx).text().to_string()),
        ""
    );
    tabs.update_in(cx, |tabs, window, cx| {
        assert!(tabs.intake_refused(window, cx));
        assert!(tabs.notice_text().unwrap().contains("recovery key"));
        tabs.notices.dismiss();
    });

    // Not a recovery key: said at once, the text stays to fix.
    type_key(&tabs, "ABCD EFGH", cx);
    click(cx, "home-recovery-open");
    assert!(screen_error(&tabs, cx).unwrap().contains("52 characters"));
    // Another computer's key doesn't open them.
    type_key(&tabs, &recovery::format(&[7; 32]), cx);
    cx.update(|_, cx| crate::workspace::bind_keys(cx));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        screen_error(&tabs, cx)
            .unwrap()
            .contains("doesn't open these documents")
    );
    assert!(store.lock().unwrap().stored.is_empty());

    // The right key, typed in lower case with dashes, opens them.
    let typed = recovery::format(&sealed_with)
        .to_lowercase()
        .replace(' ', "-");
    type_key(&tabs, &typed, cx);
    click(cx, "home-recovery-open");
    cx.run_until_parked();
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        assert!(tabs.vault.vault().is_some());
        assert!(tabs.vault_banner().is_none());
        assert!(tabs.recovery.field.is_none() && tabs.recovery.error.is_none());
        assert!(tabs.notice_text().is_none());
    });
    assert!(cx.debug_bounds("home-recovery").is_none());
    assert_eq!(
        active(&tabs, cx).read_with(cx, |view, cx| view.editor.read(cx).text().to_string()),
        markdown
    );
    // Kept once, as this computer's Vault key: the next launch opens.
    let stored = store.lock().unwrap().stored.clone();
    assert_eq!(stored, vec![sealed_with]);
    let root = dir.path().join("vault");
    assert!(Vault::open(&root, &store.lock().unwrap().key.unwrap()).is_ok());
}

/// Done when (#1161): the recovery key opening the Vault takes both
/// wrong-key notices away, the banner and the refused intake's, without a
/// relaunch.
#[gpui::test]
fn the_recovery_key_takes_both_wrong_key_notices_away(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let sealed_with = [3; 32];
    let (root, session, _) = sealed_vault(dir.path(), &sealed_with);
    let store = key_store(Some([2; 32]));
    let (tabs, cx) = boot_home_with(cx, session, launch_with(root, [2; 32], store));
    tabs.update_in(cx, |tabs, window, cx| {
        assert!(tabs.intake_refused(window, cx));
        assert!(tabs.vault_banner().is_some());
        assert_eq!(
            tabs.notice_text().as_deref(),
            Some(crate::workspace::vault::WAITS_FOR_RECOVERY_KEY)
        );
    });
    draw(cx);
    type_key(&tabs, &recovery::format(&sealed_with), cx);
    click(cx, "home-recovery-open");
    cx.run_until_parked();
    tabs.update_in(cx, |tabs, window, cx| {
        assert!(tabs.vault.vault().is_some());
        assert!(tabs.vault_banner().is_none());
        assert_eq!(tabs.notice_text(), None);
        // Documents can be added again.
        assert!(!tabs.intake_refused(window, cx));
    });
}

/// Done when (#1287): on a profile with no key and no session, once the
/// launch has restored, Home shows the recovery screen. A refused intake's
/// notice is on the bell, beside the wrong-key banner, and in its open
/// popover until the recovery key, entered with Enter, opens the Vault:
/// then the bell counts nothing, the popover goes with its card, and Home
/// shows the opened Vault.
#[gpui::test]
fn the_recovery_key_clears_the_locked_notice_from_the_bell(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let sealed_with = [5; 32];
    let (root, _, _) = sealed_vault(dir.path(), &sealed_with);
    let store = key_store(Some([2; 32]));
    let (tabs, cx) = boot_home_with(
        cx,
        Session::default(),
        launch_with(root, [2; 32], store.clone()),
    );
    cx.simulate_resize(size(px(1100.), px(760.)));
    draw(cx);
    assert!(
        cx.debug_bounds("home-recovery").is_some(),
        "launch shows it"
    );
    let count =
        |cx: &mut VisualTestContext| cx.update(|_, cx| tabs.read(cx).window.title.notices.get());
    assert_eq!(count(cx), 1, "the wrong-key banner");
    tabs.update_in(cx, |tabs, window, cx| {
        assert!(tabs.intake_refused(window, cx));
    });
    draw(cx);
    draw(cx);
    assert_eq!(count(cx), 2, "the banner and the refused intake");
    // The new notice opened the popover, with its card.
    assert!(cx.debug_bounds("notices-popover").is_some());
    assert!(cx.debug_bounds("dismiss-session-notice").is_some());
    // The recovery key, entered with Enter from its field, opens the
    // Vault while the popover is still open.
    type_key(&tabs, &recovery::format(&sealed_with), cx);
    draw(cx);
    assert!(cx.debug_bounds("dismiss-session-notice").is_some());
    cx.update(|_, cx| crate::workspace::bind_keys(cx));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    draw(cx);
    draw(cx);
    cx.update(|_, cx| {
        let tabs = tabs.read(cx);
        assert!(tabs.vault.vault().is_some());
        assert_eq!(tabs.notice_text(), None);
        assert_eq!(
            tabs.window.title.notices.get(),
            0,
            "the bell counts nothing"
        );
    });
    assert!(cx.debug_bounds("dismiss-session-notice").is_none());
    assert!(cx.debug_bounds("notices-popover").is_none());
    assert!(cx.debug_bounds("home-recovery").is_none());
    assert!(
        cx.debug_bounds("home-drop").is_some(),
        "Home shows the Vault"
    );
    assert_eq!(store.lock().unwrap().stored, vec![sealed_with]);
}

#[gpui::test]
fn a_key_the_os_refuses_to_keep_still_opens_this_run_and_says_so(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let sealed_with = [4; 32];
    let (root, session, markdown) = sealed_vault(dir.path(), &sealed_with);
    let store = key_store(Some([2; 32]));
    store.lock().unwrap().refuse = true;
    let (tabs, cx) = boot_home_with(cx, session, launch_with(root, [2; 32], store.clone()));
    type_key(&tabs, &recovery::format(&sealed_with), cx);
    click(cx, "home-recovery-open");
    cx.run_until_parked();
    assert_eq!(
        active(&tabs, cx).read_with(cx, |view, cx| view.editor.read(cx).text().to_string()),
        markdown
    );
    let notice = cx.update(|_, cx| tabs.read(cx).notice_text()).unwrap();
    assert!(
        notice.contains("asks for it at the next launch"),
        "{notice}"
    );
    assert!(!notice.contains(&recovery::format(&sealed_with)[..4]));
    assert_eq!(store.lock().unwrap().key, Some([2; 32]));
}
