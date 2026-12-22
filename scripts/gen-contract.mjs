// One reader for the engine's shell method schemas, shared by every native
// emitter. The contract uses named records, string enums, internally tagged
// request enums, unions of distinct scalars and scalar or array properties. Any other shape fails
// generation rather than guessing its encoding.

const identifier = /^[a-zA-Z_]\w*$/;
const SCALARS = new Set(["boolean", "string", "integer"]);
// How a method's turn runs: a read may be sent again after a reconnect; a
// change or a held delivery never is.
const TURNS = new Set(["read", "change", "held"]);

/** Check the names that will actually be emitted in a single native scope. */
export function uniqueNames(scope, wires, convert) {
  const seen = new Map();
  return wires.map((wire) => {
    const member = convert(wire);
    if (seen.has(member)) throw new Error(`${scope}: ${seen.get(member)} and ${wire} are both ${member}`);
    seen.set(member, wire);
    return member;
  });
}

/** Join action IDs to their routes before emitting any native code. */
export function checkActions(ids, publicDeadlines, shell) {
  const handlers = new Set(Object.keys(publicDeadlines));
  for (const { action, method } of shell) {
    if (action == null) continue;
    if (action !== method) throw new Error(`wrong route for ${action}: ${method}`);
    if (handlers.has(action)) throw new Error(`duplicate handler for ${action}`);
    handlers.add(action);
  }
  for (const id of ids) {
    if (!handlers.delete(id)) throw new Error(`missing handler or duplicate action ID: ${id}`);
  }
}

/**
 * The methods and named types of a contract, from each method's request and
 * reply schemas and its refusal's. Each method keeps its wire name, turn and
 * catalogue line.
 * Types are sorted by name.
 *
 * Property types: `{ kind: "ref", name }`, `{ kind: "optional", inner }`,
 * `{ kind: "array", inner }`, `{ kind: "string" }`, `{ kind: "boolean" }` and
 * `{ kind: "integer", unsigned }`.
 * Named types: `{ kind: "enum", values }`, `{ kind: "record", fields }`,
 * `{ kind: "union", tag, variants }`, `{ kind: "scalars", kinds }` (a value
 * that is one of distinct scalar kinds, such as `["boolean", "string"]`) and
 * `{ kind: "alias", type }`, where a
 * field is `{ wire, type, required }` and a variant is `{ wire, fields }`. A
 * field the schema does not require is optional.
 */
export function contractShapes(methods) {
  const definitions = new Map();
  function define(name, schema) {
    const previous = definitions.get(name);
    if (previous && JSON.stringify(previous) !== JSON.stringify(schema)) {
      throw new Error(`conflicting picker schemas for ${name}`);
    }
    definitions.set(name, schema);
  }

  function root(schema) {
    const { $defs, $schema, title, ...body } = schema;
    if (!identifier.test(title ?? "")) throw new Error(`picker schema needs a named root`);
    for (const [name, definition] of Object.entries($defs ?? {})) define(name, definition);
    define(title, body);
    return title;
  }

  function property(schema) {
    if (schema.$ref) {
      const name = schema.$ref.split("/").at(-1);
      if (!definitions.has(name)) throw new Error(`unknown picker schema ${name}`);
      return { kind: "ref", name };
    }
    if (Array.isArray(schema.type) && schema.type.length === 2 && schema.type.includes("null")) {
      return optional(property({ ...schema, type: schema.type.find((kind) => kind !== "null") }));
    }
    if (schema.anyOf?.length === 2 && schema.anyOf.some((part) => part.type === "null")) {
      return optional(property(schema.anyOf.find((part) => part.type !== "null")));
    }
    if (schema.enum !== undefined || schema.const !== undefined) {
      throw new Error(`unsupported picker property ${JSON.stringify(schema)}`);
    }
    switch (schema.type) {
      case "string": return { kind: "string" };
      case "boolean": return { kind: "boolean" };
      case "integer": return { kind: "integer", unsigned: schema.minimum >= 0 };
      case "array": return { kind: "array", inner: property(schema.items) };
      default: throw new Error(`unsupported picker property ${JSON.stringify(schema)}`);
    }
  }

  function fields({ properties, required = [] }, skip) {
    return Object.entries(properties).filter(([wire]) => wire !== skip).map(([wire, value]) => {
      const type = property(value);
      return required.includes(wire) ? { wire, type, required: true } : { wire, type: optional(type), required: false };
    });
  }

  function declaration(schema) {
    const strings = (part) => part.type === "string" && (part.enum
      ?? (typeof part.const === "string" ? [part.const] : undefined));
    const values = strings(schema)
      || (schema.oneOf?.every(strings) ? schema.oneOf.flatMap(strings) : undefined);
    if (values) return { kind: "enum", values };
    const tag = tagOf(schema);
    if (tag) {
      return { kind: "union", tag, variants: schema.oneOf.map((part) =>
        ({ wire: part.properties[tag].const, fields: fields(flattened(part), tag) })) };
    }
    // A record with no fields is a closed object, such as a request with no parameters.
    if (schema.type === "object" && (schema.properties || schema.additionalProperties === false)) {
      return { kind: "record", fields: fields({ properties: {}, ...schema }) };
    }
    const kinds = scalarKinds(schema);
    if (kinds) return { kind: "scalars", kinds };
    return { kind: "alias", type: property(schema) };
  }

  // A newtype variant (`Preview(BibChange)`) carries its record's fields
  // beside the tag.
  function flattened(part) {
    if (!part.$ref) return part;
    const name = part.$ref.split("/").at(-1);
    const record = definitions.get(name);
    if (record?.type !== "object" || !record.properties) throw new Error(`unsupported picker variant ${name}`);
    return {
      properties: { ...record.properties, ...part.properties },
      required: [...(record.required ?? []), ...(part.required ?? [])],
    };
  }

  // An untagged enum of distinct scalars (`#[serde(untagged)]`), such as a
  // Settings value that is a switch's state or a choice's id.
  function scalarKinds(schema) {
    const kinds = schema.anyOf?.map((part) => Object.keys(part).length === 1 && SCALARS.has(part.type) ? part.type : null);
    return kinds?.length > 1 && kinds.every(Boolean) && new Set(kinds).size === kinds.length ? kinds : undefined;
  }

  // An internally tagged enum (`#[serde(tag = "...")]`): every variant is an
  // object whose tag property is one constant string.
  function tagOf(schema) {
    const parts = schema.oneOf;
    if (!parts?.every((part) => part.type === "object" && part.properties)) return undefined;
    const tags = Object.keys(parts[0].properties).filter((key) =>
      parts.every((part) => typeof part.properties[key]?.const === "string"));
    return tags.length === 1 ? tags[0] : undefined;
  }

  const names = new Set();
  const calls = methods.map(({ method, action, turn, deadline, deadline_ms: deadlineMs, docs, params, result, error, ack }) => {
    if (names.has(method)) throw new Error(`duplicate shell method ${method}`);
    names.add(method);
    if (!TURNS.has(turn)) throw new Error(`${method} needs a turn: ${[...TURNS].join(", ")}`);
    if (!error) throw new Error(`${method} needs a refusal schema`);
    if (!deadline || !Number.isSafeInteger(deadlineMs) || deadlineMs <= 0) throw new Error(method + " needs a deadline");
    return { method, action, turn, deadline, deadlineMs, ack: ack && root(ack), docs: docs ?? "", params: root(params), result: root(result), error: root(error) };
  });
  const types = [...definitions.entries()].sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0)
    .map(([name, schema]) => ({ name, shape: declaration(schema) }));
  return { methods: calls, types };
}

function optional(type) {
  return type.kind === "optional" ? type : { kind: "optional", inner: type };
}

export function pickerAdjacentInputs(types, inputs) {
  const variants = types.find(({ name }) => name === "PickerIntent").shape.variants;
  return inputs.map(([wire, keys]) => {
    const variant = variants.find((variant) => variant.wire === wire);
    if (!variant || keys.some((key) => !variant.fields.some((field) => field.wire === key))) {
      throw new Error(`unknown adjacent picker input or field: ${wire} ${keys.join(" ")}`);
    }
    return { ...variant, keys };
  });
}

export function wordPickerInputs(types, inputs) {
  function equal(type, path) {
    if (type.kind === "ref" && ["PickerEditTarget", "ItemRef"].includes(type.name)) {
      const { fields } = types.find(({ name }) => name === type.name).shape;
      return fields.map(({ type, wire }) => equal(type, `${path}.${wire}`)).join(" && ");
    }
    return `(next.${path} ?? null) === (earlier.${path} ?? null)`;
  }
  return [
    "// Generated by node scripts/gen.mjs from the picker input rules.",
    "export function replacesAdjacentPickerInput(next, earlier) {",
    "  if (next.intent !== earlier.intent) return false;",
    "  switch (next.intent) {",
    ...inputs.map(({ wire, fields, keys }) => {
      const conditions = keys.map((key) => equal(fields.find(({ wire }) => wire === key).type, key));
      return `    case ${JSON.stringify(wire)}: return ${conditions.join(" && ") || "true"};`;
    }),
    "    default: return false;",
    "  }",
    "}",
    "",
  ].join("\n");
}
