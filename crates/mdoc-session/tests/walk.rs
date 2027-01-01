//! The random steps of the rules' own tests, played in the app's documents
//! over a Vault beside them: after each step both have the same text, places,
//! names, answers and refusals, the editor shows that text, and the document
//! opens again as it was. `MDOC_WALK_COUNT` sequences (60) from
//! `MDOC_WALK_SEED` (0); a broken one is printed as its steps.
#[allow(dead_code)]
mod common;
#[path = "../../mdoc-pii/tests/rules/search.rs"]
#[allow(dead_code)]
mod search;
#[path = "../../mdoc-pii/tests/rules/world.rs"]
#[allow(dead_code)]
mod world;

use common::{Editor, Folder};
use mdoc_history::Copied;
use mdoc_pii::{
    Category, Detection, Recognizer,
    rules::{Left, Refused, Reply, State, Way, Whose, untitled},
};
use mdoc_session::open::{
    Choice, Done, Looked, OpenDocument, OpenReply, Reach, Spot, Undone, Whom, Why,
};
use mdoc_store::lists::Lists;
use mdoc_vault::{
    DocumentOrigin, NewDocument, NewProject, Owner, SharedFrom, SourceKind, Vault, VaultError,
};
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    ops::Range,
    sync::atomic::{AtomicU64, Ordering},
};
use unicode_normalization::char::is_combining_mark;
use world::{Is, Mention, Stop, World};

struct Letter {
    id: String,
    open: OpenDocument,
    editor: Editor,
}

/// The app, with letters by the names that the steps give them.
struct App {
    vault: Vault,
    projects: BTreeMap<u32, String>,
    letters: BTreeMap<String, Letter>,
    replies: Vec<OpenReply>,
    /// All words that a scan finds, as it finds them again.
    finder: Vec<(String, Category)>,
    /// How many of them there were when a paragraph of a letter was last
    /// scanned, by its real words.
    scanned: BTreeMap<(String, String), usize>,
    /// The words of each letter that the app took as finds.
    taken: BTreeMap<String, Vec<String>>,
    _folder: Folder,
}

type Played = Result<(), Undone>;

impl App {
    fn new() -> Self {
        let folder = Folder::new();
        let vault = Vault::open(&folder.0, &[7; 32]).expect("a Vault");
        let project = |name: &str| {
            let new = NewProject {
                name: name.into(),
                ..NewProject::default()
            };
            vault.create_project(new).expect("a Project").id
        };
        Self {
            projects: BTreeMap::from([(1, project("Lease")), (2, project("Sale"))]),
            vault,
            letters: BTreeMap::new(),
            replies: Vec::new(),
            finder: Vec::new(),
            scanned: BTreeMap::new(),
            taken: BTreeMap::new(),
            _folder: folder,
        }
    }

    fn write(&mut self, letter: &str, text: &str, project: Option<u32>) {
        let new = NewDocument {
            project: project.map(|project| self.projects[&project].clone()),
            title: letter.into(),
            source_kind: SourceKind::Markdown,
            origin: DocumentOrigin::Ordinary,
            markdown: text.into(),
        };
        let id = self.vault.create_document(new).expect("a document").id;
        let open = OpenDocument::open(&self.vault, &id).expect("it opens");
        let editor = Editor::of(&open);
        self.letters
            .insert(letter.into(), Letter { id, open, editor });
        self.scan(letter, true);
    }

    fn detect(&self, text: &str) -> Vec<Detection> {
        let detections = self.finder.iter().flat_map(|(words, category)| {
            text.match_indices(words).map(|(at, words)| Detection {
                range: with_alias(text, at..at + words.len()),
                category: *category,
                score: 1.,
                recognizer: Recognizer::Model,
            })
        });
        detections.collect()
    }

    /// Scans all of a letter, or what still needs it.
    fn scan(&mut self, letter: &str, whole: bool) {
        let open = &self.letters[letter].open;
        let mut next = whole.then(|| open.whole());
        loop {
            let scan = match next.take() {
                Some(scan) => scan,
                None => match self.open(letter).to_scan() {
                    Some(scan) => scan,
                    None => return,
                },
            };
            let found = self.detect(&scan.text);
            let (lists, skip) = (Lists::default(), HashSet::new());
            let open = self.open(letter);
            let read = (open.look()).read(&scan, found, Looked::Through, &lists, &skip);
            assert!(open.take_scan(read.expect("the text it scanned")));
            // Only what it read.
            for part in scan.text.split("\n\n") {
                let part = (letter.to_owned(), part.to_owned());
                self.scanned.insert(part, self.finder.len());
            }
        }
    }

    /// Those of its words that a scan saw wherever they are in a letter now.
    fn found(&self, letter: &str) -> Vec<String> {
        let text = self.letters[letter].open.real_text();
        let seen = |words: &&String| {
            let since = self.finder.iter().position(|(one, _)| one == *words);
            let mut parts = text.split("\n\n").filter(|part| part.contains(*words));
            parts.all(|part| {
                let scanned = (self.scanned).get(&(letter.to_owned(), part.to_owned()));
                scanned.copied() > since
            })
        };
        let taken = self.taken.get(letter).into_iter().flatten();
        taken.filter(seen).cloned().collect()
    }

    fn open(&mut self, letter: &str) -> &mut OpenDocument {
        &mut self.letters.get_mut(letter).expect("a letter").open
    }

    fn act<T>(
        &mut self,
        letter: &str,
        action: impl FnOnce(&mut OpenDocument, &Vault) -> Result<Done<T>, Undone>,
    ) -> Played {
        let Letter { open, editor, .. } = self.letters.get_mut(letter).expect("a letter");
        let done = action(open, &self.vault)?;
        editor.act(open, &done.edits, done.step);
        Ok(())
    }

    /// Every open letter and answer takes what the last step did elsewhere.
    /// The letters that start anew.
    fn follow(&mut self) -> Result<Vec<String>, VaultError> {
        let mut afresh = Vec::new();
        for Letter { open, editor, .. } in self.letters.values_mut() {
            let saved = open.save(&self.vault).map_err(vault_error)?;
            editor.took(open, &saved);
        }
        for (name, Letter { open, editor, .. }) in &mut self.letters {
            let followed = open.follow(&self.vault).map_err(vault_error)?;
            editor.took(open, &followed);
            if followed.afresh {
                afresh.push(name.clone());
            }
        }
        for reply in &mut self.replies {
            reply.follow(&self.vault)?;
        }
        Ok(afresh)
    }

    fn owner(&self, world: &World, letter: &str) -> Owner {
        match world.letters[letter].project {
            Some(project) => Owner::Project(self.projects[&project].clone()),
            None => Owner::Document(self.letters[letter].id.clone()),
        }
    }
}

/// Every other find takes in an alias right beside it, as the model reads
/// "ORG_1Ann Lee" as one name.
fn with_alias(text: &str, found: Range<usize>) -> Range<usize> {
    if found.start % 2 == 1 {
        return found;
    }
    let label = |c: char| c.is_uppercase() || c == '_';
    let (before, after) = (&text[..found.start], &text[found.end..]);
    let name = before.trim_end_matches(char::is_numeric);
    let ahead = match name.len() < before.len() && name.ends_with('_') {
        true => name[name.trim_end_matches(label).len()..].trim_start_matches('_'),
        false => "",
    };
    let number = after.trim_start_matches(label);
    let behind = match after.starts_with('_') || !after[..after.len() - number.len()].ends_with('_')
    {
        true => 0,
        false => after.len() - number.trim_start_matches(char::is_numeric).len(),
    };
    let start = match ahead.is_empty() {
        true => found.start,
        false => name.len() - ahead.len(),
    };
    start..found.end + behind
}

/// What of a find must be asked about: all of it, or what may be a name beside
/// the aliases in it of people who are `gone`.
fn beside_forgotten(words: &str, gone: &[&str]) -> Vec<String> {
    if !gone.iter().any(|alias| words.contains(alias)) {
        return vec![words.into()];
    }
    // What the letters open a sentence with.
    let opens = [
        "Dear", "Give", "Her", "On", "Paid", "See", "Signed", "Then", "We",
    ];
    // An accent of its own is part of its word.
    let outside = |c: char| !c.is_alphanumeric() && !is_combining_mark(c);
    let rest = (gone.iter()).fold(words.to_owned(), |rest, alias| rest.replace(alias, "\n\n"));
    (rest.split("\n\n"))
        .map(|part| part.trim_matches(outside))
        .filter(|part| part.contains(char::is_uppercase) && world::says_more(part))
        .filter(|part| !opens.contains(part))
        .map(str::to_owned)
        .collect()
}

fn vault_error(undone: Undone) -> VaultError {
    match undone.why {
        Why::Vault(error) => error,
        why => panic!("{why:?}"),
    }
}

/// What both did, or that the step is none that the app has.
enum Both {
    Did(Result<(), Refused>, Played),
    Skipped,
}

/// Whether "Same as…" makes no one of the two whom `letter` mentions (#2170,
/// decision 10): the Project knows both by full names, two people fit the lone
/// word of one, or the user kept them apart.
fn stay_two(
    world: &mut World,
    letter: &str,
    one: &Option<Mention>,
    other: &Option<Mention>,
) -> bool {
    let (Some(one), Some(other)) = (one, other) else {
        return false;
    };
    let owner = world.owner(letter);
    if let world::Owner::Letter(_) = owner {
        return false;
    }
    let d = world.letters[letter].d.clone();
    let mut who = |m: &Mention| {
        let number = match &m.is {
            Is::Replaced(number, ..) => Some(*number),
            Is::Asked(asked) => match asked.whose {
                Whose::Known(number) => Some(number),
                Whose::New(_) => None,
            },
            _ => None,
        };
        let here = world.alike(letter, m).into_iter();
        let here = here.filter(|m| matches!(m.is, Is::Asked(_)));
        let mut words: Vec<String> = here.map(|m| m.words).collect();
        world.within(&owner, |project, _| {
            if let Some(number) = number {
                let (all, called) = project.listed(&project.names.group(number));
                words.extend(all.into_iter().take(called));
            }
            let person = number.is_none_or(|number| {
                (project.names.seen(number)).is_some_and(|(.., own)| own == Category::Person)
            });
            // Only a person has a title: a firm's "Dr" is a word of its name.
            let full = |words: &String| {
                let long = |word: &&str| word.chars().filter(|c| c.is_alphanumeric()).count() > 1;
                let own = if person {
                    untitled(words)
                } else {
                    words.clone()
                };
                own.split_whitespace().filter(long).count() > 1
            };
            let full = words.iter().any(full);
            let words: Vec<_> = words.iter().map(String::as_str).collect();
            let lone = person && !full && project.asked_again(&d, &words).contains(&true);
            (number.map(|n| project.names.root(n)), full, lone)
        })
    };
    let ((one, full, lone), (other, other_full, other_lone)) = (who(one), who(other));
    let names = world.names.get(&owner).cloned().unwrap_or_default();
    let mut apart = world.apart.get(&owner).into_iter().flatten();
    let apart = apart.any(|(a, b)| {
        let pair = [Some(names.root(*a)), Some(names.root(*b))];
        pair == [one, other] || pair == [other, one]
    });
    one != other && (full && other_full || lone || other_lone || apart)
}

/// A step in the rules' own world, and the same one in the app.
fn both(world: &mut World, app: &mut App, step: &str) -> Result<Both, String> {
    let (letter, act) = step.split_once(": ").expect("a step");
    let (verb, rest) = act.split_once(' ').unwrap_or((act, ""));
    let (one, other) = rest.split_once('|').unwrap_or((rest, ""));
    // Whatever the app's scan finds goes through its recognizers' door.
    let (verb, one) = match verb {
        "detect" => ("scan", &*one.replace('¦', "|")),
        _ => (verb, one),
    };
    if !world.letters.contains_key(letter) {
        return Ok(Both::Skipped);
    }
    let model = |done: world::Played| match done {
        Ok(()) => Ok(Some(Ok(()))),
        Err(Stop::Refused(why)) => Ok(Some(Err(why))),
        Err(Stop::Missing(_)) => Ok(None),
        Err(Stop::Broken(why)) => Err(why),
    };
    // Steps in the text: the rules' world takes what the app's scan found.
    let was = world.letters[letter].d.clone();
    match verb {
        // The app asks anew before it accepts.
        "look" | "late" => return Ok(Both::Skipped),
        "scan" => {
            let (words, _) = one.split_once('#').unwrap_or((one, ""));
            let words = words.replace("\\n", "\n");
            let real = was.real_text();
            if !world::says_more(&words) || !real.contains(&words) {
                return Ok(Both::Skipped);
            }
            // "7316209.а" may be one number.
            let number = words.bytes().all(|b| b.is_ascii_digit());
            let letter_after = |(at, _): (usize, &str)| {
                let next = real[at + words.len()..].strip_prefix(['-', '/', '.', ':']);
                let run = next.and_then(|next| next.split(|c: char| !c.is_alphanumeric()).next());
                run.is_some_and(|run| run.chars().count() == 1)
            };
            if number && real.match_indices(&words).any(letter_after) {
                return Ok(Both::Skipped);
            }
            let find = (words.clone(), world::category(&words));
            if !app.finder.contains(&find) {
                app.finder.push(find);
            }
            let saw = app.letters[letter].open.text().contains(&words);
            app.scan(letter, true);
            adopt(world, app, letter)?;
            // A word in lower case may stay text beside a name, and so may a
            // role: "LLP` A".
            let at = real.find(&words).unwrap_or_default();
            let roles = &world.letters[letter].d.state.roles;
            let mut capitals = world::capitals(&real, &(at..at + words.len()));
            capitals.retain(|at| !roles.contains(&real[at.clone()].to_lowercase()));
            if capitals.is_empty() && world::named(world::category(&words)) {
                return Ok(Both::Did(Ok(()), Ok(())));
            }
            let held = world.letters.get_mut(letter).expect("a letter");
            // Somebody forgotten's alias is no name, wherever it is copied to.
            let state = &held.d.state;
            let gone = state.places.iter().filter(|place| place.words.is_none());
            let gone: Vec<_> = gone.map(|place| &state.text[place.range.clone()]).collect();
            let mut names = beside_forgotten(&words, &gone);
            names.retain(|name| !world::no_find(name, world::category(&words)));
            // Nor is one that the text says itself.
            names.retain(|name| !world::bare_alias(name));
            // Nor does a scan find what stands behind an alias, which is all
            // that it reads there.
            names.retain(|_| saw);
            held.found.extend(names);
            if let Some(bare) = world.bare(letter) {
                return Err(format!("nobody asks about {bare:?}, which a scan found"));
            }
            // Not a word of a longer find, nor the alias of somebody forgotten.
            let all = world.mentions(letter).into_iter();
            let mut all = all.filter(|m| !matches!(m.is, Is::Gone(..)));
            if all.any(|m| m.words == words) {
                let taken = app.taken.entry(letter.to_owned()).or_default();
                taken.push(words);
            }
            return Ok(Both::Did(Ok(()), Ok(())));
        }
        // The window is closed and the document opened again.
        "again" => {
            let Letter { id, open, editor } = app.letters.get_mut(letter).expect("a letter");
            *open = OpenDocument::open(&app.vault, id).map_err(|e| format!("{e:?}"))?;
            *editor = Editor::of(open);
            let held = world.letters.get_mut(letter).expect("a letter");
            held.d.undo.clear();
            held.d.redo.clear();
            app.scan(letter, false);
            adopt(world, app, letter)?;
            return Ok(Both::Did(Ok(()), Ok(())));
        }
        "over" | "after" | "type" | "twice" | "down" | "double" | "instead" | "undo" | "redo" => {
            let mut now = was.clone();
            let mut twice = Vec::new();
            let played = if matches!(verb, "undo" | "redo") {
                let owner = world.owner(letter);
                let did = world.within(&owner, |project, _| match verb {
                    "undo" => project.undo(&mut now),
                    _ => project.redo(&mut now),
                });
                let Letter { open, editor, .. } = app.letters.get_mut(letter).expect("a letter");
                if editor.travel(open, verb == "undo") != did {
                    return Err(format!("only one has something to {verb}"));
                }
                did
            } else if matches!(verb, "down" | "double" | "instead") {
                let Some((edits, (from, to))) = world::sentence_again(&was, verb, one) else {
                    return Ok(Both::Skipped);
                };
                let news = edits.iter().map(|(range, new)| (range.clone(), &new[..]));
                let news: Vec<_> = news.collect();
                now.step();
                let (owner, copied) = (world.owner(letter), [(from.clone(), to)]);
                (world.within(&owner, |p, _| p.edit_all(&mut now, &news, &copied)))
                    .map_err(|why| format!("{why:?}"))?;
                let Letter { open, editor, .. } = app.letters.get_mut(letter).expect("a letter");
                editor.changed(open, &edits, vec![Copied { from, to }]);
                true
            } else {
                let text = &was.state.text;
                let range = match verb {
                    "type" => text.len()..text.len(),
                    "twice" if other == "above" => 0..0,
                    "twice" => text.len()..text.len(),
                    _ => match text.find(one) {
                        Some(at) if verb == "over" => at..at + one.len(),
                        Some(at) => at + one.len()..at + one.len(),
                        None => return Ok(Both::Skipped),
                    },
                };
                let new = match verb {
                    "type" => format!(" {rest}"),
                    "twice" => {
                        let real = was.real_text();
                        let mut at = 0;
                        let mut parts = Vec::new();
                        for part in real.split("\n\n") {
                            parts.push(at..at + part.len());
                            at += part.len() + 2;
                        }
                        parts.retain(|part| !part.is_empty());
                        let Some(part) = one.parse().ok().and_then(|n: usize| parts.get(n)) else {
                            return Ok(Both::Skipped);
                        };
                        let from = match other {
                            "above" => 0,
                            _ => real.len() + 2,
                        };
                        let asks = |m: &Mention| {
                            let there = part.start <= m.real.start && m.real.end <= part.end;
                            (there && !matches!(m.is, Is::Gone(..))).then(|| {
                                let at = |at| at - part.start + from;
                                (at(m.real.start)..at(m.real.end), m.words.clone())
                            })
                        };
                        twice = world.mentions(letter).iter().filter_map(asks).collect();
                        match other {
                            "above" => format!("{}\n\n", &real[part.clone()]),
                            _ => format!("\n\n{}", &real[part.clone()]),
                        }
                    }
                    _ => other.to_owned(),
                };
                now.step();
                let owner = world.owner(letter);
                (world.within(&owner, |p, _| p.edit(&mut now, range.clone(), &new)))
                    .map_err(|why| format!("{why:?}"))?;
                let Letter { open, editor, .. } = app.letters.get_mut(letter).expect("a letter");
                editor.typed(open, range, &new);
                true
            };
            if !played {
                return Ok(Both::Skipped);
            }
            world.letters.get_mut(letter).expect("a letter").d = now;
            app.scan(letter, false);
            adopt(world, app, letter)?;
            // Words that no scan of it knew are in none of its finds.
            world.letters.get_mut(letter).expect("a letter").found = app.found(letter);
            if let Some(words) = world.bare(letter) {
                return Err(format!("nobody asks about {words:?} after {verb}"));
            }
            let all = world.mentions(letter);
            for (at, words) in twice {
                if !all
                    .iter()
                    .any(|m| m.real.start < at.end && at.start < m.real.end)
                {
                    return Err(format!("nobody asks about {words:?} a second time"));
                }
            }
            return Ok(Both::Did(Ok(()), Ok(())));
        }
        _ => {}
    }
    // Whom the step names, before it.
    let find = |world: &mut World, named: &str| world.mention(letter, named).ok();
    let first = find(world, one);
    let second = find(world, other);
    let placed = |m: &Option<Mention>| matches!(m, Some(m) if matches!(m.is, Is::Replaced(..)));
    let open = |m: &Option<Mention>| matches!(m, Some(m) if matches!(m.is, Is::Replaced(..) | Is::Asked(_)));
    let new = |m: &Option<Mention>| match m {
        Some(Mention {
            is: Is::Asked(asked),
            ..
        }) => matches!(asked.whose, Whose::New(_)),
        _ => false,
    };
    let at = |m: &Option<Mention>| {
        let real = m.as_ref().map_or(0..0, |m| m.real.clone());
        Spot {
            start: real.start,
            end: real.end,
        }
    };
    let choice = |reach| Choice {
        at: at(&first),
        reach,
    };
    // The app has one step where the rules' world has two, or none at all.
    let fits = match verb {
        "replace" | "replace-one" | "keep" | "keep-one" | "not" | "not-one" | "new" | "give" => {
            open(&first)
        }
        "ask" => {
            matches!(&first, Some(m) if matches!(m.is, Is::Replaced(..) | Is::Left(Left::Keep(_))))
        }
        "same" => open(&first) && (placed(&second) || new(&second)),
        "merge" => placed(&first) && (placed(&second) || new(&second)),
        "rename" | "org" => placed(&first),
        "fix" => open(&first),
        "mark" => true,
        _ => true,
    };
    if !fits {
        return Ok(Both::Skipped);
    }
    let marked = match verb {
        "mark" => {
            let (words, nth) = one.split_once('#').unwrap_or((one, "0"));
            let words = words.replace("\\n", "\n");
            let text = was.real_text();
            let mut found = text.match_indices(&words);
            let nth = nth.parse().unwrap_or(0);
            let Some((at, _)) = found.nth(nth).filter(|_| !words.is_empty()) else {
                return Ok(Both::Skipped);
            };
            let range = world::span(&was, at..at + words.len());
            // Only a rule can point into an alias.
            if range.start.inside + range.end.inside > 0 {
                return Ok(Both::Skipped);
            }
            Some((
                range.start.offset..range.end.offset,
                world::category(&words),
            ))
        }
        _ => None,
    };
    let fixed = match (verb, &first) {
        ("fix", Some(first)) => {
            let text = was.real_text();
            let other = other.replace("\\n", "\n");
            (text
                .match_indices(&other)
                .map(|(at, _)| at..at + other.len()))
            .find(|to| to.start < first.real.end && first.real.start < to.end)
        }
        _ => None,
    };
    let number = |world: &mut World, words: &str| world.listed(letter, words).ok();
    let (a, b) = (number(world, one), number(world, other));
    let to = one.parse::<u32>().ok().filter(|project| *project > 0);
    let owner = app.owner(world, letter);
    let home = world.letters[letter].project;
    // "Same as…" combines two names, or gives the one this letter's places.
    let combined = verb == "merge" && placed(&first) && !stay_two(world, letter, &first, &second);
    let here = format!("{letter}: same-all {rest}");
    let played = match verb == "merge" && !combined {
        true => world.step(&here),
        false => world.step(step),
    };
    let Some(rules) = model(played)? else {
        return Ok(Both::Skipped);
    };
    // An answer to a Project's document stays there.
    if verb == "move" && home.is_some() && world.letters[letter].project != home {
        let mut stays = (world.replies.iter())
            .map(|(_, reply)| reply.answers.as_deref() == Some(letter))
            .collect::<Vec<_>>()
            .into_iter();
        app.replies.retain(|_| !stays.next().unwrap_or_default());
        (world.replies).retain(|(_, reply)| reply.answers.as_deref() != Some(letter));
    }
    // Where nothing changed, or only names were combined, the app has no step
    // of Undo.
    let combined = combined && placed(&second);
    if let Some(held) = world.letters.get_mut(letter)
        && (combined || held.d.state == was.state)
    {
        (held.d.undo, held.d.redo) = (was.undo.clone(), was.redo.clone());
    }
    let ways = |verb: &str| match verb {
        "copy" => Way::CopyForAi,
        _ => Way::ByHand,
    };
    let all = Choice {
        at: at(&first),
        reach: Reach::All,
    };
    let this = choice(Reach::This);
    let played = match verb {
        "all" => app.act(letter, |open, vault| open.replace_all(Some(vault), None)),
        "replace" => app.act(letter, |open, vault| open.replace(Some(vault), all)),
        "replace-one" => app.act(letter, |open, vault| open.replace(Some(vault), this)),
        "keep" => app.act(letter, |open, vault| open.leave(Some(vault), all, false)),
        "keep-one" => app.act(letter, |open, vault| open.leave(Some(vault), this, false)),
        "ask" => app.act(letter, |open, vault| open.ask_again(Some(vault), this)),
        "not" => app.act(letter, |open, vault| open.leave(Some(vault), all, true)),
        "not-one" => app.act(letter, |open, vault| open.leave(Some(vault), this, true)),
        "new" => app.act(letter, |open, vault| {
            open.new_alias(Some(vault), this, None)
        }),
        "same" => app.act(letter, |open, vault| {
            open.same_as(Some(vault), &[this], Whom::At(at(&second)), &[])
        }),
        "merge" => app.act(letter, |open, vault| {
            open.same_as(Some(vault), &[all], Whom::At(at(&second)), &[])
        }),
        "give" => app.act(letter, |open, vault| {
            open.same_as(Some(vault), &[this], Whom::Name(b.unwrap_or_default()), &[])
        }),
        "rename" => {
            // The user sees what it does before.
            let says = {
                let open = &mut app.letters.get_mut(letter).expect("a letter").open;
                open.asks();
                open.renamed(&app.vault, all, other)
            };
            let mut does = None;
            let done = app.act(letter, |open, vault| {
                let done = open.rename(Some(vault), all, other);
                does = Some(match &done {
                    Ok(done) => Ok(open.names().alias(done.answer).unwrap_or_default()),
                    Err(undone) => Err(format!("{:?}", undone.why)),
                });
                done
            });
            let says = says.map_err(|why| format!("{why:?}"));
            if does.as_ref().is_some_and(|does| *does != says) {
                return Err(format!("it said {says:?}, and did {does:?}"));
            }
            done
        }
        "org" => app.act(letter, |open, vault| {
            open.set_category(Some(vault), all, Category::Organization)
        }),
        "fix" => {
            let done = app.act(letter, |open, vault| {
                open.fix_words(Some(vault), at(&first), fixed.unwrap_or_default())
            });
            // The rules' world says of the other words that they are asked
            // about.
            if let (Ok(()), Some(first), Some(taken)) = (&done, &first, app.taken.get_mut(letter)) {
                let none = |words: &str| {
                    (words.split_whitespace()).all(|w| world::no_name(w, &was.state.roles))
                };
                taken.retain(|words| !first.words.contains(words.as_str()) || !none(words));
            }
            // What a scan found beside it on its own is asked about: only the
            // app keeps that.
            let (here, there) = (&world.letters[letter].d.state, app.open(letter).state());
            if done.is_ok() && here.finds.iter().all(|find| there.finds.contains(find)) {
                adopt(world, app, letter)?;
            }
            done
        }
        "mark" => app.act(letter, |open, vault| {
            let (range, category) = marked.unwrap_or((0..0, Category::Other));
            open.point(Some(vault), range, category)
        }),
        "add" => app.act(letter, |open, vault| {
            open.act_on_names(vault, |p| p.add_name(world::category(one), one))
        }),
        "list-merge" => app.act(letter, |open, vault| {
            let (a, b) = (a.unwrap_or_default(), b.unwrap_or_default());
            open.act_on_names(vault, |p| p.combine(a, b))
        }),
        "unmerge" => app.act(letter, |open, vault| {
            open.act_on_names(vault, |p| p.separate(a.unwrap_or_default()))
        }),
        "apart" => {
            app.follow().map_err(|e| format!("{e:?}"))?;
            let (a, b) = (a.unwrap_or_default(), b.unwrap_or_default());
            (app.vault.update_project(owner.id(), |project| {
                project.dismiss(a, b);
            }))
            .map(drop)
            .map_err(|error| Why::from(error).into())
        }
        "forget" => {
            app.follow().map_err(|e| format!("{e:?}"))?;
            (app.vault.forget(&owner, a.unwrap_or_default(), None))
                .map(drop)
                .map_err(|error| Why::from(error).into())
        }
        "move" => {
            app.follow().map_err(|e| format!("{e:?}"))?;
            let to = to.map(|project| app.projects[&project].clone());
            let Letter { open, editor, .. } = app.letters.get_mut(letter).expect("a letter");
            let filed = open.file(&app.vault, to.as_deref());
            filed.map(|filed| editor.act(open, &filed.edits, false))
        }
        "copy" | "hand" => {
            let left = app.open(letter).ready().is_ok() || verb == "hand";
            let Letter { id, open, editor } = app.letters.get_mut(letter).expect("a letter");
            let out = open.let_out(&app.vault, &ways(verb), None);
            if out.is_ok() != left {
                return Err(format!("ready is {left}, and it left: {out:?}"));
            }
            match out {
                Ok(left) => {
                    editor.act(open, &left.edits, false);
                    let text = left.answer;
                    let from = SharedFrom::Document(id.clone());
                    let reply = app.vault.receive_reply(&from, "R".into(), None, &text);
                    let (reply, known) = reply.map_err(|e| format!("{e:?}"))?;
                    app.replies.push(OpenReply::opened(&reply, known));
                    let reply = world.receive(letter, &text, |_| true);
                    world.save(letter, reply);
                    Ok(())
                }
                Err(undone) => Err(undone),
            }
        }
        "save" => {
            let from = SharedFrom::Document(app.letters[letter].id.clone());
            let reply = app.vault.receive_reply(&from, "R".into(), None, rest);
            let (reply, known) = reply.map_err(|e| format!("{e:?}"))?;
            app.replies.push(OpenReply::opened(&reply, known));
            Ok(())
        }
        "tell" => {
            let mine = |(_, reply): &(_, Reply)| reply.answers.as_deref() == Some(letter);
            let last = world.replies.iter().rposition(mine).unwrap_or_default();
            let reply = &mut app.replies[last];
            // Where the rules told it: it may stand inside another's alias, as
            // in "CONTACT_PERSON_1", or beside a "_".
            let names = &world.replies[last].1.state.names;
            let mut all = reply
                .text()
                .match_indices(one)
                .map(|(at, _)| at..at + one.len());
            let at = all.find(|at| names.iter().any(|read| read.at == *at));
            let told = reply.tell(&app.vault, at.unwrap_or_default(), b.unwrap_or_default());
            told.map_err(|error| Why::from(error).into())
        }
        _ => return Err(format!("{verb} is no step of the app")),
    };
    Ok(Both::Did(rules, played))
}

/// The app's `state` as the rules' world would have it: a Project by its number
/// there. An id that is none of the app's Projects stays, and is like nothing.
fn in_world(projects: &BTreeMap<u32, String>, state: &State) -> State {
    let mut state = state.clone();
    let left = state.left.iter_mut().filter_map(|l| l.said_in.as_mut());
    let wide = state.wide.iter_mut().filter_map(|w| w.said_in.as_mut());
    for said in left.chain(wide) {
        if let Some((number, _)) = projects.iter().find(|(_, id)| *id == said) {
            *said = number.to_string();
        }
    }
    state
}

/// The rules' world takes the finds of the app, where all else is the same.
fn adopt(world: &mut World, app: &mut App, letter: &str) -> Result<(), String> {
    let there = app.open(letter).state().clone();
    let there = in_world(&app.projects, &there);
    let here = &mut world.letters.get_mut(letter).expect("a letter").d.state;
    let bare = |state: &State| State {
        finds: Vec::new(),
        needs_scan: false,
        roles: Vec::new(),
        ..state.clone()
    };
    if bare(here) != bare(&there) {
        return Err(format!("{here:?}\n    is not the app's\n    {there:?}"));
    }
    *here = there;
    Ok(())
}

/// One step in both, and what must be the same after it.
fn play(world: &mut World, app: &mut App, step: &str) -> Result<(), String> {
    let before = world.clone();
    match both(world, app, step)? {
        Both::Skipped => {
            *world = before;
            return Ok(());
        }
        Both::Did(Err(why), Err(undone)) if matches!(&undone.why, Why::Refused(other) if *other == why) =>
        {
            *world = before;
        }
        Both::Did(Ok(()), Ok(())) => {}
        Both::Did(rules, app) => return Err(format!("the rules: {rules:?}, the app: {app:?}")),
    }
    for letter in app
        .follow()
        .map_err(|e| format!("it can't follow: {e:?}"))?
    {
        let d = &mut world.letters.get_mut(&letter).expect("a letter").d;
        d.undo.clear();
        d.redo.clear();
    }
    world.refresh();
    let ids: Vec<_> = (app.letters.iter())
        .map(|(name, letter)| (name.clone(), letter.id.clone()))
        .collect();
    for letter in app.letters.keys().cloned().collect::<Vec<_>>() {
        let asks = world.proposals(&letter);
        let state = world.letters[&letter].d.state.clone();
        let names = world.names.get(&world.owner(&letter)).cloned();
        let names = names.unwrap_or_default();
        let Letter { id, open, editor } = app.letters.get_mut(&letter).expect("a letter");
        let there = in_world(&app.projects, open.state());
        if there != state {
            return Err(format!("{letter} has {state:?}\n    the app {there:?}"));
        }
        if editor.text != state.text {
            return Err(format!("the editor shows {:?}", editor.text));
        }
        let (names, there) = (format!("{names:?}"), format!("{:?}", open.names()));
        // They say which letter went away, by its id.
        let there = (ids.iter()).fold(there, |there, (name, id)| there.replace(id, name));
        if names != there {
            return Err(format!("{letter} knows {names}\n    the app {there}"));
        }
        if open.asks() != asks {
            return Err(format!("{asks:?}\n    the app asks {:?}", open.asks()));
        }
        let mut again = OpenDocument::open(&app.vault, id).map_err(|e| format!("{e:?}"))?;
        if again.state() != open.state() || again.asks() != open.asks() {
            return Err(format!("{letter} opens again as {:?}", again.state()));
        }
        // Back and forth over what was just decided.
        let decided = ["fix ", "not ", "keep ", "replace ", "all"];
        let act = step
            .strip_prefix(&format!("{letter}: "))
            .unwrap_or_default();
        if decided.iter().any(|verb| act.starts_with(verb)) && editor.travel(open, true) {
            editor.travel(open, false);
            let now = in_world(&app.projects, open.state());
            if now != state || open.asks() != asks {
                let there = (open.asks().to_vec(), now);
                return Err(format!("Redo makes {state:?} {asks:?}\n    into {there:?}"));
            }
        }
        let places: Vec<_> = open.mentions().iter().map(|one| one.at).collect();
        if !places.is_sorted() {
            return Err(format!("{letter} has its mentions at {places:?}"));
        }
        // What is asked about is not kept as well.
        if let Some(two) = places.windows(2).find(|two| two[0] == two[1]) {
            return Err(format!("{letter} has two mentions at {:?}", two[0]));
        }
    }
    for at in 0..app.replies.len() {
        let (here, there) = (world.shown(at), app.replies[at].shown());
        if here != there {
            return Err(format!("an answer reads {here:?}, in the app {there:?}"));
        }
    }
    Ok(())
}

/// Steps that write a value right beside an alias of a letter, and find it.
fn typed_beside(world: &World, letter: &str, dice: &mut search::Dice) -> Vec<String> {
    let state = &world.letters[letter].d.state;
    if state.places.is_empty() {
        return Vec::new();
    }
    let alias = &state.places[dice.below(state.places.len())].range;
    let (behind, value) = [
        (true, "Rob Hart"),
        (true, "ann.lee@x.invalid"),
        (false, "Rob Hart"),
        (false, "7316209"),
    ][dice.below(4)];
    // What the value is written after: the alias, or the word before it.
    let start = state.text[..alias.start].rfind([' ', '\n']);
    let word = match behind {
        true => &state.text[alias.clone()],
        false => &state.text[start.map_or(0, |at| at + 1)..alias.start],
    };
    let blank = start.map_or("", |at| &state.text[at..=at]);
    let after = match (behind, word) {
        (false, "") if blank == " " => {
            let before = state.text[..alias.start - 1].rfind([' ', '\n']);
            &state.text[before.map_or(0, |at| at + 1)..alias.start]
        }
        _ => word,
    };
    // There it would be part of an address, or of another number.
    let joined = |c: char| c.is_numeric() || "-/.:_\\@".contains(c);
    if value == "7316209" && after.trim_end().ends_with(joined) {
        return Vec::new();
    }
    if after.trim().is_empty() || after.contains(['|', '#', '\n']) {
        return Vec::new();
    }
    vec![
        format!("{letter}: after {after}|{value}"),
        format!("{letter}: scan {value}"),
    ]
}

fn walk(seed: u64) -> Result<(), String> {
    let mut dice = search::Dice(seed);
    let (mut world, mut app) = (World::default(), App::new());
    let mut steps = Vec::new();
    for name in ["A", "B", "C"].iter().take(1 + dice.below(3)) {
        let (project, text) = (dice.below(3), search::letter(&mut dice));
        steps.push(format!("{name}@{project}: doc {text}"));
        let project = u32::try_from(project).ok().filter(|project| *project > 0);
        let text = text.replace("\\n", "\n");
        world.doc(name, &text, project);
        app.write(name, &text, project);
        adopt(&mut world, &mut app, name)?;
    }
    // Steps that follow each other: after an answer for all, the user may go
    // back several steps, also over what they typed before the scan.
    let mut next: VecDeque<String> = VecDeque::new();
    for _ in 0..6 + dice.below(18) {
        let random = dice.below(12);
        let step = match next.pop_front() {
            Some(step) => step,
            None if random == 0 => {
                let letters: Vec<_> = world.letters.keys().collect();
                let letter = letters[dice.below(letters.len())];
                let to = ["above", "below"][dice.below(2)];
                format!("{letter}: twice {}|{to}", dice.below(3))
            }
            None => search::step(&mut world, &mut dice),
        };
        let (letter, act) = step.split_once(": ").expect("a step");
        let (verb, one) = act.split_once(' ').unwrap_or((act, ""));
        let undo = std::iter::repeat_n(format!("{letter}: undo"), dice.below(5));
        match verb {
            "not" | "keep" | "all" if next.is_empty() => {
                // The name once more, found by a scan after some typing.
                let words = one.split('#').next().unwrap_or(one);
                if dice.below(2) == 0 && !words.is_empty() {
                    next.push_back(format!("{letter}: type {words} called."));
                    next.push_back(format!("{letter}: after .|x"));
                    next.push_back(format!("{letter}: scan {one}"));
                }
                next.extend(undo);
            }
            "scan" if next.is_empty() && dice.below(3) == 0 => {
                let answer = ["not", "keep", "replace"][dice.below(3)];
                let typed = format!("{letter}: type so.");
                next.extend([typed, step.clone(), format!("{letter}: {answer} {one}")]);
                next.extend(undo);
            }
            // Corrected once more, to its first or its last word.
            "fix" if next.is_empty() && dice.below(2) == 0 => {
                let (_, now) = one.split_once('|').unwrap_or_default();
                let mut words = now.split(' ');
                let to = [words.next(), words.next_back()][dice.below(2)];
                if let Some(to) = to.filter(|to| *to != now) {
                    if dice.below(2) == 0 {
                        next.push_back(format!("{letter}: all"));
                    }
                    next.push_back(format!("{letter}: again"));
                    next.push_back(format!("{letter}: fix {now}|{to}"));
                    next.extend(undo);
                }
            }
            _ => {}
        }
        steps.push(step.clone());
        let played = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            play(&mut world, &mut app, &step)
        }));
        played
            .unwrap_or_else(|_| Err("it panicked".into()))
            .map_err(|why| format!("{seed}: {why}\n    {}", steps.join(" / ")))?;
        if next.is_empty() && dice.below(4) == 0 {
            next.extend(typed_beside(&world, letter, &mut dice));
        }
    }
    Ok(())
}

#[test]
fn the_app_does_what_the_rules_say() {
    mdoc_vault::skip_disk_sync();
    let number = |name: &str, or: u64| {
        let set = std::env::var(name).ok();
        set.and_then(|set| set.parse().ok()).unwrap_or(or)
    };
    let from = number("MDOC_WALK_SEED", 0);
    let next = AtomicU64::new(from);
    let to = from + number("MDOC_WALK_COUNT", 60);
    let play = || {
        let seeds = std::iter::from_fn(|| Some(next.fetch_add(1, Ordering::Relaxed)));
        let seeds = seeds.take_while(|seed| *seed < to);
        let played = |seed| {
            let played = std::panic::catch_unwind(|| walk(seed));
            played.unwrap_or_else(|_| Err(format!("{seed}: it panicked at its start")))
        };
        let broken = seeds.filter_map(|seed| played(seed).err());
        broken.collect::<Vec<_>>()
    };
    let broken: Vec<String> = std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..4).map(|_| scope.spawn(play)).collect();
        let ended = jobs.into_iter().map(|job| job.join().expect("a walk"));
        ended.flatten().collect()
    });
    let some = &broken[..broken.len().min(12)];
    assert!(
        broken.is_empty(),
        "{} broken\n{}",
        broken.len(),
        some.join("\n")
    );
}
