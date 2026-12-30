use lang_visor::{LanguageDetector, ModelVariant};

#[test]
fn detects_representative_languages() {
    let det = LanguageDetector::from_dir(env!("CARGO_MANIFEST_DIR")).expect("load artifacts");
    let cases = [
        ("The quick brown fox jumps over the lazy dog.", "en"),
        ("Съешь же ещё этих мягких французских булок, да выпей чаю.", "ru"),
        ("Ein schneller brauner Fuchs springt über den faulen Hund.", "de"),
        ("Le renard brun rapide saute par-dessus le chien paresseux.", "fr"),
        ("El rápido zorro marrón salta sobre el perro perezoso.", "es"),
        ("Szybki brązowy lis przeskakuje nad leniwym psem.", "pl"),
        ("我想要一杯热咖啡，谢谢你。", "zh"),
        ("これは日本語の文章です。", "ja"),
    ];
    for (text, want) in cases {
        let got = det.detect(text).expect("some language");
        assert_eq!(got.language, want, "text={text:?} got={got:?}");
    }
    assert!(det.detect("").is_none());
}

#[cfg(feature = "bundled")]
#[test]
fn bundled_constructor_works() {
    let det = LanguageDetector::new().expect("load bundled artifacts");
    assert_eq!(det.detect_lang("Bonjour le monde"), Some("fr"));
}

#[cfg(feature = "bundled")]
#[test]
fn dense_detectors_do_not_share_freq_cache() {
    let full = LanguageDetector::new().expect("load full76");
    let fast = LanguageDetector::new_variant(ModelVariant::Fast54).expect("load fast54");
    let cases = [
        ("The quick brown fox jumps over the lazy dog.", "en"),
        ("Съешь же ещё этих мягких французских булок, да выпей чаю.", "ru"),
        ("Szybki brązowy lis przeskakuje nad leniwym psem.", "pl"),
        ("Bonjour le monde", "fr"),
    ];
    for (text, want) in cases {
        assert_eq!(full.detect_lang(text), Some(want), "full76: {text:?}");
    }
    for (text, want) in cases {
        assert_eq!(fast.detect_lang(text), Some(want), "fast54 after full76: {text:?}");
    }
}

#[cfg(feature = "bundled")]
#[test]
fn fast54_variant_works() {
    let det = LanguageDetector::new_variant(ModelVariant::Fast54).expect("load fast54 artifacts");
    assert_eq!(det.detect_lang("Bonjour le monde"), Some("fr"));
    assert_eq!(det.detect_lang("Съешь же ещё этих мягких французских булок, да выпей чаю."), Some("ru"));
    assert_eq!(det.detect_lang("我想要一杯热咖啡，谢谢你。"), Some("zh"));
    assert_eq!(det.languages(), &lang_visor::LANGUAGES_FAST);
}

#[cfg(feature = "bundled")]
#[test]
fn tiny54_variant_works() {
    let det = LanguageDetector::new_variant(ModelVariant::Tiny54).expect("load tiny54 artifacts");
    assert_eq!(det.detect_lang("Bonjour le monde"), Some("fr"));
    assert_eq!(det.detect_lang("Съешь же ещё этих мягких французских булок, да выпей чаю."), Some("ru"));
    assert_eq!(det.detect_lang("我想要一杯热咖啡，谢谢你。"), Some("zh"));
    assert_eq!(det.languages(), &lang_visor::LANGUAGES_FAST);
    let dir_det = LanguageDetector::from_dir_variant(env!("CARGO_MANIFEST_DIR"), ModelVariant::Tiny54)
        .expect("load tiny54 from dir");
    assert_eq!(dir_det.detect_lang("The quick brown fox jumps over the lazy dog."), Some("en"));
    let conv = LanguageDetector::new_tiny54().expect("load tiny54 convenience");
    assert_eq!(conv.detect_lang("Szybki brązowy lis przeskakuje nad leniwym psem."), Some("pl"));
}
