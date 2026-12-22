//! The palette group that adds barriers and slices.

use gpui_kit::*;
use gpui_kit::component::{ActiveTheme, tooltip::Tooltip};

use super::GateSelectorView;
use crate::utils::constants::gate_selector;

impl GateSelectorView {
    pub(super) fn line_group(&self, cx: &mut Context<Self>) -> (&'static str, Vec<AnyElement>) {
        let buttons = [
            (true, "palette-barrier", "Barrier: a line after this column, kept in code export"),
            (false, "palette-slice", "Slice: a titled line after this column, for figures only"),
        ]
        .map(|(barrier, id, hint)| self.line_entry(barrier, id, hint, cx));
        ("Lines", buttons.into())
    }

    fn line_entry(&self, barrier: bool, id: &'static str, hint: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let reason = self.circuit.read(cx).line_unavailable_reason(barrier);
        let theme = cx.theme();
        let (fg, bg, border) = match reason {
            None => (theme.foreground, theme.background, theme.foreground),
            Some(_) => (theme.muted_foreground, theme.muted, theme.border),
        };
        let hover_bg = theme.secondary_hover;
        let tooltip = reason.unwrap_or(hint);
        // Long dashes for a barrier; short ones under a title bar for a slice.
        let (count, length) = if barrier { (3, 7.0) } else { (4, 3.0) };
        let glyph = div().flex().flex_col().items_center().gap(px(3.0))
            .children((!barrier).then(|| div().w(px(14.0)).h(px(3.0)).bg(fg)))
            .children((0..count).map(|_| div().w(px(2.0)).h(px(length)).bg(fg)));
        let entry = div()
            .id(id)
            .flex()
            .justify_center()
            .items_center()
            .w(px(gate_selector::BOX_SIZE))
            .h(px(gate_selector::BOX_SIZE))
            .rounded(px(gate_selector::BOX_CORNER_RADIUS))
            .border(px(gate_selector::BOX_BORDER_WIDTH))
            .border_color(border)
            .bg(bg)
            .child(glyph)
            .tooltip(move |window, cx| Tooltip::new(tooltip).build(window, cx));
        if reason.is_some() {
            return entry.on_click(|_, _, cx| cx.stop_propagation()).into_any_element();
        }
        entry
            .cursor_pointer()
            .hover(move |style| style.bg(hover_bg))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.circuit.update(cx, |circuit, cx| {
                    circuit.add_line(barrier, cx);
                    cx.notify();
                });
                cx.stop_propagation();
            }))
            .into_any_element()
    }
}
