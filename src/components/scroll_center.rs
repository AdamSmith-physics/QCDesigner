use std::rc::Rc;
use gpui_kit::*;
use gpui_kit::component::scroll::{ScrollableElement, ScrollbarAxis};

/// Scrolls its child when larger than the available space. A smaller child is
/// centred in each axis by `margin` (see `centre_margin`), which is zero once the
/// child no longer fits, so the child is then anchored top-left and scrolls with no
/// jump at the transition.
///
/// Wrap in a `flex_1().min_h(px(0.0))` container to fill remaining space in a
/// flex column without any explicit height calculations:
///
/// ```rust
/// div().flex_1().min_h(px(0.0))
///     .child(ScrollCenter::new(handle, content).p(px(10.0)))
/// ```
///
/// # Layout
/// ```
/// [outer div]          flex_1, relative, flex_col, on_scroll
///   [scroll area]      flex_1, min_h(0), overflow_scroll, track_scroll, flex_col
///     [content wrapper]  my_auto + mx_auto + padding
///       [child]
///   [scrollbar]        absolute overlay
/// ```
///
#[derive(IntoElement)]
pub struct ScrollCenter {
    scroll_handle: ScrollHandle,
    child: AnyElement,
    padding: Size<Pixels>,
    /// Offset of the content wrapper from the top-left, used to centre small content.
    margin: Point<Pixels>,
    /// When `Some`, the inner content wrapper is given this as its minimum
    /// width with `flex_shrink_0()`.  This prevents the flex cross-axis
    /// `stretch` / shrink behaviour that would otherwise squeeze the wrapper
    /// to the viewport width when the window is narrower than the content,
    /// making horizontal scrolling impossible.
    min_content_width: Option<Pixels>,
    /// Called first for every scroll event over the area; return true to consume it.
    scroll_hook: Option<Rc<dyn Fn(&ScrollEvent, &mut Window, &mut App) -> bool>>,
}

impl ScrollCenter {
    pub fn new(scroll_handle: ScrollHandle, child: impl IntoElement) -> Self {
        Self {
            scroll_handle,
            child: child.into_any_element(),
            padding: size(px(0.0), px(0.0)),
            margin: point(px(0.0), px(0.0)),
            min_content_width: None,
            scroll_hook: None,
        }
    }

    /// Intercept scroll events (e.g. modifier-scroll zoom); return true to consume one.
    pub fn on_scroll_hook(mut self, hook: impl Fn(&ScrollEvent, &mut Window, &mut App) -> bool + 'static) -> Self {
        self.scroll_hook = Some(Rc::new(hook));
        self
    }

    /// Horizontal and vertical padding around the content.
    pub fn padding_xy(mut self, horizontal: Pixels, vertical: Pixels) -> Self {
        self.padding = size(horizontal, vertical);
        self
    }

    /// Where the padded content starts; use `centre_margin` to centre it.
    pub fn margin(mut self, margin: Point<Pixels>) -> Self {
        self.margin = margin;
        self
    }

    /// Set the minimum width of the content wrapper.
    /// Pass `self.content_width` (an `Option<Pixels>`) directly — `None` on
    /// the first frame is handled gracefully (no constraint applied).
    pub fn min_content_width(mut self, width: Option<Pixels>) -> Self {
        self.min_content_width = width;
        self
    }
}

/// Margin that centres padded `content` in `viewport`, per axis, on whole logical
/// pixels (so everything inside stays on the device-pixel grid). Zero in an axis where
/// the content does not fit, which makes the transition to scrolling continuous.
pub fn centre_margin(viewport: Size<Pixels>, content: Size<Pixels>, padding: Size<Pixels>) -> Point<Pixels> {
    let axis = |viewport: Pixels, content: Pixels, padding: Pixels| {
        px(((f32::from(viewport) - f32::from(content) - 2.0 * f32::from(padding)) / 2.0).floor().max(0.0))
    };
    point(
        axis(viewport.width, content.width, padding.width),
        axis(viewport.height, content.height, padding.height),
    )
}

impl RenderOnce for ScrollCenter {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
         // --- First-frame measurement pass ---
         // On the very first frame `min_content_width` is `None` because the
         // content has not been measured yet.  We render the child off-screen
         // (absolute, far outside the viewport) so:
         // • The element IS still in the GPUI render tree, so
         //   MeasuredElement's prepaint fires and captures the correct width.
         // • Nothing is visible to the user, so there is no flash of
         //   incorrectly-sized or un-centred content.
         // The deferred cx.notify() then schedules a second frame which renders
         // the content correctly from the start.
        // if self.min_content_width.is_none() {
        //     println!("Re-rendering");
        //     return div()
        //         .flex_1()
        //         .min_h(px(0.0))
        //         .relative()
        //         .child(
        //             div()
        //                 .absolute()
        //                 .left(px(-99999.))
        //                 .top(px(-99999.))
        //                 .child(self.child),
        //         );
        // }

         // --- Normal rendering (content has been measured) ---
        let scroll_handle = self.scroll_handle.clone();
        let line_height = window.line_height();
        let scroll_hook = self.scroll_hook.clone();

        div()
            .flex_1()
            .min_h(px(0.0))
            .relative()
            .flex()
            .flex_col()
            // Capture scroll events over the full div so gestures over empty
            // padding still scroll. stop_propagation prevents double-handling
            // by the inner overflow_scroll.
            .on_scroll(move |event: &ScrollEvent, window, cx| {
                if scroll_hook.as_ref().is_some_and(|hook| hook(event, window, cx)) {
                    cx.stop_propagation();
                    return;
                }
                let delta = event.delta.pixel_delta(line_height);
                let mut offset = scroll_handle.offset();
                offset.x += delta.x;
                offset.y += delta.y;
                scroll_handle.set_offset(offset);
                cx.stop_propagation();
            })
            .child(
                // flex_1 + min_h(0): fills remaining space and can shrink below
                // content height (default min-height:auto prevents shrinking).
                // overflow_scroll clips to the flex-computed layout bounds, so
                // the scroll viewport is always exactly the available space.
                div()
                    .id("scroll-center-area")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_scroll()
                    .track_scroll(&self.scroll_handle)
                    .flex()
                    .flex_col()
                    .child({
                        // Top-left anchored. min_w(content + padding) + flex_shrink_0
                        // stop the wrapper shrinking below the content width, so it
                        // overflows (rather than compresses) in a narrow viewport and
                        // can scroll horizontally.
                        let wrapper = div()
                            .px(self.padding.width).py(self.padding.height)
                            .ml(self.margin.x).mt(self.margin.y);
                        let wrapper = if let Some(w) = self.min_content_width {
                            wrapper
                                .flex()
                                .min_w(w + self.padding.width * 2.)
                                .flex_shrink_0()
                        } else {
                            wrapper
                        };
                        wrapper.child(self.child)
                    }),
            )
            .scrollbar(&self.scroll_handle, ScrollbarAxis::Both)
    }
}

#[cfg(test)]
mod tests {
    use super::centre_margin;
    use gpui_kit::{Pixels, Size, px, size};

    fn s(w: f32, h: f32) -> Size<Pixels> { size(px(w), px(h)) }

    #[test]
    fn small_content_is_centred_on_whole_pixels() {
        let margin = centre_margin(s(800.0, 600.0), s(301.0, 100.0), s(16.0, 24.0));
        assert_eq!(f32::from(margin.x), 233.0); // (800 - 301 - 32) / 2 = 233.5
        assert_eq!(f32::from(margin.y), 226.0); // (600 - 100 - 48) / 2
    }

    #[test]
    fn content_that_does_not_fit_is_anchored_top_left() {
        let margin = centre_margin(s(400.0, 300.0), s(900.0, 100.0), s(16.0, 24.0));
        assert_eq!(f32::from(margin.x), 0.0);
        assert_eq!(f32::from(margin.y), 76.0); // axes are independent
    }

    #[test]
    fn margin_shrinks_continuously_to_zero_as_content_grows() {
        let mut previous = 384.0; // margin at zero width
        for width in (0..=800).step_by(7) {
            let margin = f32::from(centre_margin(s(800.0, 600.0), s(width as f32, 10.0), s(16.0, 24.0)).x);
            assert!(margin <= previous && previous - margin <= 4.0, "{width}");
            previous = margin;
        }
        assert_eq!(previous, 0.0);
    }
}
