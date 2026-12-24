//! The rules of names and places (#2170) through their public functions: the
//! fixed cases, and a short run of the random steps
//! (`cargo run --release -p mdoc-pii --example rules_search -- <seed> <count>`
//! plays more).
#[path = "rules/search.rs"]
mod search;
#[path = "rules/world.rs"]
mod world;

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
    assert_eq!(cases, 149 + 10);
    assert!(
        bad.is_empty(),
        "{} of {cases} fail:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

#[test]
fn no_random_steps_break_a_rule() {
    let broken: Vec<String> = (0..150)
        .filter_map(|seed| search::search(seed).err())
        .collect();
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
