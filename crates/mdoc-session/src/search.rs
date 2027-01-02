//! A property test for wrong names (#1493): random sequences of mark,
//! cancel, undo, redo, scan, replace, save, move, undo of a move, delete of a
//! Project, paste of a reply, reopen, restart, Copy for AI, merge (Same as),
//! rename and Forget, on the app as a user has it: its window, its pauses and
//! its writes.
//!
//! What is right is known from outside the app: each document's text is a
//! row of [`CUTS`] with one name between each two, so a text, a copy and a
//! reply are read slot by slot against the names the document was written
//! with, never against what the app holds. After every step, settled or not:
//!
//! - each slot of a document, open and stored, and of what left it, has its
//!   own name or an alias;
//! - the number of an alias is never two people's, in any document, copy or
//!   reply, unless a merge once joined them;
//! - no copy holds a name that a scan finds, or that has an alias in one of
//!   the documents whose names it shares, nor a surname of [`ENDS`];
//! - a reply restores an alias to whose it is, and what an alias of a copy
//!   stood for it does restore until a Forget;
//! - a name forgotten in a Project is in none of its documents and replies
//!   again;
//! - what a document shows is what it opens with after its last write.
//!
//! What the steps do to one document's names, against a model of the rules,
//! is `tests/walk.rs`. The desktop's tab shell plays this through [`Driver`],
//! and its test file says what runs when.
//!
//! - **A failure** prints its seed and its shortest failing sequence, one
//!   line ready to save as a file of its own in `search/sequences/`.
//! - **A rule an open issue breaks** has its file there, its line marked
//!   `open`, while the issue is open.
use crate::{open::OpenDocument, text::RestoredReply};
use mdoc_pii::{
    Category::{self, Organization, Person},
    Detection, Recognizer,
    rules::Number,
};
use mdoc_store::document_id::VaultId;
use mdoc_vault::{Owner, ReplyOwner};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::{Duration, Instant},
};

pub mod driver;
pub use driver::{Driver, Launcher};

/// Everyone named. No two share a word, so no wording is part of another. The
/// last two stand in [`ENDS`] only.
pub const NAMES: [(&str, Category); 8] = [
    ("Anna Petrova", Person),
    ("Boris Ivanov", Person),
    ("Clara Moss", Person),
    ("Northwind Ltd", Organization),
    ("Elm Row LLP", Organization),
    ("Dmitry Orlov", Person),
    ("Sabine Müller", Person),
    ("Лев Толстой", Person),
];

/// The documents, as the names between their cuts. The order differs, so
/// the same people get other aliases in each.
pub const DOCUMENTS: [[usize; 6]; 3] = [[0, 1, 3, 4, 2, 0], [1, 0, 4, 3, 5, 1], [2, 5, 0, 1, 3, 4]];

/// What stands around a text's names, with the Markdown that may. No cut is in
/// a name or an alias.
pub const CUTS: [&str; 7] = [
    " opens with **",
    "**, goes on to ",
    ", turns to [",
    "](https://firm.invalid/a), returns to _",
    "_, speaks of ",
    "[^1] and closes with ",
    " at last.\n\n[^1]: A note.",
];

/// What each document goes on with after its last cut: a firm that bears a
/// person's name, and that surname in another form.
pub const ENDS: [&str; 3] = [
    " Sabine Müller Ltd signed. Müllers left.",
    " ООО «Лев Толстой» платит. Толстому дали.",
    " Sabine Müller Ltd met Sabine Müller. Müllers left.",
];

/// Those surnames, in every form of [`ENDS`].
const SURNAMES: [&str; 2] = ["Müller", "Толсто"];

/// A document's text, or a reply's, with `slots` between its cuts.
pub fn written_with(title: &str, slots: &[String]) -> String {
    let mut text = title.to_string();
    for (cut, slot) in CUTS.iter().zip(slots) {
        text += cut;
        text += slot;
    }
    text + CUTS[CUTS.len() - 1]
}

/// The slots of a text [`written_with`] made, each with its range.
pub fn slots_of(text: &str) -> Result<Vec<(std::ops::Range<usize>, &str)>, String> {
    let find = |cut: &str, from: usize| {
        (text[from..].find(cut))
            .map(|at| from + at)
            .ok_or_else(|| format!("{cut:?} is gone from {text:?}"))
    };
    let mut slots = Vec::new();
    let mut start = find(CUTS[0], 0)? + CUTS[0].len();
    for cut in &CUTS[1..] {
        let end = find(cut, start)?;
        slots.push((start..end, &text[start..end]));
        start = end + cut.len();
    }
    Ok(slots)
}

/// What a rename calls a name.
pub const CUSTOM: [&str; 3] = ["WITNESS", "CLIENT", "COUNSEL"];

/// Which of [`NAMES`] `slot` is, or `None` for an alias.
pub fn name_in(slot: &str) -> Result<Option<usize>, String> {
    if let Some(name) = NAMES.iter().position(|(name, _)| *name == slot) {
        return Ok(Some(name));
    }
    let alias = slot.rsplit_once('_').is_some_and(|(label, number)| {
        (Category::ALL.iter().any(|c| c.token() == label) || CUSTOM.contains(&label))
            && number.parse::<Number>().is_ok()
    });
    if alias {
        Ok(None)
    } else {
        Err(format!("{slot:?} is no name and no alias"))
    }
}

/// What the name finder finds in a sequence: every name, some or none, by
/// its seed. Finding everything hides what becomes of a name only marked by
/// hand, for a document that reopens unscanned with aliases is scanned whole.
pub const FINDERS: [fn(&str) -> Vec<Detection>; 3] = [
    |text| found(text, &[0, 1, 2, 3, 4, 5, 6, 7]),
    |text| found(text, &[0, 3, 6, 7]),
    |_| Vec::new(),
];

pub fn finder(seed: u64) -> fn(&str) -> Vec<Detection> {
    FINDERS[seed as usize % FINDERS.len()]
}

pub fn found(text: &str, names: &[usize]) -> Vec<Detection> {
    let mut found: Vec<_> = (names.iter().map(|name| NAMES[*name]))
        .flat_map(|(name, category)| {
            (text.match_indices(name)).map(move |(start, name)| Detection {
                range: start..start + name.len(),
                category,
                score: 0.9,
                recognizer: Recognizer::Model,
            })
        })
        .collect();
    found.sort_by_key(|detection| detection.range.start);
    found
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mark,
    Cancel,
    Undo,
    Redo,
    Scan,
    Apply,
    Save,
    Move,
    MoveNew,
    UndoMove,
    DeleteProject,
    /// A Project's delete that a crash stops at its write `a`, then a
    /// launch.
    CutDelete,
    PasteReply,
    Close,
    Reopen,
    Restart,
    CopyOut,
    ReplaceAndCopy,
    /// Copy text: the whole text as it is, never refused.
    CopyText,
    /// Replace Known Names in Clipboard over a copy of the letter as
    /// written, its names spelled out.
    ReplaceClipboard,
    Merge,
    Rename,
    Forget,
}
use Kind::{
    Apply, Cancel, Close, CopyOut, CopyText, CutDelete, DeleteProject, Forget, Mark, Merge, Move,
    MoveNew, PasteReply, Redo, Rename, Reopen, ReplaceAndCopy, ReplaceClipboard, Restart, Save,
    Scan, Undo, UndoMove,
};

/// How often each step comes.
pub const WEIGHTS: [(Kind, u64); 22] = [
    (Mark, 18),
    (Cancel, 6),
    (Undo, 10),
    (Redo, 8),
    (Scan, 8),
    (Apply, 12),
    (Save, 6),
    (Move, 10),
    (MoveNew, 6),
    (UndoMove, 6),
    (DeleteProject, 5),
    (PasteReply, 16),
    (Close, 3),
    (Reopen, 4),
    (Restart, 1),
    (CopyOut, 10),
    (ReplaceAndCopy, 3),
    (CopyText, 4),
    (ReplaceClipboard, 3),
    (Merge, 8),
    (Rename, 6),
    (Forget, 6),
];

/// One step: `a` and `b` pick among what there is when it runs (a document,
/// a name, a Project), so a sequence with steps left out still runs. Without
/// `park`, the next step comes before this one's work is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Op {
    pub kind: Kind,
    pub a: u8,
    pub b: u8,
    pub park: bool,
}

/// A step as a failure prints it.
pub const fn op(kind: Kind, a: u8, b: u8, park: bool) -> Op {
    Op { kind, a, b, park }
}

pub fn print(ops: &[Op]) -> String {
    (ops.iter())
        .map(|op| format!("op({:?}, {}, {}, {}), ", op.kind, op.a, op.b, op.park))
        .collect()
}

/// splitmix64, so a seed always draws the same sequence.
pub struct Rng(u64);

impl Rng {
    pub fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

/// The sequence of `seed`. Steps at random seldom meet, so it keeps to a
/// document for a while, starts most documents with aliases, follows a mark
/// with its Cancel and a move with its Undo, and a merge with an Undo in its
/// own document or in another, and sometimes its Redo.
pub fn sequence(seed: u64) -> Vec<Op> {
    let mut rng = Rng(seed);
    let total: u64 = WEIGHTS.iter().map(|(_, weight)| weight).sum();
    let steps = 10 + rng.below(30);
    let mut ops = Vec::new();
    for document in 0..DOCUMENTS.len() as u8 {
        match rng.below(4) {
            0 => {}
            1 => ops.extend([op(Scan, document, 0, true), op(Apply, document, 0, true)]),
            _ => {
                for _ in 0..1 + rng.below(4) {
                    ops.push(op(Mark, document, rng.below(6) as u8, true));
                }
                ops.push(op(Apply, document, 0, true));
            }
        }
    }
    // Half share a Project from the start, some of them closed in it: what
    // one member marks, the others know.
    if rng.below(2) == 0 {
        ops.push(op(MoveNew, 0, 0, true));
        for document in 1..DOCUMENTS.len() as u8 {
            ops.push(op(Move, document, 1, rng.below(4) > 0));
            ops.push(op(Save, 0, 0, true));
        }
        if rng.below(2) == 0 {
            ops.push(op(Close, rng.below(DOCUMENTS.len() as u64) as u8, 0, true));
        }
    }
    let mut document = rng.below(DOCUMENTS.len() as u64) as u8;
    for _ in 0..steps {
        if rng.below(4) == 0 {
            document = rng.below(DOCUMENTS.len() as u64) as u8;
        }
        let mut pick = rng.below(total);
        let mut kind = Mark;
        for (next, weight) in WEIGHTS {
            kind = next;
            match pick.checked_sub(weight) {
                Some(rest) => pick = rest,
                None => break,
            }
        }
        if kind == Merge && rng.below(4) == 0 {
            // A merge made Unfiled beside a name marked there, carried into
            // a Project. Or another member leaves, a merge lands in the
            // Project, and it comes back, its move perhaps undone.
            let to = 1 + rng.below(11) as u8;
            if rng.below(2) == 0 {
                ops.extend([
                    op(Move, document, 0, true),
                    op(Mark, document, rng.below(6) as u8, true),
                    op(Merge, document, rng.below(12) as u8, true),
                    op(Save, 0, 0, true),
                    op(Move, document, to, true),
                ]);
            } else {
                let other = (document + 1 + rng.below(2) as u8) % DOCUMENTS.len() as u8;
                ops.extend([
                    op(Move, other, 0, true),
                    op(Merge, document, rng.below(12) as u8, true),
                    op(Save, 0, 0, true),
                    op(Move, other, to, true),
                ]);
            }
            if rng.below(2) == 0 {
                ops.push(op(UndoMove, document, 0, true));
            }
            continue;
        }
        if kind == Merge && rng.below(5) == 0 {
            // Made Unfiled, the merge travels into a Project with the next
            // move.
            ops.push(op(Move, document, 0, true));
        }
        let (b, park) = (rng.below(12) as u8, rng.below(4) > 0);
        if kind == DeleteProject && b % 4 == 3 {
            // The commit has some thirty writes: stop at any of them.
            let stop = rng.below(30) as u8;
            ops.push(op(CutDelete, stop, b, park));
            continue;
        }
        ops.push(op(kind, document, b, park));
        if kind == Merge && rng.below(3) > 0 {
            // An Undo, in the member that made it or in another, and
            // perhaps its Redo.
            let undo = match rng.below(2) {
                0 => document,
                _ => rng.below(DOCUMENTS.len() as u64) as u8,
            };
            ops.push(op(Undo, undo, 0, rng.below(4) > 0));
            if rng.below(3) == 0 {
                ops.push(op(Redo, undo, 0, rng.below(4) > 0));
            }
            continue;
        }
        if kind == Merge && rng.below(2) == 0 {
            // The document moves with its merge, Unfiled or into another
            // Project, and that move is perhaps undone, half the time from a
            // quiet window.
            if rng.below(2) == 0 {
                ops.push(op(Save, 0, 0, true));
            }
            ops.push(op(Move, document, 1 + rng.below(11) as u8, true));
            if rng.below(2) == 0 {
                ops.push(op(UndoMove, document, 0, true));
            }
            continue;
        }
        let then = match kind {
            Mark if rng.below(4) == 0 => Cancel,
            Move | MoveNew if rng.below(4) == 0 => UndoMove,
            Undo if rng.below(4) == 0 => Redo,
            _ => continue,
        };
        ops.push(op(then, document, 0, rng.below(4) > 0));
    }
    ops
}

/// The number of an alias.
fn number_of(alias: &str) -> Option<Number> {
    alias.rsplit_once('_')?.1.parse().ok()
}

type Slots = Vec<String>;

fn read(text: &str) -> Result<Slots, String> {
    let slots = slots_of(text)?.into_iter().map(|(_, slot)| slot.to_owned());
    slots.map(|slot| name_in(&slot).map(|_| slot)).collect()
}

/// Which reply of the sequence `reply` is.
fn tag_of(reply: &str) -> Result<usize, String> {
    let tag = (reply.strip_prefix("Reply ")).and_then(|rest| rest.split(' ').next());
    tag.and_then(|tag| tag.parse().ok())
        .ok_or_else(|| format!("no reply of the sequence: {reply:?}"))
}

/// A reply as the sequence wrote it: the text of its document then, its
/// aliases with it.
struct Pasted {
    document: usize,
    slots: Slots,
    /// The aliases of it that its document had sent to an AI, which it reads.
    due: BTreeSet<String>,
    /// Those that stood for people who were apart when it arrived: they read
    /// nobody.
    nobodys: BTreeSet<String>,
    /// Those that meant two people beside other documents when it arrived: mdoc
    /// waits until the user says who, whatever leaves.
    asked: BTreeSet<String>,
    /// It was looked at once.
    arrived: bool,
}

struct Written {
    id: VaultId,
    names: [usize; 6],
    /// The aliases its copies held, each with whom it stood for and the last
    /// number seen by then; those of the clipboard with the Project whose
    /// names replaced them, which keeps them when the document leaves.
    sent: BTreeMap<(Option<String>, String), BTreeMap<usize, Number>>,
    /// The aliases that a copy of it held with their places.
    placed: BTreeSet<String>,
    /// Those that one held without, as the clipboard does, or with a place that
    /// is gone since.
    numbered: BTreeSet<String>,
    /// Those of `placed` with no place left.
    gone: BTreeSet<String>,
    /// The highest number that ever stood in each of its slots: a move may give
    /// one that was replaced again a lower one.
    highest: [Number; 6],
    /// Its slots whose name was forgotten.
    forgotten: BTreeSet<usize>,
    /// Its Project, or itself in Unfiled, at the last look.
    owner: String,
}

/// A document, its Project and what stands in its slots now.
type Shown<'a> = (&'a Written, &'a Option<String>, &'a Slots);

/// What says whom an alias of a document's copies means (#2170, decision 18).
#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    /// Whoever is at its places now.
    Places,
    /// Its number: it left without places, or they are gone.
    Number,
    /// One copy's places and another's number: nobody where they are two.
    Both,
}

/// What an alias of an answer reads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reads {
    Somebody,
    /// The people it stood for are apart.
    Nobody,
    /// One of them isn't replaced, or was again since: only the app says
    /// whether they are still one.
    Unsaid,
}

impl Written {
    /// What counts for `alias`. Every check of whom it means asks here.
    fn by(&self, alias: &str) -> By {
        let placed = self.placed.contains(alias) && !self.gone.contains(alias);
        match (placed, self.numbered.contains(alias)) {
            (true, false) => By::Places,
            (true, true) => By::Both,
            (false, _) => By::Number,
        }
    }

    fn holds(&mut self, slots: &Slots) {
        for (highest, slot) in self.highest.iter_mut().zip(slots) {
            *highest = (*highest).max(number_of(slot).unwrap_or_default());
        }
    }

    /// It shows `slots` now: the place of an alias is gone where its name
    /// stands again. Shown again, it may be a new one, or back by a Redo.
    fn shows(&mut self, slots: &Slots) {
        for ((_, alias), people) in &self.sent {
            if !self.placed.contains(alias) {
                continue;
            }
            let at = slots.iter().zip(self.names);
            let at = at.filter(|(_, one)| people.contains_key(one));
            let at: Vec<_> = at.map(|(slot, _)| slot).collect();
            if at.iter().any(|slot| number_of(slot).is_none()) {
                self.numbered.insert(alias.clone());
            }
            if at.iter().all(|slot| number_of(slot).is_none()) {
                self.gone.insert(alias.clone());
            } else if at.contains(&alias) {
                self.gone.remove(alias);
            }
        }
    }

    /// Whom `alias` stood for in its copies, else in those by the names of
    /// `project`.
    fn stood(&self, alias: &str, project: &Option<String>) -> Option<&BTreeMap<usize, Number>> {
        let of = |project: &Option<String>| self.sent.get(&(project.clone(), alias.to_owned()));
        of(&None).or_else(|| of(project))
    }

    /// What `alias` of an answer reads where this shows `slots`; none where it
    /// never left.
    fn reads(&self, alias: &str, project: &Option<String>, slots: &Slots) -> Option<Reads> {
        let people = self.stood(alias, project)?;
        let shown = slots.iter().zip(self.names);
        let shown = shown.filter_map(|(slot, who)| Some((number_of(slot), people.get(&who)?)));
        let shown: Vec<_> = shown.collect();
        // Only the app knows who is still one by their numbers, and whether the
        // number is who is at the places.
        let moved = shown.iter().any(|(n, _)| *n != number_of(alias));
        let by = self.by(alias);
        if people.len() > 1 && (shown.is_empty() || by == By::Number) || moved && by == By::Both {
            return Some(Reads::Unsaid);
        }
        // Somebody else may be the kept one since.
        let one = shown
            .first()
            .map_or(number_of(alias), |(number, _)| *number);
        let is_one = one.is_some() && shown.iter().all(|(number, _)| *number == one);
        Some(if people.len() == 1 || is_one {
            Reads::Somebody
        } else if (shown.iter()).all(|(number, last)| number.is_some_and(|one| one <= **last)) {
            Reads::Nobody
        } else {
            Reads::Unsaid
        })
    }

    /// The numbers that are now where `alias` stood.
    fn at(&self, alias: &str, project: &Option<String>, slots: &Slots) -> BTreeSet<Number> {
        let people = self.stood(alias, project);
        let slots = slots.iter().zip(self.names);
        let slots = slots.filter(|(_, one)| people.is_some_and(|people| people.contains_key(one)));
        slots.filter_map(|(slot, _)| number_of(slot)).collect()
    }

    /// The numbers that `alias` means now; none where it never left.
    fn there(&self, alias: &str, project: &Option<String>, slots: &Slots) -> BTreeSet<Number> {
        let number = number_of(alias).filter(|_| self.stood(alias, project).is_some());
        let mut there = match self.by(alias) {
            By::Places => return self.at(alias, project, slots),
            By::Number => BTreeSet::new(),
            By::Both => self.at(alias, project, slots),
        };
        there.extend(number);
        there
    }

    /// Whether `name` is somebody else than all whom `alias` may mean: who are
    /// where it stood, and where its number counts, that one. Not where one was
    /// replaced again since: after a merge and an Undo the first numbers stay
    /// one, a known limit, unless `changed`: a move alone made it read `name`.
    fn is_else(
        &self,
        name: usize,
        alias: &str,
        project: &Option<String>,
        slots: &Slots,
        changed: bool,
    ) -> bool {
        let Some(people) = self.stood(alias, project) else {
            return false;
        };
        let mut there = self.at(alias, project, slots);
        let his = slots.iter().zip(self.names).filter(|(_, one)| *one == name);
        let his: BTreeSet<_> = his.filter_map(|(slot, _)| number_of(slot)).collect();
        let last = people.values().min();
        let since = (self.highest.iter().zip(self.names))
            .filter(|(_, one)| *one == name || people.contains_key(one))
            .any(|(number, _)| Some(number) > last);
        if there.is_empty() {
            return false;
        }
        there.extend(self.there(alias, project, slots));
        (!since || changed) && !his.is_empty() && there.is_disjoint(&his)
    }
}

/// What one sequence knows from outside the app.
struct World {
    finder: fn(&str) -> Vec<Detection>,
    documents: Vec<Written>,
    projects: Vec<String>,
    /// By the tag that its text starts with.
    replies: Vec<Pasted>,
    /// Whom each alias of a reply read at the last look, by what shows it.
    read: BTreeMap<(String, usize, String), usize>,
    /// A document went elsewhere with the last step.
    moved: bool,
    /// Whom each number stood for.
    whose: BTreeMap<Number, BTreeSet<usize>>,
    /// The people a merge ever joined: each has the first of them.
    one: [usize; 6],
    /// The names that each Project and Unfiled document had at the last look,
    /// and those forgotten there, which no reply there reads (#2170, decision
    /// 19).
    known: BTreeMap<String, BTreeSet<Number>>,
    forgotten: BTreeMap<String, BTreeSet<Number>>,
    /// Somebody was forgotten: a reply may restore them no more.
    forgot: bool,
    reached: Reached,
}

/// What sequences did, so a generator that stops reaching something fails.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reached {
    pub copies: usize,
    pub refusals: usize,
    pub aliases: usize,
    pub restored: usize,
    pub paged: usize,
    pub saved: usize,
    pub cancels: usize,
    pub moves_undone: usize,
    pub projects_deleted: usize,
    pub merges: usize,
    pub renames: usize,
    pub forgets: usize,
}

impl Reached {
    fn all(&mut self) -> [&mut usize; 12] {
        [
            &mut self.copies,
            &mut self.refusals,
            &mut self.aliases,
            &mut self.restored,
            &mut self.paged,
            &mut self.saved,
            &mut self.cancels,
            &mut self.moves_undone,
            &mut self.projects_deleted,
            &mut self.merges,
            &mut self.renames,
            &mut self.forgets,
        ]
    }
    /// Every kind of thing was done.
    pub fn check(mut self) {
        assert!(self.all().iter().all(|times| **times > 0), "{self:?}");
    }
    fn add(&mut self, mut other: Self) {
        for (sum, more) in self.all().into_iter().zip(other.all()) {
            *sum += *more;
        }
    }
}

/// Why a sequence failed.
#[derive(Debug)]
pub enum Failure {
    /// It broke a rule: a leak or a wrong name.
    Rule(String),
    /// The app panicked: always fatal.
    Panic(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rule(why) => f.write_str(why),
            Self::Panic(why) => write!(f, "panicked: {why}"),
        }
    }
}

/// The clipboard before a copy.
const BEFORE: &str = "before";

/// A sequence's window, until its next restart.
struct Run<'a, D: Driver> {
    app: &'a mut D,
    world: &'a mut World,
}

impl<D: Driver> Run<'_, D> {
    /// Pauses end: edits are scanned and what waits is written.
    fn settle(&mut self) {
        for millis in [1600, 800, 800] {
            self.app.pass(millis);
            self.park();
        }
    }

    /// Work under way is done, and a question that comes with it is
    /// cancelled.
    fn park(&mut self) {
        self.app.park();
        while self.app.question() {
            self.app.answer("Cancel");
            self.app.park();
        }
    }

    fn id(&self, document: usize) -> VaultId {
        self.world.documents[document].id.clone()
    }

    fn show(&mut self, document: usize) -> Option<D::View> {
        let id = self.id(document);
        self.app.show(&id)
    }

    /// The Projects there are, in the order they were first seen: their ids
    /// are random, and a sequence runs the same each time.
    fn projects(&mut self) -> Vec<String> {
        let there = self.app.vault().projects().into_iter();
        let there: Vec<String> = there.map(|project| project.id).collect();
        let seen = &mut self.world.projects;
        seen.retain(|id| there.contains(id));
        for id in there {
            if !seen.contains(&id) {
                seen.push(id);
            }
        }
        seen.clone()
    }

    /// The Project that `document` is in, as stored.
    fn project(&mut self, document: usize) -> Option<String> {
        let id = self.id(document);
        let documents = self.app.vault().documents();
        let stored = documents.into_iter().find(|one| one.id == id.as_str());
        stored.and_then(|one| one.project)
    }

    /// The documents whose names `document` shares, itself with them.
    fn beside(&mut self, document: usize) -> Vec<usize> {
        let project = self.project(document);
        let all = 0..self.world.documents.len();
        all.filter(|other| {
            *other == document || (project.is_some() && self.project(*other) == project)
        })
        .collect()
    }

    /// Where the documents are now. One that went elsewhere brings back a name
    /// forgotten there, if its old place still had it. What was forgotten in the
    /// old place, it doesn't bring.
    fn look(&mut self) -> Result<(), String> {
        let vault = self.app.vault();
        let projects = vault.projects().into_iter();
        let mut owners: Vec<_> = projects.map(|project| Owner::Project(project.id)).collect();
        let mut went = Vec::new();
        for document in 0..self.world.documents.len() {
            let id = self.id(document).to_string();
            let now = self.project(document).unwrap_or_else(|| id.clone());
            if now == id {
                owners.push(Owner::Document(id));
            }
            let was = &mut self.world.documents[document].owner;
            if *was != now {
                went.push((std::mem::replace(was, now.clone()), now));
            }
        }
        self.world.moved = !went.is_empty();
        let World {
            known, forgotten, ..
        } = &mut *self.world;
        let of = |all: &BTreeMap<String, BTreeSet<Number>>, owner: &String| {
            all.get(owner).cloned().unwrap_or_default()
        };
        let went: Vec<_> = went
            .into_iter()
            .map(|(was, now)| (of(known, &was), of(forgotten, &was), now))
            .collect();
        for (_, gone, now) in &went {
            let new = gone.difference(&of(known, now)).copied().collect();
            // An Unfiled document has only what it brings.
            match owners
                .iter()
                .any(|one| matches!(one, Owner::Document(id) if id == now))
            {
                true => *forgotten.entry(now.clone()).or_default() = new,
                false => forgotten.entry(now.clone()).or_default().extend(new),
            }
        }
        for (had, gone, now) in &went {
            let forgotten = forgotten.entry(now.clone()).or_default();
            forgotten.retain(|number| gone.contains(number) || !had.contains(number));
        }
        known.clear();
        for owner in owners {
            let names = vault.known(&owner).map_err(|e| e.to_string())?;
            let names = names.names().iter().map(|(number, _)| number).collect();
            let (Owner::Project(id) | Owner::Document(id)) = owner;
            known.insert(id, names);
        }
        Ok(())
    }

    /// It as it would open now.
    fn opened(&mut self, document: usize) -> Result<OpenDocument, String> {
        let id = self.id(document);
        let (record, known) =
            (self.app.vault().open_document(id.as_str())).map_err(|e| e.to_string())?;
        Ok(OpenDocument::opened(&record, known))
    }

    fn stored(&mut self, document: usize) -> Result<Slots, String> {
        read(self.opened(document)?.text())
    }

    /// What its window shows, or what is stored of a closed one.
    fn slots(&mut self, document: usize) -> Result<Slots, String> {
        let id = self.id(document);
        match self.app.view(&id) {
            Some(view) => read(&self.app.text(&view)),
            None => self.stored(document),
        }
    }

    /// The aliases in `document`, each once.
    fn aliases(&mut self, document: usize) -> Vec<String> {
        let mut aliases: Vec<String> = Vec::new();
        for slot in self.slots(document).unwrap_or_default() {
            if name_in(&slot) == Ok(None) && !aliases.contains(&slot) {
                aliases.push(slot);
            }
        }
        aliases
    }

    fn step(&mut self, op: Op) -> Result<(), String> {
        let document = op.a as usize % DOCUMENTS.len();
        let pick = op.b as usize;
        match op.kind {
            Mark => {
                if let Some(view) = self.show(document) {
                    let text = self.app.text(&view);
                    let (range, slot) = slots_of(&text)?[pick % 6].clone();
                    if let Some(name) = name_in(slot)? {
                        self.app.mark(&view, range, NAMES[name].1);
                    }
                }
            }
            Cancel => {
                if self.app.cancel_offered() {
                    self.app.cancel();
                    self.world.reached.cancels += 1;
                }
            }
            Undo | Redo => {
                if let Some(view) = self.show(document) {
                    self.app.travel(&view, op.kind == Undo);
                }
            }
            Scan => {
                if let Some(view) = self.show(document)
                    && self.app.can_scan(&view)
                {
                    let found = (self.world.finder)(&self.app.real_text(&view));
                    self.app.scan(&view, found);
                }
            }
            Apply => {
                if let Some(view) = self.show(document) {
                    self.app.replace_all(&view);
                }
            }
            Save => self.settled()?,
            Move => {
                let mut places = vec![None];
                places.extend(self.projects().into_iter().map(Some));
                let to = places[pick % places.len()].clone();
                let id = self.id(document);
                self.app.move_document(&id, to);
            }
            MoveNew => {
                let id = self.id(document);
                self.app.move_to_new_project(&id);
            }
            UndoMove => {
                self.world.reached.moves_undone += usize::from(self.app.undo_move_offered());
                self.app.undo_move();
            }
            DeleteProject => {
                let projects = self.projects();
                if !projects.is_empty() {
                    let project = &projects[pick % projects.len()];
                    let empty = self.app.delete_project(project);
                    self.app.park();
                    if self.app.question() {
                        self.app
                            .answer(if empty { "Delete" } else { "Move to Unfiled" });
                        self.world.reached.projects_deleted += 1;
                    }
                }
            }
            PasteReply => {
                if let Some(view) = self.show(document)
                    && let Some(reply) = self.reply_to(document)
                {
                    self.app.set_clipboard(&reply);
                    self.app.paste_reply(&view);
                }
            }
            Close | Reopen => {
                let id = self.id(document);
                self.app.close(&id);
                if op.kind == Reopen {
                    self.park();
                    self.show(document);
                }
            }
            Restart | CutDelete => unreachable!("run by the sequence"),
            CopyOut | ReplaceAndCopy => self.copy(document, op.kind == ReplaceAndCopy)?,
            CopyText => {
                if let Some(view) = self.show(document) {
                    let stored = self.stored(document)?;
                    self.app.set_clipboard(BEFORE);
                    self.app.copy_text(&view);
                    self.settle();
                    let copied = self.app.clipboard();
                    if copied != BEFORE {
                        self.sent(document, None, &read(&copied)?, Some(&stored))?;
                    }
                }
            }
            ReplaceClipboard => self.replace_clipboard(document)?,
            Merge => self.merge(document, pick),
            Rename => self.rename(document, pick),
            Forget => self.forget(document, pick)?,
        }
        if op.park {
            self.park();
        }
        self.check()
    }

    /// Same as: all of one name of `document` is another of its category.
    fn merge(&mut self, document: usize, pick: usize) {
        let Some(view) = self.show(document) else {
            return;
        };
        let slots = self.slots(document).unwrap_or_default();
        let names = self.world.documents[document].names;
        let of = |alias: &String| -> Vec<usize> {
            let at = slots.iter().zip(names).filter(|(slot, _)| *slot == alias);
            at.map(|(_, name)| name).collect()
        };
        let aliases = self.aliases(document);
        if aliases.is_empty() {
            return;
        }
        let from = &aliases[pick % aliases.len()];
        let category = |alias: &String| NAMES[of(alias)[0]].1;
        let others: Vec<_> = (aliases.iter())
            .filter(|other| *other != from && category(other) == category(from))
            .collect();
        if others.is_empty() {
            return;
        }
        let into = others[pick / 2 % others.len()];
        if !self.app.merge(&view, from, into) {
            return;
        }
        // Whoever else shows under these numbers elsewhere goes with them.
        for person in of(from) {
            self.join(person, of(into)[0]);
        }
        self.world.reached.merges += 1;
    }

    fn join(&mut self, a: usize, b: usize) {
        let one = &mut self.world.one;
        let (a, b) = (one[a], one[b]);
        for person in one {
            if *person == a {
                *person = b;
            }
        }
    }

    /// Renames one of `document`'s names; past the sixth pick, a reply written
    /// before that is pasted.
    fn rename(&mut self, document: usize, pick: usize) {
        let aliases = self.aliases(document);
        let Some(view) = self.show(document).filter(|_| !aliases.is_empty()) else {
            return;
        };
        let earlier = (pick >= 6).then(|| self.reply_to(document)).flatten();
        let alias = &aliases[pick % aliases.len()];
        if self.app.rename(&view, alias, CUSTOM[pick % CUSTOM.len()]) {
            self.world.reached.renames += 1;
        }
        if let Some(reply) = earlier {
            self.app.set_clipboard(&reply);
            self.app.paste_reply(&view);
        }
    }

    /// Forgets a name of `document`'s Project in its list, and all it is one
    /// with.
    fn forget(&mut self, document: usize, pick: usize) -> Result<(), String> {
        let aliases = self.aliases(document);
        let project = self.project(document);
        let Some(project) = project.filter(|_| !aliases.is_empty()) else {
            return Ok(());
        };
        let alias = &aliases[pick % aliases.len()];
        // What waits is written first: a document in the middle of a move is
        // in neither place.
        self.settle();
        self.look()?;
        if self.project(document).as_ref() != Some(&project) {
            return Ok(());
        }
        let number = number_of(alias).expect("an alias has a number");
        let owner = Owner::Project(project.clone());
        let known = self.app.vault().known(&owner).map_err(|e| e.to_string())?;
        let names = known.names();
        let all: BTreeSet<Number> = (names.iter())
            .map(|(one, _)| one)
            .filter(|one| names.root(*one) == names.root(number))
            .collect();
        if !self.app.forget(&project, number) {
            return Ok(());
        }
        self.world.reached.forgets += 1;
        self.world.forgot = true;
        for member in self.beside(document) {
            for (at, slot) in self.slots(member)?.iter().enumerate() {
                if number_of(slot).is_some_and(|number| all.contains(&number)) {
                    self.world.documents[member].forgotten.insert(at);
                }
            }
        }
        let forgotten = self.world.forgotten.entry(project).or_default();
        forgotten.extend(all);
        Ok(())
    }

    /// A reply with the aliases that `document` shows.
    fn reply_to(&mut self, document: usize) -> Option<String> {
        let slots = self.slots(document).ok()?;
        let project = self.project(document);
        let written = &self.world.documents[document];
        let (mut due, mut nobodys) = (BTreeSet::new(), BTreeSet::new());
        for slot in &slots {
            match written.reads(slot, &project, &slots) {
                Some(Reads::Somebody) => due.insert(slot.clone()),
                Some(Reads::Nobody) => nobodys.insert(slot.clone()),
                Some(Reads::Unsaid) | None => false,
            };
        }
        if slots.iter().all(|slot| name_in(slot) != Ok(None)) {
            return None;
        }
        let reply = written_with(&format!("Reply {}", self.world.replies.len()), &slots);
        self.world.replies.push(Pasted {
            document,
            slots,
            due,
            nobodys,
            asked: BTreeSet::new(),
            arrived: false,
        });
        Some(reply)
    }

    fn copy(&mut self, document: usize, replace: bool) -> Result<(), String> {
        let Some(view) = self.show(document) else {
            return Ok(());
        };
        self.app.set_clipboard(BEFORE);
        let replace = replace && self.app.copy_replaces_first(&view);
        match replace {
            true => self.app.replace_and_copy(&view),
            false => self.app.copy_for_ai(&view),
        }
        self.settle();
        let copied = self.app.clipboard();
        if copied == BEFORE {
            self.world.reached.refusals += 1;
            return match self.app.to_decide(&view) {
                true => Ok(()),
                false => Err(format!(
                    "Copy for AI of document {document} is refused with nothing to decide: {:?}",
                    self.app.refusal(&view)
                )),
            };
        }
        self.world.reached.copies += 1;
        // Whoever is found there has only ever been answered with Replace.
        let found = !(self.world.finder)(ENDS[document]).is_empty();
        let surname = SURNAMES.iter().find(|one| copied.contains(**one));
        if let Some(surname) = surname.filter(|_| found) {
            return Err(format!(
                "Copy for AI leaked a form of {surname} of document {document}: {copied:?}"
            ));
        }
        let copied = read(&copied)?;
        self.check_known("Copy for AI", document, &copied)?;
        self.sent(document, None, &copied, Some(&copied))
    }

    /// Replace Known Names in Clipboard, over the letter as written.
    fn replace_clipboard(&mut self, document: usize) -> Result<(), String> {
        let Some(view) = self.show(document) else {
            return Ok(());
        };
        let names = self.world.documents[document].names;
        let slots: Vec<String> = (names.iter()).map(|n| NAMES[*n].0.to_string()).collect();
        let written = written_with("Clip", &slots);
        self.settle();
        self.app.set_clipboard(&written);
        self.app.replace_clipboard(&view);
        self.settle();
        let copied = self.app.clipboard();
        if copied == written {
            self.world.reached.refusals += 1;
            return Ok(());
        }
        let copied = read(&copied)?;
        self.check_aliased("the clipboard", document, &copied, Self::stored)?;
        let project = self.project(document);
        self.sent(document, project, &copied, None)
    }

    /// `copied` left `document`, or by the names of `project` alone. Its
    /// aliases have places where `stored` has them, too: not those that an Undo
    /// brought back and no save has stored yet, nor the clipboard's.
    fn sent(
        &mut self,
        document: usize,
        project: Option<String>,
        copied: &Slots,
        stored: Option<&Slots>,
    ) -> Result<(), String> {
        self.check_slots("a copy", document, copied)?;
        let last = (self.world.whose.last_key_value()).map_or(0, |(number, _)| *number);
        let Written {
            names,
            sent,
            placed,
            numbered,
            ..
        } = &mut self.world.documents[document];
        for (at, (alias, name)) in copied.iter().zip(names).enumerate() {
            if number_of(alias).is_some() {
                let stood = sent.entry((project.clone(), alias.clone())).or_default();
                stood.insert(*name, last);
                match stored.is_some_and(|stored| stored[at] == *alias) {
                    true => placed.insert(alias.clone()),
                    false => numbered.insert(alias.clone()),
                };
            }
        }
        Ok(())
    }

    /// Nothing that left `document` checked has a name that a scan finds, or
    /// that [`Self::check_aliased`] knows.
    fn check_known(&mut self, what: &str, document: usize, copied: &Slots) -> Result<(), String> {
        for slot in copied {
            if !(self.world.finder)(slot).is_empty() {
                return Err(format!("{what} leaked {slot} of document {document}"));
            }
        }
        self.check_aliased(what, document, copied, Self::slots)
    }

    /// Nor a name with an alias in a document beside it, as `slots` reads that.
    fn check_aliased(
        &mut self,
        what: &str,
        document: usize,
        copied: &Slots,
        slots: fn(&mut Self, usize) -> Result<Slots, String>,
    ) -> Result<(), String> {
        for other in self.beside(document) {
            let slots = slots(self, other)?;
            let Written {
                names, forgotten, ..
            } = &self.world.documents[other];
            for (at, slot) in slots.iter().enumerate() {
                let name = NAMES[names[at]].0;
                if name_in(slot)?.is_none()
                    && !forgotten.contains(&at)
                    && copied.iter().any(|slot| slot == name)
                {
                    return Err(format!(
                        "{what} leaked {name} of document {document}, which is {slot} in document {other}"
                    ));
                }
            }
        }
        Ok(())
    }

    /// Each of `slots` has its own name or an alias, and no number is two
    /// people's.
    fn check_slots(&mut self, what: &str, document: usize, slots: &Slots) -> Result<(), String> {
        let names = self.world.documents[document].names;
        for (slot, name) in slots.iter().zip(names) {
            match name_in(slot)? {
                Some(shown) if shown == name => {}
                Some(shown) => {
                    return Err(format!(
                        "{what} of document {document} names {} for {}",
                        NAMES[shown].0, NAMES[name].0
                    ));
                }
                None => {
                    let number = number_of(slot).expect("an alias has a number");
                    self.world.reached.aliases += 1;
                    let whose = self.world.whose.entry(number).or_default();
                    whose.insert(name);
                    let one: BTreeSet<_> = whose.iter().map(|who| self.world.one[*who]).collect();
                    if one.len() > 1 {
                        return Err(format!(
                            "{what} of document {document} calls two people {slot}: {:?}",
                            whose.iter().map(|who| NAMES[*who].0).collect::<Vec<_>>()
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn check(&mut self) -> Result<(), String> {
        self.look()?;
        for document in 0..self.world.documents.len() {
            let shown = self.slots(document)?;
            let stored = self.stored(document)?;
            self.world.documents[document].shows(&shown);
            self.world.documents[document].holds(&shown);
            self.world.documents[document].holds(&stored);
            for (what, slots) in [("the window", &shown), ("the record", &stored)] {
                self.check_slots(what, document, slots)?;
            }
            // An alias may know its words again and show nothing of it.
            let id = self.id(document);
            let window = self.app.view(&id).map(|view| self.app.named_text(&view));
            let window = window.map(|text| read(&text)).transpose()?;
            let record = read(&self.opened(document)?.real_text())?;
            for (what, slots) in [
                ("the window", Some(shown)),
                ("the record", Some(stored)),
                ("an alias in the window", window),
                ("an alias in the record", Some(record)),
            ] {
                let Some(slots) = slots else { continue };
                for at in &self.world.documents[document].forgotten {
                    if name_in(&slots[*at])?.is_some() {
                        return Err(format!(
                            "{what} of document {document} has {} again, which was forgotten",
                            slots[*at]
                        ));
                    }
                }
            }
        }
        if let Some((id, reply, restored)) = self.app.reply_page() {
            self.world.reached.paged += 1;
            self.check_reply("the Reply page", &id, &reply, &restored)?;
        }
        let vault = self.app.vault();
        for reply in vault.replies() {
            let (reply, mut known) = vault.open_reply(&reply.id).map_err(|e| e.to_string())?;
            let restored = RestoredReply::of(&mut known, &reply.open()).text;
            self.world.reached.saved += 1;
            self.check_reply("a saved reply", &reply.id, &reply.markdown, &restored)?;
        }
        Ok(())
    }

    /// `restored` has for each alias of `reply` whose it is, or itself.
    fn check_reply(
        &mut self,
        what: &str,
        id: &str,
        reply: &str,
        restored: &str,
    ) -> Result<(), String> {
        let tag = tag_of(reply)?;
        let document = self.world.replies[tag].document;
        // It is read anew each time: as its document shows them, or as it is
        // stored. One to a document in a Project is the Project's, and once
        // that document has left, the others there say who is meant.
        let owner = self.app.vault().replies().into_iter();
        let owner = owner.filter(|one| one.id == id).map(|one| one.owner).next();
        let project = self.project(document);
        let stays =
            !matches!(&owner, Some(ReplyOwner::Project(id)) if project.as_ref() != Some(id));
        let judges = match &owner {
            Some(ReplyOwner::Project(id)) if !stays => (0..self.world.documents.len())
                .filter(|one| self.project(*one).as_ref() == Some(id))
                .collect(),
            _ => vec![document],
        };
        let left = [&judges[..], &[document]].concat();
        let mut shown = Vec::new();
        for one in std::iter::once(document).chain(judges) {
            let project = self.project(one);
            shown.push((one, project.clone(), self.slots(one)?));
            shown.push((one, project, self.stored(one)?));
        }
        let here = match &owner {
            Some(ReplyOwner::Project(id)) => Some(id.clone()),
            Some(ReplyOwner::Document(_)) => Some(self.world.documents[document].owner.clone()),
            None => None,
        };
        let forgotten = here.and_then(|owner| self.world.forgotten.get(&owner).cloned());
        let forgotten = forgotten.unwrap_or_default();
        // Where it sent no copy itself, all of its Project's say who is meant:
        // of the one the reply is in, with what the clipboard had there.
        let (near, of) = match owner {
            Some(ReplyOwner::Project(id)) if !stays => (left, Some(id)),
            _ => (self.beside(document), project),
        };
        let unread = match self.world.replies[tag].asked.is_empty() {
            true => BTreeSet::new(),
            false => self.unread(id)?,
        };
        let mut beside = Vec::new();
        for one in near {
            beside.push((one, of.clone(), self.stored(one)?));
            beside.push((one, of.clone(), self.slots(one)?));
        }
        let Pasted {
            slots,
            due,
            nobodys,
            asked,
            arrived,
            ..
        } = &self.world.replies[tag];
        let mut now_asked = BTreeSet::new();
        let documents = &self.world.documents;
        for (slot, now) in slots.iter().zip(read(restored)?) {
            let shown = (shown.iter())
                .map(|(one, project, slots)| (&documents[*one], project, slots))
                .collect::<Vec<Shown>>();
            let is_nobody = |(one, project, slots): &Shown| {
                one.reads(slot, project, slots) == Some(Reads::Nobody)
            };
            let unsaid = |(one, project, slots): &Shown| {
                (one.reads(slot, project, slots)).is_some_and(|reads| reads != Reads::Somebody)
            };
            let own = (documents[document].sent).contains_key(&(None, slot.clone()));
            let copies = beside.iter().filter(|_| !own);
            let copies = copies.map(|(one, project, slots)| (&documents[*one], project, slots));
            let copies: Vec<Shown> = copies.collect();
            // One of them says that it is nobody, stored as well as shown.
            let nobody_beside = stays && copies.chunks(2).any(|one| one.iter().all(is_nobody));
            let elsewhere = || {
                let copies = copies.iter().step_by(2).copied();
                let there = |(one, project, slots): Shown| one.there(slot, project, slots);
                copies.clone().any(|one| unsaid(&one))
                    || copies.flat_map(there).collect::<BTreeSet<_>>().len() > 1
            };
            // All that answer for it and whose copies held it.
            let all = |wrong: &dyn Fn(&Shown) -> bool| {
                let held = |(one, project, _): &&Shown| one.stood(slot, project).is_some();
                let mut held = shown[2..].iter().filter(held).peekable();
                held.peek().is_some() && held.all(wrong)
            };
            let Some(number) = number_of(slot) else {
                if *slot != now {
                    return Err(format!(
                        "{what} to document {document} turned {slot} into {now}"
                    ));
                }
                continue;
            };
            let Some(name) = name_in(&now)? else {
                let two = shown.iter().any(unsaid) || elsewhere();
                let waits = asked.contains(slot) && unread.contains(slot);
                if due.contains(slot) && !self.world.forgot && !two && !waits {
                    return Err(format!(
                        "{what} to document {document} restores no one for {slot}"
                    ));
                }
                if two && !arrived {
                    now_asked.insert(slot.clone());
                }
                continue;
            };
            // The document that it answers says it first, wherever it is.
            let says = shown[..2].iter().all(|(one, project, slots)| {
                let there = one.stood(slot, project);
                there.is_some_and(|people| people.contains_key(&name))
                    && one.reads(slot, project, slots) == Some(Reads::Somebody)
            });
            if nobodys.contains(slot) {
                return Err(format!(
                    "{what} to document {document} names {now} for {slot}, which stood for two people"
                ));
            }
            if !self.world.forgot && !says && (nobody_beside || all(&is_nobody)) {
                return Err(format!(
                    "{what} to document {document} names {name} for {slot}, who are two people now",
                    name = NAMES[name].0
                ));
            }
            let read = self.world.read.get(&(what.into(), tag, slot.clone()));
            let changed = self.world.moved && read.is_some_and(|read| *read != name);
            let is_else =
                |(one, project, slots): &Shown| one.is_else(name, slot, project, slots, changed);
            // The document it answers may have left with that name there.
            let is_his = shown[..2].iter().any(|(one, _, slots)| {
                let mut there = slots.iter().zip(one.names);
                there.any(|(alias, who)| who == name && number_of(alias) == Some(number))
            });
            if !self.world.forgot && !is_his && all(&is_else) {
                return Err(format!(
                    "{what} to document {document} names {name} for {slot}, who is not there now",
                    name = NAMES[name].0
                ));
            }
            self.world.reached.restored += 1;
            let read = &mut self.world.read;
            read.insert((what.into(), tag, slot.clone()), name);
            let whose = &self.world.whose[&number];
            let one = &self.world.one;
            if !whose.iter().any(|who| one[*who] == one[name]) {
                return Err(format!(
                    "{what} to document {document} names {now} for {slot}, which is {:?}: {reply:?} as {restored:?}",
                    whose.iter().map(|who| NAMES[*who].0).collect::<Vec<_>>()
                ));
            }
            // Whoever has the places by now is read there; without any, or once
            // its document left, the number says who it was.
            let own = shown[..2].iter().filter(|_| own && stays);
            let means = own.chain(&copies);
            let mut means: BTreeSet<_> = means
                .flat_map(|(one, project, slots)| one.there(slot, project, slots))
                .collect();
            if means.is_empty() {
                means.insert(number);
            }
            if means.is_subset(&forgotten) {
                return Err(format!(
                    "{what} to document {document} restores {now}, which was forgotten"
                ));
            }
        }
        let reply = &mut self.world.replies[tag];
        reply.asked.extend(now_asked);
        reply.arrived = true;
        Ok(())
    }

    /// The aliases of a saved reply that mdoc asks the user about.
    fn unread(&mut self, id: &str) -> Result<BTreeSet<String>, String> {
        let (reply, mut known) = (self.app.vault().open_reply(id)).map_err(|e| e.to_string())?;
        let unread = known.project().unread(&reply.open()).into_iter();
        Ok(unread.map(|at| reply.markdown[at].to_owned()).collect())
    }

    /// Everything that waits is done: each document would open again as it
    /// shows.
    fn settled(&mut self) -> Result<(), String> {
        self.settle();
        self.check()?;
        for document in 0..self.world.documents.len() {
            let (shown, stored) = (self.slots(document)?, self.stored(document)?);
            if shown != stored {
                return Err(format!(
                    "document {document} shows {shown:?} and is stored as {stored:?}"
                ));
            }
        }
        Ok(())
    }
}

/// Run `ops` in `folder`, empty, from three documents just opened.
pub fn run_in<L: Launcher>(
    app: &mut L,
    folder: &Path,
    finder: fn(&str) -> Vec<Detection>,
    ops: &[Op],
) -> Result<Reached, String> {
    // A step's crash stops at a write, and no power cut is played.
    mdoc_vault::skip_disk_sync();
    let root = folder.join("vault");
    let mut world = World {
        finder,
        documents: Vec::new(),
        projects: Vec::new(),
        replies: Vec::new(),
        read: BTreeMap::new(),
        moved: false,
        whose: BTreeMap::new(),
        one: [0, 1, 2, 3, 4, 5],
        known: BTreeMap::new(),
        forgotten: BTreeMap::new(),
        forgot: false,
        reached: Reached::default(),
    };
    // Each launch's steps, and the one that ends it.
    let mut launches = Vec::new();
    let mut rest = ops;
    while let Some(at) = (rest.iter()).position(|op| matches!(op.kind, Restart | CutDelete)) {
        launches.push((&rest[..at], Some(rest[at])));
        rest = &rest[at + 1..];
    }
    launches.push((rest, None));
    for (ops, last) in launches {
        let mut app = app.launch(&root);
        if world.documents.is_empty() {
            for (at, names) in DOCUMENTS.into_iter().enumerate() {
                let slots: Vec<_> = names.iter().map(|n| NAMES[*n].0.to_string()).collect();
                let path = folder.join(format!("letter{at}.md"));
                let text = written_with(&format!("Letter {at}"), &slots) + ENDS[at];
                std::fs::write(&path, text).unwrap();
                world.documents.push(Written {
                    id: app.open_file(&path),
                    names,
                    sent: BTreeMap::new(),
                    placed: BTreeSet::new(),
                    numbered: BTreeSet::new(),
                    gone: BTreeSet::new(),
                    highest: [0; 6],
                    forgotten: BTreeSet::new(),
                    owner: String::new(),
                });
            }
        }
        let mut this = Run {
            app: &mut app,
            world: &mut world,
        };
        this.park();
        this.check()?;
        for op in ops {
            let result = this.step(*op);
            result.map_err(|why| format!("after {}: {why}", print(&[*op])))?;
        }
        this.settled()?;
        if let Some(last) = last {
            let projects = this.projects();
            app.quit();
            if last.kind == CutDelete && !projects.is_empty() {
                let project = &projects[last.b as usize % projects.len()];
                (cut_delete(&root, project, 1 + last.a as usize))
                    .map_err(|why| format!("after {}: {why}", print(&[last])))?;
            }
        }
    }
    Ok(world.reached)
}

/// Deletes `project` of the Vault in `root`, its documents going to
/// Unfiled, with a crash at write `stop` of it. Opened again, the Vault
/// holds every record as it was, byte for byte, or no record of the
/// Project or its replies and every document, none of them in it.
pub fn cut_delete(root: &Path, project: &str, stop: usize) -> Result<(), String> {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    /// The records under `dir`, but the manifest, the device's, whose
    /// numbers a delete that stops has perhaps spent, the lock and temp files.
    pub fn files(dir: &Path, found: &mut BTreeMap<std::path::PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                files(&path, found);
            } else if !["manifest", "device", "."]
                .iter()
                .any(|n| name.starts_with(n))
            {
                found.insert(path.clone(), std::fs::read(&path).unwrap());
            }
        }
    }
    let read = || {
        let mut found = BTreeMap::new();
        files(root, &mut found);
        found
    };
    // Counts from the delete on: none of an open's writes.
    let left = Arc::new(AtomicUsize::new(usize::MAX));
    let steps = left.clone();
    let hook =
        Arc::new(
            move |_: &mdoc_vault::WriteStep<'_>| match steps.fetch_sub(1, Ordering::SeqCst) {
                1 => mdoc_vault::Fault::Crash,
                _ => mdoc_vault::Fault::Continue,
            },
        );
    let vault = mdoc_vault::Vault::open_with_hook(root, &[3; 32], hook).unwrap();
    let documents = vault.documents().len();
    let mut goes = vec![project.to_string()];
    goes.extend(vault.replies_of_project(project));
    let before = read();
    left.store(stop, Ordering::SeqCst);
    drop(vault.discard_project(project, mdoc_vault::ProjectDocuments::MoveToUnfiled, None));
    drop(vault);
    let vault = mdoc_vault::Vault::open(root, &[3; 32]).unwrap();
    let after = read();
    if after == before {
        return Ok(());
    }
    let of_it = (after.keys())
        .filter(|path| goes.iter().any(|id| path.to_string_lossy().contains(id)))
        .count();
    let inside = vault.documents_in(Some(project)).len();
    match of_it == 0 && inside == 0 && vault.documents().len() == documents {
        true => Ok(()),
        false => Err(format!(
            "a Project's delete cut short is half done: {of_it} of its records and {inside} documents left"
        )),
    }
}

/// Runs a seed's steps in one app.
pub type Runs<'a> = &'a dyn Fn(u64, &[Op]) -> Result<Reached, Failure>;

/// `ops` with every step left out that breaking `rule` does not need, and
/// the rest made plain where they can be. A shorter sequence that breaks
/// another rule is not this find's.
pub fn shrink(run: Runs, seed: u64, ops: Vec<Op>, rule: &str, until: Instant) -> Vec<Op> {
    let fails = |ops: &[Op]| {
        if Instant::now() >= until {
            return false;
        }
        match run(seed, ops) {
            Ok(_) => false,
            Err(Failure::Rule(why)) => rule_of(&why) == rule,
            Err(why) => panic!(
                "seed {seed}, shrinking: {why}\n\n({seed}, &[{}])",
                print(ops)
            ),
        }
    };
    let mut ops = ops;
    let mut chunk = ops.len().div_ceil(2);
    loop {
        let mut at = 0;
        let mut shorter = false;
        while at < ops.len() {
            let mut fewer = ops.clone();
            fewer.drain(at..(at + chunk).min(ops.len()));
            if fails(&fewer) {
                ops = fewer;
                shorter = true;
            } else {
                at += chunk;
            }
        }
        if chunk > 1 {
            chunk = chunk.div_ceil(2);
        } else if !shorter || Instant::now() >= until {
            break;
        }
    }
    for at in 0..ops.len() {
        let plainer: [fn(Op) -> Op; 4] = [
            |op| Op { park: true, ..op },
            |op| Op { a: op.a % 3, ..op },
            |op| Op { b: op.b % 6, ..op },
            |op| Op { b: 0, ..op },
        ];
        for plainer in plainer {
            let mut plain = ops.clone();
            plain[at] = plainer(ops[at]);
            if plain != ops && fails(&plain) {
                ops = plain;
            }
        }
    }
    ops
}

/// A rule a search found broken, under the first sequence that broke it.
pub struct Find {
    pub seed: u64,
    /// What its shortest sequence's failure says.
    pub why: String,
    pub ops: Vec<Op>,
    /// The rule it broke, as [`rule_of`] reads it.
    pub rule: String,
    /// The later seeds that broke the same rule: counted, never shrunk.
    pub more: Vec<u64>,
}

/// The rule a failure names, without the step, people, aliases, numbers and
/// texts of its sequence: what tells one find from another.
pub fn rule_of(why: &str) -> String {
    let why = (why.strip_prefix("after op("))
        .and_then(|rest| rest.split_once("), : "))
        .map_or(why, |(_, why)| why);
    let mut rule = why.split(": ").next().unwrap_or(why).to_string();
    for (name, _) in NAMES {
        rule = rule.replace(name, "a name");
    }
    let alias = |word: &str| {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '_');
        name_in(word) == Ok(None)
    };
    let all = |word: &str, digit: fn(&char) -> bool| {
        let word = word.trim_end_matches(['\'', 's', ',']);
        !word.is_empty() && word.chars().all(|c| digit(&c))
    };
    let words = rule.split(' ').map(|word| match word {
        word if alias(word) => "an alias",
        word if all(word, char::is_ascii_digit) => "N",
        word if word.len() >= 32 && all(word, char::is_ascii_hexdigit) => "an id",
        word => word,
    });
    words.collect::<Vec<_>>().join(" ")
}

/// The finds as the nightly's issue shows them: each with its seed, its
/// failure and its shortest sequence, ready to save as a file.
pub fn print_finds(finds: &[Find]) -> String {
    let mut printed = String::new();
    for find in finds {
        let Find { seed, why, ops, .. } = find;
        printed += &format!("seed {seed}: {why}\n\n({seed}, &[{}])\n", print(ops));
        if !find.more.is_empty() {
            let shown: Vec<String> = (find.more.iter().take(20))
                .map(|seed| seed.to_string())
                .collect();
            printed += &format!(
                "\nThe same rule broke under {} more seeds, not shrunk: {}{}\n",
                find.more.len(),
                shown.join(", "),
                if find.more.len() > shown.len() {
                    ", …"
                } else {
                    ""
                }
            );
        }
        printed += "\n";
    }
    printed
}

/// What a search did.
pub struct Searched {
    /// The sequences it ran, failed ones too.
    pub ran: usize,
    pub reached: Reached,
    pub finds: Vec<Find>,
}

/// Run `most` sequences from `seed` on, or those that start before `until`.
/// Without `report`, fail on the first that breaks a rule, with its
/// shortest form. With it, the nightly's, go on: each rule broken is
/// shrunk once, under the first sequence that broke it, and the finds so
/// far are written to that file each time one is added to.
pub fn search(
    run: Runs,
    seed: u64,
    most: usize,
    until: Option<Instant>,
    shrinking: Duration,
    report: Option<&Path>,
) -> Searched {
    let mut searched = Searched {
        ran: 0,
        reached: Reached::default(),
        finds: Vec::new(),
    };
    let open: Vec<u64> = (recorded().iter().filter(|r| r.open.is_some()))
        .map(|r| r.seed)
        .collect();
    for seed in seed..seed + most as u64 {
        if until.is_some_and(|until| Instant::now() >= until) {
            break;
        }
        // Its failure is pinned, shrunk, while its issue is open.
        if open.contains(&seed) {
            continue;
        }
        let ops = sequence(seed);
        searched.ran += 1;
        let why = match run(seed, &ops) {
            Ok(more) => {
                searched.reached.add(more);
                continue;
            }
            // A panic ends the run, the nightly's too.
            Err(Failure::Panic(why)) => {
                panic!(
                    "seed {seed} panicked: {why}\n\n({seed}, &[{}])",
                    print(&ops)
                )
            }
            Err(Failure::Rule(why)) => why,
        };
        let rule = rule_of(&why);
        if let Some(find) = (searched.finds.iter_mut()).find(|find| find.rule == rule) {
            eprintln!("seed {seed} breaks the rule seed {} broke", find.seed);
            find.more.push(seed);
        } else {
            let ops = shrink(run, seed, ops, &rule, Instant::now() + shrinking);
            let why = match run(seed, &ops) {
                Err(Failure::Rule(why)) if rule_of(&why) == rule => why,
                other => panic!("seed {seed}, shrunk, ends as {other:?}"),
            };
            let find = Find {
                seed,
                why,
                ops,
                rule,
                more: Vec::new(),
            };
            eprintln!("{}", print_finds(std::slice::from_ref(&find)));
            searched.finds.push(find);
        }
        let found = print_finds(&searched.finds);
        match report {
            Some(file) => std::fs::write(file, found).unwrap(),
            None => panic!("{found}"),
        }
    }
    searched
}

/// A sequence of `search/sequences/`, one file each, so two branches
/// that each add one never meet: after its notes (lines starting with `#`),
/// one line as a failure prints it, `(seed, &[op(…), …])`: found to break a
/// rule and fixed since, or, after `open <what its failure says>: `, still
/// breaking one while its issue is open. A file is named after its seed
/// (`672.txt`; `672-2.txt` for another sequence of that seed).
pub struct Recorded {
    pub file: String,
    pub seed: u64,
    pub open: Option<String>,
    pub ops: Vec<Op>,
}

pub fn recorded() -> Vec<Recorded> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/search/sequences");
    let mut files: Vec<_> = (std::fs::read_dir(&folder).expect("the sequences' folder"))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "txt"))
        .collect();
    files.sort();
    (files.iter())
        .map(|path| {
            let file = path.file_name().unwrap().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(path).unwrap();
            let mut lines =
                (text.lines()).filter(|line| !line.trim().is_empty() && !line.starts_with('#'));
            let (Some(line), None) = (lines.next(), lines.next()) else {
                panic!("{file} holds not one sequence");
            };
            let (open, printed) = match line.strip_prefix("open ") {
                Some(rest) => {
                    let (reason, printed) = rest.split_once(": ").unwrap_or_default();
                    (Some(reason.to_string()), printed)
                }
                None => (None, line),
            };
            let (seed, ops) = parse(printed)
                .filter(|(seed, ops)| format!("({seed}, &[{}])", print(ops)) == printed)
                .unwrap_or_else(|| panic!("{file} is not (seed, &[op(…), …])"));
            Recorded {
                file,
                seed,
                open,
                ops,
            }
        })
        .collect()
}

/// `(seed, &[op(Kind, a, b, park), …])`, as [`print`] writes it.
pub fn parse(printed: &str) -> Option<(u64, Vec<Op>)> {
    let (seed, ops) = printed
        .strip_prefix('(')?
        .strip_suffix("])")?
        .split_once(", &[")?;
    let ops = (ops.split("op(").skip(1))
        .map(|step| {
            let fields = step.trim_end().strip_suffix("),")?;
            let [kind, a, b, park] = fields.split(", ").collect::<Vec<_>>()[..] else {
                return None;
            };
            let kind = (WEIGHTS.iter().map(|(kind, _)| *kind).chain([CutDelete]))
                .find(|k| format!("{k:?}") == kind)?;
            Some(op(
                kind,
                a.parse().ok()?,
                b.parse().ok()?,
                park.parse().ok()?,
            ))
        })
        .collect::<Option<_>>()?;
    Some((seed.parse().ok()?, ops))
}
