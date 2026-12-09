//! Comments a source document carries, as the forks extract them: AnyDoc reads
//! them from DOCX, ODT and RTF, and pdf-inspector reports a PDF's annotations
//! that carry text. mdoc keeps no comment parser of its own. Comments never
//! enter the Markdown; the left-out line counts them and the Source rail's
//! cards show them, both from the same extraction.

/// One comment, as AnyDoc reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Comment {
    /// Unique in its document: DOCX `w:id`, the render copy's anchors carry
    /// it too.
    pub id: String,
    /// Empty when the document names no one.
    pub author: String,
    /// As written (DOCX and ODT usually ISO 8601); empty when absent.
    pub date: String,
    /// Plain text: paragraphs joined by `\n`, tabs as `\t`.
    pub text: String,
    /// The commented passage's text; a point comment's paragraph.
    pub anchor_text: String,
    /// The `id` of the comment this one replies to, in the same list.
    pub parent: Option<String>,
    /// Marked resolved (done) in the document.
    pub resolved: bool,
}

impl From<anydoc::model::Comment> for Comment {
    fn from(comment: anydoc::model::Comment) -> Self {
        let anydoc::model::Comment {
            id,
            author,
            date,
            text,
            anchor_text,
            parent_id,
            resolved,
            ..
        } = comment;
        Self {
            id,
            author,
            date,
            text,
            anchor_text,
            parent: parent_id,
            resolved,
        }
    }
}

impl Comment {
    /// The `index`th of a PDF's annotations, as pdf-inspector lists them: its
    /// id is that index, so a reply's `in_reply_to` names its parent; the
    /// passage is the marked text, and the date reads as ISO 8601.
    pub fn from_pdf(index: usize, annotation: &pdf_inspector::PdfAnnotation) -> Self {
        Self {
            id: index.to_string(),
            author: annotation.author.clone().unwrap_or_default(),
            date: annotation
                .date
                .as_deref()
                .map(|date| pdf_date(date).unwrap_or_else(|| date.to_owned()))
                .unwrap_or_default(),
            text: annotation.text.trim_end().to_owned(),
            anchor_text: annotation.marked_text.clone().unwrap_or_default(),
            parent: annotation.in_reply_to.map(|parent| parent.to_string()),
            resolved: annotation.resolved,
        }
    }
}

/// A PDF date (`D:YYYYMMDDHHmmSSOHH'mm'`, everything after the year
/// optional) as ISO 8601; `None` when it is not one.
fn pdf_date(date: &str) -> Option<String> {
    let date = date.strip_prefix("D:").unwrap_or(date);
    // The year, then month, day, hour, minute and second, each optional in
    // turn and two digits.
    let digits = date.bytes().take_while(u8::is_ascii_digit).count();
    if !(4..=14).contains(&digits) || digits % 2 != 0 {
        return None;
    }
    let part = |at: usize, default: &'static str| {
        if at < digits {
            &date[at..at + 2]
        } else {
            default
        }
    };
    let zone = match &date[digits..] {
        z if z.starts_with('Z') => "Z".to_owned(),
        z if z.starts_with(['+', '-']) => {
            let offset: String = z[1..].chars().filter(char::is_ascii_digit).collect();
            match offset.get(..2) {
                Some(hours) => format!("{}{hours}:{}", &z[..1], offset.get(2..4).unwrap_or("00")),
                None => String::new(),
            }
        }
        _ => String::new(),
    };
    Some(format!(
        "{}-{}-{}T{}:{}:{}{zone}",
        &date[..4],
        part(4, "01"),
        part(6, "01"),
        part(8, "00"),
        part(10, "00"),
        part(12, "00"),
    ))
}
