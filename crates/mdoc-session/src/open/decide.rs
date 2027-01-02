//! What the user decides at a mention, for it alone or for all of its name.
use super::{Done, Is, Mention, OpenDocument, Spot, Undone, Who, Why, view::OnlyHere};
use mdoc_pii::{
    Category,
    rules::{At, Document, Left, Number, Project, Proposal, Refused, State, Whose, is_part},
};
use mdoc_vault::{Known, Vault};
use std::ops::Range;

/// Which mentions an action is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// The one alone.
    This,
    /// Those of its name with the same words.
    Words,
    /// All of its name.
    All,
}

/// Where the user acts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub at: Spot,
    pub reach: Reach,
}

/// Who somebody is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whom {
    /// A name of the Project, which may not stand here.
    Name(Number),
    At(Spot),
}

/// Mentions as an action finds them again: by their real words, which no
/// step of it changes.
struct Chosen {
    first: Mention,
    real: Vec<Range<usize>>,
    /// Those of `real` where no alias can stand.
    blocked: Vec<Range<usize>>,
    /// The proposals among them.
    asked: Vec<Proposal>,
}

impl Chosen {
    fn of(document: &OpenDocument, choice: Choice) -> Result<Self, Refused> {
        let mentions = document.mentions();
        let first = mentions.iter().find(|one| one.at == choice.at);
        // Of somebody forgotten nothing is left to decide.
        let first = first.filter(|one| one.words.is_some());
        let first = first.cloned().ok_or(Refused::Missing)?;
        let all = match choice.reach {
            Reach::This => vec![first.clone()],
            reach => (mentions.into_iter())
                .filter(|one| one.who == first.who)
                .filter(|one| reach == Reach::All || one.words == first.words)
                .collect(),
        };
        let real = |one: &Mention| one.at.start..one.at.end;
        let asked = all.iter().filter_map(|one| match &one.is {
            Is::Asked(proposal) => Some(proposal.clone()),
            _ => None,
        });
        Ok(Self {
            real: all.iter().map(real).collect(),
            blocked: (all.iter())
                .filter(|one| matches!(&one.is, Is::Asked(asked) if asked.blocked.is_some()))
                .map(real)
                .collect(),
            asked: asked.collect(),
            first,
        })
    }

    /// The first one's own name, which may be combined into another; somebody
    /// new gets a number, with the first of them.
    fn number(&self, p: &mut Project<'_>, d: &mut Document) -> Result<Number, Refused> {
        if let Who::New(_) = self.first.who {
            p.accept(d, &self.asked)?;
        }
        self.made(d)
    }

    /// [`Self::number`] where its proposals are accepted already.
    fn made(&self, d: &Document) -> Result<Number, Refused> {
        match (&self.first.who, &self.first.is) {
            (Who::Known(_), Is::Placed { id, .. }) => {
                let mut places = d.state.places.iter();
                let place = places.find(|place| place.id == *id);
                place.map(|place| place.number).ok_or(Refused::Missing)
            }
            (Who::Known(shown), Is::Asked(proposal)) => Ok(match proposal.whose {
                Whose::Known(number) => number,
                Whose::New(_) => *shown,
            }),
            (Who::New(_), _) => {
                let first = shown(&d.state, &(self.first.at.start..self.first.at.end));
                let there = |at: &Range<usize>| at.start == first.start;
                (d.state.places.iter())
                    .find(|place| there(&place.range))
                    .map(|place| place.number)
                    .ok_or(match &self.first.is {
                        Is::Asked(Proposal {
                            blocked: Some(cause),
                            ..
                        }) => Refused::InText(*cause),
                        _ => Refused::Missing,
                    })
            }
            _ => Err(Refused::Missing),
        }
    }

    /// Gives all of them to `number`.
    fn give(&self, p: &mut Project<'_>, d: &mut Document, number: Number) -> Result<(), Refused> {
        // "Lee" inside "Ann Lee" goes with it.
        let mut real = self.real.clone();
        real.sort_by_key(|at| (at.start, std::cmp::Reverse(at.end)));
        let mut to = 0;
        real.retain(|at| {
            let more = at.end > to;
            if !self.blocked.contains(at) {
                to = to.max(at.end);
            }
            more
        });
        let ranges: Vec<_> = real.iter().map(|real| shown(&d.state, real)).collect();
        p.assign(d, &ranges, number)
    }

    fn there(&self, state: &State) -> Vec<Range<At>> {
        self.real.iter().map(|real| state.of_real(real)).collect()
    }
}

fn shown(state: &State, real: &Range<usize>) -> Range<usize> {
    state.shown(&state.of_real(real))
}

impl OpenDocument {
    fn chosen(&mut self, choice: Choice) -> Result<Chosen, Undone> {
        self.asks();
        Chosen::of(self, choice).map_err(|refused| Why::from(refused).into())
    }

    /// Where `range` of the text, with each alias it touches whole, is in the
    /// real words.
    pub fn real(&self, range: &Range<usize>) -> Range<usize> {
        real(self.state(), &self.state().whole(range.clone()))
    }

    /// Where `real`, a range of the real words, is in the text.
    pub fn shown(&self, real: &Range<usize>) -> Range<usize> {
        shown(self.state(), real)
    }

    /// Replace; what was kept is asked about first.
    pub fn replace(&mut self, vault: Option<&Vault>, choice: Choice) -> Result<Done, Undone> {
        let chosen = self.chosen(choice)?;
        self.act(vault, |p, d| {
            if chosen.first.is != Is::Kept {
                return p.accept(d, &chosen.asked);
            }
            for at in &chosen.real {
                p.point(d, d.state.of_real(at), chosen.first.category);
            }
            let mut asked = p.proposals(d);
            asked.retain(|one| {
                let one = d.state.real(one.at.start)..d.state.real(one.at.end);
                chosen.real.iter().any(|at| meet(at, &one))
            });
            p.accept(d, &asked)
        })
    }

    /// Review again: what was replaced or kept is asked about once more.
    pub fn ask_again(&mut self, vault: Option<&Vault>, choice: Choice) -> Result<Done, Undone> {
        let chosen = self.chosen(choice)?;
        self.act(vault, |p, d| {
            // A replaced name shows its words again before they can be asked
            // about.
            let there = chosen.there(&d.state);
            p.leave(d, &there, Left::Keep(chosen.first.category))?;
            for at in &chosen.real {
                p.point(d, d.state.of_real(at), chosen.first.category);
            }
            Ok(())
        })
    }

    /// Hide: the words at `range` are a name, replaced here and wherever else
    /// the document asks about it.
    pub fn hide(
        &mut self,
        vault: Option<&Vault>,
        range: Range<usize>,
        category: Category,
    ) -> Result<Done, Undone> {
        self.act(vault, |p, d| {
            let at = real(&d.state, &d.state.whole(range));
            p.point(d, d.state.of_real(&at), category);
            let mut asked = p.proposals(d);
            let here = |one: &&Proposal| {
                meet(&at, &(d.state.real(one.at.start)..d.state.real(one.at.end)))
            };
            let whose = asked.iter().find(here).map(|one| one.whose.clone());
            let whose = whose.ok_or(Refused::Missing)?;
            asked.retain(|one| one.whose == whose);
            p.accept(d, &asked)
        })
    }

    /// Replace all, in `part` of the text where one is given. How many it
    /// replaced.
    pub fn replace_all(
        &mut self,
        vault: Option<&Vault>,
        part: Option<Range<usize>>,
    ) -> Result<Done<usize>, Undone> {
        let mut asked = Proposal::for_all(self.asks().to_vec());
        if let Some(part) = part {
            asked.retain(|one| one.range.start < part.end && part.start < one.range.end);
        }
        self.act(vault, |p, d| {
            let before = d.state.places.len();
            p.accept(d, &asked)?;
            Ok(d.state.places.len().saturating_sub(before))
        })
    }

    /// Where Keep and Not a name reach, in the real words: of all of a name
    /// only the same words.
    pub fn left_with(&self, choice: Choice) -> Vec<Range<usize>> {
        let Ok(chosen) = Chosen::of(self, choice) else {
            return Vec::new();
        };
        let mut real = chosen.real;
        let first = chosen.first.at.start..chosen.first.at.end;
        Project::alike(&self.document, &first, &mut real);
        real
    }

    /// Keep, or Not a name.
    pub fn leave(
        &mut self,
        vault: Option<&Vault>,
        choice: Choice,
        not_a_name: bool,
    ) -> Result<Done, Undone> {
        let mut chosen = self.chosen(choice)?;
        chosen.real = self.left_with(choice);
        let how = match not_a_name {
            true => Left::NotAName(chosen.first.category),
            false => Left::Keep(chosen.first.category),
        };
        self.act(vault, |p, d| p.leave(d, &chosen.there(&d.state), how))
    }

    /// New alias: somebody of their own, called `label` where one is given.
    pub fn new_alias(
        &mut self,
        vault: Option<&Vault>,
        choice: Choice,
        label: Option<&str>,
    ) -> Result<Done<Number>, Undone> {
        let chosen = self.chosen(choice)?;
        self.act(vault, |p, d| {
            let number = p.new_name(chosen.first.category, label)?;
            chosen.give(p, d, number)?;
            Ok(number)
        })
    }

    /// Same as: all of `choices` are `whom`, in one step. Two known names are
    /// combined, where all of the one is meant; Separate takes that back. Of
    /// those that [`OnlyHere`] has, `whom` gets the places here alone, but for
    /// those where no alias can stand. All of a name is never one with a name
    /// of another category. `dismissed`: the pairs that the user said are two,
    /// as they see them, also before the Project has them.
    pub fn same_as(
        &mut self,
        vault: Option<&Vault>,
        choices: &[Choice],
        whom: Whom,
        dismissed: &[(Number, Number)],
    ) -> Result<Done<Number>, Undone> {
        self.give_or_combine(vault, choices, whom, Some(dismissed))
    }

    /// [`Self::same_as`] where the user says it of the names themselves, not
    /// from a place: two full names are combined, too.
    pub fn link(
        &mut self,
        vault: Option<&Vault>,
        choices: &[Choice],
        whom: Whom,
    ) -> Result<Done<Number>, Undone> {
        self.give_or_combine(vault, choices, whom, None)
    }

    /// With `stay_two`, all that [`OnlyHere`] has stay two.
    fn give_or_combine(
        &mut self,
        vault: Option<&Vault>,
        choices: &[Choice],
        whom: Whom,
        stay_two: Option<&[(Number, Number)]>,
    ) -> Result<Done<Number>, Undone> {
        let one = |choice: &Choice| Ok((self.chosen(*choice)?, choice.reach));
        let chosen: Vec<_> = choices.iter().map(one).collect::<Result<_, Undone>>()?;
        let other = match whom {
            Whom::Name(number) => Err(number),
            Whom::At(at) => Ok(self.chosen(Choice {
                at,
                reach: Reach::All,
            })?),
        };
        // It may stand nowhere here, so only this sees that another window made
        // it somebody else since.
        let was = other
            .as_ref()
            .err()
            .map(|number| self.names().seen(*number));
        let mut asked = self.asked_of();
        // As the user saw them, and below as every window has left them.
        let seen = self.only_here(stay_two.unwrap_or_default());
        let whom = match &other {
            Ok(other) => other.first.who.clone(),
            Err(number) => Who::Known(*number),
        };
        self.act(vault, |p, d| {
            let into = match &other {
                Ok(other) => other.number(p, d)?,
                Err(number) if was != Some(p.names.seen(*number)) => {
                    return Err(Refused::Missing);
                }
                Err(number) => *number,
            };
            let category = p.names.seen(into).map(|(_, _, category)| category);
            let root = p.names.root(into);
            // Somebody new, by all that is asked about, also where no alias can
            // stand.
            let new = other.iter().flat_map(|other| &other.asked);
            asked.extend(new.map(|one| (Who::Known(root), one.category, one.words.clone())));
            let known = chosen
                .iter()
                .filter_map(|(one, reach)| match one.first.who {
                    Who::Known(number) if *reach == Reach::All => Some(number),
                    _ => None,
                });
            let known: Vec<_> = known.chain([root]).collect();
            let apart = p.apart;
            let now = OnlyHere::of(p, d, &asked, apart, known);
            let stay_two = |one| {
                let had = |only: &OnlyHere, whom: &Who| match stay_two {
                    Some(_) => only.has(one, whom),
                    None => only.is_open(one, whom),
                };
                one != root && (had(&seen, &whom) || had(&now, &Who::Known(root)))
            };
            for (chosen, reach) in &chosen {
                match (&chosen.first.who, reach) {
                    (Who::Known(number), Reach::All) if !stay_two(*number) => {
                        p.combine(*number, into)?;
                    }
                    (_, Reach::All) if Some(chosen.first.category) != category => {
                        return Err(Refused::NotTwoAlike);
                    }
                    _ => chosen.give(p, d, into)?,
                }
            }
            Ok(into)
        })
    }

    /// Same person, the answer to "May be the same": all of the name at `name`
    /// is `whom`, in the whole Project, or here alone where [`OnlyHere`] says
    /// that others still ask. Where the two still wait here, they are replaced
    /// first. The number of the name, which Separate takes where the two are
    /// one now, and of `whom`.
    pub fn same_person(
        &mut self,
        vault: Option<&Vault>,
        name: Spot,
        whom: Whom,
    ) -> Result<Done<(Number, Number)>, Undone> {
        let all = |at| Choice {
            at,
            reach: Reach::All,
        };
        let name = self.chosen(all(name))?;
        let there = match whom {
            Whom::At(at) => Some(self.chosen(all(at))?),
            Whom::Name(_) => None,
        };
        // As in `same_as`: another window may have made it somebody else.
        let was = match whom {
            Whom::Name(number) => self.names().seen(number),
            Whom::At(_) => None,
        };
        let seen = self.only_here(&[]);
        let shown = match (&there, whom) {
            (None, Whom::Name(number)) => Some(Who::Known(number)),
            (there, _) => there.as_ref().map(|there| there.first.who.clone()),
        };
        // At once: a proposal says where it is in the text as it was read.
        let both = [Some(&name), there.as_ref()].into_iter().flatten();
        let mut asked: Vec<_> = both.flat_map(|one| &one.asked).cloned().collect();
        asked.sort_by_key(|one| one.at.start);
        self.act(vault, |p, d| {
            if !asked.is_empty() {
                p.accept(d, &asked)?;
            }
            let number = name.made(d)?;
            let whom = match (&there, whom) {
                (Some(there), _) => there.made(d)?,
                (None, Whom::Name(whom)) if p.names.seen(whom) == was => whom,
                _ => return Err(Refused::Missing),
            };
            let (root, into) = (p.names.root(number), p.names.root(whom));
            // Somebody new has only places of this document.
            let open = matches!(name.first.who, Who::Known(_)) && root != into && {
                let now = OnlyHere::of(p, d, &[], &[], vec![root, into]);
                shown.is_some_and(|whom| seen.is_open(root, &whom))
                    || now.is_open(root, &Who::Known(into))
            };
            match open {
                true => name.give(p, d, into)?,
                false => p.combine(root, whom)?,
            }
            Ok((root, p.names.root(whom)))
        })
    }

    /// Separate: `name`, which was combined into another, is itself again.
    pub fn separate(&mut self, vault: &Vault, name: Number) -> Result<Done, Undone> {
        self.act_on_names(vault, |p| p.separate(name))
    }

    /// Rename: the name's label everywhere, or somebody new at these mentions
    /// alone.
    pub fn rename(
        &mut self,
        vault: Option<&Vault>,
        choice: Choice,
        label: &str,
    ) -> Result<Done<Number>, Undone> {
        if choice.reach != Reach::All {
            return self.new_alias(vault, choice, Some(label));
        }
        let chosen = self.chosen(choice)?;
        self.act(vault, |p, d| {
            let number = chosen.number(p, d)?;
            p.rename(number, label)?;
            Ok(number)
        })
    }

    /// The alias that [`Self::rename`] would give, or why it would refuse, for
    /// one of [`Self::mentions`]. Nothing changes.
    pub fn renamed(&self, vault: &Vault, choice: Choice, label: &str) -> Result<String, Why> {
        if self.home.is_none() {
            return Err(Why::NotStored);
        }
        let chosen = Chosen::of(self, choice)?;
        // As it refuses where no alias fits at any of them.
        let cause = chosen.asked.iter().map(|one| one.blocked);
        if choice.reach != Reach::All
            && chosen.asked.len() == chosen.real.len()
            && let Some(causes) = cause.collect::<Option<Vec<_>>>()
            && let Some(cause) = causes.first()
        {
            return Err(Refused::InText(*cause).into());
        }
        let renamed = |mut known: Known| -> Result<_, Refused> {
            let mut p = known.project();
            let number = match choice.reach {
                Reach::All => {
                    let mut document = Document::clone(&self.document);
                    let number = chosen.number(&mut p, &mut document)?;
                    p.rename(number, label)?;
                    number
                }
                _ => p.new_name(chosen.first.category, Some(label))?,
            };
            Ok((number, p.names.alias(number).ok_or(Refused::Missing)?))
        };
        let (number, alias) = renamed(self.known.clone())?;
        // Somebody new gets the Vault's next number, and other documents may
        // have taken some since this one read its names.
        match self.names().get(number) {
            Some(_) => Ok(alias),
            None => Ok(renamed(vault.known(self.known.owner())?)?.1),
        }
    }

    pub fn set_category(
        &mut self,
        vault: Option<&Vault>,
        choice: Choice,
        category: Category,
    ) -> Result<Done, Undone> {
        let chosen = self.chosen(choice)?;
        self.act(vault, |p, d| {
            match (&chosen.first.who, choice.reach) {
                (Who::Known(number), Reach::All) => p.set_category(*number, category)?,
                (Who::Known(_), _) => {
                    let number = p.new_name(category, None)?;
                    chosen.give(p, d, number)?;
                }
                _ => {
                    for real in &chosen.real {
                        let at = d.state.of_real(real);
                        p.point(d, at, category);
                    }
                }
            }
            Ok(())
        })
    }

    /// Fix the words: the name's are those at `real`, of the real words.
    pub fn fix_words(
        &mut self,
        vault: Option<&Vault>,
        at: Spot,
        real: Range<usize>,
    ) -> Result<Done, Undone> {
        let chosen = self.chosen(Choice {
            at,
            reach: Reach::This,
        })?;
        let done = self.act(vault, |p, d| {
            let range = d.state.of_real(&real);
            match &chosen.first.is {
                Is::Asked(proposal) => p.correct_proposal(d, proposal, range),
                Is::Placed { id, .. } => p.correct(d, *id, range),
                Is::Kept => {
                    let category = chosen.first.category;
                    // What it leaves out is asked about on its own.
                    for real in &chosen.real {
                        p.point(d, d.state.of_real(real), category);
                    }
                    if !chosen.real.iter().any(|was| meet(was, &real)) {
                        p.point(d, range, category);
                    }
                    let here = |one: &Proposal| {
                        meet(
                            &real,
                            &(d.state.real(one.at.start)..d.state.real(one.at.end)),
                        )
                    };
                    let asked = p.proposals(d).into_iter().find(here);
                    let range = d.state.of_real(&real);
                    p.correct_proposal(d, &asked.ok_or(Refused::Missing)?, range)?;
                    let words = d.state.of_real(&real);
                    p.leave(d, &[words], Left::Keep(category))
                }
            }
        })?;
        Ok(done)
    }

    /// The user points at words of the text: they are asked about.
    pub fn point(
        &mut self,
        vault: Option<&Vault>,
        range: Range<usize>,
        category: Category,
    ) -> Result<Done, Undone> {
        self.act(vault, |p, d| {
            let range = d.state.whole(range);
            p.point(d, range.start.into()..range.end.into(), category);
            Ok(())
        })
    }

    /// Points at each of `ranges`, and leaves as they are, with `keep`, the
    /// other places of the same name that are asked about only because of it,
    /// with the same words or a part of them.
    pub fn point_at(
        &mut self,
        vault: Option<&Vault>,
        ranges: &[Range<usize>],
        category: Category,
        keep: bool,
    ) -> Result<Done, Undone> {
        self.act(vault, |p, d| {
            let here: Vec<_> = (ranges.iter())
                .map(|range| real(&d.state, &d.state.whole(range.clone())))
                .collect();
            let at =
                |d: &Document, one: &Proposal| d.state.real(one.at.start)..d.state.real(one.at.end);
            let was: Vec<_> = (p.proposals(d).iter()).map(|one| at(d, one)).collect();
            for range in &here {
                p.point(d, d.state.of_real(range), category);
            }
            if !keep {
                return Ok(());
            }
            let asked = p.proposals(d);
            let asked = asked.iter().map(|one| (at(d, one), one));
            let (marked, mut others): (Vec<_>, Vec<_>) =
                asked.partition(|(one, _)| here.iter().any(|mark| meet(mark, one)));
            // "Maya Hart", asked about beside a marked "Maya", stays a question,
            // and so does somebody else's "Hart".
            others.retain(|(at, one)| {
                let same = |mark: &Proposal| {
                    let person = mark.category == Category::Person;
                    mark.whose == one.whose && is_part(&one.words, &mark.words, person)
                };
                !was.iter().any(|other| meet(other, at))
                    && marked.iter().any(|(_, mark)| same(mark))
            });
            let others: Vec<_> = (others.into_iter())
                .map(|(_, one)| one.at.clone())
                .collect();
            p.leave(d, &others, Left::Keep(category))
        })
    }

    /// Belongs to: `contact` is `person`'s here, or nobody's.
    pub fn set_belongs(
        &mut self,
        vault: Option<&Vault>,
        contact: Number,
        person: Option<Number>,
    ) -> Result<Done, Undone> {
        self.act(vault, |p, d| p.set_belongs(d, contact, person))
    }
}

fn meet(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

fn real(state: &State, range: &Range<usize>) -> Range<usize> {
    state.real(range.start.into())..state.real(range.end.into())
}
