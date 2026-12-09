//! Web addresses by their shape: a scheme, `www.` or a bare
//! domain in one of the rule pack's zones, minus its public and legal
//! domains. Read on the source itself, not the view: an address is written
//! as it is, and the view reads a link target's "_" as a space.
use crate::rules;
use mdoc_pii::{Category, Detection, Recognizer, web};
use regex::Regex;
use std::{ops::Range, sync::OnceLock};

/// A web address is rule evidence that wins over any other inside it.
const URL_SCORE: f32 = 1.0;

fn candidates() -> &'static Regex {
    static CANDIDATES: OnceLock<Regex> = OnceLock::new();
    CANDIDATES.get_or_init(|| {
        Regex::new(
            r#"(?i)(?:(?:https?|ftp)://|www\.)[^\s<>"'«»“”‘’|`]+|[\p{L}\p{N}][\p{L}\p{N}_-]*(?:\.[\p{L}\p{N}][\p{L}\p{N}_-]*)+(?::\d{1,5})?(?:[/?#][^\s<>"'«»“”‘’|`]*)?"#,
        )
        .expect("web address pattern")
    })
}

/// Identifying web addresses in `source`: every address but public and
/// legal sites'.
pub(crate) fn scan(source: &str) -> Vec<Detection> {
    find(source)
        .into_iter()
        .filter(|(_, host)| !rules::pack().public_host(host))
        .map(|(range, _)| Detection {
            range,
            category: Category::Url,
            score: URL_SCORE,
            recognizer: Recognizer::Url,
        })
        .collect()
}

/// Whether `text` is one web address and nothing else, public or not: a
/// manual selection's guess.
pub(crate) fn whole(text: &str) -> bool {
    let trimmed = text.trim();
    let lead = text.len() - text.trim_start().len();
    find(text)
        .first()
        .is_some_and(|(range, _)| *range == (lead..lead + trimmed.len()))
}

/// Every web address in `source` with its host, in order. Candidates come
/// from the pattern; where each starts and ends is [`web`]'s, which
/// discovery shares.
fn find(source: &str) -> Vec<(Range<usize>, String)> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(m) = candidates().find_at(source, at) {
        let start = m.start();
        let first = m.as_str().chars().next().map_or(1, char::len_utf8);
        // An address may end before its match does (at a Markdown link's
        // "]"), so the next search starts where the address ends.
        let end = web::end(source, start);
        let glued = web::glued_before(source, start);
        at = if glued {
            m.end()
        } else {
            end.max(start + first)
        };
        let address = &source[start..end];
        let scheme = web::scheme_len(address);
        let explicit = web::explicit(address);
        let rest = &address[scheme..];
        let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
        // A user's name and password before the host belong to the address.
        let host_port = if explicit {
            authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host)
        } else {
            authority
        };
        let host = host_port
            .rsplit_once(':')
            .filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit()))
            .map_or(host_port, |(host, _)| host);
        let www = scheme == 0 && explicit;
        if glued
            || host.is_empty()
            || (www && !host.contains('.'))
            || (!explicit && !bare_domain(source, start, end, host, authority))
        {
            continue;
        }
        found.push((start..end, host.to_owned()));
    }
    found
}

/// Whether a bare domain is written as an address: a known zone, a letter
/// in its name, its whole host and no email around it ("alice.morgan" of
/// "alice.morgan@…" is not one).
fn bare_domain(source: &str, start: usize, end: usize, host: &str, authority: &str) -> bool {
    // Only a port may follow the host ("site.invalid:8080").
    let port_ok = authority.strip_prefix(host).is_some_and(|port| {
        port.is_empty()
            || port.strip_prefix(':').is_some_and(|digits| {
                !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
            })
    });
    if !port_ok || source[end..].starts_with('@') {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    let (Some(zone), Some(name)) = (labels.last(), labels.iter().rev().nth(1)) else {
        return false;
    };
    // A zone is written in lower case, or the whole host in capitals
    // ("FORMY.SVOD.INVALID"): "here.It was" and "Contract.No 5" are words
    // with a missing space, as OCR leaves them.
    let cased = *zone == zone.to_lowercase() || host == host.to_uppercase();
    // Before a two-letter zone the name has three letters or more ("ГК.РФ"
    // is a law's abbreviation), unless a path follows ("t.invalid/…").
    let path = end > start + host.len();
    // A host in capitals before a two-letter zone, with a digit in its name
    // and no path, is a document's code ("STD009X.UK", a form; issue #486);
    // "STUDIO7.INVALID" and "STUDIO7.UK/share/…" stay addresses.
    let code = *zone != zone.to_lowercase()
        && zone.chars().count() <= 2
        && name.chars().any(char::is_numeric)
        && !path;
    let letters = name.chars().filter(|c| c.is_alphabetic()).count();
    let long_enough = if zone.chars().count() <= 2 {
        letters >= 3 || path
    } else {
        name.chars().count() >= 2 || path
    };
    rules::pack().web_zone(zone)
        && zone.chars().all(char::is_alphabetic)
        && cased
        && !code
        && long_enough
        && letters > 0
}
