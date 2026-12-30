// SPDX-License-Identifier: MIT
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { extname, join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath, pathToFileURL } from "node:url";
import { WordActionError, call, desktopArgs, joinPrefs, prefPieces, run, stepping } from "../word/client.mjs";

export function libreOffice() {
  const directory = process.env.LIBREOFFICE_PROGRAM || (process.platform === "win32"
    ? join(process.env.ProgramFiles || "C:/Program Files", "LibreOffice", "program")
    : "/opt/libreoffice/program");
  const python = join(directory, process.platform === "win32" ? "python.exe" : "python");
  const soffice = join(directory, process.platform === "win32" ? "soffice.com" : "soffice");
  if (existsSync(python) && existsSync(soffice)) return { python, soffice };
  // Ubuntu packages the UNO bridge for the distribution's Python.
  if (!process.env.LIBREOFFICE_PROGRAM && process.platform === "linux"
      && existsSync("/usr/bin/soffice") && existsSync("/usr/lib/python3/dist-packages/uno.py")) {
    return { python: "/usr/bin/python3", soffice: "/usr/bin/soffice" };
  }
  return null;
}

async function main() {
  const { command, values, options } = await desktopArgs({ document: { type: "string" }, at: { type: "string" } });
  if (!values.document || extname(values.document).toLowerCase() !== ".odt" || !existsSync(values.document)) {
    throw new WordActionError("document");
  }
  const at = values.at === undefined ? null : Number(values.at);
  if (at !== null && (!Number.isSafeInteger(at) || at < 1 || !["insert", "bibliography"].includes(command))) {
    throw new WordActionError("position");
  }
  const office = libreOffice();
  if (!office) throw new WordActionError("program");

  const python = spawn(office.python, [fileURLToPath(new URL("writer.py", import.meta.url))], {
    stdio: ["pipe", "pipe", "inherit"], windowsHide: true,
  });
  const closed = new Promise((resolve) => {
    python.on("error", () => resolve(1));
    python.on("close", resolve);
  });
  python.stdin.on("error", () => {}); // Report an exited adapter through its reply or exit status.
  const lines = createInterface({ input: python.stdout })[Symbol.asyncIterator]();

  async function ask(action, args = {}) {
    python.stdin.write(`${JSON.stringify({ action, ...args })}\n`);
    const { value, done } = await lines.next();
    if (done) throw new WordActionError("reply");
    const reply = JSON.parse(value);
    if (reply.error) throw new WordActionError(reply.error, { kind: reply.kind });
    return reply.result;
  }

  let result;
  try {
    await ask("open", { url: pathToFileURL(values.document).href, soffice: office.soffice, at, readOnly: command === "read" });
    let pending;
    const doc = {
      app: "libreoffice",
      async read() {
        if (pending) return pending;
        const { properties, fields } = await ask("read");
        return { prefs: joinPrefs(properties), fields };
      },
      places: (notes, ids) => ask("places", { notes, ids }),
      convert: (steps) => ask("convert", { steps }),
      async project({ kind, code, footnote = false, raised = false, heading }, snapshot) {
        const plan = async where => {
          pending = { ...snapshot, fields: await ask("project", where) };
          return "pending";
        };
        const place = { name: code.trim().replace(/^ADDIN /, ""), bibliography: kind === "bibliography", footnote, heading };
        if (kind === "bibliography") return plan(place);
        const preceding = await ask("preceding");
        const { steps } = await call(process.env.IBIS || "ibis", [], "placement", {
          at: { selection: "caret", paragraph: { text: preceding }, preceding, outline: [] },
          insert: { kind, code, footnote: false, raised },
        });
        return plan({ ...place, space: steps.find(({ step }) => step === "insert-text")?.text ?? "" });
      },
      async apply(snapshot, answer) {
        pending = undefined;
        const prefs = answer.prefs === snapshot.prefs ? null : prefPieces(answer.prefs);
        if (prefs || answer.edits.length) await ask("save", { prefs, edits: answer.edits });
      },
    };
    if (command === "read") result = await doc.read();
    else {
      const { engine, close } = await stepping(process.env.IBIS || "ibis", options);
      try {
        result = await run(command, values, doc, engine);
      } finally {
        await close();
      }
    }
  } finally {
    python.stdin.end();
    await closed;
  }
  if (await closed !== 0) throw new WordActionError("close");
  console.log(JSON.stringify(result, null, command === "read" ? 1 : undefined));
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  try {
    await main();
  } catch (failure) {
    console.error(failure.message);
    process.exitCode = 1;
  }
}
