//! Fonts for scripts the web build does not carry from the start. The browser
//! gives no access to installed fonts, so each is fetched when text first
//! needs it; the service worker then keeps it. `export/fonts.rs` uses the same
//! files on every platform.

use std::collections::HashSet;

/// The file under `fonts/scripts/` that can draw a character.
pub(crate) fn font_for(c: char) -> &'static str {
    match u32::from(c) {
        0x0590..=0x05FF | 0xFB1D..=0xFB4F => "hebrew",
        0x0600..=0x06FF | 0x0750..=0x077F | 0x0870..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => {
            "arabic"
        }
        0x0700..=0x074F | 0x0860..=0x086F => "syriac",
        0x0900..=0x097F | 0xA8E0..=0xA8FF => "devanagari",
        0x0980..=0x09FF => "bengali",
        0x0A00..=0x0A7F => "gurmukhi",
        0x0A80..=0x0AFF => "gujarati",
        0x0B00..=0x0B7F => "oriya",
        0x0B80..=0x0BFF => "tamil",
        0x0C00..=0x0C7F => "telugu",
        0x0C80..=0x0CFF => "kannada",
        0x0D00..=0x0D7F => "malayalam",
        0x0D80..=0x0DFF => "sinhala",
        0x0E00..=0x0E7F => "thai",
        0x0E80..=0x0EFF => "lao",
        0x0F00..=0x0FFF => "tibetan",
        0x1000..=0x109F | 0xA9E0..=0xA9FF | 0xAA60..=0xAA7F => "myanmar",
        0x1200..=0x139F | 0x2D80..=0x2DDF | 0xAB00..=0xAB2F => "ethiopic",
        0x1900..=0x194F => "limbu",
        0x1C50..=0x1C7F => "olchiki",
        0x2D30..=0x2D7F => "tifinagh",
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => "korean",
        0x3040..=0x30FF | 0x31F0..=0x31FF => "japanese",
        0x2E80..=0x303F | 0x3100..=0x312F | 0x3400..=0x9FFF | 0xF900..=0xFAFF
        | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF => "chinese",
        _ => "latin",
    }
}

/// Fonts to fetch for these characters, leaving out those already asked for.
pub(crate) fn wanted<'a>(missing: impl Iterator<Item = &'a str>, asked: &HashSet<&str>) -> Vec<&'static str> {
    let mut fonts: Vec<&'static str> = Vec::new();
    for c in missing.flat_map(str::chars) {
        let font = font_for(c);
        if !asked.contains(font) && !fonts.contains(&font) {
            fonts.push(font);
        }
    }
    // Japanese brings its own forms of the Chinese characters it uses.
    if fonts.contains(&"japanese") {
        fonts.retain(|font| *font != "chinese");
    }
    fonts
}

/// Fetches fonts as the text on screen turns out to need them.
#[cfg(target_family = "wasm")]
pub fn install(cx: &mut gpui::App) {
    use crate::platform::http::fetch_bytes;
    use gpui::MissingGlyph;
    use std::borrow::Cow;

    let mut asked: HashSet<&'static str> = HashSet::new();
    cx.on_missing_glyphs(move |missing: &[MissingGlyph], cx| {
        for name in wanted(missing.iter().map(MissingGlyph::grapheme), &asked) {
            asked.insert(name);
            cx.spawn(async move |cx| {
                let bytes = match fetch_bytes(&format!("fonts/scripts/{name}.ttf")).await {
                    Ok(bytes) => bytes,
                    Err(err) => return log::warn!("{err}"),
                };
                cx.update(|cx| match cx.text_system().add_fonts(vec![Cow::Owned(bytes)]) {
                    Ok(()) => cx.refresh_windows(),
                    Err(err) => log::warn!("could not install the {name} font: {err:#}"),
                });
            })
            .detach();
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_font_named_is_published() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("web/fonts/scripts");
        for c in (0..0x30000).filter_map(char::from_u32) {
            assert!(dir.join(format!("{}.ttf", font_for(c))).exists(), "{c:?}");
        }
    }

    #[test]
    fn japanese_does_not_fetch_chinese_too() {
        let none = HashSet::new();
        assert_eq!(wanted(["初", "め", "に"].into_iter(), &none), ["japanese"]);
        assert_eq!(wanted(["起", "初"].into_iter(), &none), ["chinese"]);
        assert!(wanted(["א"].into_iter(), &HashSet::from(["hebrew"])).is_empty());
    }
}
