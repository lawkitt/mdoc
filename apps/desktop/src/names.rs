//! A Project's names as the names list shows them ([`mdoc_session::names`]):
//! one row for each that shows, with those combined into it, whether a
//! document uses it, and who may be the same.

mod find;
mod sentences;

pub(crate) use find::{Found, Group, Line};
pub(crate) use mdoc_session::names::Listed;
pub(crate) use sentences::{Sentence, sentences};

use mdoc_editor::on_one_line;
use mdoc_pii::{
    Category,
    rules::{Number, Refused},
};
use mdoc_session::may_be::{self, Question};
use mdoc_vault::Known;
use std::collections::{BTreeMap, BTreeSet};

/// What the window shows of a Project's names.
pub(crate) struct Names {
    known: Known,
    pub(crate) rows: Vec<Row>,
    /// Those who may be somebody else here, by the alphabet.
    pub(crate) questions: Vec<Question<Number>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    /// The name they all show as; the row's actions are about it.
    pub(crate) name: Listed,
    /// The names combined into it, each with its Separate.
    pub(crate) members: Vec<Listed>,
    /// The words it is shown by.
    pub(crate) title: String,
    /// Its words as they read, each with its places in the Project's
    /// documents as they were last saved, the most first.
    pub(crate) spellings: Vec<(String, usize)>,
    /// How many documents of the Project have one of them.
    pub(crate) documents: usize,
}

impl Names {
    /// `apart`: the pairs of which the user said that they are two.
    pub(crate) fn of(mut known: Known, apart: &[(Number, Number)]) -> Self {
        let list = mdoc_session::names::list(&mut known);
        let questions = may_be::of_project(&mut known, &list, apart);
        let rows = rows(list, known.names());
        let mut names = Self {
            known,
            rows,
            questions: Vec::new(),
        };
        let by_title = |number: &Number| names.row(*number).map(|row| row.title.to_lowercase());
        let mut questions = questions;
        for one in &mut questions {
            one.fits.sort_by_cached_key(by_title);
        }
        questions.sort_by_cached_key(|one| by_title(&one.name));
        names.questions = questions;
        names
    }

    /// Whom `row` may be.
    pub(crate) fn asked(&self, row: &Row) -> Option<&Question<Number>> {
        (self.questions.iter()).find(|one| one.name == row.name.number)
    }

    /// Of two rows the one that shows as the other once they are one: the
    /// fuller name keeps its alias, or else `chosen`.
    pub(crate) fn joins(&self, one: &Row, chosen: &Row) -> (Number, Number) {
        let full = |row: &Row| {
            let words = || row.title.split_whitespace();
            let long = words().filter(|word| word.trim_end_matches('.').chars().count() > 1);
            (long.count(), words().count())
        };
        let (one_is, chosen_is) = (one.name.number, chosen.name.number);
        let asked = (self.asked(chosen)).is_some_and(|asked| asked.fits.contains(&one_is));
        match asked || (self.asked(one).is_none() && full(one) > full(chosen)) {
            true => (chosen_is, one_is),
            false => (one_is, chosen_is),
        }
    }

    /// Which alias name `number` would have in each category.
    pub(crate) fn in_categories(&self, number: Number) -> Vec<(Category, String)> {
        let mut known = self.known.clone();
        let alias = |category| {
            known.project().set_category(number, category).ok()?;
            Some((category, known.names().alias(number)?))
        };
        Category::ALL.into_iter().filter_map(alias).collect()
    }

    /// Whether `known` has the same names in the same documents.
    pub(crate) fn is(&self, known: &Known) -> bool {
        self.known == *known
    }

    /// `line`, such as the Project's name, with the names replaced; none where
    /// that can't be done.
    pub(crate) fn masked(&self, line: &str) -> Option<String> {
        let mut known = self.known.clone();
        let replaced = known
            .project()
            .clipboard(line, mdoc_detect::role_words(line));
        replaced.ok().map(|(line, _)| line)
    }

    /// The alias that name `number` would have with `label`, or why it may not.
    pub(crate) fn renamed(&self, number: Number, label: &str) -> Result<String, Refused> {
        mdoc_session::names::renamed(&self.known, number, label)
    }

    /// Whether name `number` is combined into `root` itself.
    pub(crate) fn is_into(&self, number: Number, root: Number) -> bool {
        is_into(self.known.names(), number, root)
    }

    /// The words of those that hang below name `number`, joined to it itself or
    /// to one of them: they go where it goes.
    pub(crate) fn below(&self, number: Number) -> Vec<String> {
        let names = self.known.names();
        let hangs = |one: &&Listed| {
            let mut into = one.into;
            while let Some(on) = into.filter(|on| *on != number) {
                into = names.get(on).and_then(|name| name.into);
            }
            into.is_some()
        };
        let row = self.row(number).into_iter().flat_map(|row| &row.members);
        let below = row.filter(hangs).filter_map(|one| one.words.first());
        below.map(|words| on_one_line(words)).collect()
    }

    /// The row of name `number`, also of one combined into another.
    pub(crate) fn row(&self, number: Number) -> Option<&Row> {
        (self.rows.iter()).find(|row| row.ids().any(|one| one == number))
    }
}

/// Whether the user combined name `number` into `root` itself, whatever `root`
/// was combined into since.
pub(crate) fn is_into(names: &mdoc_pii::rules::Names, number: Number, root: Number) -> bool {
    names.get(number).and_then(|name| name.into) == Some(root)
}

/// Whether the search for `typed`, in small letters, finds a name by its
/// `alias`: by the number, or by a label the user gave. "per" is no search for
/// every "PERSON_12".
pub(crate) fn alias_has(alias: &str, category: Category, typed: &str) -> bool {
    let label = alias.trim_end_matches(|c: char| c.is_ascii_digit());
    let given = label.trim_end_matches('_') != category.token();
    (given || typed.contains(char::is_numeric)) && alias.to_lowercase().contains(typed)
}

impl Row {
    fn all(&self) -> impl Iterator<Item = &Listed> {
        std::iter::once(&self.name).chain(&self.members)
    }

    /// Its words as they read, those of the name it shows as first.
    pub(crate) fn words(&self) -> impl Iterator<Item = String> {
        (self.all().flat_map(|one| &one.words)).map(|words| on_one_line(words))
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = Number> + '_ {
        self.all().map(|one| one.number)
    }

    pub(crate) fn places(&self) -> usize {
        self.spellings.iter().map(|(_, places)| places).sum()
    }

    /// The documents that have it, by `spelling` alone where one is given,
    /// and at how many places.
    pub(crate) fn stands(&self, spelling: Option<&str>) -> BTreeMap<&str, usize> {
        let mut stands = BTreeMap::new();
        for (document, words) in self.all().flat_map(|one| &one.documents) {
            let read = |words: &str| spelling.is_none_or(|only| on_one_line(words) == only);
            let places = words.iter().filter(|(words, _)| read(words));
            let places: usize = places.map(|(_, places)| places).sum();
            if places > 0 {
                *stands.entry(document.as_str()).or_default() += places;
            }
        }
        stands
    }

    /// Its own words, where a document has them: what one sentence of it shows.
    pub(crate) fn own_words(&self) -> Option<&str> {
        let own = Some(self.title.as_str());
        own.filter(|_| !self.stands(own).is_empty())
    }

    /// All its names, as the list shows them.
    pub(crate) fn listed(&self) -> Vec<Listed> {
        self.all().cloned().collect()
    }
}

/// In the order in which the names they show as were made. One without words
/// has no row.
fn rows(list: Vec<Listed>, names: &mdoc_pii::rules::Names) -> Vec<Row> {
    let mut groups: BTreeMap<Number, (Vec<Listed>, Vec<Listed>)> = BTreeMap::new();
    for name in list {
        let root = names.root(name.number);
        let (shown, members) = groups.entry(root).or_default();
        match name.number == root {
            true => shown.push(name),
            false => members.push(name),
        }
    }
    let rows = groups.into_values().filter_map(|(shown, members)| {
        let row = Row {
            name: shown.into_iter().next()?,
            members,
            title: String::new(),
            spellings: Vec::new(),
            documents: 0,
        };
        let documents: BTreeSet<_> = row.all().flat_map(|one| one.documents.keys()).collect();
        let documents = documents.len();
        let title = row.words().next()?;
        let mut spellings: Vec<(String, usize)> = Vec::new();
        for words in row.words() {
            if !spellings.iter().any(|(same, _)| *same == words) {
                spellings.push((words, 0));
            }
        }
        for (words, places) in row.all().flat_map(|one| one.documents.values().flatten()) {
            let words = on_one_line(words);
            if let Some((_, all)) = spellings.iter_mut().find(|(same, _)| *same == words) {
                *all += places;
            }
        }
        spellings.sort_by_key(|(_, places)| std::cmp::Reverse(*places));
        Some(Row {
            title,
            spellings,
            documents,
            ..row
        })
    });
    rows.collect()
}
