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
