# Privacy and data flows

Ibis reads your libraries without changing them, except a change you apply
yourself in the app. It has no account or crash-upload service.

## What Ibis reads and writes

**Search from Screen** reads only the area you draw or, on macOS, a screenshot
you explicitly choose to read with **Use Copied Screenshot**. Ibis hides its
windows before you draw so you can see the area that will be captured. It
recognizes text on your device and releases the image when reading finishes or
is cancelled. Neither the image nor the text is saved to disk or sent off the
device. Ibis uses Screen Recording only to capture the box you draw.

- **Libraries:** chosen files or selected Zotero personal/group libraries.
  Setup can inspect Zotero configuration and its local API greeting. When
  asked to look for libraries, it searches names and modification times of
  `.bib` files under Documents, Desktop and Downloads; it opens a file only
  after selection. When Zotero is closed, or runs without sharing its
  library with other apps, Ibis copies its database to a private temporary
  folder, reads the copy and removes it after the read. It reads Better
  BibTeX’s `read-only.json` group keys where they are. It never changes or
  locks Zotero’s files. A copy left by a crash goes at the next read an hour or
  more later.
- **Local Zotero picker:** Ibis keeps the last successful selection in
  `zotero-local.json` beside `settings.json` in the [settings folder](#local-storage-locations).
  It contains reference metadata, citation keys, collections, tags and library
  details, including the selected profile name. It excludes attachment files,
  extracted text, child notes and API credentials. Ibis can search this copy
  while it checks Zotero after startup. Reload checks immediately. To clear
  the copy, quit Ibis and delete the file. The next successful local Zotero
  read in the picker can recreate it.
- With Zotero in front, the picker can offer to cite the selected references.
  Ibis checks the selection through Better BibTeX or reads the titles of
  selected rows where the system allows it. This stays on your computer.
  You can also ask to see the highlights for a reference.
- **Attachment text:** `ibis attachments`, `ibis read` and `ibis find` read
  the text Zotero keeps for the files it indexed: from Zotero while it runs,
  or from the `.zotero-ft-cache` file in the attachment's storage folder while
  it is closed, with page counts from Zotero's database.
  A PDF Zotero has not fully indexed, and a PDF named in a `.bib` file's
  `file` field, is read from the file itself: `ibis` opens it, only if it is a
  regular file on this computer of at most 256 MiB, and hands the opened file
  to a short-lived copy of itself that has no other file, no environment and
  ten seconds to give the text and printed page labels. The desktop app never
  reads PDFs. These commands need no per-library MCP opt-in, so an AI app that can run
  commands can read attachment text this way. The MCP tools `attachments`, `read` and `find` are
  offered only for libraries where you allow AI apps to read attachment text;
  this is off by default, separate for each library, kept only on this
  computer and excluded from settings backups. Replies are bounded to five
  pages or 32 KiB of text, or ten passages. Attachment IDs contain no path.
  Read in the picker's Attachments menu shows you the text of one saved web page,
  EPUB, Word, OpenDocument or plain text file. Ibis reads the file on this
  computer, loads nothing it links to and saves no copy of the text. A long
  text stays in memory only while its view is open. This gives AI apps no new
  access.
- **Your highlights and comments:** an AI app gets what you marked and wrote
  in your PDFs in Zotero's reader, only after you turn on "Read
  your highlights and comments" for that app in Settings. It is off by
  default, separate from the permission to read files and needed as well as
  it, kept only on this computer and excluded from settings backups.
  Disconnecting the app turns it off. A mark that another program saved
  inside a PDF is part of that file, so an app allowed to read the file can
  see it. `ibis highlights` on the command line needs no such choice, so an
  AI app that can run commands can read them that way.
  Background PDF indexing keeps a private queue and extracted text for up to
  64 PDF revisions in the `pdf-text-index` folder of Ibis's configuration
  directory. On macOS, Vision recognizes scans on this computer, and on Windows,
  Windows OCR does. Ibis saves
  each recognized page so a scan can resume after a restart. The queue and
  text stay local, and Ibis opens the original PDFs read-only.
  On macOS and Windows, `page-image` draws one PDF page as a PNG on this computer and
  keeps up to 256 such images in the `pdf-page-images` folder of Ibis's cache
  directory.
  The PDF preview engine keeps up to 256 MiB of page tiles in a private
  `preview-tiles` cache, or in a private temporary folder if there is no cache
  location. It removes tiles when the last view and image reader release them.
  After a crash, the next preview session clears abandoned tiles in the cache.
  CLI and MCP attachment text tools use files inside the `.bib` library’s
  folder or Zotero’s storage folder by default. The device-only
  `attachment_text_outside_library` setting allows outside files when enabled.
- **AI additions:** connected apps can add references or append to an
  append-enabled project's bibliography. The Add references switch is on by
  default per app. With Online actions on, Ibis sends only the identifier to
  the catalogue. Every addition waits for your confirmation in Ibis,
  including a catalogue match. Ibis labels additions and keeps
  a private journal beside its settings, with bibliographic metadata, the app,
  the destination and an Undo receipt. BibTeX writes retain local backups.
  Zotero uses its authorized desktop API. The system password store keeps
  the remembered local Zotero API key outside settings exports.
- **AI edit requests** are off by default. You can let a connected app
  suggest a change to an existing title or year in one BibTeX library.
  The private journal stores the citation key, field, old and proposed
  values, app and destination. The app receives a request ID. Only you
  can apply the edit in Ibis, after reviewing both values. An AI app
  with terminal access can edit files its account can edit.
- **Search text:** local search can use notes, the words you marked and commented in
  Zotero's PDFs, and attachment text after ranking metadata. It prepares a bounded in-memory
  index in the background from Zotero and, when the PDF reader is available, from PDFs
  inside a file library’s folder. Search replies give the matching field.
  For file libraries, Ibis keeps up to 64 MiB of extracted PDF text in the private
  `pdf-words` folder in its cache on this computer. Removing a library clears that cache.
  Marked words and comments never go to disk. MCP search never uses them or your notes, and
  uses attachment matches only with the library’s attachment grant.
- **A folder of PDFs:** `ibis sources keep --file FOLDER` reads each new PDF
  in the folder in a separate process and appends what the PDF says about
  itself to `ibis-references.bib` in that folder, keeping the replaced file in
  Ibis's data folder as for a proposal. Nothing is sent anywhere; no PDF and no
  existing entry changes. Opening the folder afterwards only reads that file.
- **Project bibliographies:** chosen files are checked without changes.
  Settings retain their paths; the picker receives only file names.
- **Clipboard:** copying replaces its contents. Clipboard managers, cloud
  clipboard and other apps may retain them. Copy Entry preserves original
  BibTeX fields, including `file` and `note`; inspect it before sharing.
- **Spotlight on macOS** starts with every library off. Turn a library on in
  Settings › Libraries to give this Mac’s Spotlight the reference titles and
  opaque identifiers. Turning it off removes the titles from the index.
- **Shortcuts on macOS** starts with every library off too, with a switch of its
  own: turning on Spotlight doesn’t let shortcuts in. Turn a library on in
  Settings › Libraries to let shortcuts search its references, read their
  titles, authors and years, cite them and check citations against them. A
  shortcut never reads or syncs a library that is off. Turning it off means no
  shortcut can search, cite, check or list its references. Text a shortcut
  already received stays where it went.
  With several Zotero profiles, choose one in Ibis. Shortcuts use its local
  database and require a signed-in account with a reference in My Library.
  If Ibis cannot identify the account, the shortcut stops.
  A shortcut can’t use a bibliography file a document names unless that file is
  the chosen library and is on. With Online actions on, Look Up can still send
  the identifier the shortcut was given; nothing from a library that is off is
  sent. This doesn’t change what you do in Ibis itself.
- **macOS paste:** reads app/process and opaque Accessibility document/surface
  identities, plus secure-input state and elapsed time since keyboard/button
  input. Pasting does not read document titles, field values, key contents or click
  coordinates. For permitted apps missing required identities, Ibis can set
  `AXManualAccessibility=true` once per live app instance. This can increase
  that app's resource use and expose its accessibility tree to the OS; it
  does not grant Ibis Accessibility permission.
- **Selected text on macOS:** short selections in eligible apps can become
  the search. Ibis reads at opening and checks again before paste, under
  secure-input and permission guards. Text stays in memory and is not saved
  or logged. Turning pasting off disables this read. Opening the picker does
  not read the clipboard.
- **Website in front of a browser:** when the picker opens over a browser Ibis
  lists, it reads the front tab's address (macOS: through the Accessibility
  permission, only if already granted; Windows: UI Automation of the address
  field). A matching site name such as `overleaf.com` or `docs.google.com`
  lets Ibis remember a format for that site in `settings.json`. Unlisted hosts
  use the browser’s format. To suggest a reference from your open library,
  Ibis compares a public HTTPS address by its fingerprint or a recognized
  identifier such as a DOI. It can also show the physical PDF page from
  the link. Ibis discards the address immediately and
  neither sends nor logs it. Links with queries or private network addresses
  give no suggestion. Linux does not read the tab. On every system, **Find
  Reference from Clipboard** reads a link only when you ask.
- **File in front of a code editor:** when the picker opens over an editor for
  any kind of text that Ibis lists, such as Visual Studio Code, it reads that
  window's title (macOS: through the Accessibility permission, only if already
  granted; Linux: X11, Hyprland or the desktop's accessibility bus, not KDE on
  Wayland). It keeps only the kind of file the title names, LaTeX, Typst or
  Markdown, so the citation has a form that file can use. Ibis discards the
  title immediately and neither sends, saves nor logs it. It reads no other
  app's title for this. Hyprland sends the title along whenever Ibis asks which
  window is in front; Ibis passes over it unless that window is such an editor.
- **Windows paste:** checks foreground window/process, integrity and password
  field status through UI Automation. Uncertain or disallowed targets copy
  instead. Delivery safeguards are in [architecture](docs/architecture.md#desktop-app).
- **Linux paste:** automatic paste starts off. On Wayland, turning it on can
  open the desktop’s Remote Desktop prompt for keyboard permission. Ibis
  requests a persistent keyboard grant and stores the desktop’s restore token
  privately beside `settings.json`. **Turn On Pasting…** restores the grant in
  a new Ibis session. Turning pasting off discards Ibis’s token. Ibis uses
  opaque accessibility window identities on Wayland and X11 focus identities
  on X11 to check that the previous window has focus. These identities stay in
  memory. Ibis sends Ctrl+V once for each successful paste attempt. It requests
  no screen, pointer or remote clipboard access, and pasting reads no fields or
  window titles. If it cannot verify focus or use the desktop integration, the
  citation stays on the local clipboard.
- **Command line:** **Install Command Line Tool** in Settings links the
  bundled command into a folder you choose on the Mac and into `~/.local/bin`
  on Linux. On Windows it adds the app's folder to your user PATH. An `ibis`
  that is already there stays as it is.
- **AI apps:** Settings › AI Apps and `ibis agents` read the apps’
  settings on this computer to find the `ibis` server entry. When you change
  a connection, Ibis edits that entry or uses the app’s own MCP command.
  For each direct edit to an existing file, Ibis keeps a private numbered
  backup beside it. Empty writer locks in Ibis’s cache serialize edits by target. The pane
  displays the proposed new entry when replacing a connection and keeps its
  existing values private. The manual setup button copies only the new entry.
  The Copy MCP Setup shortcut prepares a read-only connection for the selected
  app without accessing its configuration file.
- **Settings:** `settings.json` holds library choices, formats, appearance,
  shortcuts, update consent, optional project names/paths and selections per
  app, and formats per app or website site name. Atomic saves use `.tmp`, `.bak` and a writer `.lock`. `apps.json` keeps
  remembered app IDs and paste choices. For an unlisted app it can keep the
  app’s display name and a fingerprint of its location so you can choose Paste in Settings. Forget
  removes that app's entry. An empty `apps.json.lock` serializes changes between Ibis
  processes and shows the choices were once saved: if `apps.json` is then
  missing, Ibis pastes into no app until it is chosen again. [Backups](docs/moving-to-a-new-computer.md) exclude device-local
  choices and do not grant paste permission.
- **Library identity:** `library-ids.key` contains a random private key that
  makes opaque IDs repeatable on one computer. Deleting it changes those IDs.
- **Citation history:** engine-owned `recents.json` keeps up to 20 recent groups
  of 30 item identities each, with the target app and available document
  identity and name. **Clear citation history** removes these groups.
  With history on, LibreOffice Writer’s Add Citation passes a file name and
  a digest of its local path to the picker through a private `.opening` file.
  Ibis removes it when read or if the launch fails. Unclaimed requests
  expire after 20 seconds. A later Writer request clears leftovers older
  than a minute.
- **Manuscript libraries:** With Citation history on, choosing **Use Library**
  keeps up to 32 pairs of path fingerprints in this computer’s settings.
  On a later shortcut, Ibis can check a local document URL reported by the
  focused Mac window, the captured Word window on Windows or the active
  AT-SPI window on GNOME Wayland. For a recognized path, Ibis reads the
  manuscript locally to check that it still names the same adjacent BibTeX
  file. You choose **Use Library** again before Ibis switches libraries.
  Clearing or turning off Citation history removes the pairs from active
  settings. The previous settings backup may retain fingerprints until the
  next backup. Ibis does not use that backup to suggest a library.
- **Search learning:** the same local file keeps up to 192 confirmed deliveries
  as item identities, opaque app and document scopes, and timestamps. The
  file as a whole is bounded to 256 KiB. **Learn from what I cite** controls
  the use and storage of this evidence. **Clear search history** erases it.
  Search queries and citation text stay out of this file.
- **Cited since opening:** identities and undo stay in memory. Copy/export
  writes a bibliography only when requested.
- **The citation being built:** while Citation history is on, the native
  picker keeps the references it has added, with their pages, prefixes,
  suffixes and forms, in `picker-draft.json`, so an engine that restarts picks
  up the citation where it was. One taken from a document's earlier citations
  also keeps the target app and opaque document identity, and comes back only
  there. Never the typed search or citation text. The
  file is removed when the citation is delivered or emptied, when the picker
  opens afresh, or when Citation history is turned off, and it is
  ignored after ten minutes. When the picker hides, its warm engine can
  resume the draft, search and highlighted row for ten minutes. The search
  and highlighted row stay in that connection’s memory.
- **Places in PDFs:** while Citation history is on, `pdf-places.json` keeps,
  for up to 200 PDFs you read in Ibis, an opaque fingerprint of the
  reference and attachment, the PDF page last read and the difference between
  printed and PDF page numbers learned from a page number you typed. Never a
  path, title, search or text. The file is removed when Citation history is
  turned off.
- **Changes Ibis made:** the `logbook` folder beside `settings.json` has one
  file for each change to a `.bib`, a manuscript, a Word, Writer or Google Docs
  document, or Zotero, written before the change starts. A stopped change can
  then be finished or taken back. It holds the document's place or name, the
  app that proposed the change, the keys or names of what changed, and
  fingerprints of the text before and after.
  The text itself, which can include citations and parts of your document, is
  kept only for the last 20 changes that Undo can take back. Ibis remembers up
  to 300 changes.
  A request from an AI app keeps its text while it waits for your answer.
  While Citation history is off, a change to references in a `.bib` never writes
  their text to this folder, and other finished changes keep none. A change in
  Word, Writer or Google Docs has its text there only until it has ended, so
  that a stopped one can be put right. What Undo of an added, edited or removed
  reference, or of a change in one of these apps, needs stays in memory alone:
  in Ibis's background process, and in the Ibis helper that made the change
  while that runs. Other people's accounts on this computer can't ask that
  process for it. Any program you run yourself could read these words, and also
  replace or remove them. They take at most 64 MB; then the oldest go. It is all gone when that
  process ends: at most about a minute after the last Ibis window, menu and
  connected app has closed, when Ibis updates or the computer restarts, or
  after a crash. For a command that ran without the background process it is
  gone when the command ends. Ibis then no longer offers that Undo.
  A record that Ibis can no longer read stays in the folder as it is, until you
  delete it. The folder never leaves this computer and is not part of a settings
  backup.
- **Copies of your `.bib`:** while Citation history is on, Ibis copies a `.bib`
  before it changes it, and keeps the last 20 copies of each file in the
  `library-backups` folder beside `settings.json`. You can delete that folder at
  any time. Turning Citation history off removes these copies, and Ibis makes no
  more while it is off. They never leave this computer.
- **A file just replaced on a Mac:** the text from before a change can wait beside
  the new file, under a name that starts with `.ibis-`, also while Citation
  history is off. Another program could still save into it at that moment, and
  that save must not be lost. Ibis deletes it as soon as macOS says that no
  program has it open: usually at once, later while a drive is slow to answer, also
  when Ibis has ended by then. Where a program still has it open, Ibis goes on at
  its next start.
- **References you linked to a PDF:** the same folder's `reader-links` file holds
  the reference you chose for a PDF, with fingerprints of the file and its place.
  It never holds the path.
- **Deliveries:** the same folder's `deliveries` file holds up to 64 random IDs,
  times and outcomes, with a fingerprint of a citation built from several steps.
  Each new delivery removes settled entries older than an hour. Ibis refuses a
  repeated ID while it is recorded.
- **References on their way to a project's `.bib`:** the `deliveries` file also
  holds the project's name, a fingerprint of the file's place, the citation key
  and the fields the entry will have. Each is removed once the file holds it or
  you dismiss it. A project that adds nothing keeps it only until its file is
  read and compared, and afterwards while a warning about it is open.
- **Start at login:** enabling it creates a macOS login item or Windows startup
  value. On Linux the Background portal manages the autostart entry and
  reports its decision. Disabling startup removes the launch entry.

Ibis does not save searches. OS caches, swap and crash dumps can
contain runtime data. A terminal or launcher may retain standard-error output;
Ibis writes no diagnostic log file. `IBIS_MAC_PASTE_DIAGNOSTICS=1` enables fixed
paste stages, numeric errors/timings and ownership booleans, without text,
paths or native object descriptions. OS reporting follows system settings.

**Copy Diagnostics** (Help menu in the Mac app; `ibis doctor --report` on the
command line) copies one plain-text report for you to paste into a bug report.
It is made on this computer and sent nowhere. It holds the Ibis build and
system versions, which engine answered, the settings, libraries, library-id
and source-adapter checks as codes (never an adapter's name), each library by
kind with its status, reference count, last read time, warning and error codes
and how Zotero was read, or the code for why it could not be read, the latest refusals by method and code, the last
connection error code, whether paste permission, secure input and the
shortcut are on, whether an update is staged, the updater's last failure as its
error domain, number and time, whether the paste permission survived the last
update with the builds before and after it and when it was checked, and the
app's last 20 deliveries as the destination's bundle id and version and how
each ended. It never holds titles,
keys, citations, document text, file names or paths: every field is a fixed
code, a number or a short identifier, and anything else is replaced by
`redacted`. The delivery list lives in memory and is gone when Ibis quits.

## Network and diagnostics

**Telemetry:** none, ever. Ibis never sends your libraries, search queries, selected references,
documents, clipboard contents or citation history to an Ibis service. Explicit
MCP responses go to the client that started the server, as listed below.

The command line and MCP share a local engine. On Unix a private domain
socket checks the peer's user ID. On Windows a local named pipe checks the
peer's user token. The engine holds loaded libraries and sessions in memory
and has no network listener, except the ones for editors, the Word pane and
Google Docs that you turn on, listed below. Temporary runtime files contain no reference
data. **Online actions** in Settings › Libraries is on by default, with
the lookup services (Crossref, PubMed and PubMed Central, arXiv, Open Library,
OpenAlex, Wikidata, ClinicalTrials.gov and the Federal Register), and
the Welcome window says so beside its switch. It stays on this computer and is
left out of exported settings backups. It permits the requests below only
when you run an action, such as adding a reference or checking a library, and
only to the services switched on under Settings › Libraries › Online services,
each with one line on what it receives. Software lookups (`pypi:`, `cran:`,
`npm:`, `github:` and Zenodo) need only Online actions, because you name the
package or record yourself. Adding a reference that has a DOI
also sends that DOI to Crossref to check for a retraction. Wayback, link
checks, Unpaywall and ORCID stay off until you switch each on. Turning Online
actions off stops these requests, and Ibis keeps that choice. Reading a
zotero.org library you chose and checking for app updates aren't lookups:
each has its own switch, described below.

Ibis starts with these settings. Welcome shows Open at Login, and Settings has
them all:

| On | Why |
|---|---|
| Online actions, with the basic lookups | Sends only the identifier, link or title you add or the words you look up, and a new reference's DOI for a retraction check |
| Citation history | Brings back what you cited lately; kept on this computer |
| Learn from what I cite | Puts the papers you cite often higher; nothing is sent |
| Open at Login | The shortcut works as soon as you sign in |

| Not needed for most people, off | Why |
|---|---|
| Unpaywall, link checks, Wayback, ORCID | Unpaywall needs your email, link checks contact every linked site, Wayback publishes the link, ORCID is rarely needed |
| DOI and tags on each result | Busier rows |
| Remember the last search | Opens with your last search instead of an empty box |
| Preview beside the list | A wider picker |

A library or manuscript check extracts the identifiers or links locally and
sends them individually, except when you look for new related works. If your system names an HTTPS proxy (the
`HTTPS_PROXY` environment, Windows Internet Options or macOS System
Settings), requests go through it, and it sees the host of each. Ibis checks
certificates against the system's own. Services see your IP address, the request URL, and a
generic Ibis User-Agent. The requests carry no cookies, referrer, file path,
document text, or library file, and no email address except to Unpaywall,
which needs one and is off until you enter it. An explicitly submitted title
or search phrase goes to OpenAlex unless you name a catalogue as described below.

What the checks found (DOIs, links, Crossref's updates with Retraction Watch's
withdrawal date, Unpaywall's answer,
Wayback snapshot links and dates, and when each was checked) is kept in
`online-status.json` beside the settings, so search can flag a retracted work
or a dead link and a source pack can list them without going online. Checks
older than 30 days (7 for links) are not shown, while a Wayback snapshot link
stays until a newer one replaces it; the file holds at most 20,000
DOIs and 20,000 links and is never in an exported backup. Delete it at any
time.

| Flow | Destination and consent |
| --- | --- |
| Running Zotero | `127.0.0.1:23119`, after choosing Zotero. Reads metadata and Better BibTeX keys; requests stay on this computer. |
| zotero.org library | Only while a zotero.org library is chosen in Settings › Libraries or named on the command line. Ibis then asks `api.zotero.org` on its own, without a press: when it opens the library, as for the picker, and at most every five minutes, or at once when you reload. Each request carries your API key and names the library, never a search or a document. Ibis keeps a copy of the library in the `zotero-web` folder of its cache, so it also works offline, and the key in the system password store. Online actions doesn't stop this. Choose another library to stop it; **Remove key** there deletes the key, and `ibis zotero-web forget` deletes a kept copy. After you confirm an addition, edit or Undo there, and with Online actions on, Ibis sends the reviewed fields to `api.zotero.org` and a PDF to the storage address zotero.org names. Turning Online actions off also stops a PDF on its way. |
| Editor endpoint | Off by default. While enabled and Ibis is running, the daemon listens on `127.0.0.1:23124` with a private address token and refuses browser requests. The requesting editor receives the citation you select. Protocol. |
| Word pane | Off until you turn it on in Settings › Editors. The pane sends searches and citation data only to Ibis on this computer, over HTTPS on `localhost` with a certificate Ibis makes there. Ibis does not store document text or send it elsewhere. Word itself loads the Office.js runtime from Microsoft. |
| Google Docs | Off until you turn it on in Settings › Editors. While it is on and Ibis is running, Ibis listens on `127.0.0.1:37478`. It answers only the sidebar of the document you allowed in Ibis's own notice, until you disconnect it. A program on this computer that can read Ibis's settings file could pass itself off as that sidebar and search your library in that time. The sidebar runs in your browser and sends Ibis the document's citations, which stay on this computer. The browser also remembers what the last eight documents cited. **Disconnect** in the sidebar clears that at once; after you disconnect in Ibis, it goes the next time the sidebar opens while Ibis runs. Your library is shown only in Ibis's own frame, which Google's page can't read. Updating citations from your library asks you in Ibis first. The citations you choose go into the document with their reference data, so Google and everyone with access to the document receive them. |
| Share as Link | When you choose a cloud folder for a pack, Ibis saves the pack there, PDFs included if you added them. The cloud service on your computer uploads it. Ibis itself sends nothing. |
| Native Mac app updates | Sparkle checks its signed GitHub feed and downloads verified updates automatically in the background while **Keep Ibis up to date** in Settings › General is on, as it is at first. Turned off, Ibis checks only when you choose Check for Updates… yourself. A downloaded update installs while Ibis is idle if that switch is on, when you choose Restart to Update or when you quit, never while a citation is in progress. Ibis keeps three records in its preferences on this computer: the last unexpected updater error from a feed check, download or install (its error domain, code and time); the last update's paste-permission check (the builds it came from and went to, whether permission was on before and after, and the time); and, from an update until Ibis next starts, a marker whose preference name includes the app's location, holding the previous build, whether paste permission was on and the time. GitHub receives the IP address and standard request headers with app and Sparkle versions. Ibis disables Sparkle’s optional system profile. |
| Other app updates | Until 1.0, automatic checks are on by default, shown as a switch in Settings › General › Updates. None runs by itself before you finish the welcome screen or use that switch. While the switch is on, Ibis also downloads a newer version and installs it while you aren't using Ibis. Turned off, it checks only when you choose Check for Updates… or Check Now, and downloads only when you choose Install and Relaunch. GitHub receives the IP address and app version. A download must match the size and hash its release lists. |
| Feedback | Opens GitHub in your browser with app version and OS; you decide whether to submit. |
| Find works by grant | With Crossref enabled, an explicit `grant:` search sends the award number and, if supplied, the funder DOI to Crossref. Ibis checks the returned awards on this computer. |
| Compare a report with a grant | Only when you press **Send Number and Compare** in a document’s report or run `ibis grant-report`, with Crossref on. Crossref receives the award number and, if you add it, the funder DOI. The document is read and compared on this computer, and the result isn’t kept. |
| Open Reference | When you choose Open Reference for an identifier, your browser opens the corresponding website. For a reported case, the browser searches CourtListener by volume, reporter and page only. This works independently of the online lookup switch and API token. |
| Look up an identifier | DOI to `doi.org` and its supported Crossref or DataCite resolver. PMID or PMCID to NCBI’s citation exporter or E-utilities. NCT number to ClinicalTrials.gov, ISRCTN as its registry DOI to Crossref, and Federal Register document number to federalregister.gov. Scanning a manuscript for trial numbers stays offline. arXiv ID to arXiv or DataCite. ISBN to Open Library or Crossref. Wikidata item number to Wikidata, and then the numbers of the people and journals that item names. OpenAlex ID to OpenAlex, which also gets a DOI that `doi.org` sends to a registry Ibis doesn’t support. Ibis extracts identifiers from publisher URLs and dropped PDFs on this computer. |
| Look up software | `pypi:`, `cran:`, `npm:`, `github:` and Zenodo lookups send only the package, repository, its owner or record name to pypi.org, crandb.r-pkg.org (CRAN), registry.npmjs.org, api.github.com and raw.githubusercontent.com, or zenodo.org. A local `CITATION.cff` file is read on this computer. |
| Shared bibliography | The `https` address you choose in Settings › Libraries or with `ibis shared-bib`, and any public `https` address it redirects to. With Online Actions on, Ibis requests it when you choose it and when you reload the library, never while you search or cite. The site receives your IP address and the address itself, never a search, key or email address. Ibis keeps a copy in the `shared-bib` folder of its cache and never writes to the site. The address is saved in Ibis’s settings, so exported and synced settings include it. |
| Look up a web page or media URL | Ibis fetches the pasted URL. YouTube, Vimeo, Spotify and Apple Podcasts media also send that URL to the provider’s oEmbed endpoint. Ibis skips redirects and resources linked by the page. |
| Read a pasted legal citation | Ibis parses the printed citation on this computer. |
| Look up a title or search phrase | OpenAlex receives the words Ibis shows before the lookup, at most six and a year, and returns metadata and any freely available PDF link. Ibis puts the works in order on your computer. |
| Show what a work cites, or what cites it | Only when you ask for it. OpenAlex receives the work’s DOI or OpenAlex ID, and then its own ID for that work. |
| Search a named catalogue | Each catalogue is off by default. The words after `dnb:` go to `services.dnb.de`, `bnf:` to `catalogue.bnf.fr` (or your chosen address on `bnf.fr` or a subdomain), lowercase `lab:` to the public HTTPS catalogue you set on this computer, `swisscovery:` to `swisscovery.slsp.ch` or lowercase `canada:` to `open.canada.ca`. Only the named service receives the search. Ibis removes local filters and sends the remaining search terms, up to 512 bytes. The OpenAlex six-word limit does not apply. Selecting a saved result does not repeat the search. Changing a catalogue address switches that service off. Configured addresses stay out of settings backups. The picker shows the destination before sending. Catalogue searches send no credentials and follow no redirects. With a proxy, a configured address must also resolve locally to public addresses or the search stops. |
| Verify citations | With online verification requested and Online Actions enabled, Ibis sends unmatched DOIs to the DOI lookup services above. If you also enable CourtListener and save your token for it, it sends only the volume, reporter and page of unmatched federal cases to CourtListener with that token. Party names stay local. Optional title search uses Crossref and OpenAlex. |
| Find new related works | Only when you press **Send DOIs and Find Works** in a document’s report, which lists the DOIs first, or run `ibis new-works`, with OpenAlex on. OpenAlex receives the DOIs of up to 100 references, up to 50 in one request, then up to 100 of its own IDs for those works and the date range. DOIs sent together show that one person cites these works. The document, its text, name and path and your label stay on this computer, and the result isn’t kept. |
| Check the cases a document cites | With CourtListener on and your token saved, checking a document sends the volume, reporter and page of each federal case it cites from your library, up to 50. Party names and the document stay on this computer. Where a computer has no password store, Ibis reads the token from the `COURTLISTENER_API_TOKEN` environment variable. |
| Upload a pack | Only after you confirm the list of files and the account. Zenodo receives the reading list, the reference files and any attached files as an unpublished draft. GitHub receives only the text files as a secret Gist, which anyone with its link can read. Your token goes only to its own service and is kept in this computer’s password store. |
| Retraction and correction checks | Each DOI goes to Crossref, when you ask and, while Crossref is switched on, once after adding a reference with a DOI. |
| Identifier checks | `ibis check-identifiers` checks DOIs and ISBNs on this computer first. With Crossref on, each DOI goes to `doi.org` to see that it resolves, and the title and year of a work without a DOI go to Crossref to find one. Suggestions are returned, never written. |
| Open access | With Unpaywall on and an email address entered, each DOI and that address go to `api.unpaywall.org`. |
| Find a copy at a library | Ibis suggests a library locally from Zotero’s OpenURL preferences or a domain you enter. The domain and decision stay on this computer. After confirmation Ibis offers a library link. WorldCat is also available. Only opening a link sends the DOI through your browser. Ibis never handles a library login. |
| Check a quotation against a free copy | After you confirm in Check Document or on the command line, Ibis sends the displayed DOI and email address to Unpaywall. It requests the PDF from the host Unpaywall names and may follow redirects. Each host receives the request URL and your IP address. The manuscript and quotation stay on this computer. Ibis checks the PDF in memory and discards it without adding it to your library or search index. |
| Author names | With ORCID on, each DOI goes to ORCID's public search (`pub.orcid.org`) to find the people who list it. Suggestions are returned, never written. |
| Link checks | Each public HTTP or HTTPS URL goes to its host. Ibis follows public redirects and reports the final URL, if reached. URL query parameters are part of the request. In the Ibis window, a document’s report first says how many DOIs, cases and web addresses Check Document sends, and **See What Is Sent** lists each one. Only those go; what you add later is named first too. |
| Wayback snapshots | The link goes to `archive.org` to check for a snapshot, also for each dead link a link check finds while Wayback is on. Only an explicit save request sends it to `web.archive.org` to create a public snapshot. |
| Create a Zotero collection from citations | On request, Ibis checks item keys in the chosen local or online Zotero library. Confirmation sends the manuscript filename without its extension as the collection name and updates membership for the reviewed items. The manuscript text stays on this computer. |
| Add a looked-up reference | After confirmation, Ibis appends the entry to the chosen BibTeX file or sends the reviewed fields and any dropped PDF to the authorized Zotero desktop API at `127.0.0.1:23119`. Imported reference text is read on this computer. Undo moves an unchanged Zotero item and its PDF to Trash. |
| AI clients | `ibis mcp` passes bibliographic fields and citations over stdio to its caller, and attachment text from libraries where you allow it, and your highlights and comments only if you also turn that on for the app. It also accepts add requests and returns their status to the client. While Look up online is on for the app, it can also have a document or `.bib` checked online, which sends the DOIs, web addresses and cases that file names to the services you enabled. That works for each library or project file you chose, and for every other file in the same folder and its subfolders. Ibis refuses any other file. That client may send what it receives to its own service. [MCP privacy boundary](docs/cli.md#ai-agents-mcp). |

## Local storage locations

| OS | Settings | Cache |
| --- | --- | --- |
| macOS | `~/Library/Application Support/com.ibiscite.ibis.native` | `~/Library/Caches/com.ibiscite.ibis` |
| Windows | `%APPDATA%\com.ibiscite.ibis.nightly` | `%LOCALAPPDATA%\com.ibiscite.ibis` |
| Linux | `$XDG_CONFIG_HOME/com.ibiscite.ibis.nightly`, default `~/.config/com.ibiscite.ibis.nightly` | `$XDG_CACHE_HOME/com.ibiscite.ibis`, default `~/.cache/com.ibiscite.ibis` |

Every channel of Ibis uses the same folders. A folder named `com.ibiscite.ibis`
beside the settings folder holds the library identity key and up to five crash
reports. A crash report has the version, the system, the time and the place in
Ibis's source, never a title or a path of yours, and is sent nowhere.

XDG overrides, folder redirection and runtime policy can change these paths.
macOS can also keep `com.ibiscite.ibis.native.plist` preferences and `com.ibiscite.ibis.native.savedState` state.
In the native Mac app's preferences, the updater keeps its last failure
(error domain, number and time) and, after an update, the builds before and
after with whether the paste permission was on before and after; Copy
Diagnostics reads both.
Updates/installers use temporary files; interrupted operations may leave
staging or previous-app copies. OS crash reports and logs have separate
retention. This is a code/default-path inventory, not a complete runtime
filesystem audit.

## Remove Ibis and its local data

Turn off start at login and quit through More › Quit. Closing only hides the
picker. Save a settings backup if wanted. **Remove Ibis** in Settings ›
General › More Options, or `ibis uninstall`, takes out what Ibis added to other apps.
Keys and tokens you saved stay in the system's password store. To take
them out too, before you remove Ibis run `ibis zotero-web forget --key`, and
`ibis accounts forget NAME` for each name `ibis accounts list` shows, or delete the entries that begin with
`com.ibiscite.ibis` in Keychain Access, Credential Manager or your desktop's
password app. Then uninstall the package or delete the app, and remove the folders above.

On Linux, remove `org.ibiscite.Ibis.desktop` from `$XDG_CONFIG_HOME/autostart` (default
`~/.config/autostart`) if present. Windows startup uses the `Ibis` value under
`HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`; a matching
`Explorer\StartupApproved\Run` approval value may remain. Remove only the
app's values.

Delete only confirmed Ibis staging files or app-specific crash reports.
System logs, backups, clipboard history and shared caches are governed by
their owners. These steps leave library files and Zotero data intact.

## The website

ibiscite.org is served by Cloudflare. Requests to the website include your IP
address and standard request information, which Cloudflare uses to serve and
protect the site. Its dashboard can show the project IP addresses as well as
aggregate visits, page views, countries and referring sites. The website uses
no analytics script, analytics cookies or cross-site tracking. Visit counts are
approximate and can include bots. GitHub provides release download totals;
those counts are not a count of individual people.
