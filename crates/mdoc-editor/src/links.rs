//! A link's text reads as text: its address is in a card the host shows.

use std::ops::Range;

use gpui::Context;
use mdoc_editor_core::hidden::{self, Replacement};

use super::{EditorState, markdown_syntax};

/// A link in the text as it was at `revision`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// All of its Markdown.
    pub range: Range<usize>,
    /// The words it is on.
    pub text: Range<usize>,
    pub url: String,
    revision: u64,
}

impl Link {
    /// Whether it is a link of the text at `revision`.
    pub(crate) fn is_of(&self, revision: u64) -> bool {
        self.revision == revision
    }

    /// An address written out in the text: its words are the address.
    pub fn is_bare(&self) -> bool {
        self.range == self.text
    }
}

impl EditorState {
    /// The link touching `offset`.
    pub fn link_at(&self, offset: usize) -> Option<Link> {
        self.markdown_style.as_ref()?;
        let (row, col) = self.row_col(offset);
        if self.scan_data().blocks().in_fence(row) {
            return None;
        }
        let start = offset - col;
        let line = &self.content[start..self.line_end(row)];
        let (range, url) = (markdown_syntax::links(line).into_iter())
            .find(|(range, _)| range.start <= col && col <= range.end)?;
        let source = &line[range.clone()];
        let text = match source.find("](").filter(|_| source.starts_with('[')) {
            Some(close) => range.start + 1..range.start + close,
            None => range.clone(),
        };
        let at = |r: Range<usize>| r.start + start..r.end + start;
        Some(Link {
            range: at(range),
            text: at(text),
            url,
            revision: self.content_gen,
        })
    }

    /// The link the caret or the whole selection is in.
    pub fn selected_link(&self) -> Option<Link> {
        let sel = &self.selected_range;
        (self.link_at(sel.start)).filter(|link| sel.end <= link.range.end)
    }

    fn linkable(&self) -> Option<(Range<usize>, hidden::Edits)> {
        let on = !self.read_only && !self.plain && self.markdown_style.is_some();
        let scan = on.then(|| self.scan_data())?;
        hidden::linkable(&self.content, scan.blocks(), self.selected_range.clone())
    }

    /// Whether a link can go on the selection, or at the caret.
    pub fn can_link(&self) -> bool {
        self.linkable().is_some()
    }

    /// A web address pasted over words becomes their link.
    pub(super) fn paste_link(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let address = text.trim();
        let web = ["https://", "http://"]
            .iter()
            .any(|s| address.starts_with(s));
        if !web
            || address.contains(char::is_whitespace)
            || self.selected_range.is_empty()
            || !self.linkable().is_some_and(|(range, _)| !range.is_empty())
            || self
                .visible_text(self.selected_range.clone())
                .contains("://")
        {
            return false;
        }
        let link = self.selected_link();
        self.set_link(link.as_ref(), address, cx);
        true
    }

    /// Point `link` at `address`, or make the selection a link to it. With
    /// nothing selected the address itself goes in, a link as it is.
    pub fn set_link(&mut self, link: Option<&Link>, address: &str, cx: &mut Context<Self>) {
        let address = destination(address);
        if self.read_only || address.is_empty() {
            return;
        }
        let edit = match link {
            Some(link) if link.revision != self.content_gen => return,
            Some(link) if link.is_bare() => Replacement {
                range: link.range.clone(),
                caret: address.len(),
                text: address,
            },
            Some(link) => {
                let range = link.text.end..link.range.end;
                let text = format!("]({address})");
                Replacement {
                    range,
                    caret: text.len(),
                    text,
                }
            }
            None => {
                let Some((range, mut edits)) = self.linkable() else {
                    return;
                };
                if !range.is_empty() {
                    // Only marks change, so a name in the words stays itself.
                    edits.insert(0, (range.start..range.start, "[".to_string()));
                    edits.push((range.end..range.end, format!("]({address})")));
                    if self.replace_ranges(self.content_gen, &edits, cx) {
                        let grown = edits.iter().map(|(_, new)| new.len()).sum::<usize>();
                        let gone = edits.iter().map(|(old, _)| old.len()).sum::<usize>();
                        let end = range.end + grown - gone;
                        self.selected_range = end..end;
                    }
                    return;
                }
                Replacement {
                    range,
                    caret: address.len(),
                    text: address,
                }
            }
        };
        self.replace_exact(edit, cx);
    }

    /// Keep `link`'s words, not its address.
    pub fn remove_link(&mut self, link: &Link, cx: &mut Context<Self>) {
        if self.read_only || link.revision != self.content_gen || link.is_bare() {
            return;
        }
        let marks = [
            (link.range.start..link.text.start, String::new()),
            (link.text.end..link.range.end, String::new()),
        ];
        self.replace_ranges(self.content_gen, &marks, cx);
    }
}

/// `typed` as a link's address: `https://` or `mailto:` where it has no
/// scheme, with what would end the link early escaped.
fn destination(typed: &str) -> String {
    let typed = typed.trim();
    let address = typed
        .replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29")
        .replace('|', "%7C");
    let host = typed.split(['/', '?', '#']).next().unwrap_or_default();
    if typed.contains("://") || typed.contains(' ') || typed.starts_with(['.', '/', '#']) {
        address
    } else if host.contains('@') && !host.contains(':') {
        format!("mailto:{address}")
    } else if host.contains('.') && !host.starts_with("mailto:") {
        format!("https://{address}")
    } else {
        address
    }
}
