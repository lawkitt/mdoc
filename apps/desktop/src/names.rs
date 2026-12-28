//! A Project's names as the names list shows them ([`mdoc_session::names`]):
//! one row for each that shows, with those combined into it, whether a
//! document uses it, and the others that have the same words.

pub(crate) use mdoc_session::names::Listed;

use mdoc_editor::on_one_line;
use mdoc_pii::{
    Category,
    rules::{Number, Refused},
};
use mdoc_vault::Known;
use std::collections::{BTreeMap, BTreeSet};

/// What the window shows of a Project's names.
pub(crate) struct Names {
    known: Known,
    pub(crate) rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    /// The name they all show as; the row's actions are about it.
    pub(crate) name: Listed,
    /// The names combined into it, each with its Separate.
    pub(crate) members: Vec<Listed>,
    /// How many documents of the Project have one of them.
    pub(crate) documents: usize,
    /// The other rows that have some of its words, in capitals or not.
    pub(crate) duplicates: Vec<Listed>,
}

impl Names {
    pub(crate) fn of(mut known: Known) -> Self {
        let rows = rows(mdoc_session::names::list(&mut known), known.names());
        Self { known, rows }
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

    /// Those of [`Self::words`] that its names go by.
    fn called(&self) -> impl Iterator<Item = String> {
        (self.all().flat_map(|one| &one.words[..one.called])).map(|words| on_one_line(words))
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = Number> + '_ {
        self.all().map(|one| one.number)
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
            documents: 0,
            duplicates: Vec::new(),
        };
        let documents: BTreeSet<_> = row.all().flat_map(|one| &one.documents).collect();
        let documents = documents.len();
        let has_words = row.words().next().is_some();
        has_words.then_some(Row { documents, ..row })
    });
    let mut rows: Vec<Row> = rows.collect();
    let mut having: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (at, row) in rows.iter().enumerate() {
        for words in row.called() {
            // "Hartley Heating" is "HARTLEY HEATING".
            let rows = having.entry(words.to_lowercase()).or_default();
            if rows.last() != Some(&at) {
                rows.push(at);
            }
        }
    }
    for having in having.values() {
        for at in having {
            for other in having.iter().filter(|other| *other != at) {
                let other = rows[*other].name.clone();
                let duplicates = &mut rows[*at].duplicates;
                if !duplicates.contains(&other) {
                    duplicates.push(other);
                }
            }
        }
    }
    rows
}
