# Ibis for Word

Citations in Word are kept in Zotero's own format:
- each citation is a field holding its CSL citation data;
- the bibliography is a field of its own;
- the style is stored in the document's `ZOTERO_PREF_` properties.

So a document Ibis wrote keeps refreshing in Zotero, and one Zotero wrote
refreshes in Ibis. Both clients below share `client.mjs`, which reads the
document's fields, asks `ibis call fields` what to write and writes it
([the method](../../docs/cli.md#citations-in-word-and-libreoffice)). The
style's footnotes become Word footnotes.

## Word for Mac: `mac.mjs`

`mac.mjs` drives the frontmost Word document through Apple Events, as
Zotero's Mac integration does. It needs Node and an `ibis` command. Options
after `--` name the library, as for any `ibis` command.

```sh
node plugins/word/mac.mjs insert --style apa --key vale2024 --page 7 -- --file refs.bib
node plugins/word/mac.mjs edit --field b1 --key vale2024 --page 41 -- --file refs.bib
node plugins/word/mac.mjs bibliography -- --file refs.bib
node plugins/word/mac.mjs refresh [--style chicago-notes-bibliography] -- --file refs.bib
node plugins/word/mac.mjs read
```

A field is `b<n>` (the nth field of the text) or `n<note>.<n>` (in a footnote),
as `read` lists them. This is also the real-Word check in
[testing](../../docs/testing.md).

## The Office add-in: `manifest.xml`, `taskpane.html`, `office.mjs`

The add-in writes the same fields through Office.js. It uses WordApi 1.5 for
field codes, `Addin` fields and footnotes, and WordApi 1.3 for document
properties. One manifest covers Word on Windows, Mac and the web.

`office.test.mjs` checks it against a stand-in for Word's object model and
the real `ibis` command. It has not run in a real Word yet, for these reasons:
- the pane reaches Ibis at the origin that serves it, and Ibis does not serve
  it yet;
- sideloading needs a trusted HTTPS certificate for `localhost`.

Microsoft's documentation says Word on the web supports WordApi 1.5. It also
says the web interface "primarily only supports fields as read-only". Whether
the web lets an add-in insert `Addin` fields is not documented and is
untested.
