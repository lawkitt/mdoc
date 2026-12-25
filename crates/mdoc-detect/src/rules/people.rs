//! People: bare initials after a role, titles, programmes' titles, person
//! documents ("Ostrand Decl."), pleading line numbers inside a name and a
//! Russian full name the model split.
use super::defined::definitions;
use super::shapes::bare;
use super::{Pack, Role, Span};
use mdoc_pii::{Category, Detection};
use regex::Regex;

impl Pack {
    /// The role that introduces bare initials at the end of `before`, a
    /// line's text up to them (#491): its start 5 in "Он и потерпевший "
    /// before "КЛМ". The longest role counts ("законный представитель"
    /// over "представитель"); none, `None`.
    pub(crate) fn initials_role(&self, before: &str) -> Option<Role> {
        self.initials_after
            .iter()
            .filter_map(|(regex, role)| {
                let start = regex.captures(before)?.name("role")?.start();
                Some(Role { start, ..*role })
            })
            .min_by_key(|role| role.start)
    }

    /// Whether the capitalized `word` comes off a name beside it: a title or
    /// a role ("Judge", "Истца"), a person document's word ("Decl"), a noun
    /// after a person's name ("Lab") or a company's legal form ("Ltd").
    fn off_a_name(&self, word: &str) -> bool {
        let lower = word.to_lowercase();
        let listed = |words: &[String]| words.contains(&lower);
        let role = |entry: &super::Never| {
            entry.person_role && entry.has(&lower) && !entry.surname(&lower, true)
        };
        let before = format!("{word} Hartley");
        self.legal_form(word)
            || self.never.iter().any(role)
            || self.spans.iter().any(|span| match span {
                Span::Fix(fix) => {
                    let titled = |prefix: &Regex| {
                        let rest = prefix
                            .captures(&before)
                            .and_then(|found| found.name("rest"));
                        rest.is_some_and(|rest| rest.start() == word.len() + 1)
                    };
                    listed(&fix.person_before)
                        || fix.category == Category::Person
                            && (listed(&fix.trim)
                                || listed(&fix.person_nouns)
                                || fix.trim_start.iter().any(titled))
                }
                Span::Pattern { .. } => false,
            })
    }

    /// The words of `source` that are no part of the name beside them, each
    /// once, in lower case. All of them are words of the pack's lists.
    pub(crate) fn role_words(&self, source: &str) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        let words = source.split(|c: char| !c.is_alphanumeric());
        let capital = words.filter(|word| word.starts_with(char::is_uppercase));
        (capital.filter(|word| seen.insert(*word)))
            .filter(|word| self.off_a_name(word))
            .map(str::to_lowercase)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// Whether `word`, in capitals, is never bare initials after a role
    /// (#491): an `initials_never` word («ЖКХ», «НЕ»), or a public body's
    /// word the `never` entries with `anywhere_in` list («МЧС», «ФМС»,
    /// «УФК»), which [`Self::never`] leaves to the spans holding them.
    pub(crate) fn initials_never(&self, word: &str) -> bool {
        let lower = word.to_lowercase();
        self.initials_never.iter().any(|never| never == word)
            || self
                .never
                .iter()
                .filter(|entry| !entry.anywhere_in.is_empty())
                .any(|entry| entry.has(&lower))
    }

    /// Whether `source` defines `word` as a company's short name: «ООО
    /// «Кедр Строй Сервис» (далее – КСС)». The company must end the clause
    /// right before the bracket, after its last comma: a legal form
    /// (`initials_companies`) last («Кедр ООО (далее – КСС)»), or a quoted
    /// name last that a legal form or the quote opens («ООО «Кедр»», «
    /// «Кедр»»). A person beside a company («Иванов, работник ООО
    /// «Ромашка» (далее – ИИИ)») defines no company's name (#491).
    pub(crate) fn defined_company(&self, source: &str, word: &str) -> bool {
        let form = |part: &str| self.initials_companies.iter().any(|f| f == part);
        definitions(source).iter().any(|definition| {
            let company = definition
                .subject
                .rsplit(',')
                .next()
                .unwrap_or_default()
                .trim();
            let mut words = company
                .split(|c: char| !c.is_alphanumeric())
                .filter(|word| !word.is_empty());
            let first = words.next();
            let last = words.next_back().or(first);
            definition.term == word
                && (last.is_some_and(form)
                    || company.ends_with(['»', '"', '”', '“'])
                        && (company.starts_with(['«', '"', '“', '„']) || first.is_some_and(form)))
        })
    }

    /// Whether `before`, a line's text up to bare initials, ends with a
    /// legal form (`initials_companies`), an opening quote and spaces
    /// aside: "АО " or "ООО «" before "БАВ" make the letters a company's
    /// (#491).
    pub(crate) fn initials_company(&self, before: &str) -> bool {
        let before = before.trim_end_matches(|c: char| c.is_whitespace() || "«\"„“*_".contains(c));
        self.initials_companies.iter().any(|form| {
            before.strip_suffix(form.as_str()).is_some_and(|rest| {
                !rest
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '-')
            })
        })
    }

    /// Lowercase words of the person spans in `detections` that name
    /// someone without context ("Dawn French", not "New York" or "Federal
    /// Election Commission"): a common word among them is that person's
    /// name wherever it stands alone ("French").
    pub(super) fn named_words(
        &self,
        view: &mdoc_pii::view::View,
        detections: &[Detection],
    ) -> std::collections::HashSet<String> {
        detections
            .iter()
            .filter(|d| d.category == Category::Person && !d.range.is_empty())
            .filter(|d| !self.determined_role(&view.text, view.view_range(d.range.clone())))
            .map(|d| &view.text[view.view_range(d.range.clone())])
            .filter(|text| self.identifying_named(text, Category::Person, &|_| false, false))
            .filter(|text| !self.programme_title(text, false))
            .flat_map(|text| {
                text.split_whitespace()
                    .map(|word| bare(word).to_lowercase())
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Whether a person span is a programme's title by an
    /// `unless_last_named` pattern ("CAFTA-DR Environmental Cooperation
    /// Program"), `titled` saying whether a title stands before it.
    pub(super) fn programme_title(&self, text: &str, titled: bool) -> bool {
        self.never
            .iter()
            .filter(|entry| entry.unless_last_named && !(titled && entry.unless_titled))
            .flat_map(|entry| &entry.patterns)
            .any(|pattern| pattern.is_match(text))
    }

    /// Whether `source` names the last word of the person span `text`: a
    /// person span has it beside a name (`named`), or a title stands
    /// before it as a whole word ("Ms Standard").
    pub(super) fn last_word_named(
        &self,
        source: &str,
        text: &str,
        named: &std::collections::HashSet<String>,
    ) -> bool {
        let Some(last) = text.split_whitespace().map(bare).next_back() else {
            return false;
        };
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '-');
        named.contains(&last.to_lowercase())
            || !last.is_empty()
                && source.match_indices(last).any(|(at, _)| {
                    !word(source[..at].chars().next_back())
                        && !word(source[at + last.len()..].chars().next())
                        && self.titled(source, at)
                })
    }

    /// Whether a person span's trim, taking `before` off its start, leaves
    /// `left`, a lone role (a `person_role` word) after another role or a
    /// role's modifier: "Magistrate Judge", "Chief Investigator" and
    /// "Deputy Director" are role phrases, no name to cut a title from
    /// (#382). A courtesy title before it is no role ("Mr Judge" is
    /// "Judge"), and a doubled word is a title and its surname ("Judge
    /// Judge" is "Judge").
    pub(super) fn role_left(&self, before: &str, left: &str) -> bool {
        let left = bare(left.trim()).to_lowercase();
        if left.is_empty() || left.contains(char::is_whitespace) {
            return false;
        }
        let role = |word: &str| {
            self.never
                .iter()
                .any(|entry| entry.anywhere_in.is_empty() && entry.has(word))
        };
        let courtesy = |word: &str| {
            self.spans.iter().any(|span| match span {
                Span::Fix(fix) => {
                    fix.category == Category::Person && fix.trim.iter().any(|t| t == word)
                }
                Span::Pattern { .. } => false,
            })
        };
        let words: Vec<String> = before
            .split_whitespace()
            .map(|word| bare(word).to_lowercase())
            .filter(|word| !word.is_empty())
            .collect();
        self.never
            .iter()
            .any(|entry| entry.person_role && entry.has(&left))
            && words.last().is_some_and(|last| *last != left)
            && words.iter().any(|word| role(word) && !courtesy(word))
    }

    /// Whether a person's title stands just before `at` in `source` ("Mr
    /// He", "Dr. General", "г-н Суд"): the person fixes' `trim` words.
    pub(super) fn titled(&self, source: &str, at: usize) -> bool {
        let before = source[..at].trim_end();
        let before = before.strip_suffix('.').unwrap_or(before);
        let word = before
            .rsplit(|c: char| !c.is_alphanumeric() && c != '-')
            .next()
            .unwrap_or_default()
            .to_lowercase();
        !word.is_empty()
            && self.spans.iter().any(|span| match span {
                Span::Fix(fix) => fix.category == Category::Person && fix.trim.contains(&word),
                Span::Pattern { .. } => false,
            })
    }

    /// An organization span ending in a `person_before` word ("Ostrand
    /// Decl.") becomes the person before it ("Ostrand") when a person's span
    /// holds each of that name's words: a declaration is a person's, never
    /// a company. The same suffix comes off an existing person's span in
    /// a document citation ("Ostrand Decl. ¶ 3", #499).
    pub(super) fn person_documents(&self, source: &str, detections: &mut [Detection]) {
        let words: Vec<&String> = self
            .spans
            .iter()
            .filter_map(|span| match span {
                Span::Fix(fix) => Some(&fix.person_before),
                Span::Pattern { .. } => None,
            })
            .flatten()
            .collect();
        if words.is_empty() {
            return;
        }
        let name_words = |text: &str| -> Vec<String> {
            text.split_whitespace()
                .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric() && c != '-'))
                .filter(|word| !word.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let people: Vec<Vec<String>> = detections
            .iter()
            .filter(|d| d.category == Category::Person)
            .map(|d| name_words(&source[d.range.clone()]))
            .collect();
        for detection in detections
            .iter_mut()
            .filter(|d| matches!(d.category, Category::Organization | Category::Person))
        {
            let text = source[detection.range.clone()].trim_end();
            let Some((name, last)) = text.rsplit_once(char::is_whitespace) else {
                continue;
            };
            let last = last.trim_end_matches('.').to_lowercase();
            let name = name.trim_end();
            let wanted = name_words(name);
            // An existing PERSON needs citation punctuation after the
            // abbreviated document word. A surname at a sentence end
            // ("Ivo Decl.") or without the dot stays as the model gave it.
            let after = &source[detection.range.end..];
            let citation_tail = if text.ends_with('.') {
                Some(after)
            } else {
                after.strip_prefix('.')
            }
            .is_some_and(|after| {
                let after = after.trim_start_matches([' ', '\t']);
                let after = after
                    .strip_prefix(',')
                    .unwrap_or(after)
                    .trim_start_matches([' ', '\t']);
                static PAGE_LINE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
                    Regex::new(r"^\d+:\d+(?:[-–](?:\d+:)?\d+)?(?:$|[\s),;.\]])")
                        .expect("constant page-line pinpoint pattern")
                });
                // "Ex. 1 to Penrow Decl." explicitly names a document;
                // punctuation plus another span's given name does not.
                static EXHIBIT: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
                    Regex::new(r"\bEx\.[\p{Zs}\t]+\d+[\p{Zs}\t]+to[\p{Zs}\t]+$")
                        .expect("constant exhibit document pattern")
                });
                static AT_PAGE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
                    // A clock time or a street address after "at"
                    // supplies no document pinpoint evidence.
                    Regex::new(r"^at[\p{Zs}\t]+\d+(?:[-–]\d+)?(?:[\p{Zs}\t]*$|[\p{Zs}\t]*[),;.\]])")
                        .expect("constant at-page pinpoint pattern")
                });
                after.starts_with('¶')
                    || PAGE_LINE.is_match(after)
                    || (after.is_empty() || after.starts_with([')', ';']))
                        && EXHIBIT.is_match(&source[..detection.range.start])
                    || AT_PAGE.is_match(after)
            });
            // "Ivo Affleck" corroborates "Ivo Aff", not an affidavit
            // label. Sharing only a given name proves no document label.
            let abbreviated_surname = people.iter().any(|person| {
                person.len() == wanted.len() + 1
                    && wanted
                        .iter()
                        .zip(person)
                        .all(|(a, b)| a.eq_ignore_ascii_case(b))
                    && person.last().is_some_and(|surname| {
                        surname.len() > last.len() && surname.to_lowercase().starts_with(&last)
                    })
            });
            if !words.iter().any(|word| **word == last)
                || wanted.is_empty()
                || abbreviated_surname
                || if detection.category == Category::Person {
                    !citation_tail
                } else {
                    !people
                        .iter()
                        .any(|person| wanted.iter().all(|word| person.contains(word)))
                }
            {
                continue;
            }
            let at = detection.range.start + (text.len() - text.trim_start().len());
            let name = name.trim_start();
            detection.range = at..at + name.len();
            detection.category = Category::Person;
        }
    }
}

/// The most bytes between two pleading line numbers in a row: a line of
/// text (a pleading's line holds some 70 characters) and some markup.
const LINE_NUMBER_GAP: usize = 200;

/// The fewest pleading line numbers in a row (1, 2, 3, …, each within
/// [`LINE_NUMBER_GAP`] of the one before) that make them a pleading's.
const LINE_NUMBER_RUN: usize = 10;

/// The pleading line numbers in `source`: court pleadings number each
/// line from 1 to 28, and an import keeps the numbers inline ("3
/// Plaintiff DESMOND 4 ARKWRIGHT alleges 5 …"). A number of one or two
/// digits from 1 to 28, alone between spaces or line ends, is one where
/// it stands in a run of at least [`LINE_NUMBER_RUN`] numbers counting up
/// by one, each close to the one before; other numbers may sit between
/// them ("§ 3"). A lone number between two names ("Smith 2 Jones") is in
/// no such run.
pub(super) fn line_numbers(source: &str) -> Vec<std::ops::Range<usize>> {
    static NUMBER: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"\d+").expect("constant number pattern"));
    let tokens: Vec<(std::ops::Range<usize>, u8)> = NUMBER
        .find_iter(source)
        .filter(|found| {
            source[..found.start()]
                .chars()
                .next_back()
                .is_none_or(char::is_whitespace)
                && source[found.end()..]
                    .chars()
                    .next()
                    .is_none_or(char::is_whitespace)
        })
        .filter_map(|found| {
            let value: u8 = found.as_str().parse().ok()?;
            (found.len() <= 2 && (1..=28).contains(&value)).then(|| (found.range(), value))
        })
        .collect();
    // The longest run ending at each number, and starting at it.
    let near = |earlier: usize, later: usize| {
        tokens[earlier].1 + 1 == tokens[later].1
            && tokens[later].0.start - tokens[earlier].0.end <= LINE_NUMBER_GAP
    };
    let mut back = vec![1; tokens.len()];
    for later in 0..tokens.len() {
        for earlier in (0..later).rev() {
            if tokens[later].0.start - tokens[earlier].0.end > LINE_NUMBER_GAP {
                break;
            }
            if near(earlier, later) {
                back[later] = back[later].max(back[earlier] + 1);
            }
        }
    }
    let mut forward = vec![1; tokens.len()];
    for earlier in (0..tokens.len()).rev() {
        for later in earlier + 1..tokens.len() {
            if tokens[later].0.start - tokens[earlier].0.end > LINE_NUMBER_GAP {
                break;
            }
            if near(earlier, later) {
                forward[earlier] = forward[earlier].max(forward[later] + 1);
            }
        }
    }
    tokens
        .into_iter()
        .enumerate()
        .filter(|(i, _)| back[*i] + forward[*i] > LINE_NUMBER_RUN)
        .map(|(_, (range, _))| range)
        .collect()
}

/// A pleading's line number at an organization span's edge is no part of
/// the name: the model's "ICL 14" on a numbered pleading is "ICL" (guide
/// rule 2, #502). Only a number of the pleading's run ([`line_numbers`])
/// comes off, so "Studio 54" keeps its number.
pub(super) fn company_line_numbers(source: &str, detections: &mut [Detection]) {
    let mut numbers: Option<Vec<std::ops::Range<usize>>> = None;
    let mut numbered = |at: usize| {
        numbers
            .get_or_insert_with(|| line_numbers(source))
            .iter()
            .any(|number| number.start == at)
    };
    let blank = |c: char| c == ' ' || c == '\t';
    for detection in detections
        .iter_mut()
        .filter(|d| d.category == Category::Organization)
    {
        let text = &source[detection.range.clone()];
        let name = text.trim_end_matches(|c: char| c.is_ascii_digit());
        let digits = text.len() - name.len();
        let rest = name.trim_end_matches(blank);
        if (1..=2).contains(&digits)
            && rest.len() < name.len()
            && !rest.is_empty()
            && numbered(detection.range.start + name.len())
        {
            detection.range.end = detection.range.start + rest.len();
        }
        let text = &source[detection.range.clone()];
        let after = text.trim_start_matches(|c: char| c.is_ascii_digit());
        let digits = text.len() - after.len();
        let rest = after.trim_start_matches(blank);
        if (1..=2).contains(&digits)
            && rest.len() < after.len()
            && !rest.is_empty()
            && numbered(detection.range.start)
        {
            detection.range.start = detection.range.end - rest.len();
        }
    }
}

impl Pack {
    /// An organization span that opens with a `person_after` phrase is the
    /// person named after it: the model's "Estate of Desmond Arkwright" is
    /// "Desmond Arkwright", the phrase outside (guide rules 1 and 2, #502).
    /// A named trust or estate with no person's name stays a company's: the
    /// rest must be one to four capitalized words or initials of a person's
    /// shape, with no legal form ("Estate of Harrow Holdings Ltd" stays).
    pub(super) fn person_estates(&self, source: &str, detections: &mut [Detection]) {
        let phrases: Vec<Vec<&str>> = self
            .spans
            .iter()
            .filter_map(|span| match span {
                Span::Fix(fix) if fix.category == Category::Organization => Some(&fix.person_after),
                _ => None,
            })
            .flatten()
            .map(|phrase| phrase.split(' ').collect())
            .collect();
        if phrases.is_empty() {
            return;
        }
        for detection in detections
            .iter_mut()
            .filter(|d| d.category == Category::Organization)
        {
            let text = &source[detection.range.clone()];
            let words: Vec<(usize, &str)> = text
                .split_whitespace()
                .map(|word| (word.as_ptr() as usize - text.as_ptr() as usize, word))
                .collect();
            let lower: Vec<String> = words.iter().map(|(_, w)| w.to_lowercase()).collect();
            let skip = usize::from(lower.first().is_some_and(|word| word == "the"));
            let Some(at) = phrases.iter().find_map(|phrase| {
                let end = skip + phrase.len();
                (lower.len() > end && lower[skip..end].iter().zip(phrase).all(|(w, p)| w == p))
                    .then_some(end)
            }) else {
                continue;
            };
            let name_word = |word: &str| {
                word.starts_with(char::is_uppercase)
                    && word
                        .chars()
                        .all(|c| c.is_alphabetic() || matches!(c, '.' | '-' | '\'' | '’'))
            };
            let rest = &text[words[at].0..];
            if words.len() - at > 4
                || !words[at..].iter().all(|(_, word)| name_word(word))
                || self.legal_form(rest)
                || !self.shaped_named(rest, Category::Person, &|_| false)
            {
                continue;
            }
            detection.range.start += words[at].0;
            detection.category = Category::Person;
        }
    }

    /// Two person spans with only a pleading line number between them on
    /// one line are one name the line's end cut: the model's "DESMOND" and
    /// "ARKWRIGHT" in "Plaintiff DESMOND 4 ARKWRIGHT alleges" are "DESMOND
    /// 4 ARKWRIGHT", the number inside (the fixture guide's annotators keep
    /// it so, #382). Only in a pleading ([`line_numbers`]), and only where
    /// the number splits a name: the part before it is one word, and
    /// neither part is a role or title alone ("Defendant 4 Holloway" keeps
    /// the role out, to be dropped). A roster's entries are whole names,
    /// each between two numbers ("1 Ivo 2 Edda 3 …"): a part right after
    /// or right before another line number joins nothing, so a name
    /// opening its line ("3 DESMOND 4 ARKWRIGHT") stays two spans. Nor
    /// does a part with another person span right beside it on its far
    /// side: a whole name's word, as in a roster read word by word ("Ivo
    /// Ashgrove 2 Edda Brannock"); a role's span there is none ("Plaintiff
    /// DESMOND 4 ARKWRIGHT"). Across a line's end the parts stay apart:
    /// the review takes no wrapped name with prose after its last line.
    pub(super) fn join_line_numbers(&self, source: &str, detections: &mut Vec<Detection>) {
        let mut people: Vec<usize> = (0..detections.len())
            .filter(|&i| detections[i].category == Category::Person)
            .collect();
        if people.len() < 2 {
            return;
        }
        people.sort_by_key(|&i| detections[i].range.start);
        let blank = |text: &str| !text.is_empty() && text.chars().all(|c| c == ' ' || c == '\t');
        // A role, title or determiner alone, by any `never` entry.
        let role = |text: &str| {
            let word = bare(text.trim()).to_lowercase();
            !word.contains(char::is_whitespace)
                && self
                    .never
                    .iter()
                    .any(|entry| entry.anywhere_in.is_empty() && entry.has(&word))
        };
        let mut numbers: Option<Vec<std::ops::Range<usize>>> = None;
        let mut number_at = |at: usize| {
            numbers
                .get_or_insert_with(|| line_numbers(source))
                .iter()
                .any(|number| number.start == at)
        };
        let mut gone = vec![false; detections.len()];
        // A part with another person span beside it on its far side, only
        // spaces between, is a whole name's first or last word: "Ashgrove"
        // of "1 Ivo Ashgrove 2 Edda Brannock", a roster the model read word
        // by word, joins nothing. A role there is no name's word but a span
        // the checks after the fixes drop ("Plaintiff DESMOND 4 ARKWRIGHT").
        let beside = |neighbour: &std::ops::Range<usize>, from: usize, to: usize| {
            from < to && blank(&source[from..to]) && !role(&source[neighbour.clone()])
        };
        let mut first_at = 0;
        for at in 1..people.len() {
            let (first, next) = (people[first_at], people[at]);
            let (left, right) = (
                detections[first].range.clone(),
                detections[next].range.clone(),
            );
            let between = source.get(left.end..right.start).unwrap_or_default();
            let digits = between.trim_matches([' ', '\t']);
            let lead = between.len() - between.trim_start_matches([' ', '\t']).len();
            let before = source[..left.start].trim_end_matches([' ', '\t']);
            // A line number right before the left part opens a roster entry.
            let trailing =
                before.len() - before.trim_end_matches(|c: char| c.is_ascii_digit()).len();
            let number_before =
                before.len() < left.start && trailing > 0 && number_at(before.len() - trailing);
            let after = &source[right.end..];
            let follow = after.len() - after.trim_start_matches([' ', '\t']).len();
            let joins = left.end < right.start
                && (1..=2).contains(&digits.len())
                && digits.bytes().all(|b| b.is_ascii_digit())
                && blank(&between[..lead])
                && blank(&between[lead + digits.len()..])
                && !source[left.clone()].trim().contains(char::is_whitespace)
                && !role(&source[left.clone()])
                && !role(&source[right.clone()])
                && number_at(left.end + lead)
                && !number_before
                && !(follow > 0 && number_at(right.end + follow))
                && !first_at
                    .checked_sub(1)
                    .map(|k| &detections[people[k]].range)
                    .is_some_and(|neighbour| beside(neighbour, neighbour.end, left.start))
                && !people
                    .get(at + 1)
                    .map(|&k| &detections[k].range)
                    .is_some_and(|neighbour| beside(neighbour, right.end, neighbour.start));
            if joins {
                detections[first].range.end = right.end;
                gone[next] = true;
            } else {
                first_at = at;
            }
        }
        let mut index = 0;
        detections.retain(|_| {
            index += 1;
            !gone[index - 1]
        });
    }

    /// Two person spans with only spaces between them on one line are one
    /// Russian full name the model split (#362, run 4): its "Ракитина" and
    /// "Олеся Викторовна" in "Ракитина Олеся Викторовна" under a «ФИО»
    /// heading, in a table cell or a signature line, are one span, and so
    /// are "Олеся Викторовна" and "Ракитина" in the reverse order. One part
    /// is one capitalised word (a surname in -вич too: "Рабинович"), the
    /// other a given name and a patronymic ([`patronymic`]), in any case
    /// form ("Ракитиной Олесе Викторовне"); neither is a role alone, and
    /// the surname's gender is the patronymic's ("Петрова Роман
    /// Абрамович" stays apart, [`genders_differ`]). A line's end, a comma or
    /// a table cell's "|" between them joins nothing. Where the surname
    /// may be another name's the parts stay apart, so two full names are
    /// never joined: a one-word part with an open person span (not yet a
    /// full name) right beside it on its far side ("Олеся Викторовна
    /// Ракитина Иван Петрович"), and a given name with a patronymic between
    /// two one-word spans ("Петров Иван Иванович Сидоров"), unless the
    /// second opens the next full name ("Ракитина Олеся Викторовна Иванов
    /// Пётр Петрович" is two names).
    pub(super) fn join_full_names(&self, source: &str, detections: &mut Vec<Detection>) {
        let mut people: Vec<usize> = (0..detections.len())
            .filter(|&i| detections[i].category == Category::Person)
            .collect();
        if people.len() < 2 {
            return;
        }
        people.sort_by_key(|&i| detections[i].range.start);
        let blank = |text: &str| !text.is_empty() && text.chars().all(|c| c == ' ' || c == '\t');
        let role = |word: &str| {
            let word = word.to_lowercase();
            self.never
                .iter()
                .any(|entry| entry.anywhere_in.is_empty() && entry.has(&word))
        };
        let capitalised = |word: &str| {
            word.chars().next().is_some_and(char::is_uppercase)
                && word.chars().count() >= 2
                && word.chars().all(|c| c.is_alphabetic() || c == '-')
        };
        let surname = |text: &str| capitalised(text) && !role(text);
        // The patronymic, lowercase, of a given name with a patronymic.
        let given_patronymic = |text: &str| -> Option<String> {
            let words: Vec<&str> = text.split([' ', '\t']).filter(|w| !w.is_empty()).collect();
            match words.as_slice() {
                [given, father]
                    if capitalised(given)
                        && capitalised(father)
                        && !role(given)
                        && patronymic(&father.to_lowercase()) =>
                {
                    Some(father.to_lowercase())
                }
                _ => None,
            }
        };
        let words = |text: &str| text.split_whitespace().count();
        let mut gone = vec![false; detections.len()];
        let mut merged = vec![false; detections.len()];
        for at in 1..people.len() {
            let (first, next) = (people[at - 1], people[at]);
            if gone[first] {
                continue;
            }
            let (left, right) = (
                detections[first].range.clone(),
                detections[next].range.clone(),
            );
            if left.end >= right.start || !blank(&source[left.end..right.start]) {
                continue;
            }
            let text = |k: usize| &source[detections[k].range.clone()];
            // The live person span right before the left part, only spaces
            // between: open if no merged or full name yet.
            let before = people[..at - 1]
                .iter()
                .rev()
                .copied()
                .find(|&k| !gone[k])
                .filter(|&k| {
                    let other = &detections[k].range;
                    other.end <= left.start && blank(&source[other.end..left.start])
                });
            let open_before = before.is_some_and(|k| !merged[k] && words(text(k)) < 3);
            let one_word_before = before.is_some_and(|k| !merged[k] && surname(text(k)));
            // The person span `k` if it starts right after `from`, only
            // spaces between.
            let beside = |from: usize, k: Option<&usize>| {
                k.copied().filter(|&k| {
                    let other = &detections[k].range;
                    from <= other.start && blank(&source[from..other.start])
                })
            };
            let after = beside(right.end, people.get(at + 1));
            let open_after = after.is_some_and(|k| words(text(k)) < 3);
            // A one-word span after that opens no full name of its own may
            // be the given name's surname, as the left part may.
            let orphan_after = after.is_some_and(|k| {
                surname(text(k))
                    && beside(detections[k].range.end, people.get(at + 2))
                        .is_none_or(|n| given_patronymic(text(n)).is_none())
            });
            let (left_text, right_text) = (text(first), text(next));
            let joins = match (given_patronymic(left_text), given_patronymic(right_text)) {
                (None, Some(father)) => {
                    surname(left_text)
                        && !genders_differ(left_text, &father)
                        && !open_before
                        && !orphan_after
                }
                (Some(father), None) => {
                    surname(right_text)
                        && !genders_differ(right_text, &father)
                        && !open_after
                        && !one_word_before
                }
                _ => false,
            };
            if joins {
                detections[first].range.end = right.end;
                gone[next] = true;
                merged[first] = true;
            }
        }
        let mut index = 0;
        detections.retain(|_| {
            index += 1;
            !gone[index - 1]
        });
    }
}

/// Whether `surname` and a lowercase `patronymic`, both in the nominative,
/// are of different genders: a woman's surname in -ова, -ева, -ина, -ая
/// with a man's patronymic ("Петрова Роман Абрамович"), or a man's in -ов,
/// -ев, -ин, -ий with a woman's ("Петров Анна Ивановна"). Other case forms
/// prove nothing ("Петрова Ивана Ивановича" is a man's genitive).
fn genders_differ(surname: &str, patronymic: &str) -> bool {
    let surname = surname.to_lowercase();
    let ends = |word: &str, endings: &[&str]| endings.iter().any(|ending| word.ends_with(ending));
    let man = ends(patronymic, &["вич", "ьич", "мич", "кич"]);
    let woman = ends(patronymic, &["вна", "ична"]);
    man && ends(&surname, &["ова", "ева", "ёва", "ина", "ына", "ая", "яя"])
        || woman && ends(&surname, &["ов", "ев", "ёв", "ин", "ын", "ий", "ый", "ой"])
}

/// Whether lowercase `word` is a Russian patronymic in any case form: a
/// man's in -вич, -ьич, -мич or -кич ("викторович", "ильича", "кузьмичом",
/// "лукичу"), a woman's in -вна or -ична ("викторовне", "ильиничной",
/// "кузьминичну").
fn patronymic(word: &str) -> bool {
    let ending = |stems: &[&str], endings: &[&str]| {
        stems.iter().any(|stem| {
            endings.iter().any(|ending| {
                word.strip_suffix(ending)
                    .and_then(|rest| rest.strip_suffix(stem))
                    .is_some_and(|rest| rest.chars().count() >= 2)
            })
        })
    };
    ending(
        &["вич", "ьич", "мич", "кич"],
        &["", "а", "у", "ем", "ом", "е"],
    ) || ending(&["вн", "ичн"], &["а", "ы", "е", "у", "ой", "ою"])
}
