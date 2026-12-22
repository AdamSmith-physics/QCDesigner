//! Versioned, editable circuit documents.
#[cfg(not(target_family = "wasm"))]
use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    models::{CircuitDocument, LineKind, RenderSettings, clean_title},
    utils::{ConnectionStyle, GateType, MeterOutput, ResultStyle, SwapStyle, dimensions::render_settings as limits},
};

const LEGACY_VERSION: u32 = 1;
const SWAP_VERSION: u32 = 3;
/// CZ and controlled phase. Version 3 builds would fail on their unknown gate
/// types with a generic parse error; a new version makes them say the version
/// is unsupported, as for SWAP.
const CZ_VERSION: u32 = 4;
const INTERACTION_VERSION: u32 = 5;
const BLOCK_VERSION: u32 = 6;
const WIRE_LABEL_VERSION: u32 = 7;
const CLASSICAL_VERSION: u32 = 8;
/// Measurement results routed to a separate wire. Version 9 adds `result_wire`
/// to a gate; version 8 files that lack the field still load.
const RESULT_WIRE_VERSION: u32 = 9;
const FEEDBACK_VERSION: u32 = 10;
const CONNECTOR_LABEL_VERSION: u32 = 11;
/// Measurements that end their wire and the Reset gate. Version 12 adds
/// `meter_output` to a measurement (`classical_output` is still written for the
/// quantum and classical cases) and the `reset` operation.
const WIRE_LIFETIME_VERSION: u32 = 12;
/// The circuit name. Version 13 adds `name`; older files lack it and open unnamed.
const NAME_VERSION: u32 = 13;
/// Open controls and open classical conditions. Version 14 adds `open_controls`
/// (wires) and `condition_open` to a gate; without them everything is filled.
const OPEN_CONTROL_VERSION: u32 = 14;
/// Classical conditions on any gate. Before version 15 only a single-qubit gate
/// could have one.
const CONDITION_ANY_GATE_VERSION: u32 = 15;
/// Quantum controls on any gate. Version 16 adds `controls` (wires).
const CONTROLS_VERSION: u32 = 16;
/// Barriers and slices. Version 17 adds `lines`.
const LINE_VERSION: u32 = 17;
/// Right-hand wire labels and braces. Version 18 adds `span_labels`.
const SPAN_LABEL_VERSION: u32 = 18;
const VERSION: u32 = SPAN_LABEL_VERSION;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Project {
    version: u32,
    rows: usize,
    columns: usize,
    /// Circuit name. Absent in files saved before version 13, which open unnamed.
    #[serde(default)]
    name: String,
    figure: RenderSettings,
    /// Family name of the plain-text label font. Absent in files saved before
    /// the font was configurable, which open with the bundled default.
    #[serde(default = "default_text_font")]
    text_font: String,
    /// Family name of the math font for LaTeX labels. Absent in files saved
    /// before the math font was configurable, which open with the default.
    #[serde(default = "default_math_font")]
    math_font: String,
    gates: Vec<ProjectGate>,
    #[serde(default)]
    wire_labels: Vec<crate::models::WireLabel>,
    /// Right-hand labels and braces.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    span_labels: Vec<crate::models::SpanLabel>,
    /// Barriers and slices. Omitted when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lines: Vec<ProjectLine>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum ProjectLine {
    Barrier {
        boundary: usize,
        first_wire: usize,
        last_wire: usize,
    },
    Slice {
        boundary: usize,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        title: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        render_latex: bool,
    },
}

fn default_text_font() -> String {
    crate::utils::defaults::render_settings::TEXT_FONT.to_string()
}

fn default_math_font() -> String {
    crate::utils::defaults::render_settings::MATH_FONT.to_string()
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct ProjectGate {
    operation: GateType,
    column: usize,
    operands: Vec<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    control_count: Option<usize>,
    label: String,
    render_latex: bool,
    /// SWAP display style. Absent means Cross.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    swap_style: Option<SwapStyle>,
    /// Connection treatment for an interaction-rotation box. Missing defaults to WireBreaks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    connection_style: Option<ConnectionStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    classical_output: Option<bool>,
    /// What a measurement does to its wire: `quantum`, `classical` or `end`.
    /// Absent in files before version 12, where `classical_output` decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    meter_output: Option<MeterOutput>,
    /// Destination wire a measurement routes its result to. Only meaningful for
    /// a Measurement. Absent or `null` means the result stays on the measured wire.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result_wire: Option<usize>,
    /// Connector end for a routed measurement. Absent means Arrow; only written for Join.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result_style: Option<ResultStyle>,
    /// Zero-based index in `gates` of the earlier routed measurement controlling this gate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    condition_source: Option<usize>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    connector_label: String,
    /// Wires of controls added to the gate, apart from those in `operands`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    controls: Option<Vec<usize>>,
    /// Wires whose control is open. Absent means every control is filled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    open_controls: Option<Vec<usize>>,
    /// Present (and true) when the condition acts on a measured 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    condition_open: Option<bool>,
}

impl Project {
    pub(crate) fn capture(document: &CircuitDocument) -> Self {
        Self {
            version: VERSION,
            rows: document.rows(),
            columns: document.columns(),
            name: document.name().to_string(),
            figure: document.render_settings,
            text_font: document.text_font().to_string(),
            math_font: document.math_font().to_string(),
            wire_labels: document.wire_labels().to_vec(),
            span_labels: document.span_labels().to_vec(),
            lines: document
                .lines()
                .map(|line| match line.kind().clone() {
                    LineKind::Barrier { first, last } => ProjectLine::Barrier { boundary: line.boundary(), first_wire: first, last_wire: last },
                    LineKind::Slice { title, latex } => ProjectLine::Slice { boundary: line.boundary(), title, render_latex: latex },
                })
                .collect(),
            gates: document
                .gates()
                .map(|gate| ProjectGate {
                    operation: gate.operation().clone(),
                    column: gate.column(),
                    operands: gate.operands().to_vec(),
                    control_count: (*gate.operation() == GateType::CNOT)
                        .then(|| gate.cnot_wires().0.len()),
                    label: gate.label.clone(),
                    render_latex: gate.render_latex,
                    swap_style: (*gate.operation() == GateType::Swap).then(|| gate.swap_style()),
                    connection_style: gate.operation().has_connection_style().then(|| gate.connection_style()),
                    classical_output: (*gate.operation() == GateType::Measurement).then(|| gate.classical_output()),
                    meter_output: (*gate.operation() == GateType::Measurement).then(|| gate.meter_output()),
                    result_wire: (*gate.operation() == GateType::Measurement).then(|| gate.result_wire()).flatten(),
                    // Arrow is implicit, so only a routed measurement's Join is stored.
                    result_style: (*gate.operation() == GateType::Measurement
                        && gate.result_wire().is_some()
                        && gate.result_style() != ResultStyle::Arrow)
                        .then(|| gate.result_style()),
                    condition_source: gate.condition_source().and_then(|source| document.gates().position(|g| g.id() == source)),
                    connector_label: gate.connector_label().to_string(),
                    controls: (!gate.added_controls().is_empty()).then(|| gate.added_controls().to_vec()),
                    open_controls: (!gate.open_controls().is_empty()).then(|| gate.open_controls().to_vec()),
                    condition_open: gate.condition_open().then_some(true),
                })
                .collect(),
        }
    }

    pub(crate) fn into_document(self) -> Result<CircuitDocument> {
        if self.rows > CircuitDocument::MAX_ROWS {
            anyhow::bail!(
                "This project has {} qubits; at most {} are supported",
                self.rows,
                CircuitDocument::MAX_ROWS
            );
        }
        let mut document = CircuitDocument::new(self.rows, self.columns).with_context(|| {
            format!(
                "Invalid grid dimensions: expected positive rows and columns with at most {} cells",
                CircuitDocument::MAX_CELLS
            )
        })?;
        let figure = self.figure;
        for (name, value, min, max) in [
            (
                "gate size",
                figure.gate_size,
                limits::GATE_SIZE_MIN,
                limits::GATE_SIZE_MAX,
            ),
            (
                "gate label font size",
                figure.gate_label_font_size(),
                limits::GATE_LABEL_FONT_SIZE_MIN,
                limits::GATE_LABEL_FONT_SIZE_MAX,
            ),
            (
                "line thickness",
                figure.line_thickness,
                limits::LINE_THICKNESS_MIN,
                limits::LINE_THICKNESS_MAX,
            ),
            (
                "corner radius",
                figure.corner_radius,
                limits::CORNER_RADIUS_MIN,
                limits::CORNER_RADIUS_MAX,
            ),
            (
                "row gap",
                figure.row_gap,
                limits::ROW_GAP_MIN,
                limits::ROW_GAP_MAX,
            ),
            (
                "column gap",
                figure.column_gap,
                limits::COLUMN_GAP_LEGACY_MIN,
                limits::COLUMN_GAP_MAX,
            ),
        ] {
            ensure!(
                (min..=max).contains(&value),
                "Invalid {name}: expected {min}–{max}"
            );
        }
        document.render_settings = figure;
        ensure!(self.name.is_empty() || self.version >= NAME_VERSION, "name needs project version {NAME_VERSION}");
        ensure!(!self.name.contains(['\r', '\n']), "Invalid name: contains a line break");
        ensure!(!self.name.chars().any(char::is_control), "Invalid name: contains a control character");
        ensure!(
            self.name.chars().count() <= crate::models::MAX_NAME_CHARS,
            "Invalid name: longer than {} characters", crate::models::MAX_NAME_CHARS
        );
        document.set_name(&self.name);
        ensure!(!self.text_font.trim().is_empty(), "Invalid text font: name is empty");
        document.set_text_font(&self.text_font);
        ensure!(!self.math_font.trim().is_empty(), "Invalid math font: name is empty");
        document.set_math_font(&self.math_font);

        let mut routed = Vec::new();
        let mut conditions = Vec::new();
        let mut connector_labels = Vec::new();
        let mut open_conditions = Vec::new();
        let mut added_controls = Vec::new();
        let mut open_controls = Vec::new();
        // Saved gates may follow a classical-output meter; the rule guards edits.
        document.set_lenient(true);
        for (index, gate) in self.gates.into_iter().enumerate() {
            ensure!(
                matches!(
                    gate.operation,
                    GateType::SingleQubit | GateType::CNOT | GateType::Swap | GateType::CZ | GateType::ControlledPhase | GateType::RXX | GateType::RYY | GateType::RZZ | GateType::MultiQubit | GateType::Measurement | GateType::Reset
                ),
                "Unsupported gate type for gate {}: {}",
                index + 1,
                gate.operation.display_name()
            );
            ensure!(
                gate.operation != GateType::Swap || self.version >= SWAP_VERSION,
                "SWAP for gate {} needs project version {SWAP_VERSION}",
                index + 1
            );
            ensure!(
                !matches!(gate.operation, GateType::CZ | GateType::ControlledPhase) || self.version >= CZ_VERSION,
                "{} for gate {} needs project version {CZ_VERSION}",
                gate.operation.display_name(),
                index + 1
            );
            ensure!(
                !matches!(gate.operation, GateType::RXX | GateType::RYY | GateType::RZZ) || self.version >= INTERACTION_VERSION,
                "{} for gate {} needs project version {INTERACTION_VERSION}", gate.operation.display_name(), index + 1
            );
            ensure!(gate.operation != GateType::MultiQubit || self.version >= BLOCK_VERSION,
                "Block for gate {} needs project version {BLOCK_VERSION}", index + 1);
            ensure!(gate.operation != GateType::Measurement || self.version >= CLASSICAL_VERSION,
                "Measurement for gate {} needs project version {CLASSICAL_VERSION}", index + 1);
            ensure!(gate.operation != GateType::Reset || self.version >= WIRE_LIFETIME_VERSION,
                "Reset for gate {} needs project version {WIRE_LIFETIME_VERSION}", index + 1);
            ensure!(gate.operation == GateType::Measurement || gate.meter_output.is_none(), "Unexpected meter_output for gate {}", index + 1);
            ensure!(gate.meter_output.is_none() || self.version >= WIRE_LIFETIME_VERSION,
                "meter_output for gate {} needs project version {WIRE_LIFETIME_VERSION}", index + 1);
            if let (Some(output), Some(classical)) = (gate.meter_output, gate.classical_output) {
                ensure!(classical == (output == MeterOutput::Classical), "classical_output disagrees with meter_output for gate {}", index + 1);
            }
            // SWAP and CZ carry no label or LaTeX flag.
            let has_label = !matches!(gate.operation, GateType::Swap | GateType::CZ);
            let is_swap = gate.operation == GateType::Swap;
            ensure!(
                is_swap || gate.swap_style.is_none(),
                "Unexpected swap_style for gate {}",
                index + 1
            );
            ensure!(
                gate.operation.has_connection_style() || gate.connection_style.is_none(),
                "Unexpected connection_style for gate {}",
                index + 1
            );
            ensure!(gate.operation == GateType::Measurement || gate.classical_output.is_none(), "Unexpected classical_output for gate {}", index + 1);
            ensure!(
                gate.operation == GateType::Measurement || gate.result_wire.is_none(),
                "Unexpected result_wire for gate {}",
                index + 1
            );
            ensure!(
                gate.result_wire.is_none() || self.version >= RESULT_WIRE_VERSION,
                "result_wire for gate {} needs project version {RESULT_WIRE_VERSION}",
                index + 1
            );
            ensure!(
                gate.result_style.is_none() || (gate.operation == GateType::Measurement && gate.result_wire.is_some()),
                "Unexpected result_style for gate {}",
                index + 1
            );
            ensure!(
                gate.result_style.is_none() || self.version >= RESULT_WIRE_VERSION,
                "result_style for gate {} needs project version {RESULT_WIRE_VERSION}",
                index + 1
            );
            let swap_style = gate.swap_style.unwrap_or_default();
            let connection_style = gate.connection_style.unwrap_or_default();
            let is_measurement = gate.operation == GateType::Measurement;
            let is_single_qubit = gate.operation == GateType::SingleQubit;
            let placement = match (self.version, &gate.operation, gate.control_count) {
                (version, GateType::CNOT, Some(count)) if version > LEGACY_VERSION => {
                    document.place_cnot(gate.column, gate.operands, count, &gate.label)
                }
                (version, GateType::CNOT, None) if version > LEGACY_VERSION => {
                    anyhow::bail!("Missing control_count for gate {}", index + 1);
                }
                // A SWAP carries no label or LaTeX flag.
                (_, GateType::Swap, None) => {
                    document.place(GateType::Swap, gate.column, gate.operands, "")
                }
                // So does a CZ.
                (_, GateType::CZ, None) => {
                    document.place(GateType::CZ, gate.column, gate.operands, "")
                }
                (_, _, Some(_)) => {
                    anyhow::bail!("Unexpected control_count for gate {}", index + 1);
                }
                (_, _, None) => {
                    document.place(gate.operation, gate.column, gate.operands, &gate.label)
                }
            };
            let id = placement.map_err(|error| {
                anyhow::anyhow!("Invalid placement for gate {}: {error:?}", index + 1)
            })?;
            document.set_gate_latex(id, gate.render_latex && has_label);
            document.set_swap_style(id, swap_style);
            document.set_connection_style(id, connection_style);
            if let Some(wires) = gate.controls {
                ensure!(self.version >= CONTROLS_VERSION, "controls for gate {} needs project version {CONTROLS_VERSION}", index + 1);
                ensure!(document.gate(id).is_some_and(|gate| gate.operation().can_take_controls()) && !wires.is_empty(),
                    "Unexpected controls for gate {}", index + 1);
                added_controls.push((index, id, wires));
            }
            if let Some(wires) = gate.open_controls {
                ensure!(self.version >= OPEN_CONTROL_VERSION, "open_controls for gate {} needs project version {OPEN_CONTROL_VERSION}", index + 1);
                open_controls.push((index, id, wires));
            }
            if !gate.connector_label.is_empty() {
                ensure!(self.version >= CONNECTOR_LABEL_VERSION, "connector_label for gate {} needs project version {CONNECTOR_LABEL_VERSION}", index + 1);
                connector_labels.push((index, id, gate.connector_label));
            }
            if is_measurement {
                document.set_meter_output(id, gate.meter_output.unwrap_or(if gate.classical_output.unwrap_or(true) {
                    MeterOutput::Classical
                } else {
                    MeterOutput::Quantum
                }));
                document.set_result_style(id, gate.result_style.unwrap_or_default());
                if let Some(wire) = gate.result_wire {
                    routed.push((index, id, wire));
                }
            }
            if let Some(source_index) = gate.condition_source {
                ensure!(self.version >= FEEDBACK_VERSION, "condition_source for gate {} needs project version {FEEDBACK_VERSION}", index + 1);
                ensure!(is_single_qubit || self.version >= CONDITION_ANY_GATE_VERSION,
                    "condition_source for gate {} needs project version {CONDITION_ANY_GATE_VERSION}", index + 1);
                conditions.push((index, id, source_index));
            }
            if let Some(open) = gate.condition_open {
                ensure!(self.version >= OPEN_CONTROL_VERSION, "condition_open for gate {} needs project version {OPEN_CONTROL_VERSION}", index + 1);
                ensure!(gate.condition_source.is_some(), "Unexpected condition_open for gate {}: it has no condition", index + 1);
                if open {
                    open_conditions.push(id);
                }
            }
        }
        // Wire labels go in after the gates so that older files with gates on
        // a classical wire still open; the classical-wire rule guards edits.
        if self.version >= WIRE_LABEL_VERSION {
            ensure!(document.load_wire_labels(self.wire_labels), "Wire label count must match the number of wires");
        }
        if self.version < CLASSICAL_VERSION { for wire in 0..document.rows() { document.set_wire_classical(wire, false); } }
        ensure!(self.span_labels.is_empty() || self.version >= SPAN_LABEL_VERSION, "span_labels need project version {SPAN_LABEL_VERSION}");
        for (index, label) in self.span_labels.iter().enumerate() {
            let number = index + 1;
            ensure!(!label.text.trim().is_empty(), "Invalid span label {number}: it has no text");
            ensure!(label.side == crate::models::LabelSide::Right || label.first < label.last,
                "Invalid span label {number}: a left-hand brace needs two wires");
            document.set_end_label(label.side, label.first, label.last, &label.text, label.render_latex, None)
                .map_err(|reason| anyhow::anyhow!("Invalid span label {number}: {reason}"))?;
        }
        // Routing is checked as an edit: destinations must be classical in their column.
        document.set_lenient(false);
        // Added controls and routes go in only once every gate is placed, so the
        // overlap check sees the whole column whatever order the file lists gates in.
        for (index, id, wires) in added_controls {
            document.set_controls(id, wires).map_err(|error| {
                anyhow::anyhow!("Invalid controls for gate {}: {error:?}", index + 1)
            })?;
        }
        for (index, id, wires) in open_controls {
            let has_controls = document.gate(id).is_some_and(|gate| !gate.control_wires().is_empty());
            ensure!(has_controls, "Unexpected open_controls for gate {}: it has no controls", index + 1);
            for wire in wires {
                ensure!(document.gate(id).is_some_and(|gate| gate.control_wires().contains(&wire)),
                    "Invalid open_controls for gate {}: wire {wire} is not one of its controls", index + 1);
                ensure!(document.set_control_open(id, wire, true),
                    "Invalid open_controls for gate {}: wire {wire} is repeated", index + 1);
            }
        }
        for (index, id, wire) in routed {
            document.set_result_wire(id, Some(wire)).map_err(|error| {
                anyhow::anyhow!("Invalid result wire for gate {}: {error:?}", index + 1)
            })?;
        }
        for (index, id, source_index) in conditions {
            let source = document.gates().nth(source_index).map(|g| g.id()).with_context(|| format!("Invalid condition source for gate {}", index + 1))?;
            document.set_condition_source(id, Some(source)).map_err(|error| anyhow::anyhow!("Invalid condition source for gate {}: {error:?}", index + 1))?;
        }
        for id in open_conditions {
            document.set_condition_open(id, true);
        }
        // Ended wires and Resets exist only from this version on, so a gate on an ended
        // wire or a Reset on a classical one means a damaged file. Gates after a
        // classical-output meter stay accepted for older files, which may hold them.
        if self.version >= WIRE_LIFETIME_VERSION {
            document.check_lifetimes().map_err(|error| anyhow::anyhow!("Invalid wire lifetime: {error:?}"))?;
        }
        for (index, id, label) in connector_labels {
            ensure!(document.gate(id).is_some_and(|gate| gate.has_connector()), "Connector label for gate {} requires a connector", index + 1);
            document.set_connector_label(id, &label);
        }
        ensure!(self.lines.is_empty() || self.version >= LINE_VERSION, "lines need project version {LINE_VERSION}");
        for (index, line) in self.lines.into_iter().enumerate() {
            let (boundary, kind) = match line {
                ProjectLine::Barrier { boundary, first_wire, last_wire } => (boundary, LineKind::Barrier { first: first_wire, last: last_wire }),
                ProjectLine::Slice { boundary, title, render_latex } => {
                    ensure!(title == clean_title(&title), "Invalid title for line {}", index + 1);
                    (boundary, LineKind::Slice { title, latex: render_latex })
                }
            };
            ensure!(boundary <= document.columns(), "Invalid boundary for line {}", index + 1);
            document.add_line(boundary, kind).map_err(|error| anyhow::anyhow!("Invalid line {}: {}", index + 1, error.message()))?;
        }
        Ok(document)
    }

    /// Parse a project from the bytes of a project file.
    pub(crate) fn from_bytes(bytes: &[u8]) -> Result<CircuitDocument> {
        let value: serde_json::Value =
            serde_json::from_slice(bytes).context("Invalid project JSON")?;
        let version = value
            .get("version")
            .and_then(serde_json::Value::as_u64)
            .context("Missing or invalid project version")?;
        ensure!(
            (u64::from(LEGACY_VERSION)..=u64::from(VERSION)).contains(&version),
            "Unsupported project version {version}"
        );
        serde_json::from_value::<Self>(value)
            .with_context(|| format!("Invalid version {version} project"))?
            .into_document()
    }

    /// Serialize to the project file format: pretty JSON with a trailing newline.
    pub(crate) fn to_bytes(&self) -> Result<Vec<u8>> {
        let mut bytes = serde_json::to_vec_pretty(self)?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn read(path: &Path) -> Result<CircuitDocument> {
        let bytes =
            std::fs::read(path).with_context(|| format!("Could not read {}", path.display()))?;
        Self::from_bytes(&bytes)
    }

    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn write(&self, path: &Path) -> Result<()> {
        crate::file_io::write_atomic(path, &self.to_bytes()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::lock_ids;

    /// The project file bytes must not change: the golden files were written by the
    /// original writer (pretty JSON plus a trailing newline). Set `UPDATE_GOLDEN=1`
    /// to rewrite them after an intended format change.
    #[test]
    fn reference_circuits_match_the_golden_project_files() {
        let _guard = lock_ids();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/project");
        for (name, document) in crate::test_circuits::circuits() {
            // every_gate holds gates the format writes but cannot load back (TwoQubit, Toffoli).
            if name == "every_gate" {
                continue;
            }
            let project = Project::capture(&document);
            let bytes = project.to_bytes().unwrap();
            let path = dir.join(format!("{name}.json"));
            if std::env::var_os("UPDATE_GOLDEN").is_some() {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(&path, &bytes).unwrap();
            }
            let golden = std::fs::read(&path).unwrap_or_else(|_| panic!("missing {}", path.display()));
            assert!(golden == bytes, "project bytes for the {name} reference circuit changed");
            assert!(golden.ends_with(b"}\n"));
            let reopened = Project::from_bytes(&golden).unwrap();
            assert_eq!(Project::capture(&reopened), project);
        }
    }

    #[test]
    fn from_bytes_rejects_invalid_json_and_out_of_range_versions() {
        let error = Project::from_bytes(b"not json").unwrap_err();
        assert!(error.to_string().contains("Invalid project JSON"));
        let error = Project::from_bytes(b"{}").unwrap_err();
        assert!(error.to_string().contains("Missing or invalid project version"));
        for version in [0, VERSION + 1] {
            let bytes = serde_json::to_vec(&serde_json::json!({ "version": version })).unwrap();
            let error = Project::from_bytes(&bytes).unwrap_err();
            assert!(error.to_string().contains("Unsupported project version"), "{error}");
        }
    }

    #[test]
    fn projects_with_more_than_the_maximum_wires_are_rejected() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("tall.qcd");
        let document = CircuitDocument::new(CircuitDocument::MAX_ROWS, 4).unwrap();
        Project::capture(&document).write(&path).unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        value["rows"] = serde_json::json!(CircuitDocument::MAX_ROWS + 1);
        std::fs::write(&path, value.to_string()).unwrap();
        let error = Project::read(&path).err().expect("too many wires must be rejected");
        assert!(error.to_string().contains("at most"), "{error}");
    }

    #[test]
    fn many_wire_circuit_round_trips_and_exports_text_formats() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("wide.qcd");
        let mut original = CircuitDocument::new(CircuitDocument::MAX_ROWS, 12).unwrap();
        for row in 0..CircuitDocument::MAX_ROWS {
            original.place(GateType::SingleQubit, row % 4, vec![row], "H").unwrap();
        }
        original.place(GateType::CNOT, 6, vec![39, 38], "").unwrap();
        let expected = Project::capture(&original);
        expected.write(&path).unwrap();
        let reopened = Project::read(&path).unwrap();
        assert_eq!(reopened.rows(), CircuitDocument::MAX_ROWS);
        assert_eq!(Project::capture(&reopened), expected);
        // The editor zoom is a view setting and never reaches the file.
        assert!(!std::fs::read_to_string(&path).unwrap().contains("zoom"));

        let mut forty = CircuitDocument::new(40, 8).unwrap();
        for row in 0..40 {
            forty.place(GateType::SingleQubit, row % 3, vec![row], "X").unwrap();
        }
        forty.place(GateType::CNOT, 5, vec![20, 19], "").unwrap();
        let qasm = crate::qasm_export::export_openqasm(&forty).unwrap();
        assert!(qasm.contains("[40]") && qasm.contains("cx"), "{qasm}");
        let quantikz = crate::quantikz_export::export_quantikz(&forty).unwrap();
        assert!(quantikz.contains("\\begin{quantikz}"));
    }

    #[test]
    fn project_round_trips_gates_settings_and_latex() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("bell.qcd");
        let mut original = CircuitDocument::new(4, 7).unwrap();
        let mut figure = serde_json::to_value(RenderSettings::new(51.5, 2.5, 9.0, 3.5, 12.5)).unwrap();
        figure["gate_label_font_size"] = serde_json::json!(24.5);
        original.render_settings = serde_json::from_value(figure).unwrap();
        let id = original
            .place(GateType::SingleQubit, 0, vec![0], r"\frac{H}{2}")
            .unwrap();
        original.set_gate_latex(id, true);
        original.place(GateType::CNOT, 2, vec![1, 0], "").unwrap();

        let expected = Project::capture(&original);
        expected.write(&path).unwrap();
        let reopened = Project::read(&path).unwrap();
        assert_eq!(Project::capture(&reopened), expected);
        assert_eq!(reopened.render_settings.gate_label_font_size(), 24.5);
        assert_eq!(reopened.gates().nth(1).unwrap().operands(), &[1, 0]);
    }

    #[test]
    fn name_round_trips_and_older_files_open_unnamed() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("named.qcd");
        let mut original = CircuitDocument::new(2, 2).unwrap();
        assert!(original.set_name("Teleport: v2 \u{2014} \u{732b}"));
        let expected = Project::capture(&original);
        expected.write(&path).unwrap();
        assert_eq!(Project::read(&path).unwrap().name(), "Teleport: v2 \u{2014} \u{732b}");
        let stored = serde_json::to_value(&expected).unwrap();
        assert_eq!(stored["version"], VERSION);
        assert_eq!(stored["name"], "Teleport: v2 \u{2014} \u{732b}");

        // A version 12 file has no name field and opens unnamed.
        let mut legacy = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        legacy["version"] = serde_json::json!(WIRE_LIFETIME_VERSION);
        legacy.as_object_mut().unwrap().remove("name");
        let document = Project::from_bytes(&serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert_eq!(document.name(), "");

        // A name in a file that predates the field is damage, not data.
        legacy["name"] = serde_json::json!("Early");
        let error = Project::from_bytes(&serde_json::to_vec(&legacy).unwrap()).unwrap_err();
        assert!(error.to_string().contains("needs project version 13"), "{error:#}");

        // A name with a line break cannot come from the editor.
        let mut broken = serde_json::to_value(&expected).unwrap();
        broken["name"] = serde_json::json!("two\nlines");
        let error = Project::from_bytes(&serde_json::to_vec(&broken).unwrap()).unwrap_err();
        assert!(error.to_string().contains("line break"), "{error:#}");

        // Other control characters and over-long names are rejected too.
        for bad in ["tab\there", "nul\u{0}", "esc\u{1b}[0m", "del\u{7f}", "c1\u{85}"] {
            broken["name"] = serde_json::json!(bad);
            let error = Project::from_bytes(&serde_json::to_vec(&broken).unwrap()).unwrap_err();
            assert!(error.to_string().contains("control character"), "{bad:?}: {error:#}");
        }
        let cap = crate::models::MAX_NAME_CHARS;
        broken["name"] = serde_json::json!("x".repeat(cap + 1));
        let error = Project::from_bytes(&serde_json::to_vec(&broken).unwrap()).unwrap_err();
        assert!(error.to_string().contains("longer than"), "{error:#}");
        // Exactly the cap, in multi-byte characters, still loads.
        broken["name"] = serde_json::json!("é".repeat(cap));
        assert_eq!(Project::from_bytes(&serde_json::to_vec(&broken).unwrap()).unwrap().name().chars().count(), cap);
    }

    #[test]
    fn text_font_round_trips_and_legacy_files_open_with_the_default() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("font.qcd");
        let mut original = CircuitDocument::new(2, 2).unwrap();
        assert!(original.set_text_font("Serif"));
        let expected = Project::capture(&original);
        expected.write(&path).unwrap();
        assert_eq!(Project::read(&path).unwrap().text_font(), "Serif");
        assert_eq!(serde_json::to_value(&expected).unwrap()["version"], VERSION);

        let mut legacy = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        legacy.as_object_mut().unwrap().remove("text_font");
        std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert_eq!(Project::read(&path).unwrap().text_font(), crate::fonts::DEFAULT_FAMILY);
    }

    #[test]
    fn empty_text_font_in_a_project_is_rejected() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("empty-font.qcd");
        let mut project = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        project["text_font"] = serde_json::json!("   ");
        std::fs::write(&path, serde_json::to_vec(&project).unwrap()).unwrap();
        let error = Project::read(&path).unwrap_err().to_string();
        assert!(error.contains("Invalid text font"), "{error}");
    }

    #[test]
    fn math_font_round_trips_and_legacy_files_open_with_the_default() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("math-font.qcd");
        let mut original = CircuitDocument::new(2, 2).unwrap();
        assert!(original.set_math_font("STIX Two Math"));
        let expected = Project::capture(&original);
        expected.write(&path).unwrap();
        assert_eq!(Project::read(&path).unwrap().math_font(), "STIX Two Math");
        assert_eq!(serde_json::to_value(&expected).unwrap()["version"], VERSION);
        assert_eq!(serde_json::to_value(&expected).unwrap()["math_font"], "STIX Two Math");

        let mut legacy = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        legacy.as_object_mut().unwrap().remove("math_font");
        std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert_eq!(Project::read(&path).unwrap().math_font(), crate::fonts::DEFAULT_MATH_FAMILY);
    }

    #[test]
    fn empty_math_font_in_a_project_is_rejected() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("empty-math-font.qcd");
        let mut project = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        project["math_font"] = serde_json::json!("   ");
        std::fs::write(&path, serde_json::to_vec(&project).unwrap()).unwrap();
        let error = Project::read(&path).unwrap_err().to_string();
        assert!(error.contains("Invalid math font"), "{error}");
    }

    #[test]
    fn unknown_math_font_name_is_kept_on_load() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("unknown-math-font.qcd");
        let mut project = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        project["math_font"] = serde_json::json!("Cambria Math");
        std::fs::write(&path, serde_json::to_vec(&project).unwrap()).unwrap();
        assert_eq!(Project::read(&path).unwrap().math_font(), "Cambria Math");
    }

    #[test]
    fn legacy_column_gaps_are_preserved_on_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("legacy-gap.qcd");
        for version in [1, 6] {
            for gap in 1..=5 {
                let mut project = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
                project["version"] = serde_json::json!(version);
                project["figure"]["column_gap"] = serde_json::json!(gap);
                std::fs::write(&path, serde_json::to_vec(&project).unwrap()).unwrap();
                let document = Project::read(&path).unwrap();
                assert_eq!(document.render_settings.column_gap, gap as f32);
                Project::capture(&document).write(&path).unwrap();
                assert_eq!(Project::read(&path).unwrap().render_settings.column_gap, gap as f32);
            }
        }
    }

    #[test]
    fn reads_legacy_control_target_order_and_saves_explicit_roles() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("legacy.qcd");
        let mut legacy = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        legacy["version"] = serde_json::json!(1);
        legacy["figure"].as_object_mut().unwrap().remove("gate_label_font_size");
        legacy["gates"] = serde_json::json!([{
            "operation": "cnot", "column": 2, "operands": [2, 0],
            "label": "", "render_latex": false,
        }]);
        std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let mut document = Project::read(&path).unwrap();
        assert_eq!(document.gates().next().unwrap().cnot_wires(), (&[2][..], &[0][..]));
        assert_eq!(document.render_settings.gate_label_font_size(), 16.0);

        let id = document.gates().next().unwrap().id();
        document.set_operands(id, vec![2, 1, 0], 2).unwrap();
        let expected = Project::capture(&document);
        expected.write(&path).unwrap();
        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["version"], VERSION);
        assert_eq!(stored["gates"][0]["control_count"], 2);
        assert_eq!(Project::capture(&Project::read(&path).unwrap()), expected);
    }

    #[test]
    fn swap_round_trips_and_older_versions_reject_it() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("swap.qcd");
        let mut original = CircuitDocument::default();
        original.place(GateType::Swap, 1, vec![2, 0], "").unwrap();
        let expected = Project::capture(&original);
        expected.write(&path).unwrap();
        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["version"], VERSION);
        assert_eq!(stored["gates"][0]["operation"], "swap");
        assert!(stored["gates"][0].get("control_count").is_none());
        let reopened = Project::read(&path).unwrap();
        assert_eq!(Project::capture(&reopened), expected);
        assert_eq!(reopened.gates().next().unwrap().operation(), &GateType::Swap);

        for version in [1, 2] {
            let mut old = stored.clone();
            old["version"] = serde_json::json!(version);
            std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
            let error = Project::read(&path).err().unwrap().to_string();
            assert!(error.contains("needs project version 3"), "{error}");
        }
    }

    #[test]
    fn cz_and_controlled_phase_round_trip_and_older_versions_reject_them() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("cz.qcd");
        let mut original = CircuitDocument::default();
        original.place(GateType::CZ, 0, vec![2, 0], "").unwrap();
        let phase = original.place(GateType::ControlledPhase, 1, vec![1, 0], r"\pi/4").unwrap();
        original.set_gate_latex(phase, true);
        original.place(GateType::ControlledPhase, 2, vec![1, 2], "a").unwrap();
        let expected = Project::capture(&original);
        expected.write(&path).unwrap();
        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["version"], VERSION);
        assert_eq!(stored["gates"][0]["operation"], "cz");
        assert_eq!(stored["gates"][1]["operation"], "controlled_phase");
        assert!(stored["gates"][0].get("control_count").is_none());
        assert!(stored["gates"][0].get("swap_style").is_none());
        let reopened = Project::read(&path).unwrap();
        assert_eq!(Project::capture(&reopened), expected);
        let gates: Vec<_> = reopened.gates().collect();
        assert_eq!(gates[0].operation(), &GateType::CZ);
        assert_eq!(gates[0].pair_wires(), [2, 0]);
        // Control first: the order is kept and there is no control_count.
        assert_eq!(gates[1].pair_wires(), [1, 0]);
        assert!(stored["gates"][1].get("control_count").is_none());
        assert_eq!((gates[1].label.as_str(), gates[1].render_latex), (r"\pi/4", true));
        assert_eq!((gates[2].label.as_str(), gates[2].render_latex), ("a", false));

        for version in [1, 2, 3] {
            let mut old = stored.clone();
            old["version"] = serde_json::json!(version);
            std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
            let error = Project::read(&path).err().unwrap().to_string();
            assert!(error.contains("needs project version 4"), "{error}");
        }
        // Older versions keep opening when they hold no new gate type.
        let mut v3 = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        v3["version"] = serde_json::json!(3);
        v3["gates"] = serde_json::json!([
            {"operation": "swap", "column": 0, "operands": [0, 1], "label": "", "render_latex": false},
        ]);
        std::fs::write(&path, serde_json::to_vec(&v3).unwrap()).unwrap();
        assert!(Project::read(&path).is_ok());
        // A CZ with a control count is malformed.
        let mut bad = stored.clone();
        bad["gates"][0]["control_count"] = serde_json::json!(1);
        std::fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
        assert!(Project::read(&path).is_err());
    }

    #[test]
    fn interaction_rotation_projects_require_version_five_and_round_trip() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("interactions.qcd");
        let mut document = CircuitDocument::default();
        for (column, operation) in [GateType::RXX, GateType::RYY, GateType::RZZ].into_iter().enumerate() {
            let id = document.place(operation, column, vec![2, 0], r"R_{XX}(\theta)").unwrap();
            document.set_gate_latex(id, true);
            if column == 1 {
                document.set_connection_style(id, ConnectionStyle::ConnectionMarkers);
            }
        }
        let expected = Project::capture(&document);
        expected.write(&path).unwrap();
        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["version"], VERSION);
        assert_eq!(stored["gates"][0]["connection_style"], "wire_breaks");
        assert_eq!(stored["gates"][1]["connection_style"], "connection_markers");
        assert_eq!(Project::capture(&Project::read(&path).unwrap()), expected);
        let mut without_style = stored.clone();
        without_style["gates"][0].as_object_mut().unwrap().remove("connection_style");
        std::fs::write(&path, serde_json::to_vec(&without_style).unwrap()).unwrap();
        let reopened = Project::read(&path).unwrap();
        assert_eq!(reopened.gates().next().unwrap().connection_style(), ConnectionStyle::WireBreaks);
        let mut old = stored;
        old["version"] = serde_json::json!(4);
        std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
        assert!(Project::read(&path).unwrap_err().to_string().contains("needs project version 5"));
    }

    #[test]
    fn block_round_trips_skipped_wires_and_requires_version_six() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("block.qcd");
        let mut document = CircuitDocument::new(5, 2).unwrap();
        let id = document.place(GateType::MultiQubit, 0, vec![0, 2, 4], "U_{abc}").unwrap();
        document.set_gate_latex(id, true);
        document.set_connection_style(id, ConnectionStyle::ConnectionMarkers);
        let expected = Project::capture(&document);
        expected.write(&path).unwrap();
        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["version"], VERSION);
        assert_eq!(stored["gates"][0]["operands"], serde_json::json!([0, 2, 4]));
        assert_eq!(stored["gates"][0]["connection_style"], "connection_markers");
        assert_eq!(Project::capture(&Project::read(&path).unwrap()), expected);
        let mut old = stored;
        old["version"] = serde_json::json!(5);
        std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
        assert!(Project::read(&path).unwrap_err().to_string().contains("needs project version 6"));
    }

    #[test]
    fn swap_style_persists_and_defaults_to_cross() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("style.qcd");
        let mut original = CircuitDocument::default();
        let crossing = original.place(GateType::Swap, 0, vec![0, 1], "").unwrap();
        original.place(GateType::Swap, 1, vec![0, 1], "").unwrap();
        original.set_swap_style(crossing, SwapStyle::Crossing);
        let expected = Project::capture(&original);
        expected.write(&path).unwrap();
        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["version"], VERSION);
        assert_eq!(stored["gates"][0]["swap_style"], "crossing");
        assert_eq!(stored["gates"][1]["swap_style"], "cross");
        let reopened = Project::read(&path).unwrap();
        assert_eq!(Project::capture(&reopened), expected);
        assert_eq!(reopened.gates().next().unwrap().swap_style(), SwapStyle::Crossing);

        // A file without the field opens as Cross; other gates reject it.
        let mut plain = stored.clone();
        for gate in plain["gates"].as_array_mut().unwrap() {
            gate.as_object_mut().unwrap().remove("swap_style");
        }
        std::fs::write(&path, serde_json::to_vec(&plain).unwrap()).unwrap();
        let reopened = Project::read(&path).unwrap();
        assert!(reopened.gates().all(|g| g.swap_style() == SwapStyle::Cross));
        let mut stray = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        stray["gates"] = serde_json::json!([
            {"operation": "single_qubit", "column": 0, "operands": [0], "label": "H", "render_latex": false, "swap_style": "crossing"},
        ]);
        std::fs::write(&path, serde_json::to_vec(&stray).unwrap()).unwrap();
        let error = Project::read(&path).err().unwrap().to_string();
        assert!(error.contains("Unexpected swap_style for gate 1"), "{error}");
    }

    #[test]
    fn version_two_projects_still_open() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("v2.qcd");
        let mut v2 = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        v2["version"] = serde_json::json!(2);
        v2["gates"] = serde_json::json!([
            {"operation": "cnot", "column": 0, "operands": [2, 0, 1], "control_count": 2, "label": "", "render_latex": false},
        ]);
        std::fs::write(&path, serde_json::to_vec(&v2).unwrap()).unwrap();
        let document = Project::read(&path).unwrap();
        assert_eq!(document.gates().next().unwrap().cnot_wires(), (&[2, 0][..], &[1][..]));
    }

    #[test]
    fn empty_project_can_replace_an_existing_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("empty.qcd");
        std::fs::write(&path, "old contents").unwrap();
        let original = CircuitDocument::new(2, 6).unwrap();
        let expected = Project::capture(&original);
        expected.write(&path).unwrap();
        assert_eq!(Project::capture(&Project::read(&path).unwrap()), expected);
    }

    #[test]
    fn wire_labels_and_styles_round_trip_in_version_eight_and_validate_count() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("wire-labels.qcd");
        let mut document = CircuitDocument::new(2, 1).unwrap();
        document.set_wire_label(0, crate::models::WireLabel { text: "input".into(), render_latex: false, classical: false });
        document.set_wire_label(1, crate::models::WireLabel { text: r"|0\rangle".into(), render_latex: true, classical: false });
        document.set_wire_classical(1, true);
        let expected = Project::capture(&document);
        expected.write(&path).unwrap();
        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["version"], VERSION);
        assert_eq!(Project::capture(&Project::read(&path).unwrap()), expected);
        let mut legacy = stored.clone();
        legacy["version"] = serde_json::json!(7);
        for wire in legacy["wire_labels"].as_array_mut().unwrap() { wire.as_object_mut().unwrap().remove("classical"); }
        std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert!(!Project::read(&path).unwrap().wire_label(1).unwrap().classical);
        let mut invalid = stored;
        invalid["wire_labels"].as_array_mut().unwrap().pop();
        std::fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
        assert!(Project::read(&path).unwrap_err().to_string().contains("Wire label count"));
    }

    #[test]
    fn measurement_output_and_classical_wire_round_trip_and_validate_version() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("measurement.qcd");
        let mut document = CircuitDocument::new(2, 2).unwrap();
        let id = document.place(GateType::Measurement, 1, vec![0], "").unwrap();
        document.set_classical_output(id, false);
        document.set_wire_classical(1, true);
        let expected = Project::capture(&document);
        expected.write(&path).unwrap();
        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["version"], VERSION);
        assert_eq!(stored["gates"][0]["classical_output"], false);
        assert_eq!(stored["wire_labels"][1]["classical"], true);
        assert_eq!(Project::capture(&Project::read(&path).unwrap()), expected);
        let mut old_version = stored.clone();
        old_version["version"] = serde_json::json!(7);
        std::fs::write(&path, serde_json::to_vec(&old_version).unwrap()).unwrap();
        assert!(Project::read(&path).unwrap_err().to_string().contains("needs project version 8"));
        let mut invalid = stored;
        invalid["gates"][0]["classical_output"] = serde_json::json!("yes");
        std::fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
        assert!(Project::read(&path).is_err());
    }

    /// `rows` blank wire labels, as a stored project carries one per wire; `classical` lists the classical wires.
    fn result_wire_labels(rows: usize, classical: &[usize]) -> serde_json::Value {
        let labels: Vec<_> = (0..rows)
            .map(|wire| serde_json::json!({"text": "", "render_latex": false, "classical": classical.contains(&wire)}))
            .collect();
        serde_json::json!(labels)
    }

    #[test]
    fn result_wire_round_trips_a_routed_measurement_and_stores_the_json() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("routed-measurement.qcd");
        let mut document = CircuitDocument::new(4, 3).unwrap();
        // A measurement on wire 0 routed to wire 2, and an ordinary gate in the
        // next column for contrast.
        let routed = document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        assert!(document.set_wire_classical(2, true));
        document.set_result_wire(routed, Some(2)).unwrap();
        document.set_classical_output(routed, false);
        document.place(GateType::SingleQubit, 1, vec![0], "H").unwrap();
        let expected = Project::capture(&document);
        expected.write(&path).unwrap();

        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["version"], VERSION);
        // The routed measurement stores its destination wire; the plain gate does not.
        assert_eq!(stored["gates"][0]["result_wire"], 2);
        assert!(stored["gates"][1].get("result_wire").is_none());
        assert_eq!(Project::capture(&Project::read(&path).unwrap()), expected);
        let reopened = Project::read(&path).unwrap();
        let gates: Vec<_> = reopened.gates().collect();
        assert_eq!(gates[0].result_wire(), Some(2));
        assert_eq!(gates[0].operands(), [0]);
        assert_eq!(gates[0].span(), 0..=2);
        assert_eq!(gates[1].result_wire(), None);
    }

    #[test]
    fn feedback_round_trips_with_regenerated_ids_and_rejects_invalid_references() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("feedback.qcd");
        let mut document = CircuitDocument::new(4, 5).unwrap();
        document.set_wire_classical(3, true);
        // Placement order deliberately differs from circuit order.
        let target = document.place(GateType::SingleQubit, 3, vec![1], "X").unwrap();
        let source = document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        document.set_result_wire(source, Some(3)).unwrap();
        document.place(GateType::Measurement, 1, vec![2], "").unwrap();
        document.set_condition_source(target, Some(source)).unwrap();
        document.set_connector_label(source, "Result & bit");
        document.set_connector_label(target, "If bit = 1");
        let expected = Project::capture(&document);
        expected.write(&path).unwrap();

        let reopened = Project::read(&path).unwrap();
        let gates: Vec<_> = reopened.gates().collect();
        assert_ne!(gates[1].id(), source);
        assert_eq!(gates[0].condition_source(), Some(gates[1].id()));
        assert_eq!(gates[0].connector_label(), "If bit = 1");
        assert_eq!(gates[1].connector_label(), "Result & bit");
        assert!(gates[2].connector_label().is_empty());
        assert_eq!(Project::capture(&reopened), expected);

        let saved = serde_json::to_value(&expected).unwrap();
        assert_eq!(saved["gates"][0]["condition_source"], 1);
        assert_eq!(saved["gates"][0]["connector_label"], "If bit = 1");
        assert!(saved["gates"][2].get("connector_label").is_none());
        for invalid_source in [100, 0, 2] {
            let mut invalid = saved.clone();
            invalid["gates"][0]["condition_source"] = serde_json::json!(invalid_source);
            std::fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
            let error = Project::read(&path).err().unwrap().to_string();
            assert!(error.contains("Invalid condition source for gate 1"), "{error}");
        }
        let mut shared = saved.clone();
        shared["gates"][2]["result_wire"] = serde_json::json!(3);
        std::fs::write(&path, serde_json::to_vec(&shared).unwrap()).unwrap();
        let reopened = Project::read(&path).unwrap();
        let gates: Vec<_> = reopened.gates().collect();
        assert_eq!(gates[0].condition_source(), Some(gates[1].id()));
        assert_eq!(gates[1].result_wire(), gates[2].result_wire());

        let mut invalid = saved.clone();
        invalid["gates"][2]["connector_label"] = serde_json::json!("No connector");
        std::fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
        let error = Project::read(&path).unwrap_err().to_string();
        assert!(error.contains("Connector label for gate 3 requires a connector"), "{error}");

        let mut legacy = saved;
        for gate in legacy["gates"].as_array_mut().unwrap() {
            gate.as_object_mut().unwrap().remove("meter_output");
        }
        legacy["version"] = serde_json::json!(10);
        std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let error = Project::read(&path).unwrap_err().to_string();
        assert!(error.contains("needs project version 11"), "{error}");
        for gate in legacy["gates"].as_array_mut().unwrap() {
            gate.as_object_mut().unwrap().remove("connector_label");
        }
        std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let reopened = Project::read(&path).unwrap();
        assert!(reopened.gates().next().unwrap().condition_source().is_some());
        assert!(reopened.gates().all(|gate| gate.connector_label().is_empty()));

        legacy["version"] = serde_json::json!(9);
        std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let error = Project::read(&path).err().unwrap().to_string();
        assert!(error.contains("needs project version 10"), "{error}");
        legacy["gates"][0].as_object_mut().unwrap().remove("condition_source");
        std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let reopened = Project::read(&path).unwrap();
        assert!(reopened.gates().all(|gate| gate.condition_source().is_none()));
    }

    #[test]
    fn an_unrouted_measurement_omits_the_result_wire_field() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("unrouted-measurement.qcd");
        let mut document = CircuitDocument::new(2, 2).unwrap();
        document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        let expected = Project::capture(&document);
        expected.write(&path).unwrap();
        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(stored["gates"][0].get("result_wire").is_none());
        assert_eq!(Project::capture(&Project::read(&path).unwrap()), expected);
    }

    #[test]
    fn a_version_eight_file_without_the_result_wire_field_still_loads() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("legacy-measurement.qcd");
        // A genuine version-8 file: a measurement with no result_wire field at all.
        let legacy = serde_json::json!({
            "version": 8,
            "rows": 2,
            "columns": 2,
            "figure": serde_json::to_value(RenderSettings::default()).unwrap(),
            "wire_labels": result_wire_labels(2, &[]),
            "gates": [
                {"operation": "measurement", "column": 0, "operands": [0], "label": "", "render_latex": false, "classical_output": true},
            ],
        });
        std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let document = Project::read(&path).unwrap();
        let gate = document.gates().next().unwrap();
        assert_eq!(gate.operation(), &GateType::Measurement);
        assert_eq!(gate.result_wire(), None);
    }

    #[test]
    fn a_result_wire_in_a_pre_nine_file_is_rejected() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("legacy-routed.qcd");
        // Field present but the declared version predates it.
        let old = serde_json::json!({
            "version": 8,
            "rows": 4,
            "columns": 2,
            "figure": serde_json::to_value(RenderSettings::default()).unwrap(),
            "wire_labels": result_wire_labels(4, &[]),
            "gates": [
                {"operation": "measurement", "column": 0, "operands": [0], "label": "", "render_latex": false, "classical_output": true, "result_wire": 2},
            ],
        });
        std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
        let error = Project::read(&path).err().unwrap().to_string();
        assert!(error.contains("needs project version 9"), "{error}");
    }

    #[test]
    fn a_result_wire_on_a_non_measurement_gate_is_rejected() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("stray-result-wire.qcd");
        let mut stray = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        stray["gates"] = serde_json::json!([
            {"operation": "single_qubit", "column": 0, "operands": [0], "label": "H", "render_latex": false, "result_wire": 2},
        ]);
        std::fs::write(&path, serde_json::to_vec(&stray).unwrap()).unwrap();
        let error = Project::read(&path).err().unwrap().to_string();
        assert!(error.contains("Unexpected result_wire for gate 1"), "{error}");
    }

    #[test]
    fn result_style_round_trips_join_and_omits_arrow() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("result-style.qcd");
        let mut document = CircuitDocument::new(4, 3).unwrap();
        let join = document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        assert!(document.set_wire_classical(2, true));
        document.set_result_wire(join, Some(2)).unwrap();
        document.set_result_style(join, ResultStyle::Join);
        let arrow = document.place(GateType::Measurement, 1, vec![1], "").unwrap();
        assert!(document.set_wire_classical(3, true));
        document.set_result_wire(arrow, Some(3)).unwrap();
        let expected = Project::capture(&document);
        expected.write(&path).unwrap();

        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["gates"][0]["result_style"], "join");
        assert!(stored["gates"][1].get("result_style").is_none());
        let reopened = Project::read(&path).unwrap();
        assert_eq!(Project::capture(&reopened), expected);
        let gates: Vec<_> = reopened.gates().collect();
        assert_eq!(gates[0].result_style(), ResultStyle::Join);
        assert_eq!(gates[1].result_style(), ResultStyle::Arrow);
    }

    #[test]
    fn cleared_and_rerouted_result_style_round_trips_as_an_equal_document() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rerouted-style.qcd");
        let mut document = CircuitDocument::new(3, 2).unwrap();
        let id = document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        assert!(document.set_wire_classical(2, true));
        document.set_result_wire(id, Some(2)).unwrap();
        document.set_result_style(id, ResultStyle::Join);
        // Clearing the route resets the connector style, so re-routing gives Arrow and the file matches.
        document.set_result_wire(id, None).unwrap();
        assert_eq!(document.gate(id).unwrap().result_style(), ResultStyle::Arrow);
        document.set_result_wire(id, Some(2)).unwrap();
        assert_eq!(document.gate(id).unwrap().result_style(), ResultStyle::Arrow);
        Project::capture(&document).write(&path).unwrap();

        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(stored["gates"][0].get("result_style").is_none());
        let reopened = Project::read(&path).unwrap();
        assert_eq!(Project::capture(&reopened), Project::capture(&document));
        assert_eq!(reopened.gates().next().unwrap().result_style(), ResultStyle::Arrow);
    }

    #[test]
    fn a_measurement_without_operands_is_rejected_not_a_crash() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("empty-operands.qcd");
        let mut broken = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        broken["gates"] = serde_json::json!([
            {"operation": "measurement", "column": 0, "operands": [], "label": "", "render_latex": false, "classical_output": true},
        ]);
        std::fs::write(&path, serde_json::to_vec(&broken).unwrap()).unwrap();
        let error = Project::read(&path).err().unwrap().to_string();
        assert!(error.contains("WrongOperandCount"), "{error}");
    }

    #[test]
    fn a_stray_result_style_is_rejected() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("stray-result-style.qcd");
        let mut stray = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        stray["gates"] = serde_json::json!([
            {"operation": "single_qubit", "column": 0, "operands": [0], "label": "H", "render_latex": false, "result_style": "join"},
        ]);
        std::fs::write(&path, serde_json::to_vec(&stray).unwrap()).unwrap();
        let error = Project::read(&path).err().unwrap().to_string();
        assert!(error.contains("Unexpected result_style for gate 1"), "{error}");

        // A measurement without a result wire rejects it too.
        stray["gates"] = serde_json::json!([
            {"operation": "measurement", "column": 0, "operands": [0], "label": "", "render_latex": false, "classical_output": true, "result_style": "join"},
        ]);
        std::fs::write(&path, serde_json::to_vec(&stray).unwrap()).unwrap();
        let error = Project::read(&path).err().unwrap().to_string();
        assert!(error.contains("Unexpected result_style for gate 1"), "{error}");

        // Version 8 predates the field.
        stray["version"] = serde_json::json!(8);
        stray["gates"] = serde_json::json!([
            {"operation": "measurement", "column": 0, "operands": [0], "label": "", "render_latex": false, "classical_output": true, "result_wire": 2, "result_style": "join"},
        ]);
        std::fs::write(&path, serde_json::to_vec(&stray).unwrap()).unwrap();
        let error = Project::read(&path).err().unwrap().to_string();
        assert!(error.contains("needs project version 9"), "{error}");
    }

    #[test]
    fn a_result_wire_may_not_repeat_the_measured_wire() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("same-wire-result.qcd");
        let mut file = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        file["version"] = serde_json::json!(VERSION);
        file["rows"] = serde_json::json!(4);
        file["wire_labels"] = result_wire_labels(4, &[]);
        file["gates"] = serde_json::json!([
            {"operation": "measurement", "column": 0, "operands": [1], "label": "", "render_latex": false, "classical_output": true, "result_wire": 1},
        ]);
        std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        let error = Project::read(&path).err().unwrap().to_string();
        assert!(error.contains("Invalid result wire for gate 1"), "{error}");
    }

    #[test]
    fn an_out_of_range_result_wire_is_rejected() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("out-of-range-result.qcd");
        // 4 rows; wire 4 is outside the grid.
        let mut file = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        file["version"] = serde_json::json!(VERSION);
        file["rows"] = serde_json::json!(4);
        file["wire_labels"] = result_wire_labels(4, &[]);
        file["gates"] = serde_json::json!([
            {"operation": "measurement", "column": 0, "operands": [0], "label": "", "render_latex": false, "classical_output": true, "result_wire": 4},
        ]);
        std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        let error = Project::read(&path).err().unwrap().to_string();
        assert!(error.contains("Invalid result wire for gate 1"), "{error}");
    }

    #[test]
    fn a_result_wire_may_not_overlap_another_gate_in_its_column() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("overlap-result.qcd");
        // Wire 0 measured, routed to classical wire 2; a quantum gate on wire 1,
        // inside the span, is in the same column and blocks it.
        let mut file = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        file["version"] = serde_json::json!(VERSION);
        file["rows"] = serde_json::json!(4);
        file["wire_labels"] = result_wire_labels(4, &[2]);
        file["gates"] = serde_json::json!([
            {"operation": "measurement", "column": 0, "operands": [0], "label": "", "render_latex": false, "classical_output": true, "result_wire": 2},
            {"operation": "single_qubit", "column": 0, "operands": [1], "label": "H", "render_latex": false},
        ]);
        std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        let error = Project::read(&path).err().unwrap().to_string();
        assert!(error.contains("Invalid result wire for gate 1"), "{error}");
        assert!(error.contains("Occupied"), "{error}");
    }

    #[test]
    fn a_result_wire_must_be_a_classical_wire() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("quantum-result-wire.qcd");
        // Version 9 routes to wire 2, but no wire is classical.
        let mut file = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        file["version"] = serde_json::json!(VERSION);
        file["rows"] = serde_json::json!(4);
        file["wire_labels"] = result_wire_labels(4, &[]);
        file["gates"] = serde_json::json!([
            {"operation": "measurement", "column": 0, "operands": [0], "label": "", "render_latex": false, "classical_output": true, "result_wire": 2},
        ]);
        std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        let error = Project::read(&path).err().unwrap().to_string();
        assert!(error.contains("Invalid result wire for gate 1"), "{error}");
    }

    #[test]
    fn a_gate_on_a_classical_labelled_wire_in_an_older_file_still_loads() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("classical-gate-legacy.qcd");
        // Version 8 predates result routing; its gate sits on wire 0, whose
        // label is classical. The classical-wire rule guards edits, not loading.
        let legacy = serde_json::json!({
            "version": 8,
            "rows": 2,
            "columns": 2,
            "figure": serde_json::to_value(RenderSettings::default()).unwrap(),
            "wire_labels": result_wire_labels(2, &[0]),
            "gates": [
                {"operation": "single_qubit", "column": 0, "operands": [0], "label": "H", "render_latex": false},
            ],
        });
        std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let document = Project::read(&path).unwrap();
        let gates: Vec<_> = document.gates().collect();
        assert_eq!(gates.len(), 1);
        assert_eq!(gates[0].operands(), [0]);
        assert!(document.wire_label(0).is_some_and(|label| label.classical));
    }

    #[test]
    fn a_gate_after_a_default_meter_in_an_older_file_loads_but_the_editor_refuses_it() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("meter-then-gate-legacy.qcd");
        // Version 8 has no result routing. The gate sits after a default meter on
        // wire 0 and is listed before the meter; loading must still accept it.
        let legacy = serde_json::json!({
            "version": 8,
            "rows": 2,
            "columns": 3,
            "figure": serde_json::to_value(RenderSettings::default()).unwrap(),
            "wire_labels": result_wire_labels(2, &[]),
            "gates": [
                {"operation": "single_qubit", "column": 2, "operands": [0], "label": "H", "render_latex": false},
                {"operation": "measurement", "column": 0, "operands": [0], "label": "", "render_latex": false},
            ],
        });
        std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let mut document = Project::read(&path).unwrap();
        assert_eq!(document.gates().count(), 2);
        assert!(document.gates().any(|gate| *gate.operation() == GateType::Measurement && gate.classical_output()));
        // The editor applies the classical-wire rule to the same placement.
        let refused = document.place(GateType::SingleQubit, 2, vec![0], "U").unwrap_err();
        assert!(format!("{refused:?}").contains("ClassicalWire"));
        assert_eq!(Project::capture(&document), Project::capture(&Project::read(&path).unwrap()));
    }

    #[test]
    fn rejects_invalid_projects() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("invalid.qcd");
        std::fs::write(&path, "[broken JSON").unwrap();
        assert!(
            Project::read(&path)
                .err()
                .unwrap()
                .to_string()
                .contains("Invalid project JSON")
        );

        let original = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        for (field, value, reason) in [
            (
                "version",
                serde_json::json!(VERSION + 1),
                "Unsupported project version",
            ),
            ("rows", serde_json::json!(0), "Invalid grid dimensions"),
            (
                "columns",
                serde_json::json!(100_000),
                "Invalid grid dimensions",
            ),
            (
                "figure",
                serde_json::json!({
                    "gate_size": 200, "line_thickness": 2, "corner_radius": 2,
                    "row_gap": 3, "column_gap": 3,
                }),
                "Invalid gate size",
            ),
            (
                "gates",
                serde_json::json!([
                    {"operation": "cnot", "column": 0, "operands": [2, 0], "control_count": 1, "label": "", "render_latex": false},
                    {"operation": "single_qubit", "column": 0, "operands": [1], "label": "H", "render_latex": false},
                ]),
                "Occupied",
            ),
            (
                "gates",
                serde_json::json!([
                    {"operation": "cnot", "column": 0, "operands": [2, 0], "label": "", "render_latex": false},
                ]),
                "Missing control_count for gate 1",
            ),
            (
                "gates",
                serde_json::json!([
                    {"operation": "cnot", "column": 0, "operands": [2, 0], "control_count": 2, "label": "", "render_latex": false},
                ]),
                "MissingCnotRole",
            ),
            (
                "gates",
                serde_json::json!([
                    {"operation": "swap", "column": 0, "operands": [0, 0], "label": "", "render_latex": false},
                ]),
                "RepeatedOperand",
            ),
            (
                "gates",
                serde_json::json!([
                    {"operation": "swap", "column": 0, "operands": [0, 1, 2], "label": "", "render_latex": false},
                ]),
                "WrongOperandCount",
            ),
            (
                "gates",
                serde_json::json!([
                    {"operation": "toffoli", "column": 0, "operands": [0, 1, 2], "label": "", "render_latex": false},
                ]),
                "Unsupported gate type for gate 1: Toffoli",
            ),
        ] {
            let mut invalid = original.clone();
            invalid[field] = value;
            std::fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
            let error = Project::read(&path).err().unwrap().to_string();
            assert!(error.contains(reason), "{field}: {error}");
        }
    }

    fn lifetime_project(gates: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "version": VERSION,
            "rows": 2,
            "columns": 6,
            "figure": serde_json::to_value(RenderSettings::default()).unwrap(),
            "wire_labels": result_wire_labels(2, &[]),
            "gates": gates,
        })
    }

    fn read_value(value: &serde_json::Value) -> Result<CircuitDocument> {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("lifetime.qcd");
        std::fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
        Project::read(&path)
    }

    #[test]
    fn ended_and_restarted_wires_round_trip() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("lifetime.qcd");
        let mut document = CircuitDocument::new(2, 6).unwrap();
        let meter = document.place(GateType::Measurement, 1, vec![0], "").unwrap();
        document.set_meter_output(meter, MeterOutput::End);
        let reset = document.place(GateType::Reset, 3, vec![0], r"|+\rangle").unwrap();
        document.set_gate_latex(reset, true);
        document.place(GateType::SingleQubit, 4, vec![0], "H").unwrap();
        let classical = document.place(GateType::Measurement, 1, vec![1], "").unwrap();
        assert!(document.gate(classical).unwrap().classical_output());

        let expected = Project::capture(&document);
        expected.write(&path).unwrap();
        let stored: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["version"], VERSION);
        assert_eq!(stored["gates"][0]["meter_output"], "end");
        assert_eq!(stored["gates"][0]["classical_output"], false);
        assert_eq!(stored["gates"][1]["operation"], "reset");
        assert_eq!(stored["gates"][3]["meter_output"], "classical");
        let reopened = Project::read(&path).unwrap();
        assert_eq!(Project::capture(&reopened), expected);
        let gates: Vec<_> = reopened.gates().collect();
        assert_eq!(gates[0].meter_output(), MeterOutput::End);
        assert_eq!(*gates[1].operation(), GateType::Reset);
        assert!(gates[1].render_latex);
        assert_eq!(reopened.wire_state(0, 2), crate::utils::WireState::Inactive);
        assert_eq!(reopened.wire_state(0, 4), crate::utils::WireState::Quantum);
    }

    #[test]
    fn files_before_wire_lifetimes_open_with_the_meter_output_they_implied() {
        let _guard = lock_ids();
        for (version, flag, expected) in [(11, true, MeterOutput::Classical), (11, false, MeterOutput::Quantum), (8, true, MeterOutput::Classical)] {
            let mut file = lifetime_project(serde_json::json!([
                {"operation": "measurement", "column": 0, "operands": [0], "label": "", "render_latex": false, "classical_output": flag},
            ]));
            file["version"] = serde_json::json!(version);
            let document = read_value(&file).unwrap();
            assert_eq!(document.gates().next().unwrap().meter_output(), expected);
            let saved = Project::capture(&document);
            assert_eq!(serde_json::to_value(&saved).unwrap()["gates"][0]["classical_output"], flag);
        }
        // A saved legacy file re-opens even with a gate after a classical meter.
        let mut legacy = lifetime_project(serde_json::json!([
            {"operation": "measurement", "column": 0, "operands": [0], "label": "", "render_latex": false, "classical_output": true},
            {"operation": "single_qubit", "column": 2, "operands": [0], "label": "H", "render_latex": false},
        ]));
        legacy["version"] = serde_json::json!(11);
        let document = read_value(&legacy).unwrap();
        let resaved = serde_json::to_value(Project::capture(&document)).unwrap();
        assert_eq!(read_value(&resaved).unwrap().gates().count(), 2);
    }

    #[test]
    fn malformed_wire_lifetime_files_are_rejected_without_panicking() {
        let _guard = lock_ids();
        let meter = |output: &str| serde_json::json!({"operation": "measurement", "column": 0, "operands": [0], "label": "", "render_latex": false, "classical_output": false, "meter_output": output});
        let gate = |column: usize| serde_json::json!({"operation": "single_qubit", "column": column, "operands": [0], "label": "H", "render_latex": false});
        let reset = |column: usize, operands: serde_json::Value| serde_json::json!({"operation": "reset", "column": column, "operands": operands, "label": "", "render_latex": false});

        // A gate in an inactive span.
        let error = read_value(&lifetime_project(serde_json::json!([meter("end"), gate(2)]))).err().unwrap().to_string();
        assert!(error.contains("Invalid wire lifetime") && error.contains("InactiveWire"), "{error}");
        // The same gate after a Reset is fine, listed in either order.
        assert!(read_value(&lifetime_project(serde_json::json!([gate(3), reset(2, serde_json::json!([0])), meter("end")]))).is_ok());
        // A Reset with the wrong operand count, or none.
        for operands in [serde_json::json!([0, 1]), serde_json::json!([])] {
            let error = read_value(&lifetime_project(serde_json::json!([reset(1, operands)]))).err().unwrap().to_string();
            assert!(error.contains("WrongOperandCount"), "{error}");
        }
        // A Reset on a classical wire.
        let mut classical = lifetime_project(serde_json::json!([reset(1, serde_json::json!([1]))]));
        classical["wire_labels"] = result_wire_labels(2, &[1]);
        let error = read_value(&classical).err().unwrap().to_string();
        assert!(error.contains("Invalid wire lifetime"), "{error}");
        // meter_output disagreeing with classical_output, unknown, or on another gate.
        let mut disagree = meter("classical");
        disagree["classical_output"] = serde_json::json!(false);
        assert!(read_value(&lifetime_project(serde_json::json!([disagree]))).err().unwrap().to_string().contains("disagrees"));
        assert!(read_value(&lifetime_project(serde_json::json!([meter("forever")]))).is_err());
        let mut stray = gate(0);
        stray["meter_output"] = serde_json::json!("end");
        assert!(read_value(&lifetime_project(serde_json::json!([stray]))).err().unwrap().to_string().contains("Unexpected meter_output"));
        // Version gates: older versions know neither the field nor Reset.
        let mut old = lifetime_project(serde_json::json!([meter("end")]));
        old["version"] = serde_json::json!(11);
        assert!(read_value(&old).err().unwrap().to_string().contains("needs project version 12"));
        let mut old = lifetime_project(serde_json::json!([reset(1, serde_json::json!([0]))]));
        old["version"] = serde_json::json!(11);
        assert!(read_value(&old).err().unwrap().to_string().contains("Reset for gate 1 needs project version 12"));
    }

    #[test]
    fn open_controls_and_conditions_round_trip_and_bad_data_is_rejected() {
        let _guard = lock_ids();
        let document = crate::test_circuits::open_controls();
        let expected = Project::capture(&document);
        let bytes = expected.to_bytes().unwrap();
        assert_eq!(Project::capture(&Project::from_bytes(&bytes).unwrap()), expected);

        let good: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let index = |wanted: &str| good["gates"].as_array().unwrap().iter()
            .position(|gate| gate["operation"] == wanted && gate.get("open_controls").is_some()).unwrap();
        let cnot = index("cnot");
        let single = good["gates"].as_array().unwrap().iter().position(|gate| gate.get("condition_open").is_some()).unwrap();
        let hadamard = 0;
        let reject = |edit: &dyn Fn(&mut serde_json::Value), message: &str| {
            let mut value = good.clone();
            edit(&mut value);
            let error = Project::from_bytes(&serde_json::to_vec(&value).unwrap()).unwrap_err();
            assert!(format!("{error:#}").contains(message), "{error:#} lacks {message}");
        };
        reject(&|v| v["gates"][hadamard]["open_controls"] = serde_json::json!([0]), "has no controls");
        reject(&|v| v["gates"][hadamard]["open_controls"] = serde_json::json!([]), "has no controls");
        // Wire 3 is the CNOT's target.
        reject(&|v| v["gates"][cnot]["open_controls"] = serde_json::json!([3]), "not one of its controls");
        reject(&|v| v["gates"][cnot]["open_controls"] = serde_json::json!([9]), "not one of its controls");
        reject(&|v| v["gates"][cnot]["open_controls"] = serde_json::json!([0, 0]), "repeated");
        reject(&|v| v["gates"][hadamard]["condition_open"] = serde_json::json!(true), "has no condition");
        reject(&|v| v["gates"][cnot]["condition_open"] = serde_json::json!(false), "has no condition");
        reject(&|v| v["version"] = serde_json::json!(NAME_VERSION), "needs project version 14");
        assert!(good["gates"][single]["condition_source"].is_number());
    }

    #[test]
    fn conditions_on_other_gates_require_version_fifteen() {
        let _guard = crate::models::test_support::lock_ids();
        let mut document = CircuitDocument::new(3, 3).unwrap();
        document.set_wire_classical(2, true);
        let meter = document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        document.set_meter_output(meter, crate::utils::MeterOutput::Quantum);
        document.set_result_wire(meter, Some(2)).unwrap();
        let gate = document.place(GateType::CNOT, 1, vec![0, 1], "").unwrap();
        document.set_condition_source(gate, Some(meter)).unwrap();
        document.set_condition_open(gate, true);

        let bytes = Project::capture(&document).to_bytes().unwrap();
        let loaded = Project::from_bytes(&bytes).unwrap();
        assert_eq!(Project::capture(&loaded).to_bytes().unwrap(), bytes);

        let mut old: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        old["version"] = serde_json::json!(14);
        let error = Project::from_bytes(&serde_json::to_vec(&old).unwrap()).unwrap_err();
        assert!(format!("{error:#}").contains("needs project version 15"), "{error:#}");
    }

    #[test]
    fn span_labels_round_trip_from_version_eighteen() {
        let _guard = lock_ids();
        use crate::models::LabelSide;
        let mut document = CircuitDocument::new(3, 3).unwrap();
        document.set_end_label(LabelSide::Left, 0, 1, "in", false, None).unwrap();
        document.set_end_label(LabelSide::Right, 1, 2, r"\psi", true, None).unwrap();
        document.set_end_label(LabelSide::Right, 0, 0, "out", false, None).unwrap();
        let project = Project::capture(&document);
        let stored = serde_json::to_value(&project).unwrap();
        assert_eq!(stored["version"], 18);
        let read = |value: &serde_json::Value| Project::from_bytes(&serde_json::to_vec(value).unwrap());
        assert_eq!(Project::capture(&read(&stored).unwrap()), project);

        let mut early = stored.clone();
        early["version"] = serde_json::json!(CONDITION_ANY_GATE_VERSION);
        let error = read(&early).unwrap_err();
        assert!(error.to_string().contains("need project version 18"), "{error:#}");

        // Without these labels nothing is written, and older files load unchanged.
        let mut plain = serde_json::to_value(Project::capture(&CircuitDocument::default())).unwrap();
        assert!(plain.get("span_labels").is_none());
        plain["version"] = serde_json::json!(CONDITION_ANY_GATE_VERSION);
        assert!(read(&plain).unwrap().span_labels().is_empty());

        for (field, value) in [("last", serde_json::json!(3)), ("first", serde_json::json!(2)), ("text", serde_json::json!(" "))] {
            let mut damaged = stored.clone();
            damaged["span_labels"][0][field] = value;
            assert!(read(&damaged).unwrap_err().to_string().contains("Invalid span label"), "{field}");
        }
        // Two labels on one wire end, and a brace over a plain label.
        let mut twice = stored.clone();
        let copy = twice["span_labels"][0].clone();
        twice["span_labels"].as_array_mut().unwrap().push(copy);
        assert!(read(&twice).unwrap_err().to_string().contains("already has"));
        let mut over = stored;
        over["wire_labels"][0]["text"] = serde_json::json!("q");
        assert!(read(&over).unwrap_err().to_string().contains("already has"));
    }
}
