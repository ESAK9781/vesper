//! Tonight's two pages, the verse of the day above the schedule. A small
//! scroll glides all the way from one to the other.
//!
//! One gesture makes one move. That is simple for a finger, but a trackpad
//! goes on sending events for a second after it is let go, and browsers do not
//! say where one gesture ends and the next begins.

use crate::platform::time::{Duration, Instant};
use crate::ui::animation::{AnimatedValue, Easing};
use gpui::{Pixels, ScrollHandle, TouchPhase, point, px};

/// How long moving from one page to the other takes.
pub const GLIDE: Duration = Duration::from_millis(450);
/// Without events for this long, the next one belongs to a new gesture.
const PAUSE: Duration = Duration::from_millis(150);
/// How far to scroll before the page turns. A resting finger moves less.
const NUDGE: f32 = 4.0;
/// How far a scroll must go the other way to count as a change of mind.
const REVERSAL: f32 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Verse,
    Schedule,
}

/// One scroll event. As in GPUI, moving down the page is negative.
#[derive(Debug, Clone, Copy)]
pub struct Scroll {
    pub dx: f32,
    pub dy: f32,
    pub phase: TouchPhase,
    /// A notch of a mouse wheel, which is meant as it is.
    pub notch: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Scrolls the schedule as usual.
    Pass,
    /// Goes no further.
    Hold,
    /// Moves to the other page, and goes no further.
    Turn,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Gesture {
    /// May still turn the page. Holds how far it has come.
    #[default]
    Open,
    /// Scrolls the schedule until it ends, even on reaching the top.
    Scrolling,
    /// Has turned the page. The rest of it does nothing.
    Spent { down: bool, at: Instant, back: f32, slowest: f32 },
}

#[derive(Debug, Default)]
pub struct Pager {
    page: Page,
    gesture: Gesture,
    travel: f32,
    last: Option<Instant>,
    /// The device says when a gesture starts.
    phased: bool,
}

impl Pager {
    pub fn page(&self) -> Page {
        self.page
    }

    /// Whether what is left of the gesture must not scroll anything.
    pub fn is_spent(&self) -> bool {
        matches!(self.gesture, Gesture::Spent { .. })
    }

    pub fn turn_to(&mut self, page: Page, now: Instant) {
        self.page = page;
        let down = page == Page::Schedule;
        self.gesture = Gesture::Spent { down, at: now, back: 0.0, slowest: f32::MAX };
    }

    /// `at_top` tells whether the schedule is scrolled to its beginning.
    pub fn on_scroll(&mut self, scroll: Scroll, at_top: bool, now: Instant) -> Answer {
        let silent = self.last.is_none_or(|last| now.saturating_duration_since(last) >= PAUSE);
        self.last = Some(now);
        let started = scroll.phase == TouchPhase::Started;
        if silent || started {
            self.phased = started;
        }
        if silent || started || self.begins_anew(scroll, now) {
            self.travel = 0.0;
            self.gesture = if self.page == Page::Schedule && !at_top {
                Gesture::Scrolling
            } else {
                Gesture::Open
            };
        }

        match self.gesture {
            Gesture::Spent { .. } => return Answer::Hold,
            Gesture::Scrolling => return Answer::Pass,
            Gesture::Open => {}
        }
        if scroll.dy.abs() > scroll.dx.abs() {
            self.travel += scroll.dy;
        }
        let far = if scroll.notch { f32::EPSILON } else { NUDGE };
        match self.page {
            Page::Verse if self.travel <= -far => {
                self.turn_to(Page::Schedule, now);
                Answer::Turn
            }
            Page::Verse => {
                self.travel = self.travel.min(0.0);
                Answer::Hold
            }
            Page::Schedule if self.travel >= far => {
                self.turn_to(Page::Verse, now);
                Answer::Turn
            }
            Page::Schedule => {
                if self.travel <= -far {
                    self.gesture = Gesture::Scrolling;
                }
                Answer::Pass
            }
        }
    }

    /// Recognises a new gesture by its movement, where the device does not
    /// announce it: it goes the other way, or picks up speed again after the
    /// momentum of the last one had been dying away.
    fn begins_anew(&mut self, scroll: Scroll, now: Instant) -> bool {
        let Gesture::Spent { down, at, back, slowest } = &mut self.gesture else {
            return false;
        };
        if self.phased || scroll.dy == 0.0 {
            return false;
        }
        let speed = scroll.dy.abs();
        if (scroll.dy < 0.0) != *down {
            *back += speed;
            return scroll.notch || *back >= REVERSAL;
        }
        *back = 0.0;
        if now.saturating_duration_since(*at) < GLIDE {
            return false;
        }
        let faster = speed > *slowest * 2.5 + 8.0;
        *slowest = slowest.min(speed);
        scroll.notch || faster
    }
}

/// The pager with what it takes to draw it.
pub struct Tonight {
    pub pager: Pager,
    /// From 0, the verse, to 1, the schedule.
    pub glide: AnimatedValue,
    pub schedule: ScrollHandle,
}

impl Default for Tonight {
    fn default() -> Self {
        Self {
            pager: Pager::default(),
            glide: AnimatedValue::new(0.0, GLIDE, Easing::EaseOutCubic),
            schedule: ScrollHandle::new(),
        }
    }
}

impl Tonight {
    pub fn at_top(&self) -> bool {
        self.schedule.offset().y >= px(-0.5)
    }

    /// Moves to the pager's page, or is there at once where motion is unwelcome.
    pub fn follow(&mut self, at_once: bool) {
        let target = match self.pager.page() {
            Page::Verse => 0.0,
            Page::Schedule => {
                if self.glide.target() == 0.0 {
                    self.scroll_schedule_to(px(0.0));
                }
                1.0
            }
        };
        if at_once {
            self.glide.snap(target);
        } else {
            self.glide.set_target(target);
        }
    }

    pub fn scroll_schedule_to(&self, y: Pixels) {
        self.schedule.set_offset(point(px(0.0), y.clamp(-self.schedule.max_offset().y, px(0.0))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Hand {
        pager: Pager,
        now: Instant,
        turns: usize,
        passed: f32,
        at_top: bool,
    }

    impl Hand {
        fn new() -> Self {
            Self { pager: Pager::default(), now: Instant::now(), turns: 0, passed: 0.0, at_top: true }
        }

        fn wait(&mut self, ms: u64) {
            self.now += Duration::from_millis(ms);
        }

        fn send(&mut self, dy: f32, phase: TouchPhase, notch: bool) {
            self.wait(8);
            let scroll = Scroll { dx: 0.0, dy, phase, notch };
            match self.pager.on_scroll(scroll, self.at_top, self.now) {
                Answer::Turn => self.turns += 1,
                Answer::Pass => self.passed += dy,
                Answer::Hold => {}
            }
        }

        /// A flick: the finger speeds up, lets go, and the page coasts on for
        /// over a second. Browsers leave out the phases.
        fn flick(&mut self, direction: f32, phases: bool) {
            let (start, end) = if phases {
                (TouchPhase::Started, TouchPhase::Ended)
            } else {
                (TouchPhase::Moved, TouchPhase::Moved)
            };
            self.send(0.0, start, false);
            for speed in [1.0, 3.0, 8.0, 17.0, 30.0, 38.0, 40.0] {
                self.send(direction * speed, TouchPhase::Moved, false);
            }
            self.send(0.0, end, false);
            let mut speed = 40.0;
            while speed > 0.5 {
                self.send(direction * speed, TouchPhase::Moved, false);
                speed *= 0.965;
            }
            self.send(0.0, TouchPhase::Moved, false);
        }
    }

    #[test]
    fn a_flick_moves_one_page_and_its_momentum_nothing() {
        for phases in [true, false] {
            let mut hand = Hand::new();
            hand.flick(-1.0, phases);
            assert_eq!((hand.pager.page(), hand.turns), (Page::Schedule, 1));
            assert_eq!(hand.passed, 0.0, "the schedule stays at its top");
            hand.wait(300);
            hand.flick(1.0, phases);
            assert_eq!((hand.pager.page(), hand.turns), (Page::Verse, 2));
            hand.wait(300);
            hand.flick(1.0, phases);
            assert_eq!(hand.turns, 2, "nothing is above the verse");
        }
    }

    #[test]
    fn a_new_gesture_need_not_wait_for_the_momentum_of_the_last() {
        for phases in [true, false] {
            let mut hand = Hand::new();
            let start = if phases { TouchPhase::Started } else { TouchPhase::Moved };
            for speed in [0.0, 5.0, 40.0, 40.0, 30.0] {
                hand.send(-speed, TouchPhase::Moved, false);
            }
            for i in 0..80 {
                hand.send(-30.0 * 0.96_f32.powi(i), TouchPhase::Moved, false);
            }
            // Downwards, this scrolls the schedule.
            hand.send(-6.0, start, false);
            hand.send(-25.0, TouchPhase::Moved, false);
            hand.send(-30.0, TouchPhase::Moved, false);
            assert_eq!(hand.turns, 1);
            assert!(hand.passed <= -30.0, "{}", hand.passed);

            let mut hand = Hand::new();
            hand.send(-20.0, start, false);
            hand.send(-20.0, TouchPhase::Moved, false);
            // Upwards, it goes back.
            hand.send(9.0, start, false);
            hand.send(9.0, TouchPhase::Moved, false);
            assert_eq!((hand.pager.page(), hand.turns), (Page::Verse, 2));
        }
    }

    #[test]
    fn a_trembling_finger_does_not_turn_back() {
        let mut hand = Hand::new();
        hand.send(-10.0, TouchPhase::Moved, false);
        for dy in [-20.0, 1.0, -8.0, 2.0, 1.0, -3.0, 2.0] {
            hand.send(dy, TouchPhase::Moved, false);
        }
        assert_eq!((hand.pager.page(), hand.turns), (Page::Schedule, 1));

        // With a finger on the glass, only lifting it ends the gesture.
        let mut hand = Hand::new();
        hand.send(-9.0, TouchPhase::Started, false);
        hand.send(30.0, TouchPhase::Moved, false);
        hand.send(0.0, TouchPhase::Ended, false);
        assert_eq!((hand.pager.page(), hand.turns), (Page::Schedule, 1));
    }

    #[test]
    fn resting_fingers_do_nothing() {
        let mut hand = Hand::new();
        hand.send(0.0, TouchPhase::Started, false);
        for dy in [-1.0, 1.0, -1.0, -0.5, 1.0] {
            hand.send(dy, TouchPhase::Moved, false);
        }
        assert_eq!(hand.turns, 0);
        // Nor does a sideways swipe.
        let sideways = Scroll { dx: 40.0, dy: -12.0, phase: TouchPhase::Started, notch: false };
        assert_eq!(hand.pager.on_scroll(sideways, true, hand.now), Answer::Hold);
    }

    #[test]
    fn one_notch_of_a_wheel_is_enough() {
        let mut hand = Hand::new();
        hand.send(-2.6, TouchPhase::Moved, true);
        assert_eq!((hand.pager.page(), hand.turns), (Page::Schedule, 1));
        // Turning on scrolls the schedule once it has arrived.
        for _ in 0..20 {
            hand.wait(40);
            hand.send(-26.0, TouchPhase::Moved, true);
        }
        assert_eq!(hand.turns, 1);
        assert!(hand.passed < -100.0);
    }

    #[test]
    fn scrolling_a_long_schedule_to_its_top_stops_there() {
        for phases in [true, false] {
            let mut hand = Hand::new();
            hand.flick(-1.0, phases);
            hand.wait(300);
            hand.at_top = false;
            hand.send(5.0, if phases { TouchPhase::Started } else { TouchPhase::Moved }, false);
            hand.send(30.0, TouchPhase::Moved, false);
            hand.at_top = true;
            for i in 0..60 {
                hand.send(30.0 * 0.95_f32.powi(i), TouchPhase::Moved, false);
            }
            assert_eq!((hand.pager.page(), hand.turns), (Page::Schedule, 1));
            hand.wait(300);
            hand.flick(1.0, phases);
            assert_eq!((hand.pager.page(), hand.turns), (Page::Verse, 2));
        }
    }
}
