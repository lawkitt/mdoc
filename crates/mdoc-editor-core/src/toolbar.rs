//! The phones' editing toolbar and formatting keyboard: what
//! their buttons show at the caret, and the commands desktop has no
//! counterpart for: a format toggled at a caret, the list and task buttons,
//! links, a rule and a table skeleton.
//!
//! Like [`crate::commands`], each call takes the source and a UTF-8
//! selection (its `end` is the caret) and returns the edits; desktop's
//! editor does not call this module.

use std::ops::Range;

use mdoc_markdown::lines::{list_prefix, task_prefix};
use mdoc_markdown::syntax::links;

use crate::cells::{self, Cell};
use crate::commands::InlineFormat;
use crate::markdown::fmt_marker_pairs;
use crate::text::{line_bounds, row_col};
use crate::turn_into::{TurnKind, selected_rows, turn_selection_where};
use crate::{BlockScan, Edit, EditResult, TAB_INDENT, format};

/// What the toolbar shows for the selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaretState {
    /// The inline formats the caret is inside (or the selection lies
    /// within), which their buttons show on.
    pub formats: Vec<InlineFormat>,
    /// Inline formats apply here: not in code or math.
    pub can_format: bool,
    /// The caret's block kind, which "Turn into" shows selected.
    pub block: TurnKind,
    /// The caret's line is a bulleted or numbered item (not a task).
    pub list: bool,
    /// The caret's line is a task: whether it is checked.
    pub task: Option<bool>,
    /// Indent nests the caret's list item under the item above it.
    pub can_indent: bool,
    /// The caret's line has an indent to take away.
    pub can_outdent: bool,
    /// The caret is in a table the view draws.
    pub in_table: bool,
    /// In live preview, the drawn table's cell holding the caret: the
    /// formatting keyboard's table controls.
    pub cell: Option<Cell>,
    /// The link holding or touching the caret.
    pub link: Option<LinkAt>,
}

/// A link at the caret: an inline `[text](url)` or a bare URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkAt {
    /// The whole link in the source.
    pub range: Range<usize>,
    pub text: String,
    pub url: String,
    /// An `http` or `https` URL, the only kind the phone opens.
    pub web: bool,
}

fn sorted(selection: &Range<usize>) -> Range<usize> {
    selection.start.min(selection.end)..selection.start.max(selection.end)
}

/// The formats a formatting marker opens: by its text, so a heading's bold
/// body is not taken for bold.
fn marker_formats(marker: &str) -> &'static [InlineFormat] {
    use InlineFormat::*;
    let tag = marker.trim_start_matches('<').trim_end_matches('>');
    let tag = tag
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match marker {
        "**" | "__" => &[Bold],
        "*" | "_" => &[Italic],
        "***" | "___" => &[Bold, Italic],
        "~~" | "~" => &[Strikethrough],
        "==" => &[Highlight],
        m if m.bytes().all(|b| b == b'`') => &[Code],
        m if m.starts_with('<') => match tag.as_str() {
            "b" | "strong" => &[Bold],
            "i" | "em" => &[Italic],
            "s" | "del" | "strike" => &[Strikethrough],
            "u" | "ins" => &[Underline],
            "mark" => &[Highlight],
            "code" => &[Code],
            _ => &[],
        },
        _ => &[],
    }
}

/// A formatting construct on one line, in source offsets.
struct Pair {
    open: Range<usize>,
    close: Range<usize>,
    formats: &'static [InlineFormat],
}

/// The caret line's formatting constructs that hold `selection`: a caret
/// between the markers (just inside counts), or a selection within the
/// whole construct. Innermost last.
fn pairs_holding(source: &str, selection: &Range<usize>) -> Vec<Pair> {
    let (start, end) = line_bounds(source, selection.start);
    if selection.end > end {
        return Vec::new();
    }
    let line = &source[start..end];
    let mut pairs: Vec<Pair> = fmt_marker_pairs(line)
        .into_iter()
        .map(|(o, c)| Pair {
            formats: marker_formats(&line[o.clone()]),
            open: o.start + start..o.end + start,
            close: c.start + start..c.end + start,
        })
        .filter(|p| {
            if selection.is_empty() {
                p.open.end <= selection.start && selection.start <= p.close.start
            } else {
                p.open.start <= selection.start
                    && selection.end <= p.close.end
                    && selection.start < p.close.start
                    && selection.end > p.open.end
            }
        })
        .collect();
    pairs.sort_by_key(|p| p.open.start);
    pairs
}

/// The link holding or touching the caret.
pub fn link_at(source: &str, caret: usize) -> Option<LinkAt> {
    let (start, end) = line_bounds(source, caret);
    let line = &source[start..end];
    let col = caret - start;
    let (range, url) = links(line)
        .into_iter()
        .find(|(r, _)| r.start <= col && col <= r.end)?;
    let text = if line[range.clone()].starts_with('[') {
        let close = line[range.start + 1..].find(']')? + range.start + 1;
        line[range.start + 1..close].replace("\\\\", "\\")
    } else {
        url.clone()
    };
    let scheme = url.split(':').next().unwrap_or("").to_ascii_lowercase();
    let web = url.contains("://") && (scheme == "http" || scheme == "https");
    Some(LinkAt {
        range: range.start + start..range.end + start,
        text,
        url,
        web,
    })
}

/// Whether the line above `line_start` (skipping blank lines) is a list
/// item a nested item can sit under.
fn item_above(source: &str, line_start: usize) -> bool {
    let mut lines = source[..line_start].lines().rev();
    lines
        .find(|l| !l.trim().is_empty())
        .is_some_and(|l| list_prefix(l).is_some())
}

/// What the toolbar shows for `selection`.
pub fn caret_state(source: &str, selection: Range<usize>, rendered: bool) -> CaretState {
    let sel = sorted(&selection);
    let caret = selection.end.min(source.len());
    let scan = BlockScan::new(source);
    let blocks = scan.view();
    let row = row_col(source, caret).0;
    let (line_start, line_end) = line_bounds(source, caret);
    let line = &source[line_start..line_end];
    let in_table = blocks.row_in_table(row) && !blocks.row_is_literal(source, row);
    let literal = blocks.row_is_literal(source, row);
    let mut formats: Vec<InlineFormat> = Vec::new();
    for pair in pairs_holding(source, &sel) {
        for format in pair.formats {
            if !formats.contains(format) {
                formats.push(*format);
            }
        }
    }
    let task = task_prefix(line).map(|(_, _, checked)| checked);
    let item = list_prefix(line).is_some();
    let table_cell = rendered && in_table;
    CaretState {
        formats,
        can_format: !literal,
        block: crate::commands::block_kind(source, selection),
        list: item && task.is_none(),
        task,
        can_indent: item && !table_cell && item_above(source, line_start),
        can_outdent: !table_cell && format::outdent(source, caret, TAB_INDENT).is_some(),
        in_table,
        cell: table_cell.then(|| cells::cell_at(source, caret)).flatten(),
        link: link_at(source, caret),
    }
}

/// `offset` after `edits` (sorted, in the offsets before them): an offset
/// inside a replaced range lands at the end of its replacement; one at its
/// start stays before it.
fn mapped(offset: usize, edits: &[Edit]) -> usize {
    let mut delta: isize = 0;
    for edit in edits {
        if offset < edit.range.start || (offset == edit.range.start && !edit.range.is_empty()) {
            break;
        }
        if offset < edit.range.end {
            return (edit.range.start as isize + delta) as usize + edit.text.len();
        }
        delta += edit.text.len() as isize - edit.range.len() as isize;
    }
    (offset as isize + delta) as usize
}

/// The markers `format` leaves when it comes off a construct that opens
/// with `marker` (`***` loses `**` to Italic, `*` to Bold).
fn remaining(marker: &str, format: InlineFormat) -> String {
    match (marker, format) {
        ("***", InlineFormat::Bold) => "*".into(),
        ("___", InlineFormat::Bold) => "_".into(),
        ("***", InlineFormat::Italic) => "**".into(),
        ("___", InlineFormat::Italic) => "__".into(),
        _ => String::new(),
    }
}

/// Toggle `format` the phone's way. Inside a construct of that format (the
/// caret, or a selection within it) its markers come off; otherwise a
/// selection toggles as desktop's does, a caret inside a word wraps the
/// word, and a caret elsewhere gets an empty pair to type into. `None` on
/// a blank selection, and in code or math, where markers are literal text
/// (the toolbar's button is off there, and ⌘B does nothing).
pub fn toggle_format(
    source: &str,
    selection: Range<usize>,
    format: InlineFormat,
) -> Option<EditResult> {
    let sel = sorted(&selection);
    let sel = sel.start.min(source.len())..sel.end.min(source.len());
    let scan = BlockScan::new(source);
    let (first, last) = (row_col(source, sel.start).0, row_col(source, sel.end).0);
    if (first..=last).any(|row| scan.view().row_is_literal(source, row)) {
        return None;
    }
    if let Some(pair) = pairs_holding(source, &sel)
        .into_iter()
        .rev()
        .find(|p| p.formats.contains(&format))
    {
        let open = &source[pair.open.clone()];
        let close = &source[pair.close.clone()];
        let edits = vec![
            Edit {
                range: pair.open.clone(),
                text: remaining(open, format),
            },
            Edit {
                range: pair.close.clone(),
                text: remaining(close, format),
            },
        ];
        // A selection that took the markers in keeps only the text.
        let start = mapped(sel.start.max(pair.open.end), &edits);
        let end = mapped(sel.end.min(pair.close.start), &edits);
        return Some(EditResult {
            edits,
            selection: if sel.is_empty() {
                start..start
            } else {
                start..end
            },
        });
    }
    let (open, close) = format.markers();
    if !sel.is_empty() {
        let (range, text, selection) = format::toggle_wrap_pair(source, sel, open, close)?;
        return Some(EditResult {
            edits: marker_edits(source, range, text, open, close),
            selection,
        });
    }
    let caret = sel.start;
    let word_char = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '\'');
    let inside_word =
        word_char(source[..caret].chars().next_back()) && word_char(source[caret..].chars().next());
    if inside_word && let Some(word) = crate::words::word_range_at(source, caret) {
        let text = format!("{open}{}{close}", &source[word.clone()]);
        let caret = caret + open.len();
        return Some(EditResult {
            edits: marker_edits(source, word, text, open, close),
            selection: caret..caret,
        });
    }
    Some(EditResult::one(
        caret..caret,
        format!("{open}{close}"),
        caret + open.len(),
    ))
}

/// A wrap or unwrap of `range` as edits of its markers only, so the text
/// between them is in no edit: a name proposed there stays proposed (an
/// edit that runs into a candidate drops it). One whole edit when the
/// change is not a pair of markers put on or taken off.
fn marker_edits(
    source: &str,
    range: Range<usize>,
    text: String,
    open: &str,
    close: &str,
) -> Vec<Edit> {
    let old = &source[range.clone()];
    let at = |position: usize, text: &str| Edit {
        range: position..position,
        text: text.to_string(),
    };
    let wrapped = |outer: &str, inner: &str| {
        outer.len() == open.len() + inner.len() + close.len()
            && outer.starts_with(open)
            && outer.ends_with(close)
            && outer[open.len()..].starts_with(inner)
    };
    if !old.is_empty() && wrapped(&text, old) {
        vec![at(range.start, open), at(range.end, close)]
    } else if !text.is_empty() && wrapped(old, &text) {
        vec![
            Edit {
                range: range.start..range.start + open.len(),
                text: String::new(),
            },
            Edit {
                range: range.end - close.len()..range.end,
                text: String::new(),
            },
        ]
    } else {
        vec![Edit { range, text }]
    }
}

/// The list button: every block the selection touches becomes a bulleted
/// item; when each is a bulleted or numbered item already, they all turn
/// back into text.
pub fn toggle_list(source: &str, selection: Range<usize>) -> Option<EditResult> {
    let scan = BlockScan::new(source);
    turn_selection_where(
        source,
        scan.view(),
        sorted(&selection),
        TurnKind::Bullet,
        |k| matches!(k, TurnKind::Bullet | TurnKind::Numbered),
    )
}

/// The task button: on one task line its box checks or unchecks; otherwise
/// every block the selection touches becomes a task, or, when each is a
/// task already, they all turn back into text.
pub fn task_button(source: &str, selection: Range<usize>) -> Option<EditResult> {
    let sel = sorted(&selection);
    let (first, last) = selected_rows(source, sel.clone());
    let (start, end) = line_bounds(source, sel.start.min(source.len()));
    if first == last && task_prefix(&source[start..end]).is_some() {
        // The box swap keeps the selection as it was.
        let caret = sel.start.min(source.len());
        return crate::commands::toggle_task(source, caret..caret)
            .map(|r| EditResult { selection, ..r });
    }
    crate::commands::turn_into(source, sel, TurnKind::Todo)
}

/// A link's URL as Markdown writes it: no spaces or parentheses to end it
/// early.
fn link_target(url: &str) -> String {
    url.trim()
        .replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29")
}

/// A link's text as Markdown writes it, so the shared scanner reads it
/// back whole: one line, no brackets (its first `]` ends a label, escaped
/// or not), backslashes doubled.
fn link_label(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
        .replace(['[', ']'], "")
        .replace('\\', "\\\\")
}

/// The link sheet's Done: `[text](url)` over the link at the caret, or
/// over the selection (the caret after it). An empty URL takes the link at
/// the caret away, keeping its text; an empty text shows the URL. `None`
/// with no URL and no link.
pub fn set_link(
    source: &str,
    selection: Range<usize>,
    text: &str,
    url: &str,
) -> Option<EditResult> {
    let sel = sorted(&selection);
    let link = link_at(source, selection.end.min(source.len()));
    let range = link.as_ref().map_or(sel, |l| l.range.clone());
    let target = link_target(url);
    let replacement = if target.is_empty() {
        link.as_ref()?;
        // The text as typed: no longer a label.
        let text = text.replace(['\n', '\r'], " ");
        if text.is_empty() {
            link.map(|l| l.text).unwrap_or_default()
        } else {
            text
        }
    } else if link_label(text).trim().is_empty() {
        format!("[{}]({target})", link_label(&target))
    } else {
        format!("[{}]({target})", link_label(text))
    };
    let caret = range.start + replacement.len();
    Some(EditResult::one(range, replacement, caret))
}

/// Inserts `block` as a block of its own after the caret's line (in place
/// of it when blank), blank lines around it, the caret on a new line below
/// it or `caret_in` bytes into it.
fn insert_block(
    source: &str,
    selection: Range<usize>,
    block: &str,
    caret_in: Option<usize>,
) -> EditResult {
    let caret = selection.end.min(source.len());
    let (start, end) = line_bounds(source, caret);
    let (range, before) = if source[start..end].trim().is_empty() {
        let above = start > 0
            && !source[..start - 1]
                .rsplit('\n')
                .next()
                .unwrap_or("")
                .trim()
                .is_empty();
        (start..end, if above { "\n" } else { "" })
    } else {
        (end..end, "\n\n")
    };
    let text = format!("{before}{block}\n\n");
    let to = match caret_in {
        Some(offset) => range.start + before.len() + offset,
        None => range.start + text.len(),
    };
    EditResult::one(range, text, to)
}

/// The formatting keyboard's Rule: a thematic break of its own.
pub fn insert_rule(source: &str, selection: Range<usize>) -> EditResult {
    insert_block(source, selection, "---", None)
}

/// The formatting keyboard's Table: a two-column table, a header row and a
/// body row, empty, the caret in its first cell.
pub fn insert_table(source: &str, selection: Range<usize>) -> EditResult {
    let block = "|  |  |\n| --- | --- |\n|  |  |";
    insert_block(source, selection, block, Some(2))
}

#[cfg(test)]
mod tests {
    use super::*;
    use InlineFormat::*;

    fn caret(c: usize) -> Range<usize> {
        c..c
    }

    fn run(source: &str, result: Option<EditResult>) -> (String, Range<usize>) {
        let r = result.expect("a change");
        (r.apply(source), r.selection)
    }

    fn at(source: &str, needle: &str) -> usize {
        source.find(needle).unwrap()
    }

    /// A wrap or unwrap edits its markers only: a name proposed in the
    /// text between them is in no edit, so it stays proposed.
    #[test]
    fn a_format_edits_only_its_markers() {
        let s = "- [ ] call PHONE_2 12.10.2026 soon";
        let name = at(s, "PHONE_2")..at(s, "PHONE_2") + 7;
        let clear = |r: &EditResult| {
            r.edits
                .iter()
                .all(|e| e.range.end <= name.start || e.range.start >= name.end)
        };
        let sel = name.start..at(s, " soon");
        let on = toggle_format(s, sel.clone(), Bold).unwrap();
        assert_eq!(on.edits.len(), 2);
        assert!(clear(&on));
        let bold = on.apply(s);
        assert_eq!(bold, "- [ ] call **PHONE_2 12.10.2026** soon");
        assert_eq!(&bold[on.selection.clone()], "PHONE_2 12.10.2026");
        // Off again: the markers outside the selection, then inside it.
        let name = name.start + 2..name.end + 2;
        let clear = |r: &EditResult| {
            r.edits
                .iter()
                .all(|e| e.range.end <= name.start || e.range.start >= name.end)
        };
        let off = toggle_format(&bold, on.selection.clone(), Bold).unwrap();
        assert!(clear(&off));
        assert_eq!(off.apply(&bold), s);
        let off = format::toggle_wrap_pair(&bold, sel.start..sel.end + 4, "**", "**").unwrap();
        let edits = marker_edits(&bold, off.0, off.1, "**", "**");
        assert_eq!(edits.len(), 2);
        let off = EditResult {
            edits,
            selection: off.2,
        };
        assert!(clear(&off));
        assert_eq!(off.apply(&bold), s);
        // A caret in a word wraps the word by its markers too.
        let word = toggle_format(s, caret(name.start), Italic).unwrap();
        assert_eq!(word.edits.len(), 2);
        assert_eq!(word.apply(s), "- [ ] call *PHONE_2* 12.10.2026 soon");
    }

    #[test]
    fn links_are_set_edited_and_removed() {
        let s = "see the site now";
        let r = at(s, "the site");
        assert_eq!(
            run(s, set_link(s, r..r + 8, "the site", "https://example.com")),
            ("see [the site](https://example.com) now".into(), caret(35))
        );
        let s = "see [old](https://a.org) now";
        let c = caret(at(s, "old"));
        assert_eq!(
            run(s, set_link(s, c.clone(), "new", "https://b.org/a b")).0,
            "see [new](https://b.org/a%20b) now"
        );
        // No URL: the link goes, its text stays.
        assert_eq!(run(s, set_link(s, c.clone(), "old", "")).0, "see old now");
        assert_eq!(run(s, set_link(s, c, "", " ")).0, "see old now");
        assert_eq!(set_link("plain", caret(2), "x", ""), None);
        // No text: the URL shows.
        assert_eq!(
            run("", set_link("", caret(0), "", "https://a.org")).0,
            "[https://a.org](https://a.org)"
        );
        // Brackets would end the label early; backslashes are doubled, and
        // the label reads back as typed.
        for (typed, label, read) in [
            ("Section 1]", "Section 1", "Section 1"),
            ("[draft] terms", "draft terms", "draft terms"),
            ("a\\b\\", "a\\\\b\\\\", "a\\b\\"),
        ] {
            let (out, _) = run("", set_link("", caret(0), typed, "https://a.org"));
            assert_eq!(out, format!("[{label}](https://a.org)"), "{typed:?}");
            let link = link_at(&out, 1).expect("the scanner reads it as a link");
            assert_eq!(
                (link.text.as_str(), link.url.as_str()),
                (read, "https://a.org")
            );
        }
    }
}
