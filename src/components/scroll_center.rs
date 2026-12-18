use std::{cell::Cell, rc::Rc};
use crate::components::MeasuredElement;
use gpui_kit::*;
use gpui_kit::component::scroll::{ScrollableElement, ScrollbarAxis};

/// Scrolls its child when larger than the available space. A smaller child is
/// centred in each axis by the margin from `centre_margin`, which is zero once the
/// child no longer fits, so the child is then anchored top-left and scrolls with no
/// jump at the transition.
///
/// The margin is computed during prepaint from this frame's layout (the viewport and
/// the child's own size), so a change of content size (a zoom, a new column) and its
/// recentring land in the same frame. It is applied as an element offset, so it does
/// not change the scrollable extent, and it is whole logical pixels.
///
/// Wrap in a `flex_1().min_h(px(0.0))` container to fill remaining space in a
/// flex column without any explicit height calculations:
///
/// ```rust
/// div().flex_1().min_h(px(0.0))
///     .child(ScrollCenter::new(handle, content).padding_xy(px(16.0), px(28.0)))
/// ```
///
/// # Layout
/// ```
/// [outer div]          flex_1, relative, flex_col, on_scroll
///   [viewport probe]   records the scroll area's bounds before its children prepaint
///     [scroll area]    flex_1, min_h(0), overflow_scroll, track_scroll, flex row, items_start
///       [centred]      offsets the wrapper by the centring margin
///         [wrapper]    flex_none (its max-content size, never squeezed), padding
///           [child]
///   [scrollbar]        absolute overlay
/// ```
#[derive(IntoElement)]
pub struct ScrollCenter {
    scroll_handle: ScrollHandle,
    child: AnyElement,
    padding: Size<Pixels>,
    /// Receives the layout of every frame, e.g. for zooming about a point.
    report: Option<Rc<Cell<Option<CentreLayout>>>>,
    /// Called first for every scroll event over the area; return true to consume it.
    scroll_hook: Option<Rc<dyn Fn(&ScrollEvent, &mut Window, &mut App) -> bool>>,
}

/// How a frame placed the child: the scroll viewport's size, the child's size
/// (without padding) and the centring margin applied before the padding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CentreLayout {
    pub viewport: Size<Pixels>,
    pub content: Size<Pixels>,
    pub margin: Point<Pixels>,
}

impl ScrollCenter {
    pub fn new(scroll_handle: ScrollHandle, child: impl IntoElement) -> Self {
        Self {
            scroll_handle,
            child: child.into_any_element(),
            padding: size(px(0.0), px(0.0)),
            report: None,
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

    /// Store each frame's `CentreLayout` in `report`.
    pub fn report_layout(mut self, report: Rc<Cell<Option<CentreLayout>>>) -> Self {
        self.report = Some(report);
        self
    }
}

/// Margin that centres padded `content` in `viewport`, per axis, on whole logical
/// pixels (so everything inside stays on the device-pixel grid). Zero in an axis where
/// the content does not fit, which makes the transition to scrolling continuous.
pub(crate) fn centre_margin(viewport: Size<Pixels>, content: Size<Pixels>, padding: Size<Pixels>) -> Point<Pixels> {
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
        let scroll_handle = self.scroll_handle.clone();
        let line_height = window.line_height();
        let scroll_hook = self.scroll_hook.clone();
        // Written by the probe before the scroll area prepaints its children, so the
        // centred wrapper reads this frame's viewport.
        let viewport = Rc::new(Cell::new(None));
        let probe_viewport = viewport.clone();

        // Top-left anchored. flex_none keeps the wrapper at its max-content size, so it
        // overflows (rather than compresses) in a small viewport and scrolls; items_start
        // stops the cross axis stretching it, so the scroll extent is exactly the padded
        // content in both axes.
        let wrapper = div()
            .flex()
            .flex_none()
            .px(self.padding.width).py(self.padding.height)
            .child(self.child);
        let centred = Centred { child: wrapper.into_any_element(), viewport, padding: self.padding, report: self.report };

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
                MeasuredElement::new(
                    div()
                        .id("scroll-center-area")
                        .flex_1()
                        .min_h(px(0.0))
                        .overflow_scroll()
                        .track_scroll(&self.scroll_handle)
                        .flex()
                        .items_start()
                        .child(centred),
                ).on_bounds(move |bounds| probe_viewport.set(Some(bounds.size))),
            )
            .scrollbar(&self.scroll_handle, ScrollbarAxis::Both)
    }
}

/// Offsets its child by the centring margin for this frame's viewport and the
/// child's laid-out size. Layout is the child's own.
struct Centred {
    child: AnyElement,
    viewport: Rc<Cell<Option<Size<Pixels>>>>,
    padding: Size<Pixels>,
    report: Option<Rc<Cell<Option<CentreLayout>>>>,
}

impl Element for Centred {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> { None }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> { None }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let content = size(
            (bounds.size.width - self.padding.width * 2.0).max(px(0.0)),
            (bounds.size.height - self.padding.height * 2.0).max(px(0.0)),
        );
        let (margin, viewport) = match self.viewport.get() {
            Some(viewport) => (centre_margin(viewport, content, self.padding), viewport),
            None => (point(px(0.0), px(0.0)), bounds.size),
        };
        if let Some(report) = &self.report {
            report.set(Some(CentreLayout { viewport, content, margin }));
        }
        window.with_element_offset(margin, |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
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
