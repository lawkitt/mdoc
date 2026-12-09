//! The rule pack's detection cases: each `cases/*.toml` case's text, with
//! the model's spans if any, through `recognition::proposals`, against what
//! the user should be shown. Each file is one `case = [...]` array, a case
//! per line, an inline table of:
//!
//! - `text`: the source;
//! - `model`: the model's spans, `[label, text]`, the text found at its
//!   first place, `[label, text, n]` at its `n`th (from 0), or
//!   `[label, text, n, score]` (0.9 by default);
//! - `stage = "correct"`: the correction stage alone (`mdoc_detect::correct`),
//!   before the review adds each wording's other mentions;
//! - `only`: the categories compared (all by default);
//! - `expect`: the proposals, in text order, exactly; `present`: some of
//!   them; `absent`: none of them.
//!
//! An expected span is `[text, CATEGORY]`, or `[text, CATEGORY, n]` at the
//! text's `n`th place; a bare `text` or the category `*` matches any
//! category. `expect = []` is "nothing found".
use mdoc_detect::RawEntity;
use mdoc_detect::recognition::{Span, proposals};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use toml::Value;

/// An expected span: its text, its category unless any, its start unless
/// anywhere.
struct Want {
    text: String,
    category: Option<String>,
    at: Option<usize>,
}

struct Case {
    file: String,
    index: usize,
    text: String,
    model: Vec<RawEntity>,
    correct_only: bool,
    only: Option<Vec<String>>,
    expect: Option<Vec<Want>>,
    present: Vec<Want>,
    absent: Vec<Want>,
}

/// Where the `n`th occurrence of `needle` starts in `text`.
fn nth(text: &str, needle: &str, n: &Value) -> Result<usize, String> {
    let n = n.as_integer().ok_or("a place is a number")? as usize;
    text.match_indices(needle)
        .nth(n)
        .map(|(at, _)| at)
        .ok_or_else(|| format!("{needle:?} #{n} not in the text"))
}

fn want(text: &str, value: &Value) -> Result<Want, String> {
    if let Value::String(span) = value {
        return Ok(Want {
            text: span.clone(),
            category: None,
            at: None,
        });
    }
    let parts = value.as_array().ok_or(format!("{value} is no span"))?;
    let span = parts
        .first()
        .and_then(Value::as_str)
        .ok_or("no span text")?;
    let category = parts.get(1).and_then(Value::as_str).ok_or("no category")?;
    Ok(Want {
        text: span.to_owned(),
        category: (category != "*").then(|| category.to_owned()),
        at: parts.get(2).map(|n| nth(text, span, n)).transpose()?,
    })
}

fn wants(text: &str, case: &toml::Table, key: &str) -> Result<Option<Vec<Want>>, String> {
    case.get(key)
        .map(|list| {
            list.as_array()
                .ok_or(format!("{key} is a list"))?
                .iter()
                .map(|value| want(text, value))
                .collect()
        })
        .transpose()
}

fn model_span(text: &str, span: &Value) -> Result<RawEntity, String> {
    let parts = span.as_array().ok_or("a model span is a list")?;
    let label = parts.first().and_then(Value::as_str).ok_or("no label")?;
    let span = parts.get(1).and_then(Value::as_str).ok_or("no span text")?;
    let start = nth(text, span, parts.get(2).unwrap_or(&Value::Integer(0)))?;
    let score = parts
        .get(3)
        .map_or(Some(0.9), Value::as_float)
        .ok_or("a score is a number")?;
    Ok(RawEntity {
        start,
        end: start + span.len(),
        label: label.to_owned(),
        score: score as f32,
        text: span.to_owned(),
    })
}

fn case(file: &str, index: usize, case: &toml::Table) -> Result<Case, String> {
    let text = case
        .get("text")
        .and_then(Value::as_str)
        .ok_or("no text")?
        .to_owned();
    let model = match case.get("model") {
        Some(model) => model
            .as_array()
            .ok_or("model is a list")?
            .iter()
            .map(|span| model_span(&text, span))
            .collect::<Result<_, _>>()?,
        None => Vec::new(),
    };
    let correct_only = match case.get("stage").map(Value::as_str) {
        None => false,
        Some(Some("correct")) => true,
        Some(_) => return Err("the only stage is \"correct\"".into()),
    };
    let only = case
        .get("only")
        .map(|only| {
            only.as_array()
                .ok_or("only is a list")?
                .iter()
                .map(|c| c.as_str().map(str::to_owned).ok_or("a category"))
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    let expect = wants(&text, case, "expect")?;
    let present = wants(&text, case, "present")?.unwrap_or_default();
    let absent = wants(&text, case, "absent")?.unwrap_or_default();
    if expect.is_none() && present.is_empty() && absent.is_empty() {
        return Err("no expect, present or absent".into());
    }
    Ok(Case {
        file: file.to_owned(),
        index,
        text,
        model,
        correct_only,
        only,
        expect,
        present,
        absent,
    })
}

fn read(path: &Path) -> Result<Vec<Case>, String> {
    let file = path.file_name().unwrap().to_string_lossy().into_owned();
    let table: toml::Table = std::fs::read_to_string(path)
        .map_err(|e| format!("{file}: {e}"))?
        .parse()
        .map_err(|e| format!("{file}: {e}"))?;
    table
        .get("case")
        .and_then(Value::as_array)
        .ok_or(format!("{file}: no case array"))?
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let table = value.as_table().ok_or("a case is a table")?;
            case(&file, index + 1, table).map_err(|e| format!("{file} case {}: {e}", index + 1))
        })
        .collect()
}

fn matches(want: &Want, text: &str, span: &Span) -> bool {
    text[span.range.clone()] == want.text
        && want.category.as_ref().is_none_or(|c| *c == span.category)
        && want.at.is_none_or(|at| at == span.range.start)
}

fn show_spans<'s>(text: &str, spans: impl IntoIterator<Item = &'s Span>) -> String {
    let shown: Vec<String> = spans
        .into_iter()
        .map(|span| {
            format!(
                "{}⟦{}⟧@{}",
                span.category,
                &text[span.range.clone()],
                span.range.start
            )
        })
        .collect();
    format!("[{}]", shown.join(", "))
}

fn show_wants<'w>(wants: impl IntoIterator<Item = &'w Want>) -> String {
    let shown: Vec<String> = wants
        .into_iter()
        .map(|w| {
            let at = w.at.map(|at| format!("@{at}")).unwrap_or_default();
            format!("{}⟦{}⟧{at}", w.category.as_deref().unwrap_or("*"), w.text)
        })
        .collect();
    format!("[{}]", shown.join(", "))
}

/// What the case's text shows: the review's proposals, or the correction
/// stage's spans.
fn spans(case: &Case) -> Result<Vec<Span>, String> {
    if !case.correct_only {
        return proposals(&case.text, &case.model);
    }
    Ok(mdoc_detect::correct(&case.text, &case.model)
        .into_iter()
        .map(|d| Span {
            range: d.range,
            category: d.category.token().to_owned(),
        })
        .collect())
}

/// What is wrong with the case, if anything.
fn check(case: &Case) -> Option<String> {
    let all = match spans(case) {
        Ok(spans) => spans,
        Err(e) => return Some(format!("{} case {}: {e}", case.file, case.index)),
    };
    let shown: Vec<&Span> = all
        .iter()
        .filter(|span| {
            case.only
                .as_ref()
                .is_none_or(|only| only.contains(&span.category))
        })
        .collect();
    let mut wrong = Vec::new();
    if let Some(expect) = &case.expect
        && (expect.len() != shown.len()
            || !expect
                .iter()
                .zip(&shown)
                .all(|(w, s)| matches(w, &case.text, s)))
    {
        wrong.push(format!("expected {}", show_wants(expect)));
    }
    let missing: Vec<&Want> = case
        .present
        .iter()
        .filter(|w| !shown.iter().any(|s| matches(w, &case.text, s)))
        .collect();
    if !missing.is_empty() {
        wrong.push(format!("missing {}", show_wants(missing)));
    }
    let unwanted: Vec<&Span> = shown
        .iter()
        .copied()
        .filter(|s| case.absent.iter().any(|w| matches(w, &case.text, s)))
        .collect();
    if !unwanted.is_empty() {
        wrong.push(format!("unwanted {}", show_spans(&case.text, unwanted)));
    }
    (!wrong.is_empty()).then(|| {
        format!(
            "{} case {}: {:?}\n  shown {}\n  {}",
            case.file,
            case.index,
            case.text,
            show_spans(&case.text, shown),
            wrong.join("\n  ")
        )
    })
}

#[test]
fn every_detection_case_shows_what_it_expects() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("cases");
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "toml"))
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no cases under {}", root.display());
    let mut cases = Vec::new();
    for path in &paths {
        cases.extend(read(path).unwrap_or_else(|e| panic!("{e}")));
    }
    // The cases are independent and share the rule pack: checked on every
    // core, as one after another they are too slow for a test.
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut failed: Vec<(usize, String)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut failed = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(case) = cases.get(i) else { break };
                        if let Some(wrong) = check(case) {
                            failed.push((i, wrong));
                        }
                    }
                    failed
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    failed.sort();
    let failed: Vec<String> = failed.into_iter().map(|(_, wrong)| wrong).collect();
    assert!(
        failed.is_empty(),
        "{} of {} cases failed:\n{}",
        failed.len(),
        cases.len(),
        failed.join("\n")
    );
}
