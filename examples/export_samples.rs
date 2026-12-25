//! Writes pictures and PDFs of a few texts, to look at how they are set:
//!
//!     VESPER_DATA_DIR=/tmp/vesper cargo run --example export_samples -- out [name...]
//!
//! Texts that are not part of Vesper are fetched once and then kept.

use anyhow::{Context, Result};
use bible_app::bible_api::{BibleSource, SourceConfig};
use bible_app::export::{self, Backing, Paper, Piece, Setting, Typeface};
use bible_app::vespers::prayer_by_key;
use bible_app::theme::ThemeMode;
use std::path::Path;
use std::sync::Arc;

fn passage(id: &str, book: &str, chapter: u16, verses: Option<(u16, u16)>) -> Result<Piece> {
    let source = BibleSource::new(SourceConfig::default());
    let chapter = source.load_chapter(id, book, chapter)?;
    let translation = source.list_translations()?.into_iter().find(|t| t.id == id).context("no such translation")?;
    let (from, to) = verses.unwrap_or((0, u16::MAX));
    let shown: Vec<_> = chapter.verses.iter().filter(|v| (from..=to).contains(&v.number)).cloned().collect();
    let place = match verses {
        Some((a, b)) if a < b => format!("{} {}:{a}–{b}", chapter.book_name, chapter.number),
        Some((a, _)) => format!("{} {}:{a}", chapter.book_name, chapter.number),
        None => format!("{} {}", chapter.book_name, chapter.number),
    };
    let setting = Setting { numerals: shown.len() > 1, red_letters: true, by_verse: false, psalm: book == "PSA" };
    Ok(Piece {
        title: place,
        source: translation.name,
        code: translation.code,
        subtitle: chapter.subtitle.clone().filter(|_| verses.is_none()),
        blocks: Piece::verses(&shown, setting),
        saying: verses.is_some(),
        initial: true,
        ..Piece::default()
    })
}

fn prayer(key: &str) -> Result<Piece> {
    let prayer = prayer_by_key(key).context("no such prayer")?;
    Ok(Piece {
        title: prayer.title.into(),
        source: prayer.subtitle.into(),
        blocks: Piece::prose(prayer.text),
        initial: true,
        ..Piece::default()
    })
}

fn make(name: &str) -> Result<(Piece, ThemeMode)> {
    let kjv = "eng_kjv";
    Ok(match name {
        "verse" => (passage(kjv, "JHN", 3, Some((16, 16)))?, ThemeMode::Dark),
        "verses" => (passage(kjv, "PSA", 23, Some((1, 3)))?, ThemeMode::Sepia),
        "chapter" => (passage(kjv, "JHN", 3, None)?, ThemeMode::Dark),
        "psalm" => (passage(kjv, "PSA", 23, None)?, ThemeMode::Light),
        "longest" => (passage(kjv, "PSA", 119, None)?, ThemeMode::Light),
        "hebrew" => (passage("hbo_wlc", "GEN", 1, None)?, ThemeMode::Light),
        "hebrew-verse" => (passage("hbo_wlc", "GEN", 1, Some((1, 1)))?, ThemeMode::Dark),
        "greek" => (passage("grc_byz", "JHN", 1, None)?, ThemeMode::Dark),
        "arabic" => (passage("arb_vdv", "JHN", 1, None)?, ThemeMode::Light),
        "sans" => (Piece { typeface: Typeface::Sans, ..passage(kjv, "JHN", 1, None)? }, ThemeMode::Light),
        "prayer" => (prayer("lords-prayer::eng")?, ThemeMode::Dark),
        "creed" => (prayer("nicene-creed::lat")?, ThemeMode::Light),
        "today" => {
            let file = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/paintings/yosemite.webp");
            let backing = Backing {
                picture: Arc::new(std::fs::read(file)?),
                credit: "Albert Bierstadt, Mount Starr King, Yosemite".into(),
            };
            (Piece { backing: Some(backing), ..passage(kjv, "ISA", 9, Some((6, 6)))? }, ThemeMode::Dark)
        }
        _ => anyhow::bail!("there is no sample called {name}"),
    })
}

fn write(name: &str, out: &Path) -> Result<()> {
    let (piece, paper) = make(name)?;
    let fonts = gpui::block_on(export::gather(&piece))?;
    let start = std::time::Instant::now();
    match export::pictures(&piece, &fonts, Paper::of(paper)) {
        Some(pages) => {
            for i in 0..pages.len() {
                let file = export::picture(&piece, &fonts, &pages, i)?;
                std::fs::write(out.join(format!("{name}-{}.png", i + 1)), file.bytes)?;
            }
            print!("{name}: {} pictures, ", pages.len());
        }
        None => print!("{name}: too long for pictures, "),
    }
    let file = export::pdf(&piece, &fonts)?;
    println!("a PDF of {} KB called {}, in {:?}", file.bytes.len() / 1024, file.name, start.elapsed());
    std::fs::write(out.join(format!("{name}.pdf")), file.bytes)?;
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(args.next().context("where to?")?);
    std::fs::create_dir_all(&out)?;
    let mut names: Vec<String> = args.collect();
    if names.is_empty() {
        let all = [
            "verse", "verses", "chapter", "psalm", "longest", "hebrew", "hebrew-verse", "greek", "arabic",
            "sans", "prayer", "creed", "today",
        ];
        names = all.map(String::from).to_vec();
    }
    std::thread::scope(|scope| {
        for name in &names {
            let out = &out;
            scope.spawn(move || {
                if let Err(err) = write(name, out) {
                    eprintln!("{name}: {err:#}");
                }
            });
        }
    });
    Ok(())
}
