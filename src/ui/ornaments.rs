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

/// Illuminated manuscript drop-cap frame — antique gold beveled outer border,
/// botanical acanthus vine scrolls, diamond lattice, and corner rosettes.
pub const DROP_CAP_GOLD_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120">
  <!-- Beveled outer manuscript border -->
  <path d="M13 4 L107 4 L116 13 L116 107 L107 116 L13 116 L4 107 L4 13 Z"
        fill="none" stroke="currentColor" stroke-width="2.6"/>

  <!-- Botanical acanthus corner filigree -->
  <g fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round">
    <path d="M15 41 C15 21 21 15 41 15"/>
    <path d="M20 32 C23 24 28 20 37 20"/>
    <path d="M22 43 C20 35 25 27 32 26"/>

    <path d="M105 41 C105 21 99 15 79 15"/>
    <path d="M100 32 C97 24 92 20 83 20"/>
    <path d="M98 43 C100 35 95 27 88 26"/>

    <path d="M15 79 C15 99 21 105 41 105"/>
    <path d="M20 88 C23 96 28 100 37 100"/>
    <path d="M22 77 C20 85 25 93 32 94"/>

    <path d="M105 79 C105 99 99 105 79 105"/>
    <path d="M100 88 C97 96 92 100 83 100"/>
    <path d="M98 77 C100 85 95 93 88 94"/>

    <!-- Subtle heraldic diamond lattice -->
    <polygon points="60,20 100,60 60,100 20,60" stroke-width="1.15"/>
  </g>

  <!-- Corner rosettes & mid-edge lozenges -->
  <g fill="currentColor">
    <circle cx="17.5" cy="17.5" r="2.6"/>
    <circle cx="102.5" cy="17.5" r="2.6"/>
    <circle cx="17.5" cy="102.5" r="2.6"/>
    <circle cx="102.5" cy="102.5" r="2.6"/>
    <polygon points="60,7 63.5,11 60,15 56.5,11"/>
    <polygon points="60,105 63.5,109 60,113 56.5,109"/>
    <polygon points="7,60 11,56.5 15,60 11,63.5"/>
    <polygon points="105,60 109,56.5 113,60 109,63.5"/>
  </g>
</svg>"##;

/// Illuminated manuscript drop-cap frame — inner rubric crimson hairline rule.
pub const DROP_CAP_RUBRIC_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120">
  <rect x="11" y="11" width="98" height="98" rx="2.5"
        fill="none" stroke="currentColor" stroke-width="1.5"/>
</svg>"##;
