//! Draws the main screens in a hidden window and saves them as pictures.
//! Set VESPER_DATA_DIR so that your own notes and progress stay out of it:
//!
//!     VESPER_DATA_DIR=/tmp/vesper cargo run --example visual_verify -- out [desktop|phone] [width height]

use bible_app::bible_api::bundled::bundled_translation;
use bible_app::memorize::add_verse_to_deck;
use bible_app::models::{AppTab, LanguageCode, PassageRef, Testament, TranslationInfo};
use bible_app::parallel::ParallelMode;
use bible_app::state::{ActiveExercise, Overlay, SettingsTab};
use bible_app::theme::ThemeMode;
use bible_app::ui::BibleApp;
use bible_app::ui::memorize_session::{PracticeAction, PracticeStage};
use bible_app::ui::text_input::InputEvent;
use gpui::{
    App, AppContext, Bounds, Context, QuitMode, Window, WindowBounds, WindowOptions, px, size,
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
        ("GEN", 1, 1, "בראשית 1:1", "hbo", "בְּרֵאשִׁית בָּרָא אֱלֹהִים אֵת הַשָּׁמַיִם וְאֵת הָאָרֶץ׃"),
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
                pick(ex.options().iter().map(|&i| i == ex.placed.len()).collect())
            }
            ActiveExercise::ReferenceQuiz(ex) => {
                pick((0..4).map(|i| i == ex.question.correct_index).collect())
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

const STEPS: &[Step] = &[
    ("read", |_, _, _| {}),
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
    ("search-lent-words", |app, w, cx| app.search_for("almsgiving", w, cx)),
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
    ("settings-prayer", |app, _, cx| app.open_prayer("lords-prayer", "eng", cx)),
    ("settings-prayer-latin", |app, _, cx| {
        app.set_paper(ThemeMode::Light, cx);
        app.open_prayer("nicene-creed", "lat", cx);
    }),
    ("settings-data", |app, w, cx| app.open_overlay(Overlay::Settings(SettingsTab::Data), w, cx)),
    ("settings-data-confirm", |app, _, cx| {
        app.set_paper(ThemeMode::Dark, cx);
        app.ask_to_erase(cx);
    }),
    ("search", |app, w, cx| {
        app.open_overlay(Overlay::Search, w, cx);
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
    ("office-1", |app, w, cx| {
        app.close_overlay(w, cx);
        app.begin_office(cx);
    }),
    ("office-2", |app, _, cx| app.advance_office(cx)),
    ("office-3", |app, _, cx| app.advance_office(cx)),
    ("office-4", |app, _, cx| app.advance_office(cx)),
    ("office-5", |app, _, cx| app.advance_office(cx)),
    ("office-6", |app, _, cx| app.advance_office(cx)),
    ("memorize", |app, w, cx| app.select_tab(AppTab::Memorize, w, cx)),
    ("memorize-deck", |app, _, cx| {
        app.state.memorize_prayer("lords-prayer", "eng");
        cx.notify();
    }),
    ("practice-read", |app, w, cx| {
        app.set_paper(ThemeMode::Light, cx);
        app.close_overlay(w, cx);
        fill_deck(app);
        app.state.start_practice_single_item("prayer/lords-prayer/eng");
        cx.notify();
    }),
    ("practice-blanks", |app, _, cx| app.practice_act(PracticeAction::Next, cx)),
    ("practice-blanks-right", |app, _, cx| answer(app, true, 3, cx)),
    ("practice-blanks-wrong", |app, _, cx| answer(app, false, 1, cx)),
    ("practice-blanks-result", |app, _, cx| answer(app, true, 99, cx)),
    ("practice-phrases", |app, _, cx| {
        app.state.start_practice_single_item("verse/JHN:3:16/eng");
        app.practice_act(PracticeAction::Stage(PracticeStage::PhraseOrder), cx);
    }),
    ("practice-phrases-wrong", |app, _, cx| {
        answer(app, true, 2, cx);
        answer(app, false, 1, cx);
    }),
    ("practice-phrases-dark", |app, _, cx| app.set_paper(ThemeMode::Dark, cx)),
    ("practice-phrases-result", |app, _, cx| answer(app, true, 99, cx)),
    ("practice-letters", |app, _, cx| {
        app.state.start_practice_single_item("prayer/lords-prayer/eng");
        app.practice_act(PracticeAction::Stage(PracticeStage::FirstLetter), cx);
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
        app.practice_act(PracticeAction::Stage(PracticeStage::FirstLetter), cx);
        answer(app, true, 3, cx);
    }),
    ("practice-blanks-hebrew", |app, _, cx| {
        app.state.start_practice_single_item("verse/GEN:1:1/hbo");
        app.practice_act(PracticeAction::Next, cx);
        answer(app, true, 1, cx);
    }),
    ("practice-quiz", |app, _, cx| {
        app.state.start_practice_single_item("verse/PSA:23:1/eng");
        app.practice_act(PracticeAction::Stage(PracticeStage::ReferenceQuiz), cx);
    }),
    ("practice-quiz-wrong", |app, _, cx| answer(app, false, 1, cx)),
    ("practice-quiz-wrong-dark", |app, _, cx| app.set_paper(ThemeMode::Dark, cx)),
    ("practice-quiz-long", |app, _, cx| {
        app.state.start_practice_single_item("prayer/lords-prayer/eng");
        app.practice_act(PracticeAction::Stage(PracticeStage::ReferenceQuiz), cx);
    }),
    ("practice-quiz-right", |app, _, cx| answer(app, true, 1, cx)),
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
    ("erased", |app, w, cx| app.erase_everything(w, cx)),
];

fn bundled(id: &str) -> TranslationInfo {
    bundled_translation(id).expect("a bundled translation").info.clone()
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
                    for (i, (step, act)) in STEPS.iter().enumerate() {
                        handle.update(cx, |app, window, cx| act(app, window, cx)).expect("step");
                        // Texts arrive in the background; lists measure on the first frame.
                        let mut image = None;
                        // Whole translations have to be downloaded first.
                        let first = if step.starts_with("search") || step.starts_with("missing") { 2500 } else { 260 };
                        for wait in [first, 340] {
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
