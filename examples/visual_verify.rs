//! Draws the main screens in a hidden window and saves them as pictures.
//! Set VESPER_DATA_DIR so that your own notes and progress stay out of it:
//!
//!     VESPER_DATA_DIR=/tmp/vesper cargo run --example visual_verify -- out [desktop|phone] [width height]
//!
//! VESPER_STEPS=vespers,office keeps only pictures whose names begin so, and
//! VESPER_PAPER=light, sepia or dark draws them on that paper.

use bible_app::bible_api::bundled::bundled_translation;
use bible_app::memorize::{LearningStage, add_verse_to_deck};
use bible_app::models::{AppTab, LanguageCode, PassageRef, Testament, TranslationInfo};
use bible_app::parallel::ParallelMode;
use bible_app::platform::reminders::{Access, Delivery};
use bible_app::reminders::Kind;
use bible_app::state::{ActiveExercise, Overlay, SettingsTab, SidebarTab};
use bible_app::theme::{HighlightColor, ReadingStyle, ThemeMode};
use bible_app::ui::BibleApp;
use bible_app::ui::memorize_session::PracticeAction;
use bible_app::ui::pager::Page;
use bible_app::ui::text_input::InputEvent;
use bible_app::usage::{Area, Span, Usage};
use bible_app::vespers::{self, TimeOfDay};
use gpui::{
    App, AppContext, Bounds, Context, PlatformInput, QuitMode, ScrollDelta, ScrollEvent, TouchPhase,
    Window, WindowBounds, WindowOptions, point, px, size,
};
use std::path::PathBuf;
use std::time::Duration;

type Step = (&'static str, fn(&mut BibleApp, &mut Window, &mut Context<BibleApp>));

fn fill_deck(app: &mut BibleApp) {
    app.state.memorize_prayer("lords-prayer", "eng");
    app.state.memorize_prayer("glory-be", "lat");
    for (book, chapter, verse, title, language, text) in [
        ("JHN", 3, 16, "John 3:16", "eng", "For God so loved the world that He gave His one and only Son, that everyone who believes in Him shall not perish but have eternal life."),
        ("PSA", 23, 1, "Psalm 23:1", "eng", "The LORD is my shepherd; I shall not want."),
        ("JHN", 1, 1, "ΚΑΤΑ ΙΩΑΝΝΗΝ 1:1", "grc", "Ἐν ἀρχῇ ἦν ὁ λόγος, καὶ ὁ λόγος ἦν πρὸς τὸν θεόν, καὶ θεὸς ἦν ὁ λόγος."),
        ("GEN", 1, 1, "اَلتَّكْوِينُ 1:1", "arb", "فِي ٱلْبَدْءِ خَلَقَ ٱللهُ ٱلسَّمَاوَاتِ وَٱلْأَرْضَ."),
        ("PSA", 23, 1, "תהילים 23:1", "hbo", "מִזְמוֹר לְדָוִד יְהוָה רֹעִי לֹא אֶחְסָר׃"),
    ] {
        let _ = add_verse_to_deck(
            &mut app.state.memorize_data.deck,
            &PassageRef::verse(book, chapter, verse),
            title,
            "",
            &LanguageCode(language.into()),
            text,
            chrono::Utc::now(),
        );
    }
    app.state.toast_message = None;
}

/// Marks passages as known by heart, so that they are only reviewed.
fn learn(app: &mut BibleApp, ids: &[&str]) {
    for item in &mut app.state.memorize_data.deck.items {
        if ids.contains(&item.key.canonical_id.as_str()) {
            item.portions = None;
            item.review.current_stage = LearningStage::FromMemory;
            item.review.interval_days = 20;
            item.review.mastery_score = 0.9;
        }
    }
}

/// Answers up to `times` questions of the exercise on screen.
fn answer(app: &mut BibleApp, right: bool, times: usize, cx: &mut Context<BibleApp>) {
    for _ in 0..times {
        let Some(practice) = app.state.active_practice.as_ref().filter(|p| p.result.is_none()) else {
            return;
        };
        let pick = |options: Vec<bool>| {
            PracticeAction::Choose(options.iter().position(|o| *o == right).unwrap())
        };
        let action = match &practice.exercise {
            ActiveExercise::Cloze(ex) => {
                let blank = ex.current().unwrap();
                pick(ex.blanks[blank].options.iter().map(|o| o == ex.answer(blank)).collect())
            }
            ActiveExercise::PhraseOrder(ex) => {
                pick(ex.options().iter().map(|o| o.1).collect())
            }
            ActiveExercise::FirstLetter(ex) => {
                let first = ex.current_word().and_then(|w| w.chars().next()).unwrap();
                PracticeAction::Letter(if right { first } else { '0' })
            }
            ActiveExercise::Read | ActiveExercise::Complete { .. } => return,
        };
        app.practice_act(action, cx);
    }
}

/// Opens the Nicene Creed with some of its parts learned.
fn creed_at(app: &mut BibleApp, learned: usize, joining: bool) {
    for item in &mut app.state.memorize_data.deck.items {
        if item.key.canonical_id == "nicene-creed"
            && let Some(portions) = &mut item.portions
        {
            (portions.learned, portions.joining) = (learned, joining);
            portions.passed = if learned == portions.count() { learned } else { 0 };
        }
    }
    app.state.start_practice_single_item("prayer/nicene-creed/eng");
}

/// Half a year of use, with a week away and now and then a missed day.
fn fill_usage(app: &mut BibleApp) {
    let today = vespers::today();
    let mut usage = Usage::default();
    for back in 0..190_u32 {
        let date = today - chrono::Days::new(back.into());
        if (60..67).contains(&back) || back % 9 == 4 {
            continue;
        }
        usage.add_time(date, Area::Vespers, 600 + back * 131 % 420);
        usage.add_time(date, Area::Read, (back * 577 % 1500).saturating_sub(back * 3));
        usage.add_time(date, Area::Memorize, back * 89 % 240);
        usage.add_chapters(date, (back % 4) as usize);
        if back > 0 {
            usage.finish_office(date);
            usage.finish_session(date, 3);
        }
    }
    app.state.usage = usage;
}

fn fresh_office(app: &mut BibleApp, psalm: usize, verse: u16) {
    let reviews = app.state.review_times();
    let v = &mut app.state.vespers;
    v.today = None;
    (v.psalm_position, v.psalm_verse) = (psalm, verse);
    (v.plan_position, v.plan_verse) = if verse > 0 { (44, 39) } else { (43, 0) };
    v.rearrange(vespers::today(), &reviews);
}

const STEPS: &[Step] = &[
    ("read", |_, _, _| {}),
    ("read-top-long-name", |app, w, cx| {
        app.add_translation(bundled("lat_clv"), w, cx);
        app.go_to(PassageRef::chapter("SNG", 2), cx);
        app.state.toast_message = None;
    }),
    ("read-top-favourite", |app, w, cx| {
        app.toggle_parallel(w, cx);
        app.go_to(PassageRef::chapter("PSA", 23), cx);
        app.toggle_favourite(PassageRef::chapter("PSA", 23), cx);
        app.state.toast_message = None;
    }),
    // The fullest the header gets; try it in a window 1100 px wide.
    ("read-top-long-name-together", |app, _, cx| {
        app.go_to(PassageRef::chapter("SNG", 2), cx);
        app.state.toast_message = None;
    }),
    ("read-top-again", |app, _, cx| app.go_to(PassageRef::chapter("PSA", 23), cx)),
    ("read-end", |app, _, _| app.scroll_to_end()),
    ("read-end-ribbon", |app, w, cx| {
        app.place_ribbon(w, cx);
        app.state.toast_message = None;
        app.scroll_to_end();
    }),
    ("read-ribbons-sheet", |app, w, cx| app.open_ribbons(w, cx)),
    ("read-ribbons-closed", |app, w, cx| {
        app.close_overlay(w, cx);
        app.toggle_favourite(PassageRef::chapter("PSA", 23), cx);
        app.state.toast_message = None;
    }),
    ("verse", |app, _, cx| app.tap_verse(3, false, cx)),
    ("parallel-needs-second", |app, w, cx| {
        app.state.select_verse(None, false);
        app.toggle_parallel(w, cx);
    }),
    ("parallel", |app, w, cx| app.add_translation(bundled("lat_clv"), w, cx)),
    ("parallel-shot", |app, _, cx| {
        app.state.toast_message = None;
        cx.notify();
    }),
    ("verse-by-verse", |app, _, cx| {
        app.state.parallel_mode = Some(ParallelMode::VerseByVerse);
        cx.notify();
    }),
    ("on-tap", |app, _, cx| {
        app.state.parallel_mode = Some(ParallelMode::OnTap);
        app.tap_verse(2, false, cx);
    }),
    ("psalm", |app, _, cx| {
        app.state.parallel_mode = None;
        app.go_to(PassageRef::chapter("PSA", 23), cx);
    }),
    ("red-letter-dark", |app, w, cx| {
        app.toggle_parallel(w, cx);
        app.set_paper(ThemeMode::Dark, cx);
        app.go_to(PassageRef::chapter("MAT", 6), cx);
    }),
    ("passages", |app, w, cx| app.open_overlay(Overlay::Passages, w, cx)),
    ("passages-shot", |app, _, cx| app.set_paper(ThemeMode::Light, cx)),
    ("translations", |app, w, cx| {
        app.set_paper(ThemeMode::Light, cx);
        app.open_overlay(Overlay::Translations, w, cx);
    }),
    ("search-reference", |app, w, cx| app.search_for("John 3:16-18", w, cx)),
    ("search-book", |app, w, cx| app.search_for("mark", w, cx)),
    ("search-words", |app, w, cx| app.search_for("still waters", w, cx)),
    ("search-advanced", |app, w, cx| {
        app.search_for("love", w, cx);
        app.show_search_filters(true, cx);
        app.filter_search(
            |f| {
                f.set_testament(Some(Testament::New));
                f.toggle_book("JHN");
            },
            cx,
        );
    }),
    ("search-filtered", |app, _, cx| app.show_search_filters(false, cx)),
    ("missing-books", |app, w, cx| {
        app.open_overlay(Overlay::Settings(SettingsTab::Translations), w, cx);
        app.set_fill_missing_books(true, cx);
    }),
    ("missing-books-found", |_, _, _| {}),
    ("search-lent", |app, w, cx| {
        app.set_paper(ThemeMode::Dark, cx);
        app.search_for("Tobit 4", w, cx);
    }),
    ("search-lent-words", |app, w, cx| app.search_for("Tobias", w, cx)),
    ("passages-lent", |app, w, cx| app.open_overlay(Overlay::Passages, w, cx)),
    ("read-lent", |app, w, cx| {
        app.close_overlay(w, cx);
        app.go_to(PassageRef::chapter("TOB", 4), cx);
    }),
    ("read-lent-off", |app, _, cx| {
        app.set_paper(ThemeMode::Light, cx);
        app.set_fill_missing_books(false, cx);
    }),
    ("appearance", |app, w, cx| app.open_overlay(Overlay::Appearance, w, cx)),
    ("no-labels", |app, w, cx| {
        app.close_overlay(w, cx);
        app.state.hide_tab_labels = true;
        cx.notify();
    }),
    ("settings", |app, w, cx| {
        app.state.hide_tab_labels = false;
        app.open_settings(w, cx);
    }),
    ("settings-reading", |app, w, cx| app.open_overlay(Overlay::Settings(SettingsTab::Reading), w, cx)),
    ("settings-translations", |app, w, cx| {
        app.open_overlay(Overlay::Settings(SettingsTab::Translations), w, cx);
    }),
    ("settings-favourite", |app, _, cx| app.set_favourite(Some(bundled("lat_clv")), cx)),
    ("settings-available", |app, _, cx| app.show_available(Some("eng"), "", cx)),
    ("settings-available-all", |app, _, cx| app.show_available(None, "", cx)),
    ("settings-available-none", |app, _, cx| app.show_available(Some("eng"), "luther", cx)),
    ("settings-languages", |app, _, cx| app.choose_language(cx)),
    ("settings-languages-light", |app, _, cx| app.set_paper(ThemeMode::Light, cx)),
    ("settings-commentaries", |app, w, cx| {
        app.set_commentary("john-calvin", true, cx);
        app.open_overlay(Overlay::Settings(SettingsTab::Commentaries), w, cx);
    }),
    ("settings-commentaries-dark", |app, _, cx| app.set_paper(ThemeMode::Dark, cx)),
    ("settings-prayers", |app, w, cx| app.open_overlay(Overlay::Settings(SettingsTab::Prayers), w, cx)),
    ("settings-prayer", |app, _, cx| {
        app.show_prayer("lords-prayer", "eng", cx);
    }),
    ("settings-prayer-verse", |app, _, cx| { app.show_prayer("breastplate", "eng", cx); }),
    ("settings-prayer-greek", |app, _, cx| { app.show_prayer("lords-prayer", "grc", cx); }),
    ("settings-prayer-forget", |app, _, cx| {
        app.state.memorize_prayer("glory-be", "eng");
        app.forget_prayer(("glory-be", "eng"), cx);
        app.show_prayer("glory-be", "eng", cx);
    }),
    ("settings-prayers-search", |app, _, cx| app.find_prayers("pater noster", None, "eng", cx)),
    ("settings-prayers-none", |app, _, cx| app.find_prayers("zebra", Some("meals"), "eng", cx)),
    ("settings-prayers-kind", |app, _, cx| app.find_prayers("", Some("evening"), "eng", cx)),
    ("settings-prayers-light", |app, _, cx| {
        app.set_paper(ThemeMode::Light, cx);
        app.find_prayers("", None, "lat", cx);
    }),
    ("settings-prayer-latin", |app, _, cx| {
        app.find_prayers("", None, "eng", cx);
        app.show_prayer("nicene-creed", "lat", cx);
        app.set_paper(ThemeMode::Dark, cx);
    }),
    ("settings-reminders", |app, w, cx| {
        app.reminders.delivery = Delivery::App;
        app.reminders.access = Some(Access { allowed: true, clock24: true, ..Access::default() });
        app.open_overlay(Overlay::Settings(SettingsTab::Reminders), w, cx);
    }),
    ("settings-reminders-on", |app, _, cx| {
        app.reminders.chosen.add_time(Kind::Vespers);
        app.switch_reminder(Kind::Vespers, cx);
        app.switch_reminder(Kind::Verse, cx);
    }),
    ("settings-reminders-refused", |app, _, cx| {
        app.reminders.access = Some(Access::default());
        cx.notify();
    }),
    ("settings-reminders-prayer", |app, _, cx| app.add_prayer_time(cx)),
    ("settings-reminders-prayers", |app, _, cx| {
        for kind in [Kind::Vespers, Kind::Verse] {
            app.switch_reminder(kind, cx);
        }
        app.settings_back(false, cx);
    }),
    ("settings-reminders-web", |app, _, cx| {
        app.reminders.delivery = Delivery::Browser;
        cx.notify();
    }),
    ("settings-data", |app, w, cx| app.open_overlay(Overlay::Settings(SettingsTab::Data), w, cx)),
    ("settings-data-confirm", |app, _, cx| {
        app.set_paper(ThemeMode::Dark, cx);
        app.ask_to_erase(cx);
    }),
    ("places-ribbon-none", |app, w, cx| {
        app.close_overlay(w, cx);
        app.state.toast_message = None;
        app.go_to(PassageRef::chapter("JHN", 3), cx);
    }),
    ("places-ribbon-first", |app, w, cx| app.open_ribbons(w, cx)),
    ("places-ribbon-placed", |app, w, cx| {
        app.ribbon_input.update(cx, |input, cx| input.set_text("Tuesday group", cx));
        app.place_ribbon(w, cx);
    }),
    ("places-ribbon-moved-on", |app, _, cx| {
        app.state.toast_message = None;
        app.turn_chapter(1, cx);
    }),
    ("places-ribbon-sheet", |app, w, cx| {
        app.go_to(PassageRef::chapter("ROM", 8), cx);
        app.place_ribbon(w, cx);
        app.go_to(PassageRef::chapter("PSA", 23), cx);
        app.ribbon_input.update(cx, |input, cx| input.set_text("Psalms with the children", cx));
        app.place_ribbon(w, cx);
        app.state.toast_message = None;
        app.open_ribbons(w, cx);
    }),
    ("places-ribbon-rename", |app, w, cx| {
        let id = app.state.study.ribbons[0].id.clone();
        app.rename_ribbon(&id, w, cx);
    }),
    ("places-verse", |app, w, cx| {
        app.close_overlay(w, cx);
        app.go_to(PassageRef::chapter("ROM", 8), cx);
    }),
    ("places-verse-end", |app, _, _| app.scroll_to_verse(38)),
    ("places-verse-favourite", |app, _, cx| {
        app.scroll_to_verse(1);
        app.tap_verse(4, false, cx);
        app.toggle_selection_memorized(cx);
        app.toggle_favourite(PassageRef::chapter("ROM", 8), cx);
        app.tap_verse(1, false, cx);
        app.tap_verse(2, true, cx);
        app.toggle_favourite(app.state.current.clone(), cx);
    }),
    ("places-verse-underlined", |app, _, cx| {
        let study = &mut app.state.study;
        study.upsert_note(PassageRef::verse("ROM", 8, 6), "Romans", "Peace is where the mind is set.");
        study.set_highlight(&PassageRef::verse("ROM", 8, 1), HighlightColor::Gold);
        study.set_highlight(&PassageRef::verse("ROM", 8, 2), HighlightColor::Gold);
        study.set_highlight(&PassageRef::verse("JHN", 3, 16), HighlightColor::Rose);
        app.state.toast_message = None;
        app.tap_verse(7, false, cx);
    }),
    ("places-verse-undo", |app, _, cx| {
        app.tap_verse(4, false, cx);
        app.toggle_selection_memorized(cx);
    }),
    ("places-verse-by-verse", |app, _, cx| {
        app.undo(cx);
        app.state.select_verse(None, false);
        app.change_typography(|t| t.style = ReadingStyle::VerseByVerse, cx);
    }),
    ("places-list", |app, w, cx| {
        app.change_typography(|t| t.style = ReadingStyle::Illuminated, cx);
        if w.viewport_size().width < px(720.0) {
            app.select_tab(AppTab::Places, w, cx);
        } else {
            app.state.sidebar_tab = SidebarTab::Places;
            app.toggle_sidebar(cx);
            app.snap_animations();
        }
    }),
    ("places-list-rename", |app, w, cx| {
        let id = app.state.study.ribbons[1].id.clone();
        app.rename_ribbon(&id, w, cx);
    }),
    ("places-left", |app, w, cx| {
        if app.state.sidebar_open {
            app.toggle_sidebar(cx);
            app.snap_animations();
        }
        app.select_tab(AppTab::Read, w, cx);
    }),
    ("search", |app, w, cx| {
        app.open_search(w, cx);
        app.search_input.update(cx, |input, cx| {
            input.set_text("still waters", cx);
            cx.emit(InputEvent::Changed);
        });
    }),
    ("commentary", |app, w, cx| {
        app.close_overlay(w, cx);
        app.toggle_commentary_panel(cx);
        app.snap_animations();
    }),
    ("vespers", |app, w, cx| {
        app.toggle_commentary_panel(cx);
        app.snap_animations();
        app.state.hide_tab_labels = false;
        app.select_tab(AppTab::Vespers, w, cx);
    }),
    ("vespers-shot", |app, _, cx| {
        app.hang_painting("twilight");
        cx.notify();
    }),
    ("vespers-latin", |app, w, cx| {
        app.choose_daily_translation(Some(bundled("lat_clv")), w, cx);
        app.close_overlay(w, cx);
    }),
    ("daily-choice", |app, w, cx| {
        app.open_overlay(Overlay::Translations, w, cx);
        app.pick_daily(cx);
    }),
    ("vespers-settings", |app, w, cx| app.open_overlay(Overlay::Settings(SettingsTab::Vespers), w, cx)),
    ("vespers-settings-prayers", |app, w, cx| {
        app.state.vespers.settings.toggle_prayer("salve-regina", "lat");
        let middle = w.viewport_size().center();
        w.defer(cx, move |w, cx| {
            let event = ScrollEvent {
                position: middle,
                delta: ScrollDelta::Pixels(point(px(0.0), px(-5000.0))),
                ..Default::default()
            };
            w.dispatch_event(PlatformInput::Scroll(event), cx);
        });
    }),
    ("vespers-again", |app, w, cx| app.close_overlay(w, cx)),
    ("vespers-midway", |_, w, cx| flick(-1.0, w, cx)),
    ("vespers-schedule", |_, _, cx| cx.notify()),
    ("vespers-back", |_, w, cx| flick(1.0, w, cx)),
    ("daily-chapter", |app, _, cx| app.open_daily_chapter(cx)),
    ("office-1", |app, _, cx| {
        app.state.memorize_prayer("glory-be", "eng");
        app.state.toast_message = None;
        app.state.vespers.settings.toggle_prayer("lords-prayer", "lat");
        let reviews = app.state.review_times();
        app.state.vespers.rearrange(vespers::today(), &reviews);
        app.begin_office(cx);
    }),
    ("office-2", |app, _, cx| app.advance_office(cx)),
    ("office-turning-midway", |app, _, cx| app.advance_office(cx)),
    ("office-3", |_, _, cx| cx.notify()),
    ("office-commentary", |app, _, cx| {
        app.tap_verse(1, false, cx);
        app.open_commentary_for_selection(cx);
        app.snap_animations();
    }),
    ("office-commentary-kept", |app, _, cx| {
        if app.state.active_commentary_source_id.is_none() {
            let _ = app.state.commentary_manager.lock().map(|mut m| m.toggle_source("matthew-henry"));
            app.state.active_commentary_source_id = Some("matthew-henry".into());
        }
        app.refresh_commentary_if_needed(cx);
        cx.notify();
    }),
    ("office-4", |app, _, cx| app.advance_office(cx)),
    ("office-5", |app, _, cx| app.advance_office(cx)),
    ("office-6", |app, _, cx| app.advance_office(cx)),
    ("office-7", |app, _, cx| app.advance_office(cx)),
    ("office-8", |app, _, cx| app.advance_office(cx)),
    ("office-left", |app, _, cx| {
        app.back_to_tonight(cx);
        app.show_tonight(Page::Schedule, cx);
    }),
    ("vespers-kept", |app, _, cx| {
        while app.state.vespers.today.as_ref().is_some_and(|t| !t.finished) {
            app.begin_office(cx);
            while app.state.office_place.is_some() {
                app.advance_office(cx);
            }
        }
    }),
    ("vespers-kept-verse", |app, _, cx| app.show_tonight(Page::Verse, cx)),
    ("memorize", |app, w, cx| app.select_tab(AppTab::Memorize, w, cx)),
    ("memorize-deck", |app, _, cx| {
        app.state.memorize_prayer("lords-prayer", "eng");
        cx.notify();
    }),
    ("memorize-list", |app, w, cx| {
        app.set_paper(ThemeMode::Light, cx);
        fill_deck(app);
        app.state.memorize_prayer("nicene-creed", "eng");
        learn(app, &["lords-prayer", "PSA:23:1"]);
        app.select_tab(AppTab::Memorize, w, cx);
        cx.notify();
    }),
    ("memorize-list-dark", |app, _, cx| app.set_paper(ThemeMode::Dark, cx)),
    ("memorize-list-scrolled", |_, w, cx| {
        for _ in 0..12 {
            flick(-1.0, w, cx);
        }
    }),
    ("memorize-list-scrolled-light", |app, _, cx| app.set_paper(ThemeMode::Light, cx)),
    ("practice-read", |app, w, cx| {
        app.set_paper(ThemeMode::Light, cx);
        app.close_overlay(w, cx);
        fill_deck(app);
        app.state.start_practice_single_item("prayer/lords-prayer/eng");
        cx.notify();
    }),
    ("practice-hints", |app, _, cx| {
        app.practice_act(PracticeAction::Stage(LearningStage::WordStarts), cx);
    }),
    ("practice-hints-right", |app, _, cx| answer(app, true, 9, cx)),
    ("practice-hints-wrong", |app, _, cx| answer(app, false, 1, cx)),
    ("practice-hints-dark", |app, _, cx| app.set_paper(ThemeMode::Dark, cx)),
    ("practice-hints-result", |app, _, cx| {
        app.set_paper(ThemeMode::Light, cx);
        answer(app, true, 99, cx);
    }),
    ("practice-hints-reference", |app, _, cx| {
        app.state.start_practice_single_item("verse/JHN:3:16/eng");
        app.practice_act(PracticeAction::Stage(LearningStage::WordStarts), cx);
    }),
    ("practice-hints-verse", |app, _, cx| answer(app, true, 6, cx)),
    ("practice-phrases", |app, _, cx| {
        app.state.start_practice_single_item("verse/JHN:3:16/eng");
        app.practice_act(PracticeAction::Stage(LearningStage::PhraseOrder), cx);
    }),
    ("practice-phrases-wrong", |app, _, cx| {
        answer(app, true, 2, cx);
        answer(app, false, 1, cx);
    }),
    ("practice-phrases-dark", |app, _, cx| app.set_paper(ThemeMode::Dark, cx)),
    ("practice-phrases-result", |app, _, cx| answer(app, true, 99, cx)),
    ("practice-letters", |app, _, cx| {
        app.state.start_practice_single_item("prayer/lords-prayer/eng");
        app.practice_act(PracticeAction::Stage(LearningStage::FirstLetters), cx);
        answer(app, true, 8, cx);
        app.practice_act(PracticeAction::Peek, cx);
        answer(app, true, 3, cx);
    }),
    ("practice-letters-slip", |app, _, cx| answer(app, false, 1, cx)),
    ("practice-letters-light", |app, _, cx| app.set_paper(ThemeMode::Light, cx)),
    ("practice-letters-far", |app, _, cx| answer(app, true, 45, cx)),
    ("practice-letters-result", |app, _, cx| app.practice_act(PracticeAction::ShowRest, cx)),
    ("practice-letters-greek", |app, _, cx| {
        app.state.start_practice_single_item("verse/JHN:1:1/grc");
        app.practice_act(PracticeAction::Stage(LearningStage::FirstLetters), cx);
        answer(app, true, 3, cx);
    }),
    ("practice-hints-greek", |app, _, cx| {
        app.state.start_practice_single_item("verse/JHN:1:1/grc");
        app.practice_act(PracticeAction::Stage(LearningStage::WordStarts), cx);
        answer(app, true, 5, cx);
    }),
    ("practice-hints-hebrew", |app, _, cx| {
        app.state.start_practice_single_item("verse/PSA:23:1/hbo");
        app.practice_act(PracticeAction::Stage(LearningStage::WordStarts), cx);
        answer(app, true, 3, cx);
    }),
    ("practice-hints-hebrew-done", |app, _, cx| answer(app, true, 99, cx)),
    ("practice-hints-arabic", |app, _, cx| {
        app.state.start_practice_single_item("verse/GEN:1:1/arb");
        app.practice_act(PracticeAction::Stage(LearningStage::WordStarts), cx);
        answer(app, true, 3, cx);
    }),
    ("practice-hints-arabic-done", |app, _, cx| answer(app, true, 99, cx)),
    ("practice-letters-hebrew", |app, _, cx| {
        app.state.start_practice_single_item("verse/PSA:23:1/hbo");
        app.practice_act(PracticeAction::Stage(LearningStage::FirstLetters), cx);
        answer(app, true, 7, cx);
    }),
    ("practice-heart", |app, _, cx| {
        app.state.start_practice_single_item("verse/JHN:3:16/eng");
        app.practice_act(PracticeAction::Stage(LearningStage::FromMemory), cx);
        answer(app, true, 2, cx);
    }),
    ("practice-heart-on", |app, _, cx| answer(app, true, 14, cx)),
    ("practice-heart-midway", |app, _, cx| answer(app, false, 1, cx)),
    ("practice-heart-missed", |_, _, cx| cx.notify()),
    ("practice-heart-dark", |app, _, cx| app.set_paper(ThemeMode::Dark, cx)),
    ("practice-gaps", |app, _, cx| {
        app.set_paper(ThemeMode::Light, cx);
        app.state.start_practice_single_item("verse/JHN:3:16/eng");
        app.practice_act(PracticeAction::Stage(LearningStage::ClozeMost), cx);
        answer(app, true, 1, cx);
    }),
    ("practice-gaps-on", |app, _, cx| answer(app, true, 7, cx)),
    ("practice-reference", |app, _, cx| {
        app.state.start_practice_single_item("verse/JHN:3:16/eng");
        app.practice_act(PracticeAction::Stage(LearningStage::PhraseOrder), cx);
    }),
    ("practice-creed", |app, _, cx| {
        app.state.memorize_prayer("nicene-creed", "eng");
        app.state.start_practice_single_item("prayer/nicene-creed/eng");
        cx.notify();
    }),
    ("practice-creed-read", |app, _, cx| {
        creed_at(app, 2, false);
        cx.notify();
    }),
    ("practice-creed-part", |app, _, cx| {
        creed_at(app, 1, false);
        app.practice_act(PracticeAction::Stage(LearningStage::FirstLetters), cx);
        answer(app, true, 6, cx);
    }),
    ("practice-creed-joined", |app, _, cx| {
        creed_at(app, 2, true);
        app.practice_act(PracticeAction::Stage(LearningStage::FirstLetters), cx);
    }),
    ("practice-creed-gaps", |app, _, cx| app.practice_act(PracticeAction::Stage(LearningStage::ClozeMost), cx)),
    ("practice-creed-whole", |app, _, cx| {
        creed_at(app, 6, false);
        app.practice_act(PracticeAction::Stage(LearningStage::FromMemory), cx);
        answer(app, true, 150, cx);
    }),
    ("practice-creed-whole-midway", |app, _, cx| answer(app, false, 1, cx)),
    ("practice-creed-review", |app, _, cx| {
        creed_at(app, 6, false);
        for item in &mut app.state.memorize_data.deck.items {
            if let Some(portions) = item.portions.as_mut().filter(|p| p.is_whole()) {
                portions.passed += 3;
            }
        }
        app.state.start_practice_single_item("prayer/nicene-creed/eng");
        app.practice_act(PracticeAction::Stage(LearningStage::FromMemory), cx);
        answer(app, true, 9, cx);
    }),
    ("practice-daily", |app, _, cx| {
        app.state.start_daily_memorize_session();
        cx.notify();
    }),
    ("practice-complete-dark", |app, _, cx| {
        while !matches!(
            app.state.active_practice.as_ref().map(|p| &p.exercise),
            None | Some(ActiveExercise::Complete { .. })
        ) {
            app.practice_act(PracticeAction::Next, cx);
            answer(app, true, 99, cx);
        }
    }),
    ("practice-complete", |app, _, cx| app.set_paper(ThemeMode::Light, cx)),
    ("memorize-after", |app, _, cx| app.practice_act(PracticeAction::Exit, cx)),
    ("hebrew", |app, w, cx| {
        app.state.active_practice = None;
        app.select_tab(AppTab::Read, w, cx);
        app.go_to(PassageRef::chapter("PSA", 23), cx);
        app.switch_translation("hbo_wlc".into(), cx);
    }),
    ("arabic", |app, _, cx| {
        app.go_to(PassageRef::chapter("GEN", 1), cx);
        app.switch_translation("arb_vdv".into(), cx);
    }),
    ("chinese", |app, _, cx| app.switch_translation("cmn_cuv".into(), cx)),
    ("activity-empty", |app, w, cx| {
        app.state.active_practice = None;
        app.state.usage = Usage::default();
        app.set_paper(ThemeMode::Dark, cx);
        app.open_overlay(Overlay::Settings(SettingsTab::Activity), w, cx);
    }),
    ("activity-week", |app, _, cx| {
        fill_usage(app);
        cx.notify();
    }),
    ("activity-week-light", |app, _, cx| app.set_paper(ThemeMode::Light, cx)),
    ("activity-month", |app, _, cx| app.show_activity(Span::Month, cx)),
    ("activity-year", |app, _, cx| {
        app.set_paper(ThemeMode::Dark, cx);
        app.show_activity(Span::Year, cx);
    }),
    ("morning", |app, w, cx| {
        app.time_shown = Some(TimeOfDay::Morning);
        app.close_overlay(w, cx);
        fill_usage(app);
        fresh_office(app, 0, 0);
        app.select_tab(AppTab::Vespers, w, cx);
        app.show_tonight(Page::Verse, cx);
    }),
    ("morning-schedule", |app, _, cx| app.show_tonight(Page::Schedule, cx)),
    ("morning-settings", |app, w, cx| app.open_overlay(Overlay::Settings(SettingsTab::Vespers), w, cx)),
    ("evening", |app, w, cx| {
        app.time_shown = Some(TimeOfDay::Evening);
        app.close_overlay(w, cx);
        app.show_tonight(Page::Verse, cx);
    }),
    ("evening-schedule", |app, _, cx| {
        // The third part of Psalm 119, and Luke from the visitation on.
        fresh_office(app, 118, 121);
        app.show_tonight(Page::Schedule, cx);
    }),
    ("evening-psalm", |app, _, cx| {
        app.begin_office(cx);
        // Past the opening prayer.
        app.advance_office(cx);
    }),
    ("evening-reading", |app, _, cx| app.advance_office(cx)),
    ("evening-done", |app, _, cx| {
        while app.state.office_place.is_some() {
            app.advance_office(cx);
        }
    }),
    ("evening-done-verse", |app, _, cx| app.show_tonight(Page::Verse, cx)),
    ("share-verse-card", |app, w, cx| {
        app.close_overlay(w, cx);
        app.set_paper(ThemeMode::Dark, cx);
        app.select_tab(AppTab::Read, w, cx);
        app.go_to(PassageRef::chapter("JHN", 3), cx);
        app.tap_verse(16, false, cx);
    }),
    ("share-verse-sheet", |app, w, cx| app.share_selection(w, cx)),
    ("share-chapter-title", |app, w, cx| {
        app.close_overlay(w, cx);
        app.state.select_verse(None, false);
        app.go_to(PassageRef::chapter("PSA", 23), cx);
    }),
    ("share-chapter-sheet", |app, w, cx| app.share_chapter(w, cx)),
    ("share-long-chapter", |app, w, cx| {
        app.close_overlay(w, cx);
        app.go_to(PassageRef::chapter("JHN", 3), cx);
    }),
    ("share-long-chapter-sheet", |app, w, cx| app.share_chapter(w, cx)),
    ("share-longest", |app, w, cx| {
        app.close_overlay(w, cx);
        app.go_to(PassageRef::chapter("PSA", 119), cx);
    }),
    ("share-longest-sheet", |app, w, cx| app.share_chapter(w, cx)),
    ("share-daily-page", |app, w, cx| {
        app.close_overlay(w, cx);
        app.select_tab(AppTab::Vespers, w, cx);
        fresh_office(app, 0, 0);
        app.show_tonight(Page::Verse, cx);
    }),
    ("share-daily-sheet", |app, w, cx| app.share_daily(w, cx)),
    ("share-office-prayer", |app, w, cx| {
        app.close_overlay(w, cx);
        app.begin_office(cx);
    }),
    ("share-office-psalm", |app, _, cx| app.advance_office(cx)),
    ("share-library", |app, w, cx| {
        app.state.office_place = None;
        app.open_overlay(Overlay::Settings(SettingsTab::Prayers), w, cx);
        app.show_prayer("glory-be", "eng", cx);
    }),
    ("erased", |app, w, cx| app.erase_everything(w, cx)),
];

fn bundled(id: &str) -> TranslationInfo {
    bundled_translation(id).expect("a bundled translation").info.clone()
}

/// Scrolls as two fingers on a trackpad do, negative for down the page.
fn flick(direction: f32, window: &mut Window, cx: &mut Context<BibleApp>) {
    window.defer(cx, move |window, cx| {
        for (i, speed) in [2.0, 12.0, 30.0, 24.0, 15.0, 8.0, 3.0].into_iter().enumerate() {
            let event = ScrollEvent {
                position: point(px(200.0), px(300.0)),
                delta: ScrollDelta::Pixels(point(px(0.0), px(direction * speed))),
                touch_phase: if i == 0 { TouchPhase::Started } else { TouchPhase::Moved },
                ..Default::default()
            };
            window.dispatch_event(PlatformInput::Scroll(event), cx);
        }
    });
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out_dir = PathBuf::from(args.next().unwrap_or_else(|| "target/visual_verify".into()));
    let only = args.next();
    let size_given: Vec<f32> = args.filter_map(|a| a.parse().ok()).collect();
    std::fs::create_dir_all(&out_dir).expect("create output dir");

    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            cx.spawn(async move |cx| {
                for (name, width, height) in [("desktop", 1280.0, 820.0), ("phone", 390.0, 844.0)] {
                    if only.as_deref().is_some_and(|o| o != name) {
                        continue;
                    }
                    let (width, height) = match size_given[..] {
                        [width, height] => (width, height),
                        _ => (width, height),
                    };
                    let opening = cx.update(|cx| {
                        let options = WindowOptions {
                            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                                None,
                                size(px(width), px(height)),
                                cx,
                            ))),
                            show: false,
                            focus: false,
                            ..Default::default()
                        };
                        cx.open_window(options, |window, cx| cx.new(|cx| BibleApp::new(window, cx)))
                    });
                    let handle = opening.await.expect("open hidden window");
                    let paper = match std::env::var("VESPER_PAPER").as_deref() {
                        Ok("dark") => Some(ThemeMode::Dark),
                        Ok("light") => Some(ThemeMode::Light),
                        Ok("sepia") => Some(ThemeMode::Sepia),
                        _ => None,
                    };
                    let only_steps = std::env::var("VESPER_STEPS").unwrap_or_default();
                    for (i, (step, act)) in STEPS.iter().enumerate() {
                        if !only_steps.split(',').any(|start| step.starts_with(start)) {
                            continue;
                        }
                        handle
                            .update(cx, |app, window, cx| {
                                act(app, window, cx);
                                if let Some(paper) = paper {
                                    app.set_paper(paper, cx);
                                }
                            })
                            .expect("step");
                        // Texts arrive in the background; lists measure on the first frame.
                        let mut image = None;
                        // Pictures of a movement are taken before it ends, and whole
                        // translations have to be downloaded first.
                        let waits = if step.ends_with("midway") {
                            [10, 70]
                        } else if step.starts_with("search") || step.starts_with("missing") {
                            [2500, 340]
                        } else if step.starts_with("share") && step.ends_with("sheet") {
                            [6000, 340]
                        } else {
                            [260, 340]
                        };
                        for wait in waits {
                            cx.background_executor().timer(Duration::from_millis(wait)).await;
                            image = cx
                                .update_window(handle.into(), |_, window, cx| {
                                    let _ = window.draw(cx);
                                    window.render_to_image()
                                })
                                .ok();
                        }
                        match image {
                            Some(Ok(image)) => image
                                .save(out_dir.join(format!("{name}-{i:02}-{step}.png")))
                                .expect("save picture"),
                            other => eprintln!("{name} {step}: {:?}", other.map(|r| r.map(|_| ()))),
                        }
                    }
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}
