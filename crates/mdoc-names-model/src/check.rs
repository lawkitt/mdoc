//! The checks, run after every step of a sequence on any core, and the
//! comparison of a core with the reference model step by step.
//!
//! What is right is known from outside the core: each document's text is
//! a row of occurrences the test wrote, so an occurrence restores to what
//! was written there or, once its name is forgotten, to nothing.
use crate::core::{
    At, Category, DocId, NameView, NamesCore, Occurrence, Outcome, PlaceId, PlaceKind, Refusal,
    ReplyId, Restored,
};
use crate::generate::{Kind, Op, text};
use crate::model::Model;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    ops::Range,
    time::Instant,
};

/// One step read against the state it met.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    NewProject(PlaceId),
    AddDocument {
        doc: DocId,
        place: PlaceId,
        new_unfiled: bool,
        text: Vec<Occurrence>,
    },
    DeleteDocument(DocId),
    Name {
        doc: DocId,
        slots: Vec<usize>,
    },
    AddWording {
        doc: DocId,
        slots: Vec<usize>,
        to: At,
    },
    Rename {
        name: At,
        alias: String,
    },
    Merge {
        name: At,
        into: At,
    },
    Unmerge(At),
    Forget(At),
    NewAlias {
        doc: DocId,
        slots: Vec<usize>,
    },
    Move {
        doc: DocId,
        to: PlaceId,
        new_unfiled: bool,
    },
    Undo(DocId),
    Redo(DocId),
    Reply {
        reply: ReplyId,
        doc: DocId,
        slots: Vec<usize>,
    },
    SetCategory {
        name: At,
        category: Category,
    },
    /// A reply's later edit: it now quotes `slots` of its document.
    EditReply {
        reply: ReplyId,
        doc: DocId,
        slots: Vec<usize>,
    },
}

impl Action {
    pub fn name(&self) -> &'static str {
        match self {
            Action::NewProject(_) => "new Project",
            Action::AddDocument { .. } => "add document",
            Action::DeleteDocument(_) => "delete document",
            Action::Name { .. } => "name a wording",
            Action::AddWording { .. } => "add a wording",
            Action::Rename { .. } => "rename",
            Action::Merge { .. } => "merge",
            Action::Unmerge(_) => "unmerge",
            Action::Forget(_) => "forget",
            Action::NewAlias { .. } => "new alias",
            Action::Move { .. } => "move",
            Action::Undo(_) => "undo",
            Action::Redo(_) => "redo",
            Action::Reply { .. } => "reply",
            Action::SetCategory { .. } => "set category",
            Action::EditReply { .. } => "edit reply",
        }
    }
}

/// A rule broken at a step.
#[derive(Clone, Debug)]
pub struct Failure {
    pub step: usize,
    pub rule: &'static str,
    pub detail: String,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "step {}: {}: {}", self.step, self.rule, self.detail)
    }
}

/// The core's state a step may change, to check a refusal changed nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Snapshot<N> {
    names: BTreeMap<PlaceId, Vec<NameView<N>>>,
    refs: BTreeMap<DocId, (PlaceId, Vec<Option<N>>)>,
}

/// What a document shows and gives back, to compare a move and its Undo.
type Shown = (Vec<Option<String>>, Vec<Restored>);

/// What two cores are compared on after each step. A reply token is
/// compared by the group it restores from (the occurrences that refer to
/// it and its wordings), not by the one wording a core picks (Decision 4
/// leaves that to the spec); the checks hold that wording to the group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    pub places: BTreeMap<DocId, PlaceId>,
    pub restored: BTreeMap<(DocId, usize), Restored>,
    pub replies: BTreeMap<ReplyId, Vec<Option<Group>>>,
    pub shown: BTreeMap<(DocId, usize), Option<String>>,
    /// For each marked occurrence, the own alias of the name it refers to,
    /// which no other name of its table holds (Decision 27).
    pub own_alias: BTreeMap<(DocId, usize), String>,
}

/// A group of names as two cores can compare it: the occurrences that refer
/// to it, and its wordings.
pub type Group = (BTreeSet<(DocId, usize)>, BTreeSet<String>);

/// What refers to a name: an occurrence, or a token of a reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Bound {
    Occurrence(DocId, usize),
    Token(ReplyId, usize),
}

/// A reply's place and the name each token is bound to.
type Binding<N> = (PlaceId, Vec<Option<N>>);

/// Drives one core through actions and checks the rules after each.
pub struct Harness<C: NamesCore> {
    pub core: C,
    places: Vec<(PlaceId, PlaceKind)>,
    /// Each Unfiled place's document: its table goes when that document is
    /// deleted (Decision 66), and the place with it.
    unfiled: BTreeMap<PlaceId, DocId>,
    /// The live rows of the Unfiled tables a delete just took away: each
    /// must answer nothing (Decision 66).
    /// With each, an alias no name of its table holds or held.
    gone_rows: Vec<(At, String)>,
    docs: BTreeMap<DocId, Vec<Occurrence>>,
    replies: BTreeMap<ReplyId, DocId>,
    next_handle: u32,
    /// Every alias seen in a place, and whom it named (Decision 27).
    seen: BTreeMap<(PlaceId, String), C::Name>,
    /// Occurrences and reply tokens of forgotten names (Decision 26).
    forgotten_slots: BTreeSet<(DocId, usize)>,
    forgotten_tokens: BTreeSet<(ReplyId, usize)>,
    /// A move just made: its document, where it was and what it showed.
    before_move: Option<(DocId, PlaceId, Shown)>,
    /// Each reply's place and bound names when last checked.
    bindings: BTreeMap<ReplyId, Binding<C::Name>>,
    /// The aliases each reply's tokens were written with.
    reply_aliases: BTreeMap<ReplyId, Vec<String>>,
    /// Whether the core numbers aliases as the model does. When it does
    /// not, no step points at a row by alias or renames to another name's
    /// alias, which mean other names in each core.
    pub same_aliases: bool,
    /// Actions applied, and refused, by name.
    pub counts: BTreeMap<(&'static str, bool), usize>,
}

/// The root of `id`'s group in a table's views.
fn root<N: Copy + Eq>(views: &[NameView<N>], id: N) -> N {
    let mut at = id;
    for _ in 0..=views.len() {
        match views
            .iter()
            .find(|view| view.id == at)
            .and_then(|view| view.link)
        {
            Some(next) => at = next,
            None => return at,
        }
    }
    at
}

/// Whether `id`'s links in a table's views pass through `through`, `id`
/// itself included.
fn passes<N: Copy + Eq>(views: &[NameView<N>], id: N, through: N) -> bool {
    let mut at = id;
    for _ in 0..=views.len() {
        if at == through {
            return true;
        }
        match views
            .iter()
            .find(|view| view.id == at)
            .and_then(|view| view.link)
        {
            Some(next) => at = next,
            None => return false,
        }
    }
    false
}

fn fail<T>(step: usize, rule: &'static str, detail: String) -> Result<T, Failure> {
    Err(Failure { step, rule, detail })
}

impl<C: NamesCore> Harness<C> {
    pub fn new(core: C) -> Self {
        Harness {
            core,
            places: Vec::new(),
            unfiled: BTreeMap::new(),
            gone_rows: Vec::new(),
            docs: BTreeMap::new(),
            replies: BTreeMap::new(),
            next_handle: 1,
            seen: BTreeMap::new(),
            forgotten_slots: BTreeSet::new(),
            forgotten_tokens: BTreeSet::new(),
            before_move: None,
            bindings: BTreeMap::new(),
            reply_aliases: BTreeMap::new(),
            same_aliases: true,
            counts: BTreeMap::new(),
        }
    }

    fn docs_list(&self) -> Vec<DocId> {
        self.docs.keys().copied().collect()
    }

    fn pick<T: Clone>(items: &[T], n: u32) -> Option<T> {
        (!items.is_empty()).then(|| items[n as usize % items.len()].clone())
    }

    /// One time in four, a step points at a row of the names list rather
    /// than at an occurrence.
    fn wants_row(&self, n: u32) -> bool {
        self.same_aliases && (n >> 12).is_multiple_of(4)
    }

    /// The live names' rows, in every place or in one; `linked` keeps those
    /// merged into another.
    fn rows(&self, place: Option<PlaceId>, linked: bool) -> Vec<At> {
        let places = self.places.iter().map(|(place, _)| *place);
        let places = places.filter(|p| place.is_none_or(|place| place == *p));
        places
            .flat_map(|place| {
                let views = self.core.names(place);
                let rows = views
                    .into_iter()
                    .filter(|view| !view.forgotten && (!linked || view.link.is_some()));
                rows.map(move |view| At::Row {
                    place,
                    alias: view.alias,
                })
                .collect::<Vec<_>>()
            })
            .collect()
    }

    /// The place and the name `at` points at, read from the core.
    fn target(&self, at: &At) -> Option<(PlaceId, C::Name)> {
        match at {
            At::Occurrence { doc, slot } => {
                Some((self.core.place_of(*doc), self.core.reference(*doc, *slot)?))
            }
            At::Row { place, alias } => {
                let views = self.core.names(*place);
                views
                    .iter()
                    .find(|view| view.alias == *alias)
                    .map(|view| (*place, view.id))
            }
        }
    }

    /// A row or an occurrence, in every place or in one.
    fn targets(&self, place: Option<PlaceId>, row: bool) -> Vec<At> {
        if row {
            self.rows(place, false)
        } else {
            self.marked_in(place)
        }
    }

    fn marked(&self, doc: DocId) -> Vec<usize> {
        (0..self.docs[&doc].len())
            .filter(|slot| self.core.reference(doc, *slot).is_some())
            .collect()
    }

    /// Marked occurrences in every document, or in one place.
    fn marked_in(&self, place: Option<PlaceId>) -> Vec<At> {
        let docs = self
            .docs_list()
            .into_iter()
            .filter(|doc| place.is_none_or(|p| self.core.place_of(*doc) == p));
        docs.flat_map(|doc| {
            self.marked(doc)
                .into_iter()
                .map(move |slot| At::Occurrence { doc, slot })
        })
        .collect()
    }

    /// The unmarked occurrences of the `n`-th unmarked wording, maybe only
    /// some of them.
    fn unmarked_wording(&self, doc: DocId, n: u32, some: u32) -> Option<Vec<usize>> {
        let text = &self.docs[&doc];
        let unmarked: Vec<usize> = (0..text.len())
            .filter(|slot| self.core.reference(doc, *slot).is_none())
            .collect();
        let mut wordings: Vec<&Occurrence> = Vec::new();
        for slot in &unmarked {
            if !wordings.contains(&&text[*slot]) {
                wordings.push(&text[*slot]);
            }
        }
        let wording: &Occurrence = Self::pick(&wordings, n)?;
        let mut slots: Vec<usize> = unmarked
            .into_iter()
            .filter(|slot| text[*slot] == *wording)
            .collect();
        if some.is_multiple_of(3) && slots.len() > 1 {
            slots.truncate(1 + (some as usize / 3) % (slots.len() - 1));
        }
        Some(slots)
    }

    fn handle(&mut self) -> u32 {
        self.next_handle += 1;
        self.next_handle - 1
    }

    /// The action `step` means in the current state, if any.
    pub fn resolve(&mut self, step: &Op) -> Option<Action> {
        let docs = self.docs_list();
        let projects: Vec<PlaceId> = self
            .places
            .iter()
            .filter(|(_, kind)| *kind == PlaceKind::Project)
            .map(|(place, _)| *place)
            .collect();
        let doc = Self::pick(&docs, step.a);
        let action = match step.kind {
            Kind::NewProject => Action::NewProject(PlaceId(self.handle())),
            Kind::AddDocument => {
                let choice = step.a as usize % (projects.len() + 1);
                let (place, new_unfiled) = match projects.get(choice) {
                    Some(place) => (*place, false),
                    None => (PlaceId(self.handle()), true),
                };
                Action::AddDocument {
                    doc: DocId(self.handle()),
                    place,
                    new_unfiled,
                    text: text(step.b),
                }
            }
            Kind::DeleteDocument => Action::DeleteDocument(doc?),
            Kind::Name => {
                let doc = doc?;
                Action::Name {
                    doc,
                    slots: self.unmarked_wording(doc, step.b, step.c)?,
                }
            }
            Kind::AddWording => {
                let doc = doc?;
                let slots = self.unmarked_wording(doc, step.b, 1)?;
                let place = Some(self.core.place_of(doc));
                let to = Self::pick(&self.targets(place, self.wants_row(step.b)), step.c)?;
                Action::AddWording { doc, slots, to }
            }
            Kind::Rename => {
                let name = Self::pick(&self.targets(None, self.wants_row(step.a)), step.a)?;
                let alias = self.alias_choice(&name, step.b, step.c);
                Action::Rename { name, alias }
            }
            Kind::Merge => {
                let name = Self::pick(&self.targets(None, self.wants_row(step.a)), step.a)?;
                let place = Some(self.target(&name)?.0);
                let into = Self::pick(&self.targets(place, self.wants_row(step.b)), step.b)?;
                Action::Merge { name, into }
            }
            Kind::Unmerge => {
                let linked: Vec<At> = if self.wants_row(step.a) {
                    self.rows(None, true)
                } else {
                    (self.marked_in(None).into_iter())
                        .filter(|at| {
                            let Some((place, id)) = self.target(at) else {
                                return false;
                            };
                            let views = self.core.names(place);
                            views
                                .iter()
                                .any(|view| view.id == id && view.link.is_some())
                        })
                        .collect()
                };
                Action::Unmerge(Self::pick(&linked, step.a)?)
            }
            Kind::Forget => Action::Forget(Self::pick(
                &self.targets(None, self.wants_row(step.a)),
                step.a,
            )?),
            Kind::NewAlias => {
                let doc = doc?;
                let marked = self.marked(doc);
                let mut names: Vec<C::Name> = Vec::new();
                for slot in &marked {
                    let id = self.core.reference(doc, *slot).expect("marked");
                    if !names.contains(&id) {
                        names.push(id);
                    }
                }
                let name = Self::pick(&names, step.b)?;
                let mut slots: Vec<usize> = marked
                    .into_iter()
                    .filter(|slot| self.core.reference(doc, *slot) == Some(name))
                    .collect();
                slots.truncate(1 + step.c as usize % slots.len());
                Action::NewAlias { doc, slots }
            }
            Kind::MoveToProject => {
                let doc = doc?;
                let here = self.core.place_of(doc);
                let others: Vec<PlaceId> = projects
                    .into_iter()
                    .filter(|place| *place != here)
                    .collect();
                Action::Move {
                    doc,
                    to: Self::pick(&others, step.b)?,
                    new_unfiled: false,
                }
            }
            Kind::MoveToUnfiled => Action::Move {
                doc: doc?,
                to: PlaceId(self.handle()),
                new_unfiled: true,
            },
            Kind::Undo => Action::Undo(doc?),
            Kind::Redo => Action::Redo(doc?),
            Kind::Reply => {
                let doc = doc?;
                let marked = self.marked(doc);
                let mut slots: Vec<usize> = (marked.iter().enumerate())
                    .filter(|(i, _)| step.b >> (i % 16) & 1 == 1)
                    .map(|(_, s)| *s)
                    .collect();
                if slots.is_empty() {
                    slots.push(*marked.first()?);
                }
                Action::Reply {
                    reply: ReplyId(self.handle()),
                    doc,
                    slots,
                }
            }
            Kind::SetCategory => Action::SetCategory {
                name: Self::pick(&self.targets(None, self.wants_row(step.a)), step.a)?,
                category: if step.b.is_multiple_of(2) {
                    Category::Person
                } else {
                    Category::Organization
                },
            },
            Kind::EditReply => {
                let replies: Vec<(ReplyId, DocId)> =
                    self.replies.iter().map(|(r, d)| (*r, *d)).collect();
                let (reply, doc) = Self::pick(&replies, step.a)?;
                let marked = self.marked(doc);
                let mut slots: Vec<usize> = (marked.iter().enumerate())
                    .filter(|(i, _)| step.b >> (i % 16) & 1 == 1)
                    .map(|(_, s)| *s)
                    .collect();
                // One edit in four that quotes nothing stays empty: a reply
                // edited to plain text keeps its id.
                if slots.is_empty() && !step.c.is_multiple_of(4) {
                    slots.push(*marked.first()?);
                }
                Action::EditReply { reply, doc, slots }
            }
        };
        Some(action)
    }

    /// A custom alias that is free, the name's own earlier one, another
    /// name's current or earlier one, a number the Project may give later,
    /// or another category's.
    fn alias_choice(&self, at: &At, b: u32, c: u32) -> String {
        let (place, name) = self.target(at).expect("a name");
        let views = self.core.names(place);
        let id = root(&views, name);
        let own = views.iter().find(|view| view.id == id).expect("a name");
        let others: Vec<&NameView<C::Name>> = views.iter().filter(|view| view.id != id).collect();
        let current: Vec<String> = others.iter().map(|view| view.alias.clone()).collect();
        let earlier: Vec<String> = (others.iter())
            .flat_map(|view| {
                view.aliases
                    .iter()
                    .filter(|alias| **alias != view.alias)
                    .cloned()
            })
            .collect();
        let other_category: Vec<String> = (others.iter())
            .filter(|view| view.category != own.category)
            .map(|view| view.alias.clone())
            .collect();
        let pick = |list: &[String]| {
            Self::pick(&(0..list.len()).collect::<Vec<_>>(), b).map(|i| list[i].clone())
        };
        if !self.same_aliases {
            return ["WITNESS", "CLIENT", "SELLER"][c as usize % 3].to_owned();
        }
        let choice = match c % 7 {
            0 => None,
            1 => Some("CLIENT".to_owned()),
            2 => own
                .aliases
                .iter()
                .find(|alias| **alias != own.alias)
                .cloned(),
            3 => pick(&current),
            4 => pick(&earlier),
            5 => Some(format!("{}_{}", own.category.prefix(), 1 + b % 9)),
            _ => pick(&other_category),
        };
        choice.unwrap_or_else(|| "WITNESS".to_owned())
    }

    fn snapshot(&self) -> Snapshot<C::Name> {
        let names = self
            .places
            .iter()
            .map(|(place, _)| (*place, self.core.names(*place)))
            .collect();
        let refs = (self.docs.iter())
            .map(|(doc, text)| {
                let refs = (0..text.len())
                    .map(|slot| self.core.reference(*doc, slot))
                    .collect();
                (*doc, (self.core.place_of(*doc), refs))
            })
            .collect();
        Snapshot { names, refs }
    }

    fn shown(&self, doc: DocId) -> Shown {
        let len = self.docs[&doc].len();
        let aliases = (0..len)
            .map(|slot| self.core.shown_alias(doc, slot))
            .collect();
        let restored = (0..len).map(|slot| self.core.restore(doc, slot)).collect();
        (aliases, restored)
    }

    /// Every marked occurrence and bound reply token, with the place and
    /// the name it refers to.
    fn bound(&self) -> BTreeMap<Bound, (PlaceId, C::Name)> {
        let mut bound = BTreeMap::new();
        for (doc, text) in &self.docs {
            let place = self.core.place_of(*doc);
            for slot in 0..text.len() {
                if let Some(id) = self.core.reference(*doc, slot) {
                    bound.insert(Bound::Occurrence(*doc, slot), (place, id));
                }
            }
        }
        for (reply, doc) in &self.replies {
            let place = self.core.place_of(*doc);
            for (token, id) in self.core.reply_names(*reply).into_iter().enumerate() {
                if let Some(id) = id {
                    bound.insert(Bound::Token(*reply, token), (place, id));
                }
            }
        }
        bound
    }

    pub fn observe(&self) -> Observation {
        let mut observation = Observation {
            places: BTreeMap::new(),
            restored: BTreeMap::new(),
            replies: BTreeMap::new(),
            shown: BTreeMap::new(),
            own_alias: BTreeMap::new(),
        };
        let mut tables: BTreeMap<PlaceId, Vec<NameView<C::Name>>> = BTreeMap::new();
        for (doc, text) in &self.docs {
            observation.places.insert(*doc, self.core.place_of(*doc));
            for slot in 0..text.len() {
                observation
                    .restored
                    .insert((*doc, slot), self.core.restore(*doc, slot));
                observation
                    .shown
                    .insert((*doc, slot), self.core.shown_alias(*doc, slot));
                if let Some(id) = self.core.reference(*doc, slot) {
                    let place = self.core.place_of(*doc);
                    let views = (tables.entry(place)).or_insert_with(|| self.core.names(place));
                    if let Some(view) = views.iter().find(|view| view.id == id) {
                        observation
                            .own_alias
                            .insert((*doc, slot), view.alias.clone());
                    }
                }
            }
        }
        for (reply, doc) in &self.replies {
            let place = self.core.place_of(*doc);
            let views = self.core.names(place);
            let occurrences: Vec<((DocId, usize), C::Name)> = (self.docs.iter())
                .filter(|(doc, _)| self.core.place_of(**doc) == place)
                .flat_map(|(doc, text)| {
                    (0..text.len()).filter_map(move |slot| {
                        Some(((*doc, slot), self.core.reference(*doc, slot)?))
                    })
                })
                .collect();
            let bound = self.core.reply_names(*reply);
            let tokens = (self.core.restore_reply(*reply).into_iter().enumerate())
                .map(|(token, restored)| {
                    let id = bound.get(token).copied().flatten()?;
                    let group = views
                        .iter()
                        .filter(|view| root(&views, view.id) == root(&views, id));
                    let wordings = group
                        .flat_map(|view| view.wordings.iter().cloned())
                        .collect();
                    let referring = (occurrences.iter())
                        .filter(|(_, name)| root(&views, *name) == root(&views, id))
                        .map(|(at, _)| *at)
                        .collect();
                    (restored != Restored::Nowhere).then_some((referring, wordings))
                })
                .collect();
            observation.replies.insert(*reply, tokens);
        }
        observation
    }

    /// Apply `action` and check every rule; the core's outcome, or the rule
    /// it broke.
    pub fn apply(&mut self, step: usize, action: &Action) -> Result<Outcome, Failure> {
        let before = self.snapshot();
        // A Forget: the occurrences and tokens that must restore nowhere.
        let mut forgetting = Vec::new();
        let mut forgetting_tokens = Vec::new();
        if let Action::Forget(at) = action
            && let Some((place, name)) = self.target(at)
        {
            // Decision 16: the name given and every name whose links pass
            // through it; a row gives the name it shows as.
            let views = &before.names[&place];
            let target = match at {
                At::Row { .. } => root(views, name),
                At::Occurrence { .. } => name,
            };
            let in_group = |id: Option<C::Name>| id.is_some_and(|id| passes(views, id, target));
            for (doc, (doc_place, refs)) in &before.refs {
                for (slot, id) in refs.iter().enumerate() {
                    if *doc_place == place && in_group(*id) {
                        forgetting.push((*doc, slot));
                    }
                }
            }
            for (reply, doc) in &self.replies {
                if before.refs[doc].0 == place {
                    for (token, id) in self.core.reply_names(*reply).into_iter().enumerate() {
                        if in_group(id) {
                            forgetting_tokens.push((*reply, token));
                        }
                    }
                }
            }
        }
        let shown_before = match action {
            Action::Move { doc, .. } => Some((*doc, self.core.place_of(*doc), self.shown(*doc))),
            _ => None,
        };
        // An edit of a reply: the aliases its tokens hold, and their names.
        let reply_before: Option<Vec<(String, Option<C::Name>)>> = match action {
            Action::EditReply { reply, .. } if self.replies.contains_key(reply) => {
                let aliases = self.reply_aliases.get(reply).cloned().unwrap_or_default();
                Some(
                    aliases
                        .into_iter()
                        .zip(self.core.reply_names(*reply))
                        .collect(),
                )
            }
            _ => None,
        };
        let all_shown = self.observe().shown;
        for handle in [action_handle(action)].into_iter().flatten() {
            self.next_handle = self.next_handle.max(handle + 1);
        }
        let outcome = self.execute(action);
        *self
            .counts
            .entry((action.name(), outcome.is_ok()))
            .or_default() += 1;
        let row = match action {
            Action::Rename { name, .. }
            | Action::Unmerge(name)
            | Action::Forget(name)
            | Action::SetCategory { name, .. } => Some(name),
            Action::Merge { name, into } => [name, into]
                .into_iter()
                .find(|at| matches!(at, At::Row { .. })),
            Action::AddWording { to, .. } => Some(to),
            _ => None,
        };
        if row.is_some_and(|at| matches!(at, At::Row { .. })) {
            *self.counts.entry(("row", outcome.is_ok())).or_default() += 1;
        }
        if outcome.is_err() {
            if self.snapshot() != before {
                return fail(
                    step,
                    "a refused action changes nothing",
                    format!("{action:?}"),
                );
            }
            return self.check(step).map(|()| outcome);
        }
        // Decision 66: a deleted document's Unfiled table is gone, so an
        // action at a row it showed is refused.
        for (row, probe) in std::mem::take(&mut self.gone_rows) {
            let answer = self.core.rename(&row, &probe);
            if answer != Err(Refusal::NotApplicable) {
                return fail(
                    step,
                    "a deleted document's Unfiled table is gone (Decision 66)",
                    format!("{row:?}: a rename gives {answer:?}"),
                );
            }
        }
        // An Undo or a Redo leaves every other document's references as
        // they were, by id: a name it held can be forgotten later alone.
        if let Action::Undo(doc) | Action::Redo(doc) = action {
            let after = self.snapshot().refs;
            for (other, refs) in &before.refs {
                if other != doc && after.get(other) != Some(refs) {
                    return fail(
                        step,
                        "an Undo or a Redo changes no other document",
                        format!(
                            "{action:?}: {other:?} referred to {refs:?}, now {:?}",
                            after.get(other)
                        ),
                    );
                }
            }
        }
        let marked_before: BTreeSet<(DocId, usize)> = (before.refs.iter())
            .flat_map(|(doc, (_, refs))| {
                (refs.iter().enumerate())
                    .filter(|(_, id)| id.is_some())
                    .map(|(s, _)| (*doc, s))
            })
            .collect();
        let marked_after: BTreeSet<(DocId, usize)> = self
            .docs_list()
            .into_iter()
            .flat_map(|doc| self.marked(doc).into_iter().map(move |s| (doc, s)))
            .collect();
        let mut expected = marked_before.clone();
        match action {
            Action::Name { doc, slots } | Action::AddWording { doc, slots, .. } => {
                for slot in slots {
                    expected.insert((*doc, *slot));
                    self.forgotten_slots.remove(&(*doc, *slot));
                }
            }
            Action::DeleteDocument(doc) => {
                expected.retain(|(d, _)| d != doc);
                self.forgotten_slots.retain(|(d, _)| d != doc);
                self.forgotten_tokens
                    .retain(|(reply, _)| self.replies.get(reply) != Some(doc));
                self.replies.retain(|_, d| d != doc);
                let replies = &self.replies;
                self.reply_aliases
                    .retain(|reply, _| replies.contains_key(reply));
            }
            // Only the acting document's marks may change.
            Action::Undo(doc) | Action::Redo(doc) => {
                expected.retain(|(d, _)| d != doc);
                expected.extend(marked_after.iter().filter(|(d, _)| d == doc));
            }
            Action::Forget(_) => {
                self.forgotten_slots.extend(forgetting.iter().copied());
                self.forgotten_tokens.extend(forgetting_tokens);
            }
            _ => {}
        }
        if marked_after != expected {
            let lost: Vec<_> = expected.difference(&marked_after).collect();
            let gained: Vec<_> = marked_after.difference(&expected).collect();
            return fail(
                step,
                "every document restores each name where it stood",
                format!(
                    "{} changed marks: lost {lost:?}, gained {gained:?}",
                    action.name()
                ),
            );
        }
        if let Action::Reply { reply, doc, slots } = action {
            self.check_new_reply(step, *reply, *doc, slots)?;
            let aliases = (slots.iter())
                .map(|slot| self.core.shown_alias(*doc, *slot).unwrap_or_default())
                .collect();
            self.reply_aliases.insert(*reply, aliases);
        }
        if let (Action::EditReply { reply, doc, slots }, Some(old)) = (action, reply_before) {
            self.check_edited_reply(step, *reply, *doc, slots, &old)?;
        }
        let moved_to = match action {
            Action::Move { doc, to, .. } => Some((*doc, *to)),
            Action::Undo(doc) if before.refs[doc].0 != self.core.place_of(*doc) => {
                Some((*doc, self.core.place_of(*doc)))
            }
            _ => None,
        };
        if let Some((doc, to)) = moved_to {
            self.check_move_keeps_names(step, &before, doc, to)?;
        }
        if matches!(action, Action::Forget(_)) {
            for ((doc, slot), was) in &all_shown {
                let now = self.core.shown_alias(*doc, *slot);
                if !forgetting.contains(&(*doc, *slot)) {
                    if now != *was {
                        return fail(
                            step,
                            "a Forget leaves every alias the text shows (Decision 22)",
                            format!("{action:?}: {doc:?} slot {slot} showed {was:?}, now {now:?}"),
                        );
                    }
                    continue;
                }
                // A forgotten name shows as itself, a merged one too
                // (names.md, names-saved.md). One the Forget spared is
                // caught where it still restores.
                let views = self.core.names(self.core.place_of(*doc));
                let own = (self.core.reference(*doc, *slot))
                    .and_then(|id| views.into_iter().find(|view| view.id == id));
                if let Some(view) = own.filter(|view| view.forgotten)
                    && now.as_ref() != Some(&view.alias)
                {
                    return fail(
                        step,
                        "a forgotten name shows its own alias",
                        format!("{doc:?} slot {slot} shows {now:?}, its name {view:?}"),
                    );
                }
            }
        }
        for (doc, (place, _)) in &before.refs {
            let now = self
                .docs
                .contains_key(doc)
                .then(|| self.core.place_of(*doc));
            let moves = match action {
                Action::Move { doc: moved, to, .. } if moved == doc => Some(*to),
                Action::Undo(undone) if undone == doc => now,
                Action::DeleteDocument(deleted) if deleted == doc => None,
                _ => Some(*place),
            };
            if now != moves {
                return fail(
                    step,
                    "a document is where its moves put it",
                    format!("{action:?}: {doc:?} is in {now:?}, not {moves:?}"),
                );
            }
        }
        match (action, self.before_move.take()) {
            (Action::Undo(doc), Some((moved, from, shown))) if *doc == moved => {
                let now = (self.core.place_of(*doc), self.shown(*doc));
                if now != (from, shown.clone()) {
                    return fail(
                        step,
                        "Undo of a move gives back what the document showed (Decision 37)",
                        format!(
                            "{doc:?}: before the move {from:?} {shown:?}, after its Undo {now:?}"
                        ),
                    );
                }
            }
            _ => self.before_move = shown_before,
        }
        self.check(step).map(|()| outcome)
    }

    fn execute(&mut self, action: &Action) -> Outcome {
        let core = &mut self.core;
        match action {
            Action::NewProject(place) => {
                core.create_place(*place, PlaceKind::Project);
                self.places.push((*place, PlaceKind::Project));
                Ok(())
            }
            Action::AddDocument {
                doc,
                place,
                new_unfiled,
                text,
            } => {
                if *new_unfiled {
                    core.create_place(*place, PlaceKind::Unfiled);
                    self.places.push((*place, PlaceKind::Unfiled));
                    self.unfiled.insert(*place, *doc);
                }
                core.add_document(*doc, *place, text.clone());
                self.docs.insert(*doc, text.clone());
                Ok(())
            }
            Action::DeleteDocument(doc) => {
                let gone: BTreeSet<PlaceId> = (self.unfiled.iter())
                    .filter(|(_, owner)| *owner == doc)
                    .map(|(place, _)| *place)
                    .collect();
                self.gone_rows = (gone.iter())
                    .flat_map(|place| {
                        let views = core.names(*place);
                        let held: BTreeSet<&String> =
                            views.iter().flat_map(|view| &view.aliases).collect();
                        let probe = (0..)
                            .map(|n| format!("GONE{n}"))
                            .find(|probe| !held.contains(probe))
                            .expect("an alias no name holds");
                        let live = views.into_iter().filter(|view| !view.forgotten);
                        live.map(move |view| {
                            let row = At::Row {
                                place: *place,
                                alias: view.alias,
                            };
                            (row, probe.clone())
                        })
                        .collect::<Vec<_>>()
                    })
                    .collect();
                core.delete_document(*doc);
                self.docs.remove(doc);
                self.unfiled.retain(|place, _| !gone.contains(place));
                self.places.retain(|(place, _)| !gone.contains(place));
                self.seen.retain(|(place, _), _| !gone.contains(place));
                Ok(())
            }
            Action::Name { doc, slots } => core.name_wording(*doc, slots),
            Action::AddWording { doc, slots, to } => core.add_wording(*doc, slots, to),
            Action::Rename { name, alias } => core.rename(name, alias),
            Action::Merge { name, into } => core.merge(name, into),
            Action::Unmerge(at) => core.unmerge(at),
            Action::Forget(at) => core.forget(at),
            Action::NewAlias { doc, slots } => core.new_alias(*doc, slots),
            Action::Move {
                doc,
                to,
                new_unfiled,
            } => {
                if *new_unfiled {
                    core.create_place(*to, PlaceKind::Unfiled);
                    self.places.push((*to, PlaceKind::Unfiled));
                }
                let outcome = core.move_document(*doc, *to);
                if *new_unfiled && outcome.is_ok() {
                    self.unfiled.insert(*to, *doc);
                }
                outcome
            }
            Action::Undo(doc) => core.undo(*doc),
            Action::Redo(doc) => core.redo(*doc),
            Action::Reply { reply, doc, slots } => {
                let outcome = core.make_reply(*reply, *doc, slots);
                if outcome.is_ok() {
                    self.replies.insert(*reply, *doc);
                }
                outcome
            }
            Action::SetCategory { name, category } => core.set_category(name, *category),
            Action::EditReply { reply, doc, slots } => core.edit_reply(*reply, *doc, slots),
        }
    }

    /// Decision 21: a move adds names to its destination and never changes
    /// one it holds (its alias, link or forgetting; wordings may only grow,
    /// Gap 1); no other place changes at all. Between two Unfiled places
    /// the document takes its own table along (Decision 66), so the names
    /// the destination holds are those it held where it was.
    fn check_move_keeps_names(
        &self,
        step: usize,
        before: &Snapshot<C::Name>,
        doc: DocId,
        to: PlaceId,
    ) -> Result<(), Failure> {
        let unfiled = |place: PlaceId| {
            (self.places.iter()).any(|(p, kind)| *p == place && *kind == PlaceKind::Unfiled)
        };
        let from = before.refs[&doc].0;
        let held = if unfiled(from) && unfiled(to) {
            from
        } else {
            to
        };
        for (place, views) in &before.names {
            let now = self.core.names(*place);
            if *place != to {
                if now != *views {
                    return fail(
                        step,
                        "a move changes only its destination",
                        format!("{doc:?} into {to:?} changed {place:?}"),
                    );
                }
                continue;
            }
            for view in before.names.get(&held).unwrap_or(views) {
                let kept = now
                    .iter()
                    .find(|other| other.id == view.id)
                    .is_some_and(|other| {
                        other.alias == view.alias
                            && other.category == view.category
                            && other.link == view.link
                            && other.forgotten == view.forgotten
                            && view
                                .aliases
                                .iter()
                                .all(|alias| other.aliases.contains(alias))
                            && view
                                .wordings
                                .iter()
                                .all(|wording| other.wordings.contains(wording))
                    });
                if !kept {
                    return fail(
                        step,
                        "a move never changes a name the destination holds (Decision 21)",
                        format!(
                            "{doc:?} into {to:?}: {view:?} became {:?}",
                            now.iter().find(|other| other.id == view.id)
                        ),
                    );
                }
            }
        }
        Ok(())
    }

    /// A reply just made: each token names what its occurrence names.
    fn check_new_reply(
        &self,
        step: usize,
        reply: ReplyId,
        doc: DocId,
        slots: &[usize],
    ) -> Result<(), Failure> {
        let views = self.core.names(self.core.place_of(doc));
        let bound = self.core.reply_names(reply);
        let restored = self.core.restore_reply(reply);
        if bound.len() != slots.len() || restored.len() != slots.len() {
            return fail(
                step,
                "a reply restores each name",
                format!("{reply:?}: {} tokens", bound.len()),
            );
        }
        for (i, slot) in slots.iter().enumerate() {
            let at = self.core.reference(doc, *slot).expect("marked");
            let same = bound[i].is_some_and(|id| root(&views, id) == root(&views, at));
            if !same {
                return fail(
                    step,
                    "a reply restores each name where it stood",
                    format!(
                        "{reply:?} token {i} is bound to {:?}, its occurrence names {at:?}",
                        bound[i]
                    ),
                );
            }
        }
        Ok(())
    }

    /// A reply just edited: a token whose alias the reply held keeps its
    /// name, a new one names the alias's holder, and within the reply an
    /// alias names one name (Decisions 59, 76).
    fn check_edited_reply(
        &mut self,
        step: usize,
        reply: ReplyId,
        doc: DocId,
        slots: &[usize],
        old: &[(String, Option<C::Name>)],
    ) -> Result<(), Failure> {
        let views = self.core.names(self.core.place_of(doc));
        let bound = self.core.reply_names(reply);
        if bound.len() != slots.len() {
            return fail(
                step,
                "a reply restores each name",
                format!(
                    "{reply:?}: {} tokens for {} slots",
                    bound.len(),
                    slots.len()
                ),
            );
        }
        let aliases: Vec<String> = (slots.iter())
            .map(|slot| self.core.shown_alias(doc, *slot).unwrap_or_default())
            .collect();
        let mut forgotten = BTreeSet::new();
        for (i, alias) in aliases.iter().enumerate() {
            let kept = old.iter().position(|(held, _)| held == alias);
            let want = match kept {
                Some(j) => {
                    if self.forgotten_tokens.contains(&(reply, j)) {
                        forgotten.insert((reply, i));
                    }
                    old[j].1
                }
                None => {
                    if self.forgotten_slots.contains(&(doc, slots[i])) {
                        forgotten.insert((reply, i));
                    }
                    (views.iter())
                        .find(|view| view.aliases.contains(alias))
                        .map(|view| view.id)
                }
            };
            if bound[i] != want {
                return fail(
                    step,
                    "an edited reply keeps the names its aliases named (Decision 76)",
                    format!(
                        "{reply:?} token {i} ({alias}) is bound to {:?}, not {want:?}",
                        bound[i]
                    ),
                );
            }
        }
        self.forgotten_tokens.retain(|(r, _)| *r != reply);
        self.forgotten_tokens.extend(forgotten);
        self.reply_aliases.insert(reply, aliases);
        self.bindings.remove(&reply);
        Ok(())
    }

    /// The rules that hold after every step.
    fn check(&mut self, step: usize) -> Result<(), Failure> {
        let mut tables = BTreeMap::new();
        for (place, _) in &self.places {
            let views = self.core.names(*place);
            let mut holders: BTreeMap<&str, C::Name> = BTreeMap::new();
            for view in &views {
                if !view.aliases.contains(&view.alias) {
                    return fail(
                        step,
                        "a name holds the alias it shows",
                        format!("{place:?} {view:?}"),
                    );
                }
                if view.forgotten && !view.wordings.is_empty() {
                    return fail(
                        step,
                        "no forgotten wording is kept (Decision 26)",
                        format!("{place:?} {view:?}"),
                    );
                }
                for alias in &view.aliases {
                    if let Some(other) = holders
                        .insert(alias, view.id)
                        .filter(|other| *other != view.id)
                    {
                        return fail(
                            step,
                            "no alias names two names",
                            format!("{place:?}: {alias} is held by {other:?} and {:?}", view.id),
                        );
                    }
                }
            }
            for view in &views {
                for alias in &view.aliases {
                    let first = *self.seen.entry((*place, alias.clone())).or_insert(view.id);
                    if first != view.id {
                        return fail(
                            step,
                            "an alias never moves to another name",
                            format!("{place:?}: {alias} named {first:?}, now {:?}", view.id),
                        );
                    }
                }
            }
            for ((seen_place, alias), id) in &self.seen {
                if seen_place == place && !holders.contains_key(alias.as_str()) {
                    return fail(
                        step,
                        "an alias never moves to another name",
                        format!("{place:?}: {alias} of {id:?} is no longer held"),
                    );
                }
            }
            tables.insert(*place, views);
        }
        for (doc, text) in &self.docs {
            let views = &tables[&self.core.place_of(*doc)];
            for (slot, occurrence) in text.iter().enumerate() {
                let reference = self.core.reference(*doc, slot);
                let name = reference.and_then(|id| views.iter().find(|view| view.id == id));
                let restored = self.core.restore(*doc, slot);
                let right = match (&restored, name) {
                    (Restored::Unmarked, None) => reference.is_none(),
                    (Restored::Wording(wording), Some(name)) => {
                        *wording == occurrence.wording && !name.forgotten
                    }
                    (Restored::Nowhere, Some(name)) => name.forgotten,
                    _ => false,
                };
                if !right {
                    return fail(
                        step,
                        "every document restores each name where it stood",
                        format!(
                            "{doc:?} slot {slot} ({}) restores {restored:?}, refers to {name:?}",
                            occurrence.wording
                        ),
                    );
                }
                if self.forgotten_slots.contains(&(*doc, slot))
                    && matches!(restored, Restored::Wording(_))
                {
                    return fail(
                        step,
                        "a forgotten name restores nowhere",
                        format!("{doc:?} slot {slot} restores {restored:?}"),
                    );
                }
                if let (Some(name), Some(shown)) = (name, self.core.shown_alias(*doc, slot)) {
                    let holder = views
                        .iter()
                        .find(|view| view.aliases.contains(&shown))
                        .map(|view| view.id);
                    // A forgotten name shows as itself (names.md).
                    let agrees = if name.forgotten {
                        shown == name.alias
                    } else {
                        holder.is_some_and(|holder| root(views, holder) == root(views, name.id))
                    };
                    if !agrees {
                        return fail(
                            step,
                            "a document's text shows its names' aliases",
                            format!("{doc:?} slot {slot} shows {shown}, refers to {:?}", name.id),
                        );
                    }
                }
            }
        }
        for (reply, doc) in &self.replies {
            let place = self.core.place_of(*doc);
            let views = &tables[&place];
            let bound = self.core.reply_names(*reply);
            // Only a move translates a token's name; nothing else rebinds it.
            if let Some((last_place, last)) = self.bindings.insert(*reply, (place, bound.clone()))
                && last_place == place
                && last != bound
            {
                return fail(
                    step,
                    "a reply's token stays bound to its name",
                    format!("{reply:?} was bound to {last:?}, now {bound:?}"),
                );
            }
            for (token, restored) in self.core.restore_reply(*reply).into_iter().enumerate() {
                let id = bound.get(token).copied().flatten();
                let group: Vec<&NameView<C::Name>> = match id {
                    Some(id) => views
                        .iter()
                        .filter(|view| root(views, view.id) == root(views, id))
                        .collect(),
                    None => Vec::new(),
                };
                // A forgotten name shows as itself, so its token restores
                // nothing whatever it was merged into (names-replies.md).
                let live = id.is_some_and(|id| views.iter().any(|v| v.id == id && !v.forgotten));
                let forgotten = self.forgotten_tokens.contains(&(*reply, token));
                let right = match &restored {
                    Restored::Wording(wording) => {
                        !forgotten
                            && live
                            && group
                                .iter()
                                .any(|view| !view.forgotten && view.wordings.contains(wording))
                    }
                    Restored::Nowhere => !live || group.iter().all(|view| view.forgotten),
                    Restored::Unmarked => false,
                };
                if !right {
                    return fail(
                        step,
                        if forgotten {
                            "a forgotten name restores nowhere"
                        } else {
                            "a reply restores each name"
                        },
                        format!(
                            "{reply:?} token {token} restores {restored:?}, bound to {:?}",
                            bound.get(token)
                        ),
                    );
                }
            }
        }
        for (place, views) in &tables {
            for view in views.iter().filter(|view| !view.forgotten) {
                let Some(link) = view.link else {
                    continue;
                };
                let Some(target) = views.iter().find(|other| other.id == link) else {
                    return fail(
                        step,
                        "a live name's links pass only live names (Decision 16)",
                        format!("{place:?}: {view:?} links to no name"),
                    );
                };
                if target.forgotten {
                    return fail(
                        step,
                        "a live name's links pass only live names (Decision 16)",
                        format!("{place:?}: {view:?} links to {target:?}"),
                    );
                }
                if target.category != view.category {
                    return fail(
                        step,
                        "a group is one category (Decision 72)",
                        format!("{place:?}: {view:?} links to {target:?}"),
                    );
                }
            }
        }
        Ok(())
    }
}

fn action_handle(action: &Action) -> Option<u32> {
    match action {
        Action::NewProject(place) => Some(place.0),
        Action::AddDocument { doc, place, .. } => Some(doc.0.max(place.0)),
        Action::Move {
            to,
            new_unfiled: true,
            ..
        } => Some(to.0),
        Action::Reply { reply, .. } => Some(reply.0),
        _ => None,
    }
}

/// Run `ops` on `core`, checking every rule after each step.
pub fn run<C: NamesCore>(core: C, ops: &[Op]) -> Result<Harness<C>, Failure> {
    let mut harness = Harness::new(core);
    for (step, op) in ops.iter().enumerate() {
        if let Some(action) = harness.resolve(op) {
            let _ = harness.apply(step, &action)?;
        }
    }
    Ok(harness)
}

/// Run `ops` on `candidate` and on the reference model side by side: the
/// rules on both, and the same outcome and restorations after every step;
/// with `aliases`, the same aliases shown too.
pub fn run_against<C: NamesCore>(candidate: C, ops: &[Op], aliases: bool) -> Result<(), Failure> {
    let mut compare = Compare::new(candidate, aliases);
    for (step, op) in ops.iter().enumerate() {
        let Some(action) = compare.reference.resolve(op) else {
            continue;
        };
        compare.step(step, &action)?;
    }
    Ok(())
}

/// [`run_against`] for fixed actions rather than a generated sequence.
pub fn actions_against<C: NamesCore>(
    candidate: C,
    actions: &[Action],
    aliases: bool,
) -> Result<(), Failure> {
    let mut compare = Compare::new(candidate, aliases);
    for (step, action) in actions.iter().enumerate() {
        compare.step(step, action)?;
    }
    Ok(())
}

/// The reference model and a candidate, compared step by step.
struct Compare<C: NamesCore> {
    reference: Harness<Model>,
    other: Harness<C>,
    aliases: bool,
    /// Which name of the candidate each name of the model is, in each
    /// place, as the steps so far paired them: one to one, for the whole
    /// run.
    ids: BTreeMap<(PlaceId, u64), C::Name>,
    back: BTreeMap<(PlaceId, C::Name), u64>,
}

impl<C: NamesCore> Compare<C> {
    fn new(candidate: C, aliases: bool) -> Self {
        let mut reference = Harness::new(Model::new());
        reference.same_aliases = aliases;
        Compare {
            reference,
            other: Harness::new(candidate),
            aliases,
            ids: BTreeMap::new(),
            back: BTreeMap::new(),
        }
    }

    fn step(&mut self, step: usize, action: &Action) -> Result<(), Failure> {
        let expected = self
            .reference
            .apply(step, action)
            .map_err(|failure| Failure {
                rule: "the reference model keeps the rules",
                detail: failure.to_string(),
                ..failure
            })?;
        let got = self.other.apply(step, action)?;
        if got != expected {
            return fail(
                step,
                "the same outcome as the model",
                format!("{action:?}: {got:?}, model {expected:?}"),
            );
        }
        let (mut want, mut have) = (self.reference.observe(), self.other.observe());
        if !self.aliases {
            want.shown.clear();
            have.shown.clear();
            want.own_alias.clear();
            have.own_alias.clear();
        }
        // Which name each occurrence and token refers to: a core may restore
        // and show the same and still hold one on another name. A name of
        // the model is one name of the core in a place, step after step; with
        // the same aliases, each also has the same own alias.
        let mut other_name = None;
        let theirs = self.other.bound();
        for (at, (place, id)) in self.reference.bound() {
            let Some(&(_, core_id)) = theirs.get(&at) else {
                continue;
            };
            let paired = *self.ids.entry((place, id)).or_insert(core_id);
            let paired_back = *self.back.entry((place, core_id)).or_insert(id);
            if paired != core_id || paired_back != id {
                other_name = Some(format!(
                    "{action:?}: {at:?} refers to the model's {id} (the core's {paired:?}) \
                     and to the core's {core_id:?} (the model's {paired_back})"
                ));
                break;
            }
        }
        if other_name.is_none() && want.own_alias != have.own_alias {
            let at = (want.own_alias.keys().chain(have.own_alias.keys()))
                .find(|at| want.own_alias.get(at) != have.own_alias.get(at));
            other_name = at.map(|at| {
                format!(
                    "{action:?}: {at:?} refers to the name whose own alias is: model {:?}, core {:?}",
                    want.own_alias.get(at),
                    have.own_alias.get(at)
                )
            });
        }
        (want.own_alias, have.own_alias) = (BTreeMap::new(), BTreeMap::new());
        if want != have {
            return fail(
                step,
                "the same restorations as the model",
                first_difference(&want, &have),
            );
        }
        match other_name {
            Some(detail) => fail(step, "the same names as the model", detail),
            None => Ok(()),
        }
    }
}

fn first_difference(want: &Observation, have: &Observation) -> String {
    for (key, value) in &want.places {
        if have.places.get(key) != Some(value) {
            return format!(
                "{key:?} is in: model {value:?}, core {:?}",
                have.places.get(key)
            );
        }
    }
    for (key, value) in &want.restored {
        if have.restored.get(key) != Some(value) {
            return format!(
                "{key:?}: model {value:?}, core {:?}",
                have.restored.get(key)
            );
        }
    }
    for (key, value) in &want.replies {
        if have.replies.get(key) != Some(value) {
            return format!("{key:?}: model {value:?}, core {:?}", have.replies.get(key));
        }
    }
    for (key, value) in &want.shown {
        if have.shown.get(key) != Some(value) {
            return format!(
                "{key:?} shows: model {value:?}, core {:?}",
                have.shown.get(key)
            );
        }
    }
    "the observations differ".to_owned()
}

/// Drop steps while `fails` still fails: the shortest sequence found.
pub fn shrink(ops: &[Op], fails: impl Fn(&[Op]) -> bool) -> Vec<Op> {
    let mut current = ops.to_vec();
    let mut chunk = current.len().div_ceil(2);
    while chunk >= 1 {
        let mut removed = false;
        let mut i = 0;
        while i < current.len() {
            let mut candidate = current.clone();
            candidate.drain(i..(i + chunk).min(current.len()));
            if fails(&candidate) {
                current = candidate;
                removed = true;
            } else {
                i += chunk;
            }
        }
        if !removed {
            chunk /= 2;
        }
    }
    current
}

/// A failing sequence, shrunk.
#[derive(Clone, Debug)]
pub struct Found {
    pub seed: u64,
    pub ops: Vec<Op>,
    pub failure: Failure,
}

impl fmt::Display for Found {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ops = crate::generate::rust(&self.ops);
        write!(
            f,
            "seed {}: {}\nshortest sequence:\n({}, {ops})",
            self.seed, self.failure, self.seed
        )
    }
}

/// Run the sequences of `seeds` (until `until`, if given) through `check`;
/// how many ran, or the first failure, shrunk.
pub fn search(
    seeds: Range<u64>,
    until: Option<Instant>,
    check: impl Fn(&[Op]) -> Result<(), Failure>,
) -> Result<u64, Box<Found>> {
    let mut ran = 0;
    for seed in seeds {
        if until.is_some_and(|until| Instant::now() >= until) {
            break;
        }
        let ops = crate::generate::sequence(seed);
        if check(&ops).is_err() {
            let ops = shrink(&ops, |ops| check(ops).is_err());
            let failure = check(&ops).expect_err("the shrunk sequence fails");
            return Err(Box::new(Found { seed, ops, failure }));
        }
        ran += 1;
    }
    Ok(ran)
}
