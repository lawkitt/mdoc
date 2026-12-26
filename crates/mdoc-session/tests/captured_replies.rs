//! Real answers of ChatGPT and Claude read whole: `tests/fixtures/restore`.
#[allow(dead_code)]
mod common;

use common::Folder;
use mdoc_pii::{Category, Detection, Recognizer, rules::Way};
use mdoc_session::{
    open::{Looked, OpenDocument},
    text::RestoredReply,
};
use mdoc_store::lists::Lists;
use mdoc_vault::{DocumentOrigin, NewDocument, SharedFrom, SourceKind, Vault};
use std::{
    collections::{BTreeMap, HashSet},
    ops::Range,
    path::Path,
};

/// `text` with each alias in it that `to` has another word for, and where
/// those words are, with the alias that stood there.
fn with(text: &str, to: &BTreeMap<String, String>) -> (String, Vec<(Range<usize>, String)>) {
    let part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let (mut out, mut put, mut rest) = (String::new(), Vec::new(), text);
    while let Some(at) = rest.find(part) {
        let end = rest[at..].find(|c| !part(c)).map_or(rest.len(), |n| at + n);
        let word = &rest[at..end];
        out += &rest[..at];
        let from = out.len();
        out += to.get(word).map_or(word, String::as_str);
        if to.contains_key(word) {
            put.push((from..out.len(), word.to_owned()));
        }
        rest = &rest[end..];
    }
    (out + rest, put)
}

/// The document that was sent is sent again, and its answer comes back with
/// the aliases it has here.
fn restored(capture: &Path) -> RestoredReply {
    let read = |file: &str| std::fs::read_to_string(capture.join(file)).unwrap();
    let names: serde_json::Value = serde_json::from_str(&read("identities.json")).unwrap();
    let names = names.as_array().unwrap().iter();
    let word = |value: &serde_json::Value| value.as_str().unwrap().to_owned();
    let (words, categories): (BTreeMap<_, _>, BTreeMap<_, _>) = names
        .map(|name| {
            let category = word(&name["category"]);
            let category = Category::ALL.iter().find(|c| c.token() == category);
            let alias = word(&name["alias"]);
            let first = word(&name["originals"][0]);
            ((alias.clone(), first), (alias, *category.unwrap()))
        })
        .unzip();
    let sent = read("sent.md");
    let (_, sent) = sent.split_once("\n\n---\n\n").expect("a note");
    let (text, places) = with(sent, &words);

    let folder = Folder::new();
    let vault = Vault::open(&folder.0, &[7; 32]).unwrap();
    let new = NewDocument {
        project: None,
        title: "Settlement".into(),
        source_kind: SourceKind::Markdown,
        origin: DocumentOrigin::Ordinary,
        markdown: text,
    };
    let id = vault.create_document(new).unwrap().id;
    let mut open = OpenDocument::open(&vault, &id).unwrap();
    let found = (places.iter())
        .map(|(range, alias)| Detection {
            range: range.clone(),
            category: categories[alias],
            score: 1.,
            recognizer: Recognizer::Model,
        })
        .collect();
    let scan = open.whole();
    let (lists, skip) = (Lists::default(), HashSet::new());
    let read_by = open
        .look()
        .read(&scan, found, Looked::Through, &lists, &skip);
    assert!(open.take_scan(read_by.unwrap()));
    open.replace_all(Some(&vault), None).unwrap();
    let copy = open.let_out(&vault, &Way::CopyForAi, None).unwrap().answer;

    // Each alias of then stands where one of now does.
    let given = open.state().places.iter().map(|place| place.range.clone());
    let given: Vec<_> = given.map(|range| copy[range].to_owned()).collect();
    assert_eq!(given.len(), places.len(), "each place is replaced");
    let mut now = BTreeMap::new();
    for ((_, then), given) in places.into_iter().zip(given) {
        let one = now.entry(then).or_insert_with(|| given.clone());
        assert_eq!(*one, given, "one name, one alias");
    }
    let (answer, _) = with(&read("reply.md"), &now);
    let from = SharedFrom::Document(id);
    let (reply, mut known) = (vault.receive_reply(&from, "Reply".into(), None, &answer)).unwrap();
    RestoredReply::of(&mut known, &reply.open())
}

#[test]
fn captured_replies_restore_completely() {
    let all = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/restore");
    let all = std::fs::read_dir(all).unwrap();
    let captures: Vec<_> = (all.map(|entry| entry.unwrap().path()))
        .filter(|path| path.is_dir())
        .collect();
    assert!(captures.len() >= 4, "the four captures");
    for capture in captures {
        let name = capture.display();
        let restored = restored(&capture);
        let expected = std::fs::read_to_string(capture.join("expected.md")).unwrap();
        assert_eq!(restored.text, expected, "{name}");
        assert!(restored.unresolved.is_empty(), "{name}");
    }
}
