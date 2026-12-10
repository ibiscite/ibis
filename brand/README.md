# Ibis brand

The logo, app icon and other brand files for Ibis. Use the files in [`exports/`](exports/); they are made from one editable master.

## Which file to use

| You need | Use |
|---|---|
| The logo on a web page or README | `exports/ibis-logo.svg` (light backgrounds), `exports/ibis-logo-on-dark.svg` (dark) |
| The logo where SVG is not accepted (slides, documents) | `exports/png/ibis-logo-800.png`, `exports/png/ibis-logo-on-dark-800.png` |
| The bird alone | `exports/ibis-mark.svg`, `exports/ibis-mark-on-dark.svg` |
| Welcome in a native app | `exports/png/ibis-mark-512.png` on light, `exports/png/ibis-mark-on-dark-512.png` on dark |
| About in a native app | The mark, as Welcome shows it; the tiled app icon only where the system expects an app icon |
| Mac app icon | `native/macos/icon.icns`, generated from the brand master |
| Windows app and window icons | The generated MSIX assets in `native/windows/package/msix/Assets`; its `Ibis.ico` (16 to 256 px) is the exe and window title bar icon |
| Linux app and window icons | `exports/png/ibis-app-icon-512.png`, registered and installed under the GTK application ID |
| macOS menu bar, Windows notification area, GTK status item | `exports/png/ibis-menu-bar-colour.png` and `-on-dark` in colour by default, `exports/png/ibis-menu-bar.png` as a macOS template under Monochrome menu bar icon, `exports/ibis-tray-light.ico` or `exports/ibis-tray-dark.ico` on Windows, the Linux symbolic icon for GTK tray hosts that can tint it |
| One colour (print, stickers, monochrome) | `exports/ibis-mark-flat.svg`, `-black.svg`, `-white.svg` |
| A profile picture (GitHub, social sites) | `exports/png/ibis-avatar-512.png` |
| GitHub's link preview | `exports/png/github-social-preview.png`: repository Settings, General, Social preview, Edit, Upload |
| An app store or download page icon | `exports/ibis-app-icon.svg` or `exports/png/ibis-app-icon-*.png`; dark: `ibis-app-icon-dark` |
| A website favicon | `exports/favicon.svg` (follows light and dark), `exports/favicon.ico` |
| Website icons | `exports/png/apple-touch-icon.png`, `icon-192.png`, `icon-512.png`, `icon-maskable-512.png`, listed in `exports/site.webmanifest` |
| A link preview for a website | `exports/png/og-image.png` (1200 × 630) |
| Brand colours and website themes | `exports/colors.css` (CSS variables with light, dark and dim themes) or `exports/colors.json` |
| The logo drawing itself (websites, slides) | `exports/ibis-logo-animated.svg`, `exports/ibis-logo-animated-on-dark.svg` |
| The bird alone drawing itself (splash, loading, video corners) | `exports/ibis-mark-animated.svg`, `exports/ibis-mark-animated-on-dark.svg` |
| Video title, end card and YouTube banner | `exports/png/video-title-card.png`, `-title-card-dark.png`, `-end-card.png`, `-youtube-banner.png` (1920 × 1080; banner 2560 × 1440) |
| A YouTube thumbnail | Edit `words.thumbnail` in `settings.json`, rebuild, then use `exports/png/video-thumbnail-template.png` |
| The quote mark from the app's citation shelf | `exports/ibis-quote-beak.svg` or `exports/macos-picker/pickerQuote*.pdf` on macOS |
| The WinUI search mark | `exports/png/ibis-picker-mark-64.png`, tinted by the native control for each Windows theme |
| The macOS or GTK search mark | `exports/macos-picker/pickerMark*.pdf` or `exports/png/ibis-picker-mark-{light,dark}-64.png`, in the theme's flat Scarlet |

## Rules

M is the height of the bird.

- **Space.** Every file already keeps 0.135 M free on each side for the soft shadow. On a page, keep at least 0.25 M clear around the logo.
- **Logo.** The wordmark's capital height is 0.55 M, centred on the bird, with 0.34 M between the beak tip and "Ibis". Show it about 240 px wide in a README. When the bird would be under 24 px tall, use the bird alone.
- **In a container.** The bird is 62% of the height of an app icon, avatar or maskable icon. Favicons use the largest bird that fits.
- **Optical centre.** The bird's weight is in its head, so its outline's centre looks too far left. Square files and containers move it sideways halfway toward its centre of mass (which `build.py` measures from the master) and, vertically, keep the outline's centre lifted 0.75% of the container, just above the middle.
- **Eye.** The bird has an eye, cut out so the background shows through it. It is cut crisply after the depth, and `eye_depth` in `settings.json` (0 for flat, 1 for full) sets how much soft shading shows inside it. Favicons leave it out, because it would be under a pixel.
- **Depth.** A soft light along the top edge, a shade along the bottom, a tight contact shadow and a wide, faint ambient shadow, all set in `settings.json`. The soft depth is for 48 px and up; smaller uses the flat bird. Favicons use a slightly thicker neck so the bird still reads at 16 px.
- **Colour.** Scarlet 600 `#C23A1C` on light backgrounds and Scarlet 400 `#F2552F` on dark (the darker stop of the dark gradient, so a white check still reads on it). Text is Ink `#171717` or Slate `#525252` on light, and near-white on dark. The full Scarlet scale (50 to 900) is for websites and videos: tints for backgrounds, 600 to 800 for text and links on light. Never stretch, outline or recolour the bird in other hues, or add effects.
- **Themes.** `brand/build.py` generates website colour roles in the app’s `tokens.css` and the portable `colors.css`: light by default, dark when the system is dark, and an optional dim theme (`data-theme="dim"`) for a softer charcoal. Each theme names the same roles: `bg`, `surface`, `line`, `text`, `muted`, `accent`, `accent-soft`.
- **Motion.** The logo animation draws the neck, grows the head and beak out together as one shape, then fades in the wordmark, in about 1.5 s. People who ask their system for reduced motion see the finished logo. Use it once per page or video, never on a loop.
- **Words.** Use `words.tagline` in `settings.json` for the public headline. Say "early preview" until 1.0, and name only what ships today.

## Interface icons

`icons/*.svg` are Phosphor Regular drawings from `@phosphor-icons/core@2.1.1`,
under MIT ([`icons/LICENSE-phosphor`](icons/LICENSE-phosphor)), vendored
unchanged. Each file is named for what it means in Ibis (`peek`, `settings`,
`reset`), and [`icons/SOURCES.json`](icons/SOURCES.json) names the upstream glyph,
so updating is a copy. One meaning, one glyph. A glyph Phosphor lacks is drawn on
its 256-unit grid at Regular weight (16-unit stroke, round caps and joins,
outlined to a fill). The build writes `website/shared/icon-art.ts`; never edit it
by hand. `Icon` draws 16 px in controls and menus and 20 px in a list's lead
column ([decision 0053](../docs/decisions/0053-window-grid-and-icons.md)). The
Ibis bird and logos remain our artwork and never stand in an icon's place.

## Changing the brand

1. Edit `settings.json` for colours, sizes, depth, motion or words, or `master.svg`
   for shapes. The wordmark is Inter Display SemiBold, already outlined.
2. From the repository root, run `python3 brand/build.py`. This rebuilds every
   brand export, the Windows/macOS/Linux icons and the small in-app beak.
3. Look at the changed PNGs on light and dark backgrounds, including small
   entries. Check that eyes, shadows and text are clear and nothing clips.
   For YouTube, keep text inside the centre safe area (1546 × 423).
4. Open a pull request with the inputs and all generated changes.
5. After merging, the maintainer re-uploads `exports/png/github-social-preview.png`
   and `exports/png/ibis-avatar-512.png` to GitHub if they changed.

The build needs Python 3, librsvg's `rsvg-convert`, fontconfig and Inter Display
(the Linux CI packages are `librsvg2-bin` and `fonts-inter`). The generator writes the macOS icon and Windows Store assets. Rendering uses Pango's fontconfig backend on every platform so it
matches the font check, rather than the host's native font substitutions.
Never edit generated SVGs, PNGs, icon containers
by hand.

`python3 brand/build.py --check` is the drift check; Linux CI runs it. It rebuilds into a temporary folder and names every stale,
missing or unexpected generated file, without changing the checkout.

Design explorations (the design canvas, rejected options, screenshots) stay outside the repository. When one is chosen, record it in `docs/design.md` and here.

## Writing-place marks

Welcome's "Where do you write?" rows and the Demo's tabs mark each place.
Markdown uses the Markdown mark by Dustin Curtis
(https://github.com/dcurtis/markdown-mark), dedicated to the public domain
under CC0 1.0, redrawn as a path in
`native/macos/Sources/IbisNative/Shared/WritingPlaceMark.swift`. LaTeX is our
own typesetting of the word in the system serif, in the same file; no image is
copied. Both are template drawings that take the text colour around them.
Word shows the installed app's own icon, read at run time and never shipped.
Google Docs and other places use system symbols: Google's logo is its
trademark.
