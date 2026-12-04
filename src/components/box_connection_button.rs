use gpui_kit::*;
use gpui_kit::prelude::FluentBuilder;

use crate::components::LatexLabel;
use crate::components::gate_button::gate_box_body;
use crate::layout::{self, BoxSide};
use crate::models::{Gate, RenderSettings};
use crate::utils::{constants::gate_button as constants, pixel_snap};

/// Draw a spanning labelled box and its wire entrances in the flex grid.
/// The symmetric shell reserves clearance so wire masks never reach a neighbor.
pub fn box_connection_button(
    settings: RenderSettings,
    gate: &Gate,
    latex_label: &Entity<LatexLabel>,
    is_selected: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let padding = layout::box_connection_padding(&settings);
    let height = layout::span_height(&settings, gate.span().count());
    let style = gate.connection_style();
    let operands = gate.operands().to_vec();
    let span = gate.span();
    let settings_for_paint = settings;
    let box_settings = RenderSettings { corner_radius: layout::box_connection_corner_radius(&settings), ..settings };
    let span_for_gaps = span.clone();
    let operands_for_gaps = operands.clone();
    let gap_paint = canvas(
        |_bounds, _window, _cx| {},
        move |bounds, _state, window, _cx| {
            let scale = window.scale_factor();
            let box_width = (f32::from(bounds.size.width) - 2.0 * padding).max(settings_for_paint.gate_size);
            let geometry = layout::box_connection_geometry_of_width(
                &settings_for_paint, &operands_for_gaps, span_for_gaps.clone(), style, box_width,
            );
            for gap in &geometry.wire_breaks {
                let x0 = pixel_snap::edge(f32::from(bounds.origin.x) + gap.x, scale);
                let x1 = pixel_snap::edge(f32::from(bounds.origin.x) + gap.x + gap.width, scale);
                let y = f32::from(bounds.origin.y) + gap.y + gap.height / 2.0;
                let (y0, y1) = pixel_snap::line_span(y, gap.height, scale);
                window.paint_quad(fill(Bounds {
                    origin: point(px(x0 / scale), px(y0 / scale)),
                    size: size(px((x1 - x0) / scale), px((y1 - y0) / scale)),
                }, white()));
            }
        },
    ).absolute().top_0().left_0().right_0().bottom_0();

    let settings_for_markers = settings;
    let marker_paint = canvas(
        |_bounds, _window, _cx| {},
        move |bounds, _state, window, _cx| {
            let scale = window.scale_factor();
            let width = f32::from(bounds.size.width);
            let geometry = layout::box_connection_geometry_of_width(
                &settings_for_markers,
                &operands,
                span.clone(),
                style,
                width,
            );
            for marker in &geometry.markers {
                let x = pixel_snap::edge(f32::from(bounds.origin.x) + marker.edge_x - padding, scale) / scale;
                let center = f32::from(bounds.origin.y) + marker.center_y;
                let (y0, y1) = pixel_snap::line_span(center, settings_for_markers.line_thickness, scale);
                let cy = (y0 + y1) / (2.0 * scale);
                paint_marker(window, x, cy, marker.radius, marker.side);
            }
        },
    ).absolute().top_0().left_0().right_0().bottom_0();

    let gate_box = gate_box_body(box_settings, gate, latex_label, is_selected, height);
    let gate_frame = div()
        .relative()
        .rounded(px(box_settings.corner_radius))
        .overflow_hidden()
        .when(!is_selected, |this| this.hover(|style| style.shadow(vec![constants::BOX_SHADOW])))
        .when(is_selected, |this| this.shadow(vec![constants::BOX_BORDER]))
        .child(gate_box)
        .child(marker_paint)
        .child(div()
            .absolute().top_0().left_0().right_0().bottom_0()
            .rounded(px(box_settings.corner_radius))
            .border(px(settings.line_thickness))
            .border_color(if is_selected { constants::BUTTON_SELECTED } else { constants::BUTTON_FG }));

    div()
        .id(gate.id())
        .group("gate-button")
        .relative()
        .flex()
        .items_center()
        .h(px(height))
        .cursor_pointer()
        .child(gap_paint)
        .child(div().flex_none().w(px(padding)).h_full())
        .child(gate_frame)
        .child(div().flex_none().w(px(padding)).h_full())
        .on_click(on_click)
        .into_any_element()
}

fn paint_marker(window: &mut Window, edge_x: f32, center_y: f32, radius: f32, side: BoxSide) {
    let inward = match side { BoxSide::Left => 1.0, BoxSide::Right => -1.0 };
    let k = radius * (4.0 / 3.0);
    let start = point(px(edge_x), px(center_y - radius));
    let end = point(px(edge_x), px(center_y + radius));
    let mut path = PathBuilder::fill();
    path.move_to(start);
    path.cubic_bezier_to(
        end,
        point(px(edge_x + inward * k), px(center_y - radius)),
        point(px(edge_x + inward * k), px(center_y + radius)),
    );
    path.line_to(start);
    if let Ok(path) = path.build() {
        window.paint_path(path, black());
    }
}
