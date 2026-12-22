//! #1732: New alias splits a replaced occurrence off under a wording its
//! table holds now: a Forget since writes no wording back (names.md,
//! `forget`; Decision 16).
use super::{
    forgotten::{id_of, replaced_bob, text},
    *,
};

/// New alias on an occurrence of a name forgotten since is refused, as
/// every other action on a forgotten name is: the text stays, and no name
/// holds the forgotten wording.
#[test]
fn new_alias_on_a_forgotten_name_s_occurrence_writes_no_wording_back() {
    for elsewhere in [false, true] {
        let when = format!("elsewhere {elsewhere}");
        let scratch = Scratch::new();
        let (vault, project, _, session) = replaced_bob(&scratch);
        let by = if elsewhere {
            self::vault(&scratch)
        } else {
            vault.clone()
        };
        let bob = id_of(&by, &project, "Bob Hart");
        forget_group(&by, &project, &bob).unwrap();
        if elsewhere {
            session.follow_names().unwrap();
        }
        let before = text(&session);
        let alias = at(&before, "PERSON_2", 0);
        assert!(session.new_alias(alias).is_err(), "{when}");
        assert_eq!(text(&session), before, "{when}");
        let names = table(&vault, mdoc_vault::Owner::Project(project.clone()));
        assert!(
            !names
                .iter()
                .any(|(_, wordings)| wordings.contains("Bob Hart")),
            "{when}: {names:?}"
        );
    }
}
