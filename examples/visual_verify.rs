use bible_app::commentary::offline_preview;
use bible_app::models::{AppTab, PassageRef};
use bible_app::theme::{HighlightColor, ThemeMode};
use bible_app::ui::BibleApp;
use bible_app::ui::memorize_session::PracticeStage;
use gpui::{
    App, AppContext, Bounds, QuitMode, WindowBounds, WindowOptions, px, size,
};
use std::path::PathBuf;

fn main() {
    let out_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/visual_verify"));
    std::fs::create_dir_all(&out_dir).expect("create output dir");

    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(1200.0), px(780.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                show: false,
                focus: false,
                ..Default::default()
            };

            let opening = cx.open_window(options, |_window, cx| cx.new(BibleApp::new));
            cx.spawn(async move |cx| {
                let handle = match opening.await {
                    Ok(h) => h,
                    Err(err) => {
                        eprintln!("failed to open hidden window: {err:?}");
                        let _ = cx.update(|cx| cx.quit());
                        return;
                    }
                };

                // Helper to draw a fresh frame on the hidden window and capture PNG
                async fn capture(
                    cx: &mut gpui::AsyncApp,
                    handle: gpui::WindowHandle<BibleApp>,
                    path: PathBuf,
                ) {
                    let res = cx.update_window(handle.into(), |_, window, cx| {
                        let _ = window.draw(cx);
                        window.render_to_image()
                    });
                    match res {
                        Ok(Ok(img)) => {
                            img.save(&path).expect("save png");
                            println!("Saved {}", path.display());
                        }
                        Ok(Err(e)) => eprintln!("render_to_image error for {}: {e:?}", path.display()),
                        Err(e) => eprintln!("window update error for {}: {e:?}", path.display()),
                    }
                }

                // 1. Default Read View (Light Theme, Genesis 1 BSB)
                capture(cx, handle, out_dir.join("01_read_light.png")).await;

                // 2. Read View with Highlighted Verse, Action Bar & Commentary Panel open
                let _ = handle.update(cx, |app, _w, cx| {
                    app.state.select_verse(Some(1), false);
                    app.state
                        .study
                        .set_highlight(&PassageRef::verse("GEN", 1, 1), HighlightColor::Gold);
                    app.state.loaded_commentary = offline_preview("GEN", 1);
                    app.open_commentary_for_selection(cx);
                    app.snap_animations();
                    cx.notify();
                });
                capture(cx, handle, out_dir.join("02_read_commentary.png")).await;

                // 3. Dark Theme + Latin Vulgate (John 1)
                let _ = handle.update(cx, |app, _w, cx| {
                    app.state.set_theme_mode(ThemeMode::Dark);
                    let _ = app.state.bible_repo.switch_translation("lat_clv");
                    let _ = app.state.navigate_to(PassageRef::chapter("JHN", 1));
                    app.state.select_verse(Some(1), false);
                    app.state.loaded_commentary = offline_preview("JHN", 1);
                    cx.notify();
                });
                capture(cx, handle, out_dir.join("03_read_dark_latin.png")).await;

                // 4. Translation Library Modal (Light theme)
                let _ = handle.update(cx, |app, _w, cx| {
                    app.state.set_theme_mode(ThemeMode::Light);
                    app.state.commentary_open = false;
                    app.snap_animations();
                    app.state.library_open = true;
                    cx.notify();
                });
                capture(cx, handle, out_dir.join("04_library_modal.png")).await;

                // 5. Quick Search Modal (Cmd+K)
                let _ = handle.update(cx, |app, _w, cx| {
                    app.state.library_open = false;
                    app.state.search_open = true;
                    app.state.search_query = "John 3:16".into();
                    cx.notify();
                });
                capture(cx, handle, out_dir.join("05_search_modal.png")).await;

                // 6. Memorize Dashboard
                let _ = handle.update(cx, |app, _w, cx| {
                    app.state.search_open = false;
                    app.state.active_tab = AppTab::Memorize;
                    cx.notify();
                });
                capture(cx, handle, out_dir.join("06_memorize_dashboard.png")).await;

                // 7. Common Prayers Picker
                let _ = handle.update(cx, |app, _w, cx| {
                    app.state.prayer_picker_open = true;
                    cx.notify();
                });
                capture(cx, handle, out_dir.join("07_prayer_picker.png")).await;

                // 8. Active Memorize Session — First-Letter Recall
                let _ = handle.update(cx, |app, _w, cx| {
                    app.state.prayer_picker_open = false;
                    app.state.start_daily_memorize_session();
                    app.state.practice_select_stage(PracticeStage::FirstLetter);
                    // Simulate typing the first 3 letters so we see revealed words + active slot
                    app.state.practice_handle_first_letter_char('o');
                    app.state.practice_handle_first_letter_char('f');
                    app.state.practice_handle_first_letter_char('w');
                    cx.notify();
                });
                capture(cx, handle, out_dir.join("08_memorize_first_letter.png")).await;

                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
        });
}
