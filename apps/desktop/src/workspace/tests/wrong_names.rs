//! The search for wrong names (#1493, `mdoc_session::search`) on the real
//! tab shell: the driver that plays its steps there, as a user does, and
//! what runs when.
//!
//! - **On a pull request** the same 20 seeds run each time, so the whole file
//!   stays under 30 seconds, and every sequence found before. **The nightly**
//!   runs the ignored test (`just wrong-names`) for
//!   `MDOC_WRONG_NAMES_SECONDS` from `MDOC_WRONG_NAMES_SEED`. It goes on
//!   after a sequence that fails, and opens an issue with each rule broken,
//!   once, under the first sequence that broke it (`MDOC_WRONG_NAMES_FOUND`
//!   names its file).
use super::*;
use crate::review::{CopyForAi, TEST_SCAN, refusal::Step};
use mdoc_pii::{Category, Detection, rules::Number};
use mdoc_session::search::{
    self, Driver, Failure, Launcher, Op, Reached, Searched, finder, print_finds, recorded,
};
use mdoc_store::document_id::VaultId;
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    time::{Duration, Instant},
};

/// The tab shell, launched again and again on one Vault.
struct Shell<'a> {
    app: &'a mut TestAppContext,
    session: Session,
}

impl Launcher for Shell<'_> {
    type Driver<'b>
        = Launched<'b>
    where
        Self: 'b;
    fn launch(&mut self, root: &Path) -> Launched<'_> {
        let (tabs, cx) = boot_on_vault(self.app, self.session.clone(), root);
        cx.simulate_resize(size(px(1400.), px(850.)));
        Launched {
            tabs,
            cx,
            session: &mut self.session,
        }
    }
}

/// A launch's window.
struct Launched<'a> {
    tabs: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    session: &'a mut Session,
}

impl Launched<'_> {
    fn tab(&mut self, document: &VaultId) -> Option<u64> {
        let id = mdoc_store::document_id::DocumentId::Vault(document.clone());
        self.cx
            .update(|_, cx| self.tabs.read(cx).find_document(&id, None, cx))
    }

    fn view_of(&mut self, document: &VaultId) -> Option<Entity<DocumentView>> {
        let tab = self.tab(document)?;
        (self.cx).update(|_, cx| self.tabs.read(cx).tabs.get(tab)?.view().cloned())
    }

    /// The tab that shows `view`.
    fn tab_of(&mut self, view: &Entity<DocumentView>) -> Option<u64> {
        self.cx.update(|_, cx| {
            let tabs = &self.tabs.read(cx).tabs;
            (tabs.iter().find(|tab| tab.view() == Some(view))).map(|tab| tab.id())
        })
    }
}

impl Driver for Launched<'_> {
    type View = Entity<DocumentView>;

    fn vault(&mut self) -> Arc<mdoc_vault::Vault> {
        vault(&self.tabs, self.cx)
    }
    fn park(&mut self) {
        self.cx.run_until_parked();
    }
    fn pass(&mut self, millis: u64) {
        (self.cx.executor()).advance_clock(Duration::from_millis(millis));
    }
    fn question(&mut self) -> bool {
        self.cx.has_pending_prompt()
    }
    fn answer(&mut self, answer: &str) {
        self.cx.simulate_prompt_answer(answer);
    }
    fn clipboard(&mut self) -> String {
        (self.cx).update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap())
    }
    fn set_clipboard(&mut self, text: &str) {
        (self.cx).write_to_clipboard(gpui::ClipboardItem::new_string(text.into()));
    }

    fn open_file(&mut self, path: &Path) -> VaultId {
        let path = path.to_path_buf();
        self.tabs
            .update_in(self.cx, |tabs, window, cx| tabs.open_path(path, window, cx));
        self.cx.run_until_parked();
        self.cx.update(|_, cx| {
            let tabs = self.tabs.read(cx);
            tabs.tab_document(tabs.tabs.active(), cx).unwrap()
        })
    }
    fn show(&mut self, document: &VaultId) -> Option<Entity<DocumentView>> {
        let id = document.clone();
        self.tabs.update_in(self.cx, |tabs, window, cx| {
            tabs.open_vault_document(id, window, cx)
        });
        self.park();
        let tab = self.tab(document)?;
        self.tabs
            .update_in(self.cx, |tabs, window, cx| tabs.activate(tab, window, cx));
        self.park();
        self.view_of(document)
    }
    fn view(&mut self, document: &VaultId) -> Option<Entity<DocumentView>> {
        let view = self.view_of(document)?;
        let ready = view.read_with(self.cx, |view, _| view.lifecycle.ready());
        ready.then_some(view)
    }
    fn close(&mut self, document: &VaultId) {
        if let Some(tab) = self.tab(document) {
            self.tabs
                .update_in(self.cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
        }
    }
    fn quit(&mut self) {
        *self.session = (self.cx).update(|_, cx| self.tabs.read(cx).snapshot(cx));
        self.tabs
            .update_in(self.cx, |tabs, window, cx| tabs.quit(window, cx));
        self.cx.run_until_parked();
    }

    fn text(&mut self, view: &Entity<DocumentView>) -> String {
        (self.cx).update(|_, cx| view.read(cx).editor.read(cx).text().to_owned())
    }
    fn real_text(&mut self, view: &Entity<DocumentView>) -> String {
        view.read_with(self.cx, |view, _| view.pii.open().whole().text)
    }
    fn named_text(&mut self, view: &Entity<DocumentView>) -> String {
        view.read_with(self.cx, |view, _| view.pii.open().real_text())
    }
    fn to_decide(&mut self, view: &Entity<DocumentView>) -> bool {
        view.read_with(self.cx, |view, cx| {
            view.pii.shown().asked() > 0 || view.copy_step(cx).is_some()
        })
    }
    fn refusal(&mut self, view: &Entity<DocumentView>) -> Option<String> {
        view.read_with(self.cx, |view, _| {
            view.copy_refusal.as_ref().map(|refusal| refusal.reason())
        })
    }
    fn reply_page(&mut self) -> Option<(String, String, String)> {
        let (id, shown) = self.cx.update(|_, cx| {
            let page = self.tabs.read(cx).reply_page.as_ref()?;
            Some((page.id().to_owned(), page.restored().text.clone()))
        })?;
        let reply = self.vault().reply(&id).ok()?;
        Some((id, reply.markdown, shown))
    }

    fn mark(
        &mut self,
        view: &Entity<DocumentView>,
        range: std::ops::Range<usize>,
        category: Category,
    ) {
        view.update_in(self.cx, |view, window, cx| {
            view.pii.set_reviewing(true);
            view.editor
                .update(cx, |editor, cx| editor.set_selection(range, cx));
            view.add_manual_candidate(Some(category), window, cx);
        });
    }
    fn cancel_offered(&mut self) -> bool {
        draw(self.cx);
        self.cx.debug_bounds("direct-cancel-addition").is_some()
    }
    fn cancel(&mut self) {
        let button = self.cx.debug_bounds("direct-cancel-addition").unwrap();
        self.cx
            .simulate_click(button.center(), gpui::Modifiers::none());
    }
    fn travel(&mut self, view: &Entity<DocumentView>, undo: bool) {
        view.update_in(self.cx, |view, window, cx| {
            view.editor.update(cx, |editor, cx| {
                if undo {
                    editor.undo(&mdoc_editor::Undo, window, cx)
                } else {
                    editor.redo(&mdoc_editor::Redo, window, cx)
                }
            })
        });
    }
    fn can_scan(&mut self, view: &Entity<DocumentView>) -> bool {
        view.read_with(self.cx, |view, _| {
            view.can_copy_markdown() && !view.pii.scanning()
        })
    }
    fn scan(&mut self, view: &Entity<DocumentView>, found: Vec<Detection>) {
        view.update(self.cx, |view, cx| view.scan_finding(found, cx));
    }
    fn replace_all(&mut self, view: &Entity<DocumentView>) {
        view.update_in(self.cx, |view, window, cx| {
            view.apply_all_pii(&PiiApplyAll, window, cx)
        });
    }
    fn merge(&mut self, view: &Entity<DocumentView>, from: &str, into: &str) -> bool {
        view.update(self.cx, |view, cx| view.merge_shown(from, into, cx))
    }
    fn rename(&mut self, view: &Entity<DocumentView>, alias: &str, to: &str) -> bool {
        view.update(self.cx, |view, cx| view.rename_shown(alias, to, cx))
    }
    fn forget(&mut self, project: &str, number: Number) -> bool {
        self.tabs.update(self.cx, |tabs, cx| {
            let names = tabs.project_names(project);
            let Some(asked) = (names.as_ref()).and_then(|names| Some(names.row(number)?.listed()))
            else {
                return false;
            };
            tabs.forget_project_name(project, number, &asked, cx)
                .is_ok()
        })
    }
    fn paste_reply(&mut self, view: &Entity<DocumentView>) {
        view.update_in(self.cx, |view, window, cx| {
            view.paste_ai_response(&PasteAiResponse, window, cx)
        });
    }
    fn copy_replaces_first(&mut self, view: &Entity<DocumentView>) -> bool {
        let step = view.read_with(self.cx, |view, cx| view.copy_step(cx));
        matches!(step, Some(Step::ReplaceAndCopy(_)))
    }
    fn replace_and_copy(&mut self, view: &Entity<DocumentView>) {
        let step = view.read_with(self.cx, |view, cx| view.copy_step(cx));
        if let (Some(tab), Some(step)) = (self.tab_of(view), step) {
            self.tabs.update_in(self.cx, |tabs, window, cx| {
                tabs.run_tab_step(tab, step, window, cx);
            });
        }
    }
    fn copy_for_ai(&mut self, view: &Entity<DocumentView>) {
        view.update_in(self.cx, |view, window, cx| {
            view.copy_for_ai(&CopyForAi, window, cx)
        });
    }
    fn copy_text(&mut self, view: &Entity<DocumentView>) {
        view.update_in(self.cx, |view, window, cx| {
            view.copy_markdown(&crate::document::CopyMarkdown, window, cx)
        });
    }
    fn replace_clipboard(&mut self, view: &Entity<DocumentView>) {
        view.update_in(self.cx, |view, window, cx| {
            view.pseudonymize_clipboard(&crate::workspace::PseudonymizeClipboard, window, cx)
        });
    }

    fn move_document(&mut self, document: &VaultId, to: Option<String>) {
        let id = document.clone();
        self.tabs.update_in(self.cx, |tabs, window, cx| {
            tabs.move_document(id, to, window, cx)
        });
    }
    fn move_to_new_project(&mut self, document: &VaultId) {
        let id = document.clone();
        self.tabs.update_in(self.cx, |tabs, window, cx| {
            tabs.move_document_to_new_project(id, window, cx)
        });
    }
    fn undo_move_offered(&mut self) -> bool {
        (self.cx).update(|_, cx| !self.tabs.read(cx).toasts.texts().is_empty())
    }
    fn undo_move(&mut self) {
        self.tabs
            .update_in(self.cx, |tabs, window, cx| tabs.undo_move(window, cx));
    }
    fn delete_project(&mut self, project: &str) -> bool {
        let project = project.to_string();
        self.tabs.update_in(self.cx, |tabs, window, cx| {
            let empty = tabs.project_members(&project).is_empty();
            tabs.delete_project(project, window, cx);
            empty
        })
    }
}

/// Run `ops` from three documents just opened.
fn run(seed: u64, ops: &[Op]) -> Result<Reached, Failure> {
    // The search answers questions in English.
    assert!(crate::i18n::Language::active() == Default::default());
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
                let folder = tempfile::tempdir().unwrap();
                let mut shell = Shell {
                    app: &mut cx,
                    session: Session::default(),
                };
                let result = search::run_in(&mut shell, folder.path(), finder(seed), &ops);
                cx.run_until_parked();
                cx.update(|cx| {
                    cx.background_executor().forbid_parking();
                    cx.quit();
                });
                cx.run_until_parked();
                // Frees the launches' windows and Vaults; the `App::quit`
                // above does nothing on the test platform.
                cx.quit();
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

/// On every pull request that touches the app: the same seeds each time.
#[test]
fn no_sequence_leaks_or_swaps_a_name() {
    // A count, not a time: a slow machine must not decide what is tested.
    let Searched { reached, .. } = search::search(&run, 1, 20, None, Duration::from_secs(60), None);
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
    let started = Instant::now();
    let until = started + Duration::from_secs(seconds);
    let shrinking = Duration::from_secs(300);
    // The nightly's: a wrong name goes into this file, not into a failure,
    // and the search goes on.
    let report = std::env::var_os("MDOC_WRONG_NAMES_FOUND");
    let report = report.as_deref().map(Path::new);
    let Searched {
        ran,
        reached,
        finds,
    } = search::search(&run, seed, usize::MAX >> 32, Some(until), shrinking, report);
    eprintln!(
        "{ran} sequences from seed {seed} in {} s: {} found, in {} of them\n{reached:?}",
        started.elapsed().as_secs(),
        finds.len(),
        finds.iter().map(|find| 1 + find.more.len()).sum::<usize>(),
    );
    // A find ends its sequence early, and one in every sequence leaves
    // nothing reached: the finds are the night's news then, not this.
    if ran >= 100 && finds.is_empty() {
        reached.check();
    }
}

/// The sequences found, in parts that run side by side: one test over all
/// of them passes nextest's two minutes on a hosted Windows runner.
mod every_sequence_found_stays_fixed {
    const PARTS: usize = 4;

    #[test]
    fn part_1() {
        part(0);
    }

    #[test]
    fn part_2() {
        part(1);
    }

    #[test]
    fn part_3() {
        part(2);
    }

    #[test]
    fn part_4() {
        part(3);
    }

    fn part(part: usize) {
        let recorded = super::recorded();
        let fixed: Vec<_> = (recorded.iter().filter(|r| r.open.is_none()))
            .skip(part)
            .step_by(PARTS)
            .collect();
        let failed: Vec<String> = (fixed.iter())
            .filter_map(|r| {
                let why = super::run(r.seed, &r.ops).err()?;
                Some(format!("{}: {why}", r.file))
            })
            .collect();
        assert!(
            failed.is_empty(),
            "{} of {} fail:\n{}",
            failed.len(),
            fixed.len(),
            failed.join("\n")
        );
    }
}

/// An open issue's sequence that passes is fixed: take its `open` away.
#[test]
fn every_open_sequence_still_fails() {
    for r in recorded() {
        let Some(reason) = r.open else {
            continue;
        };
        match run(r.seed, &r.ops) {
            Ok(_) => panic!("{} passes", r.file),
            Err(Failure::Rule(why)) if why.contains(&reason) => {}
            Err(why) => panic!("{} fails for another reason: {why}", r.file),
        }
    }
}

/// The search finds a leak and goes on: with the Vault's check taken out,
/// every seed still runs, and the leak is reported once, under the first seed,
/// with the later ones counted.
#[test]
fn a_search_without_the_outbound_check_reports_a_leak_and_goes_on() {
    let _out = mdoc_vault::test_support::NoCheck::new();
    let dir = tempfile::tempdir().unwrap();
    let report = dir.path().join("found.txt");
    // No time to shrink: the sequences stay as drawn.
    let searched = search::search(&run, 7, 12, None, Duration::ZERO, Some(&report));
    assert_eq!(searched.ran, 12);
    let mut finds = searched.finds.iter();
    let leak = finds.find(|find| find.why.contains("Copy for AI leaked"));
    let leak = leak.expect("a leak");
    assert!(!leak.more.is_empty(), "one seed alone leaked");
    let found = std::fs::read_to_string(&report).unwrap();
    assert_eq!(found, print_finds(&searched.finds));
    assert!(found.contains(&format!("({}, &[op(", leak.seed)), "{found}");
}
