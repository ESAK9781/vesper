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
| Search | dialog | tab |
| Places | sidebar | tab |
| Second language | columns | verse by verse |
| Letters and By heart | keyboard | letter keys pinned to the bottom |
| Next chapter | arrow keys, header | swipe, round buttons |

Anything touched with a finger is at least 44 px.

A phone less than 700 px high, such as an iPhone SE, is short (`Layout::short`):
bars and spacing shrink, and what is said elsewhere on the screen is left out (the
line over a chapter's title, what each reading style does). Below 360 px it is
narrow as well (`Layout::narrow`): "Aa" is then only in the settings while reading,
and a book's name gives way before its chapter number does. The letter keys of a
short phone are 40 px high, but still a finger's width from row to row. A verse
tapped where its card will be moves up out of the way.

What the tab bar opens is always a tab, never a sheet over it, and is found again
as it was left. The bar gives way only to a keyboard that leaves no room for it.
Android's back button returns from Search and Places to the tab before, and from a
passage opened there to the list it came from (`BibleApp::trail`).

## Reading

`flow.rs` sets the text: paragraphs from the translation itself, poetry centred
line by line, a drop cap three lines deep, words of Jesus in red. Verse
numerals are joined to the first word by a no-break space, so none is left at the
end of a line. `reader.rs` lays the chapter out in a virtualised list.

The words of Jesus are red in the same verses of every translation, whether or not
its publisher marked any. `data/red_letters.txt` lists where he speaks;
`bible_api/red_letters.rs` finds the exact beginning and end in each text. Others
quoting him stay black.

A page that is left stays on screen until the next one has been fetched, then
gives way to it. Every reading style also applies to translations side by side:
verse by verse where numbers stand in the margin, otherwise paragraph by
paragraph. A selection remembers which translation it was made in
(`AppState::picked`), and a thin grey line runs under verses that are being
memorized in it. A note has a golden line and the selection a red one on a tint;
a verse with a note that is also being memorized has a heavier golden line.

Two translations are matched by `parallel.rs`, which knows that psalms are
numbered differently in the Latin and Greek tradition and that some translations
join or split verses.

Hebrew, Arabic and Syriac are divided into lines by `flow.rs` itself and set from
the right, because GPUI wraps by position from the left.

The browser has no access to installed fonts. The web app starts with the Latin
and Greek faces and fetches one for another script (`web/fonts/scripts/`) when
the text first needs it.

## Places

A chapter's title stands alone. Its ribbon, star and share buttons, all round
icons, stand under its end. So that the last two are not a long scroll away, they
are also in the header of a desktop window at least 1100 px wide, and in the
ribbons' sheet on narrower ones. Vespers has none of them.

`places.rs` holds what a reader wants to find again: ribbons, favourites,
highlights, notes and the latest passages, in one list on every screen.

- A ribbon is a label and a place, one for each study. It goes along when its
  chapter is left for the next one, by whatever button, swipe or key, and over the
  end of a book. Going back, jumping and reading within Vespers leave it alone
  (`BibleApp::carry_ribbon`). Of several in one chapter, the one last used goes.
- The ribbon hangs from the header over the edge of the page, in rubric red, and is
  a faint outline where there is none. The line under a chapter's title names the
  one that goes along; the button at its end is filled.
- A favourite is a chapter or verses, kept with a star. It stays where it is.
- Saved places remember whose numbering they follow, so that a psalm is found in
  the Vulgate as well.
- What one tap takes away is not asked about but can be undone from the message
  (`toast_with_undo`), with everything that belonged to it.

## Vespers

`vespers.rs` arranges the day (verse, prayer, psalm, reading, memory, prayer) from the
settings, once a day; `vespers_view.rs` shows it. The verse of the day fills the page over a
painting (`paintings.rs`). The paintings are graded, and shaded in the app, so
that cream text keeps a contrast of at least 5:1 anywhere on them. Moving on is a
line at the end of the text, not a bar across the screen.

The office is the same all day, but its names follow the clock (`TimeOfDay`):
morning, midday or evening psalm. An office, a streak and time spent belong to
`vespers::today()`, which changes at four in the morning. The verse and the
painting go by the calendar date alone, so everyone has the same ones.

A timed office keeps to its time as a whole: the reading gets what the other
parts leave. `data/vespers/chapters.json` has the sections of every chapter with
their words (made by `scripts/chapter_sections.py`). A reading ends with a
chapter, unless a break between two sections comes clearly closer to the time. A
long psalm is spread over days. `plan_verse` and `psalm_verse` keep the place
within a chapter, and the reader then shows only that part.

`pace.rs` learns how long each kind of part takes the reader, compared with the
usual time, from the last fifteen times without the odd ones. Parts leafed
through or left open are not counted.

The schedule lies a page below the verse. `pager.rs` decides what a scroll does
there: one gesture makes one move, and the momentum after it none. Whatever
Vespers opens is a detour (`BibleApp::start_detour`): the Read tab keeps its own
passage and scroll position, on disk as well.

## Activity

`usage.rs` keeps seconds, offices, sessions and chapters by day in `usage.json`,
on the device only. Time counts while the window is in front, or on the web while
the page is on screen, and until some minutes after the last touch (`Clock`): ten
in Vespers, three in Read. It is booked before every change of place and saved
every half minute, when the page leaves the screen, and when the window closes or
the app quits. Saving adds what another open copy has saved in the meantime.

An office, a memorize session or five minutes in Read keep a day. One missed day
in seven is forgiven and shown as such; today never ends a streak. The tone is
calm: nothing is lost, nobody is told off. `AppState::streak`, `day_kept` and
`office_left` answer for the rest of the app.

## Prayers

`data/prayers/library.txt` holds the library, a prayer in several languages under
one id. `memorize/prayers.rs` reads it when it is first needed, without copying
the texts, and searches it. Vespers and the deck store `id::language`, so an id
never changes. `common_prayers()` is the handful everybody knows, for places that
go through all words of what they are given.

`src/ui/prayer_library.rs` is the only place to look through prayers. A row says
whether the prayer is in Vespers or the deck and changes either with one tap;
tapping the row itself unfolds the text beneath it, one at a time. A search looks
at titles, other names, authors and the text. It lists the chosen language first
and other languages only where their own words match. The Vespers settings show
only the prayers said there.

## Memorize

The deck is a list of single lines between hairlines: title, translation and
stage, a due mark, a thin bar of mastery and a cross to remove (which can be
undone). A tap practises. Passages with nothing left to learn are listed last,
under "Learned", even when a review is due.

The learner is never asked how well something went: every question can be answered
once, and the share that was right decides when the passage returns. What is shown
or looked up counts as not known. Reading comes before a new passage and is not a
success by itself.

**What comes up** (`scheduler.rs`). What is still being learned goes first, two steps
a day, and comes back daily until it was said by heart. While there is any of it, about
one question in four is a review and the other reviews wait; they come once nothing
being learned is due. After that a passage returns after 3, 8, 20 and more days, and
counts as mastered at three weeks. Mistakes while learning are not held against it,
and a lapse later on fades as the interval grows. Practice of a passage tapped in the
list stays with that passage (`FreeplayFilter::only`).

**Stages.** Read, Phrases, Hints (every word missing but for its first letter or two),
Gaps (most words missing), Letters (first letters, with blanks and punctuation shown),
By heart (first letters with nothing shown: no blanks, no number of words, no comma
before it is passed). In Hints the wrong words begin like the right one, so that its
first letters do not give it away; those of the reference would, and are not shown.

**A keyboard** answers as well as a tap: the first letter of the word, phrase or book,
or the number on the button. It is right if the right answer begins so, wrong if only
others do, and a slip that does nothing if none does. A key held down counts once.

**The reference** stands above the text and is asked for in every stage like the
words under it; typed, it is the initial of the book and then every digit. While it
is asked for, the opening words show which passage is meant. The name of a prayer
is only shown.

**Long texts** (over 60 words) are learned in portions of about 35, cut by
`portions.rs` at sentences rather than commas, never where there is no pause. A
portion goes through the stages up to Letters. From Gaps on the next one takes turns
with it, at least two stages behind, and goes on from there when its own time comes, so
that no portion begins from nothing. Once a portion is known, the seam to the one before
is practised, from the middle of one to the middle of the other. Once all are known they
are gone through by heart in overlapping windows. Only then is the whole asked for,
once; below 60% its windows come again first. Reviews ask for a window too, two at a
time and always other ones, and never for the whole. The rest of the text stands greyed
above and below the part, which is scrolled into view. A text already practised as a
whole before there were windows is only reviewed. Whoever replaces the text of an item
calls `MemoryItem::divide`.

**A mistake** must be noticed by someone looking at the keys. The passage shakes,
the line right above the keys and the key pressed turn red, the right word stands in
that line, and a phone buzzes. For half a second nothing is taken for an answer. A
word typed wrong has to be typed right to go on, and is counted once, so typing on
blindly does no harm. With reduced motion there is only the red. A desktop shows a
slight version of the same.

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

## Sharing

Whatever is read can be passed on or kept, as a picture or as a PDF. One small
sign opens it, at the place that names the text: beside a chapter's title and at
its end, on the card of a chosen verse, beside the verse of the day, and after the
source of a prayer. Search, the deck and the places have none, as they lead to the
passage. Commentaries are never exported.

The sheet (`src/ui/share.rs`) is the same everywhere: a look at the first page,
Share, which offers the picture first, and Download, which offers the PDF first.
Each names the other kind beside it. Where the system has no share menu (Linux,
some browsers), a single picture is copied instead.

`src/export` makes the files and knows nothing of the screen. It shapes and
arranges the text itself (`text.rs`, `page.rs`), so that a picture and a PDF come
from the same pages, and the same on every platform:

- A picture is 1080 wide and up to 1920 high, on the reader's paper. A longer text
  becomes several, with their numbers. Beyond `MOST_PICTURES` there is only the
  PDF, and the sheet says so. Nothing is ever cut.
- A PDF is on white, its page as wide as A4 and as high as Letter, so that it
  prints whole on both. Its text can be marked and copied, Hebrew and Arabic too.
- Chosen verses are set as a saying, in the middle of the page; everything else as
  in the reader, with its initial. The verse of the day stands on its painting.
- Each names the place, the translation and, small at the foot, Vesper.

`src/platform/share.rs` hands the files over. The page (`web/index.html`) does it
in a browser, and `Outgoing.kt` on Android.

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
| `src/study`, `src/memorize`, `src/vespers.rs`, `src/pace.rs`, `src/usage.rs`, `src/prefs.rs` | what is saved |
| `src/platform` | files, network and storage on each platform |
| `src/ui/app.rs` | root view: loading, navigation, keyboard |
| `src/ui/chrome.rs`, `sheets.rs`, `verse_card.rs` | header and tab bar, sheets, actions on a verse |
| `src/reminders.rs`, `src/ui/reminders.rs` | reminders: what is chosen and handed to the phone; their page |
| `src/export`, `src/ui/share.rs`, `src/platform/share.rs` | pictures and PDFs: making them, their sheet, handing them over |
| `src/ui/settings.rs` | settings, translations, commentaries, starting over |
| `src/ui/places.rs` | ribbons, favourites and the list of places |
| `src/ui/activity.rs` | counting time, and the page that shows it |
| `src/ui/prayer_library.rs` | the prayer library, and the prayers of Vespers |
| `src/ui/kit.rs` | buttons, switches, sheets, icons |
| `src/update.rs` | signed self-updates |
| `android/` | the app around the web build: files, sharing, updates, reminders; `bridge.js` lists what it offers the page |
| `web/`, `docs/` | the web app's page and worker; the website |
