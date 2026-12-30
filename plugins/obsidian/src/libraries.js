// SPDX-License-Identifier: MIT
function invoke(command, args, input) {
  const [file, line] = host(command, args);
  return new Promise((resolve) => {
    const child = execFile(file, line, { timeout: 15_000, maxBuffer: 16 * 1024 * 1024, windowsHide: true }, (error, stdout, stderr) => {
      resolve({ error, stdout, stderr });
    });
    // If the command exits before reading stdin, its callback reports why.
    child.stdin.on("error", () => {});
    child.stdin.end(input);
  });
}

async function findCommand(plugin) {
  if (plugin.found) return plugin.found;
  const explicit = plugin.settings.command;
  for (const command of explicit ? [explicit] : commands()) {
    // Probe where the command will run. A Flatpak launch failure can look
    // like an Ibis findings exit, so require Ibis's version before caching it.
    const { error, stdout } = await invoke(command, ["--version"]);
    if (!error && stdout.startsWith("ibis ")) {
      if (explicit === plugin.settings.command) plugin.found = command;
      return command;
    }
  }
  throw new Error(NOT_INSTALLED);
}

/** Runs `ibis ARGS`; exit 1 means findings and still carries the answer. */
async function run(plugin, args, input) {
  const { error, stdout, stderr } = await invoke(await findCommand(plugin), args, input);
  if (error?.code === "ENOENT") throw new Error(NOT_INSTALLED);
  if (error && error.code !== 1) throw new Error(word("failed", { reason: firstLine(stderr) || error.message }));
  return { stdout, stderr };
}

function firstLine(text) {
  return String(text || "").trim().replace(/^ibis: /, "").split("\n")[0];
}

/**
 * The library files named in settings, as full paths: `~/` is the home
 * folder, and a path that is not absolute is in the vault, such as
 * `References/library.bib`.
 */
function libraryFiles(plugin) {
  const base = plugin.app?.vault?.adapter?.getBasePath?.();
  return plugin.settings.file
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line) => (line === "~" || line.startsWith("~/") ? join(homedir(), line.slice(2)) : isAbsolute(line) || !base ? line : join(base, line)));
}

/**
 * The libraries for a one-off `ibis` command, as its arguments: the files
 * the running server could open, or every file named before it has tried.
 */
function libraries(plugin) {
  const files = plugin.opened ?? libraryFiles(plugin);
  if (libraryFiles(plugin).length && !files.length && !plugin.settings.zotero) throw new Error(word("noLibrary", { path: plugin.missingFiles }));
  const args = files.flatMap((file) => ["--file", file]);
  if (plugin.settings.zotero) args.push("--zotero");
  return args;
}

/**
 * Opens each library file in the server Ibis started, so the plugin never
 * looks at files itself. A file that is not there is left out, so one moved
 * file does not stop the rest, and a notice names it once. With every file
 * named gone, searching stops with that notice.
 */
async function openFiles(plugin, ask) {
  const files = libraryFiles(plugin);
  const found = [];
  const gone = [];
  // Which file each library came from, to open its papers in Ibis.
  const fileOf = {};
  let before = [];
  for (const path of files) {
    try {
      const { libraries: opened } = await ask("libraries", { action: "open-file", path });
      for (const { id, kind } of opened) if (kind === "file" && !before.includes(id)) fileOf[id] = path;
      before = opened.map(({ id }) => id);
      found.push(path);
    } catch (error) {
      if (error.data?.reason !== "missing-file") throw error;
      gone.push(path);
    }
  }
  const missing = gone.join(", ");
  const none = files.length && !found.length && !plugin.settings.zotero;
  if (missing && plugin.missingFiles !== missing) new Notice(word(none ? "noLibrary" : "libraryNotFound", { path: missing }));
  plugin.missingFiles = missing;
  plugin.opened = found;
  plugin.fileOf = fileOf;
  if (none) throw new Error(word("noLibrary", { path: missing }));
}

/**
 * What the person chose in Ibis, which a vault follows where it names nothing
 * else: the style and language, whether citations are remembered, and the
 * libraries. Answers whether the style or language changed.
 */
async function follow(plugin, ask) {
  const before = plugin.choices;
  plugin.choices = await ask("choices", {});
  return !!before && (before.style !== plugin.choices.style || before.locale !== plugin.choices.locale);
}

/** The vault's style: its own, or the one chosen in Ibis. */
function vaultStyle(plugin) {
  return plugin.settings.style || plugin.choices?.style || DEFAULT_STYLE;
}

// A library choice can fail on a request as well as at startup.
function libraryProblem(reason) {
  if (reason?.data?.reason === "missing-file") return word("libraryGone");
  if (reason?.data?.reason === "no-library-chosen") return NO_LIBRARY_CHOSEN;
}

/** Words for a server that stopped by itself, from what it said last. */
function stopped(reason, stderr) {
  const problem = libraryProblem(reason);
  if (problem) return problem;
  const said = firstLine(stderr) || reason?.message;
  return said ? word("stoppedBecause", { reason: said }) : word("stoppedUnexpectedly");
}

// A vault's public methods share one library selection and one running ibis.
// Both bridges carry frames to the same engine. Each picker owns one opening.
function vaultLibraries(plugin) {
  let starting, pipe, generation = 0, serial = 0;
  const connections = new Set();
  function spawnPipe(command, args, changed, ended) {
    const child = spawn(...host(command, args), {windowsHide:true});
    const link = framed(child, {changed, stopped, tooLong:TOO_LONG, closed(error) {
      connections.delete(link);
      if (pipe === link) pipe = null;
      ended?.(error);
    }});
    connections.add(link);
    return Object.assign(link, {child});
  }

  function start() {
    if (starting) return starting;
    if (pipe) return Promise.resolve(pipe);
    const epoch = generation;
    starting = (async () => {
      const command = await findCommand(plugin);
      if (generation !== epoch) throw Error(stopped());
      const defaults = !plugin.settings.zotero && !libraryFiles(plugin).length;
      // An open vault can sit unused indefinitely. Give its RPC slot back
      // between bursts of work. Picker openings have their own lifetime.
      let idle, pending = 0;
      const link = spawnPipe(command, defaults ? ["__rpc_link","--app-libraries"] : ["__rpc_link"],
        undefined, () => window.clearTimeout(idle));
      const ask = async (method, params) => {
        window.clearTimeout(idle);
        pending++;
        try {
          const reply = await link.send({jsonrpc:"2.0", id:++serial, method, params});
          if (reply.error) throw Object.assign(Error(libraryProblem(reply.error) || reply.error.message), {data:reply.error.data});
          return reply.result;
        } finally {
          if (!--pending && connections.has(link)) idle = window.setTimeout(() => link.close(), 10_000);
        }
      };
      try {
        if (plugin.settings.zotero) await ask("libraries", {action:"open-zotero", libraries:["user"]});
        await openFiles(plugin, ask);
        await follow(plugin, ask);
        if (generation !== epoch) throw Error(stopped());
        link.call = ask;
        return pipe = link;
      } catch (error) {
        link.close();
        throw error;
      }
    })().finally(() => { if (epoch === generation) starting = null; });
    return starting;
  }

  async function picker() {
    const epoch = generation;
    if (libraryFiles(plugin).length || plugin.settings.zotero) await start();
    const command = await findCommand(plugin);
    if (generation !== epoch) throw Error(stopped());
    let stream;
    const body = new ReadableStream({ start(controller) { stream = controller; } });
    const zotero = plugin.settings.zotero;
    const files = libraryFiles(plugin).length ? plugin.opened ?? [] : [];
    const link = spawnPipe(command, ["__picker_link"], change => {
      if (["scene", "task", "opened"].includes(change.kind))
        stream.enqueue(change);
    }, () => stream.close());
    const reply = await link.send({jsonrpc:"2.0",id:0,method:"changes/subscribe",params:{}});
    if (!reply.result) {
      link.close();
      throw Error(stopped(reply.error));
    }
    return {
      vault:files.length || zotero ? {files,zotero} : undefined,
      call: (_, {frame}) => link.send(frame),
      follow: (_, signal) => {
        signal.addEventListener("abort", () => link.close(), {once:true});
        return {events:body};
      },
      close: () => link.close(),
    };
  }

  return {
    start, picker,
    get child() { return pipe?.child ?? null; },
    async call(method, params) { return (await start()).call(method, params); },
    stop() {
      generation++;
      plugin.opened = plugin.fileOf = undefined;
      starting = pipe = null;
      for (const link of connections) link.close();
    },
  };
}
