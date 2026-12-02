use gpui_kit::*;

use super::cnot_button::symbol_button;
use crate::layout::{SwapGeometry, swap_symbol};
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
    let geometry = swap_symbol(&render_settings, gate.swap_wires());
    let size = geometry.bounds;
    symbol_button(gate, size, render_settings, is_selected, on_click, move |window, origin| {
        paint_swap(window, origin, &geometry, constants::BUTTON_FG)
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
    stroke_dp: f32,
}

fn swap_parts(origin: (f32, f32), geometry: &SwapGeometry, scale: f32) -> SwapParts {
    let stroke = geometry.stroke;
    let x = line_span(origin.0 + geometry.connector.x, stroke, scale);
    let wire_span = |y| line_span(origin.1 + y, stroke, scale);
    let mid = |span: (f32, f32)| (span.0 + span.1) / (2.0 * scale);
    SwapParts {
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

/// Paint a SWAP symbol whose geometry is relative to `origin`.
pub fn paint_swap(window: &mut Window, origin: Point<Pixels>, geometry: &SwapGeometry, color: Hsla) {
    let scale = window.scale_factor();
    let parts = swap_parts((f32::from(origin.x), f32::from(origin.y)), geometry, scale);
    let connector = Bounds {
        origin: point(px(parts.connector.x.0 / scale), px(parts.connector.y.0 / scale)),
        size: size(
            px((parts.connector.x.1 - parts.connector.x.0) / scale),
            px((parts.connector.y.1 - parts.connector.y.0) / scale),
        ),
    };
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

#[cfg(test)]
mod tests {
    // Not `super::*`: that would import GPUI's `test` attribute macro.
    use super::swap_parts;
    use crate::layout::{row_pitch, swap_symbol};
    use crate::models::RenderSettings;
    use crate::utils::pixel_snap::{line_span, stroke_dp};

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
                        let geometry = swap_symbol(&settings, wires);
                        let element_y = canvas_y + top as f32 * row_pitch(&settings);
                        let p = swap_parts((8.0, element_y), &geometry, scale);
                        let case = format!("scale {scale} lt {line_thickness} y {canvas_y} {wires:?}");

                        assert_eq!(p.stroke_dp, stroke_dp(line_thickness, scale), "{case}");
                        assert_eq!(p.connector.x.1 - p.connector.x.0, p.stroke_dp, "{case}");
                        assert_eq!(p.connector.y, (wire(top).0, wire(bottom).1), "{case}");
                        for v in [p.connector.x.0, p.connector.x.1, p.connector.y.0, p.connector.y.1] {
                            assert_eq!(v, v.round(), "{case}");
                        }
                        let x_centre = (p.connector.x.0 + p.connector.x.1) / (2.0 * scale);
                        for (cross, row) in p.crosses.iter().zip([top, bottom]) {
                            let y = (wire(row).0 + wire(row).1) / (2.0 * scale);
                            assert_eq!(cross.center, (x_centre, y), "{case}");
                            assert_eq!(cross.half_extent, 0.3 * gate_size, "{case}");
                        }
                    }
                }
            }
        }
    }
}
