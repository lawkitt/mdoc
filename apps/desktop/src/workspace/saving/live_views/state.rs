//! The live views' state: each one's id, the document it names, its saved
//! record and its view, most recently viewed first, with which one is active
//! and which are evicted, and which wait for their last write; the opens
//! that wait to become tabs, and the tabs' viewing-copies folder. No GPUI.

use crate::workspace::saving::text;
use mdoc_store::{document_id::DocumentId, session_store::TabRecord};
use std::collections::HashSet;
use std::path::PathBuf;

/// How many documents stay live for their undo and scroll.
pub(in crate::workspace) const LIMIT: usize = 8;

/// What the workspace view carries out for a live-view transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum LiveViewsEffect {
    /// Activate this view: the next most recent, or a new placeholder.
    Activate(u64),
}

/// How eviction weighs a live view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Weight {
    /// Not a document (Home's placeholder): never counted nor evicted.
    Ignored,
    /// Counted, but kept while it works (a conversion, a prompt, a write).
    Busy,
    /// Counted, and evicted when it is the least recent beyond the limit.
    Idle,
}

pub(in crate::workspace) struct LiveView<V> {
    id: u64,
    record: TabRecord,
    /// The document this view holds, for finding it again.
    document: Option<DocumentId>,
    view: Option<V>,
}

impl<V> LiveView<V> {
    /// A tab outside any set, for tests of how tabs are labelled.
    #[cfg(test)]
    pub(in crate::workspace) fn detached(id: u64, record: TabRecord) -> Self {
        Self {
            id,
            record,
            document: None,
            view: None,
        }
    }

    pub(in crate::workspace) fn id(&self) -> u64 {
        self.id
    }

    /// What the session saves for this tab.
    pub(in crate::workspace) fn record(&self) -> &TabRecord {
        &self.record
    }

    pub(in crate::workspace) fn document(&self) -> Option<&DocumentId> {
        self.document.as_ref()
    }

    /// The document view, once the tab was first shown.
    pub(in crate::workspace) fn view(&self) -> Option<&V> {
        self.view.as_ref()
    }
}

pub(in crate::workspace) struct LiveViews<V> {
    tabs: Vec<LiveView<V>>,
    active: u64,
    next_id: u64,
    /// Home fills the card instead of the active tab.
    home: bool,
    /// Tabs whose close waits for their last text to be written: a write
    /// that fails keeps the tab and its edit.
    pub(in crate::workspace) closing_after_write: HashSet<u64>,
    /// Of those, the ones eviction closes: viewing one again keeps it.
    pub(in crate::workspace) evicting: HashSet<u64>,
    /// Views whose last write failed: their edit is in no file, so eviction
    /// keeps them.
    pub(in crate::workspace) unsaved: HashSet<u64>,
    /// Opens that wait for launch, or for a dialog to be answered, whole:
    /// their paths and the Project row they were dropped on.
    pub(in crate::workspace) pending_open: Vec<(Vec<PathBuf>, Option<String>)>,
    /// Opens wait in `pending_open` for a dialog to be answered.
    pub(in crate::workspace) awaiting_prompt: bool,
    /// Viewing copies of originals: an app-private cache folder, one
    /// subfolder per tab, removed when the tab closes and cleared at launch.
    pub(in crate::workspace) viewing_root: Option<PathBuf>,
}

impl<V> Default for LiveViews<V> {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            home: false,
            closing_after_write: HashSet::new(),
            evicting: HashSet::new(),
            unsaved: HashSet::new(),
            pending_open: Vec::new(),
            awaiting_prompt: false,
            viewing_root: None,
        }
    }
}

/// Recency order: `tabs[0]` is the most recently viewed.
impl<V> std::ops::Index<usize> for LiveViews<V> {
    type Output = LiveView<V>;

    fn index(&self, index: usize) -> &LiveView<V> {
        &self.tabs[index]
    }
}

impl<'a, V> IntoIterator for &'a LiveViews<V> {
    type Item = &'a LiveView<V>;
    type IntoIter = std::slice::Iter<'a, LiveView<V>>;

    fn into_iter(self) -> Self::IntoIter {
        self.tabs.iter()
    }
}

impl<V> LiveViews<V> {
    pub(in crate::workspace) fn len(&self) -> usize {
        self.tabs.len()
    }

    pub(in crate::workspace) fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub(in crate::workspace) fn iter(&self) -> std::slice::Iter<'_, LiveView<V>> {
        self.tabs.iter()
    }

    #[cfg(test)]
    pub(in crate::workspace) fn last(&self) -> Option<&LiveView<V>> {
        self.tabs.last()
    }

    pub(in crate::workspace) fn get(&self, id: u64) -> Option<&LiveView<V>> {
        self.tabs.iter().find(|tab| tab.id == id)
    }

    pub(super) fn get_mut(&mut self, id: u64) -> Option<&mut LiveView<V>> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    pub(in crate::workspace) fn position(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    pub(in crate::workspace) fn contains(&self, id: u64) -> bool {
        self.tabs.iter().any(|tab| tab.id == id)
    }

    pub(in crate::workspace) fn active(&self) -> u64 {
        self.active
    }

    pub(in crate::workspace) fn active_tab(&self) -> Option<&LiveView<V>> {
        self.get(self.active)
    }

    /// Whether Home was asked for. A placeholder tab also shows Home; the
    /// view knows which tabs are placeholders.
    pub(in crate::workspace) fn home(&self) -> bool {
        self.home
    }

    /// Add a view for `record` as the least recent; activating it brings it
    /// to the front. Returns its id.
    pub(in crate::workspace) fn push(&mut self, record: TabRecord) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let document = record.document();
        self.tabs.push(LiveView {
            id,
            record,
            document,
            view: None,
        });
        id
    }

    /// Name new blanks and older unnamed session records.
    /// The view supplies current titles, including unopened restored tabs,
    /// before any unnamed blank is initialized. Existing names stay intact.
    pub(in crate::workspace) fn name_blank_tabs(
        &mut self,
        names: impl IntoIterator<Item = String>,
    ) {
        let mut used: HashSet<_> = names.into_iter().collect();
        let mut number = 1;
        for tab in &mut self.tabs {
            if !tab.record.blank || tab.record.name.is_some() {
                continue;
            }
            loop {
                let name = text::untitled_file(number);
                number += 1;
                if used.insert(name.clone()) {
                    tab.record.name = Some(name);
                    break;
                }
            }
        }
    }

    /// The tab was first shown: keep its document view.
    pub(in crate::workspace) fn open(&mut self, id: u64, view: V) {
        if let Some(tab) = self.get_mut(id) {
            tab.view = Some(view);
        }
    }

    /// The user acted on blank tab `id` (none: on every tab), so it is no
    /// longer a placeholder that Home may replace.
    pub(in crate::workspace) fn keep_blank(&mut self, id: Option<u64>) {
        for tab in &mut self.tabs {
            if id.is_none_or(|id| id == tab.id) {
                tab.record.blank_disposable = false;
            }
        }
    }

    /// Tab `id` is shown as `name` until its document loads.
    pub(in crate::workspace) fn set_name(&mut self, id: u64, name: Option<String>) {
        if let Some(tab) = self.get_mut(id) {
            tab.record.name = name;
        }
    }

    /// Tab `id` now holds `document`. Returns the document it held.
    pub(in crate::workspace) fn set_document(
        &mut self,
        id: u64,
        document: Option<DocumentId>,
    ) -> Option<DocumentId> {
        let tab = self.get_mut(id)?;
        std::mem::replace(&mut tab.document, document)
    }

    /// Make `id` the active view, the most recent, and leave Home. False for
    /// an unknown view.
    pub(in crate::workspace) fn activate(&mut self, id: u64) -> bool {
        let Some(index) = self.position(id) else {
            return false;
        };
        let tab = self.tabs.remove(index);
        self.tabs.insert(0, tab);
        self.active = id;
        self.home = false;
        true
    }

    /// View `id` becomes the most recent after the active one, which
    /// stays active: the next eviction takes it last but one.
    pub(in crate::workspace) fn behind_active(&mut self, id: u64) {
        let Some(index) = self.position(id) else {
            return;
        };
        let tab = self.tabs.remove(index);
        let at = (self.position(self.active)).map_or(0, |active| active + 1);
        self.tabs.insert(at, tab);
    }

    /// The views `weigh` counts, most recent first.
    pub(in crate::workspace) fn recent(&self, weigh: impl Fn(&LiveView<V>) -> Weight) -> Vec<u64> {
        (self.tabs.iter())
            .filter(|tab| weigh(tab) != Weight::Ignored)
            .map(|tab| tab.id)
            .collect()
    }

    /// The views to evict so that at most `limit` counted ones stay: the
    /// least recent idle ones, never the active one.
    pub(in crate::workspace) fn evictable(
        &self,
        limit: usize,
        weigh: impl Fn(&LiveView<V>) -> Weight,
    ) -> Vec<u64> {
        let weights: Vec<_> = self.tabs.iter().map(|tab| (tab.id, weigh(tab))).collect();
        let mut over = (weights.iter())
            .filter(|(_, weight)| *weight != Weight::Ignored)
            .count()
            .saturating_sub(limit);
        let mut evicted = Vec::new();
        for (id, weight) in weights.iter().rev() {
            if over == 0 {
                break;
            }
            if *weight == Weight::Idle && *id != self.active {
                evicted.push(*id);
                over -= 1;
            }
        }
        evicted
    }

    pub(in crate::workspace) fn show_home(&mut self) {
        self.home = true;
    }

    /// Release view `id`. The last one leaves a placeholder for Home;
    /// releasing the active view activates the next most recent.
    pub(in crate::workspace) fn remove(
        &mut self,
        id: u64,
    ) -> Option<(LiveView<V>, Option<LiveViewsEffect>)> {
        let index = self.position(id)?;
        let tab = self.tabs.remove(index);
        let effect = if self.tabs.is_empty() {
            Some(LiveViewsEffect::Activate(self.push(TabRecord {
                blank: true,
                blank_disposable: true,
                ..TabRecord::default()
            })))
        } else if self.active == id {
            Some(LiveViewsEffect::Activate(
                self.tabs[index.min(self.tabs.len() - 1)].id,
            ))
        } else {
            None
        };
        Some((tab, effect))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault(hex: &str) -> DocumentId {
        DocumentId::Vault(mdoc_store::document_id::VaultId::parse(&hex.repeat(16)).unwrap())
    }

    fn named(hex: &str) -> TabRecord {
        let mut record = TabRecord::default();
        record.set_document(vault(hex));
        record
    }

    #[test]
    fn tabs_get_new_ids_in_order_and_a_record_names_its_document() {
        let mut tabs = LiveViews::<u8>::default();
        let a = tabs.push(named("0a"));
        let b = tabs.push(TabRecord::default());
        assert!(b > a);
        assert_eq!(tabs.get(a).unwrap().document(), Some(&vault("0a")));
        assert_eq!(tabs.get(b).unwrap().document(), None);
        assert_eq!(tabs.get(a).unwrap().view(), None);
        tabs.open(a, 7);
        assert_eq!(tabs.get(a).unwrap().view(), Some(&7));
        assert!(tabs.activate(b));
        assert!(!tabs.activate(99));
        assert_eq!(tabs.active(), b);
        tabs.show_home();
        assert!(tabs.home());
        assert!(tabs.activate(a));
        assert!(!tabs.home());
        assert_eq!(tabs.active_tab().map(LiveView::id), Some(a));
    }

    #[test]
    fn releasing_activates_the_next_most_recent_and_the_last_leaves_a_placeholder() {
        let mut tabs = LiveViews::<u8>::default();
        let [a, b, c] = [(); 3].map(|_| tabs.push(TabRecord::default()));
        tabs.activate(a);
        tabs.activate(c);
        tabs.activate(b);
        let (closed, effect) = tabs.remove(b).unwrap();
        assert_eq!(closed.id(), b);
        assert_eq!(effect, Some(LiveViewsEffect::Activate(c)));
        tabs.activate(c);
        assert_eq!(
            tabs.remove(c).unwrap().1,
            Some(LiveViewsEffect::Activate(a))
        );
        tabs.activate(a);
        assert!(tabs.remove(99).is_none());
        let Some((_, Some(LiveViewsEffect::Activate(placeholder)))) = tabs.remove(a) else {
            panic!("the last tab leaves a placeholder");
        };
        assert_eq!(tabs.len(), 1);
        let record = tabs.get(placeholder).unwrap().record();
        assert!(record.blank && record.blank_disposable);
    }

    #[test]
    fn records_change_only_through_named_transitions() {
        let mut tabs = LiveViews::<u8>::default();
        let [a, b] = [(); 2].map(|_| {
            tabs.push(TabRecord {
                blank: true,
                blank_disposable: true,
                ..TabRecord::default()
            })
        });
        tabs.keep_blank(Some(a));
        assert!(!tabs.get(a).unwrap().record().blank_disposable);
        assert!(tabs.get(b).unwrap().record().blank_disposable);
        tabs.keep_blank(None);
        assert!(!tabs.get(b).unwrap().record().blank_disposable);
        assert_eq!(tabs.set_document(a, Some(vault("0a"))), None);
        assert_eq!(tabs.set_document(a, Some(vault("0b"))), Some(vault("0a")));
        assert_eq!(tabs.set_document(99, None), None);
    }

    #[test]
    fn closing_an_inactive_tab_keeps_the_active_one() {
        let mut tabs = LiveViews::<u8>::default();
        let [a, b] = [(); 2].map(|_| tabs.push(TabRecord::default()));
        tabs.activate(a);
        assert_eq!(tabs.remove(b).unwrap().1, None);
        assert_eq!(tabs.active(), a);
    }

    #[test]
    fn viewing_brings_a_view_to_the_front_and_eviction_takes_the_least_recent_idle() {
        let mut tabs = LiveViews::<u8>::default();
        let ids: Vec<u64> = (0..10).map(|_| tabs.push(TabRecord::default())).collect();
        for id in &ids {
            tabs.activate(*id);
        }
        let all = |_: &LiveView<u8>| Weight::Idle;
        assert_eq!(
            tabs.recent(all),
            ids.iter().rev().copied().collect::<Vec<_>>()
        );
        // Ten views, a limit of eight: the two viewed first go.
        assert_eq!(tabs.evictable(LIMIT, all), [ids[0], ids[1]]);
        // A busy one is kept, so the next least recent goes in its place.
        let busy = ids[0];
        let weigh = |tab: &LiveView<u8>| {
            if tab.id() == busy {
                Weight::Busy
            } else {
                Weight::Idle
            }
        };
        assert_eq!(tabs.evictable(LIMIT, weigh), [ids[1], ids[2]]);
        // Uncounted views neither count nor go; the active one never goes.
        let placeholder = ids[1];
        let weigh = |tab: &LiveView<u8>| {
            if tab.id() == placeholder {
                Weight::Ignored
            } else {
                Weight::Idle
            }
        };
        assert_eq!(tabs.evictable(LIMIT, weigh), [ids[0]]);
        tabs.activate(ids[0]);
        assert_eq!(tabs.evictable(LIMIT, all), [ids[1], ids[2]]);
        assert_eq!(tabs.evictable(1, all).len(), 9);
        assert!(!tabs.evictable(0, all).contains(&ids[0]));
        assert_eq!(tabs.position(ids[0]), Some(0));
        assert_eq!(tabs.position(ids[9]), Some(1));
    }
}
