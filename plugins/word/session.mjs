// The Word pane's picker session: the same turns the desktop pickers send.
import { TimedOut } from "./client.mjs";
import { deadlineMs } from "./deadlines.generated.mjs";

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

export function paneRequest(server, method, params, signal) {
  return fetch("/rpc", {
    signal, method: "POST", mode: "same-origin", redirect: "error",
    headers: { "content-type": "application/json", "x-ibis-server": server },
    body: JSON.stringify({ method, params }),
  });
}

// Match the keys of the drawing, including every modifier. A missing
// Return binding (in particular on a question) has no default action.
export function sceneKey(event, buttons) {
  if (event.isComposing || event.keyCode === 229) return;
  const key = event.key === "Enter" ? "Return" : event.key === " " ? "Space" :
    event.key.length === 1 ? event.key.toLowerCase() : event.key.replace(/^Arrow/, "");
  // The symbol itself already carries Shift, as in Control++.
  const shift = event.shiftKey && !(key.length === 1 && /[^a-z0-9]/.test(key));
  const modifiers = ["control", "alt", "shift", "command"].filter((_, i) =>
    [event.ctrlKey, event.altKey, shift, event.metaKey][i]);
  return buttons.find(b => !b.off && (!event.repeat || b.repeats) && b.keys.some(k =>
    key === k.key && modifiers.length === k.modifiers.length && modifiers.every(m => k.modifiers.includes(m))));
}

// A number belongs to a fully visible reference in this drawing. Command
// rows and references clipped by either edge never take a number.
export function numberedRows(scene, typed, bounds, rows) {
  if (!scene || scene.searching || scene.panel || scene.field.typed !== typed) return [];
  const keys = scene.buttons.find(b => b.id === "cite-row" && !b.off)?.keys ?? [];
  const references = new Set(scene.row_menus.flatMap(menu => menu.rows));
  const numbers = [];
  for (const [row, node] of rows.entries()) {
    if (numbers.length === keys.length) break;
    if (!references.has(row)) continue;
    const {top, bottom} = node.getBoundingClientRect();
    if (bottom > top && top >= bounds.top && bottom <= bounds.bottom)
      numbers.push({row, node, chord:keys[numbers.length]});
  }
  return numbers;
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

// Requests are serialized, but changes are independent. Capture the scene before
// queuing a press. A scene arriving between the key and its RPC cannot retarget it.
export function pickerSession(opening, call, unavailable, { follow }) {
  let queue = Promise.resolve(), serial = 0, connection, view;
  function send(link, method, params) {
    const id = ++serial;
    const turn = queue.then(async () => {
      if (!link || link !== connection) throw Error(unavailable);
      const reply = await call("picker", { session: link.session, frame: { jsonrpc: "2.0", id, method, params } });
      if (reply?.id !== id || reply.jsonrpc !== "2.0" || !Object.hasOwn(reply, "result") || reply.error)
        throw Error(reply?.error?.data?.text ?? unavailable);
      return reply.result;
    });
    queue = turn.catch(() => {});
    return turn;
  }
  function press(scene, what) {
    if (!scene || connection?.reloading || scene.opening !== connection?.opening) return Promise.reject(Error(unavailable));
    return send(connection, "picker/press", {opening: scene.opening, scene: scene.number, what});
  }

  // Either the reply or its drawing can arrive first. A pending drawing is
  // followed by a refusal or by the drawing after the delivery's receipt.
  function act(scene, what) {
    const link = connection;
    if (!link || link.controller.signal.aborted || link.action) return Promise.reject(Error(unavailable));
    return new Promise((resolve, reject) => {
      const signal = link.controller.signal;
      const failed = () => reject(Error(unavailable));
      signal.addEventListener("abort", failed, {once: true});
      let first;
      const action = link.action = {
        check() {
          const next = link.latest;
          if (first == null || !next || next.number < first || next.pane === "pending"
              || next.searching || next.citation?.writing) return;
          if (action.error) reject(action.error);
          else resolve(next);
        },
        timer: setTimeout(() => {
          // Retire this stream. A delayed task must never write on a retry.
          link.controller.abort();
        }, deadlineMs["picker/press"]),
        failed,
      };
      press(scene, what).then(reply => {
        first = reply.scene;
        if (first == null) failed();
        else action.check();
      }, error => {
        reject(error);
        link.controller.abort();
      });
    }).then(async next => {
      if (link.action.written) await view.written?.(link.action.result);
      return next;
    }).finally(() => {
      clearTimeout(link.action.timer);
      link.controller.signal.removeEventListener("abort", link.action.failed);
      link.action = null;
    });
  }

  async function deliver(link, delivery) {
    // Leave time for picker/done. A late formatting answer cannot start a
    // write, and a write Word might have made must never be offered as safe to retry.
    const budget = deadlineMs["picker/done"] - 1000;
    const until = performance.now() + budget;
    let started = false, over = false, timer;
    const begin = () => {
      if (over || performance.now() >= until || link !== connection || link.controller.signal.aborted)
        throw new TimedOut(unavailable);
      const previous = started;
      started = true;
      return () => { started = previous; };
    };
    try {
      const expired = new Promise((_, reject) => {
        timer = setTimeout(() => reject(new TimedOut(unavailable)), budget);
      });
      const result = await Promise.race([view.write(delivery, begin), expired]);
      if (link.action) Object.assign(link.action, {written: true, result});
      return {outcome: delivery.word ? "word-inserted" : "paste-sent"};
    } catch (error) {
      if (started) error.unconfirmed = true;
      const failure = !started && error instanceof TimedOut ? new NothingAdded(unavailable) : error;
      if (link.action) link.action.error = failure;
      else view.failed(failure);
      return started ? {outcome:"unknown", uncertainty:"no-answer"} : {outcome:"write-failed"};
    } finally {
      over = true;
      clearTimeout(timer);
    }
  }

  async function listen(link) {
    const response = await follow(link.session, link.controller.signal);
    if (!response.ok || !response.body) throw Error(unavailable);
    const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
    let buffer = "";
    while (link === connection && !link.controller.signal.aborted) {
      const {value, done} = await reader.read();
      if (done) throw Error(unavailable);
      buffer += value;
      if (buffer.length > 16 * 1024 * 1024) throw Error(unavailable);
      while (buffer.includes("\n") && link === connection && !link.controller.signal.aborted) {
        const end = buffer.indexOf("\n");
        const event = JSON.parse(buffer.slice(0,end));
        buffer = buffer.slice(end+1);
        if (event.kind === "opened" && event.opening.revision === link.opening) view.opened?.(event.opening);
        if (event.kind === "scene" && event.scene.opening === link.opening && event.scene.number > link.number) {
          const scene = event.scene;
          link.number = scene.number;
          const set = scene.field.set;
          if (set && set.id !== link.set && set.after === link.typed) {
            link.set = set.id;
            view.assign(set);
          }
          link.latest = scene;
          view.draw(scene);
          link.action?.check();
        }
        if (event.kind !== "task" || event.task.opening !== link.opening || link.received.has(event.task.id)) continue;
        const {id,task} = event.task;
        link.received.add(id);
        let outcome = {outcome:"failed"};
        if (task.task === "deliver") {
          if (link.action) {
            clearTimeout(link.action.timer);
            link.action.timer = setTimeout(() => link.controller.abort(), deadlineMs["picker/done"] * 2);
          }
          outcome = {outcome: "delivered", effect: await deliver(link, task.delivery)};
        } else if (task.task === "chosen" && view.choose?.(task.works)) {
          outcome = {outcome:"done"};
        } else if (task.task === "close") {
          try {
            if (await view.close?.()) outcome = {outcome:"done"};
          } catch (error) { view.failed(error); }
        } else if (task.task === "reload") {
          // Continue the draft on this connection. Typing during the
          // refresh is replayed once, against the new opening.
          const before = view.query?.();
          link.reloading = true;
          try {
            const result = await send(link,"library/open",{...opening(),reload:true,resume:true,summoned:false});
            if (link !== connection) return;
            Object.assign(link, {opening:result.revision, number:-1, typed:0, set:undefined, latest:undefined});
            view.opened?.(result);
            outcome = {outcome:"done"};
          } catch (error) {
            if (link !== connection) return;
            view.failed(error);
          } finally {
            link.reloading = false;
          }
          const text = view.query?.();
          if (outcome.outcome === "done" ? text : text !== before) await type(text);
        }
        try {
          await send(link, "picker/done", { id, outcome });
        } catch (error) {
          // A refused failure report must not discard a draft. A write
          // whose receipt was lost still has to retire the connection.
          if (outcome.outcome !== "failed") throw error;
          if (link === connection) view.failed(error);
        }
      }
    }
  }
  async function open() {
    connection?.controller.abort();
    const link = connection = {session:crypto.randomUUID(), controller:new AbortController(), typed:0,number:-1,received:new Set()};
    const result = await send(link,"library/open",opening());
    if (link !== connection) return;
    link.opening = result.revision;
    view.opened?.(result);
    void listen(link).catch(() => {
      if (link !== connection) return;
      link.controller.abort();
      connection = null;
      if (!link.action) view.failed(Error(unavailable));
    });
    return result;
  }
  async function type(text) {
    const link = connection;
    if (!link) throw Error(unavailable);
    if (!link.reloading) return send(link, "picker/typed", {opening:link.opening,number:++link.typed,text});
  }
  return {
    open, watch: handlers => {view=handlers;},
    close: () => {connection?.controller.abort();connection=null;},
    type, typed: () => connection?.typed,
    press, act,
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

/** The time for a citation ran out before anything was written. */
export class NothingAdded extends Error {
  code = "nothing-added";
}

/** The grant carries share-safe records for local document formatting. */
export function citationValues(word) {
  return { style: word.style, resolvedReferences: word.references };
}
