//! Every translation on offer, and the order to offer them in.

use super::fold;
use super::helloao::{CANON, testament_for_book};
use crate::models::{Book, Testament, TranslationInfo};

/// A translation that can be added, with what is needed to sort and find it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogEntry {
    pub info: TranslationInfo,
    /// English name of the language, such as "German" for Deutsch.
    pub language: String,
    pub extent: Extent,
    /// How many deuterocanonical books it has.
    pub deuterocanon: u32,
}

/// How much of the Bible a translation has, most first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Extent {
    Whole,
    Testament,
    Portions,
}

impl Extent {
    /// From the number of books and verses. A few catalogue entries list every
    /// book but have the text of only some, so both have to be there.
    pub fn of(books: u32, verses: u32) -> Self {
        if books >= 60 && verses >= 28_000 {
            Extent::Whole
        } else if books >= 26 && verses >= 7_000 {
            Extent::Testament
        } else {
            Extent::Portions
        }
    }

    /// What to say about it; nothing for a whole Bible.
    pub fn note(self) -> Option<&'static str> {
        match self {
            Extent::Whole => None,
            Extent::Testament => Some("One Testament"),
            Extent::Portions => Some("Portions"),
        }
    }
}

/// Basis: editorial judgement from general use, since the catalogue has no figures: the versions best known in each language's churches and print.
const POPULAR: &[&[&str]] = &[
    // English: King James, Berean, World English, American Standard, NET, ...
    &[
        "eng_kjv", "BSB", "ENGWEBP", "eng_asv", "eng_net", "eng_kja", "eng_dra", "eng_gnv", "eng_ylt", "eng_leb",
        "eng_bbe", "eng_dby", "eng_wbs", "eng_rv5",
    ],
    // Spanish: Reina-Valera first
    &["spa_r09", "spa_onbv", "spa_rvg", "spa_vbl", "spa_pdt"],
    // Chinese: Union Version first
    &[
        "cmn_cu1", "cmn_cuv", "cmn_cuvmps", "cmn_cuvmpt", "cmn_cbs", "cmn_cbt", "cmn_csbs", "cmn_csbt",
    ],
    &["por_onbv", "por_blj", "por_bsl"],
    // French: Louis Segond first
    &["fra_lsg", "fra_ost", "fra_jnd", "fra_ncl"],
    // German: Luther first
    &["deu_l12", "deu_sch", "deu_elbbk", "deu_elo", "deu_tkw"],
    &["rus_syn"],
    &["kor_old"],
    &["ind_ayt", "ind_tsi"],
    &["tgl_wp", "tgl_bib"],
    &["ita_riv", "ita_dio"],
    &["pol_ubg", "pol_wp"],
    &["ukr_pan"],
    &["ron_wp", "ron_btf"],
    &["nld_nbg", "nld_1939", "nld_ov"],
    &["arb_vdv", "ARBNAV", "arb_gna"],
    &["HINIRV", "hin_cvb"],
    &["ben_irv", "ben_ocv"],
    &["tam_irv", "tam_tcv"],
    &["tel_irv", "tel_otsa"],
    &["mal_irv", "mal_bib"],
    &["mar_irv", "mar_cbi"],
    &["urd_gvu", "urd_irv"],
    &["vie_1934", "vie_vcb"],
    &["jpn_kou", "jpn_bun"],
    &["tha_bib", "tha_kjv"],
    &["pes_pbs", "pes_opcb"],
    &["hun_wp"],
    &["ces_bkr", "ces_bible"],
    &["swe_fol", "swe_wp", "swe_srb"],
    &["nob_wp"],
    &["dan_det"],
    &["fin_wp"],
    &["hrv_hrsdc"],
    &["srp_dkc", "srp_dkl"],
    &["amh_amh"],
    &["yor_wp", "yor_bib"],
    &["lat_clv"],
    &["hbo_wlc", "HBOMAS"],
    &["heb_mod"],
    &["grc_sbl", "grc_byz", "grc_gtr", "grc_bre"],
];

/// A key to sort translation ids by, the best known first: the place within
/// its own language, then the place of that language, so that a
/// list of all languages begins with the leading translation of each.
pub fn popularity(id: &str) -> (usize, usize) {
    POPULAR
        .iter()
        .enumerate()
        .find_map(|(language, ids)| Some((ids.iter().position(|p| *p == id)?, language)))
        .unwrap_or((usize::MAX, usize::MAX))
}

/// Most popular first, then the most complete, then by name.
pub fn sort_by_popularity(entries: &mut [&CatalogEntry]) {
    entries.sort_by_cached_key(|e| (popularity(&e.info.id), e.extent, e.info.name.to_lowercase()));
}

/// Entries in one language, or in all with `None`, that have every word of
/// `query` in their name, code or language. The most popular come first.
pub fn find<'a>(entries: &'a [CatalogEntry], language: Option<&str>, query: &str) -> Vec<&'a CatalogEntry> {
    let query = fold(query.trim());
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut found: Vec<&CatalogEntry> = entries
        .iter()
        .filter(|e| language.is_none_or(|l| e.info.language == l))
        .filter(|e| {
            if words.is_empty() {
                return true;
            }
            let info = &e.info;
            let text = fold(&format!(
                "{} {} {} {} {}",
                info.name, info.code, info.language_name, e.language, info.language
            ));
            words.iter().all(|w| text.contains(w))
        })
        .collect();
    sort_by_popularity(&mut found);
    found
}

/// The rest of the Bible for a translation that has only `own`: for each part
/// it lacks, the books it needs and which translations to ask for them, most
/// popular first. A translation with some deuterocanonical books has
/// all that its tradition counts, so nothing is added to those.
pub fn lenders<'a>(
    entries: &'a [CatalogEntry],
    borrower: &TranslationInfo,
    own: &[Book],
) -> Vec<(Testament, Vec<&'a TranslationInfo>)> {
    let has = |id: &str| own.iter().any(|b| b.id.eq_ignore_ascii_case(id));
    let lacks_canon = |t: Testament| {
        CANON.iter().any(|(id, _)| testament_for_book(id) == t && !has(id))
    };
    let parts = [
        (Testament::Old, lacks_canon(Testament::Old)),
        (Testament::Deuterocanon, !own.iter().any(|b| b.testament == Testament::Deuterocanon)),
        (Testament::New, lacks_canon(Testament::New)),
    ];
    parts
        .into_iter()
        .filter(|(_, lacking)| *lacking)
        .map(|(part, _)| {
            let mut found: Vec<&CatalogEntry> = entries
                .iter()
                .filter(|e| e.info.language == borrower.language && e.info.id != borrower.id)
                .filter(|e| part != Testament::Deuterocanon || e.deuterocanon > 0)
                .collect();
            sort_by_popularity(&mut found);
            (part, found.into_iter().map(|e| &e.info).collect())
        })
        .collect()
}

/// A language to choose from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Language {
    pub code: String,
    /// In English.
    pub name: String,
    pub own_name: String,
    pub translations: usize,
}

/// Languages matching `query`: English first, then by their English names.
pub fn languages(entries: &[CatalogEntry], query: &str) -> Vec<Language> {
    let query = fold(query.trim());
    let mut found: Vec<Language> = Vec::new();
    let mut at = std::collections::HashMap::new();
    for entry in entries {
        let code = &entry.info.language;
        let i = *at.entry(code.as_str()).or_insert_with(|| {
            found.push(Language {
                code: code.clone(),
                name: entry.language.clone(),
                own_name: entry.info.language_name.clone(),
                translations: 0,
            });
            found.len() - 1
        });
        found[i].translations += 1;
    }
    found.retain(|l| {
        query.is_empty()
            || fold(&format!("{} {}", l.name, l.own_name)).contains(&query)
            || fold(&l.code) == query
    });
    // 'Auhelawa belongs among the As.
    found.sort_by_cached_key(|l| {
        let name = l.name.trim_start_matches(|c: char| !c.is_alphanumeric());
        (l.code != "eng", name.to_lowercase())
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, name: &str, language: (&str, &str, &str), extent: Extent) -> CatalogEntry {
        CatalogEntry {
            info: TranslationInfo {
                id: id.into(),
                code: id.to_uppercase(),
                name: name.into(),
                language: language.0.into(),
                language_name: language.1.into(),
            },
            language: language.2.into(),
            extent,
            deuterocanon: 0,
        }
    }

    fn some() -> Vec<CatalogEntry> {
        let english = ("eng", "English", "English");
        let german = ("deu", "Deutsch", "German");
        vec![
            entry("eng_abc", "Some Gospels", english, Extent::Portions),
            entry("eng_zzz", "Zeal Bible", english, Extent::Whole),
            entry("eng_nt", "A New Testament", english, Extent::Testament),
            entry("eng_yyy", "Young People’s Bible", english, Extent::Whole),
            entry("deu_l12", "Lutherbibel 1912", german, Extent::Whole),
            entry("eng_asv", "American Standard Version", english, Extent::Whole),
            entry("BSB", "Berean Standard Bible", english, Extent::Whole),
            entry("eng_kjv", "King James Version", english, Extent::Whole),
        ]
    }

    fn ids(found: Vec<&CatalogEntry>) -> Vec<&str> {
        found.into_iter().map(|e| e.info.id.as_str()).collect()
    }

    #[test]
    fn popular_then_complete_then_by_name() {
        assert_eq!(
            ids(find(&some(), Some("eng"), "")),
            ["eng_kjv", "BSB", "eng_asv", "eng_yyy", "eng_zzz", "eng_nt", "eng_abc"]
        );
        // With every language, the leading translation of each comes first.
        assert_eq!(ids(find(&some(), None, ""))[..3], ["eng_kjv", "deu_l12", "BSB"]);
    }

    #[test]
    fn missing_books_come_from_the_most_popular_that_has_them() {
        let mut all = some();
        for (id, books) in [("eng_dra", 7), ("eng_other", 15), ("eng_kja", 14)] {
            let mut lender = entry(id, "Lender", ("eng", "English", "English"), Extent::Whole);
            lender.deuterocanon = books;
            all.push(lender);
        }
        let book = |id: &str| Book {
            id: id.into(),
            name: id.into(),
            abbrev: id.into(),
            testament: testament_for_book(id),
            chapter_count: 1,
        };
        let canon: Vec<Book> = CANON
            .iter()
            .map(|(id, _)| book(id))
            .filter(|b| b.testament != Testament::Deuterocanon)
            .collect();
        let kjv = all.iter().find(|e| e.info.id == "eng_kjv").unwrap().info.clone();
        let asked = |own: &[Book]| -> Vec<(Testament, Vec<String>)> {
            lenders(&all, &kjv, own)
                .into_iter()
                .map(|(t, l)| (t, l.into_iter().map(|i| i.id.clone()).collect()))
                .collect()
        };
        let found = asked(&canon);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, Testament::Deuterocanon);
        assert_eq!(found[0].1, ["eng_kja", "eng_dra", "eng_other"]);

        let mut catholic = canon.clone();
        catholic.push(book("TOB"));
        assert!(asked(&catholic).is_empty());

        let new_only: Vec<Book> = canon.into_iter().filter(|b| b.testament == Testament::New).collect();
        let found = asked(&new_only);
        assert_eq!(found.iter().map(|f| f.0).collect::<Vec<_>>(), [Testament::Old, Testament::Deuterocanon]);
        assert_eq!(found[0].1[0], "BSB");
        assert!(!found[0].1.iter().any(|id| id == "deu_l12" || id == "eng_kjv"));
    }

    #[test]
    fn search_knows_languages_by_both_names() {
        assert_eq!(ids(find(&some(), None, "german")), ["deu_l12"]);
        assert_eq!(ids(find(&some(), None, "DEUTSCH luther")), ["deu_l12"]);
        assert!(find(&some(), Some("eng"), "luther").is_empty());
        assert_eq!(ids(find(&some(), Some("eng"), "standard")), ["BSB", "eng_asv"]);
    }

    #[test]
    fn languages_begin_with_english() {
        let all = languages(&some(), "");
        assert_eq!(all.iter().map(|l| (l.name.as_str(), l.translations)).collect::<Vec<_>>(), [
            ("English", 7),
            ("German", 1)
        ]);
        assert_eq!(languages(&some(), "deut").len(), 1);
        assert_eq!(languages(&some(), "ger")[0].code, "deu");
    }

    #[test]
    fn extent_needs_both_books_and_verses() {
        assert_eq!(Extent::of(66, 31_102), Extent::Whole);
        assert_eq!(Extent::of(27, 7_957), Extent::Testament);
        assert_eq!(Extent::of(39, 23_145), Extent::Testament);
        assert_eq!(Extent::of(66, 7_006), Extent::Testament);
        assert_eq!(Extent::of(4, 2_145), Extent::Portions);
    }

    #[test]
    fn ranking_names_nothing_twice() {
        let mut all: Vec<_> = POPULAR.iter().flat_map(|ids| ids.iter()).collect();
        let count = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), count);
    }
}
