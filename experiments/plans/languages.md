# Ibis in every language: research and roadmap

Dec 8, 2026

## Summary

Ibis is already on the path that Firefox, Zotero and JabRef use, so the plan is to finish it rather than change course. Most of the hard parts are reused rather than built.

- **Keep** Fluent for interface text, with English beneath every language. Firefox and Zotero 7 use the same approach.
- **Keep** Unicode's own data (CLDR, through ICU4X) for plurals, sorting and dates. Ibis already sorts names with ICU4X.
- **Keep** the citation style community's locale files for words inside citations, such as "et al." and "p.". Ibis already loads them for rendered citations.
- **Finish** the test languages, as Firefox does with its "accented" and "bidi" modes. Accented English already exists; mirrored English comes next.
- **Add** a translation website once reviewers come forward. Weblate's Libre plan is free for public projects under a libre licence, and Ibis is public and AGPL.

Decision 0080, already in the repository, settles the rest, including when the website opens. One decision is open: where the Mac app reads its language from before the engine starts (see Risks and open questions).

## What Ibis has today

The foundations are in place. What is missing is mostly per-platform direction, worded counts and the languages themselves.

| Area | State | Where |
| --- | --- | --- |
| One catalogue of interface text, English beneath | Done | `locales/en-US.ftl`, engine catalogue |
| One list of languages, each with its direction and review state | Done | `ibis_core::contract::Language` |
| Language matching with full tags (`zh-TW` never gets Simplified) | Done in the engine; Windows still matches on its own | `Language::negotiate` |
| Search that ignores accents and reads Chinese, Japanese and Korean names | Done | `ibis-core` search |
| Sorting names per language | Done, with ICU4X | `ibis-csl` locale |
| Words inside rendered citations | Done, from the citation style community's locale files | `ibis-csl` catalogue |
| Words in interface bylines and locators ("et al.", "p.") | Still English in Obsidian and the Word pane | plugins |
| Accented English test language (`en-XA`) | Done | `ibis-core` pseudo |
| Mirrored English test language (`ar-XB`) | Missing | engine |
| Windows picker and Settings text from the catalogue | Merged | Windows shell |
| Mac follows the language's direction | Pull request finishing checks | Mac shell |
| Obsidian plugin text, in Obsidian's language | Pull request finishing checks | Obsidian plugin |
| Word pane text, in the app's language, with `lang` and `dir` | Built and tested, opens next | Word add-in |
| Counts worded with real plural rules | Missing in Obsidian and the Word pane | engine |
| Right to left on Windows, Linux and the Word pane | Missing | shells |
| Dates and numbers in the interface language | Missing | shells |
| Any language besides English | Missing | `locales/` |

The command line and agents stay in English on purpose: scripts and agents read that output (decision 0080, point 10).

## How other apps do it

Every mature project shares one pattern: developers edit only the English file, translators work on a website that sends the translations back as pull requests, and anything untranslated falls back to English.

| Project | Text format | Where translators work | What Ibis takes from it |
| --- | --- | --- | --- |
| [Firefox](https://firefox-source-docs.mozilla.org/l10n/fluent/tutorial.html) | Fluent | [Pontoon](https://github.com/mozilla/pontoon), Mozilla's own tool with an editor built for Fluent's plurals | English beneath every language; [test modes](https://bugzilla.mozilla.org/show_bug.cgi?id=1580599) "accented" and "bidi"; a changed meaning gets a new message id |
| [Zotero 7](https://www.zotero.org/support/dev/localization) | Fluent ([`zotero.ftl` and others](https://github.com/zotero/zotero/tree/main/chrome/locale/en-US/zotero)) beside older formats | Transifex, free sign-up, teams per language | Text that never reaches the translation site stays English: [users notice](https://forums.zotero.org/discussion/96408/some-strings-are-not-on-transifex-and-thus-arent-localised). Ibis's literal-text check prevents this. |
| [JabRef](https://devdocs.jabref.org/code-howtos/localization.html) | Java properties | [Crowdin, chosen in a decision record](https://devdocs.jabref.org/decisions/0001-use-crowdin-for-translations.html) as free for open source | Developers edit the English file only; a consistency test finds missing keys; a new language is one code entry plus a request |
| [Obsidian](https://obsidian.md/help/translations) | JSON per language | Pull requests to a [translations repository](https://www.github.com/obsidianmd/obsidian-translations) | Works with no tool at all while volunteers are few; plugins carry their own words, as Ibis's plugin now does |

The lesson for a solo project: start with files in the repository, as Obsidian does, and add a website when there are reviewers to use it. Never let a string skip the catalogue, as Zotero's did.

## Building blocks to reuse

Ibis builds nothing a standard already covers. Each block below is maintained by a large community and updated with Unicode's yearly data.

| Need | Reuse | Why this one |
| --- | --- | --- |
| Messages, plurals, gender, fallback | [Fluent](https://hacks.mozilla.org/2019/04/fluent-1-0-a-localization-system-for-natural-sounding-translations/) (`fluent-bundle`, `fluent-langneg`) | Lets Arabic use six plural forms where English uses two, without any code change |
| Plural rules, sorting, dates, numbers, word breaks | CLDR data through [ICU4X 2](https://blog.unicode.org/2025/05/icu4x-20-released.html) | Unicode's own Rust library, already used for sorting names. [ICU4X 2.1](https://blog.unicode.org/2025/10/icu4x-21-released.html) carries CLDR 48. |
| Citation words ("et al.", "p.", months) | The citation style community's locale files | Already loaded for rendered citations; the Obsidian and Word bylines can use the same files |
| Test languages | Fluent's transform hook, as Firefox's test modes use | Already makes accented English; mirrored English is the same hook with a different transform |
| Translation website | [Weblate Libre](https://weblate.org/en/hosting/), later | Free for public projects under a libre licence, up to 160,000 hosted strings; [reads Fluent](https://docs.weblate.org/en/latest/formats/fluent.html) with syntax and reference checks; open source, so it can be self-hosted if the hosted plan ends |

Two alternatives were weighed. Crowdin, which JabRef uses, is a proprietary service. Pontoon has the best Fluent editor, but its public site serves Mozilla's products, and others [host their own](https://github.com/mozilla/pontoon), which is too much for a solo project.

## Each platform

The engine chooses the language and its direction once. Each platform only applies them, in the way that platform expects.

| Platform | Direction | Language choice | Known traps |
| --- | --- | --- | --- |
| Mac | AppKit and SwiftUI mirror once the app's language is set before launch (pull request open) | Engine's choice. macOS also lets people [pick a language per app](https://support.apple.com/en-au/guide/mac-help/change-the-system-language-mh26684/mac); what Ibis must declare to appear there needs a short test | VoiceOver and menus are checked with direction marks before the first right-to-left language ships |
| Windows (WinUI 3) | Set `FlowDirection` on each window's root content. [Microsoft notes](https://learn.microsoft.com/en-us/WINDOWS/APPS/design/globalizing/adjust-layout-and-fonts--and-support-rtl) it does not flip by itself when Windows changes language. | Must use the engine's choice; today it matches on the first part of the tag only | The system override is reported to [need a packaged app](https://www.nuget.org/packages/lugha.winui), which Ibis is not; custom title bars are reported to lay out wrongly |
| Linux (GTK 4) | Set the default widget direction before the first window ([GTK docs](https://docs.gtk.org/gtk4/func.get_locale_direction.html)) | Engine's choice | GTK has open bugs with [popovers](https://gitlab.gnome.org/GNOME/gtk/-/issues/5847) and [column views](https://gitlab.gnome.org/GNOME/gtk/-/issues/6049) in right to left |
| Word pane | `dir` and `lang` on the page; CSS logical properties (`margin-inline-start`, not `margin-left`) | Language saved in Ibis's Settings, served by `ibis word serve` | Word's own ribbon follows Office's language, which Ibis cannot change |
| Obsidian plugin | Follows Obsidian | Obsidian's own language setting | Obsidian's language codes differ from standard tags; a generated table maps them |
| Command line and agents | Left to right | English always | None, by design |

Some text belongs to the operating system, not the catalogue, and needs its own translated files: the Mac's `InfoPlist.strings` (app name and permission prompts), the Linux `.desktop` and AppStream entries, and the Windows installer and Start menu name. Generation can write these from the same catalogue, in phase 3.

## Roadmap

Foundations come next, then right to left, then dates, then one hard language end to end, then the rest. Each phase is a handful of small pull requests, and each leaves Ibis shippable.

*Diagram: Each phase unlocks the next; three checks guard the languages (roadmap · 6 phases, 3 checks)*

0\. Groundwork · Done or landing · One catalogue, one language list, accented test language · Windows, Mac, Obsidian and Word pane read from it\
1\. Foundations · Next, in small PRs · Settings shows each language in its own name · Windows uses the engine's language choice · Mirrored English test language (ar-XB) · Counts worded by the engine, with real plural rules · Stale translations listed; bylines from citation locales\
Check: every screen passes in accented English\
2\. Right to left · On every platform · Windows FlowDirection and GTK default direction · Word pane spacing that mirrors (logical CSS) · Direction marks around names and titles in sentences\
Check: every screen mirrors correctly in mirrored English\
3\. Dates and system · Per language · Dates and numbers in the interface language, Latin digits · System files: app name, prompts, menus, installers\
4\. Arabic pilot · End to end · Six plural forms, right to left, every screen shot · Checked on Mac, Windows, Linux and in Word\
Check: Arabic passes on all four platforms\
5\. Top languages · Machine-drafted first · Spanish, Chinese, Hindi, Portuguese, French, · German, Japanese, Russian and Bengali · Reviewers through pull requests, then Weblate

Arabic goes first because it tests right to left and six plural forms at once. If it works, the other nine are translation work only.

## Rules that keep it easy to maintain

Checks in CI do the remembering, so no one has to.

- **English is the only file developers edit.** Translations come from drafts or reviewers, never from code changes.
- **No literal text in shells.** The literal-text check fails a pull request that adds one.
- **Translations follow English exactly.** A test refuses extra messages, unknown variables, and plurals missing a form the language needs.
- **Stale text is listed, not hidden.** Each translation records the English it came from, so a changed English sentence shows up as needing a redraft or a review.
- **Counts are never put together in a shell.** The engine words them with the language's plural rules.
- **Every screen is shot in both test languages.** Clipped labels, untranslated text and broken mirroring show up in review shots.
- **Adding a language is one line.** Add it to the language list, add its file, and generation does the rest: Settings, shell tables, the Mac's language list.
- **Machine-drafted until a fluent person reviews it.** Settings says so beside the language's name.

## Risks and open questions

| Risk | What it means | How the plan handles it |
| --- | --- | --- |
| Machine drafts read badly | People see awkward wording, worst in Hindi and Bengali | Marked as machine-drafted in Settings; English is one click away; reviewers fix them through pull requests or Weblate |
| Weblate shows Fluent plurals as raw syntax | Its [format table](https://docs.weblate.org/en/latest/formats/fluent.html) lists no plural support for Fluent | Few messages select on numbers; the parity test catches broken forms before merge |
| Windows and Linux right to left cannot be checked on a Mac | Bugs could reach users | Test languages in CI shots on each platform; the Arabic pilot covers every platform before more languages |
| Hosted plan changes | The free plan could end | Weblate is open source and the files live in the repository, so nothing is locked in |

**Settled already.** The translation website opens when reviewers come forward (0080, point 11). Until then, drafts live in the repository, as Obsidian's do.

**Open: where does the Mac app read its language before the engine starts?** It decides how the Settings language row works on the Mac.

**Open: what the Mac must declare for the per-app language setting.** A short test settles it: add one language folder and see whether System Settings offers it.

## Sources

- [Fluent for Firefox developers](https://firefox-source-docs.mozilla.org/l10n/fluent/tutorial.html) and [Fluent 1.0 announcement](https://hacks.mozilla.org/2019/04/fluent-1-0-a-localization-system-for-natural-sounding-translations/)
- [Firefox test modes, bug 1580599](https://bugzilla.mozilla.org/show_bug.cgi?id=1580599)
- [Pontoon repository](https://github.com/mozilla/pontoon)
- [Zotero localization](https://www.zotero.org/support/dev/localization), [Zotero's Fluent files](https://github.com/zotero/zotero/tree/main/chrome/locale/en-US/zotero) and [forum: strings missing from Transifex](https://forums.zotero.org/discussion/96408/some-strings-are-not-on-transifex-and-thus-arent-localised)
- [JabRef localization](https://devdocs.jabref.org/code-howtos/localization.html) and [JabRef decision to use Crowdin](https://devdocs.jabref.org/decisions/0001-use-crowdin-for-translations.html)
- [Obsidian translations](https://obsidian.md/help/translations)
- [Weblate Fluent format](https://docs.weblate.org/en/latest/formats/fluent.html) and [Weblate hosting plans](https://weblate.org/en/hosting/)
- [ICU4X 2.0 release](https://blog.unicode.org/2025/05/icu4x-20-released.html) and [ICU4X 2.1 release](https://blog.unicode.org/2025/10/icu4x-21-released.html)
- [Apple: change the language your Mac uses](https://support.apple.com/en-au/guide/mac-help/change-the-system-language-mh26684/mac)
- [Microsoft: layout, fonts and right to left](https://learn.microsoft.com/en-us/WINDOWS/APPS/design/globalizing/adjust-layout-and-fonts--and-support-rtl) and [Lugha.WinUI notes on unpackaged apps](https://www.nuget.org/packages/lugha.winui)
- [GTK 4 locale direction](https://docs.gtk.org/gtk4/func.get_locale_direction.html)
- Ibis decision records 0058, 0079 and 0080 in `docs/decisions/`, and the Ibis source on `main`

Some sources were read in full; others are search summaries of the page. Each claim that rests on one summary is worded as reported, not as fact.
