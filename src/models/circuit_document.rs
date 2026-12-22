use std::{collections::HashSet, ops::RangeInclusive};
use serde::{Deserialize, Serialize};

use crate::models::{Gate, LabelSide, RenderSettings, SpanLabel};
use crate::utils::{ConnectionStyle, Coordinate, GateId, GateType, MeterOutput, ResultStyle, SwapStyle, WireState};

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WireLabel {
    pub text: String,
    pub render_latex: bool,
    #[serde(default)]
    pub classical: bool,
}

/// Editable figure data, independent of windows, selection and rendering caches.
#[derive(Clone, Debug, PartialEq)]
pub struct CircuitDocument {
    rows: usize,
    columns: usize,
    gates: Vec<Gate>,
    /// Barriers and slices; see `line.rs`.
    pub(super) lines: Vec<super::line::Line>,
    pub(super) wire_labels: Vec<WireLabel>,
    pub(super) span_labels: Vec<SpanLabel>,
    pub render_settings: RenderSettings,
    name: String,
    text_font: String,
    math_font: String,
    /// Set only while loading a saved file, whose gates may sit after a
    /// classical-output meter. Skips the wire-state rules for placement.
    lenient: bool,
}

/// What a gate does to its wire's lifetime, for renderers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifetimeEvent {
    /// A classical-output meter: the wire is classical after it.
    Classical,
    /// An ending meter: the wire is inactive after it.
    End,
    /// A Reset: the wire is quantum again from its column onward.
    Reset,
}

/// A wire-lifetime rule an edit can break. Identified by gate so that the same
/// problem in a loaded legacy file is not mistaken for a new one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Violation {
    GateOnClassical(GateId),
    GateOnInactive(GateId),
    ResetOnClassical(GateId),
    RouteNotClassical(GateId),
}

impl Violation {
    fn error(self) -> PlacementError {
        match self {
            Self::GateOnClassical(_) | Self::ResetOnClassical(_) => PlacementError::ClassicalWire,
            Self::GateOnInactive(_) => PlacementError::InactiveWire,
            Self::RouteNotClassical(_) => PlacementError::NotClassicalWire,
        }
    }

    fn reason(self) -> &'static str {
        match self {
            Self::GateOnClassical(_) => "Remove the gates after this meter on its wire first.",
            Self::GateOnInactive(_) => "Gates later on this wire would have no wire. Remove them or restart the wire with a Reset first.",
            Self::ResetOnClassical(_) => "A later Reset would sit on a classical wire. Remove it first.",
            Self::RouteNotClassical(_) => "A later measurement sends its result to this wire.",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum PlacementError {
    WrongOperandCount,
    MissingCnotRole,
    OutsideGrid,
    RepeatedOperand,
    Occupied,
    UnknownGate,
    /// An operand is on a classical wire, which gates cannot act on.
    ClassicalWire,
    /// An operand is on a wire that has ended and not yet been restarted by a Reset.
    InactiveWire,
    /// A measurement's result destination is not a classical wire.
    NotClassicalWire,
    /// The selected feedback source is not an earlier routed measurement.
    InvalidConditionSource,
    /// The gate's box would cover the condition's classical wire.
    CoveredConditionWire,
    /// A crossing SWAP has no line at a classical wire between its wires.
    CrossingSwapCondition,
    UsedMeasurementResult,
    /// An added control is on a wire the gate already acts on.
    ControlOnOperand,
    /// The gate's box would cover an added control's wire.
    CoveredControlWire,
    /// A crossing SWAP has no line at a control's wire between its wires.
    CrossingSwapControl,
}

/// Longest circuit name, in characters. Longer names are cut when set and rejected on load.
pub const MAX_NAME_CHARS: usize = 200;

impl CircuitDocument {
    pub(crate) const MAX_CELLS: usize = 50_000;
    /// Empty columns kept after the last gate.
    pub const MIN_FREE_COLUMNS: usize = 2;
    /// Width of a new circuit and the least the grid is ever fitted to.
    pub const DEFAULT_COLUMNS: usize = 3;
    /// Most rows the editor will resize to, whether by the + button or typed input.
    pub const MAX_ROWS: usize = 100;

    pub fn new(rows: usize, columns: usize) -> Option<Self> {
        if !Self::supports_grid(rows, columns) {
            return None;
        }
        Some(Self {
            rows,
            columns,
            gates: Vec::new(),
            lines: Vec::new(),
            wire_labels: vec![WireLabel::default(); rows],
            span_labels: Vec::new(),
            render_settings: RenderSettings::default(),
            name: String::new(),
            text_font: crate::utils::defaults::render_settings::TEXT_FONT.to_string(),
            math_font: crate::utils::defaults::render_settings::MATH_FONT.to_string(),
            lenient: false,
        })
    }

    /// The circuit's name, shown in the title bar and used as the default file
    /// name. Empty when the circuit is unnamed.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Sets the name, with control characters (line breaks, tabs) replaced by
    /// spaces, cut to [`MAX_NAME_CHARS`] characters and trimmed of surrounding
    /// whitespace. An empty name unnames the circuit. Returns false and
    /// changes nothing when the result equals the current name.
    pub fn set_name(&mut self, name: &str) -> bool {
        let name: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        let name: String = name.trim().chars().take(MAX_NAME_CHARS).collect();
        let name = name.trim_end();
        if name == self.name {
            return false;
        }
        self.name = name.to_string();
        true
    }

    /// Family name of the font used for plain-text labels.
    pub fn text_font(&self) -> &str {
        &self.text_font
    }

    /// Sets the text font family. Returns false and changes nothing when the
    /// trimmed name is empty or already in use.
    pub fn set_text_font(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || name == self.text_font {
            return false;
        }
        self.text_font = name.to_string();
        true
    }

    /// Family name of the bundled math font used for LaTeX labels.
    pub fn math_font(&self) -> &str {
        &self.math_font
    }

    /// Sets the math font family. Returns false and changes nothing when the
    /// trimmed name is empty or already in use.
    pub fn set_math_font(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || name == self.math_font {
            return false;
        }
        self.math_font = name.to_string();
        true
    }

    /// Project loading turns this on while placing saved gates, so older files
    /// with gates after a classical-output meter still open. It must be off
    /// before the document is returned or edited.
    pub(crate) fn set_lenient(&mut self, lenient: bool) {
        self.lenient = lenient;
    }

    pub(super) fn supports_grid(rows: usize, columns: usize) -> bool {
        rows > 0 && columns > 0 && rows.saturating_mul(columns) <= Self::MAX_CELLS
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn wire_labels(&self) -> &[WireLabel] { &self.wire_labels }

    pub fn wire_label(&self, wire: usize) -> Option<&WireLabel> { self.wire_labels.get(wire) }

    /// Whether `wire` is a classical register from its label. False when out of range.
    pub fn is_classical_wire(&self, wire: usize) -> bool {
        self.wire_label(wire).is_some_and(|label| label.classical)
    }

    /// The lifetime events on `wire`, in no particular order: `(column, gate, event)`.
    pub fn lifetime_events(&self, wire: usize) -> Vec<(usize, GateId, LifetimeEvent)> {
        self.lifetime_events_ignoring(wire, None)
    }

    fn lifetime_events_ignoring(&self, wire: usize, ignore: Option<GateId>) -> Vec<(usize, GateId, LifetimeEvent)> {
        self.gates
            .iter()
            .filter(|gate| Some(gate.id()) != ignore && gate.operands() == [wire])
            .filter_map(|gate| {
                let event = match (gate.operation(), gate.meter_output()) {
                    (GateType::Measurement, MeterOutput::Classical) => LifetimeEvent::Classical,
                    (GateType::Measurement, MeterOutput::End) => LifetimeEvent::End,
                    (GateType::Reset, _) => LifetimeEvent::Reset,
                    _ => return None,
                };
                Some((gate.column(), gate.id(), event))
            })
            .collect()
    }

    /// The state `wire` starts in: classical when its label says so.
    pub fn initial_wire_state(&self, wire: usize) -> WireState {
        if self.is_classical_wire(wire) { WireState::Classical } else { WireState::Quantum }
    }

    /// What `wire` holds in `column`, the state a gate placed there would act
    /// on. A meter changes it from the next column; a Reset restarts it in its
    /// own column. The latest change wins, and a Reset beats a meter that
    /// takes effect in the same column.
    pub fn wire_state(&self, wire: usize, column: usize) -> WireState {
        self.wire_state_ignoring(wire, column, None)
    }

    /// As `wire_state`, leaving out the gate `ignore` (the gate being edited).
    pub fn wire_state_ignoring(&self, wire: usize, column: usize, ignore: Option<GateId>) -> WireState {
        let mut state = self.initial_wire_state(wire);
        let mut latest: Option<(usize, u8)> = None;
        for (event_column, _, event) in self.lifetime_events_ignoring(wire, ignore) {
            let (start, rank, next) = match event {
                LifetimeEvent::Classical => (event_column + 1, 0, WireState::Classical),
                LifetimeEvent::End => (event_column + 1, 0, WireState::Inactive),
                LifetimeEvent::Reset => (event_column, 1, WireState::Quantum),
            };
            if start <= column && latest.is_none_or(|best| (start, rank) >= best) {
                latest = Some((start, rank));
                state = next;
            }
        }
        state
    }

    /// Whether `wire` is classical in `column`, from its label or an earlier meter.
    pub fn is_classical_at(&self, wire: usize, column: usize) -> bool {
        self.wire_state(wire, column) == WireState::Classical
    }

    /// Every wire-lifetime rule currently broken: a gate on a classical or
    /// ended wire, a Reset on a classical wire, a routed result whose
    /// destination is not classical.
    fn violations(&self) -> Vec<Violation> {
        let mut found = Vec::new();
        for gate in &self.gates {
            let reset = *gate.operation() == GateType::Reset;
            let own = reset.then_some(gate.id());
            for wire in gate.wires() {
                match self.wire_state_ignoring(wire, gate.column(), own) {
                    WireState::Quantum => {}
                    WireState::Inactive if reset => {}
                    WireState::Classical if reset => found.push(Violation::ResetOnClassical(gate.id())),
                    WireState::Classical => found.push(Violation::GateOnClassical(gate.id())),
                    WireState::Inactive => found.push(Violation::GateOnInactive(gate.id())),
                }
            }
            if let Some(wire) = gate.result_wire() {
                if self.wire_state(wire, gate.column()) != WireState::Classical {
                    found.push(Violation::RouteNotClassical(gate.id()));
                }
            }
        }
        found
    }

    /// The first gate on a classical or ended wire, or with a route to a wire
    /// that is not classical. For importers, which place gates in bulk.
    pub(crate) fn first_broken_wire_rule(&self) -> Option<GateId> {
        self.violations().first().map(|violation| match *violation {
            Violation::GateOnClassical(id)
            | Violation::GateOnInactive(id)
            | Violation::ResetOnClassical(id)
            | Violation::RouteNotClassical(id) => id,
        })
    }

    /// A rule `edited` breaks that this document does not.
    fn new_violation(&self, edited: &CircuitDocument) -> Option<Violation> {
        let before = self.violations();
        edited.violations().into_iter().find(|violation| !before.contains(violation))
    }

    /// Why moving gate `id` to `operands` would leave a later gate, Reset or routed
    /// result on the wrong kind of wire, if it would.
    pub(crate) fn move_blocker(&self, id: GateId, operands: &[usize]) -> Option<&'static str> {
        let mut moved = self.clone();
        moved.gate_mut(id)?.operands = operands.to_vec();
        self.new_violation(&moved).map(Violation::reason)
    }

    /// Checks a finished document, as loaded from a project file, for a gate on an
    /// ended wire or a Reset on a classical one. Gates on a classical wire are
    /// tolerated: files from before wire lifetimes may hold gates after a
    /// classical-output meter, and the editor re-saves them unchanged.
    pub(crate) fn check_lifetimes(&self) -> Result<(), PlacementError> {
        let broken = self.violations().into_iter()
            .find(|violation| matches!(violation, Violation::GateOnInactive(_) | Violation::ResetOnClassical(_)));
        broken.map_or(Ok(()), |violation| Err(violation.error()))
    }

    pub(crate) fn set_wire_label(&mut self, wire: usize, label: WireLabel) -> bool {
        // A wire under a left-hand brace has no label of its own.
        if !label.text.is_empty() && self.span_label_at(LabelSide::Left, wire).is_some() { return false; }
        let Some(current) = self.wire_labels.get_mut(wire) else { return false };
        *current = label; true
    }

    pub(crate) fn load_wire_labels(&mut self, labels: Vec<WireLabel>) -> bool {
        if labels.len() != self.rows { return false; } self.wire_labels = labels; true
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    /// Size the grid from its content: `DEFAULT_COLUMNS`, or the last used
    /// column (or line boundary) plus `MIN_FREE_COLUMNS` when that is more, limited by
    /// `MAX_CELLS`. Grows and shrinks. Returns whether the width changed.
    pub fn fit_columns(&mut self) -> bool {
        let used = self.used_columns();
        let wanted = (used + Self::MIN_FREE_COLUMNS)
            .max(Self::DEFAULT_COLUMNS)
            .min(Self::MAX_CELLS / self.rows.max(1))
            .max(used)
            .max(1);
        let changed = wanted != self.columns;
        self.columns = wanted;
        changed
    }

    pub fn set_rows(&mut self, rows: usize) -> bool {
        if rows > Self::MAX_ROWS
            || !Self::supports_grid(rows, self.columns)
            || self.gates.iter().any(|gate| *self.gate_span(gate).end() >= rows)
        {
            return false;
        }
        if rows < self.rows && self.removes_a_label(rows) { return false; }
        if rows < self.rows && self.barrier_below(rows) { return false; }
        self.wire_labels.resize_with(rows, WireLabel::default);
        self.resize_barriers(self.rows, rows);
        self.rows = rows;
        self.fit_span_labels();
        true
    }

    /// Checks that `operation` could occupy `operands` in `column`, ignoring
    /// the gate `ignore` (the gate being edited, if any).
    fn validate(
        &self,
        operation: &GateType,
        column: usize,
        operands: &[usize],
        control_count: usize,
        ignore: Option<GateId>,
    ) -> Result<(), PlacementError> {
        if *operation == GateType::CNOT {
            if !(1..operands.len()).contains(&control_count) {
                return Err(PlacementError::MissingCnotRole);
            }
        } else if control_count != 0 || !operation.accepts_operand_count(operands.len()) {
            return Err(PlacementError::WrongOperandCount);
        }
        if column >= self.columns || operands.iter().any(|&row| row >= self.rows) {
            return Err(PlacementError::OutsideGrid);
        }
        let mut wires = HashSet::with_capacity(operands.len());
        if operands.iter().any(|&wire| !wires.insert(wire)) {
            return Err(PlacementError::RepeatedOperand);
        }
        if !self.lenient {
            let reset = *operation == GateType::Reset;
            for &wire in operands {
                match self.wire_state_ignoring(wire, column, ignore) {
                    WireState::Quantum => {}
                    // A Reset restarts an ended wire; a classical wire cannot be reset.
                    WireState::Inactive if reset => {}
                    WireState::Classical => return Err(PlacementError::ClassicalWire),
                    WireState::Inactive => return Err(PlacementError::InactiveWire),
                }
            }
        }
        let top = *operands.iter().min().unwrap();
        let bottom = *operands.iter().max().unwrap();
        self.check_span(column, top..=bottom, ignore)?;
        Ok(())
    }

    /// The classical control wire for a gate with a measurement condition.
    pub fn condition_wire(&self, gate: &Gate) -> Option<usize> {
        self.gate(gate.condition_source()?)?.result_wire()
    }

    /// All occupied cells, including any classical connector.
    pub fn gate_span(&self, gate: &Gate) -> RangeInclusive<usize> {
        let span = gate.span();
        match self.condition_wire(gate) {
            Some(wire) => (*span.start()).min(wire)..=(*span.end()).max(wire),
            None => span,
        }
    }

    fn check_span(
        &self,
        column: usize,
        span: RangeInclusive<usize>,
        ignore: Option<GateId>,
    ) -> Result<(), PlacementError> {
        let overlaps = self.gates.iter()
            .filter(|gate| gate.column() == column && Some(gate.id()) != ignore)
            .any(|gate| {
                let occupied = self.gate_span(gate);
                occupied.start() <= span.end() && span.start() <= occupied.end()
            });
        if overlaps { Err(PlacementError::Occupied) } else { Ok(()) }
    }

    pub fn place(
        &mut self,
        operation: GateType,
        column: usize,
        operands: Vec<usize>,
        label: &str,
    ) -> Result<GateId, PlacementError> {
        // The default placement path creates an ordinary two-wire CNOT.
        let is_cnot = operation == GateType::CNOT;
        if is_cnot && operands.len() != 2 {
            return Err(PlacementError::WrongOperandCount);
        }
        let control_count = usize::from(is_cnot);
        self.place_gate(operation, column, operands, control_count, label)
    }

    pub(crate) fn place_cnot(
        &mut self,
        column: usize,
        operands: Vec<usize>,
        control_count: usize,
        label: &str,
    ) -> Result<GateId, PlacementError> {
        self.place_gate(GateType::CNOT, column, operands, control_count, label)
    }

    pub(super) fn place_gate(
        &mut self,
        operation: GateType,
        column: usize,
        operands: Vec<usize>,
        control_count: usize,
        label: &str,
    ) -> Result<GateId, PlacementError> {
        // All validation, including occupancy, happens before an ID is allocated
        // so rejected placements do not consume IDs.
        self.validate(&operation, column, &operands, control_count, None)?;

        let mut gate = Gate {
            id: GateId::next(),
            column,
            operands,
            control_count,
            label: label.into(),
            operation,
            render_latex: false,
            swap_style: SwapStyle::default(),
            connection_style: ConnectionStyle::default(),
            meter_output: MeterOutput::Quantum,
            result_wire: None,
            result_style: ResultStyle::default(),
            condition_source: None,
            connector_label: String::new(),
            controls: Vec::new(),
            open_controls: Vec::new(),
            condition_open: false,
        };
        // A new measurement starts with its classical output on, unless that
        // would strand a later gate on its wire: then it is placed with its
        // output off instead, so placement always works.
        if gate.operation == GateType::Measurement {
            gate.meter_output = MeterOutput::Classical;
            if !self.lenient && self.new_violation(&self.with_gate(&gate)).is_some() {
                gate.meter_output = MeterOutput::Quantum;
            }
        }
        if !self.lenient {
            if let Some(violation) = self.new_violation(&self.with_gate(&gate)) {
                return Err(violation.error());
            }
        }
        let id = gate.id();
        self.gates.push(gate);
        Ok(id)
    }

    /// A copy of this document with `gate` added, for checking an edit.
    fn with_gate(&self, gate: &Gate) -> CircuitDocument {
        let mut after = self.clone();
        after.gates.push(gate.clone());
        after
    }

    pub(crate) fn set_gate_latex(&mut self, id: GateId, render_latex: bool) {
        if let Some(gate) = self.gate_mut(id) {
            gate.render_latex = render_latex;
        }
    }

    /// Why SWAP `id` cannot be drawn in `style`, if it cannot.
    pub(crate) fn swap_style_blocker(&self, id: GateId, style: SwapStyle) -> Option<PlacementError> {
        let gate = self.gate(id).filter(|gate| *gate.operation() == GateType::Swap)?;
        gate.added_controls().iter()
            .find_map(|&wire| Self::control_obstruction(gate.operation(), gate.operands(), style, wire))
            .or_else(|| Self::condition_obstruction(gate.operation(), gate.operands(), style, self.condition_wire(gate)?))
    }

    /// Set a SWAP's display style. Ignored for other gates, and when the style
    /// could not show the gate's condition.
    pub(crate) fn set_swap_style(&mut self, id: GateId, style: SwapStyle) {
        if self.swap_style_blocker(id, style).is_some() {
            return;
        }
        if let Some(gate) = self.gate_mut(id).filter(|gate| *gate.operation() == GateType::Swap) {
            gate.swap_style = style;
        }
    }

    pub(crate) fn set_connection_style(&mut self, id: GateId, style: ConnectionStyle) {
        if let Some(gate) = self.gate_mut(id).filter(|gate| gate.operation().has_connection_style()) {
            gate.connection_style = style;
        }
    }

    /// Set a measurement's result connector style. Ignored for other gates.
    pub(crate) fn set_result_style(&mut self, id: GateId, style: ResultStyle) {
        if let Some(gate) = self.gate_mut(id).filter(|gate| *gate.operation() == GateType::Measurement) {
            gate.result_style = style;
        }
    }

    pub(crate) fn set_connector_label(&mut self, id: GateId, label: &str) {
        if let Some(gate) = self.gate_mut(id).filter(|gate| gate.has_connector()) {
            gate.connector_label = label.replace(['\r', '\n', '\u{0085}', '\u{2028}', '\u{2029}'], " ").trim().to_string();
        }
    }

    /// Unchecked: the loader uses it. Editing goes through `meter_output_blocker` first.
    pub(crate) fn set_meter_output(&mut self, id: GateId, output: MeterOutput) {
        if let Some(gate) = self.gate_mut(id).filter(|gate| *gate.operation() == GateType::Measurement) { gate.meter_output = output; }
    }

    /// Unchecked shorthand for Classical (true) or Quantum (false).
    pub(crate) fn set_classical_output(&mut self, id: GateId, enabled: bool) {
        self.set_meter_output(id, if enabled { MeterOutput::Classical } else { MeterOutput::Quantum });
    }

    /// Why measurement `id` cannot switch its output to `output`, if it cannot:
    /// a later gate, Reset or routed result would be left on the wrong kind of wire.
    pub(crate) fn meter_output_blocker(&self, id: GateId, output: MeterOutput) -> Option<&'static str> {
        self.gate(id).filter(|gate| *gate.operation() == GateType::Measurement)?;
        let mut after = self.clone();
        after.set_meter_output(id, output);
        self.new_violation(&after).map(Violation::reason)
    }

    /// Why removing gate `id` would leave a later gate, Reset or routed result
    /// on the wrong kind of wire, or a condition without its source, if it would.
    pub(crate) fn removal_blocker(&self, id: GateId) -> Option<&'static str> {
        if self.has_condition_dependents(id) {
            return Some("Clear the dependent gate's measurement condition first.");
        }
        let mut after = self.clone();
        after.gates.retain(|gate| gate.id() != id);
        self.new_violation(&after).map(Violation::reason)
    }

    pub(crate) fn set_wire_classical(&mut self, wire: usize, classical: bool) -> bool {
        let Some(label) = self.wire_labels.get_mut(wire) else { return false };
        label.classical = classical; true
    }

    /// Why `wire` cannot be switched to `enabled` (classical or not), if it cannot.
    pub(crate) fn wire_classical_blocker(&self, wire: usize, enabled: bool) -> Option<&'static str> {
        if enabled && self.gates.iter().any(|gate| gate.wires().any(|used| used == wire)) {
            return Some("Remove the gates on this wire first.");
        }
        // Only a routed result that loses its classical state counts; a meter's
        // classical output on this wire keeps it classical regardless of the label.
        let mut without_label = self.clone();
        without_label.set_wire_classical(wire, false);
        if !enabled && self.gates.iter().any(|gate| {
            gate.result_wire() == Some(wire) && !without_label.is_classical_at(wire, gate.column())
        }) {
            return Some("A measurement sends its result to this wire.");
        }
        None
    }

    /// Validate routing a measurement's result to `wire` without changing it.
    pub(crate) fn check_result_wire(&self, id: GateId, wire: Option<usize>) -> Result<(), PlacementError> {
        let gate = self.gate(id).ok_or(PlacementError::UnknownGate)?;
        if *gate.operation() != GateType::Measurement {
            return Err(PlacementError::WrongOperandCount);
        }
        if gate.result_wire() != wire && self.has_condition_dependents(id) {
            return Err(PlacementError::UsedMeasurementResult);
        }
        let Some(wire) = wire else { return Ok(()) };
        if wire >= self.rows {
            return Err(PlacementError::OutsideGrid);
        }
        if gate.operands.contains(&wire) {
            return Err(PlacementError::RepeatedOperand);
        }
        if !self.is_classical_at(wire, gate.column()) {
            return Err(PlacementError::NotClassicalWire);
        }
        let top = (*gate.operands.iter().min().unwrap()).min(wire);
        let bottom = (*gate.operands.iter().max().unwrap()).max(wire);
        self.check_span(gate.column(), top..=bottom, Some(id))
    }

    /// Route a measurement's result to `wire`, or clear the routing with
    /// `None`. The destination must be inside the grid, differ from the
    /// measured wire, and leave room for the new span. A rejected change
    /// leaves the gate unchanged. Clearing also resets the connector style to
    /// the default and removes the connector label.
    pub(crate) fn set_result_wire(&mut self, id: GateId, wire: Option<usize>) -> Result<(), PlacementError> {
        self.check_result_wire(id, wire)?;
        let gate = self.gate_mut(id).unwrap();
        gate.result_wire = wire;
        if wire.is_none() {
            gate.result_style = ResultStyle::default();
            gate.connector_label.clear();
        }
        Ok(())
    }

    /// Eligible sources as `(source, result_wire, measured_wire, column)`.
    pub fn condition_source_candidates(&self, target: GateId) -> Vec<(GateId, usize, usize, usize)> {
        let Some(target) = self.gate(target) else { return Vec::new() };
        let mut candidates: Vec<_> = self.gates.iter()
            .filter(|source| source.result_wire().is_some() && self.check_condition_source(source, target).is_ok())
            .map(|source| (source.id(), source.result_wire().unwrap(), source.operands()[0], source.column()))
            .collect();
        candidates.sort_by_key(|&(_, _, wire, column)| (column, wire));
        candidates
    }

    fn has_condition_dependents(&self, id: GateId) -> bool {
        self.gates.iter().any(|gate| gate.condition_source() == Some(id))
    }

    /// Classical wires of earlier routed measurements that `target` cannot be
    /// conditioned on because it has nowhere to draw the condition, with why.
    pub fn obstructed_condition_wires(&self, target: GateId) -> Vec<(usize, PlacementError)> {
        let Some(target) = self.gate(target) else { return Vec::new() };
        let mut wires: Vec<(usize, PlacementError)> = self.gates.iter()
            .filter_map(|source| match self.check_condition_source(source, target) {
                Err(error @ (PlacementError::CoveredConditionWire | PlacementError::CrossingSwapCondition)) => {
                    Some((source.result_wire()?, error))
                }
                _ => None,
            })
            .collect();
        wires.sort_by_key(|&(wire, _)| wire);
        wires.dedup_by_key(|&mut (wire, _)| wire);
        wires
    }

    /// Why a gate on `operands` cannot show a condition on classical wire
    /// `wire`, if it cannot. A wire between the gate's own wires needs the line
    /// that joins them for the condition's dot to sit on.
    fn condition_obstruction(operation: &GateType, operands: &[usize], swap_style: SwapStyle, wire: usize) -> Option<PlacementError> {
        let top = *operands.iter().min()?;
        let bottom = *operands.iter().max()?;
        if !(top..=bottom).contains(&wire) || operands.contains(&wire) {
            return None;
        }
        match operation {
            GateType::CNOT | GateType::CZ | GateType::ControlledPhase => None,
            GateType::Swap => (swap_style == SwapStyle::Crossing).then_some(PlacementError::CrossingSwapCondition),
            _ => Some(PlacementError::CoveredConditionWire),
        }
    }

    fn check_condition_source(&self, source: &Gate, target: &Gate) -> Result<(), PlacementError> {
        if !target.operation().can_be_conditioned()
            || *source.operation() != GateType::Measurement
            || source.column() >= target.column()
        {
            return Err(PlacementError::InvalidConditionSource);
        }
        let wire = source.result_wire().ok_or(PlacementError::InvalidConditionSource)?;
        for operand in target.wires() {
            match self.wire_state(operand, target.column()) {
                WireState::Quantum => {}
                WireState::Classical => return Err(PlacementError::ClassicalWire),
                WireState::Inactive => return Err(PlacementError::InactiveWire),
            }
        }
        if let Some(error) = Self::condition_obstruction(target.operation(), target.operands(), target.swap_style(), wire) {
            return Err(error);
        }
        if target.added_controls().contains(&wire) {
            return Err(PlacementError::Occupied);
        }
        let span = target.span();
        self.check_span(target.column(), wire.min(*span.start())..=wire.max(*span.end()), Some(target.id()))
    }

    pub fn set_condition_source(&mut self, target: GateId, source: Option<GateId>) -> Result<(), PlacementError> {
        if let Some(source) = source {
            let source_gate = self.gate(source).ok_or(PlacementError::InvalidConditionSource)?;
            let target_gate = self.gate(target).ok_or(PlacementError::UnknownGate)?;
            self.check_condition_source(source_gate, target_gate)?;
        }
        let target = self.gate_mut(target).ok_or(PlacementError::UnknownGate)?;
        target.condition_source = source;
        if source.is_none() {
            target.condition_open = false;
        }
        if source.is_none() && *target.operation() != GateType::Measurement {
            target.connector_label.clear();
        }
        Ok(())
    }

    /// Replace a gate's ordered operands in place, keeping its ID, column and
    /// operation. The new span may overlap only the gate itself. A rejected
    /// change leaves the gate unchanged.
    pub fn set_operands(
        &mut self,
        id: GateId,
        operands: Vec<usize>,
        control_count: usize,
    ) -> Result<(), PlacementError> {
        self.check_operands(id, &operands, control_count)?;
        let gate = self.gate_mut(id).unwrap();
        gate.open_controls = gate.open_controls_after(&operands, control_count);
        gate.operands = operands;
        gate.control_count = control_count;
        Ok(())
    }

    /// Why a gate on `operands` cannot have an added control on `wire`, if it
    /// cannot. A wire between the gate's own wires needs the line that joins them.
    fn control_obstruction(operation: &GateType, operands: &[usize], swap_style: SwapStyle, wire: usize) -> Option<PlacementError> {
        if operands.contains(&wire) {
            return Some(PlacementError::ControlOnOperand);
        }
        let between = (*operands.iter().min()?..=*operands.iter().max()?).contains(&wire);
        match operation {
            _ if !between => None,
            GateType::CZ | GateType::ControlledPhase => None,
            GateType::Swap => (swap_style == SwapStyle::Crossing).then_some(PlacementError::CrossingSwapControl),
            _ => Some(PlacementError::CoveredControlWire),
        }
    }

    /// Whether `gate`, moved to `operands`, can have `controls`: each on its own
    /// quantum wire, drawable, and with room for the whole span.
    fn check_controls_on(&self, gate: &Gate, operands: &[usize], controls: &[usize]) -> Result<(), PlacementError> {
        if controls.is_empty() {
            return Ok(());
        }
        if !gate.operation().can_take_controls() {
            return Err(PlacementError::WrongOperandCount);
        }
        let mut seen = HashSet::with_capacity(controls.len());
        for &wire in controls {
            if wire >= self.rows {
                return Err(PlacementError::OutsideGrid);
            }
            if !seen.insert(wire) {
                return Err(PlacementError::RepeatedOperand);
            }
            if let Some(error) = Self::control_obstruction(gate.operation(), operands, gate.swap_style(), wire) {
                return Err(error);
            }
            match self.wire_state(wire, gate.column()) {
                WireState::Quantum => {}
                WireState::Classical => return Err(PlacementError::ClassicalWire),
                WireState::Inactive => return Err(PlacementError::InactiveWire),
            }
        }
        let wires = || operands.iter().chain(controls).copied().chain(self.condition_wire(gate));
        let top = wires().min().ok_or(PlacementError::WrongOperandCount)?;
        let bottom = wires().max().ok_or(PlacementError::WrongOperandCount)?;
        if self.condition_wire(gate).is_some_and(|wire| controls.contains(&wire)) {
            return Err(PlacementError::Occupied);
        }
        self.check_span(gate.column(), top..=bottom, Some(gate.id()))
    }

    /// Validate a change of a gate's added controls without making it.
    pub(crate) fn check_controls(&self, id: GateId, controls: &[usize]) -> Result<(), PlacementError> {
        let gate = self.gate(id).ok_or(PlacementError::UnknownGate)?;
        self.check_controls_on(gate, gate.operands(), controls)
    }

    /// Replace a gate's added controls. A control that stays on its wire keeps
    /// its open state, and so does a single one moved to another wire. A
    /// rejected change leaves the gate unchanged.
    pub(crate) fn set_controls(&mut self, id: GateId, mut controls: Vec<usize>) -> Result<(), PlacementError> {
        self.check_controls(id, &controls)?;
        controls.sort_unstable();
        let gate = self.gate_mut(id).unwrap();
        let removed: Vec<usize> = gate.controls.iter().copied().filter(|wire| !controls.contains(wire)).collect();
        let added: Vec<usize> = controls.iter().copied().filter(|wire| !gate.controls.contains(wire)).collect();
        for &wire in &removed {
            if let Ok(position) = gate.open_controls.binary_search(&wire) {
                gate.open_controls.remove(position);
                if let ([_], [to]) = (removed.as_slice(), added.as_slice()) {
                    gate.open_controls.push(*to);
                    gate.open_controls.sort_unstable();
                }
            }
        }
        gate.controls = controls;
        Ok(())
    }

    /// Make the control of gate `id` on `wire` open or filled. Returns false
    /// and changes nothing when there is no control there or it already is.
    pub(crate) fn set_control_open(&mut self, id: GateId, wire: usize, open: bool) -> bool {
        let Some(gate) = self.gate_mut(id) else { return false };
        if !gate.control_wires().contains(&wire) || gate.is_open(wire) == open {
            return false;
        }
        if open {
            gate.open_controls.push(wire);
            gate.open_controls.sort_unstable();
        } else {
            gate.open_controls.retain(|&other| other != wire);
        }
        true
    }

    /// Make the classical condition of gate `id` open or filled. Returns false
    /// and changes nothing when the gate has no condition or it already is.
    pub(crate) fn set_condition_open(&mut self, id: GateId, open: bool) -> bool {
        let Some(gate) = self.gate_mut(id) else { return false };
        if gate.condition_source.is_none() || gate.condition_open == open {
            return false;
        }
        gate.condition_open = open;
        true
    }

    /// Validate an operand change without modifying the gate.
    pub fn check_operands(
        &self,
        id: GateId,
        operands: &[usize],
        control_count: usize,
    ) -> Result<(), PlacementError> {
        let gate = self.gate(id).ok_or(PlacementError::UnknownGate)?;
        self.validate(gate.operation(), gate.column, operands, control_count, Some(id))?;
        self.check_controls_on(gate, operands, gate.added_controls())?;
        // Moving a gate may leave later gates, Resets or routed results on the wrong kind of wire.
        let mut moved = self.clone();
        moved.gate_mut(id).unwrap().operands = operands.to_vec();
        if let Some(violation) = self.new_violation(&moved) {
            return Err(violation.error());
        }
        if let Some(wire) = gate.result_wire().or_else(|| self.condition_wire(gate)) {
            let top = operands.iter().copied().min().unwrap().min(wire);
            let bottom = operands.iter().copied().max().unwrap().max(wire);
            if operands.contains(&wire) {
                return Err(PlacementError::Occupied);
            }
            if gate.condition_source().is_some() {
                if let Some(error) = Self::condition_obstruction(gate.operation(), operands, gate.swap_style(), wire) {
                    return Err(error);
                }
            }
            let top = gate.added_controls().iter().copied().fold(top, usize::min);
            let bottom = gate.added_controls().iter().copied().fold(bottom, usize::max);
            self.check_span(gate.column(), top..=bottom, Some(id))?;
        }
        Ok(())
    }

    /// Target wire for a CNOT whose control is `cell`: the wire directly below
    /// if it exists and is free, otherwise the wire directly above if it exists
    /// and is free. A span must contain no other gate, so these are the only
    /// candidates. `None` also when the control cell itself is occupied.
    pub fn cnot_target(&self, cell: Coordinate) -> Option<usize> {
        self.adjacent_partner(&GateType::CNOT, cell, 1)
    }

    /// Second wire for a two-wire gate (SWAP, CZ, controlled phase) whose
    /// marked wire is `cell`: the nearest legal wire, preferring the one below.
    pub fn pair_partner(&self, operation: &GateType, cell: Coordinate) -> Option<usize> {
        debug_assert!(operation.is_wire_pair());
        self.adjacent_partner(operation, cell, 0)
    }

    pub fn block_partner(&self, cell: Coordinate) -> Option<usize> {
        self.adjacent_partner(&GateType::MultiQubit, cell, 0)
    }

    fn adjacent_partner(&self, operation: &GateType, cell: Coordinate, control_count: usize) -> Option<usize> {
        let below = cell.row.checked_add(1);
        let above = cell.row.checked_sub(1);
        [below, above].into_iter().flatten().find(|&partner| {
            self.validate(operation, cell.column, &[cell.row, partner], control_count, None)
                .is_ok()
        })
    }

    pub fn gate_at(&self, cell: Coordinate) -> Option<&Gate> {
        self.gates
            .iter()
            .find(|gate| gate.column == cell.column && self.gate_span(gate).contains(&cell.row))
    }

    /// Every occupied cell (row, column) mapped to the gate covering it, built in one pass.
    /// Equivalent to calling `gate_at` for each cell.
    pub fn cell_map(&self) -> std::collections::HashMap<(usize, usize), &Gate> {
        let mut map = std::collections::HashMap::new();
        for gate in &self.gates {
            for row in self.gate_span(gate) {
                map.entry((row, gate.column)).or_insert(gate);
            }
        }
        map
    }

    pub fn gates(&self) -> impl Iterator<Item = &Gate> {
        self.gates.iter()
    }

    pub fn gate(&self, id: GateId) -> Option<&Gate> {
        self.gates.iter().find(|gate| gate.id() == id)
    }

    pub(super) fn gate_mut(&mut self, id: GateId) -> Option<&mut Gate> {
        self.gates.iter_mut().find(|gate| gate.id() == id)
    }

    /// Widen the grid to at least `columns` so a block can be placed past the
    /// right edge; `fit_columns` trims the surplus afterwards. `false` (and no
    /// change) when the grid would exceed `MAX_CELLS`.
    pub(crate) fn grow_columns(&mut self, columns: usize) -> bool {
        if columns <= self.columns {
            return true;
        }
        if !Self::supports_grid(self.rows, columns) {
            return false;
        }
        self.columns = columns;
        true
    }

    /// Why `edited` breaks a wire-lifetime rule this document does not, if it does.
    pub(super) fn lifetime_blocker(&self, edited: &CircuitDocument) -> Option<&'static str> {
        self.new_violation(edited).map(Violation::reason)
    }

    /// Remove several gates as one edit. Refused, with the document unchanged,
    /// when a gate left behind depends on a removed measurement's result or the
    /// removal would strand a later gate, Reset or routed result.
    pub(super) fn remove_many(&mut self, ids: &[GateId]) -> Result<usize, &'static str> {
        if self.gates.iter().any(|gate| {
            !ids.contains(&gate.id()) && gate.condition_source().is_some_and(|source| ids.contains(&source))
        }) {
            return Err("Clear the dependent gate's measurement condition first.");
        }
        let mut after = self.clone();
        after.gates.retain(|gate| !ids.contains(&gate.id()));
        after.lines.retain(|line| !ids.contains(&line.id()));
        if let Some(reason) = self.lifetime_blocker(&after) {
            return Err(reason);
        }
        let before = self.gates.len() + self.lines.len();
        self.gates = after.gates;
        self.lines = after.lines;
        Ok(before - self.gates.len() - self.lines.len())
    }

    pub fn remove(&mut self, id: GateId) -> Option<Gate> {
        if self.removal_blocker(id).is_some() { return None; }
        let index = self.gates.iter().position(|gate| gate.id() == id)?;
        Some(self.gates.remove(index))
    }
}

impl Default for CircuitDocument {
    fn default() -> Self {
        Self::new(3, Self::DEFAULT_COLUMNS).expect("default circuit dimensions are positive")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::{lock_ids, raw};

    #[test]
    fn feedback_reserves_the_span_and_protects_the_live_result() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(7, 6).unwrap();
        doc.set_wire_classical(0, true);
        doc.set_wire_classical(6, true);
        let older = doc.place(GateType::Measurement, 0, vec![2], "").unwrap();
        doc.set_classical_output(older, false);
        let source = doc.place(GateType::Measurement, 1, vec![1], "").unwrap();
        let another = doc.place(GateType::Measurement, 2, vec![4], "").unwrap();
        doc.set_classical_output(another, false);
        let target = doc.place(GateType::SingleQubit, 3, vec![3], "X").unwrap();
        let neighbor = doc.place(GateType::SingleQubit, 3, vec![5], "H").unwrap();
        let after = doc.place(GateType::Measurement, 4, vec![3], "").unwrap();
        doc.set_result_wire(older, Some(0)).unwrap();
        doc.set_result_wire(source, Some(0)).unwrap();
        doc.set_result_wire(after, Some(0)).unwrap();
        assert_eq!(doc.condition_source_candidates(target), [(older, 0, 2, 0), (source, 0, 1, 1)]);
        for invalid in [target, neighbor, after] {
            assert_eq!(doc.set_condition_source(target, Some(invalid)), Err(PlacementError::InvalidConditionSource));
        }

        doc.set_condition_source(target, Some(older)).unwrap();
        assert_eq!(doc.gate(target).unwrap().condition_source(), Some(older));
        doc.set_condition_source(target, Some(source)).unwrap();
        assert_eq!(doc.gate_span(doc.gate(target).unwrap()), 0..=3);
        assert_eq!(doc.gate_at(Coordinate { row: 2, column: 3 }).unwrap().id(), target);
        assert_eq!(doc.place(GateType::SingleQubit, 3, vec![2], "H"), Err(PlacementError::Occupied));
        assert_eq!(doc.set_operands(neighbor, vec![2], 0), Err(PlacementError::Occupied));
        assert_eq!(doc.set_operands(target, vec![3, 4], 0), Err(PlacementError::WrongOperandCount));
        assert_eq!(doc.set_result_wire(source, None), Err(PlacementError::UsedMeasurementResult));
        assert_eq!(doc.set_result_wire(source, Some(6)), Err(PlacementError::UsedMeasurementResult));
        assert!(doc.check_result_wire(another, Some(0)).is_ok());
        doc.set_result_wire(another, Some(0)).unwrap();
        assert_eq!(doc.gate(target).unwrap().condition_source(), Some(source));
        let later_target = doc.place(GateType::SingleQubit, 5, vec![4], "Z").unwrap();
        doc.set_condition_source(later_target, Some(older)).unwrap();
        assert_eq!(doc.condition_wire(doc.gate(later_target).unwrap()), Some(0));
        let before = doc.clone();
        assert!(doc.removal_blocker(source).unwrap().contains("condition"));
        assert!(doc.remove(source).is_none());
        assert_eq!(doc, before);

        doc.set_operands(target, vec![4], 0).unwrap();
        doc.set_operands(neighbor, vec![5], 0).unwrap();
        doc.set_condition_source(target, None).unwrap();
        doc.set_result_wire(source, Some(6)).unwrap();
        doc.remove(source).unwrap();
        doc.place(GateType::SingleQubit, 3, vec![2], "H").unwrap();
    }

    #[test]
    fn feedback_and_operand_changes_cannot_extend_through_another_gate() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(6, 3).unwrap();
        doc.set_wire_classical(0, true);
        let source = doc.place(GateType::Measurement, 0, vec![1], "").unwrap();
        doc.set_result_wire(source, Some(0)).unwrap();
        let target = doc.place(GateType::SingleQubit, 2, vec![4], "X").unwrap();
        let blocker = doc.place(GateType::SingleQubit, 2, vec![3], "H").unwrap();
        assert!(doc.condition_source_candidates(target).is_empty());
        assert_eq!(doc.set_condition_source(target, Some(source)), Err(PlacementError::Occupied));
        doc.set_operands(target, vec![2], 0).unwrap();
        doc.set_condition_source(target, Some(source)).unwrap();
        let before = doc.clone();
        assert_eq!(doc.set_operands(target, vec![4], 0), Err(PlacementError::Occupied));
        assert_eq!(doc, before);
        doc.remove(blocker).unwrap();
        doc.set_operands(target, vec![4], 0).unwrap();
        assert_eq!(doc.gate_span(doc.gate(target).unwrap()), 0..=4);
    }

    #[test]
    fn name_is_trimmed_single_line_and_reports_changes() {
        let mut doc = CircuitDocument::default();
        assert_eq!(doc.name(), "");
        assert!(!doc.set_name("   "));
        assert!(doc.set_name("  Bell pair \n"));
        assert_eq!(doc.name(), "Bell pair");
        assert!(!doc.set_name("Bell pair"));
        assert!(doc.set_name("a\r\nb"));
        assert_eq!(doc.name(), "a  b");
        assert!(doc.set_name(""));
        assert_eq!(doc.name(), "");
        // Tabs and other control characters read as spaces; long names are cut.
        assert!(doc.set_name("a\tb\u{7}c"));
        assert_eq!(doc.name(), "a b c");
        assert!(doc.set_name(&"x".repeat(MAX_NAME_CHARS + 50)));
        assert_eq!(doc.name().chars().count(), MAX_NAME_CHARS);
        assert!(!doc.set_name(&"x".repeat(MAX_NAME_CHARS)));
    }

    #[test]
    fn text_font_defaults_to_the_bundled_serif_and_trims_changes() {
        let mut doc = CircuitDocument::new(2, 2).unwrap();
        assert_eq!(doc.text_font(), crate::fonts::DEFAULT_FAMILY);
        let before = doc.clone();
        assert!(!doc.set_text_font("   "));
        assert!(!doc.set_text_font(""));
        assert!(!doc.set_text_font(&format!("  {}  ", crate::fonts::DEFAULT_FAMILY)));
        assert_eq!(doc, before);
        assert!(doc.set_text_font("  Arial  "));
        assert_eq!(doc.text_font(), "Arial");
    }

    #[test]
    fn math_font_defaults_to_new_computer_modern_math_and_trims_changes() {
        let mut doc = CircuitDocument::new(2, 2).unwrap();
        assert_eq!(doc.math_font(), crate::fonts::DEFAULT_MATH_FAMILY);
        let before = doc.clone();
        assert!(!doc.set_math_font("   "));
        assert!(!doc.set_math_font(""));
        assert!(!doc.set_math_font(&format!("  {}  ", crate::fonts::DEFAULT_MATH_FAMILY)));
        assert_eq!(doc, before);
        assert!(doc.set_math_font("  STIX Two Math  "));
        assert_eq!(doc.math_font(), "STIX Two Math");
        assert_eq!(doc.text_font(), crate::fonts::DEFAULT_FAMILY, "the text font is independent");
    }

    #[test]
    fn placement_uses_the_given_label() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let h = doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let u = doc.place(GateType::SingleQubit, 0, vec![1], "U").unwrap();
        assert_eq!(doc.gate(h).unwrap().label, "H");
        assert_eq!(doc.gate(u).unwrap().label, "U");
        doc.gate_mut(h).unwrap().label = "X".into();
        assert_eq!(doc.gate(h).unwrap().label, "X");
    }

    #[test]
    fn grid_dimensions_bound_placement() {
        let _guard = lock_ids();
        assert!(CircuitDocument::new(0, 1).is_none());
        assert!(CircuitDocument::new(1, 0).is_none());
        let mut doc = CircuitDocument::new(1, 2).unwrap();
        assert!(doc.place(GateType::SingleQubit, 1, vec![0], "U").is_ok());
        assert_eq!(
            doc.place(GateType::SingleQubit, 2, vec![0], "U"),
            Err(PlacementError::OutsideGrid)
        );
    }

    #[test]
    fn preserves_role_order_identity_and_figure_data() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::CNOT, 1, vec![2, 0], "U").unwrap();
        let gate = doc.gate_mut(id).unwrap();
        assert_eq!(gate.operation, GateType::CNOT);
        assert_eq!(gate.operands, [2, 0]);
        gate.label = "CX".into();
        gate.render_latex = true;
        for row in 0..3 {
            assert_eq!(doc.gate_at(Coordinate { row, column: 1 }).unwrap().id(), id);
        }
        let removed = doc.remove(id).unwrap();
        assert_eq!(removed.label, "CX");
        assert!(removed.render_latex);
        assert!(doc.gate(id).is_none());
        assert!(doc.remove(id).is_none());
        assert_ne!(doc.place(GateType::CNOT, 1, vec![2, 0], "U").unwrap(), id);
    }

    #[test]
    fn rejects_invalid_placements_and_orphaning_resizes_atomically() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::SingleQubit, 0, vec![1], "U").unwrap();
        for (operation, column, wires, error) in [
            (GateType::CNOT, 0, vec![0, 2], PlacementError::Occupied),
            (GateType::SingleQubit, 0, vec![1], PlacementError::Occupied),
            (
                GateType::CNOT,
                1,
                vec![0, 0],
                PlacementError::RepeatedOperand,
            ),
            (
                GateType::CNOT,
                1,
                vec![0],
                PlacementError::WrongOperandCount,
            ),
            (
                GateType::MultiQubit,
                1,
                vec![],
                PlacementError::WrongOperandCount,
            ),
            (GateType::CNOT, 1, vec![0, 3], PlacementError::OutsideGrid),
            (
                GateType::SingleQubit,
                10,
                vec![0],
                PlacementError::OutsideGrid,
            ),
        ] {
            assert_eq!(doc.place(operation, column, wires, "U"), Err(error));
            assert_eq!(doc.gates.len(), 1);
            assert_eq!(doc.gates[0].id(), id);
        }
        assert!(!doc.set_rows(0));
        assert!(!doc.set_rows(1));
        assert_eq!(doc.rows(), 3);
        assert_eq!(doc.gates.len(), 1);
        assert_eq!(doc.gates[0].id(), id);
        assert!(doc.set_rows(2));
        assert!(doc.place(GateType::SingleQubit, 0, vec![0], "U").is_ok());
    }

    #[test]
    fn gate_at_respects_span_and_empty_columns() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::CNOT, 2, vec![0, 1], "U").unwrap();
        assert_eq!(doc.gate_at(Coordinate { row: 1, column: 2 }).unwrap().id(), id);
        // In the gate's column but outside its span.
        assert!(doc.gate_at(Coordinate { row: 2, column: 2 }).is_none());
        // Empty column.
        assert!(doc.gate_at(Coordinate { row: 0, column: 3 }).is_none());
    }

    #[test]
    fn rejected_placement_does_not_consume_an_id() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let first = doc.place(GateType::SingleQubit, 0, vec![0], "U").unwrap();
        assert_eq!(
            doc.place(GateType::SingleQubit, 0, vec![0], "U"),
            Err(PlacementError::Occupied)
        );
        let second = doc.place(GateType::SingleQubit, 1, vec![0], "U").unwrap();
        assert_eq!(raw(second), raw(first) + 1);
    }

    fn cell(row: usize, column: usize) -> Coordinate {
        Coordinate { row, column }
    }

    #[test]
    fn cnot_target_prefers_below_then_above() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        assert_eq!(doc.cnot_target(cell(0, 1)), Some(1));
        assert_eq!(doc.cnot_target(cell(1, 1)), Some(2));
        // Bottom wire: only the wire above exists.
        assert_eq!(doc.cnot_target(cell(2, 1)), Some(1));
        // Wire below occupied: fall back to the wire above.
        doc.place(GateType::SingleQubit, 1, vec![2], "U").unwrap();
        assert_eq!(doc.cnot_target(cell(1, 1)), Some(0));
        // Both neighbours occupied.
        doc.place(GateType::SingleQubit, 1, vec![0], "U").unwrap();
        assert_eq!(doc.cnot_target(cell(1, 1)), None);
        // Other columns are unaffected.
        assert_eq!(doc.cnot_target(cell(1, 2)), Some(2));
        // Occupied control cell.
        assert_eq!(doc.cnot_target(cell(0, 1)), None);
    }

    #[test]
    fn cnot_target_needs_a_second_wire() {
        let _guard = lock_ids();
        let doc = CircuitDocument::new(1, 3).unwrap();
        assert_eq!(doc.cnot_target(cell(0, 0)), None);
    }

    #[test]
    fn swap_partner_prefers_below_then_above_and_needs_a_free_wire() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        assert_eq!(doc.pair_partner(&GateType::Swap, cell(0, 1)), Some(1));
        assert_eq!(doc.pair_partner(&GateType::Swap, cell(1, 1)), Some(2));
        assert_eq!(doc.pair_partner(&GateType::Swap, cell(2, 1)), Some(1));
        doc.place(GateType::SingleQubit, 1, vec![2], "H").unwrap();
        assert_eq!(doc.pair_partner(&GateType::Swap, cell(1, 1)), Some(0));
        doc.place(GateType::SingleQubit, 1, vec![0], "H").unwrap();
        assert_eq!(doc.pair_partner(&GateType::Swap, cell(1, 1)), None);
        assert_eq!(doc.pair_partner(&GateType::Swap, cell(0, 1)), None);
        let single = CircuitDocument::new(1, 1).unwrap();
        assert_eq!(single.pair_partner(&GateType::Swap, cell(0, 0)), None);
    }

    #[test]
    fn block_uses_nearest_free_adjacent_wire_and_reserves_skipped_span_rows() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(5, 2).unwrap();
        doc.place(GateType::SingleQubit, 0, vec![1], "H").unwrap();
        assert_eq!(doc.block_partner(cell(0, 0)), None);
        let id = doc.place(GateType::MultiQubit, 1, vec![0, 2, 4], "U").unwrap();
        assert_eq!(doc.gate_at(cell(1, 1)).unwrap().id(), id);
        assert_eq!(doc.gate_at(cell(3, 1)).unwrap().id(), id);
        assert_eq!(doc.place(GateType::SingleQubit, 1, vec![3], "X"), Err(PlacementError::Occupied));
        assert_eq!(doc.set_operands(id, vec![0], 0), Err(PlacementError::WrongOperandCount));
        assert_eq!(doc.set_operands(id, vec![0, 3, 4], 0), Ok(()));
    }

    #[test]
    fn swap_takes_two_distinct_wires_and_reserves_its_span() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(4, 2).unwrap();
        for operands in [vec![0], vec![0, 1, 2]] {
            assert_eq!(doc.place(GateType::Swap, 0, operands, ""), Err(PlacementError::WrongOperandCount));
        }
        assert_eq!(doc.place(GateType::Swap, 0, vec![1, 1], ""), Err(PlacementError::RepeatedOperand));
        assert_eq!(doc.place(GateType::Swap, 0, vec![1, 4], ""), Err(PlacementError::OutsideGrid));
        let id = doc.place(GateType::Swap, 0, vec![2, 0], "").unwrap();
        assert_eq!(doc.gate(id).unwrap().swap_wires(), [2, 0]);
        for row in 0..=2 {
            assert_eq!(doc.gate_at(cell(row, 0)).unwrap().id(), id);
        }
        assert_eq!(doc.place(GateType::SingleQubit, 0, vec![1], "U"), Err(PlacementError::Occupied));
        assert_eq!(doc.set_operands(id, vec![2, 0, 1], 0), Err(PlacementError::WrongOperandCount));
        assert_eq!(doc.set_operands(id, vec![2, 0], 1), Err(PlacementError::WrongOperandCount));
        assert!(doc.set_operands(id, vec![3, 0], 0).is_ok());
        assert!(!doc.set_rows(3));
    }

    #[test]
    fn cnot_reserves_its_whole_span() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(4, 3).unwrap();
        let id = doc.place(GateType::CNOT, 1, vec![0, 2], "").unwrap();
        for row in 0..=2 {
            assert_eq!(doc.gate_at(cell(row, 1)).unwrap().id(), id);
            assert_eq!(
                doc.place(GateType::SingleQubit, 1, vec![row], "U"),
                Err(PlacementError::Occupied)
            );
        }
        assert!(doc.gate_at(cell(3, 1)).is_none());
        assert_eq!(doc.cnot_target(cell(3, 1)), None);
        assert!(!doc.set_rows(2));
        assert!(doc.set_rows(3));
        assert!(!doc.set_rows(2));
        // Deleting frees the whole span.
        doc.remove(id).unwrap();
        for row in 0..=2 {
            assert!(doc.gate_at(cell(row, 1)).is_none());
        }
    }

    #[test]
    fn set_operands_swaps_and_moves_keeping_the_id() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::CNOT, 1, vec![0, 1], "").unwrap();
        assert_eq!(doc.set_operands(id, vec![1, 0], 1), Ok(()));
        assert_eq!(doc.gate(id).unwrap().operands(), [1, 0]);
        assert_eq!(doc.set_operands(id, vec![0, 1], 1), Ok(()));
        assert_eq!(doc.gate(id).unwrap().operands(), [0, 1]);
        // Legal move across an empty wire.
        assert_eq!(doc.set_operands(id, vec![0, 2], 1), Ok(()));
        let gate = doc.gate(id).unwrap();
        assert_eq!((gate.id(), gate.column(), gate.operands()), (id, 1, &[0, 2][..]));
        assert_eq!(gate.span(), 0..=2);
        assert_eq!(doc.gates.len(), 1);
    }

    #[test]
    fn set_operands_rejects_invalid_changes_atomically() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::CNOT, 1, vec![0, 1], "").unwrap();
        doc.place(GateType::SingleQubit, 1, vec![2], "U").unwrap();
        for (operands, error) in [
            (vec![0, 0], PlacementError::RepeatedOperand),
            (vec![0, 3], PlacementError::OutsideGrid),
            (vec![0, 2], PlacementError::Occupied),
            (vec![2, 0], PlacementError::Occupied),
            (vec![0], PlacementError::MissingCnotRole),
        ] {
            assert_eq!(doc.set_operands(id, operands, 1), Err(error));
            let gate = doc.gate(id).unwrap();
            assert_eq!((gate.id(), gate.column(), gate.operands()), (id, 1, &[0, 1][..]));
        }
        assert_eq!(doc.gates.len(), 2);
        doc.remove(id);
        assert_eq!(doc.set_operands(id, vec![0, 1], 1), Err(PlacementError::UnknownGate));
    }

    #[test]
    fn result_wire_extends_the_span_and_blocks_the_column() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(4, 2).unwrap();
        let id = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        assert_eq!(doc.gate(id).unwrap().result_wire(), None);
        assert!(doc.set_wire_classical(2, true));
        assert!(doc.set_result_wire(id, Some(2)).is_ok());
        let gate = doc.gate(id).unwrap();
        assert_eq!(gate.result_wire(), Some(2));
        // operands() stays the measured wire only; the span covers the routing.
        assert_eq!(gate.operands(), [0]);
        assert_eq!(gate.span(), 0..=2);
        for row in 0..=2 {
            assert_eq!(doc.gate_at(cell(row, 0)).unwrap().id(), id);
        }
        assert!(doc.gate_at(cell(3, 0)).is_none());
        // The extended span blocks placement in that column.
        assert_eq!(doc.place(GateType::SingleQubit, 0, vec![1], "U"), Err(PlacementError::Occupied));
        // Other columns are unaffected.
        assert!(doc.place(GateType::SingleQubit, 1, vec![1], "U").is_ok());
        // Deleting the measurement clears the routing.
        let removed = doc.remove(id).unwrap();
        assert_eq!(removed.result_wire(), Some(2));
        let replacement = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        assert_eq!(doc.gate(replacement).unwrap().result_wire(), None);
    }

    #[test]
    fn set_result_wire_rejects_invalid_destinations_atomically() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(4, 2).unwrap();
        let measured = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        doc.set_classical_output(measured, false);
        // A gate on wire 2 sits inside the span to wire 3.
        doc.place(GateType::SingleQubit, 0, vec![2], "U").unwrap();
        doc.place(GateType::SingleQubit, 1, vec![0], "U").unwrap();
        assert!(doc.set_wire_classical(3, true));
        for (wire, error) in [
            (Some(4), PlacementError::OutsideGrid),
            (Some(0), PlacementError::RepeatedOperand),
            (Some(1), PlacementError::NotClassicalWire),
            (Some(3), PlacementError::Occupied),
        ] {
            assert_eq!(doc.set_result_wire(measured, wire), Err(error));
            // A rejected change leaves the gate unchanged.
            assert_eq!(doc.gate(measured).unwrap().result_wire(), None);
            assert!(doc.gate_at(cell(3, 0)).is_none());
        }
        assert!(doc.set_wire_classical(1, true));
        // Routing applies to measurements only.
        let other = doc
            .gates()
            .find(|gate| *gate.operation() == GateType::SingleQubit)
            .unwrap()
            .id();
        assert_eq!(doc.set_result_wire(other, Some(1)), Err(PlacementError::WrongOperandCount));
        assert_eq!(doc.set_result_wire(GateId::next(), Some(1)), Err(PlacementError::UnknownGate));
        assert!(doc.set_result_wire(measured, Some(1)).is_ok());
        assert_eq!(doc.gate(measured).unwrap().result_wire(), Some(1));
        // Clearing the routing again is allowed.
        assert!(doc.set_result_wire(measured, None).is_ok());
        assert_eq!(doc.gate(measured).unwrap().result_wire(), None);
    }

    #[test]
    fn resize_refuses_to_hide_a_result_wire() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(4, 2).unwrap();
        let id = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        assert!(doc.set_wire_classical(3, true));
        doc.set_result_wire(id, Some(3)).unwrap();
        for rows in 0..=3 {
            assert!(!doc.set_rows(rows));
        }
        assert_eq!(doc.rows(), 4);
        // Deleting the measurement frees the wires again.
        doc.remove(id).unwrap();
        assert!(doc.set_rows(3));
    }

    #[test]
    fn validates_generalized_cnot_roles_and_entire_span() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(6, 2).unwrap();
        let id = doc.place_cnot(0, vec![4, 1, 3, 2], 2, "").unwrap();
        let gate = doc.gate(id).unwrap();
        assert_eq!(gate.cnot_wires(), (&[4, 1][..], &[3, 2][..]));
        assert_eq!(gate.span(), 1..=4);

        doc.place(GateType::SingleQubit, 0, vec![0], "U").unwrap();
        assert_eq!(doc.set_operands(id, vec![4, 3, 5], 0), Err(PlacementError::MissingCnotRole));
        assert_eq!(doc.set_operands(id, vec![4, 3, 5], 3), Err(PlacementError::MissingCnotRole));
        assert_eq!(doc.set_operands(id, vec![4, 0, 3], 2), Err(PlacementError::Occupied));
        assert_eq!(doc.gate(id).unwrap().cnot_wires(), (&[4, 1][..], &[3, 2][..]));
    }

    #[test]
    fn gates_cannot_use_classical_wires_and_rejections_consume_no_id() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        assert!(doc.set_wire_classical(1, true));
        assert!(doc.is_classical_wire(1));
        assert!(!doc.is_classical_wire(9));
        let first = doc.place(GateType::SingleQubit, 0, vec![0], "U").unwrap();
        assert_eq!(doc.place(GateType::SingleQubit, 0, vec![1], "U"), Err(PlacementError::ClassicalWire));
        let second = doc.place(GateType::SingleQubit, 1, vec![0], "U").unwrap();
        assert_eq!(raw(second), raw(first) + 1);
        assert_eq!(doc.gates.len(), 2);
    }

    #[test]
    fn cnot_target_on_a_classical_wire_is_rejected() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        assert!(doc.set_wire_classical(2, true));
        assert_eq!(doc.place(GateType::CNOT, 0, vec![0, 2], ""), Err(PlacementError::ClassicalWire));
        assert_eq!(doc.cnot_target(cell(0, 0)), Some(1));
        assert_eq!(doc.cnot_target(cell(1, 0)), Some(0));
        assert!(doc.gates.is_empty());
    }

    #[test]
    fn set_operands_onto_a_classical_wire_is_rejected_atomically() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::default();
        let id = doc.place(GateType::CNOT, 1, vec![0, 1], "").unwrap();
        assert!(doc.set_wire_classical(2, true));
        assert_eq!(doc.set_operands(id, vec![0, 2], 1), Err(PlacementError::ClassicalWire));
        let gate = doc.gate(id).unwrap();
        assert_eq!((gate.column(), gate.operands()), (1, &[0, 1][..]));
    }

    #[test]
    fn result_style_defaults_to_arrow_and_ignores_other_gates() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 2).unwrap();
        let measured = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        let single = doc.place(GateType::SingleQubit, 0, vec![1], "H").unwrap();
        assert_eq!(doc.gate(measured).unwrap().result_style(), ResultStyle::Arrow);

        doc.set_result_style(measured, ResultStyle::Join);
        assert_eq!(doc.gate(measured).unwrap().result_style(), ResultStyle::Join);
        doc.set_result_style(single, ResultStyle::Join);
        assert_eq!(doc.gate(single).unwrap().result_style(), ResultStyle::Arrow);
    }

    #[test]
    fn result_wire_must_be_classical() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 2).unwrap();
        let id = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        assert_eq!(doc.check_result_wire(id, Some(1)), Err(PlacementError::NotClassicalWire));
        assert_eq!(doc.set_result_wire(id, Some(1)), Err(PlacementError::NotClassicalWire));
        assert_eq!(doc.gate(id).unwrap().result_wire(), None);
        assert!(doc.set_wire_classical(1, true));
        assert_eq!(doc.check_result_wire(id, Some(1)), Ok(()));
        assert!(doc.set_result_wire(id, Some(1)).is_ok());
        // Clearing the routing needs no classical destination.
        assert!(doc.set_result_wire(id, None).is_ok());
    }

    #[test]
    fn set_operands_on_a_routed_measurement_respects_its_result_wire() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(4, 2).unwrap();
        assert!(doc.set_wire_classical(1, true));
        let id = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        doc.set_result_wire(id, Some(1)).unwrap();
        doc.place(GateType::SingleQubit, 0, vec![2], "U").unwrap();
        // Moving the measured wire to 3 would span 1..=3 across the gate on wire 2.
        assert_eq!(doc.check_operands(id, &[3], 0), Err(PlacementError::Occupied));
        assert_eq!(doc.gate(id).unwrap().operands(), [0]);
    }

    #[test]
    fn wire_classical_blocker_guards_both_directions() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 2).unwrap();
        doc.place(GateType::SingleQubit, 0, vec![1], "U").unwrap();
        assert_eq!(doc.wire_classical_blocker(1, true), Some("Remove the gates on this wire first."));
        assert_eq!(doc.wire_classical_blocker(1, false), None);
        assert_eq!(doc.wire_classical_blocker(0, true), None);

        let m = doc.place(GateType::Measurement, 1, vec![0], "").unwrap();
        assert!(doc.set_wire_classical(2, true));
        assert!(doc.set_result_wire(m, Some(2)).is_ok());
        assert_eq!(doc.wire_classical_blocker(2, false), Some("A measurement sends its result to this wire."));
        assert_eq!(doc.wire_classical_blocker(2, true), None);
    }

    #[test]
    fn gates_after_a_classical_output_meter_are_rejected_until_it_is_switched_off() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(2, 4).unwrap();
        let meter = doc.place(GateType::Measurement, 1, vec![0], "").unwrap();
        // Same column on another wire and earlier columns are fine.
        assert!(doc.place(GateType::SingleQubit, 1, vec![1], "H").is_ok());
        assert!(doc.place(GateType::SingleQubit, 0, vec![0], "H").is_ok());
        assert!(!doc.is_classical_at(0, 1));
        assert!(doc.is_classical_at(0, 2));
        // The label stays the only switch the wire-level UI reads.
        assert!(!doc.is_classical_wire(0));
        assert_eq!(doc.place(GateType::CNOT, 2, vec![1, 0], ""), Err(PlacementError::ClassicalWire));
        assert_eq!(doc.place(GateType::SingleQubit, 3, vec![0], "U"), Err(PlacementError::ClassicalWire));
        assert_eq!(doc.cnot_target(cell(1, 2)), None);
        doc.set_classical_output(meter, false);
        assert!(!doc.is_classical_at(0, 3));
        assert!(doc.place(GateType::CNOT, 2, vec![1, 0], "").is_ok());
    }

    #[test]
    fn a_meter_placed_before_a_later_gate_starts_with_its_output_off() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(2, 3).unwrap();
        let later = doc.place(GateType::SingleQubit, 2, vec![0], "H").unwrap();
        // Output on would strand the later gate, so the meter is placed with output off.
        let early = doc.place(GateType::Measurement, 1, vec![0], "").unwrap();
        assert!(!doc.gate(early).unwrap().classical_output());
        assert!(!doc.is_classical_wire(0) && !doc.is_classical_at(0, 3));
        // Without a later gate the default stays on.
        let plain = doc.place(GateType::Measurement, 0, vec![1], "").unwrap();
        assert!(doc.gate(plain).unwrap().classical_output());
        assert_eq!(doc.gate(later).unwrap().column(), 2);
        // An existing meter may be moved onto a wire with a later gate only once its output is off.
        assert_eq!(doc.check_operands(plain, &[0], 0), Err(PlacementError::ClassicalWire));
        assert_eq!(doc.gate(plain).unwrap().operands(), [1]);
        doc.set_classical_output(plain, false);
        assert_eq!(doc.check_operands(plain, &[0], 0), Ok(()));
    }

    #[test]
    fn moving_an_unrouted_classical_meter_may_not_strand_a_result_that_depends_on_it() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 3).unwrap();
        let source = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        let routed = doc.place(GateType::Measurement, 1, vec![2], "").unwrap();
        doc.set_result_wire(routed, Some(0)).unwrap();
        // Wire 0 is classical from column 1 only because of the source meter.
        assert_eq!(doc.check_operands(source, &[1], 0), Err(PlacementError::NotClassicalWire));
        assert_eq!(doc.gate(source).unwrap().operands(), [0]);
    }

    #[test]
    fn clearing_a_route_resets_the_connector_style_so_rerouting_gives_arrow() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 2).unwrap();
        let id = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        assert!(doc.set_wire_classical(2, true));
        doc.set_result_wire(id, Some(2)).unwrap();
        doc.set_result_style(id, ResultStyle::Join);
        doc.set_result_wire(id, None).unwrap();
        assert_eq!(doc.gate(id).unwrap().result_style(), ResultStyle::Arrow);
        doc.set_result_wire(id, Some(2)).unwrap();
        assert_eq!(doc.gate(id).unwrap().result_style(), ResultStyle::Arrow);
    }

    #[test]
    fn a_result_may_be_routed_to_a_wire_an_earlier_meter_made_classical() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 3).unwrap();
        // Wire 1 becomes classical from column 1, wire 2 from column 1 too.
        doc.place(GateType::Measurement, 0, vec![1], "").unwrap();
        let early = doc.place(GateType::Measurement, 0, vec![2], "").unwrap();
        doc.set_classical_output(early, false);
        // Column 0 is before wire 1 becomes classical, so routing there is refused.
        assert_eq!(doc.set_result_wire(early, Some(1)), Err(PlacementError::NotClassicalWire));
        let late = doc.place(GateType::Measurement, 1, vec![2], "").unwrap();
        assert_eq!(doc.check_result_wire(late, Some(1)), Ok(()));
        assert!(doc.set_result_wire(late, Some(1)).is_ok());
        assert_eq!(doc.gate(late).unwrap().result_wire(), Some(1));
    }

    #[test]
    fn classical_output_blocker_guards_both_directions() {
        let _guard = lock_ids();
        // Enabling: a later gate on the wire blocks it.
        let mut doc = CircuitDocument::new(2, 3).unwrap();
        let meter = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        doc.set_classical_output(meter, false);
        doc.place(GateType::SingleQubit, 1, vec![0], "H").unwrap();
        assert_eq!(
            doc.meter_output_blocker(meter, MeterOutput::Classical),
            Some("Remove the gates after this meter on its wire first.")
        );
        assert_eq!(doc.meter_output_blocker(meter, MeterOutput::Quantum), None);

        // Disabling: a later routed result that depends on this meter blocks it.
        let mut doc = CircuitDocument::new(3, 3).unwrap();
        let source = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        let routed = doc.place(GateType::Measurement, 1, vec![1], "").unwrap();
        doc.set_result_wire(routed, Some(0)).unwrap();
        assert_eq!(
            doc.meter_output_blocker(source, MeterOutput::Quantum),
            Some("A later measurement sends its result to this wire.")
        );
        assert_eq!(doc.meter_output_blocker(source, MeterOutput::Classical), None);
        // The routing itself is not a later gate on wire 0, so the meter may still go.
        assert!(doc.removal_blocker(source).is_some());
        assert!(doc.removal_blocker(routed).is_none());
        // A label-classical destination stays classical, so the meter may go.
        assert!(doc.set_wire_classical(0, true));
        assert_eq!(doc.meter_output_blocker(source, MeterOutput::Quantum), None);
    }

    #[test]
    fn switching_off_a_meter_keeps_a_result_destination_classical_when_another_meter_covers_it() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 3).unwrap();
        let source = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        doc.set_classical_output(source, false);
        // Wire 2 is only made classical by this meter at column 0.
        let feeder = doc.place(GateType::Measurement, 0, vec![2], "").unwrap();
        let routed = doc.place(GateType::Measurement, 1, vec![1], "").unwrap();
        doc.set_result_wire(routed, Some(2)).unwrap();
        assert_eq!(
            doc.meter_output_blocker(feeder, MeterOutput::Quantum),
            Some("A later measurement sends its result to this wire.")
        );
        assert!(doc.set_result_wire(routed, None).is_ok());
        assert_eq!(doc.meter_output_blocker(feeder, MeterOutput::Quantum), None);
    }

    fn ended_meter(doc: &mut CircuitDocument, column: usize, wire: usize) -> GateId {
        let id = doc.place(GateType::Measurement, column, vec![wire], "").unwrap();
        doc.set_meter_output(id, MeterOutput::End);
        id
    }

    #[test]
    fn an_ending_meter_makes_the_wire_inactive_until_a_reset_restarts_it() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(2, 8).unwrap();
        doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let end = ended_meter(&mut doc, 1, 0);
        use WireState::{Inactive, Quantum};
        assert_eq!([0, 1, 2, 5].map(|c| doc.wire_state(0, c)), [Quantum, Quantum, Inactive, Inactive]);
        assert_eq!(doc.place(GateType::SingleQubit, 3, vec![0], "X"), Err(PlacementError::InactiveWire));
        assert_eq!(doc.place(GateType::CNOT, 3, vec![1, 0], ""), Err(PlacementError::InactiveWire));
        assert_eq!(doc.cnot_target(cell(1, 3)), None);
        // The other wire is untouched.
        assert!(doc.place(GateType::SingleQubit, 3, vec![1], "X").is_ok());
        let reset = doc.place(GateType::Reset, 4, vec![0], r"|0\rangle").unwrap();
        assert_eq!([3, 4, 5, 7].map(|c| doc.wire_state(0, c)), [Inactive, Quantum, Quantum, Quantum]);
        assert!(doc.place(GateType::SingleQubit, 5, vec![0], "X").is_ok());
        // A second lifetime: another end and reset.
        ended_meter(&mut doc, 6, 0);
        assert_eq!(doc.wire_state(0, 7), Inactive);
        doc.place(GateType::Reset, 7, vec![0], "").unwrap();
        assert_eq!(doc.wire_state(0, 7), Quantum);
        assert_eq!(doc.lifetime_events(0).len(), 4);
        // Reset and End are inert in the same column only through occupancy.
        assert_eq!(doc.place(GateType::Reset, 4, vec![0], ""), Err(PlacementError::Occupied));
        assert!(doc.gate(end).is_some() && doc.gate(reset).is_some());
    }

    #[test]
    fn a_reset_on_a_live_wire_is_a_mid_circuit_reset_but_not_on_a_classical_wire() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 6).unwrap();
        doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        assert!(doc.place(GateType::Reset, 1, vec![0], "").is_ok());
        assert_eq!(doc.wire_state(0, 2), WireState::Quantum);
        assert_eq!(doc.place(GateType::Reset, 2, vec![0, 1], ""), Err(PlacementError::WrongOperandCount));
        // Label-classical wires and the cells after a classical meter refuse a reset.
        assert!(doc.set_wire_classical(1, true));
        assert_eq!(doc.place(GateType::Reset, 2, vec![1], ""), Err(PlacementError::ClassicalWire));
        doc.place(GateType::Measurement, 0, vec![2], "").unwrap();
        assert_eq!(doc.wire_state(2, 1), WireState::Classical);
        assert_eq!(doc.place(GateType::Reset, 3, vec![2], ""), Err(PlacementError::ClassicalWire));
    }

    #[test]
    fn a_meter_that_would_strand_a_later_gate_is_blocked_unless_a_reset_intervenes() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(2, 6).unwrap();
        let meter = doc.place(GateType::Measurement, 0, vec![0], "").unwrap();
        doc.set_classical_output(meter, false);
        let later = doc.place(GateType::SingleQubit, 3, vec![0], "X").unwrap();
        assert!(doc.meter_output_blocker(meter, MeterOutput::End).unwrap().contains("Reset"));
        assert!(doc.meter_output_blocker(meter, MeterOutput::Classical).unwrap().contains("Remove the gates"));
        // A Reset between the meter and the gate restarts the wire, so both are fine.
        let reset = doc.place(GateType::Reset, 2, vec![0], "").unwrap();
        assert_eq!(doc.meter_output_blocker(meter, MeterOutput::End), None);
        // A classical meter is still blocked: the Reset would sit on a classical wire.
        assert!(doc.meter_output_blocker(meter, MeterOutput::Classical).unwrap().contains("Reset"));
        doc.set_meter_output(meter, MeterOutput::End);
        // The Reset can't go while the gate relies on it; the gate can.
        assert!(doc.removal_blocker(reset).unwrap().contains("Reset"));
        let before = doc.clone();
        assert!(doc.remove(reset).is_none());
        assert_eq!(doc, before);
        assert!(doc.removal_blocker(later).is_none());
        // Removing the ending meter only frees cells.
        assert!(doc.removal_blocker(meter).is_none());
        // With nothing after it on its wire, a new meter defaults to classical output.
        let early = doc.place(GateType::Measurement, 1, vec![1], "").unwrap();
        assert!(doc.gate(early).unwrap().classical_output());
    }

    #[test]
    fn moving_an_ending_meter_or_a_reset_is_checked_against_later_gates() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(2, 6).unwrap();
        let meter = ended_meter(&mut doc, 0, 0);
        doc.place(GateType::SingleQubit, 3, vec![1], "X").unwrap();
        // Wire 1 has a later gate, so the ending meter may not move there.
        assert_eq!(doc.check_operands(meter, &[1], 0), Err(PlacementError::InactiveWire));
        let reset = doc.place(GateType::Reset, 2, vec![0], "").unwrap();
        doc.place(GateType::SingleQubit, 4, vec![0], "H").unwrap();
        // Moving the Reset to wire 1 would leave the gate at column 4 on wire 0 ended.
        assert_eq!(doc.check_operands(reset, &[1], 0), Err(PlacementError::InactiveWire));
        let before = doc.clone();
        assert!(doc.set_operands(reset, vec![1], 0).is_err());
        assert_eq!(doc, before);
    }

    #[test]
    fn an_ending_meter_may_route_its_result_and_a_reset_cannot_strand_it() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 6).unwrap();
        doc.set_wire_classical(2, true);
        let meter = ended_meter(&mut doc, 0, 0);
        doc.set_result_wire(meter, Some(2)).unwrap();
        // A reset on a classical destination wire is refused outright.
        assert_eq!(doc.place(GateType::Reset, 3, vec![2], ""), Err(PlacementError::ClassicalWire));
        // A destination made classical by a meter loses it if that meter is switched to End.
        let mut doc = CircuitDocument::new(3, 6).unwrap();
        let feeder = doc.place(GateType::Measurement, 0, vec![2], "").unwrap();
        let routed = doc.place(GateType::Measurement, 1, vec![1], "").unwrap();
        doc.set_result_wire(routed, Some(2)).unwrap();
        assert!(doc.meter_output_blocker(feeder, MeterOutput::End).unwrap().contains("sends its result"));
        // Resetting that wire before the feeder leaves the route alone.
        let mut doc2 = CircuitDocument::new(3, 6).unwrap();
        let feeder = doc2.place(GateType::Measurement, 2, vec![2], "").unwrap();
        let routed = doc2.place(GateType::Measurement, 3, vec![1], "").unwrap();
        doc2.set_result_wire(routed, Some(2)).unwrap();
        assert!(doc2.place(GateType::Reset, 1, vec![2], "").is_ok());
        assert_eq!(doc2.place(GateType::Reset, 4, vec![2], ""), Err(PlacementError::ClassicalWire));
        assert!(doc2.removal_blocker(feeder).is_some());
    }

    #[test]
    fn a_conditioned_gate_cannot_sit_on_an_ended_wire() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(3, 6).unwrap();
        doc.set_wire_classical(0, true);
        let source = doc.place(GateType::Measurement, 0, vec![1], "").unwrap();
        doc.set_result_wire(source, Some(0)).unwrap();
        let target = doc.place(GateType::SingleQubit, 3, vec![2], "X").unwrap();
        ended_meter(&mut doc, 1, 2);
        assert_eq!(doc.set_condition_source(target, Some(source)), Err(PlacementError::InactiveWire));
    }

    #[test]
    fn lifetime_check_for_loaded_documents_reports_gates_on_ended_wires() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(1, 6).unwrap();
        doc.set_lenient(true);
        doc.place(GateType::SingleQubit, 3, vec![0], "X").unwrap();
        let meter = doc.place(GateType::Measurement, 1, vec![0], "").unwrap();
        doc.set_meter_output(meter, MeterOutput::End);
        doc.set_lenient(false);
        assert_eq!(doc.check_lifetimes(), Err(PlacementError::InactiveWire));
        doc.place(GateType::Reset, 2, vec![0], "").unwrap();
        assert_eq!(doc.check_lifetimes(), Ok(()));
    }

    /// Measurement in column 0 of wire 1 reporting to classical wire `route`.
    fn measured(doc: &mut CircuitDocument, route: usize) -> GateId {
        doc.set_wire_classical(route, true);
        let meter = doc.place(GateType::Measurement, 0, vec![1], "").unwrap();
        doc.set_result_wire(meter, Some(route)).unwrap();
        meter
    }

    #[test]
    fn every_gate_but_measurements_and_resets_can_be_conditioned() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(8, 14).unwrap();
        let meter = measured(&mut doc, 6);
        let gates = [
            (GateType::SingleQubit, vec![2]),
            (GateType::TwoQubit, vec![2, 3]),
            (GateType::MultiQubit, vec![2, 4]),
            (GateType::Toffoli, vec![2, 3, 4]),
            (GateType::CNOT, vec![2, 4]),
            (GateType::CZ, vec![2, 4]),
            (GateType::Swap, vec![2, 4]),
            (GateType::ControlledPhase, vec![2, 4]),
            (GateType::RXX, vec![2, 3]),
            (GateType::RYY, vec![2, 3]),
            (GateType::RZZ, vec![2, 3]),
        ];
        for (column, (operation, wires)) in gates.into_iter().enumerate() {
            let gate = doc.place(operation.clone(), column + 1, wires, "U").unwrap();
            doc.set_condition_source(gate, Some(meter)).unwrap();
            assert_eq!(doc.condition_wire(doc.gate(gate).unwrap()), Some(6), "{operation:?}");
            // The classical connector occupies the rows down to its wire.
            assert_eq!(*doc.gate_span(doc.gate(gate).unwrap()).end(), 6);
            assert!(doc.place(GateType::SingleQubit, column + 1, vec![5], "X").is_err());
        }
        for operation in [GateType::Reset, GateType::Measurement] {
            let gate = doc.place(operation.clone(), 13, vec![if operation == GateType::Reset { 2 } else { 3 }], "").unwrap();
            assert!(doc.set_condition_source(gate, Some(meter)).is_err());
        }
    }

    #[test]
    fn a_classical_wire_between_the_wires_needs_a_line_to_sit_on() {
        let _guard = lock_ids();
        let mut doc = CircuitDocument::new(8, 14).unwrap();
        let meter = measured(&mut doc, 3);
        let refusals = [
            (GateType::MultiQubit, vec![2, 4], Some(PlacementError::CoveredConditionWire)),
            (GateType::Toffoli, vec![2, 4, 5], Some(PlacementError::CoveredConditionWire)),
            (GateType::RZZ, vec![2, 4], Some(PlacementError::CoveredConditionWire)),
            (GateType::CNOT, vec![2, 4], None),
            (GateType::CZ, vec![4, 2], None),
            (GateType::ControlledPhase, vec![2, 4], None),
            (GateType::Swap, vec![2, 4], None),
        ];
        for (column, (operation, wires, refusal)) in refusals.into_iter().enumerate() {
            let gate = doc.place(operation.clone(), column + 1, wires, "U").unwrap();
            let before = doc.clone();
            assert_eq!(doc.set_condition_source(gate, Some(meter)).err(), refusal, "{operation:?}");
            assert_eq!(doc == before, refusal.is_some());
        }

        // A crossing SWAP has no line there, so neither order of edits gets one.
        let swap = doc.place(GateType::Swap, 9, vec![2, 4], "").unwrap();
        doc.set_swap_style(swap, SwapStyle::Crossing);
        assert_eq!(doc.set_condition_source(swap, Some(meter)), Err(PlacementError::CrossingSwapCondition));
        doc.set_swap_style(swap, SwapStyle::Cross);
        doc.set_condition_source(swap, Some(meter)).unwrap();
        doc.set_swap_style(swap, SwapStyle::Crossing);
        assert_eq!(doc.gate(swap).unwrap().swap_style(), SwapStyle::Cross);
    }
}
