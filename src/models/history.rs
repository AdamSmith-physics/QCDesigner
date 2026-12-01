use super::circuit_document::CircuitDocument;

/// Most undo steps kept; the oldest is dropped beyond this.
const MAX_STEPS: usize = 500;

/// Window-free undo/redo history of whole-document snapshots.
///
/// Snapshots keep gate IDs, so selection and hit regions stay valid across
/// undo and redo. History is never saved to project files.
#[derive(Default)]
pub struct History {
    undo: Vec<CircuitDocument>,
    redo: Vec<CircuitDocument>,
}

impl History {
    /// Record `before` as the state to return to, discarding any redo steps.
    pub fn record(&mut self, before: CircuitDocument) {
        self.redo.clear();
        self.undo.push(before);
        if self.undo.len() > MAX_STEPS {
            self.undo.remove(0);
        }
    }

    #[cfg(test)]
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Swap `current` for the previous state, keeping `current` for redo.
    pub fn undo(&mut self, current: CircuitDocument) -> Option<CircuitDocument> {
        let previous = self.undo.pop()?;
        self.redo.push(current);
        Some(previous)
    }

    /// Swap `current` for the next state, keeping `current` for undo.
    pub fn redo(&mut self, current: CircuitDocument) -> Option<CircuitDocument> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        Some(next)
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}
