//! Formatting toggles (bold, italic, code, strike, underline, highlight) and
//! indent / outdent.

use std::ops::Range;

use mdoc_markdown::lines::{blockquote_prefix, list_prefix};

/// A wrap toggle's edit: the replaced range, its text and the selection
/// after it.
pub type WrapEdit = (Range<usize>, String, Range<usize>);

/// Toggle an open/close marker pair (`<u>`/`</u>`, or a symmetric `**`)
/// around the selection `sel`. `None` (no-op) on an empty or blank
/// selection. Unwraps when the selection is already wrapped (markers just
/// inside or just outside it), otherwise wraps — keeping the same text
/// selected so presses toggle. Whitespace at either end stays outside new
/// markers: CommonMark does not render `**delta **` as bold (#77). Existing
/// markers unwrap as selected (`<u> delta </u>`) or once the whitespace is
/// trimmed (`**delta** `). Hidden markers at either end whose partner lies
/// outside the selection are left out first (see [`trim_dangling_markers`]).
pub fn toggle_wrap_pair(
    source: &str,
    sel: Range<usize>,
    open: &str,
    close: &str,
) -> Option<WrapEdit> {
    if sel.start >= sel.end {
        return None;
    }
    let sel = trim_dangling_markers(source, sel);
    if sel.is_empty() {
        return None;
    }
    let text = &source[sel.clone()];
    let start = sel.start + (text.len() - text.trim_start().len());
    let trimmed = start..start + text.trim().len();
    let unwrap = unwrap_edit(source, sel.clone(), open, close)
        .or_else(|| unwrap_edit(source, trimmed.clone(), open, close));
    match unwrap {
        Some(edit) => Some(edit),
        None if trimmed.is_empty() => None,
        None => {
            // Plain → wrap.
            let ol = open.len();
            Some((
                trimmed.clone(),
                format!("{open}{}{close}", &source[trimmed.clone()]),
                trimmed.start + ol..trimmed.end + ol,
            ))
        }
    }
}

/// `sel` shrunk off markers whose partner lies outside it: an HTML tag
/// (`</mark>`, `<u>`) or a symmetric `==`, `**`, `~~` at either end. The
/// rendered view hides them, so a drag to the end of a formatted word takes
/// its closing marker along; wrapping that would cross the pairs
/// (`<u>**word</u>**`), which then show raw. From zorite-editor e473b3c and
/// 69cc960.
fn trim_dangling_markers(source: &str, mut sel: Range<usize>) -> Range<usize> {
    loop {
        let text = &source[sel.clone()];
        // A closing tag at the end with no opener inside the selection.
        if let Some(lt) = text.rfind("</")
            && text.ends_with('>')
            && let name = &text[lt + 2..text.len() - 1]
            && !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric())
            && !text[..lt].contains(&format!("<{name}"))
        {
            sel.end = sel.start + lt;
            continue;
        }
        // A symmetric marker at either end with no partner inside.
        if let Some(m) = ["==", "**", "~~"].into_iter().find(|m| {
            text.len() > m.len()
                && (text.ends_with(m) || text.starts_with(m))
                && text.matches(m).count() == 1
        }) {
            if text.ends_with(m) {
                sel.end -= m.len();
            } else {
                sel.start += m.len();
            }
            continue;
        }
        // An opening tag at the start whose closer is outside the selection.
        if text.starts_with('<')
            && !text.starts_with("</")
            && let Some(gt) = text.find('>')
            && let name = text[1..gt]
                .split(|c: char| !c.is_ascii_alphanumeric())
                .next()
                .unwrap_or("")
            && !name.is_empty()
            && !text[gt..].contains(&format!("</{name}>"))
        {
            sel.start += gt + 1;
            continue;
        }
        return sel;
    }
}

/// The edit that strips `open`/`close` from `sel`, if they sit just
/// inside or just outside it: (range, replacement, new selection).
///
/// An emphasis marker (`*`, `**`, `_`, `__`) counts only as the whole run
/// of its character there: `**` beside a selection is bold, not two italic
/// markers, so Italic on bold wraps it into `***bold italic***` and Italic
/// on that takes one `*` back off. A run of three is both and
/// gives up whichever is asked for.
pub fn unwrap_edit(source: &str, sel: Range<usize>, open: &str, close: &str) -> Option<WrapEdit> {
    let (ol, cl) = (open.len(), close.len());
    let sel_text = &source[sel.clone()];
    if sel_text.len() >= ol + cl
        && sel_text.starts_with(open)
        && sel_text.ends_with(close)
        && emphasis_run_fits(source, open, sel.start, sel.end - cl)
    {
        // `**foo**` selected → strip the markers inside the selection.
        let inner = source[sel.start + ol..sel.end - cl].to_string();
        Some((sel.clone(), inner, sel.start..sel.end - ol - cl))
    } else if !sel.is_empty()
        && source[..sel.start].ends_with(open)
        && source[sel.end..].starts_with(close)
        && emphasis_run_fits(source, open, sel.start - ol, sel.end)
    {
        // `foo` selected with the markers just outside → strip them.
        Some((
            sel.start - ol..sel.end + cl,
            sel_text.to_string(),
            sel.start - ol..sel.end - ol,
        ))
    } else {
        None
    }
}

/// Whether the emphasis markers `open` found at `opening` and `closing`
/// are whole runs there, or runs of three (bold and italic). The shorter
/// run decides. Markers of other kinds always fit.
fn emphasis_run_fits(source: &str, open: &str, opening: usize, closing: usize) -> bool {
    let bytes = source.as_bytes();
    let Some(&c) = bytes.get(opening).filter(|c| matches!(c, b'*' | b'_')) else {
        return true;
    };
    if open.bytes().any(|o| o != c) {
        return true;
    }
    // The run of `c` holding the byte at `at`.
    let run = |at: usize| {
        let left = bytes[..at].iter().rev().take_while(|&&b| b == c).count();
        let right = bytes[at..].iter().take_while(|&&b| b == c).count();
        left + right
    };
    let run = run(opening).min(run(closing));
    run == open.len() || run == 3
}

/// What Tab does outside a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IndentEdit {
    /// Not a list or quote item: type these spaces over the selection.
    Spaces(String),
    /// Indent the caret's item: replace `range` with `text`; the caret lands
    /// at `caret`.
    Item {
        range: Range<usize>,
        text: String,
        caret: usize,
    },
}

/// Tab at `cursor`: on a list/quote item, indent the whole item one level
/// (`tab_indent` spaces at the line start, caret shifts with it); elsewhere
/// insert that many spaces at the caret (replacing any selection).
pub fn indent(source: &str, cursor: usize, tab_indent: usize) -> IndentEdit {
    let line_start = source[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let line_end = source[line_start..]
        .find('\n')
        .map_or(source.len(), |i| line_start + i);
    let line = &source[line_start..line_end];
    let item = list_prefix(line);
    let is_item = item.is_some() || blockquote_prefix(line).is_some();
    let indent = " ".repeat(tab_indent);
    if !is_item {
        return IndentEdit::Spaces(indent);
    }
    // Indenting an ordered item starts a NESTED list, so its number
    // becomes the new list's start: rewrite it to 1, which shows as `a.`.
    let (range, text) = match item {
        Some((_, ws, true, _)) => {
            let de = ws + line[ws..].bytes().take_while(u8::is_ascii_digit).count();
            (
                line_start..line_start + de,
                format!("{indent}{}1", &line[..ws]),
            )
        }
        _ => (line_start..line_start, indent),
    };
    let delta = text.len() as isize - (range.end - range.start) as isize;
    let caret = (cursor as isize + delta).max(line_start as isize) as usize;
    IndentEdit::Item { range, text, caret }
}

/// ⇧Tab at `cursor`: remove up to `tab_indent` leading spaces (or one
/// leading tab) from the caret's line. The removed range and the caret
/// after it; `None` when the line has no indent.
pub fn outdent(source: &str, cursor: usize, tab_indent: usize) -> Option<(Range<usize>, usize)> {
    let line_start = source[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let line = &source[line_start..];
    let removed = if line.starts_with('\t') {
        1
    } else {
        line.bytes()
            .take(tab_indent)
            .take_while(|b| *b == b' ')
            .count()
    };
    if removed == 0 {
        return None;
    }
    let caret = cursor.saturating_sub(removed).max(line_start);
    Some((line_start..line_start + removed, caret))
}
