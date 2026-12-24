//! Answers (#2170, decisions 17 and 18): each alias is matched when it
//! arrives, by its number, with the copies that really left.
use super::{
    Copy, DocumentId, Number, Project, Reply,
    out::loose,
    records::{ReplyState, Sent, Summary, Used},
    words::Words,
};
use crate::reading;
use std::{collections::BTreeSet, ops::Range, sync::LazyLock};

/// What is before it says whether it is an alias.
static NUMBER: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"\\?_([0-9]+)").expect("a valid pattern"));

/// What an alias of an answer shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Voice {
    /// Where the alias is in the answer's text.
    pub range: Range<usize>,
    /// The name whose words these are.
    pub number: Number,
    pub words: String,
}

/// Who stood under an alias: a name, or nobody the Project can say.
type Stood = BTreeSet<Option<Number>>;

impl Project<'_> {
    /// An answer that arrived. `answers`: the document it is for; none for a
    /// whole Project.
    pub fn receive(&self, text: &str, answers: Option<DocumentId>) -> Reply {
        let mut reply = Reply {
            answers,
            ..Reply::default()
        };
        self.edit_reply(&mut reply, 0..0, text);
        reply
    }

    /// Text over `range` of an answer, at its end for one still arriving. Each
    /// new alias in it reads whom it stood for; what was there keeps whom it
    /// has.
    pub fn edit_reply(&self, reply: &mut Reply, range: Range<usize>, new: &str) {
        let ReplyState { text, names } = &mut reply.state;
        text.replace_range(range.clone(), new);
        let end = range.start + new.len();
        names.retain_mut(|(at, _)| {
            let cut = match range.is_empty() {
                true => at.start < range.start && range.start < at.end,
                false => at.start < range.end && range.start < at.end,
            };
            if !cut && at.start >= range.end {
                *at = at.start + end - range.end..at.end + end - range.end;
            }
            // One more digit is another alias.
            !cut && !digit(text, at.end)
        });
        for (at, number) in self.read(text, reply.answers.as_deref()) {
            let new = at.start < end && range.start < at.end;
            if new
                && !names
                    .iter()
                    .any(|(old, _)| old.start < at.end && at.start < old.end)
            {
                names.push((at, number));
            }
        }
        names.sort_by_key(|(at, _)| at.start);
    }

    /// The user says whom the alias at `range` of an answer means.
    pub fn tell(&self, reply: &mut Reply, range: Range<usize>, number: Number) {
        let names = &mut reply.state.names;
        names.retain(|(at, _)| at.end <= range.start || range.end <= at.start);
        names.push((range, number));
        names.sort_by_key(|(at, _)| at.start);
    }

    /// The aliases of `text` that stood for one person: in what was sent of
    /// the document it answers, or, where that never held one, in all.
    fn read(&self, text: &str, answers: Option<&str>) -> Vec<(Range<usize>, Number)> {
        let all: Vec<&Copy> = self.copies.iter().collect();
        let mine: Vec<&Copy> = (all.iter().copied())
            .filter(|copy| answers.is_some() && copy.document.as_deref() == answers)
            .collect();
        let one = |label: &str, number: Number, is_loose: bool| {
            // "Case 1" that a sent text says itself is no alias anywhere.
            let own = |sent: &Sent| sent.own_loose && sent.number == number && sent.label == label;
            if is_loose && self.copies.iter().any(|copy| copy.aliases.iter().any(own)) {
                return None;
            }
            let stood = self.stood(&mine, label, number);
            let stood = match stood.is_empty() {
                true => self.stood(&all, label, number),
                false => stood,
            };
            let names: Option<Vec<Number>> = stood.into_iter().collect();
            let one = self.names.one_of(&names?)?;
            Some(self.speaker(one, answers).map_or(one, |(number, _)| number))
        };
        let mut found: Vec<(Range<usize>, Number)> = Vec::new();
        for said in NUMBER.captures_iter(text) {
            let (Some(at), Ok(number)) = (said.get(0), said[1].parse::<Number>()) else {
                continue;
            };
            if digit(text, at.end()) {
                continue;
            }
            let label = (self.labels(number).into_iter()).find_map(|label| {
                let start = at.start().checked_sub(label.len())?;
                (text.get(start..at.start())?.to_uppercase() == label).then_some((start, label))
            });
            if let Some((start, label)) = label
                && let Some(one) = one(&label, number, false)
            {
                found.push((start..at.end(), one));
            }
        }
        for (at, category, number) in loose(text) {
            if !digit(text, at.end)
                && let Some(one) = one(category.token(), number, true)
            {
                found.push((at, one));
            }
        }
        found
    }

    /// The labels a number was sent under or has now, the longest first.
    fn labels(&self, number: Number) -> Vec<String> {
        let sent = self.copies.iter().flat_map(|copy| &copy.aliases);
        let mut labels: Vec<String> = sent
            .filter(|sent| sent.number == number)
            .map(|sent| sent.label.clone())
            .collect();
        labels.extend(self.names.get(number).map(|name| name.label.clone()));
        labels.sort_by_key(|label| (std::cmp::Reverse(label.len()), label.clone()));
        labels.dedup();
        labels
    }

    /// Who stood under an alias in `copies`: whoever is at its places now,
    /// or, where none of them is left, the one with that number.
    fn stood(&self, copies: &[&Copy], label: &str, number: Number) -> Stood {
        let mut stood = Stood::new();
        for copy in copies {
            let there = copy.document.as_deref().and_then(|id| self.summary_of(id));
            for sent in copy.aliases.iter().filter(|sent| sent.number == number) {
                // The text's own words may end so: "The_PERSON_1".
                if sent.own && sent.label.ends_with(label) {
                    stood.insert(None);
                }
                if sent.label != label {
                    continue;
                }
                let numbers: BTreeSet<Number> = sent.stood.iter().map(|(n, _)| *n).collect();
                for was in numbers {
                    let at = |used: &&Used| {
                        sent.stood
                            .iter()
                            .any(|(n, id)| *n == was && used.ids.contains(id))
                    };
                    let now: Stood = (there.iter().flat_map(|d| &d.places))
                        .filter(at)
                        .map(|used| self.named(used.number))
                        .collect();
                    match now.is_empty() {
                        true => drop(stood.insert(self.named(was))),
                        false => stood.extend(now),
                    }
                }
            }
        }
        stood
    }

    fn named(&self, number: Number) -> Option<Number> {
        self.names.get(number).map(|_| number)
    }

    fn summary_of(&self, id: &str) -> Option<&Summary> {
        self.documents.iter().find(|summary| summary.document == id)
    }

    /// Each alias of an answer that reads a name, in the words of the document
    /// it answers.
    pub fn voices(&self, reply: &Reply) -> Vec<Voice> {
        (reply.state.names.iter())
            .filter_map(|(range, number)| {
                let (number, mut words) = self.speaker(*number, reply.answers.as_deref())?;
                // "Ltd." doubles no full stop that the answer has already.
                if words.ends_with('.') && reply.state.text[range.end..].starts_with('.') {
                    words.pop();
                }
                Some(Voice {
                    range: range.clone(),
                    number,
                    words,
                })
            })
            .collect()
    }

    /// An answer as the user reads it, worked out each time.
    pub fn shown(&self, reply: &Reply) -> String {
        let (mut out, mut last) = (String::new(), 0);
        for voice in self.voices(reply) {
            out.push_str(&reply.state.text[last..voice.range.start]);
            out.push_str(&voice.words);
            last = voice.range.end;
        }
        out + &reply.state.text[last..]
    }

    /// The name an alias speaks with, and its words: as `document` has them,
    /// else the fullest the Project knows. Of some that are combined, the kept
    /// one comes first.
    pub fn speaker(&self, number: Number, document: Option<&str>) -> Option<(Number, String)> {
        let root = self.names.root(number);
        let here: Vec<&Summary> = document
            .and_then(|id| self.summary_of(id))
            .into_iter()
            .collect();
        let all: Vec<&Summary> = self.documents.iter().collect();
        fn places<'s>(of: &[&'s Summary], one: Number) -> Vec<&'s str> {
            let places: Vec<&Used> = (of.iter().flat_map(|d| &d.places))
                .filter(|used| used.number == one && used.words.is_some())
                .collect();
            let teach = places.iter().any(|used| used.teaches);
            let words = places
                .into_iter()
                .filter(move |used| used.teaches || !teach);
            words.filter_map(|used| used.words.as_deref()).collect()
        }
        // The words this document has for one, or the fullest anywhere.
        let said = |one: Number| best(&places(&here, one));
        let known = |one: Number| {
            let held = (self.names.get(one).into_iter()).flat_map(|name| &name.words);
            let mut words: Vec<&str> = best_of(&places(&all, one)).into_iter().collect();
            words.extend(held.map(|held| held.words.as_str()));
            best(&words)
        };
        // The kept name, also under the number it had where it came from.
        let kept = known(root).map(|words| Words::of(&words));
        let as_kept = |one: &Number| {
            let words = said(*one).map(|words| Words::of(&words));
            words.is_some_and(|words| kept.as_ref().is_some_and(|kept| kept.same(&words)))
        };
        let group = self.names.group(number);
        let mut who = vec![root];
        who.extend(group.iter().copied().filter(as_kept));
        who.push(number);
        who.extend(group);
        (who.iter().find_map(|one| Some((*one, said(*one)?))))
            .or_else(|| who.iter().find_map(|one| Some((*one, known(*one)?))))
    }
}

/// The first of `words` with the most words in it.
fn best_of<'w>(words: &[&'w str]) -> Option<&'w str> {
    let len = |words: &str| Words::of(words).len();
    let most = words.iter().map(|words| len(words)).max()?;
    words.iter().copied().find(|words| len(words) == most)
}

fn best(words: &[&str]) -> Option<String> {
    best_of(words).map(|words| reading::flow(words).into_owned())
}

/// Whether a digit of any script stands at `at`: an alias never ends there.
fn digit(text: &str, at: usize) -> bool {
    text[at..]
        .chars()
        .next()
        .is_some_and(|c| c.is_numeric() && !crate::view::note_marker(c))
}
