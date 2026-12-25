//! The sample (#1437): the fictional settlement agreement of
//! `docs/product-media`, kept in a Project of its own with its names
//! already replaced and one saved reply, so the whole loop works before
//! the detection model arrives. Its document's origin marks it: it never
//! needs review, and its Project goes as one unit.

use mdoc_pii::{
    Category, Detection, Recognizer,
    rules::{Refused, Way},
};
use mdoc_session::open::{Looked, OpenDocument, Undone};
use mdoc_vault::{
    DocumentOrigin, DocumentSummary, NewDocument, NewProject, SharedFrom, SourceKind, Vault,
};
use std::ops::Range;

/// The agreement as stored in the repository: fictional people, companies,
/// addresses and numbers.
const AGREEMENT: &str = include_str!("../../../../docs/product-media/Settlement agreement.md");

/// The sample's document title, and its Project's name: different, so
/// the breadcrumb shows which is which.
pub(in crate::workspace) const TITLE: &str = "Settlement agreement";
pub(in crate::workspace) const PROJECT: &str = "Employment dispute";
/// The guide's last step, on the sample's reply page.
pub(in crate::workspace) const RESTORED: &str =
    "mdoc restored the original names in this sample reply. You're ready to try your own document.";
pub(in crate::workspace) const ADD_DOCUMENT: &str = "Add document";
/// Its Project's tag, its card's way in, and its menu's way out.
pub(in crate::workspace) const TAG: &str = "Sample";
pub(in crate::workspace) const TRY: &str = "Try the sample";
pub(in crate::workspace) const REMOVE: &str = "Remove sample";

/// Its names, each with every wording the text uses, longest first within
/// a name; the person's alias comes first so the reply can name her.
const NAMES: &[(Category, &[&str])] = &[
    (
        Category::Person,
        &["Ms Maya Bennett", "Ms Bennett", "Maya", "Mia"],
    ),
    (Category::Person, &["Daniel Bennett"]),
    (Category::Person, &["Priya Shah"]),
    (Category::Organization, &["Harrow & Finch Ltd"]),
    (Category::Organization, &["Elm Row Legal LLP"]),
    (Category::Address, &["7 Coopers Yard, Bristol BS1 9ZX"]),
    (
        Category::Address,
        &["Flat 3, 41 Larch Road, Bristol BS6 9ZY"],
    ),
    (Category::Date, &["14 March 1988"]),
    (Category::Identity, &["QQ 12 34 56 C"]),
    (Category::CaseNumber, &["6001842/2026"]),
    (Category::Email, &["maya.bennett@example.com"]),
    (Category::Phone, &["07700 900461"]),
];

/// The saved reply, as an AI would write it, `{n}` standing for the alias
/// of `NAMES[n]`.
const REPLY: &str = "Here is a short summary of the agreement.\n\n\
- {3} will pay {0} £18,500 within 14 days of receiving the signed agreement.\n\
- {0} will withdraw claim {9} within seven days of the payment.\n\
- {0} may tell only {1}, her advisers and anyone the law requires about the terms.\n\
- {0} confirms she took advice from {2} of {4}.\n\n\
One point to check: the agreement gives no date for the agreed reference.";

/// The Projects among `documents` whose every document is the sample's.
pub(in crate::workspace) fn sample_only(
    documents: &[DocumentSummary],
) -> std::collections::HashSet<String> {
    let mut samples = std::collections::HashSet::new();
    let mut theirs = std::collections::HashSet::new();
    for summary in documents {
        if let Some(project) = &summary.project {
            if is_sample(summary) {
                samples.insert(project.clone());
            } else {
                theirs.insert(project.clone());
            }
        }
    }
    &samples - &theirs
}

/// Whether `summary` is the sample's document.
pub(in crate::workspace) fn is_sample(summary: &DocumentSummary) -> bool {
    summary.origin == DocumentOrigin::Sample
}

impl super::Workspace {
    /// The Projects that hold the sample and nothing else: one document
    /// of the user's makes a Project theirs (review of #1925, finding 1).
    pub(in crate::workspace) fn sample_projects(&self) -> std::collections::HashSet<String> {
        let documents = (self.vault.vault()).map_or_else(Vec::new, |vault| vault.documents());
        sample_only(&documents)
    }

    /// The sample's document in Project `project`.
    pub(in crate::workspace) fn sample_document(
        &self,
        project: &str,
    ) -> Option<mdoc_store::document_id::VaultId> {
        let vault = self.vault.vault()?;
        (vault.documents_in(Some(project)).into_iter())
            .find(is_sample)
            .and_then(|summary| mdoc_store::document_id::VaultId::parse(&summary.id))
    }

    /// At the head of the writer's queue: a Vault with nothing in it gets
    /// the sample, and the window its Project.
    pub(in crate::workspace) fn run_sample(&mut self, cx: &mut gpui::Context<Self>) {
        let Some(vault) = self.vault.vault().cloned() else {
            return;
        };
        if !(vault.documents().is_empty() && vault.projects().is_empty()) {
            return;
        }
        match seed(&vault).and_then(|id| vault.project(&id).map_err(|e| e.to_string())) {
            Ok(project) => self.projects.put(project),
            Err(error) => self.notices.post(error),
        }
        cx.notify();
    }

    /// Remove sample: its Project, document and reply go together, with no
    /// question, as nothing in them is the user's.
    pub(in crate::workspace) fn remove_sample(
        &mut self,
        project: String,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        // No longer only the sample, or with replies of the user's: asked as
        // any Project is.
        if !self.sample_projects().contains(&project) || self.own_replies(&project).len() > 1 {
            self.delete_project(project, window, cx);
            return;
        }
        let members = self.project_members(&project);
        self.forget_project(
            &project,
            mdoc_vault::ProjectDocuments::Delete,
            members,
            window,
            cx,
        );
    }
}

/// Where `text` has each of `NAMES`, never overlapping: at each place the
/// longest wording wins.
fn occurrences(text: &str) -> Vec<Vec<Range<usize>>> {
    let mut wordings: Vec<(&str, usize)> = (NAMES.iter().enumerate())
        .flat_map(|(name, (_, words))| words.iter().map(move |word| (*word, name)))
        .collect();
    wordings.sort_by_key(|(word, _)| std::cmp::Reverse(word.len()));
    let boundary = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    let mut found = vec![Vec::new(); NAMES.len()];
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let hit = wordings.iter().find(|(word, _)| {
            rest.starts_with(word)
                && boundary(text[..at].chars().next_back())
                && boundary(rest[word.len()..].chars().next())
        });
        match hit {
            Some((word, name)) => {
                found[*name].push(at..at + word.len());
                at += word.len();
            }
            None => at += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    found
}

/// Keep the sample in `vault`: its Project, its names, its document with
/// every name replaced, and its reply. Its Project's id.
pub(in crate::workspace) fn seed(vault: &Vault) -> Result<String, String> {
    let error = |e: &dyn std::fmt::Display| e.to_string();
    let project = vault
        .create_project(NewProject {
            name: PROJECT.into(),
            colour: None,
            pinned: false,
        })
        .map_err(|e| error(&e))?;
    let document = vault
        .create_document(NewDocument {
            project: Some(project.id.clone()),
            title: TITLE.into(),
            source_kind: SourceKind::Markdown,
            origin: DocumentOrigin::Sample,
            markdown: AGREEMENT.into(),
        })
        .map_err(|e| error(&e))?;
    let refused = |undone: Undone| format!("{:?}", undone.why);
    let mut open = OpenDocument::open(vault, &document.id).map_err(|e| error(&e))?;
    // Its names are known, so it is ready to copy for AI with no model: the
    // full ones as found, the other wordings as the user would choose them.
    let scan = open.whole();
    let places = occurrences(AGREEMENT);
    let is_full = |name: usize, at: &Range<usize>| AGREEMENT[at.clone()] == *NAMES[name].1[0];
    let found = (NAMES.iter().zip(&places).enumerate()).flat_map(|(name, ((category, _), at))| {
        let full = at.iter().filter(move |at| is_full(name, at));
        full.map(|at| Detection {
            range: at.clone(),
            category: *category,
            score: 1.,
            recognizer: Recognizer::Model,
        })
    });
    let (found, lists, skip) = (found.collect(), Default::default(), Default::default());
    let scanned = (open.look()).read(&scan, found, Looked::Through, &lists, &skip);
    open.take_scan(scanned.ok_or("the text is the scanned one")?);
    let numbers = open
        .act(Some(vault), |p, d| {
            let mut numbers = Vec::new();
            for (name, (_, wordings)) in NAMES.iter().enumerate() {
                let mut full = p.proposals(d);
                full.retain(|one| one.words == wordings[0]);
                p.accept(d, &full)?;
                let mut replaced = d.state.places.iter();
                let place = replaced.find(|one| one.words.as_deref() == Some(wordings[0]));
                let number = place.ok_or(Refused::Missing)?.number;
                let others = places[name].iter().filter(|at| !is_full(name, at));
                let shown = |at: &Range<usize>| d.state.shown(&d.state.of_real(at));
                let others: Vec<_> = others.map(shown).collect();
                p.assign(d, &others, number)?;
                numbers.push(number);
            }
            Ok(numbers)
        })
        .map_err(refused)?
        .answer;
    open.save(vault).map_err(refused)?;
    // Copied for AI once: the reply reads only names that a copy carried.
    (open.let_out(vault, &Way::CopyForAi, None)).map_err(refused)?;
    let mut reply = REPLY.to_string();
    for (n, number) in numbers.iter().enumerate() {
        let alias = open.names().alias(*number).ok_or("no alias")?;
        reply = reply.replace(&format!("{{{n}}}"), &alias);
    }
    let from = SharedFrom::Project(project.id.clone());
    (vault.receive_reply(&from, format!("Reply to {TITLE}"), None, &reply))
        .map_err(|e| error(&e))?;
    Ok(project.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdoc_session::open::OpenReply;

    /// Every name in the agreement is replaced, so nothing real is left
    /// for the sample to leak (#1437).
    #[test]
    fn the_sample_keeps_no_name_in_its_text() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path().to_path_buf(), &[3; 32]).unwrap();
        let project = seed(&vault).unwrap();
        let documents = vault.documents();
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].project.as_deref(), Some(project.as_str()));
        let stored = vault.document(&documents[0].id).unwrap();
        for (_, words) in NAMES {
            for word in *words {
                assert!(!stored.markdown.contains(word), "{word} is left");
            }
        }
        let mut open = OpenDocument::open(&vault, &documents[0].id).unwrap();
        assert!(open.ready().is_ok(), "it can go to an AI app");
        let replies = vault.replies();
        assert_eq!(replies.len(), 1);
        let mut reply = OpenReply::open(&vault, &replies[0].id).unwrap();
        assert!(reply.restored().text.contains("Ms Maya Bennett"));
    }
}
