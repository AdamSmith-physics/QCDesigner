//! Editing barriers and slices. Each change is one undo step.

use gpui_kit::App;

use super::Circuit;
use crate::models::{Line, LineId, LineKind};

pub const NO_PLACE: &str = "Select an empty cell or a gate first.";
pub const BOUNDARY_TAKEN: &str = "There is already a line on the boundary after that column.";

impl Circuit {
    /// The selected line when it is the only thing selected.
    pub fn selected_line(&self) -> Option<&Line> {
        self.document.line(self.editor.selected()?)
    }

    pub fn selection_has_line(&self) -> bool {
        self.editor.selection().iter().any(|&id| self.document.line(id).is_some())
    }

    /// Where a new line would go: after the marked cell's or the selected gate's column.
    fn new_line_boundary(&self) -> Option<usize> {
        let column = self.editor.pending().map(|cell| cell.column).or_else(|| self.selected_gate().map(|gate| gate.column()));
        column.map(|column| column + 1)
    }

    fn new_line_kind(&self, barrier: bool) -> LineKind {
        if barrier {
            LineKind::Barrier { first: 0, last: self.document.rows() - 1 }
        } else {
            LineKind::Slice { title: String::new(), latex: false }
        }
    }

    /// A barrier over the run of wires free on `boundary` that holds the marked
    /// cell or the selected gate's top wire, else the first free run. `None`
    /// when every wire is taken.
    fn free_barrier(&self, boundary: usize) -> Option<LineKind> {
        let rows = self.document.rows();
        let mut free = vec![true; rows];
        for line in self.document.lines().filter(|line| line.boundary() == boundary) {
            line.wires(rows).for_each(|wire| free[wire] = false);
        }
        let wanted = self.editor.pending().map(|cell| cell.row).or_else(|| self.selected_gate().map(|gate| *gate.span().start()));
        let first = match wanted.filter(|&wire| free.get(wire) == Some(&true)) {
            Some(wire) => (0..wire).rev().take_while(|&above| free[above]).last().unwrap_or(wire),
            None => free.iter().position(|&is_free| is_free)?,
        };
        let last = (first..rows).take_while(|&wire| free[wire]).last()?;
        Some(LineKind::Barrier { first, last })
    }

    /// Why a barrier or slice can't be added now, or `None` when it can.
    pub fn line_unavailable_reason(&self, barrier: bool) -> Option<&'static str> {
        let Some(boundary) = self.new_line_boundary() else { return Some(NO_PLACE) };
        let kind = if barrier { self.free_barrier(boundary) } else { Some(self.new_line_kind(false)) };
        let fits = kind.is_some_and(|kind| self.document.check_line(boundary, &kind, None).is_ok());
        (!fits).then_some(BOUNDARY_TAKEN)
    }

    /// Add a barrier over the free wires or an untitled slice, and select it.
    pub fn add_line(&mut self, barrier: bool, cx: &mut App) {
        let Some(boundary) = self.new_line_boundary() else { return };
        let Some(kind) = (if barrier { self.free_barrier(boundary) } else { Some(self.new_line_kind(false)) }) else {
            self.operand_notice = Some(BOUNDARY_TAKEN.into());
            return;
        };
        let before = self.document.clone();
        match self.document.add_line(boundary, kind) {
            Ok(id) => {
                self.record(before);
                self.editor.select(&self.document, id);
                self.selection_changed();
                self.resize_notice = None;
                self.sync_labels(cx);
            }
            Err(error) => self.operand_notice = Some(error.message().into()),
        }
    }

    /// Select a line (Shift-click toggles it) as for a gate.
    pub fn click_line(&mut self, id: LineId, toggle: bool) {
        if toggle { self.toggle_gate(id) } else { self.select_gate(id) }
    }

    fn change_selected_line(&mut self, change: impl FnOnce(usize, LineKind) -> Option<(usize, LineKind)>, cx: &mut App) {
        let Some((id, boundary, kind)) = self.selected_line().map(|line| (line.id(), line.boundary(), line.kind().clone())) else { return };
        let Some((boundary, kind)) = change(boundary, kind) else { return };
        let before = self.document.clone();
        match self.document.set_line(id, boundary, kind) {
            Ok(()) => {
                self.operand_notice = None;
                if self.document != before {
                    self.record(before);
                    self.sync_labels(cx);
                }
            }
            Err(error) => self.operand_notice = Some(error.message().into()),
        }
    }

    /// Turn the selected line into a barrier over every wire, or into a slice.
    pub fn set_line_barrier(&mut self, barrier: bool, cx: &mut App) {
        let kind = self.new_line_kind(barrier);
        self.change_selected_line(|boundary, old| {
            (matches!(old, LineKind::Barrier { .. }) != barrier).then_some((boundary, kind))
        }, cx);
    }

    /// Set a barrier's first or last wire. The other end follows when they would cross.
    pub fn set_barrier_end(&mut self, wire: usize, is_first: bool, cx: &mut App) {
        self.change_selected_line(|boundary, kind| match kind {
            LineKind::Barrier { first, last } => {
                let (first, last) = if is_first { (wire, last.max(wire)) } else { (first.min(wire), wire) };
                Some((boundary, LineKind::Barrier { first, last }))
            }
            LineKind::Slice { .. } => None,
        }, cx);
    }

    pub fn set_slice_title(&mut self, title: &str, cx: &mut App) {
        let title = title.to_string();
        self.change_selected_line(|boundary, kind| match kind {
            LineKind::Slice { latex, .. } => Some((boundary, LineKind::Slice { title, latex })),
            LineKind::Barrier { .. } => None,
        }, cx);
    }

    pub fn set_slice_latex(&mut self, latex: bool, cx: &mut App) {
        self.change_selected_line(|boundary, kind| match kind {
            LineKind::Slice { title, .. } => Some((boundary, LineKind::Slice { title, latex })),
            LineKind::Barrier { .. } => None,
        }, cx);
    }

    /// Move the selected line one boundary left or right.
    pub fn move_line(&mut self, right: bool, cx: &mut App) {
        self.change_selected_line(|boundary, kind| {
            let boundary = if right { boundary.checked_add(1) } else { boundary.checked_sub(1) };
            boundary.map(|boundary| (boundary, kind))
        }, cx);
    }

    pub(super) fn remove_line(&mut self, id: LineId) {
        let before = self.document.clone();
        if self.document.remove_line(id) {
            self.record(before);
            self.labels.remove(&id);
            self.resize_notice = None;
            self.operand_notice = None;
        }
    }
}

#[cfg(test)]
#[path = "lines_tests.rs"]
mod tests;
