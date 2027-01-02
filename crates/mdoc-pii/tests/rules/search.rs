//! Random steps in up to three letters, and what must hold after each one. A
//! broken sequence is printed as steps to play again. The judges read the
//! stored records with word rules of their own, never the ones they judge.
use super::world::{
    Is, Letter, Mention, Owner, Stop, World, aside, bare_alias, capitals, category as kind_of,
    new_document, no_find, on_one_line, real, span, tokens,
};
use mdoc_pii::rules::{
    At, Document, Find, Left, LeftAsIs, Name, Names, Number, Place, PlaceId, Proposal, Refused,
    State, Way, Whose,
};
use mdoc_pii::{Category, Detection, LOOKALIKES, Recognizer};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// People as the letters write them: the first form is the whole name.
const NAMES: [&[&str]; 53] = [
    // With a hyphen before a small letter.
    &["Ann Barrow-in-Furness", "Barrow-in-Furness"],
    &["Ann Lee", "Mr Ann Lee", "Lee", "Ann", "ANN LEE", "A. L."],
    &["Bob Lee", "Lee", "Ms Lee", "Bob"],
    &["Ann Maria Lee", "Ann Lee", "A. M. Lee", "A M Lee", "Maria"],
    &["Maya Hart", "Hart", "*Maya* Hart", "Maya", "Hart's"],
    &["Daniel Hart", "Hart", "Daniel"],
    &[
        "Анна Петрова",
        "Анны Петровой",
        "Петрова",
        "Петрову",
        "Анне",
    ],
    &["Иван Петров", "Ивана Петрова", "Петров", "Ивану Петрову"],
    &["Александр Петров", "Александру Петрову", "Петрова"],
    &["Александра Петрова", "Александру Петрову", "Петровой"],
    &["Harrow & Finch", "Harrow"],
    &["Elm Row LLP", "Elm"],
    &["12 Harbour Street, Leeds", "Leeds"],
    &["Ann Smith-Jones", "Smith-Jones"],
    &["Ann Lee Ltd", "Bob Lee Ltd"],
    &["Общество «Кедр»", "ООО «Кедр»"],
    &["ann.lee@x.invalid"],
    &["ann@lee.x.invalid"],
    &["ann+lee@x.invalid"],
    &["Pat O'Connor", "O'Connor"],
    &["Кузьма Петров-Водкин", "Петров-Водкин"],
    &["AB-12"],
    // Its accents are letters of their own, as in text from a PDF.
    &[
        "Zoe\u{308} Andre\u{301}",
        "Andre\u{301}",
        "André",
        "Zoe\u{308}",
        "ZOË ANDRÉ",
    ],
    &[
        "Daniel A. Hart",
        "DANIEL A HART",
        "Daniel A Hart",
        "Daniel Andrew Hart",
        "A. Hart",
        "A HART",
    ],
    &["Орлов С. В.", "ОРЛОВ С В", "Орлов С В", "Орлов"],
    &["А. И. Петров", "А И Петров", "А И ПЕТРОВ"],
    &["ООО «Северный мост»", "«Северный мост»"],
    // The first letter of the second one is a Latin "C".
    &["Мирнова Анна", "Мирнову Анну", "Мирнова"],
    &[
        "C\u{43c}ирнова Анна",
        "C\u{43c}ирнова",
        "C\u{43c}ирнову Анну",
    ],
    &["Смирнова Анна", "Смирнову", "СМИРНОВА АННА"],
    // The Latin "T" and "H" may be Cyrillic, but nothing says so, and "ё" and
    // "r" are of two scripts.
    &[
        "T\u{410}\u{41c}\u{410}\u{420}\u{410} Лин",
        "Тамара Лин",
        "Тамару",
    ],
    &["Bob H\u{430}rt", "Hart", "Har\u{442}", "Hart\u{443}"],
    &["X\u{451}rox Иванов", "Иванов", "Xerox"],
    // Like an adjective, a man's and a woman's, and one that loses a vowel.
    &["Глеб Толстой", "Глеба Толстого", "Толстому", "Толстой"],
    &["Тамара Толстая", "Тамару Толстую", "Толстую", "Толстой"],
    &["Марк Кравец", "Марка Кравца", "Кравцу"],
    &["Belle Le Marchant", "Belle", "Le Marchant"],
    &["Madame Le Bihan", "Le Bihan", "Bihan"],
    &["Van Morrison", "Morrison", "Van"],
    &["Maria Van Dyke", "Maria van Dyke", "Van Dyke"],
    // With the "s" of a genitive, and two whose initials are turned around.
    &["Sabine Müller", "Müllers", "Müller"],
    // Somebody's own "s".
    &["Lucas Meyer", "Lucas", "Meyer"],
    &["Luca Bianchi", "Luca"],
    &["Daniel James Harts", "Daniel Harts", "Harts"],
    &["John Mark Hart", "J. M. Hart", "Hart"],
    &["Mark John Hart", "M. J. Hart", "Harts"],
    // A surname in a case, and one that is somebody's first name.
    &["Олег Титов", "Олега Титова", "О. С. Титова", "Титов"],
    &["Антон Титов", "Антону Титову", "Титов"],
    &["Вера Титова", "Титова"],
    &["Peter Roberts", "Roberts"],
    &["Robert Stone", "Robert", "Stone"],
    // Two firms and what both are called, so that they meet.
    &["Elm Row Ltd", "Elm Row Limited", "Elm Row", "Elm Row LLP"],
    &[
        "Elmstead Ltd",
        "Elmstead Limited",
        "Elmstead",
        "Elmstead LLP",
    ],
];
const FRAMES: [&str; 26] = [
    "Kind regards\\n{}\\n{}\\n\\n{} left.",
    "> {},\\n> {}\\n> 12 Harbour Street\\n\\n{} left.",
    "Contact PERSON_1 today. {} called {}. {} left.",
    "{} met {}. {} paid.",
    "Then {} came. {} wrote to {}.",
    "Her son, {}, saw {}.\\n\\n{} left.",
    "- {}\\n- {} and {}",
    "Dear {}, **{}** agreed. FORM_2: {}.",
    "| Who | What |\\n| --- | --- |\\n| {} | {} |\\n\\n{} sat.",
    "{} {} signed. {} too.",
    "See Case 1: {}, {}; {}?",
    "See [it](https://x.invalid/Lee), {}. <!-- {} --> {} sat.",
    "Paid by {}\u{200e}and {}. Miss {} too. _{}_\u{200e}and.",
    "**{}** Partner. We met [{}](https://x.invalid) Partner. {} sat.",
    "<b>{}</b> Partner. **Mr {}** Partner. **[{}](https://x.invalid)** Partner.",
    "{} sat. On Monday **{} agreed** to pay. Give {} **Monday morning** off.",
    "**Tenant {}** {} pays the ~~old {}~~ {} rent, ==old {}== {} too.",
    "[see {}](https://x.invalid) {} sat. The `old {}` {} left <b>old {}</b> {}.",
    "> Signed by {} today.\\n> {} met {}.",
    "On 30 January {} told {}. January was cold. {} left.",
    "Bitte teilen Sie {} einen Termin mit. Haben Sie {} gesehen? Le 4 juin {} kam.",
    // What may stand beside a legal form.
    "{} paid {} Ltd's bill. {} left.",
    "{} LLP’s bill and {} Limited's. {} left.",
    "{} & {} Ltd signed. {} left.",
    "{} Ltd & {} LLP signed. {} left.",
    "So wrote {} Ltd \"{} has paid us all\" yesterday. {} left.",
];
/// Names that are nothing but names.
const PLAIN: [&str; 6] = ["Lee", "Hart", "Stone", "Ann", "Bob", "Maya"];
const VERBS: [&str; 48] = [
    "all",
    "all",
    "all",
    "scan",
    "scan",
    "scan",
    "detect",
    "detect",
    "detect",
    "mark",
    "mark",
    "replace",
    "replace-one",
    "keep",
    "keep-one",
    "not",
    "not-one",
    "ask",
    "new",
    "new",
    "same",
    "same",
    "merge",
    "list-merge",
    "unmerge",
    "rename",
    "org",
    "fix",
    "fix",
    "over",
    "after",
    "type",
    "down",
    "double",
    "instead",
    "undo",
    "redo",
    "forget",
    "move",
    "move",
    "copy",
    "add",
    "give",
    "look",
    "late",
    "late",
    "save",
    "tell",
];

/// Whether a letter's own words read like an alias: "FORM_2".
fn says_itself(real: &str) -> bool {
    let number = |rest: &str| rest.starts_with(|c: char| c.is_ascii_digit());
    real.contains("Case 1") || real.split('_').skip(1).any(number)
}

pub struct Dice(pub u64);
impl Dice {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }
    fn of<'t, T>(&mut self, all: &'t [T]) -> &'t T {
        &all[self.below(all.len())]
    }
}

/// Where a line may end in `form`: at a blank, or right after a hyphen
/// ("Smith-" and "Jones").
fn line_ends(form: &str) -> Vec<Range<usize>> {
    let ends = form.char_indices().filter_map(|(at, c)| match c {
        ' ' => Some(at..at + 1),
        '-' => Some(at + 1..at + 1),
        _ => None,
    });
    ends.collect()
}

pub fn letter(dice: &mut Dice) -> String {
    let mut text = (*dice.of(&FRAMES)).to_owned();
    // A few people in all, so that they meet.
    let n = NAMES.len();
    let few = [dice.below(n), dice.below(n), dice.below(6)];
    while text.contains("{}") {
        let who = *dice.of(&few);
        let mut form = (*dice.of(NAMES[who])).to_owned();
        // In a letter with hard line ends; a table has none in a row.
        let ends = line_ends(&form);
        if !ends.is_empty() && !text.contains('|') && dice.below(5) == 0 {
            let quoted = text.starts_with('>');
            form.replace_range(dice.of(&ends).clone(), if quoted { "\\n> " } else { "\\n" });
        }
        text = text.replacen("{}", &form, 1);
    }
    // Nobody has two titles.
    text = text.replace("Miss Ms ", "Ms ").replace("Miss Mr ", "Mr ");
    text = text.replace("Mr Ms ", "Ms ");
    text.replace("Mr Mr ", "Mr ")
}

/// A step that fits the world as it is, or one that names nothing.
/// Steps that only show something one after another: typing that is done again
/// in another Project, a name typed over that somebody else has too, one that
/// is asked about still when it is forgotten, and part of a name that was none.
fn chain(world: &mut World, dice: &mut Dice) -> Vec<String> {
    let letters: Vec<String> = world.letters.keys().cloned().collect();
    let (one, other) = (dice.of(&letters).clone(), dice.of(&letters).clone());
    let asked = |m: &&Mention| matches!(m.is, Is::Asked(_)) && m.words.contains(' ');
    let seen = world.mentions(&one);
    if let Some(name) = seen.iter().find(asked)
        && dice.below(3) == 0
    {
        let words: Vec<&str> = name.words.split(' ').collect();
        let from = dice.below(words.len());
        let part = words[from..=from + dice.below(words.len() - from)].join(" ");
        let not = format!("{one}: not {}", name.words).replace('\n', "\\n");
        let mark = format!("{one}: mark {part}#{}", dice.below(3)).replace('\n', "\\n");
        return vec![not, mark];
    }
    // A hyphen and a line end typed right at an alias, and more words there.
    if dice.below(24) == 0 {
        let (one, kind) = *dice.of(&[("Smith", ""), ("AB-12", "=case")]);
        let more = *dice.of(&["7", "Jones", "12345", "Bo"]);
        let end = *dice.of(&["-\\n", "-\\n", "-"]);
        let find = *dice.of(&["mark", "scan"]);
        let mut steps = vec![
            format!("A: type So {one} met."),
            format!("A: detect {one}{kind}"),
            "A: all".to_owned(),
        ];
        steps.push(match dice.below(2) {
            0 => format!("A: over  met.|{end}{more} left."),
            _ => format!("A: over So |So {more}{end}"),
        });
        steps.push(format!("A: {find} {more}"));
        steps.push("A: all".to_owned());
        return steps;
    }
    // A lone name at a line end in two letters, perhaps with the other half of
    // it in the line beside it.
    if letters.len() > 1 && dice.below(16) == 0 {
        // Nobody is called "Hart Hart".
        let lone = *dice.of(&["Lee", "Hart", "Ann"]);
        let halves = PLAIN.iter().filter(|name| **name != lone);
        let halves: Vec<&str> = halves.copied().collect();
        let mut steps = Vec::new();
        for (letter, project) in [("A", 1), ("B", dice.below(3))] {
            let half = *dice.of(&halves);
            let lines = match dice.below(3) {
                0 => format!("{half}\\n{lone}"),
                _ => format!("{lone}\\n{half}"),
            };
            steps.push(format!("{letter}: move {project}"));
            steps.push(format!("{letter}: type We met {lines} today."));
            steps.push(format!("{letter}: {} {lone}", dice.of(&["mark", "detect"])));
            steps.push(format!("{letter}: all"));
        }
        steps.push("B: move 1".to_owned());
        return steps;
    }
    // A double name of somebody known, with a line end after its hyphen.
    if letters.len() > 1 && dice.below(16) == 0 {
        let project = 1 + dice.below(2);
        // Or a number, or a name that goes on with a small letter.
        if dice.below(2) == 0 {
            let (number, over, kind) = *dice.of(&[
                ("AB-12345", "AB-\\n12345", "=case"),
                ("555-123-4567", "555-\\n123-4567", "=phone"),
                ("555-123-4567", "555-123-\\n4567", "=phone"),
                ("ab-cd-12", "ab-\\ncd-12", "=case"),
                ("Rostov-on-Don Ltd", "Rostov-\\non-Don Ltd", "=org"),
                ("ООО Ростов-на-Дону", "ООО Ростов-\\nна-Дону", "=org"),
                ("Ann Smith-Jones", "Smith-\\njones", ""),
            ]);
            let small = over.contains("\\nc") || !over.contains(char::is_numeric);
            let mut steps = vec![
                format!("A: move {project}"),
                format!("B: move {project}"),
                format!("A: type See {number} here."),
            ];
            // Perhaps it is known, and perhaps a scan finds only half of it.
            if dice.below(2) == 0 {
                steps.push(format!("A: detect {number}{kind}"));
                steps.push("A: all".to_owned());
            }
            steps.push(format!("B: type See {over} now."));
            if !small && dice.below(2) == 0 {
                let (one, other) = over.split_once("-\\n").expect("it has a line end");
                steps.push(format!("B: scan {}", dice.of(&[one, other])));
            }
            steps.push("B: all".to_owned());
            return steps;
        }
        let (full, last, more) = *dice.of(&[
            ("Ann Smith", "Smith", "Jones"),
            ("Robert Stone", "Stone", "Hart"),
            ("Иван Петров", "Петров", "Водкин"),
        ]);
        let end = *dice.of(&["-\\n", "-\\n", "-"]);
        let double = match dice.below(3) {
            0 => format!("{more}{end}{last}"),
            _ => format!("{last}{end}{more}"),
        };
        let first = *dice.of(&["The ", "Kuzma ", "Mr "]);
        let mut steps = vec![
            format!("A: move {project}"),
            format!("B: move {project}"),
            format!("A: type {full} ran."),
            format!("A: scan {full}"),
            "A: all".to_owned(),
            format!("B: type {first}{double} paid."),
        ];
        if dice.below(2) == 0 {
            steps.push(format!("B: scan {}", dice.of(&[last, more])));
        }
        steps.push("B: all".to_owned());
        return steps;
    }
    // One place of somebody given to another person, or made somebody new.
    if letters.len() > 1 && dice.below(6) == 0 {
        let (full, other) = *dice.of(&[
            ("Олег Титов", "Марк Кравец"),
            ("Robert Stone", "Belle Le Marchant"),
        ]);
        let project = 1 + dice.below(2);
        let there = *dice.of(&[0, project]);
        let mut steps = vec![
            format!("A: move {project}"),
            format!("B: move {there}"),
            format!("A: type {full} met {full} and {other}."),
            format!("A: scan {full}"),
            format!("A: scan {other}"),
            "A: all".to_owned(),
        ];
        let given = match dice.below(3) {
            0 => format!("A: new {full}#1"),
            _ => format!("A: same {full}#1|{other}"),
        };
        let met = [
            format!("B: type {full} paid."),
            format!("B: scan {full}"),
            format!("B: move {project}"),
        ];
        match dice.below(2) {
            0 => steps.extend(std::iter::once(given).chain(met)),
            _ => steps.extend(met.into_iter().chain([given])),
        }
        return steps;
    }
    // Words left beside a replaced place of the same name, in a letter that
    // moves in where that person is known.
    if letters.len() > 1 && dice.below(6) == 0 {
        let (full, short) = *dice.of(&[
            ("Ann Lee", "Lee"),
            ("Maya Hart", "Hart"),
            ("Александр Петров", "Петров"),
        ]);
        let project = 1 + dice.below(2);
        let form = *dice.of(&[full, full, short]);
        let mut steps = vec![format!("A: move {project}")];
        match dice.below(3) {
            0 => steps.push(format!("A: add {full}")),
            _ => steps.extend([
                format!("A: type {full} sat."),
                format!("A: scan {full}"),
                "A: all".to_owned(),
            ]),
        }
        let left = *dice.of(&["not", "not-one", "keep", "keep-one"]);
        let mut said = [
            format!("B: replace-one {full}#0"),
            format!("B: {left} {form}#{}", usize::from(form == full)),
        ];
        if dice.below(3) == 0 {
            said.reverse();
        }
        steps.extend([
            "B: move 0".to_owned(),
            format!("B: type {full} met {form}."),
            format!("B: scan {full}"),
        ]);
        steps.extend(said);
        steps.push(format!("B: move {project}"));
        return steps;
    }
    // A first name typed before a surname that the user said is another's.
    if letters.len() > 1 && dice.below(8) == 0 {
        let (first, other, last) = *dice.of(&[("Ann", "Bob", "Lee"), ("Maya", "Daniel", "Hart")]);
        let project = 1 + dice.below(2);
        let typed = *dice.of(&[other, other, first, "Rosa", "Rosa", "Mr"]);
        // Two places at once, whose name gets its full form later, by hand.
        if dice.below(5) == 0 {
            return vec![
                format!("A: move {project}"),
                format!("B: move {project}"),
                format!("B: type Dear {last}, old {last} ran."),
                format!("B: scan {last}"),
                "B: all".to_owned(),
                format!("A: type {first} {last} came."),
                format!("A: scan {first} {last}"),
                format!("A: give {first} {last}|1"),
                format!("B: over Dear|Dear {typed}"),
                format!("B: over old|old {typed}"),
                format!("B: scan {typed} {last}#0"),
                format!("B: scan {typed} {last}#1"),
                "B: all".to_owned(),
            ];
        }
        let mut steps: Vec<_> = (["A", "B"].iter())
            .map(|letter| format!("{letter}: move {project}"))
            .collect();
        steps.push(format!("A: type {first} {last} met {other} {last}."));
        steps.push(format!("A: scan {first} {last}"));
        // Perhaps known by hand only.
        match dice.below(5) {
            // Or joined to that one before.
            1 => steps.extend([
                "A: all".to_owned(),
                format!("B: type Dear {last}, hello."),
                format!("B: scan {last}"),
                format!("B: new {last}"),
                dice.of(&["B: list-merge 2|1", "B: list-merge 1|2"])
                    .to_string(),
            ]),
            0 => steps.extend([
                format!("A: new {first} {last}"),
                "A: all".to_owned(),
                format!("B: type Dear {last}, hello."),
                format!("B: scan {last}"),
                format!("B: give {last}|1"),
            ]),
            // Or both are known: the other one perhaps also by a slip, or as
            // one with the first for a while.
            2 => {
                steps.push(format!("A: scan {other} {last}"));
                steps.push("A: all".to_owned());
                if dice.below(2) == 0 {
                    // After those of the letter, and the one just typed.
                    let slip = format!("{other} {last}");
                    let text = world.letters["A"].d.real_text();
                    let nth = text.matches(&slip).count() + 1;
                    steps.push(format!("A: type {slip} paid."));
                    steps.push(format!("A: scan {slip}#{nth}"));
                    steps.push(format!("A: give {slip}#{nth}|1"));
                }
                steps.push(format!("B: type Dear {last}, hello."));
                steps.push(format!("B: scan {last}"));
                steps.push(format!("B: give {last}|1"));
                if dice.below(2) == 0 {
                    steps.push("B: list-merge 1|2".to_owned());
                    steps.push(format!("B: over Dear|Dear {typed}"));
                    steps.push(format!("B: scan {typed} {last}"));
                    steps.push("B: all".to_owned());
                    steps.push("B: unmerge 1".to_owned());
                    return steps;
                }
            }
            _ => steps.extend([
                format!("A: scan {other} {last}"),
                "A: all".to_owned(),
                format!("B: type {first} {last} came. Dear {last}, hello."),
                format!("B: scan {first} {last}"),
                "B: all".to_owned(),
                format!("B: scan {last}"),
                format!("B: same {last}|{first} {last}"),
            ]),
        }
        steps.extend([
            format!("B: over Dear|Dear {typed}"),
            format!("B: scan {typed} {last}"),
            "B: all".to_owned(),
        ]);
        return steps;
    }
    // The same before a full name, where somebody has the longer one.
    if letters.len() > 2 && dice.below(8) == 0 {
        let project = 1 + dice.below(2);
        let typed = *dice.of(&["Mary", "Mary", "Rosa"]);
        let mut steps: Vec<_> = (["A", "B", "C"].iter())
            .map(|letter| format!("{letter}: move {project}"))
            .collect();
        steps.extend([
            "A: type Ann Lee ran.".to_owned(),
            "A: scan Ann Lee".to_owned(),
            "A: all".to_owned(),
            "C: type Mary Ann Lee sat.".to_owned(),
            "C: scan Mary Ann Lee".to_owned(),
        ]);
        if dice.below(3) == 0 {
            steps.push("C: new Mary Ann Lee".to_owned());
        }
        steps.extend([
            "C: all".to_owned(),
            "B: type Dear Ann Lee, hello.".to_owned(),
            "B: scan Ann Lee".to_owned(),
            (*dice.of(&["B: give Ann Lee|1", "B: new Ann Lee"])).to_owned(),
            format!("B: over Dear|Dear {typed}"),
            format!("B: scan {typed} Ann Lee"),
            "B: all".to_owned(),
        ]);
        return steps;
    }
    // An answer for words that end inside an alias, and one for words of which
    // a part was left and a part is new.
    if dice.below(8) == 0 {
        let (first, last) = *dice.of(&[("Rosa", "Kim"), ("Robert", "Stone"), ("Анна", "Петрова")]);
        let left = *dice.of(&["not", "not-one", "keep", "keep-one"]);
        let mut steps = vec![
            format!("{one}: type paid by {first} {last} today."),
            format!("{one}: scan {first} {last}"),
        ];
        match dice.below(3) {
            // One in longer words, which are typed over.
            2 => {
                let (typed, new) = *dice.of(&[
                    ("The landlord", "Mr"),
                    ("landlord", "landlord,"),
                    ("The", "Our"),
                    ("sold", "never sold"),
                ]);
                let other = letters[0].clone();
                steps = vec![
                    format!("{other}: add {first} {last}"),
                    format!("{one}: type The landlord {last} sold it."),
                    format!("{one}: scan landlord {last}"),
                    format!("{one}: {left} landlord {last}"),
                    format!("{one}: mark {last}"),
                    format!("{one}: {left} {last}"),
                    format!("{one}: over {typed}|{new}"),
                    format!("{one}: undo"),
                ];
            }
            0 => {
                let (found, words) = match dice.below(3) {
                    0 => ("today", format!("{last} today")),
                    1 => ("by", format!("by {first} {last} today")),
                    _ => ("by", format!("by {first}")),
                };
                steps.extend([
                    format!("{one}: replace {first} {last}"),
                    format!("{one}: scan {found}=org"),
                    format!("{one}: fix {found}|{words}"),
                    format!("{one}: {left} {words}"),
                ]);
            }
            _ => steps.extend([
                format!("{one}: keep {first} {last}"),
                format!("{one}: mark {last}"),
                format!("{one}: over {last}|Hart"),
                format!("{one}: detect {first}"),
                format!("{one}: double {first}"),
                format!("{one}: {left} {first} Hart"),
            ]),
        }
        return steps;
    }
    // Somebody known only by a surname, who is none of the full name with it.
    if letters.len() > 2 && dice.below(6) == 0 {
        let (full, lone) = *dice.of(&[("Belle Stone", "Stone"), ("Ann Lee", "Lee")]);
        let project = 1 + dice.below(2);
        let there = *dice.of(&[0, project]);
        let titled = dice.below(3) > 0;
        let title = *dice.of(&["", "", "Mr ", "Ms "]);
        let mut steps = vec![
            format!("A: move {project}"),
            format!("B: move {project}"),
            format!("C: move {there}"),
            format!("A: type Ms {full} came."),
            format!("A: scan {full}"),
            "A: all".to_owned(),
            match titled {
                true => format!("B: type Mr {lone} rang."),
                false => format!("B: type {lone} rang."),
            },
            format!("B: scan {lone}"),
            "B: all".to_owned(),
        ];
        if !titled {
            steps.push(format!("B: apart {lone}|{full}"));
        }
        steps.extend([
            format!("C: type {title}{lone} paid."),
            format!("C: scan {lone}"),
            format!("C: move {project}"),
        ]);
        return steps;
    }
    // Finds that are too wide, with a name in them, each decided on its own.
    if dice.below(3) == 0 {
        let forms = *dice.of(&NAMES);
        let (full, short) = (forms[0], *dice.of(&forms[..forms.len().min(2)]));
        let (text, wide) = match dice.below(12) {
            // One that ends inside a name, whatever becomes of that.
            4 => {
                let (full, start) = *dice.of(&[
                    ("Robert Stone", "Robert"),
                    ("Кузьма Петров-Водкин", "Кузьма"),
                    ("Александр Петров", "Александр"),
                ]);
                // At times with another word of the name before it.
                let more = *dice.of(&["", "Alice "]);
                let wide = format!("landlord {more}{start}");
                let mut steps = vec![
                    format!("{one}: type The landlord {more}{full}"),
                    format!("{one}: scan {wide}"),
                    format!("{one}: {} {wide}", dice.of(&["not", "keep"])),
                    format!("{one}: scan {full}"),
                    format!("{one}: replace {full}"),
                ];
                if !more.is_empty() {
                    steps.push(format!("{one}: scan {more}{full}"));
                }
                for _ in 0..1 + dice.below(4) {
                    steps.push(match dice.below(6) {
                        0 => format!("{one}: down landlord"),
                        1 => format!("{one}: double landlord"),
                        2 => format!("{one}: undo"),
                        3 => format!("{one}: mark landlord"),
                        _ => format!("{one}: forget {full}"),
                    });
                }
                steps.push(format!("{one}: mark landlord"));
                return steps;
            }
            // A model that reads only the first name in them.
            6 => {
                let (first, last) = *dice.of(&[
                    ("Robert", "Stone"),
                    ("Daniel", "Hart"),
                    ("Maya", "Hart"),
                    ("Анна", "Петрова"),
                ]);
                let wide = format!("office {first}");
                let mut steps = vec![format!("{one}: type The office {first} {last} paid.")];
                // At times the user corrected the find to them.
                match dice.below(3) {
                    0 => {
                        steps.push(format!("{one}: scan office=org"));
                        steps.push(format!("{one}: fix office|{wide}"));
                    }
                    _ => steps.push(format!("{one}: scan {wide}{}", dice.of(&["", "=org"]))),
                }
                steps.push(format!("{one}: {} {wide}", dice.of(&["not", "keep"])));
                if dice.below(2) == 0 {
                    steps.push(format!("{one}: mark office"));
                    let says = dice.of(&["replace-one", "not-one", "keep-one"]);
                    steps.push(format!("{one}: {says} office"));
                }
                steps.push(format!("{one}: detect {first}"));
                return steps;
            }
            // A word of theirs typed over, and what is left found again.
            7 => {
                let (first, last, new) = *dice.of(&[
                    ("Ann", "Lee", "Stone"),
                    ("Robert", "Stone", "Hart"),
                    ("Анна", "Петрова", "Титова"),
                ]);
                let mut steps = vec![
                    format!("{one}: type {first} {last} paid."),
                    format!("{one}: scan {first} {last}"),
                    format!("{one}: {} {first} {last}", dice.of(&["not", "keep"])),
                ];
                if dice.below(3) > 0 {
                    steps.push(format!("{one}: mark {last}"));
                }
                if dice.below(3) == 0 {
                    steps.push(format!("{one}: replace-one {last}"));
                }
                steps.push(format!("{one}: over {last}|{new}"));
                steps.push(format!("{one}: detect {first}"));
                return steps;
            }
            // Corrected words that were left on both sides of a name's middle.
            8 => {
                let (first, last) =
                    *dice.of(&[("Robert", "Stone"), ("Maya", "Hart"), ("Анна", "Петрова")]);
                // At times with a middle name, which neither of them takes.
                let middle = *dice.of(&["", "James "]);
                let full = format!("{first} {middle}{last}");
                let mut steps = vec![format!("{one}: type The office {full} paid.")];
                let sides = [
                    (format!("office {first}"), "office".to_owned()),
                    (last.to_owned(), format!("{last} paid")),
                ];
                for (own, found) in sides {
                    match dice.below(3) {
                        0 => steps.push(format!("{one}: scan {own}=org")),
                        _ => {
                            steps.push(format!("{one}: scan {found}=org"));
                            steps.push(format!("{one}: fix {found}|{own}"));
                        }
                    }
                    steps.push(format!("{one}: {} {own}", dice.of(&["not", "keep"])));
                }
                steps.push(match dice.below(3) {
                    0 => format!("{one}: detect {full}"),
                    1 => format!("{one}: scan {full}"),
                    _ => format!("{one}: scan {full} paid=org"),
                });
                let says = dice.of(&["not", "keep"]);
                steps.push(format!("{one}: {says} {first} {}", middle.trim_end()));
                return steps;
            }
            // Something is said of a name with its title, and the name marked.
            10 => {
                let (title, first, last) = *dice.of(&[
                    ("Ms", "Ann", "Lee"),
                    ("Mr", "Daniel", "Hart"),
                    ("Mr", "Robert", "Stone"),
                    ("Г-жа", "Анна", "Петрова"),
                ]);
                let name = match dice.below(2) {
                    0 => last.to_owned(),
                    _ => format!("{first} {last}"),
                };
                let long = format!("{title} {name}");
                let mut steps = vec![format!("{one}: type {long} paid. {long} left.")];
                for _ in 0..1 + dice.below(2) {
                    let found = *dice.of(&[long.as_str(), long.as_str(), name.as_str()]);
                    steps.push(format!("{one}: scan {found}#{}", dice.below(2)));
                }
                for _ in 0..1 + dice.below(3) {
                    let words = *dice.of(&[long.as_str(), long.as_str(), name.as_str()]);
                    steps.push(match dice.below(8) {
                        0 => format!("{one}: fix {words}|{name}"),
                        1 => format!("{one}: fix {name}|{long}"),
                        2 => format!("{one}: replace-one {words}"),
                        3 | 4 => format!("{one}: not-one {words}"),
                        _ => format!("{one}: keep-one {words}"),
                    });
                    let part = *dice.of(&[name.as_str(), name.as_str(), last]);
                    steps.push(format!("{one}: mark {part}#0"));
                    if dice.below(2) == 0 {
                        steps.push(format!("{one}: detect {part}"));
                    }
                }
                return steps;
            }
            // A name that runs into a link, whose address may say another one.
            11 => {
                let first = *dice.of(&["Ann", "A.", "Анна"]);
                let last = *dice.of(&["Hart", "Stone", "Петрова"]);
                let (open, close) = *dice.of(&[("[", ""), ("**[", "**"), ("*[", "*")]);
                let address = *dice.of(&["https://x.invalid", "https://x.invalid/Bob"]);
                let found = format!("{first} {open}{last}");
                let all = format!("{found}]({address}){close}");
                let says = dice.of(&["not", "not-one", "keep", "keep-one"]);
                let mut steps = vec![
                    format!("{one}: type {all} paid."),
                    format!("{one}: detect {found}"),
                    format!("{one}: {says} {all}"),
                ];
                if address.ends_with("Bob") {
                    let verb = dice.of(&["scan", "mark"]);
                    steps.insert(1 + dice.below(3), format!("{one}: {verb} Bob"));
                }
                return steps;
            }
            // Two people of one first name, whose surnames get one alias.
            5 if dice.below(2) == 0 => {
                let (first, last, other) = *dice.of(&[
                    ("Rosa", "Oakes", "Smith"),
                    ("Maya", "Hart", "Lee"),
                    ("Анна", "Петрова", "Титова"),
                ]);
                let says = *dice.of(&["not", "keep"]);
                let mut steps = vec![format!(
                    "{one}: type {first} {last} paid. {first} {other} left."
                )];
                for last in [last, other] {
                    steps.push(format!("{one}: scan {first} {last}"));
                    steps.push(format!("{one}: {says} {first} {last}"));
                    steps.push(format!("{one}: mark {last}"));
                }
                steps.push(format!("{one}: replace {last}"));
                steps.push(format!("{one}: same {other}|{last}"));
                for _ in 0..1 + dice.below(3) {
                    let last = *dice.of(&[last, other]);
                    let verb = dice.of(&["instead", "instead", "down", "double"]);
                    steps.push(format!("{one}: {verb} {first} {last}"));
                }
                return steps;
            }
            // Longer words over a sentence's end, with an answer in them.
            5 if dice.below(3) == 0 => {
                let (full, last) = *dice.of(&[
                    ("Peter Oakes", "Oakes"),
                    ("Ann Lee", "Lee"),
                    ("Daniel Hart", "Hart"),
                ]);
                let (outer, inner) = (*dice.of(&["not", "keep"]), *dice.of(&["not", "keep"]));
                let verb = *dice.of(&["down", "down", "double", "instead"]);
                return vec![
                    format!("{one}: add {full}"),
                    format!("{one}: type We met Cedar. {last} signed. It rained."),
                    format!("{one}: scan Cedar. {last}=org"),
                    format!("{one}: {outer} Cedar. {last}"),
                    format!("{one}: {inner} {last}"),
                    format!("{one}: {verb} {last} signed"),
                ];
            }
            // Two sentences that become one and the same.
            5 => {
                let (first, second, last) = *dice.of(&[
                    ("Ann", "Bob", "Lee"),
                    ("Maya", "Daniel", "Hart"),
                    ("Анна", "Вера", "Петрова"),
                ]);
                let says = *dice.of(&["not", "keep"]);
                let mut steps = vec![format!(
                    "{one}: type {first} {last} paid. {second} {last} left."
                )];
                for name in [first, second] {
                    steps.push(format!("{one}: scan {name} {last}"));
                    steps.push(format!("{one}: {says} {name} {last}"));
                }
                if dice.below(3) > 0 {
                    steps.push(format!("{one}: mark {last}#0"));
                    steps.push(format!("{one}: mark {last}#1"));
                    steps.push(format!("{one}: replace {last}#0"));
                }
                for _ in 0..1 + dice.below(4) {
                    steps.push(match dice.below(6) {
                        0 => format!("{one}: down {last}"),
                        1 => format!("{one}: double {last}"),
                        2 => format!("{one}: undo"),
                        3 => format!("{one}: over {second}|{first}"),
                        _ => format!("{one}: instead {first} {last}"),
                    });
                }
                return steps;
            }
            // Two that are known, as one.
            3 => {
                let (first, second) = *dice.of(&[
                    (("Maya Hart", "Hart"), ("Robert Stone", "Stone")),
                    (("Lucas Meyer", "Meyer"), ("Peter Roberts", "Roberts")),
                ]);
                let ((full, one_of), (other_full, next)) = (first, second);
                let pair = format!("{one_of} {next}");
                let mut steps = vec![
                    format!("{one}: add {full}"),
                    format!("{one}: add {other_full}"),
                    format!("{one}: type We met at {pair}. {one_of} paid, then to {pair}."),
                    format!("{one}: scan {pair}"),
                    format!("{one}: not {pair}"),
                ];
                for _ in 0..1 + dice.below(4) {
                    if dice.below(6) == 0 {
                        steps.push(format!("{one}: {} {pair}", dice.of(&["down", "double"])));
                    }
                    let words = *dice.of(&[one_of, next]);
                    let says = dice.of(&["not", "not-one", "keep", "replace-one", "mark"]);
                    steps.push(format!("{one}: {says} {words}#{}", dice.below(3)));
                }
                return steps;
            }
            0 => (
                format!("It was paid by {full} on Monday. {short} called."),
                format!("paid by {full} on Monday"),
            ),
            1 => (
                format!("The landlord {short} paid. {full} called."),
                format!("landlord {short}"),
            ),
            2 => (
                format!("We met at {short} Hall. {short} paid, then to {short} Hall."),
                format!("{short} Hall"),
            ),
            _ => (
                format!("Tenant {full} met {short}."),
                format!("Tenant {full}"),
            ),
        };
        let mut steps = vec![format!("{one}: type {text}")];
        let there = match dice.below(2) {
            0 => one.clone(),
            _ => {
                steps.push(format!("{other}: type {text}"));
                other.clone()
            }
        };
        let kind = *dice.of(&["", "=org", "=other"]);
        let mut finds = vec![
            format!("{one}: scan {wide}{kind}"),
            format!("{there}: scan {full}"),
        ];
        if dice.below(2) == 0 {
            finds.push(format!("{there}: scan {wide}{kind}"));
        }
        let from = dice.below(finds.len());
        finds.rotate_left(from);
        // One of them may be decided before the other is found.
        let early = (dice.below(3) == 0).then(|| finds.pop()).flatten();
        steps.extend(finds);
        const SAYS: [&str; 6] = [
            "not",
            "not-one",
            "keep",
            "keep-one",
            "replace",
            "replace-one",
        ];
        steps.push(format!(
            "{one}: {} {wide}#{}",
            dice.of(&SAYS),
            dice.below(2)
        ));
        steps.extend(early);
        for _ in 0..1 + dice.below(4) {
            let letter = [&one, &there][dice.below(2)];
            let words = [full, short, &wide][dice.below(3)];
            steps.push(match dice.below(8) {
                0 => format!("{letter}: undo"),
                1 => format!("{letter}: move {}", dice.below(3)),
                2 => format!("{letter}: all"),
                _ => format!("{letter}: {} {words}#{}", dice.of(&SAYS), dice.below(3)),
            });
        }
        return steps;
    }
    // No name in one letter, which then moves to where somebody may be meant.
    if letters.len() > 1 && dice.below(6) == 0 {
        let (full, short) = *dice.of(&[
            ("Sabine Müller", "Sabines"),
            ("Robert Stone", "Roberts"),
            ("Ann Lee", "Anns"),
            ("Maya Hart", "Harts"),
        ]);
        let project = 1 + dice.below(2);
        let title = *dice.of(&["", "", "Mr "]);
        return vec![
            format!("A: move {project}"),
            format!("B: move {}", 3 - project),
            format!("A: type {full} called."),
            format!("A: scan {full}"),
            "A: all".to_owned(),
            format!("B: type {title}{short} paid."),
            format!("B: mark {title}{short}"),
            format!("B: not {title}{short}"),
            format!("B: move {project}"),
        ];
    }
    // A lone word that two people have, said to be one of them in a letter, and
    // then in another one.
    if letters.len() > 2 && dice.below(4) == 0 {
        let (daniel, maya, hart) = *dice.of(&[
            ("Daniel Hart", "Maya Hart", "Hart"),
            ("Ann Lee", "Bob Lee", "Lee"),
            ("Олег Титов", "Антон Титов", "Титову"),
            ("Daniel Hart", "Daniel Lee", "Daniel"),
        ]);
        let project = 1 + dice.below(2);
        let mut steps: Vec<String> = (letters.iter())
            .map(|letter| format!("{letter}: move {project}"))
            .collect();
        // At times it comes in with the word replaced.
        let comes_later = dice.below(2) == 0;
        if comes_later {
            steps.push("C: move 0".to_owned());
        }
        // Or one of the two waits.
        let waits = dice.below(3) == 0;
        steps.extend([
            format!("A: type {daniel} met {maya}."),
            format!("A: scan {daniel}"),
            format!("A: scan {maya}"),
            match waits {
                true => format!("A: replace {daniel}"),
                false => "A: all".to_owned(),
            },
            format!("B: type {hart} called."),
            format!("B: scan {hart}"),
            "B: all".to_owned(),
            format!(
                "B: list-merge {hart}|{}",
                match waits {
                    true => daniel,
                    false => dice.of(&[daniel, maya]),
                }
            ),
            format!("C: type {hart} paid."),
            format!("C: scan {hart}"),
            "C: all".to_owned(),
        ]);
        if comes_later {
            steps.push(format!("C: move {project}"));
        }
        return steps;
    }
    let full = |m: &Mention| matches!(m.is, Is::Replaced(..)) && m.words.contains(' ');
    let names: Vec<_> = world.mentions(&one).into_iter().filter(full).collect();
    if names.is_empty() {
        return Vec::new();
    }
    let words = dice.of(&names).words.replace('\n', "\\n");
    let typed = format!("{one}: over {words}|She");
    match dice.below(5) {
        0 => {
            let project = world.letters[&one].project.unwrap_or_default();
            let Is::Replaced(number, ..) = names[0].is else {
                return Vec::new();
            };
            let words = &names[0].words.replace('\n', "\\n");
            vec![
                format!("{other}: move {project}"),
                format!("{other}: type {words} called."),
                format!("{other}: look"),
                format!("{one}: forget {number}"),
                format!("{other}: late"),
            ]
        }
        1 => vec![
            typed,
            format!("{one}: undo"),
            format!("{one}: move {}", dice.below(3)),
            format!("{one}: redo"),
        ],
        // An answer from before two were told apart, or combined.
        2 | 3 => {
            let Is::Replaced(number, ..) = dice.of(&names).is else {
                return Vec::new();
            };
            let aliases = sent_aliases(world, &one);
            let alias = |dice: &mut Dice| match aliases.is_empty() {
                true => "nothing".to_owned(),
                false => {
                    let alias = dice.of(&aliases).clone();
                    bare(&spelt(dice, &alias)).to_owned()
                }
            };
            let mut steps = vec![format!("{one}: save {}", says_all(dice, &aliases))];
            for _ in 0..2 + dice.below(4) {
                let nth = dice.below(2);
                let other = &dice.of(&names).words.replace('\n', "\\n");
                steps.push(match dice.below(6) {
                    0 | 1 => format!("{one}: new {words}#{nth}"),
                    2 => format!("{one}: same {words}#{nth}|{other}"),
                    3 => format!("{one}: unmerge {number}"),
                    4 => format!("{one}: give {other}#{nth}|{number}"),
                    _ => format!("{one}: tell {}|{number}", alias(dice)),
                });
            }
            steps
        }
        _ => {
            let project = world.letters[&one].project.unwrap_or_default();
            vec![
                format!("{other}: move {project}"),
                format!("{other}: type {words} called."),
                format!("{other}: scan {words}"),
                format!("{other}: new {words}"),
                typed,
                format!("{other}: not {words}"),
            ]
        }
    }
}

/// The aliases that a letter last left with.
fn sent_aliases(world: &World, letter: &str) -> Vec<String> {
    let mut copies = world.copies.iter().rev();
    let last = copies.find(|copy| copy.document.as_deref() == Some(letter));
    let all = last.into_iter().flat_map(|copy| &copy.aliases);
    (all.filter(|sent| !sent.stood.is_empty()))
        .map(|sent| format!("{}_{}", sent.label, sent.number))
        .collect()
}

/// An alias as an AI writes it: at times "person 1", or a word before it that
/// some label starts with.
fn spelt(dice: &mut Dice, alias: &str) -> String {
    match dice.below(6) {
        0 => alias.replace('_', " ").to_lowercase(),
        1 => format!("The {alias}"),
        2 => format!("Contact {alias}"),
        _ => alias.to_owned(),
    }
}

/// An answer that says each of `aliases`, and at times one again, perhaps in
/// another spelling.
fn says_all(dice: &mut Dice, aliases: &[String]) -> String {
    let mut all: Vec<_> = aliases.iter().map(|alias| spelt(dice, alias)).collect();
    if !aliases.is_empty() && dice.below(3) == 0 {
        let again = dice.of(aliases).clone();
        all.push(spelt(dice, &again));
    }
    format!("{}.", all.join(" met "))
}

pub fn step(world: &mut World, dice: &mut Dice) -> String {
    let letters: Vec<String> = world.letters.keys().cloned().collect();
    let letter = dice.of(&letters).clone();
    let seen = world.mentions(&letter);
    let words = |dice: &mut Dice| {
        if seen.is_empty() {
            return "nothing".to_owned();
        }
        let m = &seen[dice.below(seen.len())];
        let nth = seen
            .iter()
            .filter(|x| x.words == m.words && x.real.start < m.real.start);
        format!("{}#{}", m.words.replace('\n', "\\n"), nth.count())
    };
    let owner = world.owner(&letter);
    let real = world.letters[&letter].d.real_text();
    let known: Vec<Number> =
        (world.names.get(&owner)).map_or(Vec::new(), |n| n.iter().map(|x| x.0).collect());
    let number = |dice: &mut Dice| match known.is_empty() {
        true => 0,
        false => *dice.of(&known),
    };
    // Words that share some with a mention, or stand beside it.
    let beside = |dice: &mut Dice, m: &Mention| {
        let text = real.replace('\n', " \n ");
        let words: Vec<&str> = text.split(' ').collect();
        let own = m.words.split(' ').next().unwrap_or_default();
        let at = words.iter().position(|w| w.contains(own)).unwrap_or(0);
        let from = at.saturating_sub(dice.below(2)) + dice.below(2);
        let run = &words[from.min(words.len())..(from + 1 + dice.below(3)).min(words.len())];
        let run = run.join(" ");
        let run = run.trim_end_matches(['.', ',', ';', '?', ' ']).to_owned();
        let plain =
            !run.is_empty() && !run.contains(['|', '#', '=', '\n', '<', '>', ']', ';', ':']);
        let plain = plain && !run.split(' ').any(|w| ["Mr", "Ms", "Miss"].contains(&w));
        // Nor does a finder run past a format, though "Partner" may be a name.
        (plain && (run == "Partner" || !run.contains("Partner"))).then_some(run)
    };
    let names = world.names.get(&owner);
    let combined = names.is_some_and(|names| names.iter().any(|(_, name)| name.into.is_some()));
    let verb = match combined && dice.below(4) == 0 {
        true => "move",
        false => *dice.of(&VERBS),
    };
    let near = match dice.below(3) {
        0 if !seen.is_empty() => {
            let m = dice.of(&seen).clone();
            // No scan takes a list's marker for a part of the name.
            let bare = |run: String| run.trim_start_matches("- ").to_owned();
            beside(dice, &m).map(|run| (m, bare(run)))
        }
        _ => None,
    };
    let rest = match verb {
        "scan" | "mark" if near.is_some() => near.map(|(_, run)| run).unwrap_or_default(),
        "fix" if near.is_some() => near.map_or(String::new(), |(m, run)| {
            format!("{}|{run}", m.words.replace('\n', "\\n"))
        }),
        "scan" | "mark" => {
            let text = world.letters[&letter].d.real_text();
            let there: Vec<&str> = (NAMES.iter().flat_map(|forms| forms.iter()))
                .filter(|form| text.contains(**form))
                .copied()
                .collect();
            match there.is_empty() {
                true => "nothing".to_owned(),
                false => format!("{}#{}", dice.of(&there), dice.below(2)),
            }
        }
        "detect" => {
            let state = &world.letters[&letter].d.state;
            let mut found = crossing(&state.text, &state.places);
            found.extend(wrapped(&state.text));
            found.extend(full_lines(&state.text, &state.places));
            // Only the first name of a full one.
            let firsts = NAMES.iter().flat_map(|forms| forms.iter());
            let firsts = firsts.filter(|form| state.text.contains(**form));
            let firsts = firsts.filter_map(|form| Some(form.split_once(' ')?.0));
            let long = |first: &&str| first.chars().count() > 2 && !first.contains('.');
            found.extend(firsts.filter(long).map(str::to_owned));
            match found {
                all if all.is_empty() => "nothing".to_owned(),
                all => (dice.of(&all).trim_start_matches("- "))
                    .replace('\n', "\\n")
                    .replace('|', "¦"),
            }
        }
        "same" | "merge" => format!("{}|{}", words(dice), words(dice)),
        "give" => format!("{}|{}", words(dice), number(dice)),
        "add" => NAMES[dice.below(NAMES.len())][0].to_owned(),
        "list-merge" => format!("{}|{}", number(dice), number(dice)),
        "unmerge" | "forget" => number(dice).to_string(),
        "rename" => format!(
            "{}|{}",
            words(dice),
            dice.of(&[
                "TENANT",
                "Managing director",
                "Lee",
                "Smith-Jones",
                "Co tenant",
                "The person",
                "Contact person"
            ])
        ),
        "fix" => {
            let words = words(dice);
            let bare = words.split('#').next().unwrap_or_default().to_owned();
            let parts: Vec<&str> = bare.split(' ').collect();
            let from = dice.below(parts.len());
            let to = from + 1 + dice.below(parts.len() - from);
            format!("{words}|{}", parts[from..to].join(" "))
        }
        "over" | "after" => {
            let words = words(dice);
            let bare = words.split('#').next().unwrap_or_default();
            let cut = bare.chars().count().min(1 + dice.below(4));
            let part: String = match dice.below(2) {
                0 => bare.chars().take(cut).collect(),
                _ => bare.chars().skip(bare.chars().count() - cut).collect(),
            };
            format!(
                "{part}|{}",
                dice.of(&["x", "", " ", "Bob ", "Ann Lee", "."])
            )
        }
        "save" => says_all(dice, &sent_aliases(world, &letter)),
        "tell" => match sent_aliases(world, &letter) {
            all if all.is_empty() => "nothing|0".to_owned(),
            all => {
                let alias = dice.of(&all).clone();
                format!("{}|{}", bare(&spelt(dice, &alias)), number(dice))
            }
        },
        "type" => format!("{} called.", any_form(dice)),
        "move" => dice.below(3).to_string(),
        "all" | "undo" | "redo" | "copy" | "look" | "late" => String::new(),
        _ => words(dice),
    };
    format!("{letter}: {verb} {rest}")
        .trim_end_matches(' ')
        .to_owned()
}

/// Two words with a capital that Markdown or a line end parts, or one of them
/// an alias, as a finder that heeds none of it may take them for one name.
fn crossing(text: &str, places: &[Place]) -> Vec<String> {
    let words = super::world::tokens(text);
    let capital = |at: &Range<usize>| text[at.clone()].starts_with(char::is_uppercase);
    let parted = |at: Range<usize>| {
        let between = &text[at];
        let marks = ['*', '~', '`', '=', '|', ']', '[', '<', '\n'];
        !between.contains("<!--") && between.contains(marks)
    };
    let touching = |at: &Range<usize>| {
        let places = places.iter().map(|place| place.range.clone());
        let at = at.clone();
        places.filter(move |place| place.start < at.end && at.start < place.end)
    };
    let on_place = |at: &Range<usize>| touching(at).next();
    // The frames' own words, and titles.
    let own = [
        "Partner", "Monday", "What", "Who", "Tenant", "On", "We", "The", "Give", "Miss", "Mr", "Ms",
    ];
    let frame = |at: &Range<usize>| own.contains(&&text[at.clone()]);
    let name = |at: &Range<usize>| capital(at) && !frame(at);
    let pairs = words.windows(2).filter(|two| two.iter().all(name));
    let pairs = pairs.filter(|two| on_place(&(two[0].end..two[1].start)).is_none());
    // A step has one sign for an alias.
    let pairs = pairs.filter(|two| two.iter().all(|at| touching(at).count() < 2));
    pairs
        .filter(
            |two| match (on_place(&two[0]).is_some(), on_place(&two[1]).is_some()) {
                (false, false) => parted(two[0].end..two[1].start),
                (one, other) => one != other && !text[two[0].end..two[1].start].contains("<!--"),
            },
        )
        .map(|two| {
            let words = |at: &Range<usize>| match on_place(at) {
                Some(place) => {
                    let (before, after) = (at.start.min(place.start), at.end.max(place.end));
                    let (before, after) = (before..place.start, place.end..after);
                    format!("{}§{}", &text[before], &text[after])
                }
                None => text[at.clone()].to_owned(),
            };
            let between = &text[two[0].end..two[1].start];
            [&words(&two[0]), between, &words(&two[1])].concat()
        })
        .collect()
}

/// The names that stand over a line end, each whole.
fn wrapped(text: &str) -> Vec<String> {
    let forms = NAMES.iter().flat_map(|forms| forms.iter());
    let forms = forms.filter(|form| !form.starts_with('M') || form.starts_with("Ma"));
    let over = forms.flat_map(|form| {
        let ends = line_ends(form).into_iter();
        ends.flat_map(|at| {
            let (line, next) = (&form[..at.start], &form[at.end..]);
            [format!("{line}\n{next}"), format!("{line}\n> {next}")]
        })
    });
    // No finder ends in the middle of a word.
    let part = |c: char| c.is_alphanumeric() || is_combining_mark(c) || c == '_';
    over.filter(|form| {
        (text.find(form.as_str())).is_some_and(|at| {
            !text[..at].ends_with(part) && !text[at + form.len()..].starts_with(part)
        })
    })
    .collect()
}

fn any_form(dice: &mut Dice) -> &'static str {
    let who = dice.below(NAMES.len());
    dice.of(NAMES[who])
}

/// What a reader sees of it, whatever formats it.
fn seen_letters(text: &str) -> String {
    // Nobody sees where a link goes, nor a tag.
    let text = without_targets(text).replace("<b>", "").replace("</b>", "");
    text.nfc().filter(|c| c.is_alphanumeric()).collect()
}

/// The same in any order: "Петрова Анна".
fn bag(words: &str) -> Vec<String> {
    let mut all = stems(words);
    all.sort();
    all
}

/// Whether `said` is the whole name `own` in the plural, by the stems of both:
/// "Смирнова Аннах", "Иван Петров" of "Иван Петр", "Анна Громовых".
fn are_many(own: &[String], said: &[String]) -> bool {
    let many = |a: &String, b: &String| {
        let end = b.strip_prefix(&a[..]);
        end.is_some_and(|end| ["", "ов", "ев", "ых", "ам", "ами", "ах"].contains(&end))
    };
    own.len() > 1 && own.len() == said.len() && own.iter().zip(said).all(|(a, b)| many(a, b))
}

/// Whether `label` says a name, or a word of a person's.
fn says(label: &str, words: &str, person: bool) -> bool {
    let label: Vec<String> = label
        .split(['_', ' ', '-'])
        .map(str::to_uppercase)
        .collect();
    let letters = |w: &str| -> String { w.chars().filter(|c| c.is_alphabetic()).collect() };
    let whole = letters(words).to_uppercase();
    // "Ms Lee" says "Lee", and so does "Leeова", which is of two scripts.
    let bare = stems(words).concat().to_uppercase();
    let latin = |w: &str| {
        w.split(|c| c > '\u{250}')
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    // "Ann Lee+lee@x.invalid" says "Lee", and so does "Lee.e", but not "Le.e".
    let mut single = (words.split([' ', '-', '+', '.']))
        .map(|w| letters(w.trim_end_matches("'s").trim_end_matches("\u{2019}s")));
    let says = |w: &str| {
        w.chars().count() > 2
            && w.starts_with(char::is_uppercase)
            && label.contains(&w.to_uppercase())
    };
    // What a mark glues to a word makes another word of it.
    let bare = if words.contains('\u{200e}') {
        whole.clone()
    } else {
        bare
    };
    // "CO_TENANT" says the firm "Tenant".
    has_run(&label, &whole)
        || has_run(&label, &bare)
        || person && single.any(|w| says(&w) || latin(&w).iter().any(|w| says(w)))
}

/// Whether some of `label`'s words that follow each other are `word`.
fn has_run(label: &[String], word: &str) -> bool {
    let mut runs = (0..label.len()).flat_map(|from| (from..label.len()).map(move |to| from..=to));
    word.chars().count() > 1 && runs.any(|run| label[run].concat() == word)
}

/// Whether `label` says all that is Latin in a name that has another word, too:
/// mdoc reads "Студия Design" as "Design" there, and refuses once too often
/// (#2275).
fn says_its_latin(label: &str, words: &str) -> bool {
    let latin = |w: &str| -> String { w.nfd().filter(char::is_ascii_alphabetic).collect() };
    let other = |w: &str| w.contains(char::is_alphabetic) && latin(w).is_empty();
    let label: Vec<String> = label.split('_').map(str::to_uppercase).collect();
    words.split_whitespace().any(other) && has_run(&label, &latin(words).to_uppercase())
}

/// The lowercase stems of a name's words, its title aside: rough, for the
/// names above only.
/// The titles in the texts of the search.
const TITLES: [&str; 5] = ["mr", "ms", "mrs", "mx", "miss"];

/// Two and three full lines of `text` in a row, as a model may read them as one
/// name, and as a firm's: of names, with no alias.
fn full_lines(text: &str, places: &[Place]) -> Vec<String> {
    let mut at = 0;
    let lines = text.split('\n').map(|line| {
        at += line.len() + 1;
        let own = at - line.len() - 1..at - 1;
        let alias = (places.iter()).any(|p| p.range.start < own.end && own.start < p.range.end);
        let words = line.split_whitespace();
        let words: Vec<_> = (words.filter(|word| ![">", "-", "van"].contains(word))).collect();
        let name = |word: &&str| word.starts_with(|c: char| c.is_uppercase() || "«12&".contains(c));
        let names = (1..=5).contains(&words.len()) && words.iter().all(name);
        (own, !alias && names && !line.contains('\u{200e}'))
    });
    let lines: Vec<_> = lines.collect();
    let runs = [2, 3].into_iter().flat_map(|n| lines.windows(n));
    let runs = runs.filter(|run| run.iter().all(|(_, names)| *names));
    let runs = runs.map(|run| {
        let run = &text[run[0].0.start..run[run.len() - 1].0.end];
        let run = run.trim_start_matches(['>', ' ', '-']);
        run.trim_end_matches([' ', ',', '.'])
    });
    runs.flat_map(|run| [format!("{run}=org"), run.to_owned()])
        .collect()
}

fn stems(words: &str) -> Vec<String> {
    stems_of(words, true)
}

/// `words` with a Latin letter that looks like a Cyrillic one as that one in a
/// word that has a letter only Cyrillic has, and the other way round; but
/// "Smith" with a Cyrillic "у" may be Smith with a Russian ending.
fn unmixed(words: &str) -> String {
    let letter = |c: char| c.is_alphabetic() || is_combining_mark(c);
    let latin = |c: char| c < '\u{250}';
    let like = |c: char| {
        let pair = LOOKALIKES.iter().find(|(a, b)| c == *a || c == *b);
        pair.map(|&(a, b)| if c == a { b } else { a })
    };
    let runs = words.split_inclusive(|c| !letter(c));
    runs.map(|run| {
        let own = |is: bool| {
            let mut letters = run.chars().filter(|c| c.is_alphabetic());
            letters.any(|c| latin(c) == is && like(c).is_none())
        };
        let to = own(true);
        let fold = |c: char| like(c).filter(|_| latin(c) != to).unwrap_or(c);
        let mut end = (run.chars().filter(|c| c.is_alphabetic())).skip_while(|c| latin(*c));
        let ending = to && end.all(|c| !latin(c));
        match to == own(false) || ending {
            true => run.to_owned(),
            false => run.chars().map(fold).collect(),
        }
    })
    .collect()
}

/// "Анну" of "[Анну](https://x.invalid)".
fn without_targets(words: &str) -> String {
    let mut parts = words.split("](");
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |said, part| {
        said + part.split_once(')').map_or(part, |(_, rest)| rest)
    })
}

/// `apart`: letters of two scripts are two words.
fn stems_of(words: &str, apart: bool) -> Vec<String> {
    let latin = |c: char| c < '\u{250}';
    let mut bare = String::new();
    let words = on_one_line(&without_targets(words))
        .replace("<b>", "")
        .replace("</b>", "")
        .replace("'s", "")
        // The frames' own word, which the matcher takes for a part of the name.
        .replace("_\u{200e}and", "")
        .replace("\u{200e}and", "")
        .replace('\u{200e}', "");
    for c in unmixed(&words)
        .chars()
        .map(|c| if "._«»".contains(c) { ' ' } else { c })
        // Of what is typed right before a quote's mark: "Lee> M".
        .filter(|c| !"[*,;&?~=`>".contains(*c))
    {
        if apart
            && (bare.chars().next_back())
                .is_some_and(|b| b.is_alphabetic() && c.is_alphabetic() && latin(b) != latin(c))
        {
            bare.push(' ');
        }
        bare.push(c);
    }
    let bare: String = bare.nfc().collect();
    let all = bare
        .split_whitespace()
        .map(|w| w.trim_end_matches('\'').to_lowercase())
        // The mark of a list item is no word, wherever that is pasted.
        .filter(|w| !matches!(&w[..], "" | "-") && !TITLES.contains(&w.as_str()))
        // One legal form.
        .map(|w| if w == "limited" { "ltd".into() } else { w });
    all.map(|w| {
        let russian = w.chars().any(|c| ('а'..='я').contains(&c));
        let long = w.chars().count();
        let endings = ["ого", "ому", "ая", "ую", "ой"];
        let like_adjective = endings.iter().find_map(|end| w.strip_suffix(end));
        let ending = match like_adjective.filter(|stem| *stem == "толст") {
            Some(stem) => stem,
            None => w.trim_end_matches(['а', 'ы', 'у', 'е', 'о', 'й']),
        };
        let ending = if ending == "кравц" {
            "кравец"
        } else {
            ending
        };
        match russian && long > 3 {
            true => ending.to_owned(),
            false if ["müllers", "harts", "roberts"].contains(&&w[..]) => {
                w.trim_end_matches('s').to_owned()
            }
            false => w,
        }
    })
    .collect()
}

/// `words` with a word that a hyphen breaks at a line end whole: "Whitlock".
fn broken(words: &str) -> Option<String> {
    let (before, after) = words.split_once("-\n")?;
    let after = after.trim_start_matches(['>', ' ']);
    (after.starts_with(char::is_lowercase)).then(|| format!("{before}{after}"))
}

/// Whether one may be the other in full.
fn may_be(a: &str, b: &str) -> bool {
    one_of(a, b, true)
}

/// See [`stems_of`].
fn one_of(a: &str, b: &str, apart: bool) -> bool {
    // "Whit-\nlock" is a broken word, or has a hyphen.
    if let Some((whole, other)) = [(a, b), (b, a)]
        .into_iter()
        .find(|(w, _)| broken(w).is_some())
    {
        let read = [broken(whole).unwrap_or_default(), on_one_line(whole)];
        return read.iter().any(|read| one_of(read, other, apart));
    }
    // What typing left of two addresses: ".lee@x.invalid", "+lee@x.invalid".
    let [a, b] = [a, b].map(|w| w.trim_start_matches(['.', '+']));
    // An address in a longer name is words of it.
    let split = |w: &str| match a.contains(' ') || b.contains(' ') {
        true => stems_of(&w.replace("</b>", "").replace(['@', '+', '/'], " "), apart),
        false => stems_of(w, apart),
    };
    let (a, b) = (split(a), split(b));
    let (short, full) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let within = |one: &[String], other: &[String]| {
        one.iter().all(|w| {
            let initial = |a: &str, b: &str| a.chars().count() == 1 && b.starts_with(a);
            (other.iter()).any(|f| f == w || initial(w, f) || initial(f, w))
        })
    };
    // The "т" of "Harт" isn't both words of "Тамара Толстая".
    within(&short, &full) && (short.len() < full.len() || within(&full, &short))
}

/// Whether `long` is the full name or address `name` with something typed
/// right beside it: "invalidAnn Lee", "+lee@x.invalid".
fn glued(long: &str, name: &str) -> bool {
    let apart = |before: Option<char>, after: Option<char>| match (before, after) {
        (Some(before), Some(after)) => {
            !before.is_alphanumeric()
                || !after.is_alphanumeric()
                || before.is_lowercase() && after.is_uppercase()
        }
        _ => true,
    };
    let last = |text: &str| text.chars().next_back();
    let first = |text: &str| text.chars().next();
    stems(name).len() > 1
        && ((long.strip_suffix(name)).is_some_and(|rest| apart(last(rest), first(name)))
            || (long.strip_prefix(name)).is_some_and(|rest| apart(last(name), first(rest))))
}

/// Whether `full` says all that `words` do.
fn fuller(full: &str, words: &str) -> bool {
    may_be(full, words) && stems(full).len() >= stems(words).len()
}

/// Whether `full`, put under a name by hand, says more of it than its own
/// `words`: each of them, or the word that an initial of them stands for. An
/// address says no more of a name. `sure`: letter for letter, and no less than
/// a written-out word of a person's name or two of another's.
fn says_more_of(full: &str, words: &str, person: bool, sure: bool) -> bool {
    let letters = |text: &str| -> Vec<String> {
        let lower = text.split_whitespace().map(str::to_lowercase);
        let bare = lower.map(|w| w.trim_matches(['.', ',', ';']).to_owned());
        bare.filter(|w| !w.is_empty() && !TITLES.contains(&w.as_str()))
            .collect()
    };
    // "A" of "A Hart" is read as a word, and may be an initial; so is "И".
    let mut own = (words.split_whitespace())
        .map(str::to_lowercase)
        .skip_while(|w| TITLES.contains(&w.trim_matches('.')));
    let opens = own.next().is_some_and(|w| w == "a" || w == "и")
        && own
            .next()
            .is_some_and(|w| w.trim_matches('.').chars().count() > 1);
    if sure && opens {
        return false;
    }
    // The hyphen of a "Barrow-" that a line end cuts off is no letter of it.
    let read = |text: &str| -> Vec<String> {
        let all = if sure { letters(text) } else { stems(text) };
        let all = all.iter().map(|w| w.trim_end_matches('-').to_owned());
        all.filter(|w| !w.is_empty()).collect()
    };
    let (mut left, words) = (read(full), read(words));
    let long = |all: &[String]| all.iter().filter(|w| w.chars().count() > 1).count();
    let enough =
        !sure || long(&words) > 0 && (person || long(&left) > 1) && left.len() > words.len();
    // The written-out words first: "A" of "A Ann" is not her Ann.
    let (initials, whole): (Vec<_>, Vec<_>) = (words.iter()).partition(|w| w.chars().count() == 1);
    let whole = whole.into_iter().map(|w| (w, false));
    let mut each = whole.chain(initials.into_iter().map(|w| (w, true)));
    let all = each.all(|(word, initial)| {
        // Bob may be short for Robert, and Dan for Daniel.
        let nick = |w: &String| {
            let short = [("bob", "robert"), ("dan", "daniel")];
            !sure && person && short.contains(&(word.as_str(), w.as_str()))
        };
        // "Leeds" may be Leed's.
        let with_s = |w: &String| !sure && person && word.strip_suffix('s') == Some(w);
        let is = |w: &String| {
            w == word || initial && w.starts_with(word.as_str()) || nick(w) || with_s(w)
        };
        let hit = left.iter().position(is);
        hit.map(|at| left.remove(at)).is_some()
    });
    enough && all && !full.contains('@')
}

pub const LEGAL_FORMS: [&str; 3] = [" Ltd", " Limited", " LLP"];

/// What the firm "Elm Row Ltd" is known as without its legal form; "Elmstead"
/// alone is nothing known.
fn without_form(words: &str) -> Option<&str> {
    let bare = LEGAL_FORMS
        .iter()
        .find_map(|form| words.strip_suffix(form))?;
    (bare == "Elm Row").then_some(bare)
}

/// The words of a firm without its legal form, and that form.
fn firm(words: &[String]) -> (BTreeSet<String>, Option<String>) {
    let form = |w: &&String| ["ltd", "llp", "ооо"].contains(&w.as_str());
    let bare = words.iter().filter(|w| !form(w)).cloned().collect();
    (bare, words.iter().find(form).cloned())
}

/// The legal form in the words of `place`, or right beside it in `text`: a
/// Latin one after the name, "ООО" before it, with quotes on one line.
fn form_at(text: &str, place: &Place) -> Option<&'static str> {
    let (before, after) = (&text[..place.range.start], &text[place.range.end..]);
    let words = place.words.as_deref()?;
    let latin = LEGAL_FORMS.iter().find(|form| {
        let next = after.strip_prefix(**form);
        let ends = |rest: &str| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '-');
        words.ends_with(**form) || next.is_some_and(ends)
    });
    let quoted = before.ends_with("ООО «") && after.lines().next()?.contains('»');
    // "ООО «Кедр» Ltd" is none of the two alone.
    if latin.is_some() && (quoted || words.contains("ООО")) {
        return None;
    }
    match latin {
        // Limited is Ltd.
        Some(&" LLP") => Some("LLP"),
        Some(_) => Some("Ltd"),
        None => (quoted || before.ends_with("ООО ") || words.starts_with("ООО ")).then_some("ООО"),
    }
}

/// What the firm at `place`, one of `places`, takes wrongly: the form of another
/// one before it, or one end of a name of `known` and not the other.
fn wrongly_taken(
    text: &str,
    places: &[Place],
    place: &Place,
    known: &BTreeSet<&str>,
) -> Option<String> {
    let words = place.words.as_deref()?;
    let form = |form: &&str| words.starts_with(&format!("{} ", form.trim()));
    if LEGAL_FORMS.iter().any(form) {
        return Some("another firm's form".to_owned());
    }
    // As it was written, as the other end has an alias of its own.
    let (mut before, mut at) = (String::new(), 0);
    for one in places
        .iter()
        .filter(|one| one.range.end <= place.range.start)
    {
        before += &text[at..one.range.start];
        before += one.words.as_deref().unwrap_or_default();
        at = one.range.end;
    }
    before += &text[at..place.range.start];
    let cut = |name: &&&str| {
        let mut ends = name.match_indices(' ').map(|(at, _)| at + 1);
        ends.any(|at| before.ends_with(&name[..at]) && words.starts_with(&name[at..]))
    };
    let cut = known.iter().find(cut).filter(|_| words.contains(" & "));
    cut.map(|name| format!("half of {name:?}"))
}

/// Whether `word` of the name `line` says who it is: "Van" only opens one, and
/// "Sie" is in none.
fn says_who(word: &str, line: &str) -> bool {
    let line = line.to_lowercase();
    let mut own = line.split(' ').skip_while(|w| TITLES.contains(w));
    word != "Sie" && (word != "Van" || own.next() == Some("van"))
}

/// Whether both say one firm, one of them without its legal form: a lone word
/// says nothing then.
fn one_firm(a: &[String], b: &[String]) -> bool {
    let ((a, form), (b, other)) = (firm(a), firm(b));
    a == b && a.len() > 1 && form.is_some() != other.is_some()
}

/// The title right before a name: "Ms" of "Ms PERSON_3".
fn title(before: &str, words: &str) -> Option<bool> {
    let marks = |c: char| "*_[~`=".contains(c);
    let before = before.trim_end_matches("<b>").trim_end_matches(marks);
    // Of "Mr Ann Lee", with a full stop typed over the "Ann ".
    let before = before
        .strip_suffix(" .")
        .map_or(before, |title| &before[..title.len() + 1]);
    // "Mr" in the line above, both lines in a quotation.
    let before = (before.rsplit_once('\n'))
        .filter(|(_, line)| line.starts_with('>') && line.chars().all(|c| "> ".contains(c)))
        .map_or(before, |(above, _)| &before[..above.len() + 1]);
    let own = words.split(' ').next().unwrap_or_default();
    let last = before.strip_suffix([' ', '\n']).and_then(|text| {
        let word = text.rsplit(char::is_whitespace).next()?;
        // Also where a quotation begins with it.
        Some(word.trim_matches(|c| marks(c) || "\"“„«".contains(c)))
    });
    let woman = |word: &str| match word.trim_start_matches("<b>") {
        "Ms" | "Miss" | "Mrs" => Some(true),
        "Mr" => Some(false),
        _ => None,
    };
    woman(own).or_else(|| woman(last?))
}

/// Whether a new document that says only `words` is held back.
fn knows(world: &mut World, owner: &Owner, words: &str) -> bool {
    // What a quoted mail wraps stands in one.
    let quote = if words.contains("\n>") { "> " } else { "" };
    let mut d = new_document("new", &format!("{quote}{words}"));
    d.state.needs_scan = false;
    world.within(owner, |project, _| project.ready(&d).is_err())
}

type Kept = (Option<Number>, Option<String>, bool, bool, u32);

fn places(d: &Document) -> Vec<Kept> {
    (d.state.places.iter())
        .map(|p| {
            (
                Some(p.number),
                p.words.clone(),
                p.by_hand,
                p.corrected,
                p.id,
            )
        })
        .collect()
}

type Stood = BTreeMap<String, BTreeMap<Number, BTreeSet<u32>>>;

/// Who a letter's aliases stood for when it went out.
struct Sent {
    letter: String,
    text: String,
    /// Under each alias, who stood there and where.
    stood: Stood,
    /// Where each of them ends in the text.
    ends: BTreeSet<usize>,
}

impl Sent {
    /// Whether the letter's own words say `alias` too.
    fn says_itself(&self, alias: &str) -> bool {
        let text = self.text.to_uppercase();
        let digit = |c: char| c.is_ascii_digit();
        let ends = |at: &usize| !text[at + alias.len()..].starts_with(digit);
        // CONTACT_PERSON_1 is no PERSON_1.
        let starts = |at: &usize| !text[..*at].ends_with('_');
        let said = text.match_indices(alias).map(|(at, _)| at);
        let said = said.filter(ends).filter(starts);
        // Of other words it keeps no letter: "FORM_2" may be a TENANT_2.
        let label = alias.rsplit('_').nth(1).unwrap_or_default();
        let plain = |alias: &str| {
            let token = |c: &Category| alias.starts_with(&format!("{}_", c.token()));
            Category::ALL.iter().any(token)
        };
        if !label.is_empty() && !plain(alias) {
            let number = &alias[alias.rfind('_').unwrap_or_default()..];
            let part = |c: char| c.is_alphabetic() || c == '_';
            // Its own words, not what mdoc put there: "ОРЛОPERSON_1" is an
            // alias beside a letter, "xPERSON_1" may be the user's.
            let all = self.text.match_indices(number);
            let all = all.filter(|(at, _)| !self.ends.contains(&(at + number.len())));
            let mut own = all.filter_map(|(at, _)| {
                let after = &self.text[at + number.len()..];
                let before = &self.text[..at];
                // "FOR._2" has no label.
                let label = !after.starts_with(digit) && before.ends_with(char::is_alphabetic);
                let from = before.trim_end_matches(part).len();
                label.then(|| before[from..].trim_start_matches('_').to_uppercase())
            });
            // "ORG_1" is no other label's.
            return own.any(|label| Category::ALL.iter().all(|c| c.token() != label));
        }
        let places = self.stood.get(alias).into_iter().flat_map(BTreeMap::values);
        said.count() > places.map(BTreeSet::len).sum()
    }
}

/// "The PERSON_1" without what is before it.
fn bare(alias: &str) -> &str {
    let alias = alias.strip_prefix("The ").unwrap_or(alias);
    alias.strip_prefix("Contact ").unwrap_or(alias)
}

/// "person 1" as mdoc writes it.
fn strict(alias: &str) -> String {
    alias.replace(' ', "_").to_uppercase()
}

/// Whether a blank is before the number: "Tenant 3" may be three of something,
/// so nobody is read there until the user says who.
fn may_count(alias: &str) -> bool {
    let number = alias.rfind(|c: char| !c.is_ascii_digit());
    number.is_some_and(|at| alias[at..].starts_with([' ', '\u{a0}']))
}

/// A saved answer to a letter: whom each alias read when it came, or whom the
/// user said since.
struct Saved {
    at: usize,
    letter: String,
    reads: BTreeMap<String, Option<Number>>,
    told: BTreeSet<String>,
}

type Pairs = BTreeSet<(Number, String)>;

/// Who stood in a letter once, under which words, and was not said to be no
/// name there; and the same for each step of its Undo and Redo.
#[derive(Default)]
struct Past {
    now: Pairs,
    undo: Vec<Pairs>,
    redo: Vec<Pairs>,
}

/// What a Project must know, by a plain list of what the user did.
#[derive(Default)]
struct Known {
    letters: BTreeMap<String, Past>,
    /// Of a letter that was moved away.
    gone: Vec<(Owner, String, Number, String)>,
    /// By Add name.
    added: Vec<(Owner, Number, String)>,
    /// What the last step said to be no name there.
    no: Option<(String, Pairs)>,
    /// All words that the user ever kept or called no name, by the letter.
    none: BTreeMap<String, BTreeSet<String>>,
    /// The letters in whose text the user typed over something.
    typed: BTreeSet<String>,
}

impl Known {
    fn follow(&mut self, world: &World, before: &World, letter: &str, act: &str) {
        let (verb, rest) = act.split_once(' ').unwrap_or((act, ""));
        let (from, to) = (before.owner(letter), world.owner(letter));
        let (was, now) = (&before.letters[letter].d, &world.letters[letter].d);
        self.no = None;
        if matches!(verb, "over" | "after") {
            self.typed.insert(letter.into());
        }
        let past = self.letters.entry(letter.into()).or_default();
        if verb == "undo" && now.undo.len() < was.undo.len() {
            let back = past.undo.pop().unwrap_or_default();
            past.redo.push(std::mem::replace(&mut past.now, back));
        } else if verb == "redo" && now.redo.len() < was.redo.len() {
            let back = past.redo.pop().unwrap_or_default();
            past.undo.push(std::mem::replace(&mut past.now, back));
        } else {
            if now.undo.len() > was.undo.len() {
                past.undo.push(past.now.clone());
                past.redo.clear();
            }
            let names = before.names.get(&from).cloned().unwrap_or_default();
            // Whose name the user corrects, and what it was; one still asked
            // about is nobody's yet.
            let (mut mid, mut no) = (before.clone(), Pairs::new());
            let named = rest.split('|').next().filter(|_| verb == "fix");
            if let Some(m) = named.and_then(|words| mid.mention(letter, words).ok())
                && matches!(m.is, Is::Replaced(..))
                && let Ok(number) = mid.named(letter, &m)
            {
                no.insert((number, m.words));
            }
            // Words that are no name are nobody's.
            let mut nobody: Vec<Vec<String>> = Vec::new();
            let none = self.none.entry(letter.into()).or_default();
            if verb == "leave" {
                nobody.push(bag(rest));
                none.insert(rest.replace("\\n", "\n"));
            } else if verb.starts_with("not")
                && let Ok(m) = mid.mention(letter, rest)
            {
                let all = match verb {
                    "not" => mid.left_alike(letter, &m),
                    _ => vec![m],
                };
                nobody.extend(all.iter().map(|m| bag(&m.words)));
                none.extend(all.into_iter().map(|m| m.words));
            } else if verb.starts_with("keep")
                && let Ok(m) = mid.mention(letter, rest)
            {
                // Of all that it was said of: "Александра Петрова", too.
                if verb == "keep" {
                    none.extend(mid.left_alike(letter, &m).into_iter().map(|m| m.words));
                }
                none.insert(m.words);
            }
            let mid = &mid.letters[letter].d.state.places;
            let steps = was.state.places.iter().map(|p| (p, mid));
            for (p, now) in steps.chain(mid.iter().map(|p| (p, &now.state.places))) {
                let Some(words) = &p.words else { continue };
                if now.iter().any(|n| n.id == p.id && n.words == p.words) {
                    continue;
                }
                let pair = (p.number, words.clone());
                if verb.starts_with("not") || verb == "leave" {
                    nobody.push(bag(words));
                } else if !no.contains(&pair) {
                    past.now.insert(pair);
                }
            }
            let root = |(n, words): &(Number, String)| (names.root(*n), words.clone());
            let no: Pairs = no.iter().map(root).collect();
            past.now
                .retain(|pair| !no.contains(&root(pair)) && !nobody.contains(&bag(&pair.1)));
            self.no = Some((letter.into(), no));
        }
        let names = world.names.get(&to).cloned().unwrap_or_default();
        match verb {
            "add" => {
                let held = |name: &Name| name.known().any(|held| held.words == rest);
                let number = names.iter().find(|(_, name)| held(name)).map(|(n, _)| n);
                (self.added).push((to, number.unwrap_or_default(), rest.to_owned()));
            }
            "move" => {
                (self.gone).retain(|(owner, id, ..)| (owner, &id[..]) != (&to, letter));
                match from {
                    Owner::Letter(_) => {
                        let mine = self.added.iter_mut().filter(|(owner, ..)| *owner == from);
                        mine.for_each(|(owner, ..)| *owner = to.clone());
                    }
                    Owner::Project(_) => {
                        let past = self.letters[letter].now.iter().cloned();
                        let places = was.state.places.iter();
                        let past =
                            past.chain(places.filter_map(|p| Some((p.number, p.words.clone()?))));
                        let gone = past.map(|(n, words)| (from.clone(), letter.into(), n, words));
                        self.gone.extend(gone);
                    }
                }
            }
            "forget" => {
                let there = |n: Number| names.get(n).is_some();
                for id in world.letters_of(&to) {
                    let past = self.letters.entry(id.clone()).or_default();
                    past.now.retain(|(n, _)| there(*n));
                    if world.letters[&id].d.undo.is_empty() && world.letters[&id].d.redo.is_empty()
                    {
                        past.undo.clear();
                        past.redo.clear();
                    }
                }
                self.gone
                    .retain(|(owner, _, n, _)| *owner != to || there(*n));
                self.added.retain(|(owner, n, _)| *owner != to || there(*n));
            }
            _ => {}
        }
    }

    /// Whether the user kept each word at `at` of `d`, or called it no name:
    /// alone, in this very name, or in longer words that are a name of `whose`
    /// themselves, whose words they are. "Hart" in "tenant Hart" is not said to
    /// be none, nor is Daniel's in "Maya Hart". After a move it counts only
    /// where no other letter has a name by those words.
    fn none_there(
        &self,
        d: &Document,
        owner: &Owner,
        at: &Range<usize>,
        full: &[(&str, &str, Number, bool)],
        whose: Number,
    ) -> bool {
        let text = d.real_text();
        let real = |at: &Range<usize>| real(d, at.start)..real(d, at.end);
        let mut name = real(at);
        // "Петров" of "Петров-Водкин" is asked about as that word, over a line
        // end, too.
        let part = |c: char| c.is_alphanumeric() || is_combining_mark(c) || c == '-';
        if let Some(rest) = text[name.end..].strip_prefix("-\n") {
            let next = rest.trim_start_matches(['>', ' ']);
            let len = next.find(|c| !part(c)).unwrap_or(next.len());
            let end = text.len() - next.len() + len;
            // But small letters there are an ending to mdoc: "Ann Barrow" of
            // "Ann Barrow-\nin-Furness" is asked about, and has its answer, as
            // that, unless somebody is known by all of it.
            let wide = d.state.wide.iter().filter(|wide| wide.said_in.is_some());
            let wide = wide.map(|at| d.state.real(at.range.start)..d.state.real(at.range.end));
            let left = d.state.left.iter().filter(|left| left.said_in.is_some());
            let mut said = left.map(|left| real(&left.range)).chain(wide);
            let last = stems(&text[name.start..end]).pop();
            let is_known = (full.iter()).any(|(_, words, ..)| {
                last.as_ref()
                    .is_some_and(|last| stems(words).contains(last))
            });
            let ending = next.starts_with(char::is_lowercase)
                && !is_known
                && said.any(|said| said.start <= name.start && said.end == name.end);
            if !ending {
                name.end = end;
            }
        }
        let before = text[..name.start].trim_end_matches(['>', ' ']);
        if before.ends_with("-\n") {
            let before = &before[..before.len() - 1];
            name.start = before.trim_end_matches(part).len();
        }
        for word in tokens(&text) {
            if word.start < name.end && name.start < word.end {
                if text[word.start..name.start.max(word.start)].ends_with('-') {
                    name.start = word.start;
                }
                let rest = &text[name.end.min(word.end)..word.end];
                if rest.starts_with('-') {
                    let part = |c: char| c.is_alphanumeric() || is_combining_mark(c) || c == '-';
                    name.end += rest.find(|c| !part(c)).unwrap_or(rest.len());
                }
            }
        }
        // Also longer words in which something was decided since.
        let wide = d.state.wide.iter().filter(|wide| wide.said_in.is_some());
        let wide = wide.map(|wide| {
            let (start, end) = (wide.range.start, wide.range.end);
            (d.state.real(start)..d.state.real(end), &wide.said_in)
        });
        let left: Vec<_> = (d.state.left.iter())
            .map(|left| (real(&left.range), &left.said_in))
            .chain(wide)
            .collect();
        // Typing takes away what was said of the words that it changes: one that
        // ends inside a word was said after it.
        let mid = |at: usize| tokens(&text).iter().any(|w| w.start < at && at < w.end);
        let own = real(at);
        let mut around =
            (left.iter()).filter(|(said, _)| said.start <= own.start && own.end <= said.end);
        if let Some((said, _)) = around.find(|(said, _)| mid(said.start) || mid(said.end)) {
            name = name.start.max(said.start)..name.end.min(said.end);
        }
        let nothing = BTreeSet::new();
        let none = self.none.get(&d.id).unwrap_or(&nothing);
        // An answer about these very words here holds in this Project, also for
        // the "Петров" of "Петров-Водкин", whoever is added to its list later.
        let here = |said_in: &Option<String>| match (said_in, owner) {
            (Some(there), Owner::Project(id)) => id.to_string() == *there,
            (said_in, _) => said_in.is_some(),
        };
        let is_said = |one: &String| stems(one) == stems(&text[own.clone()]);
        if none.iter().any(is_said)
            && (left.iter()).any(|(said, said_in)| *said == own && here(said_in))
        {
            return true;
        }
        // `others`: in another letter; or else by the name of `whose`.
        let known = |words: &str, others: bool| {
            let said = stems(&unmixed(words));
            let mut full = (full.iter()).filter(|(id, _, who, _)| match others {
                true => *id != d.id,
                false => *who == whose,
            });
            // "Hart" is no short form of a "Daniel Harts" elsewhere.
            let raw = words.to_lowercase();
            let raw = raw.trim_end_matches("'s").to_owned();
            let own_s = |full: &str| {
                said.len() == 1
                    && (full.to_lowercase().split(' '))
                        .any(|w| w.strip_suffix('s') == Some(&raw[..]))
                    && !full.to_lowercase().split(' ').any(|w| w == raw)
            };
            full.any(|(_, full, _, is_firm)| {
                // With its legal form or without, it is one name.
                if *is_firm && firm(&said).0 == firm(&stems(full)).0 {
                    return true;
                }
                if *is_firm && said.len() == 1 && stems(full).len() > 1 {
                    return false;
                }
                if others && own_s(full) {
                    return false;
                }
                // "TАМАРА" may have a Latin "T".
                let looks = |words: &str| -> String {
                    let one = |c: char| {
                        LOOKALIKES
                            .iter()
                            .find(|(_, b)| c == *b)
                            .map_or(c, |(a, _)| *a)
                    };
                    let words = on_one_line(words).to_uppercase();
                    words.chars().map(one).collect()
                };
                if looks(full) == looks(words) {
                    return true;
                }
                // An address alone is nobody's name but its own.
                if full.contains('@') && !full.contains(' ') && !words.contains('@') {
                    return false;
                }
                // In "A. Mx. Lee" the "Mx" is one of the name's words.
                let mut named = false;
                let word = |w: &str| {
                    let title = TITLES.contains(&w.trim_matches('.').to_lowercase().as_str());
                    let own = named && title;
                    named |= !title;
                    match own {
                        true => format!("{}a", w.trim_matches('.')),
                        false => w.to_owned(),
                    }
                };
                // A name that goes over a line end after a hyphen is one word there.
                let full = &on_one_line(&unmixed(full));
                let full = &full
                    .split_whitespace()
                    .map(word)
                    .collect::<Vec<_>>()
                    .join(" ");
                let own = stems(full);
                // "Ann" is no word of "Daniel A. Hart".
                let initial = |w: &str| w.trim_matches('.').chars().count() == 1;
                let long: Vec<_> = full.split(' ').filter(|w| !initial(w)).collect();
                let long = long.join(" ");
                // Nor is a lone "Петрова" a "Петров", nor "Анны Петровой": in
                // "Ивана Петрова" it is his.
                let ends = |w: &str, all: &[&str]| {
                    let w = w.to_lowercase();
                    w.split(' ').any(|w| all.iter().any(|end| w.ends_with(end)))
                };
                let hers = |w: &str| ends(w, &["ова", "овой"]);
                let apart = stems(&long).len() == 1 && hers(&long) != hers(words);
                let two = |a: &str, b: &str| ends(a, &["ов"]) && ends(b, &["овой"]);
                let two = two(full, words) || two(words, full);
                match said.len() {
                    // "Петрова" may be his in a case, "Петровой" is hers only.
                    1 => {
                        !apart && !(others && two) && (stems(&long) == said || fuller(&long, words))
                    }
                    // "A. L." may be anybody's initials, as mdoc reads them.
                    _ if others && said.iter().all(|w| w.chars().count() == 1) => own == said,
                    _ => {
                        !two && (own == said
                            || are_many(&own, &said)
                            || own.len() > 1 && fuller(full, words))
                    }
                }
            })
        };
        let covers = |a: &Range<usize>, b: &Range<usize>| a.start <= b.start && b.end <= a.end;
        let whole = |said: &Range<usize>| {
            let beside = [said.start..name.start, name.end..said.end];
            let mut beside = beside.into_iter().filter(|at| at.start < at.end);
            beside.all(|at| stems(&text[at]).is_empty())
        };
        // No longer name reaches over words that the user corrected.
        let mut corrected = d.state.left.iter().filter(|left| left.corrected);
        if corrected.any(|left| {
            let own = real(&left.range);
            own.start < name.end && name.start < own.end && !covers(&own, &name)
        }) {
            return true;
        }
        // These very words, also where a part of them was marked since.
        let wide = d.state.wide.iter().filter(|wide| wide.said_in.is_some());
        let mut wide =
            wide.map(|wide| d.state.real(wide.range.start)..d.state.real(wide.range.end));
        let answered = |at: &Range<usize>| {
            none.iter()
                .any(|one| stems(one) == stems(&text[at.clone()]))
        };
        if wide.any(|at| at == name && answered(&at)) {
            return true;
        }
        // "Hart" of "Hart's".
        let mut words = (tokens(&text).into_iter())
            .map(|word| word.start.max(name.start)..word.end.min(name.end))
            .filter(|word| word.start < word.end)
            // Each part of "Петров-Водкин", which may be kept apart.
            .flat_map(|word| {
                let parts = text[word.clone()].split(|c: char| !c.is_alphanumeric());
                let at = |part: &str| part.as_ptr() as usize - text.as_ptr() as usize;
                // A title alone says nobody.
                let parts = parts.filter(|part| {
                    !part.is_empty() && !TITLES.contains(&part.to_lowercase().as_str())
                });
                parts.map(move |part| at(part)..at(part) + part.len())
            })
            .collect::<Vec<_>>();
        // Beside a surname that was left, an initial alone says nobody.
        let initial = |word: &Range<usize>| text[word.clone()].chars().count() == 1;
        if !words.iter().all(initial) {
            words.retain(|word| !initial(word));
        }
        // Nor does the legal form of a firm.
        let form = |word: &Range<usize>| firm(&stems(&text[word.clone()])).0.is_empty();
        if full.iter().any(|(_, _, who, firm)| *firm && *who == whose) && !words.iter().all(form) {
            words.retain(|word| !form(word));
        }
        words.into_iter().all(|word| {
            let mut here = left.iter().filter(|(at, _)| covers(at, &word));
            here.any(|(at, said_in)| {
                let said = &text[at.clone()];
                let moved = |there: &String| matches!(owner, Owner::Project(id) if id.to_string() != *there);
                let moved = said_in.as_ref().is_some_and(moved);
                let theirs = |words: &str| moved && known(words, true);
                let answered = none.iter().any(|one| stems(one) == stems(said));
                // Of what is left of longer words the user said only that those
                // are none.
                let longer = || {
                    let longer = none.iter().filter(|one| {
                        let mut there = text.match_indices(one.as_str());
                        there.any(|(from, _)| covers(&(from..from + one.len()), at))
                    });
                    longer.filter(|_| said_in.is_none()).any(|one| known(one, false))
                };
                // "о Верах" is a form of "Вера", too, also with a Latin "x".
                let many = || {
                    let one = |w: &str| {
                        let stem = w.strip_suffix("ах").or(w.strip_suffix("аx"));
                        stem.map(|w| format!("{w}а"))
                    };
                    let said = on_one_line(said);
                    let all = said.split(' ').map(|w| one(w).unwrap_or(w.to_owned()));
                    known(&all.collect::<Vec<_>>().join(" "), false)
                };
                answered && whole(at) && !theirs(said)
                    || (answered && (known(said, false) || many()) || longer())
                        && !theirs(said)
                        && !theirs(&text[name.clone()])
            })
        })
    }

    /// A new letter with any of it is held back, and what is no name isn't kept.
    fn check(&self, world: &mut World) -> Result<(), String> {
        if let Some((id, no)) = &self.no {
            let names = world.names[&world.owner(id)].clone();
            let mut once = world.letters[id].d.state.once.iter();
            if let Some(o) = once.find(|o| no.contains(&(names.root(o.number), o.words.clone()))) {
                return Err(format!("{:?}, no name in {id}, is kept there", o.words));
            }
        }
        for owner in world.names.keys().cloned().collect::<Vec<_>>() {
            let names = world.names[&owner].clone();
            let mut all = Pairs::new();
            for id in world.letters_of(&owner) {
                let nothing = Pairs::new();
                let past = self.letters.get(&id).map_or(&nothing, |past| &past.now);
                all.extend(past.iter().cloned());
                let places = world.letters[&id].d.state.places.iter();
                all.extend(places.filter_map(|p| Some((p.number, p.words.clone()?))));
            }
            let gone = self.gone.iter().filter(|(at, ..)| *at == owner);
            all.extend(gone.map(|(_, _, n, words)| (*n, words.clone())));
            let added = self.added.iter().filter(|(at, ..)| *at == owner);
            all.extend(added.map(|(_, n, words)| (*n, words.clone())));
            for (number, words) in &all {
                let is = |one: Category| {
                    let name = names.get(names.root(*number));
                    name.is_some_and(|name| name.category == one)
                };
                let person = is(Category::Person);
                // Each word of a person's full name is known with it.
                let long = |w: &&str| {
                    let one_script = w.is_ascii() || !w.contains(|c: char| c.is_ascii());
                    one_script
                        && w.chars().all(char::is_alphabetic)
                        && w.starts_with(char::is_uppercase)
                        && w.chars().count() > 2
                };
                let line = on_one_line(words);
                let each = line
                    .split(' ')
                    .filter(|w| says_who(w, &line))
                    .filter(|_| person && !words.contains("<!--"))
                    .filter(long);
                let bare = without_form(&line).filter(|_| is(Category::Organization));
                // One learned over a line end is known as it reads, too.
                let read = words.contains("-\n").then_some(&line[..]);
                for words in (std::iter::once(&words[..]).chain(read))
                    .chain(each)
                    .chain(bare)
                {
                    let says = !stems(words).is_empty() && !bare_alias(words);
                    if says && !knows(world, &owner, words) {
                        return Err(format!("{words:?} of {number} is known no more"));
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Judge {
    known: Known,
    turn: usize,
    sent: Vec<Sent>,
    saved: Vec<Saved>,
    /// Whether a step took "Partner" or "Monday", which stand in the frames
    /// right beside a format, for a name.
    partner: bool,
    /// Each number that a name ever had.
    given: BTreeSet<Number>,
    /// The words that ever stood under each.
    stood: BTreeMap<Number, BTreeSet<String>>,
    /// The words that the user ever said are a name, by the letter.
    fixed: BTreeMap<String, BTreeSet<String>>,
    /// What the user ever said is the same, by the letter.
    same: BTreeMap<String, Vec<Vec<String>>>,
    /// The same Vault, whose letters keep old aliases as long as they may.
    lazy: Option<World>,
    /// What the user did in each letter, and the legal form of each place there
    /// when mdoc put it.
    told: BTreeMap<String, Vec<String>>,
    forms: BTreeMap<(String, PlaceId), Option<&'static str>>,
    /// The words that were found or marked in each letter, and what stood before
    /// them there.
    picked: BTreeMap<String, Vec<(String, String)>>,
    /// The places of a name that such a find or mark parted.
    parted: BTreeSet<(String, PlaceId)>,
}

impl Judge {
    /// mdoc puts no two names that don't fit each other under one number.
    fn one_person_each(&mut self, world: &World) -> Result<(), String> {
        for (owner, names) in &world.names {
            let of = world.letters_of(owner);
            let texts: Vec<String> = (of.iter())
                .map(|id| on_one_line(&world.letters[id].d.real_text()))
                .collect();
            // What the user said is a name, though nothing was replaced yet.
            let fixed = |id: &String| {
                let d = &world.letters[id].d;
                let real = |one: &Find| d.state.real(one.range.start)..d.state.real(one.range.end);
                let finds = d.state.finds.iter().filter(|one| one.corrected);
                let kept = d.state.left.iter().filter(|left| left.corrected);
                let kept = kept.map(|left| d.state.text[left.range.clone()].to_owned());
                (finds.map(|one| d.real_text()[real(one)].to_owned()))
                    .chain(kept)
                    .collect::<Vec<_>>()
            };
            for id in &of {
                let all = self.fixed.entry(id.clone()).or_default();
                all.extend(fixed(id));
            }
            let fixed: Vec<&String> = of.iter().flat_map(|id| &self.fixed[id]).collect();
            let mut all: BTreeMap<Number, Vec<(&str, bool)>> = BTreeMap::new();
            for id in world.letters_of(owner) {
                for place in &world.letters[&id].d.state.places {
                    let words = place.words.as_deref().filter(|w| stems(w).len() > 1);
                    let by_mdoc = !place.by_hand && !place.corrected;
                    (self.stood.entry(place.number).or_default()).extend(place.words.clone());
                    all.entry(place.number)
                        .or_default()
                        .extend(words.map(|w| (w, by_mdoc)));
                }
            }
            for (number, words) in all {
                // "Ann Lee Ltd" is the firm "Ann Lee" of this number, whoever
                // else has it.
                let is_firm = names
                    .get(names.root(number))
                    .is_some_and(|name| name.category == Category::Organization);
                let by_form = |a: &str, b: &str| {
                    let mut stood = self.stood[&number].iter();
                    let other = firm(&stems(b)).1;
                    is_firm
                        && (other.is_none() || other == firm(&stems(a)).1)
                        && stood.any(|w| one_firm(&stems(a), &stems(w)) && may_be(w, b))
                };
                let mdoc = || {
                    words
                        .iter()
                        .filter(|(_, by_mdoc)| *by_mdoc)
                        .map(|(w, _)| *w)
                };
                for (a, b) in mdoc().flat_map(|a| mdoc().map(move |b| (a, b))) {
                    // Two short forms of one longer name are one person, also where
                    // it only stands in the text, or did.
                    let of = |full: &str, w: &str| fuller(full, w) && one_of(full, w, false);
                    let both = |full: &str| of(full, a) && of(full, b);
                    // Bob may be short for Robert.
                    let nick = |w: &str| w.replace("Bob", "Robert");
                    let robert = [a, b].iter().any(|w| w.contains("Robert"));
                    let mut full = NAMES.iter().flat_map(|forms| forms.iter());
                    if !(may_be(a, b) && one_of(a, b, false))
                        && !by_form(a, b)
                        && !by_form(b, a)
                        && !glued(a, b)
                        && !glued(b, a)
                        && !(robert && may_be(&nick(a), &nick(b)))
                        && !self.stood[&number]
                            .iter()
                            .chain(fixed.iter().copied())
                            .any(|w| both(w))
                        && !full.any(|w| both(w) && texts.iter().any(|text| text.contains(w)))
                    {
                        return Err(format!("{a:?} and {b:?} are both {number}"));
                    }
                }
            }
        }
        Ok(())
    }

    /// Remembers what the step `act` finds or marks in `letter`, as it was `before`.
    fn picks(&mut self, before: &World, letter: &str, act: &str) {
        let given = ["detect ", "scan ", "mark "];
        if let Some(words) = given.iter().find_map(|verb| act.strip_prefix(*verb)) {
            let words = words.replace("\\n", "\n");
            let text = before.letters.get(letter).map(|one| one.d.real_text());
            let text = text.unwrap_or_default();
            let parts = words.split('|').map(|part| {
                let part = part.split('=').next().unwrap_or_default();
                let (part, nth) = part.split_once('#').unwrap_or((part, "0"));
                let nth = nth.parse().unwrap_or(0);
                let at = text.match_indices(part).nth(nth);
                let before = at.map_or("", |(at, _)| &text[..at]);
                (part.to_lowercase(), before.to_lowercase())
            });
            let picked = self.picked.entry(letter.into()).or_default();
            picked.extend(parts.filter(|(part, _)| !part.is_empty()));
        }
    }

    /// Whether `number` has in `letter` the words `said`, which a find or a mark
    /// took with another firm's form: "Ltd "Lee has".
    fn has_form_of(&self, world: &World, letter: &str, number: Number, said: &str) -> bool {
        let form = |form: &&str| said.starts_with(&format!("{} \"", form.trim()));
        let words = said.to_lowercase();
        let mut picked = self.picked.get(letter).into_iter().flatten();
        let mut places = world.letters[letter].d.state.places.iter();
        LEGAL_FORMS.iter().any(form)
            && picked.any(|(one, _)| *one == words)
            && places.any(|p| p.number == number && p.words.as_deref() == Some(said))
    }

    /// A name with its legal form is a firm, and two forms are two firms, unless
    /// the user did something with those words in that letter.
    fn one_firm_each(&mut self, world: &World) -> Result<(), String> {
        for (owner, names) in &world.names {
            let mut all: BTreeMap<Number, (&str, &str)> = BTreeMap::new();
            let letters = world.letters_of(owner).into_iter();
            let places = letters.flat_map(|id| &world.letters[&id].d.state.places);
            let known: BTreeSet<&str> = places.filter_map(|one| one.words.as_deref()).collect();
            for id in world.letters_of(owner) {
                let state = &world.letters[&id].d.state;
                let told = self.told.get(&id).into_iter().flatten();
                // A firm that the user made the same as a person is so in the
                // whole Project.
                let of = world.letters_of(owner).into_iter();
                let others = of.flat_map(|id| self.told.get(&id).into_iter().flatten());
                let form = |act: &&String| LEGAL_FORMS.iter().any(|form| act.contains(form));
                let same = others.filter(|act| act.starts_with("same ")).filter(form);
                let told: Vec<_> = told.chain(same).map(|act| act.to_lowercase()).collect();
                for place in &state.places {
                    // What was typed beside it since is no part of it.
                    let key = (id.clone(), place.id);
                    let is_new = !self.forms.contains_key(&key);
                    let form = self.forms.entry(key);
                    let form = *form.or_insert_with(|| form_at(&state.text, place));
                    let Some(words) = &place.words else {
                        continue;
                    };
                    // Also "Luca" of "Lucas", any part that was marked or
                    // put in as a find, and what was typed over one.
                    let says = |act: &String, word: &str| {
                        let mut parts = act.split(|c: char| !c.is_alphanumeric());
                        let typed = act
                            .strip_prefix("over ")
                            .and_then(|act| act.split_once('|'));
                        act.contains(word)
                            || typed.is_some_and(|(_, new)| word.contains(new))
                            || parts.any(|part| {
                                match act.starts_with("mark ") || act.starts_with("scan ") {
                                    // "Ltd" alone says so only where it was picked.
                                    true => {
                                        let mut forms = LEGAL_FORMS.iter();
                                        !part.is_empty()
                                            && word.contains(part)
                                            && !forms.any(|form| form.trim().to_lowercase() == part)
                                    }
                                    false => part.len() > 2 && word.starts_with(part),
                                }
                            })
                    };
                    let mut own = stems(words).into_iter().chain([words.to_lowercase()]);
                    // What was picked took the form: "Ltd & Maya".
                    let picked = self.picked.get(&id).map_or(&[][..], |picked| picked);
                    let next = state.text[place.range.end..].trim_start().to_lowercase();
                    let here = words.to_lowercase();
                    let touches = |(part, before): &(String, String)| {
                        let mut forms = LEGAL_FORMS.iter().map(|form| form.trim().to_lowercase());
                        let mut inside = here.match_indices(&part[..]);
                        let beside = next.starts_with(part) && before.trim_end().ends_with(&here);
                        forms.any(|form| part.starts_with(&form))
                            && (part.contains(&here)
                                || inside.any(|(at, _)| before.ends_with(&here[..at]))
                                || beside)
                    };
                    if is_new && picked.iter().any(touches) {
                        self.parted.insert((id.clone(), place.id));
                    }
                    if place.by_hand
                        || place.corrected
                        || own.any(|word| told.iter().any(|act| says(act, &word)))
                        || picked.iter().any(touches)
                    {
                        continue;
                    }
                    let taken =
                        is_new.then(|| wrongly_taken(&state.text, &state.places, place, &known));
                    if let Some(taken) = taken.flatten() {
                        return Err(format!("{words:?} takes {taken} in {id}"));
                    }
                    let Some(form) = form else {
                        continue;
                    };
                    let name = names.get(names.root(place.number));
                    // A case number before "Ltd" is no firm.
                    let firm = [Category::Person, Category::Organization];
                    if name.is_some_and(|name| !firm.contains(&name.category)) {
                        continue;
                    }
                    // A find or a mark took "Ann Maria" out of "Ann Maria Lee Ltd", or
                    // it was asked about before "Lee" was known.
                    let found = world.letters[&id]
                        .found
                        .iter()
                        .map(|one| one.to_lowercase());
                    let picked = picked.iter().map(|(part, _)| part.clone());
                    let picked: Vec<_> = picked.chain(found).collect();
                    let halved = state.places.iter().any(|one| {
                        let other = names.get(names.root(one.number));
                        let gap = state.text.get(one.range.end..place.range.start);
                        other.is_some_and(|other| other.category == Category::Person)
                            && gap.is_some_and(|gap| !gap.is_empty() && gap.trim().is_empty())
                            && (one.words.as_ref()).is_some_and(|one| {
                                let all = on_one_line(&format!("{one} {words}"));
                                let mut long = NAMES.iter().flat_map(|forms| forms.iter());
                                let long =
                                    long.any(|name| **name == all) && all.split(' ').count() > 2;
                                let all = all.to_lowercase();
                                let part =
                                    |part: &String| part.len() < all.len() && all.contains(part);
                                long || picked.iter().any(part)
                            })
                    });
                    // The initial of "Orlov S\nV Ltd" is a line of its own.
                    let initial = words.rsplit_once('\n');
                    let halved =
                        halved || initial.is_some_and(|(_, last)| last.chars().count() == 1);
                    // Once it stands so, what the user does beside it changes nothing.
                    let halved = match halved {
                        true => {
                            self.parted.insert((id.clone(), place.id));
                            true
                        }
                        false => self.parted.contains(&(id.clone(), place.id)),
                    };
                    if !halved && name.is_some_and(|name| name.category == Category::Person) {
                        return Err(format!("{words:?} with {form:?} is a person in {id}"));
                    }
                    let (one, first) = all.entry(place.number).or_insert((form, words));
                    if *one != form {
                        return Err(format!("{first:?} and {words:?} are of one firm"));
                    }
                }
            }
        }
        Ok(())
    }

    /// Plays one step. An error is a broken rule.
    pub fn play(&mut self, world: &mut World, step: &str) -> Result<(), String> {
        let before = world.clone();
        let (letter, act) = step.split_once(": ").unwrap_or_default();
        let letter = letter.split('@').next().unwrap_or_default();
        let verb = act.split(' ').next().unwrap_or_default();
        let mut lazy = self.lazy.take().unwrap_or_else(|| World {
            lazy: true,
            ..world.clone()
        });
        let was = lazy.clone();
        let (done, late) = (world.step(step), lazy.step(step));
        if done != late {
            return Err(format!("with old aliases {late:?}, not {done:?}"));
        }
        match done {
            Ok(()) => {}
            Err(Stop::Broken(why)) => return Err(why),
            Err(_) => {
                *world = before;
                self.lazy = Some(was);
                return Ok(());
            }
        }
        same_when_read(&lazy, world)?;
        self.keeps(&before, letter, verb, act)?;
        self.known.follow(world, &before, letter, act);
        self.known.check(world)?;
        decides(world, &before, letter, act)?;
        nothing_bared(world, &before, letter, act)?;
        goes_to_its_own(world, &before, letter, act)?;
        knows_its_rests(world)?;
        leaves_just_that(world, &before, letter, act)?;
        replaces_just_that(world, &before, letter, act)?;
        asks_each_line(world, &before, letter, act)?;
        lives_as_long(&before, world, letter, act)?;
        says_no_more(&before, world, letter, act)?;
        forgets_only_that(world, &before, letter, act)?;
        finds_whole_names(world, &before, letter, act)?;
        asks_what_reaches_out(world, &before, letter, act)?;
        asks_what_was_marked(world, &before, letter, act)?;
        still_asked(world, &before, letter, act)?;
        self.numbers(world, &before)?;
        self.untouched(world, &before, letter, verb)?;
        for id in world.letters.keys().cloned().collect::<Vec<_>>() {
            sound(world, &id)?;
        }
        self.one_person_each(world)?;
        // Which words are a name, and whose: the user, a find just as it is,
        // and one over a line end, which may take any words for a person's.
        let says = [
            "scan",
            "mark",
            "fix",
            "keep",
            "keep-one",
            "not",
            "not-one",
            "ask",
            "same",
            "merge",
            "list-merge",
            "give",
            "org",
            "double",
            "instead",
            "over",
            "after",
        ];
        self.picks(&before, letter, act);
        // A firm that the user's own list calls a person is one everywhere.
        let listed = verb == "add" && act.contains("ООО");
        if says.contains(&verb) || listed || verb == "detect" && act.contains("\\n") {
            let letters = match listed {
                true => world.letters.keys().cloned().collect(),
                false => vec![letter.to_owned()],
            };
            for letter in letters {
                let told = self.told.entry(letter).or_default();
                told.push(act.replace("\\n", "\n"));
            }
        }
        self.one_firm_each(world)?;
        if verb == "move" {
            joins_by_full_name(world, &before, letter)?;
            apart_stays_apart(world, &before, letter)?;
        }
        if matches!(verb, "move" | "all" | "replace" | "replace-one") {
            joins_over_no_line_end(world, &before, letter)?;
        }
        undone(world, &before, letter, verb)?;
        // Also a find in the middle of one: "scan n".
        let found = act.strip_prefix("scan ").unwrap_or(act);
        let mut frame = ["Partner", "Monday"].iter();
        self.partner |= verb != "doc" && frame.any(|w| act.contains(w) || w.contains(found));
        // Typing may break the format: "**Mr Ann ** Partner".
        self.partner |= (world.letters[letter].d.real_text())
            .replace('\n', " ")
            .contains(" ** ");
        // Or take it away: "Lee Partner" is a name from then on.
        self.partner |= world.proposals(letter).iter().any(|p| {
            let before = p.words.strip_suffix(" Partner");
            before.is_some_and(|before| before.ends_with(char::is_alphanumeric))
        });
        let mut asked = world.proposals(letter).into_iter();
        // "PartnerAnn" is what somebody typed there.
        let partner = |p: &Proposal| {
            let mut words = p.words.split(|c: char| !c.is_alphanumeric());
            words.any(|word| word == "Partner")
        };
        if let Some(p) = asked.find(|p| partner(p) && !self.partner) {
            return Err(format!("{:?} runs past the end of a format", p.words));
        }
        let mut asked = world.proposals(letter).into_iter();
        let stuck = |p: &Proposal| p.words.contains("Monday") && p.blocked.is_some();
        if let Some(p) = asked.find(|p| stuck(p) && !self.partner) {
            return Err(format!("no alias can take {:?}", p.words));
        }
        if let Some(both) = act.strip_prefix("same ") {
            let all = both.split('|').filter_map(|w| w.split('#').next());
            let all = all.map(|w| seen_letters(&w.replace("\\n", "\n"))).collect();
            self.same.entry(letter.to_owned()).or_default().push(all);
        }
        self.saves(world, letter, verb, act);
        self.leaves(world, letter)?;
        self.still_reads(world)?;
        lazy.copies.clone_from(&world.copies);
        self.lazy = Some(lazy);
        self.answers(world)
    }

    /// A label says no word of a name that stands somewhere.
    fn keeps(&self, before: &World, letter: &str, verb: &str, act: &str) -> Result<(), String> {
        let from = before.owner(letter);
        if let ("rename", Some((_, label))) = (verb, act.split_once('|')) {
            let names = before.names.get(&from).cloned().unwrap_or_default();
            let all = before.letters_of(&from).into_iter();
            let mut places = all.flat_map(|l| &before.letters[&l].d.state.places);
            let said = places.find(|p| {
                let name = names.get(names.root(p.number));
                let person = name.is_some_and(|name| name.category == Category::Person);
                p.words.as_deref().is_some_and(|w| says(label, w, person))
            });
            if let Some(p) = said {
                return Err(format!("the label {label} says {:?}", p.words));
            }
        }
        Ok(())
    }

    fn numbers(&mut self, world: &World, before: &World) -> Result<(), String> {
        let all = |w: &World| -> BTreeSet<Number> {
            w.names
                .values()
                .flat_map(|names| names.iter().map(|(n, _)| n))
                .collect()
        };
        for number in all(world).difference(&all(before)) {
            if !self.given.insert(*number) {
                return Err(format!("number {number} was given twice"));
            }
        }
        Ok(())
    }

    /// Only the letter that the user worked in changes, and Forget's.
    fn untouched(
        &self,
        world: &World,
        before: &World,
        letter: &str,
        verb: &str,
    ) -> Result<(), String> {
        for (id, was) in &before.letters {
            let now = &world.letters[id];
            let names_only = matches!(verb, "list-merge" | "unmerge");
            let typed = matches!(
                verb,
                "over" | "after" | "type" | "down" | "double" | "instead"
            );
            let edits = typed || matches!(verb, "undo" | "redo" | "forget");
            if (id != letter || names_only) && verb != "forget" && places(&now.d) != places(&was.d)
            {
                return Err(format!(
                    "{verb} in {letter} changed whose a place of {id} is"
                ));
            }
            if (id != letter || !edits)
                && verb != "forget"
                && now.d.real_text() != was.d.real_text()
            {
                return Err(format!("{verb} in {letter} changed the words of {id}"));
            }
        }
        Ok(())
    }

    /// The names that stand in the `letters` of `owner` or in its list, and with
    /// them every name known there: where, its words, whose, and if a firm's.
    #[allow(clippy::type_complexity)]
    fn said_names<'a>(
        &'a self,
        world: &'a World,
        owner: &Owner,
        names: &'a Names,
        letters: &'a [String],
    ) -> (
        Vec<(&'a str, Number, &'a str)>,
        Vec<(&'a str, &'a str, Number, bool)>,
    ) {
        let mut said: Vec<(&str, Number, &str)> = Vec::new();
        for id in letters {
            let places = world.letters[id].d.state.places.iter();
            said.extend(places.filter_map(|p| Some((&id[..], p.number, p.words.as_deref()?))));
        }
        let added = self.known.added.iter().filter(|(at, ..)| at == owner);
        said.extend(added.map(|(_, n, words)| ("Add name", *n, &words[..])));
        // And what was typed over.
        let once = letters.iter().flat_map(|id| {
            let once = world.letters[id].d.state.once.iter();
            once.map(move |once| (&id[..], &once.words[..], once.number))
        });
        // And what a name still holds of a letter that went away.
        let held = (names.iter())
            .flat_map(|(n, name)| name.known().map(move |h| ("held", &h.words[..], n)));
        // A firm's lone word is nobody's name.
        let firm = |number: Number| {
            let name = names.get(names.root(number));
            name.is_some_and(|name| name.category == Category::Organization)
        };
        let full = (said.iter())
            .map(|(id, n, words)| (*id, *words, *n))
            .chain(once)
            .chain(held)
            .map(|(id, words, n)| (id, words, names.root(n), firm(n)))
            .collect();
        (said, full)
    }

    /// What may leave holds no known name, and what may not says why.
    fn leaves(&mut self, world: &mut World, letter: &str) -> Result<(), String> {
        let owner = world.owner(letter);
        let asked = world.proposals(letter);
        let typed = self.known.typed.contains(letter);
        fits_one(world, letter, &asked, &self.stood, typed)?;
        new_and_known(world, letter, &asked)?;
        answered_there(world, letter, &asked)?;
        asked_after_a_move(world, letter, &asked)?;
        one_place_given(world, letter, &asked)?;
        is_who_it_was(world, letter, &asked)?;
        is_no_one_else(world, letter, &asked, &self.stood, &self.known.added)?;
        goes_over_lines(world, letter)?;
        let d = &world.letters[letter].d;
        for p in &asked {
            let at = d.state.real(p.at.start)..d.state.real(p.at.end);
            let words = &d.real_text()[at];
            if words != p.words {
                return Err(format!("{:?} is asked about over {words:?}", p.words));
            }
        }
        if world.within(&owner, |project, _| {
            project.ready(&Document::new("new", "So.")).is_ok()
        }) {
            return Err("a letter may leave before it was looked through".into());
        }
        let owner = world.owner(letter);
        let kept = matches!(owner, Owner::Project(_))
            && (world.letters[letter].d.state.left.iter()).any(|l| matches!(l.how, Left::Keep(_)));
        let names = world.names.get(&owner).cloned().unwrap_or_default();
        let letters = world.letters_of(&owner);
        // Each spelling that stands, or that a name holds, is known.
        let places = letters
            .iter()
            .flat_map(|l| &world.letters[l].d.state.places);
        let mut all: BTreeSet<(String, Number)> =
            (places.filter_map(|p| Some((p.words.clone()?, p.number)))).collect();
        for (number, name) in names.iter() {
            all.extend(name.known().map(|h| (h.words.clone(), number)));
        }
        // The labels in it that the user typed, a forgotten name's too.
        let state = &world.letters[letter].d.state;
        let labels: BTreeSet<String> = (state.places.iter())
            .filter_map(|p| Some(state.text[p.range.clone()].rsplit_once('_')?.0.to_owned()))
            .filter(|label| !(Category::ALL.iter()).any(|one| one.token() == label))
            .collect();
        let said = |words: &str, number: Number| {
            let name = names.get(names.root(number));
            let person = name.is_some_and(|name| name.category == Category::Person);
            let words = words.replace('\n', " ");
            labels.iter().any(|label| says(label, &words, person))
        };
        // Also what a label may not say: words that were replaced once.
        let once = letters
            .iter()
            .flat_map(|l| &world.letters[l].d.state.once)
            .map(|once| (once.words.clone(), once.number));
        // Or a forgotten one's alias, which was given to somebody as a name.
        let alias = |words: &str| {
            (words.split_whitespace())
                .filter_map(|word| word.rsplit_once('_'))
                .any(|(label, _)| labels.iter().any(|one| one.contains(label)))
        };
        let latin = |words: &str| labels.iter().any(|label| says_its_latin(label, words));
        let says_one = (all.iter().cloned().chain(once))
            .any(|(words, n)| said(&words, n) || alias(&words) || latin(&words))
                // A firm "Tenant Lee" may be combined with him.
                || all.iter().any(|(words, _)| {
                    let mut first = words.split(' ').take(1).map(str::to_uppercase);
                    first.any(|word| labels.contains(&word))
                });
        let text = match world.out(letter, Way::CopyForAi, None) {
            Ok(text) => text,
            Err(Stop::Refused(Refused::Undecided)) if !asked.is_empty() => return Ok(()),
            Err(Stop::Refused(Refused::Kept)) if kept => return Ok(()),
            // What a mark glues to a word is no name that anybody has.
            Err(Stop::Refused(Refused::LabelSaysName(_)))
                if says_one || all.iter().any(|(w, _)| w.contains('\u{200e}')) =>
            {
                return Ok(());
            }
            Err(why) => return Err(format!("refused without a reason: {why:?}")),
        };
        if !asked.is_empty() || kept {
            return Err(format!("{letter} left with something to decide: {text}"));
        }
        // "В С В" may be three words.
        let only_letters = |w: &str| {
            w.split_whitespace()
                .all(|w| ["А", "В", "И", "С"].contains(&w))
        };
        let all = all
            .iter()
            .filter(|(w, _)| !stems(w).is_empty() && !only_letters(w) && !bare_alias(w));
        for (words, number) in all {
            if said(words, *number) {
                return Err(format!("{letter} left with a label of {words:?}: {text}"));
            }
            if !knows(world, &owner, words) {
                return Err(format!("a new letter may say {words:?}"));
            }
            // Also with an ending, or something before it.
            self.turn += 1;
            let (before, after) = [
                ("", "-owned"),
                ("", "'ll"),
                ("", "'s"),
                ("Ref-", ""),
                ("", "\u{2019}s"),
                ("", "-\nowned"),
            ][self.turn % 6];
            let whole =
                words.starts_with(char::is_alphanumeric) && words.ends_with(char::is_alphanumeric);
            let said = format!("So {before}{words}{after} left.");
            if whole && !knows(world, &owner, &said) {
                return Err(format!("a new letter may write {said:?}"));
            }
        }
        // A copy holds labels of mdoc's own, and no word of the letter.
        let ours = |label: &str| {
            names.iter().any(|(_, name)| name.label == label)
                || label.is_empty()
                || (Category::ALL.iter()).any(|category| category.token() == label)
        };
        let copy = world
            .copies
            .last()
            .into_iter()
            .flat_map(|copy| &copy.aliases);
        if let Some(sent) = copy
            .into_iter()
            .find(|sent| sent.stood.is_empty() && !ours(&sent.label))
        {
            return Err(format!("the copy says {:?}", sent.label));
        }
        let d = &world.letters[letter].d;
        let (said, full) = self.said_names(world, &owner, &names, &letters);
        for (id, number, words) in said {
            // A person's full name, and each longer word of it alone.
            let known = (words.contains([' ', '@']).then_some(number)).and_then(|number| {
                let person = names.get(names.root(number))?.category == Category::Person;
                let line = on_one_line(words);
                let alone = line.split(' ').filter(|w| {
                    person
                        && says_who(w, &line)
                        // Of a firm that the user gave to a person.
                        && !super::world::no_find(w, Category::Organization)
                        // What a comment says is no part of a name.
                        && !words.contains("<!--")
                        && w.starts_with(char::is_uppercase)
                        && w.chars().all(char::is_alphabetic)
                        && w.chars().count() > 2
                });
                let alone = alone.map(str::to_owned);
                Some(
                    std::iter::once(words.to_owned())
                        .chain(alone)
                        .collect::<Vec<_>>(),
                )
            });
            for words in known.into_iter().flatten() {
                // A label may say what is known only since.
                let left = |at: usize| {
                    let at = at..at + words.len();
                    let mut places = d.state.places.iter().map(|p| &p.range);
                    places.any(|p| p.start < at.end && at.start < p.end)
                        || (self.known).none_there(d, &owner, &at, &full, names.root(number))
                };
                let whole = |at: usize| {
                    let part = |c: char| c.is_alphanumeric() || is_combining_mark(c);
                    !text[..at].ends_with(part) && !text[at + words.len()..].starts_with(part)
                };
                // The "A" of "DANIEL A HART" is the next name's.
                let next_ones = |at: usize| {
                    let last = words.rsplit(' ').next().unwrap_or_default();
                    let next = text[at + words.len()..]
                        .strip_prefix(' ')
                        .unwrap_or_default();
                    last.chars().count() == 1
                        && last.contains(char::is_alphabetic)
                        && next.starts_with(char::is_uppercase)
                };
                // "Tenant" right before an alias is that one's role, and alone
                // it is asked about.
                let role = |at: usize| {
                    let end = at + words.len();
                    let blank = text[end..].len() - text[end..].trim_start().len();
                    let next = end + blank;
                    blank > 0
                        && d.state.roles.contains(&words.to_lowercase())
                        && d.state.places.iter().any(|p| p.range.start == next)
                };
                // After a line that is in no quote, a "> " begins one.
                let quoted = |at: usize| {
                    let line = text[..at].rsplit('\n').next();
                    !words.contains("\n>") || line.is_some_and(|line| line.starts_with('>'))
                };
                if text.match_indices(&words).any(|(at, _)| {
                    whole(at) && !left(at) && !role(at) && quoted(at) && !next_ones(at)
                }) {
                    return Err(format!(
                        "{words:?}, known in {id}, left in {letter}: {text}"
                    ));
                }
            }
        }
        // An answer that says the letter back has its words.
        let one = |p: &Place| {
            let mut all = d
                .state
                .places
                .iter()
                .filter(|q| names.root(q.number) == names.root(p.number));
            names.group(p.number).len() == 1 && all.all(|q| q.words == p.words)
        };
        let own = says_itself(&d.real_text());
        if d.state.places.iter().all(one) && !own {
            // One forgotten here may still be known where the letter is now.
            let bare = d.state.places.iter().any(|p| p.words.is_none());
            let (real, id) = (d.real_text(), d.id.clone());
            let reply = world.receive(&id, &text, |_| true);
            let says = world.show(&id, &reply);
            let fresh = self.sent.iter().all(|s| s.letter != letter);
            if fresh
                && !bare
                && seen_letters(&says) != seen_letters(&real)
                && !real.contains("<!--")
            {
                return Err(format!(
                    "the answer to {text:?} says {says:?}, not {real:?}"
                ));
            }
        }
        let real = world.letters[letter].d.real_text();
        let mut copy = world.clone();
        let blocked = copy.within(&owner, |project, _| {
            let mut d = new_document("", &real);
            d.state.needs_scan = false;
            // Also what is left of a longer name once that is accepted.
            (0..3).any(|_| {
                let asked = project.proposals(&d);
                let _ = project.accept(&mut d, &asked);
                asked.iter().any(|p| p.blocked.is_some())
            })
        });
        let read = world.clone().within(&owner, |project, _| {
            project
                .clipboard(&real, mdoc_detect::role_words(&real))
                .map(drop)
        });
        // Such formatting takes no alias, and somebody new may stand in it.
        let nested = real.contains("_*");
        if let (false, Err(why)) = (blocked, read)
            && !nested
            && !matches!(why, Refused::LabelSaysName(_))
        {
            return Err(format!("the clipboard is refused: {why:?}"));
        }
        let d = &world.letters[letter].d;
        let mut stood = Stood::new();
        for place in &d.state.places {
            let alias = stood
                .entry(text[place.range.clone()].to_owned())
                .or_default();
            alias.entry(place.number).or_default().insert(place.id);
        }
        self.sent.push(Sent {
            letter: letter.into(),
            text,
            stood,
            ends: d.state.places.iter().map(|p| p.range.end).collect(),
        });
        Ok(())
    }

    /// Who stood under an alias in all that was sent of a letter: whoever is at
    /// each of its places now, or, where that is gone, the one with that
    /// number. Nobody where they are two, or it says the alias itself.
    fn who(&self, world: &World, letter: &str, alias: &str) -> Option<Number> {
        let names = world.names.get(&world.owner(letter))?;
        let now = self.all_who(world, letter, alias);
        let mut copies = self.sent.iter().filter(|s| s.letter == letter);
        let own = copies.any(|s| s.says_itself(alias));
        let one = now.first().copied().filter(|n| names.get(*n).is_some());
        one.filter(|_| now.len() == 1 && !own)
    }

    /// Whether a sent text says "person 1" itself.
    fn says_loosely(&self, alias: &str) -> bool {
        self.sent.iter().any(|sent| {
            let text = sent.text.to_lowercase();
            text.replace(['-', '\u{a0}'], " ").contains(alias)
        })
    }

    /// All of them, combined ones as one.
    fn all_who(&self, world: &World, letter: &str, alias: &str) -> BTreeSet<Number> {
        let names = world.names.get(&world.owner(letter));
        let all = self.own_numbers(world, letter, alias).into_iter();
        all.map(|number| names.map_or(number, |names| names.root(number)))
            .collect()
    }

    /// Whether any place that had the alias in what was sent is there still.
    fn stands(&self, world: &World, letter: &str, alias: &str) -> bool {
        let places = &world.letters[letter].d.state.places;
        let copies = self.sent.iter().filter(|s| s.letter == letter);
        let mut ids = copies
            .filter_map(|s| s.stood.get(alias))
            .flat_map(|who| who.values().flatten());
        ids.any(|id| places.iter().any(|p| p.id == *id))
    }

    /// The same, each under the number of its own.
    fn own_numbers(&self, world: &World, letter: &str, alias: &str) -> BTreeSet<Number> {
        let d = &world.letters[letter].d;
        let copies = self.sent.iter().filter(|s| s.letter == letter);
        (copies.filter_map(|s| s.stood.get(alias)).flatten())
            .flat_map(|(number, ids)| {
                ids.iter().map(|id| {
                    let at = d.state.places.iter().find(|p| p.id == *id);
                    at.map_or(*number, |p| p.number)
                })
            })
            .collect()
    }

    /// Notes an answer that the step saved, or whom it said that one means.
    fn saves(&mut self, world: &World, letter: &str, verb: &str, act: &str) {
        let rest = act.split_once(' ').unwrap_or_default().1;
        if verb == "save" {
            let aliases = rest.trim_end_matches('.').split(" met ").map(bare);
            // Combined ones may be separated later.
            let read = |alias: &str| {
                let one = self.who(world, letter, &strict(alias));
                let own = self.own_numbers(world, letter, &strict(alias));
                let read = one.and(own.first().copied());
                (alias.to_owned(), read.filter(|_| !may_count(alias)))
            };
            // "Person 1" that a sent text says itself is no alias.
            let own = |alias: &str| !alias.contains('_') && self.says_loosely(alias);
            let had = |alias: &str| {
                let mut mine = self.sent.iter().filter(|sent| sent.letter == letter);
                mine.any(|sent| sent.stood.contains_key(&strict(alias)))
            };
            let aliases = aliases.filter(|alias| had(alias) && !own(alias));
            let reads = aliases.map(read).collect();
            self.saved.push(Saved {
                at: world.replies.len() - 1,
                letter: letter.to_owned(),
                reads,
                told: BTreeSet::new(),
            });
        }
        let (alias, number) = rest.split_once('|').unwrap_or_default();
        let last = self.saved.iter_mut().rev().find(|one| one.letter == letter);
        if let Some(last) = last.filter(|_| verb == "tell") {
            last.reads.insert(alias.to_owned(), number.parse().ok());
            last.told.insert(alias.to_owned());
        }
    }

    /// A saved answer shows whom the user said, and else whoever is at the
    /// places of the alias now: one, or nobody. Where they are gone, it shows
    /// whom it read; nobody who was forgotten.
    fn still_reads(&mut self, world: &mut World) -> Result<(), String> {
        let mut saved = std::mem::take(&mut self.saved);
        for one in &mut saved {
            let names = world.names.get(&world.owner(&one.letter)).cloned();
            let names = names.unwrap_or_default();
            for (alias, read) in &mut one.reads {
                let known = |number: &Number| names.get(*number).is_some();
                if read.as_ref().is_none_or(known) {
                    continue;
                }
                // Forgotten: only somebody else at its places is left.
                let alias_is = strict(alias);
                let all = self.all_who(world, &one.letter, &alias_is);
                let left = !one.told.contains(alias)
                    && all.len() == 1
                    && self.stands(world, &one.letter, &alias_is);
                *read = all.first().copied().filter(|number| left && known(number));
            }
            // Of a name whose only place is somebody else's now, nothing is left.
            let says = |number: &Number| {
                let group = names.group(*number);
                let held = |n: &Number| names.get(*n).is_some_and(|name| !name.words.is_empty());
                let letters = world.letters_of(&world.owner(&one.letter)).into_iter();
                let mut stood = letters
                    .map(|id| &world.letters[&id].d.state)
                    .flat_map(|state| {
                        let places = state.places.iter().filter(|p| p.words.is_some());
                        (places.map(|p| p.number)).chain(state.once.iter().map(|once| once.number))
                    });
                group.iter().any(held) || stood.any(|number| group.contains(&number))
            };
            let mut want = one.reads.clone();
            for (alias, read) in &mut want {
                let all = self.all_who(world, &one.letter, &strict(alias));
                if read.is_none() || one.told.contains(alias) || all.is_empty() {
                    continue;
                }
                let stands = self.stands(world, &one.letter, &strict(alias));
                *read = match all.len() {
                    1 if stands => all.first().copied(),
                    1 => *read,
                    _ => None,
                };
            }
            let known = |number: &Number| names.get(*number).is_some() && says(number);
            want.retain(|_, number| number.as_ref().is_some_and(known));
            let want: BTreeMap<_, _> = (want.into_iter())
                .filter_map(|(alias, number)| Some((alias, names.root(number?))))
                .collect();
            let shown = world.saved(one.at).into_iter();
            let shown: BTreeMap<_, _> = shown.map(|(a, n)| (a, names.root(n))).collect();
            if shown != want {
                return Err(format!("a saved answer shows {shown:?}, not {want:?}"));
            }
            // It asks about each that it read before, or that was sent so, but
            // no text's own "person 1".
            let asked = world.unread(one.at);
            let mut all = one
                .reads
                .iter()
                .filter(|(alias, _)| !shown.contains_key(*alias));
            if let Some((alias, _)) = all.find(|(alias, read)| {
                let own = may_count(alias) && self.says_loosely(alias);
                (read.is_some() || !own) && !asked.contains(alias)
            }) {
                return Err(format!("a saved answer does not ask about {alias:?}"));
            }
        }
        self.saved = saved;
        Ok(())
    }

    /// An answer to what was sent reads whoever is at its places now, and
    /// nobody where two are or somebody was forgotten.
    fn answers(&self, world: &mut World) -> Result<(), String> {
        if let Some(sent) = self.sent.last() {
            let mut dice = Dice(self.turn as u64);
            let text = any_answer(&mut dice, &sent.text);
            let ends: Vec<_> = (text.char_indices().map(|(at, _)| at))
                .chain([text.len()])
                .collect();
            let (a, b) = (*dice.of(&ends), *dice.of(&ends));
            let new = any_answer(&mut dice, &sent.text);
            let (typed, _) = world.receive_typed(&sent.letter, &text, a.min(b)..a.max(b), &new);
            world.show(&sent.letter, &typed);
        }
        for sent in self.sent.iter().rev().take(3) {
            let names = world
                .names
                .get(&world.owner(&sent.letter))
                .cloned()
                .unwrap_or_default();
            let reply = world.receive(&sent.letter, &sent.text, |_| true);
            for alias in sent.stood.keys() {
                let read: BTreeSet<Number> = (reply.state.names.iter())
                    .filter(|read| sent.text[read.at.clone()] == **alias)
                    .map(|read| names.root(read.number))
                    .collect();
                let want: BTreeSet<Number> =
                    self.who(world, &sent.letter, alias).into_iter().collect();
                if read != want {
                    return Err(format!(
                        "an answer to {} reads {alias} as {read:?}, not {want:?}",
                        sent.letter
                    ));
                }
                // "managing director-1", which no sent text says itself, reads
                // as the alias does; "managing director 1" is asked about.
                let loose = alias.replace('_', " ").to_lowercase();
                if self.says_loosely(&loose) {
                    continue;
                }
                let (label, number) = loose.rsplit_once(' ').unwrap_or_default();
                let hyphen = format!("{label}-{number}");
                for (alias, want) in [(&hyphen, &want), (&loose, &BTreeSet::new())] {
                    let text = format!("{alias} agreed");
                    let reply = world.receive(&sent.letter, &text, |_| true);
                    let read = reply.state.names.iter().map(|read| names.root(read.number));
                    let read: BTreeSet<Number> = read.collect();
                    if read != *want {
                        return Err(format!("{alias:?} reads {read:?}, not {want:?}"));
                    }
                    let asked = world.asked(&sent.letter, &reply);
                    if want.is_empty() && asked != [alias.as_str()] {
                        return Err(format!("{alias:?} is not asked about: {asked:?}"));
                    }
                }
            }
            // Typed or at once, an answer reads the same.
            let loose = sent.text.replace("PERSON_", "Person ");
            let first = sent.stood.keys().next().cloned().unwrap_or_default();
            for (nth, (text, alias)) in [
                (&sent.text, first.clone()),
                (&loose, first.replace('_', " ").replace("PERSON", "Person")),
            ]
            .into_iter()
            .enumerate()
            {
                let Some(at) = text.find(&alias[..]).filter(|_| !alias.is_empty()) else {
                    continue;
                };
                let end = at + alias.len();
                let before = text[..at]
                    .chars()
                    .next_back()
                    .map_or(at, |c| at - c.len_utf8());
                // One of them at a time: there are many steps.
                let typed = [
                    (end..end, "9"),
                    (end..end, "x"),
                    (at..at, "x"),
                    (at..at, "CO_"),
                    (before..at, ""),
                    (end - 1..end, ""),
                    (at..at + 1, "x"),
                ];
                let now = self.turn % (2 * typed.len());
                for (range, new) in typed.into_iter().skip(now / 2).take(1) {
                    if now % 2 != nth {
                        continue;
                    }
                    let (typed, whole) = world.receive_typed(&sent.letter, text, range, new);
                    if typed.state != whole.state {
                        return Err(format!("typed {:?}, whole {:?}", typed.state, whole.state));
                    }
                }
            }
            let voices = world.voices(&sent.letter, &reply);
            let places = &world.letters[&sent.letter].d.state.places;
            for (number, said) in voices {
                let has = |p: &&Place| p.number == number;
                let says = |p: &Place| (p.words.as_deref()).is_some_and(|w| !stems(w).is_empty());
                let found: Vec<_> = (places.iter().filter(has))
                    .filter(|p| !p.by_hand && says(p))
                    .filter_map(|p| p.words.as_deref())
                    .collect();
                // What the user put there counts where it says more of the
                // name that was found; where only its letters differ, it may.
                let person =
                    (names.get(number)).is_none_or(|name| name.category == Category::Person);
                // Nor does an address count beside other words, where he put all.
                let address = |p: &Place| p.words.iter().any(|w| w.contains('@'));
                let plain = (places.iter().filter(has)).any(|p| says(p) && !address(p));
                let counts = |p: &Place, sure: bool| {
                    let more = |w: &&str| {
                        (p.words.as_deref()).is_some_and(|full| says_more_of(full, w, person, sure))
                    };
                    !p.by_hand
                        || found.is_empty() && !(plain && address(p))
                        || sure && found.iter().all(more)
                        || !sure && found.iter().any(more)
                };
                let own = places.iter().filter(has).filter(|p| counts(p, false));
                // Nobody sees a comment between them.
                let seen: Vec<(String, bool)> = (own.clone())
                    .filter_map(|p| Some((p.words.as_deref()?, counts(p, true))))
                    .filter_map(|(w, sure)| match w.split_once("<!--") {
                        Some((before, rest)) => {
                            let after = rest.split_once("-->")?.1;
                            let seen = format!("{} {}", before.trim_end(), after.trim_start());
                            Some((seen, sure))
                        }
                        None => Some((w.to_owned(), sure)),
                    })
                    .collect();
                let words = (seen.iter().map(|(w, sure)| (w.as_str(), *sure)))
                    .filter(|(w, _)| !bare_alias(w));
                // The user may take a title for a word of the name: "Lee, Ms".
                let mut fixed = own.filter(|p| p.corrected);
                // After another word "Mx" is one of the name's: "A. Mx. Lee".
                let inner = |w: &str| {
                    let title =
                        |w: &&str| TITLES.contains(&w.trim_matches('.').to_lowercase().as_str());
                    w.split_whitespace().skip_while(title).filter(title).count()
                };
                // Nor is a link's address any of its words. What a mark glues to
                // a word is letters of it: "_Hartу_\u{200e}and" is one word.
                let len = |w: &&str| {
                    let seen = w.replace("/Bob)", ")").replace("](https://x.invalid)", " ");
                    let seen = seen.replace("_\u{200e}", "").replace('\u{200e}', "");
                    // The form of a firm that the user gave a person is no name.
                    let bare = LEGAL_FORMS.iter().find_map(|form| seen.strip_suffix(form));
                    let form = usize::from(bare.is_some());
                    let all = stems(&seen.replace(['@', '+', '/'], " ")).len() + inner(w);
                    (all, all - form)
                };
                let sure = words.clone().filter(|(_, sure)| *sure);
                let needs = sure.map(|(w, _)| if person { len(&w).1 } else { len(&w).0 });
                let most = needs.max().unwrap_or_default();
                let full: Vec<_> = (words.map(|(w, _)| w))
                    .filter(|w| len(w).0 >= most || w.contains('\u{200e}') || w.contains(".'"))
                    .collect();
                // "Same as…" says that both are one: either may name him.
                let is_same = self
                    .same
                    .get(&sent.letter)
                    .into_iter()
                    .flatten()
                    .any(|all| {
                        all.contains(&seen_letters(&said))
                            && full.iter().any(|w| all.contains(&seen_letters(w)))
                    });
                // The user may give somebody what is left of "Hart's", or what a
                // scan took with another firm's form.
                let form = self.has_form_of(world, &sent.letter, number, &said);
                if names.group(number).len() == 1
                    && said != "'s"
                    && !form
                    && !full.is_empty()
                    && !is_same
                    && !full.iter().any(|w| seen_letters(w) == seen_letters(&said))
                    && !fixed.any(|p| {
                        (p.words.as_deref()).is_some_and(|w| seen_letters(w) == seen_letters(&said))
                    })
                {
                    return Err(format!("an answer says {said:?}, not one of {full:?}"));
                }
            }
        }
        Ok(())
    }
}

/// What an answer may be: any text, with bits of aliases in it.
fn any_answer(dice: &mut Dice, sent: &str) -> String {
    const BITS: [&str; 12] = [
        "PERSON_1", "person_2", "PERSON", "_1", "\\_2", "_999", "Person 1", "Case-1", "_", "1",
        " ", "\n",
    ];
    let mut text = String::new();
    for _ in 0..1 + dice.below(12) {
        match dice.below(3) {
            0 => text.push_str(dice.of(&BITS)),
            1 => text.extend(sent.chars().skip(dice.below(40)).take(dice.below(9))),
            // Letters of one to four bytes, marks and signs among them.
            _ => {
                let top = *dice.of(&[0x80, 0x800, 0x1_0000, 0x11_0000]);
                text.extend(char::from_u32(dice.below(top) as u32));
            }
        }
    }
    text
}

/// A letter with old aliases is the same letter.
fn same_when_read(lazy: &World, world: &World) -> Result<(), String> {
    let mut read = lazy.clone();
    read.refresh();
    let named = |w: &World| -> Vec<(Owner, Names)> {
        let all = w.names.clone().into_iter();
        all.filter(|(_, names)| *names != Names::default())
            .collect()
    };
    // A label may be a role word itself, in an old alias: "TENANT_1".
    let said = |state: &State| State {
        roles: Vec::new(),
        ..state.clone()
    };
    let differs =
        |(id, l): &(&String, &Letter)| said(&l.d.state) != said(&world.letters[*id].d.state);
    match read.letters.iter().find(differs) {
        Some((id, l)) => Err(format!(
            "with old aliases {id} is {:?}, not {:?}",
            l.d.state, world.letters[id].d.state
        )),
        None if named(&read) != named(world) => Err("with old aliases other names".into()),
        None => Ok(()),
    }
}

/// Accept replaces what was asked and no more, and Fix changes no category.
fn decides(world: &World, before: &World, letter: &str, act: &str) -> Result<(), String> {
    let (verb, rest) = act.split_once(' ').unwrap_or((act, ""));
    let (was, now) = (&before.letters[letter].d, &world.letters[letter].d);
    if matches!(verb, "all" | "replace" | "replace-one") {
        let there = before.clone().mentions(letter);
        let there = || (there.iter()).filter(|m| !matches!(m.is, Is::Left(_)));
        for p in &now.state.places {
            let at = real(now, p.range.start)..real(now, p.range.end);
            if !there().any(|m| m.real.start == at.start) || !there().any(|m| m.real.end == at.end)
            {
                return Err(format!("nobody was asked about {:?}", p.words));
            }
        }
    }
    let category = |w: &World, n| {
        let names = w.names.get(&w.owner(letter))?;
        Some(names.get(names.root(n))?.category)
    };
    let marked = rest.split(['#', '=']).next().unwrap_or_default();
    let kind = kind_of(marked);
    let person = kind == Category::Person;
    if verb == "mark" && (person || kind == Category::Organization) && !marked.contains('\u{200e}')
    {
        // The later choice counts, for each shorter form of the name, too.
        let text = was.real_text();
        let nth = rest.split_once('#').and_then(|(_, nth)| nth.parse().ok());
        let part = |c: char| c.is_alphanumeric();
        // "Hart" of "HartAnn" is that word.
        let alone = (text.match_indices(marked).nth(nth.unwrap_or(0))).is_some_and(|(at, _)| {
            !text[..at].ends_with(part) && !text[at + marked.len()..].starts_with(part)
        });
        let said: Vec<&str> = marked.split_whitespace().collect();
        let marked = marked.to_lowercase();
        let marked: Vec<&str> = marked.split_whitespace().collect();
        let words = |at: &Range<usize>| on_one_line(&now.state.text[at.clone()]).to_lowercase();
        let asked =
            || (now.state.finds.iter()).map(|find| find.range.start.offset..find.range.end.offset);
        let whole =
            alone && asked().any(|at| words(&at).split_whitespace().eq(marked.iter().copied()));
        // After a line that is in no quote, a "> " begins one, and no name.
        let parted = |at: &Range<usize>| {
            let line = now.state.text[..at.start].rsplit('\n').next();
            now.state.text[at.clone()].contains("\n>")
                && !line.is_some_and(|line| line.starts_with('>'))
        };
        let lefts = now.state.left.iter().filter(|left| !parted(&left.range));
        for left in lefts.filter(|_| whole) {
            let left_words = words(&left.range);
            let short: Vec<&str> = left_words.split_whitespace().collect();
            // "И" may be "and".
            let letter = |word: &&str| word.chars().count() < 2;
            // "Lee Ann" and "Ann Lee" are two people; "Орлов Иван" is one.
            let set = |words: &[&str]| -> BTreeSet<String> {
                words.iter().map(|w| (*w).to_owned()).collect()
            };
            let latin = !left_words.contains(|c: char| c.is_alphabetic() && c >= '\u{250}');
            let turned = latin
                && short.len() == marked.len()
                && short != marked
                && set(&short) == set(&marked);
            // "Lee Lee" is no shorter "Ann Lee".
            let times = |all: &[&str], word: &str| all.iter().filter(|w| **w == word).count();
            let its = person
                && !turned
                && left_words.chars().filter(|c| c.is_alphabetic()).count() > 2
                && !(short.iter().any(letter) && short.len() < marked.len())
                && short.len() <= marked.len()
                && short
                    .iter()
                    .all(|word| times(&short, word) <= times(&marked, word));
            // Or it is all of the name, with more words.
            let plain = !marked.iter().any(letter) && !stems(&said.join(" ")).is_empty();
            let as_is = on_one_line(&now.state.text[left.range.clone()]);
            let as_is: Vec<&str> = as_is.split_whitespace().collect();
            let its = its || plain && as_is.windows(marked.len()).any(|run| run == said);
            let covered = asked().any(|at| at.start < left.range.end && left.range.start < at.end);
            if its && !covered && matches!(left.how, Left::NotAName(_)) {
                return Err(format!("{left_words:?} is still no name"));
            }
        }
    }
    let old = |id| was.state.places.iter().find(|p| p.id == id);
    let fixed = rest.split('|').next().unwrap_or_default();
    let fixed = before.clone().mention(letter, fixed).map(|m| m.is);
    if let ("fix", Ok(Is::Replaced(number, ..))) = (verb, fixed) {
        // Corrected words are a whole name.
        for p in (now.state.places.iter())
            .filter(|p| p.corrected && !p.by_hand && p.number != number)
            .filter(|p| {
                let same = |q: &Place| (q.id, q.number, &q.words) == (p.id, p.number, &p.words);
                !was.state.places.iter().any(same)
            })
        {
            let words = p.words.as_deref().map(stems).unwrap_or_default();
            // A firm "Ann Lee" is that of "Ann Lee Ltd", as "Elm Row" is, where
            // nobody is called so.
            let somebody = || {
                let theirs = world.letters_of(&world.owner(letter)).into_iter();
                theirs
                    .flat_map(|l| &world.letters[&l].d.state.places)
                    .any(|q| {
                        category(world, q.number) == Some(Category::Person)
                            && q.words.as_deref().map(stems).as_ref() == Some(&words)
                    })
            };
            let firm = words.len() > 1
                && category(world, p.number) == Some(Category::Organization)
                && !somebody();
            let longer = |q: &&Place| {
                let full = q.words.as_deref().map(stems).unwrap_or_default();
                // "Elm Row" is the whole name of "Elm Row Ltd", and «Кедр» that
                // of "ООО «Кедр»".
                let line = q.words.as_deref().map(on_one_line);
                let bare = line.as_deref().and_then(|line| match firm {
                    true => (LEGAL_FORMS.iter())
                        .find_map(|form| line.strip_suffix(form))
                        .or_else(|| line.strip_prefix("ООО ")),
                    false => without_form(line),
                });
                let bare = bare.map(stems);
                q.number == p.number
                    && full.len() > words.len()
                    && !q.by_hand
                    && bare.as_ref() != Some(&words)
            };
            if let Some(q) = now.state.places.iter().find(longer) {
                return Err(format!("Fix took {:?} for {:?}", p.words, q.words));
            }
        }
        let other = |p: &&Place| old(p.id).is_some_and(|p| p.number != number);
        for p in now.state.places.iter().filter(other) {
            let was = old(p.id).and_then(|p| category(before, p.number));
            if was != category(world, p.number) {
                return Err(format!("Fix made {:?} another category", p.words));
            }
        }
    }
    Ok(())
}

/// Words that were replaced or asked about are plain text only where the user
/// said so, or typed.
fn nothing_bared(world: &mut World, before: &World, letter: &str, act: &str) -> Result<(), String> {
    let (verb, rest) = act.split_once(' ').unwrap_or((act, ""));
    let decides = matches!(
        verb,
        "all"
            | "scan"
            | "mark"
            | "replace"
            | "replace-one"
            | "new"
            | "same"
            | "merge"
            | "fix"
            | "give"
            | "add"
            | "copy"
            | "rename"
            | "list-merge"
            | "unmerge"
    );
    if !decides {
        return Ok(());
    }
    let mut before = before.clone();
    let text = before.letters[letter].d.real_text();
    // What the user cut off the very name.
    let fixed = match (verb, rest.split_once('|')) {
        ("fix", Some((words, _))) => before.mention(letter, words).ok().map(|m| m.real),
        _ => None,
    };
    let (now, owner) = (world.mentions(letter), world.owner(letter));
    let said_now = world.letters[letter].d.state.text.clone();
    let same = world.letters[letter].d.real_text() == text;
    for m in before.mentions(letter) {
        let own = (fixed.iter()).any(|f| f.start <= m.real.start && m.real.end <= f.end);
        if matches!(m.is, Is::Left(_)) || own {
            continue;
        }
        // It may have been asked about only as half of a name.
        let replaced = matches!(m.is, Is::Replaced(..) | Is::Gone(..));
        let found = before.letters[letter].d.state.finds.iter();
        let found = replaced
            || found
                .clone()
                .any(|f| f.range == span(&before.letters[letter].d, m.real.clone()));
        let mut at = m.real.start;
        for word in text[m.real.clone()].split_inclusive(|c: char| !c.is_alphanumeric()) {
            let bare = word.trim_end_matches(|c: char| !c.is_alphanumeric());
            let covered = |n: &Mention| n.real.start < at + bare.len() && at < n.real.end;
            let title = ["mr", "ms", "mx", "s", "miss"].contains(&bare.to_lowercase().as_str());
            // Nor is a role that stands in a name: "Madame Hart", but not the
            // "Madame" that was asked about alone.
            let roles = &world.letters[letter].d.state.roles;
            let role = bare.len() < m.words.len() && roles.contains(&bare.to_lowercase());
            let glued = said_now.match_indices(bare).all(|(at, _)| {
                let part = |c: char| c.is_alphanumeric();
                said_now[..at].ends_with(part) || said_now[at + bare.len()..].starts_with(part)
            });
            // Also where only this one is.
            let part = |c: char| c.is_alphanumeric();
            let end = at + bare.len();
            let glued = glued
                || same
                    && (text[..at].ends_with(part) && !now.iter().any(|n| n.real.end == at)
                        || text[end..].starts_with(part)
                            && !now.iter().any(|n| n.real.start == end));
            // "met" beside an address is no part of one.
            let blank = |c: char| c.is_whitespace();
            let address = (text[..at].rsplit(blank).next()).is_some_and(|w| w.contains('@'))
                || (text[at..].split(blank).next()).is_some_and(|w| w.contains('@'));
            // A firm's lone word is one by its capital.
            let firm = |n: &Mention| {
                n.words.to_lowercase() == bare
                    && matches!(n.is, Is::Replaced(number, ..)
                        if world.names[&owner].get(number)
 .is_some_and(|name| name.category != Category::Person))
            };
            // A mark on part of it cuts "and" off an address.
            let marked = rest.split('#').next().unwrap_or_default();
            let cut = verb == "mark" && m.words.contains(marked);
            let small = address && !cut && !now.iter().any(firm);
            let bared = bare.chars().count() > 1
                && !super::world::no_find(bare, Category::Organization)
                && (bare.starts_with(char::is_uppercase) || small)
                && !glued
                && !title
                && !role
                && !now.iter().any(covered);
            // Of words that were left, the name is known only through these very
            // words: "Pat" of "Pat O'Connor".
            let d = &world.letters[letter].d;
            let long = left_around(d, &(at..at + bare.len()));
            let long = long.map(|long| d.real_text()[long].to_owned());
            let answered = long.is_some_and(|long| only_through(world, &owner, bare, &long));
            if bared && (found || !answered && knows(world, &owner, bare)) {
                return Err(format!("{bare:?} of {:?} is plain text now", m.words));
            }
            at += word.len();
        }
    }
    Ok(())
}

/// Whether each name of `owner` that has the word `bare` is just `full`.
fn only_through(world: &World, owner: &Owner, bare: &str, full: &str) -> bool {
    let letters = world.letters_of(owner).into_iter();
    let places = letters.flat_map(|id| &world.letters[&id].d.state.places);
    let names = world.names.get(owner);
    let held = names.into_iter().flat_map(|names| names.iter());
    let held = held.flat_map(|(_, name)| name.known().map(|held| &*held.words));
    let known = places.filter_map(|q| q.words.as_deref()).chain(held);
    let word = stems(bare);
    let mut with = known
        .filter(|w| stems(w).iter().any(|w| word.contains(w)))
        .peekable();
    with.peek().is_some() && with.all(|w| stems(w) == stems(full))
}

/// Whether `long` is more than a name: "paid by Ann Lee", "Tenant Lee".
fn is_too_wide(long: &str) -> bool {
    // What nobody sees makes one word of "Hart" and "and".
    let long = on_one_line(&long.replace('\u{200e}', ""));
    // The "in" of "Barrow-in-Furness" is the name's.
    let inside = |parts: &[&str], k: usize| 0 < k && k + 1 < parts.len();
    let words = long.split(|c: char| !c.is_alphabetic() && c != '-');
    let mut words = words.flat_map(|word| {
        let parts: Vec<_> = word.split('-').collect();
        let own = (0..parts.len()).filter(|k| !inside(&parts, *k));
        own.map(|k| parts[k]).collect::<Vec<_>>()
    });
    words.any(|w| w.len() > 1 && w.chars().all(|c| c.is_ascii_lowercase()) || is_frame(w))
}

/// Whether `word` is one that stands beside the names.
fn is_frame(word: &str) -> bool {
    ["Tenant", "Landlord", "Partner", "Hall"].contains(&word)
}

/// The longer words around those at `at` that the user left as they are, also
/// where the user said something of a part of them since.
fn left_around(d: &Document, at: &Range<usize>) -> Option<Range<usize>> {
    let left = d.state.left.iter().filter(|left| left.said_in.is_some());
    let left = left.map(|left| real(d, left.range.start)..real(d, left.range.end));
    (left.chain(wide(d)))
        .filter(|long| long.start <= at.start && at.end <= long.end && long != at)
        .min_by_key(|long| long.len())
}

/// The words that were left and of which mdoc says that a part was decided.
fn wide(d: &Document) -> impl Iterator<Item = Range<usize>> {
    let wide = d.state.wide.iter().map(|wide| &wide.range);
    wide.map(|at| d.state.real(at.start)..d.state.real(at.end))
}

/// What is left of longer words still has those around it.
fn knows_its_rests(world: &World) -> Result<(), String> {
    for (id, letter) in &world.letters {
        let d = &letter.d;
        for rest in d.state.left.iter().filter(|left| left.said_in.is_none()) {
            let at = real(d, rest.range.start)..real(d, rest.range.end);
            if !wide(d).any(|long| long.start <= at.start && at.end <= long.end) {
                let words = &d.state.text[rest.range.clone()];
                return Err(format!("{words:?} of {id} is a rest of nothing"));
            }
        }
    }
    Ok(())
}

/// Not a name on a find over whole lines says only that they are not one name:
/// each line with a capital, but a title or a legal form alone, is asked about
/// or has an answer of its own.
fn asks_each_line(
    world: &mut World,
    before: &World,
    letter: &str,
    act: &str,
) -> Result<(), String> {
    if !act.starts_with("not") {
        return Ok(());
    }
    let whole = |d: &Document| -> Vec<Range<usize>> {
        let names = |how: Left| {
            use Category::{Organization, Person};
            matches!(how, Left::NotAName(Person | Organization))
        };
        let left = (d.state.left.iter())
            .filter(|left| left.said_in.is_some() && names(left.how) && !left.corrected)
            .map(|left| real(d, left.range.start)..real(d, left.range.end));
        let wide = d.state.wide.iter().filter(|wide| names(wide.how));
        let wide = wide.map(|wide| d.state.real(wide.range.start)..d.state.real(wide.range.end));
        left.chain(wide).collect()
    };
    let was = whole(&before.letters[letter].d);
    let mentions = world.mentions(letter);
    let d = &world.letters[letter].d;
    let text = d.real_text();
    let own = d.state.left.iter().filter(|left| left.said_in.is_some());
    let own: Vec<_> = own
        .map(|left| real(d, left.range.start)..real(d, left.range.end))
        .collect();
    let says = |part: Option<&str>| part.is_some_and(|part| part.contains(char::is_alphanumeric));
    for all in whole(d).into_iter().filter(|at| !was.contains(at)) {
        let before = text[..all.start].rsplit('\n').next();
        if says(before) || says(text[all.end..].split('\n').next()) {
            continue;
        }
        let mut lines: Vec<Range<usize>> = Vec::new();
        let mut at = all.start;
        for line in text[all.clone()].split('\n') {
            // "Smith-" and "Jones" are one name.
            match lines
                .last_mut()
                .filter(|last| text[..last.end].ends_with('-'))
            {
                Some(last) => last.end = at + line.len(),
                None => lines.push(at..at + line.len()),
            }
            at += line.len() + 1;
        }
        // "ООО" over "«Кедр»" is one name with its form.
        let words = |line: &Range<usize>| tokens(&text[line.clone()]).into_iter();
        lines.retain(|line| {
            let word = |at: Range<usize>| &text[line.clone()][at];
            words(line)
                .any(|at| !no_find(word(at.clone()), Category::Organization) && !aside(word(at)))
        });
        if lines.len() < 2 {
            continue;
        }
        for line in lines {
            let name = |word: &str| {
                let form = no_find(word, Category::Organization);
                word.starts_with(char::is_uppercase) && !form && !aside(word)
            };
            let said = |m: &Mention| {
                let inside = m.real.start < line.end && line.start < m.real.end && m.real != all;
                inside && (!matches!(m.is, Is::Left(_)) || own.contains(&m.real))
            };
            let mut words = tokens(&text[line.clone()]).into_iter();
            if words.any(|at| name(&text[line.clone()][at])) && !mentions.iter().any(said) {
                return Err(format!("nobody asks about the line {:?}", &text[line]));
            }
        }
    }
    Ok(())
}

/// Not a name and Keep are said of just those words: of the same ones elsewhere
/// where the user says all, in the same longer ones if those were left. All
/// else that was replaced or asked about still is, and so is what a scan found
/// in them. That question itself is settled.
fn leaves_just_that(
    world: &mut World,
    before: &World,
    letter: &str,
    act: &str,
) -> Result<(), String> {
    let (verb, rest) = act.split_once(' ').unwrap_or((act, ""));
    if !verb.starts_with("not") && !verb.starts_with("keep") {
        return Ok(());
    }
    let mut before = before.clone();
    let Ok(m) = before.mention(letter, rest) else {
        return Ok(());
    };
    let all = before.mentions(letter);
    let (d, owner) = (&before.letters[letter].d, world.owner(letter));
    let text = d.real_text();
    let around = |m: &Mention| left_around(d, &m.real).map(|at| stems(&text[at]));
    // "Титову" is "Титов" in a case.
    let start = |w: &String| w.chars().take(3).collect::<String>();
    // "Петрова, Анна" is "Анна Петрова".
    let words = |m: &Mention| {
        let mut words: Vec<String> = stems(&m.words).iter().map(start).collect();
        words.sort();
        words
    };
    // Of a word of two letters the third is an ending: "Кр" and "Кра", asked
    // about as one person.
    let as_one = |o: &Mention| match (&o.is, &m.is) {
        (Is::Asked(a), Is::Asked(b)) => a.whose == b.whose,
        _ => false,
    };
    let short = |a: &str, b: &str| a.chars().count() == 2 && b.starts_with(a);
    let form = |a: &Vec<String>, b: &Vec<String>| {
        let mut both = a.iter().zip(b);
        a.len() == b.len() && both.all(|(a, b)| a == b || short(a, b) || short(b, a))
    };
    let is_one = |o: &&Mention| match verb.ends_with("one") {
        true => o.real == m.real,
        false => {
            let (own, all) = (words(o), words(&m));
            (own == all || as_one(o) && form(&own, &all)) && around(o) == around(&m)
        }
    };
    let taken: Vec<&Mention> = all.iter().filter(is_one).collect();
    let now = world.mentions(letter);
    let is_asked = |o: &Mention| matches!(o.is, Is::Asked(_));
    if is_asked(&m) && now.iter().any(|n| is_asked(n) && n.real == m.real) {
        return Err(format!("{:?} is asked about after its answer", m.words));
    }
    let meet = |a: &Range<usize>, b: &Range<usize>| a.start < b.end && b.start < a.end;
    let stands =
        |at: &Range<usize>| (now.iter()).any(|n| !matches!(n.is, Is::Left(_)) && meet(&n.real, at));
    let finds: Vec<_> = (d.state.finds.iter())
        .map(|f| d.state.real(f.range.start)..d.state.real(f.range.end))
        .collect();
    let after = &world.letters[letter].d;
    let real_after = after.real_text();
    let waiting = after.state.finds.iter();
    let waiting: Vec<String> = waiting
        .map(|f| after.state.real(f.range.start)..after.state.real(f.range.end))
        .map(|at| real_after[at].to_owned())
        .collect();
    // Inside words that were left, a name that waits here is asked about once it
    // is decided: before that nothing leaves. And whose "Ann" is in "Ann Lee",
    // [`Judge::leaves`] knows.
    let waits = |o: &Mention| {
        let own = words(o);
        let shares = |n: &Mention| words(n).iter().any(|w| own.contains(w));
        // Also under another question.
        let hidden = |find: &String| stems(find).iter().map(start).any(|w| own.contains(&w));
        left_around(d, &o.real).is_some_and(|long| {
            !is_too_wide(&text[long])
                || (now.iter()).any(|n| matches!(n.is, Is::Asked(_)) && shares(n))
                || waiting.iter().any(hidden)
        })
    };
    // These very words were left before: a name known elsewhere raised them again.
    let left_before = |at: &Range<usize>| {
        let mut left = d.state.left.iter().filter(|left| left.said_in.is_some());
        // "Hart's" has the answer that "Hart" has there.
        left.any(|left| {
            let (start, end) = (real(d, left.range.start), real(d, left.range.end));
            start == at.start && (end == at.end || end < at.end && &text[end..at.end] == "'s")
        })
    };
    let left_words = d.state.left.iter().filter(|left| left.said_in.is_some());
    let left_words: Vec<_> = left_words
        .map(|left| real(d, left.range.start)..real(d, left.range.end))
        .collect();
    let is_firm = |words: &str| kind_of(words) == Category::Organization;
    let same_firm = |a: &str, b: &str| {
        let (long, form) = firm(&stems(a));
        is_firm(a) && is_firm(b) && one_firm(&stems(a), &stems(b))
            || form.is_some() && (long, None) == firm(&stems(b))
    };
    for o in &all {
        let gone = !matches!(o.is, Is::Left(_))
            && !left_before(&o.real)
            && !taken.iter().any(|t| meet(&t.real, &o.real))
            && !stands(&o.real);
        let is_name = || matches!(o.is, Is::Replaced(..)) || finds.contains(&o.real);
        // Of the "Hart" that was left alone, "Daniel Hart" says nothing anew.
        let said = left_words.iter().filter(|at| meet(at, &o.real));
        let said: Vec<_> = said.collect();
        let known = |world: &mut World| {
            if said.is_empty() {
                return knows(world, &owner, &o.words);
            }
            let words = tokens(&o.words).into_iter();
            let mut words = words.map(|at| o.real.start + at.start..o.real.start + at.end);
            words.any(|at| !said.iter().any(|s| meet(s, &at)) && knows(world, &owner, &text[at]))
        };
        // One answer is for a firm with and without its legal form, and what
        // nobody sees or reads at a word's edge is no part of it.
        let bare = |m: &Mention| on_one_line(m.words.trim_matches(|c: char| !c.is_alphanumeric()));
        // The same words in another order are the same, with one that a mark
        // glues to them.
        let every = |m: &Mention| {
            let mut words: Vec<_> = (m.words.split(|c: char| !c.is_alphanumeric()))
                .filter(|word| !word.is_empty())
                .map(str::to_lowercase)
                .collect();
            words.sort();
            words
        };
        let same = || bare(o) == bare(&m) || every(o) == every(&m);
        let as_all = !verb.ends_with("one") && (same_firm(&o.words, &m.words) || same());
        if gone && !as_all && !waits(o) && (is_name() || known(world)) {
            return Err(format!("{:?} is left with {:?}", o.words, m.words));
        }
    }
    // mdoc asks about "Maya" and "Hart", found beside each other, as one
    // person: both are answered with that one. So are "A. L." and a word.
    let short = |at: &Range<usize>| {
        let words = tokens(&on_one_line(&text[at.clone()]));
        words.len() == 1 || words.iter().all(|word| word.len() == 1)
    };
    let lone: Vec<_> = (d.state.finds.iter())
        .filter(|find| find.category == Category::Person)
        .map(|f| d.state.real(f.range.start)..d.state.real(f.range.end))
        .filter(short)
        .collect();
    let of_halves = |t: &Mention| {
        let person = matches!(&t.is, Is::Asked(asked) if asked.category == Category::Person);
        // Of that person the user may have said so before.
        let mut before = left_words.iter().filter(|at| meet(at, &t.real));
        let of = |at: &Range<usize>| {
            let one = lone.iter().find(|half| half.start == at.start);
            // A find of "A. L" may leave the last full stop.
            let ends = |half: &&Range<usize>| {
                half.end == at.end || half.end < at.end && &text[half.end..at.end] == "."
            };
            one.zip(lone.iter().find(ends))
        };
        let beside = |(one, other): (&Range<usize>, &Range<usize>)| {
            one.end < other.start && text[one.end..other.start].trim().is_empty()
        };
        person && (of(&t.real).is_some_and(beside) || before.any(|at| of(at).is_some_and(beside)))
    };
    // What a reader sees of it: no link's address.
    let words_at = tokens(&text);
    let shown = |range: &Range<usize>| -> Vec<&Range<usize>> {
        let inside = |at: &&Range<usize>| range.start <= at.start && at.end <= range.end;
        words_at.iter().filter(inside).collect()
    };
    for find in finds {
        // What the user said of the firm in it before still counts, and a find
        // that is the "Tenant" alone was asked about as "Tenant Daniel".
        let words = &text[find.clone()];
        let mut before = left_words.iter().filter(|at| meet(at, &find));
        if before.any(|at| same_firm(words, &text[at.clone()])) || is_frame(words) {
            continue;
        }
        let inside = |t: &&Mention| {
            let (at, words) = (&t.real, &text[find.clone()]);
            at.start <= find.start
                && find.end <= at.end
                && *at != find
                && !matches!(t.is, Is::Left(_))
                && stems(&t.words) != stems(words)
                && !same_firm(&t.words, words)
                && is_too_wide(&without_targets(&t.words))
                && shown(at) != shown(&find)
                && !of_halves(t)
        };
        if taken.iter().copied().any(|t| inside(&t)) && !stands(&find) {
            return Err(format!(
                "{:?} in {:?} is left with it",
                &text[find], m.words
            ));
        }
    }
    Ok(())
}

/// Whoever else was asked about in the letter still is after a Replace.
fn replaces_just_that(
    world: &mut World,
    before: &World,
    letter: &str,
    act: &str,
) -> Result<(), String> {
    let verb = act.split(' ').next().unwrap_or(act);
    if !matches!(verb, "all" | "replace" | "replace-one" | "give") {
        return Ok(());
    }
    let was = before.clone().mentions(letter);
    let now = world.mentions(letter);
    let meet = |a: &Range<usize>, b: &Range<usize>| a.start < b.end && b.start < a.end;
    for o in was.iter().filter(|o| matches!(o.is, Is::Asked(_))) {
        if !(now.iter()).any(|n| !matches!(n.is, Is::Left(_)) && meet(&n.real, &o.real)) {
            return Err(format!("{:?} is gone after a Replace", o.words));
        }
    }
    Ok(())
}

/// The real words that `act` ("over", "after" or "type") writes over. An alias
/// that it touches goes whole.
fn typed_over(d: &Document, act: &str) -> Range<usize> {
    let (verb, rest) = act.split_once(' ').unwrap_or((act, ""));
    let one = rest.split('|').next().unwrap_or_default();
    let (text, one) = (d.real_text(), one.replace("\\n", "\n"));
    let at = text.find(&one).filter(|_| verb != "type");
    let end = at.map_or(text.len(), |at| at + one.len());
    let mut typed = match (verb, at) {
        ("over", Some(at)) => {
            let after = text[end..].trim_start_matches(is_combining_mark);
            at..text.len() - after.len()
        }
        _ => end..end,
    };
    for place in &d.state.places {
        let at = real(d, place.range.start)..real(d, place.range.end);
        if at.start < typed.end && typed.start < at.end {
            typed = typed.start.min(at.start)..typed.end.max(at.end);
        }
    }
    typed
}

/// What was said of words goes when those are typed into, and with it what was
/// said of a part of them since. All else that was said stays.
fn lives_as_long(before: &World, world: &World, letter: &str, act: &str) -> Result<(), String> {
    let verb = act.split(' ').next().unwrap_or_default();
    if !["over", "after", "type"].contains(&verb) {
        return Ok(());
    }
    let (was, now) = (&before.letters[letter].d, &world.letters[letter].d);
    let (old, new) = (was.real_text(), now.real_text());
    // Typed again as it was.
    if old == new {
        return Ok(());
    }
    // Where the user typed, not where the text differs: with "Ann Lee" over
    // "Lee" what was said of "Lee" goes.
    let Range {
        start: from,
        end: to,
    } = typed_over(was, act);
    let typed_in = |at: &Range<usize>| at.start < to && from < at.end;
    let after = |at: &Range<usize>| match at.end <= from {
        true => at.clone(),
        false => at.start + new.len() - old.len()..at.end + new.len() - old.len(),
    };
    // "Ann" may be a part of "Annette" now. But what was answered in "xAnn" was
    // answered as it stands.
    let part = |c: char| c.is_alphanumeric() || is_combining_mark(c);
    let grew = |at: &Range<usize>| {
        let now = after(at);
        at.start == to && new[..now.start].ends_with(part)
            || at.end == from && new[now.end..].starts_with(part)
    };
    let said = |d: &Document| -> Vec<Range<usize>> {
        let left = d.state.left.iter().filter(|left| left.said_in.is_some());
        left.map(|left| real(d, left.range.start)..real(d, left.range.end))
            .collect()
    };
    let wide = was.state.wide.iter().filter(|wide| wide.said_in.is_some());
    let wide = wide.map(|wide| was.state.real(wide.range.start)..was.state.real(wide.range.end));
    let (gone, stay): (Vec<_>, Vec<_>) = wide.partition(|at| typed_in(at) || grew(at));
    let inside = |at: &Range<usize>, all: &[Range<usize>]| {
        let mut all = all.iter();
        all.any(|wide| wide.start <= at.start && at.end <= wide.end)
    };
    let stay: Vec<_> = stay.into_iter().filter(|at| !inside(at, &gone)).collect();
    let still = said(now);
    // Of the words just typed nothing was said yet.
    let typed = from..new.len() - (old.len() - to);
    if let Some(at) = still
        .iter()
        .find(|at| at.start < typed.end && typed.start < at.end)
    {
        return Err(format!("{:?} is new and has an answer", &new[at.clone()]));
    }
    for at in said(was).iter().filter(|at| !typed_in(at)) {
        let (words, now) = (&old[at.clone()], after(at));
        let lives = inside(at, &stay) || !inside(at, &gone);
        match (lives, still.contains(&now)) {
            (true, false) if !grew(at) => return Err(format!("the answer of {words:?} is gone")),
            (false, true) => return Err(format!("the answer of {words:?} outlives the words")),
            _ => {}
        }
    }
    Ok(())
}

/// A copy of a sentence takes no answer along that still stands elsewhere, nor
/// one without the longer words that it was said in.
fn says_no_more(before: &World, world: &World, letter: &str, act: &str) -> Result<(), String> {
    let verb = act.split(' ').next().unwrap_or_default();
    if !["down", "double", "instead"].contains(&verb) {
        return Ok(());
    }
    let answers = |world: &World| {
        let d = &world.letters[letter].d;
        let text = d.real_text();
        let left = d.state.left.iter().filter(|left| left.said_in.is_some());
        let left = left.map(|left| (real(d, left.range.start)..real(d, left.range.end), left.how));
        let wide = d.state.wide.iter().filter(|wide| wide.said_in.is_some());
        let wide = wide.map(|wide| {
            let (start, end) = (wide.range.start, wide.range.end);
            (d.state.real(start)..d.state.real(end), wide.how)
        });
        let wide: Vec<_> = wide.collect();
        let mut all: BTreeMap<String, usize> = BTreeMap::new();
        for (at, how) in left {
            let holds =
                |(wide, _): &(Range<usize>, _)| wide.start <= at.start && at.end <= wide.end;
            let said = format!("{:?}, {how:?}", &text[at.clone()]);
            if !wide.iter().any(holds) {
                *all.entry(format!("{said}, alone")).or_default() += 1;
            }
            *all.entry(said).or_default() += 1;
        }
        for (at, how) in wide {
            *all.entry(format!("{:?}, {how:?}", &text[at])).or_default() += 1;
        }
        all
    };
    let was = answers(before);
    let more = |(said, times): &(String, usize)| was.get(said).is_none_or(|was| was < times);
    match answers(world).into_iter().find(more) {
        Some((said, _)) => Err(format!("nobody said it so often: {said}")),
        None => Ok(()),
    }
}

/// Of a name that waits, what stands beside the one that is forgotten waits on.
fn forgets_only_that(
    world: &mut World,
    before: &World,
    letter: &str,
    act: &str,
) -> Result<(), String> {
    if !act.starts_with("forget ") {
        return Ok(());
    }
    let mut before = before.clone();
    let asked = before.mentions(letter);
    let asked = asked.iter().filter(|m| matches!(m.is, Is::Asked(_)));
    let (was, text) = (
        &before.letters[letter].d,
        before.letters[letter].d.real_text(),
    );
    let all = world.mentions(letter);
    let now = &world.letters[letter].d;
    // Where each word was, and where it is now.
    let mut gone = Vec::new();
    for p in &was.state.places {
        let still = now.state.places.iter().find(|q| q.id == p.id);
        let Some(q) = still.filter(|q| p.words.is_some() && q.words.is_none()) else {
            continue;
        };
        gone.push((
            real(was, p.range.start)..real(was, p.range.end),
            real(now, q.range.start)..real(now, q.range.end),
        ));
    }
    let meet = |a: &Range<usize>, b: &Range<usize>| a.start < b.end && b.start < a.end;
    for m in asked {
        if !gone.iter().any(|(was, _)| meet(was, &m.real)) {
            continue;
        }
        for at in super::world::tokens(&text[m.real.clone()]) {
            let at = m.real.start + at.start..m.real.start + at.end;
            let word = &text[at.clone()];
            let says = word.chars().count() > 2
                && word.chars().all(char::is_alphabetic)
                && word.starts_with(char::is_uppercase)
                && !stems(word).is_empty()
                && !is_too_wide(word);
            if !says || gone.iter().any(|(was, _)| meet(was, &at)) {
                continue;
            }
            let answered = |left: &LeftAsIs| {
                left.said_in.is_some()
                    && meet(
                        &(real(was, left.range.start)..real(was, left.range.end)),
                        &at,
                    )
            };
            // "Elm Row Ltd" was kept, with the alias of "Elm" in it: an answer
            // for just the words that are asked about.
            let words = super::world::span(was, m.real.clone());
            let mut wide = was.state.wide.iter();
            let whole = wide.any(|wide| wide.said_in.is_some() && wide.range == words);
            if whole || was.state.left.iter().any(answered) {
                continue;
            }
            let moved = |at: usize| {
                let past = gone.iter().rev().find(|(was, _)| was.end <= at);
                past.map_or(at, |(was, now)| at - was.end + now.end)
            };
            let at = moved(at.start)..moved(at.end);
            if !(all.iter()).any(|n| !matches!(n.is, Is::Left(_)) && meet(&n.real, &at)) {
                return Err(format!("{word:?} is forgotten, too"));
            }
        }
    }
    Ok(())
}

/// A name that a scan finds inside longer words that were left is asked about
/// as far as it would be if they hadn't been.
fn finds_whole_names(
    world: &mut World,
    before: &World,
    letter: &str,
    act: &str,
) -> Result<(), String> {
    let Some(found) = act.strip_prefix("detect ") else {
        return Ok(());
    };
    let d = &before.letters[letter].d;
    let text = d.real_text();
    // Also words with an answer in which the user marked something since.
    let wide = d.state.wide.iter().filter(|wide| wide.said_in.is_some());
    let wide = wide.map(|wide| d.state.real(wide.range.start)..d.state.real(wide.range.end));
    let left: Vec<_> = (d.state.left.iter())
        .map(|left| real(d, left.range.start)..real(d, left.range.end))
        .chain(wide)
        .collect();
    let inside = |at: &Range<usize>| {
        let longer = |long: &Range<usize>| {
            long.start <= at.start
                && at.end <= long.end
                && stems(&text[long.clone()]).len() > stems(&text[at.clone()]).len()
        };
        left.iter().find(|long| longer(long)).cloned()
    };
    let Some(at) = d.state.text.find(found) else {
        return Ok(());
    };
    let at = at..at + found.len();
    let own = real(d, at.start)..real(d, at.end);
    // No finder takes the "Ann" of "MorrisAnn".
    let part = char::is_alphanumeric;
    if text[..own.start].ends_with(part) || text[own.end..].starts_with(part) {
        return Ok(());
    }
    let around = inside(&own);
    // "Ann" of an "Ann Lee" that was left has its answer; with a name behind
    // both, it may be that one's.
    let next = tokens(&text).into_iter().find(|at| own.end <= at.start);
    let goes_on = next.is_some_and(|next| {
        text[own.end..next.start].chars().all(|c| c == ' ')
            && text[next].starts_with(char::is_uppercase)
    });
    let answered =
        |long: &Range<usize>| !is_too_wide(&text[long.clone()]) && (own.end < long.end || !goes_on);
    if !around.as_ref().is_some_and(answered) {
        asks_what_it_found(world, before, letter, &own)?;
    }
    // What is left of words that were typed into has no answer any more.
    let rest = |left: &LeftAsIs| {
        left.said_in.is_none() && (real(d, left.range.start)..real(d, left.range.end)) == own
    };
    let said = d.state.wide.iter().filter(|wide| wide.said_in.is_some());
    let said = said.map(|wide| d.state.real(wide.range.start)..d.state.real(wide.range.end));
    let said: Vec<_> = said
        .filter(|wide| wide.start <= own.start && own.end <= wide.end)
        .collect();
    let expired = d.state.left.iter().any(rest) && said.is_empty();
    let Some(long) = around.or(expired.then(|| own.clone())) else {
        return Ok(());
    };
    let mut plain = before.clone();
    let state = &mut plain.letters.get_mut(letter).expect("a letter").d.state;
    (state.left, state.wide) = (Vec::new(), Vec::new());
    // As far as the scan alone reads it: what is known beside it, "Орлов В.",
    // makes a guess of "Орлов С. В.".
    let one = Detection {
        range: at,
        category: kind_of(found),
        score: 1.,
        recognizer: Recognizer::Model,
    };
    let alone = plain.letters[letter].d.clone();
    let owner = plain.owner(letter);
    let read = plain.within(&owner, |project, _| project.finds(&alone, vec![one]));
    let read: Vec<_> = (read.iter().flatten())
        .map(|f| alone.state.real(f.range.start)..alone.state.real(f.range.end))
        .collect();
    if plain.step(&format!("{letter}: {act}")).is_err() {
        return Ok(());
    }
    let meet = |a: &Range<usize>, b: &Range<usize>| a.start < b.end && b.start < a.end;
    let now = world.mentions(letter);
    // Of "Belle Le" the user said that just these are the words.
    let exact = d.state.left.iter().filter(|left| left.corrected);
    let exact: Vec<_> = exact
        .map(|left| real(d, left.range.start)..real(d, left.range.end))
        .collect();
    // Only a person's name is read further than it was found.
    let person =
        |m: &Mention| matches!(&m.is, Is::Asked(asked) if asked.category == Category::Person);
    for m in plain.mentions(letter) {
        // Over a line end it only guesses, and no guess takes left words.
        let guess = !read.contains(&m.real);
        let holds = |at: &Range<usize>| m.real.start <= at.start && at.end <= m.real.end;
        let wider = m.real.start <= own.start
            && own.end <= m.real.end
            && m.real != own
            && !m.words.contains('\n');
        // An answer beside it counts as before.
        let other = left.iter().any(|at| *at != long && meet(at, &m.real));
        let is_said =
            |at: &Range<usize>| m.real == *at || stems(&text[at.clone()]) == stems(&m.words);
        if !wider
            || guess
            || exact.iter().any(holds)
            || other
            || !person(&m)
            || is_said(&long)
            || said.iter().any(is_said)
        {
            continue;
        }
        for at in tokens(&m.words) {
            let at = m.real.start + at.start..m.real.start + at.end;
            if !(now.iter()).any(|n| !matches!(n.is, Is::Left(_)) && meet(&n.real, &at)) {
                return Err(format!("{:?} is found without {:?}", found, &text[at]));
            }
        }
    }
    Ok(())
}

/// Of a name that a scan finds, the words are asked about that were left only as
/// the end of others: "Robert" of "office Robert" in "Robert Stone".
fn asks_what_reaches_out(
    world: &mut World,
    before: &World,
    letter: &str,
    act: &str,
) -> Result<(), String> {
    let found = act.strip_prefix("scan ").or(act.strip_prefix("detect "));
    // Across a format nobody can put one alias.
    let marks = ['|', '#', '=', '\\', '§', '*', '_', '~', '`', '[', ']', '<'];
    let Some(found) = found.filter(|found| !found.contains(marks)) else {
        return Ok(());
    };
    let d = &before.letters[letter].d;
    let text = d.real_text();
    let Some(own) = text.find(found).map(|at| at..at + found.len()) else {
        return Ok(());
    };
    // Where each of its words has its answer in this Project, nothing is asked:
    // what is a rest since has that of the longer words around it.
    let here = match before.owner(letter) {
        Owner::Project(id) => id.to_string(),
        Owner::Letter(_) => String::new(),
    };
    let is_here = |said_in: &Option<String>| said_in.as_deref() == Some(&here[..]);
    let has = |all: &Range<usize>, at: &Range<usize>| all.start <= at.start && at.end <= all.end;
    let around = |at: &Range<usize>| {
        let mut wide = d.state.wide.iter().filter(|wide| is_here(&wide.said_in));
        wide.any(|wide| {
            has(
                &(d.state.real(wide.range.start)..d.state.real(wide.range.end)),
                at,
            )
        })
    };
    let answered = |at: &Range<usize>| {
        d.state.left.iter().any(|left| {
            has(&(real(d, left.range.start)..real(d, left.range.end)), at)
                && (is_here(&left.said_in) || left.said_in.is_none() && around(at))
        })
    };
    if capitals(&text, &own).iter().all(answered) {
        return Ok(());
    }
    let left = d.state.left.iter().filter(|left| left.said_in.is_some());
    let left = left.map(|left| real(d, left.range.start)..real(d, left.range.end));
    let reach = |at: &Range<usize>| {
        let cut = at.start < own.start && at.end < own.end;
        cut && own.start < at.end || own.start < at.start && at.start < own.end && own.end < at.end
    };
    // A whole name that was left has its answer, where the find goes on with no
    // word of a name: "Robert" of "Robert Stone" in "Stone paid. Robert".
    let whole = |at: &Range<usize>| {
        let name = NAMES.iter().flat_map(|forms| forms.iter());
        let blank = |c: char| !c.is_alphabetic();
        let next = match at.start < own.start {
            true => (text[at.end..own.end].strip_prefix(' ')).and_then(|rest| rest.chars().next()),
            false => (text[own.start..at.start].strip_suffix(' '))
                .and_then(|rest| rest.rsplit(blank).next()?.chars().next()),
        };
        let mut name = name.filter(|name| name.contains(' '));
        let said = on_one_line(&text[at.clone()]);
        name.any(|name| **name == *said) && !next.is_some_and(char::is_uppercase)
    };
    // So has one word with a hyphen, where the find ends at it: "Smith-" of
    // "Smith-\nJones".
    let half = |at: &Range<usize>| {
        text[at.start..own.end.max(at.start)].ends_with('-')
            && !on_one_line(&text[at.clone()]).contains(' ')
    };
    let left = left.filter(reach).filter(|at| !whole(at) && !half(at));
    let left: Vec<_> = left.collect();
    // Of just these words, or of some of them, it has its answer.
    let said: Vec<_> = wide(d)
        .filter(|at| own.start <= at.start && at.end <= own.end)
        .collect();
    // Now, or once the question that stands over them has its answer.
    let mut later = world.clone();
    let _ = later.step(&format!("{letter}: all"));
    let (now, later) = (world.mentions(letter), later.mentions(letter));
    // "Mr Daniel" has the answer of this "Daniel", too, where mdoc asks about the
    // "Hart" after it.
    let titled = |at: &Range<usize>| {
        let before = text[at.start..own.start.max(at.start)].split_whitespace();
        let titles: Vec<_> = before
            .map(|w| TITLES.contains(&w.trim_matches('.').to_lowercase().as_str()))
            .collect();
        let rest = at.end..own.end;
        !titles.is_empty()
            && !titles.contains(&false)
            && (now.iter()).any(|m| !matches!(m.is, Is::Left(_)) && rest.contains(&m.real.start))
    };
    let left: Vec<_> = left.into_iter().filter(|at| !titled(at)).collect();
    let mut words = capitals(&text, &own);
    words.retain(|at| (said.iter()).all(|said| at.start < said.start || said.end < at.end));
    for at in words {
        let of_other = left.iter().any(|l| l.start <= at.start && at.end <= l.end);
        let meets = |m: &Mention| m.real.start < at.end && at.start < m.real.end;
        let mut all = now.iter().chain(&later);
        if of_other && !all.any(|m| !matches!(m.is, Is::Left(_)) && meets(m)) {
            return Err(format!("{:?} of {found:?} is not asked about", &text[at]));
        }
    }
    Ok(())
}

/// Each word that the user marks is asked about, or has its alias already,
/// whatever was said before of it or of longer words around it.
fn asks_what_was_marked(
    world: &mut World,
    before: &World,
    letter: &str,
    act: &str,
) -> Result<(), String> {
    let Some(marked) = act.strip_prefix("mark ") else {
        return Ok(());
    };
    let kind = |kind| marked.strip_suffix(kind);
    let marked = kind("=org").or(kind("=other")).unwrap_or(marked);
    let (words, nth) = marked.split_once('#').unwrap_or((marked, "0"));
    let words = words.replace("\\n", "\n");
    let text = before.letters[letter].d.real_text();
    let nth = nth.parse().unwrap_or(0);
    let Some((at, _)) = text.match_indices(&words).nth(nth) else {
        return Ok(());
    };
    let own = at..at + words.len();
    let now = world.mentions(letter);
    let mut marked = capitals(&text, &own);
    marked.retain(|at| !bare_alias(&text[at.clone()]));
    // Of a longer find that waits, "Ltd" alone is left, which is no firm.
    let all = text[own.clone()].trim_end_matches('.').len();
    marked.retain(|at| {
        at.len() == all || !super::world::no_find(&text[at.clone()], Category::Organization)
    });
    for at in marked {
        let meets = |m: &Mention| m.real.start < at.end && at.start < m.real.end;
        if !(now.iter()).any(|m| !matches!(m.is, Is::Left(_)) && meets(m)) {
            return Err(format!("{:?} is marked, and not asked about", &text[at]));
        }
    }
    Ok(())
}

/// However far mdoc reads the name that a scan found at `own`, it asks about no
/// less of these words than if it had read just them.
fn asks_what_it_found(
    world: &mut World,
    before: &World,
    letter: &str,
    own: &Range<usize>,
) -> Result<(), String> {
    let text = before.letters[letter].d.real_text();
    let words = &text[own.clone()];
    let nth = text[..own.start].matches(words).count();
    let mut plain = before.clone();
    let found = format!("{letter}: scan {words}#{nth}");
    // Across a format it takes a find apart, which is no reading further.
    let marks = ['|', '#', '=', '*', '_', '~', '`', '[', ']', '<', '\n'];
    if words.contains(marks) || plain.step(&found).is_err() {
        return Ok(());
    }
    let meet = |a: &Range<usize>, b: &Range<usize>| a.start < b.end && b.start < a.end;
    let asks = |m: &Mention, at: &Range<usize>| !matches!(m.is, Is::Left(_)) && meet(&m.real, at);
    let (was, now) = (plain.mentions(letter), world.mentions(letter));
    // A find under another question is asked about after that one.
    let d = &world.letters[letter].d;
    let finds = d.state.finds.iter();
    let finds: Vec<_> = finds
        .map(|f| d.state.real(f.range.start)..d.state.real(f.range.end))
        .collect();
    let asked = |m: &Mention| matches!(m.is, Is::Asked(_));
    let waits = |at: &Range<usize>| {
        let mut finds = finds.iter().filter(|find| meet(find, at));
        finds.any(|find| now.iter().any(|m| asked(m) && meet(&m.real, find)))
    };
    for at in capitals(&text, own) {
        if was.iter().any(|m| asks(m, &at)) && !now.iter().any(|m| asks(m, &at)) && !waits(&at) {
            return Err(format!("{:?} is found, and not asked about", &text[at]));
        }
    }
    Ok(())
}

/// A question about a name inside words that were left stays, whatever happens
/// elsewhere, or if the letter moves; and what a scan finds there is one.
fn still_asked(world: &mut World, before: &World, letter: &str, act: &str) -> Result<(), String> {
    let (verb, rest) = act.split_once(' ').unwrap_or((act, ""));
    let mut before = before.clone();
    let ids: Vec<String> = before.letters.keys().cloned().collect();
    for id in ids {
        let here = id == letter;
        if here && !matches!(verb, "scan" | "forget" | "move" | "add") {
            continue;
        }
        let was = before.mentions(&id);
        let (d, text) = (&before.letters[&id].d, before.letters[&id].d.real_text());
        if world.letters[&id].d.real_text() != text {
            continue;
        }
        // One that only another letter's names raise goes with them, as in
        // words that nobody left.
        let stored = |m: &&Mention| {
            let mut finds = d.state.finds.iter();
            finds.any(|f| f.range == span(d, m.real.clone()))
        };
        let asked = (was.iter()).filter(|m| matches!(m.is, Is::Asked(_)));
        let mut all: Vec<Range<usize>> = asked.filter(stored).map(|m| m.real.clone()).collect();
        if here && verb == "scan" {
            let (words, nth) = rest.split_once('#').unwrap_or((rest, "0"));
            let part =
                |c: char| c.is_alphanumeric() || is_combining_mark(c) || "-'\u{200e}".contains(c);
            let there = text.match_indices(words).nth(nth.parse().unwrap_or(0));
            let there = there.map(|(at, _)| at..at + words.len()).filter(|at| {
                !text[..at.start].ends_with(part)
                    && !text[at.end..].starts_with(part)
                    && !stems(words).is_empty()
                    && !bare_alias(words)
            });
            // The answer counts, also after another scan; that for a firm with its
            // legal form is for the firm without it, too, but for no person.
            let answered = |at: &Range<usize>| {
                let left = d.state.left.iter().filter(|left| left.said_in.is_some());
                let left = left.map(|left| {
                    let own = real(d, left.range.start)..real(d, left.range.end);
                    (own, left.how)
                });
                // Also where the user said something of a part of it since.
                let wide = d.state.wide.iter().filter(|wide| wide.said_in.is_some());
                let wide = wide.map(|wide| {
                    let own = d.state.real(wide.range.start)..d.state.real(wide.range.end);
                    (own, wide.how)
                });
                // An answer about "Ann Lee" says nothing of the "Mr" before her.
                let own_words = tokens(&text[at.clone()]).into_iter().find(|word| {
                    let word = text[at.clone()][word.clone()].to_lowercase();
                    !TITLES.contains(&word.as_str())
                });
                let start = own_words.map_or(at.start, |word| at.start + word.start);
                left.chain(wide).any(|(own, how)| {
                    if own == *at {
                        return true;
                    }
                    let inside = own.start <= start && at.end <= own.end;
                    let (own, found) = (stems(&text[own]), stems(&text[at.clone()]));
                    let (Left::Keep(kind) | Left::NotAName(kind)) = how;
                    let one_firm = kind == Category::Organization
                        && kind_of(words) == Category::Organization
                        && own.len() == found.len() + 1
                        && firm(&found).1.is_none()
                        && firm(&own).0 == firm(&found).0;
                    inside && (own == found || one_firm)
                })
            };
            all.extend(there.filter(|at| !answered(at)));
        }
        let now = world.mentions(&id);
        for at in all {
            let long = left_around(d, &at).filter(|long| {
                is_too_wide(&text[long.clone()])
                    && stems(&text[long.clone()]) != stems(&text[at.clone()])
            });
            let mut now = now.iter().filter(|n| !matches!(n.is, Is::Left(_)));
            if let Some(long) = long
                && !now.any(|n| n.real.start < at.end && at.start < n.real.end)
            {
                return Err(format!(
                    "nobody asks about {:?} in {:?} of {id}",
                    &text[at], &text[long]
                ));
            }
        }
    }
    Ok(())
}

/// A lone word that two of the letter fit is neither's, and a title is no
/// first name.
/// `stood`: the words that ever stood under each number.
fn fits_one(
    world: &World,
    letter: &str,
    asked: &[Proposal],
    stood: &BTreeMap<Number, BTreeSet<String>>,
    typed: bool,
) -> Result<(), String> {
    let names = (world.names.get(&world.owner(letter)).cloned()).unwrap_or_default();
    let found = &world.letters[letter].found;
    let state = &world.letters[letter].d.state;
    let places = &state.places;
    for p in asked {
        // "Miss" taken for a first name: "Miss A. L." and "Miss Ann Lee" are
        // somebody known, with the title.
        let lone = |rest: &str| stems(rest).len() == 1 && super::world::says_more(rest);
        // A known limit: with "Ann" typed over "J. M." in the waiting find "Miss
        // J. M.", that find is asked about as it stands.
        let over =
            typed && !found.contains(&p.words) && state.finds.iter().any(|f| f.range == p.at);
        if !over && p.words.strip_prefix("Miss ").is_some_and(lone) {
            return Err(format!("a title is asked about: {:?}", p.words));
        }
        let Whose::Known(number) = p.whose else {
            continue;
        };
        let words = stems(&p.words);
        let firm = names
            .get(names.root(number))
            .is_some_and(|n| n.category != Category::Person);
        let said = |q: &&Place| {
            q.number == number && q.words.as_deref().map(stems) == Some(stems(&p.words))
        };
        if firm
            && p.category == Category::Person
            && words.len() == 1
            && !places.iter().any(|q| said(&q))
            && places.iter().any(|q| {
                q.number == number
                    && q.words
                        .as_deref()
                        .is_some_and(|w| !q.by_hand && fuller(w, &p.words))
            })
        {
            return Err(format!("{:?} joins a firm", p.words));
        }
        let person = p.category == Category::Person && p.words.is_ascii();
        let under = |same: bool| {
            let mut under = places.iter().filter(|q| q.number == number);
            under.any(|q| {
                let full = q.words.as_deref().unwrap_or_default();
                let long = stems(full).iter().filter(|w| w.len() > 1).count() > 1;
                (stems(full) == words) == same && (same || long && fuller(full, &p.words))
            })
        };
        // "M. Lee" of this very "A. M. Lee" was replaced.
        let inside = places.iter().any(|q| {
            q.number == number && p.range.start <= q.range.start && q.range.end <= p.range.end
        });
        let gone = places.iter().any(|q| {
            let fits = |all: &BTreeSet<String>| all.iter().any(|w| may_be(w, &p.words));
            q.words.is_none() && stood.get(&q.number).is_none_or(fits)
        });
        // "Hart Daniel" was replaced for him there before.
        let known = (state.once.iter()).any(|o| o.number == number && stems(&o.words) == words);
        if person && gone && !inside && under(false) && !under(true) && !known {
            return Err(format!("{:?} may be the forgotten one", p.words));
        }
        let raw = p.words.to_lowercase();
        let russian = ["петров", "титов"].contains(&&raw[..]);
        let latin = person && words.iter().all(|w| w.is_ascii());
        let russian = russian && p.category == Category::Person;
        if !(latin || russian) || words.len() != 1 || words[0].len() < 3 {
            continue;
        }
        let says = |q: &Place, word: &str| {
            let words = q.words.as_deref().unwrap_or_default().to_lowercase();
            words.split(|c: char| !c.is_alphabetic()).any(|w| w == word)
        };
        // "Олега Титова" is a Титов in a case, and "Вера Титова" may be one for
        // all that anybody knows; "Анна Титова" is none.
        let in_case = |q: &Place| {
            let ends = [
                ("а", &["ивана", "олега", "вера"][..]),
                ("у", &["ивану", "антону"]),
            ];
            let full = q.words.as_deref().map(stems).unwrap_or_default();
            let initials = full.iter().filter(|w| w.chars().count() > 1).count() == 1;
            ends.iter().any(|(end, first)| {
                says(q, &format!("{raw}{end}"))
                    && (initials || first.iter().any(|name| says(q, name)))
            })
        };
        // "Peter Roberts" is no Robert beside "Robert Stone", nor is that one a
        // Roberts: only a surname is one beside another.
        let with_s = format!("{}s", words[0]);
        // Also after a title: "Mr Harts".
        let ends_so = raw.split_whitespace().next_back() == Some(&with_s[..]);
        let written = if ends_so { &with_s } else { &words[0] };
        let last = |q: &Place| {
            let full = q.words.as_deref().map(stems).unwrap_or_default();
            full.len() > 1 && full.last() == Some(&words[0])
        };
        // "Hart" of "Петрова Hart" is her first name.
        let after_russian = |q: &Place| {
            let full = q.words.as_deref().map(stems).unwrap_or_default();
            full.iter().any(|w| w.ends_with("ов") || w.ends_with("ова"))
        };
        let of_root = |q: &&Place| names.root(q.number) == names.root(number);
        let surname = places.iter().filter(of_root).any(last);
        // In "ПЕТРОВ Титов" the surname is the first word: nobody's surname in a
        // case takes the other one from him.
        let given = places.iter().filter(of_root).any(|q| {
            let full = q.words.as_deref().map(stems).unwrap_or_default();
            let first = full.first().filter(|w| **w != raw);
            says(q, &raw) && first.is_some_and(|w| w.ends_with("ов") || w.ends_with("ова"))
        });
        let fits = |q: &Place| match russian {
            true => says(q, &raw) || !given && in_case(q),
            false => says(q, written) || surname && last(q) && !after_russian(q),
        };
        // No man's name is a woman's.
        let text = &world.letters[letter].d.state.text;
        let woman = title(&text[..p.range.start], &p.words);
        // "Mr Ann Lee" put by hand under "Lee, saw" gives that one no title.
        let only_there = |q: &Place| {
            let all = places.iter().filter(|o| o.number == q.number && !o.by_hand);
            let mut found = all.filter_map(|o| o.words.as_deref());
            let full = q.words.as_deref().unwrap_or_default();
            q.by_hand && found.any(|words| !says_more_of(full, words, true, false))
        };
        // A title in another letter of the Project counts for everybody.
        let there = |number: Number| -> BTreeSet<bool> {
            let all = world.letters_of(&world.owner(letter)).into_iter();
            all.filter(|l| l != letter)
                .flat_map(|l| {
                    let state = &world.letters[&l].d.state;
                    let its = |q: &&Place| names.root(q.number) == number;
                    let said = |q: &Place| title(&state.text[..q.range.start], q.words.as_deref()?);
                    state
                        .places
                        .iter()
                        .filter(its)
                        .filter_map(said)
                        .collect::<Vec<_>>()
                })
                .collect()
        };
        let titles = |number: Number| {
            let theirs = places.iter().filter(|q| names.root(q.number) == number);
            let theirs = theirs.filter(|q| !only_there(q));
            let theirs: Vec<_> = theirs
                .filter_map(|q| Some((q, q.words.as_deref()?)))
                .filter(|(_, words)| stems(words).len() > 1)
                .collect();
            // "Miss Ann Lee", who still waits beside "Mr Ann Lee", is the same.
            let waits = asked.iter().filter(|p| {
                let same = |words: &str| stems(words) == stems(&p.words);
                let known = matches!(p.whose, Whose::Known(n) if names.root(n) == number);
                known && stems(&p.words).len() > 1 || theirs.iter().any(|(_, words)| same(words))
            });
            let waits = waits.filter_map(|p| title(&text[..p.range.start], &p.words));
            let titles: BTreeSet<bool> = (theirs.iter())
                .filter_map(|(q, words)| title(&text[..q.range.start], words))
                .chain(waits)
                .chain(there(number))
                .collect();
            titles
        };
        let other = |number: Number| woman.is_some_and(|woman| titles(number) == [!woman].into());
        let of = |lone: bool| -> BTreeSet<Number> {
            // What a mark glues to a word makes another word of it.
            let own = |p: &&Place| !p.words.iter().any(|w| w.contains('\u{200e}'));
            // "ann.lee@x.invalid" is nobody "Ann" may be short for.
            let person = |p: &&Place| {
                let name = names.get(names.root(p.number));
                name.is_some_and(|name| name.category == Category::Person)
                    && !p.words.iter().any(|words| words.contains('@'))
            };
            let fit = places.iter().filter(own).filter(person).filter(|p| {
                let full = p.words.as_deref().map(stems).unwrap_or_default();
                let long = full.iter().filter(|w| w.len() > 1).count();
                full.contains(&words[0])
                    && (lone || fits(p))
                    && if lone { full.len() == 1 } else { long > 1 }
            });
            let fit = fit.map(|p| names.root(p.number));
            fit.filter(|number| lone || !other(*number)).collect()
        };
        let root = names.root(number);
        // Words that the user corrected are a whole name, and once were this
        // person's.
        let state = &world.letters[letter].d.state;
        let own = state.finds.iter().any(|f| f.corrected && f.range == p.at)
            && (state.once.iter())
                .filter(|once| !once.by_hand)
                .any(|once| names.root(once.number) == root && stems(&once.words) == words);
        let fixed = state.finds.iter().any(|f| f.corrected && f.range == p.at);
        // The user said once that they are his, and left them as they are.
        let said = (state.once.iter())
            .any(|once| names.root(once.number) == root && stems(&once.words) == words);
        if other(root) && !of(true).contains(&root) && !fixed && !said {
            return Err(format!("{:?} has the other title than {number}", p.words));
        }
        // Nor is "Hart" Daniel Harts, whatever a title says of others.
        let long = |q: &&Place| (q.words.as_deref()).is_some_and(|w| stems(w).len() > 1);
        let mut theirs = places.iter().filter(of_root).filter(long).peekable();
        // "Hart, Harts" as one name says "Hart" too.
        let only_with_s = theirs.peek().is_some()
            && theirs.all(|q| last(q) && says(q, &with_s) && !says(q, &raw));
        if raw == words[0] && only_with_s && !of(true).contains(&root) && !own && !fixed && !said {
            return Err(format!("{:?} is only like {number}", p.words));
        }
        let fits_two = of(false).len() > 1 && of(false).contains(&root);
        if fits_two && !of(true).contains(&root) && !own && !said {
            return Err(format!("{:?} fits two, but is {number}", p.words));
        }
        // Everybody else of the Project counts as if they stood in the letter.
        let whole = |w: &str| {
            let all = stems(w);
            let long = all.iter().filter(|w| w.chars().count() > 1).count();
            // "Lee" is no word of "Leeирнову", typed into another.
            let latin = |c: char| !c.is_alphabetic() || c < '\u{250}';
            // What a mark glues to a word makes another word of it.
            let glued = w.contains(['@', '\u{200e}']);
            long > 1 && all.contains(&words[0]) && !glued && w.chars().all(latin)
        };
        let elsewhere = world.letters_of(&world.owner(letter)).into_iter();
        let elsewhere = elsewhere.flat_map(|l| &world.letters[&l].d.state.places);
        // "Roberts" stands in "Peter Roberts" as it is, and is only a case of the
        // name in "Robert Stone".
        let his = (places.iter().filter(of_root).filter(long)).any(|q| says(q, &raw));
        let mut others = elsewhere
            .filter(|q| !q.by_hand && names.root(q.number) != root)
            .filter(|q| !his || says(q, &raw))
            .filter(|q| !places.iter().any(|here| here.number == q.number))
            .filter(|q| {
                (names.get(names.root(q.number))).is_some_and(|n| n.category == Category::Person)
            })
            .filter_map(|q| Some((q.number, q.words.as_deref().filter(|w| whole(w))?)));
        // A full name put there by hand leaves the open "Hart" what it is.
        let named_here = places.iter().any(|q| {
            !q.by_hand && names.root(q.number) == root && q.words.as_deref().is_some_and(whole)
        });
        let taken = latin
            && named_here
            && woman.is_none()
            && of(false).contains(&root)
            && of(true).is_empty()
            && !(own || fixed || said);
        if taken && let Some((other, full)) = others.next() {
            return Err(format!(
                "{:?} may be {full:?}, {other}, but is {number}",
                p.words
            ));
        }
        // So does the "Mr Hart" of another letter beside "Ms Maya Hart".
        let theirs = titles(root);
        let goes_by = |(n, name): &(Number, &Name)| {
            let all = world.letters_of(&world.owner(letter)).into_iter();
            let mut its = (all.flat_map(|l| &world.letters[&l].d.state.places))
                .filter(|q| names.root(q.number) == *n)
                .peekable();
            let lone =
                |q: &Place| !q.by_hand && q.words.as_deref().is_some_and(|w| stems(w) == words);
            name.category == Category::Person
                && its.peek().is_some()
                && its.all(lone)
                && there(*n).len() == 1
                && theirs.len() == 1
                && there(*n) != theirs
        };
        if taken && let Some((other, _)) = names.iter().find(goes_by) {
            return Err(format!("{:?} may be {other}, but is {number}", p.words));
        }
    }
    Ok(())
}

/// "Hart" beside a new Maya Hart is not hers where the Project knows another
/// Hart: Daniel, or a "Mr Hart" where she is a Ms.
fn new_and_known(world: &World, letter: &str, asked: &[Proposal]) -> Result<(), String> {
    let owner = world.owner(letter);
    let names = world.names.get(&owner).cloned().unwrap_or_default();
    let state = &world.letters[letter].d.state;
    let plain = |w: &str| w.chars().all(|c| c.is_ascii_alphabetic() || c == ' ');
    let person = |p: &&Proposal| p.category == Category::Person && plain(&p.words);
    if state.finds.iter().any(|f| f.corrected) || !state.once.is_empty() {
        return Ok(());
    }
    let before = |p: &Proposal| title(&state.text[..p.range.start], &p.words);
    // Everybody whom the other letters name, with their titles.
    let mut known: BTreeMap<Number, (BTreeSet<Vec<String>>, BTreeSet<bool>)> = BTreeMap::new();
    for id in world.letters_of(&owner).iter().filter(|id| *id != letter) {
        let there = &world.letters[id].d.state;
        for q in &there.places {
            let words = q.words.as_deref().unwrap_or_default();
            let one = known.entry(names.root(q.number)).or_default();
            // By hand nobody can say what this one is called.
            let said = !q.by_hand && plain(words);
            one.0.insert(if said { stems(words) } else { Vec::new() });
            one.1.extend(title(&there.text[..q.range.start], words));
        }
    }
    let here = |n: Number| state.places.iter().any(|q| names.root(q.number) == n);
    known.retain(|n, _| {
        names
            .get(*n)
            .is_some_and(|x| x.category == Category::Person)
            && !here(*n)
    });
    for p in asked.iter().filter(person) {
        let words = stems(&p.words);
        if words.len() != 1 || words[0].len() < 3 || before(p).is_some() {
            continue;
        }
        let new = |f: &&Proposal| {
            let all = stems(&f.words);
            let long = all.len() > 1 && all.iter().all(|w| w.len() > 1);
            !matches!(p.whose, Whose::Known(_)) && f.whose == p.whose && long
        };
        let full: Vec<_> = asked.iter().filter(person).filter(new).collect();
        if !full.iter().any(|f| stems(&f.words).last() == words.last()) {
            continue;
        }
        let titles: BTreeSet<bool> = full.iter().filter_map(|f| before(f)).collect();
        let fits = |(_, (all, theirs)): &(&Number, &(BTreeSet<Vec<String>>, BTreeSet<bool>))| {
            let one = |w: &Vec<String>| {
                w.len() > 1 && w.iter().all(|w| w.len() > 1) && w.last() == words.last()
            };
            let lone = all.iter().all(|w| *w == words);
            let other = titles.len() == 1 && theirs.len() == 1 && titles != *theirs;
            all.iter().any(one) || lone && other
        };
        if let Some((number, _)) = known.iter().find(fits) {
            return Err(format!("{:?} may be {number}, but is new", p.words));
        }
    }
    Ok(())
}

/// A hyphen at a line end inside a paragraph parts no double name and no number:
/// who asks about "Smith-" or replaces it has "Jones" in the next line, too, and
/// what is known on one line is asked about.
fn goes_over_lines(world: &mut World, letter: &str) -> Result<(), String> {
    let d = &world.letters[letter].d;
    let text = d.real_text();
    // What the user corrected is as they said.
    let fixed = d.state.finds.iter().any(|one| one.corrected)
        || d.state.left.iter().any(|one| one.corrected)
        || d.state.places.iter().any(|one| one.corrected);
    if fixed || !text.contains("-\n") {
        return Ok(());
    }
    // Where an alias ends, and where one starts.
    let places = d.state.places.iter().map(|place| &place.range);
    let edges: BTreeSet<(usize, bool)> = places
        .flat_map(|at| [(real(d, at.end), true), (real(d, at.start), false)])
        .collect();
    let marks = ['|', '#', '`', '[', ']', '<', '*', '_', '~', '=', '\\', '§'];
    let part = |c: char| c.is_alphanumeric() || is_combining_mark(c);
    let split: Vec<_> = wide(d).collect();
    let rests = d.state.left.iter().filter(|left| left.said_in.is_none());
    let rests: Vec<_> = rests
        .map(|left| real(d, left.range.start)..real(d, left.range.end))
        .collect();
    let answers = d.state.left.iter().filter(|left| left.said_in.is_some());
    let answers: Vec<_> = answers
        .map(|left| real(d, left.range.start)..real(d, left.range.end))
        .collect();
    let (all, owner) = (world.mentions(letter), world.owner(letter));
    // The words of all who were replaced in the Project.
    let given: BTreeSet<String> = (world.letters_of(&owner).iter())
        .flat_map(|id| &world.letters[id].d.state.places)
        .filter_map(|place| place.words.as_deref())
        .flat_map(|words| words.split(|c: char| !part(c)).map(str::to_owned))
        .collect();
    for (at, _) in text.match_indices("-\n") {
        let line = text[..at].rsplit('\n').next().unwrap_or_default();
        let next = &text[at + 2..];
        let quoted = line.starts_with('>');
        let next = if quoted {
            next.strip_prefix("> ")
        } else {
            Some(next)
        };
        let Some(next) = next else { continue };
        let row = next.lines().next().unwrap_or_default();
        let one = line.rsplit(|c| !part(c)).next().unwrap_or_default();
        let other = next.split(|c| !part(c)).next().unwrap_or_default();
        if [line, row].iter().any(|line| line.contains(marks)) {
            continue;
        }
        let start = text.len() - next.len();
        let over = |at: &Range<usize>| {
            let mut all = (all.iter()).filter(|m| m.real.start < at.end && at.start < m.real.end);
            all.next()
                .map(|m| (m.real.clone(), matches!(m.is, Is::Left(_))))
        };
        let run = |c: char| !c.is_alphanumeric() && !is_combining_mark(c) && c != '-';
        let (head, tail) = (
            line.rsplit(run).next().unwrap_or_default(),
            next.split(run).next().unwrap_or_default(),
        );
        // "1." begins an item.
        let item = tail.chars().all(char::is_numeric) && next[tail.len()..].starts_with('.');
        let both = at - head.len()..start + tail.len();
        // Before a small letter the hyphen may cut a word in two, as in
        // "Brin-\nsett": only a known name with a hyphen is asked about there.
        let small = tail.starts_with(char::is_lowercase);
        let capital = |word: &str| {
            let first = word.chars().take(1).flat_map(char::to_uppercase);
            first.chain(word.chars().skip(1)).collect::<String>()
        };
        let mut lone = head.split('-').chain(tail.split('-'));
        if small && lone.any(|word| knows(world, &owner, &capital(word))) {
            continue;
        }
        if !head.is_empty()
            && tail.starts_with(char::is_alphanumeric)
            && !item
            && over(&both).is_none()
            && knows(world, &owner, &format!("{head}-{tail}"))
        {
            return Err(format!("nobody asks about {:?}", &text[both]));
        }
        // Nothing grows over an alias's edge, and beside one a half stands alone.
        if edges.contains(&(at, true)) || edges.contains(&(start, false)) {
            let grown = |m: &Mention| {
                matches!(m.is, Is::Asked(_)) && m.real.start < at && start < m.real.end
            };
            // But who is known by all of it is asked about, as on one line.
            let grown = all.iter().filter(|m| grown(m)).cloned().collect::<Vec<_>>();
            let mut grown = grown.iter();
            if let Some(m) = grown.find(|m| !knows(world, &owner, &on_one_line(&m.words))) {
                return Err(format!("{:?} reaches over an alias", m.words));
            }
            continue;
        }
        let opens = |c: char| c.is_uppercase() || c.is_numeric();
        let name = |word: &str| word.chars().count() > 1 && word.starts_with(opens);
        // "Bobкин-Петров" is no double name on one line either.
        let mixed = |word: &str| {
            let mut letters = word.chars().filter(|c| c.is_alphabetic());
            let latin = letters.next().is_some_and(|c| c.is_ascii());
            letters.any(|c| c.is_ascii() != latin)
        };
        if !name(one) || !name(other) || mixed(one) || mixed(other) {
            continue;
        }
        // An alias that goes over the hyphen, as of the find "So AB-12-", leaves
        // the other word alone, and one inside a word is no part of it: "Bob" of
        // "SmithBob-\nBob", where Smith has an alias.
        if edges.contains(&(at + 1, true)) {
            continue;
        }
        let inside = |ends: bool, word: Range<usize>| {
            let edge =
                move |(edge, is_end): &&(usize, bool)| *is_end == ends && word.contains(edge);
            edges.iter().filter(edge).map(|(edge, _)| *edge)
        };
        let (from, to) = (at - one.len(), start + other.len());
        let first = inside(true, from..at).max().unwrap_or(from)..at;
        let second = start..inside(false, start..to).min().unwrap_or(to);
        // Of an "x" typed right after an alias nothing is said.
        if !name(&text[first.clone()]) || !name(&text[second.clone()]) {
            continue;
        }
        let (one, other) = (over(&first), over(&second));
        // Each of them may have an answer of its own.
        let halves = match (&one, &other) {
            (Some((_, false)), None) | (None, Some((_, false))) => true,
            (Some((a, false)), Some((b, false))) => a != b,
            _ => false,
        };
        // Once the user marked one half of the whole name that has its answer, the
        // other one is asked about if somebody is known by it, as on one line.
        let split = (split.iter()).any(|at| at.start <= first.start && second.end <= at.end);
        let rest = |half: &Range<usize>| rests.iter().any(|at| at == half);
        let mut own = [&first, &second].into_iter().filter(|half| rest(half));
        let halves = halves
            && !(split
                && own.any(|half| {
                    let word = &text[half.clone()];
                    given.contains(word) || knows(world, &owner, word)
                }));
        // An answer counts no more after a move: the user's mark in its words
        // still parts them, and each part is asked about, as on one line.
        let both = &text[first.start..second.end];
        let mut moved = world.letters[letter].split.iter();
        let halves = halves && !moved.any(|words| words.contains(both));
        // So does the user's answer about one half at this very place: "So Smith"
        // waits on one line, too, where they kept the "Smith" of "Smith-Bo".
        // And so it does in a copy of that sentence.
        let own = [&first, &second];
        let copied = |at: &Range<usize>| {
            own.iter().any(|half| {
                let from = (at.start + first.start).checked_sub(half.start);
                at.len() == half.len()
                    && from.and_then(|from| text.get(from..from + both.len())) == Some(both)
            })
        };
        let halves = halves && !answers.iter().any(copied);
        // The test's own scan after an edit finds nothing, and so says nothing
        // of the other half: the next one does.
        if halves && world.letters[letter].read == text {
            return Err(format!("{:?} is parted", &text[first.start..second.end]));
        }
    }
    Ok(())
}

/// A lone word with an "s" that was called no name elsewhere is asked about in
/// a Project where a new letter with it is, whatever this letter itself says.
fn asked_after_a_move(world: &World, letter: &str, asked: &[Proposal]) -> Result<(), String> {
    let owner @ Owner::Project(id) = world.owner(letter) else {
        return Ok(());
    };
    let state = &world.letters[letter].d.state;
    let moved = state.left.iter().filter(|left| {
        let there = left
            .said_in
            .as_ref()
            .filter(|there| **there != id.to_string());
        there.is_some() && matches!(left.how, Left::NotAName(_))
    });
    for left in moved {
        let words = &state.text[left.range.clone()];
        let words = words.strip_prefix("Mr ").unwrap_or(words);
        let plain = words.chars().all(|c| c.is_ascii_alphabetic());
        let touches = |at: Range<usize>| at.start < left.range.end && left.range.start < at.end;
        let places = state.places.iter().map(|p| p.range.clone());
        let mut stands = places.chain(asked.iter().map(|p| p.at.start.offset..p.at.end.offset));
        if !plain || !words.ends_with('s') || stands.any(touches) {
            continue;
        }
        let mut others = world.clone();
        others.letters.remove(letter);
        if knows(&mut others, &owner, words) {
            return Err(format!("{words:?} is asked about in a new letter only"));
        }
    }
    Ok(())
}

/// A full name that one person has stays that person's where the user gave one
/// of the places to somebody with a full name of another kind. Made somebody
/// new, two people have it, and nobody can say whose a new one is.
fn one_place_given(world: &World, letter: &str, asked: &[Proposal]) -> Result<(), String> {
    let owner = world.owner(letter);
    let names = world.names.get(&owner).cloned().unwrap_or_default();
    let person = |n: Number| names.get(n).is_some_and(|x| x.category == Category::Person);
    // Whose words are these, and did the user say so?
    let mut said: Vec<(Number, String, bool)> = Vec::new();
    let mut stand = Vec::new();
    for id in world.letters_of(&owner) {
        let state = &world.letters[&id].d.state;
        if state
            .places
            .iter()
            .any(|p| p.words.is_none() || p.corrected)
        {
            return Ok(());
        }
        let places = state.places.iter();
        let all = places.filter_map(|p| Some((p.number, p.words.clone()?, p.by_hand)));
        said.extend(all.clone());
        // The user's word counts while its place stands.
        stand.extend(all.filter(|(.., by_hand)| *by_hand));
        said.extend((state.once.iter()).map(|o| (o.number, o.words.clone(), o.by_hand)));
    }
    let held = names
        .iter()
        .flat_map(|(n, name)| name.known().map(move |h| (n, h)));
    said.extend(held.map(|(n, h)| (n, h.words.clone(), h.by_hand)));
    let here = &world.letters[letter].d.state;
    for p in asked.iter().filter(|p| p.category == Category::Person) {
        let plain = |w: &str| w.chars().all(|c| c.is_alphabetic() || c == ' ');
        let own = stems(&p.words);
        if !plain(&p.words) || own.len() != 2 || own.iter().any(|w| w.chars().count() < 3) {
            continue;
        }
        let touches = |w: &str| stems(w).iter().any(|w| own.contains(w));
        // Only where nothing else has a word of it, here or in the Project.
        let mut others = said.iter().filter(|(_, w, _)| bag(w) != bag(&p.words));
        let mut beside = asked.iter().filter(|q| bag(&q.words) != bag(&p.words));
        if others.any(|(_, w, _)| touches(w))
            || beside.any(|q| touches(&q.words))
            || here
                .places
                .iter()
                .any(|q| q.words.as_deref().is_some_and(touches))
            || !here.once.is_empty()
            || !here.left.is_empty()
        {
            continue;
        }
        let have = |all: &[(Number, String, bool)], by_hand: bool| -> BTreeSet<Number> {
            let its =
                (all.iter()).filter(|(_, w, hand)| bag(w) == bag(&p.words) && *hand == by_hand);
            its.map(|(n, ..)| *n).collect()
        };
        let (mine, given) = (have(&said, false), have(&stand, true));
        let alone = |n: &Number| names.group(*n).len() == 1 && person(*n);
        let (Some(one), 1, false) = (mine.first(), mine.len(), given.is_empty()) else {
            continue;
        };
        if !alone(one) || given.contains(one) || !given.iter().all(alone) {
            continue;
        }
        // "Олега Титова" may be a woman's own name.
        let its = |(n, w, _): &(Number, String, bool)| n == one && *w == p.words;
        if !said.iter().any(its) {
            continue;
        }
        // Whether each of them has a full name besides, which mdoc found.
        let full = |w: &str| plain(w) && stems(w).len() > 1;
        let called = |n: &&Number| said.iter().any(|(m, w, hand)| m == *n && !hand && full(w));
        let all = given.iter().filter(called).count();
        // A lone word is a name of theirs, too.
        let named = |n: &Number| said.iter().any(|(m, _, hand)| m == n && !hand);
        let new = matches!(p.whose, Whose::New(_));
        if all == given.len() && new {
            return Err(format!("{:?} is {one}, who keeps the name", p.words));
        }
        if !given.iter().any(named) && !new {
            return Err(format!("{:?} is one of two people", p.words));
        }
    }
    Ok(())
}

/// Whom the user said a lone word is in some letters, it is not in another one
/// by itself, where two full names of the Project have it, or one that is not
/// this person's. Nor is it ever anybody with the other title.
fn answered_there(world: &World, letter: &str, asked: &[Proposal]) -> Result<(), String> {
    let owner = world.owner(letter);
    let names = world.names.get(&owner).cloned().unwrap_or_default();
    let state = &world.letters[letter].d.state;
    let here: BTreeSet<Number> = (state.places.iter().map(|p| p.number))
        .chain(state.once.iter().map(|once| once.number))
        .map(|number| names.root(number))
        .collect();
    let (text, real) = (stems(&state.text), world.letters[letter].d.real_text());
    // What the titles before each say, in all letters.
    let mut titles: BTreeMap<Number, BTreeSet<bool>> = BTreeMap::new();
    let mut placed: Vec<(Number, String)> = Vec::new();
    for other in world.letters_of(&owner) {
        let state = &world.letters[&other].d.state;
        for place in &state.places {
            let its = place.words.as_deref().unwrap_or_default();
            // Also at the end of the line before, in a quoted mail too.
            let before = &state.text[..place.range.start];
            let before = before.replace("\n> ", " ").replace('\n', " ");
            let said = title(&before, its);
            (titles.entry(names.root(place.number)).or_default()).extend(said);
            placed.push((place.number, its.replace('\n', " ")));
        }
        placed.extend((state.once.iter()).map(|once| (once.number, once.words.clone())));
    }
    // A firm has no title, whatever stood before its words.
    let person = |n: &Number| {
        names
            .get(*n)
            .is_some_and(|one| one.category == Category::Person)
    };
    let woman = |n: Number| {
        let root = Some(names.root(n)).filter(person);
        let said = titles.get(&root?).filter(|said| said.len() == 1);
        said.and_then(|said| said.first().copied())
    };
    let two = |a: Option<bool>, b: Option<bool>| a.zip(b).is_some_and(|(a, b)| a != b);
    let none = Vec::new();
    let apart = |a: Number, b: Number| {
        let pairs = world.apart.get(&owner).unwrap_or(&none);
        let mut pairs = pairs.iter().map(|(a, b)| (names.root(*a), names.root(*b)));
        two(woman(a), woman(b)) || pairs.any(|pair| pair == (a, b) || pair == (b, a))
    };
    for p in asked {
        let Whose::Known(number) = p.whose else {
            continue;
        };
        let (root, words) = (names.root(number), stems(&p.words));
        let plain = p.words.chars().all(|c| c.is_ascii_alphabetic());
        if p.category != Category::Person || !plain || words.len() != 1 || here.contains(&root) {
            continue;
        }
        // Beside a longer name with it here, it may be that one's.
        let longer = |w: &str| stems(w).len() > 1 && stems(w).contains(&words[0]);
        let mut beside = (asked.iter().map(|p| &p.words))
            .chain(state.places.iter().filter_map(|p| p.words.as_ref()));
        if beside.any(|w| longer(w)) || text.iter().filter(|w| **w == words[0]).count() > 1 {
            continue;
        }
        let whole = |its: &str| {
            let written = its.split(' ').filter(|w| w.len() > 2).count() > 1;
            written && its.split(' ').any(|w| w == p.words)
        };
        let mut full: BTreeMap<Number, Vec<String>> = BTreeMap::new();
        let mut waits: Vec<Vec<String>> = Vec::new();
        for other in world.letters_of(&owner) {
            let state = &world.letters[&other].d.state;
            for find in (state.finds.iter()).filter(|find| find.category == Category::Person) {
                let its = &state.text[state.shown(&find.range)];
                if whole(its) {
                    waits.push(stems(its));
                }
            }
            for place in &state.places {
                let its = place.words.as_deref().unwrap_or_default();
                let person = (names.get(names.root(place.number)))
                    .is_some_and(|name| name.category == Category::Person);
                if person && !place.by_hand && whole(its) {
                    full.entry(names.root(place.number))
                        .or_default()
                        .extend(stems(its));
                }
            }
        }
        // Those who wait may be somebody known, but not where a word is new.
        let known = |w: &String| full.values().flatten().any(|k| k == w);
        let more = waits.iter().any(|w| !w.iter().all(known));
        if full.contains_key(&root) && (full.len() > 1 || more) {
            return Err(format!("{:?} was {root} in other letters", p.words));
        }
        // The user may have taken the "Mr" before it into another name.
        let before = title(&real[..state.real(p.at.start)], &p.words);
        if two(before, woman(root)) {
            return Err(format!("{:?} is {root}, with the other title", p.words));
        }
        let other = |n: &Number| apart(root, *n) && !two(before, woman(*n));
        // Of somebody with another full name the user's answer counts.
        let long = |n: Number| {
            let all = names.group(n).into_iter();
            let mut all = all.filter_map(|n| names.get(n)).flat_map(Name::known);
            let stands = |(n, w): &(Number, String)| names.root(*n) == root && w.contains(' ');
            all.any(|held| held.words.contains(' ')) || placed.iter().any(stands)
        };
        let person = names
            .get(root)
            .is_some_and(|name| name.category == Category::Person);
        let alone = person && !full.contains_key(&root) && !long(root);
        if alone && full.keys().any(other) {
            return Err(format!("{:?} may be somebody else than {root}", p.words));
        }
    }
    Ok(())
}

/// A whole name that one person of the Project has is that person's, whatever
/// address or firm says it too, where the user chose nothing else for it.
fn is_who_it_was(world: &World, letter: &str, asked: &[Proposal]) -> Result<(), String> {
    let owner = world.owner(letter);
    let names = (world.names.get(&owner).cloned()).unwrap_or_default();
    let states = (world.letters_of(&owner).into_iter()).map(|l| &world.letters[&l].d.state);
    let states: Vec<_> = states.collect();
    let d = &world.letters[letter].d;
    let (here, real) = (&d.state, d.real_text());
    let forgotten = here.places.iter().any(|place| place.words.is_none());
    for p in asked {
        let of = |w: &str| p.words == w;
        let long = stems(&p.words).iter().filter(|w| w.len() > 1).count();
        let glued = asked.iter().any(|q| q.words.contains('\u{200e}'));
        let places = || states.iter().flat_map(|state| &state.places);
        let said = || places().filter(|q| q.words.as_deref().is_some_and(of));
        let form = |w: &str| bag(w) == bag(&p.words);
        // Whoever has it in any form, or had: of two, it is either's.
        let once = || states.iter().flat_map(|state| &state.once);
        let placed = places().filter_map(|q| Some((q.words.as_deref()?, q.number)));
        let had = once().map(|o| (o.words.as_str(), o.number));
        let held = (names.iter())
            .flat_map(|(number, name)| name.known().map(move |held| (&*held.words, number)));
        let alike = placed.chain(had).chain(held).filter(|(w, _)| form(w));
        let alike: BTreeSet<Number> = alike.map(|(_, number)| names.root(number)).collect();
        // "Ann Lee Ltd", which the user said is she, may be short for "Ann Lee".
        let longer = |q: &Place, w: &str| (q.by_hand || q.corrected) && fuller(w, &p.words);
        let other = forgotten || glued || p.category != Category::Person || long < 2;
        if other || alike.len() > 1 {
            continue;
        }
        let chosen = places().any(|q| {
            (q.words.as_deref())
                .is_some_and(|w| (q.by_hand || q.corrected) && form(w) || longer(q, w))
        }) || once().any(|o| o.by_hand)
            || here.finds.iter().any(|find| find.corrected);
        let who: BTreeSet<Number> = said().map(|q| names.root(q.number)).collect();
        let (Some(one), 1, false) = (who.first(), who.len(), chosen) else {
            continue;
        };
        if matches!(p.whose, Whose::Known(number) if names.root(number) == *one) {
            continue;
        }
        let also = places().filter(|q| names.root(q.number) == *one && !q.by_hand);
        let once = here.once.iter();
        let once = once.filter(|o| names.root(o.number) == *one);
        let mut also = (also.filter_map(|q| q.words.as_deref())).chain(once.map(|o| &*o.words));
        let person = names
            .get(*one)
            .is_some_and(|n| n.category == Category::Person);
        // "Ann Lee" may be short for the "Ann Maria Lee" of this letter.
        let persons = asked.iter().filter(|q| q.category == Category::Person);
        let persons = persons.map(|q| q.words.as_str());
        let mut found = persons.filter(|w| fuller(w, &p.words) && !form(w));
        let beside = (here.places.iter().filter_map(|q| q.words.as_deref()))
            .chain(asked.iter().map(|q| q.words.as_str()))
            .chain(
                NAMES
                    .iter()
                    .flat_map(|forms| *forms)
                    .copied()
                    .filter(|w| real.contains(w)),
            );
        // Left as is, it may have been anybody.
        let left = (here.left.iter()).map(|left| &here.text[left.range.clone()]);
        let beside = beside.filter(|w| super::world::category(w) == Category::Person);
        let mut longer = beside
            .chain(left)
            .filter(|w| stems(w).len() > stems(&p.words).len() && may_be(w, &p.words));
        // "Петров" alone is no "Анна Петрова".
        // And "Hart" is not short for a "Hartу" with a Russian letter.
        let mixed = stems(&p.words) != stems_of(&p.words, false);
        let hers = |w: &str| {
            let short = !mixed || stems(w).len() == stems(&p.words).len();
            fuller(&p.words, w) && short && (w.is_ascii() || stems(w).len() > 1)
        };
        if person && longer.next().is_none() && found.next().is_none() && also.all(hers) {
            return Err(match p.whose {
                Whose::New(_) => format!("{:?} is asked about as somebody new", p.words),
                Whose::Known(_) => format!("{:?} is asked about as somebody else", p.words),
            });
        }
    }
    Ok(())
}

/// A whole name typed around the alias of a lone word goes to the one who has
/// it, also where two are joined: Separate gives it back.
fn goes_to_its_own(world: &World, before: &World, letter: &str, act: &str) -> Result<(), String> {
    if !matches!(
        act.split(' ').next(),
        Some("all" | "replace" | "replace-one")
    ) {
        return Ok(());
    }
    let owner = world.owner(letter);
    let names = (world.names.get(&owner).cloned()).unwrap_or_default();
    let (was, now) = (
        &before.letters[letter].d.state,
        &world.letters[letter].d.state,
    );
    let at =
        |state: &State, q: &Place| state.real(q.range.start.into())..state.real(q.range.end.into());
    let said = now.places.iter().map(|q| (&q.words, q.by_hand));
    let said: Vec<_> = said
        .filter_map(|(words, by_hand)| words.as_deref().filter(|_| by_hand))
        .chain((was.once.iter()).filter(|o| o.by_hand).map(|o| &*o.words))
        .collect();
    for q in &now.places {
        let Some(words) = q.words.as_deref().filter(|w| stems(w).len() > 1) else {
            continue;
        };
        let own = at(now, q);
        let mut lone = was.places.iter().filter(|p| {
            let at = at(was, p);
            own.start <= at.start && at.end <= own.end && own != at
        });
        let one = names.root(q.number);
        if !lone.any(|p| names.root(p.number) == one)
            || said.iter().filter(|w| stems(w) == stems(words)).count() > usize::from(q.by_hand)
        {
            continue;
        }
        let others = before.letters_of(&owner).into_iter();
        let others = others.flat_map(|id| &before.letters[&id].d.state.places);
        let has = others.filter(|p| !p.by_hand && names.root(p.number) == one);
        // Beside "Александр Петров", "Александру Петрову" is his or hers.
        let third = |form: &str| {
            let all = now.places.iter().filter_map(|p| p.words.as_deref());
            let mut alike = all.filter(|w| stems(w) == stems(words));
            form != words && alike.any(|w| w != form && w != words)
        };
        let its = |w: &str| stems(w) == stems(words) && !third(w);
        let has = has.filter(|p| p.words.as_deref().is_some_and(its));
        let has: BTreeSet<Number> = has.map(|p| p.number).collect();
        if has.len() == 1 && !has.contains(&q.number) {
            return Err(format!("{words:?} went to {}, not to its own", q.number));
        }
    }
    Ok(())
}

/// A whole name typed around a lone word is not that word's person, if only
/// other whole names with it are known of that one: "Rosa Lee" is no "Ann Lee".
/// `stood`: the words that ever stood under each number.
fn is_no_one_else(
    world: &World,
    letter: &str,
    asked: &[Proposal],
    stood: &BTreeMap<Number, BTreeSet<String>>,
    added: &[(Owner, Number, String)],
) -> Result<(), String> {
    let owner = world.owner(letter);
    let names = (world.names.get(&owner).cloned()).unwrap_or_default();
    let letters = world.letters_of(&owner).into_iter();
    let states: Vec<_> = letters.map(|l| &world.letters[&l].d.state).collect();
    let here = &world.letters[letter].d.state;
    for p in asked {
        let Whose::Known(number) = p.whose else {
            continue;
        };
        let one = names.root(number);
        let own = here.real(p.at.start)..here.real(p.at.end);
        let mut lone = here.places.iter().filter(|q| {
            let at = here.real(q.range.start.into())..here.real(q.range.end.into());
            (q.by_hand || names.root(q.number) == one) && own.start <= at.start && at.end <= own.end
        });
        let lone = lone.find_map(|q| q.words.as_deref().filter(|w| stems(w).len() == 1));
        let Some(lone) = lone.filter(|_| stems(&p.words).len() == 2 && !is_too_wide(&p.words))
        else {
            continue;
        };
        let placed = states.iter().flat_map(|state| &state.places);
        let placed = placed.filter(|q| names.root(q.number) == one);
        let held = names.iter().filter(|(n, _)| names.root(*n) == one);
        let held = held.flat_map(|(n, name)| {
            let own = n == number;
            (name.known()).map(move |held| (&*held.words, held.by_hand, own))
        });
        let full =
            placed.filter_map(|q| Some((q.words.as_deref()?, q.by_hand, q.number == number)));
        let mut full: Vec<_> = full.chain(held).collect();
        full.retain(|(w, ..)| stems(w).len() > 1);
        // By hand it may be a slip, unless the user said so of this person in
        // this letter.
        let once = (here.once.iter()).filter(|o| names.root(o.number) == one);
        let said = here.places.iter().filter(|q| names.root(q.number) == one);
        let said = said.filter_map(|q| Some((q.words.as_deref()?, q.by_hand)));
        let said = said.chain(once.clone().map(|o| (&*o.words, o.by_hand)));
        if { said }.any(|(w, by_hand)| by_hand && stems(w) == stems(&p.words)) {
            continue;
        }
        // The user took these words for one of this person's numbers, also where
        // that place was corrected since.
        let mut taken = stood.iter().filter(|(n, _)| names.root(**n) == one);
        if taken.any(|(_, all)| all.iter().any(|w| stems(w) == stems(&p.words))) {
            continue;
        }
        // Nor is it somebody else's name that was part of longer words of this
        // one: "James Harts" of "paid by Daniel James Harts on Monday".
        if { once }.any(|o| is_too_wide(&o.words) && o.words.contains(&*p.words)) {
            continue;
        }
        // A number that has no other full name is called so by the user, also
        // where it was joined with somebody who has one.
        let ruled = |own: bool| full.iter().any(|(_, by_hand, n)| !by_hand && (*n || !own));
        let (any, own) = (ruled(false), ruled(true));
        full.retain(|(_, by_hand, n)| !by_hand || !any || *n && !own);
        let full: Vec<&str> = full.into_iter().map(|(w, ..)| w).collect();
        let other = |w: &&str| {
            let same = may_be(w, &p.words) || may_be(&p.words, w) || glued(w, &p.words);
            fuller(w, lone) && !same
        };
        // "John Mark Hart" waits around another place of this one: "John Mark"
        // is short for him.
        let around = |q: &Proposal| {
            here.places.iter().any(|place| {
                let at = here.real(place.range.start.into())..here.real(place.range.end.into());
                let over = here.real(q.at.start)..here.real(q.at.end);
                let own = !place.by_hand && names.root(place.number) == one;
                own && over.start <= at.start && at.end <= over.end
            })
        };
        let waits = |q: &Proposal| {
            let known = matches!(q.whose, Whose::Known(n) if names.root(n) == one);
            let longer = stems(&q.words).len() > stems(&p.words).len();
            known && longer && may_be(&q.words, &p.words) && around(q)
        };
        // "Ann Maria Lee" on the user's list may be both "Ann Lee" and "Maria Lee".
        let listed = added
            .iter()
            .filter(|(of, ..)| *of == owner)
            .any(|(.., one)| {
                fuller(one, &p.words) && full.iter().all(|w| fuller(one, &on_one_line(w)))
            });
        if !full.is_empty() && full.iter().all(other) && !asked.iter().any(waits) && !listed {
            return Err(format!("{:?} is asked about as {:?}", p.words, full[0]));
        }
    }
    Ok(())
}

/// A letter's record holds together, and is the same once stored and read.
fn sound(world: &mut World, id: &str) -> Result<(), String> {
    let names = world
        .names
        .get(&world.owner(id))
        .cloned()
        .unwrap_or_default();
    let d = &world.letters[id].d;
    let (mut end, mut ids) = (0, BTreeSet::new());
    for place in &d.state.places {
        let alias = match &place.words {
            Some(_) => names.alias(place.number),
            None => None,
        };
        let shown = d.state.text.get(place.range.clone());
        if place.range.start < end || shown.is_none() || !ids.insert(place.id) {
            return Err(format!("{id}: places over each other in {:?}", d.state));
        }
        if place.words.is_some() && alias.as_deref() != shown {
            return Err(format!("{id}: {shown:?} stands where {alias:?} should"));
        }
        end = place.range.end;
    }
    let at = |find: &Find| d.state.shown(&find.range);
    let over = |at: Range<usize>| {
        (d.state.places.iter()).any(|p| p.range.start <= at.start && at.end <= p.range.end)
    };
    // The person that a search found in a firm's name stays found.
    let in_firm = |find: &Find| {
        let words = &d.real_text()[d.state.real(find.range.start)..d.state.real(find.range.end)];
        let firm = |place: &Place| {
            let said = on_one_line(place.words.as_deref().unwrap_or_default());
            // Also where it begins with the form.
            let form = |form: &&str| format!(" {said}").contains(*form);
            let name = names.get(names.root(place.number));
            name.is_some_and(|name| name.category == Category::Organization)
                && said.len() > on_one_line(words).len()
                && (LEGAL_FORMS.iter().any(form) || said.starts_with("ООО"))
        };
        let mut places = d.state.places.iter();
        let place = places.find(|p| p.range.start == find.range.start.offset);
        find.category == Category::Person && !find.guess && place.is_some_and(firm)
    };
    if let Some(find) = (d.state.finds.iter()).find(|find| over(at(find)) && !in_firm(find)) {
        return Err(format!("{id}: {find:?} was decided in {:?}", d.state));
    }
    // Forget leaves her words in no Undo.
    let mut back = d.undo.iter().chain(&d.redo).flat_map(|state| &state.places);
    if let Some(p) = back.find(|p| p.words.is_some() && names.get(p.number).is_none()) {
        return Err(format!("{id}: an Undo holds {:?} of nobody", p.words));
    }
    let mut once = (d.undo.iter().chain(&d.redo).chain([&d.state])).flat_map(|state| &state.once);
    if let Some(o) = once.find(|o| names.get(o.number).is_none()) {
        return Err(format!("{id}: it holds {:?} of nobody", o.words));
    }
    let stored = serde_json::to_string(d).map_err(|e| e.to_string())?;
    let read: Document = serde_json::from_str(&stored).map_err(|e| e.to_string())?;
    if read != *d {
        return Err(format!("{id}: not the same once stored"));
    }
    Ok(())
}

/// A move combines by the fullest name of all who are one.
fn joins_by_full_name(world: &World, before: &World, letter: &str) -> Result<(), String> {
    let (from, to) = (before.owner(letter), world.owner(letter));
    let of = |w: &World, owner: &Owner, numbers: &[Number]| -> Vec<Vec<String>> {
        let letters = w.letters_of(owner).into_iter();
        let places = letters.flat_map(|l| &w.letters[&l].d.state.places);
        let words = places
            .filter(|p| numbers.contains(&p.number) && !p.by_hand)
            .filter_map(|p| p.words.clone());
        let letters = w.letters_of(owner).into_iter();
        let once = letters.flat_map(|l| &w.letters[&l].d.state.once);
        let once = once
            .filter(|o| numbers.contains(&o.number) && !o.by_hand)
            .map(|o| o.words.clone());
        let names = w.names.get(owner);
        let held = numbers
            .iter()
            .filter_map(|n| names?.get(*n))
            .flat_map(|name| name.known());
        words
            .chain(once)
            .chain(held.filter(|h| !h.by_hand).map(|h| h.words.clone()))
            .map(|w| stems(&w))
            .collect()
    };
    let (Some(old), Some(new)) = (before.names.get(&from), world.names.get(&to)) else {
        return Ok(());
    };
    let there = before.names.get(&to).cloned().unwrap_or_default();
    for (number, name) in new.iter().filter(|(n, _)| there.get(*n).is_none()) {
        let was = old.get(number).and_then(|name| name.into);
        let Some(into) = name
            .into
            .filter(|into| Some(*into) != was && there.get(*into).is_some())
        else {
            continue;
        };
        if old.group(number).iter().any(|n| there.get(*n).is_some()) {
            continue;
        }
        let mine = of(before, &from, &old.group(number));
        let theirs = of(before, &to, &there.group(there.root(into)));
        let most = mine.iter().map(Vec::len).max().unwrap_or_default();
        let sorted = |w: &Vec<String>| w.iter().cloned().collect::<BTreeSet<_>>();
        // Each full name counts that is no part of another.
        let part = |w: &Vec<String>| {
            mine.iter()
                .any(|o| sorted(o).is_superset(&sorted(w)) && sorted(o) != sorted(w))
        };
        let full: Vec<_> = (mine.iter())
            .filter(|w| w.len() == most || w.len() > 1 && !part(w))
            .collect();
        // "Elm Row LLP" is "Elm Row", where no firm has another form there.
        let firms = |names: &Names, number: Number| {
            names.get(number).map(|name| name.category) == Some(Category::Organization)
        };
        let known: Vec<Number> = (there.iter().map(|(n, _)| n))
            .filter(|n| firms(&there, *n))
            .collect();
        let known = of(before, &to, &known);
        let by_form = |w: &&Vec<String>| {
            let mut forms: BTreeSet<String> = (known.iter().map(|k| firm(k)))
                .filter(|(bare, _)| *bare == firm(w).0)
                .filter_map(|(_, form)| form)
                .collect();
            forms.extend(firm(w).1);
            forms.len() < 2 && theirs.iter().any(|t| one_firm(w, t))
        };
        let firm = firms(old, old.root(number)) && firms(&there, there.root(into));
        let same = (full.iter()).any(|w| theirs.iter().any(|t| sorted(t) == sorted(w)));
        // Nor by a lone word that two people there have.
        let lone: BTreeSet<&String> = mine.iter().flatten().collect();
        let has = |number: Number, word: &String| {
            let all = of(before, &to, &there.group(number));
            let written = |w: &Vec<String>| w.iter().filter(|w| w.len() > 1).count() > 1;
            let person = there.get(number).map(|name| name.category) == Some(Category::Person);
            person
                && there.root(number) == number
                && all.iter().any(|w| written(w) && w.contains(word))
        };
        // The letter's own full name says whose a lone word is, also while it
        // waits to be replaced. Not if the letter has two of them.
        let state = &before.letters[letter].d.state;
        let person = |n: Number| {
            (old.get(old.root(n))).is_some_and(|name| name.category == Category::Person)
        };
        // By its real words: of the "Ann Lee" that waits "Ann" may be replaced.
        let real = before.letters[letter].d.real_text();
        let waits = (state.finds.iter())
            .filter(|find| find.category == Category::Person)
            .map(|find| state.real(find.range.start)..state.real(find.range.end))
            .map(|at| (&real[..at.start], &real[at]));
        let stands = (state.places.iter())
            .filter(|p| person(p.number))
            .filter_map(|p| Some((&state.text[..p.range.start], p.words.as_deref()?)));
        let whole: Vec<_> = (waits.chain(stands))
            .map(|(ahead, words)| (sorted(&stems(words)), title(ahead, words)))
            .filter(|(w, _)| {
                w.len() > 1 && lone.len() == 1 && lone.iter().all(|one| w.contains(*one))
            })
            .collect();
        let own: BTreeSet<_> = whole.iter().map(|(words, _)| words).collect();
        // Nor is "Mr Stone" that "Ms Belle Stone".
        let titles = |w: &World, id: &str, numbers: &[Number]| -> BTreeSet<bool> {
            let state = &w.letters[id].d.state;
            let places = state.places.iter().filter(|p| numbers.contains(&p.number));
            let words = |p: &Place| title(&state.text[..p.range.start], p.words.as_deref()?);
            places.filter_map(words).collect()
        };
        let mut hers: BTreeSet<bool> = whole.iter().filter_map(|(_, title)| *title).collect();
        for id in before.letters_of(&to) {
            hers.extend(titles(before, &id, &there.group(there.root(into))));
        }
        let its = titles(before, letter, &old.group(number));
        let against = its.iter().any(|title| hers == [!title].into());
        let own = own.len() == 1
            && person(number)
            && !against
            && theirs.iter().any(|t| own.contains(&sorted(t)));
        if let Some(word) = lone
            .first()
            .filter(|word| !own && lone.len() == 1 && word.is_ascii())
            && theirs.iter().any(|w| w.len() > 1)
            && there.iter().filter(|(n, _)| has(*n, word)).count() > 1
        {
            return Err(format!("the move joined a lone {word:?} with {theirs:?}"));
        }
        let firm = firm && full.iter().any(by_form);
        if most > 0 && !theirs.is_empty() && !same && !firm && !own {
            return Err(format!("the move joined {mine:?} with {theirs:?}"));
        }
    }
    Ok(())
}

/// A move joins nobody in the letter who was apart, and parts nobody.
fn apart_stays_apart(world: &World, before: &World, letter: &str) -> Result<(), String> {
    let roots = |w: &World| -> Vec<Number> {
        let names = w.names.get(&w.owner(letter)).cloned().unwrap_or_default();
        let places = w.letters[letter].d.state.places.iter();
        places
            .filter(|p| p.words.is_some())
            .map(|p| names.root(p.number))
            .collect()
    };
    let (was, now) = (roots(before), roots(world));
    let been = world.names.get(&world.owner(letter)).is_some_and(|there| {
        let old = before
            .names
            .get(&world.owner(letter))
            .cloned()
            .unwrap_or_default();
        there.iter().any(|(n, _)| old.get(n).is_some())
    });
    for (i, a) in was.iter().enumerate() {
        for (j, b) in was.iter().enumerate().take(i) {
            if (a == b) != (now[i] == now[j]) && !been {
                return Err(format!(
                    "the move changed who is one in {letter}: {was:?}, {now:?}"
                ));
            }
        }
    }
    Ok(())
}

/// The name in the line after the real words `at` of `text`, or in the one
/// before, when nothing else stands between: whether the two are one name is
/// open. And whether it is after them.
fn over_a_line(text: &str, at: &Range<usize>) -> Option<(bool, &'static str)> {
    let after = text[at.end..].strip_prefix('\n').unwrap_or_default();
    let before = text[..at.start].strip_suffix('\n').unwrap_or_default();
    let letter = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || "-'’".contains(c));
    let first = |name: &str| {
        let rest = after.strip_prefix(name);
        rest.is_some_and(|rest| !letter(rest.chars().next()))
    };
    let last = |name: &str| {
        let rest = before.strip_suffix(name);
        rest.is_some_and(|rest| !letter(rest.chars().next_back()))
    };
    let one = |is: &dyn Fn(&str) -> bool| PLAIN.into_iter().find(|name| is(name));
    match (one(&first), one(&last)) {
        (Some(name), None) => Some((true, name)),
        (None, Some(name)) => Some((false, name)),
        _ => None,
    }
}

/// A place at a line end: its letter, its id, its words, and [`over_a_line`].
type OverALine = (String, u32, String, (bool, &'static str));

/// "Ann" above "Lee" in one letter and "Ann" above "Hart" in another one may be
/// two people: no step but the user's own answer makes them one, when nothing
/// else says who they are.
fn joins_over_no_line_end(world: &World, before: &World, letter: &str) -> Result<(), String> {
    let owner = world.owner(letter);
    let Some(names) = world.names.get(&owner) else {
        return Ok(());
    };
    // Those of one person, by letter, when each stands so and says one word.
    let all_of = |root: Number| -> Option<Vec<OverALine>> {
        let mut all = Vec::new();
        for id in world.letters_of(&owner) {
            let d = &world.letters[&id].d;
            if (d.state.once.iter()).any(|once| names.root(once.number) == root) {
                return None;
            }
            let text = d.real_text();
            for p in (d.state.places.iter()).filter(|p| names.root(p.number) == root) {
                let words = p.words.clone().filter(|_| !p.by_hand && !p.corrected)?;
                let real = d.state.real(p.range.start.into())..d.state.real(p.range.end.into());
                let beside = over_a_line(&text, &real)?;
                all.push((id.clone(), p.id, words, beside));
            }
        }
        Some(all)
    };
    // Who a place was before the step, and of which Project.
    let was = |id: &str, place: u32| {
        let old = before.owner(id);
        let places = before.letters.get(id)?.d.state.places.iter();
        let number = places.clone().find(|p| p.id == place)?.number;
        Some((before.names.get(&old)?.root(number), old))
    };
    for (root, _) in names.iter().filter(|(n, _)| names.root(*n) == *n) {
        let group = names.group(root);
        if (group.iter().filter_map(|n| names.get(*n))).any(|name| name.known().next().is_some()) {
            continue;
        }
        let all = all_of(root).unwrap_or_default();
        for (id, place, words, beside) in all.iter().filter(|one| one.0 == letter) {
            let other = all.iter().find(|(other, at, said, near)| {
                let one = was(id, *place).is_some_and(|was_he| was(other, *at) == Some(was_he));
                other != id && said == words && near.0 == beside.0 && near.1 != beside.1 && !one
            });
            if let Some((other, .., near)) = other {
                return Err(format!(
                    "{words:?} of {letter} beside {:?} and of {other} beside {:?} are one over a \
                     line end",
                    beside.1, near.1
                ));
            }
        }
    }
    Ok(())
}

/// One Undo brings back what the last step changed in the letter.
fn undone(world: &World, before: &World, letter: &str, verb: &str) -> Result<(), String> {
    let (was, now) = (&before.letters[letter].d, &world.letters[letter].d);
    if now.undo.len() != was.undo.len() + 1 || verb == "redo" {
        return Ok(());
    }
    let mut back = world.clone();
    let after = back.letters[letter].d.state.clone();
    let play = |back: &mut World, verb: &str| back.step(&format!("{letter}: {verb}"));
    play(&mut back, "undo").map_err(|e| format!("no Undo of {verb}: {e:?}"))?;
    let undone = &back.letters[letter].d;
    if places(undone) != places(was)
        || undone.real_text() != was.real_text()
        || undone.state.left != was.state.left && undone.state.text == was.state.text
    {
        return Err(format!(
            "Undo of {verb} leaves {:?}, not {:?}",
            undone.state, was.state
        ));
    }
    play(&mut back, "redo").map_err(|e| format!("no Redo of {verb}: {e:?}"))?;
    match back.letters[letter].d.state == after {
        true => Ok(()),
        false => Err(format!("Redo of {verb} is not what it was")),
    }
}

/// The kind of a broken rule: its words without names and numbers.
fn kind(why: &str) -> String {
    why.chars()
        .filter(|c| c.is_ascii_lowercase() || *c == ' ')
        .take(24)
        .collect()
}

/// Plays `steps` in an empty Vault; the first broken rule, and its step.
pub fn play(steps: &[String]) -> Result<(), (usize, String)> {
    let (mut world, mut judge) = (World::default(), Judge::default());
    for (at, step) in steps.iter().enumerate() {
        if step.contains(": doc ") {
            world.step(step).map_err(|e| (at, format!("{e:?}")))?;
            continue;
        }
        // Shortened, it may have lost its letter.
        if !world
            .letters
            .contains_key(step.split(": ").next().unwrap_or_default())
        {
            continue;
        }
        let played = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            judge.play(&mut world, step)
        }));
        played
            .unwrap_or_else(|_| Err("it panicked".into()))
            .map_err(|why| (at, why))?;
    }
    Ok(())
}

/// What the check of lone names over a line end says once all `steps` are
/// played, of letter B, as if one step had come from the letters as written.
pub fn joined_lines(steps: &[String]) -> Result<(), String> {
    let mut world = World::default();
    let mut before = world.clone();
    for step in steps {
        world.step(step).map_err(|e| format!("{e:?}"))?;
        if step.contains(": doc ") {
            before = world.clone();
        }
    }
    joins_over_no_line_end(&world, &before, "B")
}

/// What the checks say of a letter whose last step they were not told of: the
/// user never gave that answer.
pub fn unsaid(steps: &[String]) -> Result<(), String> {
    let (last, first) = steps.split_last().expect("some steps");
    let (mut world, mut judge) = (World::default(), Judge::default());
    for step in first {
        match step.contains(": doc ") {
            true => world.step(step).map_err(|why| format!("{why:?}"))?,
            false => judge.play(&mut world, step)?,
        }
    }
    let (letter, _) = last.split_once(": ").expect("a letter");
    world.step(last).map_err(|why| format!("{why:?}"))?;
    judge.leaves(&mut world, letter)
}

/// What the checks say of the last step, a scan, if mdoc asks about nothing that
/// it found.
pub fn unasked(steps: &[String]) -> Result<(), String> {
    let (last, first) = steps.split_last().expect("some steps");
    let mut world = World::default();
    for step in first {
        world.step(step).map_err(|why| format!("{why:?}"))?;
    }
    let before = world.clone();
    let (letter, act) = last.split_once(": ").expect("a letter");
    world.step(last).map_err(|why| format!("{why:?}"))?;
    let held = world.letters.get_mut(letter).expect("a letter");
    held.d.state.finds.clear();
    finds_whole_names(&mut world, &before, letter, act)?;
    asks_what_reaches_out(&mut world, &before, letter, act)?;
    still_asked(&mut world, &before, letter, act)?;
    leaves_just_that(&mut world, &before, letter, act)?;
    replaces_just_that(&mut world, &before, letter, act)
}

/// What a scan found in the last letter and the last step's Undo would lose, if
/// it forgot all that waits.
pub fn lost(steps: &[String]) -> Option<String> {
    let (mut world, _, letter) = played(steps);
    let held = world.letters.get_mut(&letter).expect("a letter");
    held.d.state.finds.clear();
    world.bare(&letter)
}

/// What the checks say of the last step, a mark, if what was left before it is
/// still left and not asked about.
pub fn unmarked(steps: &[String]) -> Result<(), String> {
    let (last, first) = steps.split_last().expect("some steps");
    let mut world = World::default();
    for step in first {
        world.step(step).map_err(|why| format!("{why:?}"))?;
    }
    let before = world.clone();
    let (letter, act) = last.split_once(": ").expect("a letter");
    world.step(last).map_err(|why| format!("{why:?}"))?;
    let left = before.letters[letter].d.state.left.clone();
    let state = &mut world.letters.get_mut(letter).expect("a letter").d.state;
    let meets = |a: &Range<usize>, b: &Range<At>| a.start < b.end.offset && b.start.offset < a.end;
    (state.finds).retain(|find| !left.iter().any(|left| meets(&left.range, &find.range)));
    state.left = left;
    decides(&world, &before, letter, act)
}

/// What the checks say of the last step if nothing is asked about after it.
pub fn bared(steps: &[String]) -> Result<(), String> {
    let (last, first) = steps.split_last().expect("some steps");
    let mut world = World::default();
    for step in first {
        world.step(step).map_err(|why| format!("{why:?}"))?;
    }
    let before = world.clone();
    let (letter, act) = last.split_once(": ").expect("a letter");
    world.step(last).map_err(|why| format!("{why:?}"))?;
    let held = world.letters.get_mut(letter).expect("a letter");
    held.d.state.finds.clear();
    nothing_bared(&mut world, &before, letter, act)
}

/// What the checks say of the last letter if mdoc asks as if it knew no other.
pub fn alone(steps: &[String]) -> Result<(), String> {
    let mut world = World::default();
    for step in steps {
        world.step(step).map_err(|why| format!("{why:?}"))?;
    }
    let (letter, _) = (steps.last())
        .and_then(|step| step.split_once(": "))
        .expect("a letter");
    let mut one = world.clone();
    one.letters.retain(|id, _| id == letter);
    one.names.clear();
    let asked = one.proposals(letter);
    new_and_known(&world, letter, &asked)
}

/// What the checks say of the last letter if mdoc asks only about what comes
/// after the hyphen at the line end of its last find.
pub fn halved(steps: &[String]) -> Result<(), String> {
    let mut world = World::default();
    for step in steps {
        world.step(step).map_err(|why| format!("{why:?}"))?;
    }
    let (letter, _) = (steps.last())
        .and_then(|step| step.split_once(": "))
        .expect("a letter");
    let state = &mut world.letters.get_mut(letter).expect("a letter").d.state;
    let find = state.finds.last_mut().expect("a find");
    let end = state.text[find.range.start.offset..].find("-\n");
    find.range.start.offset += end.expect("a hyphen at a line end") + 2;
    goes_over_lines(&mut world, letter)
}

/// A Vault after `steps`, with what the checks know of them.
fn played(steps: &[String]) -> (World, Judge, String) {
    let (mut world, mut judge) = (World::default(), Judge::default());
    for step in steps {
        match step.contains(": doc ") {
            true => world.step(step).expect("a letter"),
            false => judge.play(&mut world, step).expect("a sound step"),
        }
    }
    let last = steps.last().and_then(|step| step.split_once(": "));
    (world, judge, last.expect("a letter").0.to_owned())
}

/// What the checks say of the last letter if mdoc asks about its `words` as
/// `number`.
pub fn taken(steps: &[String], words: &str, number: Number) -> Result<(), String> {
    let (mut world, judge, letter) = played(steps);
    let mut asked = world.proposals(&letter);
    let one = asked.iter_mut().find(|p| p.words == words);
    one.expect("it is asked about").whose = Whose::Known(number);
    fits_one(&world, &letter, &asked, &judge.stood, false)?;
    answered_there(&world, &letter, &asked)
}

/// What the checks say of the last letter if the user's list had no name in it.
pub fn unlisted(steps: &[String]) -> Result<(), String> {
    let (mut world, judge, letter) = played(steps);
    let asked = world.proposals(&letter);
    is_no_one_else(&world, &letter, &asked, &judge.stood, &[])
}

/// What the checks say of an answer to the last letter if the user never said
/// that two are the same.
pub fn unsame(steps: &[String]) -> Result<(), String> {
    let (mut world, mut judge, _) = played(steps);
    judge.same.clear();
    judge.answers(&mut world)
}

/// Whether the checks take `full`, put under a person by hand, for more of the
/// found `words`.
pub fn says_more(full: &str, words: &str) -> bool {
    says_more_of(full, words, true, true)
}

/// Whether the checks let the last letter keep its `words`, which are `number`'s.
pub fn may_stay(steps: &[String], words: &str, number: Number) -> bool {
    let (world, judge, letter) = played(steps);
    let (owner, d) = (world.owner(&letter), &world.letters[&letter].d);
    let letters = world.letters_of(&owner);
    let names = world.names.get(&owner).cloned().unwrap_or_default();
    let (_, full) = judge.said_names(&world, &owner, &names, &letters);
    let at = d.state.text.find(words).expect("it has them");
    (judge.known).none_there(d, &owner, &(at..at + words.len()), &full, number)
}

/// What the checks say of a Vault if the user never did these steps, and it was
/// mdoc.
pub fn joined(steps: &[String]) -> Result<(), String> {
    let mut world = World::default();
    for step in steps {
        world.step(step).map_err(|why| format!("{why:?}"))?;
    }
    for held in world.letters.values_mut() {
        for place in &mut held.d.state.places {
            (place.by_hand, place.corrected) = (false, false);
        }
    }
    Judge::default().one_firm_each(&world)
}

/// What the checks say of letter A if `words`, in its first place, were still
/// stored as found.
pub fn still_found(steps: &[String], words: &str, category: Category) -> Result<(), String> {
    let mut world = World::default();
    for step in steps {
        world.step(step).map_err(|why| format!("{why:?}"))?;
    }
    let state = &mut world.letters.get_mut("A").expect("it").d.state;
    let offset = state.places[0].range.start;
    let said = state.places[0].words.as_deref().expect("its words");
    let inside = said.find(words).expect("it has them");
    let at = |inside| At { offset, inside };
    state.finds = vec![Find::new(at(inside)..at(inside + words.len()), category)];
    sound(&mut world, "A")
}

/// What the checks say of the last step, a Fix, if mdoc made the corrected
/// words `number`'s.
pub fn fixed_as(steps: &[String], number: Number) -> Result<(), String> {
    let (last, first) = steps.split_last().expect("some steps");
    let mut world = World::default();
    for step in first {
        world.step(step).map_err(|why| format!("{why:?}"))?;
    }
    let before = world.clone();
    world.step(last).map_err(|why| format!("{why:?}"))?;
    let (letter, act) = last.split_once(": ").expect("a letter");
    let places = &mut world.letters.get_mut(letter).expect("it").d.state.places;
    let old = &before.letters[letter].d.state.places;
    for place in places.iter_mut().filter(|p| p.corrected) {
        if !old.iter().any(|q| q.words == place.words) {
            place.number = number;
        }
    }
    decides(&world, &before, letter, act)
}

/// The same where the checks know what was found and marked.
pub fn joined_beside(steps: &[String]) -> Result<(), String> {
    let (mut world, mut judge) = (World::default(), Judge::default());
    for step in steps {
        let before = world.clone();
        world.step(step).map_err(|why| format!("{why:?}"))?;
        let (letter, act) = step.split_once(": ").unwrap_or_default();
        judge.picks(&before, letter, act);
        if act.starts_with("same ") {
            let told = judge.told.entry(letter.to_owned()).or_default();
            told.push(act.to_owned());
        }
    }
    for held in world.letters.values_mut() {
        for place in &mut held.d.state.places {
            (place.by_hand, place.corrected) = (false, false);
        }
    }
    judge.one_firm_each(&world)
}

/// The numbers that may be called `said` in A though that begins with the form
/// of another firm.
pub fn with_form_of(steps: &[String], said: &str) -> Vec<Number> {
    let (mut world, mut judge) = (World::default(), Judge::default());
    for step in steps {
        let before = world.clone();
        world.step(step).expect("a sound step");
        let (letter, act) = step.split_once(": ").unwrap_or_default();
        judge.picks(&before, letter, act);
    }
    let all = world.letters["A"].d.state.places.iter().map(|p| p.number);
    let all: BTreeSet<Number> = all.collect();
    let has = |number: &Number| judge.has_form_of(&world, "A", *number, said);
    all.into_iter().filter(has).collect()
}

/// One random sequence; a broken one comes back shortened, with the rule.
pub fn search(seed: u64) -> Result<usize, String> {
    let mut dice = Dice(seed);
    let mut world = World::default();
    let mut steps: Vec<String> = Vec::new();
    for name in ["A", "B", "C"].iter().take(1 + dice.below(3)) {
        steps.push(format!(
            "{name}@{}: doc {}",
            dice.below(3),
            letter(&mut dice)
        ));
    }
    for step in &steps {
        world.step(step).map_err(|e| format!("{e:?}"))?;
    }
    let mut judge = Judge::default();
    let mut then: Vec<String> = Vec::new();
    for _ in 0..6 + dice.below(18) {
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if then.is_empty() && dice.below(12) == 0 {
                then = chain(&mut world, &mut dice);
                then.reverse();
            }
            then.pop().unwrap_or_else(|| step(&mut world, &mut dice))
        }));
        let Ok(next) = made else {
            return Err(format!(
                "it panicked before the next step\n    {}",
                steps.join(" / ")
            ));
        };
        steps.push(next.clone());
        let played = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            judge.play(&mut world, &next)
        }));
        let Err(why) = played.unwrap_or_else(|_| Err("it panicked".into())) else {
            continue;
        };
        // Without each step that it breaks without.
        let (mut short, mut said) = (steps.clone(), why.clone());
        let mut at = 0;
        while at < short.len() {
            let mut less = short.clone();
            less.remove(at);
            match play(&less) {
                Err((_, other)) if kind(&other) == kind(&why) => (short, said) = (less, other),
                _ => at += 1,
            }
        }
        return Err(format!("{said}\n    {}", short.join(" / ")));
    }
    Ok(steps.len())
}
