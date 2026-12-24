import { contractShapes, uniqueNames } from "./gen-contract.mjs";

// The engine contract as C# for .NET 8 and System.Text.Json: positional
// records, string enums with converters that refuse unknown values, tagged
// unions, typed methods and a source-generated serializer context.
const quoted = JSON.stringify;
const identifier = /^[A-Za-z_]\w*$/;

export function pascal(wire) {
  const camel = wire.replace(/[-_/]([a-zA-Z])/g, (_, letter) => letter.toUpperCase());
  const name = camel[0].toUpperCase() + camel.slice(1);
  if (!identifier.test(name)) throw new Error(`invalid C# name ${wire}`);
  return name;
}

function unique(scope, wires) {
  const members = uniqueNames(scope, wires, pascal);
  if (members.includes(scope)) throw new Error(`${scope}: member would share its type's name`);
  return members;
}

export function csharpBindings(schemas, adjacent, actionIds, publicDeadlines = {}) {
  const { methods, types } = contractShapes(schemas);
  const shapes = new Map(types.map(({ name, shape }) => [name, shape]));
  const names = new Set(shapes.keys());
  function declare(member) {
    if (names.has(member)) throw new Error(`C# type name collision: ${member}`);
    names.add(member);
  }
  for (const name of ["ActionId", "EngineMethods", "PublicDeadlines", "EngineReader", "EngineContractJson"]) declare(name);

  function type(shape) {
    switch (shape.kind) {
      case "ref": {
        const named = shapes.get(shape.name);
        return named.kind === "alias" ? type(named.type) : shape.name;
      }
      case "optional": return `${type(shape.inner)}?`;
      case "string": return "string";
      case "boolean": return "bool";
      case "integer": return shape.unsigned ? "ulong" : "long";
      case "array": return `${type(shape.inner)}[]`;
      default: throw new Error(`unsupported picker property ${shape.kind}`);
    }
  }

  // Required members first, then optional ones, which default to null so a
  // request names only what it sets.
  function parameters(scope, fields) {
    const members = unique(scope, fields.map(({ wire }) => wire));
    const ordered = fields.map((field, index) => ({ ...field, member: members[index] }))
      .sort((a, b) => Number(!a.required) - Number(!b.required));
    return ordered.map(({ wire, type: field, required, member }) => {
      const attributes = [`JsonPropertyName(${quoted(wire)})`, ...(required ? ["JsonRequired"] : [])];
      return `    [property: ${attributes.join(", ")}] ${type(field)} ${member}${required ? "" : " = null"}`;
    }).join(",\n");
  }

  function record(name, fields, base = "") {
    const head = `public sealed partial record ${name}`;
    return fields.length ? `${head}(\n${parameters(name, fields)})${base};` : `${head}${base};`;
  }

  function enumeration(name, values) {
    declare(name + "Converter");
    const members = unique(name, values);
    const cases = (from, to) => values.map((wire, index) => `        ${from(wire, members[index])} => ${to(wire, members[index])},`);
    return [
      `[JsonConverter(typeof(${name}Converter))]`,
      `public enum ${name} { ${members.join(", ")} }`,
      "",
      `internal sealed class ${name}Converter : JsonConverter<${name}>`,
      "{",
      `    internal static ${name}? Parse(string? wire) => wire switch`,
      "    {",
      ...cases((wire) => quoted(wire), (_, member) => `${name}.${member}`),
      "        _ => null,",
      "    };",
      "",
      `    internal static string Wire(${name} value) => value switch`,
      "    {",
      ...cases((_, member) => `${name}.${member}`, (wire) => quoted(wire)),
      `        _ => throw new JsonException($"Unknown ${name} {value}"),`,
      "    };",
      "",
      `    public override ${name} Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options) =>`,
      `        (reader.TokenType == JsonTokenType.String ? Parse(reader.GetString()) : null) ?? throw new JsonException("Unknown ${name}");`,
      "",
      `    public override void Write(Utf8JsonWriter writer, ${name} value, JsonSerializerOptions options) =>`,
      "        writer.WriteStringValue(Wire(value));",
      "}",
    ].join("\n");
  }

  function union(name, { tag, variants }) {
    const members = unique(name, variants.map(({ wire }) => wire)).map((member) => `${name}${member}`);
    members.forEach(declare);
    return [
      `[JsonPolymorphic(TypeDiscriminatorPropertyName = ${quoted(tag)}, UnknownDerivedTypeHandling = JsonUnknownDerivedTypeHandling.FailSerialization)]`,
      ...variants.map(({ wire }, index) => `[JsonDerivedType(typeof(${members[index]}), ${quoted(wire)})]`),
      // C# cannot check exhaustiveness over a record hierarchy. Require a
      // handler for each Reader reply when the shell dispatches a turn.
      ...(name === "PreviewWireReply" ? [
        `public abstract partial record ${name}`,
        "{",
        "    public T Match<T>(",
        members.map(member => `        Func<${member}, T> on${member.slice(name.length)}`).join(",\n") + ") => this switch",
        "    {",
        ...members.map(member => `        ${member} value => on${member.slice(name.length)}(value),`),
        "        _ => throw new JsonException(),",
        "    };",
        "}",
      ] : [`public abstract partial record ${name};`]),
      ...variants.map(({ fields }, index) => record(members[index], fields, ` : ${name}`)),
    ].join("\n");
  }

  // A value of one of several scalar kinds: one record per kind, read by its
  // JSON token and written back as the bare value.
  function scalars(name, kinds) {
    declare(name + "Converter");
    const scalar = {
      boolean: { type: "bool", tokens: "JsonTokenType.True or JsonTokenType.False", read: "reader.GetBoolean()", write: "WriteBooleanValue" },
      string: { type: "string", tokens: "JsonTokenType.String", read: "reader.GetString()!", write: "WriteStringValue" },
      integer: { type: "long", tokens: "JsonTokenType.Number", read: "reader.GetInt64()", write: "WriteNumberValue" },
    };
    const members = unique(name, kinds).map((member) => `${name}${member}`);
    members.forEach(declare);
    return [
      `[JsonConverter(typeof(${name}Converter))]`,
      `public abstract partial record ${name};`,
      ...kinds.map((kind, index) => `public sealed partial record ${members[index]}(${scalar[kind].type} Value) : ${name};`),
      "",
      `internal sealed class ${name}Converter : JsonConverter<${name}>`,
      "{",
      `    public override ${name} Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options) => reader.TokenType switch`,
      "    {",
      ...kinds.map((kind, index) => `        ${scalar[kind].tokens} => new ${members[index]}(${scalar[kind].read}),`),
      `        _ => throw new JsonException("Unknown ${name}"),`,
      "    };",
      "",
      `    public override void Write(Utf8JsonWriter writer, ${name} value, JsonSerializerOptions options)`,
      "    {",
      "        switch (value)",
      "        {",
      ...kinds.map((kind, index) => `            case ${members[index]} item: writer.${scalar[kind].write}(item.Value); break;`),
      `            default: throw new JsonException("Unknown ${name}");`,
      "        }",
      "    }",
      "}",
    ].join("\n");
  }

  function declaration(name, shape) {
    switch (shape.kind) {
      case "enum": return enumeration(name, shape.values);
      case "record": return record(name, shape.fields);
      case "union": return union(name, shape);
      case "scalars": return scalars(name, shape.kinds);
      case "alias": return undefined;
      default: throw new Error(`unsupported picker type ${shape.kind}`);
    }
  }

  function root(method, name) {
    if (shapes.get(name).kind === "alias") throw new Error(`${method} needs a named request and reply, not an alias`);
    return name;
  }

  const declarations = types.map(({ name, shape }) => declaration(name, shape)).filter(Boolean);
  const calls = methods.map(({ method, action, turn, deadlineMs, docs, params, result }) => ({
    method, action, turn, deadlineMs, docs, member: pascal(method), params: root(method, params), result: root(method, result),
  }));
  unique("EngineMethods", ["Names", ...calls.map(({ method }) => method)]);
  // Refusals decode with the same context as replies.
  const serializable = [...new Set([
    ...calls.flatMap(({ params, result }) => [params, result]),
    ...methods.map(({ error }) => error),
    ...methods.flatMap(({ ack }) => ack ? [ack] : []),
  ])].sort();
  return [
    "// Generated by node scripts/gen.mjs from the engine's picker method schemas. Do not edit.",
    "#nullable enable",
    "using System.Text.Json;",
    "using System.Text.Json.Serialization;",
    "using System.Text.Json.Serialization.Metadata;",
    "",
    "namespace IbisPicker;",
    "",
    "/// <summary>One engine method: its wire name, how its request and reply are encoded,",
    "/// and whether it only reads, so a shell may send it again after a reconnect.</summary>",
    "internal sealed class EngineMethod<TParams, TReply>(string name, bool resend, int deadlineMs, JsonTypeInfo<TParams> parameters, JsonTypeInfo<TReply> reply)",
    "{",
    "    internal string Name { get; } = name;",
    "    internal int DeadlineMs { get; } = deadlineMs;",
    "    internal bool Resend { get; } = resend;",
    "    internal JsonTypeInfo<TParams> Parameters { get; } = parameters;",
    "    internal JsonTypeInfo<TReply> Reply { get; } = reply;",
    "}",
    "",
    enumeration("ActionId", actionIds),
    "",
    "internal static class EngineMethods",
    "{",
    ...calls.map(({ method, action, turn, deadlineMs, docs, member, params, result }) =>
      (docs ? `    /// <summary>${docs.trim().replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")}</summary>\n` : "") +
      `    internal static EngineMethod<${params}, ${result}> ${member} { get; } =\n` +
      `        new(${action ? `ActionIdConverter.Wire(ActionId.${pascal(action)})` : quoted(method)}, ${turn === "read"}, ${deadlineMs}, EngineContractJson.Default.${params}, EngineReader.For<${result}>());`),
    "",
    `    internal static IReadOnlyList<string> Names { get; } = [${calls.map(({ method }) => quoted(method)).join(", ")}];`,
    "}",
    "",
    "/// <summary>How long a shell waits for a command that is no picker method, in milliseconds.</summary>",
    "internal static class PublicDeadlines",
    "{",
    ...Object.entries(publicDeadlines).map(([name, ms]) => `    internal const int ${pascal(name)} = ${ms};`),
    "}",
    "",
    "internal static class EngineRequests",
    "{",
    ...calls.filter(({ turn, method }) => turn !== "held" && !method.startsWith("preview/")).map(({ member, params, result }) =>
      `    internal static Task<${result}> ${member}Async(this PickerEngine client, ${params} request, CancellationToken cancellation) =>\n` +
      `        client.CallAsync(EngineMethods.${member}, request, cancellation);`),
    "}",
    "",
    "internal abstract class PreviewRequests",
    "{",
    "    protected abstract Task<PreviewWireReply> Call<T>(EngineMethod<T, PreviewWireReply> method, T request, CancellationToken token);",
    ...calls.filter(({ method }) => method.startsWith("preview/")).map(({ member, params, result }) =>
      `    protected Task<${result}> ${member}Async(${params} request, CancellationToken token) =>\n` +
      `        Call(EngineMethods.${member}, request, token);`),
    "}",
    "",
    ...schemas.filter(({ minimum }) => minimum).map(({ minimum, held_failure }) => [
      "public sealed partial record DeliveryReceipt",
      "{",
      "    internal static DeliveryReceipt Disconnected(DeliveryEffect effect, bool held) =>",
      "        new(false, effect, true, true, SettingsDeclaration.Text(effect switch",
      "        {",
      ...minimum.map(([{ outcome, send, copied, reason, uncertainty }, word]) => {
        const pattern = send ? ` { Send: DestinationSend.${pascal(send)}, Copied: ${copied} }` :
          uncertainty ? ` { Uncertainty: PasteUncertainty.${pascal(uncertainty)} }` :
          reason ? ` { Reason: CopyReason.${pascal(reason)} }` : "";
        const label = outcome === "write-failed" ? `held ? ${quoted(held_failure)} : ${quoted(word)}` : quoted(word);
        return `            DeliveryEffect${pascal(outcome)}${pattern} => ${label},`;
      }),
      '            _ => throw new InvalidDataException(nameof(DeliveryEffect)),',
      "        }));",
      "}", "",
    ].join("\n")),
    "// Computed members that shells add in partial records never reach the wire.",
    "[JsonSourceGenerationOptions(DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull, IgnoreReadOnlyProperties = true)]",
    ...serializable.map((name) => `[JsonSerializable(typeof(${name}))]`),
    "internal sealed partial class EngineContractJson : JsonSerializerContext;",
    "",
    "// Use the generated polymorphism tables for writing. On input only, replace",
    "// .NET 8's tag-first dispatch with a converter for each tagged union.",
    "internal static class EngineReader",
    "{",
    "    private static readonly JsonSerializerOptions Options = new(EngineContractJson.Default.Options)",
    "    {",
    "        TypeInfoResolver = EngineContractJson.Default.WithAddedModifier(info => info.PolymorphismOptions = null),",
    "        Converters =",
    "        {",
    ...types.filter(({ shape }) => shape.kind === "union").map(({ name }) =>
      `            new Tagged<${name}>(EngineContractJson.Default.${name}),`),
    "        },",
    "    };",
    "",
    "    static EngineReader() => Options.MakeReadOnly();",
    "    internal static JsonTypeInfo<T> For<T>() => (JsonTypeInfo<T>)Options.GetTypeInfo(typeof(T));",
    "",
    "    // Scan a copy at this depth only. Nested fields use their own converters.",
    "    private sealed class Tagged<T>(JsonTypeInfo<T> contract) : JsonConverter<T>",
    "    {",
    "        public override T Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)",
    "        {",
    "            var union = contract.PolymorphismOptions!;",
    "            if (reader.TokenType != JsonTokenType.StartObject) throw new JsonException();",
    "            var scan = reader;",
    "            string? tag = null;",
    "            while (scan.Read() && scan.TokenType == JsonTokenType.PropertyName)",
    "            {",
    "                if (scan.ValueTextEquals(union.TypeDiscriminatorPropertyName))",
    "                {",
    "                    if (tag != null || !scan.Read() || scan.TokenType != JsonTokenType.String) throw new JsonException();",
    "                    tag = scan.GetString();",
    "                }",
    "                else scan.Skip();",
    "            }",
    "            foreach (var variant in union.DerivedTypes)",
    "                if (Equals(variant.TypeDiscriminator, tag))",
    "                    return (T)JsonSerializer.Deserialize(ref reader, options.GetTypeInfo(variant.DerivedType))!;",
    '            throw new JsonException($"Unknown {typeof(T).Name}");',
    "        }",
    "",
    "        public override void Write(Utf8JsonWriter writer, T value, JsonSerializerOptions options) =>",
    "            JsonSerializer.Serialize(writer, value, contract);",
    "    }",
    "}",
    "",
    declarations.join("\n\n"),
    "",
    "public abstract partial record PickerIntent",
    "{",
    "    internal bool ReplacesAdjacent(PickerIntent earlier) => (this, earlier) switch",
    "    {",
    ...adjacent.map(({ wire, keys }) => {
      const name = "PickerIntent" + pascal(wire);
      const condition = keys.length ? " next, " + name + " prior) => " + keys.map((key) =>
        `next.${pascal(key)} == prior.${pascal(key)}`).join(" && ") : `, ${name}) => true`;
      return `        (${name}${condition},`;
    }),
    "        _ => false,",
    "    };",
    "}",
    "",
  ].join("\n");
}
