//! What a scan found, made ready for the rules: conflicts between its
//! recognizers are settled, what no name can be is left out, and the short
//! forms of the people in the text are added.
use super::{
    Document, Find, Project,
    open::{Open, overlap},
    words::{Text, Words},
};
use crate::{
    Category, Detection, detected_span, exact_boundary, generated_alias, interval_conflict,
    person_forms_in, placed_initials, structure::Structure, syntax, values::whole_value, view,
};
use std::{
    collections::{BTreeMap, HashSet},
    ops::Range,
};

impl Project<'_> {
    /// The names in the text of `d` by what a scan of it `detected`, for
    /// [`Self::found`] or [`Self::scanned`]. None where a detection is of
    /// another text.
    pub fn finds(&self, d: &Document, detected: Vec<Detection>) -> Option<Vec<Find>> {
        let mut finds = settled(d, detected)?;
        let open = Open::of(&d.state);
        let placed = open.marks.iter().filter_map(|mark| {
            let person = self.names.is_person(mark.name()?);
            person.then(|| &open.text[mark.range.clone()])
        });
        let found = (finds.iter())
            .filter(|find| find.category == Category::Person)
            .map(|find| &d.state.text[find.range.start.offset..find.range.end.offset]);
        let mut people: Vec<&str> = placed.chain(found).collect();
        let mut met = HashSet::new();
        people.retain(|words| met.insert(*words));
        let mut forms = person_forms_in(&d.state.text, &people);
        forms.extend(placed_initials(&d.state.text, &people));
        let mut text = Text::of(&d.state.text, &[]);
        text.roles = &d.state.roles;
        for form in &mut forms {
            *form = text.without_next(form.clone());
        }
        let halves: Vec<bool> = (forms.iter())
            .map(|form| text.half_of(form).is_some())
            .collect();
        // Where the rules find a word of these people themselves.
        let mut words = Vec::new();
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
                && !(d.state.places.iter()).any(|place| overlap(&place.range, form))
        });
        let person =
            |form: Range<usize>| Find::new(form.start.into()..form.end.into(), Category::Person);
        finds.extend(forms.into_iter().map(person));
        finds.sort_by_key(|find| find.range.start);
        Some(finds)
    }
}

fn settled(d: &Document, mut detected: Vec<Detection>) -> Option<Vec<Find>> {
    let source = &d.state.text;
    let fits = |d: &Detection| {
        d.range.start < d.range.end && source.get(d.range.clone()).is_some() && d.score.is_finite()
    };
    if !detected.iter().all(fits) {
        return None;
    }
    // "- Ann Lee" as the model may read it: the item's marker is syntax.
    let markers = syntax::list_markers(source);
    for Detection { range, .. } in &mut detected {
        let next = markers.partition_point(|m| m.end <= range.start);
        if let Some(marker) = markers.get(next).filter(|m| m.start <= range.start) {
            let value = &source[marker.end.min(range.end)..range.end];
            range.start = range.end - value.trim_start_matches([' ', '\t']).len();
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
    let mut accepted = BTreeMap::new();
    let mut finds = Vec::new();
    // Part of a longer word, or digits of another number, is no find; but
    // its words may stand whole elsewhere: "C1" read in "C100".
    let whole = |range: &Range<usize>, category| {
        exact_boundary(source, range, &source[range.clone()])
            && (category != Category::CaseNumber || whole_value(source, range))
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
        let text = &source[one.range.clone()];
        if Category::ALL.iter().any(|c| c.token() == text)
            || generated_alias(text)
            || (d.state.places.iter()).any(|place| overlap(&place.range, &one.range))
        {
            continue;
        }
        if !detected_span(&structure, &markup, &one)
            || syntax::crosses_syntax(&protected, &markup, source, &one.range)
        {
            let Some(whole) = partly_formatted(&structure, &one) else {
                continue;
            };
            one.range = whole;
        }
        if interval_conflict(&accepted, &one.range) {
            continue;
        }
        accepted.insert(one.range.start, one.range.end);
        let range = one.range.start.into()..one.range.end.into();
        finds.push(Find::new(range, one.category));
    }
    Some(finds)
}

/// A name or an address with only some of its words in italics or bold,
/// "*Maya* Hart", with the marks that belong to it. What reads as two values
/// over a bold label stays out: numbers, dates and codes.
fn partly_formatted(structure: &Structure<'_>, one: &Detection) -> Option<Range<usize>> {
    let named = matches!(
        one.category,
        Category::Person | Category::Organization | Category::Address
    );
    let source = structure.source();
    if !named || !source[one.range.clone()].contains(['*', '_']) {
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
