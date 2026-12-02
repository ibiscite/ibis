// The files node scripts/gen.mjs writes. CI selection reads this list, so it
// lives apart from the generators: the planner loads no code that
// .github/review-paths exempts from review.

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
  cli: "docs/cli.md",
  bindings: "apps/desktop/src/bindings.ts",
});

/** Made from docs/parity-native.json alone; the script tests compare it on every pull request. */
export const PARITY_PAGE = "docs/native-parity.md";
