//! Who a wording belongs to, for every document of its Project
//! (docs/specs/names-wordings.md): sequences of steps in documents and in
//! the names list, then whose a wording is in one of them.
use super::{forgotten::id_of, *};
use crate::document_session::{review::Scope, snapshot::Mention};

/// Plays `script`, a step a line in document `A`, or in another one
/// (`B: scan Penrow`), and checks its last: the wording's first mention,
/// replaced, shows that alias (`=`) or another (`!=`).
fn check(script: &str) -> Result<(), String> {
    let scratch = Scratch::new();
    let vault = vault(&scratch);
    let project = vault.create_project("Lease".into()).unwrap().id;
    let mut letters: std::collections::BTreeMap<&str, Arc<DocumentSession>> = Default::default();
    for step in script.split(" / ").map(str::trim) {
        let (letter, step) = match step.split_once(": ") {
            Some(named) => named,
            None => ("A", step),
        };
        if let Some(text) = step.strip_prefix("doc ") {
            let session = session(text, letter);
            (session.join_project(vault.clone(), project.clone())).unwrap();
            letters.insert(letter, session);
            continue;
        }
        let session = letters[letter].clone();
        let mention = |name: &str| -> Mention {
            let mut mentions = session.snapshot().unwrap().mentions;
            mentions.sort_by_key(|m| m.range.start);
            let found = |m: &&Mention| m.original == name || m.alias.as_deref() == Some(name);
            mentions.iter().find(found).expect(name).clone()
        };
        for (equal, sign) in [(false, " != "), (true, " = ")] {
            if let Some((wording, alias)) = step.split_once(sign) {
                session.replace_all().unwrap();
                let shown = mention(wording).alias.unwrap();
                return match (shown == alias) == equal {
                    true => Ok(()),
                    false => Err(format!("{script}: {wording} shows {shown}")),
                };
            }
        }
        let (verb, rest) = step.split_once(' ').unwrap_or((step, ""));
        let (name, other) = rest.split_once('|').unwrap_or((rest, ""));
        let act = |action| drop(session.review(action).expect(script));
        let id = |name: &str| id_of(&vault, &project, name);
        let rename = |scope| ReviewAction::Rename {
            mention: mention(name).id,
            scope,
            alias: other.into(),
        };
        match verb {
            "scan" => drop(propose(&session, &rest.split('|').collect::<Vec<_>>())),
            "mark" => {
                let text = session.snapshot().unwrap().text;
                act(ReviewAction::Mark {
                    range: at(&text, name, 0),
                    category: Some(Category::Person),
                });
            }
            "type" => {
                let end = session.snapshot().unwrap().text.len() as u64;
                let range = TextRange { start: end, end };
                session.type_text(range, format!(" {rest}")).unwrap();
            }
            "new" => act(ReviewAction::NewAlias {
                mention: mention(name).id,
            }),
            "same" => act(ReviewAction::SameAs {
                mention: mention(name).id,
                scope: Scope::This,
                target: mention(other).identity.unwrap(),
            }),
            "merge" => act(ReviewAction::Link {
                from: mention(name).identity.unwrap(),
                into: mention(other).identity.unwrap(),
            }),
            "rename" => act(rename(Scope::All)),
            "rename-one" => act(rename(Scope::This)),
            "undo" => drop(session.undo().unwrap()),
            "redo" => drop(session.redo().unwrap()),
            "list-merge" => {
                (vault.merge_name(project.clone(), id(name), id(other))).unwrap();
            }
            "list-rename" => {
                (vault.rename_name(project.clone(), id(name), other.into())).unwrap();
            }
            "unmerge" => vault.unmerge_name(project.clone(), id(name)).unwrap(),
            _ => panic!("{verb}"),
        }
        for letter in letters.values() {
            letter.save_into_vault(vault.clone()).expect(script);
            letter.follow_names().unwrap();
        }
    }
    panic!("{script}: nothing checked");
}

fn all(scripts: &[&str]) {
    let wrong: Vec<String> = scripts.iter().filter_map(|s| check(s).err()).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A wording its name no longer has in the text went to another name: a
/// Rename or a merge of the first decides nothing about it.
#[test]
fn a_rename_or_a_merge_decides_no_wording_that_left() {
    all(&[
        "doc Ann Penrow came. Penrow left. Carl Penrow paid. / scan Ann Penrow / scan Carl Penrow \
         / rename Ann Penrow|CLIENT / B: doc Penrow wrote. / B: scan Penrow / B: Penrow != CLIENT",
        "doc Ann Penrow came. Penrow left. Carl Penrow paid. Dee sat. / scan Ann Penrow|Dee \
         / scan Carl Penrow / merge Dee|Ann Penrow / B: doc Penrow wrote. / B: scan Penrow \
         / B: Penrow != PERSON_1",
        "doc Ann Penrow came. Penrow left. / scan Ann Penrow / new Penrow / undo / redo \
         / rename Ann Penrow|CLIENT / B: doc Penrow wrote. / B: scan Penrow / B: Penrow != CLIENT",
    ]);
}

/// Undo of New alias, or of Same as, on one mention gives the wording back
/// as it was, after another document's step too: a Rename decides it again.
#[test]
fn undo_gives_a_wording_that_left_back() {
    all(&[
        "doc Ann Penrow came. Penrow left. / scan Ann Penrow / new Penrow / B: doc Penrow sat. \
         / B: scan Penrow / undo / rename Ann Penrow|CLIENT / C: doc Penrow wrote. \
         / C: scan Penrow / C: Penrow = CLIENT",
        "doc Alex met Bob. / scan Alex|Bob / same Alex|Bob / undo / rename Alex|WITNESS \
         / B: doc Alex wrote. / B: scan Alex / B: Alex = WITNESS",
    ]);
}

/// A wording given with one mention decides no other: not by a merge or a
/// Rename of the name it was given to, nor by a Rename of that mention.
#[test]
fn a_wording_given_with_one_mention_decides_no_other() {
    all(&[
        "doc Alex met Bob. Alex left. Robert sat. / scan Alex|Bob|Robert / same Alex|Bob \
         / merge Robert|Bob / B: doc Alex wrote. / B: scan Alex / B: Alex != PERSON_2",
        "doc Alex met Bob. Alex left. Robert sat. / scan Alex|Bob|Robert / same Alex|Bob \
         / list-merge Bob|Robert / B: doc Alex wrote. / B: scan Alex / B: Alex != PERSON_3",
        "doc Alex met Bob. Alex left. Robert sat. / scan Alex|Bob|Robert / same Alex|Bob / undo \
         / merge Bob|Robert / B: doc Alex wrote. / B: scan Alex / B: Alex != PERSON_3",
        "doc Alex met Bob. Alex left. / scan Alex|Bob / same Alex|Bob / list-rename Bob|CLIENT \
         / B: doc Alex wrote. / B: scan Alex / B: Alex != CLIENT",
        "doc Alex met Bob. Alex left. / scan Alex|Bob / new Alex / rename-one Alex|WITNESS \
         / B: doc Alex wrote. / B: scan Alex / B: Alex != WITNESS",
    ]);
}

/// A chosen wording stays chosen when one mention elsewhere, the only one
/// there, is given to someone else.
#[test]
fn a_choice_stays_when_one_mention_elsewhere_is_someone_else() {
    all(&[
        "doc Ann Penrow came. Penrow left. / scan Ann Penrow / rename Ann Penrow|CLIENT \
         / B: doc Penrow sat. / B: scan Penrow / B: new Penrow / C: doc Penrow wrote. \
         / C: scan Penrow / C: Penrow = CLIENT",
    ]);
}

/// What a merge or a Rename decided ends with it: the merge taken back by
/// an Unmerge or an Undo, whatever was merged or renamed since, or the
/// Rename undone. A Redo decides what the Rename did, no more.
#[test]
fn a_choice_ends_with_the_merge_or_rename_that_made_it() {
    let daniel = "type Daniel Bennett paid. / scan Daniel Bennett / Bennett != PERSON_1";
    let letter =
        "doc Maya Bennett came. Bennett left. Roe sat. Kim ran. / scan Maya Bennett|Roe|Kim";
    let scripts = [
        "list-merge Maya Bennett|Roe / list-merge Kim|Roe / unmerge Maya Bennett",
        "list-merge Roe|Maya Bennett / list-merge Kim|Roe / unmerge Roe",
        "list-merge Maya Bennett|Roe / list-rename Roe|CLIENT / unmerge Maya Bennett",
        "merge Maya Bennett|Roe / list-rename Roe|CLIENT / undo",
    ]
    .map(|steps| format!("{letter} / {steps} / {daniel}"));
    all(&scripts.each_ref().map(String::as_str));
    all(&[
        "doc Maya Bennett came. / scan Maya Bennett / rename Maya Bennett|CLIENT / undo \
         / B: doc Maya Bennett sat. Bennett left. / B: scan Maya Bennett / redo / undo \
         / B: type Daniel Bennett paid. / B: scan Daniel Bennett / B: Bennett != PERSON_1",
    ]);
}

/// A name marked by hand stays its own when the document is scanned again.
#[test]
fn a_mark_by_hand_stays_its_own_name() {
    all(&[
        "doc Daniel Bennett wrote. Ms Bennett left. / scan Daniel Bennett / mark Ms Bennett \
         / scan Daniel Bennett|Ms Bennett / Ms Bennett != PERSON_1",
    ]);
}
