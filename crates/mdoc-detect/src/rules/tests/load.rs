//! Reading and checking the pack.
use super::*;
use crate::rules::alternation::{Alternation, Search};
use crate::rules::load::rust_classes;
use mdoc_pii::Recognizer;
use regex::Captures;

/// Callers in one process share an immutable, lazily built pack.
/// Nextest starts a process per test, so each test still pays for its first
/// use; repeated calls and worker threads in that test reuse the same pack.
#[test]
fn rule_pack_is_shared_across_calls_and_threads() {
    let start = std::sync::Barrier::new(4);
    let packs = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    let first: &'static Pack = pack();
                    assert!(std::ptr::eq(first, pack()));
                    first
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect::<Vec<_>>()
    });
    for shared in packs {
        assert!(std::ptr::eq(shared, pack()));
    }
}

#[test]
fn every_rule_file_loads_and_each_entry_is_commented() {
    for file in FILES {
        Pack::load(&[file]).unwrap_or_else(|problem| panic!("{problem}"));
        // Each entry and section opens under a comment saying what it is for.
        let lines: Vec<&str> = file.1.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            let opens = line.starts_with("[[")
                || ["never", "context", "shape", "span", "variants", "reference"]
                    .iter()
                    .any(|section| line.starts_with(&format!("{section} =")));
            if opens {
                assert!(
                    index > 0 && lines[index - 1].starts_with('#'),
                    "{}:{}: {line} needs a comment above it",
                    file.0,
                    index + 1
                );
            }
        }
    }
    let pack = pack();
    // Manual selections try dates before phones (2026-03-12 has eight
    // digits) and legal forms before name shapes ("Acme Ltd").
    let order: Vec<_> = pack.shapes.iter().map(|s| s.category).collect();
    let position = |category| order.iter().position(|&c| c == category).unwrap();
    assert!(position(Category::Date) < position(Category::Phone));
    assert!(position(Category::Organization) < position(Category::Person));
}

/// The pack's Unicode classes follow the compiler's tables, which can be
/// newer than `regex`'s: U+A7CE is uppercase and U+11DE0 a digit in
/// Unicode 17.
#[test]
fn letters_and_digits_mean_what_rust_says() {
    assert!('\u{A7CE}'.is_uppercase() && '\u{11DE0}'.is_numeric());
    let pack = pack();
    assert!(pack.identifying("\u{A7CE}a", Category::Person));
    assert_eq!(pack.guess("\u{A7CE}a"), Some(Category::Person));
    assert!(pack.identifying(&"\u{11DE0}".repeat(5), Category::Phone));
    for (name, predicate) in [
        (r"\p{Uppercase}", char::is_uppercase as fn(char) -> bool),
        (r"\p{Alphabetic}", char::is_alphabetic),
        (r"\p{N}", char::is_numeric),
    ] {
        let class = Regex::new(&format!("^{}$", rust_classes(name))).unwrap();
        for c in (0..=char::MAX as u32).filter_map(char::from_u32) {
            assert_eq!(
                class.is_match(c.encode_utf8(&mut [0; 4])),
                predicate(c),
                "{name} {c:?}"
            );
        }
    }
    // Shapes split words and trim with `\s`, as Rust does with
    // `split_whitespace` and `trim`.
    let space = Regex::new(r"^\s$").unwrap();
    for c in (0..=char::MAX as u32).filter_map(char::from_u32) {
        assert_eq!(
            space.is_match(c.encode_utf8(&mut [0; 4])),
            c.is_whitespace(),
            "{c:?}"
        );
    }
}

/// One pack holds both kinds of `span` entry: a pattern proposes whole
/// spans, an entry without one fixes model spans' boundaries, and
/// neither does the other's work.
#[test]
fn span_patterns_and_span_fixes_load_from_one_pack() {
    let pack = Pack::load(&[(
        "test.toml",
        "[[span]]\ncategory = \"ADDRESS\"\npattern = '{street}, {town}'\n\
         parts.street = '\\d+ \\p{Uppercase}\\p{Alphabetic}+ Road'\n\
         parts.town = '\\p{Uppercase}\\p{Alphabetic}+'\n\
         [[span]]\ncategory = \"ORG\"\nstrip_end = \".\"\n\
         [[span]]\ncategory = \"PERSON\"\ntrim = [\"ms\"]\n",
    )])
    .unwrap();
    let source = "Ms Bennett of Acme Ltd. lives at 41 Larch Road, Bristol.";
    let proposed: Vec<_> = pack
        .spans(source)
        .into_iter()
        .map(|d| (source[d.range].to_owned(), d.category, d.recognizer))
        .collect();
    assert_eq!(
        proposed,
        [(
            "41 Larch Road, Bristol".to_owned(),
            Category::Address,
            Recognizer::Span
        )]
    );
    let mut detections: Vec<Detection> = [
        ("Ms Bennett", Category::Person),
        ("Acme Ltd.", Category::Organization),
        ("Larch Road, Bristol.", Category::Address),
    ]
    .into_iter()
    .map(|(text, category)| {
        let start = source.find(text).unwrap();
        Detection {
            range: start..start + text.len(),
            category,
            score: 0.9,
            recognizer: Recognizer::Model,
        }
    })
    .collect();
    pack.fix_spans(source, &mdoc_pii::view::View::new(source), &mut detections);
    let fixed: Vec<_> = detections
        .iter()
        .map(|d| &source[d.range.clone()])
        .collect();
    assert_eq!(fixed, ["Bennett", "Acme Ltd", "Larch Road, Bristol."]);
}

#[test]
fn mistakes_in_a_rule_file_are_named() {
    for (source, problem) in [
        (
            "[[context]]\ncategory = \"DATE\"\nlabels = [\"birth date\"]\nafter = true\nline_start = true\nbetween = ' '\nvalue = '\\d{4}'",
            "no line_start or unless_after",
        ),
        (
            "[[context]]\ncategory = \"DATE\"\nlabels = [\"dob\"]\nonly_after = [\"his\"]\nbetween = ' '\nvalue = '\\d{4}'",
            "only a label after its value takes only_after",
        ),
        (
            "[[context]]\ncategory = \"DATE\"\nlabels = [\"dob\"]\nafter = true\nunless_before = 'x'\nbetween = ' '\nvalue = '\\d{4}'",
            "only a label before its value takes unless_before or unless_follow",
        ),
        (
            "[[context]]\ncategory = \"DATE\"\nlabels = [\"dob\"]\nafter = true\nbroken = true\nbetween = ' '\nvalue = '\\d{4}'",
            "only a label before its value takes broken",
        ),
        (
            "[[context]]\ncategory = \"DATE\"\nlabels = [\"Birth date\"]\nafter = true\nbetween = ' '\nvalue = '\\d{4}'",
            "after its value must be lowercase",
        ),
        (
            "[[context]]\ncategory = \"DATE\"\nlabels = [\"birth date\"]\nafter = true\nonly_after = [\"The\"]\nbetween = ' '\nvalue = '\\d{4}'",
            "is not one lowercase word or 's",
        ),
        (
            "[[context]]\ncategory = \"DATE\"\nlabels = [\"birth date\"]\nafter = true\nunless_slashed = true\nbetween = ' '\nvalue = '\\d{4}'",
            "only a label before its value takes unless_slashed",
        ),
        (
            "[[context]]\ncategory = \"DATE\"\nlabels = [\"birth date\"]\nafter = true\nglued = true\nbetween = ' '\nvalue = '\\d{4}'",
            "only a label before its value takes glued",
        ),
        (
            "[[never]]\nmatch = \"plural\"\nwords = [\"Ms\"]",
            "not lowercase",
        ),
        ("[[never]]\nmatch = \"stem\"\nwords = [\"истц\"]", "ending"),
        (
            "[[shape]]\ncategory = \"PERSON\"\nforbid_quotes = [\"«\"]",
            "not an opening and a closing quote",
        ),
        (
            "[[shape]]\ncategory = \"PERSON\"\nquotes_after = [\"повест\"]",
            "needs forbid_quotes",
        ),
        (
            "[[shape]]\ncategory = \"PERSON\"\nforbid_quotes = [\"«»\"]\nquotes_after = [\"Повест\"]",
            "lowercase stem",
        ),
        (
            "[[never]]\nmatch = \"whole\"\nwords = [\"the\", \"the\"]",
            "twice",
        ),
        (
            "[[never]]\nmatch = \"whole\"\nwords = [\"vice\"]\nphrase_only = true",
            "phrase_only needs unless_named alone",
        ),
        (
            "[[never]]\nmatch = \"whole\"\nwords = [\"vice\"]\nunless_named = true\nphrase_only = true\nperson_role = true",
            "phrase_only needs unless_named alone",
        ),
        (
            "[[never]]\nmatch = \"whole\"\nwords = [\"vice\"]\nunless_named = true\nphrase_only = true\nlast_word_of = [\"ORG\"]",
            "phrase_only needs unless_named alone",
        ),
        (
            "[[shape]]\ncategory = \"NAME\"\nrequire = ['x']",
            "unknown category",
        ),
        ("[[shape]]\ncategory = \"DATE\"\nguess = ['(']", "shape #1"),
        ("[[shape]]\ncategory = \"DATE\"", "no rules"),
        (
            "[[shape]]\ncategory = \"PERSON\"\nword = 'a'\n[[shape]]\ncategory = \"PERSON\"\nword = 'b'",
            "second word rule",
        ),
        (
            "[[shape]]\ncategory = \"ORG\"\nguess_words = [\"S.A.\"]",
            "one word",
        ),
        (
            "[[context]]\ncategory = \"DATE\"\nlabels = []\nbetween = ' '\nvalue = '\\d+'",
            "labels",
        ),
        (
            "[[context]]\ncategory = \"CASE\"\nlabels = [\"дело №\"]\nbetween = ' '\nvalue = '\\d+'",
            "start and end",
        ),
        (
            "[[context]]\ncategory = \"CASE\"\nlabels = [\"case\"]\nbetween = ' '\nvalue = '(\\d+)'",
            "capture",
        ),
        ("[[span]]\ncategory = \"PERSON\"", "trim"),
        (
            "[[span]]\ncategory = \"PERSON\"\ntrim = [\"Ms\"]",
            "not lowercase",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\ntrim_start = ['x*']",
            "empty prefix",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\ntrim_start = ['(']",
            "span #1",
        ),
        (
            "[[span]]\ncategory = \"ORG\"\nstrip_end = \"a.\"",
            "punctuation only",
        ),
        ("[[span]]\ncategory = \"ORG\"\nextend = ['(']", "span #1"),
        (
            "[[span]]\ncategory = \"ORG\"\nextend = ['(?P<lead>by )X Ltd']",
            "only a PERSON extend takes a `lead`",
        ),
        (
            "[[span]]\ncategory = \"TAX\"\nextend = ['X(?P<tail>,)']",
            "only a PERSON or ORG one a `tail`",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\nperson_after = [\"estate of\"]",
            "only an ORG fix takes person_after",
        ),
        (
            "[[span]]\ncategory = \"ORG\"\nperson_after = [\"Estate of\"]",
            "not lowercase",
        ),
        (
            "[[span]]\ncategory = \"ORG\"\nperson_nouns = [\"family\"]",
            "only a PERSON fix takes person_titles, person_lists or person_nouns",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\nperson_titles = [\"Senator\"]",
            "not lowercase",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\nextend = ['(?P<name>x)y']",
            "extend group \"name\" is not `lead` or `tail`",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\ntrim = [\"ms\"]\nunless_over = [\"part\"]",
            "unless_over needs extend",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\ntrim_start = ['(?P<name>Dr )x']",
            "is not `rest`",
        ),
        (
            "[[span]]\ncategory = \"BANK\"\nlist_letter = true",
            "only PERSON or ORG",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\nnested_quotes = ['ООО']",
            "only an ORG fix takes nested_quotes",
        ),
        (
            "[[span]]\ncategory = \"ORG\"\nnested_quotes = ['(?P<form>ООО)']",
            "nested_quotes takes no groups",
        ),
        (
            "[[span]]\ncategory = \"ORG\"\nnested_quotes = ['x?']",
            "nested_quotes matches an empty form",
        ),
        ("[[span]]\ncategory = \"ADDRESS\"", "pattern"),
        (
            "[[span]]\ncategory = \"PERSON\"\nsplit = '<'",
            "need a pattern",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\ntrim = [\"ms\"]\ngaps_only = true",
            "need a pattern",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\npattern = 'x'\nsplit = '<*'",
            "empty piece",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\npattern = 'x'\nunless_sentence = 'y?'",
            "every sentence",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\npattern = 'x'\nunless_match = 'y?'",
            "every match",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\npattern = 'x'\nline_length = [5, 4]",
            "line_length",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\npattern = 'x'\nline_length = [0, 4]",
            "least 1",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\npattern = 'x'\nskip = 'X*'",
            "every span",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\nskip = 'X'",
            "need a pattern",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\npattern = '(?P<mark>a)x'",
            "is not `lead` or `tail`",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\npattern = '(?P<marker>a)x'\nline_length = [1, 4]",
            "or a `mark`",
        ),
        (
            "[[span]]\ncategory = \"ADDRESS\"\npattern = '\\d+'\nparts = { street = 'x' }",
            "never used",
        ),
        (
            "[[span]]\ncategory = \"ADDRESS\"\npattern = ''",
            "empty span",
        ),
        (
            "[[span]]\ncategory = \"ADDRESS\"\npattern = 'x*'",
            "empty span",
        ),
        (
            "[[span]]\ncategory = \"ADDRESS\"\npattern = '(?P<city>\\w+), \\d+'",
            "is not `lead` or `tail`",
        ),
        (
            "[[span]]\ncategory = \"ADDRESS\"\npattern = '\\d+'\ntrim = [\"ms\"]",
            "takes no trim",
        ),
        (
            "[[span]]\ncategory = \"ORG\"\nstrip_end = \".\"\nparts = { street = 'x' }",
            "need a pattern",
        ),
        (
            "[[span]]\ncategory = \"ORG\"\nstrip_end = \".\"\nabsorbs = { ORG = '(?P<span>x)' }",
            "need a pattern",
        ),
        (
            "[[span]]\ncategory = \"ADDRESS\"\npattern = '\\d+'\nabsorbs = { ORG = 'x' }",
            "no `span` group",
        ),
        (
            "[[span]]\ncategory = \"ADDRESS\"\npattern = '\\d+'\nabsorbs = { NOPE = '(?P<span>x)' }",
            "span #1",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\nperson_before = [\"decl\"]",
            "only an ORG fix",
        ),
        (
            "[[span]]\ncategory = \"ORG\"\nperson_before = [\"Decl\"]",
            "not lowercase",
        ),
        (
            "[[span]]\ncategory = \"ORG\"\norg_before = [\"airlines\"]",
            "only a PERSON fix takes org_before",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\norg_after = [\"team  known as\"]",
            "not words single-spaced",
        ),
        (
            "[[span]]\ncategory = \"PERSON\"\norg_before = [\"Bank\"]",
            "not lowercase",
        ),
        (
            "[[reference]]\npattern = 'x*'",
            "reference #1: the pattern matches an empty span",
        ),
        (
            "[[reference]]\npattern = 'x'\ncategories = ['PERSON']",
            "categories needs when",
        ),
        (
            "[[reference]]\npattern = 'x'\nwhen = ['x']",
            "when needs categories",
        ),
        (
            "[[reference]]\npattern = 'x'\nwhen = ['x']\ncategories = ['PERSON']",
            "need a series group",
        ),
        (
            "[[reference]]\npattern = '(?P<series>C)'\nwhen = ['(?P<series>C)']\ncategories = ['NAME']",
            "unknown category",
        ),
        (
            "[[reference]]\npattern = '\\d+'\nparts = { code = 'x' }",
            "never used",
        ),
        (
            "[[reference]]\npattern = '(?P<code>x)'",
            "is not `lead`, `tail`, `docket` or a `party`",
        ),
        (
            "[[reference]]\npattern = 'x'\nroles = [\"plaintiff\"]",
            "only a cited case",
        ),
        (
            "[[reference]]\npattern = '(?P<party>x)'\nroles = [\"Plaintiff\"]",
            "not a lowercase word",
        ),
        (
            "[[reference]]\npattern = 'x'\nown_before = [\"this case\"]",
            "only a cited case",
        ),
        (
            "[[reference]]\npattern = ['(?P<party>x) v', 'y']",
            "all name a cited case's parties, or none does",
        ),
        ("[[reference]]\npattern = ['x']", "two at least"),
        (
            "[[reference]]\npattern = ['x', 'y']\nparts = { code = 'z' }",
            "never used",
        ),
        (
            "[[reference]]\npattern = ['(?P<series>C)', 'D']\nwhen = ['(?P<series>C)']\ncategories = ['PERSON']",
            "when takes one pattern",
        ),
        (
            "[[reference]]\npattern = '(?P<party>x)'\nown_before = [\"This case\"]",
            "not a lowercase word",
        ),
        ("[[variants]]\nname = \"Liz\"\nforms = [\"Liz\"]", "forms"),
        (
            "[[never]]\nmatch = \"whole\"\nwords = [\"a\"]\ntypo = 1",
            "typo",
        ),
        ("[[url]]", "needs zones or public domains"),
        ("[[url]]\nzones = [\"co.uk\"]", "is not a domain"),
        ("[[url]]\npublic = [\"Gov.ru\"]", "is not lowercase"),
        ("[[url]]\npublic = [\"gov\", \"gov\"]", "listed twice"),
        (
            "[[label]]\ncategory = \"NAME\"\nwords = [\"tel\"]",
            "unknown category",
        ),
        (
            "[[label]]\ncategory = \"PERSON\"\nwords = [\"mr\"]",
            "needs TAX, BANK, IDENTITY or PHONE",
        ),
        ("[[label]]\ncategory = \"PHONE\"\nwords = []", "needs words"),
        (
            "[[label]]\ncategory = \"PHONE\"\nwords = [\"Tel\"]",
            "needs lowercase words",
        ),
        (
            "[[label]]\ncategory = \"PHONE\"\nwords = [\"tel.\"]",
            "without dots",
        ),
        (
            "[[label]]\ncategory = \"PHONE\"\nwords = [\"\"]",
            "needs lowercase words",
        ),
        (
            "[[label]]\ncategory = \"IDENTITY\"\nwords = [\"серии\"]\nonly_after = [\"Паспорт\"]",
            "needs lowercase words",
        ),
        (
            "[[label]]\ncategory = \"PHONE\"\nwords = [\"fax\"]\n[[label]]\ncategory = \"BANK\"\nwords = [\"fax\"]",
            "label #2: \"fax\" is another category's label too",
        ),
        (
            "[[label]]\ncategory = \"PHONE\"\nwords = [\"tel\"]\nlabels = [\"x\"]",
            "unknown field",
        ),
        // #491: each role list counts its own entries.
        (
            "initials_after = ['истец']\ninitials_after_party = ['ответчик', '(?:)']",
            "test.toml: initials_after_party #2: matches no role",
        ),
        (
            "initials_after_citizen = ['(']",
            "initials_after_citizen #1",
        ),
        (
            "initials_companies = [\"Ооо\"]",
            "initials_companies needs words in capitals",
        ),
        (
            "initials_never = [\"\"]",
            "initials_never needs words in capitals",
        ),
    ] {
        let Err(error) = Pack::load(&[("test.toml", source)]) else {
            panic!("accepted {source:?}");
        };
        assert!(error.contains(problem), "{error}");
        assert!(error.starts_with("test.toml"), "{error}");
    }
}

/// #390: a `defined` entry's surname endings, for a person's span, need a
/// stem, and the error names the field.
#[test]
fn person_not_endings_need_a_stem() {
    for source in [
        "[[defined]]\nmatch = \"plural\"\nperson_not_endings = [\"ов\"]\nwords = [\"agent\"]\n",
        "[[defined]]\nmatch = \"whole\"\nperson_not_endings = [\"ов\"]\nwords = [\"agent\"]\n",
    ] {
        let Err(error) = Pack::load(&[("test.toml", source)]) else {
            panic!("accepted {source:?}");
        };
        assert!(error.contains("person_not_endings"), "{error}");
        assert!(error.starts_with("test.toml: defined #1"), "{error}");
    }
    let source = "[[defined]]\nmatch = \"stem\"\nending = 3\nperson_not_endings = [\"ов\"]\nwords = [\"агент\"]\n";
    assert!(Pack::load(&[("test.toml", source)]).is_ok());
}

/// A public domain's subdomain is never listed beside it, in
/// one file or across files.
#[test]
fn a_public_domain_inside_another_is_rejected() {
    let Err(error) = Pack::load(&[
        ("a.toml", "[[url]]\npublic = [\"gov.ru\"]"),
        ("b.toml", "[[url]]\npublic = [\"pravo.gov.ru\"]"),
    ]) else {
        panic!("accepted a listed parent's subdomain");
    };
    assert!(
        error.contains("\"pravo.gov.ru\" is inside \"gov.ru\""),
        "{error}"
    );
}

/// #549: a `lookalike` entry's mistakes are named.
#[test]
fn mistakes_in_a_lookalike_entry_are_named() {
    for (entry, problem) in [
        ("[[lookalike]]\n", "needs letters, words or unless_after"),
        (
            "[[lookalike]]\nunless_after = [\"Свидетел\"]\n",
            "unless_after needs lowercase Cyrillic stems",
        ),
        (
            "[[lookalike]]\nletters = [\"H\"]\n",
            "is no pair of two letters",
        ),
        (
            "[[lookalike]]\nletters = [\"НH\"]\n",
            "needs another script's letter",
        ),
        (
            "[[lookalike]]\nletters = [\"HН\", \"HА\"]\n",
            "reads as two letters",
        ),
        (
            "[[lookalike]]\nwords = [\"На\"]\n",
            "needs lowercase Cyrillic letters",
        ),
        (
            "[[lookalike]]\nwords = [\"т.п.\"]\n",
            "needs lowercase Cyrillic letters",
        ),
    ] {
        let error = Pack::load(&[("test.toml", entry)])
            .err()
            .unwrap_or_default();
        assert!(error.contains(problem), "{entry}: {error}");
    }
}

/// Regexes searched one by one find what their alternation finds: the
/// leftmost match, the first regex's where two start together, and
/// each next match after the last. One searcher asked again and again,
/// from starts that go forward, stay or go back, finds the same as a
/// search from each start alone.
#[test]
fn an_alternation_finds_what_one_regex_would() {
    let forms = [r"(?P<lead>a)b+", r"ab|b(?P<tail>c)", r"\bc\w*"];
    let one = Regex::new(&forms.join("|")).unwrap();
    let split = Alternation(forms.iter().map(|form| Regex::new(form).unwrap()).collect());
    for haystack in ["", "abbc cab", "bc ab abb cc", "c bcab", "xyz", "ab ab bc"] {
        let all = |found: Captures<'_>| {
            ["lead", "tail"]
                .map(|name| found.name(name).map(|group| group.range()))
                .into_iter()
                .chain([found.get(0).map(|whole| whole.range())])
                .collect::<Vec<_>>()
        };
        let expected: Vec<_> = one.captures_iter(haystack).map(all).collect();
        assert_eq!(
            split.captures_iter(haystack).map(all).collect::<Vec<_>>(),
            expected,
            "{haystack:?}"
        );
        for start in 0..=haystack.len() {
            assert_eq!(
                split.captures_at(haystack, start).map(all),
                one.captures_at(haystack, start).map(all),
                "{haystack:?} at {start}"
            );
        }
        let mut searcher = split.searcher(haystack);
        let starts = (0..=haystack.len())
            .chain((0..=haystack.len()).rev())
            .chain((0..=haystack.len()).flat_map(|start| [start, start, start / 2]));
        for start in starts {
            assert_eq!(
                searcher.captures_at(start).map(all),
                one.captures_at(haystack, start).map(all),
                "{haystack:?} at {start}, one searcher"
            );
        }
    }
    let names: Vec<_> = split.capture_names().flatten().collect();
    assert_eq!(names, ["lead", "tail"]);
}

/// Each regex the pack compiled, named by where it is. The patterns
/// list every field, so a new field that holds a regex is named here too.
fn pack_regexes<'p>(pack: &'p Pack) -> Vec<(String, &'p Regex)> {
    let Pack {
        role_surnames: _,
        initials_after,
        initials_companies: _,
        initials_never: _,
        ocr_letters: _,
        ocr_company_words: _,
        ocr_person_words,
        never,
        defined,
        shapes,
        contexts,
        spans,
        zones: _,
        public: _,
        references,
        conditional_references,
        cases,
        party_roles: _,
        own_before: _,
        private,
        labels: _,
        lookalike_letters: _,
        lookalike_words: _,
        lookalike_after: _,
    } = pack;
    let mut regexes: Vec<(String, &Regex)> = Vec::new();
    let mut named = |name: String, regex: &'p Regex| regexes.push((name, regex));
    for (index, (regex, _)) in initials_after.iter().enumerate() {
        named(format!("initials_after #{index}"), regex);
    }
    for (index, regex) in ocr_person_words.iter().enumerate() {
        named(format!("ocr_person_words #{index}"), regex);
    }
    let never_patterns = |entry: &'p Never| -> &'p Vec<Regex> {
        let Never {
            form: _,
            ending: _,
            words: _,
            patterns,
            last_word_of: _,
            anywhere_in: _,
            not_endings: _,
            person_endings: _,
            surname_endings: _,
            unless_named: _,
            person_role: _,
            phrase_only: _,
            unless_titled: _,
            unless_last_named: _,
        } = entry;
        patterns
    };
    for (index, entry) in never.iter().enumerate() {
        for regex in never_patterns(entry) {
            named(format!("never #{index}"), regex);
        }
    }
    for (
        index,
        Defined {
            list,
            document: _,
            person_not_endings: _,
        },
    ) in defined.iter().enumerate()
    {
        for regex in never_patterns(list) {
            named(format!("defined #{index}"), regex);
        }
    }
    for shape in shapes {
        let Shape {
            category,
            min_code_chars: _,
            lowercase_at_most_digits: _,
            forbid_unlabelled,
            require,
            forbid,
            case,
            forbid_in,
            unless_in,
            word,
            guess,
            guess_words: _,
            quotes: _,
            quotes_after: _,
            quotes_after_words: _,
        } = shape;
        let vetoes = forbid.iter().flat_map(|veto| {
            let Veto {
                patterns,
                unless,
                unless_after,
            } = veto;
            patterns.iter().chain(unless).chain(unless_after)
        });
        for regex in forbid_unlabelled
            .iter()
            .chain(require)
            .chain(vetoes)
            .chain(case)
            .chain(forbid_in)
            .chain(unless_in)
            .chain(word)
            .chain(guess)
        {
            named(format!("{} shape", category.token()), regex);
        }
    }
    for context in contexts {
        let Context {
            category,
            pattern,
            labels: _,
            value,
            min_digits: _,
            unless_after: _,
            unless_guessed: _,
            only_guessed: _,
            line_start: _,
            after: _,
            only_after: _,
            unless_before,
            unless_follow,
            follow,
            unless_slashed,
        } = context;
        for regex in [pattern, value]
            .into_iter()
            .chain(unless_before)
            .chain(unless_follow)
            .chain(follow)
            .chain(unless_slashed)
        {
            named(format!("{} context", category.token()), regex);
        }
    }
    for (index, span) in spans.iter().enumerate() {
        match span {
            Span::Pattern {
                category,
                pattern,
                absorbs,
                continuation_after,
                continuation_stop,
                split,
                cells: _,
                line_length: _,
                skip,
                unless_sentence,
                unless_match,
                gaps_only: _,
            } => {
                for (form, regex) in pattern.0.iter().enumerate() {
                    named(
                        format!("{} span #{index}, form {form}", category.token()),
                        regex,
                    );
                }
                for regex in absorbs
                    .iter()
                    .map(|(_, regex)| regex)
                    .chain(continuation_after)
                    .chain(continuation_stop)
                    .chain(split)
                    .chain(skip)
                    .chain(unless_sentence)
                    .chain(unless_match)
                {
                    named(format!("{} span #{index}", category.token()), regex);
                }
            }
            Span::Fix(SpanFix {
                category,
                trim: _,
                role_trim: _,
                trim_start,
                trim_end,
                extend,
                strip_end: _,
                person_before: _,
                org_before: _,
                org_after: _,
                person_after: _,
                person_titles: _,
                person_lists: _,
                person_nouns: _,
                list_letter: _,
                unless_over: _,
                nested_quotes,
            }) => {
                let nested = nested_quotes.iter().flat_map(|(end, word)| [end, word]);
                for regex in trim_start
                    .iter()
                    .chain(trim_end)
                    .chain(extend)
                    .chain(nested)
                {
                    named(format!("{} span fix #{index}", category.token()), regex);
                }
            }
        }
    }
    for (kind, list) in [("reference", references), ("cited case", cases)] {
        for (index, alternation) in list.iter().enumerate() {
            for (form, regex) in alternation.0.iter().enumerate() {
                named(format!("{kind} #{index}, form {form}"), regex);
            }
        }
    }
    for (index, reference) in conditional_references.iter().enumerate() {
        let ConditionalReference {
            pattern,
            when,
            categories: _,
        } = reference;
        for regex in std::iter::once(pattern).chain(when) {
            named(format!("conditional reference #{index}"), regex);
        }
    }
    for (index, (patterns, unless)) in private.iter().enumerate() {
        for regex in patterns.iter().chain(unless) {
            named(format!("private #{index}"), regex);
        }
    }
    regexes
}

/// The regex crate refuses a regex over its size limit (10 MiB compiled),
/// and the pack is read on first use, so a rule that grows a pattern past
/// it would stop the app. Each regex the pack compiles stays within about
/// half the limit, so the next rule fails this test instead: a pattern
/// near the budget becomes a list of its forms (`Alternation`).
#[test]
fn every_pack_regex_is_within_the_size_budget() {
    const BUDGET: usize = 6 << 20;
    let regexes = pack_regexes(pack());
    assert!(regexes.len() > 400, "{} regexes", regexes.len());
    for (name, regex) in regexes {
        assert!(
            regex::RegexBuilder::new(regex.as_str())
                .size_limit(BUDGET)
                .build()
                .is_ok(),
            "{name}: over {BUDGET} bytes compiled; split the pattern into a list of its forms"
        );
    }
}
