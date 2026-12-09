//! The system's file and folder pickers. GPUI draws no window for them,
//! so `Window::has_active_prompt` can't see one: each counts here,
//! app-wide, from the moment it is asked for until its answer comes back,
//! it is cancelled, or the task waiting for it is dropped. While one is up,
//! nothing opens by itself under it (`Workspace::modal_up`).

use gpui::{App, Global, PathPromptOptions};
use std::{
    cell::Cell,
    future::Future,
    path::{Path, PathBuf},
    rc::Rc,
};

#[derive(Default)]
struct Counts {
    /// Pickers up now.
    up: Cell<usize>,
    /// Pickers that have ended since launch.
    ended: Cell<u64>,
}

#[derive(Clone, Default)]
struct Pending(Rc<Counts>);

impl Global for Pending {}

/// One picker up: it stops counting when dropped, however its answer ends.
struct Up(Rc<Counts>);

impl Up {
    fn raise(cx: &mut App) -> Self {
        let counts = cx.default_global::<Pending>().0.clone();
        counts.up.set(counts.up.get() + 1);
        Self(counts)
    }
}

impl Drop for Up {
    fn drop(&mut self) {
        self.0.up.set(self.0.up.get().saturating_sub(1));
        self.0.ended.set(self.0.ended.get() + 1);
    }
}

/// A system picker is up.
pub(crate) fn up(cx: &App) -> bool {
    cx.try_global::<Pending>()
        .is_some_and(|pending| pending.0.up.get() > 0)
}

/// How many pickers have ended: one that ended between two looks was up
/// for part of that time.
pub(crate) fn ended(cx: &App) -> u64 {
    cx.try_global::<Pending>()
        .map_or(0, |pending| pending.0.ended.get())
}

/// `answer`, counted as one picker up until it resolves or is dropped. A
/// picker gone without an answer reads as cancelled.
async fn counted<T, E>(
    up: Up,
    answer: impl Future<Output = Result<gpui::Result<Option<T>>, E>>,
) -> gpui::Result<Option<T>> {
    let answer = answer.await;
    drop(up);
    answer.unwrap_or(Ok(None))
}

/// `App::prompt_for_paths`, counted: the paths chosen, `None` if cancelled.
pub(crate) fn paths(
    cx: &mut App,
    options: PathPromptOptions,
) -> impl Future<Output = gpui::Result<Option<Vec<PathBuf>>>> + use<> {
    let up = Up::raise(cx);
    counted(up, cx.prompt_for_paths(options))
}

/// `App::prompt_for_new_path`, counted: the path chosen, `None` if
/// cancelled.
pub(crate) fn new_path(
    cx: &mut App,
    directory: &Path,
    suggested_name: Option<&str>,
) -> impl Future<Output = gpui::Result<Option<PathBuf>>> + use<> {
    let up = Up::raise(cx);
    counted(up, cx.prompt_for_new_path(directory, suggested_name))
}
