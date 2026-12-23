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
    /// Schuyler Treveris-inspired: flowing paragraphs, embellished rubric drop cap,
    /// discrete margin verse markers, and serene single-column book typography.
    #[default]
    Treveris,
    /// Flowing paragraphs with subtle inline rubric verse numbers.
    ClassicParagraph,
    /// Analytical verse-by-verse layout with aligned margin numbers.
    VerseByVerse,
    /// Pure distraction-free literary prose with embellished drop cap and no verse numbers.
    ReadersPure,
}

impl ReadingStyle {
    pub const ALL: [ReadingStyle; 4] = [
        ReadingStyle::Treveris,
        ReadingStyle::ClassicParagraph,
        ReadingStyle::VerseByVerse,
        ReadingStyle::ReadersPure,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ReadingStyle::Treveris => "Treveris",
            ReadingStyle::ClassicParagraph => "Paragraph",
            ReadingStyle::VerseByVerse => "Verse",
            ReadingStyle::ReadersPure => "Pure",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            ReadingStyle::Treveris => "Drop cap · Margin refs",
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
        match self {
            ReaderFont::IowanOldStyle => "Iowan",
            ReaderFont::Baskerville => "Baskerville",
            ReaderFont::HoeflerText => "Hoefler",
            ReaderFont::Georgia => "Georgia",
            ReaderFont::SystemSans => "Sans",
        }
    }

    pub fn family_name(self) -> &'static str {
        match self {
            ReaderFont::IowanOldStyle => "Iowan Old Style",
            ReaderFont::Baskerville => "Baskerville",
            ReaderFont::HoeflerText => "Hoefler Text",
            ReaderFont::Georgia => "Georgia",
            ReaderFont::SystemSans => ".SystemUIFont",
        }
    }
}

/// User-customizable typesetting preferences for the Scripture reader.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TypographySettings {
    pub style: ReadingStyle,
    pub font: ReaderFont,
    pub font_size_px: f32,
}

impl Default for TypographySettings {
    fn default() -> Self {
        Self {
            style: ReadingStyle::Treveris,
            font: ReaderFont::IowanOldStyle,
            font_size_px: 18.5,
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
    /// Schuyler Treveris-inspired rubric crimson for drop caps, chapter numerals, and fine ornaments.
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
            bg_app: rgb(0xFBF9F4).into(),
            bg_sidebar: rgb(0xF4F0E8).into(),
            bg_header: rgb(0xFBF9F4).into(),
            bg_surface: rgb(0xFFFFFF).into(),
            bg_surface_hover: rgb(0xEDE7DC).into(),
            bg_accent_soft: rgb(0xF1E7D8).into(),
            border: rgb(0xE6DFD3).into(),
            text_primary: rgb(0x1E1B18).into(),
            text_secondary: rgb(0x524C44).into(),
            text_muted: rgb(0x8C8478).into(),
            accent: rgb(0x8C5A2B).into(),
            rubric: rgb(0x9E2A2B).into(),
            rubric_soft: rgb(0xF6EAE8).into(),
            success: rgb(0x2E7D52).into(),
            warning: rgb(0xB7791F).into(),
            danger: rgb(0xB83B3B).into(),
            hl_gold: rgb(0xFBF0C4).into(),
            hl_sage: rgb(0xDDEFE2).into(),
            hl_sky: rgb(0xDCEBF8).into(),
            hl_rose: rgb(0xF9E0E4).into(),
            hl_lavender: rgb(0xEAE2F8).into(),
        }
    }

    pub fn dark() -> Self {
        Self {
            mode: ThemeMode::Dark,
            bg_app: rgb(0x151412).into(),
            bg_sidebar: rgb(0x1B1917).into(),
            bg_header: rgb(0x151412).into(),
            bg_surface: rgb(0x22201C).into(),
            bg_surface_hover: rgb(0x2C2924).into(),
            bg_accent_soft: rgb(0x382C1F).into(),
            border: rgb(0x2B2823).into(),
            text_primary: rgb(0xECE7DF).into(),
            text_secondary: rgb(0xB5AEA2).into(),
            text_muted: rgb(0x80796D).into(),
            accent: rgb(0xD69E63).into(),
            rubric: rgb(0xD86460).into(),
            rubric_soft: rgb(0x2D1D1C).into(),
            success: rgb(0x52B788).into(),
            warning: rgb(0xE9B949).into(),
            danger: rgb(0xE06C6C).into(),
            hl_gold: rgb(0x4A3F1F).into(),
            hl_sage: rgb(0x233B2C).into(),
            hl_sky: rgb(0x20354A).into(),
            hl_rose: rgb(0x47252C).into(),
            hl_lavender: rgb(0x35294A).into(),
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
