In the app, **Share as Link** offers these beside your synced folders. Add a
token for Zenodo or GitHub in Settings › Libraries › Online services, or with
`ibis accounts save`. Ibis first lists who receives which files, with the names
they have on your computer, and which links could give others access. It sends
nothing until you say yes to that list, and each yes counts once. If a file or
the account changes after that, it asks again.

```sh
ibis accounts save zenodo
ibis upload vale2024lanterns fen2023clouds --to gist
ibis upload --document paper.qmd --file library.bib --to zenodo --pdfs
```

Only a person at a terminal can say yes. Without one, or with `--json`,
`ibis upload` shows the list and sends nothing. AI apps have no upload.
Exit code 7 means that something may be online that Ibis couldn't confirm:
open the printed page before you try again. `--to zenodo-sandbox` tries an
upload on Zenodo's test site, which has accounts of its own.

**Create draft on Zenodo** makes a Zenodo draft from the pack with your own
personal access token, which needs only the `deposit:write` scope. Ibis keeps
the token in the system's secret store and reads it for one upload. Ibis uploads
the files one by one (at most 100), puts the reading list in the description,
and opens the draft: only you see it until you add the authors and press
Publish on Zenodo, which gives it a DOI. It needs Online actions on. Leave
PDFs out unless you may publish them.

**Create secret Gist** posts the pack's text files (the reading lists and
reference files, never attached files) as a secret GitHub Gist with your own
token, which needs only the `gist` scope. A secret Gist is unlisted, not private:
anyone with its link can read it. It also needs Online actions on.
