// The website demo's three well-known works.
// The website never reads a person's library or clipboard.
export const references = [
  { key: "watson1953molecular", kind: "article", authors: "Watson, Crick", year: 1953, title: "Molecular Structure of Nucleic Acids: A Structure for Deoxyribose Nucleic Acid", where: "Nature" },
  { key: "darwin1859origin", kind: "book", authors: "Darwin", year: 1859, title: "On the Origin of Species by Means of Natural Selection", where: "John Murray" },
  { key: "vaswani2017attention", kind: "article", authors: "Vaswani et al.", year: 2017, title: "Attention Is All You Need", where: "Advances in Neural Information Processing Systems" },
];
export const formats = { pandoc: "Pandoc", autocite: "\\autocite", parencite: "\\parencite", textcite: "\\textcite", cite: "\\cite", typst: "Typst", keys: "Keys only" };

// This example demonstrates key citations only. It does not duplicate the
// engine's locator parser or formatted-citation policy.
function renderKeys(format, keys) {
  if (!keys.length) return "";
  if (format === "pandoc") return `[${keys.map(key => `@${key}`).join("; ")}]`;
  if (format === "typst") return keys.map(key => `@${key}`).join(" ");
  if (format === "keys") return keys.join(", ");
  if (format === "cite") return `\\cite{${keys.join(",")}}`;
  if (["autocite", "parencite", "textcite"].includes(format))
    return `\\${format}${keys.length > 1 ? "s" : ""}${keys.map(key => `{${key}}`).join("")}`;
  return "";
}
export function createDemo() {
  const state = { query: "", selected: 0, format: "pandoc", added: [], copied: null, pasted: null, open: true };
  const found = () => {
    const words = state.query.toLowerCase().split(/\p{White_Space}+/u).filter(Boolean);
    return references.filter(ref => words.every(word => `${ref.authors} ${ref.title} ${ref.year} ${ref.key} ${ref.where}`.toLowerCase().includes(word)));
  };
  const output = () => renderKeys(state.format, state.added.length ? state.added : [found()[state.selected]?.key].filter(Boolean));
  const setQuery = query => { state.query = query; state.selected = 0; };
  return { state, found, output, setQuery,
    add(key) {
      if (!references.some(ref => ref.key === key)) return;
      state.added = state.added.includes(key) ? state.added.filter(value => value !== key) : [...state.added, key];
    },
    copy() { const value = output(); if (!value) return false; state.copied = value; return true; },
    paste() { if (state.copied) state.pasted = state.copied; },
    back() { if (state.query) setQuery(""); else state.open = false; },
  };
}
