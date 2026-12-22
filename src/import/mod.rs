//! Import circuits from OpenQASM 2 and 3, Qiskit scripts and Quantikz.
//!
//! The parsers need no window. Each reads untrusted text and produces gate
//! operations with their source lines; [`builder`] turns those into a
//! [`CircuitDocument`]. Qiskit scripts are read as text: nothing is executed.
//!
//! Nothing that affects the circuit is dropped silently. A construct with no
//! equivalent is refused with its line; a gate the editor does not know is drawn
//! as a labelled box, and ignored or approximated input is listed in notes.

mod builder;
mod gates;
mod lex;
#[cfg(test)]
mod line_tests;
mod qasm;
mod qiskit;
mod quantikz;
#[cfg(test)]
pub(crate) mod tests;

use std::{collections::BTreeMap, fmt};

use crate::{models::CircuitDocument, qasm_export::Registers, utils::GateType};

/// Longest source accepted, checked before anything is parsed.
pub const MAX_SOURCE_BYTES: usize = 1 << 20;
/// Most gates an imported circuit may hold. The editor copies the whole circuit
/// on each edit, so much larger circuits would not be usable.
pub const MAX_GATES: usize = 5_000;

/// A source format, or `Auto` to work it out from the file name and text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Auto,
    OpenQasm,
    Qiskit,
    Quantikz,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Auto, Format::OpenQasm, Format::Qiskit, Format::Quantikz];

    pub fn label(self) -> &'static str {
        match self {
            Format::Auto => "Auto-detect",
            Format::OpenQasm => "OpenQASM",
            Format::Qiskit => "Qiskit",
            Format::Quantikz => "Quantikz",
        }
    }
}

/// Why a source could not be imported. `line` is counted from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportError {
    pub line: Option<usize>,
    pub message: String,
}

impl ImportError {
    pub(crate) fn at(line: usize, message: impl Into<String>) -> Self {
        Self { line: Some(line), message: message.into() }
    }

    pub(crate) fn general(message: impl Into<String>) -> Self {
        Self { line: None, message: message.into() }
    }
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "Line {line}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for ImportError {}

/// Remarks about input that was ignored or approximated, one per kind.
#[derive(Default)]
pub(crate) struct Notes {
    seen: std::collections::HashSet<String>,
    /// Remarks shown before the others, so that the limit cannot hide them.
    first: Vec<String>,
    list: Vec<String>,
}

/// Most notes shown; a hostile file could otherwise produce one per line.
const MAX_NOTES: usize = 8;

impl Notes {
    pub(crate) fn add_first(&mut self, line: usize, message: impl Into<String>) {
        let message = message.into();
        if self.first.len() <= MAX_NOTES && self.seen.insert(message.clone()) {
            self.first.push(format!("Line {line}: {message}"));
        }
    }

    fn finish(mut self) -> Vec<String> {
        if !self.first.is_empty() {
            self.first.append(&mut self.list);
            if self.first.len() > MAX_NOTES {
                self.first.truncate(MAX_NOTES);
                self.first.push("More remarks were left out.".into());
            }
            return self.first;
        }
        self.list
    }

    pub(crate) fn add(&mut self, line: usize, message: impl Into<String>) {
        let message = message.into();
        if self.list.len() > MAX_NOTES || !self.seen.insert(message.clone()) {
            return;
        }
        self.list.push(if self.list.len() == MAX_NOTES {
            "More remarks were left out.".into()
        } else {
            format!("Line {line}: {message}")
        });
    }
}

/// A successful import: a new, unnamed circuit and what was approximated.
#[derive(Debug)]
pub struct Imported {
    pub document: CircuitDocument,
    pub notes: Vec<String>,
}

pub(crate) fn check_size(length: usize) -> Result<(), ImportError> {
    if length > MAX_SOURCE_BYTES {
        return Err(ImportError::general(format!(
            "The source is larger than the {} KiB that can be imported.",
            MAX_SOURCE_BYTES / 1024
        )));
    }
    Ok(())
}

/// Read a chosen file's bytes as source text.
pub(crate) fn decode(bytes: Vec<u8>) -> Result<String, ImportError> {
    check_size(bytes.len())?;
    let text = String::from_utf8(bytes).map_err(|_| ImportError::general("The file is not UTF-8 text."))?;
    Ok(match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_string(),
        None => text,
    })
}

/// Work out the format. A known file extension wins; otherwise the text decides.
pub fn detect(source: &str, extension: Option<&str>) -> Option<Format> {
    match extension.map(str::to_ascii_lowercase).as_deref() {
        Some("qasm") => return Some(Format::OpenQasm),
        Some("py") => return Some(Format::Qiskit),
        Some("tex") => return Some(Format::Quantikz),
        _ => {}
    }
    if source.contains(r"\begin{quantikz}") {
        return Some(Format::Quantikz);
    }
    let lines = || source.lines().map(str::trim_start);
    if lines().any(|line| line.starts_with("OPENQASM")) {
        return Some(Format::OpenQasm);
    }
    if source.contains("QuantumCircuit") {
        return Some(Format::Qiskit);
    }
    let qasm = ["qreg ", "qubit ", "qubit[", "include \"stdgates", "include \"qelib"];
    lines().any(|line| qasm.iter().any(|start| line.starts_with(start))).then_some(Format::OpenQasm)
}

type MeasurementBits = BTreeMap<usize, Vec<(usize, Option<usize>)>>;

fn measured(program: builder::Program, bits: &mut MeasurementBits) -> builder::Program {
    for op in &program.ops {
        if op.gate.operation == GateType::Measurement {
            if let Some(&qubit) = op.gate.wires.first() {
                bits.entry(qubit).or_default().push((op.line, op.bit));
            }
        }
    }
    program
}

/// Say so when code export would give a measurement another bit number.
fn note_bit_numbers(document: &CircuitDocument, bits: &MeasurementBits, notes: &mut Notes) {
    let registers = Registers::new(document);
    let mut meters: Vec<_> =
        document.gates().filter(|gate| *gate.operation() == GateType::Measurement).collect();
    meters.sort_by_key(|gate| gate.column());
    let mut kept: BTreeMap<usize, Vec<Option<usize>>> = BTreeMap::new();
    for gate in meters {
        if let Some(&qubit) = gate.operands().first() {
            let wire = gate.result_wire().unwrap_or(qubit);
            kept.entry(qubit).or_default().push(registers.bits.get(wire).copied().flatten());
        }
    }
    let changed = bits.iter().find_map(|(qubit, source)| {
        let kept = kept.get(qubit).map(Vec::as_slice).unwrap_or_default();
        source.iter().zip(kept).find(|((_, bit), kept)| bit.is_some() && bit != *kept).map(|((line, _), _)| *line)
    });
    if let Some(line) = changed {
        notes.add(line, "Classical bit numbers are not kept; code export numbers them from the top wire down.");
    }
}

/// Import `source`. `extension` is the chosen file's, if there was one.
pub fn import(source: &str, format: Format, extension: Option<&str>) -> Result<Imported, ImportError> {
    check_size(source.len())?;
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    // Every line ending the same, so that no comment runs past its line.
    let source = &source.replace("\r\n", "\n").replace('\r', "\n");
    if source.trim().is_empty() {
        return Err(ImportError::general("There is nothing to import. Paste some code or choose a file."));
    }
    let format = match format {
        Format::Auto => detect(source, extension).ok_or_else(|| {
            ImportError::general("Could not tell which format this is. Choose it above.")
        })?,
        format => format,
    };
    let mut notes = Notes::default();
    // Each qubit's measurement bits, in order, where the source numbers them.
    let mut bits = BTreeMap::new();
    let layout = match format {
        Format::OpenQasm => builder::schedule(measured(qasm::parse(source, &mut notes)?, &mut bits))?,
        Format::Qiskit => builder::schedule(measured(qiskit::parse(source, &mut notes)?, &mut bits))?,
        Format::Quantikz => quantikz::parse(source, &mut notes)?,
        Format::Auto => {
            return Err(ImportError::general("This format is not supported yet."));
        }
    };
    let document = builder::build(layout)?;
    note_bit_numbers(&document, &bits, &mut notes);
    Ok(Imported { document, notes: notes.finish() })
}
