//! Writes pages as a PDF. The text stays text: it can be selected, searched and
//! read aloud, and carries only the letters it uses of each typeface.

use super::fonts::Face;
use super::page::{Item, Page};
use super::text::{Glyph, Line};
use super::{Fonts, Piece, art};
use anyhow::{Result, anyhow};
use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_writer::types::{CidFontType, FontFlags, LineCapStyle, LineJoinStyle, SystemInfo, UnicodeCmap};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use std::collections::{BTreeMap, HashMap};
use subsetter::GlyphRemapper;

const SYSTEM: SystemInfo = SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 };
/// A painting has this many pixels to a point, about 180 to an inch.
const DETAIL: f32 = 2.5;

fn pack(data: &[u8]) -> Vec<u8> {
    compress_to_vec_zlib(data, 6)
}

/// The letters used of one face. Each has a code of its own for every text it
/// stands for: a consonant is another one with other points, and the points
/// themselves say nothing. Any program then reads the text as it was written.
#[derive(Default)]
struct Used {
    glyphs: GlyphRemapper,
    codes: HashMap<(u16, String), u16>,
    /// By code, from 1: the glyph and its text.
    listed: Vec<(u16, String)>,
}

impl Used {
    fn add(&mut self, glyph: u16, text: &str) {
        self.glyphs.remap(glyph);
        let next = self.listed.len() as u16 + 1;
        self.codes.entry((glyph, text.to_string())).or_insert_with(|| {
            self.listed.push((glyph, text.to_string()));
            next
        });
    }

    fn code(&self, glyph: u16, text: &str) -> u16 {
        self.codes.get(&(glyph, text.to_string())).copied().unwrap_or(0)
    }
}

#[derive(Default)]
struct Ids(i32);

impl Ids {
    fn next(&mut self) -> Ref {
        self.0 += 1;
        Ref::new(self.0)
    }
}

pub fn write(pages: &[Page], piece: &Piece, fonts: &Fonts) -> Result<Vec<u8>> {
    let outlines: Vec<_> = fonts.faces.iter().map(Face::outlines).collect();
    let mut used: BTreeMap<usize, Used> = BTreeMap::new();
    for page in pages {
        for item in &page.items {
            let Item::Text { line, .. } = item else { continue };
            for (glyph, text) in spoken(line, &outlines) {
                used.entry(glyph.face).or_default().add(glyph.id, text);
            }
        }
    }

    let mut ids = Ids::default();
    let (catalog, tree, info) = (ids.next(), ids.next(), ids.next());
    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(tree).viewer_preferences().display_doc_title(true);
    pdf.document_info(info)
        .title(TextStr(&piece.title))
        .subject(TextStr(&piece.source))
        .creator(TextStr("Vesper"));

    let mut names: HashMap<usize, (String, Ref)> = HashMap::new();
    for (face, used) in &used {
        let id = embed(&fonts.faces[*face], used, *face, &mut pdf, &mut ids)?;
        names.insert(*face, (format!("F{face}"), id));
    }

    let divider = if pages.iter().any(|p| p.items.iter().any(|i| matches!(i, Item::Divider { .. }))) {
        let picture = art::divider()?;
        let colors: Vec<u8> = picture.pixels().flat_map(|p| [p.0[0], p.0[1], p.0[2]]).collect();
        let clear: Vec<u8> = picture.pixels().map(|p| p.0[3]).collect();
        let (id, mask) = (ids.next(), ids.next());
        let (width, height) = (picture.width() as i32, picture.height() as i32);
        let (colors, clear) = (pack(&colors), pack(&clear));
        let mut image = pdf.image_xobject(id, &colors);
        image.filter(Filter::FlateDecode);
        image.width(width).height(height).bits_per_component(8).s_mask(mask);
        image.color_space().device_rgb();
        image.finish();
        let mut image = pdf.image_xobject(mask, &clear);
        image.filter(Filter::FlateDecode);
        image.width(width).height(height).bits_per_component(8);
        image.color_space().device_gray();
        image.finish();
        Some(id)
    } else {
        None
    };

    let sheets: Vec<Ref> = pages.iter().map(|_| ids.next()).collect();
    pdf.pages(tree).kids(sheets.iter().copied()).count(pages.len() as i32);
    for (page, id) in pages.iter().zip(sheets) {
        let backing = match piece.backing.as_ref().filter(|_| page.backed) {
            Some(backing) => {
                let (width, height) = ((page.width * DETAIL) as u32, (page.height * DETAIL) as u32);
                let picture = art::backing(backing, width, height)?;
                let mut jpeg = Vec::new();
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 86).encode_image(&picture)?;
                let id = ids.next();
                let mut image = pdf.image_xobject(id, &jpeg);
                image.filter(Filter::DctDecode);
                image.width(width as i32).height(height as i32).bits_per_component(8);
                image.color_space().device_rgb();
                Some(id)
            }
            None => None,
        };
        let content = ids.next();
        let drawn = pack(&draw(page, &used, &outlines));
        pdf.stream(content, &drawn).filter(Filter::FlateDecode);
        let mut sheet = pdf.page(id);
        sheet.media_box(Rect::new(0.0, 0.0, page.width, page.height)).parent(tree).contents(content);
        let mut resources = sheet.resources();
        let mut table = resources.fonts();
        for (name, font) in names.values() {
            table.pair(Name(name.as_bytes()), *font);
        }
        table.finish();
        let mut table = resources.x_objects();
        table.pairs(divider.map(|id| (Name(b"Divider"), id)));
        table.pairs(backing.map(|id| (Name(b"Backing"), id)));
    }
    Ok(pdf.finish())
}

/// The glyphs of a line with what each says. Of several for the same letters it
/// is the one that takes up room, or the first.
fn spoken<'a>(line: &'a Line, outlines: &[ttf_parser::Face]) -> Vec<(&'a Glyph, &'a str)> {
    let wide = |glyph: &Glyph| {
        outlines[glyph.face].glyph_hor_advance(ttf_parser::GlyphId(glyph.id)).unwrap_or(0) > 0
    };
    let mut out = Vec::with_capacity(line.glyphs.len());
    for group in line.glyphs.chunk_by(|a, b| a.text == b.text && a.face == b.face) {
        let speaker = group.iter().position(wide).unwrap_or(0);
        let text = &line.text[group[0].text.clone()];
        out.extend(group.iter().enumerate().map(|(i, glyph)| (glyph, if i == speaker { text } else { "" })));
    }
    out
}

fn draw(page: &Page, used: &BTreeMap<usize, Used>, outlines: &[ttf_parser::Face]) -> Vec<u8> {
    let mut content = Content::new();
    if page.backed {
        content.save_state();
        content.transform([page.width, 0.0, 0.0, page.height, 0.0, 0.0]);
        content.x_object(Name(b"Backing"));
        content.restore_state();
    }
    for item in &page.items {
        match item {
            Item::Text { line, x, baseline, size, paper } => {
                content.begin_text();
                let mut spoken = spoken(line, outlines);
                // Points and accents come last, so that they part no word.
                spoken.sort_by_key(|(_, text)| text.is_empty());
                // As few pieces as can be: what is shown in one is one word.
                for run in spoken.chunk_by(|(a, _), (b, _)| (a.face, a.ink) == (b.face, b.ink) && a.y == b.y) {
                    let first = run[0].0;
                    let (used, face) = (&used[&first.face], &outlines[first.face]);
                    let units = f32::from(face.units_per_em());
                    let [r, g, b] = paper.color(first.ink).map(|v| f32::from(v) / 255.0);
                    content.set_font(Name(format!("F{}", first.face).as_bytes()), *size);
                    content.set_fill_rgb(r, g, b);
                    let place = [1.0, 0.0, 0.0, 1.0, x + first.x * size, page.height - baseline + first.y * size];
                    content.set_text_matrix(place);
                    let mut show = content.show_positioned();
                    let mut items = show.items();
                    let mut at = first.x;
                    let mut codes: Vec<u8> = Vec::new();
                    for (glyph, text) in run {
                        let gap = ((at - glyph.x) * 1000.0).round();
                        if gap != 0.0 {
                            if !codes.is_empty() {
                                items.show(Str(&codes));
                                codes.clear();
                            }
                            items.adjust(gap);
                            at -= gap / 1000.0;
                        }
                        codes.extend(used.code(glyph.id, text).to_be_bytes());
                        let advance = face.glyph_hor_advance(ttf_parser::GlyphId(glyph.id)).unwrap_or(0);
                        at += f32::from(advance) / units;
                    }
                    items.show(Str(&codes));
                }
                content.end_text();
            }
            Item::Ornament { svg, x, y, size, color } => {
                let [r, g, b] = color.map(|v| f32::from(v) / 255.0);
                content.save_state();
                content.transform([*size, 0.0, 0.0, -size, *x, page.height - y]);
                content.set_fill_rgb(r, g, b).set_stroke_rgb(r, g, b);
                content.set_line_cap(LineCapStyle::RoundCap).set_line_join(LineJoinStyle::RoundJoin);
                for shape in art::shapes(svg) {
                    trace(&shape.path, &mut content);
                    match shape.line {
                        None => content.fill_nonzero(),
                        Some(width) => content.set_line_width(width).stroke(),
                    };
                }
                content.restore_state();
            }
            Item::Divider { x, y, width } => {
                let (x, y, w, h) = art::divider_place(*x, *y, *width);
                content.save_state();
                content.transform([w, 0.0, 0.0, h, x, page.height - y - h]);
                content.x_object(Name(b"Divider"));
                content.restore_state();
            }
        }
    }
    content.finish().into_vec()
}

fn trace(path: &tiny_skia::Path, content: &mut Content) {
    use tiny_skia::PathSegment;
    // Fine enough on a canvas of side 1, and shorter to write.
    let r = |v: f32| (v * 10000.0).round() / 10000.0;
    let mut at = (0.0, 0.0);
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(p) => {
                content.move_to(r(p.x), r(p.y));
                at = (p.x, p.y);
            }
            PathSegment::LineTo(p) => {
                content.line_to(r(p.x), r(p.y));
                at = (p.x, p.y);
            }
            PathSegment::QuadTo(c, p) => {
                let third = |a: f32, b: f32| a + (b - a) * 2.0 / 3.0;
                let (x1, y1) = (third(at.0, c.x), third(at.1, c.y));
                let (x2, y2) = (third(p.x, c.x), third(p.y, c.y));
                content.cubic_to(r(x1), r(y1), r(x2), r(y2), r(p.x), r(p.y));
                at = (p.x, p.y);
            }
            PathSegment::CubicTo(a, b, p) => {
                content.cubic_to(r(a.x), r(a.y), r(b.x), r(b.y), r(p.x), r(p.y));
                at = (p.x, p.y);
            }
            PathSegment::Close => {
                content.close_path();
            }
        }
    }
}

/// Embeds the part of a face that is used.
fn embed(face: &Face, used: &Used, nth: usize, pdf: &mut Pdf, ids: &mut Ids) -> Result<Ref> {
    let whole = face.outlines();
    let data = subsetter::subset(&face.data, 0, &used.glyphs).map_err(|e| anyhow!("cutting a font: {e}"))?;
    let [font, descendant, descriptor, unicode, file, places] = std::array::from_fn(|_| ids.next());
    // Six letters mark a font that is only a part.
    let tag: String = (0..6).map(|i| char::from(b'A' + ((nth * 7 + i * (nth + 3)) % 26) as u8)).collect();
    let family = whole
        .names()
        .into_iter()
        .find(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME && n.is_unicode())
        .and_then(|n| n.to_string())
        .unwrap_or_else(|| "Vesper".into());
    let name = format!("{tag}+{family}");
    let name = Name(name.as_bytes());
    let em = |v: i16| f32::from(v) / face.units * 1000.0;

    pdf.type0_font(font)
        .base_font(name)
        .encoding_predefined(Name(b"Identity-H"))
        .descendant_font(descendant)
        .to_unicode(unicode);
    let mut cid = pdf.cid_font(descendant);
    cid.subtype(CidFontType::Type2)
        .base_font(name)
        .system_info(SYSTEM)
        .font_descriptor(descriptor)
        .default_width(0.0)
        .cid_to_gid_map_stream(places);
    let widths = used.listed.iter().map(|(glyph, _)| {
        em(whole.glyph_hor_advance(ttf_parser::GlyphId(*glyph)).unwrap_or(0) as i16)
    });
    cid.widths().consecutive(1, widths);
    cid.finish();

    let bounds = whole.global_bounding_box();
    pdf.font_descriptor(descriptor)
        .name(name)
        .flags(FontFlags::SYMBOLIC)
        .bbox(Rect::new(em(bounds.x_min), em(bounds.y_min), em(bounds.x_max), em(bounds.y_max)))
        .italic_angle(0.0)
        .ascent(em(whole.ascender()))
        .descent(em(whole.descender()))
        .cap_height(em(whole.capital_height().unwrap_or(whole.ascender())))
        .stem_v(if whole.is_bold() { 120.0 } else { 80.0 })
        .font_file2(file);

    let mut map = UnicodeCmap::new(Name(b"Vesper"), SYSTEM);
    let mut glyphs = vec![0, 0];
    for (i, (glyph, text)) in used.listed.iter().enumerate() {
        glyphs.extend(used.glyphs.get(*glyph).unwrap_or(0).to_be_bytes());
        if !text.is_empty() {
            map.pair_with_multiple(i as u16 + 1, text.chars());
        }
    }
    pdf.stream(places, &pack(&glyphs)).filter(Filter::FlateDecode);
    let map = pack(&map.finish());
    pdf.stream(unicode, &map).filter(Filter::FlateDecode);
    let packed = pack(&data);
    let mut stream = pdf.stream(file, &packed);
    stream.filter(Filter::FlateDecode);
    stream.pair(Name(b"Length1"), data.len() as i32);
    stream.finish();
    Ok(font)
}
