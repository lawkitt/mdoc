//! Fix the words, saved and opened again.
use super::*;
use crate::document_session::snapshot::Mention;

struct Letter {
    vault: Arc<Vault>,
    session: Arc<DocumentSession>,
    _scratch: Scratch,
}

impl Letter {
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
                let who = rows.iter().find(|row| Some(row.id) == m.identity);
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
