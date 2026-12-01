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
// When `is_pending` is set, the button is shown persistently with a faint
// blue fill and border to mark the pending cell, without the "+" or any hover
// change.
pub fn add_gate_button(
    id: impl Into<ElementId>,
    render_settings: RenderSettings,
    is_pending: bool,
    on_click:    impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let button = div()
        .id(id)
        .group("gate-button")
        .relative()
        .w(px(render_settings.gate_size))
        .h(px(render_settings.gate_size))
        .rounded(px(render_settings.corner_radius))
        .border(px(render_settings.line_thickness))
        .cursor_pointer()
        .on_click(on_click);

    // The marked cell keeps its faint-blue marker with no "+" and no hover change.
    if is_pending {
        return button
            .border_color(pending_cell::BORDER)
            .bg(pending_cell::BG)
            .opacity(constants::OPACITY_HOVER)
            .into_any_element();
    }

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

    button
        .border_color(constants::BUTTON_FG)
        .bg(constants::BUTTON_BG)
        .opacity(constants::OPACITY_IDLE)
        .hover(|style| style.opacity(constants::OPACITY_HOVER))
        .child(cross_layer)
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
