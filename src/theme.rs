use gpui::{Hsla, rgb};
use serde::{Deserialize, Serialize};

/// User-selectable color theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
    Sepia,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
            ThemeMode::Sepia => "Sepia",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Sepia,
            ThemeMode::Sepia => ThemeMode::Light,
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
            bg_app: rgb(0xFAF8F5).into(),
            bg_sidebar: rgb(0xF3EFE8).into(),
            bg_header: rgb(0xF6F3EC).into(),
            bg_surface: rgb(0xFFFFFF).into(),
            bg_surface_hover: rgb(0xEAE4D9).into(),
            bg_accent_soft: rgb(0xEFE5D4).into(),
            border: rgb(0xE2DBD0).into(),
            text_primary: rgb(0x1F1D1A).into(),
            text_secondary: rgb(0x4E4A43).into(),
            text_muted: rgb(0x827C72).into(),
            accent: rgb(0x8C5A2B).into(),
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
            bg_app: rgb(0x161513).into(),
            bg_sidebar: rgb(0x1D1B18).into(),
            bg_header: rgb(0x1A1916).into(),
            bg_surface: rgb(0x24221E).into(),
            bg_surface_hover: rgb(0x2E2B26).into(),
            bg_accent_soft: rgb(0x3A2E20).into(),
            border: rgb(0x302D28).into(),
            text_primary: rgb(0xEFECE6).into(),
            text_secondary: rgb(0xB8B2A6).into(),
            text_muted: rgb(0x857E72).into(),
            accent: rgb(0xD69E63).into(),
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
            bg_app: rgb(0xF4ECD8).into(),
            bg_sidebar: rgb(0xEBE0C6).into(),
            bg_header: rgb(0xEFE6CF).into(),
            bg_surface: rgb(0xF9F3E3).into(),
            bg_surface_hover: rgb(0xE4D7BA).into(),
            bg_accent_soft: rgb(0xE8D5B7).into(),
            border: rgb(0xD8C9AA).into(),
            text_primary: rgb(0x2B241A).into(),
            text_secondary: rgb(0x5C4F3D).into(),
            text_muted: rgb(0x8B7B65).into(),
            accent: rgb(0x8A4F1E).into(),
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
