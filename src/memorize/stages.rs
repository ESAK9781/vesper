//! Progressive learning stage exercises: cloze, phrase ordering, first-letter
//! recall and reference quizzes. All randomness is seeded from the text and the
//! number of earlier reviews, so an exercise looks the same every time it is
//! rebuilt but asks for something else the next time.
//!
//! Every question can be answered once. Exercises count what was right without
//! help; anything shown counts as not known.

use super::{LearningStage, MemoryItem, MemoryKind, SeededRng, prayers, stable_hash};
use crate::models::LanguageCode;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use unicode_normalization::char::is_combining_mark;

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

/// First `max_words` words of a text followed by `…` when truncated.
pub fn opening_line(text: &str, max_words: usize) -> String {
    let tokens = tokenize(text.trim());
    let mut words = 0;
    let mut out = String::new();
    let mut truncated = false;
    for tok in &tokens {
        if tok.is_word() {
            if words == max_words {
                truncated = true;
                break;
            }
            words += 1;
        }
        out.push_str(&tok.text);
    }
    let mut out = out
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ':' | '—' | '-'))
        .to_string();
    if truncated {
        out.push('…');
    }
    out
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

/// Fill-in-the-blank exercise hiding ~30% (`ClozeLight`) or ~60%
/// (`ClozeHeavy`) of the words, preferring meaningful words over articles
/// and prepositions. The learner picks each word from a few.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClozeExercise {
    pub tokens: Vec<Token>,
    pub blanks: Vec<ClozeBlank>,
}

impl ClozeExercise {
    /// Long texts are asked in part, a different part each `round`.
    pub fn for_stage(text: &str, language: &LanguageCode, stage: LearningStage, round: u32) -> Self {
        let (ratio, most) = match stage {
            LearningStage::ClozeHeavy => (0.6, 18),
            _ => (0.3, 10),
        };
        Self::with_ratio(text, language, ratio, most, round)
    }

    fn with_ratio(text: &str, language: &LanguageCode, ratio: f32, most: usize, round: u32) -> Self {
        let tokens = tokenize(text);
        let words: Vec<usize> = (0..tokens.len()).filter(|&i| tokens[i].is_word()).collect();
        if words.is_empty() {
            return Self { tokens, blanks: Vec::new() };
        }
        let target = ((words.len() as f32 * ratio).round() as usize).clamp(1, most.min(words.len()));
        let seed = stable_hash(text) ^ (ratio * 1000.0) as u64;
        let mut rng = SeededRng::new(seed.wrapping_add(u64::from(round) << 32));
        let mut ranked: Vec<(bool, u64, usize)> = words
            .iter()
            .map(|&i| (is_stopword(&tokens[i].text), rng.next_u64(), i))
            .collect();
        // Content words first (in seeded random order), stopwords last.
        ranked.sort();
        let mut chosen: Vec<usize> = ranked.into_iter().take(target).map(|r| r.2).collect();
        chosen.sort_unstable();

        // Other words to choose from: those of the text itself, then of the
        // prayers in its language, then whatever there is.
        let language = super::normalize_language(language).0;
        let mut pool: Vec<(u8, String)> =
            words.iter().map(|&i| (0, tokens[i].text.clone())).collect();
        for prayer in prayers::builtin_prayers() {
            let source = if prayer.language == language { 0 } else { 1 };
            pool.extend(
                tokenize(prayer.text).into_iter().filter(Token::is_word).map(|t| (source, t.text)),
            );
        }
        let blanks = chosen
            .into_iter()
            .map(|token_index| {
                let answer = &tokens[token_index].text;
                ClozeBlank {
                    token_index,
                    options: word_options(answer, &pool, &mut rng),
                    known: None,
                }
            })
            .collect();
        Self { tokens, blanks }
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
}

impl PhraseOrderExercise {
    pub fn new(text: &str) -> Self {
        let mut exercise = Self {
            phrases: split_phrases(text),
            placed: Vec::new(),
        };
        exercise.place_obvious();
        exercise
    }

    /// The next few phrases, shuffled: indices into `phrases`.
    pub fn options(&self) -> Vec<usize> {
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
        let next = self.placed.len();
        let right = *self.options().get(option)? == next;
        self.placed.push(Some(right));
        self.place_obvious();
        Some(right)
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
            self.placed.push(Some(false));
            self.place_obvious();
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
    /// The current word was revealed; more words remain.
    Matched,
    /// Wrong letter; the current word stays hidden.
    Missed,
    /// Wrong once too often: the word was revealed; more words remain.
    Shown,
    /// The last word was revealed (also returned for input after completion).
    Completed,
    /// Whitespace/punctuation/control input that is neither right nor wrong.
    Ignored,
}

/// Wrong letters allowed for one word before it is shown.
const MISSES_PER_WORD: u32 = 2;

/// Type only the first letter of each word; correct letters reveal the word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstLetterExercise {
    pub tokens: Vec<Token>,
    /// Token indices of words, in order.
    pub word_indices: Vec<usize>,
    /// For each word so far, whether its letter came at the first try.
    pub known: Vec<bool>,
    /// Wrong letters for the current word.
    misses: u32,
    latin_equivalences: bool,
}

impl FirstLetterExercise {
    pub fn new(text: &str) -> Self {
        let tokens = tokenize(text);
        let word_indices = (0..tokens.len()).filter(|&i| tokens[i].is_word()).collect();
        Self {
            tokens,
            word_indices,
            known: Vec::new(),
            misses: 0,
            latin_equivalences: false,
        }
    }

    /// Language-aware constructor: Latin additionally treats `i/j` and `u/v`
    /// as interchangeable (`Iesus` / `Jesus`, `Uirgo` / `Virgo`).
    pub fn with_language(text: &str, language: &LanguageCode) -> Self {
        let mut ex = Self::new(text);
        ex.latin_equivalences = super::normalize_language(language) == LanguageCode::latin();
        ex
    }

    pub fn word_count(&self) -> usize {
        self.word_indices.len()
    }

    pub fn is_complete(&self) -> bool {
        self.known.len() >= self.word_indices.len()
    }

    pub fn current_word(&self) -> Option<&str> {
        self.word_indices
            .get(self.known.len())
            .map(|&i| self.tokens[i].text.as_str())
    }

    fn letters_match(&self, typed: char, expected: char) -> bool {
        let t_lower = typed.to_lowercase().next().unwrap_or(typed);
        let e_lower = expected.to_lowercase().next().unwrap_or(expected);
        if t_lower == e_lower {
            return true;
        }
        let (t, e) = (fold_char(typed), fold_char(expected));
        if t == e {
            return true;
        }
        if self.latin_equivalences {
            let latin = |c: char| match c {
                'j' => 'i',
                'v' => 'u',
                other => other,
            };
            return latin(t) == latin(e);
        }
        false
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
        let right = self.letters_match(ch, expected);
        if !right {
            self.misses += 1;
            if self.misses < MISSES_PER_WORD {
                return FirstLetterOutcome::Missed;
            }
        }
        self.known.push(self.misses == 0);
        self.misses = 0;
        match (self.is_complete(), right) {
            (true, _) => FirstLetterOutcome::Completed,
            (false, true) => FirstLetterOutcome::Matched,
            (false, false) => FirstLetterOutcome::Shown,
        }
    }

    /// Shows the current word, which then counts as not known.
    pub fn peek(&mut self) {
        if !self.is_complete() {
            self.known.push(false);
            self.misses = 0;
        }
    }

    /// Shows all that is left; it counts as not known.
    pub fn show_rest(&mut self) {
        self.known.resize(self.word_indices.len(), false);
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
        let (latin, other): (Vec<char>, Vec<char>) =
            first.into_iter().partition(char::is_ascii_lowercase);
        let mut rows: Vec<Vec<char>> = other.chunks(9).map(<[char]>::to_vec).collect();
        if !latin.is_empty() {
            rows.extend(["qwertyuiop", "asdfghjkl", "zxcvbnm"].map(|row| row.chars().collect()));
        }
        rows
    }
}

// ---------------------------------------------------------------------------
// Reference quiz
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuizDirection {
    /// Shown the text, pick the reference/title.
    TextToReference,
    /// Shown the reference/title, pick the opening line.
    ReferenceToOpening,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuizQuestion {
    pub direction: QuizDirection,
    pub prompt: String,
    pub choices: Vec<String>,
    pub correct_index: usize,
    pub answered: Option<usize>,
    /// The answer was given away.
    pub shown: bool,
}

impl QuizQuestion {
    pub fn is_correct(&self) -> bool {
        self.answered == Some(self.correct_index)
    }
}

const FAMOUS_REFERENCES: &[&str] = &[
    "John 3:16",
    "Romans 8:28",
    "Philippians 4:13",
    "Jeremiah 29:11",
    "Proverbs 3:5",
    "Isaiah 40:31",
    "Matthew 6:33",
    "Genesis 1:1",
    "Psalm 46:10",
    "Joshua 1:9",
    "Romans 12:2",
    "Ephesians 2:8",
];

const FAMOUS_OPENINGS_ENG: &[&str] = &[
    "In the beginning God created the heaven…",
    "For God so loved the world, that…",
    "Trust in the LORD with all thine…",
    "Be still, and know that I am…",
    "I can do all things through Christ…",
    "But seek ye first the kingdom of…",
];

/// Plausible "nearby" references derived from a `Book C:V` title.
fn nearby_references(title: &str) -> Vec<String> {
    let Some((book, rest)) = title.rsplit_once(' ') else {
        return Vec::new();
    };
    let Some((ch, vs)) = rest.split_once(':') else {
        return Vec::new();
    };
    let (Ok(ch), Ok(v)) = (
        ch.parse::<u32>(),
        vs.split(['-', '–']).next().unwrap_or("").parse::<u32>(),
    ) else {
        return Vec::new();
    };
    let mut out = vec![
        format!("{book} {}:{}", ch, v + 1),
        format!("{book} {}:{}", ch + 1, v),
    ];
    if v > 1 {
        out.push(format!("{book} {}:{}", ch, v - 1));
    }
    if ch > 1 {
        out.push(format!("{book} {}:{}", ch - 1, v));
    }
    out
}

/// One multiple-choice question: which passage is this, or how does it begin?
/// The two take turns, since either would give the other away.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReferenceQuizExercise {
    pub question: QuizQuestion,
}

impl ReferenceQuizExercise {
    pub fn new(target: &MemoryItem, deck: &[MemoryItem], round: u32) -> Self {
        // The same passage in another translation or language would be right too.
        let others: Vec<&MemoryItem> = deck
            .iter()
            .filter(|i| i.key.canonical_id != target.key.canonical_id && i.title != target.title)
            .collect();
        let library = || {
            prayers::builtin_prayers()
                .iter()
                .filter(|p| p.id != target.key.canonical_id)
        };
        let own_language = || library().filter(|p| p.language == target.key.language.0);
        let seed = stable_hash(&target.key.storage_id()).wrapping_add(u64::from(round) << 32);

        let question = if round % 2 == 0 {
            let mut pool: Vec<String> = Vec::new();
            // Another language would give itself away.
            let mut same_kind: Vec<&&MemoryItem> = others
                .iter()
                .filter(|i| i.key.kind == target.key.kind && i.key.language == target.key.language)
                .collect();
            same_kind.sort_by_key(|i| i.title.clone());
            pool.extend(same_kind.iter().map(|i| i.title.clone()));
            match target.key.kind {
                MemoryKind::Verse => {
                    pool.extend(nearby_references(&target.title));
                    pool.extend(FAMOUS_REFERENCES.iter().map(|s| s.to_string()));
                }
                MemoryKind::Prayer => {
                    pool.extend(own_language().map(|p| p.title.to_string()));
                    pool.extend(library().map(|p| p.title.to_string()));
                }
            }
            Self::build_question(
                QuizDirection::TextToReference,
                target.text.clone(),
                target.title.clone(),
                pool,
                seed,
            )
        } else {
            let mut same_language: Vec<&&MemoryItem> = others
                .iter()
                .filter(|i| i.key.language == target.key.language)
                .collect();
            same_language.sort_by_key(|i| i.title.clone());
            let mut pool: Vec<String> = same_language.iter().map(|i| i.opening_line()).collect();
            pool.extend(own_language().map(|p| opening_line(p.text, 6)));
            // Later lines of the passage itself, whatever its language.
            pool.extend(split_phrases(&target.text).iter().skip(1).map(|p| opening_line(p, 6)));
            pool.extend(FAMOUS_OPENINGS_ENG.iter().map(|s| s.to_string()));
            let prompt = if target.subtitle.is_empty() {
                target.title.clone()
            } else {
                format!("{} · {}", target.title, target.subtitle)
            };
            Self::build_question(
                QuizDirection::ReferenceToOpening,
                prompt,
                target.opening_line(),
                pool,
                seed,
            )
        };
        Self { question }
    }

    fn build_question(
        direction: QuizDirection,
        prompt: String,
        answer: String,
        pool: Vec<String>,
        seed: u64,
    ) -> QuizQuestion {
        let norm = |s: &str| fold_word(s.trim());
        let mut choices = vec![answer.clone()];
        for candidate in pool {
            if choices.len() == CHOICES {
                break;
            }
            if candidate.trim().is_empty() || choices.iter().any(|c| norm(c) == norm(&candidate))
            {
                continue;
            }
            choices.push(candidate);
        }
        let mut order: Vec<usize> = (0..choices.len()).collect();
        SeededRng::new(seed).shuffle(&mut order);
        let shuffled: Vec<String> = order.iter().map(|&i| choices[i].clone()).collect();
        let correct_index = order.iter().position(|&i| i == 0).unwrap_or(0);
        QuizQuestion {
            direction,
            prompt,
            choices: shuffled,
            correct_index,
            answered: None,
            shown: false,
        }
    }

    /// Only the first answer counts.
    pub fn choose(&mut self, choice: usize) -> Option<bool> {
        if self.question.answered.is_some() || choice >= self.question.choices.len() {
            return None;
        }
        self.question.answered = Some(choice);
        Some(self.question.is_correct())
    }

    /// Gives the answer; the question counts as not known.
    pub fn show_rest(&mut self) {
        self.question.shown |= self.question.answered.is_none();
    }

    pub fn is_complete(&self) -> bool {
        self.question.shown || self.question.answered.is_some()
    }

    pub fn tally(&self) -> Tally {
        Tally::of([Some(self.question.is_correct())].into_iter())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memorize::{Deck, MemoryItemKey, add_prayer_to_deck, add_verse_to_deck};
    use crate::models::PassageRef;
    use chrono::{TimeZone, Utc};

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

    fn cloze(text: &str, stage: LearningStage, round: u32) -> ClozeExercise {
        ClozeExercise::for_stage(text, &LanguageCode::english(), stage, round)
    }

    #[test]
    fn cloze_hides_more_as_it_gets_harder() {
        let light = cloze(JOHN_3_16, LearningStage::ClozeLight, 0);
        let heavy = cloze(JOHN_3_16, LearningStage::ClozeHeavy, 0);
        assert_eq!((light.blanks.len(), heavy.blanks.len()), (8, 16));
        assert_eq!(light, cloze(JOHN_3_16, LearningStage::ClozeLight, 0));
        assert_ne!(light, cloze(JOHN_3_16, LearningStage::ClozeLight, 1), "asks for others next time");
        // Light cloze prefers content words: none of its blanks are stopwords.
        assert!((0..8).all(|i| !is_stopword(light.answer(i))), "{:?}", light.blanks);
        assert!(light.blanks.windows(2).all(|w| w[0].token_index < w[1].token_index));
        // Long texts do not go on for ever.
        let long = prayers::find_prayer("lords-prayer", &LanguageCode::english()).unwrap().text;
        assert_eq!(cloze(long, LearningStage::ClozeLight, 0).blanks.len(), 10);
        assert_eq!(cloze(long, LearningStage::ClozeHeavy, 0).blanks.len(), 18);
    }

    #[test]
    fn cloze_options_hold_the_answer_once() {
        for text in [JOHN_3_16, "Jesus wept.", "Amen", "Dios es amor"] {
            let c = cloze(text, LearningStage::ClozeHeavy, 0);
            for (i, blank) in c.blanks.iter().enumerate() {
                let folded: BTreeSet<_> = blank.options.iter().map(|o| fold_word(o)).collect();
                assert_eq!(folded.len(), CHOICES, "{:?}", blank.options);
                assert_eq!(blank.options.iter().filter(|o| *o == c.answer(i)).count(), 1);
            }
        }
    }

    #[test]
    fn cloze_counts_only_right_first_choices() {
        let mut c = cloze(JOHN_3_16, LearningStage::ClozeLight, 0);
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
        assert_eq!(c.tally(), Tally { right: 2, total: 8 });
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
        let mut ex = PhraseOrderExercise::new(JOHN_3_16);
        let n = ex.phrases.len();
        assert_eq!(ex.tally(), Tally { right: 0, total: n - 1 });
        let pick = |ex: &PhraseOrderExercise, right: bool| {
            let next = ex.placed.len();
            ex.options().iter().position(|&i| (i == next) == right).unwrap()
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

        let mut given_up = PhraseOrderExercise::new(JOHN_3_16);
        given_up.show_rest();
        assert_eq!(given_up.tally(), Tally { right: 0, total: n - 1 });
        // A single word leaves nothing to ask.
        assert_eq!(PhraseOrderExercise::new("Amen.").tally().total, 0);
        assert!(PhraseOrderExercise::new("Holy, holy, holy").options().len() != 1);
    }

    #[test]
    fn first_letters_count_misses_and_peeks() {
        let mut ex = FirstLetterExercise::new("Jesus wept. \"Amen, amen, amen!\"");
        assert_eq!(ex.word_count(), 5);
        assert_eq!(ex.handle_char('j'), FirstLetterOutcome::Matched);
        assert_eq!(ex.handle_char(' '), FirstLetterOutcome::Ignored);
        assert_eq!(ex.handle_char('x'), FirstLetterOutcome::Missed);
        assert_eq!(ex.current_word(), Some("wept"));
        assert_eq!(ex.handle_char('W'), FirstLetterOutcome::Matched);
        ex.peek();
        assert_eq!(ex.handle_char('x'), FirstLetterOutcome::Missed);
        assert_eq!(ex.handle_char('x'), FirstLetterOutcome::Shown);
        assert_eq!(ex.handle_char('a'), FirstLetterOutcome::Completed);
        assert_eq!(ex.handle_char('z'), FirstLetterOutcome::Completed);
        assert_eq!(ex.known, [true, false, false, false, true]);
        assert_eq!(ex.tally(), Tally { right: 2, total: 5 });

        let mut given_up = FirstLetterExercise::new("Jesus wept.");
        given_up.handle_char('j');
        given_up.show_rest();
        assert_eq!(given_up.tally(), Tally { right: 1, total: 2 });
    }

    #[test]
    fn keys_cover_every_script() {
        let keys = |text| FirstLetterExercise::new(text).keys();
        assert_eq!(keys("Jesus wept").len(), 3);
        assert_eq!(keys("Über 40 Tage")[0], ['4']);
        for text in ["Ἐν ἀρχῇ ἦν ὁ λόγος", "בראשית ברא אלהים", "起初，神創造天地。"] {
            let mut ex = FirstLetterExercise::new(text);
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
        let mut ex = FirstLetterExercise::new(text);
        let outcome = type_all(&mut ex, "FunivseuvdUAOs");
        assert_eq!(outcome, FirstLetterOutcome::Completed);
        assert!(ex.tally().all_right());

        // Exact umlauts match too (and are case-insensitive).
        let mut ex = FirstLetterExercise::new("Übel Ärger öl");
        assert_eq!(ex.handle_char('ü'), FirstLetterOutcome::Matched);
        assert_eq!(ex.handle_char('Ä'), FirstLetterOutcome::Matched);
        assert_eq!(ex.handle_char('Ö'), FirstLetterOutcome::Completed);

        // Wrong letters still miss.
        let mut ex = FirstLetterExercise::new("Übel");
        assert_eq!(ex.handle_char('o'), FirstLetterOutcome::Missed);
    }

    #[test]
    fn first_letter_latin_diacritics_and_ij_uv() {
        let mut ex = FirstLetterExercise::new("Āve Ēgo īnsula Ōra Ūnus");
        assert_eq!(type_all(&mut ex, "aeiou"), FirstLetterOutcome::Completed);
        assert!(ex.tally().all_right());

        let mut ex = FirstLetterExercise::with_language("Iesum Virgine", &LanguageCode::latin());
        assert_eq!(ex.handle_char('j'), FirstLetterOutcome::Matched);
        assert_eq!(ex.handle_char('u'), FirstLetterOutcome::Completed);

        // Not in English.
        let mut ex = FirstLetterExercise::with_language("Iesum", &LanguageCode::english());
        assert_eq!(ex.handle_char('j'), FirstLetterOutcome::Missed);
    }

    #[test]
    fn first_letter_decomposed_unicode() {
        let mut ex = FirstLetterExercise::new("U\u{308}bel");
        assert_eq!(ex.word_count(), 1);
        assert_eq!(ex.handle_char('ü'), FirstLetterOutcome::Completed);
    }

    #[test]
    fn opening_line_truncates() {
        assert_eq!(opening_line("Pater noster, qui es in caelis, sanctificetur", 4), "Pater noster, qui es…");
        assert_eq!(opening_line("Jesus wept.", 6), "Jesus wept.");
    }

    fn quiz_deck() -> Deck {
        let now = Utc.with_ymd_and_hms(2026, 12, 22, 8, 0, 0).unwrap();
        let mut deck = Deck::new();
        add_verse_to_deck(
            &mut deck,
            &PassageRef::verse("JHN", 3, 16),
            "John 3:16",
            "BSB",
            &LanguageCode::english(),
            JOHN_3_16,
            now,
        )
        .unwrap();
        add_prayer_to_deck(&mut deck, "lords-prayer", &LanguageCode::latin(), now).unwrap();
        add_prayer_to_deck(&mut deck, "glory-be", &LanguageCode::latin(), now).unwrap();
        deck
    }

    fn check_question(quiz: &ReferenceQuizExercise, answer: &str) {
        let q = &quiz.question;
        assert_eq!(q.choices.len(), 4);
        assert_eq!(q.choices[q.correct_index], answer);
        let unique: BTreeSet<_> = q.choices.iter().collect();
        assert_eq!(unique.len(), 4, "choices must be unique: {:?}", q.choices);
    }

    #[test]
    fn reference_quiz_for_verse() {
        let deck = quiz_deck();
        let key = MemoryItemKey::verse(&PassageRef::verse("JHN", 3, 16), LanguageCode::english()).in_edition("BSB");
        let target = deck.get(&key).unwrap();
        let mut quiz = ReferenceQuizExercise::new(target, &deck.items, 0);
        assert_eq!(quiz.question.direction, QuizDirection::TextToReference);
        assert_eq!(quiz.question.prompt, JOHN_3_16);
        check_question(&quiz, "John 3:16");
        assert_eq!(quiz, ReferenceQuizExercise::new(target, &deck.items, 0));
        assert_eq!(quiz.choose(quiz.question.correct_index), Some(true));
        assert_eq!(quiz.tally(), Tally { right: 1, total: 1 });

        let mut opening = ReferenceQuizExercise::new(target, &deck.items, 1);
        assert_eq!(opening.question.direction, QuizDirection::ReferenceToOpening);
        check_question(&opening, &target.opening_line());
        let mut shown = opening.clone();
        let right = opening.question.correct_index;
        assert_eq!(opening.choose((right + 1) % 4), Some(false));
        assert_eq!(opening.choose(right), None, "only the first answer counts");
        shown.show_rest();
        for quiz in [opening, shown] {
            assert!(quiz.is_complete());
            assert_eq!(quiz.tally(), Tally { right: 0, total: 1 });
        }
    }

    #[test]
    fn reference_quiz_for_latin_prayer_uses_latin_distractors() {
        let deck = quiz_deck();
        let key = MemoryItemKey::prayer("lords-prayer", LanguageCode::latin());
        let target = deck.get(&key).unwrap();
        let quiz = ReferenceQuizExercise::new(target, &deck.items, 0);
        check_question(&quiz, "Pater Noster");
        assert!(quiz.question.choices.contains(&"Gloria Patri".to_string()));
        assert!(!quiz.question.choices.contains(&"The Lord's Prayer".to_string()));
        let quiz = ReferenceQuizExercise::new(target, &deck.items, 1);
        check_question(&quiz, &target.opening_line());
        // Opening-line distractors come from Latin texts first.
        let latin_openings: Vec<String> = prayers::builtin_prayers()
            .iter()
            .filter(|p| p.language == "lat")
            .map(|p| opening_line(p.text, 6))
            .collect();
        assert!(quiz.question.choices.iter().all(|c| latin_openings.contains(c)));
    }

    #[test]
    fn reference_quiz_with_one_or_two_items_still_has_four_choices() {
        let now = Utc.with_ymd_and_hms(2026, 12, 22, 8, 0, 0).unwrap();
        let mut deck = Deck::new();
        for (verse, language) in [(35, "eng"), (36, "spa")] {
            add_verse_to_deck(
                &mut deck,
                &PassageRef::verse("JHN", 11, verse),
                format!("John 11:{verse}"),
                "",
                &LanguageCode(language.into()),
                "Jesus wept.",
                now,
            )
            .unwrap();
            for item in &deck.items {
                let quiz = ReferenceQuizExercise::new(item, &deck.items, 0);
                check_question(&quiz, &item.title);
                let quiz = ReferenceQuizExercise::new(item, &deck.items, 1);
                check_question(&quiz, "Jesus wept.");
            }
        }
    }
}
