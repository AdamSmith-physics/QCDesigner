//! Versioned, editable circuit documents.
use std::{
    fs::File,
    io::{BufReader, Write},
    path::Path,
};

use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    models::{CircuitDocument, RenderSettings},
    utils::{GateType, Rotation, dimensions::render_settings as limits},
};

const VERSION: u32 = 1;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Project {
    version: u32,
    rows: usize,
    columns: usize,
    figure: RenderSettings,
    gates: Vec<ProjectGate>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct ProjectGate {
    operation: GateType,
    column: usize,
    operands: Vec<usize>,
    label: String,
    render_latex: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rotation: Option<Rotation>,
}

impl Project {
    pub(crate) fn capture(document: &CircuitDocument) -> Self {
        Self {
            version: VERSION,
            rows: document.rows(),
            columns: document.columns(),
            figure: document.render_settings,
            gates: document
                .gates()
                .map(|gate| ProjectGate {
                    operation: gate.operation().clone(),
                    column: gate.column(),
                    operands: gate.operands().to_vec(),
                    label: gate.label.clone(),
                    render_latex: gate.render_latex,
                    rotation: gate.rotation().cloned(),
                })
                .collect(),
        }
    }

    fn into_document(self) -> Result<CircuitDocument> {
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
                limits::COLUMN_GAP_MIN,
                limits::COLUMN_GAP_MAX,
            ),
        ] {
            ensure!(
                (min..=max).contains(&value),
                "Invalid {name}: expected {min}–{max}"
            );
        }
        document.render_settings = figure;

        for (index, gate) in self.gates.into_iter().enumerate() {
            ensure!(
                matches!(gate.operation, GateType::SingleQubit | GateType::CNOT),
                "Unsupported gate type for gate {}: {}",
                index + 1,
                gate.operation.display_name()
            );
            ensure!(
                gate.rotation.is_none() || gate.operation == GateType::SingleQubit,
                "Rotation on non-single-qubit gate {}",
                index + 1
            );
            ensure!(
                gate.rotation.as_ref().is_none_or(|rotation| !rotation.angle.trim().is_empty()),
                "Empty rotation angle for gate {}",
                index + 1
            );
            let id = document
                .place(gate.operation, gate.column, gate.operands, &gate.label)
                .map_err(|error| {
                    anyhow::anyhow!("Invalid placement for gate {}: {error:?}", index + 1)
                })?;
            document.set_gate_latex(id, gate.render_latex);
            document.set_gate_rotation(id, gate.rotation);
        }
        Ok(document)
    }

    pub(crate) fn read(path: &Path) -> Result<CircuitDocument> {
        let file =
            File::open(path).with_context(|| format!("Could not read {}", path.display()))?;
        let value: serde_json::Value =
            serde_json::from_reader(BufReader::new(file)).context("Invalid project JSON")?;
        let version = value
            .get("version")
            .and_then(serde_json::Value::as_u64)
            .context("Missing or invalid project version")?;
        ensure!(
            version == u64::from(VERSION),
            "Unsupported project version {version}"
        );
        serde_json::from_value::<Self>(value)
            .context("Invalid version 1 project")?
            .into_document()
    }

    pub(crate) fn write(&self, path: &Path) -> Result<()> {
        let directory = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer_pretty(&mut file, self)?;
        file.write_all(b"\n")?;
        file.as_file().sync_all()?;
        file.persist(path)
            .with_context(|| format!("Could not replace {}", path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::lock_ids;

    #[test]
    fn project_round_trips_gates_settings_and_latex() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("bell.qcd");
        let mut original = CircuitDocument::new(4, 7).unwrap();
        original.render_settings = RenderSettings::new(51.5, 2.5, 9.0, 3.5, 12.5);
        let id = original
            .place(GateType::SingleQubit, 0, vec![0], r"\frac{H}{2}")
            .unwrap();
        original.set_gate_latex(id, true);
        original.place(GateType::CNOT, 2, vec![1, 0], "").unwrap();

        let expected = Project::capture(&original);
        expected.write(&path).unwrap();
        let reopened = Project::read(&path).unwrap();
        assert_eq!(Project::capture(&reopened), expected);
        assert_eq!(reopened.gates().nth(1).unwrap().operands(), &[1, 0]);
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
                serde_json::json!(2),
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
                    {"operation": "cnot", "column": 0, "operands": [2, 0], "label": "", "render_latex": false},
                    {"operation": "single_qubit", "column": 0, "operands": [1], "label": "H", "render_latex": false},
                ]),
                "Occupied",
            ),
            (
                "gates",
                serde_json::json!([
                    {"operation": "single_qubit", "column": 0, "operands": [0], "label": "R", "render_latex": true,
                     "rotation": {"axis": "x", "angle": "  "}},
                ]),
                "Empty rotation angle for gate 1",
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

    #[test]
    fn rotation_round_trips_and_old_files_load_without_it() {
        let _guard = lock_ids();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rotation.qcd");
        let mut original = CircuitDocument::new(2, 4).unwrap();
        let id = original.place(GateType::SingleQubit, 0, vec![0], r"R_y(\pi/2)").unwrap();
        original.set_gate_latex(id, true);
        original.set_gate_rotation(
            id,
            Some(Rotation { axis: crate::utils::RotationAxis::Y, angle: r"\pi/2".into() }),
        );
        original.place(GateType::SingleQubit, 1, vec![0], "H").unwrap();

        let expected = Project::capture(&original);
        expected.write(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches("\"rotation\"").count(), 1);
        let reopened = Project::read(&path).unwrap();
        assert_eq!(Project::capture(&reopened), expected);
        let rotation = reopened.gates().next().unwrap().rotation().unwrap();
        assert_eq!(rotation.axis, crate::utils::RotationAxis::Y);
        assert_eq!(rotation.angle, r"\pi/2");
        assert!(reopened.gates().nth(1).unwrap().rotation().is_none());

        // A pre-rotation file has no `rotation` key at all.
        let old = serde_json::json!({
            "version": 1, "rows": 2, "columns": 4,
            "figure": serde_json::to_value(original.render_settings).unwrap(),
            "gates": [{"operation": "single_qubit", "column": 0, "operands": [0], "label": "H", "render_latex": false}],
        });
        std::fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
        let document = Project::read(&path).unwrap();
        assert!(document.gates().next().unwrap().rotation().is_none());

        // A rotation on a CNOT is rejected.
        let bad = serde_json::json!({
            "version": 1, "rows": 2, "columns": 4,
            "figure": serde_json::to_value(original.render_settings).unwrap(),
            "gates": [{"operation": "cnot", "column": 0, "operands": [0, 1], "label": "", "render_latex": false,
                       "rotation": {"axis": "x", "angle": "a"}}],
        });
        std::fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
        assert!(Project::read(&path).err().unwrap().to_string().contains("Rotation on non-single-qubit"));
    }
}
