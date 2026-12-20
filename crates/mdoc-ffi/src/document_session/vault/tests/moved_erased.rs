//! #1992 and the read of 77d58282: a mention whose name's slot a narrowing
//! erased stands for its own name's fullest wording, and a move brings that
//! wording, so the document still opens where it goes, after its Undo and
//! a move on; never another name's of its group, nor a wording it erased.
use super::*;

/// What the other Project holds before the move.
#[derive(Clone, Copy, Debug)]
enum There {
    Empty,
    Lee,
    AnnAndLee,
}

impl There {
    fn wordings(self) -> &'static [&'static str] {
        match self {
            There::Empty => &[],
            There::Lee => &["Lee Ray"],
            There::AnnAndLee => &["Ann", "Lee Ray"],
        }
    }
}

/// Merge Ann into Lee Ray: before the narrowing, after it, or not at all.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Merge {
    None,
    Before,
    After,
}

struct Moved {
    vault: Arc<Vault>,
    project: String,
    other: String,
    id: String,
    undo: u64,
}

/// Every live wording of `owner`'s table, sorted, and whether a name there
/// holds "Mr Ann".
fn wordings(vault: &Vault, owner: mdoc_vault::Owner) -> Vec<String> {
    let names = vault.store().names(&owner).unwrap();
    let mut all: Vec<String> = (mdoc_pii::names::Names::names(names.as_ref()).iter())
        .flat_map(|name| name.wordings.iter().map(|(_, w)| w.to_string()))
        .collect();
    all.sort();
    all
}

/// The root of the group name `id` shows in, as the names list offers
/// Forget for it.
fn root_of(vault: &Vault, project: &str, id: &str) -> String {
    let names = vault.project_names(project.into()).unwrap();
    let mut at = id.to_owned();
    while let Some(next) = (names.iter().find(|n| n.id == at)).and_then(|n| n.merged_into.clone()) {
        at = next;
    }
    at
}

fn project(id: &str) -> mdoc_vault::Owner {
    mdoc_vault::Owner::Project(id.into())
}

fn first_original(session: &DocumentSession) -> String {
    let mut mentions = session.snapshot().unwrap().mentions;
    mentions.sort_by_key(|m| m.range.start);
    mentions[0].original.clone()
}

/// Letter narrows "Mr Ann" to "Ann", Claim ("Mr Ann paid Lee Ray.")
/// follows, perhaps after a merge of Ann into Lee Ray and a reopen, and is
/// moved to the other Project, which holds `there`'s names. `forgotten`:
/// Ann's group is forgotten at the source before the move.
fn moved(scratch: &Scratch, merge: Merge, reopen: bool, there: There, forgotten: bool) -> Moved {
    let vault = vault(scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let other = vault.create_project("Other".into()).unwrap().id;
    match there {
        There::Empty => {}
        There::Lee => drop(saved(
            &vault,
            Some(&other),
            "Lee Ray left.",
            &["Lee Ray"],
            "There",
        )),
        There::AnnAndLee => {
            let text = "Lee Ray and Ann left.";
            drop(saved(
                &vault,
                Some(&other),
                text,
                &["Lee Ray", "Ann"],
                "There",
            ));
        }
    }
    let (letter, _) = saved(
        &vault,
        Some(&project),
        "Mr Ann signed.",
        &["Mr Ann"],
        "Letter",
    );
    let text = "Mr Ann paid Lee Ray.";
    let (claim, id) = saved(
        &vault,
        Some(&project),
        text,
        &["Mr Ann", "Lee Ray"],
        "Claim",
    );
    let [ann, lee] = ["Mr Ann", "Lee Ray"].map(|w| name_of(&vault, &project, w));
    if merge == Merge::Before {
        vault
            .merge_name(project.clone(), ann.clone(), lee.clone())
            .unwrap();
    }
    let mention = letter.snapshot().unwrap().mentions[0].id;
    let words = TextRange { start: 3, end: 6 };
    letter
        .review(ReviewAction::FixWords { mention, words })
        .unwrap();
    letter.save_into_vault(vault.clone()).unwrap();
    if merge == Merge::After {
        vault.merge_name(project.clone(), ann.clone(), lee).unwrap();
    }
    claim.follow_names().unwrap();
    let claim = if reopen {
        claim.save_into_vault(vault.clone()).unwrap();
        reopened(&vault, &id.id).0
    } else {
        claim
    };
    if forgotten {
        let root = root_of(&vault, &project, &ann);
        forget_group(&vault, &project, &root).unwrap();
        claim.follow_names().unwrap();
    }
    claim.save_into_vault(vault.clone()).unwrap();
    let undo = (vault.move_document(id.id.clone(), Some(other.clone())))
        .unwrap()
        .undo;
    Moved {
        vault,
        project,
        other,
        id: id.id,
        undo,
    }
}

/// Opened, saved and reopened, the document shows `shown` for its first
/// mention each time.
fn opens_showing(vault: &Arc<Vault>, id: &str, shown: &str, case: &str) {
    let (session, _) = reopened(vault, id);
    assert_eq!(first_original(&session), shown, "{case}");
    session.save_into_vault(vault.clone()).expect(case);
    let (again, _) = reopened(vault, id);
    assert_eq!(first_original(&again), shown, "{case}, reopened");
}

/// Narrowed, then moved: it opens where it goes showing "Ann", and again
/// after the move's Undo, or a move on to Unfiled. Each table holds the
/// wordings its documents use, "Mr Ann" none of them.
#[test]
fn a_mention_of_a_narrowed_name_opens_after_a_move() {
    let merges = [Merge::None, Merge::Before, Merge::After];
    for (merge, reopen, there) in (merges.into_iter())
        .flat_map(|m| [(m, false), (m, true)])
        .flat_map(|(m, r)| [There::Empty, There::Lee, There::AnnAndLee].map(|t| (m, r, t)))
    {
        for unfiled in [false, true] {
            let case = format!("{merge:?}, reopen {reopen}, {there:?}, on to Unfiled {unfiled}");
            let scratch = Scratch::new();
            let m = moved(&scratch, merge, reopen, there, false);
            opens_showing(&m.vault, &m.id, "Ann", &case);
            let source = ["Ann", "Lee Ray"].map(String::from).to_vec();
            assert_eq!(wordings(&m.vault, project(&m.project)), source, "{case}");
            let mut here: Vec<String> = (there.wordings().iter())
                .chain(&["Ann", "Lee Ray"])
                .map(|w| w.to_string())
                .collect();
            here.sort();
            assert_eq!(wordings(&m.vault, project(&m.other)), here, "{case}");
            if unfiled {
                m.vault.move_document(m.id.clone(), None).expect(&case);
                opens_showing(&m.vault, &m.id, "Ann", &case);
                let own = mdoc_vault::Owner::Document(m.id.clone());
                let all = wordings(&m.vault, own);
                assert_eq!(all, ["Ann", "Lee Ray"].map(String::from), "{case}");
            } else {
                m.vault.undo_move(m.undo).expect(&case);
                opens_showing(&m.vault, &m.id, "Ann", &case);
                assert_eq!(wordings(&m.vault, project(&m.project)), source, "{case}");
                assert_eq!(wordings(&m.vault, project(&m.other)), here, "{case}");
            }
        }
    }
}

/// Ann forgotten at the source before the move, or where it went before
/// the Undo: no "Ann" comes back, to the mention or to a table that forgot
/// it.
#[test]
fn a_narrowed_name_forgotten_before_a_move_or_its_undo_brings_no_wording() {
    for merge in [Merge::None, Merge::After] {
        let case = format!("{merge:?}, forgotten at the source");
        let scratch = Scratch::new();
        let m = moved(&scratch, merge, false, There::Lee, true);
        let (session, _) = reopened(&m.vault, &m.id);
        assert_ne!(first_original(&session), "Ann", "{case}");
        session.save_into_vault(m.vault.clone()).expect(&case);
        for owner in [project(&m.project), project(&m.other)] {
            let all = wordings(&m.vault, owner);
            assert!(!all.iter().any(|w| w.contains("Ann")), "{case}: {all:?}");
        }
        m.vault.undo_move(m.undo).expect(&case);
        let (session, _) = reopened(&m.vault, &m.id);
        assert_ne!(first_original(&session), "Ann", "{case}");
        let all = wordings(&m.vault, project(&m.project));
        assert!(!all.iter().any(|w| w.contains("Ann")), "{case}: {all:?}");

        let case = format!("{merge:?}, forgotten where it went");
        let scratch = Scratch::new();
        let m = moved(&scratch, merge, false, There::Lee, false);
        let ann_there = name_of(&m.vault, &m.other, "Ann");
        let root = root_of(&m.vault, &m.other, &ann_there);
        forget_group(&m.vault, &m.other, &root).unwrap();
        m.vault.undo_move(m.undo).expect(&case);
        let (session, snapshot) = reopened(&m.vault, &m.id);
        assert_ne!(first_original(&session), "Ann", "{case}");
        assert!(!snapshot.text.contains("Ann"), "{case}: {}", snapshot.text);
        let all = wordings(&m.vault, project(&m.other));
        assert!(!all.iter().any(|w| w.contains("Ann")), "{case}: {all:?}");
    }
}
