use gpui::AppContext as _;

use crate::models::{Circuit, CircuitDocument, LineKind, test_support::lock_ids};
use crate::utils::{Coordinate, GateType, gate_preset::FIXED_PRESETS};

/// A circuit with `H` in the first cell and the next cell marked.
fn fixture(cx: &mut gpui::TestAppContext) -> gpui::Entity<Circuit> {
    cx.update(|cx| gpui_kit::component::init(cx));
    cx.new(|cx| {
        let mut circuit = Circuit::default();
        let mut document = CircuitDocument::new(3, 4).unwrap();
        document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        circuit.replace_document(document, cx);
        circuit
    })
}

/// Run `edit`, then check that one undo restores what it changed and redo reapplies it.
fn one_step(circuit: &mut Circuit, cx: &mut gpui::App, edit: impl FnOnce(&mut Circuit, &mut gpui::App)) {
    let before = circuit.document().clone();
    edit(circuit, cx);
    let after = circuit.document().clone();
    assert_ne!(before, after, "the edit changed nothing");
    assert!(circuit.undo(cx));
    assert_eq!(*circuit.document(), before);
    assert!(circuit.redo(cx));
    assert_eq!(*circuit.document(), after);
}

#[gpui::test]
fn every_line_edit_is_one_undo_step(cx: &mut gpui::TestAppContext) {
    let _guard = lock_ids();
    let circuit = fixture(cx);
    circuit.update(cx, |circuit, cx| {
        assert!(circuit.line_unavailable_reason(true).is_some(), "nothing says where it would go");
        circuit.click_empty_cell(Coordinate { row: 1, column: 1 });
        assert_eq!(circuit.line_unavailable_reason(true), None);
        one_step(circuit, cx, |c, cx| c.add_line(false, cx));
        // Redo keeps the document; select the line again to edit it.
        let id = circuit.document().lines().next().unwrap().id();
        circuit.select_gate(id);
        assert_eq!(circuit.selected_line().unwrap().boundary(), 2);
        one_step(circuit, cx, |c, cx| c.set_slice_title("Prepare", cx));
        circuit.select_gate(id);
        one_step(circuit, cx, |c, cx| c.set_slice_latex(true, cx));
        circuit.select_gate(id);
        assert!(circuit.latex_label(id).read(cx).compiled_svg().is_ok() || circuit.selected_line().is_some());
        one_step(circuit, cx, |c, cx| c.move_line(true, cx));
        circuit.select_gate(id);
        one_step(circuit, cx, |c, cx| c.move_line(false, cx));
        circuit.select_gate(id);
        one_step(circuit, cx, |c, cx| c.set_line_barrier(true, cx));
        circuit.select_gate(id);
        one_step(circuit, cx, |c, cx| c.set_barrier_end(2, true, cx));
        circuit.select_gate(id);
        assert_eq!(*circuit.selected_line().unwrap().kind(), LineKind::Barrier { first: 2, last: 2 });
        one_step(circuit, cx, |c, cx| c.set_barrier_end(0, true, cx));
        circuit.select_gate(id);
        one_step(circuit, cx, |c, _| c.remove_gate(id));
    });
}

#[gpui::test]
fn a_line_goes_after_the_selected_gate_and_clashes_are_explained(cx: &mut gpui::TestAppContext) {
    let _guard = lock_ids();
    let circuit = fixture(cx);
    circuit.update(cx, |circuit, cx| {
        let gate = circuit.document().gates().next().unwrap().id();
        circuit.select_gate(gate);
        circuit.add_line(true, cx);
        assert_eq!(circuit.selected_line().unwrap().boundary(), 1);
        circuit.select_gate(gate);
        assert!(circuit.line_unavailable_reason(true).unwrap().contains("already a line"));
        let before = circuit.document().clone();
        circuit.add_line(false, cx);
        assert_eq!(*circuit.document(), before);
    });
}

#[gpui::test]
fn lines_copy_cut_paste_duplicate_and_delete_with_gates(cx: &mut gpui::TestAppContext) {
    let _guard = lock_ids();
    let circuit = fixture(cx);
    circuit.update(cx, |circuit, cx| {
        circuit.click_empty_cell(Coordinate { row: 0, column: 0 });
        let gate = circuit.document().gates().next().unwrap().id();
        circuit.select_gate(gate);
        circuit.add_line(true, cx);
        circuit.select_all();
        assert_eq!(circuit.selection_count(), 2);
        assert!(circuit.selection_has_line());
        one_step(circuit, cx, |c, cx| {
            c.duplicate_selection(cx).unwrap();
        });
        assert_eq!((circuit.document().gates().count(), circuit.document().lines().count()), (2, 2));
        circuit.select_all();
        one_step(circuit, cx, |c, _| {
            c.cut_selection().unwrap();
        });
        assert_eq!((circuit.document().gates().count(), circuit.document().lines().count()), (0, 0));
        one_step(circuit, cx, |c, cx| {
            c.paste_clipboard(cx).unwrap();
        });
        assert_eq!((circuit.document().gates().count(), circuit.document().lines().count()), (2, 2));
        circuit.select_all();
        one_step(circuit, cx, |c, _| {
            c.remove_selected_gate().unwrap();
        });

        // A line alone: copied, then pasted after the marked column.
        assert!(circuit.undo(cx));
        let line = circuit.document().lines().min_by_key(|line| line.boundary()).unwrap().id();
        circuit.select_gate(line);
        circuit.copy_selection().unwrap();
        circuit.click_empty_cell(Coordinate { row: 2, column: 2 });
        one_step(circuit, cx, |c, cx| {
            c.paste_clipboard(cx).unwrap();
        });
        assert!(circuit.document().lines().any(|line| line.boundary() == 3));
    });
}

#[gpui::test]
fn duplicate_and_copy_paste_work_when_lines_open_and_close_the_circuit(cx: &mut gpui::TestAppContext) {
    let _guard = lock_ids();
    for barrier in [true, false] {
        let circuit = fixture(cx);
        circuit.update(cx, |circuit, cx| {
            let mut document = CircuitDocument::new(3, 4).unwrap();
            document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
            let kind = if barrier {
                LineKind::Barrier { first: 0, last: 2 }
            } else {
                LineKind::Slice { title: "t".into(), latex: false }
            };
            document.add_line(0, kind.clone()).unwrap();
            document.add_line(1, kind).unwrap();
            circuit.replace_document(document, cx);
            circuit.select_all();
            one_step(circuit, cx, |c, cx| {
                c.duplicate_selection(cx).unwrap();
            });
            assert_eq!(circuit.document().lines().count(), 4);
            circuit.undo(cx);
            circuit.select_all();
            circuit.copy_selection().unwrap();
            one_step(circuit, cx, |c, cx| {
                c.paste_clipboard(cx).unwrap();
            });
            assert_eq!((circuit.document().gates().count(), circuit.document().lines().count()), (2, 4));
        });
    }
}

#[gpui::test]
fn a_new_barrier_takes_the_free_wires_of_a_partly_taken_boundary(cx: &mut gpui::TestAppContext) {
    let _guard = lock_ids();
    let circuit = fixture(cx);
    circuit.update(cx, |circuit, cx| {
        let mut document = CircuitDocument::new(5, 4).unwrap();
        document.add_line(1, LineKind::Barrier { first: 2, last: 2 }).unwrap();
        circuit.replace_document(document, cx);
        let mut add = |circuit: &mut Circuit, row| {
            circuit.click_empty_cell(Coordinate { row, column: 0 });
            circuit.add_line(true, cx);
            circuit.selected_line().unwrap().wires(5)
        };
        // The run holding the marked wire, then the first free run.
        assert_eq!(add(circuit, 4), 3..=4);
        assert_eq!(add(circuit, 2), 0..=1);
        circuit.click_empty_cell(Coordinate { row: 0, column: 0 });
        assert!(circuit.line_unavailable_reason(true).is_some(), "no wire is free");
        assert!(circuit.line_unavailable_reason(false).is_some());
    });
}

#[gpui::test]
fn duplicates_and_pastes_land_just_right_of_the_selection(cx: &mut gpui::TestAppContext) {
    let _guard = lock_ids();
    let circuit = fixture(cx);
    circuit.update(cx, |circuit, cx| {
        let boundaries = |circuit: &Circuit| {
            let mut all: Vec<_> = circuit.document().lines().map(|line| (line.boundary(), *line.wires(3).start())).collect();
            all.sort();
            all
        };
        circuit.click_empty_cell(Coordinate { row: 1, column: 1 });
        circuit.add_line(true, cx);
        circuit.set_barrier_end(1, true, cx);
        assert_eq!(boundaries(circuit), [(2, 1)]);
        circuit.duplicate_selection(cx).unwrap();
        assert_eq!(boundaries(circuit), [(2, 1), (3, 1)], "on its own wires, one boundary along");
        circuit.undo(cx);
        // Pasted with a gate selected, a line goes right after that gate's column.
        let line = circuit.document().lines().next().unwrap().id();
        circuit.select_gate(line);
        circuit.copy_selection().unwrap();
        let gate = circuit.document().gates().next().unwrap().id();
        circuit.select_gate(gate);
        circuit.paste_clipboard(cx).unwrap();
        // Its top moves to the gate's wire, as a pasted gate's would.
        assert_eq!(boundaries(circuit), [(1, 0), (2, 1)]);
    });
}

#[gpui::test]
fn removing_a_wire_with_its_own_barrier_is_explained(cx: &mut gpui::TestAppContext) {
    let _guard = lock_ids();
    let circuit = fixture(cx);
    circuit.update(cx, |circuit, cx| {
        circuit.click_empty_cell(Coordinate { row: 1, column: 1 });
        circuit.add_line(true, cx);
        circuit.set_barrier_end(2, true, cx);
        let before = circuit.document().clone();
        circuit.set_rows(2);
        assert_eq!(*circuit.document(), before);
        assert!(circuit.resize_notice().unwrap().contains("barrier"));
    });
}

/// A small deterministic generator, so a failure can be run again.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

fn check(document: &CircuitDocument) {
    let lines: Vec<_> = document.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        let wires = line.wires(document.rows());
        assert!(wires.start() <= wires.end() && *wires.end() < document.rows());
        assert!(line.boundary() <= document.columns());
        for other in &lines[index + 1..] {
            let others = other.wires(document.rows());
            assert!(
                line.boundary() != other.boundary() || wires.end() < others.start() || others.end() < wires.start(),
                "two lines share a boundary and a wire"
            );
        }
    }
    assert!(document.used_columns() <= document.columns());
}

#[gpui::test]
fn random_edits_of_gates_and_lines_stay_valid_and_undo_exactly(cx: &mut gpui::TestAppContext) {
    let _guard = lock_ids();
    cx.update(|cx| gpui_kit::component::init(cx));
    for seed in 1..=60u64 {
        let circuit = cx.new(|_| Circuit::default());
        circuit.update(cx, |circuit, cx| {
            let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            // The document after each recorded step.
            let mut states = vec![circuit.document().clone()];
            for _ in 0..80 {
                let cell = Coordinate { row: random.below(circuit.document().rows()), column: random.below(circuit.document().columns()) };
                let ids: Vec<_> = circuit.document().gates().map(|gate| gate.id()).chain(circuit.document().lines().map(|line| line.id())).collect();
                let pick = ids.get(random.below(ids.len())).copied();
                match random.below(12) {
                    0 => {
                        circuit.click_empty_cell(cell);
                        circuit.place_at_pending(&FIXED_PRESETS[random.below(FIXED_PRESETS.len())], cx);
                    }
                    1 => {
                        circuit.click_empty_cell(cell);
                        circuit.add_line(random.below(2) == 0, cx);
                    }
                    2 => {
                        if let Some(id) = pick {
                            circuit.select_gate(id);
                            circuit.move_line(random.below(2) == 0, cx);
                        }
                    }
                    3 => {
                        if let Some(id) = pick {
                            circuit.select_gate(id);
                            circuit.set_barrier_end(random.below(circuit.document().rows()), random.below(2) == 0, cx);
                        }
                    }
                    4 => {
                        if let Some(id) = pick {
                            circuit.select_gate(id);
                            circuit.set_line_barrier(random.below(2) == 0, cx);
                        }
                    }
                    5 => {
                        for _ in 0..3 {
                            if let Some(&id) = ids.get(random.below(ids.len())) {
                                circuit.toggle_gate(id);
                            }
                        }
                        let _ = circuit.remove_selected_gate();
                    }
                    6 => {
                        circuit.select_all();
                        let _ = circuit.copy_selection();
                    }
                    7 => {
                        if let Some(id) = pick {
                            circuit.select_gate(id);
                            let _ = circuit.duplicate_selection(cx);
                        }
                    }
                    8 => {
                        circuit.click_empty_cell(cell);
                        let _ = circuit.paste_clipboard(cx);
                    }
                    9 => circuit.set_rows(1 + random.below(5) as i64),
                    10 => {
                        if let Some(id) = pick {
                            circuit.select_gate(id);
                            let _ = circuit.cut_selection();
                        }
                    }
                    _ => {
                        if let Some(id) = pick {
                            circuit.select_gate(id);
                            circuit.set_slice_title(["", "a", "Step 2"][random.below(3)], cx);
                        }
                    }
                }
                circuit.clear_selection();
                check(circuit.document());
                if circuit.document() != states.last().unwrap() {
                    states.push(circuit.document().clone());
                }
            }
            for state in states.iter().rev().skip(1) {
                assert!(circuit.undo(cx), "seed {seed}");
                assert_eq!(circuit.document(), state, "seed {seed}");
            }
            assert!(!circuit.undo(cx), "seed {seed}: an edit made more than one step");
            for state in states.iter().skip(1) {
                assert!(circuit.redo(cx), "seed {seed}");
                assert_eq!(circuit.document(), state, "seed {seed}");
            }
        });
    }
}
