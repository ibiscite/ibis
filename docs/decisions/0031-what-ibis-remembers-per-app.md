# 0031 What Ibis remembers per app

Formats and projects live in `settings.json`, resolved by
[0042](0042-formats-apps-and-writings.md). `apps.json` holds at most 200 app
entries: operating system, normalized app ID, display name for an unlisted app,
delivery choice, identity binding and whether the plugin note was shown. A
clipboard write from a supported captured app can remember it for the App
delivery list. Remembering an app
keeps its existing rule and evicts only entries without an explicit delivery
choice. Forget removes that app’s entry. No document title, URL, text or
citation is saved there.

A format chosen while a browser shows a website in the destination table is
kept in `settings.json` for that table entry's site name alone (`overleaf.com`,
`docs.google.com`; a listed site holds its subdomains). Unlisted hosts have no
site identity and use the browser's per-app format; none of their host labels
are kept (maintainer, 2026-11-25). The native layer reads the front tab's address
only for browsers the destination table lists, with permissions Ibis already
has, and reduces it to that name before anything else sees it: no path, query,
title or full address is kept, logged or sent. Paste choices, identity bindings
and projects stay keyed to the browser.

Unlisted apps paste by default and Copy only wins (maintainer, 2026-12-08, decision 0009); the binding below only guards a remembered Paste choice.

Unlisted-app Paste approval binds the OS app ID, platform and exact OS-reported
app location with SHA-256. The remembered app can store that fingerprint so
Settings can offer Paste. Only that fingerprint persists or crosses IPC; the
raw path stays transient. No canonicalization, signing or executable-content
read is needed. Missing or changed binding requires approval again; Copy only
and format remain keyed by app ID. An update at the same location retains
approval; a replacement at that exact location is indistinguishable.

Atomic saves preserve durable choices on failure. Unreadable `apps.json` blocks
automatic paste: losing Copy only cannot grant permission. So does a missing
`apps.json` once the store has been saved, which the remaining
`apps.json.lock` shows (2026-11-28); a new profile starts empty. A durable recovery
flag remains until an explicit delivery choice resolves that app alone. A
format save cannot clear it, and a delayed save cannot authorize an earlier copy.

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
