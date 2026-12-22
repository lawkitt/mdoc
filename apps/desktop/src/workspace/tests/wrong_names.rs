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
use mdoc_pii::{Category, Detection, names::NameView, restore::Restorable};
use mdoc_session::search::{
    self, At, Driver, Failure, Find,
    Kind::{
        Apply, CopyText, DeleteProject, Forget, Mark, Merge, Move, MoveNew, ReplaceAndCopy, Scan,
        UndoMove,
    },
    Launcher, NAMES, Op, Reached, Run, Said, Searched, finder, names_of, op, print_finds, recorded,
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
    type Fault = Fault;
    fn inject(fault: Fault, run: &mut Run<Launched<'_>>) -> Result<(), String> {
        fault(run)
    }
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
    fn question(&mut self) -> Option<(String, String)> {
        self.cx.pending_prompt()
    }
    fn answer(&mut self, answer: &str) {
        self.cx.simulate_prompt_answer(answer);
    }
    fn notice(&mut self) -> Option<String> {
        (self.cx).update(|_, cx| (self.tabs.read(cx).notices.message()).map(str::to_owned))
    }
    fn dismiss_notice(&mut self) {
        self.tabs.update(self.cx, |tabs, _| tabs.notices.dismiss());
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
    fn is_open(&mut self, document: &VaultId) -> bool {
        self.tab(document).is_some()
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
        (self.cx).update(|_, cx| self.tabs.read(cx).tabs.get(tab)?.view().cloned())
    }
    fn view(&mut self, document: &VaultId) -> Option<Entity<DocumentView>> {
        let tab = self.tab(document)?;
        (self.cx).update(|_, cx| self.tabs.read(cx).tabs.get(tab)?.view().cloned())
    }
    fn close(&mut self, document: &VaultId) {
        if let Some(tab) = self.tab(document) {
            self.tabs
                .update_in(self.cx, |tabs, window, cx| tabs.close_tab(tab, window, cx));
        }
    }
    fn writing(&mut self, document: &VaultId) -> bool {
        let Some(tab) = self.tab(document) else {
            return false;
        };
        self.cx.update(|_, cx| {
            let tabs = self.tabs.read(cx);
            let Some(view) = tabs.tabs.get(tab).and_then(|tab| tab.view()) else {
                return false;
            };
            let view = view.read(cx);
            tabs.write_pending_for(tab, cx) || view.unsaved(cx) || view.reply.unsaved().is_some()
        })
    }
    fn quit(&mut self) {
        *self.session = (self.cx).update(|_, cx| self.tabs.read(cx).snapshot(cx));
        self.tabs
            .update_in(self.cx, |tabs, window, cx| tabs.quit(window, cx));
        self.cx.run_until_parked();
    }

    fn at(&mut self, view: &Entity<DocumentView>) -> At {
        self.cx.update(|_, cx| {
            let this = view.read(cx);
            let history = this.editor.read(cx).history_id();
            (view.entity_id().as_u64(), this.session.generation, history)
        })
    }
    fn text(&mut self, view: &Entity<DocumentView>) -> String {
        (self.cx).update(|_, cx| view.read(cx).editor.read(cx).text().to_owned())
    }
    fn ready(&mut self, view: &Entity<DocumentView>) -> bool {
        view.read_with(self.cx, |view, _| view.lifecycle.ready())
    }
    fn names(&mut self, view: &Entity<DocumentView>) -> Vec<NameView> {
        view.read_with(self.cx, |view, _| view.pii.review().names().names())
    }
    fn held(&mut self, view: &Entity<DocumentView>) -> Vec<search::driver::Held> {
        view.read_with(self.cx, |view, _| crate::names::held(view.pii.review()))
    }
    fn project(&mut self, view: &Entity<DocumentView>) -> Option<String> {
        view.read_with(self.cx, |view, _| {
            view.project.link().map(|link| link.id.clone())
        })
    }
    fn door_names(&mut self, view: &Entity<DocumentView>) -> Restorable {
        view.read_with(self.cx, |view, _| view.door_names())
    }
    fn review_unwritten(&mut self, view: &Entity<DocumentView>) -> bool {
        view.read_with(self.cx, |view, _| {
            view.saved_review() != view.session.document.review
        })
    }
    fn shows_nothing(&mut self, view: &Entity<DocumentView>) -> bool {
        view.read_with(self.cx, |view, _| view.shows_nothing())
    }
    fn refusal(&mut self, view: &Entity<DocumentView>) -> Option<(Said, String)> {
        let reason = view.read_with(self.cx, |view, _| {
            view.copy_refusal.as_ref().map(|r| r.reason())
        })?;
        Some((said(&reason), reason))
    }
    fn boxed(&mut self, view: &Entity<DocumentView>) -> (String, String) {
        view.update(self.cx, |view, _| {
            view.refresh_reply();
            (
                view.reply.text().to_owned(),
                view.reply.restored().text.clone(),
            )
        })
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
    fn apply_all(&mut self, view: &Entity<DocumentView>) {
        view.update_in(self.cx, |view, window, cx| {
            view.apply_all_pii(&PiiApplyAll, window, cx)
        });
    }
    fn merge(&mut self, view: &Entity<DocumentView>, from: &str, into: &str) {
        view.update(self.cx, |view, cx| {
            let review = view.pii.review();
            let ids = (
                crate::names::called(review, from),
                crate::names::called(review, into),
            );
            if let (Some(from), Some(into)) = ids {
                view.merge_identities(from, into, cx);
            }
        });
    }
    fn rename(&mut self, view: &Entity<DocumentView>, alias: &str, to: &str) -> bool {
        let renamed = view.update(self.cx, |view, cx| {
            let id = crate::names::called(view.pii.review(), alias)?;
            view.rename_identity(id, to, cx).ok()
        });
        renamed.is_some()
    }
    fn fill_box(&mut self, view: &Entity<DocumentView>, reply: &str) {
        view.update_in(self.cx, |view, window, cx| {
            view.fill_reply(reply, window, cx)
        });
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

    fn knows_project(&mut self, project: &str) -> bool {
        (self.cx).update(|_, cx| self.tabs.read(cx).projects.project(project).is_some())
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
    fn forget(&mut self, project: &str, id: &str) {
        let (project, id) = (project.to_string(), id.to_string());
        self.tabs.update(self.cx, |tabs, cx| {
            tabs.forget_project_group(&project, &id, cx)
        });
    }
    fn reply_page(&mut self, reply: &mdoc_vault::Reply) -> Option<String> {
        self.cx.update(|_, cx| {
            let restored = self.tabs.read(cx).restored_reply(reply);
            restored.ok().map(|(_, restored)| restored.text)
        })
    }
}

/// What a refusal's words say of a name written out.
fn said(reason: &str) -> Said {
    if reason.contains("only partly hidden") {
        Said::PartlyHidden
    } else if reason.contains("Close and reopen") {
        Said::Reopen
    } else if reason.contains("written out") {
        Said::WrittenOut
    } else {
        Said::Other
    }
}

/// Each cause a copy is refused for has its own words, these, and the
/// search reads the ones it acts on back as that cause: neither reading can
/// drift from the other. The iPhone's: `testEachCauseOfARefusalHasItsOwnWords`.
#[test]
fn a_refusals_words_say_its_cause() {
    use crate::{
        review::{refusal::Refusal, text::reason},
        shelf::Readiness,
    };
    use mdoc_session::leaving::{InTextCause, WrittenOutRemedy as Remedy};
    let (wording, alias) = ("Anna Petrova".to_string(), "PERSON_1".to_string());
    let refused = |readiness, scanned| Refusal::of(readiness, scanned, false).reason();
    let remedied = |remedy| {
        let refusal = Refusal::of(Readiness::NamesNotReplaced(1), true, false);
        refusal.naming(Some(remedy)).reason()
    };
    let fix_words = Remedy::FixWords {
        wording,
        alias: alias.clone(),
    };
    let causes = [
        (
            Said::PartlyHidden,
            remedied(fix_words),
            "“Anna Petrova” is only partly hidden. Choose Review again on PERSON_1, then select \
             all of it and replace it.",
        ),
        (
            Said::Reopen,
            remedied(Remedy::Reopen),
            "A name its Project knows is still written out. Close and reopen the document to \
             review it.",
        ),
        (
            Said::Other,
            remedied(Remedy::OtherAlias { alias }),
            "The alias “PERSON_1” is also a name mdoc knows. Choose another alias for it.",
        ),
        (
            Said::Other,
            remedied(Remedy::EditText {
                wording: "12 Harbour Street, Leeds".into(),
                cause: InTextCause::Formatting,
            }),
            "“12 Harbour Street, Leeds” can't be replaced, because bold or other formatting \
             starts or ends inside it. Remove that formatting, or change the words.",
        ),
        (
            Said::Other,
            remedied(Remedy::EditText {
                wording: "12 Harbour Street, Leeds".into(),
                cause: InTextCause::Link,
            }),
            "“12 Harbour Street, Leeds” can't be replaced, because a link starts or ends \
             inside it. Remove the link, or change the words.",
        ),
        (
            Said::Other,
            remedied(Remedy::EditText {
                wording: "Lee".into(),
                cause: InTextCause::FootnoteLabel,
            }),
            "“Lee” is in a footnote label, where mdoc can't replace it. Rename the footnote.",
        ),
        (
            Said::WrittenOut,
            refused(Readiness::NamesNotReplaced(1), true),
            "1 known name is still written out in the text.",
        ),
        (
            Said::WrittenOut,
            reason(Readiness::NamesNotReplaced(2), true, false, true),
            "2 known names are still written out in the text. They may be names another document \
             added to the Project.",
        ),
        (
            Said::Other,
            refused(Readiness::LeftToReview(2), true),
            "2 proposals are left to review.",
        ),
        (
            Said::Other,
            refused(Readiness::ChangedSinceReview, true),
            "The text changed since its review.",
        ),
        (
            Said::Other,
            refused(Readiness::NotReviewed, true),
            "It hasn't been reviewed.",
        ),
        (
            Said::Other,
            refused(Readiness::NotReviewed, false),
            "Its names haven't been found yet.",
        ),
        (
            Said::Other,
            Refusal::unrecorded().reason(),
            "mdoc could not save a record of this copy, so nothing was copied. Try again.",
        ),
        (
            Said::Other,
            Refusal::excluded().reason(),
            "This document is excluded from AI.",
        ),
        (
            Said::Other,
            refused(Readiness::Checking, true),
            "mdoc is still checking its names. Try again in a moment.",
        ),
        (
            Said::Other,
            Refusal::nothing_applied(0, true).reason(),
            "No names in this document are replaced.",
        ),
    ];
    for (at, (cause, words, expected)) in causes.iter().enumerate() {
        assert_eq!(words, expected);
        assert_eq!(said(words), *cause, "{words}");
        let same = causes[..at].iter().find(|(_, other, _)| other == words);
        assert!(same.is_none(), "two causes say {words:?}");
    }
}

/// Something a test breaks in the app once a sequence's steps are done.
type Fault = for<'a> fn(&mut Run<Launched<'a>>) -> Result<(), String>;

/// Run `ops` from three documents just opened.
fn run(seed: u64, ops: &[Op]) -> Result<Reached, Failure> {
    run_then(seed, ops, None)
}

/// [`run`], then `fault` before the sequence ends.
fn run_then(seed: u64, ops: &[Op], fault: Option<Fault>) -> Result<Reached, Failure> {
    // The search reads refusals and questions in English.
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
                let result = search::run_in(&mut shell, folder.path(), finder(seed), &ops, fault);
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

/// On every pull request that touches the app: the same seeds each time.
#[test]
fn no_sequence_leaks_or_swaps_a_name() {
    // A count, not a time: a slow machine must not decide what is tested.
    let Searched { reached, .. } = search::search(&run, 1, 20, None, Duration::from_secs(60), None);
    eprintln!("{reached:?}\n{}", reached.no_one_rate());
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
        "{ran} sequences from seed {seed} in {} s: {} found, in {} of them\n{reached:?}\n{}",
        started.elapsed().as_secs(),
        finds.len(),
        finds.iter().map(|find| 1 + find.more.len()).sum::<usize>(),
        reached.no_one_rate()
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

/// The search finds a leak and goes on: with Copy for AI's check taken
/// out, every seed still runs, and the leak is reported once, under the
/// first seed, with the later ones counted.
#[test]
fn a_search_without_the_outbound_check_reports_a_leak_and_goes_on() {
    let _out = crate::exits::take_out(crate::exits::Gate::EditorCopyForAi);
    let dir = tempfile::tempdir().unwrap();
    let report = dir.path().join("found.txt");
    // Seeds 8 and 10 leak; two more run after them. No time to shrink: the
    // sequences stay as drawn.
    let searched = search::search(&run, 7, 6, None, Duration::ZERO, Some(&report));
    assert_eq!(searched.ran, 6);
    let leaks: Vec<&Find> = (searched.finds.iter())
        .filter(|find| find.why.contains("Copy for AI") && find.why.contains("leaked"))
        .collect();
    let [leak] = leaks[..] else {
        panic!("{} leaks", leaks.len());
    };
    assert!(!leak.more.is_empty(), "one seed alone leaked");
    let found = std::fs::read_to_string(&report).unwrap();
    assert_eq!(found, print_finds(&searched.finds));
    assert!(found.contains(&format!("({}, &[op(", leak.seed)), "{found}");
}

/// A fault in a Project's delete: document 1 comes home to its own table,
/// which holds Northwind Ltd and Elm Row LLP apart, and the link document
/// 2 made between them in the Project reaches it there anyway. Its copy
/// then calls both by one alias.
fn link_what_its_own_table_holds_apart(run: &mut Run<Launched>) -> Result<(), String> {
    let (northwind, elm_row) = (3, 4);
    let view = run.show(1).ok_or("document 1 does not open")?;
    let identities = run.identities(&view);
    let alias = |person| {
        (identities.iter())
            .find(|e| names_of(e).contains(&person))
            .map(|e| e.alias.clone())
            .ok_or(format!("document 1 holds no {}", NAMES[person].0))
    };
    let (from, into) = (alias(northwind)?, alias(elm_row)?);
    run.app.merge(&view, &from, &into);
    run.settle();
    run.copy(1, true)
}

/// A Project's delete brings each member home to its own table, whose
/// links win there (Decisions 62, 66): a merge the Project took joins no
/// names that table holds apart, though no notice says they are apart.
#[test]
fn a_delete_keeps_apart_what_a_members_own_table_holds_apart() {
    // Seed 0's finder finds every name: both scans give their documents
    // their own tables, Northwind Ltd and Elm Row LLP apart.
    let ops = [
        op(Scan, 1, 0, true),
        op(Scan, 2, 0, true),
        op(MoveNew, 1, 0, true),
        op(Move, 2, 1, true),
        op(Merge, 2, 0, true),
        op(DeleteProject, 0, 0, true),
    ];
    let copied = [&ops[..], &[op(ReplaceAndCopy, 1, 0, true)]].concat();
    assert!(run(0, &copied).is_ok());
    match run_then(0, &ops, Some(link_what_its_own_table_holds_apart)) {
        Err(Failure::Rule(why)) => assert!(why.starts_with("Copy for AI of document 1"), "{why}"),
        other => panic!("{other:?}"),
    }
}

/// A fault in a move: document 2 goes to its first Project again, and
/// nothing asks, though it was asked the time before.
fn move_with_no_question(run: &mut Run<Launched>) -> Result<(), String> {
    let id = run.world.documents[2].id.clone();
    let project = run.world.projects[0].clone();
    let vault = run.app.vault();
    let moved = vault
        .move_document(&id.to_string(), Some(&project), &[])
        .unwrap();
    let mdoc_vault::Move::Asks(names) = moved else {
        return Err("no question was due".into());
    };
    let agreed: Vec<_> = names.into_iter().map(|name| name.id).collect();
    (vault.move_document(&id.to_string(), Some(&project), &agreed)).unwrap();
    run.check()
}

/// A question is about one landing: with another document still unsaved, its
/// answer excuses no later move that asks nothing.
#[test]
fn an_answer_excuses_no_later_move_that_asks_nothing() {
    let ops = [
        op(Mark, 2, 2, true),
        op(Apply, 2, 0, true),
        op(MoveNew, 0, 0, true),
        op(Move, 1, 1, true),
        op(Move, 2, 1, true),
        op(Forget, 1, 0, true),
        op(Scan, 1, 0, true),
        op(Apply, 1, 0, true),
        op(Move, 2, 0, true),
        op(UndoMove, 2, 0, true),
        op(UndoMove, 2, 0, true),
    ];
    assert!(run(2504000075, &ops).is_ok());
    match run_then(2504000075, &ops, Some(move_with_no_question)) {
        Err(Failure::Rule(why)) => assert!(
            why.ends_with("moved to where Anna Petrova was forgotten, and nothing asked"),
            "{why}"
        ),
        other => panic!("{other:?}"),
    }
}

mod held_alias;
mod merges;
mod replies;

mod moves;

/// 3407000150's end: document 2's hand mark of Boris, undone by Cancel,
/// left his wording taken back, nobody's (Q5). Document 1 then brought
/// Boris merged into Dmitry as PERSON_2. Applied and copied there, a reply
/// reads PERSON_2 as that group's primary wording, Dmitry Orlov's (Boris
/// was merged into him), and PERSON_1 as no one: the taken-back name
/// restores nobody (the hub on #2014).
fn the_taken_back_name_restores_no_one(run: &mut Run<Launched>) -> Result<(), String> {
    run.park();
    let id = run.world.documents[1].id.to_string();
    let vault = run.app.vault();
    let carried = vault.records(&id).map_err(|e| e.to_string())?;
    let carried: Vec<&str> = (carried.iter().flat_map(|r| &r.aliases))
        .map(|a| a.alias.as_str())
        .collect();
    if !carried.contains(&"PERSON_2") || carried.contains(&"PERSON_1") {
        return Err(format!("the copy carried {carried:?}"));
    }
    let from = mdoc_vault::SharedFrom::Document(id);
    let (read, _) =
        (vault.restore_text(&from, "PERSON_1 met PERSON_2.")).map_err(|e| e.to_string())?;
    match read.text.as_str() {
        "PERSON_1 met Dmitry Orlov." => Ok(()),
        other => Err(format!("the reply reads {other:?}")),
    }
}

#[test]
fn a_wording_taken_back_by_cancel_restores_no_one() {
    let found = recorded().into_iter().find(|r| r.file == "3407000150.txt");
    let found = found.expect("the pinned sequence");
    // Document 1's marks applied, and its text copied by hand.
    let more = [op(Apply, 1, 0, true), op(CopyText, 1, 0, true)];
    let ops: Vec<Op> = found.ops.iter().copied().chain(more).collect();
    let result = run_then(found.seed, &ops, Some(the_taken_back_name_restores_no_one));
    assert!(result.is_ok(), "{result:?}");
}
