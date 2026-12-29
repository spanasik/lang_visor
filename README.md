# lang_visor 0.0.2

[![License: MITNC-1.1](https://img.shields.io/badge/License-MITNC--1.1-red.svg)](https://github.com/the-shop/mitnc/blob/v1.1/LICENSE)

A fast, compact language detector for **76 languages**. Artifacts are bundled
with the crate and loaded into memory automatically.

## Quick start

```rust
use lang_visor::LanguageDetector;

fn main() -> Result<(), String> {
    let det = LanguageDetector::from_dir(env!("CARGO_MANIFEST_DIR"))?;
    if let Some(d) = det.detect("The quick brown fox jumps over the lazy dog.") {
        println!("{} {:.3}", d.language, d.confidence);
    }
    Ok(())
}
```

Available methods:

- `LanguageDetector::from_dir(path)` — loads `artifacts/model.lvm2.zst`,
  `artifacts/freq_table.lvp2.zst`, and (if present) `data/tech_tokens.txt`.
- `LanguageDetector::from_paths(model, freq)` — explicit artifact paths.
- `detect(&self, text) -> Option<Detection>` — best language, score, and
  softmax confidence; returns `None` for empty/tech-only input.
- `detect_lang(&self, text) -> Option<&'static str>` — fast argmax-only path
  without softmax confidence; returns `None` for empty/tech-only input.
- `detect_all(&self, text) -> Vec<Detection>` — all 76 languages sorted by score.
- `scores(&self, text) -> Vec<(&'static str, f32)>` — raw logits per language.
- `with_betas(single, pairs, sentences)` — override frequency-reranker weights
  (defaults: `12.0 / 6.0 / 0.25`).

`LANGUAGES` is a public array of the 76 ISO codes in model order.

## Build and tests

```bash
cargo build --release
cargo test --release
cargo run --release --example eval
cargo run --release --example mem
```

`examples/eval.rs` reads the bundled `data/zeroshot_test.tsv.zst` by default
(224,583 rows, 76 languages; 4.1 MB compressed). An alternative path can be passed
as an argument. `examples/mem.rs` loads the artifacts and sleeps for 15 seconds
for memory measurement.

## Artifacts and size

| File | Size |
|---|---:|
| `artifacts/model.lvm2.zst` | 19,862,646 B (18.9 MiB) |
| `artifacts/freq_table.lvp2.zst` | 29,607,397 B (28.2 MiB) |
| **Total on disk** | **49,470,043 B (47.18 MiB)** |

- `model.lvm2.zst`: serialized `LVM2` (u8 cell counts, low/high byte planes of
  entries, ScriptModel, CJK AlgoModel, aux parameters), compressed with
  `zstd --ultra -22 --long=27 -T0`.
- `freq_table.lvp2.zst`: `LVP2` (delta64 hashes in 8 byte-shuffled planes plus
  separate `k/lang/q` streams), compressed with the same zstd settings.
- Load: ~350 ms total (model + frequency table); steady memory ~110 MB WS /
  ~108 MB private, peak during load ~160 MB.
- `model.meta.json` and `freq_table.meta.json` contain format and size metadata.

## Test results

`cargo test --release`:

```text
test detects_representative_languages ... ok
test result: ok. 1 passed; 0 failed
```

Full zero-shot benchmark (`examples/eval.rs`, 224,583 rows, all 76 languages):

| Metric | Value |
|---|---:|
| Overall | **90.0384%** |
| Single words | 81.1102% |
| Word pairs | 91.7869% |
| Sentences | 97.0692% |
| Correct / total | 202,211 / 224,583 |
| Mean latency | 10.6 µs |
| p50 / p95 / p99 | **3.8 / 39.6 / 54.7 µs** |
| Total classify time | 2.374 s |
| Load artifacts | ~350 ms |

v0.0.2 adds prefetch-based two-phase LLR lookup, thread-local scratch buffers,
ASCII feature extraction, `norm_exp == 1.0` fast path, script counts computed
during lexing, and the `detect_lang()` fast path. Accuracy and artifact sizes
are unchanged.

## Comparison with lingua-rs

Measurements for lingua-rs 1.8.0 (high-accuracy, all languages, single-thread)
on the same `zeroshot_test.tsv`:

| Parameter | lingua-rs | lang_visor 0.0.2 |
|---|---:|---:|
| Disk (models/artifacts) | ~290–300 MB | **47.18 MiB** (~6× smaller) |
| Working Set | 165.9 MB | **110.6 MB** |
| Private memory | **7.9 MB** | 108.2 MB |
| p50 | 251.0 µs | **3.8 µs** (~66× faster) |
| p95 | 2177.5 µs | **39.6 µs** (~55× faster) |
| p99 | 3053.3 µs | **54.7 µs** (~56× faster) |
| Mean | 516.1 µs | **10.6 µs** (~49× faster) |
| Total (224,583 rows) | 115.896 s | **2.374 s** (~49× faster) |
| Accuracy (overall) | 86.42%* | **90.0384%** |
| Single / pairs / sentences | 74.26 / 88.95 / 96.04%* | **81.11 / 91.79 / 97.07%** |

\* lingua-rs accuracy is a macro-average from its own accuracy reports
(75 languages; `lingua_*.csv` files), not a re-evaluation on our 76-language
benchmark. Speed/memory/size were measured on the same corpus. lingua-rs uses
less private heap: its models reside in file-backed pages of the executable,
whereas our loader keeps arrays in the heap.

## Data and licenses

Both testing and training use external corpora; `data/lingua_all` (raw testdata
from `pemistahl/lingua-rs`) was used only as a sealed benchmark and was not part
of the training data. Full attribution and license texts are in
`THIRD_PARTY_NOTICES.md` and `THIRD_PARTY_LICENSES/`.

- `pemistahl/lingua-rs` raw testdata — Apache-2.0 (benchmark/test only)
- `cis-lmu/glotlid-wordlists` — Apache-2.0 (wordlists)
- `Helsinki-NLP/tatoeba` / OPUS Tatoeba — CC-BY-2.0 (sentence pairs)
- `yash-ingle/ILID` — MIT (Indian language identification)
- `mlexplorer008/south_african_language_identification` — MIT (SA languages)
- `HuggingFaceFW/fineweb-2` — ODC-BY 1.0 (bounded samples)
- `cluesurf/leipzig-frequency` (Leipzig Corpora Collection) — CC-BY-4.0
  (frequency word lists)

The test set `data/zeroshot_test.tsv.zst` is derived from raw testdata from
`pemistahl/lingua-rs` (Apache-2.0), is used for evaluation only, and was not
included in training. The model was trained on external train v9 (2,032,204
rows) plus the ext5 easy10 frequency table; no lingua-rs weights or code were
used.

## Self-contained repository

All artifacts, test data, and configuration are included:

- `artifacts/*.zst` — prebuilt model and frequency table;
- `artifacts/*.meta.json` — format metadata;
- `data/zeroshot_test.tsv.zst`, `data/tech_tokens.txt` — evaluation set and config;
- `THIRD_PARTY_NOTICES.md`, `THIRD_PARTY_LICENSES/` — attribution and data licenses.

Rust dependencies (`ruzstd`, `twox-hash`) are fetched from crates.io using
`Cargo.lock`; the original `spikes/lang_visor` tree and external files are not
required for building or testing:

```bash
cargo build --release
cargo test --release
cargo run --release --example eval
```

## License

Source code, documentation, and derived artifacts (`artifacts/*`) are distributed
under the **MIT + No Capture License (MITNC-1.1)** —
`SPDX-License-Identifier: LicenseRef-MITNC-1.1`.
Full text: [`LICENSE`](LICENSE). This is a source-available license (not OSI Open
Source); commercial use, forks, and redistribution are permitted for everyone
except the Excluded Parties described in the license text. Third-party dataset
terms and attribution are preserved in
[`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) and `THIRD_PARTY_LICENSES/`.

## Acknowledgments

Special deep gratitude to the DeepSeek team for the
DeepSeek-V4.1-Flash-1214 model.
