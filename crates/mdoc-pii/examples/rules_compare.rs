//! Random texts with known names, given both to today's check of a text that
//! leaves (`restore::unmarked`) and to the rules of #2170:
//! `cargo run --release -p mdoc-pii --example rules_compare -- <seed> <count>`.
//! Each text that today's check refuses and the rules let out is printed, as
//! short as it still differs. It goes with today's check (#2172).
use mdoc_pii::Category;
use mdoc_pii::names::NameView;
use mdoc_pii::restore::{Marks, RestoreMap, WrittenOut, unmarked, written_out};
use mdoc_pii::rules::{Document, Find, Left, Names, Numbers, Project, Proposal, Way};
use std::sync::Arc;

struct Random(u64);
impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }
    fn of<'t, T>(&mut self, all: &'t [T]) -> &'t T {
        &all[self.below(all.len())]
    }
    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
}

const NAMES: &[(Category, &str)] = &[
    (Category::Person, "Ann Lee"),
    (Category::Person, "Lee"),
    (Category::Person, "Finch"),
    (Category::Person, "Mr Bob Hart"),
    (Category::Person, "Anna-Maria Weiß"),
    (Category::Person, "Maya D'Angelo"),
    (Category::Person, "Sinéad O’Brien"),
    (Category::Person, "Jan van der Berg"),
    (Category::Person, "J. R. Moss"),
    (Category::Person, "MOSS, John"),
    (Category::Person, "Иван Петров"),
    (Category::Person, "Анна Петрова"),
    (Category::Person, "Римский-Корсаков"),
    (Category::Person, "Li Bo"),
    (Category::Person, "山田太郎"),
    (Category::Person, "Đặng Thị Hoa"),
    (Category::Person, "**Eva** Novák"),
    (Category::Organization, "Rolls-Royce"),
    (Category::Organization, "Northwind Trading Ltd"),
    (Category::Organization, "AT&T"),
    (Category::Organization, "ООО «Северный двор»"),
    (Category::Organization, "Elm Row"),
    (Category::Organization, "Finch & Co."),
    (Category::Organization, "3M"),
    (Category::Email, "ann.lee@x.invalid"),
    (Category::Email, "bob_hart@x.invalid"),
    (Category::Url, "https://x.invalid/ann_lee"),
    (Category::Url, "x.invalid/a*b"),
    (Category::Phone, "+44 20 7946 0123"),
    (Category::Address, "12 Harbour Street, Leeds"),
    (Category::Address, "ул. Мира, д. 5"),
    (Category::Identity, "AB-12"),
    (Category::Identity, "AB 123456 C"),
    (Category::Tax, "7707083893"),
    (Category::Bank, "GB29 NWBK 6016 1331 9268 19"),
    (Category::CaseNumber, "A40-1234/2026"),
    (Category::Date, "12 May 2026"),
    (Category::Other, "Project_X"),
];

/// It makes another letter of the one before it.
const ACCENT: char = '\u{301}';

/// What stands between two pieces of a text.
const BETWEEN: &[&str] = &[
    " ",
    " ",
    " ",
    "",
    "",
    "  ",
    "\n",
    "\n\n",
    "\t",
    "\u{a0}",
    "&nbsp;",
    "&#32;",
    "-",
    "\u{2011}",
    " - ",
    "–",
    "—",
    "'",
    "’",
    ".",
    ", ",
    "; ",
    ": ",
    "/",
    "_",
    "\\_",
    "*",
    "**",
    "_ ",
    " _",
    "~~",
    "`",
    "[",
    "]",
    "(",
    ")",
    "[1]",
    "[^1]",
    "[^1]: ",
    "](https://x.invalid/a)",
    "![",
    "](scan.png)",
    "<!-- ",
    " -->",
    "<!---->",
    "<b>",
    "</b>",
    "<br>",
    "&amp;",
    "&",
    "&#39;",
    "\u{200b}",
    "\u{200d}",
    "\u{ad}",
    "\u{feff}",
    "\u{200e}",
    "\u{2060}",
    "&shy;",
    "&zwnj;",
    "|",
    "| ",
    "# ",
    "> ",
    "- ",
    "1. ",
    "\\",
    "\\\n",
    "  \n",
    "Â",
    "Â ",
    "'s ",
    "’s ",
    "@",
    "=",
    "\"",
    "«",
    "»",
    "1",
    "42 ",
    "\u{301}",
];

/// What else a text says.
const WORDS: &[&str] = &[
    "and",
    "paid",
    "so",
    "Then",
    "The",
    "Mr",
    "Dr.",
    "Co",
    "PERSON",
    "BANK",
    "PERSON_1",
    "и",
    "Когда",
    "A",
    "s",
    "d",
    "12",
    "AB",
    "2026",
    "x",
    "von",
    "Al-masri",
    "Jean-luc",
    "owned",
    "https://x.invalid/",
    "../",
    ".png",
    "scan-",
    "さん",
    "ß",
];

/// `name` as somebody may write it: a part of it, in another case, with
/// marks or formatting inside.
fn written(r: &mut Random, name: &str) -> String {
    let mut text = name.to_owned();
    if r.one_in(3) {
        let words: Vec<&str> = name.split(' ').collect();
        let from = r.below(words.len());
        let to = from + 1 + r.below(words.len() - from);
        text = words[from..to].join(" ");
    }
    match r.below(12) {
        0 | 1 => text = text.to_uppercase(),
        2 => text = text.to_lowercase(),
        3 => text = text.replace(' ', "-").to_lowercase(),
        4 => text = text.replace(' ', "%20"),
        5 => text = text.replace(' ', "_"),
        _ => {}
    }
    for _ in 0..[0, 0, 0, 1, 1, 2][r.below(6)] {
        let ends: Vec<usize> = (text.char_indices().map(|(at, _)| at))
            .chain([text.len()])
            .collect();
        let blanks: Vec<usize> = (text.match_indices(' ')).map(|(at, _)| at).collect();
        let at = match blanks.is_empty() || r.one_in(2) {
            true => *r.of(&ends),
            false => *r.of(&blanks),
        };
        let mark = *r.of(BETWEEN);
        match text[at..].starts_with(' ') && r.one_in(2) {
            true => text.replace_range(at..=at, mark),
            false => text.insert_str(at, mark),
        }
    }
    match r.below(10) {
        0 => format!("**{text}**"),
        1 => format!("*{text}*"),
        2 => format!("_{text}_"),
        3 => format!("[{text}](https://x.invalid/a)"),
        4 => format!("<b>{text}</b>"),
        5 => format!("`{text}`"),
        _ => text,
    }
}

/// How the names are known, and what the user did in the text before.
#[derive(Clone, Debug)]
struct Before {
    /// They stand in another document; if not, they come from Add name.
    document: bool,
    /// Which of the proposals are replaced, or Not a name.
    accept: u64,
    not_names: u64,
}

/// What today's check finds in `pieces` where the rules find nothing, as the
/// text and what of it is marked.
fn differs(names: &[(Category, &str)], pieces: &[String], way: &Before) -> Option<String> {
    let text = pieces.concat();
    let (mut table, mut numbers) = (Names::default(), Numbers::default());
    let mut other = Document::new("a", "");
    let mut project = Project {
        names: &mut table,
        numbers: &mut numbers,
        id: Some("p"),
        documents: &[],
        copies: &[],
    };
    if way.document {
        let mut finds = Vec::new();
        let mut said = String::new();
        for (category, name) in names {
            let start = said.len();
            said += name;
            finds.push(Find {
                range: start.into()..said.len().into(),
                category: *category,
            });
            said += " sat.\n\n";
        }
        other = Document::new("a", said);
        project.scanned(&mut other, &finds);
        let asked = project.proposals(&other);
        project.accept(&mut other, &asked).ok()?;
    } else {
        for (category, name) in names {
            project.add_name(*category, name).ok()?;
        }
    }
    let documents = [project.summary(&other)];
    project.documents = &documents;
    let mut d = Document::new("b", text);
    project.scanned(&mut d, &[]);
    let pick = |project: &Project<'_>, d: &Document, which: u64| -> Vec<Proposal> {
        let asked = project.proposals(d).into_iter().enumerate();
        let picked =
            asked.filter(|(at, asked)| which >> (at % 64) & 1 == 1 && asked.blocked.is_none());
        picked.map(|(_, asked)| asked).collect()
    };
    let accepted = pick(&project, &d, way.accept);
    if !accepted.is_empty() {
        project.accept(&mut d, &accepted).ok()?;
    }
    let ranges: Vec<_> = (pick(&project, &d, way.not_names).into_iter())
        .map(|p| p.range)
        .collect();
    if !ranges.is_empty() {
        project.leave(&mut d, &ranges, Left::NotAName).ok()?;
    }
    if project.let_out(&mut d, Way::CopyForAi, None).is_err() {
        return None;
    }
    let views = names
        .iter()
        .enumerate()
        .map(|(at, (category, name))| NameView {
            id: at.to_string(),
            alias: format!("{}_{}", category.token(), 9000 + at),
            custom: false,
            earlier: Vec::new(),
            category: *category,
            wordings: vec![(at.to_string(), Arc::from(*name))],
            held: Vec::new(),
            corrected: Vec::new(),
            forgotten: false,
            merged_into: None,
        });
    let marks = Marks {
        replaced: (d.state.places.iter())
            .map(|place| {
                (
                    place.range.clone(),
                    place.words.as_deref().unwrap_or_default(),
                )
            })
            .collect(),
        excused: d.state.left.iter().map(|left| left.range.clone()).collect(),
    };
    // Beside a replaced place today's check reads "Hoa" in "Hoá", as nowhere else.
    if !marks.replaced.is_empty() && d.state.text.contains(ACCENT) {
        return None;
    }
    let map = RestoreMap::from_names(views.collect());
    found(names, &d.state.text, &map, &marks).then(|| {
        let excused: Vec<&str> = marks
            .excused
            .iter()
            .map(|at| &d.state.text[at.clone()])
            .collect();
        format!(
            "{:?}, replaced {:?}, Not a name {excused:?}",
            d.state.text, marks.replaced
        )
    })
}

/// Whether today's check finds a name in `text`. Not a name on each word of
/// "+44 20" or "Mr Bob" says all of it, where today's check also wants the
/// "+" and the "Mr" in the mark.
fn found(names: &[(Category, &str)], text: &str, map: &RestoreMap, marks: &Marks<'_>) -> bool {
    if marks.excused.is_empty() {
        return unmarked(text, map, marks) > 0;
    }
    let words = |text: &str| -> Vec<String> {
        (text.split(|c: char| !c.is_alphanumeric()))
            .filter(|word| !word.is_empty())
            .map(str::to_uppercase)
            .collect()
    };
    match written_out(text, map, marks) {
        Some(WrittenOut::PartlyHidden { .. }) => return true,
        Some(WrittenOut::Word { word }) => {
            let said = marks.excused.iter().flat_map(|at| words(&text[at.clone()]));
            let said: Vec<String> = said.collect();
            return !words(&word).iter().all(|word| said.contains(word));
        }
        _ => {}
    }
    let known: Vec<String> = (names.iter())
        .flat_map(|(_, name)| words(name))
        .filter(|word| word != "MR")
        .collect();
    let replaced: Vec<_> = marks.replaced.iter().map(|(at, _)| at.clone()).collect();
    let decided = |at: usize| (marks.excused.iter().chain(&replaced)).any(|by| by.contains(&at));
    let places = map.unmarked_places(text, &marks.excused, &replaced);
    places.into_iter().any(|(place, _)| {
        let rest = text[place.clone()].char_indices();
        let rest: String = rest
            .map(|(at, c)| if decided(place.start + at) { ' ' } else { c })
            .collect();
        words(&rest).iter().any(|word| known.contains(word))
    })
}

fn main() {
    let mut args = std::env::args()
        .skip(1)
        .filter_map(|n| n.parse::<u64>().ok());
    let (Some(seed), Some(count)) = (args.next(), args.next()) else {
        panic!("a seed, then a count");
    };
    let mut broken = 0;
    for seed in seed..seed + count {
        let r = &mut Random(seed);
        let mut names: Vec<_> = (0..1 + r.below(4)).map(|_| *r.of(NAMES)).collect();
        names.dedup();
        let mut pieces: Vec<String> = Vec::new();
        for _ in 0..1 + r.below(5) {
            pieces.push(match r.below(3) {
                0 => (*r.of(WORDS)).to_owned(),
                _ => {
                    let name = r.of(&names).1;
                    written(r, name)
                }
            });
            pieces.push((*r.of(BETWEEN)).to_owned());
        }
        let some = |r: &mut Random| match r.one_in(3) {
            true => r.below(usize::MAX) as u64,
            false => 0,
        };
        let way = Before {
            document: r.one_in(2),
            accept: some(r),
            not_names: some(r),
        };
        if differs(&names, &pieces, &way).is_none() {
            continue;
        }
        broken += 1;
        // Without each piece, name and letter that it still differs without.
        let mut pieces: Vec<String> = pieces.concat().chars().map(String::from).collect();
        let mut size = pieces.len();
        while size > 0 {
            let mut at = 0;
            while at < pieces.len() {
                let mut less = pieces.clone();
                less.drain(at..(at + size).min(pieces.len()));
                match differs(&names, &less, &way).is_some() {
                    true => pieces = less,
                    false => at += size,
                }
            }
            size /= 2;
        }
        let mut at = 0;
        while at < names.len() {
            let mut less = names.clone();
            less.remove(at);
            match differs(&less, &pieces, &way).is_some() {
                true => names = less,
                false => at += 1,
            }
        }
        let said = differs(&names, &pieces, &way).unwrap_or_default();
        let known: Vec<&str> = names.iter().map(|(_, name)| *name).collect();
        let from = if way.document {
            "a document"
        } else {
            "Add name"
        };
        println!("seed {seed}: {said}, known from {from} {known:?}");
    }
    println!("{count} texts, {broken} that only today's check refuses");
    std::process::exit(i32::from(broken > 0));
}
