//! Whose a find is, and the finds still to decide brought up to the table
//! (docs/specs/names-wordings.md, "A find still to decide"): an open, a
//! follow and every action ask here, so none of them can differ.
use super::{
    Category, Identity, Review, Variant, exact_boundary,
    identities::{normalization_key, split_full_name},
    names::{Held, How, NameError, NameId, NameView},
    propagation::{Form, People, parse_form},
    saved::number,
};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

/// Whose a find is.
pub(super) enum Found {
    /// This identity's here.
    Known(u64),
    /// A name's this review has no identity of yet, `new` when made for it.
    Named {
        key: NameId,
        alias: String,
        new: bool,
    },
}

/// A find to name anew: its wording's variant here, and the identity it was
/// of.
struct Find {
    variant: u64,
    from: u64,
    category: Category,
    wording: Arc<str>,
    at: usize,
}

impl Review {
    /// Whose a find of `wording` is: its identity here by any writing of it,
    /// else `link`, a person it is a form of, else the name its door holds
    /// it under, else a new one. The name the user chose for it wins, and
    /// one it is only lent to never is the answer. With `besides`, for a find
    /// that had a name or none before: not those names, and one the user gave
    /// the wording only where nobody else holds it.
    pub(super) fn find_name(
        &mut self,
        wording: &str,
        category: Category,
        link: Option<u64>,
        besides: Option<&[NameId]>,
    ) -> Result<Found, NameError> {
        let door = self.names.names.clone();
        let apart = |name: &NameId| besides.is_some_and(|besides| besides.contains(name));
        let chosen = (door.chosen(category, wording)).filter(|chosen| !apart(&chosen.name));
        let again = besides.and_then(|besides| door.held_besides(category, wording, besides));
        let several = again.is_none() && self.several_hold(wording, category);
        let fits = |id: &u64| {
            (self.identity(*id)).is_some_and(|own| own.category == category && !apart(&own.key))
                && (besides.is_none() || self.key_of(*id).is_some())
                && !self.forgotten_here(*id)
                && !Held::finds_none(self.held_only(*id, wording))
        };
        let known = (self.identities.normalized_identity(wording, category))
            .filter(|id| !several && fits(id))
            .filter(|id| besides.is_none() || self.held_only(*id, wording) != Some(Held::Given))
            .or(link.filter(fits))
            .filter(|id| {
                (chosen.as_ref()).is_none_or(|chosen| {
                    (self.identity(*id)).is_some_and(|own| self.same_name(&own.key, &chosen.name))
                })
            });
        if let Some(known) = known {
            return Ok(Found::Known(known));
        }
        // One this review lacks is asked of the door: a name of another
        // member that holds it, else a new one (#1633).
        let named = match besides {
            None => self.name_wording(wording, category)?,
            Some(_) => again
                .and_then(|at| door.name(&at.name))
                .map(|name| (name.id.clone(), name.alias, self.identity_by_key(&name.id))),
        };
        Ok(match named {
            Some((_, _, Some(here))) => Found::Known(here),
            Some((key, alias, None)) => Found::Named {
                key,
                alias,
                new: false,
            },
            None => {
                let (key, alias) = self.named(category, Some(wording))?;
                Found::Named {
                    key,
                    alias,
                    new: true,
                }
            }
        })
    }

    /// [`Self::find_name`] as an identity here, whose name holds `wording`.
    pub(super) fn identity_of(
        &mut self,
        wording: &str,
        category: Category,
        link: Option<u64>,
        besides: Option<&[NameId]>,
    ) -> Result<u64, NameError> {
        let found = self.find_name(wording, category, link, besides)?;
        self.found_identity(wording, category, found)
    }

    fn found_identity(
        &mut self,
        wording: &str,
        category: Category,
        found: Found,
    ) -> Result<u64, NameError> {
        Ok(match found {
            Found::Known(id) => {
                self.hold_wording(id, wording, How::Found)?;
                id
            }
            Found::Named { key, alias, .. } => {
                self.add_identity(category, Some(wording.to_owned()), key, alias)
            }
        })
    }

    /// How the name of identity `id` holds `wording`, in any writing, when
    /// not simply as its own; none too when it does not hold it.
    pub(super) fn held_only(&self, id: u64, wording: &str) -> Option<Held> {
        let identity = self.identity(id)?;
        let name = self.names.names.name(&identity.key)?;
        let key = normalization_key(wording, identity.category);
        (name.wordings.iter())
            .filter(|(_, held)| normalization_key(held, identity.category) == key)
            .map(|(id, _)| name.held(id))
            .min()
            .flatten()
    }

    /// The people a scan of `source` that found `texts` knows: those and the
    /// ones known already, but for `strays`, variants whose names are
    /// being looked for.
    pub(super) fn people_found(
        &self,
        source: &str,
        texts: &[&str],
        strays: &HashSet<u64>,
    ) -> People {
        let mut people: Vec<(u64, &str)> = Vec::new();
        let mut provisional = HashMap::new();
        for &text in texts {
            let owner = (self.candidates.by_original(text))
                .filter(|id| !strays.contains(id))
                .and_then(|id| self.variant_identity(id))
                .or_else(|| {
                    (self.identities.normalized_identity(text, Category::Person))
                        .filter(|id| !self.forgotten_here(*id))
                })
                .unwrap_or_else(|| {
                    let next = u64::MAX - provisional.len() as u64;
                    *provisional
                        .entry(normalization_key(text, Category::Person))
                        .or_insert(next)
                });
            people.push((owner, text));
        }
        let known = self.known_people_but(strays);
        people.extend(known.iter().map(|(id, w)| (*id, w.as_ref())));
        // A surname with initials that is a form of one full name stands for
        // that person ("Павловой М. С."), not for a second one.
        let full = self.grouped(People::new(
            (people.iter().copied()).filter(|(_, w)| split_full_name(w).is_some()),
        ));
        for (owner, wording) in &mut people {
            if let Some(target) = parse_form(wording).and_then(|form| full.candidates(&form).target)
            {
                *owner = target;
            }
        }
        self.grouped(People::new(people)).reading(source)
    }

    /// Whether the person wording `text` waits for the full names of
    /// `people`: it is a form of one of them. A surname with initials waits
    /// only for a full name: beside none it is a name of its own, whose
    /// surname spreads (#749).
    pub(super) fn joins(people: &People, text: &str) -> bool {
        parse_form(text).is_some_and(|form| {
            people.candidates(&form).target.is_some_and(|target| {
                people.is_full(target) || !matches!(form, Form::Initials { .. })
            })
        })
    }

    /// Before an action, and at an open: every find still to decide as the
    /// table has it now. One whose words were corrected follows them, and one
    /// of no name, or of a name forgotten or only lent its words, is named as
    /// a scan of this text names what it finds. Whether any was: an action on
    /// a place shown before asks again.
    pub fn bring_up(&mut self) -> Result<bool, String> {
        let followed = self.follow_corrected();
        let named = self.name_strays().map_err(|refused| refused.to_string())?;
        Ok(followed || named)
    }

    fn name_strays(&mut self) -> Result<bool, NameError> {
        let mut places: HashMap<u64, usize> = HashMap::new();
        for mention in self.candidates() {
            let first = places.entry(mention.variant).or_insert(usize::MAX);
            *first = mention.range.start.min(*first);
        }
        let finds: Vec<Find> = (self.variants().iter())
            .filter(|v| !v.kept)
            .filter_map(|v| self.stray(v, *places.get(&v.id)?))
            .collect();
        let pins: Vec<(Range<usize>, u64)> = (self.candidates().iter())
            .filter_map(|mention| self.tracking.assignment(&mention.range))
            .filter(|pin| self.forgotten_here(pin.identity))
            .map(|pin| (pin.range.clone(), pin.identity))
            .collect();
        if finds.is_empty() && pins.is_empty() {
            return Ok(false);
        }
        // Who each name the user decided about is now, for every place of it.
        let mut now: HashMap<u64, u64> = HashMap::new();
        let named = self.name_finds(finds, &mut now)?;
        for (range, from) in &pins {
            let Some((category, wording)) = (self.identity(*from).map(|own| own.category))
                .zip(self.source.get(range.clone()).map(str::to_owned))
            else {
                continue;
            };
            let to = self.someone(*from, category, &wording, &mut now)?;
            self.hold_wording(to, &wording, How::Lent)?;
            let name =
                (self.key_of(to)).and_then(|key| number(self.names.names.as_ref(), &key, &wording));
            self.tracking.repin(range, to, name);
        }
        self.follow_links();
        self.sync_identity_variants();
        Ok(named || !pins.is_empty())
    }

    /// `variant`, a find still to decide first at `at`, when no name has it
    /// any more: its own was forgotten, holds its wording for no find, or
    /// never was one.
    fn stray(&self, variant: &Variant, at: usize) -> Option<Find> {
        let from = self.own_identity(variant.id)?;
        let forgotten = self.forgotten_here(from);
        let unnamed = self.key_of(from).is_none();
        let lent = || Held::finds_none(self.held_only(from, &variant.original));
        (forgotten || unnamed || lent()).then(|| Find {
            variant: variant.id,
            from,
            category: variant.category,
            wording: variant.original.clone(),
            at,
        })
    }

    /// The id of identity `id`'s name; none where it has none.
    pub(super) fn key_of(&self, id: u64) -> Option<NameId> {
        (self.identity(id))
            .map(|identity| identity.key.clone())
            .filter(|key| !key.is_empty())
    }

    /// Identity `id`, which its door refused a name, shows the alias it would
    /// take.
    fn leave_unnamed(&mut self, id: u64, category: Category) {
        let alias = self.next_alias(category);
        let identity = Identity {
            id,
            key: String::new(),
            alias,
            category,
            owner: None,
            custom_alias: false,
        };
        let door = self.names.names.clone();
        self.identities.add(identity, door.as_ref());
    }

    /// Who `from`, a name the user decided about, is now: someone new, the
    /// same for each of its places.
    fn someone(
        &mut self,
        from: u64,
        category: Category,
        wording: &str,
        now: &mut HashMap<u64, u64>,
    ) -> Result<u64, NameError> {
        if let Some(known) = now.get(&from) {
            return Ok(*known);
        }
        let made = self.named_identity_for(category, wording)?;
        now.insert(from, made);
        Ok(made)
    }

    /// Each of `finds` gets a name, full names before the forms of them, in
    /// the order of the text, as a scan does. A find of no name its door
    /// refuses one stays of none.
    fn name_finds(
        &mut self,
        mut finds: Vec<Find>,
        now: &mut HashMap<u64, u64>,
    ) -> Result<bool, NameError> {
        finds.sort_by_key(|find| find.at);
        let source = self.source.clone();
        let strays: HashSet<u64> = finds.iter().map(|find| find.variant).collect();
        let texts: Vec<&str> = (finds.iter())
            .filter(|find| find.category == Category::Person)
            .map(|find| find.wording.as_ref())
            .collect();
        let people = self.people_found(&source, &texts, &strays);
        let (forms, names): (Vec<Find>, Vec<Find>) = (finds.into_iter()).partition(|find| {
            find.category == Category::Person
                && !self.marked_by_hand(find.variant)
                && Self::joins(&people, &find.wording)
        });
        let mut changed = false;
        for (find, form) in (names.into_iter().map(|find| (find, false)))
            .chain(forms.into_iter().map(|find| (find, true)))
        {
            let apart = self.told_apart(&find.wording);
            let link = (form.then(|| self.propagation_target(&find.wording))).flatten();
            let found = match self.find_name(&find.wording, find.category, link, Some(&apart)) {
                Ok(found) => found,
                Err(_) if self.key_of(find.from).is_none() => {
                    self.leave_unnamed(find.from, find.category);
                    continue;
                }
                Err(refused) => return Err(refused),
            };
            let new = matches!(found, Found::Named { new: true, .. });
            let to = self.found_identity(&find.wording, find.category, found)?;
            if new {
                now.entry(find.from).or_insert(to);
            }
            self.remember_normalized(&find.wording, find.category, to);
            self.reassign(find.variant, find.from, to);
            if let Some(variant) = self.candidates.variant_mut(find.variant).filter(|_| form) {
                variant.managed = true;
                variant.own = (Some(to) != link).then_some(to);
            }
            changed = true;
        }
        Ok(changed)
    }

    /// The names the user gave a mention of `wording` here: none of them is
    /// who another mention of it is.
    fn told_apart(&self, wording: &str) -> Vec<NameId> {
        let pins = (self.tracking.assignments.iter())
            .filter(|pin| self.source.get(pin.range.clone()) == Some(wording))
            .filter_map(|pin| self.key_of(pin.identity));
        let replaced = (self.applied().iter())
            .filter(|applied| applied.step.pinned && applied.step.original() == wording)
            .filter_map(|applied| Some(applied.step.name.as_ref()?.name.clone()));
        pins.chain(replaced).collect()
    }

    /// Finds whose words their name corrected since (Fix the words in
    /// another document) become finds of the words it has now, where they
    /// stand in them; one the user gave another name stays that name's,
    /// with the new words. Whether there were any.
    pub(super) fn follow_corrected(&mut self) -> bool {
        let door = self.names.names.clone();
        let mut gone: HashSet<u64> = HashSet::new();
        let mut names: Vec<NameView> = Vec::new();
        // Each pin on one, where its new words stand in the old ones.
        let mut places: Vec<(u64, Range<usize>, [Arc<str>; 2])> = Vec::new();
        let shown: HashSet<u64> = self.candidates().iter().map(|m| m.variant).collect();
        let mut views: HashMap<NameId, Option<NameView>> = HashMap::new();
        for variant in self.variants() {
            if variant.kept || !shown.contains(&variant.id) {
                continue;
            }
            let Some(name) = (self.own_identity(variant.id))
                .and_then(|own| self.key_of(own))
                .and_then(|key| {
                    let view = views.entry(key).or_insert_with_key(|key| door.name(key));
                    view.clone()
                })
                .filter(|name| !name.forgotten && !name.corrected.is_empty())
                .filter(|name| name.holding(&variant.original).is_none())
            else {
                continue;
            };
            let old = variant.original.clone();
            let inside = |words: &str| {
                (old.match_indices(words))
                    .map(|(at, _)| at..at + words.len())
                    .find(|range| exact_boundary(&old, range, words))
            };
            let now: Vec<_> = (name.wordings.iter())
                .filter(|(id, words)| {
                    name.corrected.iter().any(|(_, now)| now == id) && inside(words).is_some()
                })
                .cloned()
                .collect();
            let Some((_, words)) = now.first().cloned() else {
                continue;
            };
            let pins = (self.candidates().iter())
                .filter(|mention| mention.variant == variant.id)
                .filter_map(|mention| self.tracking.assignment(&mention.range));
            places.extend(
                pins.filter_map(|pin| {
                    Some((pin.id, inside(&words)?, [old.clone(), words.clone()]))
                }),
            );
            gone.insert(variant.id);
            match names.iter_mut().find(|known| known.id == name.id) {
                Some(known) => {
                    for held in now {
                        if !known.wordings.contains(&held) {
                            known.wordings.push(held);
                        }
                    }
                }
                None => names.push(NameView {
                    wordings: now,
                    ..name
                }),
            }
        }
        if gone.is_empty() {
            return false;
        }
        for (pin, inside, [old, words]) in places {
            let key = (self.tracking.assignments.iter())
                .find(|known| known.id == pin)
                .and_then(|known| self.key_of(known.identity));
            let name = key.and_then(|key| {
                let _ = door.add_wording(&key, &words, How::Like(&old));
                number(door.as_ref(), &key, &words)
            });
            self.tracking.narrow_pin(pin, &inside, name);
        }
        self.candidates.forget(&gone);
        self.discovery_version += 1;
        let source = self.source.clone();
        self.seed_proposing(&names, &source);
        true
    }
}
