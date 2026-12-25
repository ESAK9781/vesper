//! Landscapes set behind the verse of the day. See assets/paintings/README.md.

use crate::ui::BibleApp;
use chrono::{Datelike, NaiveDate};
use gpui::{
    Context, Hsla, Image, ImageFormat, IntoElement, ObjectFit, ParentElement, Pixels, Styled, div,
    img, linear_color_stop, linear_gradient, prelude::*, rgb,
};
use std::sync::Arc;

pub struct Painting {
    file: &'static str,
    pub credit: &'static str,
    #[cfg(not(target_family = "wasm"))]
    bytes: &'static [u8],
}

macro_rules! paintings {
    ($($file:literal: $credit:literal,)*) => {
        &[$(Painting {
            file: concat!($file, ".webp"),
            credit: $credit,
            #[cfg(not(target_family = "wasm"))]
            bytes: include_bytes!(concat!("../../assets/paintings/", $file, ".webp")),
        },)*]
    };
}

static PAINTINGS: &[Painting] = paintings! {
    "twilight": "Frederic Edwin Church, Twilight in the Wilderness",
    "white-mountains": "John Frederick Kensett, An October Day in the White Mountains",
    "point-judith": "Martin Johnson Heade, Point Judith, Rhode Island",
    "florence": "Thomas Cole, View of Florence",
    "yosemite": "Albert Bierstadt, Mount Starr King, Yosemite",
    "autumn-day": "George Inness, Sunny Autumn Day",
    "hampstead": "John Constable, Branch Hill Pond, Hampstead",
    "schroon": "Thomas Cole, View of Schroon Mountain",
    "arkville": "Alexander H. Wyant, Arkville Landscape",
    "winter-sky": "George Inness, A Winter Sky",
};

/// A painting and, once it has arrived, its picture.
#[derive(Clone)]
pub struct Backdrop {
    date: NaiveDate,
    pub painting: &'static Painting,
    image: Option<Arc<Image>>,
}

/// Text on a painting.
pub fn on_painting() -> Hsla {
    rgb(0xFBF6EC).into()
}

/// Like the verse, the same for everyone on a calendar day, as long as the list
/// keeps its length and order.
pub fn painting_for(date: NaiveDate) -> &'static Painting {
    &PAINTINGS[date.num_days_from_ce().rem_euclid(PAINTINGS.len() as i32) as usize]
}

impl Backdrop {
    /// For a picture to share, once it has arrived.
    pub fn backing(&self) -> Option<crate::export::Backing> {
        let picture = Arc::new(self.image.as_ref()?.bytes.clone());
        Some(crate::export::Backing { picture, credit: self.painting.credit.into() })
    }

    /// Fills its parent. The paintings are graded so that `on_painting` text
    /// reads clearly anywhere over this shade, and it is dark before the
    /// picture arrives.
    pub fn render(&self, radius: Pixels) -> impl IntoElement + use<> {
        let shade = |alpha: f32| Hsla::from(rgb(0x140E0A)).opacity(alpha);
        div()
            .absolute()
            .inset_0()
            .rounded(radius)
            .bg(rgb(0x2A211B))
            .children(self.image.clone().map(|image| {
                img(image).absolute().inset_0().size_full().object_fit(ObjectFit::Cover).rounded(radius)
            }))
            .child(div().absolute().inset_0().rounded(radius).bg(linear_gradient(
                180.0,
                linear_color_stop(shade(0.38), 0.0),
                linear_color_stop(shade(0.5), 1.0),
            )))
    }
}

impl BibleApp {
    /// Shows a painting out of its turn, for the website's pictures.
    #[cfg(not(target_family = "wasm"))]
    pub fn hang_painting(&mut self, name: &str) {
        if let Some(painting) = PAINTINGS.iter().find(|p| p.file.starts_with(name)) {
            let image = Image::from_bytes(ImageFormat::Webp, painting.bytes.to_vec());
            self.backdrop = Some(Backdrop { date: super::vespers_view::calendar_day(), painting, image: Some(Arc::new(image)) });
        }
    }

    /// Chooses the day's painting and, on the web, fetches it.
    pub(super) fn load_backdrop(&mut self, date: NaiveDate, cx: &mut Context<Self>) {
        let painting = painting_for(date);
        if self.backdrop.as_ref().is_some_and(|b| b.date == date) {
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let image = Image::from_bytes(ImageFormat::Webp, painting.bytes.to_vec());
            self.backdrop = Some(Backdrop { date, painting, image: Some(Arc::new(image)) });
            cx.notify();
        }
        #[cfg(target_family = "wasm")]
        {
            self.backdrop = Some(Backdrop { date, painting, image: None });
            cx.spawn(async move |this, cx| {
                let url = format!("paintings/{}", painting.file);
                let Ok(bytes) = crate::platform::http::fetch_bytes(&url).await else { return };
                let image = Arc::new(Image::from_bytes(ImageFormat::Webp, bytes));
                let _ = this.update(cx, |app, cx| {
                    app.backdrop = Some(Backdrop { date, painting, image: Some(image) });
                    cx.notify();
                });
            })
            .detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyone_has_the_same_painting_on_a_day() {
        let on = |y, m, d| painting_for(NaiveDate::from_ymd_opt(y, m, d).unwrap()).file;
        assert_eq!(
            [on(2026, 12, 23), on(2026, 12, 24), on(2026, 12, 25), on(2027, 1, 1), on(2028, 2, 29)],
            ["florence.webp", "yosemite.webp", "autumn-day.webp", "point-judith.webp", "hampstead.webp"]
        );
    }

    #[test]
    fn every_painting_opens_and_takes_its_turn() {
        let start = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let mut seen = std::collections::HashSet::new();
        for date in start.iter_days().take(PAINTINGS.len()) {
            seen.insert(painting_for(date).file);
        }
        assert_eq!(seen.len(), PAINTINGS.len());
        for painting in PAINTINGS {
            assert_eq!(&painting.bytes[8..12], b"WEBP", "{}", painting.file);
        }
    }
}
