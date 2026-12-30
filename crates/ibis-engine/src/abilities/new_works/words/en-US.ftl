new-works-title = Find New Related Works…
new-works-help = Choose a date and a label, and see what goes to OpenAlex before anything is sent.
new-works-send = Send DOIs and Find Works
new-works-send-help = Ask OpenAlex for works published since this date that cite your references.
# The person's own name for the draft, shown with the results.
new-works-label = Label (stays on this computer)
new-works-since = Published since (YYYY-MM-DD)
new-works-bad-since = Enter today or an earlier date, like 2026-01-31.
new-works-changed = The list of DOIs has changed. Nothing was sent. Review the list again.
new-works-ask = { $count ->
    [one] Find newer works that cite the same reference as “{ $label }”? OpenAlex gets the DOI below, its own number for that work and the dates to search, never the document, its name or your label.
   *[other] Find newer works that cite the same references as “{ $label }”? OpenAlex gets the { $count } DOIs below, its own numbers for those works and the dates to search, never the document, its name or your label.
}
new-works-running = Looking for new related works…
new-works-sends = OpenAlex gets the DOIs of up to 100 references, its own numbers for those works and the dates to search. The draft, its name and your label stay on this computer.
# Lines of `ibis new-works` and its report in the window. $label is the person's name for the draft, $since a date
# such as 2026-01-31, and $works titles separated by semicolons.
new-works-found = { $count ->
    [one] One work published since { $since } shares references with “{ $label }”.
   *[other] { $count } works published since { $since } share references with “{ $label }”.
}
new-works-none = OpenAlex listed no work published since { $since } that shares a reference with “{ $label }”.
new-works-nothing-compared = No reference of “{ $label }” could be compared. Ibis compares references that have a DOI OpenAlex knows.
new-works-shares = { $count ->
    [one] Shares one reference: { $works }
   *[other] Shares { $count } references: { $works }
}
new-works-shown = { $count ->
    [one] Only the work with the most shared references is listed.
   *[other] Only the { $count } works with the most shared references are listed.
}
new-works-incomplete = Some newer works may be missing: OpenAlex stopped answering or had more than Ibis reads.
new-works-not-checked = { $count ->
    [one] One DOI wasn’t compared.
   *[other] { $count } DOIs weren’t compared.
}
new-works-unknown = { $count ->
    [one] OpenAlex doesn’t know one DOI.
   *[other] OpenAlex doesn’t know { $count } DOIs.
}
new-works-unresolved = { $count ->
    [one] One citation isn’t in the library, so it wasn’t compared.
   *[other] { $count } citations aren’t in the library, so they weren’t compared.
}
