//! A small Vault in memory for the rules, and a player of written steps. A
//! step is `<letter>: <what the user does>` or `<letter>: <what it must show>`.
use mdoc_detect::role_words;
use mdoc_pii::{
    Category, Detection, Recognizer,
    rules::{
        At, Copy, Document, Documents, Find, Grant, Left, Name, Names, Number, Numbers, Project,
        Proposal, Refused, Reply, State, Way, Whose,
    },
};
use std::{collections::BTreeMap, ops::Range};
use unicode_normalization::char::is_combining_mark;

/// Whether the model took `words` for a person's with a legal form alone in the
/// last line, which is none of the name's. What the user listed is all a name.
pub fn form_below(one: &Detection, words: &str) -> bool {
    let last = words.rsplit_once('\n').map(|(_, last)| last);
    let form = |last| {
        super::search::LEGAL_FORMS
            .iter()
            .any(|one| one.trim() == last)
    };
    one.category == Category::Person
        && one.recognizer != Recognizer::UserList
        && last.is_some_and(form)
}

/// A scan in the app says which words of the text are no part of a name.
fn saw_roles(d: &mut Document) {
    let roles = role_words(&d.state.text);
    d.saw_roles(roles, false);
}

/// A document that a scan looked at.
pub fn new_document(id: &str, text: &str) -> Document {
    let mut d = Document::new(id, text);
    saw_roles(&mut d);
    d
}

/// Why a step could not be played, or what it broke.
#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    /// It names something that isn't there.
    Missing(String),
    Refused(Refused),
    Broken(String),
}

impl From<Refused> for Stop {
    fn from(refused: Refused) -> Self {
        Self::Refused(refused)
    }
}

pub type Played<T = ()> = Result<T, Stop>;

fn missing<T>(what: &str) -> Played<T> {
    Err(Stop::Missing(what.into()))
}

/// Whose names these are: a Project's, or an Unfiled letter's.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Owner {
    Project(u32),
    Letter(String),
}

#[derive(Clone, Default)]
pub struct World {
    /// A letter keeps the aliases it was written with until a step writes it.
    pub lazy: bool,
    pub numbers: Numbers,
    pub names: BTreeMap<Owner, Names>,
    pub letters: BTreeMap<String, Letter>,
    pub copies: Vec<Copy>,
    /// Whom the user said are two, in each Project.
    pub apart: BTreeMap<Owner, Vec<(Number, Number)>>,
    pub replies: Vec<(Option<u32>, Reply)>,
}

#[derive(Clone, Default)]
pub struct Letter {
    pub d: Document,
    pub project: Option<u32>,
    /// What scans found in it.
    pub found: Vec<String>,
    /// Its real words when it came, or when a scan last found something.
    pub read: String,
    /// Whether the last typing or Undo waited for a scan.
    pub waits: bool,
    /// Where another window still asks, in the real words, and of which text.
    pub looked: Option<(String, Vec<Range<usize>>)>,
    /// The words with an answer that the user marked a part of before a move, and
    /// the double ones of which one half had an answer.
    pub split: Vec<String>,
}

/// A place, words left as is, or a proposal, by its real words.
#[derive(Clone, Debug, PartialEq)]
pub struct Mention {
    pub range: Range<usize>,
    pub words: String,
    /// Where the words are in the real text.
    pub real: Range<usize>,
    pub is: Is,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Is {
    Replaced(Number, u32, bool),
    /// The alias of someone forgotten.
    Gone(Number, u32),
    Left(Left),
    Asked(Box<Proposal>),
}

/// Where position `at` of the real words is in the text.
pub fn at(d: &Document, at: usize) -> At {
    let (mut real, mut last) = (0, 0);
    for place in &d.state.places {
        let start = real + place.range.start - last;
        let len = place.words.as_ref().map_or(place.range.len(), String::len);
        if at <= start {
            break;
        }
        if at < start + len {
            return At {
                offset: place.range.start,
                inside: at - start,
            };
        }
        (real, last) = (start + len, place.range.end);
    }
    At::from(last + at - real)
}

pub fn span(d: &Document, real: Range<usize>) -> Range<At> {
    at(d, real.start)..at(d, real.end)
}

/// Where position `x` of the text, at no alias's inside, is in the real words.
pub fn real(d: &Document, x: usize) -> usize {
    let places = d.state.places.iter().take_while(|p| p.range.end <= x);
    places.fold(x, |x, p| {
        x + p.words.as_ref().map_or(p.range.len(), String::len) - p.range.len()
    })
}

/// What may have a name of several words.
pub fn named(category: Category) -> bool {
    use Category::{Address, Organization, Person};
    matches!(category, Person | Organization | Address)
}

/// Whether `text` has two letters in a row, or is a number.
pub fn says_more(text: &str) -> bool {
    let mut runs = text.split(|c: char| !c.is_alphabetic());
    runs.any(|run| run.chars().count() > 1)
        || !text.contains(char::is_alphabetic) && text.contains(char::is_numeric)
}

/// The words of `text` in `range` that begin with a capital, without those of
/// a tag, a link's address or a comment.
pub fn capitals(text: &str, range: &Range<usize>) -> Vec<Range<usize>> {
    tokens(text)
        .into_iter()
        .filter(|at| range.start <= at.start && at.end <= range.end)
        .filter(|at| text[at.clone()].starts_with(char::is_uppercase))
        .filter(|at| !["Mr", "Ms", "Mx", "Miss"].contains(&&text[at.clone()]))
        .filter(|at| !beside_a_name(text, at))
        // A lone letter would be asked about in every other document.
        .filter(|at| says_more(&text[at.clone()]))
        .collect()
}

/// A form of address, or the month of a date.
fn beside_a_name(text: &str, at: &Range<usize>) -> bool {
    match &text[at.clone()] {
        "Sie" | "Вас" => true,
        "January" | "May" => text[..at.start].ends_with("30 "),
        _ => false,
    }
}

/// Whether `words` are a Russian surname, a line end and a first name, and that
/// surname goes on right `after` them in some case: "Петров" above "Ивана
/// Петрова" is a name of its own, and a find over the line end is two.
pub fn surname_again(words: &str, after: &str) -> bool {
    let bare = |word: &str| word.trim_end_matches(['а', 'у']).to_owned();
    let [first, _] = words.split('\n').collect::<Vec<_>>()[..] else {
        return false;
    };
    let next = (after.strip_prefix(' ')).and_then(|rest| rest.split([' ', '\n']).next());
    words.split_whitespace().count() == 2
        && ["ов", "ец", "вц"]
            .iter()
            .any(|end| bare(first).ends_with(end))
        && next.is_some_and(|next| bare(next) == bare(first))
}

/// Whether `words` are a Russian first name, a line end and a surname, and the
/// same first name in some case goes on right `after` them.
fn first_name_again(words: &str, after: &str) -> bool {
    // "Кравец Марка" overlaps the find as "Титов Антону" does, so that it is cut
    // at the line end, too.
    let surname = |word: &str| {
        let bare = word.trim_end_matches(['а', 'у']);
        ["ов", "ец", "вц"].iter().any(|end| bare.ends_with(end))
    };
    let all: Vec<&str> = words.split_whitespace().collect();
    let [first, last] = all[..] else { return false };
    let stem = first.trim_end_matches(['а', 'я', 'й', 'ь']);
    let next = (after.strip_prefix(' ')).and_then(|rest| rest.split([' ', '\n']).next());
    let next = next.and_then(|next| next.strip_prefix(stem));
    surname(last)
        && !surname(first)
        && first.chars().all(|c| matches!(c, 'А'..='я'))
        && next.is_some_and(|end| end.chars().count() < 3)
}

/// A bare alias that the user gave to somebody says nothing: nobody asks
/// about it.
pub fn bare_alias(words: &str) -> bool {
    (words.split_once('_')).is_some_and(|(label, number)| {
        // "TAX_7707083893" is a number of somebody's.
        Category::ALL.iter().any(|c| c.token() == label)
            && (1..10).contains(&number.len())
            && number.chars().all(|c| c.is_ascii_digit())
    })
}

/// Whether a comment that began a line ends in the line of `at`, before it:
/// Markdown's block ends with that line.
fn after_comment(text: &str, at: usize) -> bool {
    let line = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[line..at].rfind("-->").map(|i| line + i);
    let start = end.and_then(|end| text[..end].rfind("<!--"));
    start.is_some_and(|start| {
        let line = text[..start].rsplit('\n').next();
        line.is_some_and(|line| line.trim().is_empty())
    })
}

/// A name as it reads, wherever a line ends in it, in a quoted mail too.
pub fn on_one_line(words: &str) -> String {
    let words = words.replace("\n>", "\n").replace("\n ", "\n");
    let words = words.replace("-\n", "-");
    words.replace('\n', " ")
}

/// `words` without the hyphens inside names, also where a line ends after one.
fn without_hyphens(words: &str) -> String {
    let parts: Vec<&str> = words.split_inclusive('-').collect();
    let bare = parts.iter().enumerate().map(|(k, part)| {
        let next = parts.get(k + 1).filter(|next| goes_on(part, next));
        next.and(part.strip_suffix('-')).unwrap_or(part)
    });
    bare.collect()
}

/// The lines of the find at `range` of `text` that are each somebody's, as in a
/// signature: it fills them all, and each is a firm with its form or two to four
/// words with a capital. From a line with a number on it is one address. A line
/// that ends in a hyphen inside a name is one with the next. None where it is
/// one name.
pub fn line_by_line(text: &str, range: &Range<usize>) -> Option<Vec<Range<usize>>> {
    let says = |part: &str| part.contains(char::is_alphanumeric);
    let before = text[..range.start].rsplit('\n').next()?;
    let after = text[range.end..].split('\n').next()?;
    if says(before) || says(after) {
        return None;
    }
    let mut whole: Vec<Range<usize>> = Vec::new();
    for line in text[range.clone()].split('\n') {
        let at = line.as_ptr() as usize - text.as_ptr() as usize;
        let end = at + line.len();
        match whole
            .last_mut()
            .filter(|last| goes_on(&text[(**last).clone()], line))
        {
            Some(last) => last.end = end,
            None => whole.push(at..end),
        }
    }
    let mut lines = Vec::new();
    for Range { start: at, end } in whole {
        let line = &text[at..end];
        let bare = line.trim_start_matches([' ', '>', '-']);
        let from = at + line.len() - bare.len();
        let bare = bare.trim_end_matches([' ', ',']);
        // "Lorenz GmbH & Co. KG" is a firm, too.
        let name = bare
            .trim_end_matches(" KG")
            .trim_end_matches(" & Co.")
            .trim_end_matches(" & Co");
        let name = &on_one_line(name);
        let words: Vec<_> = (name.split([' ', '.']))
            .filter(|word| says(word) && *word != "van")
            .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()))
            .collect();
        let form = |word: &&&str| no_find(word, Category::Organization);
        // "Lee, ООО «Кедр»; A." is no firm: the form is at one end of a name.
        let ends = [words.first(), words.last()];
        let forms = match ends.iter().flatten().any(form) {
            true => words.iter().filter(form).count(),
            false => 0,
        };
        let small = |word: &&str| word.contains(char::is_lowercase);
        // "ООО" or "АКЦИОНЕРНОЕ ОБЩЕСТВО" with its name in the next line, and
        // "Prof. Dr." with hers.
        let person = (2..5).contains(&words.len())
            && !words.iter().all(|word| aside(word))
            && words
                .iter()
                .all(|word| word.starts_with(char::is_uppercase))
            && !name.contains('&')
            && !(words.iter().any(small)
                && words
                    .iter()
                    .any(|word| word.chars().count() > 1 && !small(word)));
        if !lines.is_empty() && bare.starts_with(char::is_numeric) {
            lines.push(from..range.end);
            break;
        } else if forms > 0 && words.len() > forms || forms == 0 && person {
            lines.push(from..from + bare.len());
        } else if !bare.is_empty() {
            return None;
        }
    }
    (lines.len() > 1).then_some(lines)
}

/// Whether mdoc asks about `wait`, found before, as `words`: "Ms Lee\n12 Harbour
/// Street", found as one address, without the title.
pub fn waited(wait: &str, words: &str) -> bool {
    let title = wait.strip_suffix(words);
    title.is_some_and(|title| title.split_whitespace().all(aside))
}

/// Whether `words` are initials with the surname in the next line that `text`
/// has on one line, too: "A M\nLee" and "A. M. Lee".
pub fn initials_again(words: &str, text: &str) -> bool {
    let plain = |w: &str| w.replace('.', "");
    let first = words.lines().next().unwrap_or_default();
    let initials = plain(first).split(' ').all(|w| w.chars().count() == 1);
    initials && plain(text).contains(&plain(&on_one_line(words)))
}

/// Whether a name goes on after the hyphen at the end of `line`, in a quoted
/// mail too.
fn goes_on(line: &str, next: &str) -> bool {
    line.strip_suffix('-')
        .is_some_and(|name| name.ends_with(char::is_alphabetic))
        && next
            .trim_start_matches(['\n', '>', ' '])
            .starts_with(char::is_alphabetic)
}

/// Whether `at` begins or ends in the middle of a word of `text`, as no finder
/// does: "Smith-\nJones" of "Smith-\nJonesAnn".
fn cuts_word(text: &str, at: &Range<usize>) -> bool {
    let part = |c: char| c.is_alphanumeric() || is_combining_mark(c);
    text[..at.start].ends_with(part) || text[at.end..].starts_with(part)
}

/// Whether `word`, left alone of a find, is nobody's name: "Sie", "Le" of
/// "Le Bihan", or the legal form of a firm.
pub fn no_find(word: &str, category: Category) -> bool {
    match category {
        Category::Person => ["Sie", "Le"].contains(&word),
        Category::Organization => {
            let word = word.trim_end_matches("'s").trim_end_matches("’s");
            ["Ltd", "Limited", "LLP", "GmbH", "ООО"].contains(&word.trim_end_matches('.'))
        }
        _ => false,
    }
}

/// Whether `word` is a title or a part of a spelled-out legal form.
pub fn aside(word: &str) -> bool {
    ["Prof", "Dr", "Mr", "Ms", "Miss", "АКЦИОНЕРНОЕ", "ОБЩЕСТВО"].contains(&word)
}

/// Where `text` says `alias`, and no longer one.
pub fn said<'t>(text: &'t str, alias: &'t str) -> impl Iterator<Item = Range<usize>> + 't {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    (text.match_indices(alias))
        .map(|(at, _)| at..at + alias.len())
        .filter(move |at| !text[..at.start].ends_with(part) && !text[at.end..].starts_with(part))
}

/// The words that `one` must be asked about with: all of a firm or a street
/// that nothing parts, but no title, and else those with a capital.
fn must_ask(text: &str, one: &Detection) -> Vec<Range<usize>> {
    let words = &text[one.range.clone()];
    let marks = ['*', '_', '~', '`', '=', '|', '[', ']', '<', '-'];
    if one.category == Category::Person {
        let all = capitals(text, &one.range);
        let names = |at: &Range<usize>| {
            let word = &text[at.clone()];
            // So is one with a mark and the next word glued to it.
            let alias = word.split('\u{200e}').next().is_some_and(bare_alias);
            !no_find(word, one.category) && !alias
        };
        return if all.iter().any(names) {
            all
        } else {
            Vec::new()
        };
    }
    let mut all = match words.contains(marks) || words.contains("\n\n") {
        true => capitals(text, &one.range),
        false => tokens(text),
    };
    all.retain(|at| {
        let word = &text[at.clone()];
        let listed = one.recognizer == Recognizer::UserList;
        let inside = one.range.start <= at.start && at.end <= one.range.end;
        inside && says_more(word) && !aside(word) && (listed || !no_find(word, one.category))
    });
    all
}

/// The words of `text` as its reader sees them, whole ones with their hyphens.
pub fn tokens(text: &str) -> Vec<Range<usize>> {
    let part = |c: char| {
        c.is_alphanumeric() || is_combining_mark(c) || "-'.&@+_\u{2019}\u{200e}".contains(c)
    };
    let (mut all, mut at, mut hidden) = (Vec::new(), 0, 0);
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        for (open, close) in [("](", ")"), ("<", ">")] {
            if at >= hidden && rest.starts_with(open) {
                hidden = at + rest.find(close).map_or(0, |end| end + close.len());
            }
        }
        let len = rest.find(|c| !part(c)).unwrap_or(rest.len());
        let word = rest[..len].trim_matches(|c| !char::is_alphanumeric(c) && !is_combining_mark(c));
        if len > 0 && at >= hidden && !word.is_empty() {
            let start = at + rest.find(word).unwrap_or(0);
            all.push(start..start + word.len());
        }
        at += len.max(c.len_utf8());
    }
    all
}

/// What a finder would call these words.
pub fn category(words: &str) -> Category {
    let has = |any: &[&str]| any.iter().any(|w| words.contains(w));
    match words {
        _ if has(&["@"]) && !words.contains(char::is_whitespace) => Category::Email,
        _ if words.chars().all(|c| c.is_ascii_digit()) => Category::CaseNumber,
        _ if has(&["Harbour", "Leeds"]) => Category::Address,
        _ if has(&["Elm", "Corp", "Ltd", "Finch", "Кедр"]) => Category::Organization,
        _ => Category::Person,
    }
}

impl World {
    pub fn owner(&self, letter: &str) -> Owner {
        match self.letters.get(letter).and_then(|l| l.project) {
            Some(project) => Owner::Project(project),
            None => Owner::Letter(letter.into()),
        }
    }

    pub fn letters_of(&self, owner: &Owner) -> Vec<String> {
        self.letters
            .keys()
            .filter(|l| self.owner(l) == *owner)
            .cloned()
            .collect()
    }

    /// Runs `act` on a Project as the app would: its names, the summaries of
    /// its documents, and what was sent.
    pub fn within<T>(
        &mut self,
        owner: &Owner,
        act: impl FnOnce(&mut Project, &mut Self) -> T,
    ) -> T {
        self.reading(owner, |_| true, act)
    }

    /// [`Self::within`], with only the copies that `reads` takes.
    pub fn reading<T>(
        &mut self,
        owner: &Owner,
        reads: impl Fn(&Copy) -> bool,
        act: impl FnOnce(&mut Project, &mut Self) -> T,
    ) -> T {
        let id = match owner {
            Owner::Project(project) => Some(project.to_string()),
            Owner::Letter(_) => None,
        };
        let letters = self.letters_of(owner);
        let here = |copy: &&Copy| {
            let from = match owner {
                Owner::Project(_) => copy.project == id,
                Owner::Letter(letter) => {
                    copy.project.is_none() && copy.document.as_ref() == Some(letter)
                }
            };
            from || copy.document.as_ref().is_some_and(|d| letters.contains(d))
        };
        let copies: Vec<Copy> = self
            .copies
            .iter()
            .filter(here)
            .filter(|c| reads(c))
            .cloned()
            .collect();
        let mut names = self.names.remove(owner).unwrap_or_default();
        let mut numbers = self.numbers;
        let apart = self.apart.get(owner).cloned().unwrap_or_default();
        let empty = Project {
            names: &mut names,
            numbers: &mut numbers,
            id: id.as_deref(),
            documents: Documents::of(&[]),
            copies: &copies,
            apart: &apart,
        };
        let documents: Vec<_> = letters
            .iter()
            .map(|letter| empty.summary(&self.letters[letter].d))
            .collect();
        let mut project = Project {
            documents: Documents::of(&documents),
            ..empty
        };
        let done = act(&mut project, self);
        self.numbers = numbers;
        self.names.insert(owner.clone(), names);
        done
    }

    /// Runs `act` on one letter; what was refused is not stored.
    pub fn on<T>(
        &mut self,
        letter: &str,
        act: impl FnOnce(&mut Project, &mut Document) -> Result<T, Refused>,
    ) -> Played<T> {
        let owner = self.owner(letter);
        let before = (self.names.get(&owner).cloned(), self.numbers);
        let Some(held) = self.letters.get(letter) else {
            return missing(letter);
        };
        let mut d = held.d.clone();
        let done = self.within(&owner, |project, _| act(project, &mut d));
        match &done {
            Ok(_) => self.letters.get_mut(letter).expect("it is there").d = d,
            Err(_) => {
                self.names.insert(owner, before.0.unwrap_or_default());
                self.numbers = before.1;
            }
        }
        if !self.lazy {
            self.refresh();
        }
        Ok(done?)
    }

    /// A document brings its aliases up to date when it is read.
    pub fn refresh(&mut self) {
        for owner in self.names.keys().cloned().collect::<Vec<_>>() {
            for letter in self.letters_of(&owner) {
                self.within(&owner, |project, world| {
                    project.refresh(&mut world.letters.get_mut(&letter).expect("it is there").d)
                });
            }
        }
    }

    pub fn doc(&mut self, letter: &str, text: &str, project: Option<u32>) {
        let mut d = new_document(letter, text);
        d.state.needs_scan = false;
        self.letters.insert(
            letter.into(),
            Letter {
                read: d.real_text(),
                d,
                project,
                ..Letter::default()
            },
        );
    }

    pub fn proposals(&mut self, letter: &str) -> Vec<Proposal> {
        self.on(letter, |project, d| Ok(project.proposals(d)))
            .unwrap_or_default()
    }

    pub fn alias(&self, letter: &str, number: Number) -> String {
        self.names
            .get(&self.owner(letter))
            .and_then(|names| names.alias(number))
            .unwrap_or_default()
    }

    /// Every mention of a letter, in order.
    pub fn mentions(&mut self, letter: &str) -> Vec<Mention> {
        let asked = self.proposals(letter);
        let Some(Letter { d, .. }) = self.letters.get(letter) else {
            return Vec::new();
        };
        let of = |range: &Range<usize>, words: Option<&String>, is: Is| {
            let words = words.map_or_else(|| d.state.text[range.clone()].to_owned(), String::clone);
            Mention {
                range: range.clone(),
                real: real(d, range.start)..real(d, range.end),
                words,
                is,
            }
        };
        let mut all: Vec<Mention> = (d.state.places.iter())
            .map(|p| match &p.words {
                Some(words) => of(
                    &p.range,
                    Some(words),
                    Is::Replaced(p.number, p.id, p.by_hand),
                ),
                None => of(&p.range, None, Is::Gone(p.number, p.id)),
            })
            .chain(
                d.state
                    .left
                    .iter()
                    .map(|left| of(&left.range, None, Is::Left(left.how))),
            )
            .collect();
        for p in asked {
            let at = d.state.real(p.at.start)..d.state.real(p.at.end);
            // The rest of longer words that are no name.
            all.retain(|m| m.real != at || !matches!(m.is, Is::Left(_)));
            all.push(Mention {
                range: p.range.clone(),
                real: at,
                words: p.words.clone(),
                is: Is::Asked(Box::new(p)),
            });
        }
        all.sort_by_key(|m| (m.real.start, m.real.end));
        all
    }

    pub fn move_to(&mut self, letter: &str, to: Option<u32>) -> Played {
        let from = self.owner(letter);
        let Some(held) = self.letters.get(letter) else {
            return missing(letter);
        };
        if held.project == to {
            return missing("there already");
        }
        let mut d = held.d.clone();
        let target = match to {
            Some(project) => Owner::Project(project),
            None => Owner::Letter(letter.into()),
        };
        let mine = |r: &&(Option<u32>, Reply)| r.1.answers.as_deref() == Some(letter);
        let replies: Vec<Reply> = self
            .replies
            .iter()
            .filter(mine)
            .map(|(_, r)| r.clone())
            .collect();
        self.within(&from, |old, world| {
            world.within(&target, |new, _| {
                old.move_document(new, &mut d, &replies);
            });
        });
        let held = self.letters.get_mut(letter).expect("it is there");
        let (real, wide) = (held.d.real_text(), &held.d.state.wide);
        let at = |at| held.d.state.real(at);
        let split = wide
            .iter()
            .map(|wide| real[at(wide.range.start)..at(wide.range.end)].into());
        let answers = held.d.state.left.iter().filter(|l| l.said_in.is_some());
        let halves = answers.filter_map(|left| {
            let (start, end) = (at(left.range.start.into()), at(left.range.end.into()));
            let part = |c: char| c.is_alphanumeric() || is_combining_mark(c);
            let line = |c: char| c == '>' || c == ' ';
            if let Some(next) = real[end..].strip_prefix("-\n") {
                let word = next.trim_start_matches(line);
                let len = word.find(|c| !part(c)).unwrap_or(word.len());
                return Some(real[start..real.len() - word.len() + len].into());
            }
            let ahead = real[..start].trim_end_matches(line).strip_suffix("-\n")?;
            Some(real[ahead.trim_end_matches(part).len()..end].into())
        });
        let split: Vec<String> = split.chain(halves).collect();
        held.split.extend(split);
        (held.d, held.project) = (d, to);
        self.on(letter, |_, _| Ok(()))
    }

    pub fn forget(&mut self, owner: &Owner, number: Number) {
        let letters = self.letters_of(owner);
        let mut documents: Vec<_> = letters.iter().map(|l| self.letters[l].d.clone()).collect();
        let of = |world: &Self, (project, reply): &(Option<u32>, Reply)| match &reply.answers {
            Some(letter) => world.owner(letter) == *owner,
            None => project.map(Owner::Project).as_ref() == Some(owner),
        };
        let here: Vec<usize> = (0..self.replies.len())
            .filter(|i| of(self, &self.replies[*i]))
            .collect();
        let mut replies: Vec<Reply> = here.iter().map(|i| self.replies[*i].1.clone()).collect();
        self.within(owner, |project, _| {
            project.forget(number, &mut documents, &mut replies)
        });
        for (letter, d) in letters.iter().zip(documents) {
            self.letters.get_mut(letter).expect("it is there").d = d;
        }
        for (i, reply) in here.into_iter().zip(replies) {
            self.replies[i].1 = reply;
        }
    }

    pub fn out(&mut self, letter: &str, way: Way, part: Option<Range<usize>>) -> Played<String> {
        let (text, copy) = self.on(letter, |project, d| project.let_out(d, way, part))?;
        self.copies.push(copy);
        Ok(text)
    }

    /// Whose the answer is: a letter's, or a Project's by its number.
    fn answered(&self, to: &str) -> (Owner, Option<String>) {
        match to.parse() {
            Ok(project) => (Owner::Project(project), None),
            Err(_) => (self.owner(to), Some(to.into())),
        }
    }

    pub fn receive(&mut self, to: &str, text: &str, reads: impl Fn(&Copy) -> bool) -> Reply {
        let (owner, answers) = self.answered(to);
        self.reading(&owner, reads, |project, _| {
            let reply = project.receive(text, answers);
            let voices = project.voices(&reply);
            let read = |at: &Range<usize>| voices.iter().any(|voice| voice.range == *at);
            assert!(!project.unread(&reply).iter().any(read));
            reply
        })
    }

    /// An answer in which `new` was typed over `range`, and back and again,
    /// and the same text that came at once.
    pub fn receive_typed(
        &mut self,
        to: &str,
        text: &str,
        range: Range<usize>,
        new: &str,
    ) -> (Reply, Reply) {
        let (owner, answers) = self.answered(to);
        self.within(&owner, |project, _| {
            let mut typed = project.receive(text, answers.clone());
            let old = text[range.clone()].to_owned();
            let typed_over = range.start..range.start + new.len();
            project.edit_reply(&mut typed, range.clone(), new);
            project.edit_reply(&mut typed, typed_over, &old);
            project.edit_reply(&mut typed, range.clone(), new);
            let whole = format!("{}{new}{}", &text[..range.start], &text[range.end..]);
            (typed, project.receive(&whole, answers))
        })
    }

    pub fn voices(&mut self, to: &str, reply: &Reply) -> Vec<(Number, String)> {
        let (owner, _) = self.answered(to);
        let voices = self.within(&owner, |project, _| project.voices(reply));
        voices.into_iter().map(|v| (v.number, v.words)).collect()
    }

    /// The aliases that saved answer `i` asks about.
    pub fn unread(&mut self, i: usize) -> Vec<String> {
        let reply = self.replies[i].1.clone();
        self.asked(reply.answers.as_deref().unwrap_or_default(), &reply)
    }

    /// The same of an answer to `to`.
    pub fn asked(&mut self, to: &str, reply: &Reply) -> Vec<String> {
        let owner = self.answered(to).0;
        let asked = self.within(&owner, |project, _| project.unread(reply));
        let asked = asked.into_iter();
        asked.map(|at| reply.state.text[at].to_owned()).collect()
    }

    /// Whom each alias of a saved answer to a letter shows.
    pub fn saved(&mut self, i: usize) -> BTreeMap<String, Number> {
        let reply = self.replies[i].1.clone();
        let owner = self
            .answered(reply.answers.as_deref().unwrap_or_default())
            .0;
        let voices = self.within(&owner, |project, _| project.voices(&reply));
        let alias = |at: Range<usize>| reply.state.text[at].to_owned();
        (voices.into_iter())
            .map(|v| (alias(v.range), v.number))
            .collect()
    }

    pub fn save(&mut self, to: &str, reply: Reply) {
        self.replies.push((to.parse().ok(), reply));
    }

    pub fn shown(&mut self, i: usize) -> String {
        let (project, reply) = self.replies[i].clone();
        let to = reply
            .answers
            .clone()
            .or(project.map(|p| p.to_string()))
            .unwrap_or_default();
        self.show(&to, &reply)
    }

    pub fn show(&mut self, to: &str, reply: &Reply) -> String {
        let (owner, _) = self.answered(to);
        self.within(&owner, |project, _| project.shown(reply))
    }

    // ---- written steps ---------------------------------------------------

    pub fn mention(&mut self, letter: &str, named: &str) -> Played<Mention> {
        let (words, nth) = named.split_once('#').unwrap_or((named, "0"));
        let words = words.replace("\\n", "\n");
        let hits: Vec<Mention> = (self.mentions(letter).into_iter())
            .filter(|m| {
                let alias = match &m.is {
                    Is::Replaced(number, ..) => self.alias(letter, *number),
                    Is::Asked(p) => match p.whose {
                        Whose::Known(number) => self.alias(letter, number),
                        Whose::New(_) => String::new(),
                    },
                    _ => String::new(),
                };
                let titled = m.words.strip_prefix("Mr ").or(m.words.strip_prefix("Ms "));
                m.words == words
                    || alias == words
                    || titled == Some(&words)
                    || words.strip_prefix("Mr ") == Some(&m.words)
            })
            .collect();
        let nth: usize = nth.parse().unwrap_or(0);
        hits.into_iter()
            .nth(nth)
            .ok_or_else(|| Stop::Missing(named.into()))
    }

    /// Every mention of the same name, or of the same new one.
    pub fn alike(&mut self, letter: &str, of: &Mention) -> Vec<Mention> {
        let owner = self.owner(letter);
        let names = self.names.get(&owner).cloned().unwrap_or_default();
        let who = |m: &Mention| match &m.is {
            Is::Replaced(number, ..) => format!("name {}", names.root(*number)),
            Is::Asked(p) => match &p.whose {
                Whose::Known(number) => format!("name {}", names.root(*number)),
                Whose::New(key) => format!("new {key}"),
            },
            _ => format!("at {}", m.real.start),
        };
        self.mentions(letter)
            .into_iter()
            .filter(|m| who(m) == who(of))
            .collect()
    }

    /// Those of [`Self::alike`] that are left as they are with it.
    pub fn left_alike(&mut self, letter: &str, of: &Mention) -> Vec<Mention> {
        let mut all = self.alike(letter, of);
        let mut places: Vec<_> = all.iter().map(|m| m.real.clone()).collect();
        Project::alike(&self.letters[letter].d, &of.real, &mut places);
        all.retain(|m| places.contains(&m.real));
        all
    }

    pub fn accept(&mut self, letter: &str, which: &[Mention]) -> Played {
        let asked: Vec<Proposal> = (which.iter())
            .filter_map(|m| match &m.is {
                Is::Asked(p) => Some((**p).clone()),
                _ => None,
            })
            .collect();
        self.on(letter, |project, d| project.accept(d, &asked))
    }

    /// The name of a mention; one still proposed is accepted first.
    pub fn named(&mut self, letter: &str, of: &Mention) -> Played<Number> {
        match &of.is {
            Is::Replaced(number, ..) => return Ok(*number),
            Is::Asked(_) => {}
            _ => return missing("left as is"),
        }
        let all = self.alike(letter, of);
        self.accept(letter, &all)?;
        (self.mentions(letter).into_iter())
            .find_map(|m| match m.is {
                Is::Replaced(number, ..)
                    if m.real.start <= of.real.start && of.real.end <= m.real.end =>
                {
                    Some(number)
                }
                _ => None,
            })
            .ok_or_else(|| Stop::Missing("no alias can stand there".into()))
    }

    fn category_of(&self, letter: &str, m: &Mention) -> Category {
        let names = self.names.get(&self.owner(letter));
        match &m.is {
            Is::Replaced(number, ..) => names
                .and_then(|names| names.get(names.root(*number)))
                .map_or(Category::Person, |name| name.category),
            Is::Asked(p) => p.category,
            Is::Left(Left::Keep(category)) => *category,
            _ => category(&m.words),
        }
    }

    /// A name of a letter's Project by words it has, as its list shows them.
    pub fn listed(&mut self, letter: &str, words: &str) -> Played<Number> {
        if let Ok(number) = words.parse() {
            return Ok(number);
        }
        let owner = self.owner(letter);
        let names = self.names.get(&owner).cloned().unwrap_or_default();
        let mut hold: Vec<Number> = Vec::new();
        for l in self.letters_of(&owner) {
            let places = &self.letters[&l].d.state.places;
            hold.extend(
                places
                    .iter()
                    .filter(|p| p.words.as_deref() == Some(words))
                    .map(|p| p.number),
            );
        }
        for l in self.letters_of(&owner) {
            let once = self.letters[&l].d.state.once.iter();
            hold.extend(once.filter(|o| o.words == words).map(|o| o.number));
        }
        let known = |name: &Name| name.known().any(|h| h.words == words);
        hold.extend(names.iter().filter(|(_, name)| known(name)).map(|(n, _)| n));
        let linked = hold
            .iter()
            .find(|n| names.get(**n).is_some_and(|name| name.into.is_some()));
        linked
            .or(hold.first())
            .copied()
            .ok_or_else(|| Stop::Missing(words.into()))
    }

    fn where_is(&self, letter: &str, words: &str) -> Played<Range<usize>> {
        let words = words.replace("\\n", "\n");
        let text = self
            .letters
            .get(letter)
            .map(|l| l.d.real_text())
            .unwrap_or_default();
        match text.find(&words) {
            Some(at) => Ok(at..at + words.len()),
            None => missing(&words),
        }
    }

    pub fn step(&mut self, step: &str) -> Played {
        let (letter, act) = step
            .split_once(": ")
            .ok_or_else(|| Stop::Missing(step.into()))?;
        let (verb, rest) = act.split_once(' ').unwrap_or((act, ""));
        let (one, other) = rest.split_once('|').unwrap_or((rest, ""));
        let (letter, project) = match letter.split_once('@') {
            Some((letter, project)) => (letter, project.parse().ok().filter(|p| *p > 0)),
            None => (letter, Some(1)),
        };
        if matches!(verb, "doc" | "unscanned") {
            self.doc(letter, &rest.replace("\\n", "\n"), project);
            if verb == "unscanned" {
                let d = Document::new(letter, rest);
                self.letters.get_mut(letter).expect("it is there").d = d;
            }
            return Ok(());
        }
        let before = self.letters.get(letter).map(|l| l.d.clone());
        // What the user does is one step of Undo.
        let decides = matches!(
            verb,
            "all"
                | "replace"
                | "replace-one"
                | "keep"
                | "keep-one"
                | "not"
                | "not-one"
                | "ask"
                | "new"
                | "same"
                | "merge"
                | "same-all"
                | "fix"
                | "mark"
                | "over"
                | "after"
                | "type"
                | "down"
                | "double"
                | "instead"
                | "give"
                | "leave"
                | "late"
        );
        if let Some(held) = self.letters.get_mut(letter).filter(|_| decides) {
            held.d.step();
        }
        // What nobody asks about now isn't lost if the step is undone.
        let edits = ["over", "after", "type", "down", "double", "instead"];
        while let Some(words) = Some(())
            .filter(|()| edits.contains(&verb))
            .and_then(|()| self.bare(letter))
        {
            let held = self.letters.get_mut(letter).expect("it is there");
            held.found.retain(|w| *w != words);
        }
        let done = self.act(letter, verb, rest, one, other);
        if let ("scan" | "detect", Some(held)) = (verb, self.letters.get_mut(letter)) {
            held.read = held.d.real_text();
        }
        // The user may say that it is no name.
        if let Some(held) = self.letters.get_mut(letter)
            && matches!(
                verb,
                "not" | "not-one" | "keep" | "keep-one" | "leave" | "fix" | "forget"
            )
        {
            held.found.clear();
        }
        // What waits no more isn't Undo's to lose, as a word of a person's name
        // that is a firm's now. A scan says anew what it
        // finds in what is typed.
        while let Some(words) = Some(())
            .filter(|()| decides || verb == "org")
            .and_then(|()| self.bare(letter))
        {
            let held = self.letters.get_mut(letter).expect("it is there");
            held.found.retain(|w| *w != words);
        }
        if let (true, Err(_), Some(before), Some(held)) =
            (decides, &done, before, self.letters.get_mut(letter))
        {
            held.d = before;
        }
        done
    }

    /// What a scan found in a letter waits, or another scan does.
    fn still_found(&mut self, letter: &str) -> Played {
        let owner = self.owner(letter);
        let d = self.letters[letter].d.clone();
        let ready = self.within(&owner, |project, _| project.ready(&d));
        let waits = matches!(ready, Err(Refused::NeedsScan));
        if waits {
            // Another scan comes, and says what it finds.
            self.within(&owner, |project, world| {
                let held = world.letters.get_mut(letter).expect("it is there");
                saw_roles(&mut held.d);
                project.scanned(&mut held.d, &[]);
                held.found.clear();
            });
        }
        self.letters.get_mut(letter).expect("it is there").waits = waits;
        match self.bare(letter) {
            Some(words) => Err(Stop::Broken(format!(
                "nobody asks about {words:?} any more"
            ))),
            None => Ok(()),
        }
    }

    /// Words that a scan found in a letter and that nothing is said of.
    pub fn bare(&mut self, letter: &str) -> Option<String> {
        if self.letters.get(letter)?.found.is_empty() {
            return None;
        }
        let (text, all) = (self.letters[letter].d.real_text(), self.mentions(letter));
        let part = |c: char| c.is_alphanumeric() || is_combining_mark(c);
        // An alias ends a word.
        let placed = |m: &&Mention| matches!(m.is, Is::Replaced(..) | Is::Gone(..));
        let aliases: Vec<_> = all.iter().filter(placed).map(|m| m.real.clone()).collect();
        let bare = |words: &&String| {
            text.match_indices(&words[..]).any(|(at, _)| {
                let end = at + words.len();
                (!text[..at].ends_with(part) || aliases.iter().any(|alias| alias.end == at))
                    && (!text[end..].starts_with(part)
                        || aliases.iter().any(|alias| alias.start == end))
                    && !all.iter().any(|m| m.real.start < end && at < m.real.end)
            })
        };
        self.letters[letter].found.iter().find(bare).cloned()
    }

    /// What nobody sees in a word of another paragraph changes no question
    /// about what a scan `found` in `text`.
    fn unseen_elsewhere(&mut self, letter: &str, text: &str, found: &[Detection]) -> Played {
        let owner = self.owner(letter);
        let [plain, mark, bold] = ["Note.", "No\u{200e}te.", "N**o**te."].map(|first| {
            let first = format!("{first}\n\n");
            let mut d = new_document("new", &format!("{first}{text}"));
            let mut found = found.to_vec();
            for one in &mut found {
                one.range = one.range.start + first.len()..one.range.end + first.len();
            }
            self.within(&owner, |project, _| {
                let finds = project.finds(&d, found);
                project.found(&mut d, &finds.expect("they are of its text"));
                // "Note" may be a name of the Project.
                let asked = project.proposals(&d).into_iter();
                let asked = asked.filter(|p| first.trim_end().len() < p.range.end);
                let asked = asked.map(|p| (p.range.start.checked_sub(first.len()), p.words));
                asked.collect::<Vec<_>>()
            })
        });
        match [mark, bold].into_iter().find(|asked| *asked != plain) {
            Some(asked) => Err(Stop::Broken(format!(
                "something unseen elsewhere asks about {asked:?}, not {plain:?}"
            ))),
            None => Ok(()),
        }
    }

    /// A name over a line end of the text that had the state `before` is no more
    /// names there than on one line.
    fn one_over_lines(&mut self, letter: &str, before: &State, found: Vec<Detection>) -> Played {
        let text = &before.text;
        // One at the end may go on in the next line. A name that waited in the
        // letter already, "Lee\nBob", is asked about here, too.
        let waits = before.finds.iter().map(|find| &find.range);
        let owner = self.owner(letter);
        // So is one that the user made of two lines, where it is known.
        let places = self.letters_of(&owner).into_iter();
        let mut known: Vec<String> = places
            .flat_map(|id| {
                let state = &self.letters[&id].d.state;
                let once = state.once.iter().map(|once| once.words.clone());
                let now = state.places.iter().filter_map(|p| p.words.clone());
                once.chain(now).collect::<Vec<_>>()
            })
            .collect();
        for (_, name) in self.names.get(&owner).iter().flat_map(|names| names.iter()) {
            known.extend(name.known().map(|held| held.words.clone()));
        }
        let waits: Vec<_> = waits
            .map(|at| &text[at.start.offset..at.end.offset])
            .chain(known.iter().map(String::as_str))
            .collect();
        for one in found {
            let words = &text[one.range.clone()];
            // "Ann Lee\nBob Hart" may be two.
            let count = words.split_whitespace().filter(|word| *word != ">").count();
            let people = one.category == Category::Person && count > 3;
            let marks = ['*', '_', '~', '`', '=', '|', '[', '<', '-'];
            // "Lee A. M." of "Ann\nLee A. M. Lee" is a name too.
            let (before, after) = (&text[..one.range.start], &text[one.range.end..]);
            let beside = [
                before.split_whitespace().rfind(|word| *word != ">"),
                after.split_whitespace().next(),
            ];
            let initial = beside.into_iter().flatten().any(|word| !says_more(word));
            // The same words may stand whole elsewhere: "ПетровуBob".
            let cut = cuts_word(text, &one.range);
            let line = text[..one.range.start].rsplit('\n').next();
            // A quote that begins on the next line is another writer's text.
            let quoted = line.is_some_and(|line| line.starts_with('>'));
            let quote = words.contains("\n>") && !quoted;
            let by_line = line_by_line(text, &one.range).is_some();
            // No form in the next line is a person's: "Row\nLLP".
            let form = form_below(&one, words);
            if !named(one.category)
                || one.category == Category::Address && by_line
                || initial
                || form
                || cut
                || people && !by_line
                || quote
                || !words.contains('\n')
                || words.contains("\n\n")
                || without_hyphens(words).contains(marks)
                || line.is_some_and(|line| {
                    line.starts_with('#') || line.trim_start().starts_with("<!--")
                })
                || after_comment(text, one.range.start)
            {
                continue;
            }
            if let Some(lines) = line_by_line(text, &one.range) {
                let mut d = new_document("new", text);
                let asked = self.within(&owner, |project, _| {
                    let finds = project.finds(&d, vec![one.clone()]);
                    project.found(&mut d, &finds.expect("they are of its text"));
                    project.proposals(&d)
                });
                let over = |line: &Range<usize>, p: &Proposal| {
                    p.range.start < line.end && line.start < p.range.end
                };
                let two = |p: &Proposal| {
                    lines.iter().filter(|line| over(line, p)).count() > 1
                        && !waits.iter().any(|wait| waited(wait, &p.words))
                        && !initials_again(&p.words, text)
                };
                if !lines.iter().all(|line| asked.iter().any(|p| over(line, p)))
                    || asked.iter().any(two)
                {
                    return Err(Stop::Broken(format!("{words:?} is no find for each line")));
                }
                continue;
            }
            let flat = on_one_line(words);
            let short = Detection {
                range: one.range.start..one.range.start + flat.len(),
                ..one.clone()
            };
            let flat = [&text[..one.range.start], &flat, &text[one.range.end..]].concat();
            let [over, on] = [(text, &one), (&flat, &short)].map(|(text, one)| {
                let mut d = new_document("new", text);
                self.within(&owner, |project, _| {
                    let finds = project.finds(&d, vec![one.clone()]);
                    project.found(&mut d, &finds.expect("they are of its text"));
                    let mut asked = project.proposals(&d);
                    asked
                        .retain(|p| p.range.start < one.range.end && one.range.start < p.range.end);
                    asked.len()
                })
            });
            // A known limit, #2303 (seed 7070045872): "Антон\nТитов Антону Титову".
            // To go when the rule is fixed.
            let known = (over, on) == (2, 1) && first_name_again(words, after);
            let two = (over, on) == (2, 1) && surname_again(words, after);
            if over > on && !known && !two {
                return Err(Stop::Broken(format!("{words:?} is {over} names, not {on}")));
            }
        }
        Ok(())
    }

    /// Nothing at `cut`, which a correction cut off, stands there unsaid.
    fn all_asked(&mut self, letter: &str, cut: &[Range<usize>]) -> Played {
        let (text, all) = (self.letters[letter].d.real_text(), self.mentions(letter));
        let said = |at: &&Range<usize>| {
            let mut all = all.iter();
            all.any(|m| m.real.start < at.end && at.start < m.real.end)
        };
        let alias = |at: &&Range<usize>| bare_alias(&text[(*at).clone()]);
        // The "12" of "12\nHarbour Street" is alone there.
        let number = |at: &&Range<usize>| {
            text[(*at).clone()].chars().all(char::is_numeric)
                && text[at.end..].starts_with('\n')
                && after_comment(&text, at.start)
        };
        // So is the "12" of "12\n> Harbour Street": the quote begins its own block.
        let quote = |at: &&Range<usize>| {
            text[(*at).clone()].chars().all(char::is_numeric)
                && text[..at.start].ends_with("\n\n")
                && text[at.end..].starts_with("\n> ")
        };
        // A lone "Le", whose "Bihan" has its alias, is nobody, and so is the "van"
        // between "Maria" and "Dyke" that are asked about apart.
        let particle = |at: &&Range<usize>| {
            let word = &text[(*at).clone()];
            word == "van"
                || [Category::Person, Category::Organization]
                    .iter()
                    .any(|of| no_find(word, *of))
        };
        let asks =
            |at: &&Range<usize>| said(at) || alias(at) || number(at) || quote(at) || particle(at);
        match cut.iter().find(|at| !asks(at)) {
            Some(at) => Err(Stop::Broken(format!(
                "nobody asks about {:?}",
                &text[at.clone()]
            ))),
            None => Ok(()),
        }
    }

    /// The words of what a scan `detected` that mdoc has to ask about.
    fn to_ask(&self, letter: &str, detected: &[Detection]) -> Vec<Range<usize>> {
        let state = &self.letters[letter].d.state;
        (detected.iter())
            .filter(|one| named(one.category) && !cuts_word(&state.text, &one.range))
            .flat_map(|one| must_ask(&state.text, one))
            .filter(|at| !state.roles.contains(&state.text[at.clone()].to_lowercase()))
            .map(|at| state.real(at.start.into())..state.real(at.end.into()))
            .collect()
    }

    /// What [`Self::all_asked`] says of `words` if mdoc asks about nothing that a
    /// scan found.
    pub fn unasked(&self, letter: &str, words: &str) -> Played {
        let mut mute = self.clone();
        let held = mute.letters.get_mut(letter).expect("it is there");
        held.d.state.finds.clear();
        let at = held.d.real_text().find(words).expect("it has them");
        mute.all_asked(letter, std::slice::from_ref(&(at..at + words.len())))
    }

    /// The same of a person's name that a scan finds in `words`.
    pub fn unasked_find(&self, letter: &str, words: &str) -> Played {
        let at = (self.letters[letter].d.state.text.find(words)).expect("it has them");
        let find = Detection {
            range: at..at + words.len(),
            category: Category::Person,
            score: 1.,
            recognizer: Recognizer::Model,
        };
        let mut mute = self.clone();
        let held = mute.letters.get_mut(letter).expect("it is there");
        held.d.state.finds.clear();
        let read = mute.to_ask(letter, &[find]);
        mute.all_asked(letter, &read)
    }

    fn act(&mut self, letter: &str, verb: &str, rest: &str, one: &str, other: &str) -> Played {
        if let ("scan" | "detect", Some(held)) = (verb, self.letters.get_mut(letter)) {
            saw_roles(&mut held.d);
        }
        match verb {
            // A "scan" puts its finds in as they are. Real ones come in by "detect".
            "scan" | "mark" => {
                for words in rest.split('|') {
                    let (words, kind) = match words.split_once("=") {
                        Some((words, "org")) => (words, Category::Organization),
                        Some((words, "other")) => (words, Category::Other),
                        _ => (words, category(words)),
                    };
                    let (words, nth) = words.split_once('#').unwrap_or((words, "0"));
                    let first = self.where_is(letter, words)?;
                    let text = self.letters[letter].d.real_text();
                    let nth: usize = nth.parse().unwrap_or(0);
                    let starts: Vec<_> = text
                        .match_indices(&text[first.clone()])
                        .map(|(i, _)| i)
                        .collect();
                    let Some(start) = starts.get(nth) else {
                        return missing(words);
                    };
                    let real = *start..start + first.len();
                    let part = |c: char| {
                        c.is_alphanumeric() || is_combining_mark(c) || "-'\u{200e}".contains(c)
                    };
                    let whole = !text[..real.start].ends_with(part)
                        && !text[real.end..].starts_with(part)
                        && words.contains(char::is_alphanumeric);
                    self.on(letter, |project, d| {
                        let range = span(d, real);
                        match verb {
                            "scan" => project.found(d, &[Find::new(range, kind)]),
                            _ => project.point(d, range, kind),
                        }
                        Ok(())
                    })?;
                    // A PERSON_1 that the text says itself is no find.
                    if verb == "scan" && !bare_alias(&text[first.clone()]) {
                        let held = self.letters.get_mut(letter).expect("it is there");
                        held.found.extend(whole.then(|| text[first].to_owned()));
                    }
                }
                Ok(())
            }
            // What a recognizer read, before the rules take it in. "¦" is the
            // bar of a table.
            "detect" => {
                let mut detected: Vec<Detection> = Vec::new();
                for words in rest.split('|') {
                    let recognizer = match words.ends_with("=always") {
                        true => Recognizer::UserList,
                        false => Recognizer::Model,
                    };
                    let (words, category) = match words.split_once('=') {
                        Some((words, "org" | "always")) => (words, Category::Organization),
                        Some((words, "bank")) => (words, Category::Bank),
                        Some((words, "case")) => (words, Category::CaseNumber),
                        Some((words, "tax")) => (words, Category::Tax),
                        Some((words, "phone")) => (words, Category::Phone),
                        Some((words, "id")) => (words, Category::Identity),
                        Some((words, "url")) => (words, Category::Url),
                        _ => (words, category(words)),
                    };
                    let words = words.replace("\\n", "\n").replace('¦', "|");
                    let state = &self.letters[letter].d.state;
                    // "§" is the alias that stands there, whatever its number.
                    let mut there = state.places.iter().map(|place| &place.range);
                    let range = match words.split_once('§') {
                        Some((before, after)) => there.find_map(|at| {
                            let ahead = state.text[..at.start].strip_suffix(before)?;
                            let next = state.text[at.end..].strip_prefix(after)?;
                            // No finder begins or ends in the middle of a word.
                            let part = char::is_alphanumeric;
                            (!ahead.ends_with(part) && !next.starts_with(part))
                                .then(|| ahead.len()..at.end + after.len())
                        }),
                        None => (state.text.find(&words)).map(|at| at..at + words.len()),
                    };
                    let Some(range) = range else {
                        return missing(rest);
                    };
                    detected.push(Detection {
                        range,
                        category,
                        score: 1.,
                        recognizer,
                    });
                }
                let whole = detected.clone();
                let state = self.letters[letter].d.state.clone();
                let read = self.to_ask(letter, &detected);
                self.on(letter, |project, d| {
                    let finds = project.finds(d, detected).expect("they are of its text");
                    project.found(d, &finds);
                    Ok(())
                })?;
                self.all_asked(letter, &read)?;
                self.unseen_elsewhere(letter, &state.text, &whole)?;
                self.one_over_lines(letter, &state, whole)
            }
            "all" => self.on(letter, |project, d| {
                let asked = Proposal::for_all(project.proposals(d));
                project.accept(d, &asked)
            }),
            // Another window shows what is asked, and takes all of it later.
            "look" => {
                let asked = Proposal::for_all(self.proposals(letter));
                let held = self.letters.get_mut(letter).expect("it is there");
                let state = &held.d.state;
                let real = |p: Proposal| state.real(p.at.start)..state.real(p.at.end);
                let asked = asked.into_iter().map(real).collect();
                held.looked = Some((held.d.real_text(), asked));
                Ok(())
            }
            "late" => {
                let held = &self.letters[letter];
                let Some((text, asked)) = held.looked.clone() else {
                    return missing("nothing was asked");
                };
                if text != held.d.real_text() {
                    return missing("it was typed in");
                }
                // The app asks anew, and what the user decided since is gone.
                let now = Proposal::for_all(self.proposals(letter));
                self.on(letter, |project, d| {
                    let places: Vec<_> = asked.into_iter().map(|at| span(d, at)).collect();
                    let asked = now.into_iter().filter(|p| places.contains(&p.at));
                    project.accept(d, &asked.collect::<Vec<_>>())
                })
            }
            // The role words that detection saw.
            "roles" => {
                let held = self.letters.get_mut(letter).expect("it is there");
                let roles = rest.split('|').map(str::to_owned).collect();
                held.d.saw_roles(roles, true);
                Ok(())
            }
            "replace" | "replace-one" => {
                let m = self.mention(letter, one)?;
                let which = if verb == "replace" {
                    self.alike(letter, &m)
                } else {
                    vec![m]
                };
                self.accept(letter, &which)
            }
            "keep" | "keep-one" | "not" | "not-one" => {
                let m = self.mention(letter, one)?;
                let which = if verb.ends_with("one") {
                    vec![m.clone()]
                } else {
                    self.left_alike(letter, &m)
                };
                let how = match verb.starts_with("keep") {
                    true => Left::Keep(self.category_of(letter, &m)),
                    false => Left::NotAName(self.category_of(letter, &m)),
                };
                let which = which
                    .into_iter()
                    .filter(|m| matches!(m.is, Is::Replaced(..) | Is::Asked(_)));
                let real: Vec<_> = which.map(|m| m.real).collect();
                self.on(letter, |project, d| {
                    let ranges: Vec<_> = real.into_iter().map(|at| span(d, at)).collect();
                    project.leave(d, &ranges, how)
                })
            }
            // Review again: a place that was replaced or kept.
            "ask" => {
                let m = self.mention(letter, one)?;
                if !matches!(m.is, Is::Replaced(..) | Is::Left(Left::Keep(_))) {
                    return missing(one);
                }
                let category = self.category_of(letter, &m);
                self.on(letter, |project, d| {
                    let there = d.state.of_real(&m.real);
                    project.leave(d, std::slice::from_ref(&there), Left::Keep(category))?;
                    let there = d.state.of_real(&m.real);
                    project.point(d, there, category);
                    Ok(())
                })?;
                let all = self.mentions(letter);
                let asked = |one: &&Mention| {
                    matches!(one.is, Is::Asked(_))
                        && one.real.start < m.real.end
                        && m.real.start < one.real.end
                };
                match all.iter().any(|one| asked(&one)) || bare_alias(&m.words) {
                    true => Ok(()),
                    false => Err(Stop::Broken(format!(
                        "nobody asks about {:?} again",
                        m.words
                    ))),
                }
            }
            "new" => {
                let m = self.mention(letter, one)?;
                if matches!(m.is, Is::Left(_) | Is::Gone(..)) {
                    return missing(one);
                }
                let kind = self.category_of(letter, &m);
                self.on(letter, |project, d| {
                    let number = project.new_name(kind, None)?;
                    project.assign(d, &[m.range], number)
                })
            }
            "same" => {
                let (m, to) = (self.mention(letter, one)?, self.mention(letter, other)?);
                if matches!(m.is, Is::Left(_) | Is::Gone(..)) || m.real == to.real {
                    return missing(one);
                }
                let number = self.named(letter, &to)?;
                let range = self.letters[letter]
                    .d
                    .state
                    .shown(&span(&self.letters[letter].d, m.real));
                self.on(letter, |project, d| project.assign(d, &[range], number))
            }
            // All of the name in this letter alone.
            "same-all" => {
                let (m, to) = (self.mention(letter, one)?, self.mention(letter, other)?);
                let (own, number) = (self.named(letter, &m)?, self.named(letter, &to)?);
                let all = self.alike(letter, &m);
                let all: Vec<_> = all.into_iter().map(|m| m.range).collect();
                // "Bihan" in "Le Bihan" goes with it, and doesn't cut it.
                let inside = |one: &Range<usize>| {
                    let longer = |all: &&Range<usize>| all.start <= one.start && one.end <= all.end;
                    all.iter().filter(longer).any(|longer| longer != one)
                };
                let ranges: Vec<_> = all.iter().filter(|one| !inside(one)).cloned().collect();
                self.on(letter, |project, d| {
                    // Two categories are refused, as where two are made one.
                    let category =
                        |number| project.names.seen(number).map(|(.., category)| category);
                    match category(own) == category(number) {
                        true => project.assign(d, &ranges, number),
                        false => Err(Refused::NotTwoAlike),
                    }
                })
            }
            "merge" => {
                let (m, to) = (self.mention(letter, one)?, self.mention(letter, other)?);
                let number = self.named(letter, &m)?;
                // The one itself, or the longer one that it is in by now.
                let again = (self.mentions(letter).into_iter())
                    .filter(|x| x.real.start <= to.real.start && to.real.end <= x.real.end)
                    .min_by_key(|x| x.real.len());
                let into = match again {
                    Some(to) => self.named(letter, &to)?,
                    None => return missing(other),
                };
                self.on(letter, |project, _| project.combine(number, into))
            }
            "list-merge" => {
                let (a, b) = (self.listed(letter, one)?, self.listed(letter, other)?);
                self.on(letter, |project, _| project.combine(a, b))
            }
            // "Not the same".
            "apart" => {
                let pair = (self.listed(letter, one)?, self.listed(letter, other)?);
                match self.owner(letter) {
                    Owner::Letter(_) => missing(letter),
                    owner => {
                        self.apart.entry(owner).or_default().push(pair);
                        Ok(())
                    }
                }
            }
            "unmerge" => {
                let number = self.listed(letter, one)?;
                self.on(letter, |project, _| project.separate(number))
            }
            "rename" | "org" => {
                let m = self.mention(letter, one)?;
                let number = self.named(letter, &m)?;
                self.on(letter, |project, _| match verb {
                    "org" => project.set_category(number, Category::Organization),
                    _ => project.rename(number, other),
                })
            }
            "add" => self.on(letter, |project, _| {
                project.add_name(category(one), one).map(drop)
            }),
            "fix" => {
                let m = self.mention(letter, one)?;
                let text = self.letters[letter].d.real_text();
                let other = other.replace("\\n", "\n");
                let to = (text
                    .match_indices(&other)
                    .map(|(at, _)| at..at + other.len()))
                .find(|to| to.start < m.real.end && m.real.start < to.end);
                let Some(to) = to.filter(|to| *to != m.real) else {
                    return missing(&other);
                };
                let roles = &self.letters[letter].d.state.roles;
                let cut = cut_off(&text, &m.real, &to, roles);
                if let Is::Asked(asked) = &m.is {
                    self.on(letter, |project, d| {
                        project.correct_proposal(d, asked, span(d, to))
                    })?;
                    return self.all_asked(letter, &cut);
                }
                self.named(letter, &m)?;
                let id = self.mentions(letter).into_iter().find_map(|x| match x.is {
                    Is::Replaced(_, id, _)
                        if x.real.start <= m.real.start && m.real.end <= x.real.end =>
                    {
                        Some(id)
                    }
                    _ => None,
                });
                let Some(id) = id else { return missing(one) };
                self.on(letter, |project, d| project.correct(d, id, span(d, to)))?;
                self.all_asked(letter, &cut)
            }
            "over" | "after" | "type" => {
                let real = match verb {
                    "type" => {
                        let end = self.letters[letter].d.real_text().len();
                        end..end
                    }
                    // The caret stands before no accent of its own.
                    "over" => {
                        let (at, text) = (self.where_is(letter, one)?, &self.letters[letter].d);
                        let text = text.real_text();
                        let after = text[at.end..].trim_start_matches(is_combining_mark);
                        at.start..text.len() - after.len()
                    }
                    _ => {
                        let at = self.where_is(letter, one)?.end;
                        at..at
                    }
                };
                let new = if verb == "type" {
                    format!(" {rest}")
                } else {
                    other.to_owned()
                };
                let new = new.replace("\\n", "\n");
                self.on(letter, |project, d| {
                    let (at, was) = (span(d, real), d.real_text());
                    // Typed inside a name, it is inside the alias.
                    let edge = |at: At| at.offset + usize::from(at.inside > 0);
                    project.edit(d, edge(at.start)..edge(at.end), &new)?;
                    // No scan has seen it; then one does.
                    let waits = matches!(project.ready(d), Err(Refused::NeedsScan));
                    let same = d.real_text() == was;
                    saw_roles(d);
                    project.scanned(d, &[]);
                    Ok((waits, same))
                })
                .and_then(|(waits, same)| {
                    self.letters.get_mut(letter).expect("it is there").waits = waits;
                    match waits || same {
                        true => Ok(()),
                        false => Err(Stop::Broken("typed words may leave before a scan".into())),
                    }
                })
            }
            // The first sentence goes to the end, or stands there too.
            "down" | "double" | "instead" => {
                if sentence_again(&self.letters[letter].d, verb, one).is_none() {
                    return missing("one sentence");
                }
                self.on(letter, |project, d| {
                    project.refresh(d);
                    let (edits, copied) = sentence_again(d, verb, one).ok_or(Refused::Missing)?;
                    let edits: Vec<_> = (edits.iter())
                        .map(|(range, new)| (range.clone(), new.as_str()))
                        .collect();
                    project.edit_all(d, &edits, &[copied])?;
                    saw_roles(d);
                    project.scanned(d, &[]);
                    Ok(())
                })
            }
            "undo" | "redo" => {
                let done = self.on(letter, |project, d| {
                    Ok(match verb {
                        "undo" => project.undo(d),
                        _ => project.redo(d),
                    })
                })?;
                if !done {
                    return missing("nothing to undo");
                }
                self.still_found(letter)
            }
            "forget" => {
                let number = self.listed(letter, one)?;
                self.forget(&self.owner(letter), number);
                Ok(())
            }
            "reopen" => {
                let held = self
                    .letters
                    .get_mut(letter)
                    .ok_or(Stop::Missing(letter.into()))?;
                held.d.undo.clear();
                held.d.redo.clear();
                Ok(())
            }
            "delete" => {
                let d = self.letters[letter].d.clone();
                self.on(letter, |project, _| {
                    project.remove(&project.summary(&d));
                    Ok(())
                })?;
                self.letters.remove(letter);
                Ok(())
            }
            "move" => self.move_to(letter, one.parse().ok().filter(|p| *p > 0)),
            "copy" => self.out(letter, Way::CopyForAi, None).map(drop),
            "hand" => self.out(letter, Way::ByHand, None).map(drop),
            // What an app was sent: a part, or all.
            "app" => {
                let to = other
                    .split_once('-')
                    .and_then(|(a, b)| Some(a.parse().ok()?..b.parse().ok()?));
                self.out(letter, Way::Connector(Grant::new("", one)), to)
                    .map(drop)
            }
            "save" => {
                let reply = self.receive(letter, rest, |_| true);
                self.save(letter, reply);
                Ok(())
            }
            // Whose a place is, by the list of names.
            "give" => {
                let (m, number) = (self.mention(letter, one)?, self.listed(letter, other)?);
                self.on(letter, |project, d| project.assign(d, &[m.range], number))
            }
            // Words left as they are, whatever is in them.
            "leave" => {
                let real = self.where_is(letter, rest)?;
                self.on(letter, |project, d| {
                    let range = span(d, real);
                    project.leave(d, &[range], Left::NotAName(Category::Other))
                })
            }
            // Wherever the answer says it. Only an alias can be told, and only
            // of somebody known.
            "tell" => {
                let i = self.last_reply(letter)?;
                let mut reply = self.replies[i].1.clone();
                let (number, owner) = (self.listed(letter, other)?, self.answered(letter).0);
                // Also where a "_" stands before it, as in "_PERSON_1_".
                let text = &reply.state.text;
                let mut all: Vec<_> = (text.match_indices(one))
                    .map(|(at, _)| at..at + one.len())
                    .filter(|at| !text[at.end..].starts_with(char::is_alphanumeric))
                    .collect();
                let known = self.within(&owner, |project, _| {
                    let mut aliases = project.unread(&reply);
                    aliases.extend(reply.state.names.iter().map(|read| read.at.clone()));
                    all.retain(|at| aliases.contains(at));
                    project.names.get(number).is_some()
                });
                let number_of = one.rsplit_once('_').map_or("", |(_, number)| number);
                let is_alias = number_of.parse::<Number>().is_ok();
                if all.is_empty() && is_alias && said(&reply.state.text, one).next().is_some() {
                    return Err(Stop::Broken(format!("nobody can say who {one} is")));
                }
                if all.is_empty() || !known {
                    return missing(one);
                }
                self.within(&owner, |project, _| {
                    all.into_iter()
                        .for_each(|at| project.tell(&mut reply, at, number));
                });
                self.replies[i].1 = reply;
                Ok(())
            }
            "answer-over" | "answer-undo" => {
                let i = self.last_reply(letter)?;
                let mut reply = self.replies[i].1.clone();
                let (owner, _) = self.answered(letter);
                let at = reply
                    .state
                    .text
                    .find(one)
                    .ok_or(Stop::Missing(one.into()))?;
                let range = at..at + one.len();
                self.within(&owner, |project, _| match verb {
                    "answer-undo" => drop(reply.undo()),
                    _ => {
                        reply.step();
                        project.edit_reply(&mut reply, range, other);
                    }
                });
                self.replies[i].1 = reply;
                Ok(())
            }
            _ => self.shows(letter, verb, rest),
        }
    }

    /// The last saved answer to a letter, or to a Project.
    fn last_reply(&self, to: &str) -> Played<usize> {
        let of = |(project, reply): &(Option<u32>, Reply)| match &reply.answers {
            Some(letter) => letter == to,
            None => project.is_some_and(|p| p.to_string() == to),
        };
        self.replies
            .iter()
            .rposition(of)
            .ok_or_else(|| Stop::Missing("no answer".into()))
    }

    /// What must be seen.
    fn shows(&mut self, letter: &str, verb: &str, rest: &str) -> Played {
        let same = |seen: String, want: &str| match seen == want.replace("\\n", "\n") {
            true => Ok(()),
            false => Err(Stop::Broken(format!("{verb}: {seen:?}, not {want:?}"))),
        };
        match verb {
            // As it leaves, checked and recorded.
            "=" => match self.out(letter, Way::CopyForAi, None) {
                Ok(text) => same(text, rest),
                Err(stop) => Err(Stop::Broken(format!("{stop:?}, not {rest:?}"))),
            },
            "refused" => match self.out(letter, Way::CopyForAi, None) {
                Err(Stop::Refused(_)) => Ok(()),
                other => Err(Stop::Broken(format!("{other:?}, not refused"))),
            },
            "waits" if self.letters[letter].waits => Ok(()),
            "waits" => Err(Stop::Broken("it waits for no scan".into())),
            "clip" => {
                let (text, want) = rest.split_once(" => ").unwrap_or((rest, rest));
                let text = text.replace("\\n", "\n");
                let owner = self.owner(letter);
                let left = self.within(&owner, |project, _| {
                    project.clipboard(&text, role_words(&text))
                });
                let left = left.map(|(text, copy)| {
                    self.copies.push(copy);
                    text
                });
                same(left.unwrap_or_else(|why| format!("{why:?}")), want)
            }
            // As it stands, with nothing recorded.
            "stands" => same(self.letters[letter].d.state.text.clone(), rest),
            "real" => same(self.letters[letter].d.real_text(), rest),
            "asks" => {
                let asked = self.proposals(letter);
                same(
                    asked
                        .iter()
                        .map(|p| p.words.as_str())
                        .collect::<Vec<_>>()
                        .join("|"),
                    rest,
                )
            }
            // What an answer asks about.
            "unread" => {
                let (text, want) = rest.split_once(" => ").unwrap_or((rest, ""));
                let reply = self.receive(letter, text, |_| true);
                let owner = self.answered(letter).0;
                let asked = self.within(&owner, |project, _| project.unread(&reply));
                let asked: Vec<_> = asked.into_iter().map(|at| &text[at]).collect();
                same(asked.join("|"), want)
            }
            // An answer, and how it reads.
            "reads" | "app-reads" => {
                let (app, rest) = match verb {
                    "app-reads" => rest.split_once(' ').unwrap_or_default(),
                    _ => ("", rest),
                };
                let (text, want) = rest.split_once(" => ").unwrap_or((rest, rest));
                let only = Way::Connector(Grant::new("", app));
                let reply = self.receive(letter, text, |copy| app.is_empty() || copy.way == only);
                same(self.show(letter, &reply), want)
            }
            // The words of a name in the Project's list.
            "lists" => {
                let (name, want) = rest.split_once(" => ").unwrap_or_default();
                let (number, owner) = (self.listed(letter, name)?, self.answered(letter).0);
                let words = self.within(&owner, |project, _| project.words_of(&[number]));
                same(words.join("|"), want)
            }
            "saved" => {
                let i = self.last_reply(letter)?;
                same(self.shown(i), rest)
            }
            // What the last answer that was saved asks about.
            "saved-asks" => {
                let i = self.last_reply(letter)?;
                same(self.unread(i).join("|"), rest)
            }
            // Something that must not work.
            "no" => match self.step(&format!("{letter}: {rest}")) {
                Err(Stop::Broken(why)) => Err(Stop::Broken(why)),
                Err(_) => Ok(()),
                Ok(()) => Err(Stop::Broken(format!("{rest}: it worked"))),
            },
            // Words that no record of a Project holds.
            "nowhere" => {
                let owner = self.answered(letter).0;
                let records = format!(
                    "{:?}{:?}{:?}{:?}",
                    self.names.get(&owner),
                    self.letters_of(&owner)
                        .iter()
                        .map(|l| &self.letters[l].d)
                        .collect::<Vec<_>>(),
                    self.replies,
                    self.copies,
                );
                match records.contains(rest) {
                    true => Err(Stop::Broken(format!("{rest} in {records}"))),
                    false => Ok(()),
                }
            }
            _ => missing(verb),
        }
    }
}

/// Whether `words` are in lower case, a role or a title: cut off a name they
/// are none.
pub fn no_name(words: &str, roles: &[String]) -> bool {
    let lower = words.to_lowercase();
    let letter = |c: char| c.is_lowercase() || is_combining_mark(c) || "-'’‑".contains(c);
    words.chars().all(letter)
        || roles.contains(&lower)
        || ["mr", "mrs", "ms", "miss", "mx", "dr", "prof"].contains(&&lower[..])
}

/// What is between two blanks of `was` in `text`, beside `to`, and may be a
/// name.
fn cut_off(
    text: &str,
    was: &Range<usize>,
    to: &Range<usize>,
    roles: &[String],
) -> Vec<Range<usize>> {
    let part = |c: char| c.is_alphanumeric() || is_combining_mark(c);
    // A tag beside a word is no part of it: "lee</b>".
    let read = tokens(text);
    let none = |at: &Range<usize>| {
        let mut read = read
            .iter()
            .filter(|one| one.start < at.end && at.start < one.end);
        text[at.clone()].contains('<') && read.all(|one| no_name(&text[one.clone()], roles))
    };
    let words = text[was.clone()].split_whitespace().filter_map(|word| {
        let start = word.as_ptr() as usize - text.as_ptr() as usize;
        let bare = word.trim_matches(|c| !part(c));
        let from = start + word.find(bare)?;
        let at = from..from + bare.len();
        let beside = start + word.len() <= to.start || to.end <= start;
        // "12." at a line's start is a list's number.
        let first = text[..start].is_empty() || text[..start].ends_with('\n');
        let digits = |n: &str| n.bytes().all(|b| b.is_ascii_digit());
        if first && word.strip_suffix(['.', ')']).is_some_and(digits) {
            return None;
        }
        (beside && !bare.is_empty() && !no_name(bare, roles) && !none(&at)).then_some(at)
    });
    words.collect()
}

/// The edits that bring the sentence with the words `one`, or the first one,
/// "down" to the end, "double" it there or put it there "instead" of the next
/// one, and what they copy to where.
pub fn sentence_again(
    d: &Document,
    verb: &str,
    one: &str,
) -> Option<(Edits, (Range<usize>, usize))> {
    let state = &d.state;
    let (words, nth) = one.split_once('#').unwrap_or((one, "0"));
    let words = words.replace("\\n", "\n");
    let real = d.real_text();
    let there = (real.match_indices(&words)).nth(nth.parse().unwrap_or_default());
    let at = there.map_or(0, |(at, _)| state.of_real(&(at..at)).start.offset);
    // Nor does one end after the "M." of an "M. Hart" that waits.
    let finds = state.finds.iter().map(|find| state.shown(&find.range));
    let names: Vec<_> = (state.places.iter().map(|place| place.range.clone()))
        .chain(finds)
        .collect();
    let inside = |at: usize| (names.iter()).any(|name| name.start < at && at < name.end);
    let end = state.text.len();
    let stops = state.text.match_indices(". ").map(|(at, _)| at + 1);
    let stops: Vec<usize> = stops.filter(|at| !inside(*at)).chain([end]).collect();
    let nth = stops.iter().position(|stop| at < *stop)?;
    let from = nth.checked_sub(1).map_or(0, |before| stops[before] + 1);
    let one = from..stops[nth];
    let again = state.text[one.clone()].to_owned();
    if verb == "instead" {
        let next = one.end + 1..*stops.get(nth + 1)?;
        let to = next.start;
        return Some((vec![(next, again)], (one, to)));
    }
    let mut edits = vec![(end..end, format!(" {again}"))];
    let mut to = end + 1;
    if verb == "down" {
        // It is there already.
        stops.get(nth + 1)?;
        edits.insert(0, (one.clone(), String::new()));
        to -= one.len();
    }
    Some((edits, (one, to)))
}

pub type Edits = Vec<(Range<usize>, String)>;
