//! The folder sheet.
use crate::workspace::headless_renders::{Driver, Result};
use crate::workspace::projects::folder_sheet::{DroppedFolder, Pending};
use serde_json::json;
use std::path::Path;

/// Synthetic folders in the temporary profile: a small one, one over the
/// 20-file cap, and Add to a Project. Each is cancelled: nothing opens.
pub(in crate::workspace::headless_renders) fn scenes(
    d: &mut Driver,
    document: &Path,
    project: &str,
) -> Result<()> {
    let root = document.parent().ok_or("fixture directory")?;
    let write = |folder: &Path, names: &[String]| -> Result<()> {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        for name in names {
            std::fs::write(folder.join(name), format!("# {name}\n")).map_err(|e| e.to_string())?;
        }
        Ok(())
    };
    let matter = root.join("Petrova v Northwind");
    write(
        &matter,
        &[
            "Engagement letter.md",
            "README.md",
            "Timeline.md",
            "Witness statement.md",
        ]
        .map(String::from),
    )?;
    write(&matter.join("drafts"), &[])?;
    write(&matter, &[".notes.md".into()])?;
    let exhibits = root.join("Exhibits");
    write(
        &exhibits,
        &(1..=24)
            .map(|n| format!("Exhibit {n:02}.md"))
            .collect::<Vec<_>>(),
    )?;
    // ADR 0075: the primary button and the 20-file cap.
    for (name, folder, project, primary, ticked) in [
        ("folder-sheet", &matter, None, "Open as New Project", 4),
        (
            "folder-sheet-over-cap",
            &exhibits,
            None,
            "Open as New Project",
            20,
        ),
        (
            "folder-sheet-add-to-project",
            &matter,
            Some(project.to_string()),
            "Add to “Public fixture”",
            4,
        ),
    ] {
        let folder = DroppedFolder::read(folder, mdoc_store::document::is_markdown)
            .ok_or("fixture folder")?;
        d.change(|w, window, cx| {
            let pending = Pending { folder, project };
            w.queue_folder(pending, window, cx)
        })?;
        d.capture_with(
            name,
            json!({"folder_sheet": primary, "folder_sheet_ticked": ticked}),
        )?;
        d.key("escape")?;
    }
    Ok(())
}
