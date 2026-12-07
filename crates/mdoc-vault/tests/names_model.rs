//! The reference model's random sequences (#1593) run against the door to
//! a table of names (#1594), on a temp Vault: `VaultCore` is the model's
//! `NamesCore` over `Vault::names` and `Vault::names_of`.
//!
//! The host's part of each action (which occurrences are marked, a
//! document's Undo, a reply's tokens) is written here as the specs give
//! it; the table's part is the door's. A move admits the document's
//! names with `Vault::admit_names` (#1595), then the Vault moves it.
//!
//! Where the model and the spec differ, the core follows the spec unless a
//! bridge says otherwise; each bridge names its difference, reported on
//! #1589.
use mdoc_names_model::{
    check::{self, Action, Failure},
    core::{
        self as model, At, DocId, NamesCore, Occurrence, Outcome, PlaceId, PlaceKind, Refusal,
        ReplyId, Restored,
    },
    generate::{self, Kind, Op},
    model::Model,
};
use mdoc_pii::{
    Category,
    names::{NameCheck, NameError, NameId, NameRef, NameStep, NameView, Named, Names, Translation},
    saved::v3::{SavedApplied, SavedReview},
};
use mdoc_vault::{
    DocumentOrigin, NameToken, NamesTable, NewDocument, NewProject, Owner, Reply, ReplyOwner,
    SourceKind, Vault,
    names::{self, Carried, Uses},
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap},
    ops::Range,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

const KEY: [u8; 32] = [7; 32];

struct Place {
    kind: PlaceKind,
    /// None for an Unfiled place until its document comes.
    owner: Option<Owner>,
    /// An Unfiled place whose document was deleted: its table went with
    /// it, and these are its names as they were.
    frozen: Option<Vec<NameView>>,
}

enum Step {
    /// Each slot: the reference before, and the one set.
    Marks(Vec<(usize, Option<NameRef>, NameRef)>),
    Table(NameStep),
    /// A move: the place it left, and its translation inverted.
    Move {
        from: PlaceId,
        back: Translation,
    },
}

struct Doc {
    id: String,
    place: PlaceId,
    text: Vec<Occurrence>,
    refs: Vec<Option<NameRef>>,
    undo: Vec<Step>,
    /// The steps its Undo took back, last on top; any new step clears it.
    redo: Vec<Step>,
    /// Per slot whose mark an Undo took back, the name it had (Decision 71).
    undone: BTreeMap<usize, NameId>,
    door: Arc<dyn Names>,
    /// Its own table's names when it last left Unfiled: that table stays
    /// for good (Decision 66) and takes it in again.
    own: Vec<NameView>,
}

struct VaultCore {
    vault: Vault,
    places: BTreeMap<PlaceId, Place>,
    docs: BTreeMap<DocId, Doc>,
    /// Each reply's document and tokens: the alias a token holds and the
    /// name it is bound to.
    replies: BTreeMap<ReplyId, (DocId, Vec<(String, NameId)>)>,
    /// The model compares names by a small `Copy` id.
    ids: RefCell<(HashMap<NameId, u32>, Vec<NameId>)>,
    /// A fault the harness's own tests give the door, to show a comparison
    /// catches it.
    fault: Option<Fault>,
    temp: tempfile::TempDir,
}

/// What [`VaultCore`] refuses, for a test of the comparison only.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// The Undo of a move.
    MoveBack,
    /// Every rename.
    Rename,
}

fn category(category: model::Category) -> Category {
    match category {
        model::Category::Person => Category::Person,
        model::Category::Organization => Category::Organization,
    }
}

fn model_category(category: Category) -> model::Category {
    match category {
        Category::Person => model::Category::Person,
        Category::Organization => model::Category::Organization,
        other => panic!("the model has no {other:?}"),
    }
}

/// The door's refusal as the model's; a failed write is a failed test.
fn refused(error: NameError) -> Refusal {
    match error {
        NameError::AliasHeld { .. } => Refusal::AliasTaken,
        NameError::OtherCategory => Refusal::OtherCategory,
        NameError::Changed => Refusal::Changed,
        NameError::Store(error) => panic!("the store failed: {error}"),
        _ => Refusal::NotApplicable,
    }
}

/// The door's refusal of an Undo's opposite as the model's: a name the
/// step checks that is forgotten since, or a category with no alias left
/// (Decision 85), is a table not as the step left it (Decision 52).
fn undo_refused(error: NameError) -> Refusal {
    match error {
        NameError::Forgotten(_) | NameError::Unknown(_) | NameError::NoAlias(_) => Refusal::Changed,
        error => refused(error),
    }
}

fn view<'a>(views: &'a [NameView], id: &str) -> &'a NameView {
    views.iter().find(|view| view.id == id).expect("a name")
}

/// The end of `id`'s links, through forgotten names too.
fn root(views: &[NameView], id: &str) -> NameId {
    let mut at = id.to_string();
    for _ in 0..=views.len() {
        match &view(views, &at).merged_into {
            Some(next) => at = next.clone(),
            None => return at,
        }
    }
    panic!("a merge link cycle through {id}");
}

/// The fullest wording, the lowest number on a tie.
fn fullest(view: &NameView) -> Option<String> {
    let mut best: Option<&str> = None;
    for (_, wording) in &view.wordings {
        if best.is_none_or(|best| wording.chars().count() > best.chars().count()) {
            best = Some(wording);
        }
    }
    best.map(String::from)
}

impl VaultCore {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("a temp folder");
        let vault = Vault::open(temp.path().join("vault"), &KEY).expect("a Vault");
        VaultCore {
            vault,
            places: BTreeMap::new(),
            docs: BTreeMap::new(),
            replies: BTreeMap::new(),
            ids: RefCell::new((HashMap::new(), Vec::new())),
            fault: None,
            temp,
        }
    }

    /// Where the Vault stores the table of names of the document `id`.
    fn table_file(&self, id: &str) -> PathBuf {
        let names = self.temp.path().join("vault").join("names");
        names.join(format!("{id}.enc"))
    }

    fn intern(&self, id: &str) -> u32 {
        let mut ids = self.ids.borrow_mut();
        if let Some(n) = ids.0.get(id) {
            return *n;
        }
        let n = u32::try_from(ids.1.len()).expect("few names");
        ids.0.insert(id.to_string(), n);
        ids.1.push(id.to_string());
        n
    }

    fn views(&self, place: PlaceId) -> Vec<NameView> {
        let place = &self.places[&place];
        if let Some(frozen) = &place.frozen {
            return frozen.clone();
        }
        match &place.owner {
            Some(owner) => self.vault.names(owner).expect("a table").names(),
            None => Vec::new(),
        }
    }

    /// The door an action at `at` goes through: its document's, or the
    /// names list's for a row.
    fn door_for(&self, at: &At, place: PlaceId) -> Result<Arc<dyn Names>, Refusal> {
        if let At::Occurrence { doc, .. } = at {
            return Ok(Arc::clone(&self.docs[doc].door));
        }
        let place = &self.places[&place];
        let owner = (place.owner.as_ref())
            .filter(|_| place.frozen.is_none())
            .ok_or(Refusal::NotApplicable)?;
        let names = self
            .vault
            .names(owner)
            .map_err(|_| Refusal::NotApplicable)?;
        Ok(names)
    }

    /// The place and the name `at` points at.
    fn name_at(&self, at: &At) -> Result<(PlaceId, NameId), Refusal> {
        match at {
            At::Occurrence { doc, slot } => {
                let doc = self.docs.get(doc).ok_or(Refusal::NotApplicable)?;
                let reference = doc.refs.get(*slot).cloned().flatten();
                let reference = reference.ok_or(Refusal::NotApplicable)?;
                Ok((doc.place, reference.name))
            }
            At::Row { place, alias } => {
                if !self.places.contains_key(place) {
                    return Err(Refusal::NotApplicable);
                }
                let views = self.views(*place);
                let found = views.into_iter().find(|view| view.alias == *alias);
                found
                    .map(|view| (*place, view.id))
                    .ok_or(Refusal::NotApplicable)
            }
        }
    }

    /// The place and the live end of the links of the name at `at`: a row
    /// is its group.
    fn row_at(&self, at: &At) -> Result<(PlaceId, NameId), Refusal> {
        let (place, id) = self.name_at(at)?;
        let views = self.views(place);
        // An occurrence of a name forgotten alone keeps its link, and
        // passes nothing.
        if view(&views, &id).forgotten {
            return Err(Refusal::NotApplicable);
        }
        let root = root(&views, &id);
        if view(&views, &root).forgotten {
            return Err(Refusal::NotApplicable);
        }
        Ok((place, root))
    }

    fn one_unmarked_wording(&self, doc: DocId, slots: &[usize]) -> Result<Occurrence, Refusal> {
        let doc = self.docs.get(&doc).ok_or(Refusal::NotApplicable)?;
        let distinct: BTreeSet<_> = slots.iter().collect();
        if slots.is_empty() || distinct.len() != slots.len() {
            return Err(Refusal::NotApplicable);
        }
        let first = doc
            .text
            .get(slots[0])
            .ok_or(Refusal::NotApplicable)?
            .clone();
        for slot in slots {
            let same = doc
                .text
                .get(*slot)
                .is_some_and(|occurrence| *occurrence == first);
            if !same || doc.refs[*slot].is_some() {
                return Err(Refusal::NotApplicable);
            }
        }
        Ok(first)
    }

    fn set_refs(&mut self, doc: DocId, slots: &[usize], set: impl Fn(usize) -> NameRef) {
        let doc = self.docs.get_mut(&doc).expect("a document");
        let mut step = Vec::new();
        for slot in slots {
            let reference = set(*slot);
            step.push((*slot, doc.refs[*slot].clone(), reference.clone()));
            doc.refs[*slot] = Some(reference);
        }
        doc.undo.push(Step::Marks(step));
        doc.redo.clear();
    }

    /// A name action at an occurrence leaves its step in that document's
    /// Undo; one at a row leaves none.
    fn push_step(&mut self, at: &At, step: NameStep) {
        if let At::Occurrence { doc, .. } = at {
            let doc = self.docs.get_mut(doc).expect("a document");
            doc.undo.push(Step::Table(step));
            doc.redo.clear();
        }
    }

    /// The table `doc` would join at `to`: a Project's, or its own.
    /// A place not made yet is a new Unfiled one.
    fn target(&self, doc: DocId, to: PlaceId) -> Owner {
        match self.places.get(&to) {
            Some(place) if place.kind == PlaceKind::Project => {
                place.owner.clone().expect("a Project")
            }
            _ => Owner::Document(self.docs[&doc].id.clone()),
        }
    }

    /// What `doc` refers to and what its replies' tokens name.
    fn uses(&self, doc: DocId) -> (Vec<NameRef>, Vec<NameId>) {
        let refs = self.docs[&doc].refs.iter().flatten().cloned().collect();
        let replies = (self.replies.values())
            .filter(|(of, _)| *of == doc)
            .flat_map(|(_, tokens)| tokens.iter().map(|(_, id)| id.clone()))
            .collect();
        (refs, replies)
    }

    /// `doc` moves to `to`: its names come through `Vault::admit_names`
    /// (`back` for the Undo of a move), then the Vault moves it, and its
    /// references and replies' tokens follow the translation. A move
    /// between two Unfiled places keeps its own table, and every id.
    fn transfer(&mut self, doc: DocId, to: PlaceId, back: Option<&Translation>) -> Translation {
        let from = self.docs[&doc].place;
        let source = self.places[&from]
            .owner
            .clone()
            .expect("the place it is in");
        let target = self.target(doc, to);
        let id = self.docs[&doc].id.clone();
        if self.places[&from].kind == PlaceKind::Unfiled {
            let views = self.views(from);
            self.docs.get_mut(&doc).expect("a document").own = views.clone();
            self.places.get_mut(&from).expect("a place").frozen = Some(views);
        }
        let translation = if source == target {
            Translation::default()
        } else {
            let (refs, replies) = self.uses(doc);
            let uses = Uses {
                refs: &refs,
                assigned: &[],
                replies: &replies,
            };
            // A filed document's own table, which it joins when it goes
            // Unfiled again, opens no door while it is filed: such a move
            // is not compared with `carry`.
            let tables = |owner: &Owner| {
                let door = self.vault.names(owner).ok()?;
                Some(NamesTable::clone(&door.table()))
            };
            let (left, joined) = (tables(&source), tables(&target));
            let translation = (self.vault)
                .admit_names(&id, &source, &target, &uses, back)
                .expect("admitted");
            if let (Some(left), Some(joined)) = (left, joined) {
                let after = tables(&target).expect("the table joined");
                self.carry_agrees(doc, &left, joined, &after, &translation, back);
            }
            translation
        };
        if self.places[&from].kind == PlaceKind::Project
            || self.places[&to].kind == PlaceKind::Project
        {
            let project = match &target {
                Owner::Project(project) => Some(project.as_str()),
                Owner::Document(_) => None,
            };
            self.vault.move_document(&id, project).expect("moved");
        }
        let place = self.places.get_mut(&to).expect("a place");
        if place.kind == PlaceKind::Unfiled {
            place.owner = Some(target.clone());
            place.frozen = None;
        }
        let name = |id: &NameId| translation.names.get(id).unwrap_or(id).clone();
        let door = self.vault.names_of(&id, &target).expect("a door");
        let entry = self.docs.get_mut(&doc).expect("a document");
        for reference in entry.refs.iter_mut().flatten() {
            *reference = match translation.wordings.get(reference) {
                Some(moved) => moved.clone(),
                None => NameRef {
                    name: name(&reference.name),
                    wording: reference.wording,
                },
            };
        }
        entry.place = to;
        entry.door = door;
        entry.undone.clear();
        entry.redo.clear();
        for (of, tokens) in self.replies.values_mut() {
            if *of == doc {
                for token in tokens {
                    token.1 = name(&token.1);
                }
            }
        }
        translation
    }

    /// `names::carry`, the move's pure core, over `doc` as a saved review
    /// and its replies as stored, from `left` into `joined`, answers as
    /// `admit_names` did into `after`: the same table, with the fresh ids
    /// that gave, the inverted translation, each occurrence under the alias
    /// its name shows there, and each token's name translated.
    fn carry_agrees(
        &self,
        doc: DocId,
        left: &NamesTable,
        joined: NamesTable,
        after: &NamesTable,
        translation: &Translation,
        back: Option<&Translation>,
    ) {
        let alias = |table: &NamesTable, id: &str| {
            let shown = table.shown_id(id).unwrap_or(id);
            table.name(shown).expect("a name").alias.clone()
        };
        let refs: Vec<NameRef> = self.docs[&doc].refs.iter().flatten().cloned().collect();
        let mut text = String::new();
        let mut applied = Vec::new();
        for (at, reference) in refs.iter().enumerate() {
            let start = text.len();
            text.push_str(&alias(left, &reference.name));
            applied.push(SavedApplied {
                id: at as u64,
                range: start..text.len(),
                name: reference.clone(),
            });
            text.push(' ');
        }
        let review = SavedReview {
            applied,
            ..SavedReview::default()
        };
        let replies: Vec<Reply> = (self.replies.iter())
            .filter(|(_, (of, _))| *of == doc)
            .map(|(reply, (_, tokens))| {
                let mut markdown = String::new();
                let mut named = Vec::new();
                for (written, id) in tokens {
                    let start = markdown.len();
                    markdown.push_str(written);
                    named.push(NameToken::new(start, markdown.len(), Some(id.clone())));
                    markdown.push(' ');
                }
                Reply {
                    id: format!("{}", reply.0),
                    owner: ReplyOwner::Document(self.docs[&doc].id.clone()),
                    title: "Answer".into(),
                    source_app: None,
                    markdown,
                    created: 0,
                    bindings: None,
                    tokens: Some(named),
                }
            })
            .collect();
        let held: BTreeSet<&str> = joined.names.iter().map(|name| name.id.as_str()).collect();
        let mut fresh = (after.names.iter())
            .map(|name| name.id.clone())
            .filter(|id| !held.contains(id.as_str()) && !translation.names.contains_key(id))
            .collect::<Vec<_>>()
            .into_iter();
        let mut new_id = || Ok(fresh.next().expect("as many fresh ids as admit_names gave"));
        let carried = Carried {
            text: &text,
            review: &review,
            replies: &replies,
        };
        let carry = names::carry(carried, left, joined, back, &mut new_id).expect("carried");
        assert_eq!(
            (&carry.table.names, &carry.table.given),
            (&after.names, &after.given),
            "carry's table and admit_names' apart"
        );
        let inverted: BTreeMap<NameId, NameId> = (translation.names.iter())
            .map(|(from, to)| (to.clone(), from.clone()))
            .collect();
        assert_eq!(
            carry.back.names.iter().collect::<BTreeMap<_, _>>(),
            inverted.iter().collect::<BTreeMap<_, _>>(),
            "carry's back"
        );
        for (applied, reference) in carry.review.applied.iter().zip(&refs) {
            let moved = match translation.wordings.get(reference) {
                Some(moved) => moved.clone(),
                None => NameRef {
                    name: (translation.names.get(&reference.name))
                        .unwrap_or(&reference.name)
                        .clone(),
                    wording: reference.wording,
                },
            };
            assert_eq!(applied.name, moved, "carry's occurrence of {reference:?}");
            let shows = alias(after, &moved.name);
            assert_eq!(carry.text.get(applied.range.clone()), Some(shows.as_str()));
        }
        for reply in &replies {
            let moved = carry.replies.iter().find(|moved| moved.id == reply.id);
            let tokens = moved.unwrap_or(reply).tokens.as_ref().expect("tokens");
            for (token, was) in tokens.iter().zip(reply.tokens.iter().flatten()) {
                let was = was.name.as_ref().expect("a name");
                let want = translation.names.get(was);
                assert_eq!(token.name.as_ref(), want, "carry's token of {was}");
            }
        }
    }

    /// Where moving `doc` to `to` (back with `back`) would bring what
    /// names-moves.md and the model's transfer bring apart (#1589 note,
    /// points 1–3), read from the tables before it:
    /// 1. a name it brings holds a wording the document does not refer to,
    ///    which the model brings and the spec leaves;
    /// 2. a live member of a group it brings is neither referred to nor on
    ///    a link it needs, which the model brings and the spec leaves;
    /// 3. a wording it brings is held where it goes, which the model's
    ///    `wording_link` reads over the group and the spec name by name.
    ///
    /// With them, the wordings of the groups it brings: what the names it
    /// brings apart hold, wherever they go next.
    fn differs(
        &self,
        doc: DocId,
        to: PlaceId,
        back: Option<&Translation>,
    ) -> (BTreeSet<Point>, BTreeSet<String>) {
        let mut points = BTreeSet::new();
        let entry = &self.docs[&doc];
        let from = entry.place;
        if self.places[&from].owner.as_ref() == Some(&self.target(doc, to)) {
            return (points, BTreeSet::new());
        }
        let views = self.views(from);
        let (refs, replies) = self.uses(doc);
        let comes = |id: &str| back.is_none_or(|back| !back.names.contains_key(id));
        let used: BTreeSet<NameId> = (refs.iter().map(|r| r.name.clone()))
            .chain(replies)
            .filter(|id| comes(id))
            .collect();
        let mut chains = BTreeSet::new();
        for id in used.iter().filter(|id| !view(&views, id).forgotten) {
            let mut at = view(&views, id).merged_into.clone();
            while let Some(next) = at {
                at = view(&views, &next).merged_into.clone();
                chains.insert(next);
            }
        }
        let brought: BTreeSet<&NameId> = used.iter().chain(&chains).collect();
        let roots: BTreeSet<NameId> = (brought.iter())
            .filter(|id| !view(&views, id).forgotten)
            .map(|id| root(&views, id))
            .collect();
        for name in views.iter().filter(|name| !name.forgotten) {
            let referred: BTreeSet<_> = (refs.iter())
                .filter(|r| r.name == name.id)
                .map(|r| r.wording)
                .collect();
            let held = name.wordings.iter().map(|(number, _)| number);
            if brought.contains(&name.id) && !held.clone().all(|n| referred.contains(n)) {
                points.insert(Point::Wordings);
            }
            if roots.contains(&root(&views, &name.id)) && !brought.contains(&name.id) {
                points.insert(Point::Names);
            }
        }
        let there: Vec<NameView> = match self.places.get(&to) {
            Some(place) if place.kind == PlaceKind::Project => self.views(to),
            _ => entry.own.clone(),
        };
        let held: BTreeSet<&str> = (there.iter())
            .filter(|name| !name.forgotten)
            .flat_map(|name| name.wordings.iter().map(|(_, w)| &**w))
            .collect();
        let carried: BTreeSet<String> = (views.iter())
            .filter(|name| !name.forgotten && roots.contains(&root(&views, &name.id)))
            .flat_map(|name| name.wordings.iter().map(|(_, w)| w.to_string()))
            .collect();
        if carried.iter().any(|wording| held.contains(&**wording)) {
            points.insert(Point::Matching);
        }
        (points, carried)
    }

    fn live(views: &[NameView], id: &str) -> bool {
        views.iter().any(|view| view.id == id && !view.forgotten)
    }

    /// An Undo or a Redo of a mark moves an occurrence only between live
    /// names, or from none (Decision 52).
    fn both_live(views: &[NameView], before: Option<&NameRef>, set: &NameRef) -> bool {
        before.is_none_or(|before| Self::live(views, &before.name)) && Self::live(views, &set.name)
    }

    /// Each other step, in Undo and in Redo, follows a replayed write for a
    /// name where that write moved past only what the step had seen
    /// (Decision 84), so only another document's later action blocks it
    /// (Decision 52).
    fn follow(entry: &mut Doc, crossed: &[NameCheck], replayed: &NameStep) {
        for other in entry.undo.iter_mut().chain(&mut entry.redo) {
            if let Step::Table(other) = other {
                other.follow(crossed, replayed);
            }
        }
    }
}

impl NamesCore for VaultCore {
    type Name = u32;

    fn create_place(&mut self, place: PlaceId, kind: PlaceKind) {
        let owner = (kind == PlaceKind::Project).then(|| {
            let project = self.vault.create_project(NewProject {
                name: format!("Project {}", place.0),
                ..NewProject::default()
            });
            Owner::Project(project.expect("a Project").id)
        });
        self.places.insert(
            place,
            Place {
                kind,
                owner,
                frozen: None,
            },
        );
    }

    fn add_document(&mut self, doc: DocId, place: PlaceId, text: Vec<Occurrence>) {
        let project = match &self.places[&place].owner {
            Some(Owner::Project(id)) => Some(id.clone()),
            _ => None,
        };
        let markdown = (text.iter().map(|occurrence| occurrence.wording.as_str()))
            .collect::<Vec<_>>()
            .join(", ");
        let document = self.vault.create_document(NewDocument {
            project,
            title: format!("Document {}", doc.0),
            source_kind: SourceKind::Pdf,
            origin: DocumentOrigin::Ordinary,
            markdown,
        });
        let id = document.expect("a document").id;
        let entry = self.places.get_mut(&place).expect("a place");
        if entry.kind == PlaceKind::Unfiled {
            assert!(entry.owner.is_none(), "an Unfiled place holds one document");
            entry.owner = Some(Owner::Document(id.clone()));
        }
        let owner = entry.owner.clone().expect("an owner");
        let door = self.vault.names_of(&id, &owner).expect("a door");
        let refs = vec![None; text.len()];
        self.docs.insert(
            doc,
            Doc {
                id,
                place,
                text,
                refs,
                undo: Vec::new(),
                redo: Vec::new(),
                undone: BTreeMap::new(),
                door,
                own: Vec::new(),
            },
        );
    }

    fn delete_document(&mut self, doc: DocId) {
        let Some(entry) = self.docs.remove(&doc) else {
            return;
        };
        if self.places[&entry.place].kind == PlaceKind::Unfiled {
            // The Vault removes the table (asserted below); the harness
            // keeps its rows readable, and they refuse.
            let views = self.views(entry.place);
            self.places.get_mut(&entry.place).expect("a place").frozen = Some(views);
        }
        self.vault.delete_document(&entry.id).expect("deleted");
        // Decision 66: an Unfiled document's table goes with it, filed or
        // not, forgotten stubs only or not: removed, not only refusing.
        let stored = self.table_file(&entry.id);
        assert!(
            matches!(stored.try_exists(), Ok(false)),
            "a deleted document's Unfiled table is gone (Decision 66): {stored:?}"
        );
        self.replies.retain(|_, (of, _)| *of != doc);
    }

    fn name_wording(&mut self, doc: DocId, slots: &[usize]) -> Outcome {
        let Occurrence {
            wording,
            category: of,
        } = self.one_unmarked_wording(doc, slots)?;
        let entry = &self.docs[&doc];
        let door = Arc::clone(&entry.door);
        // Decision 71: each occurrence marked again takes back the name an
        // Undo took from it, while that name holds the wording.
        let holds = |id: &NameId| {
            door.name(id).is_some_and(|view| {
                !view.forgotten && view.wordings.iter().any(|(_, held)| **held == *wording)
            })
        };
        let again: BTreeMap<usize, NameId> = (slots.iter())
            .filter_map(|slot| Some((*slot, entry.undone.get(slot)?.clone())))
            .filter(|(_, id)| holds(id))
            .collect();
        let rest = match slots.iter().any(|slot| !again.contains_key(slot)) {
            true => {
                let mut named =
                    (door.name_wordings(&[(category(of), &wording)])).map_err(refused)?;
                match named.remove(0) {
                    Named::One(reference) => Some(reference),
                    // Decision 46: the user picks; the random test makes
                    // no name and leaves the occurrences unmarked.
                    Named::Several(_) => return Err(Refusal::Several),
                }
            }
            false => None,
        };
        let mut references = BTreeMap::new();
        for slot in slots {
            let reference = match again.get(slot) {
                Some(id) => door.add_wording(id, &wording).map_err(refused)?,
                None => rest.clone().expect("named"),
            };
            references.insert(*slot, reference);
        }
        self.set_refs(doc, slots, |slot| references[&slot].clone());
        Ok(())
    }

    fn add_wording(&mut self, doc: DocId, slots: &[usize], to: &At) -> Outcome {
        let Occurrence {
            wording,
            category: of,
        } = self.one_unmarked_wording(doc, slots)?;
        let (place, root) = self.row_at(to)?;
        if place != self.docs[&doc].place {
            return Err(Refusal::NotApplicable);
        }
        // Bridge: the door adds a wording of any category; the model
        // refuses one of another.
        if view(&self.views(place), &root).category != category(of) {
            return Err(Refusal::NotApplicable);
        }
        let door = Arc::clone(&self.docs[&doc].door);
        let reference = door.add_wording(&root, &wording).map_err(refused)?;
        self.set_refs(doc, slots, |_| reference.clone());
        Ok(())
    }

    fn rename(&mut self, at: &At, alias: &str) -> Outcome {
        let (place, root) = self.row_at(at)?;
        let previous = view(&self.views(place), &root).alias.clone();
        // Bridge: the door takes a rename to the alias it has as done; the
        // model refuses it.
        if alias.is_empty() || previous == alias || self.fault == Some(Fault::Rename) {
            return Err(Refusal::NotApplicable);
        }
        let step = self.door_for(at, place)?.rename(&root, alias);
        self.push_step(at, step.map_err(refused)?);
        Ok(())
    }

    fn merge(&mut self, at: &At, into: &At) -> Outcome {
        let ((place, name), (other, target)) = (self.row_at(at)?, self.row_at(into)?);
        if place != other {
            return Err(Refusal::NotApplicable);
        }
        let step = self.door_for(at, place)?.merge(&name, &target);
        self.push_step(at, step.map_err(refused)?);
        Ok(())
    }

    fn unmerge(&mut self, at: &At) -> Outcome {
        let (place, id) = self.name_at(at)?;
        let views = self.views(place);
        let named = view(&views, &id);
        if named.merged_into.is_none() || named.forgotten {
            return Err(Refusal::NotApplicable);
        }
        let step = self.door_for(at, place)?.unmerge(&id);
        self.push_step(at, step.map_err(refused)?);
        Ok(())
    }

    fn set_category(&mut self, at: &At, to: model::Category) -> Outcome {
        let (place, root) = self.row_at(at)?;
        if view(&self.views(place), &root).category == category(to) {
            return Err(Refusal::NotApplicable);
        }
        let step = self.door_for(at, place)?.set_category(&root, category(to));
        self.push_step(at, step.map_err(refused)?);
        Ok(())
    }

    /// A row passes the name it shows as, so its whole group goes; an
    /// occurrence passes the very name it refers to (Decision 16).
    fn forget(&mut self, at: &At) -> Outcome {
        let (place, id) = match at {
            At::Row { .. } => self.row_at(at)?,
            At::Occurrence { .. } => self.name_at(at)?,
        };
        if !Self::live(&self.views(place), &id) {
            return Err(Refusal::NotApplicable);
        }
        self.door_for(at, place)?.forget(&id).map_err(refused)
    }

    fn new_alias(&mut self, doc: DocId, slots: &[usize]) -> Outcome {
        let distinct: BTreeSet<_> = slots.iter().collect();
        let entry = self.docs.get(&doc).ok_or(Refusal::NotApplicable)?;
        let refs: Vec<NameRef> = (slots.iter())
            .map(|slot| entry.refs.get(*slot).cloned().flatten())
            .collect::<Option<_>>()
            .ok_or(Refusal::NotApplicable)?;
        let Some(id) = refs.first().map(|reference| reference.name.clone()) else {
            return Err(Refusal::NotApplicable);
        };
        let views = self.views(entry.place);
        if distinct.len() != slots.len()
            || refs.iter().any(|reference| reference.name != id)
            || !Self::live(&views, &id)
        {
            return Err(Refusal::NotApplicable);
        }
        let from = view(&views, &id);
        let wording_of = |number| {
            let held = from.wordings.iter().find(|(no, _)| *no == number);
            held.expect("a wording").1.to_string()
        };
        let mut wordings: Vec<String> = Vec::new();
        for reference in &refs {
            let wording = wording_of(reference.wording);
            if !wordings.contains(&wording) {
                wordings.push(wording);
            }
        }
        let asked: Vec<&str> = wordings.iter().map(String::as_str).collect();
        let created = (entry.door.new_name(from.category, &asked, None)).map_err(refused)?;
        let numbers: BTreeMap<usize, NameRef> = (slots.iter().zip(&refs))
            .map(|(slot, reference)| {
                let wording = wording_of(reference.wording);
                let at = wordings.iter().position(|w| *w == wording).expect("asked");
                (*slot, created[at].clone())
            })
            .collect();
        self.set_refs(doc, slots, |slot| numbers[&slot].clone());
        Ok(())
    }

    fn move_document(&mut self, doc: DocId, to: PlaceId) -> Outcome {
        let entry = self.docs.get(&doc).ok_or(Refusal::NotApplicable)?;
        let destination = self.places.get(&to).ok_or(Refusal::NotApplicable)?;
        let own = Owner::Document(entry.id.clone());
        let taken = destination.kind == PlaceKind::Unfiled
            && destination
                .owner
                .as_ref()
                .is_some_and(|owner| *owner != own);
        if entry.place == to || taken {
            return Err(Refusal::NotApplicable);
        }
        let from = entry.place;
        let translation = self.transfer(doc, to, None);
        let entry = self.docs.get_mut(&doc).expect("a document");
        // Gap 11: the move's own Undo is the only step left.
        entry.undo = vec![Step::Move {
            from,
            back: inverse(&translation),
        }];
        Ok(())
    }

    fn undo(&mut self, doc: DocId) -> Outcome {
        let place = self.docs.get(&doc).ok_or(Refusal::NotApplicable)?.place;
        let views = self.views(place);
        let entry = self.docs.get_mut(&doc).expect("a document");
        if self.fault == Some(Fault::MoveBack)
            && matches!(entry.undo.last(), Some(Step::Move { .. }))
        {
            return Err(Refusal::NotApplicable);
        }
        let step = entry.undo.pop().ok_or(Refusal::NotApplicable)?;
        match step {
            // Decision 37: a move back, never refused; the move cleared the
            // document's Redo.
            Step::Move { from, back } => {
                self.transfer(doc, from, Some(&back));
                self.docs.get_mut(&doc).expect("a document").undo.clear();
            }
            // An occurrence of a name forgotten since stays (Decision 52).
            Step::Marks(slots) => {
                let mut taken = Vec::new();
                for (slot, before, set) in slots.into_iter().rev() {
                    if entry.refs[slot].as_ref() == Some(&set)
                        && Self::both_live(&views, before.as_ref(), &set)
                    {
                        entry.refs[slot] = before.clone();
                        if before.is_none() {
                            entry.undone.insert(slot, set.name.clone());
                        }
                        taken.push((slot, before, set));
                    }
                }
                if !taken.is_empty() {
                    taken.reverse();
                    entry.redo.push(Step::Marks(taken));
                }
            }
            // An opposite the table refuses is skipped with a notice, and
            // the step goes (docs/specs/names-actions.md).
            Step::Table(mut step) => {
                let crossed = step.checks.clone();
                entry.door.undo(&mut step).map_err(undo_refused)?;
                Self::follow(entry, &crossed, &step);
                entry.redo.push(Step::Table(step));
            }
        }
        Ok(())
    }

    fn redo(&mut self, doc: DocId) -> Outcome {
        let place = self.docs.get(&doc).ok_or(Refusal::NotApplicable)?.place;
        let views = self.views(place);
        let entry = self.docs.get_mut(&doc).expect("a document");
        let step = entry.redo.pop().ok_or(Refusal::NotApplicable)?;
        match step {
            // An occurrence stays whose name, before or after the action,
            // was forgotten since.
            Step::Marks(slots) => {
                let mut again = Vec::new();
                for (slot, before, set) in slots {
                    if entry.refs[slot] == before && Self::both_live(&views, before.as_ref(), &set)
                    {
                        entry.refs[slot] = Some(set.clone());
                        again.push((slot, before, set));
                    }
                }
                if !again.is_empty() {
                    entry.undo.push(Step::Marks(again));
                }
            }
            Step::Move { .. } => unreachable!("an Undo never puts a move in Redo"),
            // The action again, only while the table is as the step found
            // it; refused, the step goes (docs/specs/names-actions.md).
            Step::Table(mut step) => {
                let crossed = step.checks.clone();
                entry.door.redo(&mut step).map_err(undo_refused)?;
                Self::follow(entry, &crossed, &step);
                entry.undo.push(Step::Table(step));
            }
        }
        Ok(())
    }

    fn make_reply(&mut self, reply: ReplyId, doc: DocId, slots: &[usize]) -> Outcome {
        let mut tokens = Vec::new();
        for slot in slots {
            let alias = self.shown_alias(doc, *slot).ok_or(Refusal::NotApplicable)?;
            let door = &self.docs[&doc].door;
            let holder = door.alias_holder(&alias).expect("a shown alias is held");
            tokens.push((alias, holder));
        }
        if tokens.is_empty() {
            return Err(Refusal::NotApplicable);
        }
        self.replies.insert(reply, (doc, tokens));
        Ok(())
    }

    /// Decisions 59, 76: a token whose alias the reply already binds keeps
    /// that name; only an alias new to the reply is read from the table.
    /// An edit may leave no alias: the reply keeps its id all the same.
    fn edit_reply(&mut self, reply: ReplyId, doc: DocId, slots: &[usize]) -> Outcome {
        let Some((of, held)) = self.replies.get(&reply) else {
            return Err(Refusal::NotApplicable);
        };
        if *of != doc {
            return Err(Refusal::NotApplicable);
        }
        let door = &self.docs[&doc].door;
        let mut tokens = Vec::new();
        for slot in slots {
            let alias = self.shown_alias(doc, *slot).ok_or(Refusal::NotApplicable)?;
            let bound = held.iter().find(|(was, _)| *was == alias);
            let name = match bound {
                Some((_, id)) => id.clone(),
                None => door.alias_holder(&alias).expect("a shown alias is held"),
            };
            tokens.push((alias, name));
        }
        self.replies.get_mut(&reply).expect("a reply").1 = tokens;
        Ok(())
    }

    fn place_of(&self, doc: DocId) -> PlaceId {
        self.docs[&doc].place
    }

    fn reference(&self, doc: DocId, slot: usize) -> Option<u32> {
        let reference = self.docs[&doc].refs[slot].as_ref()?;
        Some(self.intern(&reference.name))
    }

    fn shown_alias(&self, doc: DocId, slot: usize) -> Option<String> {
        let entry = self.docs.get(&doc)?;
        let reference = entry.refs.get(slot)?.as_ref()?;
        // The door's own: a forgotten name shows as itself (names.md).
        entry.door.shown(&reference.name).map(|view| view.alias)
    }

    fn restore(&self, doc: DocId, slot: usize) -> Restored {
        let entry = &self.docs[&doc];
        let Some(reference) = &entry.refs[slot] else {
            return Restored::Unmarked;
        };
        let named = entry.door.name(&reference.name).expect("a name");
        let held = named
            .wordings
            .iter()
            .find(|(no, _)| *no == reference.wording);
        match held {
            Some((_, wording)) if !named.forgotten => Restored::Wording(wording.to_string()),
            _ => Restored::Nowhere,
        }
    }

    fn reply_names(&self, reply: ReplyId) -> Vec<Option<u32>> {
        let tokens = &self.replies[&reply].1;
        tokens.iter().map(|(_, id)| Some(self.intern(id))).collect()
    }

    /// docs/specs/names-replies.md: the fullest wording of the name the
    /// token shows as, else of the names merged into it (Decision 78); a
    /// forgotten name's token restores nothing.
    fn restore_reply(&self, reply: ReplyId) -> Vec<Restored> {
        let (doc, tokens) = &self.replies[&reply];
        let door = &self.docs[doc].door;
        (tokens.iter())
            .map(|(_, id)| {
                let Some(shown) = door
                    .shown(id)
                    .filter(|_| door.name(id).is_some_and(|named| !named.forgotten))
                else {
                    return Restored::Nowhere;
                };
                let merged = door.names().into_iter().filter(|other| {
                    other.id != shown.id
                        && door.shown(&other.id).is_some_and(|end| end.id == shown.id)
                });
                let wording = fullest(&shown).or_else(|| {
                    let best = merged.max_by_key(|other| {
                        fullest(other).map_or(0, |wording| wording.chars().count())
                    });
                    best.and_then(|other| fullest(&other))
                });
                wording.map_or(Restored::Nowhere, Restored::Wording)
            })
            .collect()
    }

    fn names(&self, place: PlaceId) -> Vec<model::NameView<u32>> {
        (self.views(place).into_iter())
            .map(|view| {
                let mut aliases = view.earlier.clone();
                if !aliases.contains(&view.alias) {
                    aliases.push(view.alias.clone());
                }
                model::NameView {
                    id: self.intern(&view.id),
                    category: model_category(view.category),
                    alias: view.alias,
                    aliases,
                    wordings: view.wordings.iter().map(|(_, w)| w.to_string()).collect(),
                    link: view.merged_into.map(|id| self.intern(&id)),
                    forgotten: view.forgotten,
                }
            })
            .collect()
    }
}

/// `translation` the other way: for the Undo of the move it made.
fn inverse(translation: &Translation) -> Translation {
    Translation {
        names: (translation.names.iter())
            .map(|(from, to)| (to.clone(), from.clone()))
            .collect(),
        wordings: (translation.wordings.iter())
            .map(|(from, to)| (to.clone(), from.clone()))
            .collect(),
    }
}

/// The points where the model's transfer and names-moves.md bring a move's
/// names apart (#1589 note); `VaultCore::differs` reads them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Point {
    Wordings = 1,
    Names = 2,
    Matching = 3,
}

/// `ops`, moves and all, side by side with the model as
/// `check::run_against` runs them, aliases aside: the first step the two
/// part at, or a rule broken. With it, the points of the first move (or its
/// Undo) where the two bring names apart, before that step: empty, no such
/// move explains it.
fn with_moves(ops: &[Op]) -> (BTreeSet<Point>, Result<(), Failure>) {
    let mut points = BTreeSet::new();
    let result = compare_moving(ops, &mut points, &mut 0);
    (points, result)
}

/// [`with_moves`]: a parting such a move explains is returned once every
/// step has run, each harness checking its rules to the last and every
/// step compared: where the documents are always, and an outcome or
/// restoration unless it is [`Tied`] to the names a move brought apart.
/// `applied` counts the steps both applied.
fn compare_moving(
    ops: &[Op],
    points: &mut BTreeSet<Point>,
    applied: &mut usize,
) -> Result<(), Failure> {
    compare_faulty(ops, None, points, applied)
}

/// [`compare_moving`], where the door refuses what `fault` names from its
/// step on.
fn compare_faulty(
    ops: &[Op],
    fault: Option<(usize, Fault)>,
    points: &mut BTreeSet<Point>,
    applied: &mut usize,
) -> Result<(), Failure> {
    let mut reference = check::Harness::new(Model::new());
    reference.same_aliases = false;
    let mut other = check::Harness::new(VaultCore::new());
    // The wordings of the groups each move that parted brought, by the
    // places they part in.
    let mut apart: BTreeSet<(PlaceId, String)> = BTreeSet::new();
    // The documents a waived outcome left with different Undo histories,
    // until a move both apply starts them again.
    let mut unsynced = BTreeSet::new();
    let mut parted = None;
    for (step, op) in ops.iter().enumerate() {
        if let Some((from, fault)) = fault
            && step == from
        {
            other.core.fault = Some(fault);
        }
        let Some(action) = reference.resolve(op) else {
            continue;
        };
        if let Action::Undo(doc) | Action::Redo(doc) = &action
            && unsynced.contains(doc)
        {
            continue;
        }
        let core = &other.core;
        // An Unfiled document moves nowhere Unfiled (desktop.md): its table
        // is its own, where the model gives it a new one the door has not.
        if let Action::Move {
            doc,
            new_unfiled: true,
            ..
        } = &action
            && core.places[&core.place_of(*doc)].kind == PlaceKind::Unfiled
        {
            continue;
        }
        let moving = match &action {
            Action::Move { doc, to, .. } if core.place_of(*doc) != *to => Some((*doc, *to, None)),
            Action::Undo(doc) => match core.docs.get(doc).and_then(|entry| entry.undo.last()) {
                Some(Step::Move { from, back }) => Some((*doc, *from, Some(back))),
                _ => None,
            },
            _ => None,
        };
        if let Some((doc, to, back)) = moving {
            let from = core.place_of(doc);
            let (at, wordings) = core.differs(doc, to, back);
            if !at.is_empty() {
                points.extend(at);
                apart.extend(wordings.iter().map(|w| (from, w.clone())));
                apart.extend(wordings.into_iter().map(|w| (to, w)));
            }
            // A document with such a name takes them where it goes.
            let tied = Tied {
                wordings: &apart,
                core,
                model: &reference.core,
            };
            if tied.document(doc) {
                let taken: Vec<_> = (apart.iter())
                    .filter(|(place, _)| *place == from)
                    .map(|(_, w)| (to, w.clone()))
                    .collect();
                apart.extend(taken);
            }
        }
        let expected = reference.apply(step, &action).map_err(|failure| Failure {
            rule: "the reference model keeps the rules",
            detail: failure.to_string(),
            ..failure
        })?;
        let got = other.apply(step, &action)?;
        *applied += 1;
        let tied = Tied {
            wordings: &apart,
            core: &other.core,
            model: &reference.core,
        };
        if let Err(failure) = compared(
            step,
            &action,
            (&got, &expected),
            (&other, &reference),
            &tied,
        ) {
            if !explained(points, &failure) {
                return Err(failure);
            }
            parted.get_or_insert(failure);
        }
        match (&action, got.is_ok(), expected.is_ok()) {
            (Action::Move { doc, .. }, true, true) => _ = unsynced.remove(doc),
            (_, ours, theirs) if ours != theirs => unsynced.extend(history(&action)),
            _ => {}
        }
    }
    parted.map_or(Ok(()), Err)
}

/// The document whose Undo history `action` adds to: a row's has none.
fn history(action: &Action) -> Option<DocId> {
    match action {
        Action::Name { doc, .. }
        | Action::AddWording { doc, .. }
        | Action::NewAlias { doc, .. } => Some(*doc),
        Action::Rename { name: at, .. }
        | Action::Merge { name: at, .. }
        | Action::Unmerge(at)
        | Action::Forget(at)
        | Action::SetCategory { name: at, .. } => match at {
            At::Occurrence { doc, .. } => Some(*doc),
            At::Row { .. } => None,
        },
        Action::Move { doc, .. } | Action::Undo(doc) | Action::Redo(doc) => Some(*doc),
        _ => None,
    }
}

/// One step of [`compare_moving`]: where the documents are, then the
/// outcome, then what each occurrence restores and each reply holds. A
/// difference [`Tied`] to the names a move brought apart keeps
/// [`OUTCOME`] or [`RESTORATIONS`]; any other is [`UNTIED`].
fn compared(
    step: usize,
    action: &Action,
    (got, expected): (&Outcome, &Outcome),
    (other, reference): (&check::Harness<VaultCore>, &check::Harness<Model>),
    tied: &Tied<'_>,
) -> Result<(), Failure> {
    let (mut want, mut have) = (reference.observe(), other.observe());
    if want.places != have.places {
        return Err(Failure {
            step,
            rule: PLACES,
            detail: format!("model {:?}\ncore {:?}", want.places, have.places),
        });
    }
    want.shown.clear();
    have.shown.clear();
    // A name a move brought apart takes a generated number in the table it
    // joins, so every later number there differs: a generated own alias
    // there is compared by which occurrences share it, not by its text.
    sharing(&mut want, tied);
    sharing(&mut have, tied);
    let mut untied = Vec::new();
    let mut waived = None;
    if got != expected {
        let detail = format!("{action:?}: {got:?}, model {expected:?}");
        if tied.action(action) {
            waived = Some((OUTCOME, detail));
        } else {
            untied.push(detail);
        }
    }
    if want != have {
        let slots: BTreeSet<&(DocId, usize)> = (want.restored.keys())
            .chain(want.own_alias.keys())
            .chain(have.own_alias.keys())
            .collect();
        for at in slots {
            let pair = |o: &check::Observation| {
                (o.restored.get(at).cloned(), o.own_alias.get(at).cloned())
            };
            if pair(&want) != pair(&have) && !tied.occurrence(at.0, at.1) {
                untied.push(format!(
                    "{at:?}: model {:?}, core {:?}",
                    pair(&want),
                    pair(&have)
                ));
            }
        }
        untied.extend(untied_replies(&want, &have, tied));
        waived.get_or_insert((RESTORATIONS, format!("model {want:?}\ncore {have:?}")));
    }
    if !untied.is_empty() {
        let detail = format!("{action:?}: {}", untied.join("; "));
        return Err(Failure {
            step,
            rule: UNTIED,
            detail,
        });
    }
    match waived {
        Some((rule, detail)) => Err(Failure { step, rule, detail }),
        None => Ok(()),
    }
}

/// The replies that differ where no name a move brought apart explains it.
fn untied_replies(
    want: &check::Observation,
    have: &check::Observation,
    tied: &Tied<'_>,
) -> Vec<String> {
    let mut untied = Vec::new();
    let replies: BTreeSet<&ReplyId> = want.replies.keys().chain(have.replies.keys()).collect();
    for reply in replies {
        let read = |o: &check::Observation| o.replies.get(reply).cloned().unwrap_or_default();
        let (tokens, theirs) = (read(want), read(have));
        // A token is read in its reply's document, wherever that went.
        let place = (tied.core.replies.get(reply))
            .and_then(|(doc, _)| tied.core.docs.get(doc))
            .map(|entry| entry.place);
        let token_tied = |token: &Option<check::Group>| {
            token.as_ref().is_some_and(|group| {
                place.is_some_and(|place| group.1.iter().any(|w| tied.holds(place, w)))
                    || tied.group(group)
            })
        };
        // A reply one side made and the other refused, or made shorter,
        // is tied when each token one side reads and the other lacks is:
        // a tied token explains only itself, and the untied ones both
        // read are the same, in order (#1649 item 9, #1674 review).
        let apart = match tokens.len() == theirs.len() {
            true => (tokens.iter().zip(&theirs))
                .any(|(a, b)| a != b && !token_tied(a) && !token_tied(b)),
            false => {
                let untied_of = |side: &[Option<check::Group>]| -> Vec<_> {
                    side.iter().filter(|t| !token_tied(t)).cloned().collect()
                };
                untied_of(&tokens) != untied_of(&theirs)
            }
        };
        if apart {
            untied.push(format!("{reply:?}: model {tokens:?}, core {theirs:?}"));
        }
    }
    untied
}

/// Each generated own alias in a place where a move brought names apart,
/// as the first occurrence there that shares it.
fn sharing(observation: &mut check::Observation, tied: &Tied<'_>) {
    let generated = |alias: &str| {
        alias.rsplit_once('_').is_some_and(|(prefix, n)| {
            !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && !prefix.is_empty()
        })
    };
    let mut first: BTreeMap<(PlaceId, String), String> = BTreeMap::new();
    for ((doc, slot), alias) in &mut observation.own_alias {
        let place = observation.places[doc];
        if generated(alias) && tied.wordings.iter().any(|(at, _)| *at == place) {
            let at = format!("{doc:?} {slot}");
            *alias = first.entry((place, alias.clone())).or_insert(at).clone();
        }
    }
}

const PLACES: &str = "the same places as the model";
const OUTCOME: &str = "the same outcome as the model";
const RESTORATIONS: &str = "the same restorations as the model";
const UNTIED: &str = "the same as the model, for the names no move brought apart";

/// What a difference after a move that brought names apart may come from:
/// a name whose group, in either core, holds a wording one such move
/// brought, in a place it parted in or a document with it went to. Read
/// anew at each step, so it follows a later merge.
struct Tied<'a> {
    wordings: &'a BTreeSet<(PlaceId, String)>,
    core: &'a VaultCore,
    model: &'a Model,
}

impl Tied<'_> {
    /// Whether `wording` was brought apart in `place`.
    fn holds(&self, place: PlaceId, wording: &str) -> bool {
        self.wordings.contains(&(place, wording.to_owned()))
    }

    /// Whether the group of `name` in `place` holds a wording brought apart.
    fn name<C: NamesCore>(&self, core: &C, place: PlaceId, name: C::Name) -> bool {
        let views = core.names(place);
        let root = |mut at: C::Name| {
            for _ in 0..=views.len() {
                match views.iter().find(|v| v.id == at).and_then(|v| v.link) {
                    Some(next) => at = next,
                    None => break,
                }
            }
            at
        };
        let group = root(name);
        (views.iter())
            .filter(|view| root(view.id) == group)
            .any(|view| view.wordings.iter().any(|w| self.holds(place, w)))
    }

    /// An occurrence whose text is such a wording, or that refers to such a
    /// name in either core.
    fn occurrence(&self, doc: DocId, slot: usize) -> bool {
        let Some(entry) = self.core.docs.get(&doc) else {
            return false;
        };
        let Some(text) = entry.text.get(slot) else {
            return false;
        };
        let place = entry.place;
        self.holds(place, &text.wording)
            || (self.core.reference(doc, slot)).is_some_and(|n| self.name(self.core, place, n))
            || (self.model.reference(doc, slot)).is_some_and(|n| self.name(self.model, place, n))
    }

    fn at(&self, at: &At) -> bool {
        match at {
            At::Occurrence { doc, slot } => self.occurrence(*doc, *slot),
            At::Row { place, alias } => {
                (self.core.places.contains_key(place) && self.row(self.core, *place, alias))
                    || self.row(self.model, *place, alias)
            }
        }
    }

    /// The row whose own alias is `alias` in `place`, in one core.
    fn row<C: NamesCore>(&self, core: &C, place: PlaceId, alias: &str) -> bool {
        let row = (core.names(place).into_iter()).find(|view| view.alias == alias);
        row.is_some_and(|view| self.name(core, place, view.id))
    }

    fn document(&self, doc: DocId) -> bool {
        let slots = self.core.docs.get(&doc).map_or(0, |entry| entry.text.len());
        (0..slots).any(|slot| self.occurrence(doc, slot))
    }

    fn slots(&self, doc: DocId, slots: &[usize]) -> bool {
        slots.iter().any(|slot| self.occurrence(doc, *slot))
    }

    fn group(&self, (occurrences, wordings): &check::Group) -> bool {
        (occurrences.iter()).any(|(doc, slot)| {
            let place = self.core.docs.get(doc).map(|entry| entry.place);
            place.is_some_and(|place| wordings.iter().any(|w| self.holds(place, w)))
                || self.occurrence(*doc, *slot)
        })
    }

    /// An action on such a name, or on a document that has one.
    fn action(&self, action: &Action) -> bool {
        match action {
            Action::NewProject(_) | Action::AddDocument { .. } => false,
            Action::DeleteDocument(doc)
            | Action::Move { doc, .. }
            | Action::Undo(doc)
            | Action::Redo(doc) => self.document(*doc),
            Action::Name { doc, slots }
            | Action::NewAlias { doc, slots }
            | Action::Reply { doc, slots, .. }
            | Action::EditReply { doc, slots, .. } => self.slots(*doc, slots),
            Action::AddWording { doc, slots, to } => self.slots(*doc, slots) || self.at(to),
            Action::Rename { name, .. }
            | Action::Unmerge(name)
            | Action::Forget(name)
            | Action::SetCategory { name, .. } => self.at(name),
            Action::Merge { name, into } => self.at(name) || self.at(into),
        }
    }
}

/// Whether a move that brought names apart at `points` explains `failure`:
/// only a later outcome or restoration, which read the names it brought.
/// A rule either harness checks, or where a document is, it never does.
fn explained(points: &BTreeSet<Point>, failure: &Failure) -> bool {
    !points.is_empty() && [OUTCOME, RESTORATIONS].contains(&failure.rule)
}

/// Whether `ops` part from the model where no move brought names apart
/// before, or break a rule.
fn unexplained(ops: &[Op]) -> bool {
    match with_moves(ops) {
        (_, Ok(())) => false,
        (points, Err(failure)) => !explained(&points, &failure),
    }
}

/// The model's sequences from `seeds`, moves and all, against the model:
/// every step after a move the two bring apart is compared too, and a
/// rule broken, or a parting no such move explains, fails. Shrinks the
/// first that does.
fn keeps_the_model_rules_moving(seeds: Range<u64>) {
    for seed in seeds {
        let ops = generate::sequence(seed);
        if unexplained(&ops) {
            let ops = check::shrink(&ops, unexplained);
            let failure = with_moves(&ops).1.expect_err("still fails");
            panic!("seed {seed}: {failure}\n{}", generate::rust(&ops));
        }
    }
}

/// The first 150 sequences whose first move brought apart differs at
/// `point` alone and that part from the model: their seeds and why.
fn differences(point: Point) -> Vec<(u64, Failure)> {
    let alone = BTreeSet::from([point]);
    (1..=150)
        .filter_map(|seed| match with_moves(&generate::sequence(seed)) {
            (points, Err(failure)) if points == alone => Some((seed, failure)),
            _ => None,
        })
        .collect()
}

fn the_model_follows(point: Point) {
    let failed = differences(point);
    let seeds: Vec<u64> = failed.iter().map(|(seed, _)| *seed).collect();
    assert!(
        failed.is_empty(),
        "{point:?}: seeds {seeds:?}; first: {}",
        failed[0].1
    );
}

/// The model's sequence for `seed`, its moves left out.
fn without_moves(seed: u64) -> Vec<Op> {
    let ops = generate::sequence(seed).into_iter();
    ops.filter(|op| !matches!(op.kind, Kind::MoveToProject | Kind::MoveToUnfiled))
        .collect()
}

/// How many reply edits the model applies in `ops`.
fn reply_edits(ops: &[Op], aliases: bool) -> usize {
    let mut model = check::Harness::new(Model::new());
    model.same_aliases = aliases;
    for (step, op) in ops.iter().enumerate() {
        if let Some(action) = model.resolve(op) {
            let _ = model
                .apply(step, &action)
                .expect("the model keeps its rules");
        }
    }
    model
        .counts
        .get(&("edit reply", true))
        .copied()
        .unwrap_or(0)
}

/// The model's sequences from `seeds`, its moves left out, side by side
/// with the model: each outcome and restoration the same, and the rules
/// kept. The names list's rows and the aliases shown are left to the
/// survey: the model keeps an Unfiled table its document's delete takes
/// away (#1589). Shrinks the first that fails.
fn keeps_the_model_rules(seeds: Range<u64>) {
    let run = |ops: &[Op]| check::run_against(VaultCore::new(), ops, false);
    let mut ran = 0;
    for seed in seeds.clone() {
        let ops = without_moves(seed);
        if run(&ops).is_err() {
            let ops = check::shrink(&ops, |ops| run(ops).is_err());
            let failure = run(&ops).expect_err("still fails");
            panic!("seed {seed}: {failure}\n{}", generate::rust(&ops));
        }
        ran += 1;
    }
    assert_eq!(ran, seeds.end - seeds.start);
}

/// Seeds per test: 15 leave room under nextest's two minutes on a hosted
/// 3-vCPU runner, where 75 ran out on Windows (#1649 item 8).
const SEEDS: u64 = 15;

/// One test per [`SEEDS`] of the model's first 300 sequences, so they run
/// side by side: `name = n` checks seeds `1 + n * SEEDS` on.
macro_rules! seeded {
    ($check:ident: $($name:ident = $n:literal),* $(,)?) => {$(
        #[test]
        fn $name() {
            $check(1 + $n * SEEDS..1 + ($n + 1) * SEEDS);
        }
    )*};
}

seeded!(keeps_the_model_rules:
    the_door_keeps_the_model_rules_01 = 0, the_door_keeps_the_model_rules_02 = 1,
    the_door_keeps_the_model_rules_03 = 2, the_door_keeps_the_model_rules_04 = 3,
    the_door_keeps_the_model_rules_05 = 4, the_door_keeps_the_model_rules_06 = 5,
    the_door_keeps_the_model_rules_07 = 6, the_door_keeps_the_model_rules_08 = 7,
    the_door_keeps_the_model_rules_09 = 8, the_door_keeps_the_model_rules_10 = 9,
    the_door_keeps_the_model_rules_11 = 10, the_door_keeps_the_model_rules_12 = 11,
    the_door_keeps_the_model_rules_13 = 12, the_door_keeps_the_model_rules_14 = 13,
    the_door_keeps_the_model_rules_15 = 14, the_door_keeps_the_model_rules_16 = 15,
    the_door_keeps_the_model_rules_17 = 16, the_door_keeps_the_model_rules_18 = 17,
    the_door_keeps_the_model_rules_19 = 18, the_door_keeps_the_model_rules_20 = 19,
);

// The same sequences with their moves.
seeded!(keeps_the_model_rules_moving:
    the_door_moves_as_the_model_01 = 0, the_door_moves_as_the_model_02 = 1,
    the_door_moves_as_the_model_03 = 2, the_door_moves_as_the_model_04 = 3,
    the_door_moves_as_the_model_05 = 4, the_door_moves_as_the_model_06 = 5,
    the_door_moves_as_the_model_07 = 6, the_door_moves_as_the_model_08 = 7,
    the_door_moves_as_the_model_09 = 8, the_door_moves_as_the_model_10 = 9,
    the_door_moves_as_the_model_11 = 10, the_door_moves_as_the_model_12 = 11,
    the_door_moves_as_the_model_13 = 12, the_door_moves_as_the_model_14 = 13,
    the_door_moves_as_the_model_15 = 14, the_door_moves_as_the_model_16 = 15,
    the_door_moves_as_the_model_17 = 16, the_door_moves_as_the_model_18 = 17,
    the_door_moves_as_the_model_19 = 18, the_door_moves_as_the_model_20 = 19,
);

/// Whether `ops` break a rule as the two runs above check them: without
/// their moves, then with them where [`unexplained`] says so. Moves the
/// product cannot make are left out first ([`possible`]).
fn breaks(ops: &[Op]) -> Result<(), Failure> {
    let ops = &possible(ops);
    let still: Vec<Op> = (ops.iter())
        .filter(|op| !matches!(op.kind, Kind::MoveToProject | Kind::MoveToUnfiled))
        .copied()
        .collect();
    check::run_against(VaultCore::new(), &still, false)?;
    match unexplained(ops) {
        true => with_moves(ops).1,
        false => Ok(()),
    }
}

/// `ops` without a move the product cannot make: an Unfiled document
/// moves nowhere Unfiled (desktop.md), where the model would give it a
/// table of its own the door has not (#1638). As #1637 leaves such moves
/// out of `compare_moving`.
fn possible(ops: &[Op]) -> Vec<Op> {
    // Resolved as `compare_moving` resolves them: aliases aside, a step
    // points at the same occurrence or row.
    let replay = |ops: &[Op]| {
        let mut harness = check::Harness::new(Model::new());
        harness.same_aliases = false;
        for (step, op) in ops.iter().enumerate() {
            if let Some(action) = harness.resolve(op) {
                let _ = harness.apply(step, &action);
            }
        }
        harness
    };
    let (mut harness, mut unfiled, mut kept) = (replay(&[]), BTreeSet::new(), Vec::new());
    for op in ops {
        let Some(action) = harness.resolve(op) else {
            kept.push(*op);
            continue;
        };
        match &action {
            Action::AddDocument {
                place,
                new_unfiled: true,
                ..
            } => _ = unfiled.insert(*place),
            Action::Move {
                doc,
                to,
                new_unfiled: true,
            } => {
                if unfiled.contains(&harness.observe().places[doc]) {
                    // Resolving it took a handle: start again without it.
                    harness = replay(&kept);
                    continue;
                }
                unfiled.insert(*to);
            }
            _ => {}
        }
        let _ = harness.apply(kept.len(), &action);
        kept.push(*op);
    }
    kept
}

/// #1638's sequence, as the drill found it: an Unfiled document moved to
/// a new Unfiled place, a name forgotten there, the move undone. The long
/// run leaves the move out, and the rest keeps the rules.
#[test]
fn the_long_run_leaves_out_a_move_from_unfiled_to_unfiled() {
    use generate::op;
    let ops = [
        op(Kind::AddDocument, 2, 55160, 0),
        op(Kind::Name, 2354, 34680, 14633),
        op(Kind::MoveToUnfiled, 55847, 7289, 20291),
        op(Kind::Forget, 25483, 6662, 34323),
        op(Kind::Undo, 179, 0, 0),
    ];
    let mut without = ops.to_vec();
    without.remove(2);
    assert_eq!(possible(&ops), without);
    breaks(&ops).expect("keeps the rules");
}

/// A move to Unfiled after an Undo it depends on is kept: the Undo takes
/// back the rename, not the move into the Project, when the steps resolve
/// as `compare_moving` resolves them (#1640's review).
#[test]
fn the_long_run_keeps_a_move_the_product_can_make() {
    use generate::op;
    let ops = [
        op(Kind::NewProject, 0, 0, 0),
        op(Kind::AddDocument, 1, 55160, 0),
        op(Kind::Name, 0, 0, 0),
        op(Kind::MoveToProject, 0, 0, 0),
        op(Kind::Rename, 0, 0, 0),
        op(Kind::Undo, 0, 0, 0),
        op(Kind::MoveToUnfiled, 0, 0, 0),
    ];
    assert_eq!(possible(&ops), ops);
}

/// The nightly's long run (`just names-core`, #1635): the model's
/// sequences from `MDOC_NAMES_CORE_SEED` for `MDOC_NAMES_CORE_SECONDS`,
/// by the model's own search, which shrinks the first that breaks a rule.
/// With `MDOC_NAMES_CORE_FOUND`, it goes into that file as a pin for
/// [`open::OPEN`], and the run passes: the nightly opens an issue with it
/// (scripts/ci/found-issue.sh). A sequence in `OPEN` is not run.
#[test]
#[ignore = "the long run: just names-core"]
fn the_door_keeps_the_model_rules_long() {
    let number = |name: &str, or: u64| {
        (std::env::var(name).ok()).map_or(or, |value| value.parse().expect("a number"))
    };
    let seconds = number("MDOC_NAMES_CORE_SECONDS", 300);
    let seed = number("MDOC_NAMES_CORE_SEED", 1_000_000);
    let until = Instant::now() + Duration::from_secs(seconds);
    let open: Vec<Vec<Op>> = (open::OPEN.iter())
        .map(|(seed, _, _)| generate::sequence(*seed))
        .collect();
    let check = |ops: &[Op]| match open.iter().any(|open| open == ops) {
        true => Ok(()),
        false => breaks(ops),
    };
    let found = match check::search(seed..u64::MAX, Some(until), check) {
        Ok(ran) => return eprintln!("{ran} sequences from seed {seed}"),
        Err(found) => found,
    };
    let check::Found { seed, ops, failure } = *found;
    let pin = format!(
        "seed {seed}: {failure}\n\n({seed}, {:?}, {}),\n",
        failure.rule,
        generate::rust(&ops)
    );
    match std::env::var_os("MDOC_NAMES_CORE_FOUND") {
        Some(file) => {
            eprintln!("{pin}");
            std::fs::write(file, pin).expect("the found file");
        }
        None => panic!("{pin}"),
    }
}

/// An open issue's sequence that passes is fixed: move it to
/// [`open::FOUND`].
#[test]
fn every_open_sequence_still_fails() {
    for (seed, rule, ops) in open::OPEN {
        match breaks(ops) {
            Ok(()) => panic!("seed {seed} passes:\n{}", generate::rust(ops)),
            Err(failure) if failure.rule == *rule => {}
            Err(failure) => panic!("seed {seed} fails for another reason: {failure}"),
        }
    }
}

/// Every sequence found and fixed still keeps the rules.
#[test]
fn every_found_sequence_passes() {
    for (seed, ops) in open::FOUND {
        if let Err(failure) = breaks(ops) {
            panic!("seed {seed}: {failure}\n{}", generate::rust(ops));
        }
    }
}

/// The long run's sequences, as it writes them: (seed, the rule broken,
/// the shortest steps).
mod open {
    #[allow(unused_imports)]
    use mdoc_names_model::generate::{Kind::*, Op, op};

    /// The ones that break a rule while their issue is open; the long run
    /// skips their seeds.
    pub const OPEN: &[(u64, &str, &[Op])] = &[];

    /// The ones fixed since, as they failed without their fix.
    pub const FOUND: &[(u64, &[Op])] = &[];
}

/// A move the two bring apart explains a later outcome or restoration
/// that differs; never a rule broken, by the door or the model, nor a
/// document somewhere else; and nothing without such a move.
#[test]
fn a_difference_explains_only_what_reads_the_names_it_brought() {
    let failure = |rule| Failure {
        step: 3,
        rule,
        detail: String::new(),
    };
    let apart = BTreeSet::from([Point::Names]);
    for rule in [OUTCOME, RESTORATIONS] {
        assert!(explained(&apart, &failure(rule)), "{rule}");
        assert!(!explained(&BTreeSet::new(), &failure(rule)), "{rule}");
    }
    for rule in [
        "the reference model keeps the rules",
        "a move changes only its destination",
        "every document restores each name where it stood",
        PLACES,
        UNTIED,
    ] {
        assert!(!explained(&apart, &failure(rule)), "{rule}");
    }
}

/// A parting a move explains leaves the rest of its sequence to run, each
/// harness checking its rules at every later step.
#[test]
fn a_parting_a_move_explains_runs_every_later_step() {
    // It parts at step 28 of 77, and both harnesses apply 72 steps.
    let seed = 46;
    let (mut points, mut applied) = (BTreeSet::new(), 0);
    let failure =
        compare_moving(&generate::sequence(seed), &mut points, &mut applied).expect_err("parts");
    assert!(explained(&points, &failure), "{failure}");
    assert!(
        applied > failure.step + 1,
        "seed {seed}: stopped at {failure}"
    );
}

/// Seed 183 parts at step 50, where document 4 moves to a new Unfiled
/// place: the door refusing from step 51 on is still found, at the steps
/// that read no name the move brought apart.
fn parted_then_refusing(fault: Fault) -> Failure {
    let ops = generate::sequence(183);
    let mut points = BTreeSet::new();
    let parting = compare_moving(&ops, &mut points, &mut 0).expect_err("parts");
    assert!(explained(&points, &parting), "{parting}");
    assert_eq!(parting.step, 50, "{parting}");
    compare_faulty(&ops, Some((51, fault)), &mut BTreeSet::new(), &mut 0).expect_err("refuses")
}

/// After a parting, where every document is stays compared: the Undo of
/// another document's move, at step 59, is not waived (#1649).
#[test]
fn a_parting_keeps_every_later_move_compared() {
    let failure = parted_then_refusing(Fault::MoveBack);
    assert_eq!((failure.step, failure.rule), (59, PLACES), "{failure}");
}

/// After a parting, a step on a name the move did not bring stays
/// compared: a rename of the name made at step 51, at step 52 (#1649).
#[test]
fn a_parting_keeps_the_names_it_did_not_bring_compared() {
    let failure = parted_then_refusing(Fault::Rename);
    assert_eq!((failure.step, failure.rule), (52, UNTIED), "{failure}");
}

/// Two Projects, each with a document that says Penrow.
fn two_penrows<C: NamesCore>(core: &mut C) {
    let penrow = Occurrence {
        wording: "Penrow".to_owned(),
        category: model::Category::Person,
    };
    for (doc, place) in [(DocId(3), PlaceId(1)), (DocId(4), PlaceId(2))] {
        core.create_place(place, PlaceKind::Project);
        core.add_document(doc, place, vec![penrow.clone()]);
    }
}

/// A wording a move brought apart in Project 1 ties nothing in Project 2,
/// where the same spelling is another person (#1652 review).
#[test]
fn a_wording_brought_apart_ties_only_its_own_places() {
    let (mut core, mut model) = (VaultCore::new(), Model::new());
    two_penrows(&mut core);
    two_penrows(&mut model);
    let wordings = BTreeSet::from([(PlaceId(1), "Penrow".to_owned())]);
    let tied = Tied {
        wordings: &wordings,
        core: &core,
        model: &model,
    };
    assert!(tied.occurrence(DocId(3), 0));
    assert!(!tied.occurrence(DocId(4), 0));
    assert!(!tied.document(DocId(4)));

    // A reply one side made and the other has not is tied by the names it
    // reads, and only by them.
    let reply = |doc: DocId| check::Observation {
        places: BTreeMap::from([(DocId(3), PlaceId(1)), (DocId(4), PlaceId(2))]),
        restored: BTreeMap::new(),
        replies: BTreeMap::from([(
            ReplyId(9),
            vec![Some((
                BTreeSet::from([(doc, 0)]),
                BTreeSet::from(["Penrow".to_owned()]),
            ))],
        )]),
        shown: BTreeMap::new(),
        own_alias: BTreeMap::new(),
    };
    let mut none = reply(DocId(3));
    none.replies.clear();
    assert!(untied_replies(&reply(DocId(3)), &none, &tied).is_empty());
    assert_eq!(untied_replies(&none, &reply(DocId(4)), &tied).len(), 1);

    // Only a generated own alias, and only in a place where names parted,
    // is compared by sharing: a rename that did nothing stays found.
    let mut aliases = reply(DocId(3));
    aliases.own_alias = BTreeMap::from([
        ((DocId(3), 0), "PERSON_2".to_owned()),
        ((DocId(3), 1), "CLIENT".to_owned()),
        ((DocId(4), 0), "PERSON_2".to_owned()),
    ]);
    sharing(&mut aliases, &tied);
    let shared: Vec<&str> = aliases.own_alias.values().map(String::as_str).collect();
    assert_eq!(shared, ["DocId(3) 0", "CLIENT", "PERSON_2"]);
}

/// A faulty door that drops a reply's token of a name no move brought
/// apart is found, though a token of one it brought survives: only the
/// tokens one side lacks are waived, each by its own name (#1649 item 9).
#[test]
fn a_reply_missing_a_token_is_tied_only_by_that_token() {
    let (mut core, mut model) = (VaultCore::new(), Model::new());
    two_penrows(&mut core);
    two_penrows(&mut model);
    let wordings = BTreeSet::from([(PlaceId(1), "Penrow".to_owned())]);
    let tied = Tied {
        wordings: &wordings,
        core: &core,
        model: &model,
    };
    let token = |doc: DocId| {
        Some((
            BTreeSet::from([(doc, 0)]),
            BTreeSet::from(["Penrow".to_owned()]),
        ))
    };
    let reply = |tokens: Vec<Option<check::Group>>| check::Observation {
        places: BTreeMap::from([(DocId(3), PlaceId(1)), (DocId(4), PlaceId(2))]),
        restored: BTreeMap::new(),
        replies: BTreeMap::from([(ReplyId(9), tokens)]),
        shown: BTreeMap::new(),
        own_alias: BTreeMap::new(),
    };
    let model_reads = reply(vec![token(DocId(3)), token(DocId(4))]);
    // The door drops the untied token and keeps the tied one: found.
    let dropped = reply(vec![token(DocId(3))]);
    assert_eq!(untied_replies(&model_reads, &dropped, &tied).len(), 1);
    // It drops the tied token: waived, by that token.
    let kept_untied = reply(vec![token(DocId(4))]);
    assert!(untied_replies(&model_reads, &kept_untied, &tied).is_empty());
    // It drops the tied token and swaps two untied ones: found, as the
    // tokens both keep are compared in order (#1674 review).
    let other = |wording: &str| {
        Some((
            BTreeSet::from([(DocId(4), 1)]),
            BTreeSet::from([wording.to_owned()]),
        ))
    };
    let three = reply(vec![token(DocId(3)), token(DocId(4)), other("Ashdown")]);
    let swapped = reply(vec![other("Ashdown"), token(DocId(4))]);
    assert_eq!(untied_replies(&three, &swapped, &tied).len(), 1);
    let kept = reply(vec![token(DocId(4)), other("Ashdown")]);
    assert!(untied_replies(&three, &kept, &tied).is_empty());
}

/// Seed 1000064 shrunk: a reply moves with its document, and a token
/// whose name no occurrence refers to is tied by the reply's place.
#[test]
fn a_reply_token_is_tied_where_its_reply_went() {
    use generate::op;
    let ops = [
        op(Kind::NewProject, 0, 0, 0),
        op(Kind::NewProject, 0, 0, 0),
        op(Kind::AddDocument, 0, 37335, 0),
        op(Kind::AddDocument, 1, 548, 0),
        op(Kind::AddDocument, 2, 5208, 0),
        op(Kind::Name, 40843, 21337, 45796),
        op(Kind::AddDocument, 45473, 29712, 39938),
        op(Kind::AddWording, 2041, 43906, 34611),
        op(Kind::Reply, 7269, 64464, 44595),
        op(Kind::NewAlias, 24341, 62117, 19063),
        op(Kind::MoveToUnfiled, 63133, 7562, 51074),
    ];
    assert!(!unexplained(&ops), "{:?}", with_moves(&ops));
}

/// Seed 66 shrunk: an Unfiled document moved to a new Unfiled place, a
/// name forgotten there, then the move undone. The model's second table,
/// which the door has not, kept the name its Undo returns to.
#[test]
fn a_move_from_unfiled_to_unfiled_is_left_out() {
    use generate::op;
    let ops = [
        op(Kind::AddDocument, 2, 49141, 0),
        op(Kind::Name, 27236, 49713, 23186),
        op(Kind::MoveToUnfiled, 13470, 10099, 32015),
        op(Kind::Forget, 19756, 20990, 42129),
        op(Kind::Undo, 30666, 0, 0),
    ];
    let (points, result) = with_moves(&ops);
    assert!(points.is_empty());
    result.expect("the same as the model");
}

#[test]
#[ignore = "model transfer differs from names-moves.md (points 1–3, #1589 note) — enable when the model follows"]
fn a_move_brings_only_the_wordings_referred_to_as_the_model_does() {
    the_model_follows(Point::Wordings);
}

#[test]
#[ignore = "model transfer differs from names-moves.md (points 1–3, #1589 note) — enable when the model follows"]
fn a_move_brings_only_the_names_referred_to_as_the_model_does() {
    the_model_follows(Point::Names);
}

#[test]
#[ignore = "model transfer differs from names-moves.md (points 1–3, #1589 note) — enable when the model follows"]
fn a_move_matches_name_by_name_as_the_model_does() {
    the_model_follows(Point::Matching);
}

/// A Project with one document of two Person wordings, each named, the
/// second merged into the first.
fn two_merged<C: NamesCore>(core: &mut C) -> At {
    let person = |wording: &str| Occurrence {
        wording: wording.to_string(),
        category: model::Category::Person,
    };
    core.create_place(PlaceId(1), PlaceKind::Project);
    core.add_document(DocId(1), PlaceId(1), vec![person("Anna"), person("Boris")]);
    assert_eq!(core.name_wording(DocId(1), &[0]), Ok(()));
    assert_eq!(core.name_wording(DocId(1), &[1]), Ok(()));
    let at = |slot| At::Occurrence {
        doc: DocId(1),
        slot,
    };
    assert_eq!(core.merge(&at(1), &at(0)), Ok(()));
    at(1)
}

/// Each name's alias, category, whether it is merged and whether it is
/// forgotten: what two cores can compare.
type Table = Vec<(String, model::Category, bool, bool)>;

fn table<C: NamesCore>(core: &C) -> Table {
    let mut rows: Vec<_> = (core.names(PlaceId(1)).into_iter())
        .map(|view| {
            (
                view.alias,
                view.category,
                view.link.is_some(),
                view.forgotten,
            )
        })
        .collect();
    rows.sort();
    rows
}

/// Codex on #1618: a category change at an occurrence of a merged name
/// forgotten alone passes nothing, rather than the group it was linked to.
fn category_at_a_forgotten_occurrence<C: NamesCore>(mut core: C) -> (Outcome, Table) {
    let boris = two_merged(&mut core);
    assert_eq!(core.forget(&boris), Ok(()));
    let outcome = core.set_category(&boris, model::Category::Organization);
    (outcome, table(&core))
}

#[test]
fn a_category_change_at_a_forgotten_occurrence_does_nothing() {
    let (outcome, rows) = category_at_a_forgotten_occurrence(VaultCore::new());
    assert_eq!(outcome, Err(Refusal::NotApplicable));
    let (model_outcome, model_rows) = category_at_a_forgotten_occurrence(Model::new());
    assert_eq!(model_outcome, outcome);
    assert_eq!(rows, model_rows, "the door's table is the model's");
}

/// Codex on #1618: undoing a category change refreshes the merge step
/// before it, whose name the undo changed (docs/specs/names-actions.md).
fn undo_a_category_then_its_merge<C: NamesCore>(mut core: C) -> (Vec<Outcome>, Table) {
    let boris = two_merged(&mut core);
    let mut outcomes = vec![core.set_category(&boris, model::Category::Organization)];
    outcomes.push(core.undo(DocId(1)));
    outcomes.push(core.undo(DocId(1)));
    (outcomes, table(&core))
}

#[test]
fn undoing_a_category_change_then_its_merge_restores_both() {
    let (outcomes, rows) = undo_a_category_then_its_merge(VaultCore::new());
    assert_eq!(outcomes, vec![Ok(()); 3]);
    let (model_outcomes, model_rows) = undo_a_category_then_its_merge(Model::new());
    assert_eq!(model_outcomes, outcomes);
    assert_eq!(rows, model_rows, "the door's table is the model's");
}

/// One document merges Boris into Anna and changes the group's category;
/// the names list renames Anna; the document unmerges Boris and undoes
/// that. The category's Undo is then `Changed`: undoing the unmerge
/// changed Boris alone, and must not hide Anna's rename (Decision 52).
fn undo_after_another_rename<C: NamesCore>(mut core: C) -> Vec<Outcome> {
    let boris = two_merged(&mut core);
    let mut outcomes = vec![core.set_category(&boris, model::Category::Organization)];
    let anna = (core.names(PlaceId(1)).into_iter())
        .find(|view| view.link.is_none())
        .expect("the group's root")
        .alias;
    let row = At::Row {
        place: PlaceId(1),
        alias: anna,
    };
    outcomes.push(core.rename(&row, "CLIENT"));
    outcomes.push(core.unmerge(&boris));
    outcomes.push(core.undo(DocId(1)));
    outcomes.push(core.undo(DocId(1)));
    outcomes
}

#[test]
fn an_undo_does_not_hide_another_rename_of_a_name_its_step_checks() {
    let outcomes = undo_after_another_rename(VaultCore::new());
    assert_eq!(outcomes.last(), Some(&Err(Refusal::Changed)));
    assert_eq!(outcomes, undo_after_another_rename(Model::new()));
}

/// Rollup #1617 review: one document merges Boris into Anna, changes the
/// group's category, renames Anna and unmerges Boris, then undoes three
/// steps. Each undo moves the steps before it for the names it changed
/// only (Decision 84), so the rename and the unmerge undo and the category
/// still does.
fn undo_a_chain_of_one_document<C: NamesCore>(mut core: C) -> (Vec<Outcome>, Table) {
    let boris = two_merged(&mut core);
    let anna = At::Occurrence {
        doc: DocId(1),
        slot: 0,
    };
    let mut outcomes = vec![core.set_category(&boris, model::Category::Organization)];
    outcomes.push(core.rename(&anna, "CLIENT"));
    outcomes.push(core.unmerge(&boris));
    for _ in 0..3 {
        outcomes.push(core.undo(DocId(1)));
    }
    (outcomes, table(&core))
}

#[test]
fn undoing_a_chain_of_one_document_follows_each_name() {
    let (outcomes, rows) = undo_a_chain_of_one_document(VaultCore::new());
    assert_eq!(outcomes, vec![Ok(()); 6]);
    let (model_outcomes, model_rows) = undo_a_chain_of_one_document(Model::new());
    assert_eq!(model_outcomes, outcomes);
    assert_eq!(rows, model_rows, "the door's table is the model's");
}

/// names-actions.md: a document renames Anna twice, changes the group's
/// category and unmerges Boris, undoes all four and redoes all four. Each
/// replay moves the other steps' checks in Undo and in Redo for the names
/// it changed (Decision 84), so every Redo acts, and a fifth has nothing.
fn redo_a_chain_of_one_document<C: NamesCore>(mut core: C) -> (Vec<Outcome>, Table) {
    let boris = two_merged(&mut core);
    let anna = At::Occurrence {
        doc: DocId(1),
        slot: 0,
    };
    let mut outcomes = vec![core.rename(&anna, "B")];
    outcomes.push(core.rename(&anna, "C"));
    outcomes.push(core.set_category(&boris, model::Category::Organization));
    outcomes.push(core.unmerge(&boris));
    for _ in 0..4 {
        outcomes.push(core.undo(DocId(1)));
    }
    for _ in 0..5 {
        outcomes.push(core.redo(DocId(1)));
    }
    (outcomes, table(&core))
}

#[test]
fn redoing_a_chain_of_one_document_does_each_step_again() {
    let (outcomes, rows) = redo_a_chain_of_one_document(VaultCore::new());
    let mut expected = vec![Ok(()); 12];
    expected.push(Err(Refusal::NotApplicable));
    assert_eq!(outcomes, expected);
    let (model_outcomes, model_rows) = redo_a_chain_of_one_document(Model::new());
    assert_eq!(model_outcomes, outcomes);
    assert_eq!(rows, model_rows, "the door's table is the model's");
    assert!(rows.iter().any(|row| row.0 == "C"), "two Redos give C");
}

/// Decision 52: document 1 undoes its rename; document 2 renames the name
/// away and back. Document 1's Redo is then `Changed`, and the step goes.
fn redo_after_another_rename<C: NamesCore>(mut core: C) -> (Vec<Outcome>, Option<String>) {
    let boris = || Occurrence {
        wording: "Boris".to_string(),
        category: model::Category::Person,
    };
    core.create_place(PlaceId(1), PlaceKind::Project);
    core.add_document(DocId(1), PlaceId(1), vec![boris()]);
    core.add_document(DocId(2), PlaceId(1), vec![boris()]);
    let at = |doc| At::Occurrence { doc, slot: 0 };
    let mut outcomes = vec![core.name_wording(DocId(1), &[0])];
    outcomes.push(core.name_wording(DocId(2), &[0]));
    outcomes.push(core.rename(&at(DocId(1)), "WITNESS"));
    outcomes.push(core.undo(DocId(1)));
    outcomes.push(core.rename(&at(DocId(2)), "CLIENT"));
    outcomes.push(core.rename(&at(DocId(2)), "PERSON_1"));
    outcomes.push(core.redo(DocId(1)));
    outcomes.push(core.redo(DocId(1)));
    (outcomes, core.shown_alias(DocId(1), 0))
}

#[test]
fn a_redo_never_takes_back_another_documents_later_rename() {
    let (outcomes, shown) = redo_after_another_rename(VaultCore::new());
    let mut expected = vec![Ok(()); 6];
    expected.extend([Err(Refusal::Changed), Err(Refusal::NotApplicable)]);
    assert_eq!(outcomes, expected);
    assert_eq!(shown.as_deref(), Some("PERSON_1"));
    assert_eq!((outcomes, shown), redo_after_another_rename(Model::new()));
}

/// Two occurrences of Boris named together, then one given a new alias;
/// Undo joins them again and Redo parts them, in the door as in the model.
fn redo_a_new_alias<C: NamesCore>(mut core: C) -> (Vec<Outcome>, Vec<Option<String>>, bool) {
    let boris = || Occurrence {
        wording: "Boris".to_string(),
        category: model::Category::Person,
    };
    core.create_place(PlaceId(1), PlaceKind::Project);
    core.add_document(DocId(1), PlaceId(1), vec![boris(), boris()]);
    let mut outcomes = vec![core.name_wording(DocId(1), &[0, 1])];
    outcomes.push(core.new_alias(DocId(1), &[1]));
    outcomes.push(core.undo(DocId(1)));
    let joined = core.reference(DocId(1), 0) == core.reference(DocId(1), 1);
    outcomes.push(core.redo(DocId(1)));
    let parted = core.reference(DocId(1), 0) != core.reference(DocId(1), 1);
    let shown = (0..2)
        .map(|slot| core.shown_alias(DocId(1), slot))
        .collect();
    (outcomes, shown, joined && parted)
}

#[test]
fn a_redo_of_a_new_alias_parts_the_occurrences_again() {
    let (outcomes, shown, parted) = redo_a_new_alias(VaultCore::new());
    assert_eq!(outcomes, vec![Ok(()); 4]);
    assert!(parted, "Undo joins the two occurrences and Redo parts them");
    assert_ne!(shown[0], shown[1], "two names again after the Redo");
    assert_eq!((outcomes, shown, parted), redo_a_new_alias(Model::new()));
}

/// Decision 71, per occurrence: the first Anna named, then given a new
/// alias, the second added to that new name; three undos take back both
/// marks, and the two marked together each take back their own name, as
/// the model does.
fn mark_again_two_undone<C: NamesCore>(mut core: C) -> (Vec<Outcome>, Vec<Option<String>>) {
    let person = Occurrence {
        wording: "Anna".to_string(),
        category: model::Category::Person,
    };
    core.create_place(PlaceId(1), PlaceKind::Project);
    core.add_document(DocId(1), PlaceId(1), vec![person.clone(), person]);
    let first = At::Occurrence {
        doc: DocId(1),
        slot: 0,
    };
    let mut outcomes = vec![core.name_wording(DocId(1), &[0])];
    outcomes.push(core.new_alias(DocId(1), &[0]));
    outcomes.push(core.add_wording(DocId(1), &[1], &first));
    for _ in 0..3 {
        outcomes.push(core.undo(DocId(1)));
    }
    outcomes.push(core.name_wording(DocId(1), &[0, 1]));
    let shown = (0..2).map(|slot| core.shown_alias(DocId(1), slot));
    (outcomes, shown.collect())
}

#[test]
fn occurrences_marked_again_each_take_back_their_own_name() {
    let (outcomes, shown) = mark_again_two_undone(VaultCore::new());
    assert_eq!(outcomes, vec![Ok(()); 7]);
    assert_ne!(shown[0], shown[1], "two names, as before the undos");
    assert_eq!((outcomes, shown), mark_again_two_undone(Model::new()));
}

/// A name that holds "Peter" and "Peter Jackson": a reply made from the
/// short occurrence restores the fullest wording, the group's primary
/// one (names-replies.md). The gate compares a token by its group's
/// wordings only, so the very wording is compared here.
fn restore_a_two_wording_reply<C: NamesCore>(mut core: C) -> Vec<Restored> {
    let person = |wording: &str| Occurrence {
        wording: wording.to_string(),
        category: model::Category::Person,
    };
    core.create_place(PlaceId(1), PlaceKind::Project);
    core.add_document(
        DocId(1),
        PlaceId(1),
        vec![person("Peter"), person("Peter Jackson")],
    );
    assert_eq!(core.name_wording(DocId(1), &[0]), Ok(()));
    let peter = At::Occurrence {
        doc: DocId(1),
        slot: 0,
    };
    assert_eq!(core.add_wording(DocId(1), &[1], &peter), Ok(()));
    assert_eq!(core.make_reply(ReplyId(1), DocId(1), &[0, 1]), Ok(()));
    core.restore_reply(ReplyId(1))
}

#[test]
fn a_reply_restores_a_name_s_fullest_wording_as_the_model_does() {
    let restored = restore_a_two_wording_reply(VaultCore::new());
    let full = Restored::Wording("Peter Jackson".to_string());
    assert_eq!(restored, vec![full.clone(), full]);
    assert_eq!(restored, restore_a_two_wording_reply(Model::new()));
}

/// Seed 189 of the survey, shrunk: a name renamed back to a generated
/// alias of another category keeps it when its category turns to that
/// one, as the model does (Decision 87).
#[test]
fn a_category_change_keeps_a_current_alias_as_the_model_does() {
    use generate::op;
    let ops = [
        op(Kind::AddDocument, 2, 35704, 0),
        op(Kind::Name, 20312, 55422, 38054),
        op(Kind::SetCategory, 38744, 8955, 19263),
        op(Kind::Rename, 7332, 52775, 46727),
        op(Kind::Name, 13266, 42913, 60045),
        op(Kind::Undo, 47367, 26269, 13400),
        op(Kind::SetCategory, 20760, 56140, 15680),
    ];
    check::run_against(VaultCore::new(), &ops, true).expect("the model's restorations");
}

/// Decision 88: a category change undone takes back the generated alias
/// the name left last, PERSON_1, not the one it took last, PERSON_8
/// (survey seed 2295 shrunk). The model still reads it the other way
/// (#1589), so the door runs alone.
#[test]
fn undoing_a_category_change_takes_back_the_alias_shown_last() {
    use generate::op;
    let ops = [
        op(Kind::AddDocument, 0, 872, 0),
        op(Kind::AddDocument, 1, 47911, 0),
        op(Kind::AddDocument, 2, 17995, 0),
        op(Kind::Name, 48595, 7626, 7008),
        op(Kind::Rename, 41591, 24442, 33374),
        op(Kind::AddDocument, 27185, 22084, 61760),
        op(Kind::Undo, 39945, 0, 0),
        op(Kind::SetCategory, 22291, 56117, 42841),
        op(Kind::Undo, 57173, 38158, 52479),
    ];
    let harness = check::run(VaultCore::new(), &ops).expect("the rules");
    assert_eq!(
        harness.core.shown_alias(DocId(4), 3).as_deref(),
        Some("PERSON_1")
    );
}

/// Every way the door is run, how many of the model's 3000 sequences
/// pass, and each rule that fails with how often and its first seed
/// shrunk; it outlasts nextest's timeout: `cargo test -p mdoc-vault --test
/// names_model survey -- --ignored --nocapture`.
#[test]
#[ignore = "a report for #1589, not a check"]
fn survey() {
    type Check = fn(&[Op]) -> Result<(), Failure>;
    let modes: [(&str, bool, Check); 3] = [
        ("run", true, |ops| {
            check::run(VaultCore::new(), ops).map(drop)
        }),
        ("against the model, no aliases", false, |ops| {
            check::run_against(VaultCore::new(), ops, false)
        }),
        ("against the model, aliases", true, |ops| {
            check::run_against(VaultCore::new(), ops, true)
        }),
    ];
    let threads = std::thread::available_parallelism().map_or(4, usize::from) as u64;
    let seeds = 3000;
    for (mode, aliases, check) in modes {
        let outcomes: Vec<(u64, Option<&'static str>)> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads)
                .map(|worker| {
                    scope.spawn(move || {
                        let mine = (1..=seeds).filter(|seed| seed % threads == worker);
                        let run = mine.map(|seed| (seed, check(&without_moves(seed)).err()));
                        run.map(|(seed, failure)| (seed, failure.map(|f| f.rule)))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            workers
                .into_iter()
                .flat_map(|worker| worker.join().expect("ran"))
                .collect()
        });
        let passed = outcomes.iter().filter(|(_, rule)| rule.is_none()).count();
        let edited: Vec<usize> = (outcomes.iter())
            .filter(|(_, rule)| rule.is_none())
            .map(|(seed, _)| reply_edits(&without_moves(*seed), aliases))
            .filter(|edits| *edits > 0)
            .collect();
        let mut failed: BTreeMap<&'static str, (u64, u64)> = BTreeMap::new();
        for (seed, rule) in outcomes {
            if let Some(rule) = rule {
                let entry = failed.entry(rule).or_insert((0, seed));
                entry.0 += 1;
                entry.1 = entry.1.min(seed);
            }
        }
        println!(
            "== {mode}: {passed} of {seeds} passed; {} of them edit a reply, {} edits in all",
            edited.len(),
            edited.iter().sum::<usize>()
        );
        for (rule, (count, seed)) in failed {
            let fails = |ops: &[Op]| check(ops).is_err_and(|failure| failure.rule == rule);
            let ops = check::shrink(&without_moves(seed), fails);
            let failure = check(&ops).expect_err("still fails");
            println!(
                "-- {count} x {rule}; seed {seed} shrunk: {failure}\n{}",
                generate::rust(&ops)
            );
        }
    }
}

/// Decision 66 (#1649 item 3): deleting an Unfiled document removes its
/// stored table, not only refuses its rows, whether `then` filed it or left
/// it with forgotten stubs only.
fn deleting_removes_the_unfiled_table(then: impl FnOnce(&mut VaultCore, DocId)) {
    let mut core = VaultCore::new();
    let (doc, unfiled) = (DocId(1), PlaceId(1));
    core.create_place(unfiled, PlaceKind::Unfiled);
    let boris = Occurrence {
        wording: "Boris".to_owned(),
        category: model::Category::Person,
    };
    core.add_document(doc, unfiled, vec![boris]);
    assert_eq!(core.name_wording(doc, &[0]), Ok(()));
    then(&mut core, doc);
    let stored = core.table_file(&core.docs[&doc].id);
    assert!(
        matches!(stored.try_exists(), Ok(true)),
        "the Unfiled table is stored: {stored:?}"
    );
    core.delete_document(doc);
    assert!(
        matches!(stored.try_exists(), Ok(false)),
        "the Unfiled table is gone: {stored:?}"
    );
}

#[test]
fn deleting_a_filed_document_removes_its_unfiled_table() {
    deleting_removes_the_unfiled_table(|core, doc| {
        core.create_place(PlaceId(2), PlaceKind::Project);
        assert_eq!(core.move_document(doc, PlaceId(2)), Ok(()));
    });
}

#[test]
fn deleting_a_document_of_forgotten_stubs_removes_its_unfiled_table() {
    deleting_removes_the_unfiled_table(|core, doc| {
        assert_eq!(core.forget(&At::Occurrence { doc, slot: 0 }), Ok(()));
    });
}
