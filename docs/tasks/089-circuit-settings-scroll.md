# Task 089 — Circuit Settings tab scrolls in short windows

Issue: #89

## Goal and context

The Circuit Settings tab wrapper in `src/views/root_view.rs` had no height bound. In a window shorter than the settings, the content was clipped and the view's own scrollbar never received overflow. The Gate Settings tab already uses `flex_1().min_h_0()`. Found in the web spike (#86); the layout is shared with desktop.

## Scope

- Bound the wrapper with `flex_1().min_h_0()`. No other change.

## Acceptance criteria

- [ ] In a short window the Circuit Settings tab scrolls to its last control (Column gap) and shows a scrollbar.
- [ ] In a tall window the tab looks the same as before.
- [ ] `cargo test --release --locked` passes (281 tests).

## Verification

- Run the app, make the window short, open the Circuit Settings tab and scroll. Checked in the browser build by the spike worker; desktop to be checked by the user.

## Follow-up (found while checking in the desktop app)

- The first fix still clipped the bottom by a fixed amount: the main panel group was
  as tall as the window while sitting below the titlebar. It is now wrapped in a
  `flex_1`/`min_h_0` container.
- Circuit Settings now scrolls like Gate Settings (a scrolling wrapper, content at its
  natural height) instead of using the scrollbar widget, and has more bottom padding.
- The window has a minimum size (720x520) so the resizable panels cannot be squeezed
  below their own minimum heights, which clipped their content.
