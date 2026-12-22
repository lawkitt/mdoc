//! The ids the apps hold a review's identities by: each identity's name id,
//! the one its owner's table has. An identity whose name could not be
//! written has none, and goes by a session key made from its number in the
//! review; so does a second identity of one name, should a review ever have
//! two. A session key means nothing outside its session, and no name id
//! reads like one, so the Vault refuses it as a name ([`is_session_key`]).
use mdoc_pii::{Review, names::NameId};
use std::collections::HashMap;

const SESSION_KEY: &str = "session-";

/// Whether `id` is a session key: a name id is 32 hex digits.
pub(crate) fn is_session_key(id: &str) -> bool {
    id.starts_with(SESSION_KEY)
}

/// A review's identities by the ids the apps hold: one id each, the same
/// for as long as the review has the identity.
pub(crate) struct NameIds {
    names: HashMap<u64, NameId>,
    identities: HashMap<NameId, u64>,
}

impl NameIds {
    pub fn of(review: &Review) -> Self {
        let names = review.name_ids();
        let identities = (names.iter()).map(|(id, name)| (name.clone(), *id));
        Self {
            identities: identities.collect(),
            names,
        }
    }

    /// The id the apps hold identity `identity` by.
    pub fn id(&self, identity: u64) -> String {
        (self.names.get(&identity).cloned()).unwrap_or_else(|| format!("{SESSION_KEY}{identity}"))
    }

    /// The identity an app holds by `id`.
    pub fn identity(&self, id: &str) -> Option<u64> {
        match id.strip_prefix(SESSION_KEY) {
            Some(number) => number.parse().ok(),
            None => self.identities.get(id).copied(),
        }
    }
}
