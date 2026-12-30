# lang_visor 0.0.8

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
lang_visor = { version = "0.0.8", default-features = false }
```

Available methods:

- `LanguageDetector::new()` — embedded Full76 constructor; requires the
  `bundled` feature (enabled by default).
- `LanguageDetector::new_variant(ModelVariant::Fast54 | ModelVariant::Tiny54)` —
  embedded 54-language variants (also `ModelVariant::Full76`; requires `bundled`).
- `LanguageDetector::new_tiny54()` — embedded Tiny54 convenience constructor;
  `from_dir_tiny54(dir)` / `from_tiny_path(path)` load Tiny54 from files.
- `LanguageDetector::from_bytes(model, freq)` — load compressed or raw
  artifact bytes in memory (e.g. from `include_bytes!`) for the full model.
- `LanguageDetector::from_bytes_with_languages(model, freq, languages)` — same
  for a model whose label order is a subset/reordering of the 76-language
  frequency table (frequency table is remapped automatically).
- `LanguageDetector::from_dir(path)` — loads `artifacts/model.lvm2.zst`,
  `artifacts/freq_table.lvp2.zst`, and (if present) `data/tech_tokens.txt`.
- `LanguageDetector::from_dir_variant(path, variant)` /
  `from_paths_variant(model, freq, variant)` — explicit variant loading. For
  `Tiny54`, only the model path is used (there is no shared frequency table).
- `LanguageDetector::from_tiny_bytes(model)` — load Tiny54 `TRZ1` bytes in memory.
- `LanguageDetector::from_paths(model, freq)` — explicit artifact paths.
- `detect(&self, text) -> Option<Detection>` — best language, score, and
  softmax confidence; returns `None` for empty/tech-only input.
- `detect_lang(&self, text) -> Option<&'static str>` — fast argmax-only path
  without softmax confidence; returns `None` for empty/tech-only input.
- `detect_all(&self, text) -> Vec<Detection>` — all 76 languages sorted by score.
- `scores(&self, text) -> Vec<(&'static str, f32)>` — raw logits per language.
- `with_betas(single, pairs, sentences)` — override frequency-reranker weights for Full76/Fast54 (for fast chunk models the sentence weight defaults to `0.0`, which disables sentence-level frequency lookups; pass a non-zero value to re-enable them). No effect on Tiny54.
- `languages(&self) -> &'static [&'static str]` — languages supported by the
  loaded detector (`LANGUAGES` or `LANGUAGES_FAST`).

`LANGUAGES` is a public array of the 76 ISO codes in model order;
`LANGUAGES_FAST` is the 54-language subset in fast model order.

## Model variants

`ModelVariant::Full76` (default) supports all 76 languages. `ModelVariant::Fast54`
is a smaller ELDC-overlap model covering 54 languages that are present in both
our data and ELDC's label set (the six ELDC-only languages `am, kn, ku, lo, ml,
or` are absent from our data; unsupported in Fast54/Tiny54: `af, bs, cy, eo, ga, id,
kk, la, lb, lg, mi, mk, mn, nn, sn, so, st, sw, tn, ts, xh, zu`).
`ModelVariant::Tiny54` covers the same 54 languages with an ultra-compact
presence-voting byte n-gram + word-frequency model (0.94 MiB standalone, no
shared frequency table).

```rust
use lang_visor::{LanguageDetector, ModelVariant};

let fast = LanguageDetector::new_variant(ModelVariant::Fast54)?;
let fast_lang = fast.detect_lang("Bonjour le monde");

let tiny = LanguageDetector::new_variant(ModelVariant::Tiny54)?;
let tiny_lang = tiny.detect_lang("Bonjour le monde");

// Or the dedicated convenience path (uses the embedded TRZ1 artifact):
let tiny = LanguageDetector::new_tiny54()?;
```

Native Rust example: `cargo run --release --example tiny54 -- "Привет мир"`.

The Fast54 model shares `artifacts/freq_table.lvp2.zst`; the frequency table's
language indices are remapped to the 54-language order at load time. It is
faster per call and much smaller than Full76, at the cost of the 22 languages
above. Tiny54 is a separate rule-table backend: it loads only its own 985,896 B
artifact (~58–60 ms) and keeps ~16 MB working set, trading ~6.1 percentage
points of accuracy on the 54-language test subset for ~33× less disk and
~3× less memory than Fast54.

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
(224,583 rows, 76 languages; 4.1 MB compressed) and uses Full76. An alternative
path and variant can be passed as arguments, e.g.
`cargo run --release --example eval -- data/zeroshot_test.tsv.zst tiny54`
(variants: `full76`, `fast54`, `tiny54`; non-full variants evaluate on their
54-language subset). `examples/mem.rs` accepts the same variant name and sleeps
for 15 seconds for memory measurement.

## Browser / WebAssembly (Tiny54)

A standalone Tiny54 WASM build is available from the `wasm` crate
(`wasm/Cargo.toml`): the 985,896 B Tiny54 artifact is embedded into the binary,
so the generated `lang_visor_tiny54_bg.wasm` is ~1.2 MiB and needs no separate
model file. The GitHub Actions workflow `.github/workflows/wasm.yml` builds it
on `v*` tags and attaches the assets to the GitHub Release, plus uploads them as
a workflow artifact. Release assets:

- `lang_visor_tiny54_bg.wasm` — WebAssembly module with embedded model;
- `lang_visor_tiny54.js` — ES-module loader (`wasm-bindgen --target web`);
- `lang_visor_tiny54.d.ts` — TypeScript definitions;
- `lang_visor_tiny54_wasm.zip` — the above plus a ready `index.html` demo.

Usage in a browser (serve the unzipped files over HTTP):

```html
<script type="module">
  import init, { LangVisor } from "./lang_visor_tiny54.js";
  await init();
  const det = new LangVisor();
  console.log(det.detect("Съешь же ещё этих мягких французских булок."));
  console.log(det.detect_lang("Bonjour le monde")); // "fr"
</script>
```

Local build instructions are in [`wasm/README.md`](wasm/README.md).

## Artifacts and size

| File | Size |
|---|---:|
| `artifacts/model.lvm2.zst` (Full76) | 16,197,849 B (15.45 MiB) |
| `artifacts/variants/fast54/model.lvm2.zst` (Fast54) | 2,755,923 B (2.63 MiB) |
| `artifacts/variants/tiny54/model.trz1` (Tiny54, standalone) | 985,896 B (0.94 MiB; 0.986 MB) |
| `artifacts/freq_table.lvp2.zst` (shared Full76/Fast54) | 29,607,397 B (28.23 MiB) |
| **Full76 + freq** | **45,805,246 B (43.68 MiB)** |
| **Fast54 + freq** | **32,363,320 B (30.86 MiB)** |
| **Tiny54 (no shared freq)** | **985,896 B (0.94 MiB)** |
| **All models + shared freq** | **49,547,065 B (47.25 MiB)** |

- `model.lvm2.zst`: serialized `LVM2` (u8 cell counts, low/high byte planes of
  entries, ScriptModel, fast chunk feat_mode, aux parameters; CJK goes through
  LLR, AlgoModel tables are empty), compressed with `zstd --ultra -22 --long=27 -T0`.
- `freq_table.lvp2.zst`: `LVP2` (delta64 hashes in 8 byte-shuffled planes plus
  separate `k/lang/q` streams), compressed with the same zstd settings.
- `variants/tiny54/model.trz1`: `TRZ1` container with five independent xz streams
  (delta-varint base/freq keys, run lengths, byte weights, u16 top-3 freq slots);
  payload is 985,856 B plus a 40-byte header. It contains 369,209 base rules
  (max-n=4, quantized weights) and 155,000 frequency keys with top-3 language
  votes. Runtime expands the rule tables and builds two 20-bit prefix indexes
  (~8.39 MiB); no shared frequency table is loaded.
- Load: ~340–360 ms total (Full76; Fast54 ~280–300 ms; Tiny54 ~58–60 ms); steady
  memory ~90.5 MB WS / ~95.2 MB private for Full76 (Fast54 ~53.1 / 55.3 MB;
  Tiny54 ~16.3 / 13.6 MB), peak during load ~155 MB (Fast54 ~163 MB;
  Tiny54 ~19.9 MB WS / 18.1 MB private). The Full76/Fast54 paths are
  heap-resident detectors and are not a good fit for tiny CLI/WASM targets;
  with `bundled` enabled the compressed artifacts are embedded in the
  consuming binary (~44 MiB for Full76, ~31 MiB for Fast54, ~0.94 MiB more
  for Tiny54).
- `model.meta.json`, `variants/fast54/model.meta.json`,
  `variants/tiny54/model.meta.json`, and `freq_table.meta.json` contain format,
  configuration, size, and measured accuracy/latency metadata.

## Test results

`cargo test --release`:

```text
test detects_representative_languages ... ok
test bundled_constructor_works ... ok
test fast54_variant_works ... ok
test tiny54_variant_works ... ok
test result: ok. 4 passed; 0 failed
```

Full zero-shot benchmark (`examples/eval.rs`, 224,583 rows, all 76 languages):

| Metric | Value |
|---|---:|
| Overall | **90.0273%** |
| Single words | 81.1143% |
| Word pairs | 91.7961% |
| Sentences | 97.0226% |
| Correct / total | 202,186 / 224,583 |
| Mean latency | 4.3 µs |
| p50 / p95 / p99 | **1.2 / 17.7 / 27.2 µs** |
| Total classify time | 0.962 s |
| Load artifacts | ~340–360 ms |

v0.0.2 added prefetch-based two-phase LLR lookup, thread-local scratch buffers,
ASCII feature extraction, `norm_exp == 1.0` fast path, script counts computed
during lexing, and the `detect_lang()` fast path. v0.0.3 added the bundled
`new()` constructor, `from_bytes()`, and refreshed cross-detector benchmarks.
v0.0.4 switches the model to fast chunk/char-ngram features with the fast
analyzer, token/frequency caches and a smaller artifact; accuracy improves to
90.0567% and classification is ~1.5× faster than v0.0.3.
v0.0.5 adds the bundled `Fast54` variant (54 ELDC-overlap languages, 2.63 MiB
model, 93.1876% on its 54-language subset, ~4.1 µs mean).
v0.0.6 speeds up the fast path substantially: one-pass ASCII/Unicode analyzer
with a packed BMP character table, precomputed token `all_letters` + 1024-bit
tech-token filter, stack accumulation on LLR misses and a compact frequency
table with inline single-entry rows. The sentence-level frequency reranker is
disabled by default (configurable via `with_betas`), cutting model latency to
~5.1 µs (Full76) / ~1.9 µs (Fast54); accuracy is 90.0273% (Full76) and
93.1469% (Fast54).
v0.0.7 adds portable dense-cell LLR blocks (fixed-length scalar update loop,
auto-vectorized on x86_64 and Apple Silicon/NEON) and clamps softmax
exponentials in `detect()` / `detect_all()`; this reduces Fast54 to ~1.5 µs
mean / 0.245 s total and Full76 to ~4.3 µs / 0.962 s with no accuracy change.
v0.0.8 adds the standalone `Tiny54` variant: a 985,896 B model (0.94 MiB)
with presence-voting byte n-gram rules plus compact word-frequency votes,
87.0191% on the 54-language subset, ~5.5 µs mean and ~16.3 MB WS. It adds the
pure-Rust `lzma-rs` dependency for Tiny54's xz streams; Full76/Fast54 artifacts
and behavior are unchanged.

### Fast54 variant

On the 54-language ELDC-overlap subset of the same test set (159,781 rows):

| Metric | Fast54 |
|---|---:|
| Overall | **93.1469%** |
| Single words | 85.2774% |
| Word pairs | 94.9117% |
| Sentences | 99.2208% |
| Mean latency | 1.5 µs |
| p50 / p95 / p99 | **0.7 / 5.0 / 7.5 µs** |
| Total classify time | 0.245 s |
| Load artifacts | ~280–300 ms (includes freq remap) |

On the same 54-language subset, the full 76-language model scores 90.9676% and
ELDC scores 91.5722%. Fast54 is also ~2.8× faster per call than Full76 (1.5 vs
4.3 µs mean) and its model file is 2.63 MiB vs 15.45 MiB (shared frequency
table stays 28.23 MiB).

### Tiny54 variant

On the same 54-language ELDC-overlap subset (159,781 rows):

| Metric | Tiny54 |
|---|---:|
| Overall | **87.0191%** |
| Single words | 74.2825% |
| Word pairs | 88.8908% |
| Sentences | 97.8432% |
| Mean latency | 5.5 µs |
| p50 / p95 / p99 | **2.2 / 19.1 / 25.1 µs** |
| Total classify time | 0.886 s |
| Load artifacts | ~58–60 ms |
| Model artifact | 985,896 B (0.94 MiB) |
| Steady WS / private | 16.3 / 13.6 MB |
| Peak WS / private | 19.9 / 18.1 MB |

Tiny54 is ~32.8× smaller on disk than Fast54 (model + shared freq) and uses
~3.3× less working set, at the cost of 6.13 percentage points of accuracy
(87.0191% vs 93.1469%) and ~3.7× higher mean latency (5.5 vs 1.5 µs). It does
not use the shared 28.23 MiB frequency table.

## Comparison with other detectors

All measurements below are on the same machine and the same
`zeroshot_test.tsv` corpus (224,583 rows, 76 languages), single-threaded,
excluding artifact loading unless noted.

| Parameter | lingua-rs 1.8.0 | ELDC (a0301db) | LangIdentify lite | LangIdentify full | CLD3 (b48dc46) | lang_visor 0.0.7 Full76 | lang_visor 0.0.7 Fast54† | lang_visor 0.0.8 Tiny54† |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Disk (model + shared freq) | ~290–300 MB | 23 MB (exe) | 25 MB (exe) | 97 MB (exe) | **0.6 MB (exe)** | 43.68 MiB | 30.86 MiB | 0.94 MiB (standalone)† |
| Working Set | 165.9 MB | 29.1 MB | 206.4 MB | 1880.2 MB | **8.6 MB** | 90.5 MB | 53.1 MB | 16.3 MB† |
| Private memory | 7.9 MB | 5.0 MB | 183.6 MB | 1842.1 MB | **4.4 MB** | 95.2 MB | 55.3 MB | 13.6 MB† |
| Total classify | 115.896 s | **0.139 s** | 1.07–1.12 s | 1.35–1.38 s | 7.150 s | 0.962 s | 0.245 s† | 0.886 s† |
| Mean latency | 516.1 µs | **0.62 µs*** | 4.8–5.0 µs | 6.0–6.2 µs | 31.84 µs | 4.3 µs | **1.5 µs†** | 5.5 µs† |
| p50 | 251.0 µs | n/a* | 1.9–2.0 µs | 2.3 µs | 19.1 µs | 1.2 µs | **0.7 µs†** | 2.2 µs† |
| p95 | 2177.5 µs | n/a* | 19.2–20.2 µs | 25.0–25.6 µs | 82.7 µs | 17.7 µs | **5.0 µs†** | 19.1 µs† |
| p99 | 3053.3 µs | n/a* | 28.3–29.6 µs | 37.2–38.3 µs | 107.3 µs | 27.2 µs | **7.5 µs†** | 25.1 µs† |
| Throughput | ~1.9k rows/s | **~1.62M rows/s*** | ~200–210k rows/s | ~163–166k rows/s | ~31k rows/s | ~233k rows/s | ~652k rows/s† | ~180k rows/s† |

\* ELDC is a C CLI that reads one text per line and writes one language code per
line; its total/mean/throughput are end-to-end batch numbers, so per-row
p50/p95/p99 are not reported. ELDC speed in the table is on the full 224,583-row
corpus; on the same 54-language subset used for Fast54 (159,781 rows) its CLI
measured a median of **0.103 s** (~0.65 µs/row, ~1.55M rows/s) across three
runs (accuracy 91.5722% there). ELDC is the fastest detector measured here, at
the cost of narrower language coverage and a different label space (see below).
On the full corpus ELDC is ~7× faster than Full76 v0.0.7; on the 54-language
subset its CLI (0.103 s) is ~2.4× faster than Fast54 v0.0.7 (0.245 s) and
~8.6× faster than Tiny54 v0.0.8 (0.886 s).

Methodology: lang_visor numbers come from `examples/eval.rs` (TSV parsing,
`detect()` with softmax confidence, per-row timing); when confidence is not
needed, `detect_lang()` skips the softmax computation and is the faster
choice. lingua-rs numbers come from a separate
preloaded high-accuracy all-language benchmark; ELDC from its CLI
(`eldc < input.txt > codes.txt`); LangIdentify (Rust crate 0.1.0, commit
`f3d9925`, Apache-2.0) from a local standalone harness using its embedded
model data (lite and full features); CLD3 (`b48dc46`, Apache-2.0) from a local
MSVC/CMake build (`COMPILER_MSVC`/`PROTOBUF_USE_DLLS`, protobuf 5.29 + abseil).
The harnesses are not byte-for-byte identical.

† Fast54/Tiny54 rows are measured on their **54-language subset** (159,781 rows),
not the full 76-language test; Full76 numbers are on all 224,583 rows. Fast54's
disk size includes the shared 28.23 MiB frequency table (model itself is
2.63 MiB); its load time is ~280–300 ms including the frequency-table remap.
Peak WS during Fast54 load was ~163 MB (vs ~155 MB for Full76): the compact
frequency table is built while the legacy remap arrays are still alive.
Building/remapping the compact table in place in a future version could bring
the Fast54 load peak well below 100 MB. Tiny54 is standalone (no shared freq
table): 0.94 MiB disk, ~58–60 ms load, peak WS/private ~19.9/18.1 MB.

### Accuracy on the same test set

All numbers below were evaluated on `zeroshot_test.tsv` itself (no external
accuracy reports):

| Detector | Rows | Labels | Overall | Single | Pairs | Sentences |
|---|---:|---:|---:|---:|---:|---:|
| lang_visor 0.0.7 Full76 | 224,583 | 76/76 | **90.0273%** | 81.1143% | 91.7961% | 97.0226% |
| lingua-rs 1.8.0 (high-accuracy) | 221,852 | 75/76 (`lb` unsupported) | 86.2836% | 73.7930% | 88.8919% | 95.9950% |
| lang_visor 0.0.7 Full76 on lingua's 75 | 221,852 | 75 | 90.0420% | — | — | — |
| LangIdentify lite (73-lang overlap) | 215,583 | 73/76 (`bs,kk,mr` unsupported) | 87.4206% | 75.4616% | 89.4429% | 97.1511% |
| LangIdentify full (73-lang overlap) | 215,583 | 73/76 (`bs,kk,mr` unsupported) | 90.1384% | 80.7893% | 92.1422% | 97.3202% |
| lang_visor 0.0.7 Full76 on LangIdentify's 73 | 215,583 | 73 | 90.4287% | — | — | — |
| ELDC (a0301db) | 159,781 | 54/76 overlap | 91.5722% | 82.2058% | 93.4829% | 98.9931% |
| lang_visor 0.0.7 Full76 on ELDC's 54 | 159,781 | 54 | 90.9676% | — | — | — |
| **lang_visor 0.0.7 Fast54 on ELDC's 54** | 159,781 | 54 | **93.1469%** | 85.2774% | 94.9117% | 99.2208% |
| lang_visor 0.0.8 Tiny54 on ELDC's 54 | 159,781 | 54 | 87.0191% | 74.2825% | 88.8908% | 97.8432% |
| lang_visor 0.0.7 Fast54 on LangIdentify's 53 | 156,781 | 53 | 93.1063% | — | — | — |
| CLD3 (70-lang overlap) | 206,583 | 70/76 (`az,be,lg,nn,tn,ts` unsupported) | 68.7869% | 47.1199% | 65.7760% | 93.1103% |
| lang_visor 0.0.7 Full76 on CLD3's 70 | 206,583 | 70 | 89.9609% | — | — | — |
| CLD3 (52-lang overlap with Fast54) | 153,781 | 52 | 71.1297% | 51.1326% | 68.7927% | 93.4466% |
| lang_visor 0.0.7 Fast54 on CLD3's 52 | 153,781 | 52 | 93.0707% | — | — | — |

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

LangIdentify (Rust crate 0.1.0, commit `f3d9925`) supports 84 languages but
lacks our `bs`, `kk`, and `mr` (73-language overlap, 215,583 rows); `nb` was
mapped to its `no`, and both `zh-hans` and `zh-hant` were accepted for our
`zh`. On all 224,583 rows with unsupported languages counted as wrong, its
lite and full models score 83.9173% and 86.5261%. The full model reaches
90.1384% on the 73-language overlap, close to our Full76 (90.4287%), but uses
~1.9 GB RAM, loads in ~7.2 s, and ships as a 97 MB executable (lite: 25 MB
executable, 206 MB WS, 1.45–1.49 s load, 87.4206% overlap accuracy). All
numbers are single-threaded on the same machine/corpus.

CLD3 (commit `b48dc46`) is a tiny neural n-gram classifier: ~0.6 MB executable,
8.6 MB WS, 4.4 MB private, ~0.06 ms load. It supports 70 of our 76 languages
(`az,be,lg,nn,tn,ts` unsupported); `iw`→`he`, `fil`→`tl`, `no`→`nb`, and
`*-Latn` mapped to the base code. On all 224,583 rows with unsupported
languages counted wrong it scores 65.4831%. On the 70-language overlap:
68.7869% overall (single 47.1199 / pairs 65.7760 / sentences 93.1103),
30.96 µs mean, p50/p95/p99 18.4/81.5/114.7 µs, total 6.396 s; our Full76
scores 89.9609% on the same 70 languages (4.4 µs mean, p50/p95/p99
1.2/18.1/28.3 µs, total 0.914 s).

### Per-language accuracy (European languages)

Per-language accuracy on the same `zeroshot_test.tsv` corpus with default
settings (`detect_lang()` argmax accuracy). The 32 languages supported by all
variants are evaluated on identical rows; the eight Full76-only languages
(`bs, cy, eo, ga, la, lb, mk, nn`) are marked `—` for Fast54/Tiny54.

| Language | Test rows | Full76 | Fast54 | Tiny54 |
|---|---:|---:|---:|---:|
| Albanian (`sq`) | 3000 | 91.8333% | 92.0333% | 85.6333% |
| Basque (`eu`) | 3000 | 90.0000% | 90.8000% | 88.4333% |
| Belarusian (`be`) | 3000 | 97.7667% | 97.6667% | 96.6333% |
| Bosnian (`bs`) | 3000 | 50.0667% | — | — |
| Bulgarian (`bg`) | 3000 | 91.1667% | 95.3333% | 92.6333% |
| Catalan (`ca`) | 2993 | 83.4948% | 84.0294% | 74.2065% |
| Croatian (`hr`) | 3000 | 60.9333% | 91.9333% | 84.2333% |
| Czech (`cs`) | 3000 | 82.3667% | 81.6333% | 73.9333% |
| Danish (`da`) | 3000 | 82.4000% | 83.9333% | 78.2333% |
| Dutch (`nl`) | 3000 | 83.8000% | 87.8667% | 77.8667% |
| English (`en`) | 3000 | 90.1333% | 92.5667% | 91.4333% |
| Esperanto (`eo`) | 3000 | 93.7667% | — | — |
| Estonian (`et`) | 3000 | 96.0667% | 96.1333% | 89.9667% |
| Finnish (`fi`) | 3000 | 97.9000% | 97.7000% | 95.5333% |
| French (`fr`) | 3000 | 92.5333% | 93.5667% | 83.5667% |
| German (`de`) | 3000 | 91.0000% | 92.5667% | 86.2333% |
| Greek (`el`) | 3000 | 100.0000% | 100.0000% | 100.0000% |
| Hungarian (`hu`) | 3000 | 96.8333% | 96.9000% | 93.0667% |
| Icelandic (`is`) | 3000 | 96.5000% | 96.8667% | 93.4667% |
| Irish (`ga`) | 3000 | 94.4000% | — | — |
| Italian (`it`) | 3000 | 93.6667% | 94.8667% | 87.2000% |
| Latin (`la`) | 2840 | 91.9366% | — | — |
| Latvian (`lv`) | 2998 | 96.6311% | 97.0647% | 93.1621% |
| Lithuanian (`lt`) | 3000 | 97.4000% | 97.5333% | 92.0333% |
| Luxembourgish (`lb`) | 2731 | 88.8319% | — | — |
| Macedonian (`mk`) | 3000 | 86.6000% | — | — |
| Norwegian Bokmål (`nb`) | 3000 | 69.7000% | 82.0000% | 71.0333% |
| Norwegian Nynorsk (`nn`) | 3000 | 79.0333% | — | — |
| Polish (`pl`) | 3000 | 96.9333% | 97.2000% | 92.4667% |
| Portuguese (`pt`) | 3000 | 85.9667% | 86.0667% | 77.4667% |
| Romanian (`ro`) | 3000 | 92.6000% | 92.8667% | 82.3667% |
| Russian (`ru`) | 3000 | 92.2667% | 92.2000% | 86.1667% |
| Serbian (`sr`) | 3000 | 90.7000% | 94.1333% | 71.1000% |
| Slovak (`sk`) | 3000 | 89.1000% | 89.1667% | 74.3667% |
| Slovenian (`sl`) | 3000 | 88.0333% | 89.5667% | 74.0667% |
| Spanish (`es`) | 3000 | 79.0667% | 79.6667% | 72.3333% |
| Swedish (`sv`) | 3000 | 89.4667% | 89.9000% | 77.8667% |
| Turkish (`tr`) | 3000 | 94.7000% | 93.7000% | 79.4000% |
| Ukrainian (`uk`) | 3000 | 94.2667% | 94.5000% | 75.0333% |
| Welsh (`cy`) | 2752 | 90.0799% | — | — |

Weighted accuracy: on the 32 shared European languages Full76 / Fast54 / Tiny54
score **89.8511% / 91.9367% / 84.0985%** (95,991 rows). Across all 40 European
languages (including Full76-only), Full76 scores **88.7415%** (119,314 rows).
On the full 76-language test set Full76 scores **90.0273%** (224,583 rows).
Cross-variant weighted totals on the 54-language subset are in the table above
(Full76 90.9676%, Fast54 93.1469%, Tiny54 87.0191%; 159,781 rows).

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

- `artifacts/*.zst`, `artifacts/variants/tiny54/model.trz1` — prebuilt models and frequency table;
- `artifacts/*.meta.json`, `artifacts/variants/*/model.meta.json` — format, config, and measurement metadata;
- `data/zeroshot_test.tsv.zst`, `data/tech_tokens.txt` — evaluation set and config;
- `THIRD_PARTY_NOTICES.md`, `THIRD_PARTY_LICENSES/` — attribution and data licenses.

Direct Rust dependencies are `ruzstd` (Full76/Fast54 artifacts; pulls
`twox-hash` transitively) and `lzma-rs` (pure-Rust xz decoder for Tiny54; pulls
`byteorder` and `crc` transitively), fetched from crates.io using `Cargo.lock`;
no external training tree or files are required for building or testing:

```bash
cargo build --release
cargo test --release
cargo run --release --example eval
cargo run --release --example eval -- data/zeroshot_test.tsv.zst tiny54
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
