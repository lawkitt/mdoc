//! The replacements checklist: a tick per name and per place.
//! Ticked means "will be replaced"; unticking keeps the originals as one undo
//! step. A kept wording stays listed, unticked, and ticking it asks again.
use super::Scope;
use crate::{document::DocumentView, review::shown::Kind, ui::Check};
use gpui::{Context, Window};
use mdoc_session::open::Choice;

impl DocumentView {
    /// How many places unticking the name would keep.
    pub(super) fn places_to_keep(&self, id: u64) -> usize {
        let name = self.pii.shown.name(id);
        name.map_or(0, |name| name.asked + name.replaced)
    }

    /// The checkbox state of a name's row.
    pub(in crate::review) fn entity_tick(&self, id: u64) -> Check {
        match self.places_to_keep(id) {
            0 => Check::Off,
            _ => Check::On,
        }
    }

    /// The places of a name for Keep and Not a name in the list, which take
    /// the same words only: those with the words that its row shows.
    pub(super) fn shown_words_of(&self, id: u64) -> Option<Choice> {
        let words = self.pii.shown.name(id)?.words();
        self.words_of(id, &words).map(|(choice, _)| choice)
    }

    /// The places of a name that read `words`. Where none does, as when only
    /// somebody else stands under it, those of its first place, and false:
    /// the user hasn't seen whose words they are.
    pub(super) fn words_of(&self, id: u64, words: &str) -> Option<(Choice, bool)> {
        let mut places = self.pii.shown.of_name(id);
        let Some(place) = places.find(|place| *place.label() == *words) else {
            return Some((self.all_of(id)?, false));
        };
        let choice = Choice {
            at: place.at,
            reach: Scope::All,
        };
        Some((choice, true))
    }

    /// A click or Space on a name's checkbox.
    pub(in crate::review) fn toggle_entity(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.entity_tick(id) {
            Check::Off => {
                if let Some(choice) = self.all_of(id) {
                    self.ask_again(choice, cx);
                }
            }
            _ => self.untick_asking(id, window, cx),
        }
    }

    /// A click or Space on a place's checkbox, for this one alone.
    pub(in crate::review) fn toggle_mention(&mut self, annotation: u64, cx: &mut Context<Self>) {
        let Some(place) = self.pii.shown.place(annotation) else {
            return;
        };
        let choice = Choice {
            at: place.at,
            reach: Scope::This,
        };
        match place.kind {
            Kind::Kept => self.ask_again(choice, cx),
            _ => self.keep(choice, cx),
        };
    }
}
