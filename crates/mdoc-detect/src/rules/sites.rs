//! Web addresses' zones and public sites, read apart from the rest of the
//! pack: a scan with no name finder runs in UI code on a phone, where
//! compiling all of the pack's patterns would hold up the window for seconds.
use super::{FILES, load::File};
use std::{collections::HashSet, sync::LazyLock};

/// The pack's `url` entries. `Pack::load` checks them.
#[derive(Default)]
pub(super) struct Sites {
    /// Top-level domains a bare domain may end with, lowercase.
    pub(super) zones: HashSet<String>,
    /// Domains never proposed as web addresses, lowercase, with their
    /// subdomains.
    pub(super) public: HashSet<String>,
}

static SITES: LazyLock<Sites> = LazyLock::new(|| {
    let mut sites = Sites::default();
    for (_, source) in &FILES {
        let file: File = toml::from_str(source).expect("rule pack");
        file.add_sites(&mut sites);
    }
    sites
});

/// Whether a bare domain may end with top-level domain `zone`.
pub(crate) fn web_zone(zone: &str) -> bool {
    SITES.zones.contains(&zone.to_lowercase())
}

/// Whether `host` is a public or legal site's, or a subdomain of one:
/// "kad.arbitr.ru", "www.legislation.gov.uk".
pub(crate) fn public_host(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_lowercase();
    let mut rest = host.as_str();
    loop {
        if SITES.public.contains(rest) {
            return true;
        }
        match rest.split_once('.') {
            Some((_, parent)) => rest = parent,
            None => return false,
        }
    }
}
