// SPDX-License-Identifier: MIT
// One opening, one ordered stream of scenes and receipts in every web host.
import { deadlineMs } from "./deadlines.generated.mjs";

export const sameItem = (one, other) => Boolean(one && other) && JSON.stringify(one) === JSON.stringify(other);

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

/** The time for a citation ran out before anything was written. */
export class NothingAdded extends Error {
  code = "nothing-added";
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
        scene,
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
        throw Object.assign(Error(unavailable), {code:"timed-out"});
      const previous = started;
      started = true;
      return () => { started = previous; };
    };
    try {
      const expired = new Promise((_, reject) => {
        timer = setTimeout(() => reject(Object.assign(Error(unavailable), {code:"timed-out"})), budget);
      });
      const result = await Promise.race([view.write(delivery, begin, link.action?.scene), expired]);
      if (link.action) Object.assign(link.action, {written: true, result});
      else link.delivered = {result};
      return {outcome: delivery.word ? "word-inserted" : "paste-sent"};
    } catch (error) {
      if (started) error.unconfirmed = true;
      const failure = !started && error.code === "timed-out" ? new NothingAdded(unavailable) : error;
      if (link.action) link.action.error = failure;
      else view.failed(failure);
      return started ? {outcome:"unknown", uncertainty:"no-answer"} : {outcome:"write-failed"};
    } finally {
      over = true;
      clearTimeout(timer);
    }
  }

  async function* changes(response) {
    // Local stdio already supplied decoded events. HTTP streams NDJSON.
    if (response.events) {
      yield* response.events;
      return;
    }
    if (!response.ok || !response.body) throw Error(unavailable);
    const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
    let buffer = "";
    for (;;) {
      const {value, done} = await reader.read();
      if (done) return;
      buffer += value;
      if (buffer.length > 16 * 1024 * 1024) throw Error(unavailable);
      while (buffer.includes("\n")) {
        const end = buffer.indexOf("\n");
        yield JSON.parse(buffer.slice(0,end));
        buffer = buffer.slice(end+1);
      }
    }
  }
  async function listen(link) {
    const response = await follow(link.session, link.controller.signal);
    for await (const event of changes(response)) {
      if (link !== connection || link.controller.signal.aborted) return;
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
        for (const check of link.waiting) check();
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
      } else if (task.task !== "reload") {
        if (await view.task?.(task)) outcome = {outcome:"done"};
      } else {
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
        if (link.delivered) {
          const {result} = link.delivered;
          link.delivered = null;
          await view.written?.(result);
        }
      } catch (error) {
        // A refused failure report must not discard a draft. A write
        // whose receipt was lost still has to retire the connection.
        if (outcome.outcome !== "failed") throw error;
        if (link === connection) view.failed(error);
      }
    }
    throw Error(unavailable);
  }
  async function open() {
    connection?.controller.abort();
    const link = connection = {session:crypto.randomUUID(), controller:new AbortController(), typed:0,number:-1,received:new Set(),waiting:new Set()};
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
    // A host restoring an existing citation must wait for the exact row
    // before sending the next press. Replies and drawings can cross.
    waitFor(matches) {
      const link = connection;
      return new Promise((resolve, reject) => {
        if (!link || link.controller.signal.aborted) return reject(Error(unavailable));
        const finish = () => {
          clearTimeout(timer);
          link.controller.signal.removeEventListener("abort", stop);
          link.waiting.delete(check);
        };
        const stop = () => { finish(); reject(Error(unavailable)); };
        const check = () => {
          if (!link.latest || !matches(link.latest)) return;
          finish();
          resolve(link.latest);
        };
        const timer = setTimeout(stop, deadlineMs["picker/press"]);
        link.controller.signal.addEventListener("abort", stop, {once:true});
        link.waiting.add(check);
        check();
      });
    },
    close: () => {connection?.controller.abort();connection=null;},
    type, typed: () => connection?.typed,
    press, act,
  };
}


// Microsoft Fluent System Icons 1.1.347, MIT
/*
MIT License

Copyright (c) 2020 Microsoft Corporation

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
*/
const paths = {
  "search": "M11.02 11.73a5.5 5.5 0 1 1 .7-.7l3.13 3.12a.5.5 0 0 1-.7.7zM12 7.5a4.5 4.5 0 1 0-9 0 4.5 4.5 0 0 0 9 0",
  "dismiss": "m2.59 2.72.06-.07a.5.5 0 0 1 .63-.06l.07.06L8 7.29l4.65-4.64a.5.5 0 0 1 .7.7L8.71 8l4.64 4.65c.18.17.2.44.06.63l-.06.07a.5.5 0 0 1-.63.06l-.07-.06L8 8.71l-4.65 4.64a.5.5 0 0 1-.7-.7L7.29 8 2.65 3.35a.5.5 0 0 1-.06-.63l.06-.07z",
  "refresh": "M3 8a5 5 0 0 1 9-3h-2a.5.5 0 0 0 0 1h3a.5.5 0 0 0 .5-.5v-3a.5.5 0 0 0-1 0v1.53A5.99 5.99 0 0 0 2 8a6 6 0 0 0 11.98.54.5.5 0 0 0-1-.08A5 5 0 0 1 3 8",
  "chevron-down": "M3.15 5.65c.2-.2.5-.2.7 0L8 9.79l4.15-4.14a.5.5 0 0 1 .7.7l-4.5 4.5a.5.5 0 0 1-.7 0l-4.5-4.5a.5.5 0 0 1 0-.7",
  "chevron-up": "M3.15 10.35c.2.2.5.2.7 0L8 6.21l4.15 4.14a.5.5 0 0 0 .7-.7l-4.5-4.5a.5.5 0 0 0-.7 0l-4.5 4.5a.5.5 0 0 0 0 .7",
  "chevron-right": "M5.65 3.15a.5.5 0 0 0 0 .7L9.79 8l-4.14 4.15a.5.5 0 0 0 .7.7l4.5-4.5a.5.5 0 0 0 0-.7l-4.5-4.5a.5.5 0 0 0-.7 0",
  "warning": "M5.82 2.28a2.5 2.5 0 0 1 4.36 0l4.5 8A2.5 2.5 0 0 1 12.5 14h-9a2.5 2.5 0 0 1-2.18-3.72zm3.49.48a1.5 1.5 0 0 0-2.62 0l-4.5 8a1.5 1.5 0 0 0 1.31 2.24h9a1.5 1.5 0 0 0 1.3-2.23zM8 9.5A.75.75 0 1 1 8 11a.75.75 0 0 1 0-1.5M8 5c.28 0 .5.22.5.5V8a.5.5 0 0 1-1 0V5.5c0-.28.22-.5.5-.5",
  "error": "M8 1a7 7 0 1 1 0 14A7 7 0 0 1 8 1m0 1a6 6 0 1 0 0 12A6 6 0 0 0 8 2m0 8a.75.75 0 1 1 0 1.5.75.75 0 0 1 0-1.5m0-5.5a.5.5 0 0 1 .5.41V8.5a.5.5 0 0 1-1 .09V5c0-.28.22-.5.5-.5",
  "info": "M8.5 7.5a.5.5 0 1 0-1 0v3a.5.5 0 0 0 1 0zm.25-2a.75.75 0 1 1-1.5 0 .75.75 0 0 1 1.5 0M8 1a7 7 0 1 0 0 14A7 7 0 0 0 8 1M2 8a6 6 0 1 1 12 0A6 6 0 0 1 2 8",
  "text-font": "M4.75 2c.2 0 .4.13.47.32l1.73 4.61-.55 1.4-.3-.83H3.4l-.44 1.18a.5.5 0 0 1-.94-.36l2.25-6A.5.5 0 0 1 4.75 2m-.97 4.5h1.94l-.97-2.58zM6.7 10.3v.03L5.65 13H5.5a.5.5 0 0 0 0 1h2a.5.5 0 0 0 0-1h-.77l.78-2h3.98l.78 2h-.77a.5.5 0 1 0 0 1h2.01a.5.5 0 0 0 0-1h-.17L9.97 4.32a.5.5 0 0 0-.94 0zm4.4-.3H7.9l1.6-4.13z",
  "language": "M3.57 2.76a4 4 0 0 1 1.92.04c.74.21 1.14.69 1.34 1.23.17.5.17 1.03.17 1.4V9a.5.5 0 0 1-1 0v-.36q-.24.13-.5.24c-.57.25-1.31.43-2.07.2-1.7-.53-1.92-2.82-.46-3.71a4 4 0 0 1 2.37-.35q.36.04.65.1 0-.42-.1-.75c-.1-.27-.27-.5-.68-.61a2.7 2.7 0 0 0-1.96.17.5.5 0 0 1-.5-.86l.02-.02.22-.1q.21-.1.58-.2M6 6.14a8 8 0 0 0-.77-.12c-.67-.08-1.33-.04-1.74.2-.75.47-.61 1.64.23 1.9.44.13.92.04 1.39-.16.35-.14.65-.33.89-.48zm5.1-.63a.5.5 0 0 1 .39.6l-.14.66a13 13 0 0 0 1.53-.26.5.5 0 0 1 .23.98q-.92.21-1.92.3l-.1.84q.48-.12.9-.15a.5.5 0 0 1 1 .02v.03q.33.07.6.19c.72.31 1.2.9 1.38 1.57.36 1.37-.46 2.97-2.3 3.68a.5.5 0 0 1-.35-.94c1.46-.56 1.89-1.7 1.68-2.48q-.15-.6-.8-.91l-.3-.1a5 5 0 0 1-1.56 2.91l.13.38a.5.5 0 0 1-.94.34l-.04-.12q-.33.17-.66.24c-.47.1-1.01.07-1.4-.32-.55-.57-.59-1.5-.2-2.3.33-.65.93-1.25 1.84-1.67q.03-.54.1-1.14a13 13 0 0 1-1.2-.03.5.5 0 1 1 .06-1q.63.05 1.3.02.07-.46.18-.96a.5.5 0 0 1 .6-.38m-1.06 4.64q-.68.46-.9.96c-.28.55-.16.98.01 1.16.04.04.17.11.47.05q.27-.06.6-.27-.16-.78-.18-1.9m1.07 1.09c.35-.45.64-1.04.79-1.74a5 5 0 0 0-.86.19q-.01.89.07 1.55",
  "link": "M9.5 4h1a3.5 3.5 0 0 1 .2 7H9.5a.5.5 0 0 1-.1-.99h.1l1-.01a2.5 2.5 0 0 0 .16-5H9.5a.5.5 0 0 1-.09-1zh1zm-4 0h1a.5.5 0 0 1 .09 1H5.5a2.5 2.5 0 0 0-.16 5H6.5a.5.5 0 0 1 .09 1H5.5a3.5 3.5 0 0 1-.2-7zh1zm0 3h5a.5.5 0 0 1 .09 1H5.5a.5.5 0 0 1-.09-1z",
  "arrow-left": "M13.5 8.5a.5.5 0 0 0 0-1H3.8l4.03-3.63a.5.5 0 1 0-.66-.74l-5 4.5a.5.5 0 0 0 0 .74l5 4.5a.5.5 0 1 0 .66-.74L3.8 8.5z",
  "document-search": "M5 1a2 2 0 0 0-2 2v2.26q.48-.18 1-.23V3a1 1 0 0 1 1-1h3v2.5C8 5.33 8.67 6 9.5 6H12v7a1 1 0 0 1-1 1h-.09q.18.5 0 1H11a2 2 0 0 0 2-2V5.41c0-.4-.16-.78-.44-1.06L9.65 1.44A1.5 1.5 0 0 0 8.59 1zm6.8 4H9.5a.5.5 0 0 1-.5-.5V2.2zm-5.2 7.3a3.5 3.5 0 1 1 .7-.7l2.55 2.55a.5.5 0 0 1-.7.7zM7 9.5a2.5 2.5 0 1 0-5 0 2.5 2.5 0 0 0 5 0",
  "checkmark": "M13.86 3.66a.5.5 0 0 1-.02.7l-7.93 7.48a.6.6 0 0 1-.84-.02L2.4 9.1a.5.5 0 0 1 .72-.7l2.4 2.44 7.65-7.2a.5.5 0 0 1 .7.02",
  "more-horizontal": "M5 8a1 1 0 1 1-2 0 1 1 0 0 1 2 0m4 0a1 1 0 1 1-2 0 1 1 0 0 1 2 0m3 1a1 1 0 1 0 0-2 1 1 0 0 0 0 2",
  "edit": "M14.24 1.76a2.6 2.6 0 0 0-3.71 0L2.66 9.64q-.57.57-.78 1.35l-.86 3.39a.5.5 0 0 0 .6.6l3.39-.86q.78-.21 1.35-.78l7.88-7.87a2.6 2.6 0 0 0 0-3.7m-3 .71a1.62 1.62 0 1 1 2.29 2.3l-.78.77-2.3-2.29zM9.75 3.96l2.3 2.29-6.4 6.39q-.37.37-.89.5l-2.57.67.66-2.57q.14-.52.51-.9z",
  "add": "M8 2c.28 0 .5.22.5.5v5h5a.5.5 0 0 1 0 1h-5v5a.5.5 0 0 1-1 0v-5h-5a.5.5 0 0 1 0-1h5v-5c0-.28.22-.5.5-.5",
  "copy": "M5 6H3.5C2.67 6 2 6.67 2 7.5v5c0 .83.67 1.5 1.5 1.5h4c.83 0 1.5-.67 1.5-1.5V12h1v.5A2.5 2.5 0 0 1 7.5 15h-4A2.5 2.5 0 0 1 1 12.5v-5A2.5 2.5 0 0 1 3.5 5H5zm7.5-5A2.5 2.5 0 0 1 15 3.5v5a2.5 2.5 0 0 1-2.5 2.5h-4A2.5 2.5 0 0 1 6 8.5v-5A2.5 2.5 0 0 1 8.5 1zm-4 1C7.67 2 7 2.67 7 3.5v5c0 .83.67 1.5 1.5 1.5h4c.83 0 1.5-.67 1.5-1.5v-5c0-.83-.67-1.5-1.5-1.5z",
  "document-pdf": "M2.5 10a1.5 1.5 0 0 1 0 3H2v1.5a.5.5 0 0 1-1 0v-4c0-.28.22-.5.5-.5zM2 12h.5a.5.5 0 0 0 0-1H2zm4-2c.83 0 1.5.67 1.5 1.5v2c0 .83-.67 1.5-1.5 1.5H5a.5.5 0 0 1-.5-.5v-4c0-.28.22-.5.5-.5zm-.5 4H6a.5.5 0 0 0 .5-.5v-2A.5.5 0 0 0 6 11h-.5zm5.5-4a.5.5 0 0 1 0 1H9.5v1h1a.5.5 0 0 1 0 1h-1v1.5a.5.5 0 0 1-1 0v-4c0-.28.22-.5.5-.5zM9.59 1c.39 0 .78.16 1.06.44l2.91 2.91c.28.28.44.67.44 1.06V13a2 2 0 0 1-2 2h-1.59q.09-.24.09-.5V14H12a1 1 0 0 0 1-1V6h-2.5A1.5 1.5 0 0 1 9 4.5V2H6a1 1 0 0 0-1 1v6q-.58.02-1 .38V3c0-1.1.9-2 2-2zM10 4.5c0 .28.22.5.5.5h2.29L10 2.21z",
};
const svgNamespace = "http://www.w3.org/2000/svg";

export function sceneControls(page, words, servedTerms, fluent = false) {
  const tags = fluent ? {} : {"fluent-button":"button", "fluent-text-input":"input",
    "fluent-dropdown":"select", "fluent-option":"option"};
  function element(tag, className, text) {
    const node = page.createElement(tags[tag] ?? tag);
    if (className) node.className = className;
    if (text != null) node.textContent = text;
    return node;
  }

  function button(appearance, text, action) {
    const node = element("fluent-button", null, text);
    if (appearance) node.setAttribute("appearance", appearance);
    node.addEventListener("click", action);
    return node;
  }

  function icon(name, slot) {
    const namespace = svgNamespace;
    const svg = page.createElementNS(namespace, "svg");
    const use = page.createElementNS(namespace, "use");
    svg.setAttribute("class", "icon");
    svg.setAttribute("aria-hidden", "true");
    if (slot) svg.setAttribute("slot", slot);
    if (!fluent) {
      svg.setAttribute("viewBox", "0 0 16 16");
      const path = page.createElementNS(namespace, "path");
      path.setAttribute("d", paths[name] ?? "");
      svg.append(path);
      return svg;
    }
    use.setAttribute("href", `#icon-${name}`);
    svg.append(use);
    return svg;
  }

  if (fluent) {
    const symbols = page.createElementNS(svgNamespace, "svg");
    symbols.setAttribute("class", "symbols");
    symbols.setAttribute("aria-hidden", "true");
    for (const [name, d] of Object.entries(paths)) {
      const symbol = page.createElementNS(svgNamespace, "symbol");
      symbol.id = "icon-" + name;
      symbol.setAttribute("viewBox", "0 0 16 16");
      const path = page.createElementNS(svgNamespace, "path");
      path.setAttribute("d", d);
      symbol.append(path);
      symbols.append(symbol);
    }
    page.body.prepend(symbols);
  }
  // A locator of any kind CSL knows, as Zotero's dialog offers.
  function locatorControl(initial) {
    const box = element("div", "locator");
    const term = element("fluent-dropdown", "locator-term");
    if (fluent) term.setAttribute("size", "small");
    term.setAttribute("aria-label", words.locator);
    const list = fluent ? element("fluent-listbox") : term;
    const choices = entries => list.replaceChildren(...entries.map(([value, label]) => {
      const option = element("fluent-option", null, label);
      option.setAttribute("value", value);
      return option;
    }));
    choices(servedTerms);
    if (fluent) term.append(list);
    const value = element("fluent-text-input", "locator-value");
    value.setAttribute("control-size", "small");
    value.setAttribute("autocomplete", "off");
    box.append(term, value);
    const set = (locator, locators) => {
      if (locators) choices(locators.map(item => [item.term, item.name]));
      const chosen = locator?.term in words.terms ? locator.term : "page";
      for (const option of term.querySelectorAll(fluent ? "fluent-option" : "option")) option.selected = option.value === chosen;
      value.value = locator?.value ?? "";
    };
    const read = () => {
      const text = (value.value ?? "").trim();
      return text ? { term: term.value || "page", value: text } : null;
    };
    set(initial);
    return { box, set, read, value, term, label: (title) => value.setAttribute("aria-label", words.locatorFor(title)) };
  }


  return {page, words, element, button, icon, locatorControl, fluent};
}

export function sceneView({page, words, element, button, icon, locatorControl, fluent, get, busy, perform, showError}) {
  // A result as the desktop pickers draw it: the title, the people and venue
  // with the locator, why it matched, and the date at the end.
  function pickerRow(node, row, { added = false, note = null, highlighted = false } = {}) {
    const byline = [added && words.picker["in-citation"], row.bylines[0] ?? row.full_byline, note].filter(Boolean).join(" · ");
    const reasons = row.match_reasons.join(" · ");
    const text = element("span", "row-copy");
    if (row.sentence) {
      const match = element("span", "row-line", row.sentence.place + " ");
      for (const part of row.sentence.words) match.append(element(part.found ? "mark" : "span", null, part.text));
      text.append(match);
    }
    text.append(element("span", "row-title", row.title || words.untitled));
    if (byline || reasons) {
      const line = element("span", "row-line");
      if (byline) line.append(element("span", "row-meta", byline));
      if (reasons) line.append(element("span", "row-meta row-reason", reasons));
      text.append(line);
    }
    node.replaceChildren(icon("checkmark", "checked-indicator"), text);
    if (row.date_text) node.append(element("span", "row-year", row.date_text));
    node.title = [row.title, row.full_byline, reasons, row.citation_key].filter(Boolean).join("\n");
    if (highlighted && row.flag) {
      const flag = element("span", "row-flag");
      flag.append(icon("warning"), element("span", null, [row.flag.title, row.flag.line].filter(Boolean).join(" ")));
      node.append(flag);
    }
  }

  // The picker's search, rows and keys over one engine session. The Cite
  // view and Swap's search for a replacement draw the same rows.
  function pickerView(session, box, list, empty, handlers) {
    const {choose, chooseLabel, close, shown, write, written, task} = handlers;
    const input = fluent ? box.control : box;
    const clear = fluent ? box.querySelector("fluent-button") : get("clear");
    const insert = get("insert"), addButton = get("add");

    let scene, pendingInput, catalog, pendingSpeech, menuTitle;
    const context = element("div", "picker-notes");
    const source = element("div", "picker-library row-meta");
    const notice = element("div", "picker-notes");
    const paused = new Set();
    const speech = element("div", "picker-speech");
    speech.setAttribute("role", "status");
    // A no-match card can offer recovery above the closest results.
    list.before(speech, source, notice, context, empty);
    function pauseReceipts() {
      for (const row of notice.children) {
        const say = Number(row.dataset.say);
        if (!row.querySelector("[data-action]")) continue;
        const hold = row.matches(":hover, :focus-within");
        if (hold === paused.has(say)) continue;
        if (hold) paused.add(say);
        else paused.delete(say);
        void press({touch:"pause-notice",say,paused:hold});
      }
    }
    for (const event of ["pointerover","pointerout","focusin","focusout"])
      notice.addEventListener(event, () => queueMicrotask(pauseReceipts));
    function announce(change) {
      if (!change) return;
      const speak = lines => speech.replaceChildren(lines.filter(Boolean).join(" "));
      const {citation, notice, hint, results} = change;
      if (citation.length || notice || hint) speak([...citation, notice, hint]);
      if (!results) return;
      const keep = results.keep_count && pendingSpeech?.query === input.value;
      const count = keep ? pendingSpeech.count : results.count;
      const delay = keep ? Math.max(0, pendingSpeech.until - performance.now()) : results.delay_ms;
      clearTimeout(pendingSpeech?.timer);
      pendingSpeech = {query:input.value, count, until:performance.now()+delay, timer:setTimeout(() => {
        if (pendingSpeech.query === input.value && (count || results.selection)) speak([count, results.selection]);
        pendingSpeech = undefined;
      }, delay)};
    }
    const filter = element("input", "query");
    filter.type = "search";
    filter.hidden = true;

    filter.addEventListener("input", event => {
      if (!event.isComposing) void press({touch: "filter", text: filter.value});
    });
    filter.addEventListener("keydown", event => {
      if (event.isComposing || event.keyCode === 229 || scene?.panel?.panel !== "menu") return;
      if (!["Enter", "Escape", "ArrowDown", "ArrowUp"].includes(event.key)) return;
      event.preventDefault();
      if (event.repeat || (event.key !== "Escape" && scene.panel.filter !== filter.value)) return;
      if (event.key === "Enter") {
        if (!event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) void click(scene.panel.marked);
        return;
      }
      if (event.key === "Escape") return void click("escape");
      const enabled = scene.panel.groups.flatMap(group => group.buttons)
        .filter(id => scene.buttons.some(b => b.id === id && !b.off));
      const at = enabled.indexOf(scene.panel.marked) + (event.key === "ArrowUp" ? -1 : 1);
      if (enabled[at]) void press({touch: "mark", id: enabled[at]});
    });
    const rows = () => scene?.sections.flatMap(section => section.rows) ?? [];
    const press = (what, drawn = scene) => session.press(drawn, what).catch(showError);
    const click = (id, on, drawn = scene) => {
      if (id !== "escape" && drawn?.panel?.panel === "menu" && drawn.panel.filter !== filter.value) return;
      if (!id || busy() || !drawn?.buttons.some(b => b.id === id && !b.off)) return;
      const what = {touch:"button", id, on};
      if (["cite", "cite-row", "again", "add"].includes(id)) {
        const trigger = choose ? box : id === "add" ? addButton : insert;
        return perform(trigger, async () => {
          const ready = handlers.prepare ? await handlers.prepare(drawn, what) : drawn;
          if (!ready) return;
          const next = await session.act(ready, what);
          if (next?.says[0]?.outside) showError(Error(next.says[0].outside));
        }, () => input);
      }
      return press(what, drawn);
    };
    function control(drawn, id, on, label) {
      const spec = drawn.buttons.find(b => b.id === id);
      if (!spec) return [];
      // Beside its work a button needs only the verb. Speech still hears which work.
      const text = label ?? (on && spec.short) ?? spec.label;
      // A row toggle belongs to the work beside it, even in a narrow pane.
      const glyph = on?.at === "row" && id.startsWith("add-row:") ? "add"
        : on?.at === "row" && id.startsWith("take-row:") ? "dismiss"
        : on?.at === "reference" && id.startsWith("remove:") ? "dismiss"
        : on?.at === "reference" && id === "details" ? "edit" : null;
      const node = button(id === drawn.main ? "primary" : "subtle", glyph ? null : text || spec.label, event => {
        event.stopPropagation();
        void click(id, on, drawn);
      });
      node.type = "button";
      node.dataset.action = id;
      if (glyph) {
        node.setAttribute("icon-only", "");
        node.append(icon(glyph));
      } else if (spec.symbol) node.prepend(icon(spec.symbol, "start"));
      if (glyph || (!label && text && text !== spec.label)) node.setAttribute("aria-label", spec.label);
      node.disabled = !!spec.off;
      node.title = [spec.off ?? spec.description ?? spec.label,
        ...spec.keys.map(k => [...k.modifiers, k.key].join("+"))].join(" · ");
      if (spec.checked != null) node.setAttribute("aria-pressed", String(spec.checked));
      return [node];
    }
    function draw(next) {
      scene = next;
      const menu = scene.panel?.panel === "menu";
      box.hidden = menu;
      if (menu && (filter.hidden || menuTitle !== scene.panel.title)) {
        menuTitle = scene.panel.title;
        box.after(filter);
        filter.value = scene.panel.filter;
        filter.hidden = false;
        filter.setAttribute("aria-label", scene.panel.title);
        filter.placeholder = scene.panel.title;
        filter.focus();
      } else if (!menu && !filter.hidden) {
        filter.hidden = true;
        filter.remove();
        input.focus();
      }
      if (pendingInput !== undefined) {
        void session.type(pendingInput).catch(showError);
        pendingInput = undefined;
      }
      box.setAttribute("placeholder", scene.field.prompt);
      list.setAttribute("aria-busy", String(scene.searching));
      context.replaceChildren();
      const line = text => { if (text) context.append(element("div", "row-meta", text)); };
      const actions = ids => context.append(...ids.flatMap(id => control(next,id)));
      source.textContent = scene.library ?? "";
      list.closest("#cite, .swap-picker, .ibis-scene").dataset.textSize = scene.text_size;
      const active = notice.contains(page.activeElement) && page.activeElement.dataset.action;
      for (const id of paused) if (!scene.says.some(s => s.id === id)) paused.delete(id);
      notice.replaceChildren(...scene.says.map(say => {
        const row = element("div");
        row.dataset.say = say.id;
        row.append(element("div", null, say.text), ...[...say.buttons, say.close].flatMap(id => control(next,id)));
        return row;
      }));
      if (active) [...notice.querySelectorAll("[data-action]")].find(n => n.dataset.action === active)?.focus();
      pauseReceipts();
      announce(scene.announcement);
      if (scene.panel) {
        const panel = scene.panel;
        line(panel.title);
        line(panel.about);
        if (menu) {
          for (const group of panel.groups) {
            line(group.label);
            actions(group.buttons);
          }
          const selected = [...context.children].find(n => n.dataset.action === panel.marked);
          selected?.scrollIntoView({block:"nearest"});
          const sample = panel.preview?.sample;
          const citation = panel.preview?.citation?.text;
          if (sample && citation) {
            line(sample.before + (sample.note_mark ?? citation) + sample.after);
            if (sample.note_mark) line(sample.note_mark + " " + citation);
            line(sample.heading);
          } else line(citation);
          line(panel.preview?.entry?.text);
        } else if (panel.panel === "ask") {
          for (const paragraph of panel.text) context.append(element("div", "review-text", paragraph));
          line(panel.changes?.summary);
          for (const text of [panel.sends, panel.changes?.diff])
            if (text) context.append(element("pre", null, text));
          actions(panel.buttons);
        } else if (panel.panel === "paper") {
          const paper = panel.paper;
          [paper.heading,...paper.publication,paper.citation?.text,paper.entry?.text,paper.note,...paper.history??[]].forEach(line);
          actions(panel.buttons);
        }
        if (panel.close && panel.close !== "escape") actions([panel.close]);
        if (!panel.buttons?.includes("escape")) actions(["escape"]);
      } else {
        if (scene.searching || catalog.libraries.some(l => l.condition === "loading")) context.append(element("progress"));
        line(scene.hint);
        actions(scene.search_tools);
        for (const chip of scene.filters) context.append(...control(next,chip.button,undefined,chip.label));
        if (scene.clue) {
          line(scene.clue.title);
          line(scene.clue.detail);
          actions(scene.clue.buttons);
        }
        line(scene.count);
        if (choose) actions(scene.footer);
      }
      const references = scene.citation?.references ?? [];
      let index = 0;
      list.replaceChildren(...scene.sections.map(section => {
        const group = page.createDocumentFragment();
        if (section.word) {
          const word = button("subtle", section.word, () => {
            box.value = section.word;
            search();
            input.focus();
          });
          group.append(word, section.more ?? "");
        } else if (section.heading) {
          group.append(element("div","section-heading",section.title ?? words.picker[section.kind]));
        }
        for (const row of section.rows) {
          const at = index++;
          const node = element(fluent ? "fluent-option" : "div","choice");
          node.id = list.id + "-" + at;
          node.selected = scene.marked === at;
          if (!fluent) {
            node.setAttribute("role", "option");
            node.setAttribute("aria-selected", String(node.selected));
          }
          const entry = references.find(ref => sameItem(ref.item,row.id));
          pickerRow(node,row,{added:entry?.added,note:entry?.note,highlighted:node.selected});
          if (handlers.showKeys && row.citation_key) node.append(element("small","ibis-key",row.citation_key));
          node.addEventListener("mousedown",event => { if (!event.target.closest(".row-menu")) event.preventDefault(); });
          node.addEventListener("click",event => {
            event.stopPropagation();
            if (busy() || event.detail > 1) return;
            if ((event.ctrlKey || event.metaKey) && place?.toggle) void click(place.toggle,spot,next);
            else void press({touch:"row",row:at},next);
          });
          if (choose && node.selected && next.main) {
            node.append(...control(next, next.main, undefined, chooseLabel));
          }
          const place = scene.row_menus.find(p => p.rows.includes(at));
          const spot = {at:"row", row:at};
          if (!choose && place?.inline.length) {
            const actions = element("span", "row-actions");
            actions.append(...place.inline.flatMap(id => control(next,id,spot)));
            node.append(actions);
          }
          if (place?.groups?.length) node.oncontextmenu = event => {
            event.preventDefault();
            list.querySelector(".row-menu")?.remove();
            const menu = element("div", "row-menu");
            for (const group of place.groups) {
              if (group.label) menu.append(element("div","row-meta",group.label));
              menu.append(...group.buttons.flatMap(id => control(next,id,spot)));
            }
            node.append(menu);
            menu.querySelector("[data-action]:not([disabled])")?.focus();
            menu.onkeydown = event => {
              if (event.key === "Escape") { event.stopPropagation(); menu.remove(); input.focus(); }
            };
            menu.onfocusout = event => { if (!menu.contains(event.relatedTarget)) menu.remove(); };
          };
          if (place?.activate) node.ondblclick = event => {
            if (!(event.ctrlKey || event.metaKey) && !event.target.closest("fluent-button, button"))
              void click(place.activate,spot,next);
          };
          group.append(node);
        }
        return group;
      }));
      list.hidden = !!scene.panel || !index;
      input.setAttribute("aria-expanded", String(!list.hidden));
      input.removeAttribute("aria-activedescendant");
      if (scene.marked != null) input.setAttribute("aria-activedescendant",list.id+"-"+scene.marked);
      empty.hidden = !!scene.panel || !scene.empty;
      if (!empty.hidden) {
        const {title,detail,buttons} = scene.empty;
        empty.replaceChildren(element("span","empty-title",title));
        if (detail) empty.append(element("span","empty-detail",detail));
        empty.append(...buttons.flatMap(id => control(next,id)));
      }
      const marked = rows()[scene.marked];
      shelf?.(scene, marked, catalog);
      shown?.(scene, marked, catalog);
      if (!list.hidden && scene.marked != null) {
        list.querySelectorAll(".choice")[scene.marked]?.scrollIntoView({block:"nearest", inline:"nearest"});
      }
      if (numbering) drawNumbers();

    }
    const viewport = list.closest(".scroller") ?? list;
    let numbering = false;
    function numbers() {
      const rect = viewport.getBoundingClientRect();
      return numberedRows(scene, session.typed(), {top:Math.max(0, rect.top), bottom:Math.min(innerHeight, rect.bottom)},
        [...list.querySelectorAll(".choice")]);
    }
    function drawNumbers() {
      for (const cap of list.querySelectorAll(".number-key")) cap.remove();
      if (numbering) for (const {node,chord} of numbers())
        node.append(element("kbd","number-key",chord.key));
    }
    function clearNumbers() {
      if (numbering) { numbering = false; drawNumbers(); }
    }
    viewport.addEventListener("scroll", () => { if (numbering) drawNumbers(); });
    input.addEventListener("keyup", event => { if (["Alt","Meta"].includes(event.key)) clearNumbers(); });
    input.addEventListener("blur", clearNumbers);
    const shelf = choose ? null : citationShelf(input, insert, addButton);
    session.watch({
      draw, write, written, task, query: () => queryText(), close, failed:showError,
      opened: result => {
        catalog = result;
        if (scene?.opening === catalog.revision && !scene.searching && !catalog.libraries.some(l => l.condition === "loading"))
          context.querySelector("progress")?.remove();
      },
      assign: set => {
        if (composing() || pendingInput !== undefined) return;
        box.value = set.text;
        clear.hidden = !set.text;
        if (set.selected) input.select();
      },
      choose: works => {
        if (!list.isConnected) return false;
        const row=rows().find(r=>sameItem(r.id,works[0]?.item) && r.cite===works[0].cite);
        if (!row || !choose || works.length !== 1) return false;
        choose(row);
        return true;
      },
    });
    const queryText = () => handlers.queryText?.(input.value) ?? input.value;
    const search = () => {
      clear.hidden = !input.value;
      if (scene) void session.type(queryText()).catch(showError);
      else pendingInput = queryText();
    };
    const composing = watchQuery(input, search);
    input.addEventListener("compositionstart", () => {if(scene) void press({touch:"composing"});});
    clear.onclick=()=>{box.value="";search();input.focus();};
    input.addEventListener("keydown", event => {
      if (busy() || !scene || composing() || event.isComposing || event.keyCode===229) return;
      if (handlers.key?.(event,scene)) { event.preventDefault(); return; }
      const plain = !event.shiftKey && !event.ctrlKey && !event.metaKey && !event.altKey;
      if (!event.repeat && ["Alt","Meta"].includes(event.key)) {
        numbering = true;
        drawNumbers();
      }
      const spec = sceneKey(event, scene.buttons);
      if (event.key === "Enter" || spec) event.preventDefault();
      if (spec) {
        if (spec.id === "cite-row") {
          const target = numbers().find(({chord}) => chord.key === event.key);
          if (target && !event.repeat) void click(spec.id, {at:"row",row:target.row});
        } else if (spec.id === "focus-footer") {
          (choose ? context.querySelector("fluent-button:not([disabled]),button:not([disabled])") : insert)?.focus();
        } else if (!(choose && spec.id === "add")) void click(spec.id);
      } else if (plain && !scene.panel) {
        const steps = {ArrowDown:1, ArrowUp:-1, PageDown:10, PageUp:-10}[event.key];
        if (steps || (event.key === "Backspace" && !input.value)) {
          event.preventDefault();
          if (steps || !event.repeat) void press(steps ? {touch:"move",steps} : {touch:"backspace"});
        }
      }
    });
    return {context, state:()=>scene, highlighted:()=>rows()[scene?.marked],click,press,control,
      search(text) { box.value = text; search(); input.focus(); }};

    function citationShelf(query, insert, addButton) {
      const library = {state:()=>scene, click, press, control};
      const options = get("options");
      const form = get("citation-form");
      const citeLocator = locatorControl(null);
      get("locator").append(citeLocator.box);
      // Only Details owns a page edit. It names one occurrence, even for repeated papers.
      function chosenDetails() {
        const locator = citeLocator.read();
        return {locator, prefix:get("prefix").value, suffix:get("suffix").value, form:form.value || undefined};
      }
      // The engine's citation: what Return cites, and the references added to it.
      const preview = get("preview");
      const notes = get("picker-notes");
      let edited;
      function styledRuns(runs) {
        return runs.map(run => {
          const span = element(run.script === "superscript" ? "sup" : run.script === "subscript" ? "sub" : "span", null, run.text);
          if (run.italic) span.style.fontStyle = "italic";
          if (run.bold) span.style.fontWeight = "bold";
          if (run.underline) span.style.textDecoration = "underline";
          if (run.small_caps) span.style.fontVariant = "small-caps";
          return span;
        });
      }
      function showCitation(scene, highlighted, catalog) {
        const line = scene.citation;
        const refs = line?.references ?? [];
        const action = (id, on, label) => library.control(scene,id,on,label);
        const focus = page.activeElement?.dataset?.reference;
        const basket = get("basket-items");
        basket.replaceChildren(...refs.map((ref,reference) => {
          const item = element("li",ref.added ? "basket-item" : "typed-item");
          const spot = {at:"reference",reference};
          const label = [ref.label,ref.note,ref.problem].filter(Boolean).join(" · ");
          const [title] = action("focus-reference",spot,label);
          if (title) {
            title.className = "row-copy";
            title.title = label;
            title.dataset.reference = ref.id;
            if (ref.added) title.addEventListener("keydown", event => {
              if (!["ArrowUp","ArrowDown"].includes(event.key)) return;
              event.preventDefault();
              void library.press({touch:"reorder",reference,steps:event.key==="ArrowUp"?-1:1},scene);
            });
          }
          item.append(title ?? label, ...ref.menu.flatMap(group => group.buttons.flatMap(id => action(id,spot))));
          return item;
        }));
        if (focus) [...basket.querySelectorAll("[data-reference]")].find(n => n.dataset.reference === focus)?.focus();
        get("basket").hidden = !refs.length || !!scene.panel;
        preview.replaceChildren();
        if (line?.replaces) preview.append(line.replaces," ");
        const addPage = line?.add_page;
        const [link] = addPage && !scene.panel ? action(addPage.button,undefined,addPage.label) : [];
        if (link) {
          link.setAttribute("aria-label", addPage.description);
          preview.append(...styledRuns(addPage.before),link,...styledRuns(addPage.after));
        } else if (line?.display?.nodes.every(n => !n.blocks.length)) {
          preview.append(...line.display.nodes.flatMap(n => styledRuns(n.content)));
        } else if (line?.text) preview.append(line.text);
        preview.setAttribute("aria-busy", String(!!line?.writing));
        preview.hidden = !preview.textContent;
        notes.replaceChildren();
        for (const text of [line?.count,line?.left_out]) if (text) notes.append(element("div",null,text));
        if (!scene.panel) {
          if (scene.format_button) notes.append(...action(scene.format_button,undefined,scene.format));
          for (const id of scene.footer) if (id !== "add") notes.append(...action(id));
        }
        const panel = scene.panel;
        const ref = panel?.panel === "details" ? refs[panel.reference] : null;
        if (ref) {
          notes.append(element("strong",null,ref.label));
          if (edited !== ref.id) {
            get("prefix").value = ref.details.prefix ?? "";
            get("suffix").value = ref.details.suffix ?? "";
            citeLocator.label(ref.label);
            citeLocator.set(ref.details.locator ?? {term:ref.locator_kind,value:""}, panel.locators);
          }
          form.hidden = !panel.forms.length;
          form.setAttribute("aria-label", ref.label);
          form.replaceChildren(...panel.forms.map(value => {
            const example = panel.examples?.forms.find(f => f.form === value);
            const name = catalog.forms.find(f => f.form === value)?.name;
            const option = element("option",null,[name,example?.example].filter(Boolean).join(" · "));
            option.value = value;
            option.disabled = !!example?.reason;
            option.selected = value === ref.details.form;
            return option;
          }));
        }
        options.hidden = get("locator").hidden = !ref;
        if (ref && edited !== ref.id) citeLocator.value.focus();
        if (edited && !ref) {
          citeLocator.value.value = "";
          query.focus();
        }
        edited = ref?.id;
        notes.hidden = !notes.childElementCount;
        function footerButton(node, id, hidden) {
          const spec = scene.buttons.find(b => b.id === id);
          node.disabled = !spec || !!spec.off || !!panel;
          node.hidden = !!panel || hidden;
          node.querySelector("svg")?.remove();
          if (spec?.symbol) node.prepend(icon(spec.symbol, "start"));
          if (spec) node.querySelector("span").textContent = spec.short ?? spec.label;
        }
        footerButton(insert, scene.main, false);
        footerButton(addButton, "add", !scene.footer.includes("add"));
      }
      get("insert-form").addEventListener("keydown", event => {
        const scene = library.state();
        if (scene?.panel?.panel !== "details" || event.target === form || event.isComposing || event.keyCode === 229) return;
        if (event.target.closest("button, select, a[href], fluent-button, fluent-dropdown")) return;
        if (handlers.key?.(event,scene)) { event.preventDefault(); return; }
        const spec = sceneKey(event, scene.buttons);
        if (spec && spec.id !== "focus-footer" && spec.id !== "cite-row") { event.preventDefault(); void library.click(spec.id); }
      });
      for(const [field,control,event] of [[citeLocator.term,"locator-kind","change"],[citeLocator.value,"locator-value","input"],
        [get("prefix"),"prefix","input"],[get("suffix"),"suffix","input"],[form,"show-as","change"]]){
        field.addEventListener(event,()=>{
          const panel=library.state()?.panel;
          if(panel?.panel==="details") void library.press({touch:"details",reference:panel.reference,control,
            locator_kind:citeLocator.term.value||"page",details:chosenDetails()});
        });
      }
      addButton.addEventListener("click",()=>library.click("add"));
      get("insert-form").addEventListener("submit", (event) => {
        event.preventDefault();
        if (!insert.disabled) void library.click(library.state()?.main);
      });
      return showCitation;
    }
  }

  return pickerView;
}

// Standard HTML controls for a sidebar or an editor modal. Keep lookups local
// to this opening, including when two windows show a picker at the same time.
export function mountScene(root, session, {words, picker, terms}, handlers) {
  const page = root.ownerDocument;
  const controls = sceneControls(page, {
    ...words, picker, terms:Object.fromEntries(terms),
    locatorFor: title => words.locatorFor.replace("{title}", () => title),
  }, terms);
  const {element, icon} = controls;
  const fields = new Map();
  const get = name => fields.get(name);
  function field(parent, name, tag = "div", label) {
    const node = element(tag, name);
    if (label) {
      node.setAttribute("aria-label", label);
      if (tag === "input") node.placeholder = label;
    }
    fields.set(name, node);
    parent.append(node);
    return node;
  }
  root.classList.add("ibis-scene");
  const style = element("style", null, sceneStyle);
  root.replaceChildren(style);
  const search = element("div","search-band");
  root.append(search);
  const input = field(search, "query", "input", words.searchLibrary);
  input.autocomplete = "off";
  input.spellcheck = false;
  input.setAttribute("role", "combobox");
  const clear = field(search, "clear", "button", words.clearSearch);
  clear.append(icon("dismiss"));
  clear.hidden = true;
  const scroll = field(root, "scroller");
  const list = field(scroll, "results", "div", words.references);
  list.id = "ibis-results-" + crypto.randomUUID();
  list.setAttribute("role", "listbox");
  input.setAttribute("aria-controls", list.id);
  const empty = field(scroll, "empty");
  const shelf = field(root, "insert-form", "form");
  field(field(shelf,"basket"),"basket-items","ul");
  field(shelf,"picker-notes");
  field(shelf,"preview");
  field(shelf,"locator");
  const options = field(shelf,"options");
  field(options,"prefix","input", words.prefix);
  field(options,"suffix","input", words.suffix);
  field(options,"citation-form","select");
  const actions = field(shelf,"actions");
  for (const id of ["add","insert"]) {
    const button = field(actions,id,"button");
    button.type = id === "add" ? "button" : "submit";
    button.disabled = true;
    button.append(element("span", null, words[id]));
  }
  shelf.hidden = !!handlers.choose;
  let working = false;
  const perform = async (_, action) => {
    if (working) return;
    working = true;
    root.setAttribute("aria-busy","true");
    try { await action(); }
    catch (error) { handlers.failed(error); }
    finally {
      working = false;
      root.removeAttribute("aria-busy");
    }
  };
  const view = sceneView({...controls, get, busy:()=>working, perform, showError:handlers.failed});
  const library = view(session, input, list, empty, handlers);
  input.focus();
  return {...library, input, actions};
}

const sceneStyle = `
.ibis-scene {
  --accent:var(--ibis-accent,Highlight); --on-accent:var(--ibis-on-accent,HighlightText);
  --quiet:var(--ibis-quiet,color-mix(in srgb,currentColor 72%,transparent));
  --line:var(--ibis-line,color-mix(in srgb,currentColor 18%,transparent));
  --raised:var(--ibis-raised,color-mix(in srgb,currentColor 6%,transparent));
  --chosen:var(--ibis-chosen,color-mix(in srgb,var(--accent) 16%,transparent));
  --corner:var(--ibis-corner,.45em); --button-corner:var(--ibis-button-corner,.45em);
  display:flex; flex-direction:column; height:var(--ibis-height,min(72vh,42rem));
  min-width:0; overflow-wrap:anywhere; line-height:1.43; text-align:start;
}
.ibis-scene *, .ibis-scene *::before { box-sizing:border-box }
.ibis-scene [hidden] { display:none !important }
.ibis-scene[data-text-size="smaller"] { font-size:90% }
.ibis-scene[data-text-size="larger"] { font-size:130% }
.ibis-scene .icon { width:1.15em; height:1.15em; fill:currentColor; flex:none }
.ibis-scene :is(button,input,select) { font:inherit; color:inherit; max-width:100%; min-width:0; margin:0 }
.ibis-scene :is(button,input,select):focus-visible { outline:2px solid var(--accent); outline-offset:1px }

.ibis-scene button {
  display:inline-flex; align-items:center; justify-content:center; gap:.4em; height:auto; min-height:2.15em;
  padding:.3em .8em; border:0; border-radius:var(--button-corner); box-shadow:none;
  background:transparent; color:var(--accent); font-weight:500; white-space:normal; cursor:pointer;
}
.ibis-scene button:hover { background:var(--raised) }
.ibis-scene button:disabled { opacity:.45; cursor:default; background:transparent }
.ibis-scene button.insert { flex:1 0 100%; min-height:2.6em; background:var(--accent); color:var(--on-accent) }
.ibis-scene button.insert:hover { filter:brightness(.94) }
.ibis-scene button.insert:disabled { background:var(--raised); color:inherit; filter:none }
.ibis-scene :is(input,select) {
  width:100%; height:auto; min-height:2.4em; padding:.35em .7em;
  border:1px solid var(--line); border-radius:var(--corner); background:transparent;
}

.ibis-scene .search-band { position:relative; flex:none; padding-bottom:.5em }
.ibis-scene .search-band .query { min-height:2.8em; padding-inline-end:2.8em }
.ibis-scene .clear { position:absolute; inset-inline-end:.3em; top:.3em; width:2.2em; min-height:2.2em; padding:0; color:inherit }
.ibis-scene .scroller { flex:1; min-height:5em; overflow:auto }
.ibis-scene .picker-library { padding:0 .7em .25em }
.ibis-scene .picker-notes { display:flex; flex-wrap:wrap; align-items:center; gap:.1em .25em }
.ibis-scene .picker-notes:empty { display:none }
.ibis-scene .picker-notes > div { flex:1 0 100% }
.ibis-scene .scroller .picker-notes { padding-inline:.7em }
.ibis-scene .row-meta, .ibis-scene .row-year, .ibis-scene .empty-detail, .ibis-scene .insert-form > .picker-notes { font-size:.88em; color:var(--quiet) }
.ibis-scene .section-heading { padding:.6em .8em .25em; font-size:.88em; font-weight:500; color:var(--quiet) }

.ibis-scene .choice { display:flex; flex-wrap:wrap; align-items:baseline; gap:0 .6em; padding:.55em .7em; border-radius:var(--corner); cursor:pointer }
.ibis-scene .choice > .checked-indicator, .ibis-scene .choice > [slot=checked-indicator] { display:none }
.ibis-scene .choice:hover { background:var(--raised) }
.ibis-scene .choice[aria-selected=true] { background:var(--chosen) }
.ibis-scene .row-copy { flex:1 1 0; min-width:0 }
.ibis-scene .row-title, .ibis-scene .row-line, .ibis-scene .empty-detail { display:block }
.ibis-scene .row-title { font-weight:500 }
.ibis-scene .choice .row-copy > :is(.row-title,.row-line) { overflow:hidden; display:-webkit-box; -webkit-box-orient:vertical; -webkit-line-clamp:2 }
.ibis-scene .row-year { font-variant-numeric:tabular-nums }
.ibis-scene .row-actions { display:flex; align-self:center; gap:.2em }
.ibis-scene button[icon-only] { padding:0; width:2.2em; min-height:2.2em; flex:none }
.ibis-scene .row-actions button[icon-only] { color:inherit }
.ibis-scene .row-flag { display:flex; gap:.4em; flex:1 0 100%; padding-top:.25em; font-size:.88em }
.ibis-scene .row-menu { flex:1 0 100%; display:flex; flex-direction:column; align-items:flex-start; padding-top:.3em }
.ibis-scene mark { background:none; color:inherit; font-weight:700 }
.ibis-scene .empty { display:flex; flex-direction:column; align-items:center; gap:.3em; padding:2em 1em; text-align:center }
.ibis-scene .empty-title { font-weight:500 }

.ibis-scene .insert-form { flex:none; margin:0; padding-top:.7em; border-top:1px solid var(--line); overflow:auto; max-height:62%; display:flex; flex-direction:column; gap:.5em }
.ibis-scene .preview { order:-1; font-size:1.05em }
.ibis-scene .preview button { display:inline; min-height:0; padding:0 .15em; text-decoration:underline }
.ibis-scene ul { list-style:none; padding:0; margin:0 }
.ibis-scene li { display:flex; flex-wrap:wrap; align-items:center; border-radius:var(--corner) }
.ibis-scene li + li { border-top:1px solid var(--line); border-radius:0 }
.ibis-scene li button { min-height:2em; padding-inline:.5em }
.ibis-scene li button.row-copy { flex:1 1 0; min-width:0; overflow-wrap:anywhere; justify-content:flex-start; padding-inline:0; color:inherit; font-weight:400; text-align:start }
.ibis-scene .locator { display:flex; gap:.4em }
.ibis-scene .locator > :first-child { flex:0 1 45% }
.ibis-scene .options { display:flex; flex-wrap:wrap; gap:.4em }
.ibis-scene .options input { flex:1 1 7em }
.ibis-scene .actions { display:flex; flex-wrap:wrap; gap:.4em }
.ibis-scene pre { white-space:pre-wrap; margin:0 }
.ibis-scene .picker-speech { position:absolute; clip-path:inset(50%); width:1px; height:1px; overflow:hidden }
@media (forced-colors:active) { .ibis-scene .choice[aria-selected=true] { outline:1px solid Highlight; outline-offset:-1px } }
`;
