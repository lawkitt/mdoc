//! Holds the reader against a real parser, which may read no user's text in
//! the app: it panics on some.
use super::*;
use crate::{Category, reading::Reading, restore::RestoreMap};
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
            || reading.words(&text, &found).contains('\n')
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

fn elm() -> RestoreMap {
    let name = crate::tests::view("ORG_1", Category::Organization, &["Elm Row LLP"]);
    RestoreMap::from_names(vec![name])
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
        assert_eq!(elm().unmarked_places(text, &[]).len(), 1, "{text:?}");
        assert_eq!(elm().pseudonymize(text).0, hidden);
    }
}

/// Each place asks about a text read once, not read again for it.
#[test]
fn many_names_in_one_block_cost_no_more_each() {
    let table = "| Payer | Paid |\n| --- | --- |\n".to_string();
    let text = table + &"| **Elm** Row LLP | paid 100 |\n".repeat(4_000);
    let started = Instant::now();
    assert_eq!(elm().unmarked_places(&text, &[]).len(), 4_000);
    // Under 0.2 s in a debug build; read again for each, over an hour.
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}
