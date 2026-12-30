// SPDX-License-Identifier: LicenseRef-MITNC-1.1
// Rights-Reserved: TDM reserved under EU 2019/790 Art. 4(3), subject to LICENSE
//! Tiny54 backend: compact presence-voting byte n-gram rules + word-frequency votes.
//!
//! The on-disk artifact is `TRZ1`: a small header followed by five independent
//! xz streams (columnar encoding of the raw `TRM1` rule tables). All model
//! constants (54 languages, max n-gram length 4, top-3 frequency slots) are
//! validated at load time.

use std::cell::RefCell;
use std::fs;
use std::io::Cursor;
use std::path::Path;

pub(crate) const TINY_LANGS: usize = 54;
const TINY_FREQ_MULT: i32 = 8;
const PREFIX_BITS: u8 = 20;

const fn make_norm_table() -> [u8; 256] {
    let mut t = [0u8; 256];
    let mut i = 0usize;
    while i < 256 {
        let b = i as u8;
        let x = if b >= b'A' && b <= b'Z' { b + 32 } else { b };
        let alnum = (x >= b'0' && x <= b'9') || (x >= b'a' && x <= b'z');
        t[i] = if x < 128 && !alnum { 1 } else { x };
        i += 1;
    }
    t
}
const NORM_TABLE: [u8; 256] = make_norm_table();

#[inline]
fn norm_bytes(text: &str, out: &mut Vec<u8>) {
    out.clear();
    out.push(1);
    for &b in text.as_bytes() {
        let x = NORM_TABLE[b as usize];
        if x == 1 {
            if out.last() != Some(&1) {
                out.push(1);
            }
        } else {
            out.push(x);
        }
    }
    if out.last() != Some(&1) {
        out.push(1);
    }
}

#[inline]
fn collect_ngram_keys(bytes: &[u8], out: &mut Vec<u32>) {
    out.clear();
    let n = bytes.len();
    for i in 0..n {
        let rem = n - i;
        if rem >= 4 {
            let w = u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
            out.push(w & 0xFF00_0000);
            out.push(w & 0xFFFF_0000);
            out.push(w & 0xFFFF_FF00);
            out.push(w);
        } else {
            let mut key = 0u32;
            for l in 0..rem {
                key |= (bytes[i + l] as u32) << (24 - 8 * l);
                out.push(key);
            }
        }
    }
    out.sort_unstable();
    out.dedup();
}

#[inline]
fn token_hashes(text: &str, out: &mut Vec<u32>) {
    out.clear();
    let mut h: u32 = 0x811c9dc5;
    let mut len = 0usize;
    for &b in text.as_bytes() {
        let c = NORM_TABLE[b as usize];
        if c == 1 {
            if len > 0 && len <= 40 {
                out.push(h);
            }
            len = 0;
            h = 0x811c9dc5;
        } else {
            len += 1;
            if len <= 40 {
                h ^= c as u32;
                h = h.wrapping_mul(0x01000193);
            }
        }
    }
    if len > 0 && len <= 40 {
        out.push(h);
    }
    out.sort_unstable();
    out.dedup();
}

fn build_prefix(keys: &[u32], bits: u8) -> Vec<u32> {
    let buckets = 1usize << bits;
    let shift = 32 - bits as u32;
    let mut prefix = vec![0u32; buckets + 1];
    for &k in keys {
        prefix[((k >> shift) as usize) + 1] += 1;
    }
    for i in 1..=buckets {
        prefix[i] += prefix[i - 1];
    }
    prefix
}

#[inline(always)]
fn key_start(keys: &[u32], prefix: &[u32], k: u32) -> usize {
    let shift = 32 - PREFIX_BITS as u32;
    let hi = (k >> shift) as usize;
    let mut lo = prefix[hi] as usize;
    let mut up = prefix[hi + 1] as usize;
    while lo < up {
        let mid = (lo + up) >> 1;
        if keys[mid] < k {
            lo = mid + 1;
        } else {
            up = mid;
        }
    }
    lo
}

fn read_uleb(raw: &[u8], off: &mut usize) -> Result<u32, String> {
    let mut v = 0u64;
    let mut shift = 0u32;
    loop {
        if *off >= raw.len() || shift >= 35 {
            return Err("tiny model: truncated uleb128".into());
        }
        let b = raw[*off];
        *off += 1;
        v |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            if v > u32::MAX as u64 {
                return Err("tiny model: uleb128 overflow".into());
            }
            return Ok(v as u32);
        }
        shift += 7;
    }
}

fn read_u32(raw: &[u8], off: &mut usize) -> Result<u32, String> {
    if *off + 4 > raw.len() {
        return Err("tiny model: truncated u32".into());
    }
    let v = u32::from_le_bytes([raw[*off], raw[*off + 1], raw[*off + 2], raw[*off + 3]]);
    *off += 4;
    Ok(v)
}

fn xz_stream(slice: &[u8], source: &str) -> Result<Vec<u8>, String> {
    let mut input = Cursor::new(slice);
    let mut out = Vec::new();
    lzma_rs::xz_decompress(&mut input, &mut out)
        .map_err(|e| format!("{source}: xz stream: {e}"))?;
    Ok(out)
}

pub(crate) struct TinyModel {
    base_keys: Vec<u32>,
    base_meta: Vec<u16>,
    base_prefix: Vec<u32>,
    freq_keys: Vec<u32>,
    freq_entries: Vec<u16>,
    freq_topk: usize,
    freq_prefix: Vec<u32>,
    langs: usize,
}

struct TinyScratch {
    bytes: Vec<u8>,
    keys: Vec<u32>,
    toks: Vec<u32>,
    scores: [i32; TINY_LANGS],
}

impl TinyScratch {
    fn new() -> Self {
        Self {
            bytes: Vec::with_capacity(256),
            keys: Vec::with_capacity(512),
            toks: Vec::with_capacity(64),
            scores: [0i32; TINY_LANGS],
        }
    }
}

thread_local! {
    static TINY_SCRATCH: RefCell<TinyScratch> = RefCell::new(TinyScratch::new());
}

impl TinyModel {
    pub(crate) fn from_path(path: &Path) -> Result<Self, String> {
        let raw = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_bytes(&raw).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub(crate) fn from_bytes(raw: &[u8]) -> Result<Self, String> {
        if raw.len() < 40 {
            return Err("tiny model: truncated header".into());
        }
        if &raw[0..4] != b"TRZ1" {
            return Err("tiny model: bad magic (expected TRZ1)".into());
        }
        let mut off = 4usize;
        let n_base = read_u32(raw, &mut off)? as usize;
        let n_freq = read_u32(raw, &mut off)? as usize;
        let topk = read_u32(raw, &mut off)? as usize;
        let n_streams = read_u32(raw, &mut off)? as usize;
        if n_streams != 5 || topk == 0 || topk > 8 {
            return Err(format!("tiny model: unsupported header (streams={n_streams}, topk={topk})"));
        }
        if n_base == 0 || n_freq == 0 || n_base > 4_000_000 || n_freq > 2_000_000 {
            return Err("tiny model: implausible table sizes".into());
        }
        let mut lens = [0usize; 5];
        for len in lens.iter_mut() {
            *len = read_u32(raw, &mut off)? as usize;
        }
        let mut streams: Vec<&[u8]> = Vec::with_capacity(5);
        for &len in &lens {
            if off + len > raw.len() {
                return Err("tiny model: truncated xz stream".into());
            }
            streams.push(&raw[off..off + len]);
            off += len;
        }
        if off != raw.len() {
            return Err("tiny model: trailing bytes after streams".into());
        }

        // Stream 0: delta-varint unique base keys.
        let s0 = xz_stream(streams[0], "tiny/base-keys")?;
        let mut uoff = 0usize;
        let mut unique_keys: Vec<u32> = Vec::with_capacity(n_base.min(1_000_000));
        let mut prev = 0u32;
        while uoff < s0.len() {
            let d = read_uleb(&s0, &mut uoff)?;
            prev = prev.wrapping_add(d);
            unique_keys.push(prev);
        }
        if unique_keys.is_empty() {
            return Err("tiny model: empty base key table".into());
        }

        // Stream 1: varint run lengths for the base key table.
        let s1 = xz_stream(streams[1], "tiny/base-counts")?;
        let mut coff = 0usize;
        let mut counts: Vec<u32> = Vec::with_capacity(unique_keys.len());
        let mut total = 0usize;
        while coff < s1.len() {
            let c = read_uleb(&s1, &mut coff)?;
            if c == 0 {
                return Err("tiny model: zero base run length".into());
            }
            total = total
                .checked_add(c as usize)
                .ok_or_else(|| "tiny model: base count overflow".to_string())?;
            counts.push(c);
        }
        if counts.len() != unique_keys.len() || total != n_base {
            return Err(format!(
                "tiny model: base table mismatch (runs={}, unique={}, rules={} != {})",
                counts.len(),
                unique_keys.len(),
                total,
                n_base
            ));
        }

        // Stream 2: per-rule lang bytes followed by per-rule weight bytes.
        let s2 = xz_stream(streams[2], "tiny/base-meta")?;
        if s2.len() != n_base * 2 {
            return Err(format!("tiny model: meta length {} != {}", s2.len(), n_base * 2));
        }
        let langs_raw = &s2[..n_base];
        let weights_raw = &s2[n_base..];
        let mut base_keys: Vec<u32> = Vec::with_capacity(n_base);
        let mut base_meta: Vec<u16> = Vec::with_capacity(n_base);
        let mut rule_idx = 0usize;
        for (i, &key) in unique_keys.iter().enumerate() {
            let c = counts[i] as usize;
            for _ in 0..c {
                let lang = langs_raw[rule_idx];
                if lang as usize >= TINY_LANGS {
                    return Err(format!("tiny model: bad language index {lang}"));
                }
                let weight = weights_raw[rule_idx];
                base_keys.push(key);
                base_meta.push(((lang as u16) << 8) | weight as u16);
                rule_idx += 1;
            }
        }
        if rule_idx != n_base {
            return Err("tiny model: base metadata truncated".into());
        }

        // Stream 3: delta-varint frequency word keys.
        let s3 = xz_stream(streams[3], "tiny/freq-keys")?;
        let mut foff = 0usize;
        let mut freq_keys: Vec<u32> = Vec::with_capacity(n_freq);
        let mut fprev = 0u32;
        while foff < s3.len() {
            let d = read_uleb(&s3, &mut foff)?;
            fprev = fprev.wrapping_add(d);
            freq_keys.push(fprev);
        }
        if freq_keys.len() != n_freq {
            return Err(format!("tiny model: freq key count {} != {}", freq_keys.len(), n_freq));
        }
        if freq_keys.windows(2).any(|w| w[0] > w[1]) {
            return Err("tiny model: unsorted freq keys".into());
        }

        // Stream 4: fixed top-k slots per frequency key, u16 LE.
        let s4 = xz_stream(streams[4], "tiny/freq-entries")?;
        let n_entries = n_freq
            .checked_mul(topk)
            .ok_or_else(|| "tiny model: freq entry count overflow".to_string())?;
        if s4.len() != n_entries * 2 {
            return Err(format!("tiny model: freq entries {} != {}", s4.len(), n_entries * 2));
        }
        let mut freq_entries: Vec<u16> = Vec::with_capacity(n_entries);
        for chunk in s4.chunks_exact(2) {
            let e = u16::from_le_bytes([chunk[0], chunk[1]]);
            if e != 0xFFFF && ((e >> 8) as usize) >= TINY_LANGS {
                return Err(format!("tiny model: bad freq language in entry {e:#06x}"));
            }
            freq_entries.push(e);
        }

        let base_prefix = build_prefix(&base_keys, PREFIX_BITS);
        let freq_prefix = build_prefix(&freq_keys, PREFIX_BITS);
        Ok(Self {
            base_keys,
            base_meta,
            base_prefix,
            freq_keys,
            freq_entries,
            freq_topk: topk,
            freq_prefix,
            langs: TINY_LANGS,
        })
    }

    pub(crate) fn langs(&self) -> usize {
        self.langs
    }

    pub(crate) fn raw_scores(&self, text: &str) -> Result<[i32; TINY_LANGS], String> {
        TINY_SCRATCH.with(|cell| {
            let mut scratch = cell.borrow_mut();
            let s = &mut *scratch;
            s.scores.fill(0);
            norm_bytes(text, &mut s.bytes);
            collect_ngram_keys(&s.bytes, &mut s.keys);

            let bkeys = self.base_keys.as_slice();
            let bmeta = self.base_meta.as_slice();
            let bprefix = self.base_prefix.as_slice();
            let bn = bkeys.len();
            for &k in s.keys.iter() {
                let mut p = key_start(bkeys, bprefix, k);
                while p < bn && bkeys[p] == k {
                    let r = bmeta[p];
                    s.scores[(r >> 8) as usize] += (r & 0xff) as i32;
                    p += 1;
                }
            }

            token_hashes(text, &mut s.toks);
            let fkeys = self.freq_keys.as_slice();
            let fentries = self.freq_entries.as_slice();
            let fprefix = self.freq_prefix.as_slice();
            let fn_ = fkeys.len();
            let topk = self.freq_topk;
            for &k in s.toks.iter() {
                let p = key_start(fkeys, fprefix, k);
                if p < fn_ && fkeys[p] == k {
                    let base = p * topk;
                    let mut j = 0usize;
                    while j < topk {
                        let e = fentries[base + j];
                        if e == 0xFFFF {
                            break;
                        }
                        let l = (e >> 8) as usize;
                        let w = (e & 0xff) as u8 as i8 as i32;
                        s.scores[l] += w * TINY_FREQ_MULT;
                        j += 1;
                    }
                }
            }
            Ok(s.scores)
        })
    }
}
