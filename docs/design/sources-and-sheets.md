# Source checks and cited references

## Bibliography checks

A project can name one read-only `.bib` file, chosen in Settings › Citing ›
Projects. Ibis then checks a key before it delivers it: does this exact key occur
in that file? Name the file, never "the whole document". An unknown result is
never "missing", and Ibis never silently swaps a key. A project without a
bibliography never borrows another project's file. A formatted citation has no
key to check.

| What Ibis finds | What it means |
| --- | --- |
| One exact entry | The key is in the file |
| No entry after a complete read | Missing from the file |
| Unreadable, incomplete or uncertain | Ibis could not check the file |
| Several entries | The key is repeated in the file |
| Conflicting fields | The key may name another reference |
| A different work | Ibis refuses this key until the conflict is resolved |

A refusal keeps the selection and explains the conflict by the citation. The
document checks in the [Ibis window](../design.md#the-ibis-window) and
`ibis check` find the same problems in a whole manuscript.

## Check Citations

To check one citation in a colleague’s draft, select it and copy it. In the
picker, open **Commands** and choose **Check Copied Citation Locally**. Ibis
checks the copied text against your library, even with Online actions on.
It leaves the draft and clipboard alone. At the command line, pipe the same
selection into `ibis verify` without online options. Both checks use the copy
of a shared bibliography or zotero.org library already on this computer.
If there’s no complete copy, fetch or sync the library first.

**Check Citations** reads the citations on the clipboard and lists them in the
picker: in the library, different from the record, found online, or not found.
**Fix** applies the supported correction. **Add** saves a verified online match.
**Copy Corrected Text** keeps the surrounding prose.

## Passages

In [Preview](inspector-and-reader.md#preview) a person can copy a selected
passage with its citation. Highlights are made in Zotero.

Planned, for passages across the library:

- Agents need per-library permission for notes and annotations, and never receive private links.
- **Find a passage** in Zotero highlights, notes and comments, labelled as what it is. A note is never treated as a quotation from a guessed reference.
- **Open passage** opens a verified Zotero annotation, or says it only knows the page. Physical and printed pages show apart.
- **Copy quote with reference**: the stored text, printed page, reference and link. Comments stay separate, and nothing is summarised or shortened.
- **Export evidence brief**: chosen passages in order, an optional question, one new Markdown file, no private paths.
- **Changed copied key**: say when a key you copied has since been renamed, only for sources whose identity survives a rename.

## Cited since opening

**Cited Since Opening** in Commands opens **Cited** in the Ibis window, narrowed
to this run of Ibis. It is named for what Ibis knows: what it delivered, never
the document's own bibliography.

**Reference List** in Commands, and a row at the end of an empty search, deliver
the references cited in the app the person came from during this run, in the
style's bibliography order. The row says how many and where. The button reads
**Paste Reference List** or **Copy Reference List**. With a key format it offers
the BibTeX of those references instead, for the project's `.bib`. A reference
counts once per app, after a delivery succeeded. Hiding the picker keeps the
list; quitting Ibis, **Forget Recent Citations** or turning recent citations off
clears it. The command is absent when the app is unknown or nothing was cited.
