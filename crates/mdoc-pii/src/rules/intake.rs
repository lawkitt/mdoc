//! What a scan found, made ready for the rules: conflicts between its
//! recognizers are settled, what no name can be is left out, and the short
//! forms of the people in the text are added.
use super::{
    Document, Find, Project,
    firm::{around, has_form, only_form, whole, without_forms},
    open::{Mark, Open, cuts_alias, named, overlap},
    words::{Breaks, ByPlace, HYPHENS, Text, Words, only_roles, rejoined, widened},
};
use crate::{
    Category, Detection, Recognizer, detected_span,
    full_names::{is_particle, opens},
    generated_alias, interval_conflict, person_forms_in, placed_initials,
    structure::Structure,
    syntax,
    values::{amount, joined},
    view, whole_beside,
    wordings::own_aliases,
};
use std::{
    borrow::Cow,
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet, HashSet},
    ops::Range,
    rc::Rc,
};
use unicode_normalization::char::is_combining_mark;

impl Project<'_> {
    /// The names in the text of `d` by what a scan of it `detected`, for
    /// [`Self::found`] or [`Self::scanned`]. None where a detection is of
    /// another text.
    pub fn finds(&self, d: &Document, detected: Vec<Detection>) -> Option<Vec<Find>> {
        let open = Open::of(&d.state);
        // A name that was replaced is no part of a number: "7316209/SMITH".
        let mut nameless = open.text.clone();
        for mark in &open.marks {
            let category = mark.name().and_then(|name| self.names.category(name));
            // Who a forgotten one's alias was is not known any more.
            if mark.is_gone() || category.is_some_and(named) {
                nameless.replace_range(mark.range.clone(), &"*".repeat(mark.range.len()));
            }
        }
        without_words(&mut nameless);
        // What the user listed is just that.
        let listed = detected
            .iter()
            .filter(|one| one.recognizer == Recognizer::UserList);
        let listed: Vec<_> = listed.map(|one| one.range.clone()).collect();
        let read = detected
            .iter()
            .filter(|one| one.category == Category::Person);
        let read: Vec<_> = read.map(|one| one.range.clone()).collect();
        let mut finds = settled(d, detected, &open.text, &nameless)?;
        let own = own_aliases(&d.state.text);
        let aliases = || d.state.places.iter().map(|place| &place.range).chain(&own);
        let cuts: Vec<usize> = aliases().flat_map(|at| [at.start, at.end]).collect();
        let mut text = Text::of(&d.state.text, &cuts);
        text.roles = &d.state.roles;
        let shown = |find: &Find| find.range.start.offset..find.range.end.offset;
        finds.retain_mut(|find| {
            let name = match find.category {
                Category::Person => text.no_name_aside(&shown(find)),
                _ => return true,
            };
            if let Some(name) = &name {
                find.range = name.start.into()..name.end.into();
            }
            name.is_some()
        });
        // Words that were left stop a name in them only if they are its own, or
        // all that it would grow to, or if it would hold them once corrected:
        // of others, nothing was said.
        let marks = ByPlace::of(open.marks.iter().map(|mark| &mark.range));
        let split = open.wide.iter().filter(|wide| wide.said_in.is_some());
        let split: Vec<_> = split.map(|wide| &wide.range).collect();
        let split_by = ByPlace::of(split.iter().copied());
        // So do corrected ones beside it that wait.
        let fixed = open.finds.iter().filter(|find| find.corrected);
        let fixed: Vec<_> = fixed.map(|find| &find.range).collect();
        let stopped = |own: &Range<usize>, wide: &Range<usize>| {
            let [own, wide] =
                [own, wide].map(|at| d.state.real(at.start.into())..d.state.real(at.end.into()));
            let words = |at: &Range<usize>| Words::of(&open.text[at.clone()]);
            let all = |at: &Range<usize>| words(at).same(&words(&wide));
            let stops = |mark: &Mark| {
                let inside = wide.start <= mark.range.start && mark.range.end <= wide.end;
                !mark.is_rest()
                    && !(mark.leaves(&own)
                        && !(mark.corrected() && inside)
                        && words(&mark.range).len() > words(&own).len()
                        && !all(&mark.range))
            };
            let (near, around) = (marks.touched(&wide), split_by.touched(&wide));
            near.iter().any(|at| stops(&open.marks[*at]))
                || around.iter().any(|at| all(split[*at]))
                || (fixed.iter()).any(|find| overlap(find, &wide) && !overlap(find, &own))
        };
        // The model may read a first name and miss the surname, or a surname
        // with it and miss the patronymic.
        let found: Vec<_> = finds.iter().map(shown).collect();
        for find in (finds.iter_mut()).filter(|find| find.category == Category::Person) {
            let at = shown(find);
            let wide = (text.with_surname(&at)).unwrap_or_else(|| text.with_patronymic(&at));
            if wide == at {
                continue;
            }
            let other = |one: &Range<usize>| overlap(one, &wide) && *one != at;
            if !found.iter().any(other)
                && !aliases().any(|alias| overlap(alias, &wide))
                && !stopped(&at, &wide)
            {
                find.range = wide.start.into()..wide.end.into();
            }
        }
        let is_firm = |find: &&Find| {
            find.category == Category::Organization && has_form(&d.state.text[shown(find)])
        };
        let read_firms: Vec<_> = finds.iter().filter(is_firm).map(shown).collect();
        // "Row" found in "Elm Row" is no person where the scan read "Elm Row
        // Ltd" as a firm, but where "Elm Row" is a person's whole name, too.
        let named_as = |find: &Find| {
            let words = Words::named(&d.state.text[shown(find)], Some(find.category));
            (Rc::new(words), find.category)
        };
        let seen = OnceCell::new();
        let seen = || seen.get_or_init(|| self.seen(&d.id, &open));
        let person = |mark: &Mark| mark.name().is_some_and(|n| self.names.is_person(n));
        let nobody = read.is_empty() && !open.marks.iter().any(person);
        let bare: Vec<Range<usize>> = match nobody || read_firms.is_empty() {
            false => {
                let people = finds
                    .iter()
                    .filter(|find| find.category == Category::Person);
                let names = people.chain(finds.iter().filter(is_firm)).map(named_as);
                let mut met = HashSet::new();
                (without_forms(&names.collect::<Vec<_>>()).iter())
                    .filter(|(_, bare)| met.insert(bare.written.clone()))
                    .flat_map(|(_, bare)| text.occurrences(bare, false))
                    .collect()
            }
            _ => Vec::new(),
        };
        let (by_bare, by_firm) = (ByPlace::of(bare.iter()), ByPlace::of(read_firms.iter()));
        let firm_of = |own: &Range<usize>| {
            let mut near = by_bare.touched(own).into_iter().map(|at| &bare[at]);
            let whole = near.find(|at| {
                own != *at
                    && at.start <= own.start
                    && own.end <= at.end
                    && by_firm.touched(at).is_empty()
            });
            let person = |at: &Range<usize>| {
                let words = &d.state.text[at.clone()];
                seen().is_person(&Words::named(words, Some(Category::Organization)))
            };
            whole.filter(|at| {
                !aliases().any(|alias| overlap(alias, at)) && !stopped(own, at) && !person(at)
            })
        };
        let mut firms = read_firms.clone();
        for find in (finds.iter_mut()).filter(|find| find.category == Category::Person) {
            if let Some(at) = firm_of(&shown(find)) {
                find.range = at.start.into()..at.end.into();
                find.category = Category::Organization;
                firms.push(at.clone());
            }
        }
        let placed = open.marks.iter().filter_map(|mark| {
            let person = self.names.is_person(mark.name()?);
            person.then(|| &open.text[mark.range.clone()])
        });
        let found = (finds.iter())
            .filter(|find| find.category == Category::Person)
            .map(|find| &d.state.text[find.range.start.offset..find.range.end.offset]);
        // "Ann Lee", read in "Ann Lee Ltd", is a person elsewhere.
        let by_place = ByPlace::of(firms.iter());
        let in_firm = |at: &&Range<usize>| {
            let mut near = by_place.touched(at).into_iter().map(|firm| &firms[firm]);
            near.any(|firm| firm.start <= at.start && at.end <= firm.end && firm != *at)
        };
        let in_firms = read.iter().filter(in_firm);
        let in_firms: BTreeSet<&str> = in_firms.map(|at| &d.state.text[at.clone()]).collect();
        // They are looked for only beside the firms: a letter may have many.
        let mut beside = Cow::Borrowed(&d.state.text[..]);
        for firm in firms.iter().filter(|_| !in_firms.is_empty()) {
            let marks = ";".repeat(firm.len());
            beside.to_mut().replace_range(firm.clone(), &marks);
        }
        let mut people: Vec<&str> = placed.chain(found).chain(in_firms.clone()).collect();
        let mut met = HashSet::new();
        people.retain(|words| met.insert(*words));
        // "Le" of "Le Bihan" is nobody.
        let particle = |words: &&str| people.iter().any(|name| opens(words, name));
        let particles: Vec<&str> = people.iter().copied().filter(particle).collect();
        people.retain(|words| !particles.contains(words));
        finds.retain(|find| {
            let words = &d.state.text[find.range.start.offset..find.range.end.offset];
            find.category != Category::Person || !particles.contains(&words)
        });
        let mut forms = person_forms_in(&beside, &people);
        forms.extend(placed_initials(&beside, &people));
        // So is "Lee" of "Lee Ltd".
        let letter = |c: char| c.is_alphabetic() || HYPHENS.contains(&c);
        let alone = |words: &&str| words.chars().count() > 2 && words.chars().all(letter);
        // Where the rules find a word of these people themselves.
        let mut words = Vec::new();
        for word in in_firms.into_iter().filter(alone) {
            let word = Words::named(word, Some(Category::Person));
            let found = text.occurrences(&word, true);
            // Of a "Daniel Lee", too, where another document has a "Lee".
            if found.iter().any(|at| text.half_of(at).is_some()) && seen().says(&word) {
                words.extend(found.iter().cloned());
            }
            forms.extend(found);
        }
        for form in &mut forms {
            *form = text.without_next(form.clone());
        }
        let halves: Vec<bool> = (forms.iter())
            .map(|form| text.half_of(form).is_some())
            .collect();
        if halves.contains(&true) {
            let alone =
                (people.iter()).flat_map(|name| Words::named(name, Some(Category::Person)).alone());
            words.extend(alone.flat_map(|word| text.occurrences(&word, true)));
        }
        let mut halves = halves.into_iter();
        forms.retain(|form| {
            let half = halves.next() == Some(true);
            let inside = |at: &Range<usize>| at.start <= form.start && form.end <= at.end;
            let found = |find: &Find| inside(&(find.range.start.offset..find.range.end.offset));
            // "Гусев" of a "Пётр Гусев" is no find: beside "Анна Гусева" the
            // rules ask about his whole name.
            !finds.iter().any(found)
                && !(half && words.contains(form))
                && !aliases().any(|alias| overlap(alias, form))
        });
        // "Smith-" with "Jones" in the next line is all of that name, also where
        // the user has decided about one of the two since.
        let wide: Vec<_> = (d.state.wide.iter().map(|wide| d.state.shown(&wide.range))).collect();
        let split = |at: &Range<usize>| {
            (wide.iter()).any(|wide| wide.start <= at.start && at.end <= wide.end)
        };
        let left = d.state.left.iter().map(|left| &left.range);
        let left = left.filter(|at| !split(at));
        let mut cuts = cuts.clone();
        cuts.extend(left.flat_map(|at| [at.start, at.end]));
        let breaks = Breaks::new();
        let person = |form: Range<usize>| {
            let form = widened(&d.state.text, form, &cuts, &breaks);
            let (at, category) = match firm_of(&form) {
                Some(firm) => (firm, Category::Organization),
                None => (&form, Category::Person),
            };
            Find::new(at.start.into()..at.end.into(), category)
        };
        finds.extend(forms.into_iter().map(person));
        // With its legal form beside it, a name is a firm's: "Lee Ltd".
        let found: Vec<_> = finds.iter().map(shown).collect();
        let mut firms = Vec::new();
        for find in &finds {
            // "Smith" of "Smith-Jones" is found as all of it.
            let at = widened(&d.state.text, shown(find), &cuts, &breaks);
            let person = match find.category {
                Category::Person => true,
                Category::Organization => false,
                _ => continue,
            };
            let whole = |word| whole(&text, &d.state.text, &found, word);
            let wide = around(&d.state.text, &at, person, whole);
            let Some(wide) = wide.filter(|_| !listed.contains(&at)) else {
                continue;
            };
            let has = |a: &Range<usize>, b: &Range<usize>| a.start <= b.start && b.end <= a.end;
            let other =
                |one: &Range<usize>| overlap(one, &wide) && !has(&wide, one) && !has(one, &wide);
            if !found.iter().any(other)
                && !aliases().any(|alias| overlap(alias, &wide))
                && !stopped(&at, &wide)
                && text.takes_alias(&wide).is_ok()
            {
                firms.push(Find::new(
                    wide.start.into()..wide.end.into(),
                    Category::Organization,
                ));
            }
        }
        // Beside it, as the name is one elsewhere, too.
        finds.extend(firms);
        finds.sort_by_key(|find| find.range.start);
        Some(finds)
    }
}

/// Stars for the words of `text` that are no part of a number beside them:
/// "Case No:7316209" and "7316209/Bob", but not "2-cv-7316209".
fn without_words(text: &mut String) {
    let mut words = Vec::new();
    for run in text.split(|c: char| !c.is_alphanumeric()) {
        let start = run.as_ptr() as usize - text.as_ptr() as usize;
        let end = start + run.len();
        let word = run.chars().count() > 1
            && run.chars().all(char::is_alphabetic)
            && run.contains(char::is_lowercase);
        let mark = |c: char| "-/.:_\\@".contains(c);
        let digit = |c: char| c.is_ascii_digit();
        let inside = (text[..start].strip_suffix(mark)).is_some_and(|t| t.ends_with(digit))
            && (text[end..].strip_prefix(mark)).is_some_and(|t| t.starts_with(digit));
        if word && !inside {
            words.push(start..end);
        }
    }
    for word in words {
        text.replace_range(word.clone(), &"*".repeat(word.len()));
    }
}

fn settled(
    d: &Document,
    mut detected: Vec<Detection>,
    real: &str,
    nameless: &str,
) -> Option<Vec<Find>> {
    let source = &d.state.text;
    let fits = |d: &Detection| {
        d.range.start < d.range.end && source.get(d.range.clone()).is_some() && d.score.is_finite()
    };
    if !detected.iter().all(fits) {
        return None;
    }
    // "Ltd" of "Martin Brandt Ltd" is no firm, but where the user listed it;
    // "Ип" may be a person.
    detected.retain(|one| {
        one.category != Category::Organization
            || one.recognizer == Recognizer::UserList
            || !only_form(&source[one.range.clone()])
    });
    // "- Ann Lee" as the model may read it: the item's marker is syntax.
    let markers = syntax::list_markers(source);
    for Detection { range, .. } in &mut detected {
        let next = markers.partition_point(|m| m.end <= range.start);
        if let Some(marker) = markers.get(next).filter(|m| m.start <= range.start) {
            let value = &source[marker.end.min(range.end)..range.end];
            range.start = range.end - value.trim_start_matches([' ', '\t']).len();
        }
    }
    let mut over_lines = Vec::new();
    let mut detected: Vec<_> = (detected.into_iter())
        .flat_map(|one| {
            let whole = one.range.clone();
            let lines = by_line(d, &markers, one);
            over_lines.extend((lines.len() > 1).then_some(whole));
            lines
        })
        .collect();
    // What another find leaves of a find over lines is asked about, too.
    let over_lines = |at: &Range<usize>| {
        source[at.clone()].contains('\n') || over_lines.iter().any(|whole| overlap(whole, at))
    };
    // "31-2999/Bob" beside "Bob Hart" would leave the "Hart".
    let people = |one: &&Detection| {
        matches!(one.category, Category::Person | Category::Organization)
            && source[one.range.clone()].starts_with(char::is_alphabetic)
    };
    let names = detected.iter().filter(people).map(|one| one.range.clone());
    let names: Vec<_> = names.collect();
    let numbers = (detected.iter_mut()).filter(|one| one.category == Category::CaseNumber);
    for Detection { range, .. } in numbers {
        let over = |name: &&Range<usize>| range.contains(&name.start) && range.end < name.end;
        if let Some(name) = names.iter().find(over) {
            let number =
                source[range.start..name.start].trim_end_matches(|c: char| !c.is_alphanumeric());
            if number.contains(char::is_numeric) {
                range.end = range.start + number.len();
            }
        }
    }
    // What a rule found whole wins, then what the model is surest of.
    detected.sort_by(|a, b| {
        (b.recognizer.rule().cmp(&a.recognizer.rule()))
            .then_with(|| b.score.total_cmp(&a.score))
            .then(b.range.len().cmp(&a.range.len()))
            .then(a.range.start.cmp(&b.range.start))
    });
    let protected = syntax::protected_syntax(source);
    let markup = view::inline_markup(source);
    let structure = Structure::new(source);
    for one in &mut detected {
        one.range = structure.inside_emphasis(one.range.clone());
    }
    detected.retain(|d| !d.range.is_empty());
    let mut places: Vec<_> = (d.state.places.iter())
        .map(|place| place.range.clone())
        .collect();
    let mut own = own_aliases(source);
    own.retain(|alias| !places.contains(alias));
    let over = |range: &Range<usize>| places.iter().any(|place| overlap(place, range));
    // An alias ends a word on both sides, in a find or beside it. What stands
    // there reads as beside the words it took: ".lee@example.org" after "ann"
    // is no address.
    let edge = |at: usize| (places.iter()).any(|place| place.start <= at && at <= place.end);
    // Whether `range` is no half of a value: of what was `found`, only where an
    // alias was cut off, but a case number on both sides, and in no amount.
    let alone = |range: &Range<usize>, found: &Range<usize>, category| {
        let case = category == Category::CaseNumber;
        // ".lee@example.org" after a replaced "ann" is no address.
        let near = match category {
            Category::Email | Category::Url => real,
            _ => nameless,
        };
        let [start, end] = [range.start, range.end].map(|at| d.state.real(at.into()));
        let from = if edge(range.start) || !case && range.start == found.start {
            start
        } else {
            0
        };
        let to = if edge(range.end) || !case && range.end == found.end {
            end
        } else {
            real.len()
        };
        let at = start - from..end - from;
        !joined(&near[from..to], &at) && !(case && amount(&real[from..to], &at))
    };
    let mut accepted = BTreeMap::new();
    let (mut finds, mut cut) = (Vec::new(), Vec::new());
    // Part of a longer word, or digits of another number, is no find; but
    // its words may stand whole elsewhere: "C1" read in "C100".
    let whole = |range: &Range<usize>, category| {
        let ended = (edge(range.start), edge(range.end));
        whole_beside(source, range, &source[range.clone()], ended)
            && (category != Category::CaseNumber || over(range) || alone(range, range, category))
    };
    let detected = detected.into_iter().flat_map(|one| {
        if whole(&one.range, one.category) {
            return vec![one];
        }
        (source.match_indices(&source[one.range.clone()]))
            .map(|(at, text)| at..at + text.len())
            .filter(|range| whole(range, one.category))
            .map(|range| Detection {
                range,
                ..one.clone()
            })
            .collect()
    });
    for mut one in detected {
        // An alias is never part of a find. Half a number would be asked about
        // in every other document.
        let own = own
            .iter()
            .filter(|at| cuts_alias(at, &one.range, one.category));
        let own: Vec<_> = own.cloned().collect();
        if over(&one.range) || !own.is_empty() {
            let rest = beside(source, &one, &[&places[..], &own].concat());
            let named = named(one.category);
            if complete(&source[rest.clone()], one.category, &d.state.roles)
                && (named || alone(&rest, &one.range, one.category))
            {
                one.range = rest;
            } else if named {
                cut.push(one);
                continue;
            } else {
                continue;
            }
        }
        let text = &source[one.range.clone()];
        if Category::ALL.iter().any(|c| c.token() == text) || generated_alias(text) {
            continue;
        }
        if !detected_span(&structure, &markup, &one)
            || syntax::crosses_syntax(&protected, &markup, source, &one.range)
        {
            let Some(whole) = partly_formatted(&structure, &one) else {
                cut.push(one);
                continue;
            };
            one.range = whole;
        }
        if interval_conflict(&accepted, &one.range) {
            // "Peter" of "Peter Aldous\nPellam Holdings Ltd" hides no company.
            if named(one.category) && over_lines(&one.range) {
                cut.push(one);
            }
            continue;
        }
        accepted.insert(one.range.start, one.range.end);
        let range = one.range.start.into()..one.range.end.into();
        finds.push(Find::new(range, one.category));
    }
    // "**Tenant: Ann** Lee": one alias can't take the place of "Ann Lee", nor
    // of an "Ann PERSON_1".
    cut.retain(|one| one.range.len() <= 1024);
    places.extend(own);
    let text = (!cut.is_empty()).then(|| {
        let cuts: Vec<_> = places.iter().flat_map(|at| [at.start, at.end]).collect();
        Text::of(source, &cuts)
    });
    for (one, text) in cut.iter().zip(text.iter().cycle()) {
        // "Ann Lee\nBob Hart" as one name would be one person. The ">" of a
        // quoted mail is no word.
        let words = source[one.range.clone()].split_whitespace();
        let words = words.filter(|word| word.contains(char::is_alphanumeric));
        let people = one.category == Category::Person && words.count() > 3;
        let by_line = people || interval_conflict(&accepted, &one.range);
        let mut taken = places.clone();
        if named(one.category) && over_lines(&one.range) {
            taken.extend(accepted.iter().map(|(start, end)| *start..*end));
        }
        // Over a line end only where no text follows.
        let mut parts = text.parts(&one.range, &taken, |range| {
            !by_line || view::wrapped_value(source, range, false)
        });
        if !named(one.category) {
            // Half a number would be asked about in every other document.
            if parts.len() > 1 || has_label(source, one) {
                continue;
            }
        } else if parts != [one.range.clone()] {
            // "agreed" of "**Hart agreed** to" is no part of a name, nor is
            // the "12" of "12 PERSON_1", the "A" of "**Lee, J.** A." or the
            // "Ltd" of "- Pellam\n- Ltd".
            let names = parts.iter().flat_map(|part| text.cut_off(part, &[]));
            let names: Vec<_> = names.collect();
            parts = if names.is_empty() { parts } else { names };
            parts.retain(|part| {
                let part = &source[part.clone()];
                let mut letters = part.split(|c: char| !c.is_alphabetic());
                letters.any(|run| run.chars().count() > 1)
                    && !only_roles(part, &d.state.roles)
                    && !(one.category == Category::Organization && only_form(part))
            });
        }
        for part in parts {
            if !interval_conflict(&accepted, &part) {
                accepted.insert(part.start, part.end);
                finds.push(Find::new(part.start.into()..part.end.into(), one.category));
            }
        }
    }
    finds.sort_by_key(|find| find.range.start);
    Some(finds)
}

/// The lines of what fills whole ones, as a signature has them: "Jonas Weil\n
/// Halvard Roofing Ltd". None of one line, or of one with other words beside it.
/// One that ends in a hyphen right after a letter or a digit is one with the
/// next: "Ann Smith-\nJones", "AB-\n12".
fn whole_lines(source: &str, markers: &[Range<usize>], all: &Range<usize>) -> Vec<Range<usize>> {
    let Range { start, end } = *all;
    let breaks = |at: usize| match &source[at..] {
        rest if rest.starts_with('\n') => Some(1),
        rest => view::line_break_tag(rest),
    };
    let found = source[start..end].char_indices();
    let mut ends: Vec<_> = found
        .filter_map(|(at, _)| Some((start + at, start + at + breaks(start + at)?)))
        .collect();
    if ends.is_empty() {
        return Vec::new();
    }
    ends.push((end, end));
    // A cell of a table ends like a line, and none goes over one.
    let mut rows = view::tables(source).into_iter().flat_map(|table| {
        let rows = std::iter::once(table.header).chain(table.rows);
        rows.map(|(at, row)| at..at + row.len())
    });
    let cell = !source[start..end].contains('\n') && rows.any(|row| row.contains(&start));
    let edge = |c: char| c == '\n' || cell && c == '|';
    let first = source[..start].rfind(edge).map_or(0, |at| at + 1);
    let tags = source[first..start].char_indices();
    let mut tag = tags.filter_map(|(at, _)| Some(first + at + breaks(first + at)?));
    let first = tag.next_back().unwrap_or(first);
    let mut rest = source[end..].char_indices();
    let last = rest.find(|(at, c)| edge(*c) || breaks(end + at).is_some());
    let last = last.map_or(source.len(), |(at, _)| end + at);
    let said = |at: Range<usize>| source[at].contains(char::is_alphanumeric);
    // Where the text of the line that starts at `at` begins.
    let text = |at: usize| {
        let marker = markers.partition_point(|marker| marker.start < at);
        let marker = markers.get(marker).filter(|m| !said(at..m.start));
        marker.map_or(at, |marker| marker.end)
    };
    if said(text(first).min(start)..start) || said(end..last) {
        return Vec::new();
    }
    let part = |c: char| c.is_alphanumeric() || is_combining_mark(c);
    let (mut lines, mut at) = (Vec::<Range<usize>>::new(), start);
    for (to, next) in ends {
        let from = if at == start { at } else { text(at).min(to) };
        let item = from > at;
        let line = source[from..to].trim_start_matches(|c: char| c.is_whitespace() || c == '>');
        let from = to - line.len();
        let mut line = line.trim_end_matches([' ', '\t', '\r', ',', ';', '\\']);
        // Where the find stops at a hyphen, its last name goes on without it.
        if to == end || line.ends_with(" -") {
            line = line.trim_end_matches(['-', ' ']);
        }
        at = next;
        let to = from + line.len();
        let goes_on = |last: &&mut Range<usize>| {
            let hyphen = source[(**last).clone()].strip_suffix('-');
            !item
                && hyphen.is_some_and(|last| last.ends_with(part))
                && line.starts_with(char::is_alphanumeric)
        };
        match lines.last_mut().filter(goes_on) {
            Some(last) => last.end = to,
            None => lines.push(from..to),
        }
    }
    lines.retain(|line| said(line.clone()));
    lines
}

/// A person or a firm that fills whole lines, line by line. Each must be a firm
/// with its form or read like a person's name: "Ashmoor & Brindle NHS\n
/// Services Ltd" is one. From a line that begins with a number on, the rest is
/// one address.
fn by_line(d: &Document, markers: &[Range<usize>], one: Detection) -> Vec<Detection> {
    let source = &d.state.text;
    if !matches!(one.category, Category::Person | Category::Organization)
        || one.recognizer == Recognizer::UserList
    {
        return vec![one];
    }
    let mut lines = whole_lines(source, markers, &one.range);
    // One that is replaced already says nothing.
    lines.retain(|line| !d.state.places.iter().any(|place| place.range == *line));
    let number = |line: &Range<usize>| source[line.clone()].starts_with(char::is_numeric);
    let names = lines
        .iter()
        .skip(1)
        .position(number)
        .map_or(lines.len(), |at| at + 1);
    let name = |line: &Range<usize>| {
        let line = &source[line.clone()];
        has_form(line) || reads_like_a_person(&rejoined(line, None))
    };
    if lines.len() < 2 || !lines[..names].iter().all(name) {
        return vec![one];
    }
    let of = |(range, category): (Range<usize>, Category)| Detection {
        range,
        // An address that a scan found itself comes first.
        score: if category == Category::Address {
            0.
        } else {
            one.score
        },
        category,
        ..one.clone()
    };
    kinds(source, lines, one.range.end, one.category)
        .into_iter()
        .map(of)
        .collect()
}

/// The `lines` of a name of this `category` that ends at `end`, each with its
/// own: one with a form is a firm, and another one beside it a person. From a
/// later line that begins with a number on, the rest is one address.
fn kinds(
    source: &str,
    lines: Vec<Range<usize>>,
    end: usize,
    category: Category,
) -> Vec<(Range<usize>, Category)> {
    let form = |line: &Range<usize>| has_form(&source[line.clone()]);
    let firm = category == Category::Organization && lines.iter().any(form);
    let mut all = Vec::new();
    for line in lines {
        let number = source[line.clone()].starts_with(char::is_numeric);
        if number && !all.is_empty() {
            all.push((line.start..end, Category::Address));
            break;
        }
        let kind = match (number, form(&line), firm) {
            (true, ..) => Category::Address,
            (_, true, _) => Category::Organization,
            (_, _, true) => Category::Person,
            _ => category,
        };
        all.push((line, kind));
    }
    all
}

/// The lines of `all`, that is no name of this `category`, which may be names
/// of their own: with a capital, and no title or legal form alone. None where
/// only one is left without those.
pub(super) fn lines_of_no_name(
    source: &str,
    all: &Range<usize>,
    category: Category,
) -> Vec<(Range<usize>, Category)> {
    if !matches!(category, Category::Person | Category::Organization) {
        return Vec::new();
    }
    // "Prof. Dr.\nAnna Schmidt" is one name with its titles.
    let aside = |line: &str| only_form(line) || Words::of(line).nobody();
    let mut lines = whole_lines(source, &syntax::list_markers(source), all);
    lines.retain(|line| !aside(&source[line.clone()]));
    if lines.len() < 2 {
        return Vec::new();
    }
    let mut lines = kinds(source, lines, all.end, category);
    lines.retain(|(line, _)| {
        let mut words = source[line.clone()].split(|c: char| !c.is_alphanumeric());
        words.any(|word| word.starts_with(char::is_uppercase))
    });
    lines
}

/// Whether `line` may be a person's whole name: two to four words with a
/// capital, and no abbreviation in it, "Brindle NHS".
fn reads_like_a_person(line: &str) -> bool {
    let words = line.split(|c: char| c.is_whitespace() || c == '.');
    let words: Vec<&str> = (words.map(|word| word.trim_matches(|c: char| !c.is_alphanumeric())))
        .filter(|word| !word.is_empty())
        .collect();
    let small = |word: &&str| word.contains(char::is_lowercase);
    let names = words.iter().filter(|word| !is_particle(word));
    (2..=4).contains(&names.clone().count())
        && names
            .clone()
            .all(|word| word.starts_with(char::is_uppercase))
        && !line.contains('&')
        && !only_form(line)
        && !Words::of(line).nobody()
        && !line.ends_with('-')
        && !(words
            .iter()
            .any(|word| word.chars().count() > 1 && !small(word))
            && words.iter().any(small))
}

/// `one` without the aliases of `places` at its start and its end, nor what
/// parts them from the rest. Empty where one stands between two words of it,
/// but for a value that says itself what it is: "ann.lee@example.org" of
/// "CPERSON_2ann.lee@example.org".
fn beside(source: &str, one: &Detection, places: &[Range<usize>]) -> Range<usize> {
    let found = &one.range;
    let mut rest = found.clone();
    for place in places.iter().filter(|place| overlap(place, found)) {
        let after = place.end.max(rest.start)..rest.end;
        let before = rest.start..place.start.min(rest.end);
        let word = |at: &Range<usize>| {
            let text = source.get(at.clone()).unwrap_or_default();
            text.contains(char::is_alphanumeric)
        };
        rest = match (word(&before), word(&after)) {
            (true, true) => {
                let whole = |at: &Range<usize>| {
                    let text = source.get(at.clone()).unwrap_or_default();
                    sure_shape(one.category) && complete(text, one.category, &[])
                };
                match [before, after]
                    .into_iter()
                    .filter(whole)
                    .max_by_key(Range::len)
                {
                    Some(value) => value,
                    None => return found.start..found.start,
                }
            }
            (true, false) => before,
            _ => after,
        };
    }
    let text = source.get(rest.clone()).unwrap_or_default();
    // "+44" keeps its sign, and "_roman@…" its first mark.
    let email = one.category == Category::Email;
    let own = |c: char| c == '+' || email && matches!(c, '_' | '\\');
    let part = |c: char| !c.is_alphanumeric() && !own(c);
    let start = rest.end - text.trim_start_matches(part).len();
    let text = source[start..rest.end].trim_end_matches(|c: char| !c.is_alphanumeric());
    start..start + text.len()
}

/// Whether a value of `category` shows by itself what it is, whatever stands
/// beside it.
fn sure_shape(category: Category) -> bool {
    use Category::*;
    matches!(category, Email | Phone | Bank | Identity | Tax)
}

/// Whether `text` is a value of `category` by itself, and no half of one: a
/// name is more than initials and roles.
fn complete(text: &str, category: Category, roles: &[String]) -> bool {
    let digits = text.chars().filter(|c| c.is_numeric()).count();
    match category {
        _ if named(category) => {
            let mut letters = text.split(|c: char| !c.is_alphabetic());
            letters.any(|run| run.chars().count() > 1) && !only_roles(text, roles)
        }
        Category::Email => (text.split_once('@'))
            .is_some_and(|(name, host)| !name.is_empty() && host.contains('.')),
        Category::Url => text.contains('.'),
        Category::Phone | Category::Identity | Category::Tax | Category::Bank => digits > 4,
        _ => digits > 0,
    }
}

/// Whether a word without a digit stands in a number: "**BIC**" between two.
fn has_label(source: &str, one: &Detection) -> bool {
    let mut words = source[one.range.clone()].split(|c: char| !c.is_alphanumeric());
    !matches!(one.category, Category::Email | Category::Url)
        && words.any(|word| !word.is_empty() && !word.contains(char::is_numeric))
}

/// A name or an address with only some of its words in italics or bold,
/// "*Maya* Hart", with the marks that belong to it. What reads as two values
/// over a bold label stays out: numbers, dates and codes.
fn partly_formatted(structure: &Structure<'_>, one: &Detection) -> Option<Range<usize>> {
    let source = structure.source();
    if !named(one.category) || !source[one.range.clone()].contains(['*', '_']) {
        return None;
    }
    let whole = structure.around(one.range.clone());
    let added = [whole.start..one.range.start, one.range.end..whole.end];
    let marks = |c| c == '*' || c == '_';
    let words = &source[whole.clone()];
    (added.into_iter().all(|at| source[at].chars().all(marks))
        && words.len() <= 1024
        && !words.contains(['[', ']', '`', '|', '<', '>', '\n', '\r'])
        && syntax::whole_formatting(structure, whole.clone()))
    .then_some(whole)
}
