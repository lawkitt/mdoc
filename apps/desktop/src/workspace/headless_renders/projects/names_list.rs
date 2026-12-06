//! The Project page's names list: an unused name, a duplicate pair in two
//! categories with Merge, Merge asking for one category, a merged name with
//! Unmerge, the alias refusal under a row, and Forget's question.
//! The scenes leave the fixture Project's names as they found them.
use crate::workspace::headless_renders::{Driver, Result};
use mdoc_pii::Category;
use mdoc_pii::restore::ExportedIdentity;
use serde_json::json;

const UNUSED: &str = "0123456789abcdef0123456789abcd01";
const TWIN: &str = "0123456789abcdef0123456789abcd02";

/// On the Project page's names, after its plain capture.
pub(in crate::workspace::headless_renders) fn scenes(d: &mut Driver, id: &str) -> Result<()> {
    let page = || json!({"project_page": true});
    let kept = d.change(|w, _, _| w.projects.project(id).map(|p| p.mapping.clone()))?;
    let kept = kept.ok_or("the fixture Project")?;
    let key_of = |alias: &str| {
        (kept.identities.iter())
            .find(|i| i.alias == alias)
            .map(|i| i.id.clone())
            .ok_or(format!("the fixture's {alias}"))
    };
    let (person, org) = (key_of("PERSON_1")?, key_of("ORG_1")?);
    let wording = (kept.identities.iter())
        .find(|i| i.id == org)
        .and_then(|i| i.originals.first().cloned())
        .ok_or("ORG_1's wording")?;

    // Decision 34: a name no document uses, as a fold brings one.
    let harbor = free_alias(&kept, "ORG");
    add(
        d,
        id,
        UNUSED,
        &harbor,
        Category::Organization,
        "Harbor Logistics GmbH",
    )?;
    d.capture_with("project-names-unused", page())?;

    // Decisions 25 and 75: ORG_1's wording again, as a Person.
    let twin = free_alias(&kept, "PERSON");
    add(d, id, TWIN, &twin, Category::Person, &wording)?;
    d.change(|w, _, cx| {
        if let Some(names) = w.project_names(id) {
            names.mark_used([TWIN]);
        }
        w.project_names_changed(id, cx);
    })?;
    d.capture_with("project-names-duplicate", page())?;

    // Decision 48: Merge asks for one category first.
    d.change(|w, _, cx| w.merge_project_name(id, TWIN, &org, cx))?;
    d.capture_with("project-names-merge-category", page())?;
    // #607: once merged, the name shows under ORG_1 with Unmerge.
    d.change(|w, _, cx| {
        w.recategorize_project_name(id, TWIN, Category::Organization, cx);
        w.merge_project_name(id, TWIN, &org, cx);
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
        w.projects.edit(id, |project| {
            project.mapping = kept;
            Some(())
        });
        w.project_ui.names.remove(id);
        w.project_names_changed(id, cx);
    })?;
    d.settle()
}

/// `TOKEN_n` for the first `n` no name of `mapping` holds or held.
fn free_alias(mapping: &mdoc_vault::Mapping, token: &str) -> String {
    let held = |alias: &str| {
        (mapping.identities.iter())
            .any(|i| i.alias == alias || i.previous.iter().any(|p| p == alias))
    };
    (2..)
        .map(|n| format!("{token}_{n}"))
        .find(|alias| !held(alias))
        .unwrap_or_default()
}

/// A name of Project `id` only this window's names know of: nothing is
/// written.
fn add(
    d: &mut Driver,
    id: &str,
    key: &str,
    alias: &str,
    category: Category,
    wording: &str,
) -> Result<()> {
    d.change(|w, _, cx| {
        let _ = w.project_names(id);
        w.projects.edit(id, |project| {
            project.mapping.merge(&[ExportedIdentity {
                id: key.into(),
                absorbed: Vec::new(),
                alias: alias.into(),
                previous: Vec::new(),
                category,
                custom: false,
                originals: vec![wording.into()],
            }]);
            Some(())
        });
        w.project_names_changed(id, cx);
    })?;
    d.settle()
}
