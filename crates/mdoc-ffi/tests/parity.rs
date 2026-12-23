//! Parity: the same document and candidates give the same bytes
//! through the FFI objects as through the desktop's GUI-free path, import →
//! review → Copy for AI → restore. The goldens under
//! `tests/fixtures/mobile-parity/` are the Swift parity suite's too; with
//! `MDOC_BLESS_PARITY=1` this test rewrites them.
use mdoc_ffi::{
    DocumentSession, Vault,
    document_session::{Candidate, Category, ImportOptions, MentionState, ReviewSnapshot},
    text::TextRange,
    vault::{ReplyVault, SharedFrom},
};
use mdoc_history::{EditorTransaction, HistoryChange, SourceEdit};
use mdoc_pii::{Detection, Recognizer, Review, restore::RestoreMap};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

const KEY: [u8; 32] = [42; 32];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A scratch folder for one test's library, removed afterwards.
struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("mdoc-ffi-parity-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// One name of a captured reply's `identities.json`
/// (tests/fixtures/restore/README.md).
struct Captured {
    alias: String,
    category: mdoc_pii::Category,
    originals: Vec<String>,
}

/// A captured reply's `identities.json`.
fn identities(json: &str) -> Vec<Captured> {
    let list: serde_json::Value = serde_json::from_str(json).unwrap();
    list.as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            let token = entry["category"].as_str().unwrap();
            Captured {
                alias: entry["alias"].as_str().unwrap().to_string(),
                category: *mdoc_pii::Category::ALL
                    .iter()
                    .find(|c| c.token() == token)
                    .unwrap(),
                originals: entry["originals"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|o| o.as_str().unwrap().to_string())
                    .collect(),
            }
        })
        .collect()
}

/// `names` as a document brings them, under their aliases: each full name as
/// mdoc found it, its other wordings joined to it by the user's review. No
/// scan reads "Mia" as Maya Bennett, or guesses whose "Ms Bennett" is beside
/// Daniel Bennett (#2097).
fn incoming(names: &[Captured]) -> mdoc_vault::names::Incoming {
    let names = (names.iter())
        .map(|name| {
            let words: Vec<&str> = name.originals.iter().map(String::as_str).collect();
            let mut name = mdoc_vault::names::IncomingName::new(&name.alias, name.category, &words);
            for joined in name.wordings.iter_mut().skip(1) {
                joined.by = mdoc_pii::names::By::Chosen;
            }
            name
        })
        .collect();
    mdoc_vault::names::Incoming {
        names,
        ..Default::default()
    }
}

/// The names `names` in `review`'s door, under their aliases, and their
/// wordings in `source` proposed, as desktop opens a Project member.
fn propose_names(review: &mut Review, names: &[Captured], source: &str) {
    let mut table = mdoc_vault::NamesTable::default();
    mdoc_vault::names::admit(&incoming(names), &mut table, &mut Default::default()).unwrap();
    mdoc_vault::MemoryNames::of(table).attach(review);
    review.propose_known(source);
}

// ---- The desktop's GUI-free path ------------------------------------------

/// What desktop Apply does to the review and text: pending plans as one
/// editor step, then the review follows the transaction and commits the
/// replacements (`src/pii/ui.rs` `commit_plans`, `apply_aliases`).
fn desktop_apply_all(review: &mut Review, source: &str, history: u64) -> String {
    let mut plans = review.alias_corrections(source).unwrap();
    plans.extend(review.pending_plans(source, &HashMap::new()).unwrap());
    plans.sort_by_key(|p| p.range.start);
    let added = review.prepare_replacements(&plans);
    let mut text = source.to_string();
    for plan in plans.iter().rev() {
        text.replace_range(plan.range.clone(), &plan.after);
    }
    review.on_transaction(
        &EditorTransaction {
            revision: history,
            changes: vec![HistoryChange {
                copies: vec![],
                before: history - 1,
                after: history,
                edits: plans
                    .iter()
                    .map(|p| SourceEdit {
                        range: p.range.clone(),
                        new_len: p.after.len(),
                    })
                    .collect(),
            }],
            retained: vec![history - 1, history],
        },
        &text,
    );
    review.commit_replacements(history, added);
    review.refresh(&text);
    text
}

/// Desktop Copy for AI (`src/pii/ui/restore.rs` `copy_for_ai`): the note
/// naming the first two distinct applied aliases, then the editor text.
fn desktop_copy_for_ai(review: &Review, text: &str) -> String {
    mdoc_pii::handoff::for_ai(text, review.applied().iter().map(|a| a.step.after.as_ref()))
}

// ---- Goldens --------------------------------------------------------------

fn golden(name: &str, actual: &str) {
    let path = repo().join("tests/fixtures/mobile-parity").join(name);
    if std::env::var_os("MDOC_BLESS_PARITY").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    assert!(
        read(&path) == actual,
        "{name} differs from its golden; rerun with MDOC_BLESS_PARITY=1 after checking why"
    );
}

/// Mentions as the goldens list them: range, state, alias, original.
fn mentions(snapshot: &ReviewSnapshot) -> String {
    snapshot
        .mentions
        .iter()
        .map(|m| {
            format!(
                "{}..{}\t{:?}\t{}\t{}\n",
                m.range.start,
                m.range.end,
                m.state,
                m.alias.as_deref().unwrap_or("-"),
                m.original
            )
        })
        .collect()
}

/// Every whole occurrence of each identity's originals, as a scan would
/// report them, in the identity's category.
fn candidates(
    text: &str,
    identities: &[Captured],
) -> Vec<(std::ops::Range<usize>, mdoc_pii::Category)> {
    let mut found = Vec::new();
    for identity in identities {
        for original in &identity.originals {
            for (start, _) in text.match_indices(original.as_str()) {
                found.push((start..start + original.len(), identity.category));
            }
        }
    }
    found.sort_by_key(|(range, _)| (range.start, range.end));
    found
}

// ---- Tests ----------------------------------------------------------------

/// The demo's DOCX, converted in-process, reviewed with injected candidates
/// (no scan), replaced, copied for AI and restored: the FFI objects and the
/// desktop's GUI-free path give the same bytes, and those are the goldens.
#[test]
fn the_demo_docx_with_injected_candidates_matches_desktop_and_goldens() {
    let docx = repo().join("docs/product-media/Settlement agreement.docx");
    let mapping = identities(&read(
        &repo().join("tests/fixtures/restore/claude-en/identities.json"),
    ));

    let session = DocumentSession::new();
    let opened = session
        .import_file(docx.display().to_string(), ImportOptions::default(), None)
        .unwrap();
    let markdown =
        mdoc_import::import::prepare_cancellable(&docx, None, None, false, &AtomicBool::new(false))
            .unwrap()
            .markdown;
    assert_eq!(opened.text, markdown, "conversion differs from desktop's");
    assert_eq!(opened.title, "Settlement agreement");
    golden("settlement-docx/markdown.md", &markdown);

    let found = candidates(&markdown, &mapping);
    assert!(found.len() > 20, "{} candidates", found.len());
    let snapshot = session
        .add_candidates(
            found
                .iter()
                .map(|(range, category)| Candidate {
                    range: TextRange {
                        start: range.start as u64,
                        end: range.end as u64,
                    },
                    category: Category::from(*category),
                    score: 0.9,
                })
                .collect(),
        )
        .unwrap();
    assert!(
        snapshot
            .mentions
            .iter()
            .all(|m| m.state == MentionState::Proposed)
    );
    golden("settlement-docx/candidates.tsv", &mentions(&snapshot));
    let replaced = session.replace_all().unwrap();
    golden("settlement-docx/replaced.tsv", &mentions(&replaced));
    let copied = session.copy_for_ai().unwrap();
    golden("settlement-docx/copy-for-ai.md", &copied);

    // The desktop's GUI-free path on the same input.
    let mut review = Review::default();
    review.refresh(&markdown);
    review
        .ingest(
            &markdown,
            found
                .iter()
                .map(|(range, category)| Detection {
                    range: range.clone(),
                    category: *category,
                    score: 0.9,
                    recognizer: Recognizer::Model,
                })
                .collect(),
        )
        .unwrap();
    assert_eq!(review.remaining(), snapshot.proposed as usize);
    let text = desktop_apply_all(&mut review, &markdown, 1);
    assert_eq!(text, replaced.text);
    assert_eq!(desktop_copy_for_ai(&review, &text), copied);

    // An AI that answers with the document itself gets every original back;
    // "Maya" alone joined her full name, so it comes back as that.
    let (_, body) = copied.split_once("\n\n---\n\n").unwrap();
    let reply = format!("Summary of the agreement:\n\n{body}");
    let desktop = RestoreMap::from_names(review.names().names()).restore_in_place(&reply);
    assert_eq!(
        desktop.text,
        format!(
            "Summary of the agreement:\n\n{}",
            markdown.replacen("Maya brought", "Maya Bennett brought", 1)
        )
    );
    golden("settlement-docx/restored.md", &desktop.text);
    // The phone restores it through its Vault, by the copy it recorded,
    // exactly as desktop does.
    let scratch = Scratch::new("docx-vault");
    let vault = Vault::open(scratch.0.join("vault").display().to_string(), KEY.to_vec()).unwrap();
    let saved = session.save_into_vault(vault.clone()).unwrap();
    let copy = session.read_copy(vault.clone(), copied.clone()).unwrap();
    session.write_copy(vault.clone(), copy.unwrap()).unwrap();
    let from = SharedFrom::Document { id: saved.id };
    let restored = vault.restore_text(from, reply).unwrap();
    assert_eq!(restored.text, desktop.text);
    assert_eq!(restored.values, desktop.values as u64);
    assert_eq!(restored.unrecognised, 0);
}

// ---- Through the Vault ----------------------------------------------------

/// The Vault's handle for a parity test, its Project `names` made with
/// `mdoc_vault` directly, as desktop will save them.
fn vault_with_project(scratch: &Scratch, names: &[Captured]) -> (Arc<Vault>, String) {
    let root = scratch.0.join("vault");
    let project = {
        let store = mdoc_vault::Vault::open(&root, &KEY).unwrap();
        let project = store
            .create_project(mdoc_vault::NewProject {
                name: "Bennett".into(),
                ..Default::default()
            })
            .unwrap();
        let owner = mdoc_vault::Owner::Project(project.id.clone());
        store.admit_new(&owner, &incoming(names)).unwrap();
        project.id
    };
    let vault = Vault::open(root.display().to_string(), KEY.to_vec()).unwrap();
    (vault, project)
}

/// A real Claude round trip, captured on desktop
/// (`tests/fixtures/restore/claude-en`): the document joins a Project in
/// the Vault holding the reviewed names, is saved there and opened again
/// by id, and Copy for AI and the Vault's outbound text give exactly what
/// desktop put on the clipboard (`sent.md`), under today's note. The reply restores to
/// `expected.md` through the session (desktop's reply box) and through the
/// Restore extension's `ReplyVault`, before and after it is saved.
#[test]
fn the_captured_claude_round_trip_matches_desktop_through_the_vault() {
    let scratch = Scratch::new("claude-vault");
    let capture = repo().join("tests/fixtures/restore/claude-en");
    let mapping = identities(&read(&capture.join("identities.json")));
    let (vault, project) = vault_with_project(&scratch, &mapping);
    let demo = repo().join("docs/product-media/Settlement agreement.md");

    let session = DocumentSession::new();
    session
        .import_file(demo.display().to_string(), ImportOptions::default(), None)
        .unwrap();
    session
        .join_project(vault.clone(), project.clone())
        .unwrap();
    // As a scan that finds no other name: Ready needs one.
    session.add_candidates(Vec::new()).unwrap();
    assert_eq!(session.replace_all().unwrap().proposed, 0);
    // The capture keeps the note it was sent with; Copy for AI gives today's
    // note (pinned in `mdoc_pii::handoff`) before the same text (#1315).
    let captured = read(&capture.join("sent.md"));
    let (_, body) = captured.split_once("\n\n---\n\n").unwrap();
    let sent = mdoc_pii::handoff::note_for(["REDACTED_1", "ORG_1"]) + body;
    assert_eq!(session.copy_for_ai().unwrap(), sent);
    let saved = session.save_into_vault(vault.clone()).unwrap();
    assert_eq!(saved.project.unwrap().id, project);

    let reopened = DocumentSession::new();
    let snapshot = reopened
        .open_from_vault(vault.clone(), saved.id.clone())
        .unwrap();
    assert_eq!(snapshot.proposed, 0);
    assert_eq!(snapshot.text, sent.split_once("\n\n---\n\n").unwrap().1);
    assert_eq!(reopened.copy_for_ai().unwrap(), sent);
    assert_eq!(vault.text_for_ai(saved.id.clone()).unwrap(), sent);

    let source = read(&demo);
    let mut review = Review::default();
    let exported = vault.project_page(project).unwrap().names;
    assert_eq!(exported.len(), mapping.len());
    propose_names(&mut review, &mapping, &source);
    let text = desktop_apply_all(&mut review, &source, 1);
    assert_eq!(desktop_copy_for_ai(&review, &text), sent);
    let reply = read(&capture.join("reply.md"));
    let expected = read(&capture.join("expected.md"));
    let desktop = RestoreMap::from_names(review.names().names()).restore_in_place(&reply);
    assert_eq!(desktop.text, expected);
    // The copy for AI above was recorded: the reply reads by it.
    let from = SharedFrom::Document {
        id: saved.id.clone(),
    };
    let restored = vault.restore_text(from, reply.clone()).unwrap();
    assert_eq!(restored.text, expected);
    assert_eq!(restored.values, desktop.values as u64);
    assert_eq!(restored.unrecognised, 0);

    // The Restore extension's handle on the same folder, before and after
    // the reply is saved.
    let extension =
        ReplyVault::open(scratch.0.join("vault").display().to_string(), KEY.to_vec()).unwrap();
    let from = SharedFrom::Document { id: saved.id };
    let shown = extension.restore_text(from.clone(), reply.clone()).unwrap();
    assert_eq!(shown.text, expected);
    let info = extension
        .save_reply(from, "Reply".into(), None, reply)
        .unwrap();
    vault.refresh().unwrap();
    assert_eq!(vault.restore_reply(info.id).unwrap().text, expected);
}
