use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::layout::{CnotGeometry, cnot_symbol};
use crate::models::{Gate, RenderSettings};
use crate::utils::constants::gate_button as constants;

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

/// Device-pixel alignment for a symbol drawn with a stroke `stroke_dp` device
/// pixels wide. GPUI snaps every quad edge to device pixels, so a centre line
/// and a centred dot only stay concentric if their edges land on whole device
/// pixels: the centre sits on a pixel boundary for an even stroke and mid-pixel
/// for an odd one, and every centred extent has the stroke's parity.
struct Snap {
    scale: f32,
    stroke_dp: f32,
}

impl Snap {
    fn center(&self, logical: f32) -> f32 {
        let dp = logical * self.scale;
        let snapped = if self.stroke_dp % 2.0 == 0.0 { dp.round() } else { dp.floor() + 0.5 };
        snapped / self.scale
    }

    /// A centred extent (diameter or stroke) with the stroke's parity, at least one pixel.
    fn extent(&self, logical: f32) -> f32 {
        let mut dp = (logical * self.scale).round().max(1.0);
        if (dp - self.stroke_dp) % 2.0 != 0.0 {
            dp += 1.0;
        }
        dp / self.scale
    }
}

/// Paint a CNOT symbol whose geometry is relative to `origin`.
pub fn paint_cnot(window: &mut Window, origin: Point<Pixels>, geometry: &CnotGeometry, color: Hsla) {
    let scale = window.scale_factor();
    let stroke_dp = (geometry.stroke * scale).round().max(1.0);
    let snap = Snap { scale, stroke_dp };
    let stroke = stroke_dp / scale;
    // Snap the origin too, so element offsets don't shift the centres.
    let ox = (f32::from(origin.x) * scale).round() / scale;
    let oy = (f32::from(origin.y) * scale).round() / scale;
    let x = snap.center(geometry.connector.x);
    let centered = |cx: f32, cy: f32, w: f32, h: f32| Bounds {
        origin: point(px(ox + cx - w / 2.0), px(oy + cy - h / 2.0)),
        size: size(px(w), px(h)),
    };

    // Connector, between the control and target centres.
    let control_y = snap.center(geometry.control.center.y);
    let target_y = snap.center(geometry.target.center.y);
    let (top, bottom) = (control_y.min(target_y), control_y.max(target_y));
    window.paint_quad(fill(centered(x, (top + bottom) / 2.0, stroke, bottom - top), color));

    // Control dot.
    let dot = snap.extent(2.0 * geometry.control.radius);
    window.paint_quad(fill(centered(x, control_y, dot, dot), color).corner_radii(px(dot / 2.0)));

    // Target: stroked circle (radius to the stroke centre) with a plus inside.
    let outer = snap.extent(2.0 * geometry.target.radius + stroke);
    window.paint_quad(quad(
        centered(x, target_y, outer, outer),
        px(outer / 2.0),
        transparent_black(),
        px(stroke),
        color,
        BorderStyle::default(),
    ));
    let arm = snap.extent(2.0 * geometry.target.radius);
    window.paint_quad(fill(centered(x, target_y, arm, stroke), color));
    window.paint_quad(fill(centered(x, target_y, stroke, arm), color));
}

#[cfg(test)]
mod tests {
    use super::Snap;

    /// Edges of an extent centred on a snapped centre land on whole device pixels.
    fn edges_on_pixels(snap: &Snap, center: f32, extent: f32) -> bool {
        let lo = (snap.center(center) - snap.extent(extent) / 2.0) * snap.scale;
        let hi = (snap.center(center) + snap.extent(extent) / 2.0) * snap.scale;
        (lo - lo.round()).abs() < 1e-4 && (hi - hi.round()).abs() < 1e-4
    }

    #[test]
    fn centred_parts_share_whole_pixel_edges() {
        for (scale, stroke) in [(1.0, 2.0), (2.0, 1.5), (2.0, 2.0), (1.0, 1.5), (2.0, 0.5), (1.5, 2.5)] {
            let snap = Snap { scale, stroke_dp: (stroke * scale).round().max(1.0) };
            for center in [20.0, 19.25, 20.6, 68.0] {
                for extent in [stroke, 6.0, 9.6, 24.0, 25.5] {
                    assert!(edges_on_pixels(&snap, center, extent), "{scale} {stroke} {center} {extent}");
                }
            }
        }
    }
}
