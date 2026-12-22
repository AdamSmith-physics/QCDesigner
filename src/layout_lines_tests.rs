use super::*;
use crate::layout::{CircuitLayout, GateShape, layout, layout_with_connector_labels};
use crate::models::{LineKind, test_support::lock_ids};
use crate::utils::GateType;

fn wide_labels(document: &CircuitDocument) -> HashMap<GateId, LabelSize> {
    document.gates().map(|gate| (gate.id(), LabelSize { width: 180.0, height: 20.0 })).collect()
}

fn box_of(layout: &CircuitLayout, id: GateId) -> Rect {
    match &layout.gates.iter().find(|gate| gate.id == id).unwrap().shape {
        GateShape::Box(rect) => *rect,
        _ => panic!("expected a box"),
    }
}

fn barrier(first: usize, last: usize) -> LineKind {
    LineKind::Barrier { first, last }
}

#[test]
fn only_gaps_holding_a_line_widen_and_lines_take_no_column() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(2, 3).unwrap();
    let plain = layout(&document, &HashMap::new());
    let line = document.add_line(1, barrier(0, 1)).unwrap();
    let drawn = layout(&document, &HashMap::new());
    assert_eq!(drawn.columns.len(), plain.columns.len());
    let gap = |layout: &CircuitLayout, b: usize| layout.columns[b].x - layout.columns[b - 1].x - layout.columns[b - 1].width;
    assert_eq!((gap(&drawn, 1), gap(&drawn, 2)), (12.0, gap(&plain, 2)));
    assert_eq!(drawn.columns[0].x, plain.columns[0].x);
    assert_eq!(drawn.width, plain.width + 4.0);
    let placed = &drawn.lines[0];
    assert_eq!((placed.id, placed.x), (line, drawn.columns[1].x - 6.0));
    // The area that selects it is the gap, so it covers no column.
    assert_eq!((placed.hit.x, placed.hit.x + placed.hit.width), (drawn.columns[0].x + drawn.columns[0].width, drawn.columns[1].x));
}

#[test]
fn wide_labels_and_thick_lines_stay_clear() {
    let _guard = lock_ids();
    for (thickness, column_gap) in [(2.0, 8.0), (8.0, 8.0), (2.0, 0.0), (10.0, 2.0)] {
        let mut document = CircuitDocument::new(1, 2).unwrap();
        document.render_settings.line_thickness = thickness;
        document.render_settings.column_gap = column_gap;
        let left = document.place(GateType::SingleQubit, 0, vec![0], "wide").unwrap();
        let right = document.place(GateType::SingleQubit, 1, vec![0], "wide").unwrap();
        for boundary in 0..=2 {
            document.add_line(boundary, barrier(0, 0)).unwrap();
        }
        let drawn = layout(&document, &wide_labels(&document));
        let (left, right) = (box_of(&drawn, left), box_of(&drawn, right));
        let edges = [(0.0, left.x), (left.x + left.width, right.x), (right.x + right.width, drawn.width)];
        for (line, (from, to)) in drawn.lines.iter().zip(edges) {
            assert!(line.x - thickness / 2.0 >= from + 1.0 && line.x + thickness / 2.0 <= to - 1.0, "{thickness} {column_gap}: {line:?}");
        }
    }
}

#[test]
fn barriers_span_their_wires_and_dashes_reach_both_ends() {
    let mut document = CircuitDocument::new(4, 3).unwrap();
    document.add_line(1, barrier(0, 1)).unwrap();
    document.add_line(1, barrier(2, 3)).unwrap();
    let drawn = layout(&document, &HashMap::new());
    let settings = drawn.render_settings;
    let (top, bottom) = (&drawn.lines[0], &drawn.lines[1]);
    assert!(top.y_end < bottom.y_start, "two barriers one above another stay apart");
    assert!(top.y_start < drawn.wire_ys[0] && top.y_end > drawn.wire_ys[1] && top.y_end < drawn.wire_ys[2]);
    for line in &drawn.lines {
        let dashes = line.dashes(&settings);
        assert!(dashes.len() > 2);
        assert_eq!(dashes[0].y, line.y_start);
        assert!((dashes.last().unwrap().y + dashes.last().unwrap().height - line.y_end).abs() < 1e-3);
        assert!(dashes.windows(2).all(|pair| pair[0].y + pair[0].height < pair[1].y));
    }
}

#[test]
fn titles_that_would_overlap_are_stacked_above_the_circuit() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(2, 6).unwrap();
    let ids: Vec<_> = [1, 2, 3, 6]
        .map(|boundary| document.add_line(boundary, LineKind::Slice { title: "title".into(), latex: false }).unwrap())
        .into();
    let sizes = ids.iter().map(|&id| (id, LabelSize { width: 70.0, height: 18.0 })).collect();
    let drawn = layout_with_connector_labels(&document, &sizes, &HashMap::new());
    let titles: Vec<Rect> = drawn.lines.iter().map(|line| line.title.unwrap()).collect();
    for (index, a) in titles.iter().enumerate() {
        assert!(a.y + a.height <= drawn.lines[index].y_start);
        for b in &titles[index + 1..] {
            let apart = a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y;
            assert!(apart, "{a:?} overlaps {b:?}");
        }
    }
    // A title with room sits on the lowest level.
    assert_eq!(titles[3].y, titles[0].y);
}

/// With small gates a measurement's connector label stands taller than the gap
/// below a title.
#[test]
fn titles_clear_connector_labels_and_others_stay_put() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(2, 3).unwrap();
    document.set_wire_classical(1, true);
    document.render_settings.gate_size = 30.0;
    document.render_settings.row_gap = 2.0;
    let meter = document.place(GateType::Measurement, 1, vec![0], "").unwrap();
    let slice = |title: &str| LineKind::Slice { title: title.into(), latex: false };
    let near = document.add_line(2, slice("near")).unwrap();
    let title = LabelSize { width: 70.0, height: 18.0 };
    let sizes: HashMap<GateId, LabelSize> = [(near, title)].into();
    let draw = |document: &CircuitDocument, connectors: &HashMap<GateId, LabelSize>| {
        let drawn = layout_with_connector_labels(document, &sizes, connectors);
        let label = drawn.gates.iter().find_map(|gate| gate.connector_label);
        (drawn.lines[0].title.unwrap(), drawn.lines[0].y_start, label)
    };
    let (plain, y_start, _) = draw(&document, &HashMap::new());
    assert_eq!(plain.y + plain.height, y_start - 2.0);
    // A route down to wire 1 puts its label beside that wire, out of the way.
    document.set_result_wire(meter, Some(1)).unwrap();
    let connectors = [(meter, LabelSize { width: 30.0, height: 15.0 })].into();
    let below = draw(&document, &connectors).0;
    assert_eq!((below.y, below.height), (plain.y, plain.height));
    // Routed up to the first wire, the label is where the title was.
    let mut upward = CircuitDocument::new(2, 3).unwrap();
    upward.set_wire_classical(0, true);
    upward.render_settings = document.render_settings;
    let meter = upward.place(GateType::Measurement, 1, vec![1], "").unwrap();
    upward.set_result_wire(meter, Some(0)).unwrap();
    upward.add_line(2, slice("near")).unwrap();
    let id = upward.lines().next().unwrap().id();
    let sizes: HashMap<GateId, LabelSize> = [(id, title)].into();
    let connectors = [(meter, LabelSize { width: 30.0, height: 15.0 })].into();
    let drawn = layout_with_connector_labels(&upward, &sizes, &connectors);
    let label = drawn.gates[0].connector_label.unwrap();
    let moved = drawn.lines[0].title.unwrap();
    assert!(label.y < plain.y + plain.height, "the case overlaps: {label:?} {plain:?}");
    assert_eq!(moved.y + moved.height, label.y - 2.0);
    assert_eq!(moved.x + moved.width / 2.0, drawn.lines[0].x, "still over its line");
}
