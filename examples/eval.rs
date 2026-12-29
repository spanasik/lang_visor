use lang_visor::LanguageDetector;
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
    let t0 = Instant::now();
    let det = LanguageDetector::from_dir(env!("CARGO_MANIFEST_DIR"))?;
    let load_ms = t0.elapsed().as_secs_f64() * 1000.0;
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
    let mut lat = Vec::with_capacity(224583);
    let t1 = Instant::now();
    for (i, line) in raw.lines().enumerate() {
        if i == 0 || line.is_empty() { continue; }
        let mut it = line.splitn(4, '\t');
        let lang = it.next().unwrap();
        let _bucket = it.next().unwrap();
        let text = it.next().unwrap();
        let t = Instant::now();
        let out = det.detect(text);
        lat.push(t.elapsed().as_secs_f64() * 1e6);
        total += 1;
        if let Some(d) = out { if d.language == lang { correct += 1; } }
    }
    let total_s = t1.elapsed().as_secs_f64();
    lat.sort_by(|a, b| a.total_cmp(b));
    let mean_us = total_s * 1e6 / total as f64;
    println!("load_ms={:.1} total={} correct={} accuracy={:.4}% mean={:.1}us p50={:.1}us p95={:.1}us p99={:.1}us total_s={:.3}",
        load_ms, total, correct, 100.0 * correct as f64 / total as f64,
        mean_us, pct(&lat, 0.50), pct(&lat, 0.95), pct(&lat, 0.99), total_s);
    Ok(())
}
