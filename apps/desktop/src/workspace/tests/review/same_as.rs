//! "Same as…" means anybody of the Project, also one who stands only in its
//! other documents.
use crate::workspace::{PasteAiResponse, tests::*};
use mdoc_pii::Category::{Organization, Person};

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
        &[],
    );
    let eva = list.row(2).unwrap();
    assert_eq!(eva.words().next().as_deref(), Some("Eva Stein"));
    assert!(list.asked(eva).is_none());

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
    click_toolbar(cx, "reply-alias-choice-0");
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

/// Two who still wait are joined by the card's question, and Undo takes that
/// back: nobody is joined any more, and the message says nothing of it.
#[gpui::test]
fn the_message_of_a_join_goes_with_undo(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let first = open_applied(&tabs, cx, dir.path(), "a.md", "Nothing here.", &[]);
    let project = new_project(&tabs, cx, first);
    let text = "Hartley Heating called. Hartley-Heating did not.";
    let second = open_applied(&tabs, cx, dir.path(), "b.md", text, &[]);
    move_tab(&tabs, cx, second, Some(&project));
    let view = active(&tabs, cx);
    let names = [
        ("Hartley Heating", Organization),
        ("Hartley-Heating", Organization),
    ];
    view.update_in(cx, |view, window, cx| {
        view.scan_names(&names, cx);
        let asked = view.asked_names()[0];
        let words = view.pii.shown().name(asked).unwrap().words().to_string();
        view.open_card(&words, 0, window, cx);
    });
    cx.run_until_parked();
    click_toolbar(cx, "direct-same-0");
    draw(cx);
    let said = |cx: &mut VisualTestContext| {
        let texts = tabs.read_with(cx, |tabs, _| tabs.toasts.texts());
        texts.iter().any(|text| text.contains("is now"))
    };
    let read = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned())
    };
    assert_eq!(read(cx), "ORG_1 called. ORG_1 did not.");
    assert!(said(cx));
    view.update_in(cx, |view, window, cx| {
        (view.editor).update(cx, |editor, cx| editor.undo_step(window, cx));
    });
    cx.run_until_parked();
    draw(cx);
    assert_eq!(read(cx), text);
    assert!(!said(cx), "the message stays after Undo");
}

/// Two brothers whom the Project knows by full names, in `first`, and Samuel
/// twice in another document, which shows.
fn brothers<'a>(
    cx: &'a mut TestAppContext,
    dir: &std::path::Path,
) -> (
    Entity<Workspace>,
    [Entity<DocumentView>; 2],
    String,
    &'a mut VisualTestContext,
) {
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let names = [("Samuel Okafor", Person), ("Daniel Okafor", Person)];
    let text = "Samuel Okafor signed. Daniel Okafor paid.";
    let first = open_applied(&tabs, cx, dir, "statement.md", text, &names);
    let project = new_project(&tabs, cx, first);
    let statement = active(&tabs, cx);
    let text = "Samuel Okafor rang. Samuel Okafor wrote.";
    let second = open_applied(&tabs, cx, dir, "call.md", text, &names[..1]);
    move_tab(&tabs, cx, second, Some(&project));
    let call = active(&tabs, cx);
    (tabs, [statement, call], project, cx)
}

fn read(view: &Entity<DocumentView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.editor.read(cx).text().to_owned())
}

fn toasts(tabs: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    draw(cx);
    tabs.read_with(cx, |tabs, _| tabs.toasts.texts())
}

/// "Same as…" between two known by full names corrects these places: both of
/// this document, in one step, and nothing in the other one.
#[gpui::test]
fn two_known_people_are_not_joined_from_a_place(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, [statement, call], project, cx) = brothers(cx, dir.path());
    assert_eq!(read(&call, cx), "PERSON_1 rang. PERSON_1 wrote.");
    let choose = |whom: u64, cx: &mut VisualTestContext| {
        call.update_in(cx, |view, window, cx| {
            view.open_card("Samuel Okafor", 0, window, cx);
            view.type_in_card(&format!("person_{whom}"), window, cx);
        });
        draw(cx);
        click_toolbar(cx, format!("target-{whom}").leak());
    };
    choose(2, cx);
    assert_eq!(read(&call, cx), "PERSON_2 rang. PERSON_2 wrote.");
    assert_eq!(read(&statement, cx), "PERSON_1 signed. PERSON_2 paid.");
    let says = "Samuel Okafor is now Daniel Okafor in these 2 places";
    assert!(toasts(&tabs, cx).iter().any(|text| text == says));
    let names = project_names(&tabs, cx, &project);
    assert!((names.iter().filter(|name| name.number < 3)).all(|name| name.into.is_none()));

    click_toolbar(cx, "move-toast-undo");
    assert_eq!(read(&call, cx), "PERSON_1 rang. PERSON_1 wrote.");
    assert!(toasts(&tabs, cx).iter().all(|text| text != says));

    // The document's own Undo takes the message away, too.
    choose(2, cx);
    call.update_in(cx, |view, window, cx| {
        (view.editor).update(cx, |editor, cx| editor.undo_step(window, cx));
    });
    assert!(
        toasts(&tabs, cx)
            .iter()
            .all(|text| !text.contains("in these"))
    );
}

/// Separate takes back the newest join first, and says which.
#[gpui::test]
fn separate_names_the_join_that_it_takes_back(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let names = [
        ("Okafor", Person),
        ("Samuel Reed", Person),
        ("Daniel Blum", Person),
    ];
    let text = "Okafor rang. Samuel Reed wrote. Daniel Blum paid.";
    let tab = open_applied(&tabs, cx, dir.path(), "a.md", text, &names);
    let project = new_project(&tabs, cx, tab);
    let view = active(&tabs, cx);
    let vault = vault(&tabs, cx);
    let owner = mdoc_vault::Owner::Project(project.clone());
    for (name, into) in [(1, 2), (2, 3)] {
        let join = |names: &mut mdoc_pii::rules::Project<'_>| names.combine(name, into);
        vault.act_on_names(&owner, None, join).unwrap();
    }
    tabs.update(cx, |tabs, cx| tabs.project_names_changed(&project, cx));
    assert_eq!(
        read(&view, cx),
        "PERSON_3 rang. PERSON_3 wrote. PERSON_3 paid."
    );
    let separate = |cx: &mut VisualTestContext| {
        view.update_in(cx, |view, window, cx| {
            view.open_card("Okafor", 0, window, cx);
            view.type_in_card("person", window, cx);
        });
        draw(cx);
        click_toolbar(cx, "direct-separate");
    };
    separate(cx);
    assert_eq!(
        read(&view, cx),
        "PERSON_2 rang. PERSON_2 wrote. PERSON_3 paid."
    );
    // Whom the user chose keeps the places given to them.
    view.update_in(cx, |view, window, cx| {
        view.open_card("Daniel Blum", 0, window, cx);
        view.type_in_card("person_2", window, cx);
    });
    draw(cx);
    click_toolbar(cx, "target-2");
    separate(cx);
    assert_eq!(
        read(&view, cx),
        "PERSON_1 rang. PERSON_2 wrote. PERSON_2 paid."
    );
}

/// The same right after Undo, before a save tells the Project again who
/// stands only in this document.
#[gpui::test]
fn known_people_stay_two_right_after_undo(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, [statement, call], _, cx) = brothers(cx, dir.path());
    tabs.update_in(cx, |tabs, window, cx| tabs.navigate(true, window, cx));
    let choose = |from: &str, whom: u64, cx: &mut VisualTestContext| {
        statement.update_in(cx, |view, window, cx| {
            view.open_card(from, 0, window, cx);
            view.type_in_card(&format!("person_{whom}"), window, cx);
        });
        draw(cx);
        click_toolbar(cx, format!("target-{whom}").leak());
    };
    choose("Daniel Okafor", 1, cx);
    wait(cx, 3000);
    statement.update_in(cx, |view, window, cx| {
        (view.editor).update(cx, |editor, cx| editor.undo_step(window, cx));
        view.close_pii_popup(&crate::review::PiiClosePopup, window, cx);
    });
    choose("Samuel Okafor", 2, cx);
    assert_eq!(read(&statement, cx), "PERSON_2 signed. PERSON_2 paid.");
    assert_eq!(read(&call, cx), "PERSON_1 rang. PERSON_1 wrote.");
}

/// Two are called Okafor, and another letter has somebody of that name alone.
/// In the card of a letter that waits for Replace, Samuel gets its places, by
/// "Same as…" and by "Same person", and Undo takes them back.
#[gpui::test]
fn a_surname_of_two_is_given_in_this_letter_alone(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, _, project, cx) = brothers(cx, dir.path());
    let names = [("Okafor", Person)];
    let text = "Okafor cut the hedge.";
    let tab = open_applied(&tabs, cx, dir.path(), "hedge.md", text, &names);
    move_tab(&tabs, cx, tab, Some(&project));
    let hedge = active(&tabs, cx);
    let before = read(&hedge, cx);
    let text = "Okafor put the bins out. The bill went to Okafor.";
    let tab = open_applied(&tabs, cx, dir.path(), "bins.md", text, &[]);
    move_tab(&tabs, cx, tab, Some(&project));
    let bins = active(&tabs, cx);
    bins.update_in(cx, |view, _, cx| view.scan_names(&names, cx));
    for same_as in [true, false] {
        wait(cx, 1000);
        bins.update_in(cx, |view, window, cx| {
            view.open_card("Okafor", 0, window, cx);
            if same_as {
                view.type_in_card("person_1", window, cx);
            }
        });
        draw(cx);
        let choose = if same_as { "target-1" } else { "direct-same-1" };
        click_toolbar(cx, choose);
        let his = "PERSON_1 put the bins out. The bill went to PERSON_1.";
        assert_eq!(read(&bins, cx), his, "{choose}");
        assert_eq!(read(&hedge, cx), before, "{choose}");
        let said = |text: &String| text.contains("Samuel Okafor in these 2 places");
        assert!(toasts(&tabs, cx).iter().any(said), "{choose}");
        click_toolbar(cx, "move-toast-undo");
        assert_eq!(read(&bins, cx), text, "{choose}");
        assert_eq!(read(&hedge, cx), before, "{choose}");
        bins.update_in(cx, |view, window, cx| {
            view.close_pii_popup(&crate::review::PiiClosePopup, window, cx);
        });
    }
}

/// "Not the same" is about all of a name, so "Only here" hides it. It says so, and Undo asks again, before the names have numbers and after.
#[gpui::test]
fn not_the_same_is_said_and_taken_back(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let first = open_applied(&tabs, cx, dir.path(), "a.md", "Nothing here.", &[]);
    let project = new_project(&tabs, cx, first);
    let text = "Hartley Heating met Hartley-Heating. Hartley Heating met Hartley-Heating.";
    let second = open_applied(&tabs, cx, dir.path(), "b.md", text, &[]);
    move_tab(&tabs, cx, second, Some(&project));
    let view = active(&tabs, cx);
    let names = [
        ("Hartley Heating", Organization),
        ("Hartley-Heating", Organization),
    ];
    view.update(cx, |view, cx| view.scan_names(&names, cx));
    for replaced in [false, true] {
        if replaced {
            view.update_in(cx, |view, window, cx| {
                view.apply_all_pii(&crate::review::PiiApplyAll, window, cx)
            });
        }
        view.update_in(cx, |view, window, cx| {
            let asked = view.asked_names()[0];
            let words = view.pii.shown().name(asked).unwrap().words().to_string();
            view.open_card(&words, 0, window, cx);
            view.only_here();
        });
        draw(cx);
        assert!(cx.debug_bounds("direct-not-the-same").is_none());
        click_toolbar(cx, "scope-2");
        click_toolbar(cx, "direct-not-the-same");
        let asked =
            |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.asked_names().len());
        assert_eq!(asked(cx), 0, "{replaced}");
        let said = |text: &String| text.contains("stays on its own");
        assert!(toasts(&tabs, cx).iter().any(said), "{replaced}");
        click_toolbar(cx, "move-toast-undo");
        assert_eq!(asked(cx), 1, "{replaced}");
        assert!(!toasts(&tabs, cx).iter().any(said), "{replaced}");
        let kept = tabs.read_with(cx, |tabs, _| {
            tabs.projects.project(&project).unwrap().dismissed.len()
        });
        assert_eq!(kept, 0, "{replaced}");
        view.update_in(cx, |view, window, cx| {
            view.close_pii_popup(&crate::review::PiiClosePopup, window, cx);
        });
        wait(cx, 1000);
    }
}

/// Replace comes where Find names was: a press meant for that one does
/// nothing.
#[gpui::test]
fn replace_takes_no_press_meant_for_find_names(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = "Samuel Okafor rang.";
    open_applied(&tabs, cx, dir.path(), "call.md", text, &[]);
    let view = active(&tabs, cx);
    draw(cx);
    view.update(cx, |view, cx| {
        view.scan_names(&[("Samuel Okafor", Person)], cx)
    });
    click_toolbar(cx, "primary-apply");
    assert_eq!(read(&view, cx), text);
    wait(cx, 600);
    click_toolbar(cx, "primary-apply");
    assert_eq!(read(&view, cx), "PERSON_1 rang.");
}

/// #2328: with "Only here" the card still asks, and Same person counts for that
/// place alone.
#[gpui::test]
fn same_person_only_here_is_for_one_place(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, [statement, call], project, cx) = brothers(cx, dir.path());
    let text = "Okafor put the bins out. The bill went to Okafor.";
    let tab = open_applied(&tabs, cx, dir.path(), "bins.md", text, &[]);
    move_tab(&tabs, cx, tab, Some(&project));
    let bins = active(&tabs, cx);
    bins.update(cx, |view, cx| view.scan_names(&[("Okafor", Person)], cx));
    wait(cx, 1000);
    bins.update_in(cx, |view, window, cx| {
        view.open_card("Okafor", 1, window, cx)
    });
    click_toolbar(cx, "scope-0");
    click_toolbar(cx, "direct-same-1");
    let his = "Okafor put the bins out. The bill went to PERSON_1.";
    assert_eq!(read(&bins, cx), his);
    assert_eq!(read(&statement, cx), "PERSON_1 signed. PERSON_2 paid.");
    assert_eq!(read(&call, cx), "PERSON_1 rang. PERSON_1 wrote.");
    let said = "Okafor is now Samuel Okafor in this place";
    assert!(toasts(&tabs, cx).iter().any(|text| text == said));
    click_toolbar(cx, "move-toast-undo");
    assert_eq!(read(&bins, cx), text);
}

/// #2328: Compare in the list goes with its question. After the answer, Escape
/// leaves the keys in the list, and Tab writes nothing into the text.
#[gpui::test]
fn escape_after_an_answer_goes_back_to_the_list(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.update(|_, cx| crate::bind_all_keys(cx));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = "Hartley Heating met Hartley-Heating.";
    open_applied(&tabs, cx, dir.path(), "a.md", text, &[]);
    let view = active(&tabs, cx);
    let names = [
        ("Hartley Heating", Organization),
        ("Hartley-Heating", Organization),
    ];
    view.update_in(cx, |view, window, cx| {
        view.scan_names(&names, cx);
        view.inspector = crate::document::Inspector::Review;
        if !view.replacements_open() {
            view.toggle_replacements_panel(window, cx);
        }
    });
    wait(cx, 500);
    let asked = view.read_with(cx, |view, _| view.asked_names()[0]);
    click_toolbar(cx, format!("may-be-compare-{asked}").leak());
    wait(cx, 600);
    click_toolbar(cx, "direct-not-the-same");
    assert!(view.read_with(cx, |view, _| view.asked_names().is_empty()));
    wait(cx, 600);
    key(cx, "escape");
    assert!(view.read_with(cx, |view, _| view.pii.popup().is_none()));
    // The list's Return opens the card again.
    key(cx, "enter");
    assert!(view.read_with(cx, |view, _| view.pii.popup().is_some()));
    key(cx, "escape");
    key(cx, "tab");
    assert_eq!(read(&view, cx), text);
}

/// #2328: on the choice between all places and this one an arrow key chooses,
/// and the card stays on its name.
#[gpui::test]
fn an_arrow_key_chooses_between_all_places_and_this_one(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.update(|_, cx| crate::bind_all_keys(cx));
    cx.simulate_resize(size(px(1400.), px(850.)));
    let text = "Samuel Okafor rang. Samuel Okafor wrote.";
    open_applied(&tabs, cx, dir.path(), "call.md", text, &[]);
    let view = active(&tabs, cx);
    view.update(cx, |view, cx| {
        view.scan_names(&[("Samuel Okafor", Person)], cx)
    });
    view.update_in(cx, |view, window, cx| {
        view.open_card("Samuel Okafor", 0, window, cx)
    });
    click_toolbar(cx, "scope-2");
    let mut only_here = |keys: &str| {
        key(cx, keys);
        view.read_with(cx, |view, _| view.is_only_here())
    };
    assert!(only_here("right"));
    assert!(!only_here("left"));
    assert!(only_here("right"));
    key(cx, "enter");
    assert_eq!(read(&view, cx), "PERSON_1 rang. Samuel Okafor wrote.");
}
