//! The note before a text that goes to an external AI: it asks the AI to keep
//! every alias exactly.

/// The note Copy for AI puts before the text. It names aliases only, never
/// original values; `examples` are the first aliases of the text.
pub(crate) fn ai_notice(examples: &[&str]) -> String {
    let examples = match examples {
        [] => "PERSON_1".to_string(),
        [one] => one.to_string(),
        [first, second, ..] => format!("{first} or {second}"),
    };
    format!(
        "Note: names and other identifying details in this document were replaced \
         with aliases such as {examples}. Keep every alias exactly as written, \
         with the same capitals, underscore and number. Do not invent new aliases \
         or guess the real values; they are restored locally after your reply.\
         \n\n---\n\n"
    )
}

/// The note that goes before a text with these `aliases`, naming the first two
/// of them; empty when there are none. The AI connector hands it out apart from the text, so
/// its labels and parts read the text alone.
pub fn note_for<'a>(aliases: impl IntoIterator<Item = &'a str>) -> String {
    let mut examples = Vec::new();
    for alias in aliases {
        if !examples.contains(&alias) {
            examples.push(alias);
        }
        if examples.len() == 2 {
            break;
        }
    }
    if examples.is_empty() {
        String::new()
    } else {
        ai_notice(&examples)
    }
}
