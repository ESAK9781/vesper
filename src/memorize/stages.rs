//! Progressive learning stage exercises: cloze, phrase ordering, first-letter
//! recall and reference quizzes. All randomness is seeded from the text so an
//! exercise looks the same every time it is rebuilt (stable UI, testable).

use super::{LearningStage, MemoryItem, MemoryKind, SeededRng, prayers, stable_hash};
use crate::models::LanguageCode;
use serde::{Deserialize, Serialize};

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

fn is_combining_mark(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF)
}

fn is_word_joiner(c: char) -> bool {
    matches!(c, '\'' | '’' | '-' | '‐')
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
        other => other,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClozeBlank {
    /// Index into the exercise's tokens.
    pub token_index: usize,
    pub answer: String,
    pub revealed: bool,
    /// `Some(true)` once answered correctly, `Some(false)` after a wrong guess.
    pub correct: Option<bool>,
    pub attempts: u32,
}

impl ClozeBlank {
    pub fn is_resolved(&self) -> bool {
        self.revealed || self.correct == Some(true)
    }
}

/// A rendering segment of a cloze exercise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClozeSegment {
    Text(String),
    Blank {
        blank_index: usize,
        /// The answer once revealed or solved; `None` while still hidden.
        shown: Option<String>,
        /// Character count of the hidden word, for sizing the pill.
        len: usize,
    },
}

/// Fill-in-the-blank exercise hiding ~30% (`ClozeLight`) or ~60%
/// (`ClozeHeavy`) of the words, preferring meaningful words over articles
/// and prepositions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClozeExercise {
    pub tokens: Vec<Token>,
    pub blanks: Vec<ClozeBlank>,
}

impl ClozeExercise {
    pub fn for_stage(text: &str, stage: LearningStage) -> Self {
        let ratio = match stage {
            LearningStage::ClozeHeavy => 0.6,
            _ => 0.3,
        };
        Self::with_ratio(text, ratio)
    }

    pub fn light(text: &str) -> Self {
        Self::with_ratio(text, 0.3)
    }

    pub fn heavy(text: &str) -> Self {
        Self::with_ratio(text, 0.6)
    }

    pub fn with_ratio(text: &str, ratio: f32) -> Self {
        let tokens = tokenize(text);
        let word_indices: Vec<usize> = tokens
            .iter()
            .enumerate()
            .filter(|(_, t)| t.is_word())
            .map(|(i, _)| i)
            .collect();
        if word_indices.is_empty() {
            return Self {
                tokens,
                blanks: Vec::new(),
            };
        }
        let target = ((word_indices.len() as f32 * ratio.clamp(0.0, 1.0)).round() as usize)
            .clamp(1, word_indices.len());

        let mut rng = SeededRng::new(stable_hash(text) ^ (ratio * 1000.0) as u64);
        let mut ranked: Vec<(bool, u64, usize)> = word_indices
            .iter()
            .map(|&i| (is_stopword(&tokens[i].text), rng.next_u64(), i))
            .collect();
        // Content words first (in seeded random order), stopwords last.
        ranked.sort();
        let mut chosen: Vec<usize> = ranked.into_iter().take(target).map(|r| r.2).collect();
        chosen.sort_unstable();

        let blanks = chosen
            .into_iter()
            .map(|i| ClozeBlank {
                token_index: i,
                answer: tokens[i].text.clone(),
                revealed: false,
                correct: None,
                attempts: 0,
            })
            .collect();
        Self { tokens, blanks }
    }

    pub fn word_count(&self) -> usize {
        self.tokens.iter().filter(|t| t.is_word()).count()
    }

    pub fn blank_count(&self) -> usize {
        self.blanks.len()
    }

    /// Reveal a blank without credit.
    pub fn reveal(&mut self, blank_index: usize) {
        if let Some(b) = self.blanks.get_mut(blank_index) {
            b.revealed = true;
        }
    }

    pub fn reveal_all(&mut self) {
        for b in &mut self.blanks {
            b.revealed = true;
        }
    }

    /// Check a guess (case-, diacritic- and punctuation-insensitive).
    pub fn check(&mut self, blank_index: usize, guess: &str) -> bool {
        let Some(b) = self.blanks.get_mut(blank_index) else {
            return false;
        };
        if b.is_resolved() {
            return b.correct == Some(true);
        }
        let clean = |s: &str| {
            fold_word(s.trim())
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        };
        let ok = !guess.trim().is_empty() && clean(guess) == clean(&b.answer);
        b.attempts += 1;
        b.correct = Some(ok);
        ok
    }

    /// Next unresolved blank, for keyboard-driven flows.
    pub fn next_unresolved(&self) -> Option<usize> {
        self.blanks.iter().position(|b| !b.is_resolved())
    }

    pub fn is_complete(&self) -> bool {
        self.blanks.iter().all(ClozeBlank::is_resolved)
    }

    /// Fraction of blanks solved without revealing (wrong attempts cost half).
    pub fn score(&self) -> f32 {
        if self.blanks.is_empty() {
            return 1.0;
        }
        let total: f32 = self
            .blanks
            .iter()
            .map(|b| match (b.correct, b.revealed) {
                (Some(true), _) if b.attempts <= 1 => 1.0,
                (Some(true), _) => 0.5,
                _ => 0.0,
            })
            .sum();
        total / self.blanks.len() as f32
    }

    pub fn segments(&self) -> Vec<ClozeSegment> {
        let mut out = Vec::new();
        let mut buf = String::new();
        let mut blank_iter = self.blanks.iter().enumerate().peekable();
        for (i, tok) in self.tokens.iter().enumerate() {
            match blank_iter.peek() {
                Some((bi, b)) if b.token_index == i => {
                    if !buf.is_empty() {
                        out.push(ClozeSegment::Text(std::mem::take(&mut buf)));
                    }
                    out.push(ClozeSegment::Blank {
                        blank_index: *bi,
                        shown: b.is_resolved().then(|| b.answer.clone()),
                        len: b.answer.chars().count(),
                    });
                    blank_iter.next();
                }
                _ => buf.push_str(&tok.text),
            }
        }
        if !buf.is_empty() {
            out.push(ClozeSegment::Text(buf));
        }
        out
    }

    /// Plain-text rendering with `____` for hidden words.
    pub fn masked_text(&self) -> String {
        self.segments()
            .into_iter()
            .map(|s| match s {
                ClozeSegment::Text(t) => t,
                ClozeSegment::Blank {
                    shown: Some(w), ..
                } => w,
                ClozeSegment::Blank { len, .. } => "_".repeat(len.max(3)),
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Phrase order
// ---------------------------------------------------------------------------

/// Split text into natural phrases of 3–6 words, breaking at punctuation
/// where possible. Texts shorter than three words form a single chunk.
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

    chunks
        .into_iter()
        .map(|c| c.concat().trim().to_string())
        .filter(|c| !c.is_empty())
        .collect()
}

/// Outcome of validating a phrase-order attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhraseValidation {
    /// Per selected slot: is this phrase in the right place?
    pub slots: Vec<bool>,
    pub is_complete: bool,
    pub is_correct: bool,
}

/// Re-assemble shuffled phrase chips in the right order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhraseOrderExercise {
    /// Phrases in their correct order.
    pub phrases: Vec<String>,
    /// Presentation order: indices into `phrases`.
    pub shuffled: Vec<usize>,
    /// The learner's picks so far: indices into `phrases`.
    pub selected: Vec<usize>,
    pub mistakes: u32,
}

impl PhraseOrderExercise {
    pub fn new(text: &str) -> Self {
        let phrases = split_phrases(text);
        let mut shuffled: Vec<usize> = (0..phrases.len()).collect();
        let mut rng = SeededRng::new(stable_hash(text).rotate_left(17));
        rng.shuffle(&mut shuffled);
        if shuffled.len() > 1 && shuffled.windows(2).all(|w| w[0] < w[1]) {
            shuffled.rotate_left(1);
        }
        Self {
            phrases,
            shuffled,
            selected: Vec::new(),
            mistakes: 0,
        }
    }

    /// Chips in presentation order with whether each is already used.
    pub fn chips(&self) -> Vec<(usize, &str, bool)> {
        self.shuffled
            .iter()
            .map(|&i| (i, self.phrases[i].as_str(), self.selected.contains(&i)))
            .collect()
    }

    /// Pick a phrase by its index in `phrases`. Returns `false` if it is
    /// unknown or already used.
    pub fn select(&mut self, phrase_index: usize) -> bool {
        if phrase_index >= self.phrases.len() || self.selected.contains(&phrase_index) {
            return false;
        }
        self.selected.push(phrase_index);
        true
    }

    /// Pick the chip at a position in the shuffled presentation order.
    pub fn select_chip(&mut self, chip_position: usize) -> bool {
        match self.shuffled.get(chip_position) {
            Some(&i) => self.select(i),
            None => false,
        }
    }

    pub fn undo(&mut self) -> Option<usize> {
        self.selected.pop()
    }

    pub fn reset(&mut self) {
        self.selected.clear();
    }

    pub fn is_complete(&self) -> bool {
        self.selected.len() == self.phrases.len()
    }

    /// Validate the current selection. Phrases are compared by text, so a
    /// repeated phrase may be used in either of its positions. A completed
    /// but incorrect attempt counts as a mistake.
    pub fn validate(&mut self) -> PhraseValidation {
        let slots: Vec<bool> = self
            .selected
            .iter()
            .enumerate()
            .map(|(pos, &i)| self.phrases[i] == self.phrases[pos])
            .collect();
        let is_complete = self.is_complete();
        let is_correct = is_complete && slots.iter().all(|ok| *ok);
        if is_complete && !is_correct {
            self.mistakes += 1;
        }
        PhraseValidation {
            slots,
            is_complete,
            is_correct,
        }
    }

    pub fn assembled_text(&self) -> String {
        self.selected
            .iter()
            .map(|&i| self.phrases[i].as_str())
            .collect::<Vec<_>>()
            .join(" ")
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
    /// The last word was revealed (also returned for input after completion).
    Completed,
    /// Whitespace/punctuation/control input that is neither right nor wrong.
    Ignored,
}

/// Rendering segment for the first-letter exercise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstLetterSegment {
    pub text: String,
    pub kind: TokenKind,
    pub revealed: bool,
    pub is_current: bool,
}

/// Type only the first letter of each word; correct letters reveal the word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirstLetterExercise {
    pub tokens: Vec<Token>,
    /// Token indices of words, in order.
    pub word_indices: Vec<usize>,
    pub revealed: Vec<bool>,
    /// Index into `word_indices` of the word to type next.
    pub current: usize,
    pub mistakes: u32,
    pub hints_used: u32,
    pub correct: u32,
    hinted: Vec<bool>,
    latin_equivalences: bool,
}

impl FirstLetterExercise {
    pub fn new(text: &str) -> Self {
        let tokens = tokenize(text);
        let word_indices: Vec<usize> = tokens
            .iter()
            .enumerate()
            .filter(|(_, t)| t.is_word())
            .map(|(i, _)| i)
            .collect();
        let n = word_indices.len();
        Self {
            tokens,
            word_indices,
            revealed: vec![false; n],
            current: 0,
            mistakes: 0,
            hints_used: 0,
            correct: 0,
            hinted: vec![false; n],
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
        self.current >= self.word_indices.len()
    }

    pub fn current_word(&self) -> Option<&str> {
        self.word_indices
            .get(self.current)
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
        if self.letters_match(ch, expected) {
            self.revealed[self.current] = true;
            if !self.hinted[self.current] {
                self.correct += 1;
            }
            self.current += 1;
            if self.is_complete() {
                FirstLetterOutcome::Completed
            } else {
                FirstLetterOutcome::Matched
            }
        } else {
            self.mistakes += 1;
            FirstLetterOutcome::Missed
        }
    }

    /// Feed a whole string (useful for paste / tests); returns the last outcome.
    pub fn handle_str(&mut self, s: &str) -> FirstLetterOutcome {
        let mut last = FirstLetterOutcome::Ignored;
        for c in s.chars() {
            last = self.handle_char(c);
        }
        last
    }

    /// Hint: show the current word (counted once per word).
    pub fn peek_current_word(&mut self) -> Option<String> {
        let word = self.current_word()?.to_string();
        if !self.hinted[self.current] {
            self.hinted[self.current] = true;
            self.hints_used += 1;
        }
        Some(word)
    }

    /// Correct first-try words over all attempts and hints. `1.0` before any input.
    pub fn accuracy(&self) -> f32 {
        let denom = self.correct + self.mistakes + self.hints_used;
        if denom == 0 {
            1.0
        } else {
            self.correct as f32 / denom as f32
        }
    }

    pub fn progress(&self) -> f32 {
        if self.word_indices.is_empty() {
            1.0
        } else {
            self.current.min(self.word_indices.len()) as f32 / self.word_indices.len() as f32
        }
    }

    pub fn segments(&self) -> Vec<FirstLetterSegment> {
        let mut word_pos = 0;
        self.tokens
            .iter()
            .map(|tok| {
                if tok.is_word() {
                    let seg = FirstLetterSegment {
                        text: tok.text.clone(),
                        kind: tok.kind,
                        revealed: self.revealed[word_pos],
                        is_current: word_pos == self.current,
                    };
                    word_pos += 1;
                    seg
                } else {
                    FirstLetterSegment {
                        text: tok.text.clone(),
                        kind: tok.kind,
                        revealed: true,
                        is_current: false,
                    }
                }
            })
            .collect()
    }

    /// Text with hidden words replaced by underscores of the same length.
    pub fn display_text(&self) -> String {
        self.segments()
            .into_iter()
            .map(|s| {
                if s.revealed {
                    s.text
                } else {
                    "_".repeat(s.text.chars().count())
                }
            })
            .collect()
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

/// Multiple-choice quiz: text → reference/title and reference/title → opening line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReferenceQuizExercise {
    pub questions: Vec<QuizQuestion>,
    pub current: usize,
}

impl ReferenceQuizExercise {
    pub const CHOICES: usize = 4;

    pub fn new(target: &MemoryItem, deck: &[MemoryItem]) -> Self {
        let others: Vec<&MemoryItem> = deck
            .iter()
            .filter(|i| i.key != target.key && i.title != target.title)
            .collect();
        let seed = stable_hash(&target.key.storage_id());

        // Text -> reference/title.
        let mut title_pool: Vec<String> = Vec::new();
        let mut same_kind: Vec<&&MemoryItem> =
            others.iter().filter(|i| i.key.kind == target.key.kind).collect();
        same_kind.sort_by_key(|i| (i.key.language != target.key.language, i.title.clone()));
        title_pool.extend(same_kind.iter().map(|i| i.title.clone()));
        match target.key.kind {
            MemoryKind::Verse => {
                title_pool.extend(nearby_references(&target.title));
                title_pool.extend(FAMOUS_REFERENCES.iter().map(|s| s.to_string()));
            }
            MemoryKind::Prayer => {
                title_pool.extend(
                    prayers::builtin_prayers()
                        .iter()
                        .filter(|p| p.language == target.key.language.0)
                        .map(|p| p.title.to_string()),
                );
                title_pool.extend(prayers::builtin_prayers().iter().map(|p| p.title.to_string()));
            }
        }
        title_pool.extend(others.iter().map(|i| i.title.clone()));
        let q1 = Self::build_question(
            QuizDirection::TextToReference,
            target.text.clone(),
            target.title.clone(),
            title_pool,
            seed,
        );

        // Reference/title -> opening line.
        let answer = target.opening_line();
        let mut opening_pool: Vec<String> = Vec::new();
        let mut same_lang: Vec<&&MemoryItem> = others
            .iter()
            .filter(|i| i.key.language == target.key.language)
            .collect();
        same_lang.sort_by_key(|i| i.title.clone());
        opening_pool.extend(same_lang.iter().map(|i| i.opening_line()));
        opening_pool.extend(
            prayers::builtin_prayers()
                .iter()
                .filter(|p| p.language == target.key.language.0)
                .map(|p| opening_line(p.text, 6)),
        );
        opening_pool.extend(others.iter().map(|i| i.opening_line()));
        opening_pool.extend(FAMOUS_OPENINGS_ENG.iter().map(|s| s.to_string()));
        let prompt = if target.subtitle.is_empty() {
            target.title.clone()
        } else {
            format!("{} ({})", target.title, target.subtitle)
        };
        let q2 = Self::build_question(
            QuizDirection::ReferenceToOpening,
            prompt,
            answer,
            opening_pool,
            seed.rotate_left(29),
        );

        Self {
            questions: vec![q1, q2],
            current: 0,
        }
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
            if choices.len() == Self::CHOICES {
                break;
            }
            if candidate.trim().is_empty() || choices.iter().any(|c| norm(c) == norm(&candidate))
            {
                continue;
            }
            choices.push(candidate);
        }
        let mut filler = 1;
        while choices.len() < Self::CHOICES {
            choices.push(format!("{answer} ({filler})"));
            filler += 1;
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
        }
    }

    pub fn current_question(&self) -> Option<&QuizQuestion> {
        self.questions.get(self.current)
    }

    /// Answer the current question and advance. Returns whether it was correct.
    pub fn answer(&mut self, choice: usize) -> bool {
        let Some(q) = self.questions.get_mut(self.current) else {
            return false;
        };
        q.answered = Some(choice);
        let ok = q.is_correct();
        self.current += 1;
        ok
    }

    pub fn is_complete(&self) -> bool {
        self.current >= self.questions.len()
    }

    pub fn score(&self) -> f32 {
        if self.questions.is_empty() {
            return 1.0;
        }
        self.questions.iter().filter(|q| q.is_correct()).count() as f32
            / self.questions.len() as f32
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

    #[test]
    fn cloze_light_and_heavy_ratios_and_determinism() {
        let light = ClozeExercise::light(JOHN_3_16);
        let heavy = ClozeExercise::heavy(JOHN_3_16);
        let words = light.word_count();
        assert_eq!(words, 27);
        assert_eq!(light.blank_count(), (words as f32 * 0.3).round() as usize);
        assert_eq!(heavy.blank_count(), (words as f32 * 0.6).round() as usize);
        assert_eq!(light, ClozeExercise::light(JOHN_3_16));
        assert_eq!(
            ClozeExercise::for_stage(JOHN_3_16, LearningStage::ClozeHeavy),
            heavy
        );
        // Light cloze prefers content words: none of its blanks are stopwords.
        assert!(light.blanks.iter().all(|b| !is_stopword(&b.answer)), "{:?}", light.blanks);
        // Blanks are ordered by position.
        assert!(light.blanks.windows(2).all(|w| w[0].token_index < w[1].token_index));
    }

    #[test]
    fn cloze_check_reveal_and_completion() {
        let mut c = ClozeExercise::light("Ehre sei dem Vater und dem Sohne und dem Heiligen Geiste.");
        assert!(!c.is_complete());
        assert!(c.masked_text().contains("___"));
        let n = c.blank_count();
        let first_answer = c.blanks[0].answer.clone();
        assert!(!c.check(0, "zzz"));
        assert_eq!(c.blanks[0].correct, Some(false));
        assert!(c.check(0, &first_answer.to_uppercase()));
        for i in 1..n {
            c.reveal(i);
        }
        assert!(c.is_complete());
        assert!(c.next_unresolved().is_none());
        assert!((c.score() - 0.5 / n as f32).abs() < 1e-6);
        assert_eq!(
            c.masked_text(),
            "Ehre sei dem Vater und dem Sohne und dem Heiligen Geiste."
        );
    }

    #[test]
    fn cloze_check_is_diacritic_insensitive() {
        let mut c = ClozeExercise::with_ratio("Führe uns", 1.0);
        let idx = c.blanks.iter().position(|b| b.answer == "Führe").unwrap();
        assert!(c.check(idx, "fuhre"));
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
        // Short text: single chunk.
        assert_eq!(split_phrases("Jesus wept."), vec!["Jesus wept.".to_string()]);
        // Trailing short chunk is rebalanced.
        for p in split_phrases("one two three four five six seven") {
            let n = p.split_whitespace().count();
            assert!((3..=6).contains(&n), "{p}");
        }
    }

    #[test]
    fn phrase_order_select_undo_reset_validate() {
        let mut ex = PhraseOrderExercise::new(JOHN_3_16);
        let n = ex.phrases.len();
        assert_ne!(ex.shuffled, (0..n).collect::<Vec<_>>(), "must be shuffled");
        assert_eq!(ex, PhraseOrderExercise::new(JOHN_3_16), "deterministic");

        // Wrong order first.
        assert!(ex.select(1));
        assert!(!ex.select(1), "cannot reuse a chip");
        let v = ex.validate();
        assert_eq!(v.slots, vec![false]);
        assert!(!v.is_complete);
        assert_eq!(ex.undo(), Some(1));

        for i in (0..n).rev() {
            ex.select(i);
        }
        let v = ex.validate();
        assert!(v.is_complete && !v.is_correct);
        assert_eq!(ex.mistakes, 1);

        ex.reset();
        assert!(ex.selected.is_empty());
        for i in 0..n {
            ex.select(i);
        }
        let v = ex.validate();
        assert!(v.is_correct);
        assert_eq!(ex.assembled_text(), JOHN_3_16);

        // Selecting via chip positions works too.
        let mut ex2 = PhraseOrderExercise::new(JOHN_3_16);
        let pos = ex2.shuffled.iter().position(|&i| i == 0).unwrap();
        assert!(ex2.select_chip(pos));
        assert_eq!(ex2.selected, vec![0]);
        assert!(ex2.chips()[pos].2);
    }

    #[test]
    fn first_letter_basic_flow_with_punctuation() {
        let mut ex = FirstLetterExercise::new("Jesus wept. \"Amen!\"");
        assert_eq!(ex.word_count(), 3);
        assert_eq!(ex.display_text(), "_____ ____. \"____!\"");
        assert_eq!(ex.handle_char('j'), FirstLetterOutcome::Matched);
        assert_eq!(ex.display_text(), "Jesus ____. \"____!\"");
        assert_eq!(ex.handle_char(' '), FirstLetterOutcome::Ignored);
        assert_eq!(ex.handle_char('x'), FirstLetterOutcome::Missed);
        assert_eq!(ex.handle_char('W'), FirstLetterOutcome::Matched);
        assert_eq!(ex.peek_current_word().as_deref(), Some("Amen"));
        assert_eq!(ex.peek_current_word().as_deref(), Some("Amen"));
        assert_eq!(ex.hints_used, 1);
        assert_eq!(ex.handle_char('a'), FirstLetterOutcome::Completed);
        assert_eq!(ex.handle_char('z'), FirstLetterOutcome::Completed);
        assert!(ex.is_complete());
        assert_eq!(ex.display_text(), "Jesus wept. \"Amen!\"");
        assert_eq!(ex.mistakes, 1);
        // 2 correct first-try, 1 mistake, 1 hint.
        assert!((ex.accuracy() - 0.5).abs() < 1e-6);
        assert!((ex.progress() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn first_letter_german_umlauts_and_eszett() {
        let text = "Führe uns nicht in Versuchung, sondern erlöse uns von dem Übel. Ärger, Öl, ßx";
        // Base vowels match umlauts.
        let mut ex = FirstLetterExercise::new(text);
        let outcome = ex.handle_str("FunivseuvdUAOs");
        assert_eq!(outcome, FirstLetterOutcome::Completed);
        assert_eq!(ex.mistakes, 0);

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
        assert_eq!(ex.handle_str("aeiou"), FirstLetterOutcome::Completed);
        assert_eq!(ex.mistakes, 0);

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

    fn check_question(q: &QuizQuestion, answer: &str) {
        assert_eq!(q.choices.len(), 4);
        assert_eq!(q.choices[q.correct_index], answer);
        let mut uniq = q.choices.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(uniq.len(), 4, "choices must be unique: {:?}", q.choices);
    }

    #[test]
    fn reference_quiz_for_verse() {
        let deck = quiz_deck();
        let key = MemoryItemKey::verse(&PassageRef::verse("JHN", 3, 16), LanguageCode::english()).in_edition("BSB");
        let target = deck.get(&key).unwrap();
        let mut quiz = ReferenceQuizExercise::new(target, &deck.items);
        assert_eq!(quiz.questions.len(), 2);
        let q1 = &quiz.questions[0];
        assert_eq!(q1.direction, QuizDirection::TextToReference);
        assert_eq!(q1.prompt, JOHN_3_16);
        check_question(q1, "John 3:16");
        let q2 = &quiz.questions[1];
        assert_eq!(q2.direction, QuizDirection::ReferenceToOpening);
        check_question(q2, &target.opening_line());
        assert_eq!(quiz, ReferenceQuizExercise::new(target, &deck.items));

        let c1 = quiz.questions[0].correct_index;
        let wrong = (quiz.questions[1].correct_index + 1) % 4;
        assert!(quiz.answer(c1));
        assert!(!quiz.answer(wrong));
        assert!(quiz.is_complete());
        assert!((quiz.score() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn reference_quiz_for_latin_prayer_uses_latin_distractors() {
        let deck = quiz_deck();
        let key = MemoryItemKey::prayer("lords-prayer", LanguageCode::latin());
        let target = deck.get(&key).unwrap();
        let quiz = ReferenceQuizExercise::new(target, &deck.items);
        check_question(&quiz.questions[0], "Pater Noster");
        assert!(quiz.questions[0].choices.contains(&"Gloria Patri".to_string()));
        check_question(&quiz.questions[1], &target.opening_line());
        // Opening-line distractors come from Latin texts first.
        let latin_openings: Vec<String> = prayers::builtin_prayers()
            .iter()
            .filter(|p| p.language == "lat")
            .map(|p| opening_line(p.text, 6))
            .collect();
        assert!(quiz.questions[1].choices.iter().all(|c| latin_openings.contains(c)));
    }

    #[test]
    fn reference_quiz_with_single_item_deck_still_has_four_choices() {
        let now = Utc.with_ymd_and_hms(2026, 12, 22, 8, 0, 0).unwrap();
        let mut deck = Deck::new();
        add_verse_to_deck(
            &mut deck,
            &PassageRef::verse("JHN", 11, 35),
            "John 11:35",
            "KJV",
            &LanguageCode::english(),
            "Jesus wept.",
            now,
        )
        .unwrap();
        let quiz = ReferenceQuizExercise::new(&deck.items[0], &deck.items);
        check_question(&quiz.questions[0], "John 11:35");
        assert!(quiz.questions[0].choices.contains(&"John 11:36".to_string()));
        check_question(&quiz.questions[1], "Jesus wept.");
    }
}
