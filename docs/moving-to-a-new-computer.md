# Moving to a new computer

Ibis keeps your settings in a file you control. It has no sync service of its
own, but it can use a folder that one of yours syncs.

## Keep settings in a synced folder

Choose Settings › Advanced › Backup and sync › Backup folder › Set Up…, then Choose Folder…,
and pick a folder that iCloud Drive, Dropbox, OneDrive or a similar service
syncs. From a terminal, run `ibis settings set backup_folder ~/Dropbox/Ibis`.

Each time your settings change, Ibis writes `Ibis settings.json` there. When
another computer using the same folder finds newer settings from a different
computer, it lists every change on that page and waits: Apply uses them, with
Undo right after; Keep Mine leaves this computer as it is. Nothing applies on
its own, and Ibis never writes over a copy that waits for review. Stop forgets
the folder and leaves the file for your other computers.

## Move a backup by hand

1. On the old computer, choose Settings › Advanced › Export Settings ›
   Export… or run `ibis settings export "Ibis settings.json"`.
2. Move the backup and your library files to the new computer.
3. Choose Settings › Advanced › Import Settings › Import…, inspect the
   changes and confirm. Cancel changes nothing.
   From a terminal, preview with
   `ibis settings import "Ibis settings.json" --dry-run`, then omit
   `--dry-run` to restore. The same command reviews a synced folder's copy.

## What travels

A backup carries the library choice, default citation output/style, appearance,
pasting preference, recents preference and opening shortcuts. Home-relative
library paths expand under the new home directory. Missing libraries keep their
setting so they can load when available. The backup does not contain library
records or recent-citation history.

Paste approvals, formats per app, window positions, small-surprise state,
projects and their bibliographies, editor endpoint, update consent,
Zotero profile, the backup folder itself and which libraries AI apps may read
attachment text from stay on each computer. The replaced settings become
`settings.json.bak`.

Damaged, newer-format or online-only backups are refused without
changing settings. A live settings file is not a backup. Settings changes
after the restore preview require a fresh preview.

Storage locations and data removal are in [PRIVACY.md](../PRIVACY.md#local-storage-locations).
