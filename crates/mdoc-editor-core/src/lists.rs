//! Numbered lists keep counting (#2274): what an action that adds, removes,
//! shifts or moves an item does to the numbers of the others.

use std::collections::HashMap;
use std::ops::Range;

use mdoc_markdown::lines::list_prefix;

use crate::blocks::BlockScan;
use crate::hidden::Edits;
use crate::{Edit, EditResult};

/// A numbered item.
struct Item {
    /// Its line's start, and the end of its marker.
    marker: Range<usize>,
    digits: Range<usize>,
    number: u32,
    /// The list it stands in, and how many are open above.
    list: usize,
    level: usize,
    /// An empty line parts it from what is above.
    apart: bool,
}

/// The numbered items of `source` in order. Empty lines don't end a list;
/// text at the margin, and an item of another kind, do.
fn items(source: &str) -> Vec<Item> {
    let scan = BlockScan::new(source);
    let blocks = scan.view();
    let mut items = Vec::new();
    // The open lists: indent, what follows the number, and which it is.
    let mut open: Vec<(usize, Option<u8>, usize)> = Vec::new();
    let (mut lists, mut start, mut apart) = (0, 0, false);
    for (row, line) in source.split('\n').enumerate() {
        let at = start;
        start += line.len() + 1;
        if line.trim().is_empty() {
            apart = true;
            continue;
        }
        let blank = std::mem::take(&mut apart);
        let literal =
            blocks.in_fence(row) || blocks.math_at(row).is_some() || blocks.row_in_table(row);
        let Some((len, indent, ordered, number)) = list_prefix(line).filter(|_| !literal) else {
            let ws = line.len() - line.trim_start().len();
            if !open.last().is_some_and(|(indent, ..)| ws > *indent) {
                open.clear();
            }
            continue;
        };
        let kind = ordered.then(|| line.as_bytes()[len - 2]);
        while open.last().is_some_and(|(other, ..)| *other > indent) {
            open.pop();
        }
        if (open.last()).is_none_or(|(other, was, _)| *other != indent || *was != kind) {
            open.retain(|(other, ..)| *other < indent);
            open.push((indent, kind, lists));
            lists += 1;
        }
        if ordered {
            items.push(Item {
                marker: at..at + len,
                digits: at + indent..at + len - 2,
                number,
                list: open[open.len() - 1].2,
                level: open.len() - 1,
                apart: blank,
            });
        }
    }
    items
}

/// A list as it was: its first number, its last so far, and whether it
/// counted without a gap.
struct Was {
    first: u32,
    last: u32,
    counted: bool,
}

/// The numbers to write in `after`, which a move of the lines `from` to the
/// lines `to` made of `before` ([`recount`]).
pub fn recount_moved(before: &str, after: &str, from: &Range<usize>, to: &Range<usize>) -> Edits {
    let (old, new) = (items(before), items(after));
    let outside = |items: &[Item], block: &Range<usize>| {
        (items.iter())
            .map(|item| !block.contains(&item.marker.start))
            .collect()
    };
    let theirs = (outside(&old, from), outside(&new, to));
    recount((&old, &new), &theirs, &[])
}

/// The numbers to write in the text that `edits` (sorted) make of `source`.
fn recount_edited(source: &str, edits: &[Edit]) -> Edits {
    let after = EditResult {
        edits: edits.to_vec(),
        selection: 0..0,
    }
    .apply(source);
    let mut moved = 0isize;
    let mut puts = Vec::new();
    for edit in edits {
        let start = edit.range.start.saturating_add_signed(moved);
        puts.push(start..start + edit.text.len());
        moved += edit.text.len() as isize - edit.range.len() as isize;
    }
    let begins = |text: &str, at: usize| at == 0 || text.as_bytes()[at - 1] == b'\n';
    // A line that begins right after an edit in both is as it was.
    let whole: Vec<bool> = (edits.iter().zip(&puts))
        .map(|(cut, put)| begins(source, cut.range.end) && begins(&after, put.end))
        .collect();
    let untouched = |items: &[Item], ranges: &[Range<usize>]| {
        (items.iter().map(|item| &item.marker))
            .map(|marker| {
                (ranges.iter().zip(&whole)).all(|(range, whole)| {
                    marker.end <= range.start
                        || marker.start > range.end
                        || marker.start == range.end && *whole
                })
            })
            .collect::<Vec<bool>>()
    };
    let cuts: Vec<Range<usize>> = edits.iter().map(|edit| edit.range.clone()).collect();
    let (old, new) = (items(source), items(&after));
    let theirs = (untouched(&old, &cuts), untouched(&new, &puts));
    recount((&old, &new), &theirs, &puts)
}

/// The numbers to write among the items `new`, which an action made of `old`:
/// a list that counted without a gap does so again, from its own first
/// number. One with a gap keeps its numbers, which are content. `theirs` says
/// of each item whether the action left it alone, and `puts` is what it wrote.
fn recount(
    (old, new): (&[Item], &[Item]),
    theirs: &(Vec<bool>, Vec<bool>),
    puts: &[Range<usize>],
) -> Edits {
    let kept = |flags: &[bool]| flags.iter().filter(|kept| **kept).count();
    if kept(&theirs.0) != kept(&theirs.1) {
        return Vec::new();
    }
    // What was there before: after an empty line, a number that doesn't
    // follow begins another list.
    let mut was: Vec<Was> = Vec::new();
    let mut open: HashMap<usize, usize> = HashMap::new();
    let mut from: Vec<usize> = Vec::new();
    for (item, kept) in old.iter().zip(&theirs.0) {
        let follows = |list: &Was| item.number == list.last.saturating_add(1);
        let known =
            (open.get(&item.list).copied()).filter(|list| !item.apart || follows(&was[*list]));
        let list = known.unwrap_or_else(|| {
            was.push(Was {
                first: item.number,
                last: item.number,
                counted: true,
            });
            open.insert(item.list, was.len() - 1);
            was.len() - 1
        });
        if known.is_some() {
            was[list].counted &= follows(&was[list]);
            was[list].last = item.number;
        }
        if *kept {
            from.push(list);
        }
    }
    let mut from = from.into_iter();
    let origins: Vec<Option<usize>> = (theirs.1.iter())
        .map(|kept| if *kept { from.next() } else { None })
        .collect();
    // The stretches of `after` that were one list, each with what the action
    // put among or after its items.
    let mut stretches: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut current: HashMap<usize, usize> = HashMap::new();
    let mut loose: HashMap<usize, Vec<usize>> = HashMap::new();
    for (index, (item, origin)) in new.iter().zip(&origins).enumerate() {
        let stretch = current.get(&item.list).copied();
        let same = stretch.filter(|s| origin.is_none_or(|origin| stretches[*s].0 == origin));
        match (same, origin) {
            (Some(stretch), _) => stretches[stretch].1.push(index),
            (None, Some(origin)) => {
                let mut rows = loose.remove(&item.list).unwrap_or_default();
                rows.push(index);
                stretches.push((*origin, rows));
                current.insert(item.list, stretches.len() - 1);
            }
            (None, None) => loose.entry(item.list).or_default().push(index),
        }
    }
    let mut next: HashMap<usize, u32> = HashMap::new();
    let mut edits: Edits = Vec::new();
    for (origin, rows) in stretches {
        let list = &was[origin];
        if !list.counted {
            continue;
        }
        // Under another item a list begins anew; at the margin, what parts
        // it now doesn't stop the count.
        let mut number = match new[rows[0]].level {
            0 => next.get(&origin).copied().unwrap_or(list.first),
            _ => list.first,
        };
        for row in rows {
            let item = &new[row];
            if item.number != number {
                edits.push((item.digits.clone(), number.to_string()));
            }
            number = number.saturating_add(1);
        }
        next.insert(origin, number);
    }
    // Rows shifted together into a list of their own, each written as its
    // first: they count on.
    for rows in loose.into_values() {
        let mut number = new[rows[0]].number;
        for row in &rows[1..] {
            let digits = &new[*row].digits;
            number = number.saturating_add(1);
            let written = |put: &Range<usize>| put.start <= digits.start && digits.end <= put.end;
            if !puts.iter().any(written) {
                break;
            }
            edits.push((digits.clone(), number.to_string()));
        }
    }
    edits.sort_by_key(|(range, _)| range.start);
    edits
}

/// As [`counted`], for a deletion: only with a line break goes an item.
pub(crate) fn counted_deletion(source: &str, result: EditResult) -> EditResult {
    let takes = |edit: &Edit| source[edit.range.clone()].contains('\n');
    match result.edits.iter().any(takes) {
        true => counted(source, result),
        false => result,
    }
}

/// `result`, which adds, takes or shifts items of `source`, with the numbers
/// it leaves to count again.
pub fn counted(source: &str, result: EditResult) -> EditResult {
    let numbers = recount_edited(source, &result.edits);
    with_numbers(result, &numbers)
}

/// `result` with `numbers` ([`recount_moved`]) as part of it: each an edit of its
/// own, or in the text that an edit writes. The caret stays at its place.
pub fn with_numbers(result: EditResult, numbers: &[(Range<usize>, String)]) -> EditResult {
    if numbers.is_empty() {
        return result;
    }
    // A number that is half the edit's: none counts.
    let mut moved = 0isize;
    for edit in &result.edits {
        let start = edit.range.start.saturating_add_signed(moved);
        let cut = |at: usize| (numbers.iter()).any(|(range, _)| range.start < at && at < range.end);
        if cut(start) || cut(start + edit.text.len()) {
            return result;
        }
        moved += edit.text.len() as isize - edit.range.len() as isize;
    }
    let EditResult { edits, selection } = result;
    let selection = past_numbers(selection.start, numbers)..past_numbers(selection.end, numbers);
    let mut numbers = numbers.iter().peekable();
    let mut all: Vec<Edit> = Vec::new();
    // How far the text after the edits so far has moved.
    let mut moved = 0isize;
    for mut edit in edits {
        let start = edit.range.start.saturating_add_signed(moved);
        let end = start + edit.text.len();
        while let Some((range, number)) = numbers.next_if(|(range, _)| range.end <= start) {
            all.push(back(range, number, moved));
        }
        let mut grown = 0isize;
        while let Some((range, number)) = numbers.next_if(|(range, _)| range.end <= end) {
            let at = |offset: usize| (offset - start).saturating_add_signed(grown);
            edit.text
                .replace_range(at(range.start)..at(range.end), number);
            grown += number.len() as isize - range.len() as isize;
        }
        moved += (end - start) as isize - edit.range.len() as isize;
        all.push(edit);
    }
    all.extend(numbers.map(|(range, number)| back(range, number, moved)));
    EditResult {
        edits: all,
        selection,
    }
}

/// `number` at `range`, read where the text had `moved`.
fn back(range: &Range<usize>, number: &str, moved: isize) -> Edit {
    let at = |offset: usize| offset.saturating_add_signed(-moved);
    Edit {
        range: at(range.start)..at(range.end),
        text: number.to_owned(),
    }
}

/// Where `offset` is once `numbers` are written.
pub fn past_numbers(offset: usize, numbers: &[(Range<usize>, String)]) -> usize {
    let above = numbers.iter().take_while(|(range, _)| range.end <= offset);
    above.fold(offset, |at, (range, number)| {
        at + number.len() - range.len()
    })
}

#[cfg(test)]
mod tests {
    use crate::EditResult;
    use crate::commands::{backspace, enter, indent, outdent};

    type Command = fn(&str, usize) -> EditResult;
    const RETURN: Command = |s, at| enter(s, at..at, true);
    const TAB: Command = |s, at| indent(s, at..at, true).unwrap();
    const BACK: Command = |s, at| outdent(s, at..at, true).unwrap();

    /// Backspace, from the first `|` to the second.
    const CUT: Command = |s, at| backspace(s, at..s.find("3.").unwrap(), true).unwrap();

    /// #2274: the list an action touched counts again, and no other. The
    /// caret, `|`, stays at its place in the text.
    #[test]
    fn a_touched_list_counts_again() {
        for (was, key, is) in [
            ("1. a|\n2. b\n3. c", RETURN, "1. a\n2. |\n3. b\n4. c"),
            // From its own first number, and past a longer one.
            ("8. a|\n9. b", RETURN, "8. a\n9. |\n10. b"),
            (
                "3) a|\n4) b\n\n1. c\n2. d",
                RETURN,
                "3) a\n4) |\n5) b\n\n1. c\n2. d",
            ),
            // With a gap, or over the end of the list: as it is written.
            ("1. a|\n2. b\n5. c", RETURN, "1. a\n2. |\n2. b\n5. c"),
            (
                "1. a|\n2. b\n\nOne\n\n1. c",
                RETURN,
                "1. a\n2. |\n3. b\n\nOne\n\n1. c",
            ),
            (
                "1. a|\n2. b\n\n1. c\n2. d",
                RETURN,
                "1. a\n2. |\n3. b\n\n1. c\n2. d",
            ),
            (
                "1. a|\n\n2. b\n\n3. c",
                RETURN,
                "1. a\n2. |\n\n3. b\n\n4. c",
            ),
            ("```\n1. a|\n2. b\n```", RETURN, "```\n1. a\n|\n2. b\n```"),
            // An empty item ends the list, and gives its number back.
            ("1. a\n2. |\n3. b", RETURN, "1. a\n\n|\n2. b"),
            // Sub-items count for themselves.
            (
                "1. a\n    1. b\n    2. c\n    3. |",
                BACK,
                "1. a\n    1. b\n    2. c\n2. |",
            ),
            (
                "1. a\n    1. b|\n    2. c\n2. d",
                RETURN,
                "1. a\n    1. b\n    2. |\n    3. c\n2. d",
            ),
            ("1. a\n2. b|\n3. c", TAB, "1. a\n    1. b|\n2. c"),
            (
                "1. a\n    1. b\n2. c|\n3. d",
                TAB,
                "1. a\n    1. b\n    2. c|\n2. d",
            ),
            (
                "1. a\n    1. b|\n    2. c\n2. d",
                BACK,
                "1. a\n2. b|\n    1. c\n3. d",
            ),
            (
                "1. a\n    1. b|\n    4. c\n2. d",
                BACK,
                "1. a\n2. b|\n    4. c\n3. d",
            ),
            ("1. a\n|2. b\n3. c\n4. d", CUT, "1. a\n|2. c\n3. d"),
            ("|1. a\n2. b\n3. c\n4. d", CUT, "|1. c\n2. d"),
            // What two numbers share says nothing of whose list is left.
            (
                "1. a\n\n|10. b\n11. c\n12. d",
                |s, at| backspace(s, at..s.find("11.").unwrap(), true).unwrap(),
                "1. a\n\n|10. c\n11. d",
            ),
            // Two halves of a number make one that is nobody's.
            ("1. a\n1|0. b\n23. c", CUT, "1. a\n1|3. c"),
        ] {
            let at = was.find('|').unwrap();
            let source = was.replace('|', "");
            let result = key(&source, at);
            let mut text = result.apply(&source);
            text.insert(result.selection.end, '|');
            assert_eq!(text, is, "{was:?}");
            // Beside the action's own edit, each number is one.
            let more = result.edits.iter().filter(|edit| edit.range.len() > 3);
            assert!(more.count() <= 1, "{was:?}");
        }
    }
}
