//! Frame-local lookup for repeated search geometry on a long shaped line.
//! GPUI's position_for_index scans glyphs and wrap boundaries for every call.
//! Build once and binary-search; unusual/nonmonotone glyph orders keep GPUI's
//! original path (including editor-owned bidi positioning).
use gpui::{Pixels, Point, WrappedLine, point};

pub(crate) struct SearchLinePositions {
    glyphs: Vec<(usize, Pixels)>,
    ends: Vec<usize>,
    width: Pixels,
    len: usize,
}

impl SearchLinePositions {
    pub fn new(line: &WrappedLine) -> Option<Self> {
        let glyphs: Vec<_> = line
            .unwrapped_layout
            .runs
            .iter()
            .flat_map(|run| {
                run.glyphs
                    .iter()
                    .map(|glyph| (glyph.index, glyph.position.x))
            })
            .collect();
        if !glyphs.windows(2).all(|pair| pair[0].0 <= pair[1].0) {
            return None;
        }
        let ends: Vec<_> = line
            .wrap_boundaries
            .iter()
            .map(|boundary| {
                line.unwrapped_layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix].index
            })
            .chain([line.len()])
            .collect();
        if !ends.is_sorted() {
            return None;
        }
        Some(Self {
            glyphs,
            ends,
            width: line.unwrapped_layout.width,
            len: line.len(),
        })
    }

    fn x(&self, index: usize) -> Pixels {
        self.glyphs
            .get(self.glyphs.partition_point(|glyph| glyph.0 < index))
            .map_or(self.width, |glyph| glyph.1)
    }

    pub(crate) fn position(&self, index: usize, height: Pixels) -> Option<Point<Pixels>> {
        if index > self.len {
            return None;
        }
        // An offset exactly on a wrap boundary belongs to the preceding row,
        // matching GPUI (not an arbitrary binary_search duplicate).
        let row = self.ends.partition_point(|&end| end < index);
        let start = if row == 0 { 0 } else { self.ends[row - 1] };
        Some(point(self.x(index) - self.x(start), height * row))
    }
}

/// Retain only visible long-line indices. Actual shape identity and wrap geometry
/// invalidate the cache, including caret reveal, fonts, bidi and viewport width.
pub(crate) struct CachedLinePositions {
    layout: std::sync::Arc<gpui::LineLayout>,
    boundaries: Vec<gpui::WrapBoundary>,
    width: Option<Pixels>,
    positions: Option<std::rc::Rc<SearchLinePositions>>,
}
impl CachedLinePositions {
    pub(crate) fn get(
        cache: &mut std::collections::HashMap<usize, Self>,
        row: usize,
        line: &WrappedLine,
    ) -> Option<std::rc::Rc<SearchLinePositions>> {
        let fresh = cache.get(&row).is_some_and(|c| {
            std::sync::Arc::ptr_eq(&c.layout, &line.unwrapped_layout)
                && c.width == line.wrap_width
                && c.boundaries.as_slice() == line.wrap_boundaries.as_slice()
        });
        if !fresh {
            cache.insert(
                row,
                Self {
                    layout: line.unwrapped_layout.clone(),
                    boundaries: line.wrap_boundaries.to_vec(),
                    width: line.wrap_width,
                    positions: SearchLinePositions::new(line).map(std::rc::Rc::new),
                },
            );
        }
        cache[&row].positions.clone()
    }
}
