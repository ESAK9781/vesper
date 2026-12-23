use gpui::{Hsla, rgb};

/// Centralized visual tokens for the Bible App.
///
/// Designed around a calm, paper-inspired reading palette so future theme
/// switching (e.g. light / dark / sepia) can swap this struct cleanly.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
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
}

impl Theme {
    pub fn light() -> Self {
        Self {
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
        }
    }

    pub fn dark() -> Self {
        Self {
            bg_app: rgb(0x181715).into(),
            bg_sidebar: rgb(0x1F1E1B).into(),
            bg_header: rgb(0x1C1B18).into(),
            bg_surface: rgb(0x262420).into(),
            bg_surface_hover: rgb(0x302D28).into(),
            bg_accent_soft: rgb(0x3B2F21).into(),
            border: rgb(0x322F2A).into(),
            text_primary: rgb(0xEFECE6).into(),
            text_secondary: rgb(0xBCB6AA).into(),
            text_muted: rgb(0x8A8377).into(),
            accent: rgb(0xD49B62).into(),
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::light()
    }
}
