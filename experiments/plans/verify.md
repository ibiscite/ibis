# Ibis Verify: plan for an open verify engine

Dec 10, 2026

## Short answer

Yes, a narrow version makes sense, and most of it is already built. Ibis can be the open, local tool any person or AI agent calls to check four things about a reference: **it exists, its details match, it has not been retracted, and a quoted passage really is in the source.** It should not try to judge whether a paper *supports a claim*. That needs a private index of citation statements (Scite) or an AI reading papers (Consensus), and both break the integrate-not-rebuild rule.

- **Does it exist already?** In pieces. OpenAlex's own MCP server checks reference lists, but it is hosted and metered. RefChecker, Hallucinator and HalluCiteChecker are open checkers for reviewers, aimed at computer science papers. Scite and Consensus are hosted search engines with accounts. None is a local engine that also knows *your* library and PDFs, covers books, software, web links and law, and gives one stable answer shape to people, the CLI and AI apps alike.
- **Is it feasible?** Yes. Ibis already has a `verify` method and MCP tool, a manuscript `check` that tests quotes against attached PDFs, retraction, link, DOI/ISBN and open-access checks, and lookups for nine services. The work is joining these into one primitive and closing three gaps, not a new engine.
- **Can it replace Consensus or Scite?** No, and it should not try. It can replace the *checking* half of what AI science tools do, in an open, private, reproducible way, and sit beside them.

## Scope

Ibis Verify is a checker, not a search engine. It takes text someone already wrote, or an answer an AI already gave, and reports what holds up and what does not, with the evidence for each finding.

**In scope**

- Reference lists, drafts (Markdown, LaTeX, Typst, Word, OpenDocument), a pasted AI answer, a .bib file, or a list of DOIs.
- Every source type Ibis already reads: articles, books, preprints, software, datasets, web pages, and US case and statute citations.
- Checks against the person's own libraries first, then open registries, then their own attached PDFs.

**Out of scope**

- Finding new papers on a topic, ranking literature, or answering research questions.
- Saying whether a source supports a claim. Ibis can show the quoted passage on its page; a person or their AI judges the meaning.
- Any hosted service, account or server run by Ibis.

**Who it serves**

| Person | What they run | What they get |
| --- | --- | --- |
| Student or researcher | An AI-drafted bibliography or chapter | Fake and wrong references flagged before submission |
| Peer reviewer or editor | A submitted manuscript | Non-existent, retracted and mismatched references, with links |
| Journalist or policy writer | A report's reference list | Retractions, dead links and archived copies |
| Lawyer | A brief | Case citations that do not exist (through CourtListener) |
| AI agent | Its own answer, before replying | A machine-readable verdict per reference |

## The primitive

One engine method, `verify`, grown from the one that exists today. The CLI (`ibis verify`), the MCP tool, the picker, the Word pane and the Obsidian plugin all call it and show the same answer.

*Diagram: Verify asks the most local source first and stops once it has an answer (how verify works · 3 tiers, one answer)*

Input: a draft, reference list, .bib file or AI answer\
1 Local, always · depth: local, no network · Your libraries · Attached PDFs, for quotes · Zotero retraction list\
2 Identifiers · depth: identifiers · doi.org, Crossref, DataCite · PubMed, arXiv, Open Library · Retraction notices\
3 Title search · depth: full, only when asked · Crossref by text first · OpenAlex as the fallback · Only refs with no identifier\
One answer per reference · verdict, differences, notices (retraction, links, quote) and the evidence for each

Each tier runs only if the one before left a reference unanswered and the person allowed it.

**Inputs**

- `text` (a draft, reference list or AI answer) with an optional `kind`, or a `path` to a saved manuscript or .bib file, or `records` (CSL-JSON, DOIs).
- `depth`: `local` (libraries and PDFs only, never online), `identifiers` (also resolve DOIs, PMIDs, arXiv IDs, ISBNs), or `full` (also search registries by title for references with no identifier).
- `quotes`: also test quoted passages against the cited source's text.
- Which services may be asked comes from Settings, as today. A request can narrow that list, never widen it.

**Output**, one row per reference found in the input:

| Field | Holds |
| --- | --- |
| `claimed` | What the text says: authors, year, title, identifier, page, quote |
| `found` | The matching record and where it came from: library, Crossref, PubMed, arXiv, Open Library, OpenAlex |
| `verdict` | One of the verdicts below |
| `differences` | Field by field, claimed versus found (year, title, DOI, pages, authors) |
| `notices` | Retracted, corrected, expression of concern, dead link, archived copy, free copy |
| `quote` | Found on page N, close match, not found, or no source text to check |
| `evidence` | Each service asked, the identifier sent, a link a person can open, and when it was checked |

The answer also says whether the whole input was read, which services were off or unreachable, and what was skipped. A verdict is never stronger than its evidence.

**Verdicts**

| Verdict | Means |
| --- | --- |
| Verified | One record matches every detail given |
| Verified with differences | A record matches, but some details differ (wrong year, typo in title, wrong DOI) |
| Ambiguous | Several records fit; a person picks |
| Not found | No source Ibis may ask knows it. Wording says "not found", never "fake" |
| Not checked | Offline, service off, rate-limited or unreachable, with the reason |

Retraction, quote and link findings sit beside the verdict, since a real paper can still be retracted or misquoted.

## Sources and what each proves

Ibis asks the cheapest, most local source first and stops as soon as it has an answer. Every service is one Ibis already talks to, except the legal one.

| Source | Proves | Cost and limits | In Ibis today |
| --- | --- | --- | --- |
| Your libraries (Zotero, Better BibTeX, .bib, CSL-JSON) | You hold the reference; its details | Offline, instant | Yes (`verify`, `check`) |
| Zotero's retracted-items list | Retracted, with no network call | Offline | Planned (Zotero list item 4) |
| Your attached PDFs | The quote is on that page | Offline; needs indexed text | Yes (`check` with quotes, `quote` tool) |
| doi.org and Crossref | The DOI exists; publisher metadata; retractions, corrections and Retraction Watch records | Free, no key | Yes, DOI only in `verify`; retraction is a separate method |
| DataCite | Datasets and software DOIs | Free | Yes, through doi.org |
| PubMed | PMIDs and medical articles | Free; rate limited | Yes (lookup) |
| arXiv | Preprint IDs | Free; slow | Yes (lookup) |
| Open Library | ISBNs and books | Free | Yes (lookup) |
| OpenAlex | Title search for references with no identifier | Free key gives a daily budget; searches cost, single-record reads are free | Yes (lookup), no key yet |
| Unpaywall | Where a free copy lives | Free, needs an email | Yes (`open_access`) |
| Websites and Wayback | Link works; archived copy | Free | Yes (`dead_link_check`, `archive_link`) |
| CourtListener | A US case citation exists | Free account token; 60 citations a minute, 250 per request ([docs](https://wiki.free.law/c/courtlistener/help/api/rest/v4/citation-lookup)) | No; Ibis only parses legal citations |

Since January 2025 Crossref's API carries Retraction Watch's records, so one free call gives both publisher and Retraction Watch notices ([Crossref](https://www.crossref.org/blog/retraction-watch-retractions-now-in-the-crossref-api/)). OpenAlex now meters its API: without a key a caller gets 10 requests a second and a small daily budget, single-record reads are free, and searches cost $0.001 each ([OpenAlex](https://help.openalex.org/api/authentication/), [pricing](https://help.openalex.org/access/pricing/)). So Ibis should search Crossref first and use OpenAlex as the fallback.

## What exists today

The gap Ibis can fill is local, private and broad. Other tools are hosted, or narrow, or need an AI model to work.

| Tool | What it does | Open | Local | Knows your library | Needs AI |
| --- | --- | --- | --- | --- | --- |
| [OpenAlex MCP](https://help.openalex.org/access/pricing/) | Resolves reference lists against OpenAlex | Data yes, server hosted | No | No | No |
| [Scite](https://claude.com/marketplace/connectors/scite) | Search with supporting and contrasting citation statements | No | No | No | Yes |
| Consensus | Search and answers over 400M papers | No | No | No | Yes |
| [Claude Science](https://paper-banana.org/blog/claude-for-science) | AI workbench; reviewer agents check citations | No | App | No | Yes |
| [RefChecker](https://github.com/markrussinovich/refchecker) | Checks paper references against Semantic Scholar, OpenAlex, Crossref, DBLP; MIT | Yes | Partly | No | Optional |
| [Hallucinator](https://www.bu.edu/eng/2026/06/17/fictional-bibliographies/) | Flags fabricated citations for peer reviewers; 13 sources | Yes | Yes | No | No |
| [HalluCiteChecker](https://arxiv.org/abs/2604.26835) | Offline hallucinated-citation toolkit; Apache 2.0 | Yes | Yes | No | No |
| [CourtListener](https://free.law/2024/04/16/citation-lookup-api/) | Checks US case citations in a block of text | Yes | No | No | No |

**What Ibis already has**

- `verify` (engine method and MCP tool): reads pasted citations or a reference list, matches each against the libraries, flags year, DOI, title and page mismatches, and resolves up to 8 explicit DOIs online. It never adds a reference.
- `check` (manuscript): every citation key in Markdown, LaTeX, Typst, Word or OpenDocument, against libraries and a reference set, and with `quotes` each quotation against the cited PDF's page.
- Online checks, each its own MCP tool: `retraction_check`, `dead_link_check`, `archive_link`, `open_access`, `check_identifiers`, `suggest_names`, `lookup`.
- Every service is off until turned on, one switch each, and lookups send only the identifier.

**Gaps that block the idea**

1. References with no identifier, which is most AI-invented ones, are never searched online. `verify` resolves explicit DOIs only.
2. Retraction, link and quote findings live in separate methods, so an agent has to call four tools and merge the answers itself.
3. Ibis's web client turns off proxies and uses its own certificate list, so it fails on hospital, university and company networks that route traffic through a proxy. A verifier for those users must work there.

## Limits and what not to build

Verify must be honest about what it cannot know, and it must never slow down someone who only wants to cite.

**Honest limits**

- "Not found" means no source Ibis may ask knows it. Grey literature, local reports, new books and non-English works are often missing from open registries.
- A quote check proves the words are on the page, not that the source means what the writer claims.
- Title matching can be fooled by near-identical titles. Ibis reports Ambiguous rather than guess.
- Results depend on services that change, meter or go down. Each answer names what was asked and when.

**Keeping basic users fast**

- Verify runs only when someone asks: a command, a tool call, a menu item. Nothing runs in the background or at startup.
- `local` depth is the default for people. Agents get `identifiers` when online actions are on. `full` is always explicit.
- One request is capped (today 100 citations and 8 online calls), with clear "more" counts so an agent can continue.

**Do not build**

- A search engine, full-text index or ranking of the literature.
- AI summaries, claim-support scores or any model inside Ibis.
- A hosted API, accounts, or a shared cache of other people's checks.
- Downloading paywalled text, scraping Google Scholar, or storing fetched full text.
- Silent fixes. Fixes go through the existing before/after review with Undo.
- A new file format. The answer is plain JSON described by the engine's schema, with CSL-JSON for records.

## First small slice

Engine, CLI and MCP first, then as far into the apps as the slice allows. It turns today's `verify` into the answer an AI agent needs after writing references.

1. **Find references with no identifier.** For each reference without a DOI, search Crossref by its text, then OpenAlex if Crossref is off or finds nothing. Accept a match only when title, first author and year agree; otherwise report Ambiguous or Not found.
2. **Fold in retraction.** Every DOI found, claimed or matched, gets its Crossref update notices in the same call. Reuse the existing retraction code.
3. **One verdict shape.** Add `verdict`, `differences`, `notices` and `evidence` to each row, keeping today's fields.
4. **Surface it.** `ibis verify` reads a file or standard input. The MCP `verify` tool gets an output schema, read-only and open-world hints, and a description that tells an agent when to call it.
5. **Test it.** Recorded answers from each service, invented references only, including invented fakes and a retracted DOI fixture. One live check from the cloud on hosts the environment already allows.

Then, in order: US case citations through CourtListener (a token field in Settings, like the Unpaywall email); a Check References item in the Mac app and Word pane; quote checks against a legal free copy fetched on request and discarded; quotes against local PDFs inside `verify`; the offline Zotero retraction list; the proxy fix.

## Open questions

Each has a recommendation; the product calls are the maintainer's.

- [x] **One app or a separate tool?** Keep it as `verify` inside Ibis (recommended), or also ship a slim "Ibis Verify" command and MCP server for people who only want checking. - one app always light robust powerful and flexible
- [x] **Quote checks without your own PDF?** When the cited work has a legal free copy (Unpaywall), may Ibis fetch it, check the quote in memory, and discard it? Recommended: yes, only when asked each time. - yes
- [x] **How far may AI apps go by default?** Recommended: identifiers by default when online actions are on; title search only after the person allows it once. - yes
- [x] **OpenAlex key.** Stay keyless and lean on Crossref (recommended), or offer a field for a free OpenAlex key for heavy users. - Yes
- [x] **Legal citations.** Add CourtListener for US cases now, or later once the core lands (recommended: later). - now
- [x] **Where people see it first.** Engine, CLI and MCP first (recommended), then a Check References item in the Mac app and Word pane. - Yes as far as we can go not just backend

## Sources

Pages opened on 2026-12-10: [Crossref: Retraction Watch in the API](https://www.crossref.org/blog/retraction-watch-retractions-now-in-the-crossref-api/) · [OpenAlex authentication](https://help.openalex.org/api/authentication/) · [OpenAlex pricing](https://help.openalex.org/access/pricing/) · [MCP tool annotations](https://blog.modelcontextprotocol.io/posts/2026-03-16-tool-annotations/) · [Scite connector](https://claude.com/marketplace/connectors/scite) · [Claude Science overview](https://paper-banana.org/blog/claude-for-science) · [RefChecker](https://github.com/markrussinovich/refchecker) · [Hallucinator](https://www.bu.edu/eng/2026/06/17/fictional-bibliographies/) · [HalluCiteChecker](https://arxiv.org/abs/2604.26835) · [CourtListener citation lookup](https://free.law/2024/04/16/citation-lookup-api/). Ibis code read at main 3ce309c: `crates/ibis-engine/src/service/verification.rs`, `crates/ibis-engine/src/online/`, `crates/ibis-cli/src/mcp/tools.rs`.
