// SPDX-License-Identifier: MIT
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { extname, join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath, pathToFileURL } from "node:url";
import { BIBLIOGRAPHY, desktopArgs, fields, joinPrefs, prefPieces, run } from "../word/client.mjs";
import errors from "./writer-errors.generated.mjs";

function failure(code) {
  return new Error(typeof code === "string" && Object.hasOwn(errors, code) ? errors[code] : errors["automation-failed"]);
}

export function libreOffice() {
  const directory = process.env.LIBREOFFICE_PROGRAM || (process.platform === "win32"
    ? join(process.env.ProgramFiles || "C:/Program Files", "LibreOffice", "program")
    : "/opt/libreoffice/program");
  const python = join(directory, process.platform === "win32" ? "python.exe" : "python");
  const soffice = join(directory, process.platform === "win32" ? "soffice.com" : "soffice");
  return existsSync(python) && existsSync(soffice) ? { python, soffice } : null;
}

async function main() {
  const { command, values, options } = await desktopArgs({ document: { type: "string" }, at: { type: "string" } });
  if (!values.document || extname(values.document).toLowerCase() !== ".odt" || !existsSync(values.document)) {
    throw failure("document-required");
  }
  const at = values.at === undefined ? null : Number(values.at);
  if (at !== null && (!Number.isSafeInteger(at) || at < 1 || !["insert", "bibliography"].includes(command))) {
    throw failure("invalid-paragraph");
  }
  const office = libreOffice();
  if (!office) throw failure("program-required");

  const python = spawn(office.python, [fileURLToPath(new URL("writer.py", import.meta.url))], {
    // UNO may write document text or paths to stderr.
    stdio: ["pipe", "pipe", "ignore"], windowsHide: true,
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
    if (done) throw failure("no-reply");
    let reply;
    try {
      reply = JSON.parse(value);
    } catch {
      throw failure("invalid-reply");
    }
    if (!reply || typeof reply !== "object" || Array.isArray(reply)) throw failure("invalid-reply");
    if (Object.hasOwn(reply, "error")) throw failure(reply.error);
    if (!Object.hasOwn(reply, "result")) throw failure("invalid-reply");
    return reply.result;
  }

  let result;
  try {
    await ask("open", { url: pathToFileURL(values.document).href, soffice: office.soffice, at, readOnly: command === "read" });
    const doc = {
      app: "libreoffice",
      async read() {
        const { properties, fields } = await ask("read");
        return { prefs: joinPrefs(properties), fields };
      },
      placeholder: (code, footnote) => ask("placeholder", { name: code.trim().slice("ADDIN ".length), bibliography: code === BIBLIOGRAPHY, footnote }),
      async apply(snapshot, answer) {
        const prefs = answer.prefs === snapshot.prefs ? null : prefPieces(answer.prefs);
        if (prefs || answer.edits.length) await ask("save", { prefs, edits: answer.edits });
        return { written: answer.edits.length, changed: [], kept: answer.kept };
      },
    };
    result = command === "read" ? await doc.read() : await run(command, values, doc,
      (params) => fields(process.env.IBIS || "ibis", options, params));
  } finally {
    python.stdin.end();
    await closed;
  }
  if (await closed !== 0) throw failure("closed-uncleanly");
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
