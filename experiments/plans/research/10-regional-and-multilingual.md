# 10 — Citing outside the English-speaking world: regional tools, standards and what Ibis needs

Researched 2026-10-19. Scope: China (NoteExpress, CNKI E-Study, NoteFirst, GB/T 7714, WPS), Japan (SIST 02), Korea (HWP, RISS), German-speaking countries (Citavi exodus), France (Zotero and HAL), Russia (GOST), Latin America (ABNT), India, the Arabic and Persian world (RTL, mixed scripts, digits), and multilingual CSL-M. This file **does not repeat** section 5 of `06-ai-and-adjacent.md` (GB/T 等/et al. basics, SIST 02 name affixes, Juris-M abandonment, the CNE plugin, and the CJK search requirements listed there). It adds the regional tool landscape, word processors, collation, digits, RTL output, and a check of Ibis's current search code against these scripts.

Sources: university library guides, Zotero forums, CTAN/Typst Universe, vendor manuals, ICU4X docs, and the Ibis source tree (`crates/ibis-core/src/search.rs`, `apps/desktop/src/App.tsx`). Anything I could not confirm from a primary source is marked **unverified**.

## Summary table

| Region / need | Dominant tools | Standard(s) | Biggest pain points | What Ibis needs |
|---|---|---|---|---|
| China | NoteExpress (Windows, library-licensed), CNKI E-Study (知网研学), NoteFirst, EndNote, Zotero with the Chinese community kit (Jasminum, zotero-chinese styles), WPS Writer | GB/T 7714-2015; **GB/T 7714-2025 takes effect 2026-07-01** | WPS has no first-party Zotero support. The community WPS add-in broke after Zotero 7.0.15 and its maintainer is inactive. Bilingual 等/et al. needs CSL-M tricks. Pinyin sorting only works when Zotero's UI is in Chinese. | Copy and insert must work in WPS. Accept "invalid" CSL-M styles. Pass `language` per item. Pinyin-aware sorting and (later) pinyin search. |
| Japan | Word plus manual citing, EndNote, RefWorks (library-licensed), Zotero, CiNii as source | SIST 02 (the JST project **ended in FY2011**, no updates since), plus journal-specific styles | Name order is reversed on import from CiNii and Amazon JP. Yomi (kana readings) are needed for sorting. Kana and kanji normalization. | Kana-aware search folding. Never reorder or transliterate names. Show family-first CJK names correctly. |
| Korea | RefWorks (with a **Hangul/HWP add-in, "RCM Hangul"**), EndNote, Zotero; Hancom Hangul (HWP/HWPX) for government and many theses | Journal and KCI-specific styles | EndNote parses Korean full names as surnames and adds stray commas. Zotero has no HWP integration. | Paste insertion into HWP. Hangul-safe search. Plain and rich text that HWP accepts. |
| Germany, Austria, Switzerland | Citavi (Windows, Lumivero) being dropped for Zotero; also JabRef and EndNote | DIN ISO 690, many faculty styles | Citavi campus licences are ending (Basel Feb 2025, Greifswald May 2025, FH Dortmund Aug 2026, Göttingen Nov 2026, Münster Dec 2026). Migration loses knowledge items, and Word documents must be re-cited. | Make Zotero plus Ibis feel as fast as Citavi's Word panel. Read Zotero and BibTeX libraries freshly migrated from Citavi. |
| France | Zotero (widespread, strong library training), BibTeX for HAL deposits | ISO 690, discipline styles | HAL deposit goes Zotero → Better BibTeX → X2HAL with repurposed fields | Nothing special beyond correct French locale terms and the guillemet and thin-space rules that CSL already does |
| Russia and CIS | Zotero, Word, LaTeX (`biblatex-gost`, `gost` BibTeX) | GOST R 7.0.5-2008; GOST R 7.0.100-2018 (references) | The Zotero GOST CSL style sorts by a `note` hack (`Z999`), not by language. Cyrillic-before-Latin depends on how users fill `note`. No official 7.0.100-2018 CSL. | Collation that can sort Cyrillic before Latin. Pass style-required fields through untouched. |
| Latin America | Mendeley (legacy installs), Zotero (now the default library advice), Word, Google Docs | ABNT NBR 6023:2018 and NBR 10520:2023 (Brazil); APA elsewhere | Community-maintained ABNT CSL. "Em:" instead of "In:" when the pt-BR locale is not active. | Use the item and document locale, not the UI locale. Load user styles from the Zotero folder. |
| India | Mendeley, Zotero, EndNote; LibreOffice for Indian-language theses | APA, MLA, Chicago, UGC thesis rules | Legacy non-Unicode fonts (Kruti Dev, Shree Lipi) yield garbage metadata. Mixed Devanagari and Latin bibliographies. | Explain-only health check for legacy-font mojibake. Search that does not over-fold Indic vowel signs. |
| Arabic and Persian world | Zotero, EndNote, Mendeley, Word; `iran-bibtex` and XePersian for LaTeX | Iran Manual of Style; university styles; Hijri and Jalali dates | Mirrored parentheses in Word. Zotero tags inserted numbers as English, so they show Western digits. No و/and switching per item. Arabic and Persian code-point variants (ي/ی, ك/ک). | RTL-aware picker rows. Arabic/Persian letter folding in search. Language-tagged rich-text insertion. |
| Multilingual (all) | Juris-M (abandoned), CNE plugin, CSL-M-style tricks in normal Zotero | CSL 1.0.2 plus CSL-M extensions | Zotero has no per-item locale in standard CSL. Multilingual fields are not in Zotero core. | Render with the item `language`. Tolerate CSL-M. Do not invent a data model. |

---

## 1. China

### 1.1 NoteExpress (北京爱琴海乐之技术有限公司)
- **What:** The most common Chinese reference manager in universities. It is distributed as a **library-specific edition**: you download "XX大学图书馆版" and must connect from a campus IP at least once a month to keep the licence ([BJUT library guide, 2023-07](https://lib.bjut.edu.cn/fj/shujuku/wenxianguanliruanjianNoteExpressdeyingyongjiexi2023-07.pdf)).
- **Platforms:** Windows only. "No Mac version" (same guide).
- **Citing:** A Word add-in with 插入引文 (insert citation) at the cursor and then selecting items in NoteExpress, and 格式化参考文献 (format references) to switch to a journal or thesis style. Styles include Chinese journal and university thesis styles. **WPS is supported** according to the guides; the WPS steps were not shown (**unverified** detail).
- **Price:** Free to users through institutional licences. List price **unverified**.
- **Weakness:** Windows only, campus-IP licence check, and lock-in to the vendor's style files.

### 1.2 CNKI E-Study / 知网研学
- **What:** CNKI's reading, note and writing client. Version 5.2+ is required for batch import of CNKI records (CNKI export page; fetching it is blocked by robots, title seen in search results).
- **Citing:** It has a Word and WPS writing add-in for inserting references **(unverified details; I could not fetch CNKI's official docs)**. CNKI's export page offers GB/T 7714 text, plus EndNote, RefWorks, NoteExpress and NoteFirst formats (**unverified exact list**).
- **Observation:** Chinese students commonly paste GB/T 7714 strings exported from CNKI, Wanfang or Baidu Scholar into Word and number them by hand with cross-references. A typical Bilibili guide notes that ranges like [1-3] need field-code workarounds that "revert when fields are updated", and that adding or deleting a reference means editing both list and citations ([Bilibili opus](https://www.bilibili.com/opus/1089382050491793429)).

### 1.3 NoteFirst (西安知先信息技术有限公司)
- **What:** A Chinese reference manager with a free Windows client and team groups.
- **Citing:** Word add-in (the manual cites Word 2003 and 2007), with 引文插入, 引文格式化 (fixes non-consecutive numbering), 更换引文样式 and jumping between citation and list. It supports **bilingual reference formats required by EI/SCI-indexed Chinese journals** and writes 等 vs et al. correctly ([NWPU NoteFirst manual v3.2](https://library.nwpu.edu.cn/NoteFirst.doc)).
- **Weakness:** The manual is dated. WPS support is not mentioned. Current activity is **unverified**.

### 1.4 Zotero in China (community kit)
- **zotero-chinese.com** is the community documentation hub. It hosts the GB/T 7714 styles and guides for Word and WPS ([Word guide](https://zotero-chinese.com/user-guide/ms-word-plugin), [WPS guide](https://zotero-chinese.com/user-guide/wps-plugin)).
- **Jasminum (茉莉花) plugin:** Splits and merges Chinese author names into family and given fields. Fetches metadata for Chinese PDF and **CAJ** files from file names. Adds citation counts and core-journal status. Updates Chinese translators ([docs](https://www.zotero-chinese.com/user-guide/plugins/jasminum)). Users' records are therefore often **single-field names** or names that Jasminum has split after the fact.
- **Sorting:** Zotero sorts Han names by pinyin only when the UI is zh-CN, and by stroke count under zh-TW. Under English, the order is "Unicode code-point order". Zotero staff (dstillman, Jul 2023): "We're going to see what we can do to get Pinyin sorting in other locales", but pinyin **search** is unlikely soon ([forum](https://forums.zotero.org/discussion/comment/439528/)).
- **Pinyin search** is a normal expectation in Chinese tools. Launchers and Everything have pinyin modifiers, and Obsidian has "Fuzzy Chinese Pinyin" (full pinyin, initials, mixed, Traditional) ([voidtools forum](https://voidtools.com/forum/viewtopic.php?p=69347), [Obsidian plugin](https://community.obsidian.md/plugins/fuzzy-chinese-pinyin)).

### 1.5 WPS Office
- **Market:** The default free office suite for many Chinese students. It is also on Linux.
- **Zotero:** There is no first-party integration. Two community routes exist ([zotero-chinese WPS guide](https://zotero-chinese.com/user-guide/wps-plugin)):
  1. The **WPSJS add-in** (tankwyn, later maintained by 初心不忘). It runs on Windows, macOS and Linux.
  2. A **VBA route** reusing `Zotero.dotm`. It needs a paid WPS tier with VBA.
- **Known problems:** The Zotero window does not come to the front, the tab is missing, or tabs are duplicated.
- **Breakage:** "WPS-Zotero: Client error 400" after Zotero > 7.0.15. "The only solution for now" is downgrading. Zotero staff called it a third-party issue, and the user said the developer "appears inactive" (Jul 2025, [forum](https://forums.zotero.org/discussion/comment/494656)).
- **Mendeley for WPS:** WPS has published a guide to a Mendeley plugin ([WPS Academy](https://www.wps.com/academy/full-guide-to-insert-mendeley-plugin-for-wps-office-quick-tutorials-1877708/)); support state is **unverified**.
- **Implication:** A picker that pastes into WPS with no add-in avoids the most fragile link in this chain.

### 1.6 GB/T 7714 in LaTeX and Typst
- **`biblatex-gb7714-2015`** covers the 1987, 2005, 2015 **and 2025** editions, v1.1x dated 2026-06-10, in TeX Live and MiKTeX ([CTAN](https://ctan.org/pkg/biblatex-gb7714-2015)).
- **`gbt7714` (BibTeX):** Automatically detects each entry's language for localization ([README](https://matojo.unizar.es/ctan/biblio/bibtex/contrib/gbt7714/README.md)).
- **Typst `gb7714-bilingual`** (v0.2.3, 2026-03-27) switches 卷/v., 期/no., 等/et al. It checks a `language` field first and falls back to detecting Chinese characters in title or author ([Typst Universe](https://typst.app/universe/package/gb7714-bilingual)).
- **GB/T 7714-2025:** Issued 2025-12-02, effective **2026-07-01**, replaces 2015. It adds datasets, preprints (PP), persistent identifiers and archival records ([CUEB notice, 2026-04](https://rem.cueb.edu.cn/docs/2026-04/ab13582039564d9090a722f17cfcbf2e.pdf)). Whether an official CSL 2025 style exists in the CSL repository is **unverified**; community styles are likely.
- **Lesson:** The ecosystem converges on **"use `language`, else detect script"**. Ibis's key-based outputs need nothing here, but it should expose `language` and pass it through to the CSL engine.

## 2. Japan
- **SIST 02:** The JST SIST project "ended at the end of fiscal 2011". The site stays up but "there will be no content updates" ([JST SIST02 PDF page](https://jipsti.jst.go.jp/sist/pdf/SIST02.pdf)). Libraries still teach it ([Kyoto Univ. library](https://www.kulib.kyoto-u.ac.jp/bulletin/10431?lang=en), [Niigata guide](https://www.lib.niigata-u.ac.jp/wp-content/uploads/2023/10/reference2021compact.pdf)). It is a frozen standard, so the existing CSL style is enough.
- **Tools:** Japanese university libraries license RefWorks and EndNote and teach Zotero. Many students cite by hand in Word (**unverified share**). The Japanese word processor Ichitaro has no known reference-manager integration (**unverified**).
- **Name-order pain:** CiNii and Amazon JP deliver names separated by a space "regardless of order". Zotero added a swap-names toggle in 4.0.6 because translators cannot fix it reliably ([forum](https://forums.zotero.org/discussion/comment/119511/)). Records in user libraries therefore have **inconsistent family and given order**. Ibis must display what is stored and never "fix" it.
- **Search:** Users type the same name in hiragana, katakana, half-width katakana or kanji. NFKC/NFKD folds half-width to full-width, but **not** katakana to hiragana (see section 11).

## 3. Korea
- **HWP (Hancom Hangul):** Widely used "especially by the government" ([Wikipedia](https://en.wikipedia.org/wiki/Hangul_(word_processor))). Many theses and reports are written in HWP (**unverified share**). It runs on Windows, macOS, Linux and mobile.
- **Citation support in HWP:** **RefWorks Citation Manager Hangul ("RCM Hangul")** is listed in the Ex Libris Korean docs next to the Word and Google Docs plugins ([Ex Libris KR docs](https://knowledge.exlibrisgroup.com/RefWorks/Product_Documentation/%ED%95%9C%EA%B5%AD%EC%96%B4)). Pusan National University's library teaches RefWorks with a "#한글" tag ([PNU guide](https://libguide.pusan.ac.kr/s?tag=rcm)). I found no Zotero or EndNote HWP integration (**unverified absence**).
- **EndNote and Korean names:** EndNote "not infrequently errors on author names" for Korean sources. It treats a full Korean name as a surname and appends a comma that researchers delete by hand ([Namuwiki, EndNote](https://namu.moe/w/Endnote)).
- **RISS and KCI:** Both export to EndNote, RefWorks and RIS (**unverified exact formats**). Users reach Zotero through RIS import.
- **Lesson:** HWP is exactly the "no add-in, paste only" destination Ibis is built for. Rich paste into HWP needs testing: HWP accepts HTML and RTF clipboard formats (**unverified**).

## 4. Germany, Austria, Switzerland: the Citavi exodus
- **Licence endings:**

  | Institution | Licence ends | Source |
  |---|---|---|
  | Basel | end of Feb 2025 | [UB Basel](https://ub-easyweb.ub.unibas.ch/en/news/details/no-longer-a-licence-for-the-citavi-reference-management-program/) |
  | Greifswald | 31 May 2025 | [UB Greifswald](https://ub.uni-greifswald.de/en/service/other-services/reference-management/citavi/switching-from-citavi-to-zotero/) |
  | FH Dortmund | 31 Aug 2026 | [FH Dortmund](https://www.fh-dortmund.de/microsite/bibliothek/zotero-umstieg.php?loc=en-US) |
  | Göttingen | 30 Nov 2026 | [SUB Göttingen](https://www.sub.uni-goettingen.de/en/news/archived-news/details/termination-of-the-citavi-campus-license-in-one-year/) |
  | Münster medicine | 31 Dec 2026 | [Münster](https://www.uni-muenster.de/MediBib/aktuelles/38836) |
  | Baden-Württemberg state licence | 31 Mar 2024 | [TUHH](https://www.tub.tuhh.de/en/2023/12/15/the-future-of-citavi-licenses-at-universities-an-uncertainty-that-also-affects-the-tuhh/) |

  Others, such as Oldenburg, extended to 2027 ([Oldenburg](https://uol.de/en/bis/newsdetails/verlaengerung-der-lizenzen-fuer-citavi-und-endnote-bis-2027)).
- **Reasons given:**
  - FH Dortmund: "sharp price increases", one-sided development, "support quality that has declined since a change of ownership", low user numbers.
  - TUHH: unclear pricing, more support problems since the takeovers, and the US owner (Lumivero) under EU data-protection law.
- **Recommended replacement:** **Zotero** almost everywhere. EndNote is sometimes kept. KIT ran "Umstieg Citavi → Zotero" workshops ([KIT slides](https://www.bibliothek.kit.edu/downloads/PDF/Folien-Veranstaltung_Umstieg-Citavi-Zotero.pdf)).
- **Migration pain:** Knowledge items become plain notes. Categories become collections. Images and inter-reference links are lost. **Word citations from Citavi cannot be converted** and must be re-cited (Greifswald, Dortmund). Data-protection teams advise using reference software "without cloud functions where possible" (FH Dortmund).
- **Lesson:** Hundreds of thousands of German-speaking users (**unverified count**) are moving to Zotero in 2025–2026 and miss Citavi's integrated Word pane. An **offline, no-cloud, fast picker over Zotero** fits the stated data-protection advice exactly. German-language UI and docs matter for this audience.

## 5. France
- **Zotero** is the de facto recommendation in French universities and URFIST trainings (**unverified share**).
- **HAL deposit:** The workflow goes Zotero → Better BibTeX export (with a post-script that repurposes Archive, Extra and Rights fields) → X2HAL → HAL. Rules include: no "N°" or "p." in fields, ISO 639-1 language codes, and consistent accented author names ([Paris Nanterre guide](https://science-ouverte.parisnanterre.fr/se-former/fonctionnalites-avancees/guide-de-saisie-zotero-to-hal-bibtex)).
- **Lesson:** Ibis needs no HAL feature. It must keep accents intact in output while folding them only for search, which it already does.

## 6. Russia and CIS
- **Styles:** The Zotero repository has `gost-r-7-0-5-2008` (numeric, author-date, numeric-alphabetical).
  - The numeric-alphabetical style sorts on a **`language-sort` macro built from `note` + `Z999`**, not on the item language.
  - Cyrillic-first ordering therefore depends on users typing something in `note` and on the processor's collation.
  - Some strings ("[Электронный ресурс]") are hard-coded in Russian (style source, updated 2021-04-24: [zotero.org/styles](https://www.zotero.org/styles/gost-r-7-0-5-2008-numeric-alphabetical?source=1)).
- **Newer standard:** GOST R 7.0.100-2018 was requested in 2021. The requester "haven't found translated" guidelines and no style followed in that thread ([forum](https://forums.zotero.org/discussion/90109/style-request-russian-gost-7-0-0-2018)).
- **LaTeX:** `biblatex-gost` and the `gost` BibTeX package are mature ([CTAN gost](https://ctan.org/tex-archive/biblio/bibtex/contrib/gost?lang=en)).
- **Lesson:** Do not "fix" the style. Ibis's job is to render it faithfully, which means **including `note` in CSL-JSON** and a locale-correct collator.

## 7. Latin America (Brazil focus)
- **ABNT styles:**
  - ABNT NBR 6023:2018 is in the Zotero style repository. NBR 10520:2023 (in-text citations) got **community** CSL files after release.
  - Reported bugs: wrong author separators, institutions in all caps, abstracts leaking into references, and "Em:" instead of "In:".
  - The last bug turned out to be **pt-BR not enabled** in Zotero's language settings ([forum, Jul–Sep 2023](https://forums.zotero.org/discussion/comment/441800/)).
  - The style also "works fine" in Mendeley if you "ignore the error" on import.
- **Tools:** A popular 2026 Brazilian guide calls Zotero "the safest recommendation for most Brazilian researchers". It says Mendeley's ABNT support is "less robust", and raises Elsevier privacy concerns ([Doutora Nathalia, 2026-04-11](https://doutoranathalia.com.br/blog/gerenciador-de-referencias-gratuito/)). Mendeley Desktop downloads ended on 1 Sep 2022 ([UTU](https://www.utu.fi/en/news/news/downloading-and-installation-of-mendeley-desktop-will-end-on-1-september-2022)).
- **Lesson:** The locale used for terms must follow the **style's default-locale or the user's chosen citation locale**, never the UI language silently. Show the active locale in the preview.

## 8. India
- **Thesis software:** Universities push **LibreOffice + Unicode fonts** for Indian-language theses. They warn against legacy fonts (ML-TT, Shree Lipi, Kruti Dev) and require typing "directly in Unicode, not in legacy font encodings" ([University of Calicut](https://library.uoc.ac.in/en/events/153-instructions-for-preparing-thesis-in-indian-languages-using-libreoffice-and-unicode-fonts)).
- **Tools:** Mendeley, Zotero and EndNote dominate. English is the main citation language. Devanagari and Tamil references appear in humanities theses (**unverified share**).
- **Lesson:** Legacy-font text looks like Latin gibberish (Kruti Dev maps Devanagari glyphs onto ASCII), so search cannot find it. An explain-only health check could flag fields that look like legacy-font encodings, which is cheap heuristically but **unverified** as feasible. Make sure LibreOffice is a first-class paste target.

## 9. Arabic and Persian world
- **Parentheses and separators:** In Word, "(XXX,2001)" appears mirrored unless the paragraph direction is set right ([forum 2017](https://forums.zotero.org/discussion/comment/279494/)). Persian authors need و and ، in Persian citations but "and" in English ones. The answer: "multilingual citations... not supported in Zotero", so use Juris-M (now abandoned) or fix by hand ([forum 2020](https://forums.zotero.org/discussion/comment/360739)).
- **Digits:** Zotero/CSL "can't currently localize the numeral character used for the citation number". Zotero-inserted numbers are tagged **English** in Word while Mendeley's are tagged Persian. The workaround (Dec 2025) is a regex find-and-replace that sets the run language to Persian ([forum 2019–2025](https://forums.zotero.org/discussion/comment/503964)). An open request for Persian numerals has no reply ([forum 2026](https://forums.zotero.org/discussion/134046/support-for-persian-farsi-numerals-in-bibliographies-and-citations)).
- **Mixed-direction editing:** Mixed RTL/LTR strings scramble without direction marks. Zotero's multilingual build fixed editing by setting direction from the item's `language` and wrapping titles in Unicode embedding characters ([forum 2012](https://forums.zotero.org/discussion/comment/131010/)). Those invisible characters may be present in user data.
- **Calendars:** Hijri and Jalali dates have no Zotero field. The workaround is `original-date` in Extra (forum 2017, above).
- **LaTeX:** `iran-bibtex` (Iran Manual of Style) puts Persian entries before English by compiling with `bibtex8` and a cp1256fa collation file ([GitHub](https://github.com/farshadrasuli/iran-bibtex)).
- **Lesson:** Ibis's insertion can do what Zotero does not: **tag the language and direction of the inserted run** in rich-text formats. The picker must render RTL titles without bidi scrambling.

## 10. Multilingual CSL-M
- Per-item locale switching (`cs:layout locale="..."`) is a **CSL-M** feature. Frank Bennett fixed its scoping in citeproc-js 1.1.227 (Mar 2019, [CSL discourse](https://discourse.citationstyles.org/t/labels-depending-on-item-language/1522)).
- In Zotero, such styles are flagged invalid "but may still work" ([forum](https://forums.zotero.org/discussion/comment/332918/)). This is how the Chinese bilingual GB/T styles get 等/et al.
- Zotero still has no multilingual fields. A 2026 request to extend "original" fields across item types got no staff commitment ([forum, Mar–Jun 2026](https://forums.zotero.org/discussion/130526/feature-request-extending-original-fields-across-item-types)).
- **Lesson:** Ibis uses Zotero's citeproc-js build (ADR 0007), so CSL-M layouts should work **if Ibis does not reject non-schema-valid styles** and passes `language`. That makes it a test case, not a feature.

---

## 11. Ibis today: check against these scripts

I checked `crates/ibis-core/src/search.rs::normalize` (NFKD → drop every `General_Category=Mark` → lowercase → keep alphanumerics). I reproduced its logic with Python `unicodedata`; the results below come from that reproduction, not from running the Rust code.

| Input pair | Same after normalize? | Effect |
|---|---|---|
| ＡＢＣ / abc, ﾔﾏﾀﾞ / ヤマダ, أحمد / احمد, Ölçüm / olcum | yes | Good: width folding, alef-hamza folding, accents |
| が / か, パン / ハン | **yes** | Over-matching: dakuten and handakuten are stripped as marks. Tolerable, but ranking should prefer exact matches. |
| किताब / कतब | **yes** | Over-matching: Devanagari vowel signs and virama are marks and get stripped. The same applies to Bengali, Tamil and other Indic scripts. |
| كتاب / کتاب (Arabic kaf vs Persian keheh), علي / علی (yeh) | **no** | **Missed matches:** Persian keyboards type ک/ی, while Arabic-sourced metadata has ك/ي |
| ـكتـاب / كتاب (tatweel) | **no** | Missed match: tatweel (U+0640) is alphanumeric and kept |
| 記憶 / 记忆 (Traditional vs Simplified) | no | Expected, but users in Taiwan, Hong Kong and the mainland cross over |
| やまだ / ヤマダ (hiragana vs katakana) | no | Missed match; a cheap fold exists |

**IME:** `App.tsx` already ignores Enter while composing (`isComposing || keyCode === 229`), with tests. This is the main CJK pitfall in other apps (Cursor forum: Enter "submits... with garbled/incomplete answers", [2026-03](https://forum.cursor.com/t/critical-i18n-ime-enter-key-triggers-unintended-submission-in-chat-and-askquestion-completely-breaks-cjk-input-for-1-5-billion-users/154276)).

**Still to check:** Whether search runs on every uncommitted composition update. Debounced search on intermediate pinyin or romaji is the second known pitfall ([classmethod](https://dev.classmethod.jp/en/articles/react-ime-composition-pitfalls/)). It is harmless but wasteful, and results flicker.

---

## Lessons for Ibis

### Search (core, small, testable)
1. **Script-specific search folding: adopt.** Add to `normalize`, each with fixtures:
   - Arabic and Persian letter variants: ي/ی/ى → one form, ك/ک → one form, ة→ه optional.
   - Drop tatweel and ZWNJ/ZWJ instead of splitting on them.
   - Katakana → hiragana.

   These are tiny tables, not a dependency, and they fix real missed matches.
2. **Keep marks only where they carry meaning: adopt-rethought.** Strip only Latin, Greek and Cyrillic diacritics (and Arabic/Hebrew vowel points), not Indic vowel signs or kana voicing marks. Alternatively keep folding but rank exact (unfolded) matches first. Either way, add Devanagari and kana fixtures that pin the behaviour.
3. **Pinyin search (full and initials) for Han text: adopt later, opt-in.** It is a normal expectation in Chinese tools and Zotero won't do it soon. Needs a pinyin table, so check dependency policy and size first. Polyphonic characters make it fuzzy; show "matched by pinyin" in the match explanation (ADR 0010 already explains matches).
4. **Traditional ↔ Simplified folding: skip for now.** It needs OpenCC-sized data and has ambiguous mappings. Revisit with meaning-based search, which crosses scripts anyway.
5. **Never transliterate stored data or keys: keep (principle).** Display names exactly as stored. Single-field names stay single. Two-field CJK names are shown family-first without a comma.

### Formatted output (0.x CSL work)
6. **Pass `language` (and `note`, `original-*`) into CSL-JSON unchanged: adopt.** GB/T 7714, GOST and the Typst and LaTeX GB packages all key on it.
7. **Tolerate CSL-M styles: adopt.** Load styles that fail CSL 1.0.2 schema validation with a visible "non-standard style" note rather than refusing. Add one fixture with a `cs:layout locale` bilingual style and assert both 等 and et al. appear.
8. **Citation locale is explicit: adopt.** Show the active locale in the preview, defaulting to the style's `default-locale`, then the user's choice. Never default silently to the UI language; this avoids the ABNT "Em:" class of bugs.
9. **Locale-aware bibliography collation: adopt-rethought.** citeproc-js sorts with the JavaScript `Intl.Collator` of the locale. Verify in the webview that `zh-u-co-pinyin` and `ru` produce the expected order on all three OSes. Note: WebKitGTK and WKWebView ICU data may differ (**unverified**); add a test. For any Rust-side sorting (picker lists), `icu_collator` supports `zh-u-co-pinyin/stroke/zhuyin` ([ICU4X docs](https://doc.servo.org/icu_collator/docs/index.html)), at a dependency-size cost.
10. **Localized digits (Persian, Arabic-Indic): complement, later.** Make it a per-destination or per-style output option ("digits: persian"), applied as a post-render transform on citation numbers only. Never change stored data.
11. **Ship GB/T 7714-2025 in the bundle once it is in the official CSL repo: adopt.** Watch for it with the weekly style job (ADR 0007). The standard took effect 2026-07-01, so Chinese users will ask.

### Insertion and word processors
12. **WPS and HWP as first-class paste targets: adopt.**
    - Add destination profiles (ADR 0009) for WPS Writer (Windows, Linux, macOS) and Hancom Hangul.
    - Test plain and rich (HTML/RTF) paste and record the result in `docs/compatibility.md`.
    - This beats fragile add-ins: the WPS-Zotero add-in is broken after Zotero 7.0.15, and only RefWorks covers HWP.
13. **Language- and direction-tagged rich text: adopt.**
    - For RTL items or documents, wrap rich output with `lang`/`dir` (HTML) or `\rtlch`/`\lang` (RTF) so Word and LibreOffice treat the run as Persian or Arabic.
    - Add `<bdi>`-style isolation around Latin keys inside RTL text.
    - This directly addresses the "numbers tagged English" and mirrored-parentheses complaints.
14. **Key-based outputs in RTL documents: complement.** `[@key]` in an RTL paragraph displays oddly but is logically correct. Document it, and optionally wrap it in LRI…PDI (U+2066/U+2069) behind a destination-profile flag. Never add marks by default to LaTeX or Typst output, where they are invisible bugs.

### Picker UI
15. **Bidi-correct rows: adopt.** Use `dir="auto"` per field and isolate each title, author and key so mixed Persian or English rows do not scramble. Strip or ignore stray embedding characters (U+202A–202E) from old multilingual Zotero data when displaying and searching.
16. **IME handling: keep and extend.** Enter-while-composing is done. Also suppress search on `compositionupdate` and run it on `compositionend`. Test with Microsoft Pinyin, Japanese IME, Korean IME and macOS Kotoeri. On Linux, test fcitx5 and IBus with WebKitGTK; IME bugs are common there (**unverified for Tauri**).
17. **Shortcut conflicts with input-method hotkeys: adopt a check.** On Windows, Ctrl+Shift (alone) and Alt+Shift switch keyboard layouts, and Ctrl+Space toggles Chinese IMEs. Verify that Ctrl+Shift+Y does not also switch layouts or collide with Sogou or Microsoft Pinyin hotkeys (**unverified**). Record the finding in the tracking issue as the default-shortcut evidence.
18. **CJK fonts in the picker: adopt.** Set `lang` on the search window from the item `language`, so Han characters use the right regional glyphs (JP vs SC vs TC vs KR). Fall back to system fonts and bundle none.

### Data quality (explain-only health checks)
19. **Health warnings: adopt (explain-only, never write).**
    - A style uses language-conditional output and the item has no `language` (already noted in file 06).
    - A CJK name is stored in two fields with an apparently reversed order: **skip**, too heuristic.
    - Text looks like legacy-font mojibake (Kruti Dev and similar): **maybe later**, needs a precise heuristic.
    - Mixed Arabic and Persian code points within one field: cheap, useful.

### Audience and docs
20. **Localize where the migrations are happening: adopt.**
    - German-speaking universities are pushing users from Citavi to Zotero through 2026 and stress "no cloud". A German UI and a "Coming from Citavi" page are high-leverage.
    - Chinese users need a WPS how-to.
    - Brazilian users need ABNT locale guidance.
    - Use the existing i18n path. No new network or accounts.
21. **Region-specific managers (NoteExpress, NoteFirst, CNKI E-Study, Citavi) as sources: skip for now.** Their libraries are proprietary or Windows-only databases. Users can export RIS or BibTeX, which Ibis plans to read anyway. Revisit only if users send fixtures.
22. **Calendar systems (Hijri, Jalali) and multilingual field models: skip.** Render whatever `original-date` or Extra holds. Juris-M is dead and CNE is plugin-specific.

### Fixtures to add (synthetic)
- A `.bib` and a CSL-JSON file with:
  - Chinese single-field and split names
  - Japanese kana and kanji and half-width katakana
  - Korean Hangul
  - Russian Cyrillic mixed with Latin
  - Persian with ک/ی and ZWNJ, Arabic with ك/ي and tatweel
  - Devanagari
  - an RTL title containing a Latin acronym
  - items with and without `language`
- A bilingual CSL-M GB/T-style fixture.
- A query table test covering each row in section 11.

---

## Sources

China
- NoteExpress guide, Beijing University of Technology library (2023-07): https://lib.bjut.edu.cn/fj/shujuku/wenxianguanliruanjianNoteExpressdeyingyongjiexi2023-07.pdf
- NoteFirst manual v3.2, NWPU library: https://library.nwpu.edu.cn/NoteFirst.doc
- Zotero Chinese docs, WPS: https://zotero-chinese.com/user-guide/wps-plugin ; Word: https://zotero-chinese.com/user-guide/ms-word-plugin
- Jasminum plugin: https://www.zotero-chinese.com/user-guide/plugins/jasminum
- WPS-Zotero broken after 7.0.15 (2025): https://forums.zotero.org/discussion/comment/494656
- Chinese name sorting in Zotero (2023): https://forums.zotero.org/discussion/comment/439528/
- Manual GB/T citing in Word (Bilibili): https://www.bilibili.com/opus/1089382050491793429
- biblatex-gb7714-2015: https://ctan.org/pkg/biblatex-gb7714-2015
- gbt7714 BibTeX README: https://matojo.unizar.es/ctan/biblio/bibtex/contrib/gbt7714/README.md
- Typst gb7714-bilingual: https://typst.app/universe/package/gb7714-bilingual
- GB/T 7714-2025 notice (CUEB, 2026-04): https://rem.cueb.edu.cn/docs/2026-04/ab13582039564d9090a722f17cfcbf2e.pdf
- WPS Mendeley plugin guide: https://www.wps.com/academy/full-guide-to-insert-mendeley-plugin-for-wps-office-quick-tutorials-1877708/
- Pinyin search: https://voidtools.com/forum/viewtopic.php?p=69347 ; https://community.obsidian.md/plugins/fuzzy-chinese-pinyin

Japan
- SIST project end notice: https://jipsti.jst.go.jp/sist/pdf/SIST02.pdf
- Kyoto University library on SIST02: https://www.kulib.kyoto-u.ac.jp/bulletin/10431?lang=en
- Niigata University reference guide: https://www.lib.niigata-u.ac.jp/wp-content/uploads/2023/10/reference2021compact.pdf
- Japanese name order (Zotero forum): https://forums.zotero.org/discussion/comment/119511/

Korea
- Hangul word processor: https://en.wikipedia.org/wiki/Hangul_(word_processor)
- RefWorks Korean docs (RCM Hangul): https://knowledge.exlibrisgroup.com/RefWorks/Product_Documentation/%ED%95%9C%EA%B5%AD%EC%96%B4
- Pusan National University RCM guide: https://libguide.pusan.ac.kr/s?tag=rcm
- EndNote and Korean names (Namuwiki): https://namu.moe/w/Endnote

German-speaking countries
- Basel: https://ub-easyweb.ub.unibas.ch/en/news/details/no-longer-a-licence-for-the-citavi-reference-management-program/
- Greifswald: https://ub.uni-greifswald.de/en/service/other-services/reference-management/citavi/switching-from-citavi-to-zotero/
- Göttingen: https://www.sub.uni-goettingen.de/en/news/archived-news/details/termination-of-the-citavi-campus-license-in-one-year/
- FH Dortmund: https://www.fh-dortmund.de/microsite/bibliothek/zotero-umstieg.php?loc=en-US
- TUHH: https://www.tub.tuhh.de/en/2023/12/15/the-future-of-citavi-licenses-at-universities-an-uncertainty-that-also-affects-the-tuhh/
- Münster: https://www.uni-muenster.de/MediBib/aktuelles/38836
- Oldenburg: https://uol.de/en/bis/newsdetails/verlaengerung-der-lizenzen-fuer-citavi-und-endnote-bis-2027
- KIT slides: https://www.bibliothek.kit.edu/downloads/PDF/Folien-Veranstaltung_Umstieg-Citavi-Zotero.pdf
- Citavi (Wikipedia): https://en.wikipedia.org/wiki/Citavi

France
- Zotero to HAL guide (Paris Nanterre): https://science-ouverte.parisnanterre.fr/se-former/fonctionnalites-avancees/guide-de-saisie-zotero-to-hal-bibtex

Russia
- GOST R 7.0.5-2008 numeric-alphabetical CSL: https://www.zotero.org/styles/gost-r-7-0-5-2008-numeric-alphabetical?source=1
- GOST 7.0.100-2018 request: https://forums.zotero.org/discussion/90109/style-request-russian-gost-7-0-0-2018
- gost BibTeX: https://ctan.org/tex-archive/biblio/bibtex/contrib/gost?lang=en

Latin America
- ABNT NBR 10520:2023 style thread: https://forums.zotero.org/discussion/comment/441800/
- Brazilian reference manager guide (2026-04-11): https://doutoranathalia.com.br/blog/gerenciador-de-referencias-gratuito/
- Mendeley Desktop end: https://www.utu.fi/en/news/news/downloading-and-installation-of-mendeley-desktop-will-end-on-1-september-2022

India
- University of Calicut, Indian-language theses: https://library.uoc.ac.in/en/events/153-instructions-for-preparing-thesis-in-indian-languages-using-libreoffice-and-unicode-fonts

Arabic and Persian
- Arabic RTL citations (2017): https://forums.zotero.org/discussion/comment/279494/
- Persian and English citations (2020): https://forums.zotero.org/discussion/comment/360739
- Mixed RTL-LTR input (2012): https://forums.zotero.org/discussion/comment/131010/
- Numerals by text language (2019–2025): https://forums.zotero.org/discussion/comment/503964
- Persian numerals request (2026): https://forums.zotero.org/discussion/134046/support-for-persian-farsi-numerals-in-bibliographies-and-citations
- iran-bibtex: https://github.com/farshadrasuli/iran-bibtex

Multilingual and technical
- CSL-M per-language labels (2019): https://discourse.citationstyles.org/t/labels-depending-on-item-language/1522
- GB/T et al. per item (Zotero forum): https://forums.zotero.org/discussion/comment/332918/
- Original fields request (2026): https://forums.zotero.org/discussion/130526/feature-request-extending-original-fields-across-item-types
- ICU4X collator docs: https://doc.servo.org/icu_collator/docs/index.html
- IME pitfalls: https://dev.classmethod.jp/en/articles/react-ime-composition-pitfalls/ ; https://forum.cursor.com/t/critical-i18n-ime-enter-key-triggers-unintended-submission-in-chat-and-askquestion-completely-breaks-cjk-input-for-1-5-billion-users/154276
