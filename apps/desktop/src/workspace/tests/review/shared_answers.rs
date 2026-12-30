//! What the open document and the Vault answer counts, not what the window
//! guesses: no work is lost and no name read wrong where they refuse, or know
//! more than it shows.
use crate::workspace::tests::*;
use mdoc_pii::Category::Person;
use mdoc_vault::Owner;

fn clipboard(cx: &mut VisualTestContext) -> String {
    (cx.read_from_clipboard().and_then(|item| item.text())).unwrap_or_default()
}

/// A new document whose first save fails stays open when its tab is closed.
#[cfg(unix)]
#[gpui::test]
fn a_new_document_that_cannot_be_saved_stays_open(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let (tabs, cx) = boot_on_vault(cx, Session::default(), &root);
    cx.dispatch_action(New);
    cx.run_until_parked();
    cx.simulate_input("Notes on the lease");
    let mode = |mode| {
        let documents = root.join("docs");
        std::fs::create_dir_all(&documents).unwrap();
        std::fs::set_permissions(documents, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    mode(0o500);
    if std::fs::create_dir(root.join("docs").join("probe")).is_ok() {
        return; // Running as root: permissions do not apply.
    }
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let close = |cx: &mut VisualTestContext| {
        tabs.update_in(cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
        cx.run_until_parked();
        cx.update(|_, cx| tabs.read(cx).tabs.contains(tab))
    };
    let stays = close(cx);
    mode(0o700);
    assert!(stays);
    // Once it can be saved, it closes.
    assert!(!close(cx));
    assert_eq!(vault(&tabs, cx).documents().len(), 1);
}

/// A copy of an alias that the user typed as an example says so: an answer
/// with it reads nobody, though an earlier copy gave it to somebody.
#[gpui::test]
fn a_hand_copy_of_a_typed_alias_reads_nobody(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let view = active(&tabs, cx);
    copy_text(&view, cx);
    let end = view.read_with(cx, |view, cx| view.editor.read(cx).text().len());
    view.update(cx, |view, cx| {
        (view.editor).update(cx, |editor, cx| editor.set_cursor(end, cx));
    });
    cx.simulate_input(" Write PERSON_1 here.");
    cx.run_until_parked();
    let example = view.read_with(cx, |view, cx| {
        let start = view.editor.read(cx).text().rfind("PERSON_1").unwrap();
        start..start + "PERSON_1".len()
    });
    view.update(cx, |view, cx| view.left_by_hand(example, "PERSON_1", cx));
    cx.run_until_parked();
    let read = view.update(cx, |view, cx| view.read_as_reply("PERSON_1 signs.", cx));
    assert_eq!(read.unwrap().text, "PERSON_1 signs.");
}

/// So does a copy that takes real names along, which Text view shows.
#[gpui::test]
fn a_hand_copy_with_a_name_and_a_typed_alias_reads_nobody(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let view = active(&tabs, cx);
    copy_text(&view, cx);
    let (all, copy) = view.update(cx, |view, cx| {
        let (at, end) = view.editor.update(cx, |editor, cx| {
            let end = editor.text().len();
            editor.replace_range(end..end, " Write PERSON_1 here.", cx);
            (editor.text().find("ORG_2").unwrap(), editor.text().len())
        });
        let words = view.pii.shown().all(crate::review::shown::Kind::Replaced);
        let words = words.filter(|place| place.range.start == at);
        let words: Vec<_> = words.filter_map(|place| place.words.clone()).collect();
        let text = view.editor.read(cx).text()[at..end].replacen("ORG_2", &words[0], 1);
        (at..end, text)
    });
    assert!(
        copy.contains("PERSON_1") && !copy.contains("ORG_2"),
        "{copy}"
    );
    view.update(cx, |view, cx| view.left_by_hand(all, &copy, cx));
    cx.run_until_parked();
    let read = view.update(cx, |view, cx| view.read_as_reply("PERSON_1 signs.", cx));
    assert_eq!(read.unwrap().text, "PERSON_1 signs.");
}

/// Combining two people of an Unfiled document shows in its reply at once.
#[gpui::test]
fn a_combined_name_shows_in_an_unfiled_reply(cx: &mut TestAppContext) {
    use mdoc_session::open::{Choice, Reach, Whom};
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = "Ann Lee met Bob Hart.";
    let names = [("Ann Lee", Person), ("Bob Hart", Person)];
    open_applied(&tabs, cx, dir.path(), "letter.md", text, &names);
    let view = active(&tabs, cx);
    copy_text(&view, cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("PERSON_1 agrees.".into()));
    view.update_in(cx, |view, window, cx| {
        view.paste_ai_response(&crate::workspace::PasteAiResponse, window, cx)
    });
    cx.run_until_parked();
    let shown = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let page = tabs.read(cx).reply_page.as_ref().unwrap();
            page.restored().text.clone()
        })
    };
    assert_eq!(shown(cx), "Ann Lee agrees.");
    view.update(cx, |view, cx| {
        let at = |alias: &str| {
            let mut places = view.pii.shown().all(crate::review::shown::Kind::Replaced);
            places.find(|place| place.alias == alias).unwrap().at
        };
        let (ann, bob) = (at("PERSON_1"), at("PERSON_2"));
        let ann = Choice {
            at: ann,
            reach: Reach::All,
        };
        let did = view.act(cx, |open, vault| {
            open.same_as(vault, &[ann], Whom::At(bob), &[])
        });
        assert!(did.is_some());
    });
    cx.run_until_parked();
    assert_eq!(shown(cx), "Bob Hart agrees.");
}

/// "Replace N and Copy" copies nothing where another window saved another
/// text since: the user has not seen that one.
#[gpui::test]
fn replace_and_copy_stops_where_the_document_is_another(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx, _) = applied_document(cx, dir.path(), Session::default());
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| view.scan_names(&[("met", Person)], cx));
    wait(cx, 800);
    let step = view.read_with(cx, |view, cx| view.copy_step(cx)).unwrap();
    let id = view.read_with(cx, |view, _| view.pii.open().id().unwrap().to_owned());
    // As the other window would: Not a name, and other words.
    let other = mdoc_vault::Vault::open(vault(&tabs, cx).root(), &[3; 32]).unwrap();
    let edit = |project: &mut mdoc_pii::rules::Project<'_>, d: &mut mdoc_pii::rules::Document| {
        let all = 0..d.state.text.len();
        project.edit(d, all, "Another text.")?;
        project.scanned(d, &[]);
        Ok(())
    };
    other.act(&id, None, edit).unwrap();
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.run_tab_step(tab, step, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(clipboard(cx), "before");
}

/// The clipboard replaces what the Project's documents only found so far, and
/// a name that only answers knew once the user adds it again.
#[gpui::test]
fn the_clipboard_replaces_all_that_the_project_knows(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let path = dir.path().join("letter.md");
    std::fs::write(&path, "Maya Bennett signed.").unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
    cx.run_until_parked();
    let tab = cx.update(|_, cx| tabs.read(cx).tabs.active());
    let project = new_project(&tabs, cx, tab);
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        view.scan_names(&[("Maya Bennett", Person)], cx)
    });
    wait(cx, 800);
    let replaced = |cx: &mut VisualTestContext| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("Maya Bennett paid.".into()));
        view.update_in(cx, |view, window, cx| {
            view.pseudonymize_clipboard(&crate::workspace::PseudonymizeClipboard, window, cx)
        });
        cx.run_until_parked();
        clipboard(cx)
    };
    assert!(!replaced(cx).contains("Maya"));

    let owner = Owner::Project(project.clone());
    let left = |names: &mut mdoc_pii::rules::Project<'_>, d: &mut mdoc_pii::rules::Document| {
        let all = 0..d.state.text.len();
        names.edit(d, all, "Signed.")
    };
    let id = view.read_with(cx, |view, _| view.pii.open().id().unwrap().to_owned());
    vault(&tabs, cx).act(&id, None, left).unwrap();
    tabs.update(cx, |tabs, cx| tabs.window_activated(cx));
    tabs.update(cx, |tabs, cx| {
        tabs.add_project_name(&project, "Maya Bennett", Person, cx);
    });
    cx.run_until_parked();
    let known = vault(&tabs, cx).known(&owner).unwrap();
    assert!(known.names().iter().count() > 0);
    assert!(!replaced(cx).contains("Maya"));
}
