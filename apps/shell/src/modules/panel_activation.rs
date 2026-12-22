//! Hover activation and delayed dismissal for independent floating panels.
//!
//! The shell supplies screen-space pointer coordinates and current trigger
//! and panel bounds from its existing input loop. This pure state machine
//! keeps the transition logic testable without creating windows or timers.

use std::time::{Duration, Instant};

/// A screen-space rectangle in shell coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PanelRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl PanelRect {
    #[must_use]
    pub fn contains(self, point: (f32, f32)) -> bool {
        let (x, y) = point;
        self.width > 0.0 && self.height > 0.0
            && x >= self.x && y >= self.y
            && x < self.x + self.width && y < self.y + self.height
    }
}

/// Converts the shell's shared geometry rectangle into the panel state
/// machine's screen-space representation without changing its bounds.
impl From<norbanner_core::geom::Rect> for PanelRect {
    fn from(rect: norbanner_core::geom::Rect) -> Self {
        Self {
            x: rect.x,
            y: rect.y,
            width: rect.w,
            height: rect.h,
        }
    }
}

/// Independent visibility state for one floating panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PanelActivation {
    visible: bool,
    hide_at: Option<Instant>,
    hover_since: Option<Instant>,
}

impl PanelActivation {
    #[must_use]
    pub fn visible(self) -> bool { self.visible }

    /// Opens only after a deliberate dwell on the invisible edge zone.
    /// Once visible, the panel itself keeps it open. Leaving both starts a
    /// delayed dismissal; returning cancels that deadline.
    pub fn update(
        &mut self,
        pointer: (f32, f32),
        trigger: impl Into<PanelRect>,
        panel: impl Into<PanelRect>,
        now: Instant,
        open_delay: Duration,
        hide_delay: Duration,
    ) -> bool {
        let trigger = trigger.into();
        let panel = panel.into();

        if self.visible && panel.contains(pointer) {
            self.hover_since = None;
            self.hide_at = None;
            return false;
        }

        if trigger.contains(pointer) {
            self.hide_at = None;
            if self.visible {
                self.hover_since = None;
                return false;
            }
            let since = *self.hover_since.get_or_insert(now);
            if now.duration_since(since) >= open_delay {
                self.hover_since = None;
                return self.set_visible(true);
            }
            return false;
        }

        self.hover_since = None;
        if !self.visible {
            self.hide_at = None;
            return false;
        }

        let deadline = *self.hide_at.get_or_insert(now + hide_delay);
        if now >= deadline {
            self.hide_at = None;
            self.set_visible(false)
        } else {
            false
        }
    }
    pub fn close(&mut self) -> bool {
        self.hide_at = None;
        self.hover_since = None;
        self.set_visible(false)
    }

    pub fn open(&mut self) -> bool {
        self.hide_at = None;
        self.hover_since = None;
        self.set_visible(true)
    }

    fn set_visible(&mut self, visible: bool) -> bool {
        if self.visible == visible { return false; }
        self.visible = visible;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn regions() -> (PanelRect, PanelRect) {
        (
            PanelRect { x: 900.0, y: 900.0, width: 100.0, height: 100.0 },
            PanelRect { x: 700.0, y: 700.0, width: 300.0, height: 200.0 },
        )
    }

    #[test]
    fn core_rect_conversion_preserves_panel_bounds() {
        let source = norbanner_core::geom::Rect::new(12.0, 34.0, 56.0, 78.0);
        let converted = PanelRect::from(source);

        assert_eq!(
            converted,
            PanelRect {
                x: 12.0,
                y: 34.0,
                width: 56.0,
                height: 78.0,
            }
        );
        assert!(converted.contains((12.0, 34.0)));
        assert!(!converted.contains((68.0, 112.0)));
    }

    #[test]
    fn trigger_opens_and_panel_keeps_open() {
        let now = Instant::now();
        let (trigger, panel) = regions();
        let mut state = PanelActivation::default();
        assert!(state.update((950.0, 950.0), trigger, panel, now, Duration::ZERO, Duration::from_millis(400)));
        assert!(state.visible());
        assert!(!state.update((750.0, 750.0), trigger, panel, now, Duration::ZERO, Duration::from_millis(400)));
        assert!(state.visible());
    }

    #[test]
    fn moving_between_trigger_and_panel_does_not_dismiss() {
        let now = Instant::now();
        let (trigger, panel) = regions();
        let mut state = PanelActivation::default();
        state.open();
        assert!(!state.update((950.0, 950.0), trigger, panel, now, Duration::from_millis(400)));
        assert!(!state.update((750.0, 750.0), trigger, panel, now + Duration::from_millis(50), Duration::from_millis(400)));
        assert!(state.visible());
    }

    #[test]
    fn dismissal_waits_and_reentry_cancels_it() {
        let now = Instant::now();
        let (trigger, panel) = regions();
        let mut state = PanelActivation::default();
        state.open();
        let delay = Duration::from_millis(400);
        assert!(!state.update((100.0, 100.0), trigger, panel, now, delay));
        assert!(!state.update((950.0, 950.0), trigger, panel, now + Duration::from_millis(300), delay));
        assert!(state.visible());
        assert!(!state.update((100.0, 100.0), trigger, panel, now + Duration::from_millis(350), delay));
        assert!(state.update((100.0, 100.0), trigger, panel, now + Duration::from_millis(751), delay));
        assert!(!state.visible());
    }

    #[test]
    fn close_is_idempotent_and_clears_deadline() {
        let mut state = PanelActivation::default();
        assert!(state.open());
        assert!(state.close());
        assert!(!state.close());
        assert!(!state.visible());
    }

    #[test]
    fn empty_rectangles_never_activate() {
        assert!(!PanelRect::default().contains((0.0, 0.0)));
    }
}
