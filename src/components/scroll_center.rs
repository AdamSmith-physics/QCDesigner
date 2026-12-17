use std::rc::Rc;
use gpui_kit::*;
use gpui_kit::component::scroll::{ScrollableElement, ScrollbarAxis};

/// Scrolls its child when larger than the available space. A smaller child is
/// anchored top-left (not centred), so adding content never shifts what is already
/// there. The name is historical.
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
    padding: Pixels,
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
            padding: px(0.0),
            min_content_width: None,
            scroll_hook: None,
        }
    }

    /// Intercept scroll events (e.g. modifier-scroll zoom); return true to consume one.
    pub fn on_scroll_hook(mut self, hook: impl Fn(&ScrollEvent, &mut Window, &mut App) -> bool + 'static) -> Self {
        self.scroll_hook = Some(Rc::new(hook));
        self
    }

    pub fn p(mut self, padding: Pixels) -> Self {
        self.padding = padding;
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
                        let wrapper = div().p(self.padding);
                        let wrapper = if let Some(w) = self.min_content_width {
                            wrapper
                                .flex()
                                .min_w(w + self.padding * 2.)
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