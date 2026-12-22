//! Controls added to gates together with barriers and slices.

use crate::{
    import::{Format, import, tests::describe},
    layout::layout,
    models::{Circuit, CircuitDocument, GridGeometry, LineKind, PixelRect, marquee_selection, test_support::lock_ids},
    project_file::Project,
    test_circuits,
    utils::{Coordinate, GateId, GateType, SwapStyle},
};

/// Controlled gates of several kinds with a barrier or slice on every boundary.
/// Every barrier covers all wires unless `partial`.
fn drawing(partial: bool) -> CircuitDocument {
    let mut document = CircuitDocument::new(4, 4).unwrap();
    let barrier = |first, last| LineKind::Barrier { first, last };
    let slice = |title: &str| LineKind::Slice { title: title.into(), latex: false };
    let h = document.place(GateType::SingleQubit, 0, vec![1], "H").unwrap();
    document.set_controls(h, vec![0, 3]).unwrap();
    assert!(document.set_control_open(h, 3, true));
    let swap = document.place(GateType::Swap, 1, vec![0, 2], "").unwrap();
    document.set_controls(swap, vec![1, 3]).unwrap();
    assert!(document.set_control_open(swap, 1, true));
    // The outermost dots are the CZ's own, as quantikz reads it back.
    let cz = document.place(GateType::CZ, 2, vec![0, 3], "").unwrap();
    document.set_controls(cz, vec![2]).unwrap();
    let x = document.place(GateType::SingleQubit, 3, vec![2], "X").unwrap();
    document.set_controls(x, vec![0]).unwrap();
    document.add_line(0, slice("in")).unwrap();
    document.add_line(1, barrier(0, 3)).unwrap();
    if partial {
        document.add_line(2, barrier(1, 2)).unwrap();
    } else {
        document.add_line(2, barrier(0, 3)).unwrap();
    }
    document.add_line(3, slice("middle")).unwrap();
    document.add_line(4, slice("out")).unwrap();
    document
}

fn lines(document: &CircuitDocument) -> Vec<(usize, usize, usize, bool, String)> {
    let mut lines: Vec<_> = document
        .lines()
        .map(|line| {
            let wires = line.wires(document.rows());
            (line.boundary(), *wires.start(), *wires.end(), line.is_barrier(), line.title().to_string())
        })
        .collect();
    lines.sort();
    lines
}

fn json(document: &CircuitDocument) -> String {
    serde_json::to_string(&Project::capture(document)).unwrap()
}

fn load(json: &str) -> anyhow::Result<CircuitDocument> {
    serde_json::from_str::<Project>(json).unwrap().into_document()
}

#[test]
fn a_project_keeps_controls_and_lines_and_each_needs_its_version() {
    let _guard = lock_ids();
    let document = drawing(true);
    let saved = json(&document);
    assert!(saved.contains("\"version\":17"));
    let loaded = load(&saved).unwrap();
    assert_eq!((describe(&loaded), lines(&loaded)), (describe(&document), lines(&document)));
    assert_eq!(json(&loaded), saved);
    let error = load(&saved.replace("\"version\":17", "\"version\":16")).unwrap_err();
    assert!(error.to_string().contains("lines need project version 17"), "{error}");
    // Version 16 has controls and no lines.
    let mut without = document.clone();
    for id in document.lines().map(|line| line.id()) {
        without.remove_line(id);
    }
    let old = json(&without).replace("\"version\":17", "\"version\":16");
    assert_eq!(describe(&load(&old).unwrap()), describe(&document));
}

#[test]
fn line_gaps_never_take_clicks_from_gates_or_their_controls() {
    let _guard = lock_ids();
    for mut document in [drawing(true), drawing(false)] {
        for thickness in [1.0, 2.0, 7.0] {
            document.render_settings.line_thickness = thickness;
            document.render_settings.column_gap = 2.0;
            let labels = test_circuits::labels(&document);
            let sizes = labels.gates.iter().map(|(&id, label)| (id, label.size())).collect();
            let layout = layout(&document, &sizes);
            for line in &layout.lines {
                let hit = line.hit;
                for gate in &layout.gates {
                    for side in &gate.controls {
                        let bounds = side.bounds;
                        assert!(bounds.x + bounds.width <= hit.x || bounds.x >= hit.x + hit.width);
                    }
                }
                for column in &layout.columns {
                    assert!(column.x + column.width <= hit.x || column.x >= hit.x + hit.width);
                }
            }
        }
    }
}

#[test]
fn a_marquee_takes_a_controlled_gate_only_with_all_its_controls() {
    let _guard = lock_ids();
    let document = drawing(true);
    let geometry = GridGeometry {
        top: 0.0,
        columns: (0..4).map(|column| (column as f32 * 52.0, column as f32 * 52.0 + 40.0)).collect(),
        cell: 40.0,
        pitch: 48.0,
    };
    let columns_of = |ids: &[GateId]| {
        let mut gates: Vec<usize> = ids.iter().filter_map(|&id| document.gate(id)).map(|gate| gate.column()).collect();
        let mut boundaries: Vec<usize> = ids.iter().filter_map(|&id| document.line(id)).map(|line| line.boundary()).collect();
        gates.sort();
        boundaries.sort();
        (gates, boundaries)
    };
    // Wires 0 to 2: the gates reaching wire 3 and the full-height lines are left.
    let rect = PixelRect { left: -20.0, top: 0.0, right: 220.0, bottom: 130.0 };
    assert_eq!(columns_of(&marquee_selection(&document, &geometry, rect)), (vec![3], vec![2]));
    let all = PixelRect { bottom: 200.0, ..rect };
    assert_eq!(columns_of(&marquee_selection(&document, &geometry, all)), (vec![0, 1, 2, 3], vec![0, 1, 2, 3, 4]));
}

#[gpui::test]
fn controlled_gates_and_lines_copy_paste_and_duplicate_together(cx: &mut gpui::TestAppContext) {
    let _guard = lock_ids();
    let mut circuit = Circuit::default();
    cx.update(|cx| circuit.replace_document(drawing(true), cx));
    let original = circuit.document().clone();
    circuit.select_all();
    cx.update(|cx| circuit.duplicate_selection(cx)).unwrap();
    let copy = circuit.document().clone();
    assert_eq!((copy.gates().count(), copy.lines().count()), (8, 10));
    // The copy repeats the original, past the line that ends it.
    let shift = copy.gates().map(|gate| gate.column()).max().unwrap() - 3;
    let shifted: Vec<_> = lines(&original).into_iter().map(|mut line| {
        line.0 += shift;
        line
    }).collect();
    assert!(shifted.iter().all(|line| lines(&copy).contains(line)), "{shift}: {:?}", lines(&copy));
    for gate in original.gates() {
        assert!(copy.gates().any(|other| other.column() == gate.column() + shift
            && other.operands() == gate.operands()
            && other.added_controls() == gate.added_controls()
            && other.open_controls() == gate.open_controls()));
    }
    assert!(cx.update(|cx| circuit.undo(cx)));
    assert_eq!(*circuit.document(), original);

    circuit.select_all();
    circuit.copy_selection().unwrap();
    circuit.click_empty_cell(Coordinate { row: 0, column: 5 });
    cx.update(|cx| circuit.paste_clipboard(cx)).unwrap();
    assert_eq!((circuit.document().gates().count(), circuit.document().lines().count()), (8, 10));
    assert!(cx.update(|cx| circuit.undo(cx)));
    assert_eq!(*circuit.document(), original);
}

/// A program without its comments.
fn statements(program: &str) -> Vec<&str> {
    program.lines().filter(|line| !line.starts_with('#') && !line.starts_with("//")).collect()
}

#[test]
fn code_exports_with_controls_and_barriers_read_back() {
    let _guard = lock_ids();
    let document = drawing(true);
    let qiskit = crate::qiskit_export::export_qiskit(&document).unwrap();
    assert_eq!(qiskit.matches("barrier(").count(), 2, "{qiskit}");
    let read = import(&qiskit, Format::Qiskit, None).unwrap().document;
    assert_eq!(statements(&crate::qiskit_export::export_qiskit(&read).unwrap()), statements(&qiskit));
    let qasm = crate::qasm_export::export_openqasm(&document).unwrap();
    let read = import(&qasm, Format::OpenQasm, None).unwrap().document;
    assert_eq!(statements(&crate::qasm_export::export_openqasm(&read).unwrap()), statements(&qasm));
}

#[test]
fn quantikz_keeps_slices_beside_control_chains() {
    let _guard = lock_ids();
    let document = drawing(false);
    let source = crate::quantikz_export::export_quantikz(&document).unwrap();
    let read = import(&source, Format::Quantikz, None).unwrap_or_else(|error| panic!("{error}\n{source}")).document;
    assert_eq!(lines(&read), lines(&document), "{source}");
    assert_eq!(describe(&read), describe(&document), "{source}");
}

/// A barrier beside a controlled gate that only passes over its wire neither
/// reorders the operations on any wire nor lands on a gate's controls.
#[test]
fn imports_place_barriers_beside_controlled_gates() {
    let _guard = lock_ids();
    let source = "OPENQASM 3.0;\ninclude \"stdgates.inc\";\nqubit[3] q;\n\
        h q[1];\nbarrier q[1];\nctrl @ x q[0], q[2];\nbarrier q[0], q[2];\nnegctrl @ h q[2], q[0];\n\
        barrier q;\nctrl(2) @ z q[0], q[2], q[1];\nbarrier q[1];\nx q[1];\n";
    let document = import(source, Format::OpenQasm, None).unwrap().document;
    let order = |program: &str, wire: usize| -> Vec<String> {
        let name = format!("q[{wire}]");
        program.lines().skip(3).filter(|line| line.contains(&name) || *line == "barrier q;").map(str::to_string).collect()
    };
    let written = crate::qasm_export::export_openqasm(&document).unwrap();
    let again = import(&written, Format::OpenQasm, None).unwrap().document;
    assert_eq!((describe(&again), lines(&again)), (describe(&document), lines(&document)), "{written}");
    for wire in 0..3 {
        let names = |program: &str| -> Vec<String> {
            order(program, wire).iter().map(|line| line.split(' ').next().unwrap().to_string()).collect()
        };
        let expected = names(source);
        assert_eq!(names(&written).len(), expected.len(), "wire {wire}: {written}");
        assert_eq!(
            names(&written).iter().map(|name| name == "barrier").collect::<Vec<_>>(),
            expected.iter().map(|name| name == "barrier").collect::<Vec<_>>(),
            "wire {wire}: {written}"
        );
    }
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[gpui::test]
fn mixed_random_edits_stay_valid_and_undo_exactly(cx: &mut gpui::TestAppContext) {
    let _guard = lock_ids();
    let (mut mixed, mut pasted) = (0, 0);
    for seed in 1..=60u64 {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut circuit = Circuit::default();
        let mut states = vec![circuit.document().clone()];
        for step in 0..100 {
            let document = circuit.document();
            let rows = document.rows();
            let mut items: Vec<(usize, usize, GateId)> = document
                .gates()
                .map(|gate| (gate.column(), *gate.span().start(), gate.id()))
                .chain(document.lines().map(|line| (line.boundary(), *line.wires(rows).start(), line.id())))
                .collect();
            items.sort_by_key(|&(column, top, id)| (column, top, document.gate(id).is_some()));
            if !items.is_empty() && random.below(3) > 0 {
                circuit.select_gate(items[random.below(items.len())].2);
            }
            let choice = random.below(17);
            let undo_steps = circuit.undo_steps();
            let before = circuit.document().clone();
            let cell = Coordinate { row: random.below(rows), column: random.below(5) };
            match choice {
                0 | 1 => {
                    let operation = [GateType::SingleQubit, GateType::Swap, GateType::CZ, GateType::Measurement, GateType::Reset]
                        [random.below(5)].clone();
                    let count = if matches!(operation, GateType::Swap | GateType::CZ) { 2 } else { 1 };
                    let operands: Vec<usize> = (0..count).map(|_| random.below(rows)).collect();
                    let label = if operation == GateType::SingleQubit { "H" } else { "" };
                    circuit.edit(|document| {
                        let _ = document.place(operation.clone(), cell.column, operands, label);
                    });
                }
                2..=4 => circuit.pick_selected_control(Some(random.below(rows)), random.below(2) == 0),
                5 => circuit.set_selected_swap_style(if random.below(2) == 0 { SwapStyle::Crossing } else { SwapStyle::Cross }),
                6 => {
                    circuit.click_empty_cell(cell);
                    cx.update(|cx| circuit.add_line(random.below(2) == 0, cx));
                }
                7 => {
                    let wire = random.below(rows);
                    cx.update(|cx| circuit.set_barrier_end(wire, wire % 2 == 0, cx));
                }
                8 => cx.update(|cx| circuit.move_line(random.below(2) == 0, cx)),
                9 => circuit.set_rows(3 + random.below(4) as i64),
                10 => circuit.set_wire_classical(random.below(rows), random.below(2) == 0),
                11 => {
                    circuit.select_all();
                    let _ = circuit.copy_selection();
                    circuit.click_empty_cell(cell);
                    pasted += usize::from(cx.update(|cx| circuit.paste_clipboard(cx)).is_ok());
                }
                12 => {
                    let _ = circuit.copy_selection();
                    let _ = cx.update(|cx| circuit.paste_clipboard(cx));
                }
                13 | 14 => pasted += usize::from(cx.update(|cx| circuit.duplicate_selection(cx)).is_ok()),
                _ => {
                    let _ = circuit.remove_selected_gate();
                }
            }
            let context = format!("seed {seed} step {step} choice {choice}");
            let document = circuit.document();
            let loaded = load(&json(document)).unwrap_or_else(|error| panic!("{context}: {error}"));
            assert_eq!(json(&loaded), json(document), "{context}");
            if *document != before {
                assert_eq!(circuit.undo_steps(), undo_steps + 1, "one undo step: {context}");
                states.push(document.clone());
            }
            let document = circuit.document();
            mixed += usize::from(document.lines().next().is_some() && document.gates().any(|gate| !gate.added_controls().is_empty()));
            // Copies pile up; start a smaller circuit before they do.
            if document.gates().count() + document.lines().count() > 30 {
                circuit.select_all();
                let _ = circuit.remove_selected_gate();
                states.push(circuit.document().clone());
            }
        }
        for expected in states.iter().rev().skip(1) {
            assert!(cx.update(|cx| circuit.undo(cx)), "seed {seed}");
            assert_eq!(circuit.document(), expected, "undo, seed {seed}");
        }
        for expected in states.iter().skip(1) {
            assert!(cx.update(|cx| circuit.redo(cx)), "seed {seed}");
            assert_eq!(circuit.document(), expected, "redo, seed {seed}");
        }
    }
    assert!(mixed > 500, "too few mixed circuits exercised: {mixed}");
    assert!(pasted > 100, "too few pastes: {pasted}");
}
