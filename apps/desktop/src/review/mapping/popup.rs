//! What the replacement popup changes: the mentions its scope reaches (This
//! mention, Same wording or Entire entity), the alias it picks, and its
//! draft until the change lands.
use super::{KeepAsk, Leaves, Marked, Scope};
use crate::names::Names;
use crate::review::{
    decision_log::{Decision, Mentions},
    shown::{Kind, Name, Place, number_of},
    text,
};
use crate::{
    document::DocumentView,
    review::{PiiClosePopup, Popup},
};
use gpui::{App, Context, Focusable, Window, px};
use mdoc_pii::{
    Category,
    rules::{Number, Refused},
};
use mdoc_session::open::{Choice, OnlyHere, Who, Why};
use std::{collections::HashSet, ops::Range, rc::Rc, sync::Arc};

/// Where ‹ › and ← → move the popup among an entity's mentions.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::review) enum Step {
    Previous,
    Next,
    First,
    Last,
}
/// An entity offered for linking or ownership, labelled with an original.
#[derive(Clone)]
pub(super) struct AliasTarget {
    pub id: u64,
    pub alias: String,
    pub original: String,
    pub category: Category,
    pub suggested: bool,
    /// All its words, for the search.
    words: Vec<Arc<str>>,
}
impl AliasTarget {
    fn has(&self, query: &str) -> bool {
        query.is_empty()
            || mdoc_session::names::alias_has(&self.alias, self.category, query)
            || (self.words.iter()).any(|words| words.to_lowercase().contains(query))
    }
    /// Whether it is called something with a word that begins with `typed`.
    fn begins(&self, typed: &str) -> bool {
        !typed.is_empty()
            && self.words.iter().any(|words| {
                let words = words.to_lowercase();
                (words.match_indices(typed)).any(|(at, _)| {
                    let before = words[..at].chars().next_back();
                    before.is_none_or(|c| !c.is_alphanumeric())
                })
            })
    }
    /// Whether `typed` is its whole alias.
    pub(super) fn is_alias(&self, typed: &str) -> bool {
        number_of(self.id).is_some() && self.alias.eq_ignore_ascii_case(typed)
    }
}
/// All names that the document knows.
pub(super) struct ProjectNames {
    pub names: Names,
    /// Those of its Project for "Same as…", also who stands in none of its
    /// text.
    targets: Arc<[AliasTarget]>,
    /// Of whom "Same as…" gives only the places here.
    pub only_here: OnlyHere,
}
/// Those, as of a revision of what is shown and the changes of what is kept
/// apart.
pub(super) type Known = ((u64, u64), Rc<ProjectNames>);
/// A join that Separate takes back: the last one made, of all that the name of
/// a place went through.
pub(super) struct Join {
    pub name: Number,
    pub words: String,
    pub into: String,
    /// How many documents it changes.
    pub documents: usize,
}
/// The last answer to what a label would give, for the next frames.
pub(super) struct Renamed {
    /// What was shown when it was asked.
    shown: u64,
    choice: Choice,
    label: String,
    says: Option<Result<String, String>>,
}
impl DocumentView {
    fn all_alias_targets(&self, query: &str, owner: bool) -> Vec<AliasTarget> {
        let active = self.selected_entity();
        let category = self.own_category();
        let alike = active.map_or_else(Vec::new, |id| self.names_like(id));
        let elsewhere = self.project_targets();
        let mut targets: Vec<_> = (self.pii.shown.names.iter())
            .filter(|name| Some(name.id) != active && name.asked + name.replaced > 0)
            .filter(|name| {
                let owns = matches!(name.category, Category::Person | Category::Organization);
                !owner || owns && name.number().is_some()
            })
            .map(|name| AliasTarget {
                id: name.id,
                alias: name.alias.clone(),
                original: name.words().to_string(),
                category: name.category,
                suggested: alike.contains(&name.id),
                // What other documents call it finds it too.
                words: (elsewhere.iter())
                    .filter(|target| target.id == name.id)
                    .flat_map(|target| &target.words)
                    .chain(&name.words)
                    .cloned()
                    .collect(),
            })
            .filter(|target| target.has(query))
            .collect();
        targets.sort_by_key(|t| (!t.suggested, Some(t.category) != category));
        if !owner {
            let here = |id| Some(id) == active || self.pii.shown.name(id).is_some();
            let mut elsewhere: Vec<_> = (elsewhere.iter())
                .filter(|target| !here(target.id) && target.has(query))
                .cloned()
                .collect();
            elsewhere.sort_by_key(|t| Some(t.category) != category);
            targets.extend(elsewhere);
        }
        targets
    }
    fn project_targets(&self) -> Arc<[AliasTarget]> {
        self.known_names().targets.clone()
    }
    /// Read once for what is shown.
    pub(super) fn known_names(&self) -> Rc<ProjectNames> {
        let apart = &self.pii.mapping.apart;
        let revision = (self.pii.shown.revision, apart.changes());
        let mut last = self.pii.mapping.project_names.borrow_mut();
        if let Some((of, names)) = &*last
            && *of == revision
        {
            return names.clone();
        }
        let names = Names::of(self.pii.open.known().clone(), &[]);
        let filed = self.pii.open.project().is_some();
        let targets: Arc<[_]> = (names.rows.iter().filter(|_| filed))
            .map(|row| {
                let words: Vec<Arc<str>> = row.words().map(Into::into).collect();
                AliasTarget {
                    id: row.name.number,
                    alias: row.name.alias.clone(),
                    original: words.first().map(ToString::to_string).unwrap_or_default(),
                    category: row.name.category,
                    suggested: false,
                    words,
                }
            })
            .collect();
        let names = Rc::new(ProjectNames {
            names,
            targets,
            only_here: self.pii.open.only_here(&apart.known),
        });
        *last = Some((revision, names.clone()));
        names
    }
    /// Whether another document has one of `these`, of all that name `name` is
    /// one with.
    pub(super) fn stand_elsewhere(&self, name: Number, these: impl Fn(Number) -> bool) -> bool {
        let known = self.known_names();
        let here = self.pii.open.id();
        let row = known.names.row(name);
        let members = row.into_iter().flat_map(|row| &row.members);
        (members.filter(|one| these(one.number)))
            .flat_map(|one| one.documents.keys())
            .any(|document| Some(document.as_str()) != here)
    }
    /// Who `id` is, here or in the Project.
    pub(super) fn who_is(&self, id: u64) -> Option<Who> {
        let here = || Some(self.pii.shown.name(id)?.who.clone());
        number_of(id).map(Who::Known).or_else(here)
    }
    /// What name `id` is called, here or in the Project.
    pub(super) fn words_of_name(&self, id: u64) -> Option<Arc<str>> {
        if let Some(name) = self.pii.shown.name(id) {
            return Some(name.words());
        }
        let targets = self.project_targets();
        let target = targets.iter().find(|target| target.id == id)?;
        Some(target.original.as_str().into())
    }
    /// The alias menu's names. All of a name can only be one of its category;
    /// for a place alone, other categories wait behind one row, unless
    /// searched for.
    pub(super) fn alias_targets(&self, query: &str, owner: bool) -> Vec<AliasTarget> {
        let mut targets = self.all_alias_targets(query, owner);
        let others = !query.is_empty() || self.pii.mapping.pickers.others;
        if !owner && (self.pii.mapping.scope == Scope::All || !others) {
            let category = self.own_category();
            targets.retain(|t| Some(t.category) == category);
        }
        targets.sort_by_key(|target| !target.begins(query));
        targets
    }
    /// The one of `targets` that Return takes: the one an arrow marked, else
    /// the first whose name `query` begins. None: the new alias.
    pub(super) fn marked_target(&self, targets: &[AliasTarget], query: &str) -> Option<usize> {
        match self.pii.mapping.marked {
            Marked::Name(index) => (index < targets.len()).then_some(index),
            Marked::Typed => (targets.first()?.begins(query)).then_some(0),
            Marked::Alias => None,
        }
    }
    /// How many names of other categories the alias menu holds back.
    pub(super) fn other_category_targets(&self) -> usize {
        if self.pii.mapping.pickers.others || self.pii.mapping.scope == Scope::All {
            return 0;
        }
        let category = self.own_category();
        (self.all_alias_targets("", false).iter())
            .filter(|t| Some(t.category) != category)
            .count()
    }
    fn own_category(&self) -> Option<Category> {
        self.selected_name().map(|(_, category)| category)
    }
    pub(super) fn step_alias_choice(&mut self, backwards: bool, cx: &mut Context<Self>) {
        let query = self.alias_query(cx);
        let targets = self.alias_targets(&query, false);
        let count = targets.len();
        self.pii.mapping.pickers.alias = true;
        if count == 0 {
            return cx.notify();
        }
        // The new alias, if one is typed, comes before the names.
        let index = match self.marked_target(&targets, &query) {
            Some(0) if backwards => query.is_empty().then_some(count - 1),
            Some(index) if backwards => Some(index - 1),
            Some(index) if index + 1 < count => Some(index + 1),
            Some(_) => query.is_empty().then_some(0),
            None if backwards => Some(count - 1),
            None => Some(0),
        };
        let Some(index) = index else {
            self.pii.mapping.marked = Marked::Alias;
            return cx.notify();
        };
        let bottom = self.pii.popup_scroll.max_offset().y;
        self.pii
            .popup_scroll
            .set_offset(gpui::point(px(0.), -bottom));
        self.pii.mapping.highlight_target(index);
        cx.notify();
    }
    pub(super) fn alias_query(&self, cx: &App) -> String {
        let draft = self.pii.mapping.alias.read(cx).value().trim();
        if !self.alias_draft_changed(cx) {
            String::new()
        } else {
            draft.to_lowercase()
        }
    }
    pub(super) fn open_alias_choice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Only the field's Enter: a highlight never links from elsewhere.
        if !self
            .pii
            .mapping
            .alias
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
        {
            return;
        }
        let query = self.alias_query(cx);
        let targets = self.alias_targets(&query, false);
        if let Some(target) = self.marked_target(&targets, &query) {
            self.link_to_entity(targets[target].id, cx);
        } else if !self.confirm_alias(cx) {
            // The field keeps the focus, to type another.
            return cx.notify();
        }
        window.focus(&self.pii.focus, cx);
        cx.notify();
    }
    /// What is to decide or replaced of name `id`.
    pub(super) fn identity_occurrences(&self, id: u64) -> Vec<(u64, Range<usize>)> {
        (self.pii.shown.of_name(id))
            .filter(|place| place.kind != Kind::Kept)
            .map(|place| (place.id, place.range.clone()))
            .collect()
    }
    /// The place that the card is on.
    pub(in crate::review) fn active_place(&self) -> Option<&Place> {
        self.pii.shown.at(self.pii.mapping.selected?)
    }
    pub(in crate::review) fn active_name(&self) -> Option<&Name> {
        self.pii.shown.name(self.selected_entity()?)
    }
    pub(in crate::review) fn active_replacement_range(&self) -> Option<Range<usize>> {
        self.active_place().map(|place| place.range.clone())
    }
    pub(super) fn active_original(&self) -> Option<Arc<str>> {
        self.active_place().map(Place::label)
    }
    pub(crate) fn active_annotation(&self) -> Option<u64> {
        self.active_place().map(|place| place.id)
    }
    /// Whether the popup's mention is a kept original (Replace unticked).
    pub(in crate::review) fn active_is_kept(&self) -> bool {
        (self.active_place()).is_some_and(|place| place.kind == Kind::Kept)
    }
    pub(in crate::review) fn active_is_asked(&self) -> bool {
        (self.active_place()).is_some_and(|place| place.kind == Kind::Asked)
    }
    /// What the popup steps through and counts: every place of the name.
    pub(super) fn popup_occurrences(&self, id: u64) -> Vec<(u64, Range<usize>)> {
        (self.pii.shown.of_name(id))
            .map(|place| (place.id, place.range.clone()))
            .collect()
    }
    /// The places that `scope` covers from the card's.
    pub(in crate::review) fn scoped(&self, scope: Scope) -> Vec<&Place> {
        let Some(id) = self.selected_entity() else {
            return Vec::new();
        };
        let active = self.active_place();
        (self.pii.shown.of_name(id))
            .filter(|place| match scope {
                Scope::This => active.is_some_and(|active| active.at == place.at),
                Scope::Words => active.is_some_and(|active| active.words == place.words),
                Scope::All => true,
            })
            .collect()
    }
    pub(super) fn scoped_ranges(&self, scope: Scope) -> Vec<Range<usize>> {
        let places = self.scoped(scope).into_iter();
        places.map(|place| place.range.clone()).collect()
    }
    /// How many places in the shown scope are `kind`.
    pub(in crate::review) fn scoped_count(&self, scope: Scope, kind: Kind) -> usize {
        let places = self.scoped(scope).into_iter();
        places.filter(|place| place.kind == kind).count()
    }
    /// What an action in the shown scope is for.
    pub(in crate::review) fn selected_choice(&self) -> Option<Choice> {
        self.choice_in(self.pii.mapping.scope)
    }
    pub(super) fn choice_in(&self, reach: Scope) -> Option<Choice> {
        let at = self.pii.mapping.selected?;
        Some(Choice { at, reach })
    }
    pub(in crate::review) fn remember_active_replacement(&mut self, cx: &mut Context<Self>) {
        let revision = self.editor.read(cx).revision();
        self.pii.mapping.mark_popup_revision(revision);
        if let (Some(id), Some(range)) = (self.selected_entity(), self.active_replacement_range()) {
            self.pii.mapping.remembered.insert(id, range.start);
        }
        let annotation = self.active_annotation();
        self.editor
            .update(cx, |e, cx| e.set_active_annotation(annotation, cx));
        self.reveal_active_row(cx);
    }
    pub(in crate::review) fn step_identity_occurrence(
        &mut self,
        step: Step,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.selected_entity() else {
            return;
        };
        let mentions = self.popup_occurrences(id);
        if mentions.is_empty() {
            return;
        }
        let active = self.active_replacement_range();
        let index = mentions
            .iter()
            .position(|(_, r)| Some(r) == active.as_ref())
            .unwrap_or(0);
        let index = match step {
            Step::Previous => index.checked_sub(1).unwrap_or(mentions.len() - 1),
            Step::Next => (index + 1) % mentions.len(),
            Step::First => 0,
            Step::Last => mentions.len() - 1,
        };
        if Some(&mentions[index].1) == active.as_ref() {
            return;
        }
        self.navigate_identity_mention(mentions[index].0, mentions[index].1.start, window, cx);
    }
    /// Whether it was done.
    pub(in crate::review) fn link_to_entity(
        &mut self,
        target: u64,
        cx: &mut Context<Self>,
    ) -> bool {
        let done = (self.selected_choice()).is_some_and(|from| self.merge_names(from, target, cx));
        if done {
            self.alias_chosen(cx);
        }
        done
    }
    pub(super) fn separate_with_new_alias(&mut self, cx: &mut Context<Self>) {
        if (self.selected_choice()).is_some_and(|choice| self.split_off(choice, None, cx)) {
            self.alias_chosen(cx);
        }
    }
    /// The alias menu closes, and its field shows the alias chosen in place of
    /// the search that found it.
    fn alias_chosen(&mut self, cx: &mut Context<Self>) {
        self.pii.mapping.close_pickers();
        if let Some((alias, _)) = self.selected_name() {
            self.pii.mapping.give_alias(alias, cx);
        }
    }
    /// The alias that `label` would give in `choice`, or the words that say
    /// why it may not be one; none before the document has a record.
    pub(super) fn renamed(&self, choice: Choice, label: &str) -> Option<Result<String, String>> {
        let vault = self.pii.vault()?;
        let shown = self.pii.shown.revision;
        let mut last = self.pii.mapping.renamed.borrow_mut();
        if let Some(last) = &*last
            && (last.shown, last.choice, last.label.as_str()) == (shown, choice, label)
        {
            return last.says.clone();
        }
        let says = match self.pii.open.renamed(vault, choice, label) {
            Ok(alias) => Some(Ok(alias)),
            Err(Why::Refused(Refused::NoLabel)) => Some(Err(text::NO_LABEL.into())),
            Err(Why::Refused(Refused::KnownWord)) => Some(Err(text::KNOWN_WORD.into())),
            Err(Why::Refused(Refused::NoNumber)) => Some(Err(text::NO_NUMBER.into())),
            Err(Why::Refused(Refused::InText(cause))) => {
                let words = self.active_place().map(Place::label).unwrap_or_default();
                Some(Err(text::change_in_text(&words, cause)))
            }
            Err(_) => None,
        };
        *last = Some(Renamed {
            shown,
            choice,
            label: label.to_owned(),
            says: says.clone(),
        });
        says
    }
    /// The other name whose whole alias is typed in the field.
    fn typed_name(&self, cx: &App) -> Option<u64> {
        let typed = self.alias_query(cx);
        let targets = self.alias_targets(&typed, false);
        let target = targets.iter().find(|target| target.is_alias(&typed))?;
        Some(target.id)
    }
    /// Gives the places in scope the alias typed in the field, if one is: the
    /// whole alias of another name means that name.
    /// Whether nothing is left to confirm.
    pub(in crate::review) fn confirm_alias(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.alias_draft_changed(cx) {
            return true;
        }
        let Some(choice) = self.selected_choice() else {
            return true;
        };
        let value = self.pii.mapping.alias.read(cx).value().trim().to_owned();
        if let Some(name) = self.typed_name(cx) {
            return self.link_to_entity(name, cx);
        }
        let renamed = self.rename_in(choice, &value, cx);
        if renamed {
            self.alias_chosen(cx);
        }
        renamed
    }
    pub(super) fn correct_category(&mut self, category: Category, cx: &mut Context<Self>) {
        self.pii.mapping.close_pickers();
        if let Some(choice) = self.selected_choice() {
            self.set_category_in(choice, category, cx);
        }
    }
    /// The join that the card offers to take back.
    pub(super) fn joined_here(&self) -> Option<Join> {
        let names = self.pii.open.names();
        let mut name = self.active_place()?.joined?;
        let mut into = names.get(name)?.into?;
        while let Some(next) = names.get(into).and_then(|name| name.into) {
            (name, into) = (into, next);
        }
        let known = self.known_names();
        let row = known.names.row(into)?;
        let words = (row.members.iter()).find(|one| one.number == name);
        let words = words.and_then(|one| Some(mdoc_editor::on_one_line(one.words.first()?)));
        // Two of the same words differ by their aliases.
        let own = || Some(format!("{}_{name}", names.get(name)?.label));
        Some(Join {
            name,
            words: (words.filter(|words| *words != row.title)).or_else(own)?,
            into: row.title.clone(),
            // And this one, as it is now.
            documents: known.names.goes_from(name, self.pii.open.id()) + 1,
        })
    }
    /// Outline what the popup's scope (or a hovered chip) covers, or the
    /// selected panel group's mentions. Display only.
    pub(crate) fn sync_scope_outlines(&mut self, cx: &mut Context<Self>) {
        // Proposals ring in their category's colour, as the popup's alias
        // shows it; applied ones in the applied blue.
        let proposed = self
            .selected_name()
            .map_or(self.theme.get().proposed(), |(_, category)| {
                self.theme.get().category(category)
            });
        let applied = self.theme.get().applied();
        let visible = self.pii.reviewing && (self.pii.mapping.open || self.pii.popup.is_some());
        let ranges = match self.selected_entity().filter(|_| visible) {
            Some(_) if self.pii.popup.is_some() || self.pii.mapping.panel_selected => {
                let scope = self
                    .pii
                    .mapping
                    .scope_hover
                    .unwrap_or(self.pii.mapping.scope);
                self.scoped_ranges(scope)
            }
            Some(id) => self
                .identity_occurrences(id)
                .into_iter()
                .map(|(_, r)| r)
                .collect(),
            None => Vec::new(),
        };
        let applied_ranges: HashSet<_> = (self.pii.shown.all(Kind::Replaced))
            .map(|place| (place.range.start, place.range.end))
            .collect();
        let outlines = ranges
            .into_iter()
            .map(|r| {
                let color = if applied_ranges.contains(&(r.start, r.end)) {
                    applied
                } else {
                    proposed
                };
                (r, color)
            })
            .collect();
        self.editor.update(cx, |editor, cx| {
            editor.set_outlines(editor.revision(), outlines, cx)
        });
    }
    /// Whether the open card's alias field has something typed in it.
    pub(in crate::review) fn alias_draft_changed(&self, cx: &App) -> bool {
        matches!(self.pii.popup, Some(Popup::Selection))
            && (self.selected_name())
                .is_some_and(|(alias, _)| alias != self.pii.mapping.alias.read(cx).value().trim())
    }
    /// Replace in the shown scope, what was kept there too, as one undo step;
    /// the popup stays on its mention. An alias typed in its field counts.
    /// Whether it was done.
    pub(in crate::review) fn apply_scope(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(choice) = self.selected_choice() else {
            return false;
        };
        let start = self.editor.read(cx).history_id();
        let words = |this: &Self, reach| -> Vec<Arc<str>> {
            let places = this.scoped(reach).into_iter();
            let places = places.filter(|place| place.kind != Kind::Replaced);
            places.map(Place::label).collect()
        };
        let replaced = words(self, choice.reach);
        // All of the name typed would be more than the card showed: what else
        // that one is asked about stays to decide.
        let reach = match (self.typed_name(cx), choice.reach) {
            (Some(_), Scope::All) => Scope::Words,
            (_, reach) => reach,
        };
        if replaced.is_empty() || !self.confirm_alias(cx) {
            return false;
        }
        // New names are replaced along with the alias they get.
        if !words(self, reach).is_empty() {
            let choice = self.choice_in(reach).unwrap_or(choice);
            if (self.act(cx, |open, vault| open.replace(vault, choice))).is_none() {
                return false;
            }
        }
        self.pii.error = self.left_in_text(|place| place.at == choice.at);
        self.record_decision(start, Decision::Apply(Mentions::of(replaced)), cx);
        let now = self.editor.read(cx).history_id();
        self.pii.mapping.record_apply(start, now);
        cx.notify();
        true
    }
    /// Why Replace leaves one of `these` as it is.
    pub(in crate::review) fn left_in_text(&self, these: impl Fn(&Place) -> bool) -> Option<String> {
        let mut asked = self.pii.shown.all(Kind::Asked).filter(|place| these(place));
        asked.find_map(|place| Some(text::change_in_text(&place.label(), place.blocked?)))
    }
    /// Popup Enter: apply the proposals in the shown scope, then
    /// open the next proposal (this entity's next one under This one, else the
    /// next entity's first in panel order), or close when none is left. A
    /// fresh manual addition stays put so its Cancel is still offered.
    pub(in crate::review) fn apply_and_advance(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entity) = self.selected_entity().filter(|_| self.active_is_asked()) else {
            return;
        };
        let scope = self.pii.mapping.scope;
        let manual = self.pii.enter_applies;
        // Afterwards its names may have other ids.
        let order: Vec<_> = (self.panel_entity_order(cx).into_iter())
            .filter_map(|id| Some((id, self.pii.shown.of_name(id).next()?.at)))
            .collect();
        if !self.apply_scope(cx) || self.pii.popup.is_none() {
            return;
        }
        if manual {
            // Confirming an alias draft reopens the popup without the flag.
            self.pii.enter_applies = true;
            return;
        }
        let proposals = |this: &Self, id: u64| -> Vec<(u64, Range<usize>)> {
            let places = this.pii.shown.of_name(id);
            (places.filter(|place| place.kind == Kind::Asked))
                .map(|place| (place.id, place.range.clone()))
                .collect()
        };
        if scope == Scope::This {
            let here = self.active_replacement_range().map_or(0, |r| r.start);
            let now = self.selected_entity().unwrap_or(entity);
            let mentions = proposals(self, now);
            if let Some((a, r)) = mentions
                .iter()
                .find(|(_, r)| r.start >= here)
                .or(mentions.first())
            {
                self.navigate_identity_mention(*a, r.start, window, cx);
                // A scoped alias split this mention off; back on its entity
                // the segment stays This one.
                self.pii.mapping.set_scope(Scope::This);
                return;
            }
        }
        let after = order
            .iter()
            .position(|(id, _)| *id == entity)
            .map_or(0, |i| i + 1);
        let next = order[after..]
            .iter()
            .chain(&order[..after])
            .filter(|(id, _)| *id != entity)
            .find_map(|(_, at)| {
                let name = self.pii.shown.at(*at)?.name;
                proposals(self, name).into_iter().next()
            });
        match next {
            Some((a, r)) => self.navigate_identity_mention(a, r.start, window, cx),
            None => self.close_pii_popup(&PiiClosePopup, window, cx),
        }
    }
    /// Undo a mistaken manual addition (and an Apply right after it) while
    /// those are the latest history steps.
    pub(in crate::review) fn cancel_addition(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let history = self.editor.read(cx).history_id();
        let Some((_, steps)) = self.pii.mapping.added_at(history) else {
            return;
        };
        self.pii.mapping.clear_added();
        self.close_pii_popup(&PiiClosePopup, window, cx);
        window.focus(&self.editor.read(cx).focus_handle(cx), cx);
        for _ in 0..steps {
            window.dispatch_action(Box::new(mdoc_editor::Undo), cx);
        }
        cx.notify();
    }
    /// Review again: what is replaced or kept in `choice` is asked about once
    /// more.
    pub(in crate::review) fn ask_again(&mut self, choice: Choice, cx: &mut Context<Self>) -> bool {
        let of = |this: &Self, kind| this.labels(choice, |place| place.kind == kind);
        let (replaced, kept) = (of(self, Kind::Replaced), of(self, Kind::Kept));
        let Some(did) = self.act(cx, |open, vault| open.ask_again(vault, choice)) else {
            return false;
        };
        let decision = match replaced.is_empty() {
            true => Decision::Repropose(Mentions::of(kept)),
            false => Decision::UndoReplacement(Mentions::of(replaced)),
        };
        self.record_decision(did.before, decision, cx);
        self.pii.reviewing = true;
        true
    }
    /// The words at the places of `choice` that are `these`.
    fn labels(&self, choice: Choice, these: impl Fn(&Place) -> bool) -> Vec<Arc<str>> {
        let Some(first) = self.pii.shown.at(choice.at) else {
            return Vec::new();
        };
        (self.pii.shown.of_name(first.name))
            .filter(|place| match choice.reach {
                Scope::This => place.at == first.at,
                Scope::Words => place.words == first.words,
                Scope::All => true,
            })
            .filter(|place| these(place))
            .map(Place::label)
            .collect()
    }
    /// How far Keep and Not a name reach in `choice`.
    pub(super) fn leaves(&self, choice: Choice) -> Leaves {
        let key = (self.pii.shown.revision, choice);
        if let Some((read, leaves)) = self.pii.mapping.leaves.get()
            && read == key
        {
            return leaves;
        }
        let places = self.pii.open.left_with(choice).len();
        let leaves = Leaves {
            places,
            // None of somebody forgotten.
            fewer: places > 0 && places < self.labels(choice, |_| true).len(),
        };
        self.pii.mapping.leaves.set(Some((key, leaves)));
        leaves
    }
    /// Keep every original in scope: pending mentions stop being proposed and
    /// applied ones return to their originals, as one undo step.
    pub(in crate::review) fn keep_originals(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(choice) = self.selected_choice()
            && self.keep(choice, cx)
            && self.pii.popup.is_none()
        {
            window.focus(&self.editor.read(cx).focus_handle(cx), cx);
        }
    }
    /// Keep the places of `choice` as written. Whether any was.
    pub(in crate::review) fn keep(&mut self, choice: Choice, cx: &mut Context<Self>) -> bool {
        // A Project has no Keep (#1429): its key, its untick and its button
        // keep nothing there.
        if self.project.link().is_some() {
            return false;
        }
        let taken = self.pii.open.left_with(choice);
        let taken = |place: &Place| taken.contains(&(place.at.start..place.at.end));
        let kept = self.labels(choice, |place| place.kind != Kind::Kept && taken(place));
        if kept.is_empty() {
            return false;
        }
        let Some(did) = self.act(cx, |open, vault| open.leave(vault, choice, false)) else {
            return false;
        };
        let count = kept.len();
        self.record_decision(did.before, Decision::Keep(Mentions::of(kept)), cx);
        let history = self.editor.read(cx).history_id();
        self.pii.mapping.record_kept(count, history);
        self.flash_notice(cx);
        true
    }
    /// Not a name for the popup's mention in its scope: they all come off with
    /// no trace, replaced ones back to their words, as one undo step. The mark
    /// is gone, so the popup closes.
    pub(in crate::review) fn not_a_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(choice) = self.selected_choice()
            && self.leave_out(choice, cx)
        {
            self.close_pii_popup(&PiiClosePopup, window, cx);
            window.focus(&self.editor.read(cx).focus_handle(cx), cx);
        }
    }
    /// Not a name for every mention of name `id`: the list's row menu.
    pub(crate) fn not_a_name_identity(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(choice) = self.shown_words_of(id)
            && self.leave_out(choice, cx)
            && self.pii.popup.is_some()
        {
            self.pii.close_popup();
        }
    }
    /// Not a name for the places of `choice`. Whether anything came off.
    fn leave_out(&mut self, choice: Choice, cx: &mut Context<Self>) -> bool {
        let taken = self.pii.open.left_with(choice);
        let words = self.labels(choice, |place| {
            taken.contains(&(place.at.start..place.at.end))
        });
        let Some(did) = self.act(cx, |open, vault| open.leave(vault, choice, true)) else {
            return false;
        };
        self.record_decision(did.before, Decision::NotAName(Mentions::of(words)), cx);
        (self.editor).update(cx, |e, cx| e.set_active_annotation(None, cx));
        true
    }
    /// The popup's Replace checkbox and Space: untick keeps the originals in
    /// scope; ticking a kept mention proposes the kept ones in scope again.
    /// Either way one undo step, and the popup stays.
    pub(in crate::review) fn toggle_replace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.active_is_kept() {
            self.keep_originals(window, cx);
        } else if let Some(choice) = self.selected_choice() {
            self.ask_again(choice, cx);
        }
    }
    /// Renders work the card as clicks would: "alias" opens its alias
    /// menu, "category" the other one, "all" means all of its places, "same-as-samuel" takes Samuel there, "close" closes its menus,
    /// "ask-keep" asks to confirm a Keep,
    /// "keep" keeps its name, "undo" takes the last step back.
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(crate) fn render_card_step(
        &mut self,
        step: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match step {
            "alias" => {
                self.focus_card(window, cx);
                self.pii.mapping.show_alias_choices();
            }
            "close" => {
                self.pii.mapping.close_pickers();
            }
            "all" => self.pii.mapping.set_scope(Scope::All),
            "category" => {
                self.pii.mapping.close_pickers();
                self.pii.mapping.toggle_category_picker();
            }
            "same-as-samuel" => {
                let samuel = self.alias_targets("samuel", false);
                if let Some(samuel) = samuel.first() {
                    self.link_to_entity(samuel.id, cx);
                }
            }
            "keep" => self.toggle_replace(window, cx),
            "next" => self.step_identity_occurrence(Step::Next, window, cx),
            "ask-keep" => self.keep_asking(self.pii.mapping.scope, window, cx),
            _ => self.undo_last_step(window, cx),
        }
        cx.notify();
    }
    /// The Keep confirmation's Cancel, or Esc: back to the footer, focus on
    /// the Keep that asked.
    pub(in crate::review) fn cancel_keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pii.mapping.confirm_keep = None;
        let keep = self.pii.popup_control_focus("direct-keep", cx);
        window.focus(&keep, cx);
        cx.notify();
    }
    /// Every Keep from the card, by button or key, in `scope`: at once for
    /// one place; for several, the card first says the original shows in
    /// all of them, with Cancel focused (#1432).
    pub(in crate::review) fn keep_asking(
        &mut self,
        scope: Scope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A Project has no Keep (#1429): nothing to ask about.
        if self.active_is_kept() || self.project.link().is_some() {
            return;
        }
        self.read_questions(cx);
        let Some(annotation) = self.active_annotation() else {
            return;
        };
        let asked = self.pii.mapping.confirm_keep;
        let shown = self.pii.mapping.scope;
        let Some(choice) = self.choice_in(scope) else {
            return;
        };
        let ask = KeepAsk {
            annotation,
            scope,
            leaves: self.leaves(choice),
        };
        if ask.leaves.places > 1 && asked != Some(ask) {
            self.pii.mapping.confirm_keep = Some(ask);
            let cancel = self.pii.popup_control_focus("direct-keep-cancel", cx);
            window.focus(&cancel, cx);
            cx.notify();
            return;
        }
        self.pii.mapping.confirm_keep = None;
        self.pii.mapping.set_scope(scope);
        self.toggle_replace(window, cx);
        self.pii.mapping.set_scope(shown);
        self.focus_card(window, cx);
    }
    /// How many places Replace changes in the shown scope: what is asked
    /// about or kept.
    pub(in crate::review) fn replace_count(&self) -> usize {
        let places = self.scoped(self.pii.mapping.scope).into_iter();
        (places.filter(|place| place.kind != Kind::Replaced)).count()
    }
    /// The confirmation's Keep: the Keep it asked about, in its scope.
    pub(in crate::review) fn confirm_keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ask) = self.pii.mapping.confirm_keep {
            self.keep_asking(ask.scope, window, cx);
        }
    }
    /// Replace all. Whether it was done.
    pub(in crate::review) fn apply_replacements(&mut self, cx: &mut Context<Self>) -> bool {
        let start = self.editor.read(cx).history_id();
        if self.pii.scanning() || !self.can_copy_markdown() || !self.confirm_alias(cx) {
            return false;
        }
        let words: Vec<_> = self.pii.shown.all(Kind::Asked).map(Place::label).collect();
        let Some(did) = self.act(cx, |open, vault| open.replace_all(vault, None)) else {
            return false;
        };
        self.pii.reviewing = true;
        self.pii.error = self.left_in_text(|_| true);
        if did.answer > 0 {
            let mentions = match words.len() {
                1 => Mentions::of(words),
                _ => Mentions::Many(did.answer),
            };
            self.record_decision(start, Decision::Apply(mentions), cx);
            let after = self.editor.read(cx).history_id();
            self.pii.mapping.record_applied(did.answer, after);
            self.flash_notice(cx);
        }
        cx.notify();
        true
    }
    /// The card takes the focus back from a button its own action replaced:
    /// left on that button, no key would reach the card.
    pub(super) fn focus_card(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pii.popup.is_some() {
            window.focus(&self.pii.focus, cx);
        }
    }
    /// The open menu of a selection, a list row or the card closes.
    pub(crate) fn close_review_menus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_selection_menu(window, cx);
        self.close_panel_menu(window, cx);
        if self.pii.mapping.close_pickers() {
            self.focus_card(window, cx);
            cx.notify();
        }
    }
    pub(super) fn escape_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A panel menu opened over the popup is the top layer (#92).
        if self.close_panel_menu(window, cx) {
            return;
        }
        // The top layer first: an open menu, a changed alias, the alias
        // menu its field shows, the Keep question, then the card.
        let alias_field = self.pii.mapping.alias.read(cx).focus_handle(cx);
        if self.pii.mapping.close_pickers() {
            window.focus(&self.pii.focus, cx);
        } else if let Some((alias, _)) = (self.selected_name())
            .filter(|(alias, _)| *alias != self.pii.mapping.alias.read(cx).value())
        {
            self.pii.mapping.give_alias(alias, cx);
            self.pii.mapping.set_field_error(None);
            window.focus(&self.pii.focus, cx);
        } else if alias_field.is_focused(window)
            || self
                .pii
                .mapping
                .alias_menu_focus
                .contains_focused(window, cx)
        {
            window.focus(&self.pii.focus, cx);
        } else if self.pii.mapping.confirm_keep.is_some() {
            self.cancel_keep(window, cx);
        } else {
            // The caret goes back after the name the card showed, which
            // stepping may have moved from the one clicked (#1432).
            let name = self.active_replacement_range();
            self.close_pii_popup(&PiiClosePopup, window, cx);
            if let Some(name) = name {
                self.editor
                    .update(cx, |editor, cx| editor.set_cursor(name.end, cx));
            }
        }
        cx.notify();
    }

    /// `typed` while the card itself has the keys goes into the text, after
    /// the name, and so does what follows. False for what isn't text there.
    fn type_past_card(&mut self, typed: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.pii.focus.is_focused(window) {
            return self.editor.read(cx).focus_handle(cx).is_focused(window);
        }
        !typed.trim().is_empty() && self.leave_card_for_text(window, cx)
    }

    /// The card goes, and the text has the keys, after the name. False where
    /// it can't be written.
    pub(super) fn leave_card_for_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(name) = self.active_replacement_range() else {
            return false;
        };
        if self.editor.read(cx).is_read_only() {
            return false;
        }
        self.close_pii_popup(&PiiClosePopup, window, cx);
        window.focus(&self.editor.read(cx).focus_handle(cx), cx);
        (self.editor).update(cx, |editor, cx| editor.set_cursor(name.end, cx));
        true
    }

    /// Enter in the popup: the alias field opens its choices; after a manual
    /// addition, Apply.
    pub(super) fn confirm_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Held since it answered a question.
        if self.still_answering(cx) {
            return cx.stop_propagation();
        }
        if self
            .pii
            .mapping
            .alias
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
        {
            self.open_alias_choice(window, cx);
        } else if self.pii.enter_applies && self.active_is_asked() {
            // After a manual addition, Apply is the default action.
            self.apply_scope(cx);
        }
        cx.stop_propagation();
    }
}

/// The card's keyboard input is the text's, so that typing with a card open
/// corrects its name, also with an accent or an input method.
impl gpui::EntityInputHandler for DocumentView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        (self.editor).update(cx, |e, cx| e.text_for_range(range, adjusted, window, cx))
    }

    fn selected_text_range(
        &mut self,
        ignore_disabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::UTF16Selection> {
        (self.editor).update(cx, |e, cx| {
            e.selected_text_range(ignore_disabled, window, cx)
        })
    }

    fn marked_text_range(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        (self.editor).update(cx, |e, cx| e.marked_text_range(window, cx))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |e, cx| e.unmark_text(window, cx));
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.type_past_card(text, window, cx) {
            (self.editor).update(cx, |e, cx| e.replace_text_in_range(range, text, window, cx));
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.type_past_card(text, window, cx) {
            self.editor.update(cx, |e, cx| {
                e.replace_and_mark_text_in_range(range, text, selected, window, cx)
            });
        }
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        card: gpui::Bounds<gpui::Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<gpui::Bounds<gpui::Pixels>> {
        Some(card)
    }

    fn character_index_for_point(
        &mut self,
        _: gpui::Point<gpui::Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}
