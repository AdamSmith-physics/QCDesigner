use gpui_kit::*;

use super::cnot_button::{paint_cnot, symbol_button};
use crate::components::LatexLabel;
use crate::layout::{controlled_phase_symbol, controlled_phase_symbol_of_width, cz_symbol, cz_wires, span_height, LabelSize};
use crate::models::{Gate, RenderSettings};
use crate::utils::constants::gate_button as constants;

// --- phase_button ---
//
// CZ and controlled phase are grid elements styled like a CNOT or SWAP element
// (see `cnot_button`): the whole element is the hit region and the selected
// border is drawn over the symbol.

/// CZ: a dot on each wire joined by a connector, `gate_size` wide.
pub fn cz_button(
    render_settings: RenderSettings,
    gate: &Gate,
    hidden: Vec<(f32, f32)>,
    is_selected: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let mut geometry = cz_symbol(&render_settings, gate.pair_wires())
        .with_open(&cz_wires(gate.pair_wires()), gate.open_controls());
    geometry.hidden = hidden;
    let size = geometry.bounds;
    symbol_button(gate, size, render_settings, is_selected, true, None, on_click, move |window, bounds| {
        paint_cnot(window, bounds.origin, &geometry, constants::BUTTON_FG)
    })
}

/// Controlled phase: a control dot on one wire, joined by a connector to a gate
/// box on the other wire that holds the label.
///
/// The box is built as `gate_button` builds a box (padding, border, label
/// typography, `gate_size` minimum width), so its width follows the label and
/// the element, which is as wide as the box, is centred in its column like any
/// box gate. A spacer the height of the rows between puts the box on the target
/// row. The dot and connector are painted behind it, centred on the element.
/// A selected box takes the selection colour for its border, so it joins the
/// element's selected border with no black edge showing at the corners.
pub fn controlled_phase_button(
    render_settings: RenderSettings,
    gate: &Gate,
    latex_label: &Entity<LatexLabel>,
    hidden: Vec<(f32, f32)>,
    is_selected: bool,
    font_family: SharedString,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let [control, target] = gate.pair_wires();
    // The element's minimum size; the box widens it, and the symbol is laid
    // out again at the width it ends up with.
    let size = controlled_phase_symbol(&render_settings, gate.pair_wires(), LabelSize::default()).symbol.bounds;
    let settings = render_settings;

    let gs = render_settings.gate_size;
    let rows = control.abs_diff(target) + 1;
    let spacer = div().flex_none().h(px(span_height(&render_settings, rows) - gs));
    let gate_box = div()
        .flex_none()
        .p(px(crate::layout::LABEL_PADDING * render_settings.zoom()))
        .text_size(px(render_settings.gate_label_font_size()))
        .font_family(font_family)
        .flex()
        .justify_center()
        .items_center()
        .min_w(px(gs))
        .h(px(gs))
        .rounded(px(render_settings.corner_radius))
        .border(px(render_settings.line_thickness))
        .border_color(if is_selected { constants::BUTTON_SELECTED } else { constants::BUTTON_FG })
        .bg(constants::BUTTON_BG)
        .child(if gate.render_latex {
            latex_label.clone().into_any_element()
        } else {
            gate.label.clone().into_any_element()
        });
    let body = div().flex().flex_col().flex_none();
    let body = if target > control { body.child(spacer).child(gate_box) } else { body.child(gate_box).child(spacer) };

    let open = gate.open_controls().to_vec();
    symbol_button(gate, size, render_settings, is_selected, true, Some(body.into_any_element()), on_click, move |window, bounds| {
        let width = f32::from(bounds.size.width);
        let mut symbol = controlled_phase_symbol_of_width(&settings, [control, target], width).symbol
            .with_open(&[control], &open);
        symbol.hidden = hidden.clone();
        paint_cnot(window, bounds.origin, &symbol, constants::BUTTON_FG)
    })
}
