//! The ids the apps hold a review's identities by: each identity's name id,
//! the one its owner's table has. An identity whose name could not be
//! written has none, and goes by a session key made from its number in the
//! review; so does a second identity of one name, should a review ever have
//! two. A session key means nothing outside the review that gave it, which
//! takes no other, and no name id reads like one, so the Vault refuses it
//! as a name ([`is_session_key`]).
use mdoc_pii::{Review, names::NameId};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};

const SESSION_KEY: &str = "session-";

/// Whether `id` is a session key: a name id is 32 hex digits.
pub(crate) fn is_session_key(id: &str) -> bool {
    id.starts_with(SESSION_KEY)
}

/// The identities a review gave a session key for, each its key's for as
/// long as the review has it: an app may hold one from before a change.
#[derive(Default)]
pub(crate) struct SessionKeys(RefCell<HashSet<u64>>);

/// A review's identities by the ids the apps hold: one id each, an
/// identity's session key until its name is written.
pub(crate) struct NameIds<'a> {
    names: HashMap<u64, NameId>,
    identities: HashMap<NameId, u64>,
    given: &'a SessionKeys,
}

impl<'a> NameIds<'a> {
    pub fn of(review: &Review, given: &'a SessionKeys) -> Self {
        let names = review.name_ids();
        let identities = (names.iter()).map(|(id, name)| (name.clone(), *id));
        Self {
            identities: identities.collect(),
            names,
            given,
        }
    }

    /// The id the apps hold identity `identity` by.
    pub fn id(&self, identity: u64) -> String {
        (self.names.get(&identity).cloned()).unwrap_or_else(|| {
            self.given.0.borrow_mut().insert(identity);
            format!("{SESSION_KEY}{identity}")
        })
    }

    /// The identity an app holds by `id`: none for a session key this
    /// review did not give.
    pub fn identity(&self, id: &str) -> Option<u64> {
        match id.strip_prefix(SESSION_KEY) {
            Some(number) => (number.parse().ok()).filter(|id| self.given.0.borrow().contains(id)),
            None => self.identities.get(id).copied(),
        }
    }
}
