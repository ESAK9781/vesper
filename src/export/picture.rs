//! Draws a page as a PNG.

use super::page::{Item, Page, Rgb};
use super::{Fonts, Piece, art};
use anyhow::{Context, Result};
use image::ImageEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use std::collections::HashMap;
use tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, Pixmap, PixmapPaint, Stroke, Transform,
};

fn paint(color: Rgb) -> Paint<'static> {
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(color[0], color[1], color[2], 255);
    paint
}

pub fn draw(page: &Page, piece: &Piece, fonts: &Fonts) -> Result<Vec<u8>> {
    let (width, height) = (page.width.round() as u32, page.height.round() as u32);
    let mut map = Pixmap::new(width, height).context("no room for the picture")?;
    let [r, g, b] = page.ground;
    map.fill(Color::from_rgba8(r, g, b, 255));
    if let Some(backing) = piece.backing.as_ref().filter(|_| page.backed) {
        let picture = art::backing(backing, width, height)?;
        for (to, from) in map.pixels_mut().iter_mut().zip(picture.pixels()) {
            let [r, g, b] = from.0;
            *to = tiny_skia::ColorU8::from_rgba(r, g, b, 255).premultiply();
        }
    }
    let outlines: Vec<_> = fonts.faces.iter().map(|face| face.outlines()).collect();
    let mut letters: HashMap<(usize, u16), Option<Path>> = HashMap::new();
    for item in &page.items {
        match item {
            Item::Text { line, x, baseline, size, paper } => {
                for glyph in &line.glyphs {
                    let path = letters.entry((glyph.face, glyph.id)).or_insert_with(|| {
                        let mut outline = art::Outline::default();
                        outlines[glyph.face].outline_glyph(ttf_parser::GlyphId(glyph.id), &mut outline)?;
                        outline.0.finish()
                    });
                    if let Some(path) = path {
                        let scale = size / fonts.faces[glyph.face].units;
                        let place = art::turn(x + glyph.x * size, baseline - glyph.y * size, scale);
                        map.fill_path(path, &paint(paper.color(glyph.ink)), FillRule::Winding, place, None);
                    }
                }
            }
            Item::Ornament { svg, x, y, size, color } => {
                let (paint, place) = (paint(*color), art::turn(*x, *y, *size));
                for shape in art::shapes(svg) {
                    match shape.line {
                        None => map.fill_path(&shape.path, &paint, FillRule::Winding, place, None),
                        Some(width) => {
                            let stroke = Stroke {
                                width,
                                line_cap: LineCap::Round,
                                line_join: LineJoin::Round,
                                ..Stroke::default()
                            };
                            map.stroke_path(&shape.path, &paint, &stroke, place, None);
                        }
                    }
                }
            }
            Item::Divider { x, y, width } => {
                let divider = art::divider()?;
                let (x, y, w, h) = art::divider_place(*x, *y, *width);
                // Made smaller first, as fine lines would otherwise break up.
                let divider = image::imageops::resize(
                    &divider,
                    w.round() as u32,
                    h.round() as u32,
                    image::imageops::FilterType::Triangle,
                );
                let mut small = Pixmap::new(divider.width(), divider.height()).context("no room for the divider")?;
                for (to, from) in small.pixels_mut().iter_mut().zip(divider.pixels()) {
                    let [r, g, b, a] = from.0;
                    *to = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
                }
                let how = PixmapPaint { quality: FilterQuality::Nearest, ..PixmapPaint::default() };
                map.draw_pixmap(x.round() as i32, y.round() as i32, small.as_ref(), &how, Transform::identity(), None);
            }
        }
    }
    let flat: Vec<u8> = map.pixels().iter().flat_map(|p| [p.red(), p.green(), p.blue()]).collect();
    let mut png = Vec::new();
    // Plain paper packs best as it is, and a painting row by row.
    let filter = if page.backed { FilterType::Adaptive } else { FilterType::NoFilter };
    PngEncoder::new_with_quality(&mut png, CompressionType::Default, filter)
        .write_image(&flat, width, height, image::ExtendedColorType::Rgb8)?;
    Ok(png)
}
