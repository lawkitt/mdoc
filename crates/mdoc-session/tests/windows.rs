//! Two windows, each over a Vault handle of its own, on the same letters and
//! answers, with random steps that seldom wait for each other: neither loses
//! what the user typed, shows another text than its document has, or does
//! something else than the user saw. `MDOC_WALK_COUNT` sequences (60) from
//! `MDOC_WALK_SEED` (0); a broken one is printed as its steps.
#[allow(dead_code)]
mod common;

use common::{Editor, Folder};
use mdoc_pii::{
    Category, Detection, Recognizer,
    rules::{Number, Way},
};
use mdoc_session::open::{
    Choice, Done, Followed, Is, Looked, Mention, OpenDocument, OpenReply, Reach, Spot, Undone, Who,
    Why,
};
use mdoc_store::lists::Lists;
use mdoc_vault::{
    Acted, DocumentOrigin, NewDocument, NewProject, Owner, SharedFrom, SourceKind, Vault,
    VaultError,
};
use std::{
    collections::{BTreeSet, HashSet},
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
    /// A save that ended, and nobody told the document yet.
    late: Option<Acted<()>>,
    /// What the user saw when they last did something.
    seen: Option<Vec<Mention>>,
}

/// An action was refused for others, and the user sees no change.
const SPURIOUS: &str = "nothing changed elsewhere";

struct Answer {
    open: OpenReply,
    /// As it was when this window last read or wrote it.
    base: String,
}

struct Window {
    vault: Vault,
    letters: Vec<Letter>,
    answers: Vec<Answer>,
    looked: Looked,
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
            open,
            editor,
            late: None,
            seen: None,
        }
    }

    /// What the user did and what the window took over all the same. The user
    /// is told that others were faster only where that shows.
    fn took<T>(&mut self, done: Result<Done<T>, Undone>) -> Result<T, String> {
        match done {
            Ok(done) => {
                self.editor.act(&mut self.open, &done.edits, done.step);
                Ok(done.answer)
            }
            Err(Undone { why, followed }) => {
                let was = self.seen.take();
                self.editor.took(&mut self.open, &followed);
                self.open.asks();
                let same = !followed.afresh && was == Some(self.open.mentions());
                match (&why, same) {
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
        self.editor.took(&mut self.open, &followed);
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
    fn detect(&self, text: &str) -> Vec<Detection> {
        let people = (PEOPLE.iter()).map(|name| (*name, Category::Person));
        let people = people.filter(|_| self.looked == Looked::Through);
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

    /// Scans what of a letter needs it; the user looks through it where the
    /// scan doesn't.
    fn scan(&mut self, letter: usize) {
        while let Some(scan) = self.letters[letter].open.to_scan() {
            let found = self.detect(&scan.text);
            let (lists, skip) = (Lists::default(), HashSet::new());
            let open = &mut self.letters[letter].open;
            let read = (open.look()).read(&scan, found, self.looked, &lists, &skip);
            assert!(open.take_scan(read.expect("the text it scanned")));
            if self.looked == Looked::ForPatterns {
                break;
            }
        }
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
            steps,
            _folder: folder,
        }
    }

    /// One step of the user in one window.
    fn step(&mut self, dice: &mut Dice) -> Result<(), String> {
        let (at, one) = (dice.below(2), dice.below(2));
        let verb = dice.below(24);
        self.steps.push(format!("{at}{one}:{verb}"));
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
            ..
        } = window;
        let letter = &mut letters[one];
        letter.open.asks();
        let mentions = letter.open.mentions();
        letter.seen = Some(mentions.clone());
        let asked: Vec<&Mention> = (mentions.iter())
            .filter(|one| matches!(one.is, Is::Asked(_)))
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
            3 => {
                if let Some(mention) = dice.of(&asked) {
                    let (choice, no) = (choice(mention.at, dice), dice.below(2) == 0);
                    say(format!("{name}: leave {:?} {choice:?}", mention.words));
                    let done = letter.open.leave(Some(vault), choice, no);
                    unless_spurious(letter.took(done))?;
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
                    let done = letter.open.same_as(Some(vault), choice, b.at);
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
                letter.editor.travel(&mut letter.open, verb == 7);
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
                letter.editor.typed(&mut letter.open, range, &new);
            }
            // A phone number cut, and put back where it was.
            12 => {
                if let Some(at) = letter.editor.text.find(PHONE) {
                    say(format!("{name}: cut and paste"));
                    (letter.editor).typed(&mut letter.open, at..at + PHONE.len(), "");
                    letter.editor.typed(&mut letter.open, at..at, PHONE);
                }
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
                    letter.editor.took(&mut letter.open, &followed);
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
                    let gone = vault.forget(&owner_of(letter), *number);
                    gone.map_err(|e| format!("{e:?}"))?;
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
            21 => {
                say(format!("{name}: copy for AI"));
                window.check(one);
                let Window { vault, letters, .. } = window;
                let letter = &mut letters[one];
                match letter.let_out(vault, &Way::CopyForAi, None) {
                    Ok(text) if text != letter.editor.text => {
                        return Err(format!("{text:?} left"));
                    }
                    Ok(text) => {
                        let state = letter.open.state();
                        let kept = |at: usize| {
                            let mut left = state.left.iter();
                            left.any(|left| left.range.start <= at && at < left.range.end)
                        };
                        // Its "+" is no word, which left words are.
                        if (text.match_indices(PHONE)).any(|(at, _)| !kept(at + 1)) {
                            return Err(format!("{PHONE} left in {text:?}"));
                        }
                        let from = SharedFrom::Document(letter.id.clone());
                        let answer = vault.receive_reply(&from, "R".into(), None, &text);
                        let (reply, _) = answer.map_err(|e| format!("{e:?}"))?;
                        for window in &mut self.windows {
                            let open = OpenReply::open(&window.vault, &reply.id);
                            let open = open.map_err(|e| format!("{e:?}"))?;
                            let base = open.text().to_owned();
                            window.answers.push(Answer { open, base });
                        }
                    }
                    Err(why) if why.contains("NeedsScan") => return Err(why),
                    why => unless_spurious(why)?,
                }
            }
            _ => {
                let at = dice.below(answers.len());
                if let Some(Answer { open, base }) = answers.get_mut(at) {
                    say(format!("{name}: edit answer {at}"));
                    let end = open.text().len();
                    open.edit(end..end, " Thanks.");
                    let Ok(stored) = OpenReply::open(vault, open.id()) else {
                        return Ok(());
                    };
                    let same = stored.text() == base;
                    match open.save(vault, None) {
                        Ok(()) if !same => {
                            return Err(format!("{:?} is written over", stored.text()));
                        }
                        Ok(()) => open.text().clone_into(base),
                        Err(_) => {
                            let again = OpenReply::open(vault, open.id());
                            *open = again.map_err(|e| format!("{e:?}"))?;
                            open.text().clone_into(base);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// What holds after each step.
    fn holds(&self) -> Result<(), String> {
        for (at, window) in self.windows.iter().enumerate() {
            for (one, letter) in window.letters.iter().enumerate() {
                let (editor, open) = (&letter.editor.text, letter.open.text());
                if editor != open {
                    return Err(format!("{at}{one} shows {editor:?}, and has {open:?}"));
                }
            }
        }
        Ok(())
    }

    /// Each window follows, and then stores what it has.
    fn end(&mut self) -> Result<(), String> {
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
        let broken = seeds.filter_map(|seed| walk(seed).err());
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
    let done = letter.open.same_as(Some(vault), all, ann.at);
    letter.took(done).expect("one person");
    letter.open.asks();
    let (boris, maya) = (choice(letter, "Boris Lane"), choice(letter, "Maya Hart"));
    let done = letter.open.same_as(Some(vault), boris, maya.at);
    letter.took(done).expect("the same person");
    let number = |letter: &Letter, words: &str| {
        let mut places = letter.open.state().places.iter();
        let place = places.find(|place| place.words.as_deref() == Some(words));
        place.expect("a place").number
    };
    assert_eq!(number(letter, "Boris Lane"), number(letter, "Maya Hart"));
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
    letter.editor.travel(&mut letter.open, true);
    letter.save(vault).expect("a save");
    let other = Vault::open(&folder.0, &[7; 32]).expect("a Vault");
    let owner = Owner::Document(id.clone());
    let numbers = other.known(&owner).expect("the names");
    let number = numbers.names().iter().next().expect("Ann Lee").0;
    other.forget(&owner, number).expect("a Forget");
    letter.editor.travel(&mut letter.open, false);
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
    letter
        .editor
        .typed(&mut letter.open, end..end, " Then left.");
    letter.save(vault).expect("a save");
    let again = Letter::of(vault, &id);
    assert_eq!(again.editor.text, "PERSON_1 paid. Then left.");
}
