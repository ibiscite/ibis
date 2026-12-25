# Desktop search

In **Settings › Libraries**, keep the saved library in picker search and
turn on desktop search for each library you want to expose. These device
grants are separate from the desktop's own provider switches. GNOME Shell
and Plasma use the same D-Bus service. For Walker, bind the installed GTK
launcher with `--walker` (for example `ibis-gtk --walker`). Enter a query,
press Return and choose a result. Walker uses its plain-text dmenu mode.

## Package checks

From the repo root, build the CLI with `cargo build --locked -p ibis` and run
`bash native/linux/search/check.sh`. This uses an isolated profile, two
identically titled references, a private D-Bus connection, and a Walker
test double. Debian's `check.sh` also starts the installed app through the
bus under X11 and checks the actual picker selection.

On a disposable desktop account with only the test package installed,
use the following checks for each package.

1. Choose a copy of `fixtures/website/sample.bib` with the file chooser.
   Enable the desktop's own search provider alone. Search for `vale2024lanterns` and
   confirm no results. Grant the library in Ibis and quit Ibis.
2. Search for `vale2024lanterns`. Check for a document icon and no open
   window until activation. Choose it and check that Lantern gardens is
   selected. Search for `fen2023clouds` while Ibis is running. Check for
   a book icon and that the same picker selects Clockwork clouds.
3. Disable the library and retry a previous selection. The picker should
   stay unchanged. Re-enable the grant, remove the book from the disposable
   copy, and repeat. Try Walker selection and cancellation on a host install.
4. Quit and remove the test package. Check the service, both descriptors
   and the launcher are gone, the service cannot be activated on a fresh
   bus and the library file remains.
