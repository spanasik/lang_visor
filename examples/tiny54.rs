use lang_visor::LanguageDetector;

fn main() -> Result<(), String> {
    let det = LanguageDetector::new_tiny54()?;
    let texts: Vec<String> = std::env::args().skip(1).collect();
    if texts.is_empty() {
        eprintln!("usage: tiny54 <text> [text ...]");
        std::process::exit(2);
    }
    for text in texts {
        match det.detect(&text) {
            Some(d) => println!(
                "{}\t{:.2}\t{:.4}\t{}",
                d.language, d.score, d.confidence, text
            ),
            None => println!("-\t0\t0\t{}", text),
        }
    }
    Ok(())
}
