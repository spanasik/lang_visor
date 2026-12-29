use lang_visor::LanguageDetector;
use std::time::Instant;

fn main() -> Result<(), String> {
    let t = Instant::now();
    let det = LanguageDetector::from_dir(env!("CARGO_MANIFEST_DIR"))?;
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    let _ = det.detect("The quick brown fox jumps over the lazy dog.");
    println!("mem load_ms={:.1} languages=76", ms);
    std::thread::sleep(std::time::Duration::from_secs(15));
    Ok(())
}
