# Data built from public sources

- `nlm-journals.bin`: MEDLINE journal abbreviations from the NLM Catalog, courtesy of the U.S. National Library of Medicine (public domain; see NLM's [terms and conditions](https://www.nlm.nih.gov/databases/download/terms_and_conditions.html)). Styles that print abbreviated journal titles use it when a reference has no abbreviation of its own. `node scripts/nlm-journals.mjs` rebuilds it from NCBI E-utilities; `src/journals.rs` reads it and describes the format.
