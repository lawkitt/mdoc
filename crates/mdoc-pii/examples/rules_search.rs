//! Random steps on the rules of names and places (#2170):
//! `cargo run --release -p mdoc-pii --example rules_search -- <seed> <count>`
//! plays the sequences `seed` to `seed + count`, each in one thread's turn.
//! With `play` it plays the written steps it reads.
#![allow(dead_code)]
#[path = "../tests/rules/search.rs"]
mod search;
#[path = "../tests/rules/world.rs"]
mod world;

use std::sync::atomic::{AtomicU64, Ordering};

fn main() {
    let mut args = std::env::args().skip(1);
    let first = args.next().unwrap_or_default();
    if first == "play" {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            let steps: Vec<String> = line.split(" / ").map(str::to_owned).collect();
            println!("{:?}", search::play(&steps));
        }
        return;
    }
    let seed: u64 = first.parse().expect("a seed, then a count");
    let count: u64 = (args.next().and_then(|n| n.parse().ok())).expect("a count after the seed");
    // A release build ends at a panic: a debug build says at which step.
    static SEED: AtomicU64 = AtomicU64::new(0);
    std::panic::set_hook(Box::new(|why| {
        println!("seed {}: {why}", SEED.load(Ordering::Relaxed));
    }));
    let (mut steps, mut broken) = (0, 0);
    for seed in seed..seed + count {
        SEED.store(seed, Ordering::Relaxed);
        match search::search(seed) {
            Ok(played) => steps += played,
            Err(why) => {
                broken += 1;
                println!("seed {seed}: {why}");
            }
        }
    }
    println!("{count} sequences, {steps} steps in the sound ones, {broken} broken");
    std::process::exit(i32::from(broken > 0));
}
