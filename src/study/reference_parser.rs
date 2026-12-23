use crate::bible_api::fold;
use crate::models::{Book, PassageRef};

/// Book entry mapping canonical 3-letter USFM ID to canonical English display name
/// and all recognized English, German, and Latin names & abbreviations.
struct BookAliases {
    usfm: &'static str,
    name: &'static str,
    aliases: &'static [&'static str],
}

/// Comprehensive multilingual alias table (English, German, Latin) for all 66 canonical
/// books plus common Deuterocanonical / Vulgate books.
///
/// Aliases are stored in normalized form: lowercase ASCII/folded (umlauts mapped to both
/// stripped and `ae`/`oe`/`ue` forms during lookup), no dots, single spaces.
const BOOK_TABLE: &[BookAliases] = &[
    // --- Old Testament ---
    BookAliases {
        usfm: "GEN",
        name: "Genesis",
        aliases: &[
            "gen", "ge", "gn", "genesis",
            "1 mose", "1mose", "1 mo", "1mo", "1 mos", "1mos", "erstes buch mose",
            "liber genesis",
        ],
    },
    BookAliases {
        usfm: "EXO",
        name: "Exodus",
        aliases: &[
            "exo", "ex", "exod", "exodus",
            "2 mose", "2mose", "2 mo", "2mo", "2 mos", "2mos", "zweites buch mose",
            "liber exodus",
        ],
    },
    BookAliases {
        usfm: "LEV",
        name: "Leviticus",
        aliases: &[
            "lev", "le", "lv", "leviticus", "levitikus",
            "3 mose", "3mose", "3 mo", "3mo", "3 mos", "3mos", "drittes buch mose",
            "liber leviticus",
        ],
    },
    BookAliases {
        usfm: "NUM",
        name: "Numbers",
        aliases: &[
            "num", "nu", "nm", "nb", "numbers", "numeri",
            "4 mose", "4mose", "4 mo", "4mo", "4 mos", "4mos", "viertes buch mose",
            "liber numeri",
        ],
    },
    BookAliases {
        usfm: "DEU",
        name: "Deuteronomy",
        aliases: &[
            "deu", "deut", "dt", "deuteronomy", "deuteronomium",
            "5 mose", "5mose", "5 mo", "5mo", "5 mos", "5mos", "fuenftes buch mose",
            "funftes buch mose", "liber deuteronomii",
        ],
    },
    BookAliases {
        usfm: "JOS",
        name: "Joshua",
        aliases: &[
            "jos", "josh", "jsh", "joshua", "josua", "iosue", "josue", "liber iosue",
        ],
    },
    BookAliases {
        usfm: "JDG",
        name: "Judges",
        aliases: &[
            "jdg", "judg", "jg", "jgs", "judges",
            "ri", "richt", "richter",
            "iud", "iudices", "judices", "liber iudicum", "iudicum",
        ],
    },
    BookAliases {
        usfm: "RUT",
        name: "Ruth",
        aliases: &["rut", "rth", "ru", "ruth", "rut", "liber ruth"],
    },
    BookAliases {
        usfm: "1SA",
        name: "1 Samuel",
        aliases: &[
            "1sa", "1 sa", "1sam", "1 sam", "1samuel", "1 samuel", "1 sm", "1sm",
            "1 regum", "1regum", "1 reg", "1reg", "1 samuelis", "1samuelis",
        ],
    },
    BookAliases {
        usfm: "2SA",
        name: "2 Samuel",
        aliases: &[
            "2sa", "2 sa", "2sam", "2 sam", "2samuel", "2 samuel", "2 sm", "2sm",
            "2 regum", "2regum", "2 reg", "2reg", "2 samuelis", "2samuelis",
        ],
    },
    BookAliases {
        usfm: "1KI",
        name: "1 Kings",
        aliases: &[
            "1ki", "1 ki", "1kgs", "1 kgs", "1kg", "1 kg", "1kings", "1 kings",
            "1koen", "1 koen", "1koenige", "1 koenige", "1kon", "1 kon", "1konige", "1 konige",
            "3 regum", "3regum", "3 reg", "3reg",
        ],
    },
    BookAliases {
        usfm: "2KI",
        name: "2 Kings",
        aliases: &[
            "2ki", "2 ki", "2kgs", "2 kgs", "2kg", "2 kg", "2kings", "2 kings",
            "2koen", "2 koen", "2koenige", "2 koenige", "2kon", "2 kon", "2konige", "2 konige",
            "4 regum", "4regum", "4 reg", "4reg",
        ],
    },
    BookAliases {
        usfm: "1CH",
        name: "1 Chronicles",
        aliases: &[
            "1ch", "1 ch", "1chr", "1 chr", "1chron", "1 chron", "1chronicles", "1 chronicles",
            "1chronik", "1 chronik",
            "1par", "1 par", "1 paralipomenon", "1paralipomenon",
        ],
    },
    BookAliases {
        usfm: "2CH",
        name: "2 Chronicles",
        aliases: &[
            "2ch", "2 ch", "2chr", "2 chr", "2chron", "2 chron", "2chronicles", "2 chronicles",
            "2chronik", "2 chronik",
            "2par", "2 par", "2 paralipomenon", "2paralipomenon",
        ],
    },
    BookAliases {
        usfm: "EZR",
        name: "Ezra",
        aliases: &["ezr", "ezra", "esr", "esra", "esdras", "1 esdras", "1esdras"],
    },
    BookAliases {
        usfm: "NEH",
        name: "Nehemiah",
        aliases: &["neh", "ne", "nehemiah", "nehemia", "nehemias", "2 esdras", "2esdras"],
    },
    BookAliases {
        usfm: "EST",
        name: "Esther",
        aliases: &["est", "esth", "es", "esther", "ester"],
    },
    BookAliases {
        usfm: "JOB",
        name: "Job",
        aliases: &["job", "jb", "hiob", "hi", "iob", "liber iob"],
    },
    BookAliases {
        usfm: "PSA",
        name: "Psalms",
        aliases: &[
            "psa", "ps", "pss", "psm", "psalm", "psalms", "psalmen",
            "psalmi", "psalmorum", "liber psalmorum",
        ],
    },
    BookAliases {
        usfm: "PRO",
        name: "Proverbs",
        aliases: &[
            "pro", "prov", "pr", "prv", "proverbs",
            "spr", "sprueche", "spruche", "sprichwoerter", "sprichworter",
            "proverbia", "liber proverbiorum",
        ],
    },
    BookAliases {
        usfm: "ECC",
        name: "Ecclesiastes",
        aliases: &[
            "ecc", "eccl", "eccles", "ec", "qoh", "qoheleth", "ecclesiastes",
            "pred", "prediger", "kohelet", "koh",
            "ecclesiastes", "liber ecclesiastes",
        ],
    },
    BookAliases {
        usfm: "SNG",
        name: "Song of Solomon",
        aliases: &[
            "sng", "song", "sos", "so", "cant", "song of solomon", "song of songs", "canticles",
            "hld", "hohelied", "hoheslied", "hohes lied",
            "canticum", "canticum canticorum", "cantica",
        ],
    },
    BookAliases {
        usfm: "ISA",
        name: "Isaiah",
        aliases: &["isa", "is", "isaiah", "jes", "jesaja", "isaias", "esaias"],
    },
    BookAliases {
        usfm: "JER",
        name: "Jeremiah",
        aliases: &["jer", "je", "jr", "jeremiah", "jeremia", "ieremias", "jeremias"],
    },
    BookAliases {
        usfm: "LAM",
        name: "Lamentations",
        aliases: &[
            "lam", "la", "lamentations",
            "klgl", "klagelieder", "klagelied",
            "threni", "lamentationes",
        ],
    },
    BookAliases {
        usfm: "EZK",
        name: "Ezekiel",
        aliases: &["ezk", "ezek", "eze", "ezekiel", "hes", "hesekiel", "ezechiel", "ez"],
    },
    BookAliases {
        usfm: "DAN",
        name: "Daniel",
        aliases: &["dan", "da", "dn", "daniel", "prophetia danielis"],
    },
    BookAliases {
        usfm: "HOS",
        name: "Hosea",
        aliases: &["hos", "ho", "hosea", "osee", "oseas"],
    },
    BookAliases {
        usfm: "JOL",
        name: "Joel",
        aliases: &["jol", "joel", "jl", "ioel"],
    },
    BookAliases {
        usfm: "AMO",
        name: "Amos",
        aliases: &["amo", "am", "amos"],
    },
    BookAliases {
        usfm: "OBA",
        name: "Obadiah",
        aliases: &["oba", "obad", "ob", "obadiah", "obadja", "abdias", "abd"],
    },
    BookAliases {
        usfm: "JON",
        name: "Jonah",
        aliases: &["jon", "jnh", "jonah", "jona", "ionas", "jonas"],
    },
    BookAliases {
        usfm: "MIC",
        name: "Micah",
        aliases: &["mic", "mi", "micah", "micha", "michaeas", "micheas"],
    },
    BookAliases {
        usfm: "NAM",
        name: "Nahum",
        aliases: &["nam", "nah", "na", "nahum"],
    },
    BookAliases {
        usfm: "HAB",
        name: "Habakkuk",
        aliases: &["hab", "hb", "habakkuk", "habakuk", "habacuc"],
    },
    BookAliases {
        usfm: "ZEP",
        name: "Zephaniah",
        aliases: &["zep", "zeph", "zp", "zephaniah", "zefanja", "zef", "zephanja", "sophonias", "soph"],
    },
    BookAliases {
        usfm: "HAG",
        name: "Haggai",
        aliases: &["hag", "hg", "haggai", "aggaeus", "aggeus"],
    },
    BookAliases {
        usfm: "ZEC",
        name: "Zechariah",
        aliases: &["zec", "zech", "zc", "zechariah", "sach", "sacharja", "zacharias", "zach"],
    },
    BookAliases {
        usfm: "MAL",
        name: "Malachi",
        aliases: &["mal", "ml", "malachi", "maleachi", "malachias"],
    },
    // --- Deuterocanonical / Vulgate ---
    BookAliases {
        usfm: "TOB",
        name: "Tobit",
        aliases: &["tob", "tobit", "tobias", "tobiae"],
    },
    BookAliases {
        usfm: "JDT",
        name: "Judith",
        aliases: &["jdt", "judith", "judit", "iudith"],
    },
    BookAliases {
        usfm: "WIS",
        name: "Wisdom",
        aliases: &["wis", "wisdom", "weisheit", "weish", "sap", "sapientia"],
    },
    BookAliases {
        usfm: "SIR",
        name: "Sirach",
        aliases: &["sir", "sirach", "jesus sirach", "ecclesiasticus", "eccli"],
    },
    BookAliases {
        usfm: "BAR",
        name: "Baruch",
        aliases: &["bar", "baruch"],
    },
    BookAliases {
        usfm: "1MA",
        name: "1 Maccabees",
        aliases: &[
            "1ma", "1 ma", "1macc", "1 macc", "1 maccabees",
            "1makk", "1 makk", "1 makkabaeer", "1 makkabaer",
            "1 machabaeorum", "1 machabaei", "1mach",
        ],
    },
    BookAliases {
        usfm: "2MA",
        name: "2 Maccabees",
        aliases: &[
            "2ma", "2 ma", "2macc", "2 macc", "2 maccabees",
            "2makk", "2 makk", "2 makkabaeer", "2 makkabaer",
            "2 machabaeorum", "2 machabaei", "2mach",
        ],
    },
    // --- New Testament ---
    BookAliases {
        usfm: "MAT",
        name: "Matthew",
        aliases: &[
            "mat", "matt", "mt", "matthew",
            "matthaeus", "matthaus", "matth",
            "matthaeum", "mattheum", "evangelium secundum matthaeum",
        ],
    },
    BookAliases {
        usfm: "MRK",
        name: "Mark",
        aliases: &[
            "mrk", "mk", "mar", "mr", "mark", "markus",
            "marcus", "marcum", "evangelium secundum marcum",
        ],
    },
    BookAliases {
        usfm: "LUK",
        name: "Luke",
        aliases: &[
            "luk", "lk", "lu", "luke", "lukas",
            "lucas", "lucam", "evangelium secundum lucam",
        ],
    },
    BookAliases {
        usfm: "JHN",
        name: "John",
        aliases: &[
            "jhn", "jn", "joh", "john", "johannes",
            "ioannes", "ioannem", "iohannes", "iohannem", "joannes", "joannem",
            "evangelium secundum ioannem",
        ],
    },
    BookAliases {
        usfm: "ACT",
        name: "Acts",
        aliases: &[
            "act", "acts", "ac", "acts of the apostles",
            "apg", "apostelgeschichte",
            "actus", "actus apostolorum",
        ],
    },
    BookAliases {
        usfm: "ROM",
        name: "Romans",
        aliases: &[
            "rom", "ro", "rm", "romans",
            "roem", "rom", "roemer", "romer",
            "romanos", "ad romanos",
        ],
    },
    BookAliases {
        usfm: "1CO",
        name: "1 Corinthians",
        aliases: &[
            "1co", "1 co", "1cor", "1 cor", "1corinthians", "1 corinthians",
            "1kor", "1 kor", "1korinther", "1 korinther",
            "1 corinthios", "1 ad corinthios",
        ],
    },
    BookAliases {
        usfm: "2CO",
        name: "2 Corinthians",
        aliases: &[
            "2co", "2 co", "2cor", "2 cor", "2corinthians", "2 corinthians",
            "2kor", "2 kor", "2korinther", "2 korinther",
            "2 corinthios", "2 ad corinthios",
        ],
    },
    BookAliases {
        usfm: "GAL",
        name: "Galatians",
        aliases: &["gal", "ga", "galatians", "galater", "galatas", "ad galatas"],
    },
    BookAliases {
        usfm: "EPH",
        name: "Ephesians",
        aliases: &["eph", "ep", "ephesians", "epheser", "ephesios", "ad ephesios"],
    },
    BookAliases {
        usfm: "PHP",
        name: "Philippians",
        aliases: &[
            "php", "phil", "pp", "philippians",
            "philipper",
            "philippenses", "ad philippenses",
        ],
    },
    BookAliases {
        usfm: "COL",
        name: "Colossians",
        aliases: &["col", "co", "colossians", "kol", "kolosser", "colossenses", "ad colossenses"],
    },
    BookAliases {
        usfm: "1TH",
        name: "1 Thessalonians",
        aliases: &[
            "1th", "1 th", "1thess", "1 thess", "1thes", "1 thes",
            "1thessalonians", "1 thessalonians", "1thessalonicher", "1 thessalonicher",
            "1 thessalonicenses", "1 ad thessalonicenses",
        ],
    },
    BookAliases {
        usfm: "2TH",
        name: "2 Thessalonians",
        aliases: &[
            "2th", "2 th", "2thess", "2 thess", "2thes", "2 thes",
            "2thessalonians", "2 thessalonians", "2thessalonicher", "2 thessalonicher",
            "2 thessalonicenses", "2 ad thessalonicenses",
        ],
    },
    BookAliases {
        usfm: "1TI",
        name: "1 Timothy",
        aliases: &[
            "1ti", "1 ti", "1tim", "1 tim", "1timothy", "1 timothy",
            "1timotheus", "1 timotheus",
            "1 timotheum", "1 ad timotheum",
        ],
    },
    BookAliases {
        usfm: "2TI",
        name: "2 Timothy",
        aliases: &[
            "2ti", "2 ti", "2tim", "2 tim", "2timothy", "2 timothy",
            "2timotheus", "2 timotheus",
            "2 timotheum", "2 ad timotheum",
        ],
    },
    BookAliases {
        usfm: "TIT",
        name: "Titus",
        aliases: &["tit", "ti", "titus", "titum", "ad titum"],
    },
    BookAliases {
        usfm: "PHM",
        name: "Philemon",
        aliases: &["phm", "phlm", "pm", "philemon", "philemonem", "ad philemonem"],
    },
    BookAliases {
        usfm: "HEB",
        name: "Hebrews",
        aliases: &[
            "heb", "he", "hebrews",
            "hebr", "hebraeer", "hebraer",
            "hebraeos", "ad hebraeos",
        ],
    },
    BookAliases {
        usfm: "JAS",
        name: "James",
        aliases: &[
            "jas", "jm", "jam", "james",
            "jak", "jakobus",
            "iac", "iacobi", "iacobus", "jacobi", "jacobus",
        ],
    },
    BookAliases {
        usfm: "1PE",
        name: "1 Peter",
        aliases: &[
            "1pe", "1 pe", "1pet", "1 pet", "1pt", "1 pt", "1peter", "1 peter",
            "1petr", "1 petr", "1petrus", "1 petrus",
            "1 petri", "1petri",
        ],
    },
    BookAliases {
        usfm: "2PE",
        name: "2 Peter",
        aliases: &[
            "2pe", "2 pe", "2pet", "2 pet", "2pt", "2 pt", "2peter", "2 peter",
            "2petr", "2 petr", "2petrus", "2 petrus",
            "2 petri", "2petri",
        ],
    },
    BookAliases {
        usfm: "1JN",
        name: "1 John",
        aliases: &[
            "1jn", "1 jn", "1jhn", "1 jhn", "1joh", "1 joh", "1john", "1 john",
            "1johannes", "1 johannes",
            "1 ioannis", "1ioannis", "1 ioannes", "1 joannis",
        ],
    },
    BookAliases {
        usfm: "2JN",
        name: "2 John",
        aliases: &[
            "2jn", "2 jn", "2jhn", "2 jhn", "2joh", "2 joh", "2john", "2 john",
            "2johannes", "2 johannes",
            "2 ioannis", "2ioannis", "2 ioannes", "2 joannis",
        ],
    },
    BookAliases {
        usfm: "3JN",
        name: "3 John",
        aliases: &[
            "3jn", "3 jn", "3jhn", "3 jhn", "3joh", "3 joh", "3john", "3 john",
            "3johannes", "3 johannes",
            "3 ioannis", "3ioannis", "3 ioannes", "3 joannis",
        ],
    },
    BookAliases {
        usfm: "JUD",
        name: "Jude",
        aliases: &["jud", "jude", "judas", "iudae", "iudas", "judae"],
    },
    BookAliases {
        usfm: "REV",
        name: "Revelation",
        aliases: &[
            "rev", "re", "rv", "revelation", "revelations",
            "offb", "offenbarung",
            "apoc", "apocalypsis", "apocalypse",
        ],
    },
];

/// Return the canonical English display name for a 3-letter USFM book ID.
pub fn canonical_book_name(book_id: &str) -> Option<&'static str> {
    let upper = book_id.trim().to_uppercase();
    BOOK_TABLE
        .iter()
        .find(|entry| entry.usfm == upper)
        .map(|entry| entry.name)
}

/// Parse a free-form passage reference in English, German, or Latin into a canonical
/// [`PassageRef`] with an uppercase 3-letter USFM book ID.
///
/// Supported examples:
/// - `"John 3:16"` -> `JHN 3:16`
/// - `"jhn 3:16-18"` -> `JHN 3:16-18`
/// - `"1 Cor 13"` -> `1CO 13`
/// - `"Ps 23"` / `"Psalm 23"` -> `PSA 23`
/// - `"Johannes 1:1"` -> `JHN 1:1`
/// - `"Ioannes 1:1"` -> `JHN 1:1`
/// - `"Römer 8:28"` / `"Römer 8,28-30"` -> `ROM 8:28` / `ROM 8:28-30`
/// - `"Genesis 1"` / `"1 Mose 1:1"` / `"1. Mose 1,1"` -> `GEN 1` / `GEN 1:1`
pub fn parse_reference(input: &str) -> Option<PassageRef> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Split into (book_part, numeric_ref_part) by finding the last whitespace-delimited
    // token that starts with a digit and contains chapter[:verse[-verse_end]].
    // Also handle spaces around ':' / ',' / '-' like "John 3:16 - 18" by scanning from the right.
    let (book_raw, ref_raw) = split_book_and_numbers(trimmed)?;
    let book_id = resolve_book_id(book_raw)?;
    let (chapter, verse, verse_end) = parse_chapter_verse(ref_raw)?;

    if chapter == 0 {
        return None;
    }

    match (verse, verse_end) {
        (Some(start), Some(end)) => {
            if start == 0 || end == 0 {
                return None;
            }
            Some(PassageRef::verse_range(book_id, chapter, start, end))
        }
        (Some(v), None) => {
            if v == 0 {
                return None;
            }
            Some(PassageRef::verse(book_id, chapter, v))
        }
        (None, None) => Some(PassageRef::chapter(book_id, chapter)),
        (None, Some(_)) => None,
    }
}

/// What a reader typed to go somewhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedPassage {
    pub passage: PassageRef,
    /// Only a book was named, which may just as well be a word to look for.
    pub book_only: bool,
}

/// Like [`parse_reference`], but also knows books by the names they have in
/// the reader's translation, and accepts a book by itself.
pub fn parse_typed(input: &str, books: &[Book]) -> Option<TypedPassage> {
    let input = input.trim();
    let named = |name: &str| {
        let name = fold(name.trim());
        books.iter().find(|b| fold(&b.name) == name).map(|b| b.id.clone())
    };
    let whole = |id: String| TypedPassage { passage: PassageRef::chapter(id, 1), book_only: true };
    if let Some(id) = named(input) {
        return Some(whole(id));
    }
    let own = split_book_and_numbers(input).and_then(|(book, numbers)| {
        let id = named(book)?;
        // The numbers are read the same way with any book.
        let passage = parse_reference(&format!("GEN {numbers}"))?;
        Some(PassageRef { book_id: id, ..passage })
    });
    if let Some(passage) = own.or_else(|| parse_reference(input)) {
        return Some(TypedPassage { passage, book_only: false });
    }
    let name = normalize_book_name(input);
    (name.len() >= 3).then(|| exact_book_id(&name)).flatten().map(|id| whole(id.into()))
}

/// Split input into `(book_part, numeric_part)`.
///
/// Finds the boundary where the chapter/verse specification begins, while preserving
/// leading book numbers like `"1 Cor 13"`, `"1. Mose 1:1"`, `"2. Korinther 5,17"`.
fn split_book_and_numbers(input: &str) -> Option<(&str, &str)> {
    let bytes = input.as_bytes();
    let mut i = bytes.len();

    // Walk backwards over the numeric reference tail (digits, ':', ',', '-', en-dash, em-dash, spaces).
    // Stop once we hit a character that cannot be part of a chapter/verse spec.
    while i > 0 {
        let ch = input[..i].chars().next_back()?;
        if ch.is_ascii_digit() || matches!(ch, ':' | ',' | '-' | '–' | '—' | ' ' | '\t') {
            i -= ch.len_utf8();
        } else {
            break;
        }
    }

    // If the entire string was digits/separators, there is no book name.
    if i == 0 {
        return None;
    }

    let book_part = input[..i].trim();
    let num_part = input[i..].trim();

    if book_part.is_empty() || num_part.is_empty() {
        return None;
    }

    Some((book_part, num_part))
}

/// Parse chapter and optional verse / verse range from strings like:
/// `"13"`, `"3:16"`, `"3:16-18"`, `"3,16–18"`, `"3:16 - 18"`.
fn parse_chapter_verse(raw: &str) -> Option<(u16, Option<u16>, Option<u16>)> {
    // Normalize en-dash / em-dash to ASCII hyphen and strip internal whitespace.
    let compact: String = raw
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '–' | '—' => '-',
            other => other,
        })
        .collect();

    if compact.is_empty() {
        return None;
    }

    // Check for ':' or ',' separator between chapter and verse.
    let sep_pos = compact.find(':').or_else(|| compact.find(','));
    match sep_pos {
        None => {
            // Chapter only (no verse)
            let chapter: u16 = compact.parse().ok()?;
            Some((chapter, None, None))
        }
        Some(idx) => {
            let ch_str = &compact[..idx];
            let verse_str = &compact[idx + 1..];
            if ch_str.is_empty() || verse_str.is_empty() {
                return None;
            }
            let chapter: u16 = ch_str.parse().ok()?;

            if let Some(dash_idx) = verse_str.find('-') {
                let start_str = &verse_str[..dash_idx];
                let end_str = &verse_str[dash_idx + 1..];
                if start_str.is_empty() || end_str.is_empty() {
                    return None;
                }
                let start: u16 = start_str.parse().ok()?;
                let end: u16 = end_str.parse().ok()?;
                Some((chapter, Some(start), Some(end)))
            } else {
                let verse: u16 = verse_str.parse().ok()?;
                Some((chapter, Some(verse), None))
            }
        }
    }
}

/// Resolve a book name or abbreviation (English, German, Latin) to its canonical
/// 3-letter USFM code.
fn resolve_book_id(raw_book: &str) -> Option<&'static str> {
    let norm = normalize_book_name(raw_book);
    if norm.is_empty() {
        return None;
    }

    if let Some(id) = exact_book_id(&norm) {
        return Some(id);
    }

    // Unambiguous prefix match (minimum 3 chars) so partial typing in Cmd+K works smoothly
    if norm.len() >= 3 {
        let mut matched: Option<&'static str> = None;
        for entry in BOOK_TABLE {
            let hits = entry
                .aliases
                .iter()
                .any(|&a| a.starts_with(norm.as_str()));
            if hits {
                if matched.is_some() && matched != Some(entry.usfm) {
                    // Ambiguous prefix
                    return None;
                }
                matched = Some(entry.usfm);
            }
        }
        if matched.is_some() {
            return matched;
        }
    }

    None
}

/// A normalized name that is in the table as it stands, with or without spaces.
fn exact_book_id(norm: &str) -> Option<&'static str> {
    for entry in BOOK_TABLE {
        if entry.usfm.eq_ignore_ascii_case(&norm) {
            return Some(entry.usfm);
        }
        if entry.aliases.iter().any(|&a| a == norm) {
            return Some(entry.usfm);
        }
    }

    // Also try without spaces (e.g., "1cor" vs "1 cor")
    let no_spaces: String = norm.chars().filter(|c| *c != ' ').collect();
    for entry in BOOK_TABLE {
        if entry.aliases.iter().any(|&a| {
            let a_compact: String = a.chars().filter(|c| *c != ' ').collect();
            a_compact == no_spaces
        }) {
            return Some(entry.usfm);
        }
    }
    None
}

/// Normalize a raw book string for lookup:
/// - lowercase
/// - fold German umlauts (`ä -> ae`, `ö -> oe`, `ü -> ue`, `ß -> ss`) and Latin/common accents
/// - strip dots/periods (e.g. `"1. Mose"` -> `"1 mose"`, `"Gen."` -> `"gen"`)
/// - convert leading Roman numerals (`I `, `II `, `III `) to Arabic (`1 `, `2 `, `3 `)
/// - collapse multiple spaces
fn normalize_book_name(raw: &str) -> String {
    let mut folded = String::with_capacity(raw.len() + 4);
    for ch in raw.chars() {
        match ch {
            'ä' | 'Ä' => folded.push_str("ae"),
            'ö' | 'Ö' => folded.push_str("oe"),
            'ü' | 'Ü' => folded.push_str("ue"),
            'ß' => folded.push_str("ss"),
            'á' | 'à' | 'â' | 'ā' | 'Á' | 'À' | 'Â' | 'Ā' => folded.push('a'),
            'é' | 'è' | 'ê' | 'ē' | 'ë' | 'É' | 'È' | 'Ê' | 'Ē' => folded.push('e'),
            'í' | 'ì' | 'î' | 'ī' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ī' => folded.push('i'),
            'ó' | 'ò' | 'ô' | 'ō' | 'Ó' | 'Ò' | 'Ô' | 'Ō' => folded.push('o'),
            'ú' | 'ù' | 'û' | 'ū' | 'Ú' | 'Ù' | 'Û' | 'Ū' => folded.push('u'),
            '.' => folded.push(' '),
            c if c.is_ascii_alphanumeric() || c.is_whitespace() => {
                folded.push(c.to_ascii_lowercase());
            }
            _ => {}
        }
    }

    let tokens: Vec<&str> = folded.split_whitespace().collect();
    if tokens.is_empty() {
        return String::new();
    }

    let mut out = Vec::with_capacity(tokens.len());
    for (idx, tok) in tokens.iter().enumerate() {
        if idx == 0 && tokens.len() > 1 {
            match *tok {
                "i" | "first" | "1st" => out.push("1"),
                "ii" | "second" | "2nd" => out.push("2"),
                "iii" | "third" | "3rd" => out.push("3"),
                other => out.push(other),
            }
        } else {
            out.push(*tok);
        }
    }

    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_translation_s_own_names_and_books_alone() {
        let book = |id: &str, name: &str| Book {
            id: id.into(),
            name: name.into(),
            abbrev: name.into(),
            testament: crate::models::Testament::Old,
            chapter_count: 9,
        };
        let books = [book("1ES", "1 Esdras"), book("PS2", "Psalm 151"), book("EXO", "Éxodo")];
        let typed = |input: &str| {
            parse_typed(input, &books).map(|t| (t.passage.book_id, t.passage.chapter, t.passage.verse, t.book_only))
        };
        assert_eq!(typed("1 Esdras 3:2"), Some(("1ES".into(), 3, Some(2), false)));
        assert_eq!(typed("exodo 20"), Some(("EXO".into(), 20, None, false)));
        assert_eq!(typed("psalm 151"), Some(("PS2".into(), 1, None, true)));
        assert_eq!(typed("Psalm 23"), Some(("PSA".into(), 23, None, false)));
        assert_eq!(typed("1 john"), Some(("1JN".into(), 1, None, true)));
        assert_eq!(typed("John 3:16"), Some(("JHN".into(), 3, Some(16), false)));
        assert_eq!(typed("still waters"), None);
        assert_eq!(typed("he"), None);
    }

    #[test]
    fn parses_english_references() {
        assert_eq!(
            parse_reference("John 3:16"),
            Some(PassageRef::verse("JHN", 3, 16))
        );
        assert_eq!(
            parse_reference("jhn 3:16-18"),
            Some(PassageRef::verse_range("JHN", 3, 16, 18))
        );
        assert_eq!(
            parse_reference("1 Cor 13"),
            Some(PassageRef::chapter("1CO", 13))
        );
        assert_eq!(
            parse_reference("1Cor 13:4–7"),
            Some(PassageRef::verse_range("1CO", 13, 4, 7))
        );
        assert_eq!(
            parse_reference("Ps 23"),
            Some(PassageRef::chapter("PSA", 23))
        );
        assert_eq!(
            parse_reference("Psalm 23"),
            Some(PassageRef::chapter("PSA", 23))
        );
        assert_eq!(
            parse_reference("Genesis 1"),
            Some(PassageRef::chapter("GEN", 1))
        );
        assert_eq!(
            parse_reference("Song of Solomon 2:1"),
            Some(PassageRef::verse("SNG", 2, 1))
        );
        assert_eq!(
            parse_reference("Rev. 21:1-4"),
            Some(PassageRef::verse_range("REV", 21, 1, 4))
        );
    }

    #[test]
    fn parses_german_references() {
        assert_eq!(
            parse_reference("Johannes 1:1"),
            Some(PassageRef::verse("JHN", 1, 1))
        );
        assert_eq!(
            parse_reference("Römer 8:28"),
            Some(PassageRef::verse("ROM", 8, 28))
        );
        assert_eq!(
            parse_reference("Römer 8,28-30"),
            Some(PassageRef::verse_range("ROM", 8, 28, 30))
        );
        assert_eq!(
            parse_reference("1 Mose 1:1"),
            Some(PassageRef::verse("GEN", 1, 1))
        );
        assert_eq!(
            parse_reference("1. Mose 1,1"),
            Some(PassageRef::verse("GEN", 1, 1))
        );
        assert_eq!(
            parse_reference("2. Korinther 5,17"),
            Some(PassageRef::verse("2CO", 5, 17))
        );
        assert_eq!(
            parse_reference("Sprüche 3:5-6"),
            Some(PassageRef::verse_range("PRO", 3, 5, 6))
        );
        assert_eq!(
            parse_reference("Offenbarung 22:20"),
            Some(PassageRef::verse("REV", 22, 20))
        );
        assert_eq!(
            parse_reference("1. Könige 18:21"),
            Some(PassageRef::verse("1KI", 18, 21))
        );
    }

    #[test]
    fn parses_latin_references() {
        assert_eq!(
            parse_reference("Ioannes 1:1"),
            Some(PassageRef::verse("JHN", 1, 1))
        );
        assert_eq!(
            parse_reference("Ad Romanos 8:28"),
            Some(PassageRef::verse("ROM", 8, 28))
        );
        assert_eq!(
            parse_reference("Psalmi 23:1"),
            Some(PassageRef::verse("PSA", 23, 1))
        );
        assert_eq!(
            parse_reference("Apocalypsis 21:4"),
            Some(PassageRef::verse("REV", 21, 4))
        );
        assert_eq!(
            parse_reference("II Timotheum 3:16"),
            Some(PassageRef::verse("2TI", 3, 16))
        );
        assert_eq!(
            parse_reference("Canticum Canticorum 2:1"),
            Some(PassageRef::verse("SNG", 2, 1))
        );
        assert_eq!(
            parse_reference("Actus Apostolorum 2:42"),
            Some(PassageRef::verse("ACT", 2, 42))
        );
    }

    #[test]
    fn rejects_invalid_inputs() {
        assert_eq!(parse_reference(""), None);
        assert_eq!(parse_reference("   "), None);
        assert_eq!(parse_reference("John"), None);
        assert_eq!(parse_reference("123"), None);
        assert_eq!(parse_reference("UnknownBook 1:1"), None);
        assert_eq!(parse_reference("John 0:1"), None);
        assert_eq!(parse_reference("John 3:0"), None);
        assert_eq!(parse_reference("John 3:"), None);
    }

    #[test]
    fn canonical_names_lookup() {
        assert_eq!(canonical_book_name("JHN"), Some("John"));
        assert_eq!(canonical_book_name("psa"), Some("Psalms"));
        assert_eq!(canonical_book_name("1CO"), Some("1 Corinthians"));
        assert_eq!(canonical_book_name("XXX"), None);
    }
}
