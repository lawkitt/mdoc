//! The rules of names and places (#2170) through their public functions: the
//! fixed cases, and a short run of the random steps
//! (`cargo run --release -p mdoc-pii --example rules_search -- <seed> <count>`
//! plays more).
#[path = "rules/world.rs"]
mod world;

use world::World;

/// They expect that a sentence's first word can be a name's; #2170 decides.
const WAITING: [&str; 2] = [
    "2095 another letter's surname does not speak here",
    "a surname several people have stays with whom it was",
];
const CASES: &str = include_str!("rules/cases.txt");

#[test]
fn every_fixed_case_holds() {
    let (mut world, mut title, mut stopped) = (World::default(), "", false);
    let (mut cases, mut bad, mut waiting) = (0, Vec::new(), Vec::new());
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
                match WAITING.contains(&title) {
                    true => waiting.push(title),
                    false => bad.push(format!("{title}\n    {step}\n    {stop:?}")),
                }
            }
        }
    }
    assert_eq!(cases, 149);
    assert_eq!(waiting, WAITING, "one that holds now waits no more");
    assert!(
        bad.is_empty(),
        "{} of {cases} fail:\n{}",
        bad.len(),
        bad.join("\n")
    );
}
