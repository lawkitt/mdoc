//! What the Names tab shows: the name chosen, how the list and the details
//! stand, and the sentences read for that name.
use super::super::Segment;
use super::asked::{Asked, Said};
use crate::names::{Group, Line, Names, Row, Sentence};
use crate::ui::text_field::{SearchInput, SearchInputEvent};
use crate::workspace::Workspace;
use gpui::{Context, Entity, FocusHandle, Subscription, Task, UniformListScrollHandle, Window, px};
use mdoc_pii::{Category, rules::Number};
use mdoc_vault::Vault;
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::Instant,
};

/// The least that the list and the details need beside each other.
const LIST_MIN: f32 = 300.;
const DETAILS_MIN: f32 = 400.;
/// A narrower page shows one of them at a time.
pub(in crate::workspace) const BOTH_MIN: f32 = LIST_MIN + DETAILS_MIN;

/// Memory only, as the page.
pub(in crate::workspace) struct NamesTab {
    /// The name chosen, or one combined into it since.
    pub(super) selected: Option<Number>,
    /// The first name was chosen for the user, once.
    started: bool,
    /// The details show only the places with these words.
    pub(super) spelling: Option<String>,
    /// The documents that show all their places.
    pub(super) opened: HashSet<String>,
    /// Its joined names show.
    pub(super) joined: bool,
    pub(super) folded: HashSet<Group>,
    /// Every question shows in the list.
    pub(super) all_asked: bool,
    /// The keyboard is on this line instead of the chosen name.
    pub(super) heading: Option<Heading>,
    /// A search found the chosen name: its question shows all the same.
    pub(super) compare: bool,
    /// Whom the user compares the chosen name with, by "Same as…".
    pub(super) with: Option<Number>,
    /// Those of a question that show all their places.
    pub(super) all_places: HashSet<Number>,
    /// The search among them, where many fit.
    pub(in crate::workspace::projects::project_page) among: Entity<SearchInput>,
    _among_changes: Subscription,
    /// What the last answer did.
    pub(super) said: Option<Said>,
    /// When it was given: the next one can't be meant yet.
    pub(super) answered: Option<Instant>,
    /// A narrow page shows the details.
    pub(super) in_details: bool,
    /// The field for a new name shows.
    pub(super) adding: bool,
    /// The category that the user chose for it.
    pub(in crate::workspace::projects::project_page) new_category: Option<Category>,
    /// The width of both at the last frame.
    pub(super) width: Rc<Cell<f32>>,
    pub(super) lines: UniformListScrollHandle,
    pub(super) list_focus: FocusHandle,
    pub(super) details_focus: FocusHandle,
    pub(super) divider_focus: FocusHandle,
    /// For the chosen name, and for whom it may be.
    read: Vec<Read>,
}

/// A line that stands for no name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Heading {
    Group(Group),
    /// "Show N more".
    More,
}

/// The sentences of one name, by document; dropped with the name.
struct Read {
    of: Vec<Number>,
    /// Those that have it, each by the revision that is read.
    documents: HashMap<String, u64>,
    /// None where a document can't be read.
    sentences: HashMap<String, Option<Vec<Sentence>>>,
    _task: Task<()>,
}

impl NamesTab {
    pub(in crate::workspace::projects::project_page) fn new(
        among: Entity<SearchInput>,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let changes = cx.subscribe(&among, |_, _, _: &SearchInputEvent, cx| cx.notify());
        let focus = || cx.focus_handle().tab_index(0).tab_stop(true);
        Self {
            selected: None,
            started: false,
            spelling: None,
            opened: HashSet::new(),
            joined: false,
            folded: HashSet::from([Group::Nowhere]),
            all_asked: false,
            heading: None,
            compare: false,
            with: None,
            all_places: HashSet::new(),
            among,
            _among_changes: changes,
            said: None,
            answered: None,
            in_details: false,
            adding: false,
            new_category: None,
            width: Rc::new(Cell::new(BOTH_MIN)),
            lines: UniformListScrollHandle::new(),
            list_focus: focus(),
            details_focus: focus(),
            divider_focus: focus(),
            read: Vec::new(),
        }
    }

    pub(in crate::workspace::projects::project_page) fn list_focus(&self) -> &FocusHandle {
        &self.list_focus
    }

    pub(in crate::workspace::projects::project_page) fn details_focus(&self) -> &FocusHandle {
        &self.details_focus
    }

    pub(in crate::workspace::projects::project_page) fn shows_details(&self) -> bool {
        self.in_details || !self.single()
    }

    /// The row of the name chosen, if it is still there.
    pub(in crate::workspace::projects::project_page) fn chosen<'a>(
        &self,
        names: &'a Names,
    ) -> Option<&'a Row> {
        names.row(self.selected?)
    }

    /// Every sentence that shows is read.
    pub(in crate::workspace::projects::project_page) fn all_read(&self) -> bool {
        (self.read.iter()).all(|read| read.sentences.len() == read.documents.len())
    }

    /// The page is left: what is being read for it stops, and so does
    /// adding a name.
    pub(in crate::workspace::projects::project_page) fn leave(&mut self) {
        self.read.clear();
        self.adding = false;
    }

    /// The chosen name went: a narrow page shows the list.
    pub(in crate::workspace::projects::project_page) fn leave_details(&mut self) {
        self.in_details = false;
    }

    /// Whether the list and the details show one at a time.
    pub(super) fn single(&self) -> bool {
        self.width.get() < BOTH_MIN
    }

    /// The list's width beside the details, `wanted` as far as both fit.
    pub(super) fn list_width(&self, wanted: Option<f32>) -> f32 {
        let width = self.width.get();
        let most = (width - DETAILS_MIN).max(LIST_MIN);
        wanted.unwrap_or(width * 0.4).clamp(LIST_MIN, most).round()
    }

    /// The sentences of `name` in document `id`: not read yet, or none where
    /// it can't be.
    pub(super) fn sentences(&self, name: Number, id: &str) -> Option<Option<&[Sentence]>> {
        let read = self.read.iter().find(|read| read.of.contains(&name))?;
        Some(read.sentences.get(id)?.as_deref())
    }
}

impl Workspace {
    fn names_tab(&mut self) -> Option<&mut NamesTab> {
        self.project_ui.page.as_mut().map(|page| &mut page.names)
    }

    /// The least width that the page shown wants beside the full sidebar.
    pub(in crate::workspace) fn page_width_wanted(&self) -> f32 {
        let names = (self.project_ui.page.as_ref()).is_some_and(|p| p.segment == Segment::Names);
        if names { BOTH_MIN } else { 0. }
    }

    /// The lines that the list shows now.
    pub(super) fn name_lines(&self, names: &Names, cx: &gpui::App) -> Vec<Line> {
        let Some(page) = &self.project_ui.page else {
            return Vec::new();
        };
        match page.filter.read(cx).value().trim() {
            "" => names.grouped(&page.names.folded, page.names.all_asked),
            typed => names.found(typed),
        }
    }

    /// Before the tab is drawn: a name is chosen, and its sentences are read
    /// as the names are now.
    pub(in crate::workspace::projects::project_page) fn keep_names_tab(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = (self.project_ui.page.as_ref()).filter(|p| p.segment == Segment::Names)
        else {
            return;
        };
        let (id, selected, started) = (page.id.clone(), page.names.selected, page.names.started);
        let Some(names) = self.project_names(&id) else {
            return;
        };
        if !started && selected.is_none() {
            let first = first_name(&self.name_lines(&names, cx), &names);
            if let Some(tab) = self.names_tab() {
                (tab.selected, tab.started) = (first, first.is_some());
            }
        }
        self.read_sentences(id, &names, cx);
    }

    /// Reads the sentences of the chosen name, and of whom it may be, document
    /// by document, unless they are read. Those of a name chosen before are
    /// dropped, and so is what is still being read for it; of a document that
    /// changed too.
    fn read_sentences(&mut self, project: String, names: &Names, cx: &mut Context<Self>) {
        let vault = self.vault.vault().cloned();
        let counted = self.counted_documents(&project);
        let asked = self.asked(names, cx);
        let Some(tab) = self.names_tab() else {
            return;
        };
        let row = tab.selected.and_then(|number| names.row(number));
        let (Some(row), Some(vault)) = (row, vault) else {
            tab.read.clear();
            return;
        };
        // After Separate, Merge or an edit, the one shown may be written
        // nowhere, or be the only one.
        let mut standing = row.spellings.iter().filter(|(_, places)| *places > 0);
        if standing.clone().count() < 2
            || !standing.any(|(words, _)| Some(words) == tab.spelling.as_ref())
        {
            tab.spelling = None;
        }
        let shown: Vec<&Row> = match &asked {
            Some(asked) => asked.all().filter_map(|one| names.row(one)).collect(),
            None => vec![row],
        };
        let many = asked.as_ref().is_some_and(Asked::many);
        // The one selected may be joined into it.
        let own = row.name.number;
        let mut before = std::mem::take(&mut tab.read);
        for row in shown {
            let of: Vec<Number> = row.ids().collect();
            let whom = asked.is_some() && row.name.number != own;
            let all = !whom || tab.all_places.contains(&row.name.number);
            if many && !all {
                continue;
            }
            let stands = row.stands(row.own_words().filter(|_| !all));
            let mut documents: Vec<_> = (counted.iter())
                .filter(|one| stands.contains_key(one.id.as_str()))
                .collect();
            // A question shows the first and the last place of each.
            if asked.is_some() && !tab.all_places.contains(&row.name.number) {
                let last = documents.len().saturating_sub(1);
                let mut at = 0..;
                documents.retain(|_| at.next().is_some_and(|at| at == 0 || at == last));
            }
            let documents: HashMap<String, u64> = (documents.into_iter())
                .map(|one| (one.id.clone(), one.revision))
                .collect();
            let old = before.iter().position(|read| read.of == of);
            let old = old.map(|at| before.swap_remove(at));
            tab.read.push(match old {
                Some(read) if read.documents == documents => read,
                old => read(&vault, &project, of, documents, old, cx),
            });
        }
    }

    /// Shows name `number` in the details.
    pub(in crate::workspace) fn choose_name(&mut self, number: Number, cx: &mut Context<Self>) {
        let Some(page) = self.project_ui.page.as_mut() else {
            return;
        };
        let tab = &mut page.names;
        (tab.heading, tab.started) = (None, true);
        if tab.selected != Some(number) {
            (tab.selected, tab.spelling, tab.joined) = (Some(number), None, false);
            (tab.compare, tab.with, tab.said) = (false, None, None);
            tab.opened.clear();
            tab.all_places.clear();
            tab.among.update(cx, |input, cx| input.reset(cx));
            page.renaming = None;
            page.refusal = None;
            page.back_to = None;
            page.scroll.set_offset(gpui::point(px(0.), px(0.)));
        }
        self.show_chosen_line(cx);
        cx.notify();
    }

    /// Scrolls the list to where the keyboard is.
    fn show_chosen_line(&self, cx: &gpui::App) {
        let Some(page) = &self.project_ui.page else {
            return;
        };
        let Some(names) = self.project_names(&page.id) else {
            return;
        };
        let lines = self.name_lines(&names, cx);
        if let Some(at) = page.names.line(&lines, &names) {
            let strategy = gpui::ScrollStrategy::Nearest;
            page.names.lines.scroll_to_item(at, strategy);
        }
    }

    /// What was typed changed: the chosen name is one of those found.
    pub(in crate::workspace) fn names_searched(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(page) = &self.project_ui.page else {
            return;
        };
        let Some(names) = self.project_names(&page.id) else {
            return;
        };
        // Nothing is typed any more: the name on show is in sight.
        if let Some(page) = self.project_ui.page.as_mut()
            && page.filter.read(cx).value().trim().is_empty()
            && let Some(row) = page.names.chosen(&names)
        {
            page.names.all_asked |= names.is_under_more(row);
            page.names.folded.remove(&names.group(row));
        }
        let lines = self.name_lines(&names, cx);
        // What is found has no categories.
        if let Some(tab) = self.names_tab() {
            tab.heading = None;
        }
        let Some(page) = &self.project_ui.page else {
            return;
        };
        if page.names.name_line(&lines, &names).is_none()
            && let Some(first) = first_name(&lines, &names)
        {
            self.choose_name(first, cx);
        }
        self.show_chosen_line(cx);
    }

    pub(in crate::workspace) fn fold_names(&mut self, group: Group, cx: &mut Context<Self>) {
        if let Some(tab) = self.names_tab() {
            if !tab.folded.remove(&group) {
                tab.folded.insert(group);
            }
            tab.heading = Some(Heading::Group(group));
        }
        cx.notify();
    }

    /// Every question shows; the keyboard is on the first of the others.
    pub(super) fn show_all_asked(&mut self, cx: &mut Context<Self>) {
        let Some(page) = &self.project_ui.page else {
            return;
        };
        let Some(names) = self.project_names(&page.id) else {
            return;
        };
        let lines = self.name_lines(&names, cx);
        let more = lines.iter().position(|line| matches!(line, Line::More(_)));
        if let Some(tab) = self.names_tab() {
            tab.all_asked = true;
        }
        let lines = self.name_lines(&names, cx);
        if let Some(Line::Asked(row)) = more.and_then(|at| lines.get(at)) {
            self.choose_name(names.rows[*row].name.number, cx);
        }
    }

    /// Up and Down move through the list, also from the search field; Return
    /// goes to the details. On a category, Return, Left and Right fold it.
    /// Whether `key` was one of these.
    pub(super) fn names_list_key(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(page) = &self.project_ui.page else {
            return false;
        };
        let Some(names) = self.project_names(&page.id) else {
            return false;
        };
        let in_list = page.names.list_focus.is_focused(window);
        let lines = self.name_lines(&names, cx);
        let at = page.names.line(&lines, &names);
        let folded = |group| page.names.folded.contains(&group);
        let group = match page.names.heading {
            Some(Heading::Group(group)) => Some(group),
            _ => None,
        };
        let to = match (key, group) {
            ("enter" | "space", _)
                if page.names.heading == Some(Heading::More) && (in_list || key == "enter") =>
            {
                self.show_all_asked(cx);
                return true;
            }
            ("enter", None) => {
                self.focus_name_details(window, cx);
                return true;
            }
            (_, Some(group)) if key == "enter" || (key == "space" && in_list) => {
                self.fold_names(group, cx);
                return true;
            }
            ("left", Some(group)) if in_list && !folded(group) => {
                self.fold_names(group, cx);
                return true;
            }
            ("right", Some(group)) if in_list && folded(group) => {
                self.fold_names(group, cx);
                return true;
            }
            ("down", _) => at.map_or(0, |at| at + 1),
            ("up", _) => at.map_or(0, |at| at.saturating_sub(1)),
            ("home", _) if in_list => 0,
            ("end", _) if in_list => lines.len().saturating_sub(1),
            _ => return false,
        };
        match lines.get(to) {
            Some(Line::Name(row, _) | Line::Asked(row)) => {
                let number = names.rows[*row].name.number;
                self.choose_name(number, cx);
            }
            Some(line @ (Line::Group(..) | Line::More(_))) => {
                let heading = match line {
                    Line::Group(group, _) => Heading::Group(*group),
                    _ => Heading::More,
                };
                if let Some(tab) = self.names_tab() {
                    tab.heading = Some(heading);
                }
                self.show_chosen_line(cx);
                cx.notify();
            }
            None => {}
        }
        true
    }

    /// The keyboard goes to the details; a narrow page shows them.
    pub(in crate::workspace) fn focus_name_details(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.names_tab() else {
            return;
        };
        if tab.selected.is_none() {
            return;
        }
        tab.in_details = true;
        let focus = tab.details_focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    /// A name of the list was pressed: a narrow page goes to its details.
    pub(super) fn show_name_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.names_tab() else {
            return;
        };
        if tab.single() {
            return self.focus_name_details(window, cx);
        }
        let focus = tab.list_focus.clone();
        window.focus(&focus, cx);
    }

    /// Back from the details to the list.
    pub(in crate::workspace) fn focus_names_list(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.names_tab() else {
            return;
        };
        tab.in_details = false;
        let focus = tab.list_focus.clone();
        window.focus(&focus, cx);
        self.show_chosen_line(cx);
        cx.notify();
    }
}

impl NamesTab {
    /// The line of the chosen name.
    fn name_line(&self, lines: &[Line], names: &Names) -> Option<usize> {
        let chosen = names.row(self.selected?)?.name.number;
        lines.iter().position(|line| match line {
            Line::Name(row, _) | Line::Asked(row) => names.rows[*row].name.number == chosen,
            Line::Group(..) | Line::More(_) => false,
        })
    }

    /// The line that the keyboard is on.
    fn line(&self, lines: &[Line], names: &Names) -> Option<usize> {
        let on = |line: &Line| match line {
            Line::Group(group, _) => self.heading == Some(Heading::Group(*group)),
            Line::More(_) => self.heading == Some(Heading::More),
            _ => false,
        };
        match self.heading {
            Some(_) => lines.iter().position(on),
            None => self.name_line(lines, names),
        }
    }
}

fn first_name(lines: &[Line], names: &Names) -> Option<Number> {
    lines.iter().find_map(|line| match line {
        Line::Name(row, _) | Line::Asked(row) => Some(names.rows[*row].name.number),
        Line::Group(..) | Line::More(_) => None,
    })
}

/// Reads the sentences of name `of` in `documents`, but for those that `old`
/// has.
fn read(
    vault: &Arc<Vault>,
    project: &str,
    of: Vec<Number>,
    documents: HashMap<String, u64>,
    old: Option<Read>,
    cx: &mut Context<Workspace>,
) -> Read {
    let mut sentences = HashMap::new();
    if let Some(mut old) = old {
        sentences = std::mem::take(&mut old.sentences);
        sentences.retain(|id, _| {
            documents.contains_key(id) && documents.get(id) == old.documents.get(id)
        });
    }
    let unread: Vec<String> = (documents.keys())
        .filter(|id| !sentences.contains_key(*id))
        .cloned()
        .collect();
    let task = cx.spawn({
        let (vault, project, of) = (vault.clone(), project.to_owned(), of.clone());
        async move |this, cx| {
            for id in unread {
                let read = cx.background_executor().spawn({
                    let (vault, project) = (vault.clone(), project.clone());
                    let (id, of) = (id.clone(), of.clone());
                    async move { crate::names::sentences(&vault, &project, &id, &of) }
                });
                let read = read.await.ok().flatten();
                let shown = this.update(cx, |this, cx| {
                    let mut all = this.names_tab().into_iter().flat_map(|tab| &mut tab.read);
                    if let Some(all) = all.find(|all| all.of == of) {
                        all.sentences.insert(id, read);
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    return;
                }
            }
        }
    });
    Read {
        of,
        documents,
        sentences,
        _task: task,
    }
}
