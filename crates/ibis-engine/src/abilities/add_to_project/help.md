Add references to a project's own `.bib` file. Name a project you saved in Ibis, or the
file itself, and the citation keys:

```sh
ibis add-to-project thesis.bib vale2024lanterns fen2023clouds
```

Ibis shows the new entries first and asks. `--yes` adds them without asking. A reference that
is already there, also with the same DOI under another key, stays as it is. Nothing else in the
file changes.
`ibis undo` with the token it prints takes the new entries out again, as long as nobody
changed or cited them.
