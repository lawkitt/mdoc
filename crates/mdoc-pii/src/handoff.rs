//! The text handed to an external AI: Copy for AI is
//! the Markdown with a note asking the AI to keep aliases exactly. The
//! editor and the shelf build it here, so both copy the same bytes.

/// The note Copy for AI puts before the text. It names aliases only, never
/// original values; `examples` are the first aliases of the text.
pub fn ai_notice(examples: &[&str]) -> String {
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

/// Copy for AI's text: `text` after the note naming its first two distinct
/// `aliases` (in source order), or `text` alone when it has none.
pub fn for_ai<'a>(text: &str, aliases: impl IntoIterator<Item = &'a str>) -> String {
    note_for(aliases) + text
}

/// The note [`for_ai`] puts before a text with these `aliases`; empty when
/// there are none. The AI connector hands it out apart from the text, so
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
