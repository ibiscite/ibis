// SPDX-License-Identifier: MIT
import { WordActionError, wordSource, run } from "../word/client.mjs";

export function script(name, ...args) {
  return new Promise((resolve, reject) => {
    google.script.run.withSuccessHandler(resolve).withFailureHandler(reject)[name](...args);
  });
}

// A new citation is numbered in memory, among notes outside Ibis too, and a
// restyle's moves wait here, so the document changes once, with the finished text.
// `adopted` are places the person said are citations, from `plainCitations`.
// `shown` is what the person chose in: an answer about it is for no other tab,
// even one that is its copy.
export function googleDocument(call = script, rpc, adopted = [], shown) {
  const look = async () => {
    const found = await call("readDocument");
    if (shown && (found.id !== shown.id || found.tab !== shown.tab)) throw new WordActionError("actionDocumentChanged");
    return found;
  };
  let base, pending, moves = {};
  const place = ({ segment, index, at }) => base.fields.filter(f => f.segment === segment ? f.to <= index : f.at < at).length;
  return {
    app: "google-docs",
    async read() {
      base ??= await look();
      const ordered = [...base.fields, ...adopted].sort((a, b) => a.at - b.at || a.from - b.from);
      if (pending) ordered.splice(pending.place, 0, pending);
      // A note of its own for the new citation moves the numbers after it.
      let added = 0;
      const fields = ordered.map(({ id, code, text, note, before, held, segment }) => {
        const number = note ? before + added + 1 : 0;
        if (note && id === pending?.id && !segment) added++;
        return { id, code, text, note: number, ...(held && { held: true }) };
      });
      const key = new TextEncoder().encode(JSON.stringify([base.id, base.tab]));
      const digest = await crypto.subtle.digest("SHA-256", key);
      const tab = Array.from(new Uint8Array(digest), n => n.toString(16).padStart(2, "0")).join("");
      return { prefs: base.prefs, fields, source: base.source, tab, marks: base.marks, adopted: adopted.map(f => f.id) };
    },
    /** What the tab holds, for `citationsSeen` and `plainCitations`. */
    async held() {
      base ??= await look();
      return base;
    },
    /**
     * `adopt` is the person's yes to Ibis managing the citations Zotero made,
     * `sure` their yes to the numbers an earlier try threw as `unsure`.
     */
    async importWord(snapshot, adopt = false, sure = false) {
      const before = await this.read();
      // An endnote and a footnote can have the same number.
      if (snapshot.fields?.some(({ id }) => /^e\d+\./.test(id))) throw Error("endnotes");
      if (base.prefs || !snapshot.prefs || !snapshot.fields?.length) throw Error("missing");
      const fields = snapshot.fields.map(({ code, text, note }) => {
        if (!code.trimStart().startsWith("ADDIN ")) throw Error("missing");
        const id = code.trimStart().startsWith("ADDIN ZOTERO_BIBL ") ? "bibl" : crypto.randomUUID();
        return { id, code, text, note };
      });
      const source = await wordSource(snapshot);
      let projected = true;
      return run("transfer", { prefs: snapshot.prefs, fields, confirmZotero: () => adopt }, {
        app: this.app,
        read: () => {
          if (!projected) return this.read();
          projected = false;
          return { ...before, fields, adopted: fields.map(f => f.id) };
        },
        async locateImport() {
          const check = await call("locateWord", base, fields, sure);
          if (check?.unsure) throw Object.assign(Error("importCheck"), { unsure: check.unsure });
          if (check !== true) throw Error("missing");
        },
        async apply(_, answer, begin) {
          begin();
          const placed = await call("attachWord", base, fields, answer.prefs, answer.edits, source, sure);
          base = null;
          if (placed !== true) throw Error("missing");
        },
      }, message => rpc("edit", message));
    },
    async project(insert) {
      const { code } = insert;
      const bibl = insert.kind === "bibliography";
      if (bibl && base.fields.some(field => field.id === "bibl")) throw Error("bibl");
      const { cursor } = base;
      if (!cursor || (bibl && !cursor.boundary)) throw Error("caret");
      const { segment, index } = cursor;
      const here = base.fields.filter(f => f.segment === segment);
      if (here.some(f => f.from < index && index < f.to)) throw Error("caret");
      // As Word's text shows a note's mark: raised numbers stay apart on either side.
      const mark = "\u0002";
      const facts = { ...cursor.facts,
        ...(here.some(f => f.id !== "bibl" && f.to === index) && { preceding: cursor.facts.preceding + mark }),
        ...(here.some(f => f.id !== "bibl" && f.from === index) && { following: mark }) };
      // In a note already, the citation joins what the note says.
      const footnote = !!insert.footnote && !segment;
      const { steps } = await rpc("placement", { at: facts, insert: bibl ? insert : { ...insert, footnote } });
      if (!steps) throw Error("caret");
      const id = bibl ? "bibl" : crypto.randomUUID();
      pending = { id, place: place(cursor), code, text: "", segment, before: cursor.before, note: footnote || !!segment, steps };
      return id;
    },
    // What stands in a note beside its citations decides whether they can leave it.
    places(_, ids) {
      const places = new Map();
      for (const f of base.fields) {
        if (!ids.includes(f.id) || f.held) continue;
        if (!f.segment) places.set(f.id, { ids: [f.id], before: f.lead, notes_before: f.before });
        else if (places.has(f.segment)) places.get(f.segment).ids.push(f.id);
        else places.set(f.segment, { ids: [f.id], before: base.notes[f.segment].lead, notes_before: f.before, outside: "" });
      }
      for (const [segment, one] of places) {
        if (one.outside == null) continue;
        let at = 0;
        const { text } = base.notes[segment];
        for (const f of base.fields.filter(({ id }) => one.ids.includes(id))) {
          one.outside += text.slice(at, f.from);
          at = f.to;
        }
        one.outside += text.slice(at);
      }
      return [...places.values()];
    },
    convert(steps) {
      moves = Object.fromEntries(steps.flatMap(({ citations, ...step }) => (citations ?? [step]).map((move) => [move.id, move])));
    },
    async apply(_, answer, beginWrite = () => {}) {
      if (answer.prefs !== base.prefs || answer.edits.length || pending || adopted.length || Object.keys(moves).length) {
        const refused = beginWrite();
        try {
          const ok = await call("applyEdits", base, pending ?? null, answer.prefs, answer.edits, moves, adopted);
          if (ok === false) refused?.();
          if (ok !== true) throw new WordActionError("actionDocumentChanged");
        } finally {
          base = pending = null;
          adopted = [];
          moves = {};
        }
      }
    },
    async unlink({ fields }) {
      if (!await call("unlinkAll", base)) throw new WordActionError("actionDocumentChanged");
      base = null;
      return fields.length;
    },
  };
}

/**
 * The citations this browser saw in the tab, `now` and before: when one is cut
 * and pasted, Google Docs keeps its words and drops its data.
 */
export function citationsSeen({ fields }, earlier = []) {
  // Words a person put in a citation's place say nothing about its work.
  const now = fields.filter(({ id, broken, text, code }) => id !== "bibl" && !broken && text === data(code)?.properties?.plainCitation).map(({ id, code, text, around }) => ({ id, code, text, around }));
  const live = new Set(fields.map(({ id }) => id));
  return [...now, ...earlier.filter(({ id }) => !live.has(id)).slice(0, 100)];
}

// The same works, pages and words, whichever citation holds them.
const cites = ({ code }) => JSON.stringify(data(code)?.citationItems ?? code);

function data(code) {
  try { return JSON.parse(code.slice(code.indexOf("{"))); }
  catch { return null; }
}

/** The titles a citation's code names, for a person to check it by. */
export const titles = ({ code }) => (data(code)?.citationItems ?? []).map(item => item?.itemData?.title).filter(Boolean);

/**
 * The places in `spots` whose words are exactly a citation `known` in this tab
 * and that aren't live: `{ spot, field }`, ready to be adopted. Nothing here
 * writes. Typed words look the same as pasted ones, so a person confirms each.
 * Where the words could be two citations, or are only a number, the text around
 * them has to be the citation's own. `lost` has those that may have moved to a
 * place nobody can tell.
 */
export function plainCitations({ fields }, known, spots) {
  const live = new Set(fields.map(({ id }) => id));
  const used = new Set(live);
  const plain = [], unsure = new Set();
  const beside = ([before, after], [lead, tail]) => {
    const [a, b] = [lead.trimEnd().slice(-8), tail.trimStart().slice(0, 8)];
    return a.trim().length > 4 && before.trimEnd().endsWith(a) || b.trim().length > 4 && after.trimStart().startsWith(b);
  };
  const one = list => new Set(list.map(cites)).size === 1 ? list.find(({ id }) => !used.has(id)) ?? list[0] : null;
  // One citation's words can stand inside another's. The longer one is meant.
  const over = (a, b) => a.segment === b.segment && a.from < b.to && b.from < a.to;
  const longest = spots.filter(spot => !spots.some(other => over(spot, other) && other.text.length > spot.text.length));
  for (const spot of longest) {
    if (plain.some(other => over(spot, other))) continue;
    const same = known.filter(({ text }) => text === spot.text);
    const found = one(same.filter(({ around }) => beside(spot.around, around))) ??
      (/\p{L}/u.test(spot.text) ? one(same) : null);
    if (!found) {
      if (/\p{L}/u.test(spot.text)) for (const { id } of same) unsure.add(id);
      continue;
    }
    // A copy is a citation of its own beside the one it came from.
    const id = used.has(found.id) ? crypto.randomUUID() : found.id;
    used.add(id);
    plain.push({ ...spot, id, code: found.code });
  }
  return { plain, lost: known.filter(({ id }) => unsure.has(id) && !used.has(id)) };
}
