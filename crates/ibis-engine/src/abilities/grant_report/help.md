`ibis grant-report report.docx --grant AB-42` lists the papers that name a grant
in Crossref and are missing from a report on it. Papers are matched by DOI, then
by title and first author, in the text and in its citations. Crossref gets the
award number, and the funder’s DOI if you add it; the report and its name stay on this computer. Crossref knows only
the awards publishers sent it, so its list can lack papers, and different
funders can use one number: add the funder’s DOI after it to tell them apart, as
in `"AB-42 funder:10.13039/501100001659"`. With `--json`, `complete` is false
when Crossref had more papers than Ibis read, `unmatched` counts papers whose
number or funder is written differently, and `references_read` is false when
Ibis couldn’t read all of the report’s references. In Word and OpenDocument
files, footnotes, endnotes and text boxes are read too, but not headers and
comments. In the window, choose **Compare
with a Grant…** after checking a document.
