# A report on a grant, compared with the papers Crossref lists for the award number.
grant-report-title = Compare with a Grant…
grant-report-help = See which papers that name a grant are missing from this document.
grant-report-ask = Find papers that name a grant and are missing from this document? Crossref gets the award number, and the funder’s DOI if you add it, never the document or its name.
grant-report-grant = Award number
grant-report-bad-grant = Enter one award number as the funder writes it, such as AB-42.
grant-report-send = Send Number and Compare
grant-report-send-help = Ask Crossref for papers that name this award and look for each in the document.
grant-report-running = Looking for papers that name this grant…
# Said by the command line before it asks Crossref.
grant-report-sends = Crossref gets the award number, and the funder’s DOI if you added it. The report stays on this computer.
# Lines of `ibis grant-report` and its report in the window. $grant is the award number.
grant-report-none = Crossref lists no paper for award { $grant }. Check how the funder writes the number.
# Crossref sent papers, or has more, that Ibis couldn't match to the award.
grant-report-unsure = Ibis found no paper that shows award { $grant } exactly, but can’t say that there is none.
grant-report-compared = { $count ->
    [one] The one paper Ibis could match to award { $grant } is in this report.
   *[other] The { $count } papers Ibis could match to award { $grant } are in this report.
}
grant-report-all = { $count ->
    [one] The one paper Crossref lists for award { $grant } is in this report.
   *[other] All { $count } papers Crossref lists for award { $grant } are in this report.
}
# $listed is how many papers Crossref lists in all.
grant-report-missing = { $count ->
    [one] { $count } of { $listed } papers Crossref lists for award { $grant } is missing from this report.
   *[other] { $count } of { $listed } papers Crossref lists for award { $grant } are missing from this report.
}
grant-report-limits = Crossref knows only the awards that publishers sent it, so its list can lack papers. Different funders can use the same number.
grant-report-incomplete = Crossref lists more papers than Ibis read. Add the funder’s DOI after the number to narrow the list, as in AB-42 funder:10.13039/501100001659.
grant-report-unmatched = { $count ->
    [one] Crossref sent { $count } more paper that Ibis couldn’t match: its award number or funder is written differently, or its record is incomplete.
   *[other] Crossref sent { $count } more papers that Ibis couldn’t match: the award number or funder is written differently, or the record is incomplete.
}
grant-report-unread = Ibis couldn’t read all references of this report, so a paper it cites may be listed as missing.
grant-report-unresolved = { $count ->
    [one] { $count } citation in the report isn’t in your library, so its paper may be listed as missing.
   *[other] { $count } citations in the report aren’t in your library, so their papers may be listed as missing.
}
