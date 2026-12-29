//! Where a name stands in one document of its Project, with the sentence
//! round each place, as the document was last saved. Read when it is shown,
//! never logged and never kept.
use mdoc_editor::{Passage, SearchIndex, on_one_line};
use mdoc_pii::rules::Number;
use mdoc_vault::{Vault, VaultError};

/// A place of the name.
pub(crate) struct Sentence {
    /// The words that stand there.
    pub(crate) words: String,
    /// None where the text shows nothing of them, as in the address of a link.
    pub(crate) passage: Option<Passage>,
}

/// The places of `numbers`, one name, in document `id`, in its order.
pub(crate) fn sentences(
    vault: &Vault,
    id: &str,
    numbers: &[Number],
) -> Result<Vec<Sentence>, VaultError> {
    let state = vault.document(id)?.open().state;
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
    Ok(places
        .map(|((_, words), passage)| Sentence { words, passage })
        .collect())
}
