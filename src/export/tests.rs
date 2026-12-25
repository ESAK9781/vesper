use super::fonts::testing::now;
use super::*;

fn verse(number: u16, text: &str) -> Verse {
    Verse { number, text: text.into(), ..Verse::default() }
}

const SHOWN: Setting = Setting { numerals: true, red_letters: true, by_verse: false, psalm: false };

fn chapter(verses: u16) -> Piece {
    let verses: Vec<Verse> = (1..=verses)
        .map(|n| verse(n, &format!("And it came to pass on day w{n}a that they went up, and w{n}b was with them.")))
        .collect();
    Piece {
        title: "Genesis 1".into(),
        source: "King James Version".into(),
        code: "KJV".into(),
        blocks: Piece::verses(&verses, SHOWN),
        initial: true,
        ..Piece::default()
    }
}

/// What a reader reads of a page from top to bottom.
fn words(pages: &[Page]) -> String {
    pages.iter().flat_map(|p| p.lines()).collect::<Vec<_>>().join(" ")
}

#[test]
fn verses_become_paragraphs_and_lines_of_poetry() {
    let mut poem = verse(2, "He makes me lie down. He leads me.");
    poem.lines = vec![(0, 1), (22, 2)];
    poem.red = vec![(22, 34)];
    let blocks = Piece::verses(&[verse(1, "One."), poem], SHOWN);
    let shape: Vec<_> = blocks.iter().map(|b| (b.text(), b.poetry, b.apart)).collect();
    assert_eq!(
        shape,
        [
            ("¹\u{a0}One.".into(), false, false),
            ("²\u{a0}He makes me lie down.".into(), true, true),
            ("He leads me.".into(), true, false),
        ]
    );
    assert_eq!(blocks[2].runs, [("He leads me.".into(), Ink::Red)]);
    assert_eq!(Piece::verses(&[verse(1, "One."), verse(2, "Two.")], Setting::default())[0].text(), "One. Two.");
    let apart = Piece::verses(&[verse(1, "One."), verse(2, "Two.")], Setting { by_verse: true, ..SHOWN });
    assert_eq!(apart.len(), 2);
}

#[test]
fn prayers_keep_their_lines_and_stanzas() {
    let blocks = Piece::prose("Our Father,\nwho art\n\nAmen.");
    let shape: Vec<_> = blocks.iter().map(|b| (b.text(), b.poetry, b.apart)).collect();
    assert_eq!(
        shape,
        [("Our Father,".into(), true, false), ("who art".into(), true, false), ("Amen.".into(), false, true)]
    );
}

#[test]
fn a_long_text_goes_over_pages_and_loses_nothing() {
    let piece = chapter(80);
    let fonts = now(gather(&piece)).unwrap();
    for format in [&page::PICTURE, &page::SHEET] {
        let pages = page::arrange(&piece, &fonts, format, Paper::WHITE);
        assert!(pages.len() > 2);
        let text = words(&pages);
        let mut from = 0;
        for n in 2..=80 {
            for part in [format!("w{n}a"), format!("w{n}b")] {
                from += text[from..].find(&part).unwrap_or_else(|| panic!("{part} is missing or out of order"));
            }
        }
        for (i, page) in pages.iter().enumerate() {
            assert!(page.lines().contains(&format!("{} / {}", i + 1, pages.len()).as_str()));
            for item in &page.items {
                if let page::Item::Text { line, x, baseline, size, .. } = item {
                    assert!(*x >= 0.0 && x + line.width * size <= page.width, "{} runs off", line.text);
                    assert!(*baseline < page.height, "{} is below the page", line.text);
                }
            }
        }
    }
}

#[test]
fn what_is_too_long_for_pictures_is_not_cut() {
    let piece = chapter(600);
    let fonts = now(gather(&piece)).unwrap();
    assert!(pictures(&piece, &fonts, Paper::WHITE).is_none());
    let short = chapter(3);
    let pages = pictures(&short, &fonts, Paper::WHITE).unwrap();
    assert_eq!(pages.len(), 1);
}

#[test]
fn a_saying_that_is_too_long_is_set_as_a_text() {
    let saying = |verses| Piece { saying: true, ..chapter(verses) };
    let fonts = now(gather(&saying(1))).unwrap();
    // The place stands under a saying, and over a text.
    let first = |piece: &Piece| words(&page::arrange(piece, &fonts, &page::PICTURE, Paper::WHITE));
    assert!(!first(&saying(1)).starts_with("Genesis 1"));
    assert!(first(&saying(30)).starts_with("Genesis 1"));
    assert!(first(&saying(30)).contains("w30b"));
}

#[test]
fn files_are_what_they_say() {
    let mut piece = chapter(1);
    piece.title = "Psalm 23:1–2".into();
    piece.blocks.extend(Piece::prose("שְׁמַע יִשְׂרָאֵל\n\nἈμήν."));
    let fonts = now(gather(&piece)).unwrap();
    let pages = pictures(&piece, &fonts, Paper::of(crate::theme::ThemeMode::Dark)).unwrap();
    let file = picture(&piece, &fonts, &pages, 0).unwrap();
    assert_eq!((file.name.as_str(), file.kind.mime()), ("Psalm 23.1–2 KJV.png", "image/png"));
    let drawn = image::load_from_memory(&file.bytes).unwrap().to_rgb8();
    assert_eq!((drawn.width() as f32, drawn.height() as f32), (pages[0].width, pages[0].height));
    assert_eq!(drawn.get_pixel(3, 3).0, pages[0].ground);
    assert!(drawn.pixels().any(|p| p.0 != pages[0].ground));

    let file = pdf(&piece, &fonts).unwrap();
    assert_eq!(file.name, "Psalm 23.1–2 KJV.pdf");
    assert!(file.bytes.starts_with(b"%PDF-") && file.bytes.trim_ascii_end().ends_with(b"%%EOF"));
    // Only the letters used are embedded.
    assert!(file.bytes.len() < 150_000, "{} bytes", file.bytes.len());
}

#[test]
fn names_of_files_suit_every_system() {
    let named = |title: &str, code: &str| Piece { title: title.into(), code: code.into(), ..Piece::default() }.file_name();
    assert_eq!(named("John 3:16", "KJV"), "John 3.16 KJV");
    assert_eq!(named("What? A/B", ""), "What A B");
    assert_eq!(named("בראשית 1:1", "WLC"), "בראשית 1.1 WLC");
    assert_eq!(named("...", ""), "Vesper");
}
