use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::layout::{CnotGeometry, cnot_symbol};
use crate::models::{Gate, RenderSettings};
use crate::utils::constants::gate_button as constants;
use crate::utils::pixel_snap::{centred_extent, line_span, stroke_dp};

// --- cnot_button ---
//
// One grid element for a CNOT: `gate_size` wide and as tall as the rows it
// spans, placed in the flex column at the top row of its span. The symbol
// geometry comes from `layout::cnot_symbol`, the same helper the window-free
// layout uses, so the canvas and export agree.
//
// The whole element is the hit region, matching `CircuitLayout::gate_at_point`.
// On hover (when not selected) it fills with the gate background and lifts with
// the same shadow as a gate box.
pub fn cnot_button(
    render_settings: RenderSettings,
    gate: &Gate,
    is_selected: bool,
    on_click: impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let operands = gate.operands();
    let geometry = cnot_symbol(&render_settings, operands[0], operands[1]);
    let color = if is_selected { constants::BUTTON_SELECTED } else { constants::BUTTON_FG };

    let symbol = canvas(
        |_bounds, _window, _cx| {},
        move |bounds, _state, window, _cx| paint_cnot(window, bounds.origin, &geometry, color),
    )
    .absolute().top(px(0.0)).left(px(0.0)).right(px(0.0)).bottom(px(0.0));

    div()
        .id(gate.id())
        .relative()
        .flex_none()
        .w(px(geometry.bounds.width))
        .h(px(geometry.bounds.height))
        .rounded(px(render_settings.corner_radius))
        .cursor_pointer()
        .when(!is_selected, |this| {
            this.hover(|style| style.bg(constants::BUTTON_BG).shadow(vec![constants::BOX_SHADOW]))
        })
        .child(symbol)
        .on_mouse_up(MouseButton::Left, on_click)
        .into_any_element()
}

/// A rectangle in device pixels: `[x.0, x.1) × [y.0, y.1)`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct DeviceRect {
    x: (f32, f32),
    y: (f32, f32),
}

/// Every quad of a CNOT symbol, snapped to device pixels with the same rule
/// as the wires (`pixel_snap`), so GPUI's own snapping leaves them unchanged.
#[derive(Debug, Clone, Copy, PartialEq)]
struct CnotQuads {
    connector: DeviceRect,
    dot: DeviceRect,
    ring: DeviceRect,
    stroke_dp: f32,
    arm_horizontal: DeviceRect,
    arm_vertical: DeviceRect,
}

/// Window-free quads for `geometry` drawn with its origin at `origin`
/// (logical window coordinates) on a display with `scale` device px per px.
fn cnot_quads(origin: (f32, f32), geometry: &CnotGeometry, scale: f32) -> CnotQuads {
    let stroke = geometry.stroke;
    let x = line_span(origin.0 + geometry.connector.x, stroke, scale);
    let control_y = line_span(origin.1 + geometry.control.center.y, stroke, scale);
    let target_y = line_span(origin.1 + geometry.target.center.y, stroke, scale);
    let (upper, lower) = if control_y.0 <= target_y.0 { (control_y, target_y) } else { (target_y, control_y) };
    let target_d = 2.0 * geometry.target.radius;
    let control_d = 2.0 * geometry.control.radius;
    let stroke_dp = stroke_dp(stroke, scale);
    CnotQuads {
        // Covers both centre lines; the ends are hidden by the dot and the plus.
        connector: DeviceRect { x, y: (upper.0, lower.1) },
        dot: DeviceRect {
            x: centred_extent(x, control_d, scale),
            y: centred_extent(control_y, control_d, scale),
        },
        ring: DeviceRect {
            x: centred_extent(x, target_d + stroke, scale),
            y: centred_extent(target_y, target_d + stroke, scale),
        },
        stroke_dp,
        arm_horizontal: DeviceRect { x: centred_extent(x, target_d, scale), y: target_y },
        arm_vertical: DeviceRect { x, y: centred_extent(target_y, target_d, scale) },
    }
}

/// Paint a CNOT symbol whose geometry is relative to `origin`.
pub fn paint_cnot(window: &mut Window, origin: Point<Pixels>, geometry: &CnotGeometry, color: Hsla) {
    let scale = window.scale_factor();
    let quads = cnot_quads((f32::from(origin.x), f32::from(origin.y)), geometry, scale);
    let bounds = |rect: DeviceRect| Bounds {
        origin: point(px(rect.x.0 / scale), px(rect.y.0 / scale)),
        size: size(px((rect.x.1 - rect.x.0) / scale), px((rect.y.1 - rect.y.0) / scale)),
    };

    window.paint_quad(fill(bounds(quads.connector), color));
    let dot = bounds(quads.dot);
    window.paint_quad(fill(dot, color).corner_radii(dot.size.width / 2.0));
    let ring = bounds(quads.ring);
    window.paint_quad(quad(
        ring,
        ring.size.width / 2.0,
        transparent_black(),
        px(quads.stroke_dp / scale),
        color,
        BorderStyle::default(),
    ));
    window.paint_quad(fill(bounds(quads.arm_horizontal), color));
    window.paint_quad(fill(bounds(quads.arm_vertical), color));
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that would import GPUI's `test` attribute macro.
    use super::cnot_quads;
    use crate::layout::{cnot_symbol, row_pitch};
    use crate::models::RenderSettings;
    use crate::utils::pixel_snap::{line_span, stroke_dp};

    /// The CNOT's parts sit exactly on the wires as `CircuitView` draws them,
    /// with strokes as wide as GPUI draws the gate-box borders.
    #[test]
    fn cnot_parts_coincide_with_snapped_wires() {
        for scale in [1.0, 2.0] {
            for line_thickness in [1.0, 1.5, 2.0, 2.5] {
                for gate_size in [40.0, 45.0] {
                    for canvas_y in [0.0, 17.0, 16.5] {
                        let settings = RenderSettings { gate_size, line_thickness, ..Default::default() };
                        let wire = |row: usize| {
                            let center = canvas_y + row as f32 * row_pitch(&settings) + gate_size / 2.0;
                            line_span(center, line_thickness, scale)
                        };
                        for (control, target) in [(0, 1), (1, 0), (0, 2), (2, 1)] {
                            let top = control.min(target);
                            let geometry = cnot_symbol(&settings, control, target);
                            let element_y = canvas_y + top as f32 * row_pitch(&settings);
                            let q = cnot_quads((8.0, element_y), &geometry, scale);
                            let case = format!("scale {scale} lt {line_thickness} gs {gate_size} y {canvas_y} {control}->{target}");

                            let stroke = stroke_dp(line_thickness, scale);
                            assert_eq!(q.stroke_dp, stroke, "{case}");
                            assert_eq!(q.connector.x.1 - q.connector.x.0, stroke, "{case}");
                            // The plus's horizontal arm is the target wire.
                            assert_eq!(q.arm_horizontal.y, wire(target), "{case}");
                            // Dot and ring are centred on their wires and on the connector.
                            let centre = |span: (f32, f32)| span.0 + span.1;
                            assert_eq!(centre(q.dot.y), centre(wire(control)), "{case}");
                            assert_eq!(centre(q.ring.y), centre(wire(target)), "{case}");
                            for rect in [q.dot, q.ring, q.arm_horizontal, q.arm_vertical] {
                                assert_eq!(centre(rect.x), centre(q.connector.x), "{case}");
                            }
                            // Connector reaches both wires.
                            let (upper, lower) = (wire(top), wire(control.max(target)));
                            assert_eq!(q.connector.y, (upper.0, lower.1), "{case}");
                            // Everything is on whole device pixels.
                            for rect in [q.connector, q.dot, q.ring, q.arm_horizontal, q.arm_vertical] {
                                for v in [rect.x.0, rect.x.1, rect.y.0, rect.y.1] {
                                    assert_eq!(v, v.round(), "{case}");
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
