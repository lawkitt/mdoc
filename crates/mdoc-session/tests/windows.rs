//! Two windows, each over a Vault handle of its own, on the same letters and
//! answers, with random steps that seldom wait for each other: neither loses
//! what the user typed, shows another text than its document has, does
//! something else than the user saw, or lets out a name that nobody decided. `MDOC_WALK_COUNT` sequences (60) from
//! `MDOC_WALK_SEED` (0); a broken one is printed as its steps.
#[allow(dead_code)]
mod common;

use common::{Editor, Folder};
use mdoc_history::{Copied, EditorTransaction, HistoryChange, SourceEdit};
use mdoc_pii::{
    Category, Detection, Recognizer,
    rules::{self, Number, Place, PlaceId, Read, Refused, State, Way},
};
use mdoc_session::names::{Listed, list};
use mdoc_session::open::{
    Choice, Done, Followed, Is, Looked, Mention, OpenDocument, OpenReply, Reach, SelectionCheck,
    Spot, ToScan, Undone, Who, Whom, Why,
};
use mdoc_store::lists::Lists;
use mdoc_vault::{
    Acted, DocumentOrigin, NewDocument, NewProject, Owner, SharedFrom, SourceKind, Vault,
    VaultError,
};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    ops::Range,
    sync::atomic::{AtomicU64, Ordering},
};

const PEOPLE: [&str; 7] = [
    "Ann Lee",
    "Maya Hart",
    "Daniel Hart",
    "Lee",
    "Hart",
    "Boris Lane",
    "Анна Петрова",
];
const PHONE: &str = "+44 20 7946 0958";

struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((x ^ (x >> 31)) % n.max(1) as u64) as usize
    }

    fn of<'a, T>(&mut self, all: &'a [T]) -> Option<&'a T> {
        all.get(self.below(all.len()))
    }

    fn name(&mut self) -> &'static str {
        PEOPLE[self.below(PEOPLE.len())]
    }

    fn letter(&mut self) -> String {
        let (a, b, c) = (self.name(), self.name(), self.name());
        format!("{a} met {b}.\n\nCall {PHONE}.\n\n{c} paid.")
    }
}

struct Letter {
    id: String,
    open: OpenDocument,
    editor: Editor,
    /// What the user wrote, with no alias in it, now and at each state that
    /// the editor left.
    wrote: String,
    then: HashMap<u64, String>,
    /// A save that ended, and nobody told the document yet.
    late: Option<Acted<()>>,
    /// What the user saw when they last did something.
    seen: Option<Vec<Mention>>,
    /// A scan that runs, and what it will find.
    scan: Option<(ToScan, Vec<Detection>)>,
    /// What the user cut, and where it stood.
    cut: Option<(usize, String)>,
}

/// An action was refused for others, and the user sees no change.
const SPURIOUS: &str = "nothing changed elsewhere";

struct Answer {
    open: OpenReply,
    /// Whom it read, as stored when this window last read or wrote it.
    base: Vec<Read>,
}

struct Window {
    vault: Vault,
    letters: Vec<Letter>,
    answers: Vec<Answer>,
    looked: Looked,
}

/// The text of `state` up to `to`, in the words that stand in it.
fn words(state: &State, to: usize) -> String {
    let (mut words, mut last) = (String::new(), 0);
    for place in state.places.iter().filter(|place| place.range.end <= to) {
        words += &state.text[last..place.range.start];
        words += (place.words.as_deref()).unwrap_or(&state.text[place.range.clone()]);
        last = place.range.end;
    }
    words + &state.text[last..to]
}

fn conflict(why: &Why) -> bool {
    matches!(why, Why::Vault(VaultError::Changed | VaultError::Moved))
}

impl Letter {
    fn of(vault: &Vault, id: &str) -> Self {
        let open = OpenDocument::open(vault, id).expect("it opens");
        let editor = Editor::of(&open);
        Self {
            id: id.into(),
            wrote: words(open.state(), open.text().len()),
            then: HashMap::new(),
            open,
            editor,
            late: None,
            seen: None,
            scan: None,
            cut: None,
        }
    }

    /// Before the editor may leave the state it is in.
    fn leave(&mut self) {
        self.then.insert(self.editor.at, self.wrote.clone());
    }

    fn typed(&mut self, range: Range<usize>, new: &str) {
        self.leave();
        // An alias that is typed into goes whole.
        let whole = self.whole(range.clone());
        if self.open.text()[whole.clone()] != *new {
            let at = |at| words(self.open.state(), at).len();
            let there = at(whole.start)..at(whole.end);
            self.wrote.replace_range(there, new);
        }
        self.editor.typed(&mut self.open, range, new);
    }

    fn travel(&mut self, undo: bool) {
        self.leave();
        let to = match undo {
            true => self.editor.undo.last(),
            false => self.editor.redo.last(),
        };
        if let Some((at, _)) = to {
            self.wrote.clone_from(&self.then[at]);
        }
        self.editor.travel(&mut self.open, undo);
    }

    /// The window shows the document as others left it.
    fn read(&mut self, followed: &Followed) {
        self.editor.took(&mut self.open, followed);
        if followed.afresh {
            self.wrote = words(self.open.state(), self.open.text().len());
            self.then.clear();
        }
    }

    /// What the user did and what the window took over all the same. The user
    /// is told that others were faster only where that shows.
    fn took<T>(&mut self, done: Result<Done<T>, Undone>) -> Result<T, String> {
        match done {
            Ok(done) => {
                self.leave();
                self.editor.act(&mut self.open, &done.edits, done.step);
                Ok(done.answer)
            }
            Err(Undone { why, followed }) => {
                let was = self.seen.take();
                self.read(&followed);
                self.open.asks();
                let same = !followed.afresh && was == Some(self.open.mentions());
                match (&why, same) {
                    // It is another document now, with a scan of its own.
                    (Why::Refused(Refused::NeedsScan), _) if followed.afresh => {
                        Err("read anew".into())
                    }
                    (Why::Elsewhere, true) => Err(SPURIOUS.into()),
                    _ => Err(format!("{why:?}")),
                }
            }
        }
    }

    fn followed(&mut self, done: Result<Followed, Undone>) -> Result<(), Why> {
        let (followed, did) = match done {
            Ok(followed) => (followed, Ok(())),
            Err(undone) => (undone.followed, Err(undone.why)),
        };
        self.read(&followed);
        did
    }

    fn follow(&mut self, vault: &Vault) -> Result<(), Why> {
        let done = self.open.follow(vault);
        self.followed(done)
    }

    fn save(&mut self, vault: &Vault) -> Result<(), Why> {
        let done = self.open.save(vault);
        self.followed(done)
    }

    fn let_out(
        &mut self,
        vault: &Vault,
        way: &Way,
        part: Option<Range<usize>>,
    ) -> Result<String, String> {
        let done = self.open.let_out(vault, way, part);
        self.took(done)
    }

    /// False where the text is another by now.
    fn scanned(&mut self, scan: &ToScan, found: Vec<Detection>, looked: Looked) -> bool {
        let (lists, skip) = (Lists::default(), HashSet::new());
        let read = (self.open.look()).read(scan, found, looked, &lists, &skip);
        read.is_some_and(|read| self.open.take_scan(read))
    }

    /// Scans what of it needs it; the user looks through it where the scan
    /// doesn't.
    fn scan(&mut self, looked: Looked) {
        while let Some(scan) = self.open.to_scan() {
            let found = Window::detect(looked, &scan.text);
            assert!(self.scanned(&scan, found, looked));
            if looked == Looked::ForPatterns {
                break;
            }
        }
    }

    /// Some words, which stay where they were.
    fn cut_and_paste(&mut self, dice: &mut Dice) -> Option<String> {
        let at = some_part(dice, &self.editor.text)?;
        let words = self.editor.text[at.clone()].to_owned();
        self.typed(at.clone(), "");
        self.typed(at.start..at.start, &words);
        Some(words)
    }

    /// `range` of the text, with each alias it touches whole.
    fn whole(&self, range: Range<usize>) -> Range<usize> {
        let places = self.open.state().places.iter().map(|place| &place.range);
        let touched = places.filter(|at| at.start < range.end && range.start < at.end);
        touched.fold(range.clone(), |all, at| {
            all.start.min(at.start)..all.end.max(at.end)
        })
    }
}

impl Window {
    fn detect(looked: Looked, text: &str) -> Vec<Detection> {
        let people = (PEOPLE.iter()).map(|name| (*name, Category::Person));
        let people = people.filter(|_| looked == Looked::Through);
        let all = people.chain([(PHONE, Category::Phone)]);
        let found = all.flat_map(|(words, category)| {
            text.match_indices(words).map(move |(at, words)| Detection {
                range: at..at + words.len(),
                category,
                score: 1.,
                recognizer: Recognizer::Model,
            })
        });
        found.collect()
    }

    fn scan(&mut self, letter: usize) {
        self.letters[letter].scan(self.looked);
    }

    /// The names and numbers that stand in a letter and that nobody left as
    /// they are: all that a scan finds, or that are replaced elsewhere in it.
    /// Part of a longer word is none.
    fn names_in(&self, letter: usize) -> Vec<(Range<usize>, String)> {
        let state = self.letters[letter].open.state();
        let mut names = vec![PHONE.to_owned()];
        if self.looked == Looked::Through {
            names.extend(PEOPLE.map(str::to_owned));
        }
        names.extend(state.places.iter().filter_map(|place| place.words.clone()));
        let found = names.iter().flat_map(|name| {
            let there = state.text.match_indices(name.as_str());
            there.map(|(at, _)| (at..at + name.len(), name.clone()))
        });
        let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let found = found.filter(|(at, _)| {
            !word(state.text[..at.start].chars().next_back())
                && !word(state.text[at.end..].chars().next())
        });
        let within = |a: &Range<usize>, b: &Range<usize>| a.start < b.end && b.start < a.end;
        // The "7" of an alias.
        let alias = |at: &Range<usize>| state.places.iter().any(|place| within(&place.range, at));
        let found: Vec<_> = found.filter(|(at, _)| !alias(at)).collect();
        let longer = |at: &Range<usize>| {
            let mut found = found.iter();
            found.any(|(other, _)| other.len() > at.len() && within(other, at))
        };
        let left = |at: &Range<usize>| state.left.iter().any(|left| within(&left.range, at));
        let alone = found.iter().filter(|(at, _)| !longer(at) && !left(at));
        alone.cloned().collect()
    }

    /// A name at `there`, which left, that nobody answered for.
    fn leaks(&self, letter: usize, there: &Range<usize>) -> Option<String> {
        let mut names = self.names_in(letter).into_iter();
        let left = names.find(|(at, _)| there.start < at.end && at.start < there.end);
        left.map(|(_, words)| words)
    }

    fn check(&mut self, letter: usize) {
        self.scan(letter);
        if self.looked == Looked::ForPatterns {
            self.letters[letter].open.user_checked();
        }
    }
}

fn unless_spurious<T>(done: Result<T, String>) -> Result<(), String> {
    match done {
        Err(why) if why == SPURIOUS => Err(why),
        _ => Ok(()),
    }
}

fn boundary(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn some_range(dice: &mut Dice, text: &str) -> Range<usize> {
    let (a, b) = (dice.below(text.len() + 1), dice.below(text.len() + 1));
    boundary(text, a.min(b))..boundary(text, a.max(b))
}

/// A name in `text`, or a paragraph of it.
fn some_part(dice: &mut Dice, text: &str) -> Option<Range<usize>> {
    let mut parts: Vec<&str> = text.split("\n\n").filter(|part| !part.is_empty()).collect();
    parts.extend(
        PEOPLE
            .iter()
            .chain([&PHONE])
            .filter(|name| text.contains(**name)),
    );
    let part = dice.of(&parts)?;
    let at = text.find(part)?;
    Some(at..at + part.len())
}

fn owner_of(letter: &Letter) -> Owner {
    match letter.open.project() {
        Some(project) => Owner::Project(project.into()),
        None => Owner::Document(letter.id.clone()),
    }
}

/// Whom a new look at the stored letter would put where.
fn known_at(vault: &Vault, id: &str) -> Result<Vec<(Spot, Number)>, String> {
    let mut fresh = OpenDocument::open(vault, id).map_err(|e| format!("{e:?}"))?;
    fresh.asks();
    let mentions = fresh.mentions().into_iter();
    let known = mentions.filter_map(|one| match (one.is, one.who) {
        (Is::Asked(_), Who::Known(number)) => Some((one.at, number)),
        _ => None,
    });
    Ok(known.collect())
}

struct World {
    windows: Vec<Window>,
    projects: Vec<String>,
    /// The window and the letter that the user is in.
    at: (usize, usize),
    /// Forget as it was asked in a list of names, and not answered yet.
    asked: Option<(String, Number, Vec<Listed>)>,
    /// Where somebody was forgotten, in which document: no words come back.
    gone: BTreeSet<(String, PlaceId, Number)>,
    steps: Vec<String>,
    _folder: Folder,
}

impl World {
    fn new(dice: &mut Dice) -> Self {
        let folder = Folder::new();
        let looked = match dice.below(3) {
            0 => Looked::ForPatterns,
            _ => Looked::Through,
        };
        let window = || Window {
            vault: Vault::open(&folder.0, &[7; 32]).expect("a Vault"),
            letters: Vec::new(),
            answers: Vec::new(),
            looked,
        };
        let mut windows = vec![window(), window()];
        let vault = &windows[0].vault;
        let project = |name: &str| {
            let new = NewProject {
                name: name.into(),
                ..NewProject::default()
            };
            vault.create_project(new).expect("a Project").id
        };
        let projects = vec![project("Lease"), project("Sale")];
        let mut steps = vec![format!("{looked:?}")];
        let mut ids = Vec::new();
        for title in ["A", "B"] {
            let (place, markdown) = (dice.below(4), dice.letter());
            steps.push(format!("{title}@{place}: {markdown:?}"));
            let new = NewDocument {
                project: (place > 0).then(|| projects[usize::from(place == 3)].clone()),
                title: title.into(),
                source_kind: SourceKind::Markdown,
                origin: DocumentOrigin::Ordinary,
                markdown,
            };
            ids.push(vault.create_document(new).expect("a document").id);
        }
        for window in &mut windows {
            window.vault.refresh().expect("a Vault");
            let letters = ids.iter().map(|id| Letter::of(&window.vault, id));
            window.letters = letters.collect();
        }
        for letter in 0..2 {
            windows[0].check(letter);
            let Window { vault, letters, .. } = &mut windows[0];
            letters[letter].save(vault).expect("a save");
            windows[1].letters[letter] = Letter::of(&windows[1].vault, &ids[letter]);
        }
        Self {
            windows,
            projects,
            at: (0, 0),
            asked: None,
            gone: BTreeSet::new(),
            steps,
            _folder: folder,
        }
    }

    /// One step of the user in one window.
    fn step(&mut self, dice: &mut Dice) -> Result<(), String> {
        // The user stays where they are for a while.
        if dice.below(4) == 0 {
            self.at = (dice.below(2), dice.below(2));
        }
        let (at, one) = self.at;
        let verb = dice.below(40);
        self.steps.push(format!("{at}{one}:{verb}"));
        match verb {
            37 => return self.forget_and_bring_back(dice),
            38 => return self.ask_forget(dice),
            39 => return self.answer_forget(),
            _ => {}
        }
        let other = &self.windows[1 - at].vault;
        let known = match verb {
            0..=2 if !self.windows[at].letters[one].open.is_unsaved() => {
                known_at(other, &self.windows[at].letters[one].id)?
            }
            _ => Vec::new(),
        };
        let window = &mut self.windows[at];
        let Window {
            vault,
            letters,
            answers,
            looked,
        } = window;
        let looked = *looked;
        let letter = &mut letters[one];
        // The user typed on before the scan that finds a name, and then answers
        // for all of it: Undo goes back to where nobody had found it.
        let mut new = None;
        if verb == 36 {
            let (name, end) = (dice.name(), letter.editor.text.len());
            letter.typed(end..end, &format!("\n\n{name} came."));
            letter.typed(0..0, "So. ");
            letter.scan(looked);
            new = Some(name);
        }
        letter.open.asks();
        let mentions = letter.open.mentions();
        letter.seen = Some(mentions.clone());
        let asked: Vec<&Mention> = (mentions.iter())
            .filter(|one| matches!(one.is, Is::Asked(_)))
            .filter(|one| new.is_none_or(|name| one.words.as_deref() == Some(name)))
            .collect();
        let placed: Vec<&Mention> = (mentions.iter())
            .filter(|one| matches!(one.is, Is::Placed { .. }) && one.words.is_some())
            .collect();
        let choice = |at, dice: &mut Dice| Choice {
            at,
            reach: match dice.below(2) {
                0 => Reach::All,
                _ => Reach::This,
            },
        };
        let mut say = |what: String| {
            if let Some(last) = self.steps.last_mut() {
                *last = what;
            }
        };
        let name = format!("{at}{one}");
        match verb {
            0..=2 => {
                let done = match dice.of(&asked).filter(|_| verb == 2) {
                    Some(mention) => {
                        let choice = choice(mention.at, dice);
                        say(format!("{name}: replace {:?} {:?}", mention.words, choice));
                        let done = letter.open.replace(Some(vault), choice);
                        letter.took(done)
                    }
                    None => {
                        say(format!("{name}: replace all"));
                        let done = letter.open.replace_all(Some(vault), None);
                        letter.took(done).map(drop)
                    }
                };
                let did = done.is_ok();
                unless_spurious(done)?;
                if did {
                    let names = letter.open.names();
                    for one in letter.open.mentions() {
                        let was = known.iter().find(|(at, _)| *at == one.at);
                        if let (Some((_, number)), Who::Known(now)) = (was, &one.who)
                            && names.root(*number) != *now
                        {
                            return Err(format!("{:?} is {now}, not {number}", one.words));
                        }
                    }
                }
            }
            3 | 35 | 36 => {
                if let Some(mention) = dice.of(&asked) {
                    let (mut choice, no) = (choice(mention.at, dice), dice.below(2) == 0);
                    let undone = match verb {
                        36 => 1 + dice.below(4),
                        _ => 0,
                    };
                    if undone > 0 {
                        choice.reach = Reach::All;
                    }
                    let how = ["keep", "not a name"][usize::from(no)];
                    let words = &mention.words;
                    say(format!("{name}: {how} {words:?} {choice:?}, undo {undone}"));
                    let done = letter.open.leave(Some(vault), choice, no);
                    let done = letter.took(done);
                    unless_spurious(done)?;
                    // The name once more, found by a scan after some typing.
                    if let Some(name) = new.filter(|_| dice.below(2) == 0) {
                        say(format!(
                            "{name}: {how} {words:?} {choice:?}, again, undo {undone}"
                        ));
                        letter.typed(0..0, &format!("{name} called.\n\n"));
                        let end = letter.editor.text.len();
                        letter.typed(end..end, " Yes.");
                        letter.scan(looked);
                    }
                    for _ in 0..undone {
                        letter.travel(true);
                    }
                }
            }
            4 => {
                if let Some(mention) = dice.of(&placed) {
                    let choice = choice(mention.at, dice);
                    let label = ["BUYER", "TENANT", "HART"][dice.below(3)];
                    say(format!("{name}: rename {:?} {label}", mention.words));
                    let done = letter.open.rename(Some(vault), choice, label);
                    unless_spurious(letter.took(done))?;
                }
            }
            5 => {
                if let (Some(a), Some(b)) = (dice.of(&placed), dice.of(&placed)) {
                    let choice = choice(a.at, dice);
                    say(format!("{name}: {:?} is {:?} {choice:?}", a.words, b.words));
                    let done = letter
                        .open
                        .same_as(Some(vault), &[choice], Whom::At(b.at), &[]);
                    unless_spurious(letter.took(done))?;
                }
            }
            6 => {
                if let Some(mention) = dice.of(&placed) {
                    let choice = choice(mention.at, dice);
                    say(format!("{name}: new {:?}", mention.words));
                    let done = letter.open.new_alias(Some(vault), choice, None);
                    unless_spurious(letter.took(done))?;
                }
            }
            7 | 8 => {
                say(format!("{name}: {}", ["undo", "redo"][verb - 7]));
                letter.travel(verb == 7);
            }
            9..=11 => {
                let text = letter.editor.text.clone();
                let (range, new) = match dice.below(3) {
                    0 => (text.len()..text.len(), format!(" {} left.", dice.name())),
                    1 => {
                        let at = boundary(&text, dice.below(text.len() + 1));
                        (at..at, "7 ".into())
                    }
                    _ => {
                        let mut range = some_range(dice, &text);
                        range.end = boundary(&text, range.end.min(range.start + 9));
                        (range, String::new())
                    }
                };
                say(format!("{name}: type {range:?} {new:?}"));
                letter.typed(range, &new);
            }
            // Cut, and put back where it was.
            12 => {
                let words = letter.cut_and_paste(dice);
                say(format!("{name}: cut and paste {words:?}"));
            }
            13 => {
                say(format!("{name}: save"));
                match letter.save(vault) {
                    Err(why) if !conflict(&why) => return Err(format!("{why:?}")),
                    _ => {}
                }
            }
            14 => {
                say(format!("{name}: follow"));
                let unsaved = letter.open.is_unsaved();
                match letter.follow(vault) {
                    Ok(()) => {}
                    Err(why) if unsaved && conflict(&why) => {}
                    Err(why) => return Err(format!("{why:?}")),
                }
            }
            // A save in the background, and what it learned later.
            15 => {
                say(format!("{name}: save late"));
                if let Some(save) = letter.open.to_save()
                    && let Ok(Some(acted)) = save.write(vault)
                {
                    letter.late = Some(acted);
                }
            }
            16 => {
                if let Some(acted) = letter.late.take() {
                    say(format!("{name}: the late save ends"));
                    let current = letter.follow(vault).is_ok();
                    let was = format!("{:?}", letter.open.names());
                    let followed = letter.open.saved(acted);
                    letter.read(&followed);
                    if current && format!("{:?}", letter.open.names()) != was {
                        return Err("a save that was late brings older names back".into());
                    }
                }
            }
            17 => {
                // The apps store all that is open before it.
                say(format!("{name}: forget"));
                for letter in letters.iter_mut() {
                    if letter.save(vault).is_err() || letter.follow(vault).is_err() {
                        return Ok(());
                    }
                }
                let letter = &letters[one];
                let numbers: BTreeSet<Number> = (letter.open.names().iter())
                    .map(|(number, _)| number)
                    .collect();
                let numbers: Vec<Number> = numbers.into_iter().collect();
                if let Some(number) = dice.of(&numbers) {
                    say(format!("{name}: forget {number}"));
                    let gone = vault.forget(&owner_of(letter), *number, None);
                    gone.map_err(|e| format!("{e:?}"))?;
                    self.note_gone();
                }
            }
            18 => {
                let to = match dice.below(3) {
                    2 => None,
                    project => Some(self.projects[project].clone()),
                };
                say(format!("{name}: move to {to:?}"));
                let done = letter.open.file(vault, to.as_deref());
                unless_spurious(letter.took(done))?;
            }
            19 | 20 => {
                let text = letter.editor.text.clone();
                let part = some_range(dice, &text);
                say(format!("{name}: copy {part:?}"));
                let there = letter.whole(part.clone());
                match letter.let_out(vault, &Way::ByHand, Some(part)) {
                    Ok(copy) if copy == text[there.clone()] => {}
                    copy => return Err(format!("{:?} is copied as {copy:?}", &text[there])),
                }
            }
            21 | 22 => {
                window.check(one);
                let letter = &mut window.letters[one];
                let shown = letter.editor.text.clone();
                let part = (verb == 22).then(|| some_range(dice, &shown));
                say(format!("{name}: copy {part:?} for AI"));
                let there = letter.whole(part.clone().unwrap_or(0..shown.len()));
                match letter.let_out(&window.vault, &Way::CopyForAi, part) {
                    Ok(text) if text != shown[there.clone()] => {
                        return Err(format!("{text:?} left"));
                    }
                    Ok(text) => {
                        if let Some(words) = window.leaks(one, &there) {
                            return Err(format!("{words:?} left in {text:?}"));
                        }
                        let Window { vault, letters, .. } = window;
                        let letter = &letters[one];
                        let from = SharedFrom::Document(letter.id.clone());
                        let answer = vault.receive_reply(&from, "R".into(), None, &text);
                        let (reply, _) = answer.map_err(|e| format!("{e:?}"))?;
                        for window in &mut self.windows {
                            let open = OpenReply::open(&window.vault, &reply.id);
                            let open = open.map_err(|e| format!("{e:?}"))?;
                            let base = reply.names.clone();
                            window.answers.push(Answer { open, base });
                        }
                    }
                    Err(why) if why.contains("NeedsScan") => return Err(why),
                    why => unless_spurious(why)?,
                }
            }
            // In the list of names.
            23 | 24 => {
                let names: Vec<_> = (letter.open.names().iter())
                    .filter(|(_, name)| verb == 23 || name.into.is_some())
                    .map(|(number, _)| number)
                    .collect();
                let (one, to) = (dice.of(&names).copied(), dice.of(&names).copied());
                let (what, new) = (dice.below(3), dice.name());
                say(format!(
                    "{name}: names {verb} {what} {one:?} {to:?} {new:?}"
                ));
                let done = letter.open.act_on_names(vault, |project| match (one, to) {
                    (Some(one), _) if verb == 24 => project.separate(one),
                    (Some(one), Some(to)) if what == 0 => project.combine(one, to),
                    (Some(one), _) if what == 1 => project.rename(one, "GUEST"),
                    _ => project.add_name(Category::Person, new).map(drop),
                });
                unless_spurious(letter.took(done))?;
            }
            27 => {
                say(format!("{name}: scan"));
                window.scan(one);
            }
            28 => match letter.scan.take() {
                Some((scan, found)) => {
                    say(format!("{name}: the scan ends"));
                    letter.scanned(&scan, found, looked);
                }
                None => {
                    say(format!("{name}: a scan starts"));
                    letter.scan = letter.open.to_scan().map(|scan| {
                        let found = Window::detect(looked, &scan.text);
                        (scan, found)
                    });
                }
            },
            29 => {
                letter.typed(0..0, "Oh. ");
                let scan = letter.open.to_scan();
                let words = letter.cut_and_paste(dice);
                say(format!("{name}: type, cut and paste {words:?} in a scan"));
                if let Some(scan) = scan {
                    let found = Window::detect(looked, &scan.text);
                    letter.scanned(&scan, found, looked);
                }
            }
            30 => {
                letter.typed(0..0, "So. ");
                say(format!("{name}: type, replace all, scan, undo"));
                letter.open.asks();
                letter.seen = Some(letter.open.mentions());
                let done = letter.open.replace_all(Some(vault), None);
                let step = done.as_ref().is_ok_and(|done| done.step);
                unless_spurious(letter.took(done))?;
                window.scan(one);
                if step {
                    window.letters[one].travel(true);
                }
            }
            31 | 32 => match letter.cut.take() {
                Some((at, cut)) => {
                    let text = &letter.editor.text;
                    let at = boundary(text, at.min(text.len()));
                    say(format!("{name}: paste {cut:?} at {at}"));
                    letter.typed(at..at, &cut);
                }
                None => {
                    let text = letter.editor.text.clone();
                    if let Some(at) = some_part(dice, &text) {
                        // As the clipboard has it, an alias is only text.
                        say(format!("{name}: cut {:?}", &text[at.clone()]));
                        letter.cut = Some((at.start, text[at.clone()].to_owned()));
                        letter.typed(at, "");
                    }
                }
            },
            // Another program has a paragraph of it.
            33 | 34 => {
                let text = words(letter.open.state(), letter.open.text().len());
                let parts: Vec<&str> = text.split("\n\n").filter(|part| !part.is_empty()).collect();
                if let Some(part) = dice.of(&parts) {
                    let end = letter.editor.text.len();
                    let (at, new) = match dice.below(2) {
                        0 => (0, format!("{part}\n\n")),
                        _ => (end, format!("\n\n{part}")),
                    };
                    say(format!("{name}: a second time, at {at}: {new:?}"));
                    letter.typed(at..at, &new);
                }
            }
            _ => {
                let at = dice.below(answers.len());
                if let Some(Answer { open, base }) = answers.get_mut(at) {
                    let marks = open.restored();
                    let marks: Vec<_> = marks.restored.iter().chain(&marks.unresolved).collect();
                    let mark = dice.of(&marks).map(|mark| mark.range().start);
                    let alias = mark.and_then(|mark| open.alias_at(mark));
                    let who = dice
                        .of(&open.choices(&alias.clone().unwrap_or_default()))
                        .map(|(number, _)| *number);
                    say(format!("{name}: in answer {at}, {alias:?} is {who:?}"));
                    let (Some(alias), Some(who)) = (alias, who) else {
                        return Ok(());
                    };
                    let id = open.id().to_owned();
                    let read = || vault.reply(&id).map(|reply| reply.names);
                    let Ok(there) = read() else {
                        return Ok(());
                    };
                    // Said in the other window, and not seen here.
                    let unseen = there.iter().any(|one| !base.contains(one));
                    if open.tell(vault, alias, who).is_ok() && unseen {
                        return Err(format!("{there:?} is written over"));
                    }
                    *base = read().map_err(|e| format!("{e:?}"))?;
                }
            }
        }
        Ok(())
    }

    /// The places of both documents, as they are stored.
    fn stored(&self) -> impl Iterator<Item = (String, Place)> {
        let Window { vault, letters, .. } = &self.windows[0];
        letters.iter().flat_map(|letter| {
            let stored = vault.document(&letter.id).expect("the document");
            let places = stored.open().state.places.into_iter();
            places.map(|place| (letter.id.clone(), place))
        })
    }

    fn note_gone(&mut self) {
        let bare = self.stored().filter(|(_, place)| place.words.is_none());
        let bare: Vec<_> = bare.map(|(id, one)| (id, one.id, one.number)).collect();
        self.gone.extend(bare);
    }

    /// While the user types in the other window, somebody of both letters is
    /// forgotten here, and comes back with one that was elsewhere meanwhile.
    fn forget_and_bring_back(&mut self, dice: &mut Dice) -> Result<(), String> {
        let (at, one) = self.at;
        let Window { vault, letters, .. } = &mut self.windows[at];
        for letter in letters {
            if letter.save(vault).is_err() || letter.follow(vault).is_err() {
                return Ok(());
            }
        }
        let vault = &self.windows[at].vault;
        let Some(project) = self.windows[at].letters[one].open.project() else {
            return Ok(());
        };
        let (project, owner) = (project.to_owned(), Owner::Project(project.to_owned()));
        let of = |id: &str| -> BTreeSet<Number> {
            let places = self.stored().filter(|(there, _)| there == id);
            (places.filter(|(_, place)| place.words.is_some()))
                .map(|(_, place)| place.number)
                .collect()
        };
        let ids: Vec<String> = (self.windows[at].letters.iter())
            .map(|letter| letter.id.clone())
            .collect();
        let (here, away) = (ids[one].clone(), ids[1 - one].clone());
        let both: Vec<Number> = of(&here).intersection(&of(&away)).copied().collect();
        let Some(number) = dice.of(&both).copied() else {
            return Ok(());
        };
        let there = vault.document(&away).expect("the document").project;
        if there.as_ref() != Some(&project) {
            return Ok(());
        }
        let other = &mut self.windows[1 - at];
        let _ = other.letters[one].follow(&other.vault);
        other.letters[one].typed(0..0, "So. ");
        self.steps
            .push(format!("{at}{one}: {number} is forgotten and comes back"));
        let vault = &self.windows[at].vault;
        let failed = |e: VaultError| format!("{e:?}");
        vault.file_document(&away, None, None).map_err(failed)?;
        vault.forget(&owner, number, None).map_err(failed)?;
        self.note_gone();
        let vault = &self.windows[at].vault;
        (vault.file_document(&away, None, Some(&project))).map_err(failed)?;
        Ok(())
    }

    /// A list of names asks whether to forget one of them.
    fn ask_forget(&mut self, dice: &mut Dice) -> Result<(), String> {
        let (at, one) = self.at;
        let vault = &self.windows[at].vault;
        let Some(project) = self.windows[at].letters[one].open.project() else {
            return Ok(());
        };
        let owner = Owner::Project(project.to_owned());
        let mut known = vault.known(&owner).map_err(|e| format!("{e:?}"))?;
        let mut names = list(&mut known);
        if let Some(number) = dice.of(&names).map(|name| name.number) {
            let group = known.names().group(number);
            names.retain(|name| group.contains(&name.number));
            self.steps
                .push(format!("{at}{one}: asks to forget {number}"));
            self.asked = Some((project.to_owned(), number, names));
            if dice.below(2) == 0 {
                return self.correct(&group, dice);
            }
        }
        Ok(())
    }

    /// The user of the other window corrects the words of one of `group`: the
    /// next word is the name's too.
    fn correct(&mut self, group: &[Number], dice: &mut Dice) -> Result<(), String> {
        let (at, one) = self.at;
        let Window { vault, letters, .. } = &mut self.windows[1 - at];
        let letter = &mut letters[one];
        if letter.follow(vault).is_err() {
            return Ok(());
        }
        letter.open.asks();
        letter.seen = Some(letter.open.mentions());
        let mentions = letter.open.mentions().into_iter();
        let theirs: Vec<Mention> = mentions
            .filter(|one| matches!(one.is, Is::Placed { .. }) && one.words.is_some())
            .filter(|one| matches!(one.who, Who::Known(number) if group.contains(&number)))
            .collect();
        let Some(mention) = dice.of(&theirs) else {
            return Ok(());
        };
        let state = letter.open.state();
        let start = words(state, mention.range.start).len();
        let end = start + mention.words.as_ref().map_or(0, String::len);
        let text = words(state, state.text.len());
        let next = text[end..].strip_prefix(' ').and_then(|rest| {
            let word = rest.split(|c: char| !c.is_alphanumeric()).next()?;
            (!word.is_empty()).then(|| end + 1 + word.len())
        });
        let Some(end) = next else {
            return Ok(());
        };
        (self.steps).push(format!("the other corrects it to {:?}", &text[start..end]));
        let done = letter.open.fix_words(Some(vault), mention.at, start..end);
        unless_spurious(letter.took(done))
    }

    /// It forgets only those that it asked about, in the words it showed.
    fn answer_forget(&mut self) -> Result<(), String> {
        let Some((project, number, shown)) = self.asked.take() else {
            return Ok(());
        };
        let owner = Owner::Project(project.clone());
        let words = |world: &Self| -> BTreeSet<String> {
            let vault = &world.windows[0].vault;
            let of = |id: &str| vault.document(id).expect("the document").project;
            (world.stored())
                .filter(|(id, place)| {
                    of(id).as_ref() == Some(&project)
                        && shown.iter().any(|name| name.number == place.number)
                })
                .filter_map(|(_, place)| place.words)
                .collect()
        };
        let there = words(self);
        let vault = &self.windows[self.at.0].vault;
        let did = mdoc_session::names::forget(vault, &project, number, &shown);
        self.steps
            .push(format!("forgets {number}: {}", did.is_ok()));
        match did {
            Ok(_) => {
                let shown = shown.iter().flat_map(|name| &name.words);
                let shown: BTreeSet<String> = shown.cloned().collect();
                if let Some(new) = there.difference(&shown).next() {
                    return Err(format!("{new:?} is forgotten, and nobody saw it"));
                }
                if vault
                    .known(&owner)
                    .is_ok_and(|known| known.names().get(number).is_some())
                {
                    return Err(format!("{number} is not forgotten"));
                }
                self.note_gone();
                Ok(())
            }
            Err(VaultError::Changed) => Ok(()),
            Err(why) => Err(format!("{why:?}")),
        }
    }

    /// What holds after each step.
    fn holds(&mut self) -> Result<(), String> {
        if !self.gone.is_empty() {
            for (id, place) in self.stored() {
                let forgotten = self.gone.contains(&(id, place.id, place.number));
                if forgotten && place.words.is_some() {
                    return Err(format!("{:?} was forgotten, and is back", place.words));
                }
            }
        }
        for (at, window) in self.windows.iter().enumerate() {
            for (one, letter) in window.letters.iter().enumerate() {
                let (editor, open) = (&letter.editor.text, letter.open.text());
                if editor != open {
                    return Err(format!("{at}{one} shows {editor:?}, and has {open:?}"));
                }
                let has = words(letter.open.state(), open.len());
                if letter.wrote != has {
                    return Err(format!("{at}{one} has {has:?}, not {:?}", letter.wrote));
                }
            }
        }
        Ok(())
    }

    /// Nothing leaves that somebody has to decide. Then each window follows,
    /// and stores what it has.
    fn end(&mut self) -> Result<(), String> {
        for (at, window) in self.windows.iter_mut().enumerate() {
            for one in 0..2 {
                window.check(one);
                let Window { vault, letters, .. } = &mut *window;
                // All that it asks about, so that the rest can leave.
                let done = letters[one].open.replace_all(Some(vault), None);
                let _ = letters[one].took(done);
                if let Ok(text) = letters[one].let_out(vault, &Way::CopyForAi, None)
                    && let Some(words) = window.leaks(one, &(0..text.len()))
                {
                    return Err(format!("{at}{one}: {words:?} left in {text:?}"));
                }
            }
        }
        for Window { vault, letters, .. } in &mut self.windows {
            for letter in letters {
                let unsaved = letter.open.is_unsaved();
                match letter.follow(vault) {
                    Ok(()) => letter
                        .save(vault)
                        .map_err(|e| format!("it follows, and can't be saved: {e:?}"))?,
                    Err(why) if unsaved && conflict(&why) => {}
                    Err(why) => return Err(format!("it can't follow: {why:?}")),
                }
            }
        }
        self.holds()
    }
}

fn walk(seed: u64) -> Result<(), String> {
    let mut dice = Dice(seed);
    let mut world = World::new(&mut dice);
    let steps = 8 + dice.below(24);
    for at in 0..=steps {
        let played = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match at == steps {
            true => world.end(),
            false => world.step(&mut dice).and_then(|()| world.holds()),
        }));
        played
            .unwrap_or_else(|_| Err("it panicked".into()))
            .map_err(|why| format!("{seed}: {why}\n    {}", world.steps.join(" / ")))?;
    }
    Ok(())
}

#[test]
fn two_windows_lose_nothing_and_do_what_the_user_saw() {
    mdoc_vault::skip_disk_sync();
    let number = |name: &str, or: u64| {
        let set = std::env::var(name).ok();
        set.and_then(|set| set.parse().ok()).unwrap_or(or)
    };
    let from = number("MDOC_WALK_SEED", 0);
    let next = AtomicU64::new(from);
    let to = from + number("MDOC_WALK_COUNT", 60);
    let play = || {
        let seeds = std::iter::from_fn(|| Some(next.fetch_add(1, Ordering::Relaxed)));
        let seeds = seeds.take_while(|seed| *seed < to);
        let played = |seed| {
            let played = std::panic::catch_unwind(|| walk(seed));
            played.unwrap_or_else(|_| Err(format!("{seed}: it panicked at its start")))
        };
        let broken = seeds.filter_map(|seed| played(seed).err());
        broken.collect::<Vec<_>>()
    };
    let broken: Vec<String> = std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..4).map(|_| scope.spawn(play)).collect();
        let ended = jobs.into_iter().map(|job| job.join().expect("a walk"));
        ended.flatten().collect()
    });
    let count = broken.len();
    let some = &broken[..count.min(number("MDOC_WALK_SHOWN", 12) as usize)];
    assert!(broken.is_empty(), "{count} broken\n{}", some.join("\n"));
}

/// A Vault with one Unfiled document that says `text`, open and scanned.
fn letter(folder: &Folder, text: &str) -> (Window, String) {
    let window = Window {
        vault: Vault::open(&folder.0, &[7; 32]).expect("a Vault"),
        letters: Vec::new(),
        answers: Vec::new(),
        looked: Looked::Through,
    };
    let new = NewDocument {
        project: None,
        title: "A".into(),
        source_kind: SourceKind::Markdown,
        origin: DocumentOrigin::Ordinary,
        markdown: text.into(),
    };
    let id = window.vault.create_document(new).expect("a document").id;
    (window, id)
}

fn opened(window: &mut Window, id: &str) {
    window.letters = vec![Letter::of(&window.vault, id)];
    window.check(0);
}

/// What a letter that needs no scan asks about.
fn asked(window: &mut Window) -> Vec<String> {
    let open = &mut window.letters[0].open;
    assert!(!open.needs_scan());
    let asked = open.asks().iter().map(|one| one.words.clone());
    asked.collect()
}

fn choice(letter: &Letter, words: &str) -> Choice {
    let mentions = letter.open.mentions().into_iter();
    let mut at = mentions.filter(|one| one.words.as_deref() == Some(words));
    Choice {
        at: at.next().expect("a mention").at,
        reach: Reach::This,
    }
}

#[test]
fn a_mention_given_to_a_combined_person_has_the_name_it_was_given() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Ann Lee met Maya Hart. Boris Lane paid.");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    for words in ["Ann Lee", "Maya Hart"] {
        letter.open.asks();
        let done = letter.open.replace(Some(vault), choice(letter, words));
        letter.took(done).expect("a name");
    }
    let (ann, maya) = (choice(letter, "Ann Lee"), choice(letter, "Maya Hart"));
    let all = Choice {
        reach: Reach::All,
        ..maya
    };
    let done = letter
        .open
        .same_as(Some(vault), &[all], Whom::At(ann.at), &[]);
    letter.took(done).expect("one person");
    letter.open.asks();
    let (boris, maya) = (choice(letter, "Boris Lane"), choice(letter, "Maya Hart"));
    let done = letter
        .open
        .same_as(Some(vault), &[boris], Whom::At(maya.at), &[]);
    letter.took(done).expect("the same person");
    let number = |letter: &Letter, words: &str| {
        let mut places = letter.open.state().places.iter();
        let place = places.find(|place| place.words.as_deref() == Some(words));
        place.expect("a place").number
    };
    assert_eq!(number(letter, "Boris Lane"), number(letter, "Maya Hart"));
}

/// #1973: a firm and two people selected together stay three, also where none
/// of them has a number yet.
#[test]
fn names_of_two_categories_are_not_made_one() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, &format!("Ann Lee met Maya Hart. Call {PHONE}."));
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    letter.open.asks();
    let all = |letter: &Letter, words| Choice {
        reach: Reach::All,
        ..choice(letter, words)
    };
    let from = ["Ann Lee", PHONE].map(|words| all(letter, words));
    let maya = choice(letter, "Maya Hart").at;
    let done = letter.open.same_as(Some(vault), &from, Whom::At(maya), &[]);
    let why = done.expect_err("a phone number is nobody").why;
    assert!(matches!(why, Why::Refused(Refused::NotTwoAlike)), "{why:?}");
    assert!(letter.open.state().places.is_empty());
    // Nor is one that was kept.
    let done = letter.open.leave(Some(vault), from[1], false);
    letter.took(done).expect("kept");
    letter.open.asks();
    let from = ["Ann Lee", PHONE].map(|words| all(letter, words));
    let maya = choice(letter, "Maya Hart").at;
    let done = letter.open.same_as(Some(vault), &from, Whom::At(maya), &[]);
    let why = done.expect_err("nor is a kept one").why;
    assert!(matches!(why, Why::Refused(Refused::NotTwoAlike)), "{why:?}");
    assert!(letter.open.state().places.is_empty());
    // One place alone may be anybody's.
    let one = choice(letter, PHONE);
    let done = letter
        .open
        .same_as(Some(vault), &[one], Whom::At(maya), &[]);
    letter.took(done).expect("her name there");
}

/// A name that stands only in other documents is who the list showed, or
/// nobody: another window may have combined it since.
#[test]
fn a_name_combined_in_another_window_is_not_who_was_chosen() {
    let folder = Folder::new();
    let (vault, project, [letter, _]) = two_letters(&folder);
    let owner = Owner::Project(project);
    let add = |words| {
        let add = |p: &mut rules::Project<'_>| p.add_name(Category::Person, words);
        vault.act_on_names(&owner, None, add).expect("a name").0
    };
    let (daniel, miriam) = (add("Daniel Okafor"), add("Miriam Reed"));
    let mut open = OpenDocument::open(&vault, &letter).expect("opens");
    let end = open.text().len();
    let danno = "Danno";
    let all = |open: &mut OpenDocument| {
        open.asks();
        let mentions = open.mentions();
        let one = mentions
            .iter()
            .find(|one| one.words.as_deref() == Some(danno));
        Choice {
            at: one.expect("asked about").at,
            reach: Reach::All,
        }
    };
    let done = open.act(Some(&vault), |p, d| {
        p.edit(d, end..end, " Danno called.")?;
        let at = d.state.text.find(danno).ok_or(Refused::Missing)?;
        p.point(d, at.into()..(at + danno.len()).into(), Category::Person);
        Ok(())
    });
    done.expect("pointed at");
    let from = all(&mut open);
    let combine = |p: &mut rules::Project<'_>| p.combine(daniel, miriam);
    vault
        .act_on_names(&owner, None, combine)
        .expect("one person");
    let done = open.same_as(Some(&vault), &[from], Whom::Name(daniel), &[]);
    let why = done.expect_err("she was not chosen").why;
    assert!(matches!(why, Why::Refused(Refused::Missing)), "{why:?}");
    // Now the list shows her.
    let from = all(&mut open);
    let done = open.same_as(Some(&vault), &[from], Whom::Name(miriam), &[]);
    assert_eq!(done.expect("Miriam Reed").answer, miriam);
}

/// Two known by full names stay two: the places of this letter go to the one
/// chosen in one step, but for the one that no alias can replace. A link of
/// the names makes them one.
#[test]
fn two_known_by_full_names_stay_two() {
    let folder = Folder::new();
    let (vault, project, [letter, other]) = two_letters(&folder);
    let owner = Owner::Project(project);
    let add = |p: &mut rules::Project<'_>| p.add_name(Category::Person, "Miriam Reed");
    let miriam = vault.act_on_names(&owner, None, add).expect("a name").0;
    let mut letter = Letter::of(&vault, &letter);
    let end = letter.open.text().len();
    let again = " Ann Lee paid. The **old A**nn Lee left.";
    letter.typed(end..end, again);
    letter.scan(Looked::Through);
    letter.open.asks();
    let ann = Choice {
        reach: Reach::All,
        ..choice(&letter, "Ann Lee")
    };
    let before = letter.open.real_text();
    let done = (letter.open).same_as(Some(&vault), &[ann], Whom::Name(miriam), &[]);
    letter.took(done).expect("her places");
    let of = |letter: &Letter| {
        let places = letter.open.state().places.iter();
        places.filter(|place| place.number == miriam).count()
    };
    assert_eq!(of(&letter), 2);
    assert_eq!(letter.open.real_text(), before);
    let combined = |letter: &Letter| {
        let mut names = letter.open.names().iter();
        names.any(|(_, name)| name.into.is_some())
    };
    assert!(!combined(&letter));
    let there = OpenDocument::open(&vault, &other).expect("opens");
    assert!((there.state().places.iter()).all(|place| place.number != miriam));
    letter.travel(true);
    assert_eq!(of(&letter), 0);

    letter.open.asks();
    let done = (letter.open).link(Some(&vault), &[ann], Whom::Name(miriam));
    letter.took(done).expect("one person");
    assert!(combined(&letter));
}

/// Another window made "Sam" Daniel Reed meanwhile, whose full name this one
/// has not read, or took him from Sam again, whom this one still shows with it:
/// he and Ann Lee stay two.
#[test]
fn a_full_name_that_another_window_gave_or_took_counts() {
    for gave in [true, false] {
        let folder = Folder::new();
        let (vault, project, [letter, _]) = two_letters(&folder);
        let owner = Owner::Project(project);
        let add = |words| {
            let add = |p: &mut rules::Project<'_>| p.add_name(Category::Person, words);
            vault.act_on_names(&owner, None, add).expect("a name").0
        };
        let (sam, daniel) = (add("Sam"), add("Daniel Reed"));
        let combine = || {
            let combine = |p: &mut rules::Project<'_>| p.combine(daniel, sam);
            vault.act_on_names(&owner, None, combine).expect("one");
        };
        if !gave {
            combine();
        }
        let mut letter = Letter::of(&vault, &letter);
        letter.open.asks();
        if gave {
            combine();
        } else {
            let separate = |p: &mut rules::Project<'_>| p.separate(daniel);
            vault.act_on_names(&owner, None, separate).expect("two");
        }
        let ann = Choice {
            reach: Reach::All,
            ..choice(&letter, "Ann Lee")
        };
        let done = (letter.open).same_as(Some(&vault), &[ann], Whom::Name(sam), &[]);
        letter.took(done).expect("his place");
        let names = letter.open.names().iter();
        let combined = names.filter(|(_, name)| name.into.is_some()).count();
        assert_eq!(combined, usize::from(gave));
    }
}

/// Maya Hart waits for an answer in this letter: Ann Lee's places here are
/// hers, and Ann Lee is no Maya Hart in the other letter.
#[test]
fn somebody_new_with_a_full_name_stays_two() {
    let folder = Folder::new();
    let (vault, _, [letter, _]) = two_letters(&folder);
    let mut letter = Letter::of(&vault, &letter);
    letter.scan(Looked::Through);
    letter.open.asks();
    let ann = Choice {
        reach: Reach::All,
        ..choice(&letter, "Ann Lee")
    };
    let maya = choice(&letter, "Maya Hart").at;
    let done = (letter.open).same_as(Some(&vault), &[ann], Whom::At(maya), &[]);
    letter.took(done).expect("her place");
    assert!((letter.open.names().iter()).all(|(_, name)| name.into.is_none()));
}

/// "Lee" was replaced, and the user then pointed at all of "Ann Lee": that is
/// her full name already, and all of it is given away.
#[test]
fn a_full_name_that_is_only_pointed_at_counts() {
    let folder = Folder::new();
    let (vault, project, [_, letter]) = two_letters(&folder);
    let owner = Owner::Project(project);
    let add = |words| {
        let add = |p: &mut rules::Project<'_>| p.add_name(Category::Person, words);
        vault.act_on_names(&owner, None, add).expect("a name").0
    };
    let (danno, miriam) = (add("Danno"), add("Miriam Reed"));
    let mut letter = Letter::of(&vault, &letter);
    let act = |letter: &mut Letter, act: &dyn Fn(&mut rules::Project<'_>, &mut rules::Document)| {
        let done = letter.open.act(Some(&vault), |p, d| {
            act(p, d);
            Ok(())
        });
        letter.took(done).expect("done");
    };
    act(&mut letter, &|p, d| {
        let end = d.state.text.len();
        p.edit(d, end..end, " Jon Danno left.").expect("typed");
        let at = d.state.text.find("Danno").expect("there");
        let his = at..at + 5;
        p.assign(d, std::slice::from_ref(&his), danno).expect("his");
        let at = d.state.text.find("Jon").expect("there");
        let end = d.state.text.find(" left").expect("there");
        p.point(d, at.into()..end.into(), Category::Person);
    });
    letter.open.asks();
    let whole = Choice {
        reach: Reach::All,
        ..choice(&letter, "Jon Danno")
    };
    let done = (letter.open).same_as(Some(&vault), &[whole], Whom::Name(miriam), &[]);
    letter.took(done).expect("her place");
    assert!((letter.open.names().iter()).all(|(_, name)| name.into.is_none()));
    let text = letter.open.text();
    assert!(!text.contains("Jon"), "{text}");
}

/// Where no alias can stand, the user is not told of one.
#[test]
fn a_rename_of_one_place_says_that_no_alias_fits_there() {
    let folder = Folder::new();
    let text = "The **old A**nn Lee pays.";
    let (mut window, id) = letter(&folder, text);
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    let at = text.find("A**nn").expect("the words");
    let done = (letter.open).point(Some(vault), at..at + "A**nn Lee".len(), Category::Person);
    letter.took(done).expect("asked about");
    letter.open.asks();
    let cut = choice(letter, "A**nn");
    let says = letter.open.renamed(vault, cut, "Buyer");
    let does = letter.open.rename(Some(vault), cut, "Buyer");
    let does = does.expect_err("no alias fits").why;
    let says = says.expect_err("so none is promised");
    assert_eq!(format!("{says:?}"), format!("{does:?}"));
}

/// By a scan, or by the user, who looks through it where no scan can.
#[test]
fn what_was_cut_and_put_back_is_asked_about_after_an_undo() {
    for (looked, asked) in [
        (Looked::Through, &["Maya Hart", PHONE][..]),
        (Looked::ForPatterns, &[PHONE]),
    ] {
        let folder = Folder::new();
        let there = format!("Call Maya Hart on {PHONE}.");
        let text = format!("Rent is due.\n\n{there}");
        let (mut window, id) = letter(&folder, &text);
        window.looked = looked;
        opened(&mut window, &id);
        let letter = &mut window.letters[0];
        let at = text.find(&there).expect("the paragraph");
        for (range, new) in [(at..text.len(), ""), (at..at, &*there), (0..0, "7 ")] {
            letter.typed(range, new);
        }
        letter.travel(true);
        assert_eq!(letter.editor.text, text);
        match looked {
            Looked::Through => window.scan(0),
            Looked::ForPatterns => letter.open.user_checked(),
        }
        let open = &mut window.letters[0].open;
        assert!(!open.needs_scan());
        open.asks();
        let mentions = open.mentions().into_iter().filter_map(|one| one.words);
        assert_eq!(mentions.collect::<Vec<_>>(), asked);
    }
}

/// While a scan of another paragraph runs.
#[test]
fn what_was_cut_and_put_back_is_asked_about_when_a_scan_ends() {
    let folder = Folder::new();
    let there = "Call Maya Hart.";
    let (mut window, id) = letter(&folder, &format!("Rent is due.\n\n{there}"));
    opened(&mut window, &id);
    let letter = &mut window.letters[0];
    letter.typed(0..0, "Oh. ");
    let scan = letter.open.to_scan().expect("something to scan");
    let at = letter.editor.text.find(there).expect("the paragraph");
    letter.typed(at..at + there.len(), "");
    letter.typed(at..at, there);
    assert!(letter.scanned(&scan, Vec::new(), Looked::Through));
    window.scan(0);
    assert_eq!(asked(&mut window), ["Maya Hart"]);
}

/// A scan saw only the alias of a name, whose Replace was then taken back.
#[test]
fn a_name_that_was_an_alias_in_a_scan_is_asked_about_when_it_is_put_back() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Call Maya Hart.");
    opened(&mut window, &id);
    window.letters[0].typed(0..0, "Oh. ");
    let Window { vault, letters, .. } = &mut window;
    let done = letters[0].open.replace_all(Some(vault), None);
    letters[0].took(done).expect("a name");
    window.scan(0);
    let letter = &mut window.letters[0];
    letter.travel(true);
    let at = letter.editor.text.find("Maya Hart").expect("the name");
    letter.typed(at..at + 9, "");
    letter.typed(at..at, "Maya Hart");
    window.scan(0);
    assert_eq!(asked(&mut window), ["Maya Hart"]);
}

/// No scan finds them.
#[test]
fn words_the_user_pointed_at_are_asked_about_when_they_are_put_back() {
    for scanned in [true, false] {
        let folder = Folder::new();
        let (mut window, id) = letter(&folder, "Call Riverside.");
        opened(&mut window, &id);
        let Window { vault, letters, .. } = &mut window;
        if !scanned {
            letters[0].typed(0..0, "Oh. ");
        }
        let at = letters[0].editor.text.find("Riverside").expect("the words");
        let point = |letter: &mut Letter| {
            let done = letter
                .open
                .point(Some(vault), at..at + 9, Category::Organization);
            letter.took(done).expect("a proposal");
        };
        point(&mut letters[0]);
        letters[0].travel(true);
        assert!(letters[0].open.asks().is_empty(), "Undo takes it back");
        point(&mut letters[0]);
        letters[0].typed(at..at + 9, "");
        letters[0].typed(at..at, "Riverside");
        window.scan(0);
        assert_eq!(asked(&mut window), ["Riverside"]);
    }
}

/// No scan looked at it since it was opened, and the paragraph was another
/// one when the name was cut.
#[test]
fn a_kept_name_is_asked_about_when_it_is_put_back_later() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Call Maya Hart.");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    letters[0].open.asks();
    let kept = choice(&letters[0], "Maya Hart");
    let kept = letters[0].open.leave(Some(vault), kept, false);
    letters[0].took(kept).expect("a Keep");
    letters[0].save(vault).expect("a save");
    letters[0] = Letter::of(vault, &id);
    let letter = &mut letters[0];
    for (range, new) in [(0..0, "7 "), (7..16, ""), (0..2, ""), (5..5, "Maya Hart")] {
        letter.typed(range, new);
    }
    assert_eq!(letter.editor.text, "Call Maya Hart.");
    assert_eq!(asked(&mut window), ["Maya Hart"]);
}

/// "Call Maya Hart." stands twice, and an answer for one of them says nothing
/// of the other.
#[test]
fn a_paragraph_that_stands_twice_is_asked_about_twice() {
    let there = "Call Maya Hart.";
    for (reopened, not_a_name, first) in (0..8).map(|n| (n & 1 > 0, n & 2 > 0, n & 4 > 0)) {
        let folder = Folder::new();
        let (mut window, id) = letter(&folder, &format!("{there}\n\nBye."));
        opened(&mut window, &id);
        let Window { vault, letters, .. } = &mut window;
        if reopened {
            letters[0].save(vault).expect("a save");
            letters[0] = Letter::of(vault, &id);
        }
        letters[0].typed(0..0, &format!("{there}\n\n"));
        window.scan(0);
        assert_eq!(asked(&mut window), ["Maya Hart", "Maya Hart"]);
        let Window { vault, letters, .. } = &mut window;
        let mut mentions = letters[0].open.mentions();
        let one = mentions.remove(usize::from(!first));
        let one = Choice {
            at: one.at,
            reach: Reach::This,
        };
        let done = letters[0].open.leave(Some(vault), one, not_a_name);
        letters[0].took(done).expect("an answer");
        assert_eq!(asked(&mut window), ["Maya Hart"]);
        let other = (window.letters[0].open.mentions().into_iter())
            .find(|one| matches!(one.is, Is::Asked(_)));
        assert_eq!(other.expect("the other").at.start < there.len(), !first);
    }
}

#[test]
fn an_answered_paragraph_is_asked_about_where_it_is_pasted() {
    let there = "Call Maya Hart.";
    for (reopened, all, above) in (0..8).map(|n| (n & 1 > 0, n & 2 > 0, n & 4 > 0)) {
        let folder = Folder::new();
        let (mut window, id) = letter(&folder, &format!("{there}\n\nBye."));
        opened(&mut window, &id);
        let Window { vault, letters, .. } = &mut window;
        letters[0].open.asks();
        let mut kept = choice(&letters[0], "Maya Hart");
        if all {
            kept.reach = Reach::All;
        }
        let done = letters[0].open.leave(Some(vault), kept, false);
        letters[0].took(done).expect("a Keep");
        if reopened {
            letters[0] = Letter::of(vault, &id);
        }
        let end = letters[0].editor.text.len();
        match above {
            true => letters[0].typed(0..0, &format!("{there}\n\n")),
            false => letters[0].typed(end..end, &format!("\n\n{there}")),
        }
        window.scan(0);
        assert_eq!(
            asked(&mut window),
            ["Maya Hart"],
            "{reopened} {all} {above}"
        );
    }
}

/// No scan finds them.
#[test]
fn words_that_were_pointed_at_and_kept_are_asked_about_where_they_are_pasted() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Call Riverside.\n\nBye.");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    let done = (letter.open).point(Some(vault), 5..14, Category::Organization);
    letter.took(done).expect("a proposal");
    letter.open.asks();
    let done = letter
        .open
        .leave(Some(vault), choice(letter, "Riverside"), false);
    letter.took(done).expect("a Keep");
    letter.typed(0..0, "Call Riverside.\n\n");
    window.scan(0);
    assert_eq!(asked(&mut window), ["Riverside"]);
}

/// The user answers for all there are, writes the name once more, and types
/// on before the scan that finds it.
#[test]
fn a_name_written_after_not_a_name_for_all_is_asked_about_after_an_undo() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Maya Hart agreed.\n\nBye.");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    letters[0].open.asks();
    let all = Choice {
        reach: Reach::All,
        ..choice(&letters[0], "Maya Hart")
    };
    let done = letters[0].open.leave(Some(vault), all, true);
    letters[0].took(done).expect("an answer");
    letters[0].typed(0..0, "Maya Hart called me.\n\n");
    let end = letters[0].editor.text.len();
    letters[0].typed(end..end, " Yes.");
    window.scan(0);
    window.letters[0].travel(true);
    window.scan(0);
    assert_eq!(asked(&mut window), ["Maya Hart"]);
}

/// "Hart" in the same letter is said to be nothing by it.
#[test]
fn not_a_name_for_all_places_takes_only_the_same_words() {
    for not_a_name in [true, false] {
        let folder = Folder::new();
        let (mut window, id) = letter(&folder, "Maya Hart agreed. Hart paid. Maya Hart left.");
        opened(&mut window, &id);
        let Window { vault, letters, .. } = &mut window;
        letters[0].open.asks();
        let all = Choice {
            reach: Reach::All,
            ..choice(&letters[0], "Maya Hart")
        };
        let done = letters[0].open.leave(Some(vault), all, not_a_name);
        letters[0].took(done).expect("an answer");
        assert_eq!(asked(&mut window), ["Hart"]);
    }
}

/// A scan had found "Ann Lee" before "Ann Lee paid".
#[test]
fn a_name_that_a_correction_uncovers_is_asked_about() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Ann Lee paid.");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    letter.open.asks();
    let at = choice(letter, "Ann Lee").at;
    let done = letter.open.fix_words(Some(vault), at, 0..12);
    letter.took(done).expect("other words");
    letter.open.asks();
    let at = choice(letter, "Ann Lee paid").at;
    let done = letter.open.fix_words(Some(vault), at, 8..12);
    letter.took(done).expect("other words");
    assert_eq!(asked(&mut window), ["Ann Lee", "paid"]);
}

/// "Ann Lee" is all that is left of words that were kept, and a scan found her
/// there: nobody kept her.
#[test]
fn a_corrected_name_in_words_that_were_kept_is_asked_about() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Ann Lee paid.");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    let done = letter.open.point(Some(vault), 0..12, Category::Person);
    letter.took(done).expect("a question");
    letter.open.asks();
    let wide = choice(letter, "Ann Lee paid");
    let done = letter.open.leave(Some(vault), wide, false);
    letter.took(done).expect("an answer");
    let done = letter.open.point(Some(vault), 8..12, Category::Person);
    letter.took(done).expect("a question");
    letter.scan(Looked::Through);
    letter.open.asks();
    let at = choice(letter, "Ann Lee").at;
    let done = letter.open.fix_words(Some(vault), at, 4..7);
    letter.took(done).expect("other words");
    assert_eq!(asked(&mut window), ["Ann", "Lee", "paid"]);
}

/// "Ann Lee" is what is left of words that were kept, and only "Lee" is asked
/// about.
#[test]
fn a_copy_of_a_kept_word_beside_a_question_is_not_clean() {
    let folder = Folder::new();
    let vault = Vault::open(&folder.0, &[7; 32]).expect("a Vault");
    let new = NewProject {
        name: "Lease".into(),
        ..NewProject::default()
    };
    let new = NewDocument {
        project: Some(vault.create_project(new).expect("a Project").id),
        title: "A".into(),
        source_kind: SourceKind::Markdown,
        origin: DocumentOrigin::Ordinary,
        markdown: "Ann Lee paid.".into(),
    };
    let id = vault.create_document(new).expect("a document").id;
    let mut letter = Letter::of(&vault, &id);
    let scan = letter.open.to_scan().expect("a new text");
    let done = letter.open.point(Some(&vault), 0..12, Category::Person);
    letter.took(done).expect("a question");
    letter.open.asks();
    let done = (letter.open).leave(Some(&vault), choice(&letter, "Ann Lee paid"), false);
    letter.took(done).expect("an answer");
    let done = letter.open.point(Some(&vault), 8..12, Category::Person);
    letter.took(done).expect("a question");
    let lee = Detection {
        range: 4..7,
        category: Category::Person,
        score: 1.,
        recognizer: Recognizer::Model,
    };
    assert!(letter.scanned(&scan, vec![lee], Looked::Through));
    letter.open.asks();
    let known = |range| match letter.open.check_selection(range) {
        SelectionCheck::NotClean {
            proposals,
            known_names,
            ..
        } => (proposals, known_names),
        _ => (0, 0),
    };
    assert_eq!([known(0..3), known(4..7)], [(0, 1), (1, 0)]);
}

/// What the user typed is stored with it.
#[test]
fn a_name_forgotten_in_another_window_costs_no_typing() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Ann Lee met Maya Hart.");
    opened(&mut window, &id);
    let other = Vault::open(&folder.0, &[7; 32]).expect("a Vault");
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    letter.open.asks();
    let done = letter.open.replace(Some(vault), choice(letter, "Ann Lee"));
    letter.took(done).expect("a name");
    letter.typed(0..0, "So. ");
    let owner = Owner::Document(id.clone());
    other.forget(&owner, 1, None).expect("a Forget");
    letter.save(vault).expect("a save");
    assert_eq!(letter.editor.text, "So. PERSON_1 met Maya Hart.");
    let stored = other.document(&id).expect("the document");
    assert_eq!(stored.markdown, letter.editor.text);
    assert!(!format!("{stored:?}").contains("Ann Lee"), "{stored:?}");
}

/// Two letters of one Project, about the same person.
fn two_letters(folder: &Folder) -> (Vault, String, [String; 2]) {
    let vault = Vault::open(&folder.0, &[7; 32]).expect("a Vault");
    let new = NewProject {
        name: "Lease".into(),
        ..NewProject::default()
    };
    let project = vault.create_project(new).expect("a Project").id;
    let ids = ["A", "B"].map(|title| {
        let new = NewDocument {
            project: Some(project.clone()),
            title: title.into(),
            source_kind: SourceKind::Markdown,
            origin: DocumentOrigin::Ordinary,
            markdown: "Ann Lee met Maya Hart.".into(),
        };
        vault.create_document(new).expect("a document").id
    });
    for id in &ids {
        let mut letter = Letter::of(&vault, id);
        letter.scan(Looked::Through);
        letter.open.asks();
        let done = (letter.open).replace(Some(&vault), choice(&letter, "Ann Lee"));
        letter.took(done).expect("a name");
        letter.save(&vault).expect("a save");
    }
    (vault, project, ids)
}

/// A letter that was elsewhere meanwhile brings the person back, under the
/// same number.
#[test]
fn typing_brings_no_words_back_of_somebody_who_was_forgotten_and_is_back() {
    let folder = Folder::new();
    let (vault, project, [here, away]) = two_letters(&folder);
    let mut letter = Letter::of(&vault, &here);
    letter.typed(0..0, "So. ");
    let other = Vault::open(&folder.0, &[7; 32]).expect("a Vault");
    other.file_document(&away, None, None).expect("a move");
    let owner = Owner::Project(project.clone());
    other.forget(&owner, 1, None).expect("a Forget");
    (other.file_document(&away, None, Some(&project))).expect("a move back");
    assert!(other.known(&owner).expect("names").names().get(1).is_some());
    letter.save(&vault).expect("a save");
    assert_eq!(letter.editor.text, "So. PERSON_1 met Maya Hart.");
    let stored = other.document(&here).expect("the document");
    assert!(!format!("{stored:?}").contains("Ann Lee"), "{stored:?}");
}

/// Another window corrected the name while Forget was asked.
#[test]
fn a_forget_is_asked_again_once_its_words_are_others() {
    let folder = Folder::new();
    let (vault, project, [here, away]) = two_letters(&folder);
    let owner = Owner::Project(project.clone());
    let names = || list(&mut vault.known(&owner).expect("the names"));
    let asked = names();
    let mut letter = Letter::of(&vault, &here);
    letter.open.asks();
    let at = choice(&letter, "Ann Lee").at;
    let done = letter.open.fix_words(Some(&vault), at, 0..11);
    letter.took(done).expect("other words");
    letter.save(&vault).expect("a save");
    let now = names();
    assert_ne!(asked[0].words, now[0].words);
    let forget = |seen: &[_]| mdoc_session::names::forget(&vault, &project, 1, seen);
    assert!(matches!(forget(&asked[..1]), Err(VaultError::Changed)));
    assert_eq!(names(), now);
    forget(&now[..1]).expect("a Forget");
    let stored = vault.document(&away).expect("the document");
    assert!(!format!("{stored:?}").contains("Ann Lee"), "{stored:?}");
}

/// The scan took "Dear" for a part of the name.
#[test]
fn a_redone_correction_asks_what_it_asked() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Dear **Maya Hart** met Ann.");
    let Window { vault, letters, .. } = &mut window;
    letters.push(Letter::of(vault, &id));
    let letter = &mut letters[0];
    let scan = letter.open.to_scan().expect("a scan");
    let found = |range| Detection {
        range,
        category: Category::Person,
        score: 1.,
        recognizer: Recognizer::Model,
    };
    assert!(letter.scanned(&scan, vec![found(0..18)], Looked::Through));
    letter.open.asks();
    let done = letter.open.replace_all(Some(vault), None);
    letter.took(done).expect("a name");
    letter.open.asks();
    let at = letter.open.mentions()[0].at;
    let done = letter.open.fix_words(Some(vault), at, 23..26);
    letter.took(done).expect("other words");
    let asks = letter.open.asks().to_vec();
    letter.travel(true);
    letter.travel(false);
    assert_eq!(letter.open.asks(), asks);
}

/// "*Maya*" is the same somebody new, and no alias can take its place.
#[test]
fn the_same_as_a_name_whose_first_mention_no_alias_can_replace() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Dear *Maya* Hart, come. Yours, Maya Hart.");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    letter.open.asks();
    let at = choice(letter, "*Maya* Hart").at;
    let done = letter.open.fix_words(Some(vault), at, 5..11);
    letter.took(done).expect("other words");
    letter.open.asks();
    let (this, other) = (choice(letter, "Maya Hart"), choice(letter, "Hart").at);
    let done = letter
        .open
        .same_as(Some(vault), &[this], Whom::At(other), &[]);
    letter.took(done).expect("one person");
    let text = "Dear *Maya* PERSON_1, come. Yours, PERSON_1.";
    assert_eq!(letter.editor.text, text);
}

/// It was added and forgotten while this window had typing to store: the
/// Forget left its question in the stored document alone.
#[test]
fn a_question_that_a_forget_stored_is_asked_beside_typing() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Call Riverside now.");
    opened(&mut window, &id);
    let other = Vault::open(&folder.0, &[7; 32]).expect("a Vault");
    let mut there = OpenDocument::open(&other, &id).expect("it opens");
    let Window { vault, letters, .. } = &mut window;
    letters[0].typed(0..0, "So. ");
    let done = there.act_on_names(&other, |project| {
        project.add_name(Category::Organization, "Riverside")
    });
    let number = done.expect("a name").answer;
    let owner = Owner::Document(id.clone());
    other.forget(&owner, number, None).expect("a Forget");
    letters[0].save(vault).expect("a save");
    window.scan(0);
    assert_eq!(asked(&mut window), ["Riverside"]);
}

/// It was known from elsewhere alone, and no scan found it here.
#[test]
fn a_name_forgotten_in_another_window_is_still_asked_about() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Call Riverside. Riverside left.");
    opened(&mut window, &id);
    let other = Vault::open(&folder.0, &[7; 32]).expect("a Vault");
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    let done = letter.open.act_on_names(vault, |project| {
        project.add_name(Category::Organization, "Riverside")
    });
    let number = letter.took(done).expect("a name");
    letter.typed(0..0, "So. ");
    let owner = Owner::Document(id.clone());
    other.forget(&owner, number, None).expect("a Forget");
    letter.save(vault).expect("a save");
    letter.travel(true);
    window.scan(0);
    assert_eq!(asked(&mut window), ["Riverside", "Riverside"]);
}

/// The user typed before the scan that found it.
#[test]
fn not_a_name_that_was_undone_is_asked_about_again() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "The Maya Hart agreed.\n\nBye.");
    window.letters = vec![Letter::of(&window.vault, &id)];
    let end = window.letters[0].editor.text.len();
    window.letters[0].typed(end..end, " x");
    window.scan(0);
    let Window { vault, letters, .. } = &mut window;
    letters[0].open.asks();
    let all = Choice {
        reach: Reach::All,
        ..choice(&letters[0], "Maya Hart")
    };
    let done = letters[0].open.leave(Some(vault), all, true);
    letters[0].took(done).expect("an answer");
    for _ in 0..2 {
        window.letters[0].travel(true);
        window.scan(0);
        assert_eq!(asked(&mut window), ["Maya Hart"]);
    }
}

/// Copies what is at `from`, and pastes it at the end, which is returned.
fn paste(letter: &mut Letter, from: Range<usize>) -> Range<usize> {
    let mut text = letter.editor.text.clone();
    let to = text.len();
    text.push_str(&letter.editor.text[from.clone()]);
    let pasted = HistoryChange {
        before: letter.editor.at,
        after: letter.editor.at + 1,
        edits: vec![SourceEdit {
            range: to..to,
            new_len: from.len(),
        }],
        copies: vec![Copied { from, to }],
    };
    let pasted = EditorTransaction {
        revision: 0,
        changes: vec![pasted],
        retained: Vec::new(),
    };
    letter.open.typed(&pasted, &text).expect("a paste");
    to..text.len()
}

/// Both windows paste an alias, and only the other one stores it.
#[test]
fn an_answer_to_a_copy_reads_nobody_whom_another_window_pasted() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Ann Lee met Maya Hart. ");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let done = letters[0].open.replace_all(Some(vault), None);
    letters[0].took(done).expect("the names");
    let other = Vault::open(&folder.0, &[7; 32]).expect("a Vault");
    let mut theirs = Letter::of(&other, &id);
    assert_eq!(theirs.editor.text, "PERSON_1 met PERSON_2. ");
    let pasted = paste(&mut letters[0], 0..8);
    let copy = (letters[0].open).let_out(vault, &Way::ByHand, Some(pasted));
    assert_eq!(copy.expect("a copy").answer, "PERSON_1");
    paste(&mut theirs, 13..21);
    theirs.open.save(&other).expect("a save");
    let from = SharedFrom::Document(id);
    let answer = other.receive_reply(&from, "R".into(), None, "PERSON_1 agrees.");
    let (reply, _) = answer.expect("an answer");
    let mut open = OpenReply::open(&other, &reply.id).expect("an answer");
    assert_eq!(open.shown(), "Ann Lee agrees.");
}

/// The user copies a pasted alias by hand, and the paste is never stored.
#[test]
fn an_answer_to_an_unsaved_copy_reads_who_stood_there() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Ann Lee paid.");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    let done = letter.open.replace_all(Some(vault), None);
    letter.took(done).expect("a name");
    let pasted = paste(letter, 0..8);
    let copy = (letter.open).let_out(vault, &Way::ByHand, Some(pasted));
    assert_eq!(copy.expect("a copy").answer, "PERSON_1");
    window.letters = vec![Letter::of(&window.vault, &id)];
    let letter = &mut window.letters[0];
    let end = letter.editor.text.len();
    letter.typed(end..end, " Maya Hart left.");
    window.scan(0);
    let Window { vault, letters, .. } = &mut window;
    let done = letters[0].open.replace_all(Some(vault), None);
    letters[0].took(done).expect("another name");
    let from = SharedFrom::Document(id);
    let answer = vault.receive_reply(&from, "R".into(), None, "PERSON_1 agrees.");
    let (reply, _) = answer.expect("an answer");
    let mut open = OpenReply::open(vault, &reply.id).expect("an answer");
    assert_eq!(open.shown(), "Ann Lee agrees.");
}

/// Two people had PERSON_1 and are apart now: it asks, as "person 1" always
/// does, which may be one of something. Whom the user names for the one says
/// nothing of the other.
#[test]
fn whom_the_user_names_for_an_alias_fills_no_count() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Ann Lee met Maya Hart.");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    let done = letter.open.replace_all(Some(vault), None);
    letter.took(done).expect("the names");
    let owner = Owner::Document(id.clone());
    let combine = |p: &mut rules::Project<'_>| p.combine(2, 1);
    vault.act_on_names(&owner, None, combine).expect("one");
    letter.open.follow(vault).expect("one");
    let copy = letter.open.let_out(vault, &Way::ByHand, None);
    assert_eq!(copy.expect("a copy").answer, "PERSON_1 met PERSON_1.");
    let separate = |p: &mut rules::Project<'_>| p.separate(2);
    vault.act_on_names(&owner, None, separate).expect("two");
    let from = SharedFrom::Document(id);
    let text = "PERSON_1 gives each person 1 key, says PERSON_1.";
    let answer = vault.receive_reply(&from, "R".into(), None, text);
    let (reply, _) = answer.expect("an answer");
    let mut open = OpenReply::open(vault, &reply.id).expect("an answer");
    assert_eq!(open.shown(), text);
    open.tell(vault, 0..8, 2).expect("Maya Hart");
    let read = "Maya Hart gives each person 1 key, says Maya Hart.";
    assert_eq!(open.shown(), read);
}

/// Two people had PERSON_1 and are apart now: "Who is PERSON_1" lists them
/// before all others.
#[test]
fn those_whom_an_alias_may_mean_are_listed_first() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Maya Hart met Daniel Hart. Ann Lee paid.");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    let done = letter.open.replace_all(Some(vault), None);
    letter.took(done).expect("the names");
    let owner = Owner::Document(id.clone());
    let combine = |p: &mut rules::Project<'_>| p.combine(2, 1);
    vault.act_on_names(&owner, None, combine).expect("one");
    letter.open.follow(vault).expect("one");
    (letter.open.let_out(vault, &Way::ByHand, None)).expect("a copy");
    let separate = |p: &mut rules::Project<'_>| p.separate(2);
    vault.act_on_names(&owner, None, separate).expect("two");
    let from = SharedFrom::Document(id);
    let answer = vault.receive_reply(&from, "R".into(), None, "PERSON_1 agrees.");
    let (reply, _) = answer.expect("an answer");
    let mut open = OpenReply::open(vault, &reply.id).expect("an answer");
    let choices = open.choices(&(0..8)).into_iter();
    let words: Vec<_> = choices.map(|(_, words)| words).collect();
    assert_eq!(words, ["Daniel Hart", "Maya Hart", "Ann Lee"]);
}

/// A backup brought back an older file of the names.
#[test]
fn a_name_lost_to_damage_stops_no_action() {
    let folder = Folder::new();
    let text = "Ann Lee met Maya Hart. Boris Lane paid. Daniel Hart left.";
    let (mut window, id) = letter(&folder, text);
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    let file = folder.0.join("names").join(format!("{id}.enc"));
    let mut older = Vec::new();
    for words in ["Ann Lee", "Maya Hart", "Boris Lane", "Daniel Hart"] {
        letter.open.asks();
        let done = letter.open.replace(Some(vault), choice(letter, words));
        letter.took(done).expect(words);
        match words {
            "Ann Lee" => older = std::fs::read(&file).expect("the names"),
            "Maya Hart" => std::fs::write(&file, &older).expect("the names"),
            _ => {}
        }
    }
    for _ in 0..2 {
        letter.travel(true);
    }
    assert!(letter.editor.text.contains("Boris Lane paid. Daniel Hart"));
}

#[test]
fn a_name_that_was_kept_can_be_replaced() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Ann Lee paid.");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    letter.open.asks();
    let kept = letter
        .open
        .leave(Some(vault), choice(letter, "Ann Lee"), false);
    letter.took(kept).expect("a Keep");
    let done = letter.open.replace(Some(vault), choice(letter, "Ann Lee"));
    letter.took(done).expect("a name");
    assert_eq!(letter.editor.text, "PERSON_1 paid.");
}

#[test]
fn a_redo_of_somebody_forgotten_elsewhere_brings_no_words_back() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Ann Lee paid.");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    let done = letter.open.replace_all(Some(vault), None);
    letter.took(done).expect("a name");
    letter.travel(true);
    letter.save(vault).expect("a save");
    let other = Vault::open(&folder.0, &[7; 32]).expect("a Vault");
    let owner = Owner::Document(id.clone());
    let numbers = other.known(&owner).expect("the names");
    let number = numbers.names().iter().next().expect("Ann Lee").0;
    other.forget(&owner, number, None).expect("a Forget");
    letter.travel(false);
    assert_eq!(letter.editor.text, "PERSON_1 paid.");
    letter.follow(vault).expect("nothing is lost");
    letter.save(vault).expect("a save");
    let stored = other.document(&id).expect("the document");
    assert!(!format!("{stored:?}").contains("Ann Lee"), "{stored:?}");
}

/// Its records can't be put in place, once: the action is stored all the same.
#[cfg(unix)]
#[test]
fn a_write_that_fails_after_it_was_committed_locks_nothing() {
    use mdoc_vault::{Fault, FaultHook, ObjectKind, Stage, WriteStep};
    use std::{fs, os::unix::fs::PermissionsExt};
    let folder = Folder::new();
    let (_, id) = letter(&folder, "Ann Lee paid.");
    let docs = folder.0.join("docs").join(&id);
    let mode = |path: &std::path::Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("a mode");
    };
    let locked = docs.clone();
    let hook: FaultHook = std::sync::Arc::new(move |step: &WriteStep<'_>| {
        if step.kind == ObjectKind::Commit && step.stage == Stage::AfterRename {
            mode(&locked, 0o500);
        }
        Fault::Continue
    });
    let mut window = Window {
        vault: Vault::open_with_hook(&folder.0, &[7; 32], hook).expect("a Vault"),
        letters: Vec::new(),
        answers: Vec::new(),
        looked: Looked::Through,
    };
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    let done = letter.open.replace_all(Some(vault), None);
    letter.took(done).expect("it is stored");
    mode(&docs, 0o700);
    let end = letter.editor.text.len();
    letter.typed(end..end, " Then left.");
    letter.save(vault).expect("a save");
    let again = Letter::of(vault, &id);
    assert_eq!(again.editor.text, "PERSON_1 paid. Then left.");
}

/// Another program writes, a save in the background waits for it, and the
/// window looks for what others did: its own save is none of that.
#[test]
fn a_window_that_follows_while_its_save_waits_reads_nothing_anew() {
    use mdoc_vault::{Fault, FaultHook, ObjectKind, Stage, WriteStep};
    use std::{sync::Arc, sync::Barrier, time::Duration};
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Ann Lee paid.");
    opened(&mut window, &id);
    let (_, other) = letter(&folder, "Maya Hart left.");
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    for round in 0..8 {
        let writes = Arc::new(Barrier::new(2));
        let there = writes.clone();
        let hook: FaultHook = Arc::new(move |step: &WriteStep<'_>| {
            if step.kind == ObjectKind::Document && step.stage == Stage::BeforeRename {
                there.wait();
                std::thread::sleep(Duration::from_millis(60));
            }
            Fault::Continue
        });
        let end = letter.editor.text.len();
        letter.typed(end..end, " So.");
        let save = letter.open.to_save().expect("something to save");
        let acted = std::thread::scope(|scope| {
            let (root, other) = (&folder.0, &other);
            scope.spawn(move || {
                let vault = Vault::open_with_hook(root, &[7; 32], hook).expect("a Vault");
                let mut other = Letter::of(&vault, other);
                other.typed(0..0, "Then ");
                other.save(&vault).expect("a save");
            });
            writes.wait();
            // Either may come first.
            let wait =
                |first: bool| std::thread::sleep(Duration::from_millis(20 * u64::from(!first)));
            let vault = &*vault;
            let saving = scope.spawn(move || {
                wait(round % 2 == 0);
                save.write(vault).expect("a save")
            });
            wait(round % 2 == 1);
            let followed = letter.open.follow(vault).expect("nothing is lost");
            assert!(!followed.afresh, "round {round}");
            letter.read(&followed);
            saving.join().expect("a save")
        });
        let followed = letter.open.saved(acted.expect("it wrote"));
        assert!(!followed.afresh, "round {round}");
        letter.read(&followed);
    }
    letter.save(vault).expect("a save");
    let stored = Letter::of(vault, &id);
    assert_eq!(stored.editor.text, letter.editor.text);
    assert!(stored.editor.text.ends_with(&" So.".repeat(8)));
}

#[test]
fn each_combined_person_forgotten_in_another_window_keeps_their_own_alias() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Ann Lee met Maya Hart.");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    let done = letter.open.replace_all(Some(vault), None);
    letter.took(done).expect("the names");
    let done = letter.open.act_on_names(vault, |p| p.combine(2, 1));
    letter.took(done).expect("one person");
    letter.typed(0..0, "So. ");
    assert_eq!(letter.editor.text, "So. PERSON_1 met PERSON_1.");
    let other = Vault::open(&folder.0, &[7; 32]).expect("a Vault");
    let owner = Owner::Document(id.clone());
    other.forget(&owner, 1, None).expect("a Forget");
    letter.save(vault).expect("a save");
    assert_eq!(letter.editor.text, "So. PERSON_1 met PERSON_2.");
    let stored = other.document(&id).expect("the document");
    assert_eq!(stored.markdown, letter.editor.text);
}

/// The text says no alias of hers yet.
#[test]
fn a_name_that_another_window_gave_a_label_gets_no_other_unseen() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Ann Lee came.");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let letter = &mut letters[0];
    let add = |p: &mut rules::Project<'_>| p.add_name(Category::Person, "Ann Lee");
    let done = letter.open.act_on_names(vault, add);
    let ann = letter.took(done).expect("a name");
    letter.open.asks();
    let all = Choice {
        reach: Reach::All,
        ..choice(letter, "Ann Lee")
    };
    let other = Vault::open(&folder.0, &[7; 32]).expect("a Vault");
    let owner = Owner::Document(id);
    let renamed = other.act_on_names(&owner, None, |p| p.rename(ann, "BUYER"));
    renamed.expect("a label");
    let done = letter.open.rename(Some(vault), all, "SELLER");
    assert!(matches!(
        done,
        Err(Undone {
            why: Why::Elsewhere,
            ..
        })
    ));
    let done = letter.open.rename(Some(vault), all, "SELLER");
    letter.took(done).expect("what the user sees now");
}

#[test]
fn what_a_correction_cuts_off_a_kept_name_is_asked_about() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Maya Hart Boris Lane paid.");
    let Window { vault, letters, .. } = &mut window;
    letters.push(Letter::of(vault, &id));
    let letter = &mut letters[0];
    let scan = letter.open.to_scan().expect("a scan");
    let both = Detection {
        range: 0..20,
        category: Category::Person,
        score: 1.,
        recognizer: Recognizer::Model,
    };
    assert!(letter.scanned(&scan, vec![both], Looked::Through));
    letter.open.asks();
    let this = choice(letter, "Maya Hart Boris Lane");
    let done = letter.open.leave(Some(vault), this, false);
    letter.took(done).expect("a Keep");
    let done = letter.open.fix_words(Some(vault), this.at, 0..9);
    letter.took(done).expect("other words");
    assert_eq!(asked(&mut window), ["Boris Lane"]);
}

/// The person comes back with another Document.
#[test]
fn an_open_answer_reads_nobody_who_was_forgotten_and_is_back() {
    let folder = Folder::new();
    let (mut window, id) = letter(&folder, "Ann Lee paid.");
    opened(&mut window, &id);
    let Window { vault, letters, .. } = &mut window;
    let done = letters[0].open.replace_all(Some(vault), None);
    letters[0].took(done).expect("a name");
    let out = letters[0].open.let_out(vault, &Way::CopyForAi, None);
    out.expect("a copy");
    let from = SharedFrom::Document(id.clone());
    let answer = vault.receive_reply(&from, "R".into(), None, "PERSON_1 agrees.");
    let mut open = OpenReply::open(vault, &answer.expect("an answer").0.id).expect("it opens");
    let owner = Owner::Document(id);
    vault.forget(&owner, 1, None).expect("a Forget");
    open.follow(vault).expect("it is there");
    assert_eq!(open.shown(), "PERSON_1 agrees.");
}
