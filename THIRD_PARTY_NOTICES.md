# THIRD_PARTY_NOTICES

This file records third-party data, licenses, attribution, and modifications used
by the `lang_visor` language detector (training corpus, derived statistics, and
exported model artifacts). It must be preserved with any redistribution of the
library, dataset derivatives, or trained model weights.

- Project: `lang_visor` (76-language detector)
- Notices updated: 2026-12-28
- Machine-readable manifest: [`training/data_manifest.json`](training/data_manifest.json)
- Scope of this file: data used for training/evaluation in this repository.
  Python training dependencies (PyTorch, NumPy, HuggingFace `datasets`, ONNX,
  ONNX Runtime, etc.) are build/training-time tools and are not bundled here;
  their own licenses apply when installed.

## Quick summary

| Component / dataset | Source | License | What is used / modifications |
|---|---|---|---|
| `pemistahl/lingua-rs` raw testdata | <https://github.com/pemistahl/lingua-rs> | Apache-2.0 | Only raw `language-models/*/testdata/*.txt` texts; no code, no algorithm tables, no weights; split 60/10/30 (seed=42, lowercase dedupe) |
| `cis-lmu/glotlid-wordlists` | <https://huggingface.co/datasets/cis-lmu/glotlid-wordlists> | Apache-2.0 | `data-0.95/*.txt` wordlists; selected configs for our 76 languages (74/76 available) |
| `Helsinki-NLP/tatoeba` (OPUS Tatoeba) | <https://huggingface.co/datasets/Helsinki-NLP/tatoeba> · <https://opus.nlpl.eu/Tatoeba.php> | CC-BY-2.0 | Target-language side of Tatoeba sentence pairs for 73 languages; deduplicated lowercase; deterministic cap 30,000 sentences/language; some languages missing/sparse |
| `yash-ingle/ILID_Indian_Language_Identification_Dataset` | <https://huggingface.co/datasets/yash-ingle/ILID_Indian_Language_Identification_Dataset> | MIT | Train/dev/test sentences for the 9 ILID labels that overlap our 76 languages (`bn, gu, hi, mr, pa, ta, te, ur, en`); stored in `data/third_party/ilid/ilid.tsv` |
| `mlexplorer008/south_african_language_identification` | <https://huggingface.co/datasets/mlexplorer008/south_african_language_identification> | MIT | Full `train.csv` and `test.csv`; labels overlapping our set (`af, en, st, tn, ts, xh, zu`, plus unused SA labels kept in raw files) |
| `HuggingFaceFW/fineweb-2` | <https://huggingface.co/datasets/HuggingFaceFW/fineweb-2> | ODC-BY 1.0 | Bounded sample only: 300 documents/language for 66 of our 75 non-English FineWeb2 configs; truncated to 4,000 chars/doc; retrieved via HF datasets-server rows API (no full corpus download) |
| `cluesurf/leipzig-frequency` (Leipzig Corpora Collection frequency data) | <https://huggingface.co/datasets/cluesurf/leipzig-frequency> | CC-BY-4.0 | Frequency word lists (`string.*.parquet`) + `metadata.json` for 59 of our 76 languages; 118 files, 253,898,829 bytes, 29,861,989 word rows; no raw sentence texts; attribution to Leipzig Corpora Collection required |

## Detailed notices

### 1. `pemistahl/lingua-rs` — raw language testdata

- **Source:** <https://github.com/pemistahl/lingua-rs>
- **Used files:** raw `language-models/<lang>/testdata/{single-words,word-pairs,sentences}.txt` for the 76 languages, fetched by `scripts/fetch_lingua_all.sh` into `data/lingua_all/`.
- **License:** Apache License, Version 2.0. A copy is in [`THIRD_PARTY_LICENSES/Apache-2.0.txt`](THIRD_PARTY_LICENSES/Apache-2.0.txt); upstream license: <https://www.apache.org/licenses/LICENSE-2.0>.
- **Attribution:** `lingua-rs` by Peter M. Stahl and contributors (<https://github.com/pemistahl/lingua-rs>).
- **Modifications for this project:** only raw text files are used; no code, n-gram tables, or model weights from `lingua-rs` are copied. Texts are trimmed, deduplicated by lowercase per language/bucket, shuffled with a deterministic seed (42), and split 60/10/30 into train/validation/test.
- **Notes:** this repo uses the raw testdata only as a controlled benchmark/training corpus and respects the clean-room rule of the R0 spike.

### 2. `cis-lmu/glotlid-wordlists` — GlotLID Wordlists

- **Source:** <https://huggingface.co/datasets/cis-lmu/glotlid-wordlists>
- **Used files:** `data-0.95/<iso639-3>_<Script>.txt` wordlists (the repository snapshot was retrieved in full for archival/caching; training uses the configs matching our 76 languages, 74/76 available; `bs` and `et` are not present in these configs).
- **License:** Apache License, Version 2.0 (declared in the dataset README/card). A copy of Apache-2.0 is in [`THIRD_PARTY_LICENSES/Apache-2.0.txt`](THIRD_PARTY_LICENSES/Apache-2.0.txt).
- **Attribution / authors:** CIS LMU Munich / GlotLID and FineWeb2 authors; dataset page: <https://huggingface.co/datasets/cis-lmu/glotlid-wordlists>.
- **Citations requested by the dataset card:**
  - Amir Hossein Kargaran, Ayyoob Imani, François Yvon, Hinrich Schütze. *GlotLID: Language Identification for Low-Resource Languages.* EMNLP 2023. <https://arxiv.org/abs/2310.16248>
  - Guilherme Penedo et al. *FineWeb2: One Pipeline to Scale Them All — Adapting Pre-Training Data Processing to Every Language.* 2025. <https://arxiv.org/abs/2506.20920>
- **Modifications for this project:** wordlists are read and normalized into our training examples; no upstream content is redistributed as a standalone dataset. The wordlists are extracted upstream from GlotLID-corpus and intended for high-precision language filtering of FineWeb2.
- **Notes:** the upstream GlotLID-corpus repository is gated; the wordlists dataset itself is published separately by CIS LMU under Apache-2.0. Preserve this notice and the Apache-2.0 license when redistributing derivatives.

### 3. `Helsinki-NLP/tatoeba` — Tatoeba via OPUS

- **Source:** <https://huggingface.co/datasets/Helsinki-NLP/tatoeba>; upstream OPUS corpus <https://opus.nlpl.eu/Tatoeba.php> and Tatoeba <https://tatoeba.org/>.
- **Used files:** target-language side of Tatoeba sentence pairs (`en-xx` / `xx-en` pairs from OPUS Tatoeba, latest release available through the OPUS API at retrieval time), for 74 of our 76 languages (`en.txt` was added from the `de-en` pair, `v2026-07-08`); `sk` and `sw` were unavailable in the retrieved pairing and are covered by other sources.
- **License:** Creative Commons Attribution 2.0 (`CC-BY-2.0`), as declared on the HuggingFace dataset card; upstream Tatoeba sentence data is attributed to Tatoeba contributors. License: <https://creativecommons.org/licenses/by/2.0/>.
- **Attribution:** Tatoeba contributors (<https://tatoeba.org/>) and OPUS — Jörg Tiedemann, *Parallel Data, Tools and Interfaces in OPUS*, LREC 2012.
- **Citation:**
  - Jörg Tiedemann. *Parallel Data, Tools and Interfaces in OPUS.* Proceedings of LREC 2012, Istanbul.
- **Modifications for this project:** extracted one language side per pair, trimmed whitespace, deduplicated lowercase, sampled deterministically (seed derived from language) with cap 30,000 sentences/language, stored under `data/third_party/tatoeba/<lang>.txt`. No endorsement by Tatoeba, OPUS, or the original authors is implied.

### 4. `yash-ingle/ILID_Indian_Language_Identification_Dataset` — ILID

- **Source:** <https://huggingface.co/datasets/yash-ingle/ILID_Indian_Language_Identification_Dataset>
- **Project page / paper:** <https://yashingle-ai.github.io/ILID/> · <https://arxiv.org/abs/2507.11832>
- **Used files:** `shuffled_train_sentences.txt` / `shuffled_train_labels.txt`, dev and test equivalents; filtered to labels overlapping our 76-language set (`ben→bn, guj→gu, hin→hi, mar→mr, pan→pa, tam→ta, tel→te, urd→ur, eng→en`). Stored as `data/third_party/ilid/ilid.tsv` with split/lang/raw-label/text columns.
- **License:** MIT License (declared on the HuggingFace dataset card; the dataset repository has no separate LICENSE file). Full MIT terms are reproduced below.
- **Attribution / authors:** Yash Ingle and Dr. Pruthwik Mishra, Sardar Vallabhbhai National Institute of Technology (SVNIT), Surat, India.
- **Citation:**
  - Yash Ingle and Pruthwik Mishra. *ILID: Native Script Language Identification for Indian Languages.* 2025. arXiv:2507.11832. <https://arxiv.org/abs/2507.11832>
- **Modifications for this project:** label mapping to our ISO-639-1 codes; only overlapping classes kept; stored as TSV; no changes to sentence texts other than trimming/format conversion and lowercase dedup during training preparation.

### 5. `mlexplorer008/south_african_language_identification`

- **Source:** <https://huggingface.co/datasets/mlexplorer008/south_african_language_identification>
- **Used files:** `train.csv` and `test.csv` in full (`lang_id,text`); labels present: `afr, eng, nbl, nso, sot, ssw, tsn, tso, ven, xho, zul`. Of these, 7 overlap our 76-language set: `afr→af, eng→en, sot→st, tsn→tn, tso→ts, xho→xh, zul→zu`; other labels are ignored during training.
- **License:** MIT License (declared on the HuggingFace dataset card; no separate LICENSE file is present in the dataset repo). Full MIT terms are reproduced below.
- **Attribution:** mlexplorer008 / dataset contributors, <https://huggingface.co/datasets/mlexplorer008/south_african_language_identification>.
- **Modifications for this project:** read CSV rows, map overlapping labels to our ISO-639-1 codes, trim/dedup lowercase during training preparation; raw CSV files preserved in `data/third_party/south_african/`.

### 6. `HuggingFaceFW/fineweb-2` — FineWeb2 bounded sample

- **Source:** <https://huggingface.co/datasets/HuggingFaceFW/fineweb-2>
- **Used files:** bounded samples for all 75 non-English configs: 300 documents/language in `data/third_party/fineweb2/<lang>.jsonl` (completed on retry with no 429 errors; 22,400 docs total), plus targeted external top-up of 1,200 documents/language for `hr, bs, yo, tr, ur, sk` in `data/third_party/fineweb2_extra/<lang>.jsonl` (ODC-BY, fetched via HF datasets-server rows API; no testdata used). Documents are truncated to 4,000 characters.
- **License:** Open Data Commons Attribution License (ODC-By) v1.0. <https://opendatacommons.org/licenses/by/1-0/>. Use is also subject to CommonCrawl's Terms of Use (<https://commoncrawl.org/terms-of-use>); the dataset is derived from CommonCrawl snapshots.
- **Attribution:** HuggingFace FineWeb2 team — Guilherme Penedo, Hynek Kydlíček, Vinko Sabolčec, Bettina Messmer, Negar Foroutan, Amir Hossein Kargaran, Colin Raffel, Martin Jaggi, Leandro Von Werra, Thomas Wolf.
- **Citation:**
  - Guilherme Penedo et al. *FineWeb2: One Pipeline to Scale Them All — Adapting Pre-Training Data Processing to Every Language.* 2025. arXiv:2506.20920. <https://arxiv.org/abs/2506.20920>
- **Modifications for this project:** bounded streaming/sample via HF datasets-server rows API (no full corpus downloaded), document text truncated to 4,000 characters, selected fields retained (`text,id,url,dump,language,language_score,language_script`), grouped per language. No endorsement by HuggingFace or CommonCrawl is implied.

### 7. `cluesurf/leipzig-frequency` — Leipzig frequency lists

- **Source:** <https://huggingface.co/datasets/cluesurf/leipzig-frequency>
- **Used files:** selected `base/<cluesurf-lang>/<corpus>/{metadata.json,string.*.parquet}` for 59 of our 76 languages (largest available Leipzig corpus per language, preferring news / 1M; see `training/leipzig_frequency_manifest.json`). 118 files, 253,898,829 bytes, 29,861,989 word rows. Local path: `data/third_party/leipzig_frequency/`. No raw sentence texts downloaded from this source.
- **License:** Creative Commons Attribution 4.0 International (`CC-BY-4.0`), as declared on the HF dataset card and by the Leipzig Corpora Collection for downloadable corpora. <https://creativecommons.org/licenses/by/4.0/>
- **Attribution:** Leipzig Corpora Collection / Wortschatz Leipzig, Universität Leipzig, Sächsische Akademie der Wissenschaften, InfAI; frequency-list conversion to Parquet by `cluesurf` on HuggingFace.
- **Citation:** D. Goldhahn, T. Eckart & U. Quasthoff, *Building Large Monolingual Dictionaries at the Leipzig Corpora Collection: From 100 to 200 Languages*, LREC 2012.
- **Modifications for this project:** selected per-language largest corpus and retained only `metadata.json` + token-frequency Parquet; no regeneration of Leipzig statistics. Raw `downloads.wortschatz-leipzig.de` archives were not downloaded directly because the site is unreachable from this network; frequency data was fetched from HuggingFace. 17 languages absent from this HF dataset (`cy, sn, so, st, ta, te, th, tl, tn, tr, ts, uk, ur, vi, xh, yo, zu`) are covered by other sources (GlotLID/Tatoeba/FineWeb2 where available).

## MIT License text (applies to ILID and South African dataset)

```
MIT License

Copyright (c) 2025 Yash Ingle, Pruthwik Mishra (ILID dataset)
Copyright (c) mlexplorer008 / South African Language Identification dataset contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Apache License 2.0 text

The full Apache License 2.0 text is included in
[`THIRD_PARTY_LICENSES/Apache-2.0.txt`](THIRD_PARTY_LICENSES/Apache-2.0.txt)
(copy of <https://github.com/pemistahl/lingua-rs/blob/main/LICENSE>) and
applies to `pemistahl/lingua-rs` testdata and `cis-lmu/glotlid-wordlists`.
If you redistribute modified files covered by Apache-2.0, retain the license,
copyright/attribution notices, and state significant changes.

## Sources considered but NOT included in the current snapshot

These are recorded for audit transparency; they are not part of the current
training data/artifacts:

- `FLORES-200` re-uploads and `StephanAkkerman/frequency-words-*`: excluded due
  to conflicting/relicensed CC-BY-SA origin (license provenance not acceptable
  for our MITNC distribution).
- `laurievb/open-lid-dataset`: excluded — mixed GPL/CC-BY-SA/NC-style terms.
- `CommonGlot/udhr_plus` and `cis-lmu/udhr-lid`: excluded — HF cards say CC0,
  but README notes translation rights belong to translators/publishers; legal
  provenance unresolved.
- `vocabradar/wordfreq`: excluded — derived from `wordfreq` with restricted AI
  usage terms.
- `mamei16/multilingual-wikipedia-paragraphs`, `intelli-zen/language_identification`,
  `JessicaOjo/lid-training-data`, `akoksal/muri-it-language-split`: excluded —
  mixed/ambiguous upstream provenance.
- `Helsinki-NLP/OpenSubtitles2024`, `Helsinki-NLP/tatoeba_mt`: gated; not
  incorporated.
- `MLCommons/ml_spoken_words`: audio dataset; not usable for text-only tiny
  model.
- `agentlans/high-quality-multilingual-sentences` (CC-BY-4.0) and
  `allenai/MADLAD-400` (ODC-BY/CC-BY-4.0): license-compatible candidates but
  not incorporated in this snapshot (HF API rate limits / multi-GB shards);
  if added later, append their full notices here before training/distribution.

## Redistribution rule for model artifacts

Weights, tokenizers, quantized ONNX models, and derived statistics produced by
this project are trained on the datasets above. When distributing them, keep
this `THIRD_PARTY_NOTICES.md` (and `THIRD_PARTY_LICENSES/Apache-2.0.txt`)
together with the artifact, preserve attribution/citation requirements for
CC-BY-2.0, CC-BY-4.0, and ODC-BY, and do not imply endorsement by the dataset
authors. This notice is engineering documentation, not legal advice.
