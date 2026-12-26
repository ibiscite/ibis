# Open-source and technical-writing citation tools (LaTeX, Typst, Pandoc, editors)

Research for Ibis, 2026-10-19. Scope: JabRef, BibDesk, KBibTeX, Overleaf, TeXstudio, TeXworks, VS Code (LaTeX Workshop, Citation Picker for Zotero and relatives, Pandoc Citer, Quarto), Quarto/RStudio visual editor, Pandoc citeproc syntax, Typst (bibliography, Hayagriva, web app, Tinymist), Emacs (citar, org-cite, ebib, helm/ivy-bibtex), Vim/Neovim (vimtex, telescope-bibtex, zotcite), Zettlr.

Method and caveats: web research from official docs, changelogs, READMEs and forums. The shared web-search budget ran out partway through. Some items below are therefore marked **unverified**: they come from prior knowledge or could not be confirmed on a primary page. Licences and prices are marked unverified unless a source was read. Quotes are short and linked in the Sources list.

## Summary table

| Tool | Type / platforms | Licence / price | How you find a reference | Search fields | Output / insertion | Formatted citations (CSL) | Notable gap |
|---|---|---|---|---|---|---|---|
| JabRef 6.0 (beta, 2026) | Java reference manager; Win/macOS/Linux | MIT (unverified); free | Main table search; CAYW endpoint; push (Ctrl+L) | All fields | Push to 11 editors; CAYW HTTP at `localhost:23119/better-bibtex/cayw` in BibLaTeX/natbib/Pandoc/Typst/MMD/JSON | CSL and .bst in LibreOffice; Zotero-compatible fields in .odt (2026) | Push behaviour depends on editor and cite command; LibreOffice integration fragile with odd keys |
| BibDesk 1.9.x | macOS BibTeX manager | BSD; free | Table search; autocompletion from inside other apps | Title, author, citekey, keywords | Copy/drag gives `\cite{k1,k2}`; custom cite strings; services | None (BibTeX .bst preview only; no CSL) | macOS only; system-wide autocomplete input manager gone since 10.5 |
| KBibTeX 0.10 | KDE BibTeX editor; Linux (Win/mac builds unverified) | GPL (unverified); free | Table search, online search | Several fields | "Send to LyX/Kile" inserts `\cite{}` | No | Last release more than 4 years ago |
| Overleaf | Web LaTeX editor | Freemium; Zotero/Mendeley/ReadCube link and advanced search are Premium | `\cite{` autocomplete | Free: **keys only**. Premium: key, author, title, journal, year | Key at cursor; Premium can pull single references into project .bib (since Mar 2025) | BibTeX/BibLaTeX at compile time | Key-only search on free plan; linked-file refresh limited to the uploader |
| TeXstudio 4.x | Qt LaTeX IDE; Win/macOS/Linux | GPL (unverified); free | `\cite{` completion from .bib | Keys (unverified whether author/title searched) | `--insert-cite` CLI used by JabRef and others; cursor-aware | No | No built-in library search by author/title (unverified) |
| TeXworks 0.6.x | Minimal TeX editor; Win/macOS/Linux | GPL (unverified); free | Insert Citation dialog (Ctrl+Shift+C) from .bib, since 0.6.3 (2019) | Filter box | Inserts `\cite{}` | No | Filter broke in a 2021 build (since fixed, unverified) |
| LaTeX Workshop (VS Code) | Extension | MIT (unverified); free | `\cite{` IntelliSense, inline or "browser" dropdown | Key, title and other fields via `filterText` (first 128 chars) | Key at cursor | No | Ignores .bib above 5 MB by default; updates on save |
| Citation Picker for Zotero (VS Code, mblode) | Extension; desktop VS Code and forks | MIT; free | Alt+Shift+Z opens Zotero's own CAYW picker (needs BBT) | Zotero quick search | Pandoc/BibLaTeX/natbib/Typst/formatted via BBT; falls back to clipboard with reason | Via Zotero Quick Copy style | Needs Zotero + BBT running; does not maintain .bib |
| Quarto / RStudio / Positron visual editor | IDE feature | Open source (unverified licences); free | Insert Citation dialog (Shift+Cmd+F8) or `@` completion | Bibliography, Zotero local/web, DOI, Crossref, DataCite, PubMed | Inserts `[@key]` and writes entry to the document's bibliography | Pandoc citeproc at render | Weak in source mode; search "truly truly terrible" (2022 user); duplicate entries |
| Pandoc citeproc | Converter | GPL (unverified); free | n/a (syntax) | n/a | `[see @k, p. 3; @k2]`, `-@k`, `@k [p. 3]` | Any CSL | Defines the de facto Markdown citation syntax |
| Typst 0.15 + Hayagriva 0.10 | Compiler (CLI, web app) | Apache-2.0 compiler; Hayagriva MIT/Apache; web app Pro needed for Zotero/Mendeley sync | `@key` completion in web app/Tinymist | Keys; titles shown (unverified) | `@key`, `@key[p. 7]`, `#cite(<k>, form: "prose")` | Built-in CSL engine (Hayagriva) with 2,600+ styles | CSL edge-case bugs; multiple bibliographies only since 0.15 (June 2026) |
| Emacs: citar (+ org-cite) | Emacs package | GPL-3 (unverified); free | completing-read (Vertico etc.) | Author, date, title, key, type, tags; has:file / has:notes | org-cite, LaTeX, Pandoc; prefix/suffix editing | Via org-cite processors (CSL via citeproc-el) | Emacs-only; needs exported .bib/CSL-JSON |
| Emacs: ebib, helm-/ivy-bibtex | Emacs packages | free (licences unverified) | Database UI / helm or ivy search | Author, title, year, key | Format per mode | No (ebib none; bibtex-completion none) | No org-cite processor in helm/ivy-bibtex; mode-specific format friction |
| vimtex | Vim/Neovim plugin | MIT (unverified); free | `\cite{` omni-completion | Author, title, year, key via regex match string | Key at cursor | No | LaTeX only; parser backend choice affects speed |
| telescope-bibtex.nvim | Neovim plugin | free | `:Telescope bibtex` | author, year, title (configurable) | key, full entry, field, or template-formatted citation | No (template only, "not currently possible" to ask for APA etc.) | .bib files must sit under CWD or be listed |
| zotcite | Neovim plugin | GPL-3; free | `@` + author/title in insert mode; `:Zseek` | First author surname, title | Keys for Markdown, Quarto, Rmd, LaTeX, Typst | No | Reads a **copy** of Zotero's SQLite; works with Zotero closed |
| Zettlr 3.x | Markdown editor (Electron); Win/macOS/Linux | GPL-3 (unverified); free | `@` autocomplete | Keys (documented); author/title unverified | Pandoc syntax, three cite styles | citeproc-js in app; preview always Chicago | One library at a time; only first `bibliography:` file used |

## JabRef

- **What / platforms / price**: Java desktop reference manager for BibTeX/BibLaTeX libraries; Windows, macOS, Linux; free and open source (MIT, unverified). Current line: 6.0 betas (6.0-alpha.6 in May 2026, 6.0-beta.1 around Sept 2026).
- **Push to application**: select entries, Ctrl+L (or toolbar button) sends a citation to the configured editor: Emacs (via `emacsclient -n -e`), LyX, Kile, Sublime Text, Texmaker, TeXShop, TeXstudio (default), TeXworks, vim, VS Code, WinEdt. The "Cite command" setting is a template such as `\cite{key1,key2}` or `[@key1,@key2]`, so Pandoc output is possible. Pushing again extends an existing citation. For TeXstudio this uses TeXstudio's `--insert-cite` command line (see TeXstudio).
  - Complaint (2020, JabRef 5.2 + TeXstudio): one-at-a-time pushes merge into `\cite{a, b, c}` with `\cite` but become `\citep{a}\citep{b}\citep{c}` with `\citep`; maintainer: "Indeed interesting behaviour", no resolution in the thread. Shows how insertion behaviour silently varies by target.
  - Windows Emacs needs a running daemon. Communication with LyX/vim is not documented.
- **Cite As You Write (CAYW)**: JabRef runs an HTTP server on the **same path and port as Better BibTeX** (`http://localhost:23119/better-bibtex/cayw`), so editor plugins written for BBT can talk to JabRef. Parameters: `probe`, `format` (biblatex default with `command=autocite`; natbib, latex, cite, citep, citet, mmd, pandoc, typst, simple JSON), `clipboard`, `application`/`texstudio`, `selected`, `select`, `librarypath`. Unknown formats fall back to BibLaTeX. 6.0-beta.1 added validation of `librarypath` and a consent prompt before opening local files.
- **HTTP server (6.0-beta.1)**: `POST /libraries/{id}/entries` accepting CSL-JSON, library querying, group listing; a plain-text `JABREF/1 PING` -> `PONG` liveness probe.
- **Citation key generator**: patterns per entry type (default `[auth][year]`), modifiers (`:abbr`, `:lower`, `:truncateN`, `:regex(...)`, `:(fallback)`), markers (`[authN]`, `[shorttitle]`, `[camelN]`, `[firstpage]`...), uniqueness suffixes a-z, post-generation regex, removal of unwanted characters (6.0 defaults include `?!;^$` and backtick). 6.0-beta.1 normalises super/subscript characters and generates keys for imports with empty keys.
- **Integrity checks** (Quality -> Check integrity; also `jabkit check` CLI with errorformat or GitHub Actions annotations in 6.0-beta.1). Checkers in source: ASCII/HTML/ampersand characters, BibTeX entry type, citation key present/valid/duplicate/deviates from pattern, DOI validity and duplicates, ISBN/ISSN, dates, years, months, pages, edition, person names, brackets, booktitle containing year/pages/country, journal not in abbreviation list, LaTeX validity, URL in wrong field, file links, Unicode canonical composition.
- **LibreOffice integration**: insert citations and bibliography into Writer with JStyles, and since 2024 CSL styles. 2025 bug: CSL bibliography "No cited entries found in document" because reference marks were not detected for a particular citation-key format (fixed by PR). 2026 GSoC work: "Zotero compatibility mode" that reads and writes Zotero-readable citations in .odt, infers styles from the document, fixes numeric citations in footnotes, adds author-year / author-only / year-only "cite special".
- **AI**: chat with PDFs, summaries, local embedding models (6.0). No MCP server found in release notes.
- **Strengths**: free, cross-platform, editable library, many integrations, CAYW compatibility, strong data-quality tooling.
- **Weaknesses**: Java UI and a long 6.0 alpha/beta cycle; push behaviour depends on each editor; you must keep JabRef running; it is a library editor, not a quick global picker.

## BibDesk

- macOS-only BibTeX manager, BSD licence, free; 1.9.10 released 19 Jan 2026, project page lists 1.9.13 (requires macOS 10.13+).
- Citing: copy a publication and paste into any editor to get `\cite{key}`; drag and drop; multi-select produces `\cite{k1,k2}` (or separate commands); "Custom Citation Strings" drawer for other commands. Autocompletion: in Cocoa text views type `\cite{bib` then F5 to search **title, author, citekey and keywords** of open .bib files; launches BibDesk if needed. The input-manager plugin is not installed on macOS 10.5+, so cross-app completion depends on editors (TeXShop etc.) calling BibDesk's API. `x-bdsk://citekey` URLs link back to entries.
- No CSL and no built-in citation styles; formatted output via .bst previews and templates (rich-text copy).
- Lesson: completion that matches author/title (not just key) has existed since 2004; macOS removed the system hook that made it work everywhere.

## KBibTeX

- KDE BibTeX editor; latest listed release 0.10.0 (more than four years old). Online search (Google Scholar, ACM, IEEE, arXiv), duplicate finding/merging, BibTeX/RIS/ISI import/export.
- Citing: it is Kile's default .bib viewer; select entries and choose "Send to LyX/Kile" to insert `\cite{...}` at the cursor. LyX integration exists (mechanism not documented; LyX normally uses its "lyxpipe").
- Low activity; relevance to Ibis is mainly as another "send key to editor" pattern.

## Overleaf

- Web LaTeX editor; freemium SaaS (open-source Community Edition, AGPL, unverified). Premium price not checked.
- Citing: type `\cite{` and start typing. **Simple search (free) matches citation keys only**; Overleaf's own docs suggest that for title words you need **advanced search, a Premium feature** (key, author, journal, title, year, date).
- Reference managers: Zotero, Mendeley and Papers/ReadCube (added 5 Mar 2025) are Premium. Two workflows: (1) classic full-library import as a read-only linked .bib; (2) new (2025) "pull" of individual references found inline, written into the project .bib, editable by all collaborators and keeping the .bib minimal.
- Complaints: Zotero group linking: collaborators cannot refresh the linked file "as they aren't the one who uploaded it" (Zotero forums, 2023-2025, repeated reports). Users moving references between Zotero and Overleaf need Premium.
- Lessons: free-tier key-only search is a widely felt gap; "only references actually cited end up in the .bib" is a valued feature.

## TeXstudio and TeXworks

- **TeXstudio** (Qt, cross-platform, free): `\cite{` triggers completion of keys from the project's .bib files and marks unknown citations (details of matched fields unverified; widely reported as key-based). The toolbar inserts `\cite{}` with empty arguments. Most important for Ibis: TeXstudio's CLI `--insert-cite citation` "pushes a bibtex key to TeXstudio, that will be inserted at the cursor position... intended as an interface for external bibliography managers". It accepts a full command or a bare key, accepts comma lists, and **detects when the cursor is already inside a citation macro and inserts only the key**. JabRef and Zotero tools use it.
- **TeXworks**: since 0.6.3 (Mar 2019) "a dialog to insert citations from a BibTeX file" (Ctrl+Shift+C) with a filter box. 2021 report (0.6.6 in MiKTeX): "the filter box has no effect on the list", forcing scrolling through long lists.
- Lesson: a reliable per-editor insertion command (TeXstudio) beats keystroke simulation; Ibis can use it as a targeted insertion route.

## VS Code ecosystem

- **LaTeX Workshop** (James-Yu): `\cite` completion from bib files found via `\bibliography`/`\addbibresource`, `latex.bibDirs` and `kpsewhich`. `intellisense.citation.type`: `inline` (default) or `browser` (dropdown). `citation.label` shows key, title or author. Filtering uses `filterText` = key + title + other fields, but VS Code only uses the first 128 characters. **Files over 5 MB are ignored by default** (`bibtex.maxFileSize`); large files "may cause temporary freezing". Updates on save unless aggressive mode (1000 ms delay).
- **Citation Picker for Zotero** (mblode.zotero, v0.2.0, 2026): Alt+Shift+Z calls BBT's CAYW endpoint and inserts the result; formats configured/auto/pandoc/biblatex/natbib/typst/formatted-citation/formatted-bibliography; `auto` picks BibLaTeX for TeX, Typst for Typst, Pandoc otherwise. Notable robustness design: it remembers the original document; **if the document changed or closed while picking, the citation goes to the clipboard "with an explanation"**; HTTP error pages are never inserted; timeout setting (10-1800 s); ignores proxy variables. Known issues: Zotero 7 Flatpak crash on Linux unresolved; Zotero must be running. Does not trim or maintain a .bib file: a Sept 2025 Zotero forum user wanted it to keep a minimal .bib of cited items (they tried Zotex, vscode-zotero-latex, vscode-zotero; "Zotero Cite" reportedly does it on Windows). A fork (mvuorre) adds writing entries to `.bib` (2025 blog; fork installed from VSIX).
- **Pandoc Citer** (notZaki): `@` completion for Markdown from bibliography files referenced in YAML (details unverified; could not reach a primary page after the search budget ran out).
- **Quarto VS Code / Positron visual editor**: shares the RStudio visual editor citation UI (see next section) (unverified for exact parity).

## Quarto / RStudio / Positron visual editor

- Insert Citation dialog (Insert -> Citation, Shift+Cmd+F8): sources = document bibliography, **Zotero local (detected automatically when Zotero desktop is installed)**, Zotero web API (RStudio Server), Zotero groups (opt-in), **DOI lookup**, Crossref, DataCite and PubMed search. Multi-select, editable ID before insert. Typing `@` or `[@` in the visual editor opens completion including Zotero items. Selected references are written into the document bibliography automatically; BBT keys optional.
- Complaints: Posit forum (Sept 2022): citations insertable easily only from the visual editor, search "truly truly terrible", duplicate copies in the .bib, BBT option "very non-intuitive, and I think probably brittle". 2025 blog: source mode is harder; needs extra extensions.
- Lessons: DOI paste-to-cite and auto-adding the entry to the project bibliography are loved; both conflict with Ibis's read-only rule unless the output is a new file the user chooses (see Lessons).

## Pandoc citeproc syntax (reference for Ibis output)

- `[@doe99; @smith2000]` multiple; `[see @doe99, pp. 33-35 and *passim*; @smith04, chap. 1]` prefix/locator/suffix; `[-@smith04]` suppress author; `@smith04 [p. 33]` author-in-text with locator.
- Keys: start with letter, digit or `_`; may contain alphanumerics and single internal `:.#$%&-+?<>~/`; trailing punctuation is not part of the key; otherwise wrap in braces `@{...}` (recommended for URL keys). Ibis must brace-quote keys that would otherwise be truncated (for example `Foo_bar--baz`, keys ending in `.`).
- Locator terms come from CSL locale files; braces force or prevent locator parsing (`[@smith{}, 99 years later]`). `reset-citation-positions` class on chapter headings.

## Typst

- **Citing**: `@key`, `@key[p. 7]` supplement, multiple `@a @b`; `#cite(<key>, form: "prose" | "author" | "year" | "full" | none)`; keys with slashes need `#cite(label("..."))`. A `#bibliography("refs.bib")` call is required. Bibliography sources: BibLaTeX `.bib` and Hayagriva `.yml`. Styles: built-in CSL styles or a path to a CSL file.
- **Typst 0.15.0 (15 June 2026)**: multiple bibliographies per document (`target`, `group` parameters), BibLaTeX name options, numeric months, language-aware sorting, better CSL interop (Hayagriva 0.10), several style names renamed (old names warn).
- **Hayagriva**: Rust crate (MIT OR Apache-2.0, v0.10.1), YAML bibliography format plus BibTeX/BibLaTeX parsing, CSL processor via `citationberg`, "all styles provided in the official CSL repository, currently over 2,600". **Directly reusable by Ibis's Rust core** for formatted CSL citations (licence compatible with AGPL).
- **Gaps/complaints**: BibTeX types mapped through Hayagriva types (`@incollection` -> anthology, `@booklet` -> misc) cause CSL mismatches: repeated book titles in chapters (hayagriva #309), stray `,.` punctuation (#466, May 2026), `@inbook` not recognised as `chapter` (fixed Oct 2025); "The same .bib files rendered correctly in Pandoc". BibTeX `alpha` labels impossible with CSL (thread 2025). Third-party Pergamon (Aug 2025) reimplements BibLaTeX-like bibliographies in Typst without CSL. Feature requests to cite a DOI directly without a reference manager (June 2025).
- **Typst web app**: "Sync from Zotero/Mendeley" creates a **read-only BibLaTeX file** refreshed about every five minutes; creating it needs **Typst Pro**; sync stops if the creator leaves or disconnects; collection picker "somewhat hidden" (forum 2024). Some PhD users still export .bib manually.
- **Tinymist** (language server): completion of labels and bibliography keys, hover and go-to-definition for references (field detail shown in completion unverified).
- Lesson: Typst users get citations by key and need key discovery by author/title outside the editor; Ibis already emits Typst syntax and should support `@key[supplement]` and `#cite(label("..."))` for odd keys.

## Emacs

- **citar**: completing-read picker (Vertico/Orderless), searchable author/editor, date, title, key, type, tags; indicators for files/notes/links/cited-in-buffer and filters `has:file`, `has:notes`; templates control layout; reads BibTeX, BibLaTeX and **CSL-JSON**; caches per bibliography file and refreshes on change ("indicator predicates run across the whole library each time the UI opens"). Inserting: org-cite processor (context-aware insert/edit, styles like `bare`, `caps`, `full`, prefix/suffix update), LaTeX (natbib/BibLaTeX via AUCTeX), Pandoc Markdown. Embark actions (open PDF, notes, entry, open in Zotero via BBT). Does not support cross-references.
- **helm-bibtex / ivy-bibtex** (bibtex-completion): older, widely used; no org-cite processor. 2023 mailing-list complaint: getting the right org-ref link format required giving up ivy-bibtex's other actions ("The only working solution I have found is to use org-ref's own cite function").
- **ebib**: full BibTeX database manager inside Emacs with citation insertion into the current buffer.
- **org-cite**: built-in Org citation syntax `[cite/style:pre @key suf]` with export processors (basic, CSL, natbib, BibLaTeX).
- Lesson: power users expect action menus on a found reference (open PDF, open in Zotero, copy key, copy formatted). Ibis can offer the non-writing subset.

## Vim / Neovim

- **vimtex**: `\cite{` omni-completion (Ctrl-X Ctrl-O) is "smart": the typed text is a regex matched against a string built from author, year and title (`\cite{Knuth 1981`, `\cite{algo`, `\cite{Don.*Knuth` all find `knuth1981`); `simple` mode matches keys only and works better with autocomplete plugins. Bib parser backends: `bibtex` (fastest, "hacky"), `vim` (slowest), `lua` (Neovim, fast), `bibparse`.
- **telescope-bibtex.nvim**: fuzzy picker over author/year/title (configurable, can add `label`), formats `tex`/`markdown`/`plain`/custom by filetype; Enter inserts key, Ctrl-E full entry, Ctrl-C formatted citation from a single template `{{author}} ({{year}}), {{title}}.`; "it is not currently possible to just ask for a usual style such as Chicago, APA". .bib files must be under CWD (depth 1) or in `global_files`; optional context detection from document YAML or `\addbibresource`.
- **zotcite** (jalvesaq, GPL-3, 262 stars, active 2026): Zotero integration for Markdown, Quarto, Rmd, LaTeX, Rnoweb, **Typst**. Type `@` plus first author's surname or title; `:Zseek`; open PDF; extract Zotero annotations and notes. Requires Zotero 8+ and `sqlite3`; **copies Zotero's SQLite database to a temp directory when it changes**, so it works without Zotero running and without BBT (key types: template keys, BBT keys, or Zotero item keys shown with virtual text). Trade-offs documented honestly: template keys change suffix letters if a duplicate is deleted.
- **cmp-zotcite / telescope-zotero.nvim**: completion source and picker variants (details unverified).

## Zettlr

- Markdown editor (Electron, cross-platform, free; GPL-3 unverified). Library: CSL-JSON or BibTeX file (BBT "Keep updated" auto-export recommended); BibTeX converted internally to CSL-JSON.
- Citing: type `@` for autocomplete, arrows + Tab; highlighted entry shows full details. Three insertion styles (`[@Key, p. 123]`, `@Key`, `@Key [p. 123]`) with cursor placed for locator. CSL styles global or per project; **in-editor preview always uses Chicago**, so numbered styles look different on export. Only the first file of a `bibliography:` list is used; files in defaults are not loaded.
- Complaints: large Zotero libraries and slow BBT exports historically hurt Zettlr/citr workflows (2019-2020: 13k items taking 30-40 min to export, citr reconnect ~2 min for 4,100 items; BBT later cut exports to seconds).

## Cross-cutting complaints and gaps

1. **Key-only search**: Overleaf free tier, TeXstudio (unverified), many LSP completions. Users must remember keys. Tools that match author/title (vimtex smart mode, citar, telescope-bibtex, BibDesk, zotcite) are praised.
2. **Need Zotero running or a fresh export**: BBT CAYW pickers, JabRef CAYW, Overleaf/Typst sync (paid, read-only, delayed). zotcite's SQLite copy is the notable exception.
3. **Insertion differs by target and fails silently**: JabRef push/TeXstudio `\citep` inconsistency; Citation Picker for Zotero is a counter-example (falls back to clipboard with explanation).
4. **Bibliography upkeep**: users want only cited entries in the project .bib (Overleaf's pull model, VS Code requests, Quarto writes entries but duplicates them).
5. **Large libraries**: LaTeX Workshop ignores bibs over 5 MB by default; old Zettlr/citr slowness; citar caches.
6. **CSL fidelity differs between engines**: Typst/Hayagriva vs Pandoc/citeproc output differs for the same .bib (chapter types, punctuation).
7. **Paywalled conveniences**: Overleaf Premium (reference manager linking, advanced search), Typst Pro (sync).

## Lessons for Ibis

| Feature / pain point | Verdict | What Ibis should do and why |
|---|---|---|
| Key-only autocompletion (Overleaf free, LSPs) | Complement | Ibis's core value: search author, title, year, key and tags across all editors, free and offline. Say so plainly in README. |
| vimtex/citar multi-field matching, Orderless-style tokens | Adopt-rethought | Token-AND matching across fields in any order (`knuth 1981 algo`), plus field filters (`author:`, `year:`) later; keep ranking deterministic. |
| BBT CAYW endpoint, also cloned by JabRef | Adopt-rethought | Ibis's planned CAYW-compatible endpoint means VS Code (Citation Picker for Zotero), Neovim, Emacs and Sublime plugins work unchanged. Match path, `probe`, `format` names (pandoc, biblatex, natbib, typst, mmd, json) and fallbacks. Bind to 127.0.0.1 with a token; note that BBT clients send no token, so document the trade-off in an ADR. Never answer on 23119 while Zotero or JabRef is there; use a different port with a config hint. |
| Citation Picker's "clipboard with an explanation" fallback | Adopt | Matches Ibis's "copied with reason" rule; reuse the idea that the target is the window active when the picker opened, and do not redirect if focus changed. |
| TeXstudio `--insert-cite` (cursor-aware) | Adopt-rethought | Use as a targeted insertion route for TeXstudio when detected, instead of simulated paste; fall back to clipboard with reason. |
| JabRef push inconsistency by cite command | Skip the pattern | Ibis should produce the whole citation string itself (all selected keys in one command) and not depend on editor-side merging. |
| zotcite reading a copy of zotero.sqlite | Adopt-rethought | Confirms demand for closed-Zotero reading; copy-then-read (or SQLite read-only with immutable flag) avoids locks and never writes. Watch schema versions; report unknown schema as a LoadWarning. |
| Hayagriva + citationberg (Rust, MIT/Apache, 2,600+ CSL styles) | Adopt (evaluate) | Strong candidate for Ibis's formatted CSL citations in the Rust core. Known Hayagriva quirks (incollection, punctuation) must be covered by fixtures; compare against citeproc output in tests. |
| Typst syntax details (`@key[p. 7]`, `#cite(label("a/b"))`, forms) | Adopt | Emit `#cite(label("..."))` when a key contains characters invalid in `@` labels; support supplement for page numbers and `form: "prose"`. |
| Pandoc key rules (brace keys) | Adopt | Escape/brace keys that Pandoc would truncate; add fixtures for `--`, trailing `.`, URL keys. Locator and `-@` suppress-author in the multi-reference UI. |
| JabRef LibreOffice key-format bug | Adopt (test) | Add hostile-key fixtures (Unicode, punctuation, very long) to every output format and future word-processor add-ins. |
| JabRef integrity checks | Adopt-rethought | Template for Ibis's explain-only health checks: duplicate keys, duplicate DOIs, invalid DOI/ISBN/ISSN, missing year/author, unbalanced braces, HTML/non-NFC characters, keys Pandoc/Typst cannot parse. Explain, never fix. |
| Citation key generator (JabRef, BBT) | Skip | Generating keys implies writing to libraries. Only warn when keys are missing or collide. |
| Overleaf/Quarto "add only cited entries to the project .bib" | Complement (later) | Optionally copy the selected entry's BibTeX/CSL-JSON to the clipboard or export a new file of cited items; never edit the user's existing .bib. |
| Quarto DOI lookup, Crossref/PubMed search | Skip for now | Network; only within the planned opt-in verification ADR. |
| Action menu on a found item (citar/Embark, zotcite) | Adopt-rethought | Small, read-only actions: copy key, copy formatted citation, copy BibTeX entry, open PDF/attachment, open in Zotero (`zotero://select`). |
| Large-library performance (LaTeX Workshop 5 MB cap, Zettlr/citr history) | Adopt | Benchmark fixture with 50k entries; index once, refresh incrementally on file change; never silently skip a big file (warn instead). |
| Overleaf/Typst sync limits (paid, read-only, delayed, owner-bound) | Complement | Ibis cannot insert into browser editors directly today; clipboard output with the right syntax already helps Overleaf and Typst web users. Browser extension later. |
| Preview mismatch (Zettlr always Chicago) | Adopt | Ibis preview must use the same style and engine as the copied output. |
| Emacs/Vim native tools | Complement | Do not compete inside these editors; offer CAYW and the CLI as integration points and document recipes. |

## Sources

- JabRef push to applications: https://docs.jabref.org/cite/pushtoapplications
- JabRef CAYW: https://docs.jabref.org/cite/cite-as-you-write
- JabRef citation key patterns: https://docs.jabref.org/setup/citationkeypatterns
- JabRef integrity checks doc: https://docs.jabref.org/finding-sorting-and-cleaning-entries/checkintegrity ; checker list from source: https://github.com/JabRef/jabref (jablib/src/main/java/org/jabref/logic/integrity/)
- JabRef 6.0-alpha.6 (14 May 2026): https://blog.jabref.org/2026/05/14/JabRef6-0-alpha6/
- JabRef 6.0-beta.1 notes: https://newreleases.io/project/github/JabRef/jabref/release/v6.0-beta.1
- JabRef LibreOffice improvements (15 Aug 2026): https://blog.jabref.org/2026/08/15/Improved-LibreOffice-Intergration/
- JabRef LibreOffice CSL bug (Feb 2025): https://discourse.jabref.org/t/error-when-connecting-to-libreoffice/5431
- JabRef push complaint (2020): https://discourse.jabref.org/t/push-to-application-citation-format-should-not-depend-on-cite-command/2360
- BibDesk: https://bibdesk.sourceforge.io/ ; inserting citations: https://bibdesk.sourceforge.io/applehelp/BibDeskHelp_52.html ; autocompletion/service: https://bibdesk.sourceforge.io/manual/BibDeskHelp_56.html ; https://en.wikipedia.org/wiki/BibDesk
- KBibTeX: https://docs.kde.org/trunk_kf5/en/kbibtex/kbibtex/integration.html ; https://flathub.org/sk/apps/org.kde.kbibtex
- Overleaf search: https://docs.overleaf.com/citing-and-references/adding-citations-and-references/searching-for-references
- Overleaf blog (5 Mar 2025): https://www.overleaf.com/blog/managing-citations-and-bibliographies-in-overleaf-just-got-easier
- Zotero forum, Overleaf group refresh: https://forums.zotero.org/discussion/comment/454224
- TeXstudio manual (`--insert-cite`): https://github.com/texstudio-org/texstudio/blob/master/utilities/manual/source/background.md
- TeXworks 0.6.3 release: https://tug.org/pipermail/texworks/2019q1/006867.html ; filter bug: https://tug.org/pipermail/texworks/2021q2/007189.html
- LaTeX Workshop IntelliSense: https://github.com/James-Yu/LaTeX-Workshop/wiki/Intellisense
- Citation Picker for Zotero README: https://github.com/mblode/vscode-zotero ; marketplace: https://marketplace.visualstudio.com/items?itemName=mblode.zotero
- Zotero forum, VS Code minimal .bib request (Sept 2025): https://forums.zotero.org/discussion/126995
- Vuorre, Zotero in Positron/VS Code (June 2025): https://vuorre.com/posts/zotero-positron-vscode/
- RStudio 1.4 citations: https://www.r-bloggers.com/2020/11/rstudio-1-4-preview-citations/
- Posit forum Quarto + Zotero complaint (2022): https://forum.posit.co/t/quarto-and-zotero-with-better-bibtex-will-it-be-improved/148462
- Pandoc citation syntax: https://pandoc.org/demo/example33/8.20-citation-syntax.html
- Typst cite: https://typst.app/docs/reference/model/cite/ ; reference sync: https://typst.app/docs/web-app/reference-sync/ ; 0.15.0 changelog: https://typst.app/docs/changelog/0.15.0/
- Hayagriva: https://github.com/typst/hayagriva
- Typst forum: CSL discrepancy https://forum.typst.app/t/why-is-there-a-discrepancy-between-typsts-and-pandocs-csl-engines-for-inbook-entries/6306 ; bibliography bugs https://forum.typst.app/t/bug-reports-bibliography-function/8792 ; alpha labels https://forum.typst.app/t/impossible-to-mimic-bibliographystyle-alpha-in-typst/4767 ; Pergamon https://forum.typst.app/t/pergamon-biblatex-for-typst/5818 ; Zotero in Pro https://forum.typst.app/t/how-to-load-a-zotero-collection-with-typst-pro/863 ; DOI request https://forum.typst.app/t/feature-suggestion-reference-management-without-a-third-party-app/4648 ; PhD workflow https://forum.typst.app/t/typst-for-a-phd/5098/8
- Tinymist: https://github.com/Myriad-Dreamin/tinymist
- citar: https://github.com/emacs-citar/citar ; comparisons: https://github-wiki-see.page/m/emacs-citar/citar/wiki/Comparisons
- org-mode list, ivy-bibtex/org-ref complaint (Feb 2023): https://list.orgmode.org/Y%2FuGYb6YpqLZvZbg@kamaloka
- Ebib manual: https://ebib.sourceforge.net/
- vimtex docs: https://github.com/lervag/vimtex/blob/master/doc/vimtex.txt
- telescope-bibtex: https://www.dotfyle.com/plugins/nvim-telescope/telescope-bibtex.nvim
- zotcite: https://github.com/jalvesaq/zotcite (README and doc/zotcite.txt)
- Zettlr citations: https://docs.zettlr.com/en/core/citations
- Zotero forum, large libraries (2019-2020): https://forums.zotero.org/discussion/comment/338960/
