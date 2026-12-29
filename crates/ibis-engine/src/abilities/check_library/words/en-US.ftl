check-library-title = { home-check-library }
check-library-help = Compare recently cited versions and check identifiers, names and free copies in this library.
check-library-identifiers = Checking DOIs and ISBNs…
check-library-names = Asking ORCID for fuller names…
check-library-free-copy = A free copy of “{ $title }”
check-library-twice-keys = “{ $title }” is in this library more than once: { $keys }
check-library-checked = { $changes ->
    [0] No changes to suggest
    [one] 1 change to review
   *[other] { $changes } changes to review
}, { $findings ->
    [0] { $part ->
        [0] nothing else found.
       *[other] nothing else found in what was checked.
    }
    [one] 1 other finding.
   *[other] { $findings } other findings.
}
check-library-never = Not checked yet
check-library-today = { $part ->
    [0] Checked today
   *[other] Partly checked today
}
check-library-days = { $part ->
    [0] { $count ->
        [one] Checked yesterday
       *[other] Checked { $count } days ago
    }
   *[other] { $count ->
        [one] Partly checked yesterday
       *[other] Partly checked { $count } days ago
    }
}
check-library-keyless-at = The entry at line { $line } has no citation key, so it is left out of your library.
