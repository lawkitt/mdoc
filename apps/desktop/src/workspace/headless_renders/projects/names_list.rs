//! The Names tab's details: a name in no document, Change category, Add name
//! with words that are known, a refused label, and Forget's question.
//! The scenes forget the name they add, so the Project's list shows as it did.
use crate::workspace::headless_renders::{Driver, Result};
use crate::workspace::object_menu::MenuOf;
use gpui::px;
use mdoc_pii::{Category, rules::Number};
use mdoc_vault::Owner;
use serde_json::json;

/// On the Project page's names, after its plain capture.
pub(in crate::workspace::headless_renders) fn scenes(d: &mut Driver, id: &str) -> Result<()> {
    let page = || json!({"project_page": true});
    let kept = d.change(|w, _, _| w.project_names(id))?;
    let names = kept.ok_or("the fixture Project's names")?;
    let alias_of = |alias: &str| {
        (names.rows.iter())
            .map(|row| &row.name)
            .find(|one| one.alias.starts_with(alias))
            .ok_or(format!("the fixture's {alias}"))
    };
    let person = alias_of("PERSON_")?.clone();
    let org = alias_of("ORG_")?.clone();
    let wording = org.words.first().ok_or("the firm's words")?;

    // A name no document uses.
    let harbor = add(d, id, Category::Organization, "Harbor Logistics GmbH")?;
    d.capture_with("project-names-unused", page())?;

    // Its categories, each with the alias that it would give.
    d.change(|w, window, cx| {
        let of = MenuOf::NameCategory(id.to_owned(), Some(org.number));
        w.choose_name(org.number, cx);
        w.open_object_menu(of, gpui::point(px(1180.), px(170.)), true, window, cx)
    })?;
    d.capture_with("project-names-category", page())?;
    d.key("escape")?;

    // Add name knows the words already.
    d.change(|w, window, cx| {
        w.toggle_add_name(window, cx);
        let page = w.project_ui.page.as_ref().ok_or("the Project page")?;
        let add = page.add_field().clone();
        add.update(cx, |input, cx| input.set_value(wording.clone(), cx));
        cx.notify();
        Ok::<_, String>(())
    })??;
    d.capture_with("project-names-add-known", page())?;
    d.change(|w, window, cx| w.toggle_add_name(window, cx))?;

    // A label no alias can have.
    d.change(|w, window, cx| {
        w.choose_name(person.number, cx);
        w.start_name_rename(id, person.number, &person.alias, window, cx);
        let page = w.project_ui.page.as_ref().ok_or("the Project page")?;
        let input = page.rename_state().0.ok_or("the Rename field")?;
        input.update(cx, |input, cx| input.set_value("123".to_string(), cx));
        w.commit_name_rename(id, window, cx);
        Ok::<_, String>(())
    })??;
    d.capture_with("project-names-no-label", page())?;
    d.change(|w, window, cx| w.cancel_name_rename(window, cx))?;

    // Decision 39: Forget asks first; Cancel.
    d.change(|w, window, cx| w.ask_forget_project_name(id, org.number, false, window, cx))?;
    d.capture_with("confirm-forget-project-name", page())?;
    d.key("escape")?;

    d.change(|w, _, cx| {
        let names = w.project_names(id).ok_or("the fixture Project's names")?;
        let asked = names.row(harbor).ok_or("the added name")?.listed();
        (w.forget_project_name(id, harbor, &asked, cx)).map_err(|e| e.to_string())
    })??;
    d.settle()
}

/// A new name of Project `id` that no document has; its number.
fn add(d: &mut Driver, id: &str, category: Category, words: &str) -> Result<Number> {
    let name = d.change(|w, _, cx| {
        let vault = w.vault.vault().ok_or("the fixture Vault")?;
        let owner = Owner::Project(id.to_owned());
        let (name, _) = (vault.act_on_names(&owner, None, |p| p.add_name(category, words)))
            .map_err(|e| e.to_string())?;
        w.project_names_changed(id, cx);
        w.choose_name(name, cx);
        Ok::<_, String>(name)
    })??;
    d.settle()?;
    Ok(name)
}
