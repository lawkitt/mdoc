//! The bindings of the core's file-name rule (`mdoc_session::file_names`).
/// The file stem the core gives a document titled `title` (`file_stem`), so
/// the apps name the files they keep, such as a received file, by the same
/// rule.
#[uniffi::export]
pub fn file_name_stem(title: String) -> String {
    mdoc_session::file_name_stem(title)
}
