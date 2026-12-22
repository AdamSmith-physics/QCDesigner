//! Controls added to any gate: rules, editing, project files, layout, the
//! exporters and importers, and random edits.

use std::collections::{HashMap, HashSet};

use crate::{
    import::{Format, import},
    layout::{GateShape, layout},
    models::{Circuit, CircuitDocument, PlacementError, test_support::lock_ids},
    project_file::Project,
    test_circuits,
    utils::{GateId, GateType, SwapStyle},
};

/// One kind of gate that takes controls, placed with room above and below.
#[derive(Clone)]
struct Kind {
    name: &'static str,
    operation: GateType,
    /// Operands, on wires 2 to 6 of the gallery documents.
    operands: &'static [usize],
    label: &'static str,
    crossing: bool,
}

const fn kind(name: &'static str, operation: GateType, operands: &'static [usize], label: &'static str) -> Kind {
    Kind { name, operation, operands, label, crossing: false }
}

fn kinds() -> Vec<Kind> {
    vec![
        kind("h", GateType::SingleQubit, &[4], "H"),
        kind("rz", GateType::SingleQubit, &[4], "Rz(pi/3)"),
        kind("block", GateType::MultiQubit, &[3, 4], "U"),
        kind("multi", GateType::MultiQubit, &[3, 4, 5], "V"),
        kind("swap", GateType::Swap, &[3, 5], ""),
        Kind { crossing: true, ..kind("crossing", GateType::Swap, &[3, 5], "") },
        kind("rxx", GateType::RXX, &[3, 4], "pi/5"),
        kind("ryy", GateType::RYY, &[3, 4], "pi/5"),
        kind("rzz", GateType::RZZ, &[3, 4], "pi/5"),
        kind("cz", GateType::CZ, &[3, 5], ""),
        kind("cp", GateType::ControlledPhase, &[3, 5], "pi/7"),
    ]
}

impl Kind {
    /// Whether a control may sit between the gate's wires.
    fn allows_between(&self) -> bool {
        matches!(self.operation, GateType::CZ | GateType::ControlledPhase)
            || self.operation == GateType::Swap && !self.crossing
    }

    fn place(&self, document: &mut CircuitDocument, column: usize) -> GateId {
        let id = document.place(self.operation.clone(), column, self.operands.to_vec(), self.label).unwrap();
        if self.crossing {
            document.set_swap_style(id, SwapStyle::Crossing);
        }
        id
    }
}

/// Added controls as `(wire, open)`.
type Controls = &'static [(usize, bool)];

/// Above, below, several on both sides and, where drawable, between.
fn placements(kind: &Kind) -> Vec<Controls> {
    let mut placements: Vec<Controls> = vec![
        &[(2, false)],
        &[(6, true)],
        &[(1, false), (2, true)],
        &[(2, true), (6, false)],
        &[(1, true), (2, false), (6, true), (7, false)],
    ];
    if kind.allows_between() {
        placements.extend::<[Controls; 3]>([&[(4, false)], &[(4, true)], &[(2, false), (4, true), (6, true)]]);
    }
    placements
}

fn add(document: &mut CircuitDocument, id: GateId, controls: Controls) {
    document.set_controls(id, controls.iter().map(|&(wire, _)| wire).collect()).unwrap();
    for &(wire, open) in controls {
        if open {
            assert!(document.set_control_open(id, wire, true));
        }
    }
}

/// Every placement of `kind`, one per column, on nine quantum wires.
fn quantum_gallery(kind: &Kind) -> CircuitDocument {
    let placements = placements(kind);
    let mut document = CircuitDocument::new(9, placements.len()).unwrap();
    for (column, controls) in placements.into_iter().enumerate() {
        let id = kind.place(&mut document, column);
        add(&mut document, id, controls);
    }
    document
}

/// Conditions with controls: the condition on the same and the opposite side.
/// Wire 0 carries meter A's result and wire 8 meter B's.
fn condition_gallery(kind: &Kind) -> CircuitDocument {
    let cases: [(usize, bool, Controls); 6] = [
        (0, false, &[(2, false)]),
        (0, true, &[(6, true)]),
        (8, false, &[(2, true)]),
        (8, true, &[(6, false)]),
        (0, false, &[(2, true), (6, false)]),
        (8, true, &[(2, false), (6, true)]),
    ];
    let mut document = CircuitDocument::new(9, cases.len() + 2).unwrap();
    let meters = [(1, 0), (7, 8)].map(|(wire, result)| {
        document.set_wire_classical(result, true);
        let meter = document.place(GateType::Measurement, usize::from(wire > 1), vec![wire], "").unwrap();
        document.set_result_wire(meter, Some(result)).unwrap();
        meter
    });
    for (column, (result, open, controls)) in cases.into_iter().enumerate() {
        let id = kind.place(&mut document, column + 2);
        add(&mut document, id, controls);
        document.set_condition_source(id, Some(meters[usize::from(result == 8)])).unwrap();
        document.set_condition_open(id, open);
    }
    document
}

/// A condition read between the gate and its control, or between a CZ's ends:
/// the dot sits on the line.
fn inner_condition_gallery() -> CircuitDocument {
    let mut document = CircuitDocument::new(7, 7).unwrap();
    document.set_wire_classical(3, true);
    let meter = document.place(GateType::Measurement, 0, vec![0], "").unwrap();
    document.set_result_wire(meter, Some(3)).unwrap();
    let cases: [(GateType, &[usize], &str, Controls, bool); 6] = [
        (GateType::SingleQubit, &[5], "H", &[(1, false)], false),
        (GateType::SingleQubit, &[5], "H", &[(1, true)], true),
        (GateType::SingleQubit, &[1], "X", &[(5, true)], true),
        (GateType::Swap, &[4, 6], "", &[(2, false)], true),
        (GateType::CZ, &[2, 5], "", &[(4, true)], true),
        (GateType::ControlledPhase, &[1, 6], "pi", &[(4, false)], false),
    ];
    for (column, (operation, operands, label, controls, open)) in cases.into_iter().enumerate() {
        let id = document.place(operation, column + 1, operands.to_vec(), label).unwrap();
        add(&mut document, id, controls);
        document.set_condition_source(id, Some(meter)).unwrap();
        document.set_condition_open(id, open);
    }
    document
}

pub(crate) fn galleries() -> Vec<(String, CircuitDocument)> {
    let mut galleries: Vec<(String, CircuitDocument)> = kinds()
        .iter()
        .flat_map(|kind| {
            [
                (kind.name.to_string(), quantum_gallery(kind)),
                (format!("{}-condition", kind.name), condition_gallery(kind)),
            ]
        })
        .collect();
    galleries.push(("inner-condition".into(), inner_condition_gallery()));
    galleries
}

/// Gates as their wires and states, ignoring which dot a CZ or controlled
/// phase calls its own, which no drawing or program distinguishes.
fn meaning(document: &CircuitDocument) -> Vec<String> {
    let mut gates: Vec<String> = document
        .gates()
        .map(|gate| {
            let symmetric = matches!(gate.operation(), GateType::CZ | GateType::ControlledPhase);
            let mut dots: Vec<(usize, bool)> = gate.control_wires().iter().map(|&wire| (wire, gate.is_open(wire))).collect();
            dots.sort_unstable();
            let target = match gate.operation() {
                GateType::ControlledPhase => vec![gate.operands()[1]],
                _ if symmetric => Vec::new(),
                _ => gate.operands().to_vec(),
            };
            let operation = match gate.operation() {
                GateType::TwoQubit | GateType::MultiQubit => "box",
                operation => operation.display_name(),
            };
            let condition = document.condition_wire(gate).map(|wire| (wire, gate.condition_open()));
            // Columns and label spellings are the importer's own.
            let label = match gate.operation() {
                GateType::SingleQubit | GateType::TwoQubit | GateType::MultiQubit => gate.label.replace(r"\text{", "").replace('}', ""),
                _ => String::new(),
            };
            format!("{operation} {target:?} {dots:?} {condition:?} {label}")
        })
        .collect();
    gates.sort();
    gates
}

#[test]
fn every_gate_takes_controls_above_below_and_where_drawable_between() {
    let _guard = lock_ids();
    for kind in kinds() {
        assert_eq!(quantum_gallery(&kind).gates().count(), placements(&kind).len(), "{}", kind.name);
        condition_gallery(&kind);
        let mut document = CircuitDocument::new(9, 1).unwrap();
        let id = kind.place(&mut document, 0);
        assert_eq!(document.set_controls(id, vec![kind.operands[0]]), Err(PlacementError::ControlOnOperand));
        assert_eq!(document.set_controls(id, vec![0, 0]), Err(PlacementError::RepeatedOperand));
        assert_eq!(document.set_controls(id, vec![9]), Err(PlacementError::OutsideGrid));
        // A wire between the operands (not one of them) needs a joining line.
        let (top, bottom) = (*kind.operands.iter().min().unwrap(), *kind.operands.iter().max().unwrap());
        if let Some(wire) = (top..bottom).find(|wire| !kind.operands.contains(wire)) {
            let expected = if kind.allows_between() {
                Ok(())
            } else if kind.crossing {
                Err(PlacementError::CrossingSwapControl)
            } else {
                Err(PlacementError::CoveredControlWire)
            };
            assert_eq!(document.set_controls(id, vec![wire]), expected, "{}", kind.name);
        }
    }
}

#[test]
fn gates_without_controls_refuse_them() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(4, 3).unwrap();
    let cnot = document.place(GateType::CNOT, 0, vec![0, 1], "").unwrap();
    let meter = document.place(GateType::Measurement, 1, vec![1], "").unwrap();
    let reset = document.place(GateType::Reset, 2, vec![2], "").unwrap();
    for id in [cnot, meter, reset] {
        let before = document.clone();
        assert!(document.set_controls(id, vec![3]).is_err());
        assert_eq!(document, before);
    }
}

#[test]
fn controls_count_for_overlap_wires_and_later_edits() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(5, 2).unwrap();
    let h = document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
    let x = document.place(GateType::SingleQubit, 0, vec![2], "X").unwrap();
    // The line to wire 3 would cross the gate on wire 2.
    assert_eq!(document.set_controls(h, vec![3]), Err(PlacementError::Occupied));
    document.set_controls(h, vec![1]).unwrap();
    assert_eq!(document.set_controls(x, vec![1]), Err(PlacementError::Occupied));
    // Nothing can be placed on the line, and the wire cannot turn classical or go.
    assert!(document.place(GateType::SingleQubit, 0, vec![1], "Z").is_err());
    assert!(document.wire_classical_blocker(1, true).is_some());
    document.set_controls(x, vec![4]).unwrap();
    assert!(!document.set_rows(4));
    // An operand cannot take over a control's wire.
    assert_eq!(document.set_operands(h, vec![1], 0), Err(PlacementError::ControlOnOperand));
    assert_eq!(document.gate(h).unwrap().operands(), [0]);
    // A single control keeps its open state when it moves; a removed one does not.
    assert!(document.set_control_open(x, 4, true));
    document.set_controls(x, vec![3]).unwrap();
    assert_eq!(document.gate(x).unwrap().open_controls(), [3]);
    document.set_controls(x, Vec::new()).unwrap();
    assert!(document.gate(x).unwrap().open_controls().is_empty());
}

#[test]
fn a_measured_wire_cannot_hold_a_later_control() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(3, 3).unwrap();
    let meter = document.place(GateType::Measurement, 1, vec![0], "").unwrap();
    document.set_meter_output(meter, crate::utils::MeterOutput::Classical);
    let gate = document.place(GateType::SingleQubit, 2, vec![1], "H").unwrap();
    assert_eq!(document.set_controls(gate, vec![0]), Err(PlacementError::ClassicalWire));
    let other = document.place(GateType::SingleQubit, 0, vec![2], "H").unwrap();
    document.set_controls(other, vec![0]).unwrap();
}

#[test]
fn a_swap_with_a_control_between_cannot_become_a_crossing() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(3, 1).unwrap();
    let swap = document.place(GateType::Swap, 0, vec![0, 2], "").unwrap();
    document.set_controls(swap, vec![1]).unwrap();
    assert_eq!(document.swap_style_blocker(swap, SwapStyle::Crossing), Some(PlacementError::CrossingSwapControl));
}

#[test]
fn project_files_keep_controls_from_version_16() {
    let _guard = lock_ids();
    for (name, document) in galleries() {
        let json = serde_json::to_string(&Project::capture(&document)).unwrap();
        assert!(json.contains("\"version\":17"), "{name}");
        let loaded = serde_json::from_str::<Project>(&json).unwrap().into_document().unwrap();
        assert_eq!(meaning(&loaded), meaning(&document), "{name}");
        assert_eq!(serde_json::to_string(&Project::capture(&loaded)).unwrap(), json, "{name}");
        let old = json.replace("\"version\":17", "\"version\":15");
        let error = serde_json::from_str::<Project>(&old).unwrap().into_document().unwrap_err();
        assert!(error.to_string().contains("needs project version 16"), "{name}: {error}");
    }
    // Controls a gate cannot have are refused.
    let mut document = CircuitDocument::new(3, 1).unwrap();
    document.place(GateType::CNOT, 0, vec![0, 1], "").unwrap();
    let json = serde_json::to_string(&Project::capture(&document)).unwrap();
    let bad = json.replace("\"operands\":[0,1]", "\"operands\":[0,1],\"controls\":[2]");
    assert_ne!(bad, json);
    assert!(serde_json::from_str::<Project>(&bad).unwrap().into_document().is_err());
}

#[test]
fn layout_reaches_each_control_from_the_edge_of_the_shape() {
    let _guard = lock_ids();
    for (name, document) in galleries() {
        let labels = test_circuits::labels(&document);
        let sizes = labels.gates.iter().map(|(&id, label)| (id, label.size())).collect();
        let layout = layout(&document, &sizes);
        let settings = &layout.render_settings;
        let pitch = crate::layout::row_pitch(settings);
        for placed in &layout.gates {
            let gate = document.gate(placed.id).unwrap();
            let dots: Vec<usize> = placed
                .controls
                .iter()
                .flat_map(|side| &side.controls)
                .map(|dot| ((dot.center.y - settings.gate_size / 2.0) / pitch).round() as usize)
                .collect();
            assert_eq!(dots.iter().copied().collect::<HashSet<_>>(), gate.added_controls().iter().copied().collect(), "{name}");
            let body = gate.body_span();
            let body_top = *body.start() as f32 * pitch;
            let body_bottom = *body.end() as f32 * pitch + settings.gate_size;
            for side in &placed.controls {
                let (from, to) = (side.connector.y_start, side.connector.y_end);
                if to <= from {
                    continue;
                }
                // The line stops at the shape and never runs inside a box.
                if let GateShape::Box(rect) = &placed.shape {
                    assert!(to <= rect.y + settings.line_thickness || from >= rect.y + rect.height - settings.line_thickness, "{name}");
                }
                assert!(to <= body_bottom || from >= body_top, "{name}: {from} {to}");
                // Nothing of the line is inside an open ring.
                for dot in side.controls.iter().filter(|dot| dot.open) {
                    for (start, end) in side.connector_runs() {
                        assert!(end <= dot.center.y - dot.radius + 1.0 || start >= dot.center.y + dot.radius - 1.0, "{name}");
                    }
                }
            }
        }
    }
}

#[test]
fn quantikz_round_trips_every_gallery() {
    let _guard = lock_ids();
    for (name, document) in galleries() {
        // Connector-less by design: quantikz has no crossing SWAP or block styles.
        let source = crate::quantikz_export::export_quantikz(&document).unwrap();
        let imported = import(&source, Format::Quantikz, None).unwrap_or_else(|error| panic!("{name}: {error}\n{source}"));
        // quantikz draws RXX, RYY and RZZ as boxes with the angle as label.
        let boxes = |mut gates: Vec<String>| {
            for gate in &mut gates {
                if let Some(rest) = ["RXX", "RYY", "RZZ"].iter().find_map(|name| gate.strip_prefix(name)) {
                    *gate = format!("box{rest}");
                } else if let Some((start, _)) = gate.split_once(" pi/") {
                    if gate.starts_with("box") {
                        *gate = format!("{start} ");
                    }
                }
            }
            gates.sort();
            gates
        };
        assert_eq!(boxes(meaning(&imported.document)), boxes(meaning(&document)), "{name}\n{source}");
    }
}

/// Galleries whose gates a program format has a translation for.
fn programs() -> Vec<(String, CircuitDocument)> {
    galleries()
        .into_iter()
        .filter(|(name, _)| !(name.starts_with("block") || name.starts_with("multi")))
        .collect()
}

/// A program without its comments, which name the circuit's wires: a program
/// has no order of wires between its qubits and its bits.
fn statements(program: &str) -> Vec<&str> {
    program.lines().filter(|line| !line.starts_with('#') && !line.starts_with("//")).collect()
}

#[test]
fn qiskit_and_openqasm_round_trip_controls() {
    let _guard = lock_ids();
    for (name, document) in programs() {
        let interaction = ["rxx", "ryy", "rzz"].iter().any(|prefix| name.starts_with(prefix));
        let qiskit = crate::qiskit_export::export_qiskit(&document).unwrap_or_else(|error| panic!("{name}: {error}"));
        let imported = import(&qiskit, Format::Qiskit, None).unwrap_or_else(|error| panic!("{name}: {error}\n{qiskit}"));
        let again = crate::qiskit_export::export_qiskit(&imported.document).unwrap();
        assert_eq!(statements(&again), statements(&qiskit), "{name}");
        match crate::qasm_export::export_openqasm(&document) {
            Ok(qasm) => {
                let imported = import(&qasm, Format::OpenQasm, None).unwrap_or_else(|error| panic!("{name}: {error}\n{qasm}"));
                let again = crate::qasm_export::export_openqasm(&imported.document).unwrap();
                assert_eq!(statements(&again), statements(&qasm), "{name}");
            }
            // As without controls, RXX, RYY and RZZ have no OpenQASM name.
            Err(error) => assert!(interaction, "{name}: {error}"),
        }
    }
}

#[test]
fn standard_controlled_names_become_controlled_gates() {
    let _guard = lock_ids();
    let source = "OPENQASM 3.0;\ninclude \"stdgates.inc\";\nqubit[4] q;\n\
        ch q[0], q[1];\ncswap q[0], q[1], q[2];\ncrx(pi/2) q[1], q[0];\ncry(0.5) q[2], q[3];\ncrz(pi) q[0], q[3];\n\
        cy q[3], q[0];\nctrl(2) @ s q[0], q[1], q[2];\nnegctrl @ rz(pi/4) q[0], q[1];\nctrl @ z q[0], q[1];\n";
    let document = import(source, Format::OpenQasm, None).unwrap().document;
    assert!(document.gates().all(|gate| !gate.control_wires().is_empty()));
    assert!(document.gates().all(|gate| !matches!(gate.operation(), GateType::MultiQubit | GateType::TwoQubit)));
    // A controlled S or Rz keeps its exact meaning.
    let out = crate::qasm_export::export_openqasm(&document).unwrap();
    for line in ["ch q[0], q[1];", "cswap q[0], q[1], q[2];", "ctrl(2) @ s q[0], q[1], q[2];", "negctrl @ rz(", "cz q[0], q[1];"] {
        assert!(out.contains(line), "{line}\n{out}");
    }
}

/// A small deterministic generator, so that a failure can be repeated.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn wires(&mut self, rows: usize, count: usize) -> Vec<usize> {
        (0..count).map(|_| self.below(rows)).collect()
    }
}

/// No two gates share a cell, and every control is one the rules allow.
fn check_valid(document: &CircuitDocument, context: &str) {
    let mut cells = HashMap::new();
    for gate in document.gates() {
        for wire in document.gate_span(gate) {
            assert!(wire < document.rows(), "{context}");
            assert!(cells.insert((wire, gate.column()), gate.id()).is_none(), "overlap: {context}");
        }
        let wires: Vec<usize> = gate.wires().collect();
        assert_eq!(wires.iter().collect::<HashSet<_>>().len(), wires.len(), "{context}");
        assert!(gate.added_controls().is_sorted() && gate.open_controls().is_sorted(), "{context}");
        assert!(gate.open_controls().iter().all(|wire| gate.control_wires().contains(wire)), "{context}");
        if !gate.added_controls().is_empty() {
            assert_eq!(document.check_controls(gate.id(), gate.added_controls()), Ok(()), "{context}");
        }
    }
    let json = serde_json::to_string(&Project::capture(document)).unwrap();
    let loaded = serde_json::from_str::<Project>(&json).unwrap().into_document();
    let loaded = loaded.unwrap_or_else(|error| panic!("{context}: {error}\n{json}"));
    assert_eq!(meaning(&loaded), meaning(document), "{context}");
}

#[gpui::test]
fn random_edits_stay_valid_and_undo_exactly(cx: &mut gpui::TestAppContext) {
    let _guard = lock_ids();
    let operations = [
        GateType::SingleQubit, GateType::MultiQubit, GateType::Swap, GateType::CZ,
        GateType::ControlledPhase, GateType::RZZ, GateType::CNOT, GateType::Measurement, GateType::Reset,
    ];
    let mut controlled = 0;
    for seed in 1..=60u64 {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut circuit = Circuit::default();
        let mut states = vec![circuit.document().clone()];
        for step in 0..120 {
            let context = format!("seed {seed} step {step}");
            let document = circuit.document();
            let rows = document.rows();
            let gates: Vec<GateId> = {
                let mut gates: Vec<_> = document.gates().map(|gate| (gate.column(), *gate.span().start(), gate.id())).collect();
                gates.sort_by_key(|&(column, top, _)| (column, top));
                gates.into_iter().map(|gate| gate.2).collect()
            };
            let chosen = (!gates.is_empty()).then(|| gates[random.below(gates.len().max(1))]);
            let choice = random.below(16);
            let undo_steps = circuit.undo_steps();
            let before = circuit.document().clone();
            if let Some(id) = chosen {
                circuit.select_gate(id);
            }
            match choice {
                0..=2 => {
                    let operation = operations[random.below(operations.len())].clone();
                    let count = match operation {
                        GateType::SingleQubit | GateType::Measurement | GateType::Reset => 1,
                        GateType::MultiQubit => 2 + random.below(2),
                        _ => 2,
                    };
                    let (column, operands) = (random.below(5), random.wires(rows, count));
                    circuit.edit(|document| {
                        let _ = document.place(operation.clone(), column, operands, "pi");
                    });
                }
                3..=6 => {
                    let wire = random.below(rows);
                    let multiple = random.below(2) == 0;
                    circuit.pick_selected_control((random.below(8) > 0).then_some(wire), multiple);
                }
                7 => {
                    let wire = random.below(rows);
                    let open = random.below(2) == 0;
                    circuit.set_selected_control_open(wire, open);
                }
                8 => circuit.set_selected_swap_style(if random.below(2) == 0 { SwapStyle::Crossing } else { SwapStyle::Cross }),
                9 => {
                    let operands = chosen.and_then(|id| circuit.document().gate(id)).map(|gate| (gate.operands().len(), gate.cnot_wires().0.len()));
                    if let (Some(id), Some((count, controls))) = (chosen, operands) {
                        let wires = random.wires(rows, count);
                        circuit.edit(|document| {
                            let _ = document.set_operands(id, wires, controls);
                        });
                    }
                }
                10 => {
                    let rows = 3 + random.below(5);
                    circuit.set_rows(rows as i64);
                }
                11 => {
                    let wire = random.below(rows);
                    let classical = random.below(2) == 0;
                    circuit.set_wire_classical(wire, classical);
                }
                12 => {
                    let meter = circuit.condition_source_candidates().first().map(|candidate| candidate.0);
                    if let (Some(meter), false) = (meter, random.below(3) == 0) {
                        circuit.set_selected_condition_source(Some(meter));
                    } else {
                        let result = random.below(rows);
                        circuit.set_selected_result_wire(Some(result));
                    }
                }
                13 => {
                    let _ = circuit.copy_selection();
                    circuit.click_empty_cell(crate::utils::Coordinate { row: random.below(rows), column: random.below(5) });
                    let _ = cx.update(|cx| circuit.paste_clipboard(cx));
                }
                14 => {
                    let _ = cx.update(|cx| circuit.duplicate_selection(cx));
                }
                _ => {
                    let _ = circuit.remove_selected_gate();
                }
            }
            check_valid(circuit.document(), &context);
            if *circuit.document() != before {
                assert_eq!(circuit.undo_steps(), undo_steps + 1, "one undo step: {context} choice {choice}");
                states.push(circuit.document().clone());
            }
            controlled += circuit.document().gates().filter(|gate| !gate.added_controls().is_empty()).count();
        }
        // Back to the start and forward again, state by state.
        for expected in states.iter().rev().skip(1) {
            assert!(cx.update(|cx| circuit.undo(cx)), "seed {seed}");
            assert_eq!(circuit.document(), expected, "undo, seed {seed}");
        }
        for expected in states.iter().skip(1) {
            assert!(cx.update(|cx| circuit.redo(cx)), "seed {seed}");
            assert_eq!(circuit.document(), expected, "redo, seed {seed}");
        }
    }
    assert!(controlled > 2000, "too few controlled gates exercised: {controlled}");
}

/// Writes the figures and programs of every gallery into `$QCD_GALLERY`, with a
/// contact sheet. Run with `--ignored` to look at them.
#[test]
#[ignore]
fn write_control_galleries() {
    use crate::figure_export::{FigureFormat, RasterBackground, RasterOptions, figure_size, render_figure};

    let _guard = lock_ids();
    let directory = std::path::PathBuf::from(std::env::var("QCD_GALLERY").expect("set QCD_GALLERY"));
    let options = RasterOptions { scale: 1.5, background: RasterBackground::WHITE, ..RasterOptions::default() };
    let mut sheet = Vec::new();
    for (name, document) in galleries() {
        let labels = test_circuits::labels(&document);
        let svg = crate::svg_export::write_svg_with_connectors(&document, &labels.gates, &labels.wires, &labels.connectors).unwrap();
        std::fs::write(directory.join(format!("{name}.svg")), &svg).unwrap();
        std::fs::write(directory.join(format!("{name}.png")), render_figure(&svg, FigureFormat::Png, &options).unwrap()).unwrap();
        let tikz = crate::tikz_export::write_tikz(&document, &labels.gates, &labels.wires, &labels.connectors).unwrap();
        std::fs::write(directory.join(format!("{name}-tikz.tex")), tikz).unwrap();
        let quantikz = crate::quantikz_export::export_quantikz(&document).unwrap();
        std::fs::write(
            directory.join(format!("{name}-quantikz.tex")),
            format!("\\documentclass[border=4pt]{{standalone}}\n\\usepackage{{amsmath}}\n\\usepackage{{tikz}}\n\\usetikzlibrary{{quantikz2}}\n\\begin{{document}}\n{quantikz}\\end{{document}}\n"),
        )
        .unwrap();
        std::fs::write(directory.join(format!("{name}.qcd")), serde_json::to_string(&Project::capture(&document)).unwrap()).unwrap();
        sheet.push((name, svg));
    }
    // Contact sheets: figures in two columns, each under its name.
    for (page, figures) in sheet.chunks(8).enumerate() {
        let (mut body, mut y, mut width) = (String::new(), 0.0f32, 0.0f32);
        for row in figures.chunks(2) {
            let (mut x, mut height) = (0.0f32, 0.0f32);
            for (name, svg) in row {
                let (w, h) = figure_size(svg).unwrap();
                let inner = &svg[svg.find("<svg").unwrap()..];
                body.push_str(&format!(r#"<text x="{x}" y="{}" font-size="18" fill="red">{name}</text>"#, y + 18.0));
                body.push_str(&format!(r#"<g transform="translate({x} {})">{inner}</g>"#, y + 24.0));
                x += w.max(200.0) + 30.0;
                height = height.max(h);
            }
            width = width.max(x);
            y += height + 40.0;
        }
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{y}" viewBox="0 0 {width} {y}">{body}</svg>"#);
        let png = render_figure(&svg, FigureFormat::Png, &RasterOptions { scale: 1.0, background: RasterBackground::WHITE, ..options }).unwrap();
        std::fs::write(directory.join(format!("sheet-{}.png", page + 1)), png).unwrap();
    }
}

/// Mixed and asymmetric cases for comparing unitaries outside the test suite.
#[test]
#[ignore]
fn write_unitary_cases() {
    let _guard = lock_ids();
    let directory = std::path::PathBuf::from(std::env::var("QCD_GALLERY").expect("set QCD_GALLERY"));
    let singles = ["H", "X", "Y", "Z", "S", "T", "Sdg", "Tdg", "Rx(0.3)", "Ry(0.7)", "Rz(1.1)"];
    let mut random = Random(0x1234_5678_9abc_def1);
    let mut cases = Vec::new();
    for number in 0..700 {
        let operation = [
            GateType::SingleQubit, GateType::SingleQubit, GateType::Swap, GateType::CZ, GateType::ControlledPhase,
            GateType::RXX, GateType::RYY, GateType::RZZ,
        ][number % 8].clone();
        let rows = 5;
        let mut document = CircuitDocument::new(rows, 1).unwrap();
        let count = if operation == GateType::SingleQubit { 1 } else { 2 };
        let label = match operation {
            GateType::SingleQubit => singles[random.below(singles.len())],
            _ => "0.9",
        };
        let id = loop {
            let operands = random.wires(rows, count);
            if let Ok(id) = document.place(operation.clone(), 0, operands, label) {
                break id;
            }
        };
        let wanted = 1 + random.below(3);
        for _ in 0..30 {
            let mut controls = document.gate(id).unwrap().added_controls().to_vec();
            controls.push(random.below(rows));
            if controls.len() <= wanted {
                let _ = document.set_controls(id, controls);
            }
        }
        let gate = document.gate(id).unwrap();
        if gate.added_controls().is_empty() {
            continue;
        }
        for wire in gate.control_wires() {
            if random.below(2) == 0 {
                document.set_control_open(id, wire, true);
            }
        }
        let gate = document.gate(id).unwrap();
        cases.push(serde_json::json!({
            "operation": gate.operation().display_name(),
            "label": gate.label,
            "operands": gate.operands(),
            "added": gate.added_controls(),
            "open": gate.open_controls(),
            "rows": rows,
            "qiskit": crate::qiskit_export::export_qiskit(&document).unwrap(),
            "qasm": crate::qasm_export::export_openqasm(&document).ok(),
        }));
    }
    std::fs::write(directory.join("unitaries.json"), serde_json::to_string(&cases).unwrap()).unwrap();
}

#[test]
fn open_rings_stay_hollow_on_a_transparent_background() {
    use crate::figure_export::{FigureFormat, RasterOptions, render_figure};

    let _guard = lock_ids();
    let mut checked = 0;
    for (name, document) in galleries() {
        let sources = test_circuits::labels(&document);
        let svg = crate::svg_export::write_svg_with_connectors(&document, &sources.gates, &sources.wires, &sources.connectors).unwrap();
        let xml = roxmltree::Document::parse(&svg).unwrap();
        let number = |node: roxmltree::Node, name: &str| node.attribute(name).unwrap().parse::<f32>().unwrap();
        let margin = crate::svg_export::EXPORT_MARGIN;
        let options = RasterOptions { scale: 4.0, margin, ..Default::default() };
        let png = render_figure(&svg, FigureFormat::Png, &options).unwrap();
        let pixels = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
        let view: Vec<f32> = xml.root_element().attribute("viewBox").unwrap().split(' ').map(|v| v.parse().unwrap()).collect();
        for ring in xml.descendants().filter(|node| node.has_tag_name("circle") && node.attribute("fill") == Some("none")) {
            let hole = (number(ring, "r") - number(ring, "stroke-width") / 2.0) * 4.0 - 1.5;
            let (cx, cy) = ((number(ring, "cx") - view[0]) * 4.0, (number(ring, "cy") - view[1]) * 4.0);
            for y in (cy - hole).floor() as u32..=(cy + hole).ceil() as u32 {
                for x in (cx - hole).floor() as u32..=(cx + hole).ceil() as u32 {
                    if (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy) < hole {
                        assert_eq!(pixels.pixel(x, y).unwrap().alpha(), 0, "{name}: ink in a ring at {cx},{cy}");
                    }
                }
            }
            checked += 1;
        }
    }
    assert!(checked > 140, "{checked}");
}

#[gpui::test]
fn the_picker_moves_one_control_and_copy_and_paste_keep_them(cx: &mut gpui::TestAppContext) {
    let _guard = lock_ids();
    let mut circuit = Circuit::default();
    circuit.set_rows(5);
    let mut id = None;
    circuit.edit(|document| id = Some(document.place(GateType::SingleQubit, 0, vec![1], "H").unwrap()));
    let id = id.unwrap();
    circuit.select_gate(id);
    let controls = |circuit: &Circuit| {
        let gate = circuit.selected_gate().unwrap();
        (gate.added_controls().to_vec(), gate.open_controls().to_vec())
    };

    assert!(circuit.control_pick_disabled_reason(1, false).is_some());
    let steps = circuit.undo_steps();
    circuit.pick_selected_control(Some(0), false);
    circuit.set_selected_control_open(0, true);
    // Single selection moves the one control, keeping it open.
    circuit.pick_selected_control(Some(3), false);
    assert_eq!(controls(&circuit), (vec![3], vec![3]));
    circuit.pick_selected_control(Some(0), true);
    assert_eq!(controls(&circuit), (vec![0, 3], vec![3]));
    assert_eq!(circuit.undo_steps(), steps + 4);
    // Picking the wire that holds the control takes it away; None takes them all.
    circuit.pick_selected_control(Some(0), true);
    assert_eq!(controls(&circuit), (vec![3], vec![3]));
    circuit.pick_selected_control(Some(0), true);

    let _ = circuit.copy_selection();
    circuit.click_empty_cell(crate::utils::Coordinate { row: 1, column: 3 });
    let _ = cx.update(|cx| circuit.paste_clipboard(cx));
    let pasted = circuit.document().gates().find(|gate| gate.column() > 0).expect("pasted");
    assert_eq!((pasted.operands(), pasted.added_controls(), pasted.open_controls()), (&[2][..], &[1, 4][..], &[4][..]));
    let _ = cx.update(|cx| circuit.duplicate_selection(cx));
    assert_eq!(circuit.document().gates().filter(|gate| gate.added_controls().len() == 2).count(), 3);

    circuit.select_gate(id);
    circuit.pick_selected_control(None, false);
    assert_eq!(controls(&circuit), (vec![], vec![]));
}

#[test]
fn qiskits_definitions_and_controlled_library_gates_are_read() {
    let _guard = lock_ids();
    // As Qiskit's OpenQASM 2 writer defines a controlled S and its open form.
    let source = "OPENQASM 2.0;\ninclude \"qelib1.inc\";\n\
        gate cs q0,q1 { t q0; cx q0,q1; tdg q1; cx q0,q1; t q1; }\n\
        gate cs_o0 q0,q1 { x q0; cs q0,q1; x q0; }\nqreg q[2];\ncs q[0],q[1];\ncs_o0 q[1],q[0];\n";
    let document = import(source, Format::OpenQasm, None).unwrap().document;
    assert_eq!(crate::import::tests::describe(&document), ["0 S 1 controls 0", "1 S 0 controls 1 open [1]"]);
    // Another definition under that name is the source's own gate.
    let own = "OPENQASM 2.0;\ninclude \"qelib1.inc\";\ngate cs a,b { cx a,b; }\nqreg q[2];\ncs q[0],q[1];\n";
    let document = import(own, Format::OpenQasm, None).unwrap().document;
    assert_eq!(crate::import::tests::describe(&document), ["0 box(cs) 0,1"]);

    let source = "from qiskit import QuantumCircuit\nfrom qiskit.circuit.library import HGate, RZZGate\n\
        qc = QuantumCircuit(4)\nqc.append(HGate().control(2, ctrl_state=1), [2, 0, 1])\n\
        qc.append(RZZGate(pi/3).control(ctrl_state=0), [0, 1, 2])\nqc.mcp(pi/4, [0, 1], 3)\n";
    let document = import(source, Format::Qiskit, None).unwrap().document;
    assert_eq!(
        crate::import::tests::describe(&document),
        ["0 H 1 controls 0,2 open [0]", "1 RZZ(pi/3) 1,2 controls 0 open [0]", "2 CP(pi/4) 1,3 controls 0"]
    );
    // Uncontrolled or unknown appends are still refused.
    for call in ["qc.append(HGate(), [0])", "qc.append(oracle.control(1), [0, 1])", "qc.append(HGate().control(2), [0, 1])"] {
        assert!(import(&format!("qc = QuantumCircuit(3)\n{call}\n"), Format::Qiskit, None).is_err(), "{call}");
    }
}

/// What `source` draws, or why it is refused.
fn read(source: &str, format: Format) -> Result<Vec<String>, String> {
    import(source, format, None)
        .map(|imported| crate::import::tests::describe(&imported.document))
        .map_err(|error| error.to_string())
}

fn qasm(body: &str) -> Result<Vec<String>, String> {
    read(&format!("OPENQASM 3.0;\ninclude \"stdgates.inc\";\n{body}"), Format::OpenQasm)
}

/// Definitions that match a library's only up to a global phase, which a
/// control would make a relative one.
#[test]
fn a_modifier_needs_a_definition_that_is_exact_including_phase() {
    let _guard = lock_ids();
    let definitions = [
        ("rz(0.5)", "gate rz(f) a { u1(f) a; }", "q[1]"),
        ("sx", "gate sx a { sdg a; h a; sdg a; }", "q[1]"),
        ("sxdg", "gate sxdg a { s a; h a; s a; }", "q[1]"),
        ("rzz(0.5)", "gate rzz(t) a,b { cx a,b; u1(t) b; cx a,b; }", "q[1], q[2]"),
        ("rxx(0.5)", "gate rxx(t) a,b { u3(pi/2,t,0) a; h b; cx a,b; u1(-t) b; cx a,b; h b; u2(-pi,pi-t) a; }", "q[1], q[2]"),
        ("iswap", "gate iswap a,b { x a; }", "q[1], q[2]"),
        ("ch", "gate ch a,b { h b; sdg b; cx a,b; h b; t b; cx a,b; t b; h b; s b; x b; s a; }", "q[1], q[2]"),
        ("oracle", "opaque oracle a;", "q[1]"),
    ];
    for (name, definition, wires) in definitions {
        for modifier in ["ctrl @ ", "negctrl @ ", "inv @ ", "ctrl @ inv @ ", "ctrl @ ctrl @ "] {
            let source = format!("{definition}\nqubit[4] q;\n{modifier}{name} q[0], {wires};");
            let found = qasm(&source);
            assert!(found.is_err(), "{source}: {found:?}");
        }
    }
    // A controlled phase with no gate is not a global one either.
    assert!(qasm("qubit q;\nctrl @ gphase(0.5) q;").is_err());
    let sub = "from qiskit import QuantumCircuit\nsub = QuantumCircuit(1)\nsub.global_phase = 0.5\nqc = QuantumCircuit(2)\nqc.append(sub.to_gate().control(1), [0, 1])\n";
    assert!(read(sub, Format::Qiskit).is_err());
    // Without a modifier the phase cannot be seen.
    let plain = "gate rz(f) a { u1(f) a; }\nqubit q;\nrz(0.5) q;";
    assert_eq!(qasm(plain), Ok(vec!["0 Rz(0.5) 0".to_string()]));
    // An exact definition keeps the modifier.
    let exact = "gate rzz(t) a,b { cx a,b; rz(t) b; cx a,b; }\nqubit[3] q;\nctrl @ rzz(0.5) q[0], q[1], q[2];";
    assert_eq!(qasm(exact), Ok(vec!["0 RZZ(0.5) 1,2 controls 0".to_string()]));
}

#[test]
fn a_definition_is_no_more_exact_than_what_it_calls() {
    let _guard = lock_ids();
    // An exact body over an inexact `rz`, and over OpenQASM 3's `U`.
    for definitions in [
        "gate rz(f) a { u1(f) a; }\ngate rzz(t) a,b { cx a,b; rz(t) b; cx a,b; }",
        "gate rzz(t) a,b { cx a,b; U(t,0,0) b; cx a,b; }",
        "gate u1(a) q { U(0,0,a) q; }\ngate rz(f) a { u1(f) a; }\ngate rzz(t) a,b { cx a,b; rz(t) b; cx a,b; }",
    ] {
        let found = qasm(&format!("{definitions}\nqubit[3] q;\nctrl @ rzz(0.5) q[0], q[1], q[2];"));
        assert!(found.is_err(), "{definitions}: {found:?}");
    }
    // A redefinition of what a library body calls, even one otherwise ignored,
    // makes the caller the source's own.
    let own = "gate sxdg a { x a; }\ngate ryy(t) a,b { sxdg a; sxdg b; cx a,b; rz(t) b; cx a,b; sx a; sx b; }\nqubit[2] q;\nryy(0.5) q[0], q[1];";
    assert_eq!(qasm(own), Ok(vec!["0 box(ryy(0.5)) 0,1".to_string()]));
    // The open form Qiskit writes takes no modifier of its own.
    let open = "gate cz_o0 a,b { x a; cz a,b; x a; }\nqubit[3] q;\n";
    assert!(qasm(&format!("{open}cz_o0 q[0], q[1];")).is_ok());
    assert!(qasm(&format!("{open}ctrl @ cz_o0 q[2], q[0], q[1];")).is_err());
}

#[test]
fn every_definition_that_would_be_drawn_is_compared() {
    let _guard = lock_ids();
    for (definition, call) in [
        ("gate ccz a,b,c { ccx a,b,c; }", "ccz q[0], q[1], q[2];"),
        ("gate csx a,b { cx a,b; }", "csx q[0], q[1];"),
        ("gate cu3(a,b,l) c,t { cx c,t; }", "cu3(1,2,3) q[0], q[1];"),
    ] {
        let found = qasm(&format!("{definition}\nqubit[3] q;\n{call}")).unwrap();
        assert!(found[0].starts_with("0 box("), "{definition}: {found:?}");
    }
    // Qiskit's own bodies are still read as the gates.
    for definitions in [
        "gate ccz a,b,c { h c; ccx a,b,c; h c; }\nqubit[3] q;\nccz q[0], q[1], q[2];",
        "gate cs a,b { t a; cx a,b; tdg b; cx a,b; t b; }\ngate csx a,b { h b; cs a,b; h b; }\nqubit[2] q;\ncsx q[0], q[1];",
        "gate cu3(p0, p1, p2) a,b { p(0.5*p2 + 0.5*p1) a; p(0.5*p2 - 0.5*p1) b; cx a,b; U((-0.5)*p0, 0, (-0.5)*p1 - 0.5*p2) b; cx a,b; U(0.5*p0, p1, 0) b; }\nqubit[2] q;\ncu3(1,2,3) q[0], q[1];",
    ] {
        let found = qasm(definitions).unwrap();
        assert!(!found[0].contains("box(") && found[0].contains("controls"), "{definitions}: {found:?}");
    }
}

#[test]
fn a_symbolic_angle_read_as_a_box_is_noted() {
    let _guard = lock_ids();
    let notes = |label: &str| {
        let source = format!("\\begin{{quantikz}}\n& \\ctrl{{1}} \\\\\n& \\gate{{{label}}}\n\\end{{quantikz}}");
        import(&source, Format::Quantikz, None).unwrap().notes
    };
    for label in [r"\theta", r"2\phi", r"\frac{\gamma}{2}", "θ/2"] {
        assert!(notes(label).iter().any(|note| note.contains("not as a phase")), "{label}");
    }
    for label in ["U", r"R_x(\theta)", r"U(\theta)", "H"] {
        assert!(notes(label).is_empty(), "{label}: {:?}", notes(label));
    }
}

#[test]
fn a_malformed_mcp_is_named() {
    let _guard = lock_ids();
    let found = read("qc = QuantumCircuit(3)\nqc.mcp(pi, [0, 1])\n", Format::Qiskit).unwrap_err();
    assert!(found.contains("This form of mcp"), "{found}");
}

#[test]
fn version_2_has_no_modifiers() {
    let _guard = lock_ids();
    for modifier in ["ctrl @ ", "negctrl @ ", "inv @ ", "inv @ inv @ ", "ctrl(1) @ "] {
        let wires = if modifier.starts_with("inv") { "q[0]" } else { "q[0], q[1]" };
        let source = format!("OPENQASM 2.0;\ninclude \"qelib1.inc\";\nqreg q[2];\n{modifier}x {wires};");
        let found = read(&source, Format::OpenQasm).unwrap_err();
        assert!(found.contains("Line 4") && found.contains("OpenQASM 2"), "{modifier}: {found}");
    }
}

#[test]
fn qelib1_names_that_are_only_right_up_to_phase_take_no_modifier() {
    let _guard = lock_ids();
    let names = [
        ("rz(0.5)", "q[1]"),
        ("sx", "q[1]"),
        ("sxdg", "q[1]"),
        ("ch", "q[1], q[2]"),
        ("rxx(0.5)", "q[1], q[2]"),
        ("rzz(0.5)", "q[1], q[2]"),
    ];
    let qelib = "include \"qelib1.inc\";\n";
    let stdgates = "include \"stdgates.inc\";\n";
    let both = [format!("{qelib}{stdgates}"), format!("{stdgates}{qelib}"), qelib.to_string()];
    for includes in &both {
        for (name, wires) in names {
            for modifier in ["ctrl @ ", "negctrl @ ", "inv @ "] {
                let target = if modifier == "inv @ " { wires.to_string() } else { format!("q[0], {wires}") };
                let source = format!("OPENQASM 3.0;\n{includes}qubit[3] q;\n{modifier}{name} {target};");
                let found = read(&source, Format::OpenQasm).unwrap_err();
                assert!(found.contains("qelib1.inc") && found.contains("Line"), "{source}: {found}");
            }
            // Unmodified, the phase cannot be seen.
            let source = format!("OPENQASM 3.0;\n{includes}qubit[3] q;\n{name} {wires};");
            assert!(read(&source, Format::OpenQasm).is_ok(), "{source}");
        }
        // The rest of the library is exact.
        let source = format!("OPENQASM 3.0;\n{includes}qubit[3] q;\nctrl @ crz(0.5) q[0], q[1], q[2];");
        assert!(read(&source, Format::OpenQasm).is_ok(), "{source}");
        // A source gate that calls such a name is no more exact.
        let source = format!(
            "OPENQASM 3.0;\n{includes}gate rzz(t) a,b {{ cx a,b; rz(t) b; cx a,b; }}\nqubit[3] q;\nctrl @ rzz(0.5) q[0], q[1], q[2];"
        );
        assert!(read(&source, Format::OpenQasm).is_err(), "{source}");
    }
    // With stdgates.inc alone, rz is exact.
    assert!(qasm("qubit[2] q;\nctrl @ rz(0.5) q[0], q[1];").is_ok());
}
