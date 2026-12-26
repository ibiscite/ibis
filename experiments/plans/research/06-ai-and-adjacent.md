# 06 — AI-era and adjacent citing tools: what strengthens Ibis, what is sprawl

Researched 2026-10-19. Scope: reference verification and integrity, AI research and writing assistants that produce citations, Zotero MCP servers and AI plugins, discovery tools that feed libraries, and multilingual/CJK citation needs. Facts come from vendor docs, GitHub, Zotero forums, Crossref docs and reviews (sources at the end). Anything not confirmed from a primary source is marked **unverified**. Vendor review sites (Sourcely, Paperguide, casrai.org comparisons) are biased or SEO content, so I flag claims that rest only on them.

## Summary table

| Tool | Category | Platform / price | Relevance to citing | Fit for Ibis |
|---|---|---|---|---|
| Zotero retraction check (Retraction Watch data) | Integrity | Built into Zotero since 5.0.67 (2019), free | Flags retracted items in the library and warns when you cite one in Word/LibreOffice | **Adopt-rethought**: show the flag in the picker and warn before copying; reuse Zotero's flag when present, otherwise use an opt-in local snapshot |
| Retraction Watch dataset (Crossref) | Open data | Git repo on GitLab, CSV updated each working day; Crossref REST `update-type:retraction` filter | Raw data for offline checking | **Adopt**: opt-in download, match locally, nothing sent per item |
| scite (Reference Check, Assistant, Smart Citations) | Integrity + AI | Web, Zotero plugin, browser ext., MCP; free tier, $20 to $50/mo | Upload manuscript, flags retracted, contradicted or outdated references | **Complement**: do not rebuild "supporting/contrasting" analysis |
| Recite (reciteworks) | Manuscript checker | Web, freemium | In-text ↔ reference-list matching for author-date styles (APA, Harvard, Chicago AD); rules, no AI | **Adopt-rethought** later: "check manuscript against library" offline |
| Edifix (Inera/Typefi) | Publisher reference cleanup | Cloud, paid subscription | Parses any reference string, corrects with Crossref/PubMed, adds DOIs/PMIDs, retraction check | **Skip** (publisher workflow); copy its "deterministic, never invent fields" principle |
| Crossref / DataCite DOI content negotiation | Metadata lookup | Free HTTP; doi.org returns CSL-JSON, BibTeX, RIS, formatted text | DOI paste-to-cite | **Adopt** as opt-in metadata lookup (already in ADR 0008), but never write to the library |
| Hallucinated-reference checkers (citecheck, CheckIfExist, RefChecker/RefCheckAI, CiteAudit, Citely) | Verification | Mostly open source (MIT) or freemium web | Check that .bib/RIS/text references exist and match metadata | **Adopt-rethought**: deterministic Crossref/OpenAlex existence + mismatch check, no LLM |
| Grammarly Citation Finder | AI writing | Grammarly Docs; 5 inserts/day free, Pro unlimited | Flags claims needing a citation and suggests sources (APA/MLA/Chicago) | **Skip**: cloud, not library-based |
| Elicit, Consensus, SciSpace, Perplexity, Paperpal, Writefull, Jenni, Sourcely | AI research/writing assistants | Web plus Word/Docs add-ins, $10 to $160/mo | Find papers, write with citations; export varies (RIS/BibTeX/Zotero) | **Complement**: let their output be verified against the library; do not integrate |
| zotero-mcp (54yyyu), kujenga/zotero-mcp, scite MCP | MCP servers | Python, MIT-style open source; local or web API | AI assistants search the library and fetch metadata/full text; 54yyyu also writes | **Adopt-rethought**: read-only, citation-shaped MCP (planned for 0.5) |
| Zotero AI plugins (ARIA, PapersGPT, Beaver, llm-for-zotero, ZotAI) | AI in the library | Zotero plugins, mostly bring-your-own key | Chat with PDFs/library; send metadata and text to a cloud model | **Skip** |
| Semantic Scholar, Connected Papers, ResearchRabbit, Litmaps, Inciteful | Discovery | Web, free to freemium | Export BibTeX/RIS into the manager; never cite directly | **Skip** (discovery feeds Zotero, not Ibis) |
| GB/T 7714, SIST 02, CSL-M, Juris-M, CNE plugin | Multilingual citing | CSL styles and Zotero plugins | Per-item language decides "et al." vs "等", original script vs romanized names | **Adopt-rethought**: get multilingual search and preview right; do not build a multilingual data model |

**Bottom line.** Three adjacent features clearly strengthen a private, offline picker, because they act at the moment of citing and run on the user's own library:
1. Retraction and integrity flags shown in the picker.
2. Checking references that came from outside (AI-written text, a co-author's .bib, a pasted DOI) against the library and, if the user opts in, against Crossref.
3. A read-only MCP server that gives AI assistants citation keys that really exist.

Everything that asks an LLM to find, summarize or judge sources is sprawl for Ibis. The market is crowded, it needs the cloud, and it is exactly what the verification features guard against.

---

## 1. Reference verification and integrity

### 1.1 Zotero retraction notifications (Retraction Watch)
- **What it does:** Zotero flags retracted items in the items list, collects them in an automatic "Retracted Items" collection, and shows a red banner in the item pane with the reason and links. Announced 14 June 2019, Zotero 5.0.67.
- **Privacy design (useful to copy):** The client sends no DOIs. Zotero compares deliberately non-unique partial identifiers of the user's items with partial identifiers of retracted works. Each partial identifier matches "hundreds or thousands of publications". The client then fetches full details only for candidates and confirms matches locally. "The Zotero servers have no way of knowing whether you have the retracted work in your library." Lookups are not logged. ([Zotero blog](https://www.zotero.org/blog/retracted-item-notification/))
- **Citing integration:** The Word/LibreOffice plugin warns and asks for confirmation when you insert a retracted item. For existing citations it warns at the next document refresh, even if the item was later deleted from the library or a co-author added it.
- **Coverage:** Only items with a DOI or PMID, in the DOI field or in Extra as `DOI:`, `PMID:` or `PubMed ID:`. That is about three quarters of the Retraction Watch records.
- **Complaints and pitfalls:** The ["Retracted Items - false positives possible?"](https://forums.zotero.org/discussion/comment/334278/) forum thread reported several problems:
  - Corrections were treated as retractions.
  - A publisher's retraction DOI was wrong and returned 404.
  - Some journals (for example JAMA) use "retract and replace" under the same DOI, so the new version gets flagged.
  Zotero's responses:
  - Removal processing in 5.0.68.
  - A "Hide warning for replaced work…" option.
  - A permanent "don't warn me again" per item.
  - Staff refused to add a way to simply hide warnings: "we're not going to provide a way to simply hide warnings".
- **Offline:** Not stated. The flag lives in the local database once synced, so it is visible offline after the check has run (inferred, **unverified**).
- **Status in Zotero 10 (the version Ibis ADR 0006 tested):** The feature continues. Whether the local API exposes the retraction flag is **unverified**. Check `/api/users/0/items` for a retraction field or `relations` before designing.

### 1.2 Retraction Watch data via Crossref (open data)
- Crossref acquired the Retraction Watch database and made it public on 12 September 2023 ([Crossref blog](https://crossref.org/blog/news-crossref-and-retraction-watch)). Since October 2024 the dataset is distributed as a CSV in a git repository, `gitlab.com/crossref/retraction-watch-data`, "updated once per working day" ([Crossref docs](https://crossref.org/documentation/retrieve-metadata/retraction-watch/)).
- 20 columns, including `OriginalPaperDOI`, `OriginalPaperPubMedID`, `RetractionDOI`, `RetractionNature` (retraction, correction, expression of concern), `Reason` and `RetractionDate`.
- REST alternative: `api.crossref.org/v1/works?filter=update-type:retraction`. Retraction Watch notices appear in `update-to` with `source: retraction-watch` or `publisher`.
- **License:** Not stated on the docs page (**unverified**; the 2023 announcement described the data as openly available). Confirm the license file in the repository before bundling or redistributing.
- **Size:** Not given. Tens of thousands of rows (about 50k+ records, **unverified**), so a few MB of CSV. That is small enough for an opt-in local download.

### 1.3 scite (Research Solutions)
- **What it is:** Web app plus Zotero plugin, browser extension, API and MCP server. Owned by Research Solutions.
- **Features:**
  - Smart Citations classify how later papers cite a work as supporting, contrasting or mentioning, and link to the citing sentences.
  - Assistant: an LLM that answers questions with sentence-level citations.
  - Reference Check: upload a manuscript and it extracts references and flags retracted ones, editorial concerns, and contradicted or outdated papers. Data: Crossref, PubMed, Retraction Watch.
- **Price (2026, per review):** Free (limited); Basic $20/mo yearly; Pro $50/mo yearly, which adds API access and 2,500 MCP credits ([pinkcrow review](https://pinkcrow.net/ai/scite-ai-review-2026-is-it-worth-it-for-researchers/)). Prices are not checked against scite's own page (**unverified**).
- **Weaknesses:**
  - Cloud only. You upload unpublished manuscripts.
  - Contrasting citations are rare, so the signal is noisy (Aaron Tay, [Musings about librarianship](https://aarontay.substack.com/p/checking-for-retractions-other-quality)).
  - Most value sits behind paid plans.
  - MCP credit caps.
  - "Assistant answers should still be spot-checked."

### 1.4 Recite (reciteworks.com)
- **What it is:** A web checker that matches in-text citations to reference-list entries and flags style errors. It is rule-based: "doesn't use AI".
- **Styles:** APA 7/6, Chicago 17/18 author-date, Harvard. Author-date only. One reference list per document.
- **Price:** Freemium. Paid plans add PDF export, reference-list-only upload and Crossref matching.
- **Privacy:** Documents held encrypted, deleted within 36 hours, not used for training ([FAQ](https://reciteworks.com/faq)).
- **Limits:** Does not confirm that references exist (manual Google Scholar/Crossref links only). Tracked changes must be accepted first.
- **Lesson:** The core value (every cited key exists, every listed entry is cited) is deterministic and can run fully offline on Pandoc/LaTeX/Typst sources, where the keys are explicit. That is much easier than Recite's job of parsing author-date prose.

### 1.5 Edifix (Inera, now Typefi)
- **What it is:** A cloud service that parses free-text references in any style, copyedits them to more than a dozen editorial styles (AMA, APA, Chicago, Cell…), corrects them against PubMed and Crossref, inserts DOIs/PMIDs, and checks Retraction Watch. About 3 s per reference.
- **Output:** Word, HTML, JATS XML, RIS, Medline XML.
- **Approach:** Deterministic rules: "the same input gives the same output, and it doesn't add elements that aren't in the original reference" ([Typefi docs](https://docs.typefi.com/docs/edifix/getting-started-with-edifix/learning-about-edifix/what-is-edifix)).
- **Price:** Paid subscriptions, free trial; prices not public.
- **Audience:** Publishers, copyeditors, service providers. Explicitly "not designed to compete with" reference managers.

### 1.6 DOI metadata lookup (Crossref, DataCite, mEDRA content negotiation)
- `curl -LH "Accept: application/vnd.citationstyles.csl+json" https://doi.org/<DOI>` returns CSL-JSON. Other formats:
  - `application/x-bibtex`
  - `application/x-research-info-systems` (RIS; Crossref and DataCite only)
  - `text/x-bibliography; style=apa; locale=fr-FR`
- Supported by Crossref, DataCite and mEDRA ([crosscite docs](https://citation.crosscite.org/docs)).
- Rate limits are not documented on that page. Crossref asks API users to include a `mailto` for its "polite pool" (from general Crossref practice, **unverified** here).
- This is how Zotero's "Add Item by Identifier" and most "DOI to BibTeX" tools work.
- **Pitfalls (general knowledge, **unverified** in this research):**
  - Crossref BibTeX output has odd keys and escaping.
  - CSL-JSON is the cleanest choice and matches Ibis's data model (ADR 0005 already notes that doi.org emits CSL-JSON).

### 1.7 Hallucinated-reference checkers (2025–2026 wave)
These appeared because LLM-written papers cite references that do not exist. Hallucinated references have been found passing peer review at top AI conferences ([The Decoder](https://the-decoder.com/hallucinated-references-are-passing-peer-review-at-top-ai-conferences-and-a-new-open-tool-wants-to-fix-that/)).

| Tool | How | Data sources | LLM? | License / price | Notes |
|---|---|---|---|---|---|
| **citecheck** ([dev.to](https://dev.to/tecmindsgmbhch/i-built-a-cli-that-checks-whether-the-references-in-your-bibliography-actually-exist-6f5)) | CLI; .bib/.ris/CSL-JSON in. DOI lookup, else fuzzy title search. Verdict verified / partial / not found; flags retractions | Crossref, OpenAlex, Crossref retraction metadata, DOAJ | No | MIT | Deliberately conservative: "a false accusation of fabrication is worse than a missed one". Weak on books, grey literature and non-English titles |
| **CheckIfExist** ([arXiv 2602.15871](https://arxiv.org/html/2602.15871v1)) | Crossref top-3 candidates. Normalized Levenshtein on title, family-name containment, journal/year; falls back to Semantic Scholar and OpenAlex. Outputs a confidence score and corrected BibTeX/APA | Crossref, S2, OpenAlex | No | MIT, web app | Penalty weights "empirically calibrated"; no precision/recall published |
| **RefChecker / RefCheckAI** (Mark Russinovich) | CLI + desktop app; database checks then optional LLM "deep web verification"; LIKELY / UNCERTAIN / UNLIKELY fabricated | S2, OpenAlex, Crossref, DBLP, ACL Anthology | Optional (OpenAI/Anthropic/Google keys) | Open source (license **unverified**) | About 10 s per reference without an S2 key, 1–2 s with one |
| **CiteAudit** / checkcitation.com | Multi-agent: extract, Google search, LLM judge, Scholar fallback; local Qwen3-VL-235B | Google Search, Google Scholar | Yes | "Open source" per article (license unnamed); web free up to 500/day | Claims 97.2% accuracy on its own benchmark; GPT-5.2 flagged 1,380 of 2,889 *real* references as fake on real-world data, so naive LLM checkers have high false-positive rates |
| **Citely** | DOI resolution plus 8-field metadata comparison; Verified / Verified with warnings / Unverified / Metadata mismatch | Crossref, PubMed, arXiv, OpenAlex, Google Scholar | **unverified** | Free ≤10 refs; Pro unpriced (retraction check is Pro) | Targets "chimera" references (real-looking but distorted). Source is a competitor's blog ([Sourcely](https://www.sourcely.net/resources/ai-citation-checkers-catch-broken-fake-misused-references)) |
| **Paperpal Reference Checker** | 9 checks: missing DOI, citation ↔ list mismatch, possible retraction, questionable journal, broken link, self-citation | Crossref/PubMed/OpenAlex | Partly | Word/Docs add-in, $25–59/mo | ([review](https://www.educatorstechnology.com/2026/09/paperpal-review.html)) |

**Key finding:** The research (HALLMARK, CiteAudit benchmark) shows that **LLM judges produce many false "fake" verdicts**. The trustworthy core is deterministic:
- Resolve the DOI.
- Otherwise run a fuzzy title search.
- Compare authors, year and venue.
- Report three states (found / mismatch / not found), never "fabricated".
- Treat "not found" as "not indexed", which is common for books, grey literature and non-English sources.

### 1.8 Grammarly Citation Finder
- An AI agent in Grammarly Docs. It flags sentences that "may need citations", explains why, suggests "credible" sources (databases unnamed), and inserts an in-text citation or copies the full one.
- **Styles:** APA, MLA, Chicago.
- **Limits:** Free tier inserts 5 citations a day; Pro is unlimited. No reference-manager integration mentioned ([Grammarly](https://www.grammarly.com/ai-agents/citation-finder)).
- **Weakness:** It cites what it finds, not what you read, which inverts scholarly practice.

---

## 2. AI research and writing assistants that produce citations

None of these is a citation picker. They produce candidate sources, and the user then has to get those sources into a manager and cite them. Common pattern: export (RIS/BibTeX/CSV or "send to Zotero"), then cite from the manager.

| Tool | What | Price (2026) | Citation output / export | Known problems |
|---|---|---|---|---|
| **Elicit** | Semantic search over about 138M papers (Semantic Scholar etc.), extraction tables, systematic-review workflow, sentence-level citations | Free basic; Plus about $12/mo; Pro about $49/mo; Team $79/seat (review page inconsistent, **unverified**) | "Save and export … to Zotero … with a single click"; formats **unverified** | Misses recent papers and preprints; restrictive free tier ([toolsforhumans](https://www.toolsforhumans.ai/ai-tools/elicit)) |
| **Consensus** | Answer engine over peer-reviewed papers (also has an MCP connector) | Free; Pro $10; Deep $45 | Zotero/DOI import; export formats not listed; "does not support citation style management … or writing integration" ([Paperguide](https://paperguide.ai/blog/scispace-vs-consensus/)) | Not a citing tool |
| **SciSpace** | Search, chat with PDF, AI Writer | Free 100 credits; $12–160/mo | Library exports CSV, BibTeX, RIS, XML; AI Writer inserts citations | "users must verify citation accuracy manually" |
| **Perplexity (Academic focus)** | Web answer engine restricted to scholarly sources | Free / Pro | No native BibTeX export (third-party Chrome extensions such as "CiteBridge" exist, **unverified**) | r/perplexity_ai: citations "have gone bad"; links to documents that don't contain the claim; "started making up citations" ([Reddit via redlib](https://redlib.hackliberty.org/r/perplexity_ai/comments/1k34rug/citations_have_gone_bad)) |
| **Paperpal** | Word/Docs/Overleaf add-in: language editing, research Q&A, Reference Checker | $0 / $25 / $59 per month | Citation Library "fairly basic"; no direct export to reference managers, so DOIs are copied by hand | — |
| **Writefull** | Language feedback in Word/Overleaf; institution licences | Institutional | Not a citation tool; reference features **unverified** | — |
| **Jenni AI** | AI writing with in-line citation suggestions | Freemium | RIS import/export; styles APA/MLA/etc. ([casrai guide](https://www.casrai.org/guides/citation-management-with-ai-writing-tools)) | Suggested sources may be related but not support the claim |
| **Sourcely** | Paste a claim, get supporting papers | Free; $17/mo; $347 lifetime | Formatted citations; no API (contested) | Encourages "find a source for my claim", which is backwards |

**Pattern across reviews:** Every guide ends with the same instruction: open each AI-suggested citation, confirm the DOI and metadata, and keep a verified library in a real reference manager. A tool that says "this key is in your library and its DOI resolves to this title" is the missing piece. That is a check, not more generation.

---

## 3. Zotero MCP servers and AI plugins

### 3.1 zotero-mcp (54yyyu)
- **Size:** About 5.5k GitHub stars, more than 1,100 commits ([GitHub](https://github.com/54yyyu/zotero-mcp)). The de facto Zotero MCP.
- **Tools:** 41 in the default profile, 53 in total, grouped with `ZOTERO_MCP_TOOLSETS`. They cover:
  - search (simple, advanced, by tag, recent, collections)
  - metadata, full text, children, annotations, notes
  - writes: add by DOI/URL/ISBN/BibTeX/file, manage collections/tags, merge duplicates, create notes
- **Optional extras:**
  - semantic search (ChromaDB + sentence-transformers, or OpenAI/Gemini embeddings, or Ollama for local)
  - scite citation tallies and retraction alerts
- **Data access:**
  - Local mode reads `zotero.sqlite` directly.
  - Writes go through Zotero 10+ local writes (`zotero-mcp authorize-local`) or the web API.
  - Transports: stdio, streamable-http, SSE.
- **Requirements:** Python 3.10+, uv/pipx.
- **Pain points (from guides):**
  - `spawn uvx ENOENT` when uv is not on PATH.
  - "No results" when Zotero is closed or the local API is off.
  - Full text needs Zotero 7+ and indexed PDFs.
  - Pulling many full texts can exhaust the model's context window.
  - Annotation features "mainly tested with Better BibTeX".
- **Contrast with Ibis principles:** Writes to the user library, sends embeddings to OpenAI/Gemini by default in some setups, and has a very large tool surface. A model with 53 tools available can easily do the wrong thing.

### 3.2 Other Zotero MCPs
- **kujenga/zotero-mcp:** Three read-only tools (`zotero_search_items`, `zotero_item_metadata`, `zotero_item_fulltext`). Design goal: "a small but maximally useful set of interactions". Local mode needs Zotero running; full text needs Zotero 7.1+ ([mcp.directory guide](https://mcp.directory/blog/zotero-mcp-complete-guide-2026)). Feature request: add references (writes).
- **kaliaboi/mcp-zotero:** TypeScript, web API, collections-focused.
- **scite MCP** and **Consensus MCP:** Cloud search servers for assistants, credit-metered on scite.
- **llm-for-zotero:** Plugin with MCP integration.

### 3.3 Zotero AI plugins
- **ARIA** (lifan0127/ai-research-assistant): 1.7k stars, OpenAI GPT-4 only, Zotero 6/7, 97 open issues. Flagged for compatibility gaps with newer Zotero versions ([GitHub](https://github.com/lifan0127/ai-research-assistant), [casrai](https://casrai.org/compare/best-zotero-ai-plugins)).
- **Zotero GPT** (MuiseDestiny): Chat with PDFs via an OpenAI key. Status on Zotero 10 **unverified**.
- **PapersGPT**, **Beaver**, **ZotAI** (about $40 lifetime): Chat with PDF/library, mostly bring-your-own key.
- **Privacy:** Per the comparison, "most of these plugins send some combination of library metadata and PDF full text to a third-party AI provider".
- **ReadCube Papers AI Assistant** (Oct 2024): Summarizes and answers questions about your collections, cloud-hosted ([STM Publishing](https://www.stm-publishing.com/readcube-expands-literature-management-with-new-ai-assistant-and-comprehensive-search/)).

**Takeaway:** "Chat with my library" is crowded and cloud-bound. The unfilled niche is a **small, read-only, citation-shaped MCP**: search, resolve, verify, format. It returns keys that are guaranteed to exist, works when Zotero is closed (Ibis's planned closed-Zotero reading), and also covers .bib/RIS/CSL-JSON users whom every Zotero-only MCP ignores.

---

## 4. Discovery tools that feed libraries

| Tool | Data | Price | Export | Zotero |
|---|---|---|---|---|
| Semantic Scholar | Own graph (S2) | Free; API 1 RPS with key, shared pool without | API (Academic Graph, Recommendations) | Via export/import |
| Connected Papers | Semantic Scholar | 5 free maps/month | BibTeX | Not documented |
| ResearchRabbit | S2, PubMed | Free ("forever free") | BibTeX, RIS | Imports from Zotero |
| Litmaps | Crossref, S2, OpenAlex | Free tier (2 maps, 100 articles) + paid | BibTeX, RIS, CSV | Imports from Zotero |
| Inciteful | S2, OpenAlex, Crossref, OpenCitations | Free | BibTeX, RIS | — |

Sources: [HKUST guide](https://libguides.hkust.edu.hk/citation-chaining/citation-mapping-tools-comparison), [S2 API](https://semanticscholar.org/product/api).

These all end with "export to your manager". Their only contact point with a citation picker is that new items arrive in Zotero or a .bib file, which Ibis already reads. No integration is needed beyond reloading sources quickly when the library changes.

---

## 5. Multilingual, CJK and legal citation needs

- **GB/T 7714-2015 (China):**
  - Chinese-language entries need "等" and Western entries "et al." in the same bibliography, and some styles want full-width punctuation in in-text citations.
  - Default CSL handles this poorly. Community styles use per-language locale terms and separate macros, keyed on the item's `language` field ([gist by Syize](https://gist.github.com/Syize/d3af9f9a58275289acc061e0fc568df3); [Zotero forum](https://forums.zotero.org/discussion/comment/332918/)).
  - Requires `language` to be set correctly per item. Users often leave it blank, which silently yields the wrong term.
  - Assumed to be handled by citeproc-js locale-aware layouts (a CSL-M extension that Zotero's citeproc-js supports), **unverified** for the official GB/T styles.
- **SIST 02 (Japan):**
  - An official CSL style exists (`zotero.org/styles/sist02`).
  - Japanese name rendering is hard-coded in citeproc-js. Affixes and `sort-separator` are ignored for CJK names, and kana readings (yomi) for sorting need extra fields.
  - A proposed citeproc-js patch (`katakana-display`, `name-kana`) was not merged ([CSL discourse](https://discourse.citationstyles.org/t/is-it-possible-to-render-name-part-affixes-in-japanese-author-names/1828)).
- **Juris-M / CSL-M:**
  - Juris-M (multilingual and legal fork of Zotero) "should be considered abandoned": last release 2023, based on Zotero 6, and it "can no longer sync" (Zotero staff, Jan and Jul 2026, [forum](https://forums.zotero.org/discussion/127782/)).
  - Zotero's position: multilingual and legal support belongs in plugins.
- **CNE (cite-non-english) plugin:**
  - Adds original-script, romanized and translated name and title fields. Ships Chicago 18 styles that knowingly use invalid CSL plus config embedded in the style's info block.
  - Versions v0.1.3–0.1.8, Apr–Oct 2026, actively fixed ([forum](https://forums.zotero.org/discussion/127662/)).
  - Open issues: Zotero losing focus when typing in CNE fields; no Juris-M migration.
- **Indigobook-Phoenix:** Alpha legal-citation plugin (US only, Zotero 8+) reusing Juris-M JSON/CSL. Non-Latin support is unclear.
- **Users' needs for a picker:**
  1. Search must match Chinese/Japanese/Korean titles and names, including mixed scripts, without tokenization by spaces.
  2. Search should also match romanized forms if present (pinyin, Hepburn), possibly stored in `original-*` CSL variables or Extra.
  3. The formatted preview must use the item's language for locale terms.
  4. Never "normalize" or transliterate names when generating keys or output.

---

## Lessons for Ibis

Format: **feature/pain point → verdict → what to do and why** (1–2 lines each). All network items follow ADR 0008: off by default, explained once, exact payload stated, listed in `PRIVACY.md`.

### Integrity and verification (0.5 "optional reference verification")
1. **Retracted items flagged at citing time → adopt-rethought.** Show a retraction badge on the result row and in the preview, and ask for confirmation (not silent block) before copy or insert. This is where Zotero's own warning fires and where users benefit most.
2. **Source of retraction data → adopt.** First reuse Zotero's own flag if the local API or the database copy exposes it (investigate; **unverified**). Otherwise offer an opt-in download of the Crossref Retraction Watch CSV, cached and matched locally by normalized DOI/PMID. Nothing per item leaves the machine, which is better than per-item API calls and simpler than Zotero's partial-hash scheme. Confirm the dataset license before shipping or caching.
3. **Distinguish retraction, correction, expression of concern, retract-and-replace → adopt.** Zotero's false-positive thread shows that collapsing these into one state damages trust. Use `RetractionNature` and show the notice date and link. Allow "acknowledged for this item" (stored in Ibis settings, never in the library). Do not offer a global "hide all".
4. **Verification of references against Crossref/OpenAlex → adopt-rethought, deterministic only.**
   - Resolve the DOI, else fuzzy-match the title, then compare authors, year and container.
   - Report `found` / `metadata differs (field: …)` / `not found in index`. Never say "fake".
   - No LLM judge: published results show that LLM judges flag many real references as fake.
   - Explain-only, consistent with health checks. Corrections are shown, never written back.
5. **"Check this manuscript's citations against my library" → adopt (CLI first), offline.**
   - For Pandoc/LaTeX/Typst files, list keys that are missing from all sources, ambiguous across sources (identity = source + native key), or retracted.
   - Optionally list library items that are in a .bib but never cited.
   - This is Recite's useful core without uploading documents, and it is the defence against AI-written drafts that cite plausible keys. Keep it in `ibis-core` so the CLI, picker and MCP share it.
6. **Paste a DOI (or DOI URL, arXiv ID, PMID) into the search box → adopt.**
   - Offline first: if the identifier matches a library item, jump to it. This works with no network and solves "I have the DOI from an AI tool, is it in my library?".
   - With metadata lookup enabled: fetch CSL-JSON via doi.org content negotiation and offer to cite it as a **temporary, clearly labelled external item**, or copy the BibTeX/CSL-JSON for the user to add to their manager.
   - Never write to Zotero or .bib (read-only principle).
   - Typst/Pandoc users with keys cannot cite an item that is not in their bibliography, so show the BibTeX to add rather than a dangling key.
7. **Hallucinated-reference "AI detector" scores, LLM web search, Google Scholar scraping → skip.** Non-deterministic, cloud-bound, high false positives, and Scholar has no API.
8. **Publisher-style reference cleanup (Edifix) → skip.** Keep its principle: deterministic, never invent fields.
9. **Smart citations (supporting/contrasting), PubPeer comment counts → skip.** These are commercial cloud signals of controversy, not citing aids. At most link out from the preview if the user configures it.

### AI assistants
10. **Read-only MCP server → adopt-rethought (planned 0.5).**
    - Keep it small, like kujenga's three tools rather than 54yyyu's 53. For example: `search_references`, `get_reference` (CSL-JSON + key per source), `format_citation` (style, locator, syntax), `check_citations` (lesson 5), `check_reference` (lesson 4, offline part only unless enabled).
    - Results always carry source + native key, so the assistant cannot invent keys, and responses include retraction state.
    - Stdio only by default. If HTTP is added, follow the localhost/token/Origin rules.
    - Works with Zotero closed and with .bib/RIS/CSL-JSON, which existing Zotero MCPs do not.
    - Ship as a single binary with no Python/uv: this avoids the most common setup failure ("spawn uvx ENOENT").
11. **No full-text or PDF content through MCP by default → adopt as a rule.** Context blow-ups and privacy are the main complaints. If added later, make it opt-in per call, with limits.
12. **No MCP write tools (add by DOI, merge duplicates, edit tags) → skip.** These conflict with "never write to user libraries". Point users to Zotero's own tools.
13. **Chat-with-my-library, summarization, "find a source for this claim" → skip.** The space is crowded (Elicit, Consensus, scite, ARIA, Beaver, Grammarly), cloud-bound, and inverts good practice. Ibis's role is to make these tools' output checkable.
14. **AI-assistant output → complement.** Accept pasted reference text, RIS or BibTeX from these tools in "check" mode (lessons 4–5) without importing it. That is the workflow every guide recommends ("verify every AI-suggested citation").

### Discovery
15. **Semantic Scholar / Connected Papers / ResearchRabbit / Litmaps / Inciteful → skip integration.** They feed the manager via BibTeX/RIS. Ibis only needs fast reload when Zotero or the .bib changes. An optional "open DOI in…" link from the preview is the most it should do.
16. **Planned meaning-based search (ADR 0010) → adopt as planned, locally.** It covers the "I remember what the paper was about" need that pushes users to Elicit or Consensus, without the cloud. Ollama/OpenAI embeddings (as in zotero-mcp) are the wrong default.

### Multilingual and accessibility
17. **CJK search → adopt (required).** Character-level or n-gram matching for Han, kana and Hangul, and full-width/half-width folding. Match romanized forms in `original-*` or Extra fields if present. Add synthetic CJK and mixed-script fixtures (ADR 0010 already says "every script").
18. **Per-item language in formatted preview → adopt.** Pass the item `language` through to citeproc-js so GB/T 7714 shows 等 vs et al. correctly. Health check: warn when a style uses language-conditional output and the item has no `language` (explain-only).
19. **Custom and "invalid" CSL styles (CNE, GB/T forks) → adopt-rethought.** Load user styles from the Zotero styles folder (already in ADR 0007's precedence list). Show a clear warning instead of failing when a style is non-standard CSL. Never execute anything embedded in styles.
20. **Building a multilingual data model (Juris-M/CNE fields), legal citation, kana sorting patches → skip.** Juris-M is abandoned, CNE is young and plugin-specific, and the citeproc-js Japanese patch is unmerged. Read whatever CSL-JSON variables exist and render them faithfully.

### Product-level guard against sprawl
- Every adjacent feature above must work at the moment of citing (picker badge, copy confirmation, manuscript check) or serve AI assistants with real keys. If it needs an LLM, a cloud account or writing to the library, it is out.
- Keep verification and MCP explain-only and read-only. This is a selling point against every competitor listed here.

---

## Sources

Integrity and verification
- Zotero, "Retracted item notifications with Retraction Watch integration" (2019): https://www.zotero.org/blog/retracted-item-notification/
- Zotero forums, "Retracted Items - false positives possible?": https://forums.zotero.org/discussion/comment/334278/
- Crossref, "News: Crossref and Retraction Watch" (2023, edits 2024): https://crossref.org/blog/news-crossref-and-retraction-watch
- Crossref docs, Retraction Watch: https://crossref.org/documentation/retrieve-metadata/retraction-watch/
- Aaron Tay, "Checking for retractions & other quality signals": https://aarontay.substack.com/p/checking-for-retractions-other-quality
- scite help, Reference Check: https://help.scite.ai/zh/article/how-do-i-use-the-scite-reference-check-u52q0w
- scite review 2026 (pinkcrow): https://pinkcrow.net/ai/scite-ai-review-2026-is-it-worth-it-for-researchers/
- Recite FAQ: https://reciteworks.com/faq
- Edifix (Typefi docs): https://docs.typefi.com/docs/edifix/getting-started-with-edifix/learning-about-edifix/what-is-edifix
- Edifix retraction detection: https://support.inera.com/support/solutions/articles/11000120609-how-does-edifix-detect-retracted-articles-
- DOI content negotiation (crosscite): https://citation.crosscite.org/docs
- DataCite content negotiation: https://support.datacite.org/docs/doi-content-negotiation
- The Decoder on CiteAudit: https://the-decoder.com/hallucinated-references-are-passing-peer-review-at-top-ai-conferences-and-a-new-open-tool-wants-to-fix-that/
- CheckIfExist (arXiv 2602.15871): https://arxiv.org/html/2602.15871v1
- HALLMARK (arXiv 2607.18360): https://arxiv.org/pdf/2607.18360
- citecheck CLI (dev.to): https://dev.to/tecmindsgmbhch/i-built-a-cli-that-checks-whether-the-references-in-your-bibliography-actually-exist-6f5
- RefChecker docs: https://docsearch.algolia.com/mcp/docs/repo/markrussinovich/refchecker
- Sourcely, AI citation checkers (vendor article): https://www.sourcely.net/resources/ai-citation-checkers-catch-broken-fake-misused-references
- Grammarly Citation Finder: https://www.grammarly.com/ai-agents/citation-finder

AI assistants
- Elicit review: https://www.toolsforhumans.ai/ai-tools/elicit
- SciSpace vs Consensus (Paperguide, vendor): https://paperguide.ai/blog/scispace-vs-consensus/
- Paperpal review (Sept 2026): https://www.educatorstechnology.com/2026/09/paperpal-review.html
- Citation management with AI writing tools: https://www.casrai.org/guides/citation-management-with-ai-writing-tools
- r/perplexity_ai "Citations have gone bad": https://redlib.hackliberty.org/r/perplexity_ai/comments/1k34rug/citations_have_gone_bad
- ReadCube AI assistant: https://www.stm-publishing.com/readcube-expands-literature-management-with-new-ai-assistant-and-comprehensive-search/

MCP and Zotero AI plugins
- 54yyyu/zotero-mcp: https://github.com/54yyyu/zotero-mcp
- zotero-mcp listing (v0.1.0 snapshot): https://lobehub.com/mcp/54yyyu-zotero-mcp
- Zotero MCP complete guide 2026: https://mcp.directory/blog/zotero-mcp-complete-guide-2026
- ARIA: https://github.com/lifan0127/ai-research-assistant
- Best Zotero AI plugins comparison: https://casrai.org/compare/best-zotero-ai-plugins

Discovery
- HKUST citation mapping tools comparison: https://libguides.hkust.edu.hk/citation-chaining/citation-mapping-tools-comparison
- Semantic Scholar API: https://semanticscholar.org/product/api

Multilingual
- GB/T 7714 bilingual CSL gist: https://gist.github.com/Syize/d3af9f9a58275289acc061e0fc568df3
- Zotero forum, GB/T 7714 "et al" handling: https://forums.zotero.org/discussion/comment/332918/
- SIST 02 style: https://www.zotero.org/styles/sist02
- CSL discourse, Japanese name affixes: https://discourse.citationstyles.org/t/is-it-possible-to-render-name-part-affixes-in-japanese-author-names/1828
- Zotero forum, "Is Juris-M still active?": https://forums.zotero.org/discussion/127782/
- Zotero forum, CNE plugin: https://forums.zotero.org/discussion/127662/
