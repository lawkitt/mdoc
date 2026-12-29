//! What the identity review does on a tab: opening the Inspector,
//! selecting mentions, and every mapping change, applied as one undo step.
use super::{Popup, Scope};
use crate::document::DocumentView;
use crate::review::card_place;
use crate::review::{decision_log::Decision, shown::number_of, text};
use crate::workspace::{ProjectEvent, TabEvent, TakeBack};
use gpui::{App, Context, Focusable, Pixels, Size, Window, px};
use mdoc_pii::{
    Category,
    rules::{Number, PlaceId},
};
use mdoc_session::open::Spot;
use mdoc_session::open::{Choice, Who, Whom, Why};
use std::sync::Arc;

impl DocumentView {
    /// Whether the Replacements panel has anything to show: a review is
    /// under way or names were found or applied (the toolbar's panel button).
    pub(crate) fn can_show_replacements(&self) -> bool {
        !self.lifecycle.source_only()
            && (self.pii.reviewing() || self.replacements_open() || !self.pii.shown().is_empty())
    }
    /// View › Go to Review: the list, opened if needed, takes the keys
    /// on the row it was on, else its first; wherever they were.
    pub(crate) fn go_to_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_show_replacements() {
            return;
        }
        self.close_menus(window, cx);
        self.inspector = crate::document::Inspector::Review;
        self.show_replacements_panel(window, cx);
        self.pii.dismiss_popup();
        self.pii.mapping.landing.get_or_insert(0);
        window.focus(&self.pii.mapping.focus, cx);
        cx.notify();
    }
    pub(crate) fn toggle_replacements_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.panel_drawn() {
            self.close_replacements(window, cx);
        } else {
            self.show_replacements_panel(window, cx);
        }
    }
    pub(in crate::review) fn show_replacements_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let opening = !self.replacements_open();
        self.open_inspector(window, cx);
        if opening {
            self.pii.reviewing = true;
            self.sync_annotations(cx);
            // The search is drawn in Review alone. In Replies or Notes the
            // panel takes focus, so Tab goes on from something shown.
            let focus = match self.inspector {
                crate::document::Inspector::Review => {
                    self.pii.mapping.search.read(cx).focus_handle(cx)
                }
                _ => self.pii.mapping.focus.clone(),
            };
            window.focus(&focus, cx);
        }
    }
    /// An explicit request, including Notes, which needs no review. Passive
    /// scans and tab switches leave the window's Focus mode alone.
    pub(crate) fn open_inspector(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_original(window, cx);
        self.set_panel_aside(false);
        if !self.pii.mapping.open {
            self.pii.mapping.open_panel(window.focused(cx));
        }
        cx.emit(crate::workspace::TabEvent::ShowInspector);
        cx.notify();
    }
    /// Stop the running scan. With nothing found or applied yet, also leave
    /// review, so Pseudonymize starts afresh next time.
    pub(in crate::review) fn stop_pii_scan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pii.cancel();
        if self.pii.shown.is_empty() {
            self.pii.reviewing = false;
            self.close_replacements(window, cx);
        }
        cx.notify();
    }
    pub(crate) fn close_replacements(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pii.setup = false;
        self.set_panel_aside(false);
        let previous = self.pii.mapping.close_panel();
        self.pii.dismiss_popup();
        self.editor
            .update(cx, |e, cx| e.set_active_annotation(None, cx));
        if let Some(focus) = previous {
            if !self.pii.mapping.focus.contains_focused(window, cx) {
                window.focus(&self.editor.read(cx).focus_handle(cx), cx);
            } else {
                window.focus(&focus, cx);
            }
        } else {
            window.focus(&self.editor.read(cx).focus_handle(cx), cx);
        }
        cx.notify();
    }
    pub(in crate::review) fn selected_entity(&self) -> Option<u64> {
        self.active_place().map(|place| place.name)
    }
    pub(super) fn reveal_replacement_offset(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.editor.update(cx, |e, cx| e.set_cursor(offset, cx));
        if self.comparing_texts() {
            self.reveal_in_compare(offset, cx);
            return;
        }
        if let Some(top) = self.editor.read(cx).offset_screen_top(offset) {
            let delta = top - self.scroll.bounds().top() - px(24.);
            let mut scroll = self.scroll.offset();
            scroll.y = (scroll.y - delta).clamp(-self.scroll.max_offset().y, px(0.));
            self.scroll.set_offset(scroll);
        }
    }
    pub(in crate::review) fn select_occurrence(&mut self, selected: Spot, cx: &mut Context<Self>) {
        let active =
            |this: &Self| (this.active_place()).map(|place| (place.name, place.at, place.alone));
        let previous = active(self);
        self.pii.mapping.select(selected);
        // A newly selected entity's group opens and the scope returns to the
        // whole entity; within an entity the chosen scope stays. A place that
        // the user put under its name starts with itself alone, and what is
        // chosen for it holds for no other.
        if let Some((id, at, alone)) = active(self) {
            let other = previous.is_none_or(|(name, ..)| name != id);
            if other {
                self.pii.mapping.expanded.insert(id);
            }
            if other || previous.is_some_and(|(_, was, before)| was != at && (alone || before)) {
                self.pii.mapping.set_scope(self.first_scope());
            }
        }
        if let Some((alias, _)) = self.selected_name() {
            self.pii.mapping.give_alias(alias, cx);
        }
        cx.notify();
    }
    /// The scope that the card of the selected place starts with.
    pub(in crate::review) fn first_scope(&self) -> Scope {
        match self.active_place() {
            // All of its places here are put there by hand: none is another's.
            Some(place) if place.alone && !self.all_by_hand(place.name) => Scope::This,
            _ => Scope::All,
        }
    }
    fn all_by_hand(&self, name: u64) -> bool {
        let several = (self.pii.shown.name(name)).is_some_and(|name| name.places() > 1);
        several && self.pii.shown.of_name(name).all(|place| place.alone)
    }
    /// The selected name's alias and category.
    pub(in crate::review) fn selected_name(&self) -> Option<(String, Category)> {
        let name = self.pii.shown.name(self.selected_entity()?)?;
        Some((name.alias.clone(), name.category))
    }
    pub(in crate::review) fn sync_replacement_annotation(
        &mut self,
        annotation: u64,
        cx: &mut Context<Self>,
    ) {
        // The name card decides; the Inspector stays as the user left it,
        // its row following along when it is open.
        if let Some(at) = self.pii.shown.place(annotation).map(|place| place.at) {
            self.select_occurrence(at, cx);
        }
    }
    /// The first place of name `id`, for an action on all of it.
    pub(in crate::review) fn all_of(&self, id: u64) -> Option<Choice> {
        let at = self.pii.shown.of_name(id).next()?.at;
        Some(Choice {
            at,
            reach: Scope::All,
        })
    }
    /// Name `from` of the list is `into`, which may stand only in other documents
    /// of the Project: the two are one from now on, or only these places are
    /// `into`'s.
    pub(super) fn merge_names(&mut self, from: Choice, into: u64, cx: &mut Context<Self>) -> bool {
        let to = match (self.all_of(into), number_of(into)) {
            (Some(to), _) => Whom::At(to.at),
            (None, Some(number)) => Whom::Name(number),
            (None, None) => return false,
        };
        let words = |this: &Self, at| {
            let place = this.pii.shown.at(at)?;
            Some(match from.reach {
                Scope::All => this.pii.shown.name(place.name)?.words(),
                _ => place.label(),
            })
        };
        let named = words(self, from.at).zip(self.words_of_name(into));
        let whole = (self.pii.shown.at(from.at)).filter(|_| from.reach == Scope::All);
        let here = whole.is_some_and(|place| self.only_these_places(place.name, into));
        let choices = match here {
            true => self.each_place(from),
            false => vec![from],
        };
        let whole = whole.filter(|_| !here);
        let whole = whole.and_then(|place| number_of(place.name));
        let alias = whole.and_then(|name| self.pii.open.names().alias(name));
        let did = self.act(cx, |open, vault| open.same_as(vault, &choices, to));
        let Some(did) = did else {
            return false;
        };
        if let Some((from, into)) = named {
            if here {
                let places = choices.len();
                let line = text::is_in_places(&from, &into, places);
                let back = TakeBack::Step(self.editor.read(cx).history_id());
                cx.emit(TabEvent::Project(ProjectEvent::Said { line, back }));
                let given = Decision::Give { from, into, places };
                self.record_decision(did.before, given, cx);
                return true;
            }
            let combined = |name| Some((name, self.pii.open.names().get(name)?.into?));
            if let Some((name, root)) = whole.and_then(combined) {
                let now = self.pii.open.names().alias(root);
                let aliases = [&alias, &now].map(|alias| alias.as_deref().unwrap_or_default());
                self.say_joined([&from, &into], aliases, name, root, cx);
            }
            self.record_decision(did.before, Decision::Merge { from, into }, cx);
        }
        true
    }
    /// The places that `all` of a name means, each by itself. One that can't
    /// have an alias doesn't stop the others.
    fn each_place(&self, all: Choice) -> Vec<Choice> {
        let name = self.pii.shown.at(all.at).map(|place| place.name);
        let places = name
            .into_iter()
            .flat_map(|name| self.pii.shown.of_name(name));
        let (free, blocked): (Vec<_>, Vec<_>) = places.partition(|place| place.blocked.is_none());
        let these = if free.is_empty() { blocked } else { free };
        let reach = Scope::This;
        (these.iter())
            .map(|place| Choice {
                at: place.at,
                reach,
            })
            .collect()
    }
    /// Name `name` is `root` now, which the workspace says, with Separate.
    fn say_joined(
        &self,
        words: [&str; 2],
        aliases: [&str; 2],
        name: Number,
        root: Number,
        cx: &mut Context<Self>,
    ) {
        cx.emit(TabEvent::Project(ProjectEvent::Said {
            line: text::now_is(words, aliases),
            back: TakeBack::Join { name, root },
        }));
    }
    /// All of name `name` was joined to `root`; `words`: of both.
    pub(super) fn joined(
        &mut self,
        words: [&Arc<str>; 2],
        name: Number,
        root: Number,
        before: u64,
        cx: &mut Context<Self>,
    ) {
        let names = self.pii.open.names();
        let own = names.get(name).map(|own| format!("{}_{name}", own.label));
        let aliases = [own, names.alias(root)].map(Option::unwrap_or_default);
        let aliases = [&aliases[0], &aliases[1]].map(String::as_str);
        self.say_joined(words.map(|words| &**words), aliases, name, root, cx);
        let [from, into] = words.map(Clone::clone);
        self.record_decision(before, Decision::Merge { from, into }, cx);
    }
    /// The places of `choice` get an alias of their own, as `label` where one
    /// is typed.
    pub(super) fn split_off(
        &mut self,
        choice: Choice,
        label: Option<&str>,
        cx: &mut Context<Self>,
    ) -> bool {
        let place = self.pii.shown.at(choice.at);
        let original = place.map(|place| place.label());
        let left = place.and_then(|place| Some(self.pii.shown.name(place.name)?.who.clone()));
        let did = self.act(cx, |open, vault| open.new_alias(vault, choice, label));
        let (Some(did), Some(original)) = (did, original) else {
            return false;
        };
        if let Some(left @ (Who::Known(_) | Who::New(_))) = left {
            self.keep_apart(&Who::Known(did.answer), &[left], cx);
        }
        let decision = Decision::Split {
            original,
            category: None,
        };
        self.record_decision(did.before, decision, cx);
        true
    }
    /// Rename in `choice`. A refusal shows at the field it was typed in.
    pub(super) fn rename_in(
        &mut self,
        choice: Choice,
        label: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let original = self.original_of(choice);
        let did = self.act(cx, |open, vault| open.rename(vault, choice, label));
        let Some(did) = did else {
            let error = self.pii.error.take();
            self.pii.mapping.set_field_error(error);
            return false;
        };
        let alias = self.pii.open.names().alias(did.answer);
        if let (Some(original), Some(alias)) = (original, alias) {
            self.record_decision(did.before, Decision::Rename { original, alias }, cx);
        }
        true
    }
    pub(super) fn set_category_in(
        &mut self,
        choice: Choice,
        category: Category,
        cx: &mut Context<Self>,
    ) {
        let original = self.original_of(choice);
        let did = self.act(cx, |open, vault| open.set_category(vault, choice, category));
        if let (Some(did), Some(original)) = (did, original) {
            self.record_decision(did.before, Decision::Category { original, category }, cx);
        }
    }
    /// The words that What you did says for `choice`.
    fn original_of(&self, choice: Choice) -> Option<Arc<str>> {
        let place = self.pii.shown.at(choice.at)?;
        match choice.reach {
            Scope::All => Some(self.pii.shown.name(place.name)?.words()),
            _ => Some(place.label()),
        }
    }
    /// Name `id` belongs to `owner`, a person or an organization.
    pub(super) fn set_owner(&mut self, id: Number, owner: Option<Number>, cx: &mut Context<Self>) {
        self.act(cx, |open, vault| open.set_belongs(vault, id, owner));
    }
    /// Whether name `name` is still combined into `root` itself.
    pub(crate) fn is_combined(&self, name: Number, root: Number) -> bool {
        crate::names::is_into(self.pii.open.names(), name, root)
    }
    /// Whether name `name`, which was combined into another, still stands
    /// somewhere, or one that was combined into it before. After an Undo mdoc
    /// asks about a name anew, and its join means nothing any more.
    pub(crate) fn still_stands(&self, name: Number) -> bool {
        let names = self.pii.open.names();
        let is_of = |number: Number| {
            let mut on = Some(number);
            while let Some(number) = on.filter(|number| *number != name) {
                on = names.get(number).and_then(|name| name.into);
            }
            on.is_some()
        };
        let mut here = self
            .pii
            .shown
            .places
            .iter()
            .filter_map(|place| place.joined);
        here.any(is_of) || self.stand_elsewhere(name, is_of)
    }
    /// The name that the user combined into another is itself again.
    pub(crate) fn separate_name(&mut self, name: Number, cx: &mut Context<Self>) {
        self.act(cx, |open, vault| match vault {
            Some(vault) => open.separate(vault, name),
            None => Err(Why::NotStored.into()),
        });
    }
    /// Whether nothing was done in the document since its history was `at`.
    pub(crate) fn last_step_is(&self, at: u64, cx: &App) -> bool {
        self.editor.read(cx).history_id() == at
    }
    /// The last step is taken back, where nothing was done since `at`.
    pub(crate) fn take_step_back(&mut self, at: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.last_step_is(at, cx) {
            self.undo_last_step(window, cx);
        }
    }
    pub(in crate::review) fn navigate_identity_mention(
        &mut self,
        annotation: u64,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_original(window, cx);
        self.editor.update(cx, |e, cx| e.set_cursor(offset, cx));
        self.activate_annotation(annotation, window, cx);
    }

    /// Shows place `place` with its card. Whether the text still has it.
    pub(crate) fn show_place(
        &mut self,
        place: PlaceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let found = (self.pii.shown.places.iter())
            .find(|one| one.placed == Some(place) && one.words.is_some())
            .map(|one| (one.id, one.range.start));
        if let Some((annotation, offset)) = found {
            self.navigate_identity_mention(annotation, offset, window, cx);
        }
        found.is_some()
    }

    /// Show the active `annotation` at `offset` with its popup, as
    /// [`Self::navigate_identity_mention`] does once it is active: a mark
    /// just made is shown without activating it again, so its popup keeps
    /// what the mark set (Enter applies).
    pub(in crate::review) fn reveal_identity_mention(
        &mut self,
        annotation: u64,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.remember_active_replacement(cx);
        window.focus(&self.pii.focus, cx);
        let revision = self.editor.read(cx).revision();
        (self.editor).update(cx, |editor, cx| {
            editor.reveal_in_table(annotation, offset, window, cx)
        });
        self.reveal_until_settled((annotation, offset, revision), None, 8, window, cx);
    }

    /// Again on the next frames, until one lays the card and the view out as
    /// the one before: an edit's new text, the card's own rows and a panel
    /// that opens with it each take a frame. Then the scrolling is the
    /// reader's.
    fn reveal_until_settled(
        &self,
        mention: (u64, usize, u64),
        last: Option<[Size<Pixels>; 2]>,
        tries: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (annotation, offset, revision) = mention;
        cx.on_next_frame(window, move |this, window, cx| {
            if this.editor.read(cx).revision() != revision
                || this.active_annotation() != Some(annotation)
                || this.pii.popup.is_none()
            {
                return;
            }
            if this.comparing_texts() {
                this.reveal_in_compare(offset, cx);
            } else {
                (this.editor).update(cx, |editor, cx| {
                    editor.reveal_in_table(annotation, offset, window, cx)
                });
                // Not before the first draw: the card's size is then still
                // the one before it.
                if last.is_some() {
                    this.reveal_popup_mention(annotation, offset, revision, window, cx);
                }
            }
            cx.notify();
            let now = [this.pii.card_size(), this.scroll.bounds().size];
            if last != Some(now) && tries > 0 {
                this.reveal_until_settled(mention, Some(now), tries - 1, window, cx);
            }
        });
    }

    /// Fit the mention and its bar on whichever side needs the least scroll.
    fn reveal_popup_mention(
        &self,
        annotation: u64,
        offset: usize,
        revision: u64,
        window: &mut Window,
        cx: &App,
    ) {
        let editor = self.editor.read(cx);
        if editor.revision() != revision
            || self.active_annotation() != Some(annotation)
            || !matches!(self.pii.popup, Some(Popup::Selection))
            || self.comparing_texts()
        {
            return;
        }
        // In a table the name's own rows, which a tall cell may not have
        // painted yet.
        let Some(anchor) = (editor.table_text_bounds(annotation, offset, window))
            .or_else(|| Some(editor.annotation_surroundings(annotation, offset)?.0))
        else {
            // Unlike offset_screen_top, this rejects a layout from before an
            // edit. Enter's rebased byte offset must use the new layout.
            return;
        };
        let Some((layer, painted_scroll)) = self.pii.popup_layer.get() else {
            return;
        };
        // Window-space coordinates from the last paint become stale as soon
        // as we set the scroll offset. Use content coordinates, just as the
        // popup does, so a second reveal cannot apply the same delta again.
        let current = self.scroll.offset();
        let origin = layer + (current - painted_scroll);
        let top = origin.y + anchor.top();
        let bottom = origin.y + anchor.bottom();
        let view = self.scroll.bounds();
        let line = editor.base_line_height().max(px(12.));
        let gap = (line * 0.25).max(px(8.));
        let bar = self.pii.card_size().height;
        let low = view.top();
        let high = view.bottom();
        // The whole card has a place where the name stands: nothing moves.
        let local = gpui::Bounds::new(view.origin - origin, view.size);
        if top >= low && bottom <= high {
            let around = (editor.annotation_surroundings(annotation, offset))
                .map_or(anchor, |(_, around)| around);
            let card = self.pii.card_size();
            let place = card_place::place(anchor, around, local, card, gap, None);
            if place.room >= card.height {
                return;
            }
        }
        // What the document can still scroll either way.
        let (up, down) = (-self.scroll.max_offset().y - current.y, -current.y);
        // Valid shifts for placing the bar below / above. Zero wins when
        // already visible.
        let shift = |gap: Pixels, margin: Pixels| {
            [
                (low - top, high - margin - gap - bar - bottom),
                (low + margin + gap + bar - top, high - bottom),
            ]
            .into_iter()
            .map(|(min, max)| (min.max(up), max.min(down)))
            .filter(|(min, max)| min <= max)
            .map(|(min, max)| px(0.).clamp(min, max))
            .min_by(|a, b| f32::from(*a).abs().total_cmp(&f32::from(*b).abs()))
        };
        // With the neighbouring line clear, else as close as the card goes.
        let shift = shift(line * 1.25, card_place::MARGIN)
            .or_else(|| shift(gap, card_place::MARGIN))
            // An unusually tall mention cannot fit with its bar: show its
            // start.
            .unwrap_or(low - top);
        if shift != px(0.) {
            self.scroll.set_offset(gpui::point(
                current.x,
                (current.y + shift).clamp(-self.scroll.max_offset().y, px(0.)),
            ));
        }
    }

    /// Show the footer's "… · Undo" notice for a few seconds.
    pub(in crate::review) fn flash_notice(&mut self, cx: &mut Context<Self>) {
        self.pii.mapping.notice = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(6))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.pii.mapping.notice = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
}
