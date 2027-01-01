//! What is decided on the review screen, and Undo.
use super::*;

/// A mention keeps its id through Replace, Keep, Undo and Redo, and each step
/// says what it did.
#[test]
fn mentions_keep_their_ids_and_undo_goes_step_by_step() {
    let phone = Phone::new();
    let text = "Ann Lee met Bob Hart. Ann Lee left.";
    let session = phone.scanned(text, &["Ann Lee", "Bob Hart"], None);
    let (ann, bob) = (
        mention(&session, "Ann Lee", 1),
        mention(&session, "Bob Hart", 0),
    );
    let states = |snapshot: &ReviewSnapshot| -> Vec<_> {
        let mentions = snapshot.mentions.iter();
        mentions.map(|one| (one.id, one.state)).collect()
    };
    let (this, all) = (Scope::This, Scope::All);
    let act = |action| session.review(action).unwrap();
    let replaced = act(ReviewAction::Replace {
        mention: ann,
        scope: this,
    });
    assert_eq!(replaced.text, "Ann Lee met Bob Hart. PERSON_1 left.");
    let kept = act(ReviewAction::Keep {
        mention: bob,
        scope: all,
    });
    assert_eq!((kept.proposed, kept.replaced, kept.kept), (1, 1, 1));
    let step = kept.undo_step.clone().unwrap();
    assert_eq!(step.label, "Keep · Bob Hart");
    assert_eq!(step.range, Some(at(&kept.text, "Bob Hart")));
    let everything = act(ReviewAction::ReplaceAll);
    assert_eq!(everything.text, "PERSON_1 met Bob Hart. PERSON_1 left.");
    assert_eq!(states(&act(ReviewAction::Undo)), states(&kept));
    assert_eq!(states(&act(ReviewAction::Undo)), states(&replaced));
    act(ReviewAction::Redo);
    assert_eq!(states(&act(ReviewAction::Redo)), states(&everything));
    let gone = ReviewAction::Keep {
        mention: 999,
        scope: this,
    };
    assert!(matches!(session.review(gone), Err(ReviewError::NotFound)));
}

/// What the phones say before a Keep is what it then shows: of all of a name
/// only the places with the same words.
#[test]
fn a_keep_shows_as_many_places_as_it_said() {
    let phone = Phone::new();
    let text = "Bennett paid. Maya Bennett signed. Maya Bennett left.";
    for (words, places) in [("Maya Bennett", 2), ("Bennett", 1)] {
        let session = phone.scanned(text, &["Maya Bennett", "Bennett"], None);
        session.review(ReviewAction::ReplaceAll).unwrap();
        let mention = mention(&session, words, 0);
        assert_eq!(session.leaves(mention, Scope::This).unwrap(), 1);
        assert_eq!(session.leaves(mention, Scope::All).unwrap(), places);
        let scope = Scope::All;
        let kept = session.review(ReviewAction::Keep { mention, scope });
        assert_eq!(kept.unwrap().kept, u64::from(places), "{words}");
    }
}

/// Sample names: longest first, composed and decomposed letters alike.
#[test]
fn proposed_names_are_found_in_either_normal_form() {
    let phone = Phone::new();
    let text = "Zoe\u{308} Lane met Maya Bennett.";
    let session = phone.read(text);
    let snapshot = propose(&session, &["Zo\u{eb} Lane", "Bennett", "Maya Bennett"]);
    let found: Vec<_> = (snapshot.mentions.iter())
        .map(|one| one.original.as_str())
        .collect();
    assert_eq!(found, ["Zoe\u{308} Lane", "Maya Bennett"]);
}

/// A label is changed for the whole Project and is no step of Undo; one that
/// is a word of a known name is refused.
#[test]
fn a_rename_changes_the_label_and_keeps_the_number() {
    let phone = Phone::new();
    let session = phone.scanned(LETTER, &["Ann Lee", "Bob Hart"], None);
    session.review(ReviewAction::ReplaceAll).unwrap();
    let rename = |label: &str| {
        session.review(ReviewAction::Rename {
            mention: mention(&session, "Ann Lee", 0),
            scope: Scope::All,
            label: label.into(),
        })
    };
    assert_eq!(
        rename("CLIENT").unwrap().text,
        "CLIENT_1 met PERSON_2 and Cy Moss."
    );
    assert!(matches!(rename("HART"), Err(ReviewError::KnownWord)));
    assert!(matches!(rename("клиент 5"), Err(ReviewError::NoLabel)));
    let undone = session.review(ReviewAction::Undo).unwrap();
    assert_eq!(undone.text, LETTER);
    let redone = session.review(ReviewAction::Redo).unwrap();
    assert_eq!(redone.text, "CLIENT_1 met PERSON_2 and Cy Moss.");
}

/// Fix the words on a replaced name: the draft shows its original as a
/// proposal, the handles' reach stops at the line's end, and the mention stays
/// replaced, as one step the toast names.
#[test]
fn fix_the_words_runs_from_the_draft() {
    let phone = Phone::new();
    let text = "Mr Ann Lee signed.\nMr Ann Lee paid.";
    let session = phone.scanned(text, &["Mr Ann Lee"], None);
    let replaced = session.review(ReviewAction::ReplaceAll).unwrap();
    assert_eq!(replaced.text, "PERSON_1 signed.\nPERSON_1 paid.");
    let mention = mention(&session, "Mr Ann Lee", 0);
    let draft = session.fix_words_draft(mention).unwrap();
    assert_eq!(draft.snapshot.text, "Mr Ann Lee signed.\nPERSON_1 paid.");
    assert_ne!(draft.snapshot.text_revision, replaced.text_revision);
    let shown = &draft.snapshot.mentions;
    assert_eq!(
        (shown[0].range, shown[0].state),
        (draft.wording, MentionState::Proposed)
    );
    assert_eq!(shown[1].range, TextRange { start: 19, end: 27 });
    assert_eq!(draft.bounds, TextRange { start: 0, end: 18 });
    let words = TextRange { start: 2, end: 17 };
    let target = session.fix_words_target(mention, words).unwrap();
    assert_eq!(target.wording, "Ann Lee signed");
    let words = TextRange { start: 3, end: 10 };
    let fixed = (session.review(ReviewAction::FixWords { mention, words })).unwrap();
    assert!(fixed.text.starts_with("Mr PERSON_1 signed.\n"), "{fixed:?}");
    let step = fixed.undo_step.unwrap();
    assert_eq!(step.label, "Fix the words · Ann Lee");
    assert_eq!(step.range, Some(TextRange { start: 3, end: 11 }));
    let undone = session.review(ReviewAction::Undo).unwrap();
    assert_eq!(undone.text, replaced.text);
}

/// Typing is one step for a run of letters, and an alias typed into goes
/// whole: the view is told what else to change.
#[test]
fn typing_undoes_and_takes_a_broken_alias_away() {
    let phone = Phone::new();
    let session = phone.scanned("Ann Lee wrote.", &["Ann Lee"], None);
    session.review(ReviewAction::ReplaceAll).unwrap();
    for letter in ["O", "k"] {
        type_at_end(&session, letter);
    }
    let undone = session.review(ReviewAction::Undo).unwrap();
    assert_eq!(undone.text, "PERSON_1 wrote.");
    session.review(ReviewAction::Redo).unwrap();

    let mut view = "PERSON_1 wrote.Ok".to_owned();
    view.insert(3, 'x');
    let typed = type_at(&session, TextRange { start: 3, end: 3 }, "x");
    let typed = typed.unwrap();
    assert!(typed.broke_alias);
    for edit in &typed.edits {
        view.replace_range(span(edit.range), &edit.text);
    }
    let now = session.snapshot().unwrap();
    assert_eq!(view, now.text);
    assert_eq!(typed.utf16_len, now.text.encode_utf16().count() as u64);
    assert_eq!(typed.text_revision, now.text_revision);
    assert_eq!(now.replaced, 0);
    let undone = session.review(ReviewAction::Undo).unwrap();
    assert_eq!(
        (undone.text.as_str(), undone.replaced),
        ("PERSON_1 wrote.Ok", 1)
    );

    let outside = TextRange { start: 90, end: 91 };
    assert!(type_at(&session, outside, "x").is_err());
}

/// A name typed at the end is asked about at Done, and a scan again keeps
/// every decision.
#[test]
fn typed_names_are_found_at_done() {
    let phone = Phone::new();
    let session = phone.read("Write to ann@example.com today.");
    assert_eq!(session.scan(None, None).unwrap().proposed, 1);
    replace(&session, "ann@example.com");
    type_at_end(&session, " Copy bob@example.com.");
    session.discover().unwrap();
    let done = session.scan_edits(None, None).unwrap();
    assert_eq!((done.proposed, done.replaced), (1, 1));
    let again = session.scan(None, None).unwrap();
    assert_eq!((again.proposed, again.replaced), (1, 1));
    assert_eq!(again.phase, DocumentPhase::Reviewing);
}

/// A letter pasted over itself is text that nobody answered for yet, also in
/// the paragraphs that read as before (#2343). What stands beside the paste
/// keeps its answers.
#[test]
fn a_letter_pasted_over_itself_is_asked_about_again() {
    let (ann, bob) = ("ann@example.com", "bob@example.com");
    let text = format!("Dear Sir,\n\n{ann} wrote on Monday.\n\n{bob} paid.");
    let all = TextRange::of(&(0..text.len()));
    let phone = Phone::new();
    let answered = || {
        let session = phone.read(&text);
        session.scan(None, None).unwrap();
        let (mention, scope) = (mention(&session, ann, 0), Scope::All);
        let action = ReviewAction::NotAName { mention, scope };
        assert_eq!(asked(&session.review(action).unwrap()), [bob]);
        session
    };
    let hers = format!("{ann} wrote on Monday.");
    let pastes = [
        (all, format!("{text}\n\nYours")),
        (all, format!("Note\n\n{text}")),
        (all, text.replace("\n\nbob", "\n\nNew.\n\nbob")),
        (all, text.replace("paid", "pays")),
        (at(&text, &hers), format!("{hers}\n\nNew.")),
    ];
    for (range, new) in pastes {
        let session = answered();
        type_at(&session, range, &new).unwrap();
        let pasted = session.scan_edits(None, None).unwrap();
        assert_eq!(asked(&pasted), [ann, bob], "{new}");
        assert!(session.hand_off().is_err(), "{new}");
        let undone = session.review(ReviewAction::Undo).unwrap();
        assert_eq!(asked(&undone), [bob], "{new}");
        let redone = session.review(ReviewAction::Redo).unwrap();
        assert_eq!(asked(&redone), [ann, bob], "{new}");
    }
    for beside in ["Monday.", "Sir,"] {
        let session = answered();
        type_at(&session, at(&text, beside), &format!("{beside}\n\nNew.")).unwrap();
        assert_eq!(asked(&session.scan_edits(None, None).unwrap()), [bob]);
    }
}

/// The words that wait for an answer.
fn asked(now: &ReviewSnapshot) -> Vec<&str> {
    let mentions = now.mentions.iter();
    let open = mentions.filter(|one| one.state == MentionState::Proposed);
    open.map(|one| &one.original[..]).collect()
}

/// "Replace N and copy" replaces the selection's proposals alone, as one step,
/// and hands back the selection with the alias whole.
#[test]
fn replace_selection_is_one_undo_step() {
    let phone = Phone::new();
    let text = "Ann Lee signed the lease.\n\nBob Hart paid the rent.";
    let session = phone.scanned(text, &["Ann Lee", "Bob Hart"], None);
    let selection = at(text, "Lee signed");
    let not_clean = |proposals, known_names| SelectionCheck::NotClean {
        proposals,
        changed_since_scan: false,
        known_names,
    };
    let check = |range| session.check_selection(range).unwrap();
    assert_eq!(check(selection), not_clean(1, 0));
    let done = session.replace_selection(selection).unwrap();
    let text = &done.snapshot.text;
    assert_eq!(
        text,
        "PERSON_1 signed the lease.\n\nBob Hart paid the rent."
    );
    assert_eq!((done.replaced, done.snapshot.proposed), (1, 1));
    assert_eq!(&text[span(done.range)], "PERSON_1 signed");
    let step = done.snapshot.undo_step.unwrap();
    assert_eq!(step.label, "Replace in selection · 1");
    assert_eq!(check(done.range), SelectionCheck::Clean);
    let undone = session.review(ReviewAction::Undo).unwrap();
    assert_eq!(undone.proposed, 2);
    let unread = phone.read(text);
    let all = TextRange::of(&(0..text.len()));
    let check = unread.check_selection(all).unwrap();
    assert_eq!(check, SelectionCheck::NeverScanned);
}

/// × on a merge hint is kept: in the document's Project, or taken along into
/// the new one; until then a hint only suggests.
#[test]
fn a_merge_hint_only_suggests_and_stays_dismissed() {
    let phone = Phone::new();
    let project = phone.vault.create_project("Lease".into()).unwrap().id;
    for project in [Some(project.as_str()), None] {
        let text = "Maya Bennett met Ms Bennett.";
        let session = phone.scanned(text, &["Maya Bennett", "Ms Bennett"], project);
        let mut snapshot = session.review(ReviewAction::ReplaceAll).unwrap();
        if snapshot.identities.len() == 1 {
            let mention = mention(&session, "Ms Bennett", 0);
            snapshot = (session.review(ReviewAction::NewAlias { mention })).unwrap();
        }
        assert_eq!(snapshot.identities.len(), 2);
        assert_eq!(snapshot.link_hints.len(), 1, "{snapshot:#?}");
        let id = session.save_into_vault().unwrap().id;
        let reopened = phone.reopened(&id).snapshot().unwrap();
        assert_eq!(
            (reopened.identities.len(), reopened.link_hints.len()),
            (2, 1)
        );
        let hint = snapshot.link_hints[0].clone();
        let (from, into) = (hint.from, hint.into);
        let dismissed = session
            .review(ReviewAction::DismissHint { from, into })
            .unwrap();
        assert!(dismissed.link_hints.is_empty());
        if project.is_none() {
            session
                .move_to_new_project_in_vault("Fresh".into())
                .unwrap();
            assert!(session.snapshot().unwrap().link_hints.is_empty());
        }
        let reopened = phone.reopened(&id).snapshot().unwrap();
        assert!(reopened.link_hints.is_empty());
        assert_eq!(reopened.identities.len(), 2);
    }
}

/// Same as… for several names that nobody has a number for yet: one step.
#[test]
fn new_names_are_made_one_in_one_step() {
    let phone = Phone::new();
    let session = phone.scanned(LETTER, &["Ann Lee", "Bob Hart", "Cy Moss"], None);
    let asked = session.snapshot().unwrap();
    let from = ["Bob Hart", "Cy Moss"].map(|words| identity(&asked, words));
    let link = ReviewAction::Link {
        from: from.into(),
        into: identity(&asked, "Ann Lee"),
    };
    let linked = session.review(link).unwrap();
    assert_eq!(linked.text, "PERSON_1 met PERSON_1 and PERSON_1.");
    assert_eq!(linked.identities.len(), 1);
    let undone = session.review(ReviewAction::Undo).unwrap();
    assert_eq!(undone.text, asked.text);
    assert_eq!(undone.identities.len(), 3);
}

/// Two known names are combined, also in an Unfiled document, and taken apart
/// where the one that was combined stands.
#[test]
fn two_names_are_made_one_and_two_again() {
    let phone = Phone::new();
    let session = phone.scanned(LETTER, &["Ann Lee", "Bob Hart"], None);
    let replaced = session.review(ReviewAction::ReplaceAll).unwrap();
    let link = ReviewAction::Link {
        from: vec![identity(&replaced, "Bob Hart")],
        into: identity(&replaced, "Ann Lee"),
    };
    let linked = session.review(link).unwrap();
    assert_eq!(linked.text, "PERSON_1 met PERSON_1 and Cy Moss.");
    assert_eq!(linked.identities.len(), 1);
    let joined: Vec<_> = linked.mentions.iter().map(|one| one.joined).collect();
    assert_eq!(joined, [false, true]);
    let mention = linked.mentions[1].id;
    let apart = (session.review(ReviewAction::Separate { mention })).unwrap();
    assert_eq!(apart.text, replaced.text);
    assert_eq!(apart.identities.len(), 2);
}

/// A combined name is called as the one that was kept, though the other says
/// more, and though both had numbers of their own before the document moved.
#[test]
fn a_combined_name_reads_as_the_kept_one() {
    let phone = Phone::new();
    let project = phone.vault.create_project("Lease".into()).unwrap().id;
    let names = ["Ada Kern", "Clara Maria Voss"];
    let text = "Clara Maria Voss met Ada Kern.";
    let first = phone.scanned(text, &names, Some(&project));
    let ids = [first, phone.scanned(text, &names, None)].map(|session| {
        session.review(ReviewAction::ReplaceAll).unwrap();
        session.save_into_vault().unwrap().id
    });
    let moved = ids[1].clone();
    phone.vault.move_document(moved, Some(project)).unwrap();
    let session = phone.reopened(&ids[1]);
    let shown = session.snapshot().unwrap();
    let link = ReviewAction::Link {
        from: vec![identity(&shown, names[1])],
        into: identity(&shown, names[0]),
    };
    session.review(link).unwrap();
    for id in ids {
        let shown = phone.reopened(&id).snapshot().unwrap();
        assert_eq!(shown.identities[0].originals, names);
    }
}

/// Also while one of the two still waits for an answer.
#[test]
fn a_kept_name_comes_first_while_one_of_the_two_waits() {
    let names = ["Ada Kern", "Clara Maria Voss"];
    let text = "Clara Maria Voss met Ada Kern.";
    for replaced in names {
        let phone = Phone::new();
        let project = phone.vault.create_project("Lease".into()).unwrap().id;
        let first = phone.scanned(text, &names, Some(&project));
        first.review(ReviewAction::ReplaceAll).unwrap();
        first.save_into_vault().unwrap();
        let session = phone.scanned(text, &names, Some(&project));
        let shown = session.snapshot().unwrap();
        let of = identity(&shown, replaced);
        let mention = shown
            .mentions
            .iter()
            .find(|one| one.identity == of)
            .unwrap();
        let replace = ReviewAction::Replace {
            mention: mention.id,
            scope: Scope::All,
        };
        let shown = session.review(replace).unwrap();
        assert_eq!((shown.proposed, shown.replaced), (1, 1));
        let link = ReviewAction::Link {
            from: vec![identity(&shown, names[1])],
            into: identity(&shown, names[0]),
        };
        let linked = session.review(link).unwrap();
        assert_eq!(linked.identities[0].originals, names, "{replaced} replaced");
        let id = session.save_into_vault().unwrap().id;
        let again = phone.reopened(&id).snapshot().unwrap();
        assert_eq!(again.identities[0].originals, names, "{replaced} replaced");
    }
}

/// Somebody given to one who stands only in another document, one place or
/// all of the name, shows as that one here too. What looks alike is told by
/// this document's words alone.
#[test]
fn a_place_given_to_one_of_another_document_says_whose_it_is() {
    for whole in [false, true] {
        let phone = Phone::new();
        let project = phone.vault.create_project("Lease".into()).unwrap().id;
        let saved = [
            ("Ada Kern signed.", ["Ada Kern"].as_slice()),
            (
                "Clara Voss called. Ada Kerm wrote.",
                &["Clara Voss", "Ada Kerm"],
            ),
        ]
        .map(|(text, names)| {
            let session = phone.scanned(text, names, Some(&project));
            session.review(ReviewAction::ReplaceAll).unwrap();
            let known = identity(&session.snapshot().unwrap(), names[0]);
            (known, session.save_into_vault().unwrap().id)
        });
        let [(ada, _), (clara, call)] = saved;
        let session = phone.reopened(&call);
        let given = match whole {
            true => ReviewAction::Link {
                from: vec![clara],
                into: ada.clone(),
            },
            false => ReviewAction::SameAs {
                mention: mention(&session, "Clara Voss", 0),
                scope: Scope::This,
                target: ada.clone(),
            },
        };
        let shown = session.review(given).unwrap();
        assert_eq!(shown.identities[0].id, ada);
        assert_eq!(shown.identities[0].originals, ["Ada Kern", "Clara Voss"]);
        assert_eq!(shown.mentions[0].original, "Clara Voss");
        assert!(shown.link_hints.is_empty(), "{:?}", shown.link_hints);
    }
}

/// A letter's "Same as…" for all of Samuel gives his places there to Daniel,
/// whom the Project knows by a full name, too, and one Undo takes them back.
#[test]
fn two_brothers_stay_two_when_a_letter_is_corrected() {
    let phone = Phone::new();
    let project = phone.vault.create_project("Lease".into()).unwrap().id;
    let brothers = ["Samuel Okafor", "Daniel Okafor"];
    let both = phone.scanned(
        "Samuel Okafor met Daniel Okafor.",
        &brothers,
        Some(&project),
    );
    let known = both.review(ReviewAction::ReplaceAll).unwrap();
    let id = both.save_into_vault().unwrap().id;
    let text = "Samuel Okafor rang. Samuel Okafor wrote.";
    let letter = phone.scanned(text, &brothers[..1], Some(&project));
    let replaced = letter.review(ReviewAction::ReplaceAll).unwrap();
    let same = ReviewAction::SameAs {
        mention: replaced.mentions[0].id,
        scope: Scope::All,
        target: identity(&known, "Daniel Okafor"),
    };
    let given = letter.review(same).unwrap();
    assert_eq!(given.text, "PERSON_2 rang. PERSON_2 wrote.");
    let undone = letter.review(ReviewAction::Undo).unwrap();
    assert_eq!(undone.text, replaced.text);
    letter.review(ReviewAction::Redo).unwrap();
    letter.save_into_vault().unwrap();
    let there = phone.reopened(&id).snapshot().unwrap();
    assert_eq!(there.text, "PERSON_1 met PERSON_2.");
    assert_eq!(there.identities.len(), 2);
}

/// Two are called Okafor. "Same as…" in one letter, before Replace, is for its
/// own places, in one step; the letter that said "Not the same" stays.
#[test]
fn a_surname_of_two_is_given_in_this_letter_alone() {
    let phone = Phone::new();
    let project = phone.vault.create_project("Lease".into()).unwrap().id;
    let brothers = ["Daniel Okafor", "Samuel Okafor"];
    let text = "Daniel Okafor met Samuel Okafor.";
    let both = phone.scanned(text, &brothers, Some(&project));
    let known = both.review(ReviewAction::ReplaceAll).unwrap();
    both.save_into_vault().unwrap();
    let hedge = phone.scanned("Okafor cut the hedge.", &["Okafor"], Some(&project));
    let own = hedge.review(ReviewAction::ReplaceAll).unwrap();
    for name in brothers {
        let (from, into) = (own.identities[0].id.clone(), identity(&known, name));
        hedge
            .review(ReviewAction::DismissHint { from, into })
            .unwrap();
    }
    let hedge = hedge.save_into_vault().unwrap().id;
    let text = "Okafor put the bins out. The bill went to Okafor.";
    let letter = phone.scanned(text, &["Okafor"], Some(&project));
    let same = ReviewAction::SameAs {
        mention: mention(&letter, "Okafor", 0),
        scope: Scope::All,
        target: identity(&known, "Samuel Okafor"),
    };
    let his = "PERSON_2 put the bins out. The bill went to PERSON_2.";
    assert_eq!(letter.review(same).unwrap().text, his);
    assert_eq!(letter.review(ReviewAction::Undo).unwrap().text, text);
    assert_eq!(letter.review(ReviewAction::Redo).unwrap().text, his);
    letter.save_into_vault().unwrap();
    let there = phone.reopened(&hedge).snapshot().unwrap();
    assert_eq!(there.text, own.text);
}

/// The same for *Link*, which answers the iPhone's "may be the same".
#[test]
fn a_surname_of_two_is_linked_in_this_letter_alone() {
    let phone = Phone::new();
    let project = phone.vault.create_project("Lease".into()).unwrap().id;
    let brothers = ["Daniel Okafor", "Samuel Okafor"];
    let text = "Daniel Okafor met Samuel Okafor.";
    let both = phone.scanned(text, &brothers, Some(&project));
    let known = both.review(ReviewAction::ReplaceAll).unwrap();
    both.save_into_vault().unwrap();
    let hedge = phone.scanned("Okafor cut the hedge.", &["Okafor"], Some(&project));
    let own = hedge.review(ReviewAction::ReplaceAll).unwrap();
    let hedge = hedge.save_into_vault().unwrap().id;
    let letter = phone.scanned("Okafor rang.", &["Okafor"], Some(&project));
    let shown = letter.review(ReviewAction::ReplaceAll).unwrap();
    let link = ReviewAction::Link {
        from: vec![identity(&own, "Okafor")],
        into: identity(&known, "Samuel Okafor"),
    };
    assert_eq!(letter.review(link).unwrap().text, "PERSON_2 rang.");
    assert_eq!(letter.review(ReviewAction::Undo).unwrap().text, shown.text);
    letter.review(ReviewAction::Redo).unwrap();
    letter.save_into_vault().unwrap();
    let there = phone.reopened(&hedge).snapshot().unwrap();
    assert_eq!(there.text, own.text);
}

/// A label that says a name known since leaves with the user's own copy only,
/// which is then marked.
#[test]
fn a_copied_label_that_says_a_name_is_marked() {
    let phone = Phone::new();
    let session = phone.scanned("Bob came. Maya Hart left.", &["Bob"], None);
    let shown = session.snapshot().unwrap();
    let rename = ReviewAction::Rename {
        mention: shown.mentions[0].id,
        scope: Scope::All,
        label: "HART".into(),
    };
    let named = session.review(rename).unwrap();
    let first = TextRange { start: 0, end: 6 };
    let check = |session: &DocumentSession| session.check_selection(first).unwrap();
    assert_eq!(check(&session), SelectionCheck::Clean);
    let start = named.text.find("Maya Hart").unwrap() as u64;
    let mark = ReviewAction::Mark {
        range: TextRange {
            start,
            end: start + 9,
        },
        category: Some(Category::Person),
    };
    let marked = session.review(mark).unwrap();
    let mention = marked.mentions.last().unwrap().id;
    let scope = Scope::All;
    let both = (session.review(ReviewAction::Replace { mention, scope })).unwrap();
    assert!(both.text.starts_with("HART_1 came."), "{}", both.text);
    assert_ne!(check(&session), SelectionCheck::Clean);
}

/// A place put under another person by mistake gives her no other name, and
/// only that place starts with "this one"; a new alias has no other place.
#[test]
fn a_place_chosen_by_hand_gives_no_other_name() {
    let phone = Phone::new();
    let project = phone.vault.create_project("Loan".into()).unwrap().id;
    let text = "Nora Blum lent it. Eva Stein paid it. Blum is content.";
    let session = phone.scanned(text, &["Nora Blum", "Eva Stein"], Some(&project));
    let shown = session.review(ReviewAction::ReplaceAll).unwrap();
    let slip = ReviewAction::SameAs {
        mention: mention(&session, "Nora Blum", 0),
        scope: Scope::This,
        target: identity(&shown, "Eva Stein"),
    };
    let shown = session.review(slip).unwrap();
    let eva = &shown.identities[0];
    assert_eq!(eva.originals, ["Eva Stein", "Nora Blum"]);
    assert!(shown.link_hints.is_empty(), "{:?}", shown.link_hints);
    let alone: Vec<_> = shown.mentions.iter().map(|one| one.alone).collect();
    assert_eq!(alone, [true, false, false]);
    let apart = ReviewAction::NewAlias {
        mention: mention(&session, "Nora Blum", 0),
    };
    let shown = session.review(apart).unwrap();
    assert!(shown.mentions.iter().all(|one| !one.alone));
}

/// A name combined into one that has only places chosen by hand doesn't take
/// its place as what the row is called.
#[test]
fn a_kept_name_chosen_by_hand_stays_what_the_row_is_called() {
    let phone = Phone::new();
    let text = "Eva Stein lent it. Eva Stein paid it. Eva Meyer signed.";
    let session = phone.scanned(text, &["Eva Stein", "Eva Meyer"], None);
    session.review(ReviewAction::ReplaceAll).unwrap();
    let apart = ReviewAction::NewAlias {
        mention: mention(&session, "Eva Stein", 0),
    };
    let shown = session.review(apart).unwrap();
    let kept = shown.mentions[0].identity.clone();
    let combine = ReviewAction::SameAs {
        mention: mention(&session, "Eva Meyer", 0),
        scope: Scope::All,
        target: kept.clone(),
    };
    let shown = session.review(combine).unwrap();
    let row = shown.identities.iter().find(|row| row.id == kept).unwrap();
    assert_eq!(row.originals, ["Eva Stein", "Eva Meyer"]);
}
