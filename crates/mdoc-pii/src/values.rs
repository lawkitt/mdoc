//! Whether digits stand alone as a value, or are an amount or part of a longer
//! number.
use std::ops::Range;

/// Whether `range` stands alone as a value: not joined to a longer
/// identifier ("2-7316/2026") or a digit group ("14 632"), and not an amount
/// ("7316 рублей", "£7316"; the fixture guide never marks amounts). A case
/// number's repeats count only so: its digits elsewhere are other numbers.
pub(crate) fn whole_value(source: &str, range: &Range<usize>) -> bool {
    let value = &source[range.clone()];
    let mut back = source[..range.start].chars().rev();
    let (b1, b2) = (back.next(), back.next());
    let mut ahead = source[range.end..].chars();
    let (a1, a2) = (ahead.next(), ahead.next());
    let joined = |separator: Option<char>, next: Option<char>| {
        separator.is_some_and(|c| r"-/.:_\@".contains(c)) && next.is_some_and(char::is_alphanumeric)
    };
    // Only a bare number joins a digit group: "А99-9999-99/2031 01 марта"
    // is a case number and a date after it (issue #364).
    let number = value
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, ' ' | '\u{a0}' | '\u{202f}'));
    let grouped = |space: Option<char>, digit: Option<char>| {
        number
            && space.is_some_and(|c| matches!(c, ' ' | '\u{a0}' | '\u{202f}'))
            && digit.is_some_and(|c| c.is_ascii_digit())
    };
    if joined(b1, b2)
        || joined(a1, a2)
        || (value.starts_with(|c: char| c.is_ascii_digit()) && grouped(b1, b2))
        || (value.ends_with(|c: char| c.is_ascii_digit()) && grouped(a1, a2))
    {
        return false;
    }
    !amount(source, range)
}

/// Whether the number at `range` is an amount: "7316 рублей", "£7316".
pub(crate) fn amount(source: &str, range: &Range<usize>) -> bool {
    // Amounts' units and currencies, lowercase, as they start or end.
    const AFTER: [&str; 22] = [
        "руб",
        "₽",
        "коп",
        "долл",
        "евро",
        "тыс",
        "млн",
        "млрд",
        "%",
        "процент",
        "usd",
        "eur",
        "gbp",
        "rub",
        "$",
        "€",
        "£",
        "pound",
        "dollar",
        "euro",
        "percent",
        "per cent",
    ];
    const BEFORE: [&str; 8] = ["$", "€", "£", "₽", "usd", "eur", "gbp", "rub"];
    let near = |text: &str, from_start: bool| {
        let text = if from_start {
            &text[..text.floor_char_boundary(text.len().min(16))]
        } else {
            &text[text.floor_char_boundary(text.len().saturating_sub(16))..]
        };
        text.to_lowercase()
    };
    let after = near(source[range.end..].trim_start(), true);
    let before = near(source[..range.start].trim_end(), false);
    AFTER.iter().any(|unit| after.starts_with(unit))
        || BEFORE.iter().any(|unit| before.ends_with(unit))
}
