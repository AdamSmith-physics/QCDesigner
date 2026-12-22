//! Importer tests: samples of the kind found in textbooks and tutorials, our
//! exporters' golden files, and malformed input.

use super::*;
use crate::models::CircuitDocument;
use crate::utils::{GateType, MeterOutput};

/// One line per gate, by column then top wire: `column name wires` with the
/// label, `->row` for a routed result, `if row` or `unless row` for a condition
/// and `open [..]` for open controls.
pub(crate) fn describe(document: &CircuitDocument) -> Vec<String> {
    let mut gates: Vec<_> = document.gates().collect();
    gates.sort_by_key(|gate| (gate.column(), gate.operands().iter().copied().min()));
    gates
        .iter()
        .map(|gate| {
            let name = match gate.operation() {
                GateType::SingleQubit => gate.label.clone(),
                GateType::Measurement => match gate.meter_output() {
                    MeterOutput::Classical => "M/c".into(),
                    MeterOutput::End => "M/end".into(),
                    MeterOutput::Quantum => "M".into(),
                },
                GateType::Reset => "reset".into(),
                GateType::CNOT => "CNOT".into(),
                GateType::CZ => "CZ".into(),
                GateType::Swap => "SWAP".into(),
                GateType::ControlledPhase => format!("CP({})", gate.label),
                GateType::RXX => format!("RXX({})", gate.label),
                GateType::RYY => format!("RYY({})", gate.label),
                GateType::RZZ => format!("RZZ({})", gate.label),
                _ => format!("box({})", gate.label),
            };
            let wires: Vec<String> = gate.operands().iter().map(ToString::to_string).collect();
            let mut text = format!("{} {name} {}", gate.column(), wires.join(","));
            if !gate.added_controls().is_empty() {
                let controls: Vec<String> = gate.added_controls().iter().map(ToString::to_string).collect();
                text.push_str(&format!(" controls {}", controls.join(",")));
            }
            if let Some(row) = gate.result_wire() {
                text.push_str(&format!(" ->{row}"));
            }
            if let Some(row) = document.condition_wire(gate) {
                let word = if gate.condition_open() { "unless" } else { "if" };
                text.push_str(&format!(" {word} {row}"));
            }
            if !gate.open_controls().is_empty() {
                text.push_str(&format!(" open {:?}", gate.open_controls()));
            }
            text
        })
        .collect()
}

fn ok(source: &str, format: Format) -> Imported {
    match import(source, format, None) {
        Ok(imported) => imported,
        Err(error) => panic!("{error}\n{source}"),
    }
}

fn gates(source: &str) -> Vec<String> {
    describe(&ok(source, Format::Auto).document)
}

fn error(source: &str, format: Format) -> ImportError {
    match import(source, format, None) {
        Ok(imported) => panic!("imported {:?}\n{source}", describe(&imported.document)),
        Err(error) => error,
    }
}

/// The error of an OpenQASM 3 program over `qubit[3] q; bit[2] c;`, whose first
/// statement is on line 3.
fn qasm_error(body: &str) -> ImportError {
    error(&format!("OPENQASM 3.0;\nqubit[3] q; bit[2] c;\n{body}\n"), Format::OpenQasm)
}

#[track_caller]
fn refused(body: &str, line: usize, about: &str) {
    let error = qasm_error(body);
    assert_eq!(error.line, Some(line), "{body}: {error}");
    assert!(error.message.contains(about), "{body}: {error}");
}

#[test]
fn a_textbook_openqasm_2_program() {
    let source = r#"
// Deutsch-Jozsa style example
OPENQASM 2.0;
include "qelib1.inc";
qreg q[3];
creg c[3];
h q;            // broadcast
barrier q;
cx q[0],q[2];
ccx q[0], q[1], q[2];
u1(pi/4) q[1];
measure q -> c;
"#;
    let imported = ok(source, Format::Auto);
    assert_eq!(
        describe(&imported.document),
        ["0 H 0", "0 H 1", "0 H 2", "1 CNOT 0,2", "2 CNOT 0,1,2", "3 M/c 0", "3 P(pi/4) 1", "3 M/c 2", "4 M/c 1"]
    );
    assert_eq!(imported.document.rows(), 3);
    // The barrier is read, so nothing is said about it.
    assert!(!imported.notes.iter().any(|note| note.contains("arrier")), "{:?}", imported.notes);
    assert_eq!(imported.document.lines().count(), 1);
}

#[test]
fn teleportation_in_openqasm_3_routes_the_bits_conditions_read() {
    let source = r#"
OPENQASM 3;
include "stdgates.inc";
qubit[3] q;
bit[2] c;
/* prepare a Bell pair,
   then teleport q[0] */
h q[1];
cx q[1], q[2];
cx q[0], q[1];
h q[0];
c[0] = measure q[0];
c[1] = measure q[1];
if (c[1]) x q[2];
if (c[0] == 1) {
    z q[2];
}
"#;
    assert_eq!(
        gates(source),
        [
            "0 H 1",
            "1 CNOT 1,2",
            "2 CNOT 0,1",
            "3 H 0",
            "3 M/c 1 ->4",
            "4 M/c 0 ->3",
            "5 X 2 if 4",
            "6 Z 2 if 3",
        ]
    );
}

#[test]
fn several_registers_single_qubits_and_bit_initialisers() {
    let source = "qubit a;\nqubit[2] b;\nbit m = measure a;\nbit[2] n = measure b;\nif (m) x b[-1];\nif(n[0]==true) y b[0];";
    // m and n[0] are read, so each gets a classical wire; n[1] stays a plain meter.
    let imported = ok(source, Format::OpenQasm);
    assert_eq!(imported.document.rows(), 5);
    // A gate after a measurement on the same qubit keeps the wire quantum.
    assert_eq!(describe(&imported.document), ["0 M/c 0 ->3", "1 M 1 ->4", "2 M 2", "3 X 2 if 3", "4 Y 1 if 4"]);
}

#[test]
fn a_qasm2_condition_on_a_one_bit_register_and_a_reused_qubit() {
    let source = "OPENQASM 2.0;\nqreg q[2];\ncreg c0[1];\nmeasure q[0] -> c0[0];\nif(c0==1) x q[1];\nreset q[0];\nh q[0];";
    assert_eq!(gates(source), ["0 M 0 ->2", "1 reset 0", "1 X 1 if 2", "2 H 0"].map(String::from).to_vec());
}

#[test]
fn every_standard_gate_and_modifier() {
    let source = r#"
qubit[4] q;
x q[0]; y q[0]; z q[0]; s q[0]; sdg q[0]; t q[0]; tdg q[0];
rx(pi/2) q[1]; ry(-pi / 4) q[1]; rz(2*π) q[1]; p(0.5) q[1];
cp(pi/8) q[0], q[1]; cu1(1e-3) q[2], q[3];
rxx(0.1) q[0], q[1]; ryy(0.2) q[2], q[3]; rzz(theta) q[0], q[1];
swap q[0], q[3]; cz q[1], q[2];
ctrl @ x q[0], q[1];
ctrl(2) @ x q[0], q[1], q[2];
ctrl @ cx q[0], q[1], q[2];
ctrl @ z q[0], q[1];
ctrl @ p(pi) q[2], q[3];
inv @ s q[3];
CX q[2], q[3];
"#;
    let found = gates(source);
    let names: Vec<&str> = found.iter().map(|line| line.split_once(' ').unwrap().1).collect();
    for expected in [
        "X 0", "Y 0", "Z 0", "S 0", "S† 0", "T 0", "T† 0", "Rx(pi/2) 1", "Ry(-pi/4) 1", "Rz(2*π) 1", "P(0.5) 1",
        "CP(pi/8) 0,1", "CP(1e-3) 2,3", "RXX(0.1) 0,1", "RYY(0.2) 2,3", "RZZ(theta) 0,1", "SWAP 0,3", "CZ 1,2",
        "CNOT 0,1", "CNOT 0,1,2", "CZ 0,1", "CP(pi) 2,3", "S† 3", "CNOT 2,3",
    ] {
        assert!(names.contains(&expected), "{expected}: {found:?}");
    }
    // Rotation labels are what the Qiskit exporter reads back.
    let document = ok("qubit q; rx(pi/2) q;", Format::OpenQasm).document;
    assert!(crate::qiskit_export::export_qiskit(&document).unwrap().contains("qc.rx(1.5707963267948966, 0)"));
}

#[test]
fn unknown_and_custom_gates_become_labelled_boxes() {
    let source = r#"
OPENQASM 2.0;
include "qelib1.inc";
gate oracle(a) x, y { cx x, y; rz(a) y; }
opaque magic q;
qreg q[3];
oracle(pi) q[0], q[2];
magic q[1];
sx q[0];
cy q[0], q[1];
H q[2];
"#;
    let imported = ok(source, Format::Auto);
    assert_eq!(
        describe(&imported.document),
        ["0 box(oracle(pi)) 0,2", "1 √X 0", "1 magic 1", "1 H gate 2", "2 Y 1 controls 0"]
    );
    assert!(imported.notes.iter().any(|note| note.contains("\"oracle\"")), "{:?}", imported.notes);
}

#[test]
fn program_order_is_kept_on_shared_wires_and_bits() {
    // The second measurement into c[0] must stay after the condition on the first.
    let source = "qubit[3] q; bit c;\nc = measure q[0];\nif (c) x q[1];\nc = measure q[2];\nh q[1];";
    assert_eq!(gates(source), ["0 M/c 0 ->3", "1 X 1 if 3", "2 H 1", "2 M/c 2 ->3"]);
    // A gate on a crossed wire may share earlier columns, not the span's.
    let source = "qubit[3] q;\nh q[0];\ncx q[0], q[2];\nx q[1];";
    assert_eq!(gates(source), ["0 H 0", "0 X 1", "1 CNOT 0,2"]);
}

#[test]
fn refusals_name_the_line_and_construct() {
    refused("for int i in [0:2] { h q[i]; }", 3, "\"for\"");
    refused("h q[0];\ndef f(qubit a) { h a; }", 4, "\"def\"");
    refused("const int n = 2;", 3, "\"const\"");
    refused("negctrl @ u3(1, 2, 3) q[0], q[1];", 3, "modifier");
    refused("negctrl @ oracle q[0], q[1];", 3, "modifier");
    refused("c[0] = measure q[0];\nif (c != 1) x q[1];", 4, "whole register");
    refused("if (c[0]) x q[1];", 3, "no measurement");
    refused("c[0] = measure q[0];\nif (c[0]) reset q[1];", 4, "measurement or Reset");
    refused("c[0] = measure q[0];\nif (c[0]) { x q[1]; } else { z q[1]; }", 4, "else");
    refused("ctrl @ u(1, 2, 3) q[0], q[1];", 3, "modifier");
    refused("pow(2) @ x q[0];", 3, "pow");
    refused("include \"other.inc\";", 3, "stdgates");
    refused("h r[0];", 3, "not a declared");
    refused("h q[3];", 3, "outside");
    refused("h q[-4];", 3, "outside");
    refused("cx q[0], q[0];", 3, "same qubit twice");
    refused("cx q[0];", 3, "number of qubits");
    refused("rx q[0];", 3, "angle");
    refused("rx(\"a\") q[0];", 3, "angle");
    refused("h $0;", 3, "Physical");
    refused("h q[0]", 3, "Expected");
    refused("c[0] = 1;", 3, "measurement");
    refused("qubit[2] q;", 3, "twice");
    refused("measure q -> c;", 3, "differ in number");
    refused("/* open", 3, "never closed");
    refused("h q[0]);", 3, "bracket");
}

#[test]
fn huge_and_hostile_input_is_refused_without_panicking() {
    for source in [
        "qubit[101] q;",
        "qubit[99999999999999999999999999] q;",
        "qubit[18446744073709551615] q; qubit[2] r;",
        "qreg q[0];",
        "qubit q; bit[4294967295] c;",
        "qubit[100] q; bit c; c = measure q[0]; if (c) x q[1];",
        "qubit q; ctrl(18446744073709551615) @ x q;",
        "qubit q; ctrl(101) @ ctrl(101) @ x q;",
    ] {
        error(source, Format::OpenQasm);
    }
    let many = format!("qubit[100] q;\n{}", "h q;\n".repeat(100_000));
    assert!(error(&many, Format::OpenQasm).message.contains("too large"));
    let wide = format!("qubit[100] q;\n{}", "h q[0];\n".repeat(600));
    assert!(error(&wide, Format::OpenQasm).message.contains("grid cells"));
    let huge = "x".repeat(MAX_SOURCE_BYTES + 1);
    assert!(error(&huge, Format::OpenQasm).message.contains("larger than"));
    // Deep nesting must not recurse.
    for open in ["(", "[", "{"] {
        error(&format!("qubit q; rx({} q;", open.repeat(200_000)), Format::OpenQasm);
        error(&format!("qubit q; gate g a {}", "{".repeat(200_000)), Format::OpenQasm);
    }
    error(&format!("qubit q; bit c; c = measure q; {} x q;", "if (c) ".repeat(20_000)), Format::OpenQasm);
    error(&format!("qubit q; bit c; {}", "if (c) { ".repeat(20_000)), Format::OpenQasm);
    for empty in ["", "   \n\t", "OPENQASM 3.0;", "// only a comment"] {
        error(empty, Format::OpenQasm);
    }
    error("hello, world", Format::Auto);
}

/// Every prefix and a few manglings of a program end in a result, not a panic.
pub(super) fn survives_mangling(source: &str, format: Format) {
    let chars: Vec<char> = source.chars().collect();
    for end in 0..chars.len() {
        let _ = import(&chars[..end].iter().collect::<String>(), format, None);
    }
    for at in (0..chars.len()).step_by(3) {
        for junk in ["", "(", ")", "{", "}", "[", "\"", "é≠\u{1F600}", "-1", "999999999999999999999", "\\", "&", "'''"] {
            let mut mangled: String = chars[..at].iter().collect();
            mangled.push_str(junk);
            mangled.extend(&chars[at + 1..]);
            let _ = import(&mangled, format, None);
        }
    }
}

#[test]
fn mangled_openqasm_never_panics() {
    survives_mangling(
        "OPENQASM 3.0;\ninclude \"stdgates.inc\";\nqubit[3] q;\nbit[2] c;\ngate g(a) x { rz(a) x; }\nctrl(2) @ x q[0], q[1], q[-1];\ng(pi/2) q;\nc[0] = measure q[0];\nif (c[0] == 1) { x q[1]; }\nmeasure q[1] -> c[1]; /* end */",
        Format::OpenQasm,
    );
}

#[test]
fn a_large_valid_program_imports_quickly() {
    let body: String = (0..MAX_GATES).map(|i| format!("h q[{}];\n", i % 20)).collect();
    let started = std::time::Instant::now();
    let imported = ok(&format!("qubit[20] q;\n{body}"), Format::OpenQasm);
    assert_eq!(imported.document.gates().count(), MAX_GATES);
    assert!(started.elapsed() < std::time::Duration::from_secs(20), "{:?}", started.elapsed());
    let over = format!("qubit[20] q;\n{body}h q[0];");
    assert!(error(&over, Format::OpenQasm).message.contains("gates"));
}

fn golden(folder: &str, extension: &str) -> Vec<(String, String)> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(folder);
    let mut files: Vec<_> = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|found| found == extension))
        .map(|path| {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read_to_string(path).unwrap())
        })
        .collect();
    files.sort();
    assert!(files.len() >= 5);
    files
}

/// The program without comments and the lines that depend on wire positions.
fn code(source: &str, comment: &str) -> Vec<String> {
    source.lines().filter(|line| !line.starts_with(comment) && !line.is_empty()).map(str::to_string).collect()
}

/// The statements acting on each qubit, in order. Independent gates may be
/// listed in another order after an import, which this ignores.
fn per_qubit(lines: &[String], uses: impl Fn(&str, usize) -> bool) -> Vec<Vec<String>> {
    (0..8).map(|i| lines.iter().filter(|line| uses(line, i)).cloned().collect()).collect()
}

/// Whether a Qiskit call has `qubit` among its whole-number arguments.
fn qiskit_uses(line: &str, qubit: usize) -> bool {
    let arguments = line.split_once('(').map_or("", |(_, rest)| rest);
    arguments.split([',', '(', ')', '[', ']']).any(|part| part.trim().parse() == Ok(qubit))
}

#[test]
fn golden_openqasm_files_import_and_export_the_same_program() {
    for (name, source) in golden("qasm", "qasm") {
        // An empty circuit has no registers, so there is nothing to import.
        if name == "empty" {
            continue;
        }
        let imported = ok(&source, Format::Auto);
        let exported = crate::qasm_export::export_openqasm(&imported.document).unwrap();
        let mut expected = code(&source, "//");
        if name == "measured" {
            // Exception: two measurements share a bit that no condition reads, so
            // each becomes a plain meter with its own bit.
            expected = expected
                .iter()
                .map(|line| line.replace("bit[1] c;", "bit[2] c;").replace("c[0] = measure q[1];", "c[1] = measure q[1];"))
                .collect();
        }
        let exported = code(&exported, "//");
        if name == "reset_and_end" || name == "supported_gates" {
            // Exception: independent gates that now share a column are listed in
            // another order.
            let uses = |line: &str, i| line.contains(&format!("q[{i}]"));
            assert_eq!(per_qubit(&exported, uses), per_qubit(&expected, uses), "{name}");
            assert_eq!(exported.len(), expected.len(), "{name}");
        } else {
            assert_eq!(exported, expected, "{name}");
        }
    }
}

fn qiskit_error(body: &str) -> ImportError {
    error(&format!("from qiskit import QuantumCircuit\nqc = QuantumCircuit(3, 2)\n{body}\n"), Format::Qiskit)
}

#[track_caller]
fn qiskit_refused(body: &str, line: usize, about: &str) {
    let error = qiskit_error(body);
    assert_eq!(error.line, Some(line), "{body}: {error}");
    assert!(error.message.contains(about), "{body}: {error}");
}

#[test]
fn a_tutorial_qiskit_script_with_simulation_around_it() {
    let source = r#"
%matplotlib inline
import numpy as np
from qiskit import QuantumCircuit, transpile
from qiskit_aer import AerSimulator

"""Bell state, then some extras."""
n = 3
qc = QuantumCircuit(n, n)
qc.h(0)                      # superposition
qc.cx(0, 1); qc.barrier()
qc.rz(np.pi / 4, 2)
qc.cp(
    math.pi/2,
    1,
    2,
)
qc.measure([0, 1], [0, 1])
print(qc)
qc
display(qc)
qc.draw(output='mpl')
sim = AerSimulator()
compiled = transpile(qc, sim)
counts = sim.run(compiled, shots=1024).result().get_counts()
print(f"counts: {counts}")
"#;
    let imported = ok(source, Format::Auto);
    assert_eq!(
        describe(&imported.document),
        ["0 H 0", "1 CNOT 0,1", "2 M/c 0", "2 Rz(pi/4) 2", "3 CP(pi/2) 1,2", "4 M/c 1"]
    );
    assert_eq!(imported.document.lines().count(), 1);
}

#[test]
fn qiskit_registers_lists_ranges_and_if_test() {
    let source = r#"
from qiskit import QuantumCircuit, QuantumRegister, ClassicalRegister
qr = QuantumRegister(3, name="q")
anc = QuantumRegister(1, 'a')
cr = ClassicalRegister(1, "c")
qc = QuantumCircuit(qr, anc, cr)
qc.h(range(3))
qc.cx(qr[0], [qr[1], qr[2]])
qc.mcx([0, 1, 2], anc[0])
qc.measure(anc, cr)
with qc.if_test((cr, 1)):
    qc.x(qr[-1])
    qc.z(qc.qubits[0])
with qc.if_test((cr[0], True)): qc.y(1)
qc.s(1).c_if(cr, 1)
"#;
    assert_eq!(
        gates(source),
        [
            "0 H 0", "0 H 1", "0 H 2", "1 CNOT 0,1", "2 CNOT 0,2", "3 CNOT 0,1,2,3", "4 M/c 3 ->4", "5 X 2 if 4",
            "6 Z 0 if 4", "7 Y 1 if 4", "8 S 1 if 4",
        ]
    );
}

#[test]
fn qiskit_common_methods_and_boxes() {
    let source = "qc = QuantumCircuit(3)\nqc.p(pi/8, [0, 1])\nqc.sx(0)\nqc.u(theta, 0, np.pi**2, 1)\nqc.cswap(0, 1, 2)\nqc.ccx(0,1,2,ctrl_state='11')\nqc.id(2)\nqc.reset(0)\nqc.measure_all()";
    assert_eq!(
        gates(source),
        [
            "0 P(pi/8) 0", "0 P(pi/8) 1", "1 √X 0", "1 U(theta, 0, pi^2) 1", "2 SWAP 1,2 controls 0",
            "3 CNOT 0,1,2", "4 reset 0", "4 I 2", "5 M/c 0", "5 M/c 1", "5 M/c 2",
        ]
    );
    let empty = ok("qc = QuantumCircuit(2)", Format::Qiskit).document;
    assert_eq!((empty.rows(), empty.gates().count()), (2, 0));
}

#[test]
fn qiskit_refusals_name_the_line_and_construct() {
    qiskit_refused("for i in range(3):\n    qc.h(i)", 3, "\"for\"");
    qiskit_refused("qc.h(0)\ndef f(c):\n    c.x(0)", 4, "\"def\"");
    qiskit_refused("if True: qc.h(0)", 3, "\"if\"");
    qiskit_refused("while x:\n    pass", 3, "\"while\"");
    qiskit_refused("qc.compose(other, inplace=True)", 3, "keyword");
    qiskit_refused("qc.compose(other)", 3, "compose");
    qiskit_refused("qc.append(HGate(), [0])", 3, "append");
    qiskit_refused("qc.initialize([1, 0], 0)", 3, "initialize");
    qiskit_refused("other = QuantumCircuit(1)", 3, "second circuit");
    qiskit_refused("qc = qc.compose(x)", 3, "second circuit");
    qiskit_refused("alias = qc", 3, "Using the circuit");
    qiskit_refused("add_layer(qc)", 3, "Using the circuit");
    qiskit_refused("[qc.h(i) for i in range(3)]", 3, "Using the circuit");
    qiskit_refused("print(qc.x(0))", 3, "Using the circuit");
    qiskit_refused("qc.data.pop()", 3, "Using the circuit");
    qiskit_refused("qc &= other", 3, "Changing the circuit");
    qiskit_refused("b = qc.copy()\nb.h(0)", 4, "another circuit");
    qiskit_refused("exec('qc.h(0)')", 3, "exec");
    qiskit_refused("    qc.h(0)", 3, "Indented");
    qiskit_refused("qc.h(i)", 3, "qubit argument");
    qiskit_refused("qc.h(3)", 3, "outside");
    qiskit_refused("qc.h(range(1000000000000))", 3, "outside");
    qiskit_refused("qc.h(-4)", 3, "outside");
    qiskit_refused("qc.cx(1, 1)", 3, "same qubit twice");
    qiskit_refused("qc.cx([0, 1], [0, 1, 2])", 3, "differ in number");
    qiskit_refused("qc.rx(0)", 3, "missing");
    qiskit_refused("qc.rx(angles[0], 0)", 3, "angle");
    qiskit_refused("qc.cu(1, 2, 3, 4, 0, 1, ctrl_state=0)", 3, "labelled box");
    qiskit_refused("qc.cx(0, 1, ctrl_state=2)", 3, "ctrl_state");
    qiskit_refused("qc.ccx(0, 1, 2, ctrl_state='1')", 3, "ctrl_state");
    qiskit_refused("qc.h(0, ctrl_state=0)", 3, "ctrl_state");
    qiskit_refused("qc.measure(0, 0)\nwith qc.if_test((0, 1)) as else_:\n    qc.x(1)", 4, "\"with\"");
    qiskit_refused("qc.measure(0, 0)\nwith qc.if_test((0, 1)):\n    with qc.if_test((0, 1)):\n        qc.x(1)", 5, "nested");
    qiskit_refused("qc.measure(0, 0)\nwith qc.if_test((0, 1)):\n    qc.measure(1, 1)", 5, "measurement or Reset");
    qiskit_refused("with qc.if_test((0, 1)):\n    qc.x(1)", 4, "no measurement");
    qiskit_refused("with open('f') as f:\n    pass", 3, "\"with\"");
    qiskit_refused("qc.h(0", 3, "");
    qiskit_refused("s = 'open", 3, "never closed");
    assert!(error("x = 1", Format::Qiskit).message.contains("QuantumCircuit"));
    for huge in ["qc = QuantumCircuit(101)", "qc = QuantumCircuit(1, 99999999999999999999)", "q = QuantumRegister(10**9)\nqc = QuantumCircuit(q)"] {
        error(huge, Format::Qiskit);
    }
    let many = format!("qc = QuantumCircuit(100)\n{}", "qc.h(range(100))\n".repeat(20_000));
    assert!(error(&many, Format::Qiskit).message.contains("too large"));
    error(&format!("qc = QuantumCircuit(1)\nqc.rx({}1{}, 0)", "(".repeat(300_000), ")".repeat(300_000)), Format::Qiskit);
    error(&format!("qc = QuantumCircuit(1)\nqc.h({}0{})", "[".repeat(300_000), "]".repeat(300_000)), Format::Qiskit);
}

#[test]
fn mangled_qiskit_never_panics() {
    survives_mangling(
        "from qiskit import *\nq = QuantumRegister(3)\nc = ClassicalRegister(1)\nqc = QuantumCircuit(q, c)\nqc.h(range(2))\nqc.mcx([q[0], 1], -1, ctrl_state=3)\nqc.measure(0, c[0])\nwith qc.if_test((c, 1)):\n    qc.rz(np.pi/2, q[1])\nprint(qc.draw())\n",
        Format::Qiskit,
    );
}

#[test]
fn golden_qiskit_files_import_and_export_the_same_script() {
    for (name, source) in golden("qiskit", "py") {
        let imported = ok(&source, Format::Auto);
        let exported = crate::qiskit_export::export_qiskit(&imported.document).unwrap();
        let exported = code(&exported, "#");
        let mut expected = code(&source, "#");
        if name == "measured" {
            // Exception: as in OpenQASM, the shared unread bit becomes two.
            expected = expected
                .iter()
                .map(|line| line.replace("(2, 1)", "(2, 2)").replace("qc.measure(1, 0)", "qc.measure(1, 1)"))
                .collect();
        }
        // Angles are written back as the same numbers, so lines compare as text.
        if name == "reset_and_end" {
            // Exception: independent gates that now share a column are listed in
            // another order.
            assert_eq!(per_qubit(&exported, qiskit_uses), per_qubit(&expected, qiskit_uses), "{name}");
            assert_eq!(exported.len(), expected.len(), "{name}");
        } else {
            assert_eq!(exported, expected, "{name}");
        }
    }
}

#[test]
fn a_hand_written_quantikz_figure_in_a_document() {
    let source = r#"
\documentclass{article}
\usepackage{tikz}
\usetikzlibrary{quantikz}
\begin{document}
% \begin{quantikz} \gate{commented out} \end{quantikz}
\begin{figure}
\begin{quantikz}[row sep=0.3cm, column sep=0.4cm]
\lstick{$\ket{0}$} & \gate{H} & \ctrl{1} & \gate{U_f} \slice{$t_1$} & \qw & \meter{} \\
\lstick{$\ket{0}$} & \qw      & \targ{}  & \ctrl{1}                 & \swap{1} & \qw \rstick{out} \\
\lstick{Bob}       & \qw      & \qw      & \phase{\theta}           & \targX{} & \qw
\end{quantikz}
\end{figure}
\end{document}
"#;
    let imported = ok(source, Format::Auto);
    assert_eq!(
        describe(&imported.document),
        ["0 H 0", "1 CNOT 0,1", "2 U_f 0", "2 CP(\\theta) 1,2", "3 SWAP 1,2", "4 M 0"]
    );
    let labels: Vec<_> = imported.document.wire_labels().iter().map(|l| (l.text.as_str(), l.render_latex)).collect();
    assert_eq!(labels, [(r"\ket{0}", true), (r"\ket{0}", true), ("Bob", false)]);
    let ends: Vec<_> = imported.document.span_labels().iter().map(|l| (l.side, l.first, l.last, l.text.as_str())).collect();
    assert_eq!(ends, [(crate::models::LabelSide::Right, 1, 1, "out")]);
}

#[test]
fn quantikz_without_labels_multi_wire_gates_and_classical_wires() {
    // The label column is absent, so the first column holds gates.
    let source = r"\begin{quantikz}
\gate{H} & \ctrl{2} & \gate[2]{U} & \gate[wires=2]{V} \\
         & \control{} &           &                   \\
\gate{X} & \targ{}    & \qw       & \qw
\end{quantikz}";
    assert_eq!(gates(source), ["0 H 0", "0 X 2", "1 CNOT 0,1,2", "2 box(U) 0,1", "3 box(V) 0,1"]);
    // Bare kets in the first column, the older style.
    let source = r"\begin{quantikz} \ket{0} & \gate{H} & \meter{} & \cw \\ \ket{\psi} & \qw & \qw & \qw \end{quantikz}";
    let imported = ok(source, Format::Quantikz);
    assert_eq!(describe(&imported.document), ["0 H 0", "1 M/c 0"]);
    assert_eq!(imported.document.wire_label(1).unwrap().text, r"\ket{\psi}");
    // Teleportation with the results on their own classical wires.
    let source = r"\begin{quantikz}[wire types={q,q,q,c,c}]
\lstick{$\ket{\psi}$} & \ctrl{1} & \gate{H} & \meter{}\wire[d][3]{c} &                        &          &          \\
                      & \targ{}  &          &                        & \meter{}\wire[d][3]{c} &          &          \\
                      &          &          &                        &                        & \gate{X} & \gate{Z} \\
                      &          &          &                        &                        &          & \ctrl[vertical wire=c]{-1} \\
                      &          &          &                        &                        & \ctrl[vertical wire=c]{-2} &
\end{quantikz}";
    assert_eq!(
        gates(source),
        ["0 CNOT 0,1", "1 H 0", "2 M 0 ->3", "3 M 1 ->4", "4 X 2 if 4", "5 Z 2 if 3"]
    );
}

#[test]
fn quantikz_refusals_name_the_line_and_construct() {
    #[track_caller]
    fn refused(body: &str, line: usize, about: &str) {
        let source = format!("\\begin{{quantikz}}\n{body}\n\\end{{quantikz}}");
        let error = error(&source, Format::Quantikz);
        assert_eq!(error.line, Some(line), "{body}: {error}");
        assert!(error.message.contains(about), "{body}: {error}");
    }
    refused("& \\ocontrol{} \\wire[d][1]{q} \\\\\n& \\targ{}", 2, "vertical quantum wire");
    refused("& \\ctrl{1} \\\\\n& \\qw", 2, "nothing it can join");
    refused("& \\ctrl{2} \\\\\n& \\targ{}", 2, "outside");
    refused("& \\control{}", 2, "not joined");
    refused("& \\gate{H}\\\\\n& \\trash{}", 3, "trash");
    refused("& \\gate{H} & hello", 2, "not a quantikz command");
    refused("& \\gate{H", 2, "never closed");
    refused("& \\gate[3]{U} \\\\\n&", 2, "past the last wire");
    refused("& \\meter{} & \\setwiretype{c} & \\gate{X}", 2, "classical");
    refused("& \\gate{H} & \\setwiretype{c}", 2, "without a measurement");
    refused("& \\meter{} & \\setwiretype{c} & \\ctrl{1} \\\\\n& & & \\targ{} \\vqw{1} \\\\\n&", 3, "vqw");
    refused("& \\meter{}\\wire[d][1]{c} \\\\\n& \\meter{}", 2, "Only a gate");
    refused("\\setwiretype{c} & \\ctrl{1} \\\\\n& \\gate{X}", 2, "no earlier measurement");
    refused("& \\meter{}\\wire[d][2]{c} \\\\\n& \\gate{X} \\\\\n& \\gate{Z}\\wire[u][1]{c}", 4, "must join");
    refused("& \\meter{} & \\setwiretype{c} & \\ctrl{2} \\\\\n& & \\meter{}\\wire[u][1]{c} & \\\\\n& & & \\gate{X}", 2, "unclear which result");
    refused("& \\gate{H} & \\lstick{0}\\setwiretype{c}", 2, "without a measurement");
    refused("\\lstick{a}\\wire[d][1]{c} & \\gate{H} \\\\\n&", 2, "from a meter");
    refused("\\setwiretype{n} & \\gate{H}", 2, "hidden");
    assert!(error("\\gate{H}", Format::Quantikz).message.contains("No \""));
    assert!(error("\\begin{quantikz} & \\gate{H}", Format::Quantikz).message.contains("never closed"));
}

#[test]
fn huge_quantikz_is_refused_without_panicking() {
    for body in [
        "& \\gate{H} \\\\".repeat(200),
        "&".repeat(500_000),
        format!("\\gate{{{}", "{".repeat(500_000)),
        format!("& \\ctrl{{99999999999999999999}}"),
        format!("& \\gate[18446744073709551615]{{U}}"),
        format!("& \\gate{{{}}}", "a".repeat(10_000)),
        "& \\gate{H} ".repeat(60_000),
        format!("{}{}", " ".repeat(400_000), "x".repeat(400_000)),
    ] {
        error(&format!("\\begin{{quantikz}}{body}\\end{{quantikz}}"), Format::Quantikz);
    }
}

#[test]
fn mangled_quantikz_never_panics() {
    survives_mangling(
        "\\begin{quantikz}[wire types={q,q,c}]\n\\lstick{\\ensuremath{x}} & \\ctrl{1} & \\meter{}\\wire[d][2]{c} & \\gate[2]{U} & \\\\\n & \\targ{} & \\swap{-1} & \\arrow[r,phantom,\"{\\text{m}}\" near start] & \\gate{X}\\\\[2pt]\n & & & \\ctrl[vertical wire=c]{-1}\n\\end{quantikz}",
        Format::Quantikz,
    );
}

/// Everything Quantikz can carry, for comparing a circuit with its re-import.
/// Gates are relative to the first used column, and operands other than a
/// controlled phase's are unordered.
fn carried(document: &CircuitDocument) -> (Vec<(String, bool)>, Vec<String>) {
    let first = document.gates().map(|gate| gate.column()).min().unwrap_or(0);
    let mut gates: Vec<String> = document
        .gates()
        .map(|gate| {
            let mut wires = gate.operands().to_vec();
            let operation = match gate.operation() {
                // Every block exports as `\gate[n]`.
                GateType::TwoQubit | GateType::MultiQubit | GateType::RXX | GateType::RYY | GateType::RZZ => {
                    wires.sort_unstable();
                    "Block".to_string()
                }
                GateType::ControlledPhase => "CP".into(),
                GateType::CNOT => {
                    let controls = gate.cnot_wires().0.len();
                    wires[..controls].sort_unstable();
                    wires[controls..].sort_unstable();
                    format!("CNOT{controls}")
                }
                GateType::Toffoli => "Toffoli".into(),
                other => {
                    wires.sort_unstable();
                    format!("{other:?}")
                }
            };
            let label = match gate.operation() {
                GateType::CNOT | GateType::CZ | GateType::Swap | GateType::Measurement => String::new(),
                _ => format!("{}|{}", gate.label.trim(), gate.render_latex && !gate.label.trim().is_empty()),
            };
            let meter = (*gate.operation() == GateType::Measurement).then(|| gate.meter_output());
            let condition = document.condition_wire(gate).map(|wire| (wire, gate.condition_open()));
            let open = gate.open_controls();
            format!(
                "{} {operation} {wires:?} {label} {meter:?} {:?} {:?} {} {condition:?} {open:?}",
                gate.column() - first,
                gate.result_wire(),
                gate.result_wire().map(|_| gate.result_style()),
                gate.connector_label(),
            )
        })
        .collect();
    gates.sort();
    let wires = (0..document.rows())
        .map(|row| {
            let label = document.wire_label(row).unwrap();
            (format!("{}|{}", label.text, label.render_latex && !label.text.is_empty()), label.classical)
        })
        .collect();
    let spans = document.span_labels().iter().map(|label| format!("{label:?}"));
    gates.extend(spans);
    (wires, gates)
}

fn round_trip(name: &str, document: &CircuitDocument) {
    let source = crate::quantikz_export::export_quantikz(document).unwrap();
    let imported = match import(&source, Format::Auto, None) {
        Ok(imported) => imported,
        Err(error) => panic!("{name}: {error}\n{source}"),
    };
    assert_eq!(carried(&imported.document), carried(document), "{name}\n{source}");
}

#[test]
fn reference_circuits_survive_quantikz() {
    for (name, document) in crate::test_circuits::circuits() {
        // Toffoli and blocks that skip wires have no Quantikz export.
        if crate::quantikz_export::export_quantikz(&document).is_ok() {
            round_trip(name, &document);
        } else {
            assert_eq!(name, "every_gate");
        }
    }
}

#[test]
fn a_dense_circuit_survives_quantikz() {
    use crate::models::WireLabel;
    let mut d = CircuitDocument::new(6, 14).unwrap();
    d.set_wire_classical(4, true);
    d.set_wire_label(0, WireLabel { text: r"|0\rangle".into(), render_latex: true, classical: false });
    d.set_wire_label(1, WireLabel { text: "q_1 & co".into(), render_latex: false, classical: false });
    d.set_wire_label(4, WireLabel { text: "c".into(), render_latex: false, classical: true });
    d.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
    let latex = d.place(GateType::SingleQubit, 0, vec![1], r"R_x(\pi/2)").unwrap();
    d.set_gate_latex(latex, true);
    d.place(GateType::SingleQubit, 0, vec![2], r"a_b & 50% {x}~^\").unwrap();
    d.place(GateType::SingleQubit, 0, vec![3], "").unwrap();
    d.place_cnot(1, vec![0, 1, 2], 2, "").unwrap();
    d.place(GateType::Swap, 2, vec![3, 0], "").unwrap();
    d.place(GateType::CZ, 3, vec![2, 1], "").unwrap();
    d.place(GateType::ControlledPhase, 4, vec![3, 1], "pi/4").unwrap();
    d.place(GateType::MultiQubit, 5, vec![0, 1, 2], "U").unwrap();
    d.place_cnot(6, vec![0, 1, 2, 3], 1, "").unwrap();
    // One wire ends and restarts; another resets while live.
    let ended = d.place(GateType::Measurement, 1, vec![5], "M").unwrap();
    d.set_meter_output(ended, MeterOutput::End);
    let reset = d.place(GateType::Reset, 4, vec![5], r"|0\rangle").unwrap();
    d.set_gate_latex(reset, true);
    d.place(GateType::Reset, 7, vec![3], "1").unwrap();
    let measured = d.place(GateType::Measurement, 8, vec![2], "M").unwrap();
    d.set_meter_output(measured, MeterOutput::Classical);
    d.set_result_wire(measured, Some(4)).unwrap();
    let above = d.place(GateType::SingleQubit, 9, vec![0], "X").unwrap();
    d.set_condition_source(above, Some(measured)).unwrap();
    let below = d.place(GateType::SingleQubit, 10, vec![5], "Z").unwrap();
    d.set_condition_source(below, Some(measured)).unwrap();
    d.set_connector_label(measured, "result_1 & 2");
    d.set_connector_label(below, r#"if "yes", [1]"#);
    // A join-style result to a wire an earlier meter made classical.
    d.place(GateType::Measurement, 11, vec![3], "M").unwrap();
    let join = d.place(GateType::Measurement, 12, vec![0], "M").unwrap();
    d.set_result_wire(join, Some(3)).unwrap();
    d.set_result_style(join, crate::utils::ResultStyle::Join);
    round_trip("dense", &d);
}

#[test]
fn open_controls_and_zero_conditions_in_openqasm() {
    let source = r#"
qubit[4] q; bit c;
negctrl @ x q[0], q[1];
negctrl @ ctrl(2) @ x q[0], q[1], q[2], q[3];
ctrl @ negctrl @ x q[0], q[1], q[2];
negctrl @ z q[0], q[1];
negctrl @ z q[1], q[0];
x q[1]; negctrl @ z q[0], q[1]; x q[1];
negctrl @ p(pi/2) q[2], q[3];
c = measure q[0];
if (!c) x q[1];
if (c == 0) { y q[2]; }
if (c != 1) z q[3];
"#;
    assert_eq!(
        gates(source),
        [
            "0 CNOT 0,1 open [0]",
            "1 CNOT 0,1,2,3 open [0]",
            "2 CNOT 0,1,2 open [1]",
            "3 CZ 0,1 open [0]",
            "3 CP(pi/2) 2,3 open [2]",
            "4 CZ 1,0 open [1]",
            "5 X 1",
            "6 CZ 0,1 open [0]",
            "7 X 1",
            "8 M/c 0 ->4",
            "9 X 1 unless 4",
            "10 Y 2 unless 4",
            "11 Z 3 unless 4",
        ]
    );
}

#[test]
fn open_controls_and_zero_conditions_in_qiskit() {
    let source = r#"
qc = QuantumCircuit(4, 1)
qc.cx(0, 1, ctrl_state=0)
qc.ccx(0, 1, 2, ctrl_state='10')
qc.mcx([0, 1, 2], 3, ctrl_state=0b010)
qc.cz(0, 1, ctrl_state="0")
qc.cp(0.5, 2, 3, ctrl_state=0)
qc.measure(0, 0)
with qc.if_test((qc.clbits[0], 0)):
    qc.x(1)
qc.z(2).c_if(0, False)
"#;
    assert_eq!(
        gates(source),
        [
            "0 CNOT 0,1 open [0]",
            "1 CNOT 0,1,2 open [0]",
            "2 CNOT 0,1,2,3 open [0, 2]",
            "3 CZ 0,1 open [0]",
            "3 CP(0.5) 2,3 open [2]",
            "4 M/c 0 ->4",
            "5 X 1 unless 4",
            "6 Z 2 unless 4",
        ]
    );
}

#[test]
fn every_open_control_export_imports_and_writes_the_same_program() {
    let document = crate::test_circuits::open_controls();
    // OpenQASM export cannot write a controlled phase.
    let mut without_phase = document.clone();
    let phase = document.gates().find(|gate| *gate.operation() == GateType::ControlledPhase).unwrap().id();
    assert!(without_phase.remove(phase).is_some());
    for (comment, export) in [
        ("//", crate::qasm_export::export_openqasm(&without_phase).unwrap()),
        ("#", crate::qiskit_export::export_qiskit(&document).unwrap()),
    ] {
        let imported = ok(&export, Format::Auto).document;
        let again = if comment == "#" {
            crate::qiskit_export::export_qiskit(&imported).unwrap()
        } else {
            crate::qasm_export::export_openqasm(&imported).unwrap()
        };
        assert_eq!(code(&again, comment), code(&export, comment), "{export}");
    }
    round_trip("open_controls", &document);
}

#[test]
fn the_quantikz_documentation_teleportation_figure() {
    // Classical controls on the measured wires themselves.
    let source = r"\begin{quantikz}
\lstick{$\ket{\psi}$} & \ctrl{1} & \gate{H} & \meter{} & \setwiretype{c} & \ctrl{2} \\
\lstick{Alice}        & \targ{}  &          & \meter{} & \setwiretype{c} \ctrl{1} \\
\lstick{Bob}          &          &          &          & \gate{X}        & \gate{Z}
\end{quantikz}";
    let imported = ok(source, Format::Auto);
    assert_eq!(imported.document.rows(), 5);
    assert_eq!(
        describe(&imported.document),
        ["0 CNOT 0,1", "1 H 0", "2 M/c 0 ->3", "3 M/c 1 ->4", "4 X 2 if 4", "5 Z 2 if 3"]
    );
    let added = imported.notes.iter().filter(|note| note.contains("classical wire was added")).count();
    assert!(added >= 1, "{:?}", imported.notes);
}

#[test]
fn quantikz_connectors_straight_from_a_meter_to_a_gate() {
    let figure = |body: &str| gates(&format!("\\begin{{quantikz}}\n{body}\n\\end{{quantikz}}"));
    // Drawn from the meter, and from the gate, in the meter's own column.
    let expected = ["0 M 0 ->2", "1 X 1 if 2"];
    assert_eq!(figure("& \\meter{}\\wire[d][1]{c} \\\\\n& \\gate{X}"), expected);
    assert_eq!(figure("& \\meter{}\\vcw{1} \\\\\n& \\gate{X}"), expected);
    assert_eq!(figure("& \\meter{} \\\\\n& \\gate{X}\\wire[u][1]{c}"), expected);
    // Controls on the measured wire, with and without its type set.
    assert_eq!(figure("& \\meter{} & \\ctrl[vertical wire=c]{1} \\\\\n& & \\gate{X}"), expected);
    assert_eq!(figure("& \\meter{} & \\cw & \\cwbend{1} \\\\\n& & & \\gate{X}"), ["0 M/c 0 ->2", "2 X 1 if 2"]);
    assert_eq!(
        figure("& \\meter{} & \\setwiretype{c} \\octrl{1} \\\\\n& & \\gate{X}"),
        ["0 M/c 0 ->2", "1 X 1 unless 2"]
    );
    // A later column joined back up to the measured wire.
    assert_eq!(
        figure(
            "& \\gate{H} & \\meter{} & \\setwiretype{c} & \\\\\n& & \\meter{}\\wire[d][1]{c} & & \\\\\n& & \\gate{X} & \\gate{Z}\\wire[u][2]{c} &"
        ),
        ["0 H 0", "1 M/c 0 ->3", "2 M 1 ->4", "3 X 2 if 4", "4 Z 2 if 3"]
    );
    // One result controlling two gates needs one wire; a plain quantum
    // control after a meter stays a quantum gate.
    assert_eq!(
        figure("& \\meter{} & \\setwiretype{c}\\ctrl{1} & \\ctrl{2} \\\\\n& & \\gate{X} & \\\\\n& & & \\gate{Z}"),
        ["0 M/c 0 ->3", "1 X 1 if 3", "2 Z 2 if 3"]
    );
    assert_eq!(figure("& \\meter{} & \\ctrl{1} \\\\\n& & \\targ{}"), ["0 M 0", "1 CNOT 0,1"]);
    // Two connectors to one gate are refused.
    let same = "\\begin{quantikz}\n& \\meter{}\\wire[d][1]{c} \\\\\n& \\gate{X} \\\\\n& \\meter{}\\wire[u][1]{c}\n\\end{quantikz}";
    assert!(error(same, Format::Quantikz).message.contains("Two classical wires"));
    // No room for the added wire.
    let full = format!("\\begin{{quantikz}}\n& \\meter{{}}\\wire[d][1]{{c}} \\\\\n& \\gate{{X}}{}\n\\end{{quantikz}}", "\\\\\n& \\qw".repeat(98));
    assert!(error(&full, Format::Quantikz).message.contains("wires"));
}

#[test]
fn qiskit_integer_arithmetic_in_indices_and_ranges() {
    let source = r#"
n = 4
half = (n + 1) // 2
qc = QuantumCircuit(n, n)
qc.h(n - 1)
qc.cx(half - 2, -(-n // 2) - 1)
qc.x(range(qc.num_qubits - 2, qc.num_qubits))
qc.z(qc.qubits[2 * (n - 3)])
qc.measure(range(n - 2), range(n - 2))
"#;
    assert_eq!(gates(source), ["0 CNOT 0,1", "0 X 2", "0 H 3", "1 M/c 0", "1 M/c 1", "1 Z 2", "1 X 3"]);
    for bad in ["n / 2", "1 // 0", "9223372036854775807 + 1", "9999999999 * 9999999999", "2 ** 1", "n", "(1", "1 +", "qc.depth()"] {
        qiskit_refused(&format!("qc.h({bad})"), 3, "");
    }
    for deep in ["(".repeat(40) + "0" + &")".repeat(40), "-".repeat(90) + "1", "1+".repeat(100_000) + "0"] {
        error(&format!("qc = QuantumCircuit(2)\nqc.h({deep})"), Format::Qiskit);
    }
    qiskit_refused("for i in range(3 - 1):\n    qc.h(i)", 3, "qasm3.dumps");
}

/// Files written by Qiskit 2.6.3's `qasm2.dumps` and `qasm3.dumps`.
#[test]
fn output_of_the_qiskit_dumpers() {
    let read = |name: &str| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/import").join(name);
        std::fs::read_to_string(path).unwrap()
    };
    assert_eq!(
        gates(&read("teleport.qasm3.qasm")),
        ["0 Ry(0.7) 0", "0 H 1", "1 CNOT 1,2", "2 CNOT 0,1", "3 H 0", "3 M/c 1 ->4", "4 M/c 0 ->3", "5 X 2 if 4", "6 Z 2 if 3"]
    );
    for name in ["open_controls.qasm2.qasm", "open_controls.qasm3.qasm"] {
        assert_eq!(
            gates(&read(name)),
            [
                "0 H 0", "0 H 1", "0 H 2", "0 H 3", "1 CNOT 0,1 open [0]", "2 CZ 1,2 open [1]",
                "3 CP(0.6) 2,3 open [2]", "4 CNOT 0,1,2 open [0]", "5 CNOT 0,1,2,3 open [0, 2]",
            ],
            "{name}"
        );
    }
    assert_eq!(gates(&read("open_conditions.qasm3.qasm")), ["0 H 0", "1 M/c 0 ->2", "2 X 1 unless 2"]);
    assert_eq!(ok(&read("registers.qasm2.qasm"), Format::Auto).document.gates().count(), 7);
    let rotations = ok(&read("rotations.qasm3.qasm"), Format::Auto);
    assert_eq!(rotations.document.gates().count(), 9);
    assert!(rotations.notes.iter().any(|note| note.contains("\"rxx\" is ignored")), "{:?}", rotations.notes);
}

#[test]
fn a_look_alike_of_an_open_gate_stays_a_custom_box() {
    for definition in [
        "gate cx_o0 a, b { x a; cx b, a; x a; }",
        "gate cx_o0 a, b { x b; cx a, b; x b; }",
        "gate cx_o0 a, b { x a; cz a, b; x a; }",
        "gate cx_o0 a, b { cx a, b; }",
        "gate cx_o5 a, b { x a; cx a, b; x a; }",
    ] {
        let found = gates(&format!("qubit[2] q;\n{definition}\ncx_o0 q[0], q[1];"));
        let found_other = gates(&format!("qubit[2] q;\n{definition}\ncx_o5 q[0], q[1];"));
        assert!(found[0].contains("box") && found_other[0].contains("box"), "{definition}: {found:?}");
    }
}

#[test]
fn conditions_on_every_gate_in_openqasm() {
    let source = r#"
qubit[4] q; bit c;
c = measure q[0];
if (c) cx q[1], q[2];
if (!c) { x q[3]; cz q[1], q[2]; swap q[2], q[3]; rzz(pi/2) q[1], q[3]; }
if (c) ctrl(2) @ x q[1], q[2], q[3];
"#;
    assert_eq!(
        gates(source),
        [
            "0 M/c 0 ->4",
            "1 CNOT 1,2 if 4",
            "2 X 3 unless 4",
            "3 CZ 1,2 unless 4",
            "4 SWAP 2,3 unless 4",
            "5 RZZ(pi/2) 1,3 unless 4",
            "6 CNOT 1,2,3 if 4",
        ]
    );
}

/// One gate of every kind that both code exporters write, each conditioned on
/// one measurement, open and filled in turn.
fn conditioned_gates() -> CircuitDocument {
    let mut d = CircuitDocument::new(5, 12).unwrap();
    d.set_wire_classical(4, true);
    let meter = d.place(GateType::Measurement, 0, vec![0], "").unwrap();
    d.set_result_wire(meter, Some(4)).unwrap();
    let cnot = d.place_cnot(2, vec![1, 2, 3], 1, "").unwrap();
    let cz = d.place(GateType::CZ, 3, vec![1, 2], "").unwrap();
    d.set_control_open(cz, 1, true);
    d.set_control_open(cz, 2, true);
    let swap = d.place(GateType::Swap, 4, vec![1, 3], "").unwrap();
    let phase = d.place(GateType::ControlledPhase, 5, vec![2, 1], "pi/4").unwrap();
    let mut gates = vec![cnot, cz, swap, phase];
    for (column, operation) in [GateType::RXX, GateType::RYY, GateType::RZZ].into_iter().enumerate() {
        gates.push(d.place(operation, 6 + column, vec![1, 2], "pi/2").unwrap());
    }
    gates.push(d.place(GateType::SingleQubit, 9, vec![3], "H").unwrap());
    for (index, gate) in gates.into_iter().enumerate() {
        d.set_condition_source(gate, Some(meter)).unwrap();
        d.set_condition_open(gate, index % 2 == 1);
    }
    d
}

#[test]
fn conditions_on_every_gate_round_trip_through_all_three_formats() {
    let document = conditioned_gates();
    round_trip("conditioned", &document);

    // Qiskit writes every gate; OpenQASM has no arbitrary angles.
    let qiskit = crate::qiskit_export::export_qiskit(&document).unwrap();
    let mut without_angles = document.clone();
    for gate in document.gates().filter(|gate| gate.label.starts_with("pi")) {
        assert!(without_angles.remove(gate.id()).is_some());
    }
    let qasm = crate::qasm_export::export_openqasm(&without_angles).unwrap();
    for (comment, export, document) in [("#", qiskit, &document), ("//", qasm, &without_angles)] {
        let imported = ok(&export, Format::Auto).document;
        let again = if comment == "#" {
            crate::qiskit_export::export_qiskit(&imported).unwrap()
        } else {
            crate::qasm_export::export_openqasm(&imported).unwrap()
        };
        // Several statements in one block come back as a condition on each
        // gate: a multi-target CNOT as one per target, and a CZ with both ends
        // open as `x`, CZ, `x`. Only the block boundaries differ.
        let unwrapped = |source: &str| -> Vec<String> {
            code(source, comment)
                .into_iter()
                .filter(|line| !line.starts_with("if ") && !line.starts_with("with ") && line.trim() != "}")
                .map(|line| line.trim().to_string())
                .collect()
        };
        assert_eq!(unwrapped(&again), unwrapped(&export), "{export}");
        let conditions = imported.gates().filter(|gate| gate.condition_source().is_some()).count();
        let expected = document.gates().filter(|gate| gate.condition_source().is_some()).count();
        // One more for the multi-target CNOT, two for the CZ's flips.
        assert_eq!(conditions, expected + 3, "{export}");
    }
}

#[test]
fn quantikz_conditions_between_and_outside_multi_wire_gates() {
    let mut d = CircuitDocument::new(7, 10).unwrap();
    d.set_wire_classical(0, true);
    d.set_wire_classical(3, true);
    d.set_wire_classical(6, true);
    let mut column = 1;
    for (wire, meter_wire) in [(0, 1), (3, 2), (6, 4)] {
        let meter = d.place(GateType::Measurement, 0, vec![meter_wire], "").unwrap();
        // The measurements share column 0 only when their routes do not overlap.
        d.set_result_wire(meter, Some(wire)).unwrap();
        for open in [false, true] {
            let cnot = d.place(GateType::CNOT, column, vec![2, 4], "").unwrap();
            let cz = d.place(GateType::CZ, column + 1, vec![2, 4], "").unwrap();
            let swap = d.place(GateType::Swap, column + 2, vec![2, 4], "").unwrap();
            let phase = d.place(GateType::ControlledPhase, column + 3, vec![4, 2], "pi").unwrap();
            for gate in [cnot, cz, swap, phase] {
                d.set_condition_source(gate, Some(meter)).unwrap();
                d.set_condition_open(gate, open);
            }
            column += 4;
            d.grow_columns(column + 4);
        }
    }
    round_trip("around", &d);
}

/// The gates of a Qiskit script after `qc = QuantumCircuit(3, 2)`.
#[track_caller]
fn qiskit_gates(body: &str) -> (Vec<String>, Vec<String>) {
    let imported = ok(&format!("from math import pi\nqc = QuantumCircuit(3, 2)\n{body}\n"), Format::Qiskit);
    (describe(&imported.document), imported.notes)
}

fn has_note(notes: &[String], about: &str) -> bool {
    notes.iter().any(|note| note.contains(about))
}

#[test]
fn everything_on_a_with_line_is_inside_the_block() {
    let (found, _) = qiskit_gates("qc.measure(0, 0)\nwith qc.if_test((0, 1)): qc.x(1); qc.y(2)\nqc.z(1)");
    assert_eq!(found, ["0 M/c 0 ->3", "1 X 1 if 3", "2 Z 1", "2 Y 2 if 3"]);
    // And on each indented line.
    let (found, _) = qiskit_gates("qc.measure(0, 0)\nwith qc.if_test((0, 1)):\n    qc.x(1); qc.y(2)\nqc.z(1)");
    assert_eq!(found, ["0 M/c 0 ->3", "1 X 1 if 3", "2 Z 1", "2 Y 2 if 3"]);
    qiskit_refused("qc.measure(0, 0)\nwith qc.if_test((0, 1)):; qc.x(1)", 4, "\";\"");
    let (found, _) = qiskit_gates("qc.measure(0, 0)\nwith qc.if_test((0, 1)): qc.x(1); qc.cx(1, 2)");
    assert_eq!(found, ["0 M/c 0 ->3", "1 X 1 if 3", "2 CNOT 1,2 if 3"]);
    let (found, notes) = qiskit_gates("qc.measure(0, 0)\nwith qc.if_test((0, 1), label='a'):\n    qc.x(1)");
    assert_eq!(found, ["0 M/c 0 ->3", "1 X 1 if 3"]);
    assert!(has_note(&notes, "label"));
}

#[test]
fn text_beside_a_first_column_cell_is_never_taken_for_a_label() {
    let source = |body: &str| format!("\\begin{{quantikz}}\n{body}\n\\end{{quantikz}}");
    for body in [
        r"\gate{H}^2 & \gate{X}",
        r"\gate{Y}, & \gate{Z}",
        r"\makeebit{\Phi} & \gate{H} \\ & ",
        r"\measuretab{M} & \gate{H}",
        r"\metercw{} & \gate{X}",
        r"\inputD{M} & \gate{H}",
        r"\push{U} & \gate{X}",
        r"\permute{2,1} & \gate{H} \\ & ",
        r"\gate{H} \\ \wave & ",
        r"\gate[3]{U} \\ \linethrough \\ ",
        r"x \gate{H} & \gate{X}",
        r"\wrong & \gate{X}",
        r"{\gate{H}} & \gate{X}",
        r"$\targ{}$ & \gate{X}",
        r"\gate*{H} & \gate{X}",
        r"$ ] & \gate{X}",
        r"\gate{H}{X} & ",
    ] {
        let found = error(&source(body), Format::Quantikz);
        assert!(found.line.is_some(), "{body}: {found}");
    }
    // Plain and mathematical labels are still read.
    for label in [r"Alice", r"q_0", r"\ket{0}", r"$\ket{\psi}$", r"|0\rangle", r"\text{a \& b}", r"$\frac{1}{\sqrt{2}}$"] {
        let imported = ok(&source(&format!(r"{label} & \gate{{H}}")), Format::Quantikz);
        assert_eq!(describe(&imported.document), ["0 H 0"], "{label}");
        assert!(!imported.document.wire_label(0).unwrap().text.is_empty(), "{label}");
    }
    let escaped = ok(&source(r"\$ & \gate{H} & \gate{\$5}"), Format::Quantikz).document;
    assert_eq!(escaped.wire_label(0).unwrap().text, r"\$");
    assert_eq!(describe(&escaped), [r"0 H 0", r"1 \$5 0"]);
    // A spaced or starred row option is not a cell.
    for end in [r"\\ [2pt]", r"\\[2pt]", r"\\* [ -0.5em ]"] {
        let body = format!("\\lstick{{a}} & \\gate{{H}} {end}\n \\gate{{X}} & \\gate{{Y}}");
        assert_eq!(gates(&source(&body)), gates(&source(&body.replace(end, r"\\"))), "{end}");
        assert_eq!(gates(&source(&body)).len(), 3, "{end}");
    }
    assert!(error(&source("\\gate{H} \\\\ [x] \\gate{X}"), Format::Quantikz).message.contains("length"));
}

#[test]
fn options_on_every_symbol_are_honoured_refused_or_noted() {
    let source = |body: &str| format!("\\begin{{quantikz}}\n{body}\n\\end{{quantikz}}");
    for body in [
        r"& \swap[partial swap=\theta]{1} \\ & \targX{}",
        r"& \meter[2]{} \\ & ",
        r"& \meter[wires=2]{ZZ} \\ & ",
        r"& \meter{X}",
        r"& \ctrl{1} \\ & \phase[open]{\theta}",
        r"& \ctrl{1} \\ & \phase[style={fill=white}]{\theta}",
        r#"& \ctrl[wire style={"\theta"}]{1} \\ & \control{}"#,
        r"& \ctrl[wire style={double}]{1} \\ & \control{}",
        r"& \ctrl[vertical wire=x]{1} \\ & \control{}",
        r"& \ctrl[mystery]{1} \\ & \control{}",
        r"& \ctrl{1} \\ & \targ[open]{}",
        r"& \ctrl{1} \\ & \targ{a}",
        r"& \gate[nwires=2]{U}",
        r"& \gate[swap]{} \\ & ",
        r"& \gate[unknown=1]{U}",
        r"& \setwiretype[x]{q}",
        r"& \qw[y]",
        r"& \wire[d][1][->]{q} \\ & ",
    ] {
        let found = error(&source(body), Format::Quantikz);
        assert!(found.line.is_some(), "{body}: {found}");
    }
    let styled = ok(&source(r"& \ctrl[style={fill=red}]{1} & \gate[style={fill=blue}, label style=red]{H} & \meter[red]{} \\ & \targ[draw=blue]{} & & "), Format::Quantikz);
    assert_eq!(describe(&styled.document), ["0 CNOT 0,1", "1 H 0", "2 M 0"]);
    assert!(has_note(&styled.notes, "Styling"), "{:?}", styled.notes);
    assert_eq!(gates(&source(r"& \ctrl[style={fill=white}]{1} \\ & \targ{}")), ["0 CNOT 0,1 open [0]"]);
    assert_eq!(gates(&source(r"& \ctrl[open]{1} \\ & \targ{}")), ["0 CNOT 0,1 open [0]"]);
    // Environment options that change the circuit or how it is read.
    for options in ["ampersand replacement=\\&", "every control/.style={open}", "vertical wire=c"] {
        error(&format!("\\begin{{quantikz}}[{options}]\n\\gate{{H}}\n\\end{{quantikz}}"), Format::Quantikz);
    }
}

#[test]
fn an_angle_has_the_value_its_name_holds_at_that_point() {
    let (found, _) = qiskit_gates("theta = 0.3\nqc.rx(theta, 0)\ntheta = 2 * theta\nqc.rx(theta, 0)\nn = 3\nqc.rz(pi / n, 1)\nphi = -pi/4\nqc.ry(phi, 2)");
    assert_eq!(found, ["0 Rx(0.3) 0", "0 Rz(pi/3) 1", "0 Ry(-pi/4) 2", "1 Rx(2*0.3) 0"]);
    // A shadowed `pi` is the script's own.
    let (found, _) = qiskit_gates("pi = 3\nqc.rx(pi, 0)");
    assert_eq!(found, ["0 Rx(3) 0"]);
    let (found, _) = qiskit_gates("import numpy as np\nqc.rx(np.pi, 0)\nqc.ry(np.arccos(0.5), 0)");
    assert_eq!(found, ["0 Rx(pi) 0", "1 Ry(arccos(0.5)) 0"]);
    let (found, notes) = qiskit_gates("t = Parameter('theta')\nqc.rx(t, 0)\nqc.ry(2 * lam, 0)");
    assert_eq!(found, ["0 Rx(theta) 0", "1 Ry(2*lam) 0"]);
    assert!(has_note(&notes, "\"theta\" has no value") && has_note(&notes, "\"lam\" has no value"), "{notes:?}");
    for (body, line) in [
        ("theta = np.random.random()\nqc.rx(theta, 0)", 4),
        ("theta = 1\ntheta /= 2\nqc.rx(theta, 0)", 5),
        ("from angles import theta\nqc.rx(theta, 0)", 4),
        ("theta = 1\nfrom angles import *\nqc.rx(theta, 0)", 5),
        ("qc.rx(2^3, 0)", 3),
        ("qc.rx(f(1), 0)", 3),
        ("qc.rx(a.b, 0)", 3),
        ("qc.rx(qc.h(0), 0)", 3),
    ] {
        qiskit_refused(body, line, "");
    }
    // Growth through reassignment is bounded.
    let grown = format!("t = 1.5\n{}qc.rx(t, 0)", "t = t + t\n".repeat(200));
    qiskit_error(&grown);
}

#[test]
fn a_read_only_statement_may_not_hide_a_gate() {
    for body in [
        "qc.draw(), qc.h(0)",
        "qc.draw(qc.h(0))",
        "qc.depth() or qc.h(0)",
        "qc.copy(qc.h(0))",
        "qc.qubits.clear()",
        "qc.barrier(qc.h(0))",
        "qc.name = qc.h(0)",
        "qc.global_phase = qc.h(0)",
        "qc.name, x = 'x', qc.h(0)",
        "x[qc.h(0)] = 1",
        "print(f'{qc.h(0)}')",
        "qc.x(0, label=qc.h(0))",
        "%timeit qc.h(0)",
        "qc.data = []",
    ] {
        qiskit_refused(body, 3, "");
    }
    for (body, line) in [("qc.draw(\nqc.h(0)\nqc.cx(0, 1)", 3), ("qc.h(0)\nx = (", 4), ("qc.h([0)", 3), ("s = 'open", 3)] {
        let found = qiskit_error(body);
        assert_eq!(found.line, Some(line), "{body}: {found}");
    }
    let (found, notes) = qiskit_gates("qc.h(0)\nqc.draw('mpl').savefig('a.png')\nqc.copy().draw()\nqc.save_statevector()");
    assert_eq!(found, ["0 H 0"]);
    assert!(has_note(&notes, "Simulator"));
    for (source, format, line) in [
        ("qubit q;\nrx((1 q;\nh q;", Format::OpenQasm, 2),
        ("qubit q;\ngate g a {\nh q;", Format::OpenQasm, 2),
        ("qubit q;\nh q[0;", Format::OpenQasm, 2),
        ("\\begin{quantikz}\n\\gate{H} & {x\n\\end{quantikz}", Format::Quantikz, 2),
        ("\\begin{quantikz}\n\\gate{H} & x}\n\\end{quantikz}", Format::Quantikz, 2),
    ] {
        let found = error(source, format);
        assert_eq!(found.line, Some(line), "{source}: {found}");
    }
}

#[test]
fn a_control_joins_a_gate_box_and_a_phase_dot_differently() {
    let source = |second: &str| format!("\\begin{{quantikz}}\n& \\ctrl{{1}} \\\\\n& {second}\n\\end{{quantikz}}");
    assert_eq!(gates(&source(r"\gate{X}")), ["0 CNOT 0,1"]);
    assert_eq!(gates(&source(r"\gate{Z}")), ["0 CZ 0,1"]);
    assert_eq!(gates(&source(r"\phase{X}")), ["0 CP(X) 0,1"]);
    assert_eq!(gates(&source(r"\phase{Z}")), ["0 CP(Z) 0,1"]);
    assert_eq!(gates(&source(r"\phase{}")), ["0 CZ 0,1"]);
    for label in ["H", "U", r"R_x(\theta)"] {
        let imported = ok(&source(&format!("\\gate{{{label}}}")), Format::Quantikz);
        assert_eq!(describe(&imported.document), [format!("0 {label} 1 controls 0")]);
        assert!(!has_note(&imported.notes, "controlled box"), "{label}: {:?}", imported.notes);
    }
    for label in [r"\pi/2", "0.5"] {
        let imported = ok(&source(&format!("\\gate{{{label}}}")), Format::Quantikz);
        assert_eq!(describe(&imported.document), [format!("0 CP({label}) 0,1")]);
        assert!(has_note(&imported.notes, "controlled box"), "{label}: {:?}", imported.notes);
    }
    assert!(!has_note(&ok(&source(r"\phase{\theta}"), Format::Quantikz).notes, "controlled box"));
    // Our exporter's controlled phase comes back without a note.
    let mut document = CircuitDocument::new(2, 3).unwrap();
    document.place(GateType::ControlledPhase, 0, vec![0, 1], "pi/4").unwrap();
    let exported = crate::quantikz_export::export_quantikz(&document).unwrap();
    assert!(ok(&exported, Format::Quantikz).notes.is_empty(), "{exported}");
}

#[test]
fn chained_assignments_and_imports_replace_old_values() {
    let found = gates("n = 2\na = n = 3\nqc = QuantumCircuit(n)\nqc.h(a - 1)");
    assert_eq!(found, ["0 H 2"]);
    let found = gates("n, m = 3, 1\nn, m = m, n\nqc = QuantumCircuit(m)\nqc.h(n)");
    assert_eq!(found, ["0 H 1"]);
    for source in [
        "n = 2\nfrom consts import n\nqc = QuantumCircuit(n)",
        "n = 2\nimport n\nqc = QuantumCircuit(n)",
        "n = 2\nfrom consts import *\nqc = QuantumCircuit(n)",
        "n = 2\nn //= 2\nqc = QuantumCircuit(n)",
        "q = QuantumRegister(2)\na = q = QuantumRegister(3)\nqc = QuantumCircuit(q)",
        "qc = QuantumCircuit(1)\na = qc = 3",
        "qc = QuantumCircuit(1)\nfrom other import qc",
    ] {
        error(source, Format::Qiskit);
    }
}

#[test]
fn every_gate_on_another_circuit_is_refused() {
    for method in ["cy", "sx", "cry", "h", "append", "ecr", "unknown_method"] {
        qiskit_refused(&format!("b = qc.copy()\nb.{method}(0, 1)"), 4, "another circuit");
    }
    qiskit_refused("t = transpile(qc)\nt.draw()\nt.cry(0.1, 0, 1)", 5, "another circuit");
    qiskit_refused("u = t = qc.decompose()\nt.sx(0)", 4, "another circuit");
    qiskit_refused("other.sxdg(0)", 3, "not the circuit");
    qiskit_gates("b = qc.copy()\nb.draw()\nb.count_ops()\ncompiled = transpile(qc)\ncompiled.depth()");
}

#[test]
fn only_definitions_qiskit_writes_stand_for_our_gates() {
    let program = |definition: &str, call: &str| {
        ok(&format!("qubit[2] q;\n{definition}\n{call}"), Format::OpenQasm)
    };
    for (definition, call, expected) in [
        ("gate t a { x a; }", "t q[0];", "0 t 0"),
        ("gate iswap2 a, b { cx a, b; }", "iswap2 q[0], q[1];", "box(iswap2)"),
        ("gate phase(l) a { rx(l) a; }", "phase(pi) q[0];", "phase(pi)"),
        ("gate cx a, b { cz a, b; }", "cx q[0], q[1];", "box(cx)"),
        ("gate H a { x a; }", "H q[0];", "H gate"),
    ] {
        let imported = program(definition, call);
        let found = describe(&imported.document);
        assert!(found[0].contains(expected), "{definition}: {found:?}");
        assert!(has_note(&imported.notes, "own gate"), "{definition}");
    }
    // The open-gate spelling relies on the standard `x` and `cx`.
    let shadowed = program("gate x a { h a; }\ngate cx_o0 a, b { x a; cx a, b; x a; }", "cx_o0 q[0], q[1];");
    assert!(describe(&shadowed.document)[0].contains("box(cx_o0)"));
    error("qubit[2] q;\ngate cx_o0 a, b { x a; cx a, b; x a; }\ngate cx_o0 a, b { cz a, b; }", Format::OpenQasm);
    error("qubit q;\ngate t a { x a; }\ninv @ t q;", Format::OpenQasm);
    refused("# x q[0];", 3, "Unexpected");
    refused("rx(2^3) q[0];", 3, "exclusive or");
    ok("OPENQASM 2.0;\nqreg q[1];\nrx(2^3) q[0];", Format::OpenQasm);
    assert!(has_note(&ok("qubit q; rx(theta) q;", Format::OpenQasm).notes, "\"theta\""));
}

#[test]
fn renumbered_classical_bits_are_noted() {
    let numbered = |source: &str| has_note(&ok(source, Format::Auto).notes, "bit numbers");
    assert!(!numbered("qubit[3] q; bit[3] c; h q; c = measure q;"));
    assert!(!numbered("qc = QuantumCircuit(3, 3)\nqc.measure(range(3), range(3))"));
    assert!(numbered("qubit[2] q; bit[2] c; c[1] = measure q[0]; c[0] = measure q[1];"));
    assert!(numbered("qc = QuantumCircuit(3, 3)\nqc.measure(2, 2)"));
}

#[test]
fn dropped_labels_and_resets_in_mid_wire_are_noted() {
    let (_, notes) = qiskit_gates("qc.x(0, label='foo')");
    assert!(has_note(&notes, "label="), "{notes:?}");
    let written = ok("\\begin{quantikz}\n\\gate{H} & \\lstick{0} & \\gate{H}\n\\end{quantikz}", Format::Quantikz);
    assert!(has_note(&written.notes, "read as a Reset"), "{:?}", written.notes);
    error("\\begin{quantikz}\n\\gate{H} & \\lstick[2]{0} \\\\\n & \n\\end{quantikz}", Format::Quantikz);
    let mut document = CircuitDocument::new(1, 3).unwrap();
    document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
    document.place(GateType::Reset, 1, vec![0], "1").unwrap();
    let exported = crate::quantikz_export::export_quantikz(&document).unwrap();
    assert!(!has_note(&ok(&exported, Format::Quantikz).notes, "Reset"), "{exported}");
}

#[test]
fn common_tutorial_lines_around_a_circuit_are_still_accepted() {
    let (found, _) = qiskit_gates(
        "qc.h(list(range(2)))\nqc.mcx(list(range(2)), 2)\njob = sim.run(transpile(qc, sim), shots=100)\ncounts = job.result().get_counts(qc)\nqc.draw(output='mpl')",
    );
    assert_eq!(found, ["0 H 0", "0 H 1", "1 CNOT 0,1,2"]);
    ok("\\begin{quantikz}[slice all, row sep={0.8cm,between origins}]\n\\lstick{$\\ket{0}^{\\otimes n}$} & \\gate{H} & \\meter{$m_1$}\n\\end{quantikz}", Format::Quantikz);
}

#[test]
fn a_classical_wire_may_reach_any_row_of_a_box() {
    let source = |body: &str| format!("\\begin{{quantikz}}\n{body}\n\\end{{quantikz}}");
    // A meter's wire ending on the lower row of a box.
    let found = gates(&source("& \\gate[2]{U} & \\\\\n& & \\\\\n& \\meter{}\\wire[u][1]{c} &"));
    assert!(found.iter().any(|gate| gate.starts_with("1 box(U) 0,1 if")), "{found:?}");
    // A wire from a measured wire in a later column.
    let found = gates(&source("& & \\gate[2]{U} & \\\\\n& & & \\\\\n& \\meter{} & \\setwiretype{c}\\wire[u][1]{c} &"));
    assert!(found.iter().any(|gate| gate.contains("box(U) 0,1 if")), "{found:?}");
}

#[test]
fn a_control_chain_through_a_classical_wire() {
    let source = |first: &str, middle: &str, last: &str| {
        format!("\\begin{{quantikz}}[wire types={{q,q,c,q}}]\n& & {first} & \\\\\n& \\meter{{}}\\wire[d][1]{{c}} & & \\\\\n& & {middle} & \\\\\n& & {last} &\n\\end{{quantikz}}")
    };
    // Downwards from a filled and an open control, and upwards.
    for (first, middle, last, value) in [
        (r"\ctrl{2}", r"\ctrl{1}", r"\targ{}", "if"),
        (r"\ctrl{2}", r"\octrl{1}", r"\targ{}", "unless"),
        (r"\targ{}", r"\ctrl{-2}", r"\ctrl{-1}", "if"),
    ] {
        let found = gates(&source(first, middle, last));
        assert!(found.iter().any(|gate| gate.contains("CNOT") && gate.contains(&format!(" {value} "))), "{found:?}");
    }
    // A control that stops at the classical wire, or turns back, joins nothing.
    for (first, middle) in [(r"\ctrl{2}", r"\control{}"), (r"\ctrl{2}", r"\ctrl{-2}"), (r"\ctrl{2}", "")] {
        let found = error(&source(first, middle, ""), Format::Quantikz);
        assert!(found.message.contains("classical wire 3"), "{middle}: {found}");
    }
}

#[test]
fn a_chained_assignment_works_its_value_out_once() {
    let (found, _) = qiskit_gates("n = 2\nn = m = n + 1\nqc.rz(m, 0)\nt = 0.5\nt = u = t*2\nqc.rx(u, 1)");
    assert_eq!(found, ["0 Rz(3) 0", "0 Rx(0.5*2) 1"]);
    // One list under two names could be changed through either.
    qiskit_refused("a = b = [0, 1]\nb.reverse()\nqc.h(a)", 5, "qubit argument");
}

#[test]
fn assigning_parameters_in_place_is_refused() {
    for body in [
        "qc.assign_parameters({t: 0.3}, inplace=True)",
        "qc.assign_parameters({t: 0.3}, True)",
        "qc.assign_parameters(**options)",
        "bound = qc.assign_parameters({t: 0.3}, inplace=True)",
        "f = qc.assign_parameters",
        "print(f\"{qc.assign_parameters(v, inplace=True)}\")",
    ] {
        qiskit_refused(body, 3, "");
    }
    let (found, _) = qiskit_gates("qc.x(0)\nbound = qc.assign_parameters({t: 0.3})\nqc.assign_parameters([0.3])");
    assert_eq!(found, ["0 X 0"]);
}

#[test]
fn a_meter_labelled_with_another_basis_is_refused() {
    for label in ["$M_X$", "$M_{XX}$", "M_Y", "M_{ZZ}", "m_x", "$M_{XZ}$"] {
        error(&format!("\\begin{{quantikz}}\n\\qw & \\meter{{{label}}}\n\\end{{quantikz}}"), Format::Quantikz);
    }
    for label in ["m", "m_1", "M_1", "M_Z", "m_{ii}", "0/1"] {
        let source = format!("\\begin{{quantikz}}\n\\qw & \\meter{{{label}}}\n\\end{{quantikz}}");
        assert_eq!(gates(&source), ["0 M 0"], "{label}");
    }
}

#[test]
fn every_line_ending_ends_a_comment() {
    for (source, format) in [
        ("\\begin{quantikz}\n% first\n\\gate{H} & \\gate{X} % second\n\\end{quantikz}", Format::Quantikz),
        ("OPENQASM 2.0;\n// first\nqreg q[1];\nh q[0]; // second\nx q[0];", Format::OpenQasm),
        ("qc = QuantumCircuit(1)  # first\nqc.h(0)  # second\nqc.x(0)", Format::Qiskit),
    ] {
        for ending in ["\r", "\r\n"] {
            let imported = ok(&source.replace('\n', ending), format);
            assert_eq!(describe(&imported.document), ["0 H 0", "1 X 0"], "{ending:?} {source}");
        }
    }
    assert_eq!(error("qreg q[1];\r// c\rfoo q[5];\r", Format::OpenQasm).line, Some(3));
}

#[test]
fn parameters_are_known_by_their_own_names() {
    let (found, notes) = qiskit_gates("t = Parameter('a')\nqc.rx(t, 0)\nt = Parameter('b')\nqc.rx(t, 0)\nh = t / 2\nqc.rz(h, 1)");
    assert_eq!(found, ["0 Rx(a) 0", "0 Rz(b/2) 1", "1 Rx(b) 0"]);
    assert!(has_note(&notes, "\"b\" has no value"), "{notes:?}");
    // The note follows a symbol through a variable.
    let (_, notes) = qiskit_gates("h = w / 2\nqc.rx(h, 0)");
    assert!(has_note(&notes, "\"w\" has no value"), "{notes:?}");
    let (found, _) = qiskit_gates("g = Parameter(r'$\\gamma$')\nqc.rx(g, 0)");
    assert_eq!(found, ["0 Rx(g) 0"]);
    qiskit_refused("g = Parameter('$a$')\nqc.rx(g, 0)\ng = Parameter('$b$')\nqc.rx(g, 0)", 6, "cannot be worked out");
    qiskit_refused("g = Parameter('pi')\nqc.rx(g, 0)", 4, "cannot be worked out");
}

#[test]
fn a_string_cannot_run_the_circuit() {
    for body in [
        "f'{ qc.x(0)}'",
        "print(f'{(qc.x(0))}')",
        "print(f'{str(qc.x(0))}')",
        "print(f'{qc.x (0)}')",
        "print(f'{1 if qc.x(0) else 2}')",
        "print(f'{qc:{qc.x(0)}}')",
        "print(f\"{f'{qc.x(0)}'}\")",
        "print(f'{helper(qc)}')",
    ] {
        qiskit_refused(body, 3, "inside a string");
    }
    let (found, _) = qiskit_gates(
        "qc.x(0)\nprint(f'{qc}')\nprint(f'{qc.depth():>5} {qc.num_qubits} {qc.count_ops()[\"x\"]} {qc!r} {{qc.x}}')\nprint(f\"{qc.draw(output='text')}\")",
    );
    assert_eq!(found, ["0 X 0"]);
}

#[test]
fn decoration_takes_no_more_arguments_than_it_has() {
    for cell in [r"\slice{a}{\gate{H}}", r"\quad{x}", r"\gategroup{a}{b}", r"\qw{x}"] {
        error(&format!("\\begin{{quantikz}}\n\\qw & {cell}\n\\end{{quantikz}}"), Format::Quantikz);
    }
    assert_eq!(gates("\\begin{quantikz}\n\\gate{H}\\slice{a} & \\qw{} & {} & \\gate{X} \\quad{}\n\\end{quantikz}"), ["0 H 0", "3 X 0"]);
    assert_eq!(gates("\\begin{quantikz}\n{} & \\gate{H}\n\\end{quantikz}"), ["0 H 0"]);
    let imported = ok("\\begin{quantikz}\n{} & \\gate{H}\n\\end{quantikz}", Format::Quantikz);
    assert_eq!(imported.document.wire_labels()[0].text, "");
}

#[test]
fn an_interaction_gate_of_the_source_is_compared_with_the_standard_one() {
    let program = |body: &str| format!("OPENQASM 2.0;\ninclude \"qelib1.inc\";\ngate rzz(t) a,b {{ {body} }}\nqreg q[2];\nrzz(0.3) q[0],q[1];\n");
    assert_eq!(gates(&program("cx a,b; rz(t) b; cx a,b;")), ["0 RZZ(0.3) 0,1"]);
    let own = ok(&program("cx a,b; rz(2*t) b; cx a,b;"), Format::OpenQasm);
    assert_eq!(describe(&own.document), ["0 box(rzz(0.3)) 0,1"]);
    assert!(has_note(&own.notes, "own gate"), "{:?}", own.notes);
}

#[test]
fn copies_of_library_definitions_map_to_our_gates() {
    let source = "OPENQASM 2.0;\ninclude \"./qelib1.inc\";\n\
        gate u2(phi,lambda) q { U(pi/2,phi,lambda) q; }\ngate u1(l) q { U(0,0,l) q; }\n\
        gate h a { u2(0,pi) a; }\ngate cz c,d { h d; cx c,d; h d; }\nqreg q[2];\nh q[0];\ncz q[0],q[1];\n";
    assert_eq!(gates(source), ["0 H 0", "1 CZ 0,1"]);
    // A body of its own, or a library body over a gate the source changed.
    let own = "OPENQASM 2.0;\ngate u2(a,b) q { U(0,a,b) q; }\ngate h a { u2(0,pi) a; }\nqreg q[1];\nh q[0];\n";
    assert!(has_note(&ok(own, Format::OpenQasm).notes, "own gate"));
}

#[test]
fn an_unknown_function_in_an_angle_is_noted() {
    let imported = ok("qubit q; rx(foo(2)) q; ry(sin(1)) q;", Format::OpenQasm);
    assert!(has_note(&imported.notes, "\"foo(..)\""), "{:?}", imported.notes);
    assert!(!has_note(&imported.notes, "\"sin(..)\""), "{:?}", imported.notes);
}

#[test]
fn more_quantikz_spellings_are_read() {
    let imported = ok(
        "\\begin{quantikz}[transparent, operator/.append style={fill=red!20}, row 1/.style={color=blue}]\n\
         \\lstick[wires=2,brackets=left]{$\\hat{a}\\bar{b}\\Ket{0}$} & \\gate[2][1.5cm][2cm]{U} \\\\\n & \n\\end{quantikz}",
        Format::Quantikz,
    );
    assert_eq!(describe(&imported.document), ["0 box(U) 0,1"]);
    assert!(has_note(&imported.notes, "Styling"), "{:?}", imported.notes);
    error("\\begin{quantikz}[row 1/.style={nodes={fill=white}}]\n\\gate{H}\n\\end{quantikz}", Format::Quantikz);
    let boxed = gates("\\begin{quantikz}\n\\ctrl{1} & \\ctrl{1} \\\\\n\\swap{1} & \\ctrl{1} \\\\\n\\targX{} & \\control{}\n\\end{quantikz}");
    assert_eq!(boxed, ["0 SWAP 1,2 controls 0", "1 CZ 0,2 controls 1"]);
    let open = gates("\\begin{quantikz}\n\\octrl{1} \\\\\n\\swap{1} \\\\\n\\targX{}\n\\end{quantikz}");
    assert_eq!(open, ["0 SWAP 1,2 controls 0 open [0]"]);
    let block = gates("\\begin{quantikz}\n& \\ctrl{1} \\\\\n& \\gate[2]{U} \\\\\n&\n\\end{quantikz}");
    assert_eq!(block, ["0 box(U) 1,2 controls 0"]);
}

#[test]
fn more_qiskit_lines_are_read() {
    let (found, _) = qiskit_gates(
        "qc.x(0)\nsampler.run([(qc,)])\nestimator.run([(qc, obs)], shots=1)\nfinal = state.evolve(qc)\nprint(qc.qasm())\ndag = circuit_to_dag(qc)\nqc.metadata = {}",
    );
    assert_eq!(found, ["0 X 0"]);
    qiskit_refused("things.add((qc,))", 3, "Using the circuit");
    let registers = "from qiskit import QuantumCircuit\nq, c = QuantumRegister(3), ClassicalRegister(3)\nqc = QuantumCircuit(q, c)\n";
    let source = format!("{registers}qc.h(q[1:])\nqc.x(q[::-2])\nqc.z(qc.qubits[:1])\nqc.measure(q[0:2], c[0:2])");
    assert_eq!(gates(&source), ["0 X 0", "0 H 1", "0 H 2", "1 Z 0", "1 M/c 1", "1 X 2", "2 M/c 0"].map(String::from).as_slice());
    let (found, _) = qiskit_gates("targets = [0, -1]\nangles = [0.1, pi/2]\nqc.h(targets)\nqc.rx(angles[1], targets[0])\nfor_each = len(targets)\nqc.ry(angles[0], for_each)");
    assert_eq!(found, ["0 H 0", "0 H 2", "1 Rx(pi/2) 0", "1 Ry(0.1) 2"].map(String::from).as_slice());
    let (found, _) = qiskit_gates("n = 1\nn += 1\nn *= 2\nn -= 3\nqc.x(n)\nt = pi\nt += 1\nqc.rz(t, 0)\nt *= 2\nqc.rz(t, 0)");
    assert_eq!(found, ["0 Rz(pi+1) 0", "0 X 1", "1 Rz((pi+1)*2) 0"]);
    // Anything that might change a list, or give it another name.
    for change in ["a.pop()", "a.reverse()", "shuffle(a)", "b = a", "a[0] = 1", "a += [1]", "f(x=a)", "print(f'{a.pop()}')"] {
        qiskit_refused(&format!("a = [0, 1]\n{change}\nqc.h(a)"), 5, "");
    }
    let copied = qiskit_error("other = qc.copy()\nother.x(0)");
    assert!(copied.message.contains("qasm3.dumps(other)"), "{copied}");
}

#[test]
fn spaces_between_math_shifts_are_not_part_of_a_label() {
    let imported = ok("\\begin{quantikz}\n\\lstick{$ $ a} & \\gate{H}\n\\end{quantikz}", Format::Quantikz);
    assert_eq!(imported.document.wire_labels()[0].text, "a");
}

#[test]
fn the_circuit_is_only_read_in_recognised_shapes() {
    for body in [
        "sampler.run([(qc).x(1)])",
        "print((qc).x(1))",
        "print((qc, 1)[0].x(1))",
        "print([qc][0].x(1))",
        "print(qc[0])",
        "print([qc for _ in range(2)])",
        "print([qc] * 2)",
        "print(*[qc])",
        "print(qc if True else 0)",
        "print(x[qc])",
        "print({'a': qc})",
        "print(((qc)).x(1))",
        "print(f'{(qc).x(1)}')",
        "a = [qc]",
        "helper(qc)",
    ] {
        qiskit_refused(body, 3, "");
    }
    let (found, _) = qiskit_gates(
        "qc.x(0)\nsampler.run([(qc,)])\nestimator.run([(qc, obs)])\nrun(circuits=[qc], shots=1)\nprint((qc))\nprint(str(qc), qc.depth(), end='')\ntranspile(circuits=qc, backend=sim)",
    );
    assert_eq!(found, ["0 X 0"]);
}

#[test]
fn a_value_that_is_not_a_plain_expression_is_unknown() {
    let script = |body: &str| {
        format!("from qiskit import QuantumCircuit, QuantumRegister\nq = QuantumRegister(3)\nqc = QuantumCircuit(q)\n{body}")
    };
    for body in [
        "l = [0 for _ in q]\nqc.h(len(l)-1)",
        "l = [*q]\nqc.h(len(l)-1)",
        "l = [0.1 for _ in q]\nqc.rx(l[0], 0)",
        "l = [0.1 if 1 else 0.2]\nqc.rx(l[0], 0)",
        "t = 0.1 if 1 else 0.2\nqc.rx(t, 0)",
        "qc.rx(0.1 if 1 else 0.2, 0)",
        "t = not 1\nqc.rx(t, 0)",
        "t = 1 in q\nqc.rx(t, 0)",
        "t = 1\nt += 1 if 0 else 2\nqc.rx(t, 0)",
        "qc.rx(2 pi, 0)",
        "a, b = *[1], 2\nqc.rx(b, 0)",
    ] {
        let found = error(&script(body), Format::Qiskit);
        assert!(found.line.is_some(), "{body}: {found}");
    }
    assert_eq!(gates(&script("a = (0, 2)\nqc.h(a)\nqc.rx(math.cos(0) * -(pi / 2) ** 2, a[1])")).len(), 3);
}

#[test]
fn a_parameter_that_would_read_as_a_number_is_refused() {
    for body in [
        "t = Parameter('pi2')\nqc.rx(t, 0)",
        "t = Parameter('π')\nqc.rx(t, 0)",
        "pi = Parameter('$p$')\nqc.rx(pi, 0)",
        "t = Parameter('pipi')\nu = 2 * t\nqc.rx(u, 0)",
        "qc.rx(pi2, 0)",
    ] {
        assert!(qiskit_error(body).line.is_some(), "{body}");
    }
    qasm_error("rx(pi2) q[0];");
    let (found, _) = qiskit_gates("t = Parameter('api')\nqc.rx(t, 0)");
    assert_eq!(found, ["0 Rx(api) 0"]);
}

#[test]
fn a_list_handed_to_a_call_inside_a_circuit_call_is_unknown() {
    for body in ["qc.barrier(random.shuffle(a))", "qc.h(shuffle(a))", "qc.barrier(print(shuffle(a)))", "qc.barrier((g)(a))"] {
        qiskit_refused(&format!("a = [0, 1]\n{body}\nqc.h(a)"), if body.starts_with("qc.h") { 4 } else { 5 }, "");
    }
    let (found, _) = qiskit_gates("a = [0, 1]\nqc.barrier(a)\nqc.barrier([a[0]], len(a))\nprint(a, len(a))\nqc.h(a)");
    // The second barrier shares a wire with the first, so it takes the next boundary.
    assert_eq!(found, ["0 H 1", "1 H 0"]);
}

#[test]
fn a_tuple_assignment_reads_every_value_first() {
    let (found, _) = qiskit_gates("n = 1\nm = 2\nn, m = m, n\nqc.x(n)\nqc.z(m)\nd = qc.copy()\nd, e = 1, d");
    assert_eq!(found, ["0 Z 1", "0 X 2"]);
    let source = "from qiskit import *\nn = 2\nn, c = QuantumRegister(1), ClassicalRegister(n)\nqc = QuantumCircuit(n, c)\nqc.measure(0, c[1])";
    assert_eq!(gates(source), ["0 M/c 0"]);
}

#[test]
fn only_the_first_gate_option_gives_the_wires() {
    for gate in [r"\gate[style={fill=red}][2]{U}", r"\gate[2][3]{U}", r"\gate[][wires=2]{U}"] {
        error(&format!("\\begin{{quantikz}}\n{gate} \\\\\n \n\\end{{quantikz}}"), Format::Quantikz);
    }
}

#[test]
fn many_controlled_nots_of_the_source_are_compared() {
    let program = |definition: &str, call: &str| format!("OPENQASM 2.0;\ninclude \"qelib1.inc\";\n{definition}\nqreg q[7];\n{call};\n");
    let own = ok(&program("gate mcx a,b,c,d { h d; }", "mcx q[0],q[1],q[2],q[3]"), Format::OpenQasm);
    assert_eq!(describe(&own.document), ["0 box(mcx) 0,1,2,3"]);
    for name in ["c3x", "c4x"] {
        let call = if name == "c3x" { "c3x q[0],q[1],q[2],q[3]" } else { "c4x q[0],q[1],q[2],q[3],q[4]" };
        let formals = if name == "c3x" { "a,b,c,d" } else { "a,b,c,d,e" };
        let own = ok(&program(&format!("gate {name} {formals} {{ h a; }}"), call), Format::OpenQasm);
        assert!(has_note(&own.notes, "own gate"), "{name}: {:?}", own.notes);
    }
    // Qiskit's own definitions of four, five and six controls.
    let definitions: Vec<&str> = include_str!("mcx.qasm").lines().filter(|line| line.starts_with("gate")).collect();
    assert_eq!(definitions.len(), 3);
    for (controls, definition) in (4..).zip(definitions) {
        let operands: Vec<String> = (0..=controls).map(|q| format!("q[{q}]")).collect();
        let wires: Vec<String> = (0..=controls).map(|q| q.to_string()).collect();
        let found = gates(&program(definition, &format!("mcx {}", operands.join(","))));
        assert_eq!(found, [format!("0 CNOT {}", wires.join(","))]);
    }
}

#[test]
fn notes_about_ignored_definitions_are_never_crowded_out() {
    let pragmas: String = (0..20).map(|n| format!("opaque o{n} a;\nqubit q{n};\no{n} q{n};\n")).collect();
    let imported = ok(&format!("OPENQASM 3.0;\n{pragmas}gate sxdg a {{ s a; }}\nsxdg q0;\n"), Format::OpenQasm);
    assert!(imported.notes[0].contains("definition of \"sxdg\" is ignored"), "{:?}", imported.notes);
}

#[test]
fn only_harmless_notebook_magics_are_skipped() {
    for body in [
        "%run other.py",
        "%timeit qc.x(0)",
        "%%timeit",
        "%%time qc.x(0)",
        "%%writefile a.py",
        "%mymagic",
        "%config A.b = qc.x(0)",
        "%matplotlib {qc.x(0)}",
        "!echo {l.pop()}",
        "x = %time qc.x(0)",
    ] {
        qiskit_refused(body, 3, "");
    }
    let (found, _) = qiskit_gates(
        "%matplotlib inline\n%config InlineBackend.figure_format = 'svg'\n%load_ext autoreload\n%pip install qiskit\n%conda list\n!pip install \"qiskit[visualization]\"\n%%time\n%%capture\n%time qc.x(0)\n%time\nqc.h(1)",
    );
    assert_eq!(found, ["0 X 0", "0 H 1"]);
}

#[test]
fn a_type_annotation_cannot_run_anything() {
    for body in ["y: qc.x(0) = 5", "y: print(qc) = 5", "y: f(1) = 5", "y: [qc] = 5", "y: l.pop() = 5"] {
        qiskit_refused(body, 3, "type annotation");
    }
    let (found, _) = qiskit_gates("n: int = 1\nm: typing.List[int] | None = None\ns: 'QuantumCircuit' = None\nqc.x(n)");
    assert_eq!(found, ["0 X 1"]);
}

#[test]
fn a_bracketed_list_that_is_changed_is_unknown() {
    for change in ["print((l).append(2))", "print([l][0].pop())", "print((l, 1)[0].pop())", "qc.barrier((l).pop())"] {
        qiskit_refused(&format!("l = [0, 1]\n{change}\nqc.h(l)"), 5, "");
    }
    let (found, _) = qiskit_gates("l = [0, 1]\nprint((l), [l], end=str(len(l)))\nqc.barrier([l[0], l[1]])\nqc.h(l)");
    assert_eq!(found, ["0 H 0", "0 H 1"]);
}

#[test]
fn a_walrus_inside_a_string_is_refused() {
    for body in ["print(f'{(n := 2)}')", "print(f'{[n := 2]}')", "s = f\"{x:{(n := 2)}}\""] {
        qiskit_refused(body, 3, ":=");
    }
    let (found, _) = qiskit_gates("title = 'a'\nprint(f'{title:=^20}')\nqc.x(0)");
    assert_eq!(found, ["0 X 0"]);
}

#[test]
fn nothing_leads_from_the_circuit_back_to_it() {
    for body in [
        "qc.draw.__self__.x(0)",
        "print(qc.depth.__self__)",
        "qc.copy().__class__",
        "f = qc.draw",
        "print(qc.copy)",
        "print(f'{qc.draw.__self__}')",
    ] {
        qiskit_refused(body, 3, "");
    }
    let (found, _) = qiskit_gates("qc.x(0)\nqc.draw('mpl').savefig('a.png')\nprint(qc.count_ops().get('x', 0), qc.count_ops()['x'])\nprint(qc.name, qc.num_qubits)");
    assert_eq!(found, ["0 X 0"]);
}

#[test]
fn a_math_function_under_another_name_is_unknown() {
    qiskit_refused("from math import sin as cos\nqc.rx(cos(1), 0)", 4, "cannot be worked out");
    qiskit_refused("from helpers import sqrt\nqc.rx(sqrt(2), 0)", 4, "cannot be worked out");
    let (found, _) = qiskit_gates("from math import sin, sqrt\nqc.rx(sin(1), 0)\nqc.ry(sqrt(2), 1)");
    assert_eq!(found, ["0 Rx(sin(1)) 0", "0 Ry(sqrt(2)) 1"]);
}

#[test]
fn a_reader_the_script_redefines_is_not_trusted() {
    for body in ["run = helper\nrun(qc)", "from tools import run\nrun(qc)", "from tools import show as print\nprint(qc)"] {
        qiskit_refused(body, 4, "Using the circuit");
    }
    qiskit_refused("l = [0]\nfrom tools import len\nlen(l)\nqc.h(l)", 6, "");
    let (found, _) = qiskit_gates(
        "from qiskit import transpile\nfrom qiskit.quantum_info import Statevector\nfrom IPython.display import display\nqc.x(0)\nrun = 5\nsim.run(transpile(qc, sim))\ndisplay(qc)\nStatevector(qc)",
    );
    assert_eq!(found, ["0 X 0"]);
}

#[test]
fn the_circuits_data_may_be_read_but_not_changed() {
    let (found, _) = qiskit_gates("qc.x(0)\nprint(len(qc.data))\nprint(qc.data)\nn = len(qc.data)\nprint(qc.data[0], qc.data[:1])");
    assert_eq!(found, ["0 X 0"]);
    for body in [
        "qc.data.pop()",
        "qc.data.clear()",
        "qc.data[0] = 1",
        "del qc.data[0]",
        "x = qc.data",
        "print(qc.data[0].operation.params.clear())",
        "helper(qc.data)",
    ] {
        qiskit_refused(body, 3, "");
    }
}

#[test]
fn priority_notes_that_do_not_fit_are_reported() {
    let definitions: String =
        ["rzx", "sxdg", "iswap", "dcx", "ecr", "ccz", "csx", "cu3", "rxx"].map(|name| {
            // What is drawn as a gate is ignored only when it is the library's.
            let body = match name {
                "rxx" => "(t) a,b { h a; h b; cx a,b; rz(t) b; cx a,b; h b; h a; }",
                "ccz" => " a,b,c { h c; ccx a,b,c; h c; }",
                "csx" => " a,b { h b; cu1(pi/2) a,b; h b; }",
                "cu3" => "(a,b,l) c,t { u1((l+b)/2) c; u1((l-b)/2) t; cx c,t; u3(-a/2,0,-(b+l)/2) t; cx c,t; u3(a/2,b,0) t; }",
                _ => " a { x a; }",
            };
            format!("gate {name}{body}\n")
        })
        .concat();
    let imported = ok(&format!("OPENQASM 2.0;\ninclude \"qelib1.inc\";\n{definitions}qreg q[1];\nh q[0];\n"), Format::OpenQasm);
    assert_eq!(imported.notes.len(), 9, "{:?}", imported.notes);
    assert_eq!(imported.notes.last().map(String::as_str), Some("More remarks were left out."));
}

#[test]
fn right_hand_labels_and_braces_survive_quantikz() {
    use crate::models::{LabelSide::{Left, Right}, WireLabel};
    let mut d = CircuitDocument::new(6, 5).unwrap();
    d.set_wire_classical(5, true);
    d.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
    let ended = d.place(GateType::Measurement, 1, vec![3], "M").unwrap();
    d.set_meter_output(ended, MeterOutput::End);
    d.set_wire_label(2, WireLabel { text: "plain".into(), render_latex: false, classical: false });
    d.set_end_label(Left, 0, 1, r"|\beta\rangle", true, None).unwrap();
    d.set_end_label(Left, 3, 5, "a & b", false, None).unwrap();
    d.set_end_label(Right, 0, 0, "q_0", true, None).unwrap();
    d.set_end_label(Right, 1, 2, "pair_1", false, None).unwrap();
    d.set_end_label(Right, 3, 3, "gone", false, None).unwrap();
    d.set_end_label(Right, 4, 5, r"\psi", true, None).unwrap();
    round_trip("ends", &d);
    // Labels alone, with no gates.
    let mut bare = CircuitDocument::new(2, 3).unwrap();
    bare.set_end_label(Left, 0, 1, "in", false, None).unwrap();
    bare.set_end_label(Right, 0, 1, "out", false, None).unwrap();
    round_trip("bare", &bare);
}

#[test]
fn hand_written_end_labels_are_read_or_refused_and_never_dropped_silently() {
    use crate::models::LabelSide::{Left, Right};
    let spans = |imported: &Imported| -> Vec<_> {
        imported.document.span_labels().iter().map(|l| (l.side, l.first, l.last, l.text.clone(), l.render_latex)).collect()
    };
    let read = ok("\\begin{quantikz}\n\\lstick[wires=2]{in} & \\gate{H} & \\rstick{$x$}\\\\\n & \\gate{X} & \\qw \\rstick[1]{y} &\n\\end{quantikz}", Format::Quantikz);
    assert_eq!(spans(&read), [(Left, 0, 1, "in".into(), false), (Right, 0, 0, "x".into(), true), (Right, 1, 1, "y".into(), false)]);
    assert!(read.notes.is_empty(), "{:?}", read.notes);

    for brackets in ["none", "left", "right"] {
        let noted = ok(&format!("\\begin{{quantikz}}\n\\gate{{H}} & \\rstick[2,brackets={brackets}]{{o}}\\\\\n & \n\\end{{quantikz}}"), Format::Quantikz);
        assert_eq!(spans(&noted), [(Right, 0, 1, "o".into(), false)]);
        assert!(has_note(&noted.notes, "brackets="), "{:?}", noted.notes);
        assert!(!has_note(&noted.notes, "Styling"), "{:?}", noted.notes);
    }
    let default = ok("\\begin{quantikz}\n\\gate{H} & \\rstick[2,brackets=both]{o}\\\\\n & \n\\end{quantikz}", Format::Quantikz);
    assert!(default.notes.is_empty(), "{:?}", default.notes);

    let middle = ok("\\begin{quantikz}\n\\gate{H} & \\rstick{m} & \\gate{H}\n\\end{quantikz}", Format::Quantikz);
    assert!(spans(&middle).is_empty());
    assert!(has_note(&middle.notes, "middle of the circuit"), "{:?}", middle.notes);
    let empty = ok("\\begin{quantikz}\n\\lstick[2]{} & \\gate{H}\\\\\n & \n\\end{quantikz}", Format::Quantikz);
    assert!(has_note(&empty.notes, "no label text"), "{:?}", empty.notes);

    for (body, line, about) in [
        ("\\gate{H} & \\rstick[2]{a} & \\gate{H}\\\\\n & &", 2, "middle of the circuit"),
        ("\\gate{H} & \\rstick[2]{a} \\\\\n & & \\gate{H}", 2, "middle of the circuit"),
        ("\\gate{H} & \\lstick[2]{a} \\\\\n &", 2, "middle of the circuit"),
        ("\\gate{H} & \\rstick[3]{a}\\\\\n &", 2, "past the last wire"),
        ("\\lstick[3]{a} & \\gate{H}\\\\\n &", 2, "past the last wire"),
        ("\\lstick[2]{a} & \\gate{H}\\\\\n\\lstick{b} &", 2, "same wire end"),
        ("\\gate{H} & \\rstick[2]{a}\\\\\n & \\rstick{b}", 3, "same wire end"),
        ("\\gate{H} & \\rstick{a}\\rstick{b}", 2, "share one cell"),
    ] {
        let found = error(&format!("\\begin{{quantikz}}\n{body}\n\\end{{quantikz}}"), Format::Quantikz);
        let text = found.to_string();
        assert!(text.contains(about) && text.contains(&format!("{line}")), "{body}: {text}");
    }
}

#[test]
fn end_labels_crossed_or_covered_from_another_row_are_in_mid_circuit() {
    let quantikz = |body: &str| format!("\\begin{{quantikz}}\n{body}\n\\end{{quantikz}}");
    // A single label is noted as ignored.
    for body in [
        "\\gate{H} & & \\gate[2]{U} & \\\\\n\\gate{H} & \\rstick{mid} & &",
        "\\gate{H} & & \\ctrl{1} & \\\\\n\\gate{H} & \\rstick{mid} & \\targ{} &",
        "& & \\ctrl{2} & \\\\\n\\gate{H} & \\rstick{mid} & & \\\\\n & & \\targ{} &",
        "& & \\swap{2} & \\\\\n\\gate{H} & \\rstick{mid} & & \\\\\n & & \\targX{} &",
        "& \\ctrl{2} & \\\\\n\\gate{H} & \\rstick{mid} & \\\\\n & \\targ{} &",
        "& & \\meter{}\\wire[d][2]{c} & \\\\\n\\gate{H} & \\rstick{mid} & & \\\\\n\\setwiretype{c} & & &",
    ] {
        let read = ok(&quantikz(body), Format::Quantikz);
        assert!(read.document.span_labels().is_empty(), "{body}");
        assert!(has_note(&read.notes, "middle of the circuit"), "{body}: {:?}", read.notes);
    }
    // A label on several wires is refused.
    for body in [
        "\\gate{H} & & \\gate[3]{U} & \\\\\n\\gate{H} & \\rstick[2]{mid} & & \\\\\n & & &",
        "& & \\ctrl{3} & \\\\\n & \\rstick[2]{mid} & & \\\\\n & & & \\\\\n & & \\targ{} &",
        "\\gate{H} & \\lstick[2]{mid} & \\\\\n & & \\gate{H}",
    ] {
        let found = error(&quantikz(body), Format::Quantikz).to_string();
        assert!(found.contains("middle of the circuit"), "{body}: {found}");
    }
    // A line crossing in the label's own column leaves it at the end when no
    // labelled row goes on.
    for (body, labels) in [
        ("\\lstick{a} & \\ctrl{2}\\rstick{x} \\\\\n\\lstick{b} & \\rstick{y} \\\\\n\\lstick{c} & \\targ{}\\rstick{z}", 3),
        ("\\lstick{a} & \\gate{H} & \\ctrl{3}\\rstick{x} \\\\\n\\lstick{b} & \\gate{H} & \\rstick[2]{pair} \\\\\n\\lstick{c} & \\gate{H} & \\\\\n\\lstick{d} & & \\targ{}\\rstick{z}", 3),
    ] {
        let read = ok(&quantikz(body), Format::Quantikz);
        assert_eq!(read.document.span_labels().len(), labels, "{body}: {:?}", read.notes);
        assert!(!has_note(&read.notes, "middle of the circuit"), "{body}: {:?}", read.notes);
    }
    // A brace in the first column under a line from above is kept, as a single
    // \lstick there is.
    let read = ok(&quantikz("\\ctrl{3} & \\gate{H} & \\\\\n\\lstick[2]{pair} & \\gate{H} & \\\\\n & \\gate{H} & \\\\\n\\targ{} & &"), Format::Quantikz);
    assert_eq!(read.document.span_labels().len(), 1);
    // Lines and boxes before a label, or ending beside it, leave it at the end.
    let read = ok(&quantikz("\\gate[2]{U} & \\ctrl{1} & \\rstick[2]{out}\\\\\n & \\targ{} &"), Format::Quantikz);
    assert_eq!(read.document.span_labels().len(), 1);
}
