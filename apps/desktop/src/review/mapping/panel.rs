//! The Replacements panel: every identity with its mentions, searchable,
//! each mention shown with the words around it.
mod actions;
mod view;
use super::{DropTarget, MappingAction, PanelDrag, PanelFilter, PanelMenu};
pub(super) use crate::review::text::replacement_summary;
use crate::{document::DocumentView, review::APPLIED_ID, ui::Check};
use gpui::App;
use mdoc_pii::{Category, merge_hints::MergeHint};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

#[derive(Clone)]
pub(super) struct ReplacementRow {
    pub id: u64,
    pub original: Arc<str>,
    pub alias: String,
    pub category: Category,
    pub mentions: usize,
    pub applied: usize,
    /// Mentions kept as originals (unticked).
    pub kept: usize,
    search_original: String,
    search_alias: String,
    /// The full names of its possible matches ("daniel bennett"): each a
    /// decision still to make, found by its own name.
    search_doubts: String,
}

impl ReplacementRow {
    pub(super) fn tick(&self) -> Check {
        match (self.mentions > 0, self.kept > 0) {
            (true, false) => Check::On,
            (true, true) => Check::Mixed,
            _ => Check::Off,
        }
    }
    fn visible(&self, query: &str, filter: PanelFilter) -> bool {
        let shown = match filter {
            PanelFilter::All => true,
            PanelFilter::Proposed => self.mentions > self.applied || !self.search_doubts.is_empty(),
            PanelFilter::Applied => self.applied > 0,
            PanelFilter::Kept => self.kept > 0,
        };
        shown
            && (query.is_empty()
                || self.search_original.contains(query)
                || self.search_alias.contains(query)
                || self.search_doubts.contains(query))
    }
}

/// Immutable derived data. A review/text revision rebuilds it once; expansion,
/// filtering, selection and hover do not rescan document occurrences.
pub(super) struct PanelProjection {
    revision: (u64, u64),
    rows: Vec<Arc<ReplacementRow>>,
    members: HashMap<u64, Vec<PanelItem>>,
    active_aliases: HashSet<String>,
    kept: usize,
    /// Spans still written out in the preview, including the entire
    /// uncertain name, even when a filter hides its row.
    pub(super) unreplaced: Vec<Range<usize>>,
    /// Lazily filled only for drawn places, separately for Text and For AI.
    pub(super) excerpts:
        std::sync::Mutex<HashMap<(Range<usize>, bool), super::panel_rows::Excerpt>>,
    /// Places that may be someone else, decided on their own card.
    pub(super) doubts: usize,
    /// Names no other may be joined to: only possible matches are left.
    pub(super) only_asked: HashSet<u64>,
    /// Merge hints by the identity that shows them.
    hints: HashMap<u64, Vec<Arc<MergeHint>>>,
}
pub(super) struct EntriesCache {
    revision: (u64, u64),
    filter: PanelFilter,
    query: String,
    expanded: HashSet<u64>,
    dismissed: usize,
    keep: Option<super::keep_row::ListKeep>,
    entries: Arc<[PanelEntry]>,
}

/// Every panel row is this tall, so the list stays a uniform list.
pub(super) const ROW_HEIGHT: f32 = 34.;
/// One panel line: an entity row, or one of the expanded entity's mentions.
pub(super) type PanelEntry = (Arc<ReplacementRow>, PanelItem);
#[derive(Clone)]
pub(super) enum PanelItem {
    /// A category's label above its group headers: entities and mentions shown.
    /// Not focusable; navigation skips it.
    Category {
        entities: usize,
        mentions: usize,
    },
    Header,
    Mention(u64, Range<usize>, usize),
    /// A mention whose original is kept: listed, unticked.
    Kept(Range<usize>, usize),
    /// A place that may be someone else (#1880), with the full name it
    /// stands in: no checkbox, as its card decides it; a click opens it.
    Doubt(Range<usize>, Arc<str>),
    /// "Looks like … · Merge ×" under the header. Not a keyboard
    /// row: its Merge and × are Tab stops.
    Hint(Arc<MergeHint>),
    /// The question before its name is kept in this many places, then its
    /// buttons: two lines, as every row is as tall.
    KeepQuestion(usize),
    KeepAnswers(usize),
}
impl PanelItem {
    pub(super) fn mention(&self) -> Option<u64> {
        match self {
            Self::Mention(annotation, ..) => Some(*annotation),
            _ => None,
        }
    }
}

impl DocumentView {
    pub(super) fn replacement_projection(&self, cx: &App) -> Arc<PanelProjection> {
        let mapping = &self.pii.mapping;
        let revision = (self.pii.review.revision(), self.editor.read(cx).revision());
        if let Some(cached) = mapping.projection.borrow().as_ref()
            && cached.revision == revision
        {
            return cached.clone();
        }
        let review = &self.pii.review;
        let mut rows = BTreeMap::<u64, ReplacementRow>::new();
        let mut members = HashMap::<u64, Vec<PanelItem>>::new();
        let mut add = |id, original: Arc<str>, applied: Option<bool>| {
            let Some(identity) = review.identity(id) else {
                return;
            };
            let row = rows.entry(id).or_insert_with(|| ReplacementRow {
                id,
                original,
                alias: identity.alias.clone(),
                category: identity.category,
                mentions: 0,
                applied: 0,
                kept: 0,
                search_original: String::new(),
                search_alias: String::new(),
                search_doubts: String::new(),
            });
            match applied {
                Some(applied) => {
                    row.mentions += 1;
                    row.applied += applied as usize;
                }
                None => row.kept += 1,
            }
        };
        let asked = review.uncertain_mentions();
        let only_asked =
            mdoc_session::review::only_asked_of(&asked, review, self.editor.read(cx).text());
        let mut unreplaced: Vec<_> = asked.iter().map(|m| m.name.clone()).collect();
        let uncertain: HashMap<Range<usize>, Arc<str>> = (asked.into_iter())
            .map(|m| (m.range, m.words.into()))
            .collect();
        for c in review.candidates() {
            if !uncertain.contains_key(&c.range) {
                unreplaced.push(c.range.clone());
            }
            if let (Some(id), Some(group)) = (
                review.occurrence_identity(c.variant, &c.range),
                review.variant(c.variant),
            ) {
                if let Some(name) = uncertain.get(&c.range) {
                    members
                        .entry(id)
                        .or_default()
                        .push(PanelItem::Doubt(c.range.clone(), name.clone()));
                    continue;
                }
                add(id, group.original.clone(), Some(false));
                members
                    .entry(id)
                    .or_default()
                    .push(PanelItem::Mention(c.id, c.range.clone(), 0));
            }
        }
        // A name its table forgot has no row (Decision 16): its alias stays.
        for a in (review.applied().iter()).filter(|a| !review.of_forgotten_name(a)) {
            add(a.step.identity, review.applied_wording(a), Some(true));
            members
                .entry(a.step.identity)
                .or_default()
                .push(PanelItem::Mention(APPLIED_ID | a.id, a.range.clone(), 0));
        }
        let kept = self.kept_entries();
        let kept_count = kept.len();
        let mut orphans = Vec::new();
        for (range, original, identity) in kept {
            unreplaced.push(range.clone());
            if let Some(id) = identity {
                members
                    .entry(id)
                    .or_default()
                    .push(PanelItem::Kept(range, 0));
                if review.identity(id).is_some() {
                    add(id, original, None);
                } else {
                    orphans.push((id, original));
                }
            }
        }
        for (id, original) in orphans {
            let Some(name) = mapping.kept_names.get(&original) else {
                continue;
            };
            let row = rows.entry(id).or_insert_with(|| ReplacementRow {
                id,
                original: original.clone(),
                alias: name.alias.clone(),
                category: name.category,
                mentions: 0,
                applied: 0,
                kept: 0,
                search_original: String::new(),
                search_alias: String::new(),
                search_doubts: String::new(),
            });
            row.kept += 1;
        }
        for items in members.values_mut() {
            // A possible match is the decision left to make: it leads its
            // person's places, so it is in view without scrolling.
            items.sort_by_key(|item| match item {
                PanelItem::Doubt(range, _) => (false, range.start),
                PanelItem::Mention(_, range, _) | PanelItem::Kept(range, _) => (true, range.start),
                _ => (true, 0),
            });
            // Number before filtering, in the card's order. A possible
            // match is decided separately and never takes a number.
            for (i, number) in items
                .iter_mut()
                .filter_map(|item| match item {
                    PanelItem::Mention(_, _, n) | PanelItem::Kept(_, n) => Some(n),
                    _ => None,
                })
                .enumerate()
            {
                *number = i + 1;
            }
        }
        unreplaced.sort_by_key(|r| r.start);
        // Both ends must be ordered for lookup by the end of a span.
        unreplaced.dedup_by(|later, first| {
            if later.start >= first.end {
                return false;
            }
            first.end = first.end.max(later.end);
            true
        });
        let mut rows: Vec<_> = rows
            .into_values()
            .map(|mut row| {
                row.search_original = row.original.to_lowercase();
                row.search_alias = row.alias.to_lowercase();
                row.search_doubts = (members.get(&row.id).into_iter().flatten())
                    .filter_map(|item| match item {
                        PanelItem::Doubt(_, name) => Some(name.to_lowercase()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                Arc::new(row)
            })
            .collect();
        rows.sort_by_key(|row| Category::ALL.iter().position(|c| *c == row.category));
        let active_aliases = rows
            .iter()
            .filter(|row| row.mentions > 0)
            .map(|row| row.alias.clone())
            .collect();
        let listed: HashSet<u64> = rows.iter().map(|row| row.id).collect();
        let mut hints = HashMap::<u64, Vec<Arc<MergeHint>>>::new();
        for hint in review.merge_hints() {
            if listed.contains(&hint.from) && listed.contains(&hint.into) {
                hints.entry(hint.from).or_default().push(Arc::new(hint));
            }
        }
        let projection = Arc::new(PanelProjection {
            revision,
            rows,
            members,
            active_aliases,
            kept: kept_count,
            unreplaced,
            excerpts: Default::default(),
            doubts: uncertain.len(),
            only_asked,
            hints,
        });
        *mapping.projection.borrow_mut() = Some(projection.clone());
        projection
    }

    /// Entity ids in the panel's row order (category, then entity).
    pub(super) fn panel_entity_order(&self, cx: &App) -> Vec<u64> {
        self.replacement_projection(cx)
            .rows
            .iter()
            .map(|row| row.id)
            .collect()
    }

    fn replacement_query(&self, cx: &App) -> String {
        self.pii
            .mapping
            .search
            .read(cx)
            .value()
            .trim()
            .to_lowercase()
    }
    /// Names still to replace: the list's rows with a pending mention, the
    /// unit of the Review tab's count (#1314).
    pub(crate) fn pending_name_count(&self, cx: &App) -> usize {
        (self.replacement_projection(cx).rows.iter())
            .filter(|row| row.mentions > row.applied)
            .count()
    }
    /// The places still to replace, as the Review tab's footer counts them:
    /// pending mentions but the ones that may be someone else.
    pub(crate) fn pending_place_count(&self, cx: &App) -> usize {
        (self.pii.review.remaining()).saturating_sub(self.replacement_projection(cx).doubts)
    }
    /// What is still to decide, in names: the names to replace and each
    /// place that may be someone else (#1880), which its card decides.
    pub(crate) fn pending_decision_count(&self, cx: &App) -> usize {
        // Daniel Bennett twice is one name to decide.
        self.pending_name_count(cx) + self.pii.review.uncertain_people()
    }
    /// Names with an applied replacement, in the same unit.
    pub(crate) fn applied_name_count(&self, cx: &App) -> usize {
        (self.replacement_projection(cx).rows.iter())
            .filter(|row| row.applied > 0)
            .count()
    }
    pub(in crate::review) fn kept_mention_count(&self, cx: &App) -> usize {
        self.replacement_projection(cx).kept
    }
    pub(in crate::review) fn project_alias_is_present(&self, alias: &str, cx: &App) -> bool {
        self.replacement_projection(cx)
            .active_aliases
            .contains(alias)
    }

    /// A point on the first visible name header for a headless right-click.
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(crate) fn render_name_point(&self, cx: &App) -> Option<gpui::Point<gpui::Pixels>> {
        let list = self.pii.mapping.list_scroll.0.borrow();
        let bounds = list.base_handle.bounds();
        self.replacement_entries(cx)
            .iter()
            .enumerate()
            .find_map(|(i, (_, item))| {
                let y = bounds.top()
                    + list.base_handle.offset().y
                    + gpui::px(ROW_HEIGHT * (i as f32 + 0.5));
                let point = gpui::point(bounds.center().x, y);
                (matches!(item, PanelItem::Header) && bounds.contains(&point)).then_some(point)
            })
    }

    /// Cached flat presentation over the immutable grouped projection. The
    /// virtual list and keyboard navigation use the exact same row ordering.
    pub(super) fn replacement_entries(&self, cx: &App) -> Arc<[PanelEntry]> {
        let mapping = &self.pii.mapping;
        let query = self.replacement_query(cx);
        let keep = self.list_keep(cx);
        let revision = (self.pii.review.revision(), self.editor.read(cx).revision());
        if let Some(cached) = mapping.entries_cache.borrow().as_ref()
            && cached.revision == revision
            && cached.filter == mapping.filter
            && cached.query == query
            && cached.expanded == mapping.expanded
            && cached.dismissed == mapping.dismissed_hint_count()
            && cached.keep == keep
        {
            return cached.entries.clone();
        }
        let projection = self.replacement_projection(cx);
        let rows: Vec<_> = projection
            .rows
            .iter()
            .filter(|row| row.visible(&query, mapping.filter))
            .collect();
        let mut entries = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            if i == 0 || rows[i - 1].category != row.category {
                let group = rows[i..].iter().take_while(|r| r.category == row.category);
                let (entities, mentions) =
                    group.fold((0, 0), |(e, m), r| (e + 1, m + r.mentions + r.kept));
                entries.push(((*row).clone(), PanelItem::Category { entities, mentions }));
            }
            entries.push(((*row).clone(), PanelItem::Header));
            if let Some(ask) = keep.filter(|ask| ask.name == row.id) {
                entries.push(((*row).clone(), PanelItem::KeepQuestion(ask.places)));
                entries.push(((*row).clone(), PanelItem::KeepAnswers(ask.places)));
            }
            for hint in projection.hints.get(&row.id).into_iter().flatten() {
                if !(self.hint_names(hint)).is_some_and(|(a, b)| mapping.hint_dismissed(&a, &b)) {
                    entries.push(((*row).clone(), PanelItem::Hint(hint.clone())));
                }
            }
            // A collapsed identity still shows its possible matches: they
            // are the decisions left, and must not hide behind a fold.
            let expanded = mapping.expanded.contains(&row.id);
            if let Some(items) = projection.members.get(&row.id) {
                for item in items {
                    if !expanded && !matches!(item, PanelItem::Doubt(..)) {
                        continue;
                    }
                    let shown = match item {
                        PanelItem::Mention(annotation, ..) => {
                            mapping.filter.shows(annotation & APPLIED_ID != 0)
                                || mapping.filter == PanelFilter::Kept
                        }
                        PanelItem::Kept(..) => {
                            !matches!(mapping.filter, PanelFilter::Proposed | PanelFilter::Applied)
                        }
                        PanelItem::Doubt(..) => {
                            matches!(mapping.filter, PanelFilter::All | PanelFilter::Proposed)
                        }
                        _ => false,
                    };
                    if shown {
                        entries.push(((*row).clone(), item.clone()));
                    }
                }
            }
        }
        let entries: Arc<[PanelEntry]> = entries.into();
        *mapping.entries_cache.borrow_mut() = Some(EntriesCache {
            revision,
            query,
            filter: mapping.filter,
            expanded: mapping.expanded.clone(),
            dismissed: mapping.dismissed_hint_count(),
            keep,
            entries: entries.clone(),
        });
        entries
    }

    /// Keep the active mention's panel row in view, e.g. after ‹ › navigation.
    pub(super) fn reveal_active_row(&self, cx: &App) {
        let Some(annotation) = self.active_annotation() else {
            return;
        };
        if let Some(index) = self
            .replacement_entries(cx)
            .iter()
            .position(|(_, item)| item.mention() == Some(annotation))
        {
            self.pii
                .mapping
                .list_scroll
                .scroll_to_item(index, gpui::ScrollStrategy::Nearest);
        }
    }

    /// Whether every identity the panel lists is expanded.
    pub(crate) fn all_identities_expanded(&self, cx: &App) -> bool {
        let entries = self.replacement_entries(cx);
        let mut headers = entries
            .iter()
            .filter(|(_, item)| matches!(item, PanelItem::Header))
            .peekable();
        headers.peek().is_some()
            && headers.all(|(row, _)| self.pii.mapping.expanded.contains(&row.id))
    }
}

#[cfg(test)]
impl DocumentView {
    /// Each applied mention's wording as its panel row and, selected, the
    /// popup header show it.
    pub(crate) fn applied_wordings_shown(&mut self, cx: &App) -> Vec<Arc<str>> {
        let projection = self.replacement_projection(cx);
        let applied: Vec<_> = (self.pii.review.applied().iter())
            .map(|a| (a.id, a.step.identity))
            .collect();
        let mut shown = Vec::new();
        for (id, identity) in applied {
            let rows = projection.rows.iter().filter(|r| r.id == identity);
            shown.extend(rows.map(|r| r.original.clone()));
            self.pii.mapping.select(super::Selection::Applied(id));
            shown.extend(self.active_original());
        }
        self.pii.mapping.deselect();
        shown
    }
}
