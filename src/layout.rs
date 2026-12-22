//! Window-free circuit geometry, shared by the canvas and SVG export.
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

use crate::layout_lines::{LineLayout, boundary_extra, line_layouts};
use crate::models::{CircuitDocument, Gate, RenderSettings};
use crate::models::LifetimeEvent;
use crate::utils::{ConnectionStyle, Coordinate, GateId, GateType, ResultStyle, SwapStyle, WireState, defaults::render_settings::GATE_LABEL_FONT_SIZE};

/// Horizontal and vertical padding between a gate box's border and its label.
pub const LABEL_PADDING: f32 = 6.0;
/// CNOT control dot radius as a fraction of `gate_size`.
pub const CNOT_CONTROL_RADIUS_FRAC: f32 = 0.12;
/// CNOT target circle radius (to the centre of its stroke) as a fraction of `gate_size`.
pub const CNOT_TARGET_RADIUS_FRAC: f32 = 0.3;

/// Smallest visible gap on each side of an over-strand's break, in logical px.
pub const SWAP_MIN_GAP: f32 = 1.5;
/// How far a white patch over an operand wire extends past each edge of the
/// wire's stroke, in logical px, so antialiasing leaves no halo.
pub const SWAP_ERASE_MARGIN: f32 = 1.0;

/// Width of the white break around an over-strand: the stroke plus a gap of at
/// least `SWAP_MIN_GAP` (or one stroke) on either side.
pub fn swap_break_width(stroke: f32) -> f32 {
    stroke + 2.0 * stroke.max(SWAP_MIN_GAP)
}

/// SWAP cross half-width as a fraction of `gate_size`: 85% of the CNOT target's.
pub const SWAP_CROSS_RADIUS_FRAC: f32 = CNOT_TARGET_RADIUS_FRAC * 0.85;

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
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    pub center: Point,
    pub radius: f32,
}

/// A control dot: filled (acts on 1), or a ring when `open` (acts on 0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlDot {
    pub center: Point,
    pub radius: f32,
    pub open: bool,
}

/// Stroke of an open control's ring, whose outer radius is the filled dot's:
/// the line thickness, capped so that a hole stays visible.
pub fn ring_stroke(radius: f32, line_thickness: f32) -> f32 {
    line_thickness.min(radius / 2.0)
}

/// How far from a ring's centre a line must stop, measured along the line, so
/// that nothing shows inside the ring. The line is `width` wide and runs
/// `offset` to the side of the centre. It ends within the ring's own stroke
/// where that is possible, so it meets the ring without a gap.
pub fn ring_reach(radius: f32, line_thickness: f32, offset: f32, width: f32) -> f32 {
    circle_reach(radius, ring_stroke(radius, line_thickness), offset, width)
}

/// As `ring_reach`, for any circle outline `stroke` wide with outer radius `radius`.
fn circle_reach(radius: f32, stroke: f32, offset: f32, width: f32) -> f32 {
    let along = |circle: f32, side: f32| (circle * circle - side * side).max(0.0).sqrt();
    let near = (offset.abs() - width / 2.0).max(0.0);
    let far = offset.abs() + width / 2.0;
    along(radius - stroke / 2.0, offset)
        .min(along(radius, far))
        .max(along(radius - stroke, near))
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
#[derive(Debug, Clone, PartialEq)]
pub struct CnotGeometry {
    /// The CNOT's element: `gate_size` wide, spanning its rows.
    pub bounds: Rect,
    pub controls: Vec<ControlDot>,
    pub targets: Vec<Circle>,
    pub connector: Segment,
    pub stroke: f32,
    /// Stretches of the connector inside open rings that are not among
    /// `controls`: an open condition on it, or open added controls.
    pub hidden: Vec<(f32, f32)>,
}

impl CnotGeometry {
    /// Mark as open the controls on the `open` wires. `wires` names the wire of
    /// each of `controls`, in order.
    pub fn with_open(mut self, wires: &[usize], open: &[usize]) -> Self {
        for (dot, wire) in self.controls.iter_mut().zip(wires) {
            dot.open = open.contains(wire);
        }
        self
    }

    /// The pieces of the connector that are drawn: all of it, less the inside
    /// of each open control and of an open condition on it.
    pub fn connector_runs(&self) -> Vec<(f32, f32)> {
        let cuts: Vec<(f32, f32)> = self.controls.iter().filter(|dot| dot.open).map(|dot| {
            let reach = ring_reach(dot.radius, self.stroke, 0.0, self.stroke);
            (dot.center.y - reach, dot.center.y + reach)
        }).chain(self.hidden.iter().copied()).collect();
        // No line at all, as for added controls that sit on the gate's own line.
        if self.connector.y_end <= self.connector.y_start {
            return Vec::new();
        }
        if cuts.is_empty() {
            return vec![(self.connector.y_start, self.connector.y_end)];
        }
        subtract_ranges(self.connector.y_start, self.connector.y_end, &cuts)
    }

    pub fn translate(self, dx: f32, dy: f32) -> Self {
        let mv = |c: Circle| Circle { center: Point { x: c.center.x + dx, y: c.center.y + dy }, ..c };
        Self {
            bounds: self.bounds.translate(dx, dy),
            controls: self.controls.into_iter().map(|c| ControlDot { center: Point { x: c.center.x + dx, y: c.center.y + dy }, ..c }).collect(),
            targets: self.targets.into_iter().map(mv).collect(),
            connector: Segment {
                x: self.connector.x + dx,
                y_start: self.connector.y_start + dy,
                y_end: self.connector.y_end + dy,
            },
            stroke: self.stroke,
            hidden: self.hidden.into_iter().map(|(a, b)| (a + dy, b + dy)).collect(),
        }
    }
}

/// Distance between the centres of adjacent wires.
pub fn row_pitch(settings: &RenderSettings) -> f32 {
    settings.gate_size + settings.row_gap
}

/// Double-wire rails fit within one gate-height; half-weight rails leave a
/// visible center gap even at the maximum supported stroke.
pub fn classical_rail_geometry(settings: &RenderSettings) -> (f32, f32) {
    classical_rail_geometry_for(settings.gate_size, settings.line_thickness)
}

pub fn classical_rail_geometry_for(gate_size: f32, line_thickness: f32) -> (f32, f32) {
    let stroke = line_thickness.min(gate_size / 4.0).max(0.5);
    // Keep the rails close enough to read as one classical wire while
    // preserving at least a logical pixel of clear space between them.
    let offset = (stroke + 2.0) / 2.0;
    (offset, stroke)
}

/// An arrowhead: a filled triangle whose tip points at the destination wire.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArrowHead {
    pub tip: Point,
    /// Y of the base edge, on the meter side of the tip.
    pub base_y: f32,
    pub half_width: f32,
}

/// A measurement result connector: two vertical rails from the meter to the
/// destination wire, ending either in an arrowhead centred between the rails
/// ([`ResultStyle::Arrow`]) or by merging into the destination's double rails
/// ([`ResultStyle::Join`]), which opens the destination rail nearest the meter
/// between the connector rails (`cut`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResultConnector {
    pub x: f32,
    /// Where the rails leave the meter's edge.
    pub y_start: f32,
    /// Where the rails end: the arrowhead's base, or the outer edge of the destination's far rail.
    pub y_end: f32,
    pub rail_offset: f32,
    pub rail_stroke: f32,
    /// Centre y of the destination rail nearest the meter.
    pub near_rail_y: f32,
    /// Join only: horizontal extent removed from that rail (the connector rails and the gap between them).
    pub cut: Option<(f32, f32)>,
    /// Arrow only: the arrowhead.
    pub arrow: Option<ArrowHead>,
}

/// The condition of a gate: a dot (or ring) on the classical wire, joined to the
/// gate by two classical rails when the wire is outside the gate's own wires.
/// Between them the dot sits on the line that joins the gate, and needs no rails.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FeedbackConnector {
    pub rails: Option<[Rect; 2]>,
    pub control: Point,
    pub radius: f32,
    /// Stroke of the ring when the condition is open; `None` for a filled dot.
    pub ring: Option<f32>,
    pub hit_bounds: Rect,
}

/// Outer radius of a condition's dot or ring: it covers both classical rails.
pub fn condition_radius(settings: &RenderSettings) -> f32 {
    let (offset, stroke) = classical_rail_geometry(settings);
    (settings.gate_size * CNOT_CONTROL_RADIUS_FRAC).max(offset + stroke / 2.0)
}

/// How far from the centre of `wire`'s control dot or ring a line `dx` to the
/// side of it starts: inside a filled dot, which hides its end, or where a
/// ring stops it.
fn dot_reach(settings: &RenderSettings, gate: &Gate, wire: usize, dx: f32, width: f32) -> f32 {
    let radius = CNOT_CONTROL_RADIUS_FRAC * settings.gate_size;
    if gate.is_open(wire) {
        ring_reach(radius, settings.line_thickness, dx, width)
    } else {
        let far = dx.abs() + width / 2.0;
        (radius * radius - far * far).max(0.0).sqrt()
    }
}

/// How far down from the top of `gate`'s own shape (its body span) a line `dx`
/// to the side of the gate's centre leaves that shape, going up or down, and
/// whether it leaves the edge of a box.
fn body_edge(settings: &RenderSettings, gate: &Gate, upward: bool, dx: f32, width: f32) -> (f32, bool) {
    let gs = settings.gate_size;
    let span = gate.body_span();
    let (top, bottom) = (*span.start(), *span.end());
    let end = if upward { top } else { bottom };
    let end_y = (end - top) as f32 * row_pitch(settings) + gs / 2.0;
    let outward = if upward { -1.0 } else { 1.0 };
    let box_edge = if upward { 0.0 } else { span_height(settings, bottom - top + 1) };
    let dot = || (end_y + outward * dot_reach(settings, gate, end, dx, width), false);
    match gate.operation() {
        GateType::CNOT if gate.cnot_wires().1.contains(&end) => {
            let outer = CNOT_TARGET_RADIUS_FRAC * gs + settings.line_thickness / 2.0;
            (end_y + outward * circle_reach(outer, settings.line_thickness, dx, width), false)
        }
        GateType::CNOT | GateType::CZ => dot(),
        GateType::ControlledPhase if gate.pair_wires()[1] != end => dot(),
        // The box is one gate tall on the target wire.
        GateType::ControlledPhase => (end_y + outward * gs / 2.0, true),
        GateType::Swap => match gate.swap_style() {
            // The cross's arms are at 45 degrees.
            SwapStyle::Cross => (end_y + outward * dx.abs().min(SWAP_CROSS_RADIUS_FRAC * gs), false),
            // From the strands where they cross, on the outer side.
            SwapStyle::Crossing => {
                let geometry = swap_symbol(settings, gate.swap_wires(), SwapStyle::Crossing);
                let x = geometry.connector.x + dx;
                let ys = geometry.strands.map(|strand| strand.at(strand.parameter_at_x(x)).y);
                (if upward { ys[0].min(ys[1]) } else { ys[0].max(ys[1]) }, false)
            }
        },
        _ => (box_edge, true),
    }
}

/// How far down from the top of `gate`'s span (controls included) a condition
/// rail starts: at the outermost added control on that side, or at the gate's
/// own shape.
fn condition_start(settings: &RenderSettings, gate: &Gate, upward: bool, dx: f32, width: f32) -> f32 {
    let (span, body) = (gate.span(), gate.body_span());
    let pitch = row_pitch(settings);
    let (end, body_end) = if upward { (*span.start(), *body.start()) } else { (*span.end(), *body.end()) };
    if end != body_end {
        let end_y = (end - span.start()) as f32 * pitch + settings.gate_size / 2.0;
        let outward = if upward { -1.0 } else { 1.0 };
        return end_y + outward * dot_reach(settings, gate, end, dx, width);
    }
    (body.start() - span.start()) as f32 * pitch + body_edge(settings, gate, upward, dx, width).0
}

/// The added controls of `gate`, centred on `x` in coordinates whose y = 0 is
/// the top of row `origin_row`: those above its shape with the line up to
/// them, those below likewise, and those on its own joining line, which need
/// no line. `condition_wire` is where the gate's condition dot sits, if any.
pub fn control_geometries(
    settings: &RenderSettings,
    gate: &Gate,
    x: f32,
    origin_row: usize,
    condition_wire: Option<usize>,
) -> Vec<CnotGeometry> {
    let body = gate.body_span();
    let pitch = row_pitch(settings);
    let gs = settings.gate_size;
    let stroke = settings.line_thickness;
    let radius = CNOT_CONTROL_RADIUS_FRAC * gs;
    let center = |wire: usize| (wire as f32 - origin_row as f32) * pitch + gs / 2.0;
    let geometry = |wires: &[usize], (y_start, y_end): (f32, f32), hidden: Vec<(f32, f32)>| {
        let top = wires.iter().map(|&wire| center(wire) - radius).fold(y_start, f32::min);
        let bottom = wires.iter().map(|&wire| center(wire) + radius).fold(y_end, f32::max);
        CnotGeometry {
            bounds: Rect { x: x - gs / 2.0, y: top, width: gs, height: bottom - top },
            controls: wires.iter()
                .map(|&wire| ControlDot { center: Point { x, y: center(wire) }, radius, open: gate.is_open(wire) })
                .collect(),
            targets: Vec::new(),
            connector: Segment { x, y_start, y_end },
            stroke,
            hidden,
        }
    };
    let side = |upward: bool| {
        let wires: Vec<usize> = gate.added_controls().iter().copied()
            .filter(|wire| if upward { wire < body.start() } else { wire > body.end() })
            .collect();
        let far = if upward { wires.iter().min() } else { wires.iter().max() };
        let far = center(*far?);
        let (edge, boxed) = body_edge(settings, gate, upward, 0.0, stroke);
        // A line into a box ends inside its border, so there is no seam.
        let inset = match (boxed, upward) {
            (false, _) => 0.0,
            (true, true) => stroke / 2.0,
            (true, false) => -stroke / 2.0,
        };
        let edge = center(*body.start()) - gs / 2.0 + edge + inset;
        // An open condition between the gate and the farthest control sits on this line.
        let hidden = condition_wire
            .filter(|&wire| gate.condition_open() && !body.contains(&wire) && (wire < *body.start()) == upward)
            .map(|wire| {
                let reach = ring_reach(condition_radius(settings), stroke, 0.0, stroke);
                (center(wire) - reach, center(wire) + reach)
            })
            .into_iter()
            .collect();
        Some(geometry(&wires, if upward { (far, edge) } else { (edge, far) }, hidden))
    };
    let between: Vec<usize> = gate.added_controls().iter().copied().filter(|wire| body.contains(wire)).collect();
    let mut sides: Vec<CnotGeometry> = [side(true), side(false)].into_iter().flatten().collect();
    if let Some(&first) = between.first() {
        sides.push(geometry(&between, (center(first), center(first)), Vec::new()));
    }
    sides
}

/// The condition of `gate` on classical wire `wire`, for a gate centred on `x`
/// in coordinates whose y = 0 is the top of row `origin_row`.
pub fn condition_connector(settings: &RenderSettings, gate: &Gate, x: f32, origin_row: usize, wire: usize) -> FeedbackConnector {
    let pitch = row_pitch(settings);
    let span = gate.span();
    let control_y = (wire as f32 - origin_row as f32) * pitch + settings.gate_size / 2.0;
    let (offset, stroke) = classical_rail_geometry(settings);
    let radius = condition_radius(settings);
    let ring = gate.condition_open().then(|| ring_stroke(radius, settings.line_thickness));
    let rails = (!span.contains(&wire)).then(|| {
        let upward = wire < *span.start();
        let top = (*span.start() as f32 - origin_row as f32) * pitch;
        [-offset, offset].map(|dx| {
            let start = top + condition_start(settings, gate, upward, dx, stroke);
            // The rail stops at a ring, and runs to the middle of a dot.
            let end = match ring {
                None => control_y,
                Some(_) => {
                    let reach = ring_reach(radius, settings.line_thickness, dx, stroke);
                    control_y + if upward { reach } else { -reach }
                }
            };
            let (from, to) = if upward { (end, start) } else { (start, end) };
            Rect { x: x + dx - stroke / 2.0, y: from, width: stroke, height: (to - from).max(0.0) }
        })
    });
    let hit_half_width = radius.max(3.0);
    let (mut from, mut to) = (control_y - radius, control_y + radius);
    for rail in rails.iter().flatten() {
        from = from.min(rail.y);
        to = to.max(rail.y + rail.height);
    }
    FeedbackConnector {
        rails,
        control: Point { x, y: control_y },
        radius,
        ring,
        hit_bounds: Rect { x: x - hit_half_width, y: from, width: 2.0 * hit_half_width, height: to - from },
    }
}

/// The stretches of a symbol's own connector, measured from the top of
/// `gate`'s body span, that open rings on it hide: added controls between the
/// gate's wires, and an open condition there.
pub fn line_cuts(settings: &RenderSettings, gate: &Gate, condition_wire: Option<usize>) -> Vec<(f32, f32)> {
    let span = gate.body_span();
    let cut = |wire: usize, radius: f32| {
        let center = (wire - span.start()) as f32 * row_pitch(settings) + settings.gate_size / 2.0;
        let reach = ring_reach(radius, settings.line_thickness, 0.0, settings.line_thickness);
        (center - reach, center + reach)
    };
    let condition = condition_wire
        .filter(|wire| gate.condition_open() && span.contains(wire))
        .map(|wire| cut(wire, condition_radius(settings)));
    let controls = gate.added_controls().iter()
        .filter(|&&wire| span.contains(&wire) && gate.is_open(wire))
        .map(|&wire| cut(wire, CNOT_CONTROL_RADIUS_FRAC * settings.gate_size));
    condition.into_iter().chain(controls).collect()
}

pub const CONNECTOR_LABEL_FONT_SIZE: f32 = 12.0;
const CONNECTOR_LABEL_GAP: f32 = 3.0;

/// Labels sit above the rails and to the right of the widest part of the endpoint.
pub fn connector_label_bounds(settings: &RenderSettings, endpoint: Point, size: LabelSize) -> Rect {
    let (offset, stroke) = classical_rail_geometry(settings);
    let gap = CONNECTOR_LABEL_GAP * settings.zoom();
    let rail_edge = offset + stroke / 2.0;
    let marker_edge = (settings.gate_size * CNOT_CONTROL_RADIUS_FRAC).max(rail_edge);
    Rect {
        x: endpoint.x + marker_edge + gap,
        y: endpoint.y - rail_edge - gap - size.height,
        width: size.width,
        height: size.height,
    }
}

/// The canvas and SVG both center the gate in its column.
pub fn connector_label_column_width(settings: &RenderSettings, size: LabelSize) -> f32 {
    let bounds = connector_label_bounds(settings, Point::default(), size);
    (2.0 * (bounds.x + bounds.width)).ceil()
}

/// Arrowhead length as a fraction of `gate_size`.
const RESULT_ARROW_LENGTH_FRAC: f32 = 0.24;
/// Arrowhead half-width as a fraction of `gate_size`.
const RESULT_ARROW_HALF_WIDTH_FRAC: f32 = 0.12;

/// Geometry for the wire that carries a measurement result to its destination.
///
/// The connector runs at the horizontal centre of the meter. When the
/// destination wire sits below the measured wire, the run starts at the bottom
/// of the meter; otherwise it starts at the top, so `y_start` is always on the
/// meter side and `y_end` lands on the destination.
pub fn result_connector(
    meter_center_x: f32,
    meter_top: f32,
    meter_bottom: f32,
    measured_wire_y: f32,
    destination_wire_y: f32,
    gate_size: f32,
    line_thickness: f32,
    style: ResultStyle,
) -> ResultConnector {
    let below = destination_wire_y > measured_wire_y;
    let dir = if below { 1.0 } else { -1.0 };
    let y_start = if below { meter_bottom } else { meter_top };
    let (rail_offset, rail_stroke) = classical_rail_geometry_for(gate_size, line_thickness);
    let near_rail_y = destination_wire_y - dir * rail_offset;
    match style {
        ResultStyle::Join => ResultConnector {
            x: meter_center_x,
            y_start,
            y_end: destination_wire_y + dir * (rail_offset + rail_stroke / 2.0),
            rail_offset,
            rail_stroke,
            near_rail_y,
            cut: Some((meter_center_x - rail_offset - rail_stroke / 2.0, meter_center_x + rail_offset + rail_stroke / 2.0)),
            arrow: None,
        },
        ResultStyle::Arrow => {
            // The tip touches the outer edge of the near rail.
            let tip_y = near_rail_y - dir * rail_stroke / 2.0;
            let base_y = tip_y - dir * RESULT_ARROW_LENGTH_FRAC * gate_size;
            ResultConnector {
                x: meter_center_x,
                y_start,
                y_end: base_y,
                rail_offset,
                rail_stroke,
                near_rail_y,
                cut: None,
                arrow: Some(ArrowHead {
                    tip: Point { x: meter_center_x, y: tip_y },
                    base_y,
                    half_width: (RESULT_ARROW_HALF_WIDTH_FRAC * gate_size).max(rail_offset + rail_stroke + 1.0),
                }),
            }
        }
    }
}

/// `start..end` with each of `cuts` removed, as ordered non-empty segments.
pub fn subtract_ranges(start: f32, end: f32, cuts: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut cuts: Vec<(f32, f32)> = cuts.iter().copied().filter(|&(a, b)| b > start && a < end).collect();
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut segments = Vec::new();
    let mut at = start;
    for (a, b) in cuts {
        if a > at { segments.push((at, a)); }
        at = at.max(b);
    }
    if end > at { segments.push((at, end)); }
    segments
}

/// A stretch of one wire in a single state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WireRun {
    pub start: f32,
    pub end: f32,
    pub state: WireState,
}

/// The state of a wire from `left` to `right`: it starts in `initial` and takes
/// each `(x, state)` of `transitions` (in left-to-right order) at its `x`.
/// Runs are non-empty and ordered; adjacent runs may share a state.
pub fn wire_runs(left: f32, right: f32, initial: WireState, transitions: &[(f32, WireState)]) -> Vec<WireRun> {
    let mut runs = Vec::new();
    let (mut x, mut state) = (left, initial);
    for &(at, next) in transitions {
        let at = at.clamp(left, right);
        if at > x {
            runs.push(WireRun { start: x, end: at, state });
            x = at;
        }
        state = next;
    }
    if right > x {
        runs.push(WireRun { start: x, end: right, state });
    }
    runs
}

/// The parts of `segment` that fall in each of `runs`, in order and non-empty.
pub fn clip_runs(segment: (f32, f32), runs: &[WireRun]) -> Vec<WireRun> {
    runs.iter()
        .map(|run| WireRun { start: run.start.max(segment.0), end: run.end.min(segment.1), state: run.state })
        .filter(|run| run.end > run.start)
        .collect()
}

/// The `(x, state)` changes along every wire, in left-to-right order, for
/// `document` laid out as `layout`: a meter changes the wire at its right edge
/// and a Reset leaves a gap over its own cell, restarting the quantum wire at
/// its right edge. Feed each row, with `document.initial_wire_state`, to `wire_runs`.
pub fn wire_transitions(document: &CircuitDocument, layout: &CircuitLayout) -> Vec<Vec<(f32, WireState)>> {
    let bounds_of = |id: GateId| layout.gates.iter().find(|placed| placed.id == id).and_then(|placed| match placed.shape {
        GateShape::Box(rect) | GateShape::Reset(rect) => Some(rect),
        _ => None,
    });
    (0..document.rows()).map(|wire| {
        let mut events = document.lifetime_events(wire);
        events.sort_by_key(|&(column, _, _)| column);
        let mut transitions = Vec::new();
        for (_, id, event) in events {
            let Some(rect) = bounds_of(id) else { continue };
            match event {
                LifetimeEvent::Classical => transitions.push((rect.x + rect.width, WireState::Classical)),
                LifetimeEvent::End => transitions.push((rect.x + rect.width, WireState::Inactive)),
                LifetimeEvent::Reset => {
                    transitions.push((rect.x, WireState::Inactive));
                    transitions.push((rect.x + rect.width, WireState::Quantum));
                }
            }
        }
        transitions
    }).collect()
}

/// The small vertical bar that marks where a live quantum wire ends against a Reset
/// cell whose left edge is at `cell_left`, for the wire centred at `wire_y`.
/// It sits just left of the edge, so the wire's end and the bar meet.
pub fn wire_end_tick(settings: &RenderSettings, cell_left: f32, wire_y: f32) -> Rect {
    let height = settings.gate_size * 0.5;
    Rect { x: cell_left - settings.line_thickness, y: wire_y - height / 2.0, width: settings.line_thickness, height }
}

/// Whether a Reset gate `id` restarts a wire that was still quantum just before it,
/// so the old wire's end is marked with a tick.
pub fn reset_ends_live_wire(document: &CircuitDocument, id: GateId) -> bool {
    document.gate(id).is_some_and(|gate| {
        *gate.operation() == GateType::Reset
            && document.wire_state_ignoring(gate.operands()[0], gate.column(), Some(id)) == WireState::Quantum
    })
}

/// The end-of-wire ticks for every Reset on a live wire.
pub fn wire_end_ticks(document: &CircuitDocument, layout: &CircuitLayout) -> Vec<Rect> {
    layout.gates.iter().filter_map(|placed| {
        let GateShape::Reset(rect) = placed.shape else { return None };
        let wire = document.gate(placed.id)?.operands()[0];
        reset_ends_live_wire(document, placed.id).then(|| wire_end_tick(&layout.render_settings, rect.x, layout.wire_ys[wire]))
    }).collect()
}

/// Height of an element spanning `rows` adjacent rows.
pub fn span_height(settings: &RenderSettings, rows: usize) -> f32 {
    rows as f32 * settings.gate_size + rows.saturating_sub(1) as f32 * settings.row_gap
}

/// Width of a gate box holding a label of `label` size: the label plus
/// padding and border, at least `gate_size`.
pub fn box_width(settings: &RenderSettings, label: LabelSize) -> f32 {
    (label.width + 2.0 * (LABEL_PADDING * settings.zoom() + settings.line_thickness)).max(settings.gate_size)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeasurementBoxMetrics {
    pub width: f32,
    pub content_size: f32,
    pub border: f32,
    pub padding: f32,
}

/// Compact measurement styling that keeps the meter visible even at the
/// smallest supported gate size and thickest outline.
pub fn measurement_box_metrics(settings: &RenderSettings) -> MeasurementBoxMetrics {
    let border = settings.line_thickness.min(settings.gate_size * 0.08).max(0.5);
    let padding = (LABEL_PADDING * settings.zoom()).min(settings.gate_size * 0.08);
    let content_size = (settings.gate_size * 0.58)
        .max(6.0)
        .min((settings.gate_size - 2.0 * (border + padding)).max(1.0));
    let width = (content_size + 2.0 * (border + padding)).max(settings.gate_size);
    MeasurementBoxMetrics { width, content_size, border, padding }
}

/// Width of the measurement box, including the same padding and border used by the canvas.
pub fn measurement_box_width(settings: &RenderSettings) -> f32 {
    measurement_box_metrics(settings).width
}

/// Horizontal room around a spanning box reserved for wire breaks and edge tabs.
pub fn box_connection_padding(settings: &RenderSettings) -> f32 {
    settings.line_thickness + 2.0 * settings.zoom()
}

/// Split a wire around spanning boxes, limiting outside gaps to available space
/// before another occupied element. This preserves neighboring symbol leads.
pub fn wire_segments(left: f32, right: f32, pad: f32, boxes: &[(f32, f32)], occupied: &[(f32, f32)]) -> Vec<(f32, f32)> {
    if boxes.is_empty() { return vec![(left, right)]; }
    let mut starts: Vec<_> = occupied.iter().map(|&(start, _)| start).collect();
    let mut ends: Vec<_> = occupied.iter().map(|&(_, end)| end).collect();
    starts.sort_by(f32::total_cmp);
    ends.sort_by(f32::total_cmp);
    let mut gaps: Vec<_> = boxes.iter().map(|&(a, b)| {
        let before = ends.partition_point(|&x| x <= a);
        let after = starts.partition_point(|&x| x < b);
        let previous = if before > 0 { ends[before - 1].max(left) } else { left };
        let next = if after < starts.len() { starts[after].min(right) } else { right };
        let left_cut = pad.min(((a - previous) / 3.0).max(0.0));
        let right_cut = pad.min(((next - b) / 3.0).max(0.0));
        (a - left_cut, b + right_cut)
    }).collect();
    gaps.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut result = Vec::new();
    let mut cursor = left;
    for (start, end) in gaps.into_iter().chain(std::iter::once((right, right))) {
        if start > cursor { result.push((cursor, start)); }
        cursor = cursor.max(end);
    }
    result
}

fn box_connection_marker_radius(settings: &RenderSettings) -> f32 {
    (settings.line_thickness * 1.5)
        .max(3.0)
        .min(settings.gate_size * 0.45)
        .min(row_pitch(settings) * 0.45)
}

/// Cap spanning-box corners so operand marker footprints remain on straight edges.
pub fn box_connection_corner_radius(settings: &RenderSettings) -> f32 {
    let marker_radius = box_connection_marker_radius(settings);
    settings.corner_radius.min((settings.gate_size / 2.0 - marker_radius).max(0.0))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxSide { Left, Right }

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConnectionMarker {
    pub edge_x: f32,
    pub center_y: f32,
    pub radius: f32,
    pub side: BoxSide,
}

/// Reusable geometry for a labeled box spanning connected wires.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxConnectionGeometry {
    /// Visible box extent used for layout and hit testing.
    pub bounds: Rect,
    pub gate_box: Rect,
    pub wire_breaks: Vec<Rect>,
    pub markers: Vec<ConnectionMarker>,
}

impl BoxConnectionGeometry {
    pub fn translate(mut self, dx: f32, dy: f32) -> Self {
        self.bounds = self.bounds.translate(dx, dy);
        self.gate_box = self.gate_box.translate(dx, dy);
        self.wire_breaks.iter_mut().for_each(|rect| *rect = rect.translate(dx, dy));
        self.markers.iter_mut().for_each(|marker| { marker.edge_x += dx; marker.center_y += dy; });
        self
    }
}

/// Build box/connection geometry relative to the top-left of its visible box.
pub fn box_connection_geometry(
    settings: &RenderSettings,
    operands: &[usize],
    span: std::ops::RangeInclusive<usize>,
    style: ConnectionStyle,
    label: LabelSize,
) -> BoxConnectionGeometry {
    box_connection_geometry_of_width(settings, operands, span, style, box_width(settings, label))
}

/// As `box_connection_geometry`, using the width resolved by a live canvas flex layout.
pub fn box_connection_geometry_of_width(
    settings: &RenderSettings,
    operands: &[usize],
    span: std::ops::RangeInclusive<usize>,
    style: ConnectionStyle,
    width: f32,
) -> BoxConnectionGeometry {
    let top = *span.start();
    let count = *span.end() - top + 1;
    let pitch = row_pitch(settings);
    let pad = box_connection_padding(settings);
    let height = span_height(settings, count);
    let box_x = 0.0;
    let box_rect = Rect { x: box_x, y: 0.0, width, height };
    let radius = box_connection_marker_radius(settings);
    let mut wire_breaks = Vec::new();
    let mut markers = Vec::new();
    for wire in top..=(*span.end()) {
        let center_y = (wire - top) as f32 * pitch + settings.gate_size / 2.0;
        if operands.contains(&wire) {
            if style == ConnectionStyle::ConnectionMarkers {
                // Keep marker fill inside the border so selected blue borders remain legible.
                markers.push(ConnectionMarker { edge_x: box_x + settings.line_thickness, center_y, radius, side: BoxSide::Left });
                markers.push(ConnectionMarker { edge_x: box_x + width - settings.line_thickness, center_y, radius, side: BoxSide::Right });
            }
        } else if style == ConnectionStyle::WireBreaks {
            let gap_height = settings.line_thickness + 2.0;
            wire_breaks.push(Rect { x: -pad, y: center_y - gap_height / 2.0, width: pad, height: gap_height });
            wire_breaks.push(Rect { x: box_x + width, y: center_y - gap_height / 2.0, width: pad, height: gap_height });
        }
    }
    BoxConnectionGeometry {
        bounds: Rect { x: 0.0, y: 0.0, width, height },
        gate_box: box_rect,
        wire_breaks,
        markers,
    }
}

/// CNOT geometry relative to its own element, from the topmost operand wire
/// to the bottommost one. Control and target lists contain distinct wires.
pub fn cnot_symbol(settings: &RenderSettings, controls: &[usize], targets: &[usize]) -> CnotGeometry {
    let wires = || controls.iter().chain(targets).copied();
    let top = wires().min().unwrap();
    let bottom = wires().max().unwrap();
    let gs = settings.gate_size;
    let center_y = |wire: usize| (wire - top) as f32 * row_pitch(settings) + gs / 2.0;
    let x = gs / 2.0;
    let circles = |wires: &[usize], radius: f32| -> Vec<Circle> {
        wires.iter().map(|&wire| Circle { center: Point { x, y: center_y(wire) }, radius }).collect()
    };
    CnotGeometry {
        bounds: Rect { x: 0.0, y: 0.0, width: gs, height: span_height(settings, bottom - top + 1) },
        controls: circles(controls, CNOT_CONTROL_RADIUS_FRAC * gs)
            .into_iter()
            .map(|Circle { center, radius }| ControlDot { center, radius, open: false })
            .collect(),
        targets: circles(targets, CNOT_TARGET_RADIUS_FRAC * gs),
        connector: Segment { x, y_start: center_y(top), y_end: center_y(bottom) },
        stroke: settings.line_thickness,
        hidden: Vec::new(),
    }
}

/// One arm-pair of a SWAP cross: centre plus the half-width of its square footprint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cross {
    pub center: Point,
    pub half_extent: f32,
}

/// A cubic Bézier strand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spline {
    pub start: Point,
    pub control_a: Point,
    pub control_b: Point,
    pub end: Point,
}

impl Spline {
    pub fn at(&self, t: f32) -> Point {
        let u = 1.0 - t;
        let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        let pts = [self.start, self.control_a, self.control_b, self.end];
        Point {
            x: pts.iter().zip(w).map(|(p, w)| p.x * w).sum(),
            y: pts.iter().zip(w).map(|(p, w)| p.y * w).sum(),
        }
    }

    /// The parameter where a strand, which runs left to right, reaches `x`.
    fn parameter_at_x(&self, x: f32) -> f32 {
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..24 {
            let middle = (low + high) / 2.0;
            if self.at(middle).x < x { low = middle; } else { high = middle; }
        }
        (low + high) / 2.0
    }

    fn translate(self, dx: f32, dy: f32) -> Self {
        let mv = |p: Point| Point { x: p.x + dx, y: p.y + dy };
        Self { start: mv(self.start), control_a: mv(self.control_a), control_b: mv(self.control_b), end: mv(self.end) }
    }
}

/// SWAP symbol geometry, stroked with `stroke`. In `Cross` style it is a cross
/// on each of two wires joined by a connector. In `Crossing` style the wires
/// trade places along `strands`: `strands[0]` passes under `strands[1]`, which
/// is drawn over it with a white break `break_width` wide.
#[derive(Debug, Clone, PartialEq)]
pub struct SwapGeometry {
    /// The SWAP's element: `gate_size` wide, spanning its rows.
    pub bounds: Rect,
    pub style: SwapStyle,
    /// Cross centres, which are also the two operand wire positions.
    pub crosses: [Cross; 2],
    pub connector: Segment,
    pub strands: [Spline; 2],
    pub break_width: f32,
    pub stroke: f32,
    /// Stretches of the `Cross` connector inside open rings.
    pub hidden: Vec<(f32, f32)>,
}

impl SwapGeometry {
    /// The pieces of the `Cross` style's connector that are drawn.
    pub fn connector_runs(&self) -> Vec<(f32, f32)> {
        if self.hidden.is_empty() {
            return vec![(self.connector.y_start, self.connector.y_end)];
        }
        subtract_ranges(self.connector.y_start, self.connector.y_end, &self.hidden)
    }

    pub fn translate(self, dx: f32, dy: f32) -> Self {
        let mv = |c: Cross| Cross { center: Point { x: c.center.x + dx, y: c.center.y + dy }, ..c };
        Self {
            bounds: self.bounds.translate(dx, dy),
            crosses: self.crosses.map(mv),
            connector: Segment {
                x: self.connector.x + dx,
                y_start: self.connector.y_start + dy,
                y_end: self.connector.y_end + dy,
            },
            strands: self.strands.map(|s| s.translate(dx, dy)),
            hidden: self.hidden.into_iter().map(|(a, b)| (a + dy, b + dy)).collect(),
            ..self
        }
    }
}

/// SWAP geometry relative to its own element, from the topmost of its two
/// distinct wires to the bottommost.
pub fn swap_symbol(settings: &RenderSettings, wires: [usize; 2], style: SwapStyle) -> SwapGeometry {
    let top = wires[0].min(wires[1]);
    let bottom = wires[0].max(wires[1]);
    let gs = settings.gate_size;
    let center_y = |wire: usize| (wire - top) as f32 * row_pitch(settings) + gs / 2.0;
    let x = gs / 2.0;
    let cross = |wire| Cross { center: Point { x, y: center_y(wire) }, half_extent: SWAP_CROSS_RADIUS_FRAC * gs };
    // S-shaped strand with horizontal tangents at both ends of the element.
    let strand = |from: usize, to: usize| {
        let (y0, y1) = (center_y(from), center_y(to));
        Spline {
            start: Point { x: 0.0, y: y0 },
            control_a: Point { x, y: y0 },
            control_b: Point { x, y: y1 },
            end: Point { x: gs, y: y1 },
        }
    };
    SwapGeometry {
        bounds: Rect { x: 0.0, y: 0.0, width: gs, height: span_height(settings, bottom - top + 1) },
        style,
        crosses: [cross(top), cross(bottom)],
        connector: Segment { x, y_start: center_y(top), y_end: center_y(bottom) },
        // The strand leaving the top wire runs over the one leaving the bottom.
        strands: [strand(bottom, top), strand(top, bottom)],
        break_width: swap_break_width(settings.line_thickness),
        stroke: settings.line_thickness,
        hidden: Vec::new(),
    }
}

/// CZ geometry relative to its own element, from the topmost of its two
/// distinct wires to the bottommost: a control dot on each wire joined by a
/// connector, as a CNOT without targets. Operand order carries no meaning.
pub fn cz_symbol(settings: &RenderSettings, wires: [usize; 2]) -> CnotGeometry {
    cnot_symbol(settings, &cz_wires(wires), &[])
}

/// The order of a CZ symbol's dots: top wire first.
pub fn cz_wires(wires: [usize; 2]) -> [usize; 2] {
    [wires[0].min(wires[1]), wires[0].max(wires[1])]
}

/// Controlled-phase geometry: a control dot on one wire joined by a connector
/// to a gate box on the other, which holds the label. `symbol` is the dot and
/// connector (a CNOT control without targets) in an element as wide as the box;
/// `gate_box` is the box, drawn like a single-qubit gate box.
#[derive(Debug, Clone, PartialEq)]
pub struct ControlledPhaseGeometry {
    pub symbol: CnotGeometry,
    pub gate_box: Rect,
}

impl ControlledPhaseGeometry {
    pub fn translate(self, dx: f32, dy: f32) -> Self {
        Self { symbol: self.symbol.translate(dx, dy), gate_box: self.gate_box.translate(dx, dy) }
    }
}

/// Controlled-phase geometry relative to its own element, spanning the control
/// and target wires (`wires` is `[control, target]`). The element is as wide as
/// a gate box holding `label`; the dot is on its horizontal centre. The
/// connector runs from the dot to the box's edge, ending half a stroke inside
/// the box's border so it meets it with no gap.
pub fn controlled_phase_symbol(settings: &RenderSettings, wires: [usize; 2], label: LabelSize) -> ControlledPhaseGeometry {
    controlled_phase_symbol_of_width(settings, wires, box_width(settings, label))
}

/// As `controlled_phase_symbol` for an element already known to be `width` wide.
pub fn controlled_phase_symbol_of_width(settings: &RenderSettings, wires: [usize; 2], width: f32) -> ControlledPhaseGeometry {
    let [control, target] = wires;
    let top = control.min(target);
    let bottom = control.max(target);
    let gs = settings.gate_size;
    let height = span_height(settings, bottom - top + 1);
    let center_y = |wire: usize| (wire - top) as f32 * row_pitch(settings) + gs / 2.0;
    let x = width / 2.0;
    let half = settings.line_thickness / 2.0;
    let (box_y, y_start, y_end) = if target > control {
        (height - gs, center_y(control), height - gs + half)
    } else {
        (0.0, gs - half, center_y(control))
    };
    let mut symbol = cnot_symbol(settings, &[control], &[]);
    symbol.bounds.width = width;
    symbol.bounds.height = height;
    symbol.controls[0].center = Point { x, y: center_y(control) };
    symbol.connector = Segment { x, y_start, y_end };
    ControlledPhaseGeometry { symbol, gate_box: Rect { x: 0.0, y: box_y, width, height: gs } }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnLayout {
    pub x: f32,
    pub width: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum GateShape {
    Box(Rect),
    /// A Reset's cell: its label drawn borderless, with the wire restarting at its right edge.
    Reset(Rect),
    ConnectedBox(BoxConnectionGeometry),
    Cnot(CnotGeometry),
    Swap(SwapGeometry),
    Cz(CnotGeometry),
    ControlledPhase(ControlledPhaseGeometry),
}

#[derive(Debug, Clone, PartialEq)]
pub struct GateLayout {
    pub id: GateId,
    pub shape: GateShape,
    pub connector_label: Option<Rect>,
    /// The gate's classical condition, if it has one.
    pub condition: Option<FeedbackConnector>,
    /// Added controls: see [`control_geometries`].
    pub controls: Vec<CnotGeometry>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CircuitLayout {
    pub render_settings: RenderSettings,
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
    /// Barriers and slices, left to right.
    pub lines: Vec<LineLayout>,
}

impl CircuitLayout {
    pub fn gate_at_point(&self, point: Point) -> Option<GateId> {
        self.hit_regions.iter().find(|(rect, _)| rect.contains(point)).map(|(_, id)| *id)
    }
}

fn is_controlled_phase(gate: &Gate) -> bool {
    *gate.operation() == GateType::ControlledPhase
}

fn is_box(gate: &Gate) -> bool {
    !gate.operation().is_symbol()
}

pub fn has_gate_label(gate: &Gate) -> bool {
    (is_box(gate) || is_controlled_phase(gate)) && *gate.operation() != GateType::Measurement
}

/// Give enlarged labels enough room while keeping a uniform row pitch.
/// The stored gate size remains the minimum, and default-sized labels retain
/// the original layout of existing projects.
pub fn fit_gate_labels(document: &CircuitDocument, mut label_height: impl FnMut(&Gate) -> f32) -> RenderSettings {
    let mut settings = document.render_settings;
    if settings.gate_label_font_size() > GATE_LABEL_FONT_SIZE {
        let insets = 2.0 * (LABEL_PADDING + settings.line_thickness);
        for gate in document.gates().filter(|gate| has_gate_label(gate) && !gate.label.is_empty()) {
            let height = label_height(gate);
            if height > 0.0 {
                let rows = if is_controlled_phase(gate) { 1 } else { gate.body_span().count() };
                let min_gate_size = (height + insets - (rows - 1) as f32 * settings.row_gap) / rows as f32;
                settings.gate_size = settings.gate_size.max(min_gate_size.ceil());
            }
        }
    }
    settings
}

/// Compute the geometry of `document`. Gates missing from `label_sizes` are
/// treated as having an empty label.
#[cfg(test)]
pub fn layout(document: &CircuitDocument, label_sizes: &HashMap<GateId, LabelSize>) -> CircuitLayout {
    layout_with_connector_labels(document, label_sizes, &HashMap::new())
}

pub fn layout_with_connector_labels(
    document: &CircuitDocument,
    label_sizes: &HashMap<GateId, LabelSize>,
    connector_labels: &HashMap<GateId, LabelSize>,
) -> CircuitLayout {
    let settings = fit_gate_labels(document, |gate| {
        label_sizes.get(&gate.id()).map_or(0.0, |size| size.height)
    });
    let settings = &settings;
    let gs = settings.gate_size;
    let gap = settings.column_gap;
    let rows = document.rows();
    let pitch = row_pitch(settings);
    let label_of = |id: GateId| label_sizes.get(&id).copied().unwrap_or_default();

    let mut gates: Vec<_> = document.gates().collect();
    gates.sort_by_key(|gate| (gate.column(), *gate.span().start()));

    let mut columns = Vec::with_capacity(document.columns());
    // Wider where a barrier or slice needs it.
    let extra = boundary_extra(document, settings);
    let mut x = gap + extra[0];
    for column in 0..document.columns() {
        let width = gates
            .iter()
            .filter(|gate| gate.column() == column)
            .filter(|gate| is_box(gate) || is_controlled_phase(gate) || connector_labels.contains_key(&gate.id()))
            .map(|gate| {
                let box_width = if !is_box(gate) && !is_controlled_phase(gate) {
                    gs
                } else if *gate.operation() == GateType::Measurement {
                    measurement_box_width(settings)
                } else {
                    box_width(settings, label_of(gate.id()))
                };
                connector_labels.get(&gate.id()).map_or(box_width, |size| {
                    box_width.max(connector_label_column_width(settings, *size))
                })
            })
            .fold(gs, f32::max);
        columns.push(ColumnLayout { x, width });
        x += width + gap + extra[column + 1];
    }
    let width = x;
    let height = span_height(settings, rows);

    let mut gate_layouts = Vec::with_capacity(gates.len());
    let mut hit_regions = Vec::new();
    for gate in &gates {
        let column = columns[gate.column()];
        let top = *gate.body_span().start() as f32 * pitch;
        let condition_wire = document.condition_wire(gate);
        let cuts = line_cuts(settings, gate, condition_wire);
        let shape = if gate.operation().has_connection_style() {
            let geometry = box_connection_geometry(settings, gate.operands(), gate.body_span(), gate.connection_style(), label_of(gate.id()));
            let shell_width = geometry.bounds.width;
            let geometry = geometry.translate(column.x + (column.width - shell_width) / 2.0, top);
            hit_regions.push((geometry.bounds, gate.id()));
            GateShape::ConnectedBox(geometry)
        } else if *gate.operation() == GateType::Reset {
            let rect = Rect {
                x: column.x + (column.width - box_width(settings, label_of(gate.id()))) / 2.0,
                y: top,
                width: box_width(settings, label_of(gate.id())),
                height: gs,
            };
            hit_regions.push((rect, gate.id()));
            GateShape::Reset(rect)
        } else if is_box(gate) {
            let w = if *gate.operation() == GateType::Measurement {
                measurement_box_width(settings)
            } else {
                box_width(settings, label_of(gate.id()))
            };
            // A routed measurement reserves its whole span, but the meter
            // itself stays on the measured wire.
            let measurement = *gate.operation() == GateType::Measurement;
            let rect = Rect {
                x: column.x + (column.width - w) / 2.0,
                y: if measurement { gate.operands()[0] as f32 * pitch } else { top },
                width: w,
                height: if measurement { gs } else { span_height(settings, gate.body_span().count()) },
            };
            hit_regions.push((rect, gate.id()));
            if measurement && gate.result_wire().is_some() {
                // The connector selects the measurement too.
                let (offset, stroke) = classical_rail_geometry_for(gs, settings.line_thickness);
                let width = (2.0 * offset + stroke).max(6.0);
                hit_regions.push((Rect { x: rect.x + (w - width) / 2.0, y: top, width, height: span_height(settings, gate.span().count()) }, gate.id()));
            }
            GateShape::Box(rect)
        } else if is_controlled_phase(gate) {
            let mut geometry = controlled_phase_symbol(settings, gate.pair_wires(), label_of(gate.id()));
            geometry.symbol = geometry.symbol.with_open(&gate.pair_wires()[..1], gate.open_controls());
            geometry.symbol.hidden = cuts;
            let width = geometry.symbol.bounds.width;
            let geometry = geometry.translate(column.x + (column.width - width) / 2.0, top);
            hit_regions.push((geometry.symbol.bounds, gate.id()));
            GateShape::ControlledPhase(geometry)
        } else if *gate.operation() == GateType::CZ {
            let mut geometry = cz_symbol(settings, gate.pair_wires())
                .with_open(&cz_wires(gate.pair_wires()), gate.open_controls());
            geometry.hidden = cuts;
            let geometry = geometry
                .translate(column.x + (column.width - gs) / 2.0, top);
            hit_regions.push((geometry.bounds, gate.id()));
            GateShape::Cz(geometry)
        } else if *gate.operation() == GateType::Swap {
            let mut geometry = swap_symbol(settings, gate.swap_wires(), gate.swap_style());
            geometry.hidden = cuts;
            let geometry = geometry
                .translate(column.x + (column.width - gs) / 2.0, top);
            hit_regions.push((geometry.bounds, gate.id()));
            GateShape::Swap(geometry)
        } else {
            let (controls, targets) = gate.cnot_wires();
            let mut geometry = cnot_symbol(settings, controls, targets)
                .with_open(controls, gate.open_controls());
            geometry.hidden = cuts;
            let geometry = geometry
                .translate(column.x + (column.width - gs) / 2.0, top);
            // The whole element is clickable, as on the canvas.
            hit_regions.push((geometry.bounds, gate.id()));
            GateShape::Cnot(geometry)
        };
        let condition = condition_wire.map(|wire| {
            let x = match &shape {
                GateShape::Box(rect) | GateShape::Reset(rect) => rect.x + rect.width / 2.0,
                GateShape::ConnectedBox(geometry) => geometry.gate_box.x + geometry.gate_box.width / 2.0,
                GateShape::Cnot(geometry) | GateShape::Cz(geometry) => geometry.connector.x,
                GateShape::ControlledPhase(geometry) => geometry.symbol.connector.x,
                GateShape::Swap(geometry) => geometry.connector.x,
            };
            condition_connector(settings, gate, x, 0, wire)
        });
        if let Some(condition) = &condition {
            hit_regions.push((condition.hit_bounds, gate.id()));
        }
        let controls = if gate.added_controls().is_empty() {
            Vec::new()
        } else {
            let x = match &shape {
                GateShape::Box(rect) | GateShape::Reset(rect) => rect.x + rect.width / 2.0,
                GateShape::ConnectedBox(geometry) => geometry.gate_box.x + geometry.gate_box.width / 2.0,
                GateShape::Cnot(geometry) | GateShape::Cz(geometry) => geometry.connector.x,
                GateShape::ControlledPhase(geometry) => geometry.symbol.connector.x,
                GateShape::Swap(geometry) => geometry.connector.x,
            };
            control_geometries(settings, gate, x, 0, condition_wire)
        };
        // Dots between the gate's wires are already inside its own region.
        for side in controls.iter().filter(|side| side.connector.y_end > side.connector.y_start) {
            let half = (CNOT_CONTROL_RADIUS_FRAC * gs).max(3.0);
            let rect = Rect { x: side.connector.x - half, y: side.bounds.y, width: 2.0 * half, height: side.bounds.height };
            hit_regions.push((rect, gate.id()));
        }
        let connector_label = connector_labels.get(&gate.id()).and_then(|size| {
            let row = gate.result_wire().or_else(|| document.condition_wire(gate))?;
            let endpoint = Point { x: column.x + column.width / 2.0, y: row as f32 * pitch + gs / 2.0 };
            Some(connector_label_bounds(settings, endpoint, *size))
        });
        gate_layouts.push(GateLayout { id: gate.id(), shape, connector_label, condition, controls });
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

    let connector_rects: Vec<Rect> = gate_layouts.iter().filter_map(|gate| gate.connector_label).collect();
    let lines = line_layouts(document, settings, &columns, label_sizes, &connector_rects);

    CircuitLayout {
        lines,
        render_settings: *settings,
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

    #[test]
    fn classical_rails_keep_clear_spacing_at_supported_extremes() {
        for (gate_size, thickness) in [(10.0, 5.0), (100.0, 0.5), (100.0, 10.0)] {
            let settings = RenderSettings::new(gate_size, thickness, 4.0, 0.0, 8.0);
            let (offset, rail) = classical_rail_geometry(&settings);
            assert!(2.0 * offset > rail, "rail gap must remain visible: {gate_size}/{thickness}");
            assert!(offset < gate_size / 4.0, "rails should remain compact: {gate_size}/{thickness}");
            assert!(2.0 * offset + rail <= gate_size + f32::EPSILON);
        }
    }
    use crate::models::test_support::lock_ids;

    const EPS: f32 = 1e-4;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < EPS
    }

    fn cnot(layout: &CircuitLayout, id: GateId) -> &CnotGeometry {
        match &layout.gates.iter().find(|g| g.id == id).unwrap().shape {
            GateShape::Cnot(geometry) => geometry,
            _ => panic!("expected a CNOT"),
        }
    }

    #[test]
    fn swap_geometry_hit_region_and_reserved_span() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::Swap, 1, vec![2, 0], "").unwrap();
        let layout = layout(&doc, &HashMap::new());
        let GateShape::Swap(g) = &layout.gates.iter().find(|g| g.id == id).unwrap().shape else {
            panic!("expected a SWAP");
        };
        // Reversed operands give the same symbol: crosses on wires 0 and 2.
        assert_eq!(g.bounds, Rect { x: 56.0, y: 0.0, width: 40.0, height: 136.0 });
        assert!(approx(g.crosses[0].center.y, layout.wire_ys[0]));
        assert!(approx(g.crosses[1].center.y, layout.wire_ys[2]));
        assert!(approx(g.crosses[0].center.x, 76.0) && approx(g.connector.x, 76.0));
        assert!(approx(g.crosses[0].half_extent, 0.85 * CNOT_TARGET_RADIUS_FRAC * 40.0));
        assert!(approx(g.connector.y_start, 20.0) && approx(g.connector.y_end, 116.0));
        assert_eq!(layout.hit_regions, vec![(g.bounds, id)]);
        // Middle of the span, away from either cross, still selects it.
        assert_eq!(layout.gate_at_point(Point { x: 60.0, y: 68.0 }), Some(id));
        assert_eq!(layout.gate_at_point(Point { x: 100.0, y: 68.0 }), None);
        assert_eq!(layout.columns[1].width, 40.0);
        assert!(!layout.empty_cells.iter().any(|(cell, _)| cell.column == 1));
    }

    #[test]
    fn interaction_rotations_are_labelled_spanning_boxes_for_reversed_wires() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        for (column, operation) in [GateType::RXX, GateType::RYY, GateType::RZZ].into_iter().enumerate() {
            let id = doc.place(operation, column, vec![2, 0], "wide interaction label").unwrap();
            let sizes = HashMap::from([(id, LabelSize { width: 140.0, height: 18.0 })]);
            let drawn = layout(&doc, &sizes);
        let GateShape::ConnectedBox(geometry) = &drawn.gates.iter().find(|gate| gate.id == id).unwrap().shape else {
                panic!("interaction rotations must render as boxes");
            };
        assert_eq!(geometry.gate_box.height, span_height(&doc.render_settings, 3));
        assert!(drawn.hit_regions.contains(&(geometry.bounds, id)));
        assert!(drawn.columns[column].width >= geometry.bounds.width);
            assert!(!drawn.empty_cells.iter().any(|(cell, _)| cell.column == column));
        }
    }

    #[test]
    fn wire_breaks_stop_at_neighboring_elements() {
        let boxes = [(21.0, 31.0)];
        let occupied = [(10.0, 20.0), (21.0, 31.0), (32.0, 42.0)];
        let segments = wire_segments(0.0, 52.0, 7.0, &boxes, &occupied);
        assert!((segments[0].1 - (21.0 - 1.0 / 3.0)).abs() < 0.0001);
        assert!((segments[1].0 - (31.0 + 1.0 / 3.0)).abs() < 0.0001);
        assert_eq!(wire_segments(0.0, 52.0, 7.0, &[], &occupied), vec![(0.0, 52.0)]);
    }

    #[test]
    fn opposing_breaks_and_diagram_ends_keep_wire_segments() {
        let boxes = [(6.0, 16.0), (22.0, 32.0)];
        let segments = wire_segments(0.0, 38.0, 7.0, &boxes, &boxes);
        assert_eq!(segments, vec![(0.0, 4.0), (18.0, 20.0), (34.0, 38.0)]);
        // Legacy spacing of one pixel still retains a third of the wire.
        let boxes = [(1.0, 11.0), (12.0, 22.0)];
        let segments = wire_segments(0.0, 23.0, 7.0, &boxes, &boxes);
        assert!((segments[1].1 - segments[1].0 - 1.0 / 3.0).abs() < 0.0001);
        assert!(segments[0].1 > 0.0 && segments[2].0 < 23.0);
    }

    #[test]
    fn connection_styles_keep_box_width_and_wire_gaps_outside_box() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        doc.render_settings.set_gate_size(10.0);
        doc.render_settings.set_row_gap(1.0);
        doc.render_settings.column_gap = 1.0;
        doc.render_settings.set_line_thickness(5.0);
        doc.render_settings.set_corner_radius(50.0);
        let id = doc.place(GateType::RXX, 1, vec![2, 0], "theta").unwrap();
        let left_gate = doc.place(GateType::SingleQubit, 0, vec![1], "H").unwrap();
        let right_gate = doc.place(GateType::SingleQubit, 2, vec![1], "X").unwrap();
        let sizes = HashMap::from([(id, LabelSize { width: 24.0, height: 12.0 })]);
        let wire_breaks_layout = layout(&doc, &sizes);
        let GateShape::ConnectedBox(wire_breaks) = &wire_breaks_layout.gates.iter().find(|g| g.id == id).unwrap().shape else { panic!("expected connected box"); };
        assert_eq!(wire_breaks.wire_breaks.len(), 2);
        assert!(wire_breaks.markers.is_empty());
        let pad = box_connection_padding(&doc.render_settings);
        assert_eq!(pad, 7.0);
        assert_eq!(box_connection_corner_radius(&doc.render_settings), 0.5);
        let left_column = &wire_breaks_layout.columns[0];
        let right_column = &wire_breaks_layout.columns[2];
        assert!(wire_breaks.bounds.x >= left_column.x + left_column.width);
        assert!(wire_breaks.bounds.x + wire_breaks.bounds.width <= right_column.x);
        assert_eq!(wire_breaks.bounds, wire_breaks.gate_box);
        assert_eq!(wire_breaks_layout.columns[1].width, wire_breaks.gate_box.width);
        assert!(wire_breaks.wire_breaks[0].x < wire_breaks.gate_box.x);
        assert!(wire_breaks.wire_breaks[1].x >= wire_breaks.gate_box.x + wire_breaks.gate_box.width);
        // Raw desired gaps may reach neighbors; wire_segments clips them.
        let _ = (left_gate, right_gate);

        doc.set_connection_style(id, ConnectionStyle::ConnectionMarkers);
        let marker_layout = layout(&doc, &sizes);
        let GateShape::ConnectedBox(markers) = &marker_layout.gates.iter().find(|g| g.id == id).unwrap().shape else { panic!("expected connected box"); };
        assert!(markers.wire_breaks.is_empty());
        assert_eq!(markers.markers.len(), 4);
        assert!(markers.markers.iter().all(|marker| {
            marker.edge_x >= markers.gate_box.x
                && marker.edge_x <= markers.gate_box.x + markers.gate_box.width
                && marker.center_y - marker.radius >= markers.gate_box.y
                && marker.center_y + marker.radius <= markers.gate_box.y + markers.gate_box.height
        }));
        let wire_centers: Vec<_> = markers.markers.iter().map(|marker| marker.center_y).fold(Vec::new(), |mut ys, y| {
            if ys.last().copied() != Some(y) { ys.push(y); }
            ys
        });
        assert_eq!(wire_centers.len(), 2);
        assert!(wire_centers[1] - wire_centers[0] > 2.0 * markers.markers[0].radius);
        assert!(markers.markers.iter().all(|marker| marker.radius <= doc.render_settings.gate_size * 0.45));
    }

    fn cz(layout: &CircuitLayout, id: GateId) -> &CnotGeometry {
        match &layout.gates.iter().find(|g| g.id == id).unwrap().shape {
            GateShape::Cz(geometry) => geometry,
            _ => panic!("expected a CZ"),
        }
    }

    fn cphase(layout: &CircuitLayout, id: GateId) -> &ControlledPhaseGeometry {
        match &layout.gates.iter().find(|g| g.id == id).unwrap().shape {
            GateShape::ControlledPhase(geometry) => geometry,
            _ => panic!("expected a controlled phase"),
        }
    }

    #[test]
    fn cz_geometry_hit_region_and_reserved_span() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::CZ, 1, vec![2, 0], "").unwrap();
        // A label size for a CZ is ignored: it has no label.
        let sizes = HashMap::from([(id, LabelSize { width: 90.0, height: 16.0 })]);
        let layout = layout(&doc, &sizes);
        let g = cz(&layout, id);
        assert_eq!(g.bounds, Rect { x: 56.0, y: 0.0, width: 40.0, height: 136.0 });
        assert_eq!(g.controls.len(), 2);
        assert!(g.targets.is_empty());
        // Reversed operands give the same symbol: dots on wires 0 and 2.
        assert!(approx(g.controls[0].center.y, layout.wire_ys[0]) && approx(g.controls[1].center.y, layout.wire_ys[2]));
        assert!(approx(g.controls[0].center.x, 76.0) && approx(g.connector.x, 76.0));
        assert!(approx(g.controls[0].radius, CNOT_CONTROL_RADIUS_FRAC * 40.0));
        assert!(approx(g.connector.y_start, 20.0) && approx(g.connector.y_end, 116.0));
        assert_eq!(layout.hit_regions, vec![(g.bounds, id)]);
        assert_eq!(layout.gate_at_point(Point { x: 60.0, y: 68.0 }), Some(id));
        assert_eq!(layout.gate_at_point(Point { x: 100.0, y: 68.0 }), None);
        assert_eq!(layout.columns[1].width, 40.0);
        assert!(!layout.empty_cells.iter().any(|(cell, _)| cell.column == 1));
    }

    #[test]
    fn controlled_phase_is_a_dot_joined_to_a_gate_box_on_the_target_row() {
        let _guard = lock_ids();
        for (control, target) in [(0, 2), (2, 0), (0, 1), (1, 0)] {
            let mut doc = CircuitDocument::default();
            let id = doc.place(GateType::ControlledPhase, 1, vec![control, target], r"\phi").unwrap();
            let label = LabelSize { width: 10.0, height: 16.0 };
            let layout = layout(&doc, &HashMap::from([(id, label)]));
            let g = cphase(&layout, id);
            let rows = control.abs_diff(target) + 1;
            let top = control.min(target) as f32 * 48.0;
            // Same width rule as a gate box: 10 + 2 * (6 + 2) = 26, at least gate_size.
            assert_eq!(g.symbol.bounds, Rect { x: 56.0, y: top, width: 40.0, height: span_height(&doc.render_settings, rows) });
            // The box is a gate box on the target row, filling the element's width.
            let box_top = layout.wire_ys[target] - 20.0;
            assert_eq!(g.gate_box, Rect { x: 56.0, y: box_top, width: 40.0, height: 40.0 });
            // The dot is on the element's centre line, in the control row.
            assert!(approx(g.symbol.controls[0].center.x, 76.0));
            assert!(approx(g.symbol.controls[0].center.y, layout.wire_ys[control]));
            assert!(g.symbol.targets.is_empty());
            // The connector runs from the dot to half a stroke inside the box's near edge.
            let (start, end) = (g.symbol.connector.y_start, g.symbol.connector.y_end);
            assert!(start < end);
            if target > control {
                assert!(approx(start, layout.wire_ys[control]) && approx(end, box_top + 1.0));
            } else {
                assert!(approx(start, box_top + 40.0 - 1.0) && approx(end, layout.wire_ys[control]));
            }
            assert_eq!(layout.hit_regions, vec![(g.symbol.bounds, id)]);
            assert_eq!(layout.empty_cells.iter().filter(|(c, _)| c.column == 1).count(), 3 - rows);
        }
    }

    #[test]
    fn controlled_phase_width_follows_the_label_and_stays_centred_in_its_column() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::ControlledPhase, 1, vec![0, 2], r"\phi").unwrap();
        let h = doc.place(GateType::SingleQubit, 2, vec![0], "H").unwrap();
        let narrow = layout(&doc, &HashMap::from([(id, LabelSize { width: 8.0, height: 16.0 })]));
        let wide = layout(&doc, &HashMap::from([(id, LabelSize { width: 60.0, height: 20.0 })]));
        // Never narrower than gate_size; otherwise label + 2 * (padding + border).
        assert_eq!(narrow.columns[1].width, 40.0);
        let g = cphase(&wide, id);
        assert_eq!(wide.columns[1].width, 76.0);
        assert_eq!(g.symbol.bounds.width, 76.0);
        assert_eq!(g.gate_box.width, 76.0);
        assert_eq!(wide.columns[2].x - narrow.columns[2].x, 36.0);
        assert!(wide.gates.iter().any(|g| g.id == h));
        // The dot is on the column's centre line, as other gates' centres are.
        assert!(approx(g.symbol.controls[0].center.x, wide.columns[1].x + 38.0));
        // The column is as wide as the widest box gate, as for any box.
        let mut doc2 = CircuitDocument::default();
        let a = doc2.place(GateType::ControlledPhase, 0, vec![0, 1], "a").unwrap();
        let wide2 = layout(&doc2, &HashMap::from([(a, LabelSize { width: 60.0, height: 16.0 })]));
        assert_eq!(wide2.columns[0].width, 76.0);
        // The whole element, label included, is the hit region.
        assert_eq!(wide.gate_at_point(Point { x: g.gate_box.x + 70.0, y: g.gate_box.y + 5.0 }), Some(id));
        assert_eq!(wide.gate_at_point(Point { x: g.gate_box.x + 5.0, y: 68.0 }), Some(id));
    }

    #[test]
    fn crossing_swap_strands_trade_wires_and_cross_at_the_middle() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::Swap, 1, vec![2, 0], "").unwrap();
        doc.set_swap_style(id, SwapStyle::Crossing);
        let layout = layout(&doc, &HashMap::new());
        let GateShape::Swap(g) = &layout.gates[0].shape else { panic!("expected a SWAP") };
        assert_eq!(g.style, SwapStyle::Crossing);
        let (left, right) = (g.bounds.x, g.bounds.x + g.bounds.width);
        let [under, over] = g.strands;
        // Each strand leaves one operand wire at the left edge and reaches the other at the right.
        assert!(approx(over.start.x, left) && approx(over.end.x, right));
        assert!(approx(over.start.y, layout.wire_ys[0]) && approx(over.end.y, layout.wire_ys[2]));
        assert!(approx(under.start.y, layout.wire_ys[2]) && approx(under.end.y, layout.wire_ys[0]));
        // Horizontal tangents at both ends.
        assert!(approx(over.control_a.y, over.start.y) && approx(over.control_b.y, over.end.y));
        // They meet at the middle of the span, half-way across the element.
        let (a, b) = (over.at(0.5), under.at(0.5));
        assert!(approx(a.x, b.x) && approx(a.y, b.y));
        assert!(approx(a.x, left + 20.0) && approx(a.y, layout.wire_ys[1]));
        assert!(approx(g.break_width, 3.0 * g.stroke));
        // Thin lines keep a visible gap on each side; thick ones a stroke-wide gap.
        for (stroke, expected) in [(0.5, 3.5), (1.0, 4.0), (1.5, 4.5), (2.0, 6.0), (5.0, 15.0)] {
            assert!(approx(swap_break_width(stroke), expected), "{stroke}");
        }
        // The hit region is still one rectangle over the span.
        assert_eq!(layout.hit_regions, vec![(g.bounds, id)]);
    }

    #[test]
    fn default_grid_wires_and_columns() {
        // Defaults: gate 40, line 2, row gap 8, column gap 8; 3 rows, DEFAULT_COLUMNS columns.
        let doc = CircuitDocument::default();
        let layout = layout(&doc, &HashMap::new());
        assert_eq!(layout.wire_ys, vec![20.0, 68.0, 116.0]);
        assert_eq!(layout.height, 136.0);
        for (c, column) in layout.columns.iter().enumerate() {
            assert_eq!(column.width, 40.0);
            assert_eq!(column.x, 8.0 + c as f32 * 48.0);
        }
        assert_eq!(layout.width, 8.0 + CircuitDocument::DEFAULT_COLUMNS as f32 * 48.0);
        assert_eq!(layout.wire_x, (0.0, layout.width));
        assert_eq!(layout.empty_cells.len(), 3 * CircuitDocument::DEFAULT_COLUMNS);
        assert!(layout.gates.is_empty() && layout.hit_regions.is_empty());
    }

    #[test]
    fn measurement_box_width_matches_canvas_meter_with_small_gate_settings() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(1, 1).unwrap();
        doc.render_settings.set_gate_size(10.0);
        doc.render_settings.set_line_thickness(5.0);
        doc.place(GateType::Measurement, 0, vec![0], "M").unwrap();
        let geometry = layout(&doc, &HashMap::new());
        let GateShape::Box(bounds) = geometry.gates[0].shape else { panic!("measurement box expected") };
        assert_eq!(bounds.width, measurement_box_width(&doc.render_settings));
        assert!(bounds.width >= doc.render_settings.gate_size);
        let metrics = measurement_box_metrics(&doc.render_settings);
        assert!(metrics.border < doc.render_settings.line_thickness);
        assert!(metrics.content_size >= 1.0);
        assert!(metrics.padding + metrics.border < doc.render_settings.gate_size / 2.0);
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
        // 60 + 2 * (6 + 2) = 76.
        assert_eq!(layout.columns[0], ColumnLayout { x: 8.0, width: 40.0 });
        assert_eq!(layout.columns[1], ColumnLayout { x: 56.0, width: 76.0 });
        assert_eq!(layout.columns[2], ColumnLayout { x: 140.0, width: 40.0 });
        // Empty cells in the wide column are centred.
        let (_, cell) = layout.empty_cells.iter().find(|(c, _)| *c == Coordinate { row: 0, column: 1 }).unwrap();
        assert_eq!(*cell, Rect { x: 74.0, y: 0.0, width: 40.0, height: 40.0 });
        let rect = Rect { x: 56.0, y: 48.0, width: 76.0, height: 40.0 };
        assert!(layout.gates.contains(&GateLayout { id: wide, shape: GateShape::Box(rect), connector_label: None, condition: None, controls: Vec::new() }));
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
            assert_eq!(g.controls[0].center, Point { x, y: layout.wire_ys[control] });
            assert_eq!(g.targets[0].center, Point { x, y: layout.wire_ys[target] });
            assert!(approx(g.controls[0].radius, 4.8) && approx(g.targets[0].radius, 12.0));
            assert_eq!(g.connector, Segment { x, y_start: layout.wire_ys[control.min(target)], y_end: layout.wire_ys[control.max(target)] });
            let rows = control.abs_diff(target) + 1;
            let top = control.min(target) as f32 * 48.0;
            assert_eq!(g.bounds, Rect { x: 56.0, y: top, width: 40.0, height: span_height(&doc.render_settings, rows) });
            // A CNOT adds no column width and reserves its whole span.
            assert_eq!(layout.columns[1].width, 40.0);
            assert_eq!(layout.empty_cells.iter().filter(|(c, _)| c.column == 1).count(), 3 - rows);
        }
    }

    #[test]
    fn the_whole_cnot_element_hits_the_gate_and_gaps_hit_nothing() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::CNOT, 1, vec![0, 2], "").unwrap();
        let h = doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let layout = layout(&doc, &HashMap::new());
        let g = cnot(&layout, id);
        assert_eq!(layout.hit_regions.iter().filter(|(_, hit)| *hit == id).collect::<Vec<_>>(), [&(g.bounds, id)]);
        for point in [
            g.controls[0].center,
            Point { x: g.controls[0].center.x + g.controls[0].radius, y: g.controls[0].center.y },
            Point { x: g.connector.x, y: (g.connector.y_start + g.connector.y_end) / 2.0 },
            Point { x: g.connector.x, y: layout.wire_ys[1] },
            g.targets[0].center,
            Point { x: g.targets[0].center.x - g.targets[0].radius, y: g.targets[0].center.y },
            // Away from the symbol but inside the element, including the corners.
            Point { x: 58.0, y: layout.wire_ys[1] },
            Point { x: g.bounds.x, y: g.bounds.y },
            Point { x: g.bounds.x + g.bounds.width, y: g.bounds.y + g.bounds.height },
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
            // Column gap beside the CNOT element.
            Point { x: 100.0, y: layout.wire_ys[1] },
            // Empty column.
            Point { x: 124.0, y: 20.0 },
        ] {
            assert_eq!(layout.gate_at_point(point), None, "{point:?}");
        }
    }
    #[test]
    fn generalized_cnot_maps_roles_to_one_connector_and_hit_region() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(6, 2).unwrap();
        let id = doc.place_cnot(1, vec![4, 1, 3, 5], 2, "").unwrap();
        let layout = layout(&doc, &HashMap::new());
        let geometry = cnot(&layout, id);
        assert_eq!(geometry.controls.iter().map(|c| c.center.y).collect::<Vec<_>>(),
                   [layout.wire_ys[4], layout.wire_ys[1]]);
        assert_eq!(geometry.targets.iter().map(|c| c.center.y).collect::<Vec<_>>(),
                   [layout.wire_ys[3], layout.wire_ys[5]]);
        assert_eq!(geometry.connector.y_start, layout.wire_ys[1]);
        assert_eq!(geometry.connector.y_end, layout.wire_ys[5]);
        assert_eq!(layout.gate_at_point(Point { x: geometry.connector.x, y: layout.wire_ys[2] }), Some(id));
        assert_eq!(layout.hit_regions.len(), 1);
    }

    #[test]
    fn routed_measurement_keeps_its_meter_on_the_measured_wire_and_reserves_the_span() {
        let mut doc = CircuitDocument::new(3, 2).unwrap();
        let id = doc.place(GateType::Measurement, 0, vec![2], "").unwrap();
        doc.set_wire_classical(0, true);
        doc.set_result_wire(id, Some(0)).unwrap();
        let geometry = layout(&doc, &HashMap::new());
        let GateShape::Box(bounds) = geometry.gates[0].shape else { panic!("measurement box expected") };
        let pitch = row_pitch(&geometry.render_settings);
        assert_eq!(bounds.y, 2.0 * pitch);
        assert_eq!(bounds.height, geometry.render_settings.gate_size);
        // The meter and the connector both select the measurement.
        let regions: Vec<_> = geometry.hit_regions.iter().filter(|(_, hit)| *hit == id).collect();
        assert_eq!(regions.len(), 2);
        assert!(regions.iter().any(|(rect, _)| rect.y == 0.0 && rect.height > bounds.height));
        // Cells under the connector are not empty.
        assert!(geometry.empty_cells.iter().all(|(cell, _)| cell.column != 0));
    }

    #[test]
    fn result_connector_runs_below_the_meter_when_destination_is_below() {
        let c = result_connector(40.0, 10.0, 50.0, 20.0, 70.0, 40.0, 2.0, ResultStyle::Join);
        assert!(approx(c.x, 40.0));
        assert!(approx(c.y_start, 50.0));
        assert!(approx(c.y_end, 70.0 + classical_rail_geometry_for(40.0, 2.0).0 + 1.0));
        let (offset, stroke) = classical_rail_geometry_for(40.0, 2.0);
        assert!(approx(c.rail_offset, offset) && approx(c.rail_stroke, stroke));
    }

    #[test]
    fn result_connector_merges_into_the_destination_rails() {
        let (offset, stroke) = classical_rail_geometry_for(40.0, 2.0);
        // Destination below: the upper rail is the near one and the rails end at the lower rail's outer edge.
        let c = result_connector(40.0, 10.0, 50.0, 20.0, 70.0, 40.0, 2.0, ResultStyle::Join);
        assert!(approx(c.near_rail_y, 70.0 - offset));
        assert!(approx(c.y_end, 70.0 + offset + stroke / 2.0));
        let (x0, x1) = c.cut.unwrap();
        assert!(approx(x0, 40.0 - offset - stroke / 2.0) && approx(x1, 40.0 + offset + stroke / 2.0));
        assert!(c.arrow.is_none());
        // Destination above: mirrored.
        let up = result_connector(40.0, 10.0, 50.0, 20.0, 5.0, 40.0, 2.0, ResultStyle::Join);
        assert!(approx(up.near_rail_y, 5.0 + offset));
        assert!(approx(up.y_end, 5.0 - offset - stroke / 2.0));
    }

    #[test]
    fn result_connector_arrow_is_centred_and_touches_the_near_rail() {
        let (offset, stroke) = classical_rail_geometry_for(40.0, 2.0);
        for (dest, dir) in [(70.0_f32, 1.0_f32), (5.0, -1.0)] {
            let c = result_connector(40.0, 10.0, 50.0, 20.0, dest, 40.0, 2.0, ResultStyle::Arrow);
            let arrow = c.arrow.unwrap();
            assert!(c.cut.is_none());
            assert!(approx(arrow.tip.x, 40.0), "centred between the rails");
            // The tip touches the outer edge of the near rail, and the rails stop at the arrowhead's base.
            assert!(approx(arrow.tip.y, dest - dir * offset - dir * stroke / 2.0));
            assert!(approx(c.y_end, arrow.base_y));
            assert!(approx((arrow.tip.y - arrow.base_y).abs(), 0.24 * 40.0));
            assert!(arrow.half_width >= offset + stroke / 2.0, "the head is wider than the rails");
        }
    }

    #[test]
    fn subtract_ranges_splits_around_cuts() {
        assert_eq!(subtract_ranges(0.0, 10.0, &[(3.0, 5.0)]), vec![(0.0, 3.0), (5.0, 10.0)]);
        assert_eq!(subtract_ranges(0.0, 10.0, &[(-2.0, 2.0), (8.0, 12.0)]), vec![(2.0, 8.0)]);
        assert_eq!(subtract_ranges(0.0, 10.0, &[(20.0, 30.0)]), vec![(0.0, 10.0)]);
        assert!(subtract_ranges(0.0, 10.0, &[(-1.0, 11.0)]).is_empty());
    }

    #[test]
    fn result_connector_runs_above_the_meter_when_destination_is_above() {
        let c = result_connector(40.0, 10.0, 50.0, 20.0, 5.0, 40.0, 2.0, ResultStyle::Join);
        assert!(approx(c.x, 40.0));
        assert!(approx(c.y_start, 10.0));
        assert!(approx(c.y_end, 5.0 - classical_rail_geometry_for(40.0, 2.0).0 - 1.0));
        let (offset, stroke) = classical_rail_geometry_for(40.0, 2.0);
        assert!(approx(c.rail_offset, offset) && approx(c.rail_stroke, stroke));
    }

    fn lifetime_doc() -> (CircuitDocument, GateId, GateId) {
        let mut doc = CircuitDocument::new(2, 6).unwrap();
        doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let meter = doc.place(GateType::Measurement, 1, vec![0], "").unwrap();
        doc.set_meter_output(meter, crate::utils::MeterOutput::End);
        let reset = doc.place(GateType::Reset, 3, vec![0], r"|0\rangle").unwrap();
        doc.place(GateType::SingleQubit, 4, vec![0], "X").unwrap();
        (doc, meter, reset)
    }

    #[test]
    fn wire_runs_split_at_each_transition_and_clip_to_segments() {
        use WireState::{Classical, Inactive, Quantum};
        let runs = wire_runs(0.0, 100.0, Quantum, &[(20.0, Inactive), (60.0, Quantum), (80.0, Classical)]);
        assert_eq!(runs.iter().map(|r| (r.start, r.end, r.state)).collect::<Vec<_>>(), [
            (0.0, 20.0, Quantum), (20.0, 60.0, Inactive), (60.0, 80.0, Quantum), (80.0, 100.0, Classical),
        ]);
        // A transition at the very start or past the end adds no empty run.
        assert_eq!(wire_runs(0.0, 10.0, Quantum, &[(0.0, Classical), (30.0, Quantum)]).len(), 1);
        let clipped = clip_runs((10.0, 70.0), &runs);
        assert_eq!(clipped.iter().map(|r| (r.start, r.end)).collect::<Vec<_>>(), [(10.0, 20.0), (20.0, 60.0), (60.0, 70.0)]);
        assert!(clip_runs((20.0, 20.0), &runs).is_empty());
    }

    #[test]
    fn reset_cell_is_a_borderless_box_sized_by_its_label_and_marks_the_wire_lifetime() {
        let (doc, meter, reset) = lifetime_doc();
        let mut sizes = HashMap::new();
        sizes.insert(reset, LabelSize { width: 60.0, height: 14.0 });
        let layout = layout(&doc, &sizes);
        let placed = |id| layout.gates.iter().find(|g| g.id == id).unwrap();
        let GateShape::Reset(rect) = placed(reset).shape else { panic!("a reset cell is expected") };
        let GateShape::Box(meter_box) = placed(meter).shape else { panic!("a meter box is expected") };
        let settings = layout.render_settings;
        assert!(approx(rect.width, box_width(&settings, LabelSize { width: 60.0, height: 14.0 })));
        assert!(approx(rect.height, settings.gate_size) && approx(rect.y, 0.0));
        let column = layout.columns[3];
        assert!(approx(rect.x + rect.width / 2.0, column.x + column.width / 2.0));
        assert_eq!(layout.gate_at_point(Point { x: rect.x + 1.0, y: 1.0 }), Some(reset));

        let transitions = wire_transitions(&doc, &layout);
        assert_eq!(transitions[1], []);
        assert_eq!(transitions[0], [
            (meter_box.x + meter_box.width, WireState::Inactive),
            (rect.x, WireState::Inactive),
            (rect.x + rect.width, WireState::Quantum),
        ]);
        let runs = wire_runs(0.0, layout.width, doc.initial_wire_state(0), &transitions[0]);
        let drawn: Vec<_> = runs.iter().filter(|run| run.state == WireState::Quantum).map(|run| (run.start, run.end)).collect();
        assert_eq!(drawn, [(0.0, meter_box.x + meter_box.width), (rect.x + rect.width, layout.width)]);
    }

    #[test]
    fn only_a_reset_on_a_live_wire_gets_an_end_tick() {
        let (doc, _, ended_reset) = lifetime_doc();
        let ended_layout = layout(&doc, &HashMap::new());
        assert!(!reset_ends_live_wire(&doc, ended_reset));
        assert!(wire_end_ticks(&doc, &ended_layout).is_empty());

        let mut live = CircuitDocument::new(1, 3).unwrap();
        live.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let reset = live.place(GateType::Reset, 1, vec![0], "").unwrap();
        let layout = layout(&live, &HashMap::new());
        let GateShape::Reset(rect) = layout.gates.iter().find(|g| g.id == reset).unwrap().shape else { panic!() };
        let ticks = wire_end_ticks(&live, &layout);
        assert_eq!(ticks.len(), 1);
        let tick = ticks[0];
        assert!(approx(tick.x + tick.width, rect.x), "the tick abuts the cell's left edge");
        assert!(approx(tick.y + tick.height / 2.0, layout.wire_ys[0]));
        assert!(tick.height < layout.render_settings.gate_size);
    }

    #[test]
    fn a_classical_meter_still_starts_its_rails_at_the_meter_edge() {
        let mut doc = CircuitDocument::new(1, 3).unwrap();
        let meter = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        let layout = layout(&doc, &HashMap::new());
        let GateShape::Box(bounds) = layout.gates.iter().find(|g| g.id == meter).unwrap().shape else { panic!() };
        assert_eq!(wire_transitions(&doc, &layout)[0], [(bounds.x + bounds.width, WireState::Classical)]);
    }

    /// A line stopped `ring_reach` from a ring never enters its hole, and ends
    /// within the ring's stroke when the line is narrow enough to allow it.
    #[test]
    fn lines_stop_at_an_open_ring_without_entering_it() {
        for radius in [1.2_f32, 3.0, 4.8, 6.0, 12.0] {
            for thickness in [0.1, 1.0, 2.0, 5.0] {
                let stroke = ring_stroke(radius, thickness);
                let hole = radius - stroke;
                assert!(hole >= radius / 2.0, "the ring stays hollow");
                let rail = (thickness.min(5.0) + 2.0) / 2.0;
                for (offset, width) in [(0.0, thickness), (rail, thickness), (-rail, thickness)] {
                    let reach = ring_reach(radius, thickness, offset, width);
                    let near = (f32::abs(offset) - width / 2.0).max(0.0);
                    assert!(near.hypot(reach) >= hole - 1e-4, "r {radius} t {thickness} offset {offset}");
                    let far = f32::abs(offset) + width / 2.0;
                    if far.hypot(hole) <= radius {
                        assert!(far.hypot(reach) <= radius + 1e-4, "no notch at r {radius} t {thickness} offset {offset}");
                    }
                }
            }
        }
    }

    #[test]
    fn condition_rails_meet_the_outside_of_each_shape() {
        let _guard = lock_ids();
        let settings = RenderSettings::default();
        let size = settings.gate_size;
        let pitch = size + settings.row_gap;
        let mut doc = CircuitDocument::new(6, 6).unwrap();
        // Rails from a wire two rows above the gate's top wire, and two below.
        let ends = |doc: &CircuitDocument, id| {
            let gate = doc.gate(id).unwrap();
            [0, 5].map(|wire| {
                let connector = condition_connector(&settings, gate, size / 2.0, 0, wire);
                let rails = connector.rails.unwrap();
                let end = if wire == 0 { rails[0].y + rails[0].height } else { rails[0].y };
                end - if wire == 0 { 2.0 } else { 3.0 } * pitch - size / 2.0
            })
        };

        // A box is met at its edge.
        let single = doc.place(GateType::SingleQubit, 0, vec![2], "H").unwrap();
        assert_eq!(condition_connector(&settings, doc.gate(single).unwrap(), size / 2.0, 0, 0).control.y, size / 2.0);
        let block = doc.place(GateType::RZZ, 1, vec![2, 3], "").unwrap();
        assert_eq!(ends(&doc, block), [-size / 2.0, size / 2.0]);

        // Circles, dots and crosses are met inside their own half height.
        for (column, operation) in [(2, GateType::CNOT), (3, GateType::CZ), (4, GateType::Swap)] {
            let id = doc.place(operation, column, vec![2, 3], "").unwrap();
            let [above, below] = ends(&doc, id);
            assert!(above <= 0.0 && above > -size / 2.0, "{column}: {above}");
            assert!(below >= 0.0 && below < size / 2.0, "{column}: {below}");
        }

        // Between the wires there are no rails, and only an open ring cuts
        // the gate's line.
        let cz = doc.place(GateType::CZ, 5, vec![1, 4], "").unwrap();
        let gate = doc.gate(cz).unwrap();
        assert!(condition_connector(&settings, gate, size / 2.0, 0, 2).rails.is_none());
        assert!(line_cuts(&settings, gate, Some(2)).is_empty());
        let mut doc = CircuitDocument::new(6, 6).unwrap();
        doc.set_wire_classical(2, true);
        let meter = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        doc.set_result_wire(meter, Some(2)).unwrap();
        let cz = doc.place(GateType::CZ, 5, vec![1, 4], "").unwrap();
        doc.set_condition_source(cz, Some(meter)).unwrap();
        doc.set_condition_open(cz, true);
        let (from, to) = line_cuts(&settings, doc.gate(cz).unwrap(), Some(2))[0];
        assert_eq!((from + to) / 2.0, pitch + size / 2.0);
    }
}
