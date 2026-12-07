//! A v0.4.0 owner and a current dev owner, built here as their versions
//! wrote them: mapping and review JSON from the writers still in the tree,
//! v0.4.0's shapes made from them as `mdoc-vault`'s own tests make them.
use super::{Admitted, Failed, OwnerJson, OwnerNames, Reason, admit_owner, old};
use mdoc_pii::{
    Category,
    names::{NameError, NameRef},
    restore::ExportedIdentity,
    saved::v3,
};
use mdoc_vault::{Identity, Mapping, NamesTable, names::Name};
use serde_json::{Value, json};
use std::sync::Arc;

fn identity(id: &str, alias: &str, category: Category, originals: &[&str]) -> Identity {
    Identity {
        id: id.into(),
        alias: alias.into(),
        previous: Vec::new(),
        category: category.token().into(),
        custom: false,
        originals: originals.iter().map(|o| o.to_string()).collect(),
        not_a_name_by: None,
        folded: Vec::new(),
        merged_into: None,
    }
}

fn person(id: &str, alias: &str, originals: &[&str]) -> Identity {
    identity(id, alias, Category::Person, originals)
}

fn linked(mut identity: Identity, into: &str) -> Identity {
    identity.merged_into = Some(into.into());
    identity
}

fn mapping(identities: Vec<Identity>) -> Mapping {
    Mapping {
        identities,
        ..Mapping::default()
    }
}

/// A review's view of a name: its id (the mapping's key) and wordings.
fn seen(id: &str, alias: &str, category: Category, originals: &[&str]) -> ExportedIdentity {
    ExportedIdentity {
        id: id.into(),
        absorbed: Vec::new(),
        alias: alias.into(),
        previous: Vec::new(),
        category,
        custom: false,
        originals: originals.iter().map(|o| Arc::from(*o)).collect(),
    }
}

/// A review a save leaves over `text`, in aliases: its names seeded and
/// linked as the app does at open.
fn review(text: &str, names: &[ExportedIdentity]) -> Value {
    edited(text, names, |_, _| {})
}

/// [`review`], edited by `edit` before the save: given the review and its
/// seeded identities' numbers.
fn edited(
    text: &str,
    names: &[ExportedIdentity],
    edit: impl FnOnce(&mut mdoc_pii::Review, &[u64]),
) -> Value {
    let mut review = mdoc_pii::Review::default();
    review.refresh(text);
    let seeded = review.seed(names, text);
    review.relink(text, names, &seeded, 0);
    edit(&mut review, &seeded);
    serde_json::to_value(review.save()).unwrap()
}

/// What v0.4.0 saved of `review`: format 1, no ids, no `absorbed`.
fn as_v0_4_0(mut review: Value) -> Value {
    review["format"] = 1.into();
    fn strip(value: &mut Value) {
        match value {
            Value::Object(map) => {
                map.remove("key");
                map.remove("absorbed");
                map.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut review);
    review
}

fn document(id: &str, project: Option<&str>, created: u64, text: &str, review: Value) -> Value {
    json!({
        "id": id,
        "project": project,
        "title": format!("Title {id}"),
        "source_kind": "text",
        "created": created,
        "updated": created,
        "revision": 2,
        "markdown": text,
        "review": review,
    })
}

fn project(mapping: &Mapping, hints: &[(&str, &str)]) -> Value {
    let project = mdoc_vault::Project {
        id: "p".into(),
        name: "Lease".into(),
        colour: None,
        pinned: false,
        created: 1,
        updated: 1,
        revision: 1,
        mapping: mapping.clone(),
        lists: Default::default(),
        skip: Vec::new(),
        dismissed_hints: (hints.iter())
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect(),
        dismissed_hint_ids: Vec::new(),
    };
    serde_json::to_value(project).unwrap()
}

fn bytes(value: &Value) -> Option<Vec<u8>> {
    Some(serde_json::to_vec(value).unwrap())
}

fn owner(project: Option<Value>, documents: &[Value], replies: &[Value]) -> OwnerJson {
    let records = |values: &[Value]| {
        (values.iter())
            .map(|v| (v["id"].as_str().unwrap().to_string(), bytes(v)))
            .collect()
    };
    OwnerJson {
        table: None,
        project: project.as_ref().and_then(bytes),
        documents: records(documents),
        replies: records(replies),
    }
}

/// Fresh ids, in order: `00…01`, `00…02`, …
fn admitted(owner: &OwnerJson) -> OwnerNames {
    let mut next = 0u32;
    admit_owner(owner, &mut || {
        next += 1;
        Ok(format!("{next:032x}"))
    })
}

/// What admitting document `d`'s review gave.
fn admission(answer: &OwnerNames, d: usize) -> &Admitted {
    answer.documents[d].1.admitted.as_ref().expect("a review")
}

fn name<'a>(table: &'a NamesTable, id: &str) -> &'a Name {
    table
        .name(id)
        .unwrap_or_else(|| panic!("no name {id}: {table:?}"))
}

fn wordings(table: &NamesTable, id: &str) -> Vec<Option<String>> {
    name(table, id).wordings.clone()
}

fn some(wordings: &[&str]) -> Vec<Option<String>> {
    wordings.iter().map(|w| Some(w.to_string())).collect()
}

/// The review identity of `review` whose alias is `alias`.
fn local(review: &Value, alias: &str) -> u64 {
    let identities = review["identities"].as_array().unwrap();
    let found = identities.iter().find(|i| i["alias"] == alias);
    found.unwrap_or_else(|| panic!("no {alias}"))["id"]
        .as_u64()
        .unwrap()
}

#[test]
fn a_dev_projects_documents_are_admitted_oldest_first() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova"]),
        person("b", "PERSON_2", &["Boris Ivanov"]),
    ]);
    let first_text = "PERSON_2 wrote.";
    let first = review(
        first_text,
        &[seen(
            "b",
            "PERSON_2",
            Category::Person,
            &["Boris Ivanov", "B. Ivanov"],
        )],
    );
    let later_text = "PERSON_1 met PERSON_2.";
    let later = review(
        later_text,
        &[
            seen("a", "PERSON_1", Category::Person, &["Anna Petrova"]),
            seen("b", "PERSON_2", Category::Person, &["Boris Ivanov"]),
        ],
    );
    let owner = owner(
        Some(project(&names, &[])),
        &[
            document("d2", Some("p"), 20, later_text, later.clone()),
            document("d1", Some("p"), 10, first_text, first.clone()),
        ],
        &[],
    );
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    let order: Vec<&str> = answer.documents.iter().map(|(d, _)| d.as_str()).collect();
    assert_eq!(order, ["d1", "d2"]);
    // A wording a review holds and the table lacks is appended.
    assert_eq!(wordings(&answer.table, "a"), some(&["Anna Petrova"]));
    assert_eq!(
        wordings(&answer.table, "b"),
        some(&["Boris Ivanov", "B. Ivanov"])
    );
    assert_eq!(answer.table.names.len(), 2);
    let d2 = admission(&answer, 1);
    let at = |name: &str, wording: u32| NameRef {
        name: name.into(),
        wording,
    };
    assert_eq!(d2.name(local(&later, "PERSON_1")), Some(&"a".to_string()));
    let anna = d2.wording(local(&later, "PERSON_1"), "Anna Petrova");
    assert_eq!(anna, Some(&at("a", 0)));
    let d1 = admission(&answer, 0);
    let short = d1.wording(local(&first, "PERSON_2"), "B. Ivanov");
    assert_eq!(short, Some(&at("b", 1)));
}

/// Decision 74: a member of another category than its root's loses its
/// link; Decision 79: one of the root's category whose links passed
/// through it is linked to the root.
#[test]
fn a_group_of_several_categories_is_split() {
    let names = mapping(vec![
        person("p1", "PERSON_1", &["Anna Petrova"]),
        linked(
            identity(
                "o",
                "ORGANIZATION_1",
                Category::Organization,
                &["Petrova LLC"],
            ),
            "p1",
        ),
        linked(person("p2", "PERSON_2", &["A. Petrova"]), "o"),
        // Of the split member's category, but not of its root's: it loses
        // its link too.
        linked(
            identity("o2", "ORGANIZATION_2", Category::Organization, &["Petrova"]),
            "o",
        ),
        linked(person("p3", "PERSON_3", &["Anya"]), "p2"),
    ]);
    let owner = owner(Some(project(&names, &[])), &[], &[]);
    let table = admitted(&owner).table;
    let link = |id: &str| name(&table, id).merged_into.clone();
    assert_eq!(link("p1"), None);
    assert_eq!(link("o"), None);
    assert_eq!(link("o2"), None);
    assert_eq!(link("p2"), Some("p1".into()));
    assert_eq!(link("p3"), Some("p1".into()));
    // Each still restores its own wording (Decision 4).
    assert_eq!(wordings(&table, "o"), some(&["Petrova LLC"]));
}

/// A link within one category stays as it was.
#[test]
fn a_group_of_one_category_keeps_its_links() {
    let names = mapping(vec![
        person("p1", "PERSON_1", &["Anna Petrova"]),
        linked(person("p2", "PERSON_2", &["A. Petrova"]), "p1"),
        linked(person("p3", "PERSON_3", &["Anya"]), "p2"),
    ]);
    let table = admitted(&owner(Some(project(&names, &[])), &[], &[])).table;
    assert_eq!(name(&table, "p3").merged_into, Some("p2".into()));
    assert_eq!(name(&table, "p2").merged_into, Some("p1".into()));
}

/// Decision 80: an alias two identities held stays with the one whose
/// current alias it is, else with the earliest.
#[test]
fn an_alias_held_twice_stays_with_one() {
    let mut x = person("x", "PERSON_1", &["Xenia"]);
    x.previous = vec!["PERSON_5".into(), "PERSON_6".into()];
    let y = person("y", "PERSON_5", &["Yuri"]);
    let mut z = person("z", "PERSON_2", &["Zoe"]);
    z.previous = vec!["PERSON_6".into()];
    let u = person("u", "PERSON_8", &["Ulla"]);
    let v = person("v", "PERSON_8", &["Vera"]);
    let names = mapping(vec![x, y, z, u, v]);
    let table = admitted(&owner(Some(project(&names, &[])), &[], &[])).table;
    assert_eq!(name(&table, "x").earlier, ["PERSON_6"]);
    assert_eq!(name(&table, "y").alias, "PERSON_5");
    assert_eq!(name(&table, "z").earlier, Vec::<String>::new());
    assert_eq!(name(&table, "u").alias, "PERSON_8");
    // Two current holders: the later takes the next generated alias.
    let later = name(&table, "v");
    assert_eq!((later.alias.as_str(), later.custom), ("PERSON_3", false));
    let holders = |alias: &str| {
        (table.names.iter())
            .filter(|n| n.alias == alias || n.earlier.iter().any(|e| e == alias))
            .count()
    };
    for alias in [
        "PERSON_1", "PERSON_2", "PERSON_3", "PERSON_5", "PERSON_6", "PERSON_8",
    ] {
        assert_eq!(holders(alias), 1, "{alias}");
    }
}

/// A forgotten identity is a forgotten name with one erased slot and no
/// link; a member with no wording of its own whose group still restores is
/// not forgotten, one Not a name emptied has no slot, and a root Not a name
/// emptied still names its group.
#[test]
fn forgotten_and_emptied_identities() {
    let forgotten = person("f", "PERSON_3", &[]);
    let bare = linked(person("g", "PERSON_7", &[]), "a");
    let mut emptied = person("e", "PERSON_4", &[]);
    emptied.not_a_name_by = Some("d1".into());
    let root = person("r", "PERSON_5", &[]);
    let member = linked(person("m", "PERSON_6", &["Mira"]), "r");
    let names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova"]),
        forgotten,
        bare,
        emptied,
        root,
        member,
    ]);
    let table = admitted(&owner(Some(project(&names, &[])), &[], &[])).table;
    let f = name(&table, "f");
    assert_eq!(
        (f.wordings.clone(), f.merged_into.clone()),
        (vec![None], None)
    );
    assert!(f.forgotten());
    let g = name(&table, "g");
    assert_eq!(
        (g.wordings.clone(), g.merged_into.clone()),
        (vec![], Some("a".into()))
    );
    assert_eq!(wordings(&table, "e"), Vec::<Option<String>>::new());
    assert_eq!(wordings(&table, "r"), Vec::<Option<String>>::new());
    assert_eq!(name(&table, "m").merged_into, Some("r".into()));
}

/// A review that still holds a forgotten name's wordings admits them as
/// erased slots of that name.
#[test]
fn a_forgotten_names_wordings_come_as_erased_slots() {
    let names = mapping(vec![person("f", "PERSON_3", &[])]);
    let text = "PERSON_3 signed.";
    let saved = review(
        text,
        &[seen(
            "f",
            "PERSON_3",
            Category::Person,
            &["Fyodor", "F. Orlov"],
        )],
    );
    let owner = owner(
        Some(project(&names, &[])),
        &[document("d1", Some("p"), 1, text, saved.clone())],
        &[],
    );
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    let f = name(&answer.table, "f");
    assert!(f.forgotten(), "{f:?}");
    assert_eq!(f.wordings, vec![None, None]);
    let d1 = admission(&answer, 0);
    let slot = d1.wording(local(&saved, "PERSON_3"), "F. Orlov");
    assert_eq!(slot.map(|at| at.name.as_str()), Some("f"));
}

/// Hub answer b (#1601): a review's name that the mapping never held comes
/// with no link, so the only link it can take is Decision 3's match by
/// wording. Changing how `Incoming` is made shows here.
#[test]
fn a_name_the_mapping_never_held_comes_unlinked() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    let text = "PERSON_7 and PERSON_8 met.";
    let saved = review(
        text,
        &[
            // Holds a wording of `a`: matched to it.
            seen(
                "n1",
                "PERSON_7",
                Category::Person,
                &["Anna Petrova", "Anna"],
            ),
            // Holds none: a name of its own.
            seen("n2", "PERSON_8", Category::Person, &["Clara Moss"]),
        ],
    );
    let owner = owner(
        Some(project(&names, &[])),
        &[document("d1", Some("p"), 1, text, saved)],
        &[],
    );
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    let d1 = admission(&answer, 0);
    assert!(d1.incoming.names.iter().all(|n| n.merged_into.is_none()));
    assert_eq!(name(&answer.table, "n1").merged_into, Some("a".into()));
    assert_eq!(name(&answer.table, "n2").merged_into, None);
    assert_eq!(name(&answer.table, "n2").alias, "PERSON_8");
}

/// v0.4.0: reviews of format 1 take their mapping's ids by alias, a merge
/// v0.4.0 stored (its alias and wordings poured into the survivor, its id
/// folded) reads as the survivor, notes name their identity by alias, and
/// replies saved without tokens are read alias by alias.
#[test]
fn a_v0_4_0_project_is_admitted() {
    let mut survivor = person("b", "PERSON_2", &["Boris Ivanov", "Anna Petrova"]);
    survivor.previous = vec!["PERSON_1".into()];
    survivor.folded = vec!["a".into()];
    let names = mapping(vec![survivor]);
    let mut project_json = project(&names, &[]);
    project_json["mapping"]["not_names"] =
        json!([{"document": "d1", "alias": "PERSON_2", "wording": "B."}]);
    let text = "PERSON_1 met PERSON_2 and PERSON_4.";
    let saved = as_v0_4_0(review(
        text,
        &[
            seen("", "PERSON_1", Category::Person, &["Anna Petrova"]),
            seen("", "PERSON_2", Category::Person, &["Boris Ivanov"]),
            // A name no mapping knew.
            seen("", "PERSON_4", Category::Person, &["Clara Moss"]),
        ],
    ));
    assert_eq!(saved["format"], 1);
    let reply = json!({
        "id": "r1",
        "owner": {"project": "p"},
        "title": "Answer",
        "markdown": "PERSON_2 thanked PERSON_1 and PERSON_9.",
        "created": 5,
        "bindings": [
            {"alias": "PERSON_2", "identity": "b"},
            {"alias": "PERSON_1", "identity": "a"},
        ],
    });
    let owner = owner(
        Some(project_json.clone()),
        &[document("d1", Some("p"), 1, text, saved.clone())],
        &[reply],
    );
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    let d1 = admission(&answer, 0);
    // Both of the merge's names read as the survivor.
    assert_eq!(d1.name(local(&saved, "PERSON_1")), Some(&"b".to_string()));
    assert_eq!(d1.name(local(&saved, "PERSON_2")), Some(&"b".to_string()));
    assert_eq!(
        wordings(&answer.table, "b"),
        some(&["Boris Ivanov", "Anna Petrova"])
    );
    // The name no mapping knew takes a fresh id and keeps its alias.
    let fresh = d1.name(local(&saved, "PERSON_4")).unwrap().clone();
    assert_eq!(fresh, format!("{:032x}", 1));
    assert_eq!(name(&answer.table, &fresh).alias, "PERSON_4");
    assert_eq!(wordings(&answer.table, &fresh), some(&["Clara Moss"]));
    // The reply: each alias as its binding reads it, an unbound one none.
    let [reply] = answer.replies.as_slice() else {
        panic!("{:?}", answer.replies)
    };
    let read: Vec<(&str, Option<&str>)> = (reply.tokens.iter())
        .map(|(range, id)| (&owner_reply_text()[range.clone()], id.as_deref()))
        .collect();
    assert_eq!(
        read,
        [
            ("PERSON_2", Some("b")),
            ("PERSON_1", Some("b")),
            ("PERSON_9", None)
        ]
    );
    // The note's alias names its identity.
    let mapping: old::Project = serde_json::from_value(project_json).unwrap();
    let notes = mapping.mapping.not_names;
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].identity, "b");
}

fn owner_reply_text() -> &'static str {
    "PERSON_2 thanked PERSON_1 and PERSON_9."
}

/// A reply a tab saved reads each token as the binding it names.
#[test]
fn a_dev_reply_reads_its_tokens() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova"]),
        person("b", "PERSON_2", &["Boris Ivanov"]),
    ]);
    let reply = json!({
        "id": "r1",
        "owner": {"project": "p"},
        "title": "Answer",
        "markdown": "PERSON_1 and PERSON_1.",
        "created": 5,
        "bindings": [
            {"alias": "PERSON_1", "identity": "a"},
            {"alias": "PERSON_1", "identity": "b"},
            {"alias": "PERSON_1", "identity": "gone"},
        ],
        "tokens": [
            {"start": 0, "end": 8, "binding": 1},
            {"start": 13, "end": 21, "binding": 2},
        ],
    });
    let answer = admitted(&owner(Some(project(&names, &[])), &[], &[reply]));
    let tokens = &answer.replies[0].tokens;
    assert_eq!(
        *tokens,
        [(0..8, Some("b".to_string())), (13..21, None)],
        "an id the table lacks names no one"
    );
}

/// A reply saved once its tokens name (#1595), in an owner not converted
/// yet, reads beside one saved before: each name through the same
/// redirect a binding's identity takes, a folded id as its survivor.
#[test]
fn a_reply_whose_tokens_name_reads_beside_an_old_one() {
    let mut survivor = person("n", "PERSON_1", &["Anna Petrova"]);
    survivor.folded = vec!["o".into()];
    let names = mapping(vec![survivor, person("b", "PERSON_2", &["Boris Ivanov"])]);
    let named = json!({
        "id": "r1",
        "owner": {"project": "p"},
        "title": "Answer",
        "markdown": "PERSON_1 and PERSON_2 and PERSON_9.",
        "created": 5,
        "tokens": [
            {"start": 0, "end": 8, "name": "o"},
            {"start": 13, "end": 21, "name": "b"},
            {"start": 26, "end": 34},
        ],
    });
    let old = json!({
        "id": "r2",
        "owner": {"project": "p"},
        "title": "Answer",
        "markdown": "PERSON_2.",
        "created": 5,
        "bindings": [{"alias": "PERSON_2", "identity": "b"}],
    });
    let answer = admitted(&owner(Some(project(&names, &[])), &[], &[named, old]));
    assert_eq!(answer.unread_replies, Vec::<String>::new());
    let some = |id: &str| Some(id.to_string());
    assert_eq!(
        answer.replies[0].tokens,
        [(0..8, some("n")), (13..21, some("b")), (26..34, None)]
    );
    assert_eq!(answer.replies[1].tokens, [(0..8, some("b"))]);
}

/// A Project's dismissed hints become pairs of ids; a pair whose
/// wordings name no two names is dropped.
#[test]
fn dismissed_hints_become_id_pairs() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova", "Anna"]),
        person("b", "PERSON_2", &["Boris Ivanov"]),
        linked(person("c", "PERSON_3", &["A. P."]), "a"),
    ]);
    let hints = [
        ("Anna", "Anna Petrova"),
        ("Boris Ivanov", "Anna Petrova"),
        ("Nobody", "Boris Ivanov"),
    ];
    let mut project_json = project(&names, &hints);
    project_json["dismissed_hint_ids"] = json!([["a", "b"]]);
    let answer = admitted(&owner(Some(project_json), &[], &[]));
    assert_eq!(answer.hints, [("a".into(), "b".into())]);
}

/// An Unfiled Document's owner starts its table from that document's own
/// mapping.
#[test]
fn an_unfiled_document_admits_into_its_own_names() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    let text = "PERSON_1 called.";
    let saved = review(
        text,
        &[seen(
            "a",
            "PERSON_1",
            Category::Person,
            &["Anna Petrova", "Anna"],
        )],
    );
    let mut record = document("u1", None, 1, text, saved);
    record["mapping"] = serde_json::to_value(&names).unwrap();
    let answer = admitted(&owner(None, &[record], &[]));
    assert_eq!(answer.failed, []);
    assert_eq!(
        wordings(&answer.table, "a"),
        some(&["Anna Petrova", "Anna"])
    );
}

/// A document with no review gets a fresh one: each token that is a
/// generated alias of the table a replaced occurrence of its name's first
/// wording, discovery waiting for its first open; the table is unchanged.
#[test]
fn a_document_with_no_review_reads_its_tokens() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    let mut record = document("d1", Some("p"), 1, "PERSON_1 called.", Value::Null);
    record.as_object_mut().unwrap().remove("review");
    let answer = admitted(&owner(Some(project(&names, &[])), &[record], &[]));
    assert_eq!(answer.failed, []);
    let (_, d1) = &answer.documents[0];
    assert!(d1.admitted.is_none());
    assert_eq!(d1.markdown, "PERSON_1 called.");
    let review = &d1.review;
    assert_eq!(review.format, v3::FORMAT);
    assert!(review.awaiting_discovery);
    assert_eq!(review.applied.len(), 1);
    assert_eq!(review.applied[0].range, 0..8);
    assert_eq!(
        review.applied[0].name,
        NameRef {
            name: "a".into(),
            wording: 0
        }
    );
    assert_eq!(review.provenance_id, 1);
    assert_eq!(wordings(&answer.table, "a"), some(&["Anna Petrova"]));
}

/// A document that cannot be read, whose review is newer or does not fit
/// its text, fails with its title and reason; the others still convert,
/// and the table holds nothing of a failed one.
#[test]
fn a_document_that_cannot_convert_fails_alone() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    let text = "PERSON_1 called.";
    let holds = |wording: &str| {
        review(
            text,
            &[seen(
                "a",
                "PERSON_1",
                Category::Person,
                &["Anna Petrova", wording],
            )],
        )
    };
    let mut newer = holds("Newer");
    newer["format"] = 9.into();
    let records = [
        document("ok", Some("p"), 1, text, holds("Anna")),
        document(
            "edited",
            Some("p"),
            2,
            "Then PERSON_1 called.",
            holds("Edited"),
        ),
        document("newer", Some("p"), 3, text, newer),
    ];
    let mut owner = owner(Some(project(&names, &[])), &records, &[]);
    owner.documents.push(("lost".into(), None));
    owner
        .documents
        .push(("garbled".into(), Some(b"{\"title\": \"G\"".to_vec())));
    let answer = admitted(&owner);
    let failed: Vec<(&str, &str, &Reason)> = (answer.failed.iter())
        .map(|f| (f.document.as_str(), f.title.as_str(), &f.reason))
        .collect();
    assert_eq!(
        failed,
        [
            ("edited", "Title edited", &Reason::DoesNotFit),
            ("newer", "Title newer", &Reason::Newer(9)),
            ("garbled", "garbled", &Reason::DoesNotOpen),
            ("lost", "lost", &Reason::DoesNotOpen),
        ]
    );
    assert_eq!(answer.documents.len(), 1);
    assert_eq!(
        wordings(&answer.table, "a"),
        some(&["Anna Petrova", "Anna"])
    );
}

/// A Project whose record does not open fails each of its documents.
#[test]
fn a_project_that_does_not_open_fails_its_documents() {
    let text = "PERSON_1 called.";
    let saved = review(text, &[seen("a", "PERSON_1", Category::Person, &["A"])]);
    let mut owner = owner(None, &[document("d1", Some("p"), 1, text, saved)], &[]);
    owner.project = Some(b"not json".to_vec());
    let answer = admitted(&owner);
    assert_eq!(
        answer.failed,
        [Failed {
            document: "d1".into(),
            title: "Title d1".into(),
            reason: Reason::ProjectDoesNotOpen,
        }]
    );
    assert!(answer.table.names.is_empty());
}

/// A v0.4.0 review whose name takes a fresh id fails when none is given.
#[test]
fn a_format_1_review_with_no_fresh_id_fails() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    let text = "PERSON_7 called.";
    let saved = as_v0_4_0(review(
        text,
        &[seen("", "PERSON_7", Category::Person, &["Clara Moss"])],
    ));
    let owner = owner(
        Some(project(&names, &[])),
        &[document("d1", Some("p"), 1, text, saved)],
        &[],
    );
    let answer = admit_owner(&owner, &mut || Err(NameError::Store("no id".into())));
    assert_eq!(
        answer.failed[0].reason,
        Reason::Names(NameError::Store("no id".into()))
    );
    assert_eq!(answer.table.names.len(), 1);
}

/// A table already stored (an owner tried before) is kept; the mapping
/// still reads old ids.
#[test]
fn a_stored_table_is_kept() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    let mut owner = owner(Some(project(&names, &[])), &[], &[]);
    let mut stored = NamesTable::default();
    stored.names.push(Name {
        id: "a".into(),
        alias: "PERSON_1".into(),
        custom: false,
        earlier: Vec::new(),
        category: Category::Person,
        wordings: some(&["Anna Petrova", "Anna"]),
        merged_into: None,
        changed: 3,
    });
    stored.revision = 3;
    owner.table = Some(stored.clone());
    assert_eq!(admitted(&owner).table, stored);
    // One stored with no names, only `given`, is kept too.
    let given = NamesTable {
        given: vec![(Category::Person, 7)],
        ..NamesTable::default()
    };
    owner.table = Some(given.clone());
    assert_eq!(admitted(&owner).table, given);
}

#[test]
fn an_unknown_category_fails_the_owner() {
    let mut odd = person("a", "PERSON_1", &["Anna"]);
    odd.category = "SPACESHIP".into();
    let text = "PERSON_1 called.";
    let saved = review(text, &[seen("a", "PERSON_1", Category::Person, &["Anna"])]);
    let owner = owner(
        Some(project(&mapping(vec![odd]), &[])),
        &[document("d1", Some("p"), 1, text, saved)],
        &[],
    );
    let answer = admitted(&owner);
    assert_eq!(
        answer.failed[0].reason,
        Reason::UnknownCategory("SPACESHIP".into())
    );
}

#[test]
fn given_numbers_are_kept() {
    let mut names = mapping(vec![person("a", "PERSON_1", &["Anna"])]);
    names.given = vec![("PERSON".into(), 7), ("NOPE".into(), 3)];
    let table = admitted(&owner(Some(project(&names, &[])), &[], &[])).table;
    assert_eq!(table.given, [(Category::Person, 7)]);
}

/// Admit refuses (here: a forgotten name's review alias differs from its
/// own, so it needs a fresh id, and none is given): the document fails
/// and the table, `given` and all, is as it was.
#[test]
fn a_refused_admit_leaves_the_table() {
    let mut names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova"]),
        person("f", "PERSON_3", &[]),
    ]);
    names.given = vec![("PERSON".into(), 3)];
    let text = "PERSON_9 signed.";
    let saved = review(
        text,
        &[seen("f", "PERSON_9", Category::Person, &["Fyodor"])],
    );
    let before = admitted(&owner(Some(project(&names, &[])), &[], &[])).table;
    let owner = owner(
        Some(project(&names, &[])),
        &[document("d1", Some("p"), 1, text, saved)],
        &[],
    );
    let answer = admit_owner(&owner, &mut || Err(NameError::Store("no id".into())));
    assert_eq!(
        answer.failed[0].reason,
        Reason::Names(NameError::Store("no id".into()))
    );
    assert_eq!(answer.table, before);
}

/// A wording the policy moved to another identity is that identity's, as
/// the review exported it (`variant_identity`).
#[test]
fn a_moved_wording_comes_with_its_new_identity() {
    let names = mapping(vec![
        person("a", "PERSON_1", &["Anna Petrova"]),
        person("b", "PERSON_2", &["Boris"]),
    ]);
    let text = "PERSON_1 met PERSON_2.";
    let saved = edited(
        text,
        &[
            seen("a", "PERSON_1", Category::Person, &["Anna Petrova", "Ann"]),
            seen("b", "PERSON_2", Category::Person, &["Boris"]),
        ],
        |review, seeded| {
            let ann = (review.variants().iter())
                .find(|v| v.original.as_ref() == "Ann")
                .map(|v| v.id)
                .unwrap();
            review.assign_variant(ann, seeded[1]).unwrap();
        },
    );
    let owner = owner(
        Some(project(&names, &[])),
        &[document("d1", Some("p"), 1, text, saved)],
        &[],
    );
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    assert_eq!(wordings(&answer.table, "a"), some(&["Anna Petrova"]));
    assert_eq!(wordings(&answer.table, "b"), some(&["Boris", "Ann"]));
}

/// A pending mention pinned to another identity gives that identity its
/// wording (`occurrence_identity`).
#[test]
fn a_pinned_mention_gives_its_identity_the_wording() {
    let names = mapping(vec![person("a", "PERSON_1", &["Ann Lee"])]);
    let text = "Ann Lee met Ann Lee.";
    let mut other = 0;
    let saved = edited(
        text,
        &[seen("a", "PERSON_1", Category::Person, &["Ann Lee"])],
        |review, _| {
            other = review.new_identity(Category::Person);
            review.commit_assignment(0, 12..19, other);
        },
    );
    let owner = owner(
        Some(project(&names, &[])),
        &[document("d1", Some("p"), 1, text, saved)],
        &[],
    );
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    let d1 = admission(&answer, 0);
    let pinned = d1
        .wording(other, "Ann Lee")
        .expect("the pinned mention's wording");
    assert_ne!(Some(&pinned.name), d1.name(local_number(&answer, 0)));
}

/// The review identity number of the first name `d` read.
fn local_number(answer: &OwnerNames, d: usize) -> u64 {
    admission(answer, d).ids[0].0
}

/// A wording every mention of which was taken off as Not a name names
/// nothing: it does not come back into the table.
#[test]
fn a_not_a_name_wording_does_not_come() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    let text = "PERSON_1 met Annie.";
    let saved = edited(
        text,
        &[seen(
            "a",
            "PERSON_1",
            Category::Person,
            &["Anna Petrova", "Annie"],
        )],
        |review, _| {
            let annie = (review.variants().iter())
                .find(|v| v.original.as_ref() == "Annie")
                .map(|v| v.id)
                .unwrap();
            assert!(
                review
                    .variants()
                    .iter()
                    .any(|v| v.id == annie && !v.mentions.is_empty())
            );
            review.not_a_name_mentions([(annie, 13..18)], &Default::default());
        },
    );
    let owner = owner(
        Some(project(&names, &[])),
        &[document("d1", Some("p"), 1, text, saved)],
        &[],
    );
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    assert_eq!(wordings(&answer.table, "a"), some(&["Anna Petrova"]));
}

/// A record left with no wording that a new id replaced (its id folded
/// into that one) gives way to it, in reviews and replies (`bound`).
#[test]
fn an_emptied_record_gives_way_to_its_replacement() {
    let mut emptied = person("e", "PERSON_4", &[]);
    emptied.not_a_name_by = Some("d0".into());
    let mut replacement = person("n", "PERSON_5", &["Ella"]);
    replacement.folded = vec!["e".into()];
    let names = mapping(vec![emptied, replacement]);
    let text = "PERSON_4 wrote.";
    let saved = review(text, &[seen("e", "PERSON_4", Category::Person, &["Ella"])]);
    let reply = json!({
        "id": "r1",
        "owner": {"project": "p"},
        "title": "Answer",
        "markdown": "PERSON_4 wrote.",
        "created": 5,
        "bindings": [{"alias": "PERSON_4", "identity": "e"}],
        "tokens": [{"start": 0, "end": 8, "binding": 0}],
    });
    let owner = owner(
        Some(project(&names, &[])),
        &[document("d1", Some("p"), 1, text, saved.clone())],
        &[reply],
    );
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    let d1 = admission(&answer, 0);
    assert_eq!(d1.name(local(&saved, "PERSON_4")), Some(&"n".to_string()));
    assert_eq!(answer.replies[0].tokens, [(0..8, Some("n".to_string()))]);
}

/// A review of a shape newer than format 3 is newer, not unreadable; one
/// of format 3 was converted before and is left as it is.
#[test]
fn a_newer_review_shape_is_newer() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna"])]);
    let record = |id: &str, format: u32| {
        document(
            id,
            Some("p"),
            1,
            "PERSON_1.",
            json!({"format": format, "names": []}),
        )
    };
    let answer = admitted(&owner(
        Some(project(&names, &[])),
        &[record("d1", 4), record("d2", 3)],
        &[],
    ));
    assert_eq!(answer.failed[0].reason, Reason::Newer(4));
    assert_eq!(answer.current, ["d2"]);
    assert!(answer.documents.is_empty());
}

/// A Project record of no Project's shape does not open.
#[test]
fn an_empty_project_record_does_not_open() {
    let text = "PERSON_1 called.";
    let saved = review(text, &[seen("a", "PERSON_1", Category::Person, &["A"])]);
    let mut owner = owner(None, &[document("d1", Some("p"), 1, text, saved)], &[]);
    owner.project = Some(b"{}".to_vec());
    let answer = admitted(&owner);
    assert_eq!(answer.failed[0].reason, Reason::ProjectDoesNotOpen);
}

/// Decision 80 with every generated alias given: the owner stays as
/// stored, never with an empty alias.
#[test]
fn an_alias_held_twice_with_none_left_fails_the_owner() {
    let mut names = mapping(vec![
        person("u", "PERSON_8", &["Ulla"]),
        person("v", "PERSON_8", &["Vera"]),
    ]);
    names.given = vec![("PERSON".into(), mdoc_pii::restore::MAX_ALIAS_NUMBER)];
    let text = "PERSON_8 called.";
    let saved = review(text, &[seen("u", "PERSON_8", Category::Person, &["Ulla"])]);
    let owner = owner(
        Some(project(&names, &[])),
        &[document("d1", Some("p"), 1, text, saved)],
        &[],
    );
    let answer = admitted(&owner);
    assert_eq!(
        answer.failed[0].reason,
        Reason::Names(NameError::NoAlias(Category::Person))
    );
    assert!(answer.table.names.is_empty());
}

/// An identity the review made but never used holds no wording: the old
/// export left it out, and it does not come into the table.
#[test]
fn an_unused_identity_does_not_come() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    let text = "PERSON_1 called.";
    let saved = edited(
        text,
        &[seen("a", "PERSON_1", Category::Person, &["Anna Petrova"])],
        |review, _| {
            review.new_identity(Category::Person);
        },
    );
    let owner = owner(
        Some(project(&names, &[])),
        &[document("d1", Some("p"), 1, text, saved)],
        &[],
    );
    let answer = admitted(&owner);
    assert_eq!(answer.failed, []);
    assert_eq!(admission(&answer, 0).incoming.names.len(), 1);
    assert_eq!(answer.table.names.len(), 1);
}

/// A v0.4.0 reply saved without tokens whose passport zone names a
/// forgotten identity, or one by an id since folded: it reads, the folded
/// one as its survivor and its check digit cut off by the wording.
#[test]
fn a_tokenless_reply_reads_a_zone_of_a_forgotten_or_folded_identity() {
    let mut forgotten = person("f", "IDENTITY_1", &[]);
    forgotten.category = "IDENTITY".into();
    let mut survivor = person("n", "IDENTITY_2", &["760531842"]);
    survivor.category = "IDENTITY".into();
    survivor.folded = vec!["o".into()];
    let names = mapping(vec![forgotten, survivor]);
    let zone = "2RUS9104123F3102154<<<<<<<<<<<<<<06";
    let reply = |id: &str, alias: &str, identity: &str| {
        json!({
            "id": id,
            "owner": {"project": "p"},
            "title": "Answer",
            "markdown": format!("{alias}{zone}"),
            "created": 5,
            "bindings": [{"alias": alias, "identity": identity}],
        })
    };
    let owner = owner(
        Some(project(&names, &[])),
        &[],
        &[
            reply("r1", "IDENTITY_1", "f"),
            reply("r2", "IDENTITY_2", "o"),
        ],
    );
    let answer = admitted(&owner);
    assert_eq!(answer.unread_replies, Vec::<String>::new());
    assert!(
        answer.replies[0]
            .tokens
            .iter()
            .all(|(_, id)| id.is_none() || id.as_deref() == Some("f"))
    );
    assert_eq!(answer.replies[1].tokens, [(0..10, Some("n".to_string()))]);
}

/// A v0.4.0 review's alias that several identities held (Decision 80)
/// names the one whose wordings it holds; when they tell nothing, its
/// document fails.
#[test]
fn a_v0_4_0_alias_held_twice_names_by_its_wordings() {
    let mut x = person("x", "PERSON_1", &["Xenia"]);
    x.previous = vec!["PERSON_5".into()];
    let y = person("y", "PERSON_5", &["Yuri"]);
    let names = mapping(vec![x, y]);
    let text = "PERSON_5 met PERSON_1.";
    let yuri = as_v0_4_0(review(
        text,
        &[
            seen("", "PERSON_5", Category::Person, &["Yuri"]),
            seen("", "PERSON_1", Category::Person, &["Xenia"]),
        ],
    ));
    let unknown = as_v0_4_0(review(
        text,
        &[
            seen("", "PERSON_5", Category::Person, &["Xavier"]),
            seen("", "PERSON_1", Category::Person, &["Xenia"]),
        ],
    ));
    let kim = as_v0_4_0(review(
        text,
        &[
            seen("", "PERSON_5", Category::Person, &["Yuri Kim", "Yuri"]),
            seen("", "PERSON_1", Category::Person, &["Xenia"]),
        ],
    ));
    let owner = owner(
        Some(project(&names, &[])),
        &[
            document("d1", Some("p"), 1, text, yuri.clone()),
            document("d2", Some("p"), 2, text, unknown),
            document("d3", Some("p"), 3, text, kim),
        ],
        &[],
    );
    let answer = admitted(&owner);
    let d1 = admission(&answer, 0);
    assert_eq!(d1.name(local(&yuri, "PERSON_5")), Some(&"y".to_string()));
    assert_eq!(wordings(&answer.table, "x"), some(&["Xenia"]));
    assert_eq!(wordings(&answer.table, "y"), some(&["Yuri", "Yuri Kim"]));
    assert_eq!(answer.failed, [held_twice("d2", "PERSON_5")]);
}

fn held_twice(document: &str, alias: &str) -> Failed {
    Failed {
        document: document.into(),
        title: format!("Title {document}"),
        reason: Reason::AliasHeldTwice(alias.into()),
    }
}

/// A v0.4.0 review's alias a forgotten identity held too fails its
/// document, whatever its wordings (reviews of #1663, P1, and #1672,
/// finding 3): the forgotten one's wordings are gone, it may have used the
/// same ones, so the review could be its, and its wordings must not come
/// back on the live one. With no wording, nothing comes back: it names
/// the alias's holder now.
#[test]
fn a_v0_4_0_alias_a_forgotten_identity_held_fails() {
    let mut x = person("x", "PERSON_1", &["Xenia"]);
    x.previous = vec!["PERSON_5".into()];
    let y = person("y", "PERSON_5", &["Yuri"]);
    let mut k = person("k", "PERSON_8", &[]);
    k.previous = vec!["PERSON_5".into()];
    let names = mapping(vec![x, y, k]);
    let text = "PERSON_5 met PERSON_1.";
    let with = |wordings: &[&str]| {
        as_v0_4_0(review(
            text,
            &[
                seen("", "PERSON_5", Category::Person, wordings),
                seen("", "PERSON_1", Category::Person, &["Xenia"]),
            ],
        ))
    };
    let owner = owner(
        Some(project(&names, &[])),
        &[
            document("d1", Some("p"), 1, text, with(&["Yuri"])),
            document("d2", Some("p"), 2, text, with(&["Yuri Kim", "Yuri"])),
        ],
        &[],
    );
    let answer = admitted(&owner);
    assert_eq!(
        answer.failed,
        [held_twice("d1", "PERSON_5"), held_twice("d2", "PERSON_5")]
    );
    assert_eq!(wordings(&answer.table, "y"), some(&["Yuri"]));
}

/// A record the Vault's reader refuses (a required field missing or of
/// the wrong kind) does not open, and brings no name.
#[test]
fn a_record_missing_a_required_field_does_not_open() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    let text = "PERSON_1 met PERSON_2.";
    let saved = review(
        text,
        &[
            seen("a", "PERSON_1", Category::Person, &["Anna Petrova"]),
            seen("", "PERSON_2", Category::Person, &["Clara Moss"]),
        ],
    );
    let mut record = document("d1", Some("p"), 1, text, saved);
    record.as_object_mut().unwrap().remove("source_kind");
    let reply = json!({
        "id": "r1",
        "owner": {"project": "p"},
        "markdown": "PERSON_1.",
        "created": 5,
        "bindings": [{"alias": "PERSON_1", "identity": "a"}],
    });
    let answer = admitted(&owner(Some(project(&names, &[])), &[record], &[reply]));
    assert_eq!(answer.failed[0].reason, Reason::DoesNotOpen);
    assert_eq!(answer.table.names.len(), 1);
    assert_eq!(answer.unread_replies, ["r1"]);
    let mut malformed = project(&names, &[]);
    malformed["revision"] = json!("two");
    let doc = document("d2", Some("p"), 1, "x", Value::Null);
    let answer = admitted(&owner(Some(malformed), &[doc], &[]));
    assert_eq!(answer.failed[0].reason, Reason::ProjectDoesNotOpen);
}

/// Tried again after the Project lost its mapping, a dev reply's binding
/// still reads the stored table's name of that id.
#[test]
fn a_retried_reply_reads_the_stored_tables_ids() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    let first = admitted(&owner(Some(project(&names, &[])), &[], &[]));
    let reply = json!({
        "id": "r1",
        "owner": {"project": "p"},
        "title": "Answer",
        "markdown": "PERSON_1 wrote.",
        "created": 5,
        "bindings": [{"alias": "PERSON_1", "identity": "a"}],
        "tokens": [{"start": 0, "end": 8, "binding": 0}],
    });
    let mut retry = owner(Some(project(&mapping(vec![]), &[])), &[], &[reply]);
    retry.table = Some(first.table);
    let answer = admitted(&retry);
    assert_eq!(answer.replies[0].tokens, [(0..8, Some("a".to_string()))]);
}

mod write;

/// A v0.4.0 reply saved without tokens, bound to a group whose root's last
/// wording a Not a name took, reads as the old reader read it: by its
/// group's wordings, a merged one's included, so a loose spelling of the
/// alias is still its token, and as the bound id (review of #1663, P2).
#[test]
fn a_tokenless_reply_bound_to_a_group_with_an_empty_root_reads() {
    let mut root = person("a", "PERSON_1", &[]);
    root.not_a_name_by = Some("d0".into());
    let names = mapping(vec![
        root,
        linked(person("b", "PERSON_2", &["Petra Ivanova"]), "a"),
    ]);
    let reply = json!({
        "id": "r1",
        "owner": {"project": "p"},
        "title": "Answer",
        "markdown": "Person 1 called.",
        "created": 5,
        "bindings": [{"alias": "PERSON_1", "identity": "a"}],
    });
    let answer = admitted(&owner(Some(project(&names, &[])), &[], &[reply]));
    assert_eq!(answer.replies[0].tokens, [(0..8, Some("a".to_string()))]);
}

/// An Unfiled Document whose review does not open still gives its owner
/// its mapping, so its replies read; one whose mapping does not open
/// leaves its replies unread, to be tried again (review of #1663, P2).
#[test]
fn an_unfiled_documents_mapping_is_read_apart_from_its_review() {
    let names = mapping(vec![person("a", "PERSON_1", &["Anna Petrova"])]);
    let text = "PERSON_1 called.";
    let reply = json!({
        "id": "r1",
        "owner": {"document": "u1"},
        "title": "Answer",
        "markdown": "PERSON_1 thanked.",
        "created": 5,
        "bindings": [{"alias": "PERSON_1", "identity": "a"}],
        "tokens": [{"start": 0, "end": 8, "binding": 0}],
    });
    let mut record = document("u1", None, 1, text, json!({"format": 2, "identities": "x"}));
    record["mapping"] = serde_json::to_value(&names).unwrap();
    let answer = admitted(&owner(
        None,
        std::slice::from_ref(&record),
        std::slice::from_ref(&reply),
    ));
    let reasons: Vec<&Reason> = answer.failed.iter().map(|f| &f.reason).collect();
    assert_eq!(reasons, [&Reason::DoesNotOpen]);
    assert_eq!(answer.replies.len(), 1);
    assert_eq!(answer.replies[0].tokens, [(0..8, Some("a".to_string()))]);
    record["mapping"] = json!({"identities": "x"});
    let answer = admitted(&owner(None, &[record], &[reply]));
    assert_eq!(answer.replies, []);
    assert_eq!(answer.unread_replies, ["r1"]);
}

/// A dismissed hint between two names, one merged into a third since,
/// stays: a merged name's primary wording is still its own (review of
/// #1663, P3).
#[test]
fn a_dismissed_hint_of_a_name_merged_since_stays() {
    let names = mapping(vec![
        linked(person("a", "PERSON_1", &["Anna Petrova"]), "c"),
        person("b", "PERSON_2", &["Boris Ivanov"]),
        person("c", "PERSON_3", &["Carla Rossi"]),
    ]);
    let hints = [
        ("Anna Petrova", "Boris Ivanov"),
        ("Carla Rossi", "Boris Ivanov"),
    ];
    let answer = admitted(&owner(Some(project(&names, &hints)), &[], &[]));
    assert_eq!(
        answer.hints,
        [("a".into(), "b".into()), ("c".into(), "b".into())]
    );
}
