# Four Windows prototypes, December 25 and 26

Everything in the pictures is invented. The bundle carries only the project's public address, so its branches can go on GitHub as they are.

To open one: in a checkout of ibis, `git fetch prototypes.bundle 'refs/heads/prototype/*:refs/heads/prototype/*'`, then `git switch prototype/modern-a` and `scripts/dev.sh build` on Windows. The bundle needs only main. The prototypes were built on the main of their day and are not kept up to date.

| Branch | Pictures | What it tried | What became of it |
|---|---|---|---|
| prototype/modern-a | modern-a/ | One column. The results, and below them a white sheet that shows the reference or the found sentence with its page. Two left edges for everything; notices stand in the sheet. | The maintainer chose it ("yes A is good but needs refinements of design"). The one column, the citation line at the bottom and the button that names its goal stayed. The sheet went: the sentence stands in its own row now. |
| prototype/modern-a2 | modern-a2/ | A after a first critique: a deeper dark, a small warning mark beside the format instead of a yellow band, calmer type, the found sentence kept with large text, shortcuts that grow with the text. | Went into the picker of pull request 3311. The refined version (3343) shows notices over the end of the list instead of the mark. |
| prototype/modern-b | modern-b/ | Two columns: results on the left, a card with the paper and the found sentence on the right. A wider window. | Not chosen. Worth a look again if a permanent preview beside the list is wanted. |
| prototype/share-sheet | share-sheet/ | One Share sheet for the Library, documents and the picker: what goes out, how, a preview, then Copy, Save or Share. Pictures with "before" show the old two dialogs. | Became the Share sheet on all three systems, pull request 3323, with many repairs. Use that one; this is the first version. |

`became-on-the-way/` shows A on its way: the found sentence in the row, a word "add page" inside the citation (dropped: "no need to always ask for the page"), large and dark.
`what-it-became/` shows the refined picker of pull request 3343, with one before and after.
