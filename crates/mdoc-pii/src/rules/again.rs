//! Names whose file is lost, built again from what the documents noted.
use super::{Name, Names, Number};
use crate::Category;

impl Names {
    /// Name `number`, as a document with words of it noted it, where no name
    /// has that number. One that is there stays as it is.
    pub fn bring_back(&mut self, number: Number, label: &str, category: Category) {
        self.0.entry(number).or_insert_with(|| Name {
            label: label.to_owned(),
            category,
            into: None,
            words: Vec::new(),
        });
    }
}
