//! Vespers used as a reader would, in a window that is never shown.

use crate::commentary::{ChapterCommentary, CommentarySection};
use crate::models::{AppTab, PassageRef};
use crate::state::OfficePlace;
use crate::ui::BibleApp;
use crate::ui::pager::{GLIDE, Page};
use crate::usage::Area;
use crate::vespers::{Part, Preset, Vespers, verse_of_the_day};
use gpui::{
    Entity, Modifiers, ScrollDelta, ScrollEvent, ScrollSource, TestAppContext, TouchPhase,
    VisualTestContext, point, px, size,
};
use std::time::Duration;

const DESKTOP: (f32, f32) = (1280.0, 820.0);
const PHONE: (f32, f32) = (390.0, 844.0);
/// An iPhone SE without its status bar, plain and with its display zoomed.
const SMALL: [(f32, f32); 2] = [(375.0, 647.0), (320.0, 548.0)];

struct Reader<'a> {
    app: Entity<BibleApp>,
    cx: &'a mut VisualTestContext,
}

impl<'a> Reader<'a> {
    /// Reading Romans 8, with a fresh office of every part but memory.
    fn new(cx: &'a mut TestAppContext, (width, height): (f32, f32)) -> Self {
        let (app, cx) = cx.add_window_view(BibleApp::new);
        cx.simulate_resize(size(px(width), px(height)));
        app.update(cx, |app, cx| {
            app.state.vespers = Vespers::default();
            app.state.vespers.prepare(crate::vespers::today(), &[]);
            app.go_to(PassageRef::chapter("ROM", 8), cx);
        });
        let mut reader = Self { app, cx };
        reader.draw();
        reader
    }

    fn draw(&mut self) {
        self.cx.run_until_parked();
        self.cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.refresh();
        });
        self.cx.run_until_parked();
    }

    /// Lets the pages come to rest.
    fn rest(&mut self) {
        self.draw();
        // The app's own animations read the real clock, GPUI's the test's.
        let time = GLIDE + Duration::from_millis(30);
        std::thread::sleep(time);
        self.cx.executor().advance_clock(time);
        self.draw();
    }

    fn act(&mut self, act: impl FnOnce(&mut BibleApp, &mut gpui::Window, &mut gpui::Context<BibleApp>)) {
        self.app.update_in(self.cx, act);
        self.draw();
    }

    fn see<R>(&mut self, look: impl FnOnce(&BibleApp) -> R) -> R {
        self.app.read_with(self.cx, |app, _| look(app))
    }

    fn vespers(&mut self) {
        self.act(|app, window, cx| app.select_tab(AppTab::Vespers, window, cx));
    }

    fn begin(&mut self) {
        self.act(|app, _, cx| app.begin_office(cx));
    }

    fn advance(&mut self) {
        self.act(|app, _, cx| app.advance_office(cx));
    }

    fn part(&mut self) -> Option<Part> {
        self.see(|app| {
            let place = app.state.office_place?;
            Some(app.state.vespers.today.as_ref()?.steps[place.step].part)
        })
    }

    /// The place in the Bible, and the one kept for the next start.
    fn places(&mut self) -> (PassageRef, PassageRef) {
        self.see(|app| (app.state.current.clone(), app.state.prefs().passage.unwrap()))
    }

    fn scroll(&mut self, dy: f32, touch_phase: TouchPhase, source: ScrollSource) {
        self.cx.simulate_event(ScrollEvent {
            position: point(px(200.0), px(200.0)),
            delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
            modifiers: Modifiers::default(),
            touch_phase,
            source,
        });
    }

    /// A flick on a trackpad with the momentum that follows it.
    fn flick(&mut self, direction: f32) {
        self.scroll(0.0, TouchPhase::Started, ScrollSource::Pointer);
        for speed in [3.0, 12.0, 30.0] {
            self.scroll(direction * speed, TouchPhase::Moved, ScrollSource::Pointer);
        }
        self.scroll(0.0, TouchPhase::Ended, ScrollSource::Pointer);
        for i in 0..40 {
            self.scroll(direction * 30.0 * 0.9_f32.powi(i), TouchPhase::Moved, ScrollSource::Pointer);
        }
    }

    fn page(&mut self) -> Page {
        self.see(|app| app.tonight.pager.page())
    }
}

fn romans() -> PassageRef {
    PassageRef::chapter("ROM", 8)
}

#[gpui::test]
fn a_flick_glides_to_the_schedule_and_back(cx: &mut TestAppContext) {
    for screen in [DESKTOP, PHONE] {
        let mut reader = Reader::new(cx, screen);
        reader.vespers();
        reader.flick(-1.0);
        assert_eq!(reader.page(), Page::Schedule);
        reader.rest();
        assert_eq!(reader.see(|app| app.tonight.glide.current()), 1.0);
        assert!(reader.see(|app| app.tonight.at_top()));
        reader.flick(1.0);
        reader.rest();
        assert_eq!(reader.page(), Page::Verse);
        assert_eq!(reader.see(|app| app.tonight.glide.current()), 0.0);
        assert!(!reader.see(|app| app.tonight.glide.is_animating()));
    }
}

#[gpui::test]
fn a_long_schedule_scrolls_before_it_goes_back(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, (900.0, 330.0));
    reader.vespers();
    reader.flick(-1.0);
    reader.rest();
    reader.flick(-1.0);
    assert!(!reader.see(|app| app.tonight.at_top()));
    reader.flick(1.0);
    reader.flick(1.0);
    assert_eq!(reader.page(), Page::Verse);
}

#[gpui::test]
fn a_finger_and_the_keyboard_turn_the_page_too(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, PHONE);
    reader.vespers();
    reader.scroll(-10.0, TouchPhase::Started, ScrollSource::Touch);
    reader.scroll(-6.0, TouchPhase::Moved, ScrollSource::Touch);
    reader.scroll(0.0, TouchPhase::Ended, ScrollSource::Touch);
    assert_eq!(reader.page(), Page::Schedule);
    reader.rest();

    reader.act(|app, window, cx| app.focus_page(window, cx));
    for (keys, page) in [
        ("up", Page::Verse),
        ("space", Page::Schedule),
        ("shift-space", Page::Verse),
        ("down", Page::Schedule),
    ] {
        reader.cx.simulate_keystrokes(keys);
        reader.rest();
        assert_eq!(reader.page(), page, "after {keys}");
    }
}

#[gpui::test]
fn the_office_leaves_the_read_tab_where_it_was(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, DESKTOP);
    reader.act(|app, _, _| app.scroll_to_verse(20));
    let top = reader.see(|app| app.page.top());
    assert!(top.item_ix > 0);

    reader.vespers();
    reader.begin();
    assert_eq!(reader.part(), Some(Part::OpeningPrayer), "the verse has been read");
    reader.advance();
    assert_eq!(reader.part(), Some(Part::Psalm));
    let (current, kept) = reader.places();
    assert_eq!((current.book_id.as_str(), kept), ("PSA", romans()));

    // Straight to the Read tab, from the middle of the psalm.
    reader.act(|app, window, cx| app.select_tab(AppTab::Read, window, cx));
    assert_eq!(reader.places(), (romans(), romans()));
    assert_eq!(reader.see(|app| app.page.top()), top);

    // And back again, at the same step, until the end.
    reader.vespers();
    reader.begin();
    assert_eq!(reader.part(), Some(Part::Psalm));
    for _ in 0..10 {
        reader.advance();
    }
    assert_eq!(reader.part(), None);
    assert!(reader.see(|app| app.state.vespers.today.as_ref().unwrap().finished));
    assert_eq!(reader.places(), (romans(), romans()));
    reader.begin();
    assert_eq!(reader.part(), None, "nothing is left to begin");
}

#[gpui::test]
fn an_office_is_taken_up_at_the_same_page(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, PHONE);
    reader.act(|app, _, _| {
        app.state.vespers.settings.toggle_prayer("lords-prayer", "lat");
        app.state.vespers.rearrange(crate::vespers::today(), &[]);
    });
    reader.vespers();
    reader.begin();
    assert_eq!(reader.see(|app| app.state.office_place), Some(OfficePlace { step: 1, page: 0 }));
    reader.advance();
    let latin = Some(OfficePlace { step: 1, page: 1 });
    assert_eq!(reader.see(|app| app.state.office_place), latin);
    reader.act(|app, _, cx| app.back_to_tonight(cx));
    reader.begin();
    assert_eq!(reader.see(|app| app.state.office_place), latin);
}

#[gpui::test]
fn the_chapter_of_the_day_opens_within_vespers(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, DESKTOP);
    reader.vespers();
    reader.act(|app, _, cx| app.open_daily_chapter(cx));
    let daily = reader.see(|app| app.daily.as_ref().unwrap().reference.clone());
    assert_eq!(reader.places(), (daily.clone(), romans()));
    assert_eq!(reader.see(|app| app.state.active_tab), AppTab::Vespers);

    // Leafing on stays in Vespers as well.
    reader.act(|app, _, cx| app.turn_chapter(1, cx));
    let (current, kept) = reader.places();
    assert_ne!((&current.book_id, current.chapter), (&daily.book_id, daily.chapter));
    assert_eq!(kept, romans());

    reader.act(|app, _, cx| app.back_to_tonight(cx));
    assert!(!reader.see(|app| app.state.within_vespers()));
    assert_eq!(reader.places(), (romans(), romans()));

    // From the chapter one can go straight on, and still nothing is lost.
    reader.act(|app, _, cx| app.open_daily_chapter(cx));
    reader.begin();
    assert_eq!(reader.part(), Some(Part::OpeningPrayer));
    reader.act(|app, window, cx| app.select_tab(AppTab::Read, window, cx));
    assert_eq!(reader.places(), (romans(), romans()));
}

#[gpui::test]
fn a_passage_asked_for_becomes_the_new_place(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, DESKTOP);
    reader.vespers();
    reader.begin();
    let john = PassageRef::chapter("JHN", 3);
    let wanted = john.clone();
    reader.act(|app, _, cx| app.go_to(wanted, cx));
    assert_eq!(reader.places(), (john.clone(), john));
    assert_eq!(reader.see(|app| app.state.active_tab), AppTab::Read);
    assert_eq!(reader.part(), None);
}

#[gpui::test]
fn commentary_accompanies_the_readings_of_the_office(cx: &mut TestAppContext) {
    for screen in [DESKTOP, PHONE] {
        let mut reader = Reader::new(cx, screen);
        let shown = |app: &BibleApp| app.state.commentary_open;
        reader.vespers();
        reader.begin();
        reader.advance();
        reader.act(|app, _, cx| app.tap_verse(2, false, cx));
        reader.act(|app, _, cx| app.open_commentary_for_selection(cx));
        assert!(reader.see(shown));
        assert!(reader.see(|app| app.chapter_on_screen()));

        // The next chapter does not show what was said about the last one.
        reader.act(|app, _, _| {
            app.state.loaded_commentary = Some(ChapterCommentary {
                source_id: "test".into(),
                source_name: "Test".into(),
                book_id: "PSA".into(),
                chapter: 1,
                sections: Vec::<CommentarySection>::new(),
                attribution: String::new(),
                source_url: None,
            });
        });
        reader.advance();
        assert_eq!(reader.part(), Some(Part::Reading));
        assert!(reader.see(|app| app.state.loaded_commentary.is_none()));
        assert!(reader.see(shown), "still open beside the reading");

        while reader.part() == Some(Part::Reading) {
            reader.advance();
        }
        assert_eq!(reader.part(), Some(Part::Prayer));
        assert!(!reader.see(shown), "a prayer has none");
    }

    // The Read tab's own panel is as it was left.
    let mut reader = Reader::new(cx, DESKTOP);
    reader.act(|app, _, cx| app.toggle_commentary_panel(cx));
    reader.vespers();
    reader.begin();
    assert!(!reader.see(|app| app.state.commentary_open));
    reader.act(|app, window, cx| app.select_tab(AppTab::Read, window, cx));
    assert!(reader.see(|app| app.state.commentary_open));
}

#[gpui::test]
fn pages_come_in_smoothly_and_then_rest(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, DESKTOP);
    let frames = |reader: &mut Reader| {
        reader.cx.run_until_parked();
        reader.cx.update(|window, cx| window.simulate_next_frame(cx))
    };
    reader.vespers();
    reader.rest();
    assert_eq!(frames(&mut reader), 0, "the arrow needs no drawing");
    for step in 0..3 {
        reader.act(|app, _, cx| if step == 0 { app.begin_office(cx) } else { app.advance_office(cx) });
        assert!(frames(&mut reader) > 0, "step {step} moves");
        reader.rest();
        assert_eq!(frames(&mut reader), 0, "step {step} comes to rest");
        assert!(!reader.see(|app| app.office_fill.is_animating()));
    }
}

#[gpui::test]
fn the_verse_card_fits_a_small_phone(cx: &mut TestAppContext) {
    for window in SMALL {
        let mut reader = Reader::new(cx, window);
        reader.act(|app, _, cx| app.tap_verse(2, false, cx));
        reader.rest();
        let actions = ["Note", "Favourite", "Copy", "Memorize", "Commentary"]
            .map(|name| reader.cx.debug_bounds(name).unwrap());
        for pair in actions.windows(2) {
            assert!(pair[0].right() <= pair[1].left(), "{window:?} {pair:?}");
        }
        for action in actions {
            assert!(action.size.width >= px(30.0) && action.size.height >= px(44.0), "{window:?} {action:?}");
        }
    }
}

#[gpui::test]
fn the_verse_card_does_not_cover_what_was_tapped(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, SMALL[0]);
    let offset = |reader: &mut Reader| reader.see(|app| {
        let top = app.page.list.logical_scroll_top();
        (top.item_ix, top.offset_in_item)
    });
    // High on the page there is nothing to move for.
    let start = offset(&mut reader);
    reader.cx.simulate_click(point(px(180.0), px(330.0)), Modifiers::default());
    reader.draw();
    assert!(reader.see(|app| app.state.current.verse.is_some()));
    assert_eq!(offset(&mut reader), start);
    reader.act(|app, window, cx| app.close_verse_menu(window, cx));
    // Between the chapter buttons, where the card is about to be.
    reader.cx.simulate_click(point(px(180.0), px(560.0)), Modifiers::default());
    reader.draw();
    assert!(reader.see(|app| app.state.current.verse.is_some()));
    assert!(offset(&mut reader) > start);
}

#[gpui::test]
fn the_longest_verse_leaves_room_for_the_buttons(cx: &mut TestAppContext) {
    let day = super::vespers_view::calendar_day();
    let longest = (0..1000)
        .map(|i| &verse_of_the_day(day + chrono::Days::new(i)).text)
        .max_by_key(|text| text.len())
        .unwrap();
    // Letters are half as wide again in a test window as in the real fonts,
    // which also leaves out the narrow phones: there only the real pills fit in a row.
    let longest: String = longest.chars().take(longest.chars().count() * 2 / 3).collect();
    for window in [PHONE, (720.0, 480.0), (844.0, 390.0), DESKTOP] {
        let mut reader = Reader::new(cx, window);
        reader.vespers();
        reader.act(|app, _, _| app.daily.as_mut().unwrap().text = longest.clone());
        for kept in [false, true] {
            if kept {
                reader.act(|app, _, cx| {
                    app.state.vespers.today.as_mut().unwrap().finished = true;
                    cx.notify();
                });
            }
            let arrow = reader.cx.debug_bounds("to-schedule").unwrap();
            let foot = reader.cx.debug_bounds("tab-bar").map_or(px(window.1), |bar| bar.top());
            assert!(arrow.bottom() <= foot, "{window:?} {kept} {arrow:?}");
            let pills: &[&'static str] = if kept { &["daily-open"] } else { &["daily-open", "verse-begin"] };
            for pill in pills {
                let pill = reader.cx.debug_bounds(pill).unwrap();
                assert!(pill.bottom() <= arrow.top(), "{window:?} {kept} {pill:?} {arrow:?}");
            }
        }
    }
}

#[gpui::test]
fn a_part_of_a_chapter_is_all_there_is_on_the_page(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, PHONE);
    reader.act(|app, _, _| {
        let vespers = &mut app.state.vespers;
        vespers.settings.apply_preset(Preset::Brief);
        (vespers.plan_position, vespers.plan_verse) = (44, 39);
        vespers.rearrange(crate::vespers::today(), &[]);
    });
    reader.vespers();
    reader.begin();
    assert_eq!(reader.part(), Some(Part::Reading));
    let (current, _) = reader.places();
    assert_eq!((current.book_id.as_str(), current.chapter, current.verse), ("LUK", 1, None));
    // The King James text comes with the app, so the page is there.
    if let Some(range) = reader.see(|app| app.office_portion()) {
        assert_eq!((range.start, range.end), (38, 80));
    }
    reader.advance();
    assert_eq!(reader.see(|app| (app.state.vespers.plan_position, app.state.vespers.plan_verse)), (45, 0));
    assert_eq!(reader.see(|app| app.state.usage.day(crate::vespers::today()).chapters), 1);
    reader.act(|app, window, cx| app.select_tab(AppTab::Read, window, cx));
    assert!(reader.see(|app| app.office_portion().is_none()));
}

#[gpui::test]
fn time_goes_to_the_part_on_screen(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, DESKTOP);
    let spent = |app: &BibleApp| -> Vec<u32> {
        app.state.vespers.today.as_ref().unwrap().steps.iter().map(|s| s.spent).collect()
    };
    reader.vespers();
    reader.act(|app, _, _| app.book_time(Area::Vespers, 25));
    assert_eq!(reader.see(spent)[..2], [25, 0]);
    reader.begin();
    reader.act(|app, _, _| app.book_time(Area::Vespers, 40));
    assert_eq!(reader.see(spent)[..2], [25, 40]);
    // Neither the settings nor another tab counts as prayer.
    reader.act(|app, window, cx| {
        app.open_settings(window, cx);
        app.book_time(Area::Vespers, 60);
        app.select_tab(AppTab::Read, window, cx);
        app.book_time(Area::Read, 300);
    });
    assert_eq!(reader.see(spent)[..2], [25, 40]);
    let day = reader.see(|app| app.state.usage.day(crate::vespers::today()));
    assert_eq!((day.vespers, day.read, day.memorize), (125, 300, 0));
    assert!(reader.see(|app| app.state.day_kept() && app.state.office_left()));

    // What has been spent is still there after a sudden end.
    reader.act(|app, _, _| app.save_activity());
    assert_eq!(Vespers::load().today.unwrap().steps[1].spent, 40);
    assert_eq!(crate::usage::Usage::load().day(crate::vespers::today()), day);

    reader.vespers();
    reader.begin();
    for _ in 0..9 {
        reader.advance();
    }
    assert!(!reader.see(|app| app.state.office_left()));
    assert_eq!(reader.see(|app| app.state.streak().current), 1);
}

#[gpui::test]
fn a_window_in_the_background_counts_nothing(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, DESKTOP);
    reader.cx.deactivate_window();
    std::thread::sleep(Duration::from_millis(1100));
    reader.act(|app, _, _| app.count_time());
    assert_eq!(reader.see(|app| app.state.usage.day(crate::vespers::today()).seconds()), 0);
}

/// A second goes by with the window in front.
fn a_second(reader: &mut Reader) {
    reader.cx.update(|window, _| window.activate_window());
    reader.cx.run_until_parked();
    reader.act(|app, _, _| app.count_time());
    std::thread::sleep(Duration::from_millis(1100));
}

fn day(app: &BibleApp) -> crate::usage::Day {
    app.state.usage.day(crate::vespers::today())
}

#[gpui::test]
fn leaving_for_the_chapter_of_the_verse_books_the_verse_first(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, DESKTOP);
    reader.vespers();
    a_second(&mut reader);
    reader.act(|app, _, cx| app.open_daily_chapter(cx));
    assert!(reader.see(|app| app.state.daily_chapter));
    assert!(reader.see(|app| app.state.vespers.today.as_ref().unwrap().steps[0].spent) > 0);
}

#[gpui::test]
fn time_is_booked_before_a_dialog_opens(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, DESKTOP);
    reader.vespers();
    reader.begin();
    a_second(&mut reader);
    reader.act(|app, window, cx| app.open_settings(window, cx));
    assert!(reader.see(day).vespers > 0);
    assert!(reader.see(|app| app.state.vespers.today.as_ref().unwrap().steps[1].spent) > 0);
}

#[gpui::test]
fn going_back_books_the_tab_that_was_left(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, PHONE);
    reader.act(|app, window, cx| app.select_tab(AppTab::Memorize, window, cx));
    a_second(&mut reader);
    reader.act(|app, window, cx| {
        app.go_back(window, cx);
    });
    assert_eq!(reader.see(|app| app.state.active_tab), AppTab::Read);
    reader.act(|app, _, _| app.count_time());
    let day = reader.see(day);
    assert!(day.memorize > 0 && day.read == 0, "{day:?}");
}

#[gpui::test]
fn what_was_counted_is_saved_when_the_app_quits(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, DESKTOP);
    reader.vespers();
    reader.begin();
    reader.act(|app, _, _| app.book_time(Area::Vespers, 25));
    reader.cx.cx.update(|cx| cx.shutdown());
    assert_eq!(crate::usage::Usage::load().day(crate::vespers::today()).vespers, 25);
    assert_eq!(Vespers::load().today.unwrap().steps[1].spent, 25);
}

#[gpui::test]
fn what_was_counted_is_saved_when_the_window_closes(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, DESKTOP);
    reader.vespers();
    reader.act(|app, _, _| app.book_time(Area::Vespers, 25));
    let Reader { app, cx } = reader;
    cx.update(|window, _| window.remove_window());
    drop(app);
    cx.cx.update(|_| {});
    assert_eq!(crate::usage::Usage::load().day(crate::vespers::today()).vespers, 25);
}
