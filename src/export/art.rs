//! What stands on a page besides text, in a form both a picture and a PDF take.

use super::page::Rgb;
use super::{Backing, page};
use anyhow::Result;
use image::RgbImage;
use tiny_skia::{Path, Transform};

const DIVIDER: &[u8] = include_bytes!("../../assets/ornament-divider.png");

/// A line or a filled shape, with its place in a square of side 1.
pub struct Shape {
    pub path: Path,
    /// Width of the line, or `None` for a filled shape.
    pub line: Option<f32>,
}

/// The shapes of one of Vesper's own ornaments, which have a single colour and
/// a square canvas.
pub fn shapes(svg: &[u8]) -> Vec<Shape> {
    let Ok(tree) = usvg::Tree::from_data(svg, &usvg::Options::default()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    collect(tree.root(), 1.0 / tree.size().width(), &mut out);
    out
}

fn collect(group: &usvg::Group, scale: f32, out: &mut Vec<Shape>) {
    for node in group.children() {
        match node {
            usvg::Node::Group(group) => collect(group, scale, out),
            usvg::Node::Path(path) => {
                let place = path.abs_transform().post_scale(scale, scale);
                let Some(shape) = path.data().clone().transform(place) else {
                    continue;
                };
                if path.fill().is_some() {
                    out.push(Shape { path: shape.clone(), line: None });
                }
                if let Some(stroke) = path.stroke() {
                    out.push(Shape { path: shape, line: Some(stroke.width().get() * place.get_scale().0) });
                }
            }
            _ => {}
        }
    }
}

/// The divider, as colours with transparency.
pub fn divider() -> Result<image::RgbaImage> {
    Ok(image::load_from_memory(DIVIDER)?.to_rgba8())
}

/// The painting as it fills a page, shaded as in the app so that text on it
/// reads clearly anywhere (`ui/paintings.rs`).
pub fn backing(backing: &Backing, width: u32, height: u32) -> Result<RgbImage> {
    const SHADE: Rgb = [0x14, 0x0E, 0x0A];
    let picture = image::load_from_memory(&backing.picture)?.to_rgb8();
    let scale = (width as f32 / picture.width() as f32).max(height as f32 / picture.height() as f32);
    let cut = |have: u32, want: u32| ((want as f32 / scale).round() as u32).clamp(1, have);
    let (w, h) = (cut(picture.width(), width), cut(picture.height(), height));
    let part = image::imageops::crop_imm(&picture, (picture.width() - w) / 2, (picture.height() - h) / 2, w, h);
    let mut out = image::imageops::resize(&*part, width, height, image::imageops::FilterType::CatmullRom);
    for (_, y, pixel) in out.enumerate_pixels_mut() {
        let shade = 0.38 + 0.12 * y as f32 / height as f32;
        for (value, dark) in pixel.0.iter_mut().zip(SHADE) {
            *value = (f32::from(*value) * (1.0 - shade) + f32::from(dark) * shade).round() as u8;
        }
    }
    Ok(out)
}

pub fn turn(x: f32, y: f32, scale: f32) -> Transform {
    Transform::from_row(scale, 0.0, 0.0, scale, x, y)
}

/// Collects the outline of a letter; fonts measure upwards.
#[derive(Default)]
pub struct Outline(pub tiny_skia::PathBuilder);

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, -y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, -y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, -y1, x, -y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, -y1, x2, -y2, x, -y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

pub fn divider_place(x: f32, y: f32, width: f32) -> (f32, f32, f32, f32) {
    (x, y, width, page::divider_height(width))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::ornaments::DROP_CAP_MOTIFS;

    #[test]
    fn every_ornament_is_understood() {
        let cross = crate::ui::chrome::VESPER_JERUSALEM_CROSS_SVG;
        for svg in DROP_CAP_MOTIFS.iter().flat_map(|(_, gold, red)| [*gold, *red]).chain([cross]) {
            let shapes = shapes(svg);
            // As many as there are marks in the drawing, and all on its canvas.
            let text = std::str::from_utf8(svg).unwrap();
            assert!(shapes.len() >= text.matches("<path").count() + text.matches("<rect").count());
            for shape in shapes {
                let bounds = shape.path.bounds();
                assert!(bounds.left() > -0.05 && bounds.right() < 1.05 && bounds.bottom() < 1.05);
            }
        }
    }
}
