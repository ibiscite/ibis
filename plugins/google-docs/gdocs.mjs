// SPDX-License-Identifier: MIT
import { BIBLIOGRAPHY, WordActionError, wordSource } from "../word/client.mjs";

export function script(name, ...args) {
  return new Promise((resolve, reject) => {
    google.script.run.withSuccessHandler(resolve).withFailureHandler(reject)[name](...args);
  });
}

// Renumber the proposed document in memory, including intervening notes
// outside Ibis. The shared client formats this order before the first write.
export function googleDocument(call = script, rpc) {
  let base, pending, moves = {};
  return {
    app: "google-docs",
    async read() {
      base ??= await call("readDocument");
      const ordered = [...base.fields];
      if (pending) ordered.splice(pending.at, 0, pending);
      let delta = 0;
      const fields = ordered.map(({ id, code, text, note, before }) => {
        const inNote = moves[id] ? moves[id].remove !== undefined : Boolean(note);
        const number = inNote ? before + delta + 1 : 0;
        delta += Number(inNote) - Number(Boolean(note)) * Number(id !== pending?.id);
        return { id, code, text, note: number };
      });
      return { prefs: base.prefs, fields, source: base.source };
    },
    /** `adopt` is the person's yes to Ibis managing the citations Zotero made. */
    async importWord(snapshot, adopt = false) {
      await this.read();
      if (base.prefs || !snapshot.prefs || !snapshot.fields?.length) throw Error("missing");
      const fields = snapshot.fields.map(({ code, text, note }) => {
        if (!code.trimStart().startsWith("ADDIN ")) throw Error("missing");
        const id = code.trimStart().startsWith("ADDIN ZOTERO_BIBL ") ? "bibl" : crypto.randomUUID();
        return { id, code, text, note };
      });
      const answer = await rpc("fields", { app: this.app, prefs: snapshot.prefs, fields, ...(adopt && { adopt_zotero: true }) });
      if (answer.outcome === "refused") throw new WordActionError("actionFieldsRefused", { reason: String(answer.reason) });
      if (answer.outcome !== "refreshed" || !await call("attachWord", base, fields, answer.prefs, answer.edits, await wordSource(snapshot))) {
        throw Error("missing");
      }
    },
    async placeholder(code, notes, heading) {
      const bibl = code === BIBLIOGRAPHY;
      if (bibl && base.fields.some(field => field.id === "bibl")) throw Error("bibl");
      const cursor = base.cursor;
      if (!cursor || (bibl && !cursor.boundary)) throw Error("caret");
      const at = base.fields.filter(f => f.to <= cursor.index).length;
      if (base.fields.some(f => f.from < cursor.index && cursor.index < f.to)) throw Error("caret");
      const insert = bibl ? { kind: "bibliography", code, heading } : { kind: "citation", code, footnote: notes };
      const { steps } = await rpc("placement", { kind: "insert", at: cursor.facts, insert });
      if (!steps) throw Error("caret");
      const id = bibl ? "bibl" : crypto.randomUUID();
      pending = { id, at, code, text: "", before: cursor.before, note: Number(notes), steps };
      return id;
    },
    // A note here is all one field. Only the words Ibis put there are surely
    // the citation; once a person has changed those, nobody can tell.
    places: (_, ids) => base.fields.filter(({ id }) => ids.includes(id)).map(({ id, lead, text, wrote }) => ({
      ids: [id], before: lead, outside: wrote && text.includes(wrote) ? text.replace(wrote, () => "") : null,
    })),
    placement: (params) => rpc("placement", params),
    convert(steps) {
      moves = Object.fromEntries(steps.flatMap(({ citations, ...step }) => (citations ?? [step]).map((move) => [move.id, move])));
    },
    remove(id) { if (pending?.id === id) pending = null; },
    async apply(snapshot, answer, beginWrite = () => {}) {
      if (answer.prefs !== base.prefs || answer.edits.length || pending || Object.keys(moves).length) {
        const refused = beginWrite();
        const ok = await call("applyEdits", base, pending ?? null, answer.prefs, answer.edits, moves);
        if (ok === false) refused?.();
        if (ok !== true) throw new WordActionError("actionDocumentChanged");
      }
      base = pending = null;
      moves = {};
      return { written: answer.edits.length, changed: [], kept: answer.kept };
    },
  };
}
