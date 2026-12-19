// The Word pane's picker session: the same turns the desktop pickers send.

import { TimedOut } from "./client.mjs";
import { deadlineMs, deliveryAck } from "./deadlines.generated.mjs";

/** Map browser keys to the edits offered by the picker. */
export function pickerEdit(event, screen, text) {
  const key = event.key === "Enter" ? "Return" : event.key;
  function pressed(chord) {
    if (chord?.key !== key) return false;
    const held = new Set(chord.modifiers);
    return event.ctrlKey === held.has("control") && event.altKey === held.has("alt")
      && event.shiftKey === held.has("shift") && event.metaKey === held.has("command");
  }
  if (text?.trim() && pressed(screen?.typed_add)) return "add";
  const toggle = screen?.actions.find(({ id }) => id === "toggle");
  if (toggle?.keys.some(pressed)) return toggle.enabled ? "toggle-highlighted" : "disabled";
  return null;
}

/**
 * One picker session on the engine, opened the way the desktop pickers open
 * theirs: the pane sends what the person does, one turn at a time and in
 * order, and draws the state each turn returns.
 */
export function pickerSession(opening, call, unavailable, { now = () => performance.now() } = {}) {
  let session = crypto.randomUUID();
  let frames = 0;
  let opened = null;
  let changed = () => {};
  let failed = () => {};
  let latestState = 0;
  let queue = Promise.resolve();
  let waiting = 0;
  let typed = null;
  function remaining(until) {
    if (until === undefined) return undefined;
    const left = until - now();
    if (left <= 0) throw new TimedOut(unavailable);
    return left;
  }
  async function send(method, params, until) {
    const id = ++frames;
    const reply = await call("picker", { session, frame: { jsonrpc: "2.0", id, method, params } }, remaining(until));
    if (reply?.id !== id || reply.jsonrpc !== "2.0" || Object.hasOwn(reply, "result") === Object.hasOwn(reply, "error")) {
      throw Object.assign(new Error(unavailable), { code: "invalid-frame" });
    }
    if (reply.error) throw Object.assign(new Error(reply.error.data?.text ?? reply.error.message ?? unavailable),
      { code: reply.error.data?.code });
    if (method === "picker/act") latestState = reply.result.revision;
    return reply.result;
  }
  // The HTTP bridge holds one subscription, independently of ordered turns.
  // A keystroke answered after the change already includes the new rows.
  async function open(params) {
    const first = await send("library/open", params);
    latestState = first.state.revision;
    if (first.libraries[0]?.condition === "loading") {
      void call("picker", { session, libraryChanged: first.revision }).then(async (frame) => {
        await queue;
        if (opened !== first) return;
        const next = frame?.params;
        if (!next) throw new Error(unavailable);
        if (frame.method !== "ibis/libraryChanged" || next.revision !== first.revision) return;
        opened = next;
        if (next.state.revision > latestState) changed(next.state);
      }).catch((error) => {
        if (opened === first) failed(error);
      });
    }
    return first;
  }
  // A failed change may already have reached the engine. Open a new
  // session on the next user action, never replay this one.
  async function opens(work) {
    try {
      opened ??= await open(opening());
      return await work();
    } catch (error) {
      if (error.kind === "picker" || ["timed-out", "invalid-frame"].includes(error.code)) {
        opened = null;
        session = crypto.randomUUID();
      }
      throw error;
    }
  }
  function enqueue(work) {
    waiting += 1;
    const turn = queue.then(() => opens(work)).finally(() => {
      waiting -= 1;
    });
    queue = turn.catch(() => {});
    return turn;
  }
  return {
    onLibraryChange(render, error) {
      changed = render;
      failed = error;
    },
    open: () => enqueue(() => opened.state),
    // Opening again, keeping the citation, reads what changed in the library
    // and what was just highlighted in Zotero.
    reopen: () => enqueue(async () => {
      opened = await open({ ...opening(), resume: true });
      return opened.state;
    }),
    act(intent) {
      // A move or edit must see the query that preceded it, even when the
      // person types over the selected text before the engine replies.
      typed = null;
      return enqueue(() => send("picker/act", intent));
    },
    type(query) {
      if (typed) {
        typed.query = query;
        return typed.reply;
      }
      const search = { query };
      typed = search;
      search.reply = enqueue(() => {
        if (typed === search) typed = null;
        return send("picker/act", { intent: "type", query: search.query });
      });
      return search.reply;
    },
    idle: () => waiting === 0,
    // Free the turn before asking for fields. The relay still fences
    // the write until this exact delivery reports its outcome.
    deliver: (request, write) => enqueue(async () => {
      const grantUntil = now() + deadlineMs["picker/deliver"];
      const grant = await send("picker/deliver", request, grantUntil);
      const until = now() + deadlineMs["picker/delivery-receipt"];
      await call("picker", { session, acknowledge: deliveryAck.held }, remaining(grantUntil));
      remaining(grantUntil);
      let effect = { outcome: "unknown", uncertainty: "word-field" };
      let timer;
      try {
        // Office can commit even if it never resolves the promise. Leave the
        // durable outcome unknown if the lease expires, and never retry.
        const expired = new Promise((_, reject) => {
          timer = setTimeout(() => reject(new TimedOut(unavailable)), remaining(until));
        });
        await Promise.race([write(grant), expired]);
        effect = { outcome: grant.word ? "word-inserted" : "paste-sent" };
      } finally {
        clearTimeout(timer);
        await send("picker/delivery-receipt", {
          delivery: request.delivery, effect, attempted_paste: false, language: opening().language,
        }, until);
      }
    }),
  };
}

/** The grant's references as the Word client takes them, including unsaved lookups. */
export function citationValues(word) {
  return {
    style: word.style,
    references: word.references.map(({ item, record, locator, prefix, suffix, suppress_author: suppressAuthor }) =>
      ({ id: item, record, locator, prefix, suffix, suppressAuthor })),
  };
}

/** Take a desktop offer once. After permission to write, a lost Word response
 * cannot safely be followed by a paste. Never retry a write or its claim. */
export async function desktopCitation(call, id, insert) {
  const send = (action, outcome) => call("desktop-citation", { action, id, outcome });
  const word = await send("take");
  if (!word) return;
  let outcome = "refused";
  try {
    const authorize = async () => {
      if (!await send("ready")) return false;
      outcome = "unconfirmed";
      return true;
    };
    const result = await insert({ ...citationValues(word), authorize });
    outcome = "written";
    return result;
  } finally {
    await send("finish", outcome);
  }
}
