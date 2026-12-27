import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { setImmediate } from "node:timers/promises";
import { runInNewContext } from "node:vm";

const html = readFileSync(new URL("../crates/ibis-cli/src/mcp/card.html", import.meta.url), "utf8");

// Run the shipped script with only a message bridge and the elements it uses.
function host() {
  const messages = [];
  const parent = { postMessage: message => messages.push(structuredClone(message)) };
  const element = tag => ({
    tag, children: [], options: [],
    get textContent() { return this.children.map(node => node.textContent ?? node).join(""); },
    set textContent(text) { this.replaceChildren(text); },
    click() { this.onclick(); },
    addEventListener(name, handler) { this["on" + name] = handler; },
    setAttribute(name, value) { this[name] = value; },
    append(...nodes) { this.children.push(...nodes); },
    replaceChildren(...nodes) { this.children = nodes; },
  });
  const nodes = Object.fromEntries([...html.matchAll(/<(\w+) [^>]*id="(\w+)"[^>]*>/g)]
    .map(([markup, tag, id]) => [id, Object.assign(element(tag), { hidden: markup.includes(" hidden") })]));
  const window = { ...element(), parent };
  runInNewContext(html.split("<script>")[1].split("</script>")[0], {
    window, document: { getElementById: id => nodes[id], createElement: element,
      querySelectorAll: () => nodes.hits.children.map(item => item.children[0]) },
    ResizeObserver: class { observe() {} }, setTimeout() {}, clearTimeout() {},
  });
  const send = data => window.onmessage({ source: parent, data: { jsonrpc: "2.0", ...data } });
  const notify = (kind, params) => send({ method: "ui/notifications/tool-" + kind, params });
  const reply = async (request, result) => { send({ id: request.id, result }); await setImmediate(); };
  return { nodes, messages, notify, reply, show: structuredContent => notify("result", { structuredContent }) };
}

const quote = { citekey: "atlas", pdf_page: 8, cite_page: null, quote: "low tide", text: null,
  attachment: "file-a", notice: "Printed page unknown.", library_notes: ["Library is out of date."] };
const read = (text, extra = {}) => ({ structuredContent: {
  attachment: quote.attachment, pages_known: true, pages: [{ pdf_page: 8, text }], ...extra,
} });

test("local Reader guidance uses the PDF page and never asks for more data", () => {
  const { nodes, messages, show, notify } = host();
  show({ ...quote, cite_page: "iv" });
  assert.equal(nodes.reader.hidden, false);
  assert.match(nodes.readerHelp.textContent, /PDF page 8/);
  nodes.reader.open = true;
  notify("cancelled", {});
  assert.equal(nodes.reader.hidden, true);
  assert.equal(nodes.reader.open, false);
  assert.equal(nodes.readerHelp.textContent, "");
  show({ ...quote, attachment: undefined });
  assert.equal(nodes.reader.hidden, true);
  assert.equal(messages.length, 1); // initialize only
});

test("the quote stands alone until the user requests its physical page", async () => {
  const { nodes, messages, notify, show, reply } = host();
  notify("input", { arguments: { attachment: "other", pdf_page: 3 } });
  show({ ...quote, attachment: undefined });
  assert.ok(nodes.inspect.hidden);
  show(quote);
  assert.equal(nodes.words.textContent, quote.quote);
  assert.ok(nodes.controls.hidden);
  assert.equal(messages.length, 1); // initialize only
  nodes.inspect.click();
  assert.deepEqual(messages.at(-1).params, { name: "read",
    arguments: { attachment: "file-a", first_page: 8, last_page: 8, quote: "low tide" } });
  await reply(messages.at(-1), read("🌊 At low\ntide <img>", {
    quote_range: { start: 5, end: 13 }, next: { first_page: 9 },
  }));
  assert.equal(nodes.page.children[0], "🌊 At ");
  assert.equal(nodes.page.children[1].tag, "mark");
  assert.equal(nodes.page.children[1].textContent, "low\ntide");
  assert.equal(nodes.page.children[2], " <img>");
  assert.doesNotMatch(nodes.status.textContent, /part/i);
  assert.match(nodes.location.textContent, /Printed page unknown/);
  assert.match(nodes.warnings.textContent, /out of date/);
  assert.equal(messages.length, 2);
});

test("show source warnings and ambiguity without picking an occurrence", async () => {
  const { nodes, messages, show, reply } = host();
  show({ ...quote, text: "“low tide” (Bay, p. iv)", notice: "Citing page iv as supplied." });
  assert.match(nodes.words.textContent, /p\. iv/);
  nodes.inspect.click();
  const result = read("low tide, low\ntide", {
    source_health: { status: "findings", findings: [{ code: "source-warnings", count: 2 }] } });
  await reply(messages.at(-1), { ...result, content: [{ text: "Warning: Check the scan." }] });
  assert.match(nodes.status.textContent, /more than once/i);
  assert.match(nodes.status.textContent, /Check the scan/);
  assert.match(nodes.status.textContent, /library/i);
  assert.match(nodes.location.textContent, /as supplied/);
  assert.deepEqual(nodes.page.children, ["low tide, low\ntide"]);
});

test("never infer a highlight from literal text or use a partial page or invalid range", async () => {
  const { nodes, messages, show, reply } = host();
  const text = "low tide";
  const quote_range = { start: 0, end: 8 };
  for (const extra of [
    {}, { quote_range: { start: -1, end: 8 } }, { quote_range: { start: 1, end: 1 } },
    { quote_range: { start: 0, end: 9 } }, { quote_range: { start: 0, end: 7.5 } },
    { quote_range, pages: [{ pdf_page: 8, cut: true, text }] },
    { quote_range, next: { first_page: 8, offset: 8 } },
    { quote_range, next: { offset: 8 } },
  ]) {
    show(quote);
    nodes.inspect.click();
    await reply(messages.at(-1), read(text, extra));
    assert.deepEqual(nodes.page.children, [text]);
    if (extra.pages || extra.next) assert.match(nodes.status.textContent, /part/i);
  }
});

test("a quote expanded beyond the input limit still lets the user read the page", async () => {
  const { nodes, messages, show, reply } = host();
  const text = "ffi".repeat(350);
  show({ ...quote, quote: text });
  nodes.inspect.click();
  assert.equal(messages.at(-1).params.arguments.quote, undefined);
  await reply(messages.at(-1), read(text));
  assert.deepEqual(nodes.page.children, [text]);
});

test("reject unverified pages and report refusals, including after reopening", async () => {
  const { nodes, messages, show, reply } = host();
  show(quote);
  nodes.inspect.click();
  await reply(messages.at(-1), read("low tide", { quote_range: { start: 0, end: 8 } }));
  assert.equal(nodes.page.children[1].tag, "mark");
  nodes.inspect.click();
  const proof = { quote_range: { start: 0, end: 8 } };
  for (const result of [read("low tide", { ...proof, attachment: "other" }), read("low tide", { ...proof, pages_known: false }),
    read("", { ...proof, pages: [{ pdf_page: 9, text: "low tide" }] }), read("  "), read("", { pages: [] }),
    { isError: true, content: [{ text: "File access revoked." }] }]) {
    nodes.inspect.click();
    await reply(messages.at(-1), result);
    assert.ok(nodes.page.hidden);
    assert.ok(nodes.status.textContent);
    if (result.isError) assert.match(nodes.status.textContent, /access revoked/);
    nodes.inspect.click();
  }
});

test("search shows the server’s PDF notice with or without matches", () => {
  const { nodes, show } = host();
  const unread = [{ reason: "switched-off" }];
  const guidance = "This search skips PDFs in libraries where file reading is off. Check Settings › AI Apps › Read files.";
  show({ hits: [{ ref: "atlas" }], complete: true, unread, guidance });
  assert.ok(nodes.note.textContent.includes(guidance));
  show({ hits: [{ ref: "atlas" }], complete: false, more_matches: true, unread, guidance });
  assert.match(nodes.note.textContent, /More references/);
  assert.ok(nodes.note.textContent.includes(guidance));
  const empty_message = "No matches in what was searched. " + guidance;
  show({ hits: [], complete: false, unread, empty_message });
  assert.equal(nodes.note.textContent, empty_message);
});

test("search and cite still show server notices and the requested citation", async () => {
  const { nodes, messages, show, reply } = host();
  show({ hits: [{ ref: "atlas" }], complete: false, more_matches: true, library_notes: ["Library needs attention."] });
  assert.match(nodes.note.textContent, /More references/);
  assert.match(nodes.note.textContent, /Library needs attention/);
  nodes.hits.children[0].children[0].click();
  assert.equal(messages.at(-1).params.arguments.items[0].ref, "atlas");
  const checks = "Notice: Supplied page.\nLoss: Missing title.\nWarning: Check date.";
  await reply(messages.at(-1), { structuredContent: { text: "(Bay, 2025)" }, content: [{ text: checks }] });
  assert.equal(nodes.note.textContent, checks);
  assert.equal(nodes.text.value, "(Bay, 2025)");
  assert.equal(nodes.copy.disabled, false);
  assert.equal(messages.at(-1).method, "ui/update-model-context");
});

test("late answers cannot replace a newer result or undo cancellation", async () => {
  const { nodes, messages, notify, show, reply } = host();
  show({ hits: [{ ref: "atlas" }] });
  nodes.hits.children[0].children[0].click();
  const citation = messages.at(-1);
  assert.equal(citation.params.name, "cite");
  show(quote);
  await reply(citation, { structuredContent: { text: "stale" } });
  assert.ok(nodes.controls.hidden);
  nodes.inspect.click();
  const first = messages.at(-1);
  nodes.inspect.click();
  nodes.inspect.click();
  const second = messages.at(-1);
  await reply(first, read("stale"));
  assert.ok(nodes.page.hidden);
  notify("cancelled");
  await reply(second, read("late"));
  assert.ok(nodes.page.hidden);
  assert.match(nodes.note.textContent, /cancelled/);
});
