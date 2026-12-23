use crate::platform::time::{Duration, Instant};
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Style, Window, px, size,
};

/// Standard animation durations aligned with `DESIGN.md`.
pub const DURATION_MICRO: Duration = Duration::from_millis(140);
pub const DURATION_PANEL: Duration = Duration::from_millis(220);
pub const DURATION_PROGRESS: Duration = Duration::from_millis(300);
/// The answer to a mistake: a shake, and red that lasts a little longer.
pub const SHAKE: Duration = Duration::from_millis(380);
pub const FLASH: Duration = Duration::from_millis(900);

/// How far to one side a shaken thing is, `-1.0..=1.0`, dying away until `t`
/// is 1.
pub fn shake(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    (t * std::f32::consts::TAU * 3.0).sin() * (1.0 - t)
}

/// Easing curves for smooth, purposeful UI motion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Easing {
    /// Fast start, gentle deceleration: `1 - (1 - t)^3`.
    #[default]
    EaseOutCubic,
    /// Smooth acceleration and deceleration.
    EaseInOutCubic,
    /// Snappier ease-out for panels and drawers: `1 - (1 - t)^4`.
    EaseOutQuart,
}

impl Easing {
    /// Evaluates the easing curve for normalized progress `t`, clamping `t` to `[0.0, 1.0]`.
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::EaseOutCubic => {
                let inv = 1.0 - t;
                1.0 - inv * inv * inv
            }
            Easing::EaseInOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    let inv = -2.0 * t + 2.0;
                    1.0 - (inv * inv * inv) / 2.0
                }
            }
            Easing::EaseOutQuart => {
                let inv = 1.0 - t;
                1.0 - inv * inv * inv * inv
            }
        }
    }
}

/// A frame-timed animated scalar that drives GPUI redraws only while transitioning,
/// guaranteeing 0% idle CPU once settled.
#[derive(Debug, Clone)]
pub struct AnimatedValue {
    pub current: f32,
    pub start: f32,
    pub target: f32,
    pub started_at: Option<Instant>,
    pub duration: Duration,
    pub easing: Easing,
}

impl AnimatedValue {
    const EPSILON: f32 = 1e-4;

    /// Creates a settled `AnimatedValue` at `initial`.
    pub fn new(initial: f32, duration: Duration, easing: Easing) -> Self {
        Self {
            current: initial,
            start: initial,
            target: initial,
            started_at: None,
            duration,
            easing,
        }
    }

    /// Convenience constructor for panel/drawer width transitions (`220ms`, `EaseOutCubic`).
    pub fn for_panel(initial: f32) -> Self {
        Self::new(initial, DURATION_PANEL, Easing::EaseOutCubic)
    }

    /// Convenience constructor for micro-interactions (`140ms`, `EaseOutCubic`).
    pub fn for_micro(initial: f32) -> Self {
        Self::new(initial, DURATION_MICRO, Easing::EaseOutCubic)
    }

    /// Convenience constructor for progress bars (`300ms`, `EaseOutQuart`).
    pub fn for_progress(initial: f32) -> Self {
        Self::new(initial, DURATION_PROGRESS, Easing::EaseOutQuart)
    }

    /// Returns the most recently sampled value.
    pub fn current(&self) -> f32 {
        self.current
    }

    /// Returns the destination target value.
    pub fn target(&self) -> f32 {
        self.target
    }

    /// Returns `true` while an animation is actively in flight.
    pub fn is_animating(&self) -> bool {
        self.started_at.is_some()
    }

    /// Immediately jumps to `value` and stops any active animation.
    pub fn snap(&mut self, value: f32) {
        self.current = value;
        self.start = value;
        self.target = value;
        self.started_at = None;
    }

    /// Starts a smooth transition from the current value to `target`.
    pub fn set_target(&mut self, target: f32) {
        self.set_target_at(target, Instant::now());
    }

    /// Starts a smooth transition at an explicit timestamp (useful for deterministic tests).
    pub fn set_target_at(&mut self, target: f32, now: Instant) {
        // If we are already targeting this exact value, keep the current trajectory.
        if (self.target - target).abs() <= Self::EPSILON && self.is_animating() {
            return;
        }

        // If already settled at the target, do nothing.
        if (self.current - target).abs() <= Self::EPSILON && !self.is_animating() {
            self.snap(target);
            return;
        }

        // Advance `current` to `now` first if re-targeting mid-flight so there is no jump.
        if self.started_at.is_some() {
            let _ = self.sample_at(now);
        }

        if self.duration.is_zero() || (self.current - target).abs() <= Self::EPSILON {
            self.snap(target);
            return;
        }

        self.start = self.current;
        self.target = target;
        self.started_at = Some(now);
    }

    /// Computes the interpolated value at `Instant::now()`.
    /// If still animating, requests the next GPUI animation frame so rendering runs
    /// smoothly at display refresh rate and stops immediately once settled.
    pub fn sample(&mut self, window: &mut Window) -> f32 {
        let value = self.sample_at(Instant::now());
        if self.is_animating() {
            window.request_animation_frame();
        }
        value
    }

    /// Pure time-based interpolation step without touching a GPUI `Window`.
    pub fn sample_at(&mut self, now: Instant) -> f32 {
        let Some(started_at) = self.started_at else {
            return self.current;
        };

        if self.duration.is_zero() {
            self.current = self.target;
            self.start = self.target;
            self.started_at = None;
            return self.current;
        }

        let elapsed = now.saturating_duration_since(started_at);
        let raw_t = (elapsed.as_secs_f32() / self.duration.as_secs_f32()).clamp(0.0, 1.0);

        if raw_t >= 1.0 {
            self.current = self.target;
            self.start = self.target;
            self.started_at = None;
            return self.current;
        }

        let eased = self.easing.apply(raw_t);
        self.current = self.start + (self.target - self.start) * eased;
        self.current
    }
}

type OnPlaced = Box<dyn FnOnce(Bounds<Pixels>, &mut Window, &mut App)>;

/// Shows the upper part of its content, and takes only as much room, while it
/// opens or closes.
pub struct Unfold {
    content: AnyElement,
    width: Pixels,
    open: f32,
    on_placed: Option<OnPlaced>,
}

impl Unfold {
    /// `open` goes from 0, nothing, to 1, all of it.
    pub fn new(content: impl IntoElement, width: Pixels, open: f32) -> Self {
        Self { content: content.into_any_element(), width, open, on_placed: None }
    }

    /// Told where on the window the part shown is.
    pub fn on_placed(mut self, f: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.on_placed = Some(Box::new(f));
        self
    }
}

impl Element for Unfold {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let room = size(AvailableSpace::Definite(self.width), AvailableSpace::MinContent);
        let full = self.content.layout_as_root(room, window, cx);
        let mut style = Style { flex_shrink: 0.0, ..Style::default() };
        style.size = size(self.width.into(), px(f32::from(full.height) * self.open).into());
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.content.prepaint_at(bounds.origin, window, cx);
        });
        if let Some(on_placed) = self.on_placed.take() {
            on_placed(bounds, window, cx);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| self.content.paint(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_curves_boundaries_and_clamping() {
        for easing in [
            Easing::EaseOutCubic,
            Easing::EaseInOutCubic,
            Easing::EaseOutQuart,
        ] {
            assert_eq!(easing.apply(-1.0), 0.0);
            assert_eq!(easing.apply(0.0), 0.0);
            assert_eq!(easing.apply(1.0), 1.0);
            assert_eq!(easing.apply(2.5), 1.0);

            // Curves must be monotonically increasing on [0, 1].
            let mut prev = 0.0;
            for step in 1..=20 {
                let t = step as f32 / 20.0;
                let v = easing.apply(t);
                assert!(v >= prev, "{easing:?} was not monotonic at t={t}");
                prev = v;
            }
        }

        // Exact midpoint expectations
        assert!((Easing::EaseOutCubic.apply(0.5) - 0.875).abs() < 1e-6);
        assert!((Easing::EaseInOutCubic.apply(0.5) - 0.5).abs() < 1e-6);
        assert!((Easing::EaseOutQuart.apply(0.5) - 0.9375).abs() < 1e-6);
    }

    #[test]
    fn a_shake_goes_both_ways_and_ends_where_it_began() {
        let at: Vec<f32> = (0..=40).map(|i| shake(i as f32 / 40.0)).collect();
        assert_eq!((at[0], at[40]), (0.0, 0.0));
        assert!(at.iter().any(|x| *x > 0.7) && at.iter().any(|x| *x < -0.6));
    }

    #[test]
    fn animated_value_interpolates_and_settles() {
        let t0 = Instant::now();
        let mut anim = AnimatedValue::new(0.0, Duration::from_millis(200), Easing::EaseOutCubic);
        assert!(!anim.is_animating());
        assert_eq!(anim.sample_at(t0), 0.0);

        anim.set_target_at(360.0, t0);
        assert!(anim.is_animating());

        // Midpoint (t = 0.5): EaseOutCubic(0.5) = 0.875 -> 360 * 0.875 = 315.0
        let mid = anim.sample_at(t0 + Duration::from_millis(100));
        assert!((mid - 315.0).abs() < 0.01, "expected ~315.0, got {mid}");
        assert!(anim.is_animating());

        // Past duration: clamped and settled
        let end = anim.sample_at(t0 + Duration::from_millis(250));
        assert_eq!(end, 360.0);
        assert!(!anim.is_animating());
        assert!(anim.started_at.is_none());
    }

    #[test]
    fn animated_value_retargeting_mid_flight_is_continuous() {
        let t0 = Instant::now();
        let mut anim = AnimatedValue::new(0.0, Duration::from_millis(200), Easing::EaseOutCubic);
        anim.set_target_at(100.0, t0);

        // Retarget back to 0.0 halfway through (at t = 100ms, value is 87.5)
        let t_mid = t0 + Duration::from_millis(100);
        anim.set_target_at(0.0, t_mid);
        assert!(anim.is_animating());
        assert!((anim.start - 87.5).abs() < 0.01);

        // Immediately at t_mid, value should still be 87.5 (no sudden jump)
        let immediate = anim.sample_at(t_mid);
        assert!((immediate - 87.5).abs() < 0.01);

        // After 200ms from t_mid, settled at 0.0
        let settled = anim.sample_at(t_mid + Duration::from_millis(200));
        assert_eq!(settled, 0.0);
        assert!(!anim.is_animating());
    }

    #[test]
    fn zero_duration_and_same_target_settle_immediately() {
        let t0 = Instant::now();
        let mut anim = AnimatedValue::new(10.0, Duration::ZERO, Easing::EaseOutCubic);
        anim.set_target_at(50.0, t0);
        assert!(!anim.is_animating());
        assert_eq!(anim.current(), 50.0);

        let mut anim2 = AnimatedValue::for_panel(360.0);
        anim2.set_target_at(360.0, t0);
        assert!(!anim2.is_animating());
        assert_eq!(anim2.current(), 360.0);
    }
}
