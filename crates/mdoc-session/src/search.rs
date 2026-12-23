//! A property test for wrong names (#1493): random sequences of mark,
//! cancel, undo, redo, scan, apply, save, move, undo of a move, delete of a
//! Project, paste of a reply, reopen, restart, Copy for AI, merge (Same as),
//! rename to a custom alias and Forget from the Project page. After every
//! step, settled or not, no alias may restore to another person (in a
//! document, in the reply box, in a saved reply), no alias, current or
//! earlier, may name two ids among the open members and their Project, an
//! undone merge leaves every alias naming whom it named before, and no copy
//! may hold a name the document or its Project knows, however an Undo there
//! wrote it out again (#1955, decision 11).
//!
//! What is right is known from outside the app: each document's text is a
//! row of [`CUTS`] with one name between each two, so a text, a copy and a
//! reply are read slot by slot against the names the document was written
//! with, never against the app's own mapping.
//!
//! A copy is read the same way when it leaves: which alias stood for whom
//! is the search's own record ([`Written::handed`]), never the Vault's.
//!
//! An app plays it through [`Driver`]; the desktop's tab shell is the only
//! one until #2048, and its test file says what runs when.
//!
//! - **A failure** prints its seed and its shortest failing sequence, one
//!   line ready to save as a file of its own in `search/sequences/`.
//! - **A rule an open issue breaks** has its file there, its line marked
//!   `open`, while the issue is open.
//! - A reply is always written from the aliases its document shows when it
//!   is pasted. One answering a copy older than a renumbering names what its
//!   aliases name by then, which the app cannot know.
//! - **A name forgotten in a Project** restores nothing there, in a text or
//!   a reply, and restores again after a move back; a move that brings it
//!   there asks first, and its Move answers ([`forgotten`]): whom the
//!   question gives, the text restores no more there.
//! - **A reply's token may restore no one** and pass. How often one does
//!   whose person is known and undisputed is counted ([`Reached::no_one`])
//!   and printed: a number to compare, since a change that restores less
//!   breaks no rule.
use mdoc_pii::{
    Category::{self, Organization, Person},
    Detection, Recognizer,
    restore::RestoreMap,
};
use mdoc_store::document_id::VaultId;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
    time::{Duration, Instant},
};

pub mod driver;
mod forgotten;
pub use driver::{At, Driver, Launcher, NameRow, Said, held};
use driver::{Held as Shows, table_rows};
use forgotten::{Agreed, Due, Places, Shown, landed};

/// Everyone named. No two share a word, so no wording is part of another.
pub const NAMES: [(&str, Category); 6] = [
    ("Anna Petrova", Person),
    ("Boris Ivanov", Person),
    ("Clara Moss", Person),
    ("Northwind Ltd", Organization),
    ("Elm Row LLP", Organization),
    ("Dmitry Orlov", Person),
];

/// The documents, as the names between their cuts. The order differs, so
/// the same people get other aliases in each.
pub const DOCUMENTS: [[usize; 6]; 3] = [[0, 1, 3, 4, 2, 0], [1, 0, 4, 3, 5, 1], [2, 5, 0, 1, 3, 4]];

/// What stands around a text's names. No cut is in a name or an alias.
pub const CUTS: [&str; 7] = [
    " opens with ",
    ", goes on to ",
    ", turns to ",
    ", returns to ",
    ", speaks of ",
    " and closes with ",
    " at last.",
];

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

/// The custom aliases a rename gives. None is a name, a cut or a generated
/// alias.
pub const CUSTOM: [&str; 3] = ["WITNESS", "CLIENT", "COUNSEL"];

/// Which of [`NAMES`] `slot` is, or `None` for an alias.
pub fn name_in(slot: &str) -> Result<Option<usize>, String> {
    if let Some(name) = NAMES.iter().position(|(name, _)| *name == slot) {
        return Ok(Some(name));
    }
    let alias = CUSTOM.contains(&slot)
        || slot.split_once('_').is_some_and(|(token, number)| {
            Category::ALL.iter().any(|c| c.token() == token) && number.parse::<u32>().is_ok()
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
    |text| found(text, &[0, 1, 2, 3, 4, 5]),
    |text| found(text, &[0, 3]),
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
    FillBox,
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
    Apply, Cancel, Close, CopyOut, CopyText, CutDelete, DeleteProject, FillBox, Forget, Mark,
    Merge, Move, MoveNew, PasteReply, Redo, Rename, Reopen, ReplaceAndCopy, ReplaceClipboard,
    Restart, Save, Scan, Undo, UndoMove,
};

/// How often each step comes.
pub const WEIGHTS: [(Kind, u64); 23] = [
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
    (FillBox, 10),
    (PasteReply, 6),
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
            // #1527 Decision 21. A merge made Unfiled beside a name marked
            // there, carried into a Project: whole, linked into the one
            // group there holding some of its names, or apart. Or another
            // member leaves, a merge lands in the Project, and it comes
            // back, its move perhaps undone, landing Unfiled again.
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
            // move (#1542's last review, finding 3).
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
            // Its Undo, in the member that made it or in another, and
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
            // Project, and that move is perhaps undone: a merge that reached
            // a Project stays (#1527 Decisions 19 and 20). Half the time
            // from a quiet window, so the move rule sees how its merged
            // group arrives: whole, linked into a group held there, or
            // apart (Decision 21).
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

/// A reply as the sequence wrote it.
#[derive(Clone)]
pub struct Pasted {
    /// Its slots.
    pub names: Vec<usize>,
    /// Which names were one by a merge in force where its document was
    /// when it was written: one alias then, either may be meant after the
    /// merge's Undo. A merge in another owner's table joined nothing here.
    pub then: [usize; 6],
    /// The document it answers.
    pub document: usize,
    /// The Project that document was in when it was written: the reply is
    /// that Project's, or, with none, the document's, which it follows.
    pub project: Option<String>,
    /// Whose each alias it shows is ([`holders`]): a token names them,
    /// through any merge of theirs since (names-replies.md).
    pub holders: BTreeMap<String, BTreeSet<usize>>,
    /// [`Written::handed`] of its document when it was written: only those
    /// copies can it answer.
    pub handed: Handed,
    /// [`Written::shown`] then: the names its tokens are of.
    pub shown: [Shown; 6],
}

/// Whom copies sent each alias for: for each copy that carried the alias,
/// the people whose alias it showed, those in whose slots it stood less the
/// ones merged into another of them (Decision 56).
pub type Handed = HashMap<String, Vec<BTreeSet<usize>>>;

/// What one sequence knows from outside the app.
pub struct World {
    pub finder: fn(&str) -> Vec<Detection>,
    pub documents: Vec<Written>,
    pub projects: Vec<String>,
    /// Each Project there was, with its name: a question may name one whose
    /// delete is written while it is asked.
    pub called: BTreeMap<String, String>,
    /// Each pasted reply, by the tag its text starts with.
    pub replies: Vec<Pasted>,
    /// How much the sequence reached, for [`Reached`].
    pub reached: Reached,
    /// Each merge made: what every alias named before it.
    pub merges: Vec<Merged>,
    /// Names one by a merge a Project took: an Undo keeps them one (#1527
    /// Decision 19).
    pub kept: BTreeSet<(String, usize, usize)>,
    /// Each document's own names when it last left Unfiled by a quiet move:
    /// what an Undo of that move lands among.
    pub left_unfiled: BTreeMap<String, Vec<NameRow>>,
    /// Each document's own table as the last check saw it Unfiled: it
    /// keeps it for good (Decision 66), and a Project's delete brings it
    /// back there.
    pub own_unfiled: BTreeMap<String, Vec<NameRow>>,
    /// Whom each id named, by the words any table ever gave it: a name may
    /// arrive without words, and the table that had them be deleted since.
    pub named: BTreeMap<String, BTreeSet<usize>>,
    /// Each name a Project's table ever held with words, by both ids: not
    /// one that only ever came there forgotten.
    pub live: BTreeSet<(String, String)>,
    /// Each document's place, the merges in force there and the notice, as
    /// the last check saw them: a move since brings those merges along.
    pub seen: Option<Seen>,
    /// The names each place holds, and those forgotten there.
    pub places: Places,
    /// Each move's question agreed to, until what it is about lands.
    pub agreed: Vec<Agreed>,
    /// The documents a move not landed yet may take, and every one a move
    /// took, which an Undo may take back.
    pub going: BTreeSet<usize>,
    pub gone: BTreeSet<usize>,
    /// Whether a move's question is answered Cancel, by its step.
    pub cancels: bool,
    /// A move's question that should not have been asked, or one that was
    /// not.
    pub wrong_question: Option<String>,
    /// Each document's box: the replies its fills wrote, while they are
    /// one saved reply, and the Project that reply is of.
    pub boxes: HashMap<usize, (Vec<usize>, Option<String>)>,
}

/// Each document's place, the merges in force there and the notice.
pub type Seen = (
    HashMap<String, Option<String>>,
    Vec<BTreeSet<(usize, usize)>>,
    Option<String>,
);

/// A merge made in a document, for its Undo.
pub struct Merged {
    pub document: usize,
    /// The document's editor before the merge: back there, it is undone.
    pub before: At,
    /// Every alias, current or earlier, of the document and its Project
    /// that named one id before the merge, and that id.
    pub named: Vec<(String, String)>,
    /// Away from `before` since last checked there.
    pub armed: bool,
    /// The names changed since outside the document's history, by another
    /// member's merge or rename, a Forget or a move: an Undo there no
    /// longer brings back what was.
    pub stale: bool,
    /// The ids merged: the one merged away, and the one it joined.
    pub ids: (String, String),
    /// Seen in its Project's names: an Undo no longer splits it (#1527
    /// Decision 19).
    pub folded: bool,
    /// Which of [`NAMES`] it made one.
    pub pairs: Vec<(usize, usize)>,
}

pub struct Written {
    pub id: VaultId,
    pub names: [usize; 6],
    /// The names marked by hand and not taken back.
    pub marked: BTreeSet<usize>,
    /// `marked` at each state of the editor's history.
    pub marked_at: HashMap<At, BTreeSet<usize>>,
    /// The names a scan found in it, known for good.
    pub found: BTreeSet<usize>,
    /// The names merged by hand, two by two, as its editor is now: the one
    /// merged away, then the one it joined.
    pub merged: BTreeSet<(usize, usize)>,
    /// `merged` at each state of the editor's history.
    pub merged_at: HashMap<At, BTreeSet<(usize, usize)>>,
    /// Merges in force where it was, brought along by its moves: whole or
    /// linked where it went (#1527 Decision 21).
    pub carried: BTreeSet<(usize, usize)>,
    /// Names it knew when they were forgotten where it was: one it still
    /// shows restores again once it moves to where that is live.
    pub forgotten: BTreeSet<usize>,
    /// The marked and found ones forgotten where it was and not named by a
    /// mark or a scan since. Nobody decided about them, so it must still
    /// hide them itself; no other document knows them by it.
    pub unnamed: BTreeSet<usize>,
    /// Its slots as last seen, with the names their aliases are of.
    pub shown: [Shown; 6],
    /// Those marked or found when last seen.
    pub named: BTreeSet<usize>,
    /// Whom its copies for AI sent each alias for, read from each copied
    /// text slot by slot as it left.
    pub handed: Handed,
}

impl World {
    /// Where `document` was when the last move landed: its Project, or
    /// itself, Unfiled.
    pub fn place_seen(&self, document: usize) -> String {
        let id = self.documents[document].id.to_string();
        let place = (self.seen.as_ref()).and_then(|(places, ..)| places.get(&id)?.clone());
        place.unwrap_or(id)
    }
}

impl Written {
    /// `names` were forgotten where it is: its own mentions of them are
    /// still to decide about, under no name.
    pub fn forget(&mut self, names: &BTreeSet<usize>) {
        (self.forgotten).extend((self.marked.union(&self.found)).filter(|n| names.contains(n)));
        self.unnamed.extend(names);
        self.named.retain(|name| !names.contains(name));
    }

    /// `name` was marked or found here: it has a name again.
    pub fn name(&mut self, name: usize) {
        self.unnamed.remove(&name);
    }
}

/// What sequences did, so a generator that stops reaching something fails.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reached {
    pub copies: usize,
    pub refusals: usize,
    pub aliases: usize,
    pub boxed: usize,
    pub saved: usize,
    pub cancels: usize,
    pub moves_undone: usize,
    pub projects_deleted: usize,
    pub merges: usize,
    pub renames: usize,
    pub forgets: usize,
    /// Moves bringing a merged group (#1527 Decision 21): none of its names
    /// held where it went, so it arrived whole;
    pub arrived_whole: usize,
    /// one group there held some, so the rest arrived linked into it;
    pub arrived_joined: usize,
    /// and the same back Unfiled by a move's Undo;
    pub joined_on_undo: usize,
    /// two or more groups there held them, so it came apart.
    pub came_apart: usize,
    /// The tokens of the replies there were when each sequence ended whose
    /// person is known and undisputed: no Forget took them, and the copies
    /// the reply answers sent its alias for no one else;
    pub reply_tokens: usize,
    /// and how many of those restore no one. No rule: a number to compare.
    pub no_one: usize,
    /// Copies refused for a name written out that the tab shows nothing
    /// of (#1961), by the step the refusal names: Fix the words,
    pub fix_words: usize,
    /// a reopen, which then showed a proposal or let the copy go,
    pub reopens: usize,
    /// or none.
    pub unnamed: usize,
}

impl Reached {
    /// Every kind of thing was done.
    pub fn check(&self) {
        let Self {
            copies,
            refusals,
            aliases,
            boxed,
            saved,
            cancels,
            moves_undone,
            projects_deleted,
            merges,
            renames,
            forgets,
            // Too rare for the pull request's 20 seeds; the sweeps count
            // them.
            arrived_whole: _,
            arrived_joined: _,
            joined_on_undo: _,
            came_apart: _,
            reply_tokens,
            no_one: _,
            fix_words: _,
            reopens: _,
            unnamed: _,
        } = *self;
        let reached = [
            copies,
            refusals,
            aliases,
            boxed,
            saved,
            cancels,
            moves_undone,
            projects_deleted,
            merges,
            renames,
            forgets,
            reply_tokens,
        ];
        assert!(reached.iter().all(|times| *times > 0), "{self:?}");
    }
    /// How often a reply's token whose person is known and undisputed
    /// restores no one, as a report prints it.
    pub fn no_one_rate(&self) -> String {
        let Self {
            reply_tokens,
            no_one,
            ..
        } = *self;
        let percent = 100. * no_one as f64 / reply_tokens.max(1) as f64;
        format!(
            "no one: {no_one} of {reply_tokens} reply tokens whose person is known and undisputed ({percent:.1}%)"
        )
    }
    pub fn add(&mut self, other: Self) {
        self.copies += other.copies;
        self.refusals += other.refusals;
        self.aliases += other.aliases;
        self.boxed += other.boxed;
        self.saved += other.saved;
        self.cancels += other.cancels;
        self.moves_undone += other.moves_undone;
        self.projects_deleted += other.projects_deleted;
        self.merges += other.merges;
        self.renames += other.renames;
        self.forgets += other.forgets;
        self.arrived_whole += other.arrived_whole;
        self.arrived_joined += other.arrived_joined;
        self.joined_on_undo += other.joined_on_undo;
        self.came_apart += other.came_apart;
        self.reply_tokens += other.reply_tokens;
        self.no_one += other.no_one;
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
pub const BEFORE: &str = "before";

/// Whether names new among `was` arrived linked to one another (a group
/// arriving whole), and whether some arrived linked into a group `was`
/// held (#1527 Decision 21).
pub fn arrival(was: &[NameRow], is: &[NameRow]) -> (bool, bool) {
    let old: BTreeSet<&str> = was.iter().map(|identity| identity.id.as_str()).collect();
    let new = || {
        is.iter()
            .filter(|identity| !old.contains(identity.id.as_str()))
    };
    let into = |held: bool| {
        new().any(|identity| {
            (identity.merged_into.as_deref()).is_some_and(|to| old.contains(to) == held)
        })
    };
    (into(false), into(true))
}

/// `old`, which had only come forgotten to the Project holding `was`, is
/// live there as `new`: under the alias it had, with no word its document
/// did not bring from `from`, and linked as it was there or into a name
/// that is a person of its group there.
pub fn came_back(
    old: &NameRow,
    new: &NameRow,
    was: &[NameRow],
    from: &[NameRow],
) -> Result<(), String> {
    let root = |rows: &[NameRow], id: &str| {
        let mut id = id.to_string();
        for _ in rows {
            let next = rows.iter().find(|row| row.id == id);
            let Some(next) = next.and_then(|row| row.merged_into.clone()) else {
                break;
            };
            id = next;
        }
        id
    };
    let group = |rows: &[NameRow], id: &str| -> Vec<NameRow> {
        let of = root(rows, id);
        (rows.iter().filter(|row| root(rows, &row.id) == of))
            .cloned()
            .collect()
    };
    let people = |rows: &[NameRow]| -> BTreeSet<usize> { rows.iter().flat_map(names_in).collect() };
    let brought = from.iter().find(|row| row.id == old.id);
    let words = brought.map_or(&[][..], |row| &row.originals);
    let own = group(from, &old.id);
    let same = match &new.merged_into {
        None => true,
        Some(to) => {
            own.iter().any(|row| row.id == *to)
                || !people(&group(was, to)).is_disjoint(&people(&own))
        }
    };
    if new.alias == old.alias && new.originals.iter().all(|word| words.contains(word)) && same {
        return Ok(());
    }
    Err(format!(
        "a move brought {} back as {} {:?}, linked to {:?}, from {brought:?}",
        old.alias, new.alias, new.originals, new.merged_into
    ))
}

/// What [`Run::check_held`] compares.
pub struct Held {
    pub names: BTreeMap<String, Vec<NameRow>>,
    pub places: BTreeMap<String, Option<String>>,
    /// Each Unfiled document's own names.
    pub unfiled: BTreeMap<String, Vec<NameRow>>,
    pub notice: Option<String>,
}

/// A sequence's window, until its next restart.
pub struct Run<'a, D: Driver> {
    pub app: &'a mut D,
    pub world: &'a mut World,
    /// Whether the last step's work is done.
    pub settled: bool,
    /// Every pause has ended ([`Self::end`]): saved replies are judged
    /// whatever still waits.
    pub ended: bool,
    /// Each document's place before an Undo of a move: one refused
    /// (#1527 Decision 20) moves nothing.
    pub undoing: Option<Vec<(String, Option<String>)>>,
    /// A copy refused with nothing shown is tried again after a reopen.
    pub reopening: bool,
}

impl<D: Driver> Run<'_, D> {
    pub fn park(&mut self) {
        self.app.park();
    }

    /// Pauses end: edits are scanned and what waits is written.
    pub fn settle(&mut self) {
        for millis in [1600, 800, 800] {
            self.app.pass(millis);
            self.park();
            self.answer();
        }
    }

    /// Each question open: a move's is answered as its step says, any
    /// other cancelled. A move asks about names its document shows, or one
    /// merged with them, or one a copy of it carried (its replies restore
    /// by those, #1955 decision 9), each live where it is and itself
    /// forgotten in the Project the question names.
    pub fn answer(&mut self) {
        while let Some((asks, more)) = self.app.question() {
            if asks.starts_with("You forgot ") {
                let named = asks.split("If you move").next().unwrap_or_default();
                let asked: BTreeSet<usize> = (NAMES.iter().enumerate())
                    .filter(|(_, (name, _))| named.contains(name))
                    .map(|(person, _)| person)
                    .collect();
                self.follow_shown();
                let place = (asks.split_once('“'))
                    .and_then(|(_, rest)| Some(rest.split_once('”')?.0.to_owned()));
                self.projects();
                let projects: Vec<String> = (self.world.called.iter())
                    .filter(|(_, name)| Some(*name) == place.as_ref())
                    .map(|(project, _)| project.clone())
                    .collect();
                let mut landings = BTreeSet::new();
                for document in self.world.going.clone() {
                    let same = self.same(document);
                    let from = self.world.place_seen(document);
                    let written = &self.world.documents[document];
                    let carried = |person: usize| {
                        (written.handed.values().flatten().flatten())
                            .any(|held| same[*held] == same[person])
                    };
                    let shows = |person: usize| {
                        (written.names.iter().zip(&written.shown))
                            .any(|(name, shown)| same[*name] == same[person] && shown.named())
                            || carried(person)
                    };
                    let to = (projects.iter()).filter(|to| {
                        (asked.iter()).all(|person| {
                            shows(*person) && self.world.places.may_ask(&from, to, *person)
                        })
                    });
                    landings.extend(to.map(|to| (document, to.clone())));
                }
                if asked.is_empty() || landings.is_empty() {
                    self.world.wrong_question = Some(format!("a move asks: {asks} {more}"));
                }
                if self.world.cancels {
                    self.app.answer("Cancel");
                    self.park();
                    continue;
                }
                self.world.agreed.push(Agreed {
                    people: asked,
                    landings,
                });
                self.app.answer("Move");
            } else {
                self.app.answer("Cancel");
            }
            self.park();
        }
    }

    /// Whether a tab holds `document`.
    pub fn open(&mut self, document: usize) -> bool {
        self.app.is_open(&self.world.documents[document].id)
    }

    /// `document`'s tab closes, if one holds it, and its reply box with it:
    /// opened again, the box is empty, and what fills it is a new reply.
    pub fn close(&mut self, document: usize) {
        if self.open(document) {
            self.app.close(&self.world.documents[document].id);
            self.world.boxes.remove(&document);
        }
    }

    /// The view of `document`, opened and shown.
    pub fn show(&mut self, document: usize) -> Option<D::View> {
        self.app.show(&self.world.documents[document].id)
    }

    pub fn view(&mut self, document: usize) -> Option<D::View> {
        self.app.view(&self.world.documents[document].id)
    }

    pub fn text(&mut self, view: &D::View) -> String {
        self.app.text(view)
    }

    /// Where `view`'s editor is in its history.
    pub fn at(&mut self, view: &D::View) -> At {
        self.app.at(view)
    }

    /// The Projects there are, in the order they were first seen: their ids
    /// are random, and a sequence runs the same each time.
    pub fn projects(&mut self) -> Vec<String> {
        let projects = self.app.vault().projects();
        let called = projects.iter().map(|p| (p.id.clone(), p.name.clone()));
        self.world.called.extend(called);
        let there: Vec<String> = projects.into_iter().map(|project| project.id).collect();
        let seen = &mut self.world.projects;
        seen.retain(|id| there.contains(id));
        for id in there {
            if !seen.contains(&id) {
                seen.push(id);
            }
        }
        seen.clone()
    }

    pub fn step(&mut self, op: Op) -> Result<(), String> {
        let document = op.a as usize % DOCUMENTS.len();
        // A move from a quiet window: nothing else writes while it runs.
        let moving =
            matches!(op.kind, Move | MoveNew | UndoMove) && self.settled && !self.writing();
        let held = moving.then(|| self.held());
        if let Some(held) = &held
            && op.kind == Move
        {
            let id = self.world.documents[document].id.to_string();
            if let Some(names) = held.unfiled.get(&id) {
                self.world.left_unfiled.insert(id, names.clone());
            }
        }
        for merge in &mut self.world.merges {
            merge.stale |= match op.kind {
                Merge | Rename => merge.document != document,
                Forget | Move | MoveNew | UndoMove | DeleteProject => true,
                _ => false,
            };
        }
        match op.kind {
            Move | MoveNew => drop(self.world.going.insert(document)),
            UndoMove => self.world.going.extend(&self.world.gone),
            _ => {}
        }
        if matches!(op.kind, Move | UndoMove) {
            self.world.cancels = op.b >= 9;
        }
        match op.kind {
            Mark => self.mark(document, op.b as usize % 6)?,
            Cancel => self.cancel(),
            Undo | Redo => self.travel(document, op.kind == Undo),
            Scan => {
                if let Some(view) = self.show(document) {
                    let text = self.text(&view);
                    let ready = self.app.can_scan(&view);
                    if ready {
                        let found = (self.world.finder)(&text);
                        let names = (found.iter()).filter_map(|detection| {
                            name_in(&text[detection.range.clone()]).ok().flatten()
                        });
                        let names: Vec<usize> = names.collect();
                        let written = &mut self.world.documents[document];
                        written.unnamed.retain(|name| !names.contains(name));
                        written.found.extend(names);
                        self.app.scan(&view, found);
                    }
                }
            }
            Apply => {
                if let Some(view) = self.show(document) {
                    self.app.apply_all(&view);
                }
            }
            Save => self.end()?,
            Move => {
                let mut places = vec![None];
                places.extend(self.projects().into_iter().map(Some));
                let to = places[op.b as usize % places.len()].clone();
                let id = self.world.documents[document].id.clone();
                self.app.move_document(&id, to);
            }
            MoveNew => {
                let id = self.world.documents[document].id.clone();
                self.app.move_to_new_project(&id);
            }
            UndoMove => {
                let offered = self.app.undo_move_offered();
                self.world.reached.moves_undone += usize::from(offered);
                // After an unsettled step, another move may still land.
                self.undoing = (offered && self.settled).then(|| self.places());
                self.app.dismiss_notice();
                self.app.undo_move();
            }
            DeleteProject => {
                let projects = self.projects();
                if !projects.is_empty() {
                    let project = projects[op.b as usize % projects.len()].clone();
                    let empty = self.app.delete_project(&project);
                    self.park();
                    if self.app.question().is_some() {
                        self.app
                            .answer(if empty { "Delete" } else { "Move to Unfiled" });
                        self.world.reached.projects_deleted += 1;
                    }
                }
            }
            FillBox => {
                if let Some(view) = self.show(document)
                    && let Some(reply) = self.reply_to(document, &view)
                {
                    self.refill(document);
                    self.app.fill_box(&view, &reply);
                }
            }
            PasteReply => {
                if let Some(view) = self.show(document)
                    && let Some(reply) = self.reply_to(document, &view)
                {
                    self.clipboard(&reply);
                    self.app.paste_reply(&view);
                }
            }
            Close | Reopen => {
                self.close(document);
                if op.kind == Reopen {
                    self.park();
                    self.show(document);
                }
            }
            Restart | CutDelete => unreachable!("run by the sequence"),
            CopyOut | ReplaceAndCopy => self.copy(document, op.kind == ReplaceAndCopy)?,
            CopyText => self.copy_text(document)?,
            ReplaceClipboard => self.replace_clipboard(document)?,
            Merge => self.merge(document, op.b as usize)?,
            Rename => self.rename(document, op.b as usize),
            Forget => self.forget(document, op.b as usize),
        }
        self.projects();
        self.settled = op.park || self.app.question().is_some();
        if self.settled {
            self.park();
            self.answer();
        }
        if let Some(before) = self.undoing.take().filter(|_| self.settled) {
            self.check_refused(&before)?;
        }
        if let Some(held) = held.filter(|_| self.settled) {
            self.check_held(&held, op.kind == UndoMove)?;
        }
        // Settled or not: what the window shows between two tasks is seen.
        self.follow_history();
        self.check()
    }

    /// Every stored document's place.
    pub fn places(&mut self) -> Vec<(String, Option<String>)> {
        let mut places: Vec<_> = (self.app.vault().documents().into_iter())
            .map(|summary| (summary.id, summary.project))
            .collect();
        places.sort();
        places
    }

    /// An Undo of a move either moves it back or, refused, moves nothing.
    pub fn check_refused(&mut self, before: &[(String, Option<String>)]) -> Result<(), String> {
        let notice = self.app.notice();
        let refused = notice.is_some_and(|n| n.ends_with("names changed since the move."));
        if refused && self.places() != before {
            return Err("an Undo of a move was refused, yet a document moved".into());
        }
        Ok(())
    }

    /// The identities of `document`'s review with an id, by alias.
    pub fn identities(&mut self, view: &D::View) -> Vec<Shows> {
        let mut identities: Vec<_> = (self.app.held(view).into_iter())
            .filter(|e| !e.id.is_empty())
            .collect();
        identities.sort_by(|a, b| a.alias.cmp(&b.alias));
        identities
    }

    /// Same as: merge one of `document`'s names into another of its
    /// category, as the mapping panel does.
    pub fn merge(&mut self, document: usize, pick: usize) -> Result<(), String> {
        let Some(view) = self.show(document) else {
            return Ok(());
        };
        let identities = self.identities(&view);
        if identities.is_empty() {
            return Ok(());
        }
        let from = &identities[pick % identities.len()];
        let others: Vec<_> = (identities.iter())
            .filter(|e| e.category == from.category && e.id != from.id)
            .collect();
        if others.is_empty() {
            return Ok(());
        }
        let into = others[pick / 2 % others.len()];
        // Each with the names merged into it: a name that holds no
        // wording of its own still shows the names linked to it. The app's
        // links are taken only where the search's own merges join them:
        // to the name's own people, or, with none, to someone.
        // A move or a delete that landed since brings its merges first.
        self.follow_places();
        let same = self.same(document);
        for side in [from, into] {
            // One that came with a move for a name linked to it brought no
            // wording: a table that holds its id, or held it once, says
            // whose it is.
            let own: Vec<usize> = match names_of(side) {
                own if own.is_empty() => (self.world.named.get(&side.id).into_iter())
                    .flatten()
                    .copied()
                    .collect(),
                own => own,
            };
            for person in group_of(&identities, side) {
                let joined = match own.is_empty() {
                    true => (0..same.len()).any(|p| p != person && same[p] == same[person]),
                    false => own.iter().any(|o| same[*o] == same[person]),
                };
                if !joined {
                    return Err(format!(
                        "document {document} shows {} under {}, joined by no merge",
                        NAMES[person].0, side.alias
                    ));
                }
            }
        }
        let (people, joined) = (group_of(&identities, from), group_of(&identities, into));
        let pairs: Vec<_> = (people.into_iter())
            .flat_map(|a| {
                // Merged away first, then the one it joined: a copy shows
                // the alias of the second (Decision 56).
                joined.iter().map(move |b| (a, *b))
            })
            .collect();
        let before = self.at(&view);
        let named = self.claims_around(document);
        let merged_ids = (from.id.clone(), into.id.clone());
        let (from, into) = (from.alias.clone(), into.alias.clone());
        self.app.merge(&view, &from, &into);
        let after = self.at(&view);
        if before == after {
            return Ok(());
        }
        self.world.reached.merges += 1;
        let written = &mut self.world.documents[document];
        (written.merged_at)
            .entry(before)
            .or_insert(written.merged.clone());
        written.merged.extend(pairs.iter().copied());
        written.merged_at.insert(after, written.merged.clone());
        // An alias that named two ids then (a merge not yet everywhere)
        // says nothing of whom it names.
        let mut ids: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for claim in named {
            ids.entry(claim.alias).or_default().insert(claim.id);
        }
        let named = (ids.into_iter())
            .filter(|(_, ids)| ids.len() == 1)
            .map(|(alias, ids)| (alias, ids.into_iter().next().unwrap()))
            .collect();
        self.world.merges.push(Merged {
            document,
            before,
            named,
            armed: true,
            stale: false,
            ids: merged_ids,
            folded: false,
            pairs,
        });
        Ok(())
    }

    /// Rename one of `document`'s names to a custom alias as one undo step;
    /// past the sixth pick, a reply written before the rename fills the box.
    pub fn rename(&mut self, document: usize, pick: usize) {
        let Some(view) = self.show(document) else {
            return;
        };
        let identities = self.identities(&view);
        let custom = CUSTOM[pick % CUSTOM.len()];
        let Some(target) = (!identities.is_empty()).then(|| &identities[pick % identities.len()])
        else {
            return;
        };
        if target.alias == custom {
            return;
        }
        // Written only when it fills the box: a reply written counts as one
        // of the document's, which may keep it from sending a name.
        let earlier = (pick >= 6)
            .then(|| self.reply_to(document, &view))
            .flatten();
        let alias = target.alias.clone();
        if !self.app.rename(&view, &alias, custom) {
            // Refused, it fills nothing: that reply was never written.
            if earlier.is_some() {
                self.world.replies.pop();
            }
            return;
        }
        self.world.reached.renames += 1;
        if let Some(reply) = earlier {
            self.refill(document);
            self.app.fill_box(&view, &reply);
        }
    }

    /// Forget one of the names of `document`'s Project from its Project
    /// page: the names merged into it go too.
    pub fn forget(&mut self, document: usize, pick: usize) {
        let summaries = self.app.vault().documents();
        let project_of = |written: &Written| {
            (summaries.iter())
                .find(|summary| summary.id == written.id.as_str())
                .and_then(|summary| summary.project.clone())
        };
        // A move that landed since brings its names first.
        self.follow_places();
        let Some(project) = project_of(&self.world.documents[document]) else {
            return;
        };
        let identities = self.project_rows(&project);
        // A link can pass through a name with no wording, one that came
        // with a move: the group is read through every row.
        let rows = identities.unwrap_or_default();
        let mut identities: Vec<_> = (rows.iter())
            .filter(|identity| !identity.originals.is_empty())
            .collect();
        if identities.is_empty() {
            return;
        }
        identities.sort_by(|a, b| a.alias.cmp(&b.alias));
        // The list offers a group under the name it shows as, and Forget
        // takes the names linked with it too (#1527 Decision 16).
        let root = self.root_in(&rows, &identities[pick % identities.len()].id);
        let Some(target) = rows.iter().find(|row| row.id == root) else {
            return;
        };
        let mut forgotten: BTreeSet<usize> = BTreeSet::new();
        for identity in &identities {
            if self.root_in(&rows, &identity.id) == root {
                forgotten.extend(
                    (identity.originals.iter())
                        .filter_map(|o| NAMES.iter().position(|(name, _)| name == o)),
                );
            }
        }
        // Surely those whose every name is of that group.
        let apart: BTreeSet<usize> = (identities.iter())
            .filter(|identity| self.root_in(&rows, &identity.id) != root)
            .flat_map(|identity| &identity.originals)
            .filter_map(|o| NAMES.iter().position(|(name, _)| name == o))
            .collect();
        let all: BTreeSet<usize> = forgotten.difference(&apart).copied().collect();
        // And in an open member, the names its review links with it, a
        // merge not yet in the Project's names.
        for member in 0..self.world.documents.len() {
            if project_of(&self.world.documents[member]).as_ref() != Some(&project) {
                continue;
            }
            let Some(view) = self.view(member) else {
                continue;
            };
            let exported = self.app.held(&view);
            for e in &exported {
                if e.id == target.id || e.absorbed.contains(&target.id) {
                    forgotten.extend(names_of(e));
                }
            }
        }
        self.app.forget(&project, &target.id);
        self.world.reached.forgets += 1;
        (self.world.places).forget(&project, &all, &forgotten);
        for written in &mut self.world.documents {
            if project_of(written).as_ref() == Some(&project) {
                let proposed: BTreeSet<usize> = (written.names.iter().zip(&written.shown))
                    .filter(|(person, shown)| {
                        forgotten.contains(person)
                            && written.named.contains(person)
                            && !shown.is_alias()
                    })
                    .map(|(person, _)| *person)
                    .collect();
                for person in proposed {
                    self.world.places.anew(&project, person);
                }
                written.forget(&forgotten);
            }
        }
    }

    /// Every alias, current or earlier, that the open members of each
    /// Project and the Project itself give, or an Unfiled document alone,
    /// with the id it names and the ids folded into another.
    pub fn claims(&mut self) -> (Vec<Claim>, BTreeSet<(String, String)>) {
        let mut claims = Vec::new();
        let mut folded = BTreeSet::new();
        let mut projects = BTreeSet::new();
        for document in 0..DOCUMENTS.len() {
            let Some(view) = self.view(document) else {
                continue;
            };
            let identities = self.app.held(&view);
            // A name merged into another shows as that one: its
            // occurrences take the alias of the name it is in.
            let groups: HashMap<String, String> = (identities.iter())
                .flat_map(|e| (e.absorbed.iter()).map(move |a| (a.clone(), e.id.clone())))
                .collect();
            let project = self.app.project(&view);
            if !self.app.ready(&view) {
                continue;
            }
            let scope = project
                .clone()
                .unwrap_or_else(|| format!("document {document}"));
            projects.extend(project);
            for e in identities.iter().filter(|e| !e.id.is_empty()) {
                let shown = groups.get(&e.id).unwrap_or(&e.id);
                for alias in std::iter::once(&e.alias).chain(&e.previous) {
                    // Its own alias is its own; an earlier one may be what
                    // the name it is merged into showed it as.
                    let id = if *alias == e.alias { &e.id } else { shown };
                    claims.push(Claim {
                        scope: scope.clone(),
                        source: format!("document {document}"),
                        alias: alias.clone(),
                        id: id.clone(),
                    });
                }
                folded.extend(e.absorbed.iter().map(|a| (a.clone(), e.id.clone())));
            }
        }
        for project in projects {
            let identities = self.project_rows(&project);
            for identity in identities.unwrap_or_default() {
                for alias in std::iter::once(&identity.alias).chain(&identity.previous) {
                    claims.push(Claim {
                        scope: project.clone(),
                        source: "the Project".into(),
                        alias: alias.clone(),
                        id: identity.id.clone(),
                    });
                }
                let id = &identity.id;
                folded.extend((identity.merged_into.iter()).map(|into| (id.clone(), into.clone())));
            }
        }
        (claims, folded)
    }

    /// The claims of `document`'s scope.
    pub fn claims_around(&mut self, document: usize) -> Vec<Claim> {
        let source = format!("document {document}");
        let (claims, _) = self.claims();
        let Some(scope) = (claims.iter())
            .find(|claim| claim.source == source)
            .map(|claim| claim.scope.clone())
        else {
            return Vec::new();
        };
        (claims.into_iter())
            .filter(|claim| claim.scope == scope)
            .collect()
    }

    /// No alias names two ids: in one review or mapping ever, and across
    /// them only while one is folded into the other (a merge not yet
    /// everywhere).
    pub fn check_ids(&mut self) -> Result<(), String> {
        let (claims, folded) = self.claims();
        let linked = |a: &String, b: &String| {
            folded.contains(&(a.clone(), b.clone())) || folded.contains(&(b.clone(), a.clone()))
        };
        // Every earlier claim, not only the first: a review claiming one
        // alias for two ids is caught though a third source links them.
        let mut seen: HashMap<(&str, &str), Vec<&Claim>> = HashMap::new();
        for claim in &claims {
            let key = (claim.scope.as_str(), claim.alias.as_str());
            for other in seen.get(&key).into_iter().flatten() {
                if other.id != claim.id
                    && (other.source == claim.source || !linked(&other.id, &claim.id))
                {
                    return Err(format!(
                        "{} names two ids: {} in {}, {} in {}",
                        claim.alias, other.id, other.source, claim.id, claim.source
                    ));
                }
            }
            seen.entry(key).or_default().push(claim);
        }
        Ok(())
    }

    /// A document come back, settled, to where it was before a merge names,
    /// by every alias it and its Project gave then, whom that alias named
    /// then. Checked once on each return: what other steps change later is
    /// theirs.
    pub fn check_merges(&mut self) -> Result<(), String> {
        for at in 0..self.world.merges.len() {
            let document = self.world.merges[at].document;
            let Some(view) = self.view(document) else {
                continue;
            };
            let here = self.at(&view);
            let settled = self.settled;
            let project = self.app.project(&view);
            let ids = self.world.merges[at].ids.clone();
            // Whatever made the Project join them, a later step's write
            // included, settled or not: the Undo keeps them one.
            let folded =
                (project.as_ref()).is_some_and(|project| self.project_links(project, &ids));
            let merge = &mut self.world.merges[at];
            if folded && !merge.folded {
                merge.folded = true;
                let project = project.clone().unwrap_or_default();
                (self.world.kept)
                    .extend(merge.pairs.iter().map(|(a, b)| (project.clone(), *a, *b)));
            }
            let merge = &mut self.world.merges[at];
            if here != merge.before {
                merge.armed = true;
                continue;
            }
            if !merge.armed || !settled || merge.stale {
                continue;
            }
            merge.armed = false;
            if merge.folded {
                // In a Project its Undo unmerges it there, unless the table
                // refused it: once the tabs followed, every member shows
                // the ids as the Project does (#1527 Decision 39).
                self.settle();
                return self.check_members_follow(&ids, project.as_deref());
            }
            let now = self.claims_around(document);
            for (alias, id) in &self.world.merges[at].named {
                if let Some(claim) = (now.iter()).find(|c| c.alias == *alias && c.id != *id) {
                    return Err(format!(
                        "after a merge and its Undo, {alias} names {} in {}, not {id}",
                        claim.id, claim.source
                    ));
                }
            }
        }
        Ok(())
    }

    /// Whether an open document has a write waiting: its text, its names,
    /// its reply box.
    pub fn writing(&mut self) -> bool {
        let mut writing = false;
        for document in 0..DOCUMENTS.len() {
            writing |= self.app.writing(&self.world.documents[document].id);
        }
        writing
    }

    /// Whether an open document's review changed with no change of its text
    /// (an Undo of a merge of names not applied yet): its autosave is due,
    /// and its names are not written until then.
    pub fn review_unwritten(&mut self) -> bool {
        (0..DOCUMENTS.len()).any(|document| {
            (self.view(document)).is_some_and(|view| self.app.review_unwritten(&view))
        })
    }

    /// Takes down whom each id names in the tables there are.
    pub fn remember(&mut self) {
        let held = self.held();
        for row in (held.names.values().chain(held.unfiled.values())).flatten() {
            let people = names_in(row);
            if !people.is_empty() {
                (self.world.named.entry(row.id.clone()).or_default()).extend(people);
            }
        }
        for (project, rows) in &held.names {
            let live = rows.iter().filter(|row| !row.originals.is_empty());
            (self.world.live).extend(live.map(|row| (project.clone(), row.id.clone())));
        }
    }

    /// The names of a Project the app knows, as stored.
    pub fn project_rows(&mut self, project: &str) -> Option<Vec<NameRow>> {
        let known = self.app.knows_project(project);
        let owner = mdoc_vault::Owner::Project(project.to_string());
        known.then(|| table_rows(&self.app.vault(), owner))
    }

    /// Every Project's names as stored, and each document's place.
    pub fn held(&mut self) -> Held {
        let vault = self.app.vault();
        let names = (vault.projects().into_iter())
            .map(|summary| {
                let owner = mdoc_vault::Owner::Project(summary.id.clone());
                (summary.id, table_rows(&vault, owner))
            })
            .collect();
        let places: BTreeMap<_, _> = (vault.documents().into_iter())
            .map(|summary| (summary.id, summary.project))
            .collect();
        let unfiled = (places.iter())
            .filter(|(_, place)| place.is_none())
            .map(|(id, _)| {
                (
                    id.clone(),
                    table_rows(&vault, mdoc_vault::Owner::Document(id.clone())),
                )
            })
            .collect();
        let notice = self.app.notice();
        Held {
            names,
            places,
            unfiled,
            notice,
        }
    }

    /// The move rule: a move adds names to the place a document joins, and
    /// never changes one held there before, its alias, links or wordings,
    /// but for wordings it appends.
    pub fn check_held(&mut self, before: &Held, undo: bool) -> Result<(), String> {
        let now = self.held();
        let apart = now.notice != before.notice
            && (now.notice.as_deref()).is_some_and(|n| n.contains("are apart here"));
        self.world.reached.came_apart += usize::from(apart);
        for (document, place) in &now.places {
            if before.places.get(document) == Some(place) {
                continue;
            }
            let Some(project) = place else {
                // Back Unfiled by an Undo: among the names it left with.
                if undo
                    && let (Some(was), Some(is)) = (
                        self.world.left_unfiled.get(document),
                        now.unfiled.get(document),
                    )
                {
                    let (_, joined) = arrival(was, is);
                    self.world.reached.joined_on_undo += usize::from(joined);
                }
                continue;
            };
            // A Project the move made held nothing.
            let was = before.names.get(project).map_or(&[][..], Vec::as_slice);
            let Some(is) = now.names.get(project) else {
                continue;
            };
            let (whole, joined) = arrival(was, is);
            self.world.reached.arrived_whole += usize::from(whole && !joined);
            self.world.reached.arrived_joined += usize::from(joined);
            for old in was {
                let Some(new) = is.iter().find(|identity| identity.id == old.id) else {
                    return Err(format!(
                        "a move took {} out of the Project it joined",
                        old.alias
                    ));
                };
                // One that only came forgotten was never held there, though
                // its person may be under another id: what brings it live
                // brings its links (names-moves.md, Admitting).
                let held = (self.world.live).contains(&(project.clone(), old.id.clone()));
                if old.originals.is_empty() && !new.originals.is_empty() && !held {
                    let from = match before.places.get(document) {
                        Some(Some(left)) => before.names.get(left),
                        _ => before.unfiled.get(document),
                    };
                    let from = from.map_or(&[][..], Vec::as_slice);
                    came_back(old, new, was, from)?;
                    continue;
                }
                // A name of the same id takes the wordings brought that it
                // lacks, appended: no number moves (names-moves.md,
                // Admitting, Decision 61).
                if new.alias != old.alias
                    || !new.originals.starts_with(&old.originals)
                    || new.merged_into != old.merged_into
                {
                    return Err(format!(
                        "a move changed {} {:?} in the Project it joined: now {} {:?}, linked {}",
                        old.alias,
                        old.originals,
                        new.alias,
                        new.originals,
                        new.merged_into.is_some()
                    ));
                }
            }
        }
        Ok(())
    }

    /// Once settled, a Project holding two names merged never holds either
    /// of them apart too: the document that brought the merge and the
    /// Project would name one person two ways. A wording an Undo handed
    /// back (`TakenBack`, Q5 on #1961) is nobody's, so it holds no one.
    pub fn check_wordings(&mut self) -> Result<(), String> {
        for project in self.projects() {
            let owner = mdoc_vault::Owner::Project(project.clone());
            let views = (self.app.vault().names(&owner).ok()).map(|names| names.table().views());
            let identities = self
                .project_rows(&project)
                .zip(views)
                .map(|(mut rows, views)| {
                    for row in &mut rows {
                        let Some(view) = views.iter().find(|view| view.id.as_str() == row.id)
                        else {
                            continue;
                        };
                        let back = |text: &String| {
                            (view.wordings.iter()).any(|(id, held)| {
                                **held == **text
                                    && (view.held.iter()).any(|(at, so)| {
                                        at == id && *so == mdoc_pii::names::Held::TakenBack
                                    })
                            })
                        };
                        row.originals.retain(|text| !back(text));
                    }
                    rows
                });
            let identities = identities.unwrap_or_default();
            let person = |wording: &String| NAMES.iter().position(|(name, _)| name == wording);
            // Each group by its root, with every wording its records hold:
            // records linked into one may each hold one wording.
            let roots: Vec<String> = (identities.iter())
                .map(|identity| self.root_in(&identities, &identity.id))
                .collect();
            let mut groups: BTreeMap<&str, BTreeSet<&String>> = BTreeMap::new();
            for (identity, root) in identities.iter().zip(&roots) {
                groups.entry(root).or_default().extend(&identity.originals);
            }
            for (root, wordings) in &groups {
                let people: BTreeSet<usize> = wordings.iter().copied().filter_map(person).collect();
                if people.len() < 2 {
                    continue;
                }
                let alias = (identities.iter())
                    .find(|i| i.id == **root)
                    .map_or(root.to_string(), |i| i.alias.clone());
                for (other, other_root) in identities.iter().zip(&roots) {
                    let shared =
                        (other.originals.iter()).find(|wording| wordings.contains(wording));
                    if let Some(wording) = shared.filter(|_| other_root != root) {
                        return Err(format!(
                            "{wording} is merged as {alias} and apart as {} in one Project",
                            other.alias
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// The identity `id` is one with in `identities`, through links.
    pub fn root_in(&self, identities: &[NameRow], id: &str) -> String {
        let mut id = id.to_string();
        for _ in 0..identities.len() + 1 {
            let next = (identities.iter())
                .find(|i| i.id == id)
                .and_then(|i| i.merged_into.clone());
            match next {
                Some(next) if next != id => id = next,
                _ => break,
            }
        }
        id
    }

    /// Whether Project `project`'s names join the two ids of `ids`.
    pub fn project_links(&mut self, project: &str, ids: &(String, String)) -> bool {
        let identities = self.project_rows(project).unwrap_or_default();
        let root = |id: &str| {
            let mut id = id.to_string();
            for _ in 0..identities.len() + 1 {
                let next = (identities.iter())
                    .find(|i| i.id == id)
                    .and_then(|i| i.merged_into.clone());
                match next {
                    Some(next) if next != id => id = next,
                    _ => break,
                }
            }
            id
        };
        root(&ids.0) == root(&ids.1)
    }

    /// A merge the Project took, after an Undo: no open member shows its
    /// ids apart while the Project joins them, or together once it does
    /// not.
    pub fn check_members_follow(
        &mut self,
        ids: &(String, String),
        project: Option<&str>,
    ) -> Result<(), String> {
        let Some(project) = project else {
            return Ok(());
        };
        let linked = self.project_links(project, ids);
        for document in 0..DOCUMENTS.len() {
            let Some(view) = self.view(document) else {
                continue;
            };
            let (member, identities) = (self.app.project(&view), self.app.held(&view));
            if member.as_deref() != Some(project) {
                continue;
            }
            let holder = |id: &str| {
                (identities.iter()).position(|e| e.id == id || e.absorbed.iter().any(|a| a == id))
            };
            if let (Some(a), Some(b)) = (holder(&ids.0), holder(&ids.1))
                && (a != b) == linked
            {
                let (shown, project) = match linked {
                    true => ("apart", "joins"),
                    false => ("together", "splits"),
                };
                return Err(format!(
                    "after a folded merge and its Undo, document {document} shows {} and {} {shown} where the Project {project} them",
                    identities[a].alias, identities[b].alias
                ));
            }
        }
        Ok(())
    }

    /// Which of [`NAMES`] are one person by a merge in force where
    /// `document` is: its own merges, its Project's members' and those its
    /// Project took (#1527 Decision 19). Each name's first of its kind.
    pub fn same(&mut self, document: usize) -> [usize; 6] {
        let places: HashMap<String, Option<String>> = self.places().into_iter().collect();
        join(&self.pairs_at(document, &places))
    }

    /// [`Self::same`] with every merge anywhere, for a saved reply.
    pub fn same_anywhere(&self) -> [usize; 6] {
        let pairs: BTreeSet<(usize, usize)> = (self.world.documents.iter())
            .flat_map(|written| written.merged.iter().chain(&written.carried).copied())
            .chain(self.world.kept.iter().map(|(_, a, b)| (*a, *b)))
            .collect();
        join(&pairs)
    }
}

/// Whose each alias in `slots` is, `names` standing there. Where a merge
/// of `merges` gave several people one alias, it is the alias of the one
/// the others were merged into, whom a reply restores once the merge is
/// undone (Decision 56).
pub fn holders(
    slots: &[(std::ops::Range<usize>, &str)],
    names: &[usize],
    merges: &BTreeSet<(usize, usize)>,
) -> Result<BTreeMap<String, BTreeSet<usize>>, String> {
    let mut holders: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    for ((_, slot), person) in slots.iter().zip(names) {
        if name_in(slot)?.is_none() {
            holders.entry(slot.to_string()).or_default().insert(*person);
        }
    }
    for people in holders.values_mut() {
        let away = |person: &usize| {
            (merges.iter()).any(|(from, into)| from == person && people.contains(into))
        };
        let shown: BTreeSet<usize> = people.iter().copied().filter(|p| !away(p)).collect();
        // Merged each into the other, by two members: either's alias.
        if !shown.is_empty() {
            *people = shown;
        }
    }
    Ok(holders)
}

/// Which of [`NAMES`] are one person through `pairs`: each name's first of
/// its kind.
pub fn join(pairs: &BTreeSet<(usize, usize)>) -> [usize; 6] {
    let mut same = [0, 1, 2, 3, 4, 5];
    // Few names: join until nothing changes.
    loop {
        let mut changed = false;
        for (a, b) in pairs {
            let (x, y) = (same[*a], same[*b]);
            let low = x.min(y);
            for name in &mut same {
                if (*name == x || *name == y) && *name != low {
                    *name = low;
                    changed = true;
                }
            }
        }
        if !changed {
            return same;
        }
    }
}

impl<D: Driver> Run<'_, D> {
    /// The merges in force where `document` is, by `places`: its own, its
    /// Project's members' and those its Project took, and those its moves
    /// brought.
    pub fn pairs_at(
        &self,
        document: usize,
        places: &HashMap<String, Option<String>>,
    ) -> BTreeSet<(usize, usize)> {
        let place = |d: usize| {
            places
                .get(self.world.documents[d].id.as_str())
                .cloned()
                .flatten()
        };
        let here = place(document);
        let members: Vec<usize> = (0..self.world.documents.len())
            .filter(|d| *d == document || (here.is_some() && place(*d) == here))
            .collect();
        (members.iter())
            .flat_map(|d| {
                let written = &self.world.documents[*d];
                written.merged.iter().chain(&written.carried).copied()
            })
            .chain(
                (self.world.kept.iter())
                    .filter(|(project, _, _)| Some(project) == here.as_ref())
                    .map(|(_, a, b)| (*a, *b)),
            )
            .collect()
    }

    /// Mark slot `slot`'s name by hand, as its selection's Replace does.
    pub fn mark(&mut self, document: usize, slot: usize) -> Result<(), String> {
        let Some(view) = self.show(document) else {
            return Ok(());
        };
        let text = self.text(&view);
        let slots = slots_of(&text)?;
        let (range, held) = slots[slot].clone();
        let Some(name) = name_in(held)? else {
            return Ok(());
        };
        let before = self.at(&view);
        self.app.mark(&view, range, NAMES[name].1);
        let after = self.at(&view);
        if before != after {
            let written = &mut self.world.documents[document];
            written
                .marked_at
                .entry(before)
                .or_insert(written.marked.clone());
            written.marked.insert(name);
            written.name(name);
            written.marked_at.insert(after, written.marked.clone());
        }
        Ok(())
    }

    /// Cancel on the mark just made, while its popup offers it: an Undo
    /// of the mark, which takes it back as any Undo does.
    pub fn cancel(&mut self) {
        self.park();
        if self.app.cancel_offered() {
            self.follow_history();
            self.app.cancel();
            self.park();
            self.world.reached.cancels += 1;
            self.follow_history();
        }
    }

    /// Undo or Redo once in `document`'s editor.
    pub fn travel(&mut self, document: usize, undo: bool) {
        let Some(view) = self.show(document) else {
            return;
        };
        // Showing it ended a move that waited, whose reload starts a new
        // history.
        self.follow_history();
        self.app.travel(&view, undo);
        let at = self.at(&view);
        let written = &mut self.world.documents[document];
        // A state not seen before: what was marked there is not known.
        written.marked.clear();
        if let Some(now) = written.marked_at.get(&at) {
            written.marked = now.clone();
        }
        if let Some(merged) = written.merged_at.get(&at) {
            written.merged = merged.clone();
        }
    }

    /// Opened after a start, an Unfiled document that holds a mark or an
    /// alias and was left unscanned is scanned whole by mdoc itself, and its
    /// own table keeps what that finds in its text (#2033, #2058): each may
    /// be live there, marked or not.
    pub fn started(&mut self) {
        self.follow_shown();
        let places = self.places();
        let vault = self.app.vault();
        for document in &self.world.documents {
            let id = document.id.to_string();
            let reviewed =
                !document.marked.is_empty() || document.shown.iter().any(Shown::is_alias);
            if !reviewed || !places.contains(&(id.clone(), None)) {
                continue;
            }
            let text = vault.document(&id).map(|stored| stored.markdown);
            let text = text.unwrap_or_default();
            let found: Vec<usize> = ((self.world.finder)(&text).iter())
                .filter_map(|detection| name_in(&text[detection.range.clone()]).ok()?)
                .collect();
            self.world.places.perhaps(&id, &found);
        }
    }

    /// Each open document's marks follow its editor's history.
    pub fn follow_history(&mut self) {
        for document in 0..DOCUMENTS.len() {
            if let Some(view) = self.view(document) {
                let at = self.at(&view);
                let written = &mut self.world.documents[document];
                match written.marked_at.get(&at) {
                    Some(marked) => written.marked = marked.clone(),
                    None => {
                        written.marked_at.insert(at, written.marked.clone());
                    }
                }
                match written.merged_at.get(&at) {
                    Some(merged) => written.merged = merged.clone(),
                    None => {
                        written.merged_at.insert(at, written.merged.clone());
                    }
                }
            }
        }
    }

    /// What `document`'s aliases must restore to: one of a name live where
    /// it is, which it knows or knew when that was forgotten elsewhere, its
    /// person; one of a name forgotten there, no one.
    pub fn due(&mut self, document: usize) -> Due {
        self.follow_shown();
        let mut known = self.known(document);
        let place = self.world.place_seen(document);
        let written = &self.world.documents[document];
        known.extend(&written.forgotten);
        let slots = || written.names.iter().zip(&written.shown).enumerate();
        let mut due = Due {
            someone: [false; 6],
            no_one: [false; 6],
        };
        for (at, (person, shown)) in slots() {
            due.someone[at] =
                known.contains(person) && self.world.places.restores(&place, *person, shown);
            due.no_one[at] = self.world.places.dead(&place, *person, shown);
        }
        due
    }

    /// Each document's slots and marks, seen where it was when the last
    /// move landed.
    pub fn follow_shown(&mut self) {
        let vault = self.app.vault();
        for document in 0..self.world.documents.len() {
            let text = match self.view(document) {
                Some(view) => self.text(&view),
                None => String::new(),
            };
            let text = match text.is_empty() {
                true => (vault.document(self.world.documents[document].id.as_str()))
                    .map(|stored| stored.markdown)
                    .unwrap_or_default(),
                false => text,
            };
            let place = self.world.place_seen(document);
            let World {
                documents, places, ..
            } = &mut *self.world;
            let written = &mut documents[document];
            let named: BTreeSet<usize> = (written.marked.union(&written.found))
                .filter(|name| !written.unnamed.contains(name))
                .copied()
                .collect();
            for person in named.difference(&written.named) {
                places.mark(&place, *person);
            }
            written.named = named;
            let Ok(slots) = slots_of(&text) else {
                continue;
            };
            for (((_, slot), person), shown) in
                (slots.iter().zip(written.names)).zip(&mut written.shown)
            {
                places.see(&place, person, shown, name_in(slot) == Ok(None));
            }
        }
    }

    /// The names that may not leave with `document`: its own, and those of
    /// its Project's other documents.
    pub fn known(&mut self, document: usize) -> BTreeSet<usize> {
        let mut known = self.elsewhere(document);
        let written = &self.world.documents[document];
        known.extend(&written.marked);
        known.extend(&written.found);
        known
    }

    /// The Project `document` is in now.
    pub fn place(&mut self, document: usize) -> Option<String> {
        let id = self.world.documents[document].id.to_string();
        (self.app.vault().documents().into_iter())
            .find(|summary| summary.id == id)
            .and_then(|summary| summary.project)
    }

    /// The reply just written fills `document`'s box. While a reply an
    /// earlier fill wrote is still saved, the box saves over it: one of
    /// the document's own stays its, and one of a Project stays that
    /// Project's while the document is there. Otherwise the fill is a new
    /// reply where the document is, and a Project's earlier one stays.
    pub fn refill(&mut self, document: usize) {
        let tag = self.world.replies.len() - 1;
        let stored = self.stored_replies();
        let here = self.world.replies[tag].project.clone();
        let over = |(tags, project): &(Vec<usize>, Option<String>)| {
            tags.iter().any(|t| stored.contains(t)) && (project.is_none() || *project == here)
        };
        let (mut tags, project) = match self.world.boxes.remove(&document) {
            Some(saved) if over(&saved) => saved,
            _ => (vec![tag], here),
        };
        if !tags.contains(&tag) {
            tags.push(tag);
        }
        self.world.replies[tag].project = project.clone();
        self.world.boxes.insert(document, (tags, project));
    }

    /// The Project that owns the reply in `document`'s box, if one does: the
    /// box reads that Project's names, wherever the document is since
    /// (names-replies.md).
    pub fn box_owner(
        &mut self,
        document: usize,
        reply: &str,
    ) -> Result<Option<mdoc_vault::ReplyOwner>, String> {
        let tag = tag_of(reply)?;
        let project = (self.world.boxes.get(&document))
            .filter(|(tags, _)| tags.contains(&tag))
            .and_then(|(_, project)| project.clone());
        let there = self.projects();
        Ok(
            (project.filter(|project| there.contains(project)))
                .map(mdoc_vault::ReplyOwner::Project),
        )
    }

    /// The tags of the replies the Vault holds.
    pub fn stored_replies(&mut self) -> BTreeSet<usize> {
        let vault = self.app.vault();
        (vault.replies().into_iter())
            .filter_map(|summary| tag_of(&vault.reply(&summary.id).ok()?.markdown).ok())
            .collect()
    }

    /// The other documents of `document`'s Project.
    pub fn members_besides(&mut self, document: usize) -> Vec<usize> {
        let summaries = self.app.vault().documents();
        let project = |written: &Written| {
            (summaries.iter())
                .find(|summary| summary.id == written.id.as_str())
                .and_then(|summary| summary.project.clone())
        };
        let here = project(&self.world.documents[document]);
        (self.world.documents.iter().enumerate())
            .filter(|(other, written)| {
                *other != document && here.is_some() && project(written) == here
            })
            .map(|(other, _)| other)
            .collect()
    }

    /// The names the other documents of `document`'s Project mark.
    pub fn elsewhere(&mut self, document: usize) -> BTreeSet<usize> {
        (self.members_besides(document).into_iter())
            .map(|other| &self.world.documents[other])
            .flat_map(|other| other.marked.difference(&other.unnamed).copied())
            .collect()
    }

    /// An AI's reply to `document` as it reads now, its slots the
    /// document's; `None` while it shows no alias.
    pub fn reply_to(&mut self, document: usize, view: &D::View) -> Option<String> {
        let text = self.text(view);
        let slots: Vec<String> = (slots_of(&text).ok()?.into_iter())
            .map(|(_, slot)| slot.to_string())
            .collect();
        if slots.iter().all(|slot| name_in(slot) != Ok(None)) {
            return None;
        }
        let tag = self.world.replies.len();
        // A move the document's showing landed brings its merges first.
        self.follow_places();
        let then = self.same(document);
        let names = self.world.documents[document].names.to_vec();
        let places: HashMap<String, Option<String>> = self.places().into_iter().collect();
        let merges = self.pairs_at(document, &places);
        let holders = holders(&slots_of(&text).ok()?, &names, &merges).ok()?;
        let handed = self.world.documents[document].handed.clone();
        let shown = self.world.documents[document].shown.clone();
        let project = self.place(document);
        (self.world.replies).push(Pasted {
            names,
            then,
            document,
            project,
            holders,
            handed,
            shown,
        });
        Some(written_with(&format!("Reply {tag}"), &slots))
    }

    pub fn clipboard(&mut self, text: &str) {
        self.app.set_clipboard(text);
    }

    /// Copy for AI, or the Share tab's "Replace N and copy"; what it copied
    /// is checked.
    pub fn copy(&mut self, document: usize, replace: bool) -> Result<(), String> {
        let Some(view) = self.show(document) else {
            return Ok(());
        };
        let replaces = self.app.copy_replaces_first(&view);
        self.clipboard(BEFORE);
        match replaces && replace {
            true => {
                self.app.replace_and_copy(&view);
                // It looks for names by itself, and keeps what it proposes.
                let place = self.world.place_seen(document);
                let names = self.world.documents[document].names;
                self.world.places.perhaps(&place, &names);
            }
            false => self.app.copy_for_ai(&view),
        }
        self.settle();
        self.follow_history();
        // A move that landed while it settled, an earlier step's too,
        // brings its merges before the copy is judged (#1869).
        self.follow_places();
        let copied = self.app.clipboard();
        if copied == BEFORE {
            self.world.reached.refusals += 1;
            return self.refusal_names_its_remedy(document, &view);
        }
        self.world.reached.copies += 1;
        self.handed_out(document, &copied)?;
        let map = RestoreMap::from_names(self.app.names(&view));
        self.check_copy(document, "Copy for AI", &copied, &map)
    }

    /// A copy refused for a name written out while the tab shows nothing to
    /// act on names the step that lets it leave (#1961): Fix the words, or
    /// Close and reopen, after which the tab shows a proposal or copies.
    pub fn refusal_names_its_remedy(
        &mut self,
        document: usize,
        view: &D::View,
    ) -> Result<(), String> {
        let nothing = self.app.shows_nothing(view);
        let refusal = self.app.refusal(view);
        let Some((said, reason)) = refusal.filter(|_| nothing && !self.reopening) else {
            return Ok(());
        };
        match said {
            Said::PartlyHidden => {
                self.world.reached.fix_words += 1;
                return Ok(());
            }
            Said::Reopen => {}
            Said::WrittenOut => {
                self.world.reached.unnamed += 1;
                eprintln!("UNNAMED {document}: {reason}");
                return Ok(());
            }
            Said::Other => return Ok(()),
        }
        self.world.reached.reopens += 1;
        self.close(document);
        self.park();
        let Some(view) = self.show(document) else {
            return Ok(());
        };
        if !self.app.shows_nothing(&view) {
            return Ok(());
        }
        self.reopening = true;
        let copied = self.copy(document, false);
        self.reopening = false;
        copied?;
        let refused = self.app.refusal(&view).is_some();
        match refused {
            true => Err(format!("a reopen shows what stops a copy: {reason}")),
            false => Ok(()),
        }
    }

    /// Copy text: the text as it is leaves, never refused, and its aliases
    /// are recorded as Copy for AI's are (#1955 decision 7).
    pub fn copy_text(&mut self, document: usize) -> Result<(), String> {
        let Some(view) = self.show(document) else {
            return Ok(());
        };
        self.clipboard(BEFORE);
        self.app.copy_text(&view);
        self.settle();
        self.follow_history();
        self.follow_places();
        let copied = self.app.clipboard();
        if copied == BEFORE {
            return Ok(());
        }
        self.handed_out(document, &copied)
    }

    /// Replace Known Names in Clipboard over the letter as written: what it
    /// writes holds no name its owner's table knows, and its aliases are
    /// recorded; refused, the clipboard stays as it was (#1955 Q3).
    pub fn replace_clipboard(&mut self, document: usize) -> Result<(), String> {
        let Some(view) = self.show(document) else {
            return Ok(());
        };
        let names = self.world.documents[document].names;
        let slots: Vec<String> = (names.iter()).map(|n| NAMES[*n].0.to_string()).collect();
        let written = written_with("Clip", &slots);
        self.clipboard(&written);
        self.app.replace_clipboard(&view);
        // The names it replaced by: those known when it ran, before a scan
        // the open started finds more.
        let map = RestoreMap::from_names(self.app.names(&view));
        self.settle();
        self.follow_history();
        self.follow_places();
        let copied = self.app.clipboard();
        if copied == written {
            self.world.reached.refusals += 1;
            return Ok(());
        }
        self.world.reached.copies += 1;
        self.handed_out(document, &copied)?;
        if map.known_names(&copied) > 0 {
            return Err(format!(
                "Replace Known Names in Clipboard of document {document} left a known name: {copied}"
            ));
        }
        Ok(())
    }

    /// `copied` left `document` for an AI: whom each alias in it stood for
    /// is kept ([`holders`]) for the replies that answer it.
    pub fn handed_out(&mut self, document: usize, copied: &str) -> Result<(), String> {
        let places: HashMap<String, Option<String>> = self.places().into_iter().collect();
        let merges = self.pairs_at(document, &places);
        let written = &mut self.world.documents[document];
        for (alias, shown) in holders(&slots_of(copied)?, &written.names, &merges)? {
            written.handed.entry(alias).or_default().push(shown);
        }
        Ok(())
    }

    /// Nothing that left holds a known name, and its aliases name the
    /// people the document names.
    pub fn check_copy(
        &mut self,
        document: usize,
        what: &str,
        copied: &str,
        map: &RestoreMap,
    ) -> Result<(), String> {
        for name in self.known(document) {
            let name = NAMES[name].0;
            if copied.contains(name) {
                return Err(format!(
                    "{what} of document {document} leaked {name}: {copied}"
                ));
            }
        }
        let names = self.world.documents[document].names;
        let same = self.same(document);
        let mut aliases: HashMap<&str, usize> = HashMap::new();
        for ((_, slot), truth) in slots_of(copied)?.into_iter().zip(names) {
            if name_in(slot)?.is_none()
                && same[*aliases.entry(slot).or_insert(truth)] != same[truth]
            {
                return Err(format!(
                    "{what} of document {document} calls two people {slot}: {copied}"
                ));
            }
        }
        let restored = map.restore_in_place(copied).text;
        let due = self.due(document);
        check_restored(what, copied, &restored, &names, &same, &due)
    }

    /// The reply in `document`'s box, and what it restores to now.
    pub fn boxed(&mut self, document: usize) -> Option<(String, String)> {
        let view = self.view(document)?;
        let (reply, restored) = self.app.boxed(&view);
        (!reply.is_empty()).then_some((reply, restored))
    }

    /// A document that moved since the last check brings the merges in
    /// force where it was, less those that came apart where it went; the Project
    /// it left keeps them, a merge being a link in its names (#1527
    /// Decisions 15 and 21).
    pub fn follow_places(&mut self) {
        self.follow_shown();
        let places: HashMap<String, Option<String>> = self.places().into_iter().collect();
        let notice = self.app.notice();
        let projects = self.projects();
        let is_project = |place: &str| projects.iter().any(|project| project == place);
        if let Some((was, pairs, seen_notice)) = self.world.seen.take() {
            let apart = notice != seen_notice
                && (notice.as_deref()).is_some_and(|n| n.contains("are apart here"));
            for (d, mut pairs) in pairs.into_iter().enumerate() {
                let id = self.world.documents[d].id.to_string();
                let (before, now) = (was.get(&id), places.get(&id));
                if before == now {
                    continue;
                }
                // A Project's delete brings it home to its own table, whose
                // links win there (Decisions 62, 66): no notice says so, so
                // the names it held apart stay apart.
                let deleted = matches!(before, Some(Some(left)) if !projects.contains(left));
                if deleted
                    && now == Some(&None)
                    && let Some(own) = self.world.own_unfiled.get(&id)
                {
                    pairs.retain(|(a, b)| !held_apart(own, *a, *b));
                }
                // It brings its names: a question named each one forgotten
                // where it goes, live where it was.
                let key = |place: Option<&Option<String>>| {
                    place.cloned().flatten().unwrap_or_else(|| id.clone())
                };
                let (from, to) = (key(before), key(now));
                let World {
                    documents,
                    places: held,
                    agreed,
                    wrong_question,
                    ..
                } = &mut *self.world;
                let written = &mut documents[d];
                let asked = landed(agreed, d, &to);
                let (told, wrong) = held.told(&to, &asked);
                if let Some(p) = wrong {
                    *wrong_question = Some(format!(
                        "document {d} moved where {} is not forgotten, and a question named them",
                        NAMES[p].0
                    ));
                }
                let due = held.moved(&from, &to, &written.names, &mut written.shown, |person| {
                    told.contains(&person)
                });
                if let Some(person) = due.iter().find(|person| !told.contains(person)) {
                    *wrong_question = Some(format!(
                        "document {d} moved to where {} was forgotten, and nothing asked",
                        NAMES[*person].0
                    ));
                }
                // mdoc looks for names by itself in a Project a document
                // joins, and keeps what it proposes there.
                if now.is_some_and(Option::is_some) {
                    held.perhaps(&to, &written.names);
                }
                self.world.gone.insert(d);
                if let Some(Some(left)) = before {
                    (self.world.kept).extend(pairs.iter().map(|(a, b)| (left.clone(), *a, *b)));
                }
                // Told they are apart: those the place it went holds apart.
                if apart {
                    let owner = match now.cloned().flatten() {
                        Some(project) => mdoc_vault::Owner::Project(project),
                        None => mdoc_vault::Owner::Document(id.clone()),
                    };
                    let rows = table_rows(&self.app.vault(), owner);
                    pairs.retain(|(a, b)| !held_apart(&rows, *a, *b));
                }
                self.world.documents[d].carried.extend(pairs);
            }
        }
        if self.settled && !self.writing() {
            self.world.agreed.clear();
            self.world.going.clear();
        }
        let pairs = (0..self.world.documents.len())
            .map(|d| self.pairs_at(d, &places))
            .collect();
        let vault = self.app.vault();
        (self.world.places).keep(|place| places.contains_key(place) || is_project(place));
        for (id, place) in &places {
            if place.is_none() {
                let owner = mdoc_vault::Owner::Document(id.clone());
                (self.world.own_unfiled).insert(id.clone(), table_rows(&vault, owner));
            }
        }
        self.world.seen = Some((places, pairs, notice));
        self.remember();
    }

    /// What must hold after every step.
    pub fn check(&mut self) -> Result<(), String> {
        self.follow_places();
        if let Some(why) = self.world.wrong_question.take() {
            return Err(why);
        }
        // First, so a merge the Project took counts for the names below.
        self.check_merges()?;
        // Each reply's tokens by its tag, a box's until its saved reply's.
        let mut tokens_of: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
        for document in 0..DOCUMENTS.len() {
            let Some(view) = self.view(document) else {
                continue;
            };
            let names = self.world.documents[document].names;
            let (text, identities, ready) = (
                self.app.text(&view),
                self.app.names(&view),
                self.app.ready(&view),
            );
            // Not loaded yet: it shows nothing.
            if !ready || text.is_empty() {
                continue;
            }
            let map = RestoreMap::from_names(identities);
            let what = format!("document {document}");
            let same = self.same(document);
            let due = self.due(document);
            check_restored(
                &what,
                &text,
                &map.restore_in_place(&text).text,
                &names,
                &same,
                &due,
            )?;
            self.world.reached.aliases += usize::from(!map.is_empty());
            // A box moved since it was filled keeps the names it was
            // pasted for, or leaves an alias unrecognized: never another
            // name (#1781).
            if let Some((reply, restored)) = self.boxed(document) {
                self.world.reached.boxed += 1;
                let owner = self.box_owner(document, &reply)?;
                let tokens = self
                    .check_reply(BOX, &reply, &restored, owner.as_ref())
                    .map_err(|why| format!("document {document}'s {why}"))?;
                tokens_of.insert(tag_of(&reply)?, tokens);
            }
        }
        // What the Vault restores waits for the open documents' writes: a
        // reply box, a text or names still to save are written once their
        // pause ends, and the saved replies are judged then.
        let writing = self.writing() || (!self.ended && self.review_unwritten());
        let vault = self.app.vault();
        for summary in vault.replies() {
            let reply = vault.reply(&summary.id).expect("the Vault reads");
            self.world.reached.saved += 1;
            if writing {
                continue;
            }
            let stored = vault.restore_reply(&summary.id).expect("the Vault reads");
            let owner = Some(&reply.owner);
            let tokens = self.check_reply("a saved reply", &reply.markdown, &stored.text, owner)?;
            tokens_of.insert(tag_of(&reply.markdown)?, tokens);
            let shown = self.app.reply_page(&reply).expect("the Vault reads");
            self.check_reply("a reply's page", &reply.markdown, &shown, owner)?;
        }
        // How the replies end: what the last of these leaves is counted.
        if self.ended {
            let reached = &mut self.world.reached;
            reached.reply_tokens = tokens_of.values().map(|(known, _)| known).sum();
            reached.no_one = tokens_of.values().map(|(_, no_one)| no_one).sum();
        }
        self.check_ids()?;
        if self.settled {
            self.check_wordings()?;
        }
        Ok(())
    }

    /// Once written, what the shelf and the AI connector read of a document
    /// in no tab.
    pub fn check_stored(&mut self) -> Result<(), String> {
        let vault = self.app.vault();
        for document in 0..DOCUMENTS.len() {
            if self.open(document) {
                continue;
            }
            let id = self.world.documents[document].id.clone();
            if let Ok(text) = vault.text_for_ai(id.as_str()) {
                let names = vault
                    .known_identities(id.as_str())
                    .expect("the Vault reads");
                self.check_copy(
                    document,
                    "the Vault's text",
                    &text,
                    &RestoreMap::from_names(names),
                )?;
            }
        }
        Ok(())
    }

    /// Everything is written, and holds.
    pub fn end(&mut self) -> Result<(), String> {
        self.settle();
        self.settled = true;
        self.follow_history();
        // Every pause ended: saved replies are judged here, never skipped as
        // waiting for a review's autosave.
        self.ended = true;
        let checked = self.check();
        self.ended = false;
        checked?;
        self.check_stored()?;
        self.check_projects()
    }

    /// Once written, an alias in a document names the same person in its
    /// Project's names, which Restore Clipboard reads, as in itself.
    pub fn check_projects(&mut self) -> Result<(), String> {
        for document in 0..DOCUMENTS.len() {
            let Some(view) = self.view(document) else {
                continue;
            };
            let text = self.app.text(&view);
            let project = self.app.project(&view);
            let names = project.map(|_| self.app.door_names(&view));
            if let Some(names) = names.filter(|_| !text.is_empty()) {
                let what = format!("document {document}'s Project");
                let restored = RestoreMap::from_restorable(names)
                    .restore_in_place(&text)
                    .text;
                let truth = self.world.documents[document].names;
                let same = self.same(document);
                let due = self.due(document);
                check_restored(&what, &text, &restored, &truth, &same, &due)?;
            }
        }
        Ok(())
    }

    /// The reply `text`, `restored`, names the people of its slots, each
    /// one merged with them then or now, or no one. Slot by slot: a reply
    /// written during a merge gave the merged names one alias, which names
    /// one of them once the merge is undone (right by then), while a merge
    /// made since moves its other slots (right by now). `owner` is a saved
    /// reply's, or the Project's that owns a box's; any other box follows
    /// its document. Returns its tokens whose
    /// person is known and undisputed, and how many of them restore no one.
    pub fn check_reply(
        &mut self,
        what: &str,
        text: &str,
        restored: &str,
        owner: Option<&mdoc_vault::ReplyOwner>,
    ) -> Result<(usize, usize), String> {
        let Pasted {
            names,
            then,
            document,
            holders,
            handed,
            shown,
            ..
        } = self.world.replies[tag_of(text)?].clone();
        // A saved reply lives where it was saved, not where its document is
        // now: merges anywhere count.
        let now = self.same_anywhere();
        // The Project whose names restore it now, if one does.
        let places: HashMap<String, Option<String>> = self.places().into_iter().collect();
        let place_of = |id: &str| places.get(id).cloned().flatten();
        let place = match owner {
            Some(mdoc_vault::ReplyOwner::Project(project)) => Some(project.clone()),
            Some(mdoc_vault::ReplyOwner::Document(id)) => place_of(id),
            None => place_of(self.world.documents[document].id.as_str()),
        };
        // Where it restores, as the record of names has it.
        let names_at = place.clone().unwrap_or_else(|| match owner {
            Some(mdoc_vault::ReplyOwner::Document(id)) => id.clone(),
            _ => self.world.documents[document].id.to_string(),
        });
        // For the count alone: no one knows a name forgotten there.
        let forgotten: BTreeSet<usize> = (0..NAMES.len())
            .filter(|person| self.world.places.forgot(&names_at, *person))
            .collect();
        // And whom the other members' copies sent each alias for: one of
        // them may dispute it (#1818).
        let members: Vec<&Written> = (self.world.documents.iter().enumerate())
            .filter(|(other, written)| {
                *other != document && place.is_some() && place_of(written.id.as_str()) == place
            })
            .map(|(_, written)| written)
            .collect();
        let (mut known, mut no_one) = (0, 0);
        let ends = slots_of(restored)?;
        for ((((_, slot), (_, end)), truth), shown) in
            (slots_of(text)?.into_iter().zip(ends).zip(names)).zip(&shown)
        {
            if shown.is_alias()
                && name_in(end)? == Some(truth)
                && self.world.places.dead(&names_at, truth, shown)
            {
                return Err(format!(
                    "{what} names {end}, forgotten there: {text:?} restored to {restored:?}"
                ));
            }
            // An alias its document handed out before the reply was
            // written answers those copies (#1781): it means whom they all
            // sent it for, as merges join people now, or no one where they
            // disagree. One never handed out means its slot's person, or
            // one merged with them when the reply was written.
            let sent = handed.get(slot).map_or(&[][..], Vec::as_slice);
            let people: BTreeSet<usize> = match sent {
                [] => BTreeSet::from([truth]),
                _ => sent.iter().flatten().copied().collect(),
            };
            let class =
                |copy: &BTreeSet<usize>| copy.iter().map(|p| now[*p]).collect::<BTreeSet<_>>();
            let mut copies = sent.iter().map(class);
            let by_now = match copies.next() {
                Some(first) => copies.fold(first, |all, copy| &all & &copy),
                None => BTreeSet::from([now[truth]]),
            };
            let by_then = sent.is_empty().then_some(then[truth]);
            // Or, once that merge is undone, whoever the alias is of, as
            // merges join them now.
            let holder = (holders
                .get(slot)
                .filter(|_| sent.is_empty())
                .into_iter()
                .flatten())
            .map(|person| now[*person])
            .collect::<BTreeSet<_>>();
            let name = name_in(end)?;
            // An alias no exit ever carried restores no one (#1955
            // decision 10): every copy of every document is in `handed`.
            let carried = (self.world.documents.iter()).any(|w| w.handed.contains_key(slot));
            if !carried && name.is_some() && name_in(slot)?.is_none() {
                return Err(format!(
                    "{what} names {end} though no exit carried {slot}: {text:?} restored to {restored:?}"
                ));
            }
            if by_now.is_empty() {
                if name.is_some() {
                    return Err(format!(
                        "{what} names {end} where its copies disagreed: {text:?} restored to {restored:?}"
                    ));
                }
                continue;
            }
            let disputed = (members.iter())
                .flat_map(|member| member.handed.get(slot).into_iter().flatten())
                .any(|copy| class(copy).is_disjoint(&by_now));
            let token = name_in(slot)?.is_none() && people.is_disjoint(&forgotten) && !disputed;
            known += usize::from(token);
            // A reply's token may name no one: a Forget since, or an alias
            // the review gave up (#1548), leaves it unrecognized, never
            // wrong.
            let Some(name) = name else {
                no_one += usize::from(token);
                continue;
            };
            if !by_now.contains(&now[name])
                && by_then != Some(then[name])
                && !holder.contains(&now[name])
            {
                let stood: Vec<&str> = people.iter().map(|person| NAMES[*person].0).collect();
                return Err(format!(
                    "{what} names {end} where {} stood: {text:?} restored to {restored:?}",
                    stood.join(" or ")
                ));
            }
        }
        Ok((known, no_one))
    }
}

/// What [`Run::check_reply`] calls the reply box.
pub const BOX: &str = "reply box";

/// The tag a reply's text starts with.
pub fn tag_of(text: &str) -> Result<usize, String> {
    (text.strip_prefix("Reply "))
        .and_then(|rest| rest.split(' ').next()?.parse().ok())
        .ok_or_else(|| format!("a reply lost its tag: {text}"))
}

/// One alias as a review or a mapping gives it.
pub struct Claim {
    /// The Project, or the Unfiled document, whose aliases it is among.
    pub scope: String,
    /// The review or mapping that gives it.
    pub source: String,
    pub alias: String,
    pub id: String,
}

/// Which of [`NAMES`] `identity` and the names merged into it, through
/// links, hold among `identities`.
pub fn group_of(identities: &[Shows], identity: &Shows) -> Vec<usize> {
    let mut group = vec![identity];
    let mut at = 0;
    while let Some(next) = group.get(at) {
        let absorbed = (identities.iter())
            .filter(|e| next.absorbed.contains(&e.id) && !group.iter().any(|g| g.id == e.id));
        let absorbed: Vec<_> = absorbed.collect();
        group.extend(absorbed);
        at += 1;
    }
    group.into_iter().flat_map(names_of).collect()
}

/// Whether `rows`, a table as read, holds people `a` and `b` apart: both
/// Live there, and no group holds the two.
pub fn held_apart(rows: &[NameRow], a: usize, b: usize) -> bool {
    let root = |row: &NameRow| {
        let mut at = row;
        for _ in 0..rows.len() {
            match (at.merged_into.as_ref()).and_then(|to| rows.iter().find(|r| &r.id == to)) {
                Some(next) => at = next,
                None => break,
            }
        }
        at.id.clone()
    };
    let groups = |person: usize| -> BTreeSet<String> {
        (rows.iter())
            .filter(|row| row.originals.iter().any(|o| o == NAMES[person].0))
            .map(root)
            .collect()
    };
    let (a, b) = (groups(a), groups(b));
    !a.is_empty() && !b.is_empty() && a.is_disjoint(&b)
}

/// Which of [`NAMES`] `row` holds.
pub fn names_in(row: &NameRow) -> Vec<usize> {
    (row.originals.iter())
        .filter_map(|o| NAMES.iter().position(|(name, _)| name == o))
        .collect()
}

/// Which of [`NAMES`] `identity` holds.
pub fn names_of(identity: &Shows) -> Vec<usize> {
    (identity.originals.iter())
        .filter_map(|o| NAMES.iter().position(|(name, _)| **name == **o))
        .collect()
}

/// `restored`, made from `text`, names each slot's own person or one merged
/// with them (`same`), or no one, as `due` says: an alias of a name live
/// where the text is must restore, one of a name forgotten there must not.
pub fn check_restored(
    what: &str,
    text: &str,
    restored: &str,
    names: &[usize],
    same: &[usize; 6],
    due: &Due,
) -> Result<(), String> {
    let slots = slots_of(text)?.into_iter().zip(slots_of(restored)?);
    for (at, (((_, written), (_, slot)), truth)) in slots.zip(names).enumerate() {
        let name = name_in(slot)?;
        if due.no_one[at] && name.is_some() && name_in(written)?.is_none() {
            return Err(format!(
                "{what} names {slot}, forgotten there: {text:?} restored to {restored:?}"
            ));
        }
        if name.is_none() && due.someone[at] {
            return Err(format!(
                "{what} leaves {slot} unrestored where {} stood: {text:?} restored to {restored:?}",
                NAMES[*truth].0
            ));
        }
        if name.is_some_and(|name| same[name] != same[*truth]) {
            return Err(format!(
                "{what} names {slot} where {} stood: {text:?} restored to {restored:?}",
                NAMES[*truth].0
            ));
        }
    }
    Ok(())
}

/// Run `ops` in `folder`, empty, from three documents just opened.
pub fn run_in<L: Launcher>(
    app: &mut L,
    folder: &Path,
    finder: fn(&str) -> Vec<Detection>,
    ops: &[Op],
    fault: Option<L::Fault>,
) -> Result<Reached, String> {
    let root = folder.join("vault");
    let mut world = World {
        finder,
        documents: Vec::new(),
        projects: Vec::new(),
        called: BTreeMap::new(),
        replies: Vec::new(),
        reached: Reached::default(),
        merges: Vec::new(),
        kept: BTreeSet::new(),
        left_unfiled: BTreeMap::new(),
        own_unfiled: BTreeMap::new(),
        named: BTreeMap::new(),
        live: BTreeSet::new(),
        seen: None,
        places: Places::default(),
        agreed: Vec::new(),
        going: BTreeSet::new(),
        gone: BTreeSet::new(),
        cancels: false,
        wrong_question: None,
        boxes: HashMap::new(),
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
        let first = world.documents.is_empty();
        let mut app = app.launch(&root);
        if world.documents.is_empty() {
            for (at, names) in DOCUMENTS.into_iter().enumerate() {
                let slots: Vec<_> = names.iter().map(|n| NAMES[*n].0.to_string()).collect();
                let path = folder.join(format!("letter{at}.md"));
                std::fs::write(&path, written_with(&format!("Letter {at}"), &slots)).unwrap();
                let id = app.open_file(&path);
                world.documents.push(Written {
                    id,
                    names,
                    marked: BTreeSet::new(),
                    marked_at: HashMap::new(),
                    found: BTreeSet::new(),
                    unnamed: BTreeSet::new(),
                    merged: BTreeSet::new(),
                    merged_at: HashMap::new(),
                    carried: BTreeSet::new(),
                    forgotten: BTreeSet::new(),
                    shown: Default::default(),
                    named: BTreeSet::new(),
                    handed: Handed::new(),
                });
            }
        }
        let mut this = Run {
            app: &mut app,
            world: &mut world,
            settled: true,
            ended: false,
            undoing: None,
            reopening: false,
        };
        this.park();
        if !first {
            this.started();
        }
        this.follow_history();
        this.check()?;
        for op in ops {
            let result = this.step(*op);
            result.map_err(|why| format!("after {}: {why}", print(&[*op])))?;
        }
        if let Some(fault) = fault.filter(|_| last.is_none()) {
            L::inject(fault, &mut this)?;
        }
        this.end()?;
        if let Some(last) = last {
            let projects = this.projects();
            // Every tab closes, and its box with it.
            this.world.boxes.clear();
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
/// Project or its replies and every document, none of them in it (#1955
/// decision 15).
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
    for reply in vault.project_replies(project) {
        if reply.owner == mdoc_vault::ReplyOwner::Project(project.into()) {
            goes.push(reply.id);
        }
    }
    let before = read();
    left.store(stop, Ordering::SeqCst);
    drop(vault.delete_project(project, mdoc_vault::ProjectDocuments::MoveToUnfiled));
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
