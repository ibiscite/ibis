// Files derived from the crates' output, in generation order.
// Run `node scripts/gen.mjs --check` to compare them with fresh output.
export const OUTPUTS = Object.freeze({
  engineSchema: "fixtures/engine-contract.schema.json",
  mcpTools: "fixtures/mcp-tools.json",
  engineSwift: "native/macos/Sources/IbisNative/EngineContract.swift",
  pickerWords: "native/macos/Sources/IbisNative/PickerWords.swift",
  macSystemWords: "native/macos/SystemWords.json",
  macInfo: "native/macos/Info.plist",
  macSettings: "native/macos/Sources/IbisNative/Settings/SettingsDeclaration.swift",
  windowsContract: "native/windows/IbisPicker/EngineContract.g.cs",
  windowsSettings: "native/windows/IbisPicker/SettingsContract.g.cs",
  macLayout: "native/macos/Sources/IbisNative/Picker/LayoutTokens.swift",
  windowsLayout: "native/windows/IbisPicker/LayoutTokens.g.cs",
  linuxRequests: "native/linux/src/engine/requests.rs",
  linuxLayout: "native/linux/src/layout_tokens.rs",
  windowsDesign: "native/windows/IbisPicker/DesignTokens.g.xaml",
  windowsInsets: "native/windows/IbisPicker/DesignInsets.g.xaml",
  linuxDesign: "native/linux/src/tokens.css",
  cli: "docs/cli.md",
  obsidianPlugin: "plugins/obsidian/main.js",
  wordDeadlines: "plugins/word/deadlines.generated.mjs",
  wordPickerInputs: "plugins/word/picker-inputs.generated.mjs",
  wordActionErrors: "plugins/word/action-errors.generated.mjs",
});

/** Written by each build of the app and ignored by Git: 35,000 lines that every
 * change of the contract would rewrite, so that no two could merge together. */
export const MADE_WITH_THE_APP = new Set([
  OUTPUTS.engineSwift, OUTPUTS.pickerWords, OUTPUTS.macSettings, OUTPUTS.windowsContract, OUTPUTS.windowsSettings,
]);
