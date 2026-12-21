//! Home's state: the Continue strip's cards and the palette's search over
//! the Vault's summaries, worked out from the manifest in memory, with no
//! GPUI.

use super::text;
use crate::app::clock;
use mdoc_vault::{DocumentSummary, ProjectSummary, ReplyOwner, ReplySummary};
use std::{cmp::Reverse, collections::HashMap};

/// How many rows Continue shows.
pub(in crate::workspace) const STRIP_CARDS: usize = 3;

/// How long a saved reply stays in Continue: a week (#1435).
pub(in crate::workspace) const REPLY_RECENT: u64 = 7 * 86_400;

/// How many documents a palette search lists.
pub(in crate::workspace) const SEARCH_LIMIT: usize = 50;

/// One card of the Continue strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Card {
    /// A document that needs review; `proposed` is a live view's count
    /// (none for a closed document, whose count the manifest doesn't keep).
    Document {
        summary: DocumentSummary,
        proposed: Option<usize>,
    },
    Reply(ReplySummary),
}

impl Card {
    /// Its document's or reply's id.
    pub(in crate::workspace) fn id(&self) -> &str {
        match self {
            Self::Document { summary, .. } => &summary.id,
            Self::Reply(reply) => &reply.id,
        }
    }

    /// When it last changed, in seconds since the epoch.
    pub(in crate::workspace) fn at(&self) -> u64 {
        match self {
            Self::Document { summary, .. } => summary.updated,
            Self::Reply(reply) => reply.created,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::workspace) struct Strip {
    /// Shown at all: something needs review or a reply was saved lately.
    pub(in crate::workspace) shown: bool,
    pub(in crate::workspace) cards: Vec<Card>,
    /// Every document that needs review, shown or not.
    pub(in crate::workspace) need_review: usize,
}

/// Whether `summary` needs review: no scan of all its text was saved, or
/// it has proposals left
/// ([`proposals`]). A document kept from AI never does. The Project page's
/// Documents segment uses the same rule.
pub(in crate::workspace) fn needs_review(
    summary: &DocumentSummary,
    proposed: Option<usize>,
) -> bool {
    // The sample is shown done: it never asks for a review (#1437).
    !summary.exclude_from_ai
        && !crate::workspace::sample::is_sample(summary)
        && (proposed.is_some_and(|n| n > 0) || !summary.scanned)
}

/// Proposals left in `summary`'s document: what its live view has now,
/// `live`, or else what its last save counted.
pub(in crate::workspace) fn proposals(
    summary: &DocumentSummary,
    live: Option<usize>,
) -> Option<usize> {
    live.or_else(|| (summary.counts).map(|counts| counts.proposed as usize))
        .filter(|&n| n > 0)
}

/// Continue: documents that need review and replies saved in the last
/// [`REPLY_RECENT`] before `now`, newest first, at most [`STRIP_CARDS`].
/// `live` holds each live view's proposals left, by document id.
pub(in crate::workspace) fn strip(
    documents: &[DocumentSummary],
    replies: &[ReplySummary],
    live: &HashMap<String, usize>,
    now: u64,
) -> Strip {
    let mut cards: Vec<Card> = documents
        .iter()
        .filter_map(|summary| {
            let proposed = proposals(summary, live.get(&summary.id).copied());
            needs_review(summary, proposed).then(|| Card::Document {
                summary: summary.clone(),
                proposed,
            })
        })
        .collect();
    let need_review = cards.len();
    cards.extend(
        (replies.iter())
            .filter(|reply| now.saturating_sub(reply.created) <= REPLY_RECENT)
            .cloned()
            .map(Card::Reply),
    );
    // Stable: equal times keep documents before replies, each in the
    // Vault's order.
    cards.sort_by_key(|card| Reverse(card.at()));
    cards.truncate(STRIP_CARDS);
    Strip {
        shown: !cards.is_empty(),
        cards,
        need_review,
    }
}

/// A Project as Home's library draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) struct ProjectCard {
    pub(in crate::workspace) summary: ProjectSummary,
    pub(in crate::workspace) documents: usize,
    pub(in crate::workspace) replies: usize,
    pub(in crate::workspace) need_review: usize,
    /// Its last change, or its members' or replies' if later.
    pub(in crate::workspace) updated: u64,
    /// It holds the sample (#1437).
    pub(in crate::workspace) sample: bool,
}

/// Home's library: the Projects in the sidebar's order, the Unfiled
/// documents newest first, and how many documents need review in all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::workspace) struct Library {
    pub(in crate::workspace) projects: Vec<ProjectCard>,
    /// Each Unfiled document, with whether it needs review.
    pub(in crate::workspace) unfiled: Vec<(DocumentSummary, bool)>,
    pub(in crate::workspace) documents: usize,
    pub(in crate::workspace) need_review: usize,
}

impl Library {
    /// Nothing at all to show: the empty Vault's invitation instead.
    pub(in crate::workspace) fn is_empty(&self) -> bool {
        self.projects.is_empty() && self.unfiled.is_empty()
    }
}

/// The library of `projects` (in their shown order), `documents` and
/// `replies`; `needs` says whether a document needs review.
pub(in crate::workspace) fn library(
    projects: &[ProjectSummary],
    documents: &[DocumentSummary],
    replies: &[ReplySummary],
    needs: impl Fn(&DocumentSummary) -> bool,
) -> Library {
    let mut cards: Vec<ProjectCard> = (projects.iter())
        .map(|summary| ProjectCard {
            summary: summary.clone(),
            documents: 0,
            replies: 0,
            need_review: 0,
            updated: summary.updated,
            sample: false,
        })
        .collect();
    let at: HashMap<&str, usize> = (projects.iter().enumerate())
        .map(|(i, project)| (project.id.as_str(), i))
        .collect();
    let mut unfiled = Vec::new();
    let mut need_review = 0;
    let mut home_of: HashMap<&str, usize> = HashMap::new();
    for summary in documents {
        let needs = needs(summary);
        need_review += usize::from(needs);
        // A document whose Project record didn't load stays out of Unfiled.
        match summary.project.as_deref().map(|id| at.get(id)) {
            Some(None) => {}
            Some(Some(&i)) => {
                let card = &mut cards[i];
                card.documents += 1;

                card.need_review += usize::from(needs);
                card.updated = card.updated.max(summary.updated);
                home_of.insert(&summary.id, i);
            }
            None => unfiled.push((summary.clone(), needs)),
        }
    }
    for reply in replies {
        let i = match &reply.owner {
            ReplyOwner::Project(id) => at.get(id.as_str()).copied(),
            ReplyOwner::Document(id) => home_of.get(id.as_str()).copied(),
        };
        if let Some(i) = i {
            cards[i].replies += 1;
            cards[i].updated = cards[i].updated.max(reply.created);
        }
    }
    unfiled.sort_by_key(|(summary, _)| Reverse(summary.updated));
    let samples = crate::workspace::sample::sample_only(documents);
    for card in &mut cards {
        card.sample = samples.contains(&card.summary.id);
    }
    Library {
        projects: cards,
        unfiled,
        documents: documents.len(),
        need_review,
    }
}

/// Seconds since the epoch now, as the Vault stamps its records.
pub(in crate::workspace) fn now() -> u64 {
    clock::seconds(clock::now())
}

/// How long ago `at` was, at `now` (both seconds since the epoch): "just
/// now", "5 min ago", "3 h ago", "yesterday", "4 days ago", then the date.
pub(in crate::workspace) fn age(at: u64, now: u64) -> String {
    let seconds = now.saturating_sub(at);
    match seconds {
        0..60 => crate::i18n::t(text::JUST_NOW).into(),
        60..3_600 => text::minutes_ago(seconds / 60),
        3_600..86_400 => text::hours_ago(seconds / 3_600),
        86_400..172_800 => crate::i18n::t(text::YESTERDAY).into(),
        172_800..604_800 => text::days_ago(seconds / 86_400),
        _ => chrono::DateTime::from_timestamp(at as i64, 0).map_or_else(String::new, |date| {
            let date = date.with_timezone(&chrono::Local);
            let year = |d: &chrono::DateTime<chrono::Local>| chrono::Datelike::year(d);
            let this_year = chrono::DateTime::from_timestamp(now as i64, 0)
                .is_some_and(|today| year(&today.with_timezone(&chrono::Local)) == year(&date));
            date.format(if this_year {
                crate::i18n::t(text::DATE_THIS_YEAR)
            } else {
                crate::i18n::t(text::DATE_OTHER_YEAR)
            })
            .to_string()
        }),
    }
}

/// The local day `at` falls on, seen at `now`: "Today", "Yesterday", "27
/// Nov", or "27 Nov 2025" in another year. A card's date (#1434).
pub(in crate::workspace) fn day_of(at: u64, now: u64) -> String {
    use chrono::Datelike;
    let local = |s: u64| {
        chrono::DateTime::from_timestamp(s as i64, 0).map(|d| d.with_timezone(&chrono::Local))
    };
    let (Some(date), Some(today)) = (local(at), local(now)) else {
        return String::new();
    };
    let days = today
        .date_naive()
        .signed_duration_since(date.date_naive())
        .num_days();
    match days {
        0 => crate::i18n::t(text::TODAY).into(),
        1 => crate::i18n::t(text::YESTERDAY_DAY).into(),
        _ => date
            .format(if date.year() == today.year() {
                crate::i18n::t(text::DATE_THIS_YEAR)
            } else {
                crate::i18n::t(text::DATE_OTHER_YEAR)
            })
            .to_string(),
    }
}

/// What a palette query finds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::workspace) struct Found {
    pub(in crate::workspace) documents: Vec<DocumentSummary>,
    pub(in crate::workspace) projects: Vec<ProjectSummary>,
}

/// The query's words, lowercased; none for an empty query.
pub(super) fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

/// How well `words` match `text` (lowercased), best first: `text` starts
/// with the query, every word starts a word of `text`, `text` contains every
/// word; `None` when a word is missing.
pub(super) fn rank(words: &[String], text: &str) -> Option<u8> {
    if !words.iter().all(|word| text.contains(word.as_str())) {
        return None;
    }
    if text.starts_with(&words.join(" ")) {
        return Some(0);
    }
    let starts = |word: &String| {
        text.split(|c: char| !c.is_alphanumeric())
            .any(|part| part.starts_with(word.as_str()))
    };
    Some(if words.iter().all(starts) { 1 } else { 2 })
}

/// Search the Vault's titles and Project names for `query`. A document
/// matches when each word is in its title or its Project's name; those
/// matched by title come first, best match then most recently updated.
/// Projects match by name, best match first, then in `projects`' order.
/// An empty query finds nothing.
pub(in crate::workspace) fn search(
    query: &str,
    projects: &[ProjectSummary],
    documents: &[DocumentSummary],
) -> Found {
    let words = words(query);
    if words.is_empty() {
        return Found::default();
    }
    let names: HashMap<&str, String> = projects
        .iter()
        .map(|project| (project.id.as_str(), project.name.to_lowercase()))
        .collect();
    let mut found: Vec<(u8, &DocumentSummary)> = documents
        .iter()
        .filter_map(|summary| {
            let title = summary.title.to_lowercase();
            if let Some(rank) = rank(&words, &title) {
                return Some((rank, summary));
            }
            let project = (summary.project.as_deref())
                .and_then(|id| names.get(id))
                .map_or("", String::as_str);
            let each = words
                .iter()
                .all(|word| title.contains(word.as_str()) || project.contains(word.as_str()));
            each.then_some((3, summary))
        })
        .collect();
    found.sort_by_key(|(rank, summary)| (*rank, Reverse(summary.updated)));
    let mut ranked: Vec<(u8, &ProjectSummary)> = projects
        .iter()
        .filter_map(|project| Some((rank(&words, &project.name.to_lowercase())?, project)))
        .collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    Found {
        documents: (found.into_iter().take(SEARCH_LIMIT))
            .map(|(_, summary)| summary.clone())
            .collect(),
        projects: ranked.into_iter().map(|(_, p)| p.clone()).collect(),
    }
}
