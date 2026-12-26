# Ibis onboarding pathway

Dec 11, 2026

## Redesign, 2026-12-12

Welcome becomes seven short pages in three parts, two columns each, with no scrolling on any system: the left column teaches, the right column sets something up or lets the person try it. Every person is new, so the flow takes about three minutes and is worth doing, while practice can be skipped.

| Part | Page | Left: what it teaches | Right: what the person does or sets | Required |
| --- | --- | --- | --- | --- |
| Set up | 1 Hello | What Ibis is and is not, in three short facts with icons (cites from your library, works in any app, stays on your computer) | Sees the library Ibis already found | Yes, one press |
| Set up | 2 Library | Why Ibis needs a library and that more can be added later | Zotero, a .bib file, a new file or sample references (at most four rows; more found ones behind one row) | Yes |
| Practice | 3 First citation | Three numbered steps that tick as they happen: press the key, type, press Return | A practice page with a blinking caret; the citation lands in it. Change the key in place | Skippable |
| Practice | 4 A few more moves | What else the picker does, one line each | A checklist that ticks live in the practice picker: add a second paper (Tab), look inside one (Peek), try another format, find any command | Skippable |
| Make it yours | 5 Where you write | How each place gets its citations (an example per row) | Places, several allowed; the Word add-in or Obsidian plugin offer appears in place | Yes, defaults to Anywhere |
| Make it yours | 6 Settings | What each recommended setting does and what it sends | One Recommended settings switch, on; More options turns its list into single switches without moving anything | Yes, defaults on |
| Make it yours | 7 Ready | Where Ibis waits (menu bar, tray, background) | The three keys to keep (open, Commands, reopen last); Welcome stays in Help | Finish |

Layout rules, the same on all three systems:

- One window size that fits a 1280 by 720 screen at any scale, including Windows at 150% on a 1080p display.
- A slim part header (Set up, Practice, Make it yours) shows where the person is; dots under it count the pages.
- Each page has a row budget declared in the engine. Anything past it (more vaults, more found libraries) moves behind one row that opens Settings, never a scroll.
- Back on the left, Continue on the right; practice pages also show Skip practice, which jumps to page 5.
- Micro-interactions: steps tick with a small bounce, the citation lands with the scarlet quote marks drawn in, the last page ends with the bird and a short arrival. Reduce Motion turns them into fades.
- The keys page teaches Tab for adding to a citation, the key the picker uses now.
- Pages, words, row budgets and practice tasks are declared once in the engine; each system draws them with its own controls.

## First version (2026-12-11, built)

Cut Welcome from eight pages on the Mac to four screens on every system, and make the third one a real citation. Today the Mac asks about writing places, library, shortcut, paste permission, Office, features and a final page before the person has cited anything. Windows and GNOME show a shorter, different flow. The new path gets someone to their first citation in under a minute, sets up only what that citation needs, and hands everything else to the moment it becomes useful.

The four screens: **Hello** (what Ibis is, with the library it already found), **Library** (confirm or pick, or use sample references), **Try it** (press the shortcut, find a reference, press Return, watch it land), **Where you write** (optional, sets the format and offers the add-in for that app). A short last line says where Ibis lives and that it opens at login.

*Diagram: Four screens to the first citation, everything else later (onboarding path · 4 screens, then the rest at the moment of use)*

1 Hello · Sees the found library\
2 Library · Confirm or use sample\
3 Try it · One real citation\
4 Where you write · Format, add-in offer\
after Welcome\
Later, at the moment it is useful · Paste permission · at the first copy to an app · Feature tips · one a day, empty picker · Add-ins, AI apps · Settings, Set up more

The only accent is Try it: the screen that shows Ibis working is the point of the whole path.

## What onboarding is for

Onboarding has one job: the person leaves knowing how to call Ibis and having seen it work on their own references. Everything else is setup that can wait.

It must:

- **Prove value before asking for anything.** Show the library Ibis already found on the first screen, so the first impression is "it knows my references", not a form.
- **Teach by doing.** One real citation teaches the shortcut, search and Return better than any page about them. People skip reading tours; they remember what they did.
- **Ask only what the first citation needs.** A library and a shortcut. Format and add-ins depend on where they write, so that one screen is optional and pre-guessed from the apps installed.
- **Be the same path on every system,** drawn with each system's own components.
- **Be safe to leave.** Closing Welcome at any point leaves a working Ibis with good defaults, and Welcome can be reopened later (the Mac has it in the Help menu; Windows and GNOME get the same entry).

It must not:

- Ask for a system permission ahead of time. Paste access is asked for at the first paste into another app, with one line on why (see the Messages rules in docs/patterns.md).
- Tour features. Peek, Commands, bibliographies, checks and AI apps are taught later by one tip a day in the empty picker, and stop once used.
- Change another app or install anything into it without a press.
- Grow with every new feature. A new feature earns a tip or an offer, not a Welcome page.

## The pathway, screen by screen

| Screen | What the person sees | What they do | What it sets | Skippable |
| --- | --- | --- | --- | --- |
| 1 Hello | The bird, one line ("Ibis puts citations where you write, from the references you already have"), and the library it found: "Your Zotero library, 1,240 references" | Get Started | Nothing | Closing keeps defaults |
| 2 Library | Libraries found on this computer as rows, the best one ticked; Choose File; Use Sample References | Confirm, pick or use the sample | The library (more can be added later) | No: Ibis needs one, the sample counts |
| 3 Try it | A practice text box with a blinking cursor and one instruction: "Press Option-Space" (their key, with Change) | Press the key; the real picker opens; type two letters; Return; the citation lands in the box | The shortcut (a clash is caught here, in place) | Yes, "Skip" under the box |
| 4 Where you write | Chips for LaTeX, Word, Google Docs, Markdown and Obsidian, Pages and LibreOffice, Other, pre-ticked from installed apps; the matching add-in offer inline ("Add Ibis to Word") | Tick, untick, press Add for an add-in | Default format per place, add-ins only on a press | Yes |
| End line | "Ibis lives in the menu bar" (tray on Windows, background on GNOME), with Open at Login shown on | Done | Login item (on by default, one switch to turn off) | It is the last line |

Why this order: screen 1 earns trust with something real; screen 2 is the only true requirement; screen 3 is the moment of value and teaches the shortcut by use; screen 4 tailors without blocking. The practice box on screen 3 means paste permission is never needed during Welcome, because Ibis pastes into its own window.

What the person feels on screen 3 matters most. The citation landing in the box gets a small arrival (the receipt's check, the beaks drawn in), and the sentence under it changes to "That's it. Use the same key in any app."

## What leaves Welcome, and where it goes

Every feature stays. Each one moves to the moment it is useful, using the kinds in the message system (docs/patterns.md, Messages).

| Today in Welcome | Moves to | When it appears |
| --- | --- | --- |
| Paste permission (Mac Accessibility) | An offer on the first receipt after a copy into another app: "Copied. Let Ibis paste for you?" with Allow | The first time a citation goes to another app |
| Office and Obsidian setup | Screen 4's inline Add button; afterwards Settings > Connections | Only if that place is ticked or the app is installed |
| Features page (Peek, offline, AI apps, share, check, bibliography) | The daily tip in the empty picker, one a day, retired once used | From the second opening on |
| Ready page tips | The same tips | Same |
| Shortcut page | Screen 3, where the key is used, not described | During Welcome |
| Writing places page | Screen 4, shorter, pre-ticked | During Welcome |
| AI apps access | An offer in Settings > Connections, and in the picker when an AI app first asks | When an AI app first connects |
| Online lookups | On by default for basic lookups (existing pick); the first online result says where it came from | The first online result |

A "Set up more" list in Settings shows what is not yet set up (add-ins, other libraries, AI apps), each with one button. It replaces the urge to show everything on day one.

## One path, three native looks

The screens and words come from the engine, so the path is the same everywhere. Each system draws it with its own first-run pattern.

| Part | macOS 26 | Windows 11 | GNOME 50 |
| --- | --- | --- | --- |
| Window | Fixed-size window with a soft scarlet wash at the top, pages trade places with a short blur | Window with Mica, title bar hidden, content centred | `AdwWindow` with an `AdwCarousel` of pages, as GNOME Tour does |
| Progress | Four dots centred under the content | `PipsPager` centred | `AdwCarouselIndicatorDots` centred |
| Buttons | Back left, Continue right; Continue is the default button | Back left, accent Continue right | Flat Back left, `.suggested-action` Continue right |
| Library rows | `Form` rows with a checkmark | `ListView` rows with a radio | `AdwActionRow` with a check suffix in a boxed list |
| Try it box | A text view with a dashed outline that turns to a solid one when the citation lands | `TextBox` with the same behaviour | `GtkTextView` in a card |
| Where you write | Toggle chips in a flow layout | `ToggleButton` chips in a wrap panel | `.pill` toggle buttons in a `GtkFlowBox` |

Shared identity: the bird on screen 1, the scarlet beaks when the citation lands, the same four screens and words, the same sizes from the design rules.

## Open choice and next steps

The choice of path is yours, asked on its own. Within it, Try it stays skippable with a visible Skip, because some people install Ibis to set it up for later.

Next steps once agreed:

1. The engine declares the four screens and their words, replacing the current onboarding declaration.
2. Each system draws them with the components above; the Mac reuses its practice picker for screen 3.
3. Real screenshots of all four screens on the three systems go into the design review panel as an A/B against today's Welcome.
4. Paste permission moves to the first-receipt offer; Office and Obsidian setup move to screen 4 and Settings.
