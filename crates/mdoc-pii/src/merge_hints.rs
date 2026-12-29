//! Names that may be one: mdoc asks about each such pair, and only the user
//! joins them.
use super::{
    Category,
    rules::{case_forms, fitting_two, shorter_forms},
};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::LazyLock,
};

static SPELLING_SEPARATORS: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"[\p{P}\s]+").expect("punctuation and whitespace"));

/// A name as the question sees it, with all that the user joined to it.
#[derive(Clone, Debug)]
pub struct Someone<'a> {
    pub category: Category,
    /// What it goes by.
    pub words: Vec<&'a str>,
    /// Whether its titles are a woman's, where they say one thing.
    pub woman: Option<bool>,
}

/// Every pair of `all` that may be one, as (the loose name, the one it may
/// be): a shorter form, also in a case ("Okafor", "D. Okafor" and "Daniel" of
/// "Daniel Okafor"), a full name in a case that may be somebody else's own
/// ("Олега Титова" beside "Олег Титов"), and the same words with other
/// capitals or punctuation. Never two different full names, nor a Mr and a
/// Mrs. Whose a loose name is, stays open: all who fit are here.
pub fn may_be_same(all: &[Someone<'_>]) -> Vec<(usize, usize)> {
    let (of, names): (Vec<usize>, Vec<&str>) = (all.iter().enumerate())
        .filter(|(_, one)| one.category == Category::Person)
        .flat_map(|(at, one)| one.words.iter().map(move |words| (at, *words)))
        .unzip();
    let mut full: HashMap<usize, Vec<usize>> = HashMap::new();
    for (short, long) in shorter_forms(&names) {
        full.entry(short).or_default().push(long);
    }
    // "Ивану Петрову" fits "Ивана Петрова" too, herself a form of "Иван
    // Петров": he is the one meant.
    let cases = case_forms(&names);
    let forms: HashSet<usize> = cases.iter().map(|(form, ..)| *form).collect();
    for (form, basic, _) in &cases {
        if !forms.contains(basic) {
            full.entry(*form).or_default().push(*basic);
        }
    }
    // What a name says beside a fuller one of its own is that one's:
    // "Okafor", joined to Daniel Okafor, is not Samuel's too.
    let own = |at: &usize| {
        let mut full = full.get(at).into_iter().flatten();
        full.any(|other| of[*other] == of[*at])
    };
    let mut fullest: Vec<Vec<&str>> = vec![Vec::new(); all.len()];
    let mut fits: HashMap<usize, Vec<HashSet<usize>>> = HashMap::new();
    for at in (0..names.len()).filter(|at| !own(at)) {
        fullest[of[at]].push(names[at]);
        let full = full.get(&at).into_iter().flatten();
        let whose = full.map(|other| of[*other]).collect();
        fits.entry(of[at]).or_default().push(whose);
    }
    let mut found = BTreeSet::new();
    for (loose, fits) in fits {
        // "Okafor" and "Dan Smith", joined by hand, are no Daniel Okafor.
        let mut fits = fits.into_iter();
        let first = fits.next().unwrap_or_default();
        let all = fits.fold(first, |all, one| &all & &one);
        found.extend(all.into_iter().map(|whom| (loose, whom)));
    }
    let mut spelt: HashMap<(Category, String), BTreeSet<usize>> = HashMap::new();
    for (at, one) in all.iter().enumerate() {
        let words = match one.category {
            Category::Person => &fullest[at],
            _ => &one.words,
        };
        for key in words.iter().map(|words| spelling_key(words, one.category)) {
            if !key.is_empty() {
                spelt.entry((one.category, key)).or_default().insert(at);
            }
        }
    }
    for alike in spelt.values() {
        for (n, first) in alike.iter().enumerate() {
            let later = alike.iter().skip(n + 1);
            found.extend(later.map(|later| (*later, *first)));
        }
    }
    let two = |(a, b): &(usize, usize)| {
        let said = all[*a].woman.zip(all[*b].woman);
        said.is_some_and(|(a, b)| a != b)
    };
    found.into_iter().filter(|pair| !two(pair)).collect()
}

/// Those of `all` that are asked about again in each new document, whoever the
/// user says they are: a lone word that fits two people, as "Okafor" does
/// Daniel and Samuel Okafor.
pub fn asked_again(all: &[Someone<'_>]) -> BTreeSet<usize> {
    let people = all.iter().enumerate();
    let people = people.filter(|(_, one)| one.category == Category::Person);
    let names: Vec<_> = people
        .flat_map(|(at, one)| one.words.iter().map(move |words| (at, *words)))
        .collect();
    fitting_two(&names)
}

/// Wordings equal up to case, whitespace and punctuation share this key. A
/// person's words stay apart: "Ann Abel" is not "Anna Bel".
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
        let apostrophe = matches!(separator.as_str(), "'" | "’" | "‘");
        let numbers = digit(wording[..separator.start()].chars().next_back())
            && digit(wording[separator.end()..].chars().next());
        if match category {
            Category::Person => !apostrophe,
            _ => !regroup && numbers,
        } {
            key.push(' ');
        }
        last = separator.end();
    }
    key.push_str(&wording[last..]);
    key.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn someone<'a>(category: Category, words: &[&'a str]) -> Someone<'a> {
        Someone {
            category,
            words: words.to_vec(),
            woman: None,
        }
    }
    fn people(names: &[&str]) -> Vec<(usize, usize)> {
        let all: Vec<_> = (names.iter())
            .map(|name| someone(Category::Person, &[*name]))
            .collect();
        may_be_same(&all)
    }

    #[test]
    fn all_whom_a_shorter_form_fits_are_asked_about() {
        for (names, wanted) in [
            (&["Tobias Rennick", "Rennick"][..], &[(1, 0)][..]),
            (&["Tobias Rennick", "T. Rennick"], &[(1, 0)]),
            (&["Tobias", "Tobias Rennick"], &[(0, 1)]),
            (
                &["Daniel Okafor", "Samuel Okafor", "Okafor"],
                &[(2, 0), (2, 1)],
            ),
            (&["Daniel Okafor", "Samuel Okafor", "S. Okafor"], &[(2, 1)]),
            (&["Марина Сергеевна", "Павлова Марина Сергеевна"], &[(0, 1)]),
            (&["Павлова Марина Сергеевна", "Павловой"], &[(1, 0)]),
            // Hers, or a case of his.
            (&["Олег Титов", "Титова"], &[(1, 0)]),
            // Two different full names, relatives or slips, and nicknames.
            (&["Daniel Okafor", "Samuel Okafor"], &[]),
            (&["Maya Bennett", "Maya Benett"], &[]),
            (&["Daniel Okafor", "Dan"], &[]),
            (&["Daniel Okafor", "Dan Okafor"], &[]),
            // Initials in another order, or of somebody else.
            (&["John Mark Hart", "J. M. Hart"], &[(1, 0)]),
            (&["John Mark Hart", "M. J. Hart"], &[]),
            (&["Павлова Марина Сергеевна", "Павлова А.С."], &[]),
            // Her patronymic says that she is no Петров.
            (&["Павлова Марина Сергеевна", "Павлову"], &[(1, 0)]),
            (&["Павлова Марина Сергеевна", "Павлов"], &[]),
        ] {
            assert_eq!(people(names), wanted, "{names:?}");
        }
    }

    #[test]
    fn a_case_that_may_be_another_name_is_asked_about() {
        for (names, wanted) in [
            (&["Олег Титов", "Олега Титова"][..], &[(1, 0)][..]),
            (&["Daniel Robert", "Daniel Roberts"], &[(1, 0)]),
            (
                &["Ивану Петрову", "Ивана Петрова", "Иван Петров"],
                &[(0, 2), (1, 2)],
            ),
            // Of a woman with that name.
            (&["Ивана Петрова", "Ивану Петрову"], &[(1, 0)]),
        ] {
            assert_eq!(people(names), wanted, "{names:?}");
        }
    }

    #[test]
    fn a_name_joined_to_one_person_is_no_other_ones() {
        let person = |words: &[&'static str]| someone(Category::Person, words);
        let joined = [
            person(&["Daniel Okafor", "Okafor"]),
            person(&["Samuel Okafor"]),
        ];
        assert_eq!(may_be_same(&joined), []);
        let two = [person(&["Dan Smith", "Okafor"]), person(&["Daniel Okafor"])];
        assert_eq!(may_be_same(&two), []);
        // By hand in one document, and a lone name in another.
        let again = [
            person(&["Daniel Okafor", "Okafor"]),
            person(&["Samuel Okafor"]),
            person(&["Okafor"]),
        ];
        assert_eq!(may_be_same(&again), [(2, 0), (2, 1)]);
    }

    #[test]
    fn a_mr_and_a_mrs_are_two() {
        let mut all = [
            someone(Category::Person, &["Daniel Okafor"]),
            someone(Category::Person, &["Okafor"]),
        ];
        (all[0].woman, all[1].woman) = (Some(false), Some(true));
        assert_eq!(may_be_same(&all), []);
        all[0].woman = None;
        assert_eq!(may_be_same(&all), [(1, 0)]);
    }

    #[test]
    fn the_same_words_in_other_capitals_or_punctuation_are_asked_about() {
        use Category::*;
        for (category, a, b, same) in [
            (Organization, "Northwind Ltd", "NORTHWIND LTD.", true),
            (Email, "Maya@Example.com", "maya@example.com", true),
            (Phone, "+7 900 123-45-67", "+79001234567", true),
            (Bank, "4070 2810 9000", "407028109000", true),
            (Person, "Maya O'Neil", "Maya O’Neil", true),
            (Person, "Anna-Maria Bel", "ANNA MARIA BEL", true),
            (Person, "Ann Abel", "Anna Bel", false),
            (Date, "1.11.2020", "1/11/2020", true),
            (Date, "1.11.2020", "11.1.2020", false),
            (Address, "ул. Ленина 1-23", "ул. Ленина 12-3", false),
            (Organization, "Acme™", "Acme", false),
            (Organization, "N0rthwind", "Northwind", false),
        ] {
            let all = [someone(category, &[a]), someone(category, &[b])];
            let wanted = if same { vec![(1, 0)] } else { vec![] };
            assert_eq!(may_be_same(&all), wanted, "{a} and {b}");
        }
        let two = [
            someone(Organization, &["Northwind"]),
            someone(Person, &["NORTHWIND"]),
        ];
        assert_eq!(may_be_same(&two), []);
    }
}
