//! Labels on the ends of wires other than the plain left-hand ones: right-hand
//! labels, and braced labels over several wires on either side.
//!
//! A wire end holds one thing: its own label or a place in one brace. A plain
//! left-hand label stays in [`WireLabel`](super::WireLabel); everything else is a
//! [`SpanLabel`].

use serde::{Deserialize, Serialize};

use super::CircuitDocument;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelSide {
    Left,
    Right,
}

impl LabelSide {
    fn name(self) -> &'static str {
        match self {
            Self::Left => "left-hand",
            Self::Right => "right-hand",
        }
    }
}

/// A label on wires `first..=last` of one side. With one wire it is a plain
/// right-hand label; with more it is drawn with a curly brace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpanLabel {
    pub side: LabelSide,
    pub first: usize,
    pub last: usize,
    pub text: String,
    pub render_latex: bool,
}

impl SpanLabel {
    pub fn is_braced(&self) -> bool {
        self.first < self.last
    }

    fn covers(&self, side: LabelSide, wire: usize) -> bool {
        self.side == side && (self.first..=self.last).contains(&wire)
    }
}

impl CircuitDocument {
    /// Right-hand labels and braces, ordered by side and first wire.
    pub fn span_labels(&self) -> &[SpanLabel] {
        &self.span_labels
    }

    /// Whether a brace or right-hand label holds this end of `wire`.
    pub fn span_label_at(&self, side: LabelSide, wire: usize) -> Option<&SpanLabel> {
        self.span_labels.iter().find(|label| label.covers(side, wire))
    }

    /// Whatever holds this end of `wire`, a plain left-hand label included.
    pub fn end_label(&self, side: LabelSide, wire: usize) -> Option<SpanLabel> {
        if let Some(label) = self.span_label_at(side, wire) {
            return Some(label.clone());
        }
        let plain = self.wire_label(wire).filter(|label| side == LabelSide::Left && !label.text.trim().is_empty())?;
        Some(SpanLabel { side, first: wire, last: wire, text: plain.text.clone(), render_latex: plain.render_latex })
    }

    /// Why a label cannot go on wires `first..=last`, if it cannot. `replacing`
    /// names a wire of the label being edited, whose own place does not count.
    pub fn end_label_blocker(&self, side: LabelSide, first: usize, last: usize, replacing: Option<usize>) -> Option<String> {
        if first > last || last >= self.rows() {
            return Some("The label reaches outside the circuit.".into());
        }
        let own = replacing.and_then(|wire| self.end_label(side, wire));
        (first..=last).find_map(|wire| {
            let held = self.end_label(side, wire)?;
            (own.as_ref() != Some(&held)).then(|| {
                format!("Wire {wire} already has a {} label. Remove it first.", side.name())
            })
        })
    }

    /// Put a label on wires `first..=last`, in place of the one holding wire
    /// `replacing`. Blank text only removes that one. Refused, with nothing
    /// changed, when another label holds one of the wire ends.
    pub(crate) fn set_end_label(
        &mut self,
        side: LabelSide,
        first: usize,
        last: usize,
        text: &str,
        render_latex: bool,
        replacing: Option<usize>,
    ) -> Result<(), String> {
        if let Some(reason) = self.end_label_blocker(side, first, last, replacing) {
            return Err(reason);
        }
        if let Some(wire) = replacing {
            self.remove_end_label(side, wire);
        }
        if side == LabelSide::Left && first == last {
            let label = &mut self.wire_labels[first];
            label.text = if text.trim().is_empty() { String::new() } else { text.to_string() };
            label.render_latex = render_latex;
        } else if !text.trim().is_empty() {
            if side == LabelSide::Left {
                for label in &mut self.wire_labels[first..=last] {
                    label.text.clear();
                    label.render_latex = false;
                }
            }
            self.span_labels.push(SpanLabel { side, first, last, text: text.to_string(), render_latex });
            self.span_labels.sort_by_key(|label| (label.side, label.first));
        }
        Ok(())
    }

    fn remove_end_label(&mut self, side: LabelSide, wire: usize) {
        let before = self.span_labels.len();
        self.span_labels.retain(|label| !label.covers(side, wire));
        if before == self.span_labels.len() && side == LabelSide::Left {
            if let Some(label) = self.wire_labels.get_mut(wire) {
                label.text.clear();
                label.render_latex = false;
            }
        }
    }

    /// Whether cutting the circuit to `rows` wires would drop a label.
    pub(crate) fn removes_a_label(&self, rows: usize) -> bool {
        self.wire_labels().iter().skip(rows).any(|label| !label.text.trim().is_empty())
            || self.span_labels.iter().any(|label| label.first >= rows)
    }

    /// Cut braces to the wires left after a row change; one left with a single
    /// wire becomes a plain label.
    pub(super) fn fit_span_labels(&mut self) {
        let rows = self.rows();
        let wire_labels = &mut self.wire_labels;
        self.span_labels.retain_mut(|label| {
            label.last = label.last.min(rows - 1);
            if label.side == LabelSide::Left && label.first == label.last {
                wire_labels[label.first].text = std::mem::take(&mut label.text);
                wire_labels[label.first].render_latex = label.render_latex;
                return false;
            }
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LabelSide::{Left, Right};

    fn texts(d: &CircuitDocument, side: LabelSide) -> Vec<Option<String>> {
        (0..d.rows()).map(|wire| d.end_label(side, wire).map(|label| label.text)).collect()
    }

    #[test]
    fn a_wire_end_holds_one_thing() {
        let mut d = CircuitDocument::new(4, 3).unwrap();
        d.set_end_label(Left, 1, 1, "a", false, None).unwrap();
        d.set_end_label(Right, 1, 1, "out", false, None).unwrap();
        let before = d.clone();
        // A brace over a labelled wire is refused, naming it, with nothing changed.
        let reason = d.set_end_label(Left, 0, 2, "reg", false, None).unwrap_err();
        assert!(reason.contains("Wire 1") && reason.contains("left-hand"), "{reason}");
        assert!(d.set_end_label(Right, 1, 2, "reg", false, None).is_err());
        assert_eq!(d, before);
        // The other wires of that side are free.
        d.set_end_label(Left, 2, 3, "reg", true, None).unwrap();
        assert!(!d.set_wire_label(2, crate::models::WireLabel { text: "x".into(), ..Default::default() }));
        assert!(d.set_end_label(Left, 3, 3, "x", false, None).is_err());
        assert!(d.set_end_label(Right, 4, 4, "x", false, None).is_err(), "outside the circuit");
        assert!(d.set_end_label(Right, 2, 1, "x", false, None).is_err(), "backwards");
    }

    #[test]
    fn a_label_resizes_between_plain_and_braced_and_blank_text_removes_it() {
        for side in [Left, Right] {
            let mut d = CircuitDocument::new(3, 3).unwrap();
            d.set_end_label(side, 0, 0, "q", true, None).unwrap();
            let plain = d.clone();
            d.set_end_label(side, 0, 2, "q", true, Some(0)).unwrap();
            assert_eq!(d.span_labels(), [SpanLabel { side, first: 0, last: 2, text: "q".into(), render_latex: true }]);
            assert!(d.wire_labels().iter().all(|label| label.text.is_empty()));
            d.set_end_label(side, 0, 0, "q", true, Some(0)).unwrap();
            assert_eq!(d, plain);
            d.set_end_label(side, 0, 1, "q", false, Some(0)).unwrap();
            d.set_end_label(side, 0, 1, "  ", false, Some(1)).unwrap();
            assert_eq!(texts(&d, side), [None, None, None]);
        }
    }

    #[test]
    fn a_blank_plain_label_is_removal_and_one_from_a_file_blocks_nothing() {
        let mut d = CircuitDocument::new(3, 3).unwrap();
        d.set_end_label(Left, 0, 0, "   ", true, None).unwrap();
        assert_eq!(d.wire_label(0).map(|l| (l.text.as_str(), l.render_latex)), Some(("", true)));
        // As a file may still hold one.
        assert!(d.set_wire_label(1, crate::models::WireLabel { text: "  ".into(), ..Default::default() }));
        assert_eq!(d.end_label(Left, 1), None);
        assert!(d.clone().set_rows(1), "nothing visible is lost");
        d.set_end_label(Left, 0, 2, "reg", false, None).unwrap();
        assert!(d.wire_labels().iter().all(|label| label.text.is_empty()));
    }

    #[test]
    fn removing_rows_shrinks_braces_and_never_drops_a_label() {
        let mut d = CircuitDocument::new(5, 3).unwrap();
        d.set_end_label(Left, 1, 4, "left", true, None).unwrap();
        d.set_end_label(Right, 1, 3, "right", false, None).unwrap();
        assert!(d.set_rows(7));
        assert_eq!(d.span_labels().iter().map(|l| (l.first, l.last)).collect::<Vec<_>>(), [(1, 4), (1, 3)]);
        assert!(d.set_rows(3));
        assert_eq!(d.span_labels().iter().map(|l| (l.first, l.last)).collect::<Vec<_>>(), [(1, 2), (1, 2)]);
        // One wire left: a plain label on each side.
        assert!(d.set_rows(2));
        assert_eq!(d.wire_label(1).map(|l| (l.text.as_str(), l.render_latex)), Some(("left", true)));
        assert_eq!(d.span_labels(), [SpanLabel { side: Right, first: 1, last: 1, text: "right".into(), render_latex: false }]);
        let before = d.clone();
        assert!(!d.set_rows(1), "both labels would be lost");
        assert_eq!(d, before);
        d.set_end_label(Left, 1, 1, "", false, Some(1)).unwrap();
        assert!(!d.set_rows(1), "the right-hand label would still be lost");
    }

    #[test]
    fn classical_and_ended_wires_take_right_hand_labels() {
        let mut d = CircuitDocument::new(3, 4).unwrap();
        d.set_wire_classical(0, true);
        let meter = d.place(crate::utils::GateType::Measurement, 0, vec![1], "").unwrap();
        d.set_meter_output(meter, crate::utils::MeterOutput::End);
        d.set_end_label(Right, 0, 1, "both", false, None).unwrap();
        d.set_end_label(Right, 2, 2, "free", false, None).unwrap();
    }
}
