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
use mdoc_vault::{DocumentSummary, Known};
use std::collections::{BTreeMap, BTreeSet, HashMap};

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

    /// The questions as the list shows them: by the words, and the same words
    /// by the first of `documents` that has them.
    pub(crate) fn order_questions(&mut self, documents: &[DocumentSummary]) {
        let mut questions = std::mem::take(&mut self.questions);
        questions.sort_by_cached_key(|one| {
            let row = self.row(one.name)?;
            Some((row.title.to_lowercase(), first_of(row, documents)))
        });
        self.questions = questions;
    }

    /// The names whose words more than one question is about, each with the
    /// papers it stands in, or its alias where those are the same too.
    pub(crate) fn alike(&self, documents: &[DocumentSummary]) -> HashMap<Number, String> {
        let asked = self.questions.iter().filter_map(|one| self.row(one.name));
        let mut of: HashMap<String, Vec<&Row>> = HashMap::new();
        for row in asked {
            of.entry(row.title.to_lowercase()).or_default().push(row);
        }
        let mut alike = HashMap::new();
        for same in of.into_values().filter(|same| same.len() > 1) {
            let papers = |row| (row, Row::papers(row, documents).unwrap_or_default());
            let same: Vec<(&Row, String)> = same.into_iter().map(papers).collect();
            for (row, papers) in &same {
                let twice = same.iter().filter(|(_, other)| other == papers).count() > 1;
                let says = if twice { &row.name.alias } else { papers };
                alike.insert(row.name.number, says.clone());
            }
        }
        alike
    }

    /// Whom `row` may be.
    pub(crate) fn asked(&self, row: &Row) -> Option<&Question<Number>> {
        (self.questions.iter()).find(|one| one.name == row.name.number)
    }

    /// Of two rows the one that shows as the other once they are one: the
    /// fuller name keeps its alias, or else `chosen`.
    pub(crate) fn joins(&self, one: &Row, chosen: &Row) -> (Number, Number) {
        let full = |row: &Row| may_be::fullness(&row.title, row.name.category);
        let (one_is, chosen_is) = (one.name.number, chosen.name.number);
        let asked = (self.asked(one)).is_some_and(|asked| asked.fits.contains(&chosen_is));
        match !asked && full(one) > full(chosen) {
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
        let below = self.under(number);
        let below = below.filter_map(|one| one.words.first());
        below.map(|words| on_one_line(words)).collect()
    }

    /// How many documents have name `number` or one that goes where it goes,
    /// but for document `but`.
    pub(crate) fn goes_from(&self, number: Number, but: Option<&str>) -> usize {
        let row = self.row(number).into_iter().flat_map(Row::all);
        let own = row.filter(|one| one.number == number);
        let all = own.chain(self.under(number));
        let all: BTreeSet<_> = (all.flat_map(|one| one.documents.keys()))
            .filter(|document| Some(document.as_str()) != but)
            .collect();
        all.len()
    }

    fn under(&self, number: Number) -> impl Iterator<Item = &Listed> {
        let names = self.known.names();
        let hangs = move |one: &&Listed| {
            let mut into = one.into;
            while let Some(on) = into.filter(|on| *on != number) {
                into = names.get(on).and_then(|name| name.into);
            }
            into.is_some()
        };
        let row = self.row(number).into_iter().flat_map(|row| &row.members);
        row.filter(hangs)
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

    /// The documents that have it, by the first of `documents` and how many
    /// more.
    pub(crate) fn papers(&self, documents: &[DocumentSummary]) -> Option<String> {
        let first = &documents.get(first_of(self, documents)?)?.title;
        Some(crate::review::text::papers(first, self.documents))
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

/// Which of `documents` is the first that has `row`.
fn first_of(row: &Row, documents: &[DocumentSummary]) -> Option<usize> {
    let stands = row.stands(None);
    documents
        .iter()
        .position(|one| stands.contains_key(one.id.as_str()))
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
