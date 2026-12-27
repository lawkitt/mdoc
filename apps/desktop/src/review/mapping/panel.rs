//! The Replacements panel: every identity with its mentions, searchable,
//! each mention shown with the words around it.
mod actions;
mod view;
use super::{DropTarget, PanelDrag, PanelFilter, PanelMenu};
pub(super) use crate::review::text::replacement_summary;
use crate::{document::DocumentView, review::shown::Kind, ui::Check};
use gpui::App;
use mdoc_pii::Category;
use mdoc_session::open::Hint;
use std::{
    collections::{HashMap, HashSet},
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
    /// Mentions kept as originals (unticked): then it has no others.
    pub kept: usize,
    search: String,
}

impl ReplacementRow {
    pub(super) fn tick(&self) -> Check {
        match self.mentions {
            0 => Check::Off,
            _ => Check::On,
        }
    }
    fn visible(&self, query: &str, filter: PanelFilter) -> bool {
        let shown = match filter {
            PanelFilter::All => true,
            PanelFilter::Proposed => self.mentions > self.applied,
            PanelFilter::Applied => self.applied > 0,
            PanelFilter::Kept => self.kept > 0,
        };
        shown && (query.is_empty() || self.search.contains(query))
    }
}

/// Immutable derived data. A review/text revision rebuilds it once; expansion,
/// filtering, selection and hover do not rescan document occurrences.
pub(super) struct PanelProjection {
    revision: (u64, u64),
    rows: Vec<Arc<ReplacementRow>>,
    members: HashMap<u64, Vec<PanelItem>>,
    /// Spans still written out in the preview, even when a filter hides
    /// their row.
    pub(super) unreplaced: Vec<Range<usize>>,
    /// Lazily filled only for drawn places, separately for Text and For AI.
    pub(super) excerpts:
        std::sync::Mutex<HashMap<(Range<usize>, bool), super::panel_rows::Excerpt>>,
    /// Merge hints by the name that shows them.
    hints: HashMap<u64, Vec<Arc<Hint>>>,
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
    /// A place by its annotation, whatever is decided there, and its number.
    Mention(u64, Range<usize>, usize),
    /// "Looks like … · Merge ×" under the header. Not a keyboard
    /// row: its Merge and × are Tab stops.
    Hint(Arc<Hint>),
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
        let revision = (self.pii.shown.revision, self.editor.read(cx).revision());
        if let Some(cached) = mapping.projection.borrow().as_ref()
            && cached.revision == revision
        {
            return cached.clone();
        }
        let shown = &self.pii.shown;
        let rows = (shown.names.iter())
            .map(|name| {
                let words = name.words.iter().map(|words| words.to_lowercase());
                let search = words.chain([name.alias.to_lowercase()]);
                Arc::new(ReplacementRow {
                    id: name.id,
                    original: name.words(),
                    alias: name.alias.clone(),
                    category: name.category,
                    mentions: name.asked + name.replaced,
                    applied: name.replaced,
                    kept: name.kept,
                    search: search.collect::<Vec<_>>().join("\n"),
                })
            })
            .collect();
        // Somebody forgotten has places but no row: the alias stays.
        let members = (shown.names.iter())
            .map(|name| {
                let places = shown.of_name(name.id).enumerate();
                let items =
                    places.map(|(i, one)| PanelItem::Mention(one.id, one.range.clone(), i + 1));
                (name.id, items.collect())
            })
            .collect();
        let unreplaced = (shown.places.iter())
            .filter(|place| place.kind != Kind::Replaced)
            .map(|place| place.range.clone())
            .collect();
        let mut hints = HashMap::<u64, Vec<Arc<Hint>>>::new();
        for mut hint in self.pii.open.hints(&shown.rows, |_, _| false) {
            hint.words = mdoc_pii::view::as_read(&hint.words).into_owned();
            hints.entry(hint.from).or_default().push(Arc::new(hint));
        }
        let projection = Arc::new(PanelProjection {
            revision,
            rows,
            members,
            unreplaced,
            excerpts: Default::default(),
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
    /// The places still to replace.
    pub(crate) fn pending_place_count(&self) -> usize {
        self.pii.shown.asked()
    }
    /// Names with an applied replacement, in the same unit.
    pub(crate) fn applied_name_count(&self, cx: &App) -> usize {
        (self.replacement_projection(cx).rows.iter())
            .filter(|row| row.applied > 0)
            .count()
    }
    /// The names that look like name `id`.
    pub(super) fn names_like(&self, id: u64, cx: &App) -> Vec<u64> {
        let projection = self.replacement_projection(cx);
        (projection.hints.values().flatten())
            .filter_map(|hint| match id {
                _ if hint.from == id => Some(hint.into),
                _ if hint.into == id => Some(hint.from),
                _ => None,
            })
            .collect()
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
        let revision = (self.pii.shown.revision, self.editor.read(cx).revision());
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
                if !mapping.hint_dismissed(hint.from, hint.into) {
                    entries.push(((*row).clone(), PanelItem::Hint(hint.clone())));
                }
            }
            if mapping.expanded.contains(&row.id) {
                let items = projection.members.get(&row.id).into_iter().flatten();
                for item in items {
                    let place = item.mention().and_then(|id| self.pii.shown.place(id));
                    if place.is_some_and(|place| mapping.filter.shows(place.kind)) {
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
        let applied: Vec<_> = (self.pii.shown.all(Kind::Replaced))
            .map(|place| (place.at, place.name))
            .collect();
        let mut shown = Vec::new();
        for (at, name) in applied {
            let rows = projection.rows.iter().filter(|r| r.id == name);
            shown.extend(rows.map(|r| r.original.clone()));
            self.pii.mapping.select(at);
            shown.extend(self.active_original());
        }
        self.pii.mapping.deselect();
        shown
    }
}
