//! Spike #1420 (not for main): Home as a card grid of 200 Vault documents,
//! plain cards (title, type, modification time, review state) or text
//! thumbnails (the first lines of each document's text, its names marked),
//! read from the Vault and drawn in memory only.
//!
//! Two drivers print `SPIKE_GRID` lines. The headless runner,
//! `mdoc --spike-thumbnails` (`headless_renders/spike_grid.rs`, debug
//! builds): Core Text and Metal offscreen. Here, `MDOC_SPIKE_GRID=plain|thumbnails`
//! in a native window (a release build of this branch honours
//! `MDOC_DEV_PROFILE` and refuses to start without it): it fills an empty
//! Vault with the fixtures, shows the grid, scrolls it to the bottom and back
//! at `MDOC_SPIKE_SCROLL` px a frame (default 40), prints and exits.
use crate::{
    ui::style::{self, Theme},
    workspace::{Workspace, home},
};
use gpui::{
    Context, Entity, Global, HighlightStyle, Hsla, SharedString, StyledText,
    UniformListScrollHandle, Window, div, point, prelude::*, px, uniform_list,
};
use mdoc_pii::{
    Category,
    names::NameRef,
    saved::v3::{SavedApplied, SavedMention, SavedReview, SavedWording},
};
use mdoc_vault::{DocumentOrigin, DocumentSummary, NewDocument, NewProject, SourceKind, Vault};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Instant, SystemTime},
};

type Result<T> = std::result::Result<T, String>;

pub(crate) const DOCUMENTS: usize = 200;
/// The text a thumbnail reads: more than its lines show.
const THUMB_BYTES: usize = 1200;
const THUMB_LINES: usize = 12;
const COLUMNS: usize = 4;

/// Home shows the grid while this is set.
pub(crate) struct SpikeGrid(pub Entity<GridView>);
impl Global for SpikeGrid {}

pub(crate) struct Card {
    title: SharedString,
    kind: &'static str,
    age: SharedString,
    status: SharedString,
    dot: Option<Hsla>,
    thumb: Option<Thumb>,
}

/// The first screen of a document's text, its names' spans and colours.
struct Thumb {
    text: SharedString,
    marks: Vec<(Range<usize>, Hsla)>,
}

pub(crate) struct GridView {
    pub(crate) cards: Arc<Vec<Card>>,
    pub(crate) theme: Theme,
    pub(crate) scroll: UniformListScrollHandle,
}

impl gpui::Render for GridView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let cards = self.cards.clone();
        let theme = self.theme;
        let rows = cards.len().div_ceil(COLUMNS);
        uniform_list("spike-grid", rows, move |range, _, _| {
            range
                .map(|row| {
                    let mut line = div().w_full().flex().gap_3().px_6().pb_3();
                    for i in row * COLUMNS..((row + 1) * COLUMNS).min(cards.len()) {
                        line = line.child(card(&cards[i], theme));
                    }
                    for _ in cards.len().min((row + 1) * COLUMNS)..(row + 1) * COLUMNS {
                        line = line.child(div().flex_1().flex_basis(px(0.)));
                    }
                    line
                })
                .collect()
        })
        .track_scroll(&self.scroll)
        .size_full()
        .pt_6()
    }
}

fn card(card: &Card, theme: Theme) -> gpui::Div {
    let p = theme.pdf_style();
    div()
        .flex_1()
        .flex_basis(px(0.))
        .min_w_0()
        .flex()
        .flex_col()
        .gap_1()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(p.border)
        .text_size(px(13.))
        .children(card.thumb.as_ref().map(|thumb| {
            div()
                .h(px(THUMB_LINES as f32 * 10.))
                .mb_1()
                .overflow_hidden()
                .text_size(px(7.5))
                .line_height(px(10.))
                .line_clamp(THUMB_LINES)
                .text_color(p.header_muted)
                .child(
                    StyledText::new(thumb.text.clone()).with_highlights(thumb.marks.iter().map(
                        |(range, color)| {
                            (
                                range.clone(),
                                HighlightStyle {
                                    color: Some(*color),
                                    background_color: Some(Hsla { a: 0.14, ..*color }),
                                    ..Default::default()
                                },
                            )
                        },
                    )),
                )
        }))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(10.))
                        .text_color(p.header_muted)
                        .child(card.kind),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(card.title.clone()),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(12.))
                .text_color(p.header_muted)
                .children(
                    card.dot
                        .map(|dot| div().size(px(8.)).rounded_full().bg(dot).flex_shrink_0()),
                )
                .child(div().min_w_0().truncate().child(card.status.clone()))
                .child(div().flex_1())
                .child(div().flex_shrink_0().child(card.age.clone())),
        )
}

/// The cards for `documents`; with `thumbnails`, each document's record is
/// read for its first lines and names, in memory only.
pub(crate) fn cards(
    vault: &Vault,
    documents: &[DocumentSummary],
    thumbnails: bool,
    theme: Theme,
) -> Vec<Card> {
    let projects: BTreeMap<String, u32> = vault
        .projects()
        .into_iter()
        .map(|p| (p.id.clone(), mdoc_vault::Colour::for_id(&p.id).hue()))
        .collect();
    let now = home::now();
    documents
        .iter()
        .map(|summary| {
            let proposed = home::proposals(summary, None);
            Card {
                title: summary.title.clone().into(),
                kind: crate::workspace::sidebar::tree_ui::kind_label(summary),
                age: home::age(summary.updated, now).into(),
                status: match proposed {
                    Some(n) => format!("{n} to review"),
                    None if home::needs_review(summary, None) => "Not reviewed".into(),
                    None => "Reviewed".into(),
                }
                .into(),
                dot: (summary.project.as_ref())
                    .and_then(|id| projects.get(id))
                    .map(|hue| style::project_color(*hue, theme)),
                thumb: thumbnails
                    .then(|| vault.document(&summary.id).ok())
                    .flatten()
                    .map(|document| thumb(&document.markdown, document.review.as_ref(), theme)),
            }
        })
        .collect()
}

/// The first [`THUMB_BYTES`] of `markdown` without heading marks, and its
/// pending names in their category's colour, replaced ones in blue.
fn thumb(markdown: &str, review: Option<&SavedReview>, theme: Theme) -> Thumb {
    let mut cut = THUMB_BYTES.min(markdown.len());
    while !markdown.is_char_boundary(cut) {
        cut -= 1;
    }
    // Drop "# " at line starts; `removed` maps a source offset to the text's.
    let mut text = String::with_capacity(cut);
    let mut removed: Vec<(usize, usize)> = Vec::new();
    let mut at = 0;
    for line in markdown[..cut].split_inclusive('\n') {
        let marks = line.len() - line.trim_start_matches('#').len();
        let skip = if marks > 0 && line[marks..].starts_with(' ') {
            marks + 1
        } else {
            0
        };
        if skip > 0 {
            let before = removed.last().map_or(0, |r| r.1);
            removed.push((at + skip, before + skip));
        }
        text.push_str(&line[skip..]);
        at += line.len();
    }
    let map = |offset: usize| {
        offset
            - removed
                .iter()
                .rev()
                .find(|(from, _)| *from <= offset)
                .map_or(0, |r| r.1)
    };
    let mut marks = Vec::new();
    if let Some(review) = review {
        let category: BTreeMap<u64, Option<Category>> =
            review.wordings.iter().map(|w| (w.id, w.category)).collect();
        for mention in &review.pending {
            if mention.range.end <= cut
                && let Some(Some(category)) = category.get(&mention.wording)
            {
                marks.push((
                    map(mention.range.start)..map(mention.range.end),
                    theme.category(*category),
                ));
            }
        }
        for applied in &review.applied {
            if applied.range.end <= cut {
                marks.push((
                    map(applied.range.start)..map(applied.range.end),
                    theme.applied(),
                ));
            }
        }
    }
    marks.sort_by_key(|(range, _)| range.start);
    Thumb {
        text: text.into(),
        marks,
    }
}

// ---- Fixtures ---------------------------------------------------------------

const PEOPLE: [&str; 8] = [
    "Maya Bennett",
    "Daniel Okafor",
    "Lena Fischer",
    "Tomas Ruiz",
    "Priya Raman",
    "Owen Gallagher",
    "Sofia Marchetti",
    "Kenji Watanabe",
];
const ORGS: [&str; 5] = [
    "Northwind Traders Ltd",
    "Harbor & Pike LLP",
    "Bluefield Logistics GmbH",
    "Cedar Point Holdings",
    "Atlas Freight Co.",
];
const KINDS: [&str; 5] = [
    "Settlement Agreement",
    "Services Agreement",
    "Letter of Demand",
    "Non-Disclosure Agreement",
    "Witness Statement",
];
const CLAUSE: &str = "The Parties acknowledge that the Confidential Information disclosed \
    under this Agreement remains the property of the Disclosing Party, and that nothing \
    in this Agreement grants the Receiving Party any licence, right or interest in it, \
    except the limited right to use it for the Purpose during the Term.";

/// Document `i`: its title, kind, text and review, the same in every run.
fn fixture(i: usize) -> (String, SourceKind, String, SavedReview) {
    let kind = KINDS[i % KINDS.len()];
    let a = PEOPLE[i % PEOPLE.len()];
    let b = PEOPLE[(i * 3 + 1) % PEOPLE.len()];
    let org = ORGS[i % ORGS.len()];
    let mut text = String::new();
    let mut review = SavedReview::default();
    let mut next = 1u64;
    let mut name = |text: &mut String,
                    review: &mut SavedReview,
                    words: &str,
                    category: Category,
                    replaced: bool| {
        let start = text.len();
        if replaced {
            let alias = match category {
                Category::Person => format!("PERSON_{next}"),
                _ => format!("ORG_{next}"),
            };
            text.push_str(&alias);
            review.applied.push(SavedApplied {
                id: next,
                range: start..text.len(),
                name: NameRef {
                    name: format!("spike-{next}"),
                    wording: 0,
                },
            });
        } else {
            text.push_str(words);
            review.wordings.push(SavedWording {
                id: next,
                name: None,
                category: Some(category),
                mentions: std::iter::once(start..text.len()).collect(),
                source: None,
                keep: None,
                keep_default: false,
                priority: 0,
                detected: true,
                recognizer: None,
                mid_sentence: false,
                cues: None,
                managed: false,
                own: None,
                seed: None,
                automatic: false,
                every_mention: false,
                surname: false,
            });
            review.pending.push(SavedMention {
                id: next,
                wording: next,
                range: start..text.len(),
            });
        }
        next += 1;
    };
    // Every third document has its names replaced.
    let replaced = i.is_multiple_of(3);
    text.push_str(&format!(
        "# {kind}\n\nThis {kind} is made on {} March 2026 between ",
        1 + i % 28
    ));
    name(&mut text, &mut review, a, Category::Person, replaced);
    text.push_str(" (the \"Claimant\") and ");
    name(
        &mut text,
        &mut review,
        org,
        Category::Organization,
        replaced,
    );
    text.push_str(", represented by ");
    name(&mut text, &mut review, b, Category::Person, false);
    text.push_str(" (the \"Respondent\").\n\n");
    for clause in 1..=12 {
        text.push_str(&format!("{clause}. {CLAUSE}"));
        if clause % 4 == 0 {
            text.push_str(" Notices go to ");
            name(&mut text, &mut review, a, Category::Person, replaced);
            text.push('.');
        }
        text.push_str("\n\n");
    }
    review.next_id = next;
    let source = [SourceKind::Word, SourceKind::Pdf, SourceKind::Markdown][i % 3];
    let title = format!("{kind} {:03}", i + 1);
    (title, source, text, review)
}

pub(crate) fn fill(vault: &Vault) -> Result<()> {
    let projects: Vec<String> = ["Bennett v Northwind", "Harbor lease", "Atlas freight claim"]
        .into_iter()
        .map(|name| {
            vault
                .create_project(NewProject {
                    name: name.into(),
                    colour: None,
                    pinned: false,
                })
                .map(|p| p.id)
                .map_err(|e| e.to_string())
        })
        .collect::<Result<_>>()?;
    for i in 0..DOCUMENTS {
        let (title, source_kind, markdown, review) = fixture(i);
        let pending = review.pending.len() as u64;
        let applied = review.applied.len() as u64;
        let document = vault
            .create_document(NewDocument {
                project: (i % 4 != 3).then(|| projects[i % projects.len()].clone()),
                title,
                source_kind,
                origin: DocumentOrigin::Ordinary,
                markdown,
            })
            .map_err(|e| e.to_string())?;
        vault
            .update_document(&document.id, |d| {
                d.scanned = true;
                d.counts = Some(mdoc_vault::ReviewCounts {
                    proposed: pending,
                    replaced: applied,
                    kept: 0,
                });
                d.review = Some(review);
            })
            .map_err(|e| e.to_string())?;
    }
    vault.flush().map_err(|e| e.to_string())
}

// ---- Measuring --------------------------------------------------------------

pub(crate) fn files(dir: &Path) -> BTreeMap<PathBuf, (u64, SystemTime)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                out.insert(
                    entry.path(),
                    (
                        meta.len(),
                        meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    ),
                );
            }
        }
    }
    out
}

pub(crate) fn rss_kib() -> u64 {
    std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

pub(crate) fn stats(label: &str, mut v: Vec<f64>) {
    v.sort_by(f64::total_cmp);
    let q = |p: f64| v[((v.len() as f64 * p).ceil() as usize).clamp(1, v.len()) - 1];
    eprintln!(
        "SPIKE_GRID {label} frames={} p50_ms={:.2} p95_ms={:.2} max_ms={:.2} over_16_7={}",
        v.len(),
        q(0.5),
        q(0.95),
        v.last().copied().unwrap_or(0.),
        v.iter().filter(|ms| **ms > 16.7).count()
    );
}

// ---- Native driver ----------------------------------------------------------

struct Run {
    mode: String,
    grid: Entity<GridView>,
    profile: PathBuf,
    before: BTreeMap<PathBuf, (u64, SystemTime)>,
    rss_before: u64,
    shown: Instant,
    load_ms: f64,
    first_frame: Option<f64>,
    last: Option<Instant>,
    intervals: Vec<f64>,
    step: f32,
    down: bool,
    passes: u8,
    inactive: usize,
}

/// `MDOC_SPIKE_GRID`: once the Vault is open, fill it if empty, show the
/// grid and scroll it, frame by frame.
pub(in crate::workspace) fn native(
    w: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.load(Ordering::Relaxed) {
        return;
    }
    let Ok(mode) = std::env::var("MDOC_SPIKE_GRID") else {
        return;
    };
    let (Some(vault), Some(profile)) = (
        w.vault.vault().cloned(),
        mdoc_store::app_paths::dev_profile().map(Path::to_path_buf),
    ) else {
        return;
    };
    STARTED.store(true, Ordering::Relaxed);
    if vault.documents().is_empty() {
        let started = Instant::now();
        fill(&vault).expect("spike fixtures");
        eprintln!(
            "SPIKE_GRID fixtures documents={DOCUMENTS} ms={:.0}",
            started.elapsed().as_secs_f64() * 1000.
        );
    }
    let before = files(&profile);
    let rss_before = rss_kib();
    let theme = w.window.theme.get();
    let shown = Instant::now();
    let documents = vault.documents();
    let cards = cards(&vault, &documents, mode == "thumbnails", theme);
    let grid = cx.new(|_| GridView {
        cards: Arc::new(cards),
        theme,
        scroll: UniformListScrollHandle::new(),
    });
    let load_ms = shown.elapsed().as_secs_f64() * 1000.;
    cx.set_global(SpikeGrid(grid.clone()));
    w.show_home(window, cx);
    eprintln!("SPIKE_GRID_MARK first frame of the grid follows");
    let step = std::env::var("MDOC_SPIKE_SCROLL")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(40.);
    let run = Rc::new(RefCell::new(Run {
        mode,
        grid,
        profile,
        before,
        rss_before,
        shown,
        load_ms,
        first_frame: None,
        last: None,
        intervals: Vec::new(),
        step,
        down: true,
        passes: 0,
        inactive: 0,
    }));
    tick(run, window);
}

fn tick(run: Rc<RefCell<Run>>, window: &mut Window) {
    window.on_next_frame(move |window, cx| {
        let now = Instant::now();
        {
            let mut r = run.borrow_mut();
            let scroll = r.grid.read(cx).scroll.0.borrow().base_handle.clone();
            let max = f32::from(scroll.max_offset().y.abs());
            match r.first_frame {
                // The callback after the grid's first frame: load, draw and
                // the wait for that frame.
                None => {
                    r.first_frame = Some(now.duration_since(r.shown).as_secs_f64() * 1000.);
                    let rss = rss_kib();
                    eprintln!(
                        "SPIKE_GRID first_paint mode={} load_ms={:.1} shown_to_next_frame_ms={:.1} rss_delta_kib={}",
                        r.mode,
                        r.load_ms,
                        r.first_frame.unwrap_or(0.),
                        rss as i64 - r.rss_before as i64
                    );
                    r.last = Some(now);
                }
                Some(_) => {
                    if let Some(last) = r.last {
                        r.intervals.push(now.duration_since(last).as_secs_f64() * 1000.);
                    }
                    r.last = Some(now);
                }
            }
            if !window.is_window_active() {
                r.inactive += 1;
            }
            let y = f32::from(scroll.offset().y.abs());
            let next = if r.down { y + r.step } else { y - r.step };
            let next = if next >= max {
                r.down = false;
                r.passes += 1;
                max
            } else if next <= 0. {
                r.down = true;
                r.passes += 1;
                0.
            } else {
                next
            };
            if r.passes >= 2 {
                finish(&r);
            }
            scroll.set_offset(point(px(0.), px(-next)));
            r.grid.update(cx, |_, cx| cx.notify());
        }
        tick(run, window);
    });
}

fn finish(r: &Run) -> ! {
    let rss = rss_kib();
    let after = files(&r.profile);
    let changed = after
        .iter()
        .filter(|(path, meta)| r.before.get(*path) != Some(meta))
        .count()
        + r.before
            .keys()
            .filter(|path| !after.contains_key(*path))
            .count();
    eprintln!(
        "SPIKE_GRID native profile={} mode={} inactive_frames={} rss_delta_kib={} files_before={} files_after={} changed={changed}",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        r.mode,
        r.inactive,
        rss as i64 - r.rss_before as i64,
        r.before.len(),
        after.len(),
    );
    for (path, meta) in &after {
        if r.before.get(path) != Some(meta) {
            eprintln!("SPIKE_GRID changed {}", path.display());
        }
    }
    stats(
        &format!("native_intervals mode={} step_px={}", r.mode, r.step),
        r.intervals.clone(),
    );
    std::process::exit(0);
}
