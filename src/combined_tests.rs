//! Added controls, barriers and slices, and end labels and braces together.

use std::collections::HashMap;

use crate::{
    end_labels::{self, LabelKey},
    import::{Format, import, tests::describe},
    models::{Circuit, CircuitDocument, LabelSide, LineKind, SpanLabel, test_support::lock_ids},
    project_file::Project,
    svg_export::{Label, TextLine},
    utils::{Coordinate, GateType, SwapStyle},
};

/// Controlled gates between a slice on the first and last boundaries, with a
/// barrier over `barrier` wires, braces on both sides and single labels.
fn drawing(barrier: (usize, usize)) -> CircuitDocument {
    let mut document = CircuitDocument::new(4, 4).unwrap();
    let slice = |title: &str| LineKind::Slice { title: title.into(), latex: false };
    let h = document.place(GateType::SingleQubit, 0, vec![1], "H").unwrap();
    document.set_controls(h, vec![0, 3]).unwrap();
    assert!(document.set_control_open(h, 3, true));
    let swap = document.place(GateType::Swap, 1, vec![0, 2], "").unwrap();
    document.set_controls(swap, vec![3]).unwrap();
    let x = document.place(GateType::SingleQubit, 2, vec![3], "X").unwrap();
    document.set_controls(x, vec![0]).unwrap();
    document.add_line(0, slice("start")).unwrap();
    document.add_line(2, LineKind::Barrier { first: barrier.0, last: barrier.1 }).unwrap();
    document.add_line(3, slice("end")).unwrap();
    document.set_end_label(LabelSide::Left, 0, 1, "in", false, None).unwrap();
    document.set_end_label(LabelSide::Left, 2, 2, "a", false, None).unwrap();
    document.set_end_label(LabelSide::Right, 0, 0, "b", false, None).unwrap();
    document.set_end_label(LabelSide::Right, 1, 3, "out", false, None).unwrap();
    document
}

fn lines(document: &CircuitDocument) -> Vec<(usize, usize, usize, bool, String)> {
    let mut lines: Vec<_> = document
        .lines()
        .map(|line| {
            let wires = line.wires(document.rows());
            (line.boundary(), *wires.start(), *wires.end(), line.is_barrier(), line.title().to_string())
        })
        .collect();
    lines.sort();
    lines
}

/// All three features, as a reader sees them.
fn contents(document: &CircuitDocument) -> impl PartialEq + std::fmt::Debug + use<> {
    let plain: Vec<_> = document.wire_labels().iter().map(|label| label.text.clone()).collect();
    (describe(document), lines(document), plain, document.span_labels().to_vec())
}

fn json(document: &CircuitDocument) -> String {
    serde_json::to_string(&Project::capture(document)).unwrap()
}

fn load(json: &str) -> anyhow::Result<CircuitDocument> {
    serde_json::from_str::<Project>(json).unwrap().into_document()
}

#[test]
fn all_three_save_at_version_18_and_each_needs_its_own_version() {
    let _guard = lock_ids();
    let document = drawing((1, 2));
    let saved = json(&document);
    assert!(saved.contains("\"version\":18"));
    let loaded = load(&saved).unwrap();
    assert_eq!(contents(&loaded), contents(&document));
    assert_eq!(json(&loaded), saved);
    for (version, needed) in [(17, "span_labels need project version 18"), (16, "need project version 1"), (15, "needs project version 16")] {
        let error = load(&saved.replace("\"version\":18", &format!("\"version\":{version}"))).unwrap_err();
        assert!(error.to_string().contains(needed), "{version}: {error}");
    }
}

#[test]
fn quantikz_keeps_all_three() {
    let _guard = lock_ids();
    let document = drawing((0, 3));
    let source = crate::quantikz_export::export_quantikz(&document).unwrap();
    // The last slice comes before the column of right-hand labels.
    let top = source.lines().find(|line| line.contains(r"\rstick{")).unwrap();
    assert!(top.find(r"\slice{\text{end}}").unwrap() < top.find(r"\rstick{").unwrap(), "{source}");
    let read = import(&source, Format::Quantikz, None).unwrap_or_else(|error| panic!("{error}\n{source}"));
    assert_eq!(contents(&read.document), contents(&document), "{source}\n{:?}", read.notes);
    assert!(!read.notes.iter().any(|note| note.contains("middle of the circuit")), "{:?}", read.notes);
}

/// Figure bounds take in slice titles, the braces and labels outside the lines
/// on the first and last boundaries.
#[test]
fn braces_and_labels_stand_outside_the_outermost_lines() {
    let _guard = lock_ids();
    let document = drawing((0, 3));
    let title = |text: &str, width| Label::Text { family: "serif".into(), lines: vec![TextLine { text: text.into(), width, baseline: 12.0 }], line_height: 14.0 };
    let titles: HashMap<_, _> = document.lines().filter(|line| !line.title().is_empty()).map(|line| (line.id(), title(line.title(), 120.0))).collect();
    let wire_labels: HashMap<LabelKey, Label> = (0..document.span_labels().len()).map(|index| (LabelKey::Span(index), title("wire", 30.0))).collect();
    let scene = crate::svg_export::scene(&document, &titles, &wire_labels, &HashMap::new());
    let (first, last) = scene.layout.lines.iter().fold((f32::MAX, f32::MIN), |(first, last), line| (first.min(line.hit.x), last.max(line.hit.x + line.hit.width)));
    for placed in &scene.span_labels {
        let extent = placed.extent(wire_labels[&placed.key].size());
        match placed.side {
            LabelSide::Left => assert!(extent.x + extent.width <= first, "{extent:?} {first}"),
            LabelSide::Right => assert!(extent.x >= last, "{extent:?} {last}"),
        }
    }
    let inside = |x: f32, y: f32, width: f32, height: f32| {
        x >= scene.view_x && y >= scene.view_y && x + width <= scene.view_right && y + height <= scene.view_bottom
    };
    for bounds in scene.layout.lines.iter().filter_map(|line| line.title) {
        assert!(inside(bounds.x, bounds.y, bounds.width, bounds.height), "{bounds:?}");
        // Above the first wire's label.
        assert!(bounds.y + bounds.height < scene.layout.wire_ys[0] - 7.0);
    }
    for placed in &scene.span_labels {
        let extent = placed.extent(wire_labels[&placed.key].size());
        assert!(inside(extent.x, extent.y, extent.width, extent.height), "{extent:?}");
    }
    assert!(end_labels::place(&document, &scene.layout, 0.0, 1.0).len() == 3);
}

#[test]
fn removing_rows_under_a_brace_a_partial_barrier_and_controls() {
    let _guard = lock_ids();
    let mut circuit = Circuit::default();
    let mut document = CircuitDocument::new(5, 3).unwrap();
    let h = document.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
    document.set_controls(h, vec![2]).unwrap();
    let barrier = document.add_line(1, LineKind::Barrier { first: 1, last: 3 }).unwrap();
    document.set_end_label(LabelSide::Right, 1, 4, "r", false, None).unwrap();
    circuit.edit(|current| *current = document.clone());
    // The brace and barrier are trimmed together, in one step.
    let steps = circuit.undo_steps();
    circuit.set_rows(3);
    assert_eq!(circuit.document().rows(), 3, "{:?}", circuit.resize_notice());
    assert_eq!(circuit.undo_steps(), steps + 1);
    assert_eq!(lines(circuit.document()), [(1, 1, 2, true, String::new())]);
    assert_eq!(circuit.document().span_labels(), [SpanLabel { side: LabelSide::Right, first: 1, last: 2, text: "r".into(), render_latex: false }]);
    // A control keeps its wire, and nothing is trimmed by the refusal.
    let before = circuit.document().clone();
    circuit.set_rows(2);
    assert_eq!(circuit.document(), &before);
    assert!(circuit.resize_notice().unwrap().contains("gate"), "{:?}", circuit.resize_notice());
    // A brace wholly on a removed wire and a barrier of its own both refuse.
    circuit.edit(|current| {
        current.set_end_label(LabelSide::Right, 1, 1, "", false, Some(1)).unwrap();
        current.set_controls(h, Vec::new()).unwrap();
        current.set_line(barrier, 1, LineKind::Barrier { first: 2, last: 2 }).unwrap();
        current.set_end_label(LabelSide::Left, 2, 2, "low", false, None).unwrap();
    });
    let before = circuit.document().clone();
    circuit.set_rows(2);
    assert!(circuit.resize_notice().unwrap().contains("labeled"));
    circuit.edit(|current| current.set_end_label(LabelSide::Left, 2, 2, "", false, Some(2)).unwrap());
    let unlabelled = circuit.document().clone();
    circuit.set_rows(2);
    assert_eq!(circuit.document(), &unlabelled);
    assert!(circuit.resize_notice().unwrap().contains("barrier"));
    assert_eq!(before.rows(), 3);
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[gpui::test]
fn random_edits_of_all_three_reload_and_undo_exactly(cx: &mut gpui::TestAppContext) {
    let _guard = lock_ids();
    let mut together = 0;
    for seed in 1..=60u64 {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut circuit = Circuit::default();
        let mut states = vec![circuit.document().clone()];
        for step in 0..120 {
            let document = circuit.document();
            let rows = document.rows();
            let ids: Vec<_> = document.gates().map(|gate| gate.id()).chain(document.lines().map(|line| line.id())).collect();
            if !ids.is_empty() && random.below(3) > 0 {
                circuit.select_gate(ids[random.below(ids.len())]);
            }
            let undo_steps = circuit.undo_steps();
            let before = circuit.document().clone();
            let cell = Coordinate { row: random.below(rows), column: random.below(5) };
            let choice = random.below(12);
            match choice {
                0 => {
                    let operation = [GateType::SingleQubit, GateType::Swap, GateType::CZ][random.below(3)].clone();
                    let count = if operation == GateType::SingleQubit { 1 } else { 2 };
                    let operands: Vec<usize> = (0..count).map(|_| random.below(rows)).collect();
                    let label = if count == 1 { "H" } else { "" };
                    circuit.edit(|document| {
                        let _ = document.place(operation.clone(), cell.column, operands, label);
                    });
                }
                1 => circuit.pick_selected_control(Some(random.below(rows)), random.below(2) == 0),
                2 => circuit.set_selected_swap_style(if random.below(2) == 0 { SwapStyle::Crossing } else { SwapStyle::Cross }),
                3 => {
                    circuit.click_empty_cell(cell);
                    cx.update(|cx| circuit.add_line(random.below(2) == 0, cx));
                }
                4 => {
                    let wire = random.below(rows);
                    cx.update(|cx| circuit.set_barrier_end(wire, wire % 2 == 0, cx));
                }
                5 | 6 => {
                    let side = [LabelSide::Left, LabelSide::Right][random.below(2)];
                    let first = random.below(rows);
                    let last = first + random.below(rows - first);
                    let text = ["", "q", "r"][random.below(3)];
                    let replacing = (random.below(3) == 0).then(|| random.below(rows));
                    let _ = circuit.set_end_label(side, first, last, text, false, replacing);
                }
                7 => circuit.set_rows(2 + random.below(5) as i64),
                8 => {
                    circuit.select_all();
                    let _ = circuit.copy_selection();
                    circuit.click_empty_cell(cell);
                    let _ = cx.update(|cx| circuit.paste_clipboard(cx));
                }
                9 => {
                    let _ = cx.update(|cx| circuit.duplicate_selection(cx));
                }
                10 => cx.update(|cx| circuit.move_line(random.below(2) == 0, cx)),
                _ => {
                    let _ = circuit.remove_selected_gate();
                }
            }
            let context = format!("seed {seed} step {step} choice {choice}");
            let document = circuit.document();
            let loaded = load(&json(document)).unwrap_or_else(|error| panic!("{context}: {error}"));
            assert_eq!(json(&loaded), json(document), "{context}");
            if *document != before {
                assert_eq!(circuit.undo_steps(), undo_steps + 1, "one undo step: {context}");
                states.push(document.clone());
            }
            let document = circuit.document();
            together += usize::from(
                !document.span_labels().is_empty()
                    && document.lines().next().is_some()
                    && document.gates().any(|gate| !gate.added_controls().is_empty()),
            );
            if document.gates().count() + document.lines().count() > 24 {
                circuit.select_all();
                let _ = circuit.remove_selected_gate();
                states.push(circuit.document().clone());
            }
        }
        for expected in states.iter().rev().skip(1) {
            assert!(cx.update(|cx| circuit.undo(cx)), "seed {seed}");
            assert_eq!(circuit.document(), expected, "undo, seed {seed}");
        }
        for expected in states.iter().skip(1) {
            assert!(cx.update(|cx| circuit.redo(cx)), "seed {seed}");
            assert_eq!(circuit.document(), expected, "redo, seed {seed}");
        }
    }
    assert!(together > 500, "too few circuits with all three: {together}");
}
