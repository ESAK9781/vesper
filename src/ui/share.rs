//! Sharing and keeping what is read: the sheet for it, and the small buttons
//! that open it.
//!
//! The files are made as soon as the sheet opens. A browser shares only in the
//! moment of a tap, so nothing may be left to do by then.

use crate::export::{self, File, Kind, Paper, Piece, Setting};
use crate::memorize::prayers::BuiltinPrayer;
use crate::models::{Chapter, TranslationInfo, Verse};
use crate::platform::share::{Outcome, Way, way};
use crate::state::Overlay;
use crate::theme::ReadingStyle;
use crate::ui::BibleApp;
use crate::ui::kit::{ButtonLook, Icon, Layout, Sheet, icon};
use crate::ui::paintings::on_painting;
use gpui::{
    AnyElement, ClickEvent, Context, Div, Image, ImageFormat, IntoElement, ObjectFit, ParentElement,
    Stateful, Styled, Window, div, img, prelude::*, px,
};
use std::sync::Arc;

/// Files of one kind, while they are made and after.
#[derive(Clone, Default)]
enum Made {
    #[default]
    Coming,
    Ready(Arc<Vec<File>>),
    /// More pictures than anybody wants.
    TooLong,
    Failed,
}

impl Made {
    fn files(&self) -> Option<Arc<Vec<File>>> {
        match self {
            Self::Ready(files) => Some(files.clone()),
            _ => None,
        }
    }
}

pub struct Sharing {
    title: String,
    /// Tells the sheet that is open from one closed in the meantime.
    turn: u64,
    /// What was open when it was asked for, and comes back afterwards.
    pub(super) over: Option<Overlay>,
    /// The first picture and its width for a height of 1.
    preview: Option<(Arc<Image>, f32)>,
    pictures: Made,
    pdf: Made,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wish {
    Share,
    Keep,
}

impl BibleApp {
    // ------------------------------------------------------- What is shared

    fn setting(&self, chapter: &Chapter, several: bool) -> Setting {
        let typography = self.state.typography;
        Setting {
            numerals: several && typography.style != ReadingStyle::ReadersPure,
            red_letters: typography.red_letter,
            by_verse: typography.style == ReadingStyle::VerseByVerse,
            psalm: chapter.book_id == "PSA",
        }
    }

    fn piece(&self, title: String, chapter: &Chapter, verses: &[Verse], from: &TranslationInfo) -> Piece {
        let style = self.state.typography.style;
        Piece {
            title,
            source: from.name.clone(),
            code: from.code.clone(),
            blocks: Piece::verses(verses, self.setting(chapter, verses.len() > 1)),
            initial: !matches!(style, ReadingStyle::ClassicParagraph | ReadingStyle::VerseByVerse),
            typeface: self.state.typography.font.into(),
            ..Piece::default()
        }
    }

    /// The chapter on screen, or the part of it that belongs to the office.
    pub fn share_chapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chapter) = self.state.current_chapter() else { return };
        let portion = self.office_portion();
        let verses = &chapter.verses[portion.clone().unwrap_or(0..chapter.verses.len())];
        let (Some(first), Some(last)) = (verses.first(), verses.last()) else { return };
        let place = format!("{} {}", chapter.book_name, chapter.number);
        let title = match portion {
            None => place,
            Some(_) if first.number == last.number => format!("{place}:{}", first.number),
            Some(_) => format!("{place}:{}–{}", first.number, last.number),
        };
        let mut piece = self.piece(title, chapter, verses, self.state.shown_translation());
        piece.subtitle = chapter.subtitle.clone().filter(|_| first.number <= 1);
        self.open_share(piece, window, cx);
    }

    pub fn share_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(picked) = self.state.picked() else { return };
        let Some((start, end)) = picked.passage.selected_range() else { return };
        let verses: Vec<Verse> =
            picked.chapter.verses.iter().filter(|v| (start..=end).contains(&v.number)).cloned().collect();
        if verses.is_empty() {
            return;
        }
        let mut piece = self.piece(picked.title(), picked.chapter, &verses, picked.translation);
        piece.saying = true;
        self.open_share(piece, window, cx);
    }

    pub fn share_daily(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(daily) = &self.daily else { return };
        let piece = Piece {
            title: daily.label.clone(),
            source: daily.source.clone(),
            blocks: Piece::prose(&daily.text),
            saying: true,
            typeface: self.state.typography.font.into(),
            // Without its painting, if that has not arrived.
            backing: self.backdrop.as_ref().and_then(|b| b.backing()),
            ..Piece::default()
        };
        self.open_share(piece, window, cx);
    }

    pub fn share_prayer(&mut self, prayer: &BuiltinPrayer, window: &mut Window, cx: &mut Context<Self>) {
        let piece = Piece {
            title: prayer.title.into(),
            source: prayer.subtitle.into(),
            blocks: Piece::prose(prayer.text),
            initial: true,
            typeface: self.state.typography.font.into(),
            ..Piece::default()
        };
        self.open_share(piece, window, cx);
    }

    // ----------------------------------------------------- Making the files

    fn open_share(&mut self, piece: Piece, window: &mut Window, cx: &mut Context<Self>) {
        self.share_turn += 1;
        let turn = self.share_turn;
        self.sharing = Some(Sharing {
            title: piece.title.clone(),
            turn,
            over: self.state.overlay,
            preview: None,
            pictures: Made::Coming,
            pdf: Made::Coming,
        });
        self.open_overlay(Overlay::Share, window, cx);
        let paper = Paper::of(self.state.theme.mode);
        let away = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let piece = Arc::new(piece);
            // Changes the sheet, and says whether it is still the one on screen.
            let mut tell = |change: Box<dyn FnOnce(&mut Sharing)>| {
                this.update(cx, |app, cx| {
                    let Some(sharing) = app.sharing.as_mut().filter(|s| s.turn == turn) else { return false };
                    change(sharing);
                    cx.notify();
                    true
                })
                .unwrap_or(false)
            };
            let gathered = {
                let piece = piece.clone();
                #[cfg(target_family = "wasm")]
                {
                    export::gather(&piece).await
                }
                #[cfg(not(target_family = "wasm"))]
                {
                    away.spawn(async move { export::gather(&piece).await }).await
                }
            };
            let fonts = match gathered {
                Ok(fonts) => Arc::new(fonts),
                Err(err) => {
                    log::warn!("no typeface to set a page in: {err:#}");
                    tell(Box::new(|s| (s.pictures, s.pdf) = (Made::Failed, Made::Failed)));
                    return;
                }
            };
            // One page after another, so that a browser can draw in between.
            let set = {
                let (piece, fonts) = (piece.clone(), fonts.clone());
                away.spawn(async move { export::pictures(&piece, &fonts, paper).map(Arc::new) }).await
            };
            let mut files = Vec::new();
            let mut whole = set.is_some();
            let count = set.as_ref().map_or(0, |pages| pages.len());
            for i in 0..count {
                let (piece, fonts, pages) = (piece.clone(), fonts.clone(), set.clone().expect("counted"));
                let shape = pages[i].width / pages[i].height;
                match away.spawn(async move { export::picture(&piece, &fonts, &pages, i) }).await {
                    Ok(file) => {
                        let image = Arc::new(Image::from_bytes(ImageFormat::Png, file.bytes.clone()));
                        files.push(file);
                        if !tell(Box::new(move |s| {
                            s.preview.get_or_insert((image, shape));
                        })) {
                            return;
                        }
                    }
                    Err(err) => {
                        log::warn!("no picture: {err:#}");
                        whole = false;
                        break;
                    }
                }
            }
            let pictures = match (whole, count) {
                (true, _) => Made::Ready(Arc::new(files)),
                (false, 0) => Made::TooLong,
                (false, _) => Made::Failed,
            };
            if !tell(Box::new(move |s| s.pictures = pictures)) {
                return;
            }
            let pdf = away.spawn(async move { export::pdf(&piece, &fonts) }).await;
            let pdf = match pdf {
                Ok(file) => Made::Ready(Arc::new(vec![file])),
                Err(err) => {
                    log::warn!("no PDF: {err:#}");
                    Made::Failed
                }
            };
            tell(Box::new(move |s| s.pdf = pdf));
        })
        .detach();
    }

    // ---------------------------------------------------------- Passing on

    fn pass_on(&mut self, wish: Wish, kind: Kind, cx: &mut Context<Self>) {
        let Some(sharing) = &self.sharing else { return };
        let made = if kind == Kind::Pdf { &sharing.pdf } else { &sharing.pictures };
        let Some(files) = made.files() else { return };
        let turn = sharing.turn;
        if wish == Wish::Share && !crate::platform::IS_WEB && way(kind) == Way::Copy {
            if let Some(file) = files.first() {
                let image = Image::from_bytes(ImageFormat::Png, file.bytes.clone());
                cx.write_to_clipboard(gpui::ClipboardItem::new_image(&image));
                self.passed_on(turn, Outcome::Copied, cx);
            }
            return;
        }
        #[cfg(target_family = "wasm")]
        {
            use crate::platform::share::{save, share};
            // Called now, in the reader's tap; only the answer is waited for.
            let answer = match wish {
                Wish::Share => futures::future::Either::Left(share(&files)),
                Wish::Keep => futures::future::Either::Right(save(&files)),
            };
            cx.spawn(async move |this, cx| {
                let outcome = answer.await;
                let _ = this.update(cx, |app, cx| app.passed_on(turn, outcome, cx));
            })
            .detach();
        }
        #[cfg(not(target_family = "wasm"))]
        cx.spawn(async move |this, cx| {
            let outcome = match wish {
                Wish::Share => crate::platform::share::share(files.to_vec()).await,
                Wish::Keep => keep(&files, cx).await,
            };
            let _ = this.update(cx, |app, cx| app.passed_on(turn, outcome, cx));
        })
        .detach();
    }

    fn passed_on(&mut self, turn: u64, outcome: Outcome, cx: &mut Context<Self>) {
        match &outcome {
            Outcome::Left => return,
            Outcome::Shared => {}
            Outcome::Copied => self.toast("Copied the picture", cx),
            Outcome::Saved { place } if place.is_empty() => self.toast("Saved", cx),
            Outcome::Saved { place } => self.toast(format!("Saved to {place}"), cx),
            Outcome::Failed => return self.toast("That didn’t work. Try it once more.", cx),
        }
        // Its work is done, unless another has been opened.
        if self.state.overlay == Some(Overlay::Share) && self.sharing.as_ref().is_some_and(|s| s.turn == turn) {
            self.state.overlay = self.sharing.take().and_then(|s| s.over);
        }
        cx.notify();
    }

    // ------------------------------------------------------------ The sheet

    pub(super) fn render_share(&mut self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.state.theme;
        let (title, preview, pictures, pdf) = match &self.sharing {
            Some(s) => (s.title.clone(), s.preview.clone(), s.pictures.clone(), s.pdf.clone()),
            None => Default::default(),
        };
        let count = pictures.files().map_or(1, |files| files.len());
        let too_long = matches!(pictures, Made::TooLong);
        let note = match (&pictures, &pdf) {
            (Made::Failed, _) | (_, Made::Failed) => {
                Some("The pages couldn’t be made. Are you online?".to_string())
            }
            (Made::TooLong, _) => Some("Too long for pictures. The PDF has all of it.".to_string()),
            _ if count > 1 => Some(format!("The first of {count} pictures")),
            _ => None,
        };

        let room = f32::from(layout.insets.top + layout.insets.bottom);
        let high = ((layout.height - room) * if layout.short() { 0.46 } else { 0.5 }).clamp(150.0, 440.0);
        let shape = preview.as_ref().map_or(0.8, |(_, shape)| *shape);
        let inner = if layout.phone { layout.width - 40.0 } else { 356.0 };
        let wide = (high * shape).min(inner);
        let picture = div()
            .w(px(wide))
            .h(px(wide / shape))
            .rounded(px(8.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg_app)
            .overflow_hidden()
            .children(preview.map(|(image, _)| img(image).size_full().object_fit(ObjectFit::Contain).rounded(px(7.0))));

        let share = |kind| way(kind);
        let row = |wish: Wish, usual: Kind, cx: &mut Context<Self>| {
            let kinds = if too_long { vec![Kind::Pdf] } else { vec![usual, other(usual)] };
            let kinds: Vec<Kind> = kinds
                .into_iter()
                .filter(|kind| match (wish, share(*kind)) {
                    (Wish::Keep, _) | (_, Way::Menu) => true,
                    // One picture can be copied, but not several.
                    (Wish::Share, Way::Copy) => count == 1,
                    (Wish::Share, Way::None) => false,
                })
                .collect();
            let buttons: Vec<AnyElement> = kinds
                .iter()
                .enumerate()
                .map(|(i, kind)| {
                    let kind = *kind;
                    let ready = if kind == Kind::Pdf { pdf.files() } else { pictures.files() }.is_some();
                    let what = match (kind, count) {
                        (Kind::Pdf, _) => "PDF",
                        (Kind::Picture, 1) => "image",
                        (Kind::Picture, _) => "images",
                    };
                    let verb = match (wish, share(kind)) {
                        (Wish::Keep, _) => "Download",
                        (Wish::Share, Way::Copy) => "Copy",
                        (Wish::Share, _) => "Share",
                    };
                    let id = match (wish, kind) {
                        (Wish::Share, Kind::Picture) => "share-picture",
                        (Wish::Share, Kind::Pdf) => "share-pdf",
                        (Wish::Keep, Kind::Picture) => "keep-picture",
                        (Wish::Keep, Kind::Pdf) => "keep-pdf",
                    };
                    let main = i == 0;
                    let red = main && wish == Wish::Share;
                    let glyph = match verb {
                        "Download" => Icon::Download,
                        "Copy" => Icon::Copy,
                        _ => Icon::Share,
                    };
                    let color = if red { theme.on_rubric() } else { theme.text_secondary };
                    div()
                        .id(id)
                        .debug_selector(|| id.into())
                        .aria_label(format!("{verb} {what}"))
                        .h(px(if layout.phone { 48.0 } else { 40.0 }))
                        .rounded(px(10.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(8.0))
                        .text_size(px(if layout.phone { 17.0 } else { 15.0 }))
                        .map(|d| if main { d.flex_1() } else { d.w(px(104.0)).flex_shrink_0() })
                        .map(|d| if red { d.primary_look(theme) } else { d.quiet_look(theme) })
                        .when(main, |d| d.child(icon(glyph, 18.0, color)).child(format!("{verb} {what}")))
                        .when(!main, |d| d.child(format!("or {what}")))
                        .when(!ready, |d| d.opacity(0.45).cursor_default())
                        .when(ready, |d| {
                            d.on_click(cx.listener(move |app, _: &ClickEvent, _, cx| app.pass_on(wish, kind, cx)))
                        })
                        .into_any_element()
                })
                .collect();
            (!buttons.is_empty()).then(|| div().w_full().flex().gap(px(8.0)).children(buttons))
        };
        let (sharing, keeping) = (row(Wish::Share, Kind::Picture, cx), row(Wish::Keep, Kind::Pdf, cx));

        let body = div()
            .id("share-body")
            .min_h_0()
            .overflow_y_scroll()
            .px(px(if layout.phone { 20.0 } else { 22.0 }))
            .pt(px(4.0))
            .pb(px(if layout.short() { 14.0 } else { 20.0 }))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.0))
            .when(!too_long, |d| d.child(picture))
            .children(note.map(|note| {
                div().text_center().text_size(layout.small_text()).text_color(theme.text_muted).child(note)
            }))
            .child(div().w_full().flex().flex_col().gap(px(8.0)).children(sharing).children(keeping));
        Sheet { id: "share-sheet", title: title.into(), width: 400.0, tall: false, leading: None }
            .render(body, layout, theme, cx)
    }

    // -------------------------------------------------------- Ways into it

    /// Beside the title of a chapter and at its end.
    pub(super) fn share_chapter_button(&self, id: &'static str, layout: Layout, cx: &mut Context<Self>) -> Stateful<Div> {
        self.share_button(id, layout).on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            app.share_chapter(window, cx);
        }))
    }

    /// After the words that say where a prayer is from.
    pub(super) fn share_prayer_button(
        &self,
        prayer: &'static BuiltinPrayer,
        layout: Layout,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.share_button("share-prayer", layout).on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            app.share_prayer(prayer, window, cx);
        }))
    }

    fn share_button(&self, id: &'static str, layout: Layout) -> Stateful<Div> {
        let theme = self.state.theme;
        div()
            .id(id)
            .debug_selector(|| id.into())
            .aria_label("Share or download")
            .size(layout.target())
            .flex_shrink_0()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.bg(theme.bg_surface_hover))
            .child(icon(Icon::Share, 18.0, theme.text_muted))
    }

    /// Beside the place of the verse of the day.
    pub(super) fn share_daily_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("share-daily")
            .debug_selector(|| "share-daily".into())
            .aria_label("Share or download")
            .size(px(44.0))
            .flex_shrink_0()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(on_painting().opacity(0.14)))
            .child(icon(Icon::Share, 18.0, on_painting().opacity(0.85)))
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| app.share_daily(window, cx)))
    }
}

fn other(kind: Kind) -> Kind {
    match kind {
        Kind::Picture => Kind::Pdf,
        Kind::Pdf => Kind::Picture,
    }
}

/// Asks where to: for one file its place and name, for several a folder.
#[cfg(not(target_family = "wasm"))]
async fn keep(files: &[File], cx: &mut gpui::AsyncApp) -> Outcome {
    use crate::platform::share::write_all;
    let folder = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_else(std::env::temp_dir);
    let done = match files {
        [file] => match cx.update(|cx| cx.prompt_for_new_path(&folder, Some(&file.name))).await {
            Ok(Ok(Some(path))) => std::fs::write(path, &file.bytes),
            Ok(Ok(None)) => return Outcome::Left,
            // Some Linux desktops have no such dialog.
            _ => match write_all(&folder, files) {
                Ok(_) => return Outcome::Saved { place: "your downloads".into() },
                Err(err) => Err(err),
            },
        },
        _ => {
            let options = gpui::PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some("Save here".into()),
            };
            match cx.update(|cx| cx.prompt_for_paths(options)).await {
                Ok(Ok(Some(paths))) => write_all(paths.first().unwrap_or(&folder), files).map(|_| ()),
                Ok(Ok(None)) => return Outcome::Left,
                _ => match write_all(&folder, files) {
                    Ok(_) => return Outcome::Saved { place: "your downloads".into() },
                    Err(err) => Err(err),
                },
            }
        }
    };
    match done {
        Ok(()) => Outcome::Saved { place: String::new() },
        Err(err) => {
            log::warn!("could not save: {err}");
            Outcome::Failed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vespers::prayer_by_key;
    use crate::state::SettingsTab;
    use gpui::{Modifiers, TestAppContext, size};

    /// At every size the sheet shows its four buttons whole, and closing it
    /// leads back to where it was opened.
    #[gpui::test]
    fn the_sheet_fits_and_leads_back(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (app, cx) = cx.add_window_view(BibleApp::new);
        let library = Overlay::Settings(SettingsTab::Prayers);
        for (width, height) in [(320.0, 548.0), (375.0, 647.0), (1280.0, 820.0)] {
            cx.simulate_resize(size(px(width), px(height)));
            app.update_in(cx, |app, window, cx| {
                app.open_overlay(library, window, cx);
                app.share_prayer(prayer_by_key("lords-prayer::eng").unwrap(), window, cx);
            });
            cx.run_until_parked();
            app.read_with(cx, |app, _| {
                let sharing = app.sharing.as_ref().unwrap();
                assert_eq!(sharing.pictures.files().unwrap().len(), 1);
                assert_eq!(sharing.pdf.files().unwrap().len(), 1);
            });
            // It has to have slid in.
            for _ in 0..2 {
                cx.update(|window, cx| {
                    window.refresh();
                    let _ = window.draw(cx);
                });
                cx.executor().advance_clock(std::time::Duration::from_millis(260));
            }
            cx.run_until_parked();
            let mut ids = vec!["keep-pdf", "keep-picture"];
            if way(Kind::Picture) == Way::Menu {
                ids.extend(["share-picture", "share-pdf"]);
            }
            for id in ids {
                let place = cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} at {width}"));
                assert!(f32::from(place.left()) >= 0.0 && f32::from(place.right()) <= width, "{id} at {width}: {place:?}");
                assert!(f32::from(place.bottom()) <= height, "{id} at {width}: {place:?}");
                assert!(f32::from(place.size.height) >= if width < 700.0 { 44.0 } else { 36.0 }, "{id} at {width}: {place:?}");
            }
            app.update_in(cx, |app, window, cx| app.close_overlay(window, cx));
            app.read_with(cx, |app, _| assert_eq!(app.state.overlay, Some(library)));
            app.update_in(cx, |app, window, cx| app.close_overlay(window, cx));
            app.read_with(cx, |app, _| assert_eq!(app.state.overlay, None));
        }
    }

    /// The button on the verse card opens the sheet for the verse chosen.
    #[gpui::test]
    fn the_verse_card_shares_its_verse(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let (app, cx) = cx.add_window_view(BibleApp::new);
        cx.simulate_resize(size(px(320.0), px(548.0)));
        app.update_in(cx, |app, window, cx| {
            app.select_tab(crate::models::AppTab::Read, window, cx);
            app.go_to(crate::models::PassageRef::chapter("JHN", 3), cx);
        });
        cx.run_until_parked();
        app.update_in(cx, |app, _, cx| app.tap_verse(16, false, cx));
        cx.run_until_parked();
        let button = cx.debug_bounds("share-verses").expect("the button");
        assert!(f32::from(button.right()) <= 320.0);
        cx.simulate_click(button.center(), Modifiers::default());
        app.read_with(cx, |app, _| {
            assert_eq!(app.state.overlay, Some(Overlay::Share));
            assert_eq!(app.sharing.as_ref().unwrap().title, "John 3:16");
        });
    }
}
