//! What a name still reads as after one of its mentions went to another name
//! (#2089), or a correction took a word from it (#2000).
use super::*;
use crate::document_session::{review::Scope, snapshot::Mention};
use mdoc_pii::names::{Held, Names};

const TEXT: &str = "Анна Петрова писала. Анны Петровой нет. С Анной Петровой был Bob.";

/// A name's words, each with how it holds it.
type Words = Vec<(String, Option<Held>)>;

struct Letter {
    vault: Arc<Vault>,
    project: String,
    session: Arc<DocumentSession>,
    _scratch: Scratch,
}

impl Letter {
    fn new(text: &str, found: &[&str]) -> Self {
        let scratch = Scratch::new();
        let vault = vault(&scratch);
        let project = vault.create_project("Lease".into()).unwrap().id;
        let session = session(text, "Letter");
        (session.join_project(vault.clone(), project.clone())).unwrap();
        propose(&session, found);
        Self {
            vault,
            project,
            session,
            _scratch: scratch,
        }
    }

    fn mention(&self, words: &str) -> Mention {
        let mentions = self.session.snapshot().unwrap().mentions;
        (mentions.into_iter().find(|m| m.original == words)).expect(words)
    }

    fn review(&self, action: ReviewAction) {
        self.session.review(action).unwrap();
    }

    /// `words` become `to`, a part of them.
    fn fix(&self, words: &str, to: &str) {
        let mention = self.mention(words).id;
        let draft = self.session.fix_words_draft(mention).unwrap();
        let from = draft.wording.start as usize;
        let start = (from + draft.snapshot.text[from..].find(to).unwrap()) as u64;
        let words = TextRange {
            start,
            end: start + to.len() as u64,
        };
        self.review(ReviewAction::FixWords { mention, words });
    }

    fn new_alias(&self, words: &str) {
        let mention = self.mention(words).id;
        self.review(ReviewAction::NewAlias { mention });
    }

    fn reopen(&mut self) {
        let id = self.session.save_into_vault(self.vault.clone()).unwrap().id;
        self.session = reopened(&self.vault, &id).0;
    }

    /// Each name's alias, with its words in order and how it holds them.
    fn names(&self) -> Vec<(String, Words)> {
        self.session.save_into_vault(self.vault.clone()).unwrap();
        let owner = mdoc_vault::Owner::Project(self.project.clone());
        let names = self.vault.store().names(&owner).unwrap();
        (Names::names(names.as_ref()).into_iter())
            .map(|name| {
                let mut words: Vec<_> = (name.wordings.iter())
                    .map(|(id, words)| (words.to_string(), name.held(id)))
                    .collect();
                words.sort_by(|a, b| a.0.cmp(&b.0));
                (name.alias.clone(), words)
            })
            .collect()
    }

    /// How the first name, Анна's, holds `words`.
    fn held(&self, words: &str) -> Option<Held> {
        let first = self.names().remove(0).1;
        (first.into_iter().find(|(held, _)| held == words))
            .expect(words)
            .1
    }

    fn reads(&self, reply: &str) -> String {
        self.session.table_reads(reply.into()).unwrap().text
    }
}

/// New alias and Same as on one mention take the parts of its words with
/// them; Undo brings all back, and Redo takes them again.
#[test]
fn a_name_does_not_read_as_a_part_of_the_words_that_left_it() {
    for n in 0..4 {
        let (same_as, reopen) = (n % 2 == 1, n / 2 == 1);
        let case = format!("Same as {same_as}, reopened {reopen}");
        let text = "Анна Петрова писала. Анны Петровой нет. Bob left.";
        let mut letter = Letter::new(text, &["Анна Петрова", "Петровой", "Bob"]);
        letter.fix("Анна Петрова", "Анна");
        letter.session.replace_all().unwrap();
        if reopen {
            letter.reopen();
        }
        let before = letter.names();
        assert_eq!(letter.held("Петровой"), None, "{case}");
        if same_as {
            letter.review(ReviewAction::SameAs {
                mention: letter.mention("Анны Петровой").id,
                scope: Scope::This,
                target: letter.mention("Bob").identity.unwrap(),
            });
        } else {
            letter.new_alias("Анны Петровой");
        }
        let after = letter.names();
        assert_eq!(letter.held("Петровой"), Some(Held::Left), "{case}");
        assert_eq!(letter.reads("PERSON_1"), "Анна", "{case}");
        letter.review(ReviewAction::Undo);
        let undone = letter.names();
        assert_eq!(undone[0], before[0], "{case}");
        letter.review(ReviewAction::Redo);
        assert_eq!(letter.names()[0], after[0], "{case}");
    }
}

/// Words that a mention left behind still shows stay.
#[test]
fn a_part_another_mention_shows_stays() {
    let letter = Letter::new(TEXT, &["Анна Петрова", "Петровой"]);
    letter.session.replace_all().unwrap();
    letter.new_alias("Анны Петровой");
    assert_eq!(letter.held("Анны Петровой"), Some(Held::Left));
    assert_eq!(letter.held("Петровой"), None);
    letter.new_alias("Анной Петровой");
    assert_eq!(letter.held("Петровой"), Some(Held::Left));
}

/// Words the user fixed never leave as a part of another mention's, and
/// leave with the last mention that says them.
#[test]
fn fixed_words_leave_only_with_their_own_last_mention() {
    let fixed = || {
        let letter = Letter::new(TEXT, &["Анна Петрова", "Петровой"]);
        letter.fix("Анны Петровой", "Петровой");
        letter
    };
    let letter = fixed();
    letter.review(ReviewAction::Keep {
        mention: letter.mention("Петровой").id,
        scope: Scope::This,
    });
    letter.new_alias("Анной Петровой");
    assert_eq!(letter.held("Анной Петровой"), Some(Held::Left));
    assert_eq!(letter.held("Петровой"), None);

    let letter = fixed();
    let before = letter.names().remove(0);
    letter.new_alias("Петровой");
    assert_eq!(letter.held("Петровой"), Some(Held::Left));
    letter.review(ReviewAction::Undo);
    assert_eq!(letter.names().remove(0), before);
}

/// A Rename decides a name's words, the parts too: none leaves.
#[test]
fn no_part_leaves_a_renamed_name() {
    let letter = Letter::new(TEXT, &["Анна Петрова", "Петровой"]);
    letter.review(ReviewAction::Rename {
        mention: letter.mention("Анна Петрова").id,
        scope: Scope::All,
        alias: "Tenant".into(),
    });
    let before = letter.names().remove(0);
    letter.new_alias("Анны Петровой");
    letter.new_alias("Анной Петровой");
    assert_eq!(letter.names().remove(0), before);
}

/// Same as lent the name its only words: they speak before the ones that
/// left it, also where the document moves.
#[test]
fn a_name_reads_as_a_lent_word_before_one_that_left() {
    let letter = Letter::new("Dee met Leeds.", &["Dee", "Leeds"]);
    letter.session.replace_all().unwrap();
    letter.review(ReviewAction::SameAs {
        mention: letter.mention("Dee").id,
        scope: Scope::This,
        target: letter.mention("Leeds").identity.unwrap(),
    });
    letter.new_alias("Leeds");
    let text = letter.session.snapshot().unwrap().text;
    let dee = text.split(' ').next().unwrap();
    assert_eq!(letter.reads(dee), "Dee");
    let id = (letter.session.save_into_vault(letter.vault.clone()))
        .unwrap()
        .id;
    let there = letter.vault.create_project("Other".into()).unwrap().id;
    (letter.vault.move_document(id.clone(), Some(there), vec![])).unwrap();
    let (session, view) = reopened(&letter.vault, &id);
    let dee = view.text.split(' ').next().unwrap();
    assert_eq!(session.table_reads(dee.into()).unwrap().text, "Dee");
}

/// Fix the words took "Lee" from Ann, whose "Lee" is Lee Kim's now: a reply
/// reads her as Ann (#2000).
#[test]
fn a_name_does_not_read_as_a_word_a_correction_took_from_it() {
    let text = "Lee Kim wrote. Ms Lee came. Lee sat with Ann Lee.";
    for (by_hand, found) in [
        (true, &["Ann Lee"][..]),
        (true, &["Ann Lee", "Lee"]),
        (false, &["Lee Kim", "Ann Lee"]),
        (false, &["Lee", "Lee Kim", "Ann Lee"]),
    ] {
        let letter = Letter::new(text, if by_hand { &[] } else { found });
        if by_hand {
            letter.review(ReviewAction::Mark {
                range: at(text, "Lee Kim", 0),
                category: Some(Category::Person),
            });
            propose(&letter.session, found);
        }
        letter.fix("Ann Lee", "Ann");
        let copy = letter.session.replace_all().unwrap().text;
        letter
            .session
            .save_into_vault(letter.vault.clone())
            .unwrap();
        let sat = copy.split_once("came. ").unwrap().1;
        let ann = sat.split(' ').nth(3).unwrap();
        assert_eq!(letter.reads(ann), "Ann", "{by_hand} {found:?}: {copy}");
    }
}
