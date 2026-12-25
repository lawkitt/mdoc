//! Holds the reader against a real parser, which may read no user's text in
//! the app: it panics on some.
use super::*;
use crate::{Category, reading::Reading, wordings::whole_wordings};
use markdown::{ParseOptions, mdast::Node, to_mdast};
use std::{panic::catch_unwind, time::Instant};

/// What stands around `range` in `text`, as the parser reads it: each piece
/// that isn't text or wholly inside it, and where it is once `range` is
/// `len` long. `None` where the parser panics.
fn around(text: &str, range: &Range<usize>, len: usize) -> Option<Vec<String>> {
    let tree = catch_unwind(|| to_mdast(text, &ParseOptions::gfm()).unwrap()).ok()?;
    let moved = |at: usize| match at >= range.end {
        true => at + len - range.len(),
        false => at,
    };
    let mut found = Vec::new();
    let mut nodes = vec![&tree];
    while let Some(node) = nodes.pop() {
        nodes.extend(node.children().into_iter().flatten());
        let at = node.position().unwrap();
        let at = at.start.offset..at.end.offset;
        // A web address is a link written as its own text.
        let address = matches!(node, Node::Link(_)) && !text[at.clone()].starts_with(['[', '<']);
        if !matches!(node, Node::Text(_)) && !address && !(holds(range, &at) && at != *range) {
            let kind = format!("{node:?}");
            let kind = kind.split([' ', '{']).next().unwrap_or_default();
            found.push(format!("{kind} {:?}", moved(at.start)..moved(at.end)));
        }
    }
    found.sort();
    Some(found)
}

/// Wherever an alias may stand, everything around it stays what it was.
#[test]
fn an_alias_leaves_what_is_around_it_as_it_was() {
    const PARTS: [&str; 44] = [
        "Elm",
        "Row",
        "LLP",
        "Elm",
        "Row",
        "LLP",
        " ",
        " ",
        " ",
        " ",
        "**",
        "*",
        "_",
        "__",
        "~~",
        "`",
        "[",
        "](x)",
        "](x_y_z)",
        "![",
        "]",
        "<b>",
        "</b>",
        "<br>",
        "<",
        ">",
        "\\",
        ",",
        ".",
        "(",
        ")",
        "\n",
        "\n- ",
        "\n1. ",
        "\n> ",
        "\n# ",
        "\n\n",
        "\n| ",
        " | ",
        "\n| --- | --- |\n",
        "```",
        "&amp;",
        "  \n",
        "<!-- c -->",
    ];
    let mut seed = 2024u64;
    let mut next = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    let (mut taken, mut wrong) = (0, Vec::new());
    for _ in 0..30_000 {
        let mut text = String::new();
        let mut words = Vec::new();
        for _ in 0..4 + next(9) {
            let part = PARTS[next(PARTS.len())];
            if part.starts_with(char::is_alphabetic) {
                words.push(text.len()..text.len() + part.len());
            }
            text.push_str(part);
        }
        // The parser takes a line of a list that starts with "<Elm" out of it.
        let odd = text.lines().any(|line| line.trim_start().starts_with("<"));
        if words.is_empty() || odd {
            continue;
        }
        let first = next(words.len());
        let found = words[first].start..words[first + next(words.len() - first)].end;
        let reading = Reading::of(&text);
        if !crate::exact_boundary(&text, &found, &text[found.clone()])
            || crate::view::wording(&text[found.clone()]).contains('\n')
        {
            continue;
        }
        let Some(range) = reading.replaceable(&text, &found) else {
            continue;
        };
        let hidden = format!("{}X_1{}", &text[..range.start], &text[range.end..]);
        let alias = range.start..range.start + 3;
        let (before, after) = (around(&text, &range, 3), around(&hidden, &alias, 3));
        if let (Some(before), Some(after)) = (before, after) {
            taken += 1;
            if before != after {
                wrong.push(format!(
                    "{:?} in {text:?}\n  {before:?}\n  {after:?}",
                    &text[range]
                ));
            }
        }
    }
    assert!(taken > 10_000, "{taken}");
    assert!(
        wrong.is_empty(),
        "{} of {taken}:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// A wording is read without its formatting, and with each mark that is none.
#[test]
fn a_mark_that_is_no_formatting_stays_in_a_wording() {
    for (written, read) in [
        // "_" inside a word.
        ("Elm_Row_LLP", "Elm_Row_LLP"),
        // One half in a link, the other out of it.
        ("Elm [*Row](x)* LLP", "Elm *Row* LLP"),
        // Two runs whose lengths add up to three.
        ("*Elm**Row LLP*", "Elm**Row LLP"),
        // An escaped one.
        ("*Elm\\* Row LLP*", "Elm* Row LLP"),
    ] {
        assert_eq!(view::wording(written), read);
    }
}

/// Where the text around a value would no longer be what it is, no alias
/// takes its place, as the parser confirms.
#[test]
fn no_alias_stands_where_it_changes_the_text_around_it() {
    for (text, value) in [
        // The "**" after a full stop closes nothing; after a letter it would.
        ("**Elm Row Ltd.**now", "Elm Row Ltd."),
        // Part of a table whose header is not read as one.
        (
            "<b>Elm</b> | Row\n|---|---|\nLLP | a",
            "Row\n|---|---|\nLLP",
        ),
        // One bracket of a link's target, and the end of one in "<...>".
        ("[a](b(Elm)Row)", "Elm)Row"),
        ("[a](<Elm> \"Row LLP\")", "Elm> \"Row LLP"),
    ] {
        let start = text.find(value).unwrap();
        let at = start..start + value.len();
        let hidden = format!("{}X_1{}", &text[..at.start], &text[at.end..]);
        assert_ne!(
            around(text, &at, 3).unwrap(),
            around(&hidden, &(at.start..at.start + 3), 3).unwrap(),
            "{text:?}: it changes nothing"
        );
        assert!(
            !Structure::new(text).takes(&at, Inside::Own, &[]),
            "{text:?}"
        );
    }
    // Half a quote's line break: its ">" would be left as text.
    let text = "> Paid by Elm\n> Row LLP.";
    assert!(!Structure::new(text).takes(&(10..14), Inside::Own, &[]));
}

/// `text` with an alias at each "Elm Row LLP", and how many there are.
fn elm(text: &str) -> (usize, String) {
    let reading = Reading::of(text);
    let name = std::iter::once((0, "Elm Row LLP", Category::Organization));
    let found = whole_wordings(&reading, text, name).into_iter();
    let mut places: Vec<_> = found
        .filter_map(|(at, _)| reading.replaceable(text, &at))
        .collect();
    places.sort_by_key(|at| at.start);
    places.dedup();
    let mut hidden = text.to_owned();
    for at in places.iter().rev() {
        hidden.replace_range(at.clone(), "ORG_1");
    }
    (places.len(), hidden)
}

/// Texts with these names in them made the parser panic (#2024).
#[test]
fn no_text_stops_the_reading() {
    for (text, hidden) in [
        ("- Elm **Row** LLP\n- ```\n1. x", "- ORG_1\n- ```\n1. x"),
        (
            "| Fee | Term |\n| --- | --- |\n| 100 | late |\n> <Late fee. **Elm** Row LLP pays",
            "| Fee | Term |\n| --- | --- |\n| 100 | late |\n> <Late fee. ORG_1 pays",
        ),
    ] {
        assert_eq!(elm(text), (1, hidden.to_owned()));
    }
}

/// Each place asks about a text read once, not read again for it.
#[test]
fn many_names_in_one_block_cost_no_more_each() {
    let table = "| Payer | Paid |\n| --- | --- |\n".to_string();
    let text = table + &"| **Elm** Row LLP | paid 100 |\n".repeat(4_000);
    let started = Instant::now();
    assert_eq!(elm(&text).0, 4_000);
    // Under 0.2 s in a debug build; read again for each, over an hour.
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

/// Nor does a long run of a mark that is no formatting, nor how far a name's
/// handles reach in a long paragraph.
#[test]
fn a_long_text_is_not_read_again_for_each_of_its_marks() {
    let started = Instant::now();
    for text in [
        "=".repeat(400_000),
        "a_".repeat(200_000) + &"_".repeat(200_000) + "a",
    ] {
        Reading::of(&text);
    }
    let text = "Dee **and** ".repeat(20_000);
    let structure = Structure::new(&text);
    for at in (0..text.len()).step_by(120) {
        assert_eq!(structure.around(at..at + 6), at..at + 11);
    }
    // Under 1 s in a debug build; before, over a minute.
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

/// One piece widened over may cut into the next: the emphasis between two
/// addresses that run together takes both.
#[test]
fn a_piece_widened_over_takes_the_next_with_it() {
    let text = "a_b@x.invalid__a_b@x.invalid[";
    let whole = 0..text.len() - 1;
    assert_eq!(Structure::new(text).around(3..11), whole);
}
