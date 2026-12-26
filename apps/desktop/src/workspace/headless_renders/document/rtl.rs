//! Right-to-left text: a note in Persian, with Latin words, digits and
//! brackets inside its lines, drawn in visual order on both desktops (#1803).
//! The note is deleted after, so later scenes see the Vault as before.
use crate::workspace::headless_renders::{Driver, Result};
use serde_json::json;

/// Public text only: a made-up agreement.
const TEXT: &str = "# قرارداد خدمات\n\n\
این قرارداد میان شرکت نمونه و مشاور در تاریخ ۱۴۰۳/۰۵/۱۲ امضا شد.\n\n\
مبلغ قرارداد 2,500 EUR است و مدت آن (12 ماه) از امضا آغاز می‌شود.\n\n\
The agreement (قرارداد خدمات) covers support, and شماره پرونده AB-1234 stays the same.\n";

pub(in crate::workspace::headless_renders) fn scenes(d: &mut Driver) -> Result<()> {
    let id = d.change(|w, window, cx| -> Result<String> {
        let vault = w.vault.vault().ok_or("the theme's Vault")?.clone();
        let note = vault
            .create_document(mdoc_vault::NewDocument {
                project: None,
                title: "Persian agreement".into(),
                source_kind: mdoc_vault::SourceKind::Markdown,
                origin: mdoc_vault::DocumentOrigin::Ordinary,
                markdown: TEXT.into(),
            })
            .map_err(|e| e.to_string())?;
        let id = mdoc_store::document_id::VaultId::parse(&note.id).ok_or("the note's id")?;
        w.open_vault_document(id, window, cx);
        Ok(note.id)
    })??;
    // Loaded off the main thread: give it real time.
    let mut loaded = false;
    for _ in 0..600 {
        d.settle()?;
        loaded = d.change(|w, _, cx| {
            (w.active_view()).is_some_and(|view| view.read(cx).lifecycle.ready())
        })?;
        if loaded {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if !loaded {
        return Err("timed out waiting for the note".into());
    }
    d.capture_with("rtl-text", json!({}))?;
    d.change(|w, window, cx| {
        let tab = w.tabs.active();
        w.close_tab(tab, window, cx);
    })?;
    d.settle()?;
    d.change(|w, _, cx| -> Result<()> {
        let vault = w.vault.vault().ok_or("the theme's Vault")?.clone();
        vault
            .discard_documents(&[&id], |_| true)
            .map_err(|e| e.to_string())?;
        cx.notify();
        Ok(())
    })??;
    d.settle()
}
