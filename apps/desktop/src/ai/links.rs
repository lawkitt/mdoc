//! Links that open an AI app with a prompt filled in and not sent. Only the
//! text given is in a link: the caller passes a prompt that names documents
//! by their AI labels alone.
//!
//! - **Claude:** `claude://claude.ai/new?q=…` opens a new chat with the
//!   prompt in its message box (up to 13,977 characters).
//! - **ChatGPT:** `codex://new?prompt=…`, the desktop app's documented
//!   scheme, opens a new local thread with the prompt in its composer.
//!   Only its Work threads call local tools.

/// A new Claude chat with `prompt` filled in.
pub(crate) fn claude(prompt: &str) -> String {
    format!("claude://claude.ai/new?q={}", percent_encoded(prompt))
}

/// A new ChatGPT thread with `prompt` filled in.
pub(crate) fn chatgpt(prompt: &str) -> String {
    format!("codex://new?prompt={}", percent_encoded(prompt))
}

/// `text` with every byte but RFC 3986's unreserved ones as `%XX`, so a
/// space is `%20` and a newline `%0A`, as the spike sent them.
pub(crate) fn percent_encoded(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(byte as char)
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}
