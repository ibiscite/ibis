// Apply the local preference before paint; the complete page works without it.
try {
  const choice = localStorage.getItem("ibis-theme");
  if (choice === "light" || choice === "dark") document.documentElement.dataset.theme = choice;
} catch { /* Storage is optional. */ }
const platform = navigator.userAgentData?.platform ?? navigator.platform;
if (/Mac/i.test(platform)) document.documentElement.dataset.platform = "macos";
else if (/Win/i.test(platform)) document.documentElement.dataset.platform = "windows";
else if (/Linux/i.test(platform)) document.documentElement.dataset.platform = "linux";

const THEME_KEY = "ibis-theme";
// Native :focus-visible can follow script focus into a text field after a click.
// Keep focus transfers accessible, but show rings only after keyboard input.
function focusRings() {
  const root = document.documentElement;
  document.addEventListener("pointerdown", () => { root.dataset.pointer = ""; }, true);
  document.addEventListener("keydown", () => { delete root.dataset.pointer; }, true);
}
function appearance() {
  const groups = [...document.querySelectorAll(".appearance")], root = document.documentElement;
  const media = matchMedia("(prefers-color-scheme: dark)");
  const dark = () => root.dataset.theme === "dark" || (!root.dataset.theme && media.matches);
  function show() { for (const group of groups) {
    const toggle = group.querySelector('[role="switch"]'), reset = group.querySelector(".appearance-system");
    toggle.setAttribute("aria-checked", String(dark())); toggle.title = `Switch to ${dark() ? "light" : "dark"} appearance`;
    reset.disabled = !root.dataset.theme; reset.textContent = reset.disabled ? reset.dataset.system : reset.dataset.useSystem;
  } }
  function choose(choice) {
    if (choice) root.dataset.theme = choice; else delete root.dataset.theme;
    try { if (choice) localStorage.setItem(THEME_KEY, choice); else localStorage.removeItem(THEME_KEY); } catch { /* Optional storage. */ }
    show();
  }
  for (const group of groups) {
    const toggle = group.querySelector('[role="switch"]'), reset = group.querySelector(".appearance-system");
    toggle.addEventListener("click", () => choose(dark() ? "light" : "dark"));
    reset.addEventListener("click", () => { choose(null); toggle.focus(); });
    group.hidden = false;
  }
  media.addEventListener("change", show); show();
}
function platforms() {
  const touchMac = /Mac/.test(navigator.platform) && navigator.maxTouchPoints > 1;
  if (/Android|iPhone|iPad|iPod/i.test(navigator.userAgent) || touchMac) return;
  const detected = { macos: "mac", windows: "windows", linux: "linux" }[document.documentElement.dataset.platform];
  if (!detected) return;
  const get = document.querySelector("[data-get]");
  if (get?.dataset[detected]) get.textContent = get.dataset[detected];
  if (detected !== "mac") for (const cap of document.querySelectorAll("[data-shortcut-other]")) {
    if (cap.dataset.shortcutOther) cap.textContent = cap.dataset.shortcutOther;
  }
}
function outboundLinks() {
  for (const link of document.querySelectorAll("main a[href], footer a[href], .index-note a[href]")) {
    if (link.closest(".rows, .button, .key")) continue;
    const url = new URL(link.href, location.href);
    if (!/^https?:$/.test(url.protocol) || url.origin === location.origin) continue;
    const mark = document.createElement("span"); mark.className = "outbound"; mark.setAttribute("aria-hidden", "true");
    // Keep the last word and its mark on the same line, including inside formatted links.
    const walker = document.createTreeWalker(link, 4);
    let tail, node;
    while ((node = walker.nextNode())) if (node.textContent.trim()) tail = node;
    if (!tail) { link.append(mark); continue; }
    const end = document.createElement("span"); end.className = "outbound-end";
    const word = tail.splitText(tail.textContent.search(/\S+\s*$/u));
    word.replaceWith(end); end.append(word, mark);
  }
}
const textEntry = target => target?.closest?.('input, textarea, select, [contenteditable]:not([contenteditable="false"])');
function keyboardHelp() {
  const dialog = document.querySelector(".keyboard-help"), button = document.querySelector(".keyboard-help-open");
  if (!dialog || !button) return;
  button.hidden = false;
  button.addEventListener("click", () => dialog.showModal());
  dialog.querySelector("button").addEventListener("click", () => dialog.close());
  document.addEventListener("keydown", event => {
    if (event.key !== "?" || event.ctrlKey || event.metaKey || event.altKey || event.repeat || event.isComposing || event.keyCode === 229 || textEntry(event.target) || dialog.open) return;
    event.preventDefault(); dialog.showModal();
  });
}
// One shortcut owner across all four pages; the app's matcher owns layouts and modifiers.
function pickerKeys({ DEFAULT_PICKER_SHORTCUT, matchesAccelerator }, open) {
  const mac = document.documentElement.dataset.platform === "macos", held = new Map();
  function show(event) {
    for (const cap of document.querySelectorAll("kbd[data-accelerator]")) cap.classList.toggle("pressed", [...held.values()].some(press =>
      matchesAccelerator({ ...press, ctrlKey: event.ctrlKey, metaKey: event.metaKey, altKey: event.altKey, shiftKey: event.shiftKey }, cap.dataset.accelerator, mac)));
  }
  document.addEventListener("keydown", event => {
    if (event.isComposing || event.keyCode === 229) return;
    held.set(event.code || event.key, { key: event.key, code: event.code });
    if (!event.repeat && !textEntry(event.target) && matchesAccelerator(event, DEFAULT_PICKER_SHORTCUT, mac)) {
      event.preventDefault();
      const help = document.querySelector(".keyboard-help");
      if (help?.open) help.close();
      if (document.querySelector("[data-picker]")) open(); else location.assign("/#try");
    }
    show(event);
  });
  document.addEventListener("keyup", event => { held.delete(event.code || event.key); show(event); });
  const release = () => { held.clear(); for (const cap of document.querySelectorAll("kbd.pressed")) cap.classList.remove("pressed"); };
  window.addEventListener("blur", release);
  document.addEventListener("visibilitychange", () => { if (document.hidden) release(); });
}
function peck() {
  const logo = document.querySelector(".logo");
  if (!logo || matchMedia("(prefers-reduced-motion: reduce)").matches || logo.classList.contains("pecking")) return;
  const finish = () => {
    logo.classList.remove("pecking"); logo.removeEventListener("animationend", finish); logo.removeEventListener("animationcancel", finish);
  };
  logo.addEventListener("animationend", finish); logo.addEventListener("animationcancel", finish);
  logo.classList.add("pecking");
}
// The browser's own share sheet, or a copied link where there is none; no third-party buttons.
function share() {
  const button = document.querySelector(".share"), status = document.querySelector(".share-status"), url = "https://ibiscite.org/";
  if (!button || !(navigator.share || navigator.clipboard)) return;
  button.hidden = false;
  button.addEventListener("click", async () => {
    try {
      if (navigator.share) await navigator.share({ title: "Ibis", text: document.querySelector("h1").textContent, url });
      else { await navigator.clipboard.writeText(url); status.textContent = status.dataset.copied; setTimeout(() => { status.textContent = ""; }, 2000); }
    } catch { /* Cancelled or blocked; nothing changed. */ }
  });
}
// Hovering a chip cites it in each form Ibis copies: Pandoc, LaTeX, then Typst's bare key.
function chips() {
  const hover = matchMedia("(hover: hover) and (pointer: fine)");
  if (!hover.matches) return;
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  for (const chip of document.querySelectorAll("main .key:not(code, button), .index nav .key")) {
    const original = chip.textContent, key = original.slice(1), forms = [`[@${key}]`, `\\cite{${key}}`, original];
    let timer, revision = 0;
    function show(form) {
      const current = chip.getBoundingClientRect().width, owner = ++revision;
      // Measure in the same context without changing the live pill or its neighbours.
      const measure = chip.cloneNode(false); measure.removeAttribute("id"); measure.textContent = form;
      Object.assign(measure.style, { inlineSize: "max-content", position: "fixed", visibility: "hidden", transition: "none" });
      chip.after(measure);
      const width = measure.getBoundingClientRect().width; measure.remove();
      chip.style.inlineSize = `${current}px`;
      // Shorter text fits immediately; longer text waits until its pill has expanded.
      if (width <= current) chip.textContent = form;
      chip.getBoundingClientRect();
      chip.style.inlineSize = `${width}px`;
      Promise.all(chip.getAnimations().map(animation => animation.finished)).then(() => {
        if (owner !== revision) return;
        chip.textContent = form;
        if (form === original) chip.style.removeProperty("inline-size");
      }).catch(() => { /* A newer hover or reset owns the pill. */ });
    }
    function reset(immediate = false) {
      clearTimeout(timer); revision++;
      if (immediate || !chip.style.inlineSize) { chip.textContent = original; chip.style.removeProperty("inline-size"); }
      else show(original);
    }
    chip.addEventListener("pointerenter", event => {
      if (event.pointerType === "touch" || !hover.matches || still.matches || document.hidden) { reset(true); return; }
      reset();
      let step = 0;
      timer = setTimeout(function cycle() {
        if (still.matches || !hover.matches || document.hidden) { reset(true); return; }
        show(forms[step++ % forms.length]); timer = setTimeout(cycle, 900);
      }, 150);
    });
    chip.addEventListener("pointerleave", () => reset(still.matches || document.hidden));
    still.addEventListener("change", () => reset(true)); hover.addEventListener("change", () => reset(true));
    document.addEventListener("visibilitychange", () => reset(true));
  }
}
function navigation() {
  const links = [...document.querySelectorAll('.index nav a[href^="#"]')];
  const targets = links.map(link => document.querySelector(link.getAttribute("href")));
  const bar = document.querySelector(".index nav ul");
  // Scroll the chip bar sideways only; scrollIntoView would also move the page.
  function reveal(link) {
    const chip = link.getBoundingClientRect(), view = bar.getBoundingClientRect(), room = 16;
    if (chip.left < view.left) bar.scrollLeft += chip.left - view.left - room;
    else if (chip.right > view.right) bar.scrollLeft += chip.right - view.right + room;
  }
  const edge = () => { const offset = Math.abs(bar.scrollLeft); bar.toggleAttribute("data-at-end", offset + bar.clientWidth >= bar.scrollWidth - 1); bar.toggleAttribute("data-at-start", offset <= 1); };
  bar.addEventListener("scroll", edge, { passive: true });
  window.addEventListener("resize", edge); edge();
  let pending = false, pinned = null;
  // A followed link keeps its own section current until the reader scrolls, even when the page end is reached.
  document.addEventListener("click", event => { const target = event.target.closest?.('a[href^="#"]'); pinned = target && targets.find(section => `#${section.id}` === target.getAttribute("href")) || null; });
  for (const type of ["wheel", "touchmove", "keydown"]) window.addEventListener(type, () => { pinned = null; }, { passive: true });
  function show() {
    pending = false;
    const visible = target => { const box = target.getBoundingClientRect(); return box.top < window.innerHeight && box.bottom > 0; };
    const bottom = window.scrollY + window.innerHeight >= document.documentElement.scrollHeight - 1;
    const current = pinned && visible(pinned) ? pinned : bottom ? targets.at(-1) : targets.filter(target => target.getBoundingClientRect().top <= window.innerHeight * .25).at(-1);
    links.forEach((link, index) => { if (targets[index] === current) {
      if (!link.hasAttribute("aria-current")) {
        link.setAttribute("aria-current", "location");
        reveal(link);
      }
    } else link.removeAttribute("aria-current"); });
  }
  const schedule = () => { if (!pending) { pending = true; requestAnimationFrame(show); } };
  window.addEventListener("scroll", schedule, { passive: true }); window.addEventListener("resize", schedule); show();
  const current = document.querySelector(".index nav a[aria-current]");
  if (current) reveal(current);
  edge();
}
// Shared chip tabs: explicit selection only, with arrows following the reading direction.
function chipTabs(region, select) {
  const tabs = [...region.querySelectorAll('[role="tab"]')];
  function show(tab) {
    for (const item of tabs) { item.setAttribute("aria-selected", String(item === tab)); item.tabIndex = item === tab ? 0 : -1; }
    select(tab);
  }
  tabs.forEach((tab, i) => {
    tab.addEventListener("click", () => show(tab));
    tab.addEventListener("keydown", event => {
      const direction = getComputedStyle(region).direction === "rtl" ? -1 : 1;
      const next = { ArrowRight: (i + direction + tabs.length) % tabs.length, ArrowLeft: (i - direction + tabs.length) % tabs.length, Home: 0, End: tabs.length - 1 }[event.key];
      if (next === undefined) return;
      event.preventDefault(); tabs[next].focus(); show(tabs[next]);
    });
  });
}
// Where you write: each tab rewrites the citation in the sentence. The explanation lives in the panel, never on the tabs.
function writingApps() {
  const where = document.querySelector("[data-where]");
  if (!where) return;
  const panel = where.querySelector('[role="tabpanel"]');
  const output = panel.querySelector("[data-out]"), explanation = panel.querySelector("[data-explanation]");
  chipTabs(where, tab => {
    panel.setAttribute("aria-labelledby", tab.id);
    if (output.textContent !== tab.dataset.output) {
      output.textContent = tab.dataset.output;
      output.classList.remove("landed"); void output.offsetWidth; output.classList.add("landed");
    }
    explanation.textContent = tab.dataset.explain;
  });
}
function agentApps() {
  const region = document.querySelector("[data-agent-tabs]");
  if (!region) return;
  const panels = [...region.querySelectorAll('[role="tabpanel"]')];
  const guide = region.querySelector("[data-agent-guide]"), guideBase = guide.href.split("#")[0];
  chipTabs(region, tab => {
    for (const panel of panels) {
      const inactive = panel.id !== tab.getAttribute("aria-controls");
      panel.setAttribute("aria-hidden", String(inactive));
      panel.inert = inactive;
    }
    guide.href = guideBase + tab.dataset.guide;
  });
}
// Copy a command: the button says Copied for a moment, and screen readers hear it.
function copyButtons() {
  if (!navigator.clipboard) { document.querySelectorAll(".copy").forEach(button => { button.hidden = true; }); return; }
  for (const button of document.querySelectorAll(".copy")) {
    const label = button.querySelector("span"), idle = label.textContent;
    let request = 0, timer;
    button.addEventListener("click", async () => {
      const current = ++request;
      clearTimeout(timer);
      try {
        await navigator.clipboard.writeText(button.dataset.copy);
        if (current !== request) return;
        label.textContent = button.dataset.copied; button.dataset.state = "copied"; peck();
      } catch {
        if (current !== request) return;
        label.textContent = button.dataset.failed; delete button.dataset.state;
      }
      timer = setTimeout(() => { label.textContent = idle; delete button.dataset.state; }, 1500);
    });
  }
}
// A teaching sketch of the typed shorthand; the app's engine owns the real parser.
function shorthand() {
  const box = document.querySelector("[data-shorthand]");
  if (!box) return;
  const refs = JSON.parse(box.dataset.references);
  const input = box.querySelector("[data-shorthand-input]"), parts = box.querySelector("[data-shorthand-parts]"), out = box.querySelector("[data-shorthand-out]");
  // Each typed word over what it means, underlined by its role.
  function showGloss(items) {
    const children = items.map(([role, typed, meaning], index) => {
      const previous = parts.children[index];
      const identity = JSON.stringify([role, typed, meaning]);
      if (previous?.dataset.identity === identity) return previous;
      const item = document.createElement("li"); item.dataset.role = role; item.dataset.identity = identity;
      if (role === "message") item.textContent = meaning;
      else {
        const word = document.createElement("b"), note = document.createElement("span");
        word.textContent = typed; note.textContent = meaning; item.append(word, note);
      }
      return item;
    });
    parts.replaceChildren(...children);
  }
  function insert(citation) {
    if (out.textContent === citation) return;
    out.textContent = citation; out.classList.remove("landed");
    if (citation) { void out.offsetWidth; out.classList.add("landed"); }
  }
  function render(land = true) {
    const words = input.value.trim().toLowerCase().split(/\s+/).filter(Boolean), terms = [];
    let prefix, locator, typedLocator;
    words.forEach((word, i) => {
      if (i === 0 && ["see", "cf.", "cf", "e.g."].includes(word)) prefix = word === "cf" ? "cf." : word;
      else if (["ch", "chap", "chapter"].includes(word) && /^\d+$/.test(words[i + 1] || "")) { locator = `chap. ${words[i + 1]}`; typedLocator = `${word} ${words[i + 1]}`; }
      else if (/^\d+([-–]\d+)?$/.test(word)) { if (!locator?.startsWith("chap")) { locator = /[-–]/.test(word) ? `pp. ${word.replace("-", "–")}` : `p. ${word}`; typedLocator = word; } }
      else terms.push(word);
    });
    const ref = terms.length ? refs.find(r => terms.every(t => r.words.includes(t))) : undefined;
    if (!ref) { showGloss(words.length ? [["message", "", parts.dataset.empty]] : []); insert(""); return; }
    showGloss([prefix && ["before", prefix, parts.dataset.before], ["reference", terms.join(" "), ref.label], locator && ["locator", typedLocator, locator]].filter(Boolean));
    insert(land ? `[${prefix ? prefix + " " : ""}@${ref.key}${locator ? ", " + locator : ""}]` : "");
  }
  const buttons = [...box.querySelectorAll("[data-try]")], examples = [...buttons.map(button => button.textContent.trim()), input.value];
  const still = matchMedia("(prefers-reduced-motion: reduce)"), pace = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--dur-1"));
  let stopped = document.activeElement === input, timer, index = 0, resume = begin;
  function schedule(next, delay) {
    clearTimeout(timer); resume = next;
    if (!stopped && !still.matches && !document.hidden) timer = setTimeout(next, delay);
  }
  function begin() {
    if (stopped || still.matches || document.hidden) return;
    input.value = ""; render();
    const example = examples[index];
    function type() {
      if (stopped || still.matches || document.hidden) return;
      input.value = example.slice(0, input.value.length + 1); render(false);
      if (input.value === example) schedule(() => {
        render(); index = (index + 1) % examples.length; schedule(begin, 2500);
      }, 600);
      else schedule(type, pace * (.65 + Math.random() * .7));
    }
    schedule(type, pace);
  }
  const stop = () => { stopped = true; clearTimeout(timer); };
  input.addEventListener("focus", stop);
  input.addEventListener("input", () => { stop(); render(); });
  buttons.forEach(button => button.addEventListener("click", () => { stop(); input.value = button.textContent; render(); }));
  for (const event of ["pointerdown", "pointermove", "keydown", "scroll"]) document.addEventListener(event, () => schedule(begin, 3000), { passive: true });
  document.addEventListener("visibilitychange", () => schedule(resume, 3000));
  still.addEventListener("change", () => schedule(resume, 3000));
  render();
  schedule(begin, 3000);
}
// Clips and stories share one player: play once when half visible, rest on the last state, offer a replay,
// pause offscreen, and never autoplay under reduced motion. A medium supplies play, restart, pause and its end.
function video(figure, video) {
  const medium = { element: video, onEnd() {}, play() { video.play()?.catch(() => { /* Blocked or unavailable: leave the poster. */ }); }, pause() { if (!video.paused) video.pause(); },
    restart() { video.currentTime = 0; }, paused: () => video.paused };
  video.addEventListener("ended", () => medium.onEnd());
  // Each clip is recorded in light and dark; follow the page's appearance. True when the sources changed.
  medium.retheme = () => {
    const root = document.documentElement, mode = root.dataset.theme === "dark" || (!root.dataset.theme && matchMedia("(prefers-color-scheme: dark)").matches) ? "dark" : "light";
    const swap = url => url.replace(/-(light|dark)\.(webp|webm|mp4)$/, `-${mode}.$2`);
    if (video.dataset.themes === "light" || swap(video.poster) === video.poster) return false;
    video.poster = swap(video.poster);
    for (const source of video.querySelectorAll("source")) source.src = swap(source.src);
    video.load();
    return true;
  };
  return medium;
}
// A story's steps are already in the page as finished pictures, so the final state is what shows without a script.
// The timeline only picks the current picture and types the search text. Timings are the app's feel: about 90 ms a key.
function story(figure) {
  const root = figure.querySelector(".story-panel"); if (!root) return;
  const medium = { element: root, onEnd() {} }, CANCEL = Symbol("cancel");
  const query = root.querySelector(".story-query"), text = query?.querySelector(".story-text");
  const scenes = [...root.querySelectorAll(".story-scene")], shelves = [...root.querySelectorAll(".story-shelves .story-layer")], keys = [...root.querySelectorAll(".story-keys .story-layer")];
  const lines = [...root.querySelectorAll(".chat-line")], answer = root.querySelector("[data-stream]");
  const finalText = text?.textContent ?? "";
  let token = 0, gate = false, running = false;
  const sleep = (ms, mine) => new Promise((resolve, reject) => {
    let left = ms, last = performance.now();
    const tick = () => { const now = performance.now(); if (mine !== token) return reject(CANCEL); if (!gate) left -= now - last; last = now; if (left <= 0) resolve(); else setTimeout(tick, 16); };
    tick();
  });
  const enter = element => { element.classList.remove("is-entering"); void element.offsetWidth; element.classList.add("is-entering"); element.addEventListener("animationend", () => element.classList.remove("is-entering"), { once: true }); };
  const current = (layers, index, animate) => layers.forEach((layer, i) => { layer.classList.toggle("is-current", i === index); if (i === index && animate) enter(layer); });
  const reveal = index => { current(scenes, index, true); current(shelves, index, true); root.querySelectorAll(".is-pressed").forEach(node => node.classList.remove("is-pressed")); };
  const setText = value => { if (text) text.textContent = value; };
  const flash = layer => layer?.querySelectorAll("kbd").forEach(kbd => { kbd.classList.add("pressed"); setTimeout(() => kbd.classList.remove("pressed"), 150); });
  const done = () => {
    reveal(scenes.length - 1); current(keys, keys.length - 1); setText(finalText);
    lines.forEach(line => line.classList.add("is-current")); if (answer) answer.textContent = answer.dataset.stream;
    delete query?.dataset.typing; delete query?.dataset.selected;
  };
  const wait = (ms, mine) => sleep(ms, mine);
  async function pickerTimeline(mine) {
    reveal(-1); current(keys, -1); setText("");
    let shown = "";
    for (const [index, scene] of scenes.entries()) {
      const { type, paste, pressPrev } = scene.dataset, last = index === scenes.length - 1;
      if (type !== undefined) {
        if (shown) { if ("select" in scene.dataset) { query.dataset.selected = ""; await wait(700, mine); delete query.dataset.selected; } else await wait(500, mine); }
        reveal(-1); current(keys, -1); setText(shown = "");
        await wait(350, mine);
        query.dataset.typing = "";
        for (const [n, char] of [...type].entries()) {
          setText(shown += char);
          await wait(n === 0 ? 160 : char === " " ? 190 : 90 + [0, 18, -8, 30, -12, 10][n % 6], mine);
        }
        await wait(150 - 90, mine); delete query.dataset.typing; reveal(index);
      } else if (paste !== undefined) {
        if (shown) await wait(500, mine);
        reveal(-1); current(keys, -1); setText(shown = "");
        await wait(450, mine);
        current(keys, index, true); flash(keys[index]); setText(shown = paste);
        await wait(150, mine); reveal(index);
      } else {
        await wait(600, mine);
        const target = pressPrev && scenes[index - 1].querySelector(`[data-press="${pressPrev}"]`);
        current(keys, index); flash(keys[index]); target?.classList.add("is-pressed");
        await wait(target && !keys[index].querySelector("kbd") ? 260 : 150, mine); reveal(index);
        if (target) target.classList.remove("is-pressed");
      }
      current(keys, keys[index].children.length ? index : -1);
      if (!last) await wait(2200, mine);
    }
  }
  async function chatTimeline(mine) {
    const full = answer.dataset.stream; lines.forEach(line => line.classList.remove("is-current"));
    answer.replaceChildren(Object.assign(document.createElement("span"), { textContent: "" }), Object.assign(document.createElement("span"), { className: "rest", textContent: full }));
    for (const line of lines) {
      await wait(line === lines[0] ? 300 : 900, mine); line.classList.add("is-current"); enter(line);
      if (line !== answer) continue;
      for (let n = 3; n <= full.length + 2; n += 3) { answer.firstChild.textContent = full.slice(0, n); answer.lastChild.textContent = full.slice(n); await wait(35, mine); }
    }
    answer.textContent = full;
  }
  const begin = () => {
    const mine = ++token; running = true; gate = false;
    (query ? pickerTimeline(mine) : chatTimeline(mine)).then(() => { running = false; done(); medium.onEnd(); }, error => { if (error !== CANCEL) throw error; });
  };
  Object.assign(medium, { paused: () => !running || gate,
    play() { if (running) gate = false; else begin(); },
    pause() { if (running) gate = true; },
    restart() { token++; running = false; gate = false; } });
  return medium;
}
function clips() {
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const PLAY = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 2.5v11l9.5-5.5z"/></svg>';
  for (const figure of document.querySelectorAll("figure.clip")) {
    const clip = figure.querySelector("video"), medium = clip ? video(figure, clip) : story(figure); if (!medium) continue;
    const button = document.createElement("button"); button.type = "button"; button.className = "clip-play"; button.innerHTML = PLAY;
    const label = () => { const text = ["ready", "idle"].includes(figure.dataset.state) ? "Play" : "Play again"; button.setAttribute("aria-label", text); button.title = text; };
    let started = false, visible = false;
    const rest = () => { figure.dataset.state = still.matches ? "ready" : "idle"; label(); };
    const run = () => { started = true; figure.dataset.state = "playing"; label(); medium.play(); };
    button.addEventListener("click", () => { medium.restart(); run(); });
    medium.onEnd = () => { figure.dataset.state = "ended"; label(); };
    (figure.querySelector(".story-frame") ?? figure).append(button);
    rest();
    still.addEventListener?.("change", () => { if (!started) rest(); });
    const theme = () => { if (!medium.retheme?.()) return; started = false; rest(); if (visible && !still.matches) run(); };
    theme();
    matchMedia("(prefers-color-scheme: dark)").addEventListener?.("change", theme);
    new MutationObserver(theme).observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    if (!("IntersectionObserver" in window)) { figure.dataset.state = "ready"; label(); continue; }
    new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting && entry.intersectionRatio >= .5;
      if (!entry.isIntersecting) { medium.pause(); return; }
      if (still.matches || figure.dataset.state === "ended") return;
      if (visible && medium.paused() && (!started || figure.dataset.state === "playing")) run();
    }, { threshold: [0, .5] }).observe(medium.element);
  }
}
// A link from another page lands on its section at once; smooth scrolling is only for moves within the page.
globalThis.addEventListener?.("load", () => requestAnimationFrame(() => document.documentElement.classList.add("smooth")));
document.addEventListener("DOMContentLoaded", () => {
  if (!document.querySelector(".index nav")) return; // Plain pages such as 404 need only the appearance applied above.
  focusRings(); appearance(); platforms(); keyboardHelp(); outboundLinks(); navigation(); share(); chips(); writingApps(); agentApps(); copyButtons(); shorthand(); clips();
  console.info("Curious how this page works? Ibis is open source: https://github.com/ibiscite/ibis");
  let lastMove = performance.now();
  const markMove = () => { lastMove = performance.now(); };
  window.addEventListener("scroll", markMove, { passive: true }); window.addEventListener("hashchange", markMove);
  document.addEventListener("click", event => { if (event.target.closest?.('a[href^="#"]')) markMove(); });
  if (!matchMedia("(prefers-reduced-motion: reduce)").matches && "IntersectionObserver" in window) {
    const observer = new IntersectionObserver(entries => {
      for (const entry of entries) if (entry.isIntersecting) { entry.target.classList.add("reveal"); observer.unobserve(entry.target); }
    }, { threshold: .1 });
    document.querySelectorAll("main section").forEach(section => observer.observe(section));
  }
  let replay = 0;
  document.querySelector(".logo").addEventListener("click", event => {
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    for (const image of event.currentTarget.querySelectorAll("img")) image.src = image.src.split("#")[0] + `#again-${++replay}`;
  });
  const demo = document.querySelector("[data-picker]") ? import("./demo.js").then(async ({ setupDemo }) => {
    const quiet = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--dur-2"));
    await new Promise(resolve => {
      const wait = () => { if (performance.now() - lastMove < quiet) requestAnimationFrame(wait); else resolve(); };
      requestAnimationFrame(wait);
    });
    const picker = setupDemo({ onCopy: peck, onPaste: peck });
    if (location.hash === "#try" && !textEntry(document.activeElement)) picker.open();
    return picker;
  }).catch(() => { /* The static illustration remains available. */ }) : Promise.resolve();
  import("./keys.js").then(keys => pickerKeys(keys, () => demo.then(picker => {
    if (!textEntry(document.activeElement)) picker?.open();
  }))).catch(() => { /* The page and static key caps remain available. */ });
});
