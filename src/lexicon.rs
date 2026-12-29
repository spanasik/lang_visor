use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::hash::Hasher;
use std::path::Path;
use std::sync::OnceLock;

use crate::features::fnv1a;

pub const LEX_BONUS_ALGO: f32 = 5.0;
pub const LEX_BONUS_LLR: f32 = 120.0;
pub const LEX_BONUS_WORD: f32 = 5.0;
pub const TECH_WEIGHT: f32 = 0.15;
pub const FUNCTION_TOKEN_WEIGHT: f32 = 0.25;
pub const INSTRUCTION_LEX_WEIGHT: f32 = 1.0;
pub const FUNCTION_LEX_WEIGHT: f32 = 0.30;

const EN_INSTR: &[&str] = &[
    "make", "add", "build", "show", "plot", "draw", "create", "generate", "load", "save",
    "filter", "calculate", "compute", "remove", "delete", "sort", "rename", "check", "merge",
    "change", "find", "print", "open", "use", "write", "read", "set", "run", "compare", "group",
    "split", "sum", "update", "display", "list", "select", "export", "configure", "enable",
    "connect", "move", "put", "get", "take", "give", "tell", "explain", "help", "sort by",
    "filter by", "turn", "convert", "extract", "append", "insert", "replace", "reset", "clear",
];

const EN_FUNC: &[&str] = &[
    "a", "an", "the", "and", "or", "but", "to", "of", "in", "on", "for", "with", "from", "by",
    "at", "as", "is", "are", "was", "were", "be", "been", "this", "that", "these", "those", "it",
    "its", "we", "you", "i", "they", "can", "could", "would", "should", "will", "please", "want",
    "need", "using", "into", "out", "up", "down", "first", "new", "empty", "missing", "all",
    "each", "where", "when", "which", "what", "how", "why", "who", "row", "rows", "column",
    "columns", "based", "according", "between", "over", "under", "above", "below",
];

const RU_INSTR: &[&str] = &[
    "сделай", "построй", "покажи", "добавь", "загрузи", "сохрани", "отфильтруй", "посчитай",
    "нарисуй", "удали", "отсортируй", "переименуй", "проверь", "объедини", "измени", "создай",
    "найди", "выведи", "открой", "используй", "напиши", "прочитай", "поставь", "запусти",
    "вычисли", "сравни", "сгруппируй", "раздели", "суммируй", "обнови", "сделать", "построить",
    "показать", "добавить", "загрузить", "сохранить", "удалить", "посчитать", "найти",
    "вывести", "открыть", "создать", "проверить", "обновить", "запустить", "нарисовать",
    "настрой", "настроить", "подключи", "подключить", "экспортируй", "экспортировать",
    "перенеси", "перенести", "включи", "включить", "вызови", "вызвать", "примени", "применить",
];

const RU_FUNC: &[&str] = &[
    "и", "в", "во", "не", "что", "он", "на", "я", "с", "со", "как", "а", "то", "все", "она",
    "так", "его", "но", "да", "ты", "к", "у", "же", "вы", "за", "бы", "по", "только", "ее",
    "мне", "было", "вот", "от", "меня", "еще", "нет", "о", "из", "ему", "теперь", "когда",
    "даже", "ну", "вдруг", "ли", "если", "уже", "или", "ни", "быть", "был", "него", "до",
    "вас", "нибудь", "опять", "уж", "вам", "ведь", "там", "потом", "себя", "ничего", "ей",
    "может", "они", "тут", "где", "есть", "надо", "ней", "для", "мы", "тебя", "их", "чем",
    "была", "сам", "чтоб", "без", "будто", "чего", "раз", "тоже", "себе", "под", "будет",
    "ж", "тогда", "кто", "этот", "того", "потому", "этого", "какой", "совсем", "ним", "здесь",
    "этом", "один", "почти", "мой", "тем", "чтобы", "нее", "сейчас", "были", "куда", "зачем",
    "всех", "никогда", "можно", "при", "наконец", "два", "об", "другой", "хоть", "после", "над",
    "больше", "тот", "через", "эти", "нас", "про", "всего", "них", "какая", "много", "разве",
    "три", "эту", "моя", "впрочем", "хорошо", "свою", "этой", "перед", "иногда", "лучше", "чуть",
    "том", "нельзя", "такой", "им", "более", "всегда", "конечно", "всю", "между", "пожалуйста",
    "нужно", "дай", "это", "эта", "эти", "этих", "этим", "который", "которая", "которые",
];

const PL_INSTR: &[&str] = &[
    "zrób", "zbuduj", "pokaż", "dodaj", "wczytaj", "zapisz", "odfiltruj", "oblicz", "narysuj",
    "usuń", "posortuj", "zmień", "zmień nazwę", "sprawdź", "połącz", "utwórz", "znajdź",
    "wypisz", "otwórz", "użyj", "napisz", "przeczytaj", "ustaw", "uruchom", "policz", "porównaj",
    "pogrupuj", "podziel", "zsumuj", "zaktualizuj", "wywołaj", "skonfiguruj", "włącz", "podłącz",
    "wyeksportuj", "przenieś", "ustaw", "przekształć", "konwertuj", "dodaj", "pokaż", "zrób",
];

const PL_FUNC: &[&str] = &[
    "i", "w", "we", "na", "nie", "z", "ze", "do", "od", "po", "za", "o", "a", "ale", "lub",
    "oraz", "jak", "co", "gdzie", "kto", "to", "jest", "są", "był", "była", "było", "być", "dla",
    "przez", "przy", "nad", "pod", "przed", "między", "tym", "ten", "ta", "te", "tego", "tej",
    "tych", "się", "już", "jeszcze", "tylko", "tak", "czy", "możesz", "proszę", "chcę", "mi",
    "mnie", "ci", "go", "jej", "ich", "jego", "nas", "was", "który", "która", "które", "którego",
    "której", "których", "gdy", "jeśli", "bo", "więc", "też", "dopiero", "tutaj", "tam", "teraz",
    "puste", "pusty", "nowy", "nową", "nowa", "pierwsze", "według", "top",
];

struct FnvHasher(u64);

impl Default for FnvHasher {
    fn default() -> Self {
        Self(0xcbf29ce484222325)
    }
}

impl Hasher for FnvHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= b as u64;
            self.0 = self.0.wrapping_mul(0x100000001b3);
        }
    }
}

/// Compact open-addressed table: token FNV64 -> 2-bit flag per language
/// (0 = absent, 1 = function word, 2 = instruction word).
/// ~10 KB total, resident in L1/L2; lookup hashes token bytes once.
struct LexTable {
    keys: Vec<u64>,
    flags: Vec<u8>,
    mask: usize,
}

impl LexTable {
    fn build() -> Self {
        let sources: [(usize, &[&str], &[&str], bool); 3] = [
            (0, EN_INSTR, EN_FUNC, false),
            (1, RU_INSTR, RU_FUNC, false),
            (2, PL_INSTR, PL_FUNC, true),
        ];
        let mut raw: HashMap<u64, u8> = HashMap::new();
        for (lang, instr, func, fold) in sources {
            let shift = (lang * 2) as u8;
            for (words, code) in [(instr, 2u8), (func, 1u8)] {
                for &w in words {
                    let lower = w.to_lowercase();
                    let mut keys = vec![fnv1a(lower.as_bytes()) | 1];
                    if fold {
                        keys.push(fnv1a(fold_pl(&lower).as_bytes()) | 1);
                    }
                    for key in keys {
                        let entry = raw.entry(key).or_insert(0);
                        let old = (*entry >> shift) & 3;
                        if code > old {
                            *entry = (*entry & !(3 << shift)) | (code << shift);
                        }
                    }
                }
            }
        }
        let cap = (raw.len() * 2 + 1).next_power_of_two();
        let mut keys = vec![0u64; cap];
        let mut flags = vec![0u8; cap];
        let mask = cap - 1;
        for (key, value) in raw {
            let mut i = (key as usize) & mask;
            while keys[i] != 0 && keys[i] != key {
                i = (i + 1) & mask;
            }
            keys[i] = key;
            flags[i] = value;
        }
        Self { keys, flags, mask }
    }

    #[inline(always)]
    fn lookup(&self, key: u64) -> u8 {
        let key = key | 1;
        let mut i = (key as usize) & self.mask;
        loop {
            let k = self.keys[i];
            if k == key {
                return self.flags[i];
            }
            if k == 0 {
                return 0;
            }
            i = (i + 1) & self.mask;
        }
    }
}

fn lex_table() -> &'static LexTable {
    static TABLE: OnceLock<LexTable> = OnceLock::new();
    TABLE.get_or_init(LexTable::build)
}

/// Sorted FNV64 hashes of configured domain/tech tokens.
struct TechTable {
    hashes: Vec<u64>,
    bits: [u64; 16],
}

static TECH_TOKENS: OnceLock<TechTable> = OnceLock::new();

/// Domain/tech token vocabulary is configuration, not source code:
/// load it from an external file (one token per line, `#` comments allowed).
pub fn load_tech_tokens_from_file(path: &Path) -> Result<usize, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    load_tech_tokens_from_str(&raw)
}

pub fn load_tech_tokens_from_str(raw: &str) -> Result<usize, String> {
    let mut hashes: Vec<u64> = raw
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| fnv1a(line.to_lowercase().as_bytes()) | 1)
        .collect();
    hashes.sort_unstable();
    hashes.dedup();
    let count = hashes.len();
    let mut bits = [0u64; 16];
    for &h in &hashes {
        let i = (h as usize) & 1023;
        bits[i >> 6] |= 1u64 << (i & 63);
    }
    TECH_TOKENS
        .set(TechTable { hashes, bits })
        .map_err(|_| "tech token vocabulary already initialized".to_string())?;
    Ok(count)
}

fn fold_pl(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'ą' => 'a', 'ć' => 'c', 'ę' => 'e', 'ł' => 'l', 'ń' => 'n', 'ó' => 'o',
            'ś' => 's', 'ź' => 'z', 'ż' => 'z',
            other => other,
        })
        .collect()
}

#[inline(always)]
fn is_ascii_letter(b: u8) -> bool {
    (b | 0x20).wrapping_sub(b'a') < 26
}

#[inline(always)]
fn is_ascii_token_byte(b: u8) -> bool {
    b == b'_' || b.wrapping_sub(b'0') < 10 || is_ascii_letter(b)
}

#[inline(always)]
fn structurally_tech(token: &str) -> bool {
    if token.is_ascii() {
        token.bytes().any(|b| !is_ascii_letter(b))
    } else {
        token.chars().any(|c| !c.is_alphabetic())
    }
}

#[inline]
pub fn is_tech_token(token: &str) -> bool {
    if structurally_tech(token) {
        return true;
    }
    let key = fnv1a(token.as_bytes()) | 1;
    TECH_TOKENS
        .get()
        .is_some_and(|table| table.hashes.binary_search(&key).is_ok())
}

#[inline(always)]
pub fn is_tech_token_hashed(token: &str, key: u64) -> bool {
    if structurally_tech(token) {
        return true;
    }
    TECH_TOKENS
        .get()
        .is_some_and(|table| table.hashes.binary_search(&(key | 1)).is_ok())
}

/// Same as `is_tech_token_hashed`, but `all_letters` is precomputed by the
/// tokenizer (all chars are ASCII letters / Unicode alphabetic). Skips the
/// repeated token scan and rejects non-tech hashes with a 1024-bit filter.
#[inline(always)]
pub fn is_tech_token_keyed(key: u64, all_letters: bool) -> bool {
    if !all_letters {
        return true;
    }
    let k = key | 1;
    let Some(table) = TECH_TOKENS.get() else { return false; };
    let bit = (k as usize) & 1023;
    if (table.bits[bit >> 6] >> (bit & 63)) & 1 == 0 {
        return false;
    }
    table.hashes.binary_search(&k).is_ok()
}

/// One token in the lowercase arena: byte range + 2-bit weight class,
/// packed into 8 bytes so the token list stays L1-friendly.
#[derive(Clone, Copy)]
pub struct LexToken {
    start: u32,
    end_kind: u32,
}

const KIND_TECH: u32 = 0;
const KIND_FUNCTION: u32 = 1;
const KIND_NORMAL: u32 = 2;
const END_MASK: u32 = (1 << 30) - 1;

impl LexToken {
    #[inline(always)]
    fn new(start: u32, end: u32, kind: u32) -> Self {
        Self { start, end_kind: (end & END_MASK) | (kind << 30) }
    }
    #[inline(always)]
    fn end(self) -> u32 {
        self.end_kind & END_MASK
    }
    #[inline(always)]
    fn kind(self) -> u32 {
        self.end_kind >> 30
    }
}

thread_local! {
    /// Reusable buffers for `LexAnalysis` (per thread, bounded pool).
    static LEX_POOL: RefCell<Vec<(String, Vec<LexToken>)>> = const { RefCell::new(Vec::new()) };
}
const LEX_POOL_MAX: usize = 8;

/// Fused lowercase tokenization + lexicon analysis: one lowercase arena,
/// one Vec<LexToken> (8 bytes/token), no per-token String allocation.
pub struct LexAnalysis {
    pub lower: String,
    pub tokens: Vec<LexToken>,
    pub total_weight: f32,
    pub normal_weight: f32,
    pub lex_share: [f32; 3],
    pub script_counts: [u32; crate::SCRIPT_COUNT],
    pub script_total: u32,
}

impl Drop for LexAnalysis {
    fn drop(&mut self) {
        let lower = std::mem::take(&mut self.lower);
        let tokens = std::mem::take(&mut self.tokens);
        let _ = LEX_POOL.try_with(|pool| {
            if let Ok(mut pool) = pool.try_borrow_mut() {
                if pool.len() < LEX_POOL_MAX {
                    pool.push((lower, tokens));
                }
            }
        });
    }
}

impl LexAnalysis {
    #[inline]
    pub fn len(&self) -> usize {
        self.tokens.len()
    }

    #[inline]
    pub fn token(&self, i: usize) -> &str {
        let t = self.tokens[i];
        &self.lower[t.start as usize..t.end() as usize]
    }

    #[inline]
    pub fn weight(&self, i: usize) -> f32 {
        match self.tokens[i].kind() {
            KIND_TECH => TECH_WEIGHT,
            KIND_FUNCTION => FUNCTION_TOKEN_WEIGHT,
            _ => 1.0,
        }
    }

    pub fn all_tech_or_empty(&self) -> bool {
        if self.tokens.is_empty() {
            return true;
        }
        if self.normal_weight > 0.0 {
            return false;
        }
        self.tokens.len() > 1
            || self.tokens.iter().any(|t| {
                self.lower[t.start as usize..t.end() as usize]
                    .chars()
                    .any(|c| !c.is_alphabetic())
            })
    }
}

#[inline(always)]
fn hash_byte(h: &mut u64, b: u8) {
    *h ^= b as u64;
    *h = h.wrapping_mul(0x100000001b3);
}

#[inline]
fn process_token(
    hash: u64,
    structural: bool,
    table: &LexTable,
    tokens: &mut Vec<LexToken>,
    start: u32,
    end: u32,
    total_weight: &mut f32,
    normal_weight: &mut f32,
    raw: &mut [f32; 3],
) {
    let tech = structural
        || TECH_TOKENS.get().is_some_and(|t| t.hashes.binary_search(&(hash | 1)).is_ok());
    let flags = if tech { 0 } else { table.lookup(hash) };
    let mut is_instruction = false;
    let mut has_lex = false;
    if flags != 0 {
        has_lex = true;
        for lang in 0..3 {
            match (flags >> (2 * lang)) & 3 {
                2 => {
                    is_instruction = true;
                    raw[lang] += INSTRUCTION_LEX_WEIGHT;
                }
                1 => {
                    raw[lang] += FUNCTION_LEX_WEIGHT;
                }
                _ => {}
            }
        }
    }
    let kind = if tech {
        KIND_TECH
    } else if has_lex && !is_instruction {
        KIND_FUNCTION
    } else {
        KIND_NORMAL
    };
    let weight = match kind {
        KIND_TECH => TECH_WEIGHT,
        KIND_FUNCTION => FUNCTION_TOKEN_WEIGHT,
        _ => 1.0,
    };
    tokens.push(LexToken::new(start, end, kind));
    *total_weight += weight;
    if !tech {
        *normal_weight += weight;
    }
}

pub fn analyze(text: &str) -> LexAnalysis {
    let _p = crate::prof::scope("lexicon::analyze");
    let cap = text.len() / 4 + 4;
    let (mut lower, mut tokens) = LEX_POOL
        .try_with(|pool| pool.borrow_mut().pop())
        .ok()
        .flatten()
        .unwrap_or_else(|| (String::new(), Vec::new()));
    lower.clear();
    tokens.clear();
    lower.reserve(text.len());
    tokens.reserve(cap);
    let mut total_weight = 0.0f32;
    let mut normal_weight = 0.0f32;
    let mut raw = [0.0f32; 3];
    let mut script_counts = [0u32; crate::SCRIPT_COUNT];
    let mut script_total = 0u32;
    let table = lex_table();
    let mut start: Option<u32> = None;
    let mut cur_hash = 0u64;
    let mut cur_structural = false;
    if text.is_ascii() {
        // Fast path for ASCII: one memcpy + ASCII lowercase, then a byte scan.
        lower.push_str(text);
        lower.make_ascii_lowercase();
        for (idx, &b) in lower.as_bytes().iter().enumerate() {
            if is_ascii_letter(b) {
                script_counts[0] += 1;
                script_total += 1;
            }
            if is_ascii_token_byte(b) {
                if start.is_none() {
                    start = Some(idx as u32);
                    cur_hash = 0xcbf29ce484222325;
                    cur_structural = false;
                }
                hash_byte(&mut cur_hash, b);
                if !is_ascii_letter(b) {
                    cur_structural = true;
                }
            } else if let Some(s) = start.take() {
                process_token(
                    cur_hash,
                    cur_structural,
                    table,
                    &mut tokens,
                    s,
                    idx as u32,
                    &mut total_weight,
                    &mut normal_weight,
                    &mut raw,
                );
            }
        }
        if let Some(s) = start.take() {
            let e = lower.len() as u32;
            process_token(
                cur_hash,
                cur_structural,
                table,
                &mut tokens,
                s,
                e,
                &mut total_weight,
                &mut normal_weight,
                &mut raw,
            );
        }
    } else {
        for c in text.chars().chain(std::iter::once(' ')) {
            if c.is_alphabetic() {
                script_counts[crate::script_of(c)] += 1;
                script_total += 1;
            }
            let is_token = if c.is_ascii() {
                c == '_' || c.is_ascii_alphanumeric()
            } else {
                c == '_' || c.is_alphanumeric()
            };
            if is_token {
                if start.is_none() {
                    start = Some(lower.len() as u32);
                    cur_hash = 0xcbf29ce484222325;
                    cur_structural = false;
                }
                if c == '_' {
                    lower.push('_');
                    hash_byte(&mut cur_hash, b'_');
                    cur_structural = true;
                } else if c.is_ascii() {
                    let lc = c.to_ascii_lowercase();
                    lower.push(lc);
                    hash_byte(&mut cur_hash, lc as u8);
                    if !lc.is_ascii_alphabetic() {
                        cur_structural = true;
                    }
                } else if c.is_lowercase() || c.is_numeric() {
                    lower.push(c);
                    let mut buf = [0u8; 4];
                    for &b in c.encode_utf8(&mut buf).as_bytes() {
                        hash_byte(&mut cur_hash, b);
                    }
                    if !c.is_alphabetic() {
                        cur_structural = true;
                    }
                } else {
                    for lc in c.to_lowercase() {
                        lower.push(lc);
                        let mut buf = [0u8; 4];
                        for &b in lc.encode_utf8(&mut buf).as_bytes() {
                            hash_byte(&mut cur_hash, b);
                        }
                        if !lc.is_alphabetic() {
                            cur_structural = true;
                        }
                    }
                }
            } else if let Some(s) = start.take() {
                let e = lower.len() as u32;
                process_token(
                    cur_hash,
                    cur_structural,
                    table,
                    &mut tokens,
                    s,
                    e,
                    &mut total_weight,
                    &mut normal_weight,
                    &mut raw,
                );
            }
        }
    }
    let mut lex_share = [0.0f32; 3];
    if total_weight > 0.0 {
        for lang in 0..3 {
            lex_share[lang] = raw[lang] / total_weight;
        }
    }
    LexAnalysis { lower, tokens, total_weight, normal_weight, lex_share, script_counts, script_total }
}
