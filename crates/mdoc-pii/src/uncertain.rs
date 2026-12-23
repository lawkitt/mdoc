//! Uncertain matches (#1880): a known person's lone first name or surname
//! that stands inside someone else's full name ("Bennett" in "Daniel
//! Bennett" beside a marked "Maya Bennett") may be either person. It stays
//! pending, outside the default apply ([`Review::pending_plans`]), until
//! the user says whose it is: a separate person
//! ([`Review::separate_uncertain`]) or the known one, by an explicit
//! identity for its range. Pending, it still counts in
//! [`Review::remaining`], so the document still needs attention. The
//! question is read from the text and that proposal alone, so nothing done
//! to the known person ends it (#2083), but for some changes once another
//! letter made them an organization (#2090). The text can: [`name_around`]
//! sees no other name at a sentence start, for one (#1891).

use super::{
    Category, Review, Variant,
    propagation::{Around, People, TextRead, name_around, parse_form},
    reading::Reading,
    restore::InTextCause,
};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::{Arc, Mutex},
};

/// A pending mention that may be a known person or someone else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UncertainMention {
    /// The mention: "Bennett".
    pub range: Range<usize>,
    /// Its variant, whose other mentions are not in doubt.
    pub variant: u64,
    /// The known person it joins by its wording: Maya Bennett's identity.
    pub identity: u64,
    /// The other full name it stands in, as written: "Daniel **Bennett**".
    pub name: Range<usize>,
    /// That name's words: "Daniel Bennett".
    pub words: String,
    /// The sentence it stands in, to show for the decision.
    pub sentence: Range<usize>,
}

/// The text as it was last read for its questions, which a frame of the
/// desktop asks for up to seven times. It holds the text it read and is
/// used for that text alone, so no edit, Undo or change from elsewhere has
/// to drop it. A copy of the review reads its own.
#[derive(Default)]
pub(crate) struct Kept(Mutex<Option<(Arc<str>, TextRead)>>);

impl Kept {
    fn read<R>(&self, source: &Arc<str>, ask: impl FnOnce(&TextRead) -> R) -> R {
        let mut kept = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // The same text is told by its pointer; another is compared.
        let (_, read) = match kept.take().filter(|(text, _)| text == source) {
            Some(same) => kept.insert(same),
            None => kept.insert((source.clone(), TextRead::of(source))),
        };
        ask(read)
    }
}

impl Clone for Kept {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl Review {
    /// Why neither answer to `mention` can be given in `source`, when no
    /// alias can take the whole name's place: only a change of the text ends
    /// the question. An alias inside the name's formatting is somebody's.
    pub fn refuses_answer(&self, source: &str, mention: &UncertainMention) -> Option<InTextCause> {
        let name = &mention.name;
        let cause = match Self::validate_manual(source, name.clone()) {
            Err(_) => Reading::of(source).why_in_text(source, name),
            Ok(_) if (self.applied().iter()).any(|a| super::overlaps(&a.range, name)) => {
                Reading::of(source).what_is_inside(source, name)
            }
            Ok(_) => return None,
        };
        // Its name can't be marked by hand either, as `Other` would say.
        Some(match cause {
            InTextCause::Other => InTextCause::Formatting,
            cause => cause,
        })
    }
    /// How much longer than its text `range` was before the names in it were
    /// replaced, by the words the table has for them, as a letter opened
    /// again reads them; none with a forgotten one, whose words are gone.
    fn written_longer(&self, range: &Range<usize>) -> Option<isize> {
        let first = (self.applied()).partition_point(|a| a.range.end <= range.start);
        (self.applied()[first..].iter())
            .take_while(|a| a.range.start < range.end)
            .map(|a| {
                let shown = self.source.get(a.range.clone())?;
                let written = self.split_wording(a).ok()?;
                Some(written.chars().count() as isize - shown.chars().count() as isize)
            })
            .sum()
    }
    /// Pending mentions that may be a known person or the other full name
    /// they stand in, in source order. A mark by hand, a pinned identity, or
    /// a name proposed for the whole wording settles one. A form that
    /// propagation or a Project proposes is in doubt alike, and stays so
    /// after a change to the name it was found for (#2083), if that is still
    /// a person's or holds the full name the word is a form of (#2090).
    pub fn uncertain_mentions(&self) -> Vec<UncertainMention> {
        self.uncertain_without(&HashSet::new())
    }
    /// [`Self::uncertain_mentions`] as they would be were `unpinned` pinned
    /// to no one.
    pub(crate) fn uncertain_without(
        &self,
        unpinned: &HashSet<(usize, usize)>,
    ) -> Vec<UncertainMention> {
        // Proposed for a name mdoc knows: not by the user, and by a scan
        // only as a form of the full name it joined. A Project's firm or
        // town is no person's form, whatever word stands beside it ("Leeds
        // Station").
        let known_form = |v: &Variant| {
            let person = || !v.detected && v.category == Category::Person;
            v.managed || v.priority == 0 && (person() || self.form_of_its_name(v))
        };
        let form = |id: u64| self.variant(id).is_some_and(known_form);
        let lone: Vec<_> = (self.candidates().iter())
            .filter(|c| {
                self.variant(c.variant).is_some_and(|v| {
                    (known_form(v) || v.category == Category::Person && v.priority == 0)
                        && !v.original.contains(char::is_whitespace)
                }) && (unpinned.contains(&(c.range.start, c.range.end))
                    || self.tracking.assignment(&c.range).is_none())
            })
            .collect();
        if lone.is_empty() {
            return Vec::new();
        }
        // The known people, with those whose mentions an edit left pending
        // until discovery runs again.
        let mut names = self.known_people();
        names.extend((self.candidates().iter()).filter_map(|c| {
            let v = self.variant(c.variant)?;
            if v.category != Category::Person || !v.original.contains(char::is_whitespace) {
                return None;
            }
            Some((
                self.occurrence_identity(c.variant, &c.range)?,
                v.original.clone(),
            ))
        }));
        // Someone whose every mention is kept is still who a lone surname
        // may be: Keep for all of them answers nothing about it (#2043).
        names.extend(
            (self.kept_mentions().into_iter()).filter_map(|(_, wording, id)| {
                let id = id?;
                let person = self.identity(id)?.category == Category::Person;
                (person && wording.contains(char::is_whitespace)).then(|| (id, wording.clone()))
            }),
        );
        // Another spelling of a mark taken back makes nobody known: the mark
        // undone on "Daniel **Bennett**" leaves "Daniel Bennett" proposed,
        // which would settle the first place unasked (#1891).
        let undone: HashSet<&str> = (self.variants().iter())
            .filter(|v| self.spells_cancelled_mark(v.id))
            .map(|v| v.original.as_ref())
            .collect();
        names.retain(|(_, wording)| !undone.contains(wording.as_ref()));
        for (id, _) in &mut names {
            *id = self.shown_as(*id);
        }
        let known: HashSet<u64> = names.iter().map(|(id, _)| *id).collect();
        let people =
            People::new(names.iter().map(|(id, w)| (*id, w.as_ref()))).reading(&self.source);
        let mut covered: Vec<Range<usize>> = (self.candidates().iter().map(|c| c.range.clone()))
            .chain(self.applied().iter().map(|a| a.range.clone()))
            .chain(self.tracking.exclusions.iter().map(|e| e.range.clone()))
            .collect();
        covered.sort_by_key(|r| (r.start, r.end));
        let whose: HashMap<(usize, usize), u64> = (lone.iter())
            .filter_map(|c| {
                let identity = self.occurrence_identity(c.variant, &c.range)?;
                Some(((c.range.start, c.range.end), identity))
            })
            .collect();
        let longer = |range: &Range<usize>| self.written_longer(range);
        self.kept.read(&self.source, |read| {
            let around = Around::new(&self.source, read, people, covered, &longer);
            lone.into_iter()
                .filter_map(|c| {
                    let identity = (self.occurrence_identity(c.variant, &c.range))
                        .filter(|id| form(c.variant) || known.contains(id))?;
                    let known = !form(c.variant);
                    let anothers = |word: &Range<usize>| {
                        (whose.get(&(word.start, word.end))).is_some_and(|other| *other != identity)
                    };
                    let (name, words) = name_around(&around, &c.range, known, anothers)?;
                    Some(UncertainMention {
                        range: c.range.clone(),
                        variant: c.variant,
                        identity,
                        sentence: sentence(&self.source, &name),
                        name,
                        words,
                    })
                })
                .collect()
        })
    }
    /// Whether `variant` is a form of a full name its own name holds: a
    /// person's, whatever category another letter gave them.
    fn form_of_its_name(&self, variant: &Variant) -> bool {
        let own = self.own_identity(variant.id).unwrap_or(variant.identity);
        let name = (self.identity(own)).and_then(|own| self.names.names.name(&own.key));
        name.is_some_and(|name| {
            let people = People::new(name.wordings.iter().map(|(_, w)| (own, w.as_ref())));
            parse_form(&variant.original).is_some_and(|form| people.candidates(&form).proposed)
        })
    }
    /// How many other people the uncertain mentions may be: their full
    /// names, each counted once however often it appears.
    pub fn uncertain_people(&self) -> usize {
        let mentions = self.uncertain_mentions();
        let names: HashSet<&str> = mentions.iter().map(|m| m.words.as_str()).collect();
        names.len()
    }
    /// Settle `mention` apart: its full name is marked as a name of its
    /// own of `category`, as a mark by hand, one undo step with the forms
    /// that follow from it. Its variant. A mention no longer in
    /// doubt as given, after an edit or another choice, is refused.
    pub fn separate_uncertain(
        &mut self,
        source: &str,
        mention: &UncertainMention,
        category: Category,
    ) -> Result<u64, String> {
        if source != &*self.source || !self.uncertain_mentions().contains(mention) {
            return Err("This mention is no longer in doubt.".into());
        }
        self.add_manual(source, mention.name.clone(), category)
    }
}

/// The sentence around `range`, on its line: from the end of the one
/// before to its own end mark.
fn sentence(source: &str, range: &Range<usize>) -> Range<usize> {
    let ends = |c: char| matches!(c, '.' | '!' | '?' | '\n');
    let start = source[..range.start].rfind(ends).map_or(0, |i| i + 1);
    let start =
        start + (source[start..range.start].len() - source[start..range.start].trim_start().len());
    let end = source[range.end..].find(ends).map_or(source.len(), |i| {
        let at = range.end + i;
        at + usize::from(!source[at..].starts_with('\n'))
    });
    start..end
}
