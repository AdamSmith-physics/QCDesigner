//! Barriers and slices through the importers and code exporters.

use super::{Format, Imported, import};
use crate::models::{CircuitDocument, LineKind, test_support::lock_ids};
use crate::project_file::Project;
use crate::qasm_export::export_openqasm;
use crate::qiskit_export::export_qiskit;
use crate::quantikz_export::export_quantikz;
use crate::utils::GateType;

fn ok(source: &str) -> Imported {
    import(source, Format::Auto, None).unwrap_or_else(|error| panic!("{error}\n{source}"))
}

/// Lines as `(boundary, first wire, last wire, title)`; `None` for a barrier.
fn lines(document: &CircuitDocument) -> Vec<(usize, usize, usize, Option<String>)> {
    let mut lines: Vec<_> = document
        .lines()
        .map(|line| {
            let wires = line.wires(document.rows());
            let title = (!line.is_barrier()).then(|| line.title().to_string());
            (line.boundary(), *wires.start(), *wires.end(), title)
        })
        .collect();
    lines.sort();
    lines
}

/// Gate columns, by wire 0, 1, 2.
fn gate_columns(document: &CircuitDocument) -> Vec<(usize, usize)> {
    let mut gates: Vec<_> = document.gates().map(|gate| (*gate.span().start(), gate.column())).collect();
    gates.sort();
    gates
}

fn statements(code: &str) -> Vec<&str> {
    code.lines().skip_while(|line| !(line.is_empty())).filter(|line| !line.is_empty()).collect()
}

#[test]
fn barriers_keep_gates_on_their_side() {
    // Without the barrier the second H would move to the first column.
    for source in [
        "OPENQASM 3;\nqubit[3] q;\nh q[0];\nbarrier q;\nh q[1];\n",
        "qc = QuantumCircuit(3)\nqc.h(0)\nqc.barrier()\nqc.h(1)\n",
        "qc = QuantumCircuit(3)\nqc.h(0)\nqc.barrier(0, 1, 2)\nqc.h(1)\n",
        "qc = QuantumCircuit(3)\nqc.h(0)\nqc.barrier([0, 1], 2)\nqc.h(1)\n",
    ] {
        let imported = ok(source);
        assert_eq!(gate_columns(&imported.document), [(0, 0), (1, 1)], "{source}");
        assert_eq!(lines(&imported.document), [(1, 0, 2, None)], "{source}");
        assert!(imported.notes.is_empty(), "{:?}", imported.notes);
    }
}

#[test]
fn a_barrier_on_separate_qubits_is_one_line_per_run_and_one_statement() {
    let source = "OPENQASM 3;\nqubit[5] q;\nh q[0];\nbarrier q[0], q[1], q[3];\nh q[3];\n";
    let document = ok(source).document;
    assert_eq!(lines(&document), [(1, 0, 1, None), (1, 3, 3, None)]);
    let code = export_openqasm(&document).unwrap();
    assert_eq!(statements(&code)[1..], ["h q[0];", "barrier q[0], q[1], q[3];", "h q[3];"]);
    let script = export_qiskit(&document).unwrap();
    assert!(script.contains("qc.h(0)\nqc.barrier(0, 1, 3)\nqc.h(3)\n"), "{script}");
}

#[test]
fn separate_statements_stay_separate() {
    // Disjoint and repeated barriers would merge if they shared a boundary.
    let body = ["barrier q[0];", "barrier q[1];", "barrier q[0], q[1];", "barrier q[0], q[1];"];
    let source = format!("OPENQASM 3;\nqubit[3] q;\n{}\n", body.join("\n"));
    let document = ok(&source).document;
    let code = export_openqasm(&document).unwrap();
    assert_eq!(statements(&code)[1..], body);
    assert_eq!(lines(&ok(&code).document), lines(&document));
}

#[test]
fn barriers_at_either_end_survive_and_slices_stay_out_of_code() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(2, 3).unwrap();
    document.place(GateType::SingleQubit, 1, vec![0], "H").unwrap();
    document.add_line(0, LineKind::Barrier { first: 0, last: 1 }).unwrap();
    document.add_line(5, LineKind::Barrier { first: 1, last: 1 }).unwrap();
    document.add_line(2, LineKind::Slice { title: "after H".into(), latex: false }).unwrap();
    let code = export_openqasm(&document).unwrap();
    assert_eq!(statements(&code)[1..], ["barrier q[0], q[1];", "h q[0];", "barrier q[1];"]);
    assert!(!code.contains("after H"));
    let script = export_qiskit(&document).unwrap();
    assert!(script.ends_with("qc.barrier(0, 1)\nqc.h(0)\nqc.barrier(1)\n"), "{script}");
    assert!(!script.contains("after H"));
}

#[test]
fn unread_and_conditional_barriers_are_noted() {
    let noted = |source: &str, about: &str| {
        let imported = ok(source);
        assert!(imported.notes.iter().any(|note| note.contains(about)), "{source}: {:?}", imported.notes);
        imported.document
    };
    assert_eq!(noted("OPENQASM 3;\nqubit[2] q;\nbarrier q[0:1];\nh q[0];\n", "left out").lines().count(), 0);
    assert_eq!(noted("qc = QuantumCircuit(2)\nqc.barrier(9)\nqc.h(0)\n", "left out").lines().count(), 0);
    assert_eq!(noted("qc = QuantumCircuit(2)\nqc.barrier(label='x')\nqc.h(0)\n", "Barrier labels").lines().count(), 1);
    let conditional = "OPENQASM 3;\nqubit[2] q;\nbit[1] c;\nc[0] = measure q[0];\nif (c[0]) { barrier q; x q[1]; }\n";
    assert_eq!(noted(conditional, "unconditional").lines().count(), 1);
}

#[test]
fn a_barrier_does_not_count_as_using_a_measured_qubit() {
    let document = ok("OPENQASM 3;\nqubit[2] q;\nbit[2] c;\nc[0] = measure q[0];\nbarrier q;\nh q[1];\n").document;
    let meter = document.gates().find(|gate| *gate.operation() == GateType::Measurement).unwrap();
    assert_eq!(meter.meter_output(), crate::utils::MeterOutput::Classical);
}

#[test]
fn measure_all_brings_its_barrier() {
    let document = ok("qc = QuantumCircuit(2)\nqc.h(0)\nqc.measure_all()\n").document;
    assert_eq!(lines(&document), [(1, 0, 1, None)]);
}

#[test]
fn slices_and_full_barriers_round_trip_through_quantikz() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(2, 6).unwrap();
    document.place(GateType::SingleQubit, 1, vec![0], "H").unwrap();
    document.place(GateType::CNOT, 3, vec![0, 1], "").unwrap();
    let slice = |title: &str, latex| LineKind::Slice { title: title.into(), latex };
    document.add_line(0, slice("start", false)).unwrap();
    document.add_line(2, LineKind::Barrier { first: 0, last: 1 }).unwrap();
    document.add_line(3, slice(r"\ket{\psi_1}", true)).unwrap();
    document.add_line(4, slice("50% & {more}_^~\\ $", false)).unwrap();
    document.add_line(5, slice("", false)).unwrap();
    let source = export_quantikz(&document).unwrap();
    assert!(source.contains(r"\slice{\text{start}}") && source.contains(r"\slice[style=black]{}"), "{source}");
    let imported = ok(&source);
    assert_eq!(lines(&imported.document), lines(&document), "{source}");
    let latex: Vec<_> = imported.document.lines().filter(|line| line.latex()).map(|line| line.title()).collect();
    assert_eq!(latex, [r"\ket{\psi_1}"]);
    assert_eq!(export_quantikz(&imported.document).unwrap(), source);

    // A title as long as the editor allows.
    let mut document = CircuitDocument::new(1, 3).unwrap();
    document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
    document.add_line(1, slice(&"^".repeat(crate::models::MAX_TITLE_CHARS), false)).unwrap();
    assert_eq!(lines(&ok(&export_quantikz(&document).unwrap()).document), lines(&document));
}

#[test]
fn a_hand_written_slice_is_not_a_barrier() {
    let source = "\\begin{quantikz}\n\\qw & \\gate{H}\\slice[style=black]{} & \\gate{X}\\slice{two $x$} & \\qw\n\\end{quantikz}\n";
    let imported = ok(source);
    assert_eq!(lines(&imported.document), [(1, 0, 0, Some(String::new())), (2, 0, 0, Some(r"\text{two }x".into()))]);
}

#[test]
fn lines_move_with_the_columns_quantikz_import_widens() {
    // Two results need classical wires, so a shared column splits.
    let source = concat!(
        "\\begin{quantikz}\n",
        "\\qw & \\meter{}\\slice{a} & \\ctrl[vertical wire=c]{2}\\slice{b} & \\qw \\\\\n",
        "\\qw & \\gate{H} & \\qw & \\qw \\\\\n",
        "\\qw & \\qw & \\gate{X} & \\qw\n",
        "\\end{quantikz}\n",
    );
    if let Ok(imported) = import(source, Format::Auto, None) {
        let columns: Vec<_> = imported.document.gates().map(|gate| gate.column()).collect();
        let boundaries: Vec<_> = lines(&imported.document).iter().map(|line| line.0).collect();
        assert_eq!(boundaries.len(), 2);
        assert!(columns.iter().any(|&column| column < boundaries[0]));
        assert!(boundaries[0] < boundaries[1]);
    } else {
        panic!("{:?}", import(source, Format::Auto, None).err().map(|error| error.to_string()));
    }
}

#[test]
fn quantikz_refuses_a_partial_barrier_and_draws_one_over_every_quantum_wire() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(3, 3).unwrap();
    let id = document.add_line(1, LineKind::Barrier { first: 0, last: 1 }).unwrap();
    let error = export_quantikz(&document).unwrap_err().to_string();
    assert!(error.contains("Barrier at column 2, wire 3"), "{error}");
    // A wire that is always classical has no qubit to leave out.
    document.set_wire_classical(2, true);
    assert!(export_quantikz(&document).unwrap().contains(r"\slice[style=black]{}"));
    document.set_line(id, 1, LineKind::Barrier { first: 0, last: 0 }).unwrap();
    document.add_line(1, LineKind::Barrier { first: 1, last: 1 }).unwrap();
    assert!(export_quantikz(&document).is_ok(), "two barriers that cover every wire between them");
}

#[test]
fn project_files_keep_lines_from_version_17() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(3, 4).unwrap();
    document.add_line(0, LineKind::Barrier { first: 1, last: 2 }).unwrap();
    document.add_line(4, LineKind::Slice { title: "x^2".into(), latex: true }).unwrap();
    let bytes = Project::capture(&document).to_bytes().unwrap();
    let reopened = Project::from_bytes(&bytes).unwrap();
    assert_eq!(Project::capture(&reopened), Project::capture(&document));
    assert_eq!(lines(&reopened), lines(&document));

    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let rejected = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut value = value.clone();
        change(&mut value);
        let result = Project::from_bytes(&serde_json::to_vec(&value).unwrap());
        assert!(result.is_err(), "{value}");
    };
    rejected(&|value| value["version"] = 15.into());
    rejected(&|value| value["lines"][0]["boundary"] = 5.into());
    rejected(&|value| value["lines"][0]["last_wire"] = 3.into());
    rejected(&|value| value["lines"][0]["first_wire"] = usize::MAX.into());
    rejected(&|value| value["lines"][1]["title"] = "a\nb".into());
    rejected(&|value| value["lines"][1]["kind"] = "other".into());
    rejected(&|value| {
        let line = value["lines"][0].clone();
        value["lines"].as_array_mut().unwrap().push(line);
    });
}
