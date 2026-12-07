// The files node scripts/gen.mjs writes. CI selection reads this list, so it
// lives apart from the generators.

/**
 * Every file gen.mjs derives from the crates' output, in the order it writes
 * them. A hand edit to any of them runs the check that regenerates and compares it.
 */
export const OUTPUTS = Object.freeze({
  engineSchema: "fixtures/engine-contract.schema.json",
  mcpTools: "fixtures/mcp-tools.json",
  cliSchema: "fixtures/cli-schema.json",
  cliSurface: "fixtures/cli-surface.json",
  engineSwift: "native/macos/Sources/IbisNative/EngineContract.swift",
  pickerWords: "native/macos/Sources/IbisNative/PickerWords.swift",
  macSettings: "native/macos/Sources/IbisNative/Settings/SettingsDeclaration.swift",
  windowsContract: "native/windows/IbisPicker/EngineContract.g.cs",
  windowsSettings: "native/windows/IbisPicker/SettingsContract.g.cs",
  macLayout: "native/macos/Sources/IbisNative/Picker/LayoutTokens.swift",
  windowsLayout: "native/windows/IbisPicker/LayoutTokens.g.cs",
  linuxLayout: "native/linux/src/layout_tokens.rs",
  cli: "docs/cli.md",
});

/** Made from docs/parity-native.json alone; the script tests compare it on every pull request. */
export const PARITY_PAGE = "docs/native-parity.md";
