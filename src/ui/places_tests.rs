//! Ribbons, favourites and the tabs of a phone, used as a reader would.

use crate::memorize::{MemorizeData, MemorizeStore};
use crate::models::{AppTab, PassageRef};
use crate::state::{Overlay, SidebarTab};
use crate::study::StudyStore;
use crate::ui::BibleApp;
use gpui::{Context, Entity, Modifiers, TestAppContext, VisualTestContext, Window, point, px, size};

const DESKTOP: (f32, f32) = (1280.0, 820.0);
const PHONE: (f32, f32) = (390.0, 844.0);

struct Reader<'a> {
    app: Entity<BibleApp>,
    cx: &'a mut VisualTestContext,
}

impl<'a> Reader<'a> {
    /// Reading Genesis 49, which is not on the device here.
    fn new(cx: &'a mut TestAppContext, (width, height): (f32, f32)) -> Self {
        let (app, cx) = cx.add_window_view(BibleApp::new);
        cx.simulate_resize(size(px(width), px(height)));
        let mut reader = Self { app, cx };
        reader.act(|app, _, cx| {
            app.state.study = StudyStore::new();
            app.state.memorize_data = MemorizeData::default();
            app.state.memorize_store = MemorizeStore::at(
                std::env::temp_dir().join(format!("vesper-places-test-{}.json", std::process::id())),
            );
            app.go_to(PassageRef::chapter("GEN", 49), cx);
        });
        reader
    }

    fn act<R>(&mut self, act: impl FnOnce(&mut BibleApp, &mut Window, &mut Context<BibleApp>) -> R) -> R {
        let out = self.app.update_in(self.cx, act);
        self.cx.run_until_parked();
        self.cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            window.refresh();
        });
        self.cx.run_until_parked();
        out
    }

    fn see<R>(&mut self, look: impl FnOnce(&BibleApp) -> R) -> R {
        self.app.read_with(self.cx, |app, _| look(app))
    }

    fn tab(&mut self) -> AppTab {
        self.see(|app| app.state.active_tab)
    }

    fn back(&mut self) -> bool {
        self.act(|app, window, cx| app.go_back(window, cx))
    }

    /// Where each ribbon lies.
    fn ribbons(&mut self) -> Vec<(String, String)> {
        self.see(|app| {
            app.state.study.ribbons.iter().map(|r| (r.label.clone(), r.passage.storage_key())).collect()
        })
    }

    fn place(&mut self, label: &'static str) {
        self.act(|app, window, cx| {
            app.open_ribbons(window, cx);
            app.ribbon_input.update(cx, |input, cx| input.set_text(label, cx));
            app.place_ribbon(window, cx);
        });
    }

    fn click(&mut self, selector: &'static str) {
        let at = self.cx.debug_bounds(selector).unwrap().center();
        self.cx.simulate_click(at, Modifiers::default());
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn a_wide_window_keeps_and_shares_from_the_header(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, (1100.0, 700.0));
    reader.act(|app, _, cx| app.go_to(PassageRef::chapter("JHN", 3), cx));
    reader.click("chapter-star-in-header");
    assert!(reader.see(|app| app.state.favourite_at(&PassageRef::chapter("JHN", 3)).is_some()));
    reader.click("share-chapter-in-header");
    assert_eq!(reader.see(|app| app.state.overlay), Some(Overlay::Share));
    reader.act(|app, window, cx| app.close_overlay(window, cx));

    // Its ribbons' sheet then has no need of them.
    reader.act(|app, window, cx| app.open_ribbons(window, cx));
    assert!(reader.cx.debug_bounds("ribbons-favourite").is_none());
    assert!(reader.cx.debug_bounds("ribbons-share").is_none());
}

#[gpui::test]
fn a_narrow_window_keeps_and_shares_from_the_ribbons(cx: &mut TestAppContext) {
    for size in [PHONE, (1099.0, 700.0)] {
        let mut reader = Reader::new(cx, size);
        reader.act(|app, _, cx| app.go_to(PassageRef::chapter("JHN", 3), cx));
        assert!(reader.cx.debug_bounds("chapter-star-in-header").is_none());
        reader.click("hanging-ribbon");
        reader.act(|_, _, _| {});
        reader.click("ribbons-favourite");
        assert!(reader.see(|app| app.state.favourite_at(&PassageRef::chapter("JHN", 3)).is_some()));
        reader.click("ribbons-share");
        assert_eq!(reader.see(|app| app.state.overlay), Some(Overlay::Share));
    }
}

#[gpui::test]
fn the_ribbon_at_the_end_of_a_chapter_opens_the_ribbons(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, PHONE);
    reader.act(|app, _, cx| app.go_to(PassageRef::chapter("JHN", 3), cx));
    reader.act(|app, _, _| app.scroll_to_end());
    let ribbon = reader.cx.debug_bounds("ribbon-at-end").expect("the button");
    assert_eq!(ribbon.size.width, ribbon.size.height);
    reader.click("ribbon-at-end");
    assert_eq!(reader.see(|app| app.state.overlay), Some(Overlay::Ribbons));
}

#[gpui::test]
fn a_passage_removed_from_its_row_can_be_had_back(cx: &mut TestAppContext) {
    for (size, highest) in [(DESKTOP, 52.0), (PHONE, 56.0)] {
        let mut reader = Reader::new(cx, size);
        reader.act(|app, window, cx| {
            app.state.memorize_prayer("glory-be", "eng");
            app.state.toast_message = None;
            app.select_tab(AppTab::Memorize, window, cx);
        });
        let row = reader.cx.debug_bounds("deck-practice-prayer/glory-be/eng").expect("the row");
        assert!(f32::from(row.size.height) <= highest, "{row:?}");
        // It lies below the fold of a phone.
        let remove = "deck-remove-prayer/glory-be/eng";
        if f32::from(row.bottom()) < size.1 - 80.0 {
            reader.click(remove);
        } else {
            reader.act(|app, _, cx| app.remove_from_deck("prayer/glory-be/eng", cx));
        }
        assert!(reader.see(|app| app.state.memorize_data.deck.items.is_empty()));
        reader.act(|app, _, cx| app.undo(cx));
        assert_eq!(reader.see(|app| app.state.memorize_data.deck.items.len()), 1);
    }
}

fn at(label: &str, place: &str) -> (String, String) {
    (label.into(), place.into())
}

#[gpui::test]
fn a_ribbon_goes_along_to_the_next_chapter_only(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, DESKTOP);
    reader.place("");
    assert_eq!(reader.ribbons(), [at("Genesis", "GEN:49")], "named after the book");
    reader.act(|app, _, cx| app.turn_chapter(1, cx));
    assert_eq!(reader.ribbons(), [at("Genesis", "GEN:50")]);
    // Over the end of a book, and with the arrow key.
    reader.cx.simulate_keystrokes("right");
    assert_eq!(reader.ribbons(), [at("Genesis", "EXO:1")]);

    // Back, elsewhere and on from there: the ribbon stays.
    reader.act(|app, _, cx| app.turn_chapter(-1, cx));
    reader.act(|app, _, cx| app.go_to(PassageRef::chapter("JHN", 3), cx));
    reader.act(|app, _, cx| app.turn_chapter(1, cx));
    assert_eq!(reader.ribbons(), [at("Genesis", "EXO:1")]);

    // So it does while Vespers has the reader.
    reader.act(|app, _, cx| app.go_to(PassageRef::chapter("EXO", 1), cx));
    reader.act(|app, window, cx| app.select_tab(AppTab::Vespers, window, cx));
    reader.act(|app, _, cx| app.open_daily_chapter(cx));
    reader.act(|app, _, cx| {
        let passage = app.state.current.clone();
        app.state.study.ribbons[0].passage = PassageRef::chapter(passage.book_id, passage.chapter);
        app.turn_chapter(1, cx);
    });
    let daily = reader.ribbons();
    reader.act(|app, _, cx| app.turn_chapter(1, cx));
    assert_eq!(reader.ribbons(), daily);
}

#[gpui::test]
fn of_two_ribbons_only_the_one_last_used_goes_along(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, PHONE);
    reader.place("Group");
    reader.place("Alone");
    reader.act(|app, _, cx| app.turn_chapter(1, cx));
    assert_eq!(reader.ribbons(), [at("Group", "GEN:49"), at("Alone", "GEN:50")]);
    reader.act(|app, _, cx| app.turn_chapter(-1, cx));
    let alone = reader.see(|app| app.state.study.ribbons[1].id.clone());
    let group = reader.see(|app| app.state.study.ribbons[0].id.clone());
    reader.act(|app, window, cx| app.move_ribbon_here(&alone, window, cx));
    reader.act(|app, window, cx| app.open_ribbon(&group, window, cx));
    assert_eq!(reader.see(|app| app.state.followed_ribbon("GEN", 49).unwrap().label.clone()), "Group");
    reader.act(|app, _, cx| app.turn_chapter(1, cx));
    assert_eq!(reader.ribbons(), [at("Group", "GEN:50"), at("Alone", "GEN:49")]);
}

#[gpui::test]
fn a_ribbon_is_placed_and_renamed_with_the_keyboard(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, DESKTOP);
    reader.act(|app, _, cx| app.go_to(PassageRef::chapter("ROM", 8), cx));
    reader.click("hanging-ribbon");
    assert_eq!(reader.see(|app| app.state.overlay), Some(Overlay::Ribbons));
    reader.act(|app, window, cx| app.ribbon_input.update(cx, |input, cx| input.focus(window, cx)));
    reader.cx.simulate_input("Tuesday");
    reader.cx.simulate_keystrokes("enter");
    assert_eq!(reader.ribbons(), [at("Tuesday", "ROM:8")]);
    assert_eq!(reader.see(|app| app.state.overlay), None);

    // In the sidebar. Escape leaves the label alone.
    reader.act(|app, _, cx| {
        app.state.sidebar_tab = SidebarTab::Places;
        app.toggle_sidebar(cx);
        app.snap_animations();
    });
    let id = reader.see(|app| app.state.study.ribbons[0].id.clone());
    for (key, label) in [("escape", "Tuesday"), ("enter", "Tuesdays")] {
        reader.act(|app, window, cx| app.rename_ribbon(&id, window, cx));
        reader.cx.simulate_input("s");
        reader.cx.simulate_keystrokes(key);
        assert_eq!(reader.ribbons(), [at(label, "ROM:8")]);
        assert!(reader.see(|app| app.renaming.is_none()));
    }
}

#[gpui::test]
fn favourites_and_memory_are_switched_off_again(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, PHONE);
    let chapter = PassageRef::chapter("ROM", 8);
    reader.act(|app, _, cx| app.go_to(PassageRef::chapter("ROM", 8), cx));
    reader.act(|app, _, cx| app.toggle_favourite(chapter.clone(), cx));
    assert!(reader.see(|app| app.state.favourite_at(&chapter).is_some()));
    reader.act(|app, _, cx| app.toggle_favourite(chapter.clone(), cx));
    assert!(reader.see(|app| app.state.favourite_at(&chapter).is_none()));

    reader.act(|app, _, cx| app.tap_verse(3, false, cx));
    reader.act(|app, _, cx| app.toggle_selection_memorized(cx));
    assert!(reader.see(|app| app.state.is_selection_memorized()));
    reader.act(|app, _, cx| {
        app.state.memorize_data.deck.items[0].review.total_reviews = 5;
        app.toggle_selection_memorized(cx);
    });
    assert!(reader.see(|app| app.state.memorize_data.deck.is_empty()));
    reader.click("undo");
    assert_eq!(reader.see(|app| app.state.memorize_data.deck.items[0].review.total_reviews), 5);
    assert_eq!(reader.see(|app| app.state.toast_message.clone()), None);

    // Once another message is there, the old one cannot be undone.
    reader.act(|app, _, cx| {
        app.toggle_selection_memorized(cx);
        app.toast("Something else", cx);
        app.undo(cx);
    });
    assert!(reader.see(|app| app.state.memorize_data.deck.is_empty()));
}

#[gpui::test]
fn search_and_places_are_tabs_that_keep_their_state(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, PHONE);
    reader.act(|app, window, cx| app.select_tab(AppTab::Memorize, window, cx));
    reader.act(|app, window, cx| app.select_tab(AppTab::Search, window, cx));
    reader.act(|app, window, cx| app.search_for("shepherd", window, cx));
    assert_eq!(reader.see(|app| (app.state.active_tab, app.state.overlay)), (AppTab::Search, None));
    let text = |app: &mut BibleApp, _: &mut Window, cx: &mut Context<BibleApp>| {
        (app.search_input.read(cx).text().to_string(), app.search.turn)
    };
    let before = reader.act(text);
    reader.act(|app, _, _| app.search_scroll.set_offset(point(px(0.0), px(-40.0))));
    reader.act(|app, window, cx| app.select_tab(AppTab::Places, window, cx));
    reader.act(|app, window, cx| app.select_tab(AppTab::Search, window, cx));
    assert_eq!(reader.act(text), before, "nothing is typed or searched again");

    // Back through the tabs, each once.
    assert!(reader.back());
    assert_eq!(reader.tab(), AppTab::Places);
    assert!(reader.back());
    assert_eq!(reader.tab(), AppTab::Memorize);
    assert!(reader.back());
    assert_eq!(reader.tab(), AppTab::Read);
    assert!(!reader.back(), "and then out of the app");
}

#[gpui::test]
fn back_returns_from_a_passage_to_the_results(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, PHONE);
    reader.act(|app, window, cx| app.open_search(window, cx));
    reader.act(|app, _, cx| app.go_to(PassageRef::chapter("JHN", 3), cx));
    assert_eq!(reader.tab(), AppTab::Read);
    assert!(reader.back());
    assert_eq!(reader.tab(), AppTab::Search);
    assert!(reader.back());
    assert_eq!(reader.tab(), AppTab::Read);
    assert_eq!(reader.see(|app| app.state.current.book_id.clone()), "JHN");
    assert!(!reader.back());
}

#[gpui::test]
fn a_wide_window_searches_in_a_dialog(cx: &mut TestAppContext) {
    let mut reader = Reader::new(cx, DESKTOP);
    reader.act(|app, window, cx| app.open_search(window, cx));
    assert_eq!(reader.see(|app| (app.state.active_tab, app.state.overlay)), (AppTab::Read, Some(Overlay::Search)));
}
