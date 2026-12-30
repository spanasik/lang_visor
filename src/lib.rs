// SPDX-License-Identifier: LicenseRef-MITNC-1.1
// Rights-Reserved: TDM reserved under EU 2019/790 Art. 4(3), subject to LICENSE
#![allow(dead_code)]
//! lang_visor 0.0.8 — fast compact language identifier (Full76, Fast54, Tiny54).
//! Runtime crate: loads compressed LVM2 model + LVP2 frequency table artifacts.

mod features;
mod lexicon;
mod prof;
mod tiny;

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::hash::{BuildHasherDefault, Hasher};
use std::path::Path;

use features::{hash_tagged, hash_tagged_bytes, point_hash, tokenize, trigram_hash_u32};
use lexicon::{analyze, LexAnalysis};
use tiny::{TinyModel, TINY_LANGS};

const MAX_LANGS: usize = 128;
const SALT: u64 = 0x243F6A8885A308D3;
const Q_SCALE: f32 = 1024.0;
const INV_Q: f32 = 1.0 / Q_SCALE;
pub(crate) const SCRIPT_COUNT: usize = 22;
const SCRIPT_WEIGHT: f32 = 4.0;
const DENSE_THRESHOLD: usize = 16;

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

const FEAT_CHUNK6: u32 = 1 << 20;
const FEAT_CHUNK_WORD: u32 = 1 << 21;
const FEAT_CHUNK_TRI: u32 = 1 << 22;
const FEAT_CHUNK_LONGTRI: u32 = 1 << 23;
const FEAT_CHUNK_HEXA: u32 = FEAT_CHUNK_LONGTRI;
const FEAT_CHUNK_BIGRAM: u32 = 1 << 24;
const FEAT_CHUNK_CJK: u32 = 1 << 25;
const FEAT_CHUNK_BI: u32 = 1 << 26;
const FEAT_CHUNK_UNI: u32 = 1 << 27;
const FEAT_CHUNK_QUAD: u32 = 1 << 28;
const FEAT_CHUNK_WORD4: u32 = 1 << 29;
const FEAT_CHUNK_PENTA: u32 = 1 << 30;
const FEAT_CHUNK_AFFIX2: u32 = 1 << 31;

/// ELDC-style byte-6-gram keys: a short word is one space-padded key,
/// a long word is split into 6-byte chunks with space-padded ends.
fn token_chunk6_features(token: &str, padded: &mut Vec<u8>, out: &mut Vec<u64>, mode: u32) {
    out.clear();
    let bytes = token.as_bytes();
    let n = bytes.len();
    if n == 0 { return; }
    let mut k = [0u8; 8];
    if n <= 6 {
        k[0] = b' ';
        k[1..1 + n].copy_from_slice(bytes);
        k[1 + n] = b' ';
        out.push(u64::from_le_bytes(k));
    } else {
        k[0] = b' ';
        k[1..7].copy_from_slice(&bytes[..6]);
        out.push(u64::from_le_bytes(k));
        let mut j = 6usize;
        while j + 6 < n {
            let mut mid = [0u8; 8];
            mid[..6].copy_from_slice(&bytes[j..j + 6]);
            out.push(u64::from_le_bytes(mid));
            j += 6;
        }
        let mut tail = [0u8; 8];
        tail[..6].copy_from_slice(&bytes[n - 6..]);
        tail[6] = b' ';
        out.push(u64::from_le_bytes(tail));
    }
    if mode & FEAT_CHUNK_WORD != 0 {
        out.push(hash_tagged_bytes(1, bytes));
    }
    if mode & FEAT_CHUNK_WORD4 != 0 {
        let h = hash_tagged_bytes(1, bytes);
        out.push(h); out.push(h); out.push(h); out.push(h);
    }
    let tri = mode & FEAT_CHUNK_TRI != 0 || (mode & FEAT_CHUNK_LONGTRI != 0 && n > 6);
    let bi = mode & FEAT_CHUNK_BI != 0;
    let uni = mode & FEAT_CHUNK_UNI != 0;
    let quad = mode & FEAT_CHUNK_QUAD != 0;
    let penta = mode & FEAT_CHUNK_PENTA != 0;
    let hexa = mode & FEAT_CHUNK_HEXA != 0;
    let affix2 = mode & FEAT_CHUNK_AFFIX2 != 0;
    if tri || bi || uni || quad || penta || hexa {
        padded.clear();
        padded.push(b'^');
        padded.extend_from_slice(bytes);
        padded.push(b'$');
        let push_n = |out: &mut Vec<u64>, tag: u8, n: usize| {
            for w in padded.windows(n) {
                let h = hash_tagged_bytes(tag, w);
                out.push(h);
                if affix2 && (w[0] == b'^' || w[n - 1] == b'$') { out.push(h); }
            }
        };
        if uni { for w in padded.windows(1) { out.push(hash_tagged_bytes(2, w)); } }
        if bi && padded.len() >= 2 { push_n(out, 3, 2); }
        if tri && padded.len() >= 3 { push_n(out, 4, 3); }
        if quad && padded.len() >= 4 { push_n(out, 5, 4); }
        if penta && padded.len() >= 5 { push_n(out, 6, 5); }
        if hexa && padded.len() >= 6 { push_n(out, 7, 6); }
    }
    if mode & FEAT_CHUNK_CJK != 0 && !token.is_ascii() && token.chars().any(is_cjk) {
        let chars: Vec<char> = token.chars().collect();
        let mut i = 0usize;
        while i < chars.len() {
            if is_cjk(chars[i]) {
                let st = i;
                while i < chars.len() && is_cjk(chars[i]) { i += 1; }
                let run = &chars[st..i];
                for &c in run { out.push(hash_tagged(5, &[c])); }
                for w in run.windows(2) { out.push(hash_tagged(6, w)); }
                for w in run.windows(3) { out.push(hash_tagged(7, w)); }
            } else {
                i += 1;
            }
        }
    }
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

const TOK_CACHE_SIZE: usize = 16384;
const TOK_CACHE_MASK: usize = TOK_CACHE_SIZE - 1;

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
    tok_keys: Vec<u64>,
    tok_totals: Vec<u32>,
    tok_vecs: Vec<f32>,
    tok_langs: usize,
    tok_off_ptr: usize,
    tok_ent_ptr: usize,
    ck_keys: Vec<u64>,
    ck_vecs: Vec<f32>,
    ck_langs: usize,
    ck_off_ptr: usize,
    ck_ent_ptr: usize,
}

impl LlrScratch {
    fn new() -> Self {
        Self {
            chars: Vec::with_capacity(32),
            padded_chars: Vec::with_capacity(40),
            padded_bytes: Vec::with_capacity(44),
            hashes: Vec::with_capacity(64),
            mults: Vec::with_capacity(64),
            cells: Vec::with_capacity(64),
            starts: Vec::with_capacity(64),
            ends: Vec::with_capacity(64),
            mfacs: Vec::with_capacity(64),
            tok_keys: Vec::new(),
            tok_totals: Vec::new(),
            tok_vecs: Vec::new(),
            tok_langs: 0,
            tok_off_ptr: 0,
            tok_ent_ptr: 0,
            ck_keys: Vec::new(),
            ck_vecs: Vec::new(),
            ck_langs: 0,
            ck_off_ptr: 0,
            ck_ent_ptr: 0,
        }
    }

    fn ensure_ck_cache(&mut self, langs: usize, off_ptr: usize, ent_ptr: usize) {
        if self.ck_keys.len() != TOK_CACHE_SIZE
            || self.ck_langs != langs
            || self.ck_off_ptr != off_ptr
            || self.ck_ent_ptr != ent_ptr
        {
            self.ck_keys = vec![0u64; TOK_CACHE_SIZE];
            self.ck_vecs = vec![0.0f32; TOK_CACHE_SIZE * langs];
            self.ck_langs = langs;
            self.ck_off_ptr = off_ptr;
            self.ck_ent_ptr = ent_ptr;
        }
    }

    fn ensure_tok_cache(&mut self, langs: usize, off_ptr: usize, ent_ptr: usize) {
        if self.tok_keys.len() != TOK_CACHE_SIZE
            || self.tok_langs != langs
            || self.tok_off_ptr != off_ptr
            || self.tok_ent_ptr != ent_ptr
        {
            self.tok_keys = vec![0u64; TOK_CACHE_SIZE];
            self.tok_totals = vec![0u32; TOK_CACHE_SIZE];
            self.tok_vecs = vec![0.0f32; TOK_CACHE_SIZE * langs];
            self.tok_langs = langs;
            self.tok_off_ptr = off_ptr;
            self.tok_ent_ptr = ent_ptr;
        }
    }
}

thread_local! {
    static LLR_SCRATCH: RefCell<LlrScratch> = RefCell::new(LlrScratch::new());
}



struct FastTok {
    start: u32,
    end: u32,
    hash: u64,
    weight: f32,
}

struct FastAnalysis {
    lower: String,
    toks: Vec<FastTok>,
    script_counts: [u32; SCRIPT_COUNT],
    script_total: u32,
    has_ws: bool,
}

thread_local! {
    static FAST_POOL: RefCell<Vec<(String, Vec<FastTok>)>> = const { RefCell::new(Vec::new()) };
}
const FAST_POOL_MAX: usize = 8;

impl Drop for FastAnalysis {
    fn drop(&mut self) {
        let lower = std::mem::take(&mut self.lower);
        let toks = std::mem::take(&mut self.toks);
        let _ = FAST_POOL.try_with(|pool| {
            if let Ok(mut pool) = pool.try_borrow_mut() {
                if pool.len() < FAST_POOL_MAX { pool.push((lower, toks)); }
            }
        });
    }
}

impl FastAnalysis {
    #[inline]
    fn len(&self) -> usize { self.toks.len() }
    #[inline]
    fn token(&self, i: usize) -> &str {
        let t = &self.toks[i];
        &self.lower[t.start as usize..t.end as usize]
    }
    #[inline]
    fn hash(&self, i: usize) -> u64 { self.toks[i].hash }
    #[inline]
    fn weight(&self, i: usize) -> f32 { self.toks[i].weight }
}

#[inline(always)]
fn fast_ascii_letter(b: u8) -> bool { (b | 0x20).wrapping_sub(b'a') < 26 }
#[inline(always)]
fn fast_ascii_token_byte(b: u8) -> bool { b == b'_' || b.wrapping_sub(b'0') < 10 || fast_ascii_letter(b) }
#[inline(always)]
fn fast_hash_byte(h: &mut u64, b: u8) { *h ^= b as u64; *h = h.wrapping_mul(0x100000001b3); }

const BMP_ALPHA: u32 = 1;
const BMP_NUMERIC: u32 = 2;
const BMP_LOWERCASE: u32 = 4;
const BMP_EXPAND: u32 = 8;

// Packed per-BMP-char properties: low 4 bits flags, upper bits simple lowercase char.
static BMP_TABLE: std::sync::OnceLock<Vec<u32>> = std::sync::OnceLock::new();

#[inline]
fn bmp_table() -> &'static [u32] {
    BMP_TABLE.get_or_init(|| {
        let mut v = vec![0u32; 65536];
        for n in 0..=0xFFFFu32 {
            let Some(c) = char::from_u32(n) else { continue; };
            let alpha = c.is_alphabetic();
            let numeric = if alpha { false } else { c.is_numeric() };
            let lowercase = c.is_lowercase();
            let mut flags = 0u32;
            if alpha { flags |= BMP_ALPHA; }
            if numeric { flags |= BMP_NUMERIC; }
            if lowercase { flags |= BMP_LOWERCASE; }
            let mut low = n;
            if alpha && !lowercase {
                let mut it = c.to_lowercase();
                if let Some(first) = it.next() {
                    low = first as u32;
                    if it.next().is_some() { flags |= BMP_EXPAND; }
                }
            }
            let sc = script_of(c) as u32;
            v[n as usize] = (low << 4) | (sc << 25) | flags;
        }
        v
    })
}

fn analyze_fast(text: &str) -> FastAnalysis {
    let (mut lower, mut toks) = FAST_POOL
        .try_with(|pool| pool.borrow_mut().pop())
        .ok()
        .flatten()
        .unwrap_or_else(|| (String::new(), Vec::new()));
    lower.clear();
    toks.clear();
    toks.reserve(text.len() / 4 + 4);
    let mut script_counts = [0u32; SCRIPT_COUNT];
    let mut script_total = 0u32;
    let mut has_ws = false;
    let mut start: Option<u32> = None;
    let mut cur_hash = 0u64;
    let mut all_letters = true;
    if text.is_ascii() {
        let lv = unsafe { lower.as_mut_vec() };
        lv.reserve(text.len());
        for (idx, &orig) in text.as_bytes().iter().enumerate() {
            if orig == b' ' || orig == b'\t' || orig == b'\n' { has_ws = true; }
            let b = if orig.is_ascii_uppercase() { orig + 32 } else { orig };
            lv.push(b);
            let alpha = fast_ascii_letter(b);
            if alpha {
                script_counts[0] += 1;
                script_total += 1;
            }
            if b == b'_' || b.wrapping_sub(b'0') < 10 || alpha {
                if start.is_none() {
                    start = Some(idx as u32);
                    cur_hash = 0xcbf29ce484222325;
                    all_letters = true;
                }
                if !alpha { all_letters = false; }
                fast_hash_byte(&mut cur_hash, b);
            } else if let Some(st) = start.take() {
                let weight = if lexicon::is_tech_token_keyed(cur_hash, all_letters) { 0.15 } else { 1.0 };
                toks.push(FastTok { start: st, end: idx as u32, hash: cur_hash, weight });
            }
        }
        if let Some(st) = start.take() {
            let weight = if lexicon::is_tech_token_keyed(cur_hash, all_letters) { 0.15 } else { 1.0 };
            toks.push(FastTok { start: st, end: lv.len() as u32, hash: cur_hash, weight });
        }
    } else {
        let lv = unsafe { lower.as_mut_vec() };
        lv.reserve(text.len() + 8);
        let bmp = bmp_table();
        for (idx, c) in text.char_indices() {
            if c == ' ' || c == '\t' || c == '\n' { has_ws = true; }
            if c.is_ascii() {
                let orig = c as u8;
                let b = if orig.is_ascii_uppercase() { orig + 32 } else { orig };
                lv.push(b);
                let alpha = fast_ascii_letter(b);
                if alpha {
                    script_counts[0] += 1;
                    script_total += 1;
                }
                if b == b'_' || b.wrapping_sub(b'0') < 10 || alpha {
                    if start.is_none() {
                        start = Some(lv.len() as u32 - 1);
                        cur_hash = 0xcbf29ce484222325;
                        all_letters = true;
                    }
                    if !alpha { all_letters = false; }
                    fast_hash_byte(&mut cur_hash, b);
                } else if let Some(st) = start.take() {
                    let weight = if lexicon::is_tech_token_keyed(cur_hash, all_letters) { 0.15 } else { 1.0 };
                    toks.push(FastTok { start: st, end: lv.len() as u32 - 1, hash: cur_hash, weight });
                }
            } else {
                let cu = c as u32;
                let (alpha, numeric, lowercase, expand, low, scr) = if cu <= 0xFFFF {
                    let e = bmp[cu as usize];
                    let f = e & 0xF;
                    ((f & BMP_ALPHA) != 0, (f & BMP_NUMERIC) != 0, (f & BMP_LOWERCASE) != 0, (f & BMP_EXPAND) != 0, (e >> 4) & 0x1FFFFF, ((e >> 25) & 0x1F) as usize)
                } else {
                    let alpha = c.is_alphabetic();
                    let numeric = if alpha { false } else { c.is_numeric() };
                    let lowercase = c.is_lowercase();
                    let mut expand = false;
                    let mut low = cu;
                    if alpha && !lowercase {
                        let mut it = c.to_lowercase();
                        if let Some(first) = it.next() {
                            low = first as u32;
                            if it.next().is_some() { expand = true; }
                        }
                    }
                    (alpha, numeric, lowercase, expand, low, script_of(c))
                };
                if alpha {
                    script_counts[scr] += 1;
                    script_total += 1;
                }
                if alpha || numeric {
                    if start.is_none() {
                        start = Some(lv.len() as u32);
                        cur_hash = 0xcbf29ce484222325;
                        all_letters = true;
                    }
                    if !alpha { all_letters = false; }
                    if numeric || lowercase {
                        let s = &text[idx..idx + c.len_utf8()];
                        lv.extend_from_slice(s.as_bytes());
                        for &b in s.as_bytes() { fast_hash_byte(&mut cur_hash, b); }
                    } else if !expand {
                        let lc = char::from_u32(low).unwrap_or(c);
                        let mut buf = [0u8; 4];
                        let s = lc.encode_utf8(&mut buf);
                        lv.extend_from_slice(s.as_bytes());
                        for &b in s.as_bytes() { fast_hash_byte(&mut cur_hash, b); }
                    } else {
                        for lc in c.to_lowercase() {
                            let mut buf = [0u8; 4];
                            let s = lc.encode_utf8(&mut buf);
                            lv.extend_from_slice(s.as_bytes());
                            for &b in s.as_bytes() { fast_hash_byte(&mut cur_hash, b); }
                        }
                    }
                } else if let Some(st) = start.take() {
                    let weight = if lexicon::is_tech_token_keyed(cur_hash, all_letters) { 0.15 } else { 1.0 };
                    toks.push(FastTok { start: st, end: lv.len() as u32, hash: cur_hash, weight });
                }
            }
        }
        if let Some(st) = start.take() {
            let weight = if lexicon::is_tech_token_keyed(cur_hash, all_letters) { 0.15 } else { 1.0 };
            toks.push(FastTok { start: st, end: lv.len() as u32, hash: cur_hash, weight });
        }
    }
    FastAnalysis { lower, toks, script_counts, script_total, has_ws }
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
    dense_stride: usize,
}

impl SparseLlrModel {
    fn build_dense_entries(&mut self, threshold: usize) {
        let stride = ((self.langs + 15) / 16) * 16;
        let n = self.w * self.h;
        // u24 offsets cap entries at 2^24-1; skip dense re-encoding if it
        // would overflow (e.g. the large Full76 model).
        let mut expanded_len = 0usize;
        for cell in 0..n {
            let a = u24_at(&self.offsets, cell);
            let b = u24_at(&self.offsets, cell + 1);
            let cnt = b - a;
            expanded_len += if cnt >= threshold { stride } else { cnt };
            if expanded_len > 0xFF_FFFF {
                self.dense_stride = 0;
                return;
            }
        }
        let mut new_entries: Vec<u16> = Vec::with_capacity(expanded_len);
        let mut new_offsets: Vec<u8> = Vec::with_capacity((n + 1) * 3);
        push_u24(&mut new_offsets, 0);
        for cell in 0..n {
            let a = u24_at(&self.offsets, cell);
            let b = u24_at(&self.offsets, cell + 1);
            let cnt = b - a;
            if cnt >= threshold {
                let mut block = vec![0u16; stride];
                for &e in &self.entries[a..b] {
                    let lang = (e & 0x7F) as usize;
                    if lang < stride { block[lang] = e >> 7; }
                }
                new_entries.extend_from_slice(&block);
            } else if cnt > 0 {
                new_entries.extend_from_slice(&self.entries[a..b]);
            }
            push_u24(&mut new_offsets, new_entries.len() as u32);
        }
        self.entries = new_entries;
        self.offsets = new_offsets;
        self.dense_stride = stride;
    }

    fn model_bytes(&self) -> usize {
        self.langs * 4 + self.offsets.len() + self.entries.len() * 2
    }

    fn classify_fast(&self, fa: &FastAnalysis, script: &ScriptModel,
                     llr_scale: f32, script_weight: f32) -> [f32; MAX_LANGS] {
        let mut out = [0.0f32; MAX_LANGS];
        if fa.len() == 0 { return out; }
        LLR_SCRATCH.with(|cell| {
            let mut scratch = cell.borrow_mut();
            let scratch = &mut *scratch;
            const SHIFT: u32 = 7;
            const LANG_MASK: u32 = (1 << SHIFT) - 1;
            let mut scores = [0.0f32; MAX_LANGS];
            let mut wsum = 0.0f32;
            let mut bias_scale = 0.0f32;
            let langs = self.langs;
            let off_ptr = self.offsets.as_ptr();
            let ent_ptr = self.entries.as_ptr();
            scratch.ensure_ck_cache(langs, off_ptr as usize, ent_ptr as usize);
            for i in 0..fa.len() {
                let token = fa.token(i);
                let weight = fa.weight(i);
                let mut th = fa.hash(i);
                if th == 0 { th = 1; }
                let cache_idx = (th as usize) & TOK_CACHE_MASK;
                if scratch.ck_keys[cache_idx] == th {
                    let base = cache_idx * langs;
                    if weight == 1.0 {
                        for l in 0..langs { scores[l] += scratch.ck_vecs[base + l]; }
                    } else {
                        for l in 0..langs { scores[l] += weight * scratch.ck_vecs[base + l]; }
                    }
                    bias_scale += weight * self.norm_scale;
                    wsum += weight;
                    continue;
                }
                token_chunk6_features(token, &mut scratch.padded_bytes, &mut scratch.hashes, self.feat_mode);
                if scratch.hashes.is_empty() { continue; }
                let f = scratch.hashes.len() as f32;
                let norm = self.norm_scale / f;
                let base = cache_idx * langs;
                let mut tmp = [0.0f32; MAX_LANGS];
                scratch.cells.clear();
                scratch.starts.clear();
                scratch.ends.clear();
                for &hash in &scratch.hashes {
                    scratch.cells.push(point_hash(hash, self.w, self.h, SALT));
                }
                let nfeat = scratch.cells.len();
                let ent_len = self.entries.len();
                const PF: usize = 8;
                for idx in 0..nfeat {
                    if idx + PF < nfeat {
                        let c = scratch.cells[idx + PF] as usize;
                        prefetch_read(unsafe { off_ptr.add(c * 3) });
                    }
                    let cell = scratch.cells[idx] as usize;
                    let start = u24_at(&self.offsets, cell);
                    if start < ent_len {
                        prefetch_read(unsafe { ent_ptr.add(start) });
                    }
                }
                for idx in 0..nfeat {
                    let cell = scratch.cells[idx] as usize;
                    let start = u24_at(&self.offsets, cell);
                    let end = u24_at(&self.offsets, cell + 1);
                    if self.dense_stride != 0 && end - start == self.dense_stride {
                        let stride = self.dense_stride;
                        let block = &self.entries[start..start + stride];
                        for l in 0..stride {
                            tmp[l] += block[l] as f32;
                        }
                    } else {
                        for &entry in &self.entries[start..end] {
                            let e = entry as u32;
                            let lang = (e & LANG_MASK) as usize;
                            tmp[lang] += (e >> SHIFT) as f32;
                        }
                    }
                }
                scratch.ck_keys[cache_idx] = th;
                for l in 0..langs {
                    let v = tmp[l] as f32 * norm;
                    scratch.ck_vecs[base + l] = v;
                    scores[l] += weight * v;
                }
                bias_scale += weight * self.norm_scale;
                wsum += weight;
            }
            if wsum > 0.0 {
                let inv = 1.0 / wsum;
                let bscale = bias_scale * inv;
                for l in 0..langs {
                    out[l] = scores[l] * inv + self.lang_bias[l] * bscale;
                }
            }
        });
        if (llr_scale - 1.0).abs() > 1e-6 {
            for l in 0..self.langs { out[l] *= llr_scale; }
        }
        script.add_scores_counts(&fa.script_counts, fa.script_total, &mut out, script_weight);
        out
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

#[derive(Clone, Copy)]
enum FreqEntries<'a> {
    One(u8, i8),
    Many(&'a [(u8, i8)]),
}

struct CompactFreq {
    rows: Vec<u8>, // 12 bytes per word: LE u64 hash + LE u32 packed value
    dir: Vec<u32>,
    bucket_shift: u32,
    multi_off: Vec<u32>,
    multi_entries: Vec<(u8, i8)>,
    n_words: usize,
    n_entries: usize,
}

#[inline(always)]
fn row_hash(rows: &[u8], i: usize) -> u64 {
    unsafe { u64::from_le(std::ptr::read_unaligned(rows.as_ptr().add(i * 12) as *const u64)) }
}
#[inline(always)]
fn row_val(rows: &[u8], i: usize) -> u32 {
    unsafe { u32::from_le(std::ptr::read_unaligned(rows.as_ptr().add(i * 12 + 8) as *const u32)) }
}

impl CompactFreq {
    fn from_parts(hashes: Vec<u64>, offsets: Vec<u32>, entries: Vec<(u8, i8)>) -> Self {
        let mut rows: Vec<u8> = Vec::with_capacity(hashes.len() * 12);
        let mut multi_off: Vec<u32> = Vec::new();
        let mut multi_entries: Vec<(u8, i8)> = Vec::new();
        let mut n_words = 0usize;
        let mut n_entries = 0usize;
        for i in 0..hashes.len() {
            let a = offsets[i] as usize;
            let b = offsets[i + 1] as usize;
            let cnt = b - a;
            if cnt == 0 { continue; }
            let h = hashes[i];
            if cnt == 1 {
                let (lang, q) = entries[a];
                let val = lang as u32 | ((q as u8 as u32) << 8);
                rows.extend_from_slice(&h.to_le_bytes());
                rows.extend_from_slice(&val.to_le_bytes());
            } else {
                let mi = multi_off.len();
                multi_off.push(multi_entries.len() as u32);
                multi_entries.extend_from_slice(&entries[a..b]);
                let val = 0x8000_0000u32 | mi as u32;
                rows.extend_from_slice(&h.to_le_bytes());
                rows.extend_from_slice(&val.to_le_bytes());
            }
            n_words += 1;
            n_entries += cnt;
        }
        multi_off.push(multi_entries.len() as u32);
        let bits: u32 = std::env::var("LV_FREQ_BUCKET_BITS").ok().and_then(|s| s.parse().ok()).unwrap_or(18).clamp(8, 24);
        let bcount = 1usize << bits;
        let shift = 64 - bits;
        let mut dir = vec![0u32; bcount + 1];
        let mut pos = 0usize;
        for b in 0..bcount {
            let pref = b as u64;
            while pos < n_words && (row_hash(&rows, pos) >> shift) < pref {
                pos += 1;
            }
            dir[b] = pos as u32;
        }
        dir[bcount] = n_words as u32;
        Self { rows, dir, bucket_shift: shift, multi_off, multi_entries, n_words, n_entries }
    }

    #[inline]
    fn get(&self, h: u64) -> Option<FreqEntries<'_>> {
        if self.n_words == 0 { return None; }
        let (lo, hi) = if self.dir.is_empty() {
            (0usize, self.n_words)
        } else {
            let b = (h >> self.bucket_shift) as usize;
            (self.dir[b] as usize, self.dir[b + 1] as usize)
        };
        let mut l = lo;
        let mut r = hi;
        while l < r {
            let mid = (l + r) >> 1;
            let mh = row_hash(&self.rows, mid);
            if mh < h { l = mid + 1; } else { r = mid; }
        }
        if l >= hi || row_hash(&self.rows, l) != h { return None; }
        let val = row_val(&self.rows, l);
        if val & 0x8000_0000 == 0 {
            Some(FreqEntries::One((val & 0xff) as u8, ((val >> 8) & 0xff) as u8 as i8))
        } else {
            let mi = (val & 0x7fff_ffff) as usize;
            let a = self.multi_off[mi] as usize;
            let b = self.multi_off[mi + 1] as usize;
            Some(FreqEntries::Many(&self.multi_entries[a..b]))
        }
    }
}

static NEXT_FREQ_CACHE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_freq_cache_id() -> u64 {
    NEXT_FREQ_CACHE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

struct WordFreqTable {
    hashes: Vec<u64>,
    offsets: Vec<u32>,
    entries: Vec<(u8, i8)>,
    dir: Vec<u32>,
    bucket_shift: u32,
    compact: Option<CompactFreq>,
    counts: (usize, usize),
    cache_id: u64,
}

impl WordFreqTable {
    fn empty() -> Self {
        Self { hashes: Vec::new(), offsets: vec![0], entries: Vec::new(), dir: Vec::new(), bucket_shift: 0, compact: None, counts: (0, 0), cache_id: next_freq_cache_id() }
    }

    fn from_parts(hashes: Vec<u64>, offsets: Vec<u32>, entries: Vec<(u8, i8)>) -> Self {
        let counts = (hashes.len(), entries.len());
        let cache_id = next_freq_cache_id();
        if !hashes.windows(2).all(|w| w[0] <= w[1]) {
            return Self { hashes, offsets, entries, dir: Vec::new(), bucket_shift: 0, compact: None, counts, cache_id };
        }
        let bits: u32 = std::env::var("LV_FREQ_BUCKET_BITS").ok().and_then(|s| s.parse().ok()).unwrap_or(20).clamp(8, 24);
        let bcount = 1usize << bits;
        let shift = 64 - bits;
        let mut dir = vec![0u32; bcount + 1];
        let n = hashes.len();
        let mut pos = 0usize;
        for b in 0..bcount {
            let pref = b as u64;
            while pos < n && (hashes[pos] >> shift) < pref { pos += 1; }
            dir[b] = pos as u32;
        }
        dir[bcount] = n as u32;
        Self { hashes, offsets, entries, dir, bucket_shift: shift, compact: None, counts, cache_id }
    }

    fn get(&self, h: u64) -> Option<FreqEntries<'_>> {
        if let Some(c) = &self.compact {
            return c.get(h);
        }
        if self.hashes.is_empty() { return None; }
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
                Some(FreqEntries::Many(&self.entries[a..b]))
            }
            Err(_) => None,
        }
    }

    fn into_compact(mut self) -> Self {
        let hashes = std::mem::take(&mut self.hashes);
        let offsets = std::mem::take(&mut self.offsets);
        let entries = std::mem::take(&mut self.entries);
        let compact = CompactFreq::from_parts(hashes, offsets, entries);
        let counts = (compact.n_words, compact.n_entries);
        Self { hashes: Vec::new(), offsets: Vec::new(), entries: Vec::new(), dir: Vec::new(), bucket_shift: 0, compact: Some(compact), counts, cache_id: next_freq_cache_id() }
    }

    fn remap(&self, map: &[u8]) -> Self {
        let mut hashes: Vec<u64> = Vec::new();
        let mut offsets: Vec<u32> = Vec::with_capacity(self.hashes.len() + 1);
        let mut entries: Vec<(u8, i8)> = Vec::with_capacity(self.entries.len());
        offsets.push(0);
        for i in 0..self.hashes.len() {
            let a = self.offsets[i] as usize;
            let b = self.offsets[i + 1] as usize;
            let start = entries.len();
            for &(li, q) in &self.entries[a..b] {
                if let Some(&m) = map.get(li as usize) {
                    if m != 255 { entries.push((m, q)); }
                }
            }
            if entries.len() > start {
                hashes.push(self.hashes[i]);
                offsets.push(entries.len() as u32);
            }
        }
        let compact = CompactFreq::from_parts(hashes, offsets, entries);
        let counts = (compact.n_words, compact.n_entries);
        Self { hashes: Vec::new(), offsets: Vec::new(), entries: Vec::new(), dir: Vec::new(), bucket_shift: 0, compact: Some(compact), counts, cache_id: next_freq_cache_id() }
    }
}

const FREQ_CACHE_SIZE: usize = 16384;
const FREQ_CACHE_MASK: usize = FREQ_CACHE_SIZE - 1;

#[derive(Clone, Copy)]
struct FreqCacheSlot {
    key: u64,
    len: u8,
    entries: [(u8, i8); 8],
}

impl Default for FreqCacheSlot {
    fn default() -> Self {
        Self { key: 0, len: 0, entries: [(0, 0); 8] }
    }
}

enum FreqLook {
    None,
    Inline { len: usize, entries: [(u8, i8); 8] },
    Lookup,
}

struct FreqCache {
    table_id: u64,
    slots: Vec<FreqCacheSlot>,
}

thread_local! {
    static FREQ_CACHE: RefCell<FreqCache> = RefCell::new(FreqCache {
        table_id: 0,
        slots: vec![FreqCacheSlot::default(); FREQ_CACHE_SIZE],
    });
}

#[inline]
fn freq_lookup_cached(table: &WordFreqTable, key: u64) -> FreqLook {
    let key = if key == 0 { 1 } else { key };
    let idx = (key as usize) & FREQ_CACHE_MASK;
    FREQ_CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        if cache.table_id != table.cache_id {
            cache.slots.fill(FreqCacheSlot::default());
            cache.table_id = table.cache_id;
        }
        let slot = &mut cache.slots[idx];
        if slot.key == key {
            let len = slot.len as usize;
            if len == 255 { return FreqLook::Lookup; }
            if len == 0 { return FreqLook::None; }
            let mut entries = [(0u8, 0i8); 8];
            entries[..len].copy_from_slice(&slot.entries[..len]);
            return FreqLook::Inline { len, entries };
        }
        match table.get(key) {
            None => {
                slot.key = key;
                slot.len = 0;
                FreqLook::None
            }
            Some(FreqEntries::One(l, q)) => {
                slot.key = key;
                slot.len = 1;
                slot.entries[0] = (l, q);
                let mut entries = [(0u8, 0i8); 8];
                entries[0] = (l, q);
                FreqLook::Inline { len: 1, entries }
            }
            Some(FreqEntries::Many(es)) if es.len() <= 8 => {
                slot.key = key;
                slot.len = es.len() as u8;
                slot.entries[..es.len()].copy_from_slice(es);
                let mut entries = [(0u8, 0i8); 8];
                entries[..es.len()].copy_from_slice(es);
                FreqLook::Inline { len: es.len(), entries }
            }
            Some(_) => {
                slot.key = key;
                slot.len = 255;
                FreqLook::Lookup
            }
        }
    })
}

#[inline]
fn classify_fast_full(
    sm: &SparseLlrModel,
    script: &ScriptModel,
    freq_table: &WordFreqTable,
    t: &str,
    freq_beta: f32,
    freq_beta_pairs: f32,
    freq_beta_sent: f32,
    aux_scale: f32,
    aux_script: f32,
) -> [f32; MAX_LANGS] {
    let fa = analyze_fast(t);
    let mut sc = sm.classify_fast(&fa, script, aux_scale, aux_script);
    let has_ws = fa.has_ws;
    if !has_ws {
        let owned;
        let key: &str = if fa.len() == 1 {
            fa.token(0)
        } else {
            owned = t.trim().to_lowercase();
            owned.as_str()
        };
        let kh = if fa.len() == 1 { fa.hash(0) } else { freq_word_hash(key) };
        let mut apply = |es: &[(u8, i8)]| {
            let mut q = [-4.0f32; MAX_LANGS];
            for &(li, q8) in es {
                if (li as usize) < sm.langs { q[li as usize] = (q8 as f32) / 127.0 * 4.0; }
            }
            for l in 0..sm.langs { sc[l] += freq_beta * q[l]; }
        };
        match freq_lookup_cached(freq_table, kh) {
            FreqLook::None => {}
            FreqLook::Inline { len, entries } => apply(&entries[..len]),
            FreqLook::Lookup => match freq_table.get(kh) {
                Some(FreqEntries::One(l, q)) => apply(&[(l, q)]),
                Some(FreqEntries::Many(es)) => apply(es),
                None => {}
            },
        }
    } else {
        // Sentence-level frequency reranking is disabled by default (freq_beta_sent == 0.0):
        // skip the frequency table lookups for multi-word sentences entirely.
        if fa.len() > 2 && freq_beta_sent == 0.0 { return sc; }
        let mut sum_q = [0.0f32; MAX_LANGS];
        let mut matched = 0usize;
        let mut apply = |es: &[(u8, i8)]| {
            for &(li, q8) in es {
                if (li as usize) < sm.langs {
                    sum_q[li as usize] += (q8 as f32) / 127.0 * 4.0 + 4.0;
                }
            }
            matched += 1;
        };
        for i in 0..fa.len() {
            let kh = fa.hash(i);
            match freq_lookup_cached(freq_table, kh) {
                FreqLook::None => {}
                FreqLook::Inline { len, entries } => apply(&entries[..len]),
                FreqLook::Lookup => match freq_table.get(kh) {
                    Some(FreqEntries::One(l, q)) => apply(&[(l, q)]),
                    Some(FreqEntries::Many(es)) => apply(es),
                    None => {}
                }
            }
        }
        if matched > 0 && fa.len() > 0 {
            let beta = if fa.len() <= 2 { freq_beta_pairs } else { freq_beta_sent };
            let scale = beta / fa.len() as f32;
            let base = -(matched as f32) * 4.0;
            for l in 0..sm.langs { sc[l] += (sum_q[l] + base) * scale; }
        }
    }
    sc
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
    let sparse = SparseLlrModel { w, h, langs, offsets, entries, lang_bias, word_mult, long_mult, norm_exp, norm_scale, feat_mode, dense_stride: 0 };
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

pub const LANGUAGES_FAST: [&str; 54] = [
    "ar", "az", "be", "bg", "bn", "ca", "cs", "da", "de", "el",
    "en", "es", "et", "eu", "fa", "fi", "fr", "gu", "he", "hi",
    "hr", "hu", "hy", "is", "it", "ja", "ka", "ko", "lt", "lv",
    "mr", "ms", "nb", "nl", "pa", "pl", "pt", "ro", "ru", "sk",
    "sl", "sq", "sr", "sv", "ta", "te", "th", "tl", "tr", "uk",
    "ur", "vi", "yo", "zh",
];

/// Selects one of the bundled artifact sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelVariant {
    /// Full 76-language model (90.0273% zero-shot with default settings).
    Full76,
    /// Smaller 54-language ELDC-overlap model (93.1469% on its subset).
    Fast54,
    /// Ultra-compact 54-language presence-voting byte n-gram model (87.0191% on its subset).
    Tiny54,
}

impl ModelVariant {
    pub fn name(self) -> &'static str {
        match self { ModelVariant::Full76 => "full76", ModelVariant::Fast54 => "fast54", ModelVariant::Tiny54 => "tiny54" }
    }

    pub fn languages(self) -> &'static [&'static str] {
        match self {
            ModelVariant::Full76 => &LANGUAGES,
            ModelVariant::Fast54 | ModelVariant::Tiny54 => &LANGUAGES_FAST,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Detection {
    pub language: &'static str,
    pub score: f32,
    pub confidence: f32,
}

enum ModelBackend {
    Dense { model: LoadedModel, freq: WordFreqTable },
    Tiny(TinyModel),
}

pub struct LanguageDetector {
    backend: ModelBackend,
    languages: &'static [&'static str],
    freq_beta: f32,
    freq_beta_pairs: f32,
    freq_beta_sent: f32,
}

fn remap_freq_for_languages(freq: WordFreqTable, languages: &'static [&'static str]) -> Result<WordFreqTable, String> {
    if languages.len() == LANGUAGES.len() && languages.iter().zip(LANGUAGES.iter()).all(|(a, b)| a == b) {
        return Ok(freq.into_compact());
    }
    let mut map = vec![255u8; LANGUAGES.len()];
    for (si, l) in languages.iter().enumerate() {
        let oi = LANGUAGES.iter().position(|x| x == l)
            .ok_or_else(|| format!("language {l} is not in the full frequency table"))?;
        map[oi] = si as u8;
    }
    Ok(freq.remap(&map))
}

impl LanguageDetector {
    pub fn from_dir(dir: impl AsRef<Path>) -> Result<Self, String> {
        Self::from_dir_variant(dir, ModelVariant::Full76)
    }

    pub fn from_dir_variant(dir: impl AsRef<Path>, variant: ModelVariant) -> Result<Self, String> {
        let d = dir.as_ref();
        let tech = d.join("data/tech_tokens.txt");
        if tech.exists() { let _ = lexicon::load_tech_tokens_from_file(&tech); }
        if variant == ModelVariant::Tiny54 {
            let model = d.join("artifacts/variants/tiny54/model.trz1");
            return Self::from_tiny_path_with_languages(&model, variant.languages());
        }
        let model = match variant {
            ModelVariant::Full76 => d.join("artifacts/model.lvm2.zst"),
            ModelVariant::Fast54 => d.join("artifacts/variants/fast54/model.lvm2.zst"),
            ModelVariant::Tiny54 => unreachable!(),
        };
        let freq = d.join("artifacts/freq_table.lvp2.zst");
        Self::from_paths_with_languages(&model, &freq, variant.languages())
    }

    fn from_tiny_model(model: TinyModel, languages: &'static [&'static str]) -> Result<Self, String> {
        if model.langs() != languages.len() {
            return Err(format!("tiny model has {} languages, expected {}", model.langs(), languages.len()));
        }
        Ok(Self {
            backend: ModelBackend::Tiny(model),
            languages,
            freq_beta: 0.0,
            freq_beta_pairs: 0.0,
            freq_beta_sent: 0.0,
        })
    }

    fn from_tiny_path_with_languages(path: &Path, languages: &'static [&'static str]) -> Result<Self, String> {
        let model = TinyModel::from_path(path)?;
        Self::from_tiny_model(model, languages)
    }

    /// Load a Tiny54 model from an external TRZ1 artifact path (no shared freq table needed).
    pub fn from_tiny_path(path: impl AsRef<Path>) -> Result<Self, String> {
        Self::from_tiny_path_with_languages(path.as_ref(), &LANGUAGES_FAST)
    }

    /// Load Tiny54 from `<dir>/artifacts/variants/tiny54/model.trz1`.
    pub fn from_dir_tiny54(dir: impl AsRef<Path>) -> Result<Self, String> {
        Self::from_dir_variant(dir, ModelVariant::Tiny54)
    }

    fn from_loaded(mut model: LoadedModel, freq: WordFreqTable, languages: &'static [&'static str]) -> Result<Self, String> {
        if model.sparse.langs != languages.len() {
            return Err(format!("model has {} languages, expected {}", model.sparse.langs, languages.len()));
        }
        let chunk = model.sparse.feat_mode & FEAT_CHUNK6 != 0;
        if chunk {
            model.sparse.build_dense_entries(DENSE_THRESHOLD);
        }
        let freq = remap_freq_for_languages(freq, languages)?;
        let (single, pairs, sentences) = if chunk { (30.0, 10.0, 0.0) } else { (12.0, 6.0, 0.25) };
        Ok(Self {
            backend: ModelBackend::Dense { model, freq },
            languages,
            freq_beta: single,
            freq_beta_pairs: pairs,
            freq_beta_sent: sentences,
        })
    }

    /// Load the compressed model and frequency-table artifacts from in-memory bytes.
    /// Both zstd-compressed and raw LVM2/LVP2/LVF2/LVFW buffers are accepted.
    pub fn from_bytes(model_zst: &[u8], freq_zst: &[u8]) -> Result<Self, String> {
        Self::from_bytes_with_languages(model_zst, freq_zst, &LANGUAGES)
    }

    /// Like [`from_bytes`], but for a model whose label order is a subset/reordering of
    /// the full 76-language frequency table. The frequency table is remapped automatically.
    pub fn from_bytes_with_languages(
        model_zst: &[u8],
        freq_zst: &[u8],
        languages: &'static [&'static str],
    ) -> Result<Self, String> {
        let model = load_model_bundle_from_bytes(model_zst)?;
        let freq = load_word_freq_from_bytes(freq_zst)?;
        Self::from_loaded(model, freq, languages)
    }

    /// Load the artifacts embedded in this crate (`bundled` feature, enabled by default).
    #[cfg(feature = "bundled")]
    pub fn new() -> Result<Self, String> {
        Self::new_variant(ModelVariant::Full76)
    }

    /// Load the bundled Tiny54 variant (`bundled` feature).
    #[cfg(feature = "bundled")]
    pub fn new_tiny54() -> Result<Self, String> {
        Self::new_variant(ModelVariant::Tiny54)
    }

    /// Load one of the bundled model variants (`bundled` feature).
    #[cfg(feature = "bundled")]
    pub fn new_variant(variant: ModelVariant) -> Result<Self, String> {
        let _ = lexicon::load_tech_tokens_from_str(include_str!("../data/tech_tokens.txt"));
        if variant == ModelVariant::Tiny54 {
            let bytes: &[u8] = include_bytes!("../artifacts/variants/tiny54/model.trz1");
            let model = TinyModel::from_bytes(bytes)?;
            return Self::from_tiny_model(model, variant.languages());
        }
        let model: &[u8] = match variant {
            ModelVariant::Full76 => include_bytes!("../artifacts/model.lvm2.zst"),
            ModelVariant::Fast54 => include_bytes!("../artifacts/variants/fast54/model.lvm2.zst"),
            ModelVariant::Tiny54 => unreachable!(),
        };
        let freq: &[u8] = include_bytes!("../artifacts/freq_table.lvp2.zst");
        Self::from_bytes_with_languages(model, freq, variant.languages())
    }

    /// Load a Tiny54 model from in-memory TRZ1 bytes (raw artifact or xz streams inside TRZ1).
    pub fn from_tiny_bytes(model: &[u8]) -> Result<Self, String> {
        let model = TinyModel::from_bytes(model)?;
        Self::from_tiny_model(model, &LANGUAGES_FAST)
    }

    pub fn from_paths(model_path: &Path, freq_path: &Path) -> Result<Self, String> {
        Self::from_paths_with_languages(model_path, freq_path, &LANGUAGES)
    }

    pub fn from_paths_variant(model_path: &Path, freq_path: &Path, variant: ModelVariant) -> Result<Self, String> {
        if variant == ModelVariant::Tiny54 {
            return Self::from_tiny_path_with_languages(model_path, variant.languages());
        }
        Self::from_paths_with_languages(model_path, freq_path, variant.languages())
    }

    fn from_paths_with_languages(
        model_path: &Path,
        freq_path: &Path,
        languages: &'static [&'static str],
    ) -> Result<Self, String> {
        let model = load_model_bundle(model_path)?;
        let freq = load_word_freq_table(freq_path)?;
        Self::from_loaded(model, freq, languages)
    }

    pub fn languages(&self) -> &'static [&'static str] {
        self.languages
    }

    /// Override frequency-reranker weights. For fast chunk models the
    /// sentence-level weight defaults to `0.0` (lookups skipped); pass a
    /// non-zero value here to re-enable sentence frequency reranking.
    pub fn with_betas(mut self, single: f32, pairs: f32, sentences: f32) -> Self {
        self.freq_beta = single; self.freq_beta_pairs = pairs; self.freq_beta_sent = sentences; self
    }

    fn raw_scores(&self, t: &str) -> [f32; MAX_LANGS] {
        if t.is_empty() { return [0.0f32; MAX_LANGS]; }
        if let ModelBackend::Tiny(tiny) = &self.backend {
            let mut out = [0.0f32; MAX_LANGS];
            if let Ok(sc) = tiny.raw_scores(t) {
                for i in 0..TINY_LANGS {
                    out[i] = sc[i] as f32;
                }
            }
            return out;
        }
        let ModelBackend::Dense { model, freq } = &self.backend else { unreachable!() };
        let sm = &model.sparse;
        if sm.feat_mode & FEAT_CHUNK6 != 0 {
            return classify_fast_full(
                sm,
                &model.script,
                freq,
                t,
                self.freq_beta,
                self.freq_beta_pairs,
                self.freq_beta_sent,
                model.aux_scale,
                model.aux_script,
            );
        }
        let langs = self.languages.len();
        let algo = &model.algo;
        let script = &model.script;
        let has_ws = t.as_bytes().iter().any(|&b| b == b' ' || b == b'\t' || b == b'\n');
        let mut sc;
        let mut an_opt = None;
        if !t.is_ascii() && t.chars().any(is_cjk) {
            sc = algo.classify(t, script);
        } else {
            let an = analyze(t);
            sc = sm.classify_params_an(&an, script, model.aux_scale, model.aux_script);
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
            if let Some(es) = freq.get(freq_word_hash(key)) {
                let mut q = [-4.0f32; MAX_LANGS];
                match es {
                    FreqEntries::One(li, q8) => {
                        if (li as usize) < langs { q[li as usize] = (q8 as f32) / 127.0 * 4.0; }
                    }
                    FreqEntries::Many(list) => for &(li, q8) in list {
                        if (li as usize) < langs { q[li as usize] = (q8 as f32) / 127.0 * 4.0; }
                    }
                }
                for l in 0..langs { sc[l] += self.freq_beta * q[l]; }
            }
        } else {
            let mut sum_q = [0.0f32; MAX_LANGS];
            let mut matched = 0usize;
            let mut add_entries = |es: FreqEntries| {
                match es {
                    FreqEntries::One(li, q8) => {
                        if (li as usize) < langs {
                            sum_q[li as usize] += (q8 as f32) / 127.0 * 4.0 + 4.0;
                        }
                    }
                    FreqEntries::Many(list) => for &(li, q8) in list {
                        if (li as usize) < langs {
                            sum_q[li as usize] += (q8 as f32) / 127.0 * 4.0 + 4.0;
                        }
                    }
                }
                matched += 1;
            };
            let used_toks = if let Some(an) = &an_opt {
                for i in 0..an.len() {
                    if let Some(es) = freq.get(freq_word_hash(an.token(i))) {
                        add_entries(es);
                    }
                }
                an.len()
            } else {
                let toks = tokenize(t);
                for tok in &toks {
                    if let Some(es) = freq.get(freq_word_hash(tok)) {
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
    pub fn detect_lang(&self, text: &str) -> Option<&'static str> {
        if text.is_empty() { return None; }
        let sc = self.raw_scores(text);
        let langs = self.languages.len();
        let mut best = 0usize;
        let mut best_v = sc[0];
        let mut any = best_v != 0.0;
        for i in 1..langs {
            let v = sc[i];
            any |= v != 0.0;
            if v > best_v { best_v = v; best = i; }
        }
        if !any { return None; }
        Some(self.languages[best])
    }

    pub fn detect(&self, text: &str) -> Option<Detection> {
        if text.is_empty() { return None; }
        let sc = self.raw_scores(text);
        let langs = self.languages.len();
        if sc[..langs].iter().all(|&v| v == 0.0) { return None; }
        let mut best = 0usize;
        let mut best_v = sc[0];
        for i in 1..langs {
            if sc[i] > best_v { best_v = sc[i]; best = i; }
        }
        let exp_sum: f32 = sc[..langs].iter().map(|&v| {
            let d = v - best_v;
            if d > -30.0 { d.exp() } else { 0.0 }
        }).sum();
        Some(Detection {
            language: self.languages[best],
            score: best_v,
            confidence: 1.0 / exp_sum.max(1e-30),
        })
    }

    pub fn detect_all(&self, text: &str) -> Vec<Detection> {
        if text.is_empty() { return Vec::new(); }
        let sc = self.raw_scores(text);
        let langs = self.languages.len();
        if sc[..langs].iter().all(|&v| v == 0.0) { return Vec::new(); }
        let max = sc[..langs].iter().cloned().fold(f32::NEG_INFINITY, f32::max);
        let mut weights = [0.0f32; MAX_LANGS];
        let mut exp_sum = 0.0f32;
        for i in 0..langs {
            let d = sc[i] - max;
            let w = if d > -30.0 { d.exp() } else { 0.0 };
            weights[i] = w;
            exp_sum += w;
        }
        let inv_sum = 1.0 / exp_sum.max(1e-30);
        let mut out: Vec<Detection> = (0..langs).map(|i| Detection {
            language: self.languages[i],
            score: sc[i],
            confidence: weights[i] * inv_sum,
        }).collect();
        out.sort_by(|a, b| b.score.total_cmp(&a.score));
        out
    }

    pub fn scores(&self, text: &str) -> Vec<(&'static str, f32)> {
        let sc = self.raw_scores(text);
        (0..self.languages.len()).map(|i| (self.languages[i], sc[i])).collect()
    }
}
