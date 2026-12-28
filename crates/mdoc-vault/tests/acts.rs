//! What the user does with names, over a stored Vault: all of it or nothing
//! whenever the app stops, no word left after Forget, and no text out without
//! its copy.
mod common;

use common::{Folder, KEY, add, new_project, number_of, replace, spoil, tree};
use mdoc_pii::{
    Category,
    rules::{Document as Open, Find, Grant, Project as Rules, Refused, Way},
};
use mdoc_vault::{
    AiEvent, Fault, FaultHook, NewDelivery, NewProject, ObjectKind, Owner, ProjectDocuments,
    SharedFrom, Stage, Unsaved, Vault, VaultError, WriteStep,
};
use std::{
    collections::BTreeSet,
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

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
    let always = |project: &mut mdoc_vault::Project| {
        project.lists.add_always("Boris Lane", Category::Person);
    };
    vault.update_project(&lease, always).unwrap();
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
    let clerk = Way::Connector(Grant::new("1", "Clerk"));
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
                let lists = vault.project(id).unwrap().lists;
                all.push(format!("{name}: {lists:?}"));
                vault.project_replies(id)
            }
            Owner::Document(id) => vault.document_replies(id),
        };
        for reply in replies {
            let (reply, mut known) = vault.open_reply(&reply.id).unwrap();
            let shown = known.project().shown(&reply.open());
            let title = known.project().shown(&reply.open_title());
            all.push(format!("{name}: {title} says {shown}"));
        }
    }
    all.sort();
    all
}

type Act = fn(&Vault, &Ids) -> Result<(), VaultError>;

const ACTS: [(&str, Act); 13] = [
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
        vault.act_on_names(&owner, None, act).map(drop)
    }),
    ("a text out", |vault, ids| {
        (vault.let_out(&ids.brief, Way::Share, |_| None)).map(drop)
    }),
    ("a text to an app", |vault, ids| {
        (vault.hand_to_app(
            &ids.lease,
            &Grant::new("1", "Clerk"),
            &ids.brief,
            None,
            |text| {
                let whole = 0..text.len();
                Ok::<_, VaultError>(vec![whole])
            },
        ))
        .map(drop)
    }),
    ("Forget", |vault, ids| {
        let owner = Owner::Project(ids.lease.clone());
        let number = number_of(vault, &owner, "Boris Lane");
        vault.forget(&owner, number, None).map(drop)
    }),
    ("a move", |vault, ids| {
        vault
            .file_document(&ids.brief, None, Some(&ids.sale))
            .map(drop)
    }),
    ("a move out", |vault, ids| {
        vault.file_document(&ids.brief, None, None).map(drop)
    }),
    ("a move to a new Project", |vault, ids| {
        let new = NewProject {
            name: "Estate".into(),
            ..NewProject::default()
        };
        (vault.file_in_new_project(&ids.loose, None, new, |_| {})).map(drop)
    }),
    ("a delete", |vault, ids| {
        (vault.discard_documents(&[&ids.brief, &ids.loose], |_| true)).map(drop)
    }),
    ("a Project's delete", |vault, ids| {
        let documents = ProjectDocuments::MoveToUnfiled;
        vault.discard_project(&ids.lease, documents, None).map(drop)
    }),
    ("a Project's delete with its Documents", |vault, ids| {
        let documents = ProjectDocuments::Delete;
        vault.discard_project(&ids.lease, documents, None).map(drop)
    }),
    ("a delivery", |vault, ids| {
        let delivery = NewDelivery {
            grant: Grant::new("1", "Clerk"),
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
        vault.forget(&owner, number, None).unwrap();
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
    vault.forget(known.owner(), number, None).unwrap();
    let left = seen(&vault).join("\n");
    assert!(!left.contains("Boris") && !left.contains("Lane"), "{left}");
    let unsaved = Unsaved {
        project: Some(&ids.lease),
        revision: stored.content_revision,
        document: &window,
        known: None,
    };
    let saved = vault.act(&ids.brief, Some(unsaved), |_, _| Ok(()));
    assert!(matches!(saved, Err(VaultError::Changed)), "{saved:?}");
    vault
        .file_document(&ids.brief, None, Some(&ids.sale))
        .unwrap();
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
    let listed = vault.list_for_apps(&ids.lease, |_| None, |_| Vec::new());
    let stays: Vec<_> = (listed.unwrap().into_iter())
        .filter_map(|offered| Some((offered.id, offered.left.err()?)))
        .collect();
    assert_eq!(stays, [(new.clone(), undecided)]);
    let own = vault.let_out(&new, Way::ByHand, |_| None).unwrap();
    assert_eq!(own, "Anna Fox left.");
}

/// #2267: a document said "Reviewed" while an AI app was refused it, when
/// another document had taught its Project a name.
#[test]
fn a_document_refused_to_an_app_counts_what_it_asks() {
    let list: Act = |vault, ids| {
        let listed = vault.list_for_apps(&ids.lease, |_| None, |_| Vec::new());
        listed.map(drop)
    };
    let read: Act = |vault, ids| {
        let clerk = Grant::new("1", "Clerk");
        let whole = |text: &str| {
            let whole = 0..text.len();
            Ok::<_, VaultError>(vec![whole])
        };
        match vault.hand_to_app(&ids.lease, &clerk, &ids.loose, None, whole) {
            Err(VaultError::Refused(_)) => Ok(()),
            handed => handed.map(drop),
        }
    };
    for look in [list, read] {
        let folder = Folder::new();
        let mut ids = base(&folder.root);
        let vault = folder.open();
        ids.loose = add(&vault, Some(&ids.lease), "Note", "Dora Hill paid.");
        replace(&vault, &ids.loose, &[]);
        let (stored, _) = vault.open_document(&ids.loose).unwrap();
        let teach = |project: &mut Rules<'_>, d: &mut Open| {
            project.edit(d, 0..0, "Dora Hill and ")?;
            project.scanned(d, &[Find::new(0.into()..9.into(), Category::Person)]);
            let all = project.proposals(d);
            project.accept(d, &all)
        };
        vault.act(&ids.annex, None, teach).unwrap();
        let asks = |vault: &Vault, id: &str| {
            let documents = vault.documents();
            let one = documents.iter().find(|one| one.id == id);
            one.unwrap().counts.unwrap().proposed
        };
        assert_eq!(asks(&vault, &ids.loose), 0);
        look(&vault, &ids).unwrap();
        assert_eq!(asks(&vault, &ids.loose), 1);
        // Once is enough.
        let files = tree(&folder.root);
        look(&vault, &ids).unwrap();
        assert!(files == tree(&folder.root));
        // Who has it open saves as before.
        let mut window = stored.open();
        window.state.text.push_str(" Today.");
        let unsaved = Unsaved {
            project: Some(&ids.lease),
            revision: stored.content_revision,
            document: &window,
            known: None,
        };
        vault.act(&ids.loose, Some(unsaved), |_, _| Ok(())).unwrap();
        // An older version saw more to ask than there is.
        let old = |document: &mut mdoc_vault::Document| {
            document.counts.as_mut().unwrap().proposed = 3;
        };
        vault.update_document(&ids.brief, old).unwrap();
        ids.loose = ids.brief.clone();
        look(&vault, &ids).unwrap();
        drop(vault);
        assert_eq!(asks(&folder.open(), &ids.brief), 0);
    }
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
            grant: Grant::new("1", app),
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
    vault
        .file_document(&ids.loose, None, Some(&ids.sale))
        .unwrap();
    assert!(vault.discard_documents(&[&ids.loose], |_| true).unwrap());
    let from = SharedFrom::Project(ids.sale.clone());
    let (reply, mut known) = vault.receive_reply(&from, "A".into(), None, &sent).unwrap();
    let shown = known.project().shown(&reply.open());
    assert_eq!(shown, "Carl Reed called.");
}

#[test]
fn a_proposal_of_someone_forgotten_since_is_refused() {
    let folder = Folder::new();
    let ids = base(&folder.root);
    let vault = folder.open();
    let new = add(&vault, Some(&ids.lease), "New", "Boris Lane left.");
    let act = |project: &mut Rules<'_>, d: &mut Open| {
        project.scanned(d, &[]);
        Ok(project.proposals(d))
    };
    let asked = vault.act(&new, None, act).unwrap().answer;
    let owner = Owner::Project(ids.lease.clone());
    let boris = number_of(&vault, &owner, "Boris Lane");
    vault.forget(&owner, boris, None).unwrap();
    let late = vault.act(&new, None, |project, d| project.accept(d, &asked));
    let missing = Refused::Missing;
    assert!(matches!(&late, Err(VaultError::Refused(why)) if *why == missing));
    let (record, _) = vault.open_document(&new).unwrap();
    assert!(record.open().state.places.is_empty());
}

#[test]
fn a_document_that_does_not_open_keeps_its_names_known() {
    let folder = Folder::new();
    let ids = base(&folder.root);
    let file = format!("docs/{}/doc.enc", ids.annex);
    let vault = folder.open();
    // Dora Hill is in the Annex alone.
    let act = |project: &mut Rules<'_>, d: &mut Open| project.edit(d, 0..0, "Dora Hill. ");
    vault.act(&ids.annex, None, act).unwrap();
    replace(&vault, &ids.annex, &["Dora Hill"]);
    let new = add(&vault, Some(&ids.lease), "New", "Dora Hill left.");
    let scan = |project: &mut Rules<'_>, d: &mut Open| {
        project.scanned(d, &[]);
        Ok(())
    };
    vault.act(&new, None, scan).unwrap();
    spoil(&folder.root, &file, Some(b"spoiled"));
    let out = |vault: &Vault| vault.let_out(&new, Way::CopyForAi, |_| None);
    let undecided = Refused::Undecided;
    for deleted in [false, true] {
        if deleted {
            assert!(vault.discard_documents(&[&ids.annex], |_| true).unwrap());
        }
        for vault in [&vault, &folder.open()] {
            let left = out(vault);
            assert!(
                matches!(&left, Err(VaultError::Refused(why)) if *why == undecided),
                "{deleted}: {left:?}"
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn a_document_without_permission_stops_no_other() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    let ids = base(&folder.root);
    let file = folder.root.join(format!("docs/{}/doc.enc", ids.annex));
    let vault = folder.open();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    assert!(vault.let_out(&ids.brief, Way::CopyForAi, |_| None).is_ok());
    assert!(vault.let_out(&ids.loose, Way::CopyForAi, |_| None).is_ok());
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(vault.let_out(&ids.annex, Way::CopyForAi, |_| None).is_ok());
}

/// Each file of copies damaged or gone: nothing stops, the user is told once,
/// and an answer to a lost copy reads nobody.
#[test]
fn a_project_goes_on_without_lost_copies() {
    for bytes in [None, Some(&b"spoiled"[..])] {
        for unfiled in [true, false] {
            let folder = Folder::new();
            let vault = folder.open();
            let project = (!unfiled).then(|| new_project(&vault, "Lease"));
            let letter = add(&vault, project.as_deref(), "Letter", "Dora Hill paid.");
            replace(&vault, &letter, &["Dora Hill"]);
            let from = SharedFrom::Document(letter.clone());
            let reads = |vault: &Vault| {
                let answer = vault.receive_reply(&from, "A".into(), None, "PERSON_1 paid.");
                let (reply, mut known) = answer.unwrap();
                known.project().voices(&reply.open()).len()
            };
            vault.let_out(&letter, Way::CopyForAi, |_| None).unwrap();
            assert_eq!(reads(&vault), 1);
            let own = format!("docs/{letter}/records.enc");
            let file = match &project {
                Some(id) => format!("records/{id}.enc"),
                None => own.clone(),
            };
            let lose = || {
                for file in BTreeSet::from([&file, &own]) {
                    spoil(&folder.root, file, bytes);
                }
            };
            lose();
            assert_eq!(reads(&vault), 0);
            assert_eq!(
                vault.lost_copies(),
                [if unfiled { "Letter" } else { "Lease" }]
            );
            // Whoever only reads leaves it to the next, who hears of it too.
            let aside = folder.root.join(&file).with_extension("damaged");
            assert!(!aside.exists());
            assert_eq!(folder.open().lost_copies().len(), 0);
            // The next copy is read again, and the user hears nothing more.
            vault.let_out(&letter, Way::CopyForAi, |_| None).unwrap();
            assert_eq!(fs::read(&aside).ok().as_deref(), bytes);
            for vault in [&vault, &folder.open()] {
                assert_eq!(reads(vault), 1);
                assert!(vault.lost_copies().is_empty());
            }
            // Until that one is lost too.
            lose();
            assert_eq!(reads(&vault), 0);
            assert_eq!(vault.lost_copies().len(), 1);
            vault.let_out(&letter, Way::CopyForAi, |_| None).unwrap();
            let sale = new_project(&vault, "Sale");
            vault.file_document(&letter, None, Some(&sale)).unwrap();
            vault.discard_documents(&[&letter], |_| true).unwrap();
            if let Some(id) = &project {
                vault
                    .discard_project(id, ProjectDocuments::Delete, None)
                    .unwrap();
            }
            assert!(!aside.exists());
        }
    }
}

/// A file that can't be read for now is no lost one.
#[cfg(unix)]
#[test]
fn copies_without_permission_stay_where_they_are() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    let ids = base(&folder.root);
    let vault = folder.open();
    let file = folder.root.join(format!("records/{}.enc", ids.lease));
    let was = fs::read(&file).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    let left = vault.let_out(&ids.brief, Way::CopyForAi, |_| None);
    assert!(matches!(left, Err(VaultError::Io(_))), "{left:?}");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(fs::read(&file).unwrap(), was);
    assert!(vault.lost_copies().is_empty());
    vault.let_out(&ids.brief, Way::CopyForAi, |_| None).unwrap();
}

#[test]
fn a_step_can_be_redone_after_a_move() {
    let folder = Folder::new();
    let ids = base(&folder.root);
    let vault = folder.open();
    let new = add(&vault, None, "Letter", "Dora Hill paid.");
    let before = vault.document(&new).unwrap().open();
    let replaced = replace(&vault, &new, &["Dora Hill"]);
    vault.let_out(&new, Way::CopyForAi, |_| None).unwrap();
    let mut open = replaced.open();
    let after = open.state.clone();
    (open.state, open.redo) = (before.state, vec![after.clone()]);
    let unsaved = Unsaved {
        project: None,
        revision: replaced.content_revision,
        document: &open,
        known: None,
    };
    let moved = vault.file_document(&new, Some(unsaved), Some(&ids.sale));
    let mut moved = moved.unwrap();
    assert_eq!(moved.known.project().copies.len(), 1);
    assert!(moved.known.project().redo(&mut moved.open));
    let unsaved = Unsaved {
        project: Some(&ids.sale),
        revision: moved.document.content_revision,
        document: &moved.open,
        known: None,
    };
    let saved = vault.act(&new, Some(unsaved), |_, _| Ok(())).unwrap();
    assert_eq!(saved.record.open().state.text, after.text);
}

#[test]
fn a_delivery_reads_its_title_and_its_edits_by_what_the_app_got() {
    let folder = Folder::new();
    let ids = base(&folder.root);
    let vault = folder.open();
    let owner = Owner::Project(ids.lease.clone());
    let (anna, boris) = (
        number_of(&vault, &owner, "Anna Fox"),
        number_of(&vault, &owner, "Boris Lane"),
    );
    let delivery = NewDelivery {
        grant: Grant::new("1", "Clerk"),
        title: Some(format!("On PERSON_{boris}")),
        markdown: "Paid.".into(),
        read: vec![ids.annex.clone()],
        as_document: false,
    };
    let reply = vault.deliver(&ids.lease, delivery).unwrap().reply;
    // Of Anna Fox this app got nothing.
    let more = format!(" PERSON_{anna} and PERSON_{boris}.");
    let edit = |project: &Rules<'_>, reply: &mut mdoc_pii::rules::Reply| {
        let end = reply.state.text.len();
        project.edit_reply(reply, end..end, &more);
        Ok(())
    };
    let (stored, mut known) = vault.act_on_reply(&reply, None, edit).unwrap();
    let read = |stored: &mdoc_vault::Reply, known: &mut mdoc_vault::Known| {
        let project = known.project();
        (
            project.shown(&stored.open_title()),
            project.shown(&stored.open()),
        )
    };
    let shown = read(&stored, &mut known);
    let text = format!("Paid. PERSON_{anna} and Boris Lane.");
    assert_eq!(shown, ("On Boris Lane".into(), text));
    vault.forget(&owner, boris, None).unwrap();
    let (stored, mut known) = vault.open_reply(&reply).unwrap();
    assert_eq!(read(&stored, &mut known).0, format!("On PERSON_{boris}"));
}

#[test]
fn a_forgotten_name_leaves_the_manifest_at_once() {
    let folder = Folder::new();
    let ids = base(&folder.root);
    let vault = folder.open();
    let manifest = folder.root.join("manifest.enc");
    let owner = Owner::Project(ids.lease.clone());
    let boris = number_of(&vault, &owner, "Boris Lane");
    // It is written now, and so not again for a while.
    vault
        .act(&ids.annex, None, |p, d| p.edit(d, 0..0, "So "))
        .unwrap();
    vault.flush().unwrap();
    let mut before = fs::read(&manifest).unwrap();
    let mut written = |what: &str| {
        let now = fs::read(&manifest).unwrap();
        assert_ne!(before, now, "{what}");
        before = now;
    };
    vault.forget(&owner, boris, None).unwrap();
    written("Forget");
    vault.discard_documents(&[&ids.annex], |_| true).unwrap();
    written("a delete");
}

#[test]
fn a_forgotten_name_leaves_a_document_that_does_not_open() {
    let folder = Folder::new();
    let ids = base(&folder.root);
    spoil(
        &folder.root,
        &format!("docs/{}/doc.enc", ids.annex),
        Some(b"spoiled"),
    );
    let vault = folder.open();
    let last = |vault: &Vault| format!("{:?}", vault.unopened_in(Some(&ids.lease)));
    assert!(last(&vault).contains("Boris Lane"));
    let owner = Owner::Project(ids.lease.clone());
    let boris = number_of(&vault, &owner, "Boris Lane");
    vault.forget(&owner, boris, None).unwrap();
    assert!(!last(&folder.open()).contains("Boris Lane"));
}

#[test]
fn a_text_without_an_alias_leaves_no_copy() {
    let folder = Folder::new();
    let vault = folder.open();
    let project = new_project(&vault, "Lease");
    let note = add(&vault, Some(&project), "Note", "It rained.");
    replace(&vault, &note, &[]);
    vault.let_out(&note, Way::CopyForAi, |_| None).unwrap();
    // Nothing left that an answer could need.
    let file = folder.root.join(format!("records/{project}.enc"));
    assert!(!file.exists());
    let from = SharedFrom::Document(note);
    folder
        .open()
        .receive_reply(&from, "A".into(), None, "Yes.")
        .unwrap();
}

#[test]
fn an_exported_project_has_the_names_as_they_are_and_answers_to_it_read() {
    let folder = Folder::new();
    let vault = folder.open();
    let lease = new_project(&vault, "Lease");
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
    replace(&vault, &letter, &["Dora Hill"]);
    let owner = Owner::Project(lease.clone());
    let dora = number_of(&vault, &owner, "Dora Hill");
    (vault.act_on_names(&owner, None, |project| project.rename(dora, "Tenant"))).unwrap();
    let into = tempfile::tempdir().unwrap();
    let exported = vault.export_project(&lease, into.path()).unwrap();
    let text = std::fs::read_to_string(exported.folder.join("Letter.md")).unwrap();
    assert_eq!(text, format!("TENANT_{dora} paid."));
    let from = SharedFrom::Document(letter);
    let (reply, _) = (vault.receive_reply(&from, "A".into(), None, &text)).unwrap();
    assert_eq!(reply.names.len(), 1);
}

#[test]
fn an_export_names_the_document_that_it_could_not_read() {
    let folder = Folder::new();
    let vault = folder.open();
    let (lease, sale) = (new_project(&vault, "Lease"), new_project(&vault, "Sale"));
    let letter = add(&vault, Some(&lease), "Letter", "Dora Hill paid.");
    add(&vault, Some(&lease), "Memo", "Paid.");
    let other = add(&vault, Some(&sale), "Offer", "Sold.");
    drop(vault);
    for id in [letter, other] {
        spoil(
            &folder.root,
            &format!("docs/{id}/doc.enc"),
            Some(b"spoiled"),
        );
    }
    let into = tempfile::tempdir().unwrap();
    let exported = (folder.open().export_project(&lease, into.path())).unwrap();
    assert_eq!(exported.documents, 1);
    let failed: Vec<_> = exported.failed.iter().map(|(title, _)| title).collect();
    assert_eq!(failed, ["Letter"]);
}

#[test]
fn the_clipboard_takes_no_title_for_a_name() {
    let folder = Folder::new();
    let ids = base(&folder.root);
    let vault = folder.open();
    let text = "Then Judge Fox left.";
    let lease = Owner::Project(ids.lease);
    let out = vault.let_out_clipboard(&lease, text, vec!["judge".into()]);
    let (out, names) = out.unwrap();
    assert_eq!(names, 1);
    assert!(out.starts_with("Then Judge PERSON_"), "{out}");
    let known = vault.known(&lease).unwrap();
    assert!(!format!("{:?}", known.names()).contains("Judge"));
}

#[test]
fn an_answer_reads_no_place_of_the_clipboard_as_one_of_its_document() {
    let folder = Folder::new();
    let vault = folder.open();
    let letter = add(&vault, None, "Letter", "Dora Hill paid Carl Dent.");
    replace(&vault, &letter, &["Dora Hill", "Carl Dent"]);
    let owner = Owner::Document(letter.clone());
    let carl = number_of(&vault, &owner, "Carl Dent");
    // Carl comes first there.
    let clip = vault.let_out_clipboard(&owner, "Carl Dent thanked Dora Hill.", Vec::new());
    assert_eq!(clip.unwrap().1, 2);
    let from = SharedFrom::Document(letter);
    let answer = format!("PERSON_{carl} wrote.");
    let (reply, _) = vault
        .receive_reply(&from, "A".into(), None, &answer)
        .unwrap();
    assert_eq!(reply.names[0].number, carl);
}

/// A document called "PERSON_1" is no alias: whom the user says is meant in an
/// answer to it changes no title that mdoc gave.
#[test]
fn a_title_of_mdocs_own_reads_no_alias() {
    let folder = Folder::new();
    let vault = folder.open();
    let letter = add(&vault, None, "PERSON_1", "Dora Hill paid Carl Dent.");
    replace(&vault, &letter, &["Dora Hill", "Carl Dent"]);
    let from = SharedFrom::Document(letter);
    let title = "Reply to PERSON_1".to_owned();
    let (reply, _) = (vault.receive_reply(&from, title.clone(), None, "PERSON_1 agrees.")).unwrap();
    let tell = |p: &Rules<'_>, reply: &mut mdoc_pii::rules::Reply| {
        p.tell(reply, 0..8, 2);
        Ok(())
    };
    vault.act_on_reply(&reply.id, None, tell).unwrap();
    assert_eq!(vault.promote_answer(&reply.id).unwrap().title, title);
}

#[test]
fn a_document_nobody_can_say_the_names_of_stops_its_project() {
    // Its Project isn't known either: the names may be of any.
    let folder = Folder::new();
    let ids = base(&folder.root);
    spoil(
        &folder.root,
        &format!("docs/{}/doc.enc", ids.annex),
        Some(b"spoiled"),
    );
    spoil(&folder.root, "manifest.enc", Some(b"another format"));
    let vault = folder.open();
    let of_annex = |done: Result<String, VaultError>| match done {
        Err(VaultError::Damaged { kind, id }) => kind == ObjectKind::Document && id == ids.annex,
        _ => false,
    };
    assert!(of_annex(
        vault.let_out(&ids.brief, Way::CopyForAi, |_| None)
    ));
    let lease = Owner::Project(ids.lease);
    let clipboard = vault.let_out_clipboard(&lease, "Anna Fox left.", Vec::new());
    assert!(of_annex(clipboard.map(|(text, _)| text)));
    vault.let_out(&ids.brief, Way::ByHand, |_| None).unwrap();
    // An Unfiled one knows only its own.
    vault.let_out(&ids.loose, Way::CopyForAi, |_| None).unwrap();
    assert!(vault.discard_documents(&[&ids.annex], |_| true).unwrap());
    vault.let_out(&ids.brief, Way::CopyForAi, |_| None).unwrap();
}

#[test]
fn a_document_that_does_not_open_goes_with_its_project_and_cannot_be_moved() {
    let folder = Folder::new();
    let ids = base(&folder.root);
    let file = format!("docs/{}/doc.enc", ids.annex);
    spoil(&folder.root, &file, Some(b"spoiled"));
    let vault = folder.open();
    let moved = vault.discard_project(&ids.lease, ProjectDocuments::MoveToUnfiled, None);
    assert!(
        matches!(&moved, Err(VaultError::Damaged { id, .. }) if *id == ids.annex),
        "{moved:?}"
    );
    assert!(vault.project(&ids.lease).is_ok());
    let known: Vec<String> = (vault.documents_in(Some(&ids.lease)).into_iter())
        .map(|document| document.id)
        .collect();
    let replies = vault.replies_of_project(&ids.lease);
    let delete = |asked: &[String]| {
        let asked = Some((asked, &replies[..]));
        vault.discard_project(&ids.lease, ProjectDocuments::Delete, asked)
    };
    // Not one that the user wasn't asked about.
    assert!(!delete(&known).unwrap());
    assert!(folder.root.join(&file).exists());
    let lost = vault.unopened_in(Some(&ids.lease)).into_iter();
    let all: Vec<String> = lost.map(|one| one.id).chain(known).collect();
    assert!(delete(&all).unwrap());
    assert!(!folder.root.join(file).exists());
}

/// A Document that says "Dora Hill", whom the Annex alone knows.
fn dora(vault: &Vault, ids: &Ids) -> String {
    let new = add(vault, Some(&ids.lease), "New", "Dora Hill left.");
    let scan = |project: &mut Rules<'_>, d: &mut Open| {
        project.scanned(d, &[]);
        Ok(())
    };
    vault.act(&new, None, scan).unwrap();
    let act = |project: &mut Rules<'_>, d: &mut Open| project.edit(d, 0..0, "Dora Hill. ");
    vault.act(&ids.annex, None, act).unwrap();
    replace(vault, &ids.annex, &["Dora Hill"]);
    new
}

#[test]
fn the_later_summary_of_a_damaged_document_wins() {
    for bytes in [None, Some(&b"spoiled"[..])] {
        let folder = Folder::new();
        let ids = base(&folder.root);
        let idle = folder.open();
        let new = {
            let vault = folder.open();
            let new = dora(&vault, &ids);
            vault.flush().unwrap();
            new
        };
        let annex = format!("docs/{}/doc.enc", ids.annex);
        // Another file of it is there, so nobody deleted it.
        folder
            .open()
            .let_out(&ids.annex, Way::ByHand, |_| None)
            .unwrap();
        spoil(&folder.root, &annex, bytes);
        for vault in [&idle, &folder.open(), &idle] {
            let out = vault.let_out(&new, Way::CopyForAi, |_| None);
            let undecided = Refused::Undecided;
            assert!(
                matches!(&out, Err(VaultError::Refused(why)) if *why == undecided),
                "{out:?}"
            );
            vault.flush().unwrap();
        }
    }
}

#[cfg(unix)]
#[test]
fn nothing_that_cannot_be_read_only_now_is_lost() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    let ids = base(&folder.root);
    let vault = folder.open();
    let owner = Owner::Project(ids.lease.clone());
    let new = dora(&vault, &ids);
    vault.flush().unwrap();
    let annex = folder.root.join(format!("docs/{}/doc.enc", ids.annex));
    let allow = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    allow(&annex, 0o000);
    // Forget and both ways to delete the Project wait for it.
    let boris = number_of(&vault, &owner, "Boris Lane");
    assert!(matches!(
        vault.forget(&owner, boris, None),
        Err(VaultError::Io(_))
    ));
    for documents in [ProjectDocuments::Delete, ProjectDocuments::MoveToUnfiled] {
        let gone = vault.discard_project(&ids.lease, documents, None);
        assert!(matches!(gone, Err(VaultError::Io(_))));
    }
    // The manifest has what is known of it, and isn't written anew.
    let manifest = folder.root.join("manifest.enc");
    let was = fs::read(&manifest).unwrap();
    allow(&manifest, 0o000);
    assert!(Vault::open(&folder.root, &KEY).is_err());
    allow(&manifest, 0o600);
    assert_eq!(fs::read(&manifest).unwrap(), was);
    let out = folder.open().let_out(&new, Way::CopyForAi, |_| None);
    let undecided = Refused::Undecided;
    assert!(matches!(&out, Err(VaultError::Refused(why)) if *why == undecided));
    allow(&annex, 0o600);
    vault.forget(&owner, boris, None).unwrap();
}

#[test]
fn a_document_that_missed_a_forget_harms_no_project_it_moves_to() {
    let folder = Folder::new();
    let ids = base(&folder.root);
    let vault = folder.open();
    let new = add(&vault, Some(&ids.lease), "New", "Dora Hill left.");
    replace(&vault, &new, &["Dora Hill"]);
    let file = format!("docs/{new}/doc.enc");
    let backup = fs::read(folder.root.join(&file)).unwrap();
    let owner = Owner::Project(ids.lease.clone());
    let dora = number_of(&vault, &owner, "Dora Hill");
    spoil(&folder.root, &file, Some(b"spoiled"));
    vault.forget(&owner, dora, None).unwrap();
    fs::write(folder.root.join(&file), backup).unwrap();
    let empty = new_project(&vault, "Empty");
    for to in [Some(empty.as_str()), None] {
        vault.file_document(&new, None, to).unwrap();
        let (record, _) = vault.open_document(&new).unwrap();
        assert!(record.open().state.text.contains("PERSON_"));
        if let Some(project) = to {
            let other = add(&vault, Some(project), "Other", "Nobody.");
            let scan = |project: &mut Rules<'_>, d: &mut Open| {
                project.scanned(d, &[]);
                Ok(())
            };
            vault.act(&other, None, scan).unwrap();
            vault.let_out(&other, Way::CopyForAi, |_| None).unwrap();
        }
    }
}
