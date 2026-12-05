# 0008 Offline by default

No telemetry. Core library and citation work is offline. Network features are
opt-in, say exactly what is sent and are listed in [PRIVACY.md](../../PRIVACY.md).
A new network use needs an entry here and the maintainer's yes. Requests to
Zotero on `127.0.0.1` are local reads, not network use: Zotero's local API and,
read-only, Better BibTeX's `user.groups` and `item.citationkey` on the same
port, with no proxy and no redirect.
Ibis may serve Better BibTeX-compatible Cite as You Write to editor plugins:
`127.0.0.1` only, on its own port, refusing any request with a browser
`Origin`, and off until switched on in Settings.

The editor endpoint uses port 23124, separate from Zotero's 23119. Its address carries a
random 128-bit token in its path, because `Origin` alone cannot keep a web page out:
an `<img src>` sends none. Requests with `Origin`, `Referer`, `Cookie`, any `Sec-`
header or a CORS preflight header are refused, as is any `Host` but `127.0.0.1` or
`localhost` on that port (DNS rebinding), anything but `GET`, and any body. Answers
carry no CORS header, are `text/plain` with `nosniff`, and repeat nothing a client
sent. One request waits at a time. Switching off forgets the token and refuses
connections already open, so switching on again makes a new address. If the port is
taken at launch, the endpoint switches itself off, so whoever holds the port cannot
learn the token from an editor. The token is kept in `settings.json` (and its `.bak`
until the next save), never in exported backups, logs or the picker. It exposes only
whether Ibis is ready and the citation the person chooses.

A weekly GitHub workflow reads only the rolling
`stable` release's public asset names, aggregate download counters and asset
`updated_at` timestamps, appending rows of UTC date, asset name, `download_count`
and `updated_at` to `counts.csv` on the orphan `stats` branch. The asset timestamp
identifies the upload for each counter; no version is inferred or `latest.json`
downloaded. Timestamp order cannot establish publication completeness, so it
does not gate snapshots. These support rough download/update estimates, not
counts of people or active installs; replacements reset counters and downloads
between snapshots can be lost. No telemetry, identifiers, app changes or server:
nothing leaves the app.

Update checks (maintainer, 2026-11-25): until 1.0, automatic update checks are
on by default. The welcome screen shows them as a switch, already on, and no
check runs before that screen has been seen; Settings › About switches them off
at any time. A check sends GitHub the IP address and app version, nothing from
the library. Downloads and installation keep their own agreement. Whether the
default stays on at 1.0 is decided then.

Update checks for native Mac Nightly (maintainer, 2026-11-30, decision 0071):
Sparkle checks its signed HTTPS appcast and downloads verified updates from
the rolling GitHub release automatically. The requests carry the IP address
and standard client headers, including app and Sparkle versions. The optional
Sparkle system profile is off. Library and citation data stay on this computer.

"References cited since opening" holds record identities in memory, cleared by
quitting or a reset. It leaves memory only through an explicit copy or saved file,
with no network use.

## Online actions, approved 2026-12-05

One **Online actions** setting, off by default, gates lookup, retraction and
correction checks, link checks, and Wayback archive requests in the engine.
The CLI, MCP and picker can only run these on request. DOI lookup uses DOI
content negotiation with supported Crossref and DataCite resolvers. PMID
lookup uses NCBI's citation exporter or its E-utilities summary endpoint. Checks send individual DOIs to Crossref
or individual URLs to their public hosts. Wayback sees the URL you check
and can publish a snapshot only when you request one.

A lookup result stays in memory until you explicitly append it to a chosen
BibTeX file or send its bibliographic fields to the local Zotero connector.
Ibis never writes Zotero's database. The HTTP client has no proxy, cookies,
referrer, personal identifiers, telemetry or implicit redirects. See
[Privacy](../../PRIVACY.md#network-and-diagnostics) for the data flows.
