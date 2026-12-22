//! Serialize a circuit as an editable LaTeX `quantikz` environment.
//!
//! The exporter works from the window-free [`CircuitDocument`] and needs no
//! text measurement. Quantikz conventions used here:
//!
//! * Every cell already has a quantum wire, so empty cells stay empty (the
//!   current manual has no `\qw`/`\cw`). A final trailing cell closes the wire.
//! * A wire is classical from its label, or from the cell after a measurement with
//!   classical output on it. A wire classical from the start is declared with the
//!   environment option `wire types={c,q,..}`. Otherwise `\setwiretype{c}` goes in
//!   the cell that follows the meter (placed after any command already in that
//!   cell), so the wire entering it is classical.
//! * A measurement that ends its wire switches the wire to type `n` (no wire) in the
//!   cell after it. A Reset is `\lstick{label}` in its own cell, which has no wire
//!   entering it (type `n`, so a live wire breaks before it); the cell after it
//!   switches the wire back to `q`. Each switch is written only where the type
//!   entering a cell differs from the one before it.
//! * A routed measurement draws its result with `\wire[d][k]{c}`/`\wire[u][k]{c}`
//!   in the meter's cell, ending on the destination wire. The destination may be
//!   classical from its label or from an earlier meter, and is drawn the same way
//!   in either case. The Arrow style adds a centred arrowhead (a line-less one-row
//!   quantum wire with a `Stealth` tip, in the cell next to the destination). The
//!   arrow tip sits on the destination's centre line, whereas the canvas and SVG
//!   stop it at the near rail's outer edge. Quantikz cannot open a gap in the
//!   destination rail, so the Join style is exported as the plain classical
//!   connector ending on the destination.
//! * An open control or condition is `\octrl`/`\ocontrol` in place of
//!   `\ctrl`/`\control`.
//! * `\ctrl{k}` joins its cell to the cell `k` rows away (positive down,
//!   negative up). The cells crossed in between keep their ordinary wire.
//! * Connector labels use a phantom arrow to the next cell so that the text is
//!   anchored by the connector endpoint without drawing another wire.
//! * `\gate[n]{..}` covers `n` consecutive rows; the cells beneath it are empty.
//!
//! Deliberate approximations (also noted in the output header):
//! * SWAP always uses the standard `\swap`/`\targX` form, whatever the editor's
//!   swap style.
//! * A Reset on a live wire leaves the whole segment before its label blank, whereas the
//!   canvas and SVG draw the line up to the label's left edge, ending in a small bar.
//!   Quantikz has no end-of-wire tick, so none is drawn.
//! * Block connection styles (wire breaks or markers) are not reproduced; quantikz
//!   draws a plain box over the spanned wires.

use std::fmt;

use std::collections::BTreeMap;

use crate::{
    models::{LabelSide, CircuitDocument, Gate, LifetimeEvent},
    utils::{ConnectionStyle, GateType, SwapStyle, WireState},
};

/// A gate or feature with no faithful Quantikz translation. Columns and wires
/// are counted from 1, as users see them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuantikzError {
    pub feature: String,
    pub column: usize,
    pub wire: usize,
    pub reason: String,
}

impl fmt::Display for QuantikzError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at column {}, wire {} {}", self.feature, self.column, self.wire, self.reason)
    }
}

impl std::error::Error for QuantikzError {}

/// Escape plain text for use inside `\text{..}`.
pub(crate) fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str(r"\textbackslash{}"),
            '&' | '%' | '$' | '#' | '_' | '{' | '}' => {
                out.push('\\');
                out.push(ch);
            }
            '~' => out.push_str(r"\textasciitilde{}"),
            '^' => out.push_str(r"\textasciicircum{}"),
            '\n' | '\r' | '\t' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out
}

/// Math-mode content for a label: LaTeX as typed, plain text in `\text`.
fn label_math(text: &str, latex: bool) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        String::new()
    } else if latex {
        trimmed.replace(['\n', '\r'], " ")
    } else {
        format!(r"\text{{{}}}", escape_text(trimmed))
    }
}

fn unsupported(gate: &Gate, wire: usize, reason: &str) -> QuantikzError {
    QuantikzError {
        feature: gate.operation().display_name().to_string(),
        column: gate.column() + 1,
        wire: wire + 1,
        reason: reason.to_string(),
    }
}

/// How each control of a multi-wire connector is drawn: `Some(offset)` for
/// `\ctrl{offset}`, `None` for a bare `\control{}` that joins nothing.
///
/// Quantikz draws a connector line only from a `\ctrl`, and a `\ctrl` reaches in
/// one direction. Every gap between neighbouring operands must be covered by
/// some control; this picks directions for the controls and the shortest total
/// reach. `None` overall means no assignment covers the span (for example a lone
/// control between two targets).
fn control_offsets(operands: &[usize], control_wires: &[usize]) -> Option<Vec<(usize, Option<isize>)>> {
    let connector = Connector::new(operands, control_wires);
    connector.draw(connector.directions()?)
}

/// The wires a connector joins and which of them hold its controls. Positions
/// are indices into `sorted`; link `p` joins positions `p` and `p + 1`.
struct Connector {
    sorted: Vec<usize>,
    controls: Vec<usize>,
    positions: Vec<usize>,
}

/// `(bare controls, total reach, directions)`, the smallest being the best. Bit
/// `k` of the directions is set when control `k` reaches down; there are fewer
/// controls than the [`CircuitDocument::MAX_ROWS`](crate::models::CircuitDocument) bits.
type Choice = (usize, usize, u128);

impl Connector {
    fn new(operands: &[usize], control_wires: &[usize]) -> Self {
        let mut sorted = operands.to_vec();
        sorted.sort_unstable();
        let mut controls: Vec<usize> = control_wires.to_vec();
        controls.sort_unstable();
        let positions = controls.iter().map(|wire| sorted.iter().position(|w| w == wire).unwrap()).collect();
        Self { sorted, controls, positions }
    }

    fn links(&self) -> usize {
        self.sorted.len() - 1
    }

    /// The reach control `k` has before any gap asks for more.
    fn base_reach(&self, k: usize, down: bool) -> usize {
        let p = self.positions[k];
        usize::from(if down { p < self.links() } else { p > 0 })
    }

    /// Which control covers `link`, which none does by reaching one row, given
    /// the nearest one reaching down from above and up from below.
    fn cover(&self, link: usize, above: Option<usize>, below: Option<usize>) -> Option<(usize, usize)> {
        let from_above = |a: usize| (a, link + 1 - self.positions[a]);
        let from_below = |b: usize| (b, self.positions[b] - link);
        match (above, below) {
            (Some(a), Some(b)) if from_above(a).1 <= from_below(b).1 => Some(from_above(a)),
            (_, Some(b)) => Some(from_below(b)),
            (above, None) => above.map(from_above),
        }
    }

    /// Add the bare control or reach of control `k` to a choice.
    fn tally(&self, choice: &mut Choice, k: usize, down: bool, reach: usize) {
        if down {
            choice.2 |= 1 << k;
        }
        if reach == 0 {
            choice.0 += 1;
        } else {
            let p = self.positions[k];
            let end = if down { self.sorted[p + reach] } else { self.sorted[p - reach] };
            choice.1 += end.abs_diff(self.controls[k]);
        }
    }

    /// The best directions over all assignments. They are chosen from one
    /// upward control to the next: every control between two of those reaches
    /// down, so the only thing carried over is the last downward control and how
    /// far it reaches. That keeps the search polynomial in the number of controls.
    fn directions(&self) -> Option<u128> {
        let count = self.controls.len();
        // By the last upward control: the best choice for each state of the
        // last downward one, as `(control, reach)`.
        let mut states: Vec<BTreeMap<Option<(usize, usize)>, Choice>> = vec![BTreeMap::new(); count];
        let mut best: Option<Choice> = None;
        for last in std::iter::once(None).chain((0..count).map(Some)) {
            let here = match last {
                None => vec![(None, (0, 0, 0))],
                Some(k) => std::mem::take(&mut states[k]).into_iter().collect(),
            };
            let first = last.map_or(0, |k| k + 1);
            for (held, choice) in here {
                // The next upward control, or none.
                for next in (first..count).map(Some).chain([None]) {
                    let Some((choice, held)) = self.segment(last, held, choice, next) else { continue };
                    match next {
                        Some(next) => {
                            let entry = states[next].entry(held).or_insert(choice);
                            *entry = (*entry).min(choice);
                        }
                        None => best = Some(best.map_or(choice, |best| best.min(choice))),
                    }
                }
            }
        }
        best.map(|(.., directions)| directions)
    }

    /// Cover the links from the upward control `last` to `next`, with every
    /// control between them reaching down, and settle the reaches that can no
    /// longer change.
    fn segment(
        &self,
        last: Option<usize>,
        held: Option<(usize, usize)>,
        mut choice: Choice,
        next: Option<usize>,
    ) -> Option<(Choice, Option<(usize, usize)>)> {
        let first = last.map_or(0, |k| k + 1);
        let end = next.unwrap_or(self.controls.len());
        let from = last.map_or(0, |k| self.positions[k]);
        let to = next.map_or(self.links(), |k| self.positions[k]);
        let mut held = held;
        let mut up_reach = next.map(|k| self.base_reach(k, false));
        let mut downs = (first..end).peekable();
        let mut link = from;
        loop {
            // A control reaching down from here takes over from the one above.
            while let Some(k) = downs.next_if(|&k| self.positions[k] <= link) {
                if let Some((above, reach)) = held {
                    self.tally(&mut choice, above, true, reach);
                }
                held = Some((k, self.base_reach(k, true)));
            }
            if link >= to {
                break;
            }
            let covered = held.is_some_and(|(k, _)| self.positions[k] == link)
                || next.is_some_and(|k| self.positions[k] == link + 1);
            if !covered {
                let (k, needed) = self.cover(link, held.map(|(k, _)| k), next)?;
                match (&mut held, &mut up_reach) {
                    (_, Some(reach)) if next == Some(k) => *reach = (*reach).max(needed),
                    (Some((_, reach)), _) => *reach = (*reach).max(needed),
                    _ => {}
                }
            }
            link += 1;
        }
        // A downward control on the last wire has no link of its own.
        for k in downs {
            if let Some((above, reach)) = held {
                self.tally(&mut choice, above, true, reach);
            }
            held = Some((k, self.base_reach(k, true)));
        }
        match next {
            Some(k) => self.tally(&mut choice, k, false, up_reach.unwrap_or(0)),
            None => {
                if let Some((above, reach)) = held.take() {
                    self.tally(&mut choice, above, true, reach);
                }
            }
        }
        Some((choice, held))
    }

    /// The controls drawn with these directions, or `None` if they leave a gap.
    fn draw(&self, directions: u128) -> Option<Vec<(usize, Option<isize>)>> {
        let down = |k: usize| directions & (1 << k) != 0;
        let count = self.controls.len();
        let mut reach: Vec<usize> = (0..count).map(|k| self.base_reach(k, down(k))).collect();
        for link in 0..self.links() {
            let covered = (0..count).any(|k| self.positions[k] == link + usize::from(!down(k)));
            if covered {
                continue;
            }
            // Nearest control reaching down past this link, or up past it.
            let above = (0..count).filter(|&k| down(k) && self.positions[k] <= link).max_by_key(|&k| self.positions[k]);
            let below = (0..count).filter(|&k| !down(k) && self.positions[k] > link).min_by_key(|&k| self.positions[k]);
            let (k, needed) = self.cover(link, above, below)?;
            reach[k] = reach[k].max(needed);
        }
        Some(self.controls.iter().enumerate().map(|(k, &wire)| {
            let p = self.positions[k];
            if reach[k] == 0 {
                return (wire, None);
            }
            let end = if down(k) { self.sorted[p + reach[k]] } else { self.sorted[p - reach[k]] };
            (wire, Some(end as isize - wire as isize))
        }).collect())
    }
}

/// `\ctrl` to the cell `offset` rows away, `\octrl` for an open control.
fn control(gate: &Gate, wire: usize, offset: isize) -> String {
    let command = if gate.is_open(wire) { "octrl" } else { "ctrl" };
    format!(r"\{command}{{{offset}}}")
}

/// A control that draws no line of its own.
fn bare_control(gate: &Gate, wire: usize) -> String {
    let command = if gate.is_open(wire) { "ocontrol" } else { "control" };
    format!(r"\{command}{{}}")
}

/// An `\lstick` for `text`, or nothing when it is blank.
fn lstick(text: &str, latex: bool) -> String {
    stick("lstick", 1, text, latex)
}

/// An `\lstick` or `\rstick` over `wires` wires, or nothing when `text` is blank.
fn stick(command: &str, wires: usize, text: &str, latex: bool) -> String {
    let label = label_math(text, latex);
    let span = if wires > 1 { format!("[{wires}]") } else { String::new() };
    if label.is_empty() {
        String::new()
    } else if latex {
        // Sticks start in text mode; keep user-supplied LaTeX in math mode.
        format!(r"\{command}{span}{{\ensuremath{{{label}}}}}")
    } else {
        format!(r"\{command}{span}{{{label}}}")
    }
}

/// Build the `quantikz` source for `document`, or name what cannot be translated.
pub fn export_quantikz(document: &CircuitDocument) -> Result<String, QuantikzError> {
    let rows = document.rows();
    // Crop unused outer columns as SVG export does; keep interior gaps, and a
    // column each side of the outermost barrier or slice.
    let boundaries = || document.lines().map(|line| line.boundary());
    let first = document.gates().map(Gate::column).chain(boundaries()).min().unwrap_or(0);
    let last = document.gates().map(Gate::column).chain(boundaries().map(|boundary| boundary.saturating_sub(1))).max().unwrap_or(0).max(first);
    let columns = last - first + 1;
    // Column 0 is the wire label; the final column closes the wire.
    let mut cells: Vec<Vec<Option<String>>> = vec![vec![None; columns + 2]; rows];
    let mut notes: Vec<&str> = Vec::new();

    let mut gates: Vec<&Gate> = document.gates().collect();
    gates.sort_by_key(|gate| (gate.column(), *gate.span().start()));
    for gate in gates {
        let column = gate.column() - first + 1;
        let operands = gate.operands();
        let top = *gate.span().start();
        let bottom = *gate.span().end();
        let label = label_math(&gate.label, gate.render_latex);
        let mut put = |row: usize, text: String| cells[row][column] = Some(text);
        let added = gate.added_controls();
        // The ends of the gate's own shape; `top` and `bottom` take in controls.
        let (body_top, body_bottom) = (*gate.body_span().start(), *gate.body_span().end());
        match gate.operation() {
            // `[1]` tells the importer this box is controlled, not a controlled phase.
            GateType::SingleQubit if !added.is_empty() => put(operands[0], format!(r"\gate[1]{{{label}}}")),
            GateType::SingleQubit => put(operands[0], format!(r"\gate{{{label}}}")),
            GateType::CZ | GateType::ControlledPhase if !added.is_empty() => {
                // The phase's target is the box; every other wire of the gate is a dot.
                let target = (*gate.operation() == GateType::ControlledPhase).then(|| gate.pair_wires()[1]);
                let wires: Vec<usize> = gate.wires().collect();
                let dots: Vec<usize> = wires.iter().copied().filter(|&wire| Some(wire) != target).collect();
                let drawn = control_offsets(&wires, &dots)
                    .ok_or_else(|| unsupported(gate, top, "has controls that quantikz cannot join"))?;
                for (wire, offset) in drawn {
                    put(wire, match offset {
                        Some(offset) => control(gate, wire, offset),
                        None => bare_control(gate, wire),
                    });
                }
                if let Some(target) = target {
                    put(target, format!(r"\gate{{{label}}}"));
                }
            }
            GateType::Measurement => {
                let measured = operands[0];
                // An arrowhead is a one-row, line-less quantum wire ending on the destination's
                // centre line, so it is centred between the classical rails (quantikz's own
                // arrow option would put the tip on one rail only).
                const ARROW: &str = r"-{Stealth[length=2.4mm,width=2.4mm]},line cap=butt,dash pattern=on 0pt off 1cm";
                let arrow = gate.result_style() == crate::utils::ResultStyle::Arrow;
                match gate.result_wire() {
                    Some(dest) if dest > measured => {
                        let mut text = format!(r"\meter{{}}\wire[d][{}]{{c}}", dest - measured);
                        if arrow && dest - 1 == measured {
                            text.push_str(&format!(r"\wire[d][1][{ARROW}]{{q}}"));
                        }
                        put(measured, text);
                    }
                    Some(dest) if dest < measured => {
                        let mut text = format!(r"\meter{{}}\wire[u][{}]{{c}}", measured - dest);
                        if arrow && dest + 1 == measured {
                            text.push_str(&format!(r"\wire[u][1][{ARROW}]{{q}}"));
                        }
                        put(measured, text);
                    }
                    _ => put(measured, r"\meter{}".into()),
                }
                if arrow {
                    match gate.result_wire() {
                        Some(dest) if dest > measured + 1 => put(dest - 1, format!(r"\wire[d][1][{ARROW}]{{q}}")),
                        Some(dest) if dest + 1 < measured => put(dest + 1, format!(r"\wire[u][1][{ARROW}]{{q}}")),
                        _ => {}
                    }
                }
            }
            GateType::CNOT => {
                let (controls, targets) = gate.cnot_wires();
                let Some(drawn) = control_offsets(operands, controls) else {
                    return Err(unsupported(gate, controls[0], "has a control between its targets with no second control to join them, which quantikz cannot draw"));
                };
                for (wire, offset) in drawn {
                    put(wire, match offset {
                        Some(offset) => control(gate, wire, offset),
                        None => bare_control(gate, wire),
                    });
                }
                for &wire in targets {
                    put(wire, r"\targ{}".into());
                }
            }
            GateType::CZ => {
                put(top, control(gate, top, (bottom - top) as isize));
                put(bottom, bare_control(gate, bottom));
            }
            GateType::Swap => {
                if gate.swap_style() != SwapStyle::default() {
                    notes.push("% SWAP gates use the standard crossing form; the editor's alternative swap style has no quantikz equivalent.");
                }
                put(body_top, format!(r"\swap{{{}}}", body_bottom - body_top));
                put(body_bottom, r"\targX{}".into());
                // A control between the two sits on their line; one outside reaches to it.
                for &wire in added {
                    put(wire, if wire < body_top {
                        control(gate, wire, (body_top - wire) as isize)
                    } else if wire > body_bottom {
                        control(gate, wire, body_bottom as isize - wire as isize)
                    } else {
                        bare_control(gate, wire)
                    });
                }
            }
            GateType::ControlledPhase => {
                let [source, target] = gate.pair_wires();
                put(source, control(gate, source, target as isize - source as isize));
                put(target, format!(r"\gate{{{label}}}"));
            }
            GateType::TwoQubit | GateType::RXX | GateType::RYY | GateType::RZZ | GateType::MultiQubit => {
                let mut sorted = operands.to_vec();
                sorted.sort_unstable();
                if let Some(skipped) = (body_top..=body_bottom).find(|wire| !sorted.contains(wire)) {
                    return Err(unsupported(gate, skipped, "skips this wire, but quantikz boxes cover only consecutive wires"));
                }
                if gate.connection_style() != ConnectionStyle::default() {
                    notes.push("% Block connection markers are not reproduced; blocks are plain boxes over their wires.");
                }
                put(body_top, format!(r"\gate[{}]{{{label}}}", body_bottom - body_top + 1));
                for row in body_top + 1..=body_bottom {
                    put(row, String::new());
                }
            }
            GateType::Reset => put(operands[0], lstick(&gate.label, gate.render_latex)),
            GateType::Toffoli => {
                return Err(unsupported(gate, top, "has no quantikz translation"));
            }
        }
        // A box's controls form a chain, each reaching to the next towards the box.
        if matches!(gate.operation(), GateType::SingleQubit | GateType::TwoQubit | GateType::RXX
            | GateType::RYY | GateType::RZZ | GateType::MultiQubit)
        {
            let mut next = body_top;
            for &wire in added.iter().rev().filter(|&&wire| wire < body_top) {
                put(wire, control(gate, wire, (next - wire) as isize));
                next = wire;
            }
            let mut next = body_bottom;
            for &wire in added.iter().filter(|&&wire| wire > body_bottom) {
                put(wire, control(gate, wire, next as isize - wire as isize));
                next = wire;
            }
        }
        if let Some(wire) = document.condition_wire(gate) {
            let open = if gate.condition_open() { "o" } else { "" };
            put(wire, if (top..=bottom).contains(&wire) {
                // The gate's own line passes through; the dot sits on it.
                format!(r"\{open}control{{}}")
            } else {
                // Classical rails to the nearest wire of the gate.
                let offset = if wire < top { top } else { bottom } as isize - wire as isize;
                format!(r"\{open}ctrl[vertical wire=c]{{{offset}}}")
            });
        }
        if let Some(wire) = gate.result_wire().or_else(|| document.condition_wire(gate)) {
            let label = label_math(gate.connector_label(), false);
            if !label.is_empty() {
                let cell = cells[wire][column].get_or_insert_with(String::new);
                cell.push_str(&format!(r#"\arrow[r,phantom,"{{{label}}}" near start]"#));
            }
        }
    }

    // Wire types: declared up front when classical from the start, then switched
    // with `\setwiretype` in the first cell whose entering wire differs from the
    // previous cell's. A Reset cell has no wire entering it. A meter is never cropped
    // away, so the cell following it always exists.
    let mut wire_types = Vec::with_capacity(rows);
    for (wire, row) in cells.iter_mut().enumerate() {
        let type_of = |state: WireState| match state {
            WireState::Quantum => 'q',
            WireState::Classical => 'c',
            WireState::Inactive => 'n',
        };
        let initial = type_of(document.initial_wire_state(wire));
        wire_types.push(initial);
        let resets: Vec<usize> = document.lifetime_events(wire).into_iter()
            .filter(|&(_, _, event)| event == LifetimeEvent::Reset)
            .map(|(column, _, _)| column)
            .collect();
        let mut previous = initial;
        for cell in 1..columns + 2 {
            let column = first + cell - 1;
            let entering = if resets.contains(&column) { 'n' } else { type_of(document.wire_state(wire, column)) };
            if entering != previous {
                row[cell].get_or_insert_with(String::new).push_str(&format!(r"\setwiretype{{{entering}}}"));
                previous = entering;
            }
        }
        let label = document.wire_label(wire).map(|l| lstick(&l.text, l.render_latex)).unwrap_or_default();
        row[0] = Some(label);
    }
    // Right-hand labels go in the closing cell, after any wire type change.
    for label in document.span_labels() {
        let (command, column) = match label.side {
            LabelSide::Left => ("lstick", 0),
            LabelSide::Right => ("rstick", columns + 1),
        };
        let text = stick(command, label.last - label.first + 1, &label.text, label.render_latex);
        cells[label.first][column].get_or_insert_with(String::new).push_str(&text);
    }

    // A slice draws after its cell's column; column 0 is before the first gate.
    for line in document.lines().filter(|line| !line.is_barrier()) {
        let title = label_math(line.title(), line.latex());
        let title = match line.latex() && !title.is_empty() {
            true => format!(r"\ensuremath{{{title}}}"),
            false => title,
        };
        cells[0][line.boundary() - first].get_or_insert_with(String::new).push_str(&format!(r"\slice{{{title}}}"));
    }
    // Quantikz has no barrier, so one over every wire is drawn as a black slice.
    for (boundary, wires) in document.barrier_steps() {
        let uncovered = (0..rows).filter(|wire| !wires.contains(wire)).find(|&wire| {
            (0..=document.columns()).any(|column| document.wire_state(wire, column) != WireState::Classical)
        });
        if let Some(wire) = uncovered {
            return Err(QuantikzError {
                feature: "Barrier".into(),
                column: boundary + 1,
                wire: wire + 1,
                reason: "does not cover this wire, but quantikz can only draw a line over every wire; widen or delete the barrier".into(),
            });
        }
        cells[0][boundary - first].get_or_insert_with(String::new).push_str(r"\slice[style=black]{}");
        notes.push("% Barriers are drawn as black slices; quantikz has no barrier of its own.");
    }

    let widths: Vec<usize> = (0..columns + 2)
        .map(|c| cells.iter().map(|row| row[c].as_deref().unwrap_or("").chars().count()).max().unwrap_or(0))
        .collect();
    let mut out = String::new();
    out.push_str("% Generated by QCDesigner. Requires \\usepackage{quantikz} (and amsmath for \\text).\n");
    notes.sort_unstable();
    notes.dedup();
    for note in notes {
        out.push_str(note);
        out.push('\n');
    }
    if wire_types.contains(&'c') {
        let types: Vec<String> = wire_types.iter().map(char::to_string).collect();
        out.push_str(&format!("\\begin{{quantikz}}[wire types={{{}}}]\n", types.join(",")));
    } else {
        out.push_str("\\begin{quantikz}\n");
    }
    for (index, row) in cells.iter().enumerate() {
        let mut line = String::from("  ");
        for (c, cell) in row.iter().enumerate() {
            let cell = cell.as_deref().unwrap_or("");
            if c > 0 {
                line.push_str(" & ");
            }
            line.push_str(cell);
            if c + 1 < row.len() {
                line.extend(std::iter::repeat_n(' ', widths[c] - cell.chars().count()));
            }
        }
        if index + 1 < rows {
            line.push_str(r" \\");
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out.push_str("\\end{quantikz}\n");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every assignment of directions, the first of the best being kept.
    fn exhaustive(operands: &[usize], control_wires: &[usize]) -> Option<Vec<(usize, Option<isize>)>> {
        let connector = Connector::new(operands, control_wires);
        let mut best: Option<((usize, usize), Vec<(usize, Option<isize>)>)> = None;
        for mask in 0..(1u128 << control_wires.len()) {
            let Some(drawn) = connector.draw(mask) else { continue };
            let bare = drawn.iter().filter(|(_, offset)| offset.is_none()).count();
            let cost = drawn.iter().filter_map(|(_, offset)| offset.map(isize::unsigned_abs)).sum();
            if best.as_ref().is_none_or(|(c, _)| (bare, cost) < *c) {
                best = Some(((bare, cost), drawn));
            }
        }
        best.map(|(_, drawn)| drawn)
    }

    #[test]
    fn control_directions_match_the_exhaustive_search() {
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut below = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        for _ in 0..20_000 {
            let mut operands: Vec<usize> = (0..14).filter(|_| below(3) > 0).collect();
            operands.extend([14, 15]);
            let share = 1 + below(4);
            let controls: Vec<usize> = operands.iter().copied().filter(|_| below(share + 1) > 0).take(12).collect();
            assert_eq!(control_offsets(&operands, &controls), exhaustive(&operands, &controls), "{operands:?} {controls:?}");
        }
        // Every subset of controls on every set of up to seven wires.
        for operands in 1u32..128 {
            let operands: Vec<usize> = (0..7).filter(|wire| operands >> wire & 1 == 1).collect();
            for chosen in 0u32..1 << operands.len() {
                let controls: Vec<usize> = (0..operands.len()).filter(|k| chosen >> k & 1 == 1).map(|k| operands[k]).collect();
                assert_eq!(control_offsets(&operands, &controls), exhaustive(&operands, &controls), "{operands:?} {controls:?}");
            }
        }
    }

    /// Time doubled with each dot: two dozen took seconds, and a hundred never ended.
    #[test]
    fn a_hundred_dots_are_drawn_at_once() {
        let wires: Vec<usize> = (0..100).collect();
        let started = std::time::Instant::now();
        assert!(control_offsets(&wires, &wires).is_some());
        assert!(control_offsets(&wires, &wires[..99]).is_some());
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
    }
    use crate::models::{WireLabel, test_support::lock_ids};

    /// Cells of each body row, trimmed, without the `\\` row end.
    fn body(source: &str) -> Vec<Vec<String>> {
        let lines: Vec<&str> = source.lines().collect();
        let begin = lines.iter().position(|l| l.starts_with("\\begin")).unwrap();
        let end = lines.iter().position(|l| l.starts_with("\\end")).unwrap();
        lines[begin + 1..end]
            .iter()
            .map(|line| {
                let line = line.strip_prefix("  ").unwrap().trim_end().trim_end_matches(r"\\").trim_end();
                let line = format!("{line} ");
                line.split(" & ").map(|cell| cell.trim().to_string()).collect()
            })
            .collect()
    }

    fn doc(rows: usize, columns: usize) -> CircuitDocument {
        CircuitDocument::new(rows, columns).unwrap()
    }

    fn row(cells: &[&str]) -> Vec<String> {
        cells.iter().map(|c| c.to_string()).collect()
    }

    #[test]
    fn bell_circuit() {
        let _guard = lock_ids();
        let mut d = doc(2, 4);
        d.place(GateType::SingleQubit, 1, vec![0], "H").unwrap();
        d.place(GateType::CNOT, 2, vec![0, 1], "").unwrap();
        let out = export_quantikz(&d).unwrap();
        assert!(out.contains("\\begin{quantikz}") && out.trim_end().ends_with("\\end{quantikz}"));
        assert!(out.contains("QCDesigner") && out.contains("quantikz"));
        assert_eq!(body(&out), vec![
            row(&["", r"\gate{\text{H}}", r"\ctrl{1}", ""]),
            row(&["", "", r"\targ{}", ""]),
        ]);
        // Only the first row ends in \\.
        let lines: Vec<&str> = out.lines().filter(|l| l.starts_with("  ")).collect();
        assert!(lines[0].ends_with(r"\\") && !lines[1].ends_with(r"\\"));
    }

    #[test]
    fn empty_circuit_has_one_empty_column() {
        let d = doc(2, 5);
        assert_eq!(body(&export_quantikz(&d).unwrap()), vec![row(&["", "", ""]), row(&["", "", ""])]);
    }

    #[test]
    fn crops_outer_columns_but_keeps_interior_gaps() {
        let _guard = lock_ids();
        let mut d = doc(1, 8);
        d.place(GateType::SingleQubit, 2, vec![0], "A").unwrap();
        d.place(GateType::SingleQubit, 5, vec![0], "B").unwrap();
        assert_eq!(body(&export_quantikz(&d).unwrap()), vec![row(&["", r"\gate{\text{A}}", "", "", r"\gate{\text{B}}", ""])]);
    }

    #[test]
    fn controls_and_targets_use_relative_offsets_across_other_wires() {
        let _guard = lock_ids();
        let mut d = doc(5, 2);
        // Control on 0, target on 3, wires 1 and 2 crossed.
        d.place_cnot(0, vec![0, 3], 1, "").unwrap();
        // Control below target.
        d.place_cnot(1, vec![4, 2], 1, "").unwrap();
        let b = body(&export_quantikz(&d).unwrap());
        assert_eq!(b[0][1], r"\ctrl{3}");
        assert_eq!(b[1][1], "");
        assert_eq!(b[2][1], "");
        assert_eq!(b[3][1], r"\targ{}");
        assert_eq!(b[4][1], "");
        assert_eq!(b[4][2], r"\ctrl{-2}");
        assert_eq!(b[2][2], r"\targ{}");
    }

    #[test]
    fn toffoli_style_and_multiple_targets() {
        let _guard = lock_ids();
        let mut d = doc(4, 3);
        d.place_cnot(0, vec![0, 1, 2], 2, "").unwrap();
        d.place_cnot(1, vec![0, 1, 2, 3], 1, "").unwrap();
        // Controls above and below a target.
        d.place_cnot(2, vec![0, 1, 2], 2, "").unwrap();
        let b = body(&export_quantikz(&d).unwrap());
        assert_eq!([&b[0][1], &b[1][1], &b[2][1]], [r"\ctrl{1}", r"\ctrl{1}", r"\targ{}"]);
        // One control, three targets: the control reaches the farthest target.
        assert_eq!([&b[0][2], &b[1][2], &b[2][2], &b[3][2]], [r"\ctrl{3}", r"\targ{}", r"\targ{}", r"\targ{}"]);
        assert_eq!(b[3][1], "");
    }

    #[test]
    fn control_between_targets_needs_a_second_control() {
        let _guard = lock_ids();
        let mut d = doc(3, 1);
        d.place_cnot(0, vec![1, 0, 2], 1, "").unwrap();
        let err = export_quantikz(&d).unwrap_err();
        assert_eq!((err.feature.as_str(), err.column, err.wire), ("CNOT", 1, 2));
        // With controls on both outer wires and a target between, each reaches in.
        let mut d = doc(3, 1);
        d.place_cnot(0, vec![0, 2, 1], 2, "").unwrap();
        let b = body(&export_quantikz(&d).unwrap());
        assert_eq!([&b[0][1], &b[1][1], &b[2][1]], [r"\ctrl{1}", r"\targ{}", r"\ctrl{-1}"]);
    }

    #[test]
    fn two_controls_with_targets_on_both_sides_and_adjacent_targets() {
        let _guard = lock_ids();
        // Targets 0 and 1, control 2: the gap between the two targets still needs a line.
        let mut d = doc(3, 1);
        d.place_cnot(0, vec![2, 0, 1], 1, "").unwrap();
        let b = body(&export_quantikz(&d).unwrap());
        assert_eq!([&b[0][1], &b[1][1], &b[2][1]], [r"\targ{}", r"\targ{}", r"\ctrl{-2}"]);
    }

    #[test]
    fn cz_swap_and_controlled_phase() {
        let _guard = lock_ids();
        let mut d = doc(3, 3);
        d.place(GateType::CZ, 0, vec![0, 2], "").unwrap();
        d.place(GateType::Swap, 1, vec![2, 0], "").unwrap();
        d.place(GateType::ControlledPhase, 2, vec![2, 1], "\\phi").unwrap();
        let id = d.gates().last().unwrap().id();
        d.set_gate_latex(id, true);
        let b = body(&export_quantikz(&d).unwrap());
        assert_eq!([&b[0][1], &b[1][1], &b[2][1]], [r"\ctrl{2}", "", r"\control{}"]);
        assert_eq!([&b[0][2], &b[1][2], &b[2][2]], [r"\swap{2}", "", r"\targX{}"]);
        assert_eq!([&b[0][3], &b[1][3], &b[2][3]], ["", r"\gate{\phi}", r"\ctrl{-1}"]);
    }

    #[test]
    fn swap_style_is_noted_not_an_error() {
        let _guard = lock_ids();
        let mut d = doc(2, 1);
        let id = d.place(GateType::Swap, 0, vec![0, 1], "").unwrap();
        d.set_swap_style(id, SwapStyle::Crossing);
        let out = export_quantikz(&d).unwrap();
        assert!(out.contains("% SWAP"));
    }

    #[test]
    fn blocks_and_rotations_cover_consecutive_wires() {
        let _guard = lock_ids();
        let mut d = doc(5, 2);
        d.place(GateType::RZZ, 0, vec![3, 2], "R_{ZZ}").unwrap();
        d.place(GateType::MultiQubit, 1, vec![0, 2, 1], "U").unwrap();
        let b = body(&export_quantikz(&d).unwrap());
        assert_eq!(b[2][1], r"\gate[2]{\text{R\_\{ZZ\}}}");
        assert_eq!(b[3][1], "");
        assert_eq!(b[4][1], "");
        assert_eq!(b[0][2], r"\gate[3]{\text{U}}");
        assert_eq!((b[1][2].as_str(), b[2][2].as_str()), ("", ""));
        assert_eq!(b[3][2], "");
    }

    #[test]
    fn block_with_skipped_wire_is_unsupported() {
        let _guard = lock_ids();
        let mut d = doc(3, 2);
        d.place(GateType::MultiQubit, 1, vec![0, 2], "U").unwrap();
        let err = export_quantikz(&d).unwrap_err();
        assert_eq!((err.feature.as_str(), err.column, err.wire), ("Multi-qubit gate", 2, 2));
        assert!(err.to_string().contains("Multi-qubit gate at column 2, wire 2"));
    }

    #[test]
    fn escaping_latex_labels_and_empty_labels() {
        let _guard = lock_ids();
        let mut d = doc(3, 1);
        d.place(GateType::SingleQubit, 0, vec![0], r"50% & a_b #1 $x$ {y} ~^\").unwrap();
        let math = d.place(GateType::SingleQubit, 0, vec![1], r"R_x(\pi/2)").unwrap();
        d.set_gate_latex(math, true);
        d.place(GateType::SingleQubit, 0, vec![2], "").unwrap();
        let b = body(&export_quantikz(&d).unwrap());
        assert_eq!(b[0][1], r"\gate{\text{50\% \& a\_b \#1 \$x\$ \{y\} \textasciitilde{}\textasciicircum{}\textbackslash{}}}");
        assert_eq!(b[1][1], r"\gate{R_x(\pi/2)}");
        assert_eq!(b[2][1], r"\gate{}");
    }

    #[test]
    fn wire_labels() {
        let _guard = lock_ids();
        let mut d = doc(3, 1);
        d.set_wire_label(0, WireLabel { text: r"|0\rangle".into(), render_latex: true, classical: false });
        d.set_wire_label(1, WireLabel { text: "q_1".into(), render_latex: false, classical: false });
        let b = body(&export_quantikz(&d).unwrap());
        assert_eq!(b[0][0], r"\lstick{\ensuremath{|0\rangle}}");
        assert_eq!(b[1][0], r"\lstick{\text{q\_1}}");
        assert_eq!(b[2][0], "");
    }

    #[test]
    fn measurement_starts_classical_wire_after_the_meter() {
        let _guard = lock_ids();
        let mut d = doc(2, 4);
        d.place(GateType::Measurement, 1, vec![0], "").unwrap();
        // Wire 1 gets its meter and a later meter with classical output off, so
        // neither starts a classical wire. A later meter on wire 0 would now be
        // refused, since that wire is classical after its first meter.
        let off = d.place(GateType::Measurement, 1, vec![1], "").unwrap();
        d.set_classical_output(off, false);
        let later = d.place(GateType::Measurement, 2, vec![1], "").unwrap();
        d.set_classical_output(later, false);
        let b = body(&export_quantikz(&d).unwrap());
        assert_eq!(b[0], row(&["", r"\meter{}", r"\setwiretype{c}", ""]));
        assert_eq!(b[1], row(&["", r"\meter{}", r"\meter{}", ""]));
    }

    #[test]
    fn disabled_first_measurement_defers_to_the_next() {
        let _guard = lock_ids();
        let mut d = doc(1, 3);
        let first = d.place(GateType::Measurement, 0, vec![0], "").unwrap();
        d.set_classical_output(first, false);
        d.place(GateType::Measurement, 2, vec![0], "").unwrap();
        let b = body(&export_quantikz(&d).unwrap());
        assert_eq!(b[0], row(&["", r"\meter{}", "", r"\meter{}", r"\setwiretype{c}"]));
    }

    #[test]
    fn routed_result_draws_a_downward_wire_to_its_destination() {
        let _guard = lock_ids();
        let mut d = doc(3, 4);
        let measured = d.place(GateType::Measurement, 1, vec![0], "").unwrap();
        assert!(d.set_wire_classical(2, true));
        d.set_result_wire(measured, Some(2)).unwrap();
        let out = export_quantikz(&d).unwrap();
        let b = body(&out);
        // Row 0 carries the meter and the wire reaching down two rows; the
        // destination is classical from the start (declared, not switched) and
        // its cells stay empty.
        assert_eq!(b[0][1], r"\meter{}\wire[d][2]{c}");
        assert_eq!(b[2], row(&["", "", ""]));
        assert!(out.contains(r"wire types={q,q,c}"), "{out}");
    }

    #[test]
    fn routed_result_draws_an_upward_wire_to_its_destination() {
        let _guard = lock_ids();
        let mut d = doc(3, 4);
        let measured = d.place(GateType::Measurement, 1, vec![2], "").unwrap();
        assert!(d.set_wire_classical(0, true));
        d.set_result_wire(measured, Some(0)).unwrap();
        let out = export_quantikz(&d).unwrap();
        let b = body(&out);
        assert_eq!(b[2][1], r"\meter{}\wire[u][2]{c}");
        assert_eq!(b[0], row(&["", "", ""]));
        assert!(out.contains(r"wire types={c,q,q}"), "{out}");
    }

    #[test]
    fn routed_meter_without_classical_output_still_draws_the_connector() {
        let _guard = lock_ids();
        let mut d = doc(3, 4);
        let measured = d.place(GateType::Measurement, 1, vec![0], "").unwrap();
        assert!(d.set_wire_classical(2, true));
        d.set_result_wire(measured, Some(2)).unwrap();
        d.set_classical_output(measured, false);
        let b = body(&export_quantikz(&d).unwrap());
        // The routed connector is drawn regardless of the classical-output flag,
        // and the measured wire keeps its quantum label with no \setwiretype{c}.
        assert_eq!(b[0][1], r"\meter{}\wire[d][2]{c}");
        assert_eq!(b[0][2], r"");
        assert_eq!(b[2][1], "");
    }

    #[test]
    fn classical_wire_from_the_start_and_crossed_stretches() {
        let _guard = lock_ids();
        let mut d = doc(3, 3);
        d.set_wire_classical(1, true);
        d.place(GateType::CNOT, 1, vec![0, 2], "").unwrap();
        let b = body(&export_quantikz(&d).unwrap());
        assert_eq!(b[1], row(&["", "", ""]));
        assert_eq!(b[0], row(&["", r"\ctrl{2}", ""]));
        let out = export_quantikz(&d).unwrap();
        assert!(out.contains(r"\begin{quantikz}[wire types={q,c,q}]"));
    }

    #[test]
    fn cropping_keeps_classical_state_from_hidden_columns() {
        let _guard = lock_ids();
        let mut d = doc(2, 6);
        d.place(GateType::Measurement, 0, vec![0], "").unwrap();
        d.place(GateType::SingleQubit, 3, vec![1], "X").unwrap();
        let b = body(&export_quantikz(&d).unwrap());
        // Columns 0..=3 remain, the meter stays and the classical switch sits in the next cell.
        assert_eq!(b[0], row(&["", r"\meter{}", r"\setwiretype{c}", "", "", ""]));
        assert_eq!(b[1], row(&["", "", "", "", r"\gate{\text{X}}", ""]));
    }

    #[test]
    fn arrow_style_adds_a_centred_arrowhead_next_to_the_destination_and_join_does_not() {
        let _guard = lock_ids();
        // Destination two rows down: the arrow sits in the cell between.
        let mut d = doc(3, 4);
        let m = d.place(GateType::Measurement, 1, vec![0], "").unwrap();
        assert!(d.set_wire_classical(2, true));
        d.set_result_wire(m, Some(2)).unwrap();
        let b = body(&export_quantikz(&d).unwrap());
        assert_eq!(b[0][1], r"\meter{}\wire[d][2]{c}");
        assert!(b[1][1].starts_with(r"\wire[d][1][-{Stealth"), "{}", b[1][1]);
        d.set_result_style(m, crate::utils::ResultStyle::Join);
        let b = body(&export_quantikz(&d).unwrap());
        assert_eq!(b[1][1], "");
        // Adjacent destination, upward: the arrow shares the meter's cell.
        let mut d = doc(2, 4);
        let m = d.place(GateType::Measurement, 1, vec![1], "").unwrap();
        assert!(d.set_wire_classical(0, true));
        d.set_result_wire(m, Some(0)).unwrap();
        let b = body(&export_quantikz(&d).unwrap());
        assert!(b[1][1].starts_with(r"\meter{}\wire[u][1]{c}\wire[u][1][-{Stealth"), "{}", b[1][1]);
    }

    #[test]
    fn routed_result_to_a_destination_made_classical_by_an_earlier_meter() {
        let _guard = lock_ids();
        let mut d = doc(3, 4);
        // Wire 2 turns classical after the column-0 meter, so the column-1 result lands on a classical wire.
        d.place(GateType::Measurement, 0, vec![2], "").unwrap();
        let routed = d.place(GateType::Measurement, 1, vec![0], "").unwrap();
        d.set_result_wire(routed, Some(2)).unwrap();
        let out = export_quantikz(&d).unwrap();
        let b = body(&out);
        assert_eq!(b[0][2], r"\meter{}\wire[d][2]{c}");
        assert_eq!(b[2], row(&["", r"\meter{}", r"\setwiretype{c}", ""]), "{out}");
        assert!(!out.contains("wire types"), "no classical wire from the start: {out}");
    }

    fn reset_gate(d: &mut CircuitDocument, column: usize, wire: usize, label: &str) {
        let id = d.place(GateType::Reset, column, vec![wire], label).unwrap();
        d.set_gate_latex(id, true);
    }

    #[test]
    fn an_ended_wire_has_no_line_until_a_reset_restarts_it() {
        let _guard = lock_ids();
        let mut d = doc(2, 6);
        d.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let meter = d.place(GateType::Measurement, 1, vec![0], "").unwrap();
        d.set_meter_output(meter, crate::utils::MeterOutput::End);
        reset_gate(&mut d, 3, 0, r"|0\rangle");
        d.place(GateType::SingleQubit, 4, vec![0], "X").unwrap();
        let out = export_quantikz(&d).unwrap();
        assert!(!out.contains("wire types"), "{out}");
        assert_eq!(body(&out), vec![
            row(&["", r"\gate{\text{H}}", r"\meter{}", r"\setwiretype{n}", r"\lstick{\ensuremath{|0\rangle}}", r"\gate{\text{X}}\setwiretype{q}", ""]),
            row(&["", "", "", "", "", "", ""]),
        ], "{out}");
    }

    #[test]
    fn a_reset_on_a_live_wire_breaks_the_line_before_its_label() {
        let _guard = lock_ids();
        let mut d = doc(1, 4);
        d.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        reset_gate(&mut d, 1, 0, r"|+\rangle");
        d.place(GateType::SingleQubit, 2, vec![0], "X").unwrap();
        assert_eq!(body(&export_quantikz(&d).unwrap()), vec![
            row(&["", r"\gate{\text{H}}", r"\lstick{\ensuremath{|+\rangle}}\setwiretype{n}", r"\gate{\text{X}}\setwiretype{q}", ""]),
        ]);
    }

    #[test]
    fn a_trailing_end_and_a_plain_text_reset_label() {
        let _guard = lock_ids();
        let mut d = doc(1, 3);
        let id = d.place(GateType::Reset, 0, vec![0], "0").unwrap();
        assert!(!d.gate(id).unwrap().render_latex);
        let meter = d.place(GateType::Measurement, 1, vec![0], "").unwrap();
        d.set_meter_output(meter, crate::utils::MeterOutput::End);
        assert_eq!(body(&export_quantikz(&d).unwrap()), vec![
            row(&["", r"\lstick{\text{0}}\setwiretype{n}", r"\meter{}\setwiretype{q}", r"\setwiretype{n}"]),
        ]);
    }

    /// Compiles representative output when `pdflatex` and `quantikz.sty` exist.
    #[test]
    fn compiles_with_pdflatex_when_available() {
        let _guard = lock_ids();
        let kpse = std::process::Command::new("kpsewhich").arg("quantikz.sty").output();
        let has_sty = kpse.is_ok_and(|o| o.status.success() && !o.stdout.is_empty());
        let pdflatex = crate::test_circuits::find_pdflatex();
        let (true, Some(pdflatex)) = (has_sty, pdflatex) else {
            eprintln!("skipping: pdflatex or quantikz.sty not available");
            return;
        };
        let mut d = doc(6, 8);
        d.set_wire_classical(4, true);
        d.set_wire_label(0, WireLabel { text: r"|0\rangle".into(), render_latex: true, classical: false });
        d.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        d.place_cnot(1, vec![0, 1, 2], 2, "").unwrap();
        d.place(GateType::Swap, 2, vec![0, 3], "").unwrap();
        d.place(GateType::CZ, 3, vec![1, 2], "").unwrap();
        d.place(GateType::MultiQubit, 4, vec![0, 1], "U").unwrap();
        // One wire ends and restarts; another resets mid-circuit.
        let ended = d.place(GateType::Measurement, 1, vec![5], "").unwrap();
        d.set_meter_output(ended, crate::utils::MeterOutput::End);
        reset_gate(&mut d, 4, 5, r"|0\rangle");
        reset_gate(&mut d, 3, 3, r"|1\rangle");
        let measurement = d.place(GateType::Measurement, 5, vec![2], "").unwrap();
        d.set_result_wire(measurement, Some(4)).unwrap();
        let above = d.place(GateType::SingleQubit, 6, vec![0], "X").unwrap();
        d.set_condition_source(above, Some(measurement)).unwrap();
        let below = d.place(GateType::SingleQubit, 7, vec![5], "Z").unwrap();
        d.set_condition_source(below, Some(measurement)).unwrap();
        d.set_connector_label(measurement, "result_1 & 2");
        d.set_connector_label(below, r#"if "yes", [1]"#);
        let source = export_quantikz(&d).unwrap();
        assert!(source.contains(r"\ctrl[vertical wire=c]{-4}"));
        assert!(source.contains(r"\ctrl[vertical wire=c]{1}"));
        assert!(source.contains(r#"\arrow[r,phantom,"{\text{result\_1 \& 2}}" near start]"#));
        assert!(source.contains(r#"\ctrl[vertical wire=c]{1}\arrow[r,phantom"#));

        let dir = tempfile::tempdir().unwrap();
        let open = export_quantikz(&crate::test_circuits::open_controls()).unwrap();
        for (name, source) in [("open", &open), ("c", &source)] {
            let tex = format!("\\documentclass{{article}}\n\\usepackage{{quantikz}}\n\\usepackage{{amsmath}}\n\\begin{{document}}\n{source}\\end{{document}}\n");
            std::fs::write(dir.path().join(format!("{name}.tex")), tex).unwrap();
            let status = std::process::Command::new(pdflatex)
                .args(["-interaction=nonstopmode", "-halt-on-error"])
                .arg(format!("{name}.tex"))
                .current_dir(dir.path())
                .output()
                .unwrap();
            assert!(status.status.success(), "{name}: {}", String::from_utf8_lossy(&status.stdout));
        }

        if let Ok(extracted) = std::process::Command::new("pdftotext")
            .args(["c.pdf", "-"])
            .current_dir(dir.path())
            .output()
        {
            assert!(extracted.status.success());
            let text = String::from_utf8_lossy(&extracted.stdout);
            // Computer Modern may draw an underscore as a rule that text extraction omits.
            assert!(text.replace('_', " ").contains("result 1 & 2"), "{text}");
            assert!(text.contains("yes") && text.contains("[1]"), "{text}");
        }
    }

    #[test]
    fn open_controls_and_conditions_use_the_open_commands() {
        let _guard = lock_ids();
        let out = export_quantikz(&crate::test_circuits::open_controls()).unwrap();
        for wanted in [r"\octrl{1}", r"\octrl{-2}", r"\octrl{2}", r"\ocontrol{}", r"\octrl[vertical wire=c]{-3}", r"\ctrl[vertical wire=c]{-2}"] {
            assert!(out.contains(wanted), "missing {wanted} in {out}");
        }
    }

    #[test]
    fn right_hand_labels_and_braces() {
        let _guard = lock_ids();
        let mut d = doc(5, 1);
        d.set_wire_classical(4, true);
        d.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let ended = d.place(GateType::Measurement, 0, vec![3], "").unwrap();
        d.set_meter_output(ended, crate::utils::MeterOutput::End);
        d.set_end_label(LabelSide::Left, 0, 2, "in", false, None).unwrap();
        d.set_end_label(LabelSide::Right, 0, 1, r"|\psi\rangle", true, None).unwrap();
        d.set_end_label(LabelSide::Right, 2, 2, "q_2", false, None).unwrap();
        d.set_end_label(LabelSide::Right, 3, 4, "out", false, None).unwrap();
        let b = body(&export_quantikz(&d).unwrap());
        assert_eq!(b[0][0], r"\lstick[3]{\text{in}}");
        assert_eq!(b[1][0], "");
        assert_eq!(b[0][2], r"\rstick[2]{\ensuremath{|\psi\rangle}}");
        assert_eq!(b[2][2], r"\rstick{\text{q\_2}}");
        assert_eq!(b[3][2], r"\setwiretype{n}\rstick[2]{\text{out}}");

        let Some(pdflatex) = crate::test_circuits::find_pdflatex() else { return };
        let source = export_quantikz(&d).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let tex = format!("\\documentclass{{article}}\n\\usepackage{{tikz}}\\usetikzlibrary{{quantikz2}}\\usepackage{{amsmath}}\n\\begin{{document}}\n{source}\\end{{document}}\n");
        std::fs::write(dir.path().join("ends.tex"), tex).unwrap();
        let output = std::process::Command::new(pdflatex)
            .args(["-interaction=nonstopmode", "-halt-on-error", "ends.tex"])
            .current_dir(dir.path()).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    }
}
