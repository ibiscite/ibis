# 0009 Insertion

Every delivery ends visibly: pasted, or copied with a reason. Ibis captures the
target, writes every clipboard format, restores focus and sends the platform's
paste shortcut only while its one-use proof remains valid. A copy leaves the
citation on the clipboard. A paste leaves it there too. On the Mac it carries
`org.nspasteboard.TransientType`, so clipboard managers skip a citation the
person never copied; a paste that turns into a copy is rewritten without it.
macOS reports no moment when a paste has been read, so restoring the earlier
clipboard after a delay could paste the old contents into a slow app. Restoring
is therefore a Mac setting, off by default (Settings › General › Pasting): a
second after the paste keys, the earlier items come back with every type,
unless something was copied meanwhile or the paste became a copy. Where macOS
would ask before Ibis reads the clipboard, nothing is read and the citation
stays, as it does when the earlier clipboard cannot be read whole within a
short budget. A clipboard its source marked to keep no copy (a password, a
passing or a generated value, [nspasteboard.org](http://nspasteboard.org)) is
never read or restored: restored under a new change count, a password would
outlive the password manager that clears it. Neither is anything copied in
Ibis, citations included. Native proof, timing and permission rules are in
[0029](0029-native-calls.md).

Pasting is on by default; Settings › General › Pasting turns it off. Terminals,
remote desktops, VMs, elevated apps, secure input and uncertain targets only
copy. Recognized editors whose paste key means something else also only copy.
An app Ibis does not know pastes by default, like a known ordinary app, when
the target is proven and permission is granted. Copy Only per app stays
available in Settings and wins over the default. A format choice alone changes
no paste permission. App identity and storage are defined
in [0031](0031-what-ibis-remembers-per-app.md).

Saving a delivery choice revokes pending paste proofs. A delayed successful
clipboard write can still report Copied for the current citation, but cannot
hide the picker or forward a revoked proof. Repeated Enter joins the current
copy operation without writing or pasting twice. A changed citation, output or
picker opening owns its own result and feedback. Failed status reads cancel
queued Enter; the next attempt needs a fresh activation.

The footer names the intended action, app and format using native delivery
policy. Enter waits for the current search, preview and library revision.
Adding or removing a reference cancels queued Enter. A prepared citation stays
usable through an empty search. More retains the newest successful delivery
outcome in memory; failed or unfinished attempts cannot erase it. The native
receipt is nonactivating and belongs to one request and clipboard write, so a
late refusal cannot replace a newer message.

Selected text can become the search on macOS. The read is separate from paste
authorization, bounded, never stored or logged, and disabled with pasting.
**Ibis replaces only text the person saw in search.** Long, multiline or blank
selections are not shown and only copy. A changed selection also only copies.
If opening could not read it, final delivery requires no selection. Controls
that do not report selection are an explicit qualification limit: Ibis cannot
prove what text a paste there replaces. Windows currently does not read the
selection.

Unknown apps (maintainer, 2026-12-08): an app missing from the destination table pastes by default, like a known ordinary app. Terminals (Rex is listed), remote desktops, VMs, nonstandard-shortcut editors, elevated apps, secure fields and unproven targets still only copy. Copy Only per app still wins.
