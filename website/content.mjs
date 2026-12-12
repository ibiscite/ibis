import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { sharedArt, sharedKeys } from "./shared.mjs";
const keys = await sharedKeys();
const art = await sharedArt();
const text = path => readFile(new URL(path, import.meta.url), "utf8");
export const escape = value => value.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");
export const pages = [
  { path: "/", file: "home", label: "Home", title: "{{headline}}", description: "A small, free app that puts the citation where you write, from Zotero or your own library, on Mac, Windows and Linux." },
  { path: "/get/", file: "get", label: "Get", title: "Get Ibis", description: "Download Ibis for Mac, Windows or Linux and choose your reference library." },
  { path: "/features/", file: "features", label: "Features", title: "Features", description: "What Ibis does today: find references, cite in Word, LaTeX, Markdown, Obsidian and any app, read PDFs, check sources and connect AI apps." },
  { path: "/cli/", file: "cli", label: "Command line", title: "Command line and AI agents", description: "Real Ibis command line examples and citation and reference-add tools for AI agents." },
];
// The sidebar: pages, and the home page's own sections.
export const sections = [
  { label: "Try it", key: "try", href: "/#try" },
  { label: "Where you write", key: "where", href: "/#where" },
  { label: "Why Ibis?", key: "why", href: "/#why" },
  { label: "Get Ibis", key: "get", href: "/get/", group: true },
  { label: "Features", key: "features", href: "/features/" },
  { label: "Command line", key: "cli", href: "/cli/" },
];
export const notFound = { path: "/404.html", title: "Page not found", description: "This Ibis page could not be found." };
const copyButton = command => `<button class="copy" type="button" data-copy="${escape(command)}" data-copied="Copied" data-failed="Select to copy" title="Copy"><svg class="icon icon-copy" viewBox="0 0 24 24" aria-hidden="true"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg><svg class="icon icon-check" viewBox="0 0 24 24" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg><span>Copy</span></button>`;
// Commands wrap between words, never inside a flag or a quoted value.
const words = line => line.replace(/("[^"]*"|\S+)/g, "\u0000$1\u0001").split(/\u0000|\u0001/).map((part, i) => i % 2 ? `<span class="word">${escape(part)}</span>` : escape(part)).join("");
const codeBlock = code => `<div class="code${code.includes("\n") ? "" : " single"}"><pre><code>${code.split("\n").map(words).join("\n")}</code></pre>${copyButton(code)}</div>`;
// Each command and its real output in one terminal block; Copy takes the command alone.
const transcripts = text => text.trim().split(/\n(?=\$ )/).map(block => {
  const [command, ...output] = block.split("\n"), line = command.slice(2);
  return `<div class="code terminal"><pre><code><span class="prompt" aria-hidden="true">$ </span>${words(line)}${output.map(line => "\n" + (line.startsWith("ibis: ") ? `<span class="stderr">${escape(line)}</span>` : escape(line))).join("")}</code></pre>${copyButton(line)}</div>`;
}).join("\n");

// Stories replay real Ibis output. Every step is a finished picture, stacked in one grid cell so the
// panel reserves its tallest height; the player only chooses which one shows and types the search text.
const svg = (name, size = "tile") => `<svg class="ui-icon" data-size="${size}" viewBox="${art.viewBox}" fill="currentColor" aria-hidden="true">${art.body[name]}</svg>`;
const storyButton = (button, extra = "") => `<span class="picker-static-control${button.primary ? " picker-primary" : ""}"${button.press ? ` data-press="${escape(button.press)}"` : ""}>${escape(button.label)}</span>${extra}`;
const storyRow = (row, selected) => `<li><div class="pick${selected ? " is-selected" : ""}"><span class="tile${row.added ? " is-added" : ""}">${row.added ? svg("check") : svg(selected ? "plus" : "article")}</span><span class="ref"><strong${row.flag ? ' class="flagged"' : ""}><span>${escape(row.title)}</span>${row.flag ? svg("warning", "control") : ""}</strong><span class="sub">${escape(row.sub)}${row.note ? ` · <em>${escape(row.note)}</em>` : ""}</span></span></div></li>`;
function storyScene(scene) {
  const empty = scene.empty && `<div class="story-empty">${svg("find")}<strong>${escape(scene.empty.title)}</strong><p>${escape(scene.empty.text)}</p><div class="story-buttons">${scene.empty.buttons.map(button => storyButton(button)).join("")}</div></div>`;
  const heading = scene.heading && `<p class="picker-meta"><span>${escape(scene.heading)}</span></p>`;
  const card = scene.card && `<div class="story-card">${scene.card.title ? `<strong>${escape(scene.card.title)}</strong>` : ""}<p>${escape(scene.card.text)}</p><div class="story-buttons">${scene.card.buttons.map(button => storyButton(button)).join("")}${scene.confirm ? `<span class="picker-status">${svg("check", "control")}<span>${escape(scene.confirm)}</span></span>` : ""}</div></div>`;
  const rows = scene.rows && `<ul class="picker-results">${scene.rows.map((row, index) => storyRow(row, index === (scene.selected ?? 0))).join("")}</ul>`;
  // A looked-up reference arrives above its row; a notice sits below the row it is about.
  return [empty, heading, ...(scene.cardFirst ? [card, rows] : [rows, card])].filter(Boolean).join("");
}
function storyPicker(story, chrome) {
  const scenes = story.scenes.map(scene => scene.same === undefined ? scene : { ...story.scenes[scene.same], ...scene });
  const last = scenes.length - 1, query = scene => scene.type ?? scene.paste, text = query(scenes.findLast(query));
  const attrs = scene => [query(scene) !== undefined ? `data-${scene.paste !== undefined ? "paste" : "type"}="${escape(query(scene))}"` : "", scene.select ? "data-select" : "", scene.press ? `data-press-prev="${escape(scene.press)}"` : ""].filter(Boolean).join(" ");
  const keys = scene => scene.keys ? `${scene.keys.map(key => `<kbd>${escape(key)}</kbd>`).join(" ")}${scene.paste !== undefined ? ` <span class="story-cue">${escape(chrome.pasted)}</span>` : ""}` : "";
  return `<div class="story-panel picker" aria-hidden="true"><div class="picker-panel" data-app-tokens data-platform="macos">
<div class="picker-search"><div class="picker-field"><span class="picker-mark" aria-hidden="true"><img class="logo-light" src="/assets/ibis-mark.svg" alt="" width="24" height="24"><img class="logo-dark" src="/assets/ibis-mark-on-dark.svg" alt="" width="24" height="24"></span><span class="picker-query story-query" data-placeholder="${escape(chrome.placeholder)}"><span class="story-text">${escape(text)}</span></span></div></div>
<div class="picker-middle story-stage">${scenes.map((scene, index) => `<div class="story-scene${index === last ? " is-current" : ""}" ${attrs(scene)}>${storyScene(scene)}</div>`).join("")}</div>
<div class="story-shelves">${scenes.map((scene, index) => `<div class="story-layer${index === last ? " is-current" : ""}">${scene.citation ? `<div class="picker-shelf" data-copied><div class="picker-citation"><span class="picker-beak"></span><code dir="ltr">${escape(scene.citation)}</code><span class="picker-beak picker-beak-end"></span></div>${scene.badge ? `<span class="story-badge">${escape(scene.badge)}</span>` : ""}</div>` : ""}</div>`).join("")}</div>
<div class="picker-foot"><span class="picker-static-control picker-format-static"><span>${escape(chrome.format)}</span>${svg("chevrons", "control")}</span><div class="picker-actions"><span class="picker-static-control picker-more"><span class="picker-action-label">${escape(chrome.commands)}</span><span class="key-caps"><kbd>⌘K</kbd></span></span><span class="picker-static-control picker-primary"><span class="picker-action-label">${escape(chrome.paste)}</span><span class="key-caps"><span class="key-cap"><kbd data-single data-label="↵">↵</kbd></span></span></span></div></div>
</div><div class="story-keys">${scenes.map((scene, index) => `<div class="story-layer${index === last ? " is-current" : ""}">${keys(scene)}</div>`).join("")}</div></div><p class="story-summary">${escape(story.summary)}</p>`;
}
const storyChat = story => `<div class="story-panel story-chat" aria-hidden="true">${story.lines.map(line => line.kind === "tool"
  ? `<p class="chat-line chat-tool is-current"><span class="chat-name">${escape(line.name)}</span><span class="chat-text">${escape(line.text)}</span></p>`
  : `<p class="chat-line chat-${line.kind} is-current"${line.kind === "answer" ? ` data-stream="${escape(line.text)}"` : ""}>${escape(line.text)}</p>`).join("")}</div><p class="story-summary">${escape(story.summary)}</p>`;
export async function content(html, page = pages[0], input = new URL(".", import.meta.url)) {
  const read = path => readFile(input instanceof URL ? new URL(path, input) : join(input, path), "utf8");
  const headline = JSON.parse(await text("../brand/settings.json")).words.tagline;
  const apps = JSON.parse(await read("content/writing-apps.json"));
  const { picker: chrome, stories } = JSON.parse(await read("content/stories.json"));
  // Invisible variants share a grid cell with the live draft, reserving the largest
  // sentence and explanation at the current width, including before scripts load.
  const draft = (output, reserve = false) => `<p class="draft${reserve ? " draft-reserve" : ""}"${reserve ? ' aria-hidden="true"' : ""}>DNA is a double helix <code class="key"${reserve ? "" : " data-out"}>${escape(output)}</code><span class="draft-end">&#8288;<span class="caret" aria-hidden="true"></span>.</span></p>`;
  const writing = `<div class="chips" role="tablist" aria-label="Where you write">${apps.map((app, i) => `<button class="key" type="button" role="tab" id="app-${app.id}" aria-controls="writing-example" aria-selected="${i === 0}" tabindex="${i === 0 ? 0 : -1}" title="${escape(app.name)}" data-output="${escape(app.output)}" data-explain="${escape(app.name)}: ${escape(app.note)}">@${app.id}</button>`).join("")}</div><div class="where-doc" id="writing-example" role="tabpanel" aria-labelledby="app-${apps[0].id}"><div class="draft-stack">${apps.map(app => draft(app.output, true)).join("")}${draft(apps[0].output)}</div><div class="draft-stack">${apps.map(app => `<p class="small draft-reserve" aria-hidden="true">${escape(app.name)}: ${escape(app.note)}</p>`).join("")}<p class="small" data-explanation>${escape(apps[0].name)}: ${escape(apps[0].note)}</p></div></div>`;
  const order = sections.filter((item, index) => sections.findIndex(other => other.href.split("#")[0] === item.href.split("#")[0]) === index);
  const next = order[(order.findIndex(item => item.href.split("#")[0] === page.path) + 1) % order.length];
  const values = { body: "", title: page.title, description: page.description, path: page.path, headline,
    ...Object.fromEntries(["plus", "book", "article", "check"].map(name => [`picker-icon-${name}`,
      `<svg class="ui-icon" data-size="${name === "check" ? "control" : "tile"}" viewBox="${art.viewBox}" fill="currentColor" aria-hidden="true">${art.body[name]}</svg>`])),
    "next-page": page === notFound ? "" : `<nav class="row next-page" aria-label="Next page"><div class="text"><a href="${next.href}"><span class="next-label">Next</span><span class="next-name">${escape(next.label)} <span class="key">@${next.key}</span></span><svg class="arrow" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 8h10M8.5 3.5 13 8l-4.5 4.5"/></svg></a></div></nav>`,
    robots: page === notFound ? '<meta name="robots" content="noindex">' : "",
    navigation: sections.map(item => { const href = page.path === "/" && item.href.startsWith("/#") ? item.href.slice(1) : item.href; return `<li${item.group ? ' class="group"' : ""}><a href="${href}"${page.path === item.href ? ' aria-current="page"' : ""}><span class="label">${escape(item.label)}</span> <span class="key">@${item.key}</span></a></li>`; }).join(""),
    page: page.file ?? "missing", terminal: transcripts(await read("content/terminal.txt")), "writing-apps": writing,
    "agent-any-prompt": codeBlock("Set up Ibis for me: https://ibiscite.org/setup"),
    "agent-claude-command": codeBlock("claude mcp add --scope user ibis -- ibis mcp --app-libraries --settings-client claude-code"),
    "agent-codex-command": codeBlock("codex mcp add ibis -- ibis mcp --app-libraries --settings-client codex"),
    ...Object.fromEntries(Object.entries(stories).map(([name, story]) => [`story-${name}`, story.lines ? storyChat(story) : storyPicker(story, chrome)])),
    "shorthand-result": escape(apps[0].output),
    "picker-shortcut": escape(keys.DEFAULT_PICKER_SHORTCUT),
    "shortcut-mac": escape(keys.keyLabel(keys.DEFAULT_PICKER_SHORTCUT, true)),
    "shortcut-other": escape(keys.keyLabel(keys.DEFAULT_PICKER_SHORTCUT, false)),
  };
  return html.replaceAll(/\{\{([\w-]+)\}\}/g, (token, key) => values[key] ?? token).replaceAll("{{headline}}", escape(headline));
}
