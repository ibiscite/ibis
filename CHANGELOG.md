# Changelog

## [0.4.0](https://github.com/ibiscite/ibis/compare/v0.3.13...v0.4.0) (2026-12-02)


### ⚠ BREAKING CHANGES

* refusals and reasons are worded in the app's language ([#2055](https://github.com/ibiscite/ibis/issues/2055))

### Features

* check a manuscript's citations with ibis check and from AI apps ([#2090](https://github.com/ibiscite/ibis/issues/2090)) ([14ad2a5](https://github.com/ibiscite/ibis/commit/14ad2a50fc376220100d9baca804c7fb1ff6e8ed))
* check quotations, lock reference sets, fix Word bibliography paste ([#2080](https://github.com/ibiscite/ibis/issues/2080)) ([9edd90a](https://github.com/ibiscite/ibis/commit/9edd90a330f4562fdfe5fcf27bbf4828ca585043))
* **cli:** share a warm local engine across the CLI and MCP ([#2058](https://github.com/ibiscite/ibis/issues/2058)) ([0569003](https://github.com/ibiscite/ibis/commit/05690039763f18a8c91afc9180da0df4e7b2c578))
* **daemon:** make the warm engine optional and paste each Return once ([#2079](https://github.com/ibiscite/ibis/issues/2079)) ([b3a37c6](https://github.com/ibiscite/ibis/commit/b3a37c6b884d8d808e03c7fe62f7de9c3fd392f6))
* **engine:** bind native reader pages to exact PDF bytes ([#2245](https://github.com/ibiscite/ibis/issues/2245)) ([58562fe](https://github.com/ibiscite/ibis/commit/58562feb83f52ecd518b2de8d56248ea576aa1c9))
* **engine:** cite audio and video at a time ([#2131](https://github.com/ibiscite/ibis/issues/2131)) ([52e0ea2](https://github.com/ibiscite/ibis/commit/52e0ea20a6e550e73f3566386e4d674fc41602d6))
* **engine:** include Markdown reading lists in reference packs ([#2140](https://github.com/ibiscite/ibis/issues/2140)) ([0bb9f76](https://github.com/ibiscite/ibis/commit/0bb9f7658e60ba4c43abb619c54756108954ea46))
* **engine:** include RIS import files in reference packs ([#2146](https://github.com/ibiscite/ibis/issues/2146)) ([ac8066c](https://github.com/ibiscite/ibis/commit/ac8066cdf9b3dd432b1a9e061d4805bab778fa7d))
* **engine:** keep paste approvals in one shared file ([#2069](https://github.com/ibiscite/ibis/issues/2069)) ([5024db0](https://github.com/ibiscite/ibis/commit/5024db08ef906e94bc5480c2ed3e6c746927b389))
* **engine:** save cited references to a new file ([#2160](https://github.com/ibiscite/ibis/issues/2160)) ([ae9dc47](https://github.com/ibiscite/ibis/commit/ae9dc47aaae3b7997dedc5c6a888d349721f0a38))
* **linux:** change the saved library in GTK Settings ([#2269](https://github.com/ibiscite/ibis/issues/2269)) ([c9814a6](https://github.com/ibiscite/ibis/commit/c9814a6f50386ddad2ba8c1e7e937c3596231880))
* **linux:** choose a format for the current citation ([#2250](https://github.com/ibiscite/ibis/issues/2250)) ([53f71c1](https://github.com/ibiscite/ibis/commit/53f71c1b9cd0860ad14655deba89dee6cb352858))
* **linux:** find and copy citations in the native picker ([#2179](https://github.com/ibiscite/ibis/issues/2179)) ([a5c21ea](https://github.com/ibiscite/ibis/commit/a5c21eafed53508757fb229252809ece4222b1d7))
* **linux:** open the native picker with the Wayland shortcut ([#2202](https://github.com/ibiscite/ibis/issues/2202)) ([e61024f](https://github.com/ibiscite/ibis/commit/e61024f3183e8f4a1b4e008a08c9a8fdc2c833ff))
* **linux:** package the native GTK development picker ([#2193](https://github.com/ibiscite/ibis/issues/2193)) ([7ebb1ff](https://github.com/ibiscite/ibis/commit/7ebb1ffecfaea472967c1b579ee10c8ad53435dd))
* **linux:** put picker search in the header ([#2294](https://github.com/ibiscite/ibis/issues/2294)) ([a0f713f](https://github.com/ibiscite/ibis/commit/a0f713fa9d174619a16fc3eaf57e0b8f0e9595f0))
* **linux:** stage native Nightly with first-run library setup ([#2243](https://github.com/ibiscite/ibis/issues/2243)) ([14b9f4c](https://github.com/ibiscite/ibis/commit/14b9f4c90cf18181373d1a557c28fbc3682af98f))
* **macos:** a native app over the engine's picker session ([#2068](https://github.com/ibiscite/ibis/issues/2068)) ([e27f5f2](https://github.com/ibiscite/ibis/commit/e27f5f2950ad96372c0dc2ad0eb7d2cf7127d85a))
* **macos:** defer signed updates until the picker can restart ([#2225](https://github.com/ibiscite/ibis/issues/2225)) ([2b153be](https://github.com/ibiscite/ibis/commit/2b153be4c14b411ec87d715500d1ff9c4f44a9d5)), closes [#2135](https://github.com/ibiscite/ibis/issues/2135)
* **macos:** explain when the picker will copy ([#2156](https://github.com/ibiscite/ibis/issues/2156)) ([1d92211](https://github.com/ibiscite/ibis/commit/1d92211c9c0765a499157b0d191441b23b6a84da))
* **macos:** find and cite passages in the Library ([#2170](https://github.com/ibiscite/ibis/issues/2170)) ([a096391](https://github.com/ibiscite/ibis/commit/a09639171828d13576de5635824682e035427b17))
* **macos:** offer Open at Login after three citations ([#2292](https://github.com/ibiscite/ibis/issues/2292)) ([bef6b3f](https://github.com/ibiscite/ibis/commit/bef6b3f0b31042ccacc1e18bbd3419f3ab04872f))
* **macos:** open Ibis at login ([#2231](https://github.com/ibiscite/ibis/issues/2231)) ([f65b79e](https://github.com/ibiscite/ibis/commit/f65b79e5ee42df5594ac65d9f3b155ac0c180317))
* **macos:** opening Ibis shows the picker ([#2353](https://github.com/ibiscite/ibis/issues/2353)) ([007143a](https://github.com/ibiscite/ibis/commit/007143ac362f5a8ef076454ff7b503d9affae804))
* **macos:** organize Settings around common tasks ([#2316](https://github.com/ibiscite/ibis/issues/2316)) ([068e54d](https://github.com/ibiscite/ibis/commit/068e54d2911b49f163dfd0ae128d87d91ffb92ac))
* **macos:** prepare dormant Sparkle packages ([#2318](https://github.com/ibiscite/ibis/issues/2318)) ([a432721](https://github.com/ibiscite/ibis/commit/a4327210421ab0bbbf5a43fc640e78cc8ad50ee4))
* **macos:** publish signed native Nightly updates ([#2371](https://github.com/ibiscite/ibis/issues/2371)) ([9d055d9](https://github.com/ibiscite/ibis/commit/9d055d939f20b7d79c98dfa4bd4dd6f60d0ef528))
* **macos:** reach every picker action from the keyboard ([#2352](https://github.com/ibiscite/ibis/issues/2352)) ([0e4cc08](https://github.com/ibiscite/ibis/commit/0e4cc08e1524ced6856067c2222372e05228735f))
* **macos:** remember picker position per display ([#2337](https://github.com/ibiscite/ibis/issues/2337)) ([a6ef577](https://github.com/ibiscite/ibis/commit/a6ef5778d9a2d1631f4ff8fc55654ac539c16325))
* **macos:** resume the citation after clicking away ([#2129](https://github.com/ibiscite/ibis/issues/2129)) ([91becd0](https://github.com/ibiscite/ibis/commit/91becd096bf2ef67b1700d9dcfd8bb957c78d985))
* **macos:** ship the native app in Nightly ([#2130](https://github.com/ibiscite/ibis/issues/2130)) ([ecf75d2](https://github.com/ibiscite/ibis/commit/ecf75d230af0b16dc1a3201f371ccd5e907de4fd)), closes [#2127](https://github.com/ibiscite/ibis/issues/2127)
* **macos:** show the current library in the status menu ([#2274](https://github.com/ibiscite/ibis/issues/2274)) ([5cc0123](https://github.com/ibiscite/ibis/commit/5cc01233d7a57b3062aff4acb10812f8755009ec))
* **macos:** show the Nightly install step in Finder ([#2258](https://github.com/ibiscite/ibis/issues/2258)) ([d9ece4d](https://github.com/ibiscite/ibis/commit/d9ece4d20ac9ab52af682573219b355c901f83b4))
* make each engine layer usable on its own ([#2075](https://github.com/ibiscite/ibis/issues/2075)) ([e1d2f84](https://github.com/ibiscite/ibis/commit/e1d2f8461c91bb2608c3466c4b533e04d14cd0df))
* paste Word citations and bibliographies as Zotero does ([#2077](https://github.com/ibiscite/ibis/issues/2077)) ([9423fb8](https://github.com/ibiscite/ibis/commit/9423fb8ad77ff8ab69db40abecec52defe0737a9))
* **picker:** keep sample citation practice inside Ibis ([#2281](https://github.com/ibiscite/ibis/issues/2281)) ([e9341fa](https://github.com/ibiscite/ibis/commit/e9341fab9de002c306f43bb24873e44f838da990))
* **picker:** project journal and webpage row details ([#2298](https://github.com/ibiscite/ibis/issues/2298)) ([d62e127](https://github.com/ibiscite/ibis/commit/d62e1271405aee4644ff060c761c4153b73cda21))
* **picker:** rank notices in the engine ([#2305](https://github.com/ibiscite/ibis/issues/2305)) ([6ff25d2](https://github.com/ibiscite/ibis/commit/6ff25d2062bce3d6df5dc140197a21bb829f7b1a))
* **picker:** share the native picker screen from the engine ([#2400](https://github.com/ibiscite/ibis/issues/2400)) ([e99ca71](https://github.com/ibiscite/ibis/commit/e99ca716d5861edfa00aa4a9a7c6a09eeaae1d42))
* **plugins:** cite in Pandoc, Quarto and Obsidian through ibis ([#2070](https://github.com/ibiscite/ibis/issues/2070)) ([d4006ab](https://github.com/ibiscite/ibis/commit/d4006abb8fe59d211f9ba4619fbd2253a8ce128c))
* record native cutover parity ([#2411](https://github.com/ibiscite/ibis/issues/2411)) ([113d9d9](https://github.com/ibiscite/ibis/commit/113d9d9fc5f781c7f5c6e1d0835b7e3733fca225)), closes [#2389](https://github.com/ibiscite/ibis/issues/2389)
* **search:** find Hangul authors by romanised name ([#2171](https://github.com/ibiscite/ibis/issues/2171)) ([f2fa98d](https://github.com/ibiscite/ibis/commit/f2fa98de3e58645f6b7aac83ae89bd2f0fda4f4e))
* **settings:** generate native settings and render the shared rows ([#2385](https://github.com/ibiscite/ibis/issues/2385)) ([6724976](https://github.com/ibiscite/ibis/commit/6724976eb8caffcf4d6d41b71e25ddf03b737027))
* **sources:** keep Zotero search usable with sharing off ([#2132](https://github.com/ibiscite/ibis/issues/2132)) ([662240e](https://github.com/ibiscite/ibis/commit/662240eab7d54f83f8cee36f99b09206e50544e8))
* **windows:** add native Settings with offline readback ([#2252](https://github.com/ibiscite/ibis/issues/2252)) ([a9c1a28](https://github.com/ibiscite/ibis/commit/a9c1a28a7cfa9a3a76130d60269afd6b25548a4b))
* **windows:** add the first WinUI citation picker ([#2177](https://github.com/ibiscite/ibis/issues/2177)) ([187652e](https://github.com/ibiscite/ibis/commit/187652e47d8564462b40da8540404d0dc58ca705))
* **windows:** choose a citation format in the native picker ([#2240](https://github.com/ibiscite/ibis/issues/2240)) ([c0a5331](https://github.com/ibiscite/ibis/commit/c0a5331d27becef9bde6d131c3d474865a4ad9af))
* **windows:** choose a library in compact native Settings ([#2270](https://github.com/ibiscite/ibis/issues/2270)) ([01b5cb6](https://github.com/ibiscite/ibis/commit/01b5cb6fcdbc7ae98258de9a6c08cdc97a6df497))
* **windows:** copy checked citations from the native picker ([#2192](https://github.com/ibiscite/ibis/issues/2192)) ([0133a9e](https://github.com/ibiscite/ibis/commit/0133a9e17502728192b67002df793767f1d25f1c))
* **windows:** explain copy-only delivery in the picker ([#2300](https://github.com/ibiscite/ibis/issues/2300)) ([2fc8bd9](https://github.com/ibiscite/ibis/commit/2fc8bd933fbadbe7b66505697d607f959aa1d127))
* **windows:** open the native picker in a compact window ([#2212](https://github.com/ibiscite/ibis/issues/2212)) ([8631494](https://github.com/ibiscite/ibis/commit/863149404c1ec6a6f6f03f9bafcc9a392854b709))
* **windows:** open the picker as a borderless popup ([#2295](https://github.com/ibiscite/ibis/issues/2295)) ([3aec93f](https://github.com/ibiscite/ibis/commit/3aec93f12a04d960dad83acde8e16bac99a8e65a))
* **windows:** package the app for the Microsoft Store ([#2071](https://github.com/ibiscite/ibis/issues/2071)) ([3f54c8d](https://github.com/ibiscite/ibis/commit/3f54c8d291e2cf9d36d30caac6349944aff0eaca))
* **windows:** package the native development picker for x64 ([#2237](https://github.com/ibiscite/ibis/issues/2237)) ([6a92643](https://github.com/ibiscite/ibis/commit/6a926436a376f7fafbcba0285700d0964999efd3))
* **word:** prototype editable citations and a bibliography ([#2214](https://github.com/ibiscite/ibis/issues/2214)) ([8c8077a](https://github.com/ibiscite/ibis/commit/8c8077a42628402210e433c024fe7c8aaa18b7b3))


### Bug Fixes

* **ci:** keep local landing build caches lean ([#2224](https://github.com/ibiscite/ibis/issues/2224)) ([4a932a2](https://github.com/ibiscite/ibis/commit/4a932a2e3aba74794653da311c5a79ffdaf81e61))
* **ci:** keep pull requests on hosted runners ([#2195](https://github.com/ibiscite/ibis/issues/2195)) ([34dddeb](https://github.com/ibiscite/ibis/commit/34dddeb79c671afa9f4af5231d41b1dce402537e))
* **ci:** measure the installed native Mac at idle ([#2256](https://github.com/ibiscite/ibis/issues/2256)) ([f7cb86e](https://github.com/ibiscite/ibis/commit/f7cb86ee773ae7a3624f8b16626fff2ee197c62f))
* **ci:** qualify only the published Nightly installers ([#2134](https://github.com/ibiscite/ibis/issues/2134)) ([c1e8302](https://github.com/ibiscite/ibis/commit/c1e83029b7f6261463b47e10a638f80981d927db))
* **ci:** retry a stale pull request head after push ([#2157](https://github.com/ibiscite/ibis/issues/2157)) ([bdfb14f](https://github.com/ibiscite/ibis/commit/bdfb14f132581a2c78432e00c5858f78b3b16286))
* **ci:** run only the native checks affected by Swift changes ([#2383](https://github.com/ibiscite/ibis/issues/2383)) ([b6a909d](https://github.com/ibiscite/ibis/commit/b6a909d170598350eb7dedd6f114457286a82755)), closes [#2373](https://github.com/ibiscite/ibis/issues/2373)
* **ci:** run required workflow policy checks locally ([#2210](https://github.com/ibiscite/ibis/issues/2210)) ([0672e3e](https://github.com/ibiscite/ibis/commit/0672e3e1cb375f2fd89b15354cc04bd3f6a97033))
* **ci:** scope static website copy to web checks ([#2165](https://github.com/ibiscite/ibis/issues/2165)) ([a20b41c](https://github.com/ibiscite/ibis/commit/a20b41cce095ecef4ae39de0ef33542092150794))
* cite year ranges in every style, checked against Zotero's own output ([#2074](https://github.com/ibiscite/ibis/issues/2074)) ([45a5f20](https://github.com/ibiscite/ibis/commit/45a5f20a071b3e79ccbcfb0d009d964293852163))
* **cli:** exit when a stdio client closes the reply stream ([#2142](https://github.com/ibiscite/ibis/issues/2142)) ([5ad27b2](https://github.com/ibiscite/ibis/commit/5ad27b206d2a449bfc272cfc3f7866529b195015))
* **cli:** pin the Obsidian test reporter ([#2149](https://github.com/ibiscite/ibis/issues/2149)) ([9a9c2fc](https://github.com/ibiscite/ibis/commit/9a9c2fcc3ee08087b338ee19b926877b810cd5d9))
* **cli:** wait for the retiring daemon lease ([#2301](https://github.com/ibiscite/ibis/issues/2301)) ([8571640](https://github.com/ibiscite/ibis/commit/8571640d0cc6134f1b6cf7469333c8a6164a33f0))
* **daemon:** each installed Ibis keeps its own warm engine ([#2092](https://github.com/ibiscite/ibis/issues/2092)) ([48188a3](https://github.com/ibiscite/ibis/commit/48188a363c964b9b519d220810556383eeb6c551))
* **desktop:** build the Windows app again after the core split ([#2078](https://github.com/ibiscite/ibis/issues/2078)) ([a8db020](https://github.com/ibiscite/ibis/commit/a8db0207c92e70c9bd7ccfae6ebc7dd91d478af8))
* **desktop:** refresh visible row shortcuts and trim duplicate UI code ([#2328](https://github.com/ibiscite/ibis/issues/2328)) ([2301ab9](https://github.com/ibiscite/ibis/commit/2301ab9a839aea8670f48a7a840cfad9350119d0))
* **dev:** retire linked worktrees by branch ([#2356](https://github.com/ibiscite/ibis/issues/2356)) ([a8d1895](https://github.com/ibiscite/ibis/commit/a8d18952a666207e84098439c07d18eaef0ad1e9))
* **docs:** clarify Mac preview and Nightly setup ([#2334](https://github.com/ibiscite/ibis/issues/2334)) ([cab7397](https://github.com/ibiscite/ibis/commit/cab7397dbfc069de126dbfc5a93f81dacc82488a))
* **docs:** document native Mac Nightly storage ([#2246](https://github.com/ibiscite/ibis/issues/2246)) ([ef4b291](https://github.com/ibiscite/ibis/commit/ef4b291010f3febf6a6900d3e101da3b66116d53))
* **engine:** a library handed over offers only what its records serve ([#2082](https://github.com/ibiscite/ibis/issues/2082)) ([1e20d73](https://github.com/ibiscite/ibis/commit/1e20d73e11a13da3b9b1c935b97fced17c6f3294))
* **engine:** keep paste approvals safe when apps.json is lost or busy ([#2083](https://github.com/ibiscite/ibis/issues/2083)) ([e9eb031](https://github.com/ibiscite/ibis/commit/e9eb0318a5c40ec4dbb6451130b7728514fc3a99))
* **engine:** put the settings lock test signal on its own line ([#2162](https://github.com/ibiscite/ibis/issues/2162)) ([865bb94](https://github.com/ibiscite/ibis/commit/865bb94d1dffad1f6f6f69fa86dcea21aaef0b19)), closes [#2161](https://github.com/ibiscite/ibis/issues/2161)
* **engine:** reject zero-limit searches ([#2158](https://github.com/ibiscite/ibis/issues/2158)) ([545852e](https://github.com/ibiscite/ibis/commit/545852e93dc744d8d680b9a1ffbbad727cb16568))
* **formatting:** preserve angle brackets in LaTeX citation notes ([#2276](https://github.com/ibiscite/ibis/issues/2276)) ([6e44985](https://github.com/ibiscite/ibis/commit/6e449853bd679a57952339819e27af5c1ea3016b))
* **formatting:** render only the formats a reference pack uses ([#2166](https://github.com/ibiscite/ibis/issues/2166)) ([4238ca0](https://github.com/ibiscite/ibis/commit/4238ca0526a331b02f404cd1fe71adba150ae6ee))
* keep daemon replacement and grant writes available ([#2345](https://github.com/ibiscite/ibis/issues/2345)) ([f6bec14](https://github.com/ibiscite/ibis/commit/f6bec14a4391de7595cfcb80c8ced1436569d0d1))
* keep the hanging indent in a bibliography pasted into Word ([#2091](https://github.com/ibiscite/ibis/issues/2091)) ([8576f54](https://github.com/ibiscite/ibis/commit/8576f5416c1d6d01e9f04e78da5733e98744a238))
* **landing:** narrow the independent review guard ([#2405](https://github.com/ibiscite/ibis/issues/2405)) ([4f8e5c8](https://github.com/ibiscite/ibis/commit/4f8e5c82101da802bc35a46e636f0c554aa9d02a)), closes [#2362](https://github.com/ibiscite/ibis/issues/2362)
* **linux:** fit the GTK picker to short result lists ([#2267](https://github.com/ibiscite/ibis/issues/2267)) ([ed2d874](https://github.com/ibiscite/ibis/commit/ed2d8745bcfff1befc4a52499d8c212a4ed56f14))
* **linux:** reuse Nightly library and format settings in GTK ([#2251](https://github.com/ibiscite/ibis/issues/2251)) ([2a37b67](https://github.com/ibiscite/ibis/commit/2a37b67dec84d06d627bf1465dcd21718e6095c9))
* **linux:** show readable Wayland picker shortcuts ([#2254](https://github.com/ibiscite/ibis/issues/2254)) ([8b156d7](https://github.com/ibiscite/ibis/commit/8b156d71b7ae8db29a85804c11357d0c5939b5d4))
* **linux:** use engine picker notices and row dates ([#2322](https://github.com/ibiscite/ibis/issues/2322)) ([f5af99c](https://github.com/ibiscite/ibis/commit/f5af99cf6e2d51ce666098d6b11660df179eadde))
* **macos:** announce picker changes in VoiceOver ([#2349](https://github.com/ibiscite/ibis/issues/2349)) ([9022ce4](https://github.com/ibiscite/ibis/commit/9022ce40dceb02a5537c6219609c4eefec9f6e2b))
* **macos:** deliver the final Tauri Nightly update ([#2372](https://github.com/ibiscite/ibis/issues/2372)) ([3bb9071](https://github.com/ibiscite/ibis/commit/3bb90712dc1bde41397133f6d350bec41ef284e1))
* **macos:** enforce text contrast across the native gallery ([#2404](https://github.com/ibiscite/ibis/issues/2404)) ([b75b57c](https://github.com/ibiscite/ibis/commit/b75b57c7b9522fd4748d62176238ec9a6e5b52d3)), closes [#2388](https://github.com/ibiscite/ibis/issues/2388)
* **macos:** enlarge native Settings with Larger Text ([#2182](https://github.com/ibiscite/ibis/issues/2182)) ([21272c5](https://github.com/ibiscite/ibis/commit/21272c5d954cc0c9545ddb8feb4fcf7b0aba6307))
* **macos:** guide the Accessibility app chooser ([#2311](https://github.com/ibiscite/ibis/issues/2311)) ([da6accb](https://github.com/ibiscite/ibis/commit/da6accbf08827670703bbdddf8b2435b967da4da))
* **macos:** keep arrow-selected picker results fully visible ([#2297](https://github.com/ibiscite/ibis/issues/2297)) ([2a3f477](https://github.com/ibiscite/ibis/commit/2a3f4771ea357180aa52e6110d2c6d6d6d6d795c))
* **macos:** keep keyboard focus on the Library Settings action ([#2291](https://github.com/ibiscite/ibis/issues/2291)) ([ac3cef5](https://github.com/ibiscite/ibis/commit/ac3cef58cf0aef919e74fc42545a72232ad9cb5a))
* **macos:** keep Peek inside the visible display ([#2185](https://github.com/ibiscite/ibis/issues/2185)) ([7b0aae1](https://github.com/ibiscite/ibis/commit/7b0aae1447d537f3465a4567793f116d965c2646))
* **macos:** keep picker controls visible on short displays ([#2194](https://github.com/ibiscite/ibis/issues/2194)) ([381fdf9](https://github.com/ibiscite/ibis/commit/381fdf9e57f45e75a82b59525b3d69eacdc8599f))
* **macos:** keep picker titles steady on hover ([#2350](https://github.com/ibiscite/ibis/issues/2350)) ([f2ffb85](https://github.com/ibiscite/ibis/commit/f2ffb8557a0a7d9bcfc0bc43179b989961e16dce))
* **macos:** keep picker years in a trailing column ([#2287](https://github.com/ibiscite/ibis/issues/2287)) ([c5eb45b](https://github.com/ibiscite/ibis/commit/c5eb45b85eb79a74fbc462940234aee8844692ab))
* **macos:** keep the paste permission card beside System Settings ([#2205](https://github.com/ibiscite/ibis/issues/2205)) ([97a0b3e](https://github.com/ibiscite/ibis/commit/97a0b3ec945c94cbc83541dc378461f6823c4c3e))
* **macos:** keep unavailable PDFs visible in Library ([#2229](https://github.com/ibiscite/ibis/issues/2229)) ([9f43cf6](https://github.com/ibiscite/ibis/commit/9f43cf6ecc18573a21524f2534d2a12de40c4f10))
* **macos:** keep XCTest focus polling on the main actor ([#2408](https://github.com/ibiscite/ibis/issues/2408)) ([4ae2107](https://github.com/ibiscite/ibis/commit/4ae21074e0cb1c3c0ac8423f60a6722d7463a699))
* **macos:** make picker text readable on glass ([#2342](https://github.com/ibiscite/ibis/issues/2342)) ([a5da18b](https://github.com/ibiscite/ibis/commit/a5da18bac799defa595046dd178a208e90d9abec))
* **macos:** open Peek on the trailing side ([#2235](https://github.com/ibiscite/ibis/issues/2235)) ([1d06781](https://github.com/ibiscite/ibis/commit/1d067812fcabce611e89487385565dafe51acd5f))
* **macos:** prevent attachment reads from materializing files ([#2244](https://github.com/ibiscite/ibis/issues/2244)) ([ee80ac9](https://github.com/ibiscite/ibis/commit/ee80ac95c99379e918f2ffc93c679905d1dbdf76))
* **macos:** restore the original opening shortcut ([#2313](https://github.com/ibiscite/ibis/issues/2313)) ([288ed66](https://github.com/ibiscite/ibis/commit/288ed6610d7aed4d8ad09f3241304c36f961181c))
* **macos:** restore Zotero setup in native Nightly ([#2262](https://github.com/ibiscite/ibis/issues/2262)) ([300ab9d](https://github.com/ibiscite/ibis/commit/300ab9de0db4374ba810b084858ec2149441d6bd))
* **macos:** reveal the keyboard-selected picker row ([#2249](https://github.com/ibiscite/ibis/issues/2249)) ([ac1e0a1](https://github.com/ibiscite/ibis/commit/ac1e0a1646000cb4bc42c77aeb916a9a377753f8))
* **macos:** scale Peek with the picker ([#2289](https://github.com/ibiscite/ibis/issues/2289)) ([7e16aab](https://github.com/ibiscite/ibis/commit/7e16aabebbb612e04383220633f18c33eba7c486))
* **macos:** search for the selected text when opening the picker ([#2173](https://github.com/ibiscite/ibis/issues/2173)) ([cd5cbc3](https://github.com/ibiscite/ibis/commit/cd5cbc35d3e25776b4f1daa9dd76cabe38b22a3d))
* **macos:** toggle the running picker from the CLI ([#2172](https://github.com/ibiscite/ibis/issues/2172)) ([f7e4fdd](https://github.com/ibiscite/ibis/commit/f7e4fdd9df87930fd697e0b87bbcd6e1967e9044))
* **obsidian:** cite the selected reference ([#2168](https://github.com/ibiscite/ibis/issues/2168)) ([57b8806](https://github.com/ibiscite/ibis/commit/57b8806ddb5625e193eabc96ce85f85b7dab642c))
* **os:** accept valid native toggle receipts ([#2347](https://github.com/ibiscite/ibis/issues/2347)) ([a57ee5c](https://github.com/ibiscite/ibis/commit/a57ee5c3707bbc7f134ee9ad2a8696c247b42109))
* **os:** allocate a distinct receipt for each toggle ([#2309](https://github.com/ibiscite/ibis/issues/2309)) ([9ceffad](https://github.com/ibiscite/ibis/commit/9ceffad0d4e08517c830baf21f60e8a09d10c5e8))
* **picker:** evaluate delivery policy for the active platform ([#2329](https://github.com/ibiscite/ibis/issues/2329)) ([91195bc](https://github.com/ibiscite/ibis/commit/91195bcbefc0418daf61adf04469050475278981))
* **picker:** isolate preview drafts and resolve native destination OS ([#2336](https://github.com/ibiscite/ibis/issues/2336)) ([db2248b](https://github.com/ibiscite/ibis/commit/db2248bdc135f79f8bf5ce27db622b6a1aee781f))
* **picker:** preserve later edits when undoing removal ([#2321](https://github.com/ibiscite/ibis/issues/2321)) ([0e50e62](https://github.com/ibiscite/ibis/commit/0e50e62d555c64b849c5a17064c22f75503c5a48))
* **picker:** refuse citations after the source file changes ([#2239](https://github.com/ibiscite/ibis/issues/2239)) ([643087a](https://github.com/ibiscite/ibis/commit/643087ad7a0eb82de72361882e437f67005d393f))
* **plugins:** cite the right work in Pandoc, the right place in Obsidian ([#2081](https://github.com/ibiscite/ibis/issues/2081)) ([3479837](https://github.com/ibiscite/ibis/commit/3479837e1c62f10df41b6ab6ef83e70994691ee0))
* publish complete adapter test process IDs ([#2272](https://github.com/ibiscite/ibis/issues/2272)) ([ce901d4](https://github.com/ibiscite/ibis/commit/ce901d4c027cb5e2c2b848cb967a38472dd714bf))
* refusals and reasons are worded in the app's language ([#2055](https://github.com/ibiscite/ibis/issues/2055)) ([3572263](https://github.com/ibiscite/ibis/commit/3572263ebd72b495dcf1873590f76cc67998d3b8))
* **release:** a nightly's version is found however the linker packs it ([#2049](https://github.com/ibiscite/ibis/issues/2049)) ([463bc16](https://github.com/ibiscite/ibis/commit/463bc16cb3c9a56c63eabf5e3078c6dc0453c306))
* **settings:** draw every app's Settings from the engine declaration ([#2410](https://github.com/ibiscite/ibis/issues/2410)) ([32807d1](https://github.com/ibiscite/ibis/commit/32807d1f2b3e5eef6d4f365013a77166817a2e89))
* **settings:** keep changes out of reconnect retries ([#2403](https://github.com/ibiscite/ibis/issues/2403)) ([4b54d03](https://github.com/ibiscite/ibis/commit/4b54d0389e6ae554535e8f83f91a125bd2991dd7))
* **settings:** share the Search field symbol choices ([#2370](https://github.com/ibiscite/ibis/issues/2370)) ([d5c4370](https://github.com/ibiscite/ibis/commit/d5c4370e4d4238e2200d971ff22b900e62b0a7d9))
* **sources:** keep access dates for every RIS reference type ([#2128](https://github.com/ibiscite/ibis/issues/2128)) ([44dfa3c](https://github.com/ibiscite/ibis/commit/44dfa3cdef9dcbed53b01f785349cf11df41e41a)), closes [#2125](https://github.com/ibiscite/ibis/issues/2125)
* **sources:** keep access dates from RIS exports ([#2093](https://github.com/ibiscite/ibis/issues/2093)) ([610c2df](https://github.com/ibiscite/ibis/commit/610c2dfb09705e07067ed13678a9e8f2a6381190))
* **sources:** offer the saved Zotero profile with sharing off ([#2159](https://github.com/ibiscite/ibis/issues/2159)) ([5706795](https://github.com/ibiscite/ibis/commit/570679541bd377edb74c00e6710e966e3486ad00))
* **sources:** preserve a competing folder bibliography ([#2154](https://github.com/ibiscite/ibis/issues/2154)) ([2d50a2f](https://github.com/ibiscite/ibis/commit/2d50a2fe6715878a438eaee310e78502139624c7))
* **test:** make the Unix socket fixture private at creation ([#2187](https://github.com/ibiscite/ibis/issues/2187)) ([13b1288](https://github.com/ibiscite/ibis/commit/13b1288c6d0f762398ab1849ee7fab7e81da2fa7))
* **test:** restore the real-browser picker frame probe ([#2181](https://github.com/ibiscite/ibis/issues/2181)) ([31ef349](https://github.com/ibiscite/ibis/commit/31ef3498027b125e9954ba41f01ee89b960b05b1))
* **ui:** keep the Menu scroll test's rows where the browser puts them ([#2059](https://github.com/ibiscite/ibis/issues/2059)) ([c055491](https://github.com/ibiscite/ibis/commit/c0554914c77f7173d98eb4231530ce56f1e6100b))
* update to CSL styles v1.0.34 ([#2330](https://github.com/ibiscite/ibis/issues/2330)) ([3be2f1f](https://github.com/ibiscite/ibis/commit/3be2f1f7755bcd6f592166c7d3e47025b9c6c629))
* **website:** current features and one type scale ([#2051](https://github.com/ibiscite/ibis/issues/2051)) ([ad22efd](https://github.com/ibiscite/ibis/commit/ad22efd0762197a1d7facca0f3207aebac2e5586))
* **windows:** the Store copy keeps its command and starts at once ([#2085](https://github.com/ibiscite/ibis/issues/2085)) ([fa73210](https://github.com/ibiscite/ibis/commit/fa73210c7256cee6aaf65bda78d7d0627a7885ab))
* **windows:** the Store copy names its own ibis in every agent app ([#2089](https://github.com/ibiscite/ibis/issues/2089)) ([5e3ce8a](https://github.com/ibiscite/ibis/commit/5e3ce8ae2657ccdcadbb6325ea6c7d1fa57377b6))


### Performance

* **ci:** verify Preview packages as each target is ready ([#2264](https://github.com/ibiscite/ibis/issues/2264)) ([37b331c](https://github.com/ibiscite/ibis/commit/37b331cbb4883b5a0bd340b60eecaf82fe400796))
* **mcp:** index checked reference keys ([#2174](https://github.com/ibiscite/ibis/issues/2174)) ([b84fd06](https://github.com/ibiscite/ibis/commit/b84fd06e7f5b6c1576e118e2f06b6dc7dd9bc71b))
* **sources:** speed up debug library loading ([#2227](https://github.com/ibiscite/ibis/issues/2227)) ([b8632cf](https://github.com/ibiscite/ibis/commit/b8632cf4d6a67a75ecfc4a189c8944008575e94b))


### Documentation

* align native picker design across platforms ([#2211](https://github.com/ibiscite/ibis/issues/2211)) ([b0c631e](https://github.com/ibiscite/ibis/commit/b0c631ec1d70918e2fe8bc6ba782f17fb4b29c9c)), closes [#2014](https://github.com/ibiscite/ibis/issues/2014)
* clarify when the native picker needs --show ([#2386](https://github.com/ibiscite/ibis/issues/2386)) ([efdf6cb](https://github.com/ibiscite/ibis/commit/efdf6cb5a3a53c5027a1ddc1241e39e10a7baf20))
* **decisions:** form follows the job; one citation, one status ([#2054](https://github.com/ibiscite/ibis/issues/2054)) ([7ac7772](https://github.com/ibiscite/ibis/commit/7ac77721d99f5fb5c77b05770b2b06503a36a196))
* **decisions:** one warm engine, thin native shells ([#2057](https://github.com/ibiscite/ibis/issues/2057)) ([bc53bdb](https://github.com/ibiscite/ibis/commit/bc53bdbe7016d068a921979d16e0e56523386039))
* **decisions:** record the working order and update checks ([#2387](https://github.com/ibiscite/ibis/issues/2387)) ([7193f7f](https://github.com/ibiscite/ibis/commit/7193f7f74fee45884de174c23c3b9e5713bdb210))
* **decisions:** the Mac app goes native now ([#2062](https://github.com/ibiscite/ibis/issues/2062)) ([268d89f](https://github.com/ibiscite/ibis/commit/268d89f43b174f2d99e2d24cd511d7c0b783642d))
* define the local reference companion and public stable release ([#2151](https://github.com/ibiscite/ibis/issues/2151)) ([6ed86b4](https://github.com/ibiscite/ibis/commit/6ed86b4ac37dcf9878c3b2d011bf8b6b4ed1d6fc))
* describe picker VoiceOver announcements ([#2354](https://github.com/ibiscite/ibis/issues/2354)) ([ec6d242](https://github.com/ibiscite/ibis/commit/ec6d242c4f56d2882492dd573634e2ed3dd2a8e7))
* **design:** a user research plan ([#2056](https://github.com/ibiscite/ibis/issues/2056)) ([998d517](https://github.com/ibiscite/ibis/commit/998d51713ce715c53f638dff2f9c4bc8de48f6c5))
* **design:** add the macOS design guide ([#2061](https://github.com/ibiscite/ibis/issues/2061)) ([202bac2](https://github.com/ibiscite/ibis/commit/202bac27a28a3daa51dde66ffb9ff7ec86dba01f))
* leave the duplicate row's library choice open ([#2426](https://github.com/ibiscite/ibis/issues/2426)) ([02c4d2e](https://github.com/ibiscite/ibis/commit/02c4d2e4fe8448506f996c16b4d6b5be96a9fd6a))
* move agent working rules into the repo, with four skills ([#2073](https://github.com/ibiscite/ibis/issues/2073)) ([f34fb03](https://github.com/ibiscite/ibis/commit/f34fb03680b5405274a8093a56ff63f7f3e8dd3f))
* one way for parallel agents to pick, claim and share files ([#2126](https://github.com/ibiscite/ibis/issues/2126)) ([43cd876](https://github.com/ibiscite/ibis/commit/43cd876e95ebb0346a76a94b3cc36a46779e1724))
* one way to work everywhere, with a generated In flight list ([#2084](https://github.com/ibiscite/ibis/issues/2084)) ([972627e](https://github.com/ibiscite/ibis/commit/972627ec62171fdd0f88d30d803797fe3dcde585))
* order the work into milestones M0 to M5 ([#2420](https://github.com/ibiscite/ibis/issues/2420)) ([be75559](https://github.com/ibiscite/ibis/commit/be7555931c2afed3ea1dca058d9b7f1553750c4f))
* record native consolidation decisions ([#2357](https://github.com/ibiscite/ibis/issues/2357)) ([de4d5ee](https://github.com/ibiscite/ibis/commit/de4d5ee6d1cb18b77db82f6068e5a76c6112d18a))
* record native cutover and Google Docs trial ([#2325](https://github.com/ibiscite/ibis/issues/2325)) ([6b9e644](https://github.com/ibiscite/ibis/commit/6b9e64486a08e033eb8a942d852ff31c3ed9a31e)), closes [#2014](https://github.com/ibiscite/ibis/issues/2014)
* record native design direction ([#2355](https://github.com/ibiscite/ibis/issues/2355)) ([00fe143](https://github.com/ibiscite/ibis/commit/00fe143684ba2efed827fb255a84dcaf7c554348))
* record native onboarding, delivery and parity decisions ([#2137](https://github.com/ibiscite/ibis/issues/2137)) ([b61f80f](https://github.com/ibiscite/ibis/commit/b61f80fa64be318a054fabc62fcc33f60b2a1eec))
* record standards first, reliability first and adaptive picker rows ([#2418](https://github.com/ibiscite/ibis/issues/2418)) ([dadbc3a](https://github.com/ibiscite/ibis/commit/dadbc3a6cb4d60720fc1bdc780df5a76bf0ae397))
* record the notice, row action, Settings and Linux order choices ([#2304](https://github.com/ibiscite/ibis/issues/2304)) ([6f7b174](https://github.com/ibiscite/ibis/commit/6f7b1741632d4151a799b77a7288b8f8e3d75736))
* record the row, first-run, update and Linux choices ([#2286](https://github.com/ibiscite/ibis/issues/2286)) ([adcf19e](https://github.com/ibiscite/ibis/commit/adcf19efefb75e8e586e84ca17df816bbc83345b))
* record the Tauri app's Linux baseline against the release budgets ([#2072](https://github.com/ibiscite/ibis/issues/2072)) ([5239423](https://github.com/ibiscite/ibis/commit/5239423aac890680596fe5a3ca0048aa51263ad6))
* record the Windows and Linux design choices ([#2282](https://github.com/ibiscite/ibis/issues/2282)) ([5253001](https://github.com/ibiscite/ibis/commit/525300101e974897bb8ab115ca8e48d94c72b9b4))
* require editable Word citations from Zotero and BibTeX ([#2215](https://github.com/ibiscite/ibis/issues/2215)) ([95a5352](https://github.com/ibiscite/ibis/commit/95a53524644e0f7e1d8328d16e0c31f56e31f919)), closes [#2213](https://github.com/ibiscite/ibis/issues/2213)
* reviewers post their own verdict, and agents may request auto-merge ([#2087](https://github.com/ibiscite/ibis/issues/2087)) ([4aa3b46](https://github.com/ibiscite/ibis/commit/4aa3b469d28383df8eb6d08e94eb9563882fba73))
* say which CI jobs a pull request runs ([#2067](https://github.com/ibiscite/ibis/issues/2067)) ([7aef127](https://github.com/ibiscite/ibis/commit/7aef127bf2268e6e1b9d31ff95aa625a672eb623))
* ship everything in Nightly until the native Mac release ([#2095](https://github.com/ibiscite/ibis/issues/2095)) ([5d1a136](https://github.com/ibiscite/ibis/commit/5d1a136b0d4d03acfd07cfd0a66f9d60c4448b16))
* **sources:** say unreadable RIS access dates are flagged too ([#2094](https://github.com/ibiscite/ibis/issues/2094)) ([ae81545](https://github.com/ibiscite/ibis/commit/ae81545e22004a5b9445d599feb235c88372e978))
* typed citations on request, one nightly, 1.0 for both writers ([#2064](https://github.com/ibiscite/ibis/issues/2064)) ([d03da33](https://github.com/ibiscite/ibis/commit/d03da33fdce176266416770931d9ef47961449a2))

## [0.3.13](https://github.com/ibiscite/ibis/compare/v0.3.12...v0.3.13) (2026-11-26)


### Features

* **core:** one staleness primitive for Rust and the interface ([#2019](https://github.com/ibiscite/ibis/issues/2019)) ([4ff82d1](https://github.com/ibiscite/ibis/commit/4ff82d19d46658ac2f4c4b0617e16c2b8369ef1e))
* **destination:** remember the format per website in a browser ([#2028](https://github.com/ibiscite/ibis/issues/2028)) ([d6e1034](https://github.com/ibiscite/ibis/commit/d6e1034c6da0ac89ab9be0a56bcf404debc9648c))
* **engine:** check and export what a manuscript cites, read in a child ([#2041](https://github.com/ibiscite/ibis/issues/2041)) ([2b42173](https://github.com/ibiscite/ibis/commit/2b4217301014d9eea184214cac5f99ade3229e9b))
* **engine:** format a Word or ODT copy through the document child ([#2044](https://github.com/ibiscite/ibis/issues/2044)) ([544568e](https://github.com/ibiscite/ibis/commit/544568e75efde07d89de7bd5973741a4da012bea))
* **engine:** methods declare their needs, network use and ⌘K selections ([#2043](https://github.com/ibiscite/ibis/issues/2043)) ([a1cb8a5](https://github.com/ibiscite/ibis/commit/a1cb8a5c018d9e9a1226785e911c927ba7ae448d))
* **engine:** type the results of schema and call ([#2032](https://github.com/ibiscite/ibis/issues/2032)) ([48f91d4](https://github.com/ibiscite/ibis/commit/48f91d49a68e183d7cb73b4bff12dce2a596d1b7))
* **i18n:** the interface in German and Arabic ([#2017](https://github.com/ibiscite/ibis/issues/2017)) ([346937b](https://github.com/ibiscite/ibis/commit/346937bb02de8faa91b89e4db3732d084f7e64fb))
* **picker:** key formats first, Projects, practice paste, one ⌘K list ([#1982](https://github.com/ibiscite/ibis/issues/1982)) ([799a500](https://github.com/ibiscite/ibis/commit/799a500e586ee784486170fdba30e0ba3a691ac8))
* **picker:** one delivery bar and dense rows ([#2018](https://github.com/ibiscite/ibis/issues/2018)) ([5aaf502](https://github.com/ibiscite/ibis/commit/5aaf502da88eeb46fa1515dba0dcd2479a18ac5a))
* **release:** every package ships its dependencies' licence notices ([#2027](https://github.com/ibiscite/ibis/issues/2027)) ([4d245d4](https://github.com/ibiscite/ibis/commit/4d245d4ad4bcaf967272a823cf07890894c75c20))
* **release:** SBOMs and SBOM attestations for every package ([#2037](https://github.com/ibiscite/ibis/issues/2037)) ([af74833](https://github.com/ibiscite/ibis/commit/af74833420d5a211703be8e3481300d8b99582d0))
* **release:** verify every package on its platform before publishing ([#2034](https://github.com/ibiscite/ibis/issues/2034)) ([845fdca](https://github.com/ibiscite/ibis/commit/845fdca14928b38187f606246bb655636afc10d0))
* **sources:** cite a folder of PDFs, kept in its own .bib ([#2047](https://github.com/ibiscite/ibis/issues/2047)) ([777102c](https://github.com/ibiscite/ibis/commit/777102c3699a8216dbe0053db186fe200f1b2394))
* **sources:** read EndNote 21 through an external source adapter ([#1985](https://github.com/ibiscite/ibis/issues/1985)) ([0ce483b](https://github.com/ibiscite/ibis/commit/0ce483b59bf5c65ffa906da0de506deef4512572))
* **sources:** read what a PDF says about itself in the child ([#2042](https://github.com/ibiscite/ibis/issues/2042)) ([e02785e](https://github.com/ibiscite/ibis/commit/e02785e719ef45decd2da069a7e7e41918c5ed7b))


### Bug Fixes

* **deps:** update cookie and url for RustSec advisories ([#2013](https://github.com/ibiscite/ibis/issues/2013)) ([668ad7f](https://github.com/ibiscite/ibis/commit/668ad7fc2e536d3dc6d54894db7c0846b2faa609))
* **desktop:** no handler can read app state before setup creates it ([#2029](https://github.com/ibiscite/ibis/issues/2029)) ([5ca2623](https://github.com/ibiscite/ibis/commit/5ca26234621b0977e53f877227899c2cf6165daf))
* **engine:** entry needs original entries; outline needs only records ([#2046](https://github.com/ibiscite/ibis/issues/2046)) ([be3a13d](https://github.com/ibiscite/ibis/commit/be3a13df909ce6661f6fd199d2ca210db8cb0184))
* **paste:** turning Paste off revokes a copy already on its way ([#2038](https://github.com/ibiscite/ibis/issues/2038)) ([f98cfab](https://github.com/ibiscite/ibis/commit/f98cfab1c31d6ef908ffff445875d253664038a3))
* **sources:** a linked file offers its original entries only when it can serve them ([#2048](https://github.com/ibiscite/ibis/issues/2048)) ([67ea0d4](https://github.com/ibiscite/ibis/commit/67ea0d4177df11cff2bcc471ab34768fb83184f5))
* update to CSL styles v1.0.30, locales v0.0.107 ([#2011](https://github.com/ibiscite/ibis/issues/2011)) ([7224bb6](https://github.com/ibiscite/ibis/commit/7224bb6e5af4a770ec1e17e2bb054c34239a834f))
* **update-test:** one warm PowerShell helper; no UIA for hidden pickers ([#2015](https://github.com/ibiscite/ibis/issues/2015)) ([386ac47](https://github.com/ibiscite/ibis/commit/386ac4790535473ad528b969df78aaabb52640e5))


### Documentation

* **decisions:** a folder of PDFs is a library, and one resolve ([#2039](https://github.com/ibiscite/ibis/issues/2039)) ([9ef601f](https://github.com/ibiscite/ibis/commit/9ef601f5cb89419883b1db7fd7c223b6f7d9eb1f))
* **decisions:** one document pipeline for check, export, format, share ([#2045](https://github.com/ibiscite/ibis/issues/2045)) ([49afae8](https://github.com/ibiscite/ibis/commit/49afae80752a19eb59228cb13e8820fed7b900b1))
* **roadmap:** build Ibis as an engine for every reference workflow ([#2036](https://github.com/ibiscite/ibis/issues/2036)) ([64d30a0](https://github.com/ibiscite/ibis/commit/64d30a0c0699a1726544c741e2c093c56dc4a212))

## [0.3.12](https://github.com/ibiscite/ibis/compare/v0.3.11...v0.3.12) (2026-11-18)


### Features

* **picker:** one platform-free state machine for the picker window ([#1993](https://github.com/ibiscite/ibis/issues/1993)) ([be813eb](https://github.com/ibiscite/ibis/commit/be813eb8caea9c59e7448968ed53035da1930162))
* **share:** a pack of references with a reading list, BibTeX and PDFs ([#1983](https://github.com/ibiscite/ibis/issues/1983)) ([b34d4cb](https://github.com/ibiscite/ibis/commit/b34d4cb684eff78add1e6d1a8986e232c3ec3e1b))


### Bug Fixes

* **core:** a partial date keeps its year ([#2004](https://github.com/ibiscite/ibis/issues/2004)) ([56114a8](https://github.com/ibiscite/ibis/commit/56114a89014c00e0a5e4778b972fdeea6d752c08))
* **desktop:** typed command failures and closed problem codes ([#1989](https://github.com/ibiscite/ibis/issues/1989)) ([03f761d](https://github.com/ibiscite/ibis/commit/03f761d551cb2194e2ff51b32464d1d7326137eb))
* main compiles and its generated files are current ([#2006](https://github.com/ibiscite/ibis/issues/2006)) ([dc4ca65](https://github.com/ibiscite/ibis/commit/dc4ca650e8c88100d6b194ba9824d98c58fd9be3))
* **reading:** stable attachment ids and a memory limit for PDF reading ([#1981](https://github.com/ibiscite/ibis/issues/1981)) ([6986b9d](https://github.com/ibiscite/ibis/commit/6986b9de818334ff9b6d8a006ce6f16bc1d524a3))


### Documentation

* **decisions:** one method table for every surface ([#2005](https://github.com/ibiscite/ibis/issues/2005)) ([ffa7c54](https://github.com/ibiscite/ibis/commit/ffa7c540c09fb45f0b7f9d1932114718a7003c84))

## [0.3.11](https://github.com/ibiscite/ibis/compare/v0.3.10...v0.3.11) (2026-11-18)


### Features

* **design:** local design playground ([#1974](https://github.com/ibiscite/ibis/issues/1974)) ([0b4f4a3](https://github.com/ibiscite/ibis/commit/0b4f4a3206c272e3204ed30cf7434eb548097549))


### Bug Fixes

* **deps:** drop chrono from the command line and record its advisory ([#1992](https://github.com/ibiscite/ibis/issues/1992)) ([a2f6808](https://github.com/ibiscite/ibis/commit/a2f6808d7fe7172a9819fcc1623e261107a758bc))
* **design:** the playground keeps a scenario's own text size ([#1976](https://github.com/ibiscite/ibis/issues/1976)) ([750c158](https://github.com/ibiscite/ibis/commit/750c158473ba891f9425cc13eda2ae74d6d50d2b))
* **nix:** refresh the pnpm dependency hash ([#1980](https://github.com/ibiscite/ibis/issues/1980)) ([b7e80f6](https://github.com/ibiscite/ibis/commit/b7e80f6f3d5e71ef9f81164874468ca767e4d353))
* the safety batch ([#1969](https://github.com/ibiscite/ibis/issues/1969)) ([5c00bdf](https://github.com/ibiscite/ibis/commit/5c00bdfc2c0d9abbef81f5e3651293cf37ebf0c1))


### Performance

* commands off the main thread ([#1975](https://github.com/ibiscite/ibis/issues/1975)) ([3613e88](https://github.com/ibiscite/ibis/commit/3613e886cc5062aba18bb65367172d7327a819c4))


### Documentation

* **roadmap:** 0.4 order, first user and feel from the maintainer ([#1986](https://github.com/ibiscite/ibis/issues/1986)) ([dfe85d9](https://github.com/ibiscite/ibis/commit/dfe85d979bf53c8655e7ac3168b574605ff3992f)), closes [#1300](https://github.com/ibiscite/ibis/issues/1300)

## [0.3.10](https://github.com/ibiscite/ibis/compare/v0.3.9...v0.3.10) (2026-11-16)


### Bug Fixes

* **ci:** keep the Rust cache action off our own Mac ([#1972](https://github.com/ibiscite/ibis/issues/1972)) ([b02855a](https://github.com/ibiscite/ibis/commit/b02855a9a9015c4f0df7bd42c7e95fae09639998))
* **paste:** find Notepad's editor within its window ([#1963](https://github.com/ibiscite/ibis/issues/1963)) ([e5d45ce](https://github.com/ibiscite/ibis/commit/e5d45ce17fd2b15b731de109a3753637bd0d6fe1))
* **release:** publish numbered releases again; run macOS CI on our Mac ([#1968](https://github.com/ibiscite/ibis/issues/1968)) ([338c4a4](https://github.com/ibiscite/ibis/commit/338c4a40816fe02000f72a3b4954425ad0e7187e))

## [0.3.9](https://github.com/ibiscite/ibis/compare/v0.3.8...v0.3.9) (2026-11-16)


### Bug Fixes

* AI apps read attachments only inside the library ([#1956](https://github.com/ibiscite/ibis/issues/1956)) ([c937502](https://github.com/ibiscite/ibis/commit/c93750221ff6bbdda05115432b99e48f2bd83250))
* **ci:** green the release checks and the Nix desktop build ([#1961](https://github.com/ibiscite/ibis/issues/1961)) ([0821971](https://github.com/ibiscite/ibis/commit/0821971eec61b013b98397c7f7340a58381239ba))
* **engine:** make the staging swap test deterministic ([#1962](https://github.com/ibiscite/ibis/issues/1962)) ([c665dc6](https://github.com/ibiscite/ibis/commit/c665dc647a88d74fe2c2a9b8a5f6b4a25c92b29b))
* update to CSL styles v1.0.22, citeproc d569d42 ([#1958](https://github.com/ibiscite/ibis/issues/1958)) ([3344954](https://github.com/ibiscite/ibis/commit/3344954f728e37f383f4755d988d48cd00dc03e2))

## [0.3.8](https://github.com/ibiscite/ibis/compare/v0.3.7...v0.3.8) (2026-11-16)


### Features

* connect AI apps from Settings on the same code as ibis agents ([#1939](https://github.com/ibiscite/ibis/issues/1939)) ([b9d0b34](https://github.com/ibiscite/ibis/commit/b9d0b3494373dfa6882677ba3c96d263d1bcd349))
* connect AI apps in one step; slimmer MCP answers and beta fixes ([#1938](https://github.com/ibiscite/ibis/issues/1938)) ([041f34c](https://github.com/ibiscite/ibis/commit/041f34ced72928653a27b2e2cc45635162eeda78))
* **engine:** the engine owns the library ([#1955](https://github.com/ibiscite/ibis/issues/1955)) ([5723088](https://github.com/ibiscite/ibis/commit/57230888544e74423d6de6a2878d5fcd64a7ae21))
* let AI apps propose .bib changes the person applies in Ibis ([#1945](https://github.com/ibiscite/ibis/issues/1945)) ([58fb8c7](https://github.com/ibiscite/ibis/commit/58fb8c77c39739f9a7d0fddf39913dee4137ebcb))
* let AI apps read attachment text, per library, from Settings ([#1942](https://github.com/ibiscite/ibis/issues/1942)) ([566eee3](https://github.com/ibiscite/ibis/commit/566eee3a22e64ef39c8f535fd7911d3bad628801))
* read attachment text by page, from Zotero's index or the PDF ([#1940](https://github.com/ibiscite/ibis/issues/1940)) ([5f180f5](https://github.com/ibiscite/ibis/commit/5f180f536aefef13c2ed760960898690bf9372c9))
* review and apply AI apps' proposed .bib changes in Settings ([#1946](https://github.com/ibiscite/ibis/issues/1946)) ([5ea0ddc](https://github.com/ibiscite/ibis/commit/5ea0ddc977f99fbdca39a1ffd0ecd86446c9c707))


### Bug Fixes

* apply proposals through linked paths; cap large search limits ([#1947](https://github.com/ibiscite/ibis/issues/1947)) ([d39981e](https://github.com/ibiscite/ibis/commit/d39981eac84cf1f1c3571c84868b308ff2da5096))
* **paste:** Windows waits for another app to close the clipboard ([#1936](https://github.com/ibiscite/ibis/issues/1936)) ([3bc3363](https://github.com/ibiscite/ibis/commit/3bc3363bb0d711820055dbf2b5de83a2c8600f08))
* **picker:** the shorthand hint fits its one line at 480 px ([#1951](https://github.com/ibiscite/ibis/issues/1951)) ([68743ab](https://github.com/ibiscite/ibis/commit/68743ab9a8d0c83a0f623614c9c2aed8a6642565))
* read Type 1 font encodings with non-ASCII notices ([#1950](https://github.com/ibiscite/ibis/issues/1950)) ([12088b2](https://github.com/ibiscite/ibis/commit/12088b20e0025deb613c95fd2fd676de4917f6f2))
* trustworthy printed pages, ligatures and busy answers when reading attachments ([#1949](https://github.com/ibiscite/ibis/issues/1949)) ([140ae06](https://github.com/ibiscite/ibis/commit/140ae06e734650a87d68aae41fe002ca4bdf31fe))
* **ui:** close design gaps from the audit; choose where Ibis opens ([#1934](https://github.com/ibiscite/ibis/issues/1934)) ([20bf8a8](https://github.com/ibiscite/ibis/commit/20bf8a844c544627b4984c98a15f196c1c1aefd3))
* **zotero:** read a closed Zotero through one private cache copy ([#1954](https://github.com/ibiscite/ibis/issues/1954)) ([8181f8e](https://github.com/ibiscite/ibis/commit/8181f8ebd676f060c34e18d04f2a13ccaeb7590a))

## [0.3.7](https://github.com/ibiscite/ibis/compare/v0.3.6...v0.3.7) (2026-11-15)


### Features

* errors as data, each with a code and one recovery ([#1905](https://github.com/ibiscite/ibis/issues/1905)) ([47d8885](https://github.com/ibiscite/ibis/commit/47d88851dc3603bfbbd8b37b93abac129d9e0f8a))
* menu bar switches libraries, speaks its state and takes drops ([#1907](https://github.com/ibiscite/ibis/issues/1907)) ([5d0e83f](https://github.com/ibiscite/ibis/commit/5d0e83f9e5fa43b17005c1b9b306a054bfe526cf))
* one answer for a citation's format, and live settings.json ([#1849](https://github.com/ibiscite/ibis/issues/1849)) ([dc57691](https://github.com/ibiscite/ibis/commit/dc576919a95290c526bd91a251320ef9224df30d))
* **search:** find all-kana author names by romanised reading ([e66d640](https://github.com/ibiscite/ibis/commit/e66d640a0a17800696bed2c8052d0e88520bedcd))
* **settings:** every row comes from one declaration of its setting ([e66d640](https://github.com/ibiscite/ibis/commit/e66d640a0a17800696bed2c8052d0e88520bedcd))
* share as BibTeX or DOI links, keeping notes and private links out ([#1908](https://github.com/ibiscite/ibis/issues/1908)) ([cc1125a](https://github.com/ibiscite/ibis/commit/cc1125ad792e1a7861eca1b6fb8063640d00eaed))
* **ui:** one frame of fixed slots, bands and layer roles ([#1896](https://github.com/ibiscite/ibis/issues/1896)) ([bf8d862](https://github.com/ibiscite/ibis/commit/bf8d862cd0db9504958ad5227a72449dfec6c56c))
* **ui:** one window grid and Phosphor icons ([5407db4](https://github.com/ibiscite/ibis/commit/5407db453a00eaa994426fa14b4e7441a59b0b76))


### Bug Fixes

* a missing library says why again; Linux tests wait for focus ([#1916](https://github.com/ibiscite/ibis/issues/1916)) ([d2b7862](https://github.com/ibiscite/ibis/commit/d2b7862743c0bde0f1a1ad354afd609aa70ba828))
* a second launch shows the running Ibis instead of nothing ([#1929](https://github.com/ibiscite/ibis/issues/1929)) ([f8f2dc8](https://github.com/ibiscite/ibis/commit/f8f2dc80638b71c2f0c9967fc8e9d8e2e254e519))
* **ci:** POSIX-only script tests skip on Windows as a whole ([#1921](https://github.com/ibiscite/ibis/issues/1921)) ([e636a7a](https://github.com/ibiscite/ibis/commit/e636a7ad1ab0b9fdec721d7cc560e6f0eb1da82e))
* **ci:** the Linux first-run check reads the saved key format ([#1919](https://github.com/ibiscite/ibis/issues/1919)) ([f2c6bce](https://github.com/ibiscite/ibis/commit/f2c6bce9e726edbb82a24c1d4b6334af2b8519d4))
* each refusal offers a recovery its surface can perform ([eb7ac08](https://github.com/ibiscite/ibis/commit/eb7ac08753921d54d500ab9685dba4ae35223f0d))
* ids are claimed before validation; Zotero membership is typed ([5407db4](https://github.com/ibiscite/ibis/commit/5407db453a00eaa994426fa14b4e7441a59b0b76))
* late async results never override newer state ([#1935](https://github.com/ibiscite/ibis/issues/1935)) ([e0c836a](https://github.com/ibiscite/ibis/commit/e0c836ac38b56b997ecd71338590f4f32ea52bb4))
* main's CI checks the suggested format, journeys and layout ([#1917](https://github.com/ibiscite/ibis/issues/1917)) ([6dfaa8f](https://github.com/ibiscite/ibis/commit/6dfaa8f86232149625c81393125c6ba16410fe91))
* one Back control on the grid, no scroll jumps, library row ([#1890](https://github.com/ibiscite/ibis/issues/1890)) ([b4f5d7e](https://github.com/ibiscite/ibis/commit/b4f5d7ea8503ff9d1badd89fae362b684cde3e24))
* **picker:** kana search, per-reference warnings and a sharing preview ([#1932](https://github.com/ibiscite/ibis/issues/1932)) ([113b0c3](https://github.com/ibiscite/ibis/commit/113b0c38032f657c029a463f167c29851407cc98))
* **reader:** a chosen PDF page holds when printed labels repeat ([e66d640](https://github.com/ibiscite/ibis/commit/e66d640a0a17800696bed2c8052d0e88520bedcd))
* settings edits are never swallowed; Forget and writings refresh ([#1909](https://github.com/ibiscite/ibis/issues/1909)) ([bcac2b0](https://github.com/ibiscite/ibis/commit/bcac2b05bda5669a3292c4bceefa00a389e0748a))
* shared exports keep device paths and private addresses out ([#1930](https://github.com/ibiscite/ibis/issues/1930)) ([2873f72](https://github.com/ibiscite/ibis/commit/2873f729b0035502cf91b8b74928397ce857254f))
* the picker drags again; one way to subscribe and to wait ([#1928](https://github.com/ibiscite/ibis/issues/1928)) ([58c467a](https://github.com/ibiscite/ibis/commit/58c467a5b97a1df34231fcd23f33a5e359cf1860))
* **ui:** one layer owner; opening a surface closes the others ([#1902](https://github.com/ibiscite/ibis/issues/1902)) ([33b712e](https://github.com/ibiscite/ibis/commit/33b712e8c4aee20cd174132ae68362e942f75735))
* **ui:** settings from the 0.3.7 test, text size and the C24 scroll ([#1924](https://github.com/ibiscite/ibis/issues/1924)) ([e7fd247](https://github.com/ibiscite/ibis/commit/e7fd24782d49037b556c689afa5a12617384c4c0))
* **ui:** the bird and the search bar drag the picker again; More ends on ([58c467a](https://github.com/ibiscite/ibis/commit/58c467a5b97a1df34231fcd23f33a5e359cf1860))
* **windows:** map the clipboard error so Windows builds again ([#1910](https://github.com/ibiscite/ibis/issues/1910)) ([790ade7](https://github.com/ibiscite/ibis/commit/790ade7225bf98aede771af8e2ea2fabaa495e36))
* **windows:** private Zotero copies and locks are owned by the user ([5407db4](https://github.com/ibiscite/ibis/commit/5407db453a00eaa994426fa14b4e7441a59b0b76))
* **windows:** the blocked-attachment capacity test runs on Unix only ([#1914](https://github.com/ibiscite/ibis/issues/1914)) ([57f403f](https://github.com/ibiscite/ibis/commit/57f403f7933b18ebb6ec38c84282714798504966))


### Performance

* warm the formatter at startup so the first citation doesn't wait ([#1892](https://github.com/ibiscite/ibis/issues/1892)) ([3a5379d](https://github.com/ibiscite/ibis/commit/3a5379d5ce67806ad16258d5a20319a32b21b07d))


### Documentation

* decide owners and boundaries, in ten stages (0054) ([9004cd9](https://github.com/ibiscite/ibis/commit/9004cd9bceb9c17fda65485ac631267bd0a911b4))
* delete superseded rules and repeated text; AGENTS.md to 43 lines ([#1904](https://github.com/ibiscite/ibis/issues/1904)) ([aaa4a2b](https://github.com/ibiscite/ibis/commit/aaa4a2b40b8156f755eadecda57e6ed5539682d6))
* design docs point at their sources; the CLI error table is generated ([9004cd9](https://github.com/ibiscite/ibis/commit/9004cd9bceb9c17fda65485ac631267bd0a911b4))
* fix at the owner; land root causes as a series ([e66d640](https://github.com/ibiscite/ibis/commit/e66d640a0a17800696bed2c8052d0e88520bedcd))
* reference titles read in Ibis's serif in the app ([#1893](https://github.com/ibiscite/ibis/issues/1893)) ([62918e8](https://github.com/ibiscite/ibis/commit/62918e8bd355d0c69f3a2baafbeb8c8535eeca14))
* references in and out, lookup services and writes ([#1895](https://github.com/ibiscite/ibis/issues/1895)) ([4b81683](https://github.com/ibiscite/ibis/commit/4b81683a7b89940ece1e1d5ff19e82222bd5e0ec))
* where Ibis is going, menu bar menu, opt-in online lookup ([#1894](https://github.com/ibiscite/ibis/issues/1894)) ([8702ef9](https://github.com/ibiscite/ibis/commit/8702ef91c0a60def7998f0ea85040683f383f57a))

## [0.3.6](https://github.com/ibiscite/ibis/compare/v0.3.5...v0.3.6) (2026-11-13)


### Features

* search every setting and restore any change with Use Default ([#1887](https://github.com/ibiscite/ibis/issues/1887)) ([a3c18d6](https://github.com/ibiscite/ibis/commit/a3c18d69ce449b671d78b0f801df8de1ded089c7))


### Bug Fixes

* **windows:** the MSI installs and uninstalls with its PATH steps ([#1889](https://github.com/ibiscite/ibis/issues/1889)) ([f5d16a8](https://github.com/ibiscite/ibis/commit/f5d16a8d3f51a67d52c9ba207aca5d95e44fd348))

## [0.3.5](https://github.com/ibiscite/ibis/compare/v0.3.4...v0.3.5) (2026-11-13)


### Bug Fixes

* **windows:** the MSI declares the system folder for its PATH steps ([#1885](https://github.com/ibiscite/ibis/issues/1885)) ([14cf46d](https://github.com/ibiscite/ibis/commit/14cf46d9ff8617fc4be6a6eeaa59aa85ea81fa2d))

## [0.3.4](https://github.com/ibiscite/ibis/compare/v0.3.3...v0.3.4) (2026-11-12)


### Features

* a shorter menu bar menu: the library live, problems with their fix ([#1871](https://github.com/ibiscite/ibis/issues/1871)) ([33e8f14](https://github.com/ibiscite/ibis/commit/33e8f14702623120f720dcb09b7abc82591543a8))
* Backspace in an empty palette search goes back, as Esc does ([#1876](https://github.com/ibiscite/ibis/issues/1876)) ([74f84d8](https://github.com/ibiscite/ibis/commit/74f84d88b4ef750ab94a5c6d020fa8dff5c080e9))
* build a citation as tokens, typed shorthand and its one-time hint ([#1845](https://github.com/ibiscite/ibis/issues/1845)) ([e7805da](https://github.com/ibiscite/ibis/commit/e7805da8aac35154669737b1308e30f72f4c79a6))
* **cli:** readable terminal output, --keys, suggestions and more ([#1866](https://github.com/ibiscite/ibis/issues/1866)) ([8a843cf](https://github.com/ibiscite/ibis/commit/8a843cfe05f26ad075475d99b01b558e69c39efd))
* install Ibis with Nix again (CLI everywhere, desktop on Linux) ([#1864](https://github.com/ibiscite/ibis/issues/1864)) ([152b9d9](https://github.com/ibiscite/ibis/commit/152b9d94c5412388787dd60833b57e062c29770e))
* one Icon primitive on Lucide, two sizes, one stroke ([#1858](https://github.com/ibiscite/ibis/issues/1858)) ([358b688](https://github.com/ibiscite/ibis/commit/358b6887fa8661e907e98511d95160afb92ea7e4))
* the app ships the matching ibis command and puts it on PATH ([#1877](https://github.com/ibiscite/ibis/issues/1877)) ([dec921d](https://github.com/ibiscite/ibis/commit/dec921dcea7fb2fc8f00ef5375cf0e479832780c))
* the picker opens at the upper quarter of your writing screen ([#1883](https://github.com/ibiscite/ibis/issues/1883)) ([1f3933e](https://github.com/ibiscite/ibis/commit/1f3933ecac83c907440fb04a5c10481e27cc8e13))
* **website:** a stable setup address for AI assistants, and llms.txt ([#1875](https://github.com/ibiscite/ibis/issues/1875)) ([df1193c](https://github.com/ibiscite/ibis/commit/df1193ce8f375adbd7f8686c5eb96d203c87d802))
* **website:** connect your AI assistant with one line or one prompt ([#1870](https://github.com/ibiscite/ibis/issues/1870)) ([ec05906](https://github.com/ibiscite/ibis/commit/ec05906f5125623690a47e3d2ac9996174990cff))


### Bug Fixes

* a late copy never overwrites newer clipboard contents ([#1859](https://github.com/ibiscite/ibis/issues/1859)) ([6628089](https://github.com/ibiscite/ibis/commit/662808955cf63e75730679ce6803f9a3ff7c83dc))
* closing a panel or cancelling a tool frees the formatter ([#1860](https://github.com/ibiscite/ibis/issues/1860)) ([9616c24](https://github.com/ibiscite/ibis/commit/9616c248ba05de4cd66b62ff751ec521a0a88997))
* Show in Finder never opens Zotero; distinct icons; one Back ([#1881](https://github.com/ibiscite/ibis/issues/1881)) ([5ca7d0e](https://github.com/ibiscite/ibis/commit/5ca7d0e39d590e2787e4b53cbeec3a8543664a80))
* switching between a .bib file and Zotero never gets stuck ([#1854](https://github.com/ibiscite/ibis/issues/1854)) ([a1c5d92](https://github.com/ibiscite/ibis/commit/a1c5d92bf2b02b50fc9d766e556a65f2f9f24deb))
* **website:** pills fit their text, the demo format menu opens, and a polish pass ([#1863](https://github.com/ibiscite/ibis/issues/1863)) ([c667fd7](https://github.com/ibiscite/ibis/commit/c667fd785176f82a42a820c285bffd38bd81e2d9))
* **website:** the shorthand demo never jumps, the caret follows the citation, and AI setup is plain per app ([#1869](https://github.com/ibiscite/ibis/issues/1869)) ([20d700d](https://github.com/ibiscite/ibis/commit/20d700d6962b09a573cb19fe235cde8518848125))
* **website:** writing-app tabs and Try buttons keep their names on hover ([#1865](https://github.com/ibiscite/ibis/issues/1865)) ([d111012](https://github.com/ibiscite/ibis/commit/d111012892f7dbd81c8c019e5fdd5af0aa283dd7))
* **zotero:** read Zotero 10.0.9, and newer Zotero versions whose tables still fit ([#1868](https://github.com/ibiscite/ibis/issues/1868)) ([bc0f813](https://github.com/ibiscite/ibis/commit/bc0f8138a08a511f7ca413d92fdc82b8ff5f9cff))


### Documentation

* decide opening references, picker placement and going back ([#1879](https://github.com/ibiscite/ibis/issues/1879)) ([6c4afea](https://github.com/ibiscite/ibis/commit/6c4afea106863dcbdac9e2dacf34bf080704ac2b))
* explain website interest and download counts ([#1884](https://github.com/ibiscite/ibis/issues/1884)) ([228a6ba](https://github.com/ibiscite/ibis/commit/228a6ba8ee33ceb881601d078e2ae49102c3d8c4))
* recognising official Ibis, contributing code, contract promise ([#1874](https://github.com/ibiscite/ibis/issues/1874)) ([e5d7ea2](https://github.com/ibiscite/ibis/commit/e5d7ea2d29052f029e169a435618daae08cbbe70))
* say how the website's visits are counted ([#1873](https://github.com/ibiscite/ibis/issues/1873)) ([c3a8ca2](https://github.com/ibiscite/ibis/commit/c3a8ca2910d0d047b1417d9aa57f8c87a5914559))

## [0.3.3](https://github.com/ibiscite/ibis/compare/v0.3.2...v0.3.3) (2026-11-11)


### Features

* agents get source health, receipts and caller records ([#1848](https://github.com/ibiscite/ibis/issues/1848)) ([546fc46](https://github.com/ibiscite/ibis/commit/546fc469e420b56b9fe1f47e0530cbb8f05c7422))
* carry every locator type, each form and kept order to the engine ([#1803](https://github.com/ibiscite/ibis/issues/1803)) ([95068bc](https://github.com/ibiscite/ibis/commit/95068bca7bb35f36527e2a8aac3ee2e4212405f5))
* one design system: palettes as views, layout decided once ([#1846](https://github.com/ibiscite/ibis/issues/1846)) ([3710238](https://github.com/ibiscite/ibis/commit/371023822fa724734ecd0b93beca4308d5fc53ad))
* one motion foundation for every part ([#1797](https://github.com/ibiscite/ibis/issues/1797)) ([7a42fed](https://github.com/ibiscite/ibis/commit/7a42fed93b82bbc74d877f31d2f8ade32fcec0fe))
* show Appearance as one live picture and centre About ([#1813](https://github.com/ibiscite/ibis/issues/1813)) ([50a20a0](https://github.com/ibiscite/ibis/commit/50a20a0fd16c3d4141de8942839738188bef130c))
* **website:** four pages on the original look, with real CLI output ([#1843](https://github.com/ibiscite/ibis/issues/1843)) ([d8a817e](https://github.com/ibiscite/ibis/commit/d8a817e972c28ea1fc98f402f125b14a00ff06d3))
* write Zotero RTF/ODF Scan markers for references from Zotero ([#1827](https://github.com/ibiscite/ibis/issues/1827)) ([854719f](https://github.com/ibiscite/ibis/commit/854719f8d019ab8c828068a5fe674d76e6280104))


### Bug Fixes

* a result row's spoken parts never run together ([#1828](https://github.com/ibiscite/ibis/issues/1828)) ([5cbb54c](https://github.com/ibiscite/ibis/commit/5cbb54c16ba6a9f97f87b75a6d751ac6a56f330f))
* don't report a printed locator lost when the style shows the page ([#1817](https://github.com/ibiscite/ibis/issues/1817)) ([eb2ecab](https://github.com/ibiscite/ibis/commit/eb2ecabe917c99716f65a4212035499f2c39b141))
* keep footer status words whole at the smallest window ([#1802](https://github.com/ibiscite/ibis/issues/1802)) ([6d9fd2c](https://github.com/ibiscite/ibis/commit/6d9fd2c77298d83f355dc1d10ff8108257d39212))
* update rustix past RUSTSEC-2026-0486 ([#1842](https://github.com/ibiscite/ibis/issues/1842)) ([4652953](https://github.com/ibiscite/ibis/commit/46529535fc357fe69bc369e0418d3527bef36691))


### Documentation

* describe only what has shipped; plans live in ROADMAP.md ([#1850](https://github.com/ibiscite/ibis/issues/1850)) ([c6e64d0](https://github.com/ibiscite/ibis/commit/c6e64d08d2a6a22876ed437f4b6d4081eff91d46))
* renumber the RIS and CSV decision to 0043 ([#1800](https://github.com/ibiscite/ibis/issues/1800)) ([020c4c3](https://github.com/ibiscite/ibis/commit/020c4c3735764f32dad3098ea31aa16e15ab5c43))
* two cloud lanes and a five-wide merge queue ([#1804](https://github.com/ibiscite/ibis/issues/1804)) ([8ef356a](https://github.com/ibiscite/ibis/commit/8ef356a99020e3cd9b4c2c8be5d52dde348cd200))
* your format applies to apps of its own kind ([#1801](https://github.com/ibiscite/ibis/issues/1801)) ([38af895](https://github.com/ibiscite/ibis/commit/38af895bc655987fb42d0b7077f3a1d084db2276))

## [0.3.2](https://github.com/ibiscite/ibis/compare/v0.3.1...v0.3.2) (2026-11-10)


### Features

* add citation prefixes, suffixes and Keep My Order ([#1789](https://github.com/ibiscite/ibis/issues/1789)) ([373026b](https://github.com/ibiscite/ibis/commit/373026b40c084992b9b242f8d77583fd2f677f68))
* say why a damaged entry was skipped and which field to fix ([#1769](https://github.com/ibiscite/ibis/issues/1769)) ([40a5091](https://github.com/ibiscite/ibis/commit/40a50916efb5515f0c1741857d78302bb28e2d50))


### Bug Fixes

* announce the count for reused search results ([#1777](https://github.com/ibiscite/ibis/issues/1777)) ([6da5581](https://github.com/ibiscite/ibis/commit/6da558149fcd3a3d1392215c46d1a16601ce1117))
* keep library recovery messages with the right file ([#1785](https://github.com/ibiscite/ibis/issues/1785)) ([2f0e9f7](https://github.com/ibiscite/ibis/commit/2f0e9f780cf7290d8d8837a0a53ec3fecbc52620))
* make MCP search references work in show and cite ([#1776](https://github.com/ibiscite/ibis/issues/1776)) ([8f7a220](https://github.com/ibiscite/ibis/commit/8f7a220e85dbee356755a0bd566c33abe8c3cf63))
* refuse the native journey while another Ibis is running ([#1792](https://github.com/ibiscite/ibis/issues/1792)) ([8f5a01b](https://github.com/ibiscite/ibis/commit/8f5a01ba81b6ad74203554eb1cca7e9402defe59))
* report a locator a citation leaves out, in every style branch ([#1791](https://github.com/ibiscite/ibis/issues/1791)) ([5b0f56e](https://github.com/ibiscite/ibis/commit/5b0f56e9dbbe68b8b7ac9b6baddb3a9c247759d2))
* report locators when a citation style cannot print them ([#1782](https://github.com/ibiscite/ibis/issues/1782)) ([d766e2b](https://github.com/ibiscite/ibis/commit/d766e2bb0c7c2a3b5cad18bedc29ef2af4049b5a))
* retry Windows packaging after a Tauri download times out ([#1780](https://github.com/ibiscite/ibis/issues/1780)) ([62071c1](https://github.com/ibiscite/ibis/commit/62071c1b5051e741d5644f6b8ef2198abce39efc))
* say a cited key belongs to a damaged entry, not to nothing ([#1796](https://github.com/ibiscite/ibis/issues/1796)) ([61b7476](https://github.com/ibiscite/ibis/commit/61b7476e0f8fd18173feeeeb4f99dab7a97d16c5))
* treat --json after -- as a positional argument ([#1781](https://github.com/ibiscite/ibis/issues/1781)) ([3ba1f45](https://github.com/ibiscite/ibis/commit/3ba1f4503669c1a3efbc40bf96a425800d65141a))


### Documentation

* a control lives where its choice lasts ([#1793](https://github.com/ibiscite/ibis/issues/1793)) ([3da8fa0](https://github.com/ibiscite/ibis/commit/3da8fa07a39d4fc4474129f1598dff4f1ac7186d))
* keep moving while checks run; one review round per change ([#1774](https://github.com/ibiscite/ibis/issues/1774)) ([d7b7958](https://github.com/ibiscite/ibis/commit/d7b7958bf10ad8c2ad365e7f4e40dc57fa26f525))
* one format, optional writings, finding inside Zotero ([#1794](https://github.com/ibiscite/ibis/issues/1794)) ([e3cb471](https://github.com/ibiscite/ibis/commit/e3cb471280e394e78e96cee56b72751158dd494f))
* release twice a week; agents make design calls ([#1783](https://github.com/ibiscite/ibis/issues/1783)) ([517e28f](https://github.com/ibiscite/ibis/commit/517e28f9b9dbaca9f03f07d49341fb2128ebd220))
* Sol reviews major work only; redesign drifted parts ([#1788](https://github.com/ibiscite/ibis/issues/1788)) ([ce1d096](https://github.com/ibiscite/ibis/commit/ce1d09616c2887767e231eef4665db29975ee191))

## [0.3.1](https://github.com/ibiscite/ibis/compare/v0.3.0...v0.3.1) (2026-11-09)


### Features

* design pass 2: one scale for corners, space and layers ([#1763](https://github.com/ibiscite/ibis/issues/1763)) ([2c179b4](https://github.com/ibiscite/ibis/commit/2c179b45ee69f864a9090b3396efafc66478dec2))
* read RIS files and a CSV template as libraries ([#1755](https://github.com/ibiscite/ibis/issues/1755)) ([443d7ac](https://github.com/ibiscite/ibis/commit/443d7ac9da2533dd0a2b8eef0789d1dd6fb878cd))


### Bug Fixes

* answer the Linux retest's CLI, search and AppImage findings ([#1765](https://github.com/ibiscite/ibis/issues/1765)) ([572de6a](https://github.com/ibiscite/ibis/commit/572de6affaa67788836addb39632f281282f570c))
* **ci:** use the reachable Ubuntu package mirror ([#1772](https://github.com/ibiscite/ibis/issues/1772)) ([2f8bf73](https://github.com/ibiscite/ibis/commit/2f8bf7371ec506061a9da6ed8eb62711dfbc7363))
* one finished look across light, dark and the smallest window ([#1745](https://github.com/ibiscite/ibis/issues/1745)) ([4ff54b9](https://github.com/ibiscite/ibis/commit/4ff54b98af8ddca7c1ea43921df2625b27c05cdb))
* refuse a file Ibis cannot read instead of opening it as empty ([#1767](https://github.com/ibiscite/ibis/issues/1767)) ([bf276c1](https://github.com/ibiscite/ibis/commit/bf276c178f0d6e51e2095dc20e95b58a151e1c17))
* retry a failed search when its query comes back ([#1768](https://github.com/ibiscite/ibis/issues/1768)) ([dd1e98d](https://github.com/ibiscite/ibis/commit/dd1e98d91bb7fee3a7cfb43b59900ccfc02867be))
* shared runners report the 100k open and refresh times ([#1747](https://github.com/ibiscite/ibis/issues/1747)) ([f792e20](https://github.com/ibiscite/ibis/commit/f792e203b788ebac358461ddec61e68e09f05a8e))
* the picker session waits for the screen and rests while hidden ([#1764](https://github.com/ibiscite/ibis/issues/1764)) ([24ddcca](https://github.com/ibiscite/ibis/commit/24ddcca70c40875244b3922fddbaff762fb15a4f))
* the update check answers in a native prompt, not Settings ([#1760](https://github.com/ibiscite/ibis/issues/1760)) ([8edcf09](https://github.com/ibiscite/ibis/commit/8edcf0990a8084c9c64cbfbfadbf7c41ae01a999))
* word native library errors from the catalogue ([#1744](https://github.com/ibiscite/ibis/issues/1744)) ([32c275e](https://github.com/ibiscite/ibis/commit/32c275e0e8a23c2bf9e8fc0e8d4684590669430d))


### Documentation

* build so each change touches as few places as possible ([#1754](https://github.com/ibiscite/ibis/issues/1754)) ([9afb313](https://github.com/ibiscite/ibis/commit/9afb313fadd843e74e77f4eccb7e28d26a4fab4c))
* Zotero-style citations come first in 0.4 ([#1752](https://github.com/ibiscite/ibis/issues/1752)) ([633bf73](https://github.com/ibiscite/ibis/commit/633bf73cba857d15d7cbe7a4e122efbfbc133360))

## [0.3.0](https://github.com/ibiscite/ibis/compare/v0.2.7...v0.3.0) (2026-11-07)


### Features

* bundle every official CSL style and locale ([#1651](https://github.com/ibiscite/ibis/issues/1651)) ([27d7da9](https://github.com/ibiscite/ibis/commit/27d7da9373018367221860e776ecdf92d4c81594))
* check citation keys against a project bibliography ([#1645](https://github.com/ibiscite/ibis/issues/1645)) ([7800618](https://github.com/ibiscite/ibis/commit/780061823d369f9429dd827e916407df7a509c5a))
* **cli:** greet a person who runs ibis alone ([#1650](https://github.com/ibiscite/ibis/issues/1650)) ([7f03c7b](https://github.com/ibiscite/ibis/commit/7f03c7bad826c0129c796adac2146d86133b64cd))
* **cli:** make ibis doctor speak plainly and end with a verdict ([#1652](https://github.com/ibiscite/ibis/issues/1652)) ([f052c7e](https://github.com/ibiscite/ibis/commit/f052c7e9bbdf97b577d0b8f5edb45a96d5c94151))
* **cli:** pick the output for the app you name ([#1634](https://github.com/ibiscite/ibis/issues/1634)) ([570a358](https://github.com/ibiscite/ibis/commit/570a358558339f566a86786ed81070408764ae5c))
* **design:** one window that unfolds, with measured layout rules ([#1711](https://github.com/ibiscite/ibis/issues/1711)) ([af78767](https://github.com/ibiscite/ibis/commit/af78767b0e0ed58998a923628fd8e53b2a854776))
* **desktop:** a one-time plugin note and clearer file drops ([#1654](https://github.com/ibiscite/ibis/issues/1654)) ([537e706](https://github.com/ibiscite/ibis/commit/537e7060672cef444d99c1fa703015572f91e3ea))
* **desktop:** change the last citation, replacing it only when selected ([#1664](https://github.com/ibiscite/ibis/issues/1664)) ([ddfb0ea](https://github.com/ibiscite/ibis/commit/ddfb0ea75529b25fff2b33a4d53aac48a196aeec))
* **desktop:** copy the references used this session as a bibliography ([#1646](https://github.com/ibiscite/ibis/issues/1646)) ([4e0e3b1](https://github.com/ibiscite/ibis/commit/4e0e3b1d4403530a1aba22515de07d0b9133ab7e))
* **desktop:** edit a reference in a panel beside the list ([#1636](https://github.com/ibiscite/ibis/issues/1636)) ([10d35e7](https://github.com/ibiscite/ibis/commit/10d35e72832c7dfb445cb38c9a1dcfa4763ca60e))
* **desktop:** empty results name what is in the way, with one fix ([#1658](https://github.com/ibiscite/ibis/issues/1658)) ([169f7a2](https://github.com/ibiscite/ibis/commit/169f7a23ab04154709d445f5c27e9a6cee0c7dd3))
* **desktop:** every format has the engine's one name and id ([#1708](https://github.com/ibiscite/ibis/issues/1708)) ([5f2ff5a](https://github.com/ibiscite/ibis/commit/5f2ff5a8ed90a6684effce2be63883d06e8ed052))
* **desktop:** one bird, one notice slot, and a simpler Look page ([#1653](https://github.com/ibiscite/ibis/issues/1653)) ([c6a7de7](https://github.com/ibiscite/ibis/commit/c6a7de7db3633e5b1fea5140c3e474a774d4bf3b))
* **desktop:** remember one format per app ([#1641](https://github.com/ibiscite/ibis/issues/1641)) ([45b56fa](https://github.com/ibiscite/ibis/commit/45b56fad13afe4b9fe3a8447fac4993b4a132745))
* **desktop:** selected text becomes the search; the paste replaces it ([#1638](https://github.com/ibiscite/ibis/issues/1638)) ([de13d76](https://github.com/ibiscite/ibis/commit/de13d76a9ff32e331dcde5c25cf8bd16e239c2ec))
* **engine:** one list of outputs for the command line and agents ([#1687](https://github.com/ibiscite/ibis/issues/1687)) ([c76d40c](https://github.com/ibiscite/ibis/commit/c76d40c067084df3cb827d77dcd61492c841a30a))
* **engine:** opaque library ids; CSL ids are never citation keys ([#1644](https://github.com/ibiscite/ibis/issues/1644)) ([5ba0071](https://github.com/ibiscite/ibis/commit/5ba0071c91fa636a348dcae536e0a48756e11852))
* finish Zotero setup by itself and give library health one source ([#1643](https://github.com/ibiscite/ibis/issues/1643)) ([549a05d](https://github.com/ibiscite/ibis/commit/549a05d2ef745f30f44c0bb0ed19781666c3c3a9))
* let editors cite through a Cite as You Write endpoint ([#1661](https://github.com/ibiscite/ibis/issues/1661)) ([bf5ff7a](https://github.com/ibiscite/ibis/commit/bf5ff7ab3cdb5fce984ceca726137b29e4e48044))
* one message catalogue for the command line, agents and the app ([#1741](https://github.com/ibiscite/ibis/issues/1741)) ([9246083](https://github.com/ibiscite/ibis/commit/924608339ff4782a8eb29572cddb107e44fa4d8d))
* one record summary for the picker, the command line and agents ([#1710](https://github.com/ibiscite/ibis/issues/1710)) ([9261445](https://github.com/ibiscite/ibis/commit/926144510127f38e63f5b67757eab4a3f97a411e))
* **picker:** quieter chrome, commands, Peek, drag and reader shell ([#1713](https://github.com/ibiscite/ibis/issues/1713)) ([a3a6e01](https://github.com/ibiscite/ibis/commit/a3a6e013320c4c91e7ce84524c93a1832526dcc0))
* remember writing projects across the picker and CLI ([#1702](https://github.com/ibiscite/ibis/issues/1702)) ([ae58460](https://github.com/ibiscite/ibis/commit/ae584601d406305a437ef8d87b18066f8497d0fc))
* take your Ibis setup to another computer ([#1632](https://github.com/ibiscite/ibis/issues/1632)) ([d3f69cd](https://github.com/ibiscite/ibis/commit/d3f69cd7952b6f9f84b81e3ab647813634c1c8a2))
* write ConTeXt citations and check each syntax in its own tool ([#1656](https://github.com/ibiscite/ibis/issues/1656)) ([1933492](https://github.com/ibiscite/ibis/commit/1933492e3638cc1060da3a65568bfc527c0bf1a1))


### Bug Fixes

* a paste stays in the checked field; no stale work wins a race ([#1743](https://github.com/ibiscite/ibis/issues/1743)) ([2941651](https://github.com/ibiscite/ibis/commit/2941651da51f6e803f4bd06737fa3042d9532247))
* **agents:** make every MCP answer true and every error useful ([#1655](https://github.com/ibiscite/ibis/issues/1655)) ([73f84ac](https://github.com/ibiscite/ibis/commit/73f84ac47cc5d92047b53a9d95d0616803f3991c))
* **cli:** make each message true and each next step work ([#1657](https://github.com/ibiscite/ibis/issues/1657)) ([db7398c](https://github.com/ibiscite/ibis/commit/db7398c7e41e0b1ee95d4b113f65f4830d1a425f))
* **cli:** say why a request failed, and name repeated keys ([#1631](https://github.com/ibiscite/ibis/issues/1631)) ([f89b8dc](https://github.com/ibiscite/ibis/commit/f89b8dcc476af2b8dd0ea89ac298b95467c96563))
* **design:** notices end with their fix; keys and words follow one rule ([#1684](https://github.com/ibiscite/ibis/issues/1684)) ([602bea5](https://github.com/ibiscite/ibis/commit/602bea5cc1a0b4727c927a3b0affe61b55bf0c3e))
* **design:** shared parts style themselves; pictures show every state ([#1681](https://github.com/ibiscite/ibis/issues/1681)) ([6a9f160](https://github.com/ibiscite/ibis/commit/6a9f160130d6f240465fedb5b8592b44b2411712))
* **desktop:** a cancelled preview stays silent and More stays put ([#1659](https://github.com/ibiscite/ibis/issues/1659)) ([80f14c0](https://github.com/ibiscite/ibis/commit/80f14c0688d9bd300ed20a772a0f335b26bf3a45))
* **desktop:** a refused preview says so; scoped search says no matches ([#1709](https://github.com/ibiscite/ibis/issues/1709)) ([35e575f](https://github.com/ibiscite/ibis/commit/35e575f6d632e37ee19e97aea767afcd4400b15f))
* **desktop:** fix appearance, reloads and recovery at the source ([#1629](https://github.com/ibiscite/ibis/issues/1629)) ([4622ebd](https://github.com/ibiscite/ibis/commit/4622ebd3feb860f93e1f92f84cd417c2c9d963f6))
* **desktop:** follow the Mac's accent correctly in light and dark ([#1626](https://github.com/ibiscite/ibis/issues/1626)) ([3b652b9](https://github.com/ibiscite/ibis/commit/3b652b9ce7de4b086e5f3aaeda5996c72961c25e))
* **desktop:** give the picker one owner for keys, focus and windows ([#1642](https://github.com/ibiscite/ibis/issues/1642)) ([d66a5d2](https://github.com/ibiscite/ibis/commit/d66a5d2b064f48a8f8df84fb13fceaca7cd2bbb7))
* **desktop:** nest the search bar's controls in the window corner ([#1640](https://github.com/ibiscite/ibis/issues/1640)) ([1042cbc](https://github.com/ibiscite/ibis/commit/1042cbc8dca560017472edfe6a58cd628e976238))
* **desktop:** pass no replaced citation when copying a bibliography ([#1683](https://github.com/ibiscite/ibis/issues/1683)) ([fc3f68b](https://github.com/ibiscite/ibis/commit/fc3f68b612dc14ea15c34ed8996cb435e5ccc7d5))
* **desktop:** reach search filters through the engine ([#1662](https://github.com/ibiscite/ibis/issues/1662)) ([ee086e5](https://github.com/ibiscite/ibis/commit/ee086e5b9a7a16e89790aef52f51520d81de796b))
* **dev:** sign off and verify landing commits before publishing ([#1700](https://github.com/ibiscite/ibis/issues/1700)) ([4d3f486](https://github.com/ibiscite/ibis/commit/4d3f48629cdce249679380d96fd4d593e272a9bd)), closes [#1699](https://github.com/ibiscite/ibis/issues/1699)
* enable auto-merge through the GitHub CLI ([#1695](https://github.com/ibiscite/ibis/issues/1695)) ([545bc2b](https://github.com/ibiscite/ibis/commit/545bc2b28fc4c7d0d62447fd2cc87b0647fbd2e4))
* every copy says why, Change Last retries, drags match Enter ([#1734](https://github.com/ibiscite/ibis/issues/1734)) ([91e1ad0](https://github.com/ibiscite/ibis/commit/91e1ad054fbf93cd471dcc3581217bb8d43c652e))
* name nightly builds and list each release change once ([#1624](https://github.com/ibiscite/ibis/issues/1624)) ([70f283c](https://github.com/ibiscite/ibis/commit/70f283ce461a637e0dcef1867ee2a720cdc5cf9f)), closes [#1619](https://github.com/ibiscite/ibis/issues/1619) [#566](https://github.com/ibiscite/ibis/issues/566)
* **search:** keep title words after a bare less-than sign ([#1648](https://github.com/ibiscite/ibis/issues/1648)) ([e20bf8f](https://github.com/ibiscite/ibis/commit/e20bf8f9be9e22d7ad47be754525683439cc78d8))
* **sources:** compile on the declared minimum Rust again ([#1633](https://github.com/ibiscite/ibis/issues/1633)) ([f6272fe](https://github.com/ibiscite/ibis/commit/f6272fef2c4758ce821f14e860ab6965262d60c6))
* **sources:** reload a library exactly as it loads ([#1682](https://github.com/ibiscite/ibis/issues/1682)) ([d80431c](https://github.com/ibiscite/ibis/commit/d80431c050f73b5d0760416cd77e7dfbe9424300))
* step 4 audit: people's words, MCP size bound, full first note ([#1742](https://github.com/ibiscite/ibis/issues/1742)) ([cc3fceb](https://github.com/ibiscite/ibis/commit/cc3fcebd9e6caa4a7235e88a3a10a899b752c018))
* **test:** define the bare less-than test once ([#1665](https://github.com/ibiscite/ibis/issues/1665)) ([4c066fa](https://github.com/ibiscite/ibis/commit/4c066faa01571a0295b163d06e91c5ae70a1c403))
* **test:** give each offline-observer case its own stub binary ([#1672](https://github.com/ibiscite/ibis/issues/1672)) ([25eb95c](https://github.com/ibiscite/ibis/commit/25eb95cfa4e8f020f79fcb26a6158e481902bf49))
* **test:** restore the complete macOS hands-on profile ([#1698](https://github.com/ibiscite/ibis/issues/1698)) ([c4a0562](https://github.com/ibiscite/ibis/commit/c4a0562e51cec14d98ec80fd974085bbf940f116)), closes [#1696](https://github.com/ibiscite/ibis/issues/1696)
* **test:** use LibraryId::digest in the style tests ([#1671](https://github.com/ibiscite/ibis/issues/1671)) ([ff4b7aa](https://github.com/ibiscite/ibis/commit/ff4b7aa8c39fea5ec2d721cccf4169174ca19bb8))
* **update:** check the kept shortcut in this system's entry ([#1707](https://github.com/ibiscite/ibis/issues/1707)) ([9aa94ac](https://github.com/ibiscite/ibis/commit/9aa94ac7bf8930f98486d657daee3bbe22d55fd0))


### Performance

* **core:** hold names as compact typed names, halving library memory ([#1715](https://github.com/ibiscite/ibis/issues/1715)) ([6b27629](https://github.com/ibiscite/ibis/commit/6b2762960c9aefd8c3f6158368f52bfc1f233fcf))
* **sources:** stop copying a library while it opens ([#1685](https://github.com/ibiscite/ibis/issues/1685)) ([25bd2c8](https://github.com/ibiscite/ibis/commit/25bd2c8460f154fa5602b2f72357f8942b20f415))


### Documentation

* a computer-use check before each numbered release ([#1733](https://github.com/ibiscite/ibis/issues/1733)) ([3b7894e](https://github.com/ibiscite/ibis/commit/3b7894e1a66a36d5b472412bd734e78a5d3c159f))
* before 1.0, settings from an earlier version may start fresh ([#1737](https://github.com/ibiscite/ibis/issues/1737)) ([b2b0e7e](https://github.com/ibiscite/ibis/commit/b2b0e7e80a525b1b5242fa075a9dbc0ba430fa90))
* decide the reader's trust boundary and design its panel ([#1674](https://github.com/ibiscite/ibis/issues/1674)) ([42ad973](https://github.com/ibiscite/ibis/commit/42ad973b435d161de2da38044152a2a8d3664034))
* define citation reproducibility expectations ([#1706](https://github.com/ibiscite/ibis/issues/1706)) ([20f612a](https://github.com/ibiscite/ibis/commit/20f612a8bc282ef6900c5941225fc46254fba029))
* define optional project search defaults ([#1705](https://github.com/ibiscite/ibis/issues/1705)) ([417716d](https://github.com/ibiscite/ibis/commit/417716d65c78682ff6e29633db3a9c87fa42586d))
* define shared project edit behavior ([#1704](https://github.com/ibiscite/ibis/issues/1704)) ([31dde26](https://github.com/ibiscite/ibis/commit/31dde260bc4b52d8f3573a29df1d8c106b0ac0ff))
* define unreadable bibliography behavior ([#1703](https://github.com/ibiscite/ibis/issues/1703)) ([ef60ded](https://github.com/ibiscite/ibis/commit/ef60ded704efc31420bf0c6e616f86de187dc70a))
* make the project clear to strangers and safe in public ([#1639](https://github.com/ibiscite/ibis/issues/1639)) ([dc3a269](https://github.com/ibiscite/ibis/commit/dc3a2693fd30720ef549730fbacc23117667d718))
* move installing ibis from the app and Markdown copies to 0.4 ([#1732](https://github.com/ibiscite/ibis/issues/1732)) ([d4ef837](https://github.com/ibiscite/ibis/commit/d4ef83745aadf3e8f08db13707f2944dfe4772ab))
* one file per decision and design pages per part ([#1722](https://github.com/ibiscite/ibis/issues/1722)) ([934169b](https://github.com/ibiscite/ibis/commit/934169b0ccf445528d114ad78c61afec1716b00f))
* one invented example and one privacy line in README and CLI ([#1635](https://github.com/ibiscite/ibis/issues/1635)) ([d8cc05d](https://github.com/ibiscite/ibis/commit/d8cc05d7f6d75feadadf26825247c9a19462f78b))
* one owner per picker session, one contract and one catalogue ([#1673](https://github.com/ibiscite/ibis/issues/1673)) ([cbd4997](https://github.com/ibiscite/ibis/commit/cbd4997d36c072e81e6a99992008c85d2426b782))
* plain words, shared interface parts and session ownership ([#1720](https://github.com/ibiscite/ibis/issues/1720)) ([20455a4](https://github.com/ibiscite/ibis/commit/20455a4eb89fc361ea8ea20447d3c3be3de97051))
* record citation context and refresh decisions ([#1701](https://github.com/ibiscite/ibis/issues/1701)) ([30f1ae0](https://github.com/ibiscite/ibis/commit/30f1ae01dd6c62995d37e445222bf426367e686f))
* record extension decisions and the merge queue ([#1721](https://github.com/ibiscite/ibis/issues/1721)) ([1a5df68](https://github.com/ibiscite/ibis/commit/1a5df68f3b63255a89059b25c22d1dea7a1b0350))
* record the engine as the soul of Ibis ([#1647](https://github.com/ibiscite/ibis/issues/1647)) ([1ea6d54](https://github.com/ibiscite/ibis/commit/1ea6d54b34c9f283628844e9a832edfd3be4c68b))
* record the writing-companion direction and a consolidation stage ([#1719](https://github.com/ibiscite/ibis/issues/1719)) ([6d9db41](https://github.com/ibiscite/ibis/commit/6d9db4158d5afbc3d6d0ed72a05948d1a93443c5))
* say there is no merge queue and how merges stay safe without one ([#1679](https://github.com/ibiscite/ibis/issues/1679)) ([bfd370f](https://github.com/ibiscite/ibis/commit/bfd370f0abc683bbcb603831f43748c0caf52c80))
* ship 0.3 once consolidation steps 1 to 3 land ([#1726](https://github.com/ibiscite/ibis/issues/1726)) ([91ed051](https://github.com/ibiscite/ibis/commit/91ed0512c2df97761369f2936e977d7a065dbfd5))
* Sol reviews each big milestone before it merges ([#1723](https://github.com/ibiscite/ibis/issues/1723)) ([9857b31](https://github.com/ibiscite/ibis/commit/9857b31c818a785e94a6cd632fa2a5c630da707d))
* **website:** show what is new in Nightly and keep plans honest ([#1688](https://github.com/ibiscite/ibis/issues/1688)) ([7d02f7f](https://github.com/ibiscite/ibis/commit/7d02f7f3d0ac5b4de522b8d124ebb8bf9813a4e5))

## [0.2.7](https://github.com/ibiscite/ibis/compare/v0.2.6...v0.2.7) (2026-11-02)


### Features

* **agents:** cite from Claude Code and Codex with the Ibis plugin ([#1598](https://github.com/ibiscite/ibis/issues/1598)) ([6fd5ec3](https://github.com/ibiscite/ibis/commit/6fd5ec31b842167ed22cf7b72fc5331df207c40b))
* **canvas:** show every shared part in its states ([#1595](https://github.com/ibiscite/ibis/issues/1595)) ([bab370d](https://github.com/ibiscite/ibis/commit/bab370d5611418e6e6a4eb6e85b875e3a47261cb))
* **cli:** explain every option and error for scripts and agents ([#1590](https://github.com/ibiscite/ibis/issues/1590)) ([3f09eca](https://github.com/ibiscite/ibis/commit/3f09eca5188bc274439c0e4fc49c7f955df7497b))
* **desktop:** finish the canvas review and design system ([#1597](https://github.com/ibiscite/ibis/issues/1597)) ([c6b5f66](https://github.com/ibiscite/ibis/commit/c6b5f664fad7a93b65ccff7aa9284588c8e0a8a0))
* recent citations switch, BibTeX added dates, Enter wording ([#1604](https://github.com/ibiscite/ibis/issues/1604)) ([fb38ce9](https://github.com/ibiscite/ibis/commit/fb38ce96a524c0396f8ddb1d9f655dc7d34e08d8))


### Bug Fixes

* **agents:** protect private records and preserve search meaning ([#1606](https://github.com/ibiscite/ibis/issues/1606)) ([034708a](https://github.com/ibiscite/ibis/commit/034708af8077daff56ef61387372a023fd799298))
* **cli:** clearer failures, help and docs from CLI testing ([#1622](https://github.com/ibiscite/ibis/issues/1622)) ([9c3249a](https://github.com/ibiscite/ibis/commit/9c3249abbb6314bfc1109e2225abf639a40c00ac))
* **desktop:** keep the picker and its keyboard through dialogs ([#1609](https://github.com/ibiscite/ibis/issues/1609)) ([a97e8e7](https://github.com/ibiscite/ibis/commit/a97e8e7da7289ba6ea910a22b4a6f18ded3242d8))
* **desktop:** keep the picker still while typing ([#1603](https://github.com/ibiscite/ibis/issues/1603)) ([7be864d](https://github.com/ibiscite/ibis/commit/7be864d7c248f509e3bf47b43f33d803853b3d98))
* **desktop:** match Mac controls and tidy shortcut screens ([#1608](https://github.com/ibiscite/ibis/issues/1608)) ([6f8b32c](https://github.com/ibiscite/ibis/commit/6f8b32c6ad56a8772d4234ffd9d53fd3ebc38747))
* **desktop:** name the right keys and system on each platform ([#1614](https://github.com/ibiscite/ibis/issues/1614)) ([db9d927](https://github.com/ibiscite/ibis/commit/db9d927207bc0e8618806441d29b533a78574a75))
* keep the picker steady on Linux, Windows and NixOS ([#1623](https://github.com/ibiscite/ibis/issues/1623)) ([36ff0da](https://github.com/ibiscite/ibis/commit/36ff0dabe2807f8d789b4827e4af9b10402770ea))
* **paste:** paste on busy Windows PCs when the window is proven ready ([#1602](https://github.com/ibiscite/ibis/issues/1602)) ([8acc06a](https://github.com/ibiscite/ibis/commit/8acc06af51dcda2c2f9969ab872e2b120b1d4045)), closes [#1601](https://github.com/ibiscite/ibis/issues/1601)


### Documentation

* **cli:** install the command with Homebrew ([#1607](https://github.com/ibiscite/ibis/issues/1607)) ([20c5ed1](https://github.com/ibiscite/ibis/commit/20c5ed1e7dfe010092e565bd7acc3452232d15cf))
* **plugins:** provide a public licence and usage notice ([#1611](https://github.com/ibiscite/ibis/issues/1611)) ([41bceb3](https://github.com/ibiscite/ibis/commit/41bceb355f073a028a5bbc59049fce9db5f4dcf4))
* **roadmap:** build every planned feature before 1.0 ([#1599](https://github.com/ibiscite/ibis/issues/1599)) ([dc147fd](https://github.com/ibiscite/ibis/commit/dc147fdeaa5160dbec2c86acfd36930569375022))
* tidy the roadmap into one section per release ([#1615](https://github.com/ibiscite/ibis/issues/1615)) ([9b93ab2](https://github.com/ibiscite/ibis/commit/9b93ab2dbcadf464dd9f59d7ae0780fc881585f0))

## [0.2.6](https://github.com/ibiscite/ibis/compare/v0.2.5...v0.2.6) (2026-11-01)


### Features

* **canvas:** render every state from the real app ([#1587](https://github.com/ibiscite/ibis/issues/1587)) ([08d78fb](https://github.com/ibiscite/ibis/commit/08d78fb63cd63387ab719430a3e92bca9fa0e82a))


### Bug Fixes

* **desktop:** stop the Mac app crashing at launch ([#1588](https://github.com/ibiscite/ibis/issues/1588)) ([bde315b](https://github.com/ibiscite/ibis/commit/bde315b5f19bb0ec65bd4fe48deec683c9b357cb))

## [0.2.5](https://github.com/ibiscite/ibis/compare/v0.2.4...v0.2.5) (2026-11-01)


### Features

* **desktop:** small delights and Mac icon appearances ([#1581](https://github.com/ibiscite/ibis/issues/1581)) ([ad18ecd](https://github.com/ibiscite/ibis/commit/ad18ecd5b216cdd0698ea9c32a28be04e074e469))
* **desktop:** stock macOS colours, three token layers, one corner rule ([#1578](https://github.com/ibiscite/ibis/issues/1578)) ([a9b8615](https://github.com/ibiscite/ibis/commit/a9b86159c1373f2229071cb4d90d3e3c9ff37e00))


### Bug Fixes

* **desktop:** keep white text on the Mac's blue accent ([#1582](https://github.com/ibiscite/ibis/issues/1582)) ([0438a65](https://github.com/ibiscite/ibis/commit/0438a65abcfee97668bc5bb5132e647a0f6f2157))


### Documentation

* **design:** follow macOS exactly, with layered tokens ([#1574](https://github.com/ibiscite/ibis/issues/1574)) ([2e81bd5](https://github.com/ibiscite/ibis/commit/2e81bd5f5aee656e25785a12d681719c7656f0e2))

## [0.2.4](https://github.com/ibiscite/ibis/compare/v0.2.3...v0.2.4) (2026-11-01)


### Features

* **desktop:** build the real app for the design canvas and split App ([#1577](https://github.com/ibiscite/ibis/issues/1577)) ([67452cc](https://github.com/ibiscite/ibis/commit/67452ccdda213e47e678175d334b501767b4cb3c))
* **desktop:** follow macOS and the canvas exactly ([#1576](https://github.com/ibiscite/ibis/issues/1576)) ([8b51470](https://github.com/ibiscite/ibis/commit/8b51470ddade1a11b3b03a526ac5376177a6fab3))
* **settings:** add Show in Menu Bar and window sizes ([#1570](https://github.com/ibiscite/ibis/issues/1570)) ([fb41d82](https://github.com/ibiscite/ibis/commit/fb41d825d01a12bf214330cb8ba6500d5d0f7928))
* **settings:** offer no search icon ([#1567](https://github.com/ibiscite/ibis/issues/1567)) ([c502138](https://github.com/ibiscite/ibis/commit/c502138c8ea0772f7244594d791d03dccf93f634))


### Bug Fixes

* **desktop:** nest the footer corners and drop shelf tooltips ([#1571](https://github.com/ibiscite/ibis/issues/1571)) ([145988e](https://github.com/ibiscite/ibis/commit/145988e238e8f56c9d726a6862204b0b0ce89ea3))
* **desktop:** stop the picker changing after it appears ([#1566](https://github.com/ibiscite/ibis/issues/1566)) ([c73773f](https://github.com/ibiscite/ibis/commit/c73773f8ffdff6307f383dd59fab9aa6b7fdd6a9))
* **library:** give large libraries time to load ([#1565](https://github.com/ibiscite/ibis/issues/1565)) ([63c4c3a](https://github.com/ibiscite/ibis/commit/63c4c3a0356eac4b18234ca337a5ce97c70d2153))


### Documentation

* **design:** one year position and aligned welcome icons ([#1573](https://github.com/ibiscite/ibis/issues/1573)) ([b541715](https://github.com/ibiscite/ibis/commit/b541715288d413a45c27d3572f9c12aed4cba7e0))

## [0.2.3](https://github.com/ibiscite/ibis/compare/v0.2.2...v0.2.3) (2026-10-31)


### Features

* **desktop:** keep the picker one steady size ([#1500](https://github.com/ibiscite/ibis/issues/1500)) ([8761e2a](https://github.com/ibiscite/ibis/commit/8761e2a42b3ac17afe829fa2fad4c05111b84fa2))
* **desktop:** keep the shelf on one line with a menu per reference ([#1552](https://github.com/ibiscite/ibis/issues/1552)) ([0ba58bb](https://github.com/ibiscite/ibis/commit/0ba58bb81f07ab1b0df498f323f8083f3bff0303))
* **desktop:** show library status in one place ([#1503](https://github.com/ibiscite/ibis/issues/1503)) ([7cbe866](https://github.com/ibiscite/ibis/commit/7cbe866e98f50f496a685eb77235a377f8515ccd))
* **settings:** build the seven-page Settings window ([#1512](https://github.com/ibiscite/ibis/issues/1512)) ([a40f515](https://github.com/ibiscite/ibis/commit/a40f5152cba8c49cd0f0e73c0b82f45b9083e395))
* **settings:** widen the window and add the Ibis accent ([#1553](https://github.com/ibiscite/ibis/issues/1553)) ([882d8c9](https://github.com/ibiscite/ibis/commit/882d8c93368b4e2d8267ab8447d3c5d355fad282))


### Bug Fixes

* **core:** round-trip generated citation keys in pasted lists ([#1549](https://github.com/ibiscite/ibis/issues/1549)) ([1bc6e86](https://github.com/ibiscite/ibis/commit/1bc6e866745c3228a9a65d11c4b5f12c6c256ce8))
* **desktop:** finish the footer action details ([#1563](https://github.com/ibiscite/ibis/issues/1563)) ([736f4d6](https://github.com/ibiscite/ibis/commit/736f4d6469890cd3420619aade9ea2335399a852))
* **desktop:** ignore late hides and stop hidden timers ([#1558](https://github.com/ibiscite/ibis/issues/1558)) ([ad8978c](https://github.com/ibiscite/ibis/commit/ad8978c28d70c1d8014eb45767fbdc6246599d44))
* **desktop:** keep settings safe and give every copy a receipt ([#1559](https://github.com/ibiscite/ibis/issues/1559)) ([023779e](https://github.com/ibiscite/ibis/commit/023779e066489eda8ae110729b20b5e3b027eff5))
* **desktop:** let the event loop sleep ([#1554](https://github.com/ibiscite/ibis/issues/1554)) ([f305b9e](https://github.com/ibiscite/ibis/commit/f305b9ecc2dd4f811dfcb4f5b9df7ed1323c4888))
* **desktop:** match the design for notices and shortcut keys ([#1564](https://github.com/ibiscite/ibis/issues/1564)) ([5d3023e](https://github.com/ibiscite/ibis/commit/5d3023e5a0bdad9a84f53510ee355b9cd00d1abd))
* **desktop:** paste only into the window that was captured ([#1529](https://github.com/ibiscite/ibis/issues/1529)) ([7864cd2](https://github.com/ibiscite/ibis/commit/7864cd2b23ba09ef41e03aa9885b098e63e16930))
* **library:** count references, not attachments ([#1560](https://github.com/ibiscite/ibis/issues/1560)) ([128ea4f](https://github.com/ibiscite/ibis/commit/128ea4fdfbba2b223a1b0d46977fc63e1c39909f))
* **paste:** ask once for unknown apps and make Mac paste ready ([#1555](https://github.com/ibiscite/ibis/issues/1555)) ([cffe325](https://github.com/ibiscite/ibis/commit/cffe32512cb7745e18fecf0fe2197aa3aa9fa37e))
* **release:** keep one clear scheme for GitHub releases ([#1546](https://github.com/ibiscite/ibis/issues/1546)) ([9b7b346](https://github.com/ibiscite/ibis/commit/9b7b3463eeea21b01df123c10042488adbe88bea))
* **release:** stop publishing when current downloads cannot be checked ([#1557](https://github.com/ibiscite/ibis/issues/1557)) ([6f51d09](https://github.com/ibiscite/ibis/commit/6f51d09bf204ed273f359539929ca7ed738678f4))
* **sources:** keep BibTeX text and identifiers as written ([#1545](https://github.com/ibiscite/ibis/issues/1545)) ([d82b0b9](https://github.com/ibiscite/ibis/commit/d82b0b96aad2c24d8daa8fb7d1f13172709f4b90))
* **sources:** keep libraries honest on network and cloud storage ([#1547](https://github.com/ibiscite/ibis/issues/1547)) ([ae3bedd](https://github.com/ibiscite/ibis/commit/ae3beddc264d787a6e28bdccb9211d31492041d5))
* **zotero:** release file leases explicitly ([#1550](https://github.com/ibiscite/ibis/issues/1550)) ([c7ce6b4](https://github.com/ibiscite/ibis/commit/c7ce6b4f966abf7f134acaa173135eca2dd35773))


### Documentation

* plan a test of live Zotero citations pasted into Word ([#1544](https://github.com/ibiscite/ibis/issues/1544)) ([5a19845](https://github.com/ibiscite/ibis/commit/5a198452f8408f7779ebf8819ab1e2b6aa9fd7b8))
* reopen storage and desktop and set release limits at 10k ([#1541](https://github.com/ibiscite/ibis/issues/1541)) ([beb1e6a](https://github.com/ibiscite/ibis/commit/beb1e6ac740af19733e5e348611f2ec8471af565))
* **roadmap:** plan moving settings to another computer ([#1562](https://github.com/ibiscite/ibis/issues/1562)) ([144e744](https://github.com/ibiscite/ibis/commit/144e7449b72bf305c01c096c17ab91e327114d0f))

## [0.2.2](https://github.com/ibiscite/ibis/compare/v0.2.1...v0.2.2) (2026-10-31)


### Features

* **cli:** add doctor, shell completions and an fzf recipe ([#1513](https://github.com/ibiscite/ibis/issues/1513)) ([36c316e](https://github.com/ibiscite/ibis/commit/36c316e44ec087e7899e8db79ff47c152edbf932))
* **desktop:** make menus, sheets and wrapped text readable ([#1508](https://github.com/ibiscite/ibis/issues/1508)) ([67cb0b8](https://github.com/ibiscite/ibis/commit/67cb0b883d2958b99fee213e123bf2b005bd76ad))
* **desktop:** tell people how to paste after a plain copy ([#1491](https://github.com/ibiscite/ibis/issues/1491)) ([873d433](https://github.com/ibiscite/ibis/commit/873d4331e3f7005db0bfadf408402a2b8dcb73a2))
* **desktop:** welcome people with the mark and centred screens ([#1509](https://github.com/ibiscite/ibis/issues/1509)) ([86a9c47](https://github.com/ibiscite/ibis/commit/86a9c476967d0b872db3c583dcbb44073e075c8f))
* provide private storage directory leases ([#1477](https://github.com/ibiscite/ibis/issues/1477)) ([dd4e73b](https://github.com/ibiscite/ibis/commit/dd4e73b647125c4537935839efe5e4400c347be5))
* reopen verified .bib generations on launch ([#1498](https://github.com/ibiscite/ibis/issues/1498)) ([81dcfb9](https://github.com/ibiscite/ibis/commit/81dcfb99c3314126c349e8c9919fe4bba5f1d3cf))
* save immutable source generations ([#1471](https://github.com/ibiscite/ibis/issues/1471)) ([7a8be42](https://github.com/ibiscite/ibis/commit/7a8be4229c71f5066927d85beb0e17752da1c861))
* **website:** share one invented example and a privacy line ([#1479](https://github.com/ibiscite/ibis/issues/1479)) ([bd11b9c](https://github.com/ibiscite/ibis/commit/bd11b9c64af52749dd0d7af3b8a97b841eee1233))
* **website:** show the current picker design from app tokens ([#1497](https://github.com/ibiscite/ibis/issues/1497)) ([90b5ac9](https://github.com/ibiscite/ibis/commit/90b5ac98a0666b34607cc440a1d5064c0fd76283))


### Bug Fixes

* **ci:** repair scheduled qualification setup ([#1474](https://github.com/ibiscite/ibis/issues/1474)) ([0f7abc5](https://github.com/ibiscite/ibis/commit/0f7abc593525eb529418a2c5ab931c26c45909b6))
* **desktop:** announce row view changes ([#1426](https://github.com/ibiscite/ibis/issues/1426)) ([0386712](https://github.com/ibiscite/ibis/commit/0386712ac7100369eb4da200d09baee9e4693ba4))
* **desktop:** keep control focus within its pane ([#1441](https://github.com/ibiscite/ibis/issues/1441)) ([b7026d3](https://github.com/ibiscite/ibis/commit/b7026d37bfaf51eb78ce687db205eddd3f763ef6))
* **desktop:** keep picker controls and menus readable ([#1431](https://github.com/ibiscite/ibis/issues/1431)) ([8749833](https://github.com/ibiscite/ibis/commit/8749833942ea4f0487a8f0c7149887ae1dda7c26))
* fit picker content without clipping ([#1470](https://github.com/ibiscite/ibis/issues/1470)) ([e75a559](https://github.com/ibiscite/ibis/commit/e75a559c2449338791239295dd87f9b31821e0ab))
* keep BibTeX and Zotero citations faithful to their source ([#1522](https://github.com/ibiscite/ibis/issues/1522)) ([8c0c81a](https://github.com/ibiscite/ibis/commit/8c0c81a50a16c62c65a90c72b391e84fa0676ff1))
* **release:** ship 0.2 packages before reporting scale timings ([#1467](https://github.com/ibiscite/ibis/issues/1467)) ([6fd9b82](https://github.com/ibiscite/ibis/commit/6fd9b824337fdff679756d6a461c2a4c63ba7c7e)), closes [#1466](https://github.com/ibiscite/ibis/issues/1466)
* **updater:** follow native owners through update qualification ([#1493](https://github.com/ibiscite/ibis/issues/1493)) ([cfb2024](https://github.com/ibiscite/ibis/commit/cfb2024dc5d5afe0d465bbe2ee7ff96603b8ade4))
* **updater:** qualify updates with the triggering harness ([#1481](https://github.com/ibiscite/ibis/issues/1481)) ([b8c2f71](https://github.com/ibiscite/ibis/commit/b8c2f7161761de23b2b6f94d24ff27fa97b08506))
* **updater:** reopen the owned picker before installed update checks ([#1469](https://github.com/ibiscite/ibis/issues/1469)) ([f8ad357](https://github.com/ibiscite/ibis/commit/f8ad35725b3821e154cb4d05e245feb0d6d30ee0))
* **updater:** retry transient qualification observations ([#1501](https://github.com/ibiscite/ibis/issues/1501)) ([e02d609](https://github.com/ibiscite/ibis/commit/e02d60924f24121b47980e7f8993a8bfa046fd74))
* **updater:** show Windows offers and qualify native sheets ([#1504](https://github.com/ibiscite/ibis/issues/1504)) ([b21fb3b](https://github.com/ibiscite/ibis/commit/b21fb3bf4f035adf60a2be1ffbe6f0f059b3768d))
* **updater:** verify native installed-update readiness ([#1476](https://github.com/ibiscite/ibis/issues/1476)) ([cf15f0a](https://github.com/ibiscite/ibis/commit/cf15f0ad430b0630ca2fc7e4e98b61ea50287caf))
* **website:** follow design review at narrow widths and in RTL ([#1502](https://github.com/ibiscite/ibis/issues/1502)) ([f0baf39](https://github.com/ibiscite/ibis/commit/f0baf39f69ff404322042a887182c5e6eeba9389))
* **website:** match key caps to the visitor's system ([#1505](https://github.com/ibiscite/ibis/issues/1505)) ([fb10ce9](https://github.com/ibiscite/ibis/commit/fb10ce9cd0ee2efb7e202b4c5c26178f923fbd2d))
* **website:** restore the public picker demo ([#1437](https://github.com/ibiscite/ibis/issues/1437)) ([2a3b49f](https://github.com/ibiscite/ibis/commit/2a3b49f1078b5c7bfacad7ee2dbd0700ded72ab5))
* **website:** show plain citations and confirm each copy once ([#1511](https://github.com/ibiscite/ibis/issues/1511)) ([6c20758](https://github.com/ibiscite/ibis/commit/6c2075856b41f41fae6a941168c56f1e176e4bbf))


### Performance

* avoid copying unchanged BibTeX fields ([#1430](https://github.com/ibiscite/ibis/issues/1430)) ([d8fbb0e](https://github.com/ibiscite/ibis/commit/d8fbb0e448a0afcdbfc6ffd3c81e6d53bff578df))
* borrow raw BibTeX literal contents ([#1465](https://github.com/ibiscite/ibis/issues/1465)) ([3699ee2](https://github.com/ibiscite/ibis/commit/3699ee23c7bc01a620b09bf34287fceadf7b666f))
* reuse unchanged records while verifying a reopened library ([#1515](https://github.com/ibiscite/ibis/issues/1515)) ([3aa8427](https://github.com/ibiscite/ibis/commit/3aa8427c458ca59500391a46721d861a6693b1c9))


### Documentation

* clarify source workflows and stable priorities ([#1524](https://github.com/ibiscite/ibis/issues/1524)) ([99deba1](https://github.com/ibiscite/ibis/commit/99deba1eee3522817191a16b9bf4a6b3051d3c60)), closes [#1523](https://github.com/ibiscite/ibis/issues/1523)
* **design:** accent picker, welcome grid, source button and More ([#1499](https://github.com/ibiscite/ibis/issues/1499)) ([a87cad3](https://github.com/ibiscite/ibis/commit/a87cad37e56a0881da625e3fb5411aac1e9f8f85))
* **design:** make the repository the design source of truth ([#1464](https://github.com/ibiscite/ibis/issues/1464)) ([8bf2c21](https://github.com/ibiscite/ibis/commit/8bf2c21e2af223c1fc50b43ac433ec8b279a9c49))
* **design:** steady picker, one-line shelf, and simpler Settings ([#1485](https://github.com/ibiscite/ibis/issues/1485)) ([9ee6498](https://github.com/ibiscite/ibis/commit/9ee64985aa47fcaf3a4b5c205bfa0f9fe662ded6))
* keep Overleaf downloads inside Overleaf's terms ([#1510](https://github.com/ibiscite/ibis/issues/1510)) ([77d93d6](https://github.com/ibiscite/ibis/commit/77d93d67bd468f427a31ebb572f1b4fb262950ab))
* plan Overleaf-only bibliographies for 0.4 ([#1507](https://github.com/ibiscite/ibis/issues/1507)) ([c6b9a87](https://github.com/ibiscite/ibis/commit/c6b9a8776c236d795f79f6741677cb011d1aac69))
* plan RIS files and LibreOffice live citations for 0.4 ([#1514](https://github.com/ibiscite/ibis/issues/1514)) ([947feb7](https://github.com/ibiscite/ibis/commit/947feb7bf0f50b6d2ad40fad4b6567bcb2646e28))
* record engineering check lessons ([#1451](https://github.com/ibiscite/ibis/issues/1451)) ([65e876a](https://github.com/ibiscite/ibis/commit/65e876a0ae403ab9699c436629d43adb220524b6))
* record the approved source workflows ([#1521](https://github.com/ibiscite/ibis/issues/1521)) ([2ccdbcf](https://github.com/ibiscite/ibis/commit/2ccdbcf05944921a261662865623c47ccaedfe12)), closes [#1516](https://github.com/ibiscite/ibis/issues/1516)
* state what parity really covers ([#1528](https://github.com/ibiscite/ibis/issues/1528)) ([383d8fb](https://github.com/ibiscite/ibis/commit/383d8fb7f45a0c8a9db0734bc19e5911f4d4840f))
* tighten RIS, ODF Scan and unknown-app wording in the roadmap ([#1518](https://github.com/ibiscite/ibis/issues/1518)) ([87cf58e](https://github.com/ibiscite/ibis/commit/87cf58ee3e1073c901ba84a6f65a5277f9990901))

## [0.2.1](https://github.com/ibiscite/ibis/compare/v0.2.0...v0.2.1) (2026-10-29)


### Features

* **desktop:** add pages and narrative or author-omitted forms ([#1394](https://github.com/ibiscite/ibis/issues/1394)) ([160775d](https://github.com/ibiscite/ibis/commit/160775da9d7b2c0363e614ab7a46552749a4e5ca))
* **desktop:** drag Ibis into the macOS permission list ([#1400](https://github.com/ibiscite/ibis/issues/1400)) ([92a071e](https://github.com/ibiscite/ibis/commit/92a071e55e9362301c509b5ce75be1e1df2de78e))
* **desktop:** Enter does what the footer says ([#1401](https://github.com/ibiscite/ibis/issues/1401)) ([cc3a1dc](https://github.com/ibiscite/ibis/commit/cc3a1dcff7f9bf718be1eb666b08ca83f15c9e00))
* **desktop:** keep the prepared citation through the permission detour ([#1392](https://github.com/ibiscite/ibis/issues/1392)) ([267e97b](https://github.com/ibiscite/ibis/commit/267e97bc522faf45e0be0214883b459aba2a9c77))
* **desktop:** open Ibis on Wayland through the GlobalShortcuts portal ([#1402](https://github.com/ibiscite/ibis/issues/1402)) ([dcabc60](https://github.com/ibiscite/ibis/commit/dcabc60358f57c97fc6e883b43cd04409098c978))
* **desktop:** the first paste in a browser asks for the output once ([#1393](https://github.com/ibiscite/ibis/issues/1393)) ([1502411](https://github.com/ibiscite/ibis/commit/1502411ef0f498cc492dfea74090fc4dcbd5c553))
* **desktop:** try Ibis with sample references ([#1405](https://github.com/ibiscite/ibis/issues/1405)) ([799a248](https://github.com/ibiscite/ibis/commit/799a248ddd7b8ff5ac24d4e8eca356999c8b820c))


### Bug Fixes

* **desktop:** a stale paste notice can no longer consume a newer copy ([#1403](https://github.com/ibiscite/ibis/issues/1403)) ([d60c832](https://github.com/ibiscite/ibis/commit/d60c83288db72db8fc696cd90e3b029a9230c33f))
* **desktop:** keep keys typed right after the shortcut on Linux ([#1358](https://github.com/ibiscite/ibis/issues/1358)) ([1b7975c](https://github.com/ibiscite/ibis/commit/1b7975ca422b7ba11c110b10fcaca0b2c6290706))
* **desktop:** read pages in picker search the way the engine does ([#1404](https://github.com/ibiscite/ibis/issues/1404)) ([114a833](https://github.com/ibiscite/ibis/commit/114a83399be49a71c940cc53138fba5f1d1706de))
* **desktop:** refuse picker chords as the opening shortcut ([#1396](https://github.com/ibiscite/ibis/issues/1396)) ([728ef29](https://github.com/ibiscite/ibis/commit/728ef2934efea23b03f1f1b2282682e9087b70ae))
* **desktop:** restore canonical locators with current consumers ([#1424](https://github.com/ibiscite/ibis/issues/1424)) ([2242696](https://github.com/ibiscite/ibis/commit/2242696687d697495c46e048b91acf785b62801b))


### Performance

* enforce speed and size budgets and cancel superseded previews ([#1397](https://github.com/ibiscite/ibis/issues/1397)) ([dfc3901](https://github.com/ibiscite/ibis/commit/dfc3901d02f3d36d418cba02f0c3514cf35c503c))


### Documentation

* plan human-like testing across apps, settings and people ([#1408](https://github.com/ibiscite/ibis/issues/1408)) ([b9073d3](https://github.com/ibiscite/ibis/commit/b9073d3fdec456c86b5cf5a19fa6e46a1b53ddbd))
* work by state ownership and write scenarios before code ([#1416](https://github.com/ibiscite/ibis/issues/1416)) ([b17e8ed](https://github.com/ibiscite/ibis/commit/b17e8ed87e109cc721bdcc4d8a0259bb0670002c))

## [0.2.0](https://github.com/ibiscite/ibis/compare/v0.1.1...v0.2.0) (2026-10-28)


### ⚠ BREAKING CHANGES

* Citation items and locators reject unknown JSON fields; empty locators are errors.

### Features

* accept complete citation intent through the cli ([#1060](https://github.com/ibiscite/ibis/issues/1060)) ([9c0f053](https://github.com/ibiscite/ibis/commit/9c0f05341c3dc45c70ebb5587a061a6cec88978a))
* add a copy tick, touch row press and soft link underlines ([#1058](https://github.com/ibiscite/ibis/issues/1058)) ([cc978ba](https://github.com/ibiscite/ibis/commit/cc978ba8e24b177daba8f4dcf4376c3e8a57dd7b))
* add an accessible interactive citation demo ([#1046](https://github.com/ibiscite/ibis/issues/1046)) ([ec79a2f](https://github.com/ibiscite/ibis/commit/ec79a2f5c089dfd509d789f7f78a5f730d5a723d))
* add controlled chip keyboard and removal behavior ([#826](https://github.com/ibiscite/ibis/issues/826)) ([f127375](https://github.com/ibiscite/ibis/commit/f12737555b6e93bd57b7f3faf5b4aab37d81437f))
* add ibis toggle for system keyboard shortcuts ([#1102](https://github.com/ibiscite/ibis/issues/1102)) ([56dd0af](https://github.com/ibiscite/ibis/commit/56dd0af2f2f7a85e0108461b9151a8fbaeb57b37))
* add privacy-preserving website search metadata ([#1051](https://github.com/ibiscite/ibis/issues/1051)) ([8ebc895](https://github.com/ibiscite/ibis/commit/8ebc895870ec03e998a174b13a49a4259938d2ff))
* add responsive website navigation and appearance controls ([#1045](https://github.com/ibiscite/ibis/issues/1045)) ([8f17be6](https://github.com/ibiscite/ibis/commit/8f17be6881235ac5a02828ed8893feeb0c98b744))
* add small website delights and tidy focus and drag ([#1054](https://github.com/ibiscite/ibis/issues/1054)) ([293b5e1](https://github.com/ibiscite/ibis/commit/293b5e153fa9978af3d512a842c52e4a571e545d))
* add the accessible toolbar menu foundation ([#589](https://github.com/ibiscite/ibis/issues/589)) ([0ff326d](https://github.com/ibiscite/ibis/commit/0ff326da8a4914c4c6ed97f96768536b7a2ad179))
* add the bounded global shortcuts portal client ([#924](https://github.com/ibiscite/ibis/issues/924)) ([138864b](https://github.com/ibiscite/ibis/commit/138864b6a64ba46da8aa43198134cb7c113d5845))
* add typed locators and safely expand citation outputs ([#1344](https://github.com/ibiscite/ibis/issues/1344)) ([d1ac112](https://github.com/ibiscite/ibis/commit/d1ac112cd27886921d0530c535a5e758a8844dcb))
* carry typed locators through search and copy ([#1061](https://github.com/ibiscite/ibis/issues/1061)) ([3918067](https://github.com/ibiscite/ibis/commit/39180670be82213893b00d366ca1d5a2a6c43e2d))
* **citations:** add natbib key output ([098876b](https://github.com/ibiscite/ibis/commit/098876b3bafde0732267a7cfc8e17d2a6eeaa13a))
* clarify empty result states and idle instructions ([#801](https://github.com/ibiscite/ibis/issues/801)) ([ad90d7f](https://github.com/ibiscite/ibis/commit/ad90d7fa348a58a92a0858d21cb27802595f48f8))
* **cli:** serve search and citations to AI agents over MCP ([#1296](https://github.com/ibiscite/ibis/issues/1296)) ([d2020a0](https://github.com/ibiscite/ibis/commit/d2020a094d4d72d68e8c330f830b575736f92f59))
* **cli:** speak to people and take per-key locators and affixes ([#1306](https://github.com/ibiscite/ibis/issues/1306)) ([eb4f447](https://github.com/ibiscite/ibis/commit/eb4f4472a25ed5e2baeaea3bcca758200e236366))
* close the website with Star and Share, and give sections a lead ([#1052](https://github.com/ibiscite/ibis/issues/1052)) ([b1b9ed1](https://github.com/ibiscite/ibis/commit/b1b9ed1a6b94795d92372ab823adf44d39028ccd))
* **core:** decide output and paste safety from the target app ([#1272](https://github.com/ibiscite/ibis/issues/1272)) ([fb62e77](https://github.com/ibiscite/ibis/commit/fb62e778648d2696564ad10e2187a7d158f465c8))
* **core:** define the shared engine contract ([#1212](https://github.com/ibiscite/ibis/issues/1212)) ([cbf8d42](https://github.com/ibiscite/ibis/commit/cbf8d429e9b88ed06931f2a60a1b3b6e2a0d0018))
* **core:** render key outputs from the shared citation contract ([#1213](https://github.com/ibiscite/ibis/issues/1213)) ([01f6553](https://github.com/ibiscite/ibis/commit/01f65532d433fd2eb2b3c81f50aec546174845fe))
* **csl:** format citations in the shared engine ([b31a118](https://github.com/ibiscite/ibis/commit/b31a11881d01752c2918a2f1523afdf098a0f133)), closes [#1198](https://github.com/ibiscite/ibis/issues/1198)
* define the website rhythm and chip system ([#1044](https://github.com/ibiscite/ibis/issues/1044)) ([53c49c7](https://github.com/ibiscite/ibis/commit/53c49c77ac854570387255d698a3b5eb413a0fa0))
* deliver macOS login reapproval beside the picker ([#982](https://github.com/ibiscite/ibis/issues/982)) ([7a3cc3e](https://github.com/ibiscite/ibis/commit/7a3cc3e0178b5d4e4ed7dae9584e8371be2cf749))
* derive picker radii and spacing from one geometry chain ([#702](https://github.com/ibiscite/ibis/issues/702)) ([4849d50](https://github.com/ibiscite/ibis/commit/4849d500ad87458ac1c097b2446a1f6572226be3)), closes [#576](https://github.com/ibiscite/ibis/issues/576)
* **desktop:** change the shortcut that opens Ibis from Settings ([#1355](https://github.com/ibiscite/ibis/issues/1355)) ([db57e03](https://github.com/ibiscite/ibis/commit/db57e03f3d74b70da8b890e926e8db227663564a))
* **desktop:** copy citations as text, HTML and RTF in one write ([#1328](https://github.com/ibiscite/ibis/issues/1328)) ([a2de35a](https://github.com/ibiscite/ibis/commit/a2de35a8bb6f033d4dd389af3382ab09696e5b25))
* **desktop:** guide macOS paste permission in a new Settings window ([#1309](https://github.com/ibiscite/ibis/issues/1309)) ([180f0a0](https://github.com/ibiscite/ibis/commit/180f0a0ccfd0f015e849447d32a9f43b731bd3e3))
* **desktop:** one shared scroll area with native bars and edge fade ([#1081](https://github.com/ibiscite/ibis/issues/1081)) ([eed1cb0](https://github.com/ibiscite/ibis/commit/eed1cb084dd32870a367628006317bd5912b1fb6))
* **desktop:** paste into the app the picker was opened from on macOS ([#1277](https://github.com/ibiscite/ibis/issues/1277)) ([bd9a157](https://github.com/ibiscite/ibis/commit/bd9a1570590f468272debd0ac76455c5f4c8feb1))
* **desktop:** paste into the app the picker was opened from on Windows ([#1349](https://github.com/ibiscite/ibis/issues/1349)) ([2ff1413](https://github.com/ibiscite/ibis/commit/2ff14134861630a473cc60b799e5adf138bd247f))
* **desktop:** read Zotero through the shared engine ([9ff4eee](https://github.com/ibiscite/ibis/commit/9ff4eee26adf0f793899c0fc03df2f62935c104a))
* **desktop:** remember output per app and offer a one-copy override ([cc0497d](https://github.com/ibiscite/ibis/commit/cc0497d4f03739735ac1541f07783d55678b7c2d)), closes [#1202](https://github.com/ibiscite/ibis/issues/1202)
* **desktop:** use the canonical engine for file picker citations ([2500831](https://github.com/ibiscite/ibis/commit/250083154036f5276e9cc7618dbdb0bc6c2e914b))
* discover configured Zotero data directories ([#1063](https://github.com/ibiscite/ibis/issues/1063)) ([525d7ad](https://github.com/ibiscite/ibis/commit/525d7ad247b412d02fab018f124c03a4c904bf52))
* drain shortcut portal signals during consent ([#966](https://github.com/ibiscite/ibis/issues/966)) ([22c52ce](https://github.com/ibiscite/ibis/commit/22c52ceea8c2c0c4eeef196b901315b407017f44))
* **engine:** drive file CLI through typed methods ([979047b](https://github.com/ibiscite/ibis/commit/979047b89985b2b1a6c2c6530c5cd0712c2b57ce)), closes [#1199](https://github.com/ibiscite/ibis/issues/1199)
* **engine:** expose formatted citations through the cli ([ebbc381](https://github.com/ibiscite/ibis/commit/ebbc3810c6f57500fa4924ca83746a1028a939af)), closes [#1223](https://github.com/ibiscite/ibis/issues/1223)
* expose citation key preview ownership ([#1032](https://github.com/ibiscite/ibis/issues/1032)) ([db01cad](https://github.com/ibiscite/ibis/commit/db01cad833d97dc14a20f6ae1fc9c694ae05d498))
* find a reference by pasting its DOI, ISBN, PubMed or arXiv ID ([#448](https://github.com/ibiscite/ibis/issues/448)) ([ac74032](https://github.com/ibiscite/ibis/commit/ac7403259061ff7e36842eec0910b8d85ef83ea7)), closes [#358](https://github.com/ibiscite/ibis/issues/358)
* first run, setup and recovery as choice screens ([#1071](https://github.com/ibiscite/ibis/issues/1071)) ([fd06046](https://github.com/ibiscite/ibis/commit/fd06046c37f1ff411d909de53a239d338d0c7151))
* follow the design for the picker header and per-platform looks ([#499](https://github.com/ibiscite/ibis/issues/499)) ([6802de6](https://github.com/ibiscite/ibis/commit/6802de6ac0d08ade68553fdd52a213a4424cb7bf))
* give the macOS picker the agreed glass look ([#528](https://github.com/ibiscite/ibis/issues/528)) ([076c38c](https://github.com/ibiscite/ibis/commit/076c38c7a196d3c842bd94b241f9a8d033c76a0f))
* introduce the canonical public website page ([#1021](https://github.com/ibiscite/ibis/issues/1021)) ([821e72f](https://github.com/ibiscite/ibis/commit/821e72f5482a350b4d0fd9594f07c8143b2a3b72))
* keep all brand artwork in sync ([#1001](https://github.com/ibiscite/ibis/issues/1001)) ([a937df3](https://github.com/ibiscite/ibis/commit/a937df37a2ad1d217386e6fa30d8a54d7ca6fca4))
* keep the quick picker out of the taskbar, select rows by pointer, and guard full-screen apps ([#506](https://github.com/ibiscite/ibis/issues/506)) ([af5b53c](https://github.com/ibiscite/ibis/commit/af5b53cdcabc41a5b0719503bfa0cde1a0222cfe))
* lead result rows with a type tile that adds and removes ([#540](https://github.com/ibiscite/ibis/issues/540)) ([adff0e7](https://github.com/ibiscite/ibis/commit/adff0e7bf7773546472cec0fd2a767193ff12a13))
* let people show the Ibis mark in search ([#1076](https://github.com/ibiscite/ibis/issues/1076)) ([1170241](https://github.com/ibiscite/ibis/commit/1170241da957a26384988ef6d41c4ad60c828d1e)), closes [#1075](https://github.com/ibiscite/ibis/issues/1075)
* move keep-open controls to More and the footer ([#819](https://github.com/ibiscite/ibis/issues/819)) ([2015ba3](https://github.com/ibiscite/ibis/commit/2015ba343f1179d303ba9b452ab4d099279d96b3))
* name starting at login in each system's own words ([#734](https://github.com/ibiscite/ibis/issues/734)) ([d5911b9](https://github.com/ibiscite/ibis/commit/d5911b97150d4a72ca6939d3b1a2f8a3447b869a))
* offer choices for empty and missing libraries ([#1188](https://github.com/ibiscite/ibis/issues/1188)) ([989ca5e](https://github.com/ibiscite/ibis/commit/989ca5e77b340912bba14ff7a5ac3b8f86aa7033))
* offer to start Ibis when the user logs in ([#530](https://github.com/ibiscite/ibis/issues/530)) ([d6c574b](https://github.com/ibiscite/ibis/commit/d6c574b14f9f4310479ba8dfd66edec2fe8c5721))
* polish the website header, buttons and phone demo row ([#1056](https://github.com/ibiscite/ibis/issues/1056)) ([b2ecd6a](https://github.com/ibiscite/ibis/commit/b2ecd6a22bf9787163af23355298c2d3c64c2093))
* prepare bounded shortcut suggestions ([#805](https://github.com/ibiscite/ibis/issues/805)) ([58d5523](https://github.com/ibiscite/ibis/commit/58d5523207b7297bb3854bace23755b972f18536))
* preview key citations without copying ([#807](https://github.com/ibiscite/ibis/issues/807)) ([84e29ae](https://github.com/ibiscite/ibis/commit/84e29ae25f03058467ea55cf151f3a65601e7f7f))
* quiet dividers, filled key caps and one search underline ([#710](https://github.com/ibiscite/ibis/issues/710)) ([74a307e](https://github.com/ibiscite/ibis/commit/74a307ec31caeb0c0ffd6daab94cb7ee3710b626)), closes [#703](https://github.com/ibiscite/ibis/issues/703)
* **release:** ship the ibis command line for every system ([#1267](https://github.com/ibiscite/ibis/issues/1267)) ([82539af](https://github.com/ibiscite/ibis/commit/82539af12b01361c24a0eead30b9964f7cc1050a))
* replace scaffold app icons with the B/G1 ibis ([#658](https://github.com/ibiscite/ibis/issues/658)) ([18dc189](https://github.com/ibiscite/ibis/commit/18dc189d654a6587f903dfd331d6d27853bf4de3))
* replace the picker format selector with a toolbar menu ([#728](https://github.com/ibiscite/ibis/issues/728)) ([a200f2a](https://github.com/ibiscite/ibis/commit/a200f2a010bbb48bccd14b1d825e6cc988002d80))
* restore controlled chip keyboard and removal behavior ([#846](https://github.com/ibiscite/ibis/issues/846)) ([e4eb57b](https://github.com/ibiscite/ibis/commit/e4eb57b2a2793de05bb3a9b3c38c18094c0510cb))
* retain ownership in formatted citation previews ([#1036](https://github.com/ibiscite/ibis/issues/1036)) ([5c79261](https://github.com/ibiscite/ibis/commit/5c792618b9b5646ccd1f9492490905172d078ffa))
* retain the kind of a Zotero best attachment in core ([#624](https://github.com/ibiscite/ibis/issues/624)) ([dcbf474](https://github.com/ibiscite/ibis/commit/dcbf47449a17d95d6281a20ba70320aff6e748ef))
* say Copied after the picker hides, and copy on row click ([#517](https://github.com/ibiscite/ibis/issues/517)) ([d2c3b6f](https://github.com/ibiscite/ibis/commit/d2c3b6fdca4c4782d344566cf31ef794b0cf84fb))
* say what Enter does, list every key, and offer next steps on no match ([#500](https://github.com/ibiscite/ibis/issues/500)) ([e6c7133](https://github.com/ibiscite/ibis/commit/e6c713396ec2f4caca400f589742b14099214e1e))
* scope searches to loaded library sources ([#586](https://github.com/ibiscite/ibis/issues/586)) ([8398895](https://github.com/ibiscite/ibis/commit/8398895a651a96ad39e720c9f0a415a152112a14))
* **search:** cite pasted lists in order ([#1334](https://github.com/ibiscite/ibis/issues/1334)) ([aa22c25](https://github.com/ibiscite/ibis/commit/aa22c259a970dfa5c716467b34e57583aedfa91e))
* **search:** find other spellings and give closest matches ([#1316](https://github.com/ibiscite/ibis/issues/1316)) ([38b8da3](https://github.com/ibiscite/ibis/commit/38b8da3987795aefffd66d0bfb93fa5c0a11c5e6))
* **search:** forgive one typo, read field hints, rank by ordered rules ([#1301](https://github.com/ibiscite/ibis/issues/1301)) ([0e94055](https://github.com/ibiscite/ibis/commit/0e94055ced3b369975cbeb37c02f56b6e1d61f47))
* select rows with a full accent fill and hide the key (C4) ([#1069](https://github.com/ibiscite/ibis/issues/1069)) ([9d22534](https://github.com/ibiscite/ibis/commit/9d225342e24dfe1ecd2ab69e73b422c6a96b6e97))
* show footer hints as the action first, then its keys ([#784](https://github.com/ibiscite/ibis/issues/784)) ([85c6732](https://github.com/ibiscite/ibis/commit/85c6732e8b6e476464a02301e4b5715947e48b6a))
* show progress during agreed update downloads ([#1002](https://github.com/ibiscite/ibis/issues/1002)) ([69c4cc1](https://github.com/ibiscite/ibis/commit/69c4cc1865285b9c031f6c6a355d785b4cc0dccb))
* show what Enter pastes on a citation shelf above the footer ([#816](https://github.com/ibiscite/ibis/issues/816)) ([1f7b48f](https://github.com/ibiscite/ibis/commit/1f7b48f31acbe66b3616d6a34d52d9ed77626406))
* show where the library comes from and when it was last updated ([#531](https://github.com/ibiscite/ibis/issues/531)) ([a3d93fe](https://github.com/ibiscite/ibis/commit/a3d93fea333cf7c84f50c88957b4e87d33395dd6))
* sign Why with the key alone and steady the touch demo ([#1057](https://github.com/ibiscite/ibis/issues/1057)) ([7a9a909](https://github.com/ibiscite/ibis/commit/7a9a9094998ecd57300d6355bfdef8eec3b15b9f))
* size the picker to its content ([#1073](https://github.com/ibiscite/ibis/issues/1073)) ([63bbadb](https://github.com/ibiscite/ibis/commit/63bbadbbe09b2ee40534dc37b2ae8a87d87bdc08))
* **sources:** load files into engine snapshots ([c8709a1](https://github.com/ibiscite/ibis/commit/c8709a114c17d0bb7e0d992b5bef6d65171e77ec)), closes [#1194](https://github.com/ibiscite/ibis/issues/1194)
* **sources:** map neutral Zotero items to CSL ([#1220](https://github.com/ibiscite/ibis/issues/1220)) ([704e2dc](https://github.com/ibiscite/ibis/commit/704e2dcd8d82ceb98944516ab159299265e554c5)), closes [#1195](https://github.com/ibiscite/ibis/issues/1195)
* tell similar result rows apart by container and type ([#502](https://github.com/ibiscite/ibis/issues/502)) ([395eccc](https://github.com/ibiscite/ibis/commit/395eccca2d7ac1aba3c54aaecea62754ca1bf0ce))
* toggle and remember citation output ([#852](https://github.com/ibiscite/ibis/issues/852)) ([53d6d46](https://github.com/ibiscite/ibis/commit/53d6d463215461861ae99f78b5233520ea805a4f))
* use checked acrylic on supported windows ([#1009](https://github.com/ibiscite/ibis/issues/1009)) ([3fc6076](https://github.com/ibiscite/ibis/commit/3fc607606af83344bb5639006bd803b83e181512))
* use Fluent and Adwaita type and neutrals, spacing on a 4 px grid ([#717](https://github.com/ibiscite/ibis/issues/717)) ([68262f9](https://github.com/ibiscite/ibis/commit/68262f9fe724d915f57397371f08561d4f35b74e)), closes [#712](https://github.com/ibiscite/ibis/issues/712)
* use liquid glass on supported macos ([#1013](https://github.com/ibiscite/ibis/issues/1013)) ([188eef9](https://github.com/ibiscite/ibis/commit/188eef9f32c0672f574c37f3bdfbfe9c90bfb57a))
* use the permanent Ibis app identity ([#1187](https://github.com/ibiscite/ibis/issues/1187)) ([0628c9a](https://github.com/ibiscite/ibis/commit/0628c9ad69f961a325ef0e435db01a103ede128f))
* **zotero:** read Better BibTeX keys from a closed Zotero ([#1274](https://github.com/ibiscite/ibis/issues/1274)) ([7fa00d4](https://github.com/ibiscite/ibis/commit/7fa00d4e224e377f45c0b14dedc2dabb6f81faf3))
* **zotero:** read Better BibTeX keys outside Zotero's key field ([#1270](https://github.com/ibiscite/ibis/issues/1270)) ([814e689](https://github.com/ibiscite/ibis/commit/814e6894f3b9c611ad0edb532779dd9d683e0f0d))
* **zotero:** read Better BibTeX keys while Zotero runs or is closed ([#1283](https://github.com/ibiscite/ibis/issues/1283)) ([9f8238a](https://github.com/ibiscite/ibis/commit/9f8238a071c8fb9058cc98a13bbe91eb07728cb6))
* **zotero:** read chosen group libraries through the engine and CLI ([#1295](https://github.com/ibiscite/ibis/issues/1295)) ([46fd780](https://github.com/ibiscite/ibis/commit/46fd7800fca77e56eaeba02063ff25ee31d741c0))
* **zotero:** read closed libraries through private copies ([71a1993](https://github.com/ibiscite/ibis/commit/71a1993b44f367a1953293aacaf9523cfd09479e)), closes [#1196](https://github.com/ibiscite/ibis/issues/1196)
* **zotero:** read live and closed libraries through the engine ([1ebb44d](https://github.com/ibiscite/ibis/commit/1ebb44dcb4b4eb4d5a166bc71c987aee9e83e36c))


### Bug Fixes

* add a website 404 page and keep previews out of search ([#1050](https://github.com/ibiscite/ibis/issues/1050)) ([401b93f](https://github.com/ibiscite/ibis/commit/401b93f9b60a77fbc8acad99fe6a0d6e9eacf282))
* align picker menus with canvas decisions ([#1019](https://github.com/ibiscite/ibis/issues/1019)) ([53d9d3e](https://github.com/ibiscite/ibis/commit/53d9d3ebd736aa12e452494b2526c5ba01c2171d))
* align picker radii with Canvas C15 ([#1011](https://github.com/ibiscite/ibis/issues/1011)) ([59e7f68](https://github.com/ibiscite/ibis/commit/59e7f68ad33b479ce99aa66c745ccfba4092140a))
* align picker tile and title columns ([#1007](https://github.com/ibiscite/ibis/issues/1007)) ([849a8ce](https://github.com/ibiscite/ibis/commit/849a8cefc88e3be1c34f3d630cfb2c58bb12bba6))
* align platform shape and overlay tokens ([#849](https://github.com/ibiscite/ibis/issues/849)) ([5c62704](https://github.com/ibiscite/ibis/commit/5c627045238488c7e6f0cfbd1f05f69458cbff2d))
* attach macOS update consent to the picker ([#979](https://github.com/ibiscite/ibis/issues/979)) ([ccfc7eb](https://github.com/ibiscite/ibis/commit/ccfc7eb089922dfc585ed4367ef715f4a244c57c))
* bind picker actions to the displayed library snapshot ([#598](https://github.com/ibiscite/ibis/issues/598)) ([1f0465d](https://github.com/ibiscite/ibis/commit/1f0465d7e56d79224bdcfbd2721ece2b2ed679f0))
* bind updater signatures to their advertised version ([#927](https://github.com/ibiscite/ibis/issues/927)) ([9b15239](https://github.com/ibiscite/ibis/commit/9b15239cdc6141912a7f6492b71557330f1b1def))
* bound aggregate Zotero reads across libraries ([#1065](https://github.com/ibiscite/ibis/issues/1065)) ([1e82113](https://github.com/ibiscite/ibis/commit/1e821136124aca74a8d4c0af069bc54a4136b38e))
* bound stalled update manifest checks ([#635](https://github.com/ibiscite/ibis/issues/635)) ([3a25012](https://github.com/ibiscite/ibis/commit/3a25012580da185589322fb6a5d9a7289831ea0c))
* bound update downloads and release busy state on exit ([#1160](https://github.com/ibiscite/ibis/issues/1160)) ([141e726](https://github.com/ibiscite/ibis/commit/141e726cd834d7968827746b79f06095f31dbd7e))
* bridge the macos system accent into shared roles ([#909](https://github.com/ibiscite/ibis/issues/909)) ([c550baa](https://github.com/ibiscite/ibis/commit/c550baa0f9913033a7fd3260e2475c6c87dfbea2))
* cancel pending row copies when the format changes ([#596](https://github.com/ibiscite/ibis/issues/596)) ([950f384](https://github.com/ibiscite/ibis/commit/950f38426ac81eb1c9f942c0e984fe3654dfe678))
* centre the year in each result row ([#912](https://github.com/ibiscite/ibis/issues/912)) ([b69eac7](https://github.com/ibiscite/ibis/commit/b69eac70d599ef7c28fc6449a32af3616fd99426))
* **citation:** preserve literal affixes and locators ([#1219](https://github.com/ibiscite/ibis/issues/1219)) ([82b3991](https://github.com/ibiscite/ibis/commit/82b3991de0031e953b6c20b0bb677f30a1f2570f))
* **citations:** keep suffix-only postnotes literal ([0d3e2c7](https://github.com/ibiscite/ibis/commit/0d3e2c7741660967ba6d751dbc79d635faf17adc)), closes [#1233](https://github.com/ibiscite/ibis/issues/1233)
* clarify first-run library and writing choices ([#822](https://github.com/ibiscite/ibis/issues/822)) ([6993a2c](https://github.com/ibiscite/ibis/commit/6993a2cc9f2b4077cfa557197872b96da2e0c937))
* **cli:** keep source flags from both positions and warn for old BBT ([#1332](https://github.com/ibiscite/ibis/issues/1332)) ([8a797d1](https://github.com/ibiscite/ibis/commit/8a797d134ca075dd158b14e2817a1a64a7ab263c))
* coalesce library imports and cancel stale loads ([#1157](https://github.com/ibiscite/ibis/issues/1157)) ([149930e](https://github.com/ibiscite/ibis/commit/149930ead8355e83829fb97497d4f8fe7077a062))
* coalesce repeated search terms and poll cancellation ([#937](https://github.com/ibiscite/ibis/issues/937)) ([32ab3a0](https://github.com/ibiscite/ibis/commit/32ab3a0f3dfb4edb4332c3775eb43396289e4ec2))
* compare the file-size ratchet with main, not an exact baseline ([#1172](https://github.com/ibiscite/ibis/issues/1172)) ([0f05f1a](https://github.com/ibiscite/ibis/commit/0f05f1aff48e44b92f86321be8d8eaec85fb1fb3))
* contain large citation selections inside the picker ([#644](https://github.com/ibiscite/ibis/issues/644)) ([878aecc](https://github.com/ibiscite/ibis/commit/878aecc0766845aee4259fe516ad3b23c12de830))
* copy the IEEE reference entry instead of a number that cannot match ([#1154](https://github.com/ibiscite/ibis/issues/1154)) ([2726368](https://github.com/ibiscite/ibis/commit/2726368902fc1c8d09fe8baf83da70c120b83bfc))
* **core:** refuse to cite a key that another record shares ([#1118](https://github.com/ibiscite/ibis/issues/1118)) ([aa20906](https://github.com/ibiscite/ibis/commit/aa20906977fd86aa9b0023d4514f632bd6f079a2))
* correct macOS first-launch instructions ([#836](https://github.com/ibiscite/ibis/issues/836)) ([4b3c06a](https://github.com/ibiscite/ibis/commit/4b3c06a02a216b7c081e7b6bdbd1e4f7dd2f9816))
* **csl:** drop edge line breaks; cite authors despite truncated editors ([#1279](https://github.com/ibiscite/ibis/issues/1279)) ([aab4cc4](https://github.com/ibiscite/ibis/commit/aab4cc4976f627aff83c8a2364d7ec5b31b69086))
* **csl:** preserve valid citations across formatter requests ([1c3554c](https://github.com/ibiscite/ibis/commit/1c3554c43eaf5438a31399c04ce4c349390ee0eb)), closes [#1235](https://github.com/ibiscite/ibis/issues/1235) [#1228](https://github.com/ibiscite/ibis/issues/1228) [#1229](https://github.com/ibiscite/ibis/issues/1229)
* **csl:** refuse unsupported truncated name lists ([cf703cc](https://github.com/ibiscite/ibis/commit/cf703cc6bac7da4a4da28c394e0c5ffe77edf1c1)), closes [#1232](https://github.com/ibiscite/ibis/issues/1232)
* **csl:** refuse year-only when the year is not printed ([#1353](https://github.com/ibiscite/ibis/issues/1353)) ([c23b0a6](https://github.com/ibiscite/ibis/commit/c23b0a6599fe70f6317e8e535876b286f1279cb4))
* decide library errors from typed values, not their wording ([#729](https://github.com/ibiscite/ibis/issues/729)) ([c97b93a](https://github.com/ibiscite/ibis/commit/c97b93a7aa82cf8f11cf245091ca3a5394ab7cc7))
* decode native helper output in the caller thread ([#629](https://github.com/ibiscite/ibis/issues/629)) ([cf77b8c](https://github.com/ibiscite/ibis/commit/cf77b8c86545c6e2d0436e1c85fc943e812b0ad3))
* derive tray warnings from library provenance ([#907](https://github.com/ibiscite/ibis/issues/907)) ([0368aeb](https://github.com/ibiscite/ibis/commit/0368aeb4cbe230e325aa4c13cb15fbf49c070c67))
* describe filtered picker suggestions to assistive technology ([#485](https://github.com/ibiscite/ibis/issues/485)) ([094ec57](https://github.com/ibiscite/ibis/commit/094ec573d8b212819002430459bdd75dd946ca9a))
* **desktop:** an update offer never opens the picker by itself ([#1362](https://github.com/ibiscite/ibis/issues/1362)) ([f5c7017](https://github.com/ibiscite/ibis/commit/f5c70175fd094bb110b955c31de345695a27aef4))
* **desktop:** describe today's Ibis, open CSL-JSON, show closest matches ([#1359](https://github.com/ibiscite/ibis/issues/1359)) ([3107049](https://github.com/ibiscite/ibis/commit/3107049f6015dbaf01cd5c71b57f23db425c2e0e))
* **desktop:** Enter waits for the citation preview instead of refusing ([#1093](https://github.com/ibiscite/ibis/issues/1093)) ([916ae2d](https://github.com/ibiscite/ibis/commit/916ae2df9bbbca373aa0e186006cb21b913db3e8)), closes [#1087](https://github.com/ibiscite/ibis/issues/1087)
* **desktop:** footer dot at the edge, shared close glyph, no menu halo ([#1078](https://github.com/ibiscite/ibis/issues/1078)) ([adaf27f](https://github.com/ibiscite/ibis/commit/adaf27f090f73ce148de46486143f6b4ac2fcbc5))
* **desktop:** hover only tints a row; a click selects it ([#1097](https://github.com/ibiscite/ibis/issues/1097)) ([1d8d25c](https://github.com/ibiscite/ibis/commit/1d8d25c325c9b61930ab7882b000c8e625d41e92)), closes [#1026](https://github.com/ibiscite/ibis/issues/1026)
* **desktop:** keep a clicked row from being scrolled by a late effect ([#1179](https://github.com/ibiscite/ibis/issues/1179)) ([faffc91](https://github.com/ibiscite/ibis/commit/faffc913851eefffd394072b72795a48287af892))
* **desktop:** keep library status true across reloads and engine events ([#1333](https://github.com/ibiscite/ibis/issues/1333)) ([a713561](https://github.com/ibiscite/ibis/commit/a713561b5f6ea9735d8f5da838d6e1aefa179de7))
* **desktop:** keep the revision when a reread brings equal references ([#1111](https://github.com/ibiscite/ibis/issues/1111)) ([5fad29b](https://github.com/ibiscite/ibis/commit/5fad29b5845fc79fcfa1508c9bb8986277a59edd))
* **desktop:** make the Settings window fill and scroll like macOS ([#1356](https://github.com/ibiscite/ibis/issues/1356)) ([7c31191](https://github.com/ibiscite/ibis/commit/7c3119112b30dd6906006991c9918f93844644cb))
* **desktop:** menus fit the footer, native checks, grouped shortcuts ([#1072](https://github.com/ibiscite/ibis/issues/1072)) ([d5c46e1](https://github.com/ibiscite/ibis/commit/d5c46e10ba3b8efb33b97664f13b0dbd5f57b083))
* **desktop:** move a macOS shortcut letter to the key that types it ([#1146](https://github.com/ibiscite/ibis/issues/1146)) ([de4b3b6](https://github.com/ibiscite/ibis/commit/de4b3b621b1b981d887e7aaa0096a59e55757a82))
* **desktop:** never paste into a password field on macOS ([#1360](https://github.com/ibiscite/ibis/issues/1360)) ([5e90e0c](https://github.com/ibiscite/ibis/commit/5e90e0c722b60c053ff058be5fc93752ee8b6aa0))
* **desktop:** offer update controls in More on every desktop ([#1155](https://github.com/ibiscite/ibis/issues/1155)) ([d6650c0](https://github.com/ibiscite/ibis/commit/d6650c0cd287459924a1fbe4632408032ca4237b))
* **desktop:** preserve citation notices and refusal explanations ([ab9e6b2](https://github.com/ibiscite/ibis/commit/ab9e6b234eca164f86c3fbe6e70c0f08fa09be6b))
* **desktop:** preserve Settings choices and wrap narrow controls ([#1340](https://github.com/ibiscite/ibis/issues/1340)) ([9db037c](https://github.com/ibiscite/ibis/commit/9db037ca274391c22e148cbe11aa6eac54821fc5))
* **desktop:** restore selected Zotero group libraries ([#1346](https://github.com/ibiscite/ibis/issues/1346)) ([3bf2b5b](https://github.com/ibiscite/ibis/commit/3bf2b5b2861db8301508b0a832dac2977867ceef))
* **desktop:** use the macOS picker design on every system ([427c8fd](https://github.com/ibiscite/ibis/commit/427c8fdb47f04697a701320a85de20fb3822252e))
* **desktop:** veil the macOS picker glass so the desktop never shows through ([#1321](https://github.com/ibiscite/ibis/issues/1321)) ([4def8c5](https://github.com/ibiscite/ibis/commit/4def8c590920ca2a8e8498aeb2ee53663e0e986b))
* draw selection as a fill and focus rings for the keyboard only ([#535](https://github.com/ibiscite/ibis/issues/535)) ([1cc9bf0](https://github.com/ibiscite/ibis/commit/1cc9bf0e730a9666288b5fc9627c9956a4bff7c2))
* end portal sessions when their owner changes ([#980](https://github.com/ibiscite/ibis/issues/980)) ([7f9af72](https://github.com/ibiscite/ibis/commit/7f9af72904e21e7460e27951a96a7daeef403acb))
* explain website features in plain language ([#1047](https://github.com/ibiscite/ibis/issues/1047)) ([e01c64f](https://github.com/ibiscite/ibis/commit/e01c64f3bab506f319529083d0fb5bfcd13d731a))
* fit footer actions before wrapping ([#870](https://github.com/ibiscite/ibis/issues/870)) ([74f61b9](https://github.com/ibiscite/ibis/commit/74f61b94e3184b99dfb380d69757a87c219a50b4))
* flush settings before replacing them and keep unknown fields ([#694](https://github.com/ibiscite/ibis/issues/694)) ([c0e82ec](https://github.com/ibiscite/ibis/commit/c0e82ecec326df19f782d2d0ebeade1771bba87d)), closes [#678](https://github.com/ibiscite/ibis/issues/678)
* generate neutral website colours from the brand source ([#1043](https://github.com/ibiscite/ibis/issues/1043)) ([6008fad](https://github.com/ibiscite/ibis/commit/6008fad7d2051c1ef26731e70ecb4e3c83ebff84))
* give the release pull request CI through the release app ([#1100](https://github.com/ibiscite/ibis/issues/1100)) ([bcffcc8](https://github.com/ibiscite/ibis/commit/bcffcc85d0583b73298e82df33d25b4fc48cc9ee))
* guard Windows update offer activation by capability ([#657](https://github.com/ibiscite/ibis/issues/657)) ([0303b8b](https://github.com/ibiscite/ibis/commit/0303b8bb23085a28f963277cfe39976dca279015))
* identify failing Windows snapshot provider operations ([#662](https://github.com/ibiscite/ibis/issues/662)) ([e0789c5](https://github.com/ibiscite/ibis/commit/e0789c5a9d99295d6aa374d4837933a77204c083))
* identify invalid Zotero settings list entries ([#488](https://github.com/ibiscite/ibis/issues/488)) ([bb39553](https://github.com/ibiscite/ibis/commit/bb3955343e117e79b830b078fe215b45654360e2))
* include the year in older library check dates ([#879](https://github.com/ibiscite/ibis/issues/879)) ([9f34a69](https://github.com/ibiscite/ibis/commit/9f34a69a30aef77fee4f1da5687d1ce349d65bea))
* isolate English picker phrases in RTL layouts ([#928](https://github.com/ibiscite/ibis/issues/928)) ([96badfb](https://github.com/ibiscite/ibis/commit/96badfbb6bb3ef3180dd8cd6426dbf48c790bb6a))
* keep a neutral pin in the header ([#891](https://github.com/ibiscite/ibis/issues/891)) ([317bfb7](https://github.com/ibiscite/ibis/commit/317bfb7e942382ee74200bee73b60282c4e61397))
* keep appearance diagnostics from interrupting recovery ([#851](https://github.com/ibiscite/ibis/issues/851)) ([13cd81b](https://github.com/ibiscite/ibis/commit/13cd81beca97eb720f9614cd1ab16c0d5f53ee05))
* keep breathing room around a wrapped picker footer ([#730](https://github.com/ibiscite/ibis/issues/730)) ([a9daa48](https://github.com/ibiscite/ibis/commit/a9daa48447a7aa1acc5b22bc057eec93824b6587))
* keep corner diagnostics from interrupting recovery ([#862](https://github.com/ibiscite/ibis/issues/862)) ([4e232b7](https://github.com/ibiscite/ibis/commit/4e232b78339727a8d486e2c8c26b1e17ccf01b30))
* keep feedback browser diagnostics private ([#558](https://github.com/ibiscite/ibis/issues/558)) ([8a40837](https://github.com/ibiscite/ibis/commit/8a40837a838cd76abfb00bf1ddb022cb4806cfce))
* keep folded footer hints at their intrinsic width ([#877](https://github.com/ibiscite/ibis/issues/877)) ([e5c2975](https://github.com/ibiscite/ibis/commit/e5c2975348bfce0837fd0462b4f07d8ef569402d))
* keep maintainer agent identities public ([#1183](https://github.com/ibiscite/ibis/issues/1183)) ([f9082d7](https://github.com/ibiscite/ibis/commit/f9082d7c361bfe549a196c5222ecf91ca15b464c))
* keep menus contained and shortcuts as plain text ([#934](https://github.com/ibiscite/ibis/issues/934)) ([2c95a5b](https://github.com/ibiscite/ibis/commit/2c95a5b68378b2642f74fd791f9f9ac9aa7dfbaf))
* keep More stationary across footer focus changes ([#661](https://github.com/ibiscite/ibis/issues/661)) ([3348ffa](https://github.com/ibiscite/ibis/commit/3348ffa20dcd6addec705807d621a150ee341999))
* keep native dialogs protected by their own leases ([#813](https://github.com/ibiscite/ibis/issues/813)) ([9c56b7b](https://github.com/ibiscite/ibis/commit/9c56b7b824285b6352025a4876088012b96f79ca))
* keep rapidly reopened menus keyboard usable ([#794](https://github.com/ibiscite/ibis/issues/794)) ([d1033ba](https://github.com/ibiscite/ibis/commit/d1033ba08eec57e504fb4de5d0561d93cdb262f6))
* keep readable files usable without live watches ([9200640](https://github.com/ibiscite/ibis/commit/920064030c28630ad5cf236500ddb9e81561d8ef)), closes [#1230](https://github.com/ibiscite/ibis/issues/1230)
* keep retained freshness in library status details ([#634](https://github.com/ibiscite/ibis/issues/634)) ([41ed7de](https://github.com/ibiscite/ibis/commit/41ed7def561b54ac0ae4fbd5ec224543e5a8b45c))
* keep the focus ring off menu rows ([#1028](https://github.com/ibiscite/ibis/issues/1028)) ([6401af0](https://github.com/ibiscite/ibis/commit/6401af0514d03701b2020579cccba69c1f11b3fd)), closes [#1024](https://github.com/ibiscite/ibis/issues/1024)
* keep the unsaved-choice warning after a refresh ([#898](https://github.com/ibiscite/ibis/issues/898)) ([d6964e8](https://github.com/ibiscite/ibis/commit/d6964e8d08311d403203db782a82c776b450373a))
* keep white selected text on the macos native accent ([#1027](https://github.com/ibiscite/ibis/issues/1027)) ([9e9f27a](https://github.com/ibiscite/ibis/commit/9e9f27ac1ed73078adf3f059e724bfa971f42e0c)), closes [#1023](https://github.com/ibiscite/ibis/issues/1023)
* keep Zotero pagination snapshots complete ([#618](https://github.com/ibiscite/ibis/issues/618)) ([c179182](https://github.com/ibiscite/ibis/commit/c179182af0304d89b44ee2b2e16e75afcf40a346))
* keep Zotero scans stable when items are edited mid-scan ([#693](https://github.com/ibiscite/ibis/issues/693)) ([12e195b](https://github.com/ibiscite/ibis/commit/12e195b79b12fcdf7dc6f7c30551dd21fde777bb)), closes [#675](https://github.com/ibiscite/ibis/issues/675)
* let the picker hide while independent messages wait ([#904](https://github.com/ibiscite/ibis/issues/904)) ([fbe5480](https://github.com/ibiscite/ibis/commit/fbe5480caa9791b8a05ce225b4c42ea01c6833c4))
* make fallback overlays opaque ([#1025](https://github.com/ibiscite/ibis/issues/1025)) ([b12cc91](https://github.com/ibiscite/ibis/commit/b12cc9180735b67c901034c3b6a4f4a8f28bf31a))
* match letter shortcuts by physical key on Greek and Hebrew layouts ([#732](https://github.com/ibiscite/ibis/issues/732)) ([23cfbbd](https://github.com/ibiscite/ibis/commit/23cfbbd732a11f5efb6adaed473aa476f970ba73)), closes [#716](https://github.com/ibiscite/ibis/issues/716)
* match picker shortcuts from the key table and list repeated warnings ([#690](https://github.com/ibiscite/ibis/issues/690)) ([11866ed](https://github.com/ibiscite/ibis/commit/11866ede23cf44fdb85144c0e3804ce63cee6cbe)), closes [#669](https://github.com/ibiscite/ibis/issues/669)
* narrow click fixture compiler references ([#983](https://github.com/ibiscite/ibis/issues/983)) ([587bc76](https://github.com/ibiscite/ibis/commit/587bc7631840d6653f50a9d6d4130024b79f5df0))
* observe macOS control roles before activation ([#651](https://github.com/ibiscite/ibis/issues/651)) ([7b3a61b](https://github.com/ibiscite/ibis/commit/7b3a61b514684effc37aa10f7dfc3f57f89a98dc))
* pair native macOS selection background and text ([#632](https://github.com/ibiscite/ibis/issues/632)) ([dce4d44](https://github.com/ibiscite/ibis/commit/dce4d44657f81afa078eb2f44499bd2b8dc86904))
* parent macOS update recovery to the picker ([#993](https://github.com/ibiscite/ibis/issues/993)) ([46c0d85](https://github.com/ibiscite/ibis/commit/46c0d85ecae4b5147ad81c1ddc975c5b80681d2b))
* **picker:** show whole chip rows in the tray ([#751](https://github.com/ibiscite/ibis/issues/751)) ([c60e5fe](https://github.com/ibiscite/ibis/commit/c60e5feb2985114704a6780ae695550149da2be4))
* **picker:** show whole chip rows in the tray and test that regions never overlap ([c60e5fe](https://github.com/ibiscite/ibis/commit/c60e5feb2985114704a6780ae695550149da2be4)), closes [#746](https://github.com/ibiscite/ibis/issues/746)
* polish the website citation example and controls ([#1048](https://github.com/ibiscite/ibis/issues/1048)) ([d35dcf1](https://github.com/ibiscite/ibis/commit/d35dcf1f7a7d757b2e6ed40e124aec421557761f))
* polish the website header, buttons and phone demo row ([b2ecd6a](https://github.com/ibiscite/ibis/commit/b2ecd6a22bf9787163af23355298c2d3c64c2093))
* precompile Windows smoke helpers before timed checks ([#1098](https://github.com/ibiscite/ibis/issues/1098)) ([64ffee4](https://github.com/ibiscite/ibis/commit/64ffee469810bd57967eda9cdb1add670c8c1f46))
* preserve decomposed Korean name order ([51e7520](https://github.com/ibiscite/ibis/commit/51e7520bceb3ffbbe248ebcf29e2ac5c4374cd23))
* preserve footer order on right-to-left pages ([#818](https://github.com/ibiscite/ibis/issues/818)) ([069b0be](https://github.com/ibiscite/ibis/commit/069b0be8110c695405e07644d499d76730e6af1f))
* preserve Linux startup choices across app identities ([#988](https://github.com/ibiscite/ibis/issues/988)) ([4f7a515](https://github.com/ibiscite/ibis/commit/4f7a515b3b12b53e9b4060a25e80332f6c84d70f))
* preserve literal comparisons while normalizing rich-text tags ([#621](https://github.com/ibiscite/ibis/issues/621)) ([0d69c5c](https://github.com/ibiscite/ibis/commit/0d69c5cac698afd288c69e279cdc2fb6471da73e))
* preserve native portal activation tokens ([#985](https://github.com/ibiscite/ibis/issues/985)) ([49c2b4c](https://github.com/ibiscite/ibis/commit/49c2b4c689f2fae11aa666817c7c5356eaa688de))
* preserve newer picker interactions when a copy completes ([#599](https://github.com/ibiscite/ibis/issues/599)) ([01aa34a](https://github.com/ibiscite/ibis/commit/01aa34abc33099e422494063d04c78e2eaa375de))
* preserve settings before the app identity changes ([#834](https://github.com/ibiscite/ibis/issues/834)) ([625e46a](https://github.com/ibiscite/ibis/commit/625e46a4ec0e756c4d4fad21cce560a19c67437a))
* preserve settings symlinks and clean migration staging ([#916](https://github.com/ibiscite/ibis/issues/916)) ([7b0ba76](https://github.com/ibiscite/ibis/commit/7b0ba7664fc47ffffa62b7d53c2d653d4fcb15b0))
* preserve the Windows installer manufacturer ([#963](https://github.com/ibiscite/ibis/issues/963)) ([7b25c99](https://github.com/ibiscite/ibis/commit/7b25c9986f625f9225ea30648f97b59cc8823d1d))
* recognize native stale window error fields ([#823](https://github.com/ibiscite/ibis/issues/823)) ([405265a](https://github.com/ibiscite/ibis/commit/405265aa5e0b461b9b03a348041f0931e976cad1))
* recover backup-only settings without losing preferences ([#1145](https://github.com/ibiscite/ibis/issues/1145)) ([3525e17](https://github.com/ibiscite/ibis/commit/3525e173d6d4bb92f0b51cfd6f48fe7ccefcc620))
* recover damaged settings from the backup ([#1101](https://github.com/ibiscite/ibis/issues/1101)) ([d31e537](https://github.com/ibiscite/ibis/commit/d31e537d5ef3f85e1be56ace5a60dbbec4290bf5))
* refuse blank command-line page locators ([#623](https://github.com/ibiscite/ibis/issues/623)) ([206f29b](https://github.com/ibiscite/ibis/commit/206f29bf46d0ea9dc530d91c2479b732b3fbf8c8))
* reject distrusted TLS certificate keys ([#595](https://github.com/ibiscite/ibis/issues/595)) ([c2afe05](https://github.com/ibiscite/ibis/commit/c2afe05a90bf7f635ff6f9582156323669bead6f))
* **release:** preserve macOS signing identity safely ([#1341](https://github.com/ibiscite/ibis/issues/1341)) ([b7a6da7](https://github.com/ibiscite/ibis/commit/b7a6da70b43b63ea94632ab5fc8e8208cef73653))
* **release:** put the signing keychain on the search list while signing ([#1350](https://github.com/ibiscite/ibis/issues/1350)) ([b85373c](https://github.com/ibiscite/ibis/commit/b85373c1900ce43d439c4cbd118d244414d0ee8a))
* report login registration refresh failures ([#866](https://github.com/ibiscite/ibis/issues/866)) ([dd14cde](https://github.com/ibiscite/ibis/commit/dd14cde690246bc6c08732b8d150eb401e7d3e4f))
* report native menu check failures ([#864](https://github.com/ibiscite/ibis/issues/864)) ([4b6baa7](https://github.com/ibiscite/ibis/commit/4b6baa732f828a11ababf414d765dabf5dad474b))
* report pending approval after failed login registration ([#588](https://github.com/ibiscite/ibis/issues/588)) ([b4ba592](https://github.com/ibiscite/ibis/commit/b4ba592385cbd6d0f80a73fe5eb4db577971d9dc))
* respect explicit debug preview placement ([#1006](https://github.com/ibiscite/ibis/issues/1006)) ([fdeb6fb](https://github.com/ibiscite/ibis/commit/fdeb6fb83a3bb8351872d0e2845c8af646e404b5))
* restore Search focus after More menu actions ([#791](https://github.com/ibiscite/ibis/issues/791)) ([7a0aa70](https://github.com/ibiscite/ibis/commit/7a0aa70751e6d7f52419989e3462c67740e523c2)), closes [#790](https://github.com/ibiscite/ibis/issues/790)
* restore Search focus after selected-reference removal ([#665](https://github.com/ibiscite/ibis/issues/665)) ([a0b1627](https://github.com/ibiscite/ibis/commit/a0b16275ac8ffb990cc7f603ac07d2c0f66daf8a))
* restrict desktop commands to their owning windows ([#845](https://github.com/ibiscite/ibis/issues/845)) ([715c0a6](https://github.com/ibiscite/ibis/commit/715c0a6f29af32d1b490af2d9c64b2f25f6dc645))
* retain all Zotero libraries when a refresh fails ([#1185](https://github.com/ibiscite/ibis/issues/1185)) ([d3ea512](https://github.com/ibiscite/ibis/commit/d3ea512b757e0caef6cfe6f4d6da42303ea29f69))
* retain failed browser gallery attempts ([#1018](https://github.com/ibiscite/ibis/issues/1018)) ([87aaaa0](https://github.com/ibiscite/ibis/commit/87aaaa0724c067f5da7065102ef12bb3fc3c93dc))
* retain macOS login notice acknowledgement ([#974](https://github.com/ibiscite/ibis/issues/974)) ([e5a2c3f](https://github.com/ibiscite/ibis/commit/e5a2c3f260a6a337c09c43829c1c974ff4a9a223))
* retain verified Windows picker identity for menu actions ([#792](https://github.com/ibiscite/ibis/issues/792)) ([cc2e8fc](https://github.com/ibiscite/ibis/commit/cc2e8fc407fdb05a892fe15b0f86324b76e06afb))
* retry failed Zotero choices when the picker regains focus ([#630](https://github.com/ibiscite/ibis/issues/630)) ([83ad7ae](https://github.com/ibiscite/ibis/commit/83ad7aec0661cf57df1feb0e156767373958646f))
* return typing immediately after a format pick ([#973](https://github.com/ibiscite/ibis/issues/973)) ([341c166](https://github.com/ibiscite/ibis/commit/341c166eeafe14f0b684bda02de83d70958580d8))
* return typing immediately after leaving More ([#960](https://github.com/ibiscite/ibis/issues/960)) ([2aa527d](https://github.com/ibiscite/ibis/commit/2aa527dc1597b311b52654f2c0d43bb2c14090a6))
* save picker preferences on a blocking worker ([#910](https://github.com/ibiscite/ibis/issues/910)) ([ba082a3](https://github.com/ibiscite/ibis/commit/ba082a31b0db5f7f8e79aeb56ee4e86bcbbf60b1))
* scale nested geometry insets for larger text ([#856](https://github.com/ibiscite/ibis/issues/856)) ([fcdb0dd](https://github.com/ibiscite/ibis/commit/fcdb0dd19429f81c785f2a572fd96e714e983da5))
* **search:** find PMID identifiers kept in Zotero Extra ([#1348](https://github.com/ibiscite/ibis/issues/1348)) ([1fd41b9](https://github.com/ibiscite/ibis/commit/1fd41b990da0e1d79d3d443e2e390f4656d57d2b))
* select rows before copying and offer native actions ([#1016](https://github.com/ibiscite/ibis/issues/1016)) ([ba0dfb1](https://github.com/ibiscite/ibis/commit/ba0dfb133ba31470efcd3532127b6e5ac4c494bc))
* serialize toolbar commands after menu exit ([#804](https://github.com/ibiscite/ibis/issues/804)) ([5d15cde](https://github.com/ibiscite/ibis/commit/5d15cde6f0c4eae6fe827a919769cccdc988a144))
* share button states for footer and dialog actions ([#958](https://github.com/ibiscite/ibis/issues/958)) ([617072f](https://github.com/ibiscite/ibis/commit/617072fe5a5dd7947306cb9490045755a982c6b7))
* share citation shelf button states ([#977](https://github.com/ibiscite/ibis/issues/977)) ([6b56078](https://github.com/ibiscite/ibis/commit/6b560787490628ba625b2a43d4dd8d8bf05be41d))
* share composition guards across picker controls ([#1017](https://github.com/ibiscite/ibis/issues/1017)) ([559a219](https://github.com/ibiscite/ibis/commit/559a219f6212c6cf97408bd5bf4e9a02891928e7))
* share copy warning dismissal button states ([#986](https://github.com/ibiscite/ibis/issues/986)) ([5820898](https://github.com/ibiscite/ibis/commit/58208986e8e616fe86df79ad98699ac9b355c2ec))
* share empty-state recovery button states ([#981](https://github.com/ibiscite/ibis/issues/981)) ([7267e8b](https://github.com/ibiscite/ibis/commit/7267e8b956d815bc3a6739898770b00d6f791aee))
* share first-run setup button states ([#989](https://github.com/ibiscite/ibis/issues/989)) ([44356e9](https://github.com/ibiscite/ibis/commit/44356e9a0262fc9b6cf5b0833be83fd4e46a5431))
* share footer unpin button states ([#992](https://github.com/ibiscite/ibis/issues/992)) ([5f77511](https://github.com/ibiscite/ibis/commit/5f775119a73433646c7fe66810fc3a93e2c60529))
* share search clear button states ([#990](https://github.com/ibiscite/ibis/issues/990)) ([9f8918c](https://github.com/ibiscite/ibis/commit/9f8918c4247fcacf300b3d11b51785d6e83c4e05))
* share toolbar button states and retain hit targets ([#969](https://github.com/ibiscite/ibis/issues/969)) ([0d8c50a](https://github.com/ibiscite/ibis/commit/0d8c50acf9e04ab3c477bf3801089b5b6aa427c9))
* skip stale Linux accessibility discovery entries ([#911](https://github.com/ibiscite/ibis/issues/911)) ([cd12633](https://github.com/ibiscite/ibis/commit/cd12633cd94fbe3050532dabcf4d559fc5af3b38))
* **sources:** hide brace-wrapped note paths and read larger libraries ([#1278](https://github.com/ibiscite/ibis/issues/1278)) ([8ed5891](https://github.com/ibiscite/ibis/commit/8ed589105c6825fb5f61f25e0a566ebd5a8f624c))
* **sources:** read .bibtex as BibTeX even when it starts with a bracket ([#1395](https://github.com/ibiscite/ibis/issues/1395)) ([fc14507](https://github.com/ibiscite/ibis/commit/fc1450704ac5306309d68ab7d999194dbfd7ff4a))
* **sources:** remove private URL tails and bound file records ([ea551fb](https://github.com/ibiscite/ibis/commit/ea551fb405fe74a29b6cece9e9ac2c4672312247))
* stage the macOS login reapproval receipt ([#967](https://github.com/ibiscite/ibis/issues/967)) ([a89d8df](https://github.com/ibiscite/ibis/commit/a89d8df1201f91fe804f564f6f9a3565aa7be880))
* stop citation chip fitting feedback ([#876](https://github.com/ibiscite/ibis/issues/876)) ([7544fb1](https://github.com/ibiscite/ibis/commit/7544fb1194a3bb893bf329c8766422a2cc2df694))
* stop Dvorak's Ctrl+' from quitting the picker ([#1068](https://github.com/ibiscite/ibis/issues/1068)) ([40d5ed3](https://github.com/ibiscite/ibis/commit/40d5ed3728fe0f80afcb24a28c42ae2a59547b3f))
* time formatting from worker start and drop replaced previews ([#677](https://github.com/ibiscite/ibis/issues/677)) ([630fbf1](https://github.com/ibiscite/ibis/commit/630fbf1389dd8e4ea460b138c93382d047a69094)), closes [#676](https://github.com/ibiscite/ibis/issues/676)
* unify chip and result pointer states ([#997](https://github.com/ibiscite/ibis/issues/997)) ([a84310c](https://github.com/ibiscite/ibis/commit/a84310c8696d8eec2d560c14d6cfd924033b20e5))
* unify picker spacing across platforms ([#1000](https://github.com/ibiscite/ibis/issues/1000)) ([100475a](https://github.com/ibiscite/ibis/commit/100475aad631d652a76c52c4e435997993e35d31))
* use native windows actions for update consent ([#935](https://github.com/ibiscite/ibis/issues/935)) ([a9b8850](https://github.com/ibiscite/ibis/commit/a9b885018a7730874313c628280f758ec19cd966))
* use one default shortcut across platforms ([#1186](https://github.com/ibiscite/ibis/issues/1186)) ([7ccb97d](https://github.com/ibiscite/ibis/commit/7ccb97de881cef67f62148c293bac9d43e48ea47))
* use the beak quote mark in the citation shelf ([#920](https://github.com/ibiscite/ibis/issues/920)) ([79d274c](https://github.com/ibiscite/ibis/commit/79d274cb2b8542f3127f345b6f916e1636866433))
* validate Windows memory process identities ([#814](https://github.com/ibiscite/ibis/issues/814)) ([205b5e3](https://github.com/ibiscite/ibis/commit/205b5e3b247dd98b7a6a296921180dbe3b1c11db))
* wait for an explicit library search on first run ([#999](https://github.com/ibiscite/ibis/issues/999)) ([6ca1f89](https://github.com/ibiscite/ibis/commit/6ca1f8962a67e83396d8f7ab82f481768a9e710f))
* warn for a BibTeX day that cannot be used and keep a valid one ([#1158](https://github.com/ibiscite/ibis/issues/1158)) ([b959d0a](https://github.com/ibiscite/ibis/commit/b959d0ae6b98f3085e10f1eb02a03c226bfa5816))
* write truncated author lists as et al ([#1156](https://github.com/ibiscite/ibis/issues/1156)) ([7c6170a](https://github.com/ibiscite/ibis/commit/7c6170a7887077045e90a62638c73e15ee71b099))
* **zotero:** keep closed libraries readable ([6c60982](https://github.com/ibiscite/ibis/commit/6c6098262c7f9dffadbd2436c228a95ab4e87efd)), closes [#1256](https://github.com/ibiscite/ibis/issues/1256)
* **zotero:** skip malformed items and restore old title rules ([#1331](https://github.com/ibiscite/ibis/issues/1331)) ([8e999bd](https://github.com/ibiscite/ibis/commit/8e999bd7ec4827d558835a908389388c780f6818)), closes [#1308](https://github.com/ibiscite/ibis/issues/1308)


### Performance

* borrow Zotero text and bound warning labels ([#1062](https://github.com/ibiscite/ibis/issues/1062)) ([89ce21f](https://github.com/ibiscite/ibis/commit/89ce21f02262f076d83938d17aba027c6605c9e1))
* **csl:** register citation items once per request ([0324299](https://github.com/ibiscite/ibis/commit/03242996d46d4d9b74e2349ca39d71c856a96d68)), closes [#1257](https://github.com/ibiscite/ibis/issues/1257)
* **engine:** reuse unchanged records and hold one snapshot copy ([#1391](https://github.com/ibiscite/ibis/issues/1391)) ([3e240b4](https://github.com/ibiscite/ibis/commit/3e240b45595555def473e5344dca6b49cd654c51))
* **engine:** share prepared objects and drop unused raw copies ([#1310](https://github.com/ibiscite/ibis/issues/1310)) ([c673d6f](https://github.com/ibiscite/ibis/commit/c673d6fe710c204b3c1a7022da176f5478dbb5dc))
* move references out of loaded files in the CLI ([#900](https://github.com/ibiscite/ibis/issues/900)) ([8050171](https://github.com/ibiscite/ibis/commit/805017187eb241bcdc6938ca985eb4e6827ae8e8))
* skip the key preview while the preview is hidden ([#899](https://github.com/ibiscite/ibis/issues/899)) ([189ba6d](https://github.com/ibiscite/ibis/commit/189ba6de5d240004868d9c0f59d5d512cb6b85a1))


### Documentation

* align public messaging with the Ibis brand headline ([#1040](https://github.com/ibiscite/ibis/issues/1040)) ([e41c8b1](https://github.com/ibiscite/ibis/commit/e41c8b17d66947d5999ab8e99689326f840170c1))
* align user and developer guides with current behavior ([#645](https://github.com/ibiscite/ibis/issues/645)) ([679fc3b](https://github.com/ibiscite/ibis/commit/679fc3b647774d7f69a4699541bbf65543f0d88e)), closes [#610](https://github.com/ibiscite/ibis/issues/610)
* bring the picker spec in line with prototype rounds seven and eight ([#565](https://github.com/ibiscite/ibis/issues/565)) ([5bf101e](https://github.com/ibiscite/ibis/commit/5bf101e278b2d5a660da2fec27628d73ff47e4da))
* bring the Settings, design-system and preview specs into the repo ([#796](https://github.com/ibiscite/ibis/issues/796)) ([75b0018](https://github.com/ibiscite/ibis/commit/75b00184a84c12f973ee75cff075167f251b408f))
* build the desktop interface on React Aria Components and layered CSS tokens ([#542](https://github.com/ibiscite/ibis/issues/542)) ([05862d8](https://github.com/ibiscite/ibis/commit/05862d87f2926e91c4c22f6658ee18136742eca0))
* clarify platform fullscreen shortcut rules ([#1012](https://github.com/ibiscite/ibis/issues/1012)) ([8f8405b](https://github.com/ibiscite/ibis/commit/8f8405b8d7d64bb1c5a2e8076f7b56824ecb87df))
* clarify reference and writing workflow coverage ([#1342](https://github.com/ibiscite/ibis/issues/1342)) ([44fc38d](https://github.com/ibiscite/ibis/commit/44fc38de23dee20232b5319e5fae266bb92f7b3a))
* count only the required check as red main and restore work limits ([#887](https://github.com/ibiscite/ibis/issues/887)) ([9d2a1ee](https://github.com/ibiscite/ibis/commit/9d2a1ee917d7dfaf68c0c0c3a080803a6a274c9f))
* cut harness internals from the testing guide ([#1141](https://github.com/ibiscite/ibis/issues/1141)) ([662d457](https://github.com/ibiscite/ibis/commit/662d457c687b8b0fbf2df0916e9e8b6bc1732c51))
* cut process text to what agents need ([#1302](https://github.com/ibiscite/ibis/issues/1302)) ([ea6fd57](https://github.com/ibiscite/ibis/commit/ea6fd57c55bdafcd8ef682024dcaae1d881b062c))
* cut the release guide to what a release needs ([#1149](https://github.com/ibiscite/ibis/issues/1149)) ([b71361c](https://github.com/ibiscite/ibis/commit/b71361ccdd49babd68f29bc33fd5d605f327d39a))
* cut the testing guide to the strategy and drop per-PR images ([#683](https://github.com/ibiscite/ibis/issues/683)) ([60f77a7](https://github.com/ibiscite/ibis/commit/60f77a7b9c95ff5d81cc4a6a1c8dd2a299b0b400)), closes [#673](https://github.com/ibiscite/ibis/issues/673)
* describe local storage and per-platform cleanup ([#929](https://github.com/ibiscite/ibis/issues/929)) ([6b816f0](https://github.com/ibiscite/ibis/commit/6b816f0e8c38fd8d46f9683f7a03d5b8ab70cca2))
* **design:** record the design canvas decisions ([#953](https://github.com/ibiscite/ibis/issues/953)) ([e2f7b2e](https://github.com/ibiscite/ibis/commit/e2f7b2e9d96902a934c1f9b70b493abda4db4748))
* drop done roadmap items and mark unbuilt architecture parts ([#682](https://github.com/ibiscite/ibis/issues/682)) ([fc067a3](https://github.com/ibiscite/ibis/commit/fc067a389436129ce5d04ccf4146c13b69f3c552)), closes [#671](https://github.com/ibiscite/ibis/issues/671)
* focus the roadmap, keep one tracking issue and freeze the look ([#1084](https://github.com/ibiscite/ibis/issues/1084)) ([f975d27](https://github.com/ibiscite/ibis/commit/f975d27b1f59533288b1c9f8623cfb47729c8182))
* give the code of conduct its reporting address ([#1150](https://github.com/ibiscite/ibis/issues/1150)) ([5cc3702](https://github.com/ibiscite/ibis/commit/5cc3702fc967d66114279425eed442951d6058f6))
* keep one brand master and its exports in brand/ ([#996](https://github.com/ibiscite/ibis/issues/996)) ([8f0c51e](https://github.com/ibiscite/ibis/commit/8f0c51ec19ac1c49b8b1b0fb2a0b46964b6fc049))
* keep the website demo in step with the app ([#1053](https://github.com/ibiscite/ibis/issues/1053)) ([bea459d](https://github.com/ibiscite/ibis/commit/bea459dd0ff35baac5a246b9b69e889679aecdd0))
* keep website guidance in the shared rule book ([#1041](https://github.com/ibiscite/ibis/issues/1041)) ([3663446](https://github.com/ibiscite/ibis/commit/3663446f6360f425367f0a487483a5098306f040))
* let hosted CI replace the local full check ([#917](https://github.com/ibiscite/ibis/issues/917)) ([2decc89](https://github.com/ibiscite/ibis/commit/2decc8945c440352b8f332ae55c9322446377f02))
* link release permission guidance to its standing authority ([a297bad](https://github.com/ibiscite/ibis/commit/a297bad4f82e4d525e5471638edde9473d5e5dd3))
* list the start-at-login entry and all settings in PRIVACY ([#680](https://github.com/ibiscite/ibis/issues/680)) ([6382ba6](https://github.com/ibiscite/ibis/commit/6382ba67f11a092d27c457253a8c12caed8bf5a9)), closes [#668](https://github.com/ibiscite/ibis/issues/668)
* locate unfamiliar repository files before use ([#987](https://github.com/ibiscite/ibis/issues/987)) ([98ceb76](https://github.com/ibiscite/ibis/commit/98ceb76087430d34176e00377a7a4854486cffd4))
* make roles, pausing and resuming the same for every agent ([#786](https://github.com/ibiscite/ibis/issues/786)) ([5125784](https://github.com/ibiscite/ibis/commit/512578481d1ace8ff9e6ec2407ce93bd86a5a301)), closes [#785](https://github.com/ibiscite/ibis/issues/785)
* match public claims to what has shipped ([#1120](https://github.com/ibiscite/ibis/issues/1120)) ([7b044b7](https://github.com/ibiscite/ibis/commit/7b044b7f760efe983d6c20303d862a5a61c5cdce))
* merge the design rules into one rule book ([#1039](https://github.com/ibiscite/ibis/issues/1039)) ([6bc5eaf](https://github.com/ibiscite/ibis/commit/6bc5eafbce00895a8bc9d7a07db21a17d974fd6e))
* move the unbuilt Settings spec to its issue ([#1095](https://github.com/ibiscite/ibis/issues/1095)) ([06b0a27](https://github.com/ibiscite/ibis/commit/06b0a27a4bbbc9aa99de9dbb9d8641c61dd9fa09))
* offer only what Ibis can get right ([#1151](https://github.com/ibiscite/ibis/issues/1151)) ([8ec6a36](https://github.com/ibiscite/ibis/commit/8ec6a3606ba3d22d5bb1ccd71ec549fc0ac41192))
* persist the free-first review procedure ([#1010](https://github.com/ibiscite/ibis/issues/1010)) ([28d1e75](https://github.com/ibiscite/ibis/commit/28d1e758cca2d15ec6d9db962e43aefdab202b20))
* plan selection search, ibis:// links and the agent pack ([#1323](https://github.com/ibiscite/ibis/issues/1323)) ([c41782a](https://github.com/ibiscite/ibis/commit/c41782af1eaa12a6d0f031f5e27990fe652c5e76))
* plan the engine-first rebuild ([#1191](https://github.com/ibiscite/ibis/issues/1191)) ([b863079](https://github.com/ibiscite/ibis/commit/b863079ce2ebf67012db7c577a4faed3dbbbb2bc))
* point changelog commit links at the rewritten history ([#1140](https://github.com/ibiscite/ibis/issues/1140)) ([1d3a2b7](https://github.com/ibiscite/ibis/commit/1d3a2b74af71ea5fb64a5458592e389dd5ee6b2d))
* put both demo features in 0.3 and size pull requests by feature ([#1167](https://github.com/ibiscite/ibis/issues/1167)) ([eb2920f](https://github.com/ibiscite/ibis/commit/eb2920f20b0789c2bb467e4cb231cfa87b35f77c))
* record macos login reapproval in the identity adr ([#961](https://github.com/ibiscite/ibis/issues/961)) ([550db0b](https://github.com/ibiscite/ibis/commit/550db0b95c1f6ebda32e0c66653253290bed0962))
* record safe verification target reuse ([#978](https://github.com/ibiscite/ibis/issues/978)) ([f2be593](https://github.com/ibiscite/ibis/commit/f2be59303bd419cf65da40d2158c7eb733a01e28))
* record the maintainer's product role and release approval ([#1137](https://github.com/ibiscite/ibis/issues/1137)) ([a7f94d4](https://github.com/ibiscite/ibis/commit/a7f94d4780bbc5b0f6543287dcd57de0b304a0a5))
* record the plan from the product review ([#1388](https://github.com/ibiscite/ibis/issues/1388)) ([6e059e4](https://github.com/ibiscite/ibis/commit/6e059e44dbb817c9f777e53ca1a52b992b6757f0))
* record which design steps are done and the agreed corrections ([#494](https://github.com/ibiscite/ibis/issues/494)) ([84ae582](https://github.com/ibiscite/ibis/commit/84ae58242f90a7a339c0bdaf5db77b19a772fa63))
* remove stale process and internal notes ([#1126](https://github.com/ibiscite/ibis/issues/1126)) ([2a17afd](https://github.com/ibiscite/ibis/commit/2a17afd7e689bc2e5af3a0f3436d2f3c20602d29))
* remove stale process and internal notes from public docs ([2a17afd](https://github.com/ibiscite/ibis/commit/2a17afd7e689bc2e5af3a0f3436d2f3c20602d29))
* require current evidence before recovery reverts ([#850](https://github.com/ibiscite/ibis/issues/850)) ([54379f5](https://github.com/ibiscite/ibis/commit/54379f55cf6748240913fc406183bfaab53fe85c))
* restore the bird's eye in the brand master ([#1004](https://github.com/ibiscite/ibis/issues/1004)) ([f0dcb3e](https://github.com/ibiscite/ibis/commit/f0dcb3e689ad42afc54116e91fd7fb1f383bd159))
* **roadmap:** open PDFs linked from .bib files in the 0.5 reader ([#1255](https://github.com/ibiscite/ibis/issues/1255)) ([e8ec8ad](https://github.com/ibiscite/ibis/commit/e8ec8adde2ba982c5aba0fd3fbac818939324da7))
* route ideas to Discussions and state the AI policy ([#1134](https://github.com/ibiscite/ibis/issues/1134)) ([a332cc1](https://github.com/ibiscite/ibis/commit/a332cc19fede7f381ee3373c8aca7dd5a7c4dc1a))
* say a conflicted pull request gets no CI run ([#1319](https://github.com/ibiscite/ibis/issues/1319)) ([a0602ad](https://github.com/ibiscite/ibis/commit/a0602adeef78112180c24f4924f4a8589610752c))
* say what the README's stable and Nightly builds do and how to start ([#681](https://github.com/ibiscite/ibis/issues/681)) ([afe3d18](https://github.com/ibiscite/ibis/commit/afe3d18b6f62c6bf6918b12af891142b424a1291)), closes [#670](https://github.com/ibiscite/ibis/issues/670)
* say which systems Ibis works with and how ([#1135](https://github.com/ibiscite/ibis/issues/1135)) ([bae9b2b](https://github.com/ibiscite/ibis/commit/bae9b2b925644b33846865d91c6c7f4bbef618b6))
* separate the picker spec from rollout status ([#684](https://github.com/ibiscite/ibis/issues/684)) ([2aab6a9](https://github.com/ibiscite/ibis/commit/2aab6a9f5aa797227266c35698fa00f553470662)), closes [#674](https://github.com/ibiscite/ibis/issues/674)
* shorten the contribution rules to what prevents damage ([#800](https://github.com/ibiscite/ibis/issues/800)) ([3f6e619](https://github.com/ibiscite/ibis/commit/3f6e6198a7a5236d1752d7f775d3a582c6f3c1cf))
* shorten the contributor guides and plan signing for 1.0 ([#1114](https://github.com/ibiscite/ibis/issues/1114)) ([1273bc8](https://github.com/ibiscite/ibis/commit/1273bc83a7770828960e90d35886430dd2ddae7d))
* shorten the focused harness and screenshot notes in testing ([#1103](https://github.com/ibiscite/ibis/issues/1103)) ([52f553d](https://github.com/ibiscite/ibis/commit/52f553d4f09cdfd75806c5fd3e4d4dfcbaf3f0ea))
* show the Ibis logo at the top of the README ([#957](https://github.com/ibiscite/ibis/issues/957)) ([ed16ebb](https://github.com/ibiscite/ibis/commit/ed16ebb27e54702e02b1fafeb290f2ac3d6e312e))
* specify the picker header, footer, empty states and first run ([#759](https://github.com/ibiscite/ibis/issues/759)) ([a67ff10](https://github.com/ibiscite/ibis/commit/a67ff10b50f5bbff47423fb420cd70b2d6212357)), closes [#753](https://github.com/ibiscite/ibis/issues/753)
* state shipped platform behavior and installation limits ([#926](https://github.com/ibiscite/ibis/issues/926)) ([2e23cb2](https://github.com/ibiscite/ibis/commit/2e23cb22b8a0aa56239f91876e258678682f05d9))
* surface the review evidence format ([#975](https://github.com/ibiscite/ibis/issues/975)) ([a14edfb](https://github.com/ibiscite/ibis/commit/a14edfbdbcf506f985dabfcfd074bc1f8efa97b7))
* tighten the design rule book ([#1117](https://github.com/ibiscite/ibis/issues/1117)) ([5f98bf3](https://github.com/ibiscite/ibis/commit/5f98bf3113acd33f1b6e497cd0546cf3065eb814))
* trim the development guide to the rules people use ([#1147](https://github.com/ibiscite/ibis/issues/1147)) ([fc79743](https://github.com/ibiscite/ibis/commit/fc79743dd80161a50325a5f8bcd77e0fbb05a067))
* use the macOS design on every system for now ([#1210](https://github.com/ibiscite/ibis/issues/1210)) ([0366bef](https://github.com/ibiscite/ibis/commit/0366bef2874ed2fa4d0e6aa2ce421e358ed2f7d8))
* verify evidence links against GitHub metadata ([4133df0](https://github.com/ibiscite/ibis/commit/4133df0ec9c98f296c47abbb28cc226cdb2f654e))
* verify GitHub evidence links before publishing ([#867](https://github.com/ibiscite/ibis/issues/867)) ([4133df0](https://github.com/ibiscite/ibis/commit/4133df0ec9c98f296c47abbb28cc226cdb2f654e))
* write one contribution standard for issues, pull requests and labels ([#705](https://github.com/ibiscite/ibis/issues/705)) ([501e847](https://github.com/ibiscite/ibis/commit/501e847a1ca2820af1074bdecafae1c149935f7c)), closes [#689](https://github.com/ibiscite/ibis/issues/689)

## [0.1.1](https://github.com/ibiscite/ibis/compare/v0.1.0...v0.1.1) (2026-10-20)

First-run setup finds Zotero and nearby `.bib` files and shows the shortcut, searches stay responsive on large libraries, copy format choices are kept, and the picker no longer overflows at large text sizes.


### Features

* ask where you write in first-run setup and show the shortcut ([#449](https://github.com/ibiscite/ibis/issues/449)) ([0a2f532](https://github.com/ibiscite/ibis/commit/0a2f5329e9cd5c2eb9c577f5d33a07e8db27c7e2))
* find Zotero and nearby .bib files for first-run setup ([#427](https://github.com/ibiscite/ibis/issues/427)) ([3a7a4d9](https://github.com/ibiscite/ibis/commit/3a7a4d9017626b09c5414f11f5a4891c925dfacd))
* offer Zotero and found .bib files in first-run setup ([#434](https://github.com/ibiscite/ibis/issues/434)) ([fdff870](https://github.com/ibiscite/ibis/commit/fdff8707d9879c93c653ce257b6d6f13a5a9505e))
* show the version on the nightly release and in the menu ([#435](https://github.com/ibiscite/ibis/issues/435)) ([26a1e06](https://github.com/ibiscite/ibis/commit/26a1e0669526c2e30aba305a6a78f139558bd252))


### Bug Fixes

* keep copy format choices when quitting during settings loading ([#468](https://github.com/ibiscite/ibis/issues/468)) ([62f0749](https://github.com/ibiscite/ibis/commit/62f0749ce51db31a9a9efddebc637305aae18e79))
* keep macOS fullscreen observation within its wait budget ([#481](https://github.com/ibiscite/ibis/issues/481)) ([93eb5eb](https://github.com/ibiscite/ibis/commit/93eb5ebc72461722938556b48d89a08da497b806))
* keep the picker within the window at large text sizes ([#462](https://github.com/ibiscite/ibis/issues/462)) ([dfc47aa](https://github.com/ibiscite/ibis/commit/dfc47aa0693d85ecc739984560fa516307c65eb5))
* keep Zotero groups after a library file fails to open ([#467](https://github.com/ibiscite/ibis/issues/467)) ([35a2eae](https://github.com/ibiscite/ibis/commit/35a2eae71122573cc612cfcdac119bc671b589ec))
* log the outcome of each automatic update check ([#456](https://github.com/ibiscite/ibis/issues/456)) ([4144d29](https://github.com/ibiscite/ibis/commit/4144d2935b3e5992c9a0e46a3e5c5943c7e27b4b)), closes [#319](https://github.com/ibiscite/ibis/issues/319)
* preserve explicit BibLaTeX name particles ([#426](https://github.com/ibiscite/ibis/issues/426)) ([5f22535](https://github.com/ibiscite/ibis/commit/5f22535c58246925e7140bcba006c76aced7f05b))
* refuse a Zotero group list that repeats a group, and strip invisible characters from group names ([#440](https://github.com/ibiscite/ibis/issues/440)) ([d66b3c7](https://github.com/ibiscite/ibis/commit/d66b3c7301ba92114e9357ddd7f8faf834f7ace1))
* save a key copy format as soon as it is chosen ([#463](https://github.com/ibiscite/ibis/issues/463)) ([4fed4e3](https://github.com/ibiscite/ibis/commit/4fed4e3fa97195e499afb6c29cf87eae711637be))


### Performance

* keep searches responsive on large libraries ([#388](https://github.com/ibiscite/ibis/issues/388)) ([f1e98a4](https://github.com/ibiscite/ibis/commit/f1e98a40dc7d99b9f178e22e9844b79f16b614fb)), closes [#364](https://github.com/ibiscite/ibis/issues/364)


### Documentation

* clarify picker design targets and rollout ([#460](https://github.com/ibiscite/ibis/issues/460)) ([a066cc8](https://github.com/ibiscite/ibis/commit/a066cc8b4aca5df96b41437d2671145b8998b970))
* consolidate contributor rules and testing guidance ([#428](https://github.com/ibiscite/ibis/issues/428)) ([06494e8](https://github.com/ibiscite/ibis/commit/06494e8181be10bace68d4c3c5227e233c1daeec))
* describe 0.1 by what shipped in 0.1.0 and narrow 0.2 to what is left ([#433](https://github.com/ibiscite/ibis/issues/433)) ([bfc618d](https://github.com/ibiscite/ibis/commit/bfc618d8f39d4f84d5bbe5211e899f3e0441fc0d))
* explain releases, nightly and version numbers in the README ([#442](https://github.com/ibiscite/ibis/issues/442)) ([c8a130e](https://github.com/ibiscite/ibis/commit/c8a130ed8acf9ff12f7d734cdf7141f6d9ae139a))
* explain Windows signing preparation and approval roles ([#459](https://github.com/ibiscite/ibis/issues/459)) ([05aa5e9](https://github.com/ibiscite/ibis/commit/05aa5e9619c60ecec34636ae363f4306788048aa))
* show meaningful interface changes with before and after screenshots ([#466](https://github.com/ibiscite/ibis/issues/466)) ([1b62245](https://github.com/ibiscite/ibis/commit/1b62245601f625f436f4671d34ef789863f3b415))
* write down one standard for labels, milestones and titles ([#439](https://github.com/ibiscite/ibis/issues/439)) ([47dfc60](https://github.com/ibiscite/ibis/commit/47dfc6096bb832795a97cf2098df3dbd84264bc3))

## 0.1.0 (2026-10-20)

The first preview. Press the shortcut anywhere, search a `.bib` file or your Zotero library (personal and group libraries, while Zotero is open), and copy a citation key or a formatted citation in one of five styles. Ibis works offline and never changes your library. The apps are not signed by Apple or Microsoft yet, so your system may warn before opening them; in-app updates are opt-in and signed.


### Features

* add a synthetic picker states gallery ([#221](https://github.com/ibiscite/ibis/issues/221)) ([75111f6](https://github.com/ibiscite/ibis/commit/75111f6b27bc0b03c0d3154f39111af5ffec7907)), closes [#220](https://github.com/ibiscite/ibis/issues/220)
* add native material groundwork with opaque fallbacks ([#232](https://github.com/ibiscite/ibis/issues/232)) ([f3ec5db](https://github.com/ibiscite/ibis/commit/f3ec5db3db4975746fb5ad337bb7de2247420c07))
* add opt-in, signed in-app update checks ([#316](https://github.com/ibiscite/ibis/issues/316)) ([2fb9e35](https://github.com/ibiscite/ibis/commit/2fb9e35ec9126a7e2da4cea7a273f261b9eb05ee)), closes [#315](https://github.com/ibiscite/ibis/issues/315)
* add the desktop app scaffold (Tauri 2, React, TypeScript) ([#72](https://github.com/ibiscite/ibis/issues/72)) ([0660601](https://github.com/ibiscite/ibis/commit/0660601eb57d247a67920138b9cc2b6f449839ec))
* add the picker design scale as tokens ([#307](https://github.com/ibiscite/ibis/issues/307)) ([bf12015](https://github.com/ibiscite/ibis/commit/bf1201552bc215f643e599632995b6bcd26e5f79))
* choose the library from the picker or the menu bar ([#76](https://github.com/ibiscite/ibis/issues/76)) ([0084d95](https://github.com/ibiscite/ibis/commit/0084d95f25a1758adbda34e0d041c8539cf21c58))
* choose Zotero group libraries in the picker ([#422](https://github.com/ibiscite/ibis/issues/422)) ([6cf9541](https://github.com/ibiscite/ibis/commit/6cf9541d3767d15f6e4687addc0aa0aaa82caea2))
* default the macOS picker shortcut to Control+Command+R ([#188](https://github.com/ibiscite/ibis/issues/188)) ([8370626](https://github.com/ibiscite/ibis/commit/83706266a5f28e75cef5f1159ceb3370c9a5274b))
* format citations with pinned citeproc-js and five styles ([#286](https://github.com/ibiscite/ibis/issues/286)) ([3103747](https://github.com/ibiscite/ibis/commit/310374742880bfcb79c7f014872a562869825e5c))
* give the picker a launcher layout ([#91](https://github.com/ibiscite/ibis/issues/91)) ([978221a](https://github.com/ibiscite/ibis/commit/978221ac401e3fdb0277b5d96fde0af1b85a0dac))
* initial core library, command line tool and project foundation ([7135465](https://github.com/ibiscite/ibis/commit/7135465eb59a5fa08e341fcdee7212022df9b683))
* lay out the picker as designed ([#313](https://github.com/ibiscite/ibis/issues/313)) ([0917852](https://github.com/ibiscite/ibis/commit/091785256ec6adf6be56b122021494bb476b9e1c))
* map Zotero items to references ([#259](https://github.com/ibiscite/ibis/issues/259)) ([4830081](https://github.com/ibiscite/ibis/commit/48300811c792f0cec0cc9d0101a5e0ad3bbf67d8))
* pin the picker, step back with Escape and keep the search a minute ([#314](https://github.com/ibiscite/ibis/issues/314)) ([86e393c](https://github.com/ibiscite/ibis/commit/86e393c2e10baeda4aedf9a0d460797b719805f6))
* preview and copy formatted citations from the picker ([#302](https://github.com/ibiscite/ibis/issues/302)) ([76f9c13](https://github.com/ibiscite/ibis/commit/76f9c134a7b159e52e95fd23140c7ff62f12fcc1))
* read a Zotero library through the local API scan rules ([#260](https://github.com/ibiscite/ibis/issues/260)) ([5ba15d7](https://github.com/ibiscite/ibis/commit/5ba15d73a7d582673667d8cd30f2d5b456829b0b))
* read Zotero group libraries alongside the personal library ([#420](https://github.com/ibiscite/ibis/issues/420)) ([d35a7a7](https://github.com/ibiscite/ibis/commit/d35a7a78264294d3e3febfa86352c34099a622ae))
* reload watched BibTeX libraries safely ([#94](https://github.com/ibiscite/ibis/issues/94)) ([24de1a3](https://github.com/ibiscite/ibis/commit/24de1a3b82a2178985d2e34d8743371e74085e2c))
* remember citation style, density and text size in settings ([#407](https://github.com/ibiscite/ibis/issues/407)) ([f08a08b](https://github.com/ibiscite/ibis/commit/f08a08befdffc9b71122b9c44618d5eab634fc9f))
* remember the picker's citation style, rows and text size ([#408](https://github.com/ibiscite/ibis/issues/408)) ([9d68ca9](https://github.com/ibiscite/ibis/commit/9d68ca9e2e833b10c47e6d87cd267f458ea29a53))
* select references in the picker and copy them as a citation ([#75](https://github.com/ibiscite/ibis/issues/75)) ([8b8d9c8](https://github.com/ibiscite/ibis/commit/8b8d9c8031f508f80663f0ef881af326cecc223b))
* send feedback from the menu bar or tray menu ([#288](https://github.com/ibiscite/ibis/issues/288)) ([bf27238](https://github.com/ibiscite/ibis/commit/bf27238fda8fde5fecf1089ca61f7df26981d14a)), closes [#287](https://github.com/ibiscite/ibis/issues/287)
* settings format 2 names the library kind ([#261](https://github.com/ibiscite/ibis/issues/261)) ([47ebed7](https://github.com/ibiscite/ibis/commit/47ebed750adab2f0d8f0c6dc0d78ba7d42eea593))
* show the picker with a configurable global shortcut, single instance ([#73](https://github.com/ibiscite/ibis/issues/73)) ([47d177c](https://github.com/ibiscite/ibis/commit/47d177cfc708327c85156f9f50f9f7ae70f92de9))
* talk to Zotero's local API on this computer only ([#264](https://github.com/ibiscite/ibis/issues/264)) ([34e2d7f](https://github.com/ibiscite/ibis/commit/34e2d7fa4afb35e69f9a7309324e17c3dd1b58ec))
* use the Zotero library from the picker ([#268](https://github.com/ibiscite/ibis/issues/268)) ([956a490](https://github.com/ibiscite/ibis/commit/956a490b02fe1fa3e7ed6cd2434af41dba172081))


### Bug Fixes

* avoid quadratic BibTeX field-name lookups ([#152](https://github.com/ibiscite/ibis/issues/152)) ([3aac89f](https://github.com/ibiscite/ibis/commit/3aac89f4d8038b6911e52a10560ac4a73d062dd1))
* bound aggregate BibTeX load work ([#154](https://github.com/ibiscite/ibis/issues/154)) ([6d54f16](https://github.com/ibiscite/ibis/commit/6d54f160179169509245b410e841ee4355937b59))
* cache BibTeX abbreviations across entries ([#151](https://github.com/ibiscite/ibis/issues/151)) ([2c367ac](https://github.com/ibiscite/ibis/commit/2c367ac8ddfbacb299c7ece2130e545496f5d322))
* check Zotero for changes without flashing "Reloading" ([#282](https://github.com/ibiscite/ibis/issues/282)) ([8a9eea2](https://github.com/ibiscite/ibis/commit/8a9eea21804e47e9d7fe15f4984be27761b71daa))
* classify English language tags without case sensitivity ([#382](https://github.com/ibiscite/ibis/issues/382)) ([0483f72](https://github.com/ibiscite/ibis/commit/0483f72dc2c64520460dd5015fb05f8f53350b96))
* clip native macOS picker corners ([#248](https://github.com/ibiscite/ibis/issues/248)) ([36226e3](https://github.com/ibiscite/ibis/commit/36226e31fe2af57d1bfe8747a1955a8a267292ff)), closes [#236](https://github.com/ibiscite/ibis/issues/236)
* default to Ctrl+Shift+Y on Windows and Linux ([#252](https://github.com/ibiscite/ibis/issues/252)) ([3fbfa16](https://github.com/ibiscite/ibis/commit/3fbfa1689bbc5a64e49f18ca49246a6e22b49f28))
* explain libraries with no references ([efbe396](https://github.com/ibiscite/ibis/commit/efbe3963235fe4e1d1faee53dcd67c1a010660b5))
* explain library opening and reloading in the picker ([#204](https://github.com/ibiscite/ibis/issues/204)) ([02af8bc](https://github.com/ibiscite/ibis/commit/02af8bc028bbc69152b7a0ecc5e7e490f15b7968))
* explain settings recovery without overwriting the file ([ffc5d3a](https://github.com/ibiscite/ibis/commit/ffc5d3ade083d8879d41b9e76fa880e6f9ed2597))
* fold search text correctly in non-Latin scripts ([#379](https://github.com/ibiscite/ibis/issues/379)) ([d24ae9b](https://github.com/ibiscite/ibis/commit/d24ae9b3dacb47e4d4ade77311de762f930a2a34))
* guard unbalanced resolved BibTeX values ([#150](https://github.com/ibiscite/ibis/issues/150)) ([d12d5c3](https://github.com/ibiscite/ibis/commit/d12d5c3c6bff2264e6f93059809b64e6899c6178))
* keep caught parser panics private ([#172](https://github.com/ibiscite/ibis/issues/172)) ([f26ed93](https://github.com/ibiscite/ibis/commit/f26ed930b6bfa827b98b438cea1b89840a62a331))
* keep first-run search calm and announce result counts ([#180](https://github.com/ibiscite/ibis/issues/180)) ([0226209](https://github.com/ibiscite/ibis/commit/02262096742e17d35c9be5bcab0e03112735f322))
* keep initial library errors truthful about retained references ([#241](https://github.com/ibiscite/ibis/issues/241)) ([eccdc06](https://github.com/ibiscite/ibis/commit/eccdc0625a9952684701b4cc12ba9f4df270e482))
* keep startup diagnostics private and fallible ([#278](https://github.com/ibiscite/ibis/issues/278)) ([cfd919b](https://github.com/ibiscite/ibis/commit/cfd919b7b5066c5843874335b4c90fda6a2be7b8)), closes [#276](https://github.com/ibiscite/ibis/issues/276)
* keep the picker open while its file dialog is in front ([#87](https://github.com/ibiscite/ibis/issues/87)) ([7a59cb6](https://github.com/ibiscite/ibis/commit/7a59cb6694b9b24293f8bf25727efb7a190fa263))
* keep the Windows picker open when focus returns right after a blur ([#385](https://github.com/ibiscite/ibis/issues/385)) ([3f820a0](https://github.com/ibiscite/ibis/commit/3f820a0153f2e8c917d84e01f67aa6961819d88b))
* keep Typst citation notes as literal text ([#381](https://github.com/ibiscite/ibis/issues/381)) ([b5c2c46](https://github.com/ibiscite/ibis/commit/b5c2c46f9ec1ae3461d467d97828ede3b0b9a478))
* keep Windows WebView2 offline while Ibis runs ([#203](https://github.com/ibiscite/ibis/issues/203)) ([222ae9c](https://github.com/ibiscite/ibis/commit/222ae9c83c5e584e810405621dda0e8c7c9f6568))
* name unavailable libraries and show one recovery message ([0fa071a](https://github.com/ibiscite/ibis/commit/0fa071a12931b67443677e59bc7b66294604067c))
* open the picker on the display with the pointer ([#202](https://github.com/ibiscite/ibis/issues/202)) ([c80d3c3](https://github.com/ibiscite/ibis/commit/c80d3c3e7685d1426a83c1a72e3b458cdd8f08f4))
* preserve combining marks in Pandoc citation keys ([#380](https://github.com/ibiscite/ibis/issues/380)) ([479b150](https://github.com/ibiscite/ibis/commit/479b150f4abd7e95fc6fbdce083f0c0578fa7c0c))
* preserve failed library choices during automatic updates ([#258](https://github.com/ibiscite/ibis/issues/258)) ([08ad683](https://github.com/ibiscite/ibis/commit/08ad68390a8c6564808628faabd597c3bafe2778))
* preserve literal backslashes across text conversion ([#96](https://github.com/ibiscite/ibis/issues/96)) ([8697879](https://github.com/ibiscite/ibis/commit/869787905eedd21ddd49a7d38344ba72d08cc594)), closes [#90](https://github.com/ibiscite/ibis/issues/90)
* preserve positional BibTeX string definitions ([#386](https://github.com/ibiscite/ibis/issues/386)) ([0c412b5](https://github.com/ibiscite/ibis/commit/0c412b5e53217f86009a1b130e5d7864204a32bb))
* preserve Typst notes and unusual citation keys ([5744d9f](https://github.com/ibiscite/ibis/commit/5744d9f7d8c595aa1b2feeae2d031b683fbd247d))
* prevent deeply nested fields from overflowing the stack ([#146](https://github.com/ibiscite/ibis/issues/146)) ([cf5d3ca](https://github.com/ibiscite/ibis/commit/cf5d3ca07e0d64be172cb29061b793a3e5bef096))
* read Zotero items whose CSL JSON arrives as export text ([#297](https://github.com/ibiscite/ibis/issues/297)) ([785d6cf](https://github.com/ibiscite/ibis/commit/785d6cf3a9e32843e5d42f5557030ee4f959c9c8))
* recover incomplete BibTeX entries in linear time ([#147](https://github.com/ibiscite/ibis/issues/147)) ([afa33e6](https://github.com/ibiscite/ibis/commit/afa33e6665548fee996e420ee4f3d592c9b60c9b))
* recover library updates after long file locks ([52d5f42](https://github.com/ibiscite/ibis/commit/52d5f4206e0d9d5bf406f3a27bc3788c233697c1))
* recover missing symlink library targets automatically ([#104](https://github.com/ibiscite/ibis/issues/104)) ([3fcdf66](https://github.com/ibiscite/ibis/commit/3fcdf66e5f42a79006836a852679c6863828b5e0)), closes [#93](https://github.com/ibiscite/ibis/issues/93)
* recover transient library access and stabilize paths ([#173](https://github.com/ibiscite/ibis/issues/173)) ([a059075](https://github.com/ibiscite/ibis/commit/a059075b0aea1b2404d948784603878473f7dcda))
* replace links and the app identifier that use the old organization name ([#121](https://github.com/ibiscite/ibis/issues/121)) ([062861f](https://github.com/ibiscite/ibis/commit/062861ff894e701629eb5562e9b7c4d793b530a4))
* report native desktop failures without stderr panics ([#183](https://github.com/ibiscite/ibis/issues/183)) ([0a33623](https://github.com/ibiscite/ibis/commit/0a3362349eacb0c4348599bbb7446e670e41e1f6))
* report picker command failures and narrow web permissions ([#185](https://github.com/ibiscite/ibis/issues/185)) ([9c8dd02](https://github.com/ibiscite/ibis/commit/9c8dd02a7f6966e63c13ba49a746325ab2baf720))
* report unavailable pointer position once per process ([#218](https://github.com/ibiscite/ibis/issues/218)) ([efd6965](https://github.com/ibiscite/ibis/commit/efd6965dbb7b612f4b2f82451bf8e73665aefd8d))
* report warnings in all JSON output and make terminal output safe ([#71](https://github.com/ibiscite/ibis/issues/71)) ([341839d](https://github.com/ibiscite/ibis/commit/341839d18d9bb31060bfa1a8cf20f71cc2df5a10))
* report when the desktop cannot register the shortcut ([#237](https://github.com/ibiscite/ibis/issues/237)) ([2765abb](https://github.com/ibiscite/ibis/commit/2765abbd7d08f59ba2b6ec54375be6f2509e18a0)), closes [#235](https://github.com/ibiscite/ibis/issues/235)
* resolve BibTeX imports as a checked graph and preserve citation meaning ([#63](https://github.com/ibiscite/ibis/issues/63)) ([e644293](https://github.com/ibiscite/ibis/commit/e6442931f7129933fa5874a0bb9ac4434d643c36))
* restore the desktop build ([a8649ac](https://github.com/ibiscite/ibis/commit/a8649acf33c639dd4c507098584db44c34dba5a2))
* retain case-distinct xdata parents ([#384](https://github.com/ibiscite/ibis/issues/384)) ([4091299](https://github.com/ibiscite/ibis/commit/4091299bb4e32926c423324fdbe58572a2da8aa2))
* retain references with malformed date components ([#165](https://github.com/ibiscite/ibis/issues/165)) ([6576d8c](https://github.com/ibiscite/ibis/commit/6576d8c33a6d771c57a6b6e193b7e29846d01001))
* retain references with overflowing uncertain dates ([#115](https://github.com/ibiscite/ibis/issues/115)) ([44e0899](https://github.com/ibiscite/ibis/commit/44e0899d7b80bb78988cb99fdec77af5955266b6))
* retain references with unsafe separate date parts ([#117](https://github.com/ibiscite/ibis/issues/117)) ([e7450ee](https://github.com/ibiscite/ibis/commit/e7450ee0655ce9d12d01231f9799f1173ab542f1)), closes [#113](https://github.com/ibiscite/ibis/issues/113)
* retry briefly when WebView2 still holds a gallery profile ([#317](https://github.com/ibiscite/ibis/issues/317)) ([0d6d678](https://github.com/ibiscite/ibis/commit/0d6d6781e70c50e4a3e5551add309e8a264192f4))
* return application focus when the picker hides ([#206](https://github.com/ibiscite/ibis/issues/206)) ([2153523](https://github.com/ibiscite/ibis/commit/21535237fa283b5fa508a0bee7e5e79525883422))
* reuse clean inheritance parents across roots ([#156](https://github.com/ibiscite/ibis/issues/156)) ([863893b](https://github.com/ibiscite/ibis/commit/863893b0a9e579d0e9295b6bb61576cd9bf7eb26))
* scan author whitespace runs once ([#153](https://github.com/ibiscite/ibis/issues/153)) ([3526411](https://github.com/ibiscite/ibis/commit/35264112a827bafb5d60aeaedd7b9362c7796ce8))
* separate combobox focus from citation selection ([#181](https://github.com/ibiscite/ibis/issues/181)) ([f873888](https://github.com/ibiscite/ibis/commit/f873888a57bb8ef9441e7222fd46374696c1de6a))
* settle macOS smoke typing and synthetic editor windows ([#411](https://github.com/ibiscite/ibis/issues/411)) ([8217c3b](https://github.com/ibiscite/ibis/commit/8217c3ba7746dc88c56918907ef0959de6ad5142))
* show the macOS picker as a non-activating panel ([#214](https://github.com/ibiscite/ibis/issues/214)) ([b615c5e](https://github.com/ibiscite/ibis/commit/b615c5e14fe6ffb0bbe6aa7628076ab824135b08))
* size load budgets for practical large libraries ([#157](https://github.com/ibiscite/ibis/issues/157)) ([79eac38](https://github.com/ibiscite/ibis/commit/79eac3833642c39b4b062fa2c809b0858c8cb229))
* skip a Zotero item that cannot be exported instead of failing the library ([#412](https://github.com/ibiscite/ibis/issues/412)) ([e9d050a](https://github.com/ibiscite/ibis/commit/e9d050ad8a9bf8ddb3566fee905d761dea25003a))
* skip parsing an unchanged library when attaching its watcher ([#205](https://github.com/ibiscite/ibis/issues/205)) ([a98a988](https://github.com/ibiscite/ibis/commit/a98a98878ad8b7c4d589a9a0067a779fe8a2afee))
* synchronize release workspace lock versions ([#107](https://github.com/ibiscite/ibis/issues/107)) ([4f45649](https://github.com/ibiscite/ibis/commit/4f4564992a1778e219ffe88f218033e699892c2a)), closes [#106](https://github.com/ibiscite/ibis/issues/106)
* update the Zotero crate lock version during releases ([#277](https://github.com/ibiscite/ibis/issues/277)) ([89d123f](https://github.com/ibiscite/ibis/commit/89d123fd9ac4ab2d0029d2e862742431768c4763)), closes [#275](https://github.com/ibiscite/ibis/issues/275)
* use the bounded core loader for CLI libraries ([#168](https://github.com/ibiscite/ibis/issues/168)) ([deaaabc](https://github.com/ibiscite/ibis/commit/deaaabcc025c641a006f09762ad9c7433c4d9796))
* use X11 keyboard focus when toggling the picker ([#234](https://github.com/ibiscite/ibis/issues/234)) ([a736474](https://github.com/ibiscite/ibis/commit/a736474aec1724165e10b8ac7587e7abf590e6ec)), closes [#233](https://github.com/ibiscite/ibis/issues/233)
* validate Windows offline process creation identities ([#251](https://github.com/ibiscite/ibis/issues/251)) ([904b528](https://github.com/ibiscite/ibis/commit/904b528d96fc035ae886bda79c176833dd0fc3fc))
* warn on entry types broken by closing braces ([#177](https://github.com/ibiscite/ibis/issues/177)) ([bfbab66](https://github.com/ibiscite/ibis/commit/bfbab66bd5d2aba7680fbeadc7cce11c8deb1ae1))


### Performance

* index the desktop library once and open it off the main thread ([#74](https://github.com/ibiscite/ibis/issues/74)) ([6615a95](https://github.com/ibiscite/ibis/commit/6615a95596b946c692ceeb7d7e2f9a21cb325cd3))


### Documentation

* align issue management with standing authorization ([#212](https://github.com/ibiscite/ibis/issues/212)) ([da1d4c4](https://github.com/ibiscite/ibis/commit/da1d4c48b26f90984babf3b095825118c9f67def))
* clarify Windows setup and citation checks ([852dadc](https://github.com/ibiscite/ibis/commit/852dadcc81249b7a8c0c28a24f1608ea84e9f93a))
* count only work in progress toward the agent pull request limit ([#161](https://github.com/ibiscite/ibis/issues/161)) ([92ff794](https://github.com/ibiscite/ibis/commit/92ff794927d9a7cfb0e3e09b545bf058f30dc53d))
* decide signed, opt-in in-app updates with separate Nightly app ([#295](https://github.com/ibiscite/ibis/issues/295)) ([74332be](https://github.com/ibiscite/ibis/commit/74332be62f0be2bdcf0fd1e25d14b039851e7d93)), closes [#294](https://github.com/ibiscite/ibis/issues/294)
* describe the autonomous agent workflow and correct outdated pages ([#82](https://github.com/ibiscite/ibis/issues/82)) ([6694bb4](https://github.com/ibiscite/ibis/commit/6694bb41490718338eeb1ff63f7f54fe417e812c))
* explain how to use Ibis with Zotero through a kept-updated export ([#250](https://github.com/ibiscite/ibis/issues/250)) ([67c7870](https://github.com/ibiscite/ibis/commit/67c78708b758486eebbab683c6fac660f3cb31eb))
* explain the Windows WebView2 installation download ([48f4ffa](https://github.com/ibiscite/ibis/commit/48f4ffa8497ba40b7619dc7233301f667240d2dd))
* fix a code-tour test command and explain its terms ([#166](https://github.com/ibiscite/ibis/issues/166)) ([7157573](https://github.com/ibiscite/ibis/commit/7157573e64e7e3a7caf083e2eab06cc068ffa55e))
* let agents push unfinished work as drafts ([#148](https://github.com/ibiscite/ibis/issues/148)) ([eb7bd59](https://github.com/ibiscite/ibis/commit/eb7bd5937eebacbdce7cf47924bd4c7378fa3004))
* make 0.2 the shared preview with redesign, Zotero groups and safe updates ([#300](https://github.com/ibiscite/ibis/issues/300)) ([519b591](https://github.com/ibiscite/ibis/commit/519b591e887def493460587e06338ba1b9e98c89))
* make agent work reviewable, ordered and explainable ([#123](https://github.com/ibiscite/ibis/issues/123)) ([a31e4c0](https://github.com/ibiscite/ibis/commit/a31e4c0df14751cc1738b88d743be84740275d7a))
* name the default picker shortcut in the README ([#270](https://github.com/ibiscite/ibis/issues/270)) ([75a4ec1](https://github.com/ibiscite/ibis/commit/75a4ec1a43187598b1a36e2bb834454039bfcfe5))
* place researched features on the roadmap and list what is not planned ([#362](https://github.com/ibiscite/ibis/issues/362)) ([5c18bcf](https://github.com/ibiscite/ibis/commit/5c18bcf6dd96343c8eaaba46505a189cc4333445))
* record standing maintainer authorization for agents ([#187](https://github.com/ibiscite/ibis/issues/187)) ([ec369f0](https://github.com/ibiscite/ibis/commit/ec369f06d3125578d57e04efdb9b5811a52d8664))
* record the agreed picker design and window behaviour ([#242](https://github.com/ibiscite/ibis/issues/242)) ([cacca0e](https://github.com/ibiscite/ibis/commit/cacca0e7d9d3be4b8399282bb719d1b81397a64e))
* record the settings format and recovery contract ([#169](https://github.com/ibiscite/ibis/issues/169)) ([06efbca](https://github.com/ibiscite/ibis/commit/06efbca041fbba80e0d2ae12fa591d944cc686f9))
* refocus the roadmap on essentials ([#143](https://github.com/ibiscite/ibis/issues/143)) ([a03d81a](https://github.com/ibiscite/ibis/commit/a03d81ab6b7cc81f08f76e2fddb70f1d6b6fbac4))
* say the picker reads Zotero directly in the README status ([#280](https://github.com/ibiscite/ibis/issues/280)) ([0759da9](https://github.com/ibiscite/ibis/commit/0759da9cb98055e578d91939e02cde3bc3e3c334))
* set up development on Windows, macOS and Linux ([#125](https://github.com/ibiscite/ibis/issues/125)) ([fb5a53f](https://github.com/ibiscite/ibis/commit/fb5a53f6103d29ffa8d40b1044adb0f219b7019c))
* shorten the hand checks to a manual-only list ([#328](https://github.com/ibiscite/ibis/issues/328)) ([7440e19](https://github.com/ibiscite/ibis/commit/7440e1993fcb0330bcb00b6e074efa6c6b38e628))
* tighten agent rules and correct stale facts ([#318](https://github.com/ibiscite/ibis/issues/318)) ([ae1249d](https://github.com/ibiscite/ibis/commit/ae1249da702cb3bf8545db5f12be11090bd4299b))
* trace current picker code paths for maintainers ([#160](https://github.com/ibiscite/ibis/issues/160)) ([ec2c7e4](https://github.com/ibiscite/ibis/commit/ec2c7e45b2a0a58bafd372ba00623abeb344389d))

## Changelog

All notable changes to this project are documented in this file. Entries are generated from [Conventional Commits](https://www.conventionalcommits.org/) when a release is made, and versions follow [Semantic Versioning](https://semver.org/).
