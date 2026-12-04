# 0031 What Ibis remembers per app

Formats and projects live in `settings.json`, resolved by
[0042](0042-formats-apps-and-writings.md). `apps.json` holds at most 200 app
entries with operating system, normalized app ID, Copy Only flag and whether
the plugin note was shown. The oldest plugin-note entries can leave when
the store fills. Copy Only rules stay until the person removes them.

A format chosen while a browser shows a website in the destination table is
kept in `settings.json` for that table entry's site name alone (`overleaf.com`,
`docs.google.com`; a listed site holds its subdomains). Unlisted hosts have no
site identity and use the browser's per-app format; none of their host labels
are kept (maintainer, 2026-11-25). The native layer reads the front tab's address
only for browsers the destination table lists, with permissions Ibis already
has, and reduces it to that name before anything else sees it: no path, query,
title or full address is kept, logged or sent. Copy Only rules and projects stay keyed to the browser.

Once paste permission is on, eligible apps paste by default. Copy Only is
the sole per-app delivery rule (maintainer, 2026-12-04).

Atomic saves preserve durable choices on failure. Unreadable `apps.json` blocks
automatic paste: losing Copy only cannot grant permission. So does a missing
`apps.json` once the store has been saved, which the remaining
`apps.json.lock` shows (2026-11-28); a new profile starts empty. A durable recovery
flag remains until setting or clearing a Copy Only rule resolves that app.
A delayed save cannot authorize an earlier copy.

The engine owns recent citations in a bounded store: at most 20 apps, 30 opaque
reference identities per app and 256 KiB on disk. Unknown destinations and
sample references are excluded. Rows resolve against current source data;
queries, pages, forms and citation text are not restored. Failed saves retain
in-memory rows; failed Forget remains retryable. Turning Recent citations off
forgets immediately and records nothing. Only a fresh successful native copy
can add an identity. Portable backups exclude this history.

Recently added uses validated source-added dates, never publication years or
invented import times. BibTeX reads `date-added`, `creationdate`, `timestamp`,
then `dateadded`, using the first valid value. Offsets are converted to UTC;
values without offsets are read as UTC, so cross-source ordering can differ
from local time. These display dates do not change citation fingerprints.
