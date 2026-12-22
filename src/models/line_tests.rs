use super::*;
use crate::models::{Clipboard, GridGeometry, PasteError, PixelRect, marquee_selection, test_support::lock_ids};
use crate::models::editor_state::EditorState;
use crate::utils::{Coordinate, GateType};

fn barrier(first: usize, last: usize) -> LineKind {
    LineKind::Barrier { first, last }
}

fn slice(title: &str) -> LineKind {
    LineKind::Slice { title: title.into(), latex: false }
}

/// Lines as `(boundary, first wire, last wire, is barrier)`, in order.
fn summary(document: &CircuitDocument) -> Vec<(usize, usize, usize, bool)> {
    let mut lines: Vec<_> = document
        .lines()
        .map(|line| {
            let wires = line.wires(document.rows());
            (line.boundary(), *wires.start(), *wires.end(), line.is_barrier())
        })
        .collect();
    lines.sort();
    lines
}

#[test]
fn a_boundary_holds_at_most_one_line_per_wire() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(4, 3).unwrap();
    let top = document.add_line(1, barrier(0, 1)).unwrap();
    document.add_line(1, barrier(2, 3)).unwrap();
    for kind in [barrier(1, 2), barrier(0, 0), slice("s")] {
        assert_eq!(document.add_line(1, kind), Err(LineError::Clash));
    }
    let other = document.add_line(2, slice("s")).unwrap();
    assert_eq!(document.add_line(2, barrier(3, 3)), Err(LineError::Clash));
    // Moving or widening onto another line is refused and changes nothing.
    let before = document.clone();
    assert_eq!(document.set_line(top, 2, barrier(0, 1)), Err(LineError::Clash));
    assert_eq!(document.set_line(top, 1, barrier(0, 2)), Err(LineError::Clash));
    assert_eq!(document, before);
    // A line never clashes with itself.
    document.set_line(other, 2, slice("t")).unwrap();
    assert_eq!(document.set_line(top, 0, barrier(2, 1)), Err(LineError::OutsideGrid));
    assert_eq!(document.set_line(top, 0, barrier(0, 4)), Err(LineError::OutsideGrid));
    assert_eq!(document.set_line(GateId::next(), 0, slice("")), Err(LineError::UnknownLine));
}

#[test]
fn titles_are_one_bounded_line() {
    assert_eq!(clean_title("  a\nb\tc  "), "a b c");
    assert_eq!(clean_title(&"x".repeat(MAX_TITLE_CHARS + 5)).len(), MAX_TITLE_CHARS);
    let mut document = CircuitDocument::new(1, 1).unwrap();
    let id = document.add_line(0, slice(" one\r\ntwo ")).unwrap();
    assert_eq!(document.line(id).unwrap().title(), "one  two");
}

#[test]
fn column_fitting_keeps_every_line() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(2, 3).unwrap();
    // Beyond the last column, which widens the grid to reach it.
    let id = document.add_line(9, slice("end")).unwrap();
    assert_eq!(document.columns(), 9);
    document.fit_columns();
    assert_eq!(document.columns(), 9 + CircuitDocument::MIN_FREE_COLUMNS);
    document.remove_line(id);
    document.fit_columns();
    assert_eq!(document.columns(), CircuitDocument::DEFAULT_COLUMNS);
}

#[test]
fn changing_the_wires_extends_full_barriers_and_trims_others() {
    let mut document = CircuitDocument::new(4, 3).unwrap();
    document.add_line(0, barrier(0, 3)).unwrap();
    document.add_line(1, barrier(1, 3)).unwrap();
    document.add_line(2, slice("")).unwrap();
    document.add_line(3, barrier(0, 1)).unwrap();
    assert!(document.set_rows(6));
    assert_eq!(summary(&document), [(0, 0, 5, true), (1, 1, 3, true), (2, 0, 5, false), (3, 0, 1, true)]);
    assert!(document.set_rows(3));
    assert_eq!(summary(&document), [(0, 0, 2, true), (1, 1, 2, true), (2, 0, 2, false), (3, 0, 1, true)]);
    // The barrier on wires 1 to 2 would disappear, so wire 1 stays.
    let before = document.clone();
    assert!(!document.set_rows(1));
    assert_eq!(document, before);
}

#[test]
fn lines_are_selected_removed_and_marqueed_with_gates() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(3, 4).unwrap();
    let h = document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
    let full = document.add_line(1, barrier(0, 2)).unwrap();
    let low = document.add_line(3, barrier(2, 2)).unwrap();
    let mut editor = EditorState::default();
    editor.select_all(&document);
    assert_eq!(editor.selection().len(), 3);

    // Columns 0 to 3, 40 wide with a 12 gap where the lines are.
    let geometry = GridGeometry { columns: vec![(8.0, 48.0), (60.0, 100.0), (108.0, 148.0), (160.0, 200.0)], top: 0.0, pitch: 48.0, cell: 40.0 };
    let chosen = |left, top, right, bottom| marquee_selection(&document, &geometry, PixelRect { left, top, right, bottom });
    // Over the first column and the gap after it, but only wires 0 and 1.
    assert_eq!(chosen(0.0, 0.0, 58.0, 90.0), [h]);
    assert_eq!(chosen(0.0, 0.0, 58.0, 130.0), [h, full]);
    assert_eq!(chosen(150.0, 100.0, 158.0, 130.0), [low]);

    assert_eq!(document.remove_many(&[h, full, low]), Ok(3));
    editor.reconcile(&document);
    assert!(editor.selection().is_empty());
}

#[test]
fn copied_blocks_keep_lines_and_gates_together() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(3, 6).unwrap();
    let h = document.place(GateType::SingleQubit, 0, vec![1], "H").unwrap();
    let after = document.add_line(1, barrier(1, 2)).unwrap();
    let title = document.add_line(0, slice("start")).unwrap();
    let clipboard = Clipboard::capture(&document, &[h, after, title]).unwrap();
    assert_eq!((clipboard.len(), clipboard.rows(), clipboard.origin_row(), clipboard.columns()), (3, 2, 1, 1));
    let pasted = clipboard.paste(&document, Coordinate { row: 0, column: 3 }).unwrap();
    assert_eq!(pasted.ids.len(), 3);
    assert_eq!(summary(&pasted.document), [(0, 0, 2, false), (1, 1, 2, true), (3, 0, 2, false), (4, 0, 1, true)]);
    // A line on the same boundary refuses the whole paste.
    assert_eq!(clipboard.paste(&document, Coordinate { row: 0, column: 0 }).unwrap_err(), PasteError::LineClash);
    // Rows the block needs.
    assert!(matches!(clipboard.paste(&document, Coordinate { row: 2, column: 3 }).unwrap_err(), PasteError::DoesNotFit { .. }));
}

#[test]
fn lines_pasted_alone_go_after_the_target_column() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(2, 3).unwrap();
    let full = document.add_line(1, barrier(0, 1)).unwrap();
    let mut wider = CircuitDocument::new(4, 6).unwrap();
    let clipboard = Clipboard::capture(&document, &[full]).unwrap();
    assert!(clipboard.only_lines());
    let pasted = clipboard.paste(&wider, Coordinate { row: 0, column: 2 }).unwrap();
    // A full-height barrier is full height where it lands.
    assert_eq!(summary(&pasted.document), [(3, 0, 3, true)]);
    wider.add_line(3, barrier(2, 2)).unwrap();
    assert_eq!(clipboard.paste(&wider, Coordinate { row: 0, column: 2 }).unwrap_err(), PasteError::LineClash);
    // Looking for room skips the boundary that is taken.
    let free = clipboard.paste_in_free_space(&wider, 0, 2).unwrap();
    assert_eq!(summary(&free.document), [(3, 2, 2, true), (4, 0, 3, true)]);
}

#[test]
fn barriers_on_one_boundary_are_one_step() {
    let mut document = CircuitDocument::new(5, 3).unwrap();
    document.add_line(2, barrier(3, 4)).unwrap();
    document.add_line(2, barrier(0, 0)).unwrap();
    document.add_line(1, slice("not code")).unwrap();
    assert_eq!(document.barrier_steps(), [(2, vec![0, 3, 4])]);
}

/// H in the first column with `kind` on both sides of it, everything selected.
fn h_between_lines(columns: usize, kind: LineKind) -> (CircuitDocument, Clipboard) {
    let mut document = CircuitDocument::new(2, columns).unwrap();
    let mut ids = vec![document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap()];
    ids.push(document.add_line(0, kind.clone()).unwrap());
    ids.push(document.add_line(1, kind).unwrap());
    let clipboard = Clipboard::capture(&document, &ids).unwrap();
    (document, clipboard)
}

#[test]
fn a_block_starting_with_a_line_duplicates_past_a_closing_line() {
    let _guard = lock_ids();
    let kinds = [LineKind::Barrier { first: 0, last: 1 }, LineKind::Slice { title: "s".into(), latex: false }];
    for kind in kinds {
        let (document, clipboard) = h_between_lines(8, kind);
        // Duplicate starts looking right of the selection, paste with nothing
        // selected at the end of the circuit: both are column 1 here.
        let pasted = clipboard.paste_in_free_space(&document, 0, 1).unwrap().document;
        let mut boundaries: Vec<usize> = pasted.lines().map(|line| line.boundary()).collect();
        boundaries.sort();
        assert_eq!(boundaries, [0, 1, 2, 3]);
        assert_eq!(pasted.gates().map(|gate| gate.column()).max(), Some(2));
    }
}

#[test]
fn a_duplicate_with_lines_goes_no_further_than_it_must_and_respects_the_grid_limit() {
    let _guard = lock_ids();
    // Without a line at the left edge of the block, the first place still wins.
    let mut document = CircuitDocument::new(2, 8).unwrap();
    let gate = document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
    let line = document.add_line(1, LineKind::Barrier { first: 0, last: 1 }).unwrap();
    let clipboard = Clipboard::capture(&document, &[gate, line]).unwrap();
    let pasted = clipboard.paste_in_free_space(&document, 0, 1).unwrap().document;
    assert_eq!(pasted.gates().map(|gate| gate.column()).max(), Some(1));

    let widest = CircuitDocument::MAX_CELLS / 2;
    let (mut document, clipboard) = h_between_lines(widest, LineKind::Barrier { first: 0, last: 1 });
    document.place(GateType::SingleQubit, widest - 1, vec![0], "X").unwrap();
    document.add_line(widest, LineKind::Barrier { first: 0, last: 1 }).unwrap();
    let refused = clipboard.paste_in_free_space(&document, 0, widest);
    assert!(matches!(refused, Err(PasteError::TooLarge)));
}
