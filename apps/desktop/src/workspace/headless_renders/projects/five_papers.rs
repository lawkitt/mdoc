//! The Names tab with the five invented papers of milestone 29 (#2145): the
//! list beside a name, a search by a spelling, one spelling's places, and
//! the smallest window's list and details; one place in its document, and
//! Back.
use crate::names::sentences;
use crate::ui::tokens;
use crate::workspace::headless_renders::{Driver, HEIGHT, Result, WIDTH, languages};
use crate::workspace::projects::project_page::Segment;
use mdoc_pii::{
    Category,
    rules::{Number, Refused},
};
use mdoc_store::{document_id::VaultId, settings::InterfaceSize};
use mdoc_vault::{NewProject, Owner, Vault};
use serde_json::json;
use std::ops::Range;

const PAPERS: &str = include_str!("five_papers.md");

pub(in crate::workspace::headless_renders) fn scenes(d: &mut Driver) -> Result<()> {
    let page = || json!({"project_page": true});
    let (id, daniel) = d.change(|w, window, cx| {
        let vault = w.vault.vault().cloned().ok_or("the fixture Vault")?;
        let (id, daniel) = papers(&vault)?;
        w.projects
            .put(vault.project(&id).map_err(|e| e.to_string())?);
        w.open_project(&id, window, cx);
        w.show_project_segment(Segment::Names, cx);
        w.choose_name(daniel, cx);
        w.focus_names_list(window, cx);
        Ok::<_, String>((id, daniel))
    })??;
    d.capture_with("names-tab", page())?;
    let search = |d: &mut Driver, typed: &str| {
        d.change(|w, _, cx| {
            // Where the walk of the screen before left the details.
            w.choose_name(daniel + 1, cx);
            w.choose_name(daniel, cx);
            let page = w.project_ui.page.as_ref().ok_or("the Project page")?;
            let filter = page.filter().clone();
            filter.update(cx, |input, cx| input.set_value(typed.into(), cx));
            w.names_searched(cx);
            Ok::<_, String>(())
        })??;
        d.settle()
    };
    search(d, "dan")?;
    d.capture_with("names-tab-found", page())?;
    d.change(|w, _, cx| w.show_spelling(Some("Dan".into()), cx))?;
    d.capture_with("names-tab-spelling", page())?;
    // To a place in the invoice's table, and back to the same page.
    d.change(|w, window, cx| {
        let vault = w.vault.vault().cloned().ok_or("the fixture Vault")?;
        let documents = vault.documents_in(Some(&id));
        let invoice = documents
            .iter()
            .find(|one| one.title.starts_with("Invoice"));
        let invoice = invoice.ok_or("the invoice")?.id.clone();
        // As the invoice calls Daniel.
        let read = sentences(&vault, &id, &invoice, &[daniel + 14]);
        let read = read.map_err(|e| e.to_string())?.unwrap_or_default();
        let place = read.last().ok_or("its place")?.place;
        let document = VaultId::parse(&invoice).ok_or("the document's id")?;
        w.open_place(document, place, window, cx);
        Ok::<_, String>(())
    })??;
    let mut opened = false;
    for _ in 0..600 {
        d.settle()?;
        opened = d.change(|w, _, cx| {
            (w.active_view()).is_some_and(|view| view.read(cx).active_annotation().is_some())
        })?;
        if opened {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    if !opened {
        return Err("timed out waiting for the place".into());
    }
    d.capture_with("names-place", json!({"project_page": false}))?;
    d.change(|w, window, cx| w.navigate(true, window, cx))?;
    d.capture_with("names-tab-back", page())?;
    search(d, "")?;
    // Nobody joined yet: the questions, one after the other. "Okafor" of the
    // e-mails may be Daniel or Samuel, "D. Okafor" only Daniel; "Dan" is
    // nobody's short form.
    let [okafor, dan, d_okafor] = [daniel + 5, daniel + 9, daniel + 14];
    d.change(|w, window, cx| {
        for name in [dan, d_okafor] {
            w.separate_project_name(&id, name, cx);
        }
        w.choose_name(okafor, cx);
        w.focus_name_details(window, cx);
    })?;
    d.settle()?;
    d.capture_with("names-asked", page())?;
    d.change(|w, window, cx| {
        w.choose_name(d_okafor, cx);
        w.answer_same(d_okafor, daniel, window, cx)
    })?;
    d.settle()?;
    d.capture_with("names-answered", page())?;
    d.change(|w, window, cx| w.compare_names(dan, Some(daniel), window, cx))?;
    d.settle()?;
    d.capture_with("names-same-as", page())?;
    search(d, "danny")?;
    d.capture_with("names-nothing-found", page())?;
    search(d, "")?;
    d.resize(720., 480.)?;
    let narrow = || json!({"project_page": true, "viewport": [720., 480.]});
    let list = |d: &mut Driver| d.change(|w, window, cx| w.focus_names_list(window, cx));
    list(d)?;
    d.capture_with("names-tab-narrow", narrow())?;
    list(d)?;
    d.key("enter")?;
    d.capture_with("names-tab-narrow-details", narrow())?;
    d.change(|w, _, cx| w.choose_name(okafor, cx))?;
    languages::select(d, "ru")?;
    tokens::set_interface_size(InterfaceSize::Large);
    list(d)?;
    d.key("enter")?;
    d.capture_with("names-tab-large-ru", narrow())?;
    tokens::set_interface_size(InterfaceSize::Default);
    languages::select(d, "en")?;
    d.resize(WIDTH, HEIGHT)?;
    d.change(|w, window, cx| {
        let members = w.project_members(&id);
        let documents = mdoc_vault::ProjectDocuments::Delete;
        w.forget_project(&id, documents, members, window, cx);
    })?;
    d.settle()
}

/// The words of a paper with the ranges of its names, from "{3:Dan}".
fn read(marked: &str) -> (String, Vec<(Range<usize>, usize)>) {
    let (mut text, mut places) = (String::new(), Vec::new());
    let mut rest = marked;
    while let Some((before, tail)) = rest.split_once('{') {
        let (name, after) = tail.split_once('}').expect("a name ends");
        let (number, words) = name.split_once(':').expect("a name's number");
        text.push_str(before);
        let start = text.len();
        text.push_str(words);
        places.push((start..text.len(), number.parse().expect("a number")));
        rest = after;
    }
    text.push_str(rest);
    (text, places)
}

/// A Project with the papers, their names replaced and Daniel Okafor's joined.
fn papers(vault: &Vault) -> Result<(String, Number)> {
    let failed = |error: mdoc_vault::VaultError| error.to_string();
    let project = NewProject {
        name: "Okafor flat repairs".into(),
        ..Default::default()
    };
    let id = vault.create_project(project).map_err(failed)?.id;
    let owner = Owner::Project(id.clone());
    // The Vault's next numbers: a paper's name 3 may be PERSON_69.
    let made = |names: &mut mdoc_pii::rules::Project<'_>| {
        let category = |number| match number {
            5 | 11 | 20 => Category::Organization,
            2 | 4 | 14 | 15 => Category::Address,
            7 => Category::Email,
            _ => Category::Person,
        };
        (1..=20)
            .map(|number| names.new_name(category(number), None))
            .collect::<std::result::Result<Vec<Number>, Refused>>()
    };
    let (numbers, _) = (vault.act_on_names(&owner, None, made)).map_err(failed)?;
    for paper in PAPERS.split("\n# ").skip(1) {
        let (title, body) = paper.split_once('\n').expect("a title");
        let (markdown, places) = read(body.trim());
        let new = mdoc_vault::NewDocument {
            project: Some(id.clone()),
            title: title.into(),
            source_kind: mdoc_vault::SourceKind::Markdown,
            origin: mdoc_vault::DocumentOrigin::Ordinary,
            markdown,
        };
        let document = vault.create_document(new).map_err(failed)?;
        let replace = |names: &mut mdoc_pii::rules::Project<'_>, d: &mut _| {
            // From the end, so that the places before stay where they are.
            for (range, number) in places.into_iter().rev() {
                names.assign(d, &[range], numbers[number - 1])?;
            }
            Ok::<_, Refused>(())
        };
        vault.act(&document.id, None, replace).map_err(failed)?;
    }
    let daniel = numbers[2];
    let joined = |names: &mut mdoc_pii::rules::Project<'_>| {
        names.combine(numbers[11], daniel)?;
        names.combine(numbers[16], daniel)
    };
    vault.act_on_names(&owner, None, joined).map_err(failed)?;
    Ok((id, daniel))
}
