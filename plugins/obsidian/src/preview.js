// SPDX-License-Identifier: MIT
const drawings = new WeakMap();

async function renderCitations(plugin, el, ctx, again = false) {
  if (!plugin.settings.render) return;
  // Reading view gives the section's source. A callout, table cell or embed
  // that Live Preview draws gives none: its rendered text keeps the citations.
  const info = ctx.getSectionInfo?.(el);
  // Kept as drawn, so a new style or library can draw it again.
  if (!info && !plugin.parts.has(el)) {
    if (plugin.parts.size > 500) for (const old of plugin.parts.keys()) if (!old.isConnected) plugin.parts.delete(old);
    plugin.parts.set(el, { ctx });
  }
  // Only the newest drawing of an element lands: an older answer, such as one
  // in the style before, can arrive after it.
  const turn = (drawings.get(el) || 0) + 1;
  drawings.set(el, turn);
  // Drawn again for a new style: the old text stays until the new one is ready.
  const part = info ? info.text : again ? unwritten(el).textContent : el.textContent || "";
  if (!part.includes("@")) return;
  // A part is written as its whole note writes it, so numbers and later short
  // forms agree; a Canvas card has no note around it.
  const whole = info ? null : await noteText(plugin, ctx.sourcePath);
  let found;
  try {
    found = await written(plugin, info ? info.text : whole ?? part, ctx.sourcePath);
  } catch {
    return;
  }
  if (drawings.get(el) !== turn) return;
  // A note style numbers citations across the whole note, which a card cannot.
  if (!info && whole == null && found.notes) return;
  const shown = found.citations.filter((one) => {
    const line = one.cited.place.line - 1;
    return one.source && (info ? line >= info.lineStart && line <= info.lineEnd : part.includes(one.source));
  });
  // A part already showing these citations this way is left as it is.
  const kept = plugin.parts.get(el);
  const drawing = JSON.stringify(shown.map((one) => [one.source, one.runs, one.missing, one.note]));
  if (kept) {
    if (again && kept.drawing === drawing) return;
    kept.drawing = drawing;
  }
  if (again) unwrite(el);
  for (const one of shown) {
    if (one.runs) replaceText(el, one.source, (span) => writtenInto(plugin, span, one), raised(one));
    else if (one.missing.length) {
      replaceText(el, one.source, (span) => {
        span.addClass("ibis-cite", "ibis-unresolved");
        span.setAttr("aria-label", word("missingKeys", { keys: one.missing.map((key) => `@${key}`).join(", ") }));
        span.setText(one.source);
      });
    } else {
      replaceText(el, one.source, (span) => {
        span.addClass("ibis-cite", "ibis-unwritten");
        span.setAttr("aria-label", word(one.ambiguous?.length ? "ambiguous" : "unwritten"));
        span.setText(one.source);
      });
    }
  }
}

/** Puts back the source of each citation drawn in `el`. */
function unwrite(el) {
  for (const span of el.querySelectorAll(".ibis-cite[data-ibis-source]")) span.replaceWith(span.dataset.ibisSource);
  el.normalize();
  return el;
}

/** A copy of `el` with its citations' source put back. */
function unwritten(el) {
  return unwrite(el.cloneNode(true));
}

/** A note's text as it is being written, or as saved; null for anything else. */
async function noteText(plugin, path) {
  if (!path?.endsWith(".md")) return null;
  let text = null;
  plugin.app.workspace.iterateAllLeaves?.((leaf) => {
    if (text == null && leaf.view instanceof MarkdownView && leaf.view.file?.path === path) text = leaf.view.editor?.getValue?.() ?? null;
  });
  if (text != null) return text;
  const file = plugin.app.vault.getAbstractFileByPath?.(path);
  return file instanceof TFile ? plugin.app.vault.cachedRead(file).catch(() => null) : null;
}

/** Replaces the first text of `el`, outside code, that reads `source` exactly. */
function replaceText(el, source, fill, raised = false) {
  const walker = el.ownerDocument.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (node.parentElement?.closest("code, pre, .ibis-cite")) continue;
    let at = node.data.indexOf(source);
    if (at < 0) continue;
    // A raised number sits against the word before it, as Pandoc prints it.
    const taken = raised && node.data[at - 1] === " " ? ` ${source}` : source;
    at -= taken.length - source.length;
    const rest = node.splitText(at);
    rest.data = rest.data.slice(taken.length);
    const span = el.ownerDocument.createElement("span");
    fill(span);
    span.dataset.ibisSource = taken;
    rest.before(span);
    return true;
  }
  return false;
}

/** A view-only mark, independent of whether citations are shown in style.
 * Offsets within the insertion skip quoted words and the next @ prompt. */
function citationGlow(plugin, view, state) {
  const glow = state.StateEffect.define();
  const mark = view.Decoration.mark({ class: "ibis-just-cited" });
  function show(cm, ranges) {
    try {
      cm.dispatch({ effects: glow.of(ranges), annotations: state.Transaction.addToHistory.of(false) });
    } catch {
      // A closing view can reject either the mark or its removal.
    }
  }
  plugin.glow = (editor, start, citations) => {
    try {
      const cm = editor.cm;
      if (!cm?.hasFocus || cm.composing) return;
      const doc = cm.state.doc;
      const at = doc.line(start.line + 1).from + start.ch;
      const ranges = [];
      for (const [offset, text] of citations) {
        const from = at + offset, to = from + text.length;
        if (text && doc.sliceString(from, to) === text) ranges.push(mark.range(from, to));
      }
      if (ranges.length) show(cm, view.Decoration.set(ranges));
    } catch {
      // The editor may have switched documents since the successful write.
    }
  };
  return view.ViewPlugin.fromClass(
    class {
      decorations = view.Decoration.none;

      update({ view: cm, docChanged, focusChanged, transactions }) {
        if (docChanged || (focusChanged && !cm.hasFocus)) return this.clear();
        for (const tr of transactions) {
          for (const effect of tr.effects) {
            if (!effect.is(glow)) continue;
            this.clear();
            if (effect.value) {
              this.decorations = effect.value;
              this.timer = window.setTimeout(() => show(cm, null), 700);
            }
          }
        }
      }

      clear() {
        if (this.timer == null) return;
        window.clearTimeout(this.timer);
        this.timer = null;
        this.decorations = view.Decoration.none;
      }

      destroy() {
        this.clear();
      }
    },
    { decorations: value => value.decorations },
  );
}

/**
 * In Live Preview, shows each citation as the chosen style prints it, as
 * reading view does, until the cursor or a selection enters it: then its
 * source shows, to edit.
 */
function livePreview(plugin) {
  let view, state;
  try {
    view = require("@codemirror/view");
    state = require("@codemirror/state");
  } catch {
    return null;
  }
  const { editorInfoField, editorLivePreviewField } = require("obsidian");
  plugin.drawn = new WeakMap();
  const arrived = state.StateEffect.define();
  const restyled = state.StateEffect.define();
  // Every open editor reads its note again, in a newly chosen style.
  plugin.restyleEditors = () => {
    plugin.app.workspace.iterateAllLeaves((leaf) => {
      const editor = leaf.view instanceof MarkdownView && leaf.view.editor?.cm;
      if (editor) editor.dispatch({ effects: restyled.of(null) });
    });
  };

  class Citation extends view.WidgetType {
    constructor(one) {
      super();
      this.one = one;
    }
    eq(other) {
      return other.one.source === this.one.source && other.one.note === this.one.note && JSON.stringify(other.one.runs) === JSON.stringify(this.one.runs);
    }
    toDOM(editor) {
      const span = editor.dom.ownerDocument.createElement("span");
      writtenInto(plugin, span, this.one);
      return span;
    }
    ignoreEvent() {
      return false;
    }
  }

  const preview = view.ViewPlugin.fromClass(
    class {
      constructor(editor) {
        this.ranges = [];
        this.decorations = view.Decoration.none;
        this.ask(editor);
      }

      update(update) {
        if (update.docChanged) {
          // Until Ibis reads the new text, citations an edit touched show as written.
          this.ranges = this.ranges
            .filter((range) => !update.changes.touchesRange(range.from, range.to))
            .map((range) => ({ ...range, from: update.changes.mapPos(range.from, 1), to: update.changes.mapPos(range.to, -1) }));
          this.ask(update.view);
        }
        if (update.transactions.some((tr) => tr.effects.some((effect) => effect.is(restyled)))) this.ask(update.view);
        const fresh = update.transactions.some((tr) => tr.effects.some((effect) => effect.is(arrived)));
        if (fresh || update.docChanged || update.selectionSet || update.viewportChanged || update.startState.field(editorLivePreviewField, false) !== update.state.field(editorLivePreviewField, false)) {
          this.decorations = this.build(update.view);
        }
      }

      ask(editor) {
        window.clearTimeout(this.waiting);
        this.waiting = window.setTimeout(async () => {
          // Only the newest reading lands: one asked in the style before can answer last.
          const turn = (this.turn || 0) + 1;
          this.turn = turn;
          const text = editor.state.doc.toString();
          if (!plugin.settings.render || !text.includes("@")) {
            this.ranges = [];
          } else {
            let found;
            try {
              found = await written(plugin, text, editor.state.field(editorInfoField, false)?.file?.path);
            } catch {
              return;
            }
            if (turn !== this.turn || editor.state.doc.toString() !== text) return;
            this.ranges = [];
            for (const one of found.citations) {
              if (!one.source) continue;
              const line = editor.state.doc.line(one.cited.place.line);
              let from = line.from + unitsBefore(line.text, one.cited.place.column);
              // A raised number sits against the word before it, as Pandoc prints it.
              if (one.runs && raised(one) && from > line.from && editor.state.doc.sliceString(from - 1, from) === " ") from -= 1;
              const to = line.from + unitsBefore(line.text, one.cited.end.column);
              this.ranges.push({ from, to, widget: one.runs ? new Citation(one) : null, missing: one.missing, ambiguous: one.ambiguous || [] });
            }
          }
          editor.dispatch({ effects: arrived.of(null) });
          // A note's own csl or lang may have changed how its callouts read.
          plugin.redrawParts?.(editor.state.field(editorInfoField, false)?.file?.path);
        }, PAUSE_MS * 4);
      }

      build(editor) {
        if (!plugin.settings.render || !editor.state.field(editorLivePreviewField, false)) {
          plugin.drawn.delete(editor);
          return view.Decoration.none;
        }
        const selection = editor.state.selection.ranges;
        const shown = editor.visibleRanges;
        const decorations = [];
        // Citations shown in their style open their own hover card, not the editor's.
        const drawn = [];
        for (const range of this.ranges) {
          // Only what is on screen is drawn; scrolling draws the rest.
          if (!shown.some((one) => one.from <= range.to && one.to >= range.from)) continue;
          // The citation being written shows as it is, unmarked.
          if (selection.some((one) => one.from <= range.to && one.to >= range.from)) continue;
          if (!range.widget && !range.missing.length) {
            decorations.push(view.Decoration.mark({ class: "ibis-unwritten", attributes: { "aria-label": word(range.ambiguous.length ? "ambiguous" : "unwritten") } }).range(range.from, range.to));
          } else if (!range.widget) {
            const label = word("missingKeys", { keys: range.missing.map((key) => `@${key}`).join(", ") });
            decorations.push(view.Decoration.mark({ class: "ibis-unresolved", attributes: { "aria-label": label } }).range(range.from, range.to));
          } else {
            decorations.push(view.Decoration.replace({ widget: range.widget }).range(range.from, range.to));
            drawn.push(range);
          }
        }
        plugin.drawn.set(editor, drawn);
        return view.Decoration.set(decorations, true);
      }

      destroy() {
        window.clearTimeout(this.waiting);
      }
    },
    { decorations: (value) => value.decorations },
  );
  return DESKTOP ? [preview, citationGlow(plugin, view, state)] : preview;
}

/** A hover card for citation keys, in the editor's own tooltip. */
function hover(plugin) {
  let codemirror;
  try {
    codemirror = require("@codemirror/view");
  } catch {
    return null;
  }
  return codemirror.hoverTooltip(async (view, pos) => {
    if (plugin.drawn?.get(view)?.some((range) => range.from <= pos && pos <= range.to)) return null;
    const line = view.state.doc.lineAt(pos);
    // A key, or a whole citation, which Live Preview may show in its style.
    const key = keyAt(line.text, pos - line.from);
    const found = key ? { ...key, keys: [key.key] } : citationSpan(line.text, pos - line.from);
    if (!found) return null;
    let records;
    try {
      records = await Promise.all(found.keys.map((one) => lookUp(plugin, one)));
    } catch {
      return null;
    }
    return {
      pos: line.from + found.from,
      end: line.from + found.to,
      above: true,
      create() {
        const dom = createDiv({ cls: "ibis-hover" });
        found.keys.forEach((one, index) => card(dom.createDiv({ cls: "ibis-hover-item" }), one, records[index]));
        // Marks the tooltip around the card, for styles.css, without a :has selector.
        return { dom, mount: () => dom.closest(".cm-tooltip")?.classList.add("ibis-hover-host") };
      },
    };
  });
}

/**
 * Which notes cite which keys, for a reference note's Cited in. Read from the
 * vault the first time it is asked, then kept current as notes change.
 */
