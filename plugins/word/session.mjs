// The Word pane's picker session: the same turns the desktop pickers send.

/**
 * One picker session on the engine, opened the way the desktop pickers open
 * theirs: the pane sends what the person does, one turn at a time and in
 * order, and draws the state each turn returns.
 */
export function pickerSession(opening, call, unavailable) {
  const session = crypto.randomUUID();
  let frames = 0;
  let opened = null;
  let changed = () => {};
  let failed = () => {};
  let latestState = 0;
  let queue = Promise.resolve();
  let waiting = 0;
  let typed = null;
  let typing = null;
  async function send(method, params) {
    const reply = await call("picker", { session, frame: { jsonrpc: "2.0", id: ++frames, method, params } });
    if (reply?.error) throw new Error(reply.error.message || unavailable);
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
  // The server lets a quiet pane's engine go: the pane opens again and repeats the turn once.
  async function opens(work) {
    for (let again = false; ; again = true) {
      try {
        opened ??= await open(opening());
        return await work();
      } catch (error) {
        if (error.kind !== "picker" || again) throw error;
        opened = null;
      }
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
    act: (intent) => enqueue(() => send("picker/act", intent)),
    // Typing goes as the latest query once the turn before it ends.
    type(query) {
      const first = typed === null;
      typed = query;
      if (first) {
        typing = enqueue(() => {
          const intent = { intent: "type", query: typed };
          typed = null;
          return send("picker/act", intent);
        });
      }
      return typing;
    },
    idle: () => waiting === 0,
    // A granted delivery holds the engine until the pane says whether its write ended.
    deliver: (request, write) => enqueue(async () => {
      const grant = await send("picker/deliver", request);
      let done = false;
      try {
        await write(grant);
        done = true;
      } finally {
        await call("picker", { session, acknowledge: done }).catch(() => {});
      }
    }),
  };
}

/** Whether a key event is this engine chord, with exactly its modifiers. */
export function matchesChord(event, chord) {
  if (!chord || event.key !== chord.key) return false;
  const held = new Set(chord.modifiers);
  return event.ctrlKey === held.has("control") && event.altKey === held.has("alt")
    && event.shiftKey === held.has("shift") && event.metaKey === held.has("command");
}
