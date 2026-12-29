# lang_visor 0.0.4

[![License: MITNC-1.1](https://img.shields.io/badge/License-MITNC--1.1-red.svg)](https://github.com/the-shop/mitnc/blob/v1.1/LICENSE)

A fast, compact language detector for **76 languages**. Compressed artifacts
are bundled with the crate and loaded into memory automatically through the
default `bundled` feature.

## Quick start

```rust
use lang_visor::LanguageDetector;

fn main() -> Result<(), String> {
    let det = LanguageDetector::new()?;
    if let Some(d) = det.detect("The quick brown fox jumps over the lazy dog.") {
        println!("{} {:.3}", d.language, d.confidence);
    }
    Ok(())
}
```

`new()` embeds the compressed model, frequency table, and default
`tech_tokens.txt` into the binary. To keep artifacts external (and the binary
smaller), disable default features and use `from_bytes` or `from_dir`:

```toml
lang_visor = { version = "0.0.4", default-features = false }
```

Available methods:

- `LanguageDetector::new()` — embedded constructor; requires the `bundled`
  feature (enabled by default).
- `LanguageDetector::from_bytes(model, freq)` — load compressed or raw
  artifact bytes in memory (e.g. from `include_bytes!`).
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

<details>
<summary>All 76 supported ISO 639-1 codes</summary>

`af`, `ar`, `az`, `be`, `bg`, `bn`, `bs`, `ca`, `cs`, `cy`, `da`, `de`, `el`,
`en`, `eo`, `es`, `et`, `eu`, `fa`, `fi`, `fr`, `ga`, `gu`, `he`, `hi`, `hr`,
`hu`, `hy`, `id`, `is`, `it`, `ja`, `ka`, `kk`, `ko`, `la`, `lb`, `lg`, `lt`,
`lv`, `mi`, `mk`, `mn`, `mr`, `ms`, `nb`, `nl`, `nn`, `pa`, `pl`, `pt`, `ro`,
`ru`, `sk`, `sl`, `sn`, `so`, `sq`, `sr`, `st`, `sv`, `sw`, `ta`, `te`, `th`,
`tl`, `tn`, `tr`, `ts`, `uk`, `ur`, `vi`, `xh`, `yo`, `zh`, `zu`

</details>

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
| `artifacts/model.lvm2.zst` | 16,197,849 B (15.45 MiB) |
| `artifacts/freq_table.lvp2.zst` | 29,607,397 B (28.23 MiB) |
| **Total on disk** | **45,805,246 B (43.68 MiB)** |

- `model.lvm2.zst`: serialized `LVM2` (u8 cell counts, low/high byte planes of
  entries, ScriptModel, fast chunk feat_mode, aux parameters; CJK goes through
  LLR, AlgoModel tables are empty), compressed with `zstd --ultra -22 --long=27 -T0`.
- `freq_table.lvp2.zst`: `LVP2` (delta64 hashes in 8 byte-shuffled planes plus
  separate `k/lang/q` streams), compressed with the same zstd settings.
- Load: ~315 ms total (model ~138 ms + frequency table ~180 ms); steady memory
  ~98 MB WS / ~101 MB private, peak during load ~146 MB. This is a heap-resident detector:
  it is not a good fit for tiny CLI or WASM targets. With `bundled` enabled the
  compressed artifacts (~47 MiB) are also embedded in the consuming binary.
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
| Overall | **90.0567%** |
| Single words | 81.1129% |
| Word pairs | 91.8187% |
| Sentences | 97.0891% |
| Correct / total | 202,252 / 224,583 |
| Mean latency | 6.9 µs |
| p50 / p95 / p99 | **1.8 / 28.9 / 48.9 µs** |
| Total classify time | 1.555 s |
| Load artifacts | ~315 ms |

v0.0.2 added prefetch-based two-phase LLR lookup, thread-local scratch buffers,
ASCII feature extraction, `norm_exp == 1.0` fast path, script counts computed
during lexing, and the `detect_lang()` fast path. v0.0.3 added the bundled
`new()` constructor, `from_bytes()`, and refreshed cross-detector benchmarks.
v0.0.4 switches the model to fast chunk/char-ngram features with the fast
analyzer, token/frequency caches and a smaller artifact; accuracy improves to
90.0567% and classification is ~1.5× faster than v0.0.3.

## Comparison with other detectors

All measurements below are on the same machine and the same
`zeroshot_test.tsv` corpus (224,583 rows, 76 languages), single-threaded,
excluding artifact loading unless noted.

| Parameter | lingua-rs 1.8.0 (high-accuracy) | ELDC (a0301db) | lang_visor 0.0.4 |
|---|---:|---:|---:|
| Disk (models/executable) | ~290–300 MB | 23 MB (exe) | **43.68 MiB** |
| Working Set | 165.9 MB | **29.1 MB** | 98.3 MB |
| Private memory | **7.9 MB** | **5.0 MB** | 101.1 MB |
| Total (224,583 rows) | 115.896 s | **0.139 s** | 1.555 s |
| Mean latency | 516.1 µs | **0.62 µs*** | 6.9 µs |
| p50 | 251.0 µs | n/a* | **1.8 µs** |
| p95 | 2177.5 µs | n/a* | **28.9 µs** |
| p99 | 3053.3 µs | n/a* | **48.9 µs** |
| Throughput | ~1.9k rows/s | **~1.62M rows/s*** | ~144k rows/s |

\* ELDC is a C CLI that reads one text per line and writes one language code per
line; its total/mean/throughput are end-to-end batch numbers, so per-row
p50/p95/p99 are not reported. ELDC is the fastest detector measured here
(~11× faster than lang_visor 0.0.4 end-to-end), at the cost of narrower language
coverage and a different label space (see below).

Methodology: lang_visor numbers come from `examples/eval.rs` (TSV parsing,
`detect()` with softmax confidence, per-row timing); lingua-rs from a separate
preloaded high-accuracy all-language benchmark; ELDC from its CLI
(`eldc < input.txt > codes.txt`). The harnesses are not byte-for-byte identical.

### Accuracy on the same test set

All numbers below were evaluated on `zeroshot_test.tsv` itself (no external
accuracy reports):

| Detector | Rows | Labels | Overall | Single | Pairs | Sentences |
|---|---:|---:|---:|---:|---:|---:|
| lang_visor 0.0.4 | 224,583 | 76/76 | **90.0567%** | 81.1129% | 91.8187% | 97.0891% |
| lingua-rs 1.8.0 (high-accuracy) | 221,852 | 75/76 (`lb` unsupported) | 86.2836% | 73.7930% | 88.8919% | 95.9950% |
| lang_visor 0.0.4 on lingua's 75 | 221,852 | 75 | 90.0718% | — | — | — |
| ELDC (a0301db) | 159,781 | 54/76 overlap | 91.5722% | 82.2058% | 93.4829% | 98.9931% |
| lang_visor 0.0.4 on ELDC's 54 | 159,781 | 54 | 91.0071% | — | — | — |

ELDC supports 60 languages, of which 54 overlap with our 76; in particular
`id`, `bs`, and `nn` are absent, and Norwegian is a single `no` class. Counting
unsupported languages as wrong, ELDC scores 65.1496% on the full 224,583-row
set. Folding the three coarse groups to ELDC's label space, lang_visor is
91.35 / 93.10 / 87.93% vs ELDC 90.05 / 87.43 / 75.50% on
`{ms,id}` / `{hr,bs}` / `{nb,nn}` respectively.

lingua-rs uses less private heap: its models reside in file-backed pages of the
executable, whereas our loader keeps arrays in the heap. lingua-rs supports 75
of our 76 languages (`lb` is absent); on all 224,583 rows with unsupported
languages counted as wrong it scores 85.2344%.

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

The only direct Rust dependency is `ruzstd` (which pulls `twox-hash`
transitively), fetched from crates.io using `Cargo.lock`; no external training
tree or files are required for building or testing:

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
except the Excluded Parties described in the license text. Commercial licensing
outside MITNC-1.1 is available on request — contact the maintainer via
<https://github.com/spanasik/lang_visor/issues>. Third-party dataset terms and
attribution are preserved in [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)
and `THIRD_PARTY_LICENSES/`.

## Acknowledgments

Special deep gratitude to the DeepSeek team for the
DeepSeek-V4.1-Flash-1214 model.
