# External work summary, 2026-12-11

## Pull requests

| Change | Pull request | Local evidence |
| --- | --- | --- |
| Obsidian strings | [#3000](https://github.com/ibiscite/ibis/pull/3000) | 75 guard entries removed. 21 Rust checks and 40 headless plugin tests passed. |
| Word pane strings | [#3001](https://github.com/ibiscite/ibis/pull/3001) | 14 guard entries removed. 20 Rust checks and 37 model and session tests passed. |
| Windows picker strings | [#3007](https://github.com/ibiscite/ibis/pull/3007) | Eight guard entries removed. 19 Rust checks passed. Predator built WinUI and XAML with zero errors. |
| LibreOffice Writer runner strings | [#3012](https://github.com/ibiscite/ibis/pull/3012) | The remaining eight guard entries are removed. The Writer runner and simulated live macro passed with invented data. The Ubuntu add-on tests passed. The new wording awaits CI. |
| Native string guard | [#3021](https://github.com/ibiscite/ibis/pull/3021) | Swift metadata defaults are compared with English. Product names, protocol names and review fixture labels are recognized at their exact use sites. |
| Draft interface catalogs | [#3011](https://github.com/ibiscite/ibis/pull/3011) | 334 missing messages per language, with Fluent and generated bindings checked. |
| One language registry | [#3018](https://github.com/ibiscite/ibis/pull/3018) | 23 Rust checks and a temporary locale exercised the native resources, GTK, Word and Obsidian. The procedure is in `docs/later.md`. |
| Verification report | [#3008](https://github.com/ibiscite/ibis/pull/3008) | Twelve requested PRs, with exact Mac headless probes, Ubuntu CLI and GTK, and a Predator build. |
| Test suite health | [#3005](https://github.com/ibiscite/ibis/pull/3005) | Timings, isolation gaps and simplifications. |

Ubuntu passed all three parity and string tests with #3012 and #3021 combined and zero fixture entries. The guard also rejected a changed Swift default and a new handwritten Obsidian phrase. #3021 is merged. Its main branch still has the eight Writer entries until #3012 lands.

## Remaining work and risks

- The four interface catalogs are drafts. Review the terminology called out in #3011 and the roughly 300 entries per language that still follow older English. Ten additional Settings translations and one wording refresh for the recently merged Writer and backup changes are in the local `external/catalogue-completion` branch. Regenerate and check the native resources before pushing that update. The CLI and MCP retain English, as does the sample source compiled with pdfLaTeX.
- #3012 was updated for the live Writer add-on from #2991. The first Ubuntu catalogue run caught three uncontracted phrases, which were corrected and checked against the guard. The full generation and catalogue rerun are pending on the updated head. LibreOffice registration, descriptions in the installer, and real Word and Writer Undo still need device checks.
- The report separates confirmed bugs from source findings. Priorities are the surviving BOM issues in Obsidian discovery and the early native language reader, the test-profile link probe, and the Mac Peek page argument. Review duplicate Web sync rows and the slow collection-read case in the Zotero Web lane.
- The isolated GTK first-citation journey passed on Ubuntu. The full GTK suite hit a window-open deadline after the first journey and daemon restart passed. Windows was compiled over SSH, and interactive keyboard, screen reader and text-size checks remain. NixOS, real File Provider placeholders and a live 5,005-item Zotero Web sync remain unverified. The headless large BibTeX search and simulated cloud guard passed.
- The Mac used targeted Rust, plug-in and CLI checks and checked generated packaging inputs. The full `dev.sh verify` plan includes desktop smoke and signing tests outside this session’s isolation constraints.

## Isolation

The Mac clone is `~/Code/ibis-external`. The temporary Ubuntu and Predator clones and the portable Windows SDK were removed. Temporary test profiles, screenshots, scratch files and build outputs were scheduled for removal at handoff. The Mac clone retains the local catalogue draft and this summary. The original checkout and installed apps were left alone.
