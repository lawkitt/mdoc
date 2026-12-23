//! Where a wording ends in the letters around it (#2082,
//! docs/specs/names-edges.md).
use regex::RegexSet;
use std::sync::LazyLock;

/// Whether `left` and `right`, side by side in a text, are of one word.
/// Letters of two scripts never are ("Tanaka|は"), nor are two of a script
/// that writes no space between words, or puts endings right after one
/// ("王小明|签署", "김철수|은"), nor such a letter and a digit. A vowel sign
/// is of the letter before it ("นก" is no word of "นการ").
pub(crate) fn joined(left: char, right: char) -> bool {
    if !left.is_alphanumeric() || !right.is_alphanumeric() {
        return false;
    }
    if sign(right) {
        return true;
    }
    let latin = |c: char| matches!(c, '\0'..='\u{7f}' | '\u{c0}'..='\u{24f}');
    let cyrillic = |c: char| matches!(c, '\u{400}'..='\u{52f}');
    if latin(left) && latin(right) || cyrillic(left) && cyrillic(right) {
        return true;
    }
    match (Script::of(left), Script::of(right)) {
        (Script::Digit, Script::Letter(i)) | (Script::Letter(i), Script::Digit) => i > KATAKANA,
        (Script::Letter(a), Script::Letter(b)) => {
            a == b && (a >= KATAKANA || unicode_normalization::char::is_combining_mark(right))
        }
        _ => true,
    }
}

/// Whether `a` and `b` are letters of one script that writes no space
/// between words, or puts endings right after one.
pub(crate) fn one_unspaced(a: char, b: char) -> bool {
    a.is_alphanumeric()
        && b.is_alphanumeric()
        && match (Script::of(a), Script::of(b)) {
            (Script::Letter(a), Script::Letter(b)) => a == b && a < KATAKANA,
            _ => false,
        }
}

/// A Thai or Lao vowel written after its consonant, a letter to Unicode.
fn sign(c: char) -> bool {
    matches!(c, '\u{e30}'..='\u{e3a}' | '\u{e45}' | '\u{e4d}'
        | '\u{eb0}'..='\u{ebc}' | '\u{ecd}')
}

/// The scripts before it write no space between words, or an ending right
/// after one. A Katakana word is written with others side by side, but its
/// own letters are one word ("ジョン" is no word of "ジョンソン").
const KATAKANA: usize = 7;

enum Script {
    Digit,
    /// A letter of no one script ("µ").
    Shared,
    /// The script's place in [`Script::of`]'s list; past it, any other.
    Letter(usize),
}

impl Script {
    fn of(c: char) -> Self {
        static SCRIPTS: LazyLock<RegexSet> = LazyLock::new(|| {
            RegexSet::new([
                r"\p{Han}",
                r"\p{Hiragana}",
                r"\p{Hangul}",
                r"\p{Thai}",
                r"\p{Lao}",
                r"\p{Khmer}",
                r"\p{Myanmar}",
                r"\p{Katakana}",
                r"\p{Latin}",
                r"\p{Cyrillic}",
                r"\p{Greek}",
                r"\p{Arabic}",
                r"\p{Hebrew}",
                r"[\p{Common}\p{Inherited}]",
            ])
            .expect("known scripts")
        });
        if c.is_numeric() && !c.is_alphabetic() {
            return Self::Digit;
        }
        // Unicode gives it to both kana ("マネージャー|田中").
        if matches!(c, 'ー' | 'ｰ') {
            return Self::Letter(KATAKANA);
        }
        match SCRIPTS.matches(c.encode_utf8(&mut [0; 4])).iter().next() {
            Some(13) => Self::Shared,
            Some(script) => Self::Letter(script),
            None => Self::Letter(usize::MAX),
        }
    }
}
