//! Progressive learning stage exercises: missing words, phrase ordering and
//! first-letter recall, all with the reference as part of the text. All randomness is seeded from the text and the
//! number of earlier reviews, so an exercise looks the same every time it is
//! rebuilt but asks for something else the next time.
//!
//! Every question can be answered once. Exercises count what was right without
//! help; anything shown counts as not known.

use super::{LearningStage, SeededRng, prayers, stable_hash};
use crate::bible_api::bundled::bundled_library;
use crate::models::LanguageCode;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use unicode_normalization::char::is_combining_mark;
use unicode_segmentation::UnicodeSegmentation;

// ---------------------------------------------------------------------------
// Tokenization
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TokenKind {
    Word,
    Punct,
    Space,
}

/// A piece of the original text. Concatenating every token's `text`
/// reproduces the input exactly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    pub text: String,
    pub kind: TokenKind,
}

impl Token {
    pub fn is_word(&self) -> bool {
        self.kind == TokenKind::Word
    }
}

fn is_word_joiner(c: char) -> bool {
    matches!(c, '\'' | '’' | '-' | '‐' | '\u{05be}')
}

/// Split text into words, punctuation runs and whitespace runs. Apostrophes
/// and hyphens between letters stay inside the word (`Lord's`, `only-begotten`);
/// combining marks stay attached to their base letter.
pub fn tokenize(text: &str) -> Vec<Token> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let start = i;
        let kind = if c.is_alphanumeric() {
            i += 1;
            while i < chars.len() {
                let ch = chars[i];
                if ch.is_alphanumeric() || is_combining_mark(ch) {
                    i += 1;
                } else if is_word_joiner(ch)
                    && chars.get(i + 1).is_some_and(|n| n.is_alphanumeric())
                {
                    i += 2;
                } else {
                    break;
                }
            }
            TokenKind::Word
        } else if c.is_whitespace() {
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            TokenKind::Space
        } else {
            i += 1;
            while i < chars.len()
                && !chars[i].is_whitespace()
                && !chars[i].is_alphanumeric()
            {
                i += 1;
            }
            TokenKind::Punct
        };
        tokens.push(Token {
            text: chars[start..i].iter().collect(),
            kind,
        });
    }
    tokens
}

/// Fold a character to a lowercase base letter: `Ä -> a`, `ß -> s`,
/// `ō -> o`, `É -> e`, `æ -> a`. Unknown characters are lowercased.
pub fn fold_char(c: char) -> char {
    let lower = c.to_lowercase().next().unwrap_or(c);
    match lower {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'æ' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ĭ' | 'į' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'œ' => 'o',
        'ř' => 'r',
        'ß' | 'ś' | 'š' => 's',
        'ť' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ý' | 'ÿ' | 'ȳ' => 'y',
        'ž' | 'ź' | 'ż' => 'z',
        // Korean syllables would come apart into letters.
        '\u{ac00}'..='\u{d7a3}' => lower,
        other => {
            let mut base = None;
            unicode_normalization::char::decompose_canonical(other, |c| {
                base.get_or_insert(c);
            });
            base.unwrap_or(other)
        }
    }
}

/// Fold a whole word for lenient comparisons (cloze answers).
pub fn fold_word(word: &str) -> String {
    word.chars()
        .filter(|c| !is_combining_mark(*c))
        .map(fold_char)
        .collect()
}

/// Whether a typed letter stands for another, whatever its case and accents.
/// `latin` also takes `i/j` and `u/v` for the same (`Iesus` / `Jesus`,
/// `Uirgo` / `Virgo`).
fn letters_match(typed: char, expected: char, latin: bool) -> bool {
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    if lower(typed) == lower(expected) {
        return true;
    }
    let base = |c| match fold_char(c) {
        'j' if latin => 'i',
        'v' if latin => 'u',
        other => other,
    };
    base(typed) == base(expected)
}

fn is_latin(language: &LanguageCode) -> bool {
    super::normalize_language(language) == LanguageCode::latin()
}

/// Which option is meant by typing the first letter of its first word: the
/// right one, even if others begin with it as well. The number of a book, as
/// in `1 John`, is no letter. `None` if no option begins so.
fn typed_option<'a>(
    options: impl Iterator<Item = (&'a str, bool)>,
    typed: char,
    latin: bool,
) -> Option<usize> {
    let mut meant = None;
    for (i, (option, right)) in options.enumerate() {
        let first = option.chars().find(|c| c.is_alphabetic());
        if first.is_some_and(|first| letters_match(typed, first, latin)) {
            if right {
                return Some(i);
            }
            meant.get_or_insert(i);
        }
    }
    meant
}

/// The first letters of a word, which stand there as a guide: one if it has up
/// to four, two if it is longer, none if that would be all of it. Accents and
/// vowel points stay with their letter.
pub fn word_start(word: &str) -> &str {
    let letters = || {
        word.grapheme_indices(true).filter(|(_, g)| g.chars().any(char::is_alphanumeric))
    };
    let shown = match letters().count() {
        0 | 1 => return "",
        2..=4 => 0,
        _ => 1,
    };
    letters().nth(shown).map_or("", |(at, letter)| &word[..at + letter.len()])
}

const STOPWORDS: &[&str] = &[
    // English
    "a", "an", "and", "the", "of", "to", "in", "on", "at", "by", "for", "is", "it", "as", "be",
    "or", "but", "so", "that", "with", "from", "his", "my", "me", "we", "us", "our", "he", "i",
    "thy", "thou", "was", "are", "who", "all", "not", "will", "shall", "this", "into", "him",
    // German
    "der", "die", "das", "den", "dem", "des", "ein", "eine", "einen", "und", "zu", "im", "in",
    "an", "am", "auf", "mit", "von", "vom", "zur", "zum", "ist", "es", "er", "wie", "so", "uns",
    "dein", "mir", "mich", "ich", "du", "wir", "auch", "da",
    // Latin
    "et", "in", "ad", "a", "ab", "de", "ex", "e", "cum", "sed", "est", "non", "nos", "qui",
    "quae", "quod", "ut", "per", "sub", "me", "tu", "tua", "tuum", "sicut",
];

fn is_stopword(word: &str) -> bool {
    let w = word.to_lowercase();
    w.chars().count() <= 2 || STOPWORDS.contains(&w.as_str())
}

// ---------------------------------------------------------------------------
// What is asked for
// ---------------------------------------------------------------------------

/// What an exercise is about: a whole text, or some portions of a long one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Passage {
    /// The reference of a verse, or the name of a prayer.
    pub title: String,
    /// Whether the title is asked for like the words under it.
    pub asks_title: bool,
    pub text: String,
    /// The rest of a long text, before and after the passage.
    pub before: Option<String>,
    pub after: Option<String>,
    /// Which portions these are, such as "Part 2 of 5".
    pub part: Option<String>,
}

/// A reference taken apart, such as `1 John`, `4` and `7–8`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub book: String,
    pub chapter: u32,
    /// First and last verse.
    pub verses: Option<(u32, Option<u32>)>,
}

impl Reference {
    /// `None` if the title is not made of a book, a chapter and verses.
    pub fn parse(title: &str) -> Option<Self> {
        let (book, place) = title.trim().rsplit_once(char::is_whitespace)?;
        let (chapter, verses) = match place.split_once(':') {
            Some((chapter, verses)) => (chapter, Some(verses)),
            None => (place, None),
        };
        let verses = match verses.map(|v| v.split_once(['–', '-']).map_or((v, None), |(a, b)| (a, Some(b)))) {
            Some((first, last)) => {
                Some((first.parse().ok()?, last.map(str::parse).transpose().ok()?))
            }
            None => None,
        };
        let book = book.trim().to_string();
        (!book.is_empty()).then_some(Self { book, chapter: chapter.parse().ok()?, verses })
    }

    fn verse_label(&self) -> Option<String> {
        self.verses.map(|(first, last)| match last {
            Some(last) => format!("{first}–{last}"),
            None => first.to_string(),
        })
    }

    fn label(&self) -> String {
        match self.verse_label() {
            Some(verses) => format!("{} {}:{verses}", self.book, self.chapter),
            None => format!("{} {}", self.book, self.chapter),
        }
    }

    /// The same number of verses, `by` further on.
    fn verses_moved(&self, by: i64) -> Option<Self> {
        let moved = |n: u32| u32::try_from(i64::from(n) + by).ok().filter(|n| *n > 0);
        let (first, last) = self.verses?;
        let last = match last {
            Some(last) => Some(moved(last)?),
            None => None,
        };
        Some(Self { verses: Some((moved(first)?, last)), ..self.clone() })
    }

    fn chapter_moved(&self, by: i64) -> Option<Self> {
        let chapter = u32::try_from(i64::from(self.chapter) + by).ok().filter(|n| *n > 0)?;
        Some(Self { chapter, ..self.clone() })
    }

    /// The book, chapter and verses, each as one word to fill in.
    fn tokens(&self) -> Vec<Token> {
        let token = |text: String, kind| Token { text, kind };
        let mut out = vec![
            token(self.book.clone(), TokenKind::Word),
            token(" ".into(), TokenKind::Space),
            token(self.chapter.to_string(), TokenKind::Word),
        ];
        if let Some(verses) = self.verse_label() {
            out.push(token(":".into(), TokenKind::Punct));
            out.push(token(verses, TokenKind::Word));
        }
        out
    }

    /// Easily confused references, this one included, in no telling order.
    fn choices(&self, language: &LanguageCode, seed: u64) -> Vec<(String, bool)> {
        let mut rng = SeededRng::new(seed);
        let books = other_books(self, language, &mut rng);
        let mut others: Vec<Self> = [
            self.verses_moved(1),
            self.chapter_moved(1),
            books.first().map(|book| Self { book: book.clone(), ..self.clone() }),
            self.chapter_moved(-1),
            self.verses_moved(-1),
            self.chapter_moved(2),
            self.chapter_moved(3),
        ]
        .into_iter()
        .flatten()
        .collect();
        others.truncate(CHOICES - 1);
        let mut out = vec![(self.label(), true)];
        out.extend(others.iter().map(|o| (o.label(), false)));
        rng.shuffle(&mut out);
        out
    }

    /// Numbers near the chapter (`false`) or the verses (`true`), as labels.
    fn numbers_near(&self, verses: bool, rng: &mut SeededRng) -> Vec<String> {
        let mut near: Vec<String> = [1, -1, 2, -2, 3, 4, 5]
            .into_iter()
            .filter_map(|by| {
                if verses {
                    self.verses_moved(by)?.verse_label()
                } else {
                    Some(self.chapter_moved(by)?.chapter.to_string())
                }
            })
            .take(CHOICES - 1)
            .collect();
        near.push(if verses { self.verse_label().unwrap_or_default() } else { self.chapter.to_string() });
        rng.shuffle(&mut near);
        near
    }
}

/// Names of other books that have such a chapter, as a translation in the same
/// language has them, shuffled. Empty if none is at hand.
fn other_books(not: &Reference, language: &LanguageCode, rng: &mut SeededRng) -> Vec<String> {
    let language = super::normalize_language(language).0;
    let of_language = || bundled_library().iter().filter(|t| t.info.language == language);
    // Names differ between translations: those of the one the book is from.
    let source = of_language()
        .find(|t| t.books.iter().any(|b| b.name == not.book))
        .or_else(|| of_language().next());
    let mut books: Vec<String> = source
        .map(|t| {
            t.books
                .iter()
                .filter(|b| b.name != not.book && u32::from(b.chapter_count) >= not.chapter)
                .map(|b| b.name.clone())
                .collect()
        })
        .unwrap_or_default();
    rng.shuffle(&mut books);
    books
}

/// Where the text under the title begins, once it is put before it.
fn joined(mut heading: Vec<Token>, text: &str) -> (Vec<Token>, usize) {
    if !heading.is_empty() {
        heading.push(Token { text: "\n".into(), kind: TokenKind::Space });
    }
    let body = heading.len();
    heading.extend(tokenize(text));
    (heading, body)
}

// ---------------------------------------------------------------------------
// Cloze
// ---------------------------------------------------------------------------

/// How many questions were answered right without help, and how many there were.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    pub right: usize,
    pub total: usize,
}

impl Tally {
    fn of(known: impl Iterator<Item = Option<bool>>) -> Self {
        known.fold(Self::default(), |t, k| Self {
            right: t.right + usize::from(k == Some(true)),
            total: t.total + 1,
        })
    }

    pub fn accuracy(self) -> f32 {
        if self.total == 0 { 0.0 } else { self.right as f32 / self.total as f32 }
    }

    pub fn all_right(self) -> bool {
        self.right == self.total
    }
}

/// How many answers are offered at a time.
pub const CHOICES: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClozeBlank {
    /// Index into the exercise's tokens.
    pub token_index: usize,
    /// The hidden word among others.
    pub options: Vec<String>,
    /// `None` until answered; `Some(false)` after a wrong choice or if shown.
    pub known: Option<bool>,
}

/// Most words asked for in `ClozeMost`.
pub const MANY_BLANKS: usize = 24;

/// Fill-in-the-blank exercise. `WordStarts` hides every word but for its first
/// letter or two and asks for all of them; `ClozeMost` hides ~80% altogether,
/// preferring meaningful words over articles and prepositions. The learner
/// picks each word from a few.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClozeExercise {
    pub tokens: Vec<Token>,
    /// Where the text under the reference begins; 0 if that is not asked for.
    pub body: usize,
    pub blanks: Vec<ClozeBlank>,
    /// Token indices of words that are missing but not asked for. They appear
    /// once the learner is past them.
    pub veiled: Vec<usize>,
    /// The first letters of missing words are shown.
    guided: bool,
    latin: bool,
}

impl ClozeExercise {
    /// Long texts are asked in part, a different part each `round`.
    pub fn new(passage: &Passage, language: &LanguageCode, stage: LearningStage, round: u32) -> Self {
        let guided = stage <= LearningStage::WordStarts;
        let (ratio, limit) = if guided { (1.0, usize::MAX) } else { (0.8, MANY_BLANKS) };
        let reference = Some(&passage.title).filter(|_| passage.asks_title);
        let reference = reference.and_then(|title| Reference::parse(title));
        let heading = reference.as_ref().map_or(Vec::new(), Reference::tokens);
        let (tokens, body) = joined(heading, &passage.text);
        let words: Vec<usize> = (body..tokens.len()).filter(|&i| tokens[i].is_word()).collect();
        let seed = stable_hash(&passage.text) ^ (ratio * 1000.0) as u64;
        let mut rng = SeededRng::new(seed.wrapping_add(u64::from(round) << 32));

        let mut blanks = Vec::new();
        if let Some(reference) = &reference {
            let mut books = other_books(reference, language, &mut rng);
            books.truncate(CHOICES - 1);
            let mut parts = Vec::new();
            // Without other books to choose from, only the numbers are asked.
            if books.len() == CHOICES - 1 {
                books.push(reference.book.clone());
                rng.shuffle(&mut books);
                parts.push((0, books));
            }
            parts.push((2, reference.numbers_near(false, &mut rng)));
            if reference.verses.is_some() {
                parts.push((4, reference.numbers_near(true, &mut rng)));
            }
            blanks.extend(
                parts.into_iter().map(|(token_index, options)| ClozeBlank { token_index, options, known: None }),
            );
        }
        let latin = is_latin(language);
        if words.is_empty() {
            return Self { tokens, body, blanks, veiled: Vec::new(), guided, latin };
        }

        let target = ((words.len() as f32 * ratio).round() as usize).clamp(1, words.len());
        let mut ranked: Vec<(bool, u64, usize)> = words
            .iter()
            .map(|&i| (is_stopword(&tokens[i].text), rng.next_u64(), i))
            .collect();
        // Content words first (in seeded random order), stopwords last.
        ranked.sort();
        let mut chosen: Vec<usize> = ranked.into_iter().take(target).map(|r| r.2).collect();
        rng.shuffle(&mut chosen);
        let mut veiled = chosen.split_off(limit.min(chosen.len()));
        chosen.sort_unstable();
        veiled.sort_unstable();

        if guided {
            let pool = GuidedPool::new(passage, language);
            blanks.extend(chosen.into_iter().map(|token_index| ClozeBlank {
                token_index,
                options: pool.options(&tokens[token_index].text, &mut rng),
                known: None,
            }));
            return Self { tokens, body, blanks, veiled, guided, latin };
        }

        // Other words to choose from: those of the text itself, then of the
        // prayers in its language, then whatever there is.
        let language = super::normalize_language(language).0;
        let mut pool: Vec<(u8, String)> =
            words.iter().map(|&i| (0, tokens[i].text.clone())).collect();
        for prayer in prayers::common_prayers() {
            let source = if prayer.language == language { 0 } else { 1 };
            pool.extend(
                tokenize(prayer.text).into_iter().filter(Token::is_word).map(|t| (source, t.text)),
            );
        }
        blanks.extend(chosen.into_iter().map(|token_index| ClozeBlank {
            token_index,
            options: word_options(&tokens[token_index].text, &pool, &mut rng),
            known: None,
        }));
        Self { tokens, body, blanks, veiled, guided, latin }
    }

    /// The first letters of a token that are shown while it is missing. The
    /// reference has none: they would give it away.
    pub fn guide(&self, token: usize) -> &str {
        if self.guided && token >= self.body { word_start(&self.tokens[token].text) } else { "" }
    }

    /// Whether the word at a token is still missing without being asked for.
    pub fn is_veiled(&self, token: usize) -> bool {
        self.veiled.binary_search(&token).is_ok()
            && self.current().is_some_and(|b| token > self.blanks[b].token_index)
    }

    pub fn answer(&self, blank: usize) -> &str {
        &self.tokens[self.blanks[blank].token_index].text
    }

    /// The blank to fill next.
    pub fn current(&self) -> Option<usize> {
        self.blanks.iter().position(|b| b.known.is_none())
    }

    /// Fills the current blank with one of its options.
    pub fn choose(&mut self, option: usize) -> Option<bool> {
        let current = self.current()?;
        let right = self.blanks[current].options.get(option)? == self.answer(current);
        self.blanks[current].known = Some(right);
        Some(right)
    }

    /// The option meant by typing its first letter. `None` if there is none.
    pub fn typed(&self, letter: char) -> Option<usize> {
        let current = self.current()?;
        let answer = self.answer(current);
        let options = self.blanks[current].options.iter();
        typed_option(options.map(|o| (o.as_str(), o == answer)), letter, self.latin)
    }

    /// Fills in what is left; it counts as not known.
    pub fn show_rest(&mut self) {
        for blank in &mut self.blanks {
            blank.known.get_or_insert(false);
        }
    }

    pub fn tally(&self) -> Tally {
        Tally::of(self.blanks.iter().map(|b| b.known))
    }
}

/// `answer` among other words of its kind, so that it does not stand out.
fn word_options(answer: &str, pool: &[(u8, String)], rng: &mut SeededRng) -> Vec<String> {
    let capital = |w: &str| w.chars().next().is_some_and(char::is_uppercase);
    let mut ranked: Vec<_> = pool
        .iter()
        .map(|(source, word)| {
            (
                *source,
                is_stopword(word) != is_stopword(answer),
                capital(word) != capital(answer),
                rng.next_u64(),
                word,
            )
        })
        .collect();
    ranked.sort();
    let mut options = vec![answer.to_string()];
    for (.., word) in ranked {
        if options.len() == CHOICES {
            break;
        }
        if options.iter().all(|o| fold_word(o) != fold_word(word)) {
            options.push(word.clone());
        }
    }
    rng.shuffle(&mut options);
    options
}

/// Words to choose from where the first letters of the answer are shown.
struct GuidedPool {
    words: Vec<GuidedWord>,
}

struct GuidedWord {
    /// 0 for the text itself, 1 for prayers in its language, 2 for others.
    source: u8,
    text: String,
    folded: String,
}

impl GuidedPool {
    fn new(passage: &Passage, language: &LanguageCode) -> Self {
        let mut seen = BTreeSet::new();
        let mut words = Vec::new();
        let mut add = |source: u8, text: &str| {
            for token in tokenize(text).into_iter().filter(Token::is_word) {
                if seen.insert(token.text.clone()) {
                    words.push(GuidedWord { source, folded: fold_word(&token.text), text: token.text });
                }
            }
        };
        // The text itself is all of it, also where only a portion is asked for.
        for part in [Some(&passage.text), passage.before.as_ref(), passage.after.as_ref()] {
            add(0, part.map_or("", String::as_str));
        }
        prayers::prayers_for_language(language).for_each(|p| add(1, p.text));
        prayers::common_prayers().iter().for_each(|p| add(2, p.text));
        Self { words }
    }

    /// `answer` among words its first letters could stand for as well, so that
    /// they do not give it away. Those that begin otherwise come last.
    fn options(&self, answer: &str, rng: &mut SeededRng) -> Vec<String> {
        let guide = word_start(answer);
        let (start, whole) = (fold_word(guide), fold_word(answer));
        let first = whole.chars().next();
        let likeness = |word: &GuidedWord| {
            if guide.is_empty() && word.source == 2 {
                // A single letter of another language, or even alphabet.
                3
            } else if word_start(&word.text) == guide {
                0
            } else if !start.is_empty() && word.folded.starts_with(&start) {
                1
            } else if word.folded.chars().next() == first {
                2
            } else {
                3
            }
        };
        let (mut alike, mut others) = (Vec::new(), Vec::new());
        for word in &self.words {
            let like = likeness(word);
            // The blank shows about how long the word is.
            let length = word.folded.chars().count().abs_diff(whole.chars().count()) > 3;
            let kind = is_stopword(&word.text) != is_stopword(answer);
            let rank = (like, word.source, length, kind, rng.next_u64());
            if like < 3 { &mut alike } else { &mut others }.push((rank, word));
        }
        let mut options = vec![answer.to_string()];
        let mut taken = vec![&whole];
        for ranked in [&mut alike, &mut others] {
            if options.len() == CHOICES {
                break;
            }
            ranked.sort_by_key(|(rank, _)| *rank);
            for (_, word) in ranked {
                if options.len() < CHOICES && !taken.contains(&&word.folded) {
                    taken.push(&word.folded);
                    options.push(word.text.clone());
                }
            }
        }
        rng.shuffle(&mut options);
        options
    }
}

// ---------------------------------------------------------------------------
// Phrase order
// ---------------------------------------------------------------------------

/// Split text into natural phrases of 3–6 words, breaking at punctuation
/// where possible. A text of a single phrase is split into its words.
pub fn split_phrases(text: &str) -> Vec<String> {
    const MIN: usize = 3;
    const MAX: usize = 6;
    // Each unit = one word plus any following punctuation/whitespace.
    let mut units: Vec<(String, bool)> = Vec::new(); // (text, ends_clause)
    for tok in tokenize(text.trim()) {
        match tok.kind {
            TokenKind::Word => units.push((tok.text, false)),
            _ => {
                if let Some(last) = units.last_mut() {
                    if tok.kind == TokenKind::Punct
                        && tok.text.chars().any(|c| ",;:.!?—–".contains(c))
                    {
                        last.1 = true;
                    }
                    last.0.push_str(&tok.text);
                } else {
                    units.push((tok.text, false)); // leading punctuation
                }
            }
        }
    }

    let mut chunks: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for (unit, ends_clause) in units {
        current.push(unit);
        if current.len() >= MAX || (current.len() >= MIN && ends_clause) {
            chunks.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        chunks.push(current);
    }

    // Rebalance a short trailing chunk.
    if chunks.len() >= 2 && chunks.last().is_some_and(|c| c.len() < MIN) {
        let last = chunks.pop().unwrap_or_default();
        let mut prev = chunks.pop().unwrap_or_default();
        prev.extend(last);
        if prev.len() <= MAX {
            chunks.push(prev);
        } else {
            let split = prev.len().div_ceil(2);
            let tail = prev.split_off(split);
            chunks.push(prev);
            chunks.push(tail);
        }
    }

    // Too short to cut into phrases: word by word.
    if let [only] = chunks.as_slice() {
        chunks = only.iter().map(|unit| vec![unit.clone()]).collect();
    }

    chunks
        .into_iter()
        .map(|c| c.concat().trim().to_string())
        .filter(|c| !c.is_empty())
        .collect()
}

/// Put a passage together again: which phrase comes next? A wrong pick counts
/// against the phrase that belonged there, which then takes its place, so one
/// slip does not spoil the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhraseOrderExercise {
    /// Phrases in their correct order.
    pub phrases: Vec<String>,
    /// For each phrase in place, whether it was picked. `None` if there was
    /// nothing to choose.
    pub placed: Vec<Option<bool>>,
    /// If the reference is the first phrase, those it is chosen from.
    references: Vec<(String, bool)>,
    latin: bool,
}

impl PhraseOrderExercise {
    pub fn new(passage: &Passage, language: &LanguageCode) -> Self {
        let mut phrases = split_phrases(&passage.text);
        let mut references = Vec::new();
        if passage.asks_title && let Some(reference) = Reference::parse(&passage.title) {
            references = reference.choices(language, stable_hash(&passage.title));
            phrases.insert(0, passage.title.clone());
        }
        let mut exercise = Self { phrases, placed: Vec::new(), references, latin: is_latin(language) };
        exercise.place_obvious();
        exercise
    }

    /// Whether the first phrase is the reference.
    pub fn asks_title(&self) -> bool {
        !self.references.is_empty()
    }

    /// What there is to choose from, and which of it is right.
    pub fn options(&self) -> Vec<(String, bool)> {
        if self.placed.is_empty() && self.asks_title() {
            return self.references.clone();
        }
        let next = self.placed.len();
        self.next_phrases().into_iter().map(|i| (self.phrases[i].clone(), i == next)).collect()
    }

    /// The next few phrases, shuffled: indices into `phrases`.
    fn next_phrases(&self) -> Vec<usize> {
        let mut options: Vec<usize> = Vec::new();
        for i in self.placed.len()..self.phrases.len() {
            if options.len() < CHOICES && options.iter().all(|&o| self.phrases[o] != self.phrases[i]) {
                options.push(i);
            }
        }
        if let Some(&next) = options.first() {
            SeededRng::new(stable_hash(&self.phrases[next]) ^ next as u64).shuffle(&mut options);
        }
        options
    }

    /// Picks from [`Self::options`]. Returns whether it was the next phrase.
    pub fn choose(&mut self, option: usize) -> Option<bool> {
        let right = self.options().get(option)?.1;
        self.placed.push(Some(right));
        if self.placed.len() == 1 && self.asks_title() && self.phrases.len() > 1 {
            // The opening words stood under the question.
            self.placed.push(None);
        }
        self.place_obvious();
        Some(right)
    }

    /// The option meant by typing the first letter of its first word. `None` if
    /// there is none.
    pub fn typed(&self, letter: char) -> Option<usize> {
        let options = self.options();
        typed_option(options.iter().map(|(text, right)| (text.as_str(), *right)), letter, self.latin)
    }

    fn place_obvious(&mut self) {
        while self.options().len() == 1 {
            self.placed.push(None);
        }
    }

    pub fn is_complete(&self) -> bool {
        self.placed.len() == self.phrases.len()
    }

    /// Puts the rest in place; it counts as not known.
    pub fn show_rest(&mut self) {
        while !self.is_complete() {
            let wrong = self.options().iter().position(|(_, right)| !right);
            self.choose(wrong.unwrap_or(0));
        }
    }

    pub fn tally(&self) -> Tally {
        // Including the questions still to come.
        let mut whole = self.clone();
        whole.show_rest();
        Tally::of(whole.placed.into_iter().filter(Option::is_some))
    }
}

// ---------------------------------------------------------------------------
// First letters
// ---------------------------------------------------------------------------

/// Result of typing one character in the first-letter exercise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstLetterOutcome {
    /// The current word was right; more words remain.
    Matched,
    /// Wrong letter; the word is shown, and has to be typed to go on.
    Missed,
    /// The last word was right (also returned for input after completion).
    Completed,
    /// Whitespace/punctuation/control input that is neither right nor wrong.
    Ignored,
}

/// Type only the first letter of each word, and every digit of a reference.
///
/// A wrong letter shows the word, which counts as not known, and the word then
/// has to be typed after all. Someone who types on without looking therefore
/// stays where the mistake was, and it is counted once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstLetterExercise {
    pub tokens: Vec<Token>,
    /// Where the text under the reference begins; 0 if that is not asked for.
    pub body: usize,
    /// Token indices of words, in order.
    pub word_indices: Vec<usize>,
    /// For each word so far, whether its letter came at the first try.
    pub known: Vec<bool>,
    /// The last of those was just shown, and is to be typed.
    pub retype: bool,
    /// Nothing is given away about what is still to come.
    pub by_heart: bool,
    latin: bool,
}

/// A reference as it is typed: words, and each digit by itself.
fn typed_reference(title: &str) -> Vec<Token> {
    let mut out = Vec::new();
    for token in tokenize(title) {
        if token.is_word() && token.text.chars().all(|c| c.is_ascii_digit() || c == '-') {
            out.extend(token.text.chars().map(|c| Token {
                text: c.to_string(),
                kind: if c == '-' { TokenKind::Punct } else { TokenKind::Word },
            }));
        } else {
            out.push(token);
        }
    }
    out
}

impl FirstLetterExercise {
    pub fn new(passage: &Passage, language: &LanguageCode, by_heart: bool) -> Self {
        let heading = if passage.asks_title { typed_reference(&passage.title) } else { Vec::new() };
        let (tokens, body) = joined(heading, &passage.text);
        let word_indices = (0..tokens.len()).filter(|&i| tokens[i].is_word()).collect();
        Self {
            tokens,
            body,
            word_indices,
            known: Vec::new(),
            retype: false,
            by_heart,
            latin: is_latin(language),
        }
    }

    pub fn word_count(&self) -> usize {
        self.word_indices.len()
    }

    pub fn is_complete(&self) -> bool {
        self.at() >= self.word_indices.len()
    }

    /// Which word is to be typed.
    pub fn at(&self) -> usize {
        self.known.len() - usize::from(self.retype)
    }

    pub fn current_word(&self) -> Option<&str> {
        self.word_indices.get(self.at()).map(|&i| self.tokens[i].text.as_str())
    }

    /// Whether the word to be typed is part of the reference.
    pub fn asks_title(&self) -> bool {
        self.word_indices.get(self.at()).is_some_and(|&i| i < self.body)
    }

    /// Handle one typed character.
    pub fn handle_char(&mut self, ch: char) -> FirstLetterOutcome {
        if self.is_complete() {
            return FirstLetterOutcome::Completed;
        }
        if !ch.is_alphanumeric() {
            return FirstLetterOutcome::Ignored;
        }
        let Some(expected) = self.current_word().and_then(|w| w.chars().next()) else {
            return FirstLetterOutcome::Completed;
        };
        if !letters_match(ch, expected, self.latin) {
            if !self.retype {
                self.show_word();
            }
            return FirstLetterOutcome::Missed;
        }
        if self.retype {
            self.retype = false;
        } else {
            self.known.push(true);
        }
        if self.is_complete() { FirstLetterOutcome::Completed } else { FirstLetterOutcome::Matched }
    }

    fn show_word(&mut self) {
        self.known.push(false);
        self.retype = true;
    }

    /// Shows the current word, which then counts as not known; asked again, it
    /// goes on to the next.
    pub fn peek(&mut self) {
        self.retype = false;
        if !self.is_complete() {
            self.show_word();
        }
    }

    /// Shows all that is left; it counts as not known.
    pub fn show_rest(&mut self) {
        self.known.resize(self.word_indices.len(), false);
        self.retype = false;
    }

    pub fn tally(&self) -> Tally {
        Tally {
            right: self.known.iter().filter(|k| **k).count(),
            total: self.word_indices.len(),
        }
    }

    /// Rows of on-screen keys with every letter this text needs.
    pub fn keys(&self) -> Vec<Vec<char>> {
        let first: BTreeSet<char> = self
            .word_indices
            .iter()
            .filter_map(|&i| self.tokens[i].text.chars().next())
            .map(fold_char)
            .collect();
        let digits = first.iter().any(char::is_ascii_digit);
        let (latin, other): (Vec<char>, Vec<char>) = first
            .into_iter()
            .filter(|c| !c.is_ascii_digit())
            .partition(char::is_ascii_lowercase);
        // All of them, so as not to tell which are needed.
        let mut rows: Vec<Vec<char>> = Vec::new();
        if digits {
            rows.push("1234567890".chars().collect());
        }
        rows.extend(other.chunks(9).map(<[char]>::to_vec));
        if !latin.is_empty() {
            rows.extend(["qwertyuiop", "asdfghjkl", "zxcvbnm"].map(|row| row.chars().collect()));
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JOHN_3_16: &str = "For God so loved the world that He gave His one and only Son, that everyone who believes in Him shall not perish but have eternal life.";

    #[test]
    fn tokenize_roundtrips_and_keeps_apostrophes() {
        let text = "\"Our Father,\" the Lord's prayer — only-begotten Son!";
        let toks = tokenize(text);
        assert_eq!(toks.iter().map(|t| t.text.as_str()).collect::<String>(), text);
        let words: Vec<&str> = toks.iter().filter(|t| t.is_word()).map(|t| t.text.as_str()).collect();
        assert_eq!(words, ["Our", "Father", "the", "Lord's", "prayer", "only-begotten", "Son"]);
    }

    #[test]
    fn tokenize_keeps_combining_marks_in_word() {
        let decomposed = "Gru\u{308}n ist";
        let words: Vec<String> = tokenize(decomposed)
            .into_iter()
            .filter(|t| t.is_word())
            .map(|t| t.text)
            .collect();
        assert_eq!(words.len(), 2);
        assert_eq!(fold_word(&words[0]), "grun");
    }

    fn passage(text: &str) -> Passage {
        Passage { text: text.into(), ..Passage::default() }
    }

    fn cloze(text: &str, stage: LearningStage, round: u32) -> ClozeExercise {
        ClozeExercise::new(&passage(text), &LanguageCode::english(), stage, round)
    }

    fn phrases(text: &str) -> PhraseOrderExercise {
        PhraseOrderExercise::new(&passage(text), &LanguageCode::english())
    }

    fn letters_of(passage: &Passage) -> FirstLetterExercise {
        FirstLetterExercise::new(passage, &LanguageCode::english(), false)
    }

    fn letters(text: &str) -> FirstLetterExercise {
        letters_of(&passage(text))
    }

    #[test]
    fn gaps_leave_out_most_words() {
        let gaps = cloze(JOHN_3_16, LearningStage::ClozeMost, 0);
        assert_eq!(gaps.blanks.len(), 22);
        assert_eq!(gaps, cloze(JOHN_3_16, LearningStage::ClozeMost, 0));
        assert_ne!(gaps, cloze(JOHN_3_16, LearningStage::ClozeMost, 1), "asks for others next time");
        assert!(gaps.blanks.windows(2).all(|w| w[0].token_index < w[1].token_index));
        assert!((0..gaps.tokens.len()).all(|t| gaps.guide(t).is_empty()));
        // Long texts do not go on for ever.
        let long = prayers::find_prayer("lords-prayer", &LanguageCode::english()).unwrap().text;
        let most = cloze(long, LearningStage::ClozeMost, 0);
        assert_eq!((most.blanks.len(), most.veiled.len()), (MANY_BLANKS, 33));
        // What is not asked for appears on the way.
        let mut most = most;
        while let Some(blank) = most.current() {
            let at = most.blanks[blank].token_index;
            assert!(most.veiled.iter().all(|&t| most.is_veiled(t) == (t > at)));
            most.choose(0);
        }
        assert!(!most.veiled.iter().any(|&t| most.is_veiled(t)));
    }

    #[test]
    fn hints_ask_for_every_word_in_turn() {
        let creed = prayers::find_prayer("lords-prayer", &LanguageCode::english()).unwrap().text;
        for text in [JOHN_3_16, creed, "Amen", "בְּרֵאשִׁית בָּרָא אֱלֹהִים"] {
            let hints = cloze(text, LearningStage::WordStarts, 0);
            let words: Vec<usize> =
                (0..hints.tokens.len()).filter(|&t| hints.tokens[t].is_word()).collect();
            assert_eq!(hints.blanks.iter().map(|b| b.token_index).collect::<Vec<_>>(), words);
            assert!(hints.veiled.is_empty());
            assert_eq!(hints, cloze(text, LearningStage::WordStarts, 0));
        }
    }

    #[test]
    fn a_word_starts_with_a_letter_or_two_and_never_all_of_it() {
        for (word, start) in [
            ("I", ""),
            ("in", "i"),
            ("God", "G"),
            ("love", "l"),
            ("loved", "lo"),
            ("I'll", "I"),
            ("Übel", "Ü"),
            ("U\u{308}bel", "U\u{308}"),
            ("erlo\u{308}se", "er"),
            ("l’Éternel", "l’É"),
            ("ὁ", ""),
            ("ἀρχῇ", "ἀ"),
            ("λόγος", "λό"),
            // Points and accents stay with their letters.
            ("לֹא", "לֹ"),
            ("בְּרֵאשִׁית", "בְּרֵ"),
            ("ٱللَّهُ", "ٱ"),
            ("ٱلسَّمَاوَاتِ", "ٱل"),
            ("天", ""),
            ("起初", "起"),
        ] {
            assert_eq!(word_start(word), start, "{word}");
        }
        for prayer in prayers::builtin_prayers() {
            for word in tokenize(prayer.text).iter().filter(|t| t.is_word()) {
                assert!(word_start(&word.text).len() < word.text.len());
            }
        }
    }

    #[test]
    fn the_first_letters_do_not_give_the_word_away() {
        let own = |id, language: &LanguageCode| prayers::find_prayer(id, language).unwrap().text;
        let (english, latin, german) = (LanguageCode::english(), LanguageCode::latin(), LanguageCode::german());
        for (text, language) in [
            (JOHN_3_16, &english),
            (own("lords-prayer", &english), &english),
            (own("lords-prayer", &latin), &latin),
            (own("lords-prayer", &german), &german),
        ] {
            let hints = ClozeExercise::new(&passage(text), language, LearningStage::WordStarts, 0);
            for (i, blank) in hints.blanks.iter().enumerate() {
                let answer = hints.answer(i);
                // The German prayers are few, and have no four words with "Kr".
                let all = fold_word(word_start(answer));
                let start = if language == &german { all.chars().take(1).collect() } else { all };
                let fitting = blank.options.iter().filter(|o| fold_word(o).starts_with(&start)).count();
                assert_eq!(fitting, CHOICES, "{answer}: {:?}", blank.options);
            }
        }
        // Those of the text itself come before others that fit as well, also
        // from the parts of it that are not asked for.
        let part = Passage {
            before: Some("Grain, grapes and grass".into()),
            ..passage("Great is the gift.")
        };
        let hints = ClozeExercise::new(&part, &english, LearningStage::WordStarts, 0);
        let options: BTreeSet<_> = hints.blanks[0].options.iter().map(String::as_str).collect();
        assert!(options.contains("Great") && options.contains("Grain"), "{options:?}");
        let greek = LanguageCode("grc".into());
        let article = ClozeExercise::new(&passage("ὁ λόγος ἦν πρὸς τὸν θεόν"), &greek, LearningStage::WordStarts, 0);
        assert!(article.blanks[0].options.iter().all(|o| !o.is_ascii()), "{:?}", article.blanks[0].options);
        // With nothing alike there are still four.
        let hebrew = cloze("מִזְמוֹר לְדָוִד יְהוָה רֹעִי", LearningStage::WordStarts, 0);
        assert!(hebrew.blanks.iter().all(|b| b.options.len() == CHOICES));
        assert!(hebrew.blanks[0].options.iter().all(|o| o.chars().any(|c| ('א'..='ת').contains(&c))));
    }

    #[test]
    fn an_option_is_meant_by_its_first_letter() {
        let meant = |options: &[(&str, bool)], letter, latin| typed_option(options.iter().copied(), letter, latin);
        let words = [("Son", false), ("God", false), ("gave", true), ("“Élan”", false), ("Λόγος", false)];
        assert_eq!(meant(&words, 'g', false), Some(2), "the right one, though another begins so too");
        assert_eq!(meant(&words, 'G', false), Some(2));
        assert_eq!(meant(&words, 's', false), Some(0));
        assert_eq!(meant(&words, 'e', false), Some(3));
        assert_eq!(meant(&words, 'λ', false), Some(4));
        assert_eq!(meant(&words, 'x', false), None);
        // The number of a book is no letter, and numbers have none.
        assert_eq!(meant(&[("1 John", true), ("2 Peter", false)], 'j', false), Some(0));
        assert_eq!(meant(&[("16", true), ("17", false)], 'e', false), None);
        assert_eq!(meant(&[("בְּרֵאשִׁית", true), ("אֱלֹהִים", false)], 'א', false), Some(1));
        assert_eq!(meant(&[("Iesus", true)], 'j', true), Some(0));
        assert_eq!(meant(&[("Iesus", true)], 'j', false), None);
    }

    #[test]
    fn first_letters_choose_words_and_phrases() {
        for stage in [LearningStage::WordStarts, LearningStage::ClozeMost] {
            let mut ex = cloze("Für Gott, “Übel” und Élan!", stage, 0);
            while let Some(blank) = ex.current() {
                let first = fold_char(ex.answer(blank).chars().next().unwrap());
                let option = ex.typed(first).unwrap();
                assert_eq!(ex.choose(option), Some(true));
            }
            assert!(ex.tally().all_right());
            assert_eq!(ex.typed('a'), None);
        }
        let mut ex = phrases("Our Father who art in heaven, “Hallowed be thy name.” Thy kingdom come now");
        while !ex.is_complete() {
            let next = &ex.phrases[ex.placed.len()];
            let first = next.chars().find(|c| c.is_alphabetic()).unwrap();
            let option = ex.typed(first).unwrap();
            assert_eq!(ex.choose(option), Some(true));
        }
        assert!(ex.tally().all_right());
    }

    #[test]
    fn cloze_options_hold_the_answer_once() {
        let stages = [LearningStage::WordStarts, LearningStage::ClozeMost];
        for (text, stage) in [JOHN_3_16, "Jesus wept.", "Amen", "Dios es amor", "I am"]
            .into_iter()
            .flat_map(|text| stages.map(|stage| (text, stage)))
        {
            let c = cloze(text, stage, 0);
            for (i, blank) in c.blanks.iter().enumerate() {
                let folded: BTreeSet<_> = blank.options.iter().map(|o| fold_word(o)).collect();
                assert_eq!(folded.len(), CHOICES, "{:?}", blank.options);
                assert_eq!(blank.options.iter().filter(|o| *o == c.answer(i)).count(), 1);
            }
        }
    }

    #[test]
    fn cloze_counts_only_right_first_choices() {
        let mut c = cloze(JOHN_3_16, LearningStage::ClozeMost, 0);
        let pick = |c: &ClozeExercise, right: bool| {
            let i = c.current().unwrap();
            c.blanks[i].options.iter().position(|o| (o == c.answer(i)) == right).unwrap()
        };
        for right in [true, false, true] {
            let option = pick(&c, right);
            assert_eq!(c.choose(option), Some(right));
        }
        assert_eq!(c.choose(9), None, "no such option");
        assert_eq!(c.current(), Some(3), "a wrong word is not asked again");
        c.show_rest();
        assert_eq!(c.current(), None);
        assert_eq!(c.choose(0), None);
        assert_eq!(c.tally(), Tally { right: 2, total: 22 });
    }


    #[test]
    fn phrase_split_sizes_and_order() {
        let phrases = split_phrases(JOHN_3_16);
        assert!(phrases.len() >= 3);
        for p in &phrases {
            let n = tokenize(p).iter().filter(|t| t.is_word()).count();
            assert!((3..=6).contains(&n), "bad chunk {p:?} ({n} words)");
        }
        assert_eq!(phrases.join(" "), JOHN_3_16);
        // Short text: word by word.
        assert_eq!(split_phrases("Jesus wept."), ["Jesus", "wept."]);
        // Trailing short chunk is rebalanced.
        for p in split_phrases("one two three four five six seven") {
            let n = p.split_whitespace().count();
            assert!((3..=6).contains(&n), "{p}");
        }
    }

    #[test]
    fn phrase_order_counts_misplaced_phrases() {
        let mut ex = phrases(JOHN_3_16);
        let n = ex.phrases.len();
        assert_eq!(ex.tally(), Tally { right: 0, total: n - 1 });
        let pick = |ex: &PhraseOrderExercise, right: bool| {
            ex.options().iter().position(|o| o.1 == right).unwrap()
        };
        let wrong = pick(&ex, false);
        assert_eq!(ex.choose(wrong), Some(false));
        assert_eq!(ex.placed, [Some(false)], "the right phrase takes its place");
        while !ex.is_complete() {
            let right = pick(&ex, true);
            assert_eq!(ex.choose(right), Some(true));
        }
        // The last phrase is not a question.
        assert_eq!(ex.tally(), Tally { right: n - 2, total: n - 1 });
        assert_eq!(ex.choose(0), None);

        let mut given_up = phrases(JOHN_3_16);
        given_up.show_rest();
        assert_eq!(given_up.tally(), Tally { right: 0, total: n - 1 });
        // A single word leaves nothing to ask.
        assert_eq!(phrases("Amen.").tally().total, 0);
        assert!(phrases("Holy, holy, holy").options().len() != 1);
    }

    #[test]
    fn first_letters_count_misses_and_peeks() {
        let mut ex = letters("Jesus wept. \"Amen, amen, amen!\"");
        assert_eq!(ex.word_count(), 5);
        assert_eq!(ex.handle_char('j'), FirstLetterOutcome::Matched);
        assert_eq!(ex.handle_char(' '), FirstLetterOutcome::Ignored);
        // Typing on without looking does no more harm.
        for wrong in ['x', 'a', 'a'] {
            assert_eq!(ex.handle_char(wrong), FirstLetterOutcome::Missed);
            assert_eq!((ex.current_word(), ex.known.len()), (Some("wept"), 2));
        }
        assert_eq!(ex.handle_char('W'), FirstLetterOutcome::Matched);
        ex.peek();
        assert!(ex.retype);
        ex.peek();
        assert_eq!(ex.known, [true, false, false, false]);
        assert_eq!(ex.handle_char('a'), FirstLetterOutcome::Matched);
        assert_eq!(ex.handle_char('x'), FirstLetterOutcome::Missed);
        assert!(!ex.is_complete(), "the last word is typed as well");
        assert_eq!(ex.handle_char('a'), FirstLetterOutcome::Completed);
        assert_eq!(ex.handle_char('z'), FirstLetterOutcome::Completed);
        assert_eq!(ex.tally(), Tally { right: 1, total: 5 });

        let mut given_up = letters("Jesus wept.");
        given_up.handle_char('j');
        given_up.show_rest();
        assert_eq!(given_up.tally(), Tally { right: 1, total: 2 });
    }

    #[test]
    fn keys_cover_every_script() {
        let keys = |text| letters(text).keys();
        assert_eq!(keys("Jesus wept").len(), 3);
        assert_eq!(keys("Über 40 Tage")[0].len(), 10);
        for text in ["Ἐν ἀρχῇ ἦν ὁ λόγος", "בראשית ברא אלהים", "起初，神創造天地。"] {
            let mut ex = letters(text);
            let keys = ex.keys().concat();
            while let Some(first) = ex.current_word().and_then(|w| w.chars().next()) {
                assert!(keys.contains(&fold_char(first)), "{first} is missing");
                assert_ne!(ex.handle_char(fold_char(first)), FirstLetterOutcome::Missed);
            }
            assert!(ex.tally().all_right());
        }
    }

    fn type_all(ex: &mut FirstLetterExercise, letters: &str) -> FirstLetterOutcome {
        letters.chars().map(|c| ex.handle_char(c)).last().unwrap()
    }

    #[test]
    fn first_letter_german_umlauts_and_eszett() {
        let text = "Führe uns nicht in Versuchung, sondern erlöse uns von dem Übel. Ärger, Öl, ßx";
        // Base vowels match umlauts.
        let mut ex = letters(text);
        let outcome = type_all(&mut ex, "FunivseuvdUAOs");
        assert_eq!(outcome, FirstLetterOutcome::Completed);
        assert!(ex.tally().all_right());

        // Exact umlauts match too (and are case-insensitive).
        let mut ex = letters("Übel Ärger öl");
        assert_eq!(ex.handle_char('ü'), FirstLetterOutcome::Matched);
        assert_eq!(ex.handle_char('Ä'), FirstLetterOutcome::Matched);
        assert_eq!(ex.handle_char('Ö'), FirstLetterOutcome::Completed);

        // Wrong letters still miss.
        let mut ex = letters("Übel");
        assert_eq!(ex.handle_char('o'), FirstLetterOutcome::Missed);
    }

    #[test]
    fn first_letter_latin_diacritics_and_ij_uv() {
        let mut ex = letters("Āve Ēgo īnsula Ōra Ūnus");
        assert_eq!(type_all(&mut ex, "aeiou"), FirstLetterOutcome::Completed);
        assert!(ex.tally().all_right());

        let mut ex = FirstLetterExercise::new(&passage("Iesum Virgine"), &LanguageCode::latin(), false);
        assert_eq!(ex.handle_char('j'), FirstLetterOutcome::Matched);
        assert_eq!(ex.handle_char('u'), FirstLetterOutcome::Completed);

        // Not in English.
        let mut ex = FirstLetterExercise::new(&passage("Iesum"), &LanguageCode::english(), false);
        assert_eq!(ex.handle_char('j'), FirstLetterOutcome::Missed);
    }

    #[test]
    fn first_letter_decomposed_unicode() {
        let mut ex = letters("U\u{308}bel");
        assert_eq!(ex.word_count(), 1);
        assert_eq!(ex.handle_char('ü'), FirstLetterOutcome::Completed);
    }

    #[test]
    fn references_are_taken_apart() {
        let parse = |t| Reference::parse(t).map(|r| (r.book, r.chapter, r.verses));
        assert_eq!(parse("John 3:16"), Some(("John".into(), 3, Some((16, None)))));
        assert_eq!(parse("1 John 4:7\u{2013}8"), Some(("1 John".into(), 4, Some((7, Some(8))))));
        assert_eq!(parse("Song of Solomon 2"), Some(("Song of Solomon".into(), 2, None)));
        assert_eq!(parse("約翰福音 3:16"), Some(("約翰福音".into(), 3, Some((16, None)))));
        for title in ["The Lord's Prayer", "Psalm 23 (Luther)", "3:16", ""] {
            assert_eq!(parse(title), None, "{title}");
        }
        // Wrong choices are unlike the right one and each other.
        for (title, language) in [("John 1:1", "eng"), ("1 Mose 1:1\u{2013}3", "deu"), ("Génesis 1", "spa")] {
            let choices = Reference::parse(title).unwrap().choices(&LanguageCode(language.into()), 7);
            let unique: BTreeSet<_> = choices.iter().map(|c| &c.0).collect();
            assert_eq!((choices.len(), unique.len()), (CHOICES, CHOICES), "{choices:?}");
            assert_eq!(choices.iter().filter(|c| c.1).map(|c| c.0.as_str()).collect::<Vec<_>>(), [title]);
        }
    }

    fn john() -> Passage {
        Passage { title: "John 3:16".into(), asks_title: true, ..passage(JOHN_3_16) }
    }

    #[test]
    fn the_reference_is_missing_like_other_words() {
        let english = LanguageCode::english();
        let asked = |ex: &ClozeExercise| {
            (0..ex.blanks.len())
                .filter(|&b| ex.blanks[b].token_index < ex.body)
                .map(|b| ex.answer(b).to_string())
                .collect::<Vec<_>>()
        };
        let hints = ClozeExercise::new(&john(), &english, LearningStage::WordStarts, 0);
        assert_eq!(asked(&hints), ["John", "3", "16"]);
        // Its first letters would give it away.
        assert!((0..hints.body).all(|t| hints.guide(t).is_empty()));
        assert_eq!(hints.guide(hints.body), "F");
        assert_eq!(hints.typed('j').map(|o| hints.blanks[0].options[o].as_str()), Some("John"));
        let most = ClozeExercise::new(&john(), &english, LearningStage::ClozeMost, 0);
        assert_eq!(asked(&most), ["John", "3", "16"]);
        for blank in &most.blanks[..3] {
            assert_eq!(blank.options.iter().collect::<BTreeSet<_>>().len(), CHOICES);
            assert!(blank.options.contains(&most.tokens[blank.token_index].text));
        }
        // Books of a language Vesper has no list of are not asked for.
        let greek = Passage { title: "ΚΑΤΑ ΙΩΑΝΝΗΝ 1:1".into(), ..john() };
        let greek = ClozeExercise::new(&greek, &LanguageCode("grc".into()), LearningStage::ClozeMost, 0);
        assert_eq!(asked(&greek), ["1", "1"]);
    }

    #[test]
    fn the_reference_comes_first_among_the_phrases() {
        let mut ex = PhraseOrderExercise::new(&john(), &LanguageCode::english());
        assert_eq!(ex.phrases[0], "John 3:16");
        let options = ex.options();
        assert_eq!(options.len(), CHOICES);
        let right = options.iter().position(|o| o.1).unwrap();
        assert_eq!(ex.choose(right), Some(true));
        assert_eq!(ex.placed, [Some(true), None], "the opening words were shown");
        assert!(ex.options().iter().all(|o| ex.phrases.contains(&o.0)));
    }

    #[test]
    fn a_reference_is_typed_by_its_initial_and_digits() {
        for (title, keys) in [
            ("John 3:16", "j316"),
            ("1 John 4:7\u{2013}8", "1j478"),
            ("Song of Solomon 2:1", "sos21"),
            ("1. Mose 28:3-4", "1m2834"),
            ("ΚΑΤΑ ΙΩΑΝΝΗΝ 1:1", "κι11"),
        ] {
            let passage = Passage { title: title.into(), asks_title: true, ..passage("Amen") };
            for by_heart in [false, true] {
                let mut ex = FirstLetterExercise::new(&passage, &LanguageCode::english(), by_heart);
                for key in keys.chars() {
                    assert!(ex.asks_title(), "{title}");
                    assert_eq!(ex.handle_char(key), FirstLetterOutcome::Matched, "{title} {key}");
                }
                assert!(!ex.asks_title());
                assert_eq!(ex.handle_char('a'), FirstLetterOutcome::Completed);
                assert_eq!(ex.keys()[0].len(), 10, "every digit is offered");
            }
        }
        // A name is shown rather than asked for.
        let prayer = Passage { title: "Psalm 23".into(), ..passage("Amen") };
        assert_eq!(letters_of(&prayer).word_count(), 1);
    }
}
