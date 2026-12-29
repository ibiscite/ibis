With online actions and Unpaywall enabled and your email set, read a quotation
of up to 1,024 characters from standard input. The first command shows what
would be sent. Replace TOKEN with the value from that preview to proceed.

```sh
ibis check --free-copy 10.5555/invented.1 < quotation.txt
ibis check --free-copy 10.5555/invented.1 --confirm-free-copy TOKEN < quotation.txt
```

The preview is specific to the DOI, email address and quotation. Only the DOI
and email go to Unpaywall. Ibis fetches an available PDF from its host,
checks the quotation locally and discards the file. Compare page numbers
with your edition. A partial match is inconclusive. The preview and a match
exit with 0. A missing, ambiguous or unchecked quotation exits with 1.
