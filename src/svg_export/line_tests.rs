//! Barriers and slices in the figure exports.

use crate::models::{CircuitDocument, LineKind, test_support::lock_ids};
use crate::test_circuits::labels;
use crate::utils::GateType;

fn figures(document: &CircuitDocument) -> (String, String) {
    let labels = labels(document);
    let svg = super::write_svg_with_connectors(document, &labels.gates, &labels.wires, &labels.connectors).unwrap();
    let tikz = crate::tikz_export::write_tikz(document, &labels.gates, &labels.wires, &labels.connectors).unwrap();
    (svg, tikz)
}

#[test]
fn lines_beside_the_outermost_gates_and_their_titles_are_inside_the_figure() {
    let _guard = lock_ids();
    let mut document = CircuitDocument::new(2, 6).unwrap();
    document.place(GateType::SingleQubit, 2, vec![0], "H").unwrap();
    let (plain, _) = figures(&document);
    document.add_line(0, LineKind::Barrier { first: 0, last: 1 }).unwrap();
    document.add_line(5, LineKind::Slice { title: "a rather long closing title".into(), latex: false }).unwrap();
    let labels = labels(&document);
    let scene = super::scene(&document, &labels.gates, &labels.wires, &labels.connectors);
    for line in &scene.layout.lines {
        assert!(scene.view_x < line.x && line.x < scene.view_right);
        assert!(scene.view_y <= line.y_start && scene.view_bottom >= line.y_end);
        if let Some(title) = line.title {
            assert!(scene.view_x <= title.x && scene.view_right >= title.x + title.width && scene.view_y <= title.y);
        }
    }
    let (svg, tikz) = figures(&document);
    assert!(svg.contains("a rather long closing title") && tikz.contains("a rather long closing title"));
    let rects = |figure: &str| figure.matches(r#"<rect x="#).count();
    assert!(rects(&svg) > rects(&plain) + 8, "the dashes are drawn");
}

#[test]
fn a_slice_title_latex_cannot_typeset_is_named() {
    let mut document = CircuitDocument::new(1, 1).unwrap();
    document.add_line(1, LineKind::Slice { title: "}".into(), latex: true }).unwrap();
    let labels = labels(&document);
    let error = crate::tikz_export::write_tikz(&document, &labels.gates, &labels.wires, &labels.connectors).unwrap_err();
    assert!(error.to_string().starts_with("LaTeX slice title at column 2"), "{error}");
}
