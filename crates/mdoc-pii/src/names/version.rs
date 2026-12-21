//! How often each device changed a record (docs/specs/names-commit.md, Versions).
use serde::{Deserialize, Serialize};

/// One count per device: of two copies, one whose every count is at least
/// the other's has all of its changes; else each has some the other lacks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version(Vec<(String, u64)>);

impl Version {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Changed once more by `device`.
    pub fn raise(&mut self, device: &str) {
        match self.0.iter_mut().find(|(of, _)| of == device) {
            Some((_, count)) => *count += 1,
            None => self.0.push((device.to_string(), 1)),
        }
    }
}
