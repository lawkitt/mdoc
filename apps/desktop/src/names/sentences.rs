//! Where a name stands in one document of its Project, with the sentence
//! round each place, as the document was last saved. Read when it is shown,
//! never logged and never kept.
use crate::ui::style::Theme;
use gpui::{HighlightStyle, StyledText, px};
use mdoc_editor::{Passage, SearchIndex, on_one_line};
use mdoc_pii::rules::{Number, PlaceId};
use mdoc_vault::{Vault, VaultError};

/// A place of the name.
pub(crate) struct Sentence {
    pub(crate) place: PlaceId,
    /// The words that stand there.
    pub(crate) words: String,
    /// None where the text shows nothing of them, as in the address of a link.
    pub(crate) passage: Option<Passage>,
}

impl Sentence {
    /// What a reader sees of it.
    pub(crate) fn says(&self) -> &str {
        (self.passage.as_ref()).map_or(&self.words, |one| &one.text)
    }

    /// The same, with the name marked.
    pub(crate) fn styled(&self, theme: Theme) -> StyledText {
        let mark = HighlightStyle {
            background_color: Some(gpui::Hsla {
                a: 0.2,
                ..theme.applied()
            }),
            font_weight: Some(gpui::FontWeight::SEMIBOLD),
            underline: Some(gpui::UnderlineStyle {
                thickness: px(1.),
                color: Some(theme.applied().opacity(0.6)),
                wavy: false,
            }),
            ..Default::default()
        };
        let quiet = HighlightStyle {
            color: Some(theme.pdf_style().header_muted),
            ..Default::default()
        };
        match &self.passage {
            Some(one) => StyledText::new(one.text.clone()).with_highlights([
                (one.place.clone(), mark),
                (one.after..one.text.len(), quiet),
            ]),
            None => {
                let words = 0..self.words.len();
                StyledText::new(self.words.clone()).with_highlights([(words, mark)])
            }
        }
    }
}

/// The places of `numbers`, one name of `project`, in its document `id`, in
/// its order; none where the document was moved out of it.
pub(crate) fn sentences(
    vault: &Vault,
    project: &str,
    id: &str,
    numbers: &[Number],
) -> Result<Option<Vec<Sentence>>, VaultError> {
    let document = vault.document(id)?;
    if document.project.as_deref() != Some(project) {
        return Ok(None);
    }
    let state = document.open().state;
    let mut places: Vec<_> = (state.places.iter())
        .filter_map(|place| Some((place, on_one_line(place.words.as_deref()?))))
        .collect();
    places.sort_by_key(|(place, _)| place.range.start);
    let names: Vec<_> = (places.iter())
        .map(|(place, words)| (place.range.clone(), words.clone()))
        .collect();
    places.retain(|(place, _)| numbers.contains(&place.number));
    let own: Vec<_> = places
        .iter()
        .map(|(place, _)| place.range.clone())
        .collect();
    let passages = SearchIndex::from_markdown(&state.text)
        .with_substitutions(&names)
        .passages(&state.text, &own);
    let places = places.into_iter().zip(passages);
    Ok(Some(
        places
            .map(|((place, words), passage)| Sentence {
                place: place.id,
                words,
                passage,
            })
            .collect(),
    ))
}
