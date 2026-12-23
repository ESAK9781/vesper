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

`flow.rs` sets the text: paragraphs from the translation itself, poetry centred
line by line, a drop cap three lines deep, words of Jesus in red. Verse
numerals are joined to the first word by a no-break space, so none is left at the
end of a line. `reader.rs` lays the chapter out in a virtualised list.

A page that is left stays on screen until the next one has been fetched, then
gives way to it. Every reading style also applies to translations side by side:
verse by verse where numbers stand in the margin, otherwise paragraph by
paragraph. A selection remembers which translation it was made in
(`AppState::picked`), and a leaf follows verses that are being memorized in it.

Two translations are matched by `parallel.rs`, which knows that psalms are
numbered differently in the Latin and Greek tradition and that some translations
join or split verses.

Hebrew, Arabic and Syriac are divided into lines by `flow.rs` itself and set from
the right, because GPUI wraps by position from the left.

The browser has no access to installed fonts. The web app starts with the Latin
and Greek faces and fetches one for another script (`web/fonts/scripts/`) when
the text first needs it.

## Vespers

`vespers.rs` arranges the day (verse, prayer, psalm, reading, memory, prayer) from the
settings; `vespers_view.rs` shows it. The verse of the day fills the page over a
painting (`paintings.rs`). The paintings are graded, and shaded in the app, so
that cream text keeps a contrast of at least 5:1 anywhere on them. Moving on is a
line at the end of the text, not a bar across the screen.

The schedule lies a page below the verse. `pager.rs` decides what a scroll does
there: one gesture makes one move, and the momentum after it none. Whatever
Vespers opens is a detour (`BibleApp::start_detour`): the Read tab keeps its own
passage and scroll position, on disk as well.

## Memorize

The learner is never asked how well something went: every question can be answered
once, and the share that was right decides when the passage returns. What is shown
or looked up counts as not known. Reading comes before a new passage and is not a
success by itself. `scheduler.rs` puts passages learned earlier between the due
ones; those keep their date.

## Search

Results are read, not just listed: a reference shows its text and words show their
verses, both in the reader's favourite translation. Filters stay behind a small
"Advanced", which names the filter while one is on. Opening a result goes to the same
place in the translation being read, also where the numbering differs.

With "Fill in missing books" on, a translation borrows the books it lacks from the
best known one in its language that has them (`catalog::lenders`). A borrowed book
shows its true translation wherever a name or code stands. With it off, those books
appear nowhere.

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

## Reminders

Only the Android app can send them. A closed web page would need a server to wake
it, and Vesper has none: in a browser the page says so in one line, and on a
computer it is not there. All are off until chosen, and Android's question about
notifications comes with the first one.

`reminders.rs` holds the choices and writes the hand-over: the schedule, the
wording, the verses of the next 60 days, when each memory item is due, and
whether today is finished or has counted. `ui/reminders.rs` gives it to the phone
shortly after anything changes and whenever the app is left. The phone keeps its
own copy, and `Schedule.kt` decides from that when an alarm rings, without the page:

- Vespers comes until the day's is finished, Memorize only when something is due,
  Streak only if the day has not counted (`today_has_counted`). Days end at 4 am,
  as in Vespers, and so do their notifications.
- Each time comes once a day, whatever clock and time zone do, and not at all if it
  is more than 90 minutes late. While Vesper is on screen, only verses and prayer
  times come.
- Alarms are inexact, which needs no permission. Two are set for each moment: one
  is prompt while the phone is in use, the other also comes while it sleeps.
- Several reminders stand in one bundle, and a tap on it opens the newest. Android's
  own bundle would open nothing in particular.
- Every kind has its own channel. Where a locked phone hides private notifications,
  only the verse is readable.

Wording is quiet and never blames.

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
| `src/reminders.rs`, `src/ui/reminders.rs` | reminders: what is chosen and handed to the phone; their page |
| `src/ui/settings.rs` | settings, translations, commentaries, prayers, starting over |
| `src/ui/kit.rs` | buttons, switches, sheets, icons |
| `src/update.rs` | signed self-updates |
| `android/` | the app around the web build: files, updates, reminders; `bridge.js` lists what it offers the page |
| `web/`, `docs/` | the web app's page and worker; the website |
