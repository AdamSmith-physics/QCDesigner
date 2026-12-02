//! Window-free device-pixel snapping, shared by the wires and the CNOT symbol.
//!
//! GPUI snaps every painted quad's edges to device pixels, rounding halves
//! toward zero, and snaps border widths with the same rounding (at least one
//! device pixel). Drawing wires and CNOT parts with edges that are already
//! whole device pixels, computed by the one rule below, makes GPUI's own
//! snapping a no-op, so a CNOT always sits exactly on its wire and its strokes
//! match the gate boxes' borders.

/// GPUI's `round_half_toward_zero`.
fn round_half_toward_zero(value: f32) -> f32 {
    (value.abs() - 0.5).ceil().copysign(value)
}

/// Absorb float noise from summing layout offsets in different orders, so a
/// value meant to be a half pixel rounds the same way everywhere.
fn quantize(device: f32) -> f32 {
    (device * 1024.0).round() / 1024.0
}

/// Device-pixel width of a stroke `logical` px wide, as GPUI's `snap_stroke`.
pub fn stroke_dp(logical: f32, scale: f32) -> f32 {
    if logical <= 0.0 {
        0.0
    } else {
        round_half_toward_zero(logical * scale).max(1.0)
    }
}

/// Device-pixel position of an element edge at `logical` px, rounded as GPUI
/// rounds a quad's edges.
pub fn edge(logical: f32, scale: f32) -> f32 {
    round_half_toward_zero(quantize(logical * scale))
}

/// Device-pixel span `[start, end)` of a line `thickness` logical px wide,
/// centred on `center` (logical px, window coordinates).
pub fn line_span(center: f32, thickness: f32, scale: f32) -> (f32, f32) {
    let width = stroke_dp(thickness, scale);
    let start = round_half_toward_zero(quantize(center * scale - width / 2.0));
    (start, start + width)
}

/// Device-pixel span of an extent `size` logical px long, centred within
/// `span`. Its length has the span's parity so both share the same centre.
pub fn centred_extent(span: (f32, f32), size: f32, scale: f32) -> (f32, f32) {
    let width = span.1 - span.0;
    let mut length = round_half_toward_zero(size * scale).max(1.0);
    if (length - width) % 2.0 != 0.0 {
        length += 1.0;
    }
    let twice_center = span.0 + span.1;
    ((twice_center - length) / 2.0, (twice_center + length) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_gpui_rounding() {
        assert_eq!(stroke_dp(1.5, 1.0), 1.0);
        assert_eq!(stroke_dp(1.5, 2.0), 3.0);
        assert_eq!(stroke_dp(2.5, 1.0), 2.0);
        assert_eq!(stroke_dp(0.2, 1.0), 1.0);
        // Halves round toward zero: [19.25, 20.75] at scale 1 is a 1 px stroke at 19.
        assert_eq!(line_span(20.0, 1.5, 1.0), (19.0, 20.0));
        assert_eq!(line_span(20.0, 1.0, 1.0), (19.0, 20.0));
        assert_eq!(line_span(22.5, 2.0, 1.0), (21.0, 23.0));
        assert_eq!(line_span(20.0, 1.5, 2.0), (38.0, 41.0));
        // Float noise around a tie does not change the result.
        assert_eq!(line_span(22.5 + 1e-5, 2.0, 1.0), line_span(22.5 - 1e-5, 2.0, 1.0));
        assert_eq!(edge(15.25, 2.0), 30.0);
        assert_eq!(edge(15.75, 2.0), 31.0);
        assert_eq!(edge(10.5, 1.0), 10.0);
        assert_eq!(edge(-10.5, 1.0), -10.0);
    }

    #[test]
    fn centred_extents_share_the_span_centre() {
        for span in [(19.0, 20.0), (38.0, 41.0), (21.0, 23.0)] {
            for size in [4.0, 9.6, 24.0, 25.5] {
                let (a, b) = centred_extent(span, size, 1.0);
                assert_eq!(a + b, span.0 + span.1);
                assert_eq!(a, a.round());
                assert!(b - a >= size.round() - 1.0);
            }
        }
    }
}
