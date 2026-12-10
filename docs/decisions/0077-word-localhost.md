# 0077 Ibis serves the Word add-in on localhost

**Decided** 2026-12-04 by the maintainer.

Desktop Word on Mac and Windows loads the Ibis task pane over HTTPS from
`localhost:37477`. Ibis makes the certificate and private key on the device.
One setup step, from a Settings button or `ibis word setup`, makes them, has
the person's own account trust the certificate (the system asks them), and
adds the pane to Word. Removal undoes all three. Nobody needs a terminal.

Ibis binds to IPv4 loopback. The pane can call only `fields`, `clues`,
`search` and `styles`. Requests must name the loopback host, and calls must
come from the pane's exact HTTPS origin and carry bounded JSON. The server
makes no outbound connections and keeps no document text. The app runs it
for as long as the app runs, and it reads the app's libraries, Zotero
included, through the warm engine. The add-in continues to write Zotero
fields under [0073](0073-milestones-and-zotero-documents.md).

Updated 2026-12-05: setup trusts and installs, and the app runs the server.
