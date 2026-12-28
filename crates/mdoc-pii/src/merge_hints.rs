//! Merge hints: two identities that very likely name the same
//! subject. A hint is shown, never applied; nothing links without a click.
use super::{
    Category,
    full_names::{cyrillic, name_words, split_full_name, surname_forms},
    name_forms::{Form, People, parse_form},
    rules::case_forms,
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Arc, LazyLock},
};

static SPELLING_SEPARATORS: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"[\p{P}\s]+").expect("punctuation and whitespace"));

/// One identity as hints see it. Slice order is identity order: of two
/// equally full wordings, the later identity shows the hint.
#[derive(Clone, Debug)]
pub struct HintIdentity {
    pub id: u64,
    pub category: Category,
    /// Original wordings, the primary wording first.
    pub wordings: Vec<Arc<str>>,
}

/// Why two identities look like one subject.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// A short or inflected form, first name + patronymic or a surname with
    /// every initial matching, with exactly one candidate full name.
    ShortForm,
    /// A full name in a case that may also be another person's own name:
    /// "Олега Титова" beside "Олег Титов", "Sabine Müllers" beside "Sabine
    /// Müller".
    CaseForm,
    /// Wordings that differ only in case, whitespace or punctuation.
    Spelling,
    /// The same Russian name words in another order.
    Reversed,
    /// An OCR or typing slip: one edit apart, both names 6+ characters.
    NearDuplicate,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MergeHint {
    /// The shorter (or later) identity, or the case form, under which the
    /// hint shows.
    pub from: u64,
    /// The fuller identity or the basic form, which keeps its alias and
    /// primary wording.
    pub into: u64,
    /// The primary wording of `into`, or its basic form: "Looks like …".
    pub wording: Arc<str>,
    pub signal: Signal,
}

struct Found {
    from: usize,
    into: usize,
    wording: Arc<str>,
    signal: Signal,
}

/// Two identities, the earlier first.
type Pair = (usize, usize);
type Wording<'a> = (usize, &'a Arc<str>);
type SpellingGroups<'a> = HashMap<(Category, String), Vec<Wording<'a>>>;
type OrderGroups<'a> = HashMap<Vec<String>, Vec<(usize, &'a Arc<str>, Vec<String>)>>;

/// Every hint between `identities`, at most one per pair (the strongest
/// signal), ordered by the identity that shows it.
pub fn merge_hints(identities: &[HintIdentity]) -> Vec<MergeHint> {
    let (mut found, cases) = case_hints(identities);
    let mut record = |from: (usize, &Arc<str>), into: (usize, &Arc<str>), signal| {
        if from.0 != into.0 {
            let key = (from.0.min(into.0), from.0.max(into.0));
            let (from, into) = orient(identities, from.0, into.0);
            found.entry(key).or_insert_with(|| Found {
                from,
                into,
                wording: identities[into].wordings[0].clone(),
                signal,
            });
        }
    };
    let all = || {
        identities.iter().enumerate().flat_map(|(i, identity)| {
            identity
                .wordings
                .iter()
                .map(move |w| (i, identity.category, w))
        })
    };
    let wordings =
        || all().filter(|(_, category, w)| *category != Category::Person || !has_initials(w));

    // Short and inflected forms: the people each surname form may stand for.
    // A name with initials ("Петров И.И.") is a candidate, never a target.
    struct Candidate<'a> {
        owner: usize,
        full: Option<&'a Arc<str>>,
    }
    let mut forms: HashMap<String, Vec<Candidate>> = HashMap::new();
    let mut given = HashSet::new();
    for (i, category, wording) in all() {
        if category != Category::Person {
            continue;
        }
        let (surnames, full) = if has_initials(wording) {
            let words = name_words(wording);
            (words.into_iter().filter(|w| !initial(w)).collect(), None)
        } else if let Some((surname, names)) = split_full_name(wording) {
            given.extend(names);
            (vec![surname], Some(wording))
        } else {
            continue;
        };
        for surname in surnames {
            for form in surname_forms(&surname) {
                forms
                    .entry(form)
                    .or_default()
                    .push(Candidate { owner: i, full });
            }
        }
    }
    forms.retain(|form, _| !given.contains(form));
    // One-word forms that relatives share; not slips of each other either.
    let mut shared = HashSet::new();
    for (i, category, wording) in wordings() {
        let words = name_words(wording);
        if category != Category::Person || words.len() != 1 {
            continue;
        }
        let Some(candidates) = forms.get(&words[0]) else {
            continue;
        };
        // Relatives sharing a surname give two candidates: no hint. A form
        // of the identity's own full name is linked already.
        let owners: HashSet<usize> = candidates.iter().map(|c| c.owner).collect();
        if owners.len() > 1 {
            shared.insert(wording);
        } else if !owners.contains(&i)
            && let Some(full) = candidates.iter().find_map(|c| c.full)
        {
            record((i, wording), (candidates[0].owner, full), Signal::ShortForm);
        }
    }

    // First name + patronymic, or a surname with every initial matching,
    // with one candidate full name.
    let people = People::new(
        all()
            .filter(|(_, category, _)| *category == Category::Person)
            .map(|(i, _, w)| (i as u64, w.as_ref())),
    );
    for (i, category, wording) in all() {
        if category != Category::Person {
            continue;
        }
        let Some(form @ (Form::Patronymic { .. } | Form::Initials { .. })) = parse_form(wording)
        else {
            continue;
        };
        if let Some(into) = people.candidates(&form).target.map(|t| t as usize)
            && into != i
            && let Some(full) = identities[into]
                .wordings
                .iter()
                .find(|w| split_full_name(w).is_some())
        {
            record((i, wording), (into, full), Signal::ShortForm);
        }
    }

    // Case, whitespace and punctuation, in any category.
    let mut spellings = SpellingGroups::new();
    for (i, category, wording) in wordings() {
        let key = spelling_key(wording, category);
        if !key.is_empty() {
            spellings
                .entry((category, key))
                .or_default()
                .push((i, wording));
        }
    }
    for group in spellings.values() {
        for (n, a) in group.iter().enumerate() {
            // Identical wordings in two identities were split on purpose.
            for b in group[n + 1..].iter().filter(|b| b.1 != a.1) {
                record(*a, *b, Signal::Spelling);
            }
        }
    }

    // Russian names in reversed order: "Павлова Марина" / "Марина Павлова".
    let mut orders = OrderGroups::new();
    for (i, category, wording) in wordings() {
        let words = name_words(wording);
        if category == Category::Person
            && (2..=3).contains(&words.len())
            && words
                .iter()
                .all(|w| cyrillic(w) && w.chars().filter(|c| c.is_alphabetic()).count() > 1)
        {
            let mut key = words.clone();
            key.sort_unstable();
            orders.entry(key).or_default().push((i, wording, words));
        }
    }
    for group in orders.values() {
        for (n, a) in group.iter().enumerate() {
            for b in group[n + 1..].iter().filter(|b| b.2 != a.2) {
                record((a.0, a.1), (b.0, b.1), Signal::Reversed);
            }
        }
    }

    // Near-duplicates: wordings one deletion apart share a key, so only
    // those are compared.
    let mut deletions = SpellingGroups::new();
    for (i, category, wording) in wordings() {
        let chars: Vec<char> = wording.to_lowercase().chars().collect();
        if wording.chars().count() < 6 || shared.contains(wording) {
            continue;
        }
        for skip in 0..=chars.len() {
            let key = chars
                .iter()
                .enumerate()
                .filter(|(k, _)| *k != skip)
                .map(|(_, c)| c)
                .collect();
            deletions
                .entry((category, key))
                .or_default()
                .push((i, wording));
        }
    }
    let mut compared = HashSet::new();
    for group in deletions.values() {
        for (n, a) in group.iter().enumerate() {
            for b in &group[n + 1..] {
                if a.0 != b.0
                    && !cases.contains(&(a.0.min(b.0), a.0.max(b.0)))
                    && compared.insert((a.0, a.1.clone(), b.0, b.1.clone()))
                    && near_duplicate(a.1, b.1, identities[a.0].category)
                {
                    record(*a, *b, Signal::NearDuplicate);
                }
            }
        }
    }

    let mut hints: Vec<_> = found.into_values().collect();
    hints.sort_by_key(|f| (f.from, f.into));
    hints
        .into_iter()
        .map(|f| MergeHint {
            from: identities[f.from].id,
            into: identities[f.into].id,
            wording: f.wording,
            signal: f.signal,
        })
        .collect()
}

/// Full names that are a case form of one other name, by the pair of
/// identities; a form of two people's names gets none. And every pair where
/// one is a case form of the other, or both of a third: no slips.
fn case_hints(identities: &[HintIdentity]) -> (HashMap<Pair, Found>, HashSet<Pair>) {
    let full: Vec<Wording> = (identities.iter().enumerate())
        .filter(|(_, identity)| identity.category == Category::Person)
        .flat_map(|(i, identity)| identity.wordings.iter().map(move |w| (i, w)))
        .filter(|(_, wording)| !has_initials(wording))
        .collect();
    let names: Vec<&str> = full.iter().map(|(_, wording)| wording.as_ref()).collect();
    // Of each form, the names it is a case of.
    let mut forms: BTreeMap<usize, Vec<(usize, bool)>> = BTreeMap::new();
    let mut of: HashMap<usize, Vec<usize>> = HashMap::new();
    for (form, name, two) in case_forms(&names) {
        forms.entry(form).or_default().push((name, two));
        of.entry(name).or_insert_with(|| vec![name]).push(form);
    }
    let pair = |a: usize, b: usize| (a.min(b), a.max(b));
    let mut cases = HashSet::new();
    for one in of.values() {
        for a in one {
            cases.extend(one.iter().map(|b| pair(full[*a].0, full[*b].0)));
        }
    }
    let mut found = HashMap::new();
    for (form, of) in &forms {
        // "Ивану Петрову" fits "Ивана Петрова" too, herself a form of "Иван
        // Петров": he is the one meant.
        let (basic, others): (Vec<_>, Vec<_>) = of
            .iter()
            .copied()
            .partition(|(name, _)| !forms.contains_key(name));
        // A form that only he has was joined to him, and separated since.
        let apart = !others.is_empty() || of.iter().any(|(_, two)| *two);
        let mut basic = basic.into_iter().map(|(name, _)| full[name]);
        let from = full[*form].0;
        if apart
            && let Some((into, wording)) = basic.next()
            && into != from
            && basic.all(|(other, _)| other == into)
        {
            found.entry(pair(from, into)).or_insert_with(|| Found {
                from,
                into,
                wording: wording.clone(),
                signal: Signal::CaseForm,
            });
        }
    }
    (found, cases)
}

/// (shorter, fuller): compare whole identities, not the variants providing
/// the signal. Equal primary lengths keep the earlier identity.
fn orient(identities: &[HintIdentity], a: usize, b: usize) -> (usize, usize) {
    let length = |i: usize| identities[i].wordings[0].chars().count();
    let (la, lb) = (length(a), length(b));
    if la > lb || (la == lb && a < b) {
        (b, a)
    } else {
        (a, b)
    }
}

/// Wordings equal up to case, whitespace and punctuation share this key.
/// Between two digits a separator still counts ("1.11.2020" is not
/// "11.1.2020"), except in phone, bank, tax and ID numbers, whose digits are
/// grouped freely.
fn spelling_key(wording: &str, category: Category) -> String {
    let regroup = matches!(
        category,
        Category::Phone | Category::Bank | Category::Tax | Category::Identity
    );
    let mut key = String::with_capacity(wording.len());
    let mut last = 0;
    for separator in SPELLING_SEPARATORS.find_iter(wording) {
        key.push_str(&wording[last..separator.start()]);
        let digit = |c: Option<char>| c.is_some_and(|c| c.is_numeric());
        if !regroup
            && digit(wording[..separator.start()].chars().next_back())
            && digit(wording[separator.end()..].chars().next())
        {
            key.push(' ');
        }
        last = separator.end();
    }
    key.push_str(&wording[last..]);
    key.to_lowercase()
}

fn initial(word: &str) -> bool {
    word.chars().filter(|c| c.is_alphabetic()).count() == 1
        || (word.contains('.') && word.split('.').any(|part| part.chars().count() == 1))
}

fn has_initials(wording: &str) -> bool {
    name_words(wording).iter().any(|word| initial(word))
}

/// One edit apart inside one word, both wordings 6+ characters. Initials,
/// numbers, titles ("Mr" / "Ms Bennett") and a feminine surname ending
/// ("Петров" / "Петрова", relatives as often as not) are not slips.
fn near_duplicate(a: &str, b: &str, category: Category) -> bool {
    if a.chars().count() < 6 || b.chars().count() < 6 {
        return false;
    }
    let words = |s: &str| -> Vec<String> {
        if category == Category::Person {
            name_words(s)
        } else {
            s.split_whitespace().map(str::to_lowercase).collect()
        }
    };
    let (wa, wb) = (words(a), words(b));
    if wa.len() != wb.len() {
        return false;
    }
    let mut differing = wa.iter().zip(&wb).filter(|(x, y)| x != y);
    let (Some((x, y)), None) = (differing.next(), differing.next()) else {
        return false;
    };
    let letters = |w: &str| w.chars().filter(|c| c.is_alphabetic()).count();
    let numeric = |w: &str| w.chars().any(char::is_numeric);
    let feminine = |short: &str, long: &str| {
        long.strip_suffix(['а', 'a'])
            .is_some_and(|stem| stem == short)
    };
    letters(x) >= 2
        && letters(y) >= 2
        && !(numeric(x) && numeric(y))
        && !(category == Category::Person && (feminine(x, y) || feminine(y, x)))
        && one_edit(x, y)
}

/// Exactly one insertion, deletion or substitution apart.
fn one_edit(a: &str, b: &str) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (short, long) = if a.len() <= b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    if long.len() - short.len() > 1 {
        return false;
    }
    let prefix = short.iter().zip(long).take_while(|(x, y)| x == y).count();
    if short.len() == long.len() {
        prefix < short.len() && short[prefix + 1..] == long[prefix + 1..]
    } else {
        short[prefix..] == long[prefix + 1..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identities(list: &[(Category, &[&str])]) -> Vec<HintIdentity> {
        list.iter()
            .enumerate()
            .map(|(i, (category, wordings))| HintIdentity {
                id: i as u64 + 1,
                category: *category,
                wordings: wordings.iter().map(|w| Arc::from(*w)).collect(),
            })
            .collect()
    }
    fn people(names: &[&str]) -> Vec<HintIdentity> {
        let list: Vec<(Category, &[&str])> = names
            .iter()
            .map(|n| (Category::Person, std::slice::from_ref(n)))
            .collect();
        identities(&list)
    }
    /// (from, into, signal) of every hint.
    fn hints(list: &[HintIdentity]) -> Vec<(u64, u64, Signal)> {
        merge_hints(list)
            .into_iter()
            .map(|h| (h.from, h.into, h.signal))
            .collect()
    }

    #[test]
    fn a_short_form_with_one_full_name_hints_at_it() {
        let list = people(&["Maya Bennett", "Ms Bennett"]);
        let all = merge_hints(&list);
        assert_eq!(all.len(), 1);
        let hint = &all[0];
        assert_eq!((hint.from, hint.into), (2, 1));
        assert_eq!(hint.signal, Signal::ShortForm);
        assert_eq!(hint.wording.as_ref(), "Maya Bennett");
        // Russian inflected forms, the full name in either order.
        assert_eq!(
            hints(&people(&["Павлова Марина Сергеевна", "Павловой"])),
            [(2, 1, Signal::ShortForm)]
        );
        assert_eq!(
            hints(&people(&["Рамана", "Иван Раман"])),
            [(1, 2, Signal::ShortForm)],
            "the shorter identity shows the hint, even when it came first"
        );
    }

    #[test]
    fn a_case_form_that_may_be_another_name_hints_at_the_basic_form() {
        let hint = |from, into| (from, into, Signal::CaseForm);
        let all = merge_hints(&people(&["Олега Титова", "Олег Титов"]));
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].from, all[0].into), (1, 2));
        assert_eq!(all[0].wording.as_ref(), "Олег Титов");
        for (names, wanted) in [
            (&["Олег Титов", "Олега Титова"][..], &[hint(2, 1)][..]),
            (&["Александр Петров", "Александра Петрова"], &[hint(2, 1)]),
            (&["Титова Олега", "Олег Титов"], &[hint(1, 2)]),
            // Three forms of one man.
            (
                &["Ивану Петрову", "Ивана Петрова", "Иван Петров"],
                &[hint(1, 3), hint(2, 3)],
            ),
            (
                &[
                    "Коваленко Александр",
                    "Коваленко Александра",
                    "Коваленко Александру",
                ],
                &[hint(2, 1), hint(3, 1)],
            ),
            // With a Latin T.
            (&["Олег Титов", "Олега Tитова"], &[hint(2, 1)]),
            // With an "s", which another surname may have too.
            (&["Sabine Müllers", "Sabine Müller"], &[hint(1, 2)]),
            (&["Daniel Robert", "Daniel Roberts"], &[hint(2, 1)]),
            // Two people have the basic form.
            (
                &["Коваленко Игорь", "Коваленко Игорь", "Коваленко Игоря"],
                &[],
            ),
            (&["Иван Петров", "Иван Петров", "Ивана Петрова"], &[]),
            // No basic form, or another number of words.
            (&["Ивана Петрова", "Ивану Петрову"], &[]),
            (&["Иван Сергеевич Петров", "Ивана Петрова"], &[]),
            // Such a form joins by itself: the user separated it.
            (&["Иван Петров", "Ивану Петрову"], &[]),
        ] {
            assert_eq!(hints(&people(names)), wanted, "{names:?}");
        }
        // One combined already: the other form still hints, and nothing else.
        let list = identities(&[
            (Category::Person, &["Ивана Петрова", "Иван Петров"]),
            (Category::Person, &["Ивану Петрову"]),
        ]);
        assert_eq!(hints(&list), [hint(2, 1)]);
        assert_eq!(merge_hints(&list)[0].wording.as_ref(), "Иван Петров");
        let list = identities(&[
            (Category::Person, &["Иван Петров", "ИВАН ПЕТРОВ"]),
            (Category::Person, &["Ивану Петрову"]),
        ]);
        assert!(hints(&list).is_empty(), "separated by the user");
        let firms = identities(&[
            (Category::Organization, &["Олег Титов"]),
            (Category::Organization, &["Олега Титова"]),
        ]);
        assert!(hints(&firms).is_empty());
    }

    #[test]
    fn relatives_sharing_a_surname_give_no_hint() {
        assert!(hints(&people(&["Maya Bennett", "Daniel Bennett", "Ms Bennett"])).is_empty());
        assert!(hints(&people(&["Петров Иван", "Петрова Марина", "Петрова"])).is_empty());
        // A form of the identity's own full name is already linked.
        let list = identities(&[
            (Category::Person, &["Maya Bennett", "Ms Bennett"]),
            (Category::Person, &["Daniel Bennett"]),
        ]);
        assert!(hints(&list).is_empty());
        assert!(hints(&people(&["Paul Smith", "James Paul", "Paul"])).is_empty());
    }

    #[test]
    fn relatives_are_not_slips_of_each_other() {
        // Titles are dropped before comparing: Mr and Ms Bennett are two people.
        assert!(hints(&people(&["Mr Bennett", "Ms Bennett"])).is_empty());
        assert!(hints(&people(&["Mr. Bennett", "Mrs Bennett"])).is_empty());
        // Forms two relatives share are not slips of each other either.
        assert!(
            hints(&people(&[
                "Петров Иван",
                "Петрова Марина",
                "Петрову",
                "Петрова"
            ]))
            .is_empty()
        );
        // With one candidate, each form still points at the full name.
        assert_eq!(
            hints(&people(&["Петров Иван", "Петрову"])),
            [(2, 1, Signal::ShortForm)]
        );
    }

    #[test]
    fn a_relative_named_by_initials_is_a_candidate_never_a_target() {
        assert_eq!(
            hints(&people(&["Петрова Марина Сергеевна", "Петрову"])),
            [(2, 1, Signal::ShortForm)]
        );
        assert!(
            hints(&people(&[
                "Петров И.И.",
                "Петрова Марина Сергеевна",
                "Петрову"
            ]))
            .is_empty()
        );
        assert!(hints(&people(&["D. Bennett", "Maya Bennett", "Ms Bennett"])).is_empty());
        assert!(hints(&people(&["M. Bennett", "Ms Bennett"])).is_empty());
        // Initials beside the full name in one identity leave one candidate.
        let list = identities(&[
            (Category::Person, &["Maya Bennett", "M. Bennett"]),
            (Category::Person, &["Ms Bennett"]),
        ]);
        assert_eq!(hints(&list), [(2, 1, Signal::ShortForm)]);
    }

    #[test]
    fn separators_between_digits_tell_numbers_apart() {
        let list = identities(&[
            (Category::Date, &["1.11.2020"]),
            (Category::Date, &["11.1.2020"]),
            (Category::Address, &["ул. Ленина 1-23"]),
            (Category::Address, &["ул. Ленина 12-3"]),
            (Category::Other, &["12 345"]),
            (Category::Other, &["123 45"]),
        ]);
        assert!(hints(&list).is_empty());
        // Another separator, or spacing around it, is the same number.
        let list = identities(&[
            (Category::Date, &["1.11.2020"]),
            (Category::Date, &["1/11/2020"]),
            (Category::Address, &["ул. Ленина, 1-23"]),
            (Category::Address, &["ул. Ленина 1 - 23"]),
        ]);
        assert_eq!(
            hints(&list),
            [(2, 1, Signal::Spelling), (3, 4, Signal::Spelling)]
        );
        // Phone, bank, tax and ID numbers group their digits freely.
        let list = identities(&[
            (Category::Bank, &["4070 2810 9000 0000 0001"]),
            (Category::Bank, &["40702810900000000001"]),
            (Category::Tax, &["7707-083893"]),
            (Category::Tax, &["7707083893"]),
            (Category::Identity, &["45 06 123456"]),
            (Category::Identity, &["4506 123456"]),
        ]);
        assert_eq!(
            hints(&list),
            [
                (2, 1, Signal::Spelling),
                (4, 3, Signal::Spelling),
                (6, 5, Signal::Spelling),
            ]
        );
    }

    #[test]
    fn case_whitespace_and_punctuation_hint_in_any_category() {
        let list = identities(&[
            (Category::Organization, &["Northwind Ltd"]),
            (Category::Organization, &["Northwind Ltd."]),
            (Category::Email, &["Maya@Example.com"]),
            (Category::Email, &["maya@example.com"]),
            (Category::Phone, &["+7 900 123-45-67"]),
            (Category::Phone, &["+79001234567"]),
        ]);
        assert_eq!(
            hints(&list),
            [
                (1, 2, Signal::Spelling),
                (4, 3, Signal::Spelling),
                (6, 5, Signal::Spelling),
            ],
            "the shorter wording, or of equals the later identity, shows it"
        );
        // Another category is another subject; identical wordings were split
        // on purpose.
        let list = identities(&[
            (Category::Organization, &["Northwind"]),
            (Category::Person, &["NORTHWIND"]),
            (Category::Person, &["Maya Bennett"]),
            (Category::Person, &["Maya Bennett"]),
        ]);
        assert!(hints(&list).is_empty());
        let symbols = identities(&[
            (Category::Organization, &["Acme™"]),
            (Category::Organization, &["Acme"]),
        ]);
        assert!(hints(&symbols).is_empty(), "symbols are not punctuation");
    }

    #[test]
    fn one_slip_in_a_long_name_hints_but_not_in_a_short_one() {
        assert_eq!(
            hints(&people(&["Maya Bennett", "Maya Benett"])),
            [(2, 1, Signal::NearDuplicate)]
        );
        let list = identities(&[
            (Category::Organization, &["N0rthwind"]),
            (Category::Organization, &["Northwind"]),
        ]);
        assert_eq!(hints(&list), [(2, 1, Signal::NearDuplicate)], "OCR 0 for O");
        // Five letters: "Smith" / "Smyth" are different people often enough.
        assert!(hints(&people(&["Smith", "Smyth"])).is_empty());
        assert!(hints(&people(&["Brown", "Brawn"])).is_empty());
        // Two edits, numbers and initials are not slips.
        assert!(hints(&people(&["Maya Bennett", "Maia Benett"])).is_empty());
        let list = identities(&[
            (Category::Bank, &["40702810900000000001"]),
            (Category::Bank, &["40702810900000000002"]),
            (Category::Address, &["221B Baker Street"]),
            (Category::Address, &["221C Baker Street"]),
        ]);
        assert!(hints(&list).is_empty());
        assert!(hints(&people(&["A. Bennett", "B. Bennett"])).is_empty());
        // A feminine ending names a relative as often as a slip.
        assert!(hints(&people(&["Петров И.И.", "Петрова И.И."])).is_empty());
    }

    #[test]
    fn reversed_russian_name_order_hints() {
        assert_eq!(
            hints(&people(&["Павлова Марина", "Марина Павлова"])),
            [(2, 1, Signal::Reversed)]
        );
        assert_eq!(
            hints(&people(&[
                "Павлова Марина Сергеевна",
                "Марина Сергеевна Павлова"
            ])),
            [(2, 1, Signal::Reversed)]
        );
        // Latin names keep their order meaning; different words are others.
        assert!(hints(&people(&["Bennett Maya", "Maya Bennett"])).is_empty());
        assert!(hints(&people(&["Павлова Марина", "Марина Петрова"])).is_empty());
    }

    #[test]
    fn a_patronymic_and_matching_initials_are_signals() {
        assert_eq!(
            hints(&people(&["Павлова Марина Сергеевна", "Павлова М.С."])),
            [(2, 1, Signal::ShortForm)]
        );
        assert_eq!(
            hints(&people(&["Maya Bennett", "M. Bennett"])),
            [(2, 1, Signal::ShortForm)]
        );
        assert_eq!(
            hints(&people(&["Марина Сергеевна", "Павлова Марина Сергеевна"])),
            [(1, 2, Signal::ShortForm)]
        );
        // An initial that matches another given name, or two candidates.
        assert!(hints(&people(&["Павлова Марина Сергеевна", "Павлова А.С."])).is_empty());
        assert!(
            hints(&people(&[
                "Павлова Марина Сергеевна",
                "Петрова Марина Сергеевна",
                "Марина Сергеевна"
            ]))
            .is_empty()
        );
    }

    #[test]
    fn initials_alone_and_transliteration_are_not_signals() {
        assert!(hints(&people(&["M. Bennett", "M. Benett"])).is_empty());
        assert!(hints(&people(&["M. Bennett", "M Bennett"])).is_empty());
        assert!(hints(&people(&["Павлова М.С.", "М.С. Павлова"])).is_empty());
        assert_eq!(
            hints(&people(&["Maya O'Neil", "Maya O’Neil"])),
            [(2, 1, Signal::Spelling)]
        );

        assert!(hints(&people(&["Марина Павлова", "Marina Pavlova"])).is_empty());
        assert!(hints(&people(&["Павлова", "Marina Pavlova"])).is_empty());
    }

    #[test]
    fn every_hint_shows_once_on_its_own_identity() {
        // A chain: each shorter identity points at a fuller one, once.
        let list = identities(&[
            (Category::Organization, &["Northwind Traders Ltd."]),
            (Category::Organization, &["Northwind Traders Ltd"]),
            (Category::Person, &["Maya Bennett"]),
            (Category::Person, &["Ms Bennett"]),
        ]);
        assert_eq!(
            hints(&list),
            [(2, 1, Signal::Spelling), (4, 3, Signal::ShortForm)]
        );
        // The strongest signal names a pair that matches several ways.
        let list = people(&["Maya Bennett.", "maya bennett"]);
        assert_eq!(hints(&list), [(2, 1, Signal::Spelling)]);
    }

    #[test]
    fn matching_a_short_variant_still_keeps_the_fuller_identity() {
        let list = identities(&[
            (Category::Organization, &["Northwind Traders Ltd", "NW Ltd"]),
            (Category::Organization, &["NW Ltd."]),
        ]);
        let hint = merge_hints(&list).remove(0);
        assert_eq!((hint.from, hint.into), (2, 1));
        assert_eq!(hint.wording.as_ref(), "Northwind Traders Ltd");
    }
}
