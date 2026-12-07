//! A document's review written in format 3 (docs/specs/names-converter.md,
//! "Each document"; docs/specs/names-saved.md): built by name in its
//! owner's table, as `Review::save_names` saves an open review, with the
//! stray tokens the converter reads, then moved with `translated` and
//! restored once before it is kept.
use crate::{
    Reason,
    door::TableNames,
    old::{self, Mapping},
    review::Admitted,
    table::Ids,
};
use mdoc_pii::{
    Category, Review,
    names::{NameId, NameRef, Translation, WordingNo},
    restore::{ExportedIdentity, RestoreMap, parse_alias},
    saved::v3::{
        Cue, FORMAT, Label, SavedApplied, SavedAssignment, SavedExclusion, SavedMention,
        SavedReview, SavedWording,
    },
};
use mdoc_vault::{NamesTable, names::Name};
use std::{ops::Range, sync::Arc};

/// `review`, whose names `admitted` admitted into `table`, by name: each
/// reference a name of `table`, as `Review::save_names` would save it over
/// that table (`by_name`). A reference goes, of the identities it may
/// name, to the first whose live name holds its wording, else to the first
/// whose name was forgotten. A date of birth's labels are kept as their
/// positions in `markdown`, the review's text, as `by_name` places them.
pub(crate) fn written(
    review: &old::SavedReview,
    markdown: &str,
    admitted: &Admitted,
    ids: &Ids,
    table: &NamesTable,
) -> Result<SavedReview, Reason> {
    let names = Names {
        review,
        admitted,
        ids,
        table,
    };
    // Every range a cue may be read at, as `by_name` gathers them.
    let ranges: Vec<Range<usize>> = (review.variants.iter())
        .flat_map(|v| v.mentions.iter())
        .chain(review.pending.iter().map(|c| &c.range))
        .chain(review.applied.iter().map(|a| &a.range))
        .chain(review.assignments.iter().map(|a| &a.range))
        .chain(review.exclusions.iter().map(|e| &e.range))
        .cloned()
        .collect();
    let mut wordings = Vec::new();
    for variant in &review.variants {
        let named = review
            .variant_identity(variant.id)
            .unwrap_or(variant.identity);
        let mut keys = names.keys(named);
        keys.extend(names.key(variant.identity));
        let identities = [named, variant.identity];
        let name = names.refer(&identities, &keys, &variant.original);
        let cues = (variant.cues.clone())
            .map(|cues| {
                (cues.into_iter())
                    .map(serde_json::from_value::<Label>)
                    .collect::<Result<Vec<Label>, _>>()
            })
            .transpose()
            .map_err(|_| Reason::DoesNotOpen)?
            .and_then(|labels| Cue::placed(&labels, markdown, &ranges));
        let wording = SavedWording {
            id: variant.id,
            category: name.is_none().then_some(variant.category),
            name,
            mentions: variant.mentions.clone(),
            source: variant.source_variant,
            keep: (review.policy.kept.iter())
                .find(|(id, _)| *id == variant.id)
                .map(|(_, keep)| *keep),
            keep_default: variant.keep_default,
            priority: variant.priority,
            detected: variant.detected,
            recognizer: variant.recognizer,
            mid_sentence: variant.mid_sentence,
            cues,
            managed: variant.managed,
            own: variant.own.and_then(|own| own_name(&names, own)),
            seed: seed(&names, variant),
            automatic: review.policy.automatic.contains(&variant.id),
            every_mention: review.policy.every_mention.contains(&variant.id),
            surname: variant.surname,
        };
        match wording.name {
            Some(_) => wordings.push(wording),
            None => wordings.extend(nameless(wording)),
        }
    }
    let mut applied = Vec::new();
    for occurrence in &review.applied {
        let last = review.steps.get(occurrence.step);
        let first = review.first_step(occurrence.step);
        let (Some(last), Some(first)) = (last, first) else {
            return Err(Reason::DoesNotFit);
        };
        let identity = match last.identity {
            0 => first.identity,
            id => id,
        };
        let mut keys = names.keys(identity);
        keys.extend(names.key(first.identity));
        let identities = [identity, first.identity];
        let name = (identity != 0)
            .then(|| names.refer(&identities, &keys, &first.before))
            .flatten();
        let occurrence = match name {
            Some(name) => Some(SavedApplied {
                id: occurrence.id,
                range: occurrence.range.clone(),
                name,
            }),
            None => unnamed_occurrence()?,
        };
        applied.extend(occurrence);
    }
    let mut owners: Vec<(NameId, NameId)> = (review.identities.iter())
        .filter_map(|created| {
            let identity = review.identity(created.id)?;
            Some((names.key(identity.id)?, names.key(identity.owner?)?))
        })
        .collect();
    owners.sort_unstable();
    owners.dedup();
    let kept: Vec<u64> = wordings.iter().map(|w| w.id).collect();
    Ok(SavedReview {
        format: FORMAT,
        wordings,
        pending: (review.pending.iter())
            .filter(|candidate| kept.contains(&candidate.variant))
            .map(|candidate| SavedMention {
                id: candidate.id,
                wording: candidate.variant,
                range: candidate.range.clone(),
            })
            .collect(),
        applied,
        assignments: (review.assignments.iter())
            .filter_map(|assignment| {
                Some(SavedAssignment {
                    id: assignment.id,
                    range: assignment.range.clone(),
                    name: names.key(assignment.identity)?,
                })
            })
            .collect(),
        exclusions: (review.exclusions.iter())
            .map(|exclusion| SavedExclusion {
                id: exclusion.id,
                range: exclusion.range.clone(),
                name: exclusion.identity.and_then(|id| names.key(id)),
                silent: exclusion.silent,
            })
            .collect(),
        left_off: Vec::new(),
        owners,
        annotation_counters: review.annotation_counters.clone(),
        provenance_id: review.provenance_id,
        next_id: review.next_id,
        manual_priority: review.manual_priority,
        awaiting_discovery: review.awaiting_discovery,
    })
}

/// Decision 99: a replaced occurrence whose steps name no identity, or no
/// name the table holds, names nothing. Format 3 has no occurrence without
/// a name, so the token would restore as itself, not as it did: the
/// document fails and stays unconverted (invariant 25).
fn unnamed_occurrence() -> Result<Option<SavedApplied>, Reason> {
    Err(Reason::Unnamed)
}

/// Decision 100: a managed surname's fallback identity, `own`, as its
/// name's id, as `save_names` writes it; none when the table has no name
/// for it or that name is forgotten.
fn own_name(names: &Names<'_>, own: u64) -> Option<NameId> {
    (names.key(own)).filter(|id| names.table.name(id).is_some_and(|name| !name.forgotten()))
}

/// A spelling the user moved to another name keeps the name it came from,
/// as `by_name` writes it (Decision 98): the wording that name holds it
/// under, else its first slot.
fn seed(names: &Names<'_>, variant: &old::SavedVariant) -> Option<NameRef> {
    let review = names.review;
    let linked = (review.policy.variants.iter()).any(|(id, _)| *id == variant.id)
        && !review.policy.automatic.contains(&variant.id);
    let seed = names.key(variant.identity).filter(|_| linked)?;
    Some(names.held(&seed, &variant.original).unwrap_or(NameRef {
        name: seed,
        wording: 0,
    }))
}

/// Decision 101: a wording no name holds, such as a Keep or a Not a name
/// the export left out, is kept, written as `Review::save_names` writes it,
/// with no name and its category, so `keep`, mentions and cues survive.
fn nameless(wording: SavedWording) -> Option<SavedWording> {
    Some(wording)
}

/// How the review's identities read in the table.
struct Names<'a> {
    review: &'a old::SavedReview,
    admitted: &'a Admitted,
    ids: &'a Ids,
    table: &'a NamesTable,
}

impl Names<'_> {
    /// The name identity `identity` is in the table: the one admit gave
    /// it, else its id's, when the table holds that.
    fn key(&self, identity: u64) -> Option<NameId> {
        if let Some(name) = self.admitted.name(identity) {
            return Some(name.clone());
        }
        let id = self
            .review
            .identity(identity)
            .map(|i| self.ids.read(&i.key))?;
        self.table.name(&id).is_some().then_some(id)
    }

    /// The names to look for a wording of `identity` under: its own, then
    /// those merged into it in the review.
    fn keys(&self, identity: u64) -> Vec<NameId> {
        let absorbed = (self.review.policy.absorbed.iter())
            .filter(|(id, _)| *id == identity)
            .flat_map(|(_, keys)| keys.iter())
            .map(|key| self.ids.read(key))
            .filter(|id| self.table.name(id).is_some());
        self.key(identity).into_iter().chain(absorbed).collect()
    }

    /// The number live name `id` holds `text` under.
    fn held(&self, id: &str, text: &str) -> Option<NameRef> {
        let name = self.table.name(id).filter(|name| !name.forgotten())?;
        Some(NameRef {
            name: id.to_string(),
            wording: name.number_of(text)?,
        })
    }

    /// `text` as a wording: where admit put it for one of `identities`,
    /// else the first live name of `keys` that holds it, else the first of
    /// them that was forgotten.
    fn refer(&self, identities: &[u64], keys: &[NameId], text: &str) -> Option<NameRef> {
        let live = |r: &NameRef| self.table.name(&r.name).is_some_and(|n| !n.forgotten());
        (identities.iter())
            .find_map(|identity| self.admitted.wording(*identity, text).filter(|r| live(r)))
            .cloned()
            .or_else(|| keys.iter().find_map(|key| self.held(key, text)))
            .or_else(|| {
                (keys.iter())
                    .find_map(|key| self.table.name(key).filter(|name| name.forgotten()))
                    .map(erased)
            })
    }
}

/// Forgotten name `name` as a wording: any number serves, as its wordings
/// are erased (`by_name` writes 0).
fn erased(name: &Name) -> NameRef {
    NameRef {
        name: name.id.clone(),
        wording: 0,
    }
}

/// A token of `text` that is, as written, an alias of `table`, current or
/// earlier: its range, its name, and whether it is a generated alias.
struct Token<'a> {
    range: Range<usize>,
    name: &'a Name,
    generated: bool,
}

/// The tokens of `text` that are aliases of `table`'s names, current or
/// earlier, as `mdoc_pii::Review::relink` finds them: the restore map's
/// tokens whose text is one of those exactly.
///
/// An identity document's name with no wording (forgotten, or never given
/// one) cannot tell where its alias ends in a machine-readable zone, where
/// the restore map reads it by its value's check digit (#495): it is left
/// out of the map, which reads its alias standing alone as any generated
/// one, and its alias glued to what follows fails the document (review of
/// #1672, finding 2).
fn tokens<'a>(text: &str, table: &'a NamesTable) -> Result<Vec<Token<'a>>, Reason> {
    let wordless = |name: &Name| {
        name.category == Category::Identity && name.wordings.iter().all(Option::is_none)
    };
    let aliases = |name: &'a Name| std::iter::once(&name.alias).chain(&name.earlier);
    for name in table.names.iter().filter(|name| wordless(name)) {
        for alias in aliases(name).filter(|alias| parse_alias(alias).is_some()) {
            let glued = (text.match_indices(alias.as_str()))
                .filter_map(|(at, _)| text[at + alias.len()..].chars().next())
                .any(|next| next.is_ascii_alphanumeric() || next == '<');
            if glued {
                return Err(Reason::NoSlot(alias.clone()));
            }
        }
    }
    let mapped: Vec<&Name> = table.names.iter().filter(|name| !wordless(name)).collect();
    let identities = (mapped.iter())
        .map(|name| ExportedIdentity {
            id: name.id.clone(),
            absorbed: Vec::new(),
            alias: name.alias.clone(),
            previous: name.earlier.clone(),
            category: name.category,
            custom: name.custom,
            originals: name
                .wordings
                .iter()
                .flatten()
                .map(|w| Arc::from(w.as_str()))
                .collect(),
        })
        .collect();
    let tokens = (RestoreMap::new(identities).tokens(text).into_iter())
        .filter_map(|token| {
            let alias = text.get(token.range.clone())?;
            let name = match token.identity {
                Some(at) => mapped[at],
                None => (table.names.iter())
                    .filter(|name| wordless(name))
                    .find(|name| aliases(name).any(|a| a == alias))?,
            };
            let current = alias == name.alias;
            (current || name.earlier.iter().any(|e| e == alias)).then(|| Token {
                generated: parse_alias(alias).is_some() && !(current && name.custom),
                range: token.range,
                name,
            })
        })
        .collect();
    Ok(tokens)
}

/// Under a review that fits its text, the tokens no replaced occurrence
/// covers: a live name's alias stays text; a forgotten name's generated
/// alias becomes a replaced occurrence of that name on its erased slot,
/// which restores nothing; a forgotten name's custom alias, or an alias
/// two identities of the old mapping held, fails the document.
pub(crate) fn strays(
    review: &mut SavedReview,
    text: &str,
    table: &NamesTable,
    mapping: &Mapping,
) -> Result<(), Reason> {
    let mut found = Vec::new();
    for token in tokens(text, table)? {
        let covered = (review.applied.iter())
            .any(|a| a.range.start < token.range.end && token.range.start < a.range.end);
        if covered {
            continue;
        }
        let alias = &text[token.range.clone()];
        if mapping.held_twice(alias) {
            return Err(Reason::AliasHeldTwice(alias.to_string()));
        }
        if !token.name.forgotten() {
            continue;
        }
        if !token.generated {
            return Err(Reason::CustomAlias(alias.to_string()));
        }
        found.push((token.range, erased(token.name)));
    }
    for (range, name) in found {
        review.provenance_id += 1;
        review.applied.push(SavedApplied {
            id: review.provenance_id,
            range,
            name,
        });
    }
    review.applied.sort_by_key(|a| a.range.start);
    Ok(())
}

/// A review for a document with no review (a 0.4.0 move cleared it and
/// kept the text): its tokens that are generated aliases of `table`, each a
/// replaced occurrence of its name under the name's first wording, or a
/// forgotten one's erased slot. A custom alias as a token, a name with no
/// slot, or an alias two identities of the old mapping held fails it.
/// Discovery runs at its first open, as today.
pub(crate) fn unreviewed(
    text: &str,
    table: &NamesTable,
    mapping: &Mapping,
) -> Result<SavedReview, Reason> {
    let mut review = fresh();
    for token in tokens(text, table)? {
        let alias = &text[token.range.clone()];
        if mapping.held_twice(alias) {
            return Err(Reason::AliasHeldTwice(alias.to_string()));
        }
        if !token.generated {
            return Err(Reason::CustomAlias(alias.to_string()));
        }
        let name = match token.name.forgotten() {
            true => erased(token.name),
            false => NameRef {
                name: token.name.id.clone(),
                wording: (token.name.wordings.iter())
                    .position(Option::is_some)
                    .ok_or_else(|| Reason::NoSlot(alias.to_string()))?
                    as WordingNo,
            },
        };
        review.provenance_id += 1;
        review.applied.push(SavedApplied {
            id: review.provenance_id,
            range: token.range,
            name,
        });
    }
    Ok(review)
}

/// What a review with nothing in it saves, waiting for discovery: written
/// out here, as format 3 has no `Default`.
fn fresh() -> SavedReview {
    SavedReview {
        format: FORMAT,
        wordings: Vec::new(),
        pending: Vec::new(),
        applied: Vec::new(),
        assignments: Vec::new(),
        exclusions: Vec::new(),
        left_off: Vec::new(),
        owners: Vec::new(),
        annotation_counters: Vec::new(),
        provenance_id: 0,
        next_id: 0,
        manual_priority: 0,
        awaiting_discovery: true,
    }
}

/// `review` and `text` as written: each replaced occurrence showing the
/// alias of the name its name shows as (a forgotten one as itself), later
/// positions moved, every reference kept.
pub(crate) fn moved(review: SavedReview, text: &str, table: &NamesTable) -> (SavedReview, String) {
    let by = Translation {
        names: (table.names.iter())
            .map(|name| (name.id.clone(), name.id.clone()))
            .collect(),
        ..Translation::default()
    };
    let alias = |id: &str| {
        let shown = table.shown_id(id)?;
        table.name(shown).map(|name| name.alias.clone())
    };
    review.translated(text, &by, &alias)
}

/// The written review restores over its text and `table`: invariant 25's
/// "a converted document restores", checked before the table is kept.
pub(crate) fn check(review: &SavedReview, text: &str, table: &NamesTable) -> Result<(), Reason> {
    let door = Arc::new(TableNames(table.clone()));
    Review::restore_names(review.clone(), text, door, 0)
        .map(|_| ())
        .map_err(|_| Reason::DoesNotRestore)
}
