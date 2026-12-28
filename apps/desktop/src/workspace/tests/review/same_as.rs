//! "Same as…" means anybody of the Project, also one who stands only in its
//! other documents.
use crate::workspace::{PasteAiResponse, tests::*};
use mdoc_pii::Category::Person;

/// Notes say "daniel" of Daniel Okafor, whom only the statement names: the
/// mark is a person's, and the card finds him by his name and by his alias.
#[gpui::test]
fn a_name_is_the_same_as_one_of_another_document(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = "Daniel Okafor signed the statement.";
    let names = [("Daniel Okafor", Person)];
    let statement = open_applied(&tabs, cx, dir.path(), "statement.md", text, &names);
    let project = new_project(&tabs, cx, statement);
    let daniel = project_names(&tabs, cx, &project)[0].clone();
    for (note, by_alias) in [("call.md", false), ("meeting.md", true)] {
        let text = "We spoke, and daniel will pay.";
        let tab = open_applied(&tabs, cx, dir.path(), note, text, &[]);
        move_tab(&tabs, cx, tab, Some(&project));
        let view = active(&tabs, cx);
        view.update_in(cx, |view, window, cx| {
            let at = text.find("daniel").unwrap();
            view.editor.update(cx, |editor, cx| {
                editor.set_selection(at..at + "daniel".len(), cx)
            });
            view.add_manual_candidate(None, window, cx);
            assert_eq!(view.place_of("daniel", 0).category, Person);
            let typed = match by_alias {
                true => daniel.alias.to_lowercase(),
                false => "okafor".to_owned(),
            };
            view.type_in_card(&typed, window, cx);
        });
        draw(cx);
        if by_alias {
            key(cx, "enter");
        } else {
            let target: &'static str = format!("target-{}", daniel.number).leak();
            let row = cx.debug_bounds(target).expect("the Project's name");
            cx.simulate_click(row.center(), Default::default());
        }
        cx.run_until_parked();
        view.read_with(cx, |view, _| {
            assert_eq!(view.place_of("daniel", 0).name, daniel.number, "{note}");
        });
    }
}

/// Replace with another name's alias typed replaces what the card showed, not
/// what else that person is asked about.
#[gpui::test]
fn replace_as_another_name_leaves_that_ones_places(cx: &mut TestAppContext) {
    use crate::review::shown::Kind;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let names = [("Daniel Okafor", Person), ("Danno", Person)];
    let text = "Daniel Okafor signed the statement.";
    let statement = open_applied(&tabs, cx, dir.path(), "statement.md", text, &names);
    let project = new_project(&tabs, cx, statement);
    let daniel = project_names(&tabs, cx, &project)[0].clone();
    let text = "Danno called. Daniel Okafor will pay.";
    let tab = open_applied(&tabs, cx, dir.path(), "call.md", text, &[]);
    move_tab(&tabs, cx, tab, Some(&project));
    let view = active(&tabs, cx);
    view.update_in(cx, |view, window, cx| {
        view.scan_names(&names, cx);
        view.open_card("Danno", 0, window, cx);
        view.type_in_card(&daniel.alias, window, cx);
        assert!(view.replace_in_card(cx), "{:?}", view.pii.error);
        let danno = view.place_of("Danno", 0);
        assert_eq!((danno.name, danno.kind), (daniel.number, Kind::Replaced));
        assert_eq!(view.place_of("Daniel Okafor", 0).kind, Kind::Asked);
    });
}

/// One place put under another person by mistake: that one keeps her name, is
/// offered to nobody, and putting it right changes this place alone.
#[gpui::test]
fn a_wrong_choice_for_one_place_is_put_right_alone(cx: &mut TestAppContext) {
    use crate::review::PiiClosePopup;
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let names = [("Nora Blum", Person), ("Eva Stein", Person)];
    let text = "Nora Blum lent it. Eva Stein paid it. Blum is content. Stein is not.";
    let first = open_applied(&tabs, cx, dir.path(), "m1.md", text, &names);
    let project = new_project(&tabs, cx, first);
    let m1 = active(&tabs, cx);
    let choose = |cx: &mut VisualTestContext, whom: u64, only_here: bool| {
        m1.update_in(cx, |view, window, cx| {
            view.open_card("Nora Blum", 0, window, cx);
            if only_here {
                view.only_here();
            }
            view.type_in_card(&format!("person_{whom}"), window, cx);
        });
        draw(cx);
        let target: &'static str = format!("target-{whom}").leak();
        let row = cx.debug_bounds(target).expect("the Project's name");
        cx.simulate_click(row.center(), Default::default());
        cx.run_until_parked();
        m1.update_in(cx, |view, window, cx| {
            view.close_pii_popup(&PiiClosePopup, window, cx);
            view.write_now(cx).unwrap();
        });
        cx.run_until_parked();
    };
    choose(cx, 2, true);
    // An answer to a copy that has both under Eva's alias.
    copy_text(&m1, cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("PERSON_2 agrees.".into()));
    m1.update_in(cx, |view, window, cx| {
        view.paste_ai_response(&PasteAiResponse, window, cx)
    });
    cx.run_until_parked();
    // What its page shows, and how many aliases it marks as unread.
    let page = |cx: &mut VisualTestContext| {
        tabs.read_with(cx, |tabs, _| {
            let shown = tabs.reply_page.as_ref().expect("the Reply page").restored();
            (shown.text.clone(), shown.unresolved.len())
        })
    };
    assert_eq!(page(cx), ("Eva Stein agrees.".into(), 0));
    let reply = vault(&tabs, cx).replies()[0].id.clone();
    let file = vault(&tabs, cx).root().join(format!("replies/{reply}.enc"));
    let stored = std::fs::read(&file).unwrap();
    let text = "Nora Blum called today. Eva Stein sent a letter.";
    let second = open_applied(&tabs, cx, dir.path(), "m2.md", text, &names);
    move_tab(&tabs, cx, second, Some(&project));
    let m2 = active(&tabs, cx);
    let shown = |cx: &mut VisualTestContext| {
        m2.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned())
    };
    assert_eq!(shown(cx), "PERSON_3 called today. PERSON_2 sent a letter.");
    let list = crate::names::Names::of(
        (vault(&tabs, cx).known(&mdoc_vault::Owner::Project(project.clone()))).unwrap(),
    );
    let eva = list.row(2).unwrap();
    assert_eq!(eva.words().next().as_deref(), Some("Eva Stein"));
    assert!(eva.duplicates.is_empty(), "{:?}", eva.duplicates);

    tabs.update_in(cx, |tabs, window, cx| tabs.activate(first, window, cx));
    draw(cx);
    // What the card starts with there holds for no other place of hers.
    m1.update_in(cx, |view, window, cx| {
        view.open_card("Nora Blum", 0, window, cx);
        assert!(view.is_only_here());
        view.close_pii_popup(&PiiClosePopup, window, cx);
        view.open_card("Eva Stein", 0, window, cx);
        assert!(!view.is_only_here());
        view.close_pii_popup(&PiiClosePopup, window, cx);
    });
    choose(cx, 3, false);
    let text = m1.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned());
    assert!(
        text.starts_with("PERSON_3 lent it. PERSON_2 paid it."),
        "{text}"
    );
    tabs.update_in(cx, |tabs, window, cx| tabs.activate(second, window, cx));
    draw(cx);
    assert_eq!(shown(cx), "PERSON_3 called today. PERSON_2 sent a letter.");

    // Nobody knows now whom the answer meant: mdoc asks, and stores nothing
    // until the user says so.
    tabs.update_in(cx, |tabs, window, cx| tabs.open_reply(&reply, window, cx));
    draw(cx);
    assert_eq!(page(cx), ("PERSON_2 agrees.".into(), 1));
    assert_eq!(std::fs::read(&file).unwrap(), stored);
    let at = gpui::point(px(300.), px(200.));
    tabs.update_in(cx, |tabs, window, cx| {
        tabs.open_alias_menu(0, at, window, cx)
    });
    click_toolbar(cx, "reply-alias-choice-1");
    assert_eq!(page(cx), ("Eva Stein agrees.".into(), 0));
}

/// A name with one place here and more in another document: the menu says that
/// it reaches those too, and "Only here" there leaves them alone.
#[gpui::test]
fn a_name_that_stands_elsewhere_is_changed_only_here_when_asked(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let names = [("Danno", Person), ("Daniel Okafor", Person)];
    let text = "Danno signed. Daniel Okafor paid.";
    let first = open_applied(&tabs, cx, dir.path(), "statement.md", text, &names);
    let project = new_project(&tabs, cx, first);
    let statement = active(&tabs, cx);
    let text = "Danno called.";
    let second = open_applied(&tabs, cx, dir.path(), "call.md", text, &names[..1]);
    move_tab(&tabs, cx, second, Some(&project));
    let call = active(&tabs, cx);
    let read = |view: &Entity<DocumentView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned())
    };
    assert_eq!(read(&call, cx), "PERSON_1 called.");
    call.update_in(cx, |view, window, cx| {
        view.open_card("Danno", 0, window, cx);
        view.type_in_card("person_2", window, cx);
    });
    draw(cx);
    click_toolbar(cx, "scope-0");
    let row = cx.debug_bounds("target-2").expect("the other name");
    cx.simulate_click(row.center(), Default::default());
    cx.run_until_parked();
    assert_eq!(read(&call, cx), "PERSON_2 called.");
    assert_eq!(read(&statement, cx), "PERSON_1 signed. PERSON_2 paid.");
    // He stands nowhere else here: the card and the list say who it is now.
    let called = |cx: &mut VisualTestContext| {
        call.read_with(cx, |view, _| {
            let name = view.place_of("Danno", 0).name;
            view.pii.shown().name(name).unwrap().words().to_string()
        })
    };
    assert_eq!(called(cx), "Daniel Okafor");
    draw(cx);
    assert!(cx.debug_bounds("direct-same-as").is_some());

    // Put there by hand, it starts with itself alone. Separate is for all.
    let menu = |typed: &str, cx: &mut VisualTestContext| {
        call.update_in(cx, |view, window, cx| {
            view.close_pii_popup(&crate::review::PiiClosePopup, window, cx);
        });
        cx.run_until_parked();
        call.update_in(cx, |view, window, cx| {
            view.open_card("Danno", 0, window, cx);
            assert!(view.is_only_here());
            view.type_in_card(typed, window, cx);
        });
        draw(cx);
        assert!(cx.debug_bounds("direct-separate").is_none());
        click_toolbar(cx, "scope-2");
        draw(cx);
    };
    // The word in every alias finds nobody.
    menu("person", cx);
    assert!(cx.debug_bounds("target-1").is_none());
    menu("person_1", cx);
    let row = cx.debug_bounds("target-1").expect("the other name");
    cx.simulate_click(row.center(), Default::default());
    cx.run_until_parked();
    assert_eq!(read(&call, cx), "PERSON_1 called.");
    assert_eq!(read(&statement, cx), "PERSON_1 signed. PERSON_1 paid.");
    assert_eq!(called(cx), "Danno");
    menu("person", cx);
    click_toolbar(cx, "direct-separate");
    assert_eq!(read(&call, cx), "PERSON_2 called.");
    assert_eq!(read(&statement, cx), "PERSON_1 signed. PERSON_2 paid.");
}
