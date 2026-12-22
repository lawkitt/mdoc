//! Fix the words where one wording is of two people (#1982, #1987): each
//! corrected mention keeps its own name, and each of those names gets the
//! new words.
use super::{forgotten::id_of, *};
use crate::document_session::{review::Scope, snapshot::Mention};

/// A letter with two mentions of `found` around Lee, and what its words
/// become.
const LETTERS: [(&str, &str, &str); 2] = [
    ("Mr Ann met Lee. Mr Ann left.", "Mr Ann", "Ann"),
    ("Ann Ray met Lee. Ann Ray left.", "Ann", "Ann Ray"),
];

/// What made the two mentions two people's.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Two {
    /// New alias on the second.
    NewAlias,
    /// Then that one merged into the first, here or in the names list.
    Merged,
    MergedInTheList,
    /// Or into Lee.
    MergedIntoLee,
    /// Same as Lee on the second.
    SameAsLee,
}

struct Letter {
    vault: Arc<Vault>,
    project: String,
    session: Arc<DocumentSession>,
    _scratch: Scratch,
}

impl Letter {
    fn new(text: &str, found: &str, two: Two, replaced: bool, case: &str) -> Self {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let session = session(text, "Letter");
        (session.join_project(vault.clone(), project.clone())).unwrap();
        propose(&session, &[found, "Lee"]);
        if replaced {
            session.replace_all().unwrap();
        }
        let letter = Self {
            vault,
            project,
            session,
            _scratch: scratch,
        };
        let m = letter.mentions();
        let lee = m[1].identity.clone().unwrap();
        letter.review(match two {
            Two::SameAsLee => ReviewAction::SameAs {
                mention: m[2].id,
                scope: Scope::This,
                target: lee,
            },
            _ => ReviewAction::NewAlias { mention: m[2].id },
        });
        letter.save(case);
        let m = letter.mentions();
        match two {
            Two::Merged | Two::MergedIntoLee => {
                let into = if two == Two::Merged { &m[0] } else { &m[1] };
                let merge = ReviewAction::Link {
                    from: m[2].identity.clone().unwrap(),
                    into: into.identity.clone().unwrap(),
                };
                letter.review(merge);
            }
            Two::MergedInTheList => letter.in_list(|vault, project, second| {
                let first = letter.names()[0].0.clone();
                vault.merge_name(project, second, first).unwrap();
            }),
            _ => {}
        }
        letter.save(case);
        letter
    }

    fn review(&self, action: ReviewAction) {
        self.session.review(action).unwrap();
    }

    fn save(&self, case: &str) -> String {
        (self
            .session
            .save_into_vault(self.vault.clone())
            .expect(case))
        .id
    }

    fn reopen(&mut self, case: &str) {
        let id = self.save(case);
        self.session = reopened(&self.vault, &id).0;
    }

    /// Each name's id and own wordings, in the order they were made: the
    /// first mention's, Lee's, then the second mention's.
    fn names(&self) -> Vec<(String, Vec<String>)> {
        let owner = mdoc_vault::Owner::Project(self.project.clone());
        let names = self.vault.store().names(&owner).unwrap();
        (mdoc_pii::names::Names::names(names.as_ref()).into_iter())
            .map(|n| {
                let words = n.wordings.iter().map(|(_, w)| w.to_string()).collect();
                (n.id, words)
            })
            .collect()
    }

    /// An action of the names list on the second mention's own name.
    fn in_list(&self, act: impl Fn(&Vault, String, String)) {
        let second = self.names()[2].0.clone();
        act(&self.vault, self.project.clone(), second);
        self.session.follow_names().unwrap();
    }

    fn mentions(&self) -> Vec<Mention> {
        let mut mentions = self.session.snapshot().unwrap().mentions;
        mentions.sort_by_key(|m| m.range.start);
        mentions
    }

    /// Each mention's words and the alias of who it is.
    fn shown(&self) -> Vec<(String, String)> {
        let rows = self.session.snapshot().unwrap().identities;
        (self.mentions().into_iter())
            .map(|m| {
                let who = rows.iter().find(|row| Some(&row.id) == m.identity.as_ref());
                (m.original, who.unwrap().alias.clone())
            })
            .collect()
    }

    /// The words of mention `at`, `from` now, become `to`.
    fn fix(&self, at: usize, to: &str) {
        let mention = self.mentions()[at].id;
        let draft = self.session.fix_words_draft(mention).unwrap();
        let near = draft.wording.start.saturating_sub(3) as usize;
        let start = near + draft.snapshot.text[near..].find(to).unwrap();
        let words = TextRange {
            start: start as u64,
            end: (start + to.len()) as u64,
        };
        self.review(ReviewAction::FixWords { mention, words });
    }
}

/// A test for each way the two names came apart, side by side: one test of
/// all of them came near nextest's two minutes on a hosted Windows runner.
mod each_corrected_mention_keeps_its_own_name {
    use super::{Two, each_corrected};

    #[test]
    fn after_a_new_alias() {
        each_corrected(Two::NewAlias);
    }

    #[test]
    fn after_a_merge() {
        each_corrected(Two::Merged);
    }

    #[test]
    fn after_a_merge_in_the_list() {
        each_corrected(Two::MergedInTheList);
    }

    #[test]
    fn after_a_merge_into_lee() {
        each_corrected(Two::MergedIntoLee);
    }

    #[test]
    fn after_same_as_lee() {
        each_corrected(Two::SameAsLee);
    }
}

fn each_corrected(two: Two) {
    let mut wrong = Vec::new();
    for (text, found, to) in LETTERS {
        {
            for n in 0..8 {
                let (replaced, reopen, at) = (n % 2 == 0, n / 2 % 2 == 1, n / 4 * 2);
                let case = format!(
                    "{found} to {to}, {two:?}, replaced {replaced}, reopen {reopen}, on {at}"
                );
                let holds = std::panic::catch_unwind(|| {
                    fixed(text, found, to, two, (replaced, reopen, at), &case)
                });
                match holds {
                    Ok(Ok(())) => {}
                    Ok(Err(why)) => wrong.push(format!("{case}: {why}")),
                    Err(_) => wrong.push(format!("{case}: refused")),
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
}

fn fixed(
    text: &str,
    found: &str,
    to: &str,
    two: Two,
    (replaced, reopen, at): (bool, bool, usize),
    case: &str,
) -> Result<(), String> {
    let mut letter = Letter::new(text, found, two, replaced, case);
    if reopen {
        letter.reopen(case);
    }
    let before = letter.shown();
    let was = letter.session.snapshot().unwrap().text;
    letter.fix(at, to);
    let mut want = before.clone();
    for mention in [0, 2] {
        want[mention].0 = to.into();
    }
    let same = |shown: Vec<_>, want: &Vec<(String, String)>, when: &str| match shown == *want {
        true => Ok(()),
        false => Err(format!("{when}: {shown:?}, not {want:?}")),
    };
    same(letter.shown(), &want, "fixed")?;
    letter.save(case);
    let again = reopened(&letter.vault, &letter.save(case)).0;
    let fixed = std::mem::replace(&mut letter.session, again);
    same(letter.shown(), &want, "reopened")?;
    // Only the names of the corrected mentions got the words.
    let held: Vec<bool> = (letter.names().iter())
        .map(|(_, words)| words.iter().any(|w| w == to))
        .collect();
    let of = match two {
        Two::SameAsLee => vec![true, true],
        _ => vec![true, false, true],
    };
    if held != of {
        return Err(format!("the words are in {:?}", letter.names()));
    }
    letter.session = fixed;
    letter.review(ReviewAction::Undo);
    same(letter.shown(), &before, "undone")?;
    if letter.session.snapshot().unwrap().text != was {
        return Err("Undo leaves another text".into());
    }
    letter.review(ReviewAction::Redo);
    same(letter.shown(), &want, "redone")?;
    letter.save(case);
    if matches!(two, Two::Merged | Two::MergedInTheList | Two::MergedIntoLee) {
        letter.in_list(|vault, project, second| vault.unmerge_name(project, second).unwrap());
        let shown = letter.shown();
        let aliases: std::collections::HashSet<_> = shown.iter().map(|(_, a)| a).collect();
        if aliases.len() != 3 {
            return Err(format!("unmerged: {shown:?}"));
        }
    }
    Ok(())
}

/// #1987, case 2: words widened and narrowed back are the same person's.
#[test]
fn words_widened_and_narrowed_back_keep_their_person() {
    for replaced in [false, true] {
        let (text, found, to) = LETTERS[1];
        let letter = Letter::new(text, found, Two::NewAlias, replaced, "both");
        let before = letter.shown();
        letter.fix(2, to);
        letter.fix(2, found);
        assert_eq!(letter.shown(), before, "replaced {replaced}");
        letter.save("back");
    }
}

/// #1987: words narrowed and widened back are all there for a Keep.
#[test]
fn words_narrowed_and_widened_back_are_kept_whole() {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let text = "Ann Ray met Lee.";
    let (session, _) = saved(&vault, Some(&project), text, &["Ann Ray", "Lee"], "Letter");
    let letter = Letter {
        vault,
        project,
        session,
        _scratch: scratch,
    };
    letter.fix(0, "Ann");
    letter.fix(0, "Ann Ray");
    letter.save("widened back");
    let id = id_of(&letter.vault, &letter.project, "Ann Ray");
    assert_eq!(letter.names()[0].0, id);
    let keep = ReviewAction::Keep {
        mention: letter.mentions()[0].id,
        scope: Scope::This,
    };
    let kept = letter.session.review(keep).unwrap().text;
    assert!(kept.starts_with("Ann Ray met "), "{kept}");
}

/// Whose the second name is, and who holds its new words already.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Apart {
    /// mdoc found both names: the corrected mention joins the first.
    Found,
    /// The same, the first renamed.
    FirstRenamed,
    /// The user told the second apart.
    MarkedByHand,
    Renamed,
    RenamedHere,
    MergedIntoCyd,
    NewAlias,
    /// The first's one mention is Cyd's now, who holds the words as given.
    OnlyGiven,
    /// Two mentions of the words, each of its own name.
    TwoHolders,
}

/// In two halves, side by side, for the time a hosted Windows runner takes.
mod a_mention_corrected_to_another_name_s_words_joins_it_only_where_mdoc_told_them_apart {
    use super::{Apart, corrected_apart};

    #[test]
    fn by_a_find_a_rename_or_a_mark() {
        corrected_apart(&[
            Apart::Found,
            Apart::FirstRenamed,
            Apart::MarkedByHand,
            Apart::Renamed,
            Apart::RenamedHere,
        ]);
    }

    #[test]
    fn by_a_merge_an_alias_or_two_holders() {
        corrected_apart(&[
            Apart::MergedIntoCyd,
            Apart::NewAlias,
            Apart::OnlyGiven,
            Apart::TwoHolders,
        ]);
    }
}

fn corrected_apart(aparts: &[Apart]) {
    let mut wrong = Vec::new();
    for &apart in aparts {
        for (replaced, reopen) in [(false, false), (false, true), (true, false), (true, true)] {
            let case = format!("{apart:?}, replaced {replaced}, reopen {reopen}");
            match std::panic::catch_unwind(|| joined(apart, replaced, reopen, &case)) {
                Ok(Ok(())) => {}
                Ok(Err(why)) => wrong.push(format!("{case}: {why}")),
                Err(_) => wrong.push(format!("{case}: refused")),
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
}

fn joined(apart: Apart, replaced: bool, reopen: bool, case: &str) -> Result<(), String> {
    let text = match apart {
        Apart::TwoHolders => "Ann Lee met Cyd Fox. Then Ann Lee Ray paid. Ann Lee left.",
        _ => "Ann Lee met Cyd Fox. Then Ann Lee Ray paid.",
    };
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let session = session(text, "Letter");
    (session.join_project(vault.clone(), project.clone())).unwrap();
    let mut letter = Letter {
        vault,
        project,
        session,
        _scratch: scratch,
    };
    if apart == Apart::MarkedByHand {
        propose(&letter.session, &["Ann Lee", "Cyd Fox"]);
        letter.review(ReviewAction::Mark {
            range: at(text, "Ann Lee Ray", 0),
            category: Some(Category::Person),
        });
    } else {
        propose(&letter.session, &["Ann Lee", "Cyd Fox", "Ann Lee Ray"]);
    }
    if replaced {
        letter.session.replace_all().unwrap();
    }
    letter.save(case);
    let m = letter.mentions();
    let rename = |at: usize, scope: Scope| ReviewAction::Rename {
        mention: m[at].id,
        scope,
        alias: "CLIENT".into(),
    };
    let action = match apart {
        Apart::Found | Apart::MarkedByHand => None,
        Apart::FirstRenamed => Some(rename(0, Scope::All)),
        Apart::Renamed => Some(rename(2, Scope::All)),
        Apart::RenamedHere => Some(rename(2, Scope::This)),
        Apart::MergedIntoCyd => Some(ReviewAction::Link {
            from: m[2].identity.clone().unwrap(),
            into: m[1].identity.clone().unwrap(),
        }),
        Apart::NewAlias => Some(ReviewAction::NewAlias { mention: m[2].id }),
        Apart::OnlyGiven => Some(ReviewAction::SameAs {
            mention: m[0].id,
            scope: Scope::This,
            target: m[1].identity.clone().unwrap(),
        }),
        Apart::TwoHolders => Some(ReviewAction::NewAlias { mention: m[3].id }),
    };
    if let Some(action) = action {
        letter.review(action);
    }
    letter.save(case);
    if reopen {
        letter.reopen(case);
    }
    let before = letter.shown();
    let was = letter.session.snapshot().unwrap().text;
    let names = letter.names().len();
    let reply = format!("{} agreed.", before[2].1);
    let restored = |letter: &Letter| letter.session.table_reads(reply.clone()).unwrap().text;
    let of_old = restored(&letter);
    letter.fix(2, "Ann Lee");
    let mut want = before.clone();
    want[2].0 = "Ann Lee".into();
    if matches!(apart, Apart::Found | Apart::FirstRenamed) {
        want[2].1 = before[0].1.clone();
        if of_old != "Ann Lee Ray agreed." || restored(&letter) != of_old {
            return Err(format!("a reply restores {:?}", restored(&letter)));
        }
    }
    let same = |shown: Vec<_>, want: &Vec<(String, String)>, when: &str| match shown == *want {
        true => Ok(()),
        false => Err(format!("{when}: {shown:?}, not {want:?}")),
    };
    same(letter.shown(), &want, "fixed")?;
    let again = reopened(&letter.vault, &letter.save(case)).0;
    let fixed = std::mem::replace(&mut letter.session, again);
    same(letter.shown(), &want, "reopened")?;
    if matches!(apart, Apart::Found | Apart::FirstRenamed) && restored(&letter) != of_old {
        return Err(format!("a reply restores {:?}", restored(&letter)));
    }
    if letter.names().len() != names {
        return Err(format!("names made: {:?}", letter.names()));
    }
    letter.session = fixed;
    letter.review(ReviewAction::Undo);
    same(letter.shown(), &before, "undone")?;
    if letter.session.snapshot().unwrap().text != was || restored(&letter) != of_old {
        return Err("Undo leaves another text or reply".into());
    }
    let again = reopened(&letter.vault, &letter.save(case)).0;
    let undone = std::mem::replace(&mut letter.session, again);
    same(letter.shown(), &before, "undone and reopened")?;
    letter.session = undone;
    letter.review(ReviewAction::Redo);
    same(letter.shown(), &want, "redone")?;
    letter.save(case);
    Ok(())
}

/// After a correction and a reopen, text typed since is proposed wherever it
/// has the old words: as the corrected ones inside them, or, where the new
/// ones are longer, as the old ones.
#[test]
fn old_words_typed_after_a_correction_are_proposed_after_a_reopen() {
    for (text, found, at, to, typed, want) in [
        (
            "Ann Lee met Cyd Fox. Then Ann Lee Ray paid.",
            vec!["Ann Lee", "Cyd Fox", "Ann Lee Ray"],
            2,
            "Ann Lee",
            " Ann Lee Ray left.",
            ["Ann Lee", "Cyd Fox", "Ann Lee", "Ann Lee"].as_slice(),
        ),
        (
            "Cyd Fox met Ann Lee.",
            vec!["Cyd Fox", "Ann"],
            1,
            "Ann Lee",
            " Ann left.",
            ["Cyd Fox", "Ann Lee", "Ann"].as_slice(),
        ),
    ] {
        for typed_after in [false, true] {
            let scratch = Scratch::new();
            let vault = vault(&scratch);
            let project = vault.create_project("Lease".into()).unwrap().id;
            let (session, _) = saved(&vault, Some(&project), text, &found, "Letter");
            let mut letter = Letter {
                vault,
                project,
                session,
                _scratch: scratch,
            };
            letter.fix(at, to);
            if typed_after {
                letter.reopen("corrected");
            }
            let end = letter.session.snapshot().unwrap().text.len() as u64;
            (letter.session)
                .type_text(TextRange { start: end, end }, typed.into())
                .unwrap();
            letter.reopen("typed");
            let shown: Vec<String> = letter.shown().into_iter().map(|(words, _)| words).collect();
            assert_eq!(shown, want, "{typed}, after a reopen {typed_after}");
        }
    }
}

/// #1982: the second person's mention, merged into the first, reopened, kept
/// and replaced again, is the second person's once they come apart.
#[test]
fn a_merged_mention_kept_and_replaced_after_a_reopen_stays_its_own() {
    for two in [Two::Merged, Two::MergedInTheList] {
        for between in [false, true] {
            let case = format!("{two:?}, reopened between {between}");
            let mut letter = Letter::new("Alex met Lee. Alex left.", "Alex", two, true, &case);
            letter.reopen(&case);
            let (mention, scope) = (letter.mentions()[2].id, Scope::This);
            letter.review(ReviewAction::Keep { mention, scope });
            let text = letter.session.snapshot().unwrap().text;
            assert!(text.ends_with("Alex left."), "{case}: {text}");
            if between {
                letter.reopen(&case);
            }
            let mention = letter.mentions()[2].id;
            letter.review(ReviewAction::Replace { mention, scope });
            letter.save(&case);
            letter.in_list(|vault, project, second| vault.unmerge_name(project, second).unwrap());
            for _ in 0..2 {
                let shown = letter.shown();
                assert_eq!(shown[0], ("Alex".into(), "PERSON_1".into()), "{case}");
                assert_eq!(shown[2], ("Alex".into(), "PERSON_3".into()), "{case}");
                letter.reopen(&case);
            }
        }
    }
}
