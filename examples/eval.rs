use lang_visor::{LanguageDetector, ModelVariant};
use std::io::Read;
use std::time::Instant;

fn pct(v: &[f64], p: f64) -> f64 {
    if v.is_empty() { return 0.0; }
    let i = ((v.len() as f64 - 1.0) * p).round() as usize;
    v[i.min(v.len() - 1)]
}

fn main() -> Result<(), String> {
    let path = std::env::args().nth(1).unwrap_or_else(|| {
        "data/zeroshot_test.tsv.zst".to_string()
    });
    let variant = match std::env::args().nth(2).as_deref() {
        None | Some("full76") => ModelVariant::Full76,
        Some("fast54") => ModelVariant::Fast54,
        Some("tiny54") => ModelVariant::Tiny54,
        Some(other) => return Err(format!("unknown variant {other} (use full76|fast54|tiny54)")),
    };
    let t0 = Instant::now();
    let det = LanguageDetector::from_dir_variant(env!("CARGO_MANIFEST_DIR"), variant)?;
    let load_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let supported = det.languages();
    let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
    let raw = if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) {
        let mut rd = ruzstd::decoding::StreamingDecoder::new(std::io::Cursor::new(bytes))
            .map_err(|e| format!("{path}: zstd: {e:?}"))?;
        let mut out = Vec::new();
        rd.read_to_end(&mut out).map_err(|e| format!("{path}: zstd read: {e}"))?;
        String::from_utf8(out).map_err(|e| e.to_string())?
    } else {
        String::from_utf8(bytes).map_err(|e| e.to_string())?
    };
    let mut total = 0usize;
    let mut correct = 0usize;
    let mut bucket_total = [0usize; 3];
    let mut bucket_correct = [0usize; 3];
    let mut lat = Vec::with_capacity(224583);
    let t1 = Instant::now();
    for (i, line) in raw.lines().enumerate() {
        if i == 0 || line.is_empty() { continue; }
        let mut it = line.splitn(4, '\t');
        let lang = it.next().unwrap();
        let bucket = it.next().unwrap();
        let text = it.next().unwrap();
        if !supported.contains(&lang) { continue; }
        let bi = match bucket { "single-words" => 0, "word-pairs" => 1, "sentences" => 2, _ => 3 };
        let t = Instant::now();
        let out = det.detect(text);
        lat.push(t.elapsed().as_secs_f64() * 1e6);
        total += 1;
        if bi < 3 { bucket_total[bi] += 1; }
        if let Some(d) = out {
            if d.language == lang {
                correct += 1;
                if bi < 3 { bucket_correct[bi] += 1; }
            }
        }
    }
    let total_s = t1.elapsed().as_secs_f64();
    lat.sort_by(|a, b| a.total_cmp(b));
    let mean_us = total_s * 1e6 / total as f64;
    println!("load_ms={:.1} total={} correct={} accuracy={:.4}% mean={:.1}us p50={:.1}us p95={:.1}us p99={:.1}us total_s={:.3}",
        load_ms, total, correct, 100.0 * correct as f64 / total as f64,
        mean_us, pct(&lat, 0.50), pct(&lat, 0.95), pct(&lat, 0.99), total_s);
    println!("single={:.4}% pairs={:.4}% sentences={:.4}%",
        100.0 * bucket_correct[0] as f64 / bucket_total[0] as f64,
        100.0 * bucket_correct[1] as f64 / bucket_total[1] as f64,
        100.0 * bucket_correct[2] as f64 / bucket_total[2] as f64);
    Ok(())
}
