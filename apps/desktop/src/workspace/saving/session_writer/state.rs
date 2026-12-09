//! The session writer's state: one write at a time, the latest snapshot
//! waiting behind it, and none when nothing changed. No GPUI.

use std::path::PathBuf;

/// What the workspace view carries out for a session-writer transition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum SessionEffect<S> {
    /// Save `snapshot` to `path` in the background, then call `saved` or
    /// `failed`.
    Write { path: PathBuf, snapshot: S },
}

pub(in crate::workspace) struct SessionWriter<S> {
    /// Where the session lives; none in tests, which never save.
    path: Option<PathBuf>,
    /// What the last successful write saved.
    persisted: Option<S>,
    writing: bool,
    /// The newest snapshot not yet written.
    pending: Option<S>,
}

impl<S: Clone + PartialEq> SessionWriter<S> {
    pub(in crate::workspace) fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            persisted: None,
            writing: false,
            pending: None,
        }
    }

    pub(in crate::workspace) fn path(&self) -> Option<&PathBuf> {
        self.path.as_ref()
    }

    /// Save to `path` from now on.
    pub(in crate::workspace) fn set_path(&mut self, path: Option<PathBuf>) {
        self.path = path;
    }

    /// Whether checkpoints save at all.
    pub(in crate::workspace) fn enabled(&self) -> bool {
        self.path.is_some()
    }

    /// A write is running.
    pub(in crate::workspace) fn writing(&self) -> bool {
        self.writing
    }

    /// The tab list now looks like `snapshot`. Unchanged since the last
    /// save, with no write running, it is not written again.
    pub(in crate::workspace) fn checkpoint(&mut self, snapshot: S) -> Option<SessionEffect<S>> {
        if self.persisted.as_ref() == Some(&snapshot) && !self.writing {
            return None;
        }
        self.pending = Some(snapshot);
        self.next()
    }

    /// Start writing the waiting snapshot unless a write is running.
    pub(super) fn next(&mut self) -> Option<SessionEffect<S>> {
        if self.writing {
            return None;
        }
        let snapshot = self.pending.take()?;
        let path = self.path.clone()?;
        self.writing = true;
        Some(SessionEffect::Write { path, snapshot })
    }

    /// The write of `snapshot` finished; a newer snapshot that differs from
    /// it is written next.
    pub(in crate::workspace) fn saved(&mut self, snapshot: S) -> Option<SessionEffect<S>> {
        self.writing = false;
        self.persisted = Some(snapshot);
        if self.pending == self.persisted {
            self.pending = None;
        }
        self.next()
    }

    /// The write failed. The waiting snapshot is dropped; the next
    /// checkpoint tries again.
    pub(in crate::workspace) fn failed(&mut self) {
        self.writing = false;
        self.pending = None;
    }
}
