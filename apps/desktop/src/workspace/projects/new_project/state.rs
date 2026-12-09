//! New Project's state: the name a taken one becomes. No GPUI.

use crate::workspace::projects::text;
use std::collections::HashSet;

/// `name`, or "name 2", "name 3"… when a Project has it already: the
/// phones' rule (iOS and Android `unusedName`): two Projects of one name
/// could not be told apart in the Project pickers.
pub(in crate::workspace) fn unused_name(name: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(name) {
        return name.to_string();
    }
    (2..)
        .map(|n| text::numbered(name, n))
        .find(|candidate| !taken.contains(candidate))
        .unwrap_or_default()
}
