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
    /// Numbered by position: a reference says "wording 2" (Decision 33).
    wordings: Vec<String>,
    link: Option<Id>,
    /// A stub (Decision 26): no wordings, its aliases reserved.
    forgotten: bool,
}

/// A Project's one table of names (Decision 29), or an Unfiled document's.
#[derive(Clone, Debug)]
struct Table {
    kind: PlaceKind,
    names: BTreeMap<Id, Name>,
    /// The next number to try for each category's alias.
    next: BTreeMap<Category, u32>,
    /// An Unfiled place belongs to the first document it holds, for good:
    /// no other document moves into it (Gap 5).
    owner: Option<DocId>,
}

impl Table {
    fn new(kind: PlaceKind) -> Self {
        Table {
            kind,
            names: BTreeMap::new(),
            next: BTreeMap::new(),
            owner: None,
        }
    }

    fn live(&self, id: Id) -> bool {
        self.names.get(&id).is_some_and(|name| !name.forgotten)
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

    /// Gap 3: an arriving name keeps its alias where this table never gave
    /// it, else it gets a fresh one.
    fn alias_for_arrival(&mut self, alias: &str, category: Category) -> String {
        if self.alias_holder(alias).is_none() {
            alias.to_owned()
        } else {
            self.number(category)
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

/// One step of a document's Undo (Decision 39).
#[derive(Clone, Debug)]
enum Step {
    /// Marks, Add wording and New alias: each slot's reference before and
    /// the one the action set.
    Marks(Vec<(usize, Option<Ref>, Ref)>),
    Rename {
        name: Id,
        previous: String,
    },
    Merge {
        name: Id,
        into: Id,
    },
    Unmerge {
        name: Id,
        from: Id,
    },
    /// The move's translation reversed: destination id to source id.
    Move {
        from: PlaceId,
        back: BTreeMap<Id, Id>,
    },
}

#[derive(Clone, Debug)]
struct Doc {
    place: PlaceId,
    text: Vec<Occurrence>,
    refs: Vec<Option<Ref>>,
    undo: Vec<Step>,
    /// Decision 6a: the name each occurrence had when its mark was undone,
    /// so marking it again gives the same name back. A move forgets them.
    undone: BTreeMap<usize, Id>,
}

#[derive(Clone, Debug)]
struct Reply {
    doc: DocId,
    /// The name each alias token is bound to.
    tokens: Vec<Id>,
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
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    places: BTreeMap<PlaceId, Table>,
    docs: BTreeMap<DocId, Doc>,
    replies: BTreeMap<ReplyId, Reply>,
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
        let used: BTreeSet<Id> = (self.docs.values())
            .filter(|doc| doc.place == place)
            .flat_map(|doc| doc.refs.iter().flatten().map(|(id, _)| *id))
            .collect();
        let table = &self.places[&place];
        table
            .names
            .iter()
            .filter(|(id, name)| !name.forgotten && !used.contains(id))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Pairs of live, unlinked groups of one category that share a wording:
    /// the "Same name as ..." rows of Decision 25, by their roots.
    pub fn duplicates(&self, place: PlaceId) -> Vec<(Id, Id)> {
        let table = &self.places[&place];
        let mut pairs = BTreeSet::new();
        for name in table.names.values().filter(|name| !name.forgotten) {
            for wording in &name.wordings {
                let groups: Vec<Id> = table
                    .holder_groups(wording, name.category)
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
                let found = table.names.iter().find(|(_, name)| name.alias == *alias);
                found
                    .map(|(id, _)| (*place, *id))
                    .ok_or(Refusal::NotApplicable)
            }
        }
    }

    /// The place and live root of the group at `at` (Gap 12: rows are
    /// groups).
    fn row_at(&self, at: &At) -> Result<(PlaceId, Id), Refusal> {
        let (place, id) = self.name_at(at)?;
        let table = &self.places[&place];
        let root = table.root(id);
        if table.live(root) {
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
    }

    /// A step in the acting document's Undo; a row has none.
    fn push_step(&mut self, at: &At, step: Step) {
        if let At::Occurrence { doc, .. } = at {
            self.docs.get_mut(doc).expect("a document").undo.push(step);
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
        let source = self.places[&from].clone();
        // Decision 3's wording links read the destination as it stood
        // before the move, never names this move brought.
        let before = self.places[&to].clone();
        let mut brought: BTreeSet<Id> = self.docs[&doc]
            .refs
            .iter()
            .flatten()
            .map(|(id, _)| *id)
            .collect();
        for reply in self.replies.values().filter(|reply| reply.doc == doc) {
            brought.extend(reply.tokens.iter().copied());
        }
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
        let roots: BTreeSet<Id> = brought
            .iter()
            .filter(|id| !translation.contains_key(id))
            .map(|id| source.root(*id))
            .collect();
        for root in roots {
            let members: Vec<Id> = source
                .group(root)
                .into_iter()
                .filter(|id| !translation.contains_key(id))
                .collect();
            if source.names[&root].forgotten {
                let mut inserted = Vec::new();
                for member in &members {
                    let (id, new) = self.admit_forgotten(&source, *member, to);
                    translation.insert(*member, id);
                    if new {
                        inserted.push(*member);
                    }
                }
                // The group stays linked, so each occurrence keeps showing
                // the alias its text shows (Decision 22).
                let destination = self.table_mut(to);
                for member in inserted {
                    let link = source.names[&member]
                        .link
                        .and_then(|target| translation.get(&target));
                    destination
                        .names
                        .get_mut(&translation[&member])
                        .expect("a name")
                        .link = link.copied();
                }
            } else {
                self.admit_live_group(&source, &before, &members, to, &mut translation);
            }
        }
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
                *token = translation[token];
            }
        }
        let destination = self.table_mut(to);
        if destination.kind == PlaceKind::Unfiled {
            destination.owner.get_or_insert(doc);
        }
        let doc = self.docs.get_mut(&doc).expect("a document");
        doc.refs = moved;
        doc.place = to;
        doc.undone.clear();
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
    fn admit_forgotten(&mut self, source: &Table, member: Id, to: PlaceId) -> (Id, bool) {
        let alias = &source.names[&member].alias;
        let destination = &self.places[&to];
        let id = match destination.names.get(&member) {
            Some(name)
                if name.forgotten
                    && (name.alias == *alias || destination.alias_holder(alias).is_some()) =>
            {
                self.hit("22: forgotten there too, reused");
                return (member, false);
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
        let from = &source.names[&member];
        let destination = self.places.get_mut(&to).expect("a place");
        let alias = destination.alias_for_arrival(&from.alias, from.category);
        let name = Name {
            category: from.category,
            alias: alias.clone(),
            aliases: vec![alias],
            wordings: Vec::new(),
            link: None,
            forgotten: true,
        };
        destination.names.insert(id, name);
        (id, true)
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
                    let link = match source.names[member].link {
                        Some(target) => Some(translation[&target]),
                        None => root_link,
                    };
                    insert_arrival(destination, source, *member, translation[member], link);
                }
            }
            // Those held are one group there: the rest arrive linked to it.
            1 => {
                let group = *held_groups.first().expect("one group");
                for member in &arriving {
                    insert_arrival(
                        destination,
                        source,
                        *member,
                        translation[member],
                        Some(group),
                    );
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
                    insert_arrival(destination, source, *member, translation[member], link);
                }
            }
        }
        if linked_by_wording > 0 {
            self.hit("3: a name new there links by its wording");
        }
    }
}

/// A live name new to `destination`, with its own record (Gap 3).
fn insert_arrival(destination: &mut Table, source: &Table, member: Id, id: Id, link: Option<Id>) {
    let from = &source.names[&member];
    let alias = destination.alias_for_arrival(&from.alias, from.category);
    let name = Name {
        category: from.category,
        alias: alias.clone(),
        aliases: vec![alias],
        wordings: from.wordings.clone(),
        link,
        forgotten: false,
    };
    destination.names.insert(id, name);
}

impl NamesCore for Model {
    type Name = Id;

    fn create_place(&mut self, place: PlaceId, kind: PlaceKind) {
        self.places.entry(place).or_insert_with(|| Table::new(kind));
    }

    fn add_document(&mut self, doc: DocId, place: PlaceId, text: Vec<Occurrence>) {
        let table = self.table_mut(place);
        if table.kind == PlaceKind::Unfiled {
            table.owner.get_or_insert(doc);
        }
        let refs = vec![None; text.len()];
        self.docs.insert(
            doc,
            Doc {
                place,
                text,
                refs,
                undo: Vec::new(),
                undone: BTreeMap::new(),
            },
        );
    }

    fn delete_document(&mut self, doc: DocId) {
        self.docs.remove(&doc);
        self.replies.retain(|_, reply| reply.doc != doc);
    }

    fn name_wording(&mut self, doc: DocId, slots: &[usize]) -> Outcome {
        let Occurrence { wording, category } = self.one_unmarked_wording(doc, slots)?;
        let fresh = self.fresh_id();
        let memory = &self.docs[&doc].undone;
        let undone = slots.iter().find_map(|slot| memory.get(slot).copied());
        let table = self.table_of_mut(doc);
        let again =
            undone.filter(|id| table.live(*id) && table.names[id].wordings.contains(&wording));
        let id = match again.or_else(|| table.single_holder(&wording, category)) {
            Some(id) => id,
            None => {
                let alias = table.number(category);
                let name = Name {
                    category,
                    alias: alias.clone(),
                    aliases: vec![alias],
                    wordings: vec![wording.clone()],
                    link: None,
                    forgotten: false,
                };
                table.names.insert(fresh, name);
                fresh
            }
        };
        let k = table.wording_number(id, &wording);
        self.set_refs(doc, slots, |_| (id, k));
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
                    other.alias = replacement.clone();
                    other.aliases.push(replacement);
                }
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
        let previous = std::mem::replace(&mut name.alias, alias.to_owned());
        if !name.aliases.iter().any(|held| held == alias) {
            name.aliases.push(alias.to_owned());
        }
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
                for token in reply.tokens.iter_mut().filter(|token| **token == root) {
                    *token = other;
                }
            }
        }
        self.push_step(
            at,
            Step::Rename {
                name: root,
                previous,
            },
        );
        Ok(())
    }

    fn merge(&mut self, at: &At, into: &At) -> Outcome {
        let ((place, name), (other, target)) = (self.row_at(at)?, self.row_at(into)?);
        let table = self.table_mut(place);
        if place != other
            || name == target
            || table.names[&name].category != table.names[&target].category
        {
            return Err(Refusal::NotApplicable);
        }
        table.names.get_mut(&name).expect("a name").link = Some(target);
        self.push_step(at, Step::Merge { name, into: target });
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
        self.push_step(at, Step::Unmerge { name: id, from });
        Ok(())
    }

    fn forget(&mut self, at: &At) -> Outcome {
        let (place, root) = self.row_at(at)?;
        let spare = self.flaws.forget_spares_merged;
        let table = self.table_mut(place);
        // Decision 16: the names merged into it go too.
        let group = if spare { vec![root] } else { table.group(root) };
        for id in group {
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
        let name = Name {
            category: from.category,
            alias: alias.clone(),
            aliases: vec![alias],
            wordings: wordings.clone(),
            link: None,
            forgotten: false,
        };
        table.names.insert(fresh, name);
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
        match step {
            // Gap 10: an occurrence whose name was forgotten since stays.
            Step::Marks(slots) => {
                let current = self.docs.get_mut(&doc).expect("a document");
                for (slot, before, set) in slots.into_iter().rev() {
                    if current.refs[slot] == Some(set) && table.live(set.0) {
                        current.refs[slot] = before;
                        if before.is_none() {
                            current.undone.insert(slot, set.0);
                        }
                    }
                }
            }
            Step::Rename { name, previous } => {
                if table.live(name) {
                    table.names.get_mut(&name).expect("a name").alias = previous;
                }
            }
            Step::Merge { name, into } => {
                if table.live(name) && table.names[&name].link == Some(into) {
                    table.names.get_mut(&name).expect("a name").link = None;
                }
            }
            Step::Unmerge { name, from } => {
                let applies = table.live(name)
                    && table.live(from)
                    && table.names[&name].link.is_none()
                    && table.root(from) != name;
                if applies {
                    table.names.get_mut(&name).expect("a name").link = Some(from);
                }
            }
            // Decision 37: a move back, never refused.
            Step::Move { from, back } => {
                self.transfer(doc, from, Some(&back));
                self.docs.get_mut(&doc).expect("a document").undo.clear();
            }
        }
        Ok(())
    }

    fn make_reply(&mut self, reply: ReplyId, doc: DocId, slots: &[usize]) -> Outcome {
        let mut tokens = Vec::new();
        for slot in slots {
            let alias = self.shown_alias(doc, *slot).ok_or(Refusal::NotApplicable)?;
            tokens.push(
                self.table_of(doc)
                    .alias_holder(&alias)
                    .expect("a shown alias is held"),
            );
        }
        if tokens.is_empty() {
            return Err(Refusal::NotApplicable);
        }
        self.replies.insert(reply, Reply { doc, tokens });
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
        // A forgotten group stays linked: the alias the text showed stays.
        Some(table.names[&table.root(id)].alias.clone())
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
            .map(|id| Some(*id))
            .collect()
    }

    /// Decisions 4 and 15: a token restores to one wording of its name's
    /// group, following the links: the root's longest.
    fn restore_reply(&self, reply: ReplyId) -> Vec<Restored> {
        let shortest = self.flaws.reply_restores_shortest;
        let reply = &self.replies[&reply];
        let table = self.table_of(reply.doc);
        (reply.tokens.iter())
            .map(|id| {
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

    fn names(&self, place: PlaceId) -> Vec<NameView<Id>> {
        (self.places[&place].names.iter())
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
