# 0080 Every language, right to left, with English beneath

**Decided** 2026-12-08. Asked whether to wait for the string freeze or ship
machine-drafted languages now, the maintainer chose shipping now, then said
either was fine as long as it is done the right way and future proof. He
asked for the approach established open source apps use, and for changes to
the code where they make it safer. This decision replaces the English-only
point of [0073](0073-milestones-and-zotero-documents.md) and amends
[0058](0058-interface-language.md). The rest of 0058 stands: one catalogue
per language, citations keep their own language, and logical layout with
isolated mixed-direction text.

**Amended** the same day, when the maintainer left both open choices to
research: the Mac follows macOS's per-app language (point 5), and Weblate is
the translation tool once reviewers come (point 11). The order stays as
below: foundations, right to left on every platform, the Arabic pilot, then
the other languages.

**Amended** 2026-12-09, when the maintainer asked for the Mac first, built
the standard way so Windows and Linux follow the same pattern. Points 5 and
8 now say how each part learns its language and formats dates, and point 12
lists it for every platform.

## The decision

1. **English is beneath every language.** A language is a chain of Fluent
   bundles: its own, then English in an English bundle, as Firefox's
   fallback chain works. A message missing from a translation, or one that no
   longer parses, is formatted by English with English plural rules. A
   translation can lag a wording change without blocking it or breaking a
   screen, so a wording change is made once, in English. The value and the
   `.app` and `.settings` attributes fall back together as one message, so a
   translated sentence never carries an English fix. Translations leave out
   `.cli` and `.agent`, which only English uses (point 10).
2. **One list of languages.** `ibis_core::contract::Language` names each
   language once, with:
   - its BCP 47 tag, such as `zh-Hans` or `pt-BR`;
   - its name in that language;
   - its direction;
   - its review state: `machine` or `reviewed`.

   The `InterfaceLanguage` preference and its Settings row, the catalogue
   files it loads, the shells' tables and the Mac's `CFBundleLocalizations`
   are all made or checked from this list, never kept as copies. Settings
   shows each language by its own name.
3. **Machine-drafted until reviewed.** A drafted language ships, and its
   Settings row names it as a machine translation. Once a person fluent in
   the language reviews it, its state becomes `reviewed`. Each translation
   records the English it was made from, as a fingerprint per message in
   `locales/<tag>.from.json`. `node scripts/translations.mjs stale` lists
   messages whose English has changed since, so they are redrafted or
   reviewed and never left silently stale; `record` notes the English a
   message follows once it is. A stale message is never a failure, so
   English changes freely. A change of meaning takes a new message id, as
   Mozilla asks of its own strings. A catalogue in `locales/` that is not
   yet in the list is a draft: tests check it, and builds leave it out.
4. **Translations follow the source exactly.** A test refuses a translation
   that has:
   - a message English lacks;
   - a variable or term English does not use;
   - a selector without a default;
   - a plural selector missing a CLDR category its language needs. Arabic has
     six, Japanese one.
5. **The system language is matched properly.** Negotiation compares full
   tags with likely subtags (`fluent-langneg`), not just the first subtag. A
   `zh-TW` or `zh-Hant` system does not get Simplified Chinese, and `pt-PT`
   gets `pt-BR` only when nothing closer exists. Tests pin these cases. The
   engine's negotiation is the only one. On the Mac, the language follows
   macOS: the system's languages and the per-app language in System
   Settings, under Language & Region, Applications. The Mac's Settings row
   opens that page. macOS then words Shortcuts, Spotlight and Siri in the
   same language as Ibis's windows, which no setting inside Ibis can do.
   Windows and Linux have no per-app language, so their Settings row chooses
   it, and the change applies the next time Ibis opens. Shells take the
   language from the engine. A table read before the engine starts uses the same
   generated negotiation and the saved preference, so it cannot disagree with
   the engine.
6. **No shell builds a sentence around a number.** Words that select on a
   number are formatted where CLDR plural rules live. That is the engine, or
   `Intl.PluralRules` in the Word pane and Obsidian. Those get a message
   with `$count` as one text for each of the language's CLDR categories,
   which the engine writes, and pick one by the number, as Apple's
   stringsdict and Android's plurals do. A shell table never
   binds a placeholder to a variable that any language selects on, and a test
   enforces this. How the Mac carries plural forms before the engine starts
   (generated variants, or an Apple string catalogue that also words App
   Intents and Shortcuts) is decided by a spike. Whatever it is must keep
   the engine's language choice and one source.
7. **Right to left by direction, not by language.** A language's direction
   comes from the list:
   - The Mac app follows its interface language, so AppKit and SwiftUI
     mirror.
   - Windows sets `FlowDirection` on each window.
   - GTK sets the default widget direction.
   - The Word pane sets `dir` on its page.

   Interface text isolates each argument with the FSI and PDI marks
   (U+2068, U+2069), in every language, because an Arabic title in a French
   sentence breaks without them, just as a Latin title in an Arabic one
   does. The engine marks an argument that has letters in it, unless the
   message selects on it: numbers and the engine's own keys stay as they
   are. `catalogue::say` and app-audience sentences are marked, and shell
   and plugin tables mark their placeholders. Terminals, agents, files and
   anything copied or pasted stay unmarked (`catalogue::text`). The Mac's
   menus and windows show the marks as nothing. Checking VoiceOver and the
   other screen readers with them is deferred: the maintainer asked to ship
   Arabic first and check screen readers later.
8. **Digits stay Latin and dates follow the interface language.** Numbers in
   interface text use Latin digits (`-u-nu-latn`), as citations, keys and
   pages do. Dates and relative times use the platform's formatter with a
   locale made of the interface language, the person's own region and Latin
   digits: `zh-Hans` in the United States writes 2026年1月1日 with the
   region's other conventions. The engine sends dates as ISO 8601 and never
   formats one for a person itself.
9. **Pseudo-languages test every screen.**
   - `en-XA` accents every letter and runs about 40% longer.
   - `ar-XB` turns the whole interface right to left.

   Both are made from English by the engine at run time, chosen with an
   environment variable that only review builds read. Neither is in the
   language list, so they never reach Settings, `CFBundleLocalizations` or a
   release. The shells' review shots run in both, so hard-coded text, clipped
   labels and broken mirroring show up without a real translation.
   `scripts/literal-text.test.mjs` also refuses new literal text in native
   code.
10. **The command line and agents stay English.** Scripts and agents parse
    this output, and the MCP schema is English for every client (0058). The
    Word pane is interface, not command line. The app starts the pane's
    server with its own interface language (point 12).
11. **Translation tools come later.** The files stay plain Fluent in the
    repository. A hosted tool can come when reviewers do, if it keeps
    Fluent's selectors and plurals intact. That tool is Weblate's Libre
    plan: it is free for public projects under a libre licence, reads
    Fluent with syntax checks, and is open source, so it can be self-hosted
    if the plan ends.
12. **Every part learns its language the same way.** The engine's
    `Language` list and negotiation are the only ones; each row below only
    says where the preferred languages come from.

    | Part | Mac | Windows | Linux |
    | --- | --- | --- | --- |
    | Shell, before the engine starts | macOS's languages for Ibis, per app in Language & Region | Settings' choice, else the Windows display languages | Settings' choice, else `LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG` in gettext's order |
    | Shared picker daemon | `picker/hello` names the shell's language once per connection; one without it speaks English | same | same |
    | A process the app starts (`serve --stdio`, `word serve`) | `--language TAG` | same | same |
    | Work a request starts on another thread | `catalogue::carried` keeps the request's language | same | same |
    | Dates and numbers | interface language, the person's region, Latin digits (point 8) | same | same |
    | What the system shows outside Ibis's windows | `.lproj` strings files made from the catalogue: `Localizable`, `AppShortcuts`, `InfoPlist` (permission prompts) and `ServicesMenu` | not yet | not yet |

    The settings file and its folder are named once, in `ibis_os::paths`, and
    `ibis_native::language::for_shell` reads the saved choice for Windows and
    Linux. The Mac does not read it: macOS's per-app language is the choice.

## First languages

The first ten, all machine-drafted: Spanish (`es`), Simplified Chinese
(`zh-Hans`), Hindi (`hi`), Arabic (`ar`), Brazilian Portuguese (`pt-BR`),
French (`fr`), German (`de`), Japanese (`ja`), Russian (`ru`) and Bengali
(`bn`). Arabic comes first, end to end, because it tests right to left and
six plural forms. Each language first covers the interface people see: the
picker, Settings, Welcome, the Ibis window, menus, notices and the Word pane.
Arabic is listed on the Mac, Windows and Linux at once, as the maintainer
asked. Its Settings row on the Mac opens Language & Region, and says the
language is a machine translation while it is one.
