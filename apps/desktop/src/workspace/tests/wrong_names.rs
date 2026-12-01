//! A property test for wrong names (#1493): random sequences of mark,
//! cancel, undo, redo, scan, apply, save, move, undo of a move, delete of a
//! Project, paste of a reply, reopen, restart and Copy for AI on the real
//! tab shell. After every step, no alias may restore to another person (in
//! a document, in the reply box, in a saved reply), and no copy may hold a
//! name the document or its Project knows.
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
//! - **A rule an open issue breaks** has its sequence in [`OPEN`], and the
//!   search looks past that kind ([`Gaps`]) to find the next.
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
    collections::{BTreeSet, HashMap},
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

/// Which of [`NAMES`] `slot` is, or `None` for an alias.
fn name_in(slot: &str) -> Result<Option<usize>, String> {
    if let Some(name) = NAMES.iter().position(|(name, _)| *name == slot) {
        return Ok(Some(name));
    }
    let alias = slot.split_once('_').is_some_and(|(token, number)| {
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
}
use Kind::{
    Apply, Cancel, Close, CopyOut, DeleteProject, FillBox, Mark, Move, MoveNew, PasteReply, Redo,
    Reopen, ReplaceAndCopy, Restart, Save, Scan, Undo, UndoMove,
};

/// How often each step comes.
const WEIGHTS: [(Kind, u64); 18] = [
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
/// document for a while, starts most documents with aliases, and follows a
/// mark with its Cancel and a move with its Undo.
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
        ops.push(op(kind, document, rng.below(12) as u8, rng.below(4) > 0));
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

/// What one sequence knows from outside the app.
struct World {
    finder: fn(&str) -> Vec<Detection>,
    gaps: Gaps,
    documents: Vec<Written>,
    projects: Vec<String>,
    /// Each pasted reply's slots, by the tag its text starts with.
    replies: Vec<Vec<usize>>,
    /// How much the sequence reached, for [`Reached`].
    reached: Reached,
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
}

/// What the search looks past while its issue is open, so that it goes on
/// to what is not known yet: a collision ends the sequence, and an orphaned
/// alias empties its box.
struct Gaps {
    /// Look past them: the search, but not [`OPEN`].
    skip: bool,
    /// Two open members of a Project gave two people one alias: names one
    /// found before the other's were folded into the Project (#1505), or a
    /// Redo of a cancelled mark (#1468). The fold then makes them one
    /// identity, so the sequence ends here.
    collided: bool,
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
    collided: usize,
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
            collided: _,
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
        self.collided += other.collided;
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

/// A sequence's window, until its next restart.
struct Run<'a> {
    tabs: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    world: &'a mut World,
}

impl Run<'_> {
    fn park(&mut self) {
        self.cx.run_until_parked();
        self.note_collision();
    }

    /// Whether two open members of one Project give two people one alias.
    fn note_collision(&mut self) {
        let mut holders: HashMap<(String, String), (usize, String)> = HashMap::new();
        for document in 0..self.world.documents.len() {
            let Some(view) = self.view(document) else {
                continue;
            };
            let (project, identities) = view.read_with(self.cx, |view, _| {
                let project = view.project.link().map(|link| link.id.clone());
                (project, view.pii.review().export_identities())
            });
            let Some(project) = project else {
                continue;
            };
            for identity in identities {
                // Two people in one identity is a merge, not this gap.
                let [original] = &identity.originals[..] else {
                    continue;
                };
                let key = (project.clone(), identity.alias.clone());
                let (other, name) =
                    (holders.entry(key)).or_insert((document, original.to_string()));
                self.world.gaps.collided |= *other != document && **name != **original;
            }
        }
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
        // A box in a state no rule allows fails the check after this step.
        let _ = self.empty_orphaned_boxes();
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
        }
        self.projects();
        if op.park || self.cx.has_pending_prompt() {
            self.park();
            // A delete asking again, a move's question: not here.
            while self.cx.has_pending_prompt() {
                self.cx.simulate_prompt_answer("Cancel");
                self.park();
            }
            self.follow_history();
            self.check()?;
        } else {
            self.follow_history();
        }
        Ok(())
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
            }
        }
    }

    /// The names that may not leave with `document`: its own, and those of
    /// its Project's other documents.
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
        self.world
            .replies
            .push(self.world.documents[document].names.to_vec());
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
        let map = RestoreMap::new(
            view.read_with(self.cx, |view, _| view.pii.review().export_identities()),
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
        let mut aliases: HashMap<&str, usize> = HashMap::new();
        for ((_, slot), truth) in slots_of(copied)?.into_iter().zip(names) {
            if name_in(slot)?.is_none() && *aliases.entry(slot).or_insert(truth) != truth {
                return Err(format!(
                    "{what} of document {document} calls two people {slot}: {copied}"
                ));
            }
        }
        check_restored(what, copied, &map.restore_in_place(copied).text, &names)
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

    /// What must hold after every step.
    fn check(&mut self) -> Result<(), String> {
        for document in 0..DOCUMENTS.len() {
            let Some(view) = self.view(document) else {
                continue;
            };
            let names = self.world.documents[document].names;
            let (text, identities, ready) = view.read_with(self.cx, |view, cx| {
                (
                    view.editor.read(cx).text().to_owned(),
                    view.pii.review().export_identities(),
                    view.lifecycle.ready(),
                )
            });
            // Not loaded yet: it shows nothing.
            if !ready || text.is_empty() {
                continue;
            }
            let map = RestoreMap::new(identities);
            let what = format!("document {document}");
            check_restored(&what, &text, &map.restore_in_place(&text).text, &names)?;
            self.world.reached.aliases += usize::from(!map.is_empty());
            if let Some((reply, restored)) = self.boxed(document) {
                self.world.reached.boxed += 1;
                let what = format!("document {document}'s reply box");
                self.check_reply(&what, &reply, &restored)?;
            }
        }
        self.empty_orphaned_boxes()?;
        let vault = vault(&self.tabs, self.cx);
        for summary in vault.replies() {
            let reply = vault.reply(&summary.id).expect("the Vault reads");
            self.world.reached.saved += 1;
            let stored = vault.restore_reply(&summary.id).expect("the Vault reads");
            self.check_reply("a saved reply", &reply.markdown, &stored.text)?;
            let shown = self.cx.update(|_, cx| {
                let map = self.tabs.read(cx).reply_restore_map(&reply);
                map.map(|map| map.restore_in_place(&reply.markdown).text)
            });
            let shown = shown.expect("the Vault reads");
            self.check_reply("a reply's page", &reply.markdown, &shown)?;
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
                self.check_copy(document, "the Vault's text", &text, &RestoreMap::new(names))?;
            }
        }
        Ok(())
    }

    /// A collision ends the sequence ([`Gaps::collided`]), but never hides a
    /// leak.
    fn ended(&mut self, result: &Result<(), String>) -> bool {
        let leaked = (result.as_ref()).is_err_and(|why| why.contains("leaked"));
        let ended = self.world.gaps.skip && self.world.gaps.collided && !leaked;
        self.world.reached.collided += usize::from(ended);
        ended
    }

    /// Everything is written, and holds.
    fn end(&mut self) -> Result<(), String> {
        self.settle();
        self.follow_history();
        self.check()?;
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
                    (view.project.link().is_some()).then(|| view.project.names().to_vec()),
                )
            });
            if let Some(names) = names.filter(|_| !text.is_empty()) {
                let what = format!("document {document}'s Project");
                let restored = RestoreMap::new(names).restore_in_place(&text).text;
                let truth = self.world.documents[document].names;
                check_restored(&what, &text, &restored, &truth)?;
            }
        }
        Ok(())
    }

    /// The reply `text`, `restored`, names the people of its slots, or no
    /// one.
    fn check_reply(&mut self, what: &str, text: &str, restored: &str) -> Result<(), String> {
        check_restored(what, text, restored, &self.world.replies[tag_of(text)?])
    }

    /// A box whose alias names no one at rest is emptied: a name marked
    /// later can take that alias (#1506).
    fn empty_orphaned_boxes(&mut self) -> Result<(), String> {
        for document in 0..DOCUMENTS.len() {
            let Some((_, restored)) = self.boxed(document).filter(|_| self.world.gaps.skip) else {
                continue;
            };
            let mut orphaned = false;
            for (_, slot) in slots_of(&restored)? {
                orphaned |= name_in(slot)?.is_none();
            }
            if let Some(view) = self.view(document).filter(|_| orphaned) {
                view.update_in(self.cx, |view, window, cx| view.fill_reply("", window, cx));
                self.cx.run_until_parked();
            }
        }
        Ok(())
    }
}

/// The tag a reply's text starts with.
fn tag_of(text: &str) -> Result<usize, String> {
    (text.strip_prefix("Reply "))
        .and_then(|rest| rest.split(' ').next()?.parse().ok())
        .ok_or_else(|| format!("a reply lost its tag: {text}"))
}

/// `restored`, made from `text`, names each slot's own person or no one.
fn check_restored(what: &str, text: &str, restored: &str, names: &[usize]) -> Result<(), String> {
    for ((_, slot), truth) in slots_of(restored)?.into_iter().zip(names) {
        if name_in(slot)?.is_some_and(|name| name != *truth) {
            return Err(format!(
                "{what} names {slot} where {} stood: {text:?} restored to {restored:?}",
                NAMES[*truth].0
            ));
        }
    }
    Ok(())
}

/// Run `ops` from three documents just opened, past the known gaps.
fn run(seed: u64, ops: &[Op]) -> Result<Reached, Failure> {
    run_past(seed, ops, true)
}

fn run_past(seed: u64, ops: &[Op], skip: bool) -> Result<Reached, Failure> {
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
                let result = run_in(&mut cx, finder(seed), skip, &ops);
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
    skip: bool,
    ops: &[Op],
) -> Result<Reached, String> {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let mut world = World {
        finder,
        gaps: Gaps {
            skip,
            collided: false,
        },
        documents: Vec::new(),
        projects: Vec::new(),
        replies: Vec::new(),
        reached: Reached::default(),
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
                });
            }
        }
        let mut this = Run {
            tabs: tabs.clone(),
            cx,
            world: &mut world,
        };
        this.park();
        this.follow_history();
        this.check()?;
        for op in ops {
            let result = this.step(*op);
            let result = result.map_err(|why| format!("after {}: {why}", print(&[*op])));
            if this.ended(&result) {
                return Ok(world.reached);
            }
            result?;
        }
        let result = this.end();
        if this.ended(&result) {
            return Ok(world.reached);
        }
        result?;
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
];

/// The sequences found that still break a rule, each an open issue, with
/// what its failure says. The
/// search looks past their kind ([`Gaps`]).
const OPEN: &[(u64, &str, &[Op])] = &[
    // #1505: two members' scans end together: each gives its next person PERSON_2,
    // and the Project makes them one.
    (
        4200108,
        "document 0 names Anna Petrova where Clara Moss stood",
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
    // #1506: a name's mark is undone and its document moved: the box's reply still
    // says PERSON_1, and the next name marked takes it.
    (
        2100221,
        "document 2's reply box names Boris Ivanov where Clara Moss stood",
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
    // #1468: Redo of a cancelled mark that was never saved gives its name
    // the alias another member's name took meanwhile.
    (
        2,
        "document 1's Project names Clara Moss where Dmitry Orlov stood",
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
    // #1505 and #1506: the box loses the undone name for a moment, and another
    // member's name takes PERSON_1.
    (
        8100340,
        "a saved reply names Boris Ivanov where Clara Moss stood",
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
    // #1505: a name marked again after its Cancel takes back its alias, which
    // another member's name took meanwhile.
    (
        13000199,
        "document 2 names Clara Moss where Boris Ivanov stood",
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
];

#[test]
fn every_sequence_found_stays_fixed() {
    for (seed, ops) in FOUND {
        if let Err(why) = run_past(*seed, ops, false) {
            panic!("seed {seed}: {why}\n{}", print(ops));
        }
    }
}

/// An open issue's sequence that passes is fixed: move it to [`FOUND`] and
/// drop its gap.
#[test]
fn every_open_sequence_still_fails() {
    for (seed, reason, ops) in OPEN {
        match run_past(*seed, ops, false) {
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
