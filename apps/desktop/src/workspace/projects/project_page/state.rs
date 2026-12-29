//! The Project page's state: its segments, where a request to show it
//! lands, and the words its rows are built from (kinds, counts,
//! dates). No GPUI.

use crate::i18n::{Language, phrase};
use crate::workspace::{home, projects::text};
use mdoc_vault::SourceKind;

/// One of the page's three views of its Project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Segment {
    Documents,
    Replies,
    Names,
    /// The Project's AI activity: only with "AI connector (preview)" on.
    Activity,
}

impl Segment {
    pub(crate) const ALL: [Segment; 4] = [
        Segment::Documents,
        Segment::Replies,
        Segment::Names,
        Segment::Activity,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Segment::Documents => text::DOCUMENTS,
            Segment::Replies => text::REPLIES,
            Segment::Names => text::NAMES,
            Segment::Activity => text::AI_ACTIVITY,
        }
    }

    pub(super) fn control(self) -> &'static str {
        match self {
            Segment::Documents => "project-segment-documents",
            Segment::Replies => "project-segment-replies",
            Segment::Names => "project-segment-names",
            Segment::Activity => "project-segment-activity",
        }
    }
}

/// Whether the list's rows at `width` points put type, status and day
/// under the title: its columns and controls take about 380, and a title
/// needs room beside them.
pub(super) fn compact_list(width: f32) -> bool {
    width < 560.
}

/// Where a request to show the page lands.
#[derive(Clone, Copy)]
pub(in crate::workspace) enum Place {
    /// Documents, focus on the title.
    Header,
    Rename,
    /// The page as it was, under its Scan settings.
    ScanSettings,
    /// The page, then the delete question.
    Delete,
}

/// A document's file family, as its row shows it.
pub(in crate::workspace) fn kind_label(kind: SourceKind) -> &'static str {
    match kind {
        SourceKind::Pdf => text::PDF,
        SourceKind::Word => text::DOC,
        SourceKind::Spreadsheet => text::XLS,
        SourceKind::Presentation => text::PPT,
        SourceKind::Ebook => text::BOOK,
        SourceKind::Image => text::IMG,
        SourceKind::Scan => text::SCAN,
        SourceKind::Markdown => text::MD,
        SourceKind::Text => text::TXT,
    }
}

/// "4 documents · 2 replies · 11 names · created 3 Nov".
pub(super) fn project_counts(
    documents: usize,
    replies: usize,
    names: usize,
    created: u64,
) -> String {
    let day = home::date_of(created, home::now());
    if Language::active() == Language::default() {
        return text::project_counts(documents, replies, names, &day);
    }
    [
        phrase("{n} documents", &[("n", &documents)]),
        phrase("{n} replies", &[("n", &replies)]),
        phrase("{n} names", &[("n", &names)]),
        phrase("Created {day}", &[("day", &day)]),
    ]
    .join(" · ")
}
