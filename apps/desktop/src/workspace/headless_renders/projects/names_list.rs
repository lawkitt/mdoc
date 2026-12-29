//! The Names tab's details: a name in no document, one with the same words in
//! another category with Merge, Merge asking for one category, a merged name
//! with Separate, a refused label, and Forget's question.
//! The scenes forget the names they add, so the Project's list shows as it
//! did.
use crate::workspace::headless_renders::{Driver, Result};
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

    // The firm's words again, as a Person.
    let twin = add(d, id, Category::Person, wording)?;
    d.capture_with("project-names-duplicate", page())?;

    // Merge asks for one category first.
    d.change(|w, window, cx| w.merge_project_name(id, twin, org.number, window, cx))?;
    d.capture_with("project-names-merge-category", page())?;
    // #607: once merged, the name shows under the firm with Separate.
    d.change(|w, window, cx| {
        w.recategorize_project_name(id, twin, Category::Organization, cx);
        w.merge_project_name(id, twin, org.number, window, cx);
    })?;
    let says = format!("ORG_{twin} is now {}", org.alias);
    let merged = json!({"project_page": true, "move_toast": says});
    d.capture_with("project-names-merged", merged)?;
    d.change(|w, _, cx| w.dismiss_toast(cx))?;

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
        w.separate_project_name(id, twin, cx);
        for name in [twin, harbor] {
            let names = w.project_names(id).ok_or("the fixture Project's names")?;
            let asked = names.row(name).ok_or("the added name")?.listed();
            w.forget_project_name(id, name, &asked, cx)
                .map_err(|e| e.to_string())?;
        }
        Ok::<_, String>(())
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
