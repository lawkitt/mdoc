//! What the user does with names, over a stored Vault: all of it or nothing
//! whenever the app stops, no word left after Forget, and no text out without
//! its copy.
mod common;

use common::{Folder, KEY, new_document, tree};
use mdoc_pii::{
    Category,
    rules::{Document as Open, Find, Number, Project as Rules, Proposal, Refused, Way},
};
use mdoc_vault::{
    AiEvent, Document, Fault, FaultHook, NewDelivery, NewProject, ObjectKind, Owner,
    ProjectDocuments, SharedFrom, Stage, Unsaved, Vault, VaultError, WriteStep,
};
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

/// Finds each of `names` in `document` and takes all that is asked.
fn replace(vault: &Vault, document: &str, names: &[&str]) -> Document {
    let scan = |project: &mut Rules<'_>, d: &mut Open| {
        let finds: Vec<Find> = (names.iter())
            .flat_map(|name| d.state.text.match_indices(name))
            .map(|(at, name)| Find::new(at.into()..(at + name.len()).into(), Category::Person))
            .collect();
        project.scanned(d, &finds);
        let all = Proposal::for_all(project.proposals(d));
        project.accept(d, &all)
    };
    vault.act(document, None, scan).unwrap().record
}

fn new_project(vault: &Vault, name: &str) -> String {
    let new = NewProject {
        name: name.into(),
        ..NewProject::default()
    };
    vault.create_project(new).unwrap().id
}

fn add(vault: &Vault, project: Option<&str>, title: &str, text: &str) -> String {
    let new = new_document(project, title, text);
    vault.create_document(new).unwrap().id
}

fn number_of(vault: &Vault, owner: &Owner, words: &str) -> Number {
    let mut known = vault.known(owner).unwrap();
    let project = known.project();
    let held = |number: &Number| {
        let here = (project.documents.iter())
            .flat_map(|d| &d.places)
            .any(|once| once.number == *number && once.words.as_deref() == Some(words));
        let own = (project.names.get(*number))
            .is_some_and(|name| name.words.iter().any(|held| held.words == words));
        here || own
    };
    let numbers: Vec<Number> = project.names.iter().map(|(number, _)| number).collect();
    numbers.into_iter().find(held).unwrap()
}

#[derive(Clone)]
struct Ids {
    lease: String,
    sale: String,
    brief: String,
    annex: String,
    loose: String,
    reply: String,
}

/// Lease with Brief, Annex and a reply to Brief; Sale; an Unfiled Document
/// with a reply of its own.
fn base(root: &Path) -> Ids {
    let vault = Vault::open(root, &KEY).unwrap();
    let (lease, sale) = (new_project(&vault, "Lease"), new_project(&vault, "Sale"));
    let brief = add(&vault, Some(&lease), "Brief", "Anna Fox met Boris Lane.");
    let annex = add(&vault, Some(&lease), "Annex", "Boris Lane paid.");
    let loose = add(&vault, None, "Loose", "Carl Reed called.");
    for id in [&brief, &annex, &loose] {
        replace(&vault, id, &["Anna Fox", "Boris Lane", "Carl Reed"]);
    }
    let answer = |id: &str| {
        let text = vault.let_out(id, Way::CopyForAi, |_| None).unwrap();
        let from = SharedFrom::Document(id.into());
        let reply = vault.receive_reply(&from, "Answer".into(), None, &text);
        reply.unwrap().0.id
    };
    let reply = answer(&brief);
    answer(&loose);
    let clerk = Way::Connector("Clerk".into());
    vault.let_out(&annex, clerk, |_| None).unwrap();
    Ids {
        lease,
        sale,
        brief,
        annex,
        loose,
        reply,
    }
}

/// All that a user can find in the Vault, without ids made on the way, dates
/// and revisions.
fn seen(vault: &Vault) -> Vec<String> {
    let mut all = Vec::new();
    let project_name = |id: &str| vault.project(id).unwrap().name;
    let mut owners: Vec<(String, Owner)> = (vault.projects().into_iter())
        .map(|project| (project.name, Owner::Project(project.id)))
        .collect();
    for summary in vault.documents() {
        let (record, mut known) = vault.open_document(&summary.id).unwrap();
        let mut open = record.open();
        let project = known.project();
        project.refresh(&mut open);
        let real = open.real_text();
        let place = record.project.as_deref().map(project_name);
        let title = &record.title;
        assert_eq!(summary.project, record.project);
        all.push(format!("{title} in {place:?}: {:?} is {real}", open.state));
        if record.project.is_none() {
            owners.push((record.title, Owner::Document(record.id)));
        }
    }
    for (name, owner) in owners {
        let mut known = vault.known(&owner).unwrap();
        let project = known.project();
        let (names, copies) = (&*project.names, project.copies.len());
        all.push(format!("{name}: {names:?}, {copies} copies"));
        let replies = match &owner {
            Owner::Project(id) => {
                let events = vault.ai_activity(id).unwrap().len();
                all.push(format!("{name}: {events} events"));
                vault.project_replies(id)
            }
            Owner::Document(id) => vault.document_replies(id),
        };
        for reply in replies {
            let (reply, mut known) = vault.open_reply(&reply.id).unwrap();
            let shown = known.project().shown(&reply.open());
            all.push(format!("{name}: {} says {shown}", reply.title));
        }
    }
    all.sort();
    all
}

type Act = fn(&Vault, &Ids) -> Result<(), VaultError>;

const ACTS: [(&str, Act); 12] = [
    ("a new name", |vault, ids| {
        let act = |project: &mut Rules<'_>, d: &mut Open| {
            project.edit(d, 0..0, "Dora Hill and ")?;
            project.scanned(d, &[Find::new(0.into()..9.into(), Category::Person)]);
            let all = project.proposals(d);
            project.accept(d, &all)
        };
        vault.act(&ids.annex, None, act).map(drop)
    }),
    ("a label", |vault, ids| {
        let owner = Owner::Project(ids.lease.clone());
        let number = number_of(vault, &owner, "Anna Fox");
        let act = |project: &mut Rules<'_>| project.rename(number, "TENANT");
        vault.act_on_names(&owner, act).map(drop)
    }),
    ("a text out", |vault, ids| {
        (vault.let_out(&ids.brief, Way::Share, |_| None)).map(drop)
    }),
    ("a text to an app", |vault, ids| {
        (vault.hand_to_app(&ids.lease, "Clerk", &ids.brief, None, |_| None)).map(drop)
    }),
    ("Forget", |vault, ids| {
        let owner = Owner::Project(ids.lease.clone());
        let number = number_of(vault, &owner, "Boris Lane");
        vault.forget(&owner, number).map(drop)
    }),
    ("a move", |vault, ids| {
        vault.file_document(&ids.brief, Some(&ids.sale)).map(drop)
    }),
    ("a move out", |vault, ids| {
        vault.file_document(&ids.brief, None).map(drop)
    }),
    ("a move to a new Project", |vault, ids| {
        let new = NewProject {
            name: "Estate".into(),
            ..NewProject::default()
        };
        (vault.file_in_new_project(&ids.loose, new, |_| {})).map(drop)
    }),
    ("a delete", |vault, ids| {
        (vault.discard_documents(&[&ids.brief, &ids.loose], |_| true)).map(drop)
    }),
    ("a Project's delete", |vault, ids| {
        let documents = ProjectDocuments::MoveToUnfiled;
        vault.discard_project(&ids.lease, documents, None).map(drop)
    }),
    ("a delivery", |vault, ids| {
        let delivery = NewDelivery {
            app: "Clerk".into(),
            title: Some("Note".into()),
            markdown: "PERSON_2 paid.".into(),
            read: vec![ids.annex.clone()],
            as_document: true,
        };
        vault.deliver(&ids.lease, delivery).map(drop)
    }),
    ("a promoted answer", |vault, ids| {
        vault.promote_answer(&ids.reply).map(drop)
    }),
];

fn copy(from: &Path, to: &Path) {
    for (path, bytes) in tree(from) {
        let target = to.join(path.strip_prefix(from).unwrap());
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, bytes).unwrap();
    }
}

type Step = (ObjectKind, String, Stage);

/// Every write step of `act` in the Vault at `root`; the manifest is a cache.
fn steps(root: &Path, ids: &Ids, act: Act) -> usize {
    let steps: Arc<Mutex<Vec<Step>>> = Arc::default();
    let seen = Arc::clone(&steps);
    let hook: FaultHook = Arc::new(move |step: &WriteStep<'_>| {
        if step.kind != ObjectKind::Manifest {
            let step = (step.kind, step.id.to_owned(), step.stage);
            seen.lock().unwrap().push(step);
        }
        Fault::Continue
    });
    let vault = Vault::open_with_hook(root, &KEY, hook).unwrap();
    steps.lock().unwrap().clear();
    act(&vault, ids).unwrap();
    drop(vault);
    steps.lock().unwrap().len()
}

/// `act`, stopped at its write step `at`.
fn stopped(root: &Path, ids: &Ids, act: Act, at: usize) {
    let count: Arc<Mutex<Option<usize>>> = Arc::default();
    let counted = Arc::clone(&count);
    let hook: FaultHook = Arc::new(move |step: &WriteStep<'_>| {
        let mut count = counted.lock().unwrap();
        match (&mut *count, step.kind) {
            (Some(n), kind) if kind != ObjectKind::Manifest => {
                *n += 1;
                match *n == at + 1 {
                    true => Fault::Crash,
                    false => Fault::Continue,
                }
            }
            _ => Fault::Continue,
        }
    });
    let vault = Vault::open_with_hook(root, &KEY, hook).unwrap();
    *count.lock().unwrap() = Some(0);
    let done = act(&vault, ids);
    assert!(matches!(done, Err(VaultError::Crashed)), "{done:?}");
}

#[test]
fn an_action_stopped_at_any_write_is_there_whole_or_not_at_all() {
    let temp = tempfile::tempdir().unwrap();
    let first = temp.path().join("base");
    let ids = base(&first);
    let before = seen(&Vault::open(&first, &KEY).unwrap());
    std::thread::scope(|scope| {
        for (name, act) in ACTS {
            let (temp, first, ids, before) = (temp.path(), &first, &ids, &before);
            scope.spawn(move || {
                let whole = temp.join(name);
                copy(first, &whole);
                let steps = steps(&whole, ids, act);
                let after = seen(&Vault::open(&whole, &KEY).unwrap());
                assert_ne!(*before, after, "{name}");
                let mut there = false;
                for at in 0..steps {
                    let root = temp.join(format!("{name} {at}"));
                    copy(first, &root);
                    stopped(&root, ids, act, at);
                    let vault = Vault::open(&root, &KEY).unwrap();
                    let now = seen(&vault);
                    assert!(now == *before || now == after, "{name} at {at}: {now:#?}");
                    assert!(!there || now == after, "{name} at {at} went back");
                    there = now == after;
                }
                assert!(there, "{name}");
            });
        }
    });
}

#[test]
fn a_new_device_file_gives_no_number_a_second_time() {
    let folder = Folder::new();
    let ids = base(&folder.root);
    let gone = {
        // Forgotten, it is only in the copies.
        let vault = folder.open();
        let owner = Owner::Project(ids.lease.clone());
        let number = number_of(&vault, &owner, "Boris Lane");
        vault.forget(&owner, number).unwrap();
        number
    };
    fs::remove_file(folder.root.join("device.enc")).unwrap();
    let vault = folder.open();
    let other = add(&vault, Some(&ids.sale), "Other", "Dora Hill paid.");
    replace(&vault, &other, &["Dora Hill"]);
    let number = number_of(&vault, &Owner::Project(ids.sale), "Dora Hill");
    assert!(number > gone + 1, "{number}");
}

#[test]
fn a_forgotten_name_is_in_no_record_and_a_stale_window_cannot_bring_it_back() {
    let folder = Folder::new();
    let ids = base(&folder.root);
    let vault = folder.open();
    let (stored, known) = vault.open_document(&ids.brief).unwrap();
    let window = stored.open();
    let number = number_of(&vault, known.owner(), "Boris Lane");
    vault.forget(known.owner(), number).unwrap();
    let left = seen(&vault).join("\n");
    assert!(!left.contains("Boris") && !left.contains("Lane"), "{left}");
    let unsaved = Unsaved {
        project: Some(&ids.lease),
        revision: stored.content_revision,
        document: &window,
    };
    let saved = vault.act(&ids.brief, Some(unsaved), |_, _| Ok(()));
    assert!(matches!(saved, Err(VaultError::Changed)), "{saved:?}");
    vault.file_document(&ids.brief, Some(&ids.sale)).unwrap();
    let saved = vault.act(&ids.brief, Some(unsaved), |_, _| Ok(()));
    assert!(matches!(saved, Err(VaultError::Moved)), "{saved:?}");
}

#[test]
fn a_text_with_something_undecided_stays_and_the_users_own_copy_goes() {
    let folder = Folder::new();
    let ids = base(&folder.root);
    let vault = folder.open();
    let new = add(&vault, Some(&ids.lease), "New", "Anna Fox left.");
    let mark = |project: &mut Rules<'_>, d: &mut Open| {
        project.scanned(d, &[]);
        Ok(())
    };
    vault.act(&new, None, mark).unwrap();
    let out = vault.let_out(&new, Way::CopyForAi, |_| None);
    let undecided = Refused::Undecided;
    assert!(
        matches!(&out, Err(VaultError::Refused(why)) if *why == undecided),
        "{out:?}"
    );
    assert_eq!(
        vault.undecided_documents(&ids.lease).unwrap(),
        [(new.clone(), undecided)]
    );
    let own = vault.let_out(&new, Way::ByHand, |_| None).unwrap();
    assert_eq!(own, "Anna Fox left.");
}

#[test]
fn an_app_reads_back_only_what_it_was_given() {
    let folder = Folder::new();
    let ids = base(&folder.root);
    let vault = folder.open();
    let owner = Owner::Project(ids.lease.clone());
    let boris = number_of(&vault, &owner, "Boris Lane");
    let deliver = |app: &str| {
        let delivery = NewDelivery {
            app: app.into(),
            title: None,
            markdown: format!("PERSON_{boris} paid."),
            read: vec![ids.annex.clone()],
            as_document: false,
        };
        let done = vault.deliver(&ids.lease, delivery).unwrap();
        let (reply, mut known) = vault.open_reply(&done.reply).unwrap();
        let AiEvent::Delivered { read, .. } = done.activity.event else {
            panic!("no delivery");
        };
        assert_eq!(read, std::slice::from_ref(&ids.annex));
        (known.project().shown(&reply.open()), done.unresolved)
    };
    let alias = format!("PERSON_{boris}");
    assert_eq!(deliver("Clerk"), ("Boris Lane paid.".into(), vec![]));
    assert_eq!(deliver("Other"), (format!("{alias} paid."), vec![alias]));
}

#[test]
fn an_answer_reads_a_document_that_moved_and_was_deleted() {
    let folder = Folder::new();
    let ids = base(&folder.root);
    let vault = folder.open();
    let sent = vault.let_out(&ids.loose, Way::CopyForAi, |_| None).unwrap();
    vault.file_document(&ids.loose, Some(&ids.sale)).unwrap();
    assert!(vault.discard_documents(&[&ids.loose], |_| true).unwrap());
    let from = SharedFrom::Project(ids.sale.clone());
    let (reply, mut known) = vault.receive_reply(&from, "A".into(), None, &sent).unwrap();
    let shown = known.project().shown(&reply.open());
    assert_eq!(shown, "Carl Reed called.");
}
