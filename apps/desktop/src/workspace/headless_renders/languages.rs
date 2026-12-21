//! Script and wrapping coverage on the isolated Home fixture. Use the
//! picker’s save path and repeat startup’s read before drawing each locale.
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
        Language::load(w.window.preferences.borrow().path.as_deref());
        cx.notify();
    })?;
    if Language::active() != language {
        return Err(format!("could not reload interface language {tag}"));
    }
    Ok(())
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
