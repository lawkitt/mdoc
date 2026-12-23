//! Letters and their Project's names list, changed a step a line, through
//! the exported objects: `scan Ann Lee|Bob`, `fix Bob|Bob Penrow`. A mention
//! is named by its words or its alias, `Lee#1` the second of them.
use super::*;
use crate::{
    document_session::{
        review::Scope,
        snapshot::{Mention, MentionState},
    },
    vault::{DocumentMove, MoveAnswer},
};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

/// Why a step was not done: the app refused it, or it names what is not there.
#[derive(Debug)]
pub(super) enum Undone {
    Refused(String),
    Missing,
}

fn refused(why: impl std::fmt::Debug) -> Undone {
    Undone::Refused(format!("{why:?}"))
}

pub(super) struct Letters {
    pub(super) vault: Arc<Vault>,
    /// Every Project there was: a letter's home is its place here.
    pub(super) projects: Vec<String>,
    /// The Project a letter starts in and `back` goes to, and the one
    /// `move` goes to; another takes the place of one deleted.
    pub(super) now: [usize; 2],
    pub(super) open: BTreeMap<String, Arc<DocumentSession>>,
    /// The Project each letter is in; none when Unfiled.
    homes: BTreeMap<String, Option<usize>>,
    /// Whether each letter follows what another one did.
    pub(super) follows: bool,
    /// The last Project delete that was cut short, until it is judged.
    pub(super) cut: Option<Cut>,
    /// The last one told where to stop got that far: `false` once it was
    /// done with fewer writes, and nothing cut it.
    pub(super) stopped: bool,
    /// Last: the Vault closes before its folder goes.
    pub(super) scratch: Scratch,
}

/// A Project's delete stopped as by a crash, and what the Vault's folder
/// held before it and once the Vault was opened again.
pub(super) struct Cut {
    pub(super) project: String,
    /// The ids of all that goes with it, its own first: its replies, and
    /// its letters with theirs when they are deleted too.
    pub(super) goes: Vec<String>,
    pub(super) letters: usize,
    pub(super) before: Files,
    pub(super) after: Files,
}

/// Every record of a Vault's folder, by its path in it, as its bytes.
pub(super) type Files = BTreeMap<String, Vec<u8>>;

/// The records under `root`: not the manifest, which any open may write
/// again, the device's, whose numbers a delete that stops has perhaps
/// spent, nor the lock and temp files.
fn files(root: &Path) -> Files {
    fn read(dir: &Path, root: &Path, found: &mut Files) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                read(&path, root, found);
            } else if !["manifest", "device", "."]
                .iter()
                .any(|n| name.starts_with(n))
            {
                let at = path.strip_prefix(root).unwrap();
                let at = at.to_string_lossy().replace('\\', "/");
                found.insert(at, std::fs::read(&path).unwrap());
            }
        }
    }
    let mut found = Files::new();
    read(root, root, &mut found);
    found
}

impl Letters {
    pub(super) fn new() -> Self {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let projects = ["Lease", "Sale"].map(|name| vault.create_project(name.into()).unwrap().id);
        Self {
            scratch,
            vault,
            projects: projects.into(),
            now: [0, 1],
            cut: None,
            stopped: false,
            open: BTreeMap::new(),
            homes: BTreeMap::new(),
            follows: true,
        }
    }

    /// A new letter of `text`; one named `Q…` is of the second Project.
    pub(super) fn write(&mut self, letter: &str, text: &str) {
        let session = session(text, letter);
        let home = self.now[usize::from(letter.starts_with('Q'))];
        (session.join_project(self.vault.clone(), self.projects[home].clone())).unwrap();
        self.homes.insert(letter.into(), Some(home));
        self.open.insert(letter.into(), session);
    }

    /// A new letter of `text` in no Project: `found` (`Ann Lee|Bob`) is
    /// found and replaced before its first save.
    pub(super) fn draft(&mut self, letter: &str, found: &str, text: &str) {
        let session = DocumentSession::in_vault(self.vault.clone());
        session.import_text(text.into(), letter.into()).unwrap();
        self.homes.insert(letter.into(), None);
        self.open.insert(letter.into(), session.clone());
        self.act(letter, &format!("scan {found}")).unwrap();
        self.act(letter, "all").unwrap();
        session.save_into_vault(self.vault.clone()).unwrap();
    }

    /// As [`Self::draft`], begun before the Vault was open, so numbered from
    /// 1, and copied by hand before its first save, Unfiled or, `filed`, in
    /// the first Project. The aliases and words the copy showed.
    pub(super) fn early(
        &mut self,
        letter: &str,
        found: &str,
        text: &str,
        filed: bool,
    ) -> Vec<(String, String)> {
        let session = DocumentSession::new();
        session.import_text(text.into(), letter.into()).unwrap();
        self.homes.insert(letter.into(), filed.then(|| self.now[0]));
        self.open.insert(letter.into(), session.clone());
        self.act(letter, &format!("scan {found}")).unwrap();
        self.act(letter, "all").unwrap();
        let copy = session.snapshot().unwrap().text;
        let showed = (mentions(&session).into_iter())
            .filter(|m| m.state == MentionState::Replaced)
            .filter_map(|m| Some((m.alias?, m.original)))
            .collect();
        session.record_copy(self.vault.clone(), copy).unwrap();
        if filed {
            let project = self.projects[self.now[0]].clone();
            session.join_project(self.vault.clone(), project).unwrap();
        }
        session.save_into_vault(self.vault.clone()).unwrap();
        showed
    }

    /// Deletes the Project `letter` is in, its letters going to Unfiled, or
    /// with it (`erase`); with `stop`, a crash stops the delete at that many
    /// of its writes, if it has as many. The letters are then opened again.
    fn delete(&mut self, letter: &str, erase: bool, stop: Option<usize>) -> Result<(), Undone> {
        let home = self.homes[letter].ok_or(Undone::Missing)?;
        let project = self.projects[home].clone();
        let mut ids = BTreeMap::new();
        for (name, session) in &self.open {
            let saved = session
                .save_into_vault(self.vault.clone())
                .map_err(refused)?;
            ids.insert(name.clone(), saved.id);
        }
        let documents = || match erase {
            true => ProjectDocuments::Delete,
            false => ProjectDocuments::MoveToUnfiled,
        };
        let inside: Vec<String> = (self.open.keys())
            .filter(|name| self.homes[*name] == Some(home))
            .cloned()
            .collect();
        let mut goes = vec![project.clone()];
        for reply in self.vault.store().project_replies(&project) {
            if erase || reply.owner == mdoc_vault::ReplyOwner::Project(project.clone()) {
                goes.push(reply.id);
            }
        }
        if erase {
            goes.extend(inside.iter().map(|name| ids[name].clone()));
        }
        self.open.clear();
        match stop {
            None => (self.vault.delete_project(project.clone(), documents())).map_err(refused)?,
            Some(stop) => {
                let root = self.scratch.path().join("vault");
                let armed = Arc::new(AtomicUsize::new(0));
                let steps = Arc::new(AtomicUsize::new(0));
                let (arm, step) = (armed.clone(), steps.clone());
                let hook = Arc::new(move |_: &mdoc_vault::WriteStep<'_>| {
                    let on = arm.load(Ordering::SeqCst) == 1;
                    match on && step.fetch_add(1, Ordering::SeqCst) + 1 == stop {
                        true => mdoc_vault::Fault::Crash,
                        false => mdoc_vault::Fault::Continue,
                    }
                });
                // The handle before it goes first, with what it still writes.
                self.vault = Vault::open_with_hook(root.display().to_string(), &KEY, hook);
                let before = files(&root);
                armed.store(1, Ordering::SeqCst);
                drop(self.vault.delete_project(project.clone(), documents()));
                // Opening finishes a commit it left.
                self.vault = vault(&self.scratch);
                // Read once the handle that was cut is gone: its last writes
                // are stops too.
                self.stopped = steps.load(Ordering::SeqCst) >= stop;
                self.cut = Some(Cut {
                    project: project.clone(),
                    goes,
                    letters: match erase {
                        true => ids.len() - inside.len(),
                        false => ids.len(),
                    },
                    before,
                    after: files(&root),
                });
            }
        }
        for (name, id) in ids {
            if erase && self.vault.store().document(&id).is_err() {
                self.homes.remove(&name);
                continue;
            }
            let place = self.vault.store().document(&id).map_err(refused)?.project;
            let place = place.and_then(|id| self.projects.iter().position(|p| *p == id));
            self.homes.insert(name.clone(), place);
            let session = DocumentSession::new();
            (session.open_from_vault(self.vault.clone(), id)).map_err(refused)?;
            self.open.insert(name, session);
        }
        if self.vault.store().project(&project).is_err() {
            let another = self.vault.create_project("Another".into()).unwrap().id;
            self.projects.push(another);
            for now in self.now.iter_mut().filter(|now| **now == home) {
                *now = self.projects.len() - 1;
            }
        }
        Ok(())
    }

    pub(super) fn home(&self, letter: &str) -> Option<usize> {
        self.homes[letter]
    }

    /// Whether the name `alias` shows in `letter` was forgotten there.
    pub(super) fn forgotten(&self, letter: &str, alias: &str) -> bool {
        self.homes[letter].is_some_and(|home| {
            let names = self.vault.project_names(self.projects[home].clone());
            (names.unwrap().iter()).any(|name| name.alias == alias && name.forgotten)
        })
    }

    /// `name`'s mention in `letter`, in the order of its text.
    pub(super) fn mention(&self, letter: &str, name: &str) -> Option<Mention> {
        let (name, nth) = name.split_once('#').unwrap_or((name, "0"));
        (mentions(&self.open[letter]).into_iter())
            .filter(|m| m.original == name || m.alias.as_deref() == Some(name))
            .nth(nth.parse().unwrap())
    }

    /// Plays `step` in `letter`, then every letter saves and follows.
    pub(super) fn play(&mut self, letter: &str, step: &str) -> Result<(), Undone> {
        self.act(letter, step)?;
        if !self.follows {
            (self.open[letter].save_into_vault(self.vault.clone())).map_err(refused)?;
            return Ok(());
        }
        for letter in self.open.values() {
            (letter.save_into_vault(self.vault.clone())).map_err(refused)?;
            letter.follow_names().map_err(refused)?;
        }
        Ok(())
    }

    fn act(&mut self, letter: &str, step: &str) -> Result<(), Undone> {
        let (verb, rest) = step.split_once(' ').unwrap_or((step, ""));
        if verb == "delete" || verb == "erase" {
            return self.delete(letter, verb == "erase", rest.parse().ok());
        }
        let session = self.open[letter].clone();
        let (vault, project) = (
            self.vault.clone(),
            &self.projects[self.homes[letter].unwrap_or(self.now[0])],
        );
        let (name, other) = rest.split_once('|').unwrap_or((rest, ""));
        let mention = |name: &str| self.mention(letter, name).ok_or(Undone::Missing);
        let identity = |name: &str| mention(name)?.identity.ok_or(Undone::Missing);
        let listed = |wording: &str| {
            (vault.project_names(project.clone()).unwrap().into_iter())
                .find(|n| n.wordings.iter().any(|w| w == wording))
                .map(|n| n.id)
                .ok_or(Undone::Missing)
        };
        let act = |action| session.review(action).map(drop).map_err(refused);
        let scope = match verb.ends_with("-one") {
            true => Scope::This,
            false => Scope::All,
        };
        match verb {
            "scan" => {
                let text = session.snapshot().unwrap().text;
                let found: Vec<_> = rest.split('|').filter(|w| text.contains(w)).collect();
                if found.is_empty() {
                    return Err(Undone::Missing);
                }
                let candidates = (found.iter())
                    .map(|wording| Candidate {
                        range: at(&text, wording, 0),
                        category: category(wording),
                        score: 0.9,
                    })
                    .collect();
                session.add_candidates(candidates).unwrap();
                Ok(())
            }
            "mark" => {
                let text = session.snapshot().unwrap().text;
                if !text.contains(name) {
                    return Err(Undone::Missing);
                }
                act(ReviewAction::Mark {
                    range: at(&text, name, 0),
                    category: Some(category(name)),
                })
            }
            "type" => {
                let end = session.snapshot().unwrap().text.len() as u64;
                let range = TextRange { start: end, end };
                let typed = session.type_text(range, format!(" {rest}"));
                session.end_typing();
                typed.map_or_else(|why| Err(refused(why)), |_| Ok(()))
            }
            "new" => act(ReviewAction::NewAlias {
                mention: mention(name)?.id,
            }),
            "same" => act(ReviewAction::SameAs {
                mention: mention(name)?.id,
                scope: Scope::This,
                target: identity(other)?,
            }),
            "same-all" => act(ReviewAction::SameAs {
                mention: mention(name)?.id,
                scope: Scope::All,
                target: identity(other)?,
            }),
            "merge" => act(ReviewAction::Link {
                from: identity(name)?,
                into: identity(other)?,
            }),
            "rename" | "rename-one" => act(ReviewAction::Rename {
                mention: mention(name)?.id,
                scope,
                alias: other.into(),
            }),
            "replace" | "replace-one" => act(ReviewAction::Replace {
                mention: mention(name)?.id,
                scope,
            }),
            "keep" | "keep-one" => act(ReviewAction::Keep {
                mention: mention(name)?.id,
                scope,
            }),
            "not" | "not-one" => act(ReviewAction::NotAName {
                mention: mention(name)?.id,
                scope,
            }),
            "org" | "org-one" => act(ReviewAction::SetCategory {
                mention: mention(name)?.id,
                scope,
                category: Category::Organization,
            }),
            "answer-same" | "answer-other" => {
                let asked = mention(name)?;
                asked.doubt.ok_or(Undone::Missing)?;
                act(ReviewAction::AnswerDoubt {
                    mention: asked.id,
                    same: verb == "answer-same",
                })
            }
            "fix" => {
                if name.split('#').next() == Some(other) {
                    return Err(Undone::Missing);
                }
                let mention = mention(name)?.id;
                let draft = session.fix_words_draft(mention).map_err(refused)?;
                let was = draft.wording.start as usize..draft.wording.end as usize;
                let start = (draft.snapshot.text.match_indices(other))
                    .map(|(start, _)| start)
                    .find(|start| *start < was.end && start + other.len() > was.start)
                    .ok_or(Undone::Missing)? as u64;
                let end = start + other.len() as u64;
                let words = TextRange { start, end };
                act(ReviewAction::FixWords { mention, words })
            }
            "save" => Ok(()),
            "all" => session.replace_all().map(drop).map_err(refused),
            "undo" if !session.snapshot().unwrap().can_undo => Err(Undone::Missing),
            "redo" if !session.snapshot().unwrap().can_redo => Err(Undone::Missing),
            "undo" => session.undo().map(drop).map_err(refused),
            "redo" => session.redo().map(drop).map_err(refused),
            "list-merge" => {
                (vault.merge_name(project.clone(), listed(name)?, listed(other)?)).map_err(refused)
            }
            "list-rename" => {
                (vault.rename_name(project.clone(), listed(name)?, other.into())).map_err(refused)
            }
            "unmerge" => vault
                .unmerge_name(project.clone(), listed(name)?)
                .map_err(refused),
            "forget" => forget_group(&vault, project, &listed(name)?).map_err(refused),
            // To the second Project or back, or out of any, each question
            // answered Move, and opened again there.
            "move" | "back" | "unfile" | "reopen" => {
                let id = session.save_into_vault(vault.clone()).map_err(refused)?.id;
                if verb != "reopen" {
                    let home = match verb {
                        "move" => Some(self.now[1]),
                        "back" => Some(self.now[0]),
                        _ => None,
                    };
                    if home == self.homes[letter] {
                        return Err(Undone::Missing);
                    }
                    moved(&vault, &id, home.map(|home| self.projects[home].clone()))?;
                    self.homes.insert(letter.into(), home);
                }
                let session = DocumentSession::new();
                session.open_from_vault(vault, id).map_err(refused)?;
                self.open.insert(letter.into(), session);
                Ok(())
            }
            _ => panic!("{verb}"),
        }
    }
}

/// What `words` are as a scan or a mark takes them: an address, an
/// organization, else a person.
pub(super) fn category(words: &str) -> Category {
    match words {
        _ if words.contains("Harbour") || words.contains("Leeds") => Category::Address,
        _ if words.contains("Elm") => Category::Organization,
        _ => Category::Person,
    }
}

fn moved(vault: &Vault, id: &str, to: Option<String>) -> Result<DocumentMove, Undone> {
    let ask = |agreed| {
        vault
            .move_document(id.into(), to.clone(), agreed)
            .map_err(refused)
    };
    let answer = match ask(vec![])? {
        MoveAnswer::Asks { names } => ask(names.into_iter().map(|name| name.id).collect())?,
        done => done,
    };
    answer.done().ok_or_else(|| refused("asked twice"))
}

/// The mentions of `letter`, in the order of its text.
pub(super) fn mentions(letter: &DocumentSession) -> Vec<Mention> {
    let mut mentions = letter.snapshot().unwrap().mentions;
    mentions.sort_by_key(|m| m.range.start);
    mentions
}

/// What `letter` shows of itself: its text without what it hides or would.
pub(super) fn in_clear(letter: &DocumentSession) -> String {
    let view = letter.snapshot().unwrap();
    let hidden = |at: usize| {
        (view.mentions.iter()).any(|m| {
            m.state != MentionState::Kept
                && (m.range.start as usize..m.range.end as usize).contains(&at)
        })
    };
    (view.text.char_indices())
        .filter(|(at, _)| !hidden(*at))
        .map(|(_, c)| c)
        .collect()
}
