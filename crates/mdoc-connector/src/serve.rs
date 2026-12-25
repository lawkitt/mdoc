//! The connector over the pipe: one wire request
//! from the `mdoc-mcp` shim, answered through [`Connector`] alone, so
//! every read and delivery is the service's, checked and recorded as it
//! is. The answer holds what the service handed out (checked text,
//! labels, headings, counts, ids) and refusals by code: no error's words,
//! so a Vault message never reaches an AI app.
use crate::{Connector, ConnectorError, Delivery, DeliveryKind, Read, Refused, State};
use mdoc_mcp::wire::{
    self, Answer, Call, Done, Heading, Kind, Listed, PartRow, Refusal, Request, Why,
};

/// Answer one request line: the answer line.
pub fn answer_line(connector: &Connector, line: &[u8]) -> Vec<u8> {
    let answer = match serde_json::from_slice::<Request>(line) {
        Ok(request) if request.v == wire::VERSION => answer(connector, request),
        Ok(_) => Answer::Refused(Refusal::Version),
        Err(_) => Answer::Refused(Refusal::BadRequest),
    };
    serde_json::to_vec(&answer).expect("answers serialize")
}

/// Answer one request.
pub fn answer(connector: &Connector, request: Request) -> Answer {
    let app = request.app;
    let done = match request.call {
        Call::ListDocuments => connector.list_documents(&app).map(|rows| Done::Documents {
            documents: rows
                .into_iter()
                .map(|row| Listed {
                    doc_id: row.doc_id,
                    label: row.label,
                    chars: row.size.chars,
                    words: row.size.words,
                    needs_review: match row.state {
                        State::Ready => None,
                        State::NeedsReview(why) => Some(why_not(why)),
                    },
                })
                .collect(),
        }),
        Call::GetDocument { doc_id, part } => connector.get_document(&app, &doc_id, part).map(read),
        Call::Deliver {
            kind,
            title,
            read,
            markdown,
        } => {
            let kind = match kind {
                Kind::Reply => DeliveryKind::Reply,
                Kind::Document => DeliveryKind::Document,
            };
            let delivery = Delivery {
                kind,
                title,
                read,
                markdown,
            };
            connector
                .deliver(&app, delivery)
                .map(|delivered| Done::Delivered {
                    reply: delivered.reply,
                    document: delivered.document,
                    restored: delivered.restored,
                    unresolved: delivered.unresolved,
                })
        }
    };
    match done {
        Ok(done) => Answer::Ok(done),
        Err(error) => Answer::Refused(refusal(&error)),
    }
}

fn read(read: Read) -> Done {
    match read {
        Read::Text { doc_id, text } => Done::Text { doc_id, text },
        Read::Outline {
            doc_id,
            note,
            size,
            parts,
        } => Done::Outline {
            doc_id,
            note,
            chars: size.chars,
            words: size.words,
            parts: (parts.into_iter())
                .map(|part| PartRow {
                    part: part.part,
                    chars: part.chars,
                    headings: (part.headings.into_iter())
                        .map(|heading| Heading {
                            level: heading.level,
                            text: heading.text,
                        })
                        .collect(),
                })
                .collect(),
        },
        Read::Part {
            doc_id,
            part,
            of,
            text,
        } => Done::Part {
            doc_id,
            part,
            of,
            text,
        },
        Read::NeedsReview { doc_id, label, why } => Done::NeedsReview {
            doc_id,
            label,
            why: why_not(why),
        },
    }
}

fn why_not(why: Refused) -> Why {
    match why {
        Refused::Undecided | Refused::Kept => Why::NamesNotReplaced,
        Refused::LabelSaysName(_) => Why::AliasIsAName,
        Refused::NameLost => Why::NameLost,
        _ => Why::NotReviewed,
    }
}

fn refusal(error: &ConnectorError) -> Refusal {
    match error {
        ConnectorError::NothingShared => Refusal::NothingShared,
        ConnectorError::NotShared => Refusal::NotShared,
        ConnectorError::NoSuchPart { of } => Refusal::NoSuchPart { of: *of },
        ConnectorError::ShareChanged => Refusal::ShareChanged,
        ConnectorError::NotRead => Refusal::NotRead,
        ConnectorError::TitleNeeded => Refusal::TitleNeeded,
        ConnectorError::Empty => Refusal::Empty,
        ConnectorError::Vault(error) => {
            // Kept in mdoc: a Vault message is not for an AI app.
            eprintln!("mdoc: the AI connector's call failed: {error}");
            Refusal::Unavailable
        }
    }
}
