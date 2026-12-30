import { uniqueNames } from "./gen-contract.mjs";
import { fieldName as swift } from "./gen-swift.mjs";

// The settings declaration is compiled into native values. The schema defines
// both the types and the constructors, so no shell parses its shape at startup.
const quoted = JSON.stringify;
const camel = (id) => id.replace(/[-_]([a-z])/g, (_, letter) => letter.toUpperCase());
const pascal = (id) => { const name = camel(id); return name[0].toUpperCase() + name.slice(1); };


function shape(schema) {
  if (schema.$ref) return { kind: "ref", name: schema.$ref.replace(/^#\/\$defs\//, "") };
  if (Array.isArray(schema.type) && schema.type.length === 2 && schema.type.includes("null")) {
    return { kind: "optional", inner: shape({ ...schema, type: schema.type.find((type) => type !== "null") }) };
  }
  if (schema.anyOf?.length === 2 && schema.anyOf.some((part) => part.type === "null")) {
    return { kind: "optional", inner: shape(schema.anyOf.find((part) => part.type !== "null")) };
  }
  if (schema.type === "array") return { kind: "array", inner: shape(schema.items) };
  const tags = schema.oneOf ?? [schema];
  if (tags.every((variant) => typeof variant.properties?.kind?.const === "string")) {
    return { kind: "union", variants: tags.map((variant) => ({
      tag: variant.properties.kind.const, fields: fields(variant).filter(({ key }) => key !== "kind"),
    })) };
  }
  const strings = (part) => typeof part.const === "string" ? [part.const]
    : part.type === "string" && part.enum;
  const ids = tags.every(strings) ? tags.flatMap(strings) : null;
  if (ids?.every((id) => typeof id === "string")) return { kind: "enum", ids };
  if (schema.type === "object" && schema.properties) return { kind: "record", fields: fields(schema) };
  if (["string", "boolean", "integer"].includes(schema.type)) return { kind: schema.type };
  throw new Error(`unsupported settings schema ${quoted(schema)}`);
}

function fields({ properties, required = [] }) {
  return Object.entries(properties).map(([key, schema]) => {
    const type = shape(schema);
    return { key, type: required.includes(key) || type.kind === "optional" ? type : { kind: "optional", inner: type } };
  });
}

function mapType(type, windows) {
  switch (type.kind) {
    case "ref": return type.name;
    case "optional": return `${mapType(type.inner, windows)}?`;
    case "array": return windows ? `${mapType(type.inner, windows)}[]` : `[${mapType(type.inner, windows)}]`;
    case "string": return windows ? "string" : "String";
    case "boolean": return windows ? "bool" : "Bool";
    case "integer": return windows ? "long" : "Int";
    default: throw new Error(`expected a settings field type, received ${type.kind}`);
  }
}

function declaration(name, type, windows) {
  const member = windows ? pascal : swift;
  const checkFields = (scope, fields) => uniqueNames(scope, fields.map(({ key }) => key), member);
  const swiftField = ({ key, type }) => `${swift(key)}: ${mapType(type, false)}`;
  const csharpFields = (fields) => fields.map(({ key, type }) => `${mapType(type, true)} ${pascal(key)}`).join(", ");
  switch (type.kind) {
    case "enum":
      uniqueNames(name, type.ids, member);
      return windows ? `internal enum ${name} { ${type.ids.map(pascal).join(", ")} }`
        : `enum ${name}: String, Hashable, Sendable {\n${type.ids.map((id) => `    case ${swift(id)} = ${quoted(id)}`).join("\n")}\n}`;
    case "record":
      checkFields(name, type.fields);
      return windows ? `internal sealed record ${name}(${csharpFields(type.fields)});`
        : `struct ${name}: Hashable, Sendable {\n${type.fields.map((field) => `    let ${swiftField(field)}`).join("\n")}\n}`;
    case "union": {
      uniqueNames(name, type.variants.map(({ tag }) => tag), member);
      for (const { tag, fields } of type.variants) checkFields(name + "." + tag, fields);
      const handlers = type.variants.map(({ tag }) => `System.Action<${pascal(tag)}> on${pascal(tag)}`).join(", ");
      const cases = type.variants.map(({ tag, fields }) => windows
        ? `    internal sealed record ${pascal(tag)}${fields.length ? `(${csharpFields(fields)})` : ""} : ${name} {
        internal override void Match(${handlers}) => on${pascal(tag)}(this);
    }`
        : `    case ${swift(tag)}${fields.length ? `(${fields.map(swiftField).join(", ")})` : ""}`);
      return [windows ? `internal abstract record ${name} {` : `enum ${name}: Hashable, Sendable {`,
        ...(windows ? [`    internal abstract void Match(${handlers});`] : []), ...cases, "}"].join("\n");
    }
    default: throw new Error(`expected a named settings type, received ${type.kind}`);
  }
}

function literal(type, value, models, windows, name, depth = 2) {
  const render = (type, value) => literal(type, value, models, windows, undefined, depth + 1);
  function list(open, items, close) {
    if (!items.length) return open + close;
    const inline = items.join(", ");
    if (!inline.includes("\n") && inline.length < 72) return open + inline + close;
    const indent = "    ".repeat(depth);
    return `${open}\n${items.map((item) => `${indent}    ${item}`).join(",\n")}\n${indent}${close}`;
  }
  function args(fields, skip) {
    const properties = Object.keys(value ?? {}).filter((key) => key !== skip);
    if ((windows || name !== "SettingsRow") && properties.some((key) => !fields.some((field) => field.key === key))) {
      throw new Error(`unexpected settings field in ${name}: ${quoted(value)}`);
    }
    return fields.map(({ key, type }) => {
      const expression = render(type, value[key]);
      return windows ? expression : `${camel(key)}: ${expression}`;
    });
  }
  switch (type.kind) {
    case "ref": {
      const model = models[type.name];
      if (!model) throw new Error(`unknown settings type ${type.name}`);
      return literal(model, value, models, windows, type.name, depth);
    }
    case "optional": return value == null ? (windows ? "null" : "nil") : render(type.inner, value);
    case "array":
      if (Array.isArray(value)) return list("[", value.map((item) => render(type.inner, item)), "]");
      break;
    case "enum":
      if (type.ids.includes(value)) return windows ? `${name}.${pascal(value)}` : `.${swift(value)}`;
      break;
    case "record":
      if (value && typeof value === "object") return list(`${windows ? "new " : ""}${name}(`, args(type.fields), ")");
      break;
    case "union": {
      const variant = type.variants.find(({ tag }) => tag === value?.kind);
      if (!variant) break;
      const fields = args(variant.fields, "kind");
      const target = windows ? `new ${name}${type.external ? "" : "."}${pascal(variant.tag)}` : `.${swift(variant.tag)}`;
      return fields.length || windows ? list(`${target}(`, fields, ")") : target;
    }
    case "boolean": if (typeof value === "boolean") return quoted(value); break;
    case "string": if (typeof value === "string") return quoted(value); break;
    case "integer": if (Number.isSafeInteger(value)) return quoted(value); break;
  }
  throw new Error(`invalid settings ${name ?? type.kind}: ${quoted(value)}`);
}

// SettingsScreen supplies the form. Native slots and commands use the declaration.
function swiftRows(pages, models) {
  uniqueNames("SettingsDeclaration", pages.map((page) => `${page.id}-page`), swift);
  const rows = pages.flatMap((page) => page.groups.flatMap((group) => group.rows));
  const native = rows.filter((row) => ["native", "action", "command"].includes(row.binding.kind)
    || ["shortcut", "library", "integration"].includes(row.control.kind));
  return [
    "    static let rows: [SettingsRowId: SettingsRow] = [",
    ...native.map((row) => `        .${swift(row.id)}: ${literal(models.SettingsRow, row, models, false, "SettingsRow")},`),
    "    ]",
  ];
}

/**
 * `onboarding` is the Welcome window, which shares the row types with Settings.
 * `defined` names types another generated file already declares in the same module.
 */
export function nativeSettings(schema, pages, words, windows = false, defined = new Set(), onboarding = null, help = null, statusMenu = null) {
  const { $defs = {}, title, ...root } = schema;
  if (title !== "SettingsPage") throw new Error("settings schema needs a SettingsPage root");
  const models = Object.fromEntries(Object.entries({ ...$defs, [title]: root })
    .map(([name, schema]) => [name, { ...shape(schema), external: defined.has(name) }]));
  if (!windows && models.SettingsRow) {
    for (const name of ["SettingsPage", "SettingsGroup", "SettingsCondition"]) delete models[name];
    models.SettingsControl.variants = models.SettingsControl.variants.filter(({ tag }) =>
      !["detail", "editor-endpoint", "text"].includes(tag));
    models.SettingsRow.fields = models.SettingsRow.fields.filter(({ key }) =>
      ["id", "label", "help", "helpLine", "binding", "control", "capability"].includes(key));
  }
  if (onboarding && !models.Onboarding) throw new Error("settings schema needs the Onboarding type");
  const welcome = onboarding && literal(models.Onboarding, onboarding, models, windows, "Onboarding", 1);
  if (help && !models.HelpItem) throw new Error("settings schema needs the HelpItem type");
  const helpItems = help && literal({ kind: "array", inner: { kind: "ref", name: "HelpItem" } }, help, models, windows, "HelpItem", 1);
  if (statusMenu && !models.StatusItem) throw new Error("settings schema needs the StatusItem type");
  const statusItems = statusMenu && literal({ kind: "array", inner: { kind: "ref", name: "StatusItem" } }, statusMenu, models, windows, "StatusItem", 1);
  const header = "// Generated by node scripts/gen.mjs from the engine's settings schema. Do not edit.";
  const types = Object.entries(models).filter(([name]) => !defined.has(name))
    .map(([name, model]) => declaration(name, model, windows));
  if (!windows) {
    return [header, "", ...types, "", "enum SettingsDeclaration {", "", ...swiftRows(pages, models), "",
      ...(welcome ? [`    static let onboarding = ${welcome}`, ""] : []),
      ...(helpItems ? [`    static let help: [HelpItem] = ${helpItems}`, ""] : []),
      ...(statusItems ? [`    static let statusMenu: [StatusItem] = ${statusItems}`, ""] : []),
      "    static func text(_ id: String) -> String {",
      "        text(id, in: PickerWords.language)",
      "    }",
      "",
      "    static func text(_ id: String, in language: Language) -> String {",
      "        PickerWord(rawValue: id).map { PickerWords.text($0, in: language) } ?? id",
      "    }",
      "",
      "}", ""].join("\n");
  }
  const values = pages.map((page) => literal(models[title], page, models, windows, title));
  const languages = Object.entries(words).map(([language, entries]) => [
    `        [${quoted(language)}] = new() {`,
    ...Object.entries(entries).map(([id, text]) => `            [${quoted(id)}] = ${quoted(text)},`),
    "        },",
  ].join("\n"));
  return [header, "#nullable enable", "", "namespace IbisPicker;", "", ...types, "", "internal static partial class SettingsDeclaration {",
    "    internal static readonly SettingsPage[] Pages = [", ...values.map((value) => `        ${value},`),
    "    ];", "", ...(welcome ? [`    internal static readonly Onboarding Onboarding = ${welcome};`, ""] : []),
    ...(helpItems ? [`    internal static readonly HelpItem[] Help = ${helpItems};`, ""] : []),
    ...(statusItems ? [`    internal static readonly StatusItem[] StatusMenu = ${statusItems};`, ""] : []),
    "    private static readonly Dictionary<string, Dictionary<string, string>> Words = new() {",
    ...languages, "    };", "}", ""].join("\n");
}
