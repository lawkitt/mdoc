//! The bindings of the core's file-name rule (`mdoc_session::file_names`).
#[uniffi::export]
pub fn file_name_stem(title: String) -> String {
    mdoc_session::file_name_stem(title)
}
