//! Weak names beside a sure neighbour (#2240). In a longer text the model
//! scores a lone given name or a firm's short name just under the threshold
//! ("Anna" of "Anna and Paul Weber"), as it does many a word that names no
//! one. What stands beside it tells them apart, so a weak find counts only
//! there.
use super::Pack;
use crate::{RawEntity, category_of};
use mdoc_pii::{Category, Detection};
use regex::Regex;
use std::{ops::Range, sync::LazyLock};

/// The least score of a weak name. Lower, more places and ordinary words
/// come in with a firm's name ("Thames" beside "Thames Roofing"); higher,
/// names of real documents stay out ("Mr Daniel Okafor" of an invoice).
pub(crate) const WEAK: f32 = 0.1;

/// Titles before a weak name, lowercase and without their last period,
/// besides the person fixes' `trim` words, which also come off a sure
/// person's edges: "Pan" there would cut "Peter Pan".
#[rustfmt::skip]
const TITLES: &[&str] = &[
    "herrn", "m", "mademoiselle",
    "sr", "sra", "srta", "señor", "señora", "señorita", "don", "doña",
    "sig", "sig.ra", "sig.na", "signor", "signora", "signorina",
    "pan", "pana", "panu", "panem", "pani", "panią",
    "г-на", "г-ну", "г-ном", "г-же", "г-жи", "г-жу", "г-жой",
    "господина", "господину", "господином", "госпожи", "госпоже", "госпожу", "госпожой",
];

fn overlap(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

fn name(entity: &RawEntity) -> bool {
    matches!(
        category_of(&entity.label),
        Some(Category::Person | Category::Organization)
    )
}

/// `raw` with each find under `threshold` marked weak. A weak find stays
/// only as a name that no sure one covers and the model takes for nothing
/// else rather ("London", more an address than a person).
pub(crate) fn mark_weak(mut raw: Vec<RawEntity>, threshold: f32) -> Vec<RawEntity> {
    for entity in &mut raw {
        entity.weak = entity.score < threshold;
    }
    let beaten = |entity: &RawEntity| {
        raw.iter().any(|other| {
            overlap(&(entity.start..entity.end), &(other.start..other.end))
                && if name(other) {
                    !other.weak
                } else {
                    other.score > entity.score
                }
        })
    };
    let keep: Vec<bool> = raw
        .iter()
        .map(|entity| !entity.weak || name(entity) && !beaten(entity))
        .collect();
    let mut keep = keep.into_iter();
    raw.retain(|_| keep.next() == Some(true));
    raw
}

impl Pack {
    /// The `weak` names that one of the `found` makes sure:
    ///
    /// - the first of a couple, before a joiner and a person's full name
    ///   ("Anna and Paul Weber");
    /// - a person after a title ("To: Mr Daniel Okafor");
    /// - a company's first word, elsewhere ("Hartnell" beside "Hartnell
    ///   Marine Surveys").
    pub(crate) fn beside_sure(
        &self,
        source: &str,
        found: &[Detection],
        weak: &[RawEntity],
    ) -> Vec<RawEntity> {
        static JOINER: LazyLock<Regex> = LazyLock::new(|| {
            let space = r"(?:[\p{Zs}\t]+|[\p{Zs}\t]*\r?\n[\p{Zs}\t]*)";
            Regex::new(&format!("^{space}(?:and|&|и|und|et|y|e|i){space}"))
                .expect("constant joiner pattern")
        });
        let of = |category| found.iter().filter(move |d| d.category == category);
        let words = |d: &Detection| source[d.range.clone()].split_whitespace().count();
        let titled = |at: usize| {
            let before = source[..at].trim_end_matches([' ', '\t', '\u{a0}']);
            let before = before.strip_suffix('.').unwrap_or(before);
            let word = before
                .rsplit(|c: char| !c.is_alphanumeric() && !".-".contains(c))
                .next()
                .unwrap_or_default();
            TITLES.contains(&word.to_lowercase().as_str()) || self.titled(source, at)
        };
        let firsts: Vec<&str> = of(Category::Organization)
            .filter(|firm| words(firm) > 1)
            .filter_map(|firm| {
                (source[firm.range.clone()].split_whitespace())
                    .find(|word| !word.eq_ignore_ascii_case("the"))
            })
            .collect();
        let couple = |entity: &RawEntity| {
            let Some(joiner) = JOINER.find(&source[entity.end..]) else {
                return false;
            };
            let at = entity.end + joiner.end();
            of(Category::Person).any(|d| {
                words(d) > 1
                    && (d.range.start == at
                        || at < d.range.start
                            && titled(d.range.start)
                            && source[at..d.range.start].split_whitespace().count() == 1)
            })
        };
        let after_title = |entity: &RawEntity| {
            let line = source[..entity.start].trim_end_matches([' ', '\t', '\u{a0}']);
            let second = entity.text.find(' ').map(|space| entity.start + space + 1);
            !line.ends_with('\n') && titled(entity.start) || second.is_some_and(titled)
        };
        let beside: Vec<&RawEntity> = weak
            .iter()
            .filter(|entity| {
                let range = entity.start..entity.end;
                let person = category_of(&entity.label) == Some(Category::Person);
                !found.iter().any(|d| overlap(&d.range, &range))
                    // A title or a post-nominal is no name ("KC and Jorin
                    // P."), nor is a role ("господин Должник").
                    && !titled(entity.end)
                    && !entity.text.split_whitespace().all(|word| self.never(word))
                    && (firsts.contains(&entity.text.as_str())
                        || person && (couple(entity) || after_title(entity)))
            })
            .collect();
        // The model's better guess of two over one place.
        beside
            .iter()
            .filter(|entity| {
                !beside.iter().any(|other| {
                    other.score > entity.score
                        && overlap(&(entity.start..entity.end), &(other.start..other.end))
                })
            })
            .map(|entity| RawEntity {
                weak: false,
                ..(*entity).clone()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_weak_find_stays_only_as_an_uncovered_name() {
        let entity = |start, end, label: &str, score| RawEntity {
            start,
            end,
            label: label.into(),
            score,
            text: "x".repeat(end - start),
            weak: false,
        };
        let raw = vec![
            entity(0, 4, "person", 0.4),
            entity(10, 20, "person", 0.9),
            entity(10, 14, "person", 0.3),
            entity(30, 36, "person", 0.2),
            entity(30, 36, "address", 0.3),
            entity(40, 45, "organization", 0.5),
        ];
        let kept: Vec<_> = mark_weak(raw, 0.5)
            .into_iter()
            .map(|e| (e.start, e.end, e.weak))
            .collect();
        assert_eq!(kept, [(0, 4, true), (10, 20, false), (40, 45, false)]);
    }
}
