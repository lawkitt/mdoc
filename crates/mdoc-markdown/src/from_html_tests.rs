use super::{from_html, pasted_markdown};

fn md(html: &str) -> String {
    from_html(html).expect("text")
}

/// A real copy from the ChatGPT iOS app (2026-11-07), a review of mdoc's
/// fictional sample: the reason this module exists.
const CHATGPT: &str = include_str!("../fixtures/from_html/chatgpt-ios.html");
const CHATGPT_MD: &str = include_str!("../fixtures/from_html/chatgpt-ios.md");

#[test]
fn the_chatgpt_ios_copy_comes_back_as_markdown() {
    // A Windows checkout may give the file CRLF.
    let expected = CHATGPT_MD.replace("\r\n", "\n");
    assert_eq!(md(CHATGPT), expected.trim_end());
}

#[test]
fn every_alias_survives_unescaped() {
    for alias in [
        "ORG_3",
        "ORG_4",
        "ADDRESS_1",
        "ADDRESS_2",
        "PERSON_4",
        "PERSON_5",
    ] {
        assert_eq!(
            md(CHATGPT).matches(alias).count(),
            CHATGPT.matches(alias).count(),
            "{alias}"
        );
    }
    assert_eq!(
        md("<p>Paid by <b>PERSON_1</b> to ORG_2_a.</p>"),
        "Paid by **PERSON_1** to ORG_2_a."
    );
}

#[test]
fn nothing_is_lost_to_unknown_or_broken_markup() {
    assert_eq!(md("<custom>kept</custom>"), "kept");
    assert_eq!(md("plain <b>open"), "plain **open**");
    assert_eq!(md("</p></b>after"), "after");
    assert_eq!(
        md("<table>caption text<tr><td>a</td></tr></table>"),
        "caption text\n\n| a |\n| --- |"
    );
    assert_eq!(md("<td>stray</td>"), "stray");
    assert_eq!(md("<li>stray</li>"), "stray");
}

#[test]
fn deep_nesting_does_not_overflow() {
    let html = "<div><ul><li>".repeat(5000);
    assert!(from_html(&(html + "x")).is_some());
}

#[test]
fn nothing_to_read_gives_the_plain_text_or_nothing() {
    assert_eq!(pasted_markdown("<p></p>", Some("x")).as_deref(), Some("x"));
    assert_eq!(pasted_markdown("<p></p>", None), None);
}

#[test]
fn marks_never_split_an_alias() {
    assert_eq!(md("<p><b>ORG</b>_3 pays.</p>"), "ORG_3 pays.");
    assert_eq!(md("<p>ORG_<b>3</b> pays.</p>"), "ORG_3 pays.");
    assert_eq!(md("<p>O<i>RG_</i>3 pays.</p>"), "ORG_3 pays.");
    assert_eq!(md("<p><b>ORG</b><i>_3</i> pays.</p>"), "ORG_3 pays.");
    assert_eq!(
        md(r#"<p><a href="https://a.example">ORG</a>_3</p>"#),
        "ORG_3"
    );
    assert_eq!(md("<p><code>ORG</code>_3</p>"), "ORG_3");
    assert_eq!(
        md("<table><tr><td><b>PERSON</b>_12</td></tr></table>"),
        "| PERSON_12 |\n| --- |"
    );
    // A whole alias keeps its mark, and marks beside a space stay.
    assert_eq!(
        md("<p>By <b>ORG_3</b> and <i>PERSON_1</i>.</p>"),
        "By **ORG_3** and *PERSON_1*."
    );
    assert_eq!(md("<p><b>a</b> b</p>"), "**a** b");
}

#[test]
fn custom_aliases_stay_whole() {
    for alias in ["CLIENT__1", "A-B_C", "CASE_-_1", "X---Y__Z"] {
        assert_eq!(
            md(&format!("<h2>T</h2><p>Paid {alias} today</p>")),
            format!("## T\n\nPaid {alias} today")
        );
        assert_eq!(
            md(&format!("<p><b>{alias}</b></p>")),
            format!("**{alias}**")
        );
        assert_eq!(
            md(&format!("<table><tr><td>{alias}</td></tr></table>")),
            format!("| {alias} |\n| --- |")
        );
    }
    assert_eq!(md("<p><b>CLIENT</b>-1</p>"), "CLIENT-1");
}

/// Every word survives however the markup nests.
#[test]
fn no_text_is_lost_inside_any_markup() {
    for (open, close) in [
        (r#"<a href="https://example.com">"#, "</a>"),
        ("<b>", "</b>"),
        ("<i>", "</i>"),
        ("<code>", "</code>"),
        ("<h2>", "</h2>"),
        ("<pre>", "</pre>"),
        ("<blockquote>", "</blockquote>"),
        ("<ul><li>", "</li></ul>"),
        ("<table><tr><td>", "</td></tr></table>"),
        ("<div>", "</div>"),
    ] {
        for body in [
            "<p>ORG_3 owes</p>",
            "<ul><li>ORG_3 owes</li></ul>",
            "ORG_3 owes",
            "<div><p>ORG_3 owes</p></div>",
        ] {
            let html = format!("<p>before</p>{open}{body}{close}<p>after</p>");
            let markdown = md(&html);
            for word in ["before", "ORG_3", "owes", "after"] {
                assert!(markdown.contains(word), "{html} lost {word}: {markdown}");
            }
        }
    }
}

#[test]
fn links_keep_only_safe_targets() {
    assert_eq!(
        md(r#"<p><a href="https://example.com/a b">site</a></p>"#),
        "[site](https://example.com/a%20b)"
    );
    assert_eq!(
        md(r#"<p><a href="javascript:alert(1)">site</a></p>"#),
        "site"
    );
    assert_eq!(md("<p><a>site</a></p>"), "site");
}
