<!-- Generated from parity-native.json by node scripts/gen.mjs --docs. -->

# Native cutover parity

Track remaining work for native parity. Kept outcomes link to their implementation. Public test builds use the [first-citation check](compatibility.md#first-citation-check). For the previous desktop release, see [0.3.13](https://github.com/ibiscite/ibis/releases/tag/v0.3.13).

## Coverage by workflow

Open includes outcomes that still need work or evidence. Follow the [native desktop review procedure](../GUIDE.md#review-native-workflows) to record a result.

| Workflow | Outcomes | Kept on all three | Open on macOS | Open on Windows | Open on Linux |
| --- | ---: | ---: | ---: | ---: | ---: |
| Install, update and open Ibis | 20 | 6 | 3 | 12 | 11 |
| Connect and find references | 22 | 6 | 3 | 12 | 11 |
| Build and deliver a citation | 32 | 12 | 2 | 17 | 14 |
| Adjust and maintain Ibis | 15 | 2 | 7 | 12 | 10 |
| Use Ibis with other tools | 10 | 6 | 3 | 4 | 4 |
| All workflows | 99 | 32 | 18 | 57 | 50 |

## Install, update and open Ibis

| Outcome | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Install Ibis from the platform’s downloadable desktop package. | [Kept](../native/macos/README.md) | Open | Open. GTK has a local Debian candidate. The native package has yet to ship. |
| Get verified updates in the background and install them when ready. | [Kept](../native/macos/Sources/IbisNative/App/NightlyUpdater.swift) | Open | Open |
| Check for updates on demand and see whether Ibis is current. | [Kept](../native/macos/Sources/IbisNative/Settings/SettingsView.swift) | Open | Open |
| Turn off automatic Nightly update checks. | Dropped. Decision 0071 makes Mac Nightly updates automatic. | Open | Open |
| Find the version, release notes, source, licences and problem-report link. | [Kept](../native/macos/Sources/IbisNative/Settings/SettingsDetails.swift) | Open. Settings shows the engine version. | [Kept](../native/linux/src/about.rs) |
| Copy the version and commit on one line from About when the build includes a commit. | [Kept](../native/macos/Sources/IbisNative/App/AboutVersion.swift) | Open | [Kept](../native/linux/src/about.rs) |
| Open the Share an Idea form in your browser. | Open | Open | Open |
| Open Ibis at login and keep the shortcut ready. | [Kept](../native/macos/Sources/IbisNative/Settings/LoginItem.swift) | [Kept](../native/windows/IbisPicker/WindowsLoginItem.cs) | [Kept](../native/linux/src/settings/login.rs) |
| Open Ibis from the application launcher. | [Kept](../native/macos/Sources/IbisNative/App/IbisApplication.swift) | [Kept](../native/windows/IbisPicker/App.xaml.cs) | [Kept](../native/linux/src/main.rs) |
| Open the picker or Settings, or quit from the menu bar or tray while the picker is hidden. | [Kept](../native/macos/Sources/IbisNative/App/StatusItemMenu.swift) | [Kept](../native/windows/IbisPicker/NotificationArea.cs) | [Kept](../native/linux/src/tray.rs) |
| Show or hide the Ibis icon in the macOS menu bar. | Open | Dropped. This setting applies to macOS. | Dropped. This setting applies to macOS. |
| Summon the picker over the active app with a system-wide shortcut. | [Kept](../native/macos/Sources/IbisNative/App/OpeningShortcut.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.Popup.cs) | [Kept](../native/linux/src/shortcut.rs) |
| See the current shortcut, change it, or recover from a conflict. | [Kept](../native/macos/Sources/IbisNative/App/OpeningShortcuts.swift) | Open | Open. Settings shows the Wayland portal’s assigned shortcut. The full change and fallback flow remains open. |
| Bind a launcher or script to toggle the picker, even if Ibis is closed. | [Kept](../crates/ibis-cli/src/toggle.rs) | Open | Open |
| Dismiss the picker and return to the app you were using. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerPanel.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.Popup.cs) | [Kept](../native/linux/src/main.rs) |
| Use the same picker instance when reopening the app. | [Kept](../native/macos/Sources/IbisNative/App/IbisApplication.swift) | [Kept](../native/windows/IbisPicker/App.xaml.cs) | [Kept](../native/linux/src/main.rs) |
| Keep the picker open while working in another window. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerPanel.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.Popup.cs) | Open |
| Move the picker and return it to its usual spot on a display. | [Kept](../native/macos/Sources/IbisNative/Picker/Placement.swift) | Open | Open |
| Choose whether the picker opens in the centre or a corner of the screen. | [Kept](../native/macos/Sources/IbisNative/Picker/Placement.swift) | Open | Open |
| Resize the picker and keep the size for next time. | Open | Open | Open |

## Connect and find references

| Outcome | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Try citing with sample references before connecting a library. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerPractice.swift) | Open | [Kept](../native/linux/src/main.rs) |
| Find an existing Zotero installation and use its library. | [Kept](../native/macos/Sources/IbisNative/App/IbisApplication.swift) | Open | [Kept](../native/linux/src/settings.rs) |
| Read the chosen Zotero library while Zotero is open or closed. | [Kept](../native/macos/Sources/IbisNative/App/IbisApplication.swift) | Open | [Kept](../native/linux/src/engine.rs) |
| Choose personal and group Zotero libraries, then narrow a search to some of them. | [Kept](../native/macos/Sources/IbisNative/Settings/SettingsDetails.swift) | Open | Open |
| Choose a Zotero profile and use a saved copy when live sharing is unavailable. | [Kept](../native/macos/Sources/IbisNative/Settings/SettingsDetails.swift) | Open | Open |
| Find nearby bibliography files and confirm which one to use. | Open | Open | Open |
| Choose a local BibTeX, BibLaTeX, CSL-JSON, RIS or CSV file and reopen it next time. | [Kept](../native/macos/Sources/IbisNative/App/IbisApplication.swift) | [Kept](../native/windows/IbisPicker/SettingsWindow.xaml.cs) | [Kept](../native/linux/src/settings.rs) |
| Drop a bibliography file onto the picker to connect a library. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.Setup.cs) | Open |
| Drop a bibliography file or selected text on the menu bar icon to open the library or search. | Open | Dropped. This menu bar action applies to macOS. | Dropped. This menu bar action applies to macOS. |
| Keep the previous library if choosing a replacement fails or is cancelled. | [Kept](../native/macos/Sources/IbisNative/App/LibrarySources.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.xaml.cs) | [Kept](../native/linux/src/settings.rs) |
| See when a library moved and choose its new location. | [Kept](../native/macos/Sources/IbisNative/Settings/SettingsLibrarySources.swift) | [Kept](../native/windows/IbisPicker/SettingsWindow.xaml.cs) | [Kept](../native/linux/src/settings.rs) |
| See library warnings and reload when the library changes. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerCommands.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.xaml.cs) | Open. Library notices are visible. An equivalent refresh flow still needs evidence. |
| Search by title, creator, year, key or identifier, including romanised Hangul author names. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.xaml.cs) | [Kept](../native/linux/src/main.rs) |
| Show recent citations and recently added references when search is empty. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerView.swift) | Open | Open |
| Read the headings of grouped search results without selecting them. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerView.swift) | [Kept](../native/windows/IbisPicker/PickerResults.cs) | [Kept](../native/linux/src/main.rs) |
| Clear recent citation history. | [Kept](../native/macos/Sources/IbisNative/Settings/SettingsDetails.swift) | [Kept](../native/windows/IbisPicker/SettingsDetails.cs) | [Kept](../native/linux/src/settings.rs) |
| Turn off recent citations so Ibis stops keeping citation history. | [Kept](../native/macos/Sources/IbisNative/Settings/SettingsView.swift) | Open | Open |
| Start a search from text selected in the writing app. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | Open | Open |
| Search for selected text using Services › Search with Ibis. | Open | Dropped. This system service applies to macOS. | Dropped. This system service applies to macOS. |
| Read a reference’s details without leaving search. | [Kept](../native/macos/Sources/IbisNative/Picker/PeekPanel.swift) | Open | Open |
| Open a reference at its Zotero entry, link or local attachment. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerCommands.swift) | Open | Open |
| Reveal the library or attachment in the file manager. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerCommands.swift) | Open | Open |

## Build and deliver a citation

| Outcome | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Preview the highlighted citation before copying or pasting. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.xaml.cs) | [Kept](../native/linux/src/main.rs) |
| Choose a key syntax or CSL style just for this citation. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerCommands.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.xaml.cs) | [Kept](../native/linux/src/format.rs) |
| Preview a highlighted format choice in the format menu. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerFormatMenu.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.Formats.cs) | [Kept](../native/linux/src/format.rs) |
| Choose a one-off Share references preset and copy the references. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerCommands.swift) | Open | [Kept](../native/linux/src/format.rs) |
| Copy a key citation for Pandoc, LaTeX, Typst or another supported syntax. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.xaml.cs) | [Kept](../native/linux/src/main.rs) |
| Copy a formatted citation or full reference entry with links and styling where supported. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.Commands.cs) | Open. Wayland Commands and palette delivered plain text, HTML and RTF for a bibliography entry with italics. Rich citation delivery and links still need evidence. |
| Copy Zotero markers for the RTF/ODF Scan add-on. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | Open | Open |
| Put several references in one citation, repeat a source and change its order. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | Open. Citation Details exposes the shared repeat action. The repeated-locator flow needs a WinUI run. | Open. GTK adds, removes and reorders references. The shared repeat action is in Citation Details and needs a native run. |
| Feel a trackpad tick when adding a reference to a citation. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | Dropped. The trackpad tick applies to macOS. | Dropped. The trackpad tick applies to macOS. |
| Add a page, chapter or timestamp, or type it at the end of your search. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | Open | [Kept](../native/linux/src/details.rs) |
| Use a narrative, author-only, year-only, full or bibliography-only form as the format allows. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerCommands.swift) | Open | [Kept](../native/linux/src/details.rs) |
| Add text before and after a reference, including a signal typed in search. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | Open | [Kept](../native/linux/src/details.rs) |
| Keep your own reference order in a formatted citation. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerCommands.swift) | Open | [Kept](../native/linux/src/details.rs) |
| See why a citation would lose information or cannot be copied in this format. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.xaml.cs) | [Kept](../native/linux/src/main.rs) |
| Resume an unfinished citation and undo draft edits. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.Citation.cs) | [Kept](../native/linux/src/main.rs) |
| Redo a citation draft edit. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.Commands.cs) | [Kept](../native/linux/src/main.rs) |
| Choose Change Last Citation to bring back and revise what you just delivered. | Open | Open | Open |
| Paste the citation directly into the writing field. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | [Kept](../native/windows/qualification/README.md) | [Kept](../native/linux/src/delivery.rs) |
| See before delivering whether Ibis will paste or copy, and why. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.xaml.cs) | [Kept](../native/linux/src/main.rs) |
| Choose whether Ibis may paste and grant permission when the desktop requires it. | [Kept](../native/macos/Sources/IbisNative/Setup/PermissionHelper.swift) | [Kept](../native/windows/IbisPicker/SettingsRows.cs) | [Kept](../native/linux/src/settings.rs) |
| Remember a different paste choice for the current writing app. | Open | Open | Open |
| See the suggested format for the current app, then remember or forget your choice there. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerCommands.swift) | Open | Open |
| Recognise supported browser sites and remember a format for each site. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerStore.swift) | Open | Open. Remembering a format for the browser remains open. |
| Set the usual citation and bibliography style for documents in Settings. | [Kept](../native/macos/Sources/IbisNative/Settings/SettingsDetails.swift) | Open | Open |
| Set the usual citation key format in Settings and use it after restarting. | [Kept](../crates/ibis-engine/src/settings/detail.rs) | [Kept](../crates/ibis-engine/src/settings/detail.rs) | [Kept](../crates/ibis-engine/src/settings/detail.rs) |
| Review and forget saved app and site formats from Settings. | [Kept](../native/macos/Sources/IbisNative/Settings/SettingsDetails.swift) | Open | Open |
| Keep a named writing project and its own citation format. | [Kept](../native/macos/Sources/IbisNative/Settings/SettingsProjects.swift) | Open | Open |
| Connect a project bibliography, check that a key is present and copy a missing entry. | [Kept](../native/macos/Sources/IbisNative/Settings/SettingsProjects.swift) | Open | Open |
| Open a document in Ibis and check its citations against the current library. | [Kept](../native/macos/Sources/IbisNative/Home/HomeStore.swift) | [Kept](../native/windows/IbisPicker/IbisWindow.cs) | [Kept](../native/linux/src/ibis_window.rs) |
| Check a connected BibTeX library and review the findings and proposed edits. | [Kept](../native/macos/Sources/IbisNative/Home/HomeStore.swift) | [Kept](../native/windows/IbisPicker/IbisWindow.cs) | Open |
| Review, edit, copy or export the references cited since opening as a styled bibliography. | [Kept](../native/macos/Sources/IbisNative/Home/HomeViews.swift) | Open. Cited lists references by app and document, copies individual citations in the originating app's format, previews the bibliography for All History or Since Opening, and exports each Cited group's references as BibTeX or CSL-JSON. Styled bibliography editing, copying and export remain open. | Open |
| Answer a Cite as You Write request from a configured editor with the citation you choose. | [Kept](../native/macos/Sources/IbisNative/App/EditorRequests.swift) | Open. The native picker uses the editor wait and delivery contract. A Windows run is pending. | Open. The native picker uses the editor wait and delivery contract. A GTK run is pending. |

## Adjust and maintain Ibis

| Outcome | macOS | Windows | Linux |
| --- | --- | --- | --- |
| Find a setting by typing its name and jump directly to it. | Open. Search finds the result. At both tested widths, Return from the search field did not open it, and opening it from the outline left the target control offscreen. | [Kept](../native/windows/qualification/check-settings-search.py) | [Kept](../native/linux/src/settings/search.rs) |
| Use the picker with keys, including moving to results and delivering without a mouse. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerCommands.swift) | [Kept](../native/windows/IbisPicker/PickerWindow.xaml.cs) | [Kept](../native/linux/src/main.rs) |
| Find picker actions and learn their keys inside Ibis. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerCommands.swift) | Open | Open. Redo is in the command palette and Settings shows its fixed shortcut. Full command coverage remains open. |
| Hear the focused reference and new picker notices with a screen reader. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerAnnouncement.swift) | Open | [Kept](../native/linux/src/main.rs) |
| Follow the system language and use Ibis in English, German or Arabic with right-to-left layout. | Open. English only for now; machine-drafted languages are coming (decision 0080). | Open | Open |
| Choose a different interface language in Settings. | Open | Open | Open |
| Follow the system’s appearance or choose light or dark. | [Kept](../native/macos/Sources/IbisNative/Settings/SettingsWindow.swift) | Open | Open |
| Choose compact spacing, a text size and which details each result row shows. | [Kept](../native/macos/Sources/IbisNative/Settings/SettingsWindow.swift) | Open | Open. Row details are kept; spacing and text size are open. |
| Make the picker text larger, smaller or the default size with a keyboard shortcut, and keep that size. | [Kept](../native/macos/Sources/IbisNative/Picker/PickerCommands.swift) | Open | Open |
| Choose the symbol shown in the search field. | [Kept](../native/macos/Sources/IbisNative/Settings/SettingsWindow.swift) | [Kept](../native/windows/IbisPicker/SettingsWindow.xaml.cs) | [Kept](../native/linux/src/settings.rs) |
| Use the Ibis accent or the system accent and preview appearance changes. | Open. Appearance has a live preview. The Ibis accent option is open. | Open | Open |
| Turn Small Surprises on or off to show or hide occasional messages and effects. | Open | Open | Open |
| Open the settings file for inspection and get help with a settings error. | [Kept](../native/macos/Sources/IbisNative/Settings/SettingsWindow.swift) | Open | [Kept](../native/linux/src/settings.rs) |
| Back up settings to a file and preview and confirm a restore. | Open | Open | Open |
| See which bundled command your terminal will run and make that command available on PATH. | Open | Open | Open |

## Use Ibis with other tools

| Outcome | macOS | Windows | Linux |
| --- | --- | --- | --- |
| See and connect, repair or disconnect supported assistants from Ibis Settings. | Open | Open | Open |
| Connect an assistant from the terminal and review a replacement before applying it. | [Kept](../crates/ibis-cli/src/agents.rs) | [Kept](../crates/ibis-cli/src/agents.rs) | [Kept](../crates/ibis-cli/src/agents.rs) |
| Use the desktop’s saved library choices in the command line and MCP. | [Kept](../crates/ibis-cli/src/app_libraries.rs) | Open | Open. The GTK Debian candidate uses the Linux Nightly profile. Check the final package and profile at cutover. |
| Search, inspect and cite from an explicitly named library in the terminal or an assistant. | [Kept](../crates/ibis-cli/src/mcp/tools.rs) | [Kept](../crates/ibis-cli/src/mcp/tools.rs) | [Kept](../crates/ibis-cli/src/mcp/tools.rs) |
| Let an assistant read and search PDF text only in the libraries you allow. | Open | Open | Open |
| Review and approve or reject an assistant’s proposed changes from Ibis Settings. | Open | Open | Open |
| Build a Pandoc or Quarto document using references from Ibis. | [Kept](../plugins/pandoc/README.md) | [Kept](../plugins/pandoc/README.md) | [Kept](../plugins/pandoc/README.md) |
| Find and insert a reference into an Obsidian note with the Ibis plugin. | [Kept](../plugins/obsidian/README.md) | [Kept](../plugins/obsidian/README.md) | [Kept](../plugins/obsidian/README.md) |
| Keep a folder of PDFs as a bibliography or read an EndNote export using the command line. | [Kept](../crates/ibis-cli/src/sources.rs) | [Kept](../crates/ibis-cli/src/sources.rs) | [Kept](../crates/ibis-cli/src/sources.rs) |
| Share a reading list, a bibliography and optional PDFs as one pack from the command line. | [Kept](../crates/ibis-cli/src/lib.rs) | [Kept](../crates/ibis-cli/src/lib.rs) | [Kept](../crates/ibis-cli/src/lib.rs) |
