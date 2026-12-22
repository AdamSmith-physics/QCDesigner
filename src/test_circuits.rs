//! Reference circuits shared by the exporter tests. Labels are fixed-width text
//! so geometry is deterministic without a window or fonts.

use std::collections::HashMap;

use crate::{
    end_labels::LabelKey,
    models::{CircuitDocument, WireLabel},
    svg_export::{Label, TextLine},
    utils::{ConnectionStyle, GateId, GateType, MeterOutput, ResultStyle, SwapStyle},
};

pub struct Labels {
    pub gates: HashMap<GateId, Label>,
    pub wires: HashMap<LabelKey, Label>,
    pub connectors: HashMap<GateId, Label>,
}

fn text(source: &str, font_size: f32) -> Label {
    let width = (source.chars().count() as f32 * font_size * 0.55).ceil();
    Label::Text {
        family: "serif".into(),
        lines: vec![TextLine { text: source.into(), width, baseline: font_size }],
        line_height: (font_size * 1.25).ceil(),
    }
}

/// Fixed-width labels for every labelled gate, wire label and connector label.
pub fn labels(document: &CircuitDocument) -> Labels {
    let size = document.render_settings.gate_label_font_size();
    let gates = document
        .gates()
        .filter(|gate| crate::layout::has_gate_label(gate))
        .map(|gate| (gate.id(), text(&gate.label, size)))
        .chain(document.lines().filter(|line| !line.title().is_empty()).map(|line| (line.id(), text(line.title(), size))))
        .collect();
    let wire_size = crate::utils::defaults::render_settings::WIRE_LABEL_FONT_SIZE;
    let wires = document
        .wire_labels()
        .iter()
        .enumerate()
        .filter(|(_, label)| !label.text.is_empty())
        .map(|(wire, label)| (LabelKey::Wire(wire), text(&label.text, wire_size)))
        .chain(document.span_labels().iter().enumerate()
            .map(|(index, label)| (LabelKey::Span(index), text(&label.text, wire_size))))
        .collect();
    let connectors = document
        .gates()
        .filter(|gate| !gate.connector_label().is_empty())
        .map(|gate| (gate.id(), text(gate.connector_label(), crate::layout::CONNECTOR_LABEL_FONT_SIZE)))
        .collect();
    Labels { gates, wires, connectors }
}

fn bell() -> CircuitDocument {
    let mut doc = CircuitDocument::new(2, 3).unwrap();
    doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
    doc.place(GateType::CNOT, 1, vec![0, 1], "").unwrap();
    doc.set_name("Bell pair");
    doc
}

fn measured() -> CircuitDocument {
    let mut doc = CircuitDocument::new(3, 5).unwrap();
    doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
    doc.place(GateType::CNOT, 1, vec![0, 1], "").unwrap();
    let meter = doc.place(GateType::Measurement, 2, vec![0], "").unwrap();
    doc.set_wire_classical(2, true);
    doc.set_result_wire(meter, Some(2)).unwrap();
    let join = doc.place(GateType::Measurement, 3, vec![1], "").unwrap();
    doc.set_result_wire(join, Some(2)).unwrap();
    doc.set_result_style(join, ResultStyle::Join);
    doc.set_connector_label(meter, "m_0");
    doc
}

fn feedback() -> CircuitDocument {
    let mut doc = CircuitDocument::new(4, 5).unwrap();
    doc.set_wire_classical(3, true);
    let source = doc.place(GateType::Measurement, 0, vec![1], "").unwrap();
    doc.set_result_wire(source, Some(3)).unwrap();
    let target = doc.place(GateType::SingleQubit, 2, vec![0], "X").unwrap();
    doc.set_condition_source(target, Some(source)).unwrap();
    let below = doc.place(GateType::SingleQubit, 3, vec![2], "Wide gate").unwrap();
    doc.set_condition_source(below, Some(source)).unwrap();
    doc
}

fn reset_and_end() -> CircuitDocument {
    let mut doc = CircuitDocument::new(3, 6).unwrap();
    let end = doc.place(GateType::Measurement, 1, vec![0], "").unwrap();
    doc.set_meter_output(end, MeterOutput::End);
    doc.place(GateType::Reset, 3, vec![0], "0").unwrap();
    doc.place(GateType::SingleQubit, 4, vec![0], "H").unwrap();
    let quantum = doc.place(GateType::Measurement, 2, vec![1], "").unwrap();
    doc.set_meter_output(quantum, MeterOutput::Quantum);
    doc.place(GateType::Reset, 4, vec![1], "1").unwrap();
    doc.set_wire_label(0, WireLabel { text: "q_0".into(), render_latex: true, classical: false });
    doc.set_wire_label(2, WireLabel { text: "Anc".into(), render_latex: false, classical: false });
    doc
}

fn every_gate() -> CircuitDocument {
    let mut doc = CircuitDocument::new(5, 12).unwrap();
    doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
    doc.place(GateType::TwoQubit, 0, vec![2, 3], "U").unwrap();
    doc.place(GateType::CNOT, 1, vec![0, 1], "").unwrap();
    doc.place_cnot(2, vec![0, 1, 2], 2, "").unwrap();
    doc.place(GateType::Toffoli, 3, vec![0, 1, 2], "").unwrap();
    doc.place(GateType::Swap, 4, vec![0, 2], "").unwrap();
    let crossing = doc.place(GateType::Swap, 5, vec![1, 3], "").unwrap();
    doc.set_swap_style(crossing, SwapStyle::Crossing);
    doc.place(GateType::CZ, 6, vec![0, 3], "").unwrap();
    doc.place(GateType::ControlledPhase, 7, vec![4, 1], r"\phi").unwrap();
    doc.place(GateType::RXX, 8, vec![0, 2], "XX").unwrap();
    doc.place(GateType::RYY, 8, vec![3, 4], "YY").unwrap();
    doc.place(GateType::RZZ, 9, vec![1, 3], "ZZ").unwrap();
    let blocks = doc.place(GateType::MultiQubit, 10, vec![0, 2], "V").unwrap();
    doc.set_connection_style(blocks, ConnectionStyle::WireBreaks);
    let markers = doc.place(GateType::MultiQubit, 11, vec![1, 3], "W").unwrap();
    doc.set_connection_style(markers, ConnectionStyle::ConnectionMarkers);
    doc.place(GateType::Measurement, 11, vec![4], "").unwrap();
    doc
}

fn special_text() -> CircuitDocument {
    let mut doc = CircuitDocument::new(2, 3).unwrap();
    doc.place(GateType::SingleQubit, 0, vec![0], "a_b & 50% #1").unwrap();
    doc.place(GateType::SingleQubit, 1, vec![1], r"{x}~^\y$").unwrap();
    let wide = doc.place(GateType::SingleQubit, 2, vec![0], r"\frac{a+b}{\sqrt{2}}").unwrap();
    doc.set_gate_latex(wide, true);
    doc
}

fn empty() -> CircuitDocument {
    CircuitDocument::new(2, 2).unwrap()
}

/// Named reference circuits covering every gate family.
pub fn circuits() -> Vec<(&'static str, CircuitDocument)> {
    vec![
        ("empty", empty()),
        ("bell", bell()),
        ("measured", measured()),
        ("feedback", feedback()),
        ("reset_and_end", reset_and_end()),
        ("every_gate", every_gate()),
        ("special_text", special_text()),
    ]
}

/// The first `pdflatex` that runs, also checking the usual macOS TeX location.
pub fn find_pdflatex() -> Option<&'static str> {
    ["pdflatex", "/Library/TeX/texbin/pdflatex"]
        .into_iter()
        .find(|p| std::process::Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()))
}

/// Every kind of open control, and two opposite conditions on one measurement.
/// Not one of [`circuits`]: it has no golden files.
pub fn open_controls() -> CircuitDocument {
    let mut doc = CircuitDocument::new(5, 9).unwrap();
    doc.place(GateType::SingleQubit, 0, vec![0], "H").unwrap();
    // Controls on wires 0 (open), 1 and 2; target 3.
    let cnot = doc.place_cnot(1, vec![0, 1, 2, 3], 3, "").unwrap();
    doc.set_control_open(cnot, 0, true);
    // A middle open control between targets, and an open one at the bottom.
    let multi = doc.place_cnot(2, vec![1, 3, 0, 2], 2, "").unwrap();
    doc.set_control_open(multi, 1, true);
    doc.set_control_open(multi, 3, true);
    let cz = doc.place(GateType::CZ, 3, vec![0, 2], "").unwrap();
    doc.set_control_open(cz, 0, true);
    doc.set_control_open(cz, 2, true);
    let phase = doc.place(GateType::ControlledPhase, 4, vec![1, 3], "pi/2").unwrap();
    doc.set_control_open(phase, 1, true);
    let meter = doc.place(GateType::Measurement, 5, vec![0], "").unwrap();
    doc.set_wire_classical(4, true);
    doc.set_result_wire(meter, Some(4)).unwrap();
    let open = doc.place(GateType::SingleQubit, 6, vec![1], "X").unwrap();
    doc.set_condition_source(open, Some(meter)).unwrap();
    doc.set_condition_open(open, true);
    doc.set_connector_label(open, "m=0");
    let filled = doc.place(GateType::SingleQubit, 7, vec![2], "Z").unwrap();
    doc.set_condition_source(filled, Some(meter)).unwrap();
    doc
}
