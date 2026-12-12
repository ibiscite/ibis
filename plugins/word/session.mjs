// The Word pane's picker session: the same turns the desktop pickers send.

/**
 * One picker session on the engine, opened the way the desktop pickers open
 * theirs: the pane sends what the person does, one turn at a time and in
 * order, and draws the state each turn returns.
 */
export function pickerSession(opening, call, unavailable, { waitFor = 120_000, now = Date.now } = {}) {
  const session = crypto.randomUUID();
  let frames = 0;
  let opened = null;
  let queue = Promise.resolve();
  let waiting = 0;
  let typed = null;
  let typing = null;
  async function send(method, params) {
    const reply = await call("picker", { session, frame: { jsonrpc: "2.0", id: ++frames, method, params } });
    if (reply?.error) throw new Error(reply.error.message || unavailable);
    return reply.result;
  }
  // A large library's first read answers "loading": ask again until it is
  // read or names its problem, as the desktop pickers do. A read that stalls
  // stops holding the pane's turns after `waitFor` ms; the pane shows it loading.
  async function open(params) {
    let opening = await send("picker/open", params);
    const until = now() + waitFor;
    while (opening?.libraries?.[0]?.condition === "loading" && now() < until) {
      opening = await send("picker/wait-library", { revision: opening.state.revision });
    }
    return opening;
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
