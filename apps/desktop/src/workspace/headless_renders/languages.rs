//! Switch languages through Settings in the running workspace. Reloading
//! from disk here would hide a picker that saved but never switched.
use super::{Driver, Result};
use crate::{i18n::Language, settings::Category};
use serde_json::json;

pub(super) fn select(d: &mut Driver, tag: &str) -> Result<()> {
    let language = Language::all()
        .find(|l| l.tag() == tag)
        .ok_or("unknown language")?;
    d.change(|w, _, cx| {
        w.settings
            .update(cx, |p, cx| p.choose_language(language, cx));
    })?;
    if Language::active() != language {
        return Err(format!("could not switch interface language to {tag}"));
    }
    Ok(())
}

/// Switch with a selection in the open document. Losing the settings path
/// must leave the last saved choice active and focused, ready to retry.
pub(super) fn document(d: &mut Driver) -> Result<()> {
    let (text, previous, selected) = d.change(|w, window, cx| {
        let editor = w.active_view().unwrap().read(cx).editor.clone();
        let text = editor.read(cx).text().to_owned();
        let previous = editor.read(cx).selection();
        let title = "Services Agreement";
        let start = text.find(title).expect("fixture title");
        let selected = start..start + title.len();
        editor.update(cx, |e, cx| e.set_selection(selected.clone(), cx));
        w.settings.update(cx, |p, cx| p.show(window, cx));
        (text, previous, selected)
    })?;
    d.settle()?;
    let preferences = d.change(|w, window, cx| {
        let english = w
            .settings
            .read(cx)
            .control_focus(("interface-language", 0usize))
            .expect("English radio");
        window.focus(&english, cx);
        w.window.preferences.clone()
    })?;
    d.settle()?;
    d.key("left")?;
    d.settle()?;
    assert_eq!(Language::active().tag(), "ko");
    let path = preferences.borrow_mut().path.take();
    d.key("right")?;
    d.settle()?;
    assert_eq!(Language::active().tag(), "ko");
    assert_eq!(Language::saved(path.as_deref()).tag(), "ko");
    preferences.borrow_mut().path = path;
    d.key("right")?;
    d.settle()?;
    assert_eq!(Language::active().tag(), "en");
    assert_eq!(
        Language::saved(preferences.borrow().path.as_deref()).tag(),
        "en"
    );
    d.change(|w, window, cx| {
        w.settings.update(cx, |p, cx| p.close(window, cx));
        let editor = w
            .active_view()
            .expect("open document")
            .read(cx)
            .editor
            .clone();
        assert_eq!(editor.read(cx).text(), text);
        assert_eq!(editor.read(cx).selection(), selected);
        editor.update(cx, |e, cx| e.set_selection(previous, cx));
    })
}

pub(super) fn library(d: &mut Driver) -> Result<()> {
    for tag in ["ru", "zh-Hans", "hi"] {
        select(d, tag)?;
        d.capture(&format!("language-home-{tag}"))?;
    }
    d.resize(720., 480.)?;
    for (tag, category) in [
        ("de", Category::General),
        ("ru", Category::General),
        ("ja", Category::About),
        ("fr", Category::Detection),
        ("zh-Hans", Category::Recognition),
        ("hi", Category::Spelling),
        ("es", Category::Vault),
        ("ko", Category::AiConnector),
    ] {
        select(d, tag)?;
        d.change(|w, window, cx| {
            w.settings
                .update(cx, |p, cx| p.show_category(category, window, cx))
        })?;
        d.capture_with(
            &format!("language-settings-{tag}"),
            json!({"viewport":[720.0,480.0],"settings":true,"settings_category":category.label()}),
        )?;
        if tag == "ru" {
            d.change(|w, _, cx| w.settings.update(cx, |p, cx| p.render_scroll_to_end(cx)))?;
            d.capture_with(
                "language-updates-ru",
                json!({"viewport":[720.0,480.0],"settings":true}),
            )?;
        }
        d.change(|w, window, cx| w.settings.update(cx, |p, cx| p.close(window, cx)))?;
    }
    d.resize(super::WIDTH, super::HEIGHT)?;
    for tag in ["ko", "pt-BR"] {
        select(d, tag)?;
        d.change(|w, window, cx| w.open_palette(window, cx))?;
        d.capture_with(&format!("language-palette-{tag}"), json!({"palette":true}))?;
        d.change(|w, window, cx| w.close_palette(window, cx))?;
    }
    select(d, "en")
}

pub(super) fn empty(d: &mut Driver) -> Result<()> {
    d.resize(720., 480.)?;
    for tag in ["es", "fr"] {
        select(d, tag)?;
        d.capture_with(
            &format!("language-empty-{tag}"),
            json!({"viewport":[720.0,480.0]}),
        )?;
    }
    d.resize(super::WIDTH, super::HEIGHT)?;
    select(d, "en")
}
