// The Word pane's picker session: the same turns the desktop pickers send.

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
  if (event.key === "ArrowDown") return { touch: "move", steps: 1 };
  if (event.key === "ArrowUp") return { touch: "move", steps: -1 };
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
  async function listen(link) {
    const response = await follow(link.session, link.controller.signal);
    if (!response.ok || !response.body) throw Error(unavailable);
    const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
    let buffer = "";
    while (link === connection) {
      const {value, done} = await reader.read();
      if (done) throw Error(unavailable);
      buffer += value;
      if (buffer.length > 16 * 1024 * 1024) throw Error(unavailable);
      while (buffer.includes("\n") && link === connection) {
        const end = buffer.indexOf("\n");
        const event = JSON.parse(buffer.slice(0,end));
        buffer = buffer.slice(end+1);
        if (event.kind === "scene" && event.scene.opening === link.opening && event.scene.number > link.number) {
          const scene = event.scene;
          link.number = scene.number;
          const set = scene.field.set;
          if (set && set.id !== link.set && set.after === link.typed) {
            link.set = set.id;
            view.assign(set);
          }
          view.draw(scene);
        }
        if (event.kind !== "task" || event.task.opening !== link.opening || link.received.has(event.task.id)) continue;
        const {id,task} = event.task;
        link.received.add(id);
        let outcome = {outcome:"done"};
        if (task.task === "deliver") {
          let started = false;
          const begin = () => {
            if (link !== connection || link.controller.signal.aborted) throw Error(unavailable);
            started = true;
            return () => { started = false; };
          };
          let effect;
          try {
            await view.write(task.delivery,begin);
            effect = {outcome:task.delivery.word ? "word-inserted" : "paste-sent"};
          } catch (error) {
            view.failed(error);
            effect = started ? {outcome:"unknown", uncertainty:"no-answer"} : {outcome:"stopped"};
          }
          outcome = {outcome:"delivered",effect};
        } else if (task.task === "chosen") view.choose(task.works);
        else if (task.task === "reload") { await open(); return; }
        else if (task.task === "close") view.assign({text:""});
        await send(link, "picker/done", { id, outcome });
      }
    }
  }
  async function open() {
    connection?.controller.abort();
    const link = connection = {session:crypto.randomUUID(), controller:new AbortController(), typed:0,number:-1,received:new Set()};
    const result = await send(link,"library/open",opening());
    if (link !== connection) return;
    link.opening = result.revision;
    link.ready = result;
    void listen(link).catch(() => {
      if (link !== connection) return;
      link.controller.abort();
      connection = null;
      view.failed(Error(unavailable));
    });
    return result;
  }
  return {
    open, watch: handlers => {view=handlers;},
    close: () => {connection?.controller.abort();connection=null;},
    type: text => send(connection, "picker/typed", {opening:connection.opening,number:++connection.typed,text}),
    press: (scene,what) => {
      if (!scene || scene.opening !== connection?.opening) return Promise.reject(Error(unavailable));
      return send(connection,"picker/press",{opening:scene.opening,scene:scene.number,what});
    },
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
