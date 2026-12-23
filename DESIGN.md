# Bible App — UI Design & Architecture Specification

> *"Quiet reverence, effortless clarity, tactile precision."*

## 1. Design Values

1. **Calm & Editorial First**: Reading Scripture should feel like opening a finely typeset print edition—generous margins, comfortable line measure (`640–720px`), warm paper tones in Light mode, and deep charcoal ink in Dark mode.
2. **Progressive Disclosure**: Keep the default reading canvas uncluttered. Commentary, notes, highlighting tools, and translation pickers slide in smoothly on demand and dismiss effortlessly.
3. **Zero-Friction Navigation**: Two top-level destinations (**Read** and **Memorize**) in a sleek segmented control in the header—never nested menus or confusing toolbars.
4. **Fluid, Purposeful Motion**: Animations communicate spatial relationships (panels sliding from the right, tab indicator gliding, progress bars easing smoothly, first-letter words snapping into place)—fast (`160–240ms`), ease-out curves, never sluggish or distracting.
5. **Multilingual & Distinct**: English (`EN`), German (`DE`), and Latin (`LA`) (plus any dynamically fetched HelloAO language) are treated as first-class citizens with crisp language badges and strictly separate memorization progress per language.

---

## 2. Brand & Logo

- **Asset**: `assets/logo.svg` & `assets/icon.svg`
- **Motif**: A refined geometric emblem pairing an open codex/book silhouette with a subtle four-point star/light ray rising from the spine, rendered in warm burnished gold (`#B67B3E`) against deep ink (`#1F1D1A`) or soft parchment.
- **Placement**: Compact `24x24` mark in the top-left of the app header alongside the subtle app title, and `48x48` emblem on empty/welcome states.

---

## 3. Color System (`src/theme.rs`)

Three cohesive themes selectable from the header:

| Token | Parchment Light | Deep Ink Dark | Candlelight Sepia |
|---|---|---|---|
| `bg_app` | `#FAF8F5` | `#161513` | `#F4ECD8` |
| `bg_sidebar` | `#F3EFE8` | `#1D1B18` | `#EBE0C6` |
| `bg_header` | `#F6F3EC` | `#1A1916` | `#EFE6CF` |
| `bg_surface` | `#FFFFFF` | `#24221E` | `#F9F3E3` |
| `bg_surface_hover` | `#EAE4D9` | `#2E2B26` | `#E4D7BA` |
| `bg_accent_soft` | `#EFE5D4` | `#3A2E20` | `#E8D5B7` |
| `border` | `#E2DBD0` | `#302D28` | `#D8C9AA` |
| `text_primary` | `#1F1D1A` | `#EFECE6` | `#2B241A` |
| `text_secondary` | `#4E4A43` | `#B8B2A6` | `#5C4F3D` |
| `text_muted` | `#827C72` | `#857E72` | `#8B7B65` |
| `accent` | `#8C5A2B` | `#D69E63` | `#8A4F1E` |
| `success` | `#2E7D52` | `#52B788` | `#2D6A4F` |
| `warning` | `#B7791F` | `#E9B949` | `#9C6615` |
| `danger` | `#B83B3B` | `#E06C6C` | `#A63434` |

### Verse Highlight Palette (5 soft, high-contrast tints)
- **Gold** (Key promise / insight)
- **Sage** (Peace / growth / prayer)
- **Sky** (Theology / doctrine)
- **Rose** (Grace / love / gospel)
- **Lavender** (Prophecy / meditation)

---

## 4. Layout & Navigation Geometry

### Global Top Bar (`56px` height)
- **Left**: Logo mark + Sidebar toggle (in Read mode) + Passage Reference pill (`Genesis 1`) + Translation pill (`BSB · EN` / `L12 · DE` / `CLV · LA`) that opens the Dynamic Translation/Material Picker.
- **Center**: Segmented Tab Switcher (`Read` | `Memorize`) with smooth pill highlight.
- **Right**: Quick Search button (`Cmd+K` hint), Commentary Panel toggle (in Read mode), Theme switcher (Light / Dark / Sepia), Prev/Next chapter arrows (in Read mode).

### Tab 1: Read View
- **Left Sidebar (`248px`, collapsible, animated width)**:
  - Compact filter/search input for books
  - Old Testament / New Testament sections
  - Chapter grid drawer when a book is expanded
  - Quick tabs at bottom of sidebar: `Books` | `Bookmarks` | `Notes`
- **Center Reading Canvas (flex-1, centered `max-w-720px`)**:
  - Large editorial chapter title + translation subtitle
  - Comfortable verse layout (`16–18px`, `1.65` line height), subtle superscript-style accent verse numbers
  - Clicking a verse (or Shift+clicking a range) highlights it softly and reveals a sleek **contextual verse action bar** right above/below the selection:
    - 5 Highlight color dots + clear highlight
    - Note icon (inline/panel note editor)
    - Bookmark toggle
    - **Commentary** button (opens right panel focused on that verse!)
    - **Memorize** button (saves verse in current translation/language to Memorize deck!)
- **Right Commentary Side Panel (`360px`, smoothly animated slide/width)**:
  - Header showing focused verse reference (e.g., `John 1:1–5`) + Commentary Source selector pill (default: **David Guzik — Enduring Word**, plus Matthew Henry, Adam Clarke, Jamieson-Fausset-Brown, John Gill, Catena Aurea, and user-configured sources) + Settings gear (manage/add commentary sources) + Close `×`.
  - Scrollable, cleanly formatted commentary cards with section headings, verse-range badges, and readable body typography.

### Tab 2: Memorize View
- **Clean Dashboard Header**:
  - **Daily Interleaved Session** hero card: shows due items count, current daily streak, overall retention %, and primary CTA (`Start Daily Session` or `Daily Goal Complete!`).
  - **Freeplay** card: jump into practice anytime (filter by All / Verses / Prayers / Language `EN` `DE` `LA`, or pick a specific stage).
  - **My Deck & Common Prayers** list below:
    - Filter pills: `All` | `Verses` | `Prayers` | `EN` | `DE` | `LA`
    - Each card shows title/reference, language badge (`EN` / `DE` / `LA`), mastery bar, current stage badge (`Read`, `Cloze`, `Phrases`, `1st Letters`, `Ref Quiz`), and quick `Practice` button.
    - `Add Common Prayer` button opens a clean picker of built-in prayers in English, German, and Latin (e.g. *The Lord's Prayer* `EN`, *Vaterunser* `DE`, *Pater Noster* `LA`, *Apostles' Creed*, *Psalm 23*, *Gloria Patri*, etc.) plus `New Custom Prayer`.
- **Active Practice Session View** (replaces dashboard cleanly with a minimal focus bar):
  - Top bar: `← Exit`, Session mode pill (`Daily Interleaved · 3/8` or `Freeplay`), smooth animated progress bar, item language badge (`LA`), and stage indicator pills.
  - Center focused card (`max-w-680px`):
    - **Stage 1 — Read**: Full text beautifully typeset + reference; button `Ready for Blanks →`.
    - **Stage 2 — Cloze**: Words progressively hidden as soft pills; click or type to reveal/check.
    - **Stage 3 — Phrase Order**: Verse/prayer split into natural phrase chips; click in order to assemble.
    - **Stage 4 — First-Letter Recall**: Full verse shown as masked word slots; typing the first letter of the current word smoothly snaps the word into view (Unicode-aware for German `ä/ö/ü/ß` & Latin diacritics; punctuation auto-skipped). Includes subtle `Peek Word` hint and accuracy indicator.
    - **Stage 5 — Reference Quiz**: Quiz the reference from the text (or text opening from the reference) with 4 clean multiple-choice cards.
  - Gentle completion summary card with mastery delta and automatic transition from **Daily Session → Freeplay** when the daily queue finishes.

---

## 5. Motion & Animation Guidelines (`src/ui/animation.rs`)

- Use frame-timed `EaseOutCubic` (`1 - (1 - t)^3`) interpolation driven by `window.request_animation_frame()` when an animation is active, stopping immediately once settled (0% idle CPU).
- Standard durations:
  - Micro-interactions (hover, chip snap, highlight): `140ms`
  - Panel slide / sidebar collapse / tab pill: `220ms`
  - Progress bar & mastery ring fill: `300ms`

---

## 6. Module Boundaries for Parallel Development

- `src/models/mod.rs` — Shared domain types (Bible, Language, Highlight, Note, Bookmark, Commentary, Memorize).
- `src/theme.rs` — Shared `Theme` & `ThemeMode` tokens.
- `src/services/` — Network fetching, caching, HelloAO API, David Guzik Enduring Word parser, configurable commentaries.
- `src/memorize/` — Spaced repetition scheduler, daily interleaving, progressive stages, first-letter engine, multilingual prayer library.
- `src/study/` — Highlights, notes, bookmarks, reading history, passage reference parser.
- `src/ui/` — GPUI views, animation helpers, commentary side panel, library modal, study panels, memorize tab UI.
