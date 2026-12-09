//! Encrypted PDFs opened with their password: the fixtures
//! `tests/fixtures/pdf-source/comments-aes128.pdf` and `comments-aes256.pdf`
//! (user password [`PASSWORD`]) and `comments-owner-only.pdf` (an edit lock,
//! no user password) against their open twin `comments.pdf`, and a form
//! built in code, encrypted here.
//!
//! The fixtures are written by [`write_encrypted_fixtures`]:
//! `cargo test -p gpui-pdf -- --ignored write_encrypted_fixtures`.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::hsla;
use lopdf::encryption::crypt_filters::{Aes128CryptFilter, Aes256CryptFilter, CryptFilter};
use lopdf::{Document as LoDocument, EncryptionState, EncryptionVersion, Object, Permissions};

use crate::{FormField, PageTone, PdfData, PdfSource, ViewOptions, open_document, render_page};

/// The published test password of every encrypted fixture. It protects
/// nothing real (the same value as the locked Office fixtures).
const PASSWORD: &str = "Petrov-2026";
const OWNER_PASSWORD: &str = "Petrov-2026-owner";

// Embedded, not read at run time: cached test binaries can outlive their
// checkout.
const OPEN: &[u8] = include_bytes!("../../../tests/fixtures/pdf-source/comments.pdf");
const AES128: &[u8] = include_bytes!("../../../tests/fixtures/pdf-source/comments-aes128.pdf");
const AES256: &[u8] = include_bytes!("../../../tests/fixtures/pdf-source/comments-aes256.pdf");
const OWNER_ONLY: &[u8] =
    include_bytes!("../../../tests/fixtures/pdf-source/comments-owner-only.pdf");

#[derive(Clone, Copy, Debug)]
enum Cipher {
    Aes128,
    Aes256,
}

/// `bytes` encrypted with `cipher` under [`PASSWORD`] (user) and
/// [`OWNER_PASSWORD`], every permission granted.
fn encrypt(bytes: &[u8], cipher: Cipher) -> Vec<u8> {
    encrypt_with(bytes, cipher, PASSWORD, Permissions::all())
}

/// `bytes` encrypted with `cipher` under `user_password` and
/// [`OWNER_PASSWORD`], granting `permissions`.
fn encrypt_with(
    bytes: &[u8],
    cipher: Cipher,
    user_password: &str,
    permissions: Permissions,
) -> Vec<u8> {
    let mut doc = LoDocument::load_mem(bytes).unwrap();
    // AES-128 keys from the first /ID; a generated file has none.
    if doc.trailer.get(b"ID").is_err() {
        let id = Object::string_literal(b"mdoc-fixture-id1".to_vec());
        doc.trailer.set("ID", vec![id.clone(), id]);
    }
    let state = match cipher {
        Cipher::Aes128 => {
            let filter: Arc<dyn CryptFilter> = Arc::new(Aes128CryptFilter);
            EncryptionState::try_from(EncryptionVersion::V4 {
                document: &doc,
                encrypt_metadata: true,
                crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filter)]),
                stream_filter: b"StdCF".to_vec(),
                string_filter: b"StdCF".to_vec(),
                owner_password: OWNER_PASSWORD,
                user_password,
                permissions,
            })
        }
        Cipher::Aes256 => {
            let filter: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
            // A fixed key: the fixture protects nothing.
            let key: Vec<u8> = (0u8..32).map(|i| i.wrapping_mul(37) ^ 0x5a).collect();
            EncryptionState::try_from(EncryptionVersion::V5 {
                encrypt_metadata: true,
                crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filter)]),
                file_encryption_key: &key,
                stream_filter: b"StdCF".to_vec(),
                string_filter: b"StdCF".to_vec(),
                owner_password: OWNER_PASSWORD,
                user_password,
                permissions,
            })
        }
    }
    .unwrap();
    doc.encrypt(&state).unwrap();
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

/// Regenerate the encrypted fixtures from `comments.pdf`. Ignored: run it
/// on purpose, then commit the two files (random salts make every run's
/// bytes differ).
#[test]
#[ignore = "writes the fixtures; run on purpose"]
fn write_encrypted_fixtures() {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/pdf-source");
    let open = std::fs::read(dir.join("comments.pdf")).unwrap();
    for (cipher, name) in [
        (Cipher::Aes128, "comments-aes128.pdf"),
        (Cipher::Aes256, "comments-aes256.pdf"),
    ] {
        std::fs::write(dir.join(name), encrypt(&open, cipher)).unwrap();
    }
    // Locked against editing only: it opens with no password, printing and
    // copying allowed.
    let edit_lock = Permissions::PRINTABLE | Permissions::COPYABLE;
    std::fs::write(
        dir.join("comments-owner-only.pdf"),
        encrypt_with(&open, Cipher::Aes128, "", edit_lock),
    )
    .unwrap();
}

/// Each page of `bytes`, opened with `password` under `options`, rendered
/// in `tone`, as raw pixels.
fn pages(
    bytes: &[u8],
    password: Option<&str>,
    options: ViewOptions,
    tone: PageTone,
) -> Vec<Vec<u8>> {
    let (doc, _) = open_document(data(bytes), password, options).unwrap();
    (0..doc.pages().len())
        .map(|idx| {
            let image = render_page(&doc, idx, 1.0, tone).unwrap();
            image.as_bytes(0).unwrap().to_vec()
        })
        .collect()
}

/// `bytes` as the view shares them.
fn data(bytes: &[u8]) -> PdfData {
    Arc::new(bytes.to_vec()).into()
}

/// The light page and the dark theme's toned page.
fn tones() -> [PageTone; 2] {
    [
        PageTone::Original,
        PageTone::themed(hsla(0., 0., 0.12, 1.), hsla(0., 0., 0.9, 1.)),
    ]
}

fn options(hide: bool) -> ViewOptions {
    ViewOptions {
        hide_comment_annotations: hide,
    }
}

#[test]
fn an_encrypted_fixture_renders_like_its_open_twin() {
    for (name, bytes) in [("aes128", AES128), ("aes256", AES256)] {
        for hide in [false, true] {
            for tone in tones() {
                let twin = pages(OPEN, None, options(hide), tone);
                let locked = pages(bytes, Some(PASSWORD), options(hide), tone);
                assert_eq!(twin.len(), 2, "{name}");
                assert!(
                    twin == locked,
                    "{name}, comments hidden: {hide}, {tone:?}: pages differ"
                );
            }
        }
    }
}

/// An edit lock (no user password) opens with no password and renders
/// like its twin, comments hidden too: no card for owner-only locks.
#[test]
fn an_owner_only_lock_opens_without_a_password() {
    let doc = LoDocument::load_mem(OWNER_ONLY).unwrap();
    assert!(doc.was_encrypted(), "the fixture is encrypted");
    for hide in [false, true] {
        for tone in tones() {
            assert!(
                pages(OWNER_ONLY, None, options(hide), tone)
                    == pages(OPEN, None, options(hide), tone),
                "comments hidden: {hide}, {tone:?}"
            );
        }
    }
    let shown = pages(OWNER_ONLY, None, options(false), PageTone::Original);
    let hidden = pages(OWNER_ONLY, None, options(true), PageTone::Original);
    assert!(
        shown[0] != hidden[0],
        "comments hide on an edit-locked file"
    );
}

/// The form built in `forms`' tests, its fields and its fix-up, encrypted.
#[test]
fn form_fields_and_the_fix_up_read_an_encrypted_form() {
    let open = crate::forms::tests::build_test_pdf();
    let describe = |fields: Vec<FormField>| {
        fields
            .into_iter()
            .map(|f| (f.name, f.value, f.page, f.rect))
            .collect::<Vec<_>>()
    };
    let (_, open_fields) = open_document(data(&open), None, ViewOptions::default()).unwrap();
    assert_eq!(open_fields.len(), 3);
    for cipher in [Cipher::Aes128, Cipher::Aes256] {
        let locked = encrypt(&open, cipher);
        let (_, fields) =
            open_document(data(&locked), Some(PASSWORD), ViewOptions::default()).unwrap();
        assert_eq!(
            describe(fields),
            describe(open_fields.clone()),
            "{cipher:?}"
        );
        // The text fields' values are drawn only by the fix-up's appearance
        // streams, so equal pages mean it ran on the encrypted file.
        for tone in tones() {
            assert!(
                pages(&locked, Some(PASSWORD), ViewOptions::default(), tone)
                    == pages(&open, None, ViewOptions::default(), tone),
                "{cipher:?}, {tone:?}"
            );
        }
    }
}

#[test]
fn a_source_never_prints_its_bytes_or_password() {
    let source = PdfSource::Bytes {
        bytes: data(b"%PDF-1.7 secret body"),
        password: Some(Arc::new(PASSWORD.to_owned())),
    };
    let debug = format!("{source:?} {source:#?}");
    assert!(!debug.contains(PASSWORD), "{debug}");
    assert!(!debug.contains("secret"), "{debug}");
    assert!(debug.contains("len"), "{debug}");
}
