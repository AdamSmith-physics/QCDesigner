use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::layout::{CnotGeometry, cnot_symbol};
use crate::models::{Gate, RenderSettings};
use crate::utils::constants::gate_button as constants;
use crate::utils::pixel_snap::{centred_extent, line_span, stroke_dp};

// --- cnot_button ---
//
// One grid element for a CNOT: `gate_size` wide and as tall as the rows it
// spans, placed in the flex column at the top row of its span. The symbol
// geometry comes from `layout::cnot_symbol`, the same helper the window-free
// layout uses, so the canvas and export agree.
//
// The whole element is the hit region, matching `CircuitLayout::gate_at_point`.
// On hover (when not selected) it fills with the gate background and lifts with
// the same shadow as a gate box. When selected it looks like a selected gate
// box: white background, blue border and outline. The symbol stays black.
pub fn cnot_button(
    render_settings: RenderSettings,
    gate: &Gate,
    is_selected: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let (controls, targets) = gate.cnot_wires();
    let geometry = cnot_symbol(&render_settings, controls, targets);
    let size = geometry.bounds;
    symbol_button(gate, size, render_settings, is_selected, false, None, on_click, move |window, origin| {
        paint_cnot(window, origin, &geometry, constants::BUTTON_FG)
    })
}

/// A label drawn beside a symbol, inside its element. The element is as wide as
/// the label needs: `left` and `right` are the space before and after it.
pub(super) struct SymbolLabel {
    pub element: AnyElement,
    pub left: f32,
    pub right: f32,
}

/// The grid element shared by multi-row symbols (CNOT, SWAP): sizing, hover
/// and selected styling, and the click target. `paint` draws the symbol at the
/// element's origin. With `border_on_top` the selected border is an overlay
/// drawn after the symbol, so symbol parts (such as white breaks) cannot
/// cover it; otherwise it is the element's own border.
pub(super) fn symbol_button(
    gate: &Gate,
    size: crate::layout::Rect,
    render_settings: RenderSettings,
    is_selected: bool,
    border_on_top: bool,
    label: Option<SymbolLabel>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    paint: impl Fn(&mut Window, Point<Pixels>) + 'static,
) -> AnyElement {

    // Absolute insets are measured from inside the border, so a selected
    // CNOT's canvas reaches out over its border to keep the symbol in place.
    let own_border = is_selected && !border_on_top;
    let inset = px(if own_border { -render_settings.line_thickness } else { 0.0 });
    let symbol = canvas(
        |_bounds, _window, _cx| {},
        move |bounds, _state, window, _cx| {
            paint(window, bounds.origin)
        },
    )
    .absolute().top(inset).left(inset).right(inset).bottom(inset);

    div()
        .id(gate.id())
        .relative()
        .flex_none()
        .h(px(size.height))
        // With a label, `size.width` is a minimum and the label widens the element.
        .when(label.is_none(), |this| this.w(px(size.width)))
        .when_some(label.as_ref(), |this, label| {
            this.min_w(px(size.width)).flex().items_center().pl(px(label.left)).pr(px(label.right))
        })
        .rounded(px(render_settings.corner_radius))
        .cursor_pointer()
        .when(!is_selected, |this| {
            this.hover(|style| style.bg(constants::BUTTON_BG).shadow(vec![constants::BOX_SHADOW]))
        })
        .when(own_border, |this| {
            // As `gate_button` draws a selected box.
            this.bg(constants::BUTTON_BG)
                .border(px(render_settings.line_thickness))
                .border_color(constants::BUTTON_SELECTED)
                .shadow(vec![constants::BOX_BORDER])
        })
        .when(is_selected && border_on_top, |this| {
            this.bg(constants::BUTTON_BG).shadow(vec![constants::BOX_BORDER])
        })
        .child(symbol)
        .children(label.map(|label| label.element))
        .when(is_selected && border_on_top, |this| {
            this.child(
                div()
                    .absolute()
                    .top_0().left_0().right_0().bottom_0()
                    .rounded(px(render_settings.corner_radius))
                    .border(px(render_settings.line_thickness))
                    .border_color(constants::BUTTON_SELECTED),
            )
        })
        .on_click(on_click)
        .into_any_element()
}

/// A rectangle in device pixels: `[x.0, x.1) × [y.0, y.1)`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct DeviceRect {
    x: (f32, f32),
    y: (f32, f32),
}

/// A circle in logical window coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LogicalCircle {
    center: (f32, f32),
    radius: f32,
}

/// The parts of a CNOT symbol, ready to paint.
///
/// Straight parts are snapped to device pixels with the same rule as the
/// wires (`pixel_snap`), so GPUI's own quad snapping leaves them unchanged.
/// The dot and ring are anti-aliased paths, which GPUI does not snap: they sit
/// exactly on the snapped wire's centre line and keep their size whatever the
/// line thickness, so stepping the thickness doesn't make them jump.
#[derive(Debug, Clone, PartialEq)]
struct CnotParts {
    connector: DeviceRect,
    dots: Vec<LogicalCircle>,
    targets: Vec<TargetParts>,
    stroke_dp: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct TargetParts {
    arm_horizontal: DeviceRect,
    arm_vertical: DeviceRect,
    /// Radius to the centre of the ring's stroke.
    ring: LogicalCircle,
}

/// Window-free parts for `geometry` drawn with its origin at `origin`
/// (logical window coordinates) on a display with `scale` device px per px.
fn cnot_parts(origin: (f32, f32), geometry: &CnotGeometry, scale: f32) -> CnotParts {
    let stroke = geometry.stroke;
    let x = line_span(origin.0 + geometry.connector.x, stroke, scale);
    let wire_span = |y| line_span(origin.1 + y, stroke, scale);
    let mid = |span: (f32, f32)| (span.0 + span.1) / (2.0 * scale);
    let circle = |y, radius| LogicalCircle { center: (mid(x), mid(y)), radius };
    CnotParts {
        // Covers both outer centre lines; the ends sit inside the symbols.
        connector: DeviceRect {
            x,
            y: (wire_span(geometry.connector.y_start).0, wire_span(geometry.connector.y_end).1),
        },
        dots: geometry.controls.iter().map(|dot| circle(wire_span(dot.center.y), dot.radius)).collect(),
        targets: geometry.targets.iter().map(|target| {
            let y = wire_span(target.center.y);
            let diameter = 2.0 * target.radius;
            TargetParts {
                arm_horizontal: DeviceRect { x: centred_extent(x, diameter, scale), y },
                arm_vertical: DeviceRect { x, y: centred_extent(y, diameter, scale) },
                ring: circle(y, target.radius),
            }
        }).collect(),
        stroke_dp: stroke_dp(stroke, scale),
    }
}

/// A closed circular path built from two half-arcs.
fn circle_path(mut builder: PathBuilder, circle: LogicalCircle) -> Option<Path<Pixels>> {
    let (cx, cy) = circle.center;
    let r = circle.radius;
    let radii = point(px(r), px(r));
    builder.move_to(point(px(cx + r), px(cy)));
    builder.arc_to(radii, px(0.0), false, true, point(px(cx - r), px(cy)));
    builder.arc_to(radii, px(0.0), false, true, point(px(cx + r), px(cy)));
    builder.close();
    builder.build().ok()
}

/// Paint a CNOT symbol whose geometry is relative to `origin`.
pub fn paint_cnot(window: &mut Window, origin: Point<Pixels>, geometry: &CnotGeometry, color: Hsla) {
    let scale = window.scale_factor();
    let parts = cnot_parts((f32::from(origin.x), f32::from(origin.y)), geometry, scale);
    let bounds = |rect: DeviceRect| Bounds {
        origin: point(px(rect.x.0 / scale), px(rect.y.0 / scale)),
        size: size(px((rect.x.1 - rect.x.0) / scale), px((rect.y.1 - rect.y.0) / scale)),
    };

    window.paint_quad(fill(bounds(parts.connector), color));
    for dot in parts.dots {
        if let Some(path) = circle_path(PathBuilder::fill(), dot) {
            window.paint_path(path, color);
        }
    }
    for target in parts.targets {
        if let Some(path) = circle_path(PathBuilder::stroke(px(parts.stroke_dp / scale)), target.ring) {
            window.paint_path(path, color);
        }
        window.paint_quad(fill(bounds(target.arm_horizontal), color));
        window.paint_quad(fill(bounds(target.arm_vertical), color));
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that would import GPUI's `test` attribute macro.
    use super::cnot_parts;
    use crate::layout::{cnot_symbol, row_pitch};
    use crate::models::RenderSettings;
    use crate::utils::pixel_snap::{line_span, stroke_dp};

    /// A CZ/controlled phase is drawn as a CNOT with two controls: dots and
    /// connector land on the snapped wires and the connector ends inside the dots.
    #[test]
    fn phase_parts_coincide_with_snapped_wires() {
        use crate::layout::phase_symbol;
        for scale in [1.0, 2.0] {
            for line_thickness in [0.5, 1.0, 1.5, 2.0, 5.0] {
                let settings = RenderSettings { line_thickness, ..Default::default() };
                let gate = phase_symbol(&settings, [2, 0], None).symbol;
                let p = cnot_parts((8.0, 0.0), &gate, scale);
                let wire = |row: usize| line_span(row as f32 * row_pitch(&settings) + 20.0, line_thickness, scale);
                assert_eq!(p.connector.y, (wire(0).0, wire(2).1));
                assert_eq!(p.dots.len(), 2);
                assert!(p.targets.is_empty());
                for (dot, row) in p.dots.iter().zip([0, 2]) {
                    assert_eq!(dot.center.1, (wire(row).0 + wire(row).1) / (2.0 * scale));
                    assert_eq!(dot.center.0, (p.connector.x.0 + p.connector.x.1) / (2.0 * scale));
                    assert_eq!(dot.radius, 0.12 * settings.gate_size);
                }
            }
        }
    }

    /// The CNOT's parts sit exactly on the wires as `CircuitView` draws them.
    /// Straight parts are whole device pixels with GPUI's border stroke width;
    /// the dot and ring are centred on the snapped wire centre line and their
    /// size depends on `gate_size` only.
    #[test]
    fn cnot_parts_coincide_with_snapped_wires() {
        for scale in [1.0, 2.0] {
            for gate_size in [40.0, 45.0] {
                let mut sizes = Vec::new();
                for line_thickness in [1.0, 1.5, 2.0, 2.5] {
                    for canvas_y in [0.0, 17.0, 16.5] {
                        let settings = RenderSettings { gate_size, line_thickness, ..Default::default() };
                        let wire = |row: usize| {
                            let center = canvas_y + row as f32 * row_pitch(&settings) + gate_size / 2.0;
                            line_span(center, line_thickness, scale)
                        };
                        let wire_centre = |row: usize| (wire(row).0 + wire(row).1) / 2.0;
                        for (control, target) in [(0, 1), (1, 0), (0, 2), (2, 1)] {
                            let top = control.min(target);
                            let geometry = cnot_symbol(&settings, &[control], &[target]);
                            let element_y = canvas_y + top as f32 * row_pitch(&settings);
                            let p = cnot_parts((8.0, element_y), &geometry, scale);
                            let target_parts = p.targets[0];
                            let case = format!("scale {scale} lt {line_thickness} gs {gate_size} y {canvas_y} {control}->{target}");

                            let stroke = stroke_dp(line_thickness, scale);
                            assert_eq!(p.stroke_dp, stroke, "{case}");
                            assert_eq!(p.connector.x.1 - p.connector.x.0, stroke, "{case}");
                            // The plus's horizontal arm is the target wire.
                            assert_eq!(target_parts.arm_horizontal.y, wire(target), "{case}");
                            // Connector reaches both wires.
                            let (upper, lower) = (wire(top), wire(control.max(target)));
                            assert_eq!(p.connector.y, (upper.0, lower.1), "{case}");
                            // Straight parts share the connector's centre and whole device pixels.
                            let twice = |span: (f32, f32)| span.0 + span.1;
                            for rect in [target_parts.arm_horizontal, target_parts.arm_vertical] {
                                assert_eq!(twice(rect.x), twice(p.connector.x), "{case}");
                            }
                            assert_eq!(twice(target_parts.arm_vertical.y), twice(wire(target)), "{case}");
                            for rect in [p.connector, target_parts.arm_horizontal, target_parts.arm_vertical] {
                                for v in [rect.x.0, rect.x.1, rect.y.0, rect.y.1] {
                                    assert_eq!(v, v.round(), "{case}");
                                }
                            }
                            // Circles sit on the snapped centre lines, exactly.
                            let x_centre = twice(p.connector.x) / (2.0 * scale);
                            assert_eq!(p.dots[0].center, (x_centre, wire_centre(control) / scale), "{case}");
                            assert_eq!(target_parts.ring.center, (x_centre, wire_centre(target) / scale), "{case}");
                            sizes.push((p.dots[0].radius, target_parts.ring.radius));
                        }
                    }
                }
                // Circle sizes depend on gate_size only, never on line thickness.
                assert!(sizes.iter().all(|&s| s == sizes[0]), "scale {scale} gs {gate_size}");
                assert_eq!(sizes[0], (0.12 * gate_size, 0.3 * gate_size));
            }
        }
    }
}
