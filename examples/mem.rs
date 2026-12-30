use lang_visor::{LanguageDetector, ModelVariant};
use std::time::Instant;

fn main() -> Result<(), String> {
    let variant = match std::env::args().nth(1).as_deref() {
        None | Some("full76") => ModelVariant::Full76,
        Some("fast54") => ModelVariant::Fast54,
        Some("tiny54") => ModelVariant::Tiny54,
        Some(other) => return Err(format!("unknown variant {other} (use full76|fast54|tiny54)")),
    };
    let t = Instant::now();
    let det = LanguageDetector::from_dir_variant(env!("CARGO_MANIFEST_DIR"), variant)?;
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    let _ = det.detect("The quick brown fox jumps over the lazy dog.");
    println!("mem variant={} load_ms={:.1} languages={}", variant.name(), ms, det.languages().len());
    std::thread::sleep(std::time::Duration::from_secs(15));
    Ok(())
}
