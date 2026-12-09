//! The window's writes into the Vault, one job at a time: every save, move,
//! delete, export, import and reply, and the quit last. At most one job per
//! target waits, so a later request of a target replaces the one waiting.
//! Generic over the job, so the queue rules run without a window or a
//! Vault; the workspace view runs each job when it reaches the head,
//! reading what it writes then, and reports when it ends.
use mdoc_store::document_id::DocumentId;
use std::collections::VecDeque;

/// What a write saves into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Target {
    /// The document tab `u64` is becoming: created by its first write.
    Tab(u64),
    Document(DocumentId),
    /// One change of a Project (`String`): each is its own.
    Project(String, u64),
    /// A move, a delete, an export, an import, a reply's save or delete:
    /// each is its own.
    Op(u64),
    /// The AI reply in tab `u64`'s reply box: only its latest text waits.
    Reply(u64),
    /// A Vault document's private notes: only their latest text waits.
    Notes(mdoc_store::document_id::VaultId),
    /// The user-wide lists: only their latest change waits.
    UserLists,
    /// The quit: the last job.
    Quit,
}

pub(in crate::workspace) struct DocumentWriter<W> {
    writing: Option<Target>,
    /// At most one write per target, in the order they first queued.
    pending: VecDeque<(Target, W)>,
    /// Moves, deletes and Project changes in the writer's queue are
    /// numbered.
    pub(in crate::workspace) next_op: u64,
    /// The running job started reloads and ends once they have (ADR 0130).
    pub(in crate::workspace) reloads_hold_writer: bool,
}

impl<W> Default for DocumentWriter<W> {
    fn default() -> Self {
        Self {
            writing: None,
            pending: VecDeque::new(),
            next_op: 0,
            reloads_hold_writer: false,
        }
    }
}

impl<W> DocumentWriter<W> {
    /// Save `write` into `target`, replacing a write of it still waiting.
    /// A waiting quit stays the last job: what is queued while it waits
    /// goes before it. Returns the write to start now when none runs.
    pub(in crate::workspace) fn queue(&mut self, target: Target, write: W) -> Option<(Target, W)> {
        match self
            .pending
            .iter_mut()
            .find(|(queued, _)| *queued == target)
        {
            Some(waiting) => waiting.1 = write,
            None => match self.pending.iter().position(|(t, _)| *t == Target::Quit) {
                Some(quit) => self.pending.insert(quit, (target, write)),
                None => self.pending.push_back((target, write)),
            },
        }
        self.next()
    }

    fn next(&mut self) -> Option<(Target, W)> {
        if self.writing.is_some() {
            return None;
        }
        let (target, write) = self.pending.pop_front()?;
        self.writing = Some(target.clone());
        Some((target, write))
    }

    /// The running write ended, however it went; returns the next one.
    pub(in crate::workspace) fn finished(&mut self) -> Option<(Target, W)> {
        self.writing = None;
        self.next()
    }

    /// A write runs or waits.
    pub(in crate::workspace) fn busy(&self) -> bool {
        self.writing.is_some() || !self.pending.is_empty()
    }

    /// A write into `target` runs or waits.
    pub(in crate::workspace) fn has(&self, target: &Target) -> bool {
        self.writing.as_ref() == Some(target) || self.pending.iter().any(|(t, _)| t == target)
    }

    /// The writes still waiting, in the order they run.
    pub(in crate::workspace) fn waiting(&self) -> impl Iterator<Item = &(Target, W)> {
        self.pending.iter()
    }

    /// A change of Project `id` runs or waits.
    pub(in crate::workspace) fn has_project(&self, id: &str) -> bool {
        let of = |target: &Target| matches!(target, Target::Project(project, _) if project == id);
        self.writing.as_ref().is_some_and(of) || self.pending.iter().any(|(t, _)| of(t))
    }
}
