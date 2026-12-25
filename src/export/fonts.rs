//! The typefaces pages and pictures are set in. They are Vesper's own on every
//! system, so that a page looks the same wherever it was made and may be passed
//! on: all are under the SIL Open Font License.

use super::{Piece, Voice};
use crate::script_fonts::{font_for, wanted};
use anyhow::{Context, Result};
use harfrust::{FontRef, ShaperData};
use std::borrow::Cow;
use std::collections::HashSet;

pub struct Face {
    pub data: Cow<'static, [u8]>,
    pub units: f32,
    pub(super) shaper: ShaperData,
}

impl Face {
    fn new(data: Cow<'static, [u8]>) -> Result<Self> {
        let units = f32::from(ttf_parser::Face::parse(&data, 0)?.units_per_em());
        let shaper = ShaperData::new(&FontRef::from_index(&data, 0)?);
        Ok(Self { data, units, shaper })
    }

    pub fn outlines(&self) -> ttf_parser::Face<'_> {
        ttf_parser::Face::parse(&self.data, 0).expect("was read before")
    }
}

/// The faces of one piece. The first three always speak the same part, and the
/// rest are for scripts these do not have.
pub struct Fonts {
    pub faces: Vec<Face>,
    /// The characters each has, of those that occur.
    has: Vec<HashSet<char>>,
}

const SCRIPTS_FROM: usize = 3;

/// The open typeface that stands for one of the reader's choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Typeface {
    #[default]
    Garamond,
    Baskerville,
    Cormorant,
    Gelasio,
    Sans,
}

impl Typeface {
    fn files(self) -> [&'static str; 2] {
        match self {
            Self::Garamond => ["EBGaramond-400", "EBGaramond-700"],
            Self::Baskerville => ["LibreBaskerville-400", "LibreBaskerville-700"],
            Self::Cormorant => ["CormorantGaramond-400", "CormorantGaramond-700"],
            Self::Gelasio => ["Gelasio-400", "Gelasio-700"],
            Self::Sans => ["IBMPlexSans-400", "IBMPlexSans-600"],
        }
    }

    /// Their letters differ in size at the same number.
    pub fn scale(self) -> f32 {
        match self {
            Self::Garamond => 1.0,
            Self::Cormorant => 1.04,
            Self::Gelasio => 0.92,
            Self::Baskerville => 0.84,
            Self::Sans => 0.86,
        }
    }
}

impl From<crate::theme::ReaderFont> for Typeface {
    fn from(font: crate::theme::ReaderFont) -> Self {
        use crate::theme::ReaderFont;
        match font {
            ReaderFont::IowanOldStyle => Self::Garamond,
            ReaderFont::Baskerville => Self::Baskerville,
            ReaderFont::HoeflerText => Self::Cormorant,
            ReaderFont::Georgia => Self::Gelasio,
            ReaderFont::SystemSans => Self::Sans,
        }
    }
}

impl Fonts {
    fn new(files: Vec<Cow<'static, [u8]>>, used: &HashSet<char>) -> Result<Self> {
        let faces = files.into_iter().map(Face::new).collect::<Result<Vec<_>>>()?;
        let has = faces
            .iter()
            .map(|face| {
                let outlines = face.outlines();
                used.iter().copied().filter(|c| outlines.glyph_index(*c).is_some()).collect()
            })
            .collect();
        Ok(Self { faces, has })
    }

    /// The face for a letter with its marks. What stands between words goes
    /// with the letters before it, so that a line is not cut up.
    pub(super) fn face_for(&self, grapheme: &str, voice: Voice, before: Option<usize>) -> usize {
        let has = |face: &usize| {
            grapheme.chars().all(|c| self.has[*face].contains(&c) || is_invisible(c))
        };
        let letter = grapheme.chars().next().is_some_and(char::is_alphabetic);
        if let Some(before) = before.filter(|_| !letter).filter(has) {
            return before;
        }
        let first = voice as usize;
        let order = || std::iter::once(first).chain((0..self.faces.len()).filter(move |f| *f != first && *f != 1));
        order()
            .find(has)
            // A rare mark alone may be missing; the letter should still show.
            .or_else(|| order().find(|f| grapheme.chars().next().is_some_and(|c| self.has[*f].contains(&c))))
            .unwrap_or(first)
    }
}

fn is_invisible(c: char) -> bool {
    matches!(u32::from(c), 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2069 | 0xFE00..=0xFE0F | 0x034F | 0xFEFF)
}

/// Fetches what a piece is set in.
pub async fn gather(piece: &Piece) -> Result<Fonts> {
    let mut used: HashSet<char> = piece.letters().collect();
    // Capitals after an initial, and what Vesper adds itself.
    used.extend(piece.letters().flat_map(char::to_uppercase).collect::<Vec<_>>());
    used.extend(" ·/’‘0123456789Vesper".chars());
    let [regular, bold] = piece.typeface.files();
    let mut files = Vec::new();
    for name in [regular, bold, "EBGaramond-400"] {
        files.push(load(name).await?);
    }
    debug_assert_eq!(files.len(), SCRIPTS_FROM);
    let mut fonts = Fonts::new(files, &used)?;
    let missing = |fonts: &Fonts| -> Vec<char> {
        let covered = |c: &char| fonts.has.iter().enumerate().any(|(i, has)| i != 1 && has.contains(c));
        let mut missing: Vec<char> = used
            .iter()
            .copied()
            .filter(|c| *c != '\'' && !covered(c) && !is_invisible(*c) && !c.is_control() && !c.is_whitespace())
            .collect();
        missing.sort_unstable();
        missing
    };
    let letters = missing(&fonts);
    let mut asked = HashSet::new();
    let letters: Vec<String> = letters.into_iter().map(String::from).collect();
    let mut names = wanted(letters.iter().map(String::as_str), &asked);
    while let Some(name) = names.pop() {
        asked.insert(name);
        let face = Face::new(load(&format!("scripts/{name}")).await?)?;
        fonts.faces.push(face);
        fonts = Fonts::new(fonts.faces.into_iter().map(|f| f.data).collect(), &used)?;
        // The font of a script may lack a sign the general one has.
        let left = missing(&fonts);
        if names.is_empty() && !left.is_empty() && !asked.contains("latin") {
            names.push(font_for('a'));
        }
    }
    Ok(fonts)
}

#[cfg(target_family = "wasm")]
async fn load(name: &str) -> Result<Cow<'static, [u8]>> {
    let bytes = crate::platform::http::fetch_bytes(&format!("fonts/{name}.ttf")).await;
    Ok(Cow::Owned(bytes.with_context(|| format!("fetching {name}"))?))
}

/// Blocks while a font of a rarer script is fetched; called off the main thread.
#[cfg(not(target_family = "wasm"))]
async fn load(name: &str) -> Result<Cow<'static, [u8]>> {
    if let Some(bytes) = built_in(name) {
        return Ok(Cow::Borrowed(bytes));
    }
    let file = crate::platform::own_dir().join("fonts").join(name.replace('/', "-")).with_extension("ttf");
    if let Ok(bytes) = std::fs::read(&file)
        && Face::new(Cow::Owned(bytes.clone())).is_ok()
    {
        return Ok(Cow::Owned(bytes));
    }
    let bytes = crate::platform::http::Agent::new()
        .get_bytes(&format!("https://vesper.elislab.dev/fonts/{name}.ttf"))
        .with_context(|| format!("fetching {name}"))?;
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(&file, &bytes);
    }
    Ok(Cow::Owned(bytes))
}

/// The apps carry the reading faces and the scripts of the Bible's own
/// languages. The others would add sixteen megabytes and are fetched.
#[cfg(not(target_family = "wasm"))]
pub fn built_in(name: &str) -> Option<&'static [u8]> {
    macro_rules! fonts {
        ($($name:literal),* $(,)?) => {
            match name {
                $($name => Some(include_bytes!(concat!("../../web/fonts/", $name, ".ttf")).as_slice()),)*
                _ => None,
            }
        };
    }
    fonts![
        "EBGaramond-400", "EBGaramond-600", "EBGaramond-700",
        "IBMPlexSans-400", "IBMPlexSans-500", "IBMPlexSans-600",
        "LibreBaskerville-400", "LibreBaskerville-700",
        "CormorantGaramond-400", "CormorantGaramond-700",
        "Gelasio-400", "Gelasio-700",
        "scripts/latin", "scripts/hebrew", "scripts/arabic", "scripts/syriac",
    ]
}

#[cfg(test)]
pub mod testing {
    use super::*;

    /// Runs a future that never really waits.
    pub fn now<T>(future: impl Future<Output = T>) -> T {
        let mut future = std::pin::pin!(future);
        match future.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
            std::task::Poll::Ready(value) => value,
            std::task::Poll::Pending => panic!("had to wait"),
        }
    }

    pub fn fonts_for(text: &str) -> Fonts {
        let piece = Piece { title: text.to_string(), ..Piece::default() };
        now(gather(&piece)).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_letter_finds_a_face_that_has_it() {
        let fonts = testing::fonts_for("Amen אָמֵן ἀμήν آمين ܐܡܝܢ ¹²");
        let face = |g: &str| fonts.face_for(g, Voice::Reading, None);
        assert_eq!(face("A"), 0);
        let others: HashSet<usize> = [face("אָ"), face("ἀ"), face("آ"), face("ܐ")].into();
        assert_eq!(others.len(), 4);
        assert!(others.iter().all(|f| *f >= SCRIPTS_FROM));
        // A space stays with the word before it.
        assert_eq!(fonts.face_for(" ", Voice::Reading, Some(face("אָ"))), face("אָ"));
    }

    #[test]
    fn all_faces_may_be_embedded_and_have_outlines_a_page_can_carry() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("web/fonts");
        for file in std::fs::read_dir(&dir).unwrap().chain(std::fs::read_dir(dir.join("scripts")).unwrap()) {
            let path = file.unwrap().path();
            if path.extension().is_none_or(|e| e != "ttf") {
                continue;
            }
            let data = std::fs::read(&path).unwrap();
            let face = ttf_parser::Face::parse(&data, 0).unwrap();
            assert!(face.tables().glyf.is_some() && !face.is_variable(), "{path:?}");
        }
    }
}
