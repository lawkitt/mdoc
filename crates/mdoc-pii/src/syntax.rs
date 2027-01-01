//! Source grammar protection shared by detection and marks made by hand.
use crate::{
    structure::{Inside, Structure},
    view::InlineMarkup,
};
use std::ops::Range;
/// Protect letter/number-bearing grammar: list prefixes, ATX heading marks,
/// HTML tag and attribute names, and attribute quotes. Identifying-information detection stays in GLiNER2.
/// Only real Markdown and HTML syntax is protected, as CommonMark reads it:
/// an autolink (`<name@domain.invalid>`) or other text in angle brackets
/// that is not a whole tag is text, and so is a number that cannot start a
/// list where it stands.
pub(super) fn protected_syntax(source: &str) -> Vec<Range<usize>> {
    let mut protected = list_markers(source);
    protected.extend(heading_markers(source));
    let bytes = source.as_bytes();
    protected.extend(html_tags(source).into_iter().flatten());
    // Link outer delimiters remain intact, while ordinary parenthesized
    // phone/address text and balanced parentheses inside destinations are valid.
    for (open, _) in source.match_indices("](") {
        let mut depth = 1;
        let mut i = open + 2;
        let mut quote = None;
        let last = bytes.len().min(i + super::structure::LONGEST);
        while i < last {
            if bytes[i] == b'\\' {
                i += 2;
                continue;
            }
            if let Some(current) = quote {
                if bytes[i] == current {
                    protected.push(i..i + 1);
                    quote = None;
                }
            } else if matches!(bytes[i], b'\'' | b'"')
                && bytes.get(i - 1).is_some_and(u8::is_ascii_whitespace)
            {
                quote = Some(bytes[i]);
                protected.push(i..i + 1);
            } else if bytes[i] == b'(' {
                depth += 1;
            } else if bytes[i] == b')' {
                depth -= 1;
                if depth == 0 {
                    protected.push(i..i + 1);
                    break;
                }
            }
            i += 1;
        }
    }
    protected.sort_by_key(|r| r.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in protected {
        if let Some(last) = merged.last_mut().filter(|last| last.end >= range.start) {
            last.end = last.end.max(range.end);
        } else {
            merged.push(range);
        }
    }
    merged
}
/// List item markers ("- ", "+ ", "* ", "1. ", "2) ") at the start of a
/// line, after any block quote prefixes. A bullet can always interrupt a
/// paragraph, but an ordered marker other than 1 cannot (CommonMark), so in
/// "Паспорт:\n46. 18 731904" the number is text. A "+" before a digit that
/// would interrupt a paragraph is the value's own sign, not a list of one:
/// in "Телефон:\n+ 7 (900) 000-84-31" the phone keeps its plus (#428). Right
/// under a list's text a number other than 1 is a marker only where it goes on
/// from an item before it, by one or none: in "1. Passport 4510\n123456. Lost"
/// it is the passport's (#2220).
pub(super) fn list_markers(source: &str) -> Vec<Range<usize>> {
    let mut markers = Vec::new();
    let mut base = 0;
    // Whether the line before is paragraph text, outside any list item,
    // which an ordered marker other than 1 continues.
    let mut paragraph = false;
    // Whether the line before is in a list item: the item's line, its lazy
    // lines and its lines indented to its content after a blank one.
    let mut listed = false;
    // The content column of the outermost open list item, if any.
    let mut list: Option<usize> = None;
    // The open items that another may go on from: the indent, the content
    // column and the last number of each level.
    let mut levels: Vec<(usize, usize, Option<u32>)> = Vec::new();
    let mut quotes = 0;
    for line in source.split_inclusive('\n') {
        let (indent, depth, start) = block_start(line);
        let body = &line[start..];
        let blank = body.trim_matches(MARKDOWN_SPACE).is_empty();
        // A new block quote starts a new container: nothing it holds
        // continues the paragraph before it, or a list's text.
        let wraps = listed && depth <= quotes;
        if depth > quotes {
            paragraph = false;
        }
        quotes = depth;
        let rule = rule_line(body, paragraph);
        let mut item = None;
        let bullet = matches!(body.as_bytes().first(), Some(b'-' | b'+' | b'*'))
            && matches!(body.as_bytes().get(1), Some(b' ' | b'\t'));
        let sign = paragraph
            && body.starts_with('+')
            && body[1..]
                .trim_start_matches(MARKDOWN_SPACE)
                .starts_with(|c: char| c.is_ascii_digit());
        if bullet && !sign && !rule {
            markers.push(base + start..base + start + 2);
            item = Some(1);
        }
        let digits = body.bytes().take_while(u8::is_ascii_digit).count();
        let number = body[..digits].parse::<u32>().ok();
        let goes_on = |(_, content, last): &(usize, usize, Option<u32>)| {
            let next = |last: u32| number == Some(last) || number == Some(last + 1);
            indent < *content && last.is_some_and(next)
        };
        if (1..=9).contains(&digits)
            && matches!(body.as_bytes().get(digits), Some(b'.' | b')'))
            && body
                .as_bytes()
                .get(digits + 1)
                .is_some_and(u8::is_ascii_whitespace)
            && (number == Some(1) || !paragraph && (!wraps || levels.iter().any(goes_on)))
        {
            markers.push(base + start..base + start + digits + 1);
            item = Some(digits + 1);
        }
        let nested = list.is_some_and(|content| !blank && indent >= content);
        // A heading or a fence outside the item's content ends the list:
        // only paragraph text continues an item lazily.
        let ends = rule || (!nested && (atx_heading(body).is_some() || fence(body).is_some()));
        list = if let Some(width) = item {
            let mut same = None;
            // The item's content starts after its marker and 1–4 columns.
            let marker = indent + width;
            let mut column = marker;
            for byte in body[width..].bytes() {
                match byte {
                    b' ' => column += 1,
                    b'\t' => column += 4 - column % 4,
                    _ => break,
                }
            }
            let content = if (1..=4).contains(&(column - marker)) {
                column
            } else {
                marker + 1
            };
            let outer = Some(list.map_or(content, |open| open.min(content)));
            while let Some((column, _, last)) = levels.pop_if(|(column, ..)| indent <= *column) {
                // A bullet between two numbers parts no list.
                same = last.filter(|_| column == indent).or(same);
            }
            // Of "- 1. Ann" the last marker's number counts.
            let (mut inner, mut at, mut last) = (body, 0, None);
            while let Some(width) = marker_width(inner) {
                at = body.len() - inner.len();
                last = inner[..width - 1].parse().ok().or(last);
                inner = inner[width..].trim_start_matches([' ', '\t']);
            }
            let content = content.max(indent + at + 1);
            levels.push((indent, content, last.or(number).or(same)));
            outer
        } else if ends {
            None
        } else if nested || blank || listed {
            list
        } else {
            None
        };
        if list.is_none() {
            levels.clear();
        }
        listed = !blank && !ends && (item.is_some() || nested || listed);
        // Up to three spaces of indent start a paragraph; more continue one.
        paragraph = !blank
            && !listed
            && !rule
            && (indent < 4 || paragraph)
            && atx_heading(body).is_none()
            && fence(body).is_none()
            && !body.starts_with(['|', '<']);
        base += line.len();
    }
    markers
}
/// The length of the list marker that `body` starts with, before its blank.
fn marker_width(body: &str) -> Option<usize> {
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    let mark = body.as_bytes().get(digits)?;
    let marks = match digits {
        0 => matches!(mark, b'-' | b'+' | b'*'),
        _ => digits <= 9 && matches!(mark, b'.' | b')'),
    };
    let blank = matches!(body.as_bytes().get(digits + 1), Some(b' ' | b'\t'));
    (marks && blank).then_some(digits + 1)
}
/// The whitespace Markdown's block structure reads; a no-break space is text.
const MARKDOWN_SPACE: &[char] = &[' ', '\t', '\n', '\r'];
/// A line's indent in columns (a tab to the next multiple of 4), its block
/// quote depth and the byte where its block starts, after the quote prefixes.
pub(super) fn block_start(line: &str) -> (usize, usize, usize) {
    let mut indent = 0;
    for byte in line.bytes() {
        match byte {
            b' ' => indent += 1,
            b'\t' => indent += 4 - indent % 4,
            _ => break,
        }
    }
    let mut depth = 0;
    let mut start = line.len() - line.trim_start_matches([' ', '\t']).len();
    while line[start..].starts_with('>') {
        depth += 1;
        start += 1;
        start += line[start..].len() - line[start..].trim_start_matches([' ', '\t']).len();
    }
    (indent, depth, start)
}
/// Whether `body` is a thematic break ("***", "- - -") or, after a
/// paragraph line, a setext heading's underline ("===", "---"): neither is
/// a list item, and both end the paragraph.
fn rule_line(body: &str, paragraph: bool) -> bool {
    let line = body.trim_matches(MARKDOWN_SPACE);
    let Some(mark) = line.chars().next() else {
        return false;
    };
    let count = line.chars().filter(|c| *c == mark).count();
    let only = |spaced: bool| {
        line.chars()
            .all(|c| c == mark || (spaced && matches!(c, ' ' | '\t')))
    };
    (matches!(mark, '-' | '*' | '_') && count >= 3 && only(true))
        || (paragraph && matches!(mark, '=' | '-') && only(false))
}
/// The line breaks of `source` that only wrap a paragraph's text, each with
/// the next line's indent and quote marks: an AI reads a space there. One
/// beside a blank line, a heading, a rule, a fence or a table's row, or
/// before a list item, a deeper quote or a footnote's text, parts two blocks.
pub(super) fn folded_breaks(source: &str) -> Vec<Range<usize>> {
    let items = list_markers(source);
    let headings = heading_markers(source);
    let tables: Vec<Range<usize>> = (crate::view::tables(source).iter())
        .map(|table| {
            let last = table.rows.last().unwrap_or(&table.header);
            table.header.0..last.0 + last.1.len() + 1
        })
        .collect();
    let holds = |ranges: &[Range<usize>], line: &Range<usize>| {
        let next = ranges.partition_point(|r| r.end <= line.start);
        ranges.get(next).is_some_and(|r| r.start < line.end)
    };
    let mut out = Vec::new();
    // Whether the line before can be gone on with, its quote depth, and
    // where its break starts.
    let mut before: Option<(usize, usize)> = None;
    let mut base = 0;
    for line in source.split_inclusive('\n') {
        let at = base..base + line.len();
        base = at.end;
        let (_, depth, start) = block_start(line);
        let body = &line[start..];
        // A single `-` or `=` is a value's own as often as a rule.
        let rule = body.trim_matches(MARKDOWN_SPACE).len() > 1 && rule_line(body, true);
        let text = !body.trim_matches(MARKDOWN_SPACE).is_empty()
            && !rule
            && fence(body).is_none()
            && !holds(&tables, &at);
        let heading = holds(&headings, &at);
        let opens =
            heading || holds(&items, &at) || (body.starts_with("[^") && body.contains("]:"));
        if let Some((quotes, end)) = before
            && text
            && !opens
            && depth <= quotes
        {
            out.push(end..at.start + start);
        }
        let end = at.start + line.trim_end_matches(['\n', '\r']).len();
        before = (text && !heading && end < at.end).then_some((depth, end));
    }
    out
}
/// The code fence that `body` opens or closes ("```", "~~~~"): its
/// character and length. Text after an opening one holds no backtick.
pub(super) fn fence(body: &str) -> Option<(u8, usize)> {
    let mark = *body
        .as_bytes()
        .first()
        .filter(|b| matches!(b, b'`' | b'~'))?;
    let len = body.bytes().take_while(|b| *b == mark).count();
    (len >= 3 && !(mark == b'`' && body[len..].contains('`'))).then_some((mark, len))
}
/// The opening and closing `#` runs of an ATX heading line's `body`, as
/// offsets into it: "## Title ##" has both, "#5 is the ID" is no heading.
pub(super) fn atx_heading(body: &str) -> Option<(Range<usize>, Option<Range<usize>>)> {
    let level = body.bytes().take_while(|b| *b == b'#').count();
    if !(1..=6).contains(&level)
        || !matches!(
            body.as_bytes().get(level),
            None | Some(b' ' | b'\t' | b'\n' | b'\r')
        )
    {
        return None;
    }
    let text = body.trim_end_matches(MARKDOWN_SPACE);
    let trailing = text.len() - text.trim_end_matches('#').len();
    let closing = (text.len() > level
        && trailing > 0
        && text[..text.len() - trailing].ends_with([' ', '\t']))
    .then(|| text.len() - trailing..text.len());
    Some((0..level, closing))
}
/// The `#` runs of ATX headings ("## Title ##", "- # Title #" in a list
/// item): a literal `#` inside a value ("LC#713624", "Item #5") is text.
fn heading_markers(source: &str) -> Vec<Range<usize>> {
    let mut markers = Vec::new();
    let mut base = 0;
    let mut code: Option<(u8, usize)> = None;
    for line in source.split_inclusive('\n') {
        let (_, _, mut start) = block_start(line);
        // A heading may open a list item: read past its marker.
        while let Some(width) = marker_width(&line[start..]) {
            let body = &line[start..];
            start +=
                width + body[width..].len() - body[width..].trim_start_matches([' ', '\t']).len();
        }
        let body = &line[start..];
        match (code, fence(body)) {
            (None, Some(open)) => code = Some(open),
            (Some((mark, len)), Some((close, closing)))
                if close == mark
                    && closing >= len
                    && body[closing..].trim_matches(MARKDOWN_SPACE).is_empty() =>
            {
                code = None;
            }
            (Some(_), _) => {}
            // An indented heading may be in a list item's content; an
            // indented code line that reads like one is protected too.
            (None, None) => {
                if let Some((open, close)) = atx_heading(body) {
                    let at = base + start;
                    markers.push(at + open.start..at + open.end);
                    markers.extend(close.map(|c| at + c.start..at + c.end));
                }
            }
        }
        base += line.len();
    }
    markers
}
/// The `parts` of each [`html_tag`] in `source`, in order.
fn html_tags(source: &str) -> Vec<Vec<Range<usize>>> {
    let targets = crate::view::link_destinations(source);
    let mut tags = Vec::new();
    let mut at = 0;
    while let Some(offset) = source[at..].find('<') {
        let open = at + offset;
        let mut parts = Vec::new();
        // A target in angle brackets is no tag ("](<Ann Lee.png>)").
        let target = targets.binary_search_by_key(&open, |t| t.start).is_ok();
        match html_tag(source.as_bytes(), open, &mut parts) {
            Some(end) if !target => {
                tags.push(parts);
                at = end;
            }
            _ => at = open + 1,
        }
    }
    tags
}
/// Where `source` has the name of a tag or an attribute that HTML defines, in
/// order: the "nav" of "<nav>" is no Nav Singh. Only as it is mostly written:
/// "<Nav>" may be a name in angle brackets, and so may "<nav-bar>". Of
/// "data-ann" only the "data" is HTML's.
pub(super) fn html_names(source: &str) -> Vec<Range<usize>> {
    let mut names = Vec::new();
    for parts in html_tags(source) {
        for (k, part) in parts.into_iter().enumerate() {
            let name = &source[part.clone()];
            let prefix = name.split_once('-').map(|(own, _)| own);
            match prefix {
                Some(own @ ("data" | "aria")) if k > 0 => {
                    names.push(part.start..part.start + own.len());
                }
                _ if k == 0 && ELEMENTS.contains(&name) => names.push(part),
                _ if k > 0 && ATTRIBUTES.contains(&name) => names.push(part),
                _ => {}
            }
        }
    }
    names
}
/// The elements of the HTML standard, from its index
/// (<https://html.spec.whatwg.org/multipage/indices.html>, 2027-01-01) and its
/// list of obsolete features (<https://html.spec.whatwg.org/multipage/obsolete.html>).
#[rustfmt::skip]
const ELEMENTS: &[&str] = &[
    "a", "abbr", "acronym", "address", "applet", "area", "article", "aside", "audio", "b",
    "base", "basefont", "bdi", "bdo", "bgsound", "big", "blink", "blockquote", "body", "br",
    "button", "canvas", "caption", "center", "cite", "code", "col", "colgroup", "data",
    "datalist", "dd", "del", "details", "dfn", "dialog", "dir", "div", "dl", "dt", "em",
    "embed", "fieldset", "figcaption", "figure", "font", "footer", "form", "frame", "frameset",
    "h1", "h2", "h3", "h4", "h5", "h6", "head", "header", "hgroup", "hr", "html", "i",
    "iframe", "img", "input", "ins", "isindex", "kbd", "keygen", "label", "legend", "li",
    "link", "listing", "main", "map", "mark", "marquee", "math", "menu", "menuitem", "meta",
    "meter", "multicol", "nav", "nextid", "nobr", "noembed", "noframes", "noscript", "object",
    "ol", "optgroup", "option", "output", "p", "param", "picture", "plaintext", "pre",
    "progress", "q", "rb", "rp", "rt", "rtc", "ruby", "s", "samp", "script", "search",
    "section", "select", "selectedcontent", "slot", "small", "source", "spacer", "span",
    "strike", "strong", "style", "sub", "summary", "sup", "svg", "table", "tbody", "td",
    "template", "textarea", "tfoot", "th", "thead", "time", "title", "tr", "track", "tt", "u",
    "ul", "var", "video", "wbr", "xmp",
];
/// The attributes from the same two lists, but for those of events ("onclick").
#[rustfmt::skip]
const ATTRIBUTES: &[&str] = &[
    "abbr", "accept", "accept-charset", "accesskey", "action", "align", "alink", "allow",
    "allowfullscreen", "allowtransparency", "alpha", "alt", "archive", "as", "async",
    "autocapitalize", "autocomplete", "autocorrect", "autofocus", "autoplay", "axis",
    "background", "bgcolor", "blocking", "border", "bordercolor", "bottommargin",
    "cellpadding", "cellspacing", "char", "charoff", "charset", "checked", "cite", "class",
    "classid", "clear", "closedby", "code", "codebase", "codetype", "color", "colorspace",
    "cols", "colspan", "command", "commandfor", "compact", "content", "contenteditable",
    "contextmenu", "controls", "coords", "crossorigin", "customelementregistry", "data",
    "datafld", "dataformatas", "datapagesize", "datasrc", "datetime", "declare", "decoding",
    "default", "defer", "dir", "dirname", "disabled", "download", "draggable", "dropzone",
    "enctype", "enterkeyhint", "event", "fetchpriority", "for", "form", "formaction",
    "formenctype", "formmethod", "formnovalidate", "formtarget", "frame", "frameborder",
    "framespacing", "headers", "headingoffset", "headingreset", "height", "hidden", "high",
    "href", "hreflang", "hspace", "http-equiv", "id", "imagesizes", "imagesrcset", "inert",
    "inputmode", "integrity", "is", "ismap", "itemid", "itemprop", "itemref", "itemscope",
    "itemtype", "kind", "label", "lang", "language", "leftmargin", "link", "list", "loading",
    "longdesc", "loop", "low", "lowsrc", "manifest", "marginheight", "marginwidth", "max",
    "maxlength", "media", "method", "methods", "min", "minlength", "multiple", "muted", "name",
    "nohref", "nomodule", "nonce", "noshade", "novalidate", "nowrap", "open", "optimum",
    "pattern", "ping", "placeholder", "playsinline", "popover", "popovertarget",
    "popovertargetaction", "poster", "preload", "profile", "readonly", "referrerpolicy", "rel",
    "required", "rev", "reversed", "rightmargin", "rows", "rowspan", "rules", "sandbox",
    "scheme", "scope", "scrolling", "selected", "shadowrootclonable",
    "shadowrootcustomelementregistry", "shadowrootdelegatesfocus", "shadowrootmode",
    "shadowrootserializable", "shadowrootslotassignment", "shape", "size", "sizes", "slot",
    "span", "spellcheck", "src", "srcdoc", "srclang", "srcset", "standby", "start", "step",
    "style", "summary", "switch", "tabindex", "target", "text", "title", "topmargin",
    "translate", "type", "typemustmatch", "urn", "usemap", "valign", "value", "version",
    "vlink", "vspace", "width", "wrap", "writingsuggestions",
];
/// The end of the HTML tag that starts at `open`, if a whole one does, as
/// CommonMark reads raw HTML: an open tag (`<name attr="v" flag />`) or a
/// closing tag (`</name>`). Its name, attribute names and value quotes go
/// to `parts`; values are text.
pub(super) fn html_tag(bytes: &[u8], open: usize, parts: &mut Vec<Range<usize>>) -> Option<usize> {
    let space = |byte: &u8| matches!(byte, b' ' | b'\t' | b'\n' | b'\r');
    let skip = |mut i: usize| {
        while bytes.get(i).is_some_and(space) {
            i += 1;
        }
        i
    };
    let mut i = open + 1;
    let closing = bytes.get(i) == Some(&b'/');
    if closing {
        i += 1;
    }
    let name = i;
    if !bytes.get(i).is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    while bytes
        .get(i)
        .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'-')
    {
        i += 1;
    }
    parts.push(name..i);
    if closing {
        i = skip(i);
        return (bytes.get(i) == Some(&b'>')).then_some(i + 1);
    }
    loop {
        let after = skip(i);
        match bytes.get(after) {
            Some(b'>') => return Some(after + 1),
            Some(b'/') => return (bytes.get(after + 1) == Some(&b'>')).then_some(after + 2),
            _ if after == i => return None,
            _ => i = after,
        }
        // An attribute: its name, then an optional value.
        let name = i;
        if !bytes
            .get(i)
            .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'_' | b':'))
        {
            return None;
        }
        while bytes
            .get(i)
            .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-'))
        {
            i += 1;
        }
        parts.push(name..i);
        let equals = skip(i);
        if bytes.get(equals) != Some(&b'=') {
            continue;
        }
        i = skip(equals + 1);
        match *bytes.get(i)? {
            quote @ (b'\'' | b'"') => {
                let close = i + 1 + bytes[i + 1..].iter().position(|b| *b == quote)?;
                parts.push(i..i + 1);
                parts.push(close..close + 1);
                i = close + 1;
            }
            _ => {
                let value = i;
                while bytes
                    .get(i)
                    .is_some_and(|b| !space(b) && !b"\"'=<>`".contains(b))
                {
                    i += 1;
                }
                if i == value {
                    return None;
                }
            }
        }
    }
}
/// The HTML line breaks (`<br>`) inside `range` of `source`, with value
/// text on both sides: a value over the lines of a table cell ("27 Wisp
/// Lane<br>Norwich NR2 8ZZ").
pub(super) fn line_breaks_in(source: &str, range: &Range<usize>) -> Vec<Range<usize>> {
    let mut breaks = Vec::new();
    let mut at = range.start;
    while let Some(offset) = source[at..range.end].find('<') {
        let open = at + offset;
        match crate::view::line_break_tag(&source[open..range.end]) {
            Some(len) => {
                if open > range.start && open + len < range.end {
                    breaks.push(open..open + len);
                }
                at = open + len;
            }
            None => at = open + 1,
        }
    }
    breaks
}
/// Rewrites allowed only wholly inside a detected value. A tag pair is
/// indivisible: a partial superscript/subscript stays protected syntax.
fn markup_in(
    source: &str,
    markup: &[InlineMarkup],
    range: &Range<usize>,
) -> Vec<(Range<usize>, String)> {
    if !source[range.clone()].contains(['*', '_', '<']) {
        return Vec::new();
    }
    let first = markup.partition_point(|m| m.range.start < range.start);
    let mut edits: Vec<_> = markup[first..]
        .iter()
        .take_while(|m| m.range.start < range.end)
        .filter(|m| m.range.end <= range.end)
        // A script pair may be the value's edge. An emphasis join needs
        // value text on both sides, so it cannot consume a neighbour's run.
        .filter(|m| m.inner.is_some() || (range.start < m.range.start && m.range.end < range.end))
        .flat_map(|m| m.edits.iter().cloned())
        .collect();
    edits.sort_by_key(|(r, _)| r.start);
    edits
}

/// Syntax that detection reads as text inside this value: line breaks,
/// emphasis joins and paired superscript/subscript tags.
pub(super) fn value_syntax_in(
    source: &str,
    markup: &[InlineMarkup],
    range: &Range<usize>,
) -> Vec<Range<usize>> {
    let mut parts = line_breaks_in(source, range);
    parts.extend(markup_in(source, markup, range).into_iter().map(|(r, _)| r));
    parts.sort_by_key(|r| r.start);
    parts
}

/// Whether `range` crosses protected syntax, allowing the formatting
/// detection reads as text wholly inside the value.
pub(super) fn crosses_syntax(
    protected: &[Range<usize>],
    markup: &[InlineMarkup],
    source: &str,
    range: &Range<usize>,
) -> bool {
    let first = protected.partition_point(|r| r.end <= range.start);
    let breaks = value_syntax_in(source, markup, range);
    protected[first..]
        .iter()
        .take_while(|r| r.start < range.end)
        .any(|r| !breaks.iter().any(|b| b.start <= r.start && r.end <= b.end))
}
/// Characters that only matter as Markdown structure: escapes, emphasis
/// delimiters, heading marks, line breaks and HTML. A span containing them
/// is checked structurally: a soft line break inside a paragraph is text.
const DELIMITERS: &[char] = &['\\', '*', '_', '~', '#', '\n', '\r', '<'];
/// Whether replacing `range` with a plain token leaves the Markdown structure
/// of its block unchanged: escaped (`\_`) or literal (`____`) delimiters are
/// text, while a span that opens or closes emphasis, or splits an escape, is not.
pub(super) fn plain_text_span(
    structure: &Structure<'_>,
    markup: &[InlineMarkup],
    range: Range<usize>,
) -> bool {
    let value = &structure.source()[range.clone()];
    if !value.contains(DELIMITERS) {
        return true;
    }
    // An email address's rendered text is the address even where its own
    // underscores read as emphasis ("__init__@…" shows **init**@…, #746):
    // emphasis wholly inside it is its text. Emphasis around it stays.
    let inside = match value.contains(['@', '＠']) && !value.contains(char::is_whitespace) {
        true => Inside::Emphasis,
        false => Inside::Syntax,
    };
    structure.takes(&range, inside, markup)
}
/// What [`DELIMITERS`] leaves out that formatting inside a value may hold.
const MARKS: &[char] = &['[', ']', '`', '=', '|'];
/// Whether `range` holds formatting of its own, and an alias in its place
/// leaves valid Markdown: each piece of formatting it touches is wholly inside it,
/// and the rest of its block stays as it was. Line breaks, links and code
/// marks inside it are its own.
pub(super) fn whole_formatting(structure: &Structure<'_>, range: Range<usize>) -> bool {
    let source = structure.source();
    let value = &source[range.clone()];
    if value.len() > 1024 || !value.chars().any(char::is_alphanumeric) {
        return false;
    }
    if !value.contains(DELIMITERS) && !value.contains(MARKS) {
        return false;
    }
    // What is around all of it isn't its own: "[Ann](url)" is Ann in a link.
    if structure.is_one_piece(&range) {
        return false;
    }
    // Marks and tags Markdown takes for text or lone nodes.
    let mut open: Vec<String> = Vec::new();
    let mut at = 0;
    while let Some(offset) = value[at..].find('<') {
        let start = at + offset;
        at = start + 1;
        let mut parts = Vec::new();
        let Some(end) = html_tag(value.as_bytes(), start, &mut parts) else {
            continue;
        };
        at = end;
        let name = value[parts[0].clone()].to_ascii_lowercase();
        if matches!(name.as_str(), "br" | "wbr" | "img" | "hr") || value[..end].ends_with("/>") {
            continue;
        }
        if !value[start..].starts_with("</") {
            open.push(name);
        } else if open.pop() != Some(name) {
            return false;
        }
    }
    // A link cut in two can parse as before, its target read as an address.
    let mut depth = 0i32;
    let mut escaped = false;
    for c in value.chars() {
        match c {
            _ if escaped => {}
            '[' => depth += 1,
            ']' if depth == 0 => return false,
            ']' => depth -= 1,
            _ => {}
        }
        escaped = c == '\\' && !escaped;
    }
    let target = value.ends_with(']') && source[range.end..].starts_with(['(', '[']);
    open.is_empty()
        && depth == 0
        && !target
        && value.matches("==").count().is_multiple_of(2)
        && structure.takes(&range, Inside::Own, &[])
}
/// Whether the user can mark `range` by hand.
pub(super) fn takes_mark(
    protected: &[Range<usize>],
    markup: &[InlineMarkup],
    structure: &Structure<'_>,
    range: &Range<usize>,
) -> bool {
    let value = &structure.source()[range.clone()];
    let first = protected.partition_point(|r| r.end <= range.start);
    super::marked_span(value)
        && !(protected.get(first)).is_some_and(|r| r.start < range.end)
        && plain_text_span(structure, markup, range.clone())
        || !value.contains(['|', '$']) && whole_formatting(structure, range.clone())
}
/// Whether an alias can take the place of a known wording at `range`: as
/// text, formatting joins included, or with its own formatting whole.
pub(super) fn takes_alias(
    protected: &[Range<usize>],
    markup: &[InlineMarkup],
    structure: &Structure<'_>,
    range: &Range<usize>,
) -> bool {
    let source = structure.source();
    let value = &source[range.clone()];
    // A lone "=" is an address's own ("?a=1").
    let marked = value.contains(['[', ']', '`', '|']) || value.contains("==");
    !marked
        && !crosses_syntax(protected, markup, source, range)
        && plain_text_span(structure, markup, range.clone())
        || whole_formatting(structure, range.clone())
}
/// `range` widened over each piece of formatting and each of `folds`, the
/// line breaks inside its paragraph, that it cuts into.
pub(super) fn around_formatting(
    structure: &Structure<'_>,
    range: Range<usize>,
    folds: &[Range<usize>],
) -> Range<usize> {
    let mut wide = range;
    for fold in folds {
        if fold.start < wide.start && wide.start < fold.end {
            wide.start = fold.start;
        }
        if fold.start < wide.end && wide.end < fold.end {
            wide.end = fold.end;
        }
    }
    structure.around(wide)
}
