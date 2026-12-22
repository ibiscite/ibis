# Opening Ibis for the first time

## Windows

Before the first start, [Microsoft Defender SmartScreen](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation) may say **Windows protected your PC** because Ibis is unsigned.
Select **More info** to check the file name. Choose **Run anyway** only if you downloaded Ibis-Windows-x64.exe from the [Ibis release page](https://github.com/ibiscite/ibis/releases).

## Mac

Ibis uses its own certificate when configured and an ad-hoc signature otherwise.
It does not yet have an Apple Developer ID or notarisation
([code signing](code-signing.md)). macOS can block the first opening of a downloaded copy.
This is expected, happens once per download, and does not mean the file is
damaged. The steps below use the wording of macOS 26 and later.

You need: the disk image from the [release page](https://github.com/ibiscite/ibis/releases)
(or the [website](https://ibiscite.org)), and an administrator password or
Touch ID.

## 1. Copy Ibis to Applications

Open **Ibis** on the disk image to install a fresh copy in your home Applications
folder. You can also drag **Ibis** to **Applications** in Finder. Open the installed
copy for in-place updates.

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
[the release guide](../GUIDE.md#release). Sparkle checks updates against a key
built into the app. A release without signing credentials is available as a
manual download and does not advance the Sparkle feed.

## Why not a script or a Homebrew cask?

Installing from a script moves the trust to the script, which is the same
effect Homebrew removed for casks. Homebrew's policy also disables casks that
fail Gatekeeper, so Ibis ships a Homebrew formula for the command line only
([where Ibis is published](../GUIDE.md#release)).

## If it still will not open

- You opened it from the disk image: copy it to Applications first.
- macOS reports the app is damaged: download it again, then compare checksums.
- The Open Anyway button never appears: open Ibis once more, then reopen
  Privacy & Security.
