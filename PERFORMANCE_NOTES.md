# lang_visor — заметки об оптимизации рантайма (v0.0.5 → v0.0.8)

Короткий журнал наблюдений и решений по ускорению Fast54/Full76 без изменения
обучающих данных и артефактов моделей, плюс отдельный сверхкомпактный backend
Tiny54 в v0.0.8.

## Методика

- Машина: Windows x86_64, AMD Ryzen 9 5950X (3.4 GHz), single-threaded.
- `Fast54`: 54-язычный ELDC-срез, 159 781 строка.
- `Tiny54`: тот же 54-язычный срез, 159 781 строка (v0.0.8).
- `Full76`: полный тест, 224 583 строки.
- Время — `detect()` с softmax confidence (как в `examples/eval.rs`), если не
  указано иное; отдельные прогоны шумят на ±5–15%, поэтому сравнивались
  чередующиеся прогоны/медианы.
- Артефакты (`model.lvm2.zst`, `freq_table.lvp2.zst`) не менялись ни в v0.0.6,
  ни в v0.0.7; Tiny54 — отдельный артефакт `variants/tiny54/model.trz1`.

## Сводка результатов

| Версия | Модель | Accuracy | Mean | p50 / p95 / p99 | Total | WS / Private |
|---|---|---:|---:|---|---:|---|
| v0.0.5 | Full76 | 90.0567% | 6.9 µs | 1.8 / 28.9 / 48.9 µs | 1.555 s | 98.3 / 101.1 MB |
| v0.0.6 (`e1d7329`) | Full76 | 90.0273% | 5.1 µs | 1.3 / 21.4 / 33.1 µs | 1.148 s | 90.2 / 94.4 MB |
| v0.0.7 (`9a9eada`) | Full76 | 90.0273% | 4.3 µs | 1.2 / 17.7 / 27.2 µs | 0.962 s | 90.5 / 95.2 MB |
| v0.0.5 | Fast54 | 93.1876% | 4.1 µs | 1.3 / 15.9 / 32.1 µs | 0.662 s | 90.7 / 75.1 MB |
| v0.0.6 (`e1d7329`) | Fast54 | 93.1469% | 1.9 µs | 0.8 / 6.4 / 9.4 µs | 0.306 s | 52.5 / 54.6 MB |
| v0.0.7 (`9a9eada`) | Fast54 | 93.1469% | 1.5 µs | 0.7 / 5.0 / 7.5 µs | 0.245 s | 53.1 / 55.3 MB |
| v0.0.8 | Tiny54 | 87.0191% | 5.5 µs | 2.2 / 19.1 / 25.1 µs | 0.886 s | 16.3 / 13.6 MB |

Дополнительно для v0.0.8 (Tiny54):

- Disk: **985,896 B** (0.94 MiB / 0.986 MB; xz payload 985,856 B + 40 B header),
  standalone — shared `freq_table.lvp2.zst` не используется.
- Load ≈ **58–60 ms**; peak WS/private ≈ 19.9 / 18.1 MB; throughput ≈ 180k rows/s.
- Accuracy по бакетам: single 74.2825%, pairs 88.8908%, sentences 97.8432%.
- Runtime: 369 209 base-правил (max-n=4, веса квантованы шагом 4, affix×3
  запечён в весах) + 155 000 freq-ключей × top-3; таблицы 3.77 MB, два
  20-битных prefix-индекса 8.39 MB. Модель читается из 5 независимых xz-потоков
  через `lzma-rs`; токенизация/нормализация — ASCII-lowercase + boundary 0x01,
  presence-only голосование по уникальным n-граммам документа.
- Замеры: 3 последовательных прогона `examples/eval` на 159 781 строке
  (`tiny54`), медианы; память — `examples/mem tiny54` + опрос Psapi.

Дополнительно для v0.0.7:

- Fast54 throughput ≈ **652k rows/s**, load ≈ 280–300 ms (включая remap),
  peak WS ≈ 163 MB.
- Full76 throughput ≈ **233k rows/s**, load ≈ 340–360 ms, peak WS ≈ 155 MB.
- `detect_lang()` и `detect()` теперь практически одинаковы по времени:
  softmax больше не добавляет ~1.6 µs.

Accuracy по бакетам не изменилась между v0.0.6 и v0.0.7:

- Fast54: 93.1469% overall; single 85.2774 / pairs 94.9117 / sentences 99.2208.
- Full76: 90.0273% overall; single 81.1143 / pairs 91.7961 / sentences 97.0226.

## Что дало ускорение

### v0.0.6 (`e1d7329`)

1. **Одно-проходный `analyze_fast` + BMP-таблица.**
   - Исходный Unicode-путь оказался главным сюрпризом: на Fast54 после первых
     замеров не-ASCII разбор занимал ~68% времени (`c.is_alphabetic()`,
     `is_numeric()`, `is_lowercase()`, `to_lowercase()`, повторные проходы).
   - ASCII-путь: lowercase + токенизация + script + `has_ws` за один проход.
   - Unicode-путь: ASCII-быстрый путь внутри не-ASCII строк; для BMP-символов
     предвычисленная таблица на 65 536 `u32` (alpha/numeric/lowercase/expand,
     lowercase-символ и script в старших битах). Сборка таблицы ~2 мс.
   - `has_ws` и `all_letters` считаются прямо в анализаторе.

2. **Tech-токены.**
   - 1024-битный фильтр перед binary search по 65 хешам;
   - `all_letters` передаётся из токенизатора, повторное сканирование токена
     убрано (`lexicon::is_tech_token_keyed`).

3. **LLR miss-путь (`classify_fast`).**
   - временный `[f32; MAX_LANGS]` на стеке вместо RMW в 3.5 MB `ck_vecs`;
   - `adj` копится без умножения на `norm` на каждом entry, `norm` применяется
     один раз при writeback;
   - ветка `weight == 1.0` без лишнего умножения;
   - убраны `starts/ends` Vec — offsets перечитываются во втором проходе.

4. **`CompactFreq`.**
   - 12-байтовые отсортированные строки `hash + packed value`;
   - 91.8% ключей имеют один entry — он хранится прямо в строке; multi-entry
     уходят в `multi_off`/`multi_entries`;
   - убрана цепочка `dir → binary search → offsets → entries` для single-entry;
   - bucket bits по умолчанию 18; старые массивы после remap освобождаются.
   - Fast54 steady memory упал примерно с 90.7/75.1 до 52.5/54.6 MB WS/private.

5. **Sentence-frequency reranker отключён по умолчанию.**
   - `freq_beta_sent = 0.0` для chunk-моделей; при `fa.len() > 2` и
     `freq_beta_sent == 0.0` freq-lookup для предложений пропускаются целиком.
   - Цена: Fast54 −0.041 п.п. (93.1876 → 93.1469), Full76 −0.029 п.п.
     (90.0567 → 90.0273); выигрыш ~20–25% на Fast54.
   - `with_betas(..., sentences > 0)` возвращает старое поведение; env-ручки нет.

### v0.0.7 (`9a9eada`)

1. **Dense LLR-блоки (портативные).**
   - Ячейки с `cnt >= 16` при загрузке перекодируются в блоки `u16` с шагом
     `round_up(langs, 16)` (Fast54: 64, Full76: 80), слот = язык, значение =
     `adj`, 0 = absent.
   - Sparse-ячейки остаются packed `(adj << 7) | lang`; dense определяется по
     `end - start == dense_stride`.
   - Обновление — обычный скалярный Rust-цикл фиксированной длины; LLVM
     авто-векторизует его в NEON на aarch64 и SSE/AVX на x86_64. Никаких
     x86-only intrinsics.
   - Для Full76 развёртывание не помещается в u24 offsets (13.6M entries близко
     к 16.7M), поэтому dense автоматически отключается guard-ом; Full76
     ускорился за счёт softmax clamp.
   - T=16 лучше T=8: 0.241 s против 0.254 s (медиана Fast54).

2. **Softmax clamp в `detect()` / `detect_all()`.**
   - `exp()` считается только для `v - best > -30.0`, остальное 0
     (exp(-30) ≈ 9e-14; влияние на confidence пренебрежимо).
   - Убран медленный путь libm для больших отрицательных аргументов.
   - В `detect_all()` exp считается один раз, а не дважды.

## Что пробовали и отбросили

- **Прореживание frequency-table по `|q|`** (8..96): обрушивает точность до
  88–90% на single/pairs; редкие слова — основной сигнал для OOV.
- **Prune LLR entries по `adj`**: `adj>=180` даёт всего ~3% скорости за −0.05 п.п.;
  дальше хуже.
- **Cap токенов LLR** (8..48): заметная потеря точности (например, 16 токенов —
  93.0805% на Fast54).
- **Retrain с single-mix `point_hash` + packed feature keys**: 93.1663%
  (−0.022 п.п.), выигрыша по скорости не дало — вычисление cells не bottleneck.
- **Retrain grid=512**: 93.0142% (−0.174 п.п.), entries уменьшились незначительно.
- **Inline LLR cells (8 байт)**: медленнее (0.425 c против 0.383 c) из-за
  overflow-веток и плотных hot-ячеек.
- **Integer-накопление `tmp`**: медленнее f32 raw-накопления.
- **`LV_FREQ_BUCKET_BITS` sweep**: 14/16 хуже, 17–19 примерно равны; 8 без
  open addressing — плохая идея.
- **Token-cache размер**: 4k медленнее 16k; большие размеры не дали выигрыша;
  freq-cache 16k.
- **Prefetch sweep PF 2..32**: 2/8 близки, оставлено 8.
- **AVX2/intrinsics** — сознательно не внедрялись: нужна переносимость на
  macOS M (Apple Silicon).

## Где остался ресурс (оценка companion по rdtsc на e1d7329)

- LLR ~70% времени (entries-scan ~34% всего), analyze ~14%, freq ~12%,
  script ~1%.
- Token-cache hit: ALL 64%, single 6.7%, pairs 30.9%, sentences 59.7%.
- Freq: single 29%, pairs 26% времени до v0.0.7; после v0.0.7 Fast54 freq
  остаётся заметной на single/pairs.
- Потенциальные, но не внедрённые идеи:
  - open addressing 8B slots + прореженный по per-language rank freq-артефакт
    (ожидание −8–10% ALL, WS 52 → 25–30 MB, но нужен отдельный артефакт и
    проверка accuracy, порог ≤0.05 п.п.);
  - SIMD/табличный токенайзер для non-ASCII (только с переобучением/риском);
  - параллелизм по строкам — только throughput, latency не меняет;
  - `detect_lang` без token-cache записи для single (hit 6.7%) — небольшой
    выигрыш на single.

## Переносимость

- В оптимизированных путях нет архитектурных intrinsics; dense-цикл и softmax
  чисто скалярные/авто-векторизуемые.
- `prefetch_read` имеет `#[cfg(target_arch = "x86_64")]` и пустой fallback для
  остальных архитектур (включая aarch64); на Apple Silicon это безопасно.
- Проверочная сборка/тесты в сессии: Windows x86_64 (`cargo test --release`,
  4 passed). На реальном M-процессоре не запускалось; код использует только
  переносимые конструкции Rust (Tiny54 xz-декодер `lzma-rs` тоже pure Rust).
