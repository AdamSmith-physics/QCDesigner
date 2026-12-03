use gpui_kit::*;

use super::cnot_button::{SymbolLabel, paint_cnot, symbol_button};
use crate::components::LatexLabel;
use crate::layout::{LABEL_PADDING, phase_label_offset, phase_symbol};
use crate::models::{Gate, RenderSettings};
use crate::utils::GateType;
use crate::utils::constants::gate_button as constants;

// --- phase_button ---
//
// One grid element for a CZ or controlled phase, styled like a CNOT or SWAP
// element (see `cnot_button`): the whole element is the hit region and the
// selected border is drawn over the symbol. The dots and connector are the
// CNOT's control dots and connector, from `layout::phase_symbol`, `gate_size`
// right of the element's left side.
//
// A controlled phase's label sits right of the connector, vertically centred,
// on a white background so a wire passing behind it is hidden. The element's
// width comes from the label's laid-out width: `pl` puts the label where
// `layout::phase_label_offset` does and `pr` leaves the box padding plus the
// selection border to its right, so `layout::phase_width` matches the canvas
// and the border never clips the label.
pub fn phase_button(
    render_settings: RenderSettings,
    gate: &Gate,
    latex_label: &Entity<LatexLabel>,
    is_selected: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let has_label = *gate.operation() == GateType::ControlledPhase;
    // Unlabelled: its own width is the minimum. Labelled: a zero-width label is
    // the least the element can be, and the label widens it.
    let geometry = phase_symbol(&render_settings, gate.pair_wires(), None);
    let size = geometry.bounds();
    let symbol = geometry.symbol;
    let label = has_label.then(|| SymbolLabel {
        element: div()
            .flex_none()
            .bg(constants::BUTTON_BG)
            .text_size(px(constants::LABEL_FONT_SIZE))
            .child(if gate.render_latex {
                latex_label.clone().into_any_element()
            } else {
                gate.label.clone().into_any_element()
            })
            .into_any_element(),
        left: phase_label_offset(&render_settings),
        right: LABEL_PADDING + render_settings.line_thickness,
    });
    symbol_button(gate, size, render_settings, is_selected, true, label, on_click, move |window, origin| {
        paint_cnot(window, origin, &symbol, constants::BUTTON_FG)
    })
}
