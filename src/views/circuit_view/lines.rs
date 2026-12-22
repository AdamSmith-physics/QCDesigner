//! Where the canvas puts slice titles.

use std::collections::{HashMap, HashSet};

use gpui_kit::*;

use super::CircuitView;

/// Widest a LaTeX error is drawn above a slice before it wraps, at 100%.
const ERROR_WIDTH: f32 = 240.0;

/// A slice's title on the canvas, at 100%.
#[derive(Clone, Copy)]
pub(super) struct SliceTitle {
    /// Top of the title relative to the top of its line.
    pub top: f32,
    pub size: LabelSize,
    /// The title's LaTeX does not compile, and the message is drawn in its place.
    pub error: bool,
}

use crate::{
    layout::{self, LabelSize},
    models::{Circuit, LineId},
    utils::GateId,
};

impl CircuitView {
    /// Where each titled slice's title goes. The shared layout decides how
    /// titles stack, so the canvas agrees with the exports.
    pub(super) fn title_offsets(
        &self,
        circuit: &Circuit,
        connector_labels: &HashMap<GateId, LabelSize>,
        window: &Window,
        cx: &App,
    ) -> HashMap<LineId, SliceTitle> {
        let document = circuit.document();
        if document.lines().all(|line| line.title().is_empty()) {
            return HashMap::new();
        }
        let font_size = px(document.render_settings.gate_label_font_size());
        let line_height = crate::components::label_line_height(&self.label_style, font_size, window);
        let failure = |id: GateId| circuit.latex_label(id).read(cx).compiled_svg().err();
        let size = |id: GateId, text: &str, latex: bool| {
            if latex {
                let compiled = circuit.latex_label(id).read(cx).compiled_svg().ok();
                return compiled.map_or(LabelSize::default(), |(_, width, height)| LabelSize { width, height });
            }
            let shaped = window.text_system().shape_text(text.to_string().into(), font_size, &[self.label_style.to_run(text.len())], None, None);
            let width = shaped.map_or(0.0, |lines| lines.iter().map(|line| f32::from(line.unwrapped_layout.width)).fold(0.0, f32::max));
            LabelSize { width: width.ceil(), height: f32::from(line_height) * text.split('\n').count() as f32 }
        };
        // An error is measured as `LatexLabel` words it, wrapped.
        let error_size = |message: String| {
            let text = format!("LaTeX Error: {message}");
            let run = self.label_style.to_run(text.len());
            let shaped = window.text_system().shape_text(text.into(), font_size, &[run], Some(px(ERROR_WIDTH)), None);
            let rows: usize = shaped.map_or(1, |lines| lines.iter().map(|line| line.wrap_boundaries().len() + 1).sum());
            LabelSize { width: ERROR_WIDTH, height: f32::from(line_height) * rows as f32 }
        };
        let mut failed = HashSet::new();
        let mut sizes: HashMap<GateId, LabelSize> = document
            .gates()
            .filter(|gate| layout::has_gate_label(gate))
            .map(|gate| (gate.id(), size(gate.id(), &gate.label, gate.render_latex)))
            .chain(document.lines().filter(|line| !line.title().is_empty()).map(|line| (line.id(), size(line.id(), line.title(), line.latex()))))
            .collect();
        for line in document.lines().filter(|line| line.latex() && !line.title().is_empty()) {
            if let Some(error) = failure(line.id()) {
                sizes.insert(line.id(), error_size(error.to_string()));
                failed.insert(line.id());
            }
        }
        let unzoomed: HashMap<GateId, LabelSize> = connector_labels
            .iter()
            .map(|(&id, size)| (id, LabelSize { width: size.width / self.zoom, height: size.height / self.zoom }))
            .collect();
        layout::layout_with_connector_labels(document, &sizes, &unzoomed)
            .lines
            .into_iter()
            .filter_map(|line| {
                let title = line.title?;
                let size = LabelSize { width: title.width, height: title.height };
                Some((line.id, SliceTitle { top: title.y - line.y_start, size, error: failed.contains(&line.id) }))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use ::gpui::{Modifiers, VisualTestContext, point, px};

    use super::*;
    use core::prelude::v1::test;
    use crate::models::{CircuitDocument, LabelSide, LineKind, test_support::lock_ids};
    use crate::utils::GateType;

    fn draw(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
        }
    }

    /// A click on a line's gap selects it, up to the gates on either side, which
    /// keep their own clicks.
    #[::gpui::test]
    fn clicks_on_a_line_and_on_the_gates_beside_it(cx: &mut ::gpui::TestAppContext) {
        let _guard = lock_ids();
        cx.update(|cx| gpui_kit::component::init(cx));
        let circuit = cx.new(|_| Circuit::default());
        let (view, cx) = cx.add_window_view(|window, cx| CircuitView::new(circuit.clone(), window, cx));
        let mut document = CircuitDocument::new(3, 3).unwrap();
        let left = document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let right = document.place(GateType::SingleQubit, 1, vec![0], "X").unwrap();
        let barrier = document.add_line(1, LineKind::Barrier { first: 0, last: 1 }).unwrap();
        let slice = document.add_line(3, LineKind::Slice { title: "the end".into(), latex: false }).unwrap();
        let first = document.add_line(0, LineKind::Barrier { first: 2, last: 2 }).unwrap();
        circuit.update(cx, |circuit, cx| {
            circuit.replace_document(document, cx);
            cx.notify();
        });
        draw(cx);
        let geometry = view.read_with(cx, |view, _| view.grid_geometry.borrow().clone());
        let columns = geometry.columns.clone();
        let y = |row: usize| geometry.top + row as f32 * geometry.pitch + geometry.cell / 2.0;
        // The gap with a line is wider, to make room; the others are unchanged.
        assert_eq!((columns[1].0 - columns[0].1, columns[2].0 - columns[1].1), (12.0, 8.0));
        let click = |x: f32, y: f32, cx: &mut VisualTestContext| {
            cx.simulate_click(point(px(x), px(y)), Modifiers::default());
            draw(cx);
            circuit.read_with(cx, |circuit, _| {
                let ids = [left, right, barrier, slice, first];
                ids.into_iter().filter(|&id| circuit.is_selected(id)).collect::<Vec<_>>()
            })
        };
        for x in [columns[0].1 + 1.0, columns[0].1 + 6.0, columns[1].0 - 1.0] {
            assert_eq!(click(x, y(0), cx), [barrier], "at {x}");
        }
        assert_eq!(click(columns[0].1 - 1.0, y(0), cx), [left]);
        assert_eq!(click(columns[1].0 + 1.0, y(0), cx), [right]);
        // Below the barrier's wires there is nothing to select.
        assert_eq!(click(columns[0].1 + 6.0, y(2), cx), []);
        // Lines before the first column and after the last one.
        assert_eq!(click(columns[0].0 - 6.0, y(2), cx), [first]);
        assert_eq!(click(columns[2].1 + 6.0, y(1), cx), [slice]);
        // Its title, above the circuit, selects it too.
        assert_eq!(click(columns[2].1 + 6.0, geometry.top - 12.0, cx), [slice]);
        cx.simulate_click(point(px(columns[0].1 + 6.0), px(y(0))), Modifiers { shift: true, ..Default::default() });
        draw(cx);
        assert_eq!(circuit.read_with(cx, |circuit, _| circuit.selection_count()), 2);

        // A control's line beside a barrier belongs to its gate.
        circuit.update(cx, |circuit, cx| {
            circuit.edit(|document| document.set_controls(left, vec![2]).unwrap());
            cx.notify();
        });
        draw(cx);
        let columns = view.read_with(cx, |view, _| view.grid_geometry.borrow().columns.clone());
        for (x, wanted) in [(columns[0].0 + 20.0, left), (columns[0].1 + 6.0, barrier)] {
            let geometry = view.read_with(cx, |view, _| view.grid_geometry.borrow().clone());
            cx.simulate_click(point(px(x), px(geometry.top + geometry.pitch + geometry.cell / 2.0)), Modifiers::default());
            draw(cx);
            assert_eq!(circuit.read_with(cx, |circuit, _| circuit.selected_line().map(|line| line.id()).or(circuit.selected_gate().map(|gate| gate.id()))), Some(wanted));
        }

        // A title whose LaTeX does not compile shows its error from the line rightwards.
        circuit.update(cx, |circuit, cx| {
            let mut document = circuit.document().clone();
            document.set_line(first, 0, LineKind::Slice { title: r"\nosuchcommand{".into(), latex: true }).unwrap();
            circuit.replace_document(document, cx);
            cx.notify();
        });
        draw(cx);
        let geometry = view.read_with(cx, |view, _| view.grid_geometry.borrow().clone());
        cx.simulate_click(point(px(geometry.columns[0].0 + 60.0), px(geometry.top - 12.0)), Modifiers::default());
        draw(cx);
        assert_eq!(circuit.read_with(cx, |circuit, _| circuit.selected_line().map(|line| line.id())), Some(first));

        // The settings panel draws for each line, and for both together.
        let model = circuit.clone();
        let (_settings, cx) = cx.add_window_view(|window, cx| crate::views::GateSettingsView::new(model, window, cx));
        for id in [barrier, slice] {
            circuit.update(cx, |circuit, cx| {
                circuit.select_gate(id);
                cx.notify();
            });
            draw(cx);
        }
        circuit.update(cx, |circuit, cx| {
            circuit.select_all();
            cx.notify();
        });
        draw(cx);
    }

    /// The first and last lines keep their clicks beside the braces,
    /// labels and wire-end toggles.
    #[::gpui::test]
    fn outermost_lines_beside_end_labels_and_toggles(cx: &mut ::gpui::TestAppContext) {
        let _guard = lock_ids();
        cx.update(|cx| gpui_kit::component::init(cx));
        let circuit = cx.new(|_| Circuit::default());
        let (view, cx) = cx.add_window_view(|window, cx| CircuitView::new(circuit.clone(), window, cx));
        let mut document = CircuitDocument::new(3, 6).unwrap();
        document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
        let first = document.add_line(0, LineKind::Barrier { first: 0, last: 2 }).unwrap();
        let last = document.add_line(6, LineKind::Slice { title: "a rather long title".into(), latex: false }).unwrap();
        document.set_end_label(LabelSide::Left, 0, 1, "in", false, None).unwrap();
        document.set_end_label(LabelSide::Right, 0, 1, "out", false, None).unwrap();
        circuit.update(cx, |circuit, cx| {
            circuit.replace_document(document, cx);
            cx.notify();
        });
        draw(cx);
        let geometry = view.read_with(cx, |view, _| view.grid_geometry.borrow().clone());
        let (start, end) = (geometry.columns[0].0, geometry.columns[5].1);
        // The canvas keeps free columns after the last line.
        let wires_end = geometry.columns[7].1 + 8.0;
        assert_eq!(geometry.columns.len(), 8);
        let y = |row: usize| geometry.top + row as f32 * geometry.pitch + geometry.cell / 2.0;
        let click = |x: f32, y: f32, cx: &mut VisualTestContext| {
            circuit.update(cx, |circuit, cx| {
                circuit.clear_selection();
                cx.notify();
            });
            view.update(cx, |view, _| view.wire_edit_request = None);
            draw(cx);
            cx.simulate_click(point(px(x), px(y)), Modifiers::default());
            draw(cx);
            let line = circuit.read_with(cx, |circuit, _| circuit.selected_line().map(|line| line.id()));
            (line, view.read_with(cx, |view, _| view.wire_edit_request))
        };
        for x in [start - 11.0, start - 6.0, start - 1.0] {
            assert_eq!(click(x, y(1), cx), (Some(first), None), "at {x}");
        }
        for x in [end + 1.0, end + 6.0, end + 11.0] {
            assert_eq!(click(x, y(1), cx), (Some(last), None), "at {x}");
        }
        // Past the wires: the wire-end toggle, then the brace and its label.
        assert_eq!(click(wires_end + geometry.cell / 2.0, y(2), cx), (None, None));
        assert!(circuit.read_with(cx, |circuit, _| circuit.document().is_classical_wire(2)));
        assert_eq!(click(wires_end + geometry.cell + 4.0, y(1), cx), (None, Some((LabelSide::Right, 0))));
        // Left of the first line: the brace.
        assert_eq!(click(start - 8.0 - 12.0 - 4.0, y(1), cx), (None, Some((LabelSide::Left, 0))));
    }
}
