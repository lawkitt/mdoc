//! A name corrected by Fix the words in one document, read in another:
//! its places stand for that name's own words as they are now, also after
//! a merge, a reopen and a move.
use super::*;

/// Claim, `text` with "Mr Ann" and Lee Ray found, and Letter "Mr Ann
/// signed.", both in one Project; Claim's names replaced or only found.
struct Corrected {
    vault: Arc<Vault>,
    project: String,
    letter: Arc<DocumentSession>,
    claim: Arc<DocumentSession>,
    id: String,
    _scratch: Scratch,
}

impl Corrected {
    fn new(replaced: bool) -> Self {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let of = Some(project.as_str());
        let (letter, _) = saved(&vault, of, "Mr Ann signed.", &["Mr Ann"], "Letter");
        let (text, names) = ("Mr Ann paid Lee Ray.", ["Mr Ann", "Lee Ray"]);
        let (claim, id) = if replaced {
            let (claim, saved) = saved(&vault, of, text, &names, "Claim");
            (claim, saved.id)
        } else {
            let claim = session(text, "Claim");
            claim.join_project(vault.clone(), project.clone()).unwrap();
            propose(&claim, &names);
            let id = claim.save_into_vault(vault.clone()).unwrap().id;
            (claim, id)
        };
        Self {
            vault,
            project,
            letter,
            claim,
            id,
            _scratch: scratch,
        }
    }

    /// "Mr Ann" becomes "Ann" in Letter.
    fn correct(&self) {
        let mention = self.letter.snapshot().unwrap().mentions[0].id;
        let words = TextRange { start: 3, end: 6 };
        (self
            .letter
            .review(ReviewAction::FixWords { mention, words }))
        .unwrap();
        self.letter.save_into_vault(self.vault.clone()).unwrap();
    }

    /// Ann merged into Lee Ray in the names list.
    fn merge(&self, ann: &str) {
        let lee = name_of(&self.vault, &self.project, "Lee Ray");
        (self.vault)
            .merge_name(self.project.clone(), ann.into(), lee)
            .unwrap();
    }

    fn holds(&self, owner: mdoc_vault::Owner) -> Vec<String> {
        let mut all: Vec<String> = (table(&self.vault, owner).iter())
            .flat_map(|(_, words)| words.split('|').map(str::to_owned).collect::<Vec<_>>())
            .collect();
        all.sort();
        all
    }
}

fn first_original(session: &DocumentSession) -> String {
    in_order(session)[0].original.clone()
}

/// #1992: a replaced mention of the corrected name opens where its
/// document moves, after the move's Undo and after a move on, showing
/// "Ann" each time, also where Ann was merged into Lee Ray before the
/// correction or after it.
#[test]
fn a_replaced_mention_of_a_corrected_name_opens_after_a_move() {
    let opens = |of: &Corrected, case: &str| {
        for _ in 0..2 {
            let (session, _) = reopened(&of.vault, &of.id);
            assert_eq!(first_original(&session), "Ann", "{case}");
            session.save_into_vault(of.vault.clone()).expect(case);
        }
    };
    for (merged, reopen, known) in (0..12).map(|n| (n % 3, n / 3 % 2 == 1, n / 6 == 1)) {
        let case = format!("merged {merged}, reopen {reopen}, Lee known there {known}");
        let of = Corrected::new(true);
        let other = of.vault.create_project("Other".into()).unwrap().id;
        if known {
            saved(
                &of.vault,
                Some(&other),
                "Lee Ray left.",
                &["Lee Ray"],
                "There",
            );
        }
        let ann = name_of(&of.vault, &of.project, "Mr Ann");
        if merged == 1 {
            of.merge(&ann);
        }
        of.correct();
        if merged == 2 {
            of.merge(&ann);
        }
        if reopen {
            of.claim.follow_names().unwrap();
            of.claim.save_into_vault(of.vault.clone()).unwrap();
            opens(&of, &case);
        }
        let there = mdoc_vault::Owner::Project(other.clone());
        let moved = (of.vault.move_document(of.id.clone(), Some(other), vec![]))
            .expect(&case)
            .done()
            .unwrap();
        opens(&of, &case);
        let mut words = vec!["Ann", "Lee Ray"];
        // Merged, the two Lees there are one name.
        words.extend((known && of.holds(there.clone()).len() == 3).then_some("Lee Ray"));
        assert_eq!(of.holds(there), words, "{case}");
        of.vault
            .undo_move(moved.undo, vec![])
            .expect(&case)
            .done()
            .unwrap();
        opens(&of, &case);
        (of.vault.move_document(of.id.clone(), None, vec![]))
            .expect(&case)
            .done()
            .unwrap();
        opens(&of, &case);
        let own = mdoc_vault::Owner::Document(of.id.clone());
        assert_eq!(of.holds(own), ["Ann", "Lee Ray"], "{case}");
    }
}

/// #1993: a found, unreplaced "Mr Ann" is still found after the move, or
/// its document is not Ready: no text for the AI holds her name.
#[test]
fn a_found_mention_of_a_corrected_name_never_leaves_after_a_move() {
    for undone in [false, true] {
        let of = Corrected::new(false);
        of.correct();
        let other = of.vault.create_project("Other".into()).unwrap().id;
        let moved = of
            .vault
            .move_document(of.id.clone(), Some(other), vec![])
            .unwrap()
            .done()
            .unwrap();
        if undone {
            of.vault
                .undo_move(moved.undo, vec![])
                .unwrap()
                .done()
                .unwrap();
        }
        let (session, _) = reopened(&of.vault, &of.id);
        session.replace_all().unwrap();
        session.save_into_vault(of.vault.clone()).unwrap();
        if let Ok(text) = of.vault.text_for_ai(of.id.clone()) {
            assert!(!text.contains("Ann"), "undone {undone}: {text}");
        }
    }
}

/// Ann merged into Lee Ray after the correction: Claim's mention shows
/// "Ann", and Keep writes "Ann", never the words of the name she shows as.
#[test]
fn a_corrected_mention_of_a_merged_name_shows_its_own_words() {
    for reopen in [false, true] {
        let of = Corrected::new(true);
        let ann = name_of(&of.vault, &of.project, "Mr Ann");
        of.correct();
        of.merge(&ann);
        of.claim.follow_names().unwrap();
        let claim = match reopen {
            true => reopened(&of.vault, &of.id).0,
            false => of.claim.clone(),
        };
        assert_eq!(first_original(&claim), "Ann", "reopen {reopen}");
        let keep = ReviewAction::Keep {
            mention: in_order(&claim)[0].id,
            scope: crate::document_session::review::Scope::This,
        };
        let kept = claim.review(keep).unwrap().text;
        assert!(kept.starts_with("Ann paid "), "reopen {reopen}: {kept}");
    }
}

/// #1982, case 3: Ann merged into Lee, saved and reopened. Fix the words
/// to "Ann Smith" hides "Smith" too, saves and reopens so, and Undo puts
/// the text back.
#[test]
fn fix_the_words_of_a_merged_mention_after_a_reopen_hides_them() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let text = "Ann Smith met Lee. Ann Smith left.";
    let (_, id) = saved(&vault, Some(&project), text, &["Ann", "Lee"], "Letter");
    let [ann, lee] = ["Ann", "Lee"].map(|w| super::forgotten::id_of(&vault, &project, w));
    vault.merge_name(project, ann, lee).unwrap();
    for _ in 0..2 {
        reopened(&vault, &id.id)
            .0
            .save_into_vault(vault.clone())
            .unwrap();
    }
    let (session, before) = reopened(&vault, &id.id);
    assert_eq!(
        before.text,
        "PERSON_2 Smith met PERSON_2. PERSON_2 Smith left."
    );
    let mention = in_order(&session)[0].id;
    let words = TextRange { start: 0, end: 9 };
    let fixed = session
        .review(ReviewAction::FixWords { mention, words })
        .unwrap();
    assert!(!fixed.text.contains("Smith"), "{}", fixed.text);
    session.save_into_vault(vault.clone()).unwrap();
    let (again, view) = reopened(&vault, &id.id);
    assert_eq!(view.text, fixed.text);
    assert_eq!(first_original(&again), "Ann Smith");
    let undone = session.review(ReviewAction::Undo).unwrap();
    assert_eq!(undone.text, before.text);
}

/// "Mr Ann" narrowed to "Ann" in another document, Ann merged into Lee Ray
/// in the names list, unmerged, and Claim reopened, in every order that
/// ends merged or reopened. Same as Bob or New alias on the mention of "Mr
/// Ann" then gives the name it goes to "Ann", never "Lee Ray", and a reply
/// about it no "Lee Ray".
#[test]
fn a_mention_moved_takes_its_own_name_s_words_in_every_order() {
    use crate::document_session::review::Scope;
    let orders = [
        "nmr", "mnr", "nrmr", "mrnr", "rnmr", "rmnr", "nmru", "mnru", "nmumr", "nmrum", "mnumr",
        "munmr", "mumnr", "nmrumr",
    ];
    for order in orders {
        for new_alias in [false, true] {
            let case = format!("{order}, New alias {new_alias}");
            let scratch = Scratch::new();
            let vault = vault(&scratch);
            let project = vault.create_project("Lease".into()).unwrap().id;
            let (letter, _) = saved(
                &vault,
                Some(&project),
                "Mr Ann signed.",
                &["Mr Ann"],
                "Letter",
            );
            let found = ["Mr Ann", "Bob", "Lee Ray"];
            let text = "Mr Ann paid Bob and Lee Ray.";
            let (mut claim, id) = saved(&vault, Some(&project), text, &found, "Claim");
            let [ann, lee] =
                ["Mr Ann", "Lee Ray"].map(|w| super::forgotten::id_of(&vault, &project, w));
            for step in order.chars() {
                match step {
                    'n' => {
                        let mention = letter.snapshot().unwrap().mentions[0].id;
                        let words = TextRange { start: 3, end: 6 };
                        letter
                            .review(ReviewAction::FixWords { mention, words })
                            .unwrap();
                        letter.save_into_vault(vault.clone()).unwrap();
                    }
                    'm' => vault
                        .merge_name(project.clone(), ann.clone(), lee.clone())
                        .unwrap(),
                    'u' => vault.unmerge_name(project.clone(), ann.clone()).unwrap(),
                    _ => {
                        claim.save_into_vault(vault.clone()).expect(&case);
                        claim = reopened(&vault, &id.id).0;
                    }
                }
                claim.follow_names().unwrap();
                letter.follow_names().unwrap();
            }
            let in_order = || {
                let mut mentions = claim.snapshot().unwrap().mentions;
                mentions.sort_by_key(|m| m.range.start);
                mentions
            };
            let m = in_order();
            claim
                .review(match new_alias {
                    true => ReviewAction::NewAlias { mention: m[0].id },
                    false => ReviewAction::SameAs {
                        mention: m[0].id,
                        scope: Scope::This,
                        target: m[1].identity.unwrap(),
                    },
                })
                .expect(&case);
            claim.save_into_vault(vault.clone()).expect(&case);
            let alias = in_order()[0].alias.clone().unwrap();
            let held = table(&vault, mdoc_vault::Owner::Project(project.clone()));
            let moved = (held.iter()).find(|(a, _)| *a == alias).expect(&case);
            assert!(moved.1.split('|').any(|w| w == "Ann"), "{case}: {held:?}");
            assert!(!moved.1.contains("Lee"), "{case}: {held:?}");
            let reply = claim
                .restore_reply(format!("{alias} agreed."))
                .unwrap()
                .text;
            assert!(!reply.contains("Lee"), "{case}: {reply}");
        }
    }
}
