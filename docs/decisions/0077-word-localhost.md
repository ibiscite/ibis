# 0077 Ibis serves the Word add-in on localhost

**Decided** 2026-12-04 by the maintainer.

Desktop Word on Mac and Windows loads the Ibis task pane over HTTPS from
`localhost:37477`. Ibis makes the certificate and private key on the device.
The person trusts the certificate in their own account during setup.

Ibis binds to IPv4 loopback. The pane can call only `fields`, `clues` and
`search`. Requests must name the loopback host, and calls must come from the
pane's exact HTTPS origin and carry bounded JSON. The server makes no outbound
connections and keeps no document text. Start it explicitly with
`ibis word serve`. The add-in continues to write Zotero fields under
[0073](0073-milestones-and-zotero-documents.md).
