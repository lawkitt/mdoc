//! One ordering rule for Vault operations. Random interleavings
//! of saves (keystrokes and names in the editor, notes, a pasted reply),
//! moves, Move to New Project, deletes (a Project, Unfiled documents),
//! Export Project and the quit, on gpui's seeded scheduler: after each run
//! no accepted edit is lost, every alias restores to the person it named,
//! nothing went that the user wasn't asked about, and each export holds
//! what the Vault stored when it ran. A failure prints its seed; `SEED=<n>`
//! runs that one again, and `ITERATIONS=<n>` runs more seeds.
use super::*;
use mdoc_pii::Category::Person;
use std::collections::{HashMap, HashSet};

/// The people the documents name.
const NAMES: [&str; 3] = ["Anna Petrova", "Boris Ivanov", "Clara Novak"];
/// Steps in one run.
const STEPS: usize = 30;

/// One document, as the user has edited it.
struct Doc {
    tab: u64,
    id: String,
    /// Its text with every name as typed: what its stored Markdown must
    /// restore to.
    plain: String,
    notes: Option<String>,
    reply: Option<String>,
}

/// An Export Project the run asked for: the folder chosen, and each
/// document's text as it stood then.
struct Asking {
    into: PathBuf,
    plain: HashMap<String, String>,
}

struct Run<'a> {
    tabs: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    vault: Arc<mdoc_vault::Vault>,
    docs: Vec<Doc>,
    /// Documents the user agreed to delete, as the questions named them.
    confirmed: HashSet<String>,
    /// A Project was deleted: its own replies went with it.
    project_deleted: bool,
    exports: Vec<Asking>,
    words: usize,
    folders: Vec<tempfile::TempDir>,
    /// What the run did, step by step, for a failure's message.
    log: Vec<String>,
}

impl Run<'_> {
    fn random(&mut self, below: usize) -> usize {
        self.cx.executor().rng().random_range(0..below)
    }

    /// Tab `tab`'s view, when the user could type in it now.
    fn ready(&mut self, tab: u64) -> Option<Entity<DocumentView>> {
        let tabs = self.tabs.clone();
        self.cx.update(|_, cx| {
            let view = tabs.read(cx).tabs.get(tab)?.view()?.clone();
            let ready = {
                let v = view.read(cx);
                v.lifecycle.ready()
                    && !v.lifecycle.source_only()
                    && !v.lifecycle.prompting()
                    && v.session.document.vault.is_some()
            };
            ready.then_some(view)
        })
    }

    fn type_word(&mut self, i: usize) {
        let Some(view) = self.ready(self.docs[i].tab) else {
            return;
        };
        self.words += 1;
        let word = format!(" w{}", self.words);
        view.update(self.cx, |view, cx| {
            view.editor.update(cx, |editor, cx| {
                let end = editor.text().len();
                editor.replace_range(end..end, &word, cx);
            })
        });
        self.docs[i].plain.push_str(&word);
    }

    fn apply_name(&mut self, i: usize) {
        let Some(view) = self.ready(self.docs[i].tab) else {
            return;
        };
        let name = NAMES[self.random(NAMES.len())];
        view.update_in(self.cx, |view, window, cx| {
            view.scan_names(&[(name, Person)], cx);
            view.apply_all_pii(&PiiApplyAll, window, cx);
        });
    }

    fn type_notes(&mut self, i: usize) {
        let Some(view) = self.ready(self.docs[i].tab) else {
            return;
        };
        self.words += 1;
        let notes = format!("Note {}.", self.words);
        view.update_in(self.cx, |view, window, cx| {
            view.type_notes(&notes, window, cx)
        });
        self.docs[i].notes = Some(notes);
    }

    fn paste_reply(&mut self, i: usize) {
        let Some(view) = self.ready(self.docs[i].tab) else {
            return;
        };
        self.words += 1;
        let reply = format!("Reply {}.", self.words);
        (self.cx).write_to_clipboard(gpui::ClipboardItem::new_string(reply.clone()));
        view.update_in(self.cx, |view, window, cx| {
            view.paste_ai_response(&crate::workspace::PasteAiResponse, window, cx)
        });
        // Without a name there is nothing that a reply could restore.
        if view.read_with(self.cx, |view, _| {
            view.pii.open().names().iter().next().is_some()
        }) {
            self.docs[i].reply = Some(reply);
        }
    }

    fn projects(&self) -> Vec<String> {
        (self.vault.projects().into_iter())
            .map(|project| project.id)
            .collect()
    }

    fn move_doc(&mut self, i: usize) {
        let mut places: Vec<Option<String>> = self.projects().into_iter().map(Some).collect();
        places.push(None);
        let to = places.swap_remove(self.random(places.len()));
        let tab = self.docs[i].tab;
        self.tabs.update_in(self.cx, |tabs, window, cx| {
            tabs.move_tab(tab, to, window, cx)
        });
    }

    fn move_to_new(&mut self, i: usize) {
        let tab = self.docs[i].tab;
        self.tabs.update_in(self.cx, |tabs, window, cx| {
            tabs.move_to_new_project(tab, window, cx)
        });
    }

    fn delete_project(&mut self) {
        let projects = self.projects();
        if projects.is_empty() {
            return;
        }
        let project = projects[self.random(projects.len())].clone();
        self.tabs.update_in(self.cx, |tabs, window, cx| {
            tabs.delete_project(project, window, cx)
        });
    }

    fn delete_unfiled(&mut self) {
        let unfiled: Vec<String> = (self.vault.documents_in(None).into_iter())
            .map(|summary| summary.id)
            .collect();
        if unfiled.is_empty() {
            return;
        }
        let id = unfiled[self.random(unfiled.len())].clone();
        self.tabs.update_in(self.cx, |tabs, window, cx| {
            tabs.delete_documents(vec![id], window, cx)
        });
    }

    /// Answer the first delete question up as the user might, or Cancel.
    fn answer(&mut self, cancel: bool) {
        let Some((message, detail)) = self.cx.pending_prompt() else {
            return;
        };
        // What the question names, as the window asked it.
        let tabs = self.tabs.clone();
        let named: Vec<String> = self.cx.update(|_, cx| {
            tabs.update(cx, |tabs, _| tabs.test_only.asked_to_delete.pop_front())
                .unwrap_or_default()
                .iter()
                .map(|id| id.as_str().to_string())
                .collect()
        });
        let project = message.starts_with("Delete the Project");
        let answers: &[&str] = if detail.contains("to Unfiled") {
            &["Move to Unfiled", "Delete Documents", "Cancel"]
        } else {
            &["Delete", "Cancel"]
        };
        let answer = if cancel {
            "Cancel"
        } else {
            answers[self.random(answers.len())]
        };
        if answer != "Cancel" && project {
            self.project_deleted = true;
        }
        self.log.push(format!("answer {answer}"));
        if answer == "Delete" || answer == "Delete Documents" {
            self.confirmed.extend(named);
        }
        self.cx.simulate_prompt_answer(answer);
    }

    fn export(&mut self) {
        let projects = self.projects();
        if projects.is_empty() {
            return;
        }
        let project = projects[self.random(projects.len())].clone();
        self.tabs.update_in(self.cx, |tabs, window, cx| {
            tabs.export_project(project, window, cx)
        });
        if !self.cx.did_prompt_for_paths() {
            return;
        }
        let folder = tempfile::tempdir().unwrap();
        let into = folder.path().to_path_buf();
        let chosen = into.clone();
        self.cx
            .simulate_path_prompt_response(move |_| Some(vec![chosen]));
        let plain = (self.docs.iter())
            .map(|doc| (doc.id.clone(), doc.plain.clone()))
            .collect();
        self.exports.push(Asking { into, plain });
        self.folders.push(folder);
    }

    /// Let the scheduler run some of what is due, in its seeded order, and
    /// sometimes let time pass (typing pauses, the fold's).
    fn ticks(&mut self) {
        for _ in 0..self.random(8) {
            if !self.cx.executor().tick() {
                break;
            }
        }
        if self.random(4) == 0 {
            let millis = [20, 60, 300, 800][self.random(4)];
            self.cx
                .executor()
                .advance_clock(std::time::Duration::from_millis(millis));
        }
    }

    /// The window is still open: the quit has not closed it.
    fn open(&self) -> bool {
        self.cx.cx.read(|cx| !cx.windows().is_empty())
    }

    fn step(&mut self) {
        if !self.open() {
            return;
        }
        if self.cx.has_pending_prompt() && self.random(3) == 0 {
            self.answer(false);
            return;
        }
        let i = self.random(self.docs.len());
        let questioned = self.cx.has_pending_prompt();
        let roll = self.random(100);
        let doc = ["a", "b", "c"][i];
        self.log.push(match roll {
            0..30 => format!("type {doc}"),
            30..40 => format!("name {doc}"),
            40..46 => format!("notes {doc}"),
            46..51 => format!("reply {doc}"),
            51..60 => format!("move {doc}"),
            60..68 => format!("type+move {doc}"),
            68..72 => format!("new project {doc}"),
            72..77 if !questioned => "delete project".into(),
            77..81 if !questioned => "delete unfiled".into(),
            81..86 => "export".into(),
            _ => "wait".into(),
        });
        match roll {
            0..30 => self.type_word(i),
            30..40 => self.apply_name(i),
            40..46 => self.type_notes(i),
            46..51 => self.paste_reply(i),
            51..60 => self.move_doc(i),
            // A keystroke and a move at once: the move reads it at its head.
            60..68 => {
                self.type_word(i);
                self.move_doc(i);
            }
            68..72 => self.move_to_new(i),
            72..77 if !questioned => self.delete_project(),
            77..81 if !questioned => self.delete_unfiled(),
            81..86 => self.export(),
            _ => {}
        }
        self.ticks();
    }

    /// Quit at this point of the run, whatever is still queued, running or
    /// asking; editing goes on until the quit's turn closes the window.
    fn quit(&mut self) {
        if self.open() {
            self.log.push("quit".into());
            self.cx.dispatch_action(Quit);
        }
    }

    /// End the run: questions left are cancelled, everything due runs, and
    /// the window has quit.
    fn finish(&mut self) -> Vec<crate::workspace::projects::export_project::ExportSeen> {
        for _ in 0..4 {
            if !self.open() {
                break;
            }
            while self.cx.has_pending_prompt() {
                self.answer(true);
            }
            self.quit();
            self.cx
                .executor()
                .advance_clock(std::time::Duration::from_secs(2));
            self.cx.run_until_parked();
        }
        if self.open() {
            let tabs = self.tabs.clone();
            let notice =
                (self.cx).update(|_, cx| tabs.read(cx).notices.message().map(str::to_owned));
            panic!("the window did not quit: {notice:?}");
        }
        let tabs = self.tabs.clone();
        (self.cx.cx).update(|cx| {
            tabs.update(cx, |tabs, _| {
                std::mem::take(&mut tabs.test_only.exports_seen)
            })
        })
    }
}

/// Open a document of `text` as `name`, its `names` applied.
fn document(
    tabs: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    dir: &std::path::Path,
    name: &str,
    text: &str,
    names: &[&str],
) -> Doc {
    let names: Vec<_> = names.iter().map(|name| (*name, Person)).collect();
    let tab = open_applied(tabs, cx, dir, name, text, &names);
    let id = cx.update(|_, cx| tabs.read(cx).tab_document(tab, cx).unwrap());
    Doc {
        tab,
        id: id.as_str().to_string(),
        plain: text.to_string(),
        notes: None,
        reply: None,
    }
}

/// One run from the scheduler's seed.
fn interleave(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let vault_root = root.clone();
    let (tabs, cx) = boot_home_with(cx, Session::default(), move |tabs, _, _| {
        tabs.use_vault(mdoc_vault::Vault::open(vault_root, &[3; 32]).unwrap());
    });
    // Two Projects, and an Unfiled document naming someone of each.
    let a = document(
        &tabs,
        cx,
        dir.path(),
        "a.md",
        "Anna Petrova wrote to Boris Ivanov.",
        &["Anna Petrova"],
    );
    new_project(&tabs, cx, a.tab);
    let b = document(
        &tabs,
        cx,
        dir.path(),
        "b.md",
        "Boris Ivanov signed for Clara Novak.",
        &["Boris Ivanov"],
    );
    new_project(&tabs, cx, b.tab);
    let c = document(
        &tabs,
        cx,
        dir.path(),
        "c.md",
        "Clara Novak met Anna Petrova.",
        &["Clara Novak"],
    );
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    let vault = vault(&tabs, cx);
    let mut run = Run {
        tabs,
        cx,
        vault,
        docs: vec![a, b, c],
        confirmed: HashSet::new(),
        project_deleted: false,
        exports: Vec::new(),
        words: 0,
        folders: Vec::new(),
        log: Vec::new(),
    };
    // The quit comes at a seeded step, with work still queued; the steps
    // after it type on until the window closes.
    let quit_at = STEPS / 2 + run.random(STEPS / 2);
    for step in 0..STEPS {
        if step == quit_at {
            run.quit();
        }
        run.step();
    }
    let seen = run.finish();
    check(&run, &root, &seen);
}

/// What must hold after a run, read from a new handle on the Vault.
fn check(
    run: &Run,
    root: &std::path::Path,
    seen: &[crate::workspace::projects::export_project::ExportSeen],
) {
    let vault = mdoc_vault::Vault::open(root, &[3; 32]).unwrap();
    let replies: Vec<String> = (vault.replies().into_iter())
        .filter_map(|reply| vault.reply(&reply.id).ok())
        .map(|reply| reply.markdown)
        .collect();
    for doc in &run.docs {
        let stored = match vault.open_document(&doc.id) {
            Ok((stored, _)) => stored,
            Err(_) if run.confirmed.contains(&doc.id) => continue,
            Err(error) => panic!("{} went unasked: {error}", doc.id),
        };
        assert_eq!(
            stored.open().real_text(),
            doc.plain,
            "lost an edit or named another person: {:?} after {}",
            stored.markdown,
            run.log.join(", ")
        );
        if let Some(notes) = &doc.notes {
            assert_eq!(&stored.notes, notes, "lost notes");
        }
        if let Some(reply) = &doc.reply
            && !run.project_deleted
        {
            assert!(
                replies.contains(reply),
                "lost the reply {reply:?}: {replies:?}"
            );
        }
    }
    for export in seen {
        let asked = (run.exports.iter())
            .find(|asking| export.folder.parent() == Some(asking.into.as_path()))
            .expect("an export the run asked for");
        let real = |markdown: &str| {
            let named = export.names.iter().filter(|name| !name.words.is_empty());
            named.fold(markdown.to_owned(), |text, name| {
                text.replace(&name.alias, &name.words[0])
            })
        };
        for (id, title, markdown, notes) in &export.documents {
            let read = |extension: &str| {
                std::fs::read_to_string(export.folder.join(format!("{title}{extension}")))
            };
            assert_eq!(
                &read(".md").unwrap(),
                markdown,
                "the export is what was stored"
            );
            if !notes.trim().is_empty() {
                assert_eq!(&read(".notes.md").unwrap(), notes);
            }
            if let Some(plain) = asked.plain.get(id) {
                let restored = real(markdown);
                assert!(
                    restored.starts_with(plain.as_str()),
                    "the export missed an edit made before it was asked for: {restored:?} \
                     is not {plain:?}"
                );
            }
        }
    }
}

/// ADR 0130: in any interleaving, nothing accepted is lost, no alias names
/// someone else, nothing goes unasked, and exports are what was stored.
#[gpui::test(iterations = 12)]
fn any_interleaving_of_vault_operations_keeps_every_edit_and_name(cx: &mut TestAppContext) {
    interleave(cx);
}
