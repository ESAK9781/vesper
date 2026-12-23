# Vesper: design and structure

## What it should feel like

A well-made printed Bible that happens to be alive. The text comes first; every
tool stays out of sight until asked for. Ornament is drawn from illuminated
manuscripts and early printed herbals: organic, dense, never geometric filler.

- One accent, rubric red, marks what is active, important or spoken by Christ.
  Gold appears only inside ornament.
- Book faces for Scripture, headings and buttons; a quiet sans for small labels.
- The Jerusalem cross is plain rubric red.
- Copy is short and plain. No exclamation marks, no feature names to learn.

## Three sizes, one program

`Layout::of(window)` (`src/ui/kit.rs`) decides between the phone layout (under
720 px wide) and the desktop layout, and carries the safe-area insets. Views take
the layout as an argument; nothing else asks how wide the window is.

| | Desktop | Phone |
| --- | --- | --- |
| Navigation | tabs in the header | tab bar at the bottom, names optional |
| Panels | dialogs, popovers, sidebar | sheets from the bottom |
| Second language | columns | verse by verse |
| Letters practice | keyboard | letter keys pinned to the bottom |
| Next chapter | arrow keys, header | swipe, round buttons |

Anything touched with a finger is at least 44 px.

## Reading

`flow.rs` sets the text: paragraphs from the translation itself, poetry with
hanging indents, a drop cap three lines deep, words of Jesus in red. Verse
numerals are joined to the first word by a no-break space, so none is left at the
end of a line. `reader.rs` lays the chapter out in a virtualised list.

Two translations are matched by `parallel.rs`, which knows that psalms are
numbered differently in the Latin and Greek tradition and that some translations
join or split verses.

Hebrew, Arabic and Syriac are divided into lines by `flow.rs` itself and set from
the right, because GPUI wraps by position from the left.

The browser has no access to installed fonts. The web app starts with the Latin
and Greek faces and fetches one for another script (`web/fonts/scripts/`) when
the text first needs it.

## Vespers

`vespers.rs` arranges the day (verse, psalm, reading, memory, prayer) from the
settings; `vespers_view.rs` shows it. The verse of the day fills the page over a
painting (`paintings.rs`). The paintings are graded, and shaded in the app, so
that cream text keeps a contrast of at least 5:1 anywhere on them. Moving on is a
line at the end of the text, not a bar across the screen.

## Settings

Everything that can be set is in one place (`settings.rs`), behind the button at
the end of the header. The rest of the app shows only the translations and
commentaries someone has added (`AppState::library`) and links here for more.

- The list of available translations comes from `bible_api/catalog.rs`, one
  language at a time and the most widely used first.
- A favourite translation serves the verse of the day and search. Without one,
  that is the translation being read.
- Starting over erases `platform::own_dir()` and nothing outside it. Downloads
  still under way are told to stop first, so nothing old is written back.

A sheet has to `occlude()` what lies under it, or the page scrolls along.

## Loading

Anything on the device shows at once. Otherwise the chapter is fetched, then the
next one, then the whole translation (about 1.5 MB), after which every chapter
opens instantly and search covers all of it, online or not. `BibleApp::load_turn`
keeps a late answer from replacing a newer page.

A browser cannot block, so on the web callers first await
`BibleSource::ensure_*`, which fills the cache, and then run the same blocking
code as the desktop.

## Where things are

| | |
| --- | --- |
| `src/bible_api`, `src/commentary` | texts and their caches |
| `src/state` | everything the app remembers while running |
| `src/study`, `src/memorize`, `src/vespers.rs`, `src/prefs.rs` | what is saved |
| `src/platform` | files, network and storage on each platform |
| `src/ui/app.rs` | root view: loading, navigation, keyboard |
| `src/ui/chrome.rs`, `sheets.rs`, `verse_card.rs` | header and tab bar, sheets, actions on a verse |
| `src/ui/settings.rs` | settings, translations, commentaries, prayers, starting over |
| `src/ui/kit.rs` | buttons, switches, sheets, icons |
| `src/update.rs` | signed self-updates |
| `web/`, `docs/` | the web app's page and worker; the website |
