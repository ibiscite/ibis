// SPDX-License-Identifier: MIT
import { BIBLIOGRAPHY, PLACEHOLDER, joinPrefs, prefPieces, WordActionError } from "../word/client.mjs";

export function script(name, ...args) {
  return new Promise((resolve, reject) => {
    google.script.run.withSuccessHandler(resolve).withFailureHandler(reject)[name](...args);
  });
}

// One adapter per command. The empty field exists only in this snapshot.
// The server compares the original again under a document lock before writing.
export function googleDocument(call = script) {
  let base, pending;
  return {
    app: "google-docs",
    async read() {
      base ??= await call("readDocument");
      const fields = base.fields.map(({ id, code, text }) => ({ id, code, text, note: 0 }));
      if (pending) fields.splice(pending.at, 0, { id: pending.id, code: pending.code, text: "", note: 0 });
      return { prefs: joinPrefs(base.pieces), fields };
    },
    async insertCitation(_target, _snapshot, notes, format, beginWrite) {
      const id = this.placeholder(PLACEHOLDER, notes);
      const ordered = await this.read();
      const answer = await format(ordered, id);
      return this.apply(ordered, answer, beginWrite);
    },
    placeholder(code, notes, heading) {
      if (notes) throw new WordActionError("actionStylePlacement");
      const bibl = code === BIBLIOGRAPHY;
      if (bibl && base.fields.some(field => field.id === "bibl")) throw Error("bibl");
      const cursor = base.cursor;
      if (!cursor || (bibl && cursor.offset && cursor.offset !== cursor.text.length)) throw Error("caret");
      let at = 0;
      for (const field of base.fields) {
        if (field.id === "bibl" && cursor.block >= field.block && cursor.block <= field.end) throw Error("caret");
        if (field.end < cursor.block || (field.end === cursor.block && field.to <= cursor.offset)) at++;
        else if (field.block < cursor.block || (field.block === cursor.block && field.from < cursor.offset)) throw Error("caret");
      }
      const id = bibl ? "bibl" : crypto.randomUUID();
      pending = { id, at, code: code.trim().replace(/^ADDIN /, ""), heading };
      return id;
    },
    remove(id) {
      if (pending?.id === id) pending = null;
    },
    async apply(snapshot, answer, beginWrite = () => {}) {
      const prefs = answer.prefs === snapshot.prefs ? null : prefPieces(answer.prefs);
      if (prefs || answer.edits.length || base.orphans.length) {
        // Only applyEdits crosses the write boundary. A false reply means
        // its locked preflight refused before mutating the document.
        const refused = beginWrite();
        const result = await call("applyEdits", base, pending ?? null, prefs, answer.edits);
        if (result === false) refused?.();
        if (result !== true) throw new WordActionError("actionDocumentChanged");
      }
      base = pending = null;
      return { written: answer.edits.length, changed: [], kept: answer.kept };
    },
  };
}
