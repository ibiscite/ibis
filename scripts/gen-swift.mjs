import { contractShapes, uniqueNames } from "./gen-contract.mjs";

const camel = (name) => name.replace(/[-_]([a-zA-Z])/g, (_, letter) => letter.toUpperCase());
const identifier = /^[a-zA-Z_]\w*$/;
// Swift's reserved words, which a wire name such as `private` must escape.
const keywords = new Set([
  "Any", "Self", "as", "associatedtype", "break", "case", "catch", "class", "continue", "default", "defer", "deinit",
  "do", "else", "enum", "extension", "fallthrough", "false", "fileprivate", "for", "func", "guard", "if", "import",
  "in", "init", "inout", "internal", "is", "let", "nil", "operator", "private", "protocol", "public",
  "repeat", "rethrows", "return", "self", "static", "struct", "subscript", "super", "switch", "throw", "throws",
  "true", "try", "typealias", "var", "where", "while",
]);
export function fieldName(wire) {
  const name = camel(wire);
  if (!identifier.test(name)) throw new Error(`invalid Swift name ${wire}`);
  return keywords.has(name) ? `\`${name}\`` : name;
}

function type(shape) {
  switch (shape.kind) {
    case "ref": return shape.name;
    case "optional": return `${type(shape.inner)}?`;
    case "string": return "String";
    case "boolean": return "Bool";
    case "integer": return shape.unsigned ? "UInt64" : "Int64";
    case "array": return `[${type(shape.inner)}]`;
    default: throw new Error(`unsupported picker property ${shape.kind}`);
  }
}

function declaration(name, shape, decodable) {
  switch (shape.kind) {
    case "enum": {
      uniqueNames(name, shape.values, (wire) => fieldName(wire.replaceAll("/", "-")));
      const cases = shape.values.map((wire) => `    case ${fieldName(wire.replaceAll("/", "-"))} = ${JSON.stringify(wire)}`);
      return `enum ${name}: String, Codable, Hashable, Sendable {\n${cases.join("\n")}\n}`;
    }
    case "union": return taggedUnion(name, shape, decodable);
    case "record": {
      uniqueNames(name, shape.fields.map(({ wire }) => wire), fieldName);
      const fields = shape.fields.map(({ wire, type: field }) =>
        ({ wire, name: fieldName(wire), line: `    let ${fieldName(wire)}: ${type(field)}` }));
      const codingKeys = fields.some(({ wire, name }) => wire !== name) ? [
        "",
        "    enum CodingKeys: String, CodingKey {",
        ...fields.map(({ wire, name }) => `        case ${name} = ${JSON.stringify(wire)}`),
        "    }",
      ] : [];
      return [`struct ${name}: Codable, Hashable, Sendable {`, ...fields.map(({ line }) => line), ...codingKeys, "}"].join("\n");
    }
    case "scalars": return scalarCases(name, shape.kinds);
    case "alias": return `typealias ${name} = ${type(shape.type)}`;
    default: throw new Error(`unsupported picker type ${shape.kind}`);
  }
}

const scalars = { boolean: "Bool", string: "String", integer: "Int64" };

// One case per scalar kind, decoded by trying each in turn.
function scalarCases(name, kinds) {
  return [
    `enum ${name}: Codable, Hashable, Sendable {`,
    ...kinds.map((kind) => `    case ${kind}(${scalars[kind]})`),
    "",
    "    init(from decoder: Decoder) throws {",
    "        let container = try decoder.singleValueContainer()",
    ...kinds.slice(0, -1).map((kind) =>
      `        if let value = try? container.decode(${scalars[kind]}.self) { self = .${kind}(value); return }`),
    `        self = .${kinds.at(-1)}(try container.decode(${scalars[kinds.at(-1)]}.self))`,
    "    }",
    "",
    "    func encode(to encoder: Encoder) throws {",
    "        var container = encoder.singleValueContainer()",
    "        switch self {",
    ...kinds.map((kind) => `        case let .${kind}(value): try container.encode(value)`),
    "        }",
    "    }",
    "}",
  ].join("\n");
}

// Internally tagged enums share the same representation in both directions.
function taggedUnion(name, { tag, variants }, decodable) {
  uniqueNames(name, variants.map(({ wire }) => wire), fieldName);
  const keys = new Map([[tag, fieldName(tag)]]);
  const cases = variants.map(({ wire, fields }) => {
    for (const field of fields) keys.set(field.wire, fieldName(field.wire));
    return { wire, name: fieldName(wire), fields: fields.map((field) => ({ name: fieldName(field.wire), type: type(field.type) })) };
  });
  uniqueNames(name + ".CodingKeys", [...keys.keys()], fieldName);
  const lines = cases.map(({ name, fields }) => fields.length
    ? `    case ${name}(${fields.map((field) => `${field.name}: ${field.type}`).join(", ")})`
    : `    case ${name}`);
  const encodes = cases.map(({ wire, name, fields }) => [
    fields.length ? `        case let .${name}(${fields.map((field) => field.name).join(", ")}):` : `        case .${name}:`,
    `            try container.encode(${JSON.stringify(wire)}, forKey: .${fieldName(tag)})`,
    ...fields.map((field) => field.type.endsWith("?")
      ? `            try container.encodeIfPresent(${field.name}, forKey: .${field.name})`
      : `            try container.encode(${field.name}, forKey: .${field.name})`),
  ].join("\n"));
  const decodes = cases.map(({ wire, name, fields }) => {
    const args = fields.map(({ name, type }) => {
      const optional = type.endsWith("?");
      const decode = optional ? "decodeIfPresent" : "decode";
      return `${name}: try container.${decode}(${optional ? type.slice(0, -1) : type}.self, forKey: .${name})`;
    });
    return `        case ${JSON.stringify(wire)}: self = .${name}${args.length ? `(${args.join(", ")})` : ""}`;
  });
  return [
    `enum ${name}: ${decodable ? "Codable" : "Encodable"}, Hashable, Sendable {`,
    ...lines,
    "",
    "    private enum CodingKeys: String, CodingKey {",
    ...[...keys].map(([wire, key]) => `        case ${key} = ${JSON.stringify(wire)}`),
    "    }",
    "",
    ...(decodable ? [
      "    init(from decoder: Decoder) throws {",
      "        let container = try decoder.container(keyedBy: CodingKeys.self)",
      `        switch try container.decode(String.self, forKey: .${fieldName(tag)}) {`,
      ...decodes,
      `        default: throw DecodingError.dataCorruptedError(forKey: .${fieldName(tag)}, in: container, debugDescription: "Unknown ${name}")`,
      "        }",
      "    }",
      "",
    ] : []),
    "    func encode(to encoder: Encoder) throws {",
    "        var container = encoder.container(keyedBy: CodingKeys.self)",
    "        switch self {",
    ...encodes,
    "        }",
    "    }",
    "}",
  ].join("\n");
}

export function swiftBindings(schemas, publicDeadlines, adjacent, actionIds, { passive = [], row_actions: rowActions = [] } = {}) {
  const { methods, types } = contractShapes(schemas);
  // Replies, errors, news and values embedded in Codable records need a decoder.
  const decodable = new Set(schemas.flatMap(({ params, result, error, news }) => [
    ...Object.keys(params.$defs ?? {}),
    ...[result, error, news].filter(Boolean).flatMap(({ title, $defs }) => [title, ...Object.keys($defs ?? {})]),
  ]));
  // Named for the method, so a request type can be named for what it holds.
  const methodName = (method) => `${method.split("/").map((part) => camel(part[0].toUpperCase() + part.slice(1))).join("")}Method`;
  const symbols = new Set(types.map(({ name }) => name));
  const rpcNames = uniqueNames("Swift methods", methods.map(({ method }) => method), methodName);
  for (const symbol of ["ActionId", "PickerRPC", "ReconnectableRPC", ...rpcNames]) {
    if (symbols.has(symbol)) throw new Error(`Swift type name collision: ${symbol}`);
    symbols.add(symbol);
  }
  const calls = methods.map(({ method, action, turn, deadlineMs, docs, params, result }) => {
    const name = methodName(method);
    return [
      ...docs.split("\n").filter(Boolean).map((line) => `/// ${line.trim()}`),
      `enum ${name}: ${turn === "read" ? "ReconnectableRPC" : "PickerRPC"} {`,
      ...(action ? [`    static let action = ActionId.${fieldName(action.replaceAll("/", "-"))}`] : []),
      `    static let name = ${action ? "action.rawValue" : JSON.stringify(method)}`,
      `    static let deadlineMs = ${deadlineMs}`,
      `    typealias Parameters = ${params}`,
      `    typealias Reply = ${result}`,
      "}",
    ].join("\n");
  });
  return [
    "// Generated by node scripts/gen.mjs from the engine's picker method schemas. Do not edit.",
    "protocol PickerRPC {\n    static var name: String { get }\n    static var deadlineMs: Int { get }\n    associatedtype Parameters: Encodable\n    associatedtype Reply: Decodable\n}",
    "/// A method that only reads, or opens again: safe to send again after a reconnect.\nprotocol ReconnectableRPC: PickerRPC {}",
    ["let publicDeadlines: [String: Int] = [",
      ...Object.entries(publicDeadlines).map(([name, ms]) => "    " + JSON.stringify(name) + ": " + ms + ","),
      "]"].join("\n"),
    declaration("ActionId", { kind: "enum", values: actionIds }, true),
    ...calls,
    ...schemas.filter(({ minimum }) => minimum).map(({ minimum, held_failure }) => [
      "extension DeliveryReceipt {",
      "    static func disconnected(_ effect: DeliveryEffect, held: Bool) -> Self {",
      "        let word: PickerWord = switch effect {",
      ...minimum.map(([{ outcome, send, copied, reason, uncertainty }, word]) => {
        const pattern = send ? `(${copied}, .${fieldName(send)})` :
          reason || uncertainty ? `(.${fieldName(reason ?? uncertainty)})` : "";
        const label = outcome === "write-failed" ? `held ? .${held_failure} : .${word}` : `.${word}`;
        return `        case .${fieldName(outcome)}${pattern}: ${label}`;
      }),
      "        }",
      "        let keepDraft = switch effect {",
      ...minimum.filter(([, , keep]) => keep).map(([{ outcome, reason }]) =>
        `        case .${fieldName(outcome)}${reason ? `(.${fieldName(reason)})` : ""}: true`),
      "        default: false",
      "        }",
      "        return Self(copiedText: nil, countsForLogin: false, effect: effect, fix: nil, keepDraft: keepDraft, needsAttention: true, sayOutside: true, show: true, text: PickerWords.text(word))",
      "    }",
      "}",
    ].join("\n")),
    [
      "extension EngineClient {",
      ...methods.filter(({ turn, method }) => turn !== "held" && !method.startsWith("preview/")).map(({ method, turn, params, result }) => {
        const name = methodName(method);
        return `    func request${name.slice(0, -6)}(_ request: ${params}) async throws -> ${result} {\n` +
          `        try await ${turn === "read" ? "sendRead" : "sendChange"}(${name}.self, request)\n    }`;
      }),
      "}",
    ].join("\n"),
    [
      "extension PreviewClient {",
      ...methods.filter(({ method }) => method.startsWith("preview/")).map(({ method, params, result }) => {
        const name = methodName(method);
        return `    func request${name.slice(0, -6)}(_ params: ${params}, opening: Bool = false, document: PreviewDocumentHandle? = nil) async throws -> ${result} {\n` +
          `        try await request(${name}.self, params, opening: opening, document: document)\n    }`;
      }),
      "}",
    ].join("\n"),
    [
      "/// Every shell method, so the contract fixture tests decode each captured reply by its own type.",
      "let pickerMethods: [any PickerRPC.Type] = [",
      ...methods.map(({ method }) => `    ${methodName(method)}.self,`),
      "]",
    ].join("\n"),
    ...types.map(({ name, shape }) => declaration(name, shape, decodable.has(name))),
    ...rowActions.map(([fact, actions]) => [
      "extension PickerRowAction {",
      `    var ${fieldName(fact)}: Bool { [${actions.map((wire) => "." + fieldName(wire)).join(", ")}].contains(self) }`,
      "}",
    ].join("\n")),
    [
      "extension PickerIntent {",
      "    var isPassive: Bool {",
      "        switch self {",
      ...passive.map(([variant, guards]) => {
        const name = fieldName(variant[0].toLowerCase() + variant.slice(1));
        if (!guards.length) return `        case .${name}: true`;
        const fields = types.find(({ name }) => name === "PickerIntent").shape.variants
          .find(({ wire }) => fieldName(wire) === name).fields;
        const match = fields.map(({ wire }) => {
          const value = guards.find(([key]) => key === wire)?.[1];
          return value ? "." + fieldName(value[0].toLowerCase() + value.slice(1)) : "_";
        });
        return `        case .${name}(${match.join(", ")}): true`;
      }),
      "        default: false",
      "        }",
      "    }",
      "    func replacesAdjacent(_ earlier: PickerIntent) -> Bool {",
      "        switch (self, earlier) {",
      ...adjacent.map(({ wire, fields, keys }) => {
        const name = fieldName(wire);
        if (!keys.length) return `        case (.${name}, .${name}): true`;
        const pattern = (prefix) => `.${name}(${fields.map(({ wire }) =>
          keys.includes(wire) ? prefix + fieldName(wire) : "_").join(", ")})`;
        return `        case let (${pattern("next_")}, ${pattern("prior_")}):\n` +
          "            " + keys.map((key) => `next_${fieldName(key)} == prior_${fieldName(key)}`).join(" && ");
      }),
      "        default: false",
      "        }",
      "    }",
      "}",
    ].join("\n"),
    "",
  ].join("\n\n");
}

/** The name macOS gives a language's localization: English is "en"; every
 * other tag in the list already is one, such as zh-Hans or pt-BR. */
export function appleLocalization(tag) {
  return tag === "en-US" ? "en" : tag;
}

/** The strings macOS reads for Shortcuts, App Intents and the control, by
 * localization and strings file; native-macos.sh writes each as a .strings. */
export function systemWords(languages) {
  const apple = Object.fromEntries(Object.entries(languages).map(([tag, tables]) => [appleLocalization(tag), tables]));
  return `${JSON.stringify(apple, null, 2)}\n`;
}

export function swiftWords(languages, directions = {}) {
  const labels = Object.keys(languages["en-US"]);
  uniqueNames("picker word name collision", labels, fieldName);
  const dictionaries = Object.entries(languages).map(([language, words]) => {
    if (Object.keys(words).join() !== labels.join()) throw new Error(`picker words differ for ${language}`);
    if (Object.values(words).some((value) => !value || /^picker-/.test(value))) {
      throw new Error(`missing picker words in ${language}`);
    }
    // A Fluent variable left in a word means the engine was not given it: Swift fills only
    // {IBIS_VALUE}, so the person would read the variable's name.
    const unfilled = Object.entries(words).find(([, value]) => /\{\s*\$/.test(value));
    if (unfilled) throw new Error(`picker word ${unfilled[0]} in ${language} leaves a variable unfilled: ${unfilled[1]}`);
    return [
      `        .${fieldName(language)}: [`,
      ...labels.map((word) => `            .${fieldName(word)}: ${JSON.stringify(words[word])},`),
      "        ],",
    ].join("\n");
  });
  return [
    "// Generated by node scripts/gen.mjs from the Fluent catalogue. Do not edit.",
    "import CIbisNative",
    "import Foundation",
    "",
    "enum PickerWord {",
    ...labels.map((word) => `    case ${fieldName(word)}`),
    "}",
    "",
    "enum PickerWords {",
    "    /// The localization macOS picked for the app, from the system's languages",
    "    /// and the one picked for Ibis in System Settings, so",
    "    /// Ibis's windows match what macOS words from the app's .lproj folders.",
    "    /// A build without them, such as the tests, asks the engine instead.",
    "    static let language = language(in: .main) ?? negotiate(Locale.preferredLanguages)",
    "",
    "    /// The language of the localization macOS picks from `bundle`, if it has more than one.",
    "    static func language(in bundle: Bundle) -> Language? {",
    '        guard bundle.localizations.filter({ $0 != "Base" }).count > 1,',
    "              let picked = bundle.preferredLocalizations.first else { return nil }",
    "        return negotiate([picked])",
    "    }",
    "",
    "    /// Whether the interface language runs right to left.",
    `    static let rightToLeft = ibis_native_pseudo_right_to_left() || ([${Object.keys(languages).filter((tag) => directions[tag] === "right-to-left").map((tag) => `.${fieldName(tag)}`).join(", ")}] as Set<Language>).contains(language)`,
    "",
    "    /// Lays AppKit and SwiftUI out in the interface language's direction,",
    "    /// whatever the system's language: call it before NSApplication starts.",
    "    /// AppKit reads these keys only from the argument domain or the app's",
    "    /// saved defaults, so they go in the argument domain for this launch and",
    "    /// nothing is saved. A launch argument such as the review shots' wins.",
    "    static func useDirection() {",
    "        let defaults = UserDefaults.standard",
    "        var arguments = defaults.volatileDomain(forName: UserDefaults.argumentDomain)",
    '        for key in ["AppleTextDirection", "NSForceRightToLeftWritingDirection"] where arguments[key] == nil {',
    "            arguments[key] = rightToLeft",
    "        }",
    "        defaults.setVolatileDomain(arguments, forName: UserDefaults.argumentDomain)",
    "    }",
    "",
    "    /// The engine's choice for these tags, best first, so the words shown",
    "    /// before the engine starts are in the language it will choose.",
    "    static func negotiate(_ preferred: [String]) -> Language {",
    "        guard let json = try? JSONEncoder().encode(preferred) else { return .enUS }",
    "        var bytes = [UInt8](repeating: 0, count: 64)",
    "        let length = withUtf8(String(decoding: json, as: UTF8.self)) { preferred in",
    "            ibis_native_language(preferred, &bytes, bytes.count)",
    "        }",
    "        return Language(rawValue: String(decoding: bytes.prefix(length), as: UTF8.self)) ?? .enUS",
    "    }",
    "",
    "    static func text(_ key: PickerWord, _ value: String? = nil) -> String {",
    "        text(key, value, in: language)",
    "    }",
    "",
    "    static func text(_ key: PickerWord, _ value: String? = nil, in language: Language) -> String {",
    '        let template = pseudo(words[language]?[key] ?? "")',
    '        return value.map { template.replacingOccurrences(of: "{IBIS_VALUE}", with: $0) } ?? template',
    "    }",
    "",
    "    /// A pseudo-language for review, when IBIS_PSEUDO_LANGUAGE names one.",
    "    private static let pseudoOn = ibis_native_pseudo_on()",
    "",
    "    /// The template in the pseudo-language that is on, placeholders kept.",
    "    static func pseudo(_ template: String) -> String {",
    "        guard pseudoOn, !template.isEmpty else { return template }",
    "        var bytes = [UInt8](repeating: 0, count: template.utf8.count * 8 + 16)",
    "        let length = withUtf8(template) { ibis_native_pseudo($0, &bytes, bytes.count) }",
    "        return length == 0 ? template : String(decoding: bytes.prefix(length), as: UTF8.self)",
    "    }",
    "",
    "    private static let words: [Language: [PickerWord: String]] = [",
    ...dictionaries,
    "    ]",
    "}",
    "",
  ].join("\n");
}
