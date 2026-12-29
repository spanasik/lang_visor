pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

#[inline(always)]
pub fn hash_tagged_bytes(tag: u8, bytes: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    h ^= tag as u64;
    h = h.wrapping_mul(0x100000001b3);
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn hash_tagged(tag: u8, chars: &[char]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    h ^= tag as u64;
    h = h.wrapping_mul(0x100000001b3);
    for &c in chars {
        h ^= c as u32 as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn hash_special(s: &str) -> u64 {
    let mut bytes = Vec::with_capacity(1 + s.len());
    bytes.push(0xFF);
    bytes.extend_from_slice(s.as_bytes());
    fnv1a(&bytes)
}

pub fn is_cyrillic(c: char) -> bool {
    matches!(c as u32, 0x0400..=0x04FF)
}

pub fn is_polish_diacritic(c: char) -> bool {
    matches!(c, 'ą' | 'ć' | 'ę' | 'ł' | 'ń' | 'ó' | 'ś' | 'ź' | 'ż')
}

#[derive(Default, Clone, Copy)]
pub struct ScriptStats {
    pub cyrillic: usize,
    pub latin: usize,
    pub polish_diacritics: usize,
    pub total_letters: usize,
}

pub fn script_stats(text: &str) -> ScriptStats {
    let mut s = ScriptStats::default();
    for c in text.chars() {
        if c.is_alphabetic() {
            s.total_letters += 1;
        }
        if is_cyrillic(c) {
            s.cyrillic += 1;
        } else if c.is_ascii_alphabetic() || (c.is_alphabetic() && !is_cyrillic(c)) {
            s.latin += 1;
        }
        if is_polish_diacritic(c) {
            s.polish_diacritics += 1;
        }
    }
    s
}

/// Hashed feature extractor shared by all bitmap methods.
/// Features: word tokens, char 2..4-grams with word boundary sentinels, plus script/diacritic flags.
pub fn feature_hashes(text: &str) -> Vec<u64> {
    let _p = crate::prof::scope("features::feature_hashes");
    let lower = text.to_lowercase();
    let mut out = Vec::with_capacity(lower.len() / 2 + 8);
    let mut word: Vec<char> = Vec::with_capacity(32);
    let mut padded: Vec<char> = Vec::with_capacity(40);
    let flush = |word: &mut Vec<char>, padded: &mut Vec<char>, out: &mut Vec<u64>| {
        if word.is_empty() {
            return;
        }
        if word.len() >= 2 {
            out.push(hash_tagged(1, word));
        }
        padded.clear();
        padded.push('^');
        padded.extend_from_slice(word);
        padded.push('$');
        for n in 2..=4usize {
            if padded.len() >= n {
                for w in padded.windows(n) {
                    out.push(hash_tagged(n as u8 + 1, w));
                }
            }
        }
        word.clear();
    };
    for c in lower.chars() {
        if c.is_alphanumeric() {
            word.push(c);
        } else {
            flush(&mut word, &mut padded, &mut out);
        }
    }
    flush(&mut word, &mut padded, &mut out);
    let st = script_stats(&lower);
    if st.cyrillic >= 1 {
        out.push(hash_special("script:cyr"));
    }
    if st.latin >= 1 {
        out.push(hash_special("script:lat"));
    }
    if st.polish_diacritics >= 1 {
        out.push(hash_special("diac:pl"));
    }
    out
}

/// Lowercased tokens preserving internal underscores (identifiers stay one token).
/// Single pass: no full-string lowercase allocation and no per-token regex/split.
pub fn tokenize(text: &str) -> Vec<String> {
    let _p = crate::prof::scope("features::tokenize");
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        if c == '_' {
            cur.push('_');
        } else if c.is_alphanumeric() {
            for lc in c.to_lowercase() {
                cur.push(lc);
            }
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn word_token_hash(token: &str) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    h ^= 1u64;
    h = h.wrapping_mul(0x100000001b3);
    for c in token.chars() {
        h ^= c as u32 as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Append token features (word token + char 2..4 grams) using reusable buffers.
/// `token` must already be lowercase (as produced by `tokenize` / `analyze`).
pub fn word_feature_hashes_into(token: &str, padded: &mut Vec<char>, out: &mut Vec<u64>) {
    out.clear();
    padded.clear();
    padded.push('^');
    let start = 1usize;
    for c in token.chars() {
        padded.push(c);
    }
    let end = padded.len();
    if end.saturating_sub(start) >= 2 {
        out.push(hash_tagged(1, &padded[start..end]));
    }
    padded.push('$');
    for n in 2..=4usize {
        if padded.len() >= n {
            for w in padded.windows(n) {
                out.push(hash_tagged(n as u8 + 1, w));
            }
        }
    }
}

/// Features for one token only (word token + char 2..4 grams with boundaries).
pub fn word_feature_hashes(token: &str) -> Vec<u64> {
    let lower = token.to_lowercase();
    let mut padded = Vec::with_capacity(lower.len() + 2);
    let mut out = Vec::with_capacity(lower.len() * 3 + 4);
    word_feature_hashes_into(&lower, &mut padded, &mut out);
    out
}

/// Append char 3-gram hashes for one already-lowercase token using reusable buffers.
pub fn char_trigram_hashes_into(token: &str, padded: &mut Vec<char>, out: &mut Vec<u64>) {
    out.clear();
    padded.clear();
    padded.push('^');
    for c in token.chars() {
        padded.push(c);
    }
    padded.push('$');
    if padded.len() >= 3 {
        for w in padded.windows(3) {
            out.push(hash_tagged(3, w));
        }
    }
}

/// Only char 3-grams hashed (for compact log-likelihood tables).
pub fn char_trigram_hashes(text: &str) -> Vec<u64> {
    let lower = text.to_lowercase();
    let mut out = Vec::new();
    let mut word: Vec<char> = Vec::new();
    let mut padded: Vec<char> = Vec::new();
    let flush = |word: &mut Vec<char>, padded: &mut Vec<char>, out: &mut Vec<u64>| {
        if word.is_empty() {
            return;
        }
        padded.clear();
        padded.push('^');
        padded.extend_from_slice(word);
        padded.push('$');
        if padded.len() >= 3 {
            for w in padded.windows(3) {
                out.push(hash_tagged(3, w));
            }
        }
        word.clear();
    };
    for c in lower.chars() {
        if c.is_alphanumeric() {
            word.push(c);
        } else {
            flush(&mut word, &mut padded, &mut out);
        }
    }
    flush(&mut word, &mut padded, &mut out);
    out
}

/// Fast 32-bit FNV-1a-style hash for a char trigram (used by token_algo).
#[inline(always)]
pub fn trigram_hash_u32(chars: &[char]) -> u32 {
    let mut h = 0x811c9dc5u32 ^ 3u32;
    for &c in chars {
        h ^= c as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h
}

/// Same trigram hash as `trigram_hash_u32`, over all words of a text.
pub fn char_trigram_hashes_u32(text: &str) -> Vec<u32> {
    let lower = text.to_lowercase();
    let mut out = Vec::new();
    let mut word: Vec<char> = Vec::new();
    let mut padded: Vec<char> = Vec::new();
    let flush = |word: &mut Vec<char>, padded: &mut Vec<char>, out: &mut Vec<u32>| {
        if word.is_empty() {
            return;
        }
        padded.clear();
        padded.push('^');
        padded.extend_from_slice(word);
        padded.push('$');
        if padded.len() >= 3 {
            for w in padded.windows(3) {
                out.push(trigram_hash_u32(w));
            }
        }
        word.clear();
    };
    for c in lower.chars() {
        if c.is_alphanumeric() {
            word.push(c);
        } else {
            flush(&mut word, &mut padded, &mut out);
        }
    }
    flush(&mut word, &mut padded, &mut out);
    out
}

pub fn mix64(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D049BB133111EB);
    x ^ (x >> 31)
}

#[inline(always)]
pub fn point_hash_masked(hash: u64, x_mask: usize, y_mask: usize, w_shift: u32, salt: u64) -> u32 {
    let a = mix64(hash ^ salt);
    let b = mix64(hash ^ salt.wrapping_add(0x9E3779B97F4A7C15));
    let x = (a as usize) & x_mask;
    let y = (b as usize) & y_mask;
    ((y << w_shift) | x) as u32
}

#[inline(always)]
pub fn point_hash(hash: u64, w: usize, h: usize, salt: u64) -> u32 {
    let a = mix64(hash ^ salt);
    let b = mix64(hash ^ salt.wrapping_add(0x9E3779B97F4A7C15));
    let x = if w.is_power_of_two() { (a as usize) & (w - 1) } else { (a % w as u64) as usize };
    let y = if h.is_power_of_two() { (b as usize) & (h - 1) } else { (b % h as u64) as usize };
    (y * w + x) as u32
}
