# Facts that cost time

Things about testing and the apps around Ibis that aren't visible in the code. Add a line
when something took you an hour, and delete it when it is no longer true. Set-up and
commands are in the [guide](../GUIDE.md).

## Continue on a new computer

1. Clone the repository and follow [the guide](../GUIDE.md#set-up). Nothing else is needed.
2. Open the pinned issue "Where Ibis stands and what comes next". It lists the pull requests
   in the order to try and merge, and the open work.
3. Any editor or agent will do. Agents read `AGENTS.md`, and the way of one change is
   `.agents/skills/one-change/SKILL.md`.

## Tests

- `cargo nextest` stops a hung test, `cargo test` doesn't. Without PDFium or Node 24 about 30
  PDF and plugin tests fail; `scripts/dev.sh check tests` finds both.
- On a Mac the temporary folder is a link. A test that compares paths must use the
  one Ibis resolved. To see such a fault on Linux, set `TMPDIR` to a link.
- Never prove a time limit with a fixed number of seconds. Prove it by the answer, with busy
  loops beside it.
- A test that fails "now and then" was usually a real fault. Repeat only that step in a loop,
  with a few busy loops beside it, or hold one part still with `SIGSTOP`.
- Two pull requests that pass alone can break main together. Merge main in before a risky one.
- For plugin tests by hand, set `IBIS_CONFIG_DIR` to the path printed by
  `python3 scripts/native_check.py profile`.
- `scripts/dev.sh package` needs `IBIS_TEST_PACKAGE=1` for a trial package.

## Checking other systems from Linux

- Core for the Mac and Windows: `cargo clippy --target aarch64-apple-darwin` or
  `x86_64-pc-windows-msvc`, with stand-ins for the C compiler, archiver and `xcrun` that write
  empty files. It compiles and never runs.
- GNOME without GTK: point `PKG_CONFIG` to a script that answers `--version` with 1.8.1,
  `--modversion` with 99.0.0 and everything else with success, then run clippy on
  `native/linux/Cargo.toml` with a target folder of its own.
- Swift and C# compile only on their systems or on GitHub. AppleScript mistakes show only in
  the real Word.
- Never run `cargo fmt` inside `native/linux`.

## Word

- Word's Undo restores fields but not document properties, so each citation carries its own
  style and language.
- In AppleScript for Word, names such as `kind` and `inside` can't be variables, and one bad
  name stops every citation.
- macOS blocks other apps from Word's folder, so setting up the pane may need a copy made in
  Finder.

## LibreOffice

- `soffice` with a script address hands over to the open LibreOffice. If none is open it
  becomes the app and hangs, so tests wait for the profile's `.lock`.
- A footnote's number is one place in the text but as many characters as it shows. Count
  from the text before it.
- Measure speed inside Writer. Steered from outside it is several times slower.
- Writer 24.2 and 26.2 differ. Run `writer_live_test.py` on the version people have.

## Zotero

- Its idle backup writes a new file and swaps it by renaming. It keeps no write-ahead log on
  network drives.
- There is no way to ask plain Zotero what is selected; the apps read the titles of the
  selected rows and the core matches them.
- Zotero gives a new PDF its text by itself only sometimes.

## Obsidian

- For a test in the real app, start it with `--remote-debugging-port` and connect with
  Playwright's `connectOverCDP`; `_electron.launch` hangs.
- In a settings row's `render`, `setDesc` freezes 1.13. Use `descEl.setText`.
- The directory warns about `child_process`, which the plugin needs, and about `fs`, which it
  doesn't use: keep that out.

## Mac

- A try in the real app needs the screen to itself and no second copy of Ibis running.
- `target/shell-replies` belongs to one branch. After switching, delete it and run
  `cargo test -p ibis`, or `ContractFixtureTests` fails.
- After a change to a Swift test, build again before `swift test --skip-build`.

## GNOME

- GTK ignores `GDK_DPI_SCALE`. For large text set `Xft.dpi` in the X root's resources.
- Menu items have no name for screen readers until `crate::name_menu_items` runs.
- `dbus-monitor` on the accessibility bus shows what a screen reader hears.

## Windows

- Closing at once with exit code 0xC000027B is an exception in WinUI. In a test profile
  it is written to `ibis-crash-PID.txt` in the temporary folder.
- Windows can refuse the clipboard for a moment while another program holds it.

## AI apps

- Claude Code leaves out a tool whose input has `anyOf`, `oneOf` or `allOf` at its top. Keep
  the inputs plain objects.
- Apps rename themselves and move their settings files often. Look at the maker's own
  documentation before changing one.

## Lookup services

- Crossref without a key answers one list search and five single DOIs a second. It holds
  copies of famous titles under wrong DOIs, and names retracted works "RETRACTED: ...".
- OpenAlex without a key allows about 100 searches a day; single works are free.
- PyPI's full answer for some packages is over the 2 MB Ibis reads. Ask for one version.

## GitHub

- About 20 jobs run at once, 5 of them on Macs. A Mac job that finds no free Mac is dropped
  after 15 minutes or more. `Checks` still passes, with a warning, unless the pull request
  changes `native/macos` or `ibis-native-ffi`: Swift that no longer compiled reached main that way.
- After a push, wait a minute before marking a draft ready, or two runs meet on one commit.
- A website preview only builds the website. Look for `Checks` for the app, or
  `Checks (stack)` when the base is another branch. A merge conflict prevents CI.
  After changing the base, push the updated branch or reopen the pull request to test
  the new merge. A change of base alone does not start CI.
- Never delete the branch `updates`: installed apps look there for new versions.
- A Nightly is started by hand and replaces the one before it.
