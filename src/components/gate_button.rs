use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::components::LatexLabel;
use crate::models::{RenderSettings, Gate};
use crate::utils::constants::gate_button as constants;
use crate::components::SvgInlineElement;
use std::sync::Arc;

pub(crate) fn label_line_height(style: &TextStyle, font_size: Pixels, window: &Window) -> Pixels {
    window.pixel_snap(style.line_height.to_pixels(font_size.into(), window.rem_size()))
}

// --- gate_button ---
//
// Stateless builder for a selected button. It will display a number which
// shows the order in which it was selected. The caller supplies the click
// handler (built with `cx.listener(...)` at the call site), keeping this
// function free of any view-type dependency.
pub fn gate_button(
    render_settings: RenderSettings,
    gate: &Gate,
    latex_label: &Entity<LatexLabel>,
    is_selected: bool,
    font_family: SharedString,
    on_click:    impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {

    // A routed measurement spans down to its result wire, but its meter is one cell.
    let rows = if *gate.operation() == crate::utils::GateType::Measurement { 1 } else { gate.body_span().count() };
    let height = crate::layout::span_height(&render_settings, rows);
    // A Reset has no box of its own, so hovering or selecting it fills the cell as a CNOT does.
    let is_reset = *gate.operation() == crate::utils::GateType::Reset;
    div()
        .id(gate.id())
        .group("gate-button")
        .rounded(px(render_settings.corner_radius))
        .flex()
        .justify_center()
        .items_center()
        .min_w(px(render_settings.gate_size))
        .h(px(height))
        .when(!is_selected, |this| {
            this
                .hover(move |style| {
                    let style = if is_reset { style.bg(constants::BUTTON_BG) } else { style };
                    style.shadow(vec![constants::BOX_SHADOW])
                })
        })
        .when(is_selected, |this| {
            this
                .when(is_reset, |this| this.bg(constants::BUTTON_BG))
                .shadow(vec![constants::BOX_BORDER])
        })
        .cursor_pointer()
        .child(if *gate.operation() == crate::utils::GateType::Measurement {
            let metrics = crate::layout::measurement_box_metrics(&render_settings);
            measurement_gate_body(render_settings, is_selected, height, metrics.padding, metrics.border,
                measurement_meter(metrics.content_size, metrics.border, constants::BUTTON_FG))
        } else if *gate.operation() == crate::utils::GateType::Reset {
            reset_body(render_settings, gate, latex_label, height, font_family)
        } else { gate_box_body(render_settings, gate, latex_label, is_selected, height, font_family) })
        .on_click(on_click)
        .into_any_element()
}

fn measurement_gate_body(settings: RenderSettings, is_selected: bool, height: f32, padding: f32, border: f32, content: AnyElement) -> AnyElement {
    div()
        .flex_none()
        .p(px(padding))
        .flex()
        .justify_center()
        .items_center()
        .min_w(px(settings.gate_size))
        .h(px(height))
        .rounded(px(settings.corner_radius))
        .border(px(border))
        .border_color(if is_selected { constants::BUTTON_SELECTED } else { constants::BUTTON_FG })
        .bg(constants::BUTTON_BG)
        .child(content)
        .into_any_element()
}

/// A Reset's initial-state label with no box. It keeps a gate box's padding and invisible
/// border, so its width matches `layout::box_width` and the wire restarts at its right edge.
fn reset_body(render_settings: RenderSettings, gate: &Gate, latex_label: &Entity<LatexLabel>, height: f32, font_family: SharedString) -> AnyElement {
    let content = if gate.render_latex { latex_label.clone().into_any_element() } else { gate.label.clone().into_any_element() };
    div()
        .flex_none()
        .p(px(crate::layout::LABEL_PADDING * render_settings.zoom()))
        .text_size(px(render_settings.gate_label_font_size()))
        .font_family(font_family)
        .flex()
        .justify_center()
        .items_center()
        .min_w(px(render_settings.gate_size))
        .h(px(height))
        .border(px(render_settings.line_thickness))
        .border_color(gpui_kit::transparent_black())
        .child(content)
        .into_any_element()
}

/// Shared visible gate-box styling used by ordinary and spanning boxes.
pub(crate) fn gate_box_body(
    render_settings: RenderSettings,
    gate: &Gate,
    latex_label: &Entity<LatexLabel>,
    is_selected: bool,
    height: f32,
    font_family: SharedString,
) -> AnyElement {
    gate_box_body_with_content(render_settings, gate, is_selected, height, font_family,
        if gate.render_latex { latex_label.clone().into_any_element() } else { gate.label.clone().into_any_element() })
}

pub(crate) fn gate_box_body_with_content(render_settings: RenderSettings, _gate: &Gate, is_selected: bool, height: f32, font_family: SharedString, content: AnyElement) -> AnyElement {
    div()
        .flex_none()
        .p(px(crate::layout::LABEL_PADDING * render_settings.zoom()))
        .text_size(px(render_settings.gate_label_font_size()))
        .font_family(font_family)
        .flex()
        .justify_center()
        .items_center()
        .min_w(px(render_settings.gate_size))
        .h(px(height))
        .rounded(px(render_settings.corner_radius))
        .border(px(render_settings.line_thickness))
        .border_color(if is_selected { constants::BUTTON_SELECTED } else { constants::BUTTON_FG })
        .bg(constants::BUTTON_BG)
        .child(content)
        .into_any_element()
}

pub fn measurement_meter(size: f32, line_thickness: f32, color: impl Into<Hsla>) -> AnyElement {
    let stroke = line_thickness.min(size / 6.0).max(0.6);
    let svg = measurement_meter_svg(stroke);
    let key = format!("measurement-meter-{}", stroke.to_bits());
    SvgInlineElement::new(key, Arc::from(svg.into_bytes()), px(size), px(size), color).into_any_element()
}

fn measurement_meter_svg(stroke: f32) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{}</svg>"#, measurement_meter_paths(stroke))
}

pub fn measurement_meter_paths(stroke: f32) -> String {
    format!(r#"<path d="M3 19a9 9 0 0 1 18 0Z" fill="none" stroke="black" stroke-width="{stroke}"/><path d="M12 19l5-7" stroke="black" stroke-width="{stroke}"/>"#)
}
