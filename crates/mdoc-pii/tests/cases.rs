//! The reading cases: each `cases/*.json` case's text through the public
//! function its keys name, against what it should give. A file is `about`,
//! then `groups`, each its own `about` and `cases`, a case per line:
//!
//! - `text`: the source;
//! - `view`: what detection reads, `View::new(text).text` (a view the same
//!   as the text is one with nothing rewritten);
//! - `spans`: `[view text, source text, n]`, the view text's `n`th place
//!   (from 0, 0 if left out) standing for that source text;
//! - `back`: `[source text, view text, n]`, the inverse;
//! - `name_cells`, `labelled_names`, `backed`: exactly the ranges
//!   `columns::name_cells`, `labelled_names` and `backed_labelled_names`
//!   give, as `[text, n]`; `backed` takes a value as named unless it is one
//!   of the file's `roles`;
//! - `end`: addresses a scan from their start ends at their end
//!   (`web::end`); `whole` and `not_whole`: ranges `web::whole` takes for a
//!   whole address, or not.
use mdoc_pii::columns::{backed_labelled_names, labelled_names, name_cells};
use mdoc_pii::view::View;
use mdoc_pii::web;
use serde_json::Value;
use std::ops::Range;
use std::path::Path;

/// The range of the `n`th place of a place's text in `text`: a place is
/// `[text, n]`, `n` from 0 and 0 if left out.
fn place(text: &str, place: &Value, at: usize) -> Result<(String, Range<usize>), String> {
    let parts = place.as_array().ok_or(format!("{place} is no place"))?;
    let needle = parts[0].as_str().ok_or("a place's text")?;
    let n = parts.get(at).and_then(Value::as_u64).unwrap_or(0) as usize;
    let start = text
        .match_indices(needle)
        .nth(n)
        .map(|(start, _)| start)
        .ok_or(format!("{needle:?} #{n} is not in {text:?}"))?;
    Ok((needle.to_owned(), start..start + needle.len()))
}

fn list<'a>(case: &'a Value, key: &str) -> &'a [Value] {
    case.get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn check(case: &Value, roles: &[String]) -> Result<(), String> {
    let text = case["text"].as_str().ok_or("no text")?;
    if let Some(view_text) = case.get("view").and_then(Value::as_str) {
        let view = View::new(text);
        if view.text != view_text {
            return Err(format!("reads {:?}\n  expected {view_text:?}", view.text));
        }
        if view_text == text && !view.is_source() {
            return Err("reads the text but rewrote some of it".into());
        }
        for span in list(case, "spans") {
            let (value, range) = place(&view.text, span, 2)?;
            let shown = &text[view.source_range(range)];
            let want = span[1].as_str().ok_or("a span's source text")?;
            if shown != want {
                return Err(format!("{value:?} stands for {shown:?}, expected {want:?}"));
            }
        }
        for span in list(case, "back") {
            let (value, range) = place(text, span, 2)?;
            let read = &view.text[view.view_range(range)];
            let want = span[1].as_str().ok_or("a span's view text")?;
            if read != want {
                return Err(format!("{value:?} reads {read:?}, expected {want:?}"));
            }
        }
    }
    let named = |range: Range<usize>| !roles.iter().any(|role| *role == text[range.clone()]);
    for (key, found) in [
        ("name_cells", name_cells as fn(&str) -> Vec<Range<usize>>),
        ("labelled_names", labelled_names),
    ]
    .into_iter()
    .map(|(key, f)| (key, case.get(key).map(|_| f(text))))
    .chain([(
        "backed",
        case.get("backed")
            .map(|_| backed_labelled_names(text, &named)),
    )]) {
        let Some(found) = found else { continue };
        let want = list(case, key)
            .iter()
            .map(|p| place(text, p, 1).map(|(_, range)| range))
            .collect::<Result<Vec<_>, _>>()?;
        if found != want {
            let texts = |ranges: &[Range<usize>]| -> Vec<String> {
                ranges.iter().map(|r| text[r.clone()].to_owned()).collect()
            };
            return Err(format!(
                "{key} gives {:?}\n  expected {:?}",
                texts(&found),
                texts(&want)
            ));
        }
    }
    for address in list(case, "end") {
        let (value, range) = place(text, address, 1)?;
        let end = web::end(text, range.start);
        if end != range.end {
            return Err(format!("{value:?} ends as {:?}", &text[range.start..end]));
        }
    }
    for (key, whole) in [("whole", true), ("not_whole", false)] {
        for address in list(case, key) {
            let (value, range) = place(text, address, 1)?;
            if web::whole(text, &range) != whole {
                return Err(format!(
                    "{value:?} is {}a whole address",
                    ["not ", ""][whole as usize]
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn every_reading_case_gives_what_it_expects() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("cases");
    let mut files: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no cases in {}", folder.display());
    let (mut count, mut failures) = (0, Vec::new());
    for path in &files {
        let name = path.file_name().unwrap().to_string_lossy();
        let file: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let roles: Vec<String> = list(&file, "roles")
            .iter()
            .filter_map(|r| r.as_str().map(str::to_owned))
            .collect();
        let mut index = 0;
        for group in list(&file, "groups") {
            for case in list(group, "cases") {
                index += 1;
                count += 1;
                if let Err(why) = check(case, &roles) {
                    failures.push(format!("{name} case {index}: {}\n  {why}", case["text"]));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {count} cases failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
