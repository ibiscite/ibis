import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { stripTypeScriptTypes } from "node:module";
import { runInNewContext } from "node:vm";
import { test } from "node:test";
import { createDemo, references, formats } from "../website/demo-model.mjs";
import { sharedKeys } from "../website/shared.mjs";

// Like the page-control tests, run the real script against a small synthetic DOM.
const keys = await sharedKeys();
const iconScript = stripTypeScriptTypes(await readFile(new URL("../website/shared/icon-art.ts", import.meta.url), "utf8")).replaceAll(/^export /gm, "");
const demoScript = (await readFile(new URL("../website/demo.js", import.meta.url), "utf8")).replaceAll(/^import .*;\n/gm, "").replace("export function setupDemo", "function setupDemo");
const template = await readFile(new URL("../website/pages/home.html", import.meta.url), "utf8");
const labels = Object.fromEntries([...template.match(/<figure class="picker"[\s\S]*?>/)[0].matchAll(/data-([\w-]+)="([^"]*)"/g)]
  .map(([, key, value]) => [key.replaceAll(/-([a-z])/g, (_, letter) => letter.toUpperCase()), value]));
function demoPage(platform) {
  let copies = 0, pastes = 0;
  const element = tag => ({ tag, children: [], attrs: {}, handlers: {}, dataset: {}, className: "", classList: { toggle() {} },
    append(...children) { this.children.push(...children); },
    prepend(...children) { this.children.unshift(...children); },
    replaceChildren(...children) { this.children = children; },
    get textContent() { return this.children.map(child => typeof child === "string" ? child : child.textContent).join(""); },
    set textContent(text) { this.children = [text]; },
    get firstChild() { return this.children[0]; },
    setAttribute(key, value) { this.attrs[key] = String(value); }, removeAttribute(key) { delete this.attrs[key]; }, toggleAttribute() {},
    addEventListener(key, fn) { this.handlers[key] = fn; }, insertAdjacentHTML() {}, focus() { this.focused = true; }, select() { this.selected = true; }, scrollIntoView() {},
    querySelectorAll(selector) { return this.children.filter(child => typeof child !== "string").flatMap(child => [
      ...((selector.startsWith(".") ? child.className.split(" ").includes(selector.slice(1)) : child.tag === selector) ? [child] : []),
      ...child.querySelectorAll(selector),
    ]); },
    querySelector(selector) { return this.querySelectorAll(selector)[0]; },
    replaceWith(replacement) { this.replacement = replacement; }, getBoundingClientRect() { return { bottom: 0 }; },
  });
  const figure = element("figure"), result = element("p"), section = element("section"), list = element("ol"), placeholder = element("div");
  figure.dataset = labels;
  placeholder.className = "picker-panel";
  figure.append(placeholder);
  const sentence = element("span"); sentence.textContent = "Sample sentence"; result.append(sentence);
  figure.closest = selector => selector === "section" ? section : list;
  const document = { ...element("document"), documentElement: { dataset: { platform } }, createElement: element,
    createElementNS: (_namespace, tag) => element(tag), querySelector: selector => selector === "[data-picker]" ? figure : result };
  const picker = runInNewContext(`${iconScript}\n${demoScript}\nsetupDemo({ onCopy, onPaste });`, { ...keys, document, createDemo, references, formats,
    onCopy: () => { copies++; }, onPaste: () => { pastes++; },
    matchMedia: () => ({ matches: false }) });
  const panel = placeholder.replacement, [add, copy] = panel.querySelector(".picker-actions").children, input = panel.querySelector("input");
  return { add, copy, input, panel, figure, result, picker, feedback: () => ({ copies, pastes }), reopen: figure.querySelector("button") };
}

for (const [platform, addCaps, copyCaps] of [
  ["macos", ["⇧↵"], ["↵"]],
  ["windows", ["Shift+Enter"], ["Enter"]],
  ["linux", ["Shift+Enter"], ["Enter"]],
]) test(`${platform} footer keeps system key caps through Add, Remove, no-match search and reopen`, () => {
  const { add, copy, input, panel, reopen } = demoPage(platform);
  const check = label => {
    assert.equal(add.attrs["aria-label"], label);
    assert.equal(add.attrs["aria-keyshortcuts"], "Shift+Enter");
    assert.equal(copy.attrs["aria-keyshortcuts"], "Enter");
    for (const [button, caps] of [[add, addCaps], [copy, copyCaps]]) {
      assert.deepEqual(button.querySelectorAll("kbd").map(cap => cap.textContent), caps);
      assert.equal(button.querySelectorAll(".key-plus").length, 0);
      assert.equal(button.querySelector(".key-caps").attrs["aria-hidden"], "true");
    }
  };
  check("Add"); add.handlers.click(); check("Remove"); add.handlers.click(); check("Add");
  input.value = "no sample reference matches"; input.handlers.input(); check("Add");
  assert.equal(add.disabled, true); assert.equal(copy.disabled, true);
  const escape = { key: "Escape", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, target: input, preventDefault() {} };
  for (let step = 0; step < 3; step++) panel.handlers.keydown(escape);
  assert.equal(panel.hidden, true);
  reopen.handlers.click(); check("Add"); assert.equal(panel.hidden, false);
});

test("shared cap labels are one cap per shortcut in native modifier order, with literal plus and slash keys", () => {
  for (const [accelerator, mac, expected] of [
    ["CmdOrCtrl+Shift+Alt+C", true, ["⌥⇧⌘C"]],
    ["CmdOrCtrl+Shift+Alt+C", false, ["Ctrl+Alt+Shift+C"]],
    ["+", true, ["+"]], ["+", false, ["+"]],
    ["CmdOrCtrl++", true, ["⌘+"]], ["CmdOrCtrl++", false, ["Ctrl++"]],
    ["CmdOrCtrl+/", true, ["⌘/"]], ["CmdOrCtrl+/", false, ["Ctrl+/"]],
  ]) assert.deepEqual(keys.keyCapLabels(accelerator, mac), expected, `${accelerator}, mac=${mac}`);
});

test("copy confirms once in the shelf and paste keeps the copied value through later edits", () => {
  const { copy, input, panel, figure, result, reopen, feedback, picker } = demoPage("macos");
  const capsule = panel.querySelector(".picker-status"), announce = figure.querySelector(".demo-status");
  const check = () => {
    assert.equal(panel.querySelectorAll(".picker-status").length, 1);
    for (const root of [figure, panel]) assert.equal(root.querySelectorAll(".copied-notice").length, 0);
    assert.equal(panel.querySelector(".picker-library").textContent, "Sample references");
  };
  check(); assert.equal(capsule.textContent, "");
  copy.handlers.click(); check();
  assert.deepEqual(feedback(), { copies: 1, pastes: 0 });
  assert.equal(capsule.textContent, "Copied");
  assert.equal(capsule.attrs["aria-hidden"], "true");
  assert.equal(announce.attrs.role, "status");
  assert.equal(announce.textContent, "Copied [@watson1953molecular]");
  input.value = "species"; input.handlers.input();
  const format = panel.querySelector("select"); format.value = "cite"; format.handlers.change();
  assert.equal(capsule.textContent, "");
  assert.equal(panel.querySelector("code").textContent, "\\cite{darwin1859origin}");
  assert.equal(announce.textContent, "Copied [@watson1953molecular]");
  input.value = "no sample reference matches"; input.handlers.input();
  assert.equal(copy.disabled, true); copy.handlers.click(); check();
  assert.deepEqual(feedback(), { copies: 1, pastes: 0 });
  result.querySelector("button").handlers.click();
  assert.deepEqual(feedback(), { copies: 1, pastes: 1 });
  assert.equal(result.textContent, "Sample sentence [@watson1953molecular].");
  assert.equal(announce.textContent, "Pasted [@watson1953molecular]");
  const escape = { key: "Escape", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, target: input, preventDefault() {} };
  for (let step = 0; step < 3; step++) panel.handlers.keydown(escape);
  assert.equal(panel.hidden, true);
  picker.open(); check(); assert.equal(input.focused, true); assert.equal(input.selected, true);
  assert.equal(panel.hidden, false);
  assert.equal(result.textContent, "Sample sentence [@watson1953molecular].");
});

test("website rows show plain titles and accessible reference details", () => {
  const { input, panel } = demoPage("macos");
  assert.equal(input.value, "");
  const rows = panel.querySelectorAll("li").filter(item => !item.hidden).map(item => item.querySelector(".pick"));
  assert.match(panel.querySelector(".picker-meta").textContent, /Recently added/);
  assert.deepEqual(rows.map(row => row.querySelector("strong").textContent), references.map(ref => ref.title));
  assert.deepEqual(rows.map(row => row.attrs["aria-label"]), references.map(ref =>
    `${ref.title}, ${ref.authors}, ${ref.year}, ${ref.where}, ${ref.key}`));
});

test("changing format updates the shelf and Copy label for one or several references", () => {
  const { panel, add, copy } = demoPage("macos"), select = panel.querySelector("select");
  for (const [value, label] of Object.entries(formats)) {
    select.value = value; select.handlers.change();
    assert.equal(copy.attrs["aria-label"], `Copy as ${label}`);
    const expected = createDemo(); expected.state.format = value;
    assert.equal(panel.querySelector("code").textContent, expected.output());
  }
  add.handlers.click();
  const second = panel.querySelectorAll(".pick")[1];
  second.handlers.click({ target: { closest: () => true } });
  select.value = "cite"; select.handlers.change();
  assert.equal(panel.querySelector("code").textContent, "\\cite{watson1953molecular,darwin1859origin}");
  assert.equal(copy.attrs["aria-label"], "Copy 2 as \\cite");
});

test("Escape clears search then closes; reopening keeps the citation shelf available", () => {
  const { input, panel, picker } = demoPage("macos");
  input.value = "species"; input.handlers.input();
  const escape = { key: "Escape", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, target: input, preventDefault() {} };
  panel.handlers.keydown(escape);
  assert.equal(input.value, "");
  assert.equal(panel.querySelector(".picker-shelf").hidden, false);
  panel.handlers.keydown(escape); assert.equal(panel.hidden, true);
  picker.open();
  assert.equal(panel.querySelector(".picker-shelf").hidden, false);
  assert.equal(panel.querySelector("code").textContent, "[@watson1953molecular]");
});

test("key demo searches fields, selects and combines known samples in order", () => {
  const demo = createDemo();
  assert.equal(demo.output(), "[@watson1953molecular]");
  demo.setQuery("watson nature 1953");
  assert.equal(demo.found().length, 1);
  demo.add("darwin1859origin"); demo.add("watson1953molecular"); demo.add("unknown");
  for (const [format, expected] of Object.entries({ pandoc: "[@darwin1859origin; @watson1953molecular]", cite: "\\cite{darwin1859origin,watson1953molecular}", autocite: "\\autocites{darwin1859origin}{watson1953molecular}", parencite: "\\parencites{darwin1859origin}{watson1953molecular}", textcite: "\\textcites{darwin1859origin}{watson1953molecular}", typst: "@darwin1859origin @watson1953molecular", keys: "darwin1859origin, watson1953molecular" })) {
    demo.state.format = format; assert.equal(demo.output(), expected, format);
  }
});

test("empty and no-match searches preserve a prepared citation; no selection refuses copy", () => {
  const demo = createDemo();
  demo.setQuery("");
  assert.equal(demo.found().length, 3);
  demo.add("watson1953molecular");
  demo.setQuery("no sample reference matches this");
  assert.deepEqual(demo.found(), []);
  assert.equal(demo.output(), "[@watson1953molecular]");
  assert.equal(demo.copy(), true);
  demo.add("watson1953molecular");
  assert.equal(demo.output(), "");
  assert.equal(demo.copy(), false);
  assert.equal(demo.state.copied, "[@watson1953molecular]");
});

test("copied receipt survives later edits and failed copy; paste uses that receipt", () => {
  const demo = createDemo();
  assert.equal(demo.copy(), true);
  demo.setQuery("species"); demo.state.format = "cite";
  demo.paste(); assert.equal(demo.state.pasted, "[@watson1953molecular]");
  assert.equal(demo.copy(), true);
  assert.equal(demo.state.pasted, "[@watson1953molecular]");
  demo.paste(); assert.equal(demo.state.pasted, "\\cite{darwin1859origin}");
  demo.setQuery("not present ".repeat(10000));
  assert.equal(demo.copy(), false);
  demo.paste(); assert.equal(demo.state.pasted, "\\cite{darwin1859origin}");
});

test("close and reopen preserves choices; reload starts the same practice task afresh", () => {
  const demo = createDemo(); demo.add("watson1953molecular"); demo.copy();
  demo.back(); demo.back(); demo.back();
  assert.equal(demo.state.open, false);
  demo.state.open = true;
  assert.deepEqual(demo.state.added, ["watson1953molecular"]);
  assert.equal(demo.state.copied, "[@watson1953molecular]");
  demo.state.format = "unknown";
  assert.equal(demo.copy(), false);
  assert.equal(demo.state.copied, "[@watson1953molecular]");
  const reloaded = createDemo();
  assert.equal(reloaded.state.query, "");
  assert.deepEqual(reloaded.state.added, []);
  assert.equal(reloaded.state.copied, null);
  assert.equal(reloaded.state.pasted, null);
  assert.equal(reloaded.output(), "[@watson1953molecular]");
});
