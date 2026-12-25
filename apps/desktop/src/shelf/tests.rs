use super::*;
use crate::review::shown::Shown;
use mdoc_pii::Category;
use mdoc_session::open::OpenDocument;
use mdoc_vault::{DocumentOrigin, NewDocument, SourceKind, Vault};
use std::time::SystemTime;

/// A stored letter that says `text`, every name in it replaced.
fn letter(text: &str) -> OpenDocument {
    let folder = tempfile::tempdir().unwrap();
    let vault = Vault::open(folder.path(), &[1; 32]).unwrap();
    let new = NewDocument {
        project: None,
        title: "Letter".into(),
        source_kind: SourceKind::Markdown,
        origin: DocumentOrigin::Ordinary,
        markdown: text.into(),
    };
    let id = vault.create_document(new).unwrap().id;
    let mut open = OpenDocument::open(&vault, &id).unwrap();
    let names = [
        ("Anna Petrova", Category::Person),
        ("Northwind Ltd", Category::Organization),
    ];
    crate::review::scan::scanned(&mut open, &names);
    open.replace_all(Some(&vault), None).unwrap();
    open.asks();
    open
}

fn shown(open: &mut OpenDocument) -> Shown {
    open.asks();
    Shown::of(open, 0)
}

fn row(title: &str, open: &mut OpenDocument) -> ShelfDocument {
    let about = About {
        key: ShelfKey::Tab(1),
        title,
        project: None,
        edited: SystemTime::now(),
        checking: false,
        neutral: &|| "Document".into(),
    };
    let shown = shown(open);
    ShelfDocument::of(open, &shown, about).expect("somebody is replaced in it")
}

/// A name that Markdown or a line's end splits is not in the preview.
#[test]
fn a_preview_never_shows_a_name() {
    for text in [
        "Anna Petrova signed the agreement with Northwind Ltd today.",
        "Anna **Petrova** signed the agreement with Northwind Ltd today.",
        "Signed by *Anna* Petrova for Northwind Ltd on the day.",
        "Northwind Ltd met [Anna **Petrova**](https://example.test) about the agreement today.",
        "Northwind Ltd met [Anna&#32;Petrova](https://example.test) about the agreement today.",
        "Northwind Ltd met Anna \u{a0}**Petrova** about the agreement today.",
        "Northwind Ltd signed the agreement for Ann&#97;\nPetrova today.",
        "> Northwind Ltd signed the agreement for Anna\n> Petrova today.",
        "Northwind Ltd met Anna **Petrova\nat the office** yesterday.",
        "Northwind Ltd met Anna\\\nPetrova about the agreement today.",
        "Northwind Ltd met Anna<br>\nPetrova about the agreement today.",
        "Northwind Ltd met Anna<wbr>Petrova about the agreement today.",
    ] {
        let mut open = letter(&format!("# Anna Petrova\n\n{text}"));
        let shown = shown(&mut open);
        let preview = preview_lines(&open, &shown);
        let preview = preview.map(|preview| preview.text).unwrap_or_default();
        for part in ["Anna", "Petrova", "**", "&#"] {
            assert!(!preview.contains(part), "{text:?}: {preview}");
        }
        if !text.contains("<wbr>") {
            assert!(preview.contains("PERSON_"), "{text:?}: {preview}");
        }
    }
}

/// A paragraph cut short may end in half a name: it shows only when its
/// text runs well past the preview, so that end is never in sight.
#[test]
fn a_paragraph_cut_short_never_shows_its_end() {
    let link = format!("[x](https://example.com/{})", "a".repeat(300));
    let mut text = String::from("The buyer signed the agreement today.\n\n");
    while text.len() < 2 * PARAGRAPH_BYTES {
        text.push_str(&link);
        text.push('\n');
    }
    // Mostly hidden link targets: too little text shows, so only the
    // paragraph before it does, and the preview says there is more.
    let open = OpenDocument::new(text);
    let preview = preview_lines(&open, &Shown::default()).unwrap();
    assert_eq!(preview.text, "The buyer signed the agreement today.…");
}

/// Nor does a row's title show one, joined to other letters or written
/// another way (#1913).
#[test]
fn a_title_never_shows_a_name() {
    let mut open = letter("Anna Petrova met Northwind Ltd.");
    for (title, said) in [
        ("Northwind Ltd notes.md", "northwind"),
        ("Anna Petrova2026.md", "petrova"),
        ("Anna&#32;Petrova.md", "petrova"),
        ("Anna\u{200B}Petrova.md", "petrova"),
        ("ANNA PETROVA.md", "petrova"),
        ("Anna_Petrova contract.md", "petrova"),
        ("annapetrova-2026.md", "petrova"),
        ("Anna&nbsp;Petrova.md", "petrova"),
    ] {
        let shown = row(title, &mut open).title;
        assert!(!shown.to_lowercase().contains(said), "{title}: {shown}");
    }
    assert!(row("Lease.md", &mut open).title == "Lease.md");
}

#[test]
fn exports_are_private_fresh_files_cleared_at_quit() {
    let dir = tempfile::tempdir().unwrap();
    let ready = row(
        "Anna Petrova.md",
        &mut letter("Anna Petrova met Northwind Ltd."),
    );
    let exports = ShelfExports::create_in(dir.path()).unwrap();
    let first = exports.export(&ready, "PERSON_1 wrote.").unwrap();
    let second = exports.export(&ready, "PERSON_1 wrote.").unwrap();
    assert_ne!(first, second, "every drag writes a fresh export");
    // One name in folders of their own: the drags don't collide.
    assert_eq!(first.file_name(), second.file_name());
    assert_dated(&first.file_name().unwrap().to_string_lossy());
    assert!(first.starts_with(exports.root()));
    assert_eq!(std::fs::read_to_string(&first).unwrap(), "PERSON_1 wrote.");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(exports.root()), 0o700);
        assert_eq!(mode(&first), 0o600);
    }
    exports.clear();
    assert!(!first.exists() && !second.exists());
    assert!(
        exports.root().exists(),
        "the folder stays until the process ends"
    );
    let root = exports.root().to_path_buf();
    drop(exports);
    assert!(!root.exists());
}

#[test]
fn a_launch_removes_exports_a_crashed_process_left() {
    let dir = tempfile::tempdir().unwrap();
    let live = ShelfExports::create_in(dir.path()).unwrap();
    // A folder whose owner is gone: its lock file is not held.
    let stale = dir.path().join("mdoc-shelf-1-1");
    std::fs::create_dir(&stale).unwrap();
    std::fs::write(stale.join(".lock"), "").unwrap();
    std::fs::write(stale.join("PERSON_1.md"), "left behind").unwrap();
    let other = dir.path().join("unrelated");
    std::fs::create_dir(&other).unwrap();
    let next = ShelfExports::create_in(dir.path()).unwrap();
    assert!(!stale.exists());
    assert!(live.root().exists(), "a running process keeps its folder");
    assert!(other.exists());
    drop(next);
    drop(live);
}

/// No shelf file name holds a word of the title, whether the Vault gave one or
/// not (#1208).
#[test]
fn no_file_name_holds_a_word_of_the_title() {
    let mut open = letter("Anna Petrova met Northwind Ltd.");
    for title in TITLES {
        let unnamed = row(title, &mut open);
        let mut named = row(title, &mut open);
        named.set_share_name(Some("Document 3 \u{2013} 2026-11-25".into()));
        for name in [unnamed.file_name(), named.file_name()] {
            assert_eq!(title_words_in(&name, title), Vec::<String>::new(), "{name}");
            assert!(
                name.ends_with(".md") && !name.contains(['/', ':']),
                "{name}"
            );
        }
        assert_eq!(named.file_name(), "Document 3 \u{2013} 2026-11-25.md");
        assert_dated(&unnamed.file_name());
    }
}

/// `name` is "Document – <a UTC day>.md", whatever day it is now.
fn assert_dated(name: &str) {
    let day = (name.strip_prefix("Document \u{2013} "))
        .and_then(|rest| rest.strip_suffix(".md"))
        .unwrap_or_else(|| panic!("{name}"));
    assert!(
        chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok(),
        "{name}"
    );
}

/// The words of `title` that `file_name` holds, ignoring case and a
/// Markdown extension.
fn title_words_in(file_name: &str, title: &str) -> Vec<String> {
    let lower = title.to_lowercase();
    let title = [".md", ".markdown"]
        .iter()
        .find_map(|ext| lower.strip_suffix(ext))
        .unwrap_or(&lower);
    let name = file_name.to_lowercase();
    (title.split(|c: char| !c.is_alphanumeric()))
        .filter(|word| word.chars().any(char::is_alphabetic) && name.contains(word))
        .map(str::to_owned)
        .collect()
}

/// Titles a drag's file could have been named after: Project names, a real
/// name nobody reviewed, a title that is only an alias, Cyrillic, a path.
const TITLES: [&str; 5] = [
    "Anna Petrova v Northwind Ltd.md",
    "Clara Moss: Brightwater lease.md",
    "PERSON_1.md",
    "Иван Петров договор",
    "Brief/notes: v2?.docx",
];
