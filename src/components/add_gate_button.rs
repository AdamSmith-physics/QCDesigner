use gpui_kit::*;

use crate::models::RenderSettings;
use crate::utils::constants::add_gate_button as constants;
use crate::utils::constants::pending_cell;

// --- add_gate_button ---
//
// Stateless builder for an empty cell button.  The caller supplies the click
// handler (built with `cx.listener(...)` at the call site), keeping this
// function free of any view-type dependency.
//
// Visual layers:
//    1. Outer div   — white background + grey border; fades in on hover.
//    2. Cross canvas — centred "+"; invisible at idle, revealed on hover.
//
// When `is_pending` is set, the button is shown persistently (not only on
// hover) with a faint blue fill and border to mark the pending cell.
pub fn add_gate_button(
    render_settings: RenderSettings,
    is_pending: bool,
    on_click:    impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let cross_canvas = canvas(
        |_bounds, _window, _cx| {},
        move |bounds, _state, window, _cx| {
            draw_cross(bounds, window);
        },
    )
    .absolute().top(px(0.0)).left(px(0.0)).right(px(0.0)).bottom(px(0.0));

    let cross_layer = div()
        .absolute().top(px(0.0)).left(px(0.0)).right(px(0.0)).bottom(px(0.0))
        .opacity(0.0)
        .group_hover("gate-button", |style| style.opacity(1.0))
        .child(cross_canvas);

    div()
        .group("gate-button")
        .relative()
        .w(px(render_settings.gate_size))
        .h(px(render_settings.gate_size))
        .rounded(px(render_settings.corner_radius))
        .border(px(render_settings.line_thickness))
        .border_color(if is_pending { pending_cell::BORDER } else { constants::BUTTON_FG })
        .bg(if is_pending { pending_cell::BG } else { constants::BUTTON_BG })
        .opacity(if is_pending { constants::OPACITY_HOVER } else { constants::OPACITY_IDLE })
        .hover(|style| style.opacity(constants::OPACITY_HOVER))
        .cursor_pointer()
        .child(cross_layer)
        .on_mouse_up(MouseButton::Left, on_click)
        .into_any_element()
}

// --- draw_cross ---

fn draw_cross(bounds: Bounds<Pixels>, window: &mut Window) {
    let arm_half   = bounds.size.width * (constants::CROSS_ARM_FRAC       * 0.5);
    let thick_half = bounds.size.width * (constants::CROSS_THICKNESS_FRAC * 0.5);
    let cx = bounds.origin.x + bounds.size.width  * 0.5;
    let cy = bounds.origin.y + bounds.size.height * 0.5;

    window.paint_quad(fill(
        Bounds {
            origin: point(cx - arm_half,   cy - thick_half),
            size:   size(arm_half * 2.0, thick_half * 2.0),
        },
        constants::BUTTON_FG,
    ));
    window.paint_quad(fill(
        Bounds {
            origin: point(cx - thick_half, cy - arm_half),
            size:   size(thick_half * 2.0, arm_half * 2.0),
        },
        constants::BUTTON_FG,
    ));
}
