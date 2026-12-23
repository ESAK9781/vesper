//! Draws the main screens in a hidden window and saves them as pictures.
//! Set VESPER_DATA_DIR so that your own notes and progress stay out of it:
//!
//!     VESPER_DATA_DIR=/tmp/vesper cargo run --example visual_verify -- out [desktop|phone] [width height]
//!
//! With VISUAL_STEPS=settings,memorize only steps with these words are drawn.

use bible_app::bible_api::bundled::bundled_translation;
use bible_app::models::{AppTab, PassageRef, TranslationInfo};
use bible_app::parallel::ParallelMode;
use bible_app::state::{Overlay, SettingsTab};
use bible_app::theme::ThemeMode;
use bible_app::ui::BibleApp;
use bible_app::ui::memorize_session::PracticeStage;
use bible_app::ui::text_input::InputEvent;
use gpui::{
    App, AppContext, Bounds, Context, QuitMode, Window, WindowBounds, WindowOptions, px, size,
};
use std::path::PathBuf;
use std::time::Duration;

type Step = (&'static str, fn(&mut BibleApp, &mut Window, &mut Context<BibleApp>));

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
    ("first-letter", |app, _, cx| {
        app.state.start_daily_memorize_session();
        app.state.practice_select_stage(PracticeStage::FirstLetter);
        for letter in "ofw".chars() {
            app.state.practice_handle_first_letter_char(letter);
        }
        cx.notify();
    }),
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
    let wanted = std::env::var("VISUAL_STEPS").unwrap_or_default();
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
                        if !wanted.split(',').any(|w| step.contains(w)) {
                            continue;
                        }
                        // Texts arrive in the background; lists measure on the first frame.
                        let mut image = None;
                        for wait in [260, 340] {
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
