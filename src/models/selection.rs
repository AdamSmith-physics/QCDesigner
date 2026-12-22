use std::ops::RangeInclusive;

use super::circuit_document::CircuitDocument;
use crate::utils::GateId;

/// A rectangle in window pixels, given by any two opposite corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl PixelRect {
    /// The rectangle with corners `a` and `b` (each `(x, y)`), in either order.
    pub fn from_corners(a: (f32, f32), b: (f32, f32)) -> Self {
        Self { left: a.0.min(b.0), top: a.1.min(b.1), right: a.0.max(b.0), bottom: a.1.max(b.1) }
    }
}

/// Inclusive row and column ranges of grid cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellRange {
    pub rows: RangeInclusive<usize>,
    pub columns: RangeInclusive<usize>,
}

/// Where the grid's cells were drawn in window pixels: each column's horizontal
/// extent, the top of row 0, the distance between row tops and a cell's height.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GridGeometry {
    pub columns: Vec<(f32, f32)>,
    pub top: f32,
    pub pitch: f32,
    pub cell: f32,
}

impl GridGeometry {
    /// The cells `rect` touches, or `None` when it lies wholly in the gaps or outside the grid.
    pub fn cells_touched(&self, rows: usize, rect: PixelRect) -> Option<CellRange> {
        let touched_rows = (0..rows).filter(|&row| {
            let top = self.top + row as f32 * self.pitch;
            rect.top <= top + self.cell && rect.bottom >= top
        });
        let touched_columns = self
            .columns
            .iter()
            .enumerate()
            .filter(|&(_, &(left, right))| rect.left <= right && rect.right >= left)
            .map(|(column, _)| column);
        let (first_row, last_row) = extremes(touched_rows)?;
        let (first_column, last_column) = extremes(touched_columns)?;
        Some(CellRange { rows: first_row..=last_row, columns: first_column..=last_column })
    }
}

fn extremes(mut indices: impl Iterator<Item = usize>) -> Option<(usize, usize)> {
    let first = indices.next()?;
    Some(indices.fold((first, first), |(low, high), index| (low.min(index), high.max(index))))
}

/// The gates lying wholly inside `range`: every cell a gate occupies, including
/// the wires its connector crosses, is in the range. A CNOT is one gate however
/// many wires it spans.
pub fn gates_within(document: &CircuitDocument, range: &CellRange) -> Vec<GateId> {
    document
        .gates()
        .filter(|gate| range.columns.contains(&gate.column()))
        .filter(|gate| {
            let span = document.gate_span(gate);
            range.rows.contains(span.start()) && range.rows.contains(span.end())
        })
        .map(|gate| gate.id())
        .collect()
}

/// The gates selected by a marquee covering `rect`.
pub fn marquee_selection(document: &CircuitDocument, geometry: &GridGeometry, rect: PixelRect) -> Vec<GateId> {
    let mut ids = geometry
        .cells_touched(document.rows(), rect)
        .map(|range| gates_within(document, &range))
        .unwrap_or_default();
    ids.extend(lines_within(document, geometry, rect));
    ids
}

/// The barriers and slices inside `rect`: the line's x lies in it and it touches
/// every row the line covers.
fn lines_within(document: &CircuitDocument, geometry: &GridGeometry, rect: PixelRect) -> Vec<GateId> {
    let columns = &geometry.columns;
    // Beyond the outer columns, half of a typical gap away.
    let outer = (geometry.pitch - geometry.cell) / 2.0;
    let x_of = |boundary: usize| match (boundary.checked_sub(1).and_then(|b| columns.get(b)), columns.get(boundary)) {
        (Some(left), Some(right)) => Some((left.1 + right.0) / 2.0),
        (Some(left), None) => Some(left.1 + outer),
        (None, Some(right)) => Some(right.0 - outer),
        (None, None) => None,
    };
    let touched = |row: usize| {
        let top = geometry.top + row as f32 * geometry.pitch;
        rect.top <= top + geometry.cell && rect.bottom >= top
    };
    document
        .lines()
        .filter(|line| x_of(line.boundary()).is_some_and(|x| rect.left <= x && x <= rect.right))
        .filter(|line| line.wires(document.rows()).all(touched))
        .map(|line| line.id())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::lock_ids;
    use crate::utils::GateType;

    /// 3 columns of 40 px with 10 px gaps starting at x = 100; rows 40 px tall every 50 px from y = 20.
    fn geometry() -> GridGeometry {
        GridGeometry {
            columns: vec![(100.0, 140.0), (150.0, 190.0), (200.0, 240.0)],
            top: 20.0,
            pitch: 50.0,
            cell: 40.0,
        }
    }

    fn rect(left: f32, top: f32, right: f32, bottom: f32) -> PixelRect {
        PixelRect::from_corners((right, bottom), (left, top))
    }

    #[test]
    fn corners_may_be_given_in_any_order() {
        assert_eq!(
            PixelRect::from_corners((5.0, 9.0), (1.0, 2.0)),
            PixelRect { left: 1.0, top: 2.0, right: 5.0, bottom: 9.0 }
        );
    }

    #[test]
    fn rectangle_touches_the_cells_it_overlaps() {
        let geometry = geometry();
        let range = geometry.cells_touched(3, rect(120.0, 30.0, 160.0, 80.0)).unwrap();
        assert_eq!((range.rows, range.columns), (0..=1, 0..=1));
        // A rectangle within one cell touches just it.
        let range = geometry.cells_touched(3, rect(205.0, 125.0, 210.0, 130.0)).unwrap();
        assert_eq!((range.rows, range.columns), (2..=2, 2..=2));
    }

    #[test]
    fn rectangle_in_gaps_or_outside_touches_nothing() {
        let geometry = geometry();
        // Between columns 0 and 1, and between rows 0 and 1.
        assert!(geometry.cells_touched(3, rect(142.0, 62.0, 148.0, 68.0)).is_none());
        assert!(geometry.cells_touched(3, rect(0.0, 0.0, 50.0, 500.0)).is_none());
        assert!(geometry.cells_touched(3, rect(100.0, 400.0, 240.0, 500.0)).is_none());
        assert!(geometry.cells_touched(0, rect(100.0, 20.0, 240.0, 500.0)).is_none());
    }

    #[test]
    fn a_marquee_selects_gates_wholly_inside_including_a_cnot_as_one() {
        let _guard = lock_ids();
        let geometry = geometry();
        let mut doc = CircuitDocument::new(3, 3).unwrap();
        let h = doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let cnot = doc.place(GateType::CNOT, 1, vec![1, 2], "").unwrap();
        let far = doc.place(GateType::SingleQubit, 2, vec![0], "U").unwrap();
        let everything = marquee_selection(&doc, &geometry, rect(0.0, 0.0, 500.0, 500.0));
        assert_eq!(everything.len(), 3);
        // Covering both rows of the CNOT in column 1 (and the first column's H).
        let mut ids = marquee_selection(&doc, &geometry, rect(120.0, 70.0, 170.0, 130.0));
        ids.sort_by_key(|id| format!("{id:?}"));
        assert_eq!(ids, vec![cnot]);
        // Covering only one of its rows leaves it out.
        assert!(marquee_selection(&doc, &geometry, rect(150.0, 70.0, 190.0, 110.0)).is_empty());
        let first_two = marquee_selection(&doc, &geometry, rect(100.0, 20.0, 190.0, 60.0));
        assert_eq!(first_two, vec![h]);
        assert!(!first_two.contains(&far));
    }

    #[test]
    fn gates_within_counts_a_routed_measurements_whole_span() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 3).unwrap();
        doc.set_wire_classical(2, true);
        let meter = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        doc.set_result_wire(meter, Some(2)).unwrap();
        let top_only = CellRange { rows: 0..=1, columns: 0..=0 };
        assert!(gates_within(&doc, &top_only).is_empty());
        let all = CellRange { rows: 0..=2, columns: 0..=0 };
        assert_eq!(gates_within(&doc, &all), vec![meter]);
    }
}
