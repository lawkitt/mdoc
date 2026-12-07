//! The Project page's names list: an unused name, a duplicate pair in two
//! categories with Merge, Merge asking for one category, a merged name with
//! Unmerge, the alias refusal under a row, and Forget's question.
//! The scenes forget the names they add, so the Project's list shows as it
//! did.
use crate::names::Names;
use crate::workspace::headless_renders::{Driver, Result};
use mdoc_pii::Category;
use serde_json::json;

/// On the Project page's names, after its plain capture.
pub(in crate::workspace::headless_renders) fn scenes(d: &mut Driver, id: &str) -> Result<()> {
    let page = || json!({"project_page": true});
    let kept = d.change(|w, _, _| w.project_names(id))?;
    let names = kept.ok_or("the fixture Project's names")?;
    let alias_of = |alias: &str| {
        (names.names().into_iter())
            .find(|n| n.alias == alias)
            .ok_or(format!("the fixture's {alias}"))
    };
    let person = alias_of("PERSON_1")?.id;
    let org = alias_of("ORG_1")?;
    let wording = (org.wordings.first())
        .map(|(_, w)| w.to_string())
        .ok_or("ORG_1's wording")?;
    let org = org.id;

    // Decision 34: a name no document uses.
    let harbor = add(d, id, Category::Organization, "Harbor Logistics GmbH")?;
    d.capture_with("project-names-unused", page())?;

    // Decisions 25 and 75: ORG_1's wording again, as a Person.
    let twin = add(d, id, Category::Person, &wording)?;
    d.capture_with("project-names-duplicate", page())?;

    // Decision 48: Merge asks for one category first.
    d.change(|w, _, cx| w.merge_project_name(id, &twin, &org, cx))?;
    d.capture_with("project-names-merge-category", page())?;
    // #607: once merged, the name shows under ORG_1 with Unmerge.
    d.change(|w, _, cx| {
        w.recategorize_project_name(id, &twin, Category::Organization, cx);
        w.merge_project_name(id, &twin, &org, cx);
    })?;
    d.capture_with("project-names-merged", page())?;

    // Decision 27: ORG_1 holds the alias; no "Use it anyway".
    d.change(|w, window, cx| {
        w.start_name_rename(id, &person, "PERSON_1", window, cx);
        let page = w.project_ui.page.as_ref().ok_or("the Project page")?;
        let input = page.rename_state().0.ok_or("the Rename field")?;
        input.update(cx, |input, cx| input.set_value("ORG_1".to_string(), cx));
        w.commit_name_rename(id, window, cx);
        Ok::<_, String>(())
    })??;
    d.capture_with("project-names-alias-held", page())?;
    d.change(|w, window, cx| w.cancel_name_rename(window, cx))?;

    // Decision 39: Forget asks first; Cancel.
    d.change(|w, window, cx| w.confirm_forget_project_identity(id, &org, "ORG_1", window, cx))?;
    d.capture_with("confirm-forget-project-name", page())?;
    d.key("escape")?;

    d.change(|w, _, cx| {
        w.unmerge_project_name(id, &twin, cx);
        w.forget_project_name(id, &twin, cx);
        w.forget_project_name(id, &harbor, cx);
    })?;
    d.settle()
}

/// A new name of Project `id` that no document refers to; its id.
fn add(d: &mut Driver, id: &str, category: Category, wording: &str) -> Result<String> {
    let name = d.change(|w, _, cx| {
        let names = w.project_names(id).ok_or("the fixture Project's names")?;
        let made = (names.new_name(category, &[wording], None))
            .map_err(|e| format!("{e:?}"))?;
        w.project_names_changed(id, cx);
        made.first()
            .map(|made| made.name.clone())
            .ok_or_else(|| "the new name".to_string())
    })??;
    d.settle()?;
    Ok(name)
}
