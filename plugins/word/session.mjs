// The Word pane's picker session: the same turns the desktop pickers send.

import { TimedOut } from "./client.mjs";
import { deadlineMs, deliveryAck } from "./deadlines.generated.mjs";
import { replacesAdjacentPickerInput } from "./picker-inputs.generated.mjs";

export async function excelSelection(office, nowhere) {
  const cells = await new Promise((resolve, reject) => office.context.document.getSelectedDataAsync(
    office.CoercionType.Matrix, { valueFormat: office.ValueFormat.Formatted }, (result) => {
      if (result.status === office.AsyncResultStatus.Succeeded) resolve(result.value);
      else reject(new Error(nowhere));
    }));
  const single = cells.length === 1 && cells[0].length === 1;
  const keep = single ? String(cells[0][0] ?? "") : "";
  return { before: keep, keep, single };
}

export const sameItem = (one, other) => Boolean(one && other) && JSON.stringify(one) === JSON.stringify(other);

/**
 * Add stages every pending reference. The options panel applies to the clicked or highlighted work.
 * Null when that work is not the one the citation took: its details stay in the panel, and nothing may go in.
 * A work cited before keeps its own page and words: the pane says `already` instead of replacing them.
 */
export async function stageReference(library, details, clearDetails, clicked = null, already = "") {
  let item = clicked;
  if (details && !clicked) {
    await library.settle();
    item = library.seen();
    if (!item) return null;
  }
  const cited = details && library.state().citation.findLast(({ added, row }) => added && sameItem(row.id, item))?.details;
  if (cited && ["locator", "prefix", "suffix"].some((part) =>
    details[part] && cited[part] && JSON.stringify(details[part]) !== JSON.stringify(cited[part]))) throw new Error(already);
  let state = await library.act({ intent: "add" });
  library.showQuery(state.query ?? "");
  const target = state.screen.actions.find((action) => action.id === "page")?.edit_target;
  if (details) {
    if (!sameItem(target?.item, item)) return null;
    // The rows stand in the citation's order, not in the order of the choices.
    const entry = state.citation.find(({ edit_target }) => edit_target.index === target.index);
    state = await library.act({ intent: "details", target, details: { ...entry.details, ...details } });
    clearDetails();
  }
  return state;
}

export function zoomPage(preview, picture, event, devicePixelRatio) {
  // Keep the spot that was clicked in view.
  const { left, top, width, height } = picture.getBoundingClientRect();
  const across = (event.clientX - left) / width;
  const down = (event.clientY - top) / height;
  const zoomed = preview.classList.toggle("zoomed");
  // Zoomed, each image pixel takes one screen pixel.
  picture.style.inlineSize = zoomed ? `${picture.naturalWidth / Math.max(1, devicePixelRatio)}px` : "";
  if (!zoomed) return;
  preview.scrollLeft = across * picture.scrollWidth - preview.clientWidth / 2;
  preview.scrollTop = down * picture.scrollHeight - preview.clientHeight / 2;
}

const RECEIPT_MS = 2_000;

export function paneRequest(server, method, params, signal) {
  return fetch("/rpc", {
    signal, method: "POST", mode: "same-origin", redirect: "error",
    headers: { "content-type": "application/json", "x-ibis-server": server },
    body: JSON.stringify({ method, params }),
  });
}

// Keep the platform's editing keys and IME candidate selection in the host.
export function resultKey(event, shown) {
  if (event.isComposing || event.keyCode === 229) return null;
  if (event.key === "ContextMenu" || (event.key === "F10" && event.shiftKey)) return "commands";
  // Word would take these for a page or column break, so a view swallows them all.
  if (event.key === "Enter" && !event.altKey && (event.ctrlKey || event.metaKey)) {
    return event.repeat || event.shiftKey ? "nothing" : "open";
  }
  if (event.key === "Enter" && !event.repeat && !event.altKey && !event.shiftKey) return "choose";
  if (event.key === "Escape") return "clear";
  if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return null;
  if (event.key === "ArrowDown") return { intent: "move", step: 1, shown };
  if (event.key === "ArrowUp") return { intent: "move", step: -1, shown };
  return null;
}

// WebViews disagree on whether the last input precedes or follows compositionend.
export function watchQuery(input, search) {
  let committed, composing = false;
  input.oncompositionstart = () => { composing = true; committed = undefined; };
  input.oncompositioncancel = () => { composing = false; committed = undefined; };
  input.oncompositionend = () => {
    composing = false;
    committed = input.value;
    return search();
  };
  input.oninput = event => {
    if (composing || event?.isComposing) return;
    const duplicate = committed === input.value;
    committed = undefined;
    if (!duplicate) return search();
  };
  return () => composing;
}

// Buttons reflect the same actions as Return and the picker editing keys.
export function showPickerActions(screen, insert, add) {
  insert.disabled = screen.enter_action !== "deliver";
  add.disabled = !screen.can_add;
}

/** What the citations need, and the preferences they are written in: Undo does not bring the stored ones back. */
export async function reviewCitations(app, { prefs, citations, list }, rpc) {
  if (!citations.length && !list) return { prefs, fields: [] };
  const sent = [...citations, ...(list ? [list] : [])].map(({ id, code, text, held }) => ({ id, code, text, ...(held ? { held } : {}) }));
  const { fields, ...settings } = await rpc("field-review", { app, prefs, fields: sent });
  return { ...settings, fields, list: list ? fields.pop() : null };
}

// WebKit needs the write in the click itself. Supply its contents later,
// after the engine has authorized the row or formatted the export.
export async function copyText(text, denied) {
  try {
    const type = "text/plain";
    await navigator.clipboard.write([new ClipboardItem({ [type]: text.then(value => new Blob([value], { type })) })]);
  } catch (cause) {
    await text;
    throw new Error(denied, { cause });
  }
}

/** Whether this press is the picker's key for adding what was found. */
export function addsReference(event, screen) {
  const chord = screen?.add_key;
  if (event.isComposing || event.keyCode === 229) return false;
  if (chord?.key !== (event.key === "Enter" ? "Return" : event.key)) return false;
  const held = new Set(chord.modifiers);
  return event.ctrlKey === held.has("control") && event.altKey === held.has("alt")
    && event.shiftKey === held.has("shift") && event.metaKey === held.has("command");
}

const glance = 400;

/**
 * Whether Return cites the card of a passage just highlighted in Zotero, not
 * the first reference below it. A new card leads until the person chooses
 * something else, and only a card they had time to see is cited.
 */
export function cardLead(now = () => performance.now()) {
  let card = null, name = null, seen = null, leads = false, chose = false, since = 0;
  return {
    show({ query, suggestion, citation }) {
      card = query ? null : suggestion ?? null;
      name = card && JSON.stringify([card.item, card.page, card.excerpt]);
      const leading = Boolean(card) && !chose && name !== seen && !citation.some(({ added }) => added);
      if (leading && !leads) since = now();
      leads = leading;
      return leads;
    },
    /** The person typed, moved or picked a reference. */
    end() {
      chose = true;
      seen = name ?? seen;
      leads = false;
    },
    /** The citation went in, or the person came back to the pane. */
    renew() {
      chose = false;
    },
    /**
     * The card that a press now is for, or null for the reference chosen below it. A card leads once.
     * Undefined when it came up as the person pressed: they could have meant either, so neither goes in.
     */
    take() {
      if (leads && now() - since < glance) return undefined;
      const taken = leads ? card : null;
      this.end();
      return taken;
    },
  };
}

/** Whether the citation holds just what the card on screen showed. */
export function citesCard({ citation }, card) {
  const [first] = citation.filter(({ added }) => added);
  const page = first?.details.locator?.value;
  return JSON.stringify(first?.row.id) === JSON.stringify(card.item)
    && (card.page ? Boolean(page) && card.page.endsWith(` ${page}`) : !page);
}

/**
 * One picker session on the engine, opened the way the desktop pickers open
 * theirs: the pane sends what the person does, one turn at a time and in
 * order, and draws the state each turn returns.
 */
export function pickerSession(opening, call, unavailable, { follow, suggestions = true, now = () => performance.now() } = {}) {
  let session = crypto.randomUUID();
  let frames = 0;
  let opened = null;
  let changed = () => {};
  let failed = () => {};
  let latestState = 0;
  let queue = Promise.resolve();
  let waiting = 0;
  let tail = null;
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
  // One bounded response stream per pane. Changes wait behind earlier
  // input and never spend a delivery grant or repeat a write.
  let controller;
  function close() {
    controller?.abort();
    controller = null;
    opened = null;
    session = crypto.randomUUID();
  }
  // Ibis stopped, or its answer broke off. The browser's own words for that help nobody.
  const stopped = (cause) => { throw new Error(unavailable, { cause }); };
  async function listen(signal) {
    const response = await follow(session, signal).catch(stopped);
    if (!response.ok || !response.body) throw Error(unavailable);
    const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
    let pending = "", sequence = 0, epoch;
    while (!signal.aborted) {
      const { value, done } = await reader.read().catch(stopped);
      if (done) throw Error(unavailable);
      pending += value;
      let end;
      while ((end = pending.indexOf("\n")) >= 0) {
        const change = JSON.parse(pending.slice(0, end));
        pending = pending.slice(end + 1);
        epoch ??= change.epoch;
        if (change.epoch !== epoch || !(change.sequence > sequence)) throw Error(unavailable);
        sequence = change.sequence;
        await queue;
        if (signal.aborted) return;
        const event = change.event;
        if (event.kind === "opened" && event.opening.revision === opened?.revision) {
          opened = event.opening;
          if (opened.state.revision > latestState) {
            latestState = opened.state.revision;
            changed(opened.state);
          }
        } else if (event.kind === "picker" && event.state.revision > latestState) {
          latestState = event.state.revision;
          changed(event.state);
        } else if (suggestions && event.kind === "word-suggestion" && event.opening === opened?.revision) {
          const state = await act({ intent: "presentation", presentation: { word_pane: true } });
          if (!signal.aborted && state.revision === latestState) changed(state);
        }
      }
      if (pending.length > 16 * 1024 * 1024) throw Error(unavailable);
    }
  }
  async function open(params) {
    const first = await send("library/open", params);
    latestState = first.state.revision;
    if (follow && !controller) {
      controller = new AbortController();
      const { signal } = controller;
      void listen(signal).catch(async error => {
        await queue;
        if (signal.aborted) return;
        close();
        failed(error);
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
      if (error.retire || error.kind === "picker" || ["timed-out", "invalid-frame"].includes(error.code)) {
        close();
      }
      throw error;
    }
  }
  function enqueue(work, intent = null) {
    if (intent && tail?.intent && replacesAdjacentPickerInput(intent, tail.intent)) {
      tail.intent = intent;
      return tail.reply;
    }
    const pending = { intent, reply: null };
    tail = pending;
    waiting += 1;
    const turn = queue.then(() => {
      if (tail === pending) tail = null;
      return opens(() => work(pending.intent));
    }).finally(() => {
      waiting -= 1;
    });
    pending.reply = turn;
    queue = turn.catch(() => {});
    return turn;
  }
  // A refused Type leaves the old highlight in place. Keep the dependency
  // even when the next Type is already queued behind this Add.
  let search;
  function act(intent) {
    const required = intent.intent === "add" ? search : null;
    const reply = enqueue(async input => {
      if (required) await required;
      return send("picker/act", input);
    }, intent);
    if (intent.intent === "type") search = reply;
    return reply;
  }
  return {
    close,
    onLibraryChange(render, error) {
      changed = render;
      failed = error;
    },
    open: () => enqueue(() => opened.state),
    // Opening again, keeping the citation, reads what changed in the library
    // and what was just highlighted in Zotero.
    reopen: () => enqueue(async () => {
      search = null;
      opened = await open({ ...opening(), resume: true });
      return opened.state;
    }),
    act,
    rowAction: (revision, item, action) => enqueue(() => {
      if (revision !== latestState) throw Error(unavailable);
      return send("picker/act", { intent: "row-action", item, action });
    }),
    type: (query) => act({ intent: "type", query }),
    idle: () => waiting === 0,
    // Free the turn before asking for fields. The relay still fences
    // the write until this exact delivery reports its outcome.
    deliver: (request, write) => enqueue(async () => {
      const grantUntil = now() + deadlineMs["picker/deliver"];
      const grant = await send("picker/deliver", request, grantUntil);
      const until = now() + deadlineMs["picker/delivery-receipt"];
      // Stop early enough to still say how it ended, which keeps the citation in the picker.
      const writeUntil = until - RECEIPT_MS;
      await call("picker", { session, acknowledge: deliveryAck.held }, remaining(grantUntil));
      remaining(grantUntil);
      let effect = { outcome: "unknown", uncertainty: "word-field" };
      let writeStarted = false;
      let over = false;
      // The adapter calls this immediately before it queues a mutation.
      const beginWrite = () => {
        // What answers too late writes nothing.
        if (over) throw new TimedOut(unavailable);
        remaining(writeUntil);
        const previous = writeStarted;
        writeStarted = true;
        return () => { writeStarted = previous; };
      };
      // Keep the original error code so a transport failure also retires
      // the session. The pane can warn before the person retries.
      const failure = error => writeStarted ? Object.assign(error, { unconfirmed: true }) : error;
      let timer;
      try {
        // Office can commit even if it never resolves the promise. Once it
        // starts writing, only a successful reply proves what happened.
        const expired = new Promise((_, reject) => {
          timer = setTimeout(() => reject(new TimedOut(unavailable)), remaining(writeUntil));
        });
        await Promise.race([write(grant, beginWrite), expired]);
        effect = { outcome: grant.word ? "word-inserted" : "paste-sent" };
      } catch (error) {
        over = true;
        if (writeStarted) throw failure(error);
        effect = { outcome: "write-failed" };
        throw error instanceof TimedOut ? new NothingAdded(unavailable) : error;
      } finally {
        clearTimeout(timer);
        await send("picker/delivery-receipt", {
          delivery: request.delivery, effect,
        }, until).catch(error => {
          // Ibis may not know that nothing went in, so the session ends. The person does.
          throw over && !writeStarted && error instanceof TimedOut
            ? Object.assign(new NothingAdded(unavailable), { retire: true }) : failure(error);
        });
      }
    }),
  };
}

// A scan after the write cannot change whether the write succeeded.
export async function afterRepair(message, rescan, failed) {
  try {
    await rescan();
    return message;
  } catch (error) {
    if (error?.word === "actionTracking") throw error;
    return [message, failed].filter(Boolean).join(" ");
  }
}

/** The time for a citation ran out before anything was written. Unless `retire` is set, the session and its citation stay. */
export class NothingAdded extends Error {
  code = "nothing-added";
}

/** The grant carries share-safe records for local document formatting. */
export function citationValues(word) {
  return { style: word.style, resolvedReferences: word.references };
}
