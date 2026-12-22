use gpui_kit::*;

use super::cnot_button::{ring_cut, symbol_button};
use crate::layout::{SWAP_ERASE_MARGIN, Point as LayoutPoint, Spline, SwapGeometry, subtract_ranges, swap_symbol};
use crate::utils::SwapStyle;
use crate::models::{Gate, RenderSettings};
use crate::utils::constants::gate_button as constants;
use crate::utils::pixel_snap::{edge, line_span, stroke_dp};

// --- swap_button ---
//
// One grid element for a SWAP, styled exactly like a CNOT element (see
// `cnot_button`): `gate_size` wide, spanning its rows, the whole element being
// the hit region. Geometry comes from `layout::swap_symbol`.
pub fn swap_button(
    render_settings: RenderSettings,
    gate: &Gate,
    hidden: Vec<(f32, f32)>,
    is_selected: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let mut geometry = swap_symbol(&render_settings, gate.swap_wires(), gate.swap_style());
    geometry.hidden = hidden;
    let size = geometry.bounds;
    // A selected SWAP has a border over its outer `line_thickness`; the crossing
    // strands and their white parts stay inside it and meet it cleanly.
    let border = if is_selected { render_settings.line_thickness } else { 0.0 };
    symbol_button(gate, size, render_settings, is_selected, true, None, on_click, move |window, bounds| {
        paint_swap(window, bounds.origin, &geometry, constants::BUTTON_FG, border)
    })
}

/// A rectangle in device pixels: `[x.0, x.1) × [y.0, y.1)`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct DeviceRect {
    x: (f32, f32),
    y: (f32, f32),
}

/// A cross in logical window coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LogicalCross {
    center: (f32, f32),
    half_extent: f32,
}

/// A Crossing-style strand in logical window coordinates: its spline, plus a
/// straight lead continuing it horizontally past each end of the element.
///
/// The leads lie exactly on the snapped wire (same centre line, same width), so
/// they look like the wire itself, and they carry the stroke's butt caps out of
/// the painted region. Without them, the caps would sit at the element's edge:
/// GPUI flattens the curve into chords, so the cap is square to the first
/// chord, not to the horizontal tangent, and is tilted. On a thick line that
/// leaves a notch where the strand meets the wire.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Strand {
    lead_in: LayoutPoint,
    spline: Spline,
    lead_out: LayoutPoint,
}

/// The parts of a SWAP symbol, ready to paint. The connector is snapped to
/// device pixels like the wires; the diagonal arms are anti-aliased paths
/// centred exactly on the snapped wire centre line.
#[derive(Debug, Clone, PartialEq)]
struct SwapParts {
    connector: DeviceRect,
    crosses: [LogicalCross; 2],
    /// Crossing style: where painting is allowed, the element less any
    /// selection border, on whole device pixels where GPUI puts the element's
    /// own edges.
    clip: DeviceRect,
    /// Crossing style: the operand wires' stretches inside the element, to blank
    /// before the strands are drawn.
    erase: [DeviceRect; 2],
    /// Crossing style: under-strand first, ends on the snapped wire centre lines.
    strands: [Strand; 2],
    stroke_dp: f32,
}

/// Window-free parts for `geometry` drawn with its origin at `origin`
/// (logical window coordinates) on a display with `scale` device px per px,
/// with a selection border `border` px wide (0 when not selected).
fn swap_parts(origin: (f32, f32), geometry: &SwapGeometry, border: f32, scale: f32) -> SwapParts {
    let stroke = geometry.stroke;
    let x = line_span(origin.0 + geometry.connector.x, stroke, scale);
    let wire_span = |y| line_span(origin.1 + y, stroke, scale);
    let mid = |span: (f32, f32)| (span.0 + span.1) / (2.0 * scale);
    let wire_y = geometry.crosses.map(|cross| wire_span(cross.center.y));
    let (rail_offset, rail_stroke) = crate::layout::classical_rail_geometry_for(geometry.bounds.width, stroke);
    let bounds = geometry.bounds;
    let edges = (edge(origin.0 + bounds.x, scale), edge(origin.0 + bounds.x + bounds.width, scale));
    // GPUI draws the border inward from the element's edges, `stroke_dp` wide.
    let inset = stroke_dp(border, scale);
    let clip_x0 = edges.0 + inset;
    let clip = DeviceRect {
        x: (clip_x0, (edges.1 - inset).max(clip_x0)),
        y: (edge(origin.1 + bounds.y, scale), edge(origin.1 + bounds.y + bounds.height, scale)),
    };
    // End points sit on the snapped wire centre lines and the snapped element
    // edges, where the blanking and clip stop and the wire takes over; the
    // interior keeps its shape. (Every control point shares a wire's y.)
    let x_scale = (edges.1 - edges.0) / (scale * bounds.width);
    let place = |p: LayoutPoint| LayoutPoint {
        x: edges.0 / scale + (p.x - bounds.x) * x_scale,
        y: mid(wire_span(p.y)),
    };
    // Long enough for the widest stroke's caps to fall outside the element.
    let lead = geometry.break_width.max(stroke);
    let strand = |s: Spline| {
        let spline = Spline {
            start: place(s.start),
            control_a: place(s.control_a),
            control_b: place(s.control_b),
            end: place(s.end),
        };
        Strand {
            lead_in: LayoutPoint { x: spline.start.x - lead, ..spline.start },
            spline,
            lead_out: LayoutPoint { x: spline.end.x + lead, ..spline.end },
        }
    };
    SwapParts {
        // A little taller than the wire, so antialiasing leaves no halo.
        erase: wire_y.map(|y| {
            let margin = SWAP_ERASE_MARGIN * scale;
            let rail_reach = (rail_offset + rail_stroke / 2.0) * scale + margin;
            let expansion = (rail_reach - ((y.1 - y.0) / 2.0 + margin)).max(0.0);
            DeviceRect { x: edges, y: (y.0 - margin - expansion, y.1 + margin + expansion) }
        }),
        clip,
        strands: geometry.strands.map(strand),
        connector: DeviceRect {
            x,
            y: (wire_span(geometry.connector.y_start).0, wire_span(geometry.connector.y_end).1),
        },
        crosses: geometry.crosses.map(|cross| LogicalCross {
            center: (mid(x), mid(wire_span(cross.center.y))),
            half_extent: cross.half_extent,
        }),
        stroke_dp: stroke_dp(stroke, scale),
    }
}

/// Logical bounds of a device-pixel rectangle.
fn logical_bounds(rect: DeviceRect, scale: f32) -> Bounds<Pixels> {
    Bounds {
        origin: point(px(rect.x.0 / scale), px(rect.y.0 / scale)),
        size: size(px((rect.x.1 - rect.x.0) / scale), px((rect.y.1 - rect.y.0) / scale)),
    }
}

/// A strand (with its leads) stroked `width` logical px wide.
fn strand_path(strand: &Strand, width: f32) -> Option<Path> {
    let p = |p: LayoutPoint| point(px(p.x), px(p.y));
    let spline = strand.spline;
    let mut builder = PathBuilder::stroke(px(width));
    builder.move_to(p(strand.lead_in));
    builder.line_to(p(spline.start));
    builder.cubic_bezier_to(p(spline.end), p(spline.control_a), p(spline.control_b));
    builder.line_to(p(strand.lead_out));
    builder.build().ok()
}

/// Paint a SWAP symbol whose geometry is relative to `origin`. In Crossing style
/// everything is clipped to the element, less a selection border `border` px
/// wide at its left and right, so no stroke end, white patch or break can show
/// over or beside the border.
pub fn paint_swap(window: &mut Window, origin: Point<Pixels>, geometry: &SwapGeometry, color: Hsla, border: f32) {
    let scale = window.scale_factor();
    let parts = swap_parts((f32::from(origin.x), f32::from(origin.y)), geometry, border, scale);
    if geometry.style == SwapStyle::Crossing {
        let mask = ContentMask { bounds: logical_bounds(parts.clip, scale) };
        window.with_content_mask(Some(mask), |window| {
            paint_crossing(window, &parts, geometry.break_width, scale, color)
        });
        return;
    }
    // The connector, less the insides of open rings on it.
    let cuts: Vec<(f32, f32)> = geometry.hidden.iter().map(|&(from, to)| {
        let (top, bottom) = line_span(f32::from(origin.y) + (from + to) / 2.0, geometry.stroke, scale);
        ring_cut((top + bottom) / (2.0 * scale), (to - from) / 2.0, scale)
    }).collect();
    for (top, bottom) in subtract_ranges(parts.connector.y.0, parts.connector.y.1, &cuts) {
        window.paint_quad(fill(logical_bounds(DeviceRect { y: (top, bottom), ..parts.connector }, scale), color));
    }
    for cross in parts.crosses {
        let (cx, cy) = cross.center;
        let h = cross.half_extent;
        let mut builder = PathBuilder::stroke(px(parts.stroke_dp / scale));
        builder.move_to(point(px(cx - h), px(cy - h)));
        builder.line_to(point(px(cx + h), px(cy + h)));
        builder.move_to(point(px(cx - h), px(cy + h)));
        builder.line_to(point(px(cx + h), px(cy - h)));
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    }
}

/// Logical widths of the white break stroke and the visible strand stroke.
fn crossing_widths(parts: &SwapParts, break_width: f32, scale: f32) -> (f32, f32) {
    let line = parts.stroke_dp / scale;
    (break_width.max(line), line)
}

/// Crossing style: blank the wires inside the element, then draw the under
/// strand, and the over strand on a white break that also cuts it and any
/// wire between the operands.
fn paint_crossing(window: &mut Window, parts: &SwapParts, break_width: f32, scale: f32, color: Hsla) {
    for rect in parts.erase {
        window.paint_quad(fill(logical_bounds(rect, scale), white()));
    }
    let (break_stroke, line) = crossing_widths(parts, break_width, scale);
    for strand in &parts.strands {
        for (width, color) in [(break_stroke, white()), (line, color)] {
            if let Some(path) = strand_path(strand, width) {
                window.paint_path(path, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that would import GPUI's `test` attribute macro.
    use super::{crossing_widths, strand_path, swap_parts};
    use crate::layout::{row_pitch, swap_symbol};
    use crate::models::RenderSettings;
    use crate::utils::SwapStyle;
    use crate::utils::pixel_snap::{edge, line_span, stroke_dp};

    #[test]
    fn crossing_clip_keeps_clear_of_the_selection_border() {
        for scale in [1.0, 2.0] {
            for line_thickness in [0.5, 1.0, 1.5, 2.0, 5.0] {
                for origin in [(8.0, 0.0), (8.25, 3.5), (8.5, 3.75)] {
                    let mut settings = RenderSettings::default();
                    settings.line_thickness = line_thickness;
                    let geometry = swap_symbol(&settings, [0, 2], SwapStyle::Crossing);
                    let b = geometry.bounds;
                    let case = format!("scale {scale} lt {line_thickness} {origin:?}");
                    let edges = (edge(origin.0, scale), edge(origin.0 + b.width, scale));
                    let rows = (edge(origin.1, scale), edge(origin.1 + b.height, scale));

                    // Unselected: the whole element, on GPUI's edges, as far as the blanking.
                    let p = swap_parts(origin, &geometry, 0.0, scale);
                    assert_eq!((p.clip.x, p.clip.y), (edges, rows), "{case}");
                    assert!(p.erase.iter().all(|e| e.x == p.clip.x), "{case}");
                    // Selected: inside the border on each side, full height.
                    let p = swap_parts(origin, &geometry, line_thickness, scale);
                    let inset = stroke_dp(line_thickness, scale);
                    assert_eq!(p.clip.x, (edges.0 + inset, edges.1 - inset), "{case}");
                    assert_eq!(p.clip.y, rows, "{case}");
                }
            }
        }
        // Never negative, even for an absurd border.
        let geometry = swap_symbol(&RenderSettings::default(), [0, 1], SwapStyle::Crossing);
        let p = swap_parts((0.0, 0.0), &geometry, 30.0, 1.0);
        assert_eq!(p.clip.x.0, p.clip.x.1);
    }

    #[test]
    fn crossing_swap_erases_displaced_classical_rails() {
        let mut settings = RenderSettings::default();
        settings.gate_size = 10.0;
        settings.line_thickness = 5.0;
        settings.row_gap = 0.0;
        let geometry = swap_symbol(&settings, [0, 1], SwapStyle::Crossing);
        let parts = swap_parts((0.0, 0.0), &geometry, 0.0, 1.0);
        let (offset, rail_stroke) = crate::layout::classical_rail_geometry(&settings);
        let required_reach = offset + rail_stroke / 2.0 + crate::layout::SWAP_ERASE_MARGIN;
        for (cross, erase) in geometry.crosses.iter().zip(parts.erase) {
            let snapped = line_span(cross.center.y, geometry.stroke, 1.0);
            let center = (erase.y.0 + erase.y.1) / 2.0;
            let half = (erase.y.1 - erase.y.0) / 2.0;
            assert!((center - (snapped.0 + snapped.1) / 2.0).abs() < 0.01);
            assert!(half >= required_reach);
        }
    }

    /// Where an unselected Crossing SWAP meets its wires, the strand's stroke
    /// covers the whole width of the wire just inside each edge of the element,
    /// so the wire runs into the strand with no notch, step or sliver of the
    /// white blanking showing. Checked on the geometry: each end is a
    /// horizontal lead on the wire's centre line, reaching past the clip edge,
    /// and the stroke is at least as wide as the snapped wire.
    #[test]
    fn crossing_strands_join_the_wires_seamlessly() {
        let mut thicknesses = vec![0.5];
        while *thicknesses.last().unwrap() < 5.0 {
            thicknesses.push(thicknesses.last().unwrap() + 0.5);
        }
        // x(t), y(t) of the strand's cubic spline.
        let at = |s: &crate::layout::Spline, t: f32| {
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            (
                a * s.start.x + b * s.control_a.x + c * s.control_b.x + d * s.end.x,
                a * s.start.y + b * s.control_a.y + c * s.control_b.y + d * s.end.y,
            )
        };
        let eps = 1e-3;
        for scale in [1.0, 2.0] {
            for gate_size in [10.0, 20.0, 40.0, 45.0, 100.0] {
                for &line_thickness in &thicknesses {
                    for origin in [(8.0, 0.0), (8.25, 16.5), (8.5, 17.0), (8.75, 3.25)] {
                        let mut settings = RenderSettings::default();
                        settings.gate_size = gate_size;
                        settings.line_thickness = line_thickness;
                        for wires in [[0, 1], [0, 3]] {
                            let geometry = swap_symbol(&settings, wires, SwapStyle::Crossing);
                            let p = swap_parts(origin, &geometry, 0.0, scale);
                            let wire = |row: usize| {
                                let center = origin.1 + row as f32 * row_pitch(&settings) + gate_size / 2.0;
                                line_span(center, line_thickness, scale)
                            };
                            let (top, bottom) = (wire(0), wire(wires[1]));
                            // The under strand runs bottom to top, the over strand top to bottom.
                            for (strand, (left, right)) in p.strands.iter().zip([(bottom, top), (top, bottom)]) {
                                let case = format!("scale {scale} gs {gate_size} lt {line_thickness} {origin:?} {wires:?}");
                                let s = &strand.spline;
                                // (a) Horizontal leads, tangent to the spline.
                                assert_eq!(strand.lead_in.y, s.start.y, "{case}");
                                assert_eq!(s.control_a.y, s.start.y, "{case}");
                                assert_eq!(strand.lead_out.y, s.end.y, "{case}");
                                assert_eq!(s.control_b.y, s.end.y, "{case}");
                                // (b) The leads reach past the clip edges by the full
                                // lead length, which exceeds half the stroke (its caps).
                                let lead = geometry.break_width.max(geometry.stroke) * scale;
                                assert!(lead >= p.stroke_dp / 2.0 - eps, "{case}: lead shorter than caps");
                                assert!(strand.lead_in.x * scale <= p.clip.x.0 - lead + eps, "{case}: lead_in short");
                                assert!(strand.lead_out.x * scale >= p.clip.x.1 + lead - eps, "{case}: lead_out short");
                                // Widths passed to the painter are logical px.
                                let (break_stroke, line) = crossing_widths(&p, geometry.break_width, scale);
                                assert!((line * scale - p.stroke_dp).abs() < eps, "{case}: line width not /scale");
                                assert!(break_stroke >= line, "{case}: break narrower than line");
                                assert!(strand_path(strand, line).is_some(), "{case}: no path");
                                assert!(strand_path(strand, break_stroke).is_some(), "{case}: no break path");
                                // (c) The stroke covers the wire's snapped span at each end.
                                let half = p.stroke_dp / 2.0;
                                for (y, span) in [(s.start.y, left), (s.end.y, right)] {
                                    assert!(y * scale - half <= span.0 + eps, "{case}: band top");
                                    assert!(y * scale + half >= span.1 - eps, "{case}: band bottom");
                                }
                                // (d) Just inside each edge, whether on a lead or on the
                                // spline, the centre line is still on the wire.
                                for (x, y) in [(p.clip.x.0 + 0.05, s.start.y), (p.clip.x.1 - 0.05, s.end.y)] {
                                    let sample_x = x / scale;
                                    if sample_x >= strand.lead_in.x && sample_x <= s.start.x
                                        || sample_x >= s.end.x && sample_x <= strand.lead_out.x
                                    {
                                        continue; // on a lead, covered by (a)
                                    }
                                    let (mut lo, mut hi) = (0.0f32, 1.0f32);
                                    for _ in 0..40 {
                                        let mid = (lo + hi) / 2.0;
                                        if at(s, mid).0 < sample_x { lo = mid } else { hi = mid }
                                    }
                                    let (_, cy) = at(s, (lo + hi) / 2.0);
                                    assert!((cy - y).abs() * scale < 0.01, "{case}: centre line off the wire at x {x}");
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn swap_parts_coincide_with_snapped_wires() {
        for scale in [1.0, 2.0] {
            for line_thickness in [1.0, 1.5, 2.0, 2.5] {
                for canvas_y in [0.0, 17.0, 16.5] {
                    let mut settings = RenderSettings::default();
                    settings.line_thickness = line_thickness;
                    let gate_size = settings.gate_size;
                    let wire = |row: usize| {
                        let center = canvas_y + row as f32 * row_pitch(&settings) + gate_size / 2.0;
                        line_span(center, line_thickness, scale)
                    };
                    for wires in [[0, 1], [1, 0], [0, 2], [2, 1]] {
                        let top = wires[0].min(wires[1]);
                        let bottom = wires[0].max(wires[1]);
                        let geometry = swap_symbol(&settings, wires, SwapStyle::Cross);
                        let element_y = canvas_y + top as f32 * row_pitch(&settings);
                        let p = swap_parts((8.0, element_y), &geometry, 0.0, scale);
                        let case = format!("scale {scale} lt {line_thickness} y {canvas_y} {wires:?}");

                        assert_eq!(p.stroke_dp, stroke_dp(line_thickness, scale), "{case}");
                        assert_eq!(p.connector.x.1 - p.connector.x.0, p.stroke_dp, "{case}");
                        assert_eq!(p.connector.y, (wire(top).0, wire(bottom).1), "{case}");
                        // The blanking patches cover each wire with a margin on both sides.
                        let (rail_offset, rail_stroke) = crate::layout::classical_rail_geometry(&settings);
                        for (rect, row) in p.erase.iter().zip([top, bottom]) {
                            let y = wire(row);
                            let base_half = (y.1 - y.0) / 2.0 + scale;
                            let half = base_half.max((rail_offset + rail_stroke / 2.0 + 1.0) * scale);
                            let extra = half - base_half;
                            assert_eq!(rect.y, (y.0 - scale - extra, y.1 + scale + extra), "{case}");
                            assert_eq!(rect.x.1 - rect.x.0, 40.0 * scale, "{case}");
                        }
                        for v in [p.connector.x.0, p.connector.x.1, p.connector.y.0, p.connector.y.1] {
                            assert_eq!(v, v.round(), "{case}");
                        }
                        let x_centre = (p.connector.x.0 + p.connector.x.1) / (2.0 * scale);
                        for (cross, row) in p.crosses.iter().zip([top, bottom]) {
                            let y = (wire(row).0 + wire(row).1) / (2.0 * scale);
                            assert_eq!(cross.center, (x_centre, y), "{case}");
                            assert_eq!(cross.half_extent, 0.3 * 0.85 * gate_size, "{case}");
                        }
                        // Strand ends and their leads lie on the snapped wire centre lines.
                        for (strand, (left, right)) in p.strands.iter().zip([(bottom, top), (top, bottom)]) {
                            let centre = |row: usize| (wire(row).0 + wire(row).1) / (2.0 * scale);
                            assert_eq!(strand.lead_in.y, centre(left), "{case}");
                            assert_eq!(strand.spline.start.y, centre(left), "{case}");
                            assert_eq!(strand.spline.end.y, centre(right), "{case}");
                            assert_eq!(strand.lead_out.y, centre(right), "{case}");
                            assert!(strand.lead_in.x * scale < p.clip.x.0, "{case}");
                            assert!(strand.lead_out.x * scale > p.clip.x.1, "{case}");
                        }
                    }
                }
            }
        }
    }
}
