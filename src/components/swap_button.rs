use gpui_kit::*;

use super::cnot_button::symbol_button;
use crate::layout::{Rect, SWAP_ERASE_MARGIN, Point as LayoutPoint, Spline, SwapGeometry, swap_symbol};
use crate::utils::SwapStyle;
use crate::models::{Gate, RenderSettings};
use crate::utils::constants::gate_button as constants;
use crate::utils::pixel_snap::{line_span, stroke_dp};

// --- swap_button ---
//
// One grid element for a SWAP, styled exactly like a CNOT element (see
// `cnot_button`): `gate_size` wide, spanning its rows, the whole element being
// the hit region. Geometry comes from `layout::swap_symbol`.
pub fn swap_button(
    render_settings: RenderSettings,
    gate: &Gate,
    is_selected: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let geometry = swap_symbol(&render_settings, gate.swap_wires(), gate.swap_style());
    let size = geometry.bounds;
    // A selected SWAP has a border over its outer `line_thickness`; the crossing
    // strands and their white parts stay inside it and meet it cleanly.
    let edge = if is_selected { render_settings.line_thickness } else { 0.0 };
    symbol_button(gate, size, render_settings, is_selected, true, on_click, move |window, origin| {
        paint_swap(window, origin, &geometry, constants::BUTTON_FG, edge)
    })
}

/// A rectangle in device pixels: `[x.0, x.1) × [y.0, y.1)`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct DeviceRect {
    x: (f32, f32),
    y: (f32, f32),
}

/// A cross in logical window coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LogicalCross {
    center: (f32, f32),
    half_extent: f32,
}

/// The parts of a SWAP symbol, ready to paint. The connector is snapped to
/// device pixels like the wires; the diagonal arms are anti-aliased paths
/// centred exactly on the snapped wire centre line.
#[derive(Debug, Clone, PartialEq)]
struct SwapParts {
    connector: DeviceRect,
    crosses: [LogicalCross; 2],
    /// Crossing style: the operand wires' stretches inside the element, to blank
    /// before the strands are drawn.
    erase: [DeviceRect; 2],
    /// Crossing style: logical window coordinates, under-strand first, with
    /// end points on the snapped wire centre lines.
    strands: [Spline; 2],
    stroke_dp: f32,
}

fn swap_parts(origin: (f32, f32), geometry: &SwapGeometry, scale: f32) -> SwapParts {
    let stroke = geometry.stroke;
    let x = line_span(origin.0 + geometry.connector.x, stroke, scale);
    let wire_span = |y| line_span(origin.1 + y, stroke, scale);
    let mid = |span: (f32, f32)| (span.0 + span.1) / (2.0 * scale);
    let wire_y = geometry.crosses.map(|cross| wire_span(cross.center.y));
    let edges = (
        ((origin.0 + geometry.bounds.x) * scale).round(),
        ((origin.0 + geometry.bounds.x + geometry.bounds.width) * scale).round(),
    );
    // End points sit on the snapped wire centre lines; the interior keeps its shape.
    let place = |p: LayoutPoint| LayoutPoint { x: origin.0 + p.x, y: mid(wire_span(p.y)) };
    let strand = |s: Spline| Spline {
        start: place(s.start),
        control_a: place(s.control_a),
        control_b: place(s.control_b),
        end: place(s.end),
    };
    SwapParts {
        // A little taller than the wire, so antialiasing leaves no halo.
        erase: wire_y.map(|y| {
            let margin = SWAP_ERASE_MARGIN * scale;
            DeviceRect { x: edges, y: (y.0 - margin, y.1 + margin) }
        }),
        strands: geometry.strands.map(strand),
        connector: DeviceRect {
            x,
            y: (wire_span(geometry.connector.y_start).0, wire_span(geometry.connector.y_end).1),
        },
        crosses: geometry.crosses.map(|cross| LogicalCross {
            center: (mid(x), mid(wire_span(cross.center.y))),
            half_extent: cross.half_extent,
        }),
        stroke_dp: stroke_dp(stroke, scale),
    }
}

/// The part of the element (relative to its origin) that Crossing style may
/// paint: all of it, less `edge` at the left and right.
fn clip_rect(bounds: Rect, edge: f32) -> Rect {
    Rect { x: bounds.x + edge, width: (bounds.width - 2.0 * edge).max(0.0), ..bounds }
}

/// Paint a SWAP symbol whose geometry is relative to `origin`. In Crossing style
/// everything is clipped to the element, less `edge` px at its left and right
/// (where a selection border sits), so no stroke end, white patch or break can
/// show over or beside the border.
pub fn paint_swap(window: &mut Window, origin: Point<Pixels>, geometry: &SwapGeometry, color: Hsla, edge: f32) {
    let scale = window.scale_factor();
    let parts = swap_parts((f32::from(origin.x), f32::from(origin.y)), geometry, scale);
    let connector = Bounds {
        origin: point(px(parts.connector.x.0 / scale), px(parts.connector.y.0 / scale)),
        size: size(
            px((parts.connector.x.1 - parts.connector.x.0) / scale),
            px((parts.connector.y.1 - parts.connector.y.0) / scale),
        ),
    };
    if geometry.style == SwapStyle::Crossing {
        let clip = clip_rect(geometry.bounds, edge);
        let mask = ContentMask {
            bounds: Bounds {
                origin: point(origin.x + px(clip.x), origin.y + px(clip.y)),
                size: size(px(clip.width), px(clip.height)),
            },
        };
        window.with_content_mask(Some(mask), |window| {
            paint_crossing(window, &parts, geometry.break_width, scale, color)
        });
        return;
    }
    window.paint_quad(fill(connector, color));
    for cross in parts.crosses {
        let (cx, cy) = cross.center;
        let h = cross.half_extent;
        let mut builder = PathBuilder::stroke(px(parts.stroke_dp / scale));
        builder.move_to(point(px(cx - h), px(cy - h)));
        builder.line_to(point(px(cx + h), px(cy + h)));
        builder.move_to(point(px(cx - h), px(cy + h)));
        builder.line_to(point(px(cx + h), px(cy - h)));
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    }
}

/// Crossing style: blank the wires inside the element, then draw the under
/// strand, and the over strand on a white break that also cuts it and any
/// wire between the operands.
fn paint_crossing(window: &mut Window, parts: &SwapParts, break_width: f32, scale: f32, color: Hsla) {
    let device = |rect: DeviceRect| Bounds {
        origin: point(px(rect.x.0 / scale), px(rect.y.0 / scale)),
        size: size(px((rect.x.1 - rect.x.0) / scale), px((rect.y.1 - rect.y.0) / scale)),
    };
    for rect in parts.erase {
        window.paint_quad(fill(device(rect), white()));
    }
    let stroke = |spline: &Spline, width: f32, color: Hsla, window: &mut Window| {
        let mut builder = PathBuilder::stroke(px(width));
        let p = |p: LayoutPoint| point(px(p.x), px(p.y));
        builder.move_to(p(spline.start));
        builder.cubic_bezier_to(p(spline.end), p(spline.control_a), p(spline.control_b));
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    };
    let line = parts.stroke_dp / scale;
    for spline in &parts.strands {
        stroke(spline, break_width.max(line), white(), window);
        stroke(spline, line, color, window);
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that would import GPUI's `test` attribute macro.
    use super::{clip_rect, swap_parts};
    use crate::layout::{row_pitch, swap_symbol};
    use crate::models::RenderSettings;
    use crate::utils::pixel_snap::{line_span, stroke_dp};

    #[test]
    fn crossing_clip_keeps_clear_of_the_selection_border() {
        use crate::layout::Rect;
        let element = Rect { x: 0.0, y: 0.0, width: 40.0, height: 136.0 };
        // Unselected: the whole element.
        assert_eq!(clip_rect(element, 0.0), element);
        // Selected: inside the border on each side, full height.
        let clip = clip_rect(element, 2.0);
        assert_eq!(clip, Rect { x: 2.0, y: 0.0, width: 36.0, height: 136.0 });
        // Never negative, even for an absurd border.
        assert_eq!(clip_rect(element, 30.0).width, 0.0);
    }

    #[test]
    fn swap_parts_coincide_with_snapped_wires() {
        for scale in [1.0, 2.0] {
            for line_thickness in [1.0, 1.5, 2.0, 2.5] {
                for canvas_y in [0.0, 17.0, 16.5] {
                    let settings = RenderSettings { line_thickness, ..Default::default() };
                    let gate_size = settings.gate_size;
                    let wire = |row: usize| {
                        let center = canvas_y + row as f32 * row_pitch(&settings) + gate_size / 2.0;
                        line_span(center, line_thickness, scale)
                    };
                    for wires in [[0, 1], [1, 0], [0, 2], [2, 1]] {
                        let top = wires[0].min(wires[1]);
                        let bottom = wires[0].max(wires[1]);
                        let geometry = swap_symbol(&settings, wires, crate::utils::SwapStyle::Cross);
                        let element_y = canvas_y + top as f32 * row_pitch(&settings);
                        let p = swap_parts((8.0, element_y), &geometry, scale);
                        let case = format!("scale {scale} lt {line_thickness} y {canvas_y} {wires:?}");

                        assert_eq!(p.stroke_dp, stroke_dp(line_thickness, scale), "{case}");
                        assert_eq!(p.connector.x.1 - p.connector.x.0, p.stroke_dp, "{case}");
                        assert_eq!(p.connector.y, (wire(top).0, wire(bottom).1), "{case}");
                        // The blanking patches cover each wire with a margin on both sides.
                        for (rect, row) in p.erase.iter().zip([top, bottom]) {
                            assert_eq!(rect.y, (wire(row).0 - scale, wire(row).1 + scale), "{case}");
                            assert_eq!(rect.x.1 - rect.x.0, 40.0 * scale, "{case}");
                        }
                        for v in [p.connector.x.0, p.connector.x.1, p.connector.y.0, p.connector.y.1] {
                            assert_eq!(v, v.round(), "{case}");
                        }
                        let x_centre = (p.connector.x.0 + p.connector.x.1) / (2.0 * scale);
                        for (cross, row) in p.crosses.iter().zip([top, bottom]) {
                            let y = (wire(row).0 + wire(row).1) / (2.0 * scale);
                            assert_eq!(cross.center, (x_centre, y), "{case}");
                            assert_eq!(cross.half_extent, 0.3 * 0.85 * gate_size, "{case}");
                        }
                    }
                }
            }
        }
    }
}
