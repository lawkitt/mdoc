//! What a document may send written out (#1955, decision 11; docs/specs/
//! names-saved.md): a known wording of its owner's table blocks every
//! exit unless it is replaced, marked Not a name, or kept while Unfiled,
//! through the Vault's public interface.
mod common;

use common::Folder;
use mdoc_pii::{
    Category,
    names::{NameRef, Names},
    saved::{SavedApplied, SavedExclusion, SavedReview},
};
use mdoc_vault::{NewReply, Owner, Readiness, ReplyOwner, Vault};

/// A Project whose table holds Ann Lee as PERSON_1, and her wording.
fn matter(vault: &Vault) -> (String, NameRef) {
    let project = common::new_project(vault, "Matter", &[]);
    let door = vault.names(&Owner::Project(project.id.clone())).unwrap();
    door.new_name(Category::Person, &["Ann Lee"], None).unwrap();
    let ann = door.names().remove(0);
    let wording = ann.wordings[0].0.clone();
    (
        project.id,
        NameRef {
            name: ann.id,
            wording,
        },
    )
}

fn document(vault: &Vault, project: &str, markdown: &str) -> String {
    let new = common::new_document(Some(project), "Letter", markdown);
    vault.create_document(new).unwrap().id
}

/// #2001: a known wording replaced only in part leaves the rest of it,
/// "12 Harbour Street,", and blocks; a title left before a person's alias
/// does not.
#[test]
fn a_wording_replaced_in_part_is_not_marked() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = common::new_project(&vault, "Matter", &[]).id;
    let door = vault.names(&Owner::Project(project.clone())).unwrap();
    let leeds = door.new_name(Category::Address, &["Leeds"], None).unwrap()[0].clone();
    (door.new_name(Category::Address, &["12 Harbour Street, Leeds"], None)).unwrap();
    let ann = door.new_name(Category::Person, &["Ann Lee"], None).unwrap()[0].clone();
    (door.new_name(Category::Person, &["Mr Ann Lee"], None)).unwrap();
    let alias = |name: &NameRef| door.name(&name.name).unwrap().alias;
    let (leeds_alias, ann_alias) = (alias(&leeds), alias(&ann));
    let mark = |text: &str, alias: &str, name: &NameRef| {
        let letter = document(&vault, &project, "");
        let start = text.find(alias).unwrap();
        let applied = SavedApplied {
            form_of: None,
            id: 1,
            range: start..start + alias.len(),
            name: name.clone(),
        };
        let review = SavedReview {
            applied: vec![applied],
            next_id: 100,
            ..Default::default()
        };
        (vault.update_document(&letter, |d| {
            d.markdown = text.into();
            d.review = Some(review);
            d.scanned = true;
            d.set_ready(true);
        }))
        .unwrap();
        letter
    };
    let letter = mark(
        &format!("Dee met 12 Harbour Street, {leeds_alias}."),
        &leeds_alias,
        &leeds,
    );
    assert!(!vault.readiness(&letter).unwrap().is_ready());
    assert!(vault.text_for_ai(&letter).is_err());
    let letter = mark(&format!("Mr {ann_alias} wrote."), &ann_alias, &ann);
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);

    // Leeds forgotten since keeps no wording, yet the rest of "12 Harbour
    // Street, Leeds" still stands written out: it blocks (walk seed
    // 600289 on #2014).
    let letters = [
        format!("Dee paid 12 Harbour Street, {leeds_alias} today."),
        format!("住所12 Harbour Street, {leeds_alias}に移転。"),
    ]
    .map(|text| mark(&text, &leeds_alias, &leeds));
    door.forget(&leeds.name).unwrap();
    for letter in letters {
        assert!(!vault.readiness(&letter).unwrap().is_ready());
        assert!(vault.text_for_ai(&letter).is_err());
    }
}

/// A wording hidden in part blocks in capitals, across two of its
/// document's aliases, and beside a character reference; two aliases put
/// back side by side never spell a third name that blocks (review of
/// #2014, findings 2 and 3).
#[test]
fn a_wording_hidden_in_part_blocks_however_it_is_written() {
    let folder = Folder::new();
    let vault = folder.open();
    // The second Project knows "12" alone too, so "12" written out would
    // block by itself in the first.
    let projects = ["Matter", "Lease"].map(|p| common::new_project(&vault, p, &[]).id);
    let doors = projects
        .each_ref()
        .map(|p| vault.names(&Owner::Project(p.clone())).unwrap());
    let new = |at: usize, category, wording| {
        doors[at].new_name(category, &[wording], None).unwrap()[0].clone()
    };
    let leeds = new(0, Category::Address, "Leeds");
    new(0, Category::Address, "12 Harbour Street, Leeds");
    let ann = new(0, Category::Person, "Ann");
    let lee = new(0, Category::Person, "Lee");
    new(0, Category::Person, "Ann Lee");
    let leeds_too = new(1, Category::Address, "Leeds");
    let number = new(1, Category::Address, "12");
    new(1, Category::Address, "12 Harbour Street, Leeds");
    let alias = |at: usize, name: &NameRef| doors[at].name(&name.name).unwrap().alias;
    let marked = |at: usize, text: &str, marks: &[&NameRef]| {
        let letter = document(&vault, &projects[at], "");
        let mut from = 0;
        let mut applied = Vec::new();
        for (id, name) in marks.iter().enumerate() {
            let alias = alias(at, name);
            let start = from + text[from..].find(&alias).unwrap();
            from = start + alias.len();
            applied.push(SavedApplied {
                form_of: None,
                id: id as u64 + 1,
                range: start..from,
                name: (*name).clone(),
            });
        }
        let review = SavedReview {
            applied,
            next_id: 100,
            ..Default::default()
        };
        (vault.update_document(&letter, |d| {
            d.markdown = text.into();
            d.review = Some(review);
            d.scanned = true;
            d.set_ready(true);
        }))
        .unwrap();
        vault.readiness(&letter).unwrap()
    };
    let (l, n, l1) = (alias(0, &leeds), alias(1, &number), alias(1, &leeds_too));
    for (at, text, marks) in [
        (0, format!("Dee met 12 HARBOUR STREET, {l}."), vec![&leeds]),
        (0, format!("住所12 Harbour Street, {l}。"), vec![&leeds]),
        (
            1,
            format!("Dee met {n} Harbour Street, {l1}."),
            vec![&number, &leeds_too],
        ),
        (
            0,
            format!("Dee met 12 Harbour Street, {l} &amp; Co."),
            vec![&leeds],
        ),
        // A reference inside the part left written out reads as the AI
        // reads it (reader S).
        (
            0,
            format!("Dee met 12&#32;Harbour Street, {l}."),
            vec![&leeds],
        ),
    ] {
        assert!(!marked(at, &text, &marks).is_ready(), "{text}");
    }
    let text = format!("{} {} wrote.", alias(0, &ann), alias(0, &lee));
    assert_eq!(marked(0, &text, &[&ann, &lee]), Readiness::Ready, "{text}");
    // #2001's own case still blocks.
    let text = format!("Dee met 12 Harbour Street, {l}.");
    assert!(!marked(0, &text, &[&leeds]).is_ready(), "{text}");
}

/// Saved Ready as the review saves it: `text`, each occurrence of a
/// wording of `marks` kept (Not a name when silent), and each "PERSON_1"
/// replaced as `ann`.
fn decided(vault: &Vault, id: &str, text: &str, ann: &NameRef, marks: &[(&str, bool)]) {
    let mut exclusions: Vec<SavedExclusion> = Vec::new();
    for (wording, silent) in marks {
        for (start, _) in text.match_indices(wording) {
            exclusions.push(SavedExclusion {
                id: exclusions.len() as u64 + 1,
                range: start..start + wording.len(),
                // Ann Lee's under her name; any other wording under none.
                name: (*wording == "Ann Lee").then(|| ann.name.clone()),
                silent: *silent,
                category: None,
            });
        }
    }
    exclusions.sort_by_key(|exclusion| exclusion.range.start);
    let applied = (text.match_indices("PERSON_1").enumerate())
        .map(|(at, (start, alias))| SavedApplied {
            form_of: None,
            id: at as u64 + 50,
            range: start..start + alias.len(),
            name: ann.clone(),
        })
        .collect();
    let review = SavedReview {
        applied,
        exclusions,
        next_id: 100,
        ..Default::default()
    };
    vault
        .update_document(id, |d| {
            d.markdown = text.into();
            d.review = Some(review);
            d.scanned = true;
            d.set_ready(true);
        })
        .unwrap();
}

/// An Unfiled document whose own table holds Ann Lee and `names`, each of
/// one wording; and Ann Lee's reference there.
fn unfiled(vault: &Vault, names: &[(Category, &str)]) -> (String, NameRef) {
    let id = (vault.create_document(common::new_document(None, "Letter", "")))
        .unwrap()
        .id;
    let door = vault.names(&Owner::Document(id.clone())).unwrap();
    door.new_name(Category::Person, &["Ann Lee"], None).unwrap();
    for (category, wording) in names {
        door.new_name(*category, &[wording], None).unwrap();
    }
    let ann = door.names().remove(0);
    let wording = ann.wordings[0].0.clone();
    (
        id,
        NameRef {
            name: ann.id,
            wording,
        },
    )
}

/// #1429: while Unfiled, a Keep lets its text leave as written, with no
/// name replaced, and a reply naming the name since takes nothing back.
#[test]
fn an_unfiled_keep_is_enough_whatever_a_reply_names() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, ann) = unfiled(&vault, &[]);
    let text = "Ann Lee owes 18,500; Ann Lee paid.";
    decided(&vault, &letter, text, &ann, &[("Ann Lee", false)]);
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
    vault
        .save_reply(NewReply {
            owner: ReplyOwner::Document(letter.clone()),
            title: "Reply".into(),
            source_app: None,
            markdown: "So PERSON_1 it was.".into(),
        })
        .unwrap();
    assert!(vault.text_for_ai(&letter).unwrap().contains(text));
}

/// #1429: a Keep excuses its own text, never a longer name around it, nor
/// one two Keeps cover between them.
#[test]
fn a_keep_does_not_excuse_a_longer_name_around_it() {
    let folder = Folder::new();
    let vault = folder.open();
    let northwind = [
        (Category::Organization, "Northwind"),
        (Category::Organization, "Northwind Medical"),
    ];
    let (letter, ann) = unfiled(&vault, &northwind);
    decided(
        &vault,
        &letter,
        "Northwind paid.",
        &ann,
        &[("Northwind", false)],
    );
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);

    let text = "Northwind Medical paid.";
    for marks in [
        &[("Northwind", false)][..],
        &[("Northwind", false), ("Medical", false)],
    ] {
        decided(&vault, &letter, text, &ann, marks);
        assert_eq!(
            vault.readiness(&letter).unwrap(),
            Readiness::NamesNotReplaced(1)
        );
        assert!(vault.text_for_ai(&letter).is_err());
    }

    // #1910 review: a kept name never hides one it only overlaps.
    let york = [
        (Category::Organization, "New York"),
        (Category::Organization, "York Medical"),
    ];
    let (letter, ann) = unfiled(&vault, &york);
    decided(
        &vault,
        &letter,
        "New York Medical paid.",
        &ann,
        &[("New York", false)],
    );
    assert_eq!(
        vault.readiness(&letter).unwrap(),
        Readiness::NamesNotReplaced(1)
    );
}

/// #1429: in a Project no Keep lets a document leave, one of a name its
/// table holds or not.
#[test]
fn a_keep_is_never_enough_in_a_project() {
    let folder = Folder::new();
    let vault = folder.open();
    let (project, ann) = matter(&vault);
    let letter = document(&vault, &project, "");
    for kept in ["Ann Lee", "Bo Ray"] {
        let text = format!("{kept} signed.");
        decided(&vault, &letter, &text, &ann, &[(kept, false)]);
        assert_eq!(
            vault.readiness(&letter).unwrap(),
            Readiness::NamesNotReplaced(1)
        );
        assert!(vault.text_for_ai(&letter).is_err());
    }
}

/// #1429: filed, an Unfiled document's Keeps are proposals again; its
/// replacements and Not a name stay, and a move back brings no Keep back.
#[test]
fn filing_proposes_kept_mentions_again() {
    let folder = Folder::new();
    let vault = folder.open();
    let (letter, ann) = unfiled(&vault, &[]);
    let text = "PERSON_1 wrote to Ann Lee in May.";
    decided(
        &vault,
        &letter,
        text,
        &ann,
        &[("Ann Lee", false), ("May", true)],
    );
    assert_eq!(vault.readiness(&letter).unwrap(), Readiness::Ready);
    let project = common::new_project(&vault, "Case", &[]).id;

    vault
        .move_document(&letter, Some(&project), &[])
        .unwrap()
        .done()
        .unwrap();
    let filed = vault.document(&letter).unwrap();
    let review = filed.review.clone().unwrap();
    let start = filed.markdown.find("Ann Lee").unwrap();
    assert!(review.exclusions.iter().all(|exclusion| exclusion.silent));
    assert_eq!(review.exclusions.len(), 1, "Not a name stays");
    assert_eq!(review.applied.len(), 1, "the replacement stays");
    assert!(
        (review.pending.iter()).any(|mention| mention.range == (start..start + "Ann Lee".len())),
        "the kept mention is proposed: {review:?}"
    );
    assert_ne!(vault.readiness(&letter).unwrap(), Readiness::Ready);

    vault
        .move_document(&letter, None, &[])
        .unwrap()
        .done()
        .unwrap();
    let back = vault.document(&letter).unwrap().review.unwrap();
    assert!(back.exclusions.iter().all(|exclusion| exclusion.silent));
}
