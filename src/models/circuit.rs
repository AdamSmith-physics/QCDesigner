use gpui_kit::{App, AppContext, Entity, SharedString};
use std::collections::HashMap;
use std::ops::{Deref, DerefMut, RangeInclusive};

use super::circuit_document::CircuitDocument;
use super::LabelSide;
use super::editor_state::EditorState;
use super::history::History;
use crate::components::LatexLabel;
use super::circuit_document::PlacementError;
mod lines;

use crate::models::{Clipboard, CnotRole, Gate, GridGeometry, PasteError, PixelRect, RenderSettings, marquee_selection};
use crate::utils::defaults::render_settings::GATE_LABEL_FONT_SIZE;
use crate::utils::{ConnectionStyle, Coordinate, GateId, GateType, GatePreset, MeterOutput, ResultStyle, SwapStyle, WireState, constants::{gate_button, gate_selector}};

/// Editor session for one circuit document.
#[derive(Default)]
pub struct Circuit {
    document: CircuitDocument,
    labels: HashMap<GateId, Entity<LatexLabel>>,
    editor: EditorState,
    resize_notice: Option<SharedString>,
    /// Why the last operand change for the selected gate was rejected.
    operand_notice: Option<SharedString>,
    selection_epoch: u64,
    history: History,
    /// Gate whose label edit is still open; further label edits on it join
    /// the same undo step until `commit_edit` or another action closes it.
    open_label_edit: Option<GateId>,
    /// Counts documents swapped in by `replace_document` (not edits, undo or redo), so
    /// views can reset per-document view state such as zoom.
    document_generation: u64,
    /// Copied gates for Paste. Kept across documents so gates can move between files.
    clipboard: Option<Clipboard>,
}

/// What a clipboard action tells the user: `Ok` carries an optional remark about
/// a successful action, `Err` why nothing was done.
pub type ClipboardOutcome = Result<Option<String>, String>;

/// Mutable access to figure geometry. Dropping it records one undo step for
/// changes. Font-size changes go through Circuit so the label cache is refreshed.
pub struct RenderSettingsEdit<'a> {
    circuit: &'a mut Circuit,
    before: Option<CircuitDocument>,
}

impl Deref for RenderSettingsEdit<'_> {
    type Target = RenderSettings;

    fn deref(&self) -> &RenderSettings {
        &self.circuit.document.render_settings
    }
}

impl DerefMut for RenderSettingsEdit<'_> {
    fn deref_mut(&mut self) -> &mut RenderSettings {
        &mut self.circuit.document.render_settings
    }
}

impl Drop for RenderSettingsEdit<'_> {
    fn drop(&mut self) {
        if let Some(before) = self.before.take() {
            let settings = &mut self.circuit.document.render_settings;
            // An edit can replace the whole value through DerefMut.
            settings.set_gate_label_font_size(before.render_settings.gate_label_font_size());
            if before.render_settings != *settings {
                self.circuit.record(before);
            }
        }
    }
}

/// Cached constraints for one inspector render. The document validates edits
/// again when they are applied.
pub struct CnotRoleChoices {
    roles: Vec<Option<CnotRole>>,
    control_count: usize,
    target_count: usize,
    available: RangeInclusive<usize>,
}

impl CnotRoleChoices {
    pub fn roles(&self) -> &[Option<CnotRole>] {
        &self.roles
    }

    /// Why the wire's button is unavailable. A required wire is excluded because
    /// it is shown selected rather than disabled.
    pub fn disabled_reason(&self, wire: usize, role: CnotRole, multiple: bool) -> Option<SharedString> {
        if self.is_required(wire, role, multiple) {
            return None;
        }
        self.check(wire, role, multiple).err().map(Circuit::operand_error_text)
    }

    /// A role's only wire in multiple mode stays selected but cannot be removed.
    pub fn is_required(&self, wire: usize, role: CnotRole, multiple: bool) -> bool {
        multiple && self.roles.get(wire) == Some(&Some(role)) && self.count(role) == 1
    }

    fn count(&self, role: CnotRole) -> usize {
        match role {
            CnotRole::Control => self.control_count,
            CnotRole::Target => self.target_count,
        }
    }

    fn check(&self, wire: usize, role: CnotRole, multiple: bool) -> Result<(), PlacementError> {
        let current = *self.roles.get(wire).ok_or(PlacementError::OutsideGrid)?;
        let (count, other_count) = match role {
            CnotRole::Control => (self.control_count, self.target_count),
            CnotRole::Target => (self.target_count, self.control_count),
        };

        if !multiple && count != 1 {
            return Err(PlacementError::WrongOperandCount);
        }
        if current == Some(role) {
            return if multiple && count == 1 {
                Err(PlacementError::MissingCnotRole)
            } else {
                Ok(())
            };
        }
        if current.is_some() {
            return if multiple {
                if other_count == 1 { Err(PlacementError::MissingCnotRole) } else { Ok(()) }
            } else if other_count == 1 {
                Ok(()) // Swap the two sole operands.
            } else {
                Err(PlacementError::RepeatedOperand)
            };
        }
        if !self.available.contains(&wire) {
            return Err(PlacementError::Occupied);
        }
        Ok(())
    }
}

impl Circuit {
    pub fn document(&self) -> &CircuitDocument {
        &self.document
    }

    /// Changes whenever a different document is opened; unchanged by edits, undo and redo.
    pub fn document_generation(&self) -> u64 {
        self.document_generation
    }

    /// Replace the document (opening a project or starting a new circuit) and
    /// reset history.
    pub fn replace_document(&mut self, document: CircuitDocument, cx: &mut App) {
        let math_font = document.math_font().to_string();
        let font_size = document.render_settings.gate_label_font_size();
        self.labels = document
            .gates()
            .map(|gate| (gate.id(), Self::label_entity(gate, font_size, &math_font, cx)))
            .collect();
        for line in document.lines() {
            self.labels.insert(line.id(), Self::title_entity(line, font_size, &math_font, cx));
        }
        let mut document = document;
        document.fit_columns();
        self.document = document;
        self.document_generation += 1;
        self.editor.clear();
        self.resize_notice = None;
        self.operand_notice = None;
        self.history.clear();
        self.open_label_edit = None;
    }

    /// Apply a change to the document as one undo step, for tests.
    #[cfg(test)]
    pub(crate) fn edit(&mut self, change: impl FnOnce(&mut CircuitDocument)) {
        let before = self.document.clone();
        change(&mut self.document);
        if self.document != before {
            self.record(before);
        }
    }

    #[cfg(test)]
    pub(crate) fn undo_steps(&self) -> usize {
        self.history.undo_len()
    }

    fn record(&mut self, before: CircuitDocument) {
        // Width follows content and belongs to the same undo step as the edit.
        self.document.fit_columns();
        self.editor.reconcile(&self.document);
        self.history.record(before);
        self.open_label_edit = None;
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Close the open label edit so the next one becomes its own undo step.
    pub fn commit_edit(&mut self) {
        self.open_label_edit = None;
    }

    pub fn undo(&mut self, cx: &mut App) -> bool {
        let restored = self.restore(true);
        if restored {
            self.sync_labels(cx);
        }
        restored
    }

    pub fn redo(&mut self, cx: &mut App) -> bool {
        let restored = self.restore(false);
        if restored {
            self.sync_labels(cx);
        }
        restored
    }

    fn restore(&mut self, undo: bool) -> bool {
        let current = self.document.clone();
        let target = if undo { self.history.undo(current) } else { self.history.redo(current) };
        let Some(document) = target else { return false };
        self.document = document;
        self.editor.reconcile(&self.document);
        self.open_label_edit = None;
        self.resize_notice = None;
        self.operand_notice = None;
        true
    }

    /// Bring the label cache in line with the document: keep entities for
    /// gates that remain, refresh their text and create any that are missing.
    fn sync_labels(&mut self, cx: &mut App) {
        let mut labels = std::mem::take(&mut self.labels);
        let font_size = self.document.render_settings.gate_label_font_size();
        let math_font = self.document.math_font().to_string();
        let titles: Vec<_> = self.document.lines().map(|line| {
            let size = if line.latex() { font_size } else { GATE_LABEL_FONT_SIZE };
            let entity = match labels.remove(&line.id()) {
                Some(entity) => {
                    let text = SharedString::from(line.title().to_string());
                    entity.update(cx, |label, cx| label.set_source(text, size, math_font.clone(), cx));
                    entity
                }
                None => Self::title_entity(line, font_size, &math_font, cx),
            };
            (line.id(), entity)
        }).collect();
        self.labels = self
            .document
            .gates()
            .map(|gate| {
                let entity = match labels.remove(&gate.id()) {
                    Some(entity) => {
                        let text = SharedString::from(gate.label.clone());
                        let size = Self::label_font_size(gate, font_size);
                        entity.update(cx, |label, cx| label.set_source(text, size, math_font.clone(), cx));
                        entity
                    }
                    None => Self::label_entity(gate, font_size, &math_font, cx),
                };
                (gate.id(), entity)
            })
            .chain(titles)
            .collect();
    }

    /// The label cache also holds each line's title, under the line's ID.
    fn title_entity(line: &crate::models::Line, font_size: f32, math_font: &str, cx: &mut App) -> Entity<LatexLabel> {
        // Only LaTeX titles are compiled at their real size, as for gate labels.
        let size = if line.latex() { font_size } else { GATE_LABEL_FONT_SIZE };
        let title = line.title().to_string();
        cx.new(|_| LatexLabel::new(title, size, math_font.to_string(), gate_button::BUTTON_FG))
    }

    fn label_entity(gate: &Gate, font_size: f32, math_font: &str, cx: &mut App) -> Entity<LatexLabel> {
        let size = Self::label_font_size(gate, font_size);
        cx.new(|_| LatexLabel::new(gate.label.clone(), size, math_font.to_string(), gate_button::BUTTON_FG))
    }

    fn label_font_size(gate: &Gate, font_size: f32) -> f32 {
        if gate.render_latex && crate::layout::has_gate_label(gate) {
            font_size
        } else {
            GATE_LABEL_FONT_SIZE
        }
    }

    pub fn set_gate_label_font_size(&mut self, size: f32, cx: &mut App) {
        let mut settings = self.document.render_settings;
        settings.set_gate_label_font_size(size);
        if settings != self.document.render_settings {
            let before = self.document.clone();
            self.document.render_settings = settings;
            self.record(before);
            self.sync_labels(cx);
        }
    }

    /// Sets the circuit name as one undo step. Returns whether it changed.
    pub fn set_name(&mut self, name: &str) -> bool {
        let before = self.document.clone();
        let changed = self.document.set_name(name);
        if changed {
            self.record(before);
        }
        changed
    }

    pub fn set_text_font(&mut self, name: &str, cx: &mut App) {
        let before = self.document.clone();
        if self.document.set_text_font(name) {
            self.record(before);
            self.sync_labels(cx);
        }
    }

    /// Sets the math font for LaTeX labels as one undo step. Every LaTeX label
    /// is recompiled with the new font, because the label cache is keyed on it.
    pub fn set_math_font(&mut self, name: &str, cx: &mut App) {
        let before = self.document.clone();
        if self.document.set_math_font(name) {
            self.record(before);
            self.sync_labels(cx);
        }
    }

    pub fn render_settings_mut(&mut self) -> RenderSettingsEdit<'_> {
        let before = Some(self.document.clone());
        RenderSettingsEdit { circuit: self, before }
    }

    /// Place `preset` at the pending cell, select the new gate and clear the
    /// pending cell. Does nothing when there is no pending cell or no legal placement.
    ///
    /// This is the only placement path, so every gate gets a label entity here,
    /// including a CNOT whose label is never shown.
    pub fn place_at_pending(&mut self, preset: &GatePreset, cx: &mut App) {
        if let Some(id) = self.place_pending_preset(preset) {
            let gate = self.document.gate(id).unwrap();
            let font_size = self.document.render_settings.gate_label_font_size();
            let math_font = self.document.math_font().to_string();
            self.labels.insert(id, Self::label_entity(gate, font_size, &math_font, cx));
        }
    }

    fn place_pending_preset(&mut self, preset: &GatePreset) -> Option<GateId> {
        self.place_pending(preset.operation.clone(), preset.label, preset.render_latex)
    }

    #[cfg(test)]
    fn place_pending_gate(&mut self, operation: GateType, label: &str) -> Option<GateId> {
        self.place_pending(operation, label, false)
    }

    fn place_pending(
        &mut self,
        operation: GateType,
        label: &str,
        render_latex: bool,
    ) -> Option<GateId> {
        let before = self.document.clone();
        let id = self.editor.place_at_pending(&mut self.document, operation, label)?;
        self.document.set_gate_latex(id, render_latex);
        self.record(before);
        self.selection_epoch += 1;
        self.resize_notice = None;
        self.operand_notice = None;
        Some(id)
    }

    pub fn remove_gate(&mut self, id: GateId) {
        if self.document.line(id).is_some() {
            return self.remove_line(id);
        }
        if let Some(reason) = self.document.removal_blocker(id) {
            self.operand_notice = Some(reason.into());
            return;
        }
        let before = self.document.clone();
        if self.editor.remove(&mut self.document, id).is_some() {
            self.record(before);
            self.labels.remove(&id);
            self.resize_notice = None;
            self.operand_notice = None;
        }
    }

    /// Delete every selected gate as one undo step. One selected gate keeps the
    /// inline explanation when it cannot be removed; several report in the result.
    pub fn remove_selected_gate(&mut self) -> ClipboardOutcome {
        match self.editor.selection() {
            [] => Ok(None),
            [id] => {
                let id = *id;
                self.remove_gate(id);
                Ok(None)
            }
            _ => self.delete_selection().map(|_| None),
        }
    }

    fn delete_selection(&mut self) -> Result<(), String> {
        let ids = self.editor.selection().to_vec();
        let before = self.document.clone();
        if let Err(reason) = self.document.remove_many(&ids) {
            self.document = before;
            return Err(reason.to_string());
        }
        self.record(before);
        for id in &ids {
            self.labels.remove(id);
        }
        self.resize_notice = None;
        self.operand_notice = None;
        Ok(())
    }

    /// Copy the selected gates; with nothing selected, does nothing.
    pub fn copy_selection(&mut self) -> ClipboardOutcome {
        if let Some(clipboard) = Clipboard::capture(&self.document, self.editor.selection()) {
            self.clipboard = Some(clipboard);
        }
        Ok(None)
    }

    /// Copy then delete the selected gates, as one undo step. If the deletion is
    /// refused the clipboard keeps its previous contents.
    pub fn cut_selection(&mut self) -> ClipboardOutcome {
        let Some(clipboard) = Clipboard::capture(&self.document, self.editor.selection()) else { return Ok(None) };
        self.delete_selection()?;
        self.clipboard = Some(clipboard);
        Ok(None)
    }

    pub fn has_clipboard(&self) -> bool {
        self.clipboard.is_some()
    }

    /// Paste the copied gates with their top-left at the pending cell. Without one,
    /// at the first free place right of the selection, or right of all the gates.
    /// The pasted gates become the selection.
    pub fn paste_clipboard(&mut self, cx: &mut App) -> ClipboardOutcome {
        let outcome = self.paste_gates();
        if outcome.is_ok() {
            self.sync_labels(cx);
        }
        outcome
    }

    fn paste_gates(&mut self) -> ClipboardOutcome {
        let Some(clipboard) = self.clipboard.clone() else {
            return Err("Nothing to paste. Copy or cut some gates first.".into());
        };
        let result = match self.editor.pending() {
            Some(origin) => clipboard.paste(&self.document, origin),
            None => {
                let (row, column) = self.default_paste_position(Some(&clipboard));
                clipboard.paste_in_free_space(&self.document, row, column)
            }
        };
        self.apply_paste(result)
    }

    /// Copy the selected gates to the first free place right of them. Leaves the clipboard alone.
    pub fn duplicate_selection(&mut self, cx: &mut App) -> ClipboardOutcome {
        let outcome = self.duplicate_gates();
        if outcome.is_ok() {
            self.sync_labels(cx);
        }
        outcome
    }

    fn duplicate_gates(&mut self) -> ClipboardOutcome {
        let Some(clipboard) = Clipboard::capture(&self.document, self.editor.selection()) else { return Ok(None) };
        let (_, column) = self.default_paste_position(Some(&clipboard));
        // A duplicate keeps to the wires it came from.
        let row = clipboard.origin_row();
        let result = clipboard.paste_in_free_space(&self.document, row, column);
        self.apply_paste(result)
    }

    /// Top row and first column right of the selection, or of the whole circuit
    /// if nothing is selected. With nothing selected, a pasted block keeps the
    /// row it was copied from. Lines copied alone go on the boundary after the
    /// column given.
    fn default_paste_position(&self, clipboard: Option<&Clipboard>) -> (usize, usize) {
        let gates = || self.editor.selection().iter().filter_map(|&id| self.document.gate(id));
        let lines = || self.editor.selection().iter().filter_map(|&id| self.document.line(id));
        let only_lines = clipboard.is_some_and(Clipboard::only_lines);
        let kept_row = || clipboard.map_or(0, |clip| clip.origin_row().min(self.document.rows().saturating_sub(clip.rows())));
        let row = gates().map(|gate| *gate.span().start()).min().unwrap_or_else(kept_row);
        if gates().next().is_none() && lines().next().is_none() {
            let used = self.document.used_columns();
            return (row, if only_lines { used.saturating_sub(1) } else { used });
        }
        let after_gates = gates().map(|gate| gate.column() + usize::from(!only_lines));
        let column = after_gates.chain(lines().map(|line| line.boundary())).max().unwrap_or(0);
        (row, column)
    }

    /// Swap in a paste's document as one undo step and select the new gates. Label
    /// entities for them are made by `sync_labels` afterwards.
    fn apply_paste(&mut self, result: Result<crate::models::Pasted, PasteError>) -> ClipboardOutcome {
        let pasted = result.map_err(|error| error.message())?;
        let note = pasted.dropped_note();
        let before = self.document.clone();
        self.document = pasted.document;
        self.record(before);
        self.editor.select_many(&self.document, &pasted.ids, false);
        self.selection_epoch += 1;
        self.resize_notice = None;
        self.operand_notice = None;
        Ok(note)
    }

    /// What the pending cell's wire holds there, when a cell is pending. Gates
    /// can't go on a classical wire, or on one that has ended until a Reset.
    pub fn pending_wire_state(&self) -> Option<WireState> {
        self.editor.pending().map(|cell| self.document.wire_state(cell.row, cell.column))
    }

    pub fn pending_cell(&self) -> Option<Coordinate> {
        self.editor.pending()
    }

    pub fn click_empty_cell(&mut self, cell: Coordinate) {
        self.editor.click_empty_cell(cell);
    }

    pub fn select_gate(&mut self, id: GateId) {
        if self.editor.select(&self.document, id) {
            self.selection_changed();
        }
    }

    fn selection_changed(&mut self) {
        self.open_label_edit = None;
        self.selection_epoch += 1;
        self.operand_notice = None;
    }

    /// Shift-click: add the gate to the selection, or remove it from it.
    pub fn toggle_gate(&mut self, id: GateId) {
        if self.editor.toggle(&self.document, id) {
            self.selection_changed();
        }
    }

    /// Select the gates wholly inside a marquee, replacing the selection or, when
    /// `additive`, joining it. An empty marquee clears a replaced selection.
    pub fn select_in_marquee(&mut self, geometry: &GridGeometry, rect: PixelRect, additive: bool) {
        let ids = marquee_selection(&self.document, geometry, rect);
        if ids.is_empty() {
            // An empty marquee replaces the selection with nothing; an additive one does nothing.
            if !additive {
                self.clear_selection();
            }
        } else {
            self.editor.select_many(&self.document, &ids, additive);
            self.selection_changed();
        }
    }

    pub fn select_all(&mut self) {
        self.editor.select_all(&self.document);
        self.selection_changed();
    }

    pub fn selection_count(&self) -> usize {
        self.editor.selection().len()
    }

    /// Clear both the gate selection and the pending cell.
    pub fn clear_selection(&mut self) {
        self.open_label_edit = None;
        self.editor.clear();
        self.operand_notice = None;
    }

    /// Why a CNOT can't be placed at the pending cell, or `None` when it can
    /// (or when there is no pending cell).
    pub fn cnot_unavailable_reason(&self) -> Option<&'static str> {
        let cell = self.editor.pending()?;
        self.document
            .cnot_target(cell)
            .is_none()
            .then_some(gate_selector::CNOT_UNAVAILABLE)
    }

    /// Why a SWAP can't be placed at the pending cell, or `None` when it can
    /// (or when there is no pending cell).
    pub fn swap_unavailable_reason(&self) -> Option<&'static str> {
        self.pair_unavailable_reason(&GateType::Swap)
    }

    /// Why a two-wire gate (SWAP, CZ, controlled phase) can't be placed at the
    /// pending cell, or `None` when it can (or when there is no pending cell).
    pub fn pair_unavailable_reason(&self, operation: &GateType) -> Option<&'static str> {
        let cell = self.editor.pending()?;
        self.document.pair_partner(operation, cell).is_none().then_some(match operation {
            GateType::CZ => gate_selector::CZ_UNAVAILABLE,
            GateType::ControlledPhase => gate_selector::CONTROLLED_PHASE_UNAVAILABLE,
            GateType::RXX | GateType::RYY | GateType::RZZ => gate_selector::INTERACTION_UNAVAILABLE,
            _ => gate_selector::SWAP_UNAVAILABLE,
        })
    }

    pub fn block_unavailable_reason(&self) -> Option<&'static str> {
        let cell = self.editor.pending()?;
        self.document.block_partner(cell).is_none().then_some(gate_selector::BLOCK_UNAVAILABLE)
    }

    pub fn block_wire_choices(&self) -> Option<Vec<bool>> {
        let gate = self.selected_gate().filter(|g| *g.operation() == GateType::MultiQubit)?;
        let span = gate.span();
        let mut start = 0;
        let mut end = self.document.rows() - 1;
        for other in self.document.gates().filter(|other| other.id() != gate.id() && other.column() == gate.column()) {
            let other_span = self.document.gate_span(other);
            if other_span.end() < span.start() {
                start = start.max(other_span.end() + 1);
            } else if other_span.start() > span.end() {
                end = end.min(other_span.start() - 1);
            }
        }
        let mut available = vec![false; self.document.rows()];
        available[start..=end].fill(true);
        Some(available)
    }

    /// Why the selected conditioned block cannot also connect to `wire`.
    pub fn block_wire_condition_reason(&self, wire: usize) -> Option<SharedString> {
        let gate = self.selected_gate().filter(|g| *g.operation() == GateType::MultiQubit)?;
        if gate.condition_source().is_none() && gate.added_controls().is_empty() {
            return None;
        }
        if gate.operands().contains(&wire) {
            return None;
        }
        let mut operands = gate.operands().to_vec();
        operands.push(wire);
        operands.sort_unstable();
        self.document.check_operands(gate.id(), &operands, 0).err().map(Self::operand_error_text)
    }

    pub fn pick_selected_block_wire(&mut self, wire: usize) {
        let Some(gate) = self.selected_gate().filter(|g| *g.operation() == GateType::MultiQubit) else { return };
        let mut operands = gate.operands().to_vec();
        if operands.contains(&wire) {
            if operands.len() <= 2 { self.operand_notice = Some("A block must connect at least two wires.".into()); return; }
            operands.retain(|&w| w != wire);
        } else {
            let Some(choices) = self.block_wire_choices() else { return };
            if wire >= choices.len() || !choices[wire] { self.operand_notice = Some(Self::operand_error_text(PlacementError::Occupied)); return; }
            operands.push(wire);
            operands.sort_unstable();
        }
        self.set_selected_operands(operands, 0);
    }

    pub fn operand_notice(&self) -> Option<&SharedString> {
        self.operand_notice.as_ref()
    }

    /// Reassign the selected gate's ordered operands. A rejected change keeps
    /// the gate unchanged and records an explanation in `operand_notice`.
    fn set_selected_operands(&mut self, operands: Vec<usize>, control_count: usize) {
        let Some(id) = self.editor.selected() else { return };
        let before = self.document.clone();
        let operands_copy = operands.clone();
        let result = self.document.set_operands(id, operands, control_count);
        if result.is_ok() && self.document != before {
            self.record(before);
        }
        self.operand_notice = result.err().map(|error| {
            // A move that strands other gates gets the specific reason.
            let reason = matches!(error, PlacementError::InactiveWire | PlacementError::ClassicalWire | PlacementError::NotClassicalWire)
                .then(|| self.document.move_blocker(id, &operands_copy))
                .flatten();
            reason.map_or_else(|| Self::operand_error_text(error), Into::into)
        });
    }

    fn operand_error_text(error: PlacementError) -> SharedString {
        match error {
            PlacementError::MissingCnotRole => {
                "Keep at least one control and one target wire.".into()
            }
            PlacementError::RepeatedOperand => "Control and target must be on different wires.".into(),
            PlacementError::OutsideGrid => "That wire is outside the circuit.".into(),
            PlacementError::ClassicalWire => "That wire is classical, so gates can't go on it.".into(),
            PlacementError::InactiveWire => "That wire has ended. Restart it with a Reset first.".into(),
            PlacementError::NotClassicalWire => "Results can only be sent to a classical wire.".into(),
            PlacementError::CoveredConditionWire => "The gate's box would cover the condition's classical wire.".into(),
            PlacementError::CrossingSwapCondition => {
                "Crossing wires have no line at a classical wire between them. Use the cross style or another wire.".into()
            }
            PlacementError::ControlOnOperand => "That wire holds a control of this gate. Remove the control first.".into(),
            PlacementError::CoveredControlWire => "The gate's box would cover the control's wire.".into(),
            PlacementError::CrossingSwapControl => {
                "Crossing wires have no line at a control wire between them. Use the cross style or another wire.".into()
            }
            PlacementError::UsedMeasurementResult => "Clear the dependent gate’s measurement condition first.".into(),
            PlacementError::InvalidConditionSource => "Choose an earlier measurement routed to a classical wire.".into(),
            PlacementError::Occupied => {
                "That would cross another gate in this column. Move or delete it first.".into()
            }
            PlacementError::WrongOperandCount | PlacementError::UnknownGate => {
                "This gate can't use those wires.".into()
            }
        }
    }

    pub fn cnot_role_choices(&self) -> Option<CnotRoleChoices> {
        let gate = self.selected_gate().filter(|gate| *gate.operation() == GateType::CNOT)?;
        let (controls, targets) = gate.cnot_wires();
        let mut roles = vec![None; self.document.rows()];
        for &wire in controls {
            roles[wire] = Some(CnotRole::Control);
        }
        for &wire in targets {
            roles[wire] = Some(CnotRole::Target);
        }

        // The selected gate already occupies a valid span. Adding an operand
        // can only extend it as far as the next occupied span in either direction.
        let span = gate.span();
        let mut start = 0;
        let mut end = roles.len() - 1;
        for neighbor in self.document.gates().filter(|other| {
            other.id() != gate.id() && other.column() == gate.column()
        }) {
            let other_span = self.document.gate_span(neighbor);
            if other_span.end() < span.start() {
                start = start.max(other_span.end() + 1);
            } else {
                end = end.min(other_span.start() - 1);
            }
        }

        Some(CnotRoleChoices {
            roles,
            control_count: controls.len(),
            target_count: targets.len(),
            available: start..=end,
        })
    }

    pub fn pick_selected_cnot_wire(&mut self, wire: usize, role: CnotRole, multiple: bool) {
        if wire >= self.document.rows() {
            self.operand_notice = Some(Self::operand_error_text(PlacementError::OutsideGrid));
            return;
        }
        if let Some(gate) = self.selected_gate().filter(|gate| *gate.operation() == GateType::CNOT) {
            if let Some((operands, control_count)) = gate.cnot_wires_after_pick(wire, role, multiple) {
                self.set_selected_operands(operands, control_count);
            } else {
                self.operand_notice = Some(Self::operand_error_text(PlacementError::WrongOperandCount));
            }
        }
    }

    fn selected_swap(&self) -> Option<&Gate> {
        self.selected_gate().filter(|gate| *gate.operation() == GateType::Swap)
    }

    fn selected_pair(&self) -> Option<&Gate> {
        self.selected_gate().filter(|gate| gate.operation().is_wire_pair())
    }

    /// Why choosing `wire` for end `end` of the selected two-wire gate would be rejected.
    pub fn pair_pick_disabled_reason(&self, end: usize, wire: usize) -> Option<SharedString> {
        let gate = self.selected_pair()?;
        let operands = gate.pair_wires_after_pick(end, wire);
        self.document
            .check_operands(gate.id(), &operands, 0)
            .err()
            .map(Self::operand_error_text)
    }

    /// Give end `end` (0 or 1) of the selected two-wire gate `wire`, exchanging
    /// the ends when `wire` is the other end's. One successful edit is one undo step.
    pub fn pick_selected_pair_wire(&mut self, end: usize, wire: usize) {
        if end > 1 || self.selected_pair().is_none() {
            return;
        }
        if wire >= self.document.rows() {
            self.operand_notice = Some(Self::operand_error_text(PlacementError::OutsideGrid));
            return;
        }
        let operands = self.selected_pair().unwrap().pair_wires_after_pick(end, wire);
        self.set_selected_operands(operands, 0);
    }

    /// Why the selected SWAP cannot be drawn in `style`, if it cannot.
    pub fn swap_style_disabled_reason(&self, style: SwapStyle) -> Option<SharedString> {
        let gate = self.selected_swap()?;
        self.document.swap_style_blocker(gate.id(), style).map(Self::operand_error_text)
    }

    /// Change the selected SWAP's display style; one undo step if it changed.
    pub fn set_selected_swap_style(&mut self, style: SwapStyle) {
        let Some(id) = self.selected_swap().map(Gate::id) else { return };
        self.operand_notice = self.swap_style_disabled_reason(style);
        let before = self.document.clone();
        self.document.set_swap_style(id, style);
        if self.document != before {
            self.record(before);
        }
    }

    pub fn set_selected_connection_style(&mut self, style: ConnectionStyle) {
        let Some(id) = self.selected_gate().filter(|gate| gate.operation().has_connection_style()).map(Gate::id) else { return };
        let before = self.document.clone();
        self.document.set_connection_style(id, style);
        if self.document != before {
            self.record(before);
        }
    }

    /// Change the selected measurement's result connector style; one undo step if it changed.
    pub fn set_selected_result_style(&mut self, style: ResultStyle) {
        let Some(id) = self.selected_gate().filter(|gate| *gate.operation() == GateType::Measurement).map(Gate::id) else { return };
        self.operand_notice = None;
        let before = self.document.clone();
        self.document.set_result_style(id, style);
        if self.document != before {
            self.record(before);
        }
    }

    /// Why the selected measurement cannot switch its output to `output`, if it cannot.
    pub fn meter_output_disabled_reason(&self, output: MeterOutput) -> Option<SharedString> {
        let id = self.selected_gate().filter(|g| *g.operation() == GateType::Measurement)?.id();
        self.document.meter_output_blocker(id, output).map(Into::into)
    }

    /// Switch the selected measurement's output (quantum, classical or end of wire).
    /// Refused with a notice (no change, no history) while later gates, Resets or
    /// routed results depend on it. One successful edit is one undo step.
    pub fn set_selected_meter_output(&mut self, output: MeterOutput) {
        let Some(id) = self.selected_gate().filter(|g| *g.operation() == GateType::Measurement).map(Gate::id) else { return };
        self.operand_notice = None;
        if let Some(reason) = self.document.meter_output_blocker(id, output) {
            self.operand_notice = Some(reason.into());
            return;
        }
        let before = self.document.clone(); self.document.set_meter_output(id, output);
        if self.document != before { self.record(before); }
    }

    /// Why the selected measurement cannot send its result to `wire`, if it cannot.
    pub fn result_wire_disabled_reason(&self, wire: usize) -> Option<SharedString> {
        let gate = self.selected_gate().filter(|g| *g.operation() == GateType::Measurement)?;
        self.document.check_result_wire(gate.id(), Some(wire)).err().map(|error| match error {
            PlacementError::Occupied => "Another gate is in the way in this column.".into(),
            PlacementError::NotClassicalWire => "Not a classical wire. Switch it to classical in the wire settings.".into(),
            _ => Self::operand_error_text(error),
        })
    }

    /// Route the selected measurement's result to `wire`, or clear the routing
    /// with `None`. One successful edit is one undo step; a rejected change
    /// leaves the gate unchanged, records no history and records an
    /// explanation in `operand_notice`.
    pub fn set_selected_result_wire(&mut self, wire: Option<usize>) {
        let Some(gate) = self.selected_gate().filter(|g| *g.operation() == GateType::Measurement) else { return };
        let before = self.document.clone();
        let result = self.document.set_result_wire(gate.id(), wire);
        if result.is_ok() && self.document != before {
            self.record(before);
        }
        self.operand_notice = result.err().map(Self::operand_error_text);
    }

    pub fn condition_source_candidates(&self) -> Vec<(GateId, usize, usize, usize)> {
        let Some(gate) = self.selected_gate() else { return Vec::new() };
        self.document.condition_source_candidates(gate.id())
    }

    /// Classical wires the selected gate cannot be conditioned on, with why.
    pub fn obstructed_condition_wires(&self) -> Vec<(usize, SharedString)> {
        let Some(gate) = self.selected_gate() else { return Vec::new() };
        self.document.obstructed_condition_wires(gate.id()).into_iter()
            .map(|(wire, error)| (wire, Self::operand_error_text(error)))
            .collect()
    }

    pub fn set_selected_condition_source(&mut self, source: Option<GateId>) {
        let Some(target) = self.selected_gate().filter(|g| g.operation().can_be_conditioned()).map(Gate::id) else { return };
        let before = self.document.clone();
        let result = self.document.set_condition_source(target, source);
        if result.is_ok() && self.document != before { self.record(before); }
        self.operand_notice = result.err().map(Self::operand_error_text);
    }

    /// The selected gate's added controls after picking `wire` (`None` for no
    /// control). With `multiple`, the wire is added or removed; otherwise it
    /// replaces the one control, or removes it when it is already there.
    fn controls_after_pick(&self, wire: Option<usize>, multiple: bool) -> Option<Vec<usize>> {
        let gate = self.selected_gate().filter(|gate| gate.operation().can_take_controls())?;
        let mut controls = gate.added_controls().to_vec();
        match wire {
            None => controls.clear(),
            Some(wire) => match controls.iter().position(|&held| held == wire) {
                Some(position) => {
                    controls.remove(position);
                }
                None if multiple || controls.len() != 1 => controls.push(wire),
                None => controls = vec![wire],
            },
        }
        controls.sort_unstable();
        Some(controls)
    }

    /// Why picking `wire` as a control of the selected gate would be rejected.
    pub fn control_pick_disabled_reason(&self, wire: usize, multiple: bool) -> Option<SharedString> {
        let id = self.editor.selected()?;
        let controls = self.controls_after_pick(Some(wire), multiple)?;
        if self.document.gate(id)?.added_controls().contains(&wire) {
            return None;
        }
        self.document.check_controls(id, &controls).err().map(|error| match error {
            PlacementError::ControlOnOperand => "The gate already acts on that wire.".into(),
            _ => Self::operand_error_text(error),
        })
    }

    /// Add, move or remove a control of the selected gate; one undo step.
    pub fn pick_selected_control(&mut self, wire: Option<usize>, multiple: bool) {
        let Some(id) = self.editor.selected() else { return };
        let Some(controls) = self.controls_after_pick(wire, multiple) else { return };
        let before = self.document.clone();
        let result = self.document.set_controls(id, controls);
        if result.is_ok() && self.document != before {
            self.record(before);
        }
        self.operand_notice = result.err().map(Self::operand_error_text);
    }

    /// Switch one control of the selected gate between filled and open.
    pub fn set_selected_control_open(&mut self, wire: usize, open: bool) {
        let Some(id) = self.editor.selected() else { return };
        let before = self.document.clone();
        if self.document.set_control_open(id, wire, open) {
            self.record(before);
        }
    }

    /// Switch the selected gate's measurement condition between filled and open.
    pub fn set_selected_condition_open(&mut self, open: bool) {
        let Some(id) = self.editor.selected() else { return };
        let before = self.document.clone();
        if self.document.set_condition_open(id, open) {
            self.record(before);
        }
    }

    /// Edit the annotation on the selected result or condition connector.
    pub fn set_selected_connector_label(&mut self, label: &str) {
        let Some(id) = self.selected_gate().filter(|gate| gate.has_connector()).map(Gate::id) else { return };
        let before = self.document.clone();
        self.document.set_connector_label(id, label);
        if self.document != before { self.record(before); }
    }

    /// Why wire `wire` cannot be switched to `enabled`, if it cannot.
    pub fn wire_classical_disabled_reason(&self, wire: usize, enabled: bool) -> Option<SharedString> {
        self.document.wire_classical_blocker(wire, enabled).map(Into::into)
    }

    /// Switch wire `wire` classical or not. Refused (no change, no history)
    /// while the change would conflict with gates or measurement routing.
    pub fn set_wire_classical(&mut self, wire: usize, enabled: bool) {
        if self.document.wire_classical_blocker(wire, enabled).is_some() { return; }
        let before = self.document.clone(); self.document.set_wire_classical(wire, enabled);
        if self.document != before { self.record(before); }
    }

    /// The state `wire` is in after its last column: what the wire-end toggle shows.
    pub fn wire_end_state(&self, wire: usize) -> WireState {
        self.document.wire_state(wire, self.document.columns())
    }

    /// Why the wire-end toggle cannot switch `wire`, if it cannot. A meter or an
    /// ended wire sets the state at the end of the row, which the label flag
    /// cannot change, so those are refused with their own reason.
    pub fn wire_end_disabled_reason(&self, wire: usize) -> Option<SharedString> {
        let label_classical = self.document.is_classical_wire(wire);
        match self.wire_end_state(wire) {
            WireState::Inactive => Some("A measurement ends this wire. Change the measurement's output to switch it.".into()),
            WireState::Classical if !label_classical => Some("A measurement makes this wire classical. Change the measurement's output to switch it.".into()),
            _ => self.wire_classical_disabled_reason(wire, !label_classical),
        }
    }

    pub fn swap_selected_operands(&mut self) {
        if let Some(gate) = self.selected_gate().filter(|gate| {
            *gate.operation() == GateType::CNOT && gate.operands().len() == 2
        }) {
            self.set_selected_operands(gate.operands().iter().rev().copied().collect(), 1);
        }
    }

    /// Increments each time a gate is selected, even if it was already selected,
    /// so views can react to a selection action rather than to any change.
    pub fn selection_epoch(&self) -> u64 {
        self.selection_epoch
    }

    pub fn is_selected(&self, id: GateId) -> bool {
        self.editor.is_selected(id)
    }

    pub fn selected_gate(&self) -> Option<&Gate> {
        self.document.gate(self.editor.selected()?)
    }

    /// Invariant: every gate in the document has an entry in `labels`, created
    /// when placing a gate or replacing the document.
    pub fn latex_label(&self, id: GateId) -> &Entity<LatexLabel> {
        &self.labels[&id]
    }

    /// Handles to every gate's label (cloned, so the caller can update them).
    pub fn latex_labels(&self) -> Vec<Entity<LatexLabel>> {
        self.labels.values().cloned().collect()
    }

    pub fn set_selected_label(&mut self, text: SharedString, cx: &mut App) {
        if let Some(id) = self.apply_label(&text) {
            let gate = self.document.gate(id).unwrap();
            let size = Self::label_font_size(gate, self.document.render_settings.gate_label_font_size());
            let math_font = self.document.math_font().to_string();
            self.labels[&id].update(cx, |label, cx| label.set_source(text, size, math_font, cx));
        }
    }

    /// Set the selected gate's label, returning its ID if the label changed.
    /// Edits to the same gate join one undo step until `commit_edit`.
    fn apply_label(&mut self, text: &str) -> Option<GateId> {
        let id = self.editor.selected()?;
        if self.document.gate(id)?.label == text {
            return None;
        }
        if self.open_label_edit != Some(id) {
            let before = self.document.clone();
            self.record(before);
            self.open_label_edit = Some(id);
        }
        self.document.gate_mut(id)?.label = text.to_string();
        Some(id)
    }

    pub fn set_selected_render_latex(&mut self, enabled: bool, cx: &mut App) {
        if let Some(id) = self.apply_render_latex(enabled) {
            let gate = self.document.gate(id).unwrap();
            let size = Self::label_font_size(gate, self.document.render_settings.gate_label_font_size());
            let math_font = self.document.math_font().to_string();
            self.labels[&id].update(cx, |label, cx| label.set_source(gate.label.clone(), size, math_font, cx));
        }
    }

    fn apply_render_latex(&mut self, enabled: bool) -> Option<GateId> {
        let id = self.editor.selected()?;
        if self.document.gate(id)?.render_latex == enabled {
            return None;
        }
        let before = self.document.clone();
        self.record(before);
        self.document.gate_mut(id)?.render_latex = enabled;
        Some(id)
    }

    pub fn resize_notice(&self) -> Option<&SharedString> {
        self.resize_notice.as_ref()
    }

    /// Add, edit, resize or (with blank text) remove a label on a wire end, as
    /// one undo step. See `CircuitDocument::set_end_label`.
    pub fn set_end_label(&mut self, side: LabelSide, first: usize, last: usize, text: &str, render_latex: bool, replacing: Option<usize>) -> Result<(), String> {
        let before = self.document.clone();
        self.document.set_end_label(side, first, last, text, render_latex, replacing)?;
        if self.document != before { self.record(before); }
        Ok(())
    }

    pub fn set_rows(&mut self, rows: i64) {
        let before = self.document.clone();
        let barrier_removed = usize::try_from(rows).is_ok_and(|rows| before.barrier_below(rows));
        let removes_label = usize::try_from(rows).ok().is_some_and(|rows| rows < before.rows() && before.removes_a_label(rows));
        let applied = usize::try_from(rows)
            .is_ok_and(|rows| self.editor.set_rows(&mut self.document, rows));
        if applied && self.document != before {
            self.record(before);
        }
        self.resize_notice = (!applied).then(|| {
            if removes_label {
                "Can't remove a labeled wire. Clear its label first.".into()
            } else if rows < 1 {
                "A circuit needs at least one qubit.".into()
            } else if rows > CircuitDocument::MAX_ROWS as i64 {
                format!("A circuit can have at most {} qubits.", CircuitDocument::MAX_ROWS).into()
            } else if !CircuitDocument::supports_grid(rows as usize, self.document.columns()) {
                "That would exceed the maximum grid size.".into()
            } else if barrier_removed {
                "Can't remove a qubit that has its own barrier. Delete the barrier first.".into()
            } else {
                "Can't remove a qubit that still has a gate. Delete the gate first.".into()
            }
        });
    }

    pub fn increase_rows(&mut self) {
        self.set_rows(self.document.rows() as i64 + 1);
    }

    pub fn decrease_rows(&mut self) {
        self.set_rows(self.document.rows() as i64 - 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::test_support::lock_ids;

    #[test]
    fn placing_near_the_right_edge_grows_the_grid_in_one_undo_step() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(2, 10).unwrap();
        // Column 7 leaves columns 8..10, exactly MIN_FREE_COLUMNS free: no growth.
        circuit.document.place(GateType::SingleQubit, 7, vec![0], "H").unwrap();
        circuit.editor.click_empty_cell(Coordinate { row: 1, column: 8 });
        let id = circuit.place_pending_gate(GateType::SingleQubit, "X").unwrap();
        assert_eq!(circuit.document.gate(id).unwrap().column(), 8);
        assert_eq!(circuit.document.columns(), 11);
        assert!(circuit.restore(true));
        assert_eq!(circuit.document.columns(), 10);
        assert!(circuit.document.gate(id).is_none());
        assert!(circuit.restore(false));
        assert_eq!(circuit.document.columns(), 11);
    }

    #[test]
    fn width_is_a_function_of_content_capped_by_max_cells() {
        let _guard = lock_ids();
        let mut document = CircuitDocument::new(10, 4998).unwrap();
        document.place(GateType::SingleQubit, 4997, vec![0], "H").unwrap();
        assert!(document.fit_columns());
        assert_eq!(document.columns(), CircuitDocument::MAX_CELLS / 10);
        assert!(!document.fit_columns());
        let mut narrow = CircuitDocument::new(1, 4).unwrap();
        narrow.fit_columns();
        assert_eq!(narrow.columns(), CircuitDocument::DEFAULT_COLUMNS);
        assert_eq!(CircuitDocument::default().columns(), CircuitDocument::DEFAULT_COLUMNS);
    }

    #[test]
    fn deleting_trailing_gates_shrinks_the_grid_and_undo_restores_it() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(3, 30).unwrap();
        let id = circuit.document.place(GateType::SingleQubit, 20, vec![0], "H").unwrap();
        circuit.document.fit_columns();
        let grown = 20 + 1 + CircuitDocument::MIN_FREE_COLUMNS;
        assert_eq!(circuit.document.columns(), grown);
        circuit.editor.click_empty_cell(Coordinate { row: 1, column: grown - 1 });
        circuit.remove_gate(id);
        assert_eq!(circuit.document.columns(), CircuitDocument::DEFAULT_COLUMNS);
        assert!(circuit.pending_cell().is_none());
        assert!(circuit.restore(true));
        assert_eq!(circuit.document.columns(), grown);
        assert!(circuit.restore(false));
        assert_eq!(circuit.document.columns(), CircuitDocument::DEFAULT_COLUMNS);
    }

    #[test]
    fn cnot_role_picks_are_atomic_and_undoable_in_both_modes() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let id = circuit.document.place(GateType::CNOT, 1, vec![0, 1], "").unwrap();
        let blocker = circuit.document.place(GateType::SingleQubit, 1, vec![2], "U").unwrap();
        circuit.select_gate(id);

        let choices = circuit.cnot_role_choices().unwrap();
        assert!(choices.is_required(0, CnotRole::Control, true));
        assert!(choices.disabled_reason(0, CnotRole::Control, true).is_none());
        assert!(!choices.is_required(0, CnotRole::Control, false));
        assert!(choices.disabled_reason(1, CnotRole::Control, true).is_some());
        assert!(choices.disabled_reason(2, CnotRole::Target, false).is_some());
        circuit.pick_selected_cnot_wire(2, CnotRole::Control, true);
        assert!(circuit.operand_notice().is_some());
        assert_eq!(circuit.selected_gate().unwrap().cnot_wires(), (&[0][..], &[1][..]));

        circuit.document.remove(blocker);
        assert_round_trip(&mut circuit, |c| c.pick_selected_cnot_wire(2, CnotRole::Target, false));
        assert_round_trip(&mut circuit, |c| c.pick_selected_cnot_wire(1, CnotRole::Control, false));
        assert_round_trip(&mut circuit, |c| c.pick_selected_cnot_wire(2, CnotRole::Control, true));
        circuit.pick_selected_cnot_wire(2, CnotRole::Control, true);
        assert_eq!(circuit.selected_gate().unwrap().cnot_wires(), (&[0, 2][..], &[1][..]));
        let before_rejected_edit = circuit.document.clone();
        circuit.pick_selected_cnot_wire(1, CnotRole::Control, true);
        assert!(circuit.operand_notice().is_some());
        assert_eq!(circuit.document, before_rejected_edit);
        assert_round_trip(&mut circuit, |c| c.pick_selected_cnot_wire(0, CnotRole::Control, true));
        assert_eq!(circuit.selected_gate().unwrap().id(), id);
    }

    #[test]
    fn multiple_mode_converts_wires_between_roles_unless_it_empties_one() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let id = circuit.document.place_cnot(0, vec![0, 1, 2], 1, "").unwrap();
        circuit.select_gate(id);

        let choices = circuit.cnot_role_choices().unwrap();
        assert!(choices.disabled_reason(0, CnotRole::Target, true).is_some());
        assert!(choices.disabled_reason(1, CnotRole::Control, true).is_none());
        assert!(choices.is_required(0, CnotRole::Control, true));
        assert!(!choices.is_required(1, CnotRole::Target, true));

        let before = circuit.document.clone();
        circuit.pick_selected_cnot_wire(0, CnotRole::Target, true);
        assert!(circuit.operand_notice().is_some());
        assert_eq!(circuit.document, before);
        circuit.pick_selected_cnot_wire(0, CnotRole::Control, true);
        assert_eq!(circuit.document, before);

        assert_round_trip(&mut circuit, |c| c.pick_selected_cnot_wire(1, CnotRole::Control, true));
        assert!(circuit.restore(false));
        assert_eq!(circuit.selected_gate().unwrap().cnot_wires(), (&[0, 1][..], &[2][..]));
        assert_eq!(circuit.selected_gate().unwrap().id(), id);
        // Single mode still refuses to take a wire from a multi-wire role.
        assert!(circuit.cnot_role_choices().unwrap().disabled_reason(2, CnotRole::Control, false).is_some());
    }

    #[test]
    fn inspector_role_choices_match_document_validation() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(12, 2).unwrap();
        for (column, row) in [(0, 1), (0, 10), (1, 4), (1, 8)] {
            circuit.document.place(GateType::SingleQubit, column, vec![row], "H").unwrap();
        }

        for (wires, controls) in [(vec![4, 7], 1), (vec![8, 3, 6], 2), (vec![3, 8, 5], 1), (vec![5, 6, 7], 2), (vec![5, 6, 7], 1)] {
            let id = circuit.document.place_cnot(0, wires, controls, "").unwrap();
            circuit.select_gate(id);
            let gate = circuit.selected_gate().unwrap();
            let choices = circuit.cnot_role_choices().unwrap();

            for wire in 0..choices.roles().len() {
                for role in [CnotRole::Control, CnotRole::Target] {
                    for multiple in [false, true] {
                        let result = gate.cnot_wires_after_pick(wire, role, multiple)
                            .ok_or(PlacementError::WrongOperandCount)
                            .and_then(|(operands, count)| {
                                circuit.document.check_operands(id, &operands, count)
                            });
                        assert_eq!(choices.check(wire, role, multiple), result,
                                   "wire {wire}, role {role:?}, multiple {multiple}");
                    }
                }
            }
            circuit.document.remove(id);
        }
    }

    #[test]
    fn block_wire_changes_preserve_identity_validate_atomically_and_undo() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(5, 2).unwrap();
        let id = circuit.document.place(GateType::MultiQubit, 0, vec![0, 2], "U").unwrap();
        let blocker = circuit.document.place(GateType::SingleQubit, 0, vec![4], "H").unwrap();
        circuit.select_gate(id);
        let choices = circuit.block_wire_choices().unwrap();
        assert!(choices[3]);
        assert!(!choices[4]);
        assert_round_trip(&mut circuit, |c| c.pick_selected_block_wire(3));
        assert!(circuit.restore(false));
        assert_eq!(circuit.selected_gate().unwrap().id(), id);
        assert_eq!(circuit.selected_gate().unwrap().operands(), [0, 2, 3]);
        let before = circuit.document.clone();
        circuit.pick_selected_block_wire(4);
        assert!(circuit.operand_notice().is_some());
        assert_eq!(circuit.document, before);
        circuit.document.remove(blocker);
        assert_round_trip(&mut circuit, |c| c.pick_selected_block_wire(2));
        assert!(circuit.restore(false));
        assert_eq!(circuit.selected_gate().unwrap().operands(), [0, 3]);
        assert_round_trip(&mut circuit, |c| c.set_selected_connection_style(ConnectionStyle::ConnectionMarkers));
        assert!(circuit.restore(false));
        assert_eq!(circuit.selected_gate().unwrap().connection_style(), ConnectionStyle::ConnectionMarkers);
    }

    #[test]
    fn measurement_output_and_classical_wire_edits_undo_and_redo() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document.place(GateType::Measurement, 1, vec![0], "").unwrap();
        let id = circuit.document.gates().next().unwrap().id();
        circuit.select_gate(id);
        assert!(circuit.selected_gate().unwrap().classical_output());
        let before = circuit.document.clone();
        circuit.set_selected_meter_output(MeterOutput::Quantum);
        let after = circuit.document.clone();
        assert!(!circuit.selected_gate().unwrap().classical_output());
        assert!(circuit.restore(true)); assert_eq!(circuit.document, before);
        assert!(circuit.restore(false)); assert_eq!(circuit.document, after);
        assert!(circuit.restore(true));
        let before = circuit.document.clone();
        circuit.set_wire_classical(1, true);
        let after = circuit.document.clone();
        assert!(circuit.document.wire_label(1).unwrap().classical);
        assert!(circuit.restore(true)); assert_eq!(circuit.document, before);
        assert!(circuit.restore(false)); assert_eq!(circuit.document, after);
    }

    #[test]
    fn classical_output_switch_is_refused_while_a_later_gate_uses_the_wire() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let meter = circuit.document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        circuit.document.set_classical_output(meter, false);
        circuit.document.place(GateType::SingleQubit, 1, vec![0], "H").unwrap();
        circuit.select_gate(meter);
        assert!(circuit.meter_output_disabled_reason(MeterOutput::Classical).is_some());
        assert!(circuit.meter_output_disabled_reason(MeterOutput::Quantum).is_none());
        let before = circuit.document.clone();
        circuit.set_selected_meter_output(MeterOutput::Classical);
        assert!(!circuit.selected_gate().unwrap().classical_output());
        assert_eq!(circuit.document, before);
    }

    #[test]
    fn wire_classical_switch_is_refused_while_gates_or_routing_use_the_wire() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(3, 2).unwrap();
        circuit.document.place(GateType::SingleQubit, 0, vec![1], "U").unwrap();
        let measured = circuit.document.place(GateType::Measurement, 1, vec![0], "").unwrap();
        assert!(circuit.document.set_wire_classical(2, true));
        assert!(circuit.document.set_result_wire(measured, Some(2)).is_ok());
        let before = circuit.document.clone();
        let steps = circuit.history.undo_len();

        circuit.set_wire_classical(1, true);
        assert_eq!(circuit.document, before);
        assert_eq!(circuit.history.undo_len(), steps);
        assert!(circuit.wire_classical_disabled_reason(1, true).is_some());

        circuit.set_wire_classical(2, false);
        assert_eq!(circuit.document, before);
        assert_eq!(circuit.history.undo_len(), steps);
        assert_eq!(
            circuit.wire_classical_disabled_reason(2, false).as_deref(),
            Some("A measurement sends its result to this wire.")
        );
    }

    #[test]
    fn wire_end_toggle_follows_the_end_of_row_and_the_same_blocking_rules() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(3, 2).unwrap();
        // Wire 0 becomes classical at the end of the row through its meter, not its label.
        circuit.document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        // Wire 1 ends at a meter with End output.
        let ended = circuit.document.place(GateType::Measurement, 0, vec![1], "").unwrap();
        circuit.document.set_meter_output(ended, MeterOutput::End);
        // Wire 2 is plain quantum with a gate on it.
        circuit.document.place(GateType::SingleQubit, 1, vec![2], "H").unwrap();

        assert_eq!(circuit.wire_end_state(0), WireState::Classical);
        assert!(circuit.wire_end_disabled_reason(0).is_some());
        assert_eq!(circuit.wire_end_state(1), WireState::Inactive);
        assert!(circuit.wire_end_disabled_reason(1).is_some());
        assert_eq!(circuit.wire_end_state(2), WireState::Quantum);
        assert_eq!(circuit.wire_end_disabled_reason(2), circuit.wire_classical_disabled_reason(2, true));
        assert!(circuit.wire_end_disabled_reason(2).is_some());

        // A plain quantum wire with no gates switches in one undo step and matches the settings switch.
        let mut plain = Circuit::default();
        plain.document = CircuitDocument::new(2, 2).unwrap();
        assert_eq!(plain.wire_end_state(1), WireState::Quantum);
        assert!(plain.wire_end_disabled_reason(1).is_none());
        let before = plain.document.clone();
        let steps = plain.history.undo_len();
        plain.set_wire_classical(1, true);
        assert_eq!(plain.wire_end_state(1), WireState::Classical);
        assert_eq!(plain.history.undo_len(), steps + 1);
        assert!(plain.restore(true));
        assert_eq!(plain.document, before);
        assert!(plain.restore(false));
        assert_eq!(plain.wire_end_state(1), WireState::Classical);
    }

    #[test]
    fn wire_end_toggle_switches_a_label_classical_wire_back_to_quantum() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(2, 2).unwrap();
        circuit.set_wire_classical(1, true);
        assert_eq!(circuit.wire_end_state(1), WireState::Classical);
        assert!(circuit.wire_end_disabled_reason(1).is_none());
        circuit.set_wire_classical(1, false);
        assert_eq!(circuit.wire_end_state(1), WireState::Quantum);
        assert!(circuit.wire_end_disabled_reason(1).is_none());
    }

    #[test]
    fn wire_end_toggle_reports_the_routing_reason_for_a_label_classical_wire() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(3, 2).unwrap();
        let measured = circuit.document.place(GateType::Measurement, 1, vec![0], "").unwrap();
        assert!(circuit.document.set_wire_classical(2, true));
        assert!(circuit.document.set_result_wire(measured, Some(2)).is_ok());
        assert_eq!(
            circuit.wire_end_disabled_reason(2).as_deref(),
            Some("A measurement sends its result to this wire.")
        );
        let before = circuit.document.clone();
        circuit.set_wire_classical(2, false);
        assert_eq!(circuit.document, before);
    }

    #[test]
    fn wire_end_toggle_after_an_ended_wire_is_reset_to_quantum_and_blocked_by_the_reset() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(2, 4).unwrap();
        // A Reset cannot follow a classical meter (it is refused on a classical wire), so the
        // wire is ended by an End meter first; the Reset then restarts it as quantum.
        let meter = circuit.document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        circuit.document.set_meter_output(meter, MeterOutput::End);
        circuit.document.place(GateType::Reset, 2, vec![0], r"|0\rangle").unwrap();
        assert_eq!(circuit.wire_end_state(0), WireState::Quantum);
        assert_eq!(
            circuit.wire_end_disabled_reason(0).as_deref(),
            Some("Remove the gates on this wire first.")
        );
    }

    #[test]
    fn measurement_result_wire_edits_are_atomic_and_undoable() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(4, 2).unwrap();
        let measured = circuit.document.place(GateType::Measurement, 0, vec![1], "").unwrap();
        circuit.document.place(GateType::Measurement, 0, vec![3], "").unwrap();
        circuit.document.place(GateType::SingleQubit, 1, vec![0], "U").unwrap();
        assert!(circuit.document.set_wire_classical(2, true));
        circuit.select_gate(measured);

        assert_round_trip(&mut circuit, |c| c.set_selected_result_wire(Some(2)));
        // The round-trip helper ends undone; redo the edit to inspect it.
        assert!(circuit.restore(false));
        let gate = circuit.selected_gate().unwrap();
        assert_eq!(gate.result_wire(), Some(2));
        assert_eq!(gate.operands(), [1]);
        assert_eq!(gate.span(), 1..=2);

        // A rejected destination changes nothing, records no history and
        // explains itself.
        let steps = circuit.history.undo_len();
        let before = circuit.document.clone();
        circuit.set_selected_result_wire(Some(3));
        assert!(circuit.operand_notice().is_some());
        assert_eq!(circuit.document, before);
        assert_eq!(circuit.history.undo_len(), steps);
        // A non-measurement selection is untouched by the edit.
        let box_id = circuit
            .document
            .gates()
            .find(|gate| *gate.operation() == GateType::SingleQubit)
            .unwrap()
            .id();
        circuit.select_gate(box_id);
        circuit.set_selected_result_wire(Some(2));
        assert_eq!(circuit.document.gate(box_id).unwrap().result_wire(), None);
        assert_eq!(circuit.history.undo_len(), steps);

        // Clearing the routing is an edit like any other.
        circuit.select_gate(measured);
        assert_round_trip(&mut circuit, |c| c.set_selected_result_wire(None));
        assert!(circuit.restore(false));
        assert_eq!(circuit.selected_gate().unwrap().result_wire(), None);
    }

    #[test]
    fn meter_placement_defaults_its_output_by_whether_a_later_gate_sits_on_its_wire() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(2, 3).unwrap();
        circuit.document.place(GateType::SingleQubit, 2, vec![0], "H").unwrap();
        let steps = circuit.history.undo_len();

        // A later gate sits on wire 0, so the meter is placed with output off and records one step.
        circuit.click_empty_cell(Coordinate { row: 0, column: 1 });
        let early = circuit.place_pending_gate(GateType::Measurement, "").unwrap();
        assert!(!circuit.document().gate(early).unwrap().classical_output());
        assert_eq!(circuit.history.undo_len(), steps + 1);

        // No later gate on wire 1, so the output defaults to on.
        circuit.click_empty_cell(Coordinate { row: 1, column: 1 });
        let plain = circuit.place_pending_gate(GateType::Measurement, "").unwrap();
        assert!(circuit.document().gate(plain).unwrap().classical_output());
        assert_eq!(circuit.history.undo_len(), steps + 2);
    }

    #[test]
    fn connector_labels_are_undoable_on_measurements_and_conditions() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(3, 2).unwrap();
        circuit.document.set_wire_classical(2, true);
        let source = circuit.document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        let target = circuit.document.place(GateType::SingleQubit, 1, vec![1], "X").unwrap();
        circuit.document.set_result_wire(source, Some(2)).unwrap();
        circuit.document.set_condition_source(target, Some(source)).unwrap();

        for (id, typed, expected) in [(source, "  bit_1  ", "bit_1"), (target, "if\nset", "if set")] {
            circuit.select_gate(id);
            assert_round_trip(&mut circuit, |c| c.set_selected_connector_label(typed));
            assert!(circuit.restore(false));
            assert_eq!(circuit.selected_gate().unwrap().connector_label(), expected);
            let steps = circuit.history.undo_len();
            circuit.set_selected_connector_label(typed);
            assert_eq!(circuit.history.undo_len(), steps);
            assert_round_trip(&mut circuit, |c| c.set_selected_connector_label("   "));
        }

        assert_round_trip(&mut circuit, |c| c.set_selected_condition_source(None));
        assert!(circuit.restore(false));
        assert!(circuit.selected_gate().unwrap().connector_label().is_empty());
        assert!(circuit.restore(true));
        assert_eq!(circuit.selected_gate().unwrap().connector_label(), "if set");
        assert_eq!(circuit.selected_gate().unwrap().condition_source(), Some(source));
    }

    #[test]
    fn selecting_and_clearing_feedback_are_undoable_with_selection() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document.set_wire_classical(2, true);
        let source = circuit.document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        circuit.document.set_result_wire(source, Some(2)).unwrap();
        let target = placed(&mut circuit, 1, 2, "X");
        assert_round_trip(&mut circuit, |c| c.set_selected_condition_source(Some(source)));
        assert!(circuit.restore(false));
        assert_eq!(circuit.selected_gate().unwrap().id(), target);
        assert_eq!(circuit.selected_gate().unwrap().condition_source(), Some(source));
        assert_round_trip(&mut circuit, |c| c.set_selected_condition_source(None));
        assert_eq!(circuit.selected_gate().unwrap().condition_source(), Some(source));
        assert!(circuit.restore(false));
        assert_eq!(circuit.selected_gate().unwrap().condition_source(), None);
    }

    #[test]
    fn refused_removal_explains_itself_and_records_no_history() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(3, 2).unwrap();
        let source = circuit.document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        let routed = circuit.document.place(GateType::Measurement, 1, vec![2], "").unwrap();
        circuit.document.set_result_wire(routed, Some(0)).unwrap();
        let steps = circuit.history.undo_len();
        let before = circuit.document.clone();

        circuit.remove_gate(source);
        assert_eq!(
            circuit.operand_notice().map(|notice| notice.as_ref()),
            Some("A later measurement sends its result to this wire.")
        );
        assert_eq!(circuit.document, before);
        assert_eq!(circuit.history.undo_len(), steps);

        // A removal that is allowed clears the notice and records one step.
        circuit.remove_gate(routed);
        assert!(circuit.operand_notice().is_none());
        assert_eq!(circuit.history.undo_len(), steps + 1);
    }

    fn placed(circuit: &mut Circuit, row: usize, column: usize, label: &str) -> GateId {
        circuit.click_empty_cell(Coordinate { row, column });
        circuit.place_pending_gate(GateType::SingleQubit, label).unwrap()
    }

    /// Undo then redo `edit`, checking each restores the exact document.
    fn assert_round_trip(circuit: &mut Circuit, edit: impl FnOnce(&mut Circuit)) {
        let before = circuit.document.clone();
        edit(circuit);
        let after = circuit.document.clone();
        assert_ne!(before, after);
        assert!(circuit.restore(true));
        assert_eq!(circuit.document, before);
        assert!(circuit.restore(false));
        assert_eq!(circuit.document, after);
        assert!(circuit.restore(true));
    }

    #[test]
    fn set_name_is_one_undo_step_and_a_no_op_when_unchanged() {
        let mut circuit = Circuit::default();
        assert!(!circuit.set_name("  "));
        assert!(!circuit.can_undo());

        assert_round_trip(&mut circuit, |c| assert!(c.set_name("Bell pair")));
        assert!(circuit.can_redo());
        assert!(circuit.restore(false));
        assert_eq!(circuit.document.name(), "Bell pair");

        // The same name, even padded, records nothing: one step back reaches the start.
        assert!(!circuit.set_name(" Bell pair "));
        assert!(circuit.restore(true));
        assert_eq!(circuit.document.name(), "");
        assert!(!circuit.can_undo());
        assert!(circuit.can_redo());

        // A new edit discards redo.
        assert!(circuit.set_name("Other"));
        assert!(!circuit.can_redo());
        assert!(circuit.restore(true));

        // Renaming twice takes two undo steps, and clearing the name is one.
        assert!(circuit.set_name("A"));
        assert!(circuit.set_name("B"));
        assert!(circuit.set_name(""));
        for expected in ["B", "A", ""] {
            assert!(circuit.restore(true));
            assert_eq!(circuit.document.name(), expected);
        }
        assert!(!circuit.can_undo());
    }

    #[test]
    fn labeled_wire_cannot_be_removed_until_cleared_and_resize_is_undoable() {
        let mut circuit = Circuit::default();
        assert!(circuit.set_end_label(LabelSide::Left, 2, 2, "ancilla", false, Some(2)).is_ok());
        circuit.set_rows(2);
        assert_eq!(circuit.document.rows(), 3);
        assert!(circuit.resize_notice().unwrap().contains("Clear its label"));
        circuit.set_end_label(LabelSide::Left, 2, 2, "", false, Some(2)).unwrap();
        circuit.set_rows(2);
        assert_eq!(circuit.document.rows(), 2);
        assert!(circuit.restore(true));
        assert_eq!(circuit.document.rows(), 3);
    }

    #[test]
    fn every_edit_kind_undoes_and_redoes_exactly() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        assert_round_trip(&mut circuit, |c| {
            placed(c, 0, 0, "H");
        });
        circuit.restore(false);
        let id = circuit.document.gates().next().unwrap().id();
        assert_round_trip(&mut circuit, |c| {
            c.click_empty_cell(Coordinate { row: 1, column: 1 });
            c.place_pending_gate(GateType::CNOT, "").unwrap();
        });
        circuit.select_gate(id);
        assert_round_trip(&mut circuit, |c| { c.apply_render_latex(true); });
        assert_round_trip(&mut circuit, |c| { c.set_end_label(LabelSide::Left, 1, 1, r"\frac{0}{1}", true, None).unwrap(); });
        assert_round_trip(&mut circuit, |c| {
            c.apply_label("X");
        });
        assert_round_trip(&mut circuit, |c| c.remove_gate(id));
        assert_round_trip(&mut circuit, |c| c.set_rows(5));
        assert_round_trip(&mut circuit, |c| c.render_settings_mut().set_gate_size(50.0));
        assert_round_trip(&mut circuit, |c| c.render_settings_mut().set_line_thickness(3.0));
        assert_round_trip(&mut circuit, |c| c.render_settings_mut().set_corner_radius(7.0));
        assert_round_trip(&mut circuit, |c| c.render_settings_mut().set_row_gap(12.0));
        assert_round_trip(&mut circuit, |c| c.render_settings_mut().set_column_gap(15.0));

        circuit.click_empty_cell(Coordinate { row: 1, column: 1 });
        circuit.place_pending_gate(GateType::CNOT, "").unwrap();
        assert_round_trip(&mut circuit, |c| c.swap_selected_operands());
    }

    #[test]
    fn new_edit_discards_redo_and_rejected_edits_record_nothing() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let a = placed(&mut circuit, 0, 0, "A");
        placed(&mut circuit, 1, 0, "B");
        assert!(circuit.restore(true));
        assert!(circuit.can_redo());
        placed(&mut circuit, 2, 0, "C");
        assert!(!circuit.can_redo());

        let steps = circuit.history.undo_len();
        circuit.select_gate(a);
        circuit.set_selected_operands(vec![1], 0);
        let moved = circuit.history.undo_len();
        circuit.set_selected_operands(vec![2], 0); // occupied by "C"
        assert!(circuit.operand_notice().is_some());
        circuit.set_selected_operands(vec![2, 2], 0);
        circuit.set_rows(0);
        circuit.set_rows(2); // would orphan the gate on row 2
        circuit.remove_gate(GateId::next());
        circuit.apply_render_latex(false);
        circuit.apply_label("A");
        circuit.render_settings_mut().set_gate_size(-1.0);
        assert_eq!(moved, steps + 1);
        assert_eq!(circuit.history.undo_len(), moved);
    }

    #[test]
    fn row_limit_is_shared_by_typed_and_stepped_input() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let max = CircuitDocument::MAX_ROWS;
        circuit.set_rows(max as i64);
        assert_eq!(circuit.document.rows(), max);
        let steps = circuit.history.undo_len();
        circuit.set_rows(max as i64 + 1);
        assert_eq!(circuit.document.rows(), max);
        assert!(circuit.resize_notice().is_some());
        circuit.increase_rows();
        assert_eq!(circuit.document.rows(), max);
        circuit.set_rows(i64::MAX);
        assert_eq!(circuit.document.rows(), max);
        assert_eq!(circuit.history.undo_len(), steps);
    }

    #[test]
    fn label_edits_coalesce_until_committed() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let id = placed(&mut circuit, 0, 0, "");
        let steps = circuit.history.undo_len();
        for text in ["H", "H_", "H_1"] {
            circuit.apply_label(text);
        }
        assert_eq!(circuit.history.undo_len(), steps + 1);
        circuit.commit_edit();
        circuit.apply_label("Z");
        assert_eq!(circuit.history.undo_len(), steps + 2);
        assert!(circuit.restore(true));
        assert_eq!(circuit.document.gate(id).unwrap().label, "H_1");
        assert!(circuit.restore(true));
        assert_eq!(circuit.document.gate(id).unwrap().label, "");
    }

    #[test]
    fn restore_keeps_valid_selection_and_clears_the_rest() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let a = placed(&mut circuit, 0, 0, "A");
        let b = placed(&mut circuit, 1, 0, "B");
        circuit.select_gate(a);
        circuit.set_rows(4);
        circuit.click_empty_cell(Coordinate { row: 3, column: 2 });
        // Undoing the resize invalidates the pending cell but keeps the selected gate.
        assert!(circuit.restore(true));
        assert_eq!(circuit.pending_cell(), None);
        assert!(circuit.is_selected(a) || circuit.selected_gate().is_none());
        circuit.select_gate(b);
        // Undoing B's placement clears the selection that pointed at it.
        assert!(circuit.restore(true));
        assert!(circuit.selected_gate().is_none());
        circuit.select_gate(a);
        // Redo restores B with its original ID and keeps A selected.
        assert!(circuit.restore(false));
        assert!(circuit.document.gate(b).is_some());
        assert!(circuit.is_selected(a));
    }

    #[test]
    fn clearing_history_empties_both_stacks() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        placed(&mut circuit, 0, 0, "A");
        placed(&mut circuit, 1, 0, "B");
        circuit.restore(true);
        assert!(circuit.can_undo() && circuit.can_redo());
        circuit.history.clear();
        assert!(!circuit.can_undo() && !circuit.can_redo());
    }

    #[test]
    fn swap_palette_reason_follows_the_pending_cell() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        assert_eq!(circuit.swap_unavailable_reason(), None);
        circuit.click_empty_cell(Coordinate { row: 1, column: 0 });
        assert_eq!(circuit.swap_unavailable_reason(), None);
        circuit.document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        circuit.document.place(GateType::SingleQubit, 0, vec![2], "H").unwrap();
        assert_eq!(circuit.swap_unavailable_reason(), Some(gate_selector::SWAP_UNAVAILABLE));
    }

    #[test]
    fn swap_placement_and_wire_edits_are_atomic_and_undoable() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(5, 2).unwrap();
        circuit.document.place(GateType::SingleQubit, 0, vec![4], "H").unwrap();
        circuit.click_empty_cell(Coordinate { row: 1, column: 0 });
        let mut id = None;
        assert_round_trip(&mut circuit, |c| id = c.place_pending_gate(GateType::Swap, ""));
        let id = id.unwrap();
        assert!(circuit.restore(false));
        circuit.select_gate(id);
        assert_eq!(circuit.selected_gate().unwrap().swap_wires(), [1, 2]);

        // Move one end.
        assert_round_trip(&mut circuit, |c| c.pick_selected_pair_wire(1, 3));
        assert!(circuit.restore(false));
        assert_eq!(circuit.selected_gate().unwrap().swap_wires(), [1, 3]);
        // The other end's wire exchanges them.
        assert_round_trip(&mut circuit, |c| c.pick_selected_pair_wire(0, 3));
        assert!(circuit.restore(false));
        assert_eq!(circuit.selected_gate().unwrap().swap_wires(), [3, 1]);
        assert_eq!(circuit.selected_gate().unwrap().id(), id);

        // A span that would hit the H on wire 4 is rejected and changes nothing.
        let before = circuit.document.clone();
        assert!(circuit.pair_pick_disabled_reason(0, 4).is_some());
        assert!(circuit.pair_pick_disabled_reason(0, 0).is_none());
        circuit.pick_selected_pair_wire(0, 4);
        assert!(circuit.operand_notice().is_some());
        assert_eq!(circuit.document, before);
        // Picking a wire the end already holds is a no-op without an undo step.
        circuit.pick_selected_pair_wire(0, 3);
        assert_eq!(circuit.document, before);
        assert!(circuit.operand_notice().is_none());
        assert!(circuit.restore(true));
        assert_eq!(circuit.selected_gate().map(|g| g.swap_wires()), Some([1, 3]));
    }

    #[test]
    fn cz_palette_reasons_follow_the_pending_cell() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.click_empty_cell(Coordinate { row: 1, column: 0 });
        assert_eq!(circuit.pair_unavailable_reason(&GateType::CZ), None);
        circuit.document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        circuit.document.place(GateType::SingleQubit, 0, vec![2], "H").unwrap();
        assert_eq!(circuit.pair_unavailable_reason(&GateType::CZ), Some(gate_selector::CZ_UNAVAILABLE));
        assert_eq!(
            circuit.pair_unavailable_reason(&GateType::ControlledPhase),
            Some(gate_selector::CONTROLLED_PHASE_UNAVAILABLE)
        );
        assert_eq!(
            circuit.pair_unavailable_reason(&GateType::RXX),
            Some(gate_selector::INTERACTION_UNAVAILABLE)
        );
    }

    #[test]
    fn cz_and_phase_wire_edits_and_label_edits_are_atomic_and_undoable() {
        use crate::utils::gate_preset::{CONTROLLED_PHASE_PRESET, CZ_PRESET, INTERACTION_PRESETS};
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(5, 2).unwrap();
        circuit.document.place(GateType::SingleQubit, 0, vec![4], "H").unwrap();
        for preset in [&CZ_PRESET, &CONTROLLED_PHASE_PRESET].into_iter().chain(INTERACTION_PRESETS.iter()) {
            circuit.click_empty_cell(Coordinate { row: 1, column: 0 });
            let mut id = None;
            assert_round_trip(&mut circuit, |c| id = c.place_pending_preset(preset));
            assert!(circuit.restore(false));
            let id = id.unwrap();
            circuit.select_gate(id);
            let gate = circuit.selected_gate().unwrap();
            assert_eq!(gate.pair_wires(), [1, 2]);
            assert_eq!(gate.label, preset.label);
            assert_eq!(gate.render_latex, preset.render_latex);

            assert_round_trip(&mut circuit, |c| c.pick_selected_pair_wire(1, 3));
            assert!(circuit.restore(false));
            assert_round_trip(&mut circuit, |c| c.pick_selected_pair_wire(0, 3));
            assert!(circuit.restore(false));
            assert_eq!(circuit.selected_gate().unwrap().pair_wires(), [3, 1]);
            assert_eq!(circuit.selected_gate().unwrap().id(), id);

            if matches!(preset.operation, GateType::RXX | GateType::RYY | GateType::RZZ) {
                assert_eq!(circuit.selected_gate().unwrap().connection_style(), ConnectionStyle::WireBreaks);
                assert_round_trip(&mut circuit, |c| c.set_selected_connection_style(ConnectionStyle::ConnectionMarkers));
                assert!(circuit.restore(false));
                assert_eq!(circuit.selected_gate().unwrap().connection_style(), ConnectionStyle::ConnectionMarkers);
                assert_round_trip(&mut circuit, |c| { c.set_selected_connection_style(ConnectionStyle::WireBreaks); });
                assert_round_trip(&mut circuit, |c| { c.apply_label("wide label"); });
                assert_round_trip(&mut circuit, |c| { c.apply_render_latex(false); });
            }

            let before = circuit.document.clone();
            assert!(circuit.pair_pick_disabled_reason(0, 4).is_some());
            circuit.pick_selected_pair_wire(0, 4);
            assert!(circuit.operand_notice().is_some());
            assert_eq!(circuit.document, before);
            circuit.document.remove(id);
            circuit.clear_selection();
        }

        // The phase label and LaTeX flag edit and undo like a box gate's.
        circuit.click_empty_cell(Coordinate { row: 0, column: 1 });
        let id = circuit.place_pending_preset(&CONTROLLED_PHASE_PRESET).unwrap();
        assert_round_trip(&mut circuit, |c| {
            c.apply_label(r"\pi/2");
        });
        assert!(circuit.restore(false));
        assert_eq!(circuit.document.gate(id).unwrap().label, r"\pi/2");
        assert_round_trip(&mut circuit, |c| { c.apply_render_latex(false); });
    }

    #[test]
    fn interaction_presets_place_selected_math_labeled_rotations() {
        use crate::utils::gate_preset::INTERACTION_PRESETS;
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        for (column, (preset, subscript)) in INTERACTION_PRESETS.iter().zip(["XX", "YY", "ZZ"]).enumerate() {
            let id = place_preset(&mut circuit, 0, column, preset);
            let gate = circuit.document.gate(id).unwrap();
            assert_eq!(gate.operation(), &preset.operation);
            assert_eq!(gate.label, preset.label);
            assert!(gate.render_latex);
            assert_eq!(preset.subscript, Some(subscript));
            assert_eq!(gate.pair_wires(), [0, 1]);
            assert_eq!(circuit.selected_gate().unwrap().id(), id);
        }
    }

    #[gpui::test]
    fn unavailable_text_font_keeps_its_name_and_draws_the_default(cx: &mut gpui::TestAppContext) {
        use gpui_kit::TextStyle;
        let _guard = lock_ids();
        let name = "Not A Real Font Family";
        let mut circuit = Circuit::default();
        cx.update(|cx| circuit.set_text_font(name, cx));

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("missing-font.qcd");
        crate::project_file::Project::capture(circuit.document()).write(&path).unwrap();
        let reopened = crate::project_file::Project::read(&path).unwrap();
        assert_eq!(reopened.text_font(), name);

        cx.update(|cx| {
            let text_system = cx.text_system().clone();
            assert!(!crate::fonts::available(name, &text_system));
            assert_eq!(crate::fonts::fallback_notice(name, false).as_deref(), Some("Not A Real Font Family is not installed; using New Computer Modern."));
            let style = crate::fonts::figure_text_style(&TextStyle::default(), reopened.text_font(), &text_system);
            assert_eq!(style.font_family, crate::fonts::DEFAULT_FAMILY);
        });
    }

    #[gpui::test]
    fn text_font_change_is_one_undo_step(cx: &mut gpui::TestAppContext) {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let steps = circuit.history.undo_len();
        cx.update(|cx| circuit.set_text_font(" Serif ", cx));
        assert_eq!(circuit.document.text_font(), "Serif");
        assert_eq!(circuit.history.undo_len(), steps + 1);
        // Re-choosing the current name records nothing.
        cx.update(|cx| circuit.set_text_font("Serif", cx));
        assert_eq!(circuit.history.undo_len(), steps + 1);
        assert!(circuit.restore(true));
        assert_eq!(circuit.document.text_font(), crate::fonts::DEFAULT_FAMILY);
        assert!(circuit.restore(false));
        assert_eq!(circuit.document.text_font(), "Serif");
    }

    #[gpui::test]
    fn math_font_change_recompiles_labels_and_is_one_undo_step(cx: &mut gpui::TestAppContext) {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let id = circuit.document.place(GateType::SingleQubit, 0, vec![0], r"\theta").unwrap();
        let steps = circuit.history.undo_len();
        let default_svg = cx.update(|cx| {
            circuit.sync_labels(cx);
            circuit.latex_label(id).read(cx).compiled_svg().unwrap().0
        });

        cx.update(|cx| circuit.set_math_font(" STIX Two Math ", cx));
        assert_eq!(circuit.document.math_font(), "STIX Two Math");
        assert_eq!(circuit.history.undo_len(), steps + 1);
        let stix_svg = cx.update(|cx| circuit.latex_label(id).read(cx).compiled_svg().unwrap().0);
        assert_ne!(default_svg, stix_svg, "the label must be typeset again in the new font");

        // Re-choosing the current name records nothing.
        cx.update(|cx| circuit.set_math_font("STIX Two Math", cx));
        assert_eq!(circuit.history.undo_len(), steps + 1);

        let restored = cx.update(|cx| {
            assert!(circuit.undo(cx));
            circuit.latex_label(id).read(cx).compiled_svg().unwrap().0
        });
        assert_eq!(circuit.document.math_font(), crate::fonts::DEFAULT_MATH_FAMILY);
        assert_eq!(restored, default_svg);
    }

    #[test]
    fn result_style_defaults_to_arrow_and_changes_in_one_undo_step() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.click_empty_cell(Coordinate { row: 0, column: 0 });
        circuit.place_pending_gate(GateType::Measurement, "").unwrap();
        assert_eq!(circuit.selected_gate().unwrap().result_style(), ResultStyle::Arrow);
        assert_round_trip(&mut circuit, |c| c.set_selected_result_style(ResultStyle::Join));
        assert!(circuit.restore(false));
        assert_eq!(circuit.selected_gate().unwrap().result_style(), ResultStyle::Join);
        // Re-choosing the current style records nothing.
        let before = circuit.document.clone();
        let steps = circuit.history.undo_len();
        circuit.set_selected_result_style(ResultStyle::Join);
        assert_eq!(circuit.document, before);
        assert_eq!(circuit.history.undo_len(), steps);
        assert!(circuit.restore(true));
    }

    #[test]
    fn result_style_is_ignored_for_non_measurements() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.click_empty_cell(Coordinate { row: 0, column: 0 });
        circuit.place_pending_gate(GateType::SingleQubit, "H").unwrap();
        let before = circuit.document.clone();
        let steps = circuit.history.undo_len();
        circuit.set_selected_result_style(ResultStyle::Join);
        assert_eq!(circuit.document, before);
        assert_eq!(circuit.history.undo_len(), steps);
    }

    #[test]
    fn swap_style_defaults_to_cross_and_changes_in_one_undo_step() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.click_empty_cell(Coordinate { row: 0, column: 0 });
        let id = circuit.place_pending_gate(GateType::Swap, "").unwrap();
        assert_eq!(circuit.selected_gate().unwrap().swap_style(), SwapStyle::Cross);
        assert_round_trip(&mut circuit, |c| c.set_selected_swap_style(SwapStyle::Crossing));
        assert!(circuit.restore(false));
        assert_eq!(circuit.selected_gate().unwrap().swap_style(), SwapStyle::Crossing);
        // Re-choosing the current style records nothing.
        let before = circuit.document.clone();
        circuit.set_selected_swap_style(SwapStyle::Crossing);
        assert_eq!(circuit.document, before);
        assert!(circuit.restore(true));
        assert_eq!(circuit.selected_gate().unwrap().swap_style(), SwapStyle::Cross);
        assert_eq!(circuit.selected_gate().unwrap().id(), id);
        // The style does not apply to other gates.
        let h = placed(&mut circuit, 2, 2, "H");
        circuit.select_gate(h);
        circuit.set_selected_swap_style(SwapStyle::Crossing);
        assert_eq!(circuit.document.gate(h).unwrap().swap_style(), SwapStyle::Cross);
    }

    #[test]
    fn cnot_palette_reason_follows_the_pending_cell() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        assert_eq!(circuit.cnot_unavailable_reason(), None);
        circuit.click_empty_cell(Coordinate { row: 1, column: 0 });
        assert_eq!(circuit.cnot_unavailable_reason(), None);
        circuit.document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        circuit.document.place(GateType::SingleQubit, 0, vec![2], "H").unwrap();
        assert_eq!(circuit.cnot_unavailable_reason(), Some(gate_selector::CNOT_UNAVAILABLE));
    }

    fn place_preset(circuit: &mut Circuit, row: usize, column: usize, preset: &GatePreset) -> GateId {
        circuit.click_empty_cell(Coordinate { row, column });
        circuit.place_pending_preset(preset).unwrap()
    }

    #[test]
    fn every_preset_places_a_selected_single_qubit_gate() {
        use crate::utils::gate_preset::{FIXED_PRESETS, ROTATION_PRESETS};
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        let mut labels = Vec::new();
        for (index, preset) in FIXED_PRESETS.iter().chain(&ROTATION_PRESETS).enumerate() {
            let id = place_preset(&mut circuit, index / 10, index % 10, preset);
            assert!(circuit.is_selected(id));
            let gate = circuit.document.gate(id).unwrap();
            assert_eq!(gate.operation(), &GateType::SingleQubit);
            assert_eq!(gate.render_latex, preset.subscript.is_some());
            assert_eq!(gate.label, preset.label);
            labels.push(gate.label.clone());
        }
        assert_eq!(
            labels,
            ["I", "X", "Y", "Z", "H", "S", "S†", "T", "T†", "U", r"R_x(\theta)", r"R_y(\theta)", r"R_z(\theta)"]
        );
    }

    #[test]
    fn pending_cell_on_a_classical_wire_is_reported() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(3, 2).unwrap();
        assert!(circuit.document.set_wire_classical(1, true));
        circuit.click_empty_cell(Coordinate { row: 1, column: 0 });
        assert_eq!(circuit.pending_wire_state(), Some(WireState::Classical));
        circuit.click_empty_cell(Coordinate { row: 0, column: 0 });
        assert_eq!(circuit.pending_wire_state(), Some(WireState::Quantum));
    }

    #[test]
    fn preset_label_edit_keeps_gate_type() {
        use crate::utils::gate_preset::{FIXED_PRESETS, ROTATION_PRESETS};
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        for (column, preset) in [&FIXED_PRESETS[1], &ROTATION_PRESETS[0]].into_iter().enumerate() {
            let id = place_preset(&mut circuit, 0, column, preset);
            circuit.apply_label(r"R_x(\pi/2)");
            let gate = circuit.document.gate(id).unwrap();
            assert_eq!(gate.label, r"R_x(\pi/2)");
            assert_eq!(gate.operation(), &GateType::SingleQubit);
        }
    }

    #[test]
    fn ending_a_wire_and_resetting_it_are_single_undoable_steps() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(2, 6).unwrap();
        let meter = circuit.document.place(GateType::Measurement, 1, vec![0], "").unwrap();
        circuit.select_gate(meter);
        let before = circuit.document.clone();
        circuit.set_selected_meter_output(MeterOutput::End);
        let ended = circuit.document.clone();
        assert_eq!(circuit.selected_gate().unwrap().meter_output(), MeterOutput::End);
        assert!(circuit.restore(true)); assert_eq!(circuit.document, before);
        assert!(circuit.restore(false)); assert_eq!(circuit.document, ended);

        // The ended cell reports its state, and a Reset can be placed there in one step.
        circuit.click_empty_cell(Coordinate { row: 0, column: 3 });
        assert_eq!(circuit.pending_wire_state(), Some(WireState::Inactive));
        let reset = circuit.place_pending_gate(GateType::Reset, "").unwrap();
        let restarted = circuit.document.clone();
        assert_eq!(circuit.document.wire_state(0, 3), WireState::Quantum);
        assert!(circuit.restore(true)); assert_eq!(circuit.document, ended);
        assert!(circuit.restore(false)); assert_eq!(circuit.document, restarted);
        assert!(circuit.document.gate(reset).is_some());
    }

    #[test]
    fn edits_that_would_strand_later_gates_are_blocked_with_a_notice_and_no_history() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(2, 6).unwrap();
        let meter = circuit.document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        circuit.document.set_classical_output(meter, false);
        circuit.document.place(GateType::SingleQubit, 2, vec![0], "H").unwrap();
        circuit.select_gate(meter);
        let before = circuit.document.clone();
        circuit.set_selected_meter_output(MeterOutput::End);
        assert_eq!(circuit.document, before);
        assert!(circuit.operand_notice().unwrap().contains("Reset"));
        assert!(!circuit.restore(true), "no history step was recorded");

        // Deleting a Reset that later gates rely on is blocked with a notice too.
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(1, 6).unwrap();
        let meter = circuit.document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        circuit.document.set_meter_output(meter, MeterOutput::End);
        let reset = circuit.document.place(GateType::Reset, 1, vec![0], "").unwrap();
        circuit.document.place(GateType::SingleQubit, 2, vec![0], "H").unwrap();
        let before = circuit.document.clone();
        circuit.remove_gate(reset);
        assert_eq!(circuit.document, before);
        assert!(circuit.operand_notice().unwrap().contains("Reset"));
    }

    #[test]
    fn moving_a_reset_that_strands_a_gate_explains_why() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(2, 6).unwrap();
        let meter = circuit.document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        circuit.document.set_meter_output(meter, MeterOutput::End);
        let reset = circuit.document.place(GateType::Reset, 1, vec![0], "").unwrap();
        circuit.document.place(GateType::SingleQubit, 3, vec![0], "H").unwrap();
        circuit.select_gate(reset);
        let before = circuit.document.clone();
        circuit.set_selected_operands(vec![1], 0);
        assert_eq!(circuit.document, before);
        assert!(circuit.operand_notice().unwrap().contains("restart the wire with a Reset"), "{:?}", circuit.operand_notice());
    }

    fn circuit_with_gates() -> (Circuit, GateId, GateId, GateId) {
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(3, 6).unwrap();
        let a = circuit.document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let b = circuit.document.place(GateType::CNOT, 1, vec![0, 1], "").unwrap();
        let c = circuit.document.place(GateType::SingleQubit, 3, vec![2], "U").unwrap();
        (circuit, a, b, c)
    }

    #[test]
    fn multi_selection_edits_nothing_in_the_properties_target_and_deletes_in_one_step() {
        let _guard = lock_ids();
        let (mut circuit, a, b, c) = circuit_with_gates();
        circuit.select_gate(a);
        circuit.toggle_gate(b);
        assert_eq!(circuit.selection_count(), 2);
        assert!(circuit.selected_gate().is_none());
        assert!(circuit.is_selected(a) && circuit.is_selected(b) && !circuit.is_selected(c));
        let before = circuit.document.clone();
        assert_eq!(circuit.remove_selected_gate(), Ok(None));
        assert_eq!(circuit.document.gates().count(), 1);
        assert_eq!(circuit.selection_count(), 0);
        assert!(circuit.restore(true));
        assert_eq!(circuit.document, before);
        assert!(!circuit.restore(true), "deleting two gates was a single undo step");
    }

    #[test]
    fn single_gate_delete_keeps_its_inline_notice_when_blocked() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(2, 6).unwrap();
        let meter = circuit.document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        circuit.document.set_meter_output(meter, MeterOutput::End);
        let reset = circuit.document.place(GateType::Reset, 1, vec![0], "").unwrap();
        circuit.document.place(GateType::SingleQubit, 2, vec![0], "H").unwrap();
        let other = circuit.document.place(GateType::SingleQubit, 1, vec![1], "X").unwrap();
        circuit.select_gate(reset);
        assert_eq!(circuit.remove_selected_gate(), Ok(None));
        assert!(circuit.operand_notice().unwrap().contains("Reset"));
        assert!(circuit.document.gate(reset).is_some());
        // Several gates report in the result and change nothing.
        circuit.toggle_gate(other);
        let before = circuit.document.clone();
        let error = circuit.remove_selected_gate().unwrap_err();
        assert!(error.contains("Reset"), "{error}");
        assert_eq!(circuit.document, before);
        assert_eq!(circuit.selection_count(), 2);
    }

    #[test]
    fn copy_then_paste_at_the_pending_cell_is_one_undo_step_with_growth_and_selection() {
        let _guard = lock_ids();
        let (mut circuit, a, b, _) = circuit_with_gates();
        circuit.document.fit_columns();
        circuit.select_gate(a);
        circuit.toggle_gate(b);
        assert_eq!(circuit.copy_selection(), Ok(None));
        assert!(circuit.has_clipboard());
        circuit.click_empty_cell(Coordinate { row: 1, column: 4 });
        let before = circuit.document.clone();
        assert_eq!(circuit.paste_gates(), Ok(None));
        // The block spans columns 4 and 5 and rows 1-2; the grid grew in the same step.
        assert_eq!(circuit.document.gates().count(), 5);
        assert_eq!(circuit.document.columns(), 5 + 1 + 2);
        assert_eq!(circuit.selection_count(), 2);
        assert!(!circuit.is_selected(a) && !circuit.is_selected(b));
        assert_eq!(circuit.pending_cell(), None);
        assert!(circuit.restore(true));
        assert_eq!(circuit.document, before);
        assert!(!circuit.restore(true));
    }

    #[test]
    fn a_refused_paste_changes_nothing_and_says_why() {
        let _guard = lock_ids();
        let (mut circuit, a, b, _) = circuit_with_gates();
        assert_eq!(circuit.paste_gates().unwrap_err(), "Nothing to paste. Copy or cut some gates first.");
        circuit.select_gate(a);
        circuit.toggle_gate(b);
        circuit.copy_selection().unwrap();
        let before = circuit.document.clone();
        // Occupied.
        // The block's CNOT would land on the U gate at row 2, column 3.
        circuit.click_empty_cell(Coordinate { row: 1, column: 2 });
        assert!(circuit.paste_gates().unwrap_err().contains("overlap"));
        // Too tall for the wires left.
        circuit.editor.force_pending(Coordinate { row: 2, column: 4 });
        assert!(circuit.paste_gates().unwrap_err().contains("wires"));
        assert_eq!(circuit.document, before);
        assert!(!circuit.restore(true), "refusals leave no history");
        assert_eq!(circuit.pending_cell(), Some(Coordinate { row: 2, column: 4 }));
    }

    #[test]
    fn paste_without_a_pending_cell_goes_right_of_the_content_and_duplicate_right_of_the_selection() {
        let _guard = lock_ids();
        let (mut circuit, a, _, c) = circuit_with_gates();
        circuit.select_gate(a);
        circuit.copy_selection().unwrap();
        circuit.clear_selection();
        assert_eq!(circuit.paste_gates(), Ok(None));
        let pasted = circuit.selected_gate().unwrap();
        assert_eq!((pasted.column(), pasted.operands().to_vec()), (4, vec![0]));
        // Duplicate the U gate (column 3): first free column to its right on its wire is 4.
        circuit.select_gate(c);
        let clipboard = circuit.clipboard.clone();
        assert_eq!(circuit.duplicate_gates(), Ok(None));
        assert_eq!(circuit.clipboard, clipboard, "duplicate leaves the clipboard alone");
        let copy = circuit.selected_gate().unwrap();
        assert_eq!((copy.column(), copy.operands().to_vec(), copy.label.as_str()), (4, vec![2], "U"));
        assert_eq!(circuit.document.gates().count(), 5);
    }

    #[test]
    fn cut_removes_in_one_step_and_paste_restores_elsewhere() {
        let _guard = lock_ids();
        let (mut circuit, a, b, c) = circuit_with_gates();
        circuit.select_gate(a);
        circuit.toggle_gate(b);
        let before = circuit.document.clone();
        assert_eq!(circuit.cut_selection(), Ok(None));
        assert_eq!(circuit.document.gates().count(), 1);
        assert!(circuit.document.gate(c).is_some());
        assert!(circuit.restore(true));
        assert_eq!(circuit.document, before);
        // A cut refused by wire rules keeps the clipboard and the gates.
        let mut blocked = Circuit::default();
        blocked.document = CircuitDocument::new(2, 6).unwrap();
        let meter = blocked.document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        blocked.document.set_meter_output(meter, MeterOutput::End);
        let reset = blocked.document.place(GateType::Reset, 1, vec![0], "").unwrap();
        blocked.document.place(GateType::SingleQubit, 2, vec![0], "H").unwrap();
        let other = blocked.document.place(GateType::SingleQubit, 1, vec![1], "X").unwrap();
        blocked.select_gate(other);
        blocked.copy_selection().unwrap();
        let kept = blocked.clipboard.clone();
        blocked.select_gate(reset);
        blocked.toggle_gate(other);
        let before = blocked.document.clone();
        assert!(blocked.cut_selection().unwrap_err().contains("Reset"));
        assert_eq!(blocked.document, before);
        assert_eq!(blocked.clipboard, kept);
        assert_eq!(blocked.selection_count(), 2);
    }

    #[test]
    fn marquee_replaces_or_extends_the_selection() {
        let _guard = lock_ids();
        let (mut circuit, a, b, c) = circuit_with_gates();
        let geometry = GridGeometry {
            columns: (0..6).map(|column| (column as f32 * 50.0, column as f32 * 50.0 + 40.0)).collect(),
            top: 0.0,
            pitch: 50.0,
            cell: 40.0,
        };
        let rect = |left, top, right, bottom| PixelRect::from_corners((left, top), (right, bottom));
        circuit.select_in_marquee(&geometry, rect(0.0, 0.0, 140.0, 100.0), false);
        assert_eq!(circuit.editor.selection(), [a, b]);
        circuit.select_in_marquee(&geometry, rect(140.0, 90.0, 190.0, 140.0), true);
        assert_eq!(circuit.editor.selection(), [a, b, c]);
        circuit.select_in_marquee(&geometry, rect(0.0, 0.0, 5.0, 5.0), true);
        assert_eq!(circuit.selection_count(), 3, "an empty additive marquee keeps the selection");
        circuit.select_in_marquee(&geometry, rect(1000.0, 1000.0, 1010.0, 1010.0), false);
        assert_eq!(circuit.selection_count(), 0);
        circuit.select_all();
        assert_eq!(circuit.selection_count(), 3);
    }

    #[test]
    fn duplicating_a_conditioned_gate_whose_source_is_not_selected_pastes_beside_it() {
        let _guard = lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(4, 8).unwrap();
        circuit.document.set_wire_classical(0, true);
        let meter = circuit.document.place(GateType::Measurement, 0, vec![1], "").unwrap();
        circuit.document.set_meter_output(meter, MeterOutput::Quantum);
        circuit.document.set_result_wire(meter, Some(0)).unwrap();
        let x = circuit.document.place(GateType::SingleQubit, 2, vec![3], "X").unwrap();
        circuit.document.set_condition_source(x, Some(meter)).unwrap();
        circuit.select_gate(x);
        let outcome = circuit.duplicate_gates().unwrap();
        assert!(outcome.unwrap().contains("1 measurement connection"));
        let copy = circuit.selected_gate().unwrap();
        assert_eq!((copy.column(), copy.operands().to_vec(), copy.condition_source()), (3, vec![3], None));
    }

    #[test]
    fn cut_then_paste_returns_to_the_original_row_and_empty_shift_marquee_is_a_no_op() {
        let _guard = lock_ids();
        let (mut circuit, _, _, c) = circuit_with_gates();
        circuit.select_gate(c);
        circuit.cut_selection().unwrap();
        circuit.clear_selection();
        circuit.paste_gates().unwrap();
        assert_eq!(circuit.selected_gate().unwrap().operands(), [2]);
        circuit.click_empty_cell(Coordinate { row: 0, column: 5 });
        let epoch = circuit.selection_epoch();
        let geometry = GridGeometry { columns: vec![(0.0, 40.0)], top: 0.0, pitch: 50.0, cell: 40.0 };
        circuit.select_in_marquee(&geometry, PixelRect::from_corners((900.0, 900.0), (910.0, 910.0)), true);
        assert_eq!((circuit.pending_cell(), circuit.selection_epoch()), (Some(Coordinate { row: 0, column: 5 }), epoch));
    }

    /// Open controls of the selected gate, and whether its condition is open.
    fn open_state(circuit: &Circuit) -> (Vec<usize>, bool) {
        let gate = circuit.selected_gate().unwrap();
        (gate.open_controls().to_vec(), gate.condition_open())
    }

    /// Checks the edit is one undo step, and leaves it applied.
    fn apply(circuit: &mut Circuit, edit: impl FnOnce(&mut Circuit)) {
        assert_round_trip(circuit, edit);
        assert!(circuit.restore(false));
    }

    #[test]
    fn open_controls_are_one_undo_step_each_and_follow_their_control() {
        let _guard = crate::models::test_support::lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(5, 4).unwrap();
        let id = circuit.document.place_cnot(0, vec![0, 1, 2], 2, "").unwrap();
        circuit.select_gate(id);
        apply(&mut circuit, |c| c.set_selected_control_open(1, true));
        assert_eq!(open_state(&circuit).0, [1]);
        // No change and not a control: no history.
        let before = circuit.document.clone();
        circuit.set_selected_control_open(1, true);
        circuit.set_selected_control_open(2, true);
        assert_eq!(circuit.document, before);
        // Another control toggled off keeps the state.
        circuit.pick_selected_cnot_wire(0, CnotRole::Control, true);
        assert_eq!(open_state(&circuit).0, [1]);
        // The control moves to another wire and takes its state along.
        circuit.pick_selected_cnot_wire(3, CnotRole::Control, false);
        assert_eq!(open_state(&circuit).0, [3]);
        // Swapping control and target keeps it on the control.
        circuit.swap_selected_operands();
        assert_eq!(open_state(&circuit).0, [2]);
        // A control that becomes a target loses it, for good.
        circuit.pick_selected_cnot_wire(4, CnotRole::Control, true);
        circuit.pick_selected_cnot_wire(2, CnotRole::Target, true);
        assert_eq!(open_state(&circuit).0, [] as [usize; 0]);
        circuit.pick_selected_cnot_wire(2, CnotRole::Control, true);
        assert_eq!(open_state(&circuit).0, [] as [usize; 0]);
    }

    #[test]
    fn open_ends_of_a_pair_gate_follow_the_end() {
        let _guard = crate::models::test_support::lock_ids();
        for operation in [GateType::CZ, GateType::ControlledPhase] {
            let mut circuit = Circuit::default();
            circuit.document = CircuitDocument::new(3, 3).unwrap();
            let id = circuit.document.place(operation, 0, vec![0, 1], "").unwrap();
            circuit.select_gate(id);
            apply(&mut circuit, |c| c.set_selected_control_open(0, true));
            circuit.pick_selected_pair_wire(0, 2);
            assert_eq!(open_state(&circuit).0, [2]);
            // Choosing the other end's wire exchanges the two.
            circuit.pick_selected_pair_wire(0, 1);
            assert_eq!(open_state(&circuit).0, [1]);
        }
    }

    #[test]
    fn copy_cut_paste_duplicate_and_rows_keep_open_controls_and_conditions() {
        let _guard = crate::models::test_support::lock_ids();
        let mut document = CircuitDocument::new(3, 6).unwrap();
        let meter = document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        document.set_meter_output(meter, MeterOutput::Quantum);
        document.set_wire_classical(2, true);
        document.set_result_wire(meter, Some(2)).unwrap();
        let x = document.place(GateType::SingleQubit, 1, vec![1], "X").unwrap();
        document.set_condition_source(x, Some(meter)).unwrap();
        assert!(document.set_condition_open(x, true));
        let cz = document.place(GateType::CZ, 2, vec![0, 1], "").unwrap();
        assert!(document.set_control_open(cz, 1, true));
        // Pasted beside the originals, both with and without the measurement.
        for ids in [vec![meter, x, cz], vec![x, cz]] {
            let clipboard = crate::models::Clipboard::capture(&document, &ids).unwrap();
            let origin = Coordinate { row: clipboard.origin_row(), column: 3 };
            let mut wider = document.clone();
            wider.fit_columns();
            let pasted = clipboard.paste_in_free_space(&wider, origin.row, origin.column).unwrap();
            let copies: Vec<_> = pasted.ids.iter().map(|&id| pasted.document.gate(id).unwrap()).collect();
            let gate = copies.iter().find(|gate| *gate.operation() == GateType::SingleQubit).unwrap();
            // A condition that is dropped takes its open state with it.
            assert_eq!(gate.condition_open(), gate.condition_source().is_some());
            assert_eq!(gate.condition_source().is_some(), ids.contains(&meter));
            let copy = copies.iter().find(|gate| *gate.operation() == GateType::CZ).unwrap();
            assert_eq!(copy.open_controls(), [1]);
        }
        // Pasting lower moves the open wire with the gate.
        let clipboard = crate::models::Clipboard::capture(&document, &[cz]).unwrap();
        let plain = CircuitDocument::new(3, 6).unwrap();
        let pasted = clipboard.paste(&plain, Coordinate { row: 1, column: 3 }).unwrap();
        assert_eq!(pasted.document.gate(pasted.ids[0]).unwrap().open_controls(), [2]);
        // Adding a wire changes nothing.
        assert!(document.set_rows(4));
        assert_eq!(document.gate(cz).unwrap().open_controls(), [1]);
    }

    #[test]
    fn open_condition_is_undoable_kept_across_sources_and_cleared_with_the_condition() {
        let _guard = crate::models::test_support::lock_ids();
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(4, 4).unwrap();
        let mut meters = Vec::new();
        for (column, (measured, result)) in [(0, 2), (1, 3)].into_iter().enumerate() {
            let meter = circuit.document.place(GateType::Measurement, column, vec![measured], "").unwrap();
            circuit.document.set_meter_output(meter, MeterOutput::Quantum);
            circuit.document.set_wire_classical(result, true);
            circuit.document.set_result_wire(meter, Some(result)).unwrap();
            meters.push(meter);
        }
        let x = circuit.document.place(GateType::SingleQubit, 2, vec![1], "X").unwrap();
        circuit.select_gate(x);
        // Without a condition there is nothing to open.
        let before = circuit.document.clone();
        circuit.set_selected_condition_open(true);
        assert_eq!(circuit.document, before);
        circuit.set_selected_condition_source(Some(meters[0]));
        apply(&mut circuit, |c| c.set_selected_condition_open(true));
        circuit.set_selected_condition_source(Some(meters[1]));
        assert_eq!(open_state(&circuit).1, true);
        apply(&mut circuit, |c| c.set_selected_condition_source(None));
        circuit.set_selected_condition_source(Some(meters[0]));
        assert_eq!(open_state(&circuit).1, false);
    }

    /// A circuit with wire 0 measured into classical wire 3, and the meter.
    fn with_measured_result(columns: usize) -> (Circuit, GateId) {
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(5, columns).unwrap();
        circuit.document.set_wire_classical(3, true);
        let meter = circuit.document.place(GateType::Measurement, 0, vec![0], "").unwrap();
        circuit.document.set_meter_output(meter, MeterOutput::Quantum);
        circuit.document.set_result_wire(meter, Some(3)).unwrap();
        (circuit, meter)
    }

    #[test]
    fn a_conditioned_gate_cannot_be_rewired_to_cover_its_classical_wire() {
        let _guard = lock_ids();
        let cases = [
            (GateType::MultiQubit, false, "box would cover"),
            (GateType::RXX, false, "box would cover"),
            (GateType::RYY, false, "box would cover"),
            (GateType::RZZ, false, "box would cover"),
            (GateType::Swap, true, "Crossing wires"),
        ];
        for (operation, crossing, reason) in cases {
            let (mut circuit, meter) = with_measured_result(4);
            let gate = circuit.document.place(operation.clone(), 1, vec![1, 2], "U").unwrap();
            if crossing {
                circuit.document.set_swap_style(gate, crate::utils::SwapStyle::Crossing);
            }
            circuit.document.set_condition_source(gate, Some(meter)).unwrap();
            circuit.select_gate(gate);
            let before = circuit.document.clone();
            circuit.set_selected_operands(vec![1, 4], 0);
            assert_eq!(circuit.document, before, "{operation:?}");
            let notice = circuit.operand_notice().unwrap();
            assert!(notice.contains(reason), "{operation:?}: {notice}");
            assert!(!circuit.restore(true), "a refusal leaves no history");
            // Without the condition the same change is allowed.
            circuit.document.set_condition_source(gate, None).unwrap();
            circuit.set_selected_operands(vec![1, 4], 0);
            assert_eq!(circuit.document.gate(gate).unwrap().operands(), [1, 4], "{operation:?}");
        }
    }

    /// Operation, wires, condition value and whether it has one, of every
    /// selected gate but the meter.
    fn conditions(circuit: &Circuit) -> Vec<(String, Vec<usize>, bool, bool)> {
        let mut gates: Vec<_> = circuit.editor.selection().iter()
            .filter_map(|&id| circuit.document.gate(id))
            .filter(|gate| *gate.operation() != GateType::Measurement)
            .collect();
        gates.sort_by_key(|gate| gate.column());
        gates.iter().map(|gate| {
            let source = gate.condition_source().and_then(|id| circuit.document.gate(id));
            // The source must be one of the selected gates, not the original.
            let own = source.is_some_and(|meter| circuit.is_selected(meter.id()));
            (format!("{:?}", gate.operation()), gate.operands().to_vec(), gate.condition_open(), own)
        }).collect()
    }

    #[test]
    fn copy_cut_paste_duplicate_and_undo_keep_conditions_on_multi_wire_gates() {
        let _guard = lock_ids();
        let (mut circuit, meter) = with_measured_result(6);
        // A CNOT around the classical wire, a block and a crossing SWAP above it.
        let cnot = circuit.document.place(GateType::CNOT, 1, vec![1, 4], "").unwrap();
        let block = circuit.document.place(GateType::MultiQubit, 2, vec![1, 2], "U").unwrap();
        let swap = circuit.document.place(GateType::Swap, 3, vec![1, 2], "").unwrap();
        circuit.document.set_swap_style(swap, crate::utils::SwapStyle::Crossing);
        for gate in [cnot, block, swap] {
            circuit.document.set_condition_source(gate, Some(meter)).unwrap();
        }
        circuit.document.set_condition_open(block, true);
        let expected = [
            ("CNOT".to_string(), vec![1, 4], false, true),
            ("MultiQubit".to_string(), vec![1, 2], true, true),
            ("Swap".to_string(), vec![1, 2], false, true),
        ];
        let select = |circuit: &mut Circuit| {
            circuit.select_gate(meter);
            for gate in [cnot, block, swap] {
                circuit.toggle_gate(gate);
            }
        };
        let original = circuit.document.clone();

        select(&mut circuit);
        assert_eq!(conditions(&circuit), expected);
        circuit.copy_selection().unwrap();
        circuit.clear_selection();
        apply(&mut circuit, |c| {
            assert_eq!(c.paste_gates(), Ok(None));
            assert_eq!(conditions(c), expected);
        });
        assert_eq!(circuit.document.gates().count(), 8);
        assert!(circuit.restore(true));
        assert_eq!(circuit.document, original);

        select(&mut circuit);
        apply(&mut circuit, |c| {
            assert_eq!(c.duplicate_gates(), Ok(None));
            assert_eq!(conditions(c), expected);
        });
        assert_eq!(circuit.document.gates().count(), 8);
        assert!(circuit.restore(true));

        select(&mut circuit);
        apply(&mut circuit, |c| assert_eq!(c.cut_selection(), Ok(None)));
        assert_eq!(circuit.document.gates().count(), 0);
        apply(&mut circuit, |c| {
            assert_eq!(c.paste_gates(), Ok(None));
            assert_eq!(conditions(c), expected);
        });
        assert!(circuit.restore(true));
        assert!(circuit.restore(true));
        assert_eq!(circuit.document, original);

        // Without the meter the gates paste, unconditioned, and it says so.
        circuit.select_gate(block);
        let note = circuit.duplicate_gates().unwrap().unwrap();
        assert!(note.contains("could not be kept"), "{note}");
        assert_eq!(circuit.selected_gate().unwrap().condition_source(), None);
    }

    #[test]
    fn end_label_edits_are_single_undo_steps_and_row_changes_undo_exactly() {
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(4, 3).unwrap();
        for side in [LabelSide::Left, LabelSide::Right] {
            // Add, edit, resize, shrink to one wire and remove.
            for (first, last, text, replacing) in [(0, 1, "a", None), (0, 1, "b", Some(0)), (0, 3, "b", Some(0)), (0, 0, "b", Some(0)), (0, 0, "", Some(0))] {
                let before = circuit.document.clone();
                let steps = circuit.history.undo_len();
                circuit.set_end_label(side, first, last, text, false, replacing).unwrap();
                assert_eq!(circuit.history.undo_len(), steps + 1);
                let after = circuit.document.clone();
                assert!(circuit.restore(true));
                assert_eq!(circuit.document, before);
                assert!(circuit.restore(false));
                assert_eq!(circuit.document, after);
                // Saying the same again records nothing.
                circuit.set_end_label(side, first, last, text, false, (!text.is_empty()).then_some(0)).unwrap();
                assert_eq!(circuit.history.undo_len(), steps + 1);
            }
        }
        circuit.set_end_label(LabelSide::Left, 1, 3, "register", false, None).unwrap();
        let before = circuit.document.clone();
        circuit.set_rows(2);
        assert_eq!(circuit.document.wire_label(1).map(|label| label.text.as_str()), Some("register"));
        assert!(circuit.restore(true));
        assert_eq!(circuit.document, before);
        circuit.set_rows(1);
        assert_eq!(circuit.document, before);
        assert!(circuit.resize_notice.as_ref().is_some_and(|notice| notice.contains("labeled wire")));
    }

    /// Random label, row and wire-type edits: no wire end ever holds two things,
    /// every state saves and reopens, and undo and redo are exact.
    #[test]
    fn random_label_edits_keep_one_thing_per_wire_end() {
        let _guard = lock_ids();
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % below as u64) as usize
        };
        let mut circuit = Circuit::default();
        circuit.document = CircuitDocument::new(5, 3).unwrap();
        let mut states = vec![circuit.document.clone()];
        let (mut refused, mut braced) = (0, 0);
        for _ in 0..2000 {
            let rows = circuit.document.rows();
            let steps = circuit.history.undo_len();
            match next(10) {
                0 => circuit.set_rows(1 + next(7) as i64),
                1 => circuit.set_wire_classical(next(rows), next(2) == 0),
                _ => {
                    let side = [LabelSide::Left, LabelSide::Right][next(2)];
                    let first = next(rows);
                    let last = first + next(4).min(rows - 1 - first);
                    let text = ["", "a", "b", r"|0\rangle"][next(4)];
                    let replacing = (next(2) == 0).then(|| next(rows));
                    let held = |wire: usize| circuit.document.end_label(side, wire);
                    let replaced = replacing.and_then(held);
                    let free = (first..=last).all(|wire| held(wire).is_none_or(|label| Some(label) == replaced));
                    let before = circuit.document.clone();
                    let result = circuit.set_end_label(side, first, last, text, next(2) == 0, replacing);
                    assert_eq!(result.is_ok(), free);
                    if result.is_err() {
                        assert_eq!(circuit.document, before);
                        refused += 1;
                    }
                }
            }
            let document = &circuit.document;
            for side in [LabelSide::Left, LabelSide::Right] {
                for wire in 0..document.rows() {
                    let spans = document.span_labels().iter()
                        .filter(|label| label.side == side && (label.first..=label.last).contains(&wire)).count();
                    let plain = side == LabelSide::Left && !document.wire_label(wire).unwrap().text.is_empty();
                    assert!(spans + usize::from(plain) <= 1, "wire {wire}: {document:?}");
                }
            }
            for label in document.span_labels() {
                assert!(label.first <= label.last && label.last < document.rows() && !label.text.trim().is_empty());
                assert!(label.side == LabelSide::Right || label.first < label.last);
                braced += usize::from(label.is_braced());
            }
            let saved = crate::project_file::Project::capture(document).to_bytes().unwrap();
            let reopened = crate::project_file::Project::from_bytes(&saved).unwrap();
            assert_eq!(reopened.span_labels(), document.span_labels());
            assert_eq!(reopened.wire_labels(), document.wire_labels());
            if circuit.history.undo_len() > steps {
                states.push(circuit.document.clone());
            }
        }
        assert!(refused > 100 && braced > 100, "{refused} {braced}");
        // History keeps the latest 500 steps.
        let kept = circuit.history.undo_len();
        assert!(kept > 100);
        for expected in states.iter().rev().skip(1).take(kept) {
            assert!(circuit.restore(true));
            assert_eq!(&circuit.document, expected);
        }
        for expected in states.iter().skip(states.len() - kept) {
            assert!(circuit.restore(false));
            assert_eq!(&circuit.document, expected);
        }
    }
}
