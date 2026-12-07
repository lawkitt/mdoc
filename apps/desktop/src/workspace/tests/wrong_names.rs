//! A property test for wrong names (#1493): random sequences of mark,
//! cancel, undo, redo, scan, apply, save, move, undo of a move, delete of a
//! Project, paste of a reply, reopen, restart, Copy for AI, merge (Same as),
//! rename to a custom alias and Forget from the Project page on the real
//! tab shell. After every step, settled or not, no alias may restore to
//! another person (in a document, in the reply box, in a saved reply), no
//! alias, current or earlier, may name two ids among the open members and
//! their Project, an undone merge leaves every alias naming whom it named
//! before, and no copy may hold a name the document or its Project knows.
//!
//! What is right is known from outside the app: each document's text is a
//! row of [`CUTS`] with one name between each two, so a text, a copy and a
//! reply are read slot by slot against the names the document was written
//! with, never against the app's own mapping.
//!
//! - **On a pull request** the same 20 seeds run each time, so the whole file
//!   stays under 30 seconds. **The nightly** runs the ignored test (`just
//!   wrong-names`) for `MDOC_WRONG_NAMES_SECONDS` from
//!   `MDOC_WRONG_NAMES_SEED`, and opens an issue with the first that fails
//!   (`MDOC_WRONG_NAMES_FOUND` names its file).
//! - **A failure** prints its seed and its shortest failing sequence, ready
//!   to paste into [`FOUND`], where every sequence found stays as a fixed
//!   test.
//! - **A rule an open issue breaks** has its sequence in [`OPEN`] while
//!   the issue is open.
//! - A reply is always written from the aliases its document shows when it
//!   is pasted. One answering a copy older than a renumbering names what its
//!   aliases name by then, which the app cannot know.
use super::*;
use crate::review::{CopyForAi, TEST_SCAN, refusal::Step};
use mdoc_pii::{
    Category::{self, Organization, Person},
    Detection, Recognizer,
    restore::RestoreMap,
};
use mdoc_store::document_id::VaultId;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    panic::{AssertUnwindSafe, catch_unwind},
    time::{Duration, Instant},
};

/// Everyone named. No two share a word, so no wording is part of another.
const NAMES: [(&str, Category); 6] = [
    ("Anna Petrova", Person),
    ("Boris Ivanov", Person),
    ("Clara Moss", Person),
    ("Northwind Ltd", Organization),
    ("Elm Row LLP", Organization),
    ("Dmitry Orlov", Person),
];

/// The documents, as the names between their cuts. The order differs, so
/// the same people get other aliases in each.
const DOCUMENTS: [[usize; 6]; 3] = [[0, 1, 3, 4, 2, 0], [1, 0, 4, 3, 5, 1], [2, 5, 0, 1, 3, 4]];

/// What stands around a text's names. No cut is in a name or an alias.
const CUTS: [&str; 7] = [
    " opens with ",
    ", goes on to ",
    ", turns to ",
    ", returns to ",
    ", speaks of ",
    " and closes with ",
    " at last.",
];

/// A document's text, or a reply's, with `slots` between its cuts.
fn written_with(title: &str, slots: &[String]) -> String {
    let mut text = title.to_string();
    for (cut, slot) in CUTS.iter().zip(slots) {
        text += cut;
        text += slot;
    }
    text + CUTS[CUTS.len() - 1]
}

/// The slots of a text [`written_with`] made, each with its range.
fn slots_of(text: &str) -> Result<Vec<(std::ops::Range<usize>, &str)>, String> {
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
const CUSTOM: [&str; 3] = ["WITNESS", "CLIENT", "COUNSEL"];

/// Which of [`NAMES`] `slot` is, or `None` for an alias.
fn name_in(slot: &str) -> Result<Option<usize>, String> {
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
const FINDERS: [fn(&str) -> Vec<Detection>; 3] = [
    |text| found(text, &[0, 1, 2, 3, 4, 5]),
    |text| found(text, &[0, 3]),
    |_| Vec::new(),
];

fn finder(seed: u64) -> fn(&str) -> Vec<Detection> {
    FINDERS[seed as usize % FINDERS.len()]
}

fn found(text: &str, names: &[usize]) -> Vec<Detection> {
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
enum Kind {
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
    FillBox,
    PasteReply,
    Close,
    Reopen,
    Restart,
    CopyOut,
    ReplaceAndCopy,
    Merge,
    Rename,
    Forget,
}
use Kind::{
    Apply, Cancel, Close, CopyOut, DeleteProject, FillBox, Forget, Mark, Merge, Move, MoveNew,
    PasteReply, Redo, Rename, Reopen, ReplaceAndCopy, Restart, Save, Scan, Undo, UndoMove,
};

/// How often each step comes.
const WEIGHTS: [(Kind, u64); 21] = [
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
    (Merge, 8),
    (Rename, 6),
    (Forget, 6),
];

/// One step: `a` and `b` pick among what there is when it runs (a document,
/// a name, a Project), so a sequence with steps left out still runs. Without
/// `park`, the next step comes before this one's work is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Op {
    kind: Kind,
    a: u8,
    b: u8,
    park: bool,
}

/// A step as a failure prints it.
const fn op(kind: Kind, a: u8, b: u8, park: bool) -> Op {
    Op { kind, a, b, park }
}

fn print(ops: &[Op]) -> String {
    (ops.iter())
        .map(|op| format!("op({:?}, {}, {}, {}), ", op.kind, op.a, op.b, op.park))
        .collect()
}

/// SplitMix64: the same numbers for a seed everywhere.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// The sequence of `seed`. Steps at random seldom meet, so it keeps to a
/// document for a while, starts most documents with aliases, follows a mark
/// with its Cancel and a move with its Undo, and a merge with an Undo in its
/// own document or in another, and sometimes its Redo.
fn sequence(seed: u64) -> Vec<Op> {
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
        ops.push(op(kind, document, rng.below(12) as u8, rng.below(4) > 0));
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
struct Pasted {
    /// Its slots.
    names: Vec<usize>,
    /// Which names were one by a merge when it was written: one alias
    /// then, either may be meant after the merge's Undo.
    then: [usize; 6],
    /// The document it answers, and where that document was then.
    document: usize,
    place: Option<String>,
    /// It was saved while its document was there.
    saved_there: bool,
    /// Its document moved before it was saved: its tokens were read in
    /// another table, where its aliases may be other names' (#1527
    /// Decision 57), so nothing is judged of the reply saved.
    read_elsewhere: bool,
}

/// What one sequence knows from outside the app.
struct World {
    finder: fn(&str) -> Vec<Detection>,
    documents: Vec<Written>,
    projects: Vec<String>,
    /// Each pasted reply, by the tag its text starts with.
    replies: Vec<Pasted>,
    /// How much the sequence reached, for [`Reached`].
    reached: Reached,
    /// Each merge made: what every alias named before it.
    merges: Vec<Merged>,
    /// Names one by a merge a Project took: an Undo keeps them one (#1527
    /// Decision 19).
    kept: BTreeSet<(String, usize, usize)>,
    /// Each document's own names when it last left Unfiled by a quiet move:
    /// what an Undo of that move lands among.
    left_unfiled: BTreeMap<String, Vec<NameRow>>,
    /// Each document's place, the merges in force there and the notice, as
    /// the last check saw them: a move since brings those merges along.
    seen: Option<Seen>,
}

/// Each document's place, the merges in force there and the notice.
type Seen = (
    HashMap<String, Option<String>>,
    Vec<BTreeSet<(usize, usize)>>,
    Option<String>,
);

/// A merge made in a document, for its Undo.
struct Merged {
    document: usize,
    /// The document's editor before the merge: back there, it is undone.
    before: (gpui::EntityId, u64, u64),
    /// Every alias, current or earlier, of the document and its Project
    /// that named one id before the merge, and that id.
    named: Vec<(String, String)>,
    /// Away from `before` since last checked there.
    armed: bool,
    /// The names changed since outside the document's history, by another
    /// member's merge or rename, a Forget or a move: an Undo there no
    /// longer brings back what was.
    stale: bool,
    /// The ids merged: the one merged away, and the one it joined.
    ids: (String, String),
    /// Seen in its Project's names: an Undo no longer splits it (#1527
    /// Decision 19).
    folded: bool,
    /// Which of [`NAMES`] it made one.
    pairs: Vec<(usize, usize)>,
}

struct Written {
    id: VaultId,
    names: [usize; 6],
    /// The names marked by hand and not taken back.
    marked: BTreeSet<usize>,
    /// `marked` at each state of the editor's history.
    marked_at: HashMap<(gpui::EntityId, u64, u64), BTreeSet<usize>>,
    /// The names a scan found in it, known for good.
    found: BTreeSet<usize>,
    /// The names merged by hand, two by two, as its editor is now.
    merged: BTreeSet<(usize, usize)>,
    /// `merged` at each state of the editor's history.
    merged_at: HashMap<(gpui::EntityId, u64, u64), BTreeSet<(usize, usize)>>,
    /// Merges in force where it was, brought along by its moves: whole or
    /// linked where it went (#1527 Decision 21).
    carried: BTreeSet<(usize, usize)>,
    /// Names forgotten while it was a member: its text may keep their old
    /// aliases, which nothing restores, though they are marked again.
    forgotten: BTreeSet<usize>,
}

/// What sequences did, so a generator that stops reaching something fails.
#[derive(Clone, Copy, Debug, Default)]
struct Reached {
    copies: usize,
    refusals: usize,
    aliases: usize,
    boxed: usize,
    saved: usize,
    cancels: usize,
    moves_undone: usize,
    projects_deleted: usize,
    merges: usize,
    renames: usize,
    forgets: usize,
    /// Moves bringing a merged group (#1527 Decision 21): none of its names
    /// held where it went, so it arrived whole;
    arrived_whole: usize,
    /// one group there held some, so the rest arrived linked into it;
    arrived_joined: usize,
    /// and the same back Unfiled by a move's Undo;
    joined_on_undo: usize,
    /// two or more groups there held them, so it came apart.
    came_apart: usize,
}

impl Reached {
    /// Every kind of thing was done.
    fn check(&self) {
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
        ];
        assert!(reached.iter().all(|times| *times > 0), "{self:?}");
    }
    fn add(&mut self, other: Self) {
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
    }
}

/// Why a sequence failed.
#[derive(Debug)]
enum Failure {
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

/// Whether names new among `was` arrived linked to one another (a group
/// arriving whole), and whether some arrived linked into a group `was`
/// held (#1527 Decision 21).
fn arrival(was: &[NameRow], is: &[NameRow]) -> (bool, bool) {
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

/// What [`Run::check_held`] compares.
struct Held {
    names: BTreeMap<String, Vec<NameRow>>,
    places: BTreeMap<String, Option<String>>,
    /// Each Unfiled document's own names.
    unfiled: BTreeMap<String, Vec<NameRow>>,
    notice: Option<String>,
}

/// A sequence's window, until its next restart.
struct Run<'a> {
    tabs: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    world: &'a mut World,
    /// Whether the last step's work is done.
    settled: bool,
    /// Every pause has ended ([`Self::end`]): saved replies are judged
    /// whatever still waits.
    ended: bool,
    /// Each document's place before an Undo of a move: one refused
    /// (#1527 Decision 20) moves nothing.
    undoing: Option<Vec<(String, Option<String>)>>,
}

impl Run<'_> {
    fn park(&mut self) {
        self.cx.run_until_parked();
    }

    /// Pauses end: edits are scanned and what waits is written.
    fn settle(&mut self) {
        for millis in [1600, 800, 800] {
            self.cx
                .executor()
                .advance_clock(Duration::from_millis(millis));
            self.park();
        }
    }

    fn open(&mut self, document: usize) -> Option<u64> {
        let id =
            mdoc_store::document_id::DocumentId::Vault(self.world.documents[document].id.clone());
        self.cx
            .update(|_, cx| self.tabs.read(cx).find_document(&id, None, cx))
    }

    /// The tab and view of `document`, opened and shown.
    fn show(&mut self, document: usize) -> Option<(u64, Entity<DocumentView>)> {
        let id = self.world.documents[document].id.clone();
        self.tabs.update_in(self.cx, |tabs, window, cx| {
            tabs.open_vault_document(id, window, cx)
        });
        self.park();
        let tab = self.open(document)?;
        self.tabs
            .update_in(self.cx, |tabs, window, cx| tabs.activate(tab, window, cx));
        self.park();
        let view = (self.cx).update(|_, cx| self.tabs.read(cx).tabs.get(tab)?.view().cloned())?;
        Some((tab, view))
    }

    fn view(&mut self, document: usize) -> Option<Entity<DocumentView>> {
        let tab = self.open(document)?;
        (self.cx).update(|_, cx| self.tabs.read(cx).tabs.get(tab)?.view().cloned())
    }

    fn text(&mut self, view: &Entity<DocumentView>) -> String {
        (self.cx).update(|_, cx| view.read(cx).editor.read(cx).text().to_owned())
    }

    /// Where `view`'s editor is in its history.
    fn at(&mut self, view: &Entity<DocumentView>) -> (gpui::EntityId, u64, u64) {
        self.cx.update(|_, cx| {
            let this = view.read(cx);
            let history = this.editor.read(cx).history_id();
            (view.entity_id(), this.session.generation, history)
        })
    }

    /// The Projects there are, in the order they were first seen: their ids
    /// are random, and a sequence runs the same each time.
    fn projects(&mut self) -> Vec<String> {
        let there: Vec<String> = (vault(&self.tabs, self.cx).projects().into_iter())
            .map(|project| project.id)
            .collect();
        let seen = &mut self.world.projects;
        seen.retain(|id| there.contains(id));
        for id in there {
            if !seen.contains(&id) {
                seen.push(id);
            }
        }
        seen.clone()
    }

    fn step(&mut self, op: Op) -> Result<(), String> {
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
            Mark => self.mark(document, op.b as usize % 6)?,
            Cancel => self.cancel(),
            Undo | Redo => self.travel(document, op.kind == Undo),
            Scan => {
                if let Some((_, view)) = self.show(document) {
                    let text = self.text(&view);
                    let ready = view.read_with(self.cx, |view, _| {
                        view.can_copy_markdown() && !view.pii.scanning()
                    });
                    if ready {
                        let found = (self.world.finder)(&text);
                        let names = (found.iter()).filter_map(|detection| {
                            name_in(&text[detection.range.clone()]).ok().flatten()
                        });
                        self.world.documents[document].found.extend(names);
                        view.update(self.cx, |view, cx| view.scan_finding(found, cx));
                    }
                }
            }
            Apply => {
                if let Some((_, view)) = self.show(document) {
                    view.update_in(self.cx, |view, window, cx| {
                        view.apply_all_pii(&PiiApplyAll, window, cx)
                    });
                }
            }
            Save => self.end()?,
            Move => {
                let mut places = vec![None];
                places.extend(self.projects().into_iter().map(Some));
                let to = places[op.b as usize % places.len()].clone();
                let id = self.world.documents[document].id.clone();
                self.tabs.update_in(self.cx, |tabs, window, cx| {
                    tabs.move_document(id, to, window, cx)
                });
            }
            MoveNew => {
                let id = self.world.documents[document].id.clone();
                self.tabs.update_in(self.cx, |tabs, window, cx| {
                    tabs.move_document_to_new_project(id, window, cx)
                });
            }
            UndoMove => {
                let offered =
                    (self.cx).update(|_, cx| self.tabs.read(cx).project_ui.toast.is_some());
                self.world.reached.moves_undone += usize::from(offered);
                // After an unsettled step, another move may still land.
                self.undoing = (offered && self.settled).then(|| self.places());
                self.tabs.update(self.cx, |tabs, _| tabs.notices.dismiss());
                self.tabs
                    .update_in(self.cx, |tabs, window, cx| tabs.undo_move(window, cx));
            }
            DeleteProject => {
                let projects = self.projects();
                if !projects.is_empty() {
                    let project = projects[op.b as usize % projects.len()].clone();
                    let empty = self.tabs.update_in(self.cx, |tabs, window, cx| {
                        let empty = tabs.project_members(&project).is_empty();
                        tabs.delete_project(project, window, cx);
                        empty
                    });
                    self.park();
                    if self.cx.has_pending_prompt() {
                        self.cx.simulate_prompt_answer(if empty {
                            "Delete"
                        } else {
                            "Move to Unfiled"
                        });
                        self.world.reached.projects_deleted += 1;
                    }
                }
            }
            FillBox => {
                if let Some((_, view)) = self.show(document)
                    && let Some(reply) = self.reply_to(document, &view)
                {
                    view.update_in(self.cx, |view, window, cx| {
                        view.fill_reply(&reply, window, cx)
                    });
                }
            }
            PasteReply => {
                if let Some((_, view)) = self.show(document)
                    && let Some(reply) = self.reply_to(document, &view)
                {
                    self.clipboard(&reply);
                    view.update_in(self.cx, |view, window, cx| {
                        view.paste_ai_response(&PasteAiResponse, window, cx)
                    });
                    // Its save is queued before any move after it.
                    if let Some(pasted) = self.world.replies.last_mut() {
                        pasted.saved_there = true;
                    }
                }
            }
            Close | Reopen => {
                if let Some(tab) = self.open(document) {
                    self.tabs
                        .update_in(self.cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
                }
                if op.kind == Reopen {
                    self.park();
                    self.show(document);
                }
            }
            Restart => unreachable!("run by the sequence"),
            CopyOut | ReplaceAndCopy => self.copy(document, op.kind == ReplaceAndCopy)?,
            Merge => self.merge(document, op.b as usize),
            Rename => self.rename(document, op.b as usize),
            Forget => self.forget(document, op.b as usize),
        }
        self.projects();
        self.settled = op.park || self.cx.has_pending_prompt();
        if self.settled {
            self.park();
            // A delete asking again, a move's question: not here.
            while self.cx.has_pending_prompt() {
                self.cx.simulate_prompt_answer("Cancel");
                self.park();
            }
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
    fn places(&mut self) -> Vec<(String, Option<String>)> {
        let mut places: Vec<_> = (vault(&self.tabs, self.cx).documents().into_iter())
            .map(|summary| (summary.id, summary.project))
            .collect();
        places.sort();
        places
    }

    /// An Undo of a move either moves it back or, refused, moves nothing.
    fn check_refused(&mut self, before: &[(String, Option<String>)]) -> Result<(), String> {
        let notice = self
            .cx
            .update(|_, cx| (self.tabs.read(cx).notices.message()).map(str::to_owned));
        let refused = notice.is_some_and(|n| n.ends_with("names changed since the move."));
        if refused && self.places() != before {
            return Err("an Undo of a move was refused, yet a document moved".into());
        }
        Ok(())
    }

    /// The identities of `document`'s review with an id, by alias.
    fn identities(&mut self, view: &Entity<DocumentView>) -> Vec<crate::names::Held> {
        let mut identities: Vec<_> = (view
            .read_with(self.cx, |view, _| crate::names::held(view.pii.review())))
        .into_iter()
        .filter(|e| !e.id.is_empty())
        .collect();
        identities.sort_by(|a, b| a.alias.cmp(&b.alias));
        identities
    }

    /// Same as: merge one of `document`'s names into another of its
    /// category, as the mapping panel does.
    fn merge(&mut self, document: usize, pick: usize) {
        let Some((_, view)) = self.show(document) else {
            return;
        };
        let identities = self.identities(&view);
        if identities.is_empty() {
            return;
        }
        let from = &identities[pick % identities.len()];
        let others: Vec<_> = (identities.iter())
            .filter(|e| e.category == from.category && e.id != from.id)
            .collect();
        if others.is_empty() {
            return;
        }
        let into = others[pick / 2 % others.len()];
        let pairs: Vec<_> = (names_of(from).into_iter())
            .flat_map(|a| {
                names_of(into)
                    .into_iter()
                    .map(move |b| (a.min(b), a.max(b)))
            })
            .collect();
        let before = self.at(&view);
        let named = self.claims_around(document);
        let merged_ids = (from.id.clone(), into.id.clone());
        let (from, into) = (from.alias.clone(), into.alias.clone());
        view.update(self.cx, |view, cx| {
            let review = view.pii.review();
            let ids = (
                crate::names::called(review, &from),
                crate::names::called(review, &into),
            );
            if let (Some(from), Some(into)) = ids {
                view.merge_identities(from, into, cx);
            }
        });
        let after = self.at(&view);
        if before == after {
            return;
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
    }

    /// Rename one of `document`'s names to a custom alias as one undo step;
    /// past the sixth pick, a reply written before the rename fills the box.
    fn rename(&mut self, document: usize, pick: usize) {
        let Some((_, view)) = self.show(document) else {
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
        let earlier = self.reply_to(document, &view);
        let alias = target.alias.clone();
        let renamed = view.update(self.cx, |view, cx| {
            let id = crate::names::called(view.pii.review(), &alias)?;
            view.rename_identity(id, custom, cx).ok()
        });
        if renamed.is_none() {
            return;
        }
        self.world.reached.renames += 1;
        if pick >= 6
            && let Some(reply) = earlier
        {
            view.update_in(self.cx, |view, window, cx| {
                view.fill_reply(&reply, window, cx)
            });
        }
    }

    /// Forget one of the names of `document`'s Project from its Project
    /// page: the names merged into it go too.
    fn forget(&mut self, document: usize, pick: usize) {
        let summaries = vault(&self.tabs, self.cx).documents();
        let project_of = |written: &Written| {
            (summaries.iter())
                .find(|summary| summary.id == written.id.as_str())
                .and_then(|summary| summary.project.clone())
        };
        let Some(project) = project_of(&self.world.documents[document]) else {
            return;
        };
        let identities = self.cx.update(|_, cx| {
            let tabs = self.tabs.read(cx);
            tabs.projects.project(&project)?;
            let vault = tabs.opened_vault()?;
            Some(table_identities(
                &vault,
                mdoc_vault::Owner::Project(project.clone()),
            ))
        });
        let mut identities: Vec<_> = (identities.unwrap_or_default().into_iter())
            .filter(|identity| !identity.originals.is_empty())
            .collect();
        if identities.is_empty() {
            return;
        }
        identities.sort_by(|a, b| a.alias.cmp(&b.alias));
        let target = identities[pick % identities.len()].clone();
        let mut forgotten: BTreeSet<usize> = BTreeSet::new();
        // Forget takes the names linked with it too (#1527 Decision 16): its
        // whole group, through links either way.
        let root = self.root_in(&identities, &target.id);
        for identity in &identities {
            if self.root_in(&identities, &identity.id) == root {
                forgotten.extend(
                    (identity.originals.iter())
                        .filter_map(|o| NAMES.iter().position(|(name, _)| name == o)),
                );
            }
        }
        // And in an open member, the names its review links with it, a
        // merge not yet in the Project's names.
        for member in 0..self.world.documents.len() {
            if project_of(&self.world.documents[member]).as_ref() != Some(&project) {
                continue;
            }
            let Some(view) = self.view(member) else {
                continue;
            };
            let exported = view.read_with(self.cx, |view, _| crate::names::held(view.pii.review()));
            for e in &exported {
                if e.id == target.id || e.absorbed.contains(&target.id) {
                    forgotten.extend(names_of(e));
                }
            }
        }
        self.tabs.update(self.cx, |tabs, cx| {
            tabs.forget_project_group(&project, &target.id, cx)
        });
        self.world.reached.forgets += 1;
        // Its members know those names no more, in their history too, until
        // marked or found again.
        for written in &mut self.world.documents {
            if project_of(written).as_ref() == Some(&project) {
                for marked in
                    std::iter::once(&mut written.marked).chain(written.marked_at.values_mut())
                {
                    marked.retain(|name| !forgotten.contains(name));
                }
                written.found.retain(|name| !forgotten.contains(name));
                written.forgotten.extend(&forgotten);
            }
        }
    }

    /// Every alias, current or earlier, that the open members of each
    /// Project and the Project itself give, or an Unfiled document alone,
    /// with the id it names and the ids folded into another.
    fn claims(&mut self) -> (Vec<Claim>, BTreeSet<(String, String)>) {
        let mut claims = Vec::new();
        let mut folded = BTreeSet::new();
        let mut projects = BTreeSet::new();
        for document in 0..DOCUMENTS.len() {
            let Some(view) = self.view(document) else {
                continue;
            };
            let (project, ready, identities, groups) = view.read_with(self.cx, |view, _| {
                let review = view.pii.review();
                // A name merged into another shows as that one: its
                // occurrences take the alias of the name it is in.
                let groups: HashMap<String, String> = (crate::names::held(review).into_iter())
                    .flat_map(|e| (e.absorbed.into_iter()).map(move |a| (a, e.id.clone())))
                    .collect();
                (
                    view.project.link().map(|link| link.id.clone()),
                    view.lifecycle.ready(),
                    crate::names::held(review),
                    groups,
                )
            });
            if !ready {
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
            let identities = self.cx.update(|_, cx| {
                let tabs = self.tabs.read(cx);
                tabs.projects.project(&project)?;
                let vault = tabs.opened_vault()?;
                Some(table_identities(
                    &vault,
                    mdoc_vault::Owner::Project(project.clone()),
                ))
            });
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
    fn claims_around(&mut self, document: usize) -> Vec<Claim> {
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
    fn check_ids(&mut self) -> Result<(), String> {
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
    fn check_merges(&mut self) -> Result<(), String> {
        for at in 0..self.world.merges.len() {
            let document = self.world.merges[at].document;
            let Some(view) = self.view(document) else {
                continue;
            };
            let here = self.at(&view);
            let settled = self.settled;
            let project = view.read_with(self.cx, |view, _| {
                view.project.link().map(|link| link.id.clone())
            });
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
    fn writing(&mut self) -> bool {
        let mut writing = false;
        for document in 0..DOCUMENTS.len() {
            let Some(tab) = self.open(document) else {
                continue;
            };
            writing |= self.cx.update(|_, cx| {
                let tabs = self.tabs.read(cx);
                let Some(view) = tabs.tabs.get(tab).and_then(|tab| tab.view()) else {
                    return false;
                };
                let view = view.read(cx);
                tabs.write_pending_for(tab, cx)
                    || view.unsaved(cx)
                    || view.reply.unsaved().is_some()
            });
        }
        writing
    }

    /// Whether an open document's review changed with no change of its text
    /// (an Undo of a merge of names not applied yet): its autosave is due,
    /// and its names are not written until then.
    fn review_unwritten(&mut self) -> bool {
        (0..DOCUMENTS.len()).any(|document| {
            self.view(document).is_some_and(|view| {
                view.read_with(self.cx, |view, _| {
                    view.saved_review() != view.session.document.review
                })
            })
        })
    }

    /// Every Project's names as stored, and each document's place.
    fn held(&mut self) -> Held {
        let vault = vault(&self.tabs, self.cx);
        let names = (vault.projects().into_iter())
            .map(|summary| {
                let owner = mdoc_vault::Owner::Project(summary.id.clone());
                (summary.id, table_identities(&vault, owner))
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
                    table_identities(&vault, mdoc_vault::Owner::Document(id.clone())),
                )
            })
            .collect();
        let notice =
            (self.cx).update(|_, cx| (self.tabs.read(cx).notices.message()).map(str::to_owned));
        Held {
            names,
            places,
            unfiled,
            notice,
        }
    }

    /// The move rule: a move adds names to the place a document joins, and
    /// never changes one held there before, its alias, wordings or links.
    fn check_held(&mut self, before: &Held, undo: bool) -> Result<(), String> {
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
                let wordings = |i: &NameRow| i.originals.iter().cloned().collect::<BTreeSet<_>>();
                if new.alias != old.alias
                    || wordings(new) != wordings(old)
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
    /// Project would name one person two ways.
    fn check_wordings(&mut self) -> Result<(), String> {
        for project in self.projects() {
            let identities = self.cx.update(|_, cx| {
                let tabs = self.tabs.read(cx);
                tabs.projects.project(&project)?;
                let vault = tabs.opened_vault()?;
                Some(table_identities(
                    &vault,
                    mdoc_vault::Owner::Project(project.clone()),
                ))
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
    fn root_in(&self, identities: &[NameRow], id: &str) -> String {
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
    fn project_links(&mut self, project: &str, ids: &(String, String)) -> bool {
        let identities = self.cx.update(|_, cx| {
            let tabs = self.tabs.read(cx);
            tabs.projects.project(project)?;
            let vault = tabs.opened_vault()?;
            Some(table_identities(
                &vault,
                mdoc_vault::Owner::Project(project.to_string()),
            ))
        });
        let identities = identities.unwrap_or_default();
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
    fn check_members_follow(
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
            let (member, identities) = view.read_with(self.cx, |view, _| {
                (
                    view.project.link().map(|link| link.id.clone()),
                    crate::names::held(view.pii.review()),
                )
            });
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
    fn same(&mut self, document: usize) -> [usize; 6] {
        let places: HashMap<String, Option<String>> = self.places().into_iter().collect();
        join(&self.pairs_at(document, &places))
    }

    /// [`Self::same`] with every merge anywhere, for a saved reply.
    fn same_anywhere(&self) -> [usize; 6] {
        let pairs: BTreeSet<(usize, usize)> = (self.world.documents.iter())
            .flat_map(|written| written.merged.iter().chain(&written.carried).copied())
            .chain(self.world.kept.iter().map(|(_, a, b)| (*a, *b)))
            .collect();
        join(&pairs)
    }
}

/// Which of [`NAMES`] are one person through `pairs`: each name's first of
/// its kind.
fn join(pairs: &BTreeSet<(usize, usize)>) -> [usize; 6] {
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

impl Run<'_> {
    /// The merges in force where `document` is, by `places`: its own, its
    /// Project's members' and those its Project took, and those its moves
    /// brought.
    fn pairs_at(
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
    fn mark(&mut self, document: usize, slot: usize) -> Result<(), String> {
        let Some((_, view)) = self.show(document) else {
            return Ok(());
        };
        let text = self.text(&view);
        let slots = slots_of(&text)?;
        let (range, held) = slots[slot].clone();
        let Some(name) = name_in(held)? else {
            return Ok(());
        };
        let before = self.at(&view);
        view.update_in(self.cx, |view, window, cx| {
            view.pii.set_reviewing(true);
            view.editor
                .update(cx, |editor, cx| editor.set_selection(range, cx));
            view.add_manual_candidate(Some(NAMES[name].1), window, cx);
        });
        let after = self.at(&view);
        if before != after {
            let written = &mut self.world.documents[document];
            written
                .marked_at
                .entry(before)
                .or_insert(written.marked.clone());
            written.marked.insert(name);
            written.marked_at.insert(after, written.marked.clone());
        }
        Ok(())
    }

    /// Cancel on the mark just made, while its popup offers it.
    fn cancel(&mut self) {
        self.park();
        draw(self.cx);
        if let Some(button) = self.cx.debug_bounds("direct-cancel-addition") {
            self.cx
                .simulate_click(button.center(), gpui::Modifiers::none());
            self.park();
            self.world.reached.cancels += 1;
        }
    }

    /// Undo or Redo once in `document`'s editor.
    fn travel(&mut self, document: usize, undo: bool) {
        let Some((_, view)) = self.show(document) else {
            return;
        };
        // Showing it ended a move that waited, whose reload starts a new
        // history.
        self.follow_history();
        view.update_in(self.cx, |view, window, cx| {
            view.editor.update(cx, |editor, cx| {
                if undo {
                    editor.undo(&mdoc_editor::Undo, window, cx)
                } else {
                    editor.redo(&mdoc_editor::Redo, window, cx)
                }
            })
        });
        let at = self.at(&view);
        let written = &mut self.world.documents[document];
        // A state not seen before: what was marked there is not known.
        written.marked = written.marked_at.get(&at).cloned().unwrap_or_default();
        if let Some(merged) = written.merged_at.get(&at) {
            written.merged = merged.clone();
        }
    }

    /// Each open document's marks follow its editor's history.
    fn follow_history(&mut self) {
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

    /// The names that may not leave with `document`: its own, and those of
    /// its Project's other documents.
    /// The names `document`'s text must restore where it holds an alias of
    /// them: those it knows and never forgot.
    fn resolves(&mut self, document: usize) -> BTreeSet<usize> {
        let mut known = self.known(document);
        known.retain(|name| !self.world.documents[document].forgotten.contains(name));
        known
    }

    fn known(&mut self, document: usize) -> BTreeSet<usize> {
        let summaries = vault(&self.tabs, self.cx).documents();
        let project = |written: &Written| {
            (summaries.iter())
                .find(|summary| summary.id == written.id.as_str())
                .and_then(|summary| summary.project.clone())
        };
        let here = project(&self.world.documents[document]);
        let mut known = BTreeSet::new();
        for (other, written) in self.world.documents.iter().enumerate() {
            if other == document || (here.is_some() && project(written) == here) {
                known.extend(&written.marked);
            }
        }
        known.extend(&self.world.documents[document].found);
        known
    }

    /// An AI's reply to `document` as it reads now, its slots the
    /// document's; `None` while it shows no alias.
    fn reply_to(&mut self, document: usize, view: &Entity<DocumentView>) -> Option<String> {
        let text = self.text(view);
        let slots: Vec<String> = (slots_of(&text).ok()?.into_iter())
            .map(|(_, slot)| slot.to_string())
            .collect();
        if slots.iter().all(|slot| name_in(slot) != Ok(None)) {
            return None;
        }
        let tag = self.world.replies.len();
        let then = self.same_anywhere();
        let names = self.world.documents[document].names.to_vec();
        let place = self.place(document);
        (self.world.replies).push(Pasted {
            names,
            then,
            document,
            place,
            saved_there: false,
            read_elsewhere: false,
        });
        Some(written_with(&format!("Reply {tag}"), &slots))
    }

    fn clipboard(&mut self, text: &str) {
        self.cx
            .write_to_clipboard(gpui::ClipboardItem::new_string(text.into()));
    }

    /// Copy for AI, or the Share tab's "Replace N and copy"; what it copied
    /// is checked.
    fn copy(&mut self, document: usize, replace: bool) -> Result<(), String> {
        let Some((tab, view)) = self.show(document) else {
            return Ok(());
        };
        let step = view.read_with(self.cx, |view, cx| view.copy_step(cx));
        self.clipboard(BEFORE);
        match step {
            Some(step @ Step::ReplaceAndCopy(_)) if replace => {
                self.tabs.update_in(self.cx, |tabs, window, cx| {
                    tabs.run_tab_step(tab, step, window, cx);
                })
            }
            _ => view.update_in(self.cx, |view, window, cx| {
                view.copy_for_ai(&CopyForAi, window, cx)
            }),
        }
        self.settle();
        self.follow_history();
        let copied = (self.cx).update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap());
        if copied == BEFORE {
            self.world.reached.refusals += 1;
            return Ok(());
        }
        self.world.reached.copies += 1;
        let map = RestoreMap::from_names(
            view.read_with(self.cx, |view, _| view.pii.review().names().names()),
        );
        self.check_copy(document, "Copy for AI", &copied, &map)
    }

    /// Nothing that left holds a known name, and its aliases name the
    /// people the document names.
    fn check_copy(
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
        let known = self.resolves(document);
        check_restored(what, copied, &restored, &names, &same, &known)
    }

    /// The reply in `document`'s box, and what it restores to now.
    fn boxed(&mut self, document: usize) -> Option<(String, String)> {
        let view = self.view(document)?;
        let (reply, restored) = view.update(self.cx, |view, _| {
            view.refresh_reply();
            (
                view.reply.text().to_owned(),
                view.reply.restored().text.clone(),
            )
        });
        (!reply.is_empty()).then_some((reply, restored))
    }

    /// A document that moved since the last check brings the merges in
    /// force where it was, unless they came apart where it went; the Project
    /// it left keeps them, a merge being a link in its names (#1527
    /// Decisions 15 and 21).
    fn follow_places(&mut self) {
        let places: HashMap<String, Option<String>> = self.places().into_iter().collect();
        let notice =
            (self.cx).update(|_, cx| self.tabs.read(cx).notices.message().map(str::to_owned));
        if let Some((was, pairs, seen_notice)) = self.world.seen.take() {
            let apart = notice != seen_notice
                && (notice.as_deref()).is_some_and(|n| n.contains("are apart here"));
            for (d, pairs) in pairs.into_iter().enumerate() {
                let id = self.world.documents[d].id.to_string();
                let (before, now) = (was.get(&id), places.get(&id));
                if before == now {
                    continue;
                }
                if let Some(Some(left)) = before {
                    (self.world.kept).extend(pairs.iter().map(|(a, b)| (left.clone(), *a, *b)));
                }
                if !apart {
                    self.world.documents[d].carried.extend(pairs);
                }
            }
        }
        let pairs = (0..self.world.documents.len())
            .map(|d| self.pairs_at(d, &places))
            .collect();
        self.world.seen = Some((places, pairs, notice));
    }

    /// Where `document` is stored: its Project, `None` when Unfiled.
    fn place(&mut self, document: usize) -> Option<String> {
        let id = self.world.documents[document].id.to_string();
        (self.places().into_iter())
            .find(|(of, _)| *of == id)
            .and_then(|(_, project)| project)
    }

    /// A box's reply saved where it was filled is judged as saved; one
    /// whose document moved first was read elsewhere.
    fn follow_boxes(&mut self) {
        for tag in 0..self.world.replies.len() {
            let pasted = self.world.replies[tag].clone();
            if pasted.saved_there || pasted.read_elsewhere {
                continue;
            }
            if self.place(pasted.document) != pasted.place {
                self.world.replies[tag].read_elsewhere = true;
                continue;
            }
            let saved = self.view(pasted.document).is_some_and(|view| {
                view.read_with(self.cx, |view, _| {
                    tag_of(view.reply.text()).is_ok_and(|t| t == tag)
                        && view.reply.unsaved().is_none()
                })
            });
            self.world.replies[tag].saved_there = saved;
        }
    }

    /// What must hold after every step.
    fn check(&mut self) -> Result<(), String> {
        self.follow_places();
        self.follow_boxes();
        // First, so a merge the Project took counts for the names below.
        self.check_merges()?;
        for document in 0..DOCUMENTS.len() {
            let Some(view) = self.view(document) else {
                continue;
            };
            let names = self.world.documents[document].names;
            let (text, identities, ready) = view.read_with(self.cx, |view, cx| {
                (
                    view.editor.read(cx).text().to_owned(),
                    view.pii.review().names().names(),
                    view.lifecycle.ready(),
                )
            });
            // Not loaded yet: it shows nothing.
            if !ready || text.is_empty() {
                continue;
            }
            let map = RestoreMap::from_names(identities);
            let what = format!("document {document}");
            let same = self.same(document);
            let known = self.resolves(document);
            check_restored(
                &what,
                &text,
                &map.restore_in_place(&text).text,
                &names,
                &same,
                &known,
            )?;
            self.world.reached.aliases += usize::from(!map.is_empty());
            if let Some((reply, restored)) = self.boxed(document) {
                // The box restores from its document's table as it is
                // now: moved since it was filled, its aliases may be
                // other names' there (#1527 Decision 57).
                let filled = self.world.replies[tag_of(&reply)?].place.clone();
                if filled == self.place(document) {
                    self.world.reached.boxed += 1;
                    self.check_reply(BOX, &reply, &restored)
                        .map_err(|why| format!("document {document}'s {why}"))?;
                }
            }
        }
        // What the Vault restores waits for the open documents' writes: a
        // reply box, a text or names still to save are written once their
        // pause ends, and the saved replies are judged then.
        let writing = self.writing() || (!self.ended && self.review_unwritten());
        let vault = vault(&self.tabs, self.cx);
        for summary in vault.replies() {
            let reply = vault.reply(&summary.id).expect("the Vault reads");
            self.world.reached.saved += 1;
            if writing {
                continue;
            }
            let stored = vault.restore_reply(&summary.id).expect("the Vault reads");
            self.check_reply("a saved reply", &reply.markdown, &stored.text)?;
            let shown = self.cx.update(|_, cx| {
                let restored = self.tabs.read(cx).restored_reply(&reply);
                restored.map(|(_, restored)| restored.text)
            });
            let shown = shown.expect("the Vault reads");
            self.check_reply("a reply's page", &reply.markdown, &shown)?;
        }
        self.check_ids()?;
        if self.settled {
            self.check_wordings()?;
        }
        Ok(())
    }

    /// Once written, what the shelf and the AI connector read of a document
    /// in no tab.
    fn check_stored(&mut self) -> Result<(), String> {
        let vault = vault(&self.tabs, self.cx);
        for document in 0..DOCUMENTS.len() {
            if self.open(document).is_some() {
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
    fn end(&mut self) -> Result<(), String> {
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
    fn check_projects(&mut self) -> Result<(), String> {
        for document in 0..DOCUMENTS.len() {
            let Some(view) = self.view(document) else {
                continue;
            };
            let (text, names) = view.read_with(self.cx, |view, cx| {
                (
                    view.editor.read(cx).text().to_owned(),
                    (view.project.link().is_some()).then(|| view.door_names()),
                )
            });
            if let Some(names) = names.filter(|_| !text.is_empty()) {
                let what = format!("document {document}'s Project");
                let restored = RestoreMap::from_restorable(names)
                    .restore_in_place(&text)
                    .text;
                let truth = self.world.documents[document].names;
                let same = self.same(document);
                let known = self.resolves(document);
                check_restored(&what, &text, &restored, &truth, &same, &known)?;
            }
        }
        Ok(())
    }

    /// The reply `text`, `restored`, names the people of its slots, each
    /// one merged with them then or now, or no one. Slot by slot: a reply
    /// written during a merge gave the merged names one alias, which names
    /// one of them once the merge is undone (right by then), while a merge
    /// made since moves its other slots (right by now).
    fn check_reply(&mut self, what: &str, text: &str, restored: &str) -> Result<(), String> {
        let Pasted {
            names,
            then,
            read_elsewhere,
            ..
        } = self.world.replies[tag_of(text)?].clone();
        if read_elsewhere && what != BOX {
            return Ok(());
        }
        // A saved reply lives where it was saved, not where its document is
        // now: merges anywhere count.
        let now = self.same_anywhere();
        // A reply's token may name no one: a Forget since, or an alias the
        // review gave up (#1548), leaves it unrecognized, never wrong.
        let none = BTreeSet::new();
        for (at, truth) in names.iter().enumerate() {
            let slot =
                |same: &[usize; 6]| check_slot(what, text, restored, at, *truth, same, &none);
            slot(&now).or_else(|_| slot(&then))?;
        }
        Ok(())
    }
}

/// What [`Run::check_reply`] calls the reply box.
const BOX: &str = "reply box";

/// The tag a reply's text starts with.
fn tag_of(text: &str) -> Result<usize, String> {
    (text.strip_prefix("Reply "))
        .and_then(|rest| rest.split(' ').next()?.parse().ok())
        .ok_or_else(|| format!("a reply lost its tag: {text}"))
}

/// One alias as a review or a mapping gives it.
struct Claim {
    /// The Project, or the Unfiled document, whose aliases it is among.
    scope: String,
    /// The review or mapping that gives it.
    source: String,
    alias: String,
    id: String,
}

/// Which of [`NAMES`] `identity` holds.
fn names_of(identity: &crate::names::Held) -> Vec<usize> {
    (identity.originals.iter())
        .filter_map(|o| NAMES.iter().position(|(name, _)| **name == **o))
        .collect()
}

/// `restored`, made from `text`, names each slot's own person or one merged
/// with them (`same`). A slot left an alias names no one, which passes only
/// for a name not in `resolves`: one the place does not know (forgotten,
/// never marked or found), or any name of a reply.
fn check_restored(
    what: &str,
    text: &str,
    restored: &str,
    names: &[usize],
    same: &[usize; 6],
    resolves: &BTreeSet<usize>,
) -> Result<(), String> {
    for (at, truth) in names.iter().enumerate() {
        check_slot(what, text, restored, at, *truth, same, resolves)?;
    }
    Ok(())
}

/// [`check_restored`] of slot `at` alone, where `truth` stood.
fn check_slot(
    what: &str,
    text: &str,
    restored: &str,
    at: usize,
    truth: usize,
    same: &[usize; 6],
    resolves: &BTreeSet<usize>,
) -> Result<(), String> {
    let Some((_, slot)) = slots_of(restored)?.into_iter().nth(at) else {
        return Ok(());
    };
    let name = name_in(slot)?;
    if name.is_none() && resolves.contains(&truth) {
        return Err(format!(
            "{what} leaves {slot} unrestored where {} stood: {text:?} restored to {restored:?}",
            NAMES[truth].0
        ));
    }
    if name.is_some_and(|name| same[name] != same[truth]) {
        return Err(format!(
            "{what} names {slot} where {} stood: {text:?} restored to {restored:?}",
            NAMES[truth].0
        ));
    }
    Ok(())
}

/// Run `ops` from three documents just opened.
fn run(seed: u64, ops: &[Op]) -> Result<Reached, Failure> {
    /// The finder is the process's: one sequence at a time where tests
    /// share one.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap();
    let before = TEST_SCAN.lock().unwrap().replace(finder(seed));
    let ops = ops.to_vec();
    let result = catch_unwind(AssertUnwindSafe(|| {
        gpui::run_test_once(
            seed,
            Box::new(move |dispatcher: gpui::TestDispatcher| {
                let mut cx = TestAppContext::build(dispatcher.clone(), None);
                let result = run_in(&mut cx, finder(seed), &ops);
                cx.run_until_parked();
                cx.update(|cx| {
                    cx.background_executor().forbid_parking();
                    cx.quit();
                });
                cx.run_until_parked();
                drop(cx);
                dispatcher.drain_tasks();
                result
            }),
        )
    }));
    *TEST_SCAN.lock().unwrap() = before;
    match result {
        Ok(result) => result.map_err(Failure::Rule),
        Err(panic) => {
            let message = (panic.downcast_ref::<String>().cloned())
                .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()));
            Err(Failure::Panic(message.unwrap_or_default()))
        }
    }
}

fn run_in(
    app: &mut TestAppContext,
    finder: fn(&str) -> Vec<Detection>,
    ops: &[Op],
) -> Result<Reached, String> {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let mut world = World {
        finder,
        documents: Vec::new(),
        projects: Vec::new(),
        replies: Vec::new(),
        reached: Reached::default(),
        merges: Vec::new(),
        kept: BTreeSet::new(),
        left_unfiled: BTreeMap::new(),
        seen: None,
    };
    let mut session = Session::default();
    let mut launches = ops.split(|op| op.kind == Restart).peekable();
    while let Some(ops) = launches.next() {
        let (tabs, cx) = boot_on_vault(app, session.clone(), &root);
        cx.simulate_resize(size(px(1400.), px(850.)));
        if world.documents.is_empty() {
            for (at, names) in DOCUMENTS.into_iter().enumerate() {
                let slots: Vec<_> = names.iter().map(|n| NAMES[*n].0.to_string()).collect();
                let path = dir.path().join(format!("letter{at}.md"));
                std::fs::write(&path, written_with(&format!("Letter {at}"), &slots)).unwrap();
                tabs.update_in(cx, |tabs, window, cx| tabs.open_path(path, window, cx));
                cx.run_until_parked();
                let id = cx.update(|_, cx| {
                    let tabs = tabs.read(cx);
                    tabs.tab_document(tabs.tabs.active(), cx).unwrap()
                });
                world.documents.push(Written {
                    id,
                    names,
                    marked: BTreeSet::new(),
                    marked_at: HashMap::new(),
                    found: BTreeSet::new(),
                    merged: BTreeSet::new(),
                    merged_at: HashMap::new(),
                    carried: BTreeSet::new(),
                    forgotten: BTreeSet::new(),
                });
            }
        }
        let mut this = Run {
            tabs: tabs.clone(),
            cx,
            world: &mut world,
            settled: true,
            ended: false,
            undoing: None,
        };
        this.park();
        this.follow_history();
        this.check()?;
        for op in ops {
            let result = this.step(*op);
            result.map_err(|why| format!("after {}: {why}", print(&[*op])))?;
        }
        this.end()?;
        if launches.peek().is_some() {
            session = cx.update(|_, cx| tabs.read(cx).snapshot(cx));
            tabs.update_in(cx, |tabs, window, cx| tabs.quit(window, cx));
            cx.run_until_parked();
        }
    }
    Ok(world.reached)
}

/// `ops` with every step left out that the failure does not need, and the
/// rest made plain where they can be.
fn shrink(seed: u64, ops: Vec<Op>, until: Instant) -> Vec<Op> {
    let fails = |ops: &[Op]| {
        if Instant::now() >= until {
            return false;
        }
        match run(seed, ops) {
            Ok(_) => false,
            Err(Failure::Rule(_)) => true,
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

/// Run `most` sequences from `seed` on, or those that start before `until`;
/// fail on the first that breaks a rule, with its shortest form.
fn search(
    seed: u64,
    most: usize,
    until: Option<Instant>,
    shrinking: Duration,
    report: Option<std::ffi::OsString>,
) -> (usize, Reached) {
    let mut reached = Reached::default();
    let mut ran = 0;
    for seed in seed..seed + most as u64 {
        if until.is_some_and(|until| Instant::now() >= until) {
            break;
        }
        // Its failure is pinned, shrunk, while its issue is open.
        if OPEN.iter().any(|(open, _, _)| *open == seed) {
            continue;
        }
        let ops = sequence(seed);
        match run(seed, &ops) {
            Ok(more) => reached.add(more),
            Err(Failure::Panic(why)) => {
                panic!(
                    "seed {seed} panicked: {why}\n\n({seed}, &[{}])",
                    print(&ops)
                )
            }
            Err(Failure::Rule(_)) => {
                let ops = shrink(seed, ops, Instant::now() + shrinking);
                let why = match run(seed, &ops) {
                    Err(why @ Failure::Rule(_)) => why,
                    other => panic!("seed {seed}, shrunk, ends as {other:?}"),
                };
                let found = format!("seed {seed}: {why}\n\n({seed}, &[{}])\n", print(&ops));
                // The nightly goes on and opens an issue with it; a panic
                // ended the run above.
                match report {
                    Some(file) => {
                        eprintln!("{found}");
                        std::fs::write(file, found).unwrap();
                        return (ran, reached);
                    }
                    None => panic!("{found}"),
                }
            }
        }
        ran += 1;
    }
    (ran, reached)
}

/// On every pull request that touches the app: the same seeds each time.
#[test]
fn no_sequence_leaks_or_swaps_a_name() {
    // A count, not a time: a slow machine must not decide what is tested.
    let (_, reached) = search(1, 20, None, Duration::from_secs(60), None);
    eprintln!("{reached:?}");
    reached.check();
}

/// The nightly's long run (`just wrong-names`).
#[test]
#[ignore = "the long run: just wrong-names"]
fn no_sequence_leaks_or_swaps_a_name_long() {
    let number = |name: &str, or: u64| {
        (std::env::var(name).ok()).map_or(or, |value| value.parse().expect("a number"))
    };
    let seconds = number("MDOC_WRONG_NAMES_SECONDS", 600);
    let seed = number("MDOC_WRONG_NAMES_SEED", 1_000_000);
    let until = Instant::now() + Duration::from_secs(seconds);
    let shrinking = Duration::from_secs(300);
    // The nightly's: a wrong name goes into this file, not into a failure.
    let report = std::env::var_os("MDOC_WRONG_NAMES_FOUND");
    let (ran, reached) = search(seed, usize::MAX >> 32, Some(until), shrinking, report);
    eprintln!("{ran} sequences from seed {seed}: {reached:?}");
    if ran >= 100 {
        reached.check();
    }
}

/// The sequences found to break a rule, fixed since, from the first that
/// failed without its fix.
const FOUND: &[(u64, &[Op])] = &[
    // From OPEN: one alias for two ids (#1532), most by two members'
    // renames; their door gives an alias to one name for good (#1621).
    // #1532.
    (
        24,
        &[
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Scan, 1, 0, true),
            op(CopyOut, 2, 0, true),
            op(Rename, 2, 11, true),
            op(Rename, 0, 2, true),
        ],
    ),
    // #1532.
    (
        1110,
        &[
            op(Mark, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(CopyOut, 0, 0, true),
            op(Rename, 0, 10, true),
            op(Rename, 1, 4, true),
        ],
    ),
    // #1532.
    (
        574,
        &[
            op(MoveNew, 0, 0, true),
            op(Move, 2, 1, true),
            op(Scan, 0, 0, true),
            op(Rename, 0, 0, true),
            op(UndoMove, 2, 0, true),
            op(Rename, 2, 5, true),
            op(Rename, 2, 3, true),
        ],
    ),
    // Class D from the sweep of 1-1620, for #1532.
    // #1532.
    (
        1299,
        &[
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Save, 0, 0, true),
            op(Rename, 2, 11, true),
            op(Rename, 0, 2, true),
        ],
    ),
    // #1532.
    (
        1323,
        &[
            op(Mark, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Save, 0, 0, true),
            op(Rename, 1, 1, true),
            op(Rename, 2, 4, true),
        ],
    ),
    // #1532.
    (
        1365,
        &[
            op(Scan, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 2, 1, true),
            op(Rename, 2, 2, true),
            op(Rename, 0, 8, true),
        ],
    ),
    // Class D after the fold: the Project already gives COUNSEL to another
    // member's name, and a rename in this one still takes it.
    // #1532.
    (
        1348,
        &[
            op(Scan, 1, 0, true),
            op(Apply, 1, 0, true),
            op(Mark, 2, 0, true),
            op(Mark, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Rename, 1, 2, true),
            op(PasteReply, 1, 0, true),
            op(Undo, 0, 0, true),
            op(ReplaceAndCopy, 2, 0, true),
            op(Rename, 2, 2, true),
        ],
    ),
    // Class D from the sweep of 1-2024, for #1532.
    // #1532.
    (
        1932,
        &[
            op(Scan, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Rename, 1, 5, true),
            op(Rename, 2, 2, true),
        ],
    ),
    // #1532.
    (
        1966,
        &[
            op(Mark, 2, 0, true),
            op(Apply, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, false),
            op(Forget, 0, 0, true),
            op(Rename, 0, 1, true),
            op(Rename, 2, 1, true),
        ],
    ),
    // #1532.
    (
        308,
        &[
            op(Mark, 1, 0, true),
            op(Mark, 2, 0, true),
            op(Mark, 2, 2, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Rename, 0, 1, true),
            op(CopyOut, 0, 0, true),
            op(Rename, 0, 0, true),
            op(Rename, 0, 1, true),
        ],
    ),
    // #1532.
    (
        1343,
        &[
            op(Mark, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Mark, 1, 0, true),
            op(Rename, 0, 1, true),
            op(Rename, 1, 4, true),
        ],
    ),
    // #1532.
    (
        657,
        &[
            op(MoveNew, 0, 0, true),
            op(Scan, 0, 0, true),
            op(Rename, 0, 8, true),
            op(UndoMove, 1, 0, true),
            op(Undo, 0, 0, true),
            op(Rename, 0, 2, true),
        ],
    ),
    // Class D from the sweep on the #1556 review's checks (369 is 159's
    // sequence under its own seed).
    // #1532.
    (
        1096,
        &[
            op(Mark, 0, 1, true),
            op(Mark, 0, 3, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Rename, 1, 8, true),
            op(Rename, 2, 2, true),
        ],
    ),
    // #1532.
    (
        369,
        &[
            op(Scan, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Rename, 0, 0, true),
            op(Rename, 1, 6, true),
        ],
    ),
    // Class D from the sweep of 2825-3624 (#1550's lane), for #1532: a
    // rename, a move's Undo and the rename again leave COUNSEL naming two
    // ids. It fails on main too.
    // #1532.
    (
        2872,
        &[
            op(Mark, 2, 1, true),
            op(Mark, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Save, 0, 0, true),
            op(Rename, 2, 5, true),
            op(CopyOut, 1, 0, true),
            op(Rename, 1, 0, true),
            op(UndoMove, 1, 0, true),
            op(Rename, 2, 5, true),
        ],
    ),
    // Class D from the sweep of 2825-3624 (#1550's lane), for #1532.
    // #1532.
    (
        2904,
        &[
            op(Mark, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Save, 0, 0, true),
            op(Rename, 1, 11, true),
            op(Rename, 0, 5, true),
        ],
    ),
    // Class D from the sweep of 2825-3624 (#1550's lane), for #1532.
    // #1532.
    (
        2931,
        &[
            op(Scan, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Rename, 1, 1, true),
            op(Rename, 2, 4, true),
        ],
    ),
    // Class D from the sweep of 2825-3624 (#1550's lane), for #1532.
    // #1532.
    (
        3051,
        &[
            op(Scan, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Rename, 1, 0, true),
            op(Rename, 0, 6, true),
        ],
    ),
    // Class D from the sweep of 2825-3624 (#1550's lane), for #1532. Fails
    // on main too.
    // #1532.
    (
        3168,
        &[
            op(Mark, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 2, 1, true),
            op(Save, 0, 0, true),
            op(Rename, 0, 2, true),
            op(Forget, 2, 0, true),
            op(Undo, 2, 0, true),
            op(Rename, 2, 2, true),
        ],
    ),
    // From the sweep of 2825-3624 (#1550's lane): a Forget while document
    // 2 is closed, as seed 2937; likely #1547, for the hub to confirm.
    // Fails on main too.
    // #1547.
    (
        3485,
        &[
            op(Mark, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 2, 1, true),
            op(Close, 2, 0, true),
            op(Forget, 0, 0, true),
            op(Mark, 0, 0, true),
            op(Undo, 2, 0, true),
            op(Close, 2, 0, true),
            op(Mark, 2, 0, true),
        ],
    ),
    // Class D from the sweep of 2825-3624 (#1550's lane), for #1532.
    // #1532.
    (
        3660,
        &[
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Save, 0, 0, true),
            op(Rename, 1, 11, true),
            op(Rename, 2, 5, true),
        ],
    ),
    // Two members rename two names to one custom alias: their door
    // refuses the second (#1621; rollup #1630, finding 1).
    (
        159,
        &[
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Rename, 1, 4, true),
            op(Rename, 0, 1, true),
        ],
    ),
    // #1453: without #1490, the box's reply followed the old review's ids.
    (
        7,
        &[
            op(Mark, 1, 3, true),
            op(Mark, 1, 4, true),
            op(Mark, 1, 0, true),
            op(Apply, 1, 0, true),
            op(MoveNew, 0, 0, false),
            op(FillBox, 1, 0, true),
            op(Move, 1, 3, true),
        ],
    ),
    // #1513: a move while the proposals wait to be found again, after a Redo,
    // loses them.
    (
        18100590,
        &[
            op(Mark, 1, 0, true),
            op(Apply, 1, 0, true),
            op(Scan, 1, 0, true),
            op(Undo, 1, 0, true),
            op(Redo, 1, 0, false),
            op(MoveNew, 1, 0, true),
            op(ReplaceAndCopy, 1, 0, true),
        ],
    ),
    (
        19000223,
        &[
            op(Mark, 2, 0, true),
            op(Apply, 2, 0, true),
            op(Undo, 2, 0, false),
            op(MoveNew, 2, 0, true),
            op(Scan, 2, 0, true),
            op(ReplaceAndCopy, 2, 0, true),
        ],
    ),
    (
        21300119,
        &[
            op(Mark, 0, 0, true),
            op(Apply, 0, 0, true),
            op(Undo, 0, 0, false),
            op(MoveNew, 0, 0, true),
            op(Mark, 0, 1, true),
            op(ReplaceAndCopy, 0, 0, true),
        ],
    ),
    // #1505 and #1506: another member's name took the alias of an undone one,
    // whose box lost it for a moment. Names found again fold at once (#1513).
    (
        8100340,
        &[
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, false),
            op(Move, 2, 1, true),
            op(Mark, 2, 0, true),
            op(Apply, 2, 0, true),
            op(FillBox, 2, 0, true),
            op(Undo, 2, 0, true),
            op(Mark, 1, 0, true),
        ],
    ),
    // #1505: two members' scans end together: each gave its next person
    // PERSON_2, and the Project made them one. Fixed by matching by id.
    (
        4200108,
        &[
            op(Mark, 0, 2, true),
            op(Apply, 0, 0, true),
            op(Mark, 2, 3, true),
            op(Apply, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 2, 1, true),
            op(Save, 0, 0, true),
            op(Apply, 0, 0, true),
            op(MoveNew, 0, 0, true),
        ],
    ),
    // #1468: Redo of a cancelled mark that was never saved gave its name
    // the alias another member's name took meanwhile. Fixed by matching by id.
    (
        2,
        &[
            op(Mark, 0, 0, true),
            op(Apply, 0, 0, true),
            op(MoveNew, 0, 0, true),
            op(Mark, 1, 1, true),
            op(Apply, 1, 0, true),
            op(Move, 1, 1, true),
            op(Mark, 0, 4, true),
            op(Cancel, 0, 0, true),
            op(Mark, 1, 4, true),
            op(Apply, 1, 0, true),
            op(Save, 0, 0, true),
            op(Redo, 0, 0, true),
            op(Apply, 0, 0, true),
            op(Save, 0, 0, true),
        ],
    ),
    // #1505: a name marked again after its Cancel took back its alias, which
    // another member's name took meanwhile. Fixed by the Project numbering.
    (
        13000199,
        &[
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Mark, 2, 0, true),
            op(Cancel, 2, 0, true),
            op(Mark, 1, 0, true),
            op(Move, 1, 0, true),
            op(Apply, 2, 0, true),
            op(Mark, 2, 0, true),
        ],
    ),
    // #1506: a name's mark is undone and its document moved: the box's reply
    // still said PERSON_1, and the next name marked took it. Fixed by
    // binding the box by id.
    (
        2100221,
        &[
            op(Mark, 2, 0, true),
            op(Apply, 2, 0, true),
            op(FillBox, 2, 0, true),
            op(Undo, 2, 0, true),
            op(Undo, 2, 0, true),
            op(MoveNew, 2, 0, true),
            op(Mark, 2, 3, false),
        ],
    ),
    // A merge in a member that moved, then a move: one review gave ORG_1 to
    // two ids. Fixed by keeping a merge as a link (#1527 Decision 15).
    (
        103,
        &[
            op(Mark, 0, 3, true),
            op(MoveNew, 0, 0, true),
            op(Move, 2, 1, true),
            op(Scan, 0, 0, true),
            op(MoveNew, 0, 0, true),
            op(Merge, 2, 0, true),
            op(Apply, 0, 0, true),
            op(Move, 0, 1, true),
        ],
    ),
    // Three documents moved into one Project, whose links win: a reopened
    // review gave a linked name's occurrence its group's alias as the
    // name's own, so PERSON_1 named two ids. Fixed by reopening that edit
    // as a step on the group, as a merge leaves it (#1589, a1).
    (
        1,
        &[
            op(Mark, 0, 0, true),
            op(Scan, 1, 0, true),
            op(Apply, 1, 0, true),
            op(Scan, 2, 0, true),
            op(Apply, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
        ],
    ),
    (
        139,
        &[
            op(Mark, 0, 3, true),
            op(Apply, 0, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(MoveNew, 1, 0, true),
            op(Rename, 1, 0, true),
            op(Move, 1, 0, true),
            op(UndoMove, 1, 0, true),
            op(Merge, 1, 2, true),
            op(MoveNew, 1, 0, true),
            op(Move, 0, 6, true),
        ],
    ),
    // A Forget in a member, then the Undo of an earlier move: the document
    // went back Unfiled with two names given ORG_1: the open review had
    // dropped the forgotten name's occurrence, so its alias came back
    // naming another. Fixed by keeping a forgotten name's replaced
    // occurrences, as a reopened review does (#1589, a1).
    (
        18,
        &[
            op(Mark, 1, 0, true),
            op(Scan, 2, 0, true),
            op(Apply, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Mark, 2, 0, true),
            op(Forget, 2, 0, true),
            op(UndoMove, 0, 0, true),
        ],
    ),
    (
        33,
        &[
            op(Mark, 0, 3, true),
            op(Mark, 2, 4, true),
            op(Apply, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 2, 1, true),
            op(Forget, 2, 1, true),
            op(UndoMove, 2, 0, true),
        ],
    ),
    (
        309,
        &[
            op(Scan, 1, 0, true),
            op(Scan, 2, 0, true),
            op(Apply, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Forget, 2, 0, true),
            op(UndoMove, 2, 0, true),
        ],
    ),
    (
        91,
        &[
            op(Mark, 1, 0, true),
            op(Scan, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Apply, 2, 0, true),
            op(Forget, 2, 4, true),
            op(UndoMove, 1, 0, true),
        ],
    ),
    // A merge in one member, then another member's move undone: one
    // review gave PERSON_4 to two ids. Fixed by refusing a move's Undo once
    // names changed since (#1527 Decision 20).
    (
        63,
        &[
            op(Mark, 0, 3, true),
            op(Scan, 1, 0, true),
            op(Scan, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Merge, 2, 5, true),
            op(UndoMove, 1, 0, true),
        ],
    ),
    (
        246,
        &[
            op(Scan, 0, 0, true),
            op(Mark, 2, 2, true),
            op(Apply, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Forget, 1, 0, true),
            op(Merge, 0, 11, true),
            op(UndoMove, 0, 0, true),
        ],
    ),
    (
        153,
        &[
            op(Mark, 1, 0, true),
            op(Mark, 2, 0, true),
            op(Apply, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Merge, 2, 2, true),
            op(UndoMove, 2, 0, true),
        ],
    ),
    // #1527 Decision 15: a name renamed to WITNESS was merged into another
    // and the merge undone: its earlier alias named the other in the
    // Project. Fixed by Decision 19: a merge the Project took stays.
    (
        3,
        &[
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Mark, 0, 0, true),
            op(Mark, 0, 1, true),
            op(Apply, 0, 0, true),
            op(Save, 0, 0, true),
            op(Rename, 0, 6, true),
            op(Save, 0, 0, true),
            op(Merge, 0, 1, true),
            op(Save, 0, 0, true),
            op(Undo, 0, 0, true),
            op(Save, 0, 0, true),
        ],
    ),
    // A merge made in the member that joined, and undone there: the first
    // member still gave ORG_1 to the merged name. Fixed by Decision 19.
    (
        177,
        &[
            op(Scan, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Merge, 1, 0, true),
            op(CopyOut, 1, 0, true),
            op(Undo, 1, 0, true),
        ],
    ),
    // A merge after its Project was deleted, then a mark: one review gave
    // PERSON_2 to two ids. Fixed by the review keeping a merged name's
    // earlier aliases taken.
    (
        277,
        &[
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Save, 0, 0, true),
            op(MoveNew, 1, 0, true),
            op(MoveNew, 1, 0, true),
            op(Redo, 1, 0, true),
            op(MoveNew, 1, 0, true),
            op(DeleteProject, 1, 3, true),
            op(DeleteProject, 2, 5, true),
            op(Merge, 2, 5, true),
            op(DeleteProject, 2, 0, true),
            op(Mark, 2, 0, true),
        ],
    ),
    // A Merge after two Forgets, one unsettled, never returned (#1533).
    (
        289,
        &[
            op(Mark, 1, 2, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Save, 0, 0, true),
            op(Close, 0, 0, true),
            op(Forget, 2, 3, false),
            op(Forget, 2, 0, true),
            op(Merge, 0, 1, true),
        ],
    ),
    // From the closing sweep. One Unfiled review renamed three names,
    // merged two, then renamed another to CLIENT: one alias, two ids in the
    // one review. Fixed by refusing a rename onto an alias a merged name
    // holds.
    (
        431,
        &[
            op(Mark, 1, 0, true),
            op(Mark, 1, 3, true),
            op(Mark, 1, 1, true),
            op(Rename, 1, 0, true),
            op(Rename, 1, 4, true),
            op(Merge, 1, 0, true),
            op(Rename, 1, 1, true),
        ],
    ),
    // A merge in a member, then its move to another Project: two members
    // gave PERSON_1 to two ids. Fixed by what the Project holds winning.
    (
        692,
        &[
            op(Mark, 1, 1, true),
            op(Mark, 2, 0, true),
            op(MoveNew, 1, 0, true),
            op(MoveNew, 1, 0, true),
            op(UndoMove, 1, 0, true),
            op(Mark, 2, 3, true),
            op(Merge, 2, 0, true),
            op(Move, 2, 3, true),
        ],
    ),
    // A mark cancelled, the document moved into a Project, then an Undo:
    // its review gave PERSON_1 to two ids. Fixed on #1542's last review.
    (
        819,
        &[
            op(MoveNew, 2, 0, true),
            op(Mark, 2, 2, true),
            op(Mark, 0, 4, true),
            op(Cancel, 0, 0, true),
            op(Move, 0, 1, true),
            op(CopyOut, 0, 0, true),
            op(Undo, 0, 0, true),
        ],
    ),
    // Class F the other way: names apart moved into a Project holding them
    // merged, and one took a new alias beside the group. Fixed likewise.
    (
        453,
        &[
            op(Scan, 0, 0, true),
            op(Mark, 1, 0, true),
            op(Apply, 1, 0, true),
            op(ReplaceAndCopy, 0, 0, true),
            op(Merge, 1, 0, true),
            op(MoveNew, 1, 0, true),
            op(MoveNew, 1, 0, true),
            op(DeleteProject, 0, 0, true),
            op(Move, 0, 3, true),
        ],
    ),
    // The move rule broken: a document carrying a merge moved into a
    // Project, and a name held there took the merged name's wording too.
    // Under the same seed as the class F 672 above (a later generator).
    // Fixed: a merge coming apart takes its own wordings.
    (
        672,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 1, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(MoveNew, 0, 0, false),
            op(Move, 1, 11, true),
            op(Move, 1, 0, true),
            op(Merge, 1, 6, true),
            op(Move, 1, 2, true),
        ],
    ),
    // The same after a Forget. Fixed likewise; a forgotten group holds no
    // name.
    (
        882,
        &[
            op(Mark, 1, 0, true),
            op(Mark, 1, 2, true),
            op(Apply, 1, 0, true),
            op(Mark, 2, 0, true),
            op(Apply, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Merge, 0, 8, true),
            op(Move, 0, 0, true),
            op(Forget, 1, 2, true),
            op(Apply, 1, 0, true),
            op(Save, 1, 0, true),
            op(Move, 0, 3, true),
        ],
    ),
    // Class F again: merges in a member that left its Project, moved back,
    // left a name merged and apart in one Project. Fixed: a nested merge
    // comes apart innermost first.
    (
        684,
        &[
            op(Mark, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 1, 3, true),
            op(MoveNew, 1, 0, true),
            op(Merge, 1, 11, true),
            op(Move, 1, 1, true),
        ],
    ),
    // Seed 684 again, shrunk anew after the innermost-first fix: merges
    // made in a member that left for a new Project, with a Forget between,
    // moved back, left a name merged and apart there. Fixed with #1550 and
    // #1569 (review of #1576, finding 2): a merged group whose root the
    // Project forgot links its names into the id it arrives under, never
    // into the forgotten one. Pinned for #1551 until then.
    (
        684,
        &[
            op(Mark, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 1, 0, true),
            op(MoveNew, 1, 0, false),
            op(Forget, 1, 8, true),
            op(Merge, 1, 5, true),
            op(Move, 1, 1, true),
        ],
    ),
    // #1550: a forgotten name's alias, left in a member's text, stayed
    // reserved only in the Project that forgot it; a move to a new
    // Project carried the text, and another name took the alias there.
    (
        1954,
        &[
            op(Mark, 1, 1, true),
            op(Mark, 1, 0, true),
            op(Apply, 1, 0, true),
            op(MoveNew, 1, 0, true),
            op(Forget, 1, 5, true),
            op(MoveNew, 1, 0, false),
            op(Forget, 1, 0, true),
        ],
    ),
    (
        1752,
        &[
            op(Scan, 1, 0, true),
            op(Apply, 1, 0, true),
            op(Scan, 2, 0, true),
            op(MoveNew, 1, 0, true),
            op(Forget, 1, 0, true),
            op(Forget, 1, 0, true),
            op(MoveNew, 1, 0, true),
            op(Move, 2, 2, true),
        ],
    ),
    // #1569: a name whose id its new Project had forgotten kept that id
    // at the move, so the Project dropped it and could not restore the
    // alias the document showed.
    (
        267,
        &[
            op(Mark, 2, 0, true),
            op(Apply, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(UndoMove, 2, 0, true),
            op(CopyOut, 1, 0, true),
            op(Forget, 1, 0, true),
            op(Move, 2, 1, true),
        ],
    ),
    (
        883,
        &[
            op(Scan, 1, 0, true),
            op(Apply, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 5, true),
            op(MoveNew, 0, 0, true),
            op(Forget, 0, 0, true),
            op(Move, 1, 2, true),
        ],
    ),
    (
        1769,
        &[
            op(Mark, 0, 4, true),
            op(MoveNew, 0, 0, true),
            op(Move, 2, 1, true),
            op(Undo, 2, 0, true),
            op(MoveNew, 2, 0, true),
            op(Mark, 2, 0, true),
            op(MoveNew, 2, 0, true),
            op(Forget, 0, 0, true),
            op(ReplaceAndCopy, 2, 0, true),
            op(Move, 2, 9, true),
        ],
    ),
    (
        1772,
        &[
            op(Mark, 2, 0, true),
            op(Apply, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 2, 1, true),
            op(MoveNew, 0, 0, true),
            op(Forget, 0, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 2, 10, true),
        ],
    ),
    (
        1798,
        &[
            op(Mark, 2, 0, true),
            op(Apply, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(MoveNew, 2, 0, true),
            op(Forget, 1, 0, true),
            op(Move, 2, 4, true),
        ],
    ),
    // #1549, class A, no move: a reply pasted during a merge, the merge
    // undone, another merge made. Its slots were judged against the merges
    // then or now as one; each slot is judged on its own now: the merged
    // alias names one of the two once the merge is undone (right by then),
    // and the later merge moves the other slots (right by now).
    (
        191,
        &[
            op(Mark, 2, 0, true),
            op(Mark, 2, 1, true),
            op(Mark, 2, 5, true),
            op(Mark, 2, 2, true),
            op(Apply, 2, 0, true),
            op(Merge, 2, 5, true),
            op(PasteReply, 2, 0, true),
            op(Undo, 2, 0, true),
            op(Merge, 2, 3, true),
        ],
    ),
    // #1549: the same in the reply box. Fixed likewise.
    (
        1032,
        &[
            op(Scan, 2, 0, true),
            op(Apply, 2, 0, true),
            op(Merge, 2, 0, true),
            op(FillBox, 2, 0, true),
            op(Undo, 2, 0, true),
            op(Merge, 2, 5, true),
        ],
    ),
    // #1549: a merge of names not applied yet, undone after it was
    // written: no text changed, so the step's check read the Vault before
    // the Undo's autosave wrote the split. A review waiting to be written
    // now counts as writing, as unsaved text does.
    (
        1137,
        &[
            op(Scan, 1, 0, true),
            op(Apply, 1, 0, true),
            op(FillBox, 1, 0, true),
            op(Undo, 1, 0, true),
            op(Save, 1, 0, true),
            op(Merge, 1, 0, true),
            op(Save, 0, 0, true),
            op(Undo, 1, 0, true),
        ],
    ),
    // A saved reply named Dmitry where Clara stood after a merge's Undo in
    // an Unfiled document, in some runs only. Moves had given Clara her
    // Project's key and taken it back, so she absorbed her own key: she
    // counted as merged into herself, the merge's link named her or Dmitry
    // by hash order, and its Undo was never split in the document's
    // mapping. Fixed: a name never absorbs its own key. Refs #1549.
    (
        4164,
        &[
            op(Scan, 0, 0, true),
            op(Apply, 0, 0, true),
            op(Mark, 2, 2, true),
            op(Mark, 2, 2, true),
            op(Mark, 2, 1, true),
            op(Mark, 2, 0, true),
            op(Apply, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, false),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Save, 0, 0, true),
            op(UndoMove, 1, 10, false),
            op(FillBox, 1, 9, true),
            op(Apply, 1, 4, true),
            op(Mark, 0, 0, true),
            op(CopyOut, 0, 1, false),
            op(PasteReply, 0, 11, false),
            op(MoveNew, 2, 6, false),
            op(UndoMove, 2, 0, true),
            op(Redo, 2, 10, true),
            op(Rename, 2, 11, true),
            op(Move, 1, 0, true),
            op(Merge, 2, 5, true),
            op(Save, 0, 0, true),
            op(Move, 1, 8, true),
            op(Merge, 2, 1, true),
            op(Undo, 1, 0, true),
            op(Cancel, 2, 4, false),
            op(Undo, 2, 10, true),
            op(Undo, 2, 4, true),
            op(CopyOut, 2, 8, true),
        ],
    ),
    // Found by #1572's sweep, pinned for #1569 there: after a Forget in
    // another member, a document moved in showed ORG_3, which its Project
    // could not restore. Fixed with #1569: a name whose id the Project
    // forgot arrives under a new id.
    (
        2127,
        &[
            op(Scan, 1, 0, true),
            op(Apply, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 0, true),
            op(Forget, 2, 0, true),
            op(Move, 1, 4, true),
        ],
    ),
    // Found by #1572's sweep, unpinned: after a Forget, a move to a new
    // Project and a merge, document 1's Project named Anna Petrova where
    // Boris Ivanov stood: the forgotten alias went to another name. Fixed
    // with #1550.
    (
        2280,
        &[
            op(Scan, 0, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Apply, 1, 0, false),
            op(Forget, 1, 3, true),
            op(MoveNew, 1, 0, true),
            op(Merge, 0, 3, true),
            op(Move, 1, 4, true),
            op(Move, 1, 2, true),
        ],
    ),
    // Found by #1572's sweep, on main as well: two members each mark
    // Northwind, both move into one new Project and save it as two
    // identities; a merge then leaves it merged and apart.
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        2025,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 1, 0, true),
        ],
    ),
    // The same, the merge made in the other member.
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        2085,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 0, 0, true),
        ],
    ),
    // #1568. Seed 672's class F sequence, out of FOUND: Dmitry arrives
    // linked into Anna's group (PERSON_3 into PERSON_1) while the Project
    // holds him apart as PERSON_5, one wording on two records. The wording
    // check now judges a group by its root.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        672,
        &[
            op(Mark, 1, 1, true),
            op(Mark, 2, 2, true),
            op(Apply, 2, 0, true),
            op(Save, 0, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 5, true),
            op(Merge, 2, 2, true),
            op(Move, 2, 5, true),
        ],
    ),
    // From the sweep of 1-2024 on the checks the #1556 review asked for:
    // one wording on two records, then a merge (#1568).
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        667,
        &[
            op(Mark, 0, 3, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Scan, 1, 0, true),
            op(Merge, 1, 5, true),
        ],
    ),
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        924,
        &[
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Scan, 0, 0, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(UndoMove, 0, 0, true),
            op(Merge, 0, 4, true),
        ],
    ),
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        1000,
        &[
            op(Mark, 0, 1, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 0, 1, true),
        ],
    ),
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        1029,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 1, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Merge, 2, 0, true),
        ],
    ),
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        1098,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Merge, 2, 0, true),
        ],
    ),
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        1188,
        &[
            op(Mark, 0, 2, true),
            op(Mark, 1, 3, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 1, 0, true),
        ],
    ),
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        1279,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 2, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 2, 0, true),
        ],
    ),
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        1338,
        &[
            op(Mark, 0, 2, true),
            op(Mark, 1, 2, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Forget, 0, 0, true),
            op(Merge, 2, 9, true),
        ],
    ),
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        1357,
        &[
            op(Mark, 0, 4, true),
            op(Mark, 1, 4, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 0, 1, true),
        ],
    ),
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        1474,
        &[
            op(Mark, 0, 3, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Merge, 2, 0, true),
        ],
    ),
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        1662,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 4, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 1, 0, true),
        ],
    ),
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        1833,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 0, 0, true),
        ],
    ),
    // No merge: two members follow a third into a new Project, and one
    // alias names two ids among them. Seed 672 once more, a third sequence
    // (the two above in FOUND are fixed).
    // #1553.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        672,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 1, true),
            op(Mark, 2, 0, true),
            op(Apply, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 5, true),
            op(Move, 2, 5, true),
        ],
    ),
    // No move after the merge: a Forget in another member right after a
    // merge leaves a name merged and apart in one Project.
    // #1552.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        622,
        &[
            op(Mark, 0, 4, true),
            op(Mark, 1, 0, true),
            op(Mark, 1, 3, true),
            op(Scan, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Merge, 2, 11, true),
            op(Forget, 1, 5, true),
        ],
    ),
    // The same, the Forget in the member that merged.
    // #1552.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        1518,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 2, true),
            op(Mark, 1, 3, true),
            op(Scan, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Merge, 2, 5, true),
            op(Forget, 2, 7, true),
        ],
    ),
    // The same, after the merging member moved back before its merge.
    // #1552.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        726,
        &[
            op(Mark, 0, 2, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(MoveNew, 2, 0, true),
            op(ReplaceAndCopy, 2, 0, true),
            op(Move, 2, 4, true),
            op(Merge, 2, 4, true),
            op(Forget, 1, 9, true),
        ],
    ),
    // Class C, no move: merges in two members, one right after the other,
    // and one alias names two ids among them. Since #1621 the door refuses
    // the second member's stale merge, and what is left is #1568's class.
    // #1553, #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        1581,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 2, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 1, 0, true),
            op(Merge, 0, 0, true),
        ],
    ),
    // From the sweep of 2825-3624 (#1550's lane), for #1568: two members
    // save one wording as two identities, and a merge leaves it merged and
    // apart, as seed 1833. It fails on main too.
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        2875,
        &[
            op(Mark, 0, 1, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 1, 2, true),
        ],
    ),
    // Merged and apart, as seed 1833 from the sweep of 2825-3624 (#1550's lane), for #1568.
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        2928,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 0, 0, true),
        ],
    ),
    // From the sweep of 2825-3624 (#1550's lane): merged names meeting a
    // move, likely #1551, for the hub to confirm. Fails on main too.
    // #1551.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        3087,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 0, true),
            op(Mark, 2, 0, true),
            op(Apply, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 2, 0, true),
            op(Move, 2, 3, true),
        ],
    ),
    // Merged and apart, as seed 1833 from the sweep of 2825-3624 (#1550's lane), for #1568.
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        3147,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 1, 0, true),
        ],
    ),
    // Merged and apart, as seed 1833 from the sweep of 2825-3624 (#1550's lane), for #1568.
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        3204,
        &[
            op(Mark, 0, 1, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 2, 0, true),
        ],
    ),
    // Merged and apart, as seed 1833 from the sweep of 2825-3624 (#1550's lane), for #1568.
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        3291,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 0, 0, true),
        ],
    ),
    // From the sweep of 2825-3624 (#1550's lane): merged names meeting a
    // move, likely #1551, for the hub to confirm. Fails on main too.
    // #1551.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        3379,
        &[
            op(Mark, 0, 4, true),
            op(Mark, 0, 0, true),
            op(Mark, 0, 0, true),
            op(Apply, 0, 0, true),
            op(Mark, 1, 0, true),
            op(Apply, 1, 0, true),
            op(Mark, 2, 5, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Forget, 0, 0, true),
            op(Mark, 0, 0, true),
            op(MoveNew, 0, 0, true),
            op(Rename, 0, 2, true),
            op(DeleteProject, 0, 3, true),
            op(Merge, 0, 2, true),
            op(Move, 0, 5, true),
        ],
    ),
    // Merged and apart, as seed 1833 from the sweep of 2825-3624 (#1550's lane), for #1568.
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        3393,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Merge, 1, 0, true),
        ],
    ),
    // Merged and apart, as seed 1833 from the sweep of 2825-3624 (#1550's lane), for #1568.
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        3397,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Mark, 1, 2, true),
            op(Merge, 1, 0, true),
        ],
    ),
    // Merged and apart, as seed 1833 from the sweep of 2825-3624 (#1550's lane), for #1568.
    // #1568.
    // Fixed with #1633: a scan names its wording through the
    // Project's names, so two members marking one wording name one name.
    (
        3424,
        &[
            op(Mark, 0, 0, true),
            op(Mark, 1, 2, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Merge, 2, 0, true),
        ],
    ),
    // Was open (#1551); passes since the desktop reads the
    // Project's names table (#1589).
    (
        2098,
        &[
            op(Mark, 1, 2, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Save, 0, 0, true),
            op(Move, 2, 1, true),
            op(Mark, 0, 1, true),
            op(MoveNew, 0, 0, true),
            op(Merge, 0, 9, true),
            op(Forget, 2, 5, true),
            op(Move, 1, 2, true),
            op(Move, 1, 1, true),
        ],
    ),
    // Was open (#1551); passes since the desktop reads the
    // Project's names table (#1589).
    (
        1947,
        &[
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Mark, 1, 0, true),
            op(MoveNew, 1, 0, true),
            op(Restart, 2, 0, true),
            op(CopyOut, 0, 0, true),
            op(Merge, 0, 9, true),
            op(Move, 1, 1, true),
            op(UndoMove, 1, 0, true),
        ],
    ),
    // Was open (#1551); passes since the desktop reads the
    // Project's names table (#1589).
    (
        1326,
        &[
            op(Scan, 2, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(MoveNew, 1, 0, true),
            op(Merge, 1, 0, true),
            op(Forget, 1, 0, true),
            op(DeleteProject, 1, 1, true),
            op(Move, 1, 3, true),
            op(UndoMove, 1, 0, true),
            op(Redo, 1, 0, true),
            op(Move, 1, 3, true),
        ],
    ),
    // Was open (#1547); passes since the desktop reads the
    // Project's names table (#1589).
    (
        2937,
        &[
            op(Mark, 0, 0, true),
            op(MoveNew, 1, 0, true),
            op(Close, 0, 0, true),
            op(Move, 0, 1, true),
            op(Forget, 1, 0, true),
            op(Scan, 1, 0, true),
            op(Apply, 0, 0, true),
        ],
    ),
    // Was open (#1568); passes since the desktop reads the
    // Project's names table (#1589).
    (
        3219,
        &[
            op(Scan, 1, 0, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Scan, 2, 0, true),
            op(UndoMove, 2, 0, true),
            op(Move, 2, 1, true),
            op(Merge, 0, 0, true),
        ],
    ),
    // Was open (#1553, Class C); passes since the desktop reads the
    // Project's names table (#1589).
    (
        1940,
        &[
            op(Mark, 1, 0, true),
            op(Mark, 1, 4, true),
            op(MoveNew, 0, 0, true),
            op(Move, 1, 1, true),
            op(Move, 2, 1, true),
            op(Move, 0, 0, true),
            op(Merge, 2, 0, true),
            op(Mark, 2, 0, true),
            op(Mark, 2, 4, true),
            op(Merge, 2, 1, true),
        ],
    ),
];

/// The sequences found that still break a rule, each an open issue, with
/// what its failure says. The search skips their seeds.
const OPEN: &[(u64, &str, &[Op])] = &[];

#[test]
fn every_sequence_found_stays_fixed() {
    for (seed, ops) in FOUND {
        if let Err(why) = run(*seed, ops) {
            panic!("seed {seed}: {why}\n{}", print(ops));
        }
    }
}

/// An open issue's sequence that passes is fixed: move it to [`FOUND`].
#[test]
fn every_open_sequence_still_fails() {
    for (seed, reason, ops) in OPEN {
        match run(*seed, ops) {
            Ok(_) => panic!("seed {seed} passes: {}", print(ops)),
            Err(Failure::Rule(why)) if why.contains(reason) => {}
            Err(why) => panic!("seed {seed} fails for another reason: {why}"),
        }
    }
}

/// The search finds a leak: with Copy for AI's check taken out, it fails.
#[test]
fn a_search_without_the_outbound_check_finds_a_leak() {
    let _out = crate::exits::take_out(crate::exits::Gate::EditorCopyForAi);
    let leaked = (1..60).any(|seed| {
        let ops = sequence(seed);
        match run(seed, &ops) {
            Ok(_) => false,
            Err(Failure::Rule(why)) => why.contains("Copy for AI") && why.contains("leaked"),
            Err(why) => panic!("seed {seed}: {why}\n{}", print(&ops)),
        }
    });
    assert!(leaked);
}

mod held_alias;
mod merges;
mod replies;

mod moves;
