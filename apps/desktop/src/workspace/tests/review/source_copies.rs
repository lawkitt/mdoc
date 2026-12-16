//! A copy from the source pane (#1561) is the original file's text: marked
//! as a hand copy holding a name is, unless every place it stands in the
//! Markdown checks clean.
use crate::review::restored_clipboard::is_restored;
use crate::workspace::tests::*;
use mdoc_pii::Category::{Organization, Person};

const TEXT: &str = "Anna Petrova met Northwind Traders Ltd. Boris Ivanov signed.";

/// A one-page PDF drawing `line` in Helvetica, written here so the test
/// needs no document but its own.
pub(super) fn one_line_pdf(line: &str) -> Vec<u8> {
    let content = format!("BT /F1 12 Tf 40 700 Td ({line}) Tj ET");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
         /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>"
            .to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n{object}\nendobj\n", i + 1).bytes());
    }
    let xref = pdf.len();
    pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for offset in offsets {
        pdf.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    pdf.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .bytes(),
    );
    pdf
}

/// Select the whole Original and press ⌘C / Ctrl+C: what the clipboard then
/// holds, and whether it is marked.
pub(super) fn copy_original(
    view: &Entity<DocumentView>,
    cx: &mut VisualTestContext,
) -> (String, bool) {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
    let pdf = cx.update(|_, cx| view.read(cx).preview.pdf().cloned().unwrap());
    let focus = pdf.read_with(cx, |pdf, cx| pdf.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_keystrokes("secondary-a secondary-c");
    cx.run_until_parked();
    let item = cx.read_from_clipboard().unwrap();
    (item.text().unwrap(), is_restored(&item))
}

/// Import a one-line PDF of `line` as `name` and open its Original.
pub(super) fn imported(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    dir: &std::path::Path,
    name: &str,
    line: &str,
) -> Entity<DocumentView> {
    let source = dir.join(name);
    std::fs::write(&source, one_line_pdf(line)).unwrap();
    tabs.update_in(cx, |tabs, window, cx| tabs.open_path(source, window, cx));
    cx.run_until_parked();
    let view = active(tabs, cx);
    cx.dispatch_action(Import);
    cx.run_until_parked();
    let markdown = cx.update(|_, cx| view.read(cx).editor.read(cx).text().to_owned());
    assert!(markdown.contains(line), "imported: {markdown:?}");
    // Beside the text: Compare is explicit, so the import leaves it shut.
    view.update_in(cx, |view, window, cx| {
        if !view.preview.visible() {
            view.toggle_preview(window, cx);
        }
    });
    cx.run_until_parked();
    draw(cx);
    view
}

/// Find names in `view`: the detector finds `names` (category, wording)
/// wherever they stand.
pub(super) fn find_names(
    view: &Entity<DocumentView>,
    cx: &mut VisualTestContext,
    names: &[(mdoc_pii::Category, &str)],
) {
    view.update(cx, |view, cx| {
        let text = view.editor.read(cx).text().to_owned();
        let found = (names.iter())
            .flat_map(|(category, name)| {
                text.match_indices(name)
                    .map(|(start, _)| mdoc_pii::Detection {
                        range: start..start + name.len(),
                        category: *category,
                        score: 1.,
                        recognizer: mdoc_pii::Recognizer::Model,
                    })
            })
            .collect();
        view.scan_finding(found, cx);
    });
    cx.run_until_parked();
}

/// Done when: a copy from the Original is marked before its document was
/// scanned and once its names are replaced (the Markdown holds them no
/// more), and plain where the Markdown holds its words clean.
#[gpui::test]
fn a_copy_from_the_original_is_marked_unless_the_markdown_holds_it_clean(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));

    let plain = "The lease ends in the spring.";
    let lease = imported(&tabs, cx, dir.path(), "lease.pdf", plain);
    assert_eq!(
        copy_original(&lease, cx),
        (plain.into(), true),
        "never scanned"
    );
    find_names(&lease, cx, &[]);
    assert_eq!(
        copy_original(&lease, cx),
        (plain.into(), false),
        "scanned, clean"
    );

    let contract = imported(&tabs, cx, dir.path(), "contract.pdf", TEXT);
    find_names(
        &contract,
        cx,
        &[
            (Person, "Anna Petrova"),
            (Organization, "Northwind Traders Ltd"),
        ],
    );
    assert!(
        cx.update(|_, cx| contract.read(cx).pii.review().remaining()) > 0,
        "names found"
    );
    assert_eq!(
        copy_original(&contract, cx),
        (TEXT.into(), true),
        "names pending"
    );
    contract.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        copy_original(&contract, cx),
        (TEXT.into(), true),
        "the names it holds are replaced in the Markdown"
    );
}

/// Done when: a replaced name copied from the Original is marked even where
/// the Markdown still holds its letters inside another word.
#[gpui::test]
fn a_replaced_name_inside_another_word_copies_marked(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let view = imported(&tabs, cx, dir.path(), "note.pdf", "Ann");
    find_names(&view, cx, &[(Person, "Ann")]);
    view.update_in(cx, |view, window, cx| {
        view.apply_all_pii(&PiiApplyAll, window, cx)
    });
    cx.run_until_parked();
    // The user writes a word that holds the name's letters.
    let editor = cx.update(|_, cx| view.read(cx).editor.clone());
    let end = editor.read_with(cx, |e, _| e.text().trim_end().len());
    let focus = editor.read_with(cx, |e, cx| e.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    editor.update(cx, |e, cx| e.set_selection(end..end, cx));
    cx.simulate_input(" Annual report.");
    // Its edit scan finds nothing new.
    *crate::review::TEST_SCAN.lock().unwrap() = Some(|_| Vec::new());
    wait(cx, 1600);
    wait(cx, 1600);
    let markdown = editor.read_with(cx, |e, _| e.text().to_owned());
    assert!(
        markdown.contains("Annual") && !markdown.contains("Ann "),
        "{markdown:?}"
    );
    assert_eq!(copy_original(&view, cx), ("Ann".into(), true));
}

/// Done when: a copy from the Original still waiting for its pages never
/// lands over a clipboard write the app made meanwhile, however it was
/// started (here Copy for AI as an action, with no keystroke or press).
#[gpui::test]
fn a_waiting_copy_never_replaces_a_later_copy_for_ai(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let (tabs, cx) = boot_home(cx, Session::default());
    cx.simulate_resize(size(px(1400.), px(850.)));
    let lease = imported(
        &tabs,
        cx,
        dir.path(),
        "lease.pdf",
        "The lease ends in the spring.",
    );
    find_names(&lease, cx, &[]);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
    let pdf = cx.update(|_, cx| lease.read(cx).preview.pdf().cloned().unwrap());
    pdf.update(cx, |pdf, cx| {
        pdf.select_all(cx);
        pdf.copy(cx);
    });
    cx.dispatch_action(crate::review::CopyForAi);
    cx.run_until_parked();
    let copied = cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap());
    let markdown = cx.update(|_, cx| lease.read(cx).editor.read(cx).text().to_owned());
    assert_ne!(copied, "before", "Copy for AI copied");
    assert!(
        copied.contains(markdown.trim()) && copied != "The lease ends in the spring.",
        "Copy for AI's text stays: {copied:?}"
    );
}
