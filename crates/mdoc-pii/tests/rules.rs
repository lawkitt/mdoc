//! The rules of names and places (#2170) through their public functions: the
//! fixed cases, and a short run of the random steps
//! (`cargo run --release -p mdoc-pii --example rules_search -- <seed> <count>`
//! plays more).
#[path = "rules/search.rs"]
mod search;
#[path = "rules/world.rs"]
mod world;

use mdoc_pii::Category;
use mdoc_pii::rules::{Document, Documents, Find, Names, Numbers, Project, Way};
use world::World;

const CASES: &str = include_str!("rules/cases.txt");

#[test]
fn every_fixed_case_holds() {
    let (mut world, mut title, mut stopped) = (World::default(), "", false);
    let (mut cases, mut bad) = (0, Vec::new());
    let first = CASES.find("\n# ").expect("the cases start with a heading");
    for line in CASES[first..]
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with("# "))
    {
        if let Some(name) = line.strip_prefix("## ").or(line.strip_prefix("-- ")) {
            if line.starts_with('#') {
                world = World::default();
            }
            (title, stopped) = (name, false);
            cases += 1;
            continue;
        }
        for step in line.split(" / ") {
            if stopped {
                break;
            }
            if let Err(stop) = world.step(step) {
                stopped = true;
                bad.push(format!("{title}\n    {step}\n    {stop:?}"));
            }
        }
    }
    assert_eq!(cases, 149 + 261);
    assert!(
        bad.is_empty(),
        "{} of {cases} fail:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

#[test]
fn no_random_steps_break_a_rule() {
    let play = |from| (from..150).step_by(4).map(search::search);
    let broken: Vec<String> = std::thread::scope(|scope| {
        let jobs = [0, 1, 2, 3].map(|from| {
            scope.spawn(move || play(from).filter_map(Result::err).collect::<Vec<_>>())
        });
        (jobs.into_iter())
            .flat_map(|job| job.join().expect("a search"))
            .collect()
    });
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

/// Offsets are of the text that the caller has, also where an alias in it is
/// not brought up to date yet; and a chain of hyphens is no endless name.
#[test]
fn a_text_with_an_old_alias_is_read_as_it_is() {
    let (mut names, mut numbers) = (Names::default(), Numbers::default());
    let mut project = Project {
        names: &mut names,
        numbers: &mut numbers,
        id: Some("1"),
        documents: Documents::of(&[]),
        copies: &[],
    };
    let chain = ["Ивана"; 40].join("-");
    let mut d = Document::new("a", format!("Ann Lee met Bob. {chain}"));
    let find = |start: usize, end: usize| Find::new(start.into()..end.into(), Category::Person);
    project.scanned(&mut d, &[find(0, 7)]);
    let asked = project.proposals(&d);
    project.accept(&mut d, &asked).expect("Ann Lee");
    project.rename(1, "Managing director").expect("a label");
    project.point(&mut d, 13.into()..16.into(), Category::Person);
    let asked = project.proposals(&d);
    project.accept(&mut d, &asked).expect("Bob");
    let (text, _) = project
        .let_out(&mut d, Way::CopyForAi, None)
        .expect("all decided");
    assert_eq!(text, format!("MANAGING_DIRECTOR_1 met PERSON_2. {chain}"));
}

/// A paragraph moved, and one duplicated: whoever stood there stands there.
#[test]
fn a_moved_paragraph_keeps_its_names() {
    let (mut names, mut numbers) = (Names::default(), Numbers::default());
    let mut project = Project {
        names: &mut names,
        numbers: &mut numbers,
        id: Some("1"),
        documents: Documents::of(&[]),
        copies: &[],
    };
    let mut d = Document::new("a", "Ann Lee paid.\n\nThe end.");
    project.scanned(&mut d, &[Find::new(0.into()..7.into(), Category::Person)]);
    let asked = project.proposals(&d);
    project.accept(&mut d, &asked).expect("Ann Lee");
    // Down past "The end.", then a second time below itself.
    let down = [(0..16, ""), (24..24, "\n\nPERSON_1 paid.")];
    project
        .edit_all(&mut d, &down, &[(0..14, 10)])
        .expect("moved");
    let again = [(24..24, "\n\nPERSON_1 paid.")];
    project
        .edit_all(&mut d, &again, &[(10..24, 26)])
        .expect("again");
    assert_eq!(d.state.text, "The end.\n\nPERSON_1 paid.\n\nPERSON_1 paid.");
    assert_eq!(d.real_text(), "The end.\n\nAnn Lee paid.\n\nAnn Lee paid.");
    let ids: Vec<_> = d.state.places.iter().map(|place| place.id).collect();
    assert!(ids[0] != ids[1] && d.state.once.is_empty(), "{:?}", d.state);
}
