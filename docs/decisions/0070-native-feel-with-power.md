# 0070 Native feel with power, detect then confirm

**Decided** 2026-11-30 by the maintainer, answering direction questions about
the native apps' design. It builds on
[0066](0066-native-shells-use-system-parts.md) and
[0067](0067-whatever-people-have.md) and changes neither.

## The decision

1. **Between the system's own apps and Raycast.** Ibis feels like part of
   each operating system (system controls, plain words, nothing to learn for
   a new user) and is as fast and adaptable as Raycast or Alfred for a power
   user: every action has a key and a place in the command list, and depth
   is one key away rather than on screen. Where the two pull apart, the
   default view follows the system and the power stays reachable by keyboard.
   Each system's app works the same and looks like its own system
   ([0066](0066-native-shells-use-system-parts.md), point 7).
2. **Detect, then confirm.** Ibis finds the library, styles, the app in front
   and whether paste works on its own, and shows what it found and where it
   came from. Settings holds only real preferences and overrides, a few rows
   per pane. A choice Ibis can infer has no control.
3. **Parity of outcomes, not of screens.** Each outcome people relied on in
   the Tauri app (detection, quiet updates and the rest) is kept, and its
   presentation is redesigned for each native app. A Tauri feature that did
   not earn its place is dropped, with the reason recorded.
4. **Review by gallery.** Every visible change is shown on one page of every
   affected screen, light and dark, before and after. The maintainer
   comments on any screenshot, and the comments are applied as one batch.

The Tauri-specific rules ended with [the removal of the app](https://github.com/ibiscite/ibis/issues/2510).
