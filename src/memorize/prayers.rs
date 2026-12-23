//! Built-in library of traditional, public-domain common prayers in English
//! (`eng`), German (`deu`) and Latin (`lat`), plus helpers for adding prayers
//! and verses to the deck.
//!
//! Texts follow long-established traditional forms (Book of Common Prayer,
//! Luther's catechism / Book of Concord German, the Latin liturgy and the
//! Clementine Vulgate) which are in the public domain; see `data/LICENSES.md`.

use super::{Deck, DeckError, MemoryItem, MemoryItemKey, normalize_language};
use crate::models::{LanguageCode, PassageRef};
use chrono::{DateTime, Utc};

/// A prayer shipped with the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuiltinPrayer {
    /// Canonical id shared by all languages (e.g. `lords-prayer`).
    pub id: &'static str,
    /// ISO 639-3 code: `eng`, `deu` or `lat`.
    pub language: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub text: &'static str,
}

impl BuiltinPrayer {
    pub fn language_code(&self) -> LanguageCode {
        LanguageCode(self.language.to_string())
    }

    pub fn key(&self) -> MemoryItemKey {
        MemoryItemKey::prayer(self.id, self.language_code())
    }

    pub fn to_item(&self, now: DateTime<Utc>) -> MemoryItem {
        MemoryItem::new(self.key(), self.title, self.subtitle, self.text, now)
    }
}

const BCP: &str = "Traditional (Book of Common Prayer)";
const TRAD_DE: &str = "Traditionelle Fassung";
const TRAD_LA: &str = "Traditional Latin";

static PRAYERS: &[BuiltinPrayer] = &[
    // ---------------------------------------------------------------- Lord's Prayer
    BuiltinPrayer {
        id: "lords-prayer",
        language: "eng",
        title: "The Lord's Prayer",
        subtitle: BCP,
        text: "Our Father, who art in heaven, hallowed be thy Name. Thy kingdom come, thy will be done, on earth as it is in heaven. Give us this day our daily bread. And forgive us our trespasses, as we forgive those who trespass against us. And lead us not into temptation, but deliver us from evil. For thine is the kingdom, and the power, and the glory, for ever and ever. Amen.",
    },
    BuiltinPrayer {
        id: "lords-prayer",
        language: "deu",
        title: "Vaterunser",
        subtitle: "Traditionelle Fassung (Luther)",
        text: "Vater unser, der du bist im Himmel. Geheiligt werde dein Name. Dein Reich komme. Dein Wille geschehe, wie im Himmel, also auch auf Erden. Unser täglich Brot gib uns heute. Und vergib uns unsere Schuld, wie wir unsern Schuldigern vergeben. Und führe uns nicht in Versuchung, sondern erlöse uns von dem Übel. Denn dein ist das Reich und die Kraft und die Herrlichkeit in Ewigkeit. Amen.",
    },
    BuiltinPrayer {
        id: "lords-prayer",
        language: "lat",
        title: "Pater Noster",
        subtitle: TRAD_LA,
        text: "Pater noster, qui es in caelis, sanctificetur nomen tuum. Adveniat regnum tuum. Fiat voluntas tua, sicut in caelo et in terra. Panem nostrum quotidianum da nobis hodie, et dimitte nobis debita nostra, sicut et nos dimittimus debitoribus nostris. Et ne nos inducas in tentationem, sed libera nos a malo. Amen.",
    },
    // ---------------------------------------------------------------- Apostles' Creed
    BuiltinPrayer {
        id: "apostles-creed",
        language: "eng",
        title: "Apostles' Creed",
        subtitle: BCP,
        text: "I believe in God the Father Almighty, Maker of heaven and earth: And in Jesus Christ his only Son our Lord, Who was conceived by the Holy Ghost, Born of the Virgin Mary, Suffered under Pontius Pilate, Was crucified, dead, and buried: He descended into hell; The third day he rose again from the dead; He ascended into heaven, And sitteth on the right hand of God the Father Almighty; From thence he shall come to judge the quick and the dead. I believe in the Holy Ghost; The holy Catholic Church; The Communion of Saints; The Forgiveness of sins; The Resurrection of the body, And the Life everlasting. Amen.",
    },
    BuiltinPrayer {
        id: "apostles-creed",
        language: "deu",
        title: "Apostolisches Glaubensbekenntnis",
        subtitle: "Traditionelle Fassung (Kleiner Katechismus)",
        text: "Ich glaube an Gott den Vater, den Allmächtigen, Schöpfer Himmels und der Erde. Und an Jesum Christum, seinen eingeborenen Sohn, unsern Herrn, der empfangen ist von dem Heiligen Geist, geboren von der Jungfrau Maria, gelitten unter Pontio Pilato, gekreuziget, gestorben und begraben, niedergefahren zur Hölle, am dritten Tage wieder auferstanden von den Toten, aufgefahren gen Himmel, sitzend zur Rechten Gottes, des allmächtigen Vaters, von dannen er kommen wird, zu richten die Lebendigen und die Toten. Ich glaube an den Heiligen Geist, eine heilige christliche Kirche, die Gemeinde der Heiligen, Vergebung der Sünden, Auferstehung des Fleisches und ein ewiges Leben. Amen.",
    },
    BuiltinPrayer {
        id: "apostles-creed",
        language: "lat",
        title: "Symbolum Apostolorum",
        subtitle: TRAD_LA,
        text: "Credo in Deum Patrem omnipotentem, Creatorem caeli et terrae. Et in Iesum Christum, Filium eius unicum, Dominum nostrum, qui conceptus est de Spiritu Sancto, natus ex Maria Virgine, passus sub Pontio Pilato, crucifixus, mortuus, et sepultus, descendit ad inferos, tertia die resurrexit a mortuis, ascendit ad caelos, sedet ad dexteram Dei Patris omnipotentis, inde venturus est iudicare vivos et mortuos. Credo in Spiritum Sanctum, sanctam Ecclesiam catholicam, sanctorum communionem, remissionem peccatorum, carnis resurrectionem, vitam aeternam. Amen.",
    },
    // ---------------------------------------------------------------- Glory Be
    BuiltinPrayer {
        id: "glory-be",
        language: "eng",
        title: "Glory Be",
        subtitle: BCP,
        text: "Glory be to the Father, and to the Son, and to the Holy Ghost; as it was in the beginning, is now, and ever shall be, world without end. Amen.",
    },
    BuiltinPrayer {
        id: "glory-be",
        language: "deu",
        title: "Ehre sei dem Vater",
        subtitle: TRAD_DE,
        text: "Ehre sei dem Vater und dem Sohne und dem Heiligen Geiste, wie es war im Anfang, jetzt und immerdar und von Ewigkeit zu Ewigkeit. Amen.",
    },
    BuiltinPrayer {
        id: "glory-be",
        language: "lat",
        title: "Gloria Patri",
        subtitle: TRAD_LA,
        text: "Gloria Patri, et Filio, et Spiritui Sancto. Sicut erat in principio, et nunc, et semper, et in saecula saeculorum. Amen.",
    },
    // ---------------------------------------------------------------- Psalm 23
    BuiltinPrayer {
        id: "psalm-23",
        language: "eng",
        title: "Psalm 23",
        subtitle: "King James Version",
        text: "The LORD is my shepherd; I shall not want. He maketh me to lie down in green pastures: he leadeth me beside the still waters. He restoreth my soul: he leadeth me in the paths of righteousness for his name's sake. Yea, though I walk through the valley of the shadow of death, I will fear no evil: for thou art with me; thy rod and thy staff they comfort me. Thou preparest a table before me in the presence of mine enemies: thou anointest my head with oil; my cup runneth over. Surely goodness and mercy shall follow me all the days of my life: and I will dwell in the house of the LORD for ever.",
    },
    BuiltinPrayer {
        id: "psalm-23",
        language: "deu",
        title: "Psalm 23 (Luther)",
        subtitle: "Lutherbibel 1912",
        text: "Der HERR ist mein Hirte; mir wird nichts mangeln. Er weidet mich auf einer grünen Aue und führet mich zum frischen Wasser. Er erquicket meine Seele; er führet mich auf rechter Straße um seines Namens willen. Und ob ich schon wanderte im finstern Tal, fürchte ich kein Unglück; denn du bist bei mir, dein Stecken und Stab trösten mich. Du bereitest vor mir einen Tisch im Angesicht meiner Feinde. Du salbest mein Haupt mit Öl und schenkest mir voll ein. Gutes und Barmherzigkeit werden mir folgen mein Leben lang, und ich werde bleiben im Hause des HERRN immerdar.",
    },
    BuiltinPrayer {
        id: "psalm-23",
        language: "lat",
        title: "Psalmus 22 (Vulgate)",
        subtitle: "Clementine Vulgate",
        text: "Dominus regit me, et nihil mihi deerit: in loco pascuae ibi me collocavit. Super aquam refectionis educavit me, animam meam convertit. Deduxit me super semitas justitiae, propter nomen suum. Nam, et si ambulavero in medio umbrae mortis, non timebo mala, quoniam tu mecum es. Virga tua, et baculus tuus, ipsa me consolata sunt. Parasti in conspectu meo mensam adversus eos qui tribulant me; impinguasti in oleo caput meum: et calix meus inebrians, quam praeclarus est! Et misericordia tua subsequetur me omnibus diebus vitae meae: et ut inhabitem in domo Domini in longitudinem dierum.",
    },
    // ---------------------------------------------------------------- Nicene Creed
    BuiltinPrayer {
        id: "nicene-creed",
        language: "eng",
        title: "Nicene Creed",
        subtitle: BCP,
        text: "I believe in one God the Father Almighty, Maker of heaven and earth, And of all things visible and invisible: And in one Lord Jesus Christ, the only-begotten Son of God, Begotten of his Father before all worlds, God of God, Light of Light, Very God of very God, Begotten, not made, Being of one substance with the Father; By whom all things were made: Who for us men and for our salvation came down from heaven, And was incarnate by the Holy Ghost of the Virgin Mary, And was made man, And was crucified also for us under Pontius Pilate. He suffered and was buried, And the third day he rose again according to the Scriptures, And ascended into heaven, And sitteth on the right hand of the Father. And he shall come again with glory to judge both the quick and the dead: Whose kingdom shall have no end. And I believe in the Holy Ghost, The Lord and giver of life, Who proceedeth from the Father and the Son, Who with the Father and the Son together is worshipped and glorified, Who spake by the Prophets. And I believe one Catholic and Apostolic Church. I acknowledge one Baptism for the remission of sins. And I look for the Resurrection of the dead, And the life of the world to come. Amen.",
    },
    BuiltinPrayer {
        id: "nicene-creed",
        language: "deu",
        title: "Nicänisches Glaubensbekenntnis",
        subtitle: "Traditionelle Fassung (Konkordienbuch)",
        text: "Ich glaube an einen einigen Gott, den allmächtigen Vater, Schöpfer Himmels und der Erde, alles, das sichtbar und unsichtbar ist. Und an einen einigen Herrn Jesum Christum, Gottes einigen Sohn, der vom Vater geboren ist vor der ganzen Welt, Gott von Gott, Licht vom Licht, wahrhaftigen Gott vom wahrhaftigen Gott, geboren, nicht geschaffen, mit dem Vater in einerlei Wesen, durch welchen alles geschaffen ist; welcher um uns Menschen und um unserer Seligkeit willen vom Himmel kommen ist und leibhaftig worden durch den Heiligen Geist von der Jungfrau Maria und Mensch worden, auch für uns gekreuziget unter Pontio Pilato, gelitten und begraben, und am dritten Tage auferstanden nach der Schrift, und ist aufgefahren gen Himmel und sitzet zur Rechten des Vaters und wird wiederkommen mit Herrlichkeit, zu richten die Lebendigen und die Toten, des Reich kein Ende haben wird. Und an den Herrn, den Heiligen Geist, der da lebendig macht, der vom Vater und dem Sohne ausgehet, der mit dem Vater und dem Sohne zugleich angebetet und zugleich geehret wird, der durch die Propheten geredet hat. Und eine einige, heilige, christliche, apostolische Kirche. Ich bekenne eine einige Taufe zur Vergebung der Sünden und warte auf die Auferstehung der Toten und ein Leben der zukünftigen Welt. Amen.",
    },
    BuiltinPrayer {
        id: "nicene-creed",
        language: "lat",
        title: "Symbolum Nicaenum",
        subtitle: TRAD_LA,
        text: "Credo in unum Deum, Patrem omnipotentem, factorem caeli et terrae, visibilium omnium et invisibilium. Et in unum Dominum Iesum Christum, Filium Dei unigenitum, et ex Patre natum ante omnia saecula. Deum de Deo, lumen de lumine, Deum verum de Deo vero, genitum, non factum, consubstantialem Patri: per quem omnia facta sunt. Qui propter nos homines et propter nostram salutem descendit de caelis. Et incarnatus est de Spiritu Sancto ex Maria Virgine, et homo factus est. Crucifixus etiam pro nobis sub Pontio Pilato; passus et sepultus est, et resurrexit tertia die, secundum Scripturas, et ascendit in caelum, sedet ad dexteram Patris. Et iterum venturus est cum gloria, iudicare vivos et mortuos, cuius regni non erit finis. Et in Spiritum Sanctum, Dominum et vivificantem: qui ex Patre Filioque procedit. Qui cum Patre et Filio simul adoratur et conglorificatur: qui locutus est per prophetas. Et unam, sanctam, catholicam et apostolicam Ecclesiam. Confiteor unum baptisma in remissionem peccatorum. Et exspecto resurrectionem mortuorum, et vitam venturi saeculi. Amen.",
    },
    // ---------------------------------------------------------------- Prayer of St. Francis
    BuiltinPrayer {
        id: "st-francis",
        language: "eng",
        title: "Prayer of St. Francis",
        subtitle: "Traditional (1920s English)",
        text: "Lord, make me an instrument of your peace: where there is hatred, let me sow love; where there is injury, pardon; where there is doubt, faith; where there is despair, hope; where there is darkness, light; where there is sadness, joy. O divine Master, grant that I may not so much seek to be consoled as to console, to be understood as to understand, to be loved as to love. For it is in giving that we receive, it is in pardoning that we are pardoned, and it is in dying that we are born to eternal life. Amen.",
    },
    BuiltinPrayer {
        id: "st-francis",
        language: "deu",
        title: "Gebet des heiligen Franziskus",
        subtitle: TRAD_DE,
        text: "Herr, mache mich zu einem Werkzeug deines Friedens, dass ich liebe, wo man hasst; dass ich verzeihe, wo man beleidigt; dass ich verbinde, wo Streit ist; dass ich die Wahrheit sage, wo der Irrtum herrscht; dass ich den Glauben bringe, wo der Zweifel drückt; dass ich die Hoffnung wecke, wo Verzweiflung quält; dass ich ein Licht anzünde, wo die Finsternis regiert; dass ich Freude bringe, wo der Kummer wohnt. Herr, lass mich trachten, nicht, dass ich getröstet werde, sondern dass ich tröste; nicht, dass ich verstanden werde, sondern dass ich verstehe; nicht, dass ich geliebt werde, sondern dass ich liebe. Denn wer da hingibt, der empfängt; wer sich selbst vergisst, der findet; wer verzeiht, dem wird verziehen; und wer stirbt, der erwacht zum ewigen Leben. Amen.",
    },
];

/// Every built-in prayer, grouped by prayer and ordered `eng`, `deu`, `lat`.
pub fn builtin_prayers() -> &'static [BuiltinPrayer] {
    PRAYERS
}

/// Look up a built-in prayer by canonical id and language (`en`/`eng`, ...).
pub fn find_prayer(id: &str, language: &LanguageCode) -> Option<&'static BuiltinPrayer> {
    let lang = normalize_language(language);
    PRAYERS.iter().find(|p| p.id == id && p.language == lang.0)
}

/// All built-in prayers available in one language.
pub fn prayers_for_language(language: &LanguageCode) -> impl Iterator<Item = &'static BuiltinPrayer> {
    let lang = normalize_language(language);
    PRAYERS.iter().filter(move |p| p.language == lang.0)
}

/// Distinct canonical prayer ids, in library order.
pub fn prayer_ids() -> Vec<&'static str> {
    let mut ids: Vec<&'static str> = Vec::new();
    for p in PRAYERS {
        if !ids.contains(&p.id) {
            ids.push(p.id);
        }
    }
    ids
}

/// Add a built-in prayer (in one specific language) to the deck.
pub fn add_prayer_to_deck(
    deck: &mut Deck,
    id: &str,
    language: &LanguageCode,
    now: DateTime<Utc>,
) -> Result<MemoryItemKey, DeckError> {
    let prayer = find_prayer(id, language).ok_or_else(|| DeckError::UnknownPrayer {
        id: id.to_string(),
        language: normalize_language(language),
    })?;
    deck.add(prayer.to_item(now))
}

fn slugify(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let f = super::stages::fold_char(c);
        if f.is_ascii_alphanumeric() {
            out.push(f);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() { "prayer".into() } else { out }
}

/// Add a user-written prayer. Its canonical id is `custom-<slug>`, suffixed
/// with a number if needed to stay unique within that language.
pub fn add_custom_prayer(
    deck: &mut Deck,
    title: &str,
    subtitle: &str,
    text: &str,
    language: &LanguageCode,
    now: DateTime<Utc>,
) -> Result<MemoryItemKey, DeckError> {
    if title.trim().is_empty() || text.trim().is_empty() {
        return Err(DeckError::EmptyText);
    }
    let base = format!("custom-{}", slugify(title));
    let mut id = base.clone();
    let mut n = 2;
    while deck.contains(&MemoryItemKey::prayer(id.clone(), language.clone())) {
        id = format!("{base}-{n}");
        n += 1;
    }
    let key = MemoryItemKey::prayer(id, language.clone());
    deck.add(MemoryItem::new(key, title.trim(), subtitle.trim(), text.trim(), now))
}

/// Add a Bible verse or range in a given language/translation to the deck.
pub fn add_verse_to_deck(
    deck: &mut Deck,
    reference: &PassageRef,
    display_title: impl Into<String>,
    translation_code: impl Into<String>,
    language: &LanguageCode,
    text: impl Into<String>,
    now: DateTime<Utc>,
) -> Result<MemoryItemKey, DeckError> {
    let text = text.into();
    let translation_code = translation_code.into();
    let key = MemoryItemKey::verse(reference, language.clone()).in_edition(&translation_code);
    deck.add(MemoryItem::new(
        key,
        display_title,
        translation_code,
        text.trim(),
        now,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memorize::LearningStage;
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 22, 8, 0, 0).unwrap()
    }

    #[test]
    fn library_has_expected_titles_in_all_languages() {
        let expect = [
            ("lords-prayer", "eng", "The Lord's Prayer"),
            ("lords-prayer", "deu", "Vaterunser"),
            ("lords-prayer", "lat", "Pater Noster"),
            ("apostles-creed", "eng", "Apostles' Creed"),
            ("apostles-creed", "deu", "Apostolisches Glaubensbekenntnis"),
            ("apostles-creed", "lat", "Symbolum Apostolorum"),
            ("glory-be", "eng", "Glory Be"),
            ("glory-be", "deu", "Ehre sei dem Vater"),
            ("glory-be", "lat", "Gloria Patri"),
            ("psalm-23", "eng", "Psalm 23"),
            ("psalm-23", "deu", "Psalm 23 (Luther)"),
            ("psalm-23", "lat", "Psalmus 22 (Vulgate)"),
            ("nicene-creed", "eng", "Nicene Creed"),
            ("nicene-creed", "deu", "Nicänisches Glaubensbekenntnis"),
            ("nicene-creed", "lat", "Symbolum Nicaenum"),
            ("st-francis", "eng", "Prayer of St. Francis"),
            ("st-francis", "deu", "Gebet des heiligen Franziskus"),
        ];
        for (id, lang, title) in expect {
            let p = find_prayer(id, &LanguageCode(lang.into()))
                .unwrap_or_else(|| panic!("missing {id}/{lang}"));
            assert_eq!(p.title, title);
            assert!(p.text.split_whitespace().count() >= 15, "{id}/{lang} too short");
            assert!(!p.subtitle.is_empty());
        }
        assert_eq!(builtin_prayers().len(), expect.len());
        assert_eq!(prayer_ids().len(), 6);
        assert_eq!(prayers_for_language(&LanguageCode("la".into())).count(), 5);
        assert!(find_prayer("lords-prayer", &LanguageCode("en".into())).is_some());
        assert!(find_prayer("st-francis", &LanguageCode::latin()).is_none());
    }

    #[test]
    fn texts_are_authentic_openings() {
        let open = |id, lang: LanguageCode| find_prayer(id, &lang).unwrap().text;
        assert!(open("lords-prayer", LanguageCode::english()).starts_with("Our Father, who art in heaven"));
        assert!(open("lords-prayer", LanguageCode::german()).starts_with("Vater unser"));
        assert!(open("lords-prayer", LanguageCode::latin()).starts_with("Pater noster, qui es in caelis"));
        assert!(open("psalm-23", LanguageCode::latin()).starts_with("Dominus regit me"));
        assert!(open("glory-be", LanguageCode::latin()).starts_with("Gloria Patri"));
        assert!(open("nicene-creed", LanguageCode::latin()).starts_with("Credo in unum Deum"));
    }

    #[test]
    fn add_prayer_unknown_and_duplicate() {
        let mut deck = Deck::new();
        let err = add_prayer_to_deck(&mut deck, "st-francis", &LanguageCode::latin(), now());
        assert!(matches!(err, Err(DeckError::UnknownPrayer { .. })));
        let key = add_prayer_to_deck(&mut deck, "psalm-23", &LanguageCode::german(), now()).unwrap();
        let item = deck.get(&key).unwrap();
        assert_eq!(item.title, "Psalm 23 (Luther)");
        assert_eq!(item.stage(), LearningStage::Read);
        assert_eq!(item.created_at, now());
        assert!(matches!(
            add_prayer_to_deck(&mut deck, "psalm-23", &LanguageCode("de".into()), now()),
            Err(DeckError::AlreadyExists(_))
        ));
    }

    #[test]
    fn custom_prayers_get_unique_ids() {
        let mut deck = Deck::new();
        let a = add_custom_prayer(
            &mut deck,
            "Abendgebet für Kinder",
            "Custom",
            "Müde bin ich, geh zur Ruh, schließe beide Äuglein zu.",
            &LanguageCode::german(),
            now(),
        )
        .unwrap();
        assert_eq!(a.canonical_id, "custom-abendgebet-fur-kinder");
        let b = add_custom_prayer(
            &mut deck,
            "Abendgebet für Kinder",
            "",
            "Another text.",
            &LanguageCode::german(),
            now(),
        )
        .unwrap();
        assert_eq!(b.canonical_id, "custom-abendgebet-fur-kinder-2");
        // Same title in another language keeps the base id.
        let c = add_custom_prayer(
            &mut deck,
            "Abendgebet für Kinder",
            "",
            "Evening prayer.",
            &LanguageCode::english(),
            now(),
        )
        .unwrap();
        assert_eq!(c.canonical_id, "custom-abendgebet-fur-kinder");
        assert_ne!(a, c);
        assert_eq!(
            add_custom_prayer(&mut deck, "  ", "", "x", &LanguageCode::english(), now()),
            Err(DeckError::EmptyText)
        );
    }

    #[test]
    fn verses_are_distinct_per_language() {
        let mut deck = Deck::new();
        let r = PassageRef::verse("jhn", 3, 16);
        let en = add_verse_to_deck(&mut deck, &r, "John 3:16", "BSB", &LanguageCode::english(), "For God so loved the world", now()).unwrap();
        let de = add_verse_to_deck(&mut deck, &r, "Johannes 3:16", "L12", &LanguageCode::german(), "Also hat Gott die Welt geliebt", now()).unwrap();
        assert_eq!(en.canonical_id, "JHN:3:16");
        assert_ne!(en, de);
        assert!(add_verse_to_deck(&mut deck, &r, "John 3:16", "BSB", &LanguageCode::english(), "For God so loved", now()).is_err());
        assert_eq!(deck.get(&de).unwrap().subtitle, "L12");
    }
}
