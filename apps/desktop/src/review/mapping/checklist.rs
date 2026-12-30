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
        let place = (self.pii.shown.of_name(id)).find(|place| place.label() == words);
        place.map_or_else(
            || self.all_of(id),
            |place| {
                Some(Choice {
                    at: place.at,
                    reach: Scope::All,
                })
            },
        )
    }

    /// Untick a name: keep its originals.
    pub(super) fn untick(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(choice) = self.shown_words_of(id) {
            self.keep(choice, cx);
        }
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
