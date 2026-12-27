//! "Same as…" means anybody of the Project, also one who stands only in its
//! other documents.
use crate::workspace::tests::*;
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
