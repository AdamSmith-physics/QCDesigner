//! Where right-hand labels and braces go, shared by the editor and the exporters.

use crate::{
    layout::{CircuitLayout, LabelSize, Point, Rect, row_pitch},
    models::{CircuitDocument, LabelSide, RenderSettings},
};

/// Space between a wire's end and a label without a brace.
pub const LABEL_GAP: f32 = 8.0;
/// Space between the wires' ends and a brace's arms.
const BRACE_WIRE_GAP: f32 = 4.0;
/// Space between a brace's tip and its label.
const BRACE_LABEL_GAP: f32 = 4.0;

/// Which label a measured wire label is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LabelKey {
    /// The plain left-hand label of this wire.
    Wire(usize),
    /// The span label at this index of `CircuitDocument::span_labels`.
    Span(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BraceSegment {
    Line(Point),
    /// A quadratic curve through `control`.
    Curve { control: Point, to: Point },
}

/// A curly brace, to be stroked at the wire thickness.
#[derive(Clone, Debug, PartialEq)]
pub struct Brace {
    pub start: Point,
    pub segments: [BraceSegment; 6],
    /// The stroked extent.
    pub bounds: Rect,
}

fn brace_width(settings: &RenderSettings) -> f32 {
    (8.0 * settings.zoom()).max(3.0 * settings.line_thickness)
}

/// Distance from the wires' ends to the near edge of a brace's label.
pub fn brace_label_offset(settings: &RenderSettings) -> f32 {
    (BRACE_WIRE_GAP + BRACE_LABEL_GAP) * settings.zoom() + brace_width(settings)
}

/// The brace over the wires at `first_y..=last_y` whose ends are at `wire_x`,
/// pointing away from them on `side`. Only its height follows the wires.
pub fn brace(settings: &RenderSettings, side: LabelSide, wire_x: f32, first_y: f32, last_y: f32) -> Brace {
    let out = match side {
        LabelSide::Left => -1.0,
        LabelSide::Right => 1.0,
    };
    let width = brace_width(settings);
    let arm = wire_x + out * BRACE_WIRE_GAP * settings.zoom();
    let (mid, tip) = (arm + out * width / 2.0, arm + out * width);
    // Kept short enough that braces on neighbouring wires never meet, however
    // thick the lines and tight the rows.
    let room = (row_pitch(settings) - settings.line_thickness - settings.zoom()) / 2.0;
    let reach = (settings.gate_size * 0.35).min(room.max(0.0));
    let (top, bottom) = (first_y - reach, last_y + reach);
    let centre = (first_y + last_y) / 2.0;
    let radius = (width / 2.0).min((bottom - top) / 4.0);
    let at = |x: f32, y: f32| Point { x, y };
    let curve = |control: Point, to: Point| BraceSegment::Curve { control, to };
    let half = settings.line_thickness / 2.0;
    Brace {
        start: at(arm, top),
        segments: [
            curve(at(mid, top), at(mid, top + radius)),
            BraceSegment::Line(at(mid, centre - radius)),
            curve(at(mid, centre), at(tip, centre)),
            curve(at(mid, centre), at(mid, centre + radius)),
            BraceSegment::Line(at(mid, bottom - radius)),
            curve(at(mid, bottom), at(arm, bottom)),
        ],
        bounds: Rect { x: arm.min(tip) - half, y: top - half, width: width + 2.0 * half, height: bottom - top + 2.0 * half },
    }
}

/// One right-hand label or braced label, placed.
#[derive(Clone, Debug)]
pub struct PlacedLabel {
    /// Its key among the measured wire labels.
    pub key: LabelKey,
    pub side: LabelSide,
    /// The label's edge nearest the wires: its right edge on the left side.
    pub x: f32,
    /// Its vertical centre.
    pub y: f32,
    pub brace: Option<Brace>,
}

impl PlacedLabel {
    /// What the label of `size` and its brace cover.
    pub fn extent(&self, size: LabelSize) -> Rect {
        let x = match self.side {
            LabelSide::Left => self.x - size.width,
            LabelSide::Right => self.x,
        };
        let mut extent = Rect { x, y: self.y - size.height / 2.0, width: size.width, height: size.height };
        if let Some(brace) = &self.brace {
            let b = brace.bounds;
            let (left, top) = (extent.x.min(b.x), extent.y.min(b.y));
            let right = (extent.x + extent.width).max(b.x + b.width);
            let bottom = (extent.y + extent.height).max(b.y + b.height);
            extent = Rect { x: left, y: top, width: right - left, height: bottom - top };
        }
        extent
    }
}

/// Place every span label of a figure whose wires run from `left` to `right`.
pub fn place(document: &CircuitDocument, layout: &CircuitLayout, left: f32, right: f32) -> Vec<PlacedLabel> {
    let settings = &layout.render_settings;
    document
        .span_labels()
        .iter()
        .enumerate()
        .map(|(index, label)| {
            let (first_y, last_y) = (layout.wire_ys[label.first], layout.wire_ys[label.last]);
            let (wire_x, out) = match label.side {
                LabelSide::Left => (left, -1.0),
                LabelSide::Right => (right, 1.0),
            };
            let offset = if label.is_braced() { brace_label_offset(settings) } else { LABEL_GAP * settings.zoom() };
            PlacedLabel {
                key: LabelKey::Span(index),
                side: label.side,
                x: wire_x + out * offset,
                y: (first_y + last_y) / 2.0,
                brace: label.is_braced().then(|| brace(settings, label.side, wire_x, first_y, last_y)),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_brace_takes_its_height_from_the_wires_and_nothing_else() {
        let settings = RenderSettings::default();
        let short = brace(&settings, LabelSide::Left, 100.0, 20.0, 68.0);
        let tall = brace(&settings, LabelSide::Left, 100.0, 20.0, 500.0);
        assert_eq!((short.bounds.x, short.bounds.width), (tall.bounds.x, tall.bounds.width));
        assert!(short.bounds.y < 20.0 && short.bounds.y + short.bounds.height > 68.0);
        assert!(tall.bounds.y + tall.bounds.height > 500.0);
        // Arms by the wires, tip towards the label, on each side.
        let right = brace(&settings, LabelSide::Right, 100.0, 20.0, 68.0);
        let BraceSegment::Curve { to: left_tip, .. } = short.segments[2] else { panic!() };
        let BraceSegment::Curve { to: right_tip, .. } = right.segments[2] else { panic!() };
        assert!(left_tip.x < short.start.x && short.start.x < 100.0);
        assert!(right_tip.x > right.start.x && right.start.x > 100.0);
        assert_eq!((left_tip.y, right_tip.y), (44.0, 44.0));
    }

    #[test]
    fn thick_braces_on_the_tightest_rows_stay_apart() {
        use crate::utils::dimensions::render_settings as limits;
        let mut settings = RenderSettings::default();
        settings.set_gate_size(limits::GATE_SIZE_MIN);
        settings.set_row_gap(limits::ROW_GAP_MIN);
        settings.set_line_thickness(limits::LINE_THICKNESS_MAX);
        for settings in [settings, settings.scaled(0.25), settings.scaled(3.0)] {
            let pitch = row_pitch(&settings);
            let upper = brace(&settings, LabelSide::Left, 0.0, 0.0, pitch);
            let lower = brace(&settings, LabelSide::Left, 0.0, 2.0 * pitch, 3.0 * pitch);
            assert!(upper.bounds.y + upper.bounds.height < lower.bounds.y, "{upper:?} {lower:?}");
        }
    }

    #[test]
    fn braces_on_neighbouring_pairs_do_not_touch_even_without_a_row_gap() {
        let mut settings = RenderSettings::default();
        settings.set_row_gap(0.0);
        let pitch = crate::layout::row_pitch(&settings);
        let upper = brace(&settings, LabelSide::Right, 0.0, 0.0, pitch);
        let lower = brace(&settings, LabelSide::Right, 0.0, 2.0 * pitch, 3.0 * pitch);
        assert!(upper.bounds.y + upper.bounds.height < lower.bounds.y);
    }
}
