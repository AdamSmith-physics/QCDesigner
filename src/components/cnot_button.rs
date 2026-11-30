use std::rc::Rc;

use gpui_kit::*;

use crate::layout::{CnotGeometry, cnot_symbol};
use crate::models::{Gate, RenderSettings};
use crate::utils::constants::gate_button as constants;

// --- cnot_button ---
//
// One grid element for a CNOT: `gate_size` wide and as tall as the rows it
// spans, placed in the flex column at the top row of its span. The symbol
// geometry and the clickable parts come from `layout::cnot_symbol`, the same
// helper the window-free layout uses, so the canvas and export agree.
//
// Each part (control dot, connector, target) is a transparent hit region that
// runs `on_click`; the rest of the element lets clicks through to the
// background, matching `CircuitLayout::gate_at_point`.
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

    let on_click = Rc::new(on_click);
    let parts = geometry.hit_regions().into_iter().map(move |rect| {
        let on_click = on_click.clone();
        div()
            .absolute()
            .left(px(rect.x))
            .top(px(rect.y))
            .w(px(rect.width))
            .h(px(rect.height))
            .cursor_pointer()
            .on_mouse_up(MouseButton::Left, move |event, window, cx| on_click(event, window, cx))
    });

    div()
        .id(gate.id())
        .relative()
        .flex_none()
        .w(px(geometry.bounds.width))
        .h(px(geometry.bounds.height))
        .child(symbol)
        .children(parts)
        .into_any_element()
}

/// Paint a CNOT symbol whose geometry is relative to `origin`.
pub fn paint_cnot(window: &mut Window, origin: Point<Pixels>, geometry: &CnotGeometry, color: Hsla) {
    let at = |x: f32, y: f32| point(origin.x + px(x), origin.y + px(y));
    let stroke = geometry.stroke;

    // Connector, between the control and target centres.
    let connector = geometry.connector;
    let top = connector.y_start.min(connector.y_end);
    let bottom = connector.y_start.max(connector.y_end);
    window.paint_quad(fill(
        Bounds { origin: at(connector.x - stroke / 2.0, top), size: size(px(stroke), px(bottom - top)) },
        color,
    ));

    // Control dot.
    let dot = geometry.control;
    window.paint_quad(
        fill(
            Bounds {
                origin: at(dot.center.x - dot.radius, dot.center.y - dot.radius),
                size: size(px(2.0 * dot.radius), px(2.0 * dot.radius)),
            },
            color,
        )
        .corner_radii(px(dot.radius)),
    );

    // Target: stroked circle (radius to the stroke centre) with a plus inside.
    let target = geometry.target;
    let outer = target.radius + stroke / 2.0;
    window.paint_quad(quad(
        Bounds {
            origin: at(target.center.x - outer, target.center.y - outer),
            size: size(px(2.0 * outer), px(2.0 * outer)),
        },
        px(outer),
        transparent_black(),
        px(stroke),
        color,
        BorderStyle::default(),
    ));
    let r = target.radius;
    window.paint_quad(fill(
        Bounds {
            origin: at(target.center.x - r, target.center.y - stroke / 2.0),
            size: size(px(2.0 * r), px(stroke)),
        },
        color,
    ));
    window.paint_quad(fill(
        Bounds {
            origin: at(target.center.x - stroke / 2.0, target.center.y - r),
            size: size(px(stroke), px(2.0 * r)),
        },
        color,
    ));
}
