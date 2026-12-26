# 11. Speed and technology for a citation picker

Research date: 2026-10-19. Scope: the technology that makes a citation picker fast and reliable. Competitors are covered in other files. Where Ibis is mentioned, this describes `main` as read on this date (read-only): `crates/ibis-core/src/search.rs`, `apps/desktop/src-tauri/src/library.rs`, ADRs 0004/0006/0007/0010/0012, `scripts/smoke-budgets.json` and `docs/testing.md`.

Anything not checked against a primary source is marked **unverified**.

---

## 0. Summary

**Overall verdict.** Ibis's architecture is sound and close to what the fastest launchers do. It keeps one long-lived process with the index in memory, and it hides the window between uses instead of destroying it. Rust does the matching, and citeproc-js handles CSL formatting. Ibis already avoids the common mistakes: no debounce on typing, stale responses are dropped, refresh happens in the background and the old results stay usable meanwhile, sources are read-only, and file watching is careful. The gaps are narrower:

1. **The search core scans everything on every keystroke.** It allocates per record, sorts every match and cannot be cancelled. That is fine at 10k records and too slow at 100k (measurements below).
2. **There is no budget for what users actually feel.** Nothing measures shortcut-to-painted-window time, keystroke-to-results time, or memory while hidden, on release builds.
3. **Unicode folding misses common European letters.** A few changes would make it more precise for other scripts.
4. **There is no forgiveness and no learning.** Typo tolerance and recency/frequency ranking are missing.

### Measured baseline (this research, synthetic data, release build)

I ran the existing ignored test `owned_index_100000_reference_measurement` plus a small out-of-tree benchmark that calls `ibis_core::search::OwnedIndex`. The benchmark used deterministic synthetic records: 3 authors, a 10-word title, 4 keywords, a container, a DOI and an optional 180-word abstract. It ran on a 4-vCPU Xeon at 2.8 GHz, single-threaded as the code is, 20 results requested, and timed the `search()` call only, with no IPC or rendering.

| Library | Query type | Time per `search()` |
|---|---|---|
| 100k, short fields (repo test) | "research" (all match) | ~40 ms |
| 100k, short fields (repo test) | no match / exact key | ~5 ms |
| 10k + abstracts | 1–2 characters ("k", "ka") | **11–13 ms** |
| 10k + abstracts | 4+ characters, multi-term | 2–8 ms |
| 10k + abstracts | no match ("zzzz") | 5.5 ms |
| 100k, no abstracts | 1–2 characters | **100–120 ms** |
| 100k, no abstracts | 6+ characters | ~13 ms |
| 100k + abstracts | 1–2 characters | **135–165 ms** |
| 100k + abstracts | typical 6+ characters | ~40 ms |
| 100k + abstracts | no match | ~70 ms |

| Library | Index build (normalize all fields) | Peak RSS of benchmark process |
|---|---|---|
| 10k + abstracts | 0.42 s | 49 MiB |
| 100k + abstracts | 4.6 s | 464 MiB (≈4.7 KiB per record) |

What the numbers show:

- The first one or two keystrokes are the slowest. Almost every record matches, so all of them are scored, a `Vec` is allocated for each, and all of them are sorted. `starts_word()` also allocates a `format!` string per field per term per record.
- Abstracts multiply the cost of a scan by about 3 and dominate memory.
- The desktop `search` command holds the library `Mutex` for the whole search, and queries that are no longer needed still run to completion (`apps/desktop/src-tauri/src/library.rs` around line 728). With fast typing, searches queue behind each other. At 100k records with abstracts, the last keystroke's results could arrive several hundred ms late. This is **inferred from the code, not measured in the app**. PowerToys Command Palette fixed exactly this pattern in 0.95 by cancelling earlier searches, and its search latency dropped from 633 ms to 113 ms for some queries ([PowerToys 0.95 blog](https://devblogs.microsoft.com/commandline/powertoys-0-95-is-here-new-light-switch-utility-faster-command-palette-and-peek-with-spacebar/)).

### Technology summary

| Area | Best-in-class option(s) | Licence | Fit for Ibis now | Verdict |
|---|---|---|---|---|
| Substring/keyword scan | Current code + `memchr::memmem` + top-k + cancellation | memchr: MIT/Unlicense (already in `Cargo.lock`) | High | **Keep; optimise** |
| Fuzzy subsequence (fzf-style) | `nucleo-matcher` 0.3.1 (Helix) | MPL-2.0 (allowed by `deny.toml`) | Medium (citation-key field only) | Adopt-rethought, later |
| SIMD typo-tolerant fuzzy | `frizbee` 0.13.0 (blink.cmp) | MIT | Low–medium (no accent folding; byte-based) | Watch |
| Full-text engine | `tantivy` | MIT | Low for ≤100k records; overkill | Skip for 0.x/1.0 |
| Typo tolerance | Damerau-Levenshtein via FST + Levenshtein automaton (Meilisearch/milli) or bounded edit distance on terms | — | Medium as a fallback tier | Adopt-rethought |
| Persistent index | SQLite FTS5 trigram (ADR 0010 plan) | Public domain | Only if cold-start or memory budgets fail | Defer; measure first |
| CJK | Substring matching (current) beats dictionary segmenters for this use | — | High | **Keep** |
| Unicode folding | NFKD + mark stripping (current) + explicit letter table | — | Has gaps (Ł, Ø, æ, œ, ı; Indic marks) | Fix |
| Frecency ranking | zoxide/Alfred-style local usage store | — | High value, low cost | Adopt (needs a persisted-format decision) |
| Window show latency | Hidden pre-rendered window (Raycast) | — | Ibis already hides instead of destroying | Keep; add warm-render and measurement |
| Zotero DB reading | Copy db+wal+shm while Zotero is closed, verify, open the copy | — | ADR 0006 already says this | Keep; add verification steps |
| File watching | `notify` 8.2 on parent directory + debounce + stable reads | CC0/MIT | Already robust | **Keep** |
| CSL engine | citeproc-js (Zotero build) | CPAL/AGPL dual | ADR 0007 is right | **Keep** |
| Clipboard multi-format | Native per-OS writes (text + HTML + RTF together) | — | The Tauri plugin has only text or HTML+alt | Change when formatted citations land |

---

## 1. In-memory search and fuzzy matching in Rust

### 1.1 Current Ibis approach (baseline)
- **What it does.** It linearly scans 8 pre-normalized fields per record. Each query term must be a substring of some field. The score is the best field weight, doubled for a match at a word start, plus large bonuses for an exact citation key (+2000), exact key text (+1000) or exact title (+500). Ties break on newer year, then record id. It reports which fields matched (`search.rs`).
- **Strengths.**
  - Predictable, explainable and needs no dependencies. It works for every script without segmentation.
  - Year is matched as a whole token, so "202" does not match years.
  - The tests cover accents, all-terms-must-match and exact-key-first.
- **Weaknesses.**
  - O(N × fields × terms) per keystroke with no early exit. Allocations sit in the hot loop: `format!` inside `starts_word`, a `Vec` per hit, and `to_lowercase` of the key per record.
  - Every match is fully sorted.
  - There is no cancellation and no narrowing (reusing the previous result set when the query only got longer).
  - There is no fuzzy or typo match.

### 1.2 nucleo / nucleo-matcher (Helix editor)
- **What it is.** An fzf-compatible fuzzy matcher. It uses Smith-Waterman with affine gaps and fzf's scoring. Prefilters use `memchr`, ASCII is stored as bytes, and very long items fall back to a greedy O(N) matcher. It segments graphemes up front and matches on the first codepoint of each grapheme.
- **Speed.** On the Linux kernel source tree it averaged 2.3 ms against skim's 17.4 ms, "often around six times faster" than skim. In a 3-million-item screencast, fzf showed ~1 s of lag where nucleo showed almost none. The author labels the benchmarks work in progress. ([docs.rs nucleo 0.5.0](https://docs.rs/crate/nucleo/latest))
- **Architecture.**
  - The `nucleo` worker matches on a background threadpool and exposes a snapshot of the last complete match. It "never block[s] the main UI thread (beyond a user provided timeout)".
  - It supports lock-free streaming injection of items. ([docs.rs nucleo](https://docs.rs/nucleo/latest/nucleo/))
  - The high-level crate "will likely see a few minor API changes". `nucleo-matcher` is "finished".
- **Licence and version.** MPL-2.0, `nucleo-matcher` 0.3.1. It supports `^` anchors via `Pattern::parse`, with `Normalization::Smart` and `CaseMatching::Ignore` ([docs.rs nucleo-matcher](https://docs.rs/nucleo-matcher)). The extent of its built-in normalization beyond Latin is **unverified**.
- **Fit.** Subsequence fuzzy matching is excellent for paths and citation keys. On prose it is poor: "smth" matches most abstracts. Use it only on the `citekey` field (e.g. `vaswani17att` → `vaswani2017attention`), or as a separate ranking signal. The worker/snapshot/timeout pattern is worth copying even without the crate.

### 1.3 skim / fuzzy-matcher (`SkimMatcherV2`)
- An older Rust fzf-alike. The nucleo author says skim's bonus system and case insensitivity "work only for ASCII" ([docs.rs nucleo](https://docs.rs/crate/nucleo/latest)), and nucleo is about 6× faster. **Skip.**

### 1.4 frizbee (blink.cmp)
- **What it is.** A SIMD Smith-Waterman with affine gaps, run row-parallel. It supports insertions, deletions and substitutions, which gives typo tolerance with a `max_typos` cap. A prefilter drops haystacks that cannot match, and it uses u8 scoring when the maximum score is below 256.
- **Speed and bindings.** It claims to be about 4× faster than nucleo with typo resistance off, and about 20× faster on Unicode. It has C/C++/Python/WASM bindings. ([github.com/saghen/frizbee](https://github.com/saghen/frizbee))
- **Licence and version.** MIT; 0.13.0 released 2026-08-13 ([docs.rs](https://docs.rs/crate/frizbee/latest)).
- **Limits.** It matches UTF-8 bytes with **no normalization**: it "won't match 'a' against 'á'". It skips case variants that change byte length (İ, ß). Ibis would have to pre-fold both sides itself, which it already does.
- **Fit.** It is attractive if Ibis ever wants typo-tolerant fuzzy matching on short fields at scale. It is young and moves fast (13 minor versions). **Watch.**

### 1.5 tantivy
- **What it is.** A Lucene-like full-text engine with BM25, an mmap directory and "tiny startup time (<10ms)". It indexes incrementally with `commit()`, and readers must reload to see changes. Documents are immutable, so an update is delete plus re-add.
- **Languages and licence.** CJK needs third-party tokenizers (jieba, lindera). MIT. ([github.com/quickwit-oss/tantivy](https://github.com/quickwit-oss/tantivy))
- **Fit.** It is built for millions of documents and on-disk segments. For ≤100k short records, a well-written in-memory scan is as fast or faster, explains matches more simply and adds no dependency weight. Substring matching inside tokens, which CJK needs and so does a citation key prefix such as "vasw", is not its native model. **Skip for 0.x/1.0.** Reconsider only if Ibis indexes full texts or annotations.

### 1.6 milli / Meilisearch core and `fst`
- **What it is.** Meilisearch stores all terms in one FST, builds a Levenshtein automaton from each query word, and intersects the two in one streaming pass. It uses Damerau-Levenshtein, so a transposition counts as 1. Prefix matching and typo correction run together on the last word. Typo count is a strict ranking rule, not a blended score. ([Meilisearch typo internals](https://meilisearch.com/docs/resources/internals/typo_tolerance))
- **Fit.** `milli` is a whole engine (LMDB, charabia, heavy dependencies), so **skip it as a dependency**. The **ideas** are worth adopting: the word-length thresholds, the first-letter penalty, prefix plus typo on the last word, and typos as a separate ranking tier. Standalone `fst` and `levenshtein_automata` (tantivy's) are small MIT crates if a term dictionary is ever needed. **Unverified** whether they are still actively maintained.

### 1.7 Sublime-style / fzf scoring
- fzf v2 scoring constants:
  - match 16, gap start −3, gap extension −1
  - word boundary +8, camelCase/digit +7, after whitespace +10, after a delimiter +9
  - first character ×2, consecutive match minimum +4
- The positional bonus is cancelled once the gap reaches about 8 characters. v2 is O(nm) when a match exists, and v1 is greedy O(n). ([fzf algo.go](https://fossies.org/linux/fzf/src/algo/algo.go))
- Ibis's "word start ×2" is a coarse version of the boundary bonus, which is right for prose. Copy the **consecutive/prefix bonus** idea for citation keys.
- fzf keeps a chunk cache keyed by query and merges locally sorted chunks. 0.71 reworked threading for load balancing (21.95 → 17.47 ms on a 1.4M-line benchmark) and cut cache memory per entry by 86× ([fzf v0.71.0 notes](https://newreleases.io/project/github/junegunn/fzf/release/v0.71.0); [fzf-lib](https://pkg.go.dev/github.com/reinhrst/fzf-lib)). The fzf-lib port's author says up to 100k strings "should have a performance that will work for updating-the-results-while-typing".

---

## 2. Typo tolerance

- **Evidence for when it helps.** Typos matter most for long names typed from memory, such as "Kahnemann" or "Tversy", and for transliterated names ("Tchaikovsky"/"Tschaikowsky"). Typo tolerance on 1–4 character terms mostly adds noise. That is why Meilisearch allows 0 typos for 1–4 characters, 1 for 5–8 and 2 for 9 or more, and charges 2 for a first-letter typo ([Meilisearch](https://meilisearch.com/docs/resources/internals/typo_tolerance)).
- **What Ibis needs.** Explainability (ADR 0010) means a typo match must say so, e.g. "matched author ≈ 'Kahneman'".
- **Recommended design (no new dependency).**
  - Run exact substring matching first, as now.
  - Only if fewer than about 5 results come back, run a **fallback tier** against a term dictionary (all distinct normalized words of title, author and key, held in memory). Use bounded Damerau-Levenshtein with Meilisearch's thresholds and an exact first character.
  - Rank the fallback strictly below exact matches and label it "approximate".
  - The dictionary for 100k records is small. For an exact-first fallback, a linear pass with early-exit bounded edit distance is likely enough. **Measure before adding `fst`.**

---

## 3. CJK, other scripts and Unicode folding

### 3.1 Segmentation
- Dictionary segmenters add large data and binary size: jieba for Chinese, lindera IPADIC for Japanese and ko-dic for Korean, all used by charabia, Meilisearch's tokenizer. charabia also has pinyin conversion, Thai segmentation and Arabic normalizations ([charabia README, mirror](https://github.com/wyilio/charabia)). The exact binary-size cost is **unverified**; dictionaries are typically several MB or more.
- SQLite FTS5's `unicode61` treats a run of CJK ideographs as **one token**, so a word inside the run does not match. The `trigram` tokenizer fixes that but **matches nothing for queries under 3 characters**, which is fatal for 2-character Chinese words such as 研究. It does support `remove_diacritics` ([sqlite.org/fts5](https://www.sqlite.org/fts5.html)).
- **Conclusion.** For a picker over ≤100k short records, Ibis's **substring scan is the right CJK strategy**: it needs no dictionary and handles 1–2 character queries. This is a real advantage over an FTS5 move. If ADR 0010's planned FTS5 index is ever built, it needs a substring fallback for queries shorter than 3 characters.

### 3.2 Folding gaps found in Ibis's `normalize()` (probed on this date)

| Input | Output | Problem |
|---|---|---|
| `Łódź` | `łodz` | "lodz" does **not** find Łódź (Ł has no decomposition) |
| `Ørsted` | `ørsted` | "orsted" does not match |
| `æther`, `Œuvre` | `æther`, `œuvre` | "aether", "oeuvre" do not match |
| `ı` (Turkish dotless i) | `ı` | "i" does not match |
| `काम` (Hindi) | `कम` | the vowel sign (Mc) is stripped, so different words collide (lower precision) |
| `がくしゅう` | `かくしゅう` | the dakuten is stripped (lower precision; mostly acceptable) |
| `ガクシュウ` vs `がくしゅう` | different | katakana and hiragana are not folded |
| `學習` vs `学习` | different | traditional and simplified Chinese are not folded |
| `Ｆｕｌｌ`, `ﬁnance`, `İstanbul`, `Straße` | `full`, `finance`, `istanbul`, `strasse` | correct |

Recommended fixes:
- Add an explicit fold table for Latin letters without decompositions: ł→l, ø→o, đ→d, ħ→h, ı→i, æ→ae, œ→oe, þ→th, ŋ→n. This is a recall bug for Polish, Nordic, Turkish and Croatian names, which a citation picker sees constantly.
- Strip combining marks only when the base character is Latin, Greek or Cyrillic. charabia restricts mark removal by script in a similar way.
- Fold katakana to hiragana with a fixed offset (U+30A1–U+30F6 → −0x60).
- Traditional/simplified Chinese folding needs a mapping table (OpenCC-style data). That is a P3 with a data dependency, so do it later.
- All of these are pure ibis-core changes. Each needs a failing test first, per AGENTS.md.

---

## 4. Ranking with recency and frequency (frecency)

- **zoxide.** The score is multiplied by 4 if the item was used within the hour, 2 within the day, ½ within the week and ¼ otherwise. Total scores age by rescaling to about 90% of a cap, and items below 1 are dropped ([zoxide wiki](https://github.com/ajeetdsouza/zoxide/wiki/Algorithm)).
- **Alfred.** It learns over a 4-week rolling window and latches results to specific queries: picking Calculator for "c" makes it top for "c" but not for "ca". It falls back to macOS "Last Used" metadata ([Alfred KB](https://alfredapp.com/help/kb/understanding-result-ordering)).
- **For a citation picker.** Researchers cite the same 20–50 works over and over within a paper. Frecency, plus "cited in this session", is likely the single biggest *perceived* speed gain: the right result shows up at 1–2 keystrokes, or at 0 when the query is empty. Today an empty query returns nothing.
- **Design.**
  - Store per `RecordId` (source plus native key, per AGENTS.md): use count, last-used time, and an optional query→record latch. Keep it local, in the app's data directory. It is never written to the library.
  - Apply it as a bounded tiebreak or boost *within* a match tier, so it never outranks an exact key or title match. The UI must say "frequently used" so that ranking stays explainable.
  - When the query is empty, show recent citations.
- **Needs an ADR?** It is a **new persisted data format** and arguably privacy-relevant (it records which works were cited), so per AGENTS.md "persisted data formats" yes, or fold it into the settings-format ADR (0016/0018). It also needs a "Clear history" control and a `PRIVACY.md` line.

---

## 5. Incremental indexing and keeping results fresh

**Current state.**
- *BibTeX:* the watcher coalesces changes and requires two identical reads, then a full re-parse and a full `OwnedIndex::new`. At 10k records with abstracts the index build is about 0.4 s in release, which is fine. At 100k it is about 4.6 s.
- *Zotero local API:* every summon does a cheap check using the library version (`since=`). **Any** change re-reads the whole library page by page and rebuilds the index. The old index stays live until the new one swaps in. That is good stale-while-revalidate behaviour.

**Recommendations, by impact.**
1. **Zotero delta updates.** `since=` already returns the changed item keys. Fetch only those items, plus deletions from the `deleted?since=` endpoint, and upsert them into the index. This needs `OwnedIndex::upsert/remove` (a `HashMap<RecordId, slot>`). It turns a multi-second rescan of a large library into milliseconds. Large libraries are common, and Zotero changes often, e.g. during PDF imports. Fall back to a full scan on `server_id` change or any inconsistency, as now.
2. **Keep the index behind an `Arc` swapped atomically.** Use `RwLock<Arc<OwnedIndex>>`, cloning the `Arc` and then releasing the lock, or `arc-swap`, which would be a new dependency. Searches then never block loading and loading never blocks searches.
3. **Lazy abstract normalization.** Index abstracts in a second pass after the main fields are searchable. Keyword search should not wait for the 3× cost of abstracts.
4. A persistent index (FTS5 or a serialized snapshot) would only help **cold start**: the first summon after login with Zotero closed. Measure cold start-to-searchable on a real 10k library before deciding. ADR 0010 already reserves this.

---

## 6. Show-window latency: Tauri 2 vs native

- **Raycast 2.0 (2026).** It is the closest analogue: native host (Swift/AppKit; C#/WPF on Windows), one shared React UI in the **system WebView**, and a Rust indexer. Its tricks for instant show:
  - The launcher window stays ordered front but invisible (`alphaValue = 0`) with occlusion detection disabled, so WebKit keeps rendering.
  - It renders in a `requestAnimationFrame` just before showing, and waits for `_doAfterNextPresentationUpdate` so the WebView has drawn before the window becomes visible.
  - The WebView stays at its expanded size, and the emoji font is pre-warmed.
  - Rarely used windows are torn down more aggressively in v2, at the cost of a short cold-open delay.
  - Memory with the window hidden: about 350–450 MB total, of which WebContent is 120–200 MB. An empty WebView is about 50 MB. ([Raycast deep dive](https://raycast.com/blog/a-technical-deep-dive-into-the-new-raycast))
- **Ibis today.** One process with a hidden, not destroyed, window (ADR 0012). On macOS the window is an NSPanel. `show_picker` unminimizes, places, shows, focuses, emits `picker:shown`, and starts a background Zotero check. This is the right shape.
- **A risk Ibis does not handle yet: background throttling.**
  - Tauri's `background_throttling` docs: "browsers use a suspend policy that will throttle timers and even unload the whole tab (view) to free resources after roughly 5 minutes when a view became minimized or hidden."
  - The policy can be configured on **macOS 14+** only. On Linux and Windows it is "Unsupported. Workarounds like a pending WebLock transaction might suffice." ([tauri-runtime docs](https://docs.rs/tauri-runtime/2.10.0/tauri_runtime/webview/struct.WebviewAttributes.html); [wry PR #1445](https://github.com/tauri-apps/wry/pull/1445))
  - Ibis sets no such policy (grep found none). So **the first summon after more than 5 minutes hidden may be slower than a summon right after use**, and a citeproc-js worker in the WebView may be throttled or suspended too.
  - This is exactly the case the smoke tests do not measure, because they summon immediately. Measure "summon after 10 minutes idle" on all three OSes. Then consider `backgroundThrottling: "disabled"` on macOS and the WebLock workaround elsewhere, *weighed against idle CPU wakeups*.
- **WebView2 cold start.** One report saw 7–8 s for the first display after a cold start, caused by creating the user-data folder. Microsoft measured about 2 s on its own machine. Microsoft also said there is "no good way" to change cold-start behaviour; its suggested mitigations were a smaller disk cache and checking proxy settings ([Microsoft Q&A](https://learn.microsoft.com/en-us/answers/questions/1185053/msedgewebview2-show-slowly-first-time-in-cold-star)). Implication: always pre-create the hidden window at login. Ibis does this.
- **Stale frame on show.** If the previous query and results remain in the DOM, the first painted frame shows old results. Raycast renders the reset state *before* showing. **Unverified** how Ibis's UI resets on show: it focuses the search box after `picker:shown`. Reset or select-all the query on hide, not on show.
- **PowerToys Command Palette.**
  - 0.93 used AOT compilation and lazy loading: window load went from about 1,457 to about 910 ms, built-in extension load from about 847 to about 247 ms, and the memory spike from about 193 to about 161 MB. These figures come from secondary reporting ([WindowsForum](https://windowsforum.com/windows-news.4/powertoys-0-93-command-palette-goes-lightning-fast-with-aot-and-lazy-loading.403046/)).
  - 0.95 added search cancellation and result caps ([MS blog](https://devblogs.microsoft.com/commandline/powertoys-0-95-is-here-new-light-switch-utility-faster-command-palette-and-peek-with-spacebar/)).
- **Perception thresholds.**
  - 0.1 s feels instantaneous ([NN/g](https://www.nngroup.com/videos/3-response-time-limits-interaction-design/)).
  - Web INP counts ≤200 ms as "good" ([web.dev INP](https://web.dev/articles/inp)). That is too lax for a launcher. Aim for one or two frames (≤16–33 ms) of compute per keystroke, and ≤100 ms from shortcut to an interactive window.

---

## 7. Memory footprint

- **Webviews.** Tauri on WebKit (macOS/Linux) can use *more* memory than Electron. In tauri#5889, Ubuntu showed 125 MB USS / 185 MB PSS for Tauri against 118 / 207 MB for Electron with default apps. Measure PSS/USS, not RSS ([tauri#5889](https://github.com/tauri-apps/tauri/issues/5889)). ADR 0004's probe measured about 124 MiB for Tauri after closing the window.
- **Index.** About 4.7 KiB per record with abstracts in my benchmark, so a 10k library is about 50 MB and 100k is about 460 MB. The `docs/testing.md` smoke run (debug build) recorded 818 MiB for the Linux process tree at 100k records.
- **Reductions, in order.**
  1. Do not keep both the raw and the normalized abstract, or keep only the normalized one and fetch the display text lazily. Abstracts are the bulk.
  2. Store each field in one contiguous `String` arena per field with offsets, instead of 8 `String`s per record. That cuts allocator overhead and makes `memmem` scanning cache-friendly.
  3. Intern repeated container titles and author names.
- **Budget.** Track hidden-window **PSS** (Linux), `phys_footprint` (macOS, as Raycast does) and Private Working Set (Windows), on release builds, at 0 / 10k / 100k records.

---

## 8. Reading Zotero's SQLite safely

- **Zotero's own position.** Access "should be done only in a read-only manner". Zotero's caching layer "breaks SQLite's normal file locking", and the schema changes between releases. Zotero prefers the Web or JS API ([Zotero dev docs](https://www.zotero.org/support/dev/client_coding/direct_sqlite_database_access)). Users trying to read the file while Zotero runs hit "database is locked" ([Zotero forums](https://forums.zotero.org/discussion/comment/351882)).
- **SQLite rules.**
  - `immutable=1` skips all locking and change detection. If the file changes anyway, SQLite "might return incorrect query results and/or SQLITE_CORRUPT errors" ([sqlite.org/uri](https://www.sqlite.org/uri.html)).
  - `nolock=1` can corrupt data if any other connection writes.
  - Copying is safe only when no transaction is in progress, and the `-wal`/`-journal` must be copied together with the database ([sqlite.org/howtocorrupt](https://www.sqlite.org/howtocorrupt.html)).
  - The backup API and `VACUUM INTO` are the safe live-copy routes, but they need a lock that Zotero holds.
- **Why ADR 0006 is right.** Use the local API while Zotero runs. Use a copy of `zotero.sqlite`, `-wal` and `-shm` while it is closed. A plain `mode=ro` open of the live file is *not* safe for Ibis's "never write" rule, because SQLite may create or modify the `-shm`/`-wal` next to the user's database when opening a WAL database.
- **Hardening for the snapshot path (no ADR needed).**
  - Record the size, mtime and inode of all three files before and after the copy, and retry if anything changed (Zotero started mid-copy).
  - Copy into a private temporary directory and open **the copy** normally, so SQLite applies the WAL to the copy, never the original.
  - Run `PRAGMA quick_check` only on failure, since a full check on a 1 GB database is slow.
  - Fail closed with a visible `LoadWarning`.
  - Copying a large `zotero.sqlite` (hundreds of MB is common, **unverified** typical size) costs about 1 s or more on HDDs. Measure it, and cache the snapshot keyed by the files' (size, mtime) so the next cold start skips the copy.
- **New dependency.** `rusqlite` with bundled SQLite is not in the lockfile today. Its licence is MIT and SQLite is public domain. It needs the AGENTS.md dependency checks but no ADR beyond 0006. It will add roughly 1–2 MB to the binary (**unverified**).

---

## 9. File watching robustness

- `notify` 8.2's known problems:
  - Network filesystems and WSL often emit no events; use `PollWatcher` there.
  - inotify watch limits produce "No space left on device".
  - Editors save differently: truncate in place versus write-new-then-rename.
  - macOS FSEvents has trouble with files the user does not own.
  - Deleting the parent folder needs a watch on the grandparent.
  - Very large directories can lose events. ([docs.rs notify](https://docs.rs/notify/latest/notify/))
- **Ibis already handles most of this.** It watches the containing directory, so rename-saves work. It re-targets symlinks and recovers when a missing file appears. It coalesces events and waits for quiet, and requires two identical reads. It keeps the last good index on errors. Reload exists for network filesystems (`docs/architecture.md`). **This is better than most tools.**
- **Two cheap additions.**
  - Re-check the file's (size, mtime) on every summon, which is free and catches missed events on network filesystems, Dropbox and OneDrive placeholders.
  - Report "watching unavailable, checking on open" as a visible state when the watcher errors out (e.g. the inotify limit) instead of only logging it.

---

## 10. Citation engines (CSL)

| Engine | Status | CSL conformance | Speed | Notes |
|---|---|---|---|---|
| **citeproc-js** (Zotero build) | Maintained; it is Zotero's production engine | De facto reference implementation; CSL-M supported | Per-style engine setup dominates. ADR 0007 measured npm 2.4.63 at ≈10× slower setup than Zotero's build | ADR 0007 already pins Zotero's build by hash and avoids GitHub master's page-range regression in 69 styles |
| **Hayagriva** (Typst) | Active; MIT/Apache-2.0 | Claims support for all >2,600 repository styles. CSL-M is "planned". Users report year-suffix/disambiguation gaps and output differences from Pandoc ([README](https://github.com/typst/hayagriva); [Typst forum](https://forum.typst.app/t/why-does-hayagriva-with-this-csl-file-not-produce-year-disambiguation/3779); [inbook discrepancy](https://forum.typst.app/t/why-is-there-a-discrepancy-between-typsts-and-pandocs-csl-engines-for-inbook-entries/6306)) | Fast native Rust (**unverified** figures) | No published CSL test-suite pass rate found (**unverified**) |
| **citeproc-rs** | "A work-in-progress implementation". Not all tests pass. Needs nightly Rust and "frequent breaking changes". The WASM driver must be freed manually ([repo](https://github.com/zotero/citeproc-rs)) | Partial | A 2022 Zotero beta test was about 2× *slower* than citeproc-js for a 250-item APA bibliography, possibly due to WASM boundary cost ([Zotero forums](https://forums.zotero.org/discussion/comment/396784/)) | Effectively stalled since the 2021–22 Zotero beta (**unverified** last commit) |
| **Pandoc citeproc** (Haskell) | Maintained | Good | — | Not embeddable in Rust; reference only |

**Verdict.** Keep ADR 0007. Speed comes from *how* citeproc-js is used:
- Build `CSL.Engine` once per (style, locale) and keep it warm.
- Use `updateItems` incrementally rather than rebuilding.
- Pre-build the engine for the user's default style at idle after startup.
- Render a preview only for the highlighted result.
- Keep a watchdog timeout as planned.

If the worker runs inside the hidden WebView, the background throttling issue in §6 applies to it too. Measure "first formatted preview after 10 minutes idle". Hayagriva could be a later *fallback* for headless/CLI formatting, which would need an ADR because ADR 0007 picks one engine. Conformance has to be proven first by re-running ADR 0007's all-styles comparison.

---

## 11. Clipboard: writing multiple formats per OS

- **Windows.**
  - Place all formats in one open/empty/close session: `CF_UNICODETEXT`, `HTML Format` (with the CF_HTML header offsets) and `Rich Text Format`. Microsoft: "provide data in as many formats as possible", richest first.
  - To keep citations out of history and cloud sync where appropriate, the registered formats `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory` (DWORD 0/1) and `CanUploadToCloudClipboard` exist ([MS clipboard formats](https://learn.microsoft.com/en-in/windows/win32/dataxchg/clipboard-formats)).
  - Restoring the user's previous clipboard (ADR 0009) means reading back *all* formats, including delayed-rendered ones.
- **macOS.** Use `NSPasteboard` with one `clearContents` and one `writeObjects`, or `declareTypes` with `public.utf8-plain-text`, `public.html` and `public.rtf`. `org.nspasteboard.TransientType` / `ConcealedType` are community conventions that clipboard managers honour (**unverified** for each manager).
- **Linux.**
  - On X11 the owning process must stay alive and answer each `TARGETS` request (`text/plain;charset=utf-8`, `text/html`, `text/rtf`). Ibis is long-lived, which suits this.
  - Wayland needs the data-control protocol or a focused surface.
  - `arboard` offers `wait()`/`wait_until()` and `exclude_from_history()` via the `x-kde-passwordManagerHint` MIME type ([arboard Set](https://docs.rs/arboard/latest/arboard/struct.Set.html)).
- **Rust/Tauri options.**
  - `tauri-plugin-clipboard-manager` (the current dependency): `writeText`, `writeHtml(html, altText?)`, `writeImage`, `writeSecret`; **no RTF** ([Tauri docs](https://v2.tauri.app/reference/javascript/clipboard-manager)).
  - `arboard`: text, html+alt text, image and file list; no RTF and no arbitrary combination.
  - `clipboard-rs` 0.3.5 (MIT) lists text, rich text, html, image and files ([docs.rs](https://docs.rs/clipboard-rs/latest/clipboard_rs/)). Whether it writes all of them atomically is **unverified**.
  - The CrossCopy Tauri plugin supports RTF but was last pushed in Oct 2024 ([gittrend](https://gittrend.io/repo/CrossCopy/tauri-plugin-clipboard)).
- **Recommendation.** For formatted citations (plain + HTML + RTF), Word and LibreOffice prefer RTF or HTML, and Google Docs prefers HTML. Write a small per-OS adapter in the desktop crate using the existing `windows`/`objc2-app-kit` crates and `x11rb`. That is safer than adopting a stale plugin. Keep plain text first-class. It needs no ADR, since ADR 0009 already covers the behaviour.

---

## 12. How fast launchers achieve "instant"

| Technique | Who | Ibis status |
|---|---|---|
| Always-resident process, window pre-created and hidden | Raycast, Alfred, PowerToys CmdPal, Spotlight | ✅ ADR 0012 |
| Keep the hidden view rendering; render before show | Raycast (`alphaValue=0`, presentation-update wait) | ❌ not yet; throttling unhandled |
| Cancel stale searches; only the latest query runs | PowerToys 0.95, nucleo (snapshot + timeout) | ⚠️ the UI drops stale results, but the backend still runs them all under a Mutex |
| Narrowing: refine the previous result set when the query extends | fzf chunk cache | ❌ |
| Parallel scan over chunks + merge of top-k | fzf, nucleo | ❌ single-threaded, full sort |
| Cap results (top 10–20) | PowerToys, Alfred | ✅ limit 20 (max 200) |
| Learn from usage (frecency, query latching) | Alfred, Raycast, zoxide | ❌ |
| Useful results on an empty query (recents) | Alfred, Raycast, Spotlight | ❌ empty query → nothing |
| Background refresh, never blocking the UI | Raycast indexer, Spotlight `mds` | ✅ stale-while-revalidate for Zotero |
| Timeouts so a slow source cannot block | PowerToys extension timeouts | ✅ for Zotero transport deadlines; ⚠️ citeproc watchdog planned |

---

## 13. Lessons for Ibis: recommendations ranked by impact

Legend: **Adopt-rethought** = take the idea and shape it to Ibis's principles; **Complement** = add alongside the current approach; **Keep** = already good; **Skip** = not worth it.

### What to measure (budgets)
Today's `smoke-budgets.json` holds debug-build, automation-inclusive ceilings: 32–40 s startup and 3–13 s first result. They catch disasters, not regressions users feel. Add **release-build, app-internal timestamps** (Rust `Instant` at hotkey receipt → JS `performance.now()` at the first `requestAnimationFrame` after show, reported back), at 0 / 10k / 100k records:

| Metric | Proposed target (p95, release, mid-range laptop) |
|---|---|
| Shortcut → window painted and focused, warm | ≤ 100 ms (stretch: 50 ms) |
| Same, after ≥10 min hidden (throttling case) | ≤ 150 ms |
| Keystroke → results painted, 10k with abstracts | ≤ 33 ms |
| Keystroke → results painted, 100k with abstracts | ≤ 100 ms (first keystroke included) |
| `search()` alone, 10k / 100k | ≤ 5 ms / ≤ 30 ms |
| Last-keystroke latency during a 10 chars/s burst | ≤ single-keystroke budget + 1 frame |
| Cold start → searchable (10k BibTeX; 10k Zotero via API; 10k Zotero snapshot) | ≤ 1 s / ≤ 3 s / ≤ 2 s |
| Zotero change → index updated (1 item changed in 10k) | ≤ 300 ms |
| Hidden idle memory (PSS / phys_footprint / private WS), 10k | ≤ 150 MiB (to be calibrated) |
| Index bytes per record | ≤ 3 KiB with abstracts |
| Idle CPU wakeups while hidden | ~0/s beyond OS timers; no polling |
| First formatted CSL preview (warm / after idle) | ≤ 50 ms / ≤ 300 ms |

Add a `criterion`-free micro-benchmark (the existing ignored-test style is fine) with realistic synthetic abstracts. My benchmark's generator is a template, since it uses deterministic syllables and no real data.

### Ranked changes

1. **Make search cancellable and lock-free.** *(Adopt-rethought; high impact for large libraries; no dependency.)* Swap `Arc<OwnedIndex>` out of the `Mutex` before searching, and give each search a generation number checked every ~1k records so it aborts when a newer query arrives. This removes queueing under fast typing and keeps loading independent of searches.
2. **Remove hot-loop waste in `rank()`.** *(Keep the algorithm; optimise; no dependency.)*
   - Replace `format!(" {term}")` with a non-allocating word-start check.
   - Precompute the exact-key comparison once.
   - Build a top-k with `select_nth_unstable_by` or a `BinaryHeap` instead of sorting every hit.
   - Store `matched` as a `u8` bitset.
   - Use `memchr::memmem::Finder` built once per term; it is already in the lockfile, so add it as a direct dependency.
   - Expected: several times faster on 1–2 character queries. **Unverified until measured.**
3. **Narrowing.** *(Adopt from fzf.)* When the new query extends the previous one with the same terms or a longer last term, scan only the previous match set. Typing "kahneman" then costs one full scan, then progressively tiny ones.
4. **Frecency plus recents on an empty query.** *(Adopt-rethought from Alfred/zoxide; high perceived speed.)* Rank it within tiers, explain it, and offer local "clear history". **Needs an ADR** (new persisted format, privacy) and a `PRIVACY.md` entry.
5. **Fix Unicode folding gaps** (Ł/Ø/Æ/Œ/ı, mark stripping by script, kana folding). *(Fix; correctness for non-English names.)* Failing tests first. No ADR. Traditional/simplified Chinese folding is a later P3 that needs a data table.
6. **Measure and handle WebView background throttling and the summon pre-render.** *(Adopt-rethought from Raycast.)* Add the "summon after 10 min idle" measurement. On macOS 14+ evaluate `backgroundThrottling`, and elsewhere a WebLock. Reset UI state on hide so the first painted frame is correct.
7. **Zotero delta updates and `OwnedIndex::upsert/remove`.** *(Complement; large libraries.)* Use the existing `since=` result, and fall back to a full scan on any inconsistency.
8. **Typo-tolerant fallback tier** with Meilisearch thresholds (0/1/2 typos at lengths 1–4 / 5–8 / ≥9, exact first letter) over a term dictionary. Only when exact results are sparse; labelled "approximate". *(Adopt-rethought.)* No dependency at first.
9. **Fuzzy subsequence matching on citation keys only.** *(Complement.)* Hand-roll fzf-style boundary/consecutive bonuses, or add `nucleo-matcher` (MPL-2.0, allowed, but a **new dependency**).
10. **Memory: drop duplicate abstract text; use per-field arenas.** *(Optimise.)* Matters at 100k records.
11. **Multi-format clipboard adapter** (text + HTML + RTF, plus Windows history-exclusion formats where appropriate) when formatted citations land. *(Change; no ADR; avoid the stale third-party plugin.)*
12. **Harden the Zotero snapshot copy** (before/after stat check, a private temporary directory, open the copy, cache by (size, mtime)). *(Keep ADR 0006; add steps.)* `rusqlite` is a **new dependency**.

### Keep (already good)
- One resident process with a hidden window (ADR 0012). It matches Raycast/Alfred/PowerToys.
- No debounce, stale results dropped in the UI, and a result limit of 20.
- In-memory substring search for every script, with explanations. It is the right choice for CJK at this scale, better than FTS5 trigram, which cannot match 2-character words, or a dictionary segmenter.
- Stale-while-revalidate Zotero refresh on summon, and local API first.
- Directory-level `notify` watching with stability checks, and keeping the last good data.
- citeproc-js, Zotero build, pinned by hash, run in a worker with a watchdog (ADR 0007).

### Skip (for now)
- **tantivy / milli as engines.** Built for millions of documents; more weight than benefit at ≤100k records.
- **A SQLite FTS5 persistent index (ADR 0010)** until cold-start or memory budgets fail. If it is built, add a substring fallback for queries under 3 characters.
- **Switching to Hayagriva or citeproc-rs.** Conformance gaps, and citeproc-rs was slower and is stalled.
- **frizbee.** Watch it; no normalization and a fast-moving API.
- **A two-process split (ADR 0004).** Revisit only if hidden-memory budgets fail. Raycast's own split costs it about 350–450 MB.

### ADR and dependency flags
- **ADR needed.** Frecency/usage history (a persisted format plus privacy). Any switch of CSL engine or a second engine (amends ADR 0007). A persistent search index, which would turn ADR 0010 from proposed into accepted with a format. Disabling WebView throttling if it materially changes idle power use (arguably engineering; record it in the tracking issue at least).
- **New direct dependencies, each needing AGENTS.md vetting and `cargo deny`.**
  - `memchr`: already transitive, MIT/Unlicense.
  - `nucleo-matcher`: MPL-2.0, optional.
  - `rusqlite` with bundled SQLite: for the Zotero snapshot.
  - `arc-swap`: optional; `RwLock<Arc<_>>` from std suffices.
  - A Chinese traditional/simplified mapping table: data with a licence check, later.
- **No ADR.** Search optimisation, cancellation, narrowing, Unicode fold fixes, the typo fallback, the clipboard adapter, snapshot hardening and new release-build budgets. These are engineering decisions delegated under ADR 0015, but record the budget numbers in the tracking issue.

---

## Sources

- Ibis repository (read-only): `crates/ibis-core/src/search.rs`, `apps/desktop/src-tauri/src/library.rs`, `apps/desktop/src-tauri/src/picker.rs`, `docs/adr/0004,0006,0007,0010,0012`, `docs/architecture.md`, `docs/testing.md`, `scripts/smoke-budgets.json`, `deny.toml`, `Cargo.lock`.
- nucleo: https://docs.rs/crate/nucleo/latest ; https://docs.rs/nucleo/latest/nucleo/ ; nucleo-matcher: https://docs.rs/nucleo-matcher
- frizbee: https://github.com/saghen/frizbee ; https://docs.rs/crate/frizbee/latest
- tantivy: https://github.com/quickwit-oss/tantivy
- Meilisearch typo tolerance internals: https://meilisearch.com/docs/resources/internals/typo_tolerance
- charabia (README via mirror): https://github.com/wyilio/charabia
- fzf algorithm: https://fossies.org/linux/fzf/src/algo/algo.go ; fzf 0.71.0 notes: https://newreleases.io/project/github/junegunn/fzf/release/v0.71.0 ; fzf-lib: https://pkg.go.dev/github.com/reinhrst/fzf-lib
- SQLite: https://www.sqlite.org/uri.html ; https://www.sqlite.org/howtocorrupt.html ; https://www.sqlite.org/fts5.html
- Zotero direct DB access: https://www.zotero.org/support/dev/client_coding/direct_sqlite_database_access ; forum: https://forums.zotero.org/discussion/comment/351882
- citeproc-rs: https://github.com/zotero/citeproc-rs ; https://discourse.citationstyles.org/t/status-of-citeproc-rs/1621 ; perf thread: https://forums.zotero.org/discussion/comment/396784/
- Hayagriva: https://github.com/typst/hayagriva ; https://forum.typst.app/t/why-does-hayagriva-with-this-csl-file-not-produce-year-disambiguation/3779 ; https://forum.typst.app/t/why-is-there-a-discrepancy-between-typsts-and-pandocs-csl-engines-for-inbook-entries/6306
- Raycast 2.0 technical deep dive: https://raycast.com/blog/a-technical-deep-dive-into-the-new-raycast
- PowerToys Command Palette: https://devblogs.microsoft.com/commandline/powertoys-0-95-is-here-new-light-switch-utility-faster-command-palette-and-peek-with-spacebar/ ; https://windowsforum.com/windows-news.4/powertoys-0-93-command-palette-goes-lightning-fast-with-aot-and-lazy-loading.403046/
- Alfred result ordering: https://alfredapp.com/help/kb/understanding-result-ordering
- zoxide algorithm: https://github.com/ajeetdsouza/zoxide/wiki/Algorithm
- Tauri/wry background throttling: https://docs.rs/tauri-runtime/2.10.0/tauri_runtime/webview/struct.WebviewAttributes.html ; https://github.com/tauri-apps/wry/pull/1445
- Tauri memory discussion: https://github.com/tauri-apps/tauri/issues/5889 ; hidden-window bug: https://github.com/tauri-apps/tauri/issues/9286
- WebView2 cold start: https://learn.microsoft.com/en-us/answers/questions/1185053/msedgewebview2-show-slowly-first-time-in-cold-star
- notify known problems: https://docs.rs/notify/latest/notify/
- Clipboard: https://learn.microsoft.com/en-in/windows/win32/dataxchg/clipboard-formats ; https://docs.rs/arboard/latest/arboard/struct.Set.html ; https://docs.rs/clipboard-rs/latest/clipboard_rs/ ; https://v2.tauri.app/reference/javascript/clipboard-manager ; https://gittrend.io/repo/CrossCopy/tauri-plugin-clipboard
- Response-time thresholds: https://www.nngroup.com/videos/3-response-time-limits-interaction-design/ ; https://web.dev/articles/inp
