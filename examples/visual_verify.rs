//! Draws the main screens in a hidden window and saves them as pictures.
//! Set VESPER_DATA_DIR so that your own notes and progress stay out of it:
//!
//!     VESPER_DATA_DIR=/tmp/vesper cargo run --example visual_verify -- out [desktop|phone] [width height]
//!
//! VESPER_STEPS=vespers,office keeps only pictures whose names begin so, and
//! VESPER_PAPER=light, sepia or dark draws them on that paper.

use bible_app::models::{AppTab, PassageRef};
use bible_app::parallel::ParallelMode;
use bible_app::state::{Overlay, SettingsTab};
use bible_app::theme::ThemeMode;
use bible_app::ui::BibleApp;
use bible_app::ui::memorize_session::PracticeStage;
use bible_app::ui::pager::Page;
use bible_app::ui::text_input::InputEvent;
use gpui::{
    App, AppContext, Bounds, Context, PlatformInput, QuitMode, ScrollDelta, ScrollEvent, TouchPhase,
    Window, WindowBounds, WindowOptions, point, px, size,
};
use std::path::PathBuf;
use std::time::Duration;

type Step = (&'static str, fn(&mut BibleApp, &mut Window, &mut Context<BibleApp>));

const STEPS: &[Step] = &[
    ("read", |_, _, _| {}),
    ("verse", |app, _, cx| app.tap_verse(3, false, cx)),
    ("parallel", |app, w, cx| {
        app.state.select_verse(None, false);
        app.toggle_parallel(w, cx);
    }),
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
        app.state.hide_tab_labels = false;
        let latin = app.state.catalog_translations.iter().find(|t| t.id == "lat_clv").cloned();
        app.choose_daily_translation(latin, w, cx);
        app.close_overlay(w, cx);
    }),
    ("daily-choice", |app, w, cx| {
        app.open_overlay(Overlay::Translations, w, cx);
        app.pick_daily(cx);
    }),
    ("vespers-settings", |app, w, cx| app.open_overlay(Overlay::Settings(SettingsTab::Vespers), w, cx)),
    ("vespers-again", |app, w, cx| app.close_overlay(w, cx)),
    ("vespers-midway", |_, w, cx| flick(-1.0, w, cx)),
    ("vespers-schedule", |_, _, cx| cx.notify()),
    ("vespers-back", |_, w, cx| flick(1.0, w, cx)),
    ("daily-chapter", |app, _, cx| app.open_daily_chapter(cx)),
    ("office-1", |app, _, cx| {
        app.state.add_builtin_prayer_by_catalog_id("glory-be::eng");
        app.state.toast_message = None;
        app.state.vespers.settings.toggle_prayer("lords-prayer", "lat");
        let (today, due) = (app.state.vespers.today.as_ref().map(|t| t.date), app.state.due_count());
        app.state.vespers.rearrange(today.expect("arranged"), due);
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
    ("prayers", |app, _, cx| {
        app.state.prayer_picker_open = true;
        cx.notify();
    }),
    ("first-letter", |app, _, cx| {
        app.state.prayer_picker_open = false;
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
];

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
                        // Pictures of a movement are taken before it ends.
                        let waits = if step.ends_with("midway") { [10, 70] } else { [260, 340] };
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
