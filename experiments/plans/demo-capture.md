# Ibis demo capture plan

Dec 8, 2026

Record each window on its own, as a transparent layer of real app pixels, and compose the demos from those layers. That fixes the current clips' problems at the source.

## Goal and what went wrong

Every demo on the site and in the film should show the real app, look polished at every screen size and in both themes, and be quick to redo when the UI changes.

The current clips are crops of full-screen recordings, which caused:

- **Wallpaper and window tops** at the crop edges, such as the moon wallpaper and the Word ribbon.
- **Sliced text**, because document lines run past the crop edges.
- **Muddy dark mode.** The dark picker glass sits over a white Word page, and a visible seam shows through the glass.
- **Small text on phones.** A 1376 px crop shrinks to 350 px.
- **No room to move.** A camera zoom can only enlarge the same flat pixels.

## Options compared

| Way | Real app pixels | Sharp on phones | Wallpaper-free | Light and dark | Redo when UI changes |
| --- | --- | --- | --- | --- | --- |
| Full-screen recording, cropped (today) | Yes | No | No | Two takes | Re-record |
| **Window layers (ScreenCaptureKit)** | Yes | Yes, picker fills the frame | Yes | Two takes | Re-record, scripted |
| In-app offscreen rendering (SwiftUI ImageRenderer) | Partly: glass and AppKit views don't render | Yes | Yes | One switch | Re-render |
| HTML recreation with real output (try-it style) | No, rebuilt in code | Yes, live text | Yes | Follows the page | Edit data |

- **Window layers** use macOS ScreenCaptureKit, the framework behind Screen Studio and similar recorders. It can record one window, or a chosen set of windows, with everything else left out ([Apple](https://developer.apple.com/documentation/screencapturekit/capturing-screen-content-in-macos)). Each window becomes its own file with transparency: the Ibis picker in one, Word or Overleaf in another.
- **Offscreen rendering** gives perfect pixels at any scale. It cannot draw the picker's glass material, so the picker would look wrong.
- **HTML recreation** is the [Remotion-style approach](https://blog.logrocket.com/remotion-screen-recordings/) many launch videos use. A first version of it is built for the Features page (not live). It is sharp and light, but it is a recreation, not the app.

## Recommended pipeline

1. **Record layers.** On the Mac, record the Ibis picker window and the host app window (Word, Overleaf) as separate transparent files, plus a log of each key and click.
2. **Lay out.** Place the host window on a clean backdrop and the picker above it, exactly where it opened, or the picker alone.
3. **Move the camera.** Zoom onto the picker as it opens and onto the citation as it lands, timed from the key log, with eased motion and no full-screen zooms.
4. **Add guides.** Keycaps for the shortcut and Return, a drawn cursor for clicks, sped-up waits (compile, lookup).
5. **Export.** Site clips in light and dark at the page's size, and the film at 1080p60.

The real pixels stay untouched, and only the arrangement changes. So everything shown is real, yet each frame is composed as a launch video would be.

## Where each layer is used

| Place | What it shows | Layers | Size and look |
| --- | --- | --- | --- |
| Home, under the intro | Cite in Overleaf, then the PDF reference list updates | Picker over Overleaf, then a zoom onto the PDF | 16:10, light and dark |
| Home, Where you write | Cite in Word, the citation lands | Picker over Word, then a zoom to the sentence | 16:10, light and dark |
| Features: find, shorthand, retraction, add by DOI | One picker moment each | Picker layer alone, filling the frame on the page background | Picker at full size, so text stays readable on phones |
| Features: AI apps | Example chat, labeled as an example | Simulated chat, real Ibis output | Follows the page theme |
| Intro film | All chapters | Same layers on the film backdrop, camera keyed to keystrokes | 1080p60 |

The picker layer is laid onto a backdrop that matches the page, one for light and one for dark, and encoded as a normal MP4. No transparent video is needed in the browser, so every browser plays it.

## Steps, owners and time

1. **Capture tool** (on the Mac, about 1 hour). A small Swift command using ScreenCaptureKit. It records chosen windows, each to its own transparent ProRes 4444 file at 60 fps and Retina size, with the cursor hidden and a log of keys and clicks. It stays in `.local/`, not the repo.
2. **Set the stage** (on the Mac, about 20 minutes). Solid neutral desktop, Do Not Disturb, Word and Overleaf zoomed for readable text, real documents, the 192-work library, short queries. Light and dark.
3. **Record** (on the Mac, about 1 hour). The six site moments plus the film chapters, a 10-second test first.
4. **Compose** (cloud, about 2 hours). One script lays the layers on light and dark backdrops, adds the camera moves from the key log, and exports site MP4s and the film.
5. **Review** (cloud). A check of the frames, then side-by-side screenshots for the maintainer before anything goes live.
6. **Ship.** Swap the site clips in PR 2795, remove unused files, merge. The film stays local.

About half a day in all, mostly on the Mac. Nothing changes on the live site until step 6.

## Questions that were open

- [ ] Features picker moments: real picker layer (recommended), or the HTML recreation already built?
- [ ] When the Mac is free for about 2 hours of capture work.
