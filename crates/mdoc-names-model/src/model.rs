//! The reference model: a Project's names as #1527's Decisions state them,
//! read from the Decisions alone, as small and plain as it can be.
//!
//! Where the Decisions leave a choice open, the choice made here is marked
//! "Gap n", the number of the question on #1589.
use crate::core::{
    At, Category, DocId, NameView, NamesCore, Occurrence, Outcome, PlaceId, PlaceKind, Refusal,
    ReplyId, Restored,
};
use std::collections::{BTreeMap, BTreeSet};

/// A name's id. Fresh ids are unique across the model; a move carries an id
/// to the destination (Decision 1), so two tables may hold one id.
pub type Id = u64;

/// One name's record (Decision 15: a merged name keeps its own).
#[derive(Clone, Debug)]
struct Name {
    category: Category,
    alias: String,
    /// Every alias it holds or held, `alias` among them (Decision 27).
    aliases: Vec<String>,
    /// The aliases it showed and left, the one it left last at the end
    /// (Decision 88); `alias` is not among them.
    left: Vec<String>,
    /// Numbered by position: a reference says "wording 2" (Decision 33).
    wordings: Vec<String>,
    link: Option<Id>,
    /// A stub (Decision 26): no wordings, its aliases reserved.
    forgotten: bool,
    /// Whether `alias` is the user's own rather than a generated one: a
    /// change of category leaves a custom alias alone (Decision 72).
    custom: bool,
    /// The table's revision of its last alias, category or link change; an
    /// Undo checks it (Decision 52).
    changed: u64,
}

impl Name {
    /// A live name of `category` under a generated alias.
    fn new(category: Category, alias: String, wordings: Vec<String>, changed: u64) -> Self {
        Name {
            category,
            alias: alias.clone(),
            aliases: vec![alias],
            left: Vec::new(),
            wordings,
            link: None,
            forgotten: false,
            custom: false,
            changed,
        }
    }

    /// Shows `alias` from now on, leaving the one it showed.
    fn show(&mut self, alias: String) {
        if alias == self.alias {
            return;
        }
        self.left.retain(|held| *held != alias);
        if !self.aliases.contains(&alias) {
            self.aliases.push(alias.clone());
        }
        let from = std::mem::replace(&mut self.alias, alias);
        self.left.push(from);
    }
}

/// The category whose generated aliases `alias` has the shape of
/// (`PERSON_3`), if any.
fn generated(alias: &str) -> Option<Category> {
    let (prefix, n) = alias.rsplit_once('_')?;
    if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    [Category::Person, Category::Organization]
        .into_iter()
        .find(|category| category.prefix() == prefix)
}

/// A Project's one table of names (Decision 29), or an Unfiled document's.
#[derive(Clone, Debug)]
struct Table {
    kind: PlaceKind,
    names: BTreeMap<Id, Name>,
    /// Its names in the order it took them: a move admits in this order.
    order: Vec<Id>,
    /// The next number to try for each category's alias.
    next: BTreeMap<Category, u32>,
    /// An Unfiled place belongs to the first document it holds, for good:
    /// no other document moves into it (Gap 5).
    owner: Option<DocId>,
    /// One more for each change a name's `changed` records.
    revision: u64,
}

impl Table {
    fn new(kind: PlaceKind) -> Self {
        Table {
            kind,
            names: BTreeMap::new(),
            order: Vec::new(),
            next: BTreeMap::new(),
            owner: None,
            revision: 0,
        }
    }

    /// Takes `name` as `id`, after every name it took before; a record
    /// it reuses keeps its place.
    fn add(&mut self, id: Id, name: Name) {
        if self.names.insert(id, name).is_none() {
            self.order.push(id);
        }
    }

    fn live(&self, id: Id) -> bool {
        self.names.get(&id).is_some_and(|name| !name.forgotten)
    }

    /// A new revision, recorded as the last change of each of `ids`.
    fn touch(&mut self, ids: &[Id]) -> u64 {
        self.revision += 1;
        for id in ids {
            self.names.get_mut(id).expect("a name").changed = self.revision;
        }
        self.revision
    }

    /// [`Table::touch`], keeping each name's `changed` before it: the
    /// checks of the action's Undo.
    fn write(&mut self, ids: &[Id]) -> Checks {
        let before: Vec<u64> = ids.iter().map(|id| self.names[id].changed).collect();
        let revision = self.touch(ids);
        let checks = ids.iter().zip(before);
        Checks(
            checks
                .map(|(id, before)| (*id, (before, revision)))
                .collect(),
        )
    }

    /// Whether `id`'s merge links pass through `through`, `id` itself
    /// included.
    fn passes(&self, id: Id, through: Id) -> bool {
        let mut at = id;
        for _ in 0..=self.names.len() {
            if at == through {
                return true;
            }
            match self.names.get(&at).and_then(|name| name.link) {
                Some(next) => at = next,
                None => return false,
            }
        }
        panic!("a merge link cycle through {id}");
    }

    /// Decision 72: a name takes `category`; a generated alias becomes its
    /// current generated one of that category (Decision 87), else the one
    /// of that category it showed last (Decision 88), else a new one.
    fn recategorize(&mut self, id: Id, category: Category) {
        let name = &self.names[&id];
        let alias = if name.custom {
            None
        } else {
            let earlier = (std::iter::once(&name.alias).chain(name.left.iter().rev()))
                .find(|alias| generated(alias) == Some(category))
                .cloned();
            Some(match earlier {
                Some(alias) => alias,
                None => self.number(category),
            })
        };
        let name = self.names.get_mut(&id).expect("a name");
        name.category = category;
        if let Some(alias) = alias {
            name.show(alias);
        }
    }

    /// The name that holds or held `alias`, if any.
    fn alias_holder(&self, alias: &str) -> Option<Id> {
        self.names
            .iter()
            .find(|(_, name)| name.aliases.iter().any(|held| held == alias))
            .map(|(id, _)| *id)
    }

    /// A numbered alias no name here holds or held. Gap 4: the numbering
    /// skips aliases it did not give, so one alias never names two names.
    fn number(&mut self, category: Category) -> String {
        let mut n = self.next.get(&category).copied().unwrap_or(1);
        loop {
            let alias = format!("{}_{n}", category.prefix());
            n += 1;
            if self.alias_holder(&alias).is_none() {
                self.next.insert(category, n);
                return alias;
            }
        }
    }

    /// The name at the end of `id`'s merge links: its group's shown name.
    fn root(&self, id: Id) -> Id {
        let mut at = id;
        for _ in 0..=self.names.len() {
            match self.names.get(&at).and_then(|name| name.link) {
                Some(next) => at = next,
                None => return at,
            }
        }
        panic!("a merge link cycle through {id}");
    }

    /// Every name whose root is `root`, `root` among them.
    fn group(&self, root: Id) -> Vec<Id> {
        self.names
            .keys()
            .copied()
            .filter(|id| self.root(*id) == root)
            .collect()
    }

    /// The roots of the live groups whose names hold `wording` in `category`.
    fn holder_groups(&self, wording: &str, category: Category) -> BTreeSet<Id> {
        self.names
            .iter()
            .filter(|(_, name)| {
                !name.forgotten
                    && name.category == category
                    && name.wordings.iter().any(|w| w == wording)
            })
            .map(|(id, _)| self.root(*id))
            .collect()
    }

    /// Decision 3: the name a wording joins by itself, when exactly one
    /// holds it. Gap 13: a merged group counts as one holder; within it, the
    /// root if it holds the wording, else its oldest name that does.
    fn single_holder(&self, wording: &str, category: Category) -> Option<Id> {
        let groups = self.holder_groups(wording, category);
        let [root] = groups.into_iter().collect::<Vec<_>>()[..] else {
            return None;
        };
        let holds = |id: &Id| self.names[id].wordings.iter().any(|w| w == wording);
        if holds(&root) {
            return Some(root);
        }
        self.group(root).into_iter().find(|id| holds(id))
    }

    /// Decision 3 at a move, for a name new here (Gap 2): the one group
    /// holding its wordings, if exactly one does and no wording of it is
    /// held by two.
    fn wording_link(&self, wordings: &[String], category: Category) -> Option<Id> {
        let mut all = BTreeSet::new();
        for wording in wordings {
            let groups = self.holder_groups(wording, category);
            if groups.len() > 1 {
                return None;
            }
            all.extend(groups);
        }
        let [root] = all.into_iter().collect::<Vec<_>>()[..] else {
            return None;
        };
        Some(root)
    }

    /// names.md: the numbering rises with every custom alias of a
    /// generated one's shape, and names-moves.md with every alias a move
    /// adds, so it never gives a number below one taken.
    fn rise_over(&mut self, alias: &str) {
        let Some(category) = generated(alias) else {
            return;
        };
        let n = alias
            .rsplit_once('_')
            .and_then(|(_, n)| n.parse::<u32>().ok());
        if let Some(n) = n {
            let next = self.next.entry(category).or_insert(1);
            *next = (*next).max(n.saturating_add(1));
        }
    }

    /// Gap 3, names-moves.md: `admit` decides before it changes the table. Each
    /// name a move added (`arrivals`, in the source's order) keeps the
    /// alias it brought when no name of the table `before` the move holds
    /// or held it, the numbering rising over each kept; then each other
    /// takes a generated one, so none is taken by a name the same move
    /// added.
    fn name_arrivals(&mut self, before: &Table, arrivals: &[Id]) {
        let mut renumbered = Vec::new();
        for id in arrivals {
            let alias = self.names[id].alias.clone();
            if before.alias_holder(&alias).is_none() {
                self.rise_over(&alias);
            } else {
                renumbered.push(*id);
            }
        }
        for id in renumbered {
            let alias = self.number(self.names[&id].category);
            let name = self.names.get_mut(&id).expect("an arrival");
            name.alias = alias.clone();
            name.aliases = vec![alias];
            name.custom = false;
        }
    }

    fn wording_number(&mut self, id: Id, wording: &str) -> usize {
        let wordings = &mut self.names.get_mut(&id).expect("a name").wordings;
        match wordings.iter().position(|w| w == wording) {
            Some(k) => k,
            None => {
                wordings.push(wording.to_owned());
                wordings.len() - 1
            }
        }
    }
}

/// A marked occurrence's reference: name X, wording number k.
type Ref = (Id, usize);

/// Decision 52: for each name a step's Undo checks, its `changed` before
/// the action, and the revision the Undo accepts: the action's, or that of
/// an Undo of this document's later step that followed it with no other
/// change of the name between.
#[derive(Clone, Debug)]
struct Checks(BTreeMap<Id, (u64, u64)>);

impl Checks {
    fn at(&self, id: Id) -> u64 {
        self.0[&id].1
    }
}

/// One step of a document's Undo (Decision 39).
#[derive(Clone, Debug)]
enum Step {
    /// Marks, Add wording and New alias: each slot's reference before and
    /// the one the action set.
    Marks(Vec<(usize, Option<Ref>, Ref)>),
    /// A name step (Decision 52), with the checks of its Undo. It keeps
    /// whether each alias was the user's own, for Undo and Redo to give
    /// back (Decision 86).
    Rename {
        name: Id,
        from: String,
        to: String,
        from_custom: bool,
        to_custom: bool,
        checks: Checks,
    },
    Merge {
        name: Id,
        into: Id,
        checks: Checks,
    },
    Unmerge {
        name: Id,
        from: Id,
        checks: Checks,
    },
    /// Decision 72: every name the action changed, with its category before.
    Category {
        name: Id,
        from: Vec<(Id, Category)>,
        to: Category,
        checks: Checks,
    },
    /// The move's translation reversed: destination id to source id.
    Move {
        from: PlaceId,
        back: BTreeMap<Id, Id>,
    },
}

impl Step {
    /// The checks of a name step's Undo.
    fn checks(&mut self) -> Option<&mut Checks> {
        match self {
            Step::Rename { checks, .. }
            | Step::Merge { checks, .. }
            | Step::Unmerge { checks, .. }
            | Step::Category { checks, .. } => Some(checks),
            Step::Marks(_) | Step::Move { .. } => None,
        }
    }
}

#[derive(Clone, Debug)]
struct Doc {
    place: PlaceId,
    text: Vec<Occurrence>,
    refs: Vec<Option<Ref>>,
    undo: Vec<Step>,
    /// The steps its Undo took back, last on top: each `redo` does one
    /// again. A new step of the document, or a move, clears it.
    redo: Vec<Step>,
    /// Decision 6a: the name each occurrence had when its mark was undone,
    /// so marking it again gives the same name back. A move forgets them.
    undone: BTreeMap<usize, Id>,
}

#[derive(Clone, Debug)]
struct Reply {
    doc: DocId,
    /// Each alias token as the reply holds it, and the name it is bound to.
    tokens: Vec<(String, Id)>,
}

/// Faults that can be switched on to show the checks catch them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Flaws {
    /// A rename to an alias another name holds takes it from that name.
    pub rename_takes_alias: bool,
    /// A rename to an alias another name holds gives it to both.
    pub rename_shares_alias: bool,
    /// Forget leaves the names merged into the one forgotten (not Decision 16).
    pub forget_spares_merged: bool,
    /// A move keeps each reference's wording number, not its wording.
    pub move_keeps_wording_numbers: bool,
    /// A move says it moved and leaves the document where it was.
    pub move_leaves_document: bool,
    /// A reply restores each name to its shortest wording.
    pub reply_restores_shortest: bool,
    /// A move into a place holding the group's names apart merges them.
    pub move_links_held_apart: bool,
    /// A rename binds the reply tokens of the renamed name to a homonym.
    pub rename_rebinds_replies: bool,
    /// An Undo or a Redo moves other documents' occurrences to their
    /// group's root, where it holds the same wording.
    pub replay_rebinds_other_documents: bool,
    /// A delete leaves the Unfiled table its document owns (not Decision 66).
    pub delete_keeps_unfiled_table: bool,
    /// A Redo of marks points each occurrence at its group's root where the
    /// root holds the same wording: it restores and shows the same.
    pub redo_marks_the_root: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    places: BTreeMap<PlaceId, Table>,
    docs: BTreeMap<DocId, Doc>,
    replies: BTreeMap<ReplyId, Reply>,
    /// The Unfiled place each document's own table was last at: it
    /// belongs to the document for good (Decision 66), wherever it enters
    /// Unfiled again.
    unfiled: BTreeMap<DocId, PlaceId>,
    last_id: Id,
    pub flaws: Flaws,
    /// How often each rule of a move was taken, to show the random test
    /// reaches them.
    pub hits: BTreeMap<&'static str, usize>,
}

impl Model {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_flaws(flaws: Flaws) -> Self {
        Model {
            flaws,
            ..Self::default()
        }
    }

    /// The live names no document of `place` refers to (Decision 34).
    /// Gap 15: a saved reply does not count as a use.
    pub fn unused(&self, place: PlaceId) -> Vec<Id> {
        let Some(table) = self.places.get(&place) else {
            return Vec::new();
        };
        let used: BTreeSet<Id> = (self.docs.values())
            .filter(|doc| doc.place == place)
            .flat_map(|doc| doc.refs.iter().flatten().map(|(id, _)| *id))
            .collect();
        table
            .names
            .iter()
            .filter(|(id, name)| !name.forgotten && !used.contains(id))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Pairs of live groups that show apart and share a wording: the "Same
    /// name as ..." rows of Decision 25, by their roots. Of either category:
    /// the user resolves one of each by a change of category and a merge
    /// (Decision 75).
    pub fn duplicates(&self, place: PlaceId) -> Vec<(Id, Id)> {
        let Some(table) = self.places.get(&place) else {
            return Vec::new();
        };
        let mut pairs = BTreeSet::new();
        for name in table.names.values().filter(|name| !name.forgotten) {
            for wording in &name.wordings {
                let groups: Vec<Id> = [Category::Person, Category::Organization]
                    .into_iter()
                    .flat_map(|category| table.holder_groups(wording, category))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                for (i, a) in groups.iter().enumerate() {
                    for b in &groups[i + 1..] {
                        pairs.insert((*a, *b));
                    }
                }
            }
        }
        pairs.into_iter().collect()
    }

    fn hit(&mut self, rule: &'static str) {
        *self.hits.entry(rule).or_default() += 1;
    }

    fn fresh_id(&mut self) -> Id {
        self.last_id += 1;
        self.last_id
    }

    fn table_of(&self, doc: DocId) -> &Table {
        &self.places[&self.docs[&doc].place]
    }

    fn table_of_mut(&mut self, doc: DocId) -> &mut Table {
        let place = self.docs[&doc].place;
        self.places.get_mut(&place).expect("a place")
    }

    /// The place and the name `at` points at.
    fn name_at(&self, at: &At) -> Result<(PlaceId, Id), Refusal> {
        match at {
            At::Occurrence { doc, slot } => {
                let doc = self.docs.get(doc).ok_or(Refusal::NotApplicable)?;
                let reference = doc
                    .refs
                    .get(*slot)
                    .copied()
                    .flatten()
                    .ok_or(Refusal::NotApplicable)?;
                Ok((doc.place, reference.0))
            }
            At::Row { place, alias } => {
                let table = self.places.get(place).ok_or(Refusal::NotApplicable)?;
                // Decision 66: an Unfiled table goes with its document, so
                // a place it is not at now, filed or Unfiled elsewhere,
                // keeps only a view, whose rows refuse.
                let left = table.kind == PlaceKind::Unfiled
                    && (table.owner)
                        .and_then(|owner| self.docs.get(&owner))
                        .is_some_and(|doc| doc.place != *place);
                if left {
                    return Err(Refusal::NotApplicable);
                }
                let found = table.names.iter().find(|(_, name)| name.alias == *alias);
                found
                    .map(|(id, _)| (*place, *id))
                    .ok_or(Refusal::NotApplicable)
            }
        }
    }

    /// The place and live root of the group at `at` (Gap 12: rows are
    /// groups). A forgotten name shows as itself, so it acts on no group
    /// (names.md, forget).
    fn row_at(&self, at: &At) -> Result<(PlaceId, Id), Refusal> {
        let (place, id) = self.name_at(at)?;
        let table = &self.places[&place];
        let root = table.root(id);
        if table.live(id) && table.live(root) {
            Ok((place, root))
        } else {
            Err(Refusal::NotApplicable)
        }
    }

    fn table_mut(&mut self, place: PlaceId) -> &mut Table {
        self.places.get_mut(&place).expect("a place")
    }

    /// The wording and category of unmarked occurrences of one wording.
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

    fn set_refs(&mut self, doc: DocId, slots: &[usize], set: impl Fn(usize) -> Ref) {
        let doc = self.docs.get_mut(&doc).expect("a document");
        let mut step = Vec::new();
        for slot in slots {
            let reference = set(*slot);
            step.push((*slot, doc.refs[*slot], reference));
            doc.refs[*slot] = Some(reference);
        }
        doc.undo.push(Step::Marks(step));
        doc.redo.clear();
    }

    /// A step in the acting document's Undo; a row has none.
    fn push_step(&mut self, at: &At, step: Step) {
        if let At::Occurrence { doc, .. } = at {
            let doc = self.docs.get_mut(doc).expect("a document");
            doc.undo.push(step);
            doc.redo.clear();
        }
    }

    /// Writes the names a name step's Undo or Redo changed, and moves the
    /// step to the other stack with this write as its checks.
    ///
    /// So only another document's later action blocks this document's other
    /// steps (Decision 52): a step accepts this revision for a name only
    /// where nothing changed that name between what the step accepts and
    /// the write this one took back or did again.
    fn replay(&mut self, doc: DocId, mut step: Step, changed: &[Id], how: Replayed) {
        let place = self.docs[&doc].place;
        let table = self.places.get_mut(&place).expect("a place");
        let written = table.write(changed);
        let revision = table.revision;
        let stored = std::mem::replace(step.checks().expect("a name step"), written);
        let current = self.docs.get_mut(&doc).expect("a document");
        for other in current.undo.iter_mut().chain(&mut current.redo) {
            let Some(checks) = other.checks() else {
                continue;
            };
            for (id, (_, at)) in &mut checks.0 {
                if stored.0.get(id).is_some_and(|(before, _)| before <= at) {
                    *at = revision;
                }
            }
        }
        match how {
            Replayed::Undo => current.redo.push(step),
            Replayed::Redo => current.undo.push(step),
        }
        if self.flaws.replay_rebinds_other_documents {
            // The fault: other documents' occurrences move to their group's
            // root where it holds the same wording, so each still restores
            // and shows as before.
            let table = &self.places[&place];
            for (other, held) in &mut self.docs {
                if *other == doc || held.place != place {
                    continue;
                }
                for (id, k) in held.refs.iter_mut().flatten() {
                    let root = table.root(*id);
                    let Some(wording) = table.names[id].wordings.get(*k) else {
                        continue;
                    };
                    let wordings = &table.names[&root].wordings;
                    if let Some(n) = wordings.iter().position(|w| w == wording) {
                        (*id, *k) = (root, n);
                    }
                }
            }
        }
    }

    /// The move function (Decision 37): admits the document's names into
    /// `to`'s table and translates its references and its replies' tokens;
    /// the translation, by source id.
    ///
    /// `back`, for the Undo of a move, is that move's translation reversed.
    /// Gap 6: a name goes back to the id the source still holds, unless it
    /// was forgotten since the move (it stays forgotten, Decision 22).
    fn transfer(
        &mut self,
        doc: DocId,
        to: PlaceId,
        back: Option<&BTreeMap<Id, Id>>,
    ) -> BTreeMap<Id, Id> {
        let from = self.docs[&doc].place;
        let mut brought: BTreeSet<Id> = self.docs[&doc]
            .refs
            .iter()
            .flatten()
            .map(|(id, _)| *id)
            .collect();
        for reply in self.replies.values().filter(|reply| reply.doc == doc) {
            brought.extend(reply.tokens.iter().map(|(_, id)| *id));
        }
        // Decision 66: an Unfiled document's table is its own for good, so
        // it enters Unfiled again into that table, empty only the first
        // time (names-move-undo.md). From Unfiled, nothing is admitted.
        if self.places[&to].kind == PlaceKind::Unfiled
            && let Some(own) = self.unfiled.get(&doc).copied().filter(|own| *own != to)
        {
            let table = self.places[&own].clone();
            self.places.insert(to, table);
            self.unfiled.insert(doc, to);
            if own == from {
                let doc = self.docs.get_mut(&doc).expect("a document");
                doc.place = to;
                doc.undone.clear();
                doc.redo.clear();
                return brought.into_iter().map(|id| (id, id)).collect();
            }
        }
        let source = self.places[&from].clone();
        // Decision 3's wording links read the destination as it stood
        // before the move, never names this move brought.
        let before = self.places[&to].clone();
        let mut translation = BTreeMap::new();
        for id in &brought {
            let Some(original) = back.and_then(|back| back.get(id)) else {
                continue;
            };
            if self.places[&to].names[original].forgotten == source.names[id].forgotten {
                translation.insert(*id, *original);
                self.hit("undo of a move: back to the source's id");
            } else {
                self.hit("undo of a move: forgotten since, stays forgotten");
            }
        }
        let (forgotten, live): (Vec<Id>, Vec<Id>) = (brought.iter().copied())
            .filter(|id| !translation.contains_key(id))
            .partition(|id| source.names[id].forgotten);
        // A forgotten name arrives on its own, linked to nothing: it shows
        // its own alias wherever it is (Decision 22, names-moves.md).
        for member in forgotten {
            let id = self.admit_forgotten(&source, member, to);
            translation.insert(member, id);
        }
        let roots: BTreeSet<Id> = live.iter().map(|id| source.root(*id)).collect();
        for root in roots {
            let members: Vec<Id> = (source.group(root).into_iter())
                .filter(|id| !translation.contains_key(id) && !source.names[id].forgotten)
                .collect();
            if !members.is_empty() {
                self.admit_live_group(&source, &before, &members, to, &mut translation);
            }
        }
        // In the source's order, as the core's `admit` reads it.
        let arrivals: Vec<Id> = (source.order.iter())
            .filter_map(|id| translation.get(id).copied())
            .filter(|id| !before.names.contains_key(id))
            .collect();
        // It takes them in that order too, a forgotten one included, so a
        // later move reads them in it.
        let destination = self.table_mut(to);
        destination.order.retain(|id| !arrivals.contains(id));
        destination.order.extend(&arrivals);
        destination.name_arrivals(&before, &arrivals);
        let keep_numbers = self.flaws.move_keeps_wording_numbers;
        let refs = self.docs[&doc].refs.clone();
        let destination = self.places.get_mut(&to).expect("a place");
        let mut moved = Vec::with_capacity(refs.len());
        for reference in refs {
            moved.push(reference.map(|(id, k)| {
                let new = translation[&id];
                if destination.names[&new].forgotten {
                    return (new, 0);
                }
                let wording = source.names[&id].wordings[k].clone();
                if keep_numbers && k < destination.names[&new].wordings.len() {
                    return (new, k);
                }
                // Gap 1: a wording the destination's name lacks is added.
                (new, destination.wording_number(new, &wording))
            }));
        }
        for reply in self.replies.values_mut().filter(|reply| reply.doc == doc) {
            for token in &mut reply.tokens {
                token.1 = translation[&token.1];
            }
        }
        let destination = self.table_mut(to);
        if destination.kind == PlaceKind::Unfiled {
            destination.owner.get_or_insert(doc);
            self.unfiled.insert(doc, to);
        }
        let doc = self.docs.get_mut(&doc).expect("a document");
        doc.refs = moved;
        doc.place = to;
        doc.undone.clear();
        doc.redo.clear();
        translation
    }

    /// Decision 22: a forgotten name arrives forgotten: its old id, or a
    /// new one if the destination holds that id live (Gap 14: a forgotten
    /// record of it there is reused); its alias unless the destination gave
    /// it, else one the destination never gave. The id, and whether a
    /// record was added.
    ///
    /// A forgotten record of the id there is reused only when it shows the
    /// same alias, or the destination gave that alias to another name: the
    /// text keeps the alias it shows wherever it can (Decision 22).
    fn admit_forgotten(&mut self, source: &Table, member: Id, to: PlaceId) -> Id {
        let alias = &source.names[&member].alias;
        let destination = &self.places[&to];
        let id = match destination.names.get(&member) {
            Some(name)
                if name.forgotten
                    && (name.alias == *alias || destination.alias_holder(alias).is_some()) =>
            {
                self.hit("22: forgotten there too, reused");
                return member;
            }
            Some(name) if name.forgotten => {
                self.hit("22: forgotten there too, under another alias: a new id");
                self.fresh_id()
            }
            Some(_) => {
                self.hit("22: forgotten, its id live there: a new id");
                self.fresh_id()
            }
            None => {
                self.hit("22: forgotten, arrives forgotten");
                member
            }
        };
        let destination = self.places.get_mut(&to).expect("a place");
        insert_arrival(destination, &source.names[&member], id, None, true);
        id
    }

    /// Decisions 21 and 28 for one live merged group (or a single name).
    fn admit_live_group(
        &mut self,
        source: &Table,
        before: &Table,
        members: &[Id],
        to: PlaceId,
        translation: &mut BTreeMap<Id, Id>,
    ) {
        let destination = &self.places[&to];
        let held: Vec<Id> = members
            .iter()
            .copied()
            .filter(|id| destination.live(*id))
            .collect();
        let held_groups: BTreeSet<Id> = held.iter().map(|id| destination.root(*id)).collect();
        let arriving: Vec<Id> = members
            .iter()
            .copied()
            .filter(|id| !destination.live(*id))
            .collect();
        for id in &held {
            translation.insert(*id, *id);
        }
        // Decision 28: a name forgotten here arrives under a fresh id.
        for member in &arriving {
            let id = if self.places[&to].names.contains_key(member) {
                self.hit("28: forgotten here, a fresh id");
                self.fresh_id()
            } else {
                *member
            };
            translation.insert(*member, id);
        }
        if !held.is_empty() {
            self.hit("28: live here");
        }
        let rule = match (held_groups.len(), members.len()) {
            (_, 1) => "21: a single name",
            (0, _) => "21: a group, none held, arrives whole",
            (1, _) => "21: a group, held in one group, the rest linked to it",
            _ => "21: a group, held apart, comes apart",
        };
        self.hit(rule);
        let mut linked_by_wording = 0;
        let mut other_category = false;
        let category = source.names[&members[0]].category;
        let link_held = self.flaws.move_links_held_apart;
        let destination = self.places.get_mut(&to).expect("a place");
        match held_groups.len() {
            // None held: the group arrives whole, still merged, and its root
            // takes the wording link of Decision 3 (Gap 2).
            0 => {
                let wordings: Vec<String> = arriving
                    .iter()
                    .flat_map(|id| source.names[id].wordings.iter().cloned())
                    .collect();
                let root_link = before.wording_link(&wordings, category);
                linked_by_wording += usize::from(root_link.is_some());
                for member in &arriving {
                    // A link the Undo of a move translates to a name the
                    // destination recategorized since is not kept: the
                    // name arrives unlinked (Decision 73).
                    let link = match source.names[member].link {
                        Some(target) => (translation.get(&target).copied()).filter(|target| {
                            let kept = (destination.names.get(target))
                                .is_none_or(|name| name.category == category);
                            other_category |= !kept;
                            kept
                        }),
                        None => root_link,
                    };
                    let from = &source.names[member];
                    insert_arrival(destination, from, translation[member], link, false);
                }
            }
            // Those held are one group there: the rest arrive linked to it,
            // unless the destination gave it another category since: then
            // unlinked (Decision 73).
            1 => {
                let group = *held_groups.first().expect("one group");
                let link = (destination.names[&group].category == category).then_some(group);
                other_category = link.is_none() && !arriving.is_empty();
                for member in &arriving {
                    let from = &source.names[member];
                    insert_arrival(destination, from, translation[member], link, false);
                }
            }
            // Held apart: nothing is merged; each follows its own match.
            _ => {
                if link_held {
                    let roots: Vec<Id> = held_groups.iter().copied().collect();
                    destination.names.get_mut(&roots[1]).expect("a name").link = Some(roots[0]);
                }
                for member in &arriving {
                    let link = before.wording_link(&source.names[member].wordings, category);
                    linked_by_wording += usize::from(link.is_some());
                    let from = &source.names[member];
                    insert_arrival(destination, from, translation[member], link, false);
                }
            }
        }
        if linked_by_wording > 0 {
            self.hit("3: a name new there links by its wording");
        }
        if other_category {
            self.hit("73: another category there, arrives unlinked");
        }
    }
}

/// Which way a name step was replayed.
enum Replayed {
    Undo,
    Redo,
}

/// Decision 52: `id` is live and nothing changed it after `at`.
fn unchanged(table: &Table, id: Id, at: u64) -> bool {
    table.live(id) && table.names[&id].changed <= at
}

/// Gap 10, Decision 52: a marks step's Undo or Redo moves an occurrence
/// only while neither name it moves between was forgotten since. So Undo
/// and Redo point no occurrence away from a forgotten name, nor at one.
fn both_live(table: &Table, before: Option<Ref>, set: Ref) -> bool {
    before.is_none_or(|reference| table.live(reference.0)) && table.live(set.0)
}

/// Links `name` into `into`'s group, refused as a merge is.
fn relink(table: &mut Table, name: Id, into: Id) -> Outcome {
    if !table.live(into) {
        return Err(Refusal::Changed);
    }
    if table.root(into) == name {
        return Err(Refusal::NotApplicable);
    }
    if table.names[&name].category != table.names[&into].category {
        return Err(Refusal::OtherCategory);
    }
    table.names.get_mut(&name).expect("a name").link = Some(into);
    Ok(())
}

/// The fault `redo_marks_the_root`: `set`'s wording on its group's root,
/// where the root holds it.
fn rooted(table: &Table, (id, k): Ref) -> Ref {
    let root = table.root(id);
    let wording = &table.names[&id].wordings[k];
    let held = table.names[&root]
        .wordings
        .iter()
        .position(|w| w == wording);
    held.map_or((id, k), |n| (root, n))
}

/// Decision 72: the live names of `name`'s group, while they are those of
/// `from`, unchanged since `checks`, each in the category `category_of`
/// gives it. Otherwise `Changed`.
fn group_as(
    table: &Table,
    name: Id,
    from: &[(Id, Category)],
    checks: &Checks,
    category_of: impl Fn(Id) -> Category,
) -> Result<Vec<Id>, Refusal> {
    let ids: BTreeSet<Id> = from.iter().map(|(id, _)| *id).collect();
    let as_left = table.live(name)
        && table.root(name) == name
        && (table.group(name).into_iter())
            .filter(|id| table.live(*id))
            .collect::<BTreeSet<_>>()
            == ids
        && (ids.iter()).all(|id| {
            unchanged(table, *id, checks.at(*id)) && table.names[id].category == category_of(*id)
        });
    if as_left {
        Ok(ids.into_iter().collect())
    } else {
        Err(Refusal::Changed)
    }
}

/// A name new to `destination`, with its own record (Gap 3). It keeps
/// `custom` only with the alias it brings (Decision 64).
fn insert_arrival(destination: &mut Table, from: &Name, id: Id, link: Option<Id>, forgotten: bool) {
    let wordings = if forgotten {
        Vec::new()
    } else {
        from.wordings.clone()
    };
    // The alias it brings, until `Table::name_arrivals` decides.
    let mut name = Name::new(
        from.category,
        from.alias.clone(),
        wordings,
        destination.revision,
    );
    name.custom = from.custom;
    name.link = link;
    name.forgotten = forgotten;
    destination.add(id, name);
}

impl NamesCore for Model {
    type Name = Id;

    fn create_place(&mut self, place: PlaceId, kind: PlaceKind) {
        self.places.entry(place).or_insert_with(|| Table::new(kind));
    }

    fn add_document(&mut self, doc: DocId, place: PlaceId, text: Vec<Occurrence>) {
        let table = self.table_mut(place);
        if table.kind == PlaceKind::Unfiled && *table.owner.get_or_insert(doc) == doc {
            self.unfiled.insert(doc, place);
        }
        let refs = vec![None; text.len()];
        self.docs.insert(
            doc,
            Doc {
                place,
                text,
                refs,
                undo: Vec::new(),
                redo: Vec::new(),
                undone: BTreeMap::new(),
            },
        );
    }

    /// Decision 66: an Unfiled table goes with its document, wherever the
    /// document is: its rows answer nothing after.
    fn delete_document(&mut self, doc: DocId) {
        self.docs.remove(&doc);
        self.replies.retain(|_, reply| reply.doc != doc);
        if self.flaws.delete_keeps_unfiled_table {
            return;
        }
        self.unfiled.remove(&doc);
        self.places
            .retain(|_, table| !(table.kind == PlaceKind::Unfiled && table.owner == Some(doc)));
    }

    fn name_wording(&mut self, doc: DocId, slots: &[usize]) -> Outcome {
        let Occurrence { wording, category } = self.one_unmarked_wording(doc, slots)?;
        let memory = &self.docs[&doc].undone;
        let table = self.table_of(doc);
        // Decision 71: each occurrence whose mark Undo took back gets its own
        // name back, even where the wording has several holders.
        let again: BTreeMap<usize, Id> = (slots.iter())
            .filter_map(|slot| memory.get(slot).map(|id| (*slot, *id)))
            .filter(|(_, id)| table.live(*id) && table.names[id].wordings.contains(&wording))
            .collect();
        let others = slots.iter().any(|slot| !again.contains_key(slot));
        let single = table.single_holder(&wording, category);
        // Decision 46: holders that show apart; no name is made.
        if others && single.is_none() && !table.holder_groups(&wording, category).is_empty() {
            return Err(Refusal::Several);
        }
        let fresh = if others && single.is_none() {
            self.fresh_id()
        } else {
            0
        };
        let table = self.table_of_mut(doc);
        let rest = match single {
            Some(id) => id,
            None if others => {
                let alias = table.number(category);
                let name = Name::new(category, alias, vec![wording.clone()], table.revision);
                table.add(fresh, name);
                fresh
            }
            None => 0,
        };
        let mut refs = BTreeMap::new();
        for slot in slots {
            let id = again.get(slot).copied().unwrap_or(rest);
            refs.insert(*slot, (id, table.wording_number(id, &wording)));
        }
        self.set_refs(doc, slots, |slot| refs[&slot]);
        Ok(())
    }

    fn add_wording(&mut self, doc: DocId, slots: &[usize], to: &At) -> Outcome {
        let Occurrence { wording, category } = self.one_unmarked_wording(doc, slots)?;
        let (place, root) = self.row_at(to)?;
        if place != self.docs[&doc].place {
            return Err(Refusal::NotApplicable);
        }
        let table = self.table_of_mut(doc);
        if table.names[&root].category != category {
            return Err(Refusal::NotApplicable);
        }
        let k = table.wording_number(root, &wording);
        self.set_refs(doc, slots, |_| (root, k));
        Ok(())
    }

    fn rename(&mut self, at: &At, alias: &str) -> Outcome {
        let (place, root) = self.row_at(at)?;
        let flaws = self.flaws;
        let table = self.table_mut(place);
        if alias.is_empty() || table.names[&root].alias == alias {
            return Err(Refusal::NotApplicable);
        }
        // Decision 27: never an alias another name holds or held; always
        // the name's own earlier one.
        if let Some(holder) = table.alias_holder(alias).filter(|holder| *holder != root) {
            if flaws.rename_takes_alias {
                let category = table.names[&holder].category;
                let replacement = table.number(category);
                let other = table.names.get_mut(&holder).expect("a name");
                other.aliases.retain(|held| held != alias);
                if other.alias == alias {
                    other.show(replacement);
                }
                other.left.retain(|held| held != alias);
                table.touch(&[holder]);
            } else if !flaws.rename_shares_alias {
                return Err(Refusal::AliasTaken);
            }
        }
        let homonym = flaws.rename_rebinds_replies.then(|| {
            let own = &table.names[&root];
            let shares = |name: &Name| {
                name.category == own.category
                    && name.wordings.iter().any(|w| own.wordings.contains(w))
            };
            table
                .names
                .iter()
                .find(|(id, name)| **id != root && !name.forgotten && shares(name))
                .map(|(id, _)| *id)
        });
        let name = table.names.get_mut(&root).expect("a name");
        let from_custom = name.custom;
        let earlier = name.aliases.iter().any(|held| held == alias);
        let from = name.alias.clone();
        name.show(alias.to_owned());
        // Only an alias taken back that has a generated one's shape is not
        // the user's own (names.md, rename).
        name.custom = !(earlier && generated(alias).is_some());
        let to_custom = name.custom;
        if name.custom {
            table.rise_over(alias);
        }
        let checks = table.write(&[root]);
        if let Some(other) = homonym.flatten() {
            let docs: BTreeSet<DocId> = self
                .docs
                .iter()
                .filter(|(_, doc)| doc.place == place)
                .map(|(id, _)| *id)
                .collect();
            for reply in self
                .replies
                .values_mut()
                .filter(|reply| docs.contains(&reply.doc))
            {
                for token in reply.tokens.iter_mut().filter(|token| token.1 == root) {
                    token.1 = other;
                }
            }
        }
        self.push_step(
            at,
            Step::Rename {
                name: root,
                from,
                to: alias.to_owned(),
                from_custom,
                to_custom,
                checks,
            },
        );
        Ok(())
    }

    fn merge(&mut self, at: &At, into: &At) -> Outcome {
        let ((place, name), (other, target)) = (self.row_at(at)?, self.row_at(into)?);
        let table = self.table_mut(place);
        if place != other || name == target {
            return Err(Refusal::NotApplicable);
        }
        // Decision 48: the user changes a category first.
        if table.names[&name].category != table.names[&target].category {
            return Err(Refusal::OtherCategory);
        }
        table.names.get_mut(&name).expect("a name").link = Some(target);
        let checks = table.write(&[name]);
        self.push_step(
            at,
            Step::Merge {
                name,
                into: target,
                checks,
            },
        );
        Ok(())
    }

    fn unmerge(&mut self, at: &At) -> Outcome {
        let (place, id) = self.name_at(at)?;
        let table = self.table_mut(place);
        let name = table.names.get_mut(&id).expect("a name");
        let Some(from) = name.link.filter(|_| !name.forgotten) else {
            return Err(Refusal::NotApplicable);
        };
        name.link = None;
        let checks = table.write(&[id]);
        self.push_step(
            at,
            Step::Unmerge {
                name: id,
                from,
                checks,
            },
        );
        Ok(())
    }

    fn set_category(&mut self, at: &At, category: Category) -> Outcome {
        let (place, root) = self.row_at(at)?;
        let table = self.table_mut(place);
        if table.names[&root].category == category {
            return Err(Refusal::NotApplicable);
        }
        // Decision 72: the whole group, so a group is one category. A
        // forgotten name keeps its own: nothing of it shows in the group.
        let from: Vec<(Id, Category)> = (table.group(root).into_iter())
            .filter(|id| table.live(*id))
            .map(|id| (id, table.names[&id].category))
            .collect();
        for (id, _) in &from {
            table.recategorize(*id, category);
        }
        let ids: Vec<Id> = from.iter().map(|(id, _)| *id).collect();
        let checks = table.write(&ids);
        self.push_step(
            at,
            Step::Category {
                name: root,
                from,
                to: category,
                checks,
            },
        );
        Ok(())
    }

    fn forget(&mut self, at: &At) -> Outcome {
        // A row passes the name it shows as; an occurrence passes its own
        // name, which may be one merged into another (names.md, forget).
        let (place, target) = match at {
            At::Row { .. } => self.row_at(at)?,
            At::Occurrence { .. } => {
                let (place, id) = self.name_at(at)?;
                if !self.places[&place].live(id) {
                    return Err(Refusal::NotApplicable);
                }
                (place, id)
            }
        };
        let spare = self.flaws.forget_spares_merged;
        let table = self.table_mut(place);
        // Decision 16: every name whose links pass through it goes too.
        let gone: Vec<Id> = if spare {
            vec![target]
        } else {
            (table.names.keys().copied())
                .filter(|id| table.passes(*id, target))
                .collect()
        };
        for id in gone {
            let name = table.names.get_mut(&id).expect("a name");
            name.forgotten = true;
            name.wordings.clear();
        }
        Ok(())
    }

    fn new_alias(&mut self, doc: DocId, slots: &[usize]) -> Outcome {
        let distinct: BTreeSet<_> = slots.iter().collect();
        let current = self.docs.get(&doc).ok_or(Refusal::NotApplicable)?;
        let refs: Vec<Ref> = slots
            .iter()
            .map(|slot| {
                current
                    .refs
                    .get(*slot)
                    .copied()
                    .flatten()
                    .ok_or(Refusal::NotApplicable)
            })
            .collect::<Result<_, _>>()?;
        let Some((id, _)) = refs.first().copied() else {
            return Err(Refusal::NotApplicable);
        };
        if distinct.len() != slots.len()
            || refs.iter().any(|(other, _)| *other != id)
            || !self.table_of(doc).live(id)
        {
            return Err(Refusal::NotApplicable);
        }
        let fresh = self.fresh_id();
        let table = self.table_of_mut(doc);
        let from = table.names[&id].clone();
        let mut wordings: Vec<String> = Vec::new();
        for (_, k) in &refs {
            if !wordings.contains(&from.wordings[*k]) {
                wordings.push(from.wordings[*k].clone());
            }
        }
        let alias = table.number(from.category);
        let name = Name::new(from.category, alias, wordings.clone(), table.revision);
        table.add(fresh, name);
        let numbers: BTreeMap<usize, usize> = (slots.iter().zip(&refs))
            .map(|(slot, (_, k))| {
                (
                    *slot,
                    wordings
                        .iter()
                        .position(|w| *w == from.wordings[*k])
                        .expect("a wording"),
                )
            })
            .collect();
        self.set_refs(doc, slots, |slot| (fresh, numbers[&slot]));
        Ok(())
    }

    fn move_document(&mut self, doc: DocId, to: PlaceId) -> Outcome {
        let Some(from) = self.docs.get(&doc).map(|doc| doc.place) else {
            return Err(Refusal::NotApplicable);
        };
        let Some(destination) = self.places.get(&to) else {
            return Err(Refusal::NotApplicable);
        };
        let taken = destination.kind == PlaceKind::Unfiled
            && destination.owner.is_some_and(|owner| owner != doc);
        if from == to || taken {
            return Err(Refusal::NotApplicable);
        }
        if self.flaws.move_leaves_document {
            return Ok(());
        }
        let translation = self.transfer(doc, to, None);
        let back = translation
            .into_iter()
            .map(|(source, destination)| (destination, source))
            .collect();
        // Gap 11: the move's own Undo is the only step left.
        self.docs.get_mut(&doc).expect("a document").undo = vec![Step::Move { from, back }];
        Ok(())
    }

    fn undo(&mut self, doc: DocId) -> Outcome {
        let step = (self.docs.get_mut(&doc))
            .and_then(|doc| doc.undo.pop())
            .ok_or(Refusal::NotApplicable)?;
        let place = self.docs[&doc].place;
        let table = self.places.get_mut(&place).expect("a place");
        // Decision 52: a name step's opposite acts only while the table is
        // as the step left it and no name it checks changed since, nor was
        // forgotten. Otherwise it is refused, and the step goes all the same.
        let changed: Vec<Id> = match &step {
            // Gap 10: an occurrence stays whose name, before or after the
            // action, was forgotten since.
            Step::Marks(slots) => {
                let current = self.docs.get_mut(&doc).expect("a document");
                let mut taken = Vec::new();
                for &(slot, before, set) in slots.iter().rev() {
                    if current.refs[slot] == Some(set) && both_live(table, before, set) {
                        current.refs[slot] = before;
                        if before.is_none() {
                            current.undone.insert(slot, set.0);
                        }
                        taken.push((slot, before, set));
                    }
                }
                if !taken.is_empty() {
                    taken.reverse();
                    current.redo.push(Step::Marks(taken));
                }
                return Ok(());
            }
            // Decision 37: a move back, never refused. The move clears the
            // document's Redo, so a move is never done again from there.
            Step::Move { from, back } => {
                self.transfer(doc, *from, Some(back));
                self.docs.get_mut(&doc).expect("a document").undo.clear();
                return Ok(());
            }
            // The opposite is `rename` to `from`: the name's own earlier
            // alias, taken back. It gives back the step's own `custom`
            // rather than one read from the alias's shape (Decision 86).
            Step::Rename {
                name,
                from,
                to,
                from_custom,
                to_custom: _,
                checks,
            } => {
                if !unchanged(table, *name, checks.at(*name)) || table.names[name].alias != *to {
                    return Err(Refusal::Changed);
                }
                let record = table.names.get_mut(name).expect("a name");
                record.custom = *from_custom;
                record.show(from.clone());
                vec![*name]
            }
            // The opposite is `unmerge(name)`.
            Step::Merge { name, into, checks } => {
                if !unchanged(table, *name, checks.at(*name))
                    || table.names[name].link != Some(*into)
                {
                    return Err(Refusal::Changed);
                }
                table.names.get_mut(name).expect("a name").link = None;
                vec![*name]
            }
            // The opposite is `merge(name, from)`, refused as a merge is.
            Step::Unmerge { name, from, checks } => {
                if !unchanged(table, *name, checks.at(*name)) || table.names[name].link.is_some() {
                    return Err(Refusal::Changed);
                }
                relink(table, *name, *from)?;
                vec![*name]
            }
            // The opposite carries the whole group back (Decision 72).
            Step::Category {
                name,
                from,
                to,
                checks,
            } => {
                let ids = group_as(table, *name, from, checks, |_| *to)?;
                for (id, category) in from {
                    table.recategorize(*id, *category);
                }
                ids
            }
        };
        self.replay(doc, step, &changed, Replayed::Undo);
        Ok(())
    }

    fn redo(&mut self, doc: DocId) -> Outcome {
        let step = (self.docs.get_mut(&doc))
            .and_then(|doc| doc.redo.pop())
            .ok_or(Refusal::NotApplicable)?;
        let rebind = self.flaws.redo_marks_the_root;
        let place = self.docs[&doc].place;
        let table = self.places.get_mut(&place).expect("a place");
        // names-actions.md: the action again, only while the table is as the
        // step found it and no name it checks changed since the Undo, nor
        // was forgotten (Decision 52). Otherwise refused, and the step goes.
        let changed: Vec<Id> = match &step {
            // An occurrence stays whose name, before or after the action,
            // was forgotten since.
            Step::Marks(slots) => {
                let current = self.docs.get_mut(&doc).expect("a document");
                let mut again = Vec::new();
                for &(slot, before, set) in slots {
                    if current.refs[slot] == before && both_live(table, before, set) {
                        let set = if rebind { rooted(table, set) } else { set };
                        current.refs[slot] = Some(set);
                        again.push((slot, before, set));
                    }
                }
                if !again.is_empty() {
                    current.undo.push(Step::Marks(again));
                }
                return Ok(());
            }
            Step::Move { .. } => unreachable!("a move's Undo clears the document's Redo"),
            Step::Rename {
                name,
                from,
                to,
                from_custom: _,
                to_custom,
                checks,
            } => {
                if !unchanged(table, *name, checks.at(*name)) || table.names[name].alias != *from {
                    return Err(Refusal::Changed);
                }
                // `to` is the name's own earlier alias now, taken back.
                let record = table.names.get_mut(name).expect("a name");
                record.custom = *to_custom;
                record.show(to.clone());
                vec![*name]
            }
            // `merge(name, into)` again, refused as a merge is.
            Step::Merge { name, into, checks } => {
                if !unchanged(table, *name, checks.at(*name)) || table.names[name].link.is_some() {
                    return Err(Refusal::Changed);
                }
                relink(table, *name, *into)?;
                vec![*name]
            }
            Step::Unmerge { name, from, checks } => {
                if !unchanged(table, *name, checks.at(*name))
                    || table.names[name].link != Some(*from)
                {
                    return Err(Refusal::Changed);
                }
                table.names.get_mut(name).expect("a name").link = None;
                vec![*name]
            }
            Step::Category {
                name,
                from,
                to,
                checks,
            } => {
                let found: BTreeMap<Id, Category> = from.iter().copied().collect();
                let ids = group_as(table, *name, from, checks, |id| found[&id])?;
                for id in &ids {
                    table.recategorize(*id, *to);
                }
                ids
            }
        };
        self.replay(doc, step, &changed, Replayed::Redo);
        Ok(())
    }

    fn make_reply(&mut self, reply: ReplyId, doc: DocId, slots: &[usize]) -> Outcome {
        let mut tokens = Vec::new();
        for slot in slots {
            let alias = self.shown_alias(doc, *slot).ok_or(Refusal::NotApplicable)?;
            let holder = (self.table_of(doc).alias_holder(&alias)).expect("a shown alias is held");
            tokens.push((alias, holder));
        }
        if tokens.is_empty() {
            return Err(Refusal::NotApplicable);
        }
        self.replies.insert(reply, Reply { doc, tokens });
        Ok(())
    }

    fn edit_reply(&mut self, reply: ReplyId, doc: DocId, slots: &[usize]) -> Outcome {
        let Some(stored) = self.replies.get(&reply) else {
            return Err(Refusal::NotApplicable);
        };
        // An edit may leave no alias: the reply keeps its id all the same.
        if stored.doc != doc {
            return Err(Refusal::NotApplicable);
        }
        let mut tokens = Vec::new();
        for slot in slots {
            let alias = self.shown_alias(doc, *slot).ok_or(Refusal::NotApplicable)?;
            // Decisions 59, 76: an alias the reply already binds keeps its
            // name; only one new to the reply is read from the table.
            let bound = (stored.tokens.iter()).find(|(held, _)| *held == alias);
            let name = match bound {
                Some((_, id)) => *id,
                None => (self.table_of(doc).alias_holder(&alias)).expect("a shown alias is held"),
            };
            tokens.push((alias, name));
        }
        self.replies.get_mut(&reply).expect("a reply").tokens = tokens;
        Ok(())
    }

    fn place_of(&self, doc: DocId) -> PlaceId {
        self.docs[&doc].place
    }

    fn reference(&self, doc: DocId, slot: usize) -> Option<Id> {
        self.docs[&doc].refs[slot].map(|(id, _)| id)
    }

    fn shown_alias(&self, doc: DocId, slot: usize) -> Option<String> {
        let (id, _) = self.docs.get(&doc)?.refs.get(slot).copied().flatten()?;
        let table = self.table_of(doc);
        // A forgotten name shows as itself whatever its link (names.md):
        // nothing of it is shown under a live name's alias.
        let shown = if table.live(id) { table.root(id) } else { id };
        Some(table.names[&shown].alias.clone())
    }

    /// Decision 4: an occurrence restores as it was written, from its own
    /// name's record; Gap 9: by its reference, never by alias text.
    fn restore(&self, doc: DocId, slot: usize) -> Restored {
        let Some((id, k)) = self.docs[&doc].refs[slot] else {
            return Restored::Unmarked;
        };
        let name = &self.table_of(doc).names[&id];
        if name.forgotten {
            Restored::Nowhere
        } else {
            Restored::Wording(name.wordings[k].clone())
        }
    }

    fn reply_names(&self, reply: ReplyId) -> Vec<Option<Id>> {
        self.replies[&reply]
            .tokens
            .iter()
            .map(|(_, id)| Some(*id))
            .collect()
    }

    /// Decisions 4 and 15: a token restores to one wording of its name's
    /// group, following the links: the root's longest.
    fn restore_reply(&self, reply: ReplyId) -> Vec<Restored> {
        let shortest = self.flaws.reply_restores_shortest;
        let reply = &self.replies[&reply];
        let table = self.table_of(reply.doc);
        (reply.tokens.iter())
            .map(|(_, id)| {
                if !table.live(*id) {
                    return Restored::Nowhere;
                }
                let root = &table.names[&table.root(*id)];
                let longest = if shortest {
                    root.wordings.iter().min_by_key(|w| w.chars().count())
                } else {
                    root.wordings.iter().rev().max_by_key(|w| w.chars().count())
                };
                longest.map_or(Restored::Nowhere, |w| Restored::Wording(w.clone()))
            })
            .collect()
    }

    /// A deleted Unfiled document's place has no table, so no names.
    fn names(&self, place: PlaceId) -> Vec<NameView<Id>> {
        let Some(table) = self.places.get(&place) else {
            return Vec::new();
        };
        (table.names.iter())
            .map(|(id, name)| NameView {
                id: *id,
                category: name.category,
                alias: name.alias.clone(),
                aliases: name.aliases.clone(),
                wordings: name.wordings.clone(),
                link: name.link,
                forgotten: name.forgotten,
            })
            .collect()
    }
}
