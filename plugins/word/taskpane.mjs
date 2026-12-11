// SPDX-License-Identifier: MIT
import { citations, citedRecords, citeClues, documentLanguage, documentOptions, documentStyle, findClues, run, survey, unlink, workKey } from "./client.mjs";
import { spaceAfter, textDocument, document as wordDocument } from "./office.mjs";
import { webDarkTheme, webLightTheme } from "./vendor/fluent-themes.mjs";

// The pane's words in the app's interface language, from the catalogue:
// `ibis word serve` writes this module for the language the app passes it.
import served, { direction, language as paneLanguage, picker as pickerWords, server, terms as servedTerms } from "./words.mjs";

/**
 * One of the pane's words, with each `{name}` in it filled in. A counted word
 * takes the form for its `count`'s plural category in the language that
 * formats it, or `other`.
 */
function fill(name, values = {}) {
  const word = served[name];
  const text = typeof word === "string" ? word : word.forms[new Intl.PluralRules(word.rules).select(values.count)] ?? word.forms.other;
  return text.replace(/\{(\w+)\}/g, (whole, key) => (key in values ? String(values[key]) : whole));
}

/** A word as text and elements, each `{name}` in it the element named, for `append`. */
function parts(name, nodes) {
  return served[name].split(/\{(\w+)\}/).map((part, index) => (index % 2 ? nodes[part] : part)).filter((part) => part !== "");
}

// CSL's locator terms, in the order people reach for them.
const TERM_ORDER = [
  "page", "chapter", "section", "paragraph", "figure", "table", "line", "note", "volume", "issue", "part",
  "book", "column", "folio", "verse", "act", "scene", "appendix", "equation", "supplement", "rule",
  "canon", "opus", "article-locator", "title-locator", "sub-verbo", "version", "timestamp", "elocation",
];
// A placeholder as the engine reads it, so its syntax stays as it is in every language.
const CLUE_EXAMPLE = "[cite: Rivera, marsh maps, p. 42]";

const words = {
  ...served,
  shortcut: (keys) => fill("shortcut", { keys }),
  pdfPage: (page) => fill("pdfPage", { page }),
  printedPage: (page) => fill("printedPage", { page }),
  citeAgain: (title) => fill("citeAgain", { title }),
  locatorFor: (title) => fill("locatorFor", { title }),
  terms: Object.fromEntries(TERM_ORDER.map((name) => [name, servedTerms[name] ?? name])),
  picker: pickerWords,
  restyled: (title) => fill("restyled", { title }),
  addTip: (key) => fill("addTip", { key }),
  remove: (title) => fill("remove", { title }),
  clueLocator: ({ term, value }) => term === "page" ? fill("printedPage", { page: value }) : `${(servedTerms[term] ?? term).toLowerCase()} ${value}`,
  include: (clue) => fill("include", { clue }),
  invalidClue: {
    "empty-reference": served.invalidClueEmptyReference,
    "too-long": served.invalidClueTooLong,
    "too-many-references": served.invalidClueTooManyReferences,
  },
  emptyLeft: (message) => fill("emptyLeft", { message }),
  refusals: {
    "no-style": served.refusalNoStyle,
    "unknown-style": served.refusalUnknownStyle,
    "unreadable-prefs": served.refusalUnreadablePrefs,
    "unreadable-field": served.refusalUnreadableField,
    "same-id": served.refusalSameId,
    reference: served.refusalReference,
    citation: served.refusalCitation,
    "locator-not-printed": served.refusalLocatorNotPrinted,
    "style-cannot-write": served.refusalStyleCannotWrite,
  },
  citedTimes: (count) => fill("citedTimes", { count }),
  copied: (format, count) => fill("copied", { format, count }),
  ready: (count, total) => fill("cluesReady", { count, total }),
  cluesCited: (count) => fill("cluesCited", { count }),
  writeResult: (count) => count ? fill("updatesMade", { count }) : served.noUpdates,
  kept: (count) => fill("keptEdited", { count }),
};

const savedView = "ibis-word-view";
const reconnected = "ibis-word-reconnected";
const searchDelay = 150;

async function rpc(method, params) {
  let failure = words.unavailable;
  let kind;
  try {
    const response = await fetch("/rpc", {
      method: "POST",
      headers: { "content-type": "application/json", "x-ibis-server": server },
      body: JSON.stringify({ method, params }),
    });
    const answer = await response.json();
    if (response.ok && answer.ok) return answer.data;
    kind = answer.error;
    // Ibis restarted, perhaps updated, since this pane loaded: load it again
    // from the new server rather than show its refusals.
    if (kind === "restarted") {
      try {
        sessionStorage.setItem(reconnected, "1");
      } catch {
        // Without storage the pane still reloads, only without the note.
      }
      location.reload();
    }
    if (kind === "library") failure = words.noLibrary;
  } catch {
    // A stopped server can fail before it sends a response.
  }
  throw Object.assign(new Error(failure), { kind });
}

/** Two references to the same record of the same library. */
const sameItem = (one, other) => Boolean(one && other) && JSON.stringify(one) === JSON.stringify(other);

/**
 * One picker session on the engine, opened the way the desktop pickers open
 * theirs: the pane sends what the person does, one turn at a time and in
 * order, and draws the state each turn returns.
 */
function pickerSession(opening) {
  const session = crypto.randomUUID();
  let frames = 0;
  let opened = null;
  let queue = Promise.resolve();
  let waiting = 0;
  let typed = null;
  let typing = null;
  async function send(method, params) {
    const reply = await rpc("picker", { session, frame: { jsonrpc: "2.0", id: ++frames, method, params } });
    if (reply?.error) throw new Error(reply.error.message || words.unavailable);
    return reply.result;
  }
  // The server lets a quiet pane's engine go: the pane opens again and repeats the turn once.
  async function opens(work) {
    for (let again = false; ; again = true) {
      try {
        opened ??= await send("picker/open", opening());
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
      opened = await send("picker/open", { ...opening(), resume: true });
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
        await rpc("picker", { session, acknowledge: done }).catch(() => {});
      }
    }),
  };
}

/** The app the pane cites in, as the desktop pickers name it, for its format and history. */
function officeApp(office, host, platform) {
  const mac = platform === office.PlatformType.Mac;
  if (host === office.HostType.PowerPoint) return mac ? "com.microsoft.Powerpoint" : "powerpnt.exe";
  if (host === office.HostType.Excel) return mac ? "com.microsoft.Excel" : "excel.exe";
  return mac ? "com.microsoft.Word" : "winword.exe";
}

function readView(page) {
  try {
    return page.defaultView.localStorage.getItem(savedView);
  } catch {
    return null;
  }
}

function rememberView(page, id) {
  try {
    page.defaultView.localStorage.setItem(savedView, id);
  } catch {
    // Word's webview can restrict storage.
  }
}

function luminance(color) {
  const hex = /^#?([0-9a-f]{6}|[0-9a-f]{3})$/i.exec(color?.trim());
  if (!hex) return undefined;
  const channels = hex[1].length === 3 ? hex[1].replace(/./g, "$&$&") : hex[1];
  const [red, green, blue] = channels.match(/../g).map((pair) => {
    const srgb = parseInt(pair, 16) / 255;
    return srgb <= 0.04045 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

export function mountPane(page, office, word, host, platform) {
  const get = (id) => page.getElementById(id);
  const controls = get("controls");
  const status = get("status");
  const welcome = get("welcome");
  const systemDark = page.defaultView.matchMedia("(prefers-color-scheme: dark)");
  let appliedTheme;
  function applyTheme(theme) {
    const background = luminance(theme?.bodyBackgroundColor);
    const foreground = luminance(theme?.bodyForegroundColor);
    const dark = background == null ? systemDark.matches
      : foreground == null || background === foreground ? background < 0.179 : background < foreground;
    const next = dark ? "dark" : "light";
    if (next === appliedTheme) return;
    appliedTheme = page.documentElement.dataset.theme = next;
    globalThis.Fluent.setTheme(dark ? webDarkTheme : webLightTheme);
  }
  const officeTheme = office.context?.officeTheme;
  applyTheme(officeTheme);
  // The theme Office last reported. Word for Mac keeps the one it opened with
  // when the system changes appearance, so then the system's own is followed.
  let reported = JSON.stringify(officeTheme ?? null);
  const fromOffice = (theme) => {
    reported = JSON.stringify(theme ?? null);
    applyTheme(theme);
  };
  systemDark.addEventListener("change", () => {
    const theme = office.context?.officeTheme;
    if (JSON.stringify(theme ?? null) === reported) applyTheme(undefined);
    else fromOffice(theme);
  });
  // Word for Windows updates officeTheme without raising OfficeThemeChanged,
  // so look again when the pane gains focus and every few seconds.
  if (officeTheme) {
    const again = () => {
      const theme = office.context.officeTheme;
      if (JSON.stringify(theme ?? null) !== reported) fromOffice(theme);
    };
    page.defaultView?.addEventListener("focus", again);
    page.addEventListener?.("visibilitychange", again);
    page.defaultView?.setInterval(again, 2000);
  }
  const themeChanged = office.EventType?.OfficeThemeChanged;
  if (officeTheme && themeChanged) {
    try {
      office.context.document?.addHandlerAsync?.(themeChanged, (event) => fromOffice(event.officeTheme));
    } catch {
      // Some hosts expose the theme without supporting its change event.
    }
  }
  // PowerPoint and Excel take citations as plain text: no fields to update.
  const textOnly = [office.HostType.PowerPoint, office.HostType.Excel].includes(host);
  if (![office.PlatformType.PC, office.PlatformType.Mac].includes(platform)
    || !(textOnly || (host === office.HostType.Word && office.context.requirements.isSetSupported("WordApi", "1.5")))) {
    welcome.dataset.refused = "";
    welcome.textContent = words.desktop;
    return;
  }

  // What a citation goes after: in Excel, the cell's own text, which the
  // citation joins rather than replaces.
  const selectedText = () => new Promise((resolve) => office.context.document.getSelectedDataAsync(
    office.CoercionType.Text, (result) => resolve(result.status === office.AsyncResultStatus.Succeeded ? String(result.value ?? "") : "")));
  // PowerPoint does not say where the cursor is (it reports a word next to
  // it), so a citation is spaced once it is in: found by comparing the
  // shape's text before and after, where PowerPoint may have added a space
  // of its own. PowerPoint leaves what went in selected, where the next
  // insert would replace it, so the cursor moves past it.
  const shapeText = (context) => {
    const shapes = context.presentation.getSelectedShapes();
    shapes.load("items/textFrame/textRange/text");
    return shapes;
  };
  const slide = async () => {
    if (!office.context.requirements.isSetSupported("PowerPointApi", "1.5")) return { before: "", keep: "" };
    const was = await globalThis.PowerPoint.run(async (context) => {
      const shapes = shapeText(context);
      await context.sync();
      return shapes.items.length === 1 ? shapes.items[0].textFrame.textRange.text : null;
    }).catch(() => null);
    const settle = async (inserted, { space = true } = {}) => globalThis.PowerPoint.run(async (context) => {
      const shapes = shapeText(context);
      await context.sync();
      if (shapes.items.length !== 1) return;
      const now = shapes.items[0].textFrame.textRange;
      // PowerPoint keeps a line break as one character of its own.
      const lines = (value) => value.replace(/[\r\v\u2028]/g, "\n");
      const text = lines(now.text);
      // With no text box selected, PowerPoint made one for the citation.
      const old = lines(was ?? "");
      const put = lines(inserted);
      let at = -1;
      let added = false;
      for (let from = text.indexOf(put); from >= 0 && at < 0; from = text.indexOf(put, from + 1)) {
        const end = from + put.length;
        for (const lead of [0, 1]) {
          for (const trail of [0, 1]) {
            if (at >= 0 || from < lead || (lead && text[from - 1] !== " ") || (trail && text[end] !== " ")) continue;
            if (text.slice(0, from - lead) + text.slice(end + trail) === old) {
              at = from;
              added = lead === 1;
            }
          }
        }
      }
      if (at < 0) return;
      const end = at + put.length;
      const spaced = space && !added && at > 0 && spaceAfter(text.slice(0, at));
      if (spaced) {
        now.getSubstring(at - 1, 1).text = `${now.text[at - 1]} `;
        await context.sync();
      }
      now.getSubstring(end + (spaced ? 1 : 0), 0).setSelected();
      await context.sync();
    }).catch(() => {});
    return { before: "", keep: "", settle };
  };
  const around = host === office.HostType.Excel
    ? async () => {
      const cell = await selectedText();
      // A range of cells comes back with tabs and new lines; only one cell is joined.
      const keep = /[\t\n]/.test(cell) ? "" : cell;
      return { before: keep, keep };
    }
    : slide;
  const plain = { rows: host === office.HostType.Excel, nowhere: words.nowhere, unsaved: words.unsaved, around };
  const withWord = textOnly ? async (callback) => callback(textDocument(office, plain))
    : (callback) => word.run((context) => callback(wordDocument(context)));
  const fields = (params) => rpc("fields", params);
  const style = get("style");
  const newStyle = () => {
    const typed = (style.control?.value ?? "").trim();
    return (typed === style.displayValue ? style.value : typed) || "apa";
  };
  // Fluent matches the displayed title on blur. Commit a typed CSL ID too,
  // including IDs that are prefixes of a suggested title.
  style.addEventListener("change", (event) => {
    if (event.target !== style.control) return;
    const typed = style.control.value.trim();
    const match = style.options.find(({ freeform, value, text }) => !freeform && (value === typed || text === typed));
    if (match) {
      style.control.value = match.text;
    } else {
      const custom = style.querySelector("fluent-option[freeform]");
      custom.value = typed;
      style.control.value = custom.text;
    }
  }, { capture: true });
  style.addEventListener("keydown", (event) => {
    if (event.key === "Enter") event.preventDefault();
  });
  const tablist = get("tabs");
  const views = get("views");
  let activeTab;
  let busy = false;
  // A click that brings the pane forward can start a refresh. Redrawing under
  // the pointer would swap the pressed button for a new one and lose the
  // click, so a redraw waits until the press ends.
  let pressing = null;
  page.addEventListener("pointerdown", () => {
    if (pressing) return;
    let done;
    const press = pressing = new Promise((resolve) => { done = resolve; });
    const release = () => setTimeout(() => {
      if (pressing === press) pressing = null;
      done();
    });
    page.addEventListener("click", release, { capture: true, once: true });
    page.addEventListener("pointercancel", release, { capture: true, once: true });
    // A press that ends outside the pane sends no click.
    setTimeout(release, 1500);
  }, { capture: true });
  const settled = () => pressing ?? Promise.resolve();
  const dismiss = get("dismiss");
  dismiss.addEventListener("click", () => {
    tell("");
    activeTab.focus();
  });

  function element(tag, className, text) {
    const node = page.createElement(tag);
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
    const namespace = "http://www.w3.org/2000/svg";
    const svg = page.createElementNS(namespace, "svg");
    const use = page.createElementNS(namespace, "use");
    svg.setAttribute("class", "icon");
    svg.setAttribute("aria-hidden", "true");
    if (slot) svg.setAttribute("slot", slot);
    use.setAttribute("href", `#icon-${name}`);
    svg.append(use);
    return svg;
  }

  rpc("styles", { limit: 100 }).then(({ styles, locales = [] }) => {
    const languages = get("language-options");
    for (const { tag, english } of [...locales].sort((a, b) => a.english.localeCompare(b.english))) {
      const option = element("fluent-option", null, english);
      option.setAttribute("value", tag);
      languages.append(option);
    }
    const list = get("style-options");
    for (const { id, title, curated } of styles) {
      if (!curated || id === "apa") continue;
      const option = element("fluent-option", null, title);
      option.setAttribute("value", id);
      list.append(option);
    }
  }).catch(() => {
    // The field still accepts a style ID when the catalogue is unavailable.
  }).finally(() => listCitations().catch(() => {
    // Word may not be ready yet; the next list of citations reads it.
  }));

  function tell(message, tone = "info") {
    if (message) {
      status.setAttribute("intent", tone);
      status.querySelector("use").setAttribute("href", `#icon-${tone}`);
    }
    status.hidden = !message;
    get("status-text").textContent = message;
  }

  function showError(error) {
    let message = error?.message || words.wordError;
    const refusal = /^Ibis refused: ([a-z-]+)(\.|$)/.exec(message);
    if (refusal) {
      const said = words.refusals[refusal[1]] ?? words.didNotFinish;
      message = message.includes("Its empty field") ? words.emptyLeft(said) : said;
    }
    tell(message, "error");
  }

  async function perform(trigger, action, fallback) {
    if (busy) return;
    const focused = page.activeElement;
    busy = true;
    tablist.inert = views.inert = true;
    trigger.dataset.busy = "";
    trigger.setAttribute("aria-busy", "true");
    const spinner = element("fluent-spinner");
    spinner.setAttribute("size", "tiny");
    spinner.setAttribute("slot", "start");
    spinner.setAttribute("aria-hidden", "true");
    if (trigger.getAttribute("appearance") === "primary") spinner.setAttribute("appearance", "inverted");
    trigger.prepend(spinner);
    tell("");
    try {
      await action();
    } catch (error) {
      showError(error);
    } finally {
      busy = false;
      tablist.inert = views.inert = false;
      spinner.remove();
      delete trigger.dataset.busy;
      trigger.removeAttribute("aria-busy");
      if (page.activeElement === page.body) {
        const target = focused?.isConnected && !focused.disabled && !focused.closest("[hidden]")
          && focused !== page.body ? focused : fallback?.();
        target?.focus({ preventScroll: true });
      }
    }
  }

  // A locator of any kind CSL knows, as Zotero's dialog offers.
  function locatorControl(initial) {
    const box = element("div", "locator");
    const term = element("fluent-dropdown", "locator-term");
    term.setAttribute("size", "small");
    term.setAttribute("aria-label", words.locator);
    const list = element("fluent-listbox");
    for (const [value, label] of Object.entries(words.terms)) {
      const option = element("fluent-option", null, label);
      option.setAttribute("value", value);
      list.append(option);
    }
    term.append(list);
    const value = element("fluent-text-input", "locator-value");
    value.setAttribute("control-size", "small");
    value.setAttribute("autocomplete", "off");
    box.append(term, value);
    const set = (locator) => {
      const chosen = locator?.term in words.terms ? locator.term : "page";
      for (const option of term.querySelectorAll("fluent-option")) option.selected = option.value === chosen;
      value.value = locator?.value ?? "";
    };
    const read = () => {
      const text = (value.value ?? "").trim();
      return text ? { term: term.value || "page", value: text } : null;
    };
    set(initial);
    return { box, set, read, value, label: (title) => value.setAttribute("aria-label", words.locatorFor(title)) };
  }
  const locatorText = ({ term, value }) => term === "page" ? words.printedPage(value) : `${(words.terms[term] ?? term).toLowerCase()} ${value}`;

  // A work the document cites, or a placeholder's match: its title, then its people and year.
  function recordRow(node, { title, authors = [], year, summary }, { count = 0 } = {}) {
    const byline = element("span", "byline");
    byline.append(element("span", "row-meta", [summary ?? authors.join(", "), count > 1 && words.citedTimes(count)].filter(Boolean).join(" · ")));
    if (year != null) byline.append(element("span", "row-year", year));
    node.replaceChildren(element("span", "row-title", title || words.untitled), byline);
  }

  // A result as the desktop pickers draw it: the title, the people and venue
  // with the locator, why it matched, and the date at the end. A reference in
  // the citation has a check; the highlighted one shows what to check first.
  function pickerRow(node, row, { added = false, note = null, highlighted = false } = {}) {
    const byline = [row.bylines[0] ?? row.full_byline, note].filter(Boolean).join(" · ");
    const reasons = row.match_reasons.join(" · ");
    const text = element("span", "row-copy");
    text.append(element("span", "row-title", row.title || words.untitled));
    if (byline || reasons) {
      const line = element("span", "row-line");
      if (byline) line.append(element("span", "row-meta", byline));
      if (reasons) line.append(element("span", "row-meta row-reason", reasons));
      text.append(line);
    }
    const end = element("span", "row-end");
    if (added) {
      const check = element("span", "row-added");
      check.title = words.picker["in-citation"];
      check.append(icon("checkmark"), element("span", "visually-hidden", words.picker["in-citation"]));
      end.append(check);
    }
    if (row.date_text) end.append(element("span", "row-year", row.date_text));
    node.replaceChildren(text, end);
    node.title = [row.title, row.full_byline, reasons, row.citation_key].filter(Boolean).join("\n");
    if (highlighted && row.flag) {
      const flag = element("span", "row-flag");
      flag.append(icon("warning"), element("span", null, [row.flag.title, row.flag.line].filter(Boolean).join(" ")));
      node.append(flag);
    }
  }

  function searchBox(label) {
    const box = get("search-box").content.firstElementChild.cloneNode(true);
    box.setAttribute("placeholder", label);
    const clear = box.querySelector("fluent-button");
    clear.setAttribute("aria-label", words.clearSearch);
    clear.title = words.clearSearch;
    return box;
  }

  // The picker's search, rows and keys over one engine session. The Cite
  // view and Swap's search for a replacement draw the same rows.
  function pickerView(session, box, list, empty, { enter, add, choose, shown }) {
    const input = box.control;
    input.setAttribute("role", "combobox");
    input.setAttribute("aria-label", box.getAttribute("placeholder"));
    input.setAttribute("aria-autocomplete", "list");
    input.setAttribute("aria-expanded", "false");
    input.ariaControlsElements = [list];
    const clear = box.querySelector("fluent-button");
    let state = null;
    let shownRows = [];
    const highlighted = () => shownRows.find(({ row }) => sameItem(row.id, state?.highlight))?.row ?? null;
    function render(next) {
      if (!next || !input.isConnected) return next;
      state = next;
      const { screen } = state;
      const chosen = new Map(state.citation.filter(({ added }) => added).map((entry) => [JSON.stringify(entry.row.id), entry]));
      shownRows = [];
      list.replaceChildren(...screen.sections.filter(({ rows }) => rows.length).map(({ kind, rows }, at) => {
        const group = element("div", "section");
        group.setAttribute("role", "group");
        const heading = element("div", "section-heading", words.picker[kind] ?? "");
        heading.id = `${list.id}-section-${at}`;
        group.setAttribute("aria-labelledby", heading.id);
        group.append(heading);
        for (const row of rows) {
          const node = element("div", "choice");
          node.id = `${list.id}-${shownRows.length}`;
          node.setAttribute("role", "option");
          const current = sameItem(row.id, state.highlight);
          node.setAttribute("aria-selected", String(current));
          const entry = chosen.get(JSON.stringify(row.id));
          pickerRow(node, row, { added: Boolean(entry), note: entry?.note, highlighted: current });
          node.addEventListener("mousedown", (event) => event.preventDefault());
          node.addEventListener("click", () => {
            if (busy) return;
            input.focus({ preventScroll: true });
            if (choose) choose(row);
            else void act({ intent: "highlight", item: row.id }).catch(failed);
          });
          // A double-click cites the row, as in the desktop pickers.
          node.addEventListener("dblclick", () => {
            if (!busy && enter) enter(row.id);
          });
          shownRows.push({ row, node });
          group.append(node);
        }
        return group;
      }));
      list.hidden = !shownRows.length;
      input.setAttribute("aria-expanded", String(shownRows.length > 0));
      const current = shownRows.find(({ row }) => sameItem(row.id, state.highlight))?.node;
      input.ariaActiveDescendantElement = current ?? null;
      current?.scrollIntoView({ block: "nearest" });
      // Why nothing is listed, and the lookups the engine offers when nothing matches.
      // Before a search the pane says how to begin; a library problem still shows.
      const nothing = screen.empty && !["new-library", "practice-offer", "practice-search"].includes(screen.empty.kind)
        ? screen.empty : null;
      const lookups = screen.no_match_actions.filter(({ enabled }) => enabled);
      empty.replaceChildren();
      if (nothing) empty.append(element("span", "empty-title", nothing.title));
      if (nothing?.detail) empty.append(element("span", "empty-detail", nothing.detail));
      for (const action of lookups) {
        empty.append(button(null, action.label, () => void act({ intent: "online", command: action.id }).catch(failed)));
      }
      empty.hidden = !nothing && !lookups.length;
      clear.hidden = !input.value;
      // Typing and moving answer with the rows first; the citation follows.
      if (screen.preview_pending && session.idle()) void act({ intent: "preview" }).catch(failed);
      shown?.(state, highlighted());
      return state;
    }
    const act = (intent) => session.act(intent).then(render);
    function failed(error) {
      if (input.isConnected) showError(error);
    }
    function clearQuery() {
      box.value = "";
      clear.hidden = true;
      input.focus({ preventScroll: true });
      return act({ intent: "clear-search" });
    }
    clear.addEventListener("click", () => void clearQuery().catch(failed));
    input.addEventListener("input", () => {
      clear.hidden = !input.value;
      if (status.getAttribute("intent") === "error") tell("");
      void session.type(input.value ?? "").then(render, failed);
    });
    input.addEventListener("keydown", (event) => {
      if (busy || event.isComposing || event.keyCode === 229) return;
      const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
      if (event.key === "Enter") {
        event.preventDefault();
        event.stopPropagation();
        if (add && (event.metaKey || event.ctrlKey)) add();
        else if (choose) highlighted() && choose(highlighted());
        else enter?.();
      } else if (event.key === "Tab" && add && !event.shiftKey && input.value?.trim() && state?.highlight) {
        // Tab adds what is typed and highlighted, as in the desktop pickers.
        event.preventDefault();
        add();
      } else if (step && shownRows.length) {
        event.preventDefault();
        void act({ intent: "move", step }).catch(failed);
      } else if (event.key === "Escape" && input.value) {
        event.preventDefault();
        void clearQuery().catch(failed);
      }
    });
    return {
      act,
      render,
      highlighted,
      state: () => state,
      // Adding clears the search in the engine; the box follows so the next reference starts fresh.
      showQuery(text) {
        if ((input.value ?? "") === text) return;
        box.value = text;
        clear.hidden = !text;
      },
      // The highlight Return cites only when the rows on screen answer what is typed.
      seen: () => (state && state.query === (input.value ?? "") ? state.highlight : null),
    };
  }

  function report({ written, kept, changed }) {
    const parts = [words.writeResult(written)];
    if (kept.length) parts.push(words.kept(kept.length));
    if (changed.length) parts.push(words.changed);
    // A citation that appears in the document needs no banner.
    if (written && !kept.length && !changed.length) return tell("");
    tell(parts.join(" "), kept.length || changed.length ? "warning" : "info");
  }

  // Text typed before the citation, such as a quotation, goes when the citation is refused.
  async function writeDocument(command, values = {}, before) {
    return withWord(async (doc) => {
      const typed = before ? await doc.type(before) : null;
      try {
        return await run(command, { style: newStyle(), defaultStyle: true, ...values }, doc, fields);
      } catch (error) {
        await typed?.remove();
        throw error;
      }
    });
  }

  // The write is done once Word has it. Word can hold its next answer until
  // the pane is clicked again, so the list gets a moment to catch up and
  // otherwise finishes on its own rather than keep the pane busy.
  async function write(command, values = {}, before) {
    const result = await writeDocument(command, values, before);
    report(result);
    const listing = listCitations();
    listing.catch(() => {});
    await Promise.race([listing, new Promise((resolve) => setTimeout(resolve, 2000))]);
  }

  // The style menu shows the document's own style, and choosing another one
  // restyles the document. A document with no citations yet takes the
  // chosen style with its first one.
  let shownStyle = null;
  function showStyle(id) {
    shownStyle = id;
    if (!id) return;
    const match = style.options.find(({ freeform, value }) => !freeform && value === id);
    const option = match ?? style.querySelector("fluent-option[freeform]");
    if (!match) {
      option.value = id;
      option.textContent = id;
    }
    // One check: the dropdown keeps an earlier option selected otherwise.
    for (const other of style.options) other.selected = other === option;
    // Fluent adds the menu's text field on its next update, which a start
    // on the Document tab can beat; the field then shows the selected option.
    if (style.control) style.control.value = option.text;
  }
  async function readStyle() {
    showStyle(await withWord(documentStyle));
    formatIn(shownStyle ?? newStyle());
  }
  style.addEventListener("change", () => {
    const chosen = newStyle();
    if (!shownStyle) formatIn(chosen);
    if (!shownStyle || chosen === shownStyle || busy) return;
    void allowBulk().then((allowed) => allowed ? perform(style, async () => {
      const result = await withWord((doc) => run("refresh", { style: chosen, defaultStyle: false }, doc, fields));
      await listCitations();
      shownStyle = chosen;
      formatIn(chosen);
      report(result);
      if (!result.changed.length) tell(words.restyled(style.control.value), "info");
    }) : showStyle(shownStyle));
  });

  const insert = get("insert");
  const results = get("results");
  const query = searchBox(words.searchLibrary);
  query.id = "query";
  get("library-search").append(query);
  // A citation can hold several references, each with its own page, text
  // around it and author shown or omitted, as in Zotero's citation dialog.
  const addButton = get("add");
  const more = get("more");
  const options = get("options");
  const omitAuthor = get("omit-author");
  const commandKey = platform === office.PlatformType.Mac ? "⌘" : "Ctrl";
  addButton.title = words.addTip(commandKey);
  get("start-keys").replaceChildren(
    ...parts("startInsert", { key: element("kbd", null, "Enter") }), page.createElement("br"),
    ...parts("startAdd", { key: element("kbd", null, `${commandKey}+Enter`) }),
  );
  // The works this document already cites, one click from citing again, as in Zotero's citation dialog.
  function showCited(listed) {
    const counts = new Map();
    for (const item of listed.flatMap((citation) => citation.items)) {
      const { csl } = item;
      if (!csl?.title) continue;
      const authors = (csl.author ?? []).map(({ literal, given, family }) =>
        literal || [given, family].filter(Boolean).join(" ")).filter(Boolean);
      const work = { title: csl.title, authors, year: csl.issued?.["date-parts"]?.[0]?.[0] };
      const key = workKey(item);
      const seen = counts.get(key);
      if (seen) seen.count += 1;
      else counts.set(key, { work, count: 1 });
    }
    const works = [...counts.values()];
    get("cited-items").replaceChildren(...works.map(({ work, count }) => {
      const row = element("li");
      const pick = button("subtle", null, () => {
        query.value = work.title;
        query.control.dispatchEvent(new Event("input", { bubbles: true }));
        query.control.focus({ preventScroll: true });
      });
      pick.className = "list-button";
      pick.title = words.citeAgain(work.title);
      const copy = element("span", "row-copy");
      recordRow(copy, work, { count });
      pick.append(copy);
      row.append(pick);
      return row;
    }));
    get("cited").hidden = !works.length;
    referenceList.hidden = !textOnly || !works.length;
  }
  // An untouched Fluent input has no value yet.
  const typed = (id) => (get(id).value ?? "").trim();
  const citeLocator = locatorControl(null);
  get("locator").append(citeLocator.box);
  // What the options panel sets for the reference it adds, over what the search read from the query.
  function chosenDetails() {
    const locator = citeLocator.read();
    const prefix = typed("prefix");
    const suffix = typed("suffix");
    const details = {
      ...(locator ? { locator } : {}),
      ...(prefix ? { prefix } : {}),
      ...(suffix ? { suffix } : {}),
      ...(omitAuthor.checked ? { form: "year-only" } : {}),
    };
    return Object.keys(details).length ? details : null;
  }
  function clearDetails() {
    for (const id of ["prefix", "suffix"]) get(id).value = "";
    citeLocator.set(null);
    omitAuthor.checked = false;
  }
  // The engine's citation: what Return cites, and the references added to it.
  const preview = get("preview");
  const notes = get("picker-notes");
  function showCitation(state, highlighted) {
    const tokens = new Map(state.screen.tokens.map((token) => [JSON.stringify(token.item), token]));
    const added = state.citation.filter((entry) => entry.added);
    get("basket-items").replaceChildren(...added.map(({ row, details, occurrence, note }) => {
      const item = element("li", "basket-item");
      const copy = element("span", "row-copy");
      const shownNote = [details.prefix, note ?? tokens.get(JSON.stringify(row.id))?.locator, details.suffix,
        details.form === "year-only" && words.authorOmitted].filter(Boolean).join(" · ");
      copy.append(element("span", "row-title", row.title || words.untitled));
      if (shownNote) copy.append(element("span", "row-meta", shownNote));
      const remove = button("subtle", null, () => void perform(remove, async () => {
        await library.act({ intent: "remove", item: row.id, occurrence: occurrence ?? null });
      }, () => query.control));
      remove.setAttribute("icon-only", "");
      remove.setAttribute("size", "small");
      remove.setAttribute("aria-label", words.remove(row.title));
      remove.title = words.remove(row.title);
      remove.append(icon("dismiss"));
      item.append(copy, remove);
      return item;
    }));
    get("basket").hidden = !added.length;
    const text = state.screen.preview?.text ?? state.screen.shown_preview?.text ?? "";
    preview.textContent = text;
    preview.hidden = !text || !state.citation.length;
    const said = [...state.status.map(({ text: line }) => line), ...(state.screen.preview?.warnings ?? []).map(({ text: line }) => line),
      state.screen.notice?.text];
    notes.replaceChildren(...[...new Set(said)].filter(Boolean).map((line) => statusNote(line)));
    // A reference just added from a lookup can be taken out again, as in the desktop pickers.
    const undo = state.screen.notice?.command === "undo-lookup" && state.screen.actions.find(({ id, enabled }) => id === "undo-lookup" && enabled);
    if (undo) notes.append(button(null, undo.label, () => void library.act({ intent: "online", command: "undo-lookup" }).catch(showError)));
    notes.hidden = !notes.childElementCount;
    insert.disabled = !state.citation.length;
    addButton.disabled = !highlighted;
    offerPdf(highlighted);
    showSuggestion(state);
    reviewAddition(state);
  }
  // A reference found online is saved to the library only after this review, as in the desktop pickers.
  const additionDialog = get("addition-dialog");
  let reviewing = null;
  function reviewAddition(state) {
    const review = state.screen.addition?.review;
    const key = review && JSON.stringify(review.confirm);
    if (!review || reviewing === key) return;
    reviewing = key;
    get("addition-title").textContent = review.target;
    get("addition-contents").textContent = review.contents.trim();
    const attachment = get("addition-attachment");
    attachment.hidden = !review.attachment;
    attachment.textContent = review.attachment ? `${review.attachment_label} · ${review.attachment}` : "";
    const save = get("addition-save");
    const cancel = get("addition-cancel");
    save.textContent = review.save_label;
    cancel.textContent = review.cancel_label;
    const answer = (intent) => () => {
      save.onclick = cancel.onclick = additionDialog.onclose = null;
      additionDialog.hide();
      reviewing = null;
      void library.act(intent).catch(showError);
    };
    save.onclick = answer({ intent: "confirm-lookup", confirm: review.confirm });
    cancel.onclick = additionDialog.onclose = answer({ intent: "cancel-lookup-preview" });
    additionDialog.show();
  }
  // A passage just highlighted in Zotero's reader, ready to cite with its page.
  const suggestion = get("suggestion");
  const citeSuggestion = get("suggestion-cite");
  let suggestionPoll;
  // The picker rule: the card takes the highlight and Return only when it was
  // there as the pane opened or came back into focus, with nothing chosen yet.
  // A card that arrives later never steals the highlight; typing or moving ends its lead.
  let freshLook = true;
  let suggestionLeads = false;
  function leadSuggestion(leads) {
    suggestionLeads = leads;
    suggestion.classList.toggle("leading", leads);
    results.classList.toggle("suggestion-leads", leads);
  }
  function showSuggestion(state) {
    const card = state.query ? null : state.suggestion;
    suggestion.hidden = !card;
    // The highlighted row is in the citation unadded; only a reference the person added keeps the card back.
    if (freshLook) leadSuggestion(Boolean(card) && !state.citation.some((entry) => entry.added));
    else if (!card) leadSuggestion(false);
    // Zotero's highlight often arrives a moment after the first state, so the look stays fresh until it does.
    if (!state.suggestion_pending) freshLook = false;
    if (card) {
      get("suggestion-title").textContent = card.title || words.untitled;
      const excerpt = get("suggestion-excerpt");
      excerpt.textContent = card.excerpt;
      excerpt.title = card.excerpt;
      get("suggestion-page").textContent = card.page ?? "";
      citeSuggestion.textContent = card.action_label;
    }
    // Zotero is read beside the pane; ask again until the read ends.
    clearTimeout(suggestionPoll);
    if (state.suggestion_pending) {
      suggestionPoll = setTimeout(() => {
        if (cite.idle()) void library.act({ intent: "presentation", presentation: { word_pane: true } }).catch(() => {});
      }, 150);
    }
  }
  query.addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      freshLook = false;
      leadSuggestion(false);
    }
  });
  citeSuggestion.addEventListener("click", () => void perform(citeSuggestion, () => library.act({ intent: "cite-suggestion" }), () => query.control));
  // Return on a leading card cites it straight into the document.
  async function insertSuggestion() {
    leadSuggestion(false);
    await library.act({ intent: "cite-suggestion" });
    await insertCitation(null, null, false);
  }
  const opening = () => ({
    app: officeApp(office, host, platform),
    file: null,
    identity: null,
    site: null,
    language: paneLanguage,
    rows_first: true,
    summoned: true,
    resume: false,
    presentation: { word_pane: true },
  });
  const cite = pickerSession(opening);
  const library = pickerView(cite, query, results, get("search-empty"), {
    enter: (clicked) => void perform(insert, () => (suggestionLeads && !clicked && !query.value && !library.state()?.citation.some((entry) => entry.added)
      ? insertSuggestion()
      : insertCitation(null, clicked))),
    add: () => addToCitation(),
    shown: showCitation,
  });
  // The highlighted reference joins the citation, with what the options panel set for it.
  async function addHighlighted() {
    const item = library.seen() ?? library.state()?.highlight;
    const details = chosenDetails();
    let state = await library.act({ intent: "add" });
    library.showQuery(state.query ?? "");
    const entry = state.citation.filter((one) => one.added && sameItem(one.row.id, item)).at(-1);
    if (details && entry) {
      state = await library.act({ intent: "details", item, occurrence: entry.occurrence, details: { ...entry.details, ...details } });
    }
    clearDetails();
    return state;
  }
  function addToCitation() {
    void perform(addButton, addHighlighted, () => query.control);
  }
  addButton.addEventListener("click", addToCitation);
  more.addEventListener("click", () => {
    options.hidden = !options.hidden;
    more.setAttribute("aria-expanded", String(!options.hidden));
    more.querySelector("use").setAttribute("href", `#icon-chevron-${options.hidden ? "down" : "up"}`);
  });
  // The picker formats in the document's style, or the one chosen here for a document without one.
  function formatIn(id) {
    if (id && id !== library.state()?.format) void library.act({ intent: "use-format", id }).catch(() => {});
  }
  // Return as in the desktop pickers: the engine checks the citation and
  // grants it as Word's citation fields hold it, the pane writes it, then
  // says the write ended. Text before it, such as a quotation, goes in first.
  async function insertCitation(before, clicked = null, withHighlight = true) {
    if (withHighlight && chosenDetails()) await addHighlighted();
    const seen = withHighlight ? clicked ?? library.seen() : null;
    const state = await library.act({ intent: "enter", seen, clicked, page: null, run_action: false });
    // A guess the person has not seen stays up to choose from.
    if (!state.deliver || !state.screen.preview) return;
    const { preview: shown, delivery_plan: plan } = state.screen;
    let result;
    await cite.deliver({
      ticket: shown.ticket,
      content_hash: shown.content_hash,
      intent: { action: "return", shown: plan.action, shown_reason: plan.reason ?? null, refusal: null },
      delivery: crypto.randomUUID().replaceAll("-", ""),
    }, async ({ word, text }) => {
      // With editable Word citations turned off in Ibis, the citation goes in as text.
      result = word
        ? await writeDocument("insert", {
          style: word.style,
          references: word.references.map(({ item, record, locator, prefix, suffix, suppress_author: suppressAuthor }) =>
            ({ id: item, record, locator, prefix, suffix, suppressAuthor })),
        }, before)
        : await withWord(async (doc) => {
          await doc.type(`${before ?? ""}${text}`);
          return { written: 1, kept: [], changed: [] };
        });
    });
    query.value = "";
    await library.act({ intent: "start-over" });
    formatIn(shownStyle ?? newStyle());
    await listCitations();
    report(result);
  }
  // In PowerPoint and Excel, the works this file cites, at the cursor.
  const referenceList = get("reference-list");
  referenceList.addEventListener("click", () => void perform(referenceList, () => write("bibliography")));
  get("insert-form").addEventListener("submit", (event) => {
    event.preventDefault();
    if (library.state()?.citation.length) void perform(insert, () => insertCitation(), () => query.control);
  });

  // A reference's PDF, searched for words to cite or quote with their page,
  // without opening the PDF or the library.
  const findPdf = get("find-pdf");
  const pdfPanel = get("pdf");
  const pdfQuery = get("pdf-query");
  const passages = get("pdf-passages");
  let pdf = null;
  let pdfCheck;
  let pdfSearch;
  function offerPdf(row) {
    clearTimeout(pdfCheck);
    if (!sameItem(pdf?.item, row?.id)) pdf = null;
    findPdf.hidden = !pdf;
    if (!row || pdf) return;
    pdfCheck = setTimeout(async () => {
      try {
        const { attachments } = await rpc("attachments", { item: { by: "id", value: row.id } });
        const found = attachments.find((file) => file.media_type === "application/pdf" && file.text === "available");
        if (found && sameItem(library.state()?.highlight, row.id)) {
          pdf = { item: row.id, title: row.title, attachment: found.id };
          findPdf.hidden = false;
        }
      } catch {
        // A reference whose files cannot be read offers no PDF.
      }
    }, searchDelay);
  }
  function closePdf() {
    pdfPanel.hidden = true;
    query.control.focus({ preventScroll: true });
  }
  findPdf.addEventListener("click", () => {
    if (!pdf) return;
    get("pdf-reference").textContent = pdf.title || words.untitled;
    pdfQuery.value = "";
    passages.replaceChildren();
    get("pdf-empty").hidden = true;
    pdfPanel.hidden = false;
    pdfQuery.control.focus({ preventScroll: true });
  });
  get("pdf-back").addEventListener("click", closePdf);
  pdfPanel.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      closePdf();
    }
  });
  // The whole sentence around the words found; where the passage cuts it off,
  // it ends at the last whole word with an ellipsis.
  function sentence(text, at, length) {
    const start = Math.max(...[". ", "! ", "? ", "…"].map((end) => {
      const found = text.lastIndexOf(end, at - 1);
      return found < 0 ? 0 : found + end.length;
    }));
    const ends = [".", "!", "?", "…"].map((end) => text.indexOf(end, at + length)).filter((found) => found >= 0);
    const end = ends.length ? Math.min(...ends) + 1 : text.length;
    const cut = start > 0 && text.slice(0, start).trim() === "…";
    const found = `${cut ? "…" : ""}${text.slice(start, end).trim()}`;
    return found.endsWith("…") ? `${found.slice(0, found.lastIndexOf(" ", found.length - 2)).trim()}…` : found;
  }
  function passageRow({ text, quote, cite_page: printed, pdf_page: physical }) {
    const row = element("li", "passage");
    row.append(element("span", "row-meta", printed ? words.printedPage(printed) : words.pdfPage(physical)));
    // The sentence that holds the words, with them marked; the whole passage on hover.
    const body = element("span", "passage-text");
    body.title = text;
    const at = Math.max(text.toLowerCase().indexOf(quote.toLowerCase()), 0);
    const shown = sentence(text, at, quote.length);
    const mark = shown.toLowerCase().indexOf(quote.toLowerCase());
    if (mark < 0) body.textContent = shown;
    else body.append(shown.slice(0, mark), element("mark", null, shown.slice(mark, mark + quote.length)), shown.slice(mark + quote.length));
    const actions = element("div", "passage-actions");
    // Ibis confirms the words are on that page of the PDF, and says when the
    // printed page is unknown, before anything is written.
    const use = (quoting) => () => void perform(insert, async () => {
      const found = await rpc("quote", {
        attachment: pdf.attachment,
        quote: quoting ? shown.replace(/^…|…$/g, "") : quote,
        pdf_page: physical,
      });
      citeLocator.set({ term: "page", value: String(found.cite_page ?? found.pdf_page) });
      pdfPanel.hidden = true;
      await insertCitation(quoting ? `“${shown.startsWith("…") ? "…" : ""}${found.quote}${shown.endsWith("…") ? "…" : ""}”` : null);
      if (found.notice) tell(found.notice, "warning");
    });
    // The whole page as text, to read around the words without opening the PDF.
    const preview = element("div", "page-text");
    preview.hidden = true;
    const toggle = button("subtle", words.showPage, async () => {
      if (!preview.hidden) {
        preview.hidden = true;
        toggle.textContent = words.showPage;
        return;
      }
      if (!preview.childNodes.length) {
        // The page as the PDF draws it where Ibis can, else as text. Papers
        // set notes, captions and tables small, so the page is drawn wide
        // enough to read at full size, and a click zooms in and out.
        const image = await rpc("page-image", { attachment: pdf.attachment, pdf_page: physical, width: 1600 }).catch(() => null);
        if (image?.png_base64) {
          const picture = element("img", "page-image");
          picture.src = `data:image/png;base64,${image.png_base64}`;
          picture.alt = words.pdfPage(physical);
          picture.title = words.zoomPage;
          picture.addEventListener("click", (event) => {
            const zoomed = preview.classList.toggle("zoomed");
            // Zoomed, each image pixel takes one screen pixel.
            picture.style.inlineSize = zoomed ? `${picture.naturalWidth / Math.max(1, devicePixelRatio)}px` : "";
            if (!zoomed) return;
            // Keep the spot that was clicked in view.
            const { left, top, width, height } = picture.getBoundingClientRect();
            const across = (event.clientX - left) / width;
            const down = (event.clientY - top) / height;
            preview.scrollLeft = across * picture.scrollWidth - preview.clientWidth / 2;
            preview.scrollTop = down * picture.scrollHeight - preview.clientHeight / 2;
          });
          picture.tabIndex = 0;
          picture.addEventListener("keydown", (event) => {
            if (event.key !== "Enter" && event.key !== " ") return;
            event.preventDefault();
            const { left, top, width, height } = picture.getBoundingClientRect();
            picture.dispatchEvent(new MouseEvent("click", { clientX: left + width / 2, clientY: top + height / 2 }));
          });
          preview.classList.add("as-image");
          preview.append(picture);
        }
      }
      if (!preview.childNodes.length) {
        try {
          const { pages } = await rpc("read", { attachment: pdf.attachment, first_page: physical, last_page: physical });
          const lines = (pages[0]?.text ?? "").split("\n").map((line) => line.trim()).filter(Boolean);
          preview.append(...lines.map((line) => {
            const paragraph = element("p");
            const found = line.toLowerCase().indexOf(quote.toLowerCase());
            if (found < 0) paragraph.textContent = line;
            else paragraph.append(line.slice(0, found), element("mark", null, line.slice(found, found + quote.length)), line.slice(found + quote.length));
            return paragraph;
          }));
        } catch (error) {
          showError(error);
          return;
        }
      }
      preview.hidden = false;
      toggle.textContent = words.hidePage;
      preview.querySelector("mark")?.scrollIntoView({ block: "nearest" });
    });
    toggle.setAttribute("size", "small");
    toggle.classList.add("page-toggle");
    actions.append(toggle);
    for (const [label, before] of [[words.quote, true], [words.cite, false]]) {
      const action = button("subtle", label, use(before));
      action.setAttribute("size", "small");
      action.title = `${label}: ${printed ? words.printedPage(printed) : words.pdfPage(physical)}`;
      actions.append(action);
    }
    row.append(body, actions, preview);
    return row;
  }
  pdfQuery.addEventListener("input", () => {
    clearTimeout(pdfSearch);
    const words_ = (pdfQuery.value ?? "").trim();
    const attachment = pdf?.attachment;
    passages.replaceChildren();
    get("pdf-empty").hidden = true;
    if (!words_ || !attachment) return;
    pdfSearch = setTimeout(async () => {
      try {
        const answer = await rpc("find", { attachment, query: words_ });
        if ((pdfQuery.value ?? "").trim() !== words_) return;
        passages.replaceChildren(...answer.passages.map(passageRow));
        get("pdf-empty").textContent = words.pdfNothing;
        get("pdf-empty").hidden = Boolean(answer.passages.length);
      } catch (error) {
        showError(error);
      }
    }, searchDelay);
  });

  const citationList = get("citations");
  const swapping = pickerSession(opening);
  let closeEditor;
  let swapId = 0;

  function editCitation(citation, row, toggle) {
    const form = element("form", "editor");
    form.id = toggle.getAttribute("aria-controls");
    const changes = [];
    let closeSwap;
    for (const [index, original] of citation.items.entries()) {
      const initial = original.locator
        ? { term: original.label.trim().replaceAll(" ", "-"), value: String(original.locator) }
        : null;
      const reference = element("div", "reference");
      const title = element("span", "row-title", original.title || (original.missing ? words.missing : words.untitled));
      const locator = locatorControl(initial);
      let replacement;
      changes.push(() => {
        const now = locator.read();
        if (!replacement && JSON.stringify(now) === JSON.stringify(initial)) return null;
        return { index, item: replacement?.id, locator: now, missing: original.missing };
      });

      const id = `swap-${++swapId}`;
      let panel;
      const swap = button("subtle", words.swap, () => {
        if (closeSwap === close) {
          close();
          return;
        }
        closeSwap?.();
        panel = element("div", "swap-picker");
        panel.id = id;
        const results = element("div", "rows");
        results.setAttribute("role", "listbox");
        results.setAttribute("aria-label", words.references);
        results.id = `${id}-results`;
        results.hidden = true;
        const query = searchBox(words.searchReplacement);
        const empty = element("p", "empty");
        empty.hidden = true;
        panel.append(query, results, empty);
        reference.append(panel);
        const replacements = pickerView(swapping, query, results, empty, {
          choose: (row) => {
            replacement = row;
            title.textContent = row.title || words.untitled;
            locator.label(title.textContent);
            close();
            swap.focus({ preventScroll: true });
          },
        });
        // Each search for a replacement starts afresh, on a picker of its own.
        void replacements.act({ intent: "start-over" }).catch(showError);
        swap.setAttribute("aria-expanded", "true");
        closeSwap = close;
        query.focus();
      });
      function close() {
        panel.remove();
        swap.setAttribute("aria-expanded", "false");
        closeSwap = undefined;
      }
      swap.setAttribute("aria-expanded", "false");
      swap.setAttribute("aria-controls", id);
      swap.setAttribute("size", "small");
      swap.prepend(icon("link", "start"));
      locator.label(title.textContent);
      reference.append(title, swap, locator.box);
      form.append(reference);
    }
    const actions = element("div", "editor-actions");
    const cancel = button(null, words.cancel, () => {
      closeEditor?.();
      toggle.focus({ preventScroll: true });
    });
    const save = element("fluent-button", null, words.save);
    save.setAttribute("appearance", "primary");
    save.type = "submit";
    actions.append(cancel, save);
    form.append(actions);
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      const revisions = changes.map((read) => read()).filter(Boolean).sort((a, b) => Number(b.missing) - Number(a.missing));
      if (!revisions.length) {
        closeEditor?.();
        toggle.focus({ preventScroll: true });
        return;
      }
      void perform(save, () => write("revise", { field: citation.id, original: citation, revisions }),
        () => get(toggle.id) ?? get("document-more"));
    });
    row.append(form);
    row.dataset.open = "";
    toggle.setAttribute("aria-expanded", "true");
    toggle.querySelector("use").setAttribute("href", "#icon-chevron-down");
    closeEditor = () => {
      closeSwap?.();
      form.remove();
      delete row.dataset.open;
      toggle.setAttribute("aria-expanded", "false");
      toggle.querySelector("use").setAttribute("href", "#icon-chevron-right");
      closeEditor = undefined;
    };
  }

  function statusNote(text) {
    const note = element("span", "status-note");
    note.append(icon("warning"), text);
    return note;
  }

  // The document's bibliography, once it has one: the main button goes there.
  let bibliographyField = null;
  const bibliographyButton = get("bibliography");
  function showBibliography(id, cited) {
    bibliographyField = id;
    bibliographyButton.textContent = id ? words.goToBibliography : words.bibliography;
    // Nothing to list yet: the button waits, quietly, for the first citation.
    const waiting = !id && !cited;
    bibliographyButton.disabled = waiting;
    if (waiting) bibliographyButton.removeAttribute("appearance");
    else bibliographyButton.setAttribute("appearance", "primary");
  }

  async function listCitations() {
    const { citations: listed, bibliography: shownBibliography, others } = await withWord(survey);
    showBibliography(shownBibliography, listed.length);
    // Another manager's citations stay as they are: only that app can update them.
    const otherNotes = Object.entries(others ?? {}).map(([app, count]) => fill("otherCitations", { app, count }));
    get("other-citations").hidden = !otherNotes.length;
    get("other-citations").replaceChildren(...otherNotes.map((line) => statusNote(line)));
    get("citation-count").textContent = listed.length ? new Intl.NumberFormat(paneLanguage).format(listed.length) : "";
    // Long documents read best under their own headings.
    const { headings, under } = listed.length ? await withWord((doc) => doc.sections()) : { headings: [] };
    showCited(listed);
    await readStyle();
    await readLanguage();
    await readDocumentOptions();
    await settled();
    unlinkArea.hidden = !canUnlink || !listed.length;
    closeEditor?.();
    const rows = listed.map((citation, index) => {
      const row = element("li", "citation");
      const name = citation.text || words.emptyCitation;
      const titles = citation.items.map((item) => item.title || (item.missing ? words.missing : words.untitled));
      const toggle = button("subtle", null, () => {
        const wasOpen = toggle.getAttribute("aria-expanded") === "true";
        closeEditor?.();
        if (wasOpen) return;
        // The citation shows in the text as it opens here; one Word has moved stays where it is.
        void withWord((doc) => doc.reveal(citation.id)).catch(() => {});
        if (citation.items.length) editCitation(citation, row, toggle);
      });
      toggle.className = "list-button";
      toggle.id = `citation-${index}`;
      if (citation.items.length) {
        toggle.setAttribute("aria-expanded", "false");
        toggle.setAttribute("aria-controls", `edit-${index}`);
        toggle.append(icon("chevron-right", "end"));
      } else {
        toggle.disabled = true;
      }
      const copy = element("span", "row-copy");
      copy.append(element("span", "row-title", name));
      if (titles.length) copy.append(element("span", "row-meta", titles.join(" · ")));
      toggle.append(copy);
      row.append(toggle);
      const issues = [citation.edited && words.manual, citation.missing && words.missing, citation.locked && words.locked].filter(Boolean);
      if (issues.length) {
        const caution = element("div", "caution");
        const note = statusNote(issues.join(" · "));
        const fix = button("subtle", words.fix, () => void perform(fix,
          () => write("fix", { field: citation.id, original: citation }), () => get(toggle.id) ?? get("document-more")));
        fix.setAttribute("size", "small");
        caution.append(note, fix);
        row.append(caution);
      }
      return row;
    });
    const groups = [];
    listed.forEach(({ id }, index) => {
      const at = headings.length ? under[id] ?? -1 : -1;
      if (groups.at(-1)?.at !== at) groups.push({ at, rows: [] });
      groups.at(-1).rows.push(rows[index]);
    });
    citationList.replaceChildren(...groups.flatMap(({ at, rows: grouped }) => {
      if (at < 0) return grouped;
      const section = element("li", "section");
      const list = element("ul", "rows");
      list.append(...grouped);
      section.append(element("h3", "section-title", headings[at].text || words.untitledHeading), list);
      return [section];
    }));
    get("document-empty").hidden = Boolean(rows.length);
  }

  // A rewrite of every citation under Track Changes leaves a tracked change
  // in each; the person says first whether that is wanted.
  const trackedDialog = get("tracked-dialog");
  function allowBulk() {
    return withWord((doc) => doc.tracking()).catch(() => false).then((tracked) => !tracked || new Promise((resolve) => {
      const answer = (value) => () => {
        get("tracked-confirm").onclick = get("tracked-cancel").onclick = trackedDialog.onclose = null;
        trackedDialog.hide();
        resolve(value);
      };
      get("tracked-confirm").onclick = answer(true);
      get("tracked-cancel").onclick = trackedDialog.onclose = answer(false);
      trackedDialog.show();
    }));
  }

  // Zotero keeps the citation language with the style in the document.
  const language = get("language");
  let shownLanguage = "";
  async function readLanguage() {
    shownLanguage = (await withWord(documentLanguage)) ?? "";
    for (const option of language.options) option.selected = option.value === shownLanguage;
  }
  language.addEventListener("change", () => {
    const locale = language.value ?? "";
    if (locale === shownLanguage || busy) return;
    void allowBulk().then((allowed) => allowed ? perform(language, async () => {
      const result = await withWord((doc) => run("language", { style: newStyle(), locale: locale || null }, doc, fields));
      await listCitations();
      report(result);
    }) : readLanguage());
  });

  const optionControls = page.querySelectorAll("[data-document-option]");
  let shownOptions = {};
  async function readDocumentOptions() {
    shownOptions = await withWord(documentOptions);
    for (const checkbox of optionControls) checkbox.checked = shownOptions[checkbox.dataset.documentOption];
  }
  for (const checkbox of optionControls) {
    const option = checkbox.dataset.documentOption;
    checkbox.addEventListener("change", () => {
      const checked = checkbox.checked;
      const saved = shownOptions[option] ?? false;
      if (checked === saved) return;
      if (busy) {
        checkbox.checked = saved;
        return;
      }
      void allowBulk().then((allowed) => allowed ? perform(checkbox, async () => {
        try {
          const result = await withWord((doc) => run("document-options", { style: newStyle(), [option]: checked }, doc, fields));
          await listCitations();
          report(result);
        } finally {
          checkbox.checked = shownOptions[option] ?? saved;
        }
      }) : (checkbox.checked = saved));
    });
  }

  // Document Preferences: style, language and reference options, out of the way until wanted.
  const preferencesToggle = get("preferences-toggle");
  preferencesToggle.addEventListener("click", () => {
    const open = get("preferences").hidden;
    get("preferences").hidden = !open;
    preferencesToggle.setAttribute("aria-expanded", String(open));
    preferencesToggle.querySelector("use").setAttribute("href", `#icon-chevron-${open ? "up" : "down"}`);
  });

  // Field.unlink needs WordApiDesktop 1.4; older Word shows no Unlink.
  const canUnlink = office.context.requirements.isSetSupported("WordApiDesktop", "1.4");
  const unlinkButton = get("unlink");
  const unlinkArea = get("unlink-area");
  const unlinkDialog = get("unlink-dialog");
  unlinkButton.addEventListener("click", () => unlinkDialog.show());
  get("unlink-cancel").addEventListener("click", () => unlinkDialog.hide());
  get("unlink-confirm").addEventListener("click", () => {
    unlinkDialog.hide();
    void allowBulk().then((allowed) => allowed && perform(unlinkButton, async () => {
      await withWord(unlink);
      await listCitations();
      tell(words.unlinked);
    }, () => get("bibliography")));
  });

  // The works this document cites, as a file's text on the clipboard. The
  // clipboard takes a promise in the click itself: Safari's web views allow a
  // copy only while the click is still being handled.
  const moreActions = get("document-more");
  for (const choice of get("export-menu").querySelectorAll("fluent-menu-item")) {
    choice.addEventListener("click", () => {
      const format = choice.textContent.trim();
      let count = 0;
      const text = withWord(citations).then(async (listed) => {
        const records = citedRecords(listed);
        count = records.length;
        if (!count) throw new Error(words.nothingCited);
        const answer = await rpc("records", { records, output: { kind: "preset", name: choice.dataset.format } });
        return answer.text;
      });
      void perform(moreActions, async () => {
        try {
          await navigator.clipboard.write([new ClipboardItem({ "text/plain": text.then((value) => new Blob([value], { type: "text/plain" })) })]);
        } catch (error) {
          // A refusal of the work itself says why; a refusal of the clipboard says so.
          await text;
          throw new Error(words.notCopied, { cause: error });
        }
        tell(words.copied(format, count), "info");
      });
    });
  }

  get("refresh").addEventListener("click", () => void allowBulk().then((allowed) =>
    allowed && perform(moreActions, () => write("refresh"), () => moreActions)));
  bibliographyButton.addEventListener("click", () => void perform(bibliographyButton, async () => {
    if (bibliographyField && await withWord((doc) => doc.reveal(bibliographyField))) return;
    await write("bibliography");
  }));

  // The list follows the document: after a quiet moment once the selection
  // moves, while the Document tab shows and Ibis is not writing.
  let following = null;
  function follow() {
    clearTimeout(following);
    following = setTimeout(() => {
      // Not under someone working in the pane, such as editing a citation.
      if (busy || closeEditor || page.hasFocus() || activeTab?.id !== "tab-document" || page.hidden) return;
      void listCitations().catch(() => {});
    }, 2000);
  }
  office.context.document?.addHandlerAsync?.(office.EventType.DocumentSelectionChanged, follow);
  page.addEventListener("visibilitychange", follow);

  const clueList = get("clue-results");
  const citeAll = get("cite-all");
  let found;
  let choices = [];

  function selectedClues() {
    return choices.filter(({ include }) => include.checked && !include.disabled);
  }

  function countClues() {
    const count = selectedClues().length;
    const total = found?.matches.length ?? 0;
    get("clue-count").textContent = total ? words.ready(count, total) : "";
    citeAll.disabled = !count;
  }

  function renderClues() {
    choices = [];
    const rows = (found?.matches ?? []).map((match, index) => {
      const clue = found.scan.clues[index].text;
      const row = element("li", "clue");
      const meta = element("span", "row-meta", clue);
      meta.title = clue;
      row.append(meta);
      if (match.outcome === "invalid") {
        row.append(statusNote(words.invalidClue[match.error]));
        return row;
      }

      const picks = match.references.map(() => 0);
      const include = element("fluent-checkbox");
      include.setAttribute("aria-label", words.include(clue));
      include.disabled = !match.references.every(({ candidates }) => candidates.length);
      include.checked = !include.disabled && match.references.every(({ decided }) => decided);
      include.addEventListener("change", countClues);
      choices.push({ index, include, picks, references: match.references });

      const summary = element("label");
      summary.htmlFor = include.id = `include-${index}`;
      function showPicks() {
        summary.replaceChildren(...match.references.map(({ locator, candidates }, at) => {
          const reference = element("span", "clue-reference");
          const title = element("span", "row-title clue-title", candidates[picks[at]]
            ? candidates[picks[at]].title || words.untitled
            : words.noMatch);
          reference.append(title);
          if (locator) reference.append(element("span", "clue-locator", words.clueLocator(locator)));
          return reference;
        }));
      }
      showPicks();
      const head = element("div", "match");
      head.append(include, summary);
      row.append(head);

      const alternatives = element("div", "alternatives");
      alternatives.id = `alternatives-${index}`;
      alternatives.hidden = true;
      const disclosure = button("subtle", null, () => {
        alternatives.hidden = !alternatives.hidden;
        disclosure.setAttribute("aria-expanded", String(!alternatives.hidden));
        disclosure.setAttribute("aria-label", alternatives.hidden ? words.pick : words.hideMatches);
        disclosure.querySelector("use").setAttribute("href", alternatives.hidden ? "#icon-chevron-down" : "#icon-chevron-up");
      });
      disclosure.setAttribute("icon-only", "");
      disclosure.setAttribute("size", "small");
      disclosure.append(icon("chevron-down"));
      disclosure.setAttribute("aria-label", words.pick);
      disclosure.title = words.pick;
      disclosure.setAttribute("aria-expanded", "false");
      disclosure.setAttribute("aria-controls", alternatives.id);
      if (match.references.some(({ candidates }) => candidates.length > 1)) {
        head.append(disclosure);
        row.append(alternatives);
      }
      match.references.forEach(({ query, candidates }, at) => {
        if (candidates.length < 2) return;
        if (match.references.length > 1) alternatives.append(element("p", "row-meta", query));
        const list = element("div", "alternative-list");
        const buttons = candidates.slice(0, 5).map((candidate, choice) => {
          const pick = button("subtle", null, () => {
            buttons[picks[at]].setAttribute("aria-pressed", "false");
            picks[at] = choice;
            pick.setAttribute("aria-pressed", "true");
            showPicks();
          });
          pick.setAttribute("aria-pressed", String(choice === 0));
          pick.className = "list-button";
          const copy = element("span", "row-copy");
          recordRow(copy, candidate);
          pick.append(copy);
          return pick;
        });
        list.append(...buttons);
        alternatives.append(list);
      });
      return row;
    });
    clueList.replaceChildren(...rows);
    countClues();
  }

  const find = get("find");
  find.addEventListener("click", () => void perform(find, async () => {
    found = undefined;
    renderClues();
    found = await withWord((doc) => findClues(doc, (params) => rpc("clues", params)));
    renderClues();
    // The list and its count say what was found.
    if (!found.matches.length) tell(words.noClues);
  }));
  citeAll.addEventListener("click", () => void allowBulk().then((allowed) => allowed && perform(citeAll, async () => {
    const selected = selectedClues().map(({ index, picks, references }) => ({
      index,
      references: references.map(({ candidates, locator, prefix }, at) => ({
        item: { by: "id", value: candidates[picks[at]].item },
        locator,
        ...(prefix ? { prefix } : {}),
      })),
    }));
    if (!selected.length) return;
    const result = await withWord((doc) => citeClues(doc, found.scan, selected, fields, newStyle()));
    found = undefined;
    renderClues();
    await listCitations();
    const message = words.cluesCited(selected.length);
    tell(result.changed.length ? `${message} ${words.changed}` : message, result.changed.length ? "warning" : "info");
  }, () => find)));

  function open(tab) {
    if (busy || !tab || tab === activeTab) return;
    activeTab = tab;
    rememberView(page, tab.id);
    // A note on what just happened belongs to the tab it happened on; a warning stays.
    if (status.getAttribute("intent") === "info") tell("");
    if (tab.id === "tab-document") void perform(moreActions, listCitations, () => tab);
  }

  tablist.addEventListener("change", (event) => open(event.detail));
  if (textOnly) {
    // One view: the Document and Placeholders tabs work on Word's fields.
    get("tab-document").hidden = get("tab-clues").hidden = tablist.hidden = true;
    get("cited-title").textContent = words.citedInFile;
    get("search-hint").append(element("p", "plain-note", words.plainText));
  }
  // Office runs the shortcut in shortcuts.json where it shares the pane's runtime.
  if (office.context.requirements.isSetSupported("SharedRuntime", "1.1")) {
    const mac = platform === office.PlatformType.Mac;
    get("search-hint").append(element("p", "plain-note", words.shortcut(mac ? "\u2303\u2325\u2318I" : "Ctrl+Alt+Shift+I")));
    office.actions.associate("ShowIbis", async () => {
      await office.addin.showAsTaskpane();
      if (!tablist.hidden) tablist.activeid = "tab-cite";
      query.focus();
    });
  }
  void cite.open().then(library.render).catch(showError);
  // Back from Zotero with nothing typed, the pane looks again for a fresh highlight.
  let reopened = Date.now();
  page.defaultView.addEventListener("focus", () => {
    if (busy || query.value || !pdfPanel.hidden || Date.now() - reopened < 2000 || !cite.idle()) return;
    reopened = Date.now();
    freshLook = true;
    void cite.reopen().then(async (state) => {
      await settled();
      library.render(state);
      formatIn(shownStyle ?? newStyle());
    }).catch(() => {});
  });
  welcome.hidden = true;
  controls.hidden = false;
  // The press that found Ibis restarted reloaded the pane instead of acting.
  try {
    if (sessionStorage.getItem(reconnected)) {
      sessionStorage.removeItem(reconnected);
      tell(words.reconnected, "warning");
    }
  } catch {
    // No storage, no note.
  }
  const saved = get(readView(page));
  if (saved?.parentElement === tablist && !saved.hidden) tablist.activeid = saved.id;
  if (tablist.activetab) open(tablist.activetab);
}

function start(page) {
  page.documentElement.lang = paneLanguage;
  page.documentElement.dir = direction;
  for (const node of page.querySelectorAll("[data-word], [data-label], [data-tip]")) {
    if (node.dataset.word) node.textContent = words[node.dataset.word];
    if (node.dataset.label) node.setAttribute("aria-label", words[node.dataset.label]);
    if (node.dataset.tip) node.title = words[node.dataset.tip];
  }
  const example = page.createElement("code");
  example.className = "clue-token";
  example.textContent = CLUE_EXAMPLE;
  page.getElementById("clue-help").append(...parts("clueHelp", { example }));
  page.getElementById("welcome").textContent = words.waiting;
}

if (globalThis.document) {
  start(document);
  await import("./vendor/web-components.min.js");
  globalThis.Office?.onReady(({ host, platform }) => mountPane(document, Office, globalThis.Word, host, platform));
}
