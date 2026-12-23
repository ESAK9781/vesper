use gpui::{Hsla, rgb};
use serde::{Deserialize, Serialize};

/// User-selectable color theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    Light,
    Sepia,
    Dark,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 3] = [ThemeMode::Light, ThemeMode::Sepia, ThemeMode::Dark];

    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::Light => "Parchment",
            ThemeMode::Sepia => "Sepia",
            ThemeMode::Dark => "Deep Ink",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ThemeMode::Light => ThemeMode::Sepia,
            ThemeMode::Sepia => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
        }
    }

    pub fn theme(self) -> Theme {
        match self {
            ThemeMode::Light => Theme::light(),
            ThemeMode::Dark => Theme::dark(),
            ThemeMode::Sepia => Theme::sepia(),
        }
    }
}

/// Selectable Bible typesetting styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ReadingStyle {
    /// Flowing paragraphs with subtle inline rubric verse numbers.
    ClassicParagraph,
    /// Analytical verse-by-verse layout with aligned margin numbers.
    VerseByVerse,
    /// Pure distraction-free literary prose with embellished drop cap and no verse numbers.
    ReadersPure,
    /// Flowing paragraphs with an illuminated initial and verse numbers in the
    /// margin. Settings saved under a name no longer in use also land here.
    #[default]
    #[serde(other)]
    Illuminated,
}

impl ReadingStyle {
    pub const ALL: [ReadingStyle; 4] = [
        ReadingStyle::Illuminated,
        ReadingStyle::ClassicParagraph,
        ReadingStyle::VerseByVerse,
        ReadingStyle::ReadersPure,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ReadingStyle::Illuminated => "Illuminated",
            ReadingStyle::ClassicParagraph => "Paragraph",
            ReadingStyle::VerseByVerse => "Verse",
            ReadingStyle::ReadersPure => "Pure",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            ReadingStyle::Illuminated => "Drop cap · Margin refs",
            ReadingStyle::ClassicParagraph => "Inline verse numbers",
            ReadingStyle::VerseByVerse => "Line-by-line study",
            ReadingStyle::ReadersPure => "Pure uninterrupted prose",
        }
    }
}

/// Curated editorial book typefaces available natively on macOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ReaderFont {
    #[default]
    IowanOldStyle,
    Baskerville,
    HoeflerText,
    Georgia,
    SystemSans,
}

impl ReaderFont {
    pub const ALL: [ReaderFont; 5] = [
        ReaderFont::IowanOldStyle,
        ReaderFont::Baskerville,
        ReaderFont::HoeflerText,
        ReaderFont::Georgia,
        ReaderFont::SystemSans,
    ];

    pub fn label(self) -> &'static str {
        self.face().0
    }

    pub fn family_name(self) -> &'static str {
        self.face().1
    }

    /// (label, installed family). macOS uses its own book faces. The web build
    /// ships an open counterpart for each, since a page cannot rely on them.
    #[cfg(target_os = "macos")]
    fn face(self) -> (&'static str, &'static str) {
        match self {
            ReaderFont::IowanOldStyle => ("Iowan", "Iowan Old Style"),
            ReaderFont::Baskerville => ("Baskerville", "Baskerville"),
            ReaderFont::HoeflerText => ("Hoefler", "Hoefler Text"),
            ReaderFont::Georgia => ("Georgia", "Georgia"),
            ReaderFont::SystemSans => ("Sans", ".SystemUIFont"),
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn face(self) -> (&'static str, &'static str) {
        match self {
            ReaderFont::IowanOldStyle => ("Garamond", "EB Garamond"),
            ReaderFont::Baskerville => ("Baskerville", "Libre Baskerville"),
            ReaderFont::HoeflerText => ("Cormorant", "Cormorant Garamond"),
            ReaderFont::Georgia => ("Gelasio", "Gelasio"),
            ReaderFont::SystemSans => ("Sans", ".SystemUIFont"),
        }
    }
}

/// Serif used for the wordmark and headings outside the reader.
pub const DISPLAY_FONT: &str = if cfg!(not(target_os = "macos")) {
    "EB Garamond"
} else {
    "Iowan Old Style"
};

/// User-customizable typesetting preferences for the Scripture reader.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TypographySettings {
    pub style: ReadingStyle,
    pub font: ReaderFont,
    pub font_size_px: f32,
    #[serde(default = "default_true")]
    pub red_letter: bool,
}

fn default_true() -> bool {
    true
}

impl Default for TypographySettings {
    fn default() -> Self {
        Self {
            style: ReadingStyle::Illuminated,
            font: ReaderFont::IowanOldStyle,
            font_size_px: 18.5,
            red_letter: true,
        }
    }
}

impl TypographySettings {
    pub fn line_height_px(self) -> f32 {
        (self.font_size_px * 1.72).round()
    }

    pub fn decrease_size(&mut self) {
        self.font_size_px = (self.font_size_px - 1.5).max(14.0);
    }

    pub fn increase_size(&mut self) {
        self.font_size_px = (self.font_size_px + 1.5).min(26.0);
    }
}

/// Highlight color choices for verses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HighlightColor {
    Gold,
    Sage,
    Sky,
    Rose,
    Lavender,
}

impl HighlightColor {
    pub const ALL: [HighlightColor; 5] = [
        HighlightColor::Gold,
        HighlightColor::Sage,
        HighlightColor::Sky,
        HighlightColor::Rose,
        HighlightColor::Lavender,
    ];

    pub fn label(self) -> &'static str {
        match self {
            HighlightColor::Gold => "Gold",
            HighlightColor::Sage => "Sage",
            HighlightColor::Sky => "Sky",
            HighlightColor::Rose => "Rose",
            HighlightColor::Lavender => "Lavender",
        }
    }
}

/// Centralized visual tokens for the Bible App.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub mode: ThemeMode,
    pub bg_app: Hsla,
    pub bg_sidebar: Hsla,
    pub bg_header: Hsla,
    pub bg_surface: Hsla,
    pub bg_surface_hover: Hsla,
    pub bg_accent_soft: Hsla,
    pub border: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    /// Rubric crimson for drop caps, chapter numerals, and fine ornaments.
    pub rubric: Hsla,
    pub rubric_soft: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub hl_gold: Hsla,
    pub hl_sage: Hsla,
    pub hl_sky: Hsla,
    pub hl_rose: Hsla,
    pub hl_lavender: Hsla,
}

impl Theme {
    pub fn light() -> Self {
        Self {
            mode: ThemeMode::Light,
            bg_app: rgb(0xF3ECE0).into(),
            bg_sidebar: rgb(0xEAE0CE).into(),
            bg_header: rgb(0xF3ECE0).into(),
            bg_surface: rgb(0xFAF5EA).into(),
            bg_surface_hover: rgb(0xE4D8C4).into(),
            bg_accent_soft: rgb(0xEAE0CC).into(),
            border: rgb(0xD6C8B0).into(),
            text_primary: rgb(0x201B16).into(),
            text_secondary: rgb(0x574D40).into(),
            text_muted: rgb(0x887C6B).into(),
            accent: rgb(0x9A7034).into(),
            rubric: rgb(0x8F2424).into(),
            rubric_soft: rgb(0xF2E2DE).into(),
            success: rgb(0x2E734B).into(),
            warning: rgb(0xA66E1D).into(),
            danger: rgb(0xA83232).into(),
            hl_gold: rgb(0xF6E6AC).into(),
            hl_sage: rgb(0xD5E6D8).into(),
            hl_sky: rgb(0xD3E1EE).into(),
            hl_rose: rgb(0xF0D4D8).into(),
            hl_lavender: rgb(0xE2D8EE).into(),
        }
    }

    pub fn dark() -> Self {
        Self {
            mode: ThemeMode::Dark,
            bg_app: rgb(0x151311).into(),
            bg_sidebar: rgb(0x1B1815).into(),
            bg_header: rgb(0x151311).into(),
            bg_surface: rgb(0x211E1A).into(),
            bg_surface_hover: rgb(0x2C2822).into(),
            bg_accent_soft: rgb(0x362A1C).into(),
            border: rgb(0x2E2922).into(),
            text_primary: rgb(0xECE4D6).into(),
            text_secondary: rgb(0xB6AC9D).into(),
            text_muted: rgb(0x82786A).into(),
            accent: rgb(0xC99A58).into(),
            rubric: rgb(0xCE5E58).into(),
            rubric_soft: rgb(0x2B1B1A).into(),
            success: rgb(0x52B788).into(),
            warning: rgb(0xE2B14A).into(),
            danger: rgb(0xDD6868).into(),
            hl_gold: rgb(0x473B1C).into(),
            hl_sage: rgb(0x223829).into(),
            hl_sky: rgb(0x1E3346).into(),
            hl_rose: rgb(0x452329).into(),
            hl_lavender: rgb(0x332747).into(),
        }
    }

    pub fn sepia() -> Self {
        Self {
            mode: ThemeMode::Sepia,
            bg_app: rgb(0xF5EEDB).into(),
            bg_sidebar: rgb(0xECE1C9).into(),
            bg_header: rgb(0xF5EEDB).into(),
            bg_surface: rgb(0xFAF4E6).into(),
            bg_surface_hover: rgb(0xE5D8BC).into(),
            bg_accent_soft: rgb(0xE9D7BA).into(),
            border: rgb(0xDACBB0).into(),
            text_primary: rgb(0x292118).into(),
            text_secondary: rgb(0x5C4E3C).into(),
            text_muted: rgb(0x8C7B64).into(),
            accent: rgb(0x8A4F1E).into(),
            rubric: rgb(0x942626).into(),
            rubric_soft: rgb(0xEEDCD4).into(),
            success: rgb(0x2D6A4F).into(),
            warning: rgb(0x9C6615).into(),
            danger: rgb(0xA63434).into(),
            hl_gold: rgb(0xF2DF9F).into(),
            hl_sage: rgb(0xD2E3CE).into(),
            hl_sky: rgb(0xCEDFE8).into(),
            hl_rose: rgb(0xEED2D2).into(),
            hl_lavender: rgb(0xDFD4EB).into(),
        }
    }

    /// Text on a rubric-coloured button.
    pub fn on_rubric(self) -> Hsla {
        rgb(0xFBF6EC).into()
    }

    pub fn highlight_bg(self, color: HighlightColor) -> Hsla {
        match color {
            HighlightColor::Gold => self.hl_gold,
            HighlightColor::Sage => self.hl_sage,
            HighlightColor::Sky => self.hl_sky,
            HighlightColor::Rose => self.hl_rose,
            HighlightColor::Lavender => self.hl_lavender,
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::light()
    }
}
