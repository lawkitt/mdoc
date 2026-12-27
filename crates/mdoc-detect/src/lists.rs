//! The user's lists, the last scan-time stage: a proposal whose
//! wording is on Never goes, and every whole-word mention of an Always
//! wording becomes one, ignoring case and whitespace. A person's Always
//! entry also proposes propagation's forms of the name
//! (`mdoc_pii::name_forms`), where the full name appears or not.
use mdoc_pii::{Category, Detection, Recognizer, person_forms_in};
use mdoc_store::lists::{Lists, key};
use std::ops::Range;

/// The detections a scan returns after `lists`: the case's lists over the
/// user-wide ones, or the user-wide ones alone ([`Lists::effective`]).
/// Pure, so the same source, detections and lists give the same result.
pub fn apply(source: &str, mut detections: Vec<Detection>, lists: &Lists) -> Vec<Detection> {
    if lists.is_empty() {
        return detections;
    }
    detections.retain(|d| {
        source
            .get(d.range.clone())
            .is_none_or(|text| !lists.never_has(text))
    });
    for entry in &lists.always {
        let category = entry.category();
        let mut found = mentions(source, &entry.wording);
        // A listed person's other names too. Where the full name
        // appears, the review's propagation proposes them from it, with a
        // title's context and the ordinary-word rule; only where it does
        // not does the list find them.
        if category == Category::Person && found.is_empty() {
            found.extend(person_forms_in(source, &[entry.wording.as_str()]));
        }
        detections.extend(found.into_iter().map(|range| Detection {
            range,
            category,
            score: 1.0,
            recognizer: Recognizer::UserList,
        }));
    }
    detections
}

/// Whole-word mentions of `wording` in `source`, ignoring case, with any
/// run of whitespace matching any other.
pub fn mentions(source: &str, wording: &str) -> Vec<Range<usize>> {
    let words: Vec<&str> = wording.split_whitespace().collect();
    if key(wording).is_empty() {
        return Vec::new();
    }
    let edge = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let first = words.first().and_then(|w| w.chars().next());
    let last = words.last().and_then(|w| w.chars().next_back());
    let pattern = format!(
        "(?i){}{}{}",
        if edge(first) { r"\b" } else { "" },
        words
            .iter()
            .map(|w| regex::escape(w))
            .collect::<Vec<_>>()
            .join(r"\s+"),
        if edge(last) { r"\b" } else { "" },
    );
    let Ok(regex) = regex::Regex::new(&pattern) else {
        return Vec::new();
    };
    regex.find_iter(source).map(|m| m.range()).collect()
}

#[cfg(test)]
mod tests {
    use super::{apply, mentions};
    use crate::recognition::asked;
    use crate::{RawEntity, correct};
    use mdoc_pii::{Category, Detection};
    use mdoc_store::lists::Lists;

    fn raw(source: &str, text: &str, label: &str) -> RawEntity {
        let start = source.find(text).unwrap();
        RawEntity {
            start,
            end: start + text.len(),
            label: label.into(),
            score: 0.8,
            text: text.into(),
            weak: false,
        }
    }
    /// What is asked about in `source`, each with its alias.
    fn shown(source: &str, finds: Vec<Detection>) -> Vec<(&str, String)> {
        let asked = asked(source, finds).unwrap().into_iter();
        asked
            .map(|(span, alias)| (&source[span.range], alias))
            .collect()
    }
    fn texts(source: &str, finds: Vec<Detection>) -> Vec<&str> {
        let shown = shown(source, finds).into_iter();
        shown.map(|(text, _)| text).collect()
    }

    #[test]
    fn mentions_are_whole_words_ignoring_case_and_whitespace() {
        let source = "ACME  Ltd signed; acme\nltd paid. Acmeltd and AcmeLtd Co did not.";
        let found: Vec<_> = mentions(source, "Acme Ltd")
            .into_iter()
            .map(|r| &source[r])
            .collect();
        assert_eq!(found, ["ACME  Ltd", "acme\nltd"]);
        assert!(mentions(source, "cme").is_empty());
        assert!(mentions(source, "  ").is_empty());
        // Cyrillic folds too, and punctuation inside a wording is literal.
        let ru = "Иск ООО «Ромашка» и ооо «ромашка».";
        assert_eq!(mentions(ru, "ООО «Ромашка»").len(), 2);
    }

    #[test]
    fn a_never_entry_suppresses_a_proposal() {
        let source = "The Supreme Court heard Maya Bennett.";
        let detections = correct(
            source,
            &[
                raw(source, "Supreme Court", "organization"),
                raw(source, "Maya Bennett", "person"),
            ],
        );
        let mut lists = Lists::default();
        lists.add_never("supreme   COURT");
        let finds = apply(source, detections, &lists);
        assert_eq!(texts(source, finds), ["Maya Bennett"]);
    }

    #[test]
    fn an_always_entry_adds_a_proposal_and_a_persons_yields_its_forms() {
        let source = "Northwind paid. Maya Bennett signed; later Ms Bennett and NORTHWIND met.";
        let mut lists = Lists::default();
        lists.add_always("Northwind", Category::Organization);
        lists.add_always("maya bennett", Category::Person);
        let detections = apply(source, correct(source, &[]), &lists);
        let shown = shown(source, detections);
        let found: Vec<_> = shown.iter().map(|(text, _)| *text).collect();
        assert_eq!(found, ["Northwind", "Maya Bennett", "Bennett", "NORTHWIND"]);
        // The surname, its title outside the span (#382), joins the full
        // name, as propagation links it.
        let alias = |text: &str| &shown.iter().find(|(one, _)| *one == text).unwrap().1;
        assert_eq!(alias("Bennett"), alias("Maya Bennett"));
    }

    #[test]
    fn a_listed_persons_forms_are_proposed_without_the_full_name() {
        let source = "Ms Bennett replied. Maya wrote again.";
        let mut lists = Lists::default();
        lists.add_always("Maya Bennett", Category::Person);
        let finds = apply(source, correct(source, &[]), &lists);
        assert_eq!(texts(source, finds), ["Bennett", "Maya"]);
    }

    #[test]
    fn an_ordinary_word_form_of_a_listed_name_is_not_proposed_alone() {
        let source = "Call Ms Hill. Hill walking is popular.";
        let mut lists = Lists::default();
        lists.add_always("Rose Hill", Category::Person);
        let finds = apply(source, correct(source, &[]), &lists);
        assert!(texts(source, finds).is_empty());
    }
}
