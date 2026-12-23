//! Synchronous vector SVG ornaments rendered natively by GPUI via `svg().data(...)`.
//!
//! Because GPUI tints `svg()` paths via `.text_color(...)`, each emblem is split
//! into clean monochrome color layers (antique gold, rubric crimson, blade/ink)
//! that compose with zero async delay and razor-sharp Retina clarity.

/// Cruciform longsword emblem — antique gold seal border, crossguard & pommel.
pub const SWORD_LOGO_GOLD_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128">
  <rect x="8" y="8" width="112" height="112" rx="26" fill="none" stroke="currentColor" stroke-width="6"/>
  <path d="M32 47 L46 43 L82 43 L96 47 L82 52 L46 52 Z" fill="currentColor"/>
  <polygon points="64,16 72,24.5 64,33 56,24.5" fill="currentColor"/>
  <rect x="60.5" y="31" width="7" height="14" rx="1.5" fill="currentColor"/>
</svg>"##;

/// Cruciform longsword emblem — sword blade & central fuller.
pub const SWORD_LOGO_BLADE_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128">
  <polygon points="64,112 56.5,92 58.5,51 69.5,51 71.5,92" fill="currentColor"/>
</svg>"##;

/// Cruciform longsword emblem — rubric crimson inner ring & crossguard jewel.
pub const SWORD_LOGO_RUBRIC_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128">
  <rect x="17" y="17" width="94" height="94" rx="18" fill="none" stroke="currentColor" stroke-width="3"/>
  <polygon points="64,43.5 68.5,47.5 64,51.5 59.5,47.5" fill="currentColor"/>
</svg>"##;

/// Illuminated initial — antique gold botanical vine (woodcut / Treveris herbal
/// style): a single hand-inked stem rising from a curled root up the left side,
/// arching over the letter into a spiral tendril, with asymmetric lanceolate
/// leaves and an airy underswash. Deliberately open on the right so the
/// initial breathes into the prose beside it.
pub const DROP_CAP_GOLD_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120">
  <g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round">
    <path d="M30 108 C24 112 17 111 16.5 105 C15.5 96 11 82 16 66 C21 51 13 39 20 27" stroke-width="3.4"/>
    <path d="M20 27 C26 15 40 10 55 13 C68 15.5 78 10 89 10.5" stroke-width="2.5"/>
    <path d="M89 10.5 C101 11 106 22.5 98.5 27.5 C92.5 31 86.5 25.5 90.5 21 C93 18.5 96.5 19.8 96 22.3" stroke-width="1.8"/>
    <path d="M15.8 64 C8.5 61 6.5 53 11 50 C14 48 17 51 14.8 53.2" stroke-width="1.4"/>
    <path d="M17 99 C26 106 38 109 48 106.5 C56 104.5 58 97 52.5 96 C48.5 95.5 47.5 100 50.5 101" stroke-width="1.7"/>
    <path d="M48 106.5 C62 111 77 110 86 103 C90 99.5 88 94.5 84 95.5" stroke-width="1.15"/>
    <path d="M41 11.5 C38.5 6 43 3 46.5 5" stroke-width="1.3"/>
    <path d="M98 28 C99.6 31.5 100 34.5 99.4 37.5" stroke-width="1.1"/>
  </g>
  <g fill="currentColor">
    <path transform="translate(15 84) rotate(168) scale(0.78)" d="M0 0 C5 -5.5 12 -5.5 16 0 C12 3.5 5 3.5 0 0Z"/>
    <path transform="translate(18.5 40) rotate(205) scale(0.8)" d="M0 0 C5 -5.5 12 -5.5 16 0 C12 3.5 5 3.5 0 0Z"/>
    <path transform="translate(30 16.5) rotate(-122) scale(0.72)" d="M0 0 C5 -5.5 12 -5.5 16 0 C12 3.5 5 3.5 0 0Z"/>
    <path transform="translate(66 13.5) rotate(-50) scale(0.66)" d="M0 0 C5 -5.5 12 -5.5 16 0 C12 3.5 5 3.5 0 0Z"/>
    <path transform="translate(37 107.8) rotate(98) scale(0.7)" d="M0 0 C5 -5.5 12 -5.5 16 0 C12 3.5 5 3.5 0 0Z"/>
    <path transform="translate(70 109.3) rotate(20) scale(0.55)" d="M0 0 C5 -5.5 12 -5.5 16 0 C12 3.5 5 3.5 0 0Z"/>
  </g>
</svg>"##;

/// Illuminated initial — rubric crimson accents: a hairline inner echo of the
/// vine's arch, a berry cluster hanging from the spiral, two seed-pod buds and
/// scattered pricking dots.
pub const DROP_CAP_RUBRIC_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120">
  <path d="M27 32 C31.5 22.5 42 18.5 53 20" fill="none" stroke="currentColor" stroke-width="1.1" stroke-linecap="round"/>
  <g fill="currentColor">
    <circle cx="99.2" cy="40" r="2.4"/>
    <circle cx="104" cy="37.6" r="1.9"/>
    <circle cx="102.9" cy="43" r="1.6"/>
    <path d="M47.5 4.6 C50 2.2 53.6 3 53.8 6 C54 9 50.2 9.2 47.5 4.6Z"/>
    <path d="M84 95.5 C81 92.5 81.5 88.5 84.5 88 C87.5 87.6 87.6 91.6 84 95.5Z"/>
    <circle cx="9" cy="94" r="1.4"/>
    <circle cx="36" cy="26.5" r="1.1"/>
  </g>
</svg>"##;
