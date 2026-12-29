//! Answers: each alias is matched when it
//! arrives, by its number, with the copies that really left.
use super::{
    Copy, DocumentId, Names, Number, Project, Reply,
    open::overlap,
    out::{Labels, loose, may_count, spelt, starts, written},
    records::{Held, Name, Read, ReplyState, Sent, Source, Summary},
    words::Words,
};
use crate::{Category, generated_alias, reading};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ops::Range,
    sync::LazyLock,
};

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

/// What may be an alias in an answer.
struct Said {
    range: Range<usize>,
    label: String,
    number: Number,
    /// "Person 1".
    is_loose: bool,
}

/// The most bytes read of what stands beside an alias.
const BESIDE: usize = 200;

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

    /// Text over `range` of an answer, at its end for one still arriving. The
    /// aliases at it are read as in one that arrives so; each that is still
    /// the same keeps whom it has.
    pub fn edit_reply(&self, reply: &mut Reply, range: Range<usize>, new: &str) {
        let ReplyState { text, names } = &mut reply.state;
        // What stands beside an alias without a blank can be a part of it.
        let blank = char::is_whitespace;
        let from = (text[..range.start].char_indices().rev())
            .find(|(_, c)| blank(*c))
            .map_or(0, |(at, c)| at + c.len_utf8());
        let to = text[range.end..]
            .find(blank)
            .unwrap_or(text.len() - range.end);
        let beside = |text: &str, at: &Range<usize>| {
            let before = text[..at.start].chars().rev();
            let after = text[at.end..].chars();
            (
                (before.take(BESIDE).take_while(|c| !blank(*c))).collect::<String>(),
                (after.take(BESIDE).take_while(|c| !blank(*c))).collect::<String>(),
            )
        };
        let was: Vec<_> = names.iter().map(|one| beside(text, &one.at)).collect();
        text.replace_range(range.clone(), new);
        let end = range.start + new.len();
        let near = |at: &Range<usize>| at.start <= end + to && from <= at.end;
        let read = self.read(text, reply.answers.as_deref());
        let now: HashSet<_> = read.iter().map(|(at, _)| at.clone()).collect();
        let mut was = was.into_iter();
        names.retain_mut(|Read { at, .. }| {
            let cut = match range.is_empty() {
                true => at.start < range.start && range.start < at.end,
                false => at.start < range.end && range.start < at.end,
            };
            if !cut && at.start >= range.end {
                *at = at.start + end - range.end..at.end + end - range.end;
            }
            let was = was.next();
            !cut && (was == Some(beside(text, at)) || now.contains(at))
        });
        let mut all: BTreeMap<usize, Read> =
            (names.drain(..).map(|one| (one.at.start, one))).collect();
        for (at, number) in read {
            // No two of them overlap, so only the last before its end may be
            // at it.
            let last = all.range(..at.end).next_back();
            let there = last.is_some_and(|(_, old)| overlap(&old.at, &at));
            if let Some(number) = number.filter(|_| near(&at) && !there) {
                let told = false;
                all.insert(at.start, Read { at, number, told });
            }
        }
        names.extend(all.into_values());
    }

    /// The user says whom the alias at `range` of an answer means.
    pub fn tell(&self, reply: &mut Reply, range: Range<usize>, number: Number) {
        let names = &mut reply.state.names;
        names.retain(|Read { at, .. }| at.end <= range.start || range.end <= at.start);
        names.push(Read {
            at: range,
            number,
            told: true,
        });
        names.sort_by_key(|read| read.at.start);
    }

    /// Whom the user said that an alias of `answer` means, it means in its
    /// `title`, too, where that is written the same way.
    pub fn tell_title(&self, title: &mut Reply, answer: &Reply) {
        let text = |reply: &Reply, at: &Range<usize>| spelt(&reply.state.text[at.clone()]);
        let told = answer.state.names.iter().filter(|read| read.told);
        let told: HashMap<_, _> =
            (told.filter_map(|read| Some((text(answer, &read.at)?, read.number)))).collect();
        let mut all = self.unread(title);
        all.extend(title.state.names.iter().map(|read| read.at.clone()));
        for at in all {
            if let Some(number) = text(title, &at).and_then(|alias| told.get(&alias)) {
                self.tell(title, at, *number);
            }
        }
    }

    /// The aliases of `text`, each with the one person it stood for: in what
    /// was sent of the document it answers, or, where that never held one, in
    /// all. One with a blank before its number reads nobody by itself.
    fn read(&self, text: &str, answers: Option<&str>) -> Vec<(Range<usize>, Option<Number>)> {
        let (mine, all) = self.copies_of(answers);
        let one = |label: &str, number: Number, is_loose: bool| {
            // "Case 1" that a sent text says itself is no alias anywhere.
            let own = |sent: &Sent| sent.own_loose && sent.number == number && sent.label == label;
            if is_loose && self.copies.iter().any(|copy| copy.aliases.iter().any(own)) {
                return None;
            }
            let stood = self.stood_for(&mine, &all, label, number);
            let names: Option<Vec<Number>> = stood.into_iter().collect();
            self.names.one_of(&names?)
        };
        // An answer may say one alias many times.
        let said = RefCell::new(HashMap::new());
        let one = |label: &str, number: Number, is_loose: bool| {
            let key = (label.to_owned(), number, is_loose);
            let known = said.borrow().get(&key).copied();
            known.unwrap_or_else(|| {
                let one = one(label, number, is_loose);
                said.borrow_mut().insert(key, one);
                one
            })
        };
        let aliases = self.aliases(text).into_iter();
        let read = aliases.map(|said| {
            let who = match may_count(&text[said.range.clone()]) {
                true => None,
                false => one(&said.label, said.number, said.is_loose),
            };
            (said.range, who)
        });
        read.collect()
    }

    /// Everybody who stood under the alias at `range` of an answer, as
    /// [`Self::read`] looks for them.
    pub fn may_mean(&self, reply: &Reply, range: &Range<usize>) -> BTreeSet<Number> {
        let mut aliases = self.aliases(&reply.state.text).into_iter();
        let Some(said) = aliases.find(|said| said.range == *range) else {
            return BTreeSet::new();
        };
        let (mine, all) = self.copies_of(reply.answers.as_deref());
        let stood = self.stood_for(&mine, &all, &said.label, said.number);
        let people = stood.into_iter().flatten();
        people.map(|number| self.names.root(number)).collect()
    }

    /// The copies of the document that is answered, and all.
    fn copies_of(&self, answers: Option<&str>) -> (Vec<&Copy>, Vec<&Copy>) {
        let mine = |copy: &&Copy| answers.is_some() && copy.document.as_deref() == answers;
        (
            self.copies.iter().filter(mine).collect(),
            self.copies.iter().collect(),
        )
    }

    /// All that may be an alias in `text`: under a label that was sent or
    /// that the name has, in any case and beside any letter; under one of
    /// mdoc's own only where it stands alone. A loose one only under a label
    /// that was sent, or mdoc's own.
    fn aliases(&self, text: &str) -> Vec<Said> {
        let (labels, sent) = (self.labels(), self.sent_labels());
        let mut found = Vec::new();
        for said in NUMBER.captures_iter(text) {
            let (Some(at), Ok(number)) = (said.get(0), said[1].parse::<Number>()) else {
                continue;
            };
            let known = |label: &String| {
                let start = starts(&text[..at.start()], label, false)?;
                Some((start, label.clone()))
            };
            let own = |label: &str| {
                let before = text[..at.start()].strip_suffix(label)?;
                (!before.ends_with(char::is_alphanumeric)).then(|| (before.len(), label.to_owned()))
            };
            let known = labels.get(&number).into_iter().flatten().find_map(known);
            let label = known.or_else(|| {
                let mut tokens = Category::ALL.iter().map(|category| category.token());
                tokens.find_map(own)
            });
            if let Some((start, label)) = label {
                found.push(Said {
                    range: start..at.end(),
                    label,
                    number,
                    is_loose: false,
                });
            }
        }
        // The longest label of each is the first.
        let mut loose = loose(text, &sent);
        loose.dedup_by_key(|(range, ..)| range.end);
        found.extend(loose.into_iter().map(|(range, label, number)| Said {
            range,
            label,
            number,
            is_loose: true,
        }));
        found.retain(|said| !digit(text, said.range.end));
        found
    }

    /// The labels that each number was sent under or has now.
    pub(super) fn labels(&self) -> Labels {
        let mut all = self.sent_labels();
        for (number, name) in self.names.iter() {
            all.entry(number).or_default().push(name.label.clone());
        }
        sorted(all)
    }

    fn sent_labels(&self) -> Labels {
        let mut all = Labels::new();
        let sent = self.copies.iter().flat_map(|copy| &copy.aliases);
        for sent in sent.filter(|sent| !sent.stood.is_empty()) {
            all.entry(sent.number).or_default().push(sent.label.clone());
        }
        sorted(all)
    }

    /// Who stood under an alias in the copies of the document that is
    /// answered, or, where those never held one, in all.
    fn stood_for(&self, mine: &[&Copy], all: &[&Copy], label: &str, number: Number) -> Stood {
        let stood = self.stood(mine, label, number);
        match stood.is_empty() {
            true => self.stood(all, label, number),
            false => stood,
        }
    }

    /// Who stood under an alias in `copies`; nobody for a text's own words.
    fn stood(&self, copies: &[&Copy], label: &str, number: Number) -> Stood {
        let people = self.people(copies, label, number).0.into_iter();
        let mut stood: Stood = people.map(|number| self.named(number)).collect();
        let sent = copies.iter().flat_map(|copy| &copy.aliases);
        let mut own = sent.filter(|sent| sent.number == number && sent.own);
        if own.any(|sent| sent.label == label || sent.label.is_empty() && !token(label)) {
            stood.insert(None);
        }
        stood
    }

    /// The numbers that stood under an alias in `copies`: of whoever is at
    /// each of its places now, or, where that is gone, was there. And whether
    /// any of the places is there still.
    fn people(&self, copies: &[&Copy], label: &str, number: Number) -> (BTreeSet<Number>, bool) {
        // Most copies of a document have the same places.
        let mut stood = HashSet::new();
        for copy in copies {
            let sent = copy.aliases.iter();
            for sent in sent.filter(|sent| sent.number == number && sent.label == label) {
                let places = sent.stood.iter();
                stood.extend(places.map(|(was, id)| (copy.document.as_deref(), *was, *id)));
            }
        }
        let mut stand = false;
        let now = stood.into_iter().map(|(document, was, id)| {
            let there = document.and_then(|id| self.summary_of(id)).into_iter();
            let mut places = there.flat_map(|d| &d.places);
            let now = places.find(|used| used.ids.contains(&id));
            stand |= now.is_some();
            now.map_or(was, |used| used.number)
        });
        (now.collect(), stand)
    }

    fn named(&self, number: Number) -> Option<Number> {
        self.names.get(number).map(|_| number)
    }

    fn summary_of(&self, id: &str) -> Option<&Summary> {
        self.documents.iter().find(|summary| summary.document == id)
    }

    /// Whom the aliases of an answer read now, as in a new one to the same
    /// copies: whoever is at the places of each, and nobody where two are. Whom
    /// the user told stays, and, where those places are gone, whom it read.
    pub fn heard(&self, reply: &Reply) -> Vec<(Range<usize>, Number)> {
        let (mine, all) = self.copies_of(reply.answers.as_deref());
        let mut known = HashMap::new();
        let mut now = |read: &Read| -> Option<Number> {
            // As it was read: the labels may be others now.
            let text = &reply.state.text[read.at.clone()];
            let Some(alias) = written(text).filter(|_| !read.told) else {
                return Some(read.number);
            };
            if may_count(text) {
                return None;
            }
            let (people, stand) = known.entry(alias).or_insert_with_key(|(label, number)| {
                let (people, stand) = self.people(&mine, label, *number);
                match people.is_empty() {
                    true => self.people(&all, label, *number),
                    false => (people, stand),
                }
            });
            let people: Vec<Number> = people.iter().copied().collect();
            match people.is_empty() {
                true => Some(read.number),
                false => {
                    let one = self.names.one_of(&people)?;
                    let one = if *stand { one } else { read.number };
                    self.named(one)
                }
            }
        };
        let names = reply.state.names.iter();
        names
            .filter_map(|read| Some((read.at.clone(), now(read)?)))
            .collect()
    }

    /// The aliases of an answer that read nobody: the user may say who is
    /// meant.
    pub fn unread(&self, reply: &Reply) -> Vec<Range<usize>> {
        // They are in order, and no two overlap.
        let names = &reply.state.names;
        let was_read = |range: &Range<usize>| {
            let last = names.partition_point(|read| read.at.start < range.end);
            let last = last.checked_sub(1).map(|last| &names[last].at);
            last.is_some_and(|read| overlap(read, range))
        };
        // A loose one that was sent, and that no sent text says itself.
        let sent = || self.copies.iter().flat_map(|copy| &copy.aliases);
        let stood: HashSet<_> = (sent().filter(|sent| !sent.stood.is_empty()))
            .map(|sent| (&sent.label[..], sent.number))
            .collect();
        let own: HashSet<_> = (sent().filter(|sent| sent.own_loose))
            .map(|sent| (&sent.label[..], sent.number))
            .collect();
        let mut found = self.aliases(&reply.state.text);
        found.retain(|said| {
            let alias = (&said.label[..], said.number);
            !was_read(&said.range)
                && (!said.is_loose || stood.contains(&alias) && !own.contains(&alias))
        });
        let mut found: Vec<_> = found.into_iter().map(|said| said.range).collect();
        // Those that read a name before are asked about, whatever is sent
        // since.
        let voices: HashSet<_> = (self.voices(reply).into_iter())
            .map(|voice| voice.range.start)
            .collect();
        let was = names.iter().map(|read| read.at.clone());
        found.extend(was.filter(|at| !voices.contains(&at.start)));
        found.sort_by_key(|range| range.start);
        found
    }

    /// Each alias of an answer that reads a name, in the words of the document
    /// it answers.
    pub fn voices(&self, reply: &Reply) -> Vec<Voice> {
        let mut speakers = HashMap::new();
        (self.heard(reply).into_iter())
            .filter_map(|(range, number)| {
                let speaker = speakers.entry(number);
                let speaker =
                    speaker.or_insert_with(|| self.speaker(number, reply.answers.as_deref()));
                let (number, mut words) = speaker.clone()?;
                // "Ltd." doubles no full stop that the answer has already.
                if words.ends_with('.') && reply.state.text[range.end..].starts_with('.') {
                    words.pop();
                }
                Some(Voice {
                    range,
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

    /// An answer made a document outside every Project: its text as the user
    /// reads it, and the names in it, under their numbers, for a scan of it to
    /// find.
    pub fn promoted(&self, reply: &Reply) -> (String, Names) {
        let mut names = Names::default();
        for voice in self.voices(reply) {
            let root = self.names.root(voice.number);
            let Some(name) = self.names.get(root) else {
                continue;
            };
            let held = Held {
                words: voice.words,
                by_hand: false,
                from: Source::Added,
            };
            let own = Name {
                words: Vec::new(),
                ..name.clone()
            };
            names.0.entry(root).or_insert(own).hold(held);
        }
        (self.shown(reply), names)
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
        fn words<'s>(of: &[&'s Summary], one: Number, stand: bool) -> Vec<(&'s str, bool)> {
            (of.iter().flat_map(|d| &d.places))
                .filter(|used| used.number == one && stand != used.ids.is_empty())
                .filter_map(|used| Some((used.words.as_deref()?, used.by_hand)))
                .collect()
        }
        let best = |words: &[(&str, bool)]| {
            let best = goes_by(words, self.names.category(number));
            best.first().map(|words| reading::flow(words).into_owned())
        };
        // The words this document has for one, or had, or the fullest anywhere.
        let said = |one: Number| best(&words(&here, one, true));
        let had = |one: Number| best(&words(&here, one, false));
        let known = |one: Number| {
            let name = self.names.get(one);
            let held = |copies: bool| {
                let held = name.into_iter().flat_map(|name| &name.words);
                let held = held.filter(move |held| copies == (held.from == Source::Copies));
                held.map(|held| (held.words.as_str(), held.by_hand))
            };
            let mut known = words(&all, one, true);
            known.extend(words(&all, one, false));
            known.extend(held(false));
            best(&known).or_else(|| best(&held(true).collect::<Vec<_>>()))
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
            .or_else(|| who.iter().find_map(|one| Some((*one, had(*one)?))))
            .or_else(|| who.iter().find_map(|one| Some((*one, known(*one)?))))
    }

    /// The words of `numbers` that a list shows, those of a reply first.
    pub fn words_of(&self, numbers: &[Number]) -> Vec<String> {
        self.listed(numbers).0
    }

    /// [`Self::words_of`], and how many of them, the first, are what the name
    /// goes by ([`goes_by`]).
    pub fn listed(&self, numbers: &[Number]) -> (Vec<String>, usize) {
        let of = |number: &Number| {
            let places = self.documents.iter().flat_map(|one| &one.places);
            let mut words: Vec<(&str, bool)> = (places.filter(|used| used.number == *number))
                .filter_map(|used| Some((used.words.as_deref()?, used.by_hand)))
                .collect();
            let held = self.names.get(*number).into_iter().flat_map(Name::known);
            words.extend(held.map(|held| (held.words.as_str(), held.by_hand)));
            words
        };
        let all: Vec<Vec<(&str, bool)>> = numbers.iter().map(of).collect();
        let mut words: Vec<String> = Vec::new();
        let mut add = |new: &str| {
            if !words.iter().any(|words| words == new) {
                words.push(new.to_owned());
            }
            words.len()
        };
        let first = numbers.first().copied();
        let spoken = first
            .and_then(|number| self.speaker(number, None))
            .filter(|(number, _)| numbers.contains(number));
        let category = first.and_then(|number| self.names.category(number));
        let own = all.iter().flat_map(|words| goes_by(words, category));
        let spoken = spoken.iter().map(|(_, words)| words.as_str());
        let called = spoken.chain(own).map(&mut add).last().unwrap_or_default();
        all.iter().flatten().for_each(|(words, _)| {
            add(words);
        });
        (words, called)
    }
}

fn sorted(mut all: Labels) -> Labels {
    for labels in all.values_mut() {
        labels.sort_by_key(|label| (std::cmp::Reverse(label.len()), label.clone()));
        labels.dedup();
    }
    all
}

/// What a name goes by, the fullest first: those of its words, each with
/// whether the user put that place under it. Such a place gives it no other
/// name: its words count where they say more of the same name, or where the
/// name has nothing else. A title or a bare alias says nothing. Of its forms
/// the basic one is first: "Олег Титов" before "Олегом Титовым".
pub fn goes_by<'w>(all: &[(&'w str, bool)], category: Option<Category>) -> Vec<&'w str> {
    let mut read: Vec<(&str, bool, Words, usize)> = Vec::new();
    for (words, by_hand) in all {
        match read.iter_mut().find(|(seen, ..)| seen == words) {
            Some((_, hand, ..)) => *hand &= by_hand,
            None => {
                let name = Words::named(words, category);
                let len = match generated_alias(words) || name.nobody() {
                    true => 0,
                    false => name.len(),
                };
                read.push((words, *by_hand, name, len));
            }
        }
    }
    read.sort_by_key(|(.., len)| std::cmp::Reverse(*len));
    for at in 0..read.len() {
        let is_basic = |one: &(&str, bool, Words, usize)| {
            let form = &read[at].2;
            one.3 == read[at].3 && form.case_of(&one.2) && !one.2.case_of(form)
        };
        if let Some(basic) = (at + 1..read.len()).find(|other| is_basic(&read[*other])) {
            read[at..=basic].rotate_right(1);
        }
    }
    let own = read
        .iter()
        .position(|(_, by_hand, _, len)| !by_hand && *len > 0);
    let plain = (read.iter()).any(|(words, .., len)| *len > 0 && !words.contains('@'));
    let person = category == Some(Category::Person);
    let counts = |(words, by_hand, name, _): &(&str, bool, Words, usize)| {
        let more = |own: &(&str, bool, Words, usize)| {
            // "ann@lee.example" says no more of "Lee", nor "On ann@lee.example"
            // of the address.
            !words.contains('@') && own.2.within(name, person)
        };
        !by_hand
            || match own {
                Some(own) => more(&read[own]),
                None => !(plain && words.contains('@')),
            }
    };
    let own = read.iter().filter(|one| counts(one));
    own.map(|(words, ..)| *words).collect()
}

/// Whether mdoc makes `label` itself.
fn token(label: &str) -> bool {
    (Category::ALL.iter()).any(|category| category.token() == label)
}

/// Whether a digit of any script stands at `at`: an alias never ends there.
fn digit(text: &str, at: usize) -> bool {
    text[at..]
        .chars()
        .next()
        .is_some_and(|c| c.is_numeric() && !crate::view::note_marker(c))
}
