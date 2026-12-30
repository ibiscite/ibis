`ibis reading-week --zotero` lists PDF highlights and underlines created in
the past seven days across the selected local Zotero libraries. Leave out
`--zotero` to use the app's library selection. Each line gives the paper with
its printed page, library and UTC time, then the marked words, the comment and a
link to that annotation in Zotero. Group libraries can include other readers' marks.

The same list opens from the Library menu. It uses the local highlight
inventory, skips missing or invalid creation times and ignores later edits
when dating a mark. It shows the newest 100 entries, and the window's filter for
marks with comments looks only among these. In `--json`,
`notice` says that marks were left out, `item` identifies the library and paper,
and `facts` holds the kind, page and UTC time.
