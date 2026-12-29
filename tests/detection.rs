use lang_visor::LanguageDetector;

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
