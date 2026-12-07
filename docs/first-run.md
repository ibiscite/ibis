# Opening Ibis for the first time on a Mac

Ibis is signed with its own certificate, not Apple's Developer ID, and is not
notarised ([code signing](code-signing.md), maintainer choice: self-signed
until 1.0). macOS therefore blocks the first opening of a downloaded copy.
This is expected, happens once per download, and does not mean the file is
damaged. The steps below use the wording of macOS 26 and later.

You need: the disk image from the [release page](https://github.com/ibiscite/ibis/releases)
(or the [website](https://ibiscite.org)), and an administrator password or
Touch ID.

## 1. Copy Ibis to Applications

Open the disk image and drag **Ibis** to **Applications**. Open it from
Applications, not from the disk image. Updates replace the copy in place.

## 2. Try to open it, and let macOS say no

Double-click Ibis in Applications. macOS shows a dialog:

```text
+----------------------------------------------------------+
|  "Ibis" Not Opened                                       |
|                                                          |
|  Apple could not verify "Ibis" is free of malware that   |
|  may harm your Mac or compromise your privacy.           |
|                                                          |
|                      [ Done ]   [ Move to Trash ]        |
+----------------------------------------------------------+
```

Choose **Done**. Do not choose Move to Trash.

## 3. Choose Open Anyway

Open **System Settings › Privacy & Security** and scroll to **Security**. A
line names the blocked app, and a button sits beside it:

```text
Security
+----------------------------------------------------------+
|  "Ibis" was blocked to protect your Mac.  [ Open Anyway ] |
+----------------------------------------------------------+
```

The button stays for about an hour after the attempt. If it is gone, repeat
step 2.

## 4. Confirm

macOS asks for your password or Touch ID, then one more question:

```text
+----------------------------------------------------------+
|  Open "Ibis"?                                            |
|  Apple cannot check it for malicious software.           |
|                                                          |
|                           [ Cancel ]   [ Open ]          |
+----------------------------------------------------------+
```

Click **Open**. Ibis opens its welcome page; later launches are ordinary.

## Check the download first

If you want proof of where the file came from, compare its checksum and
verify its build attestation as described in
[RELEASING.md](../RELEASING.md#verifying-a-download). The Sparkle updates
inside Ibis Nightly are checked against a key built into the app, so updates after the
first opening need no further steps.

## Why not a script or a Homebrew cask?

Installing from a script moves the trust to the script, which is the same
effect Homebrew removed for casks. Homebrew's policy also disables casks that
fail Gatekeeper, so Ibis ships a Homebrew formula for the command line only
([where Ibis is published](releasing-places.md)).

## If it still will not open

- You opened it from the disk image: copy it to Applications first.
- macOS reports the app is damaged: download it again, then compare checksums.
- The Open Anyway button never appears: open Ibis once more, then reopen
  Privacy & Security.
