//! Window-free circuit geometry, shared by the canvas and (later) SVG export.
//!
//! All values are logical pixels in the coordinate space of the circuit
//! content: x = 0 is the left end of the wires and y = 0 is the top of the
//! first row. The geometry matches what `CircuitView`'s flex grid produces:
//! a horizontal padding of `column_gap` around the columns, `column_gap`
//! between columns, rows `gate_size` tall separated by `row_gap`, and each
//! element centred horizontally within its column.
//!
//! Label sizes are passed in as plain data so the layout can be computed
//! without a window.

use std::collections::HashMap;

use crate::models::{CircuitDocument, Gate, RenderSettings};
use crate::utils::{Coordinate, GateId, GateType};

/// Horizontal and vertical padding between a gate box's border and its label.
pub const LABEL_PADDING: f32 = 8.0;
/// CNOT control dot radius as a fraction of `gate_size`.
pub const CNOT_CONTROL_RADIUS_FRAC: f32 = 0.12;
/// CNOT target circle radius (to the centre of its stroke) as a fraction of `gate_size`.
pub const CNOT_TARGET_RADIUS_FRAC: f32 = 0.3;
/// Extra clickable margin around each CNOT part, in logical pixels.
pub const CNOT_HIT_SLOP: f32 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LabelSize {
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.x + self.width && p.y >= self.y && p.y <= self.y + self.height
    }

    pub fn translate(self, dx: f32, dy: f32) -> Self {
        Self { x: self.x + dx, y: self.y + dy, ..self }
    }

    fn around(center: Point, half: f32) -> Self {
        Self { x: center.x - half, y: center.y - half, width: 2.0 * half, height: 2.0 * half }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    pub center: Point,
    pub radius: f32,
}

/// Vertical line segment at `x` from `y_start` (control) to `y_end` (target).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub x: f32,
    pub y_start: f32,
    pub y_end: f32,
}

/// CNOT symbol geometry. The target circle is stroked with `stroke` and has a
/// plus inside whose arms reach the circle; the connector joins the centres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CnotGeometry {
    /// The CNOT's element: `gate_size` wide, spanning its rows.
    pub bounds: Rect,
    pub control: Circle,
    pub target: Circle,
    pub connector: Segment,
    pub stroke: f32,
}

impl CnotGeometry {
    pub fn translate(self, dx: f32, dy: f32) -> Self {
        let mv = |c: Circle| Circle { center: Point { x: c.center.x + dx, y: c.center.y + dy }, ..c };
        Self {
            bounds: self.bounds.translate(dx, dy),
            control: mv(self.control),
            target: mv(self.target),
            connector: Segment {
                x: self.connector.x + dx,
                y_start: self.connector.y_start + dy,
                y_end: self.connector.y_end + dy,
            },
            stroke: self.stroke,
        }
    }

    /// Clickable parts, in order: control dot, connector, target.
    pub fn hit_regions(&self) -> [Rect; 3] {
        let half_width = self.bounds.width / 2.0;
        let dot = Rect::around(self.control.center, (self.control.radius + CNOT_HIT_SLOP).min(half_width));
        let target = Rect::around(
            self.target.center,
            (self.target.radius + self.stroke / 2.0 + CNOT_HIT_SLOP).min(half_width),
        );
        let top = self.connector.y_start.min(self.connector.y_end);
        let bottom = self.connector.y_start.max(self.connector.y_end);
        let half = (self.stroke / 2.0 + CNOT_HIT_SLOP).min(half_width);
        let connector = Rect { x: self.connector.x - half, y: top, width: 2.0 * half, height: bottom - top };
        [dot, connector, target]
    }
}

/// Distance between the centres of adjacent wires.
pub fn row_pitch(settings: &RenderSettings) -> f32 {
    settings.gate_size + settings.row_gap
}

/// Height of an element spanning `rows` adjacent rows.
pub fn span_height(settings: &RenderSettings, rows: usize) -> f32 {
    rows as f32 * settings.gate_size + rows.saturating_sub(1) as f32 * settings.row_gap
}

/// Width of a gate box holding a label of `label` size: the label plus
/// padding and border, at least `gate_size`.
pub fn box_width(settings: &RenderSettings, label: LabelSize) -> f32 {
    (label.width + 2.0 * (LABEL_PADDING + settings.line_thickness)).max(settings.gate_size)
}

/// CNOT geometry relative to its own element, whose origin is the top-left of
/// the upper operand's row. `control` and `target` are wire indices; the
/// element is `gate_size` wide and spans from the upper to the lower wire.
pub fn cnot_symbol(settings: &RenderSettings, control: usize, target: usize) -> CnotGeometry {
    let top = control.min(target);
    let rows = control.max(target) - top + 1;
    let gs = settings.gate_size;
    let center_y = |wire: usize| (wire - top) as f32 * row_pitch(settings) + gs / 2.0;
    let x = gs / 2.0;
    let control_c = Point { x, y: center_y(control) };
    let target_c = Point { x, y: center_y(target) };
    CnotGeometry {
        bounds: Rect { x: 0.0, y: 0.0, width: gs, height: span_height(settings, rows) },
        control: Circle { center: control_c, radius: CNOT_CONTROL_RADIUS_FRAC * gs },
        target: Circle { center: target_c, radius: CNOT_TARGET_RADIUS_FRAC * gs },
        connector: Segment { x, y_start: control_c.y, y_end: target_c.y },
        stroke: settings.line_thickness,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnLayout {
    pub x: f32,
    pub width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GateShape {
    Box(Rect),
    Cnot(CnotGeometry),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateLayout {
    pub id: GateId,
    pub shape: GateShape,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CircuitLayout {
    /// Total content size, including the horizontal wire overhang.
    pub width: f32,
    pub height: f32,
    /// Centre y of each wire, by row.
    pub wire_ys: Vec<f32>,
    /// Horizontal extent of every wire.
    pub wire_x: (f32, f32),
    pub columns: Vec<ColumnLayout>,
    pub gates: Vec<GateLayout>,
    pub hit_regions: Vec<(Rect, GateId)>,
    /// Add-gate buttons for cells not reserved by any gate.
    pub empty_cells: Vec<(Coordinate, Rect)>,
}

impl CircuitLayout {
    pub fn gate_at_point(&self, point: Point) -> Option<GateId> {
        self.hit_regions.iter().find(|(rect, _)| rect.contains(point)).map(|(_, id)| *id)
    }
}

fn is_box(gate: &Gate) -> bool {
    *gate.operation() != GateType::CNOT
}

/// Compute the geometry of `document`. Gates missing from `label_sizes` are
/// treated as having an empty label.
pub fn layout(document: &CircuitDocument, label_sizes: &HashMap<GateId, LabelSize>) -> CircuitLayout {
    let settings = &document.render_settings;
    let gs = settings.gate_size;
    let gap = settings.column_gap;
    let rows = document.rows();
    let pitch = row_pitch(settings);
    let label_of = |id: GateId| label_sizes.get(&id).copied().unwrap_or_default();

    let gates: Vec<&Gate> = (0..document.columns())
        .flat_map(|column| {
            (0..rows).filter_map(move |row| {
                document.gate_at(Coordinate { row, column }).filter(|gate| *gate.span().start() == row)
            })
        })
        .collect();

    let mut columns = Vec::with_capacity(document.columns());
    let mut x = gap;
    for column in 0..document.columns() {
        let width = gates
            .iter()
            .filter(|gate| gate.column() == column && is_box(gate))
            .map(|gate| box_width(settings, label_of(gate.id())))
            .fold(gs, f32::max);
        columns.push(ColumnLayout { x, width });
        x += width + gap;
    }
    let width = x;
    let height = span_height(settings, rows);

    let mut gate_layouts = Vec::with_capacity(gates.len());
    let mut hit_regions = Vec::new();
    for gate in &gates {
        let column = columns[gate.column()];
        let top = *gate.span().start() as f32 * pitch;
        let shape = if is_box(gate) {
            let w = box_width(settings, label_of(gate.id()));
            let rect = Rect {
                x: column.x + (column.width - w) / 2.0,
                y: top,
                width: w,
                height: span_height(settings, gate.span().count()),
            };
            hit_regions.push((rect, gate.id()));
            GateShape::Box(rect)
        } else {
            let operands = gate.operands();
            let geometry = cnot_symbol(settings, operands[0], operands[1])
                .translate(column.x + (column.width - gs) / 2.0, top);
            hit_regions.extend(geometry.hit_regions().map(|rect| (rect, gate.id())));
            GateShape::Cnot(geometry)
        };
        gate_layouts.push(GateLayout { id: gate.id(), shape });
    }

    let mut empty_cells = Vec::new();
    for (column_index, column) in columns.iter().enumerate() {
        for row in 0..rows {
            let cell = Coordinate { row, column: column_index };
            if document.gate_at(cell).is_none() {
                let rect = Rect { x: column.x + (column.width - gs) / 2.0, y: row as f32 * pitch, width: gs, height: gs };
                empty_cells.push((cell, rect));
            }
        }
    }

    CircuitLayout {
        width,
        height,
        wire_ys: (0..rows).map(|row| row as f32 * pitch + gs / 2.0).collect(),
        wire_x: (0.0, width),
        columns,
        gates: gate_layouts,
        hit_regions,
        empty_cells,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::lock_ids;

    const EPS: f32 = 1e-4;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < EPS
    }

    fn cnot(layout: &CircuitLayout, id: GateId) -> CnotGeometry {
        match layout.gates.iter().find(|g| g.id == id).unwrap().shape {
            GateShape::Cnot(geometry) => geometry,
            GateShape::Box(_) => panic!("expected a CNOT"),
        }
    }

    #[test]
    fn default_grid_wires_and_columns() {
        // Defaults: gate 40, line 2, row gap 8, column gap 8; 3 rows, 10 columns.
        let doc = CircuitDocument::default();
        let layout = layout(&doc, &HashMap::new());
        assert_eq!(layout.wire_ys, vec![20.0, 68.0, 116.0]);
        assert_eq!(layout.height, 136.0);
        for (c, column) in layout.columns.iter().enumerate() {
            assert_eq!(column.width, 40.0);
            assert_eq!(column.x, 8.0 + c as f32 * 48.0);
        }
        assert_eq!(layout.width, 8.0 + 10.0 * 48.0);
        assert_eq!(layout.wire_x, (0.0, layout.width));
        assert_eq!(layout.empty_cells.len(), 30);
        assert!(layout.gates.is_empty() && layout.hit_regions.is_empty());
    }

    #[test]
    fn wide_label_widens_only_its_own_column() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let narrow = doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let wide = doc.place(GateType::SingleQubit, 1, vec![1], "wide").unwrap();
        let sizes = HashMap::from([
            (narrow, LabelSize { width: 10.0, height: 16.0 }),
            (wide, LabelSize { width: 60.0, height: 16.0 }),
        ]);
        let layout = layout(&doc, &sizes);
        // 60 + 2 * (8 + 2) = 80.
        assert_eq!(layout.columns[0], ColumnLayout { x: 8.0, width: 40.0 });
        assert_eq!(layout.columns[1], ColumnLayout { x: 56.0, width: 80.0 });
        assert_eq!(layout.columns[2], ColumnLayout { x: 144.0, width: 40.0 });
        // Empty cells in the wide column are centred.
        let (_, cell) = layout.empty_cells.iter().find(|(c, _)| *c == Coordinate { row: 0, column: 1 }).unwrap();
        assert_eq!(*cell, Rect { x: 76.0, y: 0.0, width: 40.0, height: 40.0 });
        let rect = Rect { x: 56.0, y: 48.0, width: 80.0, height: 40.0 };
        assert!(layout.gates.contains(&GateLayout { id: wide, shape: GateShape::Box(rect) }));
        assert_eq!(layout.gate_at_point(Point { x: 60.0, y: 60.0 }), Some(wide));
    }

    #[test]
    fn cnot_geometry_follows_operand_order() {
        let _guard = lock_ids();
        for (control, target) in [(0, 1), (1, 0), (0, 2), (2, 0)] {
            let mut doc = CircuitDocument::default();
            let id = doc.place(GateType::CNOT, 1, vec![control, target], "").unwrap();
            let layout = layout(&doc, &HashMap::new());
            let g = cnot(&layout, id);
            let x = 56.0 + 20.0;
            assert_eq!(g.control.center, Point { x, y: layout.wire_ys[control] });
            assert_eq!(g.target.center, Point { x, y: layout.wire_ys[target] });
            assert!(approx(g.control.radius, 4.8) && approx(g.target.radius, 12.0));
            assert_eq!(g.connector, Segment { x, y_start: layout.wire_ys[control], y_end: layout.wire_ys[target] });
            let rows = control.abs_diff(target) + 1;
            let top = control.min(target) as f32 * 48.0;
            assert_eq!(g.bounds, Rect { x: 56.0, y: top, width: 40.0, height: span_height(&doc.render_settings, rows) });
            // A CNOT adds no column width and reserves its whole span.
            assert_eq!(layout.columns[1].width, 40.0);
            assert_eq!(layout.empty_cells.iter().filter(|(c, _)| c.column == 1).count(), 3 - rows);
        }
    }

    #[test]
    fn every_cnot_part_hits_the_gate_and_gaps_hit_nothing() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::CNOT, 1, vec![0, 2], "").unwrap();
        let h = doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let layout = layout(&doc, &HashMap::new());
        let g = cnot(&layout, id);
        assert_eq!(layout.hit_regions.iter().filter(|(_, hit)| *hit == id).count(), 3);
        for point in [
            g.control.center,
            Point { x: g.control.center.x + g.control.radius, y: g.control.center.y },
            Point { x: g.connector.x, y: (g.connector.y_start + g.connector.y_end) / 2.0 },
            Point { x: g.connector.x, y: layout.wire_ys[1] },
            g.target.center,
            Point { x: g.target.center.x - g.target.radius, y: g.target.center.y },
        ] {
            assert_eq!(layout.gate_at_point(point), Some(id), "{point:?}");
        }
        assert_eq!(layout.gate_at_point(Point { x: 28.0, y: 20.0 }), Some(h));
        for point in [
            // Column gap between the H box and the CNOT column.
            Point { x: 52.0, y: 20.0 },
            // Left padding.
            Point { x: 4.0, y: 20.0 },
            // Row gap below the H box.
            Point { x: 28.0, y: 44.0 },
            // Inside the CNOT element but away from its parts.
            Point { x: 58.0, y: layout.wire_ys[1] },
            // Empty column.
            Point { x: 124.0, y: 20.0 },
        ] {
            assert_eq!(layout.gate_at_point(point), None, "{point:?}");
        }
    }
}
