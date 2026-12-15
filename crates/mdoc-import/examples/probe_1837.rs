use mdoc_import::{
    docx_preview::{RenderOptions, render_in_process},
    import::Source,
};
use std::sync::{Arc, atomic::AtomicBool};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let s = Source::read(std::path::Path::new(&a[1])).unwrap();
    let p = render_in_process(
        &s,
        Arc::new(AtomicBool::new(false)),
        |_| Ok(Vec::new()),
        RenderOptions::default(),
        None,
    )
    .unwrap();
    std::fs::write(&a[2], p.pdf.as_ref()).unwrap();
}
