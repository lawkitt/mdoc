//! Parity: the objects the phones hold give the bytes the goldens under
//! `tests/fixtures/mobile-parity/` have, import → review → Copy for AI →
//! restore. The Swift parity suite reads the same ones; with
//! `MDOC_BLESS_PARITY=1` this test rewrites them.
use mdoc_ffi::{
    DocumentSession, Vault,
    document_session::{
        Candidate, Category, HandOff, ImportOptions, MentionState, ReviewAction, ReviewSnapshot,
    },
    text::TextRange,
    vault::{ReplyVault, SharedFrom},
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A scratch folder for one test's Vault, removed afterwards.
struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("mdoc-ffi-parity-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn vault(&self) -> (String, Vec<u8>) {
        (self.0.join("vault").display().to_string(), vec![42; 32])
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

fn captured() -> Vec<Captured> {
    let json = read(&repo().join("tests/fixtures/restore/claude-en/identities.json"));
    let list: serde_json::Value = serde_json::from_str(&json).unwrap();
    let one = |entry: &serde_json::Value| {
        let token = entry["category"].as_str().unwrap();
        let mut categories = mdoc_pii::Category::ALL.into_iter();
        let originals = entry["originals"].as_array().unwrap().iter();
        Captured {
            alias: entry["alias"].as_str().unwrap().to_string(),
            category: categories.find(|c| c.token() == token).unwrap(),
            originals: originals.map(|o| o.as_str().unwrap().into()).collect(),
        }
    };
    list.as_array().unwrap().iter().map(one).collect()
}

/// Every occurrence of each identity's originals, as a scan would report them,
/// in the identity's category.
fn candidates(text: &str, identities: &[Captured]) -> Vec<Candidate> {
    let mut found = Vec::new();
    for identity in identities {
        for original in &identity.originals {
            for (start, _) in text.match_indices(original.as_str()) {
                found.push(Candidate {
                    range: TextRange {
                        start: start as u64,
                        end: (start + original.len()) as u64,
                    },
                    category: Category::from(identity.category),
                    score: 0.9,
                });
            }
        }
    }
    found.sort_by_key(|one| (one.range.start, one.range.end));
    found
}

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
    let line = |m: &mdoc_ffi::document_session::Mention| {
        let (range, alias) = (m.range, m.alias.as_deref().unwrap_or("-"));
        let (state, original) = (m.state, &m.original);
        format!(
            "{}..{}\t{state:?}\t{alias}\t{original}\n",
            range.start, range.end
        )
    };
    snapshot.mentions.iter().map(line).collect()
}

/// `document` imported, its known names found, all replaced and copied for AI.
fn copied(session: &DocumentSession, document: &Path) -> (ReviewSnapshot, HandOff) {
    let path = document.display().to_string();
    let opened = (session.import_file(path, ImportOptions::default(), None)).unwrap();
    let found = candidates(&opened.text, &captured());
    assert!(found.len() > 20, "{} candidates", found.len());
    session.add_candidates(found).unwrap();
    let replaced = session.review(ReviewAction::ReplaceAll).unwrap();
    (replaced, session.hand_off().unwrap())
}

/// The demo's DOCX, converted in-process, reviewed with injected candidates
/// (no scan), replaced, copied for AI and restored.
#[test]
fn the_demo_docx_with_injected_candidates_matches_the_goldens() {
    let docx = repo().join("docs/product-media/Settlement agreement.docx");
    let scratch = Scratch::new("docx");
    let (root, key) = scratch.vault();
    let vault = Vault::open(root, key).unwrap();
    let session = DocumentSession::new(vault.clone());
    let opened = session
        .import_file(docx.display().to_string(), ImportOptions::default(), None)
        .unwrap();
    assert_eq!(opened.title, "Settlement agreement");
    golden("settlement-docx/markdown.md", &opened.text);
    let found = candidates(&opened.text, &captured());
    let proposed = session.add_candidates(found).unwrap();
    let is_proposed = |m: &mdoc_ffi::document_session::Mention| m.state == MentionState::Proposed;
    assert!(proposed.mentions.iter().all(is_proposed));
    golden("settlement-docx/candidates.tsv", &mentions(&proposed));
    let (replaced, copy) = copied(&session, &docx);
    golden("settlement-docx/replaced.tsv", &mentions(&replaced));
    golden("settlement-docx/copy-for-ai.md", &copy.text);

    // An AI that answers with the document itself gets the originals back.
    let (_, body) = copy.text.split_once("\n\n---\n\n").unwrap();
    let reply = format!("Summary of the agreement:\n\n{body}");
    let id = session.info().unwrap().vault_id.unwrap();
    let restored = vault.restore_text(SharedFrom::Document { id }, reply);
    let restored = restored.unwrap();
    assert_eq!(restored.unrecognised, 0);
    golden("settlement-docx/restored.md", &restored.text);
}

/// A real Claude round trip, captured on desktop
/// (`tests/fixtures/restore/claude-en`), with the aliases this Vault gives in
/// place of those the capture has: the reply restores to `expected.md` in the
/// app and in the Restore extension, before and after it is saved.
#[test]
fn the_captured_claude_round_trip_restores_through_the_vault() {
    let scratch = Scratch::new("claude");
    let (root, key) = scratch.vault();
    let vault = Vault::open(root.clone(), key.clone()).unwrap();
    let project = vault.create_project("Bennett".into()).unwrap().id;
    let session = DocumentSession::new(Arc::clone(&vault));
    let demo = repo().join("docs/product-media/Settlement agreement.md");
    let (replaced, copy) = copied(&session, &demo);
    session.move_in_vault(Some(project.clone())).unwrap();
    let id = session.save_into_vault().unwrap().id;
    let reopened = DocumentSession::new(Arc::clone(&vault));
    let snapshot = reopened.open_from_vault(id.clone()).unwrap();
    assert_eq!((snapshot.proposed, &snapshot.text), (0, &replaced.text));
    assert_eq!(reopened.hand_off().unwrap(), copy);

    let capture = repo().join("tests/fixtures/restore/claude-en");
    let mut reply = read(&capture.join("reply.md"));
    for name in captured() {
        let mut mentions = replaced.mentions.iter();
        let one = mentions.find(|one| name.originals.contains(&one.original));
        let alias = one.unwrap().alias.as_ref().unwrap();
        // No alias of the capture may be read as one of this Vault's.
        reply = reply.replace(&name.alias, &alias.replace('_', "\u{0}"));
    }
    let reply = reply.replace('\u{0}', "_");
    let expected = read(&capture.join("expected.md"));
    let from = SharedFrom::Document { id };
    let restored = vault.restore_text(from.clone(), reply.clone()).unwrap();
    assert_eq!(restored.text, expected);
    assert_eq!(restored.unrecognised, 0);

    let extension = ReplyVault::open(root, key).unwrap();
    let shown = extension.restore_text(from.clone(), reply.clone()).unwrap();
    assert_eq!(shown.text, expected);
    let places = extension.reply_places(reply.clone()).unwrap();
    assert_eq!(places, [SharedFrom::Project { id: project }]);
    let info = extension.save_reply(from, "Reply".into(), None, reply);
    vault.refresh().unwrap();
    let saved = vault.restore_reply(info.unwrap().id).unwrap();
    assert_eq!(saved.text, expected);
}
