// SPDX-License-Identifier: LicenseRef-MITNC-1.1
// Rights-Reserved: TDM reserved under EU 2019/790 Art. 4(3), subject to LICENSE
#![allow(dead_code)]
//! lang_visor 0.0.1 — fast compact 76-language identifier.
//! Runtime crate: loads compressed LVM2 model + LVP2 frequency table artifacts.

mod features;
mod lexicon;
mod prof;

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::hash::{BuildHasherDefault, Hasher};
use std::path::Path;

use features::{hash_tagged, hash_tagged_bytes, point_hash, tokenize, trigram_hash_u32};
use lexicon::{analyze, LexAnalysis};

const MAX_LANGS: usize = 128;
const SALT: u64 = 0x243F6A8885A308D3;
const Q_SCALE: f32 = 1024.0;
const INV_Q: f32 = 1.0 / Q_SCALE;
pub(crate) const SCRIPT_COUNT: usize = 22;
const SCRIPT_WEIGHT: f32 = 4.0;

#[derive(Default)]
struct FnvHasher(u64);
impl Hasher for FnvHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        if self.0 == 0 {
            self.0 = 0xcbf29ce484222325;
        }
        for &b in bytes {
            self.0 ^= b as u64;
            self.0 = self.0.wrapping_mul(0x100000001b3);
        }
    }
}
type FMap<K, V> = HashMap<K, V, BuildHasherDefault<FnvHasher>>;


fn token_weight(an: &LexAnalysis, i: usize) -> f32 {
    // Keep structural tech downweight (0.15); ignore 3-language manual lexicon weighting.
    let w = an.weight(i);
    if w < 0.20 { w } else { 1.0 }
}

// ---------------------------------------------------------------------------
// Generic Unicode script priors for all languages
// ---------------------------------------------------------------------------
#[inline]
pub(crate) fn script_of(c: char) -> usize {
    match c as u32 {
        0x0041..=0x024F | 0x1E00..=0x1EFF => 0, // Latin
        0x0400..=0x052F => 1,                   // Cyrillic
        0x0370..=0x03FF => 2,                   // Greek
        0x0530..=0x058F => 3,                   // Armenian
        0x0590..=0x05FF => 4,                   // Hebrew
        0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => 5, // Arabic
        0x0900..=0x097F => 6,                   // Devanagari
        0x0980..=0x09FF => 7,                   // Bengali
        0x0A00..=0x0A7F => 8,                   // Gurmukhi
        0x0A80..=0x0AFF => 9,                   // Gujarati
        0x0B80..=0x0BFF => 10,                  // Tamil
        0x0C00..=0x0C7F => 11,                  // Telugu
        0x0C80..=0x0CFF => 12,                  // Kannada
        0x0D00..=0x0D7F => 13,                  // Malayalam
        0x0E00..=0x0E7F => 14,                  // Thai
        0x10A0..=0x10FF => 15,                  // Georgian
        0x1100..=0x11FF | 0xAC00..=0xD7AF => 16, // Hangul
        0x3040..=0x309F | 0x30A0..=0x30FF => 17, // Kana
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF => 18, // Han
        0x1200..=0x137F => 19,                  // Ethiopic
        0x0E80..=0x0EFF => 20,                  // Lao
        _ => 21,                                // other
    }
}

struct ScriptModel {
    langs: usize,
    logp: Vec<[f32; SCRIPT_COUNT]>,
}

impl ScriptModel {
    fn model_bytes(&self) -> usize {
        self.langs * SCRIPT_COUNT * 4
    }

    fn add_scores(&self, text: &str, scores: &mut [f32; MAX_LANGS], weight: f32) {
        let mut counts = [0u32; SCRIPT_COUNT];
        let mut total = 0u32;
        for c in text.chars() {
            if c.is_alphabetic() {
                counts[script_of(c)] += 1;
                total += 1;
            }
        }
        self.add_scores_counts(&counts, total, scores, weight);
    }

    #[inline]
    fn add_scores_counts(&self, counts: &[u32; SCRIPT_COUNT], total: u32,
                         scores: &mut [f32; MAX_LANGS], weight: f32) {
        if total == 0 {
            return;
        }
        let inv = weight / total as f32;
        for sc in 0..SCRIPT_COUNT {
            if counts[sc] == 0 {
                continue;
            }
            let factor = counts[sc] as f32 * inv;
            for l in 0..self.langs {
                scores[l] += factor * self.logp[l][sc];
            }
        }
    }
}

#[inline]
fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x1100..=0x11FF | 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF | 0xF900..=0xFAFF
    )
}

#[inline]
fn cjk_hash(tag: u8, chars: &[char]) -> u32 {
    let mut h = 0x811c9dc5u32 ^ tag as u32;
    for &c in chars {
        let mut buf = [0u8; 4];
        for &b in c.encode_utf8(&mut buf).as_bytes() {
            h ^= b as u32;
            h = h.wrapping_mul(0x01000193);
        }
    }
    h
}

/// Trigrams for normal words; unigram/bigram/trigram character features for CJK runs.
fn token_trigram_hashes(
    token: &str,
    chars: &mut Vec<char>,
    padded: &mut Vec<char>,
    out: &mut Vec<u32>,
) {
    out.clear();
    chars.clear();
    chars.extend(token.chars());
    let mut i = 0usize;
    while i < chars.len() {
        if is_cjk(chars[i]) {
            let start = i;
            while i < chars.len() && is_cjk(chars[i]) {
                i += 1;
            }
            let run = &chars[start..i];
            for &c in run {
                out.push(cjk_hash(1, &[c]));
            }
            for w in run.windows(2) {
                out.push(cjk_hash(2, w));
            }
            for w in run.windows(3) {
                out.push(cjk_hash(3, w));
            }
        } else {
            let start = i;
            while i < chars.len() && !is_cjk(chars[i]) {
                i += 1;
            }
            let run = &chars[start..i];
            padded.clear();
            padded.push('^');
            padded.extend_from_slice(run);
            padded.push('$');
            if padded.len() >= 3 {
                for w in padded.windows(3) {
                    out.push(trigram_hash_u32(w));
                }
            }
        }
    }
}

fn bigram_feature_hash(a: &str, b: &str) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    h ^= 13u64;
    h = h.wrapping_mul(0x100000001b3);
    if a.is_ascii() && b.is_ascii() {
        for &c in a.as_bytes() {
            h ^= c as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h ^= 0x1f;
        h = h.wrapping_mul(0x100000001b3);
        for &c in b.as_bytes() {
            h ^= c as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    } else {
        for c in a.chars() {
            h ^= c as u32 as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h ^= 0x1f;
        h = h.wrapping_mul(0x100000001b3);
        for c in b.chars() {
            h ^= c as u32 as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h
}

#[inline(always)]
fn feature_max_n(feat_mode: u32) -> usize {
    if feat_mode & 64 != 0 {
        4
    } else if feat_mode & 128 != 0 {
        5
    } else if feat_mode & 16 != 0 {
        6
    } else if feat_mode & 32 != 0 {
        8
    } else {
        10
    }
}

#[inline(always)]
fn push_feat(hashes: &mut Vec<u64>, mults: &mut Vec<u32>, h: u64, mult: u32) {
    if let Some(&last) = hashes.last() {
        if last == h {
            let n = mults.len() - 1;
            mults[n] += mult;
            return;
        }
    }
    hashes.push(h);
    mults.push(mult);
}

/// ASCII token feature extraction: identical hashes to the char path, without
/// UTF-8 decoding or `Vec<char>` copies.
fn token_llr_features_ascii(
    token: &str,
    padded: &mut Vec<u8>,
    hashes: &mut Vec<u64>,
    mults: &mut Vec<u32>,
    word_mult: u32,
    long_mult: u32,
    feat_mode: u32,
    max_n: usize,
) {
    hashes.clear();
    mults.clear();
    let run = token.as_bytes();
    let affix_mult = ((feat_mode >> 12) & 7).max(1);
    let word_mult = word_mult.max(1);
    let long_mult = long_mult.max(1);

    if feat_mode & 1 != 0 {
        for &b in run {
            push_feat(hashes, mults, hash_tagged_bytes(2, &[b]), 1);
        }
    }
    if run.len() >= 2 {
        push_feat(hashes, mults, hash_tagged_bytes(1, run), word_mult);
    }
    padded.clear();
    padded.push(b'^');
    padded.extend_from_slice(run);
    padded.push(b'$');
    for n in 2..=max_n {
        if padded.len() >= n {
            let base_mult = if n >= 5 { long_mult } else { 1 };
            let tag = n as u8 + 1;
            for w in padded.windows(n) {
                let is_affix = w[0] == b'^' || w[n - 1] == b'$';
                let mult = if is_affix && affix_mult > 1 { base_mult * affix_mult } else { base_mult };
                push_feat(hashes, mults, hash_tagged_bytes(tag, w), mult);
            }
        }
    }
    if feat_mode & 2 != 0 && padded.len() >= 3 {
        for i in 0..padded.len() - 2 {
            let pair = [padded[i], padded[i + 2]];
            push_feat(hashes, mults, hash_tagged_bytes(12, &pair), 1);
        }
    }
}

fn token_llr_features_chars(
    token: &str,
    chars: &mut Vec<char>,
    padded: &mut Vec<char>,
    hashes: &mut Vec<u64>,
    mults: &mut Vec<u32>,
    word_mult: u32,
    long_mult: u32,
    feat_mode: u32,
    max_n: usize,
) {
    hashes.clear();
    mults.clear();
    let affix_mult = ((feat_mode >> 12) & 7).max(1);
    let word_mult = word_mult.max(1);
    let long_mult = long_mult.max(1);
    chars.clear();
    chars.extend(token.chars());
    let mut i = 0usize;
    while i < chars.len() {
        if is_cjk(chars[i]) {
            let start = i;
            while i < chars.len() && is_cjk(chars[i]) {
                i += 1;
            }
            let run = &chars[start..i];
            for &c in run {
                push_feat(hashes, mults, hash_tagged(5, &[c]), 1);
            }
            for w in run.windows(2) {
                push_feat(hashes, mults, hash_tagged(6, w), 1);
            }
            for w in run.windows(3) {
                push_feat(hashes, mults, hash_tagged(7, w), 1);
            }
        } else {
            let start = i;
            while i < chars.len() && !is_cjk(chars[i]) {
                i += 1;
            }
            let run = &chars[start..i];
            if feat_mode & 1 != 0 {
                for &c in run {
                    push_feat(hashes, mults, hash_tagged(2, &[c]), 1);
                }
            }
            if run.len() >= 2 {
                push_feat(hashes, mults, hash_tagged(1, run), word_mult);
            }
            padded.clear();
            padded.push('^');
            padded.extend_from_slice(run);
            padded.push('$');
            for n in 2..=max_n {
                if padded.len() >= n {
                    let base_mult = if n >= 5 { long_mult } else { 1 };
                    for w in padded.windows(n) {
                        let is_affix = w.first() == Some(&'^') || w.last() == Some(&'$');
                        let mult = if is_affix && affix_mult > 1 { base_mult * affix_mult } else { base_mult };
                        push_feat(hashes, mults, hash_tagged(n as u8 + 1, w), mult);
                    }
                }
            }
            if feat_mode & 2 != 0 && padded.len() >= 3 {
                for i in 0..padded.len() - 2 {
                    let pair = [padded[i], padded[i + 2]];
                    push_feat(hashes, mults, hash_tagged(12, &pair), 1);
                }
            }
        }
    }
}

#[inline(always)]
fn prefetch_read<T>(p: *const T) {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::x86_64::_mm_prefetch(p as *const i8, std::arch::x86_64::_MM_HINT_T0);
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = p;
    }
}

#[derive(Default)]
struct LlrScratch {
    chars: Vec<char>,
    padded_chars: Vec<char>,
    padded_bytes: Vec<u8>,
    hashes: Vec<u64>,
    mults: Vec<u32>,
    cells: Vec<u32>,
    starts: Vec<u32>,
    ends: Vec<u32>,
    mfacs: Vec<f32>,
}

thread_local! {
    static LLR_SCRATCH: RefCell<LlrScratch> = RefCell::new(LlrScratch {
        chars: Vec::with_capacity(32),
        padded_chars: Vec::with_capacity(40),
        padded_bytes: Vec::with_capacity(44),
        hashes: Vec::with_capacity(64),
        mults: Vec::with_capacity(64),
        cells: Vec::with_capacity(64),
        starts: Vec::with_capacity(64),
        ends: Vec::with_capacity(64),
        mfacs: Vec::with_capacity(64),
    });
}

struct AlgoModel {
    langs: usize,
    missing: Vec<f32>,
    map: FMap<u32, Vec<(u16, i16)>>,
    entries: usize,
    keys: usize,
}

impl AlgoModel {
    fn model_bytes(&self) -> usize {
        self.langs * 4 + self.keys * 4 + self.entries * 4
    }

    fn classify(&self, text: &str, script: &ScriptModel) -> [f32; MAX_LANGS] {
        let mut out = [0.0f32; MAX_LANGS];
        let an = analyze(text);
        if an.all_tech_or_empty() { return out; }
        let mut delta = [0.0f32; MAX_LANGS];
        let mut wsum = 0.0f32;
        let mut chars = Vec::with_capacity(32);
        let mut padded = Vec::with_capacity(40);
        let mut feats = Vec::with_capacity(64);
        for i in 0..an.len() {
            let token = an.token(i);
            let weight = token_weight(&an, i);
            token_trigram_hashes(token, &mut chars, &mut padded, &mut feats);
            if feats.is_empty() { continue; }
            let factor = weight / feats.len() as f32;
            for &h in &feats {
                if let Some(list) = self.map.get(&h) {
                    for &(lang, q) in list {
                        let l = lang as usize;
                        delta[l] += (q as f32 * INV_Q - self.missing[l]) * factor;
                    }
                }
            }
            wsum += weight;
        }
        if wsum > 0.0 {
            for l in 0..self.langs { out[l] = self.missing[l] + delta[l] / wsum; }
        }
        script.add_scores_counts(&an.script_counts, an.script_total, &mut out, SCRIPT_WEIGHT);
        out
    }
}

#[inline]
fn u24_at(buf: &[u8], i: usize) -> usize {
    let o = i * 3;
    buf[o] as usize | ((buf[o + 1] as usize) << 8) | ((buf[o + 2] as usize) << 16)
}
#[inline]
fn push_u24(buf: &mut Vec<u8>, v: u32) {
    buf.push((v & 0xff) as u8);
    buf.push(((v >> 8) & 0xff) as u8);
    buf.push(((v >> 16) & 0xff) as u8);
}

struct SparseLlrModel {
    w: usize,
    h: usize,
    langs: usize,
    offsets: Vec<u8>,
    entries: Vec<u16>,
    lang_bias: Vec<f32>,
    word_mult: u32,
    long_mult: u32,
    norm_exp: f32,
    norm_scale: f32,
    feat_mode: u32,
}

impl SparseLlrModel {
    fn model_bytes(&self) -> usize {
        self.langs * 4 + self.offsets.len() + self.entries.len() * 2
    }

    fn llr_scores_from_an(&self, an: &LexAnalysis) -> [f32; MAX_LANGS] {
        let _prof = crate::prof::scope("llr::scores");
        if an.all_tech_or_empty() { return [0.0f32; MAX_LANGS]; }
        LLR_SCRATCH.with(|cell| {
            let mut scratch = cell.borrow_mut();
            self.llr_scores_inner(an, &mut scratch)
        })
    }

    fn llr_scores_inner(&self, an: &LexAnalysis, scratch: &mut LlrScratch) -> [f32; MAX_LANGS] {
        const SHIFT: u32 = 7;
        const LANG_MASK: u32 = (1 << SHIFT) - 1;
        let mut out = [0.0f32; MAX_LANGS];
        let mut scores = [0.0f32; MAX_LANGS];
        let mut wsum = 0.0f32;
        let mut bias_scale = 0.0f32;
        let bigram_mult = ((self.feat_mode >> 8) & 7) as u32;
        let max_n = feature_max_n(self.feat_mode);
        let simple_norm = self.norm_exp == 1.0;
        for i in 0..an.len() {
            let token = an.token(i);
            let weight = token_weight(an, i);
            if token.is_ascii() {
                token_llr_features_ascii(
                    token,
                    &mut scratch.padded_bytes,
                    &mut scratch.hashes,
                    &mut scratch.mults,
                    self.word_mult,
                    self.long_mult,
                    self.feat_mode,
                    max_n,
                );
            } else {
                token_llr_features_chars(
                    token,
                    &mut scratch.chars,
                    &mut scratch.padded_chars,
                    &mut scratch.hashes,
                    &mut scratch.mults,
                    self.word_mult,
                    self.long_mult,
                    self.feat_mode,
                    max_n,
                );
            }
            if i > 0 && bigram_mult > 0 {
                let bh = bigram_feature_hash(an.token(i - 1), token);
                push_feat(&mut scratch.hashes, &mut scratch.mults, bh, bigram_mult);
            }
            if scratch.hashes.is_empty() { continue; }
            let total: usize = scratch.mults.iter().map(|&m| m as usize).sum();
            let f = total as f32;
            let (factor, bias_add) = if simple_norm {
                (weight * self.norm_scale / f, weight * self.norm_scale)
            } else {
                (
                    weight * self.norm_scale / f.powf(self.norm_exp),
                    weight * self.norm_scale * f.powf(1.0 - self.norm_exp),
                )
            };
            bias_scale += bias_add;
            scratch.cells.clear();
            scratch.starts.clear();
            scratch.ends.clear();
            scratch.mfacs.clear();
            for (&hash, &mult) in scratch.hashes.iter().zip(scratch.mults.iter()) {
                scratch.cells.push(point_hash(hash, self.w, self.h, SALT));
                scratch.mfacs.push(factor * mult as f32);
            }
            let nfeat = scratch.cells.len();
            let off_ptr = self.offsets.as_ptr();
            let ent_ptr = self.entries.as_ptr();
            let ent_len = self.entries.len();
            const PF: usize = 8;
            for idx in 0..nfeat {
                if idx + PF < nfeat {
                    let c = scratch.cells[idx + PF] as usize;
                    prefetch_read(unsafe { off_ptr.add(c * 3) });
                }
                let cell = scratch.cells[idx] as usize;
                let start = u24_at(&self.offsets, cell);
                let end = u24_at(&self.offsets, cell + 1);
                scratch.starts.push(start as u32);
                scratch.ends.push(end as u32);
                if start < ent_len {
                    prefetch_read(unsafe { ent_ptr.add(start) });
                }
            }
            for idx in 0..nfeat {
                let start = scratch.starts[idx] as usize;
                let end = scratch.ends[idx] as usize;
                let mfac = scratch.mfacs[idx];
                for &entry in &self.entries[start..end] {
                    let e = entry as u32;
                    let lang = (e & LANG_MASK) as usize;
                    let adj = (e >> SHIFT) as f32;
                    scores[lang] += adj * mfac;
                }
            }
            wsum += weight;
        }
        if wsum > 0.0 {
            let inv = 1.0 / wsum;
            let bscale = bias_scale * inv;
            for l in 0..self.langs {
                out[l] = scores[l] * inv + self.lang_bias[l] * bscale;
            }
        }
        out
    }

    fn classify_params_an(&self, an: &LexAnalysis, script: &ScriptModel,
                          llr_scale: f32, script_weight: f32) -> [f32; MAX_LANGS] {
        let mut out = self.llr_scores_from_an(an);
        if an.all_tech_or_empty() { return out; }
        if (llr_scale - 1.0).abs() > 1e-6 {
            for l in 0..self.langs { out[l] *= llr_scale; }
        }
        script.add_scores_counts(&an.script_counts, an.script_total, &mut out, script_weight);
        out
    }
}

fn freq_word_hash(w: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in w.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn read_uvarint(raw: &[u8], off: &mut usize) -> Result<u64, String> {
    let mut v = 0u64;
    let mut shift = 0u32;
    loop {
        if *off >= raw.len() || shift >= 64 {
            return Err("word-freq varint truncated".into());
        }
        let b = raw[*off];
        *off += 1;
        v |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            return Ok(v);
        }
        shift += 7;
    }
}

struct WordFreqTable {
    hashes: Vec<u64>,
    offsets: Vec<u32>,
    entries: Vec<(u8, i8)>,
    dir: Vec<u32>,
    bucket_shift: u32,
}

impl WordFreqTable {
    fn empty() -> Self {
        Self { hashes: Vec::new(), offsets: vec![0], entries: Vec::new(), dir: Vec::new(), bucket_shift: 0 }
    }

    fn from_parts(hashes: Vec<u64>, offsets: Vec<u32>, entries: Vec<(u8, i8)>) -> Self {
        if !hashes.windows(2).all(|w| w[0] <= w[1]) {
            // legacy files should already be sorted; keep safe fallback without bucket dir
            return Self { hashes, offsets, entries, dir: Vec::new(), bucket_shift: 0 };
        }
        let bits: u32 = std::env::var("LV_FREQ_BUCKET_BITS").ok().and_then(|s| s.parse().ok()).unwrap_or(20).clamp(8, 24);
        let bcount = 1usize << bits;
        let shift = 64 - bits;
        let mut dir = vec![0u32; bcount + 1];
        let n = hashes.len();
        let mut pos = 0usize;
        for b in 0..bcount {
            let pref = b as u64;
            while pos < n && (hashes[pos] >> shift) < pref {
                pos += 1;
            }
            dir[b] = pos as u32;
        }
        dir[bcount] = n as u32;
        Self { hashes, offsets, entries, dir, bucket_shift: shift }
    }

    fn get(&self, h: u64) -> Option<&[(u8, i8)]> {
        if self.hashes.is_empty() {
            return None;
        }
        let (lo, hi) = if self.dir.is_empty() {
            (0usize, self.hashes.len())
        } else {
            let b = (h >> self.bucket_shift) as usize;
            (self.dir[b] as usize, self.dir[b + 1] as usize)
        };
        match self.hashes[lo..hi].binary_search(&h) {
            Ok(rel) => {
                let i = lo + rel;
                let a = self.offsets[i] as usize;
                let b = self.offsets[i + 1] as usize;
                Some(&self.entries[a..b])
            }
            Err(_) => None,
        }
    }
}

fn parse_lvp2_stream<R: std::io::Read>(rd: &mut R, source: &str) -> Result<WordFreqTable, String> {
    let mut hdr = [0u8; 16];
    rd.read_exact(&mut hdr).map_err(|e| format!("{source}: zstd header: {e}"))?;
    if &hdr[0..4] != b"LVP2" {
        return Err(format!("{source}: bad LVP2 magic"));
    }
    let n = u32::from_le_bytes(hdr[4..8].try_into().unwrap()) as usize;
    let n_entries = u32::from_le_bytes(hdr[8..12].try_into().unwrap()) as usize;
    let mut hashes: Vec<u64> = vec![0u64; n];
    let mut buf = vec![0u8; 65536];
    for plane in 0..8u32 {
        let mut idx = 0usize;
        while idx < n {
            let take = (n - idx).min(buf.len());
            rd.read_exact(&mut buf[..take]).map_err(|e| format!("{source}: zstd planes: {e}"))?;
            for j in 0..take {
                hashes[idx + j] |= (buf[j] as u64) << (8 * plane);
            }
            idx += take;
        }
    }
    let mut prev = 0u64;
    for h in hashes.iter_mut() {
        let d = *h;
        *h = prev.wrapping_add(d);
        prev = *h;
    }
    let mut offsets: Vec<u32> = Vec::with_capacity(n + 1);
    offsets.push(0);
    let mut total = 0usize;
    let mut idx = 0usize;
    while idx < n {
        let take = (n - idx).min(buf.len());
        rd.read_exact(&mut buf[..take]).map_err(|e| format!("{source}: zstd k: {e}"))?;
        for j in 0..take {
            total += buf[j] as usize;
            offsets.push(total as u32);
        }
        idx += take;
    }
    if total != n_entries {
        return Err(format!("{source}: LVP2 entries mismatch {total} != {n_entries}"));
    }
    let mut entries: Vec<(u8, i8)> = vec![(0u8, 0i8); n_entries];
    let mut idx = 0usize;
    while idx < n_entries {
        let take = (n_entries - idx).min(buf.len());
        rd.read_exact(&mut buf[..take]).map_err(|e| format!("{source}: zstd langs: {e}"))?;
        for j in 0..take { entries[idx + j].0 = buf[j]; }
        idx += take;
    }
    let mut idx = 0usize;
    while idx < n_entries {
        let take = (n_entries - idx).min(buf.len());
        rd.read_exact(&mut buf[..take]).map_err(|e| format!("{source}: zstd q: {e}"))?;
        for j in 0..take { entries[idx + j].1 = buf[j] as i8; }
        idx += take;
    }
    Ok(WordFreqTable::from_parts(hashes, offsets, entries))
}

fn load_lvp2_zst(path: &Path) -> Result<WordFreqTable, String> {
    use std::io::BufReader;
    let f = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut rd = ruzstd::decoding::StreamingDecoder::new(BufReader::new(f))
        .map_err(|e| format!("{}: zstd stream: {e:?}", path.display()))?;
    let source = path.display().to_string();
    parse_lvp2_stream(&mut rd, &source)
}

fn parse_word_freq_raw(raw: &[u8], source: &str) -> Result<WordFreqTable, String> {
    if raw.len() < 8 {
        return Err(format!("{source}: bad word-freq magic"));
    }
    let magic = &raw[0..4];
    if magic == b"LVF2" {
        let n = u32::from_le_bytes(raw[4..8].try_into().unwrap()) as usize;
        let mut hashes: Vec<u64> = Vec::with_capacity(n);
        let mut offsets: Vec<u32> = Vec::with_capacity(n + 1);
        let mut entries: Vec<(u8, i8)> = Vec::with_capacity(raw.len() / 7);
        offsets.push(0);
        let mut off = 8usize;
        let mut prev_h = 0u64;
        for _ in 0..n {
            let delta = read_uvarint(raw, &mut off)?;
            let h = prev_h.wrapping_add(delta);
            prev_h = h;
            let k = read_uvarint(raw, &mut off)? as usize;
            if off + 2 * k > raw.len() {
                return Err("word-freq entries truncated".into());
            }
            hashes.push(h);
            for _ in 0..k {
                entries.push((raw[off], raw[off + 1] as i8));
                off += 2;
            }
            offsets.push(entries.len() as u32);
        }
        return Ok(WordFreqTable::from_parts(hashes, offsets, entries));
    }
    if magic != b"LVFW" {
        return Err(format!("{source}: bad word-freq magic"));
    }
    let n = u32::from_le_bytes(raw[4..8].try_into().unwrap()) as usize;
    let mut rows: Vec<(u64, Vec<(u8, i8)>)> = Vec::with_capacity(n);
    let mut off = 8usize;
    for _ in 0..n {
        if off + 10 > raw.len() { return Err("word-freq table truncated".into()); }
        let h = u64::from_le_bytes(raw[off..off + 8].try_into().unwrap());
        let k = u16::from_le_bytes(raw[off + 8..off + 10].try_into().unwrap()) as usize;
        off += 10;
        if off + 2 * k > raw.len() { return Err("word-freq entries truncated".into()); }
        let mut es = Vec::with_capacity(k);
        for _ in 0..k {
            es.push((raw[off], raw[off + 1] as i8));
            off += 2;
        }
        rows.push((h, es));
    }
    rows.sort_by_key(|x| x.0);
    let total_entries: usize = rows.iter().map(|x| x.1.len()).sum();
    let mut hashes = Vec::with_capacity(rows.len());
    let mut offsets = Vec::with_capacity(rows.len() + 1);
    let mut entries = Vec::with_capacity(total_entries);
    offsets.push(0);
    for (h, es) in rows {
        hashes.push(h);
        entries.extend(es);
        offsets.push(entries.len() as u32);
    }
    Ok(WordFreqTable::from_parts(hashes, offsets, entries))
}

fn load_word_freq_table(path: &Path) -> Result<WordFreqTable, String> {
    use std::io::Read;
    let mut f = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).map_err(|e| format!("{}: {e}", path.display()))?;
    if magic == [0x28, 0xb5, 0x2f, 0xfd] {
        return load_lvp2_zst(path);
    }
    let raw = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let source = path.display().to_string();
    parse_word_freq_raw(&raw, &source)
}

fn load_word_freq_from_bytes(bytes: &[u8]) -> Result<WordFreqTable, String> {
    use std::io::Cursor;
    if bytes.len() >= 4 && bytes[0..4] == [0x28, 0xb5, 0x2f, 0xfd] {
        let mut rd = ruzstd::decoding::StreamingDecoder::new(Cursor::new(bytes))
            .map_err(|e| format!("freq bytes: zstd stream: {e:?}"))?;
        parse_lvp2_stream(&mut rd, "freq bytes")
    } else {
        parse_word_freq_raw(bytes, "freq bytes")
    }
}

struct LoadedModel {
    sparse: SparseLlrModel,
    algo: AlgoModel,
    script: ScriptModel,
    aux_scale: f32,
    aux_stop: f32,
    aux_script: f32,
}

fn read_f32_vec<R: std::io::Read>(rd: &mut R, n: usize) -> Result<Vec<f32>, String> {
    let mut raw = vec![0u8; n * 4];
    rd.read_exact(&mut raw).map_err(|e| format!("read f32 stream: {e}"))?;
    Ok(raw.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
}

fn parse_model_bundle<R: std::io::Read>(rd: &mut R) -> Result<LoadedModel, String> {
    let mut hdr = [0u8; 64];
    rd.read_exact(&mut hdr).map_err(|e| format!("model header: {e}"))?;
    if &hdr[0..4] != b"LVM2" { return Err("bad model magic".into()); }
    let u32_at = |o: usize| u32::from_le_bytes([hdr[o], hdr[o+1], hdr[o+2], hdr[o+3]]) as usize;
    let f32_at = |o: usize| f32::from_le_bytes([hdr[o], hdr[o+1], hdr[o+2], hdr[o+3]]);
    let langs = u32_at(4); let w = u32_at(8); let h = u32_at(12);
    let word_mult = u32_at(16) as u32; let long_mult = u32_at(20) as u32;
    let norm_exp = f32_at(24); let norm_scale = f32_at(28);
    let feat_mode = u32_at(32) as u32;
    let aux_scale = f32_at(36); let aux_stop = f32_at(40); let aux_script = f32_at(44);
    let n_cells = u32_at(48); let n_entries = u32_at(52);
    let n_algo_keys = u32_at(56); let n_algo_entries = u32_at(60);
    let lang_bias = read_f32_vec(rd, langs)?;
    let algo_missing = read_f32_vec(rd, langs)?;
    let script_flat = read_f32_vec(rd, langs * SCRIPT_COUNT)?;
    let mut script_logp = Vec::with_capacity(langs);
    for l in 0..langs {
        let mut arr = [0.0f32; SCRIPT_COUNT];
        arr.copy_from_slice(&script_flat[l * SCRIPT_COUNT..(l + 1) * SCRIPT_COUNT]);
        script_logp.push(arr);
    }
    let mut offsets: Vec<u8> = Vec::with_capacity((n_cells + 1) * 3);
    let mut total = 0u32;
    push_u24(&mut offsets, 0);
    let mut buf = vec![0u8; 65536];
    let mut idx = 0usize;
    while idx < n_cells {
        let take = (n_cells - idx).min(buf.len());
        rd.read_exact(&mut buf[..take]).map_err(|e| format!("cell counts: {e}"))?;
        for j in 0..take {
            total += buf[j] as u32;
            push_u24(&mut offsets, total);
        }
        idx += take;
    }
    if total as usize != n_entries { return Err(format!("cell count sum {total} != {n_entries}")); }
    let mut entries = vec![0u16; n_entries];
    let mut idx = 0usize;
    while idx < n_entries {
        let take = (n_entries - idx).min(buf.len());
        rd.read_exact(&mut buf[..take]).map_err(|e| format!("entries low: {e}"))?;
        for j in 0..take { entries[idx + j] |= buf[j] as u16; }
        idx += take;
    }
    let mut idx = 0usize;
    while idx < n_entries {
        let take = (n_entries - idx).min(buf.len());
        rd.read_exact(&mut buf[..take]).map_err(|e| format!("entries high: {e}"))?;
        for j in 0..take { entries[idx + j] |= (buf[j] as u16) << 8; }
        idx += take;
    }
    let mut ah_raw = vec![0u8; n_algo_keys * 4];
    rd.read_exact(&mut ah_raw).map_err(|e| format!("algo hashes: {e}"))?;
    let algo_hashes: Vec<u32> = ah_raw.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let mut algo_counts = vec![0u8; n_algo_keys];
    rd.read_exact(&mut algo_counts).map_err(|e| format!("algo counts: {e}"))?;
    let mut langs_raw = vec![0u8; n_algo_entries * 2];
    rd.read_exact(&mut langs_raw).map_err(|e| format!("algo langs: {e}"))?;
    let algo_langs: Vec<u16> = langs_raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let mut q_raw = vec![0u8; n_algo_entries * 2];
    rd.read_exact(&mut q_raw).map_err(|e| format!("algo q: {e}"))?;
    let algo_q: Vec<i16> = q_raw.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
    let mut map: FMap<u32, Vec<(u16, i16)>> = FMap::default();
    let mut pos = 0usize;
    for i in 0..n_algo_keys {
        let k = algo_counts[i] as usize;
        let mut list = Vec::with_capacity(k);
        for j in 0..k {
            list.push((algo_langs[pos + j], algo_q[pos + j]));
        }
        pos += k;
        map.insert(algo_hashes[i], list);
    }
    let sparse = SparseLlrModel { w, h, langs, offsets, entries, lang_bias, word_mult, long_mult, norm_exp, norm_scale, feat_mode };
    let algo = AlgoModel { langs, missing: algo_missing, map, entries: n_algo_entries, keys: n_algo_keys };
    let script = ScriptModel { langs, logp: script_logp };
    Ok(LoadedModel { sparse, algo, script, aux_scale, aux_stop, aux_script })
}

fn load_model_bundle(path: &Path) -> Result<LoadedModel, String> {
    use std::io::{BufReader, Read};
    let mut f = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).map_err(|e| format!("{}: {e}", path.display()))?;
    drop(f);
    if magic == [0x28, 0xb5, 0x2f, 0xfd] {
        let f = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut rd = ruzstd::decoding::StreamingDecoder::new(BufReader::new(f))
            .map_err(|e| format!("{}: zstd model: {e:?}", path.display()))?;
        parse_model_bundle(&mut rd)
    } else {
        let f = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut rd = BufReader::new(f);
        parse_model_bundle(&mut rd)
    }
}

fn load_model_bundle_from_bytes(bytes: &[u8]) -> Result<LoadedModel, String> {
    use std::io::Cursor;
    if bytes.len() >= 4 && bytes[0..4] == [0x28, 0xb5, 0x2f, 0xfd] {
        let mut rd = ruzstd::decoding::StreamingDecoder::new(Cursor::new(bytes))
            .map_err(|e| format!("model bytes: zstd: {e:?}"))?;
        parse_model_bundle(&mut rd)
    } else {
        let mut rd = Cursor::new(bytes);
        parse_model_bundle(&mut rd)
    }
}
pub const LANGUAGES: [&str; 76] = [
    "af", "ar", "az", "be", "bg", "bn", "bs", "ca", "cs", "cy",
    "da", "de", "el", "en", "eo", "es", "et", "eu", "fa", "fi",
    "fr", "ga", "gu", "he", "hi", "hr", "hu", "hy", "id", "is",
    "it", "ja", "ka", "kk", "ko", "la", "lb", "lg", "lt", "lv",
    "mi", "mk", "mn", "mr", "ms", "nb", "nl", "nn", "pa", "pl",
    "pt", "ro", "ru", "sk", "sl", "sn", "so", "sq", "sr", "st",
    "sv", "sw", "ta", "te", "th", "tl", "tn", "tr", "ts", "uk",
    "ur", "vi", "xh", "yo", "zh", "zu",
];

#[derive(Debug, Clone)]
pub struct Detection {
    pub language: &'static str,
    pub score: f32,
    pub confidence: f32,
}

pub struct LanguageDetector {
    model: LoadedModel,
    freq: WordFreqTable,
    freq_beta: f32,
    freq_beta_pairs: f32,
    freq_beta_sent: f32,
}

impl LanguageDetector {
    pub fn from_dir(dir: impl AsRef<Path>) -> Result<Self, String> {
        let d = dir.as_ref();
        let tech = d.join("data/tech_tokens.txt");
        if tech.exists() { let _ = lexicon::load_tech_tokens_from_file(&tech); }
        let model = d.join("artifacts/model.lvm2.zst");
        let freq = d.join("artifacts/freq_table.lvp2.zst");
        Self::from_paths(&model, &freq)
    }

    fn from_loaded(model: LoadedModel, freq: WordFreqTable) -> Result<Self, String> {
        if model.sparse.langs != LANGUAGES.len() {
            return Err(format!("model has {} languages, expected {}", model.sparse.langs, LANGUAGES.len()));
        }
        Ok(Self { model, freq, freq_beta: 12.0, freq_beta_pairs: 6.0, freq_beta_sent: 0.25 })
    }

    /// Load the compressed model and frequency-table artifacts from in-memory bytes.
    /// Both zstd-compressed and raw LVM2/LVP2/LVF2/LVFW buffers are accepted.
    pub fn from_bytes(model_zst: &[u8], freq_zst: &[u8]) -> Result<Self, String> {
        let model = load_model_bundle_from_bytes(model_zst)?;
        let freq = load_word_freq_from_bytes(freq_zst)?;
        Self::from_loaded(model, freq)
    }

    /// Load the artifacts embedded in this crate (`bundled` feature, enabled by default).
    #[cfg(feature = "bundled")]
    pub fn new() -> Result<Self, String> {
        let _ = lexicon::load_tech_tokens_from_str(include_str!("../data/tech_tokens.txt"));
        Self::from_bytes(
            include_bytes!("../artifacts/model.lvm2.zst"),
            include_bytes!("../artifacts/freq_table.lvp2.zst"),
        )
    }

    pub fn from_paths(model_path: &Path, freq_path: &Path) -> Result<Self, String> {
        let model = load_model_bundle(model_path)?;
        let freq = load_word_freq_table(freq_path)?;
        Self::from_loaded(model, freq)
    }

    pub fn with_betas(mut self, single: f32, pairs: f32, sentences: f32) -> Self {
        self.freq_beta = single; self.freq_beta_pairs = pairs; self.freq_beta_sent = sentences; self
    }

    fn raw_scores(&self, t: &str) -> [f32; MAX_LANGS] {
        if t.is_empty() { return [0.0f32; MAX_LANGS]; }
        let langs = LANGUAGES.len();
        let sm = &self.model.sparse;
        let algo = &self.model.algo;
        let script = &self.model.script;
        let has_ws = t.as_bytes().iter().any(|&b| b == b' ' || b == b'\t' || b == b'\n');
        let mut sc;
        let mut an_opt = None;
        if !t.is_ascii() && t.chars().any(is_cjk) {
            sc = algo.classify(t, script);
        } else {
            let an = analyze(t);
            sc = sm.classify_params_an(&an, script, self.model.aux_scale, self.model.aux_script);
            an_opt = Some(an);
        }
        if !has_ws {
            let owned;
            let key: &str = match &an_opt {
                Some(an) if an.len() == 1 && an.lower.len() == t.len() => an.lower.as_str(),
                _ => {
                    owned = t.trim().to_lowercase();
                    owned.as_str()
                }
            };
            if let Some(es) = self.freq.get(freq_word_hash(key)) {
                let mut q = [-4.0f32; MAX_LANGS];
                for &(li, q8) in es {
                    if (li as usize) < langs { q[li as usize] = (q8 as f32) / 127.0 * 4.0; }
                }
                for l in 0..langs { sc[l] += self.freq_beta * q[l]; }
            }
        } else {
            let mut sum_q = [0.0f32; MAX_LANGS];
            let mut matched = 0usize;
            let mut add_entries = |es: &[(u8, i8)]| {
                for &(li, q8) in es {
                    if (li as usize) < langs {
                        sum_q[li as usize] += (q8 as f32) / 127.0 * 4.0 + 4.0;
                    }
                }
                matched += 1;
            };
            let used_toks = if let Some(an) = &an_opt {
                for i in 0..an.len() {
                    if let Some(es) = self.freq.get(freq_word_hash(an.token(i))) {
                        add_entries(es);
                    }
                }
                an.len()
            } else {
                let toks = tokenize(t);
                for tok in &toks {
                    if let Some(es) = self.freq.get(freq_word_hash(tok)) {
                        add_entries(es);
                    }
                }
                toks.len()
            };
            if matched > 0 && used_toks > 0 {
                let beta = if used_toks <= 2 { self.freq_beta_pairs } else { self.freq_beta_sent };
                let scale = beta / used_toks as f32;
                let base = -(matched as f32) * 4.0;
                for l in 0..langs { sc[l] += (sum_q[l] + base) * scale; }
            }
        }
        sc
    }

    /// Fast argmax-only path: returns the best language without softmax confidence.
    /// Fast argmax-only path: returns the best language without softmax confidence.
    pub fn detect_lang(&self, text: &str) -> Option<&'static str> {
        if text.is_empty() { return None; }
        let sc = self.raw_scores(text);
        let langs = LANGUAGES.len();
        let mut best = 0usize;
        let mut best_v = sc[0];
        let mut any = best_v != 0.0;
        for i in 1..langs {
            let v = sc[i];
            any |= v != 0.0;
            if v > best_v { best_v = v; best = i; }
        }
        if !any { return None; }
        Some(LANGUAGES[best])
    }

    pub fn detect(&self, text: &str) -> Option<Detection> {
        if text.is_empty() { return None; }
        let sc = self.raw_scores(text);
        let langs = LANGUAGES.len();
        if sc[..langs].iter().all(|&v| v == 0.0) { return None; }
        let mut best = 0usize;
        let mut best_v = sc[0];
        for i in 1..langs {
            if sc[i] > best_v { best_v = sc[i]; best = i; }
        }
        let exp_sum: f32 = sc[..langs].iter().map(|&v| (v - best_v).exp()).sum();
        Some(Detection {
            language: LANGUAGES[best],
            score: best_v,
            confidence: 1.0 / exp_sum.max(1e-30),
        })
    }

    pub fn detect_all(&self, text: &str) -> Vec<Detection> {
        if text.is_empty() { return Vec::new(); }
        let sc = self.raw_scores(text);
        let langs = LANGUAGES.len();
        if sc[..langs].iter().all(|&v| v == 0.0) { return Vec::new(); }
        let max = sc[..langs].iter().cloned().fold(f32::NEG_INFINITY, f32::max);
        let exp_sum: f32 = sc[..langs].iter().map(|&v| (v - max).exp()).sum();
        let mut out: Vec<Detection> = (0..langs).map(|i| Detection {
            language: LANGUAGES[i],
            score: sc[i],
            confidence: (sc[i] - max).exp() / exp_sum.max(1e-30),
        }).collect();
        out.sort_by(|a, b| b.score.total_cmp(&a.score));
        out
    }

    pub fn scores(&self, text: &str) -> Vec<(&'static str, f32)> {
        let sc = self.raw_scores(text);
        (0..LANGUAGES.len()).map(|i| (LANGUAGES[i], sc[i])).collect()
    }
}
