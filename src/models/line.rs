//! Barriers and slices: dashed vertical lines on the boundaries between
//! columns. They are not gates and take no column of their own.
//!
//! Boundary `b` lies between columns `b - 1` and `b`, so 0 is before the first
//! column and `columns` is after the last. A wire holds at most one line per
//! boundary.

use std::ops::RangeInclusive;

use super::circuit_document::CircuitDocument;
use crate::utils::GateId;

/// Lines share the gates' ID space, so one selection can hold both.
pub type LineId = GateId;

/// Longest slice title.
pub const MAX_TITLE_CHARS: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// An instruction over the consecutive wires `first..=last`.
    Barrier { first: usize, last: usize },
    /// A full-height annotation with an optional title.
    Slice { title: String, latex: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    id: LineId,
    boundary: usize,
    kind: LineKind,
}

impl Line {
    pub fn id(&self) -> LineId {
        self.id
    }

    pub fn boundary(&self) -> usize {
        self.boundary
    }

    pub fn kind(&self) -> &LineKind {
        &self.kind
    }

    pub fn is_barrier(&self) -> bool {
        matches!(self.kind, LineKind::Barrier { .. })
    }

    /// The slice title, or `""`.
    pub fn title(&self) -> &str {
        match &self.kind {
            LineKind::Slice { title, .. } => title,
            LineKind::Barrier { .. } => "",
        }
    }

    pub fn latex(&self) -> bool {
        matches!(self.kind, LineKind::Slice { latex: true, .. })
    }

    /// The wires the line covers in a circuit of `rows` wires.
    pub fn wires(&self, rows: usize) -> RangeInclusive<usize> {
        match self.kind {
            LineKind::Barrier { first, last } => first..=last,
            LineKind::Slice { .. } => 0..=rows.saturating_sub(1),
        }
    }
}

/// Why a line edit was refused. The document is left unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineError {
    Clash,
    OutsideGrid,
    UnknownLine,
}

impl LineError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Clash => "There is already a line on this boundary for one of these wires.",
            Self::OutsideGrid => "That is outside the circuit.",
            Self::UnknownLine => "That line no longer exists.",
        }
    }
}

/// A title on one line, without control characters, of bounded length.
pub fn clean_title(title: &str) -> String {
    let title: String = title.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let title: String = title.trim().chars().take(MAX_TITLE_CHARS).collect();
    title.trim_end().to_string()
}

impl CircuitDocument {
    pub fn lines(&self) -> impl Iterator<Item = &Line> {
        self.lines.iter()
    }

    pub fn line(&self, id: LineId) -> Option<&Line> {
        self.lines.iter().find(|line| line.id == id)
    }

    /// Whether `id` names a gate or a line.
    pub fn has_item(&self, id: GateId) -> bool {
        self.gate(id).is_some() || self.line(id).is_some()
    }

    /// Columns that must exist to keep every gate and line.
    pub fn used_columns(&self) -> usize {
        let gates = self.gates().map(|gate| gate.column() + 1);
        gates.chain(self.lines().map(Line::boundary)).max().unwrap_or(0)
    }

    /// Whether a line of `kind` could lie on `boundary`, ignoring the line `ignore`.
    pub fn check_line(&self, boundary: usize, kind: &LineKind, ignore: Option<LineId>) -> Result<(), LineError> {
        let rows = self.rows();
        let (first, last) = match *kind {
            LineKind::Barrier { first, last } => (first, last),
            LineKind::Slice { .. } => (0, rows - 1),
        };
        if first > last || last >= rows || !Self::supports_grid(rows, boundary.max(1)) {
            return Err(LineError::OutsideGrid);
        }
        let clash = self.lines.iter().filter(|line| line.boundary == boundary && Some(line.id) != ignore).any(|line| {
            let wires = line.wires(rows);
            *wires.start() <= last && first <= *wires.end()
        });
        if clash { Err(LineError::Clash) } else { Ok(()) }
    }

    /// Add a line, widening the grid to reach its boundary.
    pub fn add_line(&mut self, boundary: usize, kind: LineKind) -> Result<LineId, LineError> {
        let kind = cleaned(kind);
        self.check_line(boundary, &kind, None)?;
        self.grow_columns(boundary);
        let id = LineId::next();
        self.lines.push(Line { id, boundary, kind });
        Ok(id)
    }

    /// Move or change a line, keeping its ID.
    pub fn set_line(&mut self, id: LineId, boundary: usize, kind: LineKind) -> Result<(), LineError> {
        let kind = cleaned(kind);
        self.line(id).ok_or(LineError::UnknownLine)?;
        self.check_line(boundary, &kind, Some(id))?;
        self.grow_columns(boundary);
        if let Some(line) = self.lines.iter_mut().find(|line| line.id == id) {
            line.boundary = boundary;
            line.kind = kind;
        }
        Ok(())
    }

    pub fn remove_line(&mut self, id: LineId) -> bool {
        let before = self.lines.len();
        self.lines.retain(|line| line.id != id);
        self.lines.len() != before
    }

    /// Whether a barrier lies wholly on the wires that `rows` would remove.
    pub(crate) fn barrier_below(&self, rows: usize) -> bool {
        self.lines.iter().any(|line| matches!(line.kind, LineKind::Barrier { first, .. } if first >= rows))
    }

    /// Fit barriers to a change from `old` wires to `new`: a full-height one stays
    /// full height, and others are cut at the last wire.
    pub(super) fn resize_barriers(&mut self, old: usize, new: usize) {
        for line in &mut self.lines {
            if let LineKind::Barrier { first, last } = &mut line.kind {
                *last = if *first == 0 && *last + 1 == old { new - 1 } else { (*last).min(new - 1) };
            }
        }
    }

    /// Each boundary that holds a barrier, in order, with the wires its barriers
    /// cover. Barriers on one boundary are one step in code.
    pub fn barrier_steps(&self) -> Vec<(usize, Vec<usize>)> {
        let mut steps = std::collections::BTreeMap::<usize, Vec<usize>>::new();
        for line in self.lines.iter().filter(|line| line.is_barrier()) {
            steps.entry(line.boundary).or_default().extend(line.wires(self.rows()));
        }
        steps.into_iter().map(|(boundary, mut wires)| {
            wires.sort_unstable();
            (boundary, wires)
        }).collect()
    }
}

fn cleaned(kind: LineKind) -> LineKind {
    match kind {
        LineKind::Slice { title, latex } => LineKind::Slice { title: clean_title(&title), latex },
        barrier => barrier,
    }
}

#[cfg(test)]
#[path = "line_tests.rs"]
mod tests;
