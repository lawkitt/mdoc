//! Random action sequences. A step is a kind and three numbers, read
//! against the state it meets (the n-th document, the n-th marked
//! occurrence, ...), so a sequence stays meaningful when shrinking drops
//! steps from it, and prints as one line of Rust.
use crate::core::{Category, Occurrence};

/// SplitMix64: the same numbers for a seed everywhere.
#[derive(Clone, Debug)]
pub struct Rng(pub u64);

impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    NewProject,
    /// `a` picks a Project, or a new Unfiled place; `b` seeds the text.
    AddDocument,
    DeleteDocument,
    /// `a` document, `b` wording, `c` some of its occurrences or all.
    Name,
    /// As Name, then `c` picks the name it joins, in the same place.
    AddWording,
    /// `a` marked occurrence, `b` and `c` the alias.
    Rename,
    /// `a` marked occurrence, `b` the one in the same place it joins.
    Merge,
    Unmerge,
    Forget,
    /// `a` document, `b` name, `c` some of its occurrences.
    NewAlias,
    /// `a` document, `b` another Project.
    MoveToProject,
    MoveToUnfiled,
    Undo,
    /// `a` document. Never drawn: it follows an Undo now and then.
    Redo,
    /// `a` document, `b` which marked occurrences it quotes.
    Reply,
    /// `a` marked occurrence or row, `b` the category.
    SetCategory,
    /// `a` reply, `b` which marked occurrences of its document it now
    /// quotes.
    EditReply,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Op {
    pub kind: Kind,
    pub a: u32,
    pub b: u32,
    pub c: u32,
}

pub const fn op(kind: Kind, a: u32, b: u32, c: u32) -> Op {
    Op { kind, a, b, c }
}

/// Wordings that meet often: forms of one name, one wording two names
/// could hold, and one wording in two categories.
pub const VOCABULARY: &[(&str, Category)] = &[
    ("Peter Jackson", Category::Person),
    ("Peter", Category::Person),
    ("Mr Jackson", Category::Person),
    ("Boris", Category::Person),
    ("Boris Petrov", Category::Person),
    ("Anna", Category::Person),
    ("Penrow", Category::Person),
    ("Penrow", Category::Organization),
    ("Acme Corp", Category::Organization),
    ("Acme", Category::Organization),
];

/// The text of a new document from its seed.
pub fn text(seed: u32) -> Vec<Occurrence> {
    let mut rng = Rng(u64::from(seed));
    let len = 4 + rng.below(6);
    (0..len)
        .map(|_| {
            let (wording, category) = VOCABULARY[rng.below(VOCABULARY.len() as u64) as usize];
            Occurrence {
                wording: wording.to_owned(),
                category,
            }
        })
        .collect()
}

/// How often each kind comes, out of the sum.
const WEIGHTS: &[(Kind, u64)] = &[
    (Kind::NewProject, 2),
    (Kind::AddDocument, 4),
    (Kind::DeleteDocument, 1),
    (Kind::Name, 22),
    (Kind::AddWording, 6),
    (Kind::Rename, 8),
    (Kind::Merge, 8),
    (Kind::Unmerge, 5),
    (Kind::Forget, 4),
    (Kind::NewAlias, 5),
    (Kind::MoveToProject, 8),
    (Kind::MoveToUnfiled, 3),
    (Kind::Undo, 12),
    (Kind::Reply, 8),
    (Kind::SetCategory, 4),
    (Kind::EditReply, 4),
];

/// The sequence of `seed`: two Projects and three documents, then random
/// steps, a move often followed by its Undo, an Undo now and then by its
/// Redo.
pub fn sequence(seed: u64) -> Vec<Op> {
    let mut rng = Rng(seed);
    let mut ops = vec![op(Kind::NewProject, 0, 0, 0), op(Kind::NewProject, 0, 0, 0)];
    for a in 0..3 {
        let b = number(&mut rng);
        ops.push(op(Kind::AddDocument, a, b, 0));
    }
    let total: u64 = WEIGHTS.iter().map(|(_, weight)| weight).sum();
    let len = 15 + rng.below(50);
    for _ in 0..len {
        let mut pick = rng.below(total);
        let kind = WEIGHTS
            .iter()
            .find(|(_, weight)| {
                let hit = pick < *weight;
                pick = pick.saturating_sub(*weight);
                hit
            })
            .map(|(kind, _)| *kind)
            .expect("a kind");
        let (a, b, c) = (number(&mut rng), number(&mut rng), number(&mut rng));
        ops.push(op(kind, a, b, c));
        // Drawn from `c`, so the sequences of the seeds keep their other
        // steps: one Undo in three is followed by its Redo, one in six by
        // a second Undo and two Redos.
        if kind == Kind::Undo {
            match c % 6 {
                0 | 3 => ops.push(op(Kind::Redo, a, 0, 0)),
                1 => ops.extend([
                    op(Kind::Undo, a, 0, 0),
                    op(Kind::Redo, a, 0, 0),
                    op(Kind::Redo, a, 0, 0),
                ]),
                _ => {}
            }
        }
        if matches!(kind, Kind::MoveToProject | Kind::MoveToUnfiled) && rng.below(10) < 3 {
            ops.push(op(Kind::Undo, a, 0, 0));
        }
    }
    ops
}

fn number(rng: &mut Rng) -> u32 {
    rng.below(1 << 16) as u32
}

/// The sequence as Rust, ready for a test's list of found sequences.
pub fn rust(ops: &[Op]) -> String {
    let mut out = String::from("&[\n");
    for step in ops {
        out.push_str(&format!(
            "    op({:?}, {}, {}, {}),\n",
            step.kind, step.a, step.b, step.c
        ));
    }
    out.push(']');
    out
}
