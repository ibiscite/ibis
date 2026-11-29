# Ibis Word insertion proof

The task pane inserts the first APA citation and bibliography at the caret in a blank disposable Word document. It reads an Ibis citation file chosen in the pane. The file carries the two rich-text controls and the same portable citation data used by the Ibis DOCX prototype. Ibis selects and formats the reference before creating the file. The pane checks that Word retained both controls before storing the reference data in a custom XML part.

## Prepare a disposable citation file

Use an Ibis binary with the editable DOCX prototype from [#2214](https://github.com/ibiscite/ibis/pull/2214). For an invented BibTeX library containing the key `Vale2024`, run the following command. Omit `--page` for a citation without a locator.

```sh
python3 plugins/word/prepare.py --ibis /path/to/ibis --file refs.bib \
  --key Vale2024 --page 7 citation.json
```

Use `--zotero` to select from Zotero instead of `--file`. Supply `--item-id` with the item ID JSON from Ibis search when the record has no citation key. Keep the citation file with the disposable document since both contain the cited bibliographic fields.

## Check the command offline

With the repository's frontend development dependencies installed, run:

```sh
node --test plugins/word/word.test.mjs
IBIS_WORD_TEST_BIN=/path/to/ibis node --test plugins/word/word.test.mjs
```

The first command drives the form and checks the calls made to a stand-in for Word. It exercises the blank-document check and cleanup when Word drops a control. The second also uses the real Ibis CLI with invented BibTeX and a loopback Zotero fixture, reconstructs the DOCX from the captured calls, and checks library-free refresh and a locator edit on that copy.

## Qualify the Word host

The manifest is for an isolated Office profile and a coordinated desktop slot. It expects an approved HTTPS development origin at `localhost:37477` and the official Office.js runtime. Once those are available, open a new disposable document, load the pane, choose the citation file, and select **Insert citation**. Save and reopen the result, then use `ibis __word` in a fresh Ibis configuration to refresh and change the locator. Confirm that Word kept the inline and block controls and the custom XML part. The offline test proves the handoff to the Word API boundary. Word's insertion and save behavior require this live check.

- [Word OOXML insertion](https://learn.microsoft.com/en-us/office/dev/add-ins/word/create-better-add-ins-for-word-with-office-open-xml)
- [WordApi 1.4 custom XML parts](https://learn.microsoft.com/en-us/javascript/api/requirement-sets/word/word-api-1-4-requirement-set)
